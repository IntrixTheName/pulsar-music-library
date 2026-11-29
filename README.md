# Pulsar Music Library

Desktop music player & music library manager for Windows + Linux, a modular and powerful library manager

## What is Pulsar?

Pulsar is built for people with serious music libraries who find existing players either too limited or locked to a platform.

The design is unapologetically for power-users: Customizable library browser to suit your theme, advanced modularity for advanced library management, and a focus on tweaking your library to *exactly* how you like it. Everything is local-first; No accounts, no cloud, no mess.

## Features

- **A library that follows your files:** watched folders are scanned and kept up to date while Pulsar runs, and the files stay the source of truth. MP3, M4A/AAC, Ogg Vorbis, Opus, FLAC, WAV and AIFF.
- **Every tag, not just the common ones:** custom fields are read too, can be renamed and merged, and can group the sidebar, sort, or become columns. Multi-value tags keep every value.
- **Browse your way:** an Albums view with artwork and a sortable Tracks table, with the fields, columns and album layout you choose.
- **Playback:** gapless, with a play queue, shuffle and repeat, ReplayGain leveling, a choice of output device, and OS media keys.
- **Playlists:** manual playlists and auto-playlists built from rules or SQL, kept as `.m3u8` and `.toml` files in a folder you pick.
- **Favorites:** a star is stored as a tag in the file itself (such as MusicBee's love rating), written with checks that nothing else in the file changes. Off until you pick a tag for it.
- **Modules:** official and community add-ons in JavaScript, with a documented API ([reference](docs/modules/api-reference.md)). They can add views, menu items, panels and background jobs, and are off until you turn them on.
- **Local only:** no accounts, and no network access except an update check you can turn on. Settings are a plain `config.toml`, and the library database can be queried read-only with any SQLite tool.

### Official modules

These ship with Pulsar and are off until you turn them on in Settings → General → Modules:

| Module | What it does |
|---|---|
| [Now Playing](docs/modules/now-playing.md) | A full-window player with several layouts and synced lyrics |
| [Tag Editor](docs/modules/tag-editor.md) | Edit tags one track at a time or in bulk, with undo |
| [Library Health](docs/modules/library-health.md) | Finds tag inconsistencies, with your own reports and one-click fixes |
| [Lyrics](docs/modules/lyrics.md) | Edit and sync lyrics line by line, import and export `.lrc` |
| [Artwork Manager](docs/modules/artwork-manager.md) | Finds missing, inconsistent or small artwork and fixes it |
| [Library Manager](docs/modules/library-manager.md) | Moves files into folders by their tags, and imports new files from an inbox |
| [ReplayGain](docs/modules/replaygain.md) | Measures loudness and writes ReplayGain tags |
| [Sync](docs/modules/sync.md) | Keeps converted, re-tagged copies of your library or playlists in other folders, such as a phone's memory card |

## Documentation

User documentation (getting started, each module, settings, config file reference, troubleshooting) lives in [`docs/`](docs/README.md) and describes the app as it currently works.

## Installing

Download the installer for Windows (`.exe` or `.msi`) or the package for Linux (`.deb` or `.rpm`) from the [Releases page](https://github.com/IntrixTheName/pulsar-music-library/releases).

**The releases aren't code signed.** A signing certificate costs money every year, and this free project doesn't make any. Windows will likely show **Windows protected your PC** when you open the installer: choose **More info → Run anyway**. Each release has a `SHA256SUMS.txt` to check your download against. The official modules are included in the installers; fixes to a module between Pulsar releases are published on the [Modules](https://github.com/IntrixTheName/pulsar-music-library/releases/tag/modules) release. [Getting started](docs/getting-started/README.md#1-install-pulsar) explains each warning, how to check a download, and the files on the release page.

## Building from source

Prerequisites: [Rust](https://rustup.rs) (stable), Node.js 20+, and the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

On Linux, the audio output (ALSA) and OS media-key integration (MPRIS/D-Bus) also need these development packages, e.g. on Debian/Ubuntu:

```bash
sudo apt install libasound2-dev libdbus-1-dev pkg-config
```

Then:

```bash
npm install
npm run tauri dev
```

To run every check (the build, the module tests and the Rust tests) before sending a change:

```bash
npm run check
```

Settings are stored in `config.toml` under `%APPDATA%\Pulsar` (Windows) or `~/.config/Pulsar` (Linux); the library database lives in `%APPDATA%\Pulsar` / `~/.local/share/Pulsar`.

## Contributing

Pulsar is developed by one person and isn't accepting pull requests yet. Bug reports, feature ideas and discussion are welcome in [Issues](https://github.com/IntrixTheName/pulsar-music-library/issues).

## License

Mozilla Public License 2.0. See [LICENSE](LICENSE).

The licenses of the third-party code Pulsar includes are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), which is also installed with the app. To update it after a dependency changes, run `node scripts/license-report.mjs`.
