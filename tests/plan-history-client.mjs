import assert from 'node:assert/strict';
import {planCards} from './plan-card.mjs';
import {store} from './plan-store.mjs';

// 隔离世界保存当前可见的历史记录。历史不污染双世界的实时接收计数和容量。
function mountHistory(render){
  const trial=window.__themePlanTrial;
  const display=new Map(),manual=new Map();
  let active,renderer,live,observer,seq=0;
  function bind(states,alive){
    live=states;
    renderer=render(display,alive);
    return {
      change(key){
        if(display.get(key)?.sealed)return;
        const row=live.get(key);
        if(row)display.set(key,row);else display.delete(key);
        renderer.change(key);
      },
      stats:renderer.stats,
      finishHistory(key,status){
        const row=display.get(key);
        if(!row?.history||row.end!=='unconfirmed')return;
        if(status)row.end=status;
        else display.delete(key);
        renderer.change(key);
        return {row:status?row:undefined};
      },
      close(){observer?.disconnect();renderer.close();display.clear();manual.clear();delete window.historyView}
    };
  }
  const accepted=trial.mount(bind,(key,row)=>{
    if(display.get(key)?.sealed)return;
    if(row?.history&&row.end!=='unconfirmed')row.sealed=true;
    const [host,thread,turn]=JSON.parse(key);
    window.historySnapshot(JSON.stringify({host,thread,turn,plan:row?.plan??[],end:row?.end??null}));
  });
  if(!accepted)return false;
  window.historyView={
    // 选中不同会话、切换可见行或等待查询时均可继续接收实时变化。
    begin(host,thread){
      active=[host,thread];
      return ++seq;
    },
    restore(id,rows){
      if(seq!==id||window.__themePlanTrial!==trial)return false;
      // 只在查询确认后一次替换。手动选择按本窗的完整键记忆，不写入共享历史。
      for(const [k,v] of display)if(v.history){
        if(v.manual!==undefined){
          manual.delete(k);manual.set(k,v.manual);
          if(manual.size>64)manual.delete(manual.keys().next().value);
        }
        display.delete(k);renderer.change(k);
      }
      for(const row of rows){
        const k=JSON.stringify([...active,row.turn]);
        if(!row.plan.length||(!row.end&&live.has(k)))continue;
        display.set(k,{plan:row.plan,end:row.end??'unconfirmed',history:true,sealed:!!row.end,manual:manual.get(k)});
        renderer.change(k);
      }
      return true;
    },
    // 冷启夹具仅上报实际可见的回复键。相同视口下插入卡片不触发二次读取。
    observe(){
      const root=document.querySelector('[data-plan-fixture]');
      let previous;
      const update=()=>{
        const list=root.querySelector('[data-plan-timeline]');
        const owner=root.querySelector('[data-sidebar-archive-thread-id]');
        if(!list||owner?.dataset.appActionSidebarThreadHostId!=='local')return;
        const thread=owner.dataset.sidebarArchiveThreadId;
        const ids=[...list.querySelectorAll('[data-above-composer-conversation-id]')];
        if(!ids.length||ids.some(e=>e.dataset.aboveComposerConversationId!==thread))return;
        const box=list.getBoundingClientRect(),turns=[];
        for(const row of list.querySelectorAll('[data-virtualized-turn]')){
          const rect=row.getBoundingClientRect();
          if(!rect.height||rect.top>=box.bottom||rect.bottom<=box.top)continue;
          const turn=row.querySelector('[data-content-search-turn-key]')?.dataset.contentSearchTurnKey;
          if(turn)turns.push(turn);
        }
        const request=JSON.stringify({thread,turns:turns.slice(-32)});
        if(request!==previous){previous=request;window.historyViewport(request)}
      };
      const row='[data-virtualized-turn],[data-plan-timeline]';
      observer=new MutationObserver(records=>{
        if(records.some(r=>[...r.addedNodes,...r.removedNodes].some(n=>n.matches?.(row)||n.querySelector?.(row))))update();
      });
      observer.observe(root,{subtree:true,childList:true});
      update();
    }
  };
  return true;
}

