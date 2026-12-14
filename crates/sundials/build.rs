//! Build only the serial, dense KINSOL dependency set.
fn main() {
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=config");
    println!("cargo:rerun-if-changed=sources.txt");
    println!("cargo:rerun-if-changed=src/bridge.c");
    let mut build = cc::Build::new();
    build
        .std("c11")
        .include("config")
        .include("vendor/include")
        .include("vendor/src/sundials");
    for path in include_str!("sources.txt").lines() {
        build.file(format!("vendor/src/{path}"));
    }
    build
        .file("src/bridge.c")
        .warnings(false)
        .compile("sde_kinsol");
}
