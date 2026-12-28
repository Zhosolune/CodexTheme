// 仅用于隔离 Edge。真实挂载使用 Rust Hub，计时与卡片脚本只经测试 CDP 执行。
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {randomUUID} from 'node:crypto';
import {receiver,source} from './plan-replay.mjs';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';

function fixtureCard(key){
  const parent=document.createElement('section');
  parent.id=key;
  const user=document.createElement('div'),answer=document.createElement('article');
  user.textContent='测试任务';
  answer.dataset.contentSearchTurnKey='1';
  answer.textContent='测试回答';
  parent.append(user,answer);
  document.body.append(parent);
  let node,frame,last,writes=0;
  function render(d,value){
    if(d.hostId!=='local'||d.threadId!=='a'||d.turnId!==answer.dataset.contentSearchTurnKey)return;
    last=value;
    frame??=requestAnimationFrame(()=>{
      frame=undefined;
      if(!last){node?.remove();node=null;return}
      if(!answer.isConnected||parent.querySelectorAll('[data-content-search-turn-key="1"]').length!==1)return;
      if(!node){
        node=document.createElement('details');
        node.open=true;
        answer.before(node);
      }
      const summary=document.createElement('summary');
      summary.textContent='步骤 '+last.plan.length;
      node.replaceChildren(summary,...last.plan.map(step=>{
        const item=document.createElement('div');
        item.textContent=step.status+' '+step.step;
        return item;
      }));
      if(last.complete)node.open=false;
      writes++;
    });
  }
  return {render,writes:()=>writes,close(){cancelAnimationFrame(frame);parent.remove()}};
}

// 独立单调时钟判断有效期。共享标记对照只用于复现伪造风险。
function lease(key,shared){
  const attr='data-test-lease-'+key;
  let until=performance.now()+20000,seq=0,closed=false,timeout,observer;
  const close=()=>{
    if(!closed){
      closed=true;clearTimeout(timeout);observer?.disconnect();
      document.documentElement.removeAttribute(attr);
      window[key]?.listener?.close();window[key]?.card?.close();
    }
  };
  function check(){
    if(performance.now()>=until)close();
    return !closed;
  }
  function renew(n){
    if(!check()||n<=seq)return false;
    seq=n;until=performance.now()+20000;
    clearTimeout(timeout);timeout=setTimeout(check,20001);
    return true;
  }
  if(shared){
    observer=new MutationObserver(()=>renew(Number(document.documentElement.getAttribute(attr))));
    observer.observe(document.documentElement,{attributes:true,attributeFilter:[attr]});
  }
  timeout=setTimeout(check,20001);
  return {renew,check,close,attr};
}

process.env.THEME_TEST_HUB='1';
await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:false});
  const page=await client.stageZero();
  const session=await page.context().newCDPSession(page);
  const {frameTree:{frame}}=await session.send('Page.getFrameTree');
  const {executionContextId}=await session.send('Page.createIsolatedWorld',{worldName:'CodexTheme',frameId:frame.id});
  const call=async(iso,expression)=>{
    const {result,exceptionDetails}=await session.send('Runtime.evaluate',{expression,contextId:iso?executionContextId:undefined,returnByValue:true,awaitPromise:true});
    assert.ok(!exceptionDetails,'测试脚本异常');
    return result.value;
  };
  const root='window.__themePilot';
  const clean=async()=>{for(const iso of [false,true])await call(iso,`${root}?.listener?.close();${root}?.card?.close();delete ${root}`)};
  const timings={A:[],D:[],E:[]};
  try{
    assert.equal(await call(true,"!!window[Symbol.for('local.codex.theme.studio.sheet')]?.panel"),true);
    for(let i=-1;i<20;i++){
      for(const group of ['ADE','DEA','EAD'][(i+3)%3]){
        const key=JSON.stringify(randomUUID()),g=group==='E'?'D':group;
        await call(true,`(()=>{const card=${group==='E'?'('+fixtureCard+')('+key+')':'null'};
          ${root}={card,listener:(${receiver})("${g}",false,${key},card?.render)}})()`);
        await call(false,`(()=>{const fixture=(${source})(${key});fixture.prepare('burst');
          ${root}={fixture,listener:(${receiver})("${g}",true,${key})}})()`);
        const ms=await call(false,root+'.fixture.run(2000)');
        const stats=await call(true,`new Promise(resolve=>requestAnimationFrame(()=>resolve([${root}.listener.result().updates,${root}.card?.writes()??0])))`);
        assert.deepEqual(stats,[g==='D'?4:0,group==='E'?1:0]);
        if(i>=0)timings[group].push(ms);
        await clean();
      }
    }
    for(const [g,values] of Object.entries(timings)){
      const a=values.sort((a,b)=>a-b);
      console.log(g,'20 轮同步分发 ms 中位/P95/最大',[(a[9]+a[10])/2,a[18],a[19]].map(x=>x.toFixed(2)).join('/'));
    }
    const id=JSON.stringify(randomUUID());
    for(const iso of [false,true])await call(iso,`void (${root}={direct:(${lease})(${id},false),marker:(${lease})(${id},${!iso})})`);
    for(let i=1;i<=3;i++){
      await delay(6000,null,{signal:host.signal});
      assert.ok(await call(true,`${root}.direct.renew(${i})&&!${root}.direct.renew(${i})`));
      await call(false,`document.documentElement.setAttribute(${root}.marker.attr,'${i}')`);
    }
    await delay(2500,null,{signal:host.signal});
    assert.deepEqual(await call(false,`[${root}.direct.check(),${root}.direct.renew(4),${root}.marker.check()]`),[false,false,true]);
    assert.deepEqual(await call(true,`[${root}.direct.check(),${root}.marker.check()]`),[true,false]);
    console.log('20 秒单侧失联检查通过，共享标记被伪造后延长有效期，淘汰');
    await client.verify('theme');
  }finally{
    for(const iso of [false,true])await call(iso,`${root}?.direct?.close();${root}?.marker?.close()`);
    await clean();await session.detach();await client.close();
  }
});
