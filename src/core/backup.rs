//! Persistent safety backup of the sectors a serial change rewrites, and the logic to restore them.
//!
//! File layout (all integers little endian):
//! `"VSNBAK2\0"` | fs u8 | bytes_per_sector u32 | device_sector u32 | volume_len u64 | total_sectors u64 |
//! old_serial u32 | new_serial u32 | created_unix u64 | id_len u16 | volume id (UTF-8) | edit_count u32 |
//! per edit: offset u64 | length u32 | original bytes | modified bytes | SHA-256 of everything before it (32 bytes).
//!
//! The volume id (on Windows the `\\?\Volume{GUID}\` name) plus sizes and boot-sector layout bind a backup to
//! one volume. A restore only touches sectors that currently hold exactly what this tool wrote.

use super::sector::{self, FsType, MAX_SECTOR, SUPPORTED_SECTOR_SIZES};
use super::vsn::{apply_plan, BlockIo, Edit, Plan, VsnError};

pub const MAGIC: &[u8; 8] = b"VSNBAK2\0";

// ------------------------------------------------------------------ SHA-256 (FIPS 180-4)
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, c) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

// ------------------------------------------------------------------ format
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupMeta {
    pub fs: FsType,
    pub volume_id: String,
    pub bytes_per_sector: u32,
    pub device_sector: u32,
    pub volume_len: u64,
    pub total_sectors: u64,
    pub old_serial: u32,
    pub new_serial: u32,
    pub created_unix: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub meta: BackupMeta,
    /// In the order they were written (backup copies first, primary last).
    pub edits: Vec<Edit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupError {
    Truncated,
    BadMagic,
    BadChecksum,
    Invalid(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreError {
    Backup(BackupError),
    /// The backup does not belong to this volume; nothing was written.
    WrongVolume(&'static str),
    /// A sector holds neither the original nor the modified bytes, so something else changed it; nothing was written.
    NotOurState,
    Vsn(VsnError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreOutcome {
    AlreadyOriginal,
    Restored { sectors: usize },
}

fn fs_code(fs: FsType) -> u8 {
    match fs {
        FsType::Ntfs => 1,
        FsType::Fat32 => 2,
        FsType::Fat16 => 3,
        FsType::ExFat => 4,
    }
}
fn fs_from_code(c: u8) -> Option<FsType> {
    Some(match c {
        1 => FsType::Ntfs,
        2 => FsType::Fat32,
        3 => FsType::Fat16,
        4 => FsType::ExFat,
        _ => return None,
    })
}

pub fn encode(plan: &Plan, volume_id: &str, created_unix: u64) -> Vec<u8> {
    let mut o = MAGIC.to_vec();
    o.push(fs_code(plan.fs));
    o.extend_from_slice(&(plan.bytes_per_sector as u32).to_le_bytes());
    o.extend_from_slice(&(plan.device_sector as u32).to_le_bytes());
    o.extend_from_slice(&plan.volume_len.to_le_bytes());
    o.extend_from_slice(&plan.total_sectors.to_le_bytes());
    o.extend_from_slice(&plan.old_serial.to_le_bytes());
    o.extend_from_slice(&plan.new_serial.to_le_bytes());
    o.extend_from_slice(&created_unix.to_le_bytes());
    o.extend_from_slice(&(volume_id.len() as u16).to_le_bytes());
    o.extend_from_slice(volume_id.as_bytes());
    o.extend_from_slice(&(plan.edits.len() as u32).to_le_bytes());
    for e in &plan.edits {
        o.extend_from_slice(&e.offset.to_le_bytes());
        o.extend_from_slice(&(e.original.len() as u32).to_le_bytes());
        o.extend_from_slice(&e.original);
        o.extend_from_slice(&e.modified);
    }
    let digest = sha256(&o);
    o.extend_from_slice(&digest);
    o
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], BackupError> {
        let end = self.pos.checked_add(n).ok_or(BackupError::Truncated)?;
        let s = self.b.get(self.pos..end).ok_or(BackupError::Truncated)?;
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, BackupError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, BackupError> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, BackupError> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn u64(&mut self) -> Result<u64, BackupError> {
        let s = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(s);
        Ok(u64::from_le_bytes(a))
    }
}

pub fn decode(bytes: &[u8]) -> Result<Backup, BackupError> {
    if bytes.len() < MAGIC.len() || &bytes[..MAGIC.len()] != MAGIC {
        return Err(if bytes.len() < MAGIC.len() {
            BackupError::Truncated
        } else {
            BackupError::BadMagic
        });
    }
    if bytes.len() < MAGIC.len() + 32 {
        return Err(BackupError::Truncated);
    }
    let (body, digest) = bytes.split_at(bytes.len() - 32);
    if sha256(body)[..] != *digest {
        return Err(BackupError::BadChecksum);
    }
    let mut r = Reader {
        b: body,
        pos: MAGIC.len(),
    };
    let fs = fs_from_code(r.u8()?).ok_or(BackupError::Invalid("unknown file system"))?;
    let bps = r.u32()?;
    let dev = r.u32()?;
    let volume_len = r.u64()?;
    let total_sectors = r.u64()?;
    let old_serial = r.u32()?;
    let new_serial = r.u32()?;
    let created_unix = r.u64()?;
    let id_len = usize::from(r.u16()?);
    if id_len > 512 {
        return Err(BackupError::Invalid("volume id too long"));
    }
    let volume_id = String::from_utf8(r.take(id_len)?.to_vec())
        .map_err(|_| BackupError::Invalid("volume id is not UTF-8"))?;
    if !SUPPORTED_SECTOR_SIZES.contains(&(bps as usize))
        || !SUPPORTED_SECTOR_SIZES.contains(&(dev as usize))
        || bps % dev != 0
    {
        return Err(BackupError::Invalid("unsupported sector size"));
    }
    let count = r.u32()?;
    if !(1..=8).contains(&count) {
        return Err(BackupError::Invalid("edit count out of range"));
    }
    let mut edits = Vec::new();
    for _ in 0..count {
        let offset = r.u64()?;
        let len = r.u32()? as usize;
        if len != bps as usize || offset % u64::from(dev) != 0 {
            return Err(BackupError::Invalid("edit is not a whole boot sector"));
        }
        if offset
            .checked_add(len as u64)
            .map_or(true, |e| e > volume_len)
        {
            return Err(BackupError::Invalid("edit lies outside the volume"));
        }
        let original = r.take(len)?.to_vec();
        let modified = r.take(len)?.to_vec();
        edits.push(Edit {
            offset,
            original,
            modified,
        });
    }
    if r.pos != body.len() {
        return Err(BackupError::Invalid("unexpected trailing data"));
    }
    Ok(Backup {
        meta: BackupMeta {
            fs,
            volume_id,
            bytes_per_sector: bps,
            device_sector: dev,
            volume_len,
            total_sectors,
            old_serial,
            new_serial,
            created_unix,
        },
        edits,
    })
}

// ------------------------------------------------------------------ restore
fn read_current<I: BlockIo>(io: &mut I, e: &Edit, fs: FsType) -> Result<Vec<u8>, RestoreError> {
    let mut buf = vec![0u8; e.original.len()];
    if io.read_at(e.offset, &mut buf).is_ok() {
        return Ok(buf);
    }
    // Only the NTFS backup boot sector (past the filesystem's own size) may need extended I/O.
    if fs == FsType::Ntfs
        && io.allow_extended_io().is_ok()
        && io.read_at(e.offset, &mut buf).is_ok()
    {
        return Ok(buf);
    }
    Err(RestoreError::Vsn(VsnError::BackupUnavailable(
        "a sector recorded in the backup cannot be read",
    )))
}

/// Puts the original sectors back, but only on the volume the backup was made from and only where the
/// sector still holds what this tool wrote. Sectors already original are left alone.
/// `current_volume_id` is the identity of the volume being restored (Windows: its `\\?\Volume{GUID}\` name).
pub fn restore<I: BlockIo>(
    io: &mut I,
    backup: &Backup,
    current_volume_id: &str,
) -> Result<RestoreOutcome, RestoreError> {
    let m = &backup.meta;
    if m.volume_id.is_empty() || m.volume_id != current_volume_id {
        return Err(RestoreError::WrongVolume("volume identity differs"));
    }
    if io.device_sector_size() != m.device_sector as usize {
        return Err(RestoreError::WrongVolume("device sector size differs"));
    }
    if io.len() != m.volume_len {
        return Err(RestoreError::WrongVolume("volume size differs"));
    }
    let mut head = vec![0u8; MAX_SECTOR];
    io.read_at(0, &mut head)
        .map_err(|e| RestoreError::Vsn(VsnError::io("read boot sector", &e)))?;
    let info = sector::parse_boot_sector(&head).map_err(RestoreError::Vsn)?;
    if info.fs != m.fs
        || info.bytes_per_sector != m.bytes_per_sector as usize
        || info.total_sectors != m.total_sectors
    {
        return Err(RestoreError::WrongVolume("boot sector layout differs"));
    }
    let mut todo = Vec::new();
    for e in &backup.edits {
        let cur = read_current(io, e, m.fs)?;
        if cur == e.modified {
            // Swapped: the "original" of the restore is what is on disk now.
            todo.push(Edit {
                offset: e.offset,
                original: e.modified.clone(),
                modified: e.original.clone(),
            });
        } else if cur != e.original {
            return Err(RestoreError::NotOurState);
        }
    }
    if todo.is_empty() {
        return Ok(RestoreOutcome::AlreadyOriginal);
    }
    todo.reverse(); // primary boot sector first, backup copies after
    let sectors = todo.len();
    let plan = Plan {
        fs: m.fs,
        old_serial: m.new_serial,
        new_serial: m.old_serial,
        bytes_per_sector: m.bytes_per_sector as usize,
        device_sector: m.device_sector as usize,
        total_sectors: m.total_sectors,
        volume_len: m.volume_len,
        edits: todo,
        backup_included: true,
    };
    apply_plan(io, &plan).map_err(RestoreError::Vsn)?;
    Ok(RestoreOutcome::Restored { sectors })
}

// ------------------------------------------------------------------ loading, display and eligibility
/// Backups are tiny (a handful of sectors); anything bigger is not one of ours.
pub const MAX_BACKUP_FILE: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    Io(String),
    NotAFile,
    TooLarge,
    Backup(BackupError),
}

/// Reads and fully validates a `.vsnbak` file. Only regular files up to `MAX_BACKUP_FILE` are read, so a typed
/// device or pipe name can never make the program read from a device.
pub fn load_file(path: &std::path::Path) -> Result<Backup, LoadError> {
    let meta = std::fs::metadata(path).map_err(|e| LoadError::Io(e.to_string()))?;
    if !meta.is_file() {
        return Err(LoadError::NotAFile);
    }
    if meta.len() > MAX_BACKUP_FILE {
        return Err(LoadError::TooLarge);
    }
    let bytes = std::fs::read(path).map_err(|e| LoadError::Io(e.to_string()))?;
    decode(&bytes).map_err(LoadError::Backup)
}

/// `YYYY-MM-DD HH:MM:SS UTC` for a unix timestamp (proleptic Gregorian, Hinnant's civil-from-days).
pub fn format_utc(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let rem = unix % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Whether a loaded backup may be applied to a given drive, judged from what Windows reports without touching
/// the disk. The authoritative checks (sector contents, sizes, boot-sector structure) still run under the volume
/// lock inside `restore`; this is what lets the UI explain *why* a restore is unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eligibility {
    Ready,
    AlreadyOriginal,
    NeedAdmin,
    Protected(super::vsn::ProtectReason),
    FileSystemDiffers,
    VolumeDiffers,
    SerialMatchesNeither,
}

pub fn assess(
    backup: &Backup,
    drive: &super::vsn::DriveInfo,
    volume_id: Option<&str>,
    elevated: bool,
) -> Eligibility {
    if let Some(r) = drive.protected {
        return Eligibility::Protected(r);
    }
    if FsType::from_name(&drive.filesystem) != Some(backup.meta.fs) {
        return Eligibility::FileSystemDiffers;
    }
    if volume_id.map_or(true, |id| id != backup.meta.volume_id) {
        return Eligibility::VolumeDiffers;
    }
    if !elevated {
        return Eligibility::NeedAdmin;
    }
    if drive.serial == backup.meta.old_serial && drive.serial != backup.meta.new_serial {
        return Eligibility::AlreadyOriginal;
    }
    if drive.serial == backup.meta.new_serial {
        return Eligibility::Ready;
    }
    Eligibility::SerialMatchesNeither
}

// ------------------------------------------------------------------ finding backups for a volume
/// A fully validated backup found on disk (decoded and checksum-verified by `load_file`, never judged by name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: std::path::PathBuf,
    pub backup: Backup,
}

/// Result of scanning a backup folder for one volume.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// Valid backups made from this volume, newest first. Eligibility is still decided by `assess` + `restore`.
    pub matches: Vec<Found>,
    /// `.vsnbak` files that are corrupt, truncated, too large or unreadable (cannot be tied to any volume).
    pub unreadable: usize,
    /// Valid backups that belong to other volumes (not listed).
    pub other_volumes: usize,
}

/// Upper bound on files examined so a huge or hostile folder cannot stall the UI.
pub const MAX_SCAN_FILES: usize = 400;

/// `%LOCALAPPDATA%\VolumeLabelVsnackups`, where `set_serial` stores its backups.
pub fn default_dir() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(base).join("VolumeLabelVsn").join("backups"))
}

/// Lists the backups in `dir` that were made from `volume_id`. The current serial is deliberately not used as a
/// filter (it normally differs from the backup's original serial). A missing folder is an empty result.
pub fn scan_dir(dir: &std::path::Path, volume_id: &str) -> Scan {
    let mut out = Scan::default();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in rd.flatten().take(MAX_SCAN_FILES) {
        let path = entry.path();
        let is_bak = path
            .extension()
            .and_then(|e| e.to_str())
            .map_or(false, |e| e.eq_ignore_ascii_case("vsnbak"));
        if !is_bak {
            continue;
        }
        match load_file(&path) {
            Ok(b) if b.meta.volume_id == volume_id => out.matches.push(Found { path, backup: b }),
            Ok(_) => out.other_volumes += 1,
            Err(_) => out.unreadable += 1,
        }
    }
    out.matches
        .sort_by(|a, b| b.backup.meta.created_unix.cmp(&a.backup.meta.created_unix).then_with(|| a.path.cmp(&b.path)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::vsn::tests::{disk_with, exfat_disk, MemDisk};
    use crate::core::vsn::{change_serial, plan_change, RollbackState};
    use sector::testutil::*;

    fn hex(d: [u8; 32]) -> String {
        d.iter().map(|b| format!("{b:02x}")).collect()
    }
    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            hex(sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    const ID: &str = "\\\\?\\Volume{11111111-2222-3333-4444-555555555555}\\";

    fn images() -> Vec<(&'static str, MemDisk)> {
        let mut fat32_d = disk_with(512, &fat32(512, 60, 6), 0);
        let b = fat32_d.data[..512].to_vec();
        fat32_d.put(6 * 512, &b);
        let mut ntfs_d = disk_with(4096, &ntfs(4096, 31), 0);
        let b = ntfs_d.data[..4096].to_vec();
        ntfs_d.put(31 * 4096, &b);
        vec![
            ("exfat512", exfat_disk(512)),
            ("exfat4096", exfat_disk(4096)),
            ("fat32", fat32_d),
            ("ntfs4096", ntfs_d),
            ("fat16", disk_with(512, &fat16(40000), 0)),
        ]
    }

    #[test]
    fn round_trip_and_full_restore_for_every_filesystem() {
        for (name, mut d) in images() {
            let before = d.data.clone();
            let plan = plan_change(&mut d, None, 0x12345678).unwrap();
            let file = encode(&plan, ID, 1_700_000_000);
            let decoded = decode(&file).unwrap();
            assert_eq!(decoded.edits, plan.edits, "{name}");
            assert_eq!(decoded.meta.volume_id, ID);
            assert_eq!(
                (decoded.meta.old_serial, decoded.meta.new_serial),
                (plan.old_serial, 0x12345678)
            );
            change_serial(&mut d, None, 0x12345678).unwrap();
            assert_ne!(d.data, before, "{name}");
            let out = restore(&mut d, &decoded, ID).unwrap();
            assert!(matches!(out, RestoreOutcome::Restored { .. }), "{name}");
            assert_eq!(d.data, before, "{name}: restore must be byte-exact");
            // A second restore finds everything original and writes nothing.
            let writes = d.writes;
            assert_eq!(
                restore(&mut d, &decoded, ID).unwrap(),
                RestoreOutcome::AlreadyOriginal
            );
            assert_eq!(d.writes, writes);
        }
    }

    #[test]
    fn corrupted_or_truncated_files_are_rejected_without_panicking() {
        let mut d = exfat_disk(512);
        let plan = plan_change(&mut d, None, 7).unwrap();
        let file = encode(&plan, ID, 1);
        for cut in 0..file.len() {
            assert!(decode(&file[..cut]).is_err(), "cut {cut}");
        }
        for i in (0..file.len()).step_by(37) {
            let mut bad = file.clone();
            bad[i] ^= 0x40;
            assert!(decode(&bad).is_err(), "flip {i}");
        }
        let mut old = file.clone();
        old[6] = b'1'; // "VSNBAK1"
        assert!(decode(&old).is_err());
        let mut extra = file.clone();
        extra.insert(file.len() - 32, 0);
        assert!(decode(&extra).is_err());
    }

    #[test]
    fn restore_refuses_other_volumes_and_foreign_changes_without_writing() {
        let mut d = exfat_disk(512);
        let plan = plan_change(&mut d, None, 0x0A0B0C0D).unwrap();
        let backup = decode(&encode(&plan, ID, 1)).unwrap();
        change_serial(&mut d, None, 0x0A0B0C0D).unwrap();
        let after = d.data.clone();
        let writes = d.writes;
        // Different volume id.
        assert!(matches!(
            restore(&mut d, &backup, "\\\\?\\Volume{other}\\"),
            Err(RestoreError::WrongVolume(_))
        ));
        // A backup with an empty id can never be applied.
        let mut anon = backup.clone();
        anon.meta.volume_id.clear();
        assert!(matches!(
            restore(&mut d, &anon, ""),
            Err(RestoreError::WrongVolume(_))
        ));
        // Different size / sector size.
        let mut other = exfat_disk(4096);
        assert!(matches!(
            restore(&mut other, &backup, ID),
            Err(RestoreError::WrongVolume(_))
        ));
        let mut bigger = backup.clone();
        bigger.meta.volume_len += 512;
        assert!(matches!(
            restore(&mut d, &bigger, ID),
            Err(RestoreError::WrongVolume(_))
        ));
        // Another program changed a sector we would overwrite.
        d.data[0x64] ^= 0xFF;
        let touched = d.data.clone();
        assert_eq!(
            restore(&mut d, &backup, ID).unwrap_err(),
            RestoreError::NotOurState
        );
        assert_eq!(d.data, touched);
        assert_eq!(d.writes, writes);
        assert_ne!(after, touched);
        // A volume of a different filesystem entirely.
        let mut fat = disk_with(512, &fat16(40000), 0);
        assert!(restore(&mut fat, &backup, ID).is_err());
    }

    #[test]
    fn partially_applied_change_is_restored() {
        let mut d = exfat_disk(512);
        let before = d.data.clone();
        let plan = plan_change(&mut d, None, 0x55555555).unwrap();
        let backup = decode(&encode(&plan, ID, 1)).unwrap();
        // Simulate a crash after the backup region (first two edits) was written.
        for e in &plan.edits[..2] {
            d.put(e.offset as usize, &e.modified);
        }
        assert_ne!(d.data, before);
        assert_eq!(
            restore(&mut d, &backup, ID).unwrap(),
            RestoreOutcome::Restored { sectors: 2 }
        );
        assert_eq!(d.data, before);
    }

    #[test]
    fn restore_write_failure_returns_to_the_pre_restore_state() {
        let mut d = exfat_disk(512);
        let plan = plan_change(&mut d, None, 0x0F0F0F0F).unwrap();
        let backup = decode(&encode(&plan, ID, 1)).unwrap();
        change_serial(&mut d, None, 0x0F0F0F0F).unwrap();
        let changed = d.data.clone();
        d.fail_write_at = Some(d.writes + 3);
        let err = restore(&mut d, &backup, ID).unwrap_err();
        assert!(matches!(
            err,
            RestoreError::Vsn(VsnError::WriteFailed {
                rollback: RollbackState::Restored,
                ..
            })
        ));
        assert_eq!(d.data, changed);
    }

    #[test]
    fn utc_formatting_known_values() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14 22:13:20 UTC");
        assert_eq!(format_utc(4_102_444_799), "2099-12-31 23:59:59 UTC");
    }

    #[test]
    fn load_file_only_reads_small_regular_files_and_validates() {
        let dir = std::env::temp_dir().join(format!("vsnbak_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = exfat_disk(512);
        let plan = plan_change(&mut d, None, 0x42).unwrap();
        let good = dir.join("good.vsnbak");
        std::fs::write(&good, encode(&plan, ID, 1_700_000_000)).unwrap();
        assert_eq!(load_file(&good).unwrap().meta.new_serial, 0x42);
        let mut bytes = std::fs::read(&good).unwrap();
        bytes[20] ^= 1;
        let bad = dir.join("bad.vsnbak");
        std::fs::write(&bad, &bytes).unwrap();
        assert_eq!(
            load_file(&bad),
            Err(LoadError::Backup(BackupError::BadChecksum))
        );
        assert_eq!(load_file(&dir), Err(LoadError::NotAFile));
        let big = dir.join("big.vsnbak");
        std::fs::write(&big, vec![0u8; (MAX_BACKUP_FILE + 1) as usize]).unwrap();
        assert_eq!(load_file(&big), Err(LoadError::TooLarge));
        assert!(matches!(
            load_file(&dir.join("missing")),
            Err(LoadError::Io(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn drive(
        fs: &str,
        serial: u32,
        protected: Option<crate::core::vsn::ProtectReason>,
    ) -> crate::core::vsn::DriveInfo {
        crate::core::vsn::DriveInfo {
            letter: 'T',
            filesystem: fs.into(),
            label: String::new(),
            serial,
            protected,
        }
    }

    #[test]
    fn eligibility_matrix() {
        let mut d = exfat_disk(512);
        let plan = plan_change(&mut d, None, 0x1234).unwrap();
        let b = decode(&encode(&plan, ID, 1)).unwrap();
        let (old, new) = (b.meta.old_serial, 0x1234);
        assert_eq!(
            assess(&b, &drive("exFAT", new, None), Some(ID), true),
            Eligibility::Ready
        );
        assert_eq!(
            assess(&b, &drive("exFAT", old, None), Some(ID), true),
            Eligibility::AlreadyOriginal
        );
        assert_eq!(
            assess(&b, &drive("exFAT", 0x9999, None), Some(ID), true),
            Eligibility::SerialMatchesNeither
        );
        assert_eq!(
            assess(&b, &drive("NTFS", new, None), Some(ID), true),
            Eligibility::FileSystemDiffers
        );
        assert_eq!(
            assess(&b, &drive("exFAT", new, None), Some("other"), true),
            Eligibility::VolumeDiffers
        );
        assert_eq!(
            assess(&b, &drive("exFAT", new, None), None, true),
            Eligibility::VolumeDiffers
        );
        assert_eq!(
            assess(&b, &drive("exFAT", new, None), Some(ID), false),
            Eligibility::NeedAdmin
        );
        let prot = Some(crate::core::vsn::ProtectReason::SystemVolume);
        assert_eq!(
            assess(&b, &drive("exFAT", new, prot), Some(ID), true),
            Eligibility::Protected(crate::core::vsn::ProtectReason::SystemVolume)
        );
    }

    /// Every filesystem: a write failing at ANY point of the restore leaves the disk exactly as it was before
    /// the restore began (all sectors still in the "changed" state), and is reported as restored-by-rollback.
    #[test]
    fn restore_failure_at_every_write_is_rolled_back_for_every_filesystem() {
        for (name, base) in images() {
            let mut probe = base_clone(&base);
            let plan = plan_change(&mut probe, None, 0x0C0FFEE0).unwrap();
            let backup = decode(&encode(&plan, ID, 1)).unwrap();
            for fail_at in 1..=backup.edits.len() {
                let mut d = base_clone(&base);
                change_serial(&mut d, None, 0x0C0FFEE0).unwrap();
                let changed = d.data.clone();
                d.fail_write_at = Some(d.writes + fail_at);
                let err = restore(&mut d, &backup, ID).unwrap_err();
                assert!(
                    matches!(
                        err,
                        RestoreError::Vsn(VsnError::WriteFailed {
                            rollback: RollbackState::Restored,
                            ..
                        })
                    ),
                    "{name} fail_at {fail_at}: {err:?}"
                );
                assert_eq!(
                    d.data, changed,
                    "{name} fail_at {fail_at}: must be back in the pre-restore state"
                );
            }
        }
    }

    #[test]
    fn restore_readback_mismatch_and_failed_rollback_are_reported_distinctly() {
        for (name, base) in images() {
            let mut probe = base_clone(&base);
            let plan = plan_change(&mut probe, None, 0x0DDBA11).unwrap();
            let backup = decode(&encode(&plan, ID, 1)).unwrap();
            // Read-back differs after the first restore write: failure, rolled back.
            let mut d = base_clone(&base);
            change_serial(&mut d, None, 0x0DDBA11).unwrap();
            let changed = d.data.clone();
            d.corrupt_on_write = true;
            d.writes = 0;
            let err = restore(&mut d, &backup, ID).unwrap_err();
            assert_eq!(
                err,
                RestoreError::Vsn(VsnError::VerifyFailed {
                    rollback: RollbackState::Restored
                }),
                "{name}"
            );
            assert_eq!(d.data, changed, "{name}");
            // Writes keep failing, including the rollback: reported as rollback failure, never as success.
            let mut d = base_clone(&base);
            change_serial(&mut d, None, 0x0DDBA11).unwrap();
            d.fail_writes_from = Some(d.writes + backup.edits.len().max(1));
            let first = d.fail_writes_from.unwrap();
            if backup.edits.len() >= 1 {
                d.fail_writes_from = Some(d.writes + 1);
            }
            let _ = first;
            let err = restore(&mut d, &backup, ID).unwrap_err();
            assert!(
                matches!(
                    err,
                    RestoreError::Vsn(VsnError::WriteFailed {
                        rollback: RollbackState::Failed,
                        ..
                    })
                ),
                "{name}: {err:?}"
            );
        }
    }

    #[test]
    fn restore_never_writes_when_any_precondition_fails() {
        for (name, base) in images() {
            let mut probe = base_clone(&base);
            let plan = plan_change(&mut probe, None, 0x0A55A55A).unwrap();
            let backup = decode(&encode(&plan, ID, 1)).unwrap();
            let mut d = base_clone(&base);
            change_serial(&mut d, None, 0x0A55A55A).unwrap();
            // Another program changes one sector the restore would touch.
            let victim = backup.edits[0].offset as usize;
            d.data[victim + 0x10] ^= 0x5A;
            let before = d.data.clone();
            let writes = d.writes;
            assert_eq!(
                restore(&mut d, &backup, ID).unwrap_err(),
                RestoreError::NotOurState,
                "{name}"
            );
            assert_eq!((d.data == before, d.writes), (true, writes), "{name}");
        }
    }

    fn base_clone(d: &MemDisk) -> MemDisk {
        let mut c = MemDisk::new(d.sector, d.data.len() / d.sector);
        c.data = d.data.clone();
        c
    }

    // ---- scan_dir
    fn scan_plan(fs: FsType, old: u32, new: u32) -> crate::core::vsn::Plan {
        use crate::core::vsn::{Edit, Plan};
        let mut original = vec![0u8; 512];
        original[0x48..0x4C].copy_from_slice(&old.to_le_bytes());
        let mut modified = original.clone();
        modified[0x48..0x4C].copy_from_slice(&new.to_le_bytes());
        Plan { fs, old_serial: old, new_serial: new, bytes_per_sector: 512, device_sector: 512, total_sectors: 2000, volume_len: 512 * 4000, edits: vec![Edit { offset: 0, original, modified }], backup_included: true }
    }
    fn scan_tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("vsnbak_scan_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn scan_missing_or_empty_folder_is_empty() {
        let none = std::env::temp_dir().join("vsnbak_scan_does_not_exist_xyz");
        assert_eq!(scan_dir(&none, "V1"), Scan::default());
        let d = scan_tmp("empty");
        assert_eq!(scan_dir(&d, "V1"), Scan::default());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn scan_filters_by_volume_sorts_and_counts_bad_files() {
        let d = scan_tmp("mix");
        let w = |name: &str, vol: &str, old: u32, new: u32, t: u64| {
            std::fs::write(d.join(name), encode(&scan_plan(FsType::Ntfs, old, new), vol, t)).unwrap();
        };
        w("a_old.vsnbak", "V1", 0x1111_1111, 0x2222_2222, 100);
        w("b_new.VSNBAK", "V1", 0x2222_2222, 0x3333_3333, 300); // extension case-insensitive
        w("c_other.vsnbak", "V2", 0x1, 0x2, 200);
        std::fs::write(d.join("d_junk.vsnbak"), b"not a backup").unwrap();
        // flipped byte -> checksum failure
        let mut bad = encode(&scan_plan(FsType::Ntfs, 5, 6), "V1", 50);
        let n = bad.len();
        bad[n / 2] ^= 0xFF;
        std::fs::write(d.join("e_corrupt.vsnbak"), bad).unwrap();
        std::fs::write(d.join("notes.txt"), b"ignore me").unwrap();
        // named like it belongs to V1 but is really V2: judged by content, not name
        w("vsnbak_V1_fake.vsnbak", "V2", 7, 8, 400);

        let s = scan_dir(&d, "V1");
        let times: Vec<u64> = s.matches.iter().map(|f| f.backup.meta.created_unix).collect();
        assert_eq!(times, vec![300, 100], "newest first, only V1");
        assert_eq!(s.unreadable, 2, "junk + corrupt");
        assert_eq!(s.other_volumes, 2);
        // the current serial is not a filter: both backups listed although the disk has a third serial
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn scan_listing_does_not_decide_eligibility() {
        use crate::core::vsn::DriveInfo;
        let d = scan_tmp("elig");
        std::fs::write(d.join("x.vsnbak"), encode(&scan_plan(FsType::Ntfs, 0xAAAA_0001, 0xBBBB_0002), "V1", 10)).unwrap();
        let s = scan_dir(&d, "V1");
        assert_eq!(s.matches.len(), 1);
        let mk = |serial: u32| DriveInfo { letter: 'M', label: String::new(), serial, filesystem: "NTFS".into(), protected: None };
        let b = &s.matches[0].backup;
        assert_eq!(assess(b, &mk(0xBBBB_0002), Some("V1"), true), Eligibility::Ready);
        assert_eq!(assess(b, &mk(0xAAAA_0001), Some("V1"), true), Eligibility::AlreadyOriginal);
        assert_eq!(assess(b, &mk(0x1234_5678), Some("V1"), true), Eligibility::SerialMatchesNeither);
        assert_eq!(assess(b, &mk(0xBBBB_0002), Some("V9"), true), Eligibility::VolumeDiffers);
        assert_eq!(assess(b, &mk(0xBBBB_0002), Some("V1"), false), Eligibility::NeedAdmin);
        let _ = std::fs::remove_dir_all(&d);
    }
}
