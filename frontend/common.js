const bridge=window.__TAURI__.core.invoke;
/** @type {(s:string)=>any} */
const one=s=>document.querySelector(s);
let timeoutId;
function tip(message){
 const t=one("#tip");t.textContent=typeof message==="string"&&/[一-龥]/.test(message)?message:"操作失败，请重试";t.hidden=false;
 clearTimeout(timeoutId);timeoutId=setTimeout(()=>t.hidden=true,2800)
}
window.onunhandledrejection=e=>tip(e.reason);
function btn(parent,name,fn,style=""){
 const b=document.createElement("button");b.textContent=name;b.className=style;b.onclick=fn;parent.append(b);return b
}
async function sendImage(blob,action,headers={}){
 return bridge("output",await blob.arrayBuffer(),{headers:{action,...headers}})
}
async function saveFile(blob){
 if(await sendImage(blob,"save"))tip("图片已保存")
}
