fn main() {
    println!("cargo:rerun-if-env-changed=DEP_OPUS_LIB");
    if let Ok(opus_lib) = std::env::var("DEP_OPUS_LIB") {
        // Ensure MSVC links `opus.lib` directly on binary/test targets even when `opus-static-sys`
        // builds with `CMAKE_INTERPROCEDURAL_OPTIMIZATION=TRUE` (`/GL` objects inside `.rlib`).
        if opus_lib.contains(' ') && !(opus_lib.starts_with('"') && opus_lib.ends_with('"')) {
            println!("cargo:rustc-link-arg=\"{opus_lib}\"");
        } else {
            println!("cargo:rustc-link-arg={opus_lib}");
        }
    }
}
