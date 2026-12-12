//! The Windows executable's own icon and version resource, and the versions
//! Settings' About section names.
//!
//! The icon is the same `planeweaver.ico` the desktop entry and the web
//! assets come from. The resource step is decided by the **target**, not the
//! build host, so a Linux cross release reaches it too; on Linux `winresource`
//! uses `llvm-rc`. A non-Windows target still does not run the resource step.
//!
//! About's values are read here, from the files that pin them, instead of
//! being typed into the source: `Cargo.toml` pins the core rev, `Cargo.lock`
//! resolves gpui-pre, gpui-kit and wgpu, `tools/dev/build-ffmpeg.sh` pins the
//! FFmpeg release, and the cast workspace pins tvpipe. A file that stops
//! naming its version fails this build rather than showing a stale or
//! invented string in the window.

use std::path::{Path, PathBuf};

/// The workspace root, two directories above this crate.
fn root() -> PathBuf {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("cargo names the crate directory");
    Path::new(&manifest)
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits two directories below the workspace root")
        .to_path_buf()
}

/// `text` with the first line that starts with `prefix`, cut after `marker`.
fn value_after<'a>(text: &'a str, prefix: &str, marker: &str) -> Option<&'a str> {
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with(prefix))?;
    let rest = &line[line.find(marker)? + marker.len()..];
    Some(&rest[..rest.find('"')?])
}

/// The `version` of one `[[package]]` block in `Cargo.lock`.
fn locked_version(lock: &str, name: &str) -> Option<String> {
    for block in lock.split("[[package]]") {
        let named = block
            .lines()
            .find_map(|line| value_after(line, "name =", "name = \""))
            .is_some_and(|found| found == name);
        if named {
            return block
                .lines()
                .find_map(|line| value_after(line, "version =", "version = \""))
                .map(str::to_string);
        }
    }
    None
}

/// One of About's pinned facts, or a build failure naming the file.
fn pinned(label: &str, file: &Path, value: Option<String>) -> String {
    value.unwrap_or_else(|| {
        panic!(
            "pw-desktop: {} no longer names the {} version About shows; update build.rs when the file's shape changes",
            file.display(),
            label
        )
    })
}

fn main() {
    let icon = "../../assets/icons/planeweaver.ico";
    println!("cargo:rerun-if-changed={icon}");

    let root = root();
    let manifest_path = root.join("Cargo.toml");
    let lock_path = root.join("Cargo.lock");
    let ffmpeg_path = root.join("tools/dev/build-ffmpeg.sh");
    let cast_path = root.join("tools/planeweaver-cast/Cargo.toml");
    for path in [&manifest_path, &lock_path, &ffmpeg_path, &cast_path] {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let manifest = std::fs::read_to_string(&manifest_path).expect("the workspace manifest");
    let lock = std::fs::read_to_string(&lock_path).expect("the workspace lockfile");
    let ffmpeg = std::fs::read_to_string(&ffmpeg_path).expect("the FFmpeg build script");
    let cast = std::fs::read_to_string(&cast_path).expect("the cast workspace manifest");

    let core_rev = pinned(
        "core rev",
        &manifest_path,
        value_after(&manifest, "pw-core =", "rev = \"").map(str::to_string),
    );
    let gpui = pinned("gpui-pre", &lock_path, locked_version(&lock, "gpui-pre"));
    let gpui_kit = pinned("gpui-kit", &lock_path, locked_version(&lock, "gpui-kit"));
    let wgpu = pinned("wgpu", &lock_path, locked_version(&lock, "wgpu"));
    // The script's own shell variable, not a cargo key.
    let ffmpeg_version = pinned(
        "FFmpeg",
        &ffmpeg_path,
        ffmpeg.lines().find_map(|line| {
            line.strip_prefix("version=")
                .map(|value| value.trim().to_string())
        }),
    );
    let tvpipe = pinned(
        "tvpipe",
        &cast_path,
        value_after(&cast, "tvpipe =", "version = \"").map(str::to_string),
    )
    .trim_start_matches('=')
    .to_string();

    for (name, value) in [
        ("PLANEWEAVER_CORE_REV", core_rev),
        ("PLANEWEAVER_GPUI_VERSION", gpui),
        ("PLANEWEAVER_GPUI_KIT_VERSION", gpui_kit),
        ("PLANEWEAVER_WGPU_VERSION", wgpu),
        ("PLANEWEAVER_FFMPEG_VERSION", ffmpeg_version),
        ("PLANEWEAVER_TVPIPE_VERSION", tvpipe),
    ] {
        println!("cargo:rustc-env={name}={value}");
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon(icon)
            .set("ProductName", "Planeweaver")
            .set("FileDescription", "Planeweaver")
            .set("OriginalFilename", "planeweaver.exe")
            .set("LegalCopyright", "Apache-2.0")
            .compile()
            .expect("the Windows icon resource");
    }
}
