// Now Playing (basic): a nav-bar view with large artwork over a blurred
// backdrop, the playing track with a progress bar and transport buttons, and a
// panel that shows what's up next, the lyrics or the comment tag.
//
// The official Now Playing module that ships with Pulsar (modules/now-playing,
// TypeScript) grew out of this one; this file stays as a small plain-JS
// example.
//
// A reference for the module API's UI side: registerView (plain DOM, no
// framework), events with position interpolation (sampledAt), artwork URLs,
// tags by neutral id, queue calls with the expected track id, a menu item, a
// shortcut and choice/boolean settings.

import { css } from "./style.js";

const ICONS = {
  view: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="12" cy="11" r="4"/><path d="M7 21v-1a5 5 0 0 1 10 0v1"/></svg>',
  prev: '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M6 5h2v14H6zM20 5v14L9 12z"/></svg>',
  next: '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M16 5h2v14h-2zM4 5v14l11-7z"/></svg>',
  play: '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M7 4v16l13-8z"/></svg>',
  pause: '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M6 4h4v16H6zM14 4h4v16h-4z"/></svg>',
};

const PANELS = [
  ["queue", "Up next"],
  ["lyrics", "Lyrics"],
  ["comment", "Comment"],
];

/** @param {import("../pulsar").Pulsar} pulsar */
export function activate(pulsar) {
  pulsar.ui.registerView({
    id: "main",
    label: "Now Playing",
    icon: ICONS.view,
    main: (element) => mountView(pulsar, element),
  });

  // Queue items: play one and jump here.
  pulsar.ui.registerMenu("queue", ({ indices, trackIds }) =>
    indices.length === 1
      ? [
          {
            label: "Play in Now Playing",
            action: async () => {
              await pulsar.queue.playAt(indices[0], trackIds[0]);
              pulsar.ui.openView("main");
            },
          },
        ]
      : [],
  );

  pulsar.ui.registerShortcut("Ctrl+Shift+B", () => pulsar.ui.openView("main"));
}

/**
 * Draw the view into `root`. Returns the cleanup Pulsar calls when the view
 * goes away (module turned off or reloaded).
 * @param {import("../pulsar").Pulsar} pulsar
 * @param {HTMLElement} root
 */
