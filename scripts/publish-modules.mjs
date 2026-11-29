// Publishes the official modules to two GitHub releases, apart from Pulsar's
// own releases (run by .github/workflows/modules.yml):
//
//   "Modules"            tag `modules`: the newest zip of each module, named
//                        pulsar-module-<id>.zip so its download link never
//                        changes, plus modules.json and SHA256SUMS.txt.
//   "Modules - Archive"  tag `modules-archive`: the versions they replaced,
//                        pulsar-module-<id>-<version>.zip, the newest KEEP of
//                        each module.
//
// Both are created with "Set as latest" off, so GitHub's latest release, which
// Pulsar's update check reads, stays the newest Pulsar release.
//
// A module is published when its module.toml version differs from the one in
// the Modules release's modules.json. Bump the version to publish a change;
// a lower version than the published one is refused.
//
//   npm run build:modules && node scripts/publish-modules.mjs            publish
//   node scripts/publish-modules.mjs --dry-run                           only say what would change
//
// Needs `gh` signed in with write access (GH_TOKEN in Actions) and, unless
// --dry-run, the `zip` command. To test it without GitHub, PUBLISH_MODULES_FAKE_GH
// and PUBLISH_MODULES_FAKE_ZIP can each name a Node script that stands in for
// that command.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const built = join(root, "build", "modules");
const dryRun = process.argv.includes("--dry-run");
const KEEP = Number(process.env.KEEP ?? 3);
const LATEST = { tag: "modules", title: "Modules" };
const ARCHIVE = { tag: "modules-archive", title: "Modules - Archive" };
const repo = process.env.GITHUB_REPOSITORY ?? gh(["repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner"]).trim();
const server = process.env.GITHUB_SERVER_URL ?? "https://github.com";
const commit = process.env.GITHUB_SHA ?? execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();

/** Run `gh` or `zip`, or the Node script standing in for it (see above). */
function tool(name, args, options = {}) {
  const fake = process.env[`PUBLISH_MODULES_FAKE_${name.toUpperCase()}`];
  const [command, prefix] = fake ? [process.execPath, [fake]] : [name, []];
  return execFileSync(command, [...prefix, ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], ...options });
}
function gh(args) {
  return tool("gh", args, { cwd: root });
}

/** `major.minor.patch` as numbers (suffixes ignored), or null. */
function versionKey(v) {
  const parts = String(v).trim().split(/[-+]/)[0].split(".");
  const nums = [0, 1, 2].map((i) => (parts[i] === undefined ? 0 : Number(parts[i])));
  return parts[0] !== "" && nums.every((n) => Number.isInteger(n) && n >= 0) ? nums : null;
}
function compareVersions(a, b) {
  const x = versionKey(a) ?? [0, 0, 0];
  const y = versionKey(b) ?? [0, 0, 0];
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return 0;
}

