//! Auto-playlists: a query over the library, stored as TOML.
//!
//! ```toml
//! title = "Recent rock"
//! description = ""
//! mode = "simple"            # simple | sql
//! match = "all"              # all | any (simple mode)
//! limit = 0                  # 0 = no limit (simple mode)
//! sql = "SELECT DISTINCT ..." # generated from the rules in simple mode
//!
//! [sort]                     # simple mode; field "" = none, "<Random>" = shuffle
//! field = "<Date Added>"
//! dir = "desc"
//!
//! [[rules]]
//! field = "Genre"
//! op = "contains"            # is | is_not | contains | not_contains | starts_with | ends_with | matches | in
//!                            # | is_empty | is_not_empty | less_than | greater_than
//! value = "rock"
//! ```
//!
//! Every auto-playlist is effectively SQL: simple mode generates it from the
//! rules (with `SELECT DISTINCT`), SQL mode stores what the user wrote. The
//! queries read the stable views documented in docs/playlists/sql-reference.md.
//!
//! Sync evaluates the same operators in JavaScript
//! (`modules/shared/compare.ts`); both are tested against
//! `test-fixtures/comparators.json`, so they return the same results.

use serde::{Deserialize, Serialize};

use crate::config::SortDir;
use crate::library::favorites::FavoriteTag;

pub const EXTENSION: &str = "toml";

/// Sort field that shuffles the result.
pub const RANDOM_SORT: &str = "<Random>";

