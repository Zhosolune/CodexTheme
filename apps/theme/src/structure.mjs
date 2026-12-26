/** 为常驻样式维护结构标记。只在相关节点增删或属性变化时更新，不响应焦点和悬停。 */
export function watchStructure(){
  const frame='[data-app-shell-frame]';
  const timeline='.thread-scroll-container,[data-app-action-timeline-scroll],[data-app-action-timeline]';
  const bar='[data-markdown-copy="exclude"],[data-block-actions]';
  const file='[class~="group/turn-diff-file-row"]';
  const label='.text-default,.text-codex-description';
  // 一次性查询沿用原先的结构条件，避免把它们挂到高频匹配的 CSS 规则上。
  const rules=[];
  function track(key,child,selector){
    const rule={attr:'data-codex-theme-'+key,child,selector,marked:new Set()};
    rules.push(rule);
    return rule;
  }
  const frameRule=track('framed','[data-app-shell-surface-backing="true"]',frame+':has([data-app-shell-surface-backing="true"])');
  const railRule=track('rail','[data-thread-user-message-navigation-content]',':is('+timeline+'):has([data-thread-user-message-navigation-content])');
  const menuRule=track('menubar','[role="menubar"]',frame+' > :has(> [role="menubar"])');
  const iconRule=track('icon','svg',':is('+bar+') button:has(svg)');
  const toolsRule=track('tools','button','[data-block-actions] > :has(> button)');
  const fileRule=track('file-label',label,file+' button :is(span,div):has(> .text-default):has(> .text-codex-description)');
  const fileIconRule=track('file-icon','[data-studio-file-icon]',file+' :has(> [data-studio-file-icon])');
  // 只标记本轮编辑摘要的直接父容器，排除普通附件与独立的差异查看器。
  const changesRule=track('changes','[class~="group/turn-diff-header"]');

  function sync(rule){
    const {attr,marked}=rule;
    const next=new Set(rule.selector?document.querySelectorAll(rule.selector):
      Array.from(document.querySelectorAll(rule.child),el=>el.parentElement));
    for(const el of marked)if(!next.has(el))el.removeAttribute(attr);
    for(const el of next)if(!marked.has(el))el.setAttribute(attr,'');
    rule.marked=next;
  }

  const observer=new MutationObserver(records=>{
    const dirty=new Set();
    for(const {type,target,attributeName,oldValue,addedNodes,removedNodes} of records){
      if(type==='attributes'){
        switch(attributeName){
          case 'class':
            if(target.matches(changesRule.child)||oldValue?.includes('group/turn-diff-header'))dirty.add(changesRule);
            if(target.classList.contains('thread-scroll-container')||railRule.marked.has(target))dirty.add(railRule);
            if(target.matches(file)||oldValue?.includes('group/turn-diff-file-row')){
              dirty.add(fileRule);
              dirty.add(fileIconRule);
            }else if(target.matches(label)||fileRule.marked.has(target.parentElement))dirty.add(fileRule);
            break;
          case 'data-app-shell-frame':dirty.add(frameRule);dirty.add(menuRule);break;
          case 'data-app-shell-surface-backing':dirty.add(frameRule);break;
          case 'role':dirty.add(menuRule);break;
          case 'data-block-actions':dirty.add(toolsRule);dirty.add(iconRule);break;
          case 'data-markdown-copy':dirty.add(iconRule);break;
          case 'data-studio-file-icon':dirty.add(fileIconRule);break;
          default:dirty.add(railRule);
        }
        continue;
      }
      for(const nodes of [addedNodes,removedNodes])for(const el of nodes){
        if(el.nodeType!==1)continue;
        for(const rule of rules){
          if(!dirty.has(rule)&&(el.matches(rule.child)||el.querySelector(rule.child)))dirty.add(rule);
        }
      }
    }
    for(const rule of dirty)sync(rule);
  });
  for(const rule of rules)sync(rule);
  observer.observe(document.body,{subtree:true,childList:true,attributeOldValue:true,attributeFilter:[
    'class','data-app-shell-frame','data-app-shell-surface-backing','role','data-markdown-copy','data-studio-file-icon',
    'data-block-actions','data-app-action-timeline-scroll','data-app-action-timeline','data-thread-user-message-navigation-content'
  ]});
  return ()=>{
    observer.disconnect();
    for(const {marked,attr} of rules)for(const el of marked)el.removeAttribute(attr);
  };
}
