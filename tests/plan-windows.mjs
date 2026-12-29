// 在异步合批测试服务的真实独立文档中模拟两条会话和晚加入窗口。
import assert from 'node:assert/strict';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {planCards} from './plan-card.mjs';

process.env.THEME_TEST_PLAN='async';
delete process.env.THEME_TEST_PLAN_FAULT;
delete process.env.THEME_TEST_PLAN_RECONNECT;

// 两个会话复用相同的回复键和问题，用于识别按位置或正文误挂的实现。
function build(){
  const root=document.createElement('div');
  root.style.cssText='position:fixed;top:0;left:0;z-index:99999;width:440px;background:white';
  document.body.append(root);
  for(const thread of ['one','two']){
    const owner=document.createElement('span');
    owner.dataset.sidebarArchiveThreadId=thread;owner.dataset.appActionSidebarThreadHostId='local';
    root.append(owner);
  }
  function timeline(thread){
    const list=document.createElement('section');
    list.dataset.appActionTimelineScroll='';
    list.style.cssText='height:300px;overflow:auto;overflow-anchor:none';
    list.innerHTML='<div data-virtualized-turn><div data-turn-key="index"><div data-content-search-turn-key="shared" style="display:contents">'+
      '<div data-turn-transcript><div data-user-message-bubble>相同问题</div><div data-turn-response>正文</div></div></div></div></div>'+
      '<div style="height:1200px"></div><div hidden data-above-composer-conversation-id></div>';
    list.lastChild.dataset.aboveComposerConversationId=thread;
    return list;
  }
  const first=timeline('one');
  root.append(first);
  const state=window.windowTest={root,timeline,list:first};
  state.send=(thread,value)=>{
    const end=value==='end';
    const params=end?{threadId:thread,turn:{id:'shared',status:'completed'}}:
      {threadId:thread,turnId:'shared',plan:[{step:thread+'-'+value,status:value==='done'?'completed':'inProgress'}]};
    const data={method:end?'turn/completed':'turn/plan/updated',type:'mcp-notification',hostId:'local',params};
    window.dispatchEvent(new MessageEvent(window.__themePlanTrial.epoch+'-input',{data,source:window,origin:location.origin}));
  };
}

// 每个页面只使用自己配对的接收器和缓存。
async function attach(page){
  await page.waitForFunction(()=>!!window.__themePlanTrial);
  await page.evaluate(build);
  const s=await page.context().newCDPSession(page);
  const {frameTree:{frame}}=await s.send('Page.getFrameTree');
  const {executionContextId:contextId}=await s.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'CodexTheme'});
  const iso=async expression=>{
    const {result,exceptionDetails}=await s.send('Runtime.evaluate',{contextId,expression,returnByValue:true});
    assert.ok(!exceptionDetails,exceptionDetails?.exception?.description);
    return result.value;
  };
  assert.equal(await iso('window.__themePlanTrial.mount((states,alive)=>('+planCards+')(states,alive,document.querySelector("[data-app-action-timeline-scroll]")))'),true);
  const model=await page.evaluateHandle(()=>window.windowTest);
  const act=async(fn,arg)=>{
    await model.evaluate(fn,arg);
    await page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>requestAnimationFrame(r)))));
  };
  const read=()=>page.evaluate(()=>{
    const {root,list}=window.windowTest;
    const cards=root.querySelectorAll('[data-plan-card]');
    for(const card of cards){
      if(card.querySelector('button').ariaExpanded!==String(!card.querySelector('ol').hidden))throw Error('折叠状态与无障碍属性不一致');
    }
    return [cards.length,list.querySelector('li')?.textContent.slice(2)??null,list.querySelector('ol')?.hidden??null];
  });
  const stats=()=>iso('window.__themePlanTrial.stats()');
  const send=(thread,value)=>act((s,[t,v])=>s.send(t,v),[thread,value]);
  // 只覆盖该隔离测试世界内的可见性读数，保持前台浏览器可驱动断言。
  const hidden=value=>iso(`(()=>{
    if(${value})Object.defineProperty(document,'hidden',{configurable:true,value:true});
    else delete document.hidden;
    document.dispatchEvent(new Event('visibilitychange'));
    return document.querySelectorAll('[data-plan-card]').length;
  })()`);
  return {act,send,read,stats,hidden,page,close:async()=>{await model.dispose();await s.detach()}};
}

