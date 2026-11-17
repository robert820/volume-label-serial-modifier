use crate::core::{
    backup::{Backup, BackupError, Eligibility, LoadError, RestoreError},
    serial::{self, Radix, SerialParseError},
    vsn::{LabelError, ProtectReason, RollbackState, VsnError},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    ZhTw,
    ZhCn,
    En,
}
impl Lang {
    pub fn parse(s: &str) -> Self {
        match s {
            "zh-TW" => Self::ZhTw,
            "zh-CN" => Self::ZhCn,
            _ => Self::En,
        }
    }
    #[cfg(windows)]
    pub fn system() -> Self {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        match unsafe { GetUserDefaultUILanguage() } {
            0x0404 | 0x0C04 | 0x1404 => Self::ZhTw,
            0x0804 | 0x1004 => Self::ZhCn,
            _ => Self::En,
        }
    }
    #[cfg(not(windows))]
    pub fn system() -> Self {
        Self::En
    }
    pub fn index(self) -> i32 {
        match self {
            Self::ZhTw => 0,
            Self::ZhCn => 1,
            Self::En => 2,
        }
    }
    pub fn from_index(i: i32) -> Self {
        match i {
            0 => Self::ZhTw,
            1 => Self::ZhCn,
            _ => Self::En,
        }
    }
}

/// Picks the string for `lang` (Traditional Chinese, Simplified Chinese, English).
pub fn t(lang: Lang, zh_tw: &str, zh_cn: &str, en: &str) -> String {
    match lang {
        Lang::ZhTw => zh_tw,
        Lang::ZhCn => zh_cn,
        Lang::En => en,
    }
    .to_owned()
}

pub fn protect_reason(lang: Lang, r: ProtectReason) -> String {
    match r {
        ProtectReason::SystemVolume => t(lang, "這是系統磁碟區（含 Windows），為避免系統無法開機，已禁止修改序號。", "这是系统磁盘（含 Windows），为避免系统无法启动，已禁止修改序列号。", "This is the system volume (it contains Windows); changing its serial is blocked to avoid an unbootable system."),
        ProtectReason::PageFile => t(lang, "此磁碟區存放分頁檔（pagefile.sys），已禁止修改序號。", "此磁盘存放分页文件（pagefile.sys），已禁止修改序列号。", "This volume holds the page file (pagefile.sys); changing its serial is blocked."),
        ProtectReason::Hibernation => t(lang, "此磁碟區存放休眠檔（hiberfil.sys），已禁止修改序號。", "此磁盘存放休眠文件（hiberfil.sys），已禁止修改序列号。", "This volume holds the hibernation file (hiberfil.sys); changing its serial is blocked."),
        ProtectReason::SwapFile => t(lang, "此磁碟區存放 swapfile.sys，已禁止修改序號。", "此磁盘存放 swapfile.sys，已禁止修改序列号。", "This volume holds swapfile.sys; changing its serial is blocked."),
    }
}

fn rollback_note(lang: Lang, r: RollbackState) -> String {
    match r {
        RollbackState::Restored => t(lang, "已部分寫入，但已回復為原本的啟動磁區資料並讀回確認。", "已部分写入，但已回复为原本的引导区数据并读回确认。", "Some sectors were written, but the original boot sector data was restored and verified."),
        RollbackState::Failed => t(lang, "已部分寫入，且回復失敗！啟動磁區可能不一致，請使用備份檔還原，修復前請不要使用此磁碟。", "已部分写入，且回复失败！引导区可能不一致，请使用备份文件还原，修复前请不要使用此磁盘。", "Some sectors were written and the restore FAILED! The boot sectors may be inconsistent; restore them from the backup file and do not use this disk until then."),
    }
}

fn fs_label(f: crate::core::sector::FsType) -> &'static str {
    f.name()
}

