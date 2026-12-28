// 仅用于隔离 Edge。真实挂载使用 Rust Hub，计时与卡片脚本只经测试 CDP 执行。
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {randomUUID} from 'node:crypto';
import {receiver,source} from './plan-replay.mjs';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';

function fixtureCard(key,history=0){
  const parent=document.createElement('section');
  parent.id=key;
  parent.style.cssText='position:fixed;inset:0 auto auto 0;width:420px;height:380px;overflow:auto;z-index:99999;background:white;color:black';
  for(let i=0;i<history;i++){
    const line=document.createElement('p');
    line.textContent='历史回复 '+i;
    parent.append(line);
  }
  const user=document.createElement('div'),answer=document.createElement('article');
  user.textContent='测试任务';
  answer.dataset.contentSearchTurnKey='1';
  answer.textContent='测试回答';
  parent.append(user,answer);
  document.body.append(parent);
  parent.scrollTop=parent.scrollHeight;
  let node,frame,last,writes=0;
  function render(d,value){
    if(d.hostId!=='local'||d.threadId!=='a'||d.turnId!==answer.dataset.contentSearchTurnKey)return;
    last=value;
    frame??=requestAnimationFrame(()=>{
      frame=undefined;
      if(!last){node?.remove();node=null;return}
      if(!answer.isConnected||parent.querySelectorAll('[data-content-search-turn-key="1"]').length!==1)return;
      const follow=parent.scrollHeight-parent.scrollTop-parent.clientHeight<=2;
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
      if(follow)parent.scrollTop=parent.scrollHeight;
      writes++;
    });
  }
  return {render,writes:()=>writes,close(){cancelAnimationFrame(frame);parent.remove()}};
}

