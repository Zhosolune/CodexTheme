/** 仅运行于隔离世界。保留有限的实时状态，只读取已挂载且归属明确的回复。 */
export function planView(epoch,alive,render){
  const send=data=>window.__codexThemeBridge('plans:'+epoch+':'+JSON.stringify(data));
  const display=new Map(),live=new Map(),manual=new Map(),pending=new Map(),late=new Map();
  const valid=(x,n)=>typeof x==='string'&&x.length<=n&&!!x.trim();
  const all=(root,selector)=>[...root.querySelectorAll(selector)];
  const keyOf=(host,thread,turn)=>JSON.stringify([host,thread,turn]);
  let serial=0,active=new Set(),bytes=0,paused=false;
  const cards=render(display,alive,document,inspect);

  function remember(key,row){
    if(row?.manual===undefined)return;
    manual.delete(key);manual.set(key,row.manual);
    if(manual.size>64)manual.delete(manual.keys().next().value);
  }
  function show(key,row){
    const old=display.get(key);
    remember(key,old);
    if(row?.plan.length&&active.has(key)){
      row.manual=manual.get(key);
      display.set(key,row);
    }else if(!display.delete(key))return;
    cards.change(key);
  }
  function evict(key){
    const row=live.get(key);
    if(row){bytes-=row.size;live.delete(key)}
  }

  // 只在结构变化时核对侧栏、输入区、虚拟行三个锚点。包含宿主预渲染的缓冲行。
  function inspect(list){
    const ids=list?all(list,'[data-above-composer-conversation-id]'):[];
    const thread=ids[0]?.dataset.aboveComposerConversationId;
    const owners=valid(thread,100)?all(document,'[data-sidebar-archive-thread-id="'+CSS.escape(thread)+'"]'):[];
    const host=owners[0]?.dataset.appActionSidebarThreadHostId;
    const next=new Set(),missing=[];
    if(valid(host,64)&&owners.every(n=>n.dataset.appActionSidebarThreadHostId===host)&&
        ids.every(n=>n.dataset.aboveComposerConversationId===thread)){
      for(const el of all(list,'[data-virtualized-turn] [data-content-search-turn-key]')){
        const turn=el.dataset.contentSearchTurnKey;
        if(!valid(turn,100))continue;
        const key=keyOf(host,thread,turn);
        if(next.has(key))continue;
        next.add(key);
        if(!active.has(key))missing.push(turn);
      }
    }
    for(const key of active)if(!next.has(key)){
      show(key,null);late.delete(key);
    }
    active=next;
    for(const [id,keys] of pending){
      for(const key of keys)if(!active.has(key))keys.delete(key);
      if(!keys.size)pending.delete(id);
    }
    for(const turn of missing){
      const key=keyOf(host,thread,turn);
      if(live.has(key))show(key,live.get(key));
    }
    for(let i=0;i<missing.length;i+=32){
      const turns=missing.slice(i,i+32),id=++serial;
      pending.set(id,new Set(turns.map(turn=>keyOf(host,thread,turn))));
      if(pending.size>8)pending.delete(pending.keys().next().value);
      if(!paused)send({op:'read',id,host,thread,turns});
    }
  }

  function update({host,thread,turn,plan,end}){
    const key=keyOf(host,thread,turn),old=live.get(key)??display.get(key);
    if(old?.end&&old.end!=='unconfirmed')return;
    if(end){
      // 终态可能先于冷启动查询。只为在途的可见键保留，不为普通回复创建记录。
      if(!old){
        if([...pending.values()].some(keys=>keys.has(key)))late.set(key,end);
        return;
      }
      if(!old.plan.length)return;
      plan=old.plan;
    }
    const text=JSON.stringify(plan);
    if(!end&&old?.end==null&&old&&text===JSON.stringify(old.plan))return;
    const size=new TextEncoder().encode(text).length;
    evict(key);
    while(live.size>=32||bytes+size>262144){
      const victim=[...live.keys()].find(k=>live.get(k).end&&!active.has(k))??
        [...live.keys()].find(k=>!active.has(k))??live.keys().next().value;
      if(!victim)return;
      evict(victim);
    }
    const row={plan,end,size,unsaved:paused};
    bytes+=size;live.set(key,row);
    if(!paused)send({op:'save',host,thread,turn,plan,end});
    show(key,row);
  }

  // 复用现有容量限制。只补交断开期间变动的最新快照，以及仍在当前列表的在途查询。
  function reconnect(){
    paused=false;
    for(const [key,row] of live){
      if(!row.unsaved)continue;
      const [host,thread,turn]=JSON.parse(key);
      send({op:'save',host,thread,turn,plan:row.plan,end:row.end});
      row.unsaved=false;
    }
    for(const [id,keys] of pending){
      const rows=[...keys].map(key=>JSON.parse(key));
      const [host,thread]=rows[0];
      send({op:'read',id,host,thread,turns:rows.map(r=>r[2])});
    }
  }

  function restore(id,rows){
    const keys=pending.get(id);
    if(!keys||!alive())return false;
    pending.delete(id);
    for(const key of keys){
      const [host,thread,turn]=JSON.parse(key);
      const row=rows?.find(r=>r.turn===turn);
      // 已确认的终态不可回退，实时变化（含撤回）优先于历史中的未决进度。
      if(row?.plan.length&&(row.end||!live.has(key))){
        if(row.end)evict(key);
        show(key,{plan:row.plan,end:row.end??'unconfirmed'});
        if(!row.end&&late.has(key))update({host,thread,turn,end:late.get(key)});
      }
      late.delete(key);
    }
    return true;
  }
  return {update,restore,pause(){paused=true},reconnect,close(){
    cards.close();active.clear();display.clear();live.clear();pending.clear();manual.clear();late.clear();
  }};
}
