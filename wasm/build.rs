// SPDX-License-Identifier: MPL-2.0
// Compiles HEXENKESSEL's C++17 DSP sources (../dsp/*.cpp) to a static archive for wasm32-unknown-unknown.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_llvm_ar() -> PathBuf {
    if let Ok(ar) = env::var("LLVM_AR") {
        return PathBuf::from(ar);
    }
    if let Ok(output) = Command::new("rustc").args(["--print", "sysroot"]).output() {
        let sysroot = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let host = env::var("HOST").unwrap_or_else(|_| "aarch64-apple-darwin".to_string());
        let candidate = Path::new(&sysroot)
            .join("lib")
            .join("rustlib")
            .join(&host)
            .join("bin")
            .join("llvm-ar");
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from("llvm-ar")
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let dsp_dir = manifest_dir.join("..").join("dsp");
    let sysinc_dir = manifest_dir.join("sysinc");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target = env::var("TARGET").unwrap();

    let cpp_sources = [
        "Cymbals.cpp",
        "Engine.cpp",
        "Fx.cpp",
        "Kits.cpp",
        "Params.cpp",
        "Presets.cpp",
        "Voices.cpp",
    ];
    for f in &cpp_sources {
        println!("cargo:rerun-if-changed={}", dsp_dir.join(f).display());
    }
    for h in [
        "Cymbals.h",
        "Dsp.h",
        "Engine.h",
        "Fx.h",
        "Kits.h",
        "Params.h",
        "Pattern.h",
        "Presets.h",
        "Voices.h",
    ] {
        println!("cargo:rerun-if-changed={}", dsp_dir.join(h).display());
    }
    println!(
        "cargo:rerun-if-changed={}",
        manifest_dir.join("hexenkessel_bridge.cpp").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        manifest_dir.join("wasm_libc.c").display()
    );
    println!("cargo:rerun-if-changed={}", sysinc_dir.display());

    let cc = env::var("HEXENKESSEL_CC").unwrap_or_else(|_| "clang".to_string());
    let cxx = env::var("HEXENKESSEL_CXX").unwrap_or_else(|_| "clang++".to_string());
    let is_wasm = target.starts_with("wasm32");

    let mut objs = Vec::new();

    // Compile all C++17 DSP files + bridge.
    let mut all_cpp: Vec<(String, PathBuf)> = cpp_sources
        .iter()
        .map(|s| (s.to_string(), dsp_dir.join(s)))
        .collect();
    all_cpp.push((
        "hexenkessel_bridge.cpp".to_string(),
        manifest_dir.join("hexenkessel_bridge.cpp"),
    ));

    for (name, src_path) in &all_cpp {
        let obj_path = out_dir.join(name.replace(".cpp", ".o"));
        let mut cmd = Command::new(&cxx);
        if is_wasm {
            cmd.args([
                "--target=wasm32",
                "-std=c++17",
                "-O3",
                "-ffreestanding",
                "-fno-builtin",
                "-fno-exceptions",
                "-fno-rtti",
                "-fno-threadsafe-statics",
                "-nostdinc",
                "-nostdinc++",
                "-DNDEBUG",
                "-I",
                sysinc_dir.to_str().unwrap(),
                "-I",
                dsp_dir.to_str().unwrap(),
                "-c",
                src_path.to_str().unwrap(),
                "-o",
                obj_path.to_str().unwrap(),
            ]);
        } else {
            cmd.args([
                "-std=c++17",
                "-O3",
                "-fno-exceptions",
                "-fno-rtti",
                "-DNDEBUG",
                "-I",
                dsp_dir.to_str().unwrap(),
                "-c",
                src_path.to_str().unwrap(),
                "-o",
                obj_path.to_str().unwrap(),
            ]);
        }
        let status = cmd.status().expect("failed to invoke C++ compiler");
        assert!(status.success(), "C++ compilation failed for {}", name);
        objs.push(obj_path);
    }

    // Compile minimal freestanding C helpers for wasm32.
    if is_wasm {
        let obj_path = out_dir.join("wasm_libc.o");
        let status = Command::new(&cc)
            .args([
                "--target=wasm32",
                "-O3",
                "-ffreestanding",
                "-fno-builtin",
                "-nostdinc",
                "-DNDEBUG",
                "-I",
                sysinc_dir.to_str().unwrap(),
                "-c",
                manifest_dir.join("wasm_libc.c").to_str().unwrap(),
                "-o",
                obj_path.to_str().unwrap(),
            ])
            .status()
            .expect("failed to invoke C compiler");
        assert!(status.success(), "C compilation failed for wasm_libc.c");
        objs.push(obj_path);
    }

    let lib_path = out_dir.join("libhexenkessel_dsp.a");
    let _ = std::fs::remove_file(&lib_path);
    let ar = if is_wasm {
        find_llvm_ar()
    } else {
        PathBuf::from("ar")
    };
    let mut ar_cmd = Command::new(&ar);
    ar_cmd.arg("crs").arg(&lib_path);
    for obj in &objs {
        ar_cmd.arg(obj);
    }
    let status = ar_cmd.status().expect("failed to invoke archiver");
    assert!(status.success(), "archiving libhexenkessel_dsp.a failed");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=hexenkessel_dsp");
}
