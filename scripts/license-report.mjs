// Lists the license of every Rust and npm dependency, from src-tauri/Cargo.lock
// and package-lock.json. Writes docs/reference/dependency-licenses.md and
// THIRD-PARTY-NOTICES.txt, which the installers ship.
//
//   npm ci
//   node scripts/license-report.mjs          write both files
//   node scripts/license-report.mjs --check  only fail if the notices are out of date
//
// Rerun it after any dependency change and before every release. It exits with
// 1 if a dependency's license isn't on the lists below, so a new license is
// reviewed before it ships instead of being noticed later, or if a shipped
// package has no license text. A package without one goes in SUPPLIED_TEXTS.
//
// Needs cargo, node and node_modules, and nothing else is installed.
//
// What counts as shipped:
//   Rust  `cargo tree` for each release target, following normal dependencies
//         and skipping proc macros. Build scripts and proc macros run on the
//         build machine, so they are listed as build tools.
//   npm   What isn't marked `dev` in package-lock.json, minus the packages that
//         only hold TypeScript types.
//
// A build tool that only a Linux build host uses can land in "not built for the
// release targets" when this runs on Windows, and the reverse. That only moves
// it between two lists that don't ship.

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const manifest = join(root, "src-tauri", "Cargo.toml");
const out = join(root, "docs", "reference", "dependency-licenses.md");
const noticesFile = join(root, "THIRD-PARTY-NOTICES.txt");
const textsDir = join(root, "scripts", "license-texts");
const check = process.argv.includes("--check");

// MPL-2.0 section 3.2: people who get the installer are told where the source is.
const SOURCE_URL = "https://github.com/IntrixTheName/pulsar-music-library";

const TARGETS = { windows: "x86_64-pc-windows-msvc", linux: "x86_64-unknown-linux-gnu" };

// In order of preference, for a dependency that offers a choice.
const PERMISSIVE = [
  "MIT",
  "0BSD",
  "MIT-0",
  "CC0-1.0",
  "Unlicense",
  "ISC",
  "Zlib",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BSL-1.0",
  "Unicode-3.0",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
];
// Fine to ship, but its source has to be available: see "MPL-2.0 dependencies" in the report.
const FILE_COPYLEFT = ["MPL-2.0"];
// Not meant for code, and accepted only for what doesn't ship (caniuse-lite's data).
const BUILD_ONLY_OK = ["CC-BY-4.0"];
// npm packages outside `dev` that only hold types, so nothing reaches the bundle.
const TYPES_ONLY = /^(@types\/.*|csstype)$/;
// `-sys` crates that only declare operating system calls.
const NO_NATIVE_LIBRARY = ["windows-sys", "linux-raw-sys", "inotify-sys"];
// These don't ask for their text or a copyright notice to be kept.
const NO_NOTICE_NEEDED = ["0BSD", "MIT-0", "CC0-1.0", "Unlicense"];
// How to recognize a license's text, and what its file is usually called.
const TEXTS = {
  MIT: { text: /permission is hereby granted, free of charge/i, file: /mit/i },
  "MIT-0": { text: /permission is hereby granted, free of charge/i, file: /mit/i },
  "0BSD": { text: /permission to use, copy, modify/i, file: /0bsd/i },
  "CC0-1.0": { text: /cc0|creative commons/i, file: /cc0/i },
  Unlicense: { text: /free and unencumbered/i, file: /unlicense/i },
  ISC: { text: /permission to use, copy, modify/i, file: /isc/i },
  Zlib: { text: /altered source versions must be plainly marked/i, file: /zlib/i },
  "BSD-2-Clause": { text: /redistribution and use/i, file: /bsd/i },
  "BSD-3-Clause": { text: /redistribution and use/i, file: /bsd|whatwg/i },
  "BSL-1.0": { text: /boost software license/i, file: /boost|bsl/i },
  "Unicode-3.0": { text: /unicode/i, file: /unicode/i },
  "Apache-2.0": { text: /apache license/i, file: /apache|a2/i },
  "Apache-2.0 WITH LLVM-exception": { text: /llvm/i, file: /llvm/i },
  "MPL-2.0": { text: /mozilla public license/i, file: /mpl/i },
};
// Shipped packages that don't include their license text: [license, file in scripts/license-texts].
const SUPPLIED_TEXTS = {
  "alloc-stdlib": ["BSD-3-Clause", "alloc-no-stdlib.txt"],
  dasp_frame: ["MIT", "dasp.txt"],
  dasp_sample: ["MIT", "dasp.txt"],
  dlopen2: ["MIT", "dlopen2.txt"],
  lofty: ["MIT", "lofty.txt"],
  ogg_pager: ["MIT", "lofty.txt"],
  realfft: ["MIT", "realfft.txt"],
  "webview2-com": ["MIT", "webview2-rs.txt"],
  "webview2-com-sys": ["MIT", "webview2-rs.txt"],
  "@tauri-apps/plugin-dialog": ["MIT", "tauri-plugins.txt"],
  "@tauri-apps/plugin-opener": ["MIT", "tauri-plugins.txt"],
};
// What ships without being in a lockfile, written by hand in scripts/license-texts.
const OTHER_COMPONENTS = [
  ["Rust standard library", "rust-standard-library.txt"],
  ["SQLite", "sqlite.txt"],
  ["Microsoft Edge WebView2 SDK (Windows)", "webview2-sdk.txt"],
  ["Installer tools (Windows)", "windows-installer-tools.txt"],
];

