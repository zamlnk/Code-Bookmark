const STORAGE_KEY = "code-bookmarks-v1";
const seedBookmarks = [
  { id: "seed-1", title: "数组去重", content: "const unique = [...new Set(list)]", note: "JavaScript", updatedAt: Date.now() - 720000 },
  { id: "seed-2", title: "日志输出", content: 'Debug.Log($"值: {value}");', note: "Unity / C#", updatedAt: Date.now() - 2760000 },
  { id: "seed-3", title: "Git 暂存", content: "git add .", note: "命令行", updatedAt: Date.now() - 5400000 },
  { id: "seed-4", title: "快速注释", content: "// TODO: 后续处理", note: "通用", updatedAt: Date.now() - 10800000 }
];

let bookmarks = [];
let editingId = null;
let toastTimer = null;
let clickTimer = null;
let syncAvailable = false;
let lastRemoteSignature = "";
let activeCategory = "";
let windowPinned = false;
const defaultCategory = "通用";
const $ = selector => document.querySelector(selector);
const elements = { list: $("#bookmarkList"), empty: $("#emptyState"), emptyTitle: $("#emptyTitle"), emptyText: $("#emptyText"), count: $("#countLabel"), syncLabel: $("#syncLabel"), search: $("#searchInput"), categoryFilters: $("#categoryFilters"), categorySelect: $("#categorySelect"), category: $("#categoryInput"), dialog: $("#editorDialog"), form: $("#editorForm"), title: $("#titleInput"), content: $("#contentInput"), note: $("#noteInput"), dialogEyebrow: $("#dialogEyebrow"), dialogTitle: $("#dialogTitle"), deleteButton: $("#deleteButton"), pinButton: $("#pinButton"), toast: $("#toast") };

function loadLocalBookmarks() {
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY));
    return Array.isArray(saved) ? normalizeBookmarks(saved) : normalizeBookmarks(seedBookmarks);
  } catch { return normalizeBookmarks(seedBookmarks); }
}

function normalizeBookmark(bookmark) {
  return { ...bookmark, category: String(bookmark.category || defaultCategory).trim() || defaultCategory };
}

function normalizeBookmarks(value) {
  return Array.isArray(value) ? value.map(normalizeBookmark) : [];
}

async function saveRemote(value) {
  const response = await fetch("/api/bookmarks", { method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify(value) });
  if (!response.ok) throw new Error("sync failed");
  lastRemoteSignature = JSON.stringify(value);
}

async function saveBookmarkRemote(bookmark) {
  const response = await fetch(`/api/bookmarks/${encodeURIComponent(bookmark.id)}`, { method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify(bookmark) });
  if (!response.ok) throw new Error("bookmark save failed");
}

async function deleteBookmarkRemote(id) {
  const response = await fetch(`/api/bookmarks/${encodeURIComponent(id)}`, { method: "DELETE" });
  if (!response.ok) throw new Error("bookmark delete failed");
}

async function loadBookmarks() {
  const local = loadLocalBookmarks();
  try {
    const response = await fetch("/api/bookmarks", { cache: "no-store" });
    if (!response.ok) throw new Error("load failed");
    const remote = normalizeBookmarks(await response.json());
    syncAvailable = true;
    if (remote.length > 0) {
      lastRemoteSignature = JSON.stringify(remote);
      return remote;
    }
    const initial = local.length > 0 ? local : seedBookmarks;
    await saveRemote(initial);
    return initial;
  } catch {
    syncAvailable = false;
    return local;
  }
}

async function persist() {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(bookmarks));
  try {
    await saveRemote(bookmarks);
    syncAvailable = true;
    setSyncStatus(true);
  } catch {
    syncAvailable = false;
    setSyncStatus(false);
  }
}

function setSyncStatus(connected) {
  if (!elements.syncLabel) return;
  elements.syncLabel.textContent = connected ? "已同步到本机文件" : "仅保存在当前浏览器";
}

