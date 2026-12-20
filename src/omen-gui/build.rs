use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs/heads/main");

    let full_sha = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let short_sha = if full_sha != "unknown" && full_sha.len() >= 7 {
        full_sha[..7].to_string()
    } else {
        "unknown".to_string()
    };

    println!("cargo:rustc-env=OMEN_GIT_SHA={}", full_sha);
    println!("cargo:rustc-env=OMEN_GIT_SHORT_SHA={}", short_sha);

    compile_icons_gresource();
}

fn compile_icons_gresource() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let icons_dir = assets_dir.join("icons");
    let xml_path = assets_dir.join("icons.gresource.xml");
    let out_file = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("omen-icons.gresource");

    println!("cargo:rerun-if-changed={}", xml_path.display());
    println!(
        "cargo:rerun-if-changed={}",
        icons_dir.join("128x128/apps/omenspace.png").display()
    );
    if let Ok(entries) = std::fs::read_dir(icons_dir.join("scalable/actions")) {
        for entry in entries.flatten() {
            println!("cargo:rerun-if-changed={}", entry.path().display());
        }
    }

    let status = Command::new("glib-compile-resources")
        .arg(format!("--sourcedir={}", icons_dir.display()))
        .arg(format!("--target={}", out_file.display()))
        .arg(&xml_path)
        .status()
        .expect("Failed to run glib-compile-resources (install glib2/libglib2.0-dev-bin)");
    assert!(
        status.success(),
        "glib-compile-resources failed with status {status}"
    );
}
