/** 为常驻样式维护结构标记。只在相关节点增删或属性变化时更新，不响应焦点和悬停。 */
export function watchStructure(fileLabels,replies){
  const frame='[data-app-shell-frame]';
  const timeline='.thread-scroll-container,[data-app-action-timeline-scroll],[data-app-action-timeline]';
  const bar='[data-markdown-copy="exclude"],[data-block-actions]';
  const file='[class~="group/turn-diff-file-row"]';
  const areas=[bar,file,replies?.selector].filter(Boolean).join(',');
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
  // 只标记本轮编辑摘要的直接父容器，排除普通附件与独立的差异查看器。
  const changesRule=track('changes','[class~="group/turn-diff-header"]');

  function mark(rule,next){
    const {attr,marked}=rule;
    for(const el of marked)if(!next.has(el))el.removeAttribute(attr);
    for(const el of next)if(!el.hasAttribute(attr))el.setAttribute(attr,'');
    rule.marked=next;
  }
  function sync(rule){
    mark(rule,new Set(rule.selector?document.querySelectorAll(rule.selector):
      Array.from(document.querySelectorAll(rule.child),el=>el.parentElement)));
  }

  // 每个工具栏和文件行只检查自己的子树。侧栏和设置页插入图标时不再扫描全部历史消息。
  const local=new Map();
  function syncArea(root){
    replies?.sync(root);
    const kind=root.isConnected&&(root.matches(file)?'file':root.matches(bar)?'bar':null);
    const previous=local.get(root);
    if(previous){
      if(previous.kind===kind){previous.refresh();return}
      previous.stop();
      local.delete(root);
    }
    if(!kind)return;
    const selectors=kind==='file'?{
      'file-label':'button :is(span,div):has(> .text-default):has(> .text-codex-description)',
      'file-icon':':has(> [data-studio-file-icon])'
    }:{
      icon:'button:has(svg)',
      tools:':scope[data-block-actions] > :has(> button)'
    };
    const markers=Object.entries(selectors).map(([key,selector])=>({
      attr:'data-codex-theme-'+key,marked:new Set(),selector
    }));
    function refresh(){
      if(kind==='file')fileLabels?.sync(document,undefined,[root]);
      for(const rule of markers)mark(rule,new Set(root.querySelectorAll(rule.selector)));
    }
    const changes=new MutationObserver(refresh);
    refresh();
    const options={subtree:true,childList:true};
    if(kind==='file')Object.assign(options,{characterData:true,attributeFilter:['class','data-studio-file-icon']});
    changes.observe(root,options);
    local.set(root,{kind,refresh,stop(){
      changes.disconnect();
      for(const rule of markers)mark(rule,new Set());
    }});
  }

  const observer=new MutationObserver(records=>{
    const dirty=new Set(),changed=new Set();
    for(const {type,target,attributeName,oldValue,addedNodes,removedNodes} of records){
      if(type==='attributes'){
        switch(attributeName){
          case 'class':
            if(target.matches(changesRule.child)||oldValue?.includes('group/turn-diff-header'))dirty.add(changesRule);
            if(target.classList.contains('thread-scroll-container')||railRule.marked.has(target))dirty.add(railRule);
            if(target.matches(file)||oldValue?.includes('group/turn-diff-file-row'))changed.add(target);
            break;
          case 'data-app-shell-frame':dirty.add(frameRule);dirty.add(menuRule);break;
          case 'data-app-shell-surface-backing':dirty.add(frameRule);break;
          case 'role':dirty.add(menuRule);break;
          case 'data-markdown-text-style':case 'data-block-actions':case 'data-markdown-copy':
            changed.add(target);break;
          default:dirty.add(railRule);
        }
        continue;
      }
      for(const nodes of [addedNodes,removedNodes])for(const el of nodes){
        if(el.nodeType!==1)continue;
        if(el.matches(areas))changed.add(el);
        for(const area of el.querySelectorAll(areas))changed.add(area);
        for(const rule of rules){
          if(!dirty.has(rule)&&(el.matches(rule.child)||el.querySelector(rule.child)))dirty.add(rule);
        }
      }
    }
    for(const rule of dirty)sync(rule);
    for(const area of changed)syncArea(area);
  });
  for(const rule of rules)sync(rule);
  for(const area of document.querySelectorAll(areas))syncArea(area);
  observer.observe(document.body,{subtree:true,childList:true,attributeOldValue:true,attributeFilter:[
    'class','data-app-shell-frame','data-app-shell-surface-backing','role','data-markdown-copy','data-markdown-text-style',
    'data-block-actions','data-app-action-timeline-scroll','data-app-action-timeline','data-thread-user-message-navigation-content'
  ]});
  return ()=>{
    observer.disconnect();
    replies?.stop();
    for(const area of local.values())area.stop();
    local.clear();
    for(const {marked,attr} of rules)for(const el of marked)el.removeAttribute(attr);
  };
}
