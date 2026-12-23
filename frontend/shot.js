
function asBlob(c){return new Promise((ok,fail)=>c.toBlob(b=>b?ok(b):fail("图片过大"),"image/png"))}
function panel(){
 one("aside small").textContent=mode==="原文"?readStatus:translationStatus;
 const items=one("article");items.replaceChildren();side.hidden=false;
 for(const r of rows){
 const p=document.createElement("div");p.textContent=mode==="译文"?r.translation:r.text;
 if(mode==="对照"&&r.translation){const t=document.createElement("p");t.textContent=r.translation;p.append(t)}
 p.onclick=()=>{if(!window.getSelection().toString())copyLine(p.innerText)};items.append(p)
 }
 note=rows.map(r=>r.text).join("\n");
 for(const b of one("#panelActions").children)b.classList.toggle("active",b.textContent===mode);
 pickTool("");render()
}
for(const k of ["原文","译文","对照","复制全部","翻译","存入随手存","关闭"]){
 btn(one("#panelActions"),k,()=>{
 if(k==="关闭"){side.hidden=true;render();return}
 if(k==="存入随手存")return action("book");
 if(k==="复制全部")return copyLine([...one("article").children].map(p=>p.innerText).join("\n"));
 if(k==="翻译"||k!=="原文"&&!rows[0]?.translation)return action("translate");
 mode=k;panel()
 })
}
async function readText(trans){
 const now=epoch;
 side.hidden=true;pickTool("");
 if(trans&&rows[0]?.translation){
  mode=mode==="译文"?"原文":"译文";render();return
 }
 mode="原文";render();
 if(!rows.length){
 tip("正在提取文字…");const result=await sendImage(await asBlob(compose()),"ocr");
 if(now!==epoch)return;
 rows=result.lines;if(!rows.length)throw "未识别到文字，请扩大选区";
 readStatus=result.name+" · "+(result.ms/1000).toFixed(2)+" 秒";
 note=rows.map(r=>r.text).join("\n")
 }
 if(trans){
 tip("正在翻译文字…");const r=await bridge("translate",{lines:rows.map(row=>row.text)});
 if(now!==epoch)return;
 rows.forEach((row,i)=>row.translation=r.lines[i]);mode="译文";translationStatus=r.name+" · "+(r.ms/1000).toFixed(2)+" 秒"
 }
 one("#tip").hidden=true;
 if(trans)render();else panel()
}
let timerScroll,stopping,operation=0;
async function startLong(){
 if(long)throw "已生成长图";
 clearReading();pickTool("");scrolling=true;render();scrollBar.hidden=false;
 segments=1;stopping=false;scrollBar.querySelector("input").checked=false;
 const [x,y,w,h]=rect;const t=y*ratio,b=t+h*ratio;
 if(t<55&&innerHeight-b<55&&x*ratio<scrollBar.offsetWidth+20&&innerWidth-(x+w)*ratio<scrollBar.offsetWidth+20){
 scrolling=false;scrollBar.hidden=true;render();throw "请在选区上方或下方留出 60 像素放控制条"
 }
 position(scrollBar,t>=55||innerHeight-b>=55?x*ratio:x*ratio>scrollBar.offsetWidth+20?5:(x+w)*ratio+8,t>=55?t-53:b+8);
 const call=(action,auto=false)=>bridge("scroll_shot",{action,auto,region:rect});
 function status(n,warn=false){one("#scroll span").textContent=segments+" 段 · "+n+" 像素"+(warn?" · 请回滚少许":"")}
 status(h);
 try{await call("start")}catch(e){await endLong(false);throw e}
 async function tick(){
 if(stopping)return;
 try{
 const auto=one("#scroll input").checked,r=await call("tick",auto);
 if(stopping)return;
 if(r.added)segments++;status(r.height,r.miss>1);
 if(r.stop)return endLong(true)
 }catch(e){tip(e);return endLong(false)}
 timerScroll=setTimeout(tick,380)
 }
 timerScroll=setTimeout(tick,400)
}
async function endLong(finish){
 stopping=true;clearTimeout(timerScroll);
 const dim=await bridge("scroll_shot",{action:finish?"finish":"cancel",auto:false});
 scrolling=false;scrollBar.hidden=true;
 if(finish&&dim)await display({area,w:dim[0],h:dim[1],windows:[],action:"long",grab:0});
 else render()
}
one("#scroll button").onclick=()=>endLong(true);
one("#scroll button:last-child").onclick=()=>endLong(false);
async function closeShot(){
 discardTyping();clearReading();operation++;running=false;await bridge("dismiss");base.width=layer.width=0;selected=false;one("article").replaceChildren();rect=null;marks=[];redo=[];drag=null
}
async function action(key){
 if(key==="cancel"){if(scrolling)await endLong(false);return closeShot()}
 if(!selected||running||scrolling)return;
 const token=++operation;running=true;
 try{
 if(key==="scroll")return await startLong();
 if(key==="ocr"||key==="translate")return await readText(key==="translate");
 const blob=await asBlob(compose());
 if(token!==operation)return;
 if(key==="save")return await saveFile(blob);
 const [x,y]=rect;
 const memo=new TextEncoder().encode(key==="book"?note:"");
 await sendImage(memo.length?new Blob([memo,blob]):blob,key,{x:String(Math.round(ox+x*ratio)),y:String(Math.round(oy+y*ratio)),notesize:String(memo.length)});
 if(token===operation)await closeShot()
 }catch(e){if(token===operation)tip(e)}finally{if(token===operation)running=false}
}
function layout(){
 if(!area||!base.width)return;
 ratio=long?Math.min((innerWidth-28)/base.width,(innerHeight-28)/base.height):1/devicePixelRatio;
 ox=long?(innerWidth-base.width*ratio)/2:0;oy=long?(innerHeight-base.height*ratio)/2:0;
 position(base,ox,oy,base.width*ratio,base.height*ratio);render(false)
}
async function display(data){
 loading=true;scrolling=false;area=data.area;windowsList=data.windows;clearReading();drag=null;point=null;marks=[];redo=[];serial=1;pickTool("");
 for(const el of [box,zoom,bar,palette,typing,helpText,hint,guide,one("#tip")])el.hidden=true;
 const {w,h}=data;long=!!data.action;selected=long;document.body.classList.toggle("long",long);
 rect=long?[0,0,w,h]:null;
 const bytes=await bridge("shot_bytes");
 base.width=w;base.height=h;ctx.putImageData(new ImageData(new Uint8ClampedArray(bytes),w,h),0,0);
 layout();
 if(!selected&&data.cursor){
 const [x,y]=point=data.cursor;
 if(hit(x,y,[0,0,w,h])){rect=hover(x,y);loupe(x,y)}
 }
 render();loading=false;
 // 隐藏的 WebView 可能暂停 rAF，先绘制，再显示并记录合成帧。
 const ms=await bridge("reveal"),before=performance.now();layout();
 if(data.action!=="long")requestAnimationFrame(()=>requestAnimationFrame(()=>console.info("截屏耗时",JSON.stringify({grab:data.grab,show:ms,paint:ms+performance.now()-before,w,h}))));
 if(["ocr","translate"].includes(data.action))action(data.action)
}
window.onresize=layout;
window.__TAURI__.event.listen("shot",e=>display(e.payload).catch(async error=>{await closeShot();console.error(error)}));
