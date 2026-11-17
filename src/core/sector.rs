//! Pure (no I/O) boot-sector parsing, validation and patching.
//!
//! Layouts follow Microsoft's published FAT specification (fatgen103) and the exFAT specification.
//! NTFS is not formally specified by Microsoft; its boot-sector fields below are the widely documented ones.

use super::vsn::VsnError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsType {
    Ntfs,
    Fat32,
    Fat16,
    ExFat,
}

impl FsType {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_uppercase().as_str() {
            "NTFS" => Some(Self::Ntfs),
            "FAT32" => Some(Self::Fat32),
            "FAT" | "FAT16" => Some(Self::Fat16),
            "EXFAT" => Some(Self::ExFat),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Ntfs => "NTFS",
            Self::Fat32 => "FAT32",
            Self::Fat16 => "FAT16",
            Self::ExFat => "exFAT",
        }
    }
}

pub const SUPPORTED_SECTOR_SIZES: [usize; 4] = [512, 1024, 2048, 4096];
/// Largest logical sector size handled; the first read of a volume always covers this many bytes.
pub const MAX_SECTOR: usize = 4096;
pub const EXFAT_REGION_SECTORS: usize = 12; // 11 checksummed sectors + 1 checksum sector

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootInfo {
    pub fs: FsType,
    pub bytes_per_sector: usize,
    /// Byte offset of the 32-bit volume serial inside the boot sector.
    pub serial_offset: usize,
    /// For NTFS this is the low dword of the 64-bit on-disk serial.
    pub serial: u32,
    pub total_sectors: u64,
    /// FAT32 only: sector index of the backup boot sector (BPB_BkBootSec).
    pub backup_boot_sector: Option<u32>,
}

fn u16_at(s: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([s[o], s[o + 1]])
}
fn u32_at(s: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]])
}
fn u64_at(s: &[u8], o: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&s[o..o + 8]);
    u64::from_le_bytes(b)
}
fn bad(why: &'static str) -> VsnError {
    VsnError::InvalidBootSector(why)
}

fn check_bps(bps: usize) -> Result<usize, VsnError> {
    if SUPPORTED_SECTOR_SIZES.contains(&bps) {
        Ok(bps)
    } else {
        Err(VsnError::UnsupportedSectorSize(bps))
    }
}

