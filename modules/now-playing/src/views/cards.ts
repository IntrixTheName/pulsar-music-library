// The cards of the Detail view: Comment, Details, Album and Up next. Each draws
// into the element it is given and returns its cleanup, if it needs one.

import { h, replace } from "../../../shared/dom";
import { playTrackNow } from "../../../shared/play";
import { thumb } from "../controls";
import type { Current, Entry, ViewContext } from "../player";

function field(current: Current, id: string): string {
  return current.tags?.fields.find((f) => f.id === id)?.values.join("\n\n") ?? "";
}

export function commentCard(body: HTMLElement, current: Current) {
  const text = field(current, "comment");
  body.append(text.trim() ? h("div", { class: "np-text" }, text) : h("div", { class: "np-card-empty" }, "No comment for this track."));
}

export function detailsCard(body: HTMLElement, current: Current) {
  const t = current.track;
  const gain = (id: string) => field(current, id);
  const rows: [string, string][] = [
    ["Format", t.format ?? ""],
    ["Bitrate", t.bitrate ? `${t.bitrate} kbit/s` : ""],
    ["Length", t.durationMs ? formatLength(t.durationMs) : ""],
    ["Genre", t.genre ?? ""],
    ["Year", t.year ?? ""],
    ["Track", [t.discNumber !== null ? `Disc ${t.discNumber}` : "", t.trackNumber !== null ? `Track ${t.trackNumber}` : ""].filter(Boolean).join(", ")],
    ["Composer", field(current, "composer")],
    ["ReplayGain (track)", [gain("replaygain_track_gain"), gain("replaygain_track_peak") && `peak ${gain("replaygain_track_peak")}`].filter(Boolean).join(", ")],
    ["ReplayGain (album)", [gain("replaygain_album_gain"), gain("replaygain_album_peak") && `peak ${gain("replaygain_album_peak")}`].filter(Boolean).join(", ")],
    ["Added", t.dateAdded ? new Date(t.dateAdded).toLocaleDateString() : ""],
    ["File", t.path],
  ];
  body.append(
    h(
      "table",
      { class: "np-details" },
      h(
        "tbody",
        null,
        rows.filter(([, v]) => v).map(([k, v]) => h("tr", null, h("th", null, k), h("td", null, v))),
      ),
    ),
  );
}

function formatLength(ms: number): string {
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function albumCard(body: HTMLElement, ctx: ViewContext, current: Current): () => void {
  let gone = false;
  const list = h("ol", { class: "pulsar-list np-rows" });
  body.append(list);
  (async () => {
    const [album] = await ctx.pulsar.library.getAlbums([current.track.id]);
    if (gone) return;
    if (!album) {
      replace(body, h("div", { class: "np-card-empty" }, "This track has no album."));
      return;
    }
    const tracks = new Map((await ctx.pulsar.library.getTracks(album.trackIds)).map((t) => [t.id, t]));
    if (gone) return;
    list.before(h("div", { class: "np-album-head" }, h("strong", null, album.album ?? "Unknown album"), " · ", album.artist, album.year ? ` · ${album.year}` : ""));
    for (const id of album.trackIds) {
      const t = tracks.get(id);
      if (!t) continue;
      list.append(
        h(
          "li",
          {
            class: id === current.track.id ? "is-playing" : null,
            title: "Double-click to play; right-click for more",
            ondblclick: () => playNow(ctx, id),
            oncontextmenu: (e: Event) => {
              e.preventDefault();
              ctx.pulsar.ui.showTrackMenu([id], e as MouseEvent);
            },
          },
          h("span", { class: "np-row-num" }, t.trackNumber ?? ""),
          h("span", { class: "np-row-title" }, t.title),
          h("span", { class: "np-row-time" }, ctx.formatTime(t.durationMs)),
        ),
      );
    }
  })().catch((e) => ctx.pulsar.log.error(e));
  return () => (gone = true);
}

/** Play a track now without replacing the queue. */
async function playNow(ctx: ViewContext, trackId: number) {
  try {
    await playTrackNow(ctx.pulsar, trackId);
  } catch (e) {
    ctx.pulsar.ui.showNotice(String(e));
  }
}

export function upNextCard(body: HTMLElement, ctx: ViewContext): () => void {
  let gone = false;
  const list = h("ol", { class: "pulsar-list np-rows" });
  body.append(list);
  const draw = async () => {
    const entries = await ctx.upcoming(50);
    if (gone) return;
    if (entries.length === 0) {
      replace(list, h("li", { class: "is-dimmed" }, "Nothing up next."));
      return;
    }
    replace(list, entries.map((e) => upNextRow(ctx, e)));
  };
  void draw();
  const offQueue = ctx.onQueue(() => void draw());
  return () => {
    gone = true;
    offQueue();
  };
}

function upNextRow(ctx: ViewContext, e: Entry): HTMLElement {
  return h(
    "li",
    {
      title: "Double-click to play",
      ondblclick: () => {
        if (e.index !== null) ctx.pulsar.queue.playAt(e.index, e.track.id).catch((err) => ctx.pulsar.ui.showNotice(String(err)));
      },
    },
    thumb(e.art),
    h("span", { class: "np-row-title" }, e.track.title, h("span", { class: "np-row-artist" }, e.track.artist ?? "")),
    h("span", { class: "np-row-time" }, ctx.formatTime(e.track.durationMs)),
  );
}
