#![cfg_attr(windows, windows_subsystem = "windows")]

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use volume_label_serial_modifier::cli;
use volume_label_serial_modifier::core::backup::{
    self, Backup, Eligibility, Found, LoadError, RestoreError, RestoreOutcome,
};
use volume_label_serial_modifier::core::sector::FsType;
use volume_label_serial_modifier::core::serial::{self, Radix, SerialParseError};
use volume_label_serial_modifier::core::vsn::{self, DriveInfo, SerialReport, VsnError};
use volume_label_serial_modifier::i18n::{self, t, Lang, Msg, StatusKind};
use volume_label_serial_modifier::update::{self, Outcome, Prefs, UpdateError};
slint::include_modules!();

// ---------------------------------------------------------------- platform glue
/// Backup creation time shown in the local time zone (the UTC text stays in the details). Falls back to UTC.
#[cfg(windows)]
fn local_time_string(unix: u64) -> String {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct SystemTime {
        year: u16,
        month: u16,
        dow: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    #[repr(C)]
    struct FileTime {
        lo: u32,
        hi: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn FileTimeToSystemTime(ft: *const FileTime, st: *mut SystemTime) -> i32;
        fn SystemTimeToTzSpecificLocalTime(tz: *const core::ffi::c_void, utc: *const SystemTime, local: *mut SystemTime) -> i32;
    }
    let ticks = (unix + 11_644_473_600).saturating_mul(10_000_000);
    let ft = FileTime { lo: ticks as u32, hi: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SystemTime::default(), SystemTime::default());
    // SAFETY: plain value structs passed by pointer to documented kernel32 calls.
    let ok = unsafe { FileTimeToSystemTime(&ft, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0 };
    if !ok {
        return backup::format_utc(unix);
    }
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", local.year, local.month, local.day, local.hour, local.minute, local.second)
}
#[cfg(not(windows))]
fn local_time_string(unix: u64) -> String {
    backup::format_utc(unix)
}

mod platform {
    use super::*;
    #[cfg(all(windows, not(feature = "mock-backend")))]
    pub fn list_drives() -> Result<Vec<DriveInfo>, String> {
        volume_label_serial_modifier::core::volume::list_drives().map_err(|e| e.to_string())
    }
    #[cfg(all(windows, not(feature = "mock-backend")))]
    pub fn set_label(letter: char, label: &str) -> Result<(), String> {
        volume_label_serial_modifier::core::volume::set_label(letter, label).map_err(|e| e.to_string())
    }
    #[cfg(all(windows, not(feature = "mock-backend")))]
    pub fn set_serial(letter: char, serial: u32) -> Result<SerialReport, VsnError> {
        // Explicit gate, independent of what the OS happens to allow for this volume's device ACL:
        // no raw-sector write is even attempted without an elevated token.
        if !is_elevated() {
            return Err(VsnError::NeedAdmin);
        }
        volume_label_serial_modifier::core::volume::set_serial(letter, serial)
    }
    #[cfg(all(windows, not(feature = "mock-backend")))]
    pub fn volume_id(letter: char) -> Option<String> {
        volume_label_serial_modifier::core::volume::volume_id_of(letter)
    }
    #[cfg(all(windows, not(feature = "mock-backend")))]
    pub fn restore_backup(letter: char, b: &Backup) -> Result<RestoreOutcome, RestoreError> {
        if !is_elevated() {
            return Err(RestoreError::Vsn(VsnError::NeedAdmin));
        }
        volume_label_serial_modifier::core::volume::restore_backup(letter, b)
    }
    #[cfg(not(feature = "mock-backend"))]
    pub fn backup_dir() -> Option<std::path::PathBuf> {
        backup::default_dir()
    }
    #[cfg(windows)]
    pub fn pick_backup_file(lang: Lang) -> Option<String> {
        volume_label_serial_modifier::core::picker::pick_backup_file(
            &t(
                lang,
                "選擇 VSNBAK2 備份檔",
                "选择 VSNBAK2 备份文件",
                "Choose a VSNBAK2 backup",
            ),
            &t(
                lang,
                "VSNBAK2 備份 (*.vsnbak)",
                "VSNBAK2 备份 (*.vsnbak)",
                "VSNBAK2 backup (*.vsnbak)",
            ),
        )
    }
    #[cfg(not(windows))]
    pub fn pick_backup_file(_: Lang) -> Option<String> {
        None
    }
    #[cfg(all(windows, not(feature = "mock-backend")))]
    pub fn is_elevated() -> bool {
        #[link(name = "shell32")]
        extern "system" {
            fn IsUserAnAdmin() -> i32;
        }
        unsafe { IsUserAnAdmin() != 0 }
    }
    #[cfg(all(not(windows), not(feature = "mock-backend")))]
    pub fn list_drives() -> Result<Vec<DriveInfo>, String> {
        Err("Windows only".into())
    }
    #[cfg(all(not(windows), not(feature = "mock-backend")))]
    pub fn set_label(_: char, _: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    #[cfg(all(not(windows), not(feature = "mock-backend")))]
    pub fn set_serial(_: char, _: u32) -> Result<SerialReport, VsnError> {
        Err(VsnError::NeedAdmin)
    }
    #[cfg(all(not(windows), not(feature = "mock-backend")))]
    pub fn volume_id(_: char) -> Option<String> {
        None
    }
    #[cfg(all(not(windows), not(feature = "mock-backend")))]
    pub fn restore_backup(_: char, _: &Backup) -> Result<RestoreOutcome, RestoreError> {
        Err(RestoreError::Vsn(VsnError::NeedAdmin))
    }
    #[cfg(all(not(windows), not(feature = "mock-backend")))]
    pub fn is_elevated() -> bool {
        false
    }

    /// Test-only backend (cargo feature `mock-backend`): fake drives, fake results, never touches a disk.
    #[cfg(feature = "mock-backend")]
    mod mock {
        use super::*;
        use std::sync::{Mutex, OnceLock};
        use volume_label_serial_modifier::core::vsn::{Edit, Plan, ProtectReason, RollbackState};
        fn mock_id(letter: char) -> String {
            format!("\\\\?\\Volume{{MOCK-{letter}}}\\")
        }
        fn now() -> u64 {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        }
        /// Writes a genuine VSNBAK2 file (one synthetic sector) so the verify/restore UI can be exercised.
        fn write_mock_backup(letter: char, fs: FsType, old: u32, new: u32) -> std::path::PathBuf {
            let mut original = vec![0u8; 512];
            original[0x48..0x4C].copy_from_slice(&old.to_le_bytes());
            let mut modified = original.clone();
            modified[0x48..0x4C].copy_from_slice(&new.to_le_bytes());
            let plan = Plan {
                fs,
                old_serial: old,
                new_serial: new,
                bytes_per_sector: 512,
                device_sector: 512,
                total_sectors: 2000,
                volume_len: 512 * 4000,
                edits: vec![Edit {
                    offset: 0,
                    original,
                    modified,
                }],
                backup_included: true,
            };
            let path = backup_dir().unwrap().join(format!(
                "vsnbak_mock_{letter}_{old:08X}-to-{new:08X}.vsnbak"
            ));
            let _ = std::fs::write(&path, backup::encode(&plan, &mock_id(letter), now()));
            path
        }
        pub fn backup_dir() -> Option<std::path::PathBuf> {
            let d = std::env::temp_dir().join("vsn_mock_backups");
            let _ = std::fs::create_dir_all(&d);
            Some(d)
        }
        /// Test scene (`VSN_MOCK_BACKUPS=1`): several valid backups of M:, one of N:, one corrupt file.
        pub fn seed_backups() {
            let d = backup_dir().unwrap();
            if let Ok(rd) = std::fs::read_dir(&d) {
                for e in rd.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let base: u64 = 1_795_046_400; // 2026-11-19 00:00:00 UTC
            let mk = |name: &str, letter: char, old: u32, new: u32, t: u64| {
                let mut original = vec![0u8; 512];
                original[0x48..0x4C].copy_from_slice(&old.to_le_bytes());
                let mut modified = original.clone();
                modified[0x48..0x4C].copy_from_slice(&new.to_le_bytes());
                let plan = Plan { fs: FsType::Ntfs, old_serial: old, new_serial: new, bytes_per_sector: 512, device_sector: 512, total_sectors: 2000, volume_len: 512 * 4000, edits: vec![Edit { offset: 0, original, modified }], backup_included: true };
                let _ = std::fs::write(d.join(name), backup::encode(&plan, &mock_id(letter), t));
            };
            mk("a_ready.vsnbak", 'M', 0x0A0B_0C0D, 0x1234_ABCD, base + 10 * 3600);
            mk("b_original.vsnbak", 'M', 0x1234_ABCD, 0x7777_EEEE, base + 2 * 3600);
            mk("c_stale.vsnbak", 'M', 0x1111_AAAA, 0x0A0B_0C0D, base - 86_400);
            if std::env::var("VSN_MOCK_BACKUPS").map_or(false, |v| v == "2") {
                // six backups of M: in total (3 above + these 3): two more restorable ones and one more stale one
                mk("f_ready2.vsnbak", 'M', 0x2000_0002, 0x1234_ABCD, base + 11 * 3600);
                mk("g_stale2.vsnbak", 'M', 0x3000_0003, 0x4000_0004, base - 2 * 86_400);
                mk("h_ready3.vsnbak", 'M', 0x5000_0005, 0x1234_ABCD, base + 12 * 3600);
            }
            mk("d_other_drive.vsnbak", 'N', 0x2222_BBBB, 0x3333_CCCC, base + 5 * 3600);
            let _ = std::fs::write(d.join("e_corrupt.vsnbak"), b"VSNBAK2 truncated garbage");
            let mut original = vec![0u8; 512];
            original[0x48..0x4C].copy_from_slice(&0x0B0B_0B0Bu32.to_le_bytes());
            let mut modified = original.clone();
            modified[0x48..0x4C].copy_from_slice(&0x1234_ABCDu32.to_le_bytes());
            let plan = Plan { fs: FsType::Ntfs, old_serial: 0x0B0B_0B0B, new_serial: 0x1234_ABCD, bytes_per_sector: 512, device_sector: 512, total_sectors: 2000, volume_len: 512 * 4000, edits: vec![Edit { offset: 0, original, modified }], backup_included: true };
            let _ = std::fs::write(std::env::temp_dir().join("vsn_manual_moved.vsnbak"), backup::encode(&plan, &mock_id('M'), base + 20 * 3600));
        }
        pub fn volume_id(letter: char) -> Option<String> {
            Some(mock_id(letter))
        }
        pub fn restore_backup(letter: char, b: &Backup) -> Result<RestoreOutcome, RestoreError> {
            std::thread::sleep(std::time::Duration::from_millis(2000));
            if b.meta.volume_id != mock_id(letter) {
                return Err(RestoreError::WrongVolume("volume identity differs"));
            }
            let mut g = drives().lock().unwrap();
            let d = g
                .iter_mut()
                .find(|d| d.letter == letter)
                .ok_or(RestoreError::Vsn(VsnError::OpenFailed(2)))?;
            match letter {
                'O' => Err(RestoreError::Vsn(VsnError::VolumeInUse)),
                'N' => Err(RestoreError::Vsn(VsnError::VerifyFailed {
                    rollback: RollbackState::Restored,
                })),
                _ if d.serial == b.meta.new_serial => {
                    d.serial = b.meta.old_serial;
                    Ok(RestoreOutcome::Restored {
                        sectors: b.edits.len(),
                    })
                }
                _ if d.serial == b.meta.old_serial => Ok(RestoreOutcome::AlreadyOriginal),
                _ => Err(RestoreError::NotOurState),
            }
        }
        fn drives() -> &'static Mutex<Vec<DriveInfo>> {
            static D: OnceLock<Mutex<Vec<DriveInfo>>> = OnceLock::new();
            D.get_or_init(|| {
                let d = |l: char, fs: &str, label: &str, serial: u32, protected| DriveInfo {
                    letter: l,
                    filesystem: fs.into(),
                    label: label.into(),
                    serial,
                    protected,
                };
                Mutex::new(vec![
                    d('M', "NTFS", "MOCK-NTFS", 0x1234ABCD, None),
                    d('N', "exFAT", "MOCK-EXFAT", 0x0BADF00D, None),
                    d('O', "FAT32", "MOCK-INUSE", 0xCAFEBABE, None),
                    d('P', "NTFS", "MOCK-WRITEFAIL", 0x11112222, None),
                    d('Q', "NTFS", "MOCK-NOBACKUP", 0x33334444, None),
                    d('R', "ReFS", "MOCK-REFS", 0x55556666, None),
                    d(
                        'S',
                        "NTFS",
                        "MOCK-SYSTEM",
                        0x77778888,
                        Some(ProtectReason::SystemVolume),
                    ),
                ])
            })
        }
        pub fn list_drives() -> Result<Vec<DriveInfo>, String> {
            if std::env::var("VSN_MOCK_NODRIVES").map_or(false, |v| v == "1") {
                return Ok(Vec::new());
            }
            Ok(drives().lock().unwrap().clone())
        }
        pub fn set_label(letter: char, label: &str) -> Result<(), String> {
            let mut g = drives().lock().unwrap();
            let d = g
                .iter_mut()
                .find(|d| d.letter == letter)
                .ok_or("no such drive")?;
            if letter == 'O' {
                return Err("mock: access denied (5)".into());
            }
            d.label = label.to_owned();
            Ok(())
        }
        pub fn set_serial(letter: char, serial: u32) -> Result<SerialReport, VsnError> {
            std::thread::sleep(std::time::Duration::from_millis(2500));
            let mut g = drives().lock().unwrap();
            let d = g
                .iter_mut()
                .find(|d| d.letter == letter)
                .ok_or(VsnError::OpenFailed(2))?;
            match letter {
                'O' => Err(VsnError::VolumeInUse),
                'P' => Err(VsnError::WriteFailed { code: Some(1117), detail: "mock injected I/O error".into(), rollback: RollbackState::Restored }),
                'Q' => Err(VsnError::BackupUnavailable("NTFS backup boot sector is outside the filesystem and extended I/O could not be enabled")),
                _ => {
                    let old = d.serial;
                    d.serial = serial;
                    let fs = FsType::from_name(&d.filesystem).unwrap_or(FsType::Ntfs);
                    Ok(SerialReport { fs, old_serial: old, new_serial: serial, backup_boot_updated: true, backup_file: write_mock_backup(letter, fs, old, serial) })
                }
            }
        }
        pub fn is_elevated() -> bool {
            std::env::var("VSN_MOCK_ADMIN").map_or(true, |v| v != "0")
        }
    }
    #[cfg(feature = "mock-backend")]
    pub use mock::*;
}

/// Opens an https URL in the default browser. Anything else is ignored.
#[cfg(windows)]
fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut core::ffi::c_void;
    }
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (op, file) = (wide("open"), wide(url));
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        );
    }
}
#[cfg(not(windows))]
fn open_url(_url: &str) {}

