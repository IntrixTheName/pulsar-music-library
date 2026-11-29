fn main() {
    // The official modules are bundled from ../build/modules (built by
    // `npm run build:modules`). Make sure the folder exists so plain `cargo`
    // builds and tests work before the modules were built.
    let _ = std::fs::create_dir_all("../build/modules");
    tauri_build::build()
}
