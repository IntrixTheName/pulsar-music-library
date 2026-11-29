# Getting started

## 1. Install Pulsar

Download the file for your system from the [Releases page](https://github.com/IntrixTheName/pulsar-music-library/releases). Each release has:

| File | For |
|---|---|
| `Pulsar_<version>_x64-setup.exe` | Windows 10/11. Installs for your user account only, no administrator rights needed. Recommended. |
| `Pulsar_<version>_x64_en-US.msi` | Windows 10/11, installed for every user of the PC (asks for administrator rights) |
| `Pulsar_<version>_amd64.deb` | Debian, Ubuntu, Linux Mint and similar: `sudo apt install ./Pulsar_<version>_amd64.deb` |
| `Pulsar-<version>-1.x86_64.rpm` | Fedora and similar: `sudo dnf install ./Pulsar-<version>-1.x86_64.rpm` |
| `SHA256SUMS.txt` | Checksums of every file, to [check a download](#check-a-download) |
| `pulsar.d.ts` | Not needed to install: type definitions for [writing modules](../modules/api-reference.md) |

The official modules are already inside the installers. Updated versions between Pulsar releases are on the separate [Modules]({BASE}/modules) release (see [Module updates](../modules/README.md#module-updates-between-pulsar-releases)).

Your settings and library are kept outside the installation folder (see [step 5](#5-where-pulsar-keeps-its-data)), so installing a newer version or uninstalling leaves them alone.

### Windows says "Windows protected your PC"

Pulsar's releases aren't code signed. Signing needs a certificate that is bought every year from a certificate authority, and Pulsar is a free project that doesn't make money to pay for one. Windows doesn't know who published an unsigned program, so you are likely to see some of these the first time:

- **In the browser:** Microsoft Edge may say the file "isn't commonly downloaded". Choose **⋯ → Keep**, then **Show more → Keep anyway**.
- **When you open the installer:** a blue **Windows protected your PC** box from Microsoft Defender SmartScreen, saying it prevented an unrecognized app from starting. Choose **More info**: the box then shows the file name and **Publisher: Unknown publisher**. Check the file name is the one you downloaded, then choose **Run anyway**.
- **With the `.msi`:** the administrator prompt asks whether to allow an app from an **unknown publisher** to make changes. Choose **Yes**.

The warnings appear because the file has no signature, not because something was found in it. SmartScreen warns about any new program without a signature and a download history, and it may stop warning about a version once enough people have run it. If you'd rather not rely on a warning you have to click through, [check the download](#check-a-download) first, or [build Pulsar from source](#build-from-source).

The Linux packages aren't signed either. Installing a downloaded `.deb` or `.rpm` file with the commands above doesn't ask for a signature.

### Check a download

`SHA256SUMS.txt` on the release page lists a SHA-256 checksum for every file of that release. If the checksum of your download matches, the file is exactly the one published there: complete, and not swapped on the way to you.

**Windows** (PowerShell, in the folder you downloaded to):

```powershell
Get-FileHash .\Pulsar_<version>_x64-setup.exe
```

Compare the `Hash` it prints with the line for that file in `SHA256SUMS.txt` (upper or lower case doesn't matter).

**Linux** (in the folder holding the download and `SHA256SUMS.txt`):

```bash
sha256sum --check --ignore-missing SHA256SUMS.txt
```

Each file you downloaded should say `OK`.

A checksum shows the file matches the release page. It isn't a signature: both come from the same page, so it can't tell you who built the release.

### Build from source

**Prerequisites**

- [Rust](https://rustup.rs) (stable)
- Node.js 20 or newer
- The [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system (on Windows: the Microsoft C++ Build Tools and WebView2, which Windows 10/11 usually already has)
- **Linux only:** development packages for audio output (ALSA) and media keys (D-Bus). On Debian/Ubuntu:

  ```bash
  sudo apt install libasound2-dev libdbus-1-dev pkg-config
  ```

**Start the app** from the project folder:

```bash
npm install
```

```bash
npm run tauri dev
```

`npm run tauri build` produces a standalone executable and the installers instead (in `src-tauri/target/release/`). They are unsigned too, but Windows doesn't warn about a program you built on your own PC.

> Opening the development address (`http://localhost:1420`) in a normal web browser only shows a notice: the interface needs the desktop window, which provides the backend.

## 2. Add your music folder

On first launch a short welcome asks for two things:

1. **Your music folder.** Your system's Music folder is suggested; **Choose another…** picks a different one. Pulsar reads it and keeps watching it, without moving or changing your files.
2. **Which modules to start with.** [Modules](../modules/README.md) add views and tools. **Simple** turns on Now Playing, a large player view; **Full** turns on every official module; **Choose myself** lists them; **None for now** keeps just the library and playlists. Modules run with the same access as Pulsar itself, which the step explains; turning them on here confirms that, so Settings won't ask again. The same step has the opt-in [update check](../settings/README.md#general--updates), off unless you tick it.

**Skip setup** leaves everything off, and the Library then offers **Add music folder…**. Every choice can be changed later: folders in **Settings → Library**, modules in **Settings → General → Modules**. The welcome is shown once, and never to someone who already has a library.

Pulsar immediately scans the folder and all of its subfolders. Progress shows in the status strip at the very bottom of the window, and tracks appear in the Library while the scan runs, in batches of 500. See [Scanning](../library/scanning.md) for details.

Supported files: MP3, M4A/MP4/AAC, OGG/OGA (Vorbis), OPUS, FLAC, WAV and AIFF (surround Opus files are listed but can't be played yet).

## 3. Find and play music

- The **left sidebar** groups your library by a tag (Artist by default). Click a name to show only its tracks; **All** shows everything.
- The **search box** above the list filters by title, artist, album and album artist.
- **Double-click** a track to play it. The play queue (right sidebar) is replaced with everything currently listed, in order, starting at that track.
- Right-click tracks for **Play**, **Play next** and **Add to queue**, or drag them onto the queue.

The main list has two layouts, chosen with the **View** dropdown: **Albums** (album blocks with artwork) and **Tracks** (a sortable table). See [Views](../library/views.md).

To collect tracks in a playlist, right-click them → **Add to playlist ▸**, or open the **Playlists** module (second icon in the nav bar). See [Playlists](../playlists/README.md).

## 4. The window at a glance

```
┌────┬───────────┬────────────────────────────┬────────────┐
│nav │ sidebar   │ main panel                 │ right panel│
│bar │ (Group by)│ (Albums / Tracks view)     │ (queue)    │
├────┴───────────┴────────────────────────────┴────────────┤
│ transport bar: now playing · controls · seek · volume    │
├──────────────────────────────────────────────────────────┤
│ status strip: track count / scan progress · errors · device │
└──────────────────────────────────────────────────────────┘
```

- **Nav bar** (far left): switches modules. Library and Playlists are at the top; Settings (gear) is pinned to the bottom.
- **Dividers** between the panels can be dragged to resize them. Each panel has a minimum and maximum size so nothing collapses to zero. Panel sizes, window size, position and maximized state are remembered.
- The **transport bar** and **status strip** stay visible in every module.

## 5. Where Pulsar keeps its data

| What | Windows | Linux |
|---|---|---|
| Settings (`config.toml`) | `%APPDATA%\Pulsar\` | `~/.config/Pulsar/` |
| Library database (`library.db`), artwork cache (`art\`), playlists (`playlists\`), add-on module data (`module-data\`) | `%APPDATA%\Pulsar\` | `~/.local/share/Pulsar/` |
| Installed add-on modules (`modules\`) | `%APPDATA%\Pulsar\` | `~/.config/Pulsar/` |

Pulsar only reads your music files, unless you turn on [Favorites](../library/favorites.md): starring a track then writes one tag into its file, with safety checks. See [Data storage](../reference/data-storage.md) and [config.toml](../reference/config-file.md).
