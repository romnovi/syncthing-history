//! Embeds the built UI. Every file is gzipped here once, so the binary holds
//! only the compressed bytes and never compresses anything at runtime.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a build script reports errors by panicking")]

use flate2::{Compression, write::GzEncoder};
use std::{env, fmt::Write as _, fs, io::Write as _, path::Path, path::PathBuf};

fn main() {
    let dist = env::var_os("UI_DIST")
        .map_or_else(|| Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../ui/dist"), PathBuf::from);
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-env-changed=UI_DIST");
    println!("cargo:rerun-if-changed={}", dist.display());

    let mut files = Vec::new();
    collect(&dist, "", &mut files);
    files.sort();

    if !files.iter().any(|(name, _)| name == "index.html") {
        // A release without a UI is always a mistake; a dev build is not.
        let release = env::var("PROFILE").as_deref() == Ok("release");
        assert!(!release, "no UI build in {}; run `pnpm build` in ui/ first", dist.display());
        println!("cargo:warning=UI not built, embedding a placeholder page");
        let page = out.join("placeholder.html");
        fs::write(&page, "<!doctype html><title>syncthing-history</title><p>UI not built.").unwrap();
        files = vec![("index.html".into(), page)];
    }

    let mut table = String::from("pub static ASSETS: &[(&str, &[u8])] = &[\n");
    for (i, (name, path)) in files.iter().enumerate() {
        let mut gz = GzEncoder::new(Vec::new(), Compression::best());
        gz.write_all(&fs::read(path).unwrap()).unwrap();
        let packed = out.join(format!("asset{i}.gz"));
        fs::write(&packed, gz.finish().unwrap()).unwrap();
        writeln!(table, "    ({name:?}, include_bytes!({:?})),", packed.display().to_string()).unwrap();
    }
    table.push_str("];\n");
    fs::write(out.join("assets.rs"), table).unwrap();
}

fn collect(dir: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            println!("cargo:rerun-if-changed={}", entry.path().display());
            collect(&entry.path(), &format!("{name}/"), files);
        } else {
            files.push((name, entry.path()));
        }
    }
}