function mountView(pulsar, root) {
  root.innerHTML = `
    <style>${css}</style>
    <div class="np">
      <div class="np-backdrop"></div>
      <div class="np-body">
        <div class="np-left">
          <div class="np-art"><img alt="" hidden /><div class="np-art-empty">♪</div></div>
          <div class="np-title">Not playing</div>
          <div class="np-artist"></div>
          <div class="np-album"></div>
          <div class="np-progress" title="Seek">
            <div class="np-bar"><div class="np-fill"></div></div>
          </div>
          <div class="np-times"><span class="np-pos">0:00</span><span class="np-dur"></span></div>
          <div class="np-controls">
            <button class="np-btn" data-act="prev" title="Previous">${ICONS.prev}</button>
            <button class="np-btn np-btn--main" data-act="toggle" title="Play/Pause">${ICONS.play}</button>
            <button class="np-btn" data-act="next" title="Next">${ICONS.next}</button>
          </div>
        </div>
        <div class="np-panel">
          <div class="np-tabs">${PANELS.map(([id, label]) => `<button data-panel="${id}">${label}</button>`).join("")}</div>
          <div class="np-panel-body"></div>
        </div>
      </div>
    </div>`;

  const $ = (sel) => root.querySelector(sel);
  const img = $(".np-art img");
  const empty = $(".np-art-empty");
  const backdrop = $(".np-backdrop");
  const fill = $(".np-fill");
  const posEl = $(".np-pos");
  const durEl = $(".np-dur");
  const toggleBtn = $('[data-act="toggle"]');
  const panelBody = $(".np-panel-body");

  let state = null; // last PlaybackState / Position
  let track = null;
  let tags = null;
  let panel = "queue";
  let frame = 0;
  let disposed = false;
  let useBackdrop = true;

  // ---- Track info -----------------------------------------------------------

  async function showTrack(trackId) {
    track = null;
    tags = null;
    if (trackId === null) {
      $(".np-title").textContent = "Not playing";
      $(".np-artist").textContent = "";
      $(".np-album").textContent = "";
      setArt(null);
      renderPanel();
      return;
    }
    const [[t], [art], [tg]] = await Promise.all([
      pulsar.library.getTracks([trackId]),
      pulsar.library.getArtwork([trackId]),
      pulsar.library.getTags([trackId]),
    ]);
    if (disposed || state?.trackId !== trackId) return; // changed meanwhile
    track = t ?? null;
    tags = tg ?? null;
    $(".np-title").textContent = track?.title ?? "Unknown track";
    $(".np-artist").textContent = track?.artist ?? "";
    $(".np-album").textContent = [track?.album, track?.year].filter(Boolean).join(" · ");
    setArt(art?.url ?? null);
    renderPanel();
  }

  function setArt(url) {
    img.hidden = !url;
    empty.hidden = !!url;
    if (url) img.src = url;
    else img.removeAttribute("src");
    backdrop.style.backgroundImage = url && useBackdrop ? `url("${url}")` : "none";
  }

  // ---- Progress (interpolated between position events) --------------------------

  function positionNow() {
    if (!state) return 0;
    const elapsed = state.status === "playing" ? Date.now() - state.sampledAt : 0;
    const pos = state.positionMs + Math.max(0, elapsed);
    return state.durationMs ? Math.min(pos, state.durationMs) : pos;
  }

  function drawProgress() {
    frame = 0;
    if (disposed) return;
    const pos = positionNow();
    const dur = state?.durationMs ?? 0;
    fill.style.width = dur ? `${(pos / dur) * 100}%` : "0";
    posEl.textContent = formatTime(pos);
    durEl.textContent = dur ? formatTime(dur) : "";
    if (state?.status === "playing") frame = requestAnimationFrame(drawProgress);
  }

  let shownStatus = null;
  function setState(next) {
    state = { ...state, ...next };
    // Redraw the icon only when the status changes: position events arrive
    // about 4 times a second, and replacing the button's content under the
    // cursor would swallow the click.
    if (state.status !== shownStatus) {
      shownStatus = state.status;
      toggleBtn.innerHTML = state.status === "playing" ? ICONS.pause : ICONS.play;
    }
    if (!frame) frame = requestAnimationFrame(drawProgress);
  }

  // ---- Panel ------------------------------------------------------------------

  async function renderPanel() {
    for (const b of root.querySelectorAll("[data-panel]")) b.classList.toggle("is-active", b.dataset.panel === panel);
    if (panel === "queue") return renderQueue();
    const field = (id) => tags?.fields.find((f) => f.id === id)?.values.join("\n\n") ?? "";
    let text = "";
    if (panel === "lyrics") text = field("lyrics") || stripLrc(field("synced_lyrics"));
    else text = field("comment");
    panelBody.innerHTML = "";
    const div = document.createElement("div");
    div.className = text ? "np-text" : "np-none";
    div.textContent = text || (track ? `No ${panel} for this track.` : "Nothing is playing.");
    panelBody.append(div);
  }

  async function renderQueue() {
    const queue = await pulsar.queue.get();
    if (disposed || panel !== "queue") return;
    const start = (queue.currentIndex ?? -1) + 1;
    const ids = queue.trackIds.slice(start, start + 50);
    const tracks = new Map((await pulsar.library.getTracks(ids)).map((t) => [t.id, t]));
    if (disposed || panel !== "queue") return;
    panelBody.innerHTML = "";
    if (ids.length === 0) {
      panelBody.innerHTML = '<div class="np-none">Nothing up next.</div>';
      return;
    }
    const list = document.createElement("ol");
    list.className = "np-queue";
    ids.forEach((id, i) => {
      const t = tracks.get(id);
      const li = document.createElement("li");
      li.title = "Double-click to play";
      li.innerHTML = '<span class="np-q-title"></span><span class="np-q-artist"></span>';
      li.querySelector(".np-q-title").textContent = t?.title ?? "Unknown track";
      li.querySelector(".np-q-artist").textContent = t?.artist ?? "";
      li.addEventListener("dblclick", () => pulsar.queue.playAt(start + i, id).catch((e) => pulsar.ui.showNotice(String(e))));
      list.append(li);
    });
    panelBody.append(list);
  }

  // ---- Wiring -----------------------------------------------------------------

  root.addEventListener("click", (e) => {
    const target = /** @type {HTMLElement} */ (e.target);
    const act = target.closest("[data-act]")?.dataset.act;
    if (act === "prev") pulsar.playback.previous();
    if (act === "next") pulsar.playback.next();
    if (act === "toggle") pulsar.playback.toggle();
    const tab = target.closest("[data-panel]")?.dataset.panel;
    if (tab) {
      panel = tab;
      renderPanel();
    }
    const bar = target.closest(".np-progress");
    if (bar && state?.durationMs) {
      const rect = bar.getBoundingClientRect();
      pulsar.playback.seek(((e.clientX - rect.left) / rect.width) * state.durationMs);
    }
  });

  const unsubscribe = [
    pulsar.events.on("playback.state_changed", (s) => setState(s)),
    pulsar.events.on("playback.position", (p) => {
      if (p.trackId === state?.trackId) setState(p);
    }),
    pulsar.events.on("playback.track_changed", (c) => {
      state = { ...state, trackId: c.trackId };
      showTrack(c.trackId);
    }),
    pulsar.events.on("queue.changed", () => {
      if (panel === "queue") renderQueue();
    }),
    pulsar.settings.onChange((key, value) => {
      if (key === "backdrop") {
        useBackdrop = value === true;
        setArt(img.hidden ? null : img.src);
      }
    }),
  ];

  (async () => {
    const settings = await pulsar.settings.getAll();
    panel = PANELS.some(([id]) => id === settings.default_panel) ? settings.default_panel : "queue";
    useBackdrop = settings.backdrop !== false;
    const s = await pulsar.playback.getState();
    if (disposed) return;
    setState(s);
    await showTrack(s.trackId);
  })().catch((e) => pulsar.log.error(e));

  return () => {
    disposed = true;
    if (frame) cancelAnimationFrame(frame);
    unsubscribe.forEach((u) => u());
  };
}

function formatTime(ms) {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** LRC → plain lines ("[01:02.30]Hello" → "Hello"). */
function stripLrc(lrc) {
  return lrc
    .split("\n")
    .map((line) => line.replace(/^(\[[^\]]*\])+/, "").trim())
    .filter((line, i, all) => line || (i > 0 && all[i - 1]))
    .join("\n");
}
