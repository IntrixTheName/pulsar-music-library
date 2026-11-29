// Builds Pulsar's official modules (modules/<id>/) into build/modules/<id>/,
// the folder the installer bundles as read-only resources and debug builds
// read directly (src-tauri/src/lib.rs, bundled_modules_dir).
//
// Each module folder holds module.toml, src/main.ts (the entry point) and an
// optional assets/ folder copied as-is. esbuild bundles the TypeScript (and
// anything it imports, e.g. modules/shared/) into one ES module, main.js.
// Type checking is separate: `tsc -p modules` (part of `npm run build`).
//
//   node scripts/build-modules.mjs          build once
//   node scripts/build-modules.mjs --watch  rebuild on change ("Reload modules" in Pulsar picks it up)

import { build, context } from "esbuild";
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const source = join(root, "modules");
const out = join(root, "build", "modules");
const watch = process.argv.includes("--watch");

const modules = readdirSync(source).filter(
  (name) => statSync(join(source, name)).isDirectory() && existsSync(join(source, name, "module.toml")),
);

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

/** Copy the manifest and assets (again after each rebuild in watch mode). */
function copyStatic(id) {
  const dest = join(out, id);
  mkdirSync(dest, { recursive: true });
  cpSync(join(source, id, "module.toml"), join(dest, "module.toml"));
  const assets = join(source, id, "assets");
  if (existsSync(assets)) cpSync(assets, join(dest, "assets"), { recursive: true });
}

const options = (id) => ({
  entryPoints: [join(source, id, "src", "main.ts")],
  outfile: join(out, id, "main.js"),
  bundle: true,
  format: "esm",
  platform: "browser",
  target: "es2022",
  charset: "utf8",
  legalComments: "none",
  sourcemap: watch ? "inline" : false,
  logLevel: "warning",
  plugins: [
    {
      name: "copy-static",
      setup(b) {
        b.onEnd(() => copyStatic(id));
      },
    },
  ],
});

if (watch) {
  for (const id of modules) {
    const ctx = await context(options(id));
    await ctx.watch();
  }
  console.log(`watching ${modules.length} module(s): ${modules.join(", ")}`);
} else {
  await Promise.all(modules.map((id) => build(options(id))));
  writeFileSync(join(out, ".built"), new Date().toISOString() + "\n");
  console.log(`built ${modules.length} official module(s) into build/modules: ${modules.join(", ")}`);
}
