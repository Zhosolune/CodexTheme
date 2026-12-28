// 独立 Edge + 同目录独立服务。测量前任残留对验活的影响，不接触系统登录项。
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {withHost} from './host.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {updateSheet} from '../apps/theme/src/sheet.mjs';
import {randomUUID} from 'node:crypto';
import {panelEvaluate} from './panel-context.mjs';

await withHost({service:true,edge:true},async({folder,browser,startService,signal})=>{
  const page=await browser.newPage();
  await page.goto(previewUrl+'?target=main');
  const read=name=>readFile(join(folder,'.local','resident',name),'utf8')
    .catch(e=>{if(e.code!=='ENOENT')throw e;return ''});
  let owner='',current;
  // 仅在本轮旧服务已退出后做清理原型试验，真实服务的锁和交接日志留给阶段 3。
  async function retire(previous){
    return page.evaluate(`(()=>{
      const previous=${JSON.stringify(previous)};
      const key=Symbol.for('local.codex.theme.studio.sheet'),old=window[key];
      if(!old||!previous||old.owner!==previous)return 'occupied';
      const result=(${updateSheet})(null,previous);
      return result?.restored&&!window[key]&&!document.adoptedStyleSheets.includes(old)?'released':'unknown';
    })()`);
  }
  async function start(label){
    const begin=performance.now();
    current=await startService();
    const deadline=begin+35000;
    let lock;
    while(performance.now()<deadline){
      const next=await read('owner');
      if(next&&next!==owner){
        lock??=performance.now();
        if((await read('ready')).startsWith(next+' ')){
          const ready=performance.now();
          await current.verify('native');
          owner=next;
          console.log(label,JSON.stringify({startToReadyMs:Math.round(ready-begin),ownerToReadyMs:Math.round(ready-lock),
            withinInstallBudget:ready-begin<=15000}));
          if(process.env.THEME_TEST_HUB==='1')assert.ok(ready-begin<15000);
          return;
        }
      }
      await delay(50,null,{signal});
    }
    assert.fail(label+' 未取得新服务对应的验活记录');
  }
  await start('首次启动');
  await current.stop();
  assert.equal(await read('owner'),'');
  await start('正常重启');
  await current.crash();
  assert.equal(await read('owner'),owner);
  await start('前任异常退出');
  if(process.env.THEME_TEST_HUB==='1'){
    // 不向服务发送任何缺失提示。清掉整张表，必须由在线续期发现并恢复。
    const then=performance.now();
    await panelEvaluate(page,()=>{
      const key=Symbol.for('local.codex.theme.studio.sheet'),sheet=window[key];
      clearTimeout(sheet.timer);
      sheet.panel.dispose();
      document.adoptedStyleSheets=document.adoptedStyleSheets.filter(s=>s!==sheet);
      delete window[key];
    });
    await page.waitForFunction(()=>getComputedStyle(document.documentElement)
      .getPropertyValue('--codex-theme-ready').trim()==='1',null,{timeout:8500});
    await current.verify('native');
    console.log('无推送重挂 ms',Math.round(performance.now()-then));
    assert.equal(await page.evaluate(()=>document.adoptedStyleSheets.length),1);
    await current.crash();
    const saved=owner;
    const foreign=randomUUID();
    const change=value=>panelEvaluate(page,o=>{window[Symbol.for('local.codex.theme.studio.sheet')].owner=o},value);
    await change(foreign);
    current=await startService();
    await delay(1300,null,{signal});
    const intermediate=await read('owner');
    assert.ok(intermediate&&intermediate!==saved);
    assert.ok(!(await read('ready')).startsWith(intermediate+' '),'陌生归属误报成功');
    await current.crash();
    assert.equal(await panelEvaluate(page,o=>window[Symbol.for('local.codex.theme.studio.sheet')]?.owner===o,foreign),true);
    await change(saved);
    await start('连续异常退出');
    await current.stop();
    assert.equal(await page.evaluate(()=>document.adoptedStyleSheets.length),0);
    await page.close();
    return;
  }
  await current.crash();
  const previous=await read('owner');
  assert.equal(previous,owner);
  assert.equal(await retire(''),'occupied');
  assert.equal(await retire(randomUUID()),'occupied');
  // 旧服务连续重启会覆盖原归属。只检查本轮旧值，绝不从页面反推清理凭据。
  current=await startService();
  const deadline=performance.now()+3000;
  while(await read('owner')===previous&&performance.now()<deadline)await delay(30,null,{signal});
  const intermediate=await read('owner');
  assert.ok(intermediate&&intermediate!==previous);
  await current.crash();
  assert.ok(!(await read('ready')).startsWith(intermediate+' '),'残留占用时误报验活');
  assert.equal(await retire(intermediate),'occupied');
  const startTime=performance.now();
  assert.equal(await retire(previous),'released');
  console.log('前任旧版表精确清理原型耗时 ms',Math.round(performance.now()-startTime));
  await start('确认清理后重启');
  await current.stop();
  assert.equal(await page.evaluate(()=>document.adoptedStyleSheets.length),0);
  await page.close();
});
