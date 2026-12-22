use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=data/scopefield.gresource.xml");
    println!("cargo:rerun-if-changed=data/icons/io.github.michaelbrylevskii.Scopefield.png");

    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("scopefield.gresource");
    let status = Command::new("glib-compile-resources")
        .args(["--sourcedir=data", "--target"])
        .arg(output)
        .arg("data/scopefield.gresource.xml")
        .status()
        .expect("glib-compile-resources is required to build Scopefield");
    assert!(
        status.success(),
        "Could not compile Scopefield's icon resources"
    );
}
