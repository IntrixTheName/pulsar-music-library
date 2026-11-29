# Configuration file (config.toml)

All user settings are stored in a human-readable [TOML](https://toml.io) file:

| OS | Path |
|---|---|
| Windows | `%APPDATA%\Pulsar\config.toml` |
| Linux | `~/.config/Pulsar/config.toml` |

Pulsar writes it about half a second after a change (and on exit). You can edit it by hand **while Pulsar is closed**; edits made while it runs are overwritten.

Tag names and the Group/Sort switches are *not* here; they live in the library database (see [Data storage](data-storage.md)).

## Robustness

- **Missing settings** take their defaults, so a file from an older version, or one with only a few lines, works.
- **Unreadable file** (invalid TOML): Pulsar copies it to `config.toml.bak`, starts with defaults, and writes a fresh file.
- **Out-of-range values** are corrected on load: an invalid `accent` becomes the default purple, ReplayGain dB values are clamped to −15…+15, duplicate artwork sources and blank or duplicate folder image names are dropped (an empty name list becomes the default). Display settings likewise: an unknown `library_view` becomes `"albums"`, `max_columns` is clamped to 1–4, an empty `main_fields` becomes `["Title"]`, duplicate or blank columns are dropped, column widths are clamped to 32–1200, and an empty column list becomes the default.
- Module ids in `[modules]` that aren't valid ids are dropped, duplicates removed, `library` and `playlists` added to the order when missing, and they are never listed in `enabled` (they are always on).
- `version` is the file format version (currently `2`). A file without it is treated as the current version.

## Fields

Library display settings use **fields**: a tag name exactly as shown in Settings → Library → Tags (case-sensitive, e.g. `"Title"`, `"Album Artist"`, `"Grouping"`), or a file field in angle brackets: `"<Favorite>"`, `"<Time>"`, `"<Format>"`, `"<Bitrate>"`, `"<Date Added>"`, `"<File Name>"`, `"<Path>"`. A tag name that doesn't exist simply shows nothing.

## Full example with defaults

```toml
version = 2

[library]
watched_folders = ["D:\\Music"]       # scanned recursively
art_sources = ["embedded", "folder"] # artwork sources in order of preference; leave one out to disable it
art_file_names = ["cover", "folder", "front", "album", "albumart"]  # folder images, without extension

[library.favorites]
mode = "off"                         # off | pulsar | custom
tag = ""                             # custom: the field name, e.g. "LOVE RATING"
value = ""                           # custom: the value that means favorite, e.g. "L"

[playback]
volume = 0.8                         # 0.0–1.0 slider position (output level = volume²)
muted = false
output_device = ""                   # "" = system default; otherwise the device name
mode = "sequential"                  # sequential | repeat_all | repeat_one | shuffle

[playback.replaygain]
mode = "auto"                        # off | track | album | auto
preamp_db = 0.0                      # -15..15, added to tagged gain
untagged_db = 0.0                    # -15..15, gain for untagged tracks
prevent_clipping = true

[ui]
theme = "dark"                       # dark | light
accent = "#8b5cf6"                   # accent color as #rrggbb (Purple)
window_x = 100                       # window position in physical pixels; omit to let the OS place it
window_y = 100
window_width = 1400
window_height = 900
window_maximized = false
panel_left_width = 220               # sidebar (160–520)
panel_right_width = 280              # queue / help panel (180–600)
panel_bottom_height = 80             # transport bar (64–160)
library_group_by = "Artist"          # tag name the Library sidebar groups by
library_sort_by = "Album Artist"     # Albums view block order: a tag name, or "<Date Added>" (newest first)
library_view = "albums"              # albums | tracks
setup_complete = false               # the first-run welcome was finished or skipped

[ui.albums_view]
show_track_number = true
main_fields = ["Title"]              # normal font
secondary_fields = ["Artist"]        # smaller, dimmed font
right_fields = ["<Time>"]            # right-aligned
max_columns = 3                      # 1–4 track columns beside the artwork

[ui.tracks_view]
sort_field = "Artist"                # "" = library order (album artist, album, disc, track)
sort_dir = "asc"                     # asc | desc

[[ui.tracks_view.columns]]           # one block per column, left to right
field = "Title"
width = 280                          # pixels

[[ui.tracks_view.columns]]
field = "Artist"
width = 200

[[ui.tracks_view.columns]]
field = "Album"
width = 200

[[ui.tracks_view.columns]]
field = "Track Number"
width = 44

[[ui.tracks_view.columns]]
field = "Year"
width = 56

[[ui.tracks_view.columns]]
field = "<Time>"
width = 60

[[ui.tracks_view.columns]]
field = "<Format>"
width = 64

[playlists]
folder = ""                          # "" = <data dir>/Pulsar/playlists
refresh_on_startup = true            # re-run auto-playlist queries at startup
refresh_after_scan = true            # ... and after every library scan

[modules]
order = ["library", "playlists"]   # nav-bar order: built-ins and module ids
enabled = []                         # ids of the add-on modules that are on
trust_acknowledged = false           # the one-time "only modules you trust" warning was confirmed

[modules.export_roots]               # destination folders modules may write to (Sync)
# sync = [{ id = "3f2a9c...", path = 'E:\Music' }]

[updates]
check_on_startup = false             # ask GitHub for the latest release when Pulsar starts
skipped_version = ""                 # a version whose notice you chose to skip
```

## Section reference

### `[library]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `watched_folders` | list of paths | `[]` | Edited in Settings → Library |
| `art_sources` | list | `["embedded", "folder"]` | `embedded` and/or `folder`, first wins; `[]` = no artwork |
| `art_file_names` | list of names | `["cover", "folder", "front", "album", "albumart"]` | Folder image names without extension, case-insensitive, in order of preference |

### `[library.favorites]`

Which tag marks [favorite](../library/favorites.md) tracks (Settings → Library → Tags).

| Key | Type | Default | Notes |
|---|---|---|---|
| `mode` | string | `"off"` | `off` (no stars, no writes), `pulsar` (`FAVORITE` = `1`), `custom` (`tag` = `value`) |
| `tag` | string | `""` | `custom` only: a custom field name (TXXX description, Vorbis field, MP4 freeform name). Standard fields and 4-character frame-like names are refused |
| `value` | string | `""` | `custom` only: the value that means favorite, case-sensitive |

A `custom` entry whose tag Pulsar can't write, or without a value, turns favorites off when the file is loaded (noted in the log).

### `[playback]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `volume` | number 0–1 | `0.8` | Slider position; the output level is its square |
| `muted` | bool | `false` | |
| `output_device` | string | `""` | Device name as listed in Settings → General → Playback |
| `mode` | string | `"sequential"` | `sequential`, `repeat_all`, `repeat_one`, `shuffle` |

### `[playback.replaygain]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `mode` | string | `"auto"` | `off`, `track`, `album`, `auto` (see [ReplayGain](../playback/README.md#replaygain)) |
| `preamp_db` | number −15…15 | `0.0` | Added to the gain of tagged tracks |
| `untagged_db` | number −15…15 | `0.0` | Gain for tracks without ReplayGain tags |
| `prevent_clipping` | bool | `true` | Use the peak tag (or a limiter) to avoid clipping |

### `[ui]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `theme` | string | `"dark"` | `dark` or `light` |
| `accent` | string | `"#8b5cf6"` | Accent color, `#rrggbb` (`#rgb` is expanded) |
| `window_x`, `window_y` | integer | (absent) | Ignored if the position is off every connected screen; the window is then centered |
| `window_width`, `window_height` | integer | `1400`, `900` | Physical pixels |
| `window_maximized` | bool | `false` | |
| `panel_left_width` | integer | `220` | Kept within 160–520 when dragging |
| `panel_right_width` | integer | `280` | Kept within 180–600 when dragging |
| `panel_bottom_height` | integer | `80` | Kept within 64–160 when dragging |
| `library_group_by` | string | `"Artist"` | Falls back to Album if the tag isn't available |
| `library_sort_by` | string | `"Album Artist"` | Tag name or `"<Date Added>"`; falls back to Album |
| `library_view` | string | `"albums"` | `albums` or `tracks` |
| `setup_complete` | bool | `false` | Set when the first-run welcome is finished or skipped, and at startup when a folder is already watched. Set it to `false` and remove every watched folder to see the welcome again. |

### `[ui.albums_view]`

| Key | Type | Default |
|---|---|---|
| `show_favorites` | bool | `true` |
| `show_track_number` | bool | `true` |
| `main_fields` | list of fields (at least one) | `["Title"]` |
| `secondary_fields` | list of fields | `["Artist"]` |
| `right_fields` | list of fields | `["<Time>"]` |
| `max_columns` | integer 1–4 | `3` |

### `[ui.tracks_view]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `sort_field` | field or `""` | `"Artist"` | A tag whose Sort switch is off is ignored (library order) |
| `sort_dir` | string | `"asc"` | `asc` or `desc` |
| `columns` | list of `{ field, width }` | 7 columns, see example | Width in pixels, 32–1200; each field at most once |

### `[playlists]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `folder` | path | `""` | Playlist folder; `""` = `playlists` next to the library database. Must be an absolute path. |
| `refresh_on_startup` | bool | `true` | |
| `refresh_after_scan` | bool | `true` | |

### `[modules]`

[Add-on modules](../modules/README.md), as set in Settings → General → Modules. A module's own settings are not here; they are in its data folder (see [Data storage](data-storage.md)).

| Key | Type | Default | Notes |
|---|---|---|---|
| `order` | list of ids | `["library", "playlists"]` | Nav-bar order. Ids of modules that are no longer installed are kept, so a reinstalled module returns to its place. |
| `enabled` | list of ids | `[]` | Add-on modules that are on. A module that can't be loaded stays listed but doesn't run. |
| `trust_acknowledged` | bool | `false` | Set when the trust warning is confirmed the first time a module is turned on. |
| `export_roots` | table: module id → list of `{ id, path }` | empty | Folders outside the library a module may write to, each picked by you in a folder dialog ([Sync](../modules/sync.md)). Removing an entry stops the module writing there; the files stay. A folder that is inside a watched folder is refused when used. |

### `[updates]`

The opt-in update check, as set in Settings → General → Updates.

| Key | Type | Default | Notes |
|---|---|---|---|
| `check_on_startup` | bool | `false` | Ask GitHub for the latest release a few seconds after starting. Pulsar makes no network requests unless this is on or you choose Check now. |
| `skipped_version` | string | `""` | A version whose status bar notice you chose to skip, e.g. `"0.6.0"`. A newer version is shown again. |