/// Sizes the window to the work area of the current display (DPI aware, never covering the taskbar)
/// and centres it, the same approach reboot_master uses. Must run before the window is shown.
#[cfg(windows)]
fn fit_and_center(ui: &AppWindow) {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, pv: *mut c_void, ini: u32) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }
    unsafe {
        let mut work = Rect::default();
        if SystemParametersInfoW(0x0030, 0, &mut work as *mut Rect as *mut c_void, 0) == 0 {
            return;
        }
        let (work_w, work_h) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
        if work_w < 400.0 || work_h < 300.0 {
            return; // display is mid-switch or reports nonsense: keep Slint's default placement
        }
        // Resolve DPI-aware APIs at run time so Windows 7 still loads the exe.
        let user32: Vec<u16> = "user32.dll ".encode_utf16().collect();
        let module = GetModuleHandleW(user32.as_ptr());
        let mut dpi = 96.0f32;
        let metric = |index: i32, dpi_now: f32| -> i32 {
            if !module.is_null() {
                let p = GetProcAddress(module, b"GetSystemMetricsForDpi ".as_ptr());
                if !p.is_null() {
                    let f: extern "system" fn(i32, u32) -> i32 = std::mem::transmute(p);
                    return f(index, dpi_now as u32);
                }
            }
            GetSystemMetrics(index)
        };
        if !module.is_null() {
            let p = GetProcAddress(module, b"GetDpiForSystem ".as_ptr());
            if !p.is_null() {
                let f: extern "system" fn() -> u32 = std::mem::transmute(p);
                let v = f();
                if v > 0 {
                    dpi = v as f32;
                }
            }
        }
        let scale = (dpi / 96.0).max(0.75);
        // 32 SM_CXFRAME, 92 SM_CXPADDEDBORDER, 33 SM_CYFRAME, 4 SM_CYCAPTION
        let frame_w = 2.0 * (metric(32, dpi) + metric(92, dpi)) as f32;
        let frame_h = (metric(4, dpi) + 2 * (metric(33, dpi) + metric(92, dpi))) as f32;
        let margin = 36.0f32;
        let client_w = (840.0 * scale).min((work_w - frame_w - margin).max(320.0)).round();
        let client_h = (560.0 * scale).min((work_h - frame_h - margin).max(240.0)).round();
        let (outer_w, outer_h) = (client_w + frame_w, client_h + frame_h);
        let x = (work.left as f32 + (work_w - outer_w) / 2.0).max(work.left as f32).round() as i32;
        let y = (work.top as f32 + (work_h - outer_h) / 2.0).max(work.top as f32).round() as i32;
        ui.window().set_size(slint::PhysicalSize::new(client_w as u32, client_h as u32));
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }
}
#[cfg(not(windows))]
fn fit_and_center(_ui: &AppWindow) {}

