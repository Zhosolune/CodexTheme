// 正式接收器、隔离世界、服务工作线程与 SQLite 走同一条链，不注入测试渲染器。
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {readFile,unlink,writeFile} from 'node:fs/promises';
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
        step:['整理本地数据','更新任务清单','检查 <img src=x> 文字','检查追加消息','检查恢复'][i]
      }));
      const end=['completed','failed','interrupted'].includes(code);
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
    if(all.length!==1||all[0].lastChild.hidden!==folded)return false;
    const end={回复完成:'completed',失败:'failed',中断:'interrupted'}[expected];
    return end?all[0].dataset.end===end&&all[0].firstChild.ariaLabel.includes(expected):
      all[0].firstChild.textContent.includes(expected);
  },[selector,expected,folded],{timeout:6000});
  const card=page.locator(selector);
  assert.equal(await card.locator('button').getAttribute('aria-expanded'),String(!folded));
  assert.equal(await card.locator('img').count(),0);
  assert.ok(await card.evaluate(c=>c.scrollWidth<=c.clientWidth+1&&c.previousElementSibling.querySelector('[data-user-message-bubble]')!==null));
}

// 宿主可先渲染活动摘要，也可能等到历史恢复后才挂载用时按钮。两个入口各自控制自己的内容。
async function checkArchive(page){
  await show(page,'a','archive');
  await page.evaluate(()=>{
    const turn=document.querySelector('[data-turn-transcript]');
    turn.querySelector('[data-turn-activity-window]').insertAdjacentHTML('beforebegin',`
      <div data-turn-section="disclosure" id="duration">
        <div style="font:14px/22px sans-serif;color:#656965">
          <button style="display:inline-flex;vertical-align:top" data-turn-disclosure-button aria-expanded="false">用时 3 分钟 12 秒 ›</button>
        </div>
      </div>
      <div data-turn-section="recap"><button data-turn-disclosure-button>其他活动</button></div>
      <div data-turn-transcript><div data-turn-section="disclosure"><button data-turn-disclosure-button>内嵌</button></div></div>`);
    const elapsed=document.querySelector('#duration button');
    elapsed.onclick=()=>elapsed.ariaExpanded=String(elapsed.ariaExpanded!=='true');
  });
  const card=page.locator(selector),toggle=page.locator('[data-plan-archive-toggle]');
  const elapsed=page.locator('#duration [data-turn-disclosure-button]');
  const attached=page.locator('#duration [data-turn-disclosure-button] + [data-plan-archive-toggle]');
  await emit(page,[['archive','ccc']]);
  await check(page,'3/3',false);
  assert.equal(await toggle.count(),0,'全部步骤完成但尚未结束时保留实时卡片');
  await emit(page,[['archive','completed']]);
  await attached.waitFor({timeout:3000});
  assert.equal(await toggle.count(),1);
  assert.equal(await card.isVisible(),false);
  assert.deepEqual(await toggle.evaluate(e=>{
    const a=e.previousElementSibling.getBoundingClientRect(),b=e.getBoundingClientRect();
    const style=getComputedStyle(e);
    return [e.innerText.replace(/\s+/g,''),e.ariaExpanded,b.left>a.right,Math.abs(a.y-b.y)<1,
      style.borderWidth,style.boxShadow,e.querySelector('i').checkVisibility(),e.querySelector('svg').checkVisibility()];
  }),['任务清单3/3','false',true,true,'0px','none',false,true]);
  // 深色主题的正文比辅助文字亮。对照实际正文颜色，避免把悬停色写死为黑色。
  async function checkHover(){
    await page.mouse.move(0,0);
    const before=await toggle.evaluate(e=>getComputedStyle(e).color);
    await toggle.hover();
    const ink=await page.evaluate(()=>getComputedStyle(document.body).color);
    assert.notEqual(before,ink);
    assert.deepEqual(await toggle.evaluate(e=>[getComputedStyle(e).backgroundColor,
      ...[e,...e.querySelectorAll('b,small,svg')].map(n=>getComputedStyle(n).color)]),
      ['rgba(0, 0, 0, 0)',ink,ink,ink,ink]);
  }
  await checkHover();
  await page.getByRole('button',{name:'夜航',exact:true}).press('Enter');
  await checkHover();
  await page.getByRole('button',{name:'草墨石砚',exact:true}).press('Enter');
  // 等待真实的旋转过渡结束，避免只检查 CSS 声明或依赖固定延迟。
  const arrow=toggle.locator('[data-plan-icon="chevron"]');
  await arrow.evaluate(icon=>icon.addEventListener('transitionend',event=>{
    if(event.propertyName==='transform')icon.dataset.finished=icon.parentElement.ariaExpanded;
  }));
  const settled=state=>page.waitForFunction(state=>
    document.querySelector('[data-plan-archive-toggle] svg').dataset.finished===state,state,{timeout:2000});
  await toggle.click();
  await card.waitFor({timeout:3000});
  await settled('true');
  assert.equal(await elapsed.getAttribute('aria-expanded'),'false');
  assert.deepEqual(await card.evaluate(e=>{
    const list=e.querySelector('ol'),row=e.previousElementSibling,button=row.querySelector('[data-plan-archive-toggle]');
    return [e.children.length,list.children.length,list.id===button.getAttribute('aria-controls'),button.ariaExpanded,
      list.getBoundingClientRect().top>=row.getBoundingClientRect().bottom,getComputedStyle(list).borderRadius];
  }),[1,3,true,'true',true,'13px']);
  await elapsed.click();
  assert.equal(await elapsed.getAttribute('aria-expanded'),'true');
  assert.equal(await card.isVisible(),true);
  await toggle.press('Space');
  await card.waitFor({state:'hidden',timeout:3000});
  await settled('false');
  await page.emulateMedia({reducedMotion:'reduce'});
  await toggle.press('Enter');
  await card.waitFor({timeout:3000});
  assert.equal(await arrow.evaluate(e=>getComputedStyle(e).transitionDuration),'0s');
  await page.emulateMedia({reducedMotion:'no-preference'});
  // 原生用时入口暂时撤销、重新挂载或仅替换按钮时不能丢失折叠选择或出现双入口。
  await elapsed.evaluate(el=>el.removeAttribute('data-turn-disclosure-button'));
  await check(page,'3/3',false);
  assert.equal(await card.locator('[data-plan-archive-toggle]').count(),1);
  assert.equal(await toggle.evaluate(el=>el===document.activeElement),true);
  await checkHover();
  await page.locator('#duration button').evaluate(el=>el.setAttribute('data-turn-disclosure-button',''));
  await attached.waitFor({timeout:3000});
  await page.locator('#duration').evaluate(el=>el.setAttribute('aria-hidden','true'));
  await check(page,'3/3',false);
  await page.locator('#duration').evaluate(el=>el.removeAttribute('aria-hidden'));
  await attached.waitFor({timeout:3000});
  await elapsed.evaluate(el=>el.replaceWith(el.cloneNode(true)));
  await page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
  assert.equal(await attached.count(),1);
  assert.equal(await toggle.count(),1);
  assert.equal(await card.isVisible(),true);
}

