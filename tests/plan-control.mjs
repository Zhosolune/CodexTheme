// 在三个独立测试窗口中挂起一侧的 CDP 应答。只操作本轮启用标记和本轮 Edge 页面。
import assert from 'node:assert/strict';
import {once} from 'node:events';
import {writeFile,rm,rename} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as wait} from 'node:timers/promises';
import {parseArgs} from 'node:util';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';

const {values:{mode,offset,barrier,isolated,paired}}=parseArgs({options:{
  mode:{type:'string'},offset:{type:'string',default:'250'},barrier:{type:'boolean'},isolated:{type:'boolean'},
  paired:{type:'boolean'}
}});
const delay=Number(offset);
assert.ok(['sync','async'].includes(mode)&&[250,1500,3000].includes(delay));
process.env.THEME_TEST_PLAN=mode==='sync'?'batch':'async';
process.env.THEME_TEST_PLAN_FAULT='1';
delete process.env.THEME_TEST_PLAN_RECONNECT;
const opt={polling:5,timeout:9500};
const theme=(p,value)=>p.waitForFunction(v=>{
  const css=getComputedStyle(document.documentElement);
  return css.getPropertyValue('--codex-theme-ready').trim()==='1'&&
    css.getPropertyValue('--codex-theme-mode').trim()===v&&
    (v==='theme'?!!window.__themePlanTrial:!window.__themePlanTrial);
},value,opt);
const epoch=p=>p.evaluate(()=>window.__themePlanTrial?.epoch);
const now=()=>performance.timeOrigin+performance.now();

// 主框架只安装一次延后应答的钩子。续期本身照常执行，宿主页面仍然可交互。
async function arm(p){
  const s=await p.context().newCDPSession(p);
  const {frameTree:{frame}}=await s.send('Page.getFrameTree');
  const {executionContextId}=await s.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'CodexTheme'});
  async function call(iso,expression){
    const {result,exceptionDetails}=await s.send('Runtime.evaluate',{expression,returnByValue:true,
      contextId:iso?executionContextId:undefined,awaitPromise:true});
    assert.ok(!exceptionDetails,'故障夹具执行异常');
    return result.value;
  }
  await call(isolated,`void(window.__trialAck=v=>{
    delete window.__trialAck;
    window.__began=performance.timeOrigin+performance.now();
    return new Promise(resolve=>setTimeout(()=>{
      window.__replied=true;resolve(v);
    },5500));
  })`);
  const end=performance.now()+9500;
  while(performance.now()<end){
    const stamp=await call(isolated,'window.__began');
    if(stamp)return {stamp,call};
    await wait(8);
  }
  throw Error('未观察到试验续期');
}

await withHost({edge:true,service:true,sampling:true},async host=>{
  const client=await openClient(host,{service:false});
  const a=await client.stageZero(),child=host.sampleProcess;
  const dir=join(host.folder,'.local','resident');
  const rows=[];
  const add=async()=>{
    const p=await host.browser.newPage();
    await p.goto(previewUrl+'?target=main');
    await theme(p,'theme');
    return p;
  };
  const mark=async(key,on)=>{
    const file=join(dir,key);
    if(on){await writeFile(file+'.tmp','1');await rename(file+'.tmp',file)}
    else await rm(file);
  };
  const check=on=>a.waitForFunction(on=>{
    const panel=document.querySelector('[data-codex-theme-studio]')?.shadowRoot;
    return panel?.querySelector('[aria-label="版本与更新"] input[type="checkbox"]')?.checked===on;
  },on,opt);
  const toggle=async on=>{await mark('auto-check',on);await check(on)};
  const ensureGone=async call=>{
    const query='!window.__themePlanTrial';
    assert.ok(await call(false,query)&&await call(true,query),'双世界未完全清理');
  };
  await theme(a,'theme');
  await check(false);
  const anchor=await epoch(a);
  console.log('READY '+child.pid);
  if(barrier){
    try{
      const [go]=await once(process.stdin,'data',{signal:AbortSignal.timeout(420000)});
      assert.equal(go.toString().trim(),'go');
    }finally{process.stdin.pause()}
  }
  // 互换被关闭的窗口，区分销毁方式与超时请求归属的影响。
  const actions=paired?['close-peer','destroy-fault','stop']:
    ['auto-check','safe-mode','reload-peer','close-fault','destroy-peer','reload-fault','stop'];
  for(const kind of actions){
    const b=await add(),c=await add(),pages=[a,b,c];
    await client.verify('theme',3);
    const fault=await arm(b);
    await wait(Math.max(0,fault.stamp+delay-now()));
    const start=now();
    assert.ok(start-fault.stamp<3700,'触发操作过晚');
    let observed,browserMs=null;
    if(kind==='stop'){
      const exit=once(child,'exit').then(()=>now());
      await client.close();
      observed=await exit;
      assert.equal(child.exitCode,0);
      await ensureGone(fault.call);
      assert.equal(await epoch(c),undefined);
    }else if(kind==='safe-mode'){
      await mark('safe-mode',true);
      await Promise.all(pages.map(p=>theme(p,'native')));
      observed=now();
      await client.verify('native',3);
      await ensureGone(fault.call);
      await mark('safe-mode',false);
      await Promise.all(pages.map(p=>theme(p,'theme')));
      assert.notEqual(await epoch(a),anchor);
    }else if(kind.startsWith('reload')){
      const target=kind==='reload-peer'?c:b;
      const old=await epoch(target);
      await target.reload({waitUntil:'domcontentloaded'});
      browserMs=now()-start;
      await theme(target,'theme');
      observed=now();
      assert.notEqual(await epoch(target),old);
    }else{
      const target=kind.endsWith('-fault')?b:c;
      if(kind.startsWith('close-'))await target.close();
      if(kind.startsWith('destroy-'))await target.context().close();
      if(kind!=='auto-check')browserMs=now()-start;
      // 关闭动作由浏览器完成。紧接着切换配置，单列服务能再次处理控制的时间。
      await toggle(true);
      observed=now();
      await toggle(false);
    }
    const row={kind,armed:Math.round(fault.stamp),start:Math.round(start),end:Math.round(observed),
      offsetMs:Math.round(start-fault.stamp),browserMs:browserMs===null?null:+browserMs.toFixed(2),
      elapsedMs:+(observed-start).toFixed(2)};
    console.log('ACTION '+JSON.stringify(row));
    rows.push(row);
    // 本夹具仍可执行页面脚本。异步模式的控制应在原请求期限前生效。
    if(mode==='async')assert.ok(observed-fault.stamp<4000,kind+' 被续期等待阻塞');
    if(kind==='stop')break;
    if(!kind.endsWith('-fault')){
      const end=performance.now()+7500;
      while(!await fault.call(isolated,'!!window.__replied')){
        assert.ok(performance.now()<end,'未收到迟到应答');await wait(50);
      }
      if(kind==='safe-mode'){
        await theme(b,'theme');
        assert.ok(await fault.call(true,'!!window.__themePlanTrial'));
      }else await ensureGone(fault.call);
    }
    await client.verify('theme',pages.filter(p=>!p.isClosed()).length);
    await Promise.all([b,c].filter(p=>!p.isClosed()).map(p=>p.close()));
  }
  console.log('RESULT '+JSON.stringify({mode,pid:child.pid,isolated,delay,rows}));
});