#[cfg(windows)]
fn console_attach() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
#[cfg(not(windows))]
fn console_attach() {}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if !argv.is_empty() {
        console_attach();
        if let Err(e) = run_cli(argv) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    // GUI: administrator rights are required. Ask through UAC; if the user declines (or elevation fails) the program ends
    // instead of opening a read-only window. The CLI never elevates: read-only commands (--help, --list, --verify-backup)
    // work for everyone and write commands report "need administrator".
    if !gui_admin_gate() {
        return Ok(());
    }
    run_gui_thread()
}

/// What happened when the GUI asked for administrator rights.
#[allow(dead_code)]
enum Elevate {
    /// The elevated copy was started; this process should exit.
    Started,
    /// The user declined the UAC prompt.
    Declined,
    /// The system refused for another reason (error code of ShellExecuteW).
    Failed(isize),
    /// Test / non-Windows build: nothing to ask.
    Unavailable,
}

/// True = this process should go on and show the GUI (already administrator, `VSN_NO_ELEVATE=1`, or a test build).
fn gui_admin_gate() -> bool {
    if platform::is_elevated() || std::env::var("VSN_NO_ELEVATE").map_or(false, |v| v == "1") {
        return true;
    }
    match relaunch_elevated() {
        Elevate::Unavailable => true,
        Elevate::Started | Elevate::Declined => false,
        Elevate::Failed(code) => {
            show_start_error(code);
            false
        }
    }
}

/// Re-starts this exe through the official "runas" verb.
#[cfg(all(windows, not(feature = "mock-backend")))]
fn relaunch_elevated() -> Elevate {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut core::ffi::c_void;
    }
    let Ok(exe) = std::env::current_exe() else {
        return Elevate::Failed(0);
    };
    let wide = |s: &std::ffi::OsStr| -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        s.encode_wide().chain(std::iter::once(0)).collect()
    };
    let (op, file) = (wide("runas".as_ref()), wide(exe.as_os_str()));
    // SAFETY: valid NUL-terminated UTF-16 strings that outlive the call.
    let code = unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1) } as isize;
    match code {
        c if c > 32 => Elevate::Started,
        5 => Elevate::Declined, // SE_ERR_ACCESSDENIED: what a declined UAC prompt returns
        c => Elevate::Failed(c),
    }
}
#[cfg(not(all(windows, not(feature = "mock-backend"))))]
fn relaunch_elevated() -> Elevate {
    Elevate::Unavailable
}

/// Short message when the system could not start the elevated copy (not shown when the user simply declined).
fn show_start_error(code: isize) {
    let lang = Lang::system();
    let text = t(
        lang,
        &format!("無法以系統管理員身分啟動（代碼 {code}）。請在檔案上按右鍵，選擇「以系統管理員身分執行」。"),
        &format!("无法以管理员身份启动（代码 {code}）。请在文件上右键，选择“以管理员身份运行”。"),
        &format!("Could not start as administrator (code {code}). Right-click the file and choose \"Run as administrator\"."),
    );
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
        }
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
        let title = t(lang, "磁碟標籤與序號", "磁盘标签与序列号", "Volume Label & Serial");
        // SAFETY: valid NUL-terminated UTF-16 strings that outlive the call; 0x10 = MB_ICONERROR.
        unsafe {
            MessageBoxW(std::ptr::null_mut(), wide(&text).as_ptr(), wide(&title).as_ptr(), 0x10);
        }
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

// ---------------------------------------------------------------- CLI
fn run_cli(argv: Vec<String>) -> Result<(), String> {
    let args = cli::parse(argv)?;
    let lang = args
        .lang
        .as_deref()
        .map(Lang::parse)
        .unwrap_or_else(Lang::system);
    if args.help {
        print!("{}", cli::usage(lang));
        return Ok(());
    }
    if let Some(path) = &args.verify_backup {
        return cli_verify_backup(path, args.drive, lang);
    }
    if let Some(path) = &args.restore {
        let letter = args.drive.ok_or("--restore requires --drive")?;
        return cli_restore(path, letter, args.yes, lang);
    }
    let drives = platform::list_drives()?;
    if args.list || args.drive.is_none() {
        for d in &drives {
            println!(
                "{}:  {:<8}  {:<16}  {}  ({})",
                d.letter,
                d.filesystem,
                d.label,
                serial::format_hex(d.serial),
                serial::format_dec(d.serial)
            );
        }
    }
    if let Some(letter) = args.drive {
        let drive = drives.iter().find(|d| d.letter == letter).ok_or_else(|| {
            t(
                lang,
                "找不到指定的磁碟。",
                "找不到指定的磁盘。",
                "The specified drive was not found.",
            )
        })?;
        if let Some(label) = &args.label {
            vsn::validate_label(FsType::from_name(&drive.filesystem), label)
                .map_err(|e| i18n::label_error(lang, e))?;
            platform::set_label(letter, label)?;
            println!("{}", Msg::LabelUpdated.text(lang));
        }
        if let Some(new) = args.serial {
            let report =
                platform::set_serial(letter, new).map_err(|e| i18n::vsn_error(lang, &e))?;
            println!("{}", serial_updated(&report).text(lang));
        }
    }
    Ok(())
}

fn cli_load(path: &str, lang: Lang) -> Result<Backup, String> {
    backup::load_file(std::path::Path::new(path.trim().trim_matches('"')))
        .map_err(|e| i18n::load_error(lang, &e))
}

/// Read-only: prints a verified backup and, when a drive is given, whether it could be restored there.
fn cli_verify_backup(path: &str, drive: Option<char>, lang: Lang) -> Result<(), String> {
    let b = cli_load(path, lang)?;
    println!("{}", i18n::backup_info(lang, &b));
    if let Some(letter) = drive {
        let drives = platform::list_drives()?;
        let d = drives.iter().find(|d| d.letter == letter).ok_or_else(|| {
            t(
                lang,
                "找不到指定的磁碟。",
                "找不到指定的磁盘。",
                "The specified drive was not found.",
            )
        })?;
        let e = backup::assess(
            &b,
            d,
            platform::volume_id(letter).as_deref(),
            platform::is_elevated(),
        );
        println!("{}: {}", letter, i18n::eligibility(lang, e));
    }
    Ok(())
}

/// Restores a backup onto `letter` through the same `restore_backup` core the GUI uses.
/// `--yes` only skips the typed confirmation; every safety check still runs.
fn cli_restore(path: &str, letter: char, yes: bool, lang: Lang) -> Result<(), String> {
    let b = cli_load(path, lang)?;
    let drives = platform::list_drives()?;
    let d = drives.iter().find(|d| d.letter == letter).ok_or_else(|| {
        t(
            lang,
            "找不到指定的磁碟。",
            "找不到指定的磁盘。",
            "The specified drive was not found.",
        )
    })?;
    let e = backup::assess(
        &b,
        d,
        platform::volume_id(letter).as_deref(),
        platform::is_elevated(),
    );
    println!("{}", i18n::backup_info(lang, &b));
    println!(
        "{}",
        t(
            lang,
            &format!(
                "目標：{}:（{}），目前序號 {}",
                letter,
                d.filesystem,
                serial::format_hex(d.serial)
            ),
            &format!(
                "目标：{}:（{}），当前序列号 {}",
                letter,
                d.filesystem,
                serial::format_hex(d.serial)
            ),
            &format!(
                "Target: {}: ({}), current serial {}",
                letter,
                d.filesystem,
                serial::format_hex(d.serial)
            ),
        )
    );
    if e == Eligibility::AlreadyOriginal {
        println!("{}", i18n::eligibility(lang, e));
        return Ok(());
    }
    if e != Eligibility::Ready {
        return Err(i18n::eligibility(lang, e));
    }
    if !yes {
        use std::io::{BufRead, Write};
        print!(
            "{}",
            t(
                lang,
                &format!("這會直接改寫磁碟 {letter}: 的啟動磁區。要繼續，請輸入磁碟代號 {letter}：",),
                &format!("这会直接改写磁盘 {letter}: 的引导区。要继续，请输入盘符 {letter}：",),
                &format!("This rewrites the boot sectors of {letter}: directly. To continue, type the drive letter {letter}: "),
            )
        );
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().lock().read_line(&mut line);
        if line.trim().to_ascii_uppercase() != letter.to_string() {
            return Err(t(
                lang,
                "已取消，沒有寫入任何資料。",
                "已取消，没有写入任何数据。",
                "Cancelled; nothing was written.",
            ));
        }
    }
    let outcome =
        platform::restore_backup(letter, &b).map_err(|e| i18n::restore_error(lang, &e))?;
    let msg = Msg::RestoreDone {
        already: matches!(outcome, RestoreOutcome::AlreadyOriginal),
        sectors: match outcome {
            RestoreOutcome::Restored { sectors } => sectors,
            RestoreOutcome::AlreadyOriginal => 0,
        },
    };
    println!("{}", msg.text(lang));
    Ok(())
}

