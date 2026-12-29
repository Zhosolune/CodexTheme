// 每个进程只在一个独立 Edge 内启动一个隔离服务。多版本比较时将本脚本复制到对应导出目录。
import assert from 'node:assert/strict';
import {setTimeout as wait} from 'node:timers/promises';
import {parseArgs} from 'node:util';
import {once} from 'node:events';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {prepareCards} from './plan-dom.mjs';
import {store} from './plan-store.mjs';

const {values:args}=parseArgs({options:{mode:{type:'string'},windows:{type:'string'},
  quick:{type:'boolean'},sync:{type:'boolean'},timeline:{type:'boolean'},cards:{type:'boolean'},history:{type:'boolean'}}});
if(args.history)assert.ok(args.cards&&args.windows==='1');
if(args.cards)assert.equal(args.mode,'async');
const n=Number(args.windows),mode=args.mode;
assert.ok([1,3,5].includes(n)&&['base','serial','batch','async'].includes(mode));
delete process.env.THEME_TEST_PLAN_FAULT;
delete process.env.THEME_TEST_PLAN_RECONNECT;
if(mode==='base')delete process.env.THEME_TEST_PLAN;
else process.env.THEME_TEST_PLAN=mode==='serial'?'receive':mode;

// 只在区间边界读取原服务的管道计数器。
function sample(child){
  return new Promise((resolve,reject)=>{
    let raw='';
    const timeout=setTimeout(()=>finish(Error('取样超时')),5000);
    function finish(error,value){
      clearTimeout(timeout);child.stderr.off('data',on);
      if(error)reject(error);else resolve({at:Date.now(),...JSON.parse(value)});
    }
    function on(chunk){
      raw+=chunk;
      const m=raw.match(/THEME_SAMPLE (\{[^\r\n]*\})\r?\n/);
      if(m)finish(null,m[1]);
    }
    child.stderr.on('data',on);child.stdin.write('sample\n');
  });
}

// 仅用于采样前预置一份三步快照和采样后核对两侧，不在区间内读取页面。
async function attach(page){
  const session=await page.context().newCDPSession(page);
  const {frameTree:{frame}}=await session.send('Page.getFrameTree');
  const {executionContextId}=await session.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'CodexTheme'});
  async function stats(){
    const values=[];
    for(const iso of [false,true]){
      const {result,exceptionDetails}=await session.send('Runtime.evaluate',{
        expression:'window.__themePlanTrial?.stats()??null',contextId:iso?executionContextId:undefined,returnByValue:true});
      assert.ok(!exceptionDetails);values.push(result.value);
    }
    return values;
  }
  if(args.cards||args.timeline)await prepareCards(page,args.cards);
  if(mode!=='base'){
    await page.waitForFunction(()=>!!window.__themePlanTrial,undefined,{timeout:10000});
    await page.evaluate(()=>{
      const data={type:'mcp-notification',hostId:'local',method:'turn/plan/updated',params:{threadId:'t',turnId:'u',
        plan:[{step:'A',status:'completed'},{step:'B',status:'inProgress'},{step:'C',status:'pending'}]}};
      window.dispatchEvent(new MessageEvent(window.__themePlanTrial.epoch+'-input',{data,source:window,origin:location.origin}));
    });
  }
  if(args.cards)await page.locator('[data-plan-card]').waitFor({timeout:5000});
  return {stats,close:()=>session.detach()};
}

await withHost({edge:true,service:true,sampling:true},async host=>{
  const client=await openClient(host,{service:false});
  const pages=[await client.stageZero()];
  for(let i=1;i<n;i++){
    const p=await host.browser.newPage();
    await p.goto(previewUrl+'?target=main');
    await p.evaluate(()=>{
      const panel=document.createElement('div');
      panel.dataset.settingsPanel='true';
      panel.innerHTML='<section><div data-settings-search-entry="appearance-mode"><button role="radio">浅色</button></div></section>';
      document.body.append(panel);
    });
    await p.waitForFunction(()=>getComputedStyle(document.documentElement)
      .getPropertyValue('--codex-theme-mode').trim()==='theme',undefined,{timeout:15000});
    pages.push(p);
  }
  await client.verify('theme',n);
  const child=host.sampleProcess;
  const probes=await Promise.all(pages.map(attach));
  const check=async()=>{
    const serials=[];
    for(const p of probes){
      const [a,b]=await p.stats();
      if(mode==='base'){assert.deepEqual([a,b],[null,null]);continue}
      assert.ok(a&&b&&!a.closed&&!b.closed);
      assert.deepEqual([a.forward,b.writes,b.entries],[1,1,1]);
      if(args.cards)assert.deepEqual([b.cards.active,b.cards.frames,b.cards.draws],[1,1,1]);
      assert.equal(a.serial,b.serial);
      serials.push(a.serial);
    }
    return serials;
  };
  const before=await check();
  // 两组都保持同一张静态卡片，历史组在区间外建库并完成一次写入、回读。
  if(args.history){
    const db=store(child);
    const row={turn:'u',revision:1,end:null,plan:['completed','inProgress','pending'].map((status,i)=>({step:'ABC'[i],status}))};
    const scope={host:'local',thread:'t'};
    assert.equal((await db.send({...scope,op:'write',rows:[row]})).data,1);
    assert.deepEqual((await db.send({...scope,op:'read',turns:['u']})).data,[row]);
    db.close();
  }
  console.log('READY '+child.pid);
  if(args.sync){
    try{
      const [start]=await once(process.stdin,'data',{signal:AbortSignal.timeout(420000)});
      assert.equal(start.toString().trim(),'go');
    }finally{process.stdin.pause()}
  }
  const parts=[];
  for(const phase of args.quick?['appearance','idle1']:['appearance','idle1','idle2','idle3']){
    if(phase==='idle1')await Promise.all(pages.map(p=>p.locator('[data-settings-panel]').evaluate(e=>e.remove())));
    await wait(4000);
    const start=await sample(child);
    await wait(args.quick?7000:120000);
    const end=await sample(child);
    assert.deepEqual([end.hub-start.hub,end.lists-start.lists,end.handshakes-start.handshakes],[0,0,0]);
    parts.push({mode:phase,start,end});
    console.log('PART '+JSON.stringify(parts.at(-1)));
  }
  const after=await check();
  assert.ok(after.every((v,i)=>v-before[i]>=(args.quick?2:79)));
  await client.verify('theme',n);
  for(const p of probes)await p.close();
  await client.close();
  console.log('RESULT '+JSON.stringify({pid:child.pid,mode,n,cards:!!args.cards,before,after,parts}));
});
