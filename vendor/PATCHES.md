# Local patches to upstream crates

Both crates are used through `[patch.crates-io]` in `Cargo.toml`. All other dependencies come unmodified from crates.io
(`Cargo.lock` pins them). Upstream copyright and license files are kept unchanged in each directory.

## vendor/i-slint-backend-winit (upstream: Slint 1.18.1, GPL-3.0-only option, https://github.com/slint-ui/slint)

1. `renderer/sw.rs` - on Windows always present the whole frame (`present()`) instead of only the damaged rectangle.
   Why: softbuffer's Win32 backend keeps a DIB section that always holds the complete frame, but `present_with_damage`
   only blits the dirty rectangle and then validates the whole window. Without DWM (WinPE, Windows 7 Basic/Classic)
   the screen does not retain the window's pixels, so after minimise/restore or being covered, areas outside the
   dirty rectangle stay blank.
2. `winitwindowadapter.rs`, `set_visibility()` - call `self.request_redraw()` right after the whole-window
   `mark_dirty_region(...)` that follows `set_visible(true)`.
   Why: Slint 1.18.1 pre-renders the first frame before the window is mapped and Windows discards it. The code only
   marks the window dirty, which does not schedule a frame, so no frame is produced until something else (for example
   a resize) requests one. Observed on Windows 10 under VMware at 250 % scaling: blank client area until a resize.

## vendor/windows-core (upstream: crates.io `windows-core` 0.62.2, MIT OR Apache-2.0, https://github.com/microsoft/windows-rs)

Change: in `src/imp/bindings.rs` (`CoTaskMemAlloc`, `CoTaskMemFree`) and `src/imp/marshaler.rs`
(`CoCreateFreeThreadedMarshaler`) the DLL name is `ole32.dll` instead of `combase.dll`.

Why: the executable otherwise has an import-table entry for `combase.dll`, which does not exist on Windows 7, so the
loader refused to start it. All three functions are exported by `ole32.dll` on Windows 7 and by forwarders on
Windows 8+. `CoIncrementMTAUsage` (Windows 8+ only) is unchanged; it is not referenced by the linked code.
Re-check with `dumpbin /dependents` after updating `fontique` / `windows`.

## Related (not a vendor change)

Windows 7 has no `IDWriteFactory2::GetSystemFontFallback`, so fontique gives no CJK fallback and Chinese text would
render blank. `src/main.rs` `win7_ui_font()` sets `AppWindow.ui-font` only when `RtlGetVersion` reports NT < 6.2.
No font files are bundled; the system fonts are used.
