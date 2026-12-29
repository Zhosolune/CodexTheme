// 单独测量渲染器，避免把测试驱动的 CDP 采样计入服务调度。
import assert from 'node:assert/strict';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {prepareCards} from './plan-dom.mjs';

delete process.env.THEME_TEST_PLAN_FAULT;
delete process.env.THEME_TEST_PLAN_RECONNECT;
process.env.THEME_TEST_PLAN='async';
const quick=process.argv.includes('--quick');

// 在同一页面时钟内先分发再排采样回调。下一次 rAF 只作帧间隔证据，不视为显示器呈现时间。
async function measure({group,scene,count}){
  if(document.hidden)throw Error('前台测量页不可见');
  const {list,composer}=window.planDOM;
  const epoch=group==='A'?'no-listener':window.__themePlanTrial.epoch;
  const frame=()=>new Promise(requestAnimationFrame);
  const input=epoch+'-input';
  const send=data=>window.dispatchEvent(new MessageEvent(input,{data,source:window,origin:location.origin}));
  const wrap=(method,params)=>({type:'mcp-notification',hostId:'local',method,params});
  const small=wrap('item/agentMessage/delta',{delta:'文'.repeat(180)});
  const large=wrap('item/agentMessage/delta',{items:Array.from({length:128},()=>({text:'x'.repeat(512)}))});
  const busy=scene==='stream';
  const batch=scene==='burst'?10:1;
  const samples=Array.from({length:count*batch},(_,i)=>{
    const n=i%4<2?3:6;
    return wrap('turn/plan/updated',{threadId:'t',turnId:'u',plan:Array.from({length:n},(_,j)=>({
      step:j===1?'步骤 '+i+' '+(i%3?'检查':'中文换行'.repeat(15)+'\n第二行'):'步骤 '+j,
      status:j===0?(i%2?'completed':'pending'):j===1?'inProgress':'pending'
    }))});
  });
  const records=[];
  const observer=new PerformanceObserver(list=>records.push(...list.getEntries()));
  observer.observe({type:'longtask'});
  const latency=[],dispatch=[],interval=[],inputDelay=[];
  composer.focus({preventScroll:true});
  let stamp=await frame();
  const start=performance.now();
  for(let i=0;i<count;i++){
    const t=performance.now();
    if(busy||scene==='sparse'){
      for(let j=0;j<500;j++)send(j%50?small:large);
    }
    if(!busy){
      for(let j=0;j<batch;j++)send(samples[i*batch+j]);
    }
    const sent=performance.now();
    dispatch.push(sent-t);
    // 模拟排入主线程的输入任务，包含排队与浏览器任务调度。
    const queued=new Promise(resolve=>{
      const ch=new MessageChannel();
      ch.port1.onmessage=()=>{inputDelay.push(performance.now()-sent);ch.port1.close();ch.port2.close();resolve()};
      ch.port2.postMessage(0);
    });
    const next=await frame();
    interval.push(next-stamp);stamp=next;
    const item=list.querySelector('[data-virtualized-turn]:last-of-type [data-plan-card] li:nth-child(2)');
    const box=item?.getBoundingClientRect(),viewport=list.getBoundingClientRect();
    if(group==='E'&&!busy){
      const expect=samples[(i+1)*batch-1].params.plan[1].step;
      if(!item||item.dataset.state!=='inProgress'||item.textContent!==expect||!box.height||box.bottom<=viewport.top||box.top>=viewport.bottom)
        throw Error('最终行未在视口内更新');
      latency.push(performance.now()-t);
    }
    await queued;
  }
  const end=performance.now();
  await frame();await frame();
  records.push(...observer.takeRecords());observer.disconnect();
  if(document.activeElement!==composer)throw Error('输入焦点丢失');
  return {elapsed:end-start,dispatch,latency,interval,inputDelay,
    long:records.filter(e=>e.startTime>=start&&e.startTime<end).map(e=>e.duration)};
}