/// Whether a track is a favorite, by the favorites tag (Settings → Library →
/// Tags). Filled in from that tag when the SQL is generated, so a playlist
/// follows the setting. Offers "is set" (`IsNotEmpty`) and "is not set" (`IsEmpty`).
pub const FAVORITE_FIELD: &str = "<Favorite>";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoMode {
    #[default]
    Simple,
    Sql,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleOp {
    Is,
    IsNot,
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    /// SQL `LIKE`: the value is the pattern (`%` any text, `_` one character).
    Matches,
    /// Any of the `;`-separated values, like several `Is` rules joined by OR.
    In,
    LessThan,
    GreaterThan,
    IsEmpty,
    IsNotEmpty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// A colloquial tag name or a file field (`<Time>`, `<Format>`, …).
    pub field: String,
    pub op: RuleOp,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SortSpec {
    pub field: String,
    pub dir: SortDir,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoPlaylist {
    pub title: String,
    pub description: String,
    pub mode: AutoMode,
    #[serde(rename = "match")]
    pub match_mode: MatchMode,
    pub limit: u32,
    pub sql: String,
    pub sort: SortSpec,
    pub rules: Vec<Rule>,
}

impl AutoPlaylist {
    /// The SQL that defines the playlist: generated in simple mode.
    pub fn effective_sql(&self, favorite: Option<&FavoriteTag>) -> Result<String, String> {
        match self.mode {
            AutoMode::Simple => generate_sql(self, favorite),
            AutoMode::Sql => Ok(self.sql.clone()),
        }
    }
}

/// SQL string literal.
fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// LIKE pattern literal (with `\` as the escape character).
fn like(prefix: &str, value: &str, suffix: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("{} ESCAPE '\\'", lit(&format!("{prefix}{escaped}{suffix}")))
}

fn parse_number(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// "3:25" / "1:02:03" / "205" → milliseconds.
fn parse_duration_ms(value: &str) -> Option<i64> {
    let parts: Vec<&str> = value.trim().split(':').collect();
    if parts.len() > 3 || parts.iter().any(|p| p.trim().is_empty()) {
        return None;
    }
    let mut secs = 0f64;
    for (i, p) in parts.iter().enumerate() {
        let n: f64 = p.trim().parse().ok()?;
        if i + 1 < parts.len() && n.fract() != 0.0 {
            return None;
        }
        secs = secs * 60.0 + n;
    }
    Some((secs * 1000.0).round() as i64)
}

fn is_iso_date(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// A file field: (SQL expression over `t` = track_info, kind).
enum FileField {
    Text(&'static str),
    Number(&'static str),
    Duration,
    Date,
}

fn file_field(field: &str) -> Option<FileField> {
    Some(match field {
        "<Time>" => FileField::Duration,
        "<Bitrate>" => FileField::Number("t.bitrate"),
        "<Format>" => FileField::Text("t.format"),
        "<Date Added>" => FileField::Date,
        "<File Name>" => FileField::Text("t.file_name"),
        "<Path>" => FileField::Text("t.path"),
        _ => return None,
    })
}

const DATE_ADDED: &str = "date(t.date_added, 'unixepoch', 'localtime')";

/// Condition for a text value (`col` may be NULL).
fn text_condition(col: &str, op: RuleOp, value: &str) -> String {
    match op {
        RuleOp::Is => format!("{col} LIKE {}", like("", value, "")),
        RuleOp::IsNot => format!("({col} IS NULL OR {col} NOT LIKE {})", like("", value, "")),
        RuleOp::Contains => format!("{col} LIKE {}", like("%", value, "%")),
        RuleOp::NotContains => format!("({col} IS NULL OR {col} NOT LIKE {})", like("%", value, "%")),
        RuleOp::StartsWith => format!("{col} LIKE {}", like("", value, "%")),
        RuleOp::EndsWith => format!("{col} LIKE {}", like("%", value, "")),
        RuleOp::Matches => format!("{col} LIKE {}", lit(value)),
        RuleOp::LessThan => format!("{col} < {} COLLATE NOCASE", lit(value)),
        RuleOp::GreaterThan => format!("{col} > {} COLLATE NOCASE", lit(value)),
        RuleOp::IsEmpty => format!("({col} IS NULL OR trim({col}) = '')"),
        RuleOp::IsNotEmpty => format!("({col} IS NOT NULL AND trim({col}) <> '')"),
        RuleOp::In => unreachable!("expanded by rule_condition"),
    }
}

fn number_condition(col: &str, op: RuleOp, n: f64) -> String {
    match op {
        RuleOp::Is => format!("{col} = {n}"),
        RuleOp::IsNot => format!("({col} IS NULL OR {col} <> {n})"),
        RuleOp::LessThan => format!("{col} < {n}"),
        RuleOp::GreaterThan => format!("{col} > {n}"),
        _ => unreachable!("handled by the caller"),
    }
}

/// `value` looks numeric (so tags like Year or BPM compare as numbers).
const NUMERIC_VALUE: &str = "(ltrim(value) GLOB '[0-9]*' OR ltrim(value) GLOB '-[0-9]*')";

/// The tracks marked by the favorites tag, with the same key matching and exact
/// (case-sensitive) value as `FavoriteTag::is_favorite`. An MP4 key is
/// `----:mean:FIELD`, or `----:FIELD` without a mean.
fn favorite_condition(tag: &FavoriteTag) -> String {
    format!(
        "t.track_id IN (SELECT tv.track_id FROM tag_values tv WHERE tv.value = {} \
         AND (UPPER(tv.tag_key) IN (UPPER({}), UPPER({})) OR tv.tag_key LIKE {}))",
        lit(&tag.value),
        lit(&tag.field),
        lit(&format!("----:{}", tag.field)),
        like("----:%:", &tag.field, ""),
    )
}

fn rule_condition(rule: &Rule, favorite: Option<&FavoriteTag>) -> Result<String, String> {
    if rule.field == FAVORITE_FIELD {
        if !matches!(rule.op, RuleOp::IsEmpty | RuleOp::IsNotEmpty) {
            return Err("Favorite can only be \"is set\" or \"is not set\"".into());
        }
        // Favorites off: neither is true of any track, so the rule matches nothing.
        return Ok(match (favorite, rule.op) {
            (None, _) => "0".into(),
            (Some(tag), RuleOp::IsEmpty) => format!("NOT ({})", favorite_condition(tag)),
            (Some(tag), _) => favorite_condition(tag),
        });
    }
    let value = rule.value.trim();
    let needs_value = !matches!(rule.op, RuleOp::IsEmpty | RuleOp::IsNotEmpty);
    if needs_value && value.is_empty() {
        return Err(format!("the rule on \"{}\" needs a value", label(&rule.field)));
    }
    if rule.field.trim().is_empty() {
        return Err("a rule has no field".into());
    }
    if rule.op == RuleOp::In {
        // Semicolons, like multi-value tags: commas are common inside values.
        let parts = value
            .split(';')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| rule_condition(&Rule { field: rule.field.clone(), op: RuleOp::Is, value: v.to_string() }, favorite))
            .collect::<Result<Vec<_>, _>>()?;
        return match parts.len() {
            0 => Err(format!("the rule on \"{}\" needs a value", label(&rule.field))),
            _ => Ok(format!("({})", parts.join(" OR "))),
        };
    }

    if let Some(kind) = file_field(&rule.field) {
        let text_ops = matches!(
            rule.op,
            RuleOp::Contains | RuleOp::NotContains | RuleOp::StartsWith | RuleOp::EndsWith | RuleOp::Matches | RuleOp::IsEmpty | RuleOp::IsNotEmpty
        );
        return Ok(match kind {
            FileField::Text(col) => text_condition(col, rule.op, value),
            FileField::Number(col) if text_ops => text_condition(&format!("CAST({col} AS TEXT)"), rule.op, value),
            FileField::Number(col) => {
                let n = parse_number(value)
                    .ok_or_else(|| format!("\"{value}\" is not a number ({})", label(&rule.field)))?;
                number_condition(col, rule.op, n)
            }
            FileField::Duration if matches!(rule.op, RuleOp::IsEmpty | RuleOp::IsNotEmpty) => text_condition("t.duration_ms", rule.op, ""),
            FileField::Duration if text_ops => {
                return Err("Time can only be compared with is, is not, in, less than or greater than".into())
            }
            FileField::Duration => {
                let ms = parse_duration_ms(value)
                    .ok_or_else(|| format!("\"{value}\" is not a length; use m:ss or seconds"))?;
                // "is" matches the whole second, as shown in the track list.
                match rule.op {
                    RuleOp::Is => format!("t.duration_ms / 1000 = {}", ms / 1000),
                    RuleOp::IsNot => format!("(t.duration_ms IS NULL OR t.duration_ms / 1000 <> {})", ms / 1000),
                    op => number_condition("t.duration_ms", op, ms as f64),
                }
            }
            FileField::Date if matches!(rule.op, RuleOp::IsEmpty | RuleOp::IsNotEmpty) => text_condition("t.date_added", rule.op, ""),
            FileField::Date => {
                if !is_iso_date(value) {
                    return Err(format!("\"{value}\" is not a date; use YYYY-MM-DD"));
                }
                match rule.op {
                    RuleOp::Is => format!("{DATE_ADDED} = {}", lit(value)),
                    RuleOp::IsNot => format!("{DATE_ADDED} <> {}", lit(value)),
                    RuleOp::LessThan => format!("{DATE_ADDED} < {}", lit(value)),
                    RuleOp::GreaterThan => format!("{DATE_ADDED} > {}", lit(value)),
                    RuleOp::StartsWith => format!("{DATE_ADDED} LIKE {}", like("", value, "%")),
                    _ => return Err("Date Added can only be compared with is, is not, in, before (less than) or after (greater than)".into()),
                }
            }
        });
    }

    // A tag: any of its values may match (multi-value tags); "is not", "does
    // not contain" and "is empty" hold when none does.
    let tag = lit(&rule.field);
    let values = |cond: &str| {
        format!("SELECT tv.track_id FROM tag_values tv WHERE tv.tag_name = {tag} AND {cond}")
    };
    let value_cond = |op: RuleOp| -> String {
        match op {
            RuleOp::LessThan | RuleOp::GreaterThan => {
                let sym = if op == RuleOp::LessThan { "<" } else { ">" };
                match parse_number(value) {
                    Some(n) => format!("{NUMERIC_VALUE} AND CAST(value AS REAL) {sym} {n}"),
                    None => format!("value {sym} {} COLLATE NOCASE", lit(value)),
                }
            }
            other => text_condition("value", other, value),
        }
    };
    Ok(match rule.op {
        RuleOp::IsNot => format!("t.track_id NOT IN ({})", values(&value_cond(RuleOp::Is))),
        RuleOp::NotContains => format!("t.track_id NOT IN ({})", values(&value_cond(RuleOp::Contains))),
        RuleOp::IsEmpty => format!("t.track_id NOT IN ({})", values("trim(value) <> ''")),
        RuleOp::IsNotEmpty => format!("t.track_id IN ({})", values("trim(value) <> ''")),
        op => format!("t.track_id IN ({})", values(&value_cond(op))),
    })
}

/// "<Time>" → "Time".
fn label(field: &str) -> &str {
    field
        .strip_prefix('<')
        .and_then(|f| f.strip_suffix('>'))
        .unwrap_or(field)
}

/// ORDER BY clause for the sort field.
fn order_by(sort: &SortSpec, favorite: Option<&FavoriteTag>) -> Option<String> {
    let field = sort.field.trim();
    if field.is_empty() {
        return None;
    }
    if field == RANDOM_SORT {
        return Some("random()".into());
    }
    let dir = match sort.dir {
        SortDir::Asc => "ASC",
        SortDir::Desc => "DESC",
    };
    if field == FAVORITE_FIELD {
        // Favorites off: nothing to tell tracks apart by. (`ORDER BY 0` would be a column number.)
        return Some(match favorite {
            Some(tag) => format!("({}) {dir}, t.track_id", favorite_condition(tag)),
            None => "t.track_id".into(),
        });
    }
    let key = match file_field(field) {
        Some(FileField::Text(col)) => format!("{col} COLLATE NOCASE"),
        Some(FileField::Number(col)) => col.to_string(),
        Some(FileField::Duration) => "t.duration_ms".into(),
        Some(FileField::Date) => "t.date_added".into(),
        None => {
            let joined = format!(
                "(SELECT group_concat(value, '; ') FROM (SELECT tv.value FROM tag_values tv \
                 WHERE tv.track_id = t.track_id AND tv.tag_name = {} AND tv.value <> '' \
                 ORDER BY tv.tag_key, tv.value_index))",
                lit(field)
            );
            // Empty values last, numbers numerically, then text.
            return Some(format!(
                "{joined} IS NULL, \
                 CASE WHEN ltrim({joined}) GLOB '[0-9]*' THEN CAST({joined} AS REAL) END {dir}, \
                 {joined} COLLATE NOCASE {dir}, t.track_id"
            ));
        }
    };
    Some(format!("{key} IS NULL, {key} {dir}, t.track_id"))
}

/// Simple mode: rules → `SELECT DISTINCT track_id ...`.
pub fn generate_sql(def: &AutoPlaylist, favorite: Option<&FavoriteTag>) -> Result<String, String> {
    let conditions = def
        .rules
        .iter()
        .map(|r| rule_condition(r, favorite))
        .collect::<Result<Vec<_>, _>>()?;
    let mut sql = String::from("SELECT DISTINCT t.track_id\nFROM track_info t");
    if !conditions.is_empty() {
        let joiner = match def.match_mode {
            MatchMode::All => "\n  AND ",
            MatchMode::Any => "\n   OR ",
        };
        sql.push_str("\nWHERE ");
        sql.push_str(&conditions.join(joiner));
    }
    if let Some(order) = order_by(&def.sort, favorite) {
        sql.push_str("\nORDER BY ");
        sql.push_str(&order);
    }
    if def.limit > 0 {
        sql.push_str(&format!("\nLIMIT {}", def.limit));
    }
    Ok(sql)
}

pub fn parse(text: &str) -> Result<AutoPlaylist, String> {
    toml::from_str(text).map_err(|e| format!("invalid auto-playlist file: {e}"))
}

pub fn render(def: &AutoPlaylist) -> Result<String, String> {
    toml::to_string_pretty(def).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(field: &str, op: RuleOp, value: &str) -> Rule {
        Rule { field: field.into(), op, value: value.into() }
    }

    #[test]
    fn file_round_trip() {
        let def = AutoPlaylist {
            title: "Recent rock".into(),
            rules: vec![rule("Genre", RuleOp::Contains, "rock")],
            sort: SortSpec { field: "<Date Added>".into(), dir: SortDir::Desc },
            limit: 50,
            ..Default::default()
        };
        let text = render(&def).unwrap();
        assert!(text.contains("match = \"all\""));
        assert_eq!(parse(&text).unwrap(), def);
        // Hand-written minimal files work.
        let min = parse("title = \"x\"\nmode = \"sql\"\nsql = \"SELECT 1 AS track_id\"").unwrap();
        assert_eq!(min.mode, AutoMode::Sql);
        assert!(min.rules.is_empty());
    }

    #[test]
    fn generated_sql_escapes_values() {
        let def = AutoPlaylist {
            rules: vec![rule("Artist", RuleOp::Contains, "O'Brien 100%_")],
            ..Default::default()
        };
        let sql = generate_sql(&def, None).unwrap();
        assert!(sql.starts_with("SELECT DISTINCT t.track_id"));
        assert!(sql.contains("'%O''Brien 100\\%\\_%' ESCAPE '\\'"), "{sql}");
    }

    /// The rule operators against test-fixtures/comparators.json, the table the
    /// JavaScript engine (modules/shared/compare.ts) is held to as well.
    #[test]
    fn operators_match_the_shared_table() {
        #[derive(Deserialize)]
        struct Case {
            values: Vec<String>,
            op: RuleOp,
            value: String,
            expected: bool,
        }
        let text = include_str!("../../test-fixtures/comparators.json");
        let cases: Vec<Case> = serde_json::from_str(text).unwrap();
        for (i, case) in cases.iter().enumerate() {
            let conn = rusqlite::Connection::open_in_memory().unwrap();
            conn.execute_batch(
                "CREATE TABLE track_info (track_id INTEGER);
                 CREATE TABLE tag_values (track_id INTEGER, tag_name TEXT, tag_key TEXT, value_index INTEGER, value TEXT);
                 INSERT INTO track_info VALUES (1);",
            )
            .unwrap();
            for v in &case.values {
                conn.execute("INSERT INTO tag_values VALUES (1, 'Field', 'KEY', 0, ?1)", [v]).unwrap();
            }
            let def = AutoPlaylist { rules: vec![rule("Field", case.op, &case.value)], ..Default::default() };
            let sql = generate_sql(&def, None).unwrap();
            let mut stmt = conn.prepare(&sql).unwrap();
            let found = stmt.exists([]).unwrap();
            assert_eq!(found, case.expected, "case {i}: {:?} {:?} {:?}\n{sql}", case.values, case.op, case.value);
        }
    }

    #[test]
    fn file_fields_take_the_new_operators() {
        let ok = |r: Rule| generate_sql(&AutoPlaylist { rules: vec![r], ..Default::default() }, None).unwrap();
        let sql = ok(rule("<Format>", RuleOp::EndsWith, "3"));
        assert!(sql.contains("t.format LIKE '%3' ESCAPE"), "{sql}");
        let sql = ok(rule("<Bitrate>", RuleOp::In, "128; 320"));
        assert!(sql.contains("t.bitrate = 128 OR t.bitrate = 320"), "{sql}");
        let sql = ok(rule("<Time>", RuleOp::In, "3:25; 200"));
        assert!(sql.contains("t.duration_ms / 1000 = 205 OR t.duration_ms / 1000 = 200"), "{sql}");
        assert!(ok(rule("<Path>", RuleOp::IsNotEmpty, "")).contains("trim(t.path) <> ''"));
        let bad = |r: Rule| generate_sql(&AutoPlaylist { rules: vec![r], ..Default::default() }, None).is_err();
        assert!(bad(rule("<Time>", RuleOp::EndsWith, "5")));
        assert!(bad(rule("Artist", RuleOp::In, " ; ")));
        assert!(bad(rule("<Bitrate>", RuleOp::In, "128; high")));
    }

    /// Tracks of a generated query, on a small library:
    /// 1: `LOVE RATING` = L; 2: `love rating` = L; 3: MP4 freeform = L;
    /// 4: `LOVE RATING` = B; 5: lower-case value l; 6: another field = L;
    /// 7: no tags; 8: several values, one of them L.
    fn favorite_ids(def: &AutoPlaylist, favorite: Option<&FavoriteTag>) -> Vec<i64> {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE track_info (track_id INTEGER);
             CREATE TABLE tag_values (track_id INTEGER, tag_name TEXT, tag_key TEXT, value_index INTEGER, value TEXT);
             INSERT INTO track_info VALUES (1), (2), (3), (4), (5), (6), (7), (8);
             INSERT INTO tag_values VALUES
               (1, 'LOVE RATING', 'LOVE RATING', 0, 'L'),
               (2, 'LOVE RATING', 'love rating', 0, 'L'),
               (3, 'LOVE RATING', '----:com.apple.iTunes:LOVE RATING', 0, 'L'),
               (4, 'LOVE RATING', 'LOVE RATING', 0, 'B'),
               (5, 'LOVE RATING', 'LOVE RATING', 0, 'l'),
               (6, 'RATING', 'RATING', 0, 'L'),
               (8, 'LOVE RATING', 'LOVE RATING', 0, 'B'),
               (8, 'LOVE RATING', 'LOVE RATING', 1, 'L');",
        )
        .unwrap();
        let sql = generate_sql(def, favorite).unwrap();
        let mut stmt = conn.prepare(&sql).unwrap_or_else(|e| panic!("{e}\n{sql}"));
        let rows = stmt.query_map([], |r| r.get::<_, i64>(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    fn love() -> FavoriteTag {
        FavoriteTag { field: "LOVE RATING".into(), value: "L".into() }
    }

    #[test]
    fn the_favorite_rule_uses_the_favorites_tag() {
        let with = |op| AutoPlaylist { rules: vec![rule(FAVORITE_FIELD, op, "")], ..Default::default() };
        assert_eq!(favorite_ids(&with(RuleOp::IsNotEmpty), Some(&love())), vec![1, 2, 3, 8]);
        assert_eq!(favorite_ids(&with(RuleOp::IsEmpty), Some(&love())), vec![4, 5, 6, 7]);
        // Off: both match nothing, rather than "is not set" matching everything.
        assert!(favorite_ids(&with(RuleOp::IsNotEmpty), None).is_empty());
        assert!(favorite_ids(&with(RuleOp::IsEmpty), None).is_empty());
        // Other operators don't apply; names and values are escaped.
        assert!(generate_sql(&with(RuleOp::Is), Some(&love())).is_err());
        assert!(generate_sql(&with(RuleOp::In), None).is_err());
        let odd = FavoriteTag { field: "A%B".into(), value: "it's".into() };
        let sql = generate_sql(&with(RuleOp::IsNotEmpty), Some(&odd)).unwrap();
        assert!(sql.contains("'it''s'") && sql.contains("'----:%:A\\%B' ESCAPE"), "{sql}");
    }

    #[test]
    fn the_favorite_sort_puts_favorites_together() {
        let sorted = |dir| AutoPlaylist { sort: SortSpec { field: FAVORITE_FIELD.into(), dir }, ..Default::default() };
        assert_eq!(favorite_ids(&sorted(SortDir::Desc), Some(&love())), vec![1, 2, 3, 8, 4, 5, 6, 7]);
        assert_eq!(favorite_ids(&sorted(SortDir::Asc), Some(&love())), vec![4, 5, 6, 7, 1, 2, 3, 8]);
        assert_eq!(favorite_ids(&sorted(SortDir::Desc), None), vec![1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn rule_values_are_validated() {
        let bad = |r: Rule| generate_sql(&AutoPlaylist { rules: vec![r], ..Default::default() }, None).is_err();
        assert!(bad(rule("<Time>", RuleOp::LessThan, "soon")));
        assert!(bad(rule("<Date Added>", RuleOp::GreaterThan, "last week")));
        assert!(bad(rule("<Bitrate>", RuleOp::Is, "high")));
        assert!(bad(rule("Artist", RuleOp::Is, " ")));
        assert!(!bad(rule("Artist", RuleOp::IsEmpty, "")));
        assert_eq!(parse_duration_ms("3:25"), Some(205_000));
        assert_eq!(parse_duration_ms("1:02:03"), Some(3_723_000));
        assert_eq!(parse_duration_ms("1.5"), Some(1_500));
        assert_eq!(parse_duration_ms("1:"), None);
    }
}
