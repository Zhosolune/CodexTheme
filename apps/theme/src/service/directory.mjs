// 仅在主文档的默认世界补全已装饰文件行。事件不携带参数，路径只用于行内纯文本展示。
function installDirectory(eventName){
  if(window!==top)return false;
  // @directory-helpers
  const render=event=>{
    if(event instanceof CustomEvent||!event.bubbles)return;
    const button=event.target;
    if(!(button instanceof HTMLButtonElement)||button.ownerDocument!==document||!button.isConnected)return;
    const row=button.closest('[class~="group/turn-diff-file-row"]');
    const file=button.querySelector('.text-default');
    if(!row||!file||row.querySelector('button .text-default')!==file)return;
    const label=file.parentElement;
    if(!label.querySelector(':scope > [data-studio-file-icon]'))return;
    const name=file.textContent.trim();
    const original=label.querySelector(':scope > .text-codex-description:not([data-studio-file-dir])');
    const dir=original?.textContent.trim();
    if(!name||name.length>1024||dir?.length>32768||/[\\/\0]/.test(name))return;
    let info=null;
    try{
      const {cwd,full}=metadata(button,name);
      info=resolvePath(name,dir,cwd,full);
    }catch{/* 宿主组件变化时保留原始相对路径。 */}
    showDirectory(file,original,info);
  };
  const stop=()=>document.removeEventListener(eventName,render);
  document.addEventListener(eventName,render);
  document.addEventListener(eventName+'-stop',stop,{once:true});
  return true;
}
