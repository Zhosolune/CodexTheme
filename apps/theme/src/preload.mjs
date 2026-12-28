// 只在目标顶层新文档使用经服务筛选的颜色，不写正式标记。正式挂载沿用同一张表。
function preload(owner,fixture,background,foreground){
  if(window!==top)return;
  if(fixture?location.href!==fixture:location.href.split(/[?#]/)[0]!=='app://-/index.html')return;
  const key=Symbol.for('local.codex.theme.studio.sheet');
  if(window[key])return;
  const valid=color=>typeof color==='string'&&/^#[0-9a-f]{6}$/i.test(color);
  const bg=valid(background)?'background-color:'+background+'!important;--studio-chat:'+background+';':'';
  const fg=valid(foreground)?'color:'+foreground+'!important;--studio-text:'+foreground+';':'';
  if(!bg&&!fg)return;
  const sheet=new CSSStyleSheet();
  sheet.replaceSync(':root,body,#root{'+bg+fg+'}');
  sheet.owner=owner;
  sheet.source='';
  sheet.preview=true;
  document.adoptedStyleSheets=[...document.adoptedStyleSheets,sheet];
  window[key]=sheet;
  sheet.timer=setTimeout(()=>{
    if(window[key]!==sheet||!sheet.preview)return;
    document.adoptedStyleSheets=document.adoptedStyleSheets.filter(s=>s!==sheet);
    delete window[key];
  },20000);
}