const readText = (path) => readFileSync(path, "utf8").replace(/^﻿/, "").replace(/\r\n/g, "\n").trim();

/** An SPDX expression as a tree. Older crates write "MIT/Apache-2.0" for OR. */
function parseLicense(expression) {
  const tokens = expression
    .replace(/\s*\/\s*/g, " OR ")
    .replace(/([()])/g, " $1 ")
    .trim()
    .split(/\s+/);
  let at = 0;
  const parseOr = () => {
    const parts = [parseAnd()];
    while (tokens[at] === "OR") {
      at++;
      parts.push(parseAnd());
    }
    return parts.length === 1 ? parts[0] : { or: parts };
  };
  const parseAnd = () => {
    const parts = [parseAtom()];
    while (tokens[at] === "AND") {
      at++;
      parts.push(parseAtom());
    }
    return parts.length === 1 ? parts[0] : { and: parts };
  };
  const parseAtom = () => {
    if (tokens[at] === "(") {
      at++;
      const inner = parseOr();
      at++;
      return inner;
    }
    let id = tokens[at++];
    if (tokens[at] === "WITH") {
      id += ` WITH ${tokens[at + 1]}`;
      at += 2;
    }
    return { id };
  };
  return parseOr();
}

/** The licenses to use a dependency under, or null if no choice is acceptable. */
function elect(node, accepted) {
  if (node.id) return accepted.includes(node.id) ? [node.id] : null;
  if (node.and) {
    const parts = node.and.map((n) => elect(n, accepted));
    return parts.every(Boolean) ? [...new Set(parts.flat())] : null;
  }
  const options = node.or.map((n) => elect(n, accepted)).filter(Boolean);
  if (options.length === 0) return null;
  const cost = (licenses) => Math.max(...licenses.map((l) => accepted.indexOf(l)));
  return options.sort((a, b) => cost(a) - cost(b))[0];
}

/** The license files at the top of a package, by name. */
function licenseFiles(dir) {
  if (!dir || !existsSync(dir)) return null;
  return readdirSync(dir, { withFileTypes: true })
    .filter((e) => /^(licen[cs]e|copying|copyright|notice|unlicense)/i.test(e.name) || /^licenses?$/i.test(e.name))
    .map((e) => e.name);
}

