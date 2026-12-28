// 仅冻结本轮无头 Edge 中的一个页面，不更改操作系统的睡眠或电源设置。
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';

await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:false});
  const first=await client.stageZero();
  const url=previewUrl+'?target=main';
  const check=async(page,color)=>{
    const handle=await page.waitForFunction(expected=>{
      const css=getComputedStyle(document.documentElement);
      return css.getPropertyValue('--codex-theme-ready').trim()==='1'&&
        css.getPropertyValue('--studio-accent').trim()===expected;
    },color,{timeout:12000});
    await handle.dispose();
    assert.equal(await page.evaluate(()=>document.adoptedStyleSheets.length),1);
  };
  const spans=[];
  for(let i=0;i<20;i++){
    const page=await host.browser.newPage();
    const start=performance.now();
    await page.goto(url);
    await check(page,'#386b4b');
    spans.push(Math.round(performance.now()-start));
    if(i%4===0){
      await page.goto(previewUrl);
      assert.equal(await page.evaluate(()=>document.adoptedStyleSheets.length),0);
      await page.goto(url);
      await check(page,'#386b4b');
    }
    await page.close();
  }
  spans.sort((a,b)=>a-b);
  await client.verify('theme',1);
  console.log('新窗导航至面板就绪 ms',JSON.stringify({n:spans.length,p95:spans[18],max:spans.at(-1)}));
  const other=await host.browser.newPage();
  await other.goto(url);
  await check(other,'#386b4b');
  const control=await other.context().newCDPSession(other);
  try{
    await control.send('Page.setWebLifecycleState',{state:'frozen'});
    await delay(21500,null,{signal:host.signal});
    await check(first,'#386b4b');
  }finally{
    await control.send('Page.setWebLifecycleState',{state:'active'});
    await control.detach();
  }
  const start=performance.now();
  await first.locator('[data-codex-theme-studio]').getByRole('button',{name:'纸白',exact:true}).click();
  await check(other,'#2563bb');
  await client.verify('theme',2);
  console.log('冻结 21.5 秒后恢复到跨窗切换验活 ms',Math.round(performance.now()-start));
  await other.close();
  await client.close();
});
