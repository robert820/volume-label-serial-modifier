use crate::core::serial;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub list: bool,
    pub drive: Option<char>,
    pub label: Option<String>,
    pub serial: Option<u32>,
    pub lang: Option<String>,
    pub help: bool,
    pub verify_backup: Option<String>,
    pub restore: Option<String>,
    pub yes: bool,
}

pub fn parse<I, S>(args: I) -> Result<Args, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut out = Args::default();
    let mut it = args.into_iter().map(Into::into);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-l" | "--list" => out.list = true,
            "-h" | "--help" => out.help = true,
            "-d" | "--drive" => {
                let value = it.next().ok_or("missing drive letter")?;
                let c = value
                    .trim_end_matches(':')
                    .chars()
                    .next()
                    .ok_or("invalid drive letter")?;
                if !c.is_ascii_alphabetic() || value.trim_end_matches(':').len() != 1 {
                    return Err("invalid drive letter".into());
                }
                out.drive = Some(c.to_ascii_uppercase());
            }
            "-n" | "--name" => out.label = Some(it.next().ok_or("missing label")?),
            "-s" | "--serial" => {
                let value = it.next().ok_or("missing serial")?;
                out.serial = Some(parse_serial(&value).ok_or(
                    "serial must be XXXXXXXX, XXXX-XXXX (hex), or d:<decimal 0-4294967295>",
                )?);
            }
            "--verify-backup" => out.verify_backup = Some(it.next().ok_or("missing backup path")?),
            "--restore" => out.restore = Some(it.next().ok_or("missing backup path")?),
            "--yes" => out.yes = true,
            "--lang" => {
                let lang = it.next().ok_or("missing language")?;
                if !["zh-TW", "zh-CN", "en", "en-US"].contains(&lang.as_str()) {
                    return Err("language must be zh-TW, zh-CN, or en".into());
                }
                out.lang = Some(lang);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if out.restore.is_some() && out.drive.is_none() {
        return Err("--restore requires --drive".into());
    }
    if out.restore.is_some() && (out.label.is_some() || out.serial.is_some()) {
        return Err("--restore cannot be combined with --name or --serial".into());
    }
    if out.restore.is_some() && out.verify_backup.is_some() {
        return Err("use either --restore or --verify-backup, not both".into());
    }
    if out.yes && out.restore.is_none() {
        return Err("--yes only applies to --restore".into());
    }
    if out.serial.is_some() && out.drive.is_none() {
        return Err("--serial requires --drive".into());
    }
    if out.label.is_some() && out.drive.is_none() {
        return Err("--name requires --drive".into());
    }
    Ok(out)
}

/// Hex (`XXXXXXXX`, `XXXX-XXXX`) or decimal with a `d:` prefix; shared with the GUI via `core::serial`.
pub fn parse_serial(value: &str) -> Option<u32> {
    serial::parse_cli(value).ok()
}

