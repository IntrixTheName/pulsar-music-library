# Artwork Manager

An official module (ships with Pulsar, off until you turn it on in **Settings → General → Modules**). It finds albums whose artwork is missing, inconsistent or small, and fixes them: embed, replace, remove, retype or shrink the pictures inside your music files, and save folder images such as `cover.jpg`.

Open it with the picture icon in the nav bar, or right-click tracks or an album header and choose **Open in Artwork Manager**. In the [Tag Editor](tag-editor.md), clicking the cover opens the same menu.

## Finding albums

The left sidebar sorts the albums (grouped as in the Albums view) by their artwork:

| Filter | Albums where |
|---|---|
| All albums | every album |
| Missing art | no track embeds a picture and there is no folder image |
| Mixed within album | the tracks embed different covers, or only some embed one |
| Low resolution | the cover's shorter side is below the size set in the module's settings (default 500 px) |
| Folder image only | there is a folder image but no track embeds a picture |
| Embedded only | tracks embed a cover but there is no folder image |
| Opened tracks | the albums of the tracks you opened with **Open in Artwork Manager** (only those tracks are shown and changed) |

The grid shows each album's cover with badges for these states; **Filter albums** narrows it by album, artist or year. Click to select an album, Ctrl+click or Shift+click for several, Ctrl+A for all shown. Right-click for Pulsar's track menu. The counts come from what the library already knows (the cover each track shows and the folder images), so the overview is quick even for a large library; the grid updates after scans and writes.

## The detail pane

For the selected albums, the right pane lists:

- **Folder image**: the image used for each folder (path, size in pixels, format, file size).
- **Tracks**: every picture embedded in each track, with its type (front cover, back cover, artist, …), size in pixels, format and file size. Change a picture's type with its menu; **×** removes that picture from that track. MP4 files have no picture types: their first picture is the cover.

Tick tracks to limit the actions to them; with none ticked, actions apply to every track listed. The pictures of the first 200 tracks are listed; actions apply to all.

### The image to use

The box at the top holds the image for **Embed as front cover** and **Save as folder image**. Fill it with:

- **Choose file…**: a JPEG, PNG, WebP, GIF or BMP file;
- **Paste** or Ctrl+V: an image copied in another program or a browser;
- dropping an image file onto the box;
- **Use** next to any picture or folder image shown, or dragging a cover from the grid onto the box (another album's or track's artwork).

WebP, GIF and BMP images are converted to PNG, so every image can be embedded in every format. **Shrink** replaces the image with a JPEG copy fitted into the **Resize to** size from the settings (useful for large pasted images).

### Actions

| Action | What it does |
|---|---|
| Embed as front cover | Embeds the image as the front cover of each track, replacing the previous front cover; other pictures stay. With **Replace all pictures**, every other embedded picture is removed too. The size added (or saved) is shown next to the button; above the limit in the settings (default 20 MB) you're asked first. |
| Save as folder image | Saves the image as the folder image of each folder holding the tracks (see below). |
| Extract cover to folder image | Saves each album's embedded cover as its folder image. |
| Set type to Front cover | The picture shown as the cover (the first one, when none is marked as front cover) becomes the front cover, which some players and devices need. |
| Resize embedded… | Re-encodes embedded pictures larger than **Resize to** (default 1000 px) as JPEG at **JPEG quality** (default 90), fitted into that size. Smaller pictures stay as they are. Asks first, with the number of pictures. |
| Remove embedded pictures… | Removes every embedded picture of the tracks (asks first). Folder images stay. |

Embedded-picture actions run in the background, one file at a time, with progress and **Cancel** (files already written keep their change). The status line says how many files were written, how many already were as asked, and why any failed. Each file is written with Pulsar's safe-write protocol ([How Pulsar writes to your files](../library/favorites.md#how-pulsar-writes-to-your-files)): a copy is edited and read back, and it must hold exactly the new pictures, with every tag value, pictures in other tags and the audio unchanged; otherwise the file is left alone. Each written file is noted in the session log, e.g. `Module "Artwork Manager" set the front cover picture`.

### Folder images

A folder image is saved as `<name>.jpg` (or `.png` for PNG images) in each folder holding the tracks, `<name>` being the first of the **Folder image names** in [Settings → Library → Artwork](../settings/README.md#library) (default `cover`). If an image of that name is already there, or the folder's current folder image would still be preferred over the new one (for example `cover.jpg` when saving a PNG as `cover.png`), you're asked first; the old images go to the recycle bin. The image is written to a temporary file in the folder and then renamed, so a folder never holds a half-written image.

## What each format stores

| Format | Notes |
|---|---|
| MP3, AAC, WAV, AIFF (ID3v2) | `APIC` frames, in ID3v2.3 and 2.4 tags; every other frame is kept byte for byte. |
| FLAC | Picture blocks. |
| Ogg Vorbis, Opus | Pictures in the Vorbis comments (`METADATA_BLOCK_PICTURE`). |
| M4A (MP4) | `covr` images, without types (the first one is the cover); JPEG, PNG, GIF or BMP. |
| APE tags | "Cover Art (Front)" etc.: one picture per type; JPEG, PNG, GIF or BMP. Less tested by hand (covered by Pulsar's automatic tests). |

## Settings

| Setting | Default | |
|---|---|---|
| Low resolution below | 500 px | Albums whose cover's shorter side is smaller are listed under Low resolution. |
| Resize to | 1000 px | Longest side after **Resize embedded…** and **Shrink**. |
| JPEG quality | 90 | Quality of the JPEGs Resize writes. |
| Ask before adding more than | 20 MB | Embedding a cover in many tracks makes every file bigger; above this total you're asked first. |

Not part of this module: looking up covers online (Cover Art Archive), which waits for a decision on network access for modules.
