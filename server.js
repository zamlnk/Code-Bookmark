const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

const configuredPort = Number(process.env.PORT);
const port = Number.isInteger(configuredPort) && configuredPort >= 0 ? configuredPort : 4173;
const root = process.env.CODE_BOOKMARKS_ROOT || __dirname;
const dataDirectory = process.env.CODE_BOOKMARKS_DATA_DIR || path.join(root, "bookmarks");
const legacyFile = path.join(path.dirname(dataDirectory), "bookmarks.json");
const mimeTypes = { ".html": "text/html; charset=utf-8", ".css": "text/css; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".json": "application/json; charset=utf-8" };

function send(response, status, body, contentType = "application/json; charset=utf-8") {
  response.writeHead(status, { "Content-Type": contentType, "Cache-Control": "no-store" });
  response.end(body);
}

function ensureDataDirectory() { fs.mkdirSync(dataDirectory, { recursive: true }); }
function isSafeId(id) { return typeof id === "string" && /^[A-Za-z0-9._-]+$/.test(id); }
function fileForBookmark(id) { if (!isSafeId(id)) throw new Error("Invalid bookmark id"); return path.join(dataDirectory, `${id}.json`); }

function isValidBookmark(item) {
  return item && isSafeId(item.id) && typeof item.title === "string" && typeof item.content === "string" && item.title.length <= 100 && item.content.length <= 10000;
}

function readLegacyBookmarks() {
  try {
    const value = JSON.parse(fs.readFileSync(legacyFile, "utf8"));
    return Array.isArray(value) ? value.filter(item => item && item.title && item.content).map(item => ({ ...item, id: isSafeId(item.id) ? item.id : `bookmark-${Date.now()}-${Math.random().toString(16).slice(2)}` })) : [];
  } catch { return []; }
}

function writeBookmarkFile(bookmark) {
  const target = fileForBookmark(bookmark.id);
  const temporary = `${target}.tmp`;
  fs.writeFileSync(temporary, `${JSON.stringify(bookmark, null, 2)}\n`, "utf8");
  fs.renameSync(temporary, target);
}

function writeBookmarks(value) {
  ensureDataDirectory();
  const bookmarks = value.filter(isValidBookmark);
  const keep = new Set();
  for (const bookmark of bookmarks) { keep.add(`${bookmark.id}.json`); writeBookmarkFile(bookmark); }
  for (const file of fs.readdirSync(dataDirectory).filter(item => item.endsWith(".json"))) {
    if (!keep.has(file)) fs.unlinkSync(path.join(dataDirectory, file));
  }
}

function readBookmarks() {
  ensureDataDirectory();
  let files = fs.readdirSync(dataDirectory).filter(file => file.endsWith(".json"));
  if (files.length === 0) {
    const legacy = readLegacyBookmarks();
    if (legacy.length > 0) { writeBookmarks(legacy); files = fs.readdirSync(dataDirectory).filter(file => file.endsWith(".json")); }
  }
  return files.map(file => {
    try { return JSON.parse(fs.readFileSync(path.join(dataDirectory, file), "utf8")); } catch { return null; }
  }).filter(isValidBookmark).sort((a, b) => (b.updatedAt || 0) - (a.updatedAt || 0));
}

function serveStatic(request, response) {
  const requested = decodeURIComponent(request.url === "/" ? "/index.html" : request.url.split("?")[0]);
  const filePath = path.resolve(root, `.${requested}`);
  if (!filePath.startsWith(`${root}${path.sep}`) || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) { send(response, 404, JSON.stringify({ error: "Not found" })); return; }
  response.writeHead(200, { "Content-Type": mimeTypes[path.extname(filePath)] || "application/octet-stream", "Cache-Control": "no-cache" });
  fs.createReadStream(filePath).pipe(response);
}

const server = http.createServer((request, response) => {
  const route = request.url.split("?")[0];
  const bookmarkRoute = route.match(/^\/api\/bookmarks\/([^/]+)$/);
  if (request.method === "GET" && route === "/api/bookmarks") { send(response, 200, JSON.stringify(readBookmarks())); return; }
  if (bookmarkRoute && request.method === "DELETE") {
    try {
      const id = decodeURIComponent(bookmarkRoute[1]);
      const target = fileForBookmark(id);
      if (!fs.existsSync(target)) { send(response, 404, JSON.stringify({ error: "Bookmark not found" })); return; }
      fs.unlinkSync(target);
      send(response, 200, JSON.stringify({ ok: true, id }));
    } catch {
      send(response, 400, JSON.stringify({ error: "Invalid bookmark id" }));
    }
    return;
  }
  if (bookmarkRoute && request.method === "PUT") {
    let body = "";
    request.on("data", chunk => { body += chunk; if (body.length > 100_000) request.destroy(); });
    request.on("end", () => {
      try {
        const value = JSON.parse(body);
        const id = decodeURIComponent(bookmarkRoute[1]);
        if (!isValidBookmark(value) || value.id !== id) throw new Error("Invalid bookmark");
        ensureDataDirectory();
        writeBookmarkFile(value);
        send(response, 200, JSON.stringify({ ok: true, id }));
      } catch {
        send(response, 400, JSON.stringify({ error: "Invalid bookmark" }));
      }
    });
    return;
  }
  if (request.method === "PUT" && route === "/api/bookmarks") {
    let body = "";
    request.on("data", chunk => { body += chunk; if (body.length > 2_000_000) request.destroy(); });
    request.on("end", () => { try { const value = JSON.parse(body); if (!Array.isArray(value) || value.length > 10000 || value.some(item => !isValidBookmark(item))) throw new Error("Invalid bookmarks"); writeBookmarks(value); send(response, 200, JSON.stringify({ ok: true })); } catch { send(response, 400, JSON.stringify({ error: "Invalid bookmarks" })); } });
    return;
  }
  if (request.method === "GET") { serveStatic(request, response); return; }
  send(response, 405, JSON.stringify({ error: "Method not allowed" }));
});

function startServer() {
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => {
      server.removeListener("error", reject);
      resolve(server.address().port);
    });
  });
}

function stopServer() {
  if (server.listening) server.close();
}

if (require.main === module) {
  startServer().then(activePort => console.log(JSON.stringify({ port: activePort }))).catch(error => {
    console.error(error);
    process.exitCode = 1;
  });
}

module.exports = { startServer, stopServer };
