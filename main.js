const { app, BrowserWindow, dialog, Menu, ipcMain } = require("electron");
const path = require("node:path");

let startServer;
let stopServer;
let mainWindow;

ipcMain.handle("window:get-always-on-top", () => Boolean(mainWindow?.isAlwaysOnTop()));
ipcMain.handle("window:set-always-on-top", (_event, value) => {
  if (mainWindow) mainWindow.setAlwaysOnTop(Boolean(value));
  return Boolean(mainWindow?.isAlwaysOnTop());
});

function getDataDirectory() {
  const portableDirectory = process.env.PORTABLE_EXECUTABLE_DIR;
  return app.isPackaged
    ? path.join(portableDirectory || path.dirname(process.execPath), "bookmarks")
    : path.join(__dirname, "bookmarks");
}

function startLocalServer() {
  process.env.PORT = "0";
  process.env.CODE_BOOKMARKS_ROOT = __dirname;
  process.env.CODE_BOOKMARKS_DATA_DIR = getDataDirectory();
  ({ startServer, stopServer } = require("./server.js"));
  return startServer();
}

async function createWindow() {
  const port = await startLocalServer();
  mainWindow = new BrowserWindow({
    width: 440,
    height: 380,
    minWidth: 440,
    minHeight: 380,
    backgroundColor: "#f5f8f3",
    autoHideMenuBar: true,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      preload: path.join(__dirname, "preload.js")
    }
  });
  mainWindow.setMenuBarVisibility(false);
  await mainWindow.loadURL(`http://127.0.0.1:${port}/`);
  mainWindow.setSize(440, 380);
}

app.whenReady().then(async () => {
  Menu.setApplicationMenu(null);
  try {
    await createWindow();
  } catch (error) {
    dialog.showErrorBox("代码书签启动失败", error.message);
    app.quit();
  }
});

app.on("window-all-closed", () => {
  if (stopServer) stopServer();
  if (process.platform !== "darwin") app.quit();
});

app.on("before-quit", () => {
  if (stopServer) stopServer();
});