pub fn usage(lang: crate::i18n::Lang) -> &'static str {
    match lang {
        crate::i18n::Lang::ZhTw => "用法：volume_label_serial_modifier [--list] [-d 磁碟代號] [-n 標籤] [-s 序號] [--lang zh-TW|zh-CN|en] [-h]\n\n序號格式：\n  十六進位  XXXXXXXX 或 XXXX-XXXX     例：-s 1234-5678\n  十進位    d:<0~4294967295>          例：-s d:305419896（等於 1234-5678）\n修改序號需要系統管理員權限；系統碟、分頁檔或休眠檔所在磁碟區會被拒絕。\n\n備份與還原：\n  --verify-backup <檔案>        唯讀驗證 VSNBAK2 備份並顯示內容\n  --restore <檔案> -d X [--yes]  把原始啟動磁區還原到磁碟 X（會先顯示資訊並要求輸入磁碟代號確認；--yes 只略過這個詢問，所有安全檢查照常執行）\n",
        crate::i18n::Lang::ZhCn => "用法：volume_label_serial_modifier [--list] [-d 磁盘代号] [-n 标签] [-s 序列号] [--lang zh-TW|zh-CN|en] [-h]\n\n序列号格式：\n  十六进制  XXXXXXXX 或 XXXX-XXXX     例：-s 1234-5678\n  十进制    d:<0~4294967295>          例：-s d:305419896（等于 1234-5678）\n修改序列号需要管理员权限；系统盘、分页文件或休眠文件所在卷会被拒绝。\n\n备份与还原：\n  --verify-backup <文件>        只读验证 VSNBAK2 备份并显示内容\n  --restore <文件> -d X [--yes]  把原始引导区还原到磁盘 X（会先显示信息并要求输入盘符确认；--yes 只跳过这个询问，所有安全检查照常执行）\n",
        crate::i18n::Lang::En => "Usage: volume_label_serial_modifier [--list] [-d LETTER] [-n LABEL] [-s SERIAL] [--lang zh-TW|zh-CN|en] [-h]\n\nSerial formats:\n  hexadecimal  XXXXXXXX or XXXX-XXXX     e.g. -s 1234-5678\n  decimal      d:<0-4294967295>          e.g. -s d:305419896 (same as 1234-5678)\nChanging a serial needs administrator rights; volumes holding the system, page file or hibernation file are refused.\n\nBackup and restore:\n  --verify-backup <file>        read-only check of a VSNBAK2 backup, prints its contents\n  --restore <file> -d X [--yes]  put the original boot sectors back on drive X (shows the details and asks you to type the drive letter; --yes only skips that question, every safety check still runs)\n",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_drive_label_serial() {
        let a = parse(["--drive", "d:", "--name", "DATA", "--serial", "ABCD-1234"]).unwrap();
        assert_eq!(a.drive, Some('D'));
        assert_eq!(a.label.as_deref(), Some("DATA"));
        assert_eq!(a.serial, Some(0xABCD1234));
    }
    #[test]
    fn existing_serial_forms_stay_compatible() {
        assert_eq!(
            parse(["-d", "E", "-s", "12345678"]).unwrap().serial,
            Some(0x12345678)
        );
        assert_eq!(
            parse(["-d", "E", "-s", "1234-5678"]).unwrap().serial,
            Some(0x12345678)
        );
        assert_eq!(
            parse(["-d", "E", "-s", "d:305419896"]).unwrap().serial,
            Some(0x12345678)
        );
        assert_eq!(
            parse(["-d", "E", "-s", "d:4294967295"]).unwrap().serial,
            Some(u32::MAX)
        );
        assert!(parse(["-d", "E", "-s", "d:4294967296"]).is_err());
        assert!(parse(["-d", "E", "-s", "305419896"]).is_err());
    }
    #[test]
    fn rejects_bad_serial_and_missing_drive() {
        assert!(parse(["-d", "D", "-s", "xyz"]).is_err());
        assert!(parse(["-s", "12345678"]).is_err());
        assert!(parse(["-n", "X"]).is_err());
        assert!(parse(["--bogus"]).is_err());
    }
    #[test]
    fn flags_and_language() {
        let a = parse(["--list", "--lang", "zh-TW", "-h"]).unwrap();
        assert!(a.list && a.help);
        assert_eq!(a.lang.as_deref(), Some("zh-TW"));
        assert!(parse(["--lang", "fr"]).is_err());
    }
    #[test]
    fn backup_options_parse_and_validate() {
        let a = parse(["--verify-backup", "x.vsnbak"]).unwrap();
        assert_eq!(a.verify_backup.as_deref(), Some("x.vsnbak"));
        let a = parse(["--restore", "x.vsnbak", "-d", "T", "--yes"]).unwrap();
        assert_eq!(
            (a.restore.as_deref(), a.drive, a.yes),
            (Some("x.vsnbak"), Some('T'), true)
        );
        assert!(parse(["--restore", "x.vsnbak"]).is_err());
        assert!(parse(["--restore", "x", "-d", "T", "-s", "d:1"]).is_err());
        assert!(parse(["--restore", "x", "-d", "T", "--verify-backup", "y"]).is_err());
        assert!(parse(["--yes"]).is_err());
        assert!(parse(["--restore"]).is_err());
    }
    #[test]
    fn usage_documents_decimal_in_every_language() {
        use crate::i18n::Lang;
        for l in [Lang::ZhTw, Lang::ZhCn, Lang::En] {
            assert!(usage(l).contains("d:305419896"));
        }
    }
}