/** A package's text for one license, or null. Its own file wins over a supplied one. */
function licenseText(p, license) {
  const known = TEXTS[license];
  if (known && p.files) {
    const files = p.files.map((name) => join(p.dir, name)).filter((path) => statSync(path).isFile());
    const matches = files.filter((path) => known.text.test(readText(path)));
    const own = matches.find((path) => known.file.test(basename(path))) ?? matches[0];
    if (own) return { text: readText(own), supplied: false };
  }
  const supplied = SUPPLIED_TEXTS[p.name];
  if (supplied?.[0] === license) return { text: readText(join(textsDir, supplied[1])), supplied: true };
  // The standard text, the same as Pulsar's own.
  if (license === "MPL-2.0") return { text: readText(join(root, "LICENSE")), supplied: true };
  return null;
}

function cargoTree(edges, target) {
  const output = execFileSync(
    "cargo",
    ["tree", "--locked", "--manifest-path", manifest, "-e", edges, "--target", target, "--prefix", "none", "--format", "{p}"],
    { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], maxBuffer: 1 << 28 },
  );
  const found = new Set();
  for (const line of output.split(/\r?\n/)) {
    const m = line.match(/^(\S+) v(\S+)/);
    if (m) found.add(`${m[1]}@${m[2]}`);
  }
  return found;
}

function rustPackages() {
  const metadata = JSON.parse(
    execFileSync("cargo", ["metadata", "--locked", "--format-version", "1", "--manifest-path", manifest], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
      maxBuffer: 1 << 28,
    }),
  );
  const shipped = {};
  const build = new Set();
  const dev = new Set();
  for (const [name, target] of Object.entries(TARGETS)) {
    shipped[name] = cargoTree("normal,no-proc-macro", target);
    for (const key of cargoTree("normal,build", target)) build.add(key);
    for (const key of cargoTree("normal,build,dev", target)) dev.add(key);
  }
  const members = new Set(metadata.workspace_members);
  return metadata.packages
    .filter((p) => !members.has(p.id))
    .map((p) => {
      const key = `${p.name}@${p.version}`;
      const platforms = Object.keys(TARGETS).filter((name) => shipped[name].has(key));
      return {
        ecosystem: "rust",
        name: p.name,
        version: p.version,
        license: p.license,
        repository: p.repository?.replace(/\.git$/, "") ?? `https://crates.io/crates/${p.name}/${p.version}`,
        source: `https://crates.io/crates/${p.name}/${p.version}`,
        authors: p.authors,
        dir: dirname(p.manifest_path),
        files: licenseFiles(dirname(p.manifest_path)),
        platforms,
        bucket: platforms.length ? "shipped" : build.has(key) ? "build" : dev.has(key) ? "dev" : "other",
      };
    });
}

function npmPackages() {
  const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8"));
  return Object.entries(lock.packages)
    .filter(([path]) => path)
    .map(([path, p]) => {
      const name = path.slice(path.lastIndexOf("node_modules/") + "node_modules/".length);
      const dir = join(root, path);
      const onDisk = existsSync(join(dir, "package.json"));
      const pkg = onDisk ? JSON.parse(readFileSync(join(dir, "package.json"), "utf8")) : {};
      const author = typeof pkg.author === "string" ? pkg.author : pkg.author?.name;
      return {
        ecosystem: "npm",
        name,
        version: p.version,
        license: p.license ?? null,
        repository: repositoryUrl(pkg),
        source: `https://www.npmjs.com/package/${name}/v/${p.version}`,
        authors: author ? [author] : [],
        dir,
        files: onDisk ? licenseFiles(dir) : null,
        platforms: [],
        bucket: p.dev ? "dev" : TYPES_ONLY.test(name) ? "types" : "shipped",
      };
    });
}

function repositoryUrl(pkg) {
  const url = typeof pkg.repository === "string" ? pkg.repository : pkg.repository?.url;
  return url?.replace(/^git\+/, "").replace(/\.git$/, "") ?? null;
}

// Plain comparison, so the notices come out the same in every locale.
const compare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const packages = [...rustPackages(), ...npmPackages()].sort(
  (a, b) => compare(a.name, b.name) || a.version.localeCompare(b.version, "en", { numeric: true }),
);

