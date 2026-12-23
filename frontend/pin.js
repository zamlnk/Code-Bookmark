const photo=one("img"),menu=one("menu"),control=(action,value=0)=>bridge("pin_control",{action,value});
let scalePin=1,opacity=1,pinBlob;
bridge("shot_bytes").then(bytes=>{
 pinBlob=new Blob([bytes],{type:"image/png"});photo.src=URL.createObjectURL(pinBlob);
 photo.onload=()=>scalePin=innerWidth*devicePixelRatio/photo.naturalWidth
});
let startPoint;
photo.onpointerdown=e=>{menu.hidden=true;if(!e.button)startPoint=[e.clientX,e.clientY]};
photo.onpointermove=e=>{if(startPoint&&e.buttons===1&&Math.hypot(e.clientX-startPoint[0],e.clientY-startPoint[1])>3){startPoint=null;control("drag")}};
photo.ondblclick=()=>bridge("dismiss");
window.onkeydown=e=>{if(e.key==="Escape")bridge("dismiss")};
photo.onwheel=e=>{
 e.preventDefault();
 if(e.ctrlKey){opacity=Math.max(.2,Math.min(1,opacity-Math.sign(e.deltaY)*.05));control("opacity",opacity);tip("不透明度 "+Math.round(opacity*100)+"%")}
 else{scalePin=Math.max(.05,Math.min(6,scalePin*Math.exp(-e.deltaY*.001)));control("scale",scalePin);tip(Math.round(scalePin*100)+"%")}
};
window.oncontextmenu=e=>{
 e.preventDefault();menu.hidden=false;menu.style.left=Math.max(0,Math.min(innerWidth-menu.offsetWidth,e.clientX))+"px";menu.style.top=Math.max(0,Math.min(innerHeight-menu.offsetHeight,e.clientY))+"px"
};
for(const [label,key]of [["复制图片","copy"],["存入随手存","book"],["提取文字","ocr"],["翻译图片","translate"],["另存为图片","save"],["关闭贴图","close"]]){
 btn(menu,label,async()=>{
 menu.hidden=true;
 if(key==="close")return bridge("dismiss");
 if(key==="save")return saveFile(pinBlob);
 if(key==="ocr"||key==="translate")return control(key);
 await sendImage(pinBlob,key);tip(key==="copy"?"图片已复制":"已送到随手存")
 })
}