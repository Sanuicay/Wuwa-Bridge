use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=SDL3_DIR");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    match target_os.as_str() {
        "linux" => link_sdl3_linux(),
        "windows" => link_sdl3_windows(),
        other => panic!("unsupported target OS: {other}"),
    }
}

fn link_sdl3_linux() {
    // SDL3 is linked only for device discovery (same library scrcpy itself uses).
    // Resolve it through pkg-config, which is set up by `nix develop` and the flake package.
    let out = std::process::Command::new("pkg-config")
        .args(["--libs", "sdl3"])
        .output();

    let out = match out {
        Ok(out) if out.status.success() => out,
        Ok(out) => {
            panic!(
                "pkg-config failed for sdl3: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        Err(err) => panic!("could not run pkg-config (use `nix develop`): {err}"),
    };

    for token in String::from_utf8_lossy(&out.stdout).split_whitespace() {
        if let Some(dir) = token.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={dir}");
        } else if let Some(lib) = token.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}

fn link_sdl3_windows() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dir = std::env::var_os("SDL3_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest_dir.join("vendor").join("SDL3"));

    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH")
        .unwrap_or_default()
        .as_str()
    {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => panic!("unsupported Windows target architecture for SDL3: {other}"),
    };

    let lib_dir = dir.join("lib").join(arch);
    let lib_path = lib_dir.join("SDL3.lib");
    if !lib_path.is_file() {
        panic!(
            "SDL3 not found at {}; run scripts/fetch-sdl3.ps1 or set SDL3_DIR",
            dir.display()
        );
    }

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=dylib=SDL3");

    let dll_src = lib_dir.join("SDL3.dll");
    if dll_src.is_file() {
        if let Ok(out_dir) = std::env::var("OUT_DIR") {
            let out_path = Path::new(&out_dir);
            // Walk up to the `build` directory so this works under both legacy
            // (`target/<profile>/build/<pkg>-<hash>/out`) and newer Cargo layouts
            // (`target/<profile>/build/<pkg>/<hash>/out`).
            if let Some(profile_dir) = out_path
                .ancestors()
                .find(|p| p.file_name().and_then(|n| n.to_str()) == Some("build"))
                .and_then(|p| p.parent())
            {
                std::fs::copy(&dll_src, profile_dir.join("SDL3.dll"))
                    .expect("failed to copy SDL3.dll to target profile directory");
                let deps_dir = profile_dir.join("deps");
                if deps_dir.is_dir() {
                    let _ = std::fs::copy(&dll_src, deps_dir.join("SDL3.dll"));
                }
            }
        }
    }
}
