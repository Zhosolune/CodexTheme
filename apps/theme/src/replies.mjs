/** 在助手回答内部跟踪相邻块。外层负责发现回答的挂载、复用与卸载。 */
export function createReplyTracker(){
  const selector='[data-markdown-text-style="assistant-message"]';
  const attr='data-codex-theme-next';
  const blocks='p,ul,ol';
  const roots=new Map();
  const kinds={P:'p',UL:'list',OL:'list',BLOCKQUOTE:'quote',HR:'hr'};

  // 同一个宿主可能同时满足标签和属性条件，保留全部匹配供局部主题选择。
  function update(el){
    if(!el?.matches(blocks))return;
    const next=el.nextElementSibling;
    const tokens=[];
    if(next&&el.isConnected&&el.parentElement.closest(selector)){
      if(kinds[next.tagName])tokens.push(kinds[next.tagName]);
      if(next.matches('[data-code-block],[class*="CodeViewport-"]'))tokens.push('code');
      if(next.hasAttribute('data-markdown-table'))tokens.push('table');
    }
    const value=tokens.join(' ');
    if(!value)el.removeAttribute(attr);
    else if(el.getAttribute(attr)!==value)el.setAttribute(attr,value);
  }

  // 忽略纯文本流式更新。元素插入或移除只会改变前一元素的后继以及新子树内部的关系。
  function changed(records){
    const dirty=new Set();
    for(const record of records){
      const {type,target,addedNodes,removedNodes,previousSibling,nextSibling}=record;
      if(type==='attributes'){
        dirty.add(target.previousElementSibling);
        continue;
      }
      let structural=false;
      for(const nodes of [addedNodes,removedNodes])for(const node of nodes){
        if(node.nodeType!==1)continue;
        structural=true;
        dirty.add(node);
        for(const el of node.querySelectorAll(blocks))dirty.add(el);
      }
      if(structural){
        // 一批流式更新可能同时移走空白或注释，通过仍在原位置的边界找回前一个块。
        if(previousSibling?.parentNode===target){
          dirty.add(previousSibling.nodeType===1?previousSibling:previousSibling.previousElementSibling);
        }else if(nextSibling?.parentNode===target)dirty.add(nextSibling.previousElementSibling);
        else if(!nextSibling)dirty.add(target.lastElementChild);
        else if(previousSibling)for(const el of target.children)dirty.add(el);
      }
    }
    for(const el of dirty)update(el);
  }

  function sync(root){
    const active=root.isConnected&&root.matches(selector);
    if(active===roots.has(root))return;
    if(active){
      const observer=new MutationObserver(changed);
      observer.observe(root,{subtree:true,childList:true,attributeFilter:['class','data-code-block','data-markdown-table']});
      roots.set(root,observer);
    }else{
      const observer=roots.get(root);
      const pending=observer.takeRecords();
      observer.disconnect();
      roots.delete(root);
      changed(pending);
    }
    for(const el of root.querySelectorAll(blocks))update(el);
  }

  function stop(){
    for(const [root,observer] of roots){
      const pending=observer.takeRecords();
      observer.disconnect();
      changed(pending);
      for(const el of root.querySelectorAll('['+attr+']'))el.removeAttribute(attr);
    }
    roots.clear();
  }
  return {selector,sync,stop};
}
