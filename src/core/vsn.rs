//! Volume serial change planning and application over an abstract block device.
//!
//! Nothing here touches a real disk: callers provide a `BlockIo`. Multi-sector writes are NOT atomic;
//! the strategy is (1) validate everything first, (2) keep the original bytes of every sector that will
//! change, (3) write backup copies before the primary copy so the primary stays valid for as long as
//! possible, (4) read everything back, and (5) on any failure try to restore the original bytes.

use super::sector::{
    self, BootInfo, FsType, EXFAT_REGION_SECTORS, MAX_SECTOR, SUPPORTED_SECTOR_SIZES,
};
use std::{io, path::PathBuf};

#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub letter: char,
    pub filesystem: String,
    pub label: String,
    pub serial: u32,
    pub protected: Option<ProtectReason>,
}

#[derive(Clone, Debug)]
pub struct SerialReport {
    pub fs: FsType,
    pub old_serial: u32,
    pub new_serial: u32,
    pub backup_boot_updated: bool,
    pub backup_file: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtectReason {
    SystemVolume,
    PageFile,
    Hibernation,
    SwapFile,
}

/// What state the volume is in after a failed write.
/// Failures raised while planning (before any write is issued) never carry a `RollbackState`:
/// their messages state that nothing was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollbackState {
    /// Writes were attempted, the original sectors were written back and read back identical.
    Restored,
    /// Writes were attempted and the original sectors could NOT be restored/verified.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VsnError {
    NeedAdmin,
    /// Another process holds files open on the volume, so it cannot be locked.
    VolumeInUse,
    LockFailed(i32),
    OpenFailed(i32),
    WriteProtected,
    Protected(ProtectReason),
    UnsupportedSectorSize(usize),
    UnknownFileSystem,
    FsMismatch {
        expected: FsType,
        found: FsType,
    },
    InvalidBootSector(&'static str),
    /// An exFAT boot region failed its own checksum before any change; the volume is left untouched.
    ExFatChecksum {
        backup_region: bool,
    },
    /// A backup boot sector this filesystem requires cannot be located or read; nothing was written.
    BackupUnavailable(&'static str),
    /// A backup boot sector exists but does not describe the same volume; nothing was written.
    BackupMismatch(&'static str),
    BackupFile(String),
    Io {
        stage: &'static str,
        code: Option<i32>,
        detail: String,
    },
    WriteFailed {
        code: Option<i32>,
        detail: String,
        rollback: RollbackState,
    },
    VerifyFailed {
        rollback: RollbackState,
    },
}

impl VsnError {
    pub fn io(stage: &'static str, e: &io::Error) -> Self {
        match e.raw_os_error() {
            Some(19) => Self::WriteProtected,
            code => Self::Io {
                stage,
                code,
                detail: e.to_string(),
            },
        }
    }
}

pub trait BlockIo {
    /// Logical sector size reported by the device (I/O alignment unit).
    fn device_sector_size(&self) -> usize;
    /// Number of bytes reachable on the device (the partition/volume length).
    fn len(&self) -> u64;
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
    fn write_at(&mut self, offset: u64, buf: &[u8]) -> io::Result<()>;
    fn flush(&mut self) -> io::Result<()>;
    /// Lifts the filesystem's own size boundary for this handle (Windows: `FSCTL_ALLOW_EXTENDED_DASD_IO`).
    /// Only called lazily, when a required backup boot sector lies past the filesystem's reported size.
    fn allow_extended_io(&mut self) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "extended I/O not available",
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub offset: u64,
    pub original: Vec<u8>,
    pub modified: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub fs: FsType,
    pub old_serial: u32,
    pub new_serial: u32,
    pub bytes_per_sector: usize,
    pub device_sector: usize,
    pub total_sectors: u64,
    pub volume_len: u64,
    /// Ordered so backup copies are written before the primary copy.
    pub edits: Vec<Edit>,
    /// Whether the filesystem's backup boot sector(s) are included.
    pub backup_included: bool,
}

fn read_vec<I: BlockIo>(
    io: &mut I,
    offset: u64,
    len: usize,
    stage: &'static str,
) -> Result<Vec<u8>, VsnError> {
    let mut v = vec![0u8; len];
    io.read_at(offset, &mut v)
        .map_err(|e| VsnError::io(stage, &e))?;
    Ok(v)
}

/// Reads and validates the volume, then builds the exact set of sector edits. Writes nothing.
/// Every sector that must change (including required backup boot sectors) has been read, range-checked
/// and structurally validated before this returns `Ok`; any doubt is an error.
pub fn plan_change<I: BlockIo>(
    io: &mut I,
    expected: Option<FsType>,
    new_serial: u32,
) -> Result<Plan, VsnError> {
    let dev = io.device_sector_size();
    if !SUPPORTED_SECTOR_SIZES.contains(&dev) {
        return Err(VsnError::UnsupportedSectorSize(dev));
    }
    let head = read_vec(io, 0, MAX_SECTOR, "read boot sector")?;
    let info = sector::parse_boot_sector(&head)?;
    if let Some(exp) = expected {
        if exp != info.fs {
            return Err(VsnError::FsMismatch {
                expected: exp,
                found: info.fs,
            });
        }
    }
    let bps = info.bytes_per_sector;
    // The filesystem sector must be a whole number of device sectors, otherwise I/O would be misaligned.
    if bps % dev != 0 {
        return Err(VsnError::UnsupportedSectorSize(bps));
    }
    let mut edits = Vec::new();
    let mut backup_included = false;
    match info.fs {
        FsType::ExFat => {
            plan_exfat(io, &info, new_serial, &mut edits)?;
            backup_included = true;
        }
        _ => {
            if let Some(off) = backup_location(io, &info)? {
                edits.push(plan_backup_copy(io, &info, off, new_serial)?);
                backup_included = true;
            }
            let original = head[..bps].to_vec();
            let mut modified = original.clone();
            sector::patch_serial(&mut modified, &info, new_serial);
            edits.push(Edit {
                offset: 0,
                original,
                modified,
            });
        }
    }
    Ok(Plan {
        fs: info.fs,
        old_serial: info.serial,
        new_serial,
        bytes_per_sector: bps,
        device_sector: dev,
        total_sectors: info.total_sectors,
        volume_len: io.len(),
        edits,
        backup_included,
    })
}

/// Where the backup boot sector that this filesystem keeps lives, if it has one.
/// `Ok(None)` only when the filesystem genuinely has none (FAT16, or FAT32 with BPB_BkBootSec = 0/0xFFFF).
fn backup_location<I: BlockIo>(io: &I, info: &BootInfo) -> Result<Option<u64>, VsnError> {
    let bps = info.bytes_per_sector as u64;
    let (off, what) = match info.fs {
        FsType::Fat32 => match info.backup_boot_sector {
            None => return Ok(None),
            Some(b) => (
                u64::from(b) * bps,
                "FAT32 backup boot sector lies outside the volume",
            ),
        },
        // NTFS keeps its backup boot sector in the very last sector of the volume (index = total sectors).
        FsType::Ntfs => (
            info.total_sectors.saturating_mul(bps),
            "NTFS backup boot sector lies outside the volume",
        ),
        _ => return Ok(None),
    };
    match off.checked_add(bps) {
        Some(end) if off != 0 && end <= io.len() => Ok(Some(off)),
        _ => Err(VsnError::BackupUnavailable(what)),
    }
}

/// Reads the required backup boot sector. For NTFS the sector sits past the filesystem's own reported size,
/// so if a normal read is refused, extended I/O is enabled for this (exclusively locked) handle and the read
/// retried. Extended I/O is never enabled unless that normal read has already failed.
fn read_backup_sector<I: BlockIo>(
    io: &mut I,
    info: &BootInfo,
    off: u64,
) -> Result<Vec<u8>, VsnError> {
    let bps = info.bytes_per_sector;
    let want = MAX_SECTOR.max(bps).min((io.len() - off) as usize);
    let want = want - want % bps;
    if want < bps {
        return Err(VsnError::BackupUnavailable(
            "backup boot sector is shorter than one sector",
        ));
    }
    let mut buf = vec![0u8; want];
    if io.read_at(off, &mut buf).is_ok() {
        return Ok(buf);
    }
    if info.fs != FsType::Ntfs {
        return Err(VsnError::BackupUnavailable(
            "backup boot sector could not be read",
        ));
    }
    io.allow_extended_io().map_err(|_| {
        VsnError::BackupUnavailable(
            "NTFS backup boot sector is outside the filesystem and extended I/O could not be enabled",
        )
    })?;
    io.read_at(off, &mut buf).map_err(|_| {
        VsnError::BackupUnavailable("NTFS backup boot sector is unreadable even with extended I/O")
    })?;
    Ok(buf)
}

/// The backup must be a valid boot sector of the same filesystem describing the same geometry. Its own old
/// serial does not matter: it is rewritten to match the primary, and the original is kept in the backup file.
fn plan_backup_copy<I: BlockIo>(
    io: &mut I,
    info: &BootInfo,
    off: u64,
    new_serial: u32,
) -> Result<Edit, VsnError> {
    let buf = read_backup_sector(io, info, off)?;
    let other = sector::parse_boot_sector(&buf)
        .map_err(|_| VsnError::BackupMismatch("backup boot sector is not a valid boot sector"))?;
    if other.fs != info.fs
        || other.bytes_per_sector != info.bytes_per_sector
        || other.total_sectors != info.total_sectors
    {
        return Err(VsnError::BackupMismatch(
            "backup boot sector describes a different volume",
        ));
    }
    let bps = info.bytes_per_sector;
    let original = buf[..bps].to_vec();
    let mut modified = original.clone();
    sector::patch_serial(&mut modified, &other, new_serial);
    Ok(Edit {
        offset: off,
        original,
        modified,
    })
}

fn plan_exfat<I: BlockIo>(
    io: &mut I,
    info: &BootInfo,
    new_serial: u32,
    edits: &mut Vec<Edit>,
) -> Result<(), VsnError> {
    let bps = info.bytes_per_sector;
    let region_bytes = EXFAT_REGION_SECTORS * bps;
    if io.len() < (2 * region_bytes) as u64 {
        return Err(VsnError::InvalidBootSector(
            "volume shorter than both exFAT boot regions",
        ));
    }
    let raw = read_vec(io, 0, 2 * region_bytes, "read exFAT boot regions")?;
    let (main, backup) = raw.split_at(region_bytes);
    for (region, is_backup) in [(main, false), (backup, true)] {
        let sum = sector::exfat_checksum(&region[..11 * bps]);
        if !sector::checksum_sector_matches(&region[11 * bps..], sum) {
            return Err(VsnError::ExFatChecksum {
                backup_region: is_backup,
            });
        }
    }
    // Backup region first, so the main region stays valid until the very last step.
    for (region, base, is_backup) in [(backup, region_bytes as u64, true), (main, 0u64, false)] {
        if is_backup {
            let other = sector::parse_boot_sector(&region[..bps]).map_err(|_| {
                VsnError::BackupMismatch("exFAT backup boot sector is not a valid boot sector")
            })?;
            if other.fs != FsType::ExFat
                || other.bytes_per_sector != bps
                || other.total_sectors != info.total_sectors
            {
                return Err(VsnError::BackupMismatch(
                    "exFAT backup boot sector describes a different volume",
                ));
            }
        }
        let mut mod_region = region.to_vec();
        sector::patch_serial(&mut mod_region[..bps], info, new_serial);
        let sum = sector::exfat_checksum(&mod_region[..11 * bps]);
        sector::fill_checksum_sector(&mut mod_region[11 * bps..], sum);
        edits.push(Edit {
            offset: base,
            original: region[..bps].to_vec(),
            modified: mod_region[..bps].to_vec(),
        });
        let cs = 11 * bps;
        edits.push(Edit {
            offset: base + cs as u64,
            original: region[cs..].to_vec(),
            modified: mod_region[cs..].to_vec(),
        });
    }
    Ok(())
}

/// Writes the originals back (newest first), flushes, and reads every sector back to prove it.
fn rollback<I: BlockIo>(io: &mut I, edits: &[Edit]) -> RollbackState {
    let mut ok = true;
    for e in edits.iter().rev() {
        ok &= io.write_at(e.offset, &e.original).is_ok();
    }
    ok &= io.flush().is_ok();
    for e in edits {
        let mut back = vec![0u8; e.original.len()];
        ok &= io.read_at(e.offset, &mut back).is_ok() && back == e.original;
    }
    if ok {
        RollbackState::Restored
    } else {
        RollbackState::Failed
    }
}

/// Writes the plan, flushes, reads every sector back, and restores the originals on any failure.
/// `Ok` is returned only when EVERY planned sector (primary and backups) reads back as planned.
pub fn apply_plan<I: BlockIo>(io: &mut I, plan: &Plan) -> Result<(), VsnError> {
    // Nothing may have changed between planning and writing; otherwise stop before the first write.
    for e in &plan.edits {
        let mut now = vec![0u8; e.original.len()];
        io.read_at(e.offset, &mut now)
            .map_err(|err| VsnError::io("re-read before write", &err))?;
        if now != e.original {
            return Err(VsnError::InvalidBootSector(
                "boot sector changed since it was analysed",
            ));
        }
    }
    for (i, e) in plan.edits.iter().enumerate() {
        if let Err(err) = io.write_at(e.offset, &e.modified) {
            let rb = rollback(io, &plan.edits[..=i]);
            return Err(match VsnError::io("write", &err) {
                VsnError::Io { code, detail, .. } => VsnError::WriteFailed {
                    code,
                    detail,
                    rollback: rb,
                },
                other => other,
            });
        }
    }
    if let Err(err) = io.flush() {
        let rb = rollback(io, &plan.edits);
        return Err(VsnError::WriteFailed {
            code: err.raw_os_error(),
            detail: err.to_string(),
            rollback: rb,
        });
    }
    for e in &plan.edits {
        let mut back = vec![0u8; e.modified.len()];
        if io.read_at(e.offset, &mut back).is_err() || back != e.modified {
            return Err(VsnError::VerifyFailed {
                rollback: rollback(io, &plan.edits),
            });
        }
    }
    Ok(())
}

pub fn change_serial<I: BlockIo>(
    io: &mut I,
    expected: Option<FsType>,
    new_serial: u32,
) -> Result<Plan, VsnError> {
    let plan = plan_change(io, expected, new_serial)?;
    apply_plan(io, &plan)?;
    Ok(plan)
}

/// FAT labels: at most 11 characters and none of the reserved characters; NTFS/exFAT: at most 32.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelError {
    TooLong(usize),
    BadChar(char),
}

pub fn validate_label(fs: Option<FsType>, label: &str) -> Result<(), LabelError> {
    let fat = matches!(fs, Some(FsType::Fat16 | FsType::Fat32));
    let max = if fat { 11 } else { 32 };
    if label.encode_utf16().count() > max {
        return Err(LabelError::TooLong(max));
    }
    if fat {
        if let Some(c) = label
            .chars()
            .find(|c| "*?.,;:/\\|+=<>[]\"".contains(*c) || (*c as u32) < 0x20)
        {
            return Err(LabelError::BadChar(c));
        }
    } else if let Some(c) = label.chars().find(|c| (*c as u32) < 0x20) {
        return Err(LabelError::BadChar(c));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::sector::testutil::*;
    use super::*;

    pub struct MemDisk {
        pub data: Vec<u8>,
        pub sector: usize,
        pub fail_write_at: Option<usize>,
        pub corrupt_on_write: bool,
        pub writes: usize,
        pub fail_writes_from: Option<usize>,
        pub restricted_from: Option<u64>,
        pub extended_ok: bool,
        pub extended_enabled: bool,
        pub extended_calls: usize,
    }
    impl MemDisk {
        pub fn new(sector: usize, sectors: usize) -> Self {
            Self {
                data: vec![0u8; sector * sectors],
                sector,
                fail_write_at: None,
                corrupt_on_write: false,
                writes: 0,
                fail_writes_from: None,
                restricted_from: None,
                extended_ok: false,
                extended_enabled: false,
                extended_calls: 0,
            }
        }
        pub fn put(&mut self, off: usize, bytes: &[u8]) {
            self.data[off..off + bytes.len()].copy_from_slice(bytes);
        }
    }
    impl BlockIo for MemDisk {
        fn device_sector_size(&self) -> usize {
            self.sector
        }
        fn len(&self) -> u64 {
            self.data.len() as u64
        }
        fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<()> {
            assert!(
                off as usize % self.sector == 0 && buf.len() % self.sector == 0,
                "unaligned read"
            );
            let o = off as usize;
            if o + buf.len() > self.data.len() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short read"));
            }
            if let Some(r) = self.restricted_from {
                if !self.extended_enabled && off + buf.len() as u64 > r {
                    return Err(io::Error::new(
                        io::ErrorKind::Other,
                        "beyond filesystem size",
                    ));
                }
            }
            buf.copy_from_slice(&self.data[o..o + buf.len()]);
            Ok(())
        }
        fn write_at(&mut self, off: u64, buf: &[u8]) -> io::Result<()> {
            assert!(
                off as usize % self.sector == 0 && buf.len() % self.sector == 0,
                "unaligned write"
            );
            self.writes += 1;
            if let Some(r) = self.restricted_from {
                if !self.extended_enabled && off + buf.len() as u64 > r {
                    return Err(io::Error::new(
                        io::ErrorKind::Other,
                        "beyond filesystem size",
                    ));
                }
            }
            if self.fail_write_at == Some(self.writes)
                || self.fail_writes_from.map_or(false, |n| self.writes >= n)
            {
                return Err(io::Error::new(io::ErrorKind::Other, "injected"));
            }
            let o = off as usize;
            if o + buf.len() > self.data.len() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short write"));
            }
            self.data[o..o + buf.len()].copy_from_slice(buf);
            if self.corrupt_on_write && self.writes <= 1 {
                self.data[o] ^= 0xFF;
            }
            Ok(())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn allow_extended_io(&mut self) -> io::Result<()> {
            self.extended_calls += 1;
            if self.extended_ok {
                self.extended_enabled = true;
                Ok(())
            } else {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
            }
        }
    }

    pub fn disk_with(sector: usize, boot: &[u8], at: usize) -> MemDisk {
        let mut d = MemDisk::new(sector, 64);
        d.put(at, &boot[..sector]);
        d
    }
    /// Builds a valid exFAT image (both regions with correct checksums) for the given sector size.
    pub fn exfat_disk(bps: usize) -> MemDisk {
        let mut d = MemDisk::new(bps, 64);
        let boot = exfat_boot(bps, 64);
        for base in [0usize, EXFAT_REGION_SECTORS * bps] {
            d.put(base, &boot[..bps]);
            for s in 1..=8 {
                d.data[base + s * bps + 5] = (s as u8) * 3 + (base != 0) as u8;
            } // arbitrary extended boot content
            let sum = sector::exfat_checksum(&d.data[base..base + 11 * bps]);
            let mut cs = vec![0u8; bps];
            sector::fill_checksum_sector(&mut cs, sum);
            d.put(base + 11 * bps, &cs);
        }
        d
    }
    fn exfat_regions_valid(d: &MemDisk, bps: usize, serial: u32) -> bool {
        [0usize, EXFAT_REGION_SECTORS * bps].iter().all(|&base| {
            let sum = sector::exfat_checksum(&d.data[base..base + 11 * bps]);
            sector::checksum_sector_matches(&d.data[base + 11 * bps..base + 12 * bps], sum)
                && d.data[base + 0x64..base + 0x68] == serial.to_le_bytes()
        })
    }

    #[test]
    fn exfat_main_and_backup_both_updated_all_sector_sizes() {
        for bps in [512usize, 1024, 2048, 4096] {
            let mut d = exfat_disk(bps);
            let before = d.data.clone();
            let plan = change_serial(&mut d, Some(FsType::ExFat), 0x12345678).unwrap();
            assert_eq!((plan.old_serial, plan.fs), (0xDEADBEEF, FsType::ExFat));
            assert!(exfat_regions_valid(&d, bps, 0x12345678), "bps {bps}");
            // Only sectors 0, 11, 12, 23 may differ.
            for s in 0..64 {
                let changed = d.data[s * bps..(s + 1) * bps] != before[s * bps..(s + 1) * bps];
                assert_eq!(
                    changed,
                    matches!(s, 0 | 11 | 12 | 23),
                    "sector {s} bps {bps}"
                );
            }
            // Volatile fields untouched.
            assert_eq!((d.data[0x6A], d.data[0x70]), (0x02, 17));
        }
    }
    #[test]
    fn exfat_backup_edits_come_before_main() {
        let mut d = exfat_disk(512);
        let plan = plan_change(&mut d, None, 1).unwrap();
        let offs: Vec<u64> = plan.edits.iter().map(|e| e.offset).collect();
        assert_eq!(offs, vec![12 * 512, 23 * 512, 0, 11 * 512]);
    }
    #[test]
    fn exfat_bad_checksum_refuses_without_writing() {
        for backup in [false, true] {
            let mut d = exfat_disk(512);
            let base = if backup { 12 * 512 } else { 0 };
            d.data[base + 3 * 512 + 9] ^= 1;
            let before = d.data.clone();
            assert_eq!(
                change_serial(&mut d, None, 7).unwrap_err(),
                VsnError::ExFatChecksum {
                    backup_region: backup
                }
            );
            assert_eq!(d.data, before);
            assert_eq!(d.writes, 0);
        }
    }
    #[test]
    fn fat_ntfs_only_touch_boot_sector_and_valid_backups() {
        // FAT16: no backup.
        let mut d = disk_with(512, &fat16(40000), 0);
        let before = d.data.clone();
        let p = change_serial(&mut d, Some(FsType::Fat16), 0xAABBCCDD).unwrap();
        assert!(!p.backup_included);
        assert_eq!(&d.data[0x27..0x2B], &0xAABBCCDDu32.to_le_bytes());
        assert_eq!(d.data[512..], before[512..]);
        // FAT32 with matching backup at sector 6.
        let mut d = disk_with(512, &fat32(512, 60, 6), 0);
        let boot = d.data[..512].to_vec();
        d.put(6 * 512, &boot);
        let p = change_serial(&mut d, None, 0x01020304).unwrap();
        assert!(p.backup_included);
        assert_eq!(&d.data[0x43..0x47], &0x01020304u32.to_le_bytes());
        assert_eq!(
            &d.data[6 * 512 + 0x43..6 * 512 + 0x47],
            &0x01020304u32.to_le_bytes()
        );
        // FAT32 whose backup carries a stale serial: the backup is rewritten too, so both copies agree.
        let mut d = disk_with(512, &fat32(512, 60, 6), 0);
        let mut b = d.data[..512].to_vec();
        b[0x43] ^= 1;
        d.put(6 * 512, &b);
        let p = change_serial(&mut d, None, 9).unwrap();
        assert!(p.backup_included);
        assert_eq!(&d.data[6 * 512 + 0x43..6 * 512 + 0x47], &9u32.to_le_bytes());
        assert_eq!(&d.data[0x43..0x47], &9u32.to_le_bytes());
        // NTFS 4096-byte sectors with a backup in sector `total_sectors` (= 31 here).
        let mut d = disk_with(4096, &ntfs(4096, 31), 0);
        let boot = d.data[..4096].to_vec();
        d.put(31 * 4096, &boot);
        let p = change_serial(&mut d, Some(FsType::Ntfs), 0x0A0B0C0D).unwrap();
        assert!(p.backup_included);
        for off in [0usize, 31 * 4096] {
            assert_eq!(
                &d.data[off + 0x48..off + 0x4C],
                &0x0A0B0C0Du32.to_le_bytes()
            );
            assert_eq!(&d.data[off + 0x4C..off + 0x50], &[0x44, 0x33, 0x22, 0x11]);
            // high dword untouched
        }
    }
    #[test]
    fn refuses_mismatch_unknown_and_bad_sector_sizes() {
        let mut d = disk_with(512, &fat16(100), 0);
        assert_eq!(
            change_serial(&mut d, Some(FsType::Ntfs), 1).unwrap_err(),
            VsnError::FsMismatch {
                expected: FsType::Ntfs,
                found: FsType::Fat16
            }
        );
        let mut d = MemDisk::new(512, 16);
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::InvalidBootSector(_)
        ));
        d.data[510] = 0x55;
        d.data[511] = 0xAA;
        assert_eq!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::UnknownFileSystem
        );
        assert_eq!(d.writes, 0);
        let mut d = MemDisk::new(256, 64);
        assert_eq!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::UnsupportedSectorSize(256)
        );
        // Filesystem declares 512-byte sectors on a 4096-byte device: misaligned, refuse.
        let mut d = disk_with(4096, &ntfs(512, 31), 0);
        assert_eq!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::UnsupportedSectorSize(512)
        );
    }
    #[test]
    fn short_volume_is_an_error_not_a_panic() {
        let mut d = MemDisk::new(512, 4); // 2048 bytes < MAX_SECTOR
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::Io { .. }
        ));
        let mut d = exfat_disk(512);
        d.data.truncate(20 * 512);
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::InvalidBootSector(_) | VsnError::Io { .. }
        ));
    }
    #[test]
    fn write_failure_rolls_back_and_never_reports_success() {
        for fail_at in 1..=4 {
            let mut d = exfat_disk(512);
            let before = d.data.clone();
            d.fail_write_at = Some(fail_at);
            let err = change_serial(&mut d, None, 0x11111111).unwrap_err();
            assert!(
                matches!(
                    err,
                    VsnError::WriteFailed {
                        rollback: RollbackState::Restored,
                        ..
                    }
                ),
                "{err:?}"
            );
            assert_eq!(d.data, before, "fail_at {fail_at}");
        }
    }
    #[test]
    fn verify_failure_is_detected_and_rolled_back() {
        let mut d = exfat_disk(512);
        let before = d.data.clone();
        d.corrupt_on_write = true;
        let err = change_serial(&mut d, None, 0x22222222).unwrap_err();
        assert_eq!(
            err,
            VsnError::VerifyFailed {
                rollback: RollbackState::Restored
            }
        );
        assert_eq!(d.data, before);
    }
    #[test]
    fn plan_has_no_side_effects_and_backup_file_has_originals() {
        let mut d = exfat_disk(512);
        let before = d.data.clone();
        let plan = plan_change(&mut d, None, 5).unwrap();
        assert_eq!(d.data, before);
        assert_eq!(d.writes, 0);
        let bytes = crate::core::backup::encode(&plan, "id", 1);
        assert_eq!(&bytes[..8], b"VSNBAK2\0");
        let decoded = crate::core::backup::decode(&bytes).unwrap();
        assert_eq!(decoded.edits[0].original, plan.edits[0].original);
    }
    #[test]
    fn label_validation() {
        assert_eq!(
            validate_label(Some(FsType::Fat32), "ABCDEFGHIJKL"),
            Err(LabelError::TooLong(11))
        );
        assert_eq!(
            validate_label(Some(FsType::Fat16), "A*B"),
            Err(LabelError::BadChar('*'))
        );
        assert!(validate_label(Some(FsType::Ntfs), "A*B 備份").is_ok());
        assert_eq!(
            validate_label(Some(FsType::Ntfs), &"x".repeat(33)),
            Err(LabelError::TooLong(32))
        );
        assert!(validate_label(Some(FsType::ExFat), "").is_ok());
    }

    fn ntfs_disk(total: u64, backup: Option<&[u8]>) -> MemDisk {
        let mut d = disk_with(4096, &ntfs(4096, total), 0);
        if let Some(b) = backup {
            d.put(total as usize * 4096, b);
        }
        d
    }

    #[test]
    fn ntfs_without_reachable_valid_backup_aborts_before_any_write() {
        // Backup location past the end of the device.
        let mut d = ntfs_disk(100, None);
        let before = d.data.clone();
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::BackupUnavailable(_)
        ));
        assert_eq!((d.writes, d.data == before), (0, true));
        // Backup sector is blank (never written by a formatter).
        let mut d = ntfs_disk(31, None);
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::BackupMismatch(_)
        ));
        assert_eq!(d.writes, 0);
        // Backup describes a different volume.
        let other = ntfs(4096, 30);
        let mut d = ntfs_disk(31, Some(&other));
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::BackupMismatch(_)
        ));
        assert_eq!(d.writes, 0);
    }

    #[test]
    fn ntfs_extended_io_is_lazy_scoped_and_never_forced() {
        let boot = ntfs(4096, 31);
        // Plain reads work: extended I/O is never requested.
        let mut d = ntfs_disk(31, Some(&boot));
        change_serial(&mut d, None, 0x01010101).unwrap();
        assert_eq!(d.extended_calls, 0);
        // The sector is only reachable with extended I/O and Windows grants it: used exactly once.
        let mut d = ntfs_disk(31, Some(&boot));
        d.restricted_from = Some(31 * 4096);
        d.extended_ok = true;
        let p = change_serial(&mut d, None, 0x02020202).unwrap();
        assert!(p.backup_included);
        assert_eq!(d.extended_calls, 1);
        for off in [0usize, 31 * 4096] {
            assert_eq!(
                &d.data[off + 0x48..off + 0x4C],
                &0x02020202u32.to_le_bytes()
            );
        }
        // Windows refuses: the whole operation aborts, the primary sector is NOT updated alone.
        let mut d = ntfs_disk(31, Some(&boot));
        d.restricted_from = Some(31 * 4096);
        d.extended_ok = false;
        let before = d.data.clone();
        assert!(matches!(
            change_serial(&mut d, None, 0x03030303).unwrap_err(),
            VsnError::BackupUnavailable(_)
        ));
        assert_eq!((d.writes, d.extended_calls), (0, 1));
        assert_eq!(d.data, before);
    }

    #[test]
    fn fat32_backup_pointer_is_required_when_present() {
        // Pointer inside reserved area but beyond the device.
        let mut d = MemDisk::new(512, 8);
        d.put(0, &fat32(512, 60, 20)[..512]);
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::BackupUnavailable(_)
        ));
        assert_eq!(d.writes, 0);
        // Pointer targets a blank sector.
        let mut d = disk_with(512, &fat32(512, 60, 6), 0);
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::BackupMismatch(_)
        ));
        assert_eq!(d.writes, 0);
        // Pointer outside the reserved area is a damaged BPB.
        let mut d = disk_with(512, &fat32(512, 60, 40), 0);
        assert!(matches!(
            change_serial(&mut d, None, 1).unwrap_err(),
            VsnError::InvalidBootSector(_)
        ));
        // 0 and 0xFFFF genuinely mean "no backup".
        for bk in [0u16, 0xFFFF] {
            let mut d = disk_with(512, &fat32(512, 60, bk), 0);
            assert!(!change_serial(&mut d, None, 5).unwrap().backup_included);
        }
    }

    #[test]
    fn one_successful_sector_never_makes_a_successful_operation() {
        let boot = ntfs(4096, 31);
        for fail_at in [1usize, 2] {
            let mut d = ntfs_disk(31, Some(&boot));
            let before = d.data.clone();
            d.fail_write_at = Some(fail_at);
            let err = change_serial(&mut d, None, 0x77777777).unwrap_err();
            assert!(
                matches!(
                    err,
                    VsnError::WriteFailed {
                        rollback: RollbackState::Restored,
                        ..
                    }
                ),
                "{err:?}"
            );
            assert_eq!(d.data, before, "primary and backup both back to original");
        }
        // Primary write fails after the backup was written, and restoring also fails: reported as such.
        let mut d = ntfs_disk(31, Some(&boot));
        d.fail_writes_from = Some(2);
        let err = change_serial(&mut d, None, 0x77777777).unwrap_err();
        assert!(
            matches!(
                err,
                VsnError::WriteFailed {
                    rollback: RollbackState::Failed,
                    ..
                }
            ),
            "{err:?}"
        );
        // FAT32 behaves the same way.
        let mut d = disk_with(512, &fat32(512, 60, 6), 0);
        let b = d.data[..512].to_vec();
        d.put(6 * 512, &b);
        let before = d.data.clone();
        d.fail_write_at = Some(2);
        assert!(matches!(
            change_serial(&mut d, None, 3).unwrap_err(),
            VsnError::WriteFailed {
                rollback: RollbackState::Restored,
                ..
            }
        ));
        assert_eq!(d.data, before);
    }

    #[test]
    fn change_between_plan_and_write_is_detected_before_writing() {
        let mut d = exfat_disk(512);
        let plan = plan_change(&mut d, None, 9).unwrap();
        d.data[12 * 512 + 100] ^= 1; // someone else touched the backup region
        let before = d.data.clone();
        assert!(matches!(
            apply_plan(&mut d, &plan).unwrap_err(),
            VsnError::InvalidBootSector(_)
        ));
        assert_eq!((d.writes, d.data == before), (0, true));
    }
}
