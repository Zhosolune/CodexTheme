// 独立 Edge + 同目录独立服务。测量前任残留对验活的影响，不接触系统登录项。
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {withHost} from './host.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {randomUUID} from 'node:crypto';
import {panelEvaluate} from './panel-context.mjs';

await withHost({service:true,edge:true},async({folder,browser,startService,signal})=>{
  const page=await browser.newPage();
  await page.goto(previewUrl+'?target=main');
  const read=name=>readFile(join(folder,'.local','resident',name),'utf8')
    .catch(e=>{if(e.code!=='ENOENT')throw e;return ''});
  let owner='',current;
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
          assert.ok(ready-begin<15000);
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
  {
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
  }
});
