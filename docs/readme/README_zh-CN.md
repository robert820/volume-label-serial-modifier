<div align="center">

<a href="https://blog.dei3c.com/" target="_blank" rel="noopener noreferrer">
  <img src="https://github.com/user-attachments/assets/2830eb70-512c-4ddb-87ec-5213a6e465b1" alt="得翼科技 | 磁盘标签与序列号修改器 (Volume Label & Serial Modifier)" width="300" />
</a>

<h1>磁盘标签与序列号修改器 (Volume Label & Serial Modifier)</h1>

<p>安全修改 NTFS / FAT32 / exFAT 卷标与 Volume Serial Number，内置自动备份与一键还原</p>

<p>
  <a href="../../README.md">繁體中文</a> ·
  <strong>简体中文</strong> ·
  <a href="README_en.md">English</a>
</p>

<p>
  <a href="https://github.com/robert820/volume-label-serial-modifier/releases/latest"><img src="https://img.shields.io/github/v/release/robert820/volume-label-serial-modifier?style=flat-square&label=Release" alt="Release" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows-0078D4?style=flat-square" alt="Platform" />
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--only-blue?style=flat-square" alt="License" /></a>
</p>

</div>

> [!NOTE]
> 本软件为 **GPL-3.0-only 开源软件**，授权条款请见 [LICENSE](../../LICENSE)。

| 主界面 | 还原页备份列表 | 确认修改序列号 |
| :---: | :---: | :---: |
| <img src="../../images/主畫面.png" alt="主界面" width="280" /> | <img src="../../images/還原頁備份清單.png" alt="备份列表" width="280" /> | <img src="../../images/確認修改序號.png" alt="确认修改" width="280" /> |

## 主要功能

- **管理磁盘区标签与序号**：提供 Volume Label 与 VSN 操作入口，可用图形接口或命令行运行。
- **VSNBAK2 备份格式**：备份包含 SHA-256 验证信息与目标磁盘识别数据，可先运行唯读验证。
- **还原前比对磁盘状态**：检查卷 GUID、大小、开机配置与目前磁区内容，并拒绝系统磁盘与分页档磁盘。
- **写入后验证与回复回报**：写入后读回验证；失败时回报回复结果，相同备份重复还原不会重复写入。
- **注意**：本工具会写入磁盘区开机磁区，操作具破坏性；请勿对系统磁盘或含重要数据的磁盘试用。

## 下载与验证

| 文件 | 大小 | VirusTotal |
| --- | --- | --- |
| `VolumeLabelSerialModifier-v1.0.0.exe` | `7.23 MB` | [VirusTotal](https://www.virustotal.com/gui/file/fb067ce37cf90701341e9eaa734d39a4cf48aa4f66f87981caa5d52f5344aaa5) |

<details><summary><strong>SHA-256 哈希值与验证指令</strong></summary>

`fb067ce37cf90701341e9eaa734d39a4cf48aa4f66f87981caa5d52f5344aaa5`

```powershell
certutil -hashfile VolumeLabelSerialModifier-v1.0.0.exe SHA256
```

</details>

## 系统需求

| 操作系统 | 支持状态 | 说明 |
| --- | --- | --- |
| Windows 11 / 10 (64-bit / 32-bit) | 完整支持 | 需管理员权限 |
| Windows 7 SP1 | 完整支持 | 免安装单一执行档 |

## 支持与官方专页

- DEI 3C 官方博客（介绍、教程与更新）：[blog.dei3c.com](https://blog.dei3c.com/2026/11/windows-volume-label-serial-modifier.html)
- 下载与更新记录：[GitHub Releases](https://github.com/robert820/volume-label-serial-modifier/releases/latest)
- 问题反馈与建议：[GitHub Issues](https://github.com/robert820/volume-label-serial-modifier/issues)

## 授权与第三方声明

- 授权条款：[LICENSE](../../LICENSE)
- 第三方组件授权声明：[THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md)

<a href="https://slint.dev/"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-dark.svg"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg" alt="Made with Slint" width="140"></picture></a>
