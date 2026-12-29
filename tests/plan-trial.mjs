// 仅使用本轮隔离 Edge 的专用事件。重放第一阶段记录，不与真实客户端通信。
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {join} from 'node:path';
import {writeFile,rm} from 'node:fs/promises';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {source} from './plan-replay.mjs';
import {prepareCards} from './plan-dom.mjs';
import {checkCard,exerciseCards} from './plan-lifecycle.mjs';

const cards=process.argv.includes('--cards');
const root='window.__themePlanTrial',url=previewUrl+'?target=main';
const ongoing='inProgress',done='completed',status={C:done,I:ongoing,P:'pending'};

// 每次只持有该页当前主框架的隔离上下文。切换主题后仍可检查旧引用是否释放。
async function attach(page){
  const s=await page.context().newCDPSession(page);
  const {frameTree:{frame}}=await s.send('Page.getFrameTree');
  const {executionContextId}=await s.send('Page.createIsolatedWorld',{worldName:'CodexTheme',frameId:frame.id});
  async function call(iso,expression){
    const {result,exceptionDetails}=await s.send('Runtime.evaluate',{expression,
      contextId:iso?executionContextId:undefined,returnByValue:true,awaitPromise:true});
    assert.ok(!exceptionDetails,exceptionDetails?.exception?.description?.split('\n')[0]??'试验脚本异常');
    return result.value;
  }
  const both=expr=>Promise.all([call(false,expr),call(true,expr)]);
  const ready=async(active=true)=>{
    const end=performance.now()+10000;
    do{
      const [a,b]=await both(root+'?.epoch');
      if(active?(a&&a===b):(!a&&!b))return a;
      await delay(50);
    }while(performance.now()<end);
    assert.fail('双世界挂载状态错误');
  };
  const epoch=await ready();
  const send=(m,key=epoch)=>page.evaluate(({m,key})=>window.dispatchEvent(new MessageEvent(key+'-input',
    {data:m,source:window,origin:location.origin})),{m,key});
  const view=(...key)=>call(true,root+'.view(...'+JSON.stringify(key)+')');
  const lifecycle=state=>s.send('Page.setWebLifecycleState',{state});
  return {page,call,both,ready,epoch,send,view,lifecycle};
}

