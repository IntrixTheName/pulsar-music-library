# Now Playing

An official module (ships with Pulsar, off until you turn it on in **Settings → General → Modules**). It adds a **Now Playing** view to the nav bar: a large player that fills the window, with a **View** menu at the top to switch between layouts.

The player has no left sidebar. The play queue stays on the right unless you turn off **Queue on the right** in its settings.

## Views

### Album Art

The artwork, centered and as large as the panel allows, with a compact bar under it: the track, a progress bar (click or drag to seek) and the transport buttons. **Track info and controls** in the settings hides the bar for just the artwork.

### Karaoke

Artwork, track, progress and buttons on the left, the lyrics on the right. A choice at the top picks what to show: **Synced, else unsynced** (the default), **Synced only** or **Unsynced only**. When the track has several versions (for example the original and a romanization, see [Lyrics](lyrics.md)), a second choice picks one, or **Automatic**.

Synced lyrics highlight the current line and keep it in view as the song plays; click a line to jump there. Scrolling the lyrics yourself pauses the following for a few seconds. Lyrics stored as LRC text in the plain lyrics field count as synced too. Blank lines between sections of your lyrics show as blank space, and a timed entry with no words (an instrumental part) shows as a blank line.

### Detail

Artwork, track, progress and buttons on the left, with a scrolling column of cards on the right:

- **Comment.** The comment tag.
- **Details.** Format, bitrate, length, genre, year, disc and track, composer, ReplayGain values, date added and the file path.
- **Album.** The rest of the album, the playing track highlighted. Double-click a track to play it now (it is inserted after the playing track); right-click for Pulsar's track menu.
- **Up next** (only while the queue sidebar is hidden, and **Up next card** is on). The next tracks in playback order; double-click to play one.

### Jukebox

A turntable: a large disc with the queue's covers on its left rim, tilted along the radial like records on a platter. The playing track's cover is large at 9 o'clock, the tracks that played before go up the rim from it, and what plays next goes down the rim, smaller and dimmed. When the song changes the covers glide to their new places. The track's details are inside the disc. Double-click a cover to play that track. Use the playback bar at the bottom of the window for progress and buttons.

The disc is sized from the panel, so it still fits with the queue open. It separates the content from the blurred backdrop; with the backdrop off it blends into the background.

- **Covers** sets how many covers show on each side (1–8, default 4).
- **One cover per album run** shows consecutive tracks from the same album as one cover, with a ×N count.
- In shuffle, the covers above the playing track are what played earlier in this session (Pulsar remembers them from when the module was turned on); in the other modes they are the queue items before it.

### Queue

The playing track in a large row at the top, then the upcoming tracks with their artwork, in the order they will play (shuffle included: Pulsar decides the shuffle order in advance, see [Playback modes](../playback/README.md#playback-modes)). Double-click a row to play it; right-click for Pulsar's track menu. This view has a plain background unless you turn on its own **Blurred artwork backdrop**.

## Settings

The module's Settings group has a section per view:

| Section | Setting | |
|---|---|---|
| General | View | The layout the player opens with. The View menu at the top switches at any time, and the player remembers your last choice until you change this setting. |
| | Queue on the right | Keep the play queue in the right sidebar. Off: the player takes the whole window and Detail gains an Up next card. |
| | Blurred artwork backdrop | A blurred copy of the artwork behind the player (except Queue, below). |
| Album Art | Track info and controls | The compact bar under the artwork. |
| Karaoke | Lyrics | The lyrics choice (also at the top of the lyrics). |
| Detail | Up next card | The fourth card while the queue sidebar is hidden. |
| Jukebox | Covers, One cover per album run | See Jukebox above. |
| Queue | Blurred artwork backdrop | Off by default: a plain background keeps the rows easy to read. |
| | Length | How many upcoming tracks are listed (default 50). |
| Custom views | | Each custom view, with any settings it exports (below). |

Also: **Play in Now Playing** in the queue's right-click menu, and **Ctrl+Shift+N** opens the player.

## Custom views

You can add your own layouts. A custom view is a JavaScript file in the `views` folder of the module's data folder:

- Windows: `%APPDATA%\Pulsar\module-data\now-playing\views\`
- Linux: `~/.local/share/Pulsar/module-data/now-playing/views/`

Each `.js` file there appears in the View menu under **Custom views** (choose **Reload views** after adding or changing one). The module's Settings page shows the folder and has **Create an example view**, which writes `views/big-clock.js` to start from.

A view file exports a `mount` function, and optionally a `label` and `settings`:

```js
export const label = "Big clock";

export function mount(element, ctx) {
  const { h } = ctx;
  const title = h("div", { style: "font-size: 32px" });
  const time = h("div", { style: "font-size: 96px" });
  element.append(title, time);
  ctx.onTrack((current) => (title.textContent = current ? current.track.title : "Not playing"));
  ctx.onTick((positionMs) => (time.textContent = ctx.formatTime(positionMs)));
  // return () => { … } to stop your own timers when the view closes
}
```

To give a view settings, export a list of fields. They appear under the view's name in the **Custom views** section of the module's Settings group, and `ctx.setting(key)` reads them (`ctx.onSetting` reports their key as `view.<file name>.<key>`):

```js
export const settings = [
  { key: "show_seconds", type: "boolean", label: "Show seconds", help: "Add seconds to the clock.", default: true },
  { key: "size", type: "number", label: "Size", default: 96, min: 24, max: 300 },
];
```

A field is `type` `boolean`, `number`, `text` or `choice` (with `options: [{ value, label }]`), like a module's [settings fields](api-reference.md#settings-fields).

`element` is an empty `<div>` filling the player below the View menu (over the backdrop). `ctx` is what the built-in views use too:

| Member | |
|---|---|
| `ctx.pulsar` | The full [module API](api-reference.md) (as Now Playing). |
| `ctx.current()` | The playing track: `{ track, art, tags, lyrics }` (artwork URL, all tags, lyrics with timed lines), or `null`. |
| `ctx.state()` | The playback state (`status`, `positionMs`, `durationMs`, `mode`, …). |
| `ctx.positionMs()` | The position now, interpolated between position events. |
| `ctx.onTrack(fn)` | The playing track changed (called once its details have loaded). |
| `ctx.onState(fn)` | Play/pause/stop, volume or mode changed. |
| `ctx.onTick(fn)` | Every animation frame while playing, and after seeks: `fn(positionMs, durationMs)`. |
| `ctx.onQueue(fn)` | The queue, its shuffle order or the playback mode changed. |
| `ctx.upcoming(n)` | `Promise<{ index, track, art }[]>`: the next `n` tracks in playback order. |
| `ctx.recent(n)` | `Promise<{ index, track, art }[]>`: what played before, most recent last. |
| `ctx.setting(key)`, `ctx.onSetting(fn)` | Now Playing's settings. |
| `ctx.formatTime(ms)`, `ctx.h(tag, attrs, ...children)` | Helpers: `225000` → `"3:45"`; an element builder (`on…` attributes become listeners). |

Everything subscribed through `ctx.on…` is removed when the view closes. Use the [module kit classes](styling.md) and theme variables to match Pulsar. If a view throws, the player shows its error in place and the other views keep working.