/** 用独立 CDP 会话连接已核验的测试页面与测试服务，串行落库，终态提前排空。 */
export async function connectHistory(page,child){
  await page.waitForFunction(()=>!!window.__themePlanTrial);
  const session=await page.context().newCDPSession(page);
  const {frameTree:{frame}}=await session.send('Page.getFrameTree');
  const {executionContextId:contextId}=await session.send('Page.createIsolatedWorld',{worldName:'CodexTheme',frameId:frame.id});
  async function call(expression){
    const {result,exceptionDetails}=await session.send('Runtime.evaluate',{contextId,expression,returnByValue:true});
    assert.ok(!exceptionDetails,exceptionDetails?.exception?.description?.split('\n')[0]);
    return result.value;
  }
  const db=store(child);
  const versions=new Map(),pending=new Map(),inflight=new Set();
  const metrics={events:0,batches:0,rows:0,errors:0,reads:0,commits:[]};
  let timer,chain=Promise.resolve(),closed=false;
  const key=(scope,turn)=>JSON.stringify([scope.host,scope.thread,turn]);
  async function read(scope,turns){
    const r=await db.send({...scope,op:'read',turns});
    assert.ok(!r.error,'查询失败');
    metrics.reads++;
    for(const turn of turns)if(!versions.has(key(scope,turn)))versions.set(key(scope,turn),0);
    for(const row of r.data){
      const k=key(scope,row.turn);
      versions.set(k,Math.max(versions.get(k),row.revision));
    }
    return r.data;
  }
  // 版本取自已确认的快照。失败时保留待写内容，由下一次事件或显式重试驱动。
  async function commit(){
    while(pending.size){
      const {host,thread}=pending.values().next().value;
      const scope={host,thread};
      const group=[...pending].filter(([,v])=>v.host===host&&v.thread===thread).slice(0,32);
      const unknown=group.filter(([k])=>!versions.has(k)).map(([,v])=>v.turn);
      if(unknown.length)await read(scope,unknown);
      const rows=group.map(([k,{turn,plan,end}])=>({turn,plan,end,revision:versions.get(k)+1}));
      const result=await db.send({...scope,op:'write',rows});
      if(result.error){metrics.errors++;return false}
      metrics.batches++;metrics.rows+=result.data;metrics.commits.push(result.us);
      for(const [k,v] of group){
        versions.set(k,versions.get(k)+1);
        if(pending.get(k)===v)pending.delete(k);
      }
    }
    return true;
  }
  function flush(){
    clearTimeout(timer);timer=undefined;
    chain=chain.then(commit);
    return chain;
  }
  let automatic=Promise.resolve();
  function receive({name,payload,executionContextId}){
    if(closed||executionContextId!==contextId)return;
    if(name==='historyViewport'){
      const {thread,turns}=JSON.parse(payload);
      automatic=automatic.then(()=>load(thread,turns));
      return;
    }
    if(name!=='historySnapshot')return;
    const row=JSON.parse(payload),k=key(row,row.turn);
    for(const changed of inflight)changed.add(k);
    pending.set(k,row);metrics.events++;
    if(row.end||!row.plan.length||pending.size>=32)flush();
    else timer??=setTimeout(flush,500);
  }
  await session.send('Runtime.enable');
  await session.send('Runtime.addBinding',{name:'historySnapshot',executionContextId:contextId});
  await session.send('Runtime.addBinding',{name:'historyViewport',executionContextId:contextId});
  session.on('Runtime.bindingCalled',receive);
  assert.equal(await call('('+mountHistory+')('+planCards+')'),true);
  // 驱动显式给出当前视口中的回复键。过滤查询期间已更新或已清空的轮次。
  async function load(thread,turns,beforeApply){
    const scope={host:'local',thread};
    const changed=new Set(pending.keys());
    inflight.add(changed);
    try{
      const id=await call('window.historyView.begin("local",'+JSON.stringify(thread)+')');
      const rows=await read(scope,turns);
      await beforeApply?.();
      const eligible=rows.filter(r=>r.end||!changed.has(key(scope,r.turn)));
      const restored=await call('window.historyView.restore('+id+','+JSON.stringify(eligible)+')');
      if(restored){
        const turns=eligible.filter(r=>r.plan.length&&!r.end).map(r=>r.turn);
        assert.ok(await page.evaluate(({thread,turns})=>window.__themePlanTrial.watchHistory('local',thread,turns),{thread,turns}));
      }
      return restored;
    }finally{inflight.delete(changed)}
  }
  async function close(){
    closed=true;session.off('Runtime.bindingCalled',receive);
    try{await automatic;assert.ok(await flush())}finally{db.close();await session.detach()}
  }
  return {metrics,load,flush,close,db,call};
}
