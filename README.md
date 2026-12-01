# Minecraft 無人自動關機

適用於 **Calagopus 1.2.10**。面板定時查詢 Minecraft Java 伺服器的線上人數，確認空服達到設定時間後，透過 Wings 正常停止遊戲伺服器。

## 安裝與設定

1. 在可建置擴充套件的 Calagopus 1.2.10 heavy 環境中，從「管理後臺 → 擴充套件」上傳 `dist/ily_gfs_minecraftidle-1.0.1.c7s.zip`。已安裝 1.0.0 時，請直接更新擴充。套用擴充，以 `DATABASE_MIGRATE=true` 重新啟動面板，讓擴充移轉隨資料庫遷移執行。部署分離式面板時，請在負責背景工作的主面板啟用 `APP_PRIMARY=true`。
2. 開啟擴充設定，選取要套用的 **Minecraft Java** Egg，再設定等待時間。預設是 **15 分鐘**，可填入 **1–1440** 的整數。清空 Egg 清單可暫停全站的無人自動關機。
3. 使用所選 Egg 的既有與新建伺服器都**預設開啟**。擁有者可在「伺服器設定 → Minecraft 無人自動關機」關閉並儲存。子使用者需同時具備 `settings.minecraft-idle` 和 `control.stop` 才可修改。

## 查詢與倒數

- 面板須能直連主要配置（allocation）的數字 IP 和遊戲連接埠，並收到 Minecraft Java 的真實玩家數。主要配置必須使用明確 IP。若有代理或 MOTD 服務，請確認查詢在運行時直接連到遊戲伺服器。
- 面板每 15 秒取樣。查到玩家、查詢失敗、面板或遊戲服重啟、伺服器不可用，或設定改變時，會清除當次倒數。兩次查詢間短暫的登入和離開可能無法察覺。
- 倒數到期會再查一次 Wings 狀態及玩家數。確認後送出正常停止指令，並在伺服器活動中記錄來源 `minecraft-idle-shutdown`。已儲存的開關在重啟後仍會保留。

## 封裝

在 PowerShell 7 執行 `./scripts/package.ps1`，產生安裝 ZIP 與對應的 `.sha256` 校驗檔。Rust 單元測試隨後端原始碼提供。`tests/` 內的整合驗證使用隔離的 PostgreSQL 資料庫及模擬的 Wings、Minecraft Java 狀態端點。
