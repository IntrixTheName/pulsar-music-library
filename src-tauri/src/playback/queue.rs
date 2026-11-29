//! Play queue state. Owned by `AppState` behind a mutex; mutated by queue
//! commands and by the playback engine when it advances.
//!
//! Persistence happens asynchronously through [`QueuePersister`], so editing
//! a 100k-entry queue never blocks the UI or the audio thread on disk I/O.

use std::collections::HashSet;
use std::sync::mpsc::{self, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::config::PlaybackMode;
use crate::error::AppResult;
use crate::library::db::{self, Db};
use crate::state::SharedDbProblem;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    pub track_ids: Vec<i64>,
    pub current_index: Option<usize>,
}

/// Tiny xorshift PRNG for shuffle — avoids pulling in `rand` for one feature.
#[derive(Debug, Clone)]
struct XorShift(u64);

impl XorShift {
    fn seeded() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[derive(Debug, Clone)]
pub struct Queue {
    tracks: Vec<i64>,
    current: Option<usize>,
    /// When the current item is removed while playing, the item that slid
    /// into its place; "next" resumes from here.
    resume_at: Option<usize>,
    /// Indices visited in shuffle mode (for "previous").
    shuffle_history: Vec<usize>,
    /// The shuffle order of the current cycle, decided in advance (v0.4) so
    /// [`Queue::upcoming`] can tell what plays next: a permutation of every
    /// index. Drawn again whenever the queue changes, and when a cycle ends.
    shuffle_plan: Vec<usize>,
    /// Position in `shuffle_plan` of the current (or last played) item.
    shuffle_cursor: Option<usize>,
    rng: XorShift,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            current: None,
            resume_at: None,
            shuffle_history: Vec::new(),
            shuffle_plan: Vec::new(),
            shuffle_cursor: None,
            rng: XorShift::seeded(),
        }
    }
}

/// One entry of [`Queue::upcoming`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingItem {
    pub index: usize,
    pub track_id: i64,
}

impl Queue {
    pub fn restore(tracks: Vec<i64>, current: Option<usize>) -> Self {
        let current = current.filter(|&i| i < tracks.len());
        let mut queue = Self {
            tracks,
            current,
            ..Default::default()
        };
        queue.reset_shuffle();
        queue
    }