// 服务重启后只有未决快照，宿主仍显示本轮的第 4 / 4 步，没有新的计划通知。
async function checkRecovery(page,restart,handover){
  const card=page.locator(selector),icon=card.locator('[data-plan-icon="inProgress"]');
  const frame=()=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
  const state=async(end,spinning=false)=>{
    await frame();
    const progress=await page.evaluate(()=>{
      const visible=id=>document.getElementById(id).checkVisibility();
      const card=document.querySelector('[data-plan-card]');
      return [card.dataset.end,!!card.querySelector('[data-plan-icon="inProgress"]').getAnimations().length,
        visible('nativeStep'),visible('nativeTip'),visible('fileStats'),visible('otherTip')];
    });
    assert.deepEqual(progress,[end,spinning,!!end,!!end,true,true],'终态、旋转、原生入口和浮层、文件统计及其他提示');
  };
  await page.emulateMedia({reducedMotion:'no-preference'});
  await page.evaluate(()=>{
    window.planDOM.composer.insertAdjacentHTML('beforebegin',`<div data-in-progress-fixed-content id="nativeBar">
      <div class="flex max-w-full min-w-0 shrink-0" id="nativeStep"><span class="cursor-interaction text-size-chat">
      <span class="whitespace-nowrap tabular-nums" id="stepNumber">第 4 / 4 步</span></span></div>
      <div id="fileStats">+12</div></div>`);
    window.planDOM.scope.insertAdjacentHTML('beforeend',`<div data-radix-popper-content-wrapper id="nativeTip">
      <div class="vertical-scroll-fade-mask"><div class="max-w-80 items-start"><span class="text-size-chat max-w-72 break-words leading-4">检查追加消息</span></div></div>
      </div><div data-radix-popper-content-wrapper id="otherTip">普通提示</div>`);
  });
  await state('',true);
  await check(page,'3/4',false);
  assert.equal(await card.locator('b').textContent(),'任务清单');
  const angle=()=>icon.evaluate(e=>getComputedStyle(e).transform);
  const before=await angle();
  await frame();
  assert.notEqual(await angle(),before,'恢复后的进度图标实际旋转');
  await page.emulateMedia({reducedMotion:'reduce'});
  await state('');
  await page.emulateMedia({reducedMotion:'no-preference'});
  await card.locator('button').click();
  await check(page,'3/4',true);
  assert.equal(await card.locator('button span').textContent(),'检查追加消息');
  await card.locator('button').click();
  await check(page,'3/4',false);
  const number=text=>page.locator('#stepNumber').evaluate((e,t)=>e.firstChild.data=t,text);
  await number('第 2 / 4 步');await state('unconfirmed');
  await number('第 4 / 5 步');await state('unconfirmed');
  await number('第 4 / 4 步');await state('',true);
  await page.evaluate(()=>window.planDOM.composer.before(window.planDOM.row('newer')));
  await state('unconfirmed');
  await page.locator('[data-turn-key="history-newer"]').evaluate(e=>e.remove());
  await state('',true);
  // 同一会话同时有两份数字相同的未决记录时，不能仅凭位置认定哪一份还在运行。
  await page.evaluate(()=>window.planDOM.list.prepend(window.planDOM.row('older')));
  await page.waitForFunction(()=>document.querySelectorAll('[data-plan-card][data-end="unconfirmed"]').length===2,undefined,{timeout:3000});
  await state('unconfirmed');
  await page.locator('[data-turn-key="history-older"]').evaluate(e=>e.remove());
  await state('',true);
  await page.evaluate(()=>{window.bar=document.getElementById('nativeBar');window.bar.remove()});
  await check(page,'待确认',false);
  assert.equal(await icon.evaluate(e=>e.getAnimations().length),0);
  await page.evaluate(()=>window.planDOM.composer.before(window.bar));
  await state('',true);
  // 保持同一文档与原生入口，先收到同一份实时计划，再让服务在任务中途退出并接管。
  await emit(page,[['4','ccci']]);
  await restart();
  await check(page,'3/4',false);
  await state('',true);
  // 显式重启时即使旧服务已经退出，也必须沿用原来的卡片、动画和原生入口遮盖。
  await emit(page,[['4','ccci']]);
  await page.evaluate(()=>{
    const card=document.querySelector('[data-plan-card]');
    const icon=card.querySelector('[data-plan-icon="inProgress"]'),animation=icon.getAnimations()[0];
    let frames=0,failed=0,prev=animation.currentTime,id;
    function sample(){
      frames++;
      if(!card.isConnected||!icon.checkVisibility()||animation!==icon.getAnimations()[0]||
         animation.playState!=='running'||animation.currentTime<prev||
         ['nativeStep','nativeTip'].some(n=>document.getElementById(n).checkVisibility()))failed++;
      prev=animation.currentTime;
      id=requestAnimationFrame(sample);
    }
    sample();
    window.finishRestart=()=>{cancelAnimationFrame(id);return {frames,failed}};
  });
  await handover(async()=>{
    await check(page,'3/4',false);
    await state('',true);
    // 断开期间的另一轮通知仍应进入本地历史，首次读取也不能因绑定断开而丢失。
    await emit(page,[['gap','ci'],['gap','completed']]);
    await page.evaluate(()=>window.planDOM.list.prepend(window.planDOM.row('2')));
    await frame();
  });
  await page.waitForFunction(()=>!!document.querySelector('[data-plan-card][data-end="failed"]'),undefined,{timeout:4000});
  await page.locator('[data-turn-key="history-2"]').evaluate(e=>e.remove());
  await check(page,'3/4',false);
  await state('',true);
  const samples=await page.evaluate(()=>window.finishRestart());
  assert.ok(samples.frames>2);
  assert.equal(samples.failed,0,'交接全程没有卡片丢失、动画重建或原生任务入口闪现');
  await emit(page,[['4','interrupted']]);
  await check(page,'中断',false);
  await state('interrupted');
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
  await emit(page,[['1','ccipp']]);
  await check(page,'2/5',false);
  await emit(page,[['1','cip']]);
  await check(page,'1/3',false);
  // 同一轮追加带图片的指令，主问题仍是本轮的插入锚点。
  await page.evaluate(()=>{
    const extra=document.createElement('div');
    extra.innerHTML='<img alt="附件"><div data-user-message-bubble>补充指令</div>';
    document.querySelector('[data-turn-activity-window]').after(extra);
  });
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
  assert.equal(await page.locator(selector).count(),1,'同轮追加消息后保留卡片');
  await emit(page,[['1','ccipp']]);
  await check(page,'2/5',false);
  // 进度更新撞上首条消息暂时不可见，重新显示时没有新的计划通知。
  const anchor=page.locator('[data-turn-transcript] > div').first();
  await anchor.evaluate(e=>e.style.opacity='0');
  await emit(page,[['1','cccip']]);
  await page.waitForSelector(selector,{state:'detached',timeout:3000});
  assert.deepEqual(await shown('pill','todo'),[true,true]);
  await anchor.evaluate(e=>e.style.opacity='1');
  await check(page,'3/5',false);
  // 同轮内嵌内容和已隐藏的活动占位都不应改变主问题的位置。
  await page.evaluate(()=>{
    const turn=document.querySelector('[data-turn-transcript]');
    turn.insertAdjacentHTML('beforeend','<div data-turn-transcript><div data-user-message-bubble>内嵌消息</div></div>');
    turn.insertAdjacentHTML('afterbegin','<div hidden data-turn-activity-window></div>');
  });
  await emit(page,[['1','cip']]);
  await check(page,'1/3',false);
  assert.equal(await page.locator(selector).evaluate(e=>e.previousElementSibling.querySelector('[data-user-message-bubble]').textContent),'用户消息');
  assert.deepEqual(await shown('pill','todo','tip','other'),[false,false,false,true]);
  // Store 的提示触发器使用 Slot，把交互类合并到进度文字的外层 span。
  await page.locator('#todo').evaluate(e=>{
    const label=e.querySelector('.text-size-chat');
    label.classList.add('cursor-interaction');
    e.replaceChildren(label);
  });
  assert.deepEqual(await shown('pill','todo'),[false,false],'合并类名后仍隐藏原生步骤和空壳');
  // 共享栏的任务和文件统计来自同一个 portal，旁边的宿主操作独立存在。
  await page.locator('#pill').evaluate(pill=>{
    const copy=pill.cloneNode(true);
    copy.id='sharedRail';
    copy.className='contents';
    copy.dataset.inProgressFixedContent='';
    copy.querySelector('#todo').id='sharedTodo';
    pill.parentElement.insertAdjacentHTML('afterend',`<div class="rounded-3xl">
      <div id="shared" data-above-composer-progress-content></div>
      <span id="bullet" class="text-secondary" aria-hidden="true">·</span><button id="action">操作</button></div>`);
    document.getElementById('shared').append(copy);
  });
  assert.deepEqual(await shown('shared','sharedTodo','bullet','action'),[false,false,false,true]);
  await page.locator('#sharedTodo').evaluate(e=>e.insertAdjacentHTML('afterend','<div id="sharedDiff">变更统计</div>'));
  assert.deepEqual(await shown('shared','sharedTodo','bullet','action','sharedDiff'),[true,false,true,true,true]);
  await page.locator('#todo').evaluate(e=>e.insertAdjacentHTML('afterend',`<div class="flex items-center">
    <svg class="text-secondary" id="separator" width="4" height="4"></svg>
    <button id="diff" class="cursor-interaction"><span class="tabular-nums">+12</span></button></div>`));
  assert.deepEqual(await shown('diff','separator','todo'),[true,false,false]);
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
    ['1','ipp','b'],['1','interrupted','b'],['3','ipp'],['3',''],['older','ccci'],['4','ccci']]);
  await check(page,'回复完成',false);
  assert.deepEqual(await shown('todo','tip','diff','separator','sharedTodo'),[true,true,true,true,true]);
  assert.equal(await button.locator('b').textContent(),'任务清单');
  assert.equal(await page.locator(selector+' li svg[data-plan-icon="completed"]').count(),3);
  await show(page,'b');await check(page,'中断',false);
  assert.equal(await spinning(),false);
  await show(page);await check(page,'3/3',false);
  await checkArchive(page);
  await toggle.click({timeout:4000});
  await page.waitForFunction(()=>!window.__codexThemePlans,undefined,{timeout:4000});
  assert.equal(await page.locator('[data-plan-archive-toggle]').count(),0);
  assert.equal(await page.locator('#duration button').count(),1);
  await toggle.click({timeout:4000});
  await page.waitForFunction(()=>!!document.querySelector('#duration [data-plan-archive-toggle]'),undefined,{timeout:4000});
  await client.close();
  const data=await readFile(join(host.folder,'.local','data','task-plans.db'));
  assert.ok(!data.includes('PRIVATE_FIXTURE_SENTINEL'));
  let service=await host.startService();
  const fresh=await host.browser.newPage();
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
  const resident=join(host.folder,'.local','resident');
  async function pauseForRestart(){
    const marker=join(resident,'restart-plans');
    await writeFile(marker,await readFile(join(resident,'owner')));
    await service.stop();
    await unlink(marker);
  }
  await checkRecovery(fresh,async()=>{
    await service.stop();
    assert.equal(await fresh.locator(selector).count(),0);
    assert.equal(await fresh.locator('#nativeStep').isVisible(),true);
    assert.equal(await fresh.locator('#nativeTip').isVisible(),true);
    service=await host.startService();
  },async gap=>{
    await pauseForRestart();
    await gap();
    service=await host.startService();
  });
  await service.stop();
  assert.equal(await fresh.locator(selector).count(),0);
  service=await host.startService();
  await show(fresh,'a','gap');await check(fresh,'回复完成',false);
  await show(fresh,'a','3');
  await fresh.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
  assert.equal(await fresh.locator(selector).count(),0);
  await show(fresh,'a','4');await check(fresh,'中断',false);
  // 新进程启动前关闭清单，不能继续沿用老配对。
  await pauseForRestart();
  assert.equal(await fresh.locator(selector).count(),1);
  await writeFile(join(resident,'task-plans'),'off');
  service=await host.startService();
  await fresh.waitForFunction(()=>!window.__codexThemePlans,undefined,{timeout:4000});
  assert.equal(await fresh.locator(selector).count(),0);
  await service.stop();
  await unlink(join(resident,'task-plans'));
  service=await host.startService();
  await show(fresh,'a','expires');
  await emit(fresh,[['expires','ip']]);
  await check(fresh,'0/2',false);
  await pauseForRestart();
  assert.equal(await fresh.locator(selector).count(),1);
  await fresh.waitForFunction(()=>!window.__codexThemePlans&&!document.querySelector('[data-plan-card]')&&
    !window.planDOM.list.hasAttribute('data-codex-theme-has-plan'),undefined,{timeout:24000});
  console.log('正式任务清单 · 实时、键盘、终态、撤回、切换、虚拟行重挂、跨进程恢复、重启逐帧连续、交接期间读写与超时自清通过');
});