// 第一阶段脱敏序列。前三轮没有计划，第四轮 A 未切入该会话，C 从第七轮第二份快照开始。
const rounds=[[],[],[],['IPP','CIP','CCI','CCC'],['IP','CIP','CCI','CCC'],['IPP'],['IPP','CIP','CCI','CCC'],['CIP','CIP']];
function message(n,state,order='ABC',hostId='local'){
  const params={threadId:n<4?'a':'b',turnId:String(n)};
  let method='turn/plan/updated';
  if(state==='start'||[done,'interrupted','failed'].includes(state)){
    method=state==='start'?'turn/started':'turn/completed';
    params.turn={id:params.turnId,status:state==='start'?ongoing:state};
    delete params.turnId;
  }else params.plan=[...state].map((s,i)=>({step:order[i],status:status[s]}));
  return {type:'mcp-notification',hostId,method,params};
}
async function replay(windows){
  let events=0,hits=0,unmatched=0;
  for(const [j,win] of windows.entries()){
    const late=j===2;
    if(cards)await prepareCards(win.page,true,{thread:'b',turn:'0'});
    for(const [i,items] of rounds.entries()){
      const n=i+1;
      if(late&&n<7)continue;
      const seq=['start',...items,n===6?'interrupted':done];
      const key=['local',n<4?'a':'b',String(n)];
      let previous=null;
      for(const state of late&&n===7?seq.slice(2):seq){
        const m=message(n,state,n===5&&state!=='IP'?'ACB':'ABC');
        const here=!(n===4&&j===0||late&&n===7&&state!==done);
        if(cards)await win.page.evaluate(({n,here,state})=>{
          const {list,row,composer}=window.planDOM;
          const id=String(n);
          const old=list.querySelector('[data-virtualized-turn]');
          if(!here)old?.remove();
          else if(old?.firstChild.dataset.contentSearchTurnKey!==id){
            old?.remove();composer.before(row(id));
          }
          if(state==='interrupted')list.querySelectorAll('[data-turn-activity-window],[data-turn-response]').forEach(e=>e.remove());
        },{n,here,state});
        await win.send(m);events++;
        const v=await win.view(...key);
        if(cards)await checkCard(win.page,here?v:null);
        if(!m.params.plan){
          if(!previous)assert.equal(v,null);
          else assert.deepEqual(v,{plan:previous,end:state,fold:[4,5,7].includes(n)});
          continue;
        }
        previous=m.params.plan;
        assert.deepEqual(v,{plan:previous,end:null,fold:false});
        // 时间线归属由当前窗口传入；有缓存但不在本会话的内容不可匹配。
        const visible=await win.view('local',here?'b':'a',String(n));
        if(here){hits++;assert.deepEqual(visible,v)}else{unmatched++;assert.equal(visible,null)}
        assert.equal(await win.view('remote','b',String(n)),null);
      }
    }
    const [main,iso]=await win.both(root+'.stats()');
    assert.equal(main.forward,late?7:20);
    assert.equal(iso.updates,late?5:15);
    assert.equal(iso.duplicates,1);
    assert.equal(iso.writes,late?6:19);
    assert.equal(iso.ends,late?2:5);
    assert.equal(iso.entries,late?2:5);
    assert.equal(iso.changedRows,late?9:30);
    assert.equal(main.rejected+iso.rejected,0);
  }
  assert.deepEqual([events,hits,unmatched],[70,28,7]);
  console.log('三窗回放',{events,hits,unmatched});
}
async function isolation([a,b,c]){
  // 跨窗同键不同值；B 的事件名及旧代次都不得进入 A 的缓存。
  const key=['local','b','9'];
  await a.send(message(9,'I'));await b.send(message(9,'C'));
  await a.send(message(9,'C'),b.epoch);
  assert.equal((await a.view(...key)).plan[0].status,ongoing);
  assert.equal((await b.view(...key)).plan[0].status,done);
  assert.equal(await c.view(...key),null);
  await a.send(message(9,'C','Z','remote'));
  await a.send(message(9,'failed'));
  await a.send(message(9,'C'));await a.send(message(9,done));
  assert.deepEqual(await a.view(...key),{plan:[{step:'A',status:ongoing}],end:'failed',fold:false});
  assert.equal((await a.view('remote','b','9')).plan[0].step,'Z');
  await b.send(message(9,''));
  assert.equal(await b.view(...key),null);
  assert.equal((await a.view(...key)).end,'failed');
  // 测试完成比例回退、步骤改名、撤卡与迟到终态。
  await b.send(message(9,done));await b.send(message(9,'CCC'));
  await b.send(message(9,'IP','XX'));
  assert.deepEqual((await b.view(...key)).plan,message(9,'IP','XX').params.plan);
  for(const w of [a,b,c]){
    const result=await w.both("(()=>{const p=window.__themePlanTrial;return [p.renew('old',999),p.renew(p.epoch,p.stats().serial),p.stop('old')]})()");
    assert.deepEqual(result,[[false,false,false],[false,false,false]]);
  }
}