    pub fn snapshot(&self) -> QueueSnapshot {
        QueueSnapshot {
            track_ids: self.tracks.clone(),
            current_index: self.current,
        }
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn track_at(&self, index: usize) -> Option<i64> {
        self.tracks.get(index).copied()
    }

    pub fn current_track(&self) -> Option<(usize, i64)> {
        self.current
            .and_then(|i| self.tracks.get(i).map(|&id| (i, id)))
    }

    /// Set the current index (e.g. when a track becomes audible).
    pub fn set_current(&mut self, index: Option<usize>) {
        self.current = index.filter(|&i| i < self.tracks.len());
        self.resume_at = None;
        if let Some(i) = self.current {
            self.place_in_plan(i);
        }
    }

    /// Find the index of `track_id`, preferring `hint` when it still matches.
    pub fn locate(&self, track_id: i64, hint: Option<usize>) -> Option<usize> {
        if let Some(i) = hint {
            if self.tracks.get(i) == Some(&track_id) {
                return Some(i);
            }
        }
        self.tracks.iter().position(|&id| id == track_id)
    }

    /// Draw a new shuffle order (after any edit): the current item first, the
    /// rest in random order.
    fn reset_shuffle(&mut self) {
        self.shuffle_history.clear();
        self.draw_plan(self.current);
    }

    /// A new cycle: `first` (if any) at position 0, every other index after
    /// it in random order (Fisher–Yates).
    fn draw_plan(&mut self, first: Option<usize>) {
        let len = self.tracks.len();
        let first = first.filter(|&i| i < len);
        let mut plan: Vec<usize> = (0..len).filter(|&i| Some(i) != first).collect();
        for i in (1..plan.len()).rev() {
            let j = self.rng.below(i + 1);
            plan.swap(i, j);
        }
        if let Some(f) = first {
            plan.insert(0, f);
        }
        self.shuffle_plan = plan;
        self.shuffle_cursor = first.map(|_| 0);
    }

    /// `index` became the current item: it takes the next place in the
    /// shuffle order, so every item still plays once per cycle (a jump ahead
    /// doesn't skip the items in between, a jump back doesn't replay the ones
    /// after it). When the last item of a cycle starts, the next cycle is
    /// drawn, so there is always an order to show.
    fn place_in_plan(&mut self, index: usize) {
        if self.shuffle_plan.len() != self.tracks.len() {
            self.draw_plan(Some(index));
            return;
        }
        let Some(pos) = self.shuffle_plan.iter().position(|&i| i == index) else {
            self.draw_plan(Some(index));
            return;
        };
        let target = match self.shuffle_cursor {
            None => 0,
            Some(c) if pos > c => c + 1,
            Some(c) => c,
        };
        if pos != target {
            let item = self.shuffle_plan.remove(pos);
            self.shuffle_plan.insert(target, item);
        }
        self.shuffle_cursor = Some(target);
        if target + 1 >= self.shuffle_plan.len() && self.tracks.len() > 1 {
            self.draw_plan(Some(index));
        }
    }

    /// The shuffle-order successor of `from` (`None`: of the cursor).
    fn plan_next(&mut self, from: Option<usize>) -> Option<usize> {
        let len = self.tracks.len();
        if self.shuffle_plan.len() != len {
            self.draw_plan(self.current);
        }
        let pos = match from {
            Some(f) => self.shuffle_plan.iter().position(|&i| i == f),
            None => self.shuffle_cursor,
        };
        match pos {
            Some(p) if p + 1 < len => Some(self.shuffle_plan[p + 1]),
            None if from.is_none() && len > 0 => Some(self.shuffle_plan[0]),
            _ => {
                // End of the cycle: start a new one after `from`.
                self.draw_plan(from);
                let next = if from.is_some() { self.shuffle_plan.get(1) } else { self.shuffle_plan.first() };
                next.copied().or(from)
            }
        }
    }

    /// What plays after the current item if nothing changes: up to `count`
    /// queue items in the order the playback mode will play them. Repeat-one
    /// lists what Next would play (otherwise it is the same track forever);
    /// repeat-all wraps around at most once; shuffle follows the order drawn
    /// in advance (to the end of the current cycle).
    pub fn upcoming(&self, mode: PlaybackMode, count: usize) -> Vec<UpcomingItem> {
        let len = self.tracks.len();
        let item = |index: usize| UpcomingItem { index, track_id: self.tracks[index] };
        if len == 0 || count == 0 {
            return Vec::new();
        }
        // Where "next" continues from when the current item was removed.
        let start = match (self.current, self.resume_at) {
            (Some(c), _) => c + 1,
            (None, Some(r)) => r,
            (None, None) => 0,
        };
        match mode {
            PlaybackMode::Sequential => (start..len).take(count).map(item).collect(),
            PlaybackMode::RepeatAll | PlaybackMode::RepeatOne => {
                let laps = if self.current.is_some() { len - 1 } else { len };
                (0..laps.min(count)).map(|k| item((start + k) % len)).collect()
            }
            PlaybackMode::Shuffle => {
                if self.shuffle_plan.len() != len {
                    return Vec::new();
                }
                let from = match self.shuffle_cursor {
                    Some(c) if self.current.is_some() => c + 1,
                    _ => 0,
                };
                self.shuffle_plan[from.min(len)..]
                    .iter()
                    .take(count)
                    .map(|&i| item(i))
                    .collect()
            }
        }
    }

    // ---- Edits ----------------------------------------------------------------

    pub fn replace(&mut self, ids: Vec<i64>, start: Option<usize>) {
        self.tracks = ids;
        self.current = start.filter(|&i| i < self.tracks.len());
        self.resume_at = None;
        self.reset_shuffle();
    }

    pub fn append(&mut self, ids: &[i64]) {
        self.tracks.extend_from_slice(ids);
        self.reset_shuffle();
    }

    /// Insert right after the current item (or at the front if nothing is current).
    pub fn insert_next(&mut self, ids: &[i64]) {
        let at = match (self.current, self.resume_at) {
            (Some(i), _) => i + 1,
            (None, Some(r)) => r,
            (None, None) => 0,
        };
        // If nothing is current, `resume_at` (== `at`) keeps pointing at the
        // inserted block, so "next" plays it — which is the intent.
        self.insert_at(at, ids);
    }

    /// Insert `ids` before index `at` (clamped to the end).
    pub fn insert_at(&mut self, at: usize, ids: &[i64]) {
        let at = at.min(self.tracks.len());
        let n = ids.len();
        self.tracks.splice(at..at, ids.iter().copied());
        if let Some(c) = self.current {
            if c >= at {
                self.current = Some(c + n);
            }
        }
        if let Some(r) = self.resume_at {
            if r > at {
                self.resume_at = Some(r + n);
            }
        }
        self.reset_shuffle();
    }

    /// Remove the given indices. If the current item is removed it keeps
    /// playing, and "next" continues from the item that took its place.
    pub fn remove(&mut self, indices: &[usize]) {
        let remove: HashSet<usize> = indices.iter().copied().collect();
        self.retain_by_index(|i, _| !remove.contains(&i));
    }

    /// Drop any entries whose track was removed from the library.
    /// Returns true if the queue changed.
    pub fn retain_tracks(&mut self, removed: &HashSet<i64>) -> bool {
        let before = self.tracks.len();
        self.retain_by_index(|_, id| !removed.contains(&id));
        self.tracks.len() != before
    }

    fn retain_by_index(&mut self, keep: impl Fn(usize, i64) -> bool) {
        let old_current = self.current;
        let mut new_tracks = Vec::with_capacity(self.tracks.len());
        let mut new_current = None;
        let mut resume_at = None;
        for (i, &id) in self.tracks.iter().enumerate() {
            let kept = keep(i, id);
            if Some(i) == old_current {
                if kept {
                    new_current = Some(new_tracks.len());
                } else {
                    resume_at = Some(new_tracks.len());
                }
            }
            if kept {
                new_tracks.push(id);
            }
        }
        self.tracks = new_tracks;
        self.current = new_current;
        self.resume_at = if new_current.is_some() {
            None
        } else {
            resume_at.or(self.resume_at.map(|r| r.min(self.tracks.len())))
        };
        self.reset_shuffle();
    }

    /// Move the items at `indices` so they sit before `to` (an index in the
    /// *original* list; `to == len` means "to the end"). Preserves their order.
    pub fn move_items(&mut self, indices: &[usize], to: usize) {
        let selected: HashSet<usize> = indices
            .iter()
            .copied()
            .filter(|&i| i < self.tracks.len())
            .collect();
        if selected.is_empty() {
            return;
        }
        let to = to.min(self.tracks.len());
        let mut moving: Vec<(usize, i64)> = Vec::with_capacity(selected.len());
        let mut rest: Vec<(usize, i64)> = Vec::with_capacity(self.tracks.len());
        for (i, &id) in self.tracks.iter().enumerate() {
            if selected.contains(&i) {
                moving.push((i, id));
            } else {
                rest.push((i, id));
            }
        }
        let insert_at = to - selected.iter().filter(|&&i| i < to).count();
        rest.splice(insert_at..insert_at, moving);

        let old_current = self.current;
        self.current = old_current.and_then(|c| rest.iter().position(|&(i, _)| i == c));
        self.tracks = rest.into_iter().map(|(_, id)| id).collect();
        self.reset_shuffle();
    }

    pub fn clear(&mut self) {
        self.tracks.clear();
        self.current = None;
        self.resume_at = None;
        self.reset_shuffle();
    }

    // ---- Navigation -----------------------------------------------------------

    /// Decide which index plays after the current one.
    /// `user_initiated` = the Next button (repeat-one then behaves like repeat-all).
    pub fn next_index(&mut self, mode: PlaybackMode, user_initiated: bool) -> Option<usize> {
        // Shuffle follows its planned order instead (see `upcoming`).
        if self.current.is_none() && mode != PlaybackMode::Shuffle {
            if let Some(r) = self.resume_at {
                let len = self.tracks.len();
                return (r < len).then_some(r).or(match mode {
                    PlaybackMode::RepeatAll | PlaybackMode::Shuffle if len > 0 => Some(0),
                    _ => None,
                });
            }
        }
        self.next_index_from(self.current, mode, user_initiated)
    }

    /// Like [`Queue::next_index`] but relative to an arbitrary index (used by
    /// the engine to skip over unplayable items without moving `current`).
    pub fn next_index_from(
        &mut self,
        current: Option<usize>,
        mode: PlaybackMode,
        user_initiated: bool,
    ) -> Option<usize> {
        let len = self.tracks.len();
        if len == 0 {
            return None;
        }
        let current = current.filter(|&c| c < len);
        match mode {
            PlaybackMode::Sequential => current.map_or(Some(0), |c| (c + 1 < len).then_some(c + 1)),
            PlaybackMode::RepeatAll => current.map_or(Some(0), |c| Some((c + 1) % len)),
            PlaybackMode::RepeatOne => {
                if user_initiated {
                    current.map_or(Some(0), |c| Some((c + 1) % len))
                } else {
                    current.or(Some(0))
                }
            }
            PlaybackMode::Shuffle => {
                // Endless: a finished cycle starts a new one.
                let pick = self.plan_next(current)?;
                if let Some(c) = current {
                    self.shuffle_history.push(c);
                }
                Some(pick)
            }
        }
    }

    /// Decide which index the Previous button goes to.
    pub fn previous_index(&mut self, mode: PlaybackMode) -> Option<usize> {
        let len = self.tracks.len();
        if len == 0 {
            return None;
        }
        if mode == PlaybackMode::Shuffle {
            while let Some(i) = self.shuffle_history.pop() {
                if i < len {
                    return Some(i);
                }
            }
            return self.current.or(Some(0));
        }
        match self.current.or(self.resume_at) {
            Some(0) | None => match mode {
                PlaybackMode::RepeatAll => Some(len - 1),
                _ => Some(0),
            },
            Some(c) => Some((c - 1).min(len - 1)),
        }
    }
}

// ---------------------------------------------------------------------------
// Async persistence
// ---------------------------------------------------------------------------

enum PersistMsg {
    Full(Vec<i64>, Option<usize>),
    Current(Option<usize>),
    Position(u64),
}

/// Writes queue state to SQLite on a background thread, coalescing bursts.
#[derive(Clone)]
pub struct QueuePersister {
    tx: Sender<PersistMsg>,
}

impl QueuePersister {
    /// Nothing is written while `problem` is set: a database that is damaged,
    /// or from a newer Pulsar, is left as it was found.
    pub fn new(db: Db, problem: SharedDbProblem) -> Self {
        let (tx, rx) = mpsc::channel::<PersistMsg>();
        std::thread::Builder::new()
            .name("pulsar-queue-persist".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    // Coalesce everything queued so far.
                    let mut full: Option<Vec<i64>> = None;
                    let mut current: Option<Option<usize>> = None;
                    let mut position: Option<u64> = None;
                    let mut apply = |msg: PersistMsg| match msg {
                        PersistMsg::Full(ids, cur) => {
                            full = Some(ids);
                            current = Some(cur);
                        }
                        PersistMsg::Current(cur) => current = Some(cur),
                        PersistMsg::Position(ms) => position = Some(ms),
                    };
                    apply(first);
                    while let Ok(msg) = rx.try_recv() {
                        apply(msg);
                    }

                    if let Err(e) = persist(&db, &problem, full.as_deref(), current, position) {
                        log::error!("failed to persist queue: {e}");
                    }
                }
            })
            .expect("failed to spawn queue persistence thread");
        Self { tx }
    }

    pub fn save_full(&self, snapshot: &QueueSnapshot) {
        let _ = self
            .tx
            .send(PersistMsg::Full(snapshot.track_ids.clone(), snapshot.current_index));
    }

    pub fn save_current(&self, index: Option<usize>) {
        let _ = self.tx.send(PersistMsg::Current(index));
    }

    pub fn save_position(&self, position_ms: u64) {
        let _ = self.tx.send(PersistMsg::Position(position_ms));
    }
}

