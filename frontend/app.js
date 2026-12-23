// 桌面窗口只调用本地命令，卡片内容一律通过 textContent 渲染。
/** @returns {any} */
const $ = selector => document.querySelector(selector);
function invoke(command, args = {}) { return window.__TAURI__.core.invoke(command,args); }
const icons = {
  mark:"M6 4Q6 3 7 3H17Q18 3 18 4V21L12 17L6 21Z M10 9H14 M12 7V11",
  grid:"M3 3H10V10H3Z M14 3H21V10H14Z M3 14H10V21H3Z M14 14H21V21H14Z",
  wave:"M3 10V14M7 6V18M12 3V21M17 8V16M21 10V14",
  sync:"M20 10A8 8 0 0 0 6 6L3 9M3 4V9H8M4 14A8 8 0 0 0 18 18L21 15M21 20V15H16",
  pin:"M15 3L21 9L18 10L14 15L14 19L5 10H9L14 6Z M9 15L3 21",
  crop:"M3 8V4H8M16 4H21V8M21 16V20H16M8 20H3V16M7 9H17V15H7Z",
  plus:"M5 12H19M12 5V19", minus:"M5 12H19", x:"M6 6L18 18M6 18L18 6",
  search:"M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21",
  image:"M3 4H21V20H3Z M3 16L9 10L16 17M14 15L17 12L21 16 M16 8H16.5",
  code:"M7 7L2 12L7 17M17 7L22 12L17 17M14 4L10 20",
  in:"M12 15V3M7 8L12 3L17 8M4 14V20H20V14",
  out:"M12 3V15M7 10L12 15L17 10M4 14V20H20V14",
  copy:"M9 9H20V21H9Z M5 15H4V3H15V5",edit:"M4 16L17 3L21 7L8 20L3 21Z M14 6L18 10",
  trash:"M4 6H20M9 6V3H15V6M6 6L7 21H17L18 6M10 10V17M14 10V17",
  check:"M4 12L10 18L20 6",left:"M15 5L8 12L15 19",right:"M9 5L16 12L9 19"
};
function icon(el,key) {
  el.insertAdjacentHTML("afterbegin",'<svg viewBox="0 0 24 24" aria-hidden="true"><path d="'+icons[key]+'"/></svg>');
}
document.querySelectorAll("[data-icon]").forEach(el=>icon(el,el.getAttribute("data-icon")));
const editor=$("#editorDialog"), preview=$("#preview"), toast=$("#toast");
let toastTimer, cards=[], category="", kind="", editing, draft=[], slide=[], index=0, scale=1;
function messageText(msg){return typeof msg==="string"&&/[一-龥]/.test(msg)?msg:"操作失败，请重试"}
function showToast(msg){
  clearTimeout(toastTimer);
  (document.querySelector("dialog[open]")||document.body).append(toast);
  toast.textContent=messageText(msg);toast.classList.add("show");
  toastTimer=setTimeout(()=>toast.classList.remove("show"),2300);
}
const guard=fn=>async(...args)=>{try{await fn(...args)}catch(e){showToast(e)}};
function node(tag,text="",cls=""){
  const e=document.createElement(tag); e.textContent=text; e.className=cls; return e;
}
function button(text,key,title,fn){
  const b=node("button",text);b.type="button";b.title=title;b.setAttribute("aria-label",title);
  if(key)icon(b,key);b.onclick=guard(fn);return b;
}
function confirmAction(question,details){
  const d=$("#ask"); $("#question").textContent=question;$("#details").textContent=details;
  d.returnValue="";d.showModal();return new Promise(resolve=>d.onclose=()=>resolve(d.returnValue==="yes"));
}
function mime(ext){return "data:image/"+(ext==="jpg"?"jpeg":ext)+";base64,"}
async function source(p,thumb=false){
  if(p.id?.startsWith("shot_"))return URL.createObjectURL(new Blob([await invoke("shot_bytes",{id:p.id.slice(5)})],{type:"image/png"}));
  if(p.data)return mime(p.ext)+p.data;
  return mime(thumb?"png":p.ext)+await invoke("read_photo",{photo:p,thumb});
}
const observer=new IntersectionObserver(entries=>{
  for(const {target,isIntersecting} of entries)if(isIntersecting&&target instanceof HTMLImageElement){
    observer.unobserve(target);
    source(JSON.parse(target.dataset.photo),true).then(src=>{if(src.startsWith("blob:"))target.onload=()=>URL.revokeObjectURL(src);target.src=src}).catch(()=>target.title="找不到原图");
  }
},{rootMargin:"250px"});
function thumbnail(p){
  const img=new Image();img.alt="图片无法读取";
  if(p.data)img.src=mime(p.ext)+p.data;
  else {
    // 只为靠近可见区域的卡片解码缩略图，避免长列表同时读取原图。
    img.dataset.photo=JSON.stringify(p);observer.observe(img);
  }
  return img;
}
async function copyText(text){await invoke("copy_text",{text});showToast("已复制文字")}
async function copyPhoto(photo){await invoke("copy_photo",{photo});showToast("已复制图片")}

