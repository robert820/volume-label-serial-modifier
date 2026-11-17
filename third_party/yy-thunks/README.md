# YY-Thunks (third party, not stored in this repository)

- Project: YY-Thunks by Chuyu-Team, https://github.com/Chuyu-Team/YY-Thunks, MIT license (see `LICENSE`).
- Purpose: `YY_Thunks_for_Win7.obj` is linked into the executable (see `build.rs`) so that Windows 8+ APIs imported by
  the Rust standard library and Slint/winit are resolved at run time on Windows 7. Windows 8 and later use the real APIs.
- The object file is **not** committed. `scripts/fetch-yythunks.ps1` downloads the official release asset
  `YY-Thunks-Objs.zip` of the pinned tag, verifies its SHA-256 and extracts `objs/x86/YY_Thunks_for_Win7.obj`
  to `third_party/yy-thunks/x86/` (git-ignored).
- Pinned release: `v1.2.3`, zip SHA-256 `4dc68ec8784e0afed7284e4393aec672873608161c3a5ae52faf618875d95b81`.
- `build.rs` fails if the object is missing. Override with `YY_THUNKS_OBJ=<file>`; `VSN_ALLOW_NO_YYTHUNKS=1` builds a
  Windows 10+ only binary that must not be described as Windows 7 compatible.
- The x86 object extracted from `v1.2.3` has SHA-256 `cd78f1a74bda5672be59e0e4299f92decf64a19e85fd2ae3c7f5a63a04b050fb`.
