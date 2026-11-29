# Library

The Library module is where you browse, filter and play your music. Open it with the top icon in the nav bar (it is the module Pulsar starts in).

It has three parts:

| Part | Purpose |
|---|---|
| **Sidebar** (left) | Groups the library by one tag and narrows the main list to one group |
| **Main panel** | The tracks, in the layout chosen with **View** (see [Views](views.md)) |
| **Queue** (right) | The play queue, shared with other modules (see [Playback](../playback/README.md#the-queue)) |

The sidebar group and the search box filter the library first; whichever view is active then lays out what is left.

## Grouping in the sidebar

**Group by** at the top of the sidebar picks the tag to group by. Below it:

- **All** shows the whole library.
- One row per value of that tag, A–Z, with its number of tracks. Click a row to show only those tracks.
- **(No *tag*)** at the bottom collects tracks that have no value for the tag (only shown when there are some).

Keyboard: with the list focused, **↑ / ↓** move the selection, **Home / End** jump to the first and last row.

**Which tags are offered.** Common tags are pinned at the top of the dropdown (Artist, Album Artist, Album, Genre, Year, Composer), then a divider, then every other tag present in your library, A–Z, including custom tags such as an ID3 `TXXX` field. A tag only appears if its **Group** box is checked in [Settings → Library → Tags](../settings/README.md#library--tags). Long or opaque tags (lyrics, comments, ReplayGain values, MusicBrainz IDs, ...) are unchecked by default.

If the tag you are grouping by stops being available (renamed, its Group box unchecked, removed by Force rescan, or no track has it any more), grouping falls back to **Album**.

**Multi-value tags.** A track with several values for the tag is listed under *each* of them. For example, a track with the artists "A" and "B" appears under both A and B when grouping by Artist.

Your Group by choice is remembered (`library_group_by` in [config.toml](../reference/config-file.md)).

## Searching

The search box above the main list (**Ctrl+F** from anywhere, which also switches to the Library) filters as you type:

- It matches the title (or the file name when a track has no title), artist, album and album artist.
- Matching ignores upper/lower case (accents must match: `bjork` does not find "Björk").
- Several words must *all* match, in any field and any order: `beatles abbey` finds Abbey Road by The Beatles.
- **Escape** in the box clears it; so does the × button.

Search combines with the sidebar group: you search within the selected group.

## Selecting tracks

| Action | Result |
|---|---|
| Click | Select one track |
| Ctrl+click | Add or remove a track from the selection |
| Shift+click | Select the range from the last clicked track |
| Ctrl+A (list focused) | Select every listed track |
| ↑ / ↓ (list focused) | Move the selection; hold Shift to extend it |
| Click an album header (Albums view) | Select the whole album (Ctrl+click adds it to the selection) |

The toolbar shows how many tracks are listed and, when more than one is selected, how many are selected.

## Playing tracks

| Action | Result |
|---|---|
| Double-click a track | Replace the queue with **everything currently listed**, in display order, and start at that track |
| Enter (list focused) | Same as double-clicking the first selected track |
| Double-click an album header | Same as double-clicking the album's first track |
| Right-click → **Play** | Replace the queue with just the selected tracks and play |
| Right-click → **Play next** | Insert the selected tracks right after the current one |
| Right-click → **Add to queue** | Append the selected tracks to the end of the queue |
| Right-click → **Add to favorites** / **Remove from favorites** | Star or un-star the selected tracks (only while [favorites](favorites.md) are on) |
| Right-click → **Add to playlist ▸** | Add the selected tracks to a manual playlist, or start a new one with them (below a divider: items that send tracks to other modules). See [Playlists](../playlists/README.md#adding-tracks) |
| Drag tracks (or an album header) onto the queue | Insert them where you drop |

The track that is playing is highlighted with a ▶ marker in the list.

Pulsar doesn't delete files, and the only change it makes to them is the [favorites](favorites.md) tag when you star a track (off by default). To remove a track from the library, delete or move the file (picked up on the next scan), or remove its watched folder. See [Scanning](scanning.md).

## More

- [Views: Albums and Tracks](views.md)
- [Scanning and watched folders](scanning.md)
- [Tags](tags.md)
- [Favorites](favorites.md)
