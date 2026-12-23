const prefNames=["shortcut","engine","channel","language","base","model","key"];
function getPrefs(){return Object.fromEntries(prefNames.map(k=>[k,$("#"+k).value.trim()]))}
function prefStatus(msg){$("#prefStatus").textContent=String(msg)}
$("#settings").onclick=guard(async()=>{
 const {config,masked,ready,status}=await invoke("preferences");
 for(const k of prefNames)$("#"+k).value=config[k];
 $("#key").placeholder=masked?"•••••• 已保存":"未设置";
 $("#engineState").textContent=ready?"高精度模型就绪":"未找到模型，将用系统识屏";
 $("#keyState").textContent=status;
 prefStatus("");$("#prefs").showModal()
});
$("#prefs").onclose=()=>$("#key").value="";
$("#savePrefs").onclick=async()=>{
 try{await invoke("preferences",{data:getPrefs()});$("#prefs").close();showToast("截图设置已保存")}catch(e){prefStatus(messageText(e))}
};
$("#testApi").onclick=async()=>{
 prefStatus("正在翻译测试菜单…");
 try{const r=await invoke("translate",{data:getPrefs(),lines:["Save Changes","Rendering Settings"]});prefStatus(r.lines.join(" · ")+" · "+(r.ms/1000).toFixed(2)+" 秒")}catch(e){prefStatus(messageText(e))}
};
async function changeShortcut(shortcut){
 const input=$("#shortcut");
 try{
  const r=await invoke("preferences",{shortcut});
  if(input.value===shortcut)$("#keyState").textContent=r.status;
  input.value=r.config.shortcut
 }catch(e){$("#keyState").textContent=messageText(e)}
}
$("#shortcut").onkeydown=e=>{
 if(["Tab","Escape"].includes(e.key))return;
 e.preventDefault();e.stopPropagation();
 if(e.repeat||["Control","Shift","Meta","Alt"].includes(e.key))return;
 const key=e.code.replace(/^(Key|Digit)/,"");
 const mods=[e.ctrlKey&&"Ctrl",e.altKey&&"Alt",e.shiftKey&&"Shift",e.metaKey&&"Win"].filter(Boolean);
 if(!/^F([1-9]|1\d|2[0-4])$/.test(key)&&(!mods.length||! /^[A-Z0-9]$/.test(key))){
  $("#keyState").textContent="请按组合键或功能键，例如 Ctrl+Shift+S 或 F8";return
 }
 changeShortcut([...mods,key].join("+"))
};
$("#clearKey").onclick=()=>changeShortcut("");
$("#resetKey").onclick=()=>changeShortcut("Alt+Q");
window.__TAURI__.event.listen("key-status",e=>{
 $("#keyState").textContent=e.payload;
 if(!$("#prefs").open)showToast(e.payload)
});
invoke("preferences").then(r=>{if(r.status.includes("占用"))showToast(r.status)});
window.__TAURI__.event.listen("attach-shot",e=>{
 if(!canAttach())$("dialog[open]")?.close();
 attach([{id:"shot_"+e.payload.id,ext:"png"}]);
 if(e.payload.note)$("#noteInput").value=[$("#noteInput").value,e.payload.note].filter(Boolean).join("\n");
 $("#titleInput").focus()
});
