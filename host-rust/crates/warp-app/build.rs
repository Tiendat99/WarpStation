use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../warp-xinput-shim/src");
    println!("cargo:rerun-if-changed=../warp-xinput-shim/Cargo.toml");
    println!("cargo:rerun-if-changed=../warp-xinput-shim/build.rs");
    println!("cargo:rerun-if-changed=../warp-xinput-shim/xinput.def");
    println!("cargo:rerun-if-env-changed=WARP_SKIP_SHIM_BUILD");
    println!("cargo:rerun-if-env-changed=DEP_OPUS_LIB");
    println!("cargo:rerun-if-changed=../../../assets/icons/warpstation.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let ico_path = Path::new("../../../assets/icons/warpstation.ico");
        if ico_path.is_file() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon(ico_path.to_str().expect("utf8 ico path"));
            res.set("ProductName", "WarpStation");
            res.set(
                "FileDescription",
                "WarpStation Portable Game Streaming Host",
            );
            res.compile()
                .expect("embed warpstation.ico Windows resource");
        }
    }

    if let Ok(opus_lib) = env::var("DEP_OPUS_LIB") {
        if opus_lib.contains(' ') {
            println!("cargo:rustc-link-arg=\"{opus_lib}\"");
        } else {
            println!("cargo:rustc-link-arg={opus_lib}");
        }
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("host-rust workspace root");
    let workspace_manifest = workspace_root.join("Cargo.toml");
    let shim_target_dir = out_dir.join("shim-target");
    let base_target_dir = env::var_os("CARGO_TARGET_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root.join("target"));

    let x64_dest = out_dir.join("warp_xinput_shim_x64.dll");
    let x86_dest = out_dir.join("warp_xinput_shim_x86.dll");

    if env::var("WARP_SKIP_SHIM_BUILD").as_deref() == Ok("1") {
        copy_or_placeholder(
            &base_target_dir.join("x86_64-pc-windows-msvc/release/warp_xinput_shim.dll"),
            &x64_dest,
        );
        copy_or_placeholder(
            &base_target_dir.join("i686-pc-windows-msvc/release/warp_xinput_shim.dll"),
            &x86_dest,
        );
        return;
    }

    build_or_reuse_shim(
        &workspace_manifest,
        &shim_target_dir,
        &base_target_dir,
        "x86_64-pc-windows-msvc",
        &x64_dest,
        true,
    );
    build_or_reuse_shim(
        &workspace_manifest,
        &shim_target_dir,
        &base_target_dir,
        "i686-pc-windows-msvc",
        &x86_dest,
        false,
    );
}

fn build_or_reuse_shim(
    workspace_manifest: &Path,
    shim_target_dir: &Path,
    base_target_dir: &Path,
    triple: &str,
    dest: &Path,
    required: bool,
) {
    let prebuilt = base_target_dir
        .join(triple)
        .join("release")
        .join("warp_xinput_shim.dll");
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());

    let status = Command::new(cargo)
        .args(["build", "--manifest-path"])
        .arg(workspace_manifest)
        .args([
            "-p",
            "warp-xinput-shim",
            "--release",
            "--target",
            triple,
            "--target-dir",
        ])
        .arg(shim_target_dir)
        // Clear host target override vars so cross-arch x86/x64 shim compiles cleanly.
        .env_remove("CARGO_BUILD_TARGET")
        .status();

    let built = shim_target_dir
        .join(triple)
        .join("release")
        .join("warp_xinput_shim.dll");

    match status {
        Ok(st) if st.success() && built.is_file() => {
            std::fs::copy(&built, dest).expect("copy built warp_xinput_shim.dll to OUT_DIR");
        }
        _ if prebuilt.is_file() => {
            println!(
                "cargo:warning=Using prebuilt {triple} shim from {}",
                prebuilt.display()
            );
            std::fs::copy(&prebuilt, dest).expect("copy prebuilt warp_xinput_shim.dll");
        }
        Ok(st) => {
            if required {
                panic!("Failed to build warp-xinput-shim for {triple} (status {st})");
            }
            println!(
                "cargo:warning=Optional {triple} shim target missing ({st}); run `rustup target add {triple}` for 32-bit game shim support"
            );
            std::fs::write(dest, []).expect("write empty x86 shim placeholder");
        }
        Err(err) => {
            if required {
                panic!("Failed to invoke cargo for {triple}: {err}");
            }
            println!("cargo:warning=Skipping optional {triple} shim build: {err}");
            std::fs::write(dest, []).expect("write empty x86 shim placeholder");
        }
    }
}

fn copy_or_placeholder(src: &Path, dest: &Path) {
    if src.is_file() {
        std::fs::copy(src, dest).expect("copy prebuilt shim");
    } else {
        std::fs::write(dest, []).expect("write empty shim placeholder");
    }
}
