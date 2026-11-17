<div align="center">

<a href="https://blog.dei3c.com" target="_blank" rel="noopener noreferrer">
  <img src="https://github.com/user-attachments/assets/2830eb70-512c-4ddb-87ec-5213a6e465b1" alt="得翼科技 | Volume Label & Serial Modifier" height="70" />
</a>

<br /><br />

**繁體中文** · [简体中文](docs/readme/README_zh-CN.md) · [English](docs/readme/README_en.md)

# 磁碟標籤與序號工具

### Windows 磁碟標籤與 Volume Serial Number 的修改、備份、驗證與還原

[![Version](https://img.shields.io/badge/Version-v1.0.0-blue?style=flat-square)](https://github.com/robert820/volume-label-serial-modifier/releases)
[![Platform](https://img.shields.io/badge/Platform-Windows%207%20%2F%2010%20%2F%2011-blue?style=flat-square)](#-支援範圍與限制)
[![License](https://img.shields.io/badge/License-GPL--3.0--only-blue?style=flat-square)](LICENSE.txt)

</div>

---

## 📖 軟體簡介

修改磁碟的**標籤**與**磁碟區序號（VSN）**，並在改壞時還原。修改序號前會自動建立 **VSNBAK2** 備份（含 SHA-256 驗證），之後可隨時驗證備份、確認磁碟狀態相符再還原。提供圖形介面（繁體中文／简体中文／English，淺色／深色）與命令列兩種用法。支援 NTFS、FAT32、FAT16、exFAT。

⚠️ 本工具會寫入磁碟區開機磁區，**操作具破壞性**。請先備份重要資料並確認目標磁碟；系統磁碟、有分頁檔或休眠檔的磁碟會被程式拒絕修改序號。

---

## 📸 軟體操作畫面

> 以下為範例（模擬）資料，磁碟名稱與時間僅供示意。

<div align="center">
  <img src="images/主畫面.png" alt="主畫面：修改標籤與序號" width="560" />
  <br /><br />
  <img src="images/還原頁備份清單.png" alt="還原原始序號：備份清單" width="560" />
  <br /><br />
  <img src="images/確認修改序號.png" alt="確認修改序號：目前序號與新序號對照" width="560" />
</div>

---

## 📦 下載與使用說明

1. 到本專案的 [Releases 頁面](https://github.com/robert820/volume-label-serial-modifier/releases) 下載 `volume_label_serial_modifier.exe`（單一檔案，32 位元與 64 位元 Windows 皆可執行，不需安裝）。
2. **核對檔案**：Release 附有 **SHA-256**，請核對下載檔案一致。簽章狀態請見下方「[程式碼簽章政策（Code signing policy）](#code-signing-policy)」；在簽章核准前發布的版本**未簽章**，Windows SmartScreen 可能跳出警告，核對雜湊無誤後再選「其他資訊 → 仍要執行」。
3. 雙擊執行，跳出使用者帳戶控制（UAC）時按「**是**」。按「否」程式會直接結束，因為沒有系統管理員權限就無法寫入磁碟。
4. 選擇要修改的磁碟：
   - **修改標籤與序號**：輸入新標籤或新序號（格式 `XXXX-XXXX`，可切換 16／10 進位，也可按骰子隨機產生）後按「套用」。輸入新標籤後，「清除標籤」按鈕會自動變成「套用」。
   - **還原原始序號**：列出這顆磁碟的備份，選擇「可還原」的一份，核對資料後按「還原原始序號」。
5. 備份預設存放於 `%LOCALAPPDATA%\VolumeLabelVsn\backups`，請不要手動刪除。

> ⚠️ **修改序號後，需要重新掛載磁碟（拔插 USB）或重新開機，Windows 才會更新顯示的新序號。**

---

## ✨ 功能介紹

### 1. 💽 修改磁碟標籤與序號
- 圖形介面與命令列皆可使用；標籤可直接清除，序號支援 16／10 進位輸入與隨機產生。

### 2. 🧾 VSNBAK2 備份格式
- 修改序號前自動備份開機磁區；備份含 SHA-256 與目標磁碟識別資料，可先做唯讀驗證。

### 3. 🔍 還原前比對磁碟狀態
- 還原前檢查磁碟區 GUID、檔案系統與目前序號，只列出對得上的備份；系統磁碟與分頁檔所在磁碟會被拒絕。

### 4. ↩️ 寫入後驗證與回復回報
- 寫入後讀回驗證；若失敗會回報回復結果。相同備份不會重複寫入。

---

## 💻 支援範圍與限制

| 環境／項目 | 目前狀態 | 說明 |
| :--- | :--- | :--- |
| Windows 10（64 位元） | NTFS 備份與還原（命令列與圖形介面）已驗證 | FAT32、exFAT 在較早版本以拋棄式 VHDX 驗證過；最終版尚未重跑 |
| Windows 10 22H2（32 位元） | 圖形介面（語言、外觀、設定、備份區）已驗證 | 以虛擬機測試 |
| Windows 7 SP1（32 位元） | 啟動、中文字型、結束已驗證；新版面由人工實機確認顯示正常 | 100% DPI 尚未逐項驗證 |
| Windows 11 | 圖形介面、UAC 提權、NTFS 修改序號與 GUI 還原已實測（虛擬機、拋棄式 VHDX） | |
| Windows XP／Vista | 不支援 | 不是本工具的目標系統 |

---

## 🖥️ 系統與環境需求

- **作業系統**：已驗證 Windows 7 SP1、Windows 10 與 Windows 11（單一執行檔，32／64 位元 Windows 皆可）；XP／Vista 不支援
- **執行權限**：圖形介面需要系統管理員身分（啟動時會要求）；命令列的唯讀指令（`--help`、`--list`、`--verify-backup`）不需要
- **執行環境**：原生執行檔，不需要額外安裝 .NET 或 VC++ 可轉發套件

---

## ❓ 常見問題 (FAQ)

<details>
<summary><b>可以在 C 槽或 Windows 系統磁碟使用嗎？</b></summary>

不可以修改序號。系統磁碟、有分頁檔或休眠檔的磁碟會被程式拒絕，以免影響 Windows 授權或開機。標籤可以修改。

</details>

<details>
<summary><b>為什麼改完序號後，磁碟上顯示的還是舊的？</b></summary>

Windows 會暫存磁碟資訊。請重新掛載磁碟（拔插 USB）或重新開機，就會顯示新序號。

</details>

<details>
<summary><b>下載時 Windows 跳出 SmartScreen 警告怎麼辦？</b></summary>

Release 頁面提供 SHA-256。尚未簽章的版本 SmartScreen 可能攔下，請先核對雜湊與下載檔一致，再選「其他資訊 → 仍要執行」。簽章狀態見「[程式碼簽章政策](#code-signing-policy)」。

</details>

<details>
<summary><b>綁定舊序號的軟體授權會怎樣？</b></summary>

改序號後，依序號綁定的軟體授權可能失效。修改前請先確認，必要時用備份還原。

</details>

---

## 💬 問題反饋與支援

- 🐛 **錯誤回報與功能建議**：歡迎至本專案的 [Issues 頁面](https://github.com/robert820/volume-label-serial-modifier/issues) 提出。
- 🌐 **得翼科技官方網站**：[https://blog.dei3c.com](https://blog.dei3c.com)
- 📧 **技術支援與商務洽詢**：請透過官方網站聯繫我們。

---

## 📄 授權條款 (License)

本專案為開源軟體，採用 **GNU General Public License v3.0 only（GPL-3.0-only）**，全文見 [LICENSE.txt](LICENSE.txt)。第三方元件（Slint 依 GPL-3.0 使用、YY-Thunks、Lucide、Simple Icons 與 Rust 套件）的授權見 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。從原始碼建置請見 [BUILDING.md](BUILDING.md)，貢獻方式見 [CONTRIBUTING.md](CONTRIBUTING.md)，安全問題回報見 [SECURITY.md](SECURITY.md)。

---

<a id="code-signing-policy"></a>
## 🔏 程式碼簽章政策（Code signing policy）

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- **現況**：本專案正向 SignPath Foundation 申請免費程式碼簽章。**核准前發布的版本未簽章**；核准後，Release 的 EXE 才會由 SignPath 簽署，Release 頁面會標明。
- **簽署範圍**：只簽署由本倉庫原始碼，經 GitHub Actions（GitHub 託管 runner）建置的 `volume_label_serial_modifier_x86.exe`；每次簽署請求都由核准者手動核准。
- **團隊角色**：Authors／Reviewers／Approvers：[@robert820](https://github.com/robert820)（得翼科技 DEI Tech）。
- 所有成員對 GitHub 與 SignPath 啟用多重要素驗證（MFA）。

## 🔒 隱私聲明（Privacy policy）

- 本程式**不蒐集、不回傳**使用情形或磁碟資料，沒有遙測。
- 唯一的網路連線是「檢查更新」：向 `api.github.com` 查詢本專案最新 Release。**預設為開啟**，約每 24 小時最多一次，可在「設定」關閉。它只通知，**不會下載或執行任何東西**，除 HTTPS 連線本身必然帶有的資訊（如 IP 位址）外不傳送其他資料。
- 磁碟區備份只存在本機 `%LOCALAPPDATA%\VolumeLabelVsn\backups`，不會上傳。