function zoomTo(value){
  scale=Math.max(.25,Math.min(5,value));$("#zoom").textContent=Math.round(100*scale)+"%";
  const im=$("#large"), stage=$("#stage");
  const fit=Math.min(stage.clientWidth/im.naturalWidth,stage.clientHeight/im.naturalHeight,1);
  im.style.width=im.naturalWidth*fit*scale+"px";
}
async function view(i){
  index=(i+slide.length)%slide.length;
  const current=slide[index];
  if(!preview.open)preview.showModal();
  $("#counter").textContent=(index+1)+" / "+slide.length;
  $("#large").removeAttribute("src");$("#large").onload=()=>zoomTo(1);
  const url=await source(current);
  if(slide[index]===current)$("#large").src=url;
}
$("#prev").onclick=guard(()=>view(index-1));$("#next").onclick=guard(()=>view(index+1));
$("#minus").onclick=()=>zoomTo(scale-.25);$("#plus").onclick=()=>zoomTo(scale+.25);
$("#zoom").onclick=()=>zoomTo(1);
$("#copyPic").onclick=guard(()=>copyPhoto(slide[index]));
preview.onclose=()=>{$("#large").removeAttribute("src");slide=[]};
$("#stage").onwheel=e=>{if(e.ctrlKey||scale<=1){e.preventDefault();zoomTo(scale+(e.deltaY>0?-.25:.25))}};
function card(b){
  const c=node("article","","bookmark-card");c.dataset.id=b.id;
  const pics=b.images||[];
  const head=node("header"),meta=node("div","","meta");
  const date=new Date(b.updatedAt);
  const time=node("time",date.toLocaleString("zh-CN",{month:"2-digit",day:"2-digit",hour:"2-digit",minute:"2-digit",hour12:false}));
  time.title=date.toLocaleString("zh-CN");
  meta.append(node("span",b.category,"tag"),time);
  head.append(meta,button("","edit","编辑",()=>openEditor(b)),button("","trash","删除",async()=>{
    if(await confirmAction("删除这条随手存？",b.title+" · 仅这条卡片使用的图片也会删除。")){
      await invoke("delete_bookmark",{id:b.id});await loadBookmarks();showToast("已删除");
    }
  }));
  c.append(head);
  if(pics.length){
    const gallery=node("div","","gallery");
    pics.slice(0,3).forEach((p,i)=>{
      const tile=button("",null,"查看原图",()=>{slide=pics;return view(i)});
      tile.append(thumbnail(p));if(i===2&&pics.length>3)tile.append(node("span","+"+(pics.length-3)));
      gallery.append(tile);
    });
    c.append(gallery);
  }
  const title=node("h3",b.title);title.title=b.title;c.append(title);
  if(b.note)c.append(node("p",b.note));if(b.content)c.append(node("pre",b.content));
  const foot=node("footer");
  if(pics.length)foot.append(button("复制图片","image","复制首张图片",()=>copyPhoto(pics[0])));
  if(b.note)foot.append(button("备注","copy","复制备注",()=>copyText(b.note)));
  if(b.content)foot.append(button("代码","code","复制代码",()=>copyText(b.content)));
  c.append(foot);
  let timer;
  c.onclick=guard(e=>{
    if(e.target.closest("button")||window.getSelection()?.toString())return;
    clearTimeout(timer);
    timer=setTimeout(guard(()=>b.content||b.note?copyText(b.content||b.note):copyPhoto(pics[0])),240);
  });
  c.ondblclick=e=>{clearTimeout(timer);if(!e.target.closest("button"))openEditor(b)};
  return c;
}
function render(){
  document.querySelectorAll(".gallery img").forEach(img=>observer.unobserve(img));
  const cats=[...new Set(cards.map(b=>b.category))];
  if(!cats.includes(category))category="";
  $("#tags").replaceChildren(...cats.map(name=>new Option(name,name)));
  $("#categoryFilters").replaceChildren(...["",...cats].map(name=>{
    const btn=button(name||"全部分类",null,name||"全部分类",()=>{category=name;render()});
    btn.dataset.category=name;btn.setAttribute("aria-pressed",String(category===name));return btn;
  }));
  document.querySelectorAll("[data-kind]").forEach(el=>el.setAttribute("aria-pressed",String(kind===el.getAttribute("data-kind"))));
  const query=$("#searchInput").value.trim().toLowerCase();
  const visible=cards.filter(b=>(!category||category===b.category)&&
    (!kind||(kind==="photo"?b.images?.length:b.content||!b.images?.length))&&
    [b.title,b.note,b.content,b.category].some(t=>t?.toLowerCase().includes(query)));
  $("#countLabel").textContent="随手存 · "+visible.length;
  $("#emptyState").hidden=!!visible.length;
  $("#bookmarkList").replaceChildren(...visible.map(card));
}
async function loadBookmarks(){cards=await invoke("load_bookmarks");render()}
$("#searchInput").oninput=render;
$("#filters").onclick=e=>{const b=e.target.closest("button");if(b){kind=b.dataset.kind;render()}};
function drawDraft(){
  $("#draft").querySelectorAll("img").forEach(img=>observer.unobserve(img));
  $("#draft").replaceChildren(...draft.map((photo,i)=>{
    const item=node("div");item.append(thumbnail(photo),button("","x","移除图片",()=>{forgetDraft(photo);draft.splice(i,1);drawDraft()}));return item;
  }));
}
function openEditor(b=null){
  editing=b;draft=[...(b?.images||[])];
  $("#dialogTitle").textContent=b?"编辑随手存":"新建随手存";
  for(const key of ["title","content","note","category"])$("#"+key+"Input").value=b?.[key]||(key==="category"?category:"");
  drawDraft();editor.showModal();$("#titleInput").focus();
}
$("#addButton").onclick=()=>openEditor();
document.querySelectorAll("[data-close]").forEach(el=>el.addEventListener("click",()=>el.closest("dialog").close()));
function forgetDraft(p){if(p.id?.startsWith("shot_"))invoke("forget_shot",{id:p.id.slice(5)})}
editor.onclose=()=>{draft.forEach(forgetDraft);draft=[];drawDraft()};
$("#editorForm").onsubmit=guard(async e=>{
  e.preventDefault();
  if($("#save").disabled)return;
  const note=$("#noteInput").value,content=$("#contentInput").value;
  if(!note.trim()&&!content.trim()&&!draft.length)return showToast("请添加图片、备注或代码");
  const title=$("#titleInput").value.trim()||(note.trim()||content.trim()).split("\n")[0].slice(0,48)||"图片 "+new Date().toLocaleDateString();
  const bookmark={...editing,id:editing?.id||crypto.randomUUID(),category:$("#categoryInput").value.trim()||"通用",title,note,content,images:draft,updatedAt:Date.now()};
  $("#save").disabled=true;
  try{
    await invoke("save_bookmark",{bookmark});editor.close();
    $("#bookTab").click();category=kind=$("#searchInput").value="";
    await loadBookmarks();showToast("已保存到本机");
  }finally{$("#save").disabled=false}
});