fn serial_updated(r: &SerialReport) -> Msg {
    Msg::SerialUpdated {
        old: r.old_serial,
        new: r.new_serial,
        backup_boot: r.backup_boot_updated,
        file: r.backup_file.display().to_string(),
    }
}

// ---------------------------------------------------------------- GUI state
#[derive(Clone)]
struct State {
    lang: Lang,
    drives: Vec<DriveInfo>,
    selected: Option<char>,
    radix: Radix,
    msg: Msg,
    busy: bool,
    elevated: bool,
    pending: Option<(char, u32)>,
    backup: Option<Backup>,
    backup_err: Option<LoadError>,
    restore_pending: Option<(char, Backup)>,
    found: Vec<Found>,
    /// Display order of the backup list: `shown[row]` = index into `found` (ready backups first, newest first within a state).
    shown: Vec<usize>,
    scan_unreadable: usize,
    label_clear: Option<char>,
    prefs: Prefs,
    upd_checking: bool,
    upd: Option<Result<Outcome, UpdateError>>,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State { lang: Lang::En, drives: vec![], selected: None, radix: Radix::Hex, msg: Msg::Ready, busy: false, elevated: false, pending: None, backup: None, backup_err: None, restore_pending: None, found: vec![], shown: vec![], scan_unreadable: 0, label_clear: None, prefs: Prefs { auto_check: true, last_check: 0 }, upd_checking: false, upd: None });
}
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}
fn snap() -> State {
    ST.with(|s| s.borrow().clone())
}
fn drive_of(s: &State) -> Option<DriveInfo> {
    s.selected
        .and_then(|c| s.drives.iter().find(|d| d.letter == c).cloned())
}

fn tr(lang: Lang) -> Tr {
    let s = |a: &str, b: &str, c: &str| -> SharedString { t(lang, a, b, c).into() };
    Tr {
        title: s("磁碟標籤與序號", "磁盘标签与序列号", "Volume Label & Serial"),
        drive: s("磁碟", "磁盘", "Drive"),
        refresh: s("重新整理", "刷新", "Refresh"),
        settings: s("設定", "设置", "Settings"),
        language: s("語言", "语言", "Language"),
        appearance: s("外觀", "外观", "Appearance"),
        follow_system: s("跟隨系統", "跟随系统", "System"),
        light: s("淺色", "浅色", "Light"),
        dark: s("深色", "深色", "Dark"),
        about: s("關於", "关于", "About"),
        version: s("版本", "版本", "Version"),
        licenses: s("開放原始碼授權", "开源许可", "Open-source licenses"),
        close: s("關閉", "关闭", "Close"),
        hex: s("16 進位", "16 进制", "Hex"),
        dec: s("10 進位", "10 进制", "Dec"),
        filesystem: s("檔案系統", "文件系统", "File system"),
        current: s("目前", "当前", "Current"),
        label: s("標籤", "标签", "Label"),
        serial: s("序號 (VSN)", "序列号 (VSN)", "Serial (VSN)"),
        apply: s("套用", "应用", "Apply"),
        clear: s("清除標籤", "清除标签", "Clear label"),
        random: s("隨機", "随机", "Random"),
        label_placeholder: s("新標籤（留空＝清除）", "新标签（留空＝清除）", "New label (empty = clear)"),
        serial_placeholder_hex: s("XXXX-XXXX", "XXXX-XXXX", "XXXX-XXXX"),
        serial_placeholder_dec: s("0 ~ 4294967295", "0 ~ 4294967295", "0 – 4294967295"),
        label_tip: s("低風險：只透過 Windows API 改標籤，不動磁碟內容", "低风险：仅通过 Windows API 改标签，不动磁盘内容", "Low risk: Windows API only, disk contents untouched"),
        serial_tip: s("高風險：改寫啟動磁區；套用前會確認並自動備份", "高风险：改写引导区；应用前会确认并自动备份", "High risk: rewrites the boot sector; confirmed and backed up first"),
        cancel: s("取消", "取消", "Cancel"),
        confirm: s("確認修改", "确认修改", "Confirm change"),
        ok: s("確定", "确定", "OK"),
        restore_section: s("還原原始序號", "还原原始序列号", "Restore original serial"),
        restore_hint: s("修改序號前會自動建立備份，可還原本工具修改前的序號；不會還原磁碟標籤。", "修改序列号前会自动创建备份，可还原本工具修改前的序列号；不会还原磁盘卷标。", "A backup is made automatically before each serial change, so this tool's earlier serial can be restored. The volume label is not restored."),
        browse: s("選擇備份檔", "选择备份文件", "Choose file"),
        restore_btn: s("還原原始序號", "还原原始序列号", "Restore serial"),
        restore_placeholder: s("或手動選擇 .vsnbak 備份檔", "或手动选择 .vsnbak 备份文件", "Or choose a .vsnbak file manually"),
        details: s("詳細資料", "详细信息", "Details"),
        restore_confirm: s("確認還原", "确认还原", "Confirm restore"),
    }
}

// ---------------------------------------------------------------- rendering (never called while State is borrowed)
/// Windows 7 (NT 6.1) only: DirectWrite there has no `IDWriteFactory2::GetSystemFontFallback` (Windows 8.1+), so Slint's
/// default font gets no CJK glyphs and every Chinese string renders blank. Name a font that ships with Windows 7 instead.
/// Returns "" (= Slint default, unchanged behaviour) on Windows 8 and later and on non-Windows.
fn win7_ui_font(lang: i18n::Lang) -> &'static str {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct OsVersionInfoW {
            size: u32,
            major: u32,
            minor: u32,
            build: u32,
            platform: u32,
            csd: [u16; 128],
        }
        #[link(name = "ntdll")]
        extern "system" {
            fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
        }
        let mut v = OsVersionInfoW { size: std::mem::size_of::<OsVersionInfoW>() as u32, major: 0, minor: 0, build: 0, platform: 0, csd: [0; 128] };
        let ok = unsafe { RtlGetVersion(&mut v) } >= 0;
        if ok && (v.major < 6 || (v.major == 6 && v.minor < 2)) {
            return if lang == i18n::Lang::ZhCn { "Microsoft YaHei" } else { "Microsoft JhengHei" };
        }
    }
    let _ = lang;
    ""
}

fn render_texts(ui: &AppWindow) {
    let s = snap();
    let font = win7_ui_font(s.lang);
    ui.set_ui_font(font.into());
    if !font.is_empty() {
        ui.global::<Theme>().set_path_font(font.into());
    }
    ui.set_tr(tr(s.lang));
    ui.set_lang_index(s.lang.index());
}

