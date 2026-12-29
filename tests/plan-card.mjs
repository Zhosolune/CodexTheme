/** 仅在隔离世界运行。独立 Store 驱动显式传入已核验的滚动容器，默认仍限 Edge 夹具。 */
export function planCards(states,alive,nativeList=null){
  const scope=nativeList??document.querySelector('[data-plan-fixture]');
  if(!scope)throw Error('没有独立卡片夹具');
  if(nativeList&&!nativeList.matches('[data-app-action-timeline-scroll]'))throw Error('原生时间线不匹配');
  const mounted=new Map(),dirty=new Set();
  const counts={frames:0,draws:0,rows:0,lookups:0,removed:0};
  let frame,topFrame,observing=false;
  const visible=e=>e.checkVisibility({visibilityProperty:true,opacityProperty:true});
  const all=(e,s)=>[...e.querySelectorAll(s)];
  const unique=nodes=>nodes.length===1?nodes[0]:null;
  const same=(e,attr,value)=>e.getAttribute(attr)===value;

  // 不使用行位置或最后一条回复兜底。搜索键通常为 display:contents，测量它的外层行。
  function locate(key){
    counts.lookups++;
    const [host,thread,turn]=JSON.parse(key);
    const list=nativeList?nativeList.isConnected&&visible(nativeList)&&nativeList:
      unique(all(scope,'[data-plan-timeline]').filter(visible));
    if(!list)return;
    const owners=all(nativeList?document:scope,'[data-sidebar-archive-thread-id]').filter(e=>same(e,'data-sidebar-archive-thread-id',thread));
    // Store 将会话标识放在活动滚动容器内的隐藏占位节点上，所有标识必须一致。
    const composers=all(list,'[data-above-composer-conversation-id]').filter(e=>nativeList||visible(e));
    if(!owners.length||owners.some(e=>!same(e,'data-app-action-sidebar-thread-host-id',host))||
       !composers.length||composers.some(e=>!same(e,'data-above-composer-conversation-id',thread)))return;
    const search=unique(all(list,'[data-content-search-turn-key="'+CSS.escape(turn)+'"]').filter(e=>{
      const row=e.closest('[data-virtualized-turn]');
      return row&&same(e,'data-content-search-turn-key',turn)&&visible(row);
    }));
    const row=search?.closest('[data-virtualized-turn]');
    const indexed=search?.closest('[data-turn-key]');
    if(!indexed||!row?.contains(indexed)||!row.getBoundingClientRect().height)return;
    const transcript=unique(all(search,'[data-turn-transcript]'));
    if(!transcript||!visible(transcript))return;
    const bubble=unique(all(transcript,'[data-user-message-bubble]'));
    if(!bubble||!visible(bubble))return;
    let anchor=bubble;
    while(anchor.parentElement!==transcript)anchor=anchor.parentElement;
    for(const e of all(transcript,'[data-turn-response],[data-turn-activity-window]')){
      if(anchor.contains(e)||!(anchor.compareDocumentPosition(e)&Node.DOCUMENT_POSITION_FOLLOWING))return;
    }
    return {list,anchor};
  }

  function create(key,slot){
    const card=document.createElement('section'),button=document.createElement('button'),items=document.createElement('ol');
    card.dataset.planCard='';
    card.style.cssText='margin:0;padding:8px 12px;border:1px solid #8886;border-radius:10px;overflow-wrap:anywhere;font:14px/21px system-ui';
    button.type='button';
    button.style.cssText='font:inherit;text-align:left;background:none;color:inherit;border:0;cursor:pointer;max-width:100%;overflow-wrap:anywhere';
    items.style.cssText='margin:4px 0;padding-left:24px;white-space:pre-wrap';
    button.onclick=()=>{
      const s=states.get(key);
      if(!alive()||!s||mounted.get(key)?.card!==card)return;
      s.manual=!items.hidden;
      change(key);
    };
    card.append(button,items);
    slot.anchor.after(card);
    const view={...slot,card,items,button,prev:[]};
    mounted.set(key,view);
    return view;
  }
  function remove(key){
    const view=mounted.get(key);
    if(!view)return;
    view.button.onclick=null;
    view.card.remove();
    mounted.delete(key);
    counts.removed++;
  }
  function draw(view,s){
    const {items,button,prev}=view;
    const done=s.plan.filter(p=>p.status==='completed').length;
    const result={failed:'失败',interrupted:'中断',completed:'回复完成'}[s.end]??'执行中';
    const folded=s.manual??(s.end==='completed'&&done===s.plan.length);
    const current=s.end?'':s.plan.find(p=>p.status==='inProgress')?.step;
    const title=(folded?'▸ ':'▾ ')+result+' · '+done+'/'+s.plan.length+(current?' · '+current:'');
    if(button.textContent!==title)button.textContent=title;
    if(button.ariaExpanded!==String(!folded))button.ariaExpanded=String(!folded);
    if(items.hidden!==folded)items.hidden=folded;
    for(const [i,p] of s.plan.entries()){
      // 同帧中间态可能已替换对象，按最终显示值判断是否需要写行。
      if(prev[i]?.step===p.step&&prev[i].status===p.status)continue;
      let line=items.children[i];
      if(!line){line=document.createElement('li');items.append(line)}
      line.dataset.state=p.status;
      line.textContent=({completed:'✓ ',inProgress:'● ',pending:'○ '})[p.status]+p.step;
      counts.rows++;
    }
    while(items.children.length>s.plan.length){items.lastChild.remove();counts.rows++}
    view.prev=s.plan;
    counts.draws++;
  }

  // Store 首次恢复尚未计入卡片高度的首行时，宿主有时会把顶部推离一张卡片的高度。
  // 只在下一帧两项增量都与新增高度吻合时修正，继续滚动或输入立即放弃。
  const inputs=['wheel','touchstart','pointerdown','keydown'];
  function cancelTop(){
    if(topFrame===undefined)return;
    cancelAnimationFrame(topFrame);topFrame=undefined;
    for(const name of inputs)document.removeEventListener(name,cancelTop,true);
  }
  function checkTop(key,height){
    cancelTop();
    for(const name of inputs)document.addEventListener(name,cancelTop,{capture:true,passive:true});
    topFrame=requestAnimationFrame(()=>{
      cancelTop();
      if(!alive()||document.hidden||!nativeList.isConnected)return;
      const card=mounted.get(key)?.card;
      if(!card?.isConnected)return;
      const added=card.getBoundingClientRect().height;
      if(added>0&&Math.abs(nativeList.scrollHeight-height-added)<=1&&Math.abs(nativeList.scrollTop-added)<=1)
        nativeList.scrollTop=0;
    });
  }

  // 一帧内先读后写。Edge 夹具贴底跟随，上读只补偿视口上方卡片的高度差。
  function flush(){
    frame=undefined;
    if(!alive()||document.hidden)return;
    counts.frames++;
    const jobs=[],scrolls=new Map();
    for(const key of dirty){
      const s=states.get(key),old=mounted.get(key);
      const slot=s&&locate(key);
      const reuse=slot&&old&&old.anchor===slot.anchor&&slot.anchor.nextElementSibling===old.card;
      if(!old&&!slot)continue;
      // Store 已按虚拟行的实测高度保持阅读位置。再次补偿会导致双倍位移。
      if(nativeList){
        const top=!old&&slot&&nativeList.scrollTop<=1&&nativeList.scrollHeight>nativeList.clientHeight&&
          slot.anchor.getBoundingClientRect().top>=nativeList.getBoundingClientRect().top;
        jobs.push({key,s,slot,reuse,old,initialHeight:top?nativeList.scrollHeight:0});
        continue;
      }
      for(const list of new Set([old?.list,slot?.list])){
        if(!list||!visible(list)||scrolls.has(list))continue;
        scrolls.set(list,{top:list.scrollTop,follow:list.scrollHeight-list.clientHeight-list.scrollTop<=2,
          edge:list.getBoundingClientRect().top,delta:0});
      }
      const before=old?.card.getBoundingClientRect();
      const from=scrolls.get(old?.list),to=scrolls.get(slot?.list);
      if(from&&before.bottom<=from.edge)from.delta-=before.height;
      const above=to&&(reuse?before.bottom:slot.anchor.getBoundingClientRect().bottom)<=to.edge;
      jobs.push({key,s,slot,reuse,old,above,to});
    }
    dirty.clear();
    for(const {key,slot,reuse,old,s,initialHeight} of jobs){
      if(!reuse)remove(key);
      if(slot)draw(reuse?old:create(key,slot),s);
      if(initialHeight)checkTop(key,initialHeight);
    }
    for(const {above,to,key} of jobs)if(above)to.delta+=mounted.get(key).card.getBoundingClientRect().height;
    for(const [list,{follow,top,delta}] of scrolls){
      if(follow)list.scrollTop=list.scrollHeight;
      else if(delta)list.scrollTop=top+delta;
    }
    if(!states.size)disconnect();
  }
  function schedule(){
    if(dirty.size&&!document.hidden)frame??=requestAnimationFrame(flush);
  }
  function refresh(){
    for(const key of states.keys())dirty.add(key);
    schedule();
  }
  // 仅观察局部归属、虚拟行及锚点。忽略正文流式文本、组件自己的子树与插入操作。
  const attrs=['data-plan-timeline','data-turn-key','data-virtualized-turn','data-content-search-turn-key',
    'data-turn-transcript','data-user-message-bubble','data-sidebar-archive-thread-id',
    'data-app-action-sidebar-thread-host-id','data-above-composer-conversation-id'];
  const markers=attrs.map(a=>'['+a+']').join(',');
  const relevant=e=>e.nodeType===1&&(e.matches(markers)||e.querySelector(markers));
  const observer=new MutationObserver(changes=>{
    for(const c of changes){
      if(c.target.closest('[data-plan-card]'))continue;
      if(c.type==='attributes'&&(!['style','class'].includes(c.attributeName)||c.target.matches(markers))||
         [...c.addedNodes,...c.removedNodes].some(relevant)||
         [...c.removedNodes].some(e=>[...mounted.values()].some(v=>v.card===e))){
        refresh();break;
      }
    }
  });
  function change(key){
    if(!observing){
      // 原生虚拟行在流式回复中持续更新 style 测高，避免每次测高都重新定位全窗卡片。
      const visibility=nativeList?['hidden','inert']:['hidden','inert','style','class'];
      observer.observe(scope,{subtree:true,childList:true,attributes:true,attributeFilter:[...attrs,...visibility]});
      document.addEventListener('visibilitychange',refresh);
      observing=true;
    }
    dirty.add(key);schedule();
  }
  function disconnect(){
    cancelTop();
    observer.disconnect();
    document.removeEventListener('visibilitychange',refresh);
    observing=false;
  }
  return {change,stats:()=>({...counts,active:mounted.size,pending:dirty.size,queued:frame!==undefined||topFrame!==undefined,observing}),
    close(){
      disconnect();cancelAnimationFrame(frame);frame=undefined;dirty.clear();
      for(const key of mounted.keys())remove(key);
    }};
}