function canAttach(){return !document.querySelector("dialog[open]")||editor.open}
function attach(images){
  if(!images.length||!canAttach())return;
  if(!editor.open)openEditor();
  draft.push(...images);drawDraft();$("#titleInput").focus();
}
function fileData(file){
  return new Promise((resolve,reject)=>{
    if(file.size>32*1024*1024)return reject("单张图片不能超过 32 兆");
    const reader=new FileReader();
    reader.onload=()=>resolve({ext:file.type.split("/")[1]||file.name.split(".").pop().toLowerCase(),data:String(reader.result).split(",")[1]});
    reader.onerror=()=>reject("读取图片失败");reader.readAsDataURL(file);
  });
}
async function takeFiles(files){
  const photos=Array.from(files).filter(f=>/^image\/(png|jpe?g|bmp|gif|webp)$/i.test(f.type));
  if(!photos.length)return showToast("请选择常用格式的图片");
  attach(await Promise.all(photos.map(fileData)));
}
$("#pick").onclick=$("#addImages").onclick=()=>$("#files").click();
$("#files").onchange=guard(async e=>{const files=[...e.target.files];e.target.value="";await takeFiles(files)});
window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(guard(async({payload})=>{
  if(!canAttach())return;
  document.body.classList.toggle("drag",["enter","over"].includes(payload.type));
  if(payload.type==="drop")attach(await invoke("load_files",{paths:payload.paths}));
}));
let pasteTimer;
document.addEventListener("paste",guard(async e=>{
  if(!canAttach()||!e.clipboardData.files.length)return;
  clearTimeout(pasteTimer);
  e.preventDefault();await takeFiles(e.clipboardData.files);
}));
document.addEventListener("keydown",e=>{
  if(e.isComposing)return;
  if(preview.open){
    if(e.key==="ArrowRight")$("#next").click();
    if(e.key==="ArrowLeft")$("#prev").click();
    return;
  }
  if(!canAttach())return;
  if(e.ctrlKey&&e.key.toLowerCase()==="v"){
    // WebView 未分发 paste 事件时读取资源管理器中的文件列表或 Windows 位图。
    clearTimeout(pasteTimer);
    pasteTimer=setTimeout(async()=>{try{attach(await invoke("clipboard_photos",{files:true}))}catch{}},150);
  }
  if(editor.open&&e.ctrlKey&&e.key==="Enter")$("#editorForm").requestSubmit();
  if(!editor.open&&e.key==="/"&&document.activeElement!==$("#searchInput")&&!$("#bookPage").hidden){e.preventDefault();$("#searchInput").focus()}
});
$("#capture").onclick=guard(()=>invoke("screenshot"));
$("#pinButton").onclick=guard(async()=>{
  const pin=$("#pinButton");
  const value=await invoke("set_always_on_top",{value:pin.getAttribute("aria-pressed")!=="true"});
  pin.setAttribute("aria-pressed",String(value));pin.title=value?"取消置顶":"置顶";
});
$("#exportButton").onclick=guard(async()=>{
  const data=[];
  for(const card of cards){
    const images=[];
    for(const photo of card.images||[])images.push({...photo,data:await invoke("read_photo",{photo,thumb:false})});
    data.push({...card,images});
  }
  const a=document.createElement("a");a.href=URL.createObjectURL(new Blob([JSON.stringify(data)],{type:"application/json"}));
  a.download="随手存-"+new Date().toISOString().slice(0,10)+".json";a.click();setTimeout(()=>URL.revokeObjectURL(a.href),30000);
});
$("#importButton").onclick=()=>$("#importInput").click();
$("#importInput").onchange=guard(async e=>{
  const file=e.target.files[0];e.target.value="";if(!file)return;
  let list;try{list=JSON.parse(await file.text())}catch{return showToast("请导入有效的书签文件")}
  if(!Array.isArray(list)||!list.every(b=>b&&typeof b.title==="string"&&(b.content||b.note||b.images?.length)))return showToast("文件格式不正确");
  if(!await confirmAction("合并导入 "+list.length+" 条？","原有内容全部保留，导入的卡片另存为新条目。"))return;
  let count=0;
  try{
    for(const b of list){
      await invoke("save_bookmark",{bookmark:{...b,id:crypto.randomUUID(),content:b.content||"",updatedAt:Number(b.updatedAt)||Date.now()}});
      count++;
    }
    showToast("已导入 "+count+" 条");
  }catch(err){showToast("已导入 "+count+" 条，后续导入停止 · "+messageText(err))}
  finally{await loadBookmarks()}
});
const defaultRepo="zamlnk/Code-Bookmark";
let offer;
$("#github").onclick=guard(async()=>{
  const saved=localStorage.getItem("repo")||defaultRepo;
  if($("#repo").value!==saved){$("#repo").value=saved;$("#repo").oninput()}
  $("#version").textContent=await window.__TAURI__.app.getVersion();$("#updates").showModal();
});
$("#repo").oninput=()=>{offer=null;$("#updateResult").hidden=$("#install").hidden=true;$("#github").className=""};
$("#reset").onclick=()=>{$("#repo").value=defaultRepo;localStorage.removeItem("repo");$("#repo").oninput()};
$("#check").onclick=guard(async()=>{
  const repo=$("#repo").value.trim();
  $("#repo").oninput();$("#updateResult").hidden=false;
  $("#message").textContent="正在连接更新服务器…";$("#notes").textContent="";
  $("#repo").disabled=$("#reset").disabled=$("#check").disabled=true;
  try{
    offer=await invoke("check_update",{repo});localStorage.setItem("repo",repo);
    $("#message").textContent=offer.status+(offer.version?" · "+offer.version:"");
    const notes=/\?{4,}/.test(offer.notes)?"仓库中的发布说明包含乱码，请查看发布页。":offer.notes;
    $("#notes").textContent=[offer.asset?.name,notes].filter(Boolean).join("\n");
    $("#install").hidden=!offer.asset;$("#github").className=offer.asset?"upgrade":"checked";
  }catch(e){$("#message").textContent=messageText(e);$("#github").className="error"}
  finally{$("#repo").disabled=$("#reset").disabled=$("#check").disabled=false}
});
$("#install").onclick=guard(async()=>{
  const repo=$("#repo").value.trim();
  if(!await confirmAction("下载并重启应用？",repo+" · "+offer.version+" · "+offer.asset.name+"。仅确认可信来源后继续。"))return;
  $("#message").textContent="正在下载并校验…";
  $("#updates").querySelectorAll("button,input").forEach(el=>el.disabled=true);
  $("#updates").oncancel=e=>e.preventDefault();
  try{await invoke("install_update",{repo,version:offer.version,id:offer.asset.id})}
  catch(err){$("#message").textContent=messageText(err)}
  finally{$("#updates").oncancel=null;$("#updates").querySelectorAll("button,input").forEach(el=>el.disabled=false)}
});
loadBookmarks().catch(showToast);
