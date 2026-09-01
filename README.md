# Code-Bookmark

轻量化的 Windows 桌面代码书签工具，使用 Tauri 构建，适合保存单词、命令、一行代码或短代码片段。

## 功能

- 单击书签复制代码，双击书签编辑
- 快速搜索标题、代码、备注和分类
- 分类可以自由创建，也可以直接选择已有分类
- 分类下没有文件后，会自动从筛选和选择列表中消失
- 每条书签保存为 `bookmarks/<书签 ID>.json` 独立文件
- 应用启动时自动扫描 `bookmarks` 文件夹
- Windows 桌面窗口支持置顶

## 使用

直接双击 `release/代码书签.exe` 启动桌面应用。

同步时请把 exe 和旁边的 `bookmarks` 文件夹一起同步。个人书签数据不会被提交到仓库。

Windows 电脑需要安装 WebView2 运行环境；Windows 10/11 通常已经自带。

## 开发与打包

需要 Node.js、Rust 工具链和 WebView2。

```powershell
npm install
npm run dev
npm run dist
```

构建结果位于 `src-tauri/target/release/bundle/`，原始 exe 位于 `src-tauri/target/release/代码书签.exe`。

## 数据安全

不要把密码、Token、私钥或其他敏感信息保存到书签中。个人书签文件默认被 `.gitignore` 忽略。