pub fn vsn_error(lang: Lang, e: &VsnError) -> String {
    match e {
        VsnError::NeedAdmin => t(lang, "權限被拒絕：修改序號需要以系統管理員身分執行。", "权限被拒绝：修改序列号需要以管理员身份运行。", "Access denied: changing the serial requires running as Administrator."),
        VsnError::VolumeInUse => t(lang, "磁碟區使用中，無法鎖定。請關閉正在使用此磁碟的程式與檔案總管視窗後再試。本工具不會強制卸載磁碟區。", "磁盘使用中，无法锁定。请关闭正在使用该磁盘的程序和文件管理器窗口后重试。本工具不会强制卸载磁盘。", "The volume is in use and exclusive access could not be obtained. Close programs and Explorer windows using this drive and try again. This tool never forces a dismount."),
        VsnError::LockFailed(c) => t(lang, &format!("無法鎖定磁碟區（錯誤碼 {c}），未寫入任何資料。"), &format!("无法锁定磁盘（错误码 {c}），未写入任何数据。"), &format!("Could not lock the volume (error {c}); nothing was written.")),
        VsnError::OpenFailed(c) => t(lang, &format!("無法開啟磁碟區（錯誤碼 {c}），未寫入任何資料。"), &format!("无法打开磁盘（错误码 {c}），未写入任何数据。"), &format!("Could not open the volume (error {c}); nothing was written.")),
        VsnError::WriteProtected => t(lang, "磁碟已寫入保護，無法修改。", "磁盘已写保护，无法修改。", "The disk is write-protected."),
        VsnError::Protected(r) => protect_reason(lang, *r),
        VsnError::UnsupportedSectorSize(n) => t(lang, &format!("不支援的磁區大小（{n} bytes），為安全起見已拒絕寫入。支援 512/1024/2048/4096。"), &format!("不支持的磁盘区大小（{n} bytes），为安全起见已拒绝写入。支持 512/1024/2048/4096。"), &format!("Unsupported sector size ({n} bytes); write refused for safety. Supported: 512/1024/2048/4096.")),
        VsnError::UnknownFileSystem => t(lang, "無法辨識啟動磁區的檔案系統，未寫入任何資料。", "无法识别引导区的文件系统，未写入任何数据。", "The boot sector's file system is not recognised; nothing was written."),
        VsnError::FsMismatch { expected, found } => t(lang, &format!("檔案系統不一致：系統回報 {}，但啟動磁區是 {}。已拒絕寫入。", fs_label(*expected), fs_label(*found)), &format!("文件系统不一致：系统报告 {}，但引导区是 {}。已拒绝写入。", fs_label(*expected), fs_label(*found)), &format!("File system mismatch: Windows reports {} but the boot sector is {}. Write refused.", fs_label(*expected), fs_label(*found))),
        VsnError::InvalidBootSector(why) => t(lang, &format!("啟動磁區資料異常（{why}），為避免損壞磁碟已拒絕寫入。"), &format!("引导区数据异常（{why}），为避免损坏磁盘已拒绝写入。"), &format!("The boot sector looks damaged ({why}); write refused to avoid corrupting the disk.")),
        VsnError::ExFatChecksum { backup_region } => {
            let (a, b, c) = if *backup_region { ("備份", "备份", "backup") } else { ("主要", "主要", "main") };
            t(lang, &format!("exFAT {a}啟動區的 checksum 不正確，未寫入任何資料。請先以 chkdsk 檢查此磁碟。"), &format!("exFAT {b}引导区的 checksum 不正确，未写入任何数据。请先用 chkdsk 检查该磁盘。"), &format!("The exFAT {c} boot region checksum is invalid; nothing was written. Run chkdsk on this disk first."))
        }
        VsnError::BackupUnavailable(why) => t(lang, &format!("找不到或無法讀取此檔案系統必要的備份啟動磁區（{why}），未寫入任何資料。為避免主要與備份不一致，操作已中止。"), &format!("找不到或无法读取该文件系统必需的备份引导区（{why}），未写入任何数据。为避免主要与备份不一致，操作已中止。"), &format!("A backup boot sector required by this file system could not be located or read ({why}); nothing was written. The operation was aborted to keep the primary and backup copies consistent.")),
        VsnError::BackupMismatch(why) => t(lang, &format!("備份啟動磁區與主要啟動磁區不屬於同一個磁碟區（{why}），未寫入任何資料。請先以 chkdsk 檢查。"), &format!("备份引导区与主要引导区不属于同一个磁盘（{why}），未写入任何数据。请先用 chkdsk 检查。"), &format!("The backup boot sector does not match this volume ({why}); nothing was written. Run chkdsk first.")),
        VsnError::BackupFile(d) => t(lang, &format!("無法建立原始資料備份檔，未寫入任何資料：{d}"), &format!("无法创建原始数据备份文件，未写入任何数据：{d}"), &format!("Could not save the safety backup file; nothing was written: {d}")),
        VsnError::Io { stage, code, detail } => { let c = code.map(|c| format!(" [{c}]")).unwrap_or_default(); t(lang, &format!("磁碟 I/O 失敗（{stage}）{c}：{detail}"), &format!("磁盘 I/O 失败（{stage}）{c}：{detail}"), &format!("Disk I/O failed ({stage}){c}: {detail}")) }
        VsnError::WriteFailed { detail, rollback, .. } => format!("{} {}", t(lang, &format!("寫入失敗：{detail}"), &format!("写入失败：{detail}"), &format!("Write failed: {detail}")), rollback_note(lang, *rollback)).trim().to_owned(),
        VsnError::VerifyFailed { rollback } => format!("{} {}", t(lang, "寫入後讀回驗證不一致，操作視為失敗。", "写入后读回验证不一致，操作判定为失败。", "Read-back verification failed; the operation is treated as failed."), rollback_note(lang, *rollback)).trim().to_owned(),
    }
}

