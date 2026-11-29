// Tests for the pure logic in the official modules, run with `npm run test:modules`.
// Bundles each test's source with esbuild (no test framework in the project).
//
//   node scripts/test-modules.mjs

import { build } from "esbuild";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { renderToStaticMarkup } from "react-dom/server";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const out = mkdtempSync(join(tmpdir(), "pulsar-module-tests-"));

async function load(path) {
  const outfile = join(out, `${path.replace(/[\\/.]/g, "_")}.mjs`);
  await build({ entryPoints: [join(root, path)], outfile, bundle: true, format: "esm", platform: "node", logLevel: "warning" });
  return import(pathToFileURL(outfile).href);
}

let failed = 0;
let passed = 0;
function test(name, fn) {
  try {
    fn();
    passed++;
  } catch (e) {
    failed++;
    console.error(`FAILED: ${name}\n${e.message}\n`);
  }
}
async function testAsync(name, fn) {
  try {
    await fn();
    passed++;
  } catch (e) {
    failed++;
    console.error(`FAILED: ${name}\n${e.message}\n`);
  }
}

const { compare } = await load("modules/shared/compare.ts");
const cases = JSON.parse(readFileSync(join(root, "src-tauri/test-fixtures/comparators.json"), "utf8"));
cases.forEach((c, i) => {
  test(`comparators.json case ${i}: ${JSON.stringify(c.values)} ${c.op} ${JSON.stringify(c.value)}`, () => {
    assert.equal(compare(c.values, c.op, c.value), c.expected);
  });
});

const lrc = await load("modules/lyrics/src/lrc.ts");
test("parseLrc keeps a section break, once, between lines", () => {
  const { lines } = lrc.parseLrc("[00:01.00]One\n\n\n[00:02.00]Two\n[00:03.00]\n\n[00:04.00]Three\n\n");
  assert.deepEqual(lines, [
    { time: 1000, text: "One" },
    { time: null, text: "" },
    { time: 2000, text: "Two" },
    { time: 3000, text: "" },
    { time: 4000, text: "Three" },
  ]);
});
test("parseLrc sorts stamped lines with their breaks", () => {
  const { lines } = lrc.parseLrc("[00:30.00][00:01.00]Chorus\n\n[00:10.00]Verse\n[00:40.00]End");
  assert.deepEqual(lines.map((l) => l.text), ["Chorus", "", "Verse", "Chorus", "", "End"]);
});
test("toLrc writes breaks as blank lines and parses back", () => {
  const lines = [{ time: 1000, text: "One" }, { time: null, text: "" }, { time: 2000, text: "Two" }];
  assert.equal(lrc.toLrc(lines), "[00:01.00]One\n\n[00:02.00]Two");
  assert.deepEqual(lrc.parseLrc(lrc.toLrc(lines)).lines, lines);
});

const engine = await load("modules/sync/src/engine.ts");
test("old conditions migrate to a condition list", () => {
  const p = engine.migrateProfile({ steps: [{ kind: "clear", field: "x", when: { field: "album", op: "notContains", value: "a" } }, { kind: "renumber" }] });
  assert.deepEqual(p.steps[0].when, { match: "all", conditions: [{ field: "album", op: "not_contains", value: "a" }] });
  assert.equal(p.steps[1].when ?? null, null);
});
test("conditions see earlier steps' values, with any or all", () => {
  const tracks = [{ id: 1, path: "a.mp3", values: new Map([["album", ["A"]]]), original: new Map(), ids: new Map([["album", "album"]]), recipe: { format: "copy", lyrics: true, artwork: { mode: "keep" } }, renumber: false }];
  engine.transform(tracks, [
    { kind: "set", field: "album", value: "B" },
    { kind: "set", field: "genre", value: "Any", when: { match: "any", conditions: [{ field: "album", op: "is", value: "A" }, { field: "album", op: "is", value: "b" }] } },
    { kind: "set", field: "mood", value: "All", when: { match: "all", conditions: [{ field: "album", op: "is", value: "A" }, { field: "album", op: "is", value: "b" }] } },
  ]);
  assert.deepEqual(tracks[0].values.get("genre"), ["Any"]);
  assert.equal(tracks[0].values.get("mood"), undefined);
});

