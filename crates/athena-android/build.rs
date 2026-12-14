fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // NDK r27 defaults to 4 KiB. Only the final Android shared library needs these linker flags.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo::rustc-link-arg-cdylib=-Wl,-z,max-page-size=16384");
        println!("cargo::rustc-link-arg-cdylib=-Wl,-z,common-page-size=16384");
    }
}
