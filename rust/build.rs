// Puts the icon and manifest into Notch.exe with the resource compiler that comes with MinGW.
use std::{env, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=notch.rc");
    println!("cargo:rerun-if-changed=notch.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("notch-res.o");
    let ok = Command::new("windres").args(["notch.rc", "-O", "coff", "-o"]).arg(&out).status().map(|s| s.success());
    assert!(matches!(ok, Ok(true)), "windres (part of MinGW) is needed to build Notch");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
