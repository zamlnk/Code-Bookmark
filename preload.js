const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("codeBookmarksWindow", {
  getAlwaysOnTop: () => ipcRenderer.invoke("window:get-always-on-top"),
  setAlwaysOnTop: value => ipcRenderer.invoke("window:set-always-on-top", Boolean(value))
});