fn render_update(ui: &AppWindow) {
    let s = snap();
    let l = s.lang;
    ui.set_update_auto(s.prefs.auto_check);
    ui.set_update_checking(s.upd_checking);
    let (mut text, mut kind, mut avail, mut notes) = (String::new(), 0, false, String::new());
    if s.upd_checking {
        text = t(l, "檢查中…", "检查中…", "Checking…");
    } else {
        match &s.upd {
            None if update::UPDATE_REPO.is_empty() => {
                text = t(l, "尚未設定更新來源", "尚未设置更新来源", "Update source not configured");
                kind = 3;
            }
            None => {}
            Some(Ok(Outcome::UpToDate)) => {
                text = t(l, "目前已是最新版本", "当前已是最新版本", "You are up to date");
                kind = 1;
            }
            Some(Ok(Outcome::NoRelease)) => {
                text = t(l, "尚未發布任何正式版本", "尚未发布任何正式版本", "No release has been published yet");
            }
            Some(Ok(Outcome::Available { version, notes: n, .. })) => {
                text = format!("{} v{}", t(l, "有新版本", "有新版本", "New version"), version);
                kind = 3;
                avail = true;
                notes = n.clone();
            }
            Some(Err(e)) => {
                kind = 2;
                text = match e {
                    UpdateError::NotConfigured => { kind = 3; t(l, "尚未設定更新來源", "尚未设置更新来源", "Update source not configured") }
                    UpdateError::Network(_) => t(l, "無法連線到 GitHub，已略過檢查", "无法连接到 GitHub，已跳过检查", "Could not reach GitHub; check skipped"),
                    UpdateError::RateLimited => t(l, "GitHub 暫時限制請求，請稍後再試", "GitHub 暂时限制请求，请稍后再试", "GitHub is rate-limiting requests; try again later"),
                    UpdateError::Http(c) => format!("{} (HTTP {})", t(l, "更新服務回應異常", "更新服务响应异常", "Update service error"), c),
                    UpdateError::BadResponse => t(l, "更新資訊格式異常", "更新信息格式异常", "Unexpected update data"),
                };
            }
        }
    }
    ui.set_update_status(text.into());
    ui.set_update_kind(kind);
    ui.set_update_available(avail);
    ui.set_update_notes(notes.into());
}

/// Background check; never blocks the UI thread and never touches disks.
fn start_update_check(ui: &AppWindow) {
    if snap().upd_checking || update::UPDATE_REPO.is_empty() {
        render_update(ui);
        return;
    }
    with(|s| s.upd_checking = true);
    render_update(ui);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = run_update_check();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if matches!(result, Ok(_) | Err(UpdateError::RateLimited)) {
                with(|s| {
                    s.prefs.last_check = update::now_unix();
                    update::save_prefs(&s.prefs);
                });
            }
            with(|s| {
                s.upd_checking = false;
                s.upd = Some(result);
            });
            render_update(&ui);
        });
    });
}

#[cfg(not(feature = "mock-backend"))]
fn run_update_check() -> Result<Outcome, UpdateError> {
    update::check_with(update::UPDATE_REPO, env!("CARGO_PKG_VERSION"), &update::http_get)
}

/// Test builds can force an outcome (VSN_MOCK_UPDATE = new | same | none | offline | limit) without a network.
#[cfg(feature = "mock-backend")]
fn run_update_check() -> Result<Outcome, UpdateError> {
    use update::HttpResp;
    let mode = std::env::var("VSN_MOCK_UPDATE").unwrap_or_default();
    let repo = update::UPDATE_REPO;
    let body = |tag: &str| format!(r#"{{"tag_name":"{tag}","draft":false,"prerelease":false,"html_url":"https://github.com/{repo}/releases/tag/{tag}","body":"Mock release notes
- faster scan
- clearer backup details"}}"#);
    let fetch = move |_: &str| -> Result<HttpResp, String> {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        match mode.as_str() {
            "new" => Ok(HttpResp { status: 200, body: body("v9.9.9").into_bytes() }),
            "same" => Ok(HttpResp { status: 200, body: body(&format!("v{}", env!("CARGO_PKG_VERSION"))).into_bytes() }),
            "none" => Ok(HttpResp { status: 404, body: vec![] }),
            "limit" => Ok(HttpResp { status: 403, body: vec![] }),
            _ => Err("offline".into()),
        }
    };
    update::check_with(repo, env!("CARGO_PKG_VERSION"), &fetch)
}

fn render_drive(ui: &AppWindow) {
    let s = snap();
    match drive_of(&s) {
        Some(d) => {
            ui.set_has_drive(true);
            ui.set_fs_name(d.filesystem.clone().into());
            ui.set_drive_letter(format!("{}:", d.letter).into());
            ui.set_serial_hex(serial::format_hex(d.serial).into());
            ui.set_serial_dec(format!("({})", serial::format_dec(d.serial)).into());
            ui.set_label_current(
                if d.label.is_empty() {
                    t(s.lang, "（無標籤）", "（无标签）", "(no label)")
                } else {
                    d.label.clone()
                }
                .into(),
            );
            ui.set_serial_current(
                format!(
                    "{}  ({})",
                    serial::format_hex(d.serial),
                    serial::format_dec(d.serial)
                )
                .into(),
            );
        }
        None => {
            ui.set_has_drive(false);
            ui.set_fs_name("".into());
            ui.set_drive_letter("".into());
            ui.set_label_current("".into());
            ui.set_serial_current("".into());
            ui.set_serial_hex("".into());
            ui.set_serial_dec("".into());
        }
    }
}

fn render_form(ui: &AppWindow) {
    let s = snap();
    let drive = drive_of(&s);
    let fs = drive
        .as_ref()
        .and_then(|d| FsType::from_name(&d.filesystem));
    // label
    let label = ui.get_label_new().to_string();
    let (label_err, label_ok) = match &drive {
        None => (String::new(), false),
        Some(d) => match vsn::validate_label(fs, &label) {
            Ok(()) => (String::new(), label != d.label),
            Err(e) => (i18n::label_error(s.lang, e), false),
        },
    };
    ui.set_label_error(label_err.into());
    ui.set_can_apply_label(label_ok && !s.busy);
    // serial
    let mut err = String::new();
    let mut hint = String::new();
    let mut valid = false;
    match serial::parse_in(ui.get_serial_new().as_str(), s.radix) {
        Ok(v) => {
            // live conversion into the *other* radix; language-neutral on purpose
            hint = match s.radix {
                Radix::Hex => format!("= {}", serial::format_dec(v)),
                Radix::Dec => format!("= {}", serial::format_hex(v)),
            };
            if drive.as_ref().map(|d| d.serial) == Some(v) {
                err = i18n::same_serial(s.lang);
            } else {
                valid = true;
            }
        }
        Err(SerialParseError::Empty) => {}
        Err(e) => err = i18n::parse_error(s.lang, e, s.radix),
    }
    let blocked = match &drive {
        None => String::new(),
        Some(d) => {
            if let Some(r) = d.protected {
                i18n::protect_reason(s.lang, r)
            } else if fs.is_none() {
                t(s.lang, &format!("不支援的檔案系統（{}）：僅支援 NTFS、FAT32、FAT16、exFAT。", d.filesystem), &format!("不支持的文件系统（{}）：仅支持 NTFS、FAT32、FAT16、exFAT。", d.filesystem), &format!("Unsupported file system ({}): only NTFS, FAT32, FAT16 and exFAT are supported.", d.filesystem))
            } else {
                String::new()
            }
        }
    };
    ui.set_serial_error(err.into());
    ui.set_serial_hint(hint.into());
    ui.set_can_apply_serial(valid && blocked.is_empty() && s.elevated && !s.busy);
    ui.set_serial_blocked(blocked.into());
    ui.set_serial_radix(if s.radix == Radix::Hex { 0 } else { 1 });
}

fn render_status(ui: &AppWindow) {
    let s = snap();
    ui.set_busy(s.busy);
    ui.set_status(s.msg.text(s.lang).into());
    ui.set_status_kind(match s.msg.kind() {
        StatusKind::Info => 0,
        StatusKind::Ok => 1,
        StatusKind::Error => 2,
    });
}

fn render_all(ui: &AppWindow) {
    render_texts(ui);
    render_update(ui);
    render_drive(ui);
    render_form(ui);
    render_restore(ui);
    render_status(ui);
}

fn elig_short(lang: Lang, e: Eligibility) -> (String, i32) {
    match e {
        Eligibility::Ready => (t(lang, "可還原", "可还原", "Can restore"), 1),
        Eligibility::AlreadyOriginal => (t(lang, "已是原始序號", "已是原始序列号", "Already original"), 0),
        Eligibility::NeedAdmin => (t(lang, "需要系統管理員", "需要管理员", "Needs administrator"), 2),
        Eligibility::Protected(_) => (t(lang, "系統磁碟，已保護", "系统盘，已保护", "Protected system drive"), 2),
        Eligibility::FileSystemDiffers => (t(lang, "檔案系統不同", "文件系统不同", "File system differs"), 2),
        Eligibility::VolumeDiffers => (t(lang, "磁碟區不符", "磁盘不符", "Volume differs"), 2),
        Eligibility::SerialMatchesNeither => (t(lang, "已失效：序號已變更", "已失效：序列号已变更", "Stale: serial changed"), 3),
    }
}

/// Backups of the selected volume were found by `scan_backups`; here they are judged against the live drive.
fn render_backups(ui: &AppWindow, s: &State) {
    let sel_path = ui.get_restore_path().to_string();
    let sel_path = sel_path.trim().trim_matches('"').to_string();
    let mut rows: Vec<BackupRow> = Vec::new();
    let mut shown: Vec<usize> = Vec::new();
    let mut sel = -1;
    let drive = drive_of(s);
    if let Some(d) = &drive {
        let id = platform::volume_id(d.letter);
        let hex = serial::format_hex;
        // Restorable backups first, then ones that are only informative; "already original" and "stale" last. `found` is
        // newest first and the sort is stable, so the order inside each group stays newest first.
        let mut judged: Vec<(usize, String, i32)> = s
            .found
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (state, kind) = elig_short(s.lang, backup::assess(&f.backup, d, id.as_deref(), s.elevated));
                (i, state, kind)
            })
            .collect();
        judged.sort_by_key(|(_, _, kind)| match kind {
            1 => 0,
            2 => 1,
            _ => 2,
        });
        shown = judged.iter().map(|(i, _, _)| *i).collect();
        for (pos, (i, state, kind)) in judged.into_iter().enumerate() {
            let f = &s.found[i];
            let m = &f.backup.meta;
            if !sel_path.is_empty() && f.path.to_string_lossy() == sel_path.as_str() {
                sel = pos as i32;
            }
            rows.push(BackupRow {
                when: local_time_string(m.created_unix).into(),
                detail: t(s.lang, &format!("原始序號 {}（當時改為 {}）", hex(m.old_serial), hex(m.new_serial)), &format!("原始序列号 {}（当时改为 {}）", hex(m.old_serial), hex(m.new_serial)), &format!("Original {} (changed to {})", hex(m.old_serial), hex(m.new_serial))).into(),
                state: state.into(),
                kind,
            });
        }
    }
    let mut note = String::new();
    let mut note_kind = 0;
    if drive.is_some() {
        if rows.is_empty() {
            note = t(s.lang, "沒有找到這顆磁碟的備份。若備份檔已移動位置，請用「選擇備份檔」手動選取。", "没有找到这块磁盘的备份。若备份文件已移动位置，请用“选择备份文件”手动选取。", "No backup of this drive was found. If a backup file was moved, choose it manually with \"Choose file\".");
        }
        if s.scan_unreadable > 0 {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(&t(s.lang, &format!("備份資料夾中有 {} 個無法讀取或已損毀的檔案，已略過。", s.scan_unreadable), &format!("备份文件夹中有 {} 个无法读取或已损坏的文件，已跳过。", s.scan_unreadable), &format!("{} unreadable or corrupted file(s) in the backup folder were skipped.", s.scan_unreadable)));
            if rows.is_empty() {
                note_kind = 3;
            }
        }
    }
    with(|st| st.shown = shown);
    ui.set_backup_ready(rows.iter().filter(|r| r.kind == 1).count() as i32);
    ui.set_backup_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_backup_sel(sel);
    ui.set_backup_note(note.into());
    ui.set_backup_note_kind(note_kind);
}

