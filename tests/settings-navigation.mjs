// 按 Store 设置页的侧栏标识、兄弟关系和内容滚动容器搭建隔离夹具。
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {writeFile,rm} from 'node:fs/promises';
import {withHost} from './host.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {prepareCards} from './plan-dom.mjs';

process.env.THEME_TEST_PLAN='production';
function settings(){
  const frame=document.createElement('div');
  frame.id='settings-test';
  frame.innerHTML=`<style>
    #settings-test{display:flex;height:100dvh;font:14px/20px "Segoe UI","Microsoft YaHei UI",sans-serif;
      color:var(--studio-text,#202124);background:var(--studio-chat,white);--color-text-secondary:#676d67;--color-border:#d6ddd6}
    #settings-test aside{width:235px;flex:none;padding:22px 10px;background:var(--studio-side,#f4f5f4)}
    #settings-test .sidebar-item{height:30px;text-align:left;display:flex;width:100%;padding:5px 8px;
      justify-content:flex-start;border-radius:9px;color:inherit;margin:1px 0}
    #settings-test .sidebar-item>div{display:flex;align-items:center;gap:8px;min-width:0}
    #settings-test .sidebar-item:hover,#settings-test .bg-secondary-ghost-hover{background:#8882}
    #settings-test .icon-leading-slot{display:flex;width:16px}
    #settings-test svg{width:16px;height:16px;stroke:currentColor;stroke-width:1.6;fill:none;stroke-linejoin:round;stroke-linecap:round}
    #settings-test small{display:block;padding:0 8px 9px;font-size:13px;opacity:.73}
    #settings-test [data-settings-panel]{min-width:0;flex:1;display:flex;flex-direction:column}
    #settings-test #official{overflow:auto;height:100%;padding:20px}
    #settings-test #official section{min-height:1100px}
  </style>
  <aside data-sidebar-navigation-root><nav class="sidebar-navigation">
    <div data-settings-nav-scroll-container="true"><small>应用</small><div data-sidebar-nav-list></div></div>
  </nav></aside>
  <div data-settings-panel="true"><div id="official"><section>
    <h2>视觉风格</h2><div><div data-settings-search-entry="appearance-mode">浅色</div>
    <div data-settings-search-entry="appearance-theme"><button>官方配色</button></div></div>
  </section></div></div>`;
  const entries=[
    ['general','常规','M10 3h4l1 3 3-1 2 4-2 2v2l2 2-2 4-3-1-1 3h-4l-1-3-3 1-2-4 2-2v-2L4 9l2-4 3 1z M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0'],
    ['appearance','外观','M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1'],
    ['notifications','通知','M4 17h16l-2-4V9a6 6 0 0 0-12 0v4zM10 20q2 3 4 0'],
    ['voice','语音','M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 11a7 7 0 0 0 14 0M12 18v3']
  ];
  for(const [slug,name,path] of entries){
    const b=document.createElement('button');b.className='sidebar-item text-default';
    b.dataset.settingsPanelSlug=slug;
    b.innerHTML='<div class="flex"><span class="icon-leading-slot"><svg viewBox="0 0 24 24"><path d="'+path+'"/></svg></span><span>'+name+'</span></div>';
    b.onclick=()=>{
      for(const el of frame.querySelectorAll('[data-settings-panel-slug]')){
        el.removeAttribute('aria-current');el.classList.remove('bg-secondary-ghost-hover');
      }
      b.setAttribute('aria-current','page');b.classList.add('bg-secondary-ghost-hover');
    };
    frame.querySelector('[data-sidebar-nav-list]').append(b);
    if(slug==='appearance')b.click();
  }
  document.body.replaceChildren(frame);
}