pub fn parse_error(lang: Lang, e: SerialParseError, radix: Radix) -> String {
    match (e, radix) {
        (SerialParseError::Empty, _) => t(
            lang,
            "請輸入序號。",
            "请输入序列号。",
            "Enter a serial number.",
        ),
        (SerialParseError::HexLength, _) => t(
            lang,
            "16 進位序號必須剛好 8 位（XXXXXXXX 或 XXXX-XXXX）。",
            "16 进制序列号必须正好 8 位（XXXXXXXX 或 XXXX-XXXX）。",
            "A hexadecimal serial must be exactly 8 digits (XXXXXXXX or XXXX-XXXX).",
        ),
        (SerialParseError::InvalidChar, Radix::Hex) => t(
            lang,
            "16 進位模式只能輸入 0-9、A-F（可含中間一個 -）。",
            "16 进制模式只能输入 0-9、A-F（可含中间一个 -）。",
            "Hexadecimal mode accepts only 0-9 and A-F (with one optional dash in the middle).",
        ),
        (SerialParseError::InvalidChar, Radix::Dec) => t(
            lang,
            "10 進位模式只能輸入數字 0-9。",
            "10 进制模式只能输入数字 0-9。",
            "Decimal mode accepts only the digits 0-9.",
        ),
        (SerialParseError::OutOfRange, _) => t(
            lang,
            "數值超過上限 4294967295（32 位元）。",
            "数值超过上限 4294967295（32 位）。",
            "Value exceeds the 32-bit limit of 4294967295.",
        ),
    }
}

pub fn label_error(lang: Lang, e: LabelError) -> String {
    match e {
        LabelError::TooLong(n) => t(
            lang,
            &format!("標籤最長 {n} 個字元。"),
            &format!("标签最多 {n} 个字符。"),
            &format!("The label can be at most {n} characters."),
        ),
        LabelError::BadChar(c) => t(
            lang,
            &format!("標籤不可包含字元「{}」。", c.escape_debug()),
            &format!("标签不可包含字符“{}”。", c.escape_debug()),
            &format!(
                "The label cannot contain the character '{}'.",
                c.escape_debug()
            ),
        ),
    }
}

pub fn hint(lang: Lang, value: u32) -> String {
    t(
        lang,
        &format!(
            "16 進位 {}　10 進位 {}",
            serial::format_hex(value),
            serial::format_dec(value)
        ),
        &format!(
            "16 进制 {}　10 进制 {}",
            serial::format_hex(value),
            serial::format_dec(value)
        ),
        &format!(
            "Hex {}   Decimal {}",
            serial::format_hex(value),
            serial::format_dec(value)
        ),
    )
}

