//! Compile le solveur C MINKNAP et configure ses dépendances de liaison.

fn main() {
    cc::Build::new()
        .file("vendor/minknap/minknap.c")
        .include("vendor/minknap")
        .compile("minknap");

    println!("cargo:rerun-if-changed=vendor/minknap/minknap.c");
    println!("cargo:rerun-if-changed=vendor/minknap/minknap.h");

    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("unix") {
        println!("cargo:rustc-link-lib=m");
    }
}
