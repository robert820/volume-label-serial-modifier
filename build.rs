use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=ui/main.slint");
    slint_build::compile("ui/main.slint").expect("compile Slint UI");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        let (subsystem, obj_arch, obj_name) = match arch.as_str() {
            "x86" => ("6.01", "x86", "YY_Thunks_for_Win7.obj"),
            "x86_64" => ("6.01", "x64", "YY_Thunks_for_Win7.obj"),
            _ => panic!("unsupported Windows architecture: {arch}"),
        };
        println!("cargo:rustc-link-arg-bin=volume_label_serial_modifier=/SUBSYSTEM:WINDOWS,{subsystem}");
        // Manifest = asInvoker so the CLI (--help / --list / --verify-backup) never needs UAC; the GUI asks for
        // elevation itself at start-up (see relaunch_elevated in main.rs). The mock-backend test build
        // has no embedded manifest.
        if env::var_os("CARGO_FEATURE_MOCK_BACKEND").is_none() {
            let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir")).join("app.manifest");
            println!("cargo:rustc-link-arg-bin=volume_label_serial_modifier=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg-bin=volume_label_serial_modifier=/MANIFESTINPUT:{}", manifest.display());
            println!("cargo:rustc-link-arg-bin=volume_label_serial_modifier=/MANIFESTUAC:NO");
            println!("cargo:rerun-if-changed=app.manifest");
        }
        // Application icon (file icon in Explorer / taskbar fallback) and version info; the manifest above stays linker-embedded.
        println!("cargo:rerun-if-changed=ui/assets/app-icon/app.ico");
        let mut res = winres::WindowsResource::new();
        res.set_icon("ui/assets/app-icon/app.ico");
        let version = env::var("CARGO_PKG_VERSION").expect("package version");
        res.set("FileDescription", "Volume Label & Serial Modifier");
        res.set("ProductName", "Volume Label & Serial Modifier");
        res.set("ProductVersion", &version);
        res.set("FileVersion", &version);
        res.set("InternalName", "volume_label_serial_modifier");
        res.set("OriginalFilename", "volume_label_serial_modifier.exe");
        res.set("CompanyName", "DEI Tech (DEI 3C)");
        res.set("LegalCopyright", "Copyright (c) 2026 DEI Tech (DEI 3C). Licensed under GPL-3.0-only.");
        res.compile().expect("embed application icon");
        let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
        let shared_obj = manifest_dir
            .join("third_party/yy-thunks")
            .join(obj_arch)
            .join(obj_name);
        let obj = env::var_os("YY_THUNKS_OBJ")
            .map(PathBuf::from)
            .unwrap_or(shared_obj);
        println!("cargo:rerun-if-env-changed=YY_THUNKS_OBJ");
        println!("cargo:rerun-if-env-changed=VSN_ALLOW_NO_YYTHUNKS");
        if obj.is_file() {
            println!(
                "cargo:rustc-link-arg-bin=volume_label_serial_modifier={}",
                obj.display()
            );
            println!("cargo:rerun-if-changed={}", obj.display());
        } else if env::var("VSN_ALLOW_NO_YYTHUNKS").as_deref() == Ok("1") {
            // Explicit opt-out only: such a binary must NOT be described as Windows 7 compatible.
            println!(
                "cargo:warning=YY-Thunks object not found ({}); building WITHOUT it - the result targets Windows 10+ only",
                obj.display()
            );
        } else {
            panic!(
                "YY-Thunks object not found: {}\nSet YY_THUNKS_OBJ to the matching YY_Thunks_for_Win7.obj, or set VSN_ALLOW_NO_YYTHUNKS=1 to build a Windows 10+ only binary.",
                obj.display()
            );
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