/// Validates a volume boot record and reports where its serial lives.
/// `s` must hold at least the first `MAX_SECTOR` bytes of the volume (or the whole boot sector).
pub fn parse_boot_sector(s: &[u8]) -> Result<BootInfo, VsnError> {
    if s.len() < 512 {
        return Err(bad("boot sector shorter than 512 bytes"));
    }
    if &s[3..11] == b"EXFAT   " {
        if s[11..64].iter().any(|b| *b != 0) {
            return Err(bad("exFAT reserved area is not zero"));
        }
        let shift = s[0x6C];
        if !(9..=12).contains(&shift) {
            return Err(VsnError::UnsupportedSectorSize(
                1usize << u32::from(shift).min(24),
            ));
        }
        let bps = check_bps(1usize << shift)?;
        if s.len() < bps {
            return Err(bad("exFAT boot sector truncated"));
        }
        if s[bps - 2] != 0x55 || s[bps - 1] != 0xAA {
            return Err(bad("missing 0x55AA boot signature"));
        }
        if s[0x69] != 1 {
            return Err(bad("unsupported exFAT revision"));
        }
        if u32::from(s[0x6C]) + u32::from(s[0x6D]) > 25 {
            return Err(bad("exFAT cluster size out of range"));
        }
        if !matches!(s[0x6E], 1 | 2) {
            return Err(bad("exFAT FAT count out of range"));
        }
        let total = u64_at(s, 0x48);
        if total < EXFAT_REGION_SECTORS as u64 * 2 {
            return Err(bad("exFAT volume too small"));
        }
        return Ok(BootInfo {
            fs: FsType::ExFat,
            bytes_per_sector: bps,
            serial_offset: 0x64,
            serial: u32_at(s, 0x64),
            total_sectors: total,
            backup_boot_sector: None,
        });
    }
    if s[510] != 0x55 || s[511] != 0xAA {
        return Err(bad("missing 0x55AA boot signature"));
    }
    if &s[3..11] == b"NTFS    " {
        let bps = check_bps(usize::from(u16_at(s, 0x0B)))?;
        if s[0x0D] == 0 {
            return Err(bad("NTFS sectors-per-cluster is zero"));
        }
        if s[0x0E..0x11].iter().any(|b| *b != 0) {
            return Err(bad("NTFS reserved BPB fields are not zero"));
        }
        let total = u64_at(s, 0x28);
        if total == 0 {
            return Err(bad("NTFS total sector count is zero"));
        }
        return Ok(BootInfo {
            fs: FsType::Ntfs,
            bytes_per_sector: bps,
            serial_offset: 0x48,
            serial: u32_at(s, 0x48),
            total_sectors: total,
            backup_boot_sector: None,
        });
    }
    let bps_raw = usize::from(u16_at(s, 0x0B));
    let reserved = u16_at(s, 0x0E);
    let total16 = u64::from(u16_at(s, 0x13));
    let total = if total16 != 0 {
        total16
    } else {
        u64::from(u32_at(s, 0x20))
    };
    let common = |s: &[u8]| -> Result<usize, VsnError> {
        let bps = check_bps(bps_raw)?;
        if s[0x0D] == 0 || !s[0x0D].is_power_of_two() {
            return Err(bad("FAT sectors-per-cluster invalid"));
        }
        if reserved == 0 {
            return Err(bad("FAT reserved sector count is zero"));
        }
        if s[0x10] == 0 {
            return Err(bad("FAT count is zero"));
        }
        if total == 0 {
            return Err(bad("FAT total sector count is zero"));
        }
        Ok(bps)
    };
    if &s[0x52..0x5A] == b"FAT32   " {
        let bps = common(s)?;
        if u16_at(s, 0x11) != 0 || u16_at(s, 0x16) != 0 {
            return Err(bad("FAT32 root entry/FAT16 size fields must be zero"));
        }
        if u32_at(s, 0x24) == 0 {
            return Err(bad("FAT32 FAT size is zero"));
        }
        if s[0x42] != 0x29 {
            return Err(bad("FAT32 extended boot signature missing"));
        }
        let bk = u16_at(s, 0x32);
        // 0 / 0xFFFF mean "no backup"; any other value must point inside the reserved area.
        let backup = match bk {
            0 | 0xFFFF => None,
            b if b < reserved => Some(u32::from(b)),
            _ => return Err(bad("FAT32 backup boot sector index out of range")),
        };
        return Ok(BootInfo {
            fs: FsType::Fat32,
            bytes_per_sector: bps,
            serial_offset: 0x43,
            serial: u32_at(s, 0x43),
            total_sectors: total,
            backup_boot_sector: backup,
        });
    }
    if &s[0x36..0x3E] == b"FAT16   " || &s[0x36..0x3E] == b"FAT     " {
        let bps = common(s)?;
        if u16_at(s, 0x11) == 0 || u16_at(s, 0x16) == 0 {
            return Err(bad("FAT16 root entry count/FAT size is zero"));
        }
        if s[0x26] != 0x29 {
            return Err(bad("FAT16 extended boot signature missing"));
        }
        return Ok(BootInfo {
            fs: FsType::Fat16,
            bytes_per_sector: bps,
            serial_offset: 0x27,
            serial: u32_at(s, 0x27),
            total_sectors: total,
            backup_boot_sector: None,
        });
    }
    Err(VsnError::UnknownFileSystem)
}

/// Writes `serial` into a sector that `parse_boot_sector` accepted (only the 4 serial bytes change;
/// for NTFS the high dword of the 64-bit serial is preserved).
pub fn patch_serial(sector: &mut [u8], info: &BootInfo, serial: u32) {
    sector[info.serial_offset..info.serial_offset + 4].copy_from_slice(&serial.to_le_bytes());
}

/// exFAT boot checksum over sectors 0..=10 of one region (`region.len() == 11 * bps`).
/// VolumeFlags (0x6A, 0x6B) and PercentInUse (0x70) are excluded per the specification.
pub fn exfat_checksum(region: &[u8]) -> u32 {
    let mut sum = 0u32;
    for (i, b) in region.iter().enumerate() {
        if matches!(i, 0x6A | 0x6B | 0x70) {
            continue;
        }
        sum = sum.rotate_right(1).wrapping_add(u32::from(*b));
    }
    sum
}

