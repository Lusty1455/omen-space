use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("../omen-gui/assets");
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