/// Looks for this volume's backups in the backup folder (content-validated; never auto-restores).
fn scan_backups() {
    let s = snap();
    let scan = match (drive_of(&s), platform::backup_dir()) {
        (Some(d), Some(dir)) => match platform::volume_id(d.letter) {
            Some(id) => backup::scan_dir(&dir, &id),
            None => backup::Scan::default(),
        },
        _ => backup::Scan::default(),
    };
    with(|st| {
        st.found = scan.matches;
        st.scan_unreadable = scan.unreadable;
    });
}

fn render_restore(ui: &AppWindow) {
    let s = snap();
    render_backups(ui, &s);
    let path = ui.get_restore_path().to_string();
    let (mut info, mut status, mut kind, mut can) = (String::new(), String::new(), 0, false);
    let mut details: Vec<Detail> = Vec::new();
    let mut restore_file = String::new();
    if !path.trim().is_empty() {
        match (&s.backup, &s.backup_err) {
            (Some(b), _) => {
                let m = &b.meta;
                let sr = |v: u32| format!("{}  ({})", serial::format_hex(v), serial::format_dec(v));
                let row = |k: &str, v: String, long: bool, good: bool| Detail { k: k.into(), v: v.into(), long, good };
                details.push(row(&t(s.lang, "檔案系統", "文件系统", "File system"), m.fs.name().to_string(), false, false));
                details.push(row(&t(s.lang, "磁區", "扇区", "Sectors"), format!("{} × {} B", b.edits.len(), m.bytes_per_sector), false, false));
                details.push(row(&t(s.lang, "原序號", "原序列号", "Original"), sr(m.old_serial), false, false));
                details.push(row(&t(s.lang, "新序號", "新序列号", "After change"), sr(m.new_serial), false, false));
                details.push(row(&t(s.lang, "建立時間", "创建时间", "Created"), backup::format_utc(m.created_unix), false, false));
                details.push(row("SHA-256", t(s.lang, "驗證通過", "验证通过", "Verified"), false, true));
                details.push(row(&t(s.lang, "來源磁碟區", "来源卷", "Source volume"), m.volume_id.to_string(), true, false));
                info = "1".to_string();
                let file = std::path::Path::new(path.trim().trim_matches('"'))
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_default();
                restore_file = t(s.lang, &format!("{file}  ·  原始序號 {}  ·  驗證通過", serial::format_hex(m.old_serial)), &format!("{file}  ·  原始序列号 {}  ·  验证通过", serial::format_hex(m.old_serial)), &format!("{file}  ·  original {}  ·  verified", serial::format_hex(m.old_serial)));
                if let Some(d) = drive_of(&s) {
                    let id = platform::volume_id(d.letter);
                    let e = backup::assess(b, &d, id.as_deref(), s.elevated);
                    status = format!("{}:  {}", d.letter, i18n::eligibility(s.lang, e));
                    kind = match e {
                        Eligibility::Ready => 1,
                        Eligibility::AlreadyOriginal => 0,
                        _ => 2,
                    };
                    can = e == Eligibility::Ready && !s.busy;
                }
            }
            (None, Some(e)) => {
                status = i18n::load_error(s.lang, e);
                kind = 2;
            }
            _ => {}
        }
    }
    ui.set_restore_file(restore_file.into());
    ui.set_restore_info(info.into());
    ui.set_restore_details(ModelRc::new(VecModel::from(details)));
    ui.set_restore_status(status.into());
    ui.set_restore_status_kind(kind);
    ui.set_can_restore(can);
}

fn load_backup(ui: &AppWindow) {
    let path = ui.get_restore_path().to_string();
    let p = path.trim().trim_matches('"');
    with(|s| {
        s.backup = None;
        s.backup_err = None;
    });
    if !p.is_empty() {
        match backup::load_file(std::path::Path::new(p)) {
            Ok(b) => with(|s| s.backup = Some(b)),
            Err(e) => with(|s| s.backup_err = Some(e)),
        }
    }
    render_restore(ui);
}

fn finish_restore(ui: &AppWindow, result: Result<RestoreOutcome, RestoreError>) {
    with(|s| {
        s.busy = false;
        s.msg = match &result {
            Ok(RestoreOutcome::AlreadyOriginal) => Msg::RestoreDone {
                already: true,
                sectors: 0,
            },
            Ok(RestoreOutcome::Restored { sectors }) => Msg::RestoreDone {
                already: false,
                sectors: *sectors,
            },
            Err(e) => Msg::RestoreFailed(e.clone()),
        };
    });
    refresh(ui);
    if let Err(e) = result {
        show_error(ui, &Msg::RestoreFailed(e));
    }
}

fn show_dialog(ui: &AppWindow, title: String, body: String, confirm: bool) {
    ui.set_dialog_title(title.into());
    ui.set_dialog_body(body.into());
    ui.set_dialog_confirm(confirm);
    ui.set_dialog_confirm_text("".into());
    ui.set_dialog_from("".into());
    ui.set_dialog_to("".into());
    ui.set_dialog_visible(true);
}
fn show_error(ui: &AppWindow, msg: &Msg) {
    let lang = snap().lang;
    show_dialog(
        ui,
        t(lang, "操作失敗", "操作失败", "Operation failed"),
        msg.text(lang),
        false,
    );
}