/** The top-level keys of a module.toml we need (they come before any [[settings]]). */
function readManifest(file) {
  const head = readFileSync(file, "utf8").split(/^\s*\[/m)[0];
  const value = (key) => head.match(new RegExp(`^${key}\\s*=\\s*"?([^"\\r\\n]*)"?`, "m"))?.[1]?.trim() ?? "";
  return { id: value("id"), name: value("name"), version: value("version"), api: Number(value("api")), minPulsar: value("min_pulsar") };
}

/** The release with this tag, or null when it doesn't exist yet. */
function release(tag) {
  try {
    return JSON.parse(gh(["release", "view", tag, "--repo", repo, "--json", "assets,body"]));
  } catch (e) {
    if (/not found/i.test(String(e.stderr ?? e.message))) return null;
    throw e;
  }
}

function sha256(file) {
  return createHash("sha256").update(readFileSync(file)).digest("hex");
}

// ---- What is built, and what is published ----------------------------------------

if (!existsSync(built)) {
  console.error("build/modules is missing: run `npm run build:modules` first");
  process.exit(1);
}
const modules = readdirSync(built, { withFileTypes: true })
  .filter((e) => e.isDirectory() && existsSync(join(built, e.name, "module.toml")))
  .map((e) => ({ ...readManifest(join(built, e.name, "module.toml")), dir: join(built, e.name) }))
  .sort((a, b) => a.id.localeCompare(b.id));

const work = mkdtempSync(join(tmpdir(), "pulsar-modules-"));
const latest = release(LATEST.tag);
const archive = release(ARCHIVE.tag);
let index = [];
if (latest?.assets.some((a) => a.name === "modules.json")) {
  gh(["release", "download", LATEST.tag, "--repo", repo, "-p", "modules.json", "-D", work, "--clobber"]);
  index = JSON.parse(readFileSync(join(work, "modules.json"), "utf8"));
}
const published = new Map(index.map((m) => [m.id, m]));

const changes = [];
for (const m of modules) {
  const old = published.get(m.id);
  if (old && old.version === m.version) continue;
  if (old && compareVersions(m.version, old.version) < 0) {
    console.error(`${m.id} ${m.version} is older than the published ${old.version}; refusing to publish it`);
    process.exit(1);
  }
  changes.push({ module: m, old });
}

if (changes.length === 0) {
  console.log("Every module's version is already published; nothing to do. Bump a module's version to publish it.");
  rmSync(work, { recursive: true, force: true });
  process.exit(0);
}
for (const { module: m, old } of changes) {
  console.log(old ? `${m.id}: ${old.version} → ${m.version} (${old.version} moves to the archive)` : `${m.id}: ${m.version} (new)`);
}
if (dryRun) {
  console.log("--dry-run: nothing was changed.");
  rmSync(work, { recursive: true, force: true });
  process.exit(0);
}

// ---- Releases ------------------------------------------------------------------------

function ensureRelease(r, existing, notes) {
  if (existing) return;
  const file = join(work, `${r.tag}-notes.md`);
  writeFileSync(file, notes);
  gh(["release", "create", r.tag, "--repo", repo, "--title", r.title, "--notes-file", file, "--target", commit, "--latest=false"]);
  console.log(`created the "${r.title}" release`);
}
ensureRelease(LATEST, latest, "Official Pulsar modules. This text is replaced when they are published.");
ensureRelease(ARCHIVE, archive, "Older versions of the official Pulsar modules.");

// Move the replaced versions to the archive first, so nothing is lost if a later step fails.
const archiveAssets = new Set((archive?.assets ?? []).map((a) => a.name));
for (const { module: m, old } of changes) {
  if (!old) continue;
  const name = `pulsar-module-${m.id}-${old.version}.zip`;
  if (archiveAssets.has(name)) continue;
  const from = join(work, "old");
  mkdirSync(from, { recursive: true });
  gh(["release", "download", LATEST.tag, "--repo", repo, "-p", `pulsar-module-${m.id}.zip`, "-D", from, "--clobber"]);
  copyFileSync(join(from, `pulsar-module-${m.id}.zip`), join(work, name));
  gh(["release", "upload", ARCHIVE.tag, "--repo", repo, join(work, name), "--clobber"]);
  archiveAssets.add(name);
}

// Zip and upload the new versions.
const out = join(work, "out");
mkdirSync(out, { recursive: true });
for (const { module: m } of changes) {
  copyFileSync(join(root, "LICENSE"), join(m.dir, "LICENSE"));
  writeFileSync(
    join(m.dir, "SOURCE.txt"),
    `Part of Pulsar, licensed under the Mozilla Public License 2.0.\nSource code: ${server}/${repo}/tree/${commit}/modules/${m.id}\n`,
  );
  const zip = join(out, `pulsar-module-${m.id}.zip`);
  tool("zip", ["-r", "-q", zip, m.id], { cwd: built });
  gh(["release", "upload", LATEST.tag, "--repo", repo, zip, "--clobber"]);
  published.set(m.id, {
    id: m.id,
    name: m.name,
    version: m.version,
    api: m.api,
    minPulsar: m.minPulsar,
    file: `pulsar-module-${m.id}.zip`,
    sha256: sha256(zip),
    commit,
  });
}

// Prune the archive to the newest KEEP versions of each module.
const byModule = new Map();
for (const name of archiveAssets) {
  const match = name.match(/^pulsar-module-([a-z][a-z0-9-]*)-(\d+\.\d+\.\d+[^/]*)\.zip$/);
  if (!match) continue;
  if (!byModule.has(match[1])) byModule.set(match[1], []);
  byModule.get(match[1]).push({ name, version: match[2] });
}
for (const [, versions] of byModule) {
  versions.sort((a, b) => compareVersions(b.version, a.version));
  for (const { name } of versions.slice(KEEP)) {
    gh(["release", "delete-asset", ARCHIVE.tag, name, "--repo", repo, "-y"]);
    archiveAssets.delete(name);
    console.log(`archive: removed ${name} (more than ${KEEP} versions)`);
  }
}

// ---- Index, checksums and release text --------------------------------------------

const entries = [...published.values()].sort((a, b) => a.id.localeCompare(b.id));
writeFileSync(join(work, "modules.json"), JSON.stringify(entries, null, 2) + "\n");
writeFileSync(join(work, "SHA256SUMS.txt"), entries.map((e) => `${e.sha256}  ${e.file}\n`).join(""));
gh(["release", "upload", LATEST.tag, "--repo", repo, join(work, "modules.json"), join(work, "SHA256SUMS.txt"), "--clobber"]);

const page = (tag) => `${server}/${repo}/releases/tag/${tag}`;
const table = entries
  .map((e) => `| ${e.name || e.id} | ${e.version} | ${e.minPulsar ? `${e.minPulsar} or newer` : "any"} | \`${e.file}\` |`)
  .join("\n");
writeFileSync(
  join(work, "latest-notes.md"),
  `The official Pulsar modules, newest versions. Pulsar's installers already include them, so you only need a zip here for a module fix that isn't in your Pulsar yet.

**To install one:** Settings → General → Modules → **Install from zip…**. Your copy then replaces the module that came with Pulsar and no longer updates with it. To go back, choose **Revert to bundled** next to the module.

Older versions are on [${ARCHIVE.title}](${page(ARCHIVE.tag)}). \`SHA256SUMS.txt\` lists a checksum for each zip.

| Module | Version | Needs Pulsar | File |
|---|---|---|---|
${table}
`,
);
gh(["release", "edit", LATEST.tag, "--repo", repo, "--notes-file", join(work, "latest-notes.md")]);

const archived = [...archiveAssets].sort();
writeFileSync(
  join(work, "archive-notes.md"),
  `Older versions of the official Pulsar modules: the last ${KEEP} of each, replaced by the ones on [${LATEST.title}](${page(LATEST.tag)}). They're here to work around a problem in a newer version until it's fixed. A module's settings and data stay when you install an older version, but it may not read data that a newer version wrote.

Install one with Settings → General → Modules → **Install from zip…**, and choose **Revert to bundled** to go back to the module that came with Pulsar.

${archived.map((n) => `- \`${n}\``).join("\n") || "Nothing archived yet."}
`,
);
gh(["release", "edit", ARCHIVE.tag, "--repo", repo, "--notes-file", join(work, "archive-notes.md")]);

// Point the `modules` tag at the commit these zips were built from.
gh(["api", "-X", "PATCH", `repos/${repo}/git/refs/tags/${LATEST.tag}`, "-f", `sha=${commit}`, "-F", "force=true"]);

rmSync(work, { recursive: true, force: true });
console.log(`published ${changes.length} module(s) to ${page(LATEST.tag)}`);
