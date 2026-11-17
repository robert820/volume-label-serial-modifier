<div align="center">

<a href="https://blog.dei3c.com" target="_blank" rel="noopener noreferrer">
  <img src="https://github.com/user-attachments/assets/2830eb70-512c-4ddb-87ec-5213a6e465b1" alt="得翼科技 | Volume Label & Serial Modifier" height="70" />
</a>

<br /><br />

[繁體中文](../../README.md) · [简体中文](README_zh-CN.md) · **English**

# Volume Label & Serial Modifier

### Change, back up, verify and restore Windows volume labels and Volume Serial Numbers

[![Version](https://img.shields.io/badge/Version-v1.0.0-blue?style=flat-square)](https://github.com/robert820/volume-label-serial-modifier/releases)
[![Platform](https://img.shields.io/badge/Platform-Windows%207%20%2F%2010%20%2F%2011-blue?style=flat-square)](#-scope--limitations)
[![License](https://img.shields.io/badge/License-Freeware-informational?style=flat-square)](../../LICENSE)

</div>

---

## 📖 Overview

Change a disk's **volume label** and **Volume Serial Number (VSN)**, and restore them when something goes wrong. A **VSNBAK2** backup (with SHA-256 integrity data) is created automatically before every serial change; you can verify a backup at any time and restore it once the disk state matches. It comes with a graphical interface (Traditional Chinese / Simplified Chinese / English, light and dark) and a command line. NTFS, FAT32, FAT16 and exFAT are supported.

⚠️ This tool writes to a volume's boot sector and is **destructive**. Back up important data first and double-check the target disk. The system disk and disks that hold the paging or hibernation file are refused.

---

## 📸 Screenshots

> Sample (mock) data; drive names and times are for illustration only.

<div align="center">
  <img src="../../images/主畫面.png" alt="Main screen: label and serial" width="560" />
  <br /><br />
  <img src="../../images/還原頁備份清單.png" alt="Restore: backup list" width="560" />
  <br /><br />
  <img src="../../images/確認修改序號.png" alt="Confirm serial change: current vs new serial" width="560" />
</div>

---

## 📦 Download & usage

1. Download `volume_label_serial_modifier.exe` from the [Releases page](https://github.com/robert820/volume-label-serial-modifier/releases). It is a single file that runs on both 32-bit and 64-bit Windows; no installation needed.
2. **Check the file**: the tool is currently **not code-signed**. If Windows SmartScreen shows a warning, first compare the file's **SHA-256** with the value on the Release page, and only then choose "More info → Run anyway".
3. Double-click it and answer **Yes** to the User Account Control (UAC) prompt. If you answer No the program simply exits, because it cannot write to a disk without administrator rights.
4. Pick the disk:
   - **Label & serial**: enter a new label or a new serial (format `XXXX-XXXX`, hex or decimal, or press the dice for a random one) and press **Apply**. After you type a new label, the "Clear label" button turns into "Apply".
   - **Restore original serial**: backups for this disk are listed; select one marked "Can restore", check the details and press **Restore original serial**.
5. Backups are stored in `%LOCALAPPDATA%\VolumeLabelVsn\backups` by default; please do not delete them by hand.

> ⚠️ **After changing a serial you must re-mount the disk (unplug and re-plug the USB drive) or reboot before Windows shows the new serial.**

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" alt="Made with Slint" width="140" /></a>

---

## ✨ Features

### 1. 💽 Change label and serial
- GUI and command line; the label can be cleared, the serial accepts hex or decimal input or a random value.

### 2. 🧾 VSNBAK2 backup format
- The boot sectors are backed up before a serial change; the backup carries a SHA-256 and target-disk identity and can be verified read-only first.

### 3. 🔍 Disk-state checks before restore
- Before restoring, the volume GUID, file system and current serial are checked and only matching backups are offered; system and paging-file disks are refused.

### 4. ↩️ Read-back verification and rollback report
- Writes are read back and verified; a failure is reported together with the rollback result. The same backup is never written twice.

---

## 💻 Scope & limitations

| Environment / item | Current status | Notes |
| :--- | :--- | :--- |
| Windows 10 (64-bit) | NTFS backup and restore (CLI and GUI) verified | FAT32 / exFAT were verified on an earlier build with disposable VHDX files; not re-run on the final build |
| Windows 10 22H2 (32-bit) | GUI (language, appearance, settings, backup area) verified | Tested in a virtual machine |
| Windows 7 SP1 (32-bit) | Start-up, Chinese font and exit verified; new layout confirmed on a real machine | 100% DPI not checked item by item |
| Windows 11 | GUI, UAC elevation, NTFS serial change and GUI restore verified (virtual machine, disposable VHDX) | |
| Windows XP / Vista | Not supported | Not a target system |

---

## 🖥️ Requirements

- **OS**: Verified on Windows 7 SP1, Windows 10 and Windows 11 (a single executable that runs on both 32-bit and 64-bit Windows); XP / Vista not supported
- **Privileges**: the GUI needs administrator rights (requested at start-up); read-only command-line options (`--help`, `--list`, `--verify-backup`) do not
- **Runtime**: native executable; no .NET or VC++ redistributable required

---

## ❓ FAQ

<details>
<summary><b>Can I use it on the C: drive or the Windows system disk?</b></summary>

You cannot change the serial. The system disk and disks holding the paging or hibernation file are refused so Windows licensing and booting are not affected. Labels can be changed.

</details>

<details>
<summary><b>Why does the disk still show the old serial after the change?</b></summary>

Windows caches disk information. Re-mount the disk (unplug and re-plug the USB drive) or reboot and the new serial is shown.

</details>

<details>
<summary><b>Windows SmartScreen warns me when I run the download. What should I do?</b></summary>

The tool is currently not code-signed, so SmartScreen may stop it. Compare the file's SHA-256 with the value on the Release page first, then choose "More info → Run anyway".

</details>

<details>
<summary><b>What happens to software licensed to the old serial?</b></summary>

Licences bound to the volume serial may stop working after a change. Check before changing, and restore from the backup if needed.

</details>

---

## 💬 Feedback & support

- 🐛 **Bug reports and suggestions**: please use the [Issues page](https://github.com/robert820/volume-label-serial-modifier/issues).
- 🌐 **DEI Tech website**: [https://blog.dei3c.com](https://blog.dei3c.com)
- 📧 **Support and business enquiries**: please contact us through the website.

---

## 📄 License

This software is proprietary freeware. See [LICENSE](../../LICENSE) for the full terms and disclaimers.

- Third-party components: Slint (Royalty-free license), YY-Thunks (MIT), Lucide icons (ISC), Font Awesome Free icons (CC BY 4.0) and several open-source Rust crates; see [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md).

<a href="https://slint.dev"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-dark.png">
  <img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.png" alt="Made with Slint" width="160">
</picture></a>