const stats=w=>w.both(root+'.stats()');
const runFixture=(w,body)=>w.call(false,'(()=>{const f=('+source+')('+JSON.stringify(w.epoch)+');'+body+'})()');
// 同页同一批对象，交替使用有监听和无监听的事件名。计时仅覆盖同步派发及状态处理。
async function timing(w){
  for(const [name,count] of [['burst',2000],['plan',1600]]){
    const data=await runFixture(w,`
      const baseline=(${source})(crypto.randomUUID());
      f.prepare('${name}');baseline.prepare('${name}');
      const rows=[];
      for(let i=0;i<25;i++){
        const pair=i%2?[f,baseline]:[baseline,f];
        const values=pair.map(item=>item.run(${count}));
        if(i>=4)rows.push(i%2?values.reverse():values);
      }
      return rows`);
    const summary=pick=>{
      const sorted=data.map(pick).sort((x,y)=>x-y);
      return [sorted[10],sorted[19]].map(v=>+v.toFixed(3));
    };
    console.log('批次中位和 P95（毫秒）',name,JSON.stringify({
      baseline:summary(v=>v[0]),receive:summary(v=>v[1]),delta:summary(v=>v[1]-v[0])
    }));
  }
}
async function filter([a,b,c]){
  const [m,s]=await stats(c);
  const reads=await runFixture(c,'for(let i=0;i<11;i++)f.sequence(i);return f.probe()');
  const [m2,s2]=await stats(c);
  assert.deepEqual([reads,m2.forward-m.forward,m2.rejected-m.rejected,s2.writes-s.writes],[0,7,3,6]);
  await runFixture(c,'f.edgeCases();f.boundaries()');
  assert.equal((await c.view('local','a','1')).fold,true);
  assert.equal((await c.view('local','a','3')).end,'interrupted');
  assert.equal(await c.view('local','a','5'),null);
  assert.equal((await c.view('h'.repeat(64),'t'.repeat(100),'i'.repeat(100))).plan.length,32);
  const [before,prev]=await stats(b);
  await runFixture(b,"f.prepare('burst');for(let i=0;i<20;i++)f.run(2000)");
  const [after,next]=await stats(b);
  assert.deepEqual([after.forward-before.forward,next.writes-prev.writes,next.duplicates-prev.duplicates],[80,1,79]);
  const [,first]=await stats(a);
  await a.page.evaluate(epoch=>{
    const x={epoch,kind:'plan',hostId:'local',threadId:'a',turnId:'x',plan:[{step:'A',status:'completed'}]};
    for(const detail of [x,'{','x'.repeat(32769),JSON.stringify({...x,extra:true}),
      JSON.stringify({...x,epoch:'old'}),JSON.stringify({...x,plan:[{...x.plan[0],extra:true}]})]){
      window.dispatchEvent(new CustomEvent(epoch+'-summary',{detail}));
    }
  },a.epoch);
  const [,last]=await stats(a);
  assert.deepEqual([last.writes-first.writes,last.rejected-first.rejected],[0,6]);
  console.log('预过滤与突发通过',{inputs:40000,forward:80,writes:1,reads});
}

// 分别打满个数与字节额度，验证已终结条目优先回收，两侧保留相同的活跃集。
async function capacity([a,b]){
  for(const w of [a,b]){
    const value=message(10,'I');
    if(w===b)value.params.plan=Array.from({length:32},()=>({step:'x'.repeat(512),status:'pending'}));
    for(let i=10;i<45;i++)await w.send({...value,params:{...value.params,turnId:String(i)}});
    const [m,s]=await stats(w);
    assert.ok(m.rejected>0&&s.bytes<=262144&&s.entries<=32);
    assert.equal(s.entries===32,w===a);
    assert.deepEqual([m.entries,m.bytes],[s.entries,s.bytes]);
    assert.ok(await w.view('local','b','10'));
    assert.equal(await w.view('local','b','44'),null);
    await w.send(message(10,done));
    await w.send(value);
    assert.equal((await w.view('local','b','10')).end,done);
  }
}