const notOnDisk = packages.filter((p) => p.bucket === "shipped" && p.files === null);
if (notOnDisk.length) {
  console.error(`Not on disk: ${notOnDisk.map((p) => p.name).join(", ")}. Run npm ci first.`);
  process.exit(1);
}

for (const p of packages) {
  const accepted = [...PERMISSIVE, ...FILE_COPYLEFT, ...(p.bucket === "shipped" ? [] : BUILD_ONLY_OK)];
  if (!p.license) {
    p.usedUnder = null;
    continue;
  }
  // Given a choice, a shipped package is used under an option whose text is available.
  const tree = parseLicense(p.license);
  const withText = p.bucket === "shipped" ? accepted.filter((license) => licenseText(p, license)) : [];
  p.usedUnder = elect(tree, withText) ?? elect(tree, accepted);
}

const select = (ecosystem, bucket) => packages.filter((p) => p.ecosystem === ecosystem && p.bucket === bucket);
const shipped = packages.filter((p) => p.bucket === "shipped");
const flagged = packages.filter((p) => !p.usedUnder);
const copyleft = shipped.filter((p) => p.usedUnder?.some((l) => FILE_COPYLEFT.includes(l)));
const texts = (p) => (p.usedUnder ?? []).map((license) => ({ license, ...licenseText(p, license) }));
const suppliedText = shipped.filter((p) => texts(p).some((t) => t.supplied));
const noText = shipped.filter((p) => texts(p).some((t) => !t.text && !NO_NOTICE_NEEDED.includes(t.license)));
const withNotice = shipped.filter((p) => p.files?.some((f) => /^notice/i.test(f)));
const native = shipped.filter((p) => /-sys$|^x11(-dl)?$/.test(p.name) && !NO_NATIVE_LIBRARY.includes(p.name));

function counts(list) {
  const tally = new Map();
  for (const p of list) {
    for (const license of p.usedUnder ?? ["(needs review)"]) tally.set(license, (tally.get(license) ?? 0) + 1);
  }
  return [...tally].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
}

const cell = (text) => String(text).replace(/\|/g, "\\|");

function table(list, { platforms = false } = {}) {
  if (list.length === 0) return "None.\n";
  const rows = list.map((p) => {
    const text = p.files === null ? "not checked" : p.files.length ? p.files.join(", ") : "**none**";
    const on = p.platforms.length === 2 ? "both" : p.platforms.join("");
    const columns = [p.name, p.version, p.license ?? "**none declared**", p.usedUnder?.join(" + ") ?? "**needs review**", text];
    return `| ${(platforms ? [...columns, on] : columns).map(cell).join(" | ")} |`;
  });
  const head = ["Package", "Version", "Declared license", "Used under", "License files in the package"];
  const columns = platforms ? [...head, "Platform"] : head;
  return [`| ${columns.join(" | ")} |`, `|${columns.map(() => " --- |").join("")}`, ...rows, ""].join("\n");
}

const version = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;
const rows = [
  ["Rust, shipped in the installers", select("rust", "shipped")],
  ["Rust, build scripts and proc macros", select("rust", "build")],
  ["Rust, tests only", select("rust", "dev")],
  ["Rust, not built for the release targets", select("rust", "other")],
  ["npm, shipped in the installers", select("npm", "shipped")],
  ["npm, TypeScript types only", select("npm", "types")],
  ["npm, build and development tools", select("npm", "dev")],
];