// 读取渲染主线程累计耗时，包含测试代码、样式、布局等，同轮相减。
async function probe(page,group){
  const s=await page.context().newCDPSession(page);
  await s.send('Performance.enable');
  const {frameTree:{frame}}=await s.send('Page.getFrameTree');
  const {executionContextId:contextId}=await s.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'CodexTheme'});
  const stats=async()=>(await s.send('Runtime.evaluate',{contextId,expression:'window.__themePlanTrial.stats()',returnByValue:true})).result.value;
  const metrics=async()=>Object.fromEntries((await s.send('Performance.getMetrics')).metrics.map(m=>[m.name,m.value]));
  return async(scene,count)=>{
    const before=await stats(),m=await metrics();
    const result=await page.evaluate(measure,{group,scene,count});
    const n=await metrics(),after=await stats();
    const expected=scene==='stream'||group==='A'?0:count*(scene==='burst'?10:1);
    assert.equal(after.updates-before.updates,expected);
    const draws=(after.cards?.draws??0)-(before.cards?.draws??0);
    assert.equal(draws,group==='E'&&expected?count:0);
    if(group==='E'&&scene==='stream')assert.equal(after.cards.lookups,before.cards.lookups);
    const delta=name=>+(1000*(n[name]-m[name])).toFixed(3);
    return {...result,draws,updates:expected,task:delta('TaskDuration'),layout:delta('LayoutDuration'),
      style:delta('RecalcStyleDuration'),heap:n.JSHeapUsedSize-m.JSHeapUsedSize};
  };
}

function summary(rows){
  const pct=(a,q)=>a.length?+a.sort((x,y)=>x-y)[Math.ceil(q*a.length)-1].toFixed(3):null;
  const median=a=>{
    a.sort((x,y)=>x-y);
    return +((a[(a.length-1)>>1]+a[a.length>>1])/2).toFixed(3);
  };
  for(const group of 'ADE'){
    const r=rows.filter(x=>x.group===group);
    const sum=k=>r.reduce((n,x)=>n+x[k],0);
    const med=k=>median(r.map(x=>x[k]));
    const q=k=>pct(r.flatMap(x=>x[k]),.95);
    console.log('METRIC '+JSON.stringify({group,scene:r[0].scene,history:r[0].history,n:r.length,
      updates:sum('updates'),draws:sum('draws'),task:med('task'),layout:med('layout'),style:med('style'),
      heap:med('heap'),dispatch:q('dispatch'),frame:median(r.flatMap(x=>x.interval)),frame95:q('interval'),
      queue95:q('inputDelay'),p95:q('latency'),long:r.flatMap(x=>x.long).length}));
  }
}

await withHost({edge:true,service:true,sampling:true},async host=>{
  const client=await openClient(host,{service:false});
  await client.stageZero();
  for(const history of [0,400]){
    const runs={},pages=[];
    for(const group of 'ADE'){
      const page=await host.browser.newPage();
      pages.push(page);
      await page.goto(previewUrl+'?target=main');
      await page.waitForFunction(()=>!!window.__themePlanTrial);
      await prepareCards(page,group==='E',{history});
      runs[group]=await probe(page,group);
    }
    for(const scene of ['stream','single','burst','sparse']){
      const rows=[];
      for(let round=-1;round<(quick?1:20);round++){
        const order=['ADE','DEA','EAD','EDA','DAE','AED'][(round+6)%6];
        for(const group of order){
          const count=round<0||quick?8:scene==='single'?100:20;
          const data=await runs[group](scene,count);
          if(round>=0){
            const row={group,scene,history,round,...data};
            rows.push(row);
            if(process.argv.includes('--raw'))console.log('ROW '+JSON.stringify(row));
          }
        }
      }
      summary(rows);
    }
    for(const page of pages)await page.close();
  }
  await client.close();
});