// 独立单调时钟判断有效期。共享标记对照只用于复现伪造风险。
function lease(key,shared,cleanup){
  const attr='data-test-lease-'+key;
  let until=performance.now()+20000,seq=0,closed=false,timeout,observer;
  const close=()=>{
    if(!closed){
      closed=true;clearTimeout(timeout);observer?.disconnect();
      document.documentElement.removeAttribute(attr);
      cleanup?.();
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

// 只向本轮随机测试事件分发合成快照。测量至动画帧内可见布局，合成器实际呈现另计。
async function exerciseCard(key,visible,history){
  const parent=document.getElementById(key);
  const frame=()=>new Promise(done=>requestAnimationFrame(done));
  const send=(method,params)=>window.dispatchEvent(new MessageEvent(key+'-input',{
    source:window,origin:location.origin,data:{type:'mcp-notification',hostId:'local',method,params}
  }));
  const plan=(n,done=false)=>send('turn/plan/updated',{threadId:'a',turnId:'1',
    plan:Array.from({length:n%2?3:6},(_,i)=>({
      step:'合成 '+n+'-'+i+' <b>纯文本</b>'+(i===1?'\\n换行'.repeat(4):''),
      status:done?'completed':i?'pending':'inProgress'
    }))});
  const times=[],sync=[],layout=[];
  const long=[];
  const observer=new PerformanceObserver(list=>long.push(...list.getEntries()));
  observer.observe({type:'longtask'});
  const summary=a=>{
    const sorted=a.toSorted((a,b)=>a-b);
    return [sorted[49],sorted[94],sorted.at(-1)].map(t=>Number(t.toFixed(2)));
  };
  const fail=reason=>{throw Error(reason)};
  const anchor=parent.firstElementChild;
  const focus=document.activeElement;
  try{
    for(let i=-5;i<100;i++){
      const start=performance.now();
      plan(i);
      const pushed=performance.now();
      await frame();
      const before=performance.now();
      const cards=parent.querySelectorAll('details');
      if(cards.length!==Number(visible))fail('卡片数');
      if(visible){
        const box=cards[0].getBoundingClientRect();
        if(!cards[0].textContent.includes('合成 '+i+'-0')||cards[0].querySelector('b'))fail('快照或标签');
        if(box.bottom<=0||box.top>=parent.clientHeight)fail('贴底时不可见');
      }
      if(i>=0){
        sync.push(pushed-start);
        layout.push(performance.now()-before);
        times.push(performance.now()-start);
      }
    }
    if(history)parent.scrollTop=200;
    const readTop=anchor.getBoundingClientRect().top;
    if(visible)parent.querySelector('details').open=false;
    plan(100);
    await frame();
    if(visible&&parent.querySelector('details').open)fail('手动折叠失效');
    if(history&&Math.abs(anchor.getBoundingClientRect().top-readTop)>1)fail('上读跳动');
    if(document.activeElement!==focus)fail('焦点变化');
    if(visible)parent.querySelector('details').open=true;
    for(let i=100;i<110;i++)plan(i,i===109);
    await frame();
    if(visible&&(!parent.querySelector('details').open||!parent.querySelector('details').textContent.includes('合成 109-0')))fail('同帧最终快照');
    send('turn/completed',{threadId:'a',turn:{id:'1',status:'completed'}});
    plan(110);
    await frame();
    if(visible&&parent.querySelector('details').open)fail('成功终态');
    return {history,visible,sync:summary(sync),frame:summary(times),layout:summary(layout),long:long.length};
  }finally{observer.disconnect()}
}

await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:false});
  const page=await client.stageZero();
  const session=await page.context().newCDPSession(page);
  const {frameTree:{frame}}=await session.send('Page.getFrameTree');
  const {executionContextId}=await session.send('Page.createIsolatedWorld',{worldName:'CodexTheme',frameId:frame.id});
  const call=async(iso,expression)=>{
    const {result,exceptionDetails}=await session.send('Runtime.evaluate',{expression,contextId:iso?executionContextId:undefined,returnByValue:true,awaitPromise:true});
    assert.ok(!exceptionDetails,exceptionDetails?.exception?.description?.split('\n')[0]??'测试脚本异常');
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
    for(const history of [0,400])for(const visible of [false,true]){
      const key=JSON.stringify(randomUUID());
      await call(true,`(()=>{const card=(${fixtureCard})(${key},${history});
        ${root}={card,listener:(${receiver})('D',false,${key},${visible?'card.render':'undefined'})}})()`);
      await call(false,`void (${root}={listener:(${receiver})('D',true,${key})})`);
      const stats=await call(false,`(${exerciseCard})(${key},${visible},${history})`);
      assert.equal(await call(true,root+'.card.writes()'),visible?108:0);
      console.log('合成渲染',JSON.stringify(stats));
      await clean();
      assert.equal(await call(false,`document.getElementById(${key})===null`),true);
    }
    const id=JSON.stringify(randomUUID());
    // 两个方向同时制造单侧失联，超时回调真正撤掉对应监听、缓存与已绘制卡片。
    const other=JSON.stringify(randomUUID());
    for(const iso of [false,true]){
      await call(iso,`(()=>{
        const make=key=>{
          const card=${iso} ? (${fixtureCard})(key):null;
          const listener=(${receiver})('D',${!iso},key,card?.render);
          const clock=(${lease})(key,false,()=>{listener.close();card?.close()});
          return {...clock,counts:listener.result};
        };
        ${root}={direct:make(${id}),reverse:make(${other}),marker:(${lease})(${id},${!iso})};
      })()`);
    }
    const burst=key=>call(false,`(()=>{const f=(${source})(${key});f.prepare('burst');f.run(2000)})()`);
    await burst(id);await burst(other);
    await call(true,'new Promise(done=>requestAnimationFrame(()=>done(true)))');
    for(const key of [id,other])assert.ok(await call(true,`!!document.getElementById(${key})?.querySelector('details')`));
    for(let i=1;i<=3;i++){
      await delay(6000,null,{signal:host.signal});
      assert.ok(await call(true,`${root}.direct.renew(${i})&&!${root}.direct.renew(${i})`));
      assert.ok(await call(false,`${root}.reverse.renew(${i})`));
      await call(false,`document.documentElement.setAttribute(${root}.marker.attr,'${i}')`);
    }
    await delay(2500,null,{signal:host.signal});
    assert.deepEqual(await call(false,`[${root}.direct.check(),${root}.direct.renew(4),${root}.marker.check()]`),[false,false,true]);
    assert.deepEqual(await call(true,`[${root}.direct.check(),${root}.marker.check()]`),[true,false]);
    await burst(id);await burst(other);
    assert.deepEqual(await call(false,`[${root}.direct.counts().read,${root}.reverse.check()]`),[0,true]);
    assert.deepEqual(await call(true,`[${root}.direct.counts().updates,${root}.reverse.check(),
      ${root}.reverse.counts().states.length,!!document.getElementById(${other})]`),[4,false,0,false]);
    console.log('20 秒双向单侧失联检查通过，共享标记被伪造后延长有效期，淘汰');
    await client.verify('theme');
  }finally{
    for(const iso of [false,true])await call(iso,`${root}?.direct?.close();${root}?.reverse?.close();${root}?.marker?.close()`);
    await clean();await session.detach();await client.close();
  }
});
