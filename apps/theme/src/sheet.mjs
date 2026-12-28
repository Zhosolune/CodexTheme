// 页面内只持有一张独立的构造样式表，移除时不会重写原有样式。
export function updateSheet(css,owner,custom,check) {
  const key=Symbol.for('local.codex.theme.studio.sheet');
  const previous=window[key];
  const occupied=!!previous&&previous.owner!==owner;
  if(css===undefined) return {
    ready:!!document.querySelector('#root,[data-sidebar-navigation-root],[data-composer-input]'),
    login:!!document.querySelector('[data-desktop-login-surface]'),
    active:!!previous&&document.adoptedStyleSheets.includes(previous),occupied
  };
  if(occupied) return {occupied:true};
  // 管理器崩溃时由页面自行回收。旧定时器不能移除后来替换的样式。
  const remove=sheet=>{
    if(!sheet || window[key]!==sheet) return;
    clearTimeout(sheet.timer);
    sheet.panel?.dispose();
    sheet.stopDirectory?.();
    document.adoptedStyleSheets=document.adoptedStyleSheets.filter(s=>s!==sheet);
    delete window[key];
  };
  if(css===null) {
    remove(previous);
    return {restored:true};
  }
  if(!document.querySelector('#root, [data-app-shell-leading-sidebar], [data-sidebar-navigation-root], .sidebar-navigation, [data-composer-input]')) return null;
  let next=previous;
  if(!previous || previous.source!==css || !document.adoptedStyleSheets.includes(previous)){
    if(custom){
      try{check(custom)}catch(e){return {invalid:e.message}}
    }
    next=new CSSStyleSheet();
    next.replaceSync(css);
    next.source=css;
    next.owner=owner;
    document.adoptedStyleSheets=[...document.adoptedStyleSheets.filter(s=>s!==previous),next];
    previous?.panel?.dispose();
    previous?.stopDirectory?.();
    window[key]=next;
  }
  clearTimeout(previous?.timer);
  delete next.preview;
  next.renew=()=>{
    if(window[key]!==next||next.disabled||!document.adoptedStyleSheets.includes(next))return false;
    clearTimeout(next.timer);
    next.timer=setTimeout(()=>remove(next),20000);
    return true;
  };
  next.renew();
  return {active:true};
}
