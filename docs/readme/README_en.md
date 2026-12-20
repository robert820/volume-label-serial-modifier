<div align="center">

<a href="https://blog.dei3c.com/" target="_blank" rel="noopener noreferrer">
  <img src="https://github.com/user-attachments/assets/2830eb70-512c-4ddb-87ec-5213a6e465b1" alt="DEI 3C | Volume Label & Serial Modifier" width="300" />
</a>

<h1>Volume Label & Serial Modifier</h1>

<p>Safely modify NTFS/FAT32/exFAT volume labels and serial numbers with automatic backup and restore</p>

<p>
  <a href="../../README.md">繁體中文</a> ·
  <a href="README_zh-CN.md">简体中文</a> ·
  <strong>English</strong>
</p>

<p>
  <a href="https://github.com/robert820/volume-label-serial-modifier/releases/latest"><img src="https://img.shields.io/github/v/release/robert820/volume-label-serial-modifier?style=flat-square&label=Release" alt="Release" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows-0078D4?style=flat-square" alt="Platform" />
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--only-blue?style=flat-square" alt="License" /></a>
</p>

</div>

> [!NOTE]
> This software is open-source under **GPL-3.0-only**. See [LICENSE](../../LICENSE) for terms.

| Main | Backup List | Confirm Modify |
| :---: | :---: | :---: |
| <img src="../../images/主畫面.png" alt="Main" width="280" /> | <img src="../../images/還原頁備份清單.png" alt="Backup List" width="280" /> | <img src="../../images/確認修改序號.png" alt="Confirm" width="280" /> |

## Key Features

- **Manage volume label and serial number**: Provides entry points for Volume Label and VSN operations through a GUI or command line.
- **VSNBAK2 backup format**: Backups carry SHA-256 verification data and target-disk identity, and can be verified read-only first.
- **Disk state check before restore**: Verifies the volume GUID, size, boot layout and current sector contents, and refuses system disks and page-file disks.
- **Post-write verification and rollback report**: Reads back after writing and reports the rollback result on failure; restoring the same backup twice does not write again.
- **Warning**: This tool writes the volume boot sector and is destructive; do not try it on a system disk or a disk with important data.

## Download & Verification

| File | Size | VirusTotal |
| --- | --- | --- |
| `VolumeLabelSerialModifier-v1.0.0.exe` | `7.23 MB` | [VirusTotal](https://www.virustotal.com/gui/file/fb067ce37cf90701341e9eaa734d39a4cf48aa4f66f87981caa5d52f5344aaa5) |

<details><summary><strong>SHA-256 Hash and Verification Command</strong></summary>

`fb067ce37cf90701341e9eaa734d39a4cf48aa4f66f87981caa5d52f5344aaa5`

```powershell
certutil -hashfile VolumeLabelSerialModifier-v1.0.0.exe SHA256
```

</details>

## System Requirements

| OS | Support | Notes |
| --- | --- | --- |
| Windows 11 / 10 (64-bit / 32-bit) | Full Support | Administrator privileges required |
| Windows 7 SP1 | Full Support | Portable single executable |

## Support & Official Page

- DEI 3C official blog (overview, guides and updates): [blog.dei3c.com](https://blog.dei3c.com/2026/11/windows-volume-label-serial-modifier.html)
- Downloads and release notes: [GitHub Releases](https://github.com/robert820/volume-label-serial-modifier/releases/latest)
- Issues: [GitHub Issues](https://github.com/robert820/volume-label-serial-modifier/issues)

## License & Third-Party Notices

- License: [LICENSE](../../LICENSE)
- Third-Party Notices: [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md)

<a href="https://slint.dev/"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-dark.svg"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg" alt="Made with Slint" width="140"></picture></a>
