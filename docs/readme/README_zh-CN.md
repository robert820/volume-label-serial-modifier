<div align="center">

<a href="https://blog.dei3c.com" target="_blank" rel="noopener noreferrer">
  <img src="https://github.com/user-attachments/assets/2830eb70-512c-4ddb-87ec-5213a6e465b1" alt="得翼科技 | Volume Label & Serial Modifier" height="70" />
</a>

<br /><br />

[繁體中文](../../README.md) · **简体中文** · [English](README_en.md)

# 磁盘标签与序列号工具

### Windows 磁盘标签与 Volume Serial Number 的修改、备份、验证与还原

[![Version](https://img.shields.io/badge/Version-v1.0.0-blue?style=flat-square)](https://github.com/robert820/volume-label-serial-modifier/releases)
[![Platform](https://img.shields.io/badge/Platform-Windows%207%20%2F%2010%20%2F%2011-blue?style=flat-square)](#-支持范围与限制)
[![License](https://img.shields.io/badge/License-GPL--3.0--only-blue?style=flat-square)](../../LICENSE.txt)

</div>

---

## 📖 软件简介

修改磁盘的**标签**与**卷序列号（VSN）**，并在改坏时还原。修改序列号前会自动创建 **VSNBAK2** 备份（含 SHA-256 校验），之后可随时验证备份、确认磁盘状态相符再还原。提供图形界面（繁體中文／简体中文／English，浅色／深色）与命令行两种用法。支持 NTFS、FAT32、FAT16、exFAT。

⚠️ 本工具会写入卷的引导扇区，**操作具破坏性**。请先备份重要数据并确认目标磁盘；系统盘、有页面文件或休眠文件的磁盘会被程序拒绝修改序列号。

---

## 📸 软件操作画面

> 以下为示例（模拟）数据，磁盘名称与时间仅供示意。

<div align="center">
  <img src="../../images/主畫面.png" alt="主界面：修改标签与序列号" width="560" />
  <br /><br />
  <img src="../../images/還原頁備份清單.png" alt="还原原始序列号：备份列表" width="560" />
  <br /><br />
  <img src="../../images/確認修改序號.png" alt="确认修改序列号：当前序列号与新序列号对照" width="560" />
</div>

---

## 📦 下载与使用说明

1. 到本项目的 [Releases 页面](https://github.com/robert820/volume-label-serial-modifier/releases) 下载 `volume_label_serial_modifier.exe`（单一文件，32 位与 64 位 Windows 均可运行，无需安装）。
2. **核对文件**：每个 Release 都附有 **SHA-256**，请核对下载文件一致。签名状态见下方“[代码签名政策（Code signing policy）](#code-signing-policy)”；签名核准前发布的版本**未签名**，Windows SmartScreen 可能弹出警告，核对哈希无误后再选择“更多信息 → 仍要运行”。
3. 双击运行，弹出用户帐户控制（UAC）时点“**是**”。点“否”程序会直接退出，因为没有管理员权限就无法写入磁盘。
4. 选择要修改的磁盘：
   - **修改标签与序列号**：输入新标签或新序列号（格式 `XXXX-XXXX`，可切换 16／10 进制，也可点骰子随机生成）后点“套用”。输入新标签后，“清除标签”按钮会自动变成“套用”。
   - **还原原始序列号**：列出这块磁盘的备份，选择“可还原”的一份，核对资料后点“还原原始序列号”。
5. 备份默认存放于 `%LOCALAPPDATA%\VolumeLabelVsn\backups`，请不要手动删除。

> ⚠️ **修改序列号后，需要重新挂载磁盘（拔插 U 盘）或重新启动，Windows 才会更新显示的新序列号。**

---

## ✨ 功能介绍

### 1. 💽 修改磁盘标签与序列号
- 图形界面与命令行均可使用；标签可直接清除，序列号支持 16／10 进制输入与随机生成。

### 2. 🧾 VSNBAK2 备份格式
- 修改序列号前自动备份引导扇区；备份含 SHA-256 与目标磁盘识别数据，可先做只读验证。

### 3. 🔍 还原前比对磁盘状态
- 还原前检查卷 GUID、文件系统与当前序列号，只列出对得上的备份；系统盘与页面文件所在磁盘会被拒绝。

### 4. ↩️ 写入后验证与回复回报
- 写入后读回验证；若失败会回报回复结果。相同备份不会重复写入。

---

## 💻 支持范围与限制

| 环境／项目 | 当前状态 | 说明 |
| :--- | :--- | :--- |
| Windows 10（64 位） | NTFS 备份与还原（命令行与图形界面）已验证 | FAT32、exFAT 在较早版本以一次性 VHDX 验证过；最终版尚未重跑 |
| Windows 10 22H2（32 位） | 图形界面（语言、外观、设置、备份区）已验证 | 以虚拟机测试 |
| Windows 7 SP1（32 位） | 启动、中文字体、退出已验证；新版面由人工实机确认显示正常 | 100% DPI 尚未逐项验证 |
| Windows 11 | 图形界面、UAC 提权、NTFS 修改序列号与 GUI 还原已实测（虚拟机、一次性 VHDX） | |
| Windows XP／Vista | 不支持 | 不是本工具的目标系统 |

---

## 🖥️ 系统与环境需求

- **操作系统**：已验证 Windows 7 SP1、Windows 10 与 Windows 11（单一可执行文件，32／64 位 Windows 均可）；XP／Vista 不支持
- **运行权限**：图形界面需要管理员身份（启动时会请求）；命令行的只读指令（`--help`、`--list`、`--verify-backup`）不需要
- **运行环境**：原生可执行文件，无需额外安装 .NET 或 VC++ 可再发行组件

---

## ❓ 常见问题 (FAQ)

<details>
<summary><b>可以在 C 盘或 Windows 系统盘使用吗？</b></summary>

不可以修改序列号。系统盘、有页面文件或休眠文件的磁盘会被程序拒绝，以免影响 Windows 授权或启动。标签可以修改。

</details>

<details>
<summary><b>为什么改完序列号后，磁盘上显示的还是旧的？</b></summary>

Windows 会缓存磁盘信息。请重新挂载磁盘（拔插 U 盘）或重新启动，就会显示新序列号。

</details>

<details>
<summary><b>下载时 Windows 弹出 SmartScreen 警告怎么办？</b></summary>

Release 页面提供 SHA-256。尚未签名的版本 SmartScreen 可能拦截，请先核对哈希与下载文件一致，再选择“更多信息 → 仍要运行”。签名状态见“[代码签名政策](#code-signing-policy)”。

</details>

<details>
<summary><b>绑定旧序列号的软件授权会怎样？</b></summary>

改序列号后，按序列号绑定的软件授权可能失效。修改前请先确认，必要时用备份还原。

</details>

---

## 💬 问题反馈与支持

- 🐛 **错误报告与功能建议**：欢迎到本项目的 [Issues 页面](https://github.com/robert820/volume-label-serial-modifier/issues) 提出。
- 🌐 **得翼科技官方网站**：[https://blog.dei3c.com](https://blog.dei3c.com)
- 📧 **技术支持与商务洽询**：请通过官方网站联系我们。

---

## 📄 授权条款 (License)

本项目为开源软件，采用 **GNU General Public License v3.0 only（GPL-3.0-only）**，全文见 [LICENSE.txt](../../LICENSE.txt)。第三方组件（按 GPL-3.0 使用的 Slint、YY-Thunks、Lucide、Simple Icons 与 Rust 包）的授权见 [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md)。从源码构建见 [BUILDING.md](../../BUILDING.md)，贡献方式见 [CONTRIBUTING.md](../../CONTRIBUTING.md)，安全问题反馈见 [SECURITY.md](../../SECURITY.md)。

---

<a id="code-signing-policy"></a>
## 🔏 代码签名政策（Code signing policy）

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- **现状**：本项目正向 SignPath Foundation 申请免费代码签名。**核准前发布的版本未签名**；核准后，Release 的 EXE 才会由 SignPath 签署，Release 页面会标明。
- **签署范围**：只签署由本仓库源码，经 GitHub Actions（GitHub 托管 runner）构建的 `volume_label_serial_modifier_x86.exe`；每次签署请求都由核准者手动核准。
- **团队角色**：Authors／Reviewers／Approvers：[@robert820](https://github.com/robert820)（得翼科技 DEI Tech）。
- 所有成员对 GitHub 与 SignPath 启用多重身份验证（MFA）。

## 🔒 隐私声明（Privacy policy）

- 本程序**不收集、不回传**使用情况或磁盘数据，没有遥测。
- 唯一的网络连接是“检查更新”：向 `api.github.com` 查询本项目最新 Release。**默认开启**，约每 24 小时最多一次，可在“设置”关闭。它只通知，**不会下载或运行任何东西**，除 HTTPS 连接本身必然带有的信息（如 IP 地址）外不发送其他数据。
- 磁盘卷备份只存在本机 `%LOCALAPPDATA%\VolumeLabelVsn\backups`，不会上传。