const report = `# Dependency licenses

Generated by \`node scripts/license-report.mjs\` for Pulsar ${version}. Don't edit this file: rerun the script after a dependency changes.

This is an engineering inventory, not legal advice. Licenses are what each package declares in its manifest; the script doesn't read the source files.

## Summary

| Group | Packages |
| --- | ---: |
${rows.map(([label, list]) => `| ${label} | ${list.length} |`).join("\n")}
| **Total** | **${packages.length}** |

Licenses needing review: **${flagged.length}**.

"Used under" is the option Pulsar relies on when a package offers a choice, so a package with several options counts once here, and a package that needs several licenses at once counts under each.

| Shipped under | Packages |
| --- | ---: |
${counts(shipped).map(([license, n]) => `| ${license} | ${n} |`).join("\n")}

## MPL-2.0 dependencies

Their source has to stay available to whoever gets the installer (MPL-2.0 section 3.2).

| Package | Version | Source |
| --- | --- | --- |
${copyleft.map((p) => `| ${p.name} | ${p.version} | ${p.repository ?? "**unknown**"} |`).join("\n")}

## Native libraries

Shipped crates that bind a native library. The license above covers the crate, not the library behind it.

| Crate | Version | Platform |
| --- | --- | --- |
${native.map((p) => `| ${p.name} | ${p.version} | ${p.platforms.length === 2 ? "both" : p.platforms.join("")} |`).join("\n")}

## Not in the lockfiles

Written by hand in \`scripts/license-report.mjs\`, so check it when the packaging changes. License notes for the system libraries are from general knowledge of those projects, not from reading their packages.

| Component | License | Where it goes |
| --- | --- | --- |
| Rust standard library | MIT OR Apache-2.0, with some bundled code under other licenses | Compiled into Pulsar on every platform |
| SQLite, through \`libsqlite3-sys\` | Public domain | Compiled into Pulsar on every platform |
| WebView2 loader, inside \`webview2-com-sys\` | Microsoft's BSD-style SDK license, not the crate's MIT | Compiled into Pulsar on Windows |
| Microsoft C runtime | Visual Studio redistribution terms | Compiled into Pulsar on Windows |
| WebView2 runtime | Microsoft's terms | Not shipped: the installer downloads it from Microsoft when it's missing |
| NSIS and WiX installer code | zlib/libpng, bzip2 and CPL for NSIS; MS-RL for WiX | Part of the Windows installers |
| GTK, WebKitGTK, GLib, libsoup and similar | Mostly LGPL | Not shipped: the .deb and .rpm use the distro's packages |
| ALSA | LGPL-2.1 | Not shipped: the .deb and .rpm use the distro's package |
| D-Bus | AFL-2.1 OR GPL-2.0-or-later | Not shipped: the .deb and .rpm use the distro's package |
| ffmpeg | Not applicable | Not shipped: people point Pulsar at their own copy |

## Shipped packages with no license text

These don't include the text for the license they're used under. \`THIRD-PARTY-NOTICES.txt\` takes it from \`scripts/license-texts\`, or for MPL-2.0 from Pulsar's own \`LICENSE\`, which is the same text.

${suppliedText.length ? suppliedText.map((p) => `- ${p.name} ${p.version} (${p.usedUnder.join(" + ")})`).join("\n") : "None."}
${noText.length ? `\nNo text found, so these still need one in \`SUPPLIED_TEXTS\`:\n\n${noText.map((p) => `- ${p.name} ${p.version} (${p.usedUnder.join(" + ")})`).join("\n")}\n` : ""}
## Shipped packages with a NOTICE file

Apache-2.0 section 4(d) carries these along when the package is used under Apache-2.0.

${withNotice.length ? withNotice.map((p) => `- ${p.name} ${p.version}, used under ${p.usedUnder?.join(" + ")}`).join("\n") : "None."}

## Rust

### Shipped in the installers

${table(select("rust", "shipped"), { platforms: true })}
### Build scripts and proc macros

These run on the build machine and aren't linked into Pulsar.

${table(select("rust", "build"))}
### Tests only

${table(select("rust", "dev"))}
### Not built for the release targets

In \`Cargo.lock\` for macOS, Android, other architectures and optional features.

${table(select("rust", "other"))}
## npm

### Shipped in the installers

Bundled into the frontend by Vite.

${table(select("npm", "shipped"))}
### TypeScript types only

Marked as runtime dependencies in the lockfile, but nothing from them reaches the bundle.

${table(select("npm", "types"))}
### Build and development tools

${table(select("npm", "dev"))}`;