/// Re-reads the drive list, keeps the selected drive if it still exists, and refreshes every view.
fn refresh(ui: &AppWindow) {
    let listing = platform::list_drives();
    with(|s| match listing {
        Ok(d) => {
            s.drives = d;
            if !s
                .selected
                .map_or(false, |c| s.drives.iter().any(|x| x.letter == c))
            {
                s.selected = s.drives.first().map(|x| x.letter);
            }
            if s.drives.is_empty() {
                s.msg = Msg::NoDrives;
            } else if matches!(s.msg, Msg::NoDrives | Msg::ListFailed(_) | Msg::Working) {
                s.msg = Msg::Ready;
            }
        }
        Err(e) => {
            s.drives.clear();
            s.selected = None;
            s.msg = Msg::ListFailed(e);
        }
    });
    scan_backups();
    let s = snap();
    let items: Vec<SharedString> = s
        .drives
        .iter()
        .map(|d| {
            format!(
                "{}:  {}",
                d.letter,
                if d.label.is_empty() {
                    t(s.lang, "（無標籤）", "（无标签）", "(no label)")
                } else {
                    d.label.clone()
                }
            )
            .into()
        })
        .collect();
    ui.set_drive_items(ModelRc::new(VecModel::from(items)));
    ui.set_drive_index(
        s.drives
            .iter()
            .position(|d| Some(d.letter) == s.selected)
            .unwrap_or(0) as i32,
    );
    render_all(ui);
}

fn random_serial() -> u32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let mut x = SEED.load(Ordering::Relaxed)
        ^ now
        ^ (u64::from(std::process::id()) << 32)
        ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x >> 16) as u32
}

fn finish_serial(ui: &AppWindow, result: Result<SerialReport, VsnError>) {
    with(|s| {
        s.busy = false;
        s.msg = match &result {
            Ok(r) => serial_updated(r),
            Err(e) => Msg::SerialFailed(e.clone()),
        };
    });
    refresh(ui);
    if let Err(e) = result {
        show_error(ui, &Msg::SerialFailed(e));
    }
}

fn do_set_label(ui: &AppWindow, letter: char, label: &str) {
    match platform::set_label(letter, label) {
        Ok(()) => {
            with(|s| s.msg = Msg::LabelUpdated);
            refresh(ui);
        }
        Err(e) => {
            let m = Msg::LabelFailed(e);
            with(|s| s.msg = m.clone());
            refresh(ui);
            show_error(ui, &m);
        }
    }
}

/// Test builds only: pre-select a UI state from environment variables so screenshots are reproducible.
#[cfg(feature = "mock-backend")]
fn mock_scene(ui: &AppWindow) {
    let e = |k: &str| std::env::var(k).unwrap_or_default();
    if e("VSN_MOCK_BACKUPS") == "1" || e("VSN_MOCK_BACKUPS") == "2" {
        platform::seed_backups();
    }
    if let Ok(v) = e("VSN_MOCK_LANG").parse::<i32>() {
        with(|s| s.lang = Lang::from_index(v));
    }
    if let Some(c) = e("VSN_MOCK_DRIVE").chars().next() {
        with(|s| s.selected = Some(c));
    }
    refresh(ui);
    if e("VSN_MOCK_DARK") == "1" {
        ui.invoke_set_appearance(2);
    }
    if e("VSN_MOCK_TYPED") == "1" {
        ui.set_label_new("DATA".into());
        ui.set_serial_new("DEAD-BEEF".into());
        render_form(ui);
    }
    if let Ok(i) = e("VSN_MOCK_PICK").parse::<i32>() {
        let path = {
            let s = snap();
            let idx = s.shown.get(i as usize).copied().unwrap_or(i as usize);
            s.found.get(idx).map(|f| f.path.display().to_string())
        };
        if let Some(path) = path {
            ui.set_restore_path(path.into());
            load_backup(ui);
        }
    }
    let path = if e("VSN_MOCK_MOVED") == "1" { std::env::temp_dir().join("vsn_manual_moved.vsnbak").display().to_string() } else { e("VSN_MOCK_PATH") };
    if !path.is_empty() {
        ui.set_restore_path(path.into());
        load_backup(ui);
    }
    match e("VSN_MOCK_PAGE").as_str() {
        "1" => ui.set_page(1),
        _ => {}
    }
    if e("VSN_MOCK_MANUAL") == "1" {
        ui.set_manual_open(true);
    }
    if e("VSN_MOCK_DETAILS") == "1" {
        ui.set_details_open(true);
    }
    match e("VSN_MOCK_SCENE").as_str() {
        "settings" => ui.set_settings_open(true),
        "about" => ui.set_about_open(true),
        "dialog" => {
            ui.set_serial_new("DEAD-BEEF".into());
            render_form(ui);
            ui.invoke_apply_serial_clicked();
        }
        "busy" => {
            with(|s| {
                s.busy = true;
                s.msg = Msg::Working;
            });
            render_all(ui);
        }
        _ => {}
    }
}
#[cfg(not(feature = "mock-backend"))]
fn mock_scene(_ui: &AppWindow) {}

// ---------------------------------------------------------------- GUI wiring
/// Runs the GUI on its own thread and waits for it.
///
/// Slint keeps its context (fonts: DirectWrite objects and memory-mapped font files) in thread-local storage. Rust runs the
/// main thread's thread-locals only at process detach, i.e. after the C runtime has exited. The linked YY-Thunks object
/// (Windows 7 support) uninitialises itself during that exit - it unloads `dwrite.dll` and destroys its own state - so on
/// Windows 7 the late destructors released COM objects whose DLL was gone and called the thunked `CloseHandle` with freed
/// state: access violation 0xC0000005 (WER crash) after every close. Slint's winit backend already allows the event loop on
/// any thread on Windows; when this thread ends its thread-locals are destroyed normally, while the process is intact.
fn run_gui_thread() -> Result<(), Box<dyn std::error::Error>> {
    let handle = std::thread::Builder::new()
        .name("gui".into())
        .spawn(|| run_gui().map_err(|e| e.to_string()))
        .map_err(|e| format!("cannot start the GUI thread: {e}"))?;
    match handle.join() {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => Err("the GUI thread panicked".into()),
    }
}

