# Code-Bookmark

轻量化的 Windows 代码书签工具，适合保存单词、命令、一行代码或短代码片段。

## 功能

- 单击书签复制代码，双击书签编辑
- 快速搜索标题、代码、备注和分类
- 分类可以自由创建，也可以直接选择已有分类
- 分类下没有文件后，会自动从筛选和选择列表中消失
- 每条书签保存为 `bookmarks/<书签 ID>.json` 独立文件
- 应用启动时自动扫描 `bookmarks` 文件夹，适合使用 Git、OneDrive 或其他同步工具同步
- Windows 桌面窗口支持置顶

## 使用

直接双击 `release/代码书签.exe` 启动桌面应用。

同步时请把 exe 和旁边的 `bookmarks` 文件夹一起同步。仓库中的 `bookmarks` 目录只保留 `.gitkeep`，个人书签数据不会被提交。

## 开发与打包

```powershell
npm install
npm start
npm run dist
```

打包结果位于 `release/代码书签.exe`。

## 注意

不要把密码、Token、私钥或其他敏感信息保存到书签中。个人书签文件默认被 `.gitignore` 忽略。