/** The file the installers ship. One file covers Windows and Linux. */
function buildNotices() {
  const heavy = "=".repeat(78);
  const light = "-".repeat(78);
  const line = (p) => {
    const authors = p.authors.map((a) => a.replace(/\s*[<(][^>)]*[>)]/g, "")).filter(Boolean).join(", ");
    return [`${p.name} ${p.version}`, authors, p.repository].filter(Boolean).join(" | ");
  };
  const groups = new Map();
  const noNotice = [];
  for (const p of shipped) {
    for (const { license, text } of texts(p)) {
      if (!text) noNotice.push(`${line(p)} | ${license}`);
      else groups.set(text, [...(groups.get(text) ?? []), line(p)]);
    }
  }
  const others = OTHER_COMPONENTS.map(([title, file]) => `${light}\n${title}\n${light}\n\n${readText(join(textsDir, file))}`);
  const entries = [...groups].map(([text, lines]) => `${light}\n${lines.join("\n")}\n${light}\n\n${text}`);
  return `THIRD-PARTY NOTICES FOR PULSAR

Pulsar is licensed under the Mozilla Public License 2.0. The license is in the LICENSE file next to this one, and the source code is at ${SOURCE_URL}.

Pulsar includes the components below. This one file covers Windows and Linux, so some of them are only used on one platform. Generated by scripts/license-report.mjs; don't edit it by hand.

${heavy}
SOURCE CODE OF MPL-2.0 COMPONENTS
${heavy}

These are used unmodified. Their source code is available here:

${copyleft.map((p) => `${p.name} ${p.version}: ${p.source}`).join("\n")}

${heavy}
OTHER COMPONENTS
${heavy}

${others.join("\n\n")}

${heavy}
RUST AND NPM PACKAGES
${heavy}

Each section lists packages (name and version | authors | repository), then the license text they share.

${entries.join("\n\n")}
${
  noNotice.length
    ? `\n${heavy}\nNO NOTICE REQUIRED\n${heavy}\n\nThese are used under a license that doesn't ask for a notice:\n\n${noNotice.join("\n")}\n`
    : ""
}`;
}

const notices = buildNotices();

if (check) {
  const current = existsSync(noticesFile) ? readFileSync(noticesFile, "utf8").replace(/\r\n/g, "\n") : "";
  if (current !== notices) {
    console.error("THIRD-PARTY-NOTICES.txt is out of date. Run node scripts/license-report.mjs and commit the result.");
    process.exitCode = 1;
  } else {
    console.log("THIRD-PARTY-NOTICES.txt is up to date.");
  }
} else {
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, report);
  writeFileSync(noticesFile, notices);

  for (const [label, list] of rows) console.log(`${String(list.length).padStart(4)}  ${label}`);
  console.log(`${String(packages.length).padStart(4)}  total`);
  console.log(`\nShipped under:`);
  for (const [license, n] of counts(shipped)) console.log(`${String(n).padStart(4)}  ${license}`);
  console.log(`\nShipped with a supplied license text: ${suppliedText.length}`);
  console.log(`Wrote docs/reference/dependency-licenses.md and THIRD-PARTY-NOTICES.txt (${Math.round(notices.length / 1024)} KB)`);
}

if (flagged.length) {
  console.error(`\n${flagged.length} license(s) need review. Add one to the lists in this script only once it has been reviewed:`);
  for (const p of flagged) console.error(`  ${p.ecosystem} ${p.name} ${p.version} [${p.bucket}]: ${p.license ?? "none declared"}`);
  process.exitCode = 1;
}
if (noText.length) {
  console.error(`\n${noText.length} shipped package(s) have no license text. Add one to SUPPLIED_TEXTS:`);
  for (const p of noText) console.error(`  ${p.ecosystem} ${p.name} ${p.version}: ${p.usedUnder.join(" + ")}`);
  process.exitCode = 1;
}
