# Library views: Albums and Tracks

The Library's main panel can lay out the same tracks in different ways. Pick one with the **View** dropdown in the toolbar above the list:

| View | Layout | Ordering |
|---|---|---|
| **Albums** | One block per album: artwork, album header, and the album's tracks flowing into columns | **Sort by** dropdown (album order); tracks in disc/track order |
| **Tracks** | A flat table with configurable columns | Click a column header |

Your choice is remembered. The sidebar group and the search box apply to both views. What each view shows is configured in [Settings → Library → Library Views](../settings/README.md#library--library-views).

## Fields

Both views are built from **fields**. A field is either

- a **tag name**: Title, Artist, Album, Year, Composer, Grouping, any custom tag... (the names listed in [Settings → Library → Tags](../settings/README.md#library--tags)), or
- a **file field**, taken from the file rather than its tags:

| File field | Shows |
|---|---|
| Time | Track length, e.g. `3:45` |
| Format | File type, e.g. `MP3`, `FLAC` |
| Bitrate | e.g. `320 kbps` |
| Date Added | When Pulsar first found the file (date in your system's short format) |
| File Name | The file name with extension |
| Path | The full file path |
| Favorite | A star for [favorite](favorites.md) tracks; in the Tracks view and playlists it can be clicked to star or un-star, and sorting by it lists favorites first |

Notes:

- **Title** falls back to the file name (without extension) when a track has no title tag.
- A tag with **several values** (e.g. two artists) is shown with its values joined by `; ` in file order (`Artist A; Artist B`), and sorts by that joined text.
- Values of tags other than the built-in eight (Title, Artist, Album, Album Artist, Genre, Year, Track Number, Disc Number) are loaded the first time a view needs them, so a newly added column may fill in a moment later.
- In config.toml, file fields are written in angle brackets: `<Favorite>`, `<Time>`, `<Format>`, `<Bitrate>`, `<Date Added>`, `<File Name>`, `<Path>`.

## Albums view

```
┌────────┐  Album Title
│        │  Album Artist · 2004 · 12 tracks · 48:10
│  art   │  1  Track one    Artist  3:20   5  Track five   Artist  4:01   9  ...
│        │  2  Track two    Artist  4:12   6  Track six    Artist  2:58  10  ...
└────────┘  3  ...                         7  ...                       11  ...
```

**Album blocks.** An album is identified by its **album artist + album title**, so two different albums that share a title stay separate. Tracks **without an album artist** are grouped by **album title + the folder the files are in**, so a compilation whose tracks only carry their own artists (e.g. one folder, a different artist on every track) stays one album instead of splitting per artist. Tracks without an album are collected as "Unknown Album" the same way. The header shows the album title and, in the smaller font, the album artist (for albums without one: the artist all tracks share, else "Various Artists"), year (the first track that has one), track count and total length.

**Artwork.** The square on the left shows the album's artwork: the artwork of the block's first track (disc/track order). Where it comes from (a picture embedded in the file, or an image such as `cover.jpg` in the track's folder) is set in [Settings → Library → Artwork](../settings/README.md#library); see [Artwork](scanning.md#artwork). Albums without artwork show a music-note placeholder. Clicking the artwork selects the album, like its header.

**Track columns.** Tracks flow into columns beside the artwork: down the first column, then the next, like a newspaper. Pulsar uses as many columns as fit the panel width (each needs about 220 px), up to the maximum set in Settings (default 3). Widen the main panel or the window to get more columns; when the panel is too narrow for even one column next to the artwork, the artwork is hidden.

**Track entries.** Each entry has up to five parts, all configurable in Settings → Library → Library Views:

| Part | Default | Look |
|---|---|---|
| Favorite star | shown (while [favorites](favorites.md) are on) | A filled star in the accent color for favorites; an outline appears on hover for other tracks. Click it to star or un-star the track (the selection doesn't change) |
| Track number | shown | Dimmed, right-aligned. A track number that isn't a number (e.g. `A1`) is shown as written |
| Main fields | Title | Normal font |
| Secondary fields | Artist | Smaller, dimmed font, after the main fields |
| Right-aligned fields | Time | Dimmed, at the right edge |

Several fields in one part are joined with ` · `, e.g. Secondary = Artist, Grouping gives `Artist · Movement 1`. Empty fields are skipped. Hover an entry to see its full main and secondary text.

**Discs.** When an album's tracks have more than one disc number, a small header row above each disc's tracks names the disc: `Disc 2` for numbers, or the disc tag as written when it isn't a number (ID3 allows any text, e.g. `2023 Final`). Tracks without a disc number come last under "No disc". A header never sits alone at the bottom of a column; it moves to the top of the next one. Click a disc header to select that disc's tracks, double-click to play them, or right-click for the same menu as the album header. Single-disc albums have no disc header.

**Order.** The **Sort by** dropdown (only shown in this view) orders the album blocks:

- by a tag: an album's value is its **first track's** value (in disc/track order). Albums with no value come last. Ties are ordered by album artist, then year, then album title. Numbers inside text sort naturally (`2` before `10`).
- **Date Added**: newest album first (by its most recently added track).

The dropdown lists common tags first (Album Artist, Album, Artist, Year, Genre, Composer, Date Added), then every other tag A–Z whose **Sort** box is checked in Settings → Library → Tags. If the chosen tag stops being available, the order falls back to Album.

Within an album, tracks are always in disc number, then track number, then title order. Numbers come first, then text values (a disc called `Bonus`, a track numbered `A1`) in natural order, then tracks without a value.

## Tracks view

A spreadsheet-like table, one row per track.

**Default columns:** Title, Artist, Album, # (track number), Year, Time, Format.

### Sorting

- **Click a column header** to sort by it; click again to reverse. The sorted column is highlighted with ▲ (ascending) or ▼ (descending).
- Empty values always sort **last**, in both directions.
- Rows with equal values keep library order: album artist, album, disc, track.
- Numbers sort numerically (Time, Bitrate, Date Added, Track Number) and numbers inside text sort naturally (`Track 2` before `Track 10`). Track and disc numbers that are text (`A1`) sort after the numbers.
- A **tag** column can only be sorted by when its **Sort** box is checked in Settings → Library → Tags; otherwise its header is not clickable and its tooltip says so. File fields can always be sorted by. If the column you sorted by has its Sort box unchecked later, the view falls back to library order.
- The sort column and direction are remembered. "Library order" (no sort column) can be picked in Settings → Library → Library Views.

### Changing columns

| To... | Do this |
|---|---|
| Resize a column | Drag the right edge of its header (minimum 32 px, maximum 1200 px) |
| Move a column | Drag its header onto another header; a blue line shows where it will land |
| Show or hide a common column | Right-click any header and tick or untick it |
| Hide this column | Right-click its header → **Hide "*name*"** (the last column can't be hidden) |
| Add any tag as a column, set exact widths | Right-click a header → **Edit columns…**, or Settings → Library → Library Views |
| Go back to the default columns | Right-click a header → **Reset columns to default** |

The header menu lists Title, Artist, Album, Album Artist, Track Number, Disc Number, Year, Genre, Composer, Grouping (tags only when your library has them) and all file fields, plus any other column you are already showing.

When the columns are wider than the panel, scroll sideways; the header scrolls with the rows.

Column layout and widths are saved in [config.toml](../reference/config-file.md#uitracks_view) as you change them.

## Switching modules keeps your place

The Library stays loaded while you visit another module (e.g. Settings), so its scroll position, selection and search are still there when you come back.
