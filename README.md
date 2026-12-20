<div align="center">

<a href="https://blog.dei3c.com/" target="_blank" rel="noopener noreferrer">
  <img src="https://github.com/user-attachments/assets/2830eb70-512c-4ddb-87ec-5213a6e465b1" alt="得翼科技 | 磁碟標籤與序號修改器 (Volume Label & Serial Modifier)" width="300" />
</a>

<h1>磁碟標籤與序號修改器 (Volume Label & Serial Modifier)</h1>

<p>安全修改 NTFS / FAT32 / exFAT 磁碟區標籤與 Volume Serial Number，內建自動備份與一鍵還原</p>

<p>
  <strong>繁體中文</strong> ·
  <a href="docs/readme/README_zh-CN.md">简体中文</a> ·
  <a href="docs/readme/README_en.md">English</a>
</p>

<p>
  <a href="https://github.com/robert820/volume-label-serial-modifier/releases/latest"><img src="https://img.shields.io/github/v/release/robert820/volume-label-serial-modifier?style=flat-square&label=Release" alt="Release" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows-0078D4?style=flat-square" alt="Platform" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--only-blue?style=flat-square" alt="License" /></a>
</p>

</div>

> [!NOTE]
> 本軟體為 **GPL-3.0-only 開源軟體**，授權條款請見 [LICENSE](LICENSE)。

| 主畫面 | 還原頁備份清單 | 確認修改序號 |
| :---: | :---: | :---: |
| <img src="images/主畫面.png" alt="主畫面" width="280" /> | <img src="images/還原頁備份清單.png" alt="還原頁備份清單" width="280" /> | <img src="images/確認修改序號.png" alt="確認修改序號" width="280" /> |

## 主要功能

- **管理磁碟區標籤與序號**：提供 Volume Label 與 VSN 操作入口，可用圖形介面或命令列執行。
- **VSNBAK2 備份格式**：備份包含 SHA-256 驗證資訊與目標磁碟識別資料，可先執行唯讀驗證。
- **還原前比對磁碟狀態**：檢查卷 GUID、大小、開機配置與目前磁區內容，並拒絕系統磁碟與分頁檔磁碟。
- **寫入後驗證與回復回報**：寫入後讀回驗證；失敗時回報回復結果，相同備份重複還原不會重複寫入。
- **注意**：本工具會寫入磁碟區開機磁區，操作具破壞性；請勿對系統磁碟或含重要資料的磁碟試用。

## 下載與驗證

前往 [GitHub Releases](https://github.com/robert820/volume-label-serial-modifier/releases/latest) 下載最新版本與查看更新紀錄。

| 檔案 | 大小 | VirusTotal |
| --- | --- | --- |
| `VolumeLabelSerialModifier-v1.0.0.exe` | `7.23 MB` | [VirusTotal](https://www.virustotal.com/gui/file/fb067ce37cf90701341e9eaa734d39a4cf48aa4f66f87981caa5d52f5344aaa5) |

<details><summary><strong>SHA-256 雜湊值與驗證指令</strong></summary>

`fb067ce37cf90701341e9eaa734d39a4cf48aa4f66f87981caa5d52f5344aaa5`

```powershell
certutil -hashfile VolumeLabelSerialModifier-v1.0.0.exe SHA256
```

</details>

## 系統需求

| 作業系統 | 支援狀態 | 說明 |
| --- | --- | --- |
| Windows 11 / 10 (64-bit / 32-bit) | 完整支援 | 需系統管理員權限 |
| Windows 7 SP1 | 完整支援 | 免安裝單一執行檔 |

## 支援與官方專頁

- DEI 3C 官方部落格（介紹、教學與更新）：[blog.dei3c.com](https://blog.dei3c.com/2026/11/windows-volume-label-serial-modifier.html)
- 下載與更新紀錄：[GitHub Releases](https://github.com/robert820/volume-label-serial-modifier/releases/latest)
- 問題回報與建議：[GitHub Issues](https://github.com/robert820/volume-label-serial-modifier/issues)

## 授權與第三方聲明

- 授權條款：[LICENSE](LICENSE)
- 第三方元件授權聲明：[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)

<a href="https://slint.dev/"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-dark.svg"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg" alt="Made with Slint" width="140"></picture></a>