const template = await load("modules/shared/template.ts");
const source = (values, names) => ({ path: "D:/Music/song.mp3", values: new Map(Object.entries(values)), names: new Map(Object.entries(names ?? {})) });
test("a template fills its fields and adds no extension", () => {
  const t = source({ album_artist: ["ABBA"], album: ["Gold"], track_number: ["3"], title: ["SOS"] });
  assert.equal(template.placePath(t, "{albumartist}/{album}/[{disc}-]{track} {title}"), "ABBA/Gold/03 SOS");
});
test("{field|default} fills in for an empty field", () => {
  assert.equal(template.placePath(source({}), "{Series|_Albums}/{title}"), "_Albums/song");
  assert.equal(template.placePath(source({ "series": ["Hits"] }), "{Series|_Albums}/x"), "Hits/x");
  assert.equal(template.placePath(source({ tser: ["Hits"] }, { "series": "tser" }), "{Series|_Albums}/x"), "Hits/x", "by the field's name");
  assert.equal(template.placePath(source({ tser: [" "] }, { "series": "tser" }), "{Series|_Albums}/x"), "_Albums/x", "a blank value is empty");
});
test("a default counts as a value in a section, and can't make folders", () => {
  assert.equal(template.placePath(source({ title: ["T"] }), "[{disc|1}-]{title}"), "1-T");
  assert.equal(template.placePath(source({ title: ["T"] }), "[{disc}-]{title}"), "T");
  assert.equal(template.placePath(source({ title: ["T"] }), "{album|a/b}/{title}"), "a_b/T");
  assert.equal(template.placePath(source({ album: ["A/C"] }), "{album}"), "A_C");
});
test("names are safe on Windows", () => {
  assert.equal(template.placePath(source({ album: ["What? Now."], title: ["CON"] }), "{album}/{title}"), "What_ Now/CON_");
});
test("missing tokens are the ones outside sections without a value", () => {
  const t = source({ title: ["T"] });
  assert.deepEqual(template.missingTokens(t, "{album}/[{disc}-]{title}"), ["album"]);
  assert.deepEqual(template.missingTokens(t, "{album|Singles}/[{disc}-]{title}"), []);
  assert.deepEqual(template.missingTokens(source({ artist: ["A"] }), "{albumartist}/{title}"), [], "album artist falls back to artist, title to the file name");
});