/// Save what changed, unless the database is not to be touched right now.
fn persist(
    db: &Db,
    problem: &SharedDbProblem,
    full: Option<&[i64]>,
    current: Option<Option<usize>>,
    position: Option<u64>,
) -> AppResult<()> {
    if problem.read().unwrap_or_else(|p| p.into_inner()).is_some() {
        return Ok(());
    }
    let mut conn = db.open()?;
    if let Some(ids) = full {
        db::save_queue(&mut conn, ids)?;
    }
    if let Some(cur) = current {
        let val = cur.map(|i| i.to_string()).unwrap_or_default();
        db::set_meta(&conn, db::META_QUEUE_INDEX, &val)?;
    }
    if let Some(ms) = position {
        db::set_meta(&conn, db::META_QUEUE_POSITION_MS, &ms.to_string())?;
    }
    Ok(())
}

/// Load the persisted queue (track ids, current index, resume position).
pub fn load_persisted(db: &Db) -> crate::error::AppResult<(Vec<i64>, Option<usize>, u64)> {
    let conn = db.open()?;
    let ids = db::load_queue(&conn)?;
    let current = db::get_meta(&conn, db::META_QUEUE_INDEX)?
        .and_then(|v| v.parse::<usize>().ok());
    let position = db::get_meta(&conn, db::META_QUEUE_POSITION_MS)?
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    Ok((ids, current, position))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::db::{DbProblem, DbProblemKind};
    use std::sync::{Arc, RwLock};

    #[test]
    fn nothing_is_saved_while_the_database_has_a_problem() {
        let dir = std::env::temp_dir().join(format!("pulsar-queue-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::new(dir.join("library.db"));
        db.initialize().unwrap();
        let position = || db::get_meta(&db.open().unwrap(), db::META_QUEUE_POSITION_MS).unwrap();

        let problem: SharedDbProblem = Arc::new(RwLock::new(Some(DbProblem {
            kind: DbProblemKind::Newer,
            message: "newer".into(),
        })));
        persist(&db, &problem, None, None, Some(1234)).unwrap();
        assert_eq!(position(), None);

        *problem.write().unwrap() = None;
        persist(&db, &problem, None, None, Some(1234)).unwrap();
        assert_eq!(position().as_deref(), Some("1234"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn queue(n: i64) -> Queue {
        let mut q = Queue::default();
        q.replace((1..=n).collect(), Some(0));
        q
    }

    /// Play forward with the engine's calls: decide next, then make it current.
    fn advance(q: &mut Queue, mode: PlaybackMode) -> usize {
        let next = q.next_index(mode, false).unwrap();
        q.set_current(Some(next));
        next
    }

    #[test]
    fn upcoming_follows_sequential_and_repeat_modes() {
        let mut q = queue(5);
        q.set_current(Some(3));
        let ids = |items: Vec<UpcomingItem>| items.into_iter().map(|i| i.track_id).collect::<Vec<_>>();
        assert_eq!(ids(q.upcoming(PlaybackMode::Sequential, 10)), vec![5]);
        assert_eq!(ids(q.upcoming(PlaybackMode::RepeatAll, 10)), vec![5, 1, 2, 3]);
        assert_eq!(ids(q.upcoming(PlaybackMode::RepeatAll, 2)), vec![5, 1]);
        assert_eq!(ids(q.upcoming(PlaybackMode::RepeatOne, 1)), vec![5]);
        // The current item was removed: "next" resumes at the item that took its place.
        q.remove(&[3]);
        assert_eq!(ids(q.upcoming(PlaybackMode::Sequential, 10)), vec![5]);
    }

    #[test]
    fn shuffle_plays_the_planned_order_once_per_cycle() {
        let mut q = queue(8);
        let planned: Vec<usize> = q.upcoming(PlaybackMode::Shuffle, 100).iter().map(|i| i.index).collect();
        assert_eq!(planned.len(), 7);
        let mut played = vec![0];
        for expected in &planned {
            assert_eq!(advance(&mut q, PlaybackMode::Shuffle), *expected);
            played.push(*expected);
        }
        played.sort();
        assert_eq!(played, (0..8).collect::<Vec<_>>());
        // The next cycle was drawn when the last item started.
        assert_eq!(q.upcoming(PlaybackMode::Shuffle, 100).len(), 7);
    }

    #[test]
    fn shuffle_jumps_keep_every_item_once_per_cycle() {
        let mut q = queue(6);
        let planned: Vec<usize> = q.upcoming(PlaybackMode::Shuffle, 100).iter().map(|i| i.index).collect();
        // Jump to the last planned item: the ones in between still play.
        q.set_current(Some(planned[4]));
        let rest: Vec<usize> = q.upcoming(PlaybackMode::Shuffle, 100).iter().map(|i| i.index).collect();
        assert_eq!(rest, planned[..4].to_vec());
        // Previous goes back through the history, Next then continues the plan.
        let before = q.current_index();
        assert_eq!(advance(&mut q, PlaybackMode::Shuffle), planned[0]);
        assert_eq!(q.previous_index(PlaybackMode::Shuffle), before);
    }

    #[test]
    fn edits_redraw_the_shuffle_order() {
        let mut q = queue(4);
        q.append(&[10, 11]);
        let upcoming = q.upcoming(PlaybackMode::Shuffle, 100);
        assert_eq!(upcoming.len(), 5);
        assert!(upcoming.iter().all(|i| i.index != 0));
        let next = q.next_index(PlaybackMode::Shuffle, false).unwrap();
        assert_eq!(next, upcoming[0].index);
    }
}
