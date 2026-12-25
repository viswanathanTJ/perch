use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=data");
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let status = Command::new("glib-compile-resources")
        .args([
            "--sourcedir=data",
            &format!("--target={out}/perch.gresource"),
            "data/perch.gresource.xml",
        ])
        .status()
        .expect("glib-compile-resources comes with the GLib development package");
    assert!(status.success(), "glib-compile-resources failed");
}