async function lifecycle(host,client,windows){
  const [a,b,c]=windows;
  const verify=async mode=>{
    // 服务按页应用快照，等每个页面就绪再做一次正式诊断。
    await Promise.all(windows.map(w=>w.page.waitForFunction(value=>{
      const css=getComputedStyle(document.documentElement);
      return css.getPropertyValue('--codex-theme-ready').trim()==='1'&&
        css.getPropertyValue('--codex-theme-mode').trim()===value;
    },mode,{timeout:8000})));
    await client.verify(mode,windows.length);
  };
  const retired='window.__retiredTrial';
  // 只替换测试服务的 Hub，保持同一顶层文档和页面实例。用面板通道换代确认重连。
  const channel="window[Symbol.for('local.codex.theme.studio.sheet')]?.channel";
  const old=await Promise.all(windows.map(w=>w.call(true,channel)));
  const cached=await Promise.all(windows.map(w=>w.both(root+'.stats().bytes')));
  await writeFile(join(host.folder,'.local','resident','trial-disconnect'),'1');
  for(const [i,w] of windows.entries()){
    assert.ok(old[i]);
    for(let n=0;n<90;n++){
      const active=await w.call(true,channel);
      if(active&&active!==old[i])break;
      await delay(100);
    }
    const current=await w.call(true,channel);
    assert.ok(current&&current!==old[i]);
    assert.equal(await w.ready(),w.epoch);
    assert.deepEqual(await w.both(root+'.stats().bytes'),cached[i]);
  }
  await verify('theme');
  console.log('同文档重连换代与缓存复用通过');
  const save=w=>w.both('void('+retired+'='+root+')');
  const released=async w=>{
    await w.ready(false);
    for(const r of await w.both(retired+'.stats()')){
      assert.deepEqual([r.closed,r.entries,r.bytes,r.tombstones],[true,0,0,0]);
      if(r.cards)assert.deepEqual([r.cards.active,r.cards.pending,r.cards.queued,r.cards.observing],[0,0,false,false]);
    }
    if(cards)assert.equal(await w.page.locator('[data-plan-card]').count(),0);
  };
  await Promise.all(windows.map(save));
  const first=(await stats(c))[0].serial;
  for(let i=0;i<90&&(await stats(c))[0].serial===first;i++)await delay(100);
  const healthy=await stats(c);
  assert.ok(healthy.every(x=>x.serial>first));
  const remaining=await Promise.all([a.call(false,root+'.cut()'),b.call(true,root+'.cut()')]);
  assert.ok(remaining.every(t=>t>18000&&t<=20000));
  await delay(Math.ceil(Math.max(...remaining))+450);
  assert.deepEqual(await a.both('!!'+root),[false,true]);
  assert.deepEqual(await b.both('!!'+root),[true,false]);
  const renewed=await stats(c);
  for(const [i,r] of renewed.entries()){
    assert.ok(r.serial>=healthy[i].serial+3);
    assert.equal(r.bytes,healthy[i].bytes);
  }
  await Promise.all([released(a),released(b)]);
  await verify('theme');
  console.log('单侧丢续期通过',{remaining,renewed:renewed.map(x=>x.serial)});
  const marker=join(host.folder,'.local','resident','safe-mode');
  await writeFile(marker,'1');
  await released(c);
  await verify('native');
  // 第二侧安装遇到已有对象时，必须回滚隔离侧，并完整保留主题和原对象。
  await c.call(false,root+'={blocked:true}');
  await rm(marker);
  await Promise.all([a.ready(),b.ready()]);
  await verify('theme');
  await delay(300);
  assert.deepEqual(await c.both(root+'?.blocked??false'),[true,false]);
  assert.equal(await c.call(true,'!!'+root),false);
  await c.call(false,'delete '+root);
  await writeFile(marker,'1');
  await Promise.all([a.ready(false),b.ready(false)]);
  await verify('native');
  await rm(marker);
  for(const w of windows){
    const fresh=await w.ready();
    assert.notEqual(fresh,w.epoch);
    await w.send(message(100,'I'));
    assert.equal(await w.view('local','b','100'),null);
    await w.send(message(100,'I'),fresh);
    assert.ok(await w.view('local','b','100'));
    await save(w);
  }
  await verify('theme');
  await client.close();
  await Promise.all([released(b),released(c)]);
  const worker=await host.startService();
  for(const w of [b,c]){
    const epoch=await w.ready();
    await w.send(message(101,'I'),epoch);
    assert.ok(await w.view('local','b','101'));
    await save(w);
  }
  await c.lifecycle('frozen');
  await worker.crash();
  await delay(20700);
  await c.lifecycle('active');
  assert.deepEqual(await c.both(retired+'.renew('+retired+'.epoch,9999)'),[false,false]);
  await Promise.all([released(b),released(c)]);
  console.log('安全模式、换代、正常退出和服务突退自清通过');
}

