use super::backup;
use super::sector::FsType;
use super::vsn::{self, BlockIo, DriveInfo, ProtectReason, SerialReport, VsnError};
use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt, ptr};

type Handle = isize;
const INVALID_HANDLE_VALUE: Handle = -1;
const GENERIC_READ: u32 = 0x80000000;
const GENERIC_WRITE: u32 = 0x40000000;
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_WRITE: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const INVALID_FILE_ATTRIBUTES: u32 = 0xFFFF_FFFF;
const FSCTL_LOCK_VOLUME: u32 = 0x00090018;
const FSCTL_UNLOCK_VOLUME: u32 = 0x0009001C;
const FSCTL_ALLOW_EXTENDED_DASD_IO: u32 = 0x00090083;
const IOCTL_DISK_GET_DRIVE_GEOMETRY: u32 = 0x00070000;
const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007405C;
const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;

#[repr(C)]
#[derive(Default)]
struct DiskGeometry {
    cylinders: i64,
    media_type: u32,
    tracks_per_cylinder: u32,
    sectors_per_track: u32,
    bytes_per_sector: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeInformationW(
        root: *const u16,
        label: *mut u16,
        label_len: u32,
        serial: *mut u32,
        max_component: *mut u32,
        flags: *mut u32,
        fs: *mut u16,
        fs_len: u32,
    ) -> i32;
    fn SetVolumeLabelW(root: *const u16, label: *const u16) -> i32;
    fn GetVolumeNameForVolumeMountPointW(mount_point: *const u16, name: *mut u16, len: u32) -> i32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *const std::ffi::c_void,
        creation: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn DeviceIoControl(
        handle: Handle,
        code: u32,
        input: *const std::ffi::c_void,
        input_len: u32,
        output: *mut std::ffi::c_void,
        output_len: u32,
        returned: *mut u32,
        overlapped: *mut std::ffi::c_void,
    ) -> i32;
    fn ReadFile(
        handle: Handle,
        buffer: *mut u8,
        count: u32,
        read: *mut u32,
        overlapped: *mut std::ffi::c_void,
    ) -> i32;
    fn WriteFile(
        handle: Handle,
        buffer: *const u8,
        count: u32,
        written: *mut u32,
        overlapped: *mut std::ffi::c_void,
    ) -> i32;
    fn SetFilePointerEx(handle: Handle, distance: i64, new_position: *mut i64, method: u32) -> i32;
    fn FlushFileBuffers(handle: Handle) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}
fn from_wide(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|v| *v == 0).unwrap_or(buf.len())])
}
fn root(letter: char) -> Vec<u16> {
    wide(&format!("{}:\\", letter.to_ascii_uppercase()))
}
fn path_exists(path: &str) -> bool {
    unsafe { GetFileAttributesW(wide(path).as_ptr()) != INVALID_FILE_ATTRIBUTES }
}

/// Volumes that must never have their boot sector rewritten from this tool.
pub fn protection(letter: char) -> Option<ProtectReason> {
    let l = letter.to_ascii_uppercase();
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n > 0
        && n < buf.len()
        && from_wide(&buf)
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase())
            == Some(l)
    {
        return Some(ProtectReason::SystemVolume);
    }
    if path_exists(&format!("{l}:\\Windows\\System32")) {
        return Some(ProtectReason::SystemVolume);
    }
    if path_exists(&format!("{l}:\\pagefile.sys")) {
        return Some(ProtectReason::PageFile);
    }
    if path_exists(&format!("{l}:\\hiberfil.sys")) {
        return Some(ProtectReason::Hibernation);
    }
    if path_exists(&format!("{l}:\\swapfile.sys")) {
        return Some(ProtectReason::SwapFile);
    }
    None
}

fn query(letter: char) -> Option<DriveInfo> {
    let path = root(letter);
    let kind = unsafe { GetDriveTypeW(path.as_ptr()) };
    if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
        return None;
    }
    let mut label = [0u16; 261];
    let mut fs = [0u16; 64];
    let mut serial = 0;
    let mut max_component = 0;
    let mut flags = 0;
    let ok = unsafe {
        GetVolumeInformationW(
            path.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            &mut serial,
            &mut max_component,
            &mut flags,
            fs.as_mut_ptr(),
            fs.len() as u32,
        )
    };
    if ok == 0 {
        return None;
    }
    Some(DriveInfo {
        letter: letter.to_ascii_uppercase(),
        filesystem: from_wide(&fs),
        label: from_wide(&label),
        serial,
        protected: protection(letter),
    })
}

pub fn list_drives() -> io::Result<Vec<DriveInfo>> {
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((0..26u8)
        .filter(|n| mask & (1 << n) != 0)
        .filter_map(|n| query((b'A' + n) as char))
        .collect())
}