async function refreshFromServer() {
  if (!syncAvailable || elements.dialog.open) return;
  try {
    const response = await fetch("/api/bookmarks", { cache: "no-store" });
    if (!response.ok) throw new Error("refresh failed");
    const remote = normalizeBookmarks(await response.json());
    const signature = JSON.stringify(remote);
    syncAvailable = true;
    setSyncStatus(true);
    if (signature !== lastRemoteSignature && Array.isArray(remote)) {
      bookmarks = remote;
      lastRemoteSignature = signature;
      localStorage.setItem(STORAGE_KEY, JSON.stringify(bookmarks));
      render();
    }
  } catch {
    syncAvailable = false;
    setSyncStatus(false);
  }
}
function escapeHtml(value) { return String(value).replace(/[&<>'"]/g, character => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", "'": "&#39;", '"': "&quot;" }[character])); }
function formatTime(timestamp) {
  const minutes = Math.max(1, Math.floor((Date.now() - timestamp) / 60000));
  if (minutes < 60) return `${minutes} 分钟前`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} 小时前`;
  return `${Math.floor(hours / 24)} 天前`;
}
function filteredBookmarks() {
  const query = elements.search.value.trim().toLowerCase();
  return [...bookmarks].sort((a, b) => b.updatedAt - a.updatedAt).filter(bookmark => (!activeCategory || bookmark.category === activeCategory) && (!query || [bookmark.title, bookmark.content, bookmark.note, bookmark.category].join(" ").toLowerCase().includes(query)));
}

function renderCategoryFilters() {
  const uniqueCategories = [...new Set(bookmarks.map(bookmark => bookmark.category).filter(Boolean))];
  if (activeCategory && !uniqueCategories.includes(activeCategory)) activeCategory = "";
  elements.categoryFilters.innerHTML = ["", ...uniqueCategories].map(category => `<button class="category-filter${activeCategory === category ? " active" : ""}" type="button" data-category="${escapeHtml(category)}">${escapeHtml(category || "全部")}</button>`).join("");
  elements.categorySelect.innerHTML = `<option value="">选择已有分类</option>${uniqueCategories.map(category => `<option value="${escapeHtml(category)}">${escapeHtml(category)}</option>`).join("")}`;
}

function render() {
  renderCategoryFilters();
  const visible = filteredBookmarks();
  const query = elements.search.value.trim();
  elements.count.textContent = query || activeCategory ? `${visible.length} / ${bookmarks.length} 个书签` : `${bookmarks.length} 个书签`;
  elements.list.innerHTML = visible.map(bookmark => `
    <article class="bookmark-card" data-id="${escapeHtml(bookmark.id)}" title="单击复制，双击编辑">
      <div class="card-top"><span class="card-bullet"></span><h2 class="bookmark-title">${escapeHtml(bookmark.title)}</h2><button class="card-delete" type="button" data-delete-id="${escapeHtml(bookmark.id)}" title="删除书签" aria-label="删除书签">删除</button></div>
      <div class="bookmark-content">${escapeHtml(bookmark.content)}</div>
      <div class="bookmark-meta"><span class="bookmark-note"><span class="bookmark-category">${escapeHtml(bookmark.category || defaultCategory)}</span>${bookmark.note ? ` · ${escapeHtml(bookmark.note)}` : ""}</span><span class="bookmark-hint">单击复制 · 双击编辑</span><time>${formatTime(bookmark.updatedAt)}</time></div>
    </article>`).join("");
  elements.empty.hidden = visible.length !== 0;
  if (query) {
    elements.emptyTitle.textContent = "没有找到匹配项";
    elements.emptyText.textContent = "换个关键词试试，名称、内容和备注都会被搜索。";
    $("#emptyAddButton").textContent = "新建书签";
  } else {
    elements.emptyTitle.textContent = "还没有代码书签";
    elements.emptyText.textContent = "把常用的单词、命令或一行代码放进来，之后随手一点就能复制。";
    $("#emptyAddButton").textContent = "添加第一条";
  }
}

async function copyBookmark(bookmark) {
  try { await navigator.clipboard.writeText(bookmark.content); }
  catch {
    const helper = document.createElement("textarea"); helper.value = bookmark.content; helper.style.position = "fixed"; helper.style.opacity = "0"; document.body.appendChild(helper); helper.select(); document.execCommand("copy"); helper.remove();
  }
  showToast(`已复制：${bookmark.title}`);
}
function openEditor(bookmark = null) {
  editingId = bookmark?.id || null;
  elements.dialogEyebrow.textContent = bookmark ? "编辑书签" : "新建书签";
  elements.dialogTitle.textContent = bookmark ? "编辑代码书签" : "添加代码书签";
  elements.title.value = bookmark?.title || ""; elements.content.value = bookmark?.content || ""; elements.category.value = bookmark?.category || defaultCategory; elements.categorySelect.value = bookmark?.category || ""; elements.note.value = bookmark?.note || "";
  elements.deleteButton.hidden = !bookmark; elements.dialog.showModal(); requestAnimationFrame(() => elements.title.focus());
}
function closeEditor() { elements.dialog.close(); editingId = null; }
async function removeBookmark(id) {
  try {
    await deleteBookmarkRemote(id);
    bookmarks = bookmarks.filter(item => item.id !== id);
    localStorage.setItem(STORAGE_KEY, JSON.stringify(bookmarks));
    lastRemoteSignature = JSON.stringify(bookmarks);
    syncAvailable = true;
    setSyncStatus(true);
    closeEditor();
    render();
    showToast("书签文件已删除");
  } catch {
    setSyncStatus(false);
    showToast("删除失败：文件没有被改动");
  }
}
function showToast(message) { clearTimeout(toastTimer); elements.toast.textContent = message; elements.toast.classList.add("show"); toastTimer = setTimeout(() => elements.toast.classList.remove("show"), 1800); }

function updatePinButton() {
  elements.pinButton.classList.toggle("active", windowPinned);
  elements.pinButton.textContent = windowPinned ? "已置顶" : "置顶";
  elements.pinButton.title = windowPinned ? "取消置顶窗口" : "置顶窗口";
  elements.pinButton.setAttribute("aria-pressed", String(windowPinned));
}

async function initializeWindowPin() {
  const windowApi = window.codeBookmarksWindow;
  if (!windowApi) {
    elements.pinButton.disabled = true;
    elements.pinButton.title = "请使用桌面应用置顶窗口";
    return;
  }
  try { windowPinned = Boolean(await windowApi.getAlwaysOnTop()); } catch { windowPinned = false; }
  updatePinButton();
}

$("#addButton").addEventListener("click", () => openEditor());
elements.pinButton.addEventListener("click", async () => {
  const windowApi = window.codeBookmarksWindow;
  if (!windowApi) return;
  try {
    windowPinned = Boolean(await windowApi.setAlwaysOnTop(!windowPinned));
    updatePinButton();
    showToast(windowPinned ? "窗口已置顶" : "已取消置顶");
  } catch { showToast("置顶设置失败"); }
});
$("#emptyAddButton").addEventListener("click", () => openEditor());
$("#closeDialogButton").addEventListener("click", closeEditor);
$("#cancelButton").addEventListener("click", closeEditor);
elements.search.addEventListener("input", render);
elements.categoryFilters.addEventListener("click", event => {
  const button = event.target.closest(".category-filter");
  if (!button) return;
  activeCategory = button.dataset.category || "";
  render();
});
elements.categorySelect.addEventListener("change", () => {
  if (elements.categorySelect.value) elements.category.value = elements.categorySelect.value;
});
elements.category.addEventListener("input", () => {
  if (elements.categorySelect.value !== elements.category.value) elements.categorySelect.value = "";
});
document.addEventListener("keydown", event => {
  if (event.key === "/" && document.activeElement !== elements.search && !elements.dialog.open) { event.preventDefault(); elements.search.focus(); }
  if (event.key === "Escape" && elements.dialog.open) closeEditor();
});
elements.list.addEventListener("click", event => {
  const card = event.target.closest(".bookmark-card"); if (!card) return;
  const deleteButton = event.target.closest(".card-delete");
  const bookmark = bookmarks.find(item => item.id === card.dataset.id); if (!bookmark) return;
  if (deleteButton) {
    event.stopPropagation();
    if (window.confirm(`确定删除“${bookmark.title}”吗？`)) void removeBookmark(bookmark.id);
    return;
  }
  clearTimeout(clickTimer);
  clickTimer = setTimeout(() => copyBookmark(bookmark), 180);
});
elements.list.addEventListener("dblclick", event => {
  const card = event.target.closest(".bookmark-card"); if (!card) return;
  clearTimeout(clickTimer);
  const bookmark = bookmarks.find(item => item.id === card.dataset.id); if (bookmark) openEditor(bookmark);
});

elements.form.addEventListener("submit", async event => {
  event.preventDefault();
  const title = elements.title.value.trim(); const content = elements.content.value.trim(); if (!title || !content) return;
  const data = { title, content, category: elements.category.value.trim() || defaultCategory, note: elements.note.value.trim(), updatedAt: Date.now() };
  const bookmark = editingId ? { ...bookmarks.find(item => item.id === editingId), ...data } : { id: `bookmark-${Date.now()}-${Math.random().toString(16).slice(2)}`, ...data };
  try {
    await saveBookmarkRemote(bookmark);
    bookmarks = editingId ? bookmarks.map(item => item.id === editingId ? bookmark : item) : [...bookmarks, bookmark];
    localStorage.setItem(STORAGE_KEY, JSON.stringify(bookmarks));
    lastRemoteSignature = JSON.stringify(bookmarks);
    syncAvailable = true;
    setSyncStatus(true);
    showToast(editingId ? "书签已更新" : "书签已添加");
    closeEditor();
    render();
  } catch {
    setSyncStatus(false);
    showToast("保存失败：文件没有被改动");
  }
});
elements.deleteButton.addEventListener("click", () => {
  const bookmark = bookmarks.find(item => item.id === editingId); if (!bookmark || !window.confirm(`确定删除“${bookmark.title}”吗？`)) return;
  void removeBookmark(editingId);
});

$("#exportButton").addEventListener("click", () => {
  const blob = new Blob([JSON.stringify(bookmarks, null, 2)], { type: "application/json" }); const url = URL.createObjectURL(blob); const link = document.createElement("a"); link.href = url; link.download = "代码书签备份.json"; link.click(); URL.revokeObjectURL(url); showToast("已导出备份文件");
});
$("#importButton").addEventListener("click", () => $("#importInput").click());
$("#importInput").addEventListener("change", event => {
  const file = event.target.files[0]; if (!file) return;
  const reader = new FileReader(); reader.onload = () => { try {
    const imported = JSON.parse(reader.result); if (!Array.isArray(imported) || imported.some(item => !item.title || !item.content)) throw new Error("invalid");
    bookmarks = normalizeBookmarks(imported.map(item => ({ id: item.id || `import-${Date.now()}-${Math.random()}`, title: String(item.title), content: String(item.content), category: String(item.category || defaultCategory), note: String(item.note || ""), updatedAt: Number(item.updatedAt) || Date.now() }))); persist(); render(); showToast(`已导入 ${bookmarks.length} 个书签`);
  } catch { showToast("导入失败：文件格式不正确"); } event.target.value = ""; }; reader.readAsText(file);
});

async function initialize() {
  await initializeWindowPin();
  bookmarks = await loadBookmarks();
  setSyncStatus(syncAvailable);
  render();
}

initialize();
window.addEventListener("focus", refreshFromServer);
setInterval(refreshFromServer, 5000);