// 延迟的是 Runtime.evaluate 的返回值，页面仍执行真实续期。计时采样不装此钩子。
async function faults([a,b,c],client){
  const channel="window[Symbol.for('local.codex.theme.studio.sheet')]?.channel";
  const channels=()=>Promise.all([a,b,c].map(w=>w.call(true,channel)));
  const initial=await channels();
  assert.ok(initial.every(Boolean));
  const hold=(w,iso,ms)=>w.call(iso,`void(window.__trialAck=v=>{
    window.__began=performance.now();
    return new Promise(resolve=>setTimeout(()=>{
      window.__gave=performance.now();resolve(v);
    },${ms}));
  })`);
  const waitUntil=async(test,ms)=>{
    const end=performance.now()+ms;
    do{if(await test())return;await delay(50)}while(performance.now()<end);
    assert.fail('故障注入未达到预期状态');
  };
  const serial=async w=>(await stats(w))[0].serial;
  await hold(a,true,400);await hold(a,false,0);
  await waitUntil(async()=>await a.call(true,'!!window.__gave'),8500);
  const [early,late]=await a.both('window.__gave');
  assert.ok(late-early>=300);
  const start=await serial(c);
  // 隔离侧的成功不得替代默认侧的确认，反方向同样成立。
  await hold(a,false,5500);await hold(b,true,5500);
  await a.call(true,'delete window.__trialAck');
  await waitUntil(async()=>await serial(c)>start,8000);
  const t=performance.now();
  const lateA=await a.both('!!'+root),lateB=await b.both('!!'+root);
  assert.deepEqual([...lateA,...lateB],[true,true,true,true]);
  await Promise.all([a.ready(false),b.ready(false)]);
  const elapsed=performance.now()-t;
  assert.ok(elapsed>=3300&&elapsed<5100,'两窗应共享一次请求期限，实测 '+elapsed);
  const lateReply='window.__gave-window.__began>5000';
  await waitUntil(async()=>await a.call(false,lateReply)&&await b.call(true,lateReply),3000);
  await waitUntil(async()=>await serial(c)>=start+2,8500);
  const healthyGapMs=Math.round(performance.now()-t);
  assert.ok(healthyGapMs>=5500&&healthyGapMs<7500,'健康窗续期间隔异常 '+healthyGapMs);
  assert.ok((await stats(c)).every(v=>!v.closed&&v.serial>=start+2));
  assert.deepEqual(await channels(),initial);
  await Promise.all([a.ready(false),b.ready(false)]);
  await client.verify('theme',3);
  console.log('乱序、双向部分超时、迟到丢弃及健康窗后续续期通过',
    {reverseMs:Math.round(late-early),timeoutMs:Math.round(elapsed),healthyGapMs});
  await client.close();
}

const inject=process.argv.includes('--faults');
process.env.THEME_TEST_PLAN=cards||process.argv.includes('--async')?'async':process.argv.includes('--batch')||inject?'batch':'receive';
if(inject)process.env.THEME_TEST_PLAN_FAULT='1';
else delete process.env.THEME_TEST_PLAN_FAULT;
process.env.THEME_TEST_PLAN_RECONNECT='1';
await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:false});
  const windows=[await attach(await client.stageZero())];
  for(let i=0;i<2;i++){
    const page=await host.browser.newPage();
    await page.goto(url);
    await page.waitForFunction(()=>getComputedStyle(document.documentElement)
      .getPropertyValue('--codex-theme-mode').trim()==='theme');
    windows.push(await attach(page));
  }
  assert.equal(new Set(windows.map(w=>w.epoch)).size,3);
  if(inject)return faults(windows,client);
  await replay(windows);
  if(cards)await exerciseCards(windows,message);
  await isolation(windows);
  await filter(windows);
  if(process.argv.includes('--timing'))await timing(windows[1]);
  await capacity(windows);
  await lifecycle(host,client,windows);
});
