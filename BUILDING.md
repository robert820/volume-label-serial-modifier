# Building

Requirements: Windows, MSVC build tools, Rust stable with the `i686-pc-windows-msvc` target
(`rustup target add i686-pc-windows-msvc`), PowerShell, and network access to crates.io and GitHub.

```
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-yythunks.ps1   # once: pinned, SHA-256 verified
cargo test --locked --target i686-pc-windows-msvc
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-release.ps1    # release EXE -> dist\
cargo build --release --features mock-backend                                    # UI test build: fake drives, no disk access
```

- Output: `dist\volume_label_serial_modifier_x86.exe` and `dist\BUILD-INFO.txt` (x86 / i686 only; one 32-bit exe runs on
  32- and 64-bit Windows). The script clears `dist\` first.
- YY-Thunks: `build.rs` links `third_party/yy-thunks/x86/YY_Thunks_for_Win7.obj`, downloaded by
  `scripts/fetch-yythunks.ps1` from the official release `v1.2.3` (see `third_party/yy-thunks/README.md`). Override with
  `YY_THUNKS_OBJ=<file>`; `VSN_ALLOW_NO_YYTHUNKS=1` builds a Windows 10+ only binary.
- Dependencies are pinned by `Cargo.lock`. Two crates are used from local patched copies in `vendor/`
  (`vendor/PATCHES.md` documents upstream versions and changes).
- Slint 1.18.1 is used under its **GPL-3.0** option; this project is GPL-3.0-only. No font files are bundled.
- CI (`.github/workflows/ci.yml`) runs the same steps on `windows-latest` and checks the EXE version metadata.
