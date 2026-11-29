// The detail pane: the selected albums' tracks with every embedded picture
// and the folder images, an image to work with (a file, the clipboard, a
// dropped file, or any picture shown here or in the grid), and the actions.
// Embedded pictures change through `library.writePictures` (a job, file by
// file, Pulsar's safe-write protocol); folder images through
// `library.saveFolderImage`.

import type { EmbeddedPicture, ImageInfo, Job, PictureAction, PictureType, PictureWriteResult, Pulsar, Track, TrackPictures } from "pulsar";
import { h, message, replace } from "../../shared/dom";
import { describeImage, formatBytes, Model } from "./model";

/** Drag-and-drop type carrying an image's cache name between the grid and the pane. */
export const IMAGE_DRAG_TYPE = "application/x-pulsar-image";

/** Most tracks whose pictures are listed; actions still apply to all. */
const MAX_LISTED = 200;

const TYPE_LABELS: [PictureType, string][] = [
  ["front", "Front cover"],
  ["back", "Back cover"],
  ["leaflet", "Leaflet"],
  ["media", "Media (CD)"],
  ["artist", "Artist"],
  ["lead-artist", "Lead artist"],
  ["band", "Band"],
  ["band-logo", "Band logo"],
  ["illustration", "Illustration"],
  ["other", "Other"],
];

function typeLabel(t: PictureType): string {
  return TYPE_LABELS.find(([id]) => id === t)?.[1] ?? t.replace(/-/g, " ");
}

/** MP4 pictures have no type (the first one is the cover). */
function isMp4(path: string): boolean {
  return /\.(m4a|m4b|m4p|mp4)$/i.test(path);
}