pub fn fill_checksum_sector(sector: &mut [u8], checksum: u32) {
    for chunk in sector.chunks_exact_mut(4) {
        chunk.copy_from_slice(&checksum.to_le_bytes());
    }
}

pub fn checksum_sector_matches(sector: &[u8], checksum: u32) -> bool {
    sector
        .chunks_exact(4)
        .all(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) == checksum)
}

#[cfg(test)]
pub mod testutil {
    use super::*;
    pub fn ntfs(bps: usize, total: u64) -> Vec<u8> {
        let mut s = vec![0u8; MAX_SECTOR];
        s[3..11].copy_from_slice(b"NTFS    ");
        s[0x0B..0x0D].copy_from_slice(&(bps as u16).to_le_bytes());
        s[0x0D] = 8;
        s[0x28..0x30].copy_from_slice(&total.to_le_bytes());
        s[0x48..0x50].copy_from_slice(&0x1122334455667788u64.to_le_bytes());
        s[510] = 0x55;
        s[511] = 0xAA;
        s
    }
    pub fn fat32(bps: usize, total: u32, backup: u16) -> Vec<u8> {
        let mut s = vec![0u8; MAX_SECTOR];
        s[0x0B..0x0D].copy_from_slice(&(bps as u16).to_le_bytes());
        s[0x0D] = 8;
        s[0x0E..0x10].copy_from_slice(&32u16.to_le_bytes());
        s[0x10] = 2;
        s[0x20..0x24].copy_from_slice(&total.to_le_bytes());
        s[0x24..0x28].copy_from_slice(&1000u32.to_le_bytes());
        s[0x32..0x34].copy_from_slice(&backup.to_le_bytes());
        s[0x42] = 0x29;
        s[0x43..0x47].copy_from_slice(&0xCAFEBABEu32.to_le_bytes());
        s[0x52..0x5A].copy_from_slice(b"FAT32   ");
        s[510] = 0x55;
        s[511] = 0xAA;
        s
    }
    pub fn fat16(total: u16) -> Vec<u8> {
        let mut s = vec![0u8; MAX_SECTOR];
        s[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
        s[0x0D] = 4;
        s[0x0E..0x10].copy_from_slice(&1u16.to_le_bytes());
        s[0x10] = 2;
        s[0x11..0x13].copy_from_slice(&512u16.to_le_bytes());
        s[0x13..0x15].copy_from_slice(&total.to_le_bytes());
        s[0x16..0x18].copy_from_slice(&64u16.to_le_bytes());
        s[0x26] = 0x29;
        s[0x27..0x2B].copy_from_slice(&0x0BADF00Du32.to_le_bytes());
        s[0x36..0x3E].copy_from_slice(b"FAT16   ");
        s[510] = 0x55;
        s[511] = 0xAA;
        s
    }
    pub fn exfat_boot(bps: usize, total: u64) -> Vec<u8> {
        let mut s = vec![0u8; MAX_SECTOR];
        s[3..11].copy_from_slice(b"EXFAT   ");
        s[0x48..0x50].copy_from_slice(&total.to_le_bytes());
        s[0x64..0x68].copy_from_slice(&0xDEADBEEFu32.to_le_bytes());
        s[0x68] = 0;
        s[0x69] = 1;
        s[0x6C] = bps.trailing_zeros() as u8;
        s[0x6D] = 3;
        s[0x6E] = 1;
        s[0x6A] = 0x02;
        s[0x70] = 17; // volatile fields excluded from the checksum
        s[bps - 2] = 0x55;
        s[bps - 1] = 0xAA;
        s
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;

    #[test]
    fn recognises_each_filesystem() {
        let n = parse_boot_sector(&ntfs(512, 1000)).unwrap();
        assert_eq!(
            (n.fs, n.serial_offset, n.serial),
            (FsType::Ntfs, 0x48, 0x55667788)
        );
        let f = parse_boot_sector(&fat32(512, 100000, 6)).unwrap();
        assert_eq!(
            (f.fs, f.serial_offset, f.backup_boot_sector),
            (FsType::Fat32, 0x43, Some(6))
        );
        let s = parse_boot_sector(&fat16(40000)).unwrap();
        assert_eq!(
            (s.fs, s.serial_offset, s.serial),
            (FsType::Fat16, 0x27, 0x0BADF00D)
        );
        let e = parse_boot_sector(&exfat_boot(4096, 1 << 20)).unwrap();
        assert_eq!(
            (e.fs, e.bytes_per_sector, e.serial_offset),
            (FsType::ExFat, 4096, 0x64)
        );
    }
    #[test]
    fn rejects_damaged_or_unknown() {
        assert!(matches!(
            parse_boot_sector(&vec![0u8; 4096]),
            Err(VsnError::InvalidBootSector(_))
        ));
        let mut s = vec![0u8; 4096];
        s[510] = 0x55;
        s[511] = 0xAA;
        assert_eq!(parse_boot_sector(&s), Err(VsnError::UnknownFileSystem));
        let mut s = ntfs(512, 1000);
        s[511] = 0;
        assert!(matches!(
            parse_boot_sector(&s),
            Err(VsnError::InvalidBootSector(_))
        ));
        let mut s = ntfs(512, 1000);
        s[0x0D] = 0;
        assert!(matches!(
            parse_boot_sector(&s),
            Err(VsnError::InvalidBootSector(_))
        ));
        let mut s = fat32(512, 100, 6);
        s[0x16] = 1;
        assert!(matches!(
            parse_boot_sector(&s),
            Err(VsnError::InvalidBootSector(_))
        ));
        let mut s = fat16(100);
        s[0x26] = 0;
        assert!(matches!(
            parse_boot_sector(&s),
            Err(VsnError::InvalidBootSector(_))
        ));
        let mut s = exfat_boot(512, 1000);
        s[20] = 1;
        assert!(matches!(
            parse_boot_sector(&s),
            Err(VsnError::InvalidBootSector(_))
        ));
        assert!(matches!(
            parse_boot_sector(&ntfs(512, 1000)[..100]),
            Err(VsnError::InvalidBootSector(_))
        ));
    }
    #[test]
    fn unsupported_sector_sizes_are_refused() {
        let mut s = ntfs(512, 1000);
        s[0x0B..0x0D].copy_from_slice(&768u16.to_le_bytes());
        assert_eq!(
            parse_boot_sector(&s),
            Err(VsnError::UnsupportedSectorSize(768))
        );
        let mut s = exfat_boot(512, 1000);
        s[0x6C] = 13;
        assert!(matches!(
            parse_boot_sector(&s),
            Err(VsnError::UnsupportedSectorSize(_))
        ));
    }
    #[test]
    fn ntfs_patch_keeps_high_dword() {
        let mut s = ntfs(512, 1000);
        let info = parse_boot_sector(&s).unwrap();
        patch_serial(&mut s, &info, 0x12345678);
        assert_eq!(
            &s[0x48..0x50],
            &[0x78, 0x56, 0x34, 0x12, 0x44, 0x33, 0x22, 0x11]
        );
    }
    #[test]
    fn exfat_checksum_skips_volatile_fields_and_repeats() {
        let bps = 512;
        let mut region = vec![0u8; 11 * bps];
        let initial = exfat_checksum(&region);
        region[0x6A] = 1;
        region[0x6B] = 2;
        region[0x70] = 3;
        assert_eq!(exfat_checksum(&region), initial);
        region[0] = 1;
        assert_ne!(exfat_checksum(&region), initial);
        let mut sector = vec![0u8; bps];
        fill_checksum_sector(&mut sector, 0x12345678);
        assert!(checksum_sector_matches(&sector, 0x12345678));
        sector[100] ^= 1;
        assert!(!checksum_sector_matches(&sector, 0x12345678));
    }
    #[test]
    fn fs_name_mapping() {
        assert_eq!(FsType::from_name("exFAT"), Some(FsType::ExFat));
        assert_eq!(FsType::from_name("FAT"), Some(FsType::Fat16));
        assert_eq!(FsType::from_name("FAT12"), None);
        assert_eq!(FsType::from_name("ReFS"), None);
    }
}
