/** 运行时跟随首条用户消息，结束后跟随同一轮的用时入口。按文档和回复保留交互状态。 */
export function planCards(states,alive,nativeRoot=null,inspect=null){
  const native=!!nativeRoot;
  const scope=native?document:document.querySelector('[data-plan-fixture]');
  if(!scope)throw Error('没有独立卡片夹具');
  if(native&&nativeRoot!==document&&!nativeRoot.matches('[data-app-action-timeline-scroll]'))throw Error('原生时间线不匹配');
  const sheet=document.createElement('style');
  sheet.textContent=`
    [data-plan-card],[data-plan-archive-toggle]{
      --plan-accent:var(--studio-accent,var(--app-color-background-accent,AccentColor));
    }
    [data-plan-card]{
      --plan-line:color-mix(in srgb,currentColor 13%,transparent);
      color:var(--studio-text,inherit);font:inherit;font-size:14px;line-height:1.55;
      border:1px solid var(--plan-line);border-radius:13px;min-width:0;max-width:100%;
      background:color-mix(in srgb,currentColor 3%,transparent);overflow-wrap:anywhere;
    }
    [data-plan-card] > button{
      width:100%;display:flex;align-items:center;gap:9px;padding:9px 13px;
      text-align:left;font:inherit;font-size:13px;color:inherit;cursor:pointer;
      border:0;border-radius:12px;background:none;min-width:0;
    }
    [data-plan-card]:not([data-plan-archived]) > button:hover{background:color-mix(in srgb,currentColor 5%,transparent)}
    :is([data-plan-card] > button,[data-plan-archive-toggle]):focus-visible{outline:2px solid var(--plan-accent);outline-offset:2px}
    :is([data-plan-card],[data-plan-archive-toggle]) [data-plan-icon]{display:block;flex:none;width:16px;height:16px;fill:none;stroke:currentColor;
      stroke-width:1.8;stroke-linecap:round;stroke-linejoin:round}
    [data-plan-card] > button [data-plan-icon]{opacity:.8;margin-right:-3px}
    :is([data-plan-card] > button,[data-plan-archive-toggle])[aria-expanded="false"] [data-plan-icon]{transform:rotate(-90deg)}
    [data-plan-card] > button b{font-weight:600;flex:0 1 auto;min-width:min(4em,100%)}
    [data-plan-card] > button small{font:inherit;opacity:.78;font-variant-numeric:tabular-nums;white-space:nowrap}
    [data-plan-card] > button span{white-space:nowrap;text-overflow:ellipsis;overflow:hidden;opacity:.75;min-width:0;flex:0 1 auto}
    [data-plan-card] > button span:empty{display:none}
    [data-plan-card] > button i{height:4px;border-radius:4px;margin-left:auto;flex:0 1 68px;min-width:0;
      background:linear-gradient(to right,var(--plan-accent) var(--plan-done),var(--plan-line) var(--plan-done))}
    [data-plan-card] > ol{list-style:none;margin:0 13px;padding:8px 0 10px;border-top:1px solid var(--plan-line)}
    [data-plan-card][hidden],[data-plan-card] > ol[hidden]{display:none!important}
    [data-plan-card] > ol > li{display:flex;gap:9px;align-items:flex-start;padding:3px 0;margin:0;white-space:pre-wrap}
    [data-plan-card] > ol [data-plan-icon]{margin-top:calc(.5lh - 8px)}
    [data-plan-card] [data-state="completed"]{opacity:.72}
    [data-plan-card] [data-plan-icon="pending"]{opacity:.5;stroke-width:1.4}
    [data-plan-card][data-end=""] [data-state="inProgress"]{font-weight:600}
    [data-plan-card][data-end=""] [data-plan-icon="inProgress"],[data-plan-card] [data-plan-icon="completed"]{color:var(--plan-accent)}
    @keyframes codex-theme-plan-spin{to{transform:rotate(1turn)}}
    @media (prefers-reduced-motion:no-preference){
      [data-plan-card][data-end=""] [data-plan-icon="inProgress"]{animation:codex-theme-plan-spin 1s linear infinite}
      :root:not([data-reduced-motion="true"]) :is([data-plan-card],[data-plan-archive-toggle]) [data-plan-icon="chevron"]{
        transition:transform var(--transition-duration-basic,150ms) var(--default-transition-timing-function,cubic-bezier(.4,0,.2,1));
      }
    }
    [data-plan-card][data-plan-archived]{border:0;background:none}
    [data-plan-card][data-plan-archived] > ol{
      margin:8px 0 0;padding:8px 13px 10px;border:1px solid var(--plan-line);border-radius:13px;
      background:color-mix(in srgb,currentColor 3%,transparent);
    }
    button[data-plan-archive-toggle]{
      display:inline-flex;vertical-align:top;align-items:center;gap:5px;width:auto;max-width:100%;
      padding:0 4px;border:0;border-radius:5px;background:none;box-shadow:none;cursor:pointer;
      color:var(--studio-muted,var(--color-text-tertiary,var(--color-text-secondary,inherit)));font:inherit;white-space:nowrap;
    }
    button[data-plan-archive-toggle]:hover{color:var(--studio-text,var(--color-text,CanvasText))}
    [data-turn-disclosure-button] + [data-plan-archive-toggle]{margin-inline-start:12px}
    button[data-plan-archive-toggle] :is(b,small){font:inherit;font-variant-numeric:tabular-nums;opacity:1}
    [data-plan-archive-toggle] [data-plan-icon]{order:1;opacity:.8;width:14px;height:14px}
    [data-plan-archive-toggle] :is(i,span){display:none}
  `;
  document.head.append(sheet);
  // 两种原生进度栏共用同一任务入口。只隐藏任务部分，保留旁边的变更统计与其他操作。
  const replacement=document.createElement('style');
  const active='[data-codex-theme-has-plan]';
  const fixed='[data-in-progress-fixed-content]';
  const rail=active+' '+fixed;
  const slot='.flex.max-w-full.min-w-0.shrink-0';
  // Store 的 Slot 会把交互类合并到文字容器，旧版则有独立的触发器外层。
  const progress=':is(.cursor-interaction.text-size-chat,.cursor-interaction .text-size-chat) > .whitespace-nowrap.tabular-nums';
  const trigger=slot+':has('+progress+')';
  // 独立栏可收起整个圆角壳。共享栏只收起任务所在的空槽及其分隔符，保留其他操作。
  const onlyTask=path=>`:has(${path}${slot}:first-child ${progress})`+
    `:not(:has(${path}:not(:first-child,[data-above-composer-fixed-content-portal]:empty)))`;
  const shared=active+' [data-above-composer-progress-content]'+onlyTask('> '+fixed+':only-child > ');
  replacement.textContent=`
    ${rail} ${trigger},
    ${rail} .rounded-3xl${onlyTask('> ')},
    ${shared},
    ${shared} + span.text-secondary[aria-hidden="true"],
    ${rail} ${trigger} + .flex.items-center > svg.text-secondary:first-child,
    [data-radix-popper-content-wrapper]:has(.vertical-scroll-fade-mask > .max-w-80.items-start > span.text-size-chat.max-w-72.break-words.leading-4){
      display:none!important
    }`;
  let replaced;
  function replaceNative(list){
    if(replaced===list)return;
    replaced?.removeAttribute('data-codex-theme-has-plan');
    replaced=list;
    if(list){
      list.setAttribute('data-codex-theme-has-plan','');
      document.head.append(replacement);
    }else replacement.remove();
  }
  const mounted=new Map(),dirty=new Set();
  const counts={frames:0,draws:0,rows:0,lookups:0,removed:0,clicks:0,trusted:0,repairs:0,topFixes:0};
  let frame,topFrame,observing=false,nativeList;
  const visible=e=>e.checkVisibility({visibilityProperty:true,opacityProperty:true});
  const all=(e,s)=>[...e.querySelectorAll(s)];
  const unique=nodes=>nodes.length===1?nodes[0]:null;
  const same=(e,attr,value)=>e.getAttribute(attr)===value;
  const timeline='[data-app-action-timeline-scroll]';
  const archived=s=>!!s?.end&&s.end!=='unconfirmed';
  // 服务重启后，旧快照没有终态，也可能一直等不到下一份计划。只在原生步骤栏
  // 仍能佐证同一份进度时临时恢复显示，不把推断写入实时缓存或历史库。
  let recovered;
  // 只重新核对进度。共享栏的文件统计变化不应触发已有卡片重新定位和绘制。
  const stepsChanged=new MutationObserver(()=>schedule(true));
  const inProgress=p=>p.status==='inProgress';
  function recover(list){
    stepsChanged.disconnect();
    if(!list)return;
    const pending=[];
    for(const [key,s] of states){
      if(!s.end)return;
      if(s.end!=='unconfirmed')continue;
      const index=s.plan.findIndex(inProgress);
      if(index>=0&&index===s.plan.findLastIndex(inProgress)){
        pending.push({key,index,total:s.plan.length});
      }
    }
    if(!pending.length)return;
    const labels=[];
    for(const bar of all(list,fixed)){
      // 仅观察局部进度的更新。替代样式本身会隐藏入口，不能用它的显示状态判断活动。
      stepsChanged.observe(bar,{subtree:true,childList:true,characterData:true,attributes:true,
        attributeFilter:['class','hidden','inert','aria-hidden']});
      for(const label of all(bar,slot+' '+progress)){
        if(label.closest('[hidden],[inert],[aria-hidden="true"]'))continue;
        const numbers=label.textContent.match(/\d+/g);
        if(numbers?.length!==2)return;
        labels.push(numbers.map(Number));
      }
    }
    if(!labels.length)return;
    const match=unique(pending.filter(({index,total})=>labels.every(([n,m])=>n===index+1&&m===total)));
    if(!match)return;
    // 轮次已按快照精确匹配。若还有更晚的虚拟行，步骤栏可能属于另一轮，放弃推断。
    const turn=JSON.parse(match.key)[2];
    const rows=all(list,'[data-virtualized-turn] [data-content-search-turn-key]');
    if(rows.at(-1)?.dataset.contentSearchTurnKey===turn)return match.key;
  }
  // 列表整体替换和标签切换均可能没有下一条计划。只保留当前可见的唯一列表。
  const current=()=>unique(all(scope,timeline).filter(e=>visible(e)&&!e.closest('[hidden],[inert],[aria-hidden="true"]')));
  const visibility=['hidden','inert','style','class','aria-hidden'];
  // 可见性只跟踪候选列表与祖先，不在正文每次改 style 时重新扫描文档。
  const tabs=new MutationObserver(()=>{
    if(current()!==nativeList)refresh();
  });
  function trackTabs(){
    tabs.disconnect();
    const path=new Set();
    for(const list of all(scope,timeline)){
      for(let p=list;p&&!path.has(p);p=p.parentElement)path.add(p);
    }
    for(const e of path)tabs.observe(e,{attributes:true,attributeFilter:visibility});
  }
  const waiting=new Map(),blocked=new Map();
  // 仅在定位受阻期间观察当前消息到虚拟行的显示变化，不订阅整篇正文的样式更新。
  function waitVisible(key,node,row){
    if(!native||document.hidden)return;
    const retry=()=>{dirty.add(key);schedule()};
    const watcher=new MutationObserver(retry);
    const events=new AbortController();
    for(let e=node;e&&row.contains(e);e=e.parentElement){
      watcher.observe(e,{attributes:true,attributeFilter:['style','class','data-open']});
      for(const name of ['transitionend','animationend']){
        e.addEventListener(name,event=>{if(event.target===e)retry()},{signal:events.signal});
      }
    }
    blocked.set(key,()=>{watcher.disconnect();events.abort()});
  }
  const measure=new ResizeObserver(entries=>{
    for(const {target} of entries){
      if(!target.isConnected||!target.getBoundingClientRect().height)continue;
      for(const [key,row] of waiting)if(row===target)dirty.add(key);
    }
    schedule();
  });
  function forget(key){
    blocked.get(key)?.();blocked.delete(key);
    const row=waiting.get(key);
    if(!row)return;
    waiting.delete(key);
    if(![...waiting.values()].includes(row))measure.unobserve(row);
  }

  // 不使用行位置或最后一条回复兜底。搜索键通常为 display:contents，测量它的外层行。
  function locate(key){
    counts.lookups++;
    const [host,thread,turn]=JSON.parse(key);
    const list=native?nativeList:
      unique(all(scope,'[data-plan-timeline]').filter(visible));
    if(!list)return;
    const owners=all(scope,'[data-sidebar-archive-thread-id]').filter(e=>same(e,'data-sidebar-archive-thread-id',thread));
    // Store 将会话标识放在活动滚动容器内的隐藏占位节点上，所有标识必须一致。
    const composers=all(list,'[data-above-composer-conversation-id]').filter(e=>native||visible(e));
    if(!owners.length||owners.some(e=>!same(e,'data-app-action-sidebar-thread-host-id',host))||
       !composers.length||composers.some(e=>!same(e,'data-above-composer-conversation-id',thread)))return;
    const search=unique(all(list,'[data-content-search-turn-key="'+CSS.escape(turn)+'"]').filter(e=>{
      const row=e.closest('[data-virtualized-turn]');
      return row&&same(e,'data-content-search-turn-key',turn)&&visible(row);
    }));
    const row=search?.closest('[data-virtualized-turn]');
    const indexed=search?.closest('[data-turn-key]');
    if(!indexed||!row?.contains(indexed))return;
    if(!row.getBoundingClientRect().height){
      waiting.set(key,row);measure.observe(row);return;
    }
    // 内嵌回复也可能有自己的正文和活动节点，只匹配本轮最外层的唯一正文。
    const body='[data-turn-transcript]';
    const transcript=unique(all(search,body).filter(e=>!search.contains(e.parentElement.closest(body))));
    if(!transcript)return;
    if(!visible(transcript))return waitVisible(key,transcript,row);
    // 追加指令会在同一轮产生多个气泡。仍严格校验宿主、会话、轮次和首条消息的位置。
    const bubble=all(transcript,'[data-user-message-bubble]').find(e=>e.closest(body)===transcript);
    if(!bubble)return;
    if(!visible(bubble))return waitVisible(key,bubble,row);
    let anchor=bubble;
    while(anchor.parentElement!==transcript)anchor=anchor.parentElement;
    for(const e of all(transcript,'[data-turn-response],[data-turn-activity-window]')){
      if(e.closest(body)!==transcript||e.closest('[hidden]'))continue;
      if(anchor.contains(e)||!(anchor.compareDocumentPosition(e)&Node.DOCUMENT_POSITION_FOLLOWING))return;
    }
    // 用时行可能晚于终态挂载。只认本轮主分区，排除内嵌回复、其他活动折叠项及隐藏副本。
    if(archived(states.get(key))){
      const elapsed=unique(all(transcript,'button[data-turn-disclosure-button]').filter(e=>{
        const section=e.closest('[data-turn-section]');
        return section?.dataset.turnSection==='disclosure'&&section.closest(body)===transcript&&
          e.closest(body)===transcript&&!e.closest('[hidden],[inert],[aria-hidden="true"]');
      }));
      if(elapsed)return {list,anchor:elapsed.parentElement,row,elapsed};
    }
    return {list,anchor,row};
  }

  // 只使用本地路径，图标随主题着色。状态名称由按钮和列表行向屏幕阅读器提供。
  const paths={
    chevron:'M4.5 7.5 10 13l5.5-5.5',
    completed:'M3.5 10.4 8 14.8 16.8 5.6',
    pending:'M16 10a6 6 0 1 1-12 0 6 6 0 1 1 12 0',
    inProgress:'M10 3a7 7 0 1 1-7 7'
  };
  function icon(name){
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.setAttribute('viewBox','0 0 20 20');
    svg.setAttribute('aria-hidden','true');
    svg.dataset.planIcon=name;
    const path=document.createElementNS(svg.namespaceURI,'path');
    path.setAttribute('d',paths[name]);
    svg.append(path);
    return svg;
  }

  function create(key,slot){
    const card=document.createElement('section'),button=document.createElement('button'),items=document.createElement('ol');
    card.dataset.planCard='';
    button.type='button';
    items.id='plan-'+crypto.getRandomValues(new Uint32Array(3)).join('-');
    button.setAttribute('aria-controls',items.id);
    const label=document.createElement('b'),count=document.createElement('small');
    const summary=document.createElement('span'),track=document.createElement('i');
    track.ariaHidden='true';
    button.append(icon('chevron'),label,count,summary,track);
    button.onclick=event=>{
      const s=states.get(key);
      if(!alive()||!s||mounted.get(key)?.card!==card||!card.isConnected)return;
      if(native&&current()!==slot.list)return;
      counts.clicks++;
      if(event.isTrusted)counts.trusted++;
      // 同帧点击读取内存中的最新选择，不能依据尚未刷新的 DOM 反推。
      s.manual=!(s.manual??items.hidden);
      change(key);
    };
    // 原生按钮继续排在第一位，两个入口分别响应点击。步骤卡片独占下一行。
    if(slot.elapsed)slot.elapsed.after(button);
    else card.append(button);
    card.append(items);
    slot.anchor.after(card);
    const view={...slot,card,items,button,label,count,summary,track,prev:[]};
    mounted.set(key,view);
    return view;
  }
  function remove(key){
    const view=mounted.get(key);
    if(!view)return;
    view.button.onclick=null;
    if(view.elapsed)view.button.remove();
    view.card.remove();
    mounted.delete(key);
    counts.removed++;
  }
  function draw(view,s){
    const {items,button,prev}=view;
    const done=s.plan.filter(p=>p.status==='completed').length;
    const result={failed:'失败',interrupted:'中断',completed:'回复完成',unconfirmed:'待确认'}[s.end]??'执行中';
    const folded=s.manual??(s.end==='completed'&&done===s.plan.length);
    view.folded=folded;
    const title=s.end==='unconfirmed'?'任务清单 · 待确认':'任务清单';
    const count=done+'/'+s.plan.length;
    const summary=folded&&!s.end?s.plan.find(p=>p.status==='inProgress')?.step??'':'';
    if(view.card.dataset.end!==(s.end??'')){
      view.card.dataset.end=s.end??'';
      view.card.toggleAttribute('data-plan-archived',archived(s));
      button.toggleAttribute('data-plan-archive-toggle',archived(s));
      if(archived(s)&&s.end!=='completed')button.title=result;
    }
    if(view.elapsed&&view.card.hidden!==folded)view.card.hidden=folded;
    if(view.label.textContent!==title)view.label.textContent=title;
    if(view.count.textContent!==count){
      view.count.textContent=count;
      view.track.style.setProperty('--plan-done',(done/s.plan.length*100)+'%');
    }
    if(view.summary.textContent!==summary)view.summary.textContent=summary;
    const label='任务清单，'+result+'，已完成 '+done+' 项，共 '+s.plan.length+' 项'+(summary?'，'+summary:'');
    if(button.ariaLabel!==label)button.ariaLabel=label;
    if(button.ariaExpanded!==String(!folded))button.ariaExpanded=String(!folded);
    if(items.hidden!==folded)items.hidden=folded;
    for(const [i,p] of s.plan.entries()){
      // 同帧中间态可能已替换对象，按最终显示值判断是否需要写行。
      if(prev[i]?.step===p.step&&prev[i].status===p.status)continue;
      let line=items.children[i];
      if(!line){line=document.createElement('li');items.append(line)}
      line.dataset.state=p.status;
      line.ariaLabel=({completed:'已完成',inProgress:'进行中',pending:'待处理'})[p.status]+'，'+p.step;
      if(prev[i]?.status===p.status)line.lastChild.data=p.step;
      else line.replaceChildren(icon(p.status),document.createTextNode(p.step));
      counts.rows++;
    }
    while(items.children.length>s.plan.length){items.lastChild.remove();counts.rows++}
    view.prev=s.plan;
    counts.draws++;
  }

  // Store 首次恢复尚未计入卡片高度的首行时，宿主有时会把顶部推离一张卡片的高度。
  // 最迟在下一帧检查两项增量，均与新增高度吻合时才修正，用户输入立即取消。
  const inputs=['wheel','touchstart','pointerdown','keydown'];
  function cancelTop(){
    if(topFrame===undefined)return;
    cancelAnimationFrame(topFrame);topFrame=undefined;
    topCheck=undefined;
    topObserver.disconnect();
    for(const name of inputs)document.removeEventListener(name,cancelTop,true);
  }
  // 宿主在测高后同步更新虚拟行。优先在同次布局的观察回调纠正，下一帧只作兜底。
  let topCheck;
  const topObserver=new MutationObserver(()=>topCheck?.());
  function checkTop(key,height){
    cancelTop();
    const list=nativeList;
    for(const name of inputs)document.addEventListener(name,cancelTop,{capture:true,passive:true});
    topCheck=()=>{
      if(!alive()||document.hidden||!list.isConnected||list!==nativeList)return;
      const card=mounted.get(key)?.card;
      if(!card?.isConnected)return;
      const added=card.getBoundingClientRect().height;
      if(added>0&&Math.abs(list.scrollHeight-height-added)<=1&&Math.abs(list.scrollTop-added)<=1){
        list.scrollTop=0;counts.topFixes++;cancelTop();
      }
    };
    topObserver.observe(list,{childList:true,subtree:true,attributes:true,attributeFilter:['style']});
    topFrame=requestAnimationFrame(()=>{topCheck?.();cancelTop()});
  }

  // 一帧内先读后写。Edge 夹具贴底跟随，上读只补偿视口上方卡片的高度差。
  function flush(){
    frame=undefined;
    if(!alive()||document.hidden)return;
    if(native)nativeList=current();
    if(inspect)inspect(nativeList);
    if(native){
      const next=recover(nativeList);
      if(next!==recovered){
        if(recovered)dirty.add(recovered);
        if(next)dirty.add(next);
        recovered=next;
      }
    }
    counts.frames++;
    const jobs=[],scrolls=new Map();
    for(const key of dirty){
      forget(key);
      const s=states.get(key),old=mounted.get(key);
      const slot=s&&locate(key);
      const reuse=slot&&old&&old.anchor===slot.anchor&&slot.anchor.nextElementSibling===old.card&&
        old.elapsed===slot.elapsed&&(!slot.elapsed||slot.elapsed.nextElementSibling===old.button);
      if(!old&&!slot)continue;
      // Store 已按虚拟行的实测高度保持阅读位置。再次补偿会导致双倍位移。
      if(native){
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
      const refocus=!reuse&&old?.button===document.activeElement;
      if(!reuse)remove(key);
      if(slot){
        const view=reuse?old:create(key,slot);
        draw(view,key===recovered?{...s,end:null}:s);
        if(refocus)view.button.focus({preventScroll:true});
      }
      if(initialHeight)checkTop(key,initialHeight);
    }
    if(native)replaceNative([...mounted].some(([key,v])=>v.list===nativeList&&
      (!states.get(key)?.end||key===recovered)&&v.card.isConnected&&visible(v.card))?nativeList:null);
    for(const {above,to,key} of jobs)if(above)to.delta+=mounted.get(key).card.getBoundingClientRect().height;
    for(const [list,{follow,top,delta}] of scrolls){
      if(follow)list.scrollTop=list.scrollHeight;
      else if(delta)list.scrollTop=top+delta;
    }
    if(!inspect&&!states.size)disconnect();
  }
  function schedule(checkSteps=false){
    if((dirty.size||inspect||checkSteps)&&!document.hidden)frame??=requestAnimationFrame(flush);
  }
  function refresh(){
    // 后台文档可能长期没有 rAF。旧时间线先解除绑定，新的绘制等恢复可见。
    if(native&&document.hidden){
      cancelTop();
      nativeList=current();
      for(const [key,v] of mounted){
        if(v.list!==nativeList||!v.card.isConnected||locate(key)?.anchor!==v.anchor)remove(key);
      }
      for(const [key,row] of waiting)if(!nativeList?.contains(row))forget(key);
    }
    for(const key of states.keys())dirty.add(key);
    schedule();
  }
  // 后台可能积累了多份快照，恢复时先落最后一份，避免排在旧的采样回调之后。
  function visibilityChanged(){
    if(document.hidden){
      cancelAnimationFrame(frame);frame=undefined;
      refresh();
    }else if(native&&alive()){
      cancelAnimationFrame(frame);frame=undefined;
      for(const key of states.keys())dirty.add(key);
      if(dirty.size||inspect)flush();
    }else refresh();
  }
  // 仅观察局部归属、虚拟行及锚点。忽略正文流式文本、组件自己的子树与插入操作。
  const attrs=['data-plan-timeline','data-app-action-timeline-scroll','data-in-progress-fixed-content','data-turn-key','data-virtualized-turn','data-content-search-turn-key',
    'data-turn-section','data-turn-disclosure-button',
    'data-turn-transcript','data-user-message-bubble','data-turn-response','data-turn-activity-window','data-sidebar-archive-thread-id',
    'data-app-action-sidebar-thread-host-id','data-above-composer-conversation-id'];
  const markers=attrs.map(a=>'['+a+']').join(',');
  const relevant=e=>e.nodeType===1&&(e.matches(markers)||e.querySelector(markers));
  const rootChanged=e=>e.nodeType===1&&(e.matches(timeline)||e.querySelector(timeline));
  const observer=new MutationObserver(changes=>{
    let structural=false,roots=false;
    for(const c of changes){
      if(c.target.closest?.('[data-plan-card]')){
        if(c.attributeName==='hidden')for(const [key,v] of mounted){
          if(v.items===c.target&&v.folded!==v.items.hidden){counts.repairs++;change(key)}
        }
        continue;
      }
      if(native&&!roots&&(c.attributeName==='data-app-action-timeline-scroll'||
        [...c.addedNodes,...c.removedNodes].some(rootChanged)))roots=true;
      if(structural)continue;
      if(c.type==='attributes'&&(!['style','class','aria-hidden'].includes(c.attributeName)||c.target.matches(markers))||
         [...c.addedNodes,...c.removedNodes].some(relevant)||
         [...c.removedNodes].some(e=>[...mounted.values()].some(v=>v.card===e||v.button===e))){
        structural=true;
      }
    }
    if(roots)trackTabs();
    if(structural)refresh();
  });
  function observe(){
    if(!observing){
      if(native)trackTabs();
      observer.observe(scope,{subtree:true,childList:true,attributes:true,attributeFilter:[...attrs,...(native?['hidden','inert','aria-hidden']:visibility)]});
      document.addEventListener('visibilitychange',visibilityChanged);
      observing=true;
    }
  }
  function change(key){
    observe();dirty.add(key);schedule();
    if(document.hidden&&!states.has(key)){
      remove(key);forget(key);dirty.delete(key);
      if(!inspect&&!states.size)disconnect();
    }
  }
  function disconnect(){
    replaceNative(null);
    stepsChanged.disconnect();recovered=undefined;
    cancelTop();
    measure.disconnect();waiting.clear();nativeList=null;
    for(const release of blocked.values())release();
    blocked.clear();
    observer.disconnect();tabs.disconnect();
    document.removeEventListener('visibilitychange',visibilityChanged);
    observing=false;
  }
  if(inspect){observe();schedule()}
  return {change,stats:()=>({...counts,active:mounted.size,waiting:waiting.size,pending:dirty.size,queued:frame!==undefined||topFrame!==undefined,observing}),
    close(){
      sheet.remove();disconnect();cancelAnimationFrame(frame);frame=undefined;dirty.clear();
      for(const key of mounted.keys())remove(key);
    }};
}