export function mountDetail(pulsar: Pulsar, model: Model, root: HTMLElement): () => void {
  const title = h("div", { class: "am-title" });
  const sub = h("div", { class: "pulsar-muted am-sub" });
  const revealBtn = h("button", { class: "pulsar-button pulsar-button--small", title: "Select these tracks in the Library" }, "Show in Library");
  const source = h("div", { class: "am-source" });
  const actions = h("div", { class: "am-actions" });
  const status = h("div", { class: "am-status" });
  const list = h("div", { class: "am-tracks" });
  const panel = h(
    "div",
    { class: "pulsar-panel am-detail" },
    h("div", { class: "am-detail-head" }, h("div", { class: "am-head-text" }, title, sub), revealBtn),
    h("div", { class: "pulsar-scroll am-detail-body" }, source, actions, status, list),
  );
  root.append(panel);

  let chosen: ImageInfo | null = null;
  let targets: number[] = [];
  let tracks = new Map<number, Track>();
  let pictures = new Map<number, TrackPictures>();
  let loadingPictures = false;
  let job: Job<PictureWriteResult> | null = null;
  let busy = false;
  let gone = false;
  let loadSeq = 0;
  let replaceAll = false;

  const setStatus = (text: string, kind: "muted" | "error" | "ok" = "muted") =>
    replace(status, text ? h("div", { class: kind === "error" ? "pulsar-error" : kind === "ok" ? "am-ok" : "pulsar-muted" }, text) : null);

  revealBtn.addEventListener("click", () => targets.length && pulsar.ui.revealTracks(targets));

  // ---- The image to work with ------------------------------------------------------

  const choose = (info: ImageInfo | null, from?: string) => {
    chosen = info;
    if (info && from) setStatus(`Image from ${from}: ${describeImage(info)}`);
    draw();
  };

  const importBlob = async (blob: Blob, from: string) => {
    try {
      choose(await pulsar.images.import(blob), from);
    } catch (e) {
      setStatus(`That image can't be used: ${message(e)}`, "error");
    }
  };

  const pickFile = async () => {
    try {
      const info = await pulsar.files.openImage({ title: "Choose an image" });
      if (info) choose(info, info.name);
    } catch (e) {
      setStatus(message(e), "error");
    }
  };

  const pasteButton = async () => {
    try {
      const items = await navigator.clipboard.read();
      for (const item of items) {
        const type = item.types.find((t) => t.startsWith("image/"));
        if (type) return void importBlob(await item.getType(type), "the clipboard");
      }
      setStatus("The clipboard holds no image.", "error");
    } catch {
      setStatus("Pulsar can't read the clipboard here; press Ctrl+V instead.", "error");
    }
  };

  const onPaste = (e: ClipboardEvent) => {
    if (!root.isConnected || !targets.length) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
    const file = [...(e.clipboardData?.files ?? [])].find((f) => f.type.startsWith("image/"));
    if (!file) return;
    e.preventDefault();
    void importBlob(file, "the clipboard");
  };
  document.addEventListener("paste", onPaste);

  const dropTarget = (el: HTMLElement) => {
    el.addEventListener("dragover", (e) => {
      const types = e.dataTransfer?.types ?? [];
      if (!types.includes("Files") && !types.includes(IMAGE_DRAG_TYPE)) return;
      e.preventDefault();
      e.dataTransfer!.dropEffect = "copy";
      el.classList.add("is-drop");
    });
    el.addEventListener("dragleave", () => el.classList.remove("is-drop"));
    el.addEventListener("drop", async (e) => {
      el.classList.remove("is-drop");
      const dt = e.dataTransfer;
      if (!dt) return;
      e.preventDefault();
      const name = dt.getData(IMAGE_DRAG_TYPE);
      if (name) {
        const info = await pulsar.images.get(name);
        if (info) choose(info, "the dropped picture");
        return;
      }
      const file = [...dt.files].find((f) => f.type.startsWith("image/") || /\.(jpe?g|png|webp|gif|bmp)$/i.test(f.name));
      if (file) void importBlob(file, file.name);
      else setStatus("Drop an image file (JPEG, PNG, WebP, GIF, BMP).", "error");
    });
  };
  dropTarget(source);

  // ---- Running actions -------------------------------------------------------------

  const settingNumber = async (key: string, fallback: number) => {
    const v = await pulsar.settings.get(key);
    return typeof v === "number" ? v : fallback;
  };

  const summarize = (r: PictureWriteResult, verb: string) => {
    const parts = [`${verb} ${r.updated.length.toLocaleString()} file${r.updated.length === 1 ? "" : "s"}`];
    if (r.unchanged.length) parts.push(`${r.unchanged.length.toLocaleString()} already as asked`);
    if (r.failed.length) {
      const first = r.failed[0];
      const name = tracks.get(first.trackId)?.title ?? `track ${first.trackId}`;
      parts.push(`${r.failed.length.toLocaleString()} failed (${name}: ${first.reason})`);
    }
    return parts.join(" · ");
  };

  const runPictures = async (ids: number[], action: PictureAction, verb = "Wrote") => {
    if (busy || !ids.length) return;
    busy = true;
    draw();
    try {
      job = await pulsar.library.writePictures(ids, action);
      const unsubscribe = job.onProgress((info) => {
        if (info.state === "running") setStatus(`${info.label}: ${info.message ?? ""}`);
        drawProgress(info.done, info.total);
      });
      try {
        const r = await job.done;
        setStatus(summarize(r, verb), r.failed.length ? "error" : "ok");
      } catch (e) {
        if (e instanceof Error && e.name === "AbortError") {
          const partial = job.info().result as PictureWriteResult | null;
          setStatus(`Cancelled. ${partial ? summarize(partial, verb) : ""}`);
        } else {
          setStatus(message(e), "error");
        }
      } finally {
        unsubscribe();
      }
    } catch (e) {
      setStatus(message(e), "error");
    } finally {
      job = null;
      busy = false;
      drawProgress(0, null);
      draw();
      void loadPictures();
    }
  };

  const progress = h("div", { class: "am-progress", hidden: true }, h("div", { class: "am-progress-bar" }));
  const cancelBtn = h("button", { class: "pulsar-button pulsar-button--small", onclick: () => void job?.cancel() }, "Cancel");
  const drawProgress = (done: number, total: number | null) => {
    const on = busy && !!job;
    progress.hidden = !on;
    cancelBtn.hidden = !on;
    (progress.firstElementChild as HTMLElement).style.width = total ? `${Math.round((done / total) * 100)}%` : "0%";
  };

  /** The tracks actions apply to: the checked ones, else all targets. */
  const checked = new Set<number>();
  const actionIds = () => (checked.size ? targets.filter((id) => checked.has(id)) : targets);

  /** Bytes an embed adds (negative: saves), from the listed pictures. */
  const embedEstimate = (ids: number[], image: ImageInfo): { bytes: number; exact: boolean } => {
    let bytes = 0;
    let exact = true;
    for (const id of ids) {
      const p = pictures.get(id);
      if (!p) {
        exact = false;
        bytes += image.bytes;
        continue;
      }
      const mp4 = isMp4(tracks.get(id)?.path ?? "");
      const replaced = p.pictures.filter((x, i) => (replaceAll ? true : mp4 ? i === 0 : x.type === "front"));
      bytes += image.bytes - replaced.reduce((n, x) => n + x.bytes, 0);
    }
    return { bytes, exact };
  };

  const embed = async () => {
    if (!chosen) return;
    const ids = actionIds();
    const { bytes } = embedEstimate(ids, chosen);
    const limit = (await settingNumber("confirm_mb", 20)) * 1024 * 1024;
    const what = replaceAll ? "replace every picture with" : "embed";
    if (bytes > limit && !window.confirm(`This adds ${formatBytes(bytes)} across ${ids.length.toLocaleString()} files. Continue?`)) return;
    if (replaceAll && !window.confirm(`Remove every embedded picture of ${ids.length.toLocaleString()} track${ids.length === 1 ? "" : "s"} and ${what} this image as the front cover?`)) return;
    await runPictures(ids, { kind: "set", image: chosen.image, type: "front", replaceAll });
  };

  /** Save folder images, asking before replacing existing ones. */
  const saveFolder = async (groups: { trackIds: number[]; image: string }[]) => {
    if (busy || !groups.length) return;
    busy = true;
    draw();
    try {
      const written: string[] = [];
      const recycled: string[] = [];
      const failed: string[] = [];
      const blocked: { trackIds: number[]; image: string; existing: string[] }[] = [];
      for (const g of groups) {
        const r = await pulsar.library.saveFolderImage(g.trackIds, g.image);
        written.push(...r.written);
        failed.push(...r.failed.map((f) => `${f.folder}: ${f.reason}`));
        if (r.existing.length) blocked.push({ ...g, existing: r.existing });
      }
      if (blocked.length) {
        const files = blocked.flatMap((b) => b.existing);
        const shown = files.slice(0, 5).join("\n");
        const more = files.length > 5 ? `\n… and ${files.length - 5} more` : "";
        if (window.confirm(`Replace ${files.length === 1 ? "this image" : `these ${files.length} images`}? They go to the recycle bin.\n\n${shown}${more}`)) {
          for (const b of blocked) {
            const r = await pulsar.library.saveFolderImage(b.trackIds, b.image, { replace: true });
            written.push(...r.written);
            recycled.push(...r.recycled);
            failed.push(...r.failed.map((f) => `${f.folder}: ${f.reason}`));
          }
        }
      }
      const parts: string[] = [];
      parts.push(written.length ? `Saved ${written.length} folder image${written.length === 1 ? "" : "s"}` : "No folder image saved");
      if (recycled.length) parts.push(`${recycled.length} moved to the recycle bin`);
      if (failed.length) parts.push(`failed: ${failed[0]}`);
      setStatus(parts.join(" · "), failed.length ? "error" : written.length ? "ok" : "muted");
    } catch (e) {
      setStatus(message(e), "error");
    } finally {
      busy = false;
      draw();
      void loadPictures();
    }
  };

  const extractCovers = () => {
    const ids = new Set(actionIds());
    const groups: { trackIds: number[]; image: string }[] = [];
    const missing: string[] = [];
    for (const a of model.selectedAlbums()) {
      const trackIds = a.album.trackIds.filter((id) => ids.has(id));
      if (!trackIds.length) continue;
      const image = trackIds.map((id) => a.embedded[a.album.trackIds.indexOf(id)]).find((x): x is string => !!x);
      if (image) groups.push({ trackIds, image });
      else missing.push(a.album.album ?? "Unknown album");
    }
    if (!groups.length) return setStatus("No embedded cover to extract.", "error");
    if (missing.length) setStatus(`No embedded cover in ${missing.join(", ")}.`);
    void saveFolder(groups);
  };

  const resize = async () => {
    const maxSize = await settingNumber("resize_max_px", 1000);
    const quality = await settingNumber("jpeg_quality", 90);
    const ids = actionIds();
    const big = ids.flatMap((id) => pictures.get(id)?.pictures ?? []).filter((p) => Math.max(p.width, p.height) > maxSize);
    const listedAll = ids.every((id) => pictures.has(id));
    if (listedAll && !big.length) return setStatus(`Every listed picture is ${maxSize} px or smaller.`);
    const n = listedAll ? `${big.length} picture${big.length === 1 ? "" : "s"}` : "pictures";
    if (!window.confirm(`Resize ${n} larger than ${maxSize} px to JPEG (quality ${quality}) in ${ids.length.toLocaleString()} track${ids.length === 1 ? "" : "s"}?`)) return;
    await runPictures(ids, { kind: "resize", maxSize, quality }, "Resized pictures in");
  };

  const removeAll = async () => {
    const ids = actionIds();
    if (!window.confirm(`Remove every embedded picture from ${ids.length.toLocaleString()} track${ids.length === 1 ? "" : "s"}? Folder images stay.`)) return;
    await runPictures(ids, { kind: "remove" }, "Removed pictures from");
  };

  // ---- Drawing -----------------------------------------------------------------------

  const drawSource = () => {
    const pick = h("button", { class: "pulsar-button pulsar-button--small", onclick: () => void pickFile() }, "Choose file…");
    const paste = h("button", { class: "pulsar-button pulsar-button--small", onclick: () => void pasteButton() }, "Paste");
    const preview = chosen
      ? h("img", { class: "am-source-img", src: chosen.url, alt: "", draggable: "true" })
      : h("div", { class: "am-source-empty" }, "＋");
    if (chosen) {
      const name = chosen.image;
      preview.addEventListener("dragstart", (e) => (e as DragEvent).dataTransfer?.setData(IMAGE_DRAG_TYPE, name));
    }
    const shrink = chosen && Math.max(chosen.width, chosen.height) > 0
      ? h("button", {
          class: "pulsar-button pulsar-button--small",
          title: "Use a copy fitted into the Resize size from this module's settings",
          onclick: async () => {
            if (!chosen) return;
            try {
              const max = await settingNumber("resize_max_px", 1000);
              const q = await settingNumber("jpeg_quality", 90);
              const out = await pulsar.images.resize(chosen.image, { maxSize: max, quality: q });
              if (out.image === chosen.image) setStatus(`The image is already ${max} px or smaller.`);
              else choose(out, `a resized copy`);
            } catch (e) {
              setStatus(message(e), "error");
            }
          },
        }, "Shrink")
      : null;
    replace(
      source,
      preview,
      h(
        "div",
        { class: "am-source-text" },
        chosen
          ? [h("div", null, h("strong", null, "Image to use")), h("div", { class: "pulsar-muted" }, describeImage(chosen))]
          : [h("div", null, h("strong", null, "No image chosen")), h("div", { class: "pulsar-muted" }, "Drop an image here, paste one (Ctrl+V), or use a picture below.")],
        h(
          "div",
          { class: "am-source-buttons" },
          pick,
          paste,
          shrink,
          chosen ? h("button", { class: "pulsar-button pulsar-button--small", onclick: () => choose(null) }, "Clear") : null,
        ),
      ),
    );
  };

  const drawActions = () => {
    const n = actionIds().length;
    const scope = checked.size ? `${n} checked track${n === 1 ? "" : "s"}` : `${n.toLocaleString()} track${n === 1 ? "" : "s"}`;
    const estimate = chosen && n ? embedEstimate(actionIds(), chosen) : null;
    const estimateText = estimate
      ? `${estimate.exact ? "" : "≈ "}${estimate.bytes >= 0 ? `adds ${formatBytes(estimate.bytes)}` : `saves ${formatBytes(-estimate.bytes)}`} across ${n.toLocaleString()} file${n === 1 ? "" : "s"}`
      : "";
    const btn = (label: string, run: () => void, opts: { disabled?: boolean; danger?: boolean; primary?: boolean; title?: string | null } = {}) =>
      h(
        "button",
        {
          class: `pulsar-button pulsar-button--small${opts.danger ? " pulsar-button--danger" : ""}${opts.primary ? " pulsar-button--primary" : ""}`,
          disabled: busy || !n || !!opts.disabled,
          title: opts.title ?? null,
          onclick: run,
        },
        label,
      );
    const replaceBox = h("input", { type: "checkbox" });
    replaceBox.checked = replaceAll;
    replaceBox.addEventListener("change", () => {
      replaceAll = replaceBox.checked;
      draw();
    });
    const hasEmbedded = model.selectedAlbums().some((a) => a.embedded.some((e) => e));
    replace(
      actions,
      h("div", { class: "am-actions-scope pulsar-faint" }, `Actions apply to ${scope}.`),
      h(
        "div",
        { class: "am-action-row" },
        btn("Embed as front cover", () => void embed(), { disabled: !chosen, primary: true, title: chosen ? null : "Choose an image first" }),
        h("label", { class: "pulsar-checkbox", title: "Remove every other embedded picture (back covers, artist pictures, …)" }, replaceBox, "Replace all pictures"),
        h("span", { class: "pulsar-faint am-estimate" }, estimateText),
      ),
      h(
        "div",
        { class: "am-action-row" },
        btn("Save as folder image", () => chosen && void saveFolder([{ trackIds: actionIds(), image: chosen.image }]), { disabled: !chosen, title: "Save the image next to the tracks, named as in Settings › Library › Artwork" }),
        btn("Extract cover to folder image", extractCovers, { disabled: !hasEmbedded, title: "Save each album's embedded cover as its folder image" }),
      ),
      h(
        "div",
        { class: "am-action-row" },
        btn("Set type to Front cover", () => void runPictures(actionIds(), { kind: "setType", type: "front" }, "Updated"), {
          disabled: !hasEmbedded,
          title: "The picture shown as the cover (the first one when none is a front cover) becomes the front cover",
        }),
        btn("Resize embedded…", () => void resize(), { disabled: !hasEmbedded }),
        btn("Remove embedded pictures…", () => void removeAll(), { disabled: !hasEmbedded, danger: true }),
      ),
      h("div", { class: "am-action-row" }, progress, cancelBtn),
    );
    drawProgress(job?.info().done ?? 0, job?.info().total ?? null);
  };

  const pictureChip = (trackId: number, p: EmbeddedPicture, index: number, mp4: boolean) => {
    const img = h("img", { src: p.url, alt: "", draggable: "true", loading: "lazy" });
    img.addEventListener("dragstart", (e) => (e as DragEvent).dataTransfer?.setData(IMAGE_DRAG_TYPE, p.image));
    const type = mp4
      ? h("span", { class: "pulsar-faint", title: "MP4 pictures have no type; the first one is the cover" }, index === 0 ? "Cover" : "Picture")
      : (() => {
          const select = h("select", { class: "pulsar-select am-type", disabled: busy });
          const known = TYPE_LABELS.some(([id]) => id === p.type);
          for (const [id, label] of known ? TYPE_LABELS : [...TYPE_LABELS, [p.type, typeLabel(p.type)] as [PictureType, string]]) {
            const o = h("option", { value: id }, label);
            if (id === p.type) o.selected = true;
            select.append(o);
          }
          select.addEventListener("change", () =>
            void runPictures([trackId], { kind: "setType", image: p.image, type: select.value as PictureType }, "Updated"),
          );
          return select;
        })();
    return h(
      "div",
      { class: "am-pic", title: p.description ? `“${p.description}”` : null },
      img,
      h(
        "div",
        { class: "am-pic-text" },
        type,
        h("div", { class: "pulsar-faint" }, describeImage(p)),
        h(
          "div",
          { class: "am-pic-buttons" },
          h("button", { class: "pulsar-button pulsar-button--small", onclick: () => choose(p, "this picture") }, "Use"),
          h(
            "button",
            {
              class: "pulsar-icon-button",
              title: "Remove this picture from this track",
              disabled: busy,
              onclick: () => void runPictures([trackId], { kind: "remove", images: [p.image] }, "Removed a picture from"),
            },
            "×",
          ),
        ),
      ),
    );
  };

  const drawList = () => {
    if (!targets.length) {
      replace(list);
      return;
    }
    const listed = targets.slice(0, MAX_LISTED);
    // Folder images of the listed tracks' folders.
    const folders = new Map<string, TrackPictures["folderImage"]>();
    for (const id of listed) {
      const f = pictures.get(id)?.folderImage;
      if (f) folders.set(f.path, f);
    }
    const folderRows = [...folders.values()].map((f) =>
      f
        ? h(
            "div",
            { class: "am-folder" },
            (() => {
              const img = h("img", { src: f.url, alt: "", draggable: "true", loading: "lazy" });
              img.addEventListener("dragstart", (e) => (e as DragEvent).dataTransfer?.setData(IMAGE_DRAG_TYPE, f.image));
              return img;
            })(),
            h("div", { class: "am-pic-text" }, h("div", { class: "am-path", title: f.path }, f.path), h("div", { class: "pulsar-faint" }, describeImage(f))),
            h("button", { class: "pulsar-button pulsar-button--small", onclick: () => choose(f, "the folder image") }, "Use"),
          )
        : null,
    );
    const allBox = h("input", { type: "checkbox", title: "Check all" });
    allBox.checked = checked.size > 0 && targets.every((id) => checked.has(id));
    allBox.indeterminate = checked.size > 0 && !allBox.checked;
    allBox.addEventListener("change", () => {
      if (allBox.checked) targets.forEach((id) => checked.add(id));
      else checked.clear();
      draw();
    });
    const rows = listed.map((id) => {
      const t = tracks.get(id);
      const p = pictures.get(id);
      const box = h("input", { type: "checkbox" });
      box.checked = checked.has(id);
      box.addEventListener("change", () => {
        if (box.checked) checked.add(id);
        else checked.delete(id);
        draw();
      });
      const mp4 = isMp4(t?.path ?? "");
      const pics = p
        ? p.error
          ? h("div", { class: "pulsar-error" }, p.error)
          : p.pictures.length
            ? p.pictures.map((pic, i) => pictureChip(id, pic, i, mp4))
            : h("span", { class: "pulsar-faint" }, "No embedded pictures")
        : h("span", { class: "pulsar-faint" }, loadingPictures ? "Reading…" : "");
      const number = t?.trackNumber !== null && t?.trackNumber !== undefined ? String(t.trackNumber) : "";
      const row = h(
        "div",
        { class: "am-track" },
        h("label", { class: "am-track-head" }, box, h("span", { class: "am-track-no pulsar-faint" }, number), h("span", { class: "am-track-title", title: t?.path ?? "" }, t?.title ?? `Track ${id}`)),
        h("div", { class: "am-pics" }, pics),
      );
      row.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        pulsar.ui.showTrackMenu([id], e);
      });
      return row;
    });
    replace(
      list,
      h("div", { class: "pulsar-section-header" }, "Folder image", folderRows.length ? null : h("span", { class: "pulsar-faint am-none" }, "none")),
      folderRows,
      h("div", { class: "pulsar-section-header am-tracks-header" }, allBox, `Tracks (${targets.length.toLocaleString()})`),
      rows,
      targets.length > MAX_LISTED ? h("div", { class: "pulsar-muted am-more" }, `The pictures of the first ${MAX_LISTED} tracks are listed; actions apply to all ${targets.length.toLocaleString()}.`) : null,
    );
  };

  const drawHead = () => {
    const albums = model.selectedAlbums();
    revealBtn.disabled = !targets.length;
    if (!albums.length) {
      title.textContent = "No album selected";
      sub.textContent = "Select one or more albums (Ctrl+click, Shift+click).";
      return;
    }
    if (albums.length === 1) {
      const a = albums[0].album;
      title.textContent = a.album ?? "Unknown album";
      sub.textContent = [a.artist, a.year, `${targets.length.toLocaleString()} track${targets.length === 1 ? "" : "s"}`].filter(Boolean).join(" · ");
    } else {
      title.textContent = `${albums.length.toLocaleString()} albums`;
      sub.textContent = `${targets.length.toLocaleString()} tracks`;
    }
  };

  const draw = () => {
    if (gone) return;
    drawHead();
    drawSource();
    drawActions();
    drawList();
  };

  // ---- Loading --------------------------------------------------------------------------

  const loadPictures = async () => {
    const seq = ++loadSeq;
    const ids = targets.slice(0, MAX_LISTED);
    if (!ids.length) {
      pictures = new Map();
      tracks = new Map();
      draw();
      return;
    }
    loadingPictures = true;
    try {
      const list = await pulsar.library.getTracks(targets);
      if (seq !== loadSeq) return;
      tracks = new Map(list.map((t) => [t.id, t]));
      draw();
      const next = new Map<number, TrackPictures>();
      for (let i = 0; i < ids.length; i += 25) {
        const chunk = await pulsar.library.getPictures(ids.slice(i, i + 25));
        if (seq !== loadSeq || gone) return;
        for (const p of chunk) next.set(p.trackId, p);
        pictures = new Map([...pictures, ...next].filter(([id]) => ids.includes(id)));
        draw();
      }
      pictures = next;
    } catch (e) {
      if (seq === loadSeq) setStatus(message(e), "error");
    } finally {
      if (seq === loadSeq) {
        loadingPictures = false;
        draw();
      }
    }
  };

  const sync = () => {
    const next = model.targetTrackIds();
    const same = next.length === targets.length && next.every((id, i) => id === targets[i]);
    if (!same) {
      targets = next;
      for (const id of [...checked]) if (!targets.includes(id)) checked.delete(id);
      pictures = new Map([...pictures].filter(([id]) => targets.includes(id)));
      void loadPictures();
    }
    draw();
  };

  const offModel = model.subscribe(sync);
  const offChanged = pulsar.events.on("library.tracks_changed", ({ trackIds }) => {
    if (!busy && trackIds.some((id) => targets.includes(id))) void loadPictures();
  });
  sync();

  return () => {
    gone = true;
    offModel();
    offChanged();
    document.removeEventListener("paste", onPaste);
  };
}
