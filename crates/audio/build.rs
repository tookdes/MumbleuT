use std::os::unix::fs::symlink;
use std::path::Path;

fn main() {
    // Xenial ships SONAME files (libopus.so.0) without the -dev unversioned
    // libopus.so symlink. Recreate those names under OUT_DIR so `-lopus`
    // (which *does* propagate to dependents) can resolve.
    let out = std::env::var("OUT_DIR").unwrap();
    let libdir = Path::new("/usr/lib/arm-linux-gnueabihf");
    for (name, soname) in [
        ("libopus.so", "libopus.so.0"),
        ("libpulse-simple.so", "libpulse-simple.so.0"),
        ("libpulse.so", "libpulse.so.0"),
    ] {
        let dest = Path::new(&out).join(name);
        let _ = std::fs::remove_file(&dest);
        let src = libdir.join(soname);
        if src.exists() {
            let _ = symlink(&src, &dest);
        }
    }
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=dylib=opus");
    println!("cargo:rustc-link-lib=dylib=pulse-simple");
    println!("cargo:rustc-link-lib=dylib=pulse");
}