pub fn set_label(letter: char, label: &str) -> io::Result<()> {
    let path = root(letter);
    let label = wide(label);
    if unsafe { SetVolumeLabelW(path.as_ptr(), label.as_ptr()) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// An exclusively locked volume handle. Dropping it releases the lock and closes the handle, on every path.
struct RawVolume {
    handle: Handle,
    locked: bool,
    sector: usize,
    len: u64,
}

impl Drop for RawVolume {
    fn drop(&mut self) {
        unsafe {
            if self.locked {
                let mut r = 0;
                DeviceIoControl(
                    self.handle,
                    FSCTL_UNLOCK_VOLUME,
                    ptr::null(),
                    0,
                    ptr::null_mut(),
                    0,
                    &mut r,
                    ptr::null_mut(),
                );
            }
            CloseHandle(self.handle);
        }
    }
}

fn ioctl_none(handle: Handle, code: u32) -> io::Result<()> {
    let mut r = 0;
    if unsafe {
        DeviceIoControl(
            handle,
            code,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            &mut r,
            ptr::null_mut(),
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl RawVolume {
    /// Opens `\\.\X:` and takes the volume lock. Never dismounts and never continues without the lock.
    fn open_locked(letter: char) -> Result<Self, VsnError> {
        let device = wide(&format!("\\\\.\\{}:", letter.to_ascii_uppercase()));
        let handle = unsafe {
            CreateFileW(
                device.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                0,
                0,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            let code = io::Error::last_os_error().raw_os_error().unwrap_or(0);
            return Err(match code {
                ERROR_ACCESS_DENIED => VsnError::NeedAdmin,
                ERROR_SHARING_VIOLATION => VsnError::VolumeInUse,
                c => VsnError::OpenFailed(c),
            });
        }
        let mut vol = RawVolume {
            handle,
            locked: false,
            sector: 0,
            len: 0,
        };
        if let Err(e) = ioctl_none(handle, FSCTL_LOCK_VOLUME) {
            let code = e.raw_os_error().unwrap_or(0);
            return Err(match code {
                ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION => VsnError::VolumeInUse,
                c => VsnError::LockFailed(c),
            });
        }
        vol.locked = true;
        // FSCTL_ALLOW_EXTENDED_DASD_IO is deliberately NOT enabled here; see `BlockIo::allow_extended_io`.
        let mut geo = DiskGeometry::default();
        let mut ret = 0;
        if unsafe {
            DeviceIoControl(
                handle,
                IOCTL_DISK_GET_DRIVE_GEOMETRY,
                ptr::null(),
                0,
                &mut geo as *mut _ as *mut _,
                std::mem::size_of::<DiskGeometry>() as u32,
                &mut ret,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(VsnError::io(
                "query sector size",
                &io::Error::last_os_error(),
            ));
        }
        let mut length = 0i64;
        if unsafe {
            DeviceIoControl(
                handle,
                IOCTL_DISK_GET_LENGTH_INFO,
                ptr::null(),
                0,
                &mut length as *mut _ as *mut _,
                8,
                &mut ret,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(VsnError::io(
                "query volume length",
                &io::Error::last_os_error(),
            ));
        }
        vol.sector = geo.bytes_per_sector as usize;
        vol.len = length.max(0) as u64;
        Ok(vol)
    }
    fn seek(&self, offset: u64) -> io::Result<()> {
        if unsafe { SetFilePointerEx(self.handle, offset as i64, ptr::null_mut(), 0) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

impl BlockIo for RawVolume {
    fn device_sector_size(&self) -> usize {
        self.sector
    }
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.seek(offset)?;
        let mut done = 0;
        if unsafe {
            ReadFile(
                self.handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut done,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if done as usize != buf.len() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short read"));
        }
        Ok(())
    }
    fn write_at(&mut self, offset: u64, buf: &[u8]) -> io::Result<()> {
        self.seek(offset)?;
        let mut done = 0;
        if unsafe {
            WriteFile(
                self.handle,
                buf.as_ptr(),
                buf.len() as u32,
                &mut done,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if done as usize != buf.len() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "short write"));
        }
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        if unsafe { FlushFileBuffers(self.handle) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    /// Per Microsoft, this makes the file system skip its own boundary checks for THIS handle (the device
    /// driver still enforces the partition end). It is requested only after a normal read of a required NTFS
    /// backup boot sector failed, while the volume is exclusively locked, and every later offset is one that
    /// the validated plan already contains.
    fn allow_extended_io(&mut self) -> io::Result<()> {
        ioctl_none(self.handle, FSCTL_ALLOW_EXTENDED_DASD_IO)
    }
}

/// The `\\?\Volume{GUID}\` name of a drive letter or directory root; stable identity for backups.
fn volume_guid(path: &str) -> Option<String> {
    let root = wide(path);
    let mut buf = [0u16; 64];
    let ok = unsafe {
        GetVolumeNameForVolumeMountPointW(root.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
    };
    if ok == 0 {
        None
    } else {
        Some(from_wide(&buf))
    }
}

/// Backups live under `%LOCALAPPDATA%` (not the temp folder, which the system may clean) and never on the
/// volume being modified. The file is synced and read back before the caller proceeds.
fn persist_backup(
    letter: char,
    volume_id: &str,
    bytes: &[u8],
    stamp: u64,
    old: u32,
    new: u32,
) -> Result<std::path::PathBuf, VsnError> {
    let fail = |m: String| VsnError::BackupFile(m);
    let base =
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| fail("LOCALAPPDATA is not set".into()))?;
    let dir = std::path::PathBuf::from(base)
        .join("VolumeLabelVsn")
        .join("backups");
    std::fs::create_dir_all(&dir).map_err(|e| fail(e.to_string()))?;
    let dir_root = dir.to_string_lossy().chars().take(3).collect::<String>();
    let dir_is_target = dir_root.chars().next().map_or(false, |c| {
        c.to_ascii_uppercase() == letter.to_ascii_uppercase()
    }) || volume_guid(&dir_root).as_deref() == Some(volume_id);
    if dir_is_target {
        return Err(fail(
            "the backup folder is on the volume being modified".into(),
        ));
    }
    let file = dir.join(format!(
        "vsnbak_{}_{}_{:08X}-to-{:08X}.vsnbak",
        letter.to_ascii_uppercase(),
        stamp,
        old,
        new
    ));
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
            .map_err(|e| fail(e.to_string()))?;
        f.write_all(bytes).map_err(|e| fail(e.to_string()))?;
        f.sync_all().map_err(|e| fail(e.to_string()))?;
    }
    let back = std::fs::read(&file).map_err(|e| fail(e.to_string()))?;
    if back != bytes || backup::decode(&back).is_err() {
        return Err(fail("the saved backup could not be verified".into()));
    }
    Ok(file)
}

/// Rewrites the volume serial in the boot sector(s). Requires elevation and an exclusive volume lock;
/// refuses system/page-file/hibernation volumes. The original sectors are saved to a file before any write.
pub fn set_serial(letter: char, serial: u32) -> Result<SerialReport, VsnError> {
    let info = query(letter).ok_or(VsnError::Io {
        stage: "query volume",
        code: None,
        detail: "drive is not available".into(),
    })?;
    if let Some(reason) = info.protected {
        return Err(VsnError::Protected(reason));
    }
    let expected = FsType::from_name(&info.filesystem).ok_or(VsnError::UnknownFileSystem)?;
    let mut volume = RawVolume::open_locked(letter)?;
    let plan = vsn::plan_change(&mut volume, Some(expected), serial)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let volume_id = volume_guid(&format!("{}:\\", info.letter)).ok_or_else(|| {
        VsnError::BackupFile("the volume's unique name could not be determined".into())
    })?;
    let bytes = backup::encode(&plan, &volume_id, stamp);
    let backup_file = persist_backup(
        info.letter,
        &volume_id,
        &bytes,
        stamp,
        plan.old_serial,
        plan.new_serial,
    )?;
    vsn::apply_plan(&mut volume, &plan)?;
    Ok(SerialReport {
        fs: plan.fs,
        old_serial: plan.old_serial,
        new_serial: plan.new_serial,
        backup_boot_updated: plan.backup_included,
        backup_file,
    })
}

/// The `\?\Volume{GUID}\` identity of a drive letter, as stored in backups.
pub fn volume_id_of(letter: char) -> Option<String> {
    volume_guid(&format!("{}:\\", letter.to_ascii_uppercase()))
}

/// Puts the original boot sectors from `backup` back onto drive `letter`.
///
/// The same safety rules as `set_serial` apply: protected volumes are refused, the volume must be locked
/// exclusively (no dismount, no continuing without the lock), and `backup::restore` then re-reads the sectors
/// under the lock and writes only sectors that still hold exactly what this tool wrote, verifying afterwards.
pub fn restore_backup(
    letter: char,
    backup: &backup::Backup,
) -> Result<backup::RestoreOutcome, backup::RestoreError> {
    use backup::RestoreError;
    let info = query(letter).ok_or(RestoreError::Vsn(VsnError::Io {
        stage: "query volume",
        code: None,
        detail: "drive is not available".into(),
    }))?;
    if let Some(reason) = info.protected {
        return Err(RestoreError::Vsn(VsnError::Protected(reason)));
    }
    if FsType::from_name(&info.filesystem) != Some(backup.meta.fs) {
        return Err(RestoreError::WrongVolume("file system differs"));
    }
    let id =
        volume_id_of(letter).ok_or(RestoreError::WrongVolume("volume identity unavailable"))?;
    let mut volume = RawVolume::open_locked(letter).map_err(RestoreError::Vsn)?;
    backup::restore(&mut volume, backup, &id)
}