pub fn same_serial(lang: Lang) -> String {
    t(
        lang,
        "與目前序號相同，不需要修改。",
        "与当前序列号相同，无需修改。",
        "Same as the current serial; nothing to change.",
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Ok,
    Error,
}

/// Last operation result, stored un-rendered so a language switch can re-render it.
#[derive(Clone, Debug)]
pub enum Msg {
    Ready,
    NoDrives,
    Working,
    ListFailed(String),
    LabelUpdated,
    LabelFailed(String),
    SerialUpdated {
        old: u32,
        new: u32,
        backup_boot: bool,
        file: String,
    },
    SerialFailed(VsnError),
    RestoreDone {
        already: bool,
        sectors: usize,
    },
    RestoreFailed(RestoreError),
}

impl Msg {
    pub fn kind(&self) -> StatusKind {
        match self {
            Msg::Ready | Msg::NoDrives | Msg::Working => StatusKind::Info,
            Msg::LabelUpdated | Msg::SerialUpdated { .. } | Msg::RestoreDone { .. } => {
                StatusKind::Ok
            }
            _ => StatusKind::Error,
        }
    }
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Msg::Ready => t(lang, "就緒。", "就绪。", "Ready."),
            Msg::NoDrives => t(
                lang,
                "找不到可修改的磁碟（固定或卸除式磁碟）。",
                "找不到可修改的磁盘（固定或可移动磁盘）。",
                "No fixed or removable drives found.",
            ),
            Msg::Working => t(
                lang,
                "處理中，請不要拔除磁碟或關閉程式…",
                "处理中，请不要拔出磁盘或关闭程序…",
                "Working — do not unplug the drive or close the program…",
            ),
            Msg::ListFailed(d) => t(
                lang,
                &format!("無法列出磁碟：{d}"),
                &format!("无法列出磁盘：{d}"),
                &format!("Could not list drives: {d}"),
            ),
            Msg::LabelUpdated => t(
                lang,
                "磁碟標籤已更新。",
                "磁盘标签已更新。",
                "Volume label updated.",
            ),
            Msg::LabelFailed(d) => t(
                lang,
                &format!("無法修改標籤：{d}"),
                &format!("无法修改标签：{d}"),
                &format!("Could not change the label: {d}"),
            ),
            Msg::SerialUpdated {
                old,
                new,
                backup_boot,
                file,
            } => {
                let b = if *backup_boot {
                    t(
                        lang,
                        "備份啟動磁區已同步。",
                        "备份引导区已同步。",
                        "Backup boot sector updated too.",
                    )
                } else {
                    t(
                        lang,
                        "此磁碟區沒有可同步的備份啟動磁區。",
                        "此磁盘没有可同步的备份引导区。",
                        "No backup boot sector was updated for this volume.",
                    )
                };
                t(lang,
                    &format!("序號已由 {} 改為 {}。{b} 讀回驗證通過。Windows 可能在重新掛載（拔插或重新啟動）前仍顯示舊值。原始資料備份：{file}", serial::format_hex(*old), serial::format_hex(*new)),
                    &format!("序列号已由 {} 改为 {}。{b} 读回验证通过。Windows 可能在重新挂载（拔插或重启）前仍显示旧值。原始数据备份：{file}", serial::format_hex(*old), serial::format_hex(*new)),
                    &format!("Serial changed from {} to {}. {b} Read-back verified. Windows may keep showing the old value until the volume is remounted (replug or reboot). Original data saved to: {file}", serial::format_hex(*old), serial::format_hex(*new)))
            }
            Msg::SerialFailed(e) => vsn_error(lang, e),
            Msg::RestoreDone { already: true, .. } => t(lang, "磁碟已是備份中的原始狀態，沒有寫入任何資料。", "磁盘已是备份中的原始状态，没有写入任何数据。", "The disk already holds the backed-up original data; nothing was written."),
            Msg::RestoreDone { sectors, .. } => t(lang, &format!("已還原 {sectors} 個啟動磁區，讀回驗證通過。Windows 可能在重新掛載前仍顯示舊序號。"), &format!("已还原 {sectors} 个引导区，读回验证通过。Windows 可能在重新挂载前仍显示旧序列号。"), &format!("Restored {sectors} boot sector(s); read-back verified. Windows may keep showing the old serial until the volume is remounted.")),
            Msg::RestoreFailed(e) => restore_error(lang, e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_error_has_text_in_every_language() {
        let errs = [
            VsnError::NeedAdmin,
            VsnError::VolumeInUse,
            VsnError::LockFailed(5),
            VsnError::OpenFailed(2),
            VsnError::WriteProtected,
            VsnError::Protected(ProtectReason::PageFile),
            VsnError::UnsupportedSectorSize(8192),
            VsnError::UnknownFileSystem,
            VsnError::InvalidBootSector("x"),
            VsnError::ExFatChecksum {
                backup_region: true,
            },
            VsnError::BackupFile("d".into()),
            VsnError::BackupUnavailable("x"),
            VsnError::BackupMismatch("x"),
            VsnError::Io {
                stage: "s",
                code: Some(1),
                detail: "d".into(),
            },
            VsnError::WriteFailed {
                code: None,
                detail: "d".into(),
                rollback: RollbackState::Failed,
            },
            VsnError::VerifyFailed {
                rollback: RollbackState::Restored,
            },
        ];
        for e in &errs {
            for l in [Lang::ZhTw, Lang::ZhCn, Lang::En] {
                assert!(!vsn_error(l, e).is_empty());
            }
        }
        assert!(vsn_error(Lang::En, &errs[14]).contains("FAILED"));
    }
    #[test]
    fn parse_errors_are_radix_specific() {
        assert_ne!(
            parse_error(Lang::En, SerialParseError::InvalidChar, Radix::Hex),
            parse_error(Lang::En, SerialParseError::InvalidChar, Radix::Dec)
        );
    }
}

pub fn backup_error(lang: Lang, e: &BackupError) -> String {
    match e {
        BackupError::Truncated => t(lang, "備份檔不完整（檔案被截斷）。", "备份文件不完整（文件被截断）。", "The backup file is incomplete (truncated)."),
        BackupError::BadMagic => t(lang, "這不是 VSNBAK2 備份檔（可能是舊版格式或其他檔案）。", "这不是 VSNBAK2 备份文件（可能是旧版格式或其他文件）。", "This is not a VSNBAK2 backup file (it may be an older format or a different file)."),
        BackupError::BadChecksum => t(lang, "備份檔的 SHA-256 完整性檢查失敗，檔案已損壞或被修改，已拒絕使用。", "备份文件的 SHA-256 完整性检查失败，文件已损坏或被修改，已拒绝使用。", "The backup's SHA-256 integrity check failed: the file is damaged or was modified, so it is refused."),
        BackupError::Invalid(why) => t(lang, &format!("備份檔內容不合法（{why}）。"), &format!("备份文件内容不合法（{why}）。"), &format!("The backup file content is invalid ({why}).")),
    }
}

pub fn load_error(lang: Lang, e: &LoadError) -> String {
    match e {
        LoadError::Io(d) => t(
            lang,
            &format!("無法讀取備份檔：{d}"),
            &format!("无法读取备份文件：{d}"),
            &format!("Cannot read the backup file: {d}"),
        ),
        LoadError::NotAFile => t(
            lang,
            "這個路徑不是一般檔案。",
            "这个路径不是普通文件。",
            "This path is not a regular file.",
        ),
        LoadError::TooLarge => t(
            lang,
            "檔案太大，不是 VSNBAK2 備份檔。",
            "文件太大，不是 VSNBAK2 备份文件。",
            "The file is too large to be a VSNBAK2 backup.",
        ),
        LoadError::Backup(b) => backup_error(lang, b),
    }
}

pub fn restore_error(lang: Lang, e: &RestoreError) -> String {
    match e {
        RestoreError::Backup(b) => backup_error(lang, b),
        RestoreError::WrongVolume(why) => t(lang, &format!("這份備份不屬於此磁碟區（{why}），未寫入任何資料。"), &format!("这份备份不属于此磁盘（{why}），未写入任何数据。"), &format!("This backup does not belong to this volume ({why}); nothing was written.")),
        RestoreError::NotOurState => t(lang, "磁區內容與備份記錄的狀態不符（已被其他程式修改），為避免覆寫無關資料，未寫入任何資料。", "区内容与备份记录的状态不符（已被其他程序修改），为避免覆盖无关数据，未写入任何数据。", "A sector no longer holds what this tool wrote (something else changed it); nothing was written, to avoid overwriting unrelated data."),
        RestoreError::Vsn(v) => vsn_error(lang, v),
    }
}

pub fn eligibility(lang: Lang, e: Eligibility) -> String {
    match e {
        Eligibility::Ready => t(lang, "目標磁碟區與備份相符，可以還原。", "目标磁盘与备份相符，可以还原。", "The selected volume matches the backup; it can be restored."),
        Eligibility::AlreadyOriginal => t(lang, "此磁碟區已是備份中的原始序號，不需要還原。", "此磁盘已是备份中的原始序列号，无需还原。", "This volume already has the backed-up original serial; nothing to restore."),
        Eligibility::NeedAdmin => vsn_error(lang, &VsnError::NeedAdmin),
        Eligibility::Protected(r) => protect_reason(lang, r),
        Eligibility::FileSystemDiffers => t(lang, "所選磁碟的檔案系統與備份不同，不能還原。", "所选磁盘的文件系统与备份不同，不能还原。", "The selected drive's file system differs from the backup; restore is not possible."),
        Eligibility::VolumeDiffers => t(lang, "所選磁碟區不是建立這份備份的磁碟區，不能還原。", "所选磁盘不是创建这份备份的磁盘，不能还原。", "The selected volume is not the one this backup was made from; restore is not possible."),
        Eligibility::SerialMatchesNeither => t(lang, "磁碟目前的序號與備份記錄的新舊序號都不同，磁碟可能已被改動，為安全起見不能還原。", "磁盘当前的序列号与备份记录的新旧序列号都不同，磁盘可能已被改动，为安全起见不能还原。", "The disk's current serial matches neither serial in the backup, so it may have been changed since; restore is refused for safety."),
    }
}

/// Multi-line, read-only description of a verified backup (shared by the CLI and the GUI).
pub fn backup_info(lang: Lang, b: &Backup) -> String {
    let m = &b.meta;
    let hex = serial::format_hex;
    let dec = serial::format_dec;
    let when = crate::core::backup::format_utc(m.created_unix);
    let n = b.edits.len();
    let bps = m.bytes_per_sector;
    t(lang,
        &format!("檔案系統：{}\n備份來源磁碟區：{}\n原始序號：{}（{}）\n修改後序號：{}（{}）\n建立時間：{when}\n備份內容：{n} 個啟動磁區（每個 {bps} 位元組）\n完整性：SHA-256 檢查通過", m.fs.name(), m.volume_id, hex(m.old_serial), dec(m.old_serial), hex(m.new_serial), dec(m.new_serial)),
        &format!("文件系统：{}\n备份的原磁盘：{}\n原始序列号：{}（{}）\n修改后序列号：{}（{}）\n创建时间：{when}\n备份内容：{n} 个引导区（每个 {bps} 字节）\n完整性：SHA-256 检查通过", m.fs.name(), m.volume_id, hex(m.old_serial), dec(m.old_serial), hex(m.new_serial), dec(m.new_serial)),
        &format!("File system: {}\nSource volume: {}\nOriginal serial: {} ({})\nSerial after change: {} ({})\nCreated: {when}\nContents: {n} boot sector(s) of {bps} bytes\nIntegrity: SHA-256 verified", m.fs.name(), m.volume_id, hex(m.old_serial), dec(m.old_serial), hex(m.new_serial), dec(m.new_serial)))
}

/// Two-line summary of a verified backup for the GUI (the CLI prints the full `backup_info`).
pub fn backup_info_short(lang: Lang, b: &Backup) -> String {
    let m = &b.meta;
    let when = crate::core::backup::format_utc(m.created_unix);
    let n = b.edits.len();
    t(
        lang,
        &format!(
            "{}　{} → {}
{when}　{n} 個啟動磁區　SHA-256 通過",
            m.fs.name(),
            serial::format_hex(m.old_serial),
            serial::format_hex(m.new_serial)
        ),
        &format!(
            "{}　{} → {}
{when}　{n} 个引导区　SHA-256 通过",
            m.fs.name(),
            serial::format_hex(m.old_serial),
            serial::format_hex(m.new_serial)
        ),
        &format!(
            "{}　{} → {}
{when}　{n} boot sector(s)　SHA-256 verified",
            m.fs.name(),
            serial::format_hex(m.old_serial),
            serial::format_hex(m.new_serial)
        ),
    )
}
