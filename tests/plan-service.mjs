// 正式接收器、隔离世界、服务工作线程与 SQLite 走同一条链，不注入测试渲染器。
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {readFile} from 'node:fs/promises';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {prepareCards} from './plan-dom.mjs';

process.env.THEME_TEST_PLAN='production';
delete process.env.THEME_TEST_PLAN_FAULT;
const selector='[data-plan-card]';
async function show(page,thread='a',turn='1'){
  await prepareCards(page,false,{thread,turn});
  await page.evaluate(()=>window.planDOM.list.dataset.appActionTimelineScroll='');
  await page.waitForFunction(()=>!!window.__codexThemePlans,undefined,{timeout:8000});
}
async function emit(page,events){
  await page.evaluate(events=>{
    for(const [turn,code,threadId='a'] of events){
      const plan=[...code].map((key,i)=>({
        status:({c:'completed',i:'inProgress',p:'pending'})[key],
        step:['整理本地数据','更新任务清单','检查 <img src=x> 文字'][i]
      }));
      const end=code.length>3;
      const params=end?{threadId,turn:{id:turn,status:code}}:{threadId,turnId:turn,plan};
      const data={type:'mcp-notification',hostId:'local',method:end?'turn/completed':'turn/plan/updated',
        params,other:'PRIVATE_FIXTURE_SENTINEL'};
      window.dispatchEvent(new MessageEvent('message',{source:window,origin:location.origin,data}));
    }
  },events);
}
async function check(page,expected,folded){
  await page.waitForFunction(([selector,expected,folded])=>{
    const all=document.querySelectorAll(selector);
    return all.length===1&&all[0].lastChild.hidden===folded&&
      (expected==='回复完成'?all[0].dataset.end==='completed':all[0].firstChild.textContent.includes(expected));
  },[selector,expected,folded],{timeout:6000});
  const card=page.locator(selector);
  assert.equal(await card.locator('button').getAttribute('aria-expanded'),String(!folded));
  assert.equal(await card.locator('img').count(),0);
  assert.ok(await card.evaluate(c=>c.scrollWidth<=c.clientWidth+1&&c.previousElementSibling.querySelector('[data-user-message-bubble]')!==null));
}
await withHost({service:true},async host=>{
  const client=await openClient(host,{service:false});
  const page=await client.stageZero();
  const toggle=page.getByRole('switch',{name:'动态任务清单'});
  await page.waitForFunction(()=>!!window.__codexThemePlans);
  await toggle.click({timeout:4000});
  await page.waitForFunction(()=>!window.__codexThemePlans,undefined,{timeout:4000});
  assert.equal(await toggle.getAttribute('aria-checked'),'false');
  await toggle.click();
  await show(page);
  await page.evaluate(()=>{
    window.planDOM.composer.insertAdjacentHTML('beforebegin',`<div data-in-progress-fixed-content>
      <div class="rounded-3xl" id="pill"><div class="flex max-w-full min-w-0 shrink-0" id="todo">
      <span class="cursor-interaction"><span class="text-size-chat"><span class="whitespace-nowrap tabular-nums">第 1 / 3 步</span></span></span>
      </div><div data-above-composer-fixed-content-portal></div></div></div>`);
    window.planDOM.scope.insertAdjacentHTML('beforeend',`<div data-radix-popper-content-wrapper id="tip">
      <div class="vertical-scroll-fade-mask"><div class="max-w-80 items-start"><span class="text-size-chat max-w-72 break-words leading-4">任务</span></div></div>
      </div><div data-radix-popper-content-wrapper id="other">普通提示</div>`);
  });
  const shown=async(...ids)=>Promise.all(ids.map(id=>page.locator('#'+id).isVisible()));
  assert.deepEqual(await shown('pill','todo','tip'),[true,true,true]);
  assert.equal(await page.evaluate(()=>typeof window.__codexThemeBridge),'undefined');
  await emit(page,[['1','ipp'],['1','cip'],['1','cip']]);
  await check(page,'1/3',false);
  // 同一轮追加带图片的指令，主问题仍是本轮的插入锚点。
  await page.evaluate(()=>{
    const extra=document.createElement('div');
    extra.innerHTML='<img alt="附件"><div data-user-message-bubble>补充指令</div>';
    document.querySelector('[data-turn-activity-window]').after(extra);
  });
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
  assert.equal(await page.locator(selector).count(),1,'同轮追加消息后保留卡片');
  assert.deepEqual(await shown('pill','todo','tip','other'),[false,false,false,true]);
  await page.locator('#pill').evaluate(e=>e.insertAdjacentHTML('beforeend','<div id="diff">变更统计</div>'));
  assert.deepEqual(await shown('diff','todo'),[true,false]);
  const button=page.locator(selector+' button');
  const spinner=page.locator(selector+' [data-plan-icon="inProgress"]');
  assert.equal(await button.locator('svg[data-plan-icon="chevron"]').count(),1);
  assert.equal(await button.locator('b').textContent(),'任务清单');
  assert.equal(await button.locator('span').textContent(),'');
  assert.equal(await page.locator(selector+' li svg[data-plan-icon="completed"]').count(),1);
  assert.equal(await page.locator(selector+' li svg[data-plan-icon="pending"]').count(),1);
  const spinning=()=>spinner.evaluate(e=>getComputedStyle(e).animationName!=='none');
  await page.emulateMedia({reducedMotion:'no-preference'});
  assert.equal(await spinning(),true);
  await page.emulateMedia({reducedMotion:'reduce'});
  assert.equal(await spinning(),false);
  await page.emulateMedia({reducedMotion:'no-preference'});
  await button.press('Enter');
  await emit(page,[['1','cci']]);
  await check(page,'2/3',true);
  assert.equal(await button.locator('span').textContent(),'检查 <img src=x> 文字');
  await button.press('Space');
  await check(page,'2/3',false);
  assert.equal(await button.locator('span').textContent(),'');
  await emit(page,[['1','ccc'],['1','completed'],['1','ipp'],['2','ipp'],['2','failed'],
    ['1','ipp','b'],['1','interrupted','b'],['3','ipp'],['3',''],['4','cip']]);
  await check(page,'回复完成',false);
  assert.deepEqual(await shown('todo','tip'),[true,true]);
  assert.equal(await button.locator('b').textContent(),'任务清单');
  assert.equal(await page.locator(selector+' li svg[data-plan-icon="completed"]').count(),3);
  await show(page,'b');await check(page,'中断',false);
  assert.equal(await spinning(),false);
  await show(page);await check(page,'3/3',false);
  await client.close();
  const data=await readFile(join(host.folder,'.local','data','task-plans.db'));
  assert.ok(!data.includes('PRIVATE_FIXTURE_SENTINEL'));
  const service=await host.startService(),fresh=await host.browser.newPage();
  await fresh.goto(previewUrl+'?target=main');
  await show(fresh);await check(fresh,'回复完成',true);
  await fresh.locator(selector+' button').click();
  await fresh.evaluate(()=>window.planDOM.list.querySelector('article').remove());
  await fresh.waitForSelector(selector,{state:'detached',timeout:3000});
  await fresh.evaluate(()=>window.planDOM.composer.before(window.planDOM.row('1')));
  await check(fresh,'3/3',false);
  await show(fresh,'a','2');await check(fresh,'失败',false);
  await show(fresh,'b');await check(fresh,'中断',false);
  await show(fresh,'a','4');await check(fresh,'待确认',false);
  await emit(fresh,[['4','interrupted']]);await check(fresh,'中断',false);
  await show(fresh,'a','3');
  await fresh.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
  assert.equal(await fresh.locator(selector).count(),0);
  await service.stop();
  assert.equal(await fresh.evaluate(()=>typeof window.__codexThemePlans),'undefined');
  console.log('正式任务清单 · 实时、键盘、终态、撤回、切换、虚拟行重挂与跨进程恢复通过');
});
