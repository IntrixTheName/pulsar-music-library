# Pulsar documentation

Pulsar is a desktop music player and library manager for Windows and Linux. These pages describe the app **as it currently works** (v0.5 in development). When the app changes, the documentation changes with it.

## Where to start

- **New to Pulsar?** Read [Getting started](getting-started/README.md): install or build the app, add your music folder, and play something.
- **Want to know what a button or setting does?** See the module pages below, or open Settings: the right-hand panel describes whatever setting you point at.
- **Want more features?** [Add-on modules](modules/README.md) add views and tools; [the module API reference](modules/api-reference.md) explains how to write one.
- **Power user?** The [Reference](reference/) section covers the config file, where data is stored, every keyboard shortcut, and troubleshooting.

## Modules

Pulsar's window is organized into modules, picked from the narrow nav bar on the far left.

| Module | What it covers |
|---|---|
| [Library](library/README.md) | Browsing and filtering your music: the sidebar, search, the Albums and Tracks views, scanning, and how tags are read |
| [Playback](playback/README.md) | The transport bar, the play queue, playback modes, media keys and audio output (shared by every module) |
| [Playlists](playlists/README.md) | Manual playlists and auto-playlists (rules or SQL), kept as files in a playlist folder |
| [Settings](settings/README.md) | Every setting, category by category |

Official modules that ship with Pulsar ([Now Playing](modules/now-playing.md), [Library Health](modules/library-health.md), [Lyrics](modules/lyrics.md), [Tag Editor](modules/tag-editor.md), [Artwork Manager](modules/artwork-manager.md), [Library Manager](modules/library-manager.md), [ReplayGain](modules/replaygain.md), [Sync](modules/sync.md)) and add-on modules installed by you join the nav bar too once turned on; see [Add-on modules](modules/README.md).

## Library pages

- [Library overview](library/README.md): layout, sidebar grouping, search, selection, playing tracks
- [Views: Albums and Tracks](library/views.md): the View dropdown, album blocks, track entries, columns and sorting
- [Scanning and watched folders](library/scanning.md): what Pulsar reads, when it rescans, Force rescan, the scan report
- [Tags](library/tags.md): how tags are read and named, multi-value tags, the Group and Sort switches
- [Favorites](library/favorites.md): starring tracks, the favorites tag, and how Pulsar writes to your files safely

## Playlists pages

- [Playlists](playlists/README.md): the sidebar, manual playlists, auto-playlists, adding tracks, saving order
- [Auto-playlist SQL reference](playlists/sql-reference.md): the views SQL mode can query, rules and safety limits

## Add-on modules

- [Add-on modules](modules/README.md): installing, turning on and ordering modules, their settings and data, what they can do
- [Now Playing](modules/now-playing.md) (official): the player view, its layouts, synced lyrics and custom views
- [Library Health](modules/library-health.md) (official): the tag consistency report and its checks
- [Lyrics](modules/lyrics.md) (official): editing, syncing and versions of lyrics, .lrc import/export
- [Tag Editor](modules/tag-editor.md) (official): the Tags panel, the Batch grid, the Detail view, undo, what each format can store
- [Artwork Manager](modules/artwork-manager.md) (official): albums by artwork state, embedding, resizing and removing covers, folder images
- [Library Manager](modules/library-manager.md) (official): moving files by their tags with a path template, and the Inbox for new files
- [ReplayGain](modules/replaygain.md) (official): measuring loudness and writing ReplayGain tags, previewing old and new values first
- [Sync](modules/sync.md) (official): sync profiles, selection, transforms, path templates, what is written and deleted
- [Module API reference](modules/api-reference.md): writing a module (manifest, the `pulsar` object, events, jobs, UI hooks, building with TypeScript)
- [Module styling](modules/styling.md): the stable `pulsar-*` classes and theme variables for module UIs

## Reference

- [Keyboard shortcuts](reference/keyboard-shortcuts.md)
- [Configuration file (config.toml)](reference/config-file.md)
- [Data storage and recovery](reference/data-storage.md)
- [Troubleshooting](reference/troubleshooting.md)

## Releases

- [v0.5.0 release notes](releases/v0.5.0.md) (draft): what's new, and updating from 0.4

## Terms used in these pages

- **Library**: the music Pulsar knows about, read from your watched folders.
- **Watched folder**: a folder you added in Settings → Library. Pulsar scans it and all its subfolders.
- **Tag**: a piece of information stored inside a music file (title, artist, a custom field, ...).
- **Tag key**: how a tag is stored in a particular file format, e.g. `TPE1` (ID3) or `ARTIST` (Vorbis). Several keys can share one **name** ("Artist").
- **Field**: something a view can show: a tag name, or a file property such as Time or Format.
- **Module**: a top-level area of the app chosen in the nav bar (Library, Playlists, Settings), or an **add-on module** you install yourself (JavaScript using Pulsar's module API), which may add a nav-bar view, menu items, a panel or just work in the background.
