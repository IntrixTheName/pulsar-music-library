//! Favorite tracks: the tag that marks a track as a favorite (Settings →
//! Library → Tags → Favorites). Starring a track writes that tag into the
//! file through `tag_writer`; un-starring removes it.

use crate::config::{FavoritesConfig, FavoritesMode};
use crate::library::tag_writer::field_name;

/// Pulsar's own favorite tag: `TXXX:FAVORITE` (ID3v2), `FAVORITE` (Vorbis
/// comments, APE), `----:com.apple.iTunes:FAVORITE` (MP4).
pub const PULSAR_FIELD: &str = "FAVORITE";
/// The value Pulsar writes for a favorite.
pub const PULSAR_VALUE: &str = "1";

/// The custom field and value that mark a favorite, e.g. (`FAVORITE`, `1`)
/// or MusicBee's (`LOVE RATING`, `L`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteTag {
    /// Custom field name, without any MP4 freeform prefix.
    pub field: String,
    pub value: String,
}

impl FavoriteTag {
    /// `None` when favorites are off (or the custom tag isn't set).
    pub fn from_config(config: &FavoritesConfig) -> Option<Self> {
        match config.mode {
            FavoritesMode::Off => None,
            FavoritesMode::Pulsar => Some(Self {
                field: PULSAR_FIELD.into(),
                value: PULSAR_VALUE.into(),
            }),
            FavoritesMode::Custom => (!config.tag.is_empty() && !config.value.is_empty()).then(|| Self {
                field: config.tag.clone(),
                value: config.value.clone(),
            }),
        }
    }

    /// Whether a native key (as stored in `track_tags`) is this field in any
    /// format. Field names compare ASCII case-insensitively, like Vorbis comments.
    pub fn matches_key(&self, key: &str) -> bool {
        field_name(key).eq_ignore_ascii_case(&self.field)
    }

    /// A track is a favorite when the field has exactly the favorite value
    /// (case-sensitive), among its values.
    pub fn is_favorite(&self, tags: &[(String, String)]) -> bool {
        tags.iter().any(|(k, v)| self.matches_key(k) && *v == self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn favorites_match_the_field_in_every_format() {
        let love = FavoriteTag { field: "LOVE RATING".into(), value: "L".into() };
        assert!(love.is_favorite(&pairs(&[("LOVE RATING", "L")])));
        assert!(love.is_favorite(&pairs(&[("love rating", "L")])));
        assert!(love.is_favorite(&pairs(&[("----:com.apple.iTunes:LOVE RATING", "L")])));
        assert!(!love.is_favorite(&pairs(&[("LOVE RATING", "B")])));
        assert!(!love.is_favorite(&pairs(&[("LOVE RATING", "l")])));
        assert!(!love.is_favorite(&pairs(&[("RATING", "L")])));
    }

    #[test]
    fn config_modes() {
        let mut c = FavoritesConfig::default();
        assert_eq!(FavoriteTag::from_config(&c), None);
        c.mode = FavoritesMode::Pulsar;
        assert_eq!(FavoriteTag::from_config(&c).unwrap().field, "FAVORITE");
        c.mode = FavoritesMode::Custom;
        assert_eq!(FavoriteTag::from_config(&c), None, "custom tag not chosen yet");
        c.tag = "LOVE RATING".into();
        c.value = "L".into();
        assert_eq!(FavoriteTag::from_config(&c).unwrap().value, "L");
    }
}
