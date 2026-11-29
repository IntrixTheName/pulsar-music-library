# Library Health

An official module (ships with Pulsar, off until you turn it on in **Settings → General → Modules**). It adds a **Library Health** view to the nav bar: a report of tag inconsistencies that other players tend to hide, plus [reports you define](#your-own-reports). It only changes your files when you choose [Quick Resolve](#quick-resolve) on a finding; for everything else it just reports, and you fix things with the Tag Editor or your tagger.

## Using the report

- **Run checks** (left sidebar) reads the library and runs every check that is on. The last report is saved and shown at once the next time; **Check after each scan** (on by default) runs the checks again when a scan finishes.
- After a run, tracks that change (a scan, a tag write, a favorite) are re-checked on their own within a couple of seconds: only those tracks are read again. If the library changed before the checks ever ran in this session, the sidebar says so; press Run checks to update.
- The sidebar lists the checks by category with the number of findings. Click one to show only its findings, or **All findings**.
- The main panel lists the findings; the filter box narrows them by text. Click a finding to see its tracks below:
  - **right-click** tracks for Pulsar's track menu (play, queue, favorites, Add to playlist, and other modules' items);
  - **double-click** a track, or **Select in Library** for all of them, to switch to the Library with those tracks selected (the search box and sidebar filter are cleared);
  - **Dismiss** hides a finding that is intentional (for example, two spellings you want to keep). Dismissed findings stay hidden in later runs; **Show dismissed** at the bottom of the sidebar brings them back, and **Restore** un-dismisses one.
- **Ctrl+click** or **Shift+click** findings to select several (Ctrl+A selects all shown). **Dismiss N** and **Restore N** in the toolbar, or the right-click menu, apply to all of them at once, for example to dismiss most of a report and handle the few exceptions.
- Findings with more than 1,000 tracks show the first 1,000; Select in Library selects them all.

## Checks

Each check can be turned off in the module's Settings group, where the settings are listed under a section per category.

| Category | Check | Finds |
|---|---|---|
| Values | Spelling variants | Values of one field that differ only by case, spacing or punctuation (“feat.” / “Feat.”, “AC/DC” / “ACDC”). Optionally also by accents. The fields compared are a list in the settings (default Artist, Album Artist, Album, Genre, Composer). Each group of spellings is one finding, so dismissing it keeps those spellings. |
| | Extra spaces | Values that start or end with spaces, per field. |
| | Empty values | Fields that are present but empty, per field. |
| | Missing required fields | Tracks without a value for any field in the required list (default Title, Artist, Album, Track Number). |
| | Doubled lyrics | Tracks whose lyrics hold the same lines twice, usually two copies in one tag. Synced lyrics count when at least 30% of the lines repeat the same text at the same time; plain lyrics when the second half repeats the first. Pulsar shows tags as they are, so fix these in the file; saving the track in Lyrics after removing the copy works too. |
| Albums | Mixed album tags | Albums whose tracks disagree on a field in **Mixed tags: fields to compare** (default Year, Genre; add your own, such as Composer), and tracks of one album title in one folder that disagree on Album Artist. A track without the field counts as a different value. Dismiss the albums where a split is fine. |
| | Split albums | An album (same album artist and title) spread over several folders, and one title shown as several albums in one folder (different album artists). |
| | Track number gaps | Missing or repeated track numbers within a disc (from 1 to the highest number; albums with one track are skipped). |
| | Track total mismatch | A Track Total that differs from the number of tracks of that disc in the library. |
| Artwork | No artwork | Albums where no track has artwork (following the artwork source order in Settings › Library). |
| | Different artwork | Albums whose tracks show different pictures, or where only some tracks have one. |
| Playback | No ReplayGain | Tracks without a ReplayGain (or R128) track gain, per album. The [ReplayGain](replaygain.md) module can fill them in. |
| | Partial album gain | Albums where only some tracks have an album gain. |
| Files | Likely duplicates | Tracks with the same title and artist (ignoring case, spacing, punctuation and accents) whose lengths are within **Duplicate length difference** (default 2 s) of each other. Tags only, no audio comparison. |
| | Low bitrate | Tracks below **Lowest bitrate** (default 128 kbit/s), per album. |
| | Scan problems | Files the last scan skipped or imported with a warning (the same list as Settings › Library › Last scan). |
| | Leftover temporary files | `*.pulsar-tmp` / `*.pulsar-bak` files in the watched folders, left behind if Pulsar was interrupted while writing tags. Searching the folders can take a while, so this only runs when you press Run checks (in the background; the sidebar shows progress). Pulsar never deletes them for you: check the file and delete it yourself if you don't need it. |

Album checks use Pulsar's own album grouping (the Albums view): album artist + album, or for tracks without an album artist, folder + album.

## Quick Resolve

Right-click a finding about one field (a spelling variant, a mixed album tag or a mixed album artist) and choose **Quick Resolve…**. The submenu lists the values the tracks hold, most common first, at most 10, such as `Greatest Hits (307)`. Pick one, confirm the number of tracks affected, and the field is standardized on that value:

- Only the matching value changes in a multi-value field: with Artist `A; b` and the spellings `B` and `b`, picking `B` gives `A; B`.
- For a mixed album tag, tracks with no value get the chosen one.
- Writes go through Pulsar's safe-write protocol, and files that can't take the value are reported. Changed tracks are checked again on their own.
- **Undo Quick Resolve** in the sidebar writes the previous values back, newest first. The last 20 runs are kept.

## Your own reports

**My reports** in the sidebar holds reports you define; **+** adds one. Reports run when you press **Run checks**, or **Run** on the report itself, and the last result is saved.

- **SQL query.** Read-only SQL over the [same views as auto-playlists](../playlists/sql-reference.md). Every column shows as returned, under its own name. For example, favorites without a genre:

  ```sql
  SELECT t.track_id, t.file_name,
         (SELECT group_concat(value, '; ') FROM tag_values v WHERE v.track_id = t.track_id AND v.tag_name = 'Album') AS album
  FROM track_info t
  WHERE t.track_id IN (SELECT track_id FROM tag_values WHERE tag_name = 'Favorite' AND value <> '')
    AND t.track_id NOT IN (SELECT track_id FROM tag_values WHERE tag_name = 'Genre')
  ```

- **Auto-playlist.** Pick an auto-playlist, then the columns to show from **Columns**: any field in your library, or Path, File Name, Format, Bitrate and Time.

A result with a `track_id` column gets Pulsar's track menu and **Dismiss** on right-click, double-click to select a track in the Library, and **Select in Library** for all rows. Without one, the report is display-only and says so. A report shows at most 2,000 rows, with a notice when there are more.

## Data

In the module's data folder (`module-data/library-health/`): `results.json` (the last report), `dismissed.json` (dismissed findings and report rows, with when and what), `reports.json` (your reports), `report-results.json` (their last results) and `resolve-journal.json` (what Quick Resolve can undo). Deleting `dismissed.json` restores every dismissed finding.