const gain = await load("modules/replaygain/src/model.ts");
const gainAlbum = (key, album, trackIds) => ({ key, album, artist: "", albumArtist: null, folder: "", year: null, trackIds });
const gainTags = (over) => ({ ...gain.NO_TAGS, ...over });
test("gain values follow the reference levels", () => {
  assert.equal(gain.formatGain(gain.gainFor(-20)), "+2.00 dB");
  assert.equal(gain.formatGain(gain.gainFor(-11.46)), "-6.54 dB");
  assert.equal(gain.formatPeak(0.98765432), "0.987654");
  assert.equal(gain.r128For(-23), "0");
  assert.equal(gain.r128For(-13), "-2560", "Q7.8: 10 dB too loud");
  assert.equal(gain.r128For(-500), "32767", "16-bit range");
});
test("R128 reads back as the same gain playback uses", () => {
  // -18 LUFS needs no ReplayGain change; R128's value is 5 dB lower in reference.
  assert.equal(gain.r128ToGain(gain.r128For(-18)), 0);
  assert.equal(gain.r128ToGain("-2560"), -5);
  assert.equal(gain.r128ToGain(null), null);
  assert.equal(gain.parseGain("-6.54 dB"), -6.54);
  assert.equal(gain.parseGain("nope"), null);
});
test("existing tags are read per track, MP4 freeform keys by their last part", () => {
  const m = gain.existingFromRows([
    [1, "REPLAYGAIN_TRACK_GAIN", "-1 dB"],
    [1, "replaygain_album_peak", "0.5"],
    [2, "----:com.apple.iTunes:replaygain_track_gain", "+2 dB"],
    [3, "R128_ALBUM_GAIN", "-100"],
    [3, "REPLAYGAIN_UNRELATED", "x"],
  ]);
  assert.equal(m.get(1).trackGain, "-1 dB");
  assert.equal(m.get(1).albumPeak, "0.5");
  assert.equal(m.get(2).trackGain, "+2 dB");
  assert.equal(m.get(3).r128Album, "-100");
  assert.equal(gain.hasAlbumGain(m.get(3)), true);
  assert.equal(gain.hasTrackGain(m.get(3)), false);
});
test("album gain measures the whole album, even when only some tracks get tags", () => {
  const albums = [gainAlbum("a", "A", [1, 2, 3]), gainAlbum("b", "B", [4])];
  const [g] = gain.planGroups(albums, "selected", new Set([2]), new Map(), { missingOnly: false, albumGain: true });
  assert.deepEqual(g.measure, [1, 2, 3]);
  assert.deepEqual(g.targets, [2]);
  const [track] = gain.planGroups(albums, "selected", new Set([2]), new Map(), { missingOnly: false, albumGain: false });
  assert.deepEqual(track.measure, [2], "track gain alone needs only that track");
});
test("missing only skips tracks with what is asked for", () => {
  const albums = [gainAlbum("a", "A", [1, 2])];
  const existing = new Map([[1, gainTags({ trackGain: "-1 dB", albumGain: "-1 dB" })], [2, gainTags({ trackGain: "-1 dB" })]]);
  const withAlbum = gain.planGroups(albums, "library", new Set(), existing, { missingOnly: true, albumGain: true });
  assert.deepEqual(withAlbum[0].targets, [2], "track 2 has no album gain");
  assert.deepEqual(withAlbum[0].measure, [1, 2]);
  assert.deepEqual(gain.planGroups(albums, "library", new Set(), existing, { missingOnly: true, albumGain: false }), [], "both have a track gain");
  assert.equal(gain.planGroups(albums, "library", new Set(), existing, { missingOnly: false, albumGain: true })[0].targets.length, 2);
  // An R128 gain counts too.
  const opus = new Map([[1, gainTags({ r128Track: "0", r128Album: "0" })], [2, gainTags({ r128Track: "0", r128Album: "0" })]]);
  assert.deepEqual(gain.planGroups(albums, "library", new Set(), opus, { missingOnly: true, albumGain: true }), []);
});
test("tracks without an album get no album gain", () => {
  const [g] = gain.planGroups([gainAlbum("x", null, [1, 2])], "library", new Set(), new Map(), { missingOnly: true, albumGain: true });
  assert.equal(g.albumGain, false);
  const existing = new Map([[1, gainTags({ trackGain: "-1 dB" })]]);
  const [h] = gain.planGroups([gainAlbum("x", " ", [1, 2])], "library", new Set(), existing, { missingOnly: true, albumGain: true });
  assert.deepEqual(h.targets, [2], "track 1 misses nothing it can have");
});
const measured = (over) => ({ trackId: 1, loudness: -20, peak: 0.5, opus: false, error: null, ...over });
const measuredGroup = (over) => ({ tracks: [measured()], loudness: -24, peak: 0.9, complete: true, ...over });
test("a measurement gives each format its own tags", () => {
  assert.deepEqual(gain.valuesFor(measured(), measuredGroup(), true), { trackGain: "+2.00 dB", trackPeak: "0.500000", albumGain: "+6.00 dB", albumPeak: "0.900000" });
  assert.deepEqual(gain.valuesFor(measured({ opus: true }), measuredGroup(), true), { r128Track: "-768", r128Album: "256" }, "Opus has no peak tags");
  assert.deepEqual(gain.valuesFor(measured(), measuredGroup(), false), { trackGain: "+2.00 dB", trackPeak: "0.500000" });
  assert.deepEqual(gain.valuesFor(measured({ loudness: null, peak: null }), measuredGroup(), false), {}, "silence has no gain");
  assert.deepEqual(Object.keys(gain.valuesFor(measured(), measuredGroup({ complete: false }), true)), ["trackGain", "trackPeak"], "an album with a failed track gets no album gain");
});
const gainRow = (old, next, opus = false) => ({ trackId: 1, album: "A", opus, loudness: -20, peak: 0.5, error: null, old: gainTags(old), next, albumNote: null });
test("missing values are written and the same values aren't", () => {
  const fresh = gain.planRow(gainRow({}, { trackGain: "+2.00 dB", trackPeak: "0.500000" }), false);
  assert.deepEqual(fresh.changes, { replaygain_track_gain: ["+2.00 dB"], replaygain_track_peak: ["0.500000"] });
  assert.equal(fresh.replaced, 0);
  const same = gain.planRow(gainRow({ trackGain: "2.00 dB", trackPeak: "0.5" }, { trackGain: "+2.00 dB", trackPeak: "0.500000" }), true);
  assert.deepEqual(same.changes, {}, "spelled differently, but the same");
});
test("different values stay unless overwriting, which is counted for the prompt", () => {
  const row = gainRow({ trackGain: "-1.00 dB" }, { trackGain: "+2.00 dB", trackPeak: "0.500000" });
  const kept = gain.planRow(row, false);
  assert.deepEqual(kept.changes, { replaygain_track_peak: ["0.500000"] }, "a missing peak still fills in");
  assert.equal(kept.kept, 1);
  assert.equal(kept.replaced, 0);
  const replaced = gain.planRow(row, true);
  assert.deepEqual(replaced.changes, { replaygain_track_gain: ["+2.00 dB"], replaygain_track_peak: ["0.500000"] });
  assert.equal(replaced.replaced, 1);
});
test("Opus takes R128, and overwriting clears the ReplayGain tags playback would prefer", () => {
  const fresh = gain.planRow(gainRow({}, { r128Track: "768", r128Album: "256" }, true), false);
  assert.deepEqual(fresh.changes, { r128_track_gain: ["768"], r128_album_gain: ["256"] });
  const stale = gainRow({ trackGain: "-3.00 dB", trackPeak: "0.9" }, { r128Track: "768" }, true);
  assert.deepEqual(gain.planRow(stale, false).changes, {});
  assert.deepEqual(gain.planRow(stale, true).changes, { r128_track_gain: ["768"], replaygain_track_gain: [], replaygain_track_peak: [] });
  // 768/256 + 5 = +8 dB through either tag: nothing to do.
  assert.deepEqual(gain.planRow(gainRow({ trackGain: "+8.00 dB" }, { r128Track: "768" }, true), true).changes, {});
});
test("rows cover the target tracks of the groups that finished", () => {
  const groups = [
    { key: "a", album: "A", measure: [1, 2], targets: [2], albumGain: true },
    { key: "b", album: "B", measure: [3], targets: [3], albumGain: true },
  ];
  const result = { index: 0, tracks: [measured({ trackId: 1 }), measured({ trackId: 2 })], loudness: -24, peak: 0.9, complete: true };
  const rows = gain.buildRows(groups, [result], new Map([[2, gainTags({ trackGain: "-1 dB" })]]));
  assert.deepEqual(rows.map((r) => r.trackId), [2], "a cancelled job lists only finished groups");
  assert.equal(rows[0].old.trackGain, "-1 dB");
  assert.equal(rows[0].next.albumGain, "+6.00 dB");
  const failed = gain.buildRows([groups[0]], [{ ...result, complete: false }], new Map());
  assert.equal(failed[0].next.albumGain, undefined);
  assert.match(failed[0].albumNote, /couldn't be measured/);
  // A cancelled job can finish a later group and not an earlier one.
  const later = gain.buildRows(groups, [{ index: 1, tracks: [measured({ trackId: 3 })], loudness: -24, peak: 0.9, complete: true }], new Map());
  assert.deepEqual(later.map((r) => r.trackId), [3]);
});

const customFormat = await load("modules/shared/custom-format.ts");
const encoderList = [
  { id: "mp3", extension: "mp3", modes: [{ mode: "cbr" }, { mode: "vbr" }] },
  { id: "flac", extension: "flac", modes: [{ mode: "lossless" }] },
];
test("a custom format's file extension and quality come from its encoder", () => {
  assert.equal(customFormat.customExtension({ encoder: "flac", mode: "lossless" }, encoderList), "flac");
  assert.equal(customFormat.customExtension({ encoder: "nope", mode: "cbr" }, encoderList), null);
  assert.equal(customFormat.customIsLossless({ encoder: "flac", mode: "lossless" }, encoderList), true);
  assert.equal(customFormat.customIsLossless({ encoder: "mp3", mode: "cbr" }, encoderList), false);
  assert.equal(customFormat.customIsLossless({ encoder: "nope", mode: "cbr" }, encoderList), false, "an unknown encoder gets the warning");
});

const play = await load("modules/shared/play.ts");
function fakeQueue(trackIds, currentIndex) {
  const calls = [];
  return {
    calls,
    queue: {
      get: async () => ({ trackIds: [...trackIds], currentIndex }),
      insert: async (ids, at) => {
        calls.push(["insert", ids, at]);
        trackIds.splice(currentIndex + 1, 0, ...ids);
      },
      playAt: async (index, id) => {
        calls.push(["playAt", index, id]);
      },
    },
  };
}
await testAsync("a track in the queue plays where it is, without a duplicate", async () => {
  const q = fakeQueue([5, 6, 7], 0);
  await play.playTrackNow(q, 7);
  assert.deepEqual(q.calls, [["playAt", 2, 7]]);
});
await testAsync("a track not in the queue goes in next and plays at that index", async () => {
  const q = fakeQueue([5, 6, 7], 1);
  await play.playTrackNow(q, 9);
  assert.deepEqual(q.calls, [["insert", [9], "next"], ["playAt", 2, 9]]);
});

const savedFormats = await load("modules/shared/saved-formats.ts");
const mp3 = { encoder: "mp3", mode: "cbr", value: 128 };
const flac = { encoder: "flac", mode: "lossless" };
test("saved format names are short and unique", () => {
  const list = [{ id: "a", name: "Phone", format: mp3 }];
  assert.equal(savedFormats.nameProblem("Car", list, null), null);
  assert.equal(savedFormats.nameProblem("  ", list, null), "Give the format a name.");
  assert.match(savedFormats.nameProblem("x".repeat(33), list, null), /32 characters/);
  assert.equal(savedFormats.nameProblem("x".repeat(32), list, null), null);
  assert.match(savedFormats.nameProblem(" phone ", list, null), /already/, "letter case doesn't count");
  assert.equal(savedFormats.nameProblem("Phone", list, "a"), null, "its own name");
});
test("a saved list survives a bad setting", () => {
  assert.deepEqual(savedFormats.parseSavedFormats(null), []);
  assert.deepEqual(savedFormats.parseSavedFormats("x"), []);
  const good = { id: "a", name: "Phone", format: mp3 };
  assert.deepEqual(savedFormats.parseSavedFormats([good, { id: 1 }, null, { id: "b", name: "n" }]), [good]);
});
test("menu values name saved formats", () => {
  const list = [{ id: "a", name: "Phone", format: mp3 }];
  assert.equal(savedFormats.savedFormatOf("saved:a", list).name, "Phone");
  assert.equal(savedFormats.savedFormatOf("saved:gone", list), null);
  assert.equal(savedFormats.savedFormatOf("custom", list), null);
  assert.equal(savedFormats.isSavedValue("saved:gone"), true);
  assert.equal(savedFormats.isSavedValue("mp3-v0"), false);
});

const syncEngine = engine;
const formatProfile = (preset, custom) => ({ steps: [{ kind: "format", preset, custom }, { kind: "renumber" }] });
test("sync steps follow the saved formats", () => {
  const list = [{ id: "a", name: "Phone", format: flac }];
  const edited = formatProfile("saved:a", mp3);
  assert.equal(syncEngine.applySavedFormats([edited], list), true);
  assert.deepEqual(edited.steps[0].custom, flac, "an edited format reaches the step");
  assert.equal(syncEngine.applySavedFormats([edited], list), false, "nothing more to do");
  const deleted = formatProfile("saved:gone", mp3);
  assert.equal(syncEngine.applySavedFormats([deleted], list), true);
  assert.equal(deleted.steps[0].preset, "custom", "a deleted format becomes Custom…");
  assert.deepEqual(deleted.steps[0].custom, mp3, "with the same settings");
  const preset = formatProfile("mp3-v0");
  assert.equal(syncEngine.applySavedFormats([preset], list), false);
});
test("a saved format reaches the backend as a custom format", () => {
  const track = () => ({ id: 1, path: "a.mp3", values: new Map(), original: new Map(), ids: new Map(), recipe: { format: "copy", lyrics: true, artwork: { mode: "keep" } }, renumber: false });
  const saved = track();
  syncEngine.transform([saved], [{ kind: "format", preset: "saved:a", custom: flac }]);
  assert.equal(saved.recipe.format, "custom");
  assert.deepEqual(saved.recipe.custom, flac);
  const plain = track();
  syncEngine.transform([plain], [{ kind: "format", preset: "mp3-v0", custom: flac }]);
  assert.equal(plain.recipe.format, "mp3-v0");
  assert.equal(plain.recipe.custom, undefined, "a preset takes no settings");
});
test("old profiles get an empty playlist prefix", () => {
  assert.equal(syncEngine.migrateProfile({ steps: [] }).playlistPrefix, "");
  assert.equal(syncEngine.migrateProfile({ steps: [], playlistPrefix: "/sd/" }).playlistPrefix, "/sd/");
});
test("playlist folders are cut only with a prefix, as a whole number", () => {
  assert.equal(syncEngine.migrateProfile({ steps: [] }).playlistCut, 0, "old profiles cut nothing");
  const cut = (playlistPrefix, playlistCut) => syncEngine.cutOf({ playlistPrefix, playlistCut });
  assert.equal(cut("/sd/", 1), 1);
  assert.equal(cut("  ", 2), 0, "no prefix: relative entries must lead to the file");
  assert.equal(cut("/sd/", -3), 0);
  assert.equal(cut("/sd/", 2.7), 2);
  assert.equal(cut("/sd/", Number.NaN), 0);
  assert.equal(cut("/sd/", 1000), 64);
});

const manager = await load("modules/library-manager/src/model.ts");
test("a strip list is split on commas and lines", () => {
  assert.deepEqual(manager.parseKeys(" major_brand, minor_version;\ncompatible_brands,, major_brand"), ["major_brand", "minor_version", "compatible_brands"]);
});
test("lossy conversions are told apart", () => {
  assert.equal(manager.lossyConversion("mp3", 320, "opus-160"), true);
  assert.equal(manager.lossyConversion("mp3", 320, "copy"), false, "keeping the format isn't a conversion");
  assert.equal(manager.lossyConversion("flac", 900, "mp3-v0"), false);
  assert.equal(manager.lossyConversion("m4a", 256, "mp3-v0"), true, "AAC");
  assert.equal(manager.lossyConversion("m4a", 900, "mp3-v0"), false, "ALAC");
});
test("a folder's tracks ignore letter case on Windows only", () => {
  assert.equal(manager.inFolder("D:\\Music\\a\\x.mp3", "d:\\music"), true);
  assert.equal(manager.inFolder("d:\\music\\x.mp3", "D:\\Music\\"), true);
  assert.equal(manager.inFolder("D:\\Musical\\x.mp3", "D:\\Music"), false);
  assert.equal(manager.inFolder("/srv/Music/a/x.mp3", "/srv/Music"), true);
  assert.equal(manager.inFolder("/srv/Music/x.mp3", "/srv/Music/"), true);
  assert.equal(manager.inFolder("/srv/music/x.mp3", "/srv/Music"), false, "another folder on Linux");
  assert.equal(manager.inFolder("/srv/Musical/x.mp3", "/srv/Music"), false);
  assert.equal(manager.inFolder("/x.mp3", "/"), true);
});
test("undo sends every file back, leaving the extension to the core", () => {
  const moved = [{ trackId: 1, from: "", to: "", fromRel: "old/Mr. Big.mp3", toRel: "new/x.mp3" }, { trackId: 2, from: "", to: "", fromRel: "noext", toRel: "x" }];
  assert.deepEqual(manager.undoItems(moved), [{ trackId: 1, path: "old/Mr. Big" }, { trackId: 2, path: "noext" }]);
});
test("a template source reads fields by id and by name", () => {
  const s = manager.sourceOf("a.mp3", [{ id: "TSER", name: "Series", key: "TSER", values: ["Hits"] }]);
  assert.deepEqual(s.values.get("tser"), ["Hits"]);
  assert.equal(s.names.get("series"), "tser");
});

const fields = await load("modules/tag-editor/src/fields.ts");
const fieldDef = (name) => ({ id: name, name, multi: false, custom: false, formats: [] });
test("the Columns menu lists fields A to Z, ignoring case, numbers in order", () => {
  const defs = ["Title", "album", "ALBUM ARTIST", "Track 10", "Track 2", "Émile"].map(fieldDef);
  assert.deepEqual(fields.byName(defs).map((d) => d.name), ["album", "ALBUM ARTIST", "Émile", "Title", "Track 2", "Track 10"]);
  assert.equal(defs[0].name, "Title", "the original order is left alone");
});
test("column widths are saved ones within limits, else defaults that suit the field", () => {
  assert.equal(fields.columnWidth("title", { title: 333 }), 333);
  assert.ok(fields.columnWidth("title", {}) > fields.columnWidth("track_number", {}) * 2, "titles get the room");
  assert.equal(fields.columnWidth("LOVE RATING", {}), 150);
  assert.equal(fields.columnWidth("title", { title: 3 }), 40);
  assert.equal(fields.columnWidth("title", { title: "wide" }), fields.columnWidth("title", {}));
  assert.equal(fields.clampColumnWidth(99999), 1200);
});

const detail = await load("modules/tag-editor/src/detail.ts");
test("detail rows show several values and a size", () => {
  assert.equal(detail.rowValue({ values: ["Pop", "Dance"] }), "Pop ; Dance");
  assert.equal(detail.rowSize({ size: 1024 }).replace(/\D/g, ""), "1024");
  assert.equal(detail.rowSize({ size: null }), "");
});

// Field names come from files, so they can be any of these. A plain object lookup
// finds them on Object.prototype instead of missing; #31 is React refusing the result.
const objectMembers = ["__proto__", ...Object.getOwnPropertyNames(Object.prototype)];
const coreFields = await load("src/utils/fields.ts");
const track = { id: 7, path: "C:/m/a.mp3", title: "T", favorite: false };
test("field-name lookups treat Object.prototype's names as ordinary tags", () => {
  for (const name of objectMembers) {
    assert.equal(coreFields.ownValue({ a: 1 }, name), undefined, name);
    assert.equal(coreFields.fieldHeader(name), name);
    assert.equal(coreFields.needsFetch(name), true, name);
    assert.equal(coreFields.fieldValue(name, track, new Map()), null, name);
    assert.equal(coreFields.fieldText(name, track, new Map()), "", name);
    const values = new Map([[name, new Map([[7, "its value"]])]]);
    assert.equal(coreFields.fieldValue(name, track, values), "its value", name);
    assert.equal(coreFields.fieldText(name, track, values), "its value", name);
  }
  assert.equal(coreFields.ownValue({ a: 1 }, "a"), 1);
  assert.equal(coreFields.fieldHeader("Track Number"), "#");
  assert.equal(coreFields.needsFetch("Title"), false);
  assert.equal(coreFields.fieldValue("Title", track, new Map()), "T");
});

const { TagSelect } = await load("src/components/TagSelect.tsx");
test("a tag picker renders options named after Object.prototype's members", () => {
  const html = renderToStaticMarkup(
    TagSelect({ value: "Album", options: { pinned: ["Album", "<Date Added>"], rest: objectMembers }, labels: { "<Date Added>": "Date Added" }, onChange() {} }),
  );
  for (const name of objectMembers) assert.ok(html.includes(`<option value="${name}">${name}</option>`), name);
  assert.ok(html.includes(">Date Added</option>"), "real labels still apply");
});

test("path templates treat those names as ordinary fields", () => {
  for (const name of objectMembers) {
    assert.equal(template.fieldKey(name), name.toLowerCase());
    assert.equal(template.aliasOf(name), undefined, name);
    const source = { path: "C:/m/a.mp3", values: new Map([[name.toLowerCase(), ["v"]]]) };
    assert.equal(template.tokenValue(source, name), "v", name);
  }
  assert.equal(template.fieldKey("Album Artist"), "album_artist", "real aliases still apply");
});

test("a change to a field with one of those names isn't lost", () => {
  const out = engine.changes({ values: new Map([["__proto__", ["new"]]]), original: new Map(), ids: new Map() });
  assert.deepEqual(Object.keys(out), ["__proto__"]);
  assert.equal(JSON.stringify(out), '{"__proto__":["new"]}');
  assert.equal({}.polluted, undefined);
});

test("Batch column widths ignore those names", () => {
  for (const name of objectMembers) assert.equal(fields.columnWidth(name, {}), 150, name);
});

const boundary = await load("src/components/ErrorBoundary.tsx");
test("an error boundary keeps the error's message", () => {
  assert.deepEqual(boundary.ErrorBoundary.getDerivedStateFromError(new Error("broke")), { error: "broke" });
  assert.deepEqual(boundary.ErrorBoundary.getDerivedStateFromError("plain text"), { error: "plain text" });
  assert.deepEqual(boundary.ErrorBoundary.getDerivedStateFromError(undefined), { error: "undefined" });
});

test("the window's content security policy stays strict", () => {
  const { csp } = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8")).app.security;
  assert.equal(typeof csp, "object", "a policy is set");
  const script = csp["script-src"];
  for (const word of ["unsafe-inline", "unsafe-eval", "*", "data:", "blob:", "https:"]) {
    assert.ok(!script.includes(word), `script-src has no ${word}`);
  }
  assert.ok(csp["default-src"] === "'self'", "anything not listed stays on the app's own origin");
  for (const name of Object.keys(csp)) assert.ok(!csp[name].split(" ").includes("*"), `${name} has no wildcard`);
  assert.equal(csp["object-src"], "'none'");
  assert.equal(csp["base-uri"], "'none'");
  assert.equal(csp["frame-src"], "'none'");
  assert.equal(csp["form-action"], "'none'");
  for (const directive of ["connect-src", "img-src", "media-src", "font-src"]) {
    assert.ok(!/https?:\/\/(?!\w+\.localhost\b)/.test(csp[directive]), `${directive} stays on this machine`);
  }
});

rmSync(out, { recursive: true, force: true });
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
