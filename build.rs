//! Embed the app icon and version resource into the Windows executable.
//!
//! Works for native MSVC builds (rc.exe from the VS Build Tools — what CI
//! uses) and for Linux cross-checks (windres from mingw-w64, best effort).
//! When no resource compiler can be found (e.g. a bare
//! `cargo check --target x86_64-pc-windows-msvc` on a Linux dev box) it
//! prints a warning and skips, so plain type-checking still works.

use std::path::Path;
use std::process::{Command, Stdio};

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let icon = Path::new("assets/pound.ico");

    if target_os == "windows" && icon.exists() {
        if cfg!(windows) {
            compile(None);
        } else if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            match find_windres() {
                Some(windres) => compile(Some(windres)),
                None => skip_resources("no windres found (install mingw-w64)"),
            }
        } else if has_msvc_rc() {
            compile(None);
        } else {
            skip_resources("no llvm-rc found on this host (install LLVM or set RC_PATH)");
        }
    }

    println!("cargo:rerun-if-changed=assets/pound.ico");
    println!("cargo:rerun-if-changed=build.rs");
}

fn compile(windres: Option<String>) {
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/pound.ico");
    resource.set("FileDescription", "Pound — markdown reader");
    resource.set("LegalCopyright", "MIT License");
    if let Some(windres) = windres {
        resource.set_windres_path(&windres);
    }
    resource
        .compile()
        .expect("failed to compile Windows resources (is rc.exe / windres installed?)");
}

/// A bare `cargo check --target x86_64-pc-windows-msvc` on a non-Windows
/// host has no resource compiler; type-checking must still work (the icon
/// is only needed for real builds).
fn skip_resources(reason: &str) {
    println!(
        "cargo:warning={reason} - building without the embedded icon \
         (fine for cargo check; real releases run on Windows with rc.exe)"
    );
}

/// Can winresource's MSVC path find a resource compiler on this host? It
/// honours RC_PATH and otherwise looks for llvm-rc on Unix; probing by
/// spawn (not exit status) separates "missing" from "installed".
fn has_msvc_rc() -> bool {
    if std::env::var_os("RC_PATH").is_some_and(|path| !path.is_empty()) {
        return true;
    }
    Command::new("llvm-rc")
        .arg("/?")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// Locate a usable windres for cross-builds: $WINDRES, then the mingw-w64
/// target-prefixed name, then a generic `windres`.
fn find_windres() -> Option<String> {
    if let Ok(path) = std::env::var("WINDRES") {
        return Some(path);
    }
    for tool in ["x86_64-w64-mingw32-windres", "windres"] {
        let runnable = Command::new(tool)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if runnable {
            return Some(tool.to_owned());
        }
    }
    None
}