await withHost({service:true},async host=>{
  const page=await host.browser.newPage({viewport:{width:1120,height:840}});
  page.setDefaultTimeout(6500);
  await page.goto(previewUrl+'?target=main');
  await page.evaluate(settings);
  const service=await host.startService();
  const nav=page.locator('[data-codex-theme-nav]'),appearance=page.locator('[data-settings-panel-slug=appearance]');
  const official=page.locator('#official'),panel=page.locator('[data-codex-theme-studio]');
  const theme=panel.getByRole('switch',{name:'主题美化'}),plans=panel.getByRole('switch',{name:'动态任务清单'});
  const receiver=on=>page.waitForFunction(on=>!!window.__codexThemePlans===on,on);
  const mode=value=>page.waitForFunction(value=>getComputedStyle(document.documentElement).getPropertyValue('--codex-theme-mode').trim()===value,value);
  await nav.waitFor();
  assert.equal(await page.locator('[data-settings-panel-slug=appearance] + [data-codex-theme-nav]').count(),1);
  assert.equal(await panel.count(),0);
  await official.evaluate(el=>el.scrollTop=90);
  await nav.press('Enter');await theme.waitFor();
  assert.equal(await official.isVisible(),false);
  assert.equal(await page.locator('nav [aria-current=page]').count(),1);
  assert.equal(await nav.getAttribute('aria-current'),'page');
  assert.equal(await theme.getAttribute('aria-checked'),'false');
  await receiver(true);
  await plans.click();await receiver(false);
  await theme.click();await mode('theme');await receiver(false);
  await plans.click();await receiver(true);
  await page.mouse.move(0,0);
  if(process.argv.includes('--preview'))await page.screenshot({path:'docs/images/settings-page.png'});
  for(const width of [1120,760,540]){
    await page.setViewportSize({width,height:650});
    assert.ok(await page.locator('[data-codex-theme-page]').evaluate(el=>el.scrollWidth<=el.clientWidth+1),'内容溢出 '+width);
  }
  await page.setViewportSize({width:1120,height:840});
  await theme.click();await mode('native');await receiver(true);
  assert.equal(await page.locator('[data-codex-theme-locked]').count(),0);
  // 使用官方外观时真实走一次接收、渲染和停用路径，防止只切换了开关的视觉状态。
  await prepareCards(page,false,{thread:'fixture',turn:'reply'});
  await page.evaluate(()=>{
    window.planDOM.list.dataset.appActionTimelineScroll='';
    // file: 夹具的 postMessage 来源为 null，按正式测试协议显式构造同源事件。
    const data={type:'mcp-notification',hostId:'local',method:'turn/plan/updated',
      params:{threadId:'fixture',turnId:'reply',plan:[{step:'核对独立显示',status:'inProgress'}]}};
    window.dispatchEvent(new MessageEvent('message',{source:window,origin:location.origin,data}));
  });
  await page.locator('[data-plan-card] li').waitFor();
  await page.evaluate(()=>window.planDOM.scope.style.left='-2000px');
  await plans.click();await receiver(false);
  assert.equal(await page.locator('[data-plan-card]').count(),0);
  await plans.click();await receiver(true);await mode('native');
  await page.evaluate(()=>window.planDOM.scope.remove());
  await theme.click();await mode('theme');
  await appearance.click();
  assert.equal(await panel.count(),0);
  assert.equal(await official.evaluate(el=>el.scrollTop),90);
  assert.equal(await page.locator('[data-codex-theme-locked]').count(),2);
  await page.locator('[data-codex-theme-link]').click();
  await theme.waitFor();
  await page.locator('[data-settings-panel-slug=notifications]').click();
  assert.equal(await panel.count(),0);
  await nav.click();await page.keyboard.press('Escape');
  assert.equal(await page.locator('[data-settings-panel-slug=notifications]').getAttribute('aria-current'),'page');
  await page.evaluate(settings);
  await nav.click();await theme.waitFor();
  const marker=join(host.folder,'.local','resident','safe-mode');
  await writeFile(marker,'1');await receiver(false);
  await panel.getByRole('button',{name:'退出安全模式'}).waitFor();
  await rm(marker);await receiver(true);await theme.waitFor();
  assert.equal(await plans.getAttribute('aria-checked'),'true');
  await service.stop();
  assert.equal(await page.locator('[data-codex-theme-nav],[data-codex-theme-page],[data-codex-theme-link],[data-codex-theme-covered],[data-codex-theme-muted],[data-codex-theme-locked]').count(),0);
  assert.ok(await official.isVisible());
  assert.equal(await appearance.getAttribute('aria-current'),'page');
  console.log('独立设置页 · 入口定位、原生导航、开关组合、重挂、安全模式、窄屏和退出恢复通过');
});
