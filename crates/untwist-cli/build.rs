fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=UNTWIST_PORTABLE_GLIBC");
    let target = std::env::var("TARGET").unwrap_or_default();
    let profile = std::env::var("PROFILE").unwrap_or_default();
    let portable = std::env::var_os("UNTWIST_PORTABLE_GLIBC").is_some();
    if target == "x86_64-unknown-linux-gnu" && profile == "release" && !portable {
        println!("cargo:rustc-link-arg=-Wl,-z,pack-relative-relocs");
    }
}
