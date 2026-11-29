# Add-on modules

Modules add features to Pulsar without being part of the core app: a new view in the nav bar, extra items in right-click menus, a panel beside the queue, a background tool that reacts to what you play, and so on. Library and Playlists are built-in modules. **Official modules** ship with Pulsar, and you can install others yourself; all of them are **off until you turn them on**.

This page covers installing and managing modules. To write one, see the [module API reference](api-reference.md).

## Installing a module

A module is a folder holding a `module.toml` file and some JavaScript. Most come as a `.zip` file.

**From a zip:**

1. Open **Settings → General → Modules** and choose **Install from zip…**.
2. Pick the zip. Pulsar checks it before installing anything and shows the module's name, version and author. `module.toml` may be at the top of the zip or inside one folder (as in GitHub's "Download ZIP").
3. Choose **Install**. The module appears in the list, switched off.
4. Tick its **On** box.

A zip is refused if a file in it would land outside the module's folder, if it contains links, if it unpacks to more than 100 MB, or if the module is broken or needs a newer Pulsar; the message says which. If the module is already installed, Pulsar asks before replacing it: the old copy goes to the recycle bin, and the module's settings and data are kept. If the zip holds a module with the same id as an [official module](#official-modules), Pulsar warns that your copy will replace the official one and stop updating with Pulsar.

**By hand:**

1. Choose **Open modules folder**. The folder is:
   - Windows: `%APPDATA%\Pulsar\modules`
   - Linux: `~/.config/Pulsar/modules`
2. Put the module's folder there, so that the folder (e.g. `listen-log`) sits directly in `modules` with its `module.toml` inside it.
3. Back in Pulsar, choose **Reload modules**, then tick the module's **On** box.

The first time you turn on a module, Pulsar asks you to confirm that you trust it. Modules run inside Pulsar with the same access as Pulsar itself (see [What a module can do](#what-a-module-can-do)), so only install modules from authors you trust. The warning is shown once.

### Official modules

Official modules come with Pulsar: they are installed with the app, update with it, and are listed in Settings → General → Modules with an **Official** badge. Like any module they are off until you tick **On**. They use only the public module API, the same one available to everyone.

| Module | What it does |
|---|---|
| [Now Playing](now-playing.md) | A large player view: Album Art, Karaoke (synced lyrics), a Detail dashboard, a Jukebox turntable of the queue, or a Queue with artwork, plus views you write yourself. |
| [Library Health](library-health.md) | A report of tag inconsistencies: spelling variants, mixed album tags, track number gaps, doubled lyrics, missing artwork or ReplayGain, likely duplicates, scan problems. Add reports of your own, and fix single-field findings with Quick Resolve. |
| [Lyrics](lyrics.md) | View and edit lyrics, sync them line by line while the song plays, keep several versions (MP3: language + description), import and export `.lrc` files. |
| [Tag Editor](tag-editor.md) | Edit tags (standard and custom fields) of the selected tracks in a Tags tab beside the queue, or of many tracks at once in a grid, and move values between tag keys; every save can be undone. A Detail view lists every tag in a file. |
| [Artwork Manager](artwork-manager.md) | Albums with missing, mixed or small artwork; embed, replace, remove, retype and resize embedded covers; save or extract folder images. |
| [Library Manager](library-manager.md) | Organize your music files into folders from their tags, and triage new files from an Inbox folder into the library. Nothing moves until you ask, and Pulsar confirms each run. |
| [ReplayGain](replaygain.md) | Measure the loudness of tracks and albums and write ReplayGain tags, previewing old and new values first. Tags only: the audio never changes. |
| [Sync](sync.md) | Keep copies of your library, or parts of it, in other folders (a phone's card, a USB drive): selected by playlists or SQL, converted and re-tagged on the copy, organized by a path template; only what changed is copied again. |

Official modules live in a read-only folder inside Pulsar's installation, not in your modules folder. If your modules folder holds a module with the **same id** as an official one, yours is used instead and the list shows **Replaces official** next to it, with the version Pulsar includes. Your copy always wins, even when Pulsar's is newer, until you choose **Revert to bundled** next to it: that moves your copy to the recycle bin and uses Pulsar's own copy again. The module's settings and data are kept.

#### Module updates between Pulsar releases

Each official module has its own version number. A fix to a module usually comes with the next Pulsar release, but it can also be published on its own:

- The [**Modules**](https://github.com/IntrixTheName/pulsar-music-library/releases/tag/modules) release on GitHub has the newest version of each official module as `pulsar-module-<id>.zip`, with a table of versions and the Pulsar version each one needs. Install one with **Install from zip…** to get a fix before the next Pulsar release. It becomes your copy: it replaces the bundled module and no longer updates with Pulsar, so choose **Revert to bundled** once your Pulsar includes the fix.
- [**Modules - Archive**](https://github.com/IntrixTheName/pulsar-music-library/releases/tag/modules-archive) keeps the last three versions each module replaced, to work around a problem in a newer one. An older version keeps the module's settings and data, but may not read data that a newer version wrote.
- Changes that could break something wait for the next Pulsar minor release (0.6, 0.7, …). A module that needs a newer Pulsar than yours says so and can't be installed or turned on.

### Example modules

The repository's `examples/modules/` folder holds two small reference modules for module authors. They aren't attached to releases; copy a folder into your modules folder (or zip it and use Install from zip) to try one. `pulsar.d.ts` (the API's TypeScript types) is its own asset on each GitHub release.

- **Listen Log** keeps a private log of what you listen to (`listens.jsonl` in its data folder). It has no view of its own, only settings: how much of a track counts as a listen, and whether skipped tracks count.
- **Now Playing (basic)** (`now-playing-basic`) is the first, plain-JavaScript version of the player view: large artwork over a blurred backdrop, progress and controls, and a panel with what's up next, the lyrics or the comment. Shortcut **Ctrl+Shift+B**. The official Now Playing module grew out of it.

## Managing modules

**Settings → General → Modules** lists the built-in modules and every module in the modules folder:

| Column | Meaning |
|---|---|
| On | Whether the module runs. Library and Playlists are always on. |
| Name | The module's name, its description, and the reason it can't load (if any). |
| Version, Author | From the module's `module.toml`. |
| Status | **Built in**, **Loaded** (running), **Off**, **Error** (it can't be loaded or it failed while starting; the reason is shown under its name), or **Needs a newer Pulsar** (it was written for a newer module API or a newer version of Pulsar; the reason is shown under its name). |

An **Official** badge marks modules that ship with Pulsar; **Replaces official** marks a module in your folder that takes the place of an official one; it has a **Revert to bundled** button.

- **Order.** The list order is the nav-bar order. Drag a row, or use its ↑/↓ buttons. Modules without a view of their own don't appear in the nav bar, and Settings always stays at the bottom.
- **Turning a module off** removes its views, menu items, panels, shortcuts and Settings group at once, without restarting. Its settings and data are kept, so turning it back on picks up where it left off.
- A module with **Error** or **Needs a newer Pulsar** can't be turned on. A module that was on keeps its tick if it later breaks, so you can see and fix the problem, or turn it off.
- **Reload modules** re-reads the modules folder: new modules appear, removed ones disappear, and the modules that are on are restarted with their current files. Use it after installing or updating a module.
- **Removing a module:** turn it off, then delete its folder and choose Reload modules. Its data folder is kept (see below); delete that too if you don't want it. Official modules can't be removed, only turned off.

### A module's settings

A module that has settings gets its own group in the Settings tree, below Playlists, named after the module. Its settings look and work like Pulsar's own: point at one to see what it does in the right-hand panel. **Reset to default** restores the values from the module's `module.toml`. Some modules add a page of their own below their settings.

## Where module data is kept

| What | Windows | Linux |
|---|---|---|
| Installed modules | `%APPDATA%\Pulsar\modules\<id>\` | `~/.config/Pulsar/modules/<id>/` |
| Official modules (read-only) | `modules\<id>\` in Pulsar's installation folder | `modules/<id>/` in Pulsar's resource folder (e.g. `/usr/lib/Pulsar/modules`) |
| A module's settings and data | `%APPDATA%\Pulsar\module-data\<id>\` | `~/.local/share/Pulsar/module-data/<id>/` |
| Which modules are on, nav order | `[modules]` in `config.toml` | same |

A module's settings are in `settings.json` in its data folder; everything else there belongs to the module (Listen Log's `listens.jsonl`, for example). Updating or deleting the module folder never touches its data folder.

## What a module can do

Modules use Pulsar's module API. Through it, a module can:

- read the library: tracks, all of their tags, lyrics (with timed lines), albums as Pulsar groups them, artwork, search, and read-only SQL queries over the same views as auto-playlist SQL;
- measure the loudness of library tracks (ReplayGain);
- follow and control playback and the queue;
- react to events (track changes, scans, favorites, …);
- keep settings and files in its own data folder;
- star tracks, and write tags (custom fields such as `LOVE RATING`, and standard fields such as Title or Artist), **lyrics** and **embedded pictures** to your music files using the same safe-write protocol as favorites ([How Pulsar writes to your files](../library/favorites.md#how-pulsar-writes-to-your-files));
- save **folder images** (`cover.jpg`) next to library tracks; an image it replaces goes to the recycle bin;
- copy (and convert) tracks into a **folder you pick** in a folder dialog, outside your watched folders, deleting there only files it wrote itself (Sync);
- **move music files inside their watched folder** and **import files from a folder you picked** into a watched folder, after Pulsar itself asks you to confirm each run (Library Manager). Nothing is overwritten, and an imported file's original goes to the recycle bin;
- read or write a text file, or read an image, that **you** pick in the system's file dialog (e.g. importing or exporting an `.lrc` file, choosing a cover);
- add views (with or without the left and right sidebars), panels, menu items, a settings page and keyboard shortcuts, and open Pulsar's own track menu or select tracks in the Library;
- run long tasks in the background as **jobs** with progress and cancel (for example, searching the watched folders for leftover temporary files). A job keeps running when its view closes and stops when the module is turned off.

The API can't delete music files in your library, read files outside the library, the module's own folders and folders you picked, write files other than music files' tags, folder images, files you pick and copies in destination folders you picked, move a file out of its watched folder, run Force rescan or reset the database. Every call a module makes is logged with its id, and every write to a music file is added to the session log (Settings → Library) with the module's name, e.g. `Module "Tag Helper" set LOVE RATING`.

Pulsar's confirmation before files are moved or imported stops a buggy module rather than a hostile one. Modules aren't sandboxed beyond that: they run as JavaScript inside Pulsar's window, like a browser extension. That's why only trusted modules should be turned on.

## When a module misbehaves

- If a module's view or panel fails, that area shows "This module stopped working" with the error, and the rest of Pulsar keeps working. Errors from its menu items, shortcuts and event handlers appear in the status bar.
- If a module fails while starting, its status becomes **Error** with the reason. Fix or update the module, then choose Reload modules.
- See [Troubleshooting](../reference/troubleshooting.md#a-module-wont-load) for common causes.
