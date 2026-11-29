# Settings

Settings is a built-in module. Open it with the **gear** at the bottom of the nav bar, or **Ctrl+,** from anywhere.

| Area | Shows |
|---|---|
| Left sidebar | The categories, as a tree |
| Main panel | The selected category's settings; its heading shows where you are, e.g. "Library › Tags" |
| Right panel | **About this setting**: a description of the setting under the mouse pointer or keyboard focus. With nothing pointed at, it describes the category. |

The descriptions are kept short; the details behind them are on the pages linked from each section below. Changes apply immediately; there is no Save button. **Escape** (when not typing in a field) returns to the module you came from; so does clicking another module in the nav bar. The status strip's "skipped / with warnings" link opens Settings → Library.

Most settings are stored in [config.toml](../reference/config-file.md); tag names and Group/Sort switches are stored in the library database.

## The category tree

Categories have two levels. A **parent** is a module (General covers the core app, which has no nav bar entry of its own) and holds settings for the whole module; its **children** hold one group of functionality. Parents are shown in bold; children are indented below their parent, joined to it by a thin guide line. The **›** arrow next to a parent folds its children away or shows them again. Clicking a parent that has no settings of its own (General) opens its first child.

| Parent | Children | Page |
|---|---|---|
| **General** | [Playback](#general--playback), [Personalization](#general--personalization), [Modules](#general--modules), [Updates](#general--updates) | (opens Playback) |
| **[Library](#library)** | [Tags](#library--tags), [Library Views](#library--library-views) | Watched folders, scanning, artwork, last scan |
| **[Playlists](#playlists)** | | Playlist folder, auto-playlist refresh |
| **An add-on module** | | [Its own settings](#add-on-module-groups), one group per module that has any |

## General → Playback

**Output device**: "System default" or a specific device. A saved device that isn't connected stays in the list, marked "(not connected)", and Pulsar uses the system default meanwhile. See [Audio output](../playback/README.md#audio-output).

**Volume leveling (ReplayGain)**: plays tracks at a similar loudness using ReplayGain values stored in their tags. See [ReplayGain](../playback/README.md#replaygain) for how it works.

| Setting | Default | Meaning |
|---|---|---|
| Mode | Auto | **Off**: play files as they are. **Track**: each track's own gain. **Album**: album gain, keeping loudness differences within an album. **Auto**: album gain only when the whole queue is one album, track gain otherwise. |
| Pre-amp | 0 dB | Added to the gain of tagged tracks (−15 to +15 dB) |
| Untagged tracks | 0 dB | Gain for tracks without ReplayGain tags (−15 to +15 dB) |
| Prevent clipping | On | Lower the gain so a track's peak doesn't exceed full scale; tracks without a peak tag are limited sample by sample |

Double-click a slider to reset it to 0 dB. Changes reach the playing track within half a second.

Volume, mute and playback mode are set from the transport bar and remembered automatically.

## General → Personalization

**Theme**: Dark or Light. Applies immediately.

**Accent color**: the color of highlights (selected rows, buttons, sliders, the playing track). Pick a preset (**Purple**, the default, **Seafoam**, **Orange**, **Blue**) or **Custom** for any color. Hover and selection shades are derived from the accent for each theme, and text on accent-colored buttons switches between white and dark to stay readable.

## General → Modules

The installed [add-on modules](../modules/README.md), plus the built-in Library and Playlists.

**The table**: tick **On** to turn a module on, untick it to turn it off. Turning a module off removes its views, menu items and settings group at once, but keeps its settings and data. Library and Playlists are always on. The order of the rows is the order of the nav bar: drag a row or use its ↑/↓ buttons (Settings always stays at the bottom). The **Status** column shows Built in, Loaded, Off, Error (the reason is shown under the module's name) or Needs a newer Pulsar; modules with an error can't be turned on. Modules that ship with Pulsar carry an **Official** badge ([Now Playing](../modules/now-playing.md), [Library Health](../modules/library-health.md)); a module in your folder with the same id as an official one replaces it and is marked **Replaces official**, with the version Pulsar includes and a **Revert to bundled** button that moves your copy to the recycle bin. The first time you turn on a module, Pulsar asks you to confirm that you trust its author.

**Modules folder**: where modules are installed. **Install from zip…** checks a module's zip, shows what it holds and installs it after you confirm ([details](../modules/README.md#installing-a-module)). **Open modules folder** shows it in your file manager; **Reload modules** looks for new, changed or removed modules and restarts the ones that are on.

Stored in `[modules]` in [config.toml](../reference/config-file.md#modules).

## General → Updates

**This version**: the version of Pulsar you're running, with a link to the Releases page.

**Check for a new version when Pulsar starts** (off by default): a few seconds after starting, Pulsar asks GitHub for the latest release and compares it with this version. **Check now** does the same at once, whether or not the box is ticked. A check is one request to GitHub; nothing else is sent, and GitHub sees your IP address as with any web request. It is the only time Pulsar itself connects to the internet.

When a newer version exists, the status bar says **Pulsar x.y.z is available** (the × hides it until Pulsar restarts) and this page offers **Release notes and download**, which opens the release page in your browser, and **Skip this version**, which hides the notice until an even newer version comes out. Pulsar doesn't download or install anything: install the new version over this one, and your library, settings and modules are kept. Pre-releases and drafts are never offered.

To follow releases without the check, use GitHub's **Watch → Custom → Releases** on the repository, or subscribe to its [releases feed](https://github.com/IntrixTheName/pulsar-music-library/releases.atom) in a feed reader.

Stored in `[updates]` in [config.toml](../reference/config-file.md#updates).

## Library

**Watched folders.** The folders Pulsar scans (with all subfolders). **Add folder…** opens a folder picker and scans it; **Remove** takes a folder and its tracks out of the library without touching the files.

**Scanning.**

- **Rescan now**: look for new, changed and deleted files. Quick when little changed. Disabled while a scan is running or when there are no folders.
- **Force rescan…** (red): reset the library database, the artwork cache and tag settings and scan everything again, after a confirmation. See [Force rescan](../library/scanning.md#force-rescan).

**Artwork.** See [Artwork](../library/scanning.md#artwork).

| Setting | Default | Meaning |
|---|---|---|
| Source | Embedded, then folder image | Where artwork comes from and which wins when a track has both: *Embedded, then folder image*, *Folder image, then embedded*, *Embedded only*, *Folder image only*, or *No artwork*. Applies immediately. |
| Folder image names | cover, folder, front, album, albumart | File names (without extension, any case) that count as folder artwork, in order of preference, separated by commas. Changing the list starts a rescan. |

**Last scan.** Files the most recent scan skipped or imported with warnings, with reasons. **Show session log** lists every problem since Pulsar started. See [The scan report](../library/scanning.md#the-scan-report).

## Library → Tags

**Favorites.** Which tag marks favorite tracks (see [Favorites](../library/favorites.md)):

| Favorites tag | Meaning |
|---|---|
| **Off** (default) | No stars; Pulsar never writes to your files |
| **Pulsar tag (FAVORITE = 1)** | Starring writes the custom field `FAVORITE` = `1` |
| **A tag from my library…** | Pick a custom tag found in your files (e.g. MusicBee's Love, `LOVE RATING`) and the **Value** that means favorite (pre-filled with its most common value), then **Apply**. Standard fields such as Title are not offered. |

Changing the choice applies immediately (no rescan) and doesn't move existing stars.

**Tag names.** The tag table: every tag key found in your files and the name it is shown under. See [Tags](../library/tags.md) for the concepts.

| Column | Meaning |
|---|---|
| Name | The name used in the Library. Click to edit; Enter or clicking away saves, Escape cancels; clear it or click **Reset** to restore the default. Names feeding the built-in fields (Title, Artist, ...) can't be changed. |
| Tag key | The key as stored in files. **+N** means N other keys share this name (hover to see which). |
| Tracks | Number of tracks with a value for this key |
| Group | Offer this name in the sidebar's Group by list |
| Sort | Offer this name in the Albums view's Sort by list, and allow sorting the Tracks view by its column |
| Example value | The most common value of this key in your library |

Group and Sort apply to every key with the same name.

**Filter tags…** narrows the table by name, key or example value. **Show tags not in library** also lists the built-in definitions that no track uses yet (greyed out).

## Library → Library Views

How the Library's [views](../library/views.md) present tracks. The view itself is picked with the **View** dropdown above the Library list. Each view has its own section, headed with the view's name and separated from the next by a line; every section ends with a **Reset to default** button.

### Albums

| Setting | Default | Meaning |
|---|---|---|
| Track number | On | Show the track number at the start of each entry (as written when it isn't a number, e.g. `A1`). Albums with several discs show a header above each disc whether or not this is on. |
| Favorites | On | Show the favorite star before each entry. Only available while a favorites tag is chosen in Library → Tags. |
| Main | Title | Fields in the normal font. At least one is required. |
| Secondary | Artist | Fields after the main ones, in the smaller dimmed font. May be empty. |
| Right-aligned | Time | Fields at the right edge. May be empty. |
| Track columns | Up to 3 | Maximum number of track columns beside the artwork (1–4). Fewer are used when the panel is narrow. |

Each field list shows its fields as chips: **‹ ›** move a field, **×** removes it, and **Add field…** adds one (file fields such as Time, Format, Path, or any tag in your library). Several fields in one list are joined with ` · `.

**Preview** shows one entry with the current settings, using the playing track (or the first track in the library). **Reset to default** restores the table above.

### Tracks

A table of the Tracks view's columns, left to right:

- **Width (px)**: type an exact width (32–1200).
- **↑ / ↓**: move the column left / right.
- **Remove**: hide it (at least one column must remain).
- **Add column…**: add any file field or tag in your library.

**Sort by** picks the sort column (only columns whose tag has **Sort** checked in Tags, plus file fields) or **Library order** (album artist, album, disc, track), and the direction. Clicking a column header in the Tracks view does the same.

**Reset to default** restores the columns (Title, Artist, Album, #, Year, Time, Format at their default widths) and the sort order (Artist, ascending). To reset only the columns, right-click a column header in the Tracks view → **Reset columns to default**.

Columns can also be resized, reordered and toggled directly on the Tracks view header; see [Changing columns](../library/views.md#changing-columns). Playlists use the same columns.

## Playlists

Settings for the [Playlists module](../playlists/README.md).

**Playlist folder.** Where playlist files are kept (default: a `playlists` folder next to the library database, see [Data storage](../reference/data-storage.md)). **Choose folder…** picks another folder; **Use default folder** goes back. Existing playlists are not moved when you switch.

**Auto-playlists.**

| Setting | Default | Meaning |
|---|---|---|
| Refresh when Pulsar starts | On | Run every auto-playlist's query at startup |
| Refresh after every library scan | On | Run them again after each scan, so new, changed and removed tracks show up |

**Refresh all now** runs every auto-playlist's query immediately.

## Add-on module groups

Each add-on module that is on and has settings gets its own parent at the bottom of the tree, named after the module. Its page shows the settings the module declares, drawn and explained like Pulsar's own (point at one for its description), with **Reset to default** when any differs from its default, then any page the module adds itself, and the module's version and author. The values are stored in `settings.json` in the module's data folder, not in config.toml. See [A module's settings](../modules/README.md#a-modules-settings).