// 通过真正替换列表、延后归属和先使用零高度行复现旧观察器失效。
async function scenarios(a,b,late){
  const checks=[];
  const check=async(w,label,expected)=>{
    const actual=await w.read();
    checks.push([label,actual]);
    assert.deepEqual(actual,expected,label);
  };
  const empty=[0,null,null];
  for(const w of [a,b])await w.send('one','start');
  await a.act(s=>s.list.querySelector('button').click());
  for(const w of [a,b])await w.send('one','next');
  await check(a,'A 独立折叠',[1,'one-next',true]);
  await check(b,'B 保持展开',[1,'one-next',false]);
  const c=await late();
  await check(c,'C 晚进入无历史',empty);
  await c.send('one','next');
  await check(c,'C 首份完整快照',[1,'one-next',false]);
  await a.send('two','start');
  await check(a,'后台同键不串写',[1,'one-next',true]);
  await b.act(s=>{s.list.firstChild.style.height='0';s.send('one','sized')});
  await check(b,'不可测时解除',empty);
  await b.act(s=>s.list.firstChild.style.removeProperty('height'));
  await check(b,'仅测高恢复',[1,'one-sized',false]);
  await c.act(s=>s.root.firstChild.remove());
  await check(c,'撤销归属',empty);
  await c.act(s=>{const owner=s.root.querySelector('span').cloneNode();owner.dataset.sidebarArchiveThreadId='one';s.root.prepend(owner)});
  await check(c,'归属恢复',[1,'one-next',false]);
  await a.act(s=>{s.old=s.list;s.list=s.timeline('two');s.old.replaceWith(s.list)});
  await check(a,'整条时间线替换',[1,'two-start',false]);
  assert.equal(await a.page.evaluate(()=>window.windowTest.old.querySelectorAll('[data-plan-card]').length),0);
  await a.act(s=>{s.other=s.timeline('one');s.root.append(s.other)});
  await check(a,'多条可见时间线',empty);
  await a.act(s=>{s.list.hidden=true;s.list=s.other});
  await check(a,'保留隐藏时间线',[1,'one-next',true]);
  await a.act(s=>{s.list.remove()});
  await check(a,'暂时没有列表',empty);
  assert.equal((await a.stats()).cards.active,0);
  await a.send('one','late');
  await a.act(s=>{s.list=s.timeline('one');s.root.append(s.list)});
  await check(a,'无新通知重挂',[1,'one-late',true]);
  await a.act(s=>{s.list.querySelector('ol').hidden=false});
  await check(a,'宿主改变展开属性',[1,'one-late',true]);
  assert.equal((await a.stats()).cards.repairs,1);
  await a.act(s=>{const btn=s.list.querySelector('button');btn.click();btn.click()});
  await check(a,'同帧两次点击',[1,'one-late',true]);
  for(let i=0;i<12;i++){
    const thread=i%2?'one':'two';
    await a.act((s,t)=>{const old=s.list;s.list=s.timeline(t);old.replaceWith(s.list)},thread);
    await check(a,'反复切换 '+i,[1,thread==='one'?'one-late':'two-start',thread==='one']);
  }
  for(const w of [a,b,c]){
    await w.act(s=>{s.send('one','done');s.send('one','end');s.send('one','ignored')});
    await check(w,'同帧成功与迟到计划',[1,'one-done',true]);
  }
  await b.act(s=>s.list.querySelector('button').click());
  await check(b,'B 终态独立展开',[1,'one-done',false]);
  await check(a,'A 仍收起',[1,'one-done',true]);
  await check(c,'C 仍收起',[1,'one-done',true]);
  await a.hidden(true);
  await a.act(s=>{const old=s.list;s.list=s.timeline('two');old.replaceWith(s.list)});
  await check(a,'后台换页解除旧卡',empty);
  assert.equal((await a.stats()).cards.active,0);
  await a.send('two','updated');
  await check(a,'后台不绘制',empty);
  assert.equal(await a.hidden(false),1);
  await check(a,'恢复回调内直接命中',[1,'two-updated',false]);
  await a.act(s=>{const old=s.list;s.list=s.timeline('one');old.replaceWith(s.list)});
  await check(a,'重挂保留手动选择',[1,'one-done',true]);
  console.log('跨会话及多窗通过',checks.length);
  return c;
}

await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:false});
  const open=async()=>{
    const p=await host.browser.newPage();
    await p.goto(previewUrl+'?target=main');
    return attach(p);
  };
  const a=await attach(await client.stageZero()),b=await open();
  const c=await scenarios(a,b,open);
  await client.verify('theme',3);
  for(const w of [a,b,c])await w.close();
  await client.close();
});