fn run_gui() -> Result<(), Box<dyn std::error::Error>> {
    let ui = AppWindow::new()?;
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    fit_and_center(&ui);
    ui.on_open_url(|url| open_url(url.as_str()));
    with(|s| {
        s.lang = Lang::system();
        s.elevated = platform::is_elevated();
    });
    let prefs = update::load_prefs();
    with(|s| s.prefs = prefs);
    refresh(&ui);
    if prefs.due(update::now_unix()) {
        start_update_check(&ui);
    }

    macro_rules! on {
        ($setter:ident, |$ui:ident $(, $arg:ident)*| $body:block) => {{
            let weak = ui.as_weak();
            ui.$setter(move |$($arg),*| { if let Some($ui) = weak.upgrade() $body });
        }};
    }

    on!(on_update_auto_toggled, |ui, on| {
        with(|s| {
            s.prefs.auto_check = on;
            update::save_prefs(&s.prefs);
        });
        render_update(&ui);
    });
    on!(on_check_update_clicked, |ui| {
        start_update_check(&ui);
    });
    on!(on_open_update_clicked, |ui| {
        if let Some(Ok(Outcome::Available { url, .. })) = snap().upd {
            if update::is_official_url(update::UPDATE_REPO, &url) {
                open_url(&url);
            }
        }
        let _ = ui;
    });
    on!(on_refresh_clicked, |ui| {
        refresh(&ui);
    });
    on!(on_drive_changed, |ui, index| {
        let letter = snap().drives.get(index as usize).map(|d| d.letter);
        with(|s| {
            s.selected = letter;
            s.backup = None;
            s.backup_err = None;
        });
        ui.set_restore_path("".into());
        ui.set_details_open(false);
        scan_backups();
        render_drive(&ui);
        render_form(&ui);
        render_restore(&ui);
    });
    on!(on_language_changed, |ui, index| {
        with(|s| s.lang = Lang::from_index(index));
        refresh(&ui); // re-renders every text; input fields are left untouched
    });
    on!(on_label_edited, |ui, _text| {
        render_form(&ui);
    });
    on!(on_serial_edited, |ui, _text| {
        render_form(&ui);
    });
    on!(on_radix_changed, |ui, index| {
        let new = if index == 0 { Radix::Hex } else { Radix::Dec };
        let old = snap().radix;
        if old != new {
            // Re-express a valid value in the new radix so its meaning never silently changes.
            if let Ok(v) = serial::parse_in(ui.get_serial_new().as_str(), old) {
                ui.set_serial_new(serial::format_in(v, new).into());
            }
            with(|s| s.radix = new);
        }
        render_form(&ui);
    });
    on!(on_random_clicked, |ui| {
        let radix = snap().radix;
        ui.set_serial_new(serial::format_in(random_serial(), radix).into());
        render_form(&ui);
    });
    on!(on_apply_label_clicked, |ui| {
        let s = snap();
        let Some(d) = drive_of(&s) else {
            return;
        };
        let label = ui.get_label_new().to_string();
        if label.is_empty() {
            // Clearing a label is intentional but easy to trigger by accident: ask first.
            with(|st| st.label_clear = Some(d.letter));
            let cur = if d.label.is_empty() { "-".to_string() } else { d.label.clone() };
            let body = t(s.lang,
                &format!("磁碟 {}: 目前標籤「{}」將被清除，磁碟會變成沒有標籤。之後可隨時重新設定。", d.letter, cur),
                &format!("磁盘 {}: 当前标签“{}”将被清除，磁盘会变成没有标签。之后可随时重新设置。", d.letter, cur),
                &format!("The label \"{}\" of drive {}: will be removed, leaving the drive without a label. You can set a new one at any time.", cur, d.letter));
            show_dialog(&ui, t(s.lang, "清除磁碟標籤？", "清除磁盘标签？", "Clear the volume label?"), body, true);
            ui.set_dialog_confirm_text(tr(s.lang).clear);
            return;
        }
        do_set_label(&ui, d.letter, &label);
    });
    on!(on_apply_serial_clicked, |ui| {
        let s = snap();
        let Some(d) = drive_of(&s) else {
            return;
        };
        let Ok(new) = serial::parse_in(ui.get_serial_new().as_str(), s.radix) else {
            return;
        };
        with(|st| st.pending = Some((d.letter, new)));
        let body = t(s.lang,
            &format!("磁碟：{}:（{}）\n目前序號：{}（{}）\n新的序號：{}（{}）\n\n這會直接改寫磁碟的啟動磁區（含備份啟動磁區）。不會清除檔案，但若過程中斷電或拔除磁碟，磁碟可能無法讀取。套用前會把原始磁區備份到暫存檔，並在寫入後讀回驗證。\n綁定舊序號的軟體授權可能失效。", d.letter, d.filesystem, serial::format_hex(d.serial), serial::format_dec(d.serial), serial::format_hex(new), serial::format_dec(new)),
            &format!("磁盘：{}:（{}）\n当前序列号：{}（{}）\n新的序列号：{}（{}）\n\n这会直接改写磁盘的引导区（含备份引导区）。不会清除文件，但若过程中断电或拔出磁盘，磁盘可能无法读取。应用前会把原始区域备份到临时文件，并在写入后读回验证。\n关联旧序列号的软件授权可能失效。", d.letter, d.filesystem, serial::format_hex(d.serial), serial::format_dec(d.serial), serial::format_hex(new), serial::format_dec(new)),
            &format!("Drive: {}: ({})\nCurrent serial: {} ({})\nNew serial: {} ({})\n\nThis rewrites the volume's boot sector directly (including the backup boot sector). Files are not erased, but a power loss or unplugging the drive mid-write could leave the volume unreadable. The original sectors are first saved to a temp file and the result is read back and verified.\nSoftware licensed to the old serial may stop working.", d.letter, d.filesystem, serial::format_hex(d.serial), serial::format_dec(d.serial), serial::format_hex(new), serial::format_dec(new)));
        show_dialog(
            &ui,
            t(
                s.lang,
                "確認修改磁碟序號？",
                "确认修改磁盘序列号？",
                "Change the volume serial number?",
            ),
            body,
            true,
        );
        ui.set_dialog_from(serial::format_hex(d.serial).into());
        ui.set_dialog_to(serial::format_hex(new).into());
    });
    on!(on_restore_path_edited, |ui, _text| {
        load_backup(&ui);
    });
    on!(on_backup_picked, |ui, index| {
        let path = {
            let s = snap();
            let idx = s.shown.get(index as usize).copied().unwrap_or(index as usize);
            s.found.get(idx).map(|f| f.path.display().to_string())
        };
        if let Some(path) = path {
            ui.set_restore_path(path.into());
            load_backup(&ui);
        }
    });
    on!(on_browse_clicked, |ui| {
        if let Some(path) = platform::pick_backup_file(snap().lang) {
            ui.set_restore_path(path.into());
            load_backup(&ui);
        }
    });
    on!(on_restore_clicked, |ui| {
        let s = snap();
        let (Some(d), Some(b)) = (drive_of(&s), s.backup.clone()) else {
            return;
        };
        let id = platform::volume_id(d.letter);
        if backup::assess(&b, &d, id.as_deref(), s.elevated) != Eligibility::Ready {
            return;
        }
        let (hex, dec) = (serial::format_hex, serial::format_dec);
        let body = t(s.lang,
            &format!("磁碟：{}:（{}）\n目前序號：{}（{}）\n還原後序號：{}（{}）\n備份建立時間：{}\n\n這會直接改寫磁碟的啟動磁區（含備份啟動磁區），把它們還原成備份中的原始內容。只會寫入內容仍是本工具先前寫入結果的磁區，寫入後會讀回驗證；若過程中斷電或拔除磁碟，磁碟可能無法讀取。\nWindows 可能在重新掛載前仍顯示舊序號。", d.letter, d.filesystem, hex(d.serial), dec(d.serial), hex(b.meta.old_serial), dec(b.meta.old_serial), backup::format_utc(b.meta.created_unix)),
            &format!("磁盘：{}:（{}）\n当前序列号：{}（{}）\n还原后序列号：{}（{}）\n备份创建时间：{}\n\n这会直接改写磁盘的引导区（含备份引导区），把它们还原成备份中的原始内容。只会写入内容仍是本工具先前写入结果的区域，写入后会读回验证；若过程中断电或拔出磁盘，磁盘可能无法读取。\nWindows 可能在重新挂载前仍显示旧序列号。", d.letter, d.filesystem, hex(d.serial), dec(d.serial), hex(b.meta.old_serial), dec(b.meta.old_serial), backup::format_utc(b.meta.created_unix)),
            &format!("Drive: {}: ({})\nCurrent serial: {} ({})\nSerial after restore: {} ({})\nBackup created: {}\n\nThis rewrites the volume's boot sectors (including the backup copy) back to the backed-up original contents. Only sectors that still hold what this tool wrote are touched, and the result is read back and verified; a power loss or unplugging the drive mid-write could leave the volume unreadable.\nWindows may keep showing the old serial until the volume is remounted.", d.letter, d.filesystem, hex(d.serial), dec(d.serial), hex(b.meta.old_serial), dec(b.meta.old_serial), backup::format_utc(b.meta.created_unix)));
        let b_old = b.meta.old_serial;
        with(|st| st.restore_pending = Some((d.letter, b)));
        show_dialog(
            &ui,
            t(
                s.lang,
                "確認還原磁碟序號？",
                "确认还原磁盘序列号？",
                "Restore the volume serial number?",
            ),
            body,
            true,
        );
        ui.set_dialog_confirm_text(tr(s.lang).restore_confirm);
        ui.set_dialog_from(serial::format_hex(d.serial).into());
        ui.set_dialog_to(serial::format_hex(b_old).into());
    });
    on!(on_dialog_dismissed, |ui| {
        with(|s| {
            s.pending = None;
            s.restore_pending = None;
            s.label_clear = None;
        });
        ui.set_dialog_visible(false);
    });
    on!(on_dialog_accepted, |ui| {
        ui.set_dialog_visible(false);
        if let Some(letter) = with(|s| s.label_clear.take()) {
            do_set_label(&ui, letter, "");
            return;
        }
        if let Some((letter, b)) = with(|s| s.restore_pending.take()) {
            with(|s| {
                s.busy = true;
                s.msg = Msg::Working;
            });
            render_form(&ui);
            render_restore(&ui);
            render_status(&ui);
            let weak = ui.as_weak();
            std::thread::spawn(move || {
                let result = platform::restore_backup(letter, &b);
                let _ = weak.upgrade_in_event_loop(move |ui| finish_restore(&ui, result));
            });
            return;
        }
        let pending = with(|s| s.pending.take());
        let Some((letter, new)) = pending else {
            return;
        };
        with(|s| {
            s.busy = true;
            s.msg = Msg::Working;
        });
        render_form(&ui);
        render_restore(&ui);
        render_status(&ui);
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let result = platform::set_serial(letter, new);
            let _ = weak.upgrade_in_event_loop(move |ui| finish_serial(&ui, result));
        });
    });

    mock_scene(&ui);
    ui.run()?;
    Ok(())
}
