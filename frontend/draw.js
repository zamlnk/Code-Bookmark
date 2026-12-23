// 所有标注都存原图物理像素，拖动和缩放只改显示映射。
const base=one("#screen"),ctx=base.getContext("2d",{willReadFrequently:true}),box=one("#box"),layer=one("#layer"),bar=one("#bar"),zoom=one("#zoom"),sizeTag=one("#size"),side=one("aside"),scrollBar=one("#scroll"),typing=one("#typing");
const canvas=(w,h)=>Object.assign(document.createElement("canvas"),{width:w,height:h});
const clamp=(v,a,b)=>Math.max(a,Math.min(v,b)),px=v=>v+"px";
function position(el,x,y,w=undefined,h=undefined){
 if(w!=null)Object.assign(el.style,{width:px(w),height:px(h)});
 else{x=clamp(x,5,innerWidth-el.offsetWidth-5);y=clamp(y,5,innerHeight-el.offsetHeight-5)}
 Object.assign(el.style,{left:px(x),top:px(y)})
}
let area,ratio,ox,oy,windowsList=[],rect,selected=false,tool="",marks=[],redo=[],serial=1,drag,point,color="#ff5252",rgb=false,mode="",rows=[],note="",long=false,scrolling=false,running=false,epoch=0,segments,loading=false;
let handles=[];
for(const [i,j] of [[0,0],[.5,0],[1,0],[0,.5],[1,.5],[0,1],[.5,1],[1,1]]){
 const el=document.createElement("i");box.append(el);Object.assign(el.style,{left:i*100+"%",top:j*100+"%"});handles.push({i,j,el})
}
// 每个图标共用 24 像素画布。显示名称同时用于中文气泡与屏幕阅读器。
const paths={
 矩形:"M3 5H21V19H3Z",
 椭圆:"M22 12a10 7.5 0 1 1-20 0a10 7.5 0 1 1 20 0",
 箭头:"M4 20 20 4M10 5l10-1-1 10",
 直线:"M4 20 20 4",
 画笔:"m8 14 9-11q1-1 3 1t1 3L10 16M8 14Q4 13 4 18l-2 3q9 0 8-5Z",
 马赛克:"M3 3H21V21H3ZM9 3V21M15 3V21M3 9H21M3 15H21",
 文字:"M4 8V4H20V8M12 4V20M8 20H16",
 荧光笔:"m5 13 10-10 6 6-10 10zM7 15l-4 4 2 2 4-4M12 21h9",
 序号:"M21.5 12a9.5 9.5 0 1 1-19 0a9.5 9.5 0 1 1 19 0M10 10l2.5-2v8M10 16h5",
 撤销:"M10 5 4 11l6 6M4 11h10q7 0 7 8",
 重做:"M14 5l6 6-6 6M20 11H10q-7 0-7 8",
 提取文字:"M3 9V4H8M16 4h5v5M3 15v5h5M16 20h5v-5M7 9h10M7 12h10M7 15h6",
 翻译:"M2 6h13M8 3v3M12 6Q10 14 3 17M5 9q2 4 6 6M12 21l5-12 5 12M14 17h6",
 长截图:"M8 3H4V21H8M16 3h4v18h-4M12 4v16M9 7l3-3 3 3M9 17l3 3 3-3",
 钉在屏幕上:"M13 2l9 9M14 3l-6 7-5 1 10 10 1-5 7-6M8 16l-6 6",
 存入随手存:"M5 3h14v18l-7-4-7 4zM9 10h6M12 7v6",
 保存:"M12 3v12M7 10l5 5 5-5M3 15v5h18v-5",
 取消:"M5 5l14 14M19 5 5 19",完成:"m3 12 6 6L21 5",
 清空:"M3 6h18M9 3h6M6 6l1 15h10l1-15M10 10v7M14 10v7",
 重置序号:"M4 10a8 8 0 1 1 2 8M4 4v6h6M11 11l2-2v6"
};
const hint=one("#hint"),palette=one("#colors"),picker=one("#colors input"),pen=one("#pen"),fontMenu=one("#font"),lineMode=one("#lineMode"),guide=one("#guide"),helpText=one("#textHelp");
function describe(el,label){
 el.setAttribute("aria-label",label);
 el.onpointerenter=()=>{
  const r=el.getBoundingClientRect();
  hint.textContent=label;hint.hidden=false;
  const below=r.top<hint.offsetHeight+12||(!palette.hidden&&palette.offsetTop<bar.offsetTop&&bar.contains(el));
  position(hint,r.left+(r.width-hint.offsetWidth)/2,below?r.bottom+9:r.top-hint.offsetHeight-9)
 };
 el.onpointerleave=el.onpointerdown=()=>hint.hidden=true
}
function icon(parent,name,fn,label=name){
 const b=btn(parent,"",fn);b.dataset.name=name;describe(b,label);
 b.innerHTML='<svg viewBox="0 0 24 24" aria-hidden="true"><path d="'+paths[name]+'"/>'+
 (name==="马赛克"?'<path fill="currentColor" stroke="none" d="M3 3h6v6H3zM15 3h6v6h-6zM9 9h6v6H9zM3 15h6v6H3zM15 15h6v6h-6z"/>':"")+'</svg>';
 return b
}
function divider(parent){parent.append(document.createElement("i"))}
const drawing=["矩形","椭圆","箭头","画笔","马赛克","文字","荧光笔","序号"];
for(const k of drawing)icon(bar,k,()=>pickTool(tool===k||k==="箭头"&&tool==="直线"?"":k));
divider(bar);
const undoBtn=icon(bar,"撤销",()=>historyStep(true),"撤销 (Ctrl+Z)");
const redoBtn=icon(bar,"重做",()=>historyStep(false),"重做 (Ctrl+Y)");
divider(bar);
for(const [name,key,label]of [
 ["提取文字","ocr"],["翻译","translate"],["长截图","scroll"],["钉在屏幕上","pin","钉在屏幕上 (T)"],["存入随手存","book"],
 ["保存","save","保存 (Ctrl+S)"],["取消","cancel","取消 (Esc)"],["完成","copy","完成并复制 (双击/回车)"]
]){
 if(key==="save")divider(bar);
 const b=icon(bar,name,()=>action(key),label);
 b.classList.toggle("primary",key==="copy")
}
for(const k of ["箭头","直线"])icon(lineMode,k,()=>pickTool(k));
divider(lineMode);
let stroke=4;
function chooseWidth(w){
 stroke=w;for(const b of pen.children)b.classList.toggle("on",+b.dataset.width===w)
}
for(const [w,name] of [[2,"细"],[4,"中"],[8,"粗"]]){
 const b=btn(pen,"",()=>chooseWidth(w));describe(b,name);b.dataset.width=String(w);
 const dot=document.createElement("b");dot.style.width=dot.style.height=px(+w+3);b.append(dot)
}
chooseWidth(stroke);
const swatches=one("#swatches");
divider(swatches);
function paintColor(v){
 color=picker.value=v;
 for(const b of swatches.querySelectorAll("button"))b.classList.toggle("on",b.dataset.color===v)
}
for(const [v,name] of [["#ff5252","红色"],["#ff922b","橙色"],["#ffda21","黄色"],["#07c160","绿色"],["#2685ff","蓝色"],["#9256db","紫色"],["#191919","黑色"],["#ffffff","白色"]]){
 const b=btn(swatches,"",()=>paintColor(v));b.dataset.color=v;describe(b,name);
 const dot=document.createElement("b");dot.style.background=v;b.append(dot)
}
picker.oninput=()=>paintColor(picker.value);paintColor(color);
describe(picker,"自定义颜色");describe(fontMenu,"字号");
divider(palette);
const resetBtn=icon(palette,"重置序号",()=>{serial=1;tip("下一个序号为 1")});
icon(palette,"清空",()=>{while(marks.length)redo.push(marks.pop());serial=1;render()},"清空标注");
function pickTool(k){
 tool=k;hint.hidden=true;
 for(const b of one("body").querySelectorAll("#bar button,#lineMode button")){
  const active=b.dataset.name===k||bar.contains(b)&&k==="直线"&&b.dataset.name==="箭头";
  b.classList.toggle("active",active);
  if(drawing.includes(b.dataset.name)||b.dataset.name==="直线")b.setAttribute("aria-pressed",String(active))
 }
 lineMode.hidden=!["箭头","直线"].includes(k);
 fontMenu.hidden=!["文字","序号"].includes(k);pen.hidden=!fontMenu.hidden;
 resetBtn.hidden=k!=="序号";
 if(selected&&!loading)render(false)
}
function historyStep(back){
 const [from,to]=back?[marks,redo]:[redo,marks];if(!from.length)return;
 const m=from.pop();to.push(m);if(m.kind==="序号")serial=m.number+(back?0:1);render()
}
// 优先贴在选区右下方。当上下空间不足，主栏和属性条分别避让。
function layoutTools(x,y,w,h){
 const bh=bar.offsetHeight,bottom=y+h,gap=9;
 const below=innerHeight-bottom,above=y;
 const need=bh+gap+5+(palette.hidden?0:palette.offsetHeight+5);
 const top=below>=need?bottom+gap:above>=need?y-bh-gap:
  below>=bh+14?bottom+gap:above>=bh+14?y-bh-gap:bottom-bh-gap;
 position(bar,x+w-bar.offsetWidth,top);
 undoBtn.setAttribute("aria-disabled",String(!marks.length));redoBtn.setAttribute("aria-disabled",String(!redo.length));
 if(!palette.hidden){
  const anchor=bar.querySelector(".active").getBoundingClientRect();
  const flip=bar.offsetTop>=palette.offsetHeight+10&&(top<y||bar.offsetTop+bh+palette.offsetHeight+10>innerHeight);
  position(palette,clamp(anchor.left-16,bar.offsetLeft,bar.offsetLeft+bar.offsetWidth-palette.offsetWidth),
    flip?bar.offsetTop-palette.offsetHeight-5:bar.offsetTop+bh+5)
 }
 if(top<y&&sizeTag.offsetLeft+sizeTag.offsetWidth+6>bar.offsetLeft)position(sizeTag,x,y+7);
 if(!side.hidden){
  const right=x+w+side.offsetWidth+16<innerWidth,left=x>side.offsetWidth+14;
  const sx=right?x+w+10:left?x-side.offsetWidth-10:x+w-side.offsetWidth-12;
  let sy=y+5;side.style.maxHeight="";
  if(sx<bar.offsetLeft+bar.offsetWidth&&sx+side.offsetWidth>bar.offsetLeft){
   const upper=bar.offsetTop-12,lower=innerHeight-bar.offsetTop-bh-12;
   side.style.maxHeight=px(Math.min(innerHeight*.76,Math.max(upper,lower)));
   sy=upper>=lower?Math.min(sy,bar.offsetTop-side.offsetHeight-6):Math.max(sy,bar.offsetTop+bh+8)
  }
  position(side,sx,sy)
 }
}
function draw(g,m){
 const {x,y,u,v,kind,c,width,font,points,text,number}=m,w=u-x,h=v-y;
 g.save();g.strokeStyle=g.fillStyle=c;g.lineWidth=width;g.lineJoin=g.lineCap="round";g.beginPath();
 switch(kind){
 case "矩形":g.strokeRect(x,y,w,h);break;
 case "椭圆":g.ellipse(x+w/2,y+h/2,Math.abs(w/2),Math.abs(h/2),0,0,Math.PI*2);g.stroke();break;
 case "箭头":case "直线":
 g.moveTo(x,y);g.lineTo(u,v);g.stroke();
 if(kind==="箭头"){
 const a=Math.atan2(h,w),s=width*4+8;g.beginPath();g.moveTo(u,v);
 for(const k of [-.4,.4])g.lineTo(u-s*Math.cos(a+k),v-s*Math.sin(a+k));g.fill()
 }break;
 case "画笔":case "荧光笔":
 if(kind==="荧光笔"){g.globalAlpha=.38;g.lineWidth=width*5}
 g.moveTo(x,y);for(const p of points)g.lineTo(...p);g.lineTo(u,v);g.stroke();break;
 case "文字":g.font="600 "+font+"px Microsoft Yahei";g.textBaseline="top";
 text.split("\n").forEach((s,i)=>g.fillText(s,x,y+i*font*1.3));break;
 case "序号":g.arc(x,y,font*.7,0,Math.PI*2);g.fill();g.fillStyle=c==="#ffffff"?"#222":"white";g.font="bold "+font+"px Arial";g.textAlign="center";g.textBaseline="middle";g.fillText(number,x,y+1);break;
 case "马赛克":{
 const a=Math.min(x,u),b=Math.min(y,v),s=Math.abs(w),t=Math.abs(h);if(!s||!t)break;
 const small=canvas(Math.ceil(s/(width*3)),Math.ceil(t/(width*3)));
 small.getContext("2d").drawImage(g.canvas,a,b,s,t,0,0,small.width,small.height);
 g.imageSmoothingEnabled=false;g.drawImage(small,a,b,s,t);break}
 }
 g.restore()
}
function cover(g,r){
 const {x,y,w,h}=r,counts=new Map();
 for(let i=0;i<24;i++){
 const [a,b,c]=g.getImageData(clamp(x+w*i/24,0,g.canvas.width-1),clamp(i%2?y-1:y+h+1,0,g.canvas.height-1),1,1).data;
 const k=[a,b,c].join(",");counts.set(k,(counts.get(k)||0)+1)
 }
 const key=[...counts].sort((a,b)=>b[1]-a[1])[0][0], [red,green,blue]=key.split(",").map(Number);
 g.fillStyle="rgb("+key+")";g.fillRect(x-1,y-2,w+2,h+4);
 g.fillStyle=red*.3+green*.59+blue*.11>135?"#132329":"#fff";g.textBaseline="middle";
 let f=Math.max(9,Math.floor(h*.78));
 do{g.font="600 "+f+"px Microsoft YaHei";f--}while(f>=9&&g.measureText(r.translation).width>w);
 g.fillText(r.translation,x,y+h/2,w)
}
function compose(preview=false){
 const [x,y,w,h]=rect;
 const dest=preview?layer:canvas(w,h);
 if(dest.width!==w||dest.height!==h){dest.width=w;dest.height=h}
 const g=dest.getContext("2d",{willReadFrequently:true});g.clearRect(0,0,w,h);
 if(!preview||marks.length||drag?.mark||mode==="译文")g.drawImage(base,x,y,w,h,0,0,w,h);
 if(mode==="译文")for(const r of rows)if(r.translation)cover(g,r);
 for(const m of marks)draw(g,m);if(drag?.mark)draw(g,drag.mark);
 if(preview&&!side.hidden&&mode!=="译文"){
 g.fillStyle="#26c4d025";g.strokeStyle="#11bcbd99";
 for(const r of rows){g.fillRect(r.x,r.y,r.w,r.h);g.strokeRect(r.x,r.y,r.w,r.h)}
 }
 return dest
}
function render(repaint=true){
 const translate=bar.querySelector('[data-name="翻译"]');
 translate.classList.toggle("active",mode==="译文");
 translate.setAttribute("aria-pressed",String(mode==="译文"));
 guide.hidden=selected||!!drag||scrolling;
 if(!selected)document.body.style.cursor="crosshair";
 if(!rect)return;
 const [a,b,c,d]=rect,x=ox+a*ratio,y=oy+b*ratio,w=c*ratio,h=d*ratio;
 position(box,x,y,w,h);box.hidden=false;
 for(const {el}of handles)el.hidden=!selected||scrolling;
 sizeTag.textContent=c+" × "+d;sizeTag.hidden=scrolling;position(sizeTag,x,y>36?y-34:y+6);
 bar.hidden=!selected||!!drag||scrolling;layer.hidden=!selected||scrolling;
 palette.hidden=bar.hidden||!tool;
 if(bar.hidden)hint.hidden=true;
 else layoutTools(x,y,w,h);
 if(repaint&&selected&&!scrolling)compose(true)
}
function coord(e){
 const x=clamp(Math.round((e.clientX-ox)/ratio),0,base.width),y=clamp(Math.round((e.clientY-oy)/ratio),0,base.height);
 return [x,y]
}
function loupe(x,y){
 x=Math.min(x,base.width-1);y=Math.min(y,base.height-1);
 const g=zoom.querySelector("canvas").getContext("2d");g.imageSmoothingEnabled=false;g.clearRect(0,0,195,135);
 g.drawImage(base,x-6,y-4,13,9,0,0,195,135);g.fillStyle="#07c160aa";g.fillRect(97,0,1,135);g.fillRect(0,67,195,1);
 g.strokeStyle="white";g.strokeRect(90,60,15,15);
 const vals=[...ctx.getImageData(x,y,1,1).data].slice(0,3);
 const hex="#"+vals.map(v=>v.toString(16).padStart(2,"0")).join("").toUpperCase();
 const val=rgb?"RGB("+vals.join(",")+")":hex;
 zoom.dataset.value=val;
 zoom.querySelector("div").innerHTML='坐标 ('+(area[0]+x)+', '+(area[1]+y)+')\n色值 <b style="background:'+hex+'"></b> '+val;
 zoom.hidden=false;
 const l=ox+x*ratio,t=oy+y*ratio;
 position(zoom,l+zoom.offsetWidth+25>innerWidth?l-zoom.offsetWidth-20:l+20,t+zoom.offsetHeight+25>innerHeight?t-zoom.offsetHeight-20:t+20)
}
const hit=(x,y,r)=>x>=r[0]&&x<r[0]+r[2]&&y>=r[1]&&y<r[1]+r[3];
function hover(x,y){return windowsList.find(r=>hit(x,y,r))||[0,0,base.width,base.height]}
function anchor(x,y){return handles.find(({i,j})=>Math.abs(rect[0]+i*rect[2]-x)*ratio<7&&Math.abs(rect[1]+j*rect[3]-y)*ratio<7)}
const ui=e=>e.target?.closest?.(".panel,textarea");
function shiftRect(r,x,y){return [clamp(x,0,base.width-r[2]),clamp(y,0,base.height-r[3]),r[2],r[3]]}
let readStatus="",translationStatus="";
function clearReading(){readStatus=translationStatus="";side.hidden=true;mode="";rows=[];note="";epoch++}
function markAt(x,y){
 return {kind:tool,x,y,u:x,v:y,c:color,width:stroke,font:+fontMenu.value,points:[],text:"",number:serial}
}
function commit(m){marks.push(m);redo=[];if(m.kind==="序号")serial++}
let textMark;
typing.onblur=()=>{if(!typing.hidden&&typing.value.trim()){textMark.text=typing.value;commit(textMark)}typing.hidden=helpText.hidden=true;render()};
window.onpointerdown=e=>{
 if(e.button||ui(e)||scrolling||loading||!base.width)return;
 if(!typing.hidden){typing.blur();return}
 const [x,y]=coord(e),a=selected&&anchor(x,y);
 drag={x,y,orig:rect,anchor:a,mark:null,line:null,move:false,fresh:false};
 if(a){clearReading();return}
 if(selected&&hit(x,y,rect)){
 const u=x-rect[0],v=y-rect[1];
 const row=rows.find(r=>hit(u,v,[r.x,r.y,r.w,r.h]));
 if(!tool&&row&&!side.hidden)drag.line=mode==="译文"?row.translation:row.text;
 if(!tool){drag.move=true;return}
 const m=markAt(u,v);
 if(tool==="文字"){textMark=m;drag=null;typing.hidden=false;typing.value="";typing.style.color=color;
 typing.style.fontSize=px(Math.max(12,m.font*ratio));typing.style.width=px(Math.min(320,innerWidth-12));typing.style.height=px(Math.max(70,m.font*ratio*2.7+12));
 position(typing,e.clientX-5,e.clientY-5);helpText.hidden=false;
 position(helpText,typing.offsetLeft,typing.offsetTop>35?typing.offsetTop-32:typing.offsetTop+typing.offsetHeight+3);
 typing.focus();return}
 drag.mark=m;return
 }
 if(long){drag=null;return}
 marks=[];redo=[];serial=1;clearReading();selected=false;pickTool("");rect=hover(x,y);drag.fresh=true;render()
};
window.onpointermove=e=>{
 if(scrolling||!base.width||loading)return;
 if(!drag&&ui(e)){zoom.hidden=true;return}
 const [x,y]=point=coord(e);const d=drag;
 if(!selected||d?.anchor||d?.fresh)loupe(x,y);else zoom.hidden=true;
 if(!d){
 if(!selected){rect=hover(x,y);render(false)}
 else{const a=anchor(x,y);document.body.style.cursor=a?(a.i===.5?"ns":a.j===.5?"ew":a.i===a.j?"nwse":"nesw")+"-resize":!tool&&hit(x,y,rect)?"move":"crosshair"}
 return
 }
 if(d.mark){
 d.mark.u=x-rect[0];d.mark.v=y-rect[1];d.mark.points.push([d.mark.u,d.mark.v])
 }else if(d.move){rect=shiftRect(d.orig,d.orig[0]+x-d.x,d.orig[1]+y-d.y);if(x!==d.x||y!==d.y){d.line=null;clearReading()}}
 else{
 if(d.fresh&&Math.abs(x-d.x)+Math.abs(y-d.y)<4)return;
 let l=d.x,t=d.y,r=x,b=y;
 if(d.anchor){
 const {i,j}=d.anchor,[a,c,w,h]=d.orig;l=i===0?a+w:a;t=j===0?c+h:c;
 if(i===.5)r=a+w;if(j===.5)b=c+h
 }
 rect=[Math.min(l,r,base.width-1),Math.min(t,b,base.height-1),Math.max(1,Math.abs(l-r)),Math.max(1,Math.abs(t-b))]
 }
 render()
};
window.onpointerup=e=>{
 if(e.button||!drag)return;
 if(drag.line)copyLine(drag.line);
 if(drag.mark)commit(drag.mark);selected=true;drag=null;zoom.hidden=true;render()
};
window.ondblclick=e=>{const [x,y]=coord(e);if(!ui(e)&&selected&&!tool&&hit(x,y,rect))action("copy")};
function discardTyping(){
 typing.value="";typing.hidden=helpText.hidden=true;typing.blur()
}
window.oncontextmenu=e=>{
 e.preventDefault();
 if(scrolling)return endLong(false);
 if((!selected&&!drag)||long)return action("cancel");
 discardTyping();clearReading();drag=null;selected=false;marks=[];redo=[];serial=1;pickTool("");
 operation++;running=false;one("#tip").hidden=true;
 const [x,y]=point=coord(e);rect=hover(x,y);loupe(x,y);render(false)
};
async function copyLine(text){await bridge("copy_text",{text});tip("已复制")}
window.onkeydown=async e=>{
 if(e.isComposing)return;
 const k=e.key.toLowerCase();
 if(k==="escape"){e.preventDefault();discardTyping();return action("cancel")}
 if(scrolling||loading)return;
 if(e.ctrlKey&&k==="s"&&!typing.hidden){e.preventDefault();typing.blur();return action("save")}
 if(e.target===typing){
  if(k==="enter"&&e.ctrlKey){e.preventDefault();typing.blur()}return
 }
 if(k==="shift"&&!e.repeat){rgb=!rgb;if(point&&!zoom.hidden)loupe(point[0],point[1]);return}
 if(k==="c"&&!e.ctrlKey&&!zoom.hidden)return copyLine(zoom.dataset.value);
 if(!selected||drag)return;
 if(e.ctrlKey){
  if(["y","z","s"].includes(k)){e.preventDefault();if(k==="s")action("save");else historyStep(k==="z")}
  return
 }
 if(k==="t")action("pin");
 if(k==="enter"){e.preventDefault();action("copy")}
 if(k.startsWith("arrow")){e.preventDefault();rect=shiftRect(rect,rect[0]+Number(k==="arrowright")-Number(k==="arrowleft"),rect[1]+Number(k==="arrowdown")-Number(k==="arrowup"));clearReading();render()}
};
