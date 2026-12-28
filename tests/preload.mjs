// 仅在隔离测试页取样。每次重载有独立的绘制标记，丢弃上个文档的尾帧。
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {panelEvaluate} from './panel-context.mjs';

process.env.THEME_TEST_HUB='1';
await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:false});
  const a=await client.stageZero();
  const page=await host.browser.newPage({viewport:{width:800,height:600}});
  const session=await page.context().newCDPSession(page);
  const frames=[];
  session.on('Page.screencastFrame',({sessionId,data})=>{
    if(frames.length<20)frames.push(data);
    void session.send('Page.screencastFrameAck',{sessionId}).catch(()=>{});
  });
  const ready=()=>page.waitForFunction(()=>getComputedStyle(document.documentElement).getPropertyValue('--codex-theme-ready').trim()==='1',null,{timeout:6500});
  const switchTo=async name=>{
    await a.locator('[data-codex-theme-studio]').getByRole('button',{name,exact:true}).click();
    await delay(550);
  };
  async function reload(index,color,active=true){
    const {identifier}=await session.send('Page.addScriptToEvaluateOnNewDocument',{source:`(()=>{
      if(window!==top)return;
      document.addEventListener('DOMContentLoaded',()=>{
        const mark=document.createElement('div');
        mark.style.cssText='position:fixed;top:0;left:0;width:24px;height:16px;z-index:2147483647;background:rgb(${index},9,41);border-right:8px solid var(--studio-chat,#ff00ff)';
        document.body.append(mark);
        requestAnimationFrame(()=>{
          const style=getComputedStyle(document.documentElement);
          window.probe={color:style.getPropertyValue('--studio-chat').trim(),ready:style.getPropertyValue('--codex-theme-ready').trim(),sheets:[...document.adoptedStyleSheets]};
        });
      },{once:true});
    })()`});
    frames.length=0;
    try{
      await page.reload();
      await page.waitForFunction(()=>!!window.probe);
      const early=await page.evaluate(()=>[probe.color,probe.ready,probe.sheets.length]);
      assert.deepEqual(early,[color,'',active?1:0],'首帧属性异常 '+JSON.stringify(early));
      if(active){
        await ready();
        assert.equal(await page.evaluate(()=>document.adoptedStyleSheets.length===1&&document.adoptedStyleSheets[0]===probe.sheets[0]),true);
      }
      const end=performance.now()+2500;
      let found=false;
      while(!found&&performance.now()<end){
        const next=frames.shift();
        if(!next){await delay(25);continue}
        const pixels=await page.evaluate(async data=>{
          const png=await createImageBitmap(await (await fetch('data:image/png;base64,'+data)).blob());
          const ctx=document.createElement('canvas').getContext('2d');
          ctx.drawImage(png,0,0);png.close();
          const at=x=>[...ctx.getImageData(x,6,1,1).data].slice(0,3);
          return [at(5),at(20)];
        },next);
        if(pixels[0].join()!==[index,9,41].join())continue;
        assert.equal('#'+Buffer.from(pixels[1]).toString('hex'),color||'#ff00ff');
        found=true;
      }
      assert.ok(found,'未捕获当前文档的首个有效画面');
    }finally{await session.send('Page.removeScriptToEvaluateOnNewDocument',{identifier})}
  }
  try{
    await session.send('Page.enable');
    await page.goto(previewUrl+'?target=main');
    await ready();
    await session.send('Page.startScreencast',{format:'png',everyNthFrame:1});
    let index=1;
    for(const [name,color] of [['夜航','#1e2431'],['纸白','#fafbfd']]){
      await switchTo(name);
      for(let i=0;i<20;i++)await reload(index++,color);
      console.log(name,'20 次首帧计算样式、画面和同表接管通过');
    }
    await switchTo('切至 ChatGPT 基础主题');
    await reload(index++,'',false);
    await ready();
    await switchTo('启用 Codex Theme');
    await reload(index++,'#fafbfd');
    assert.equal(await panelEvaluate(page,()=>!!window[Symbol.for('local.codex.theme.studio.sheet')]?.panel),true);
    await client.close();
    await reload(index++,'',false);
    assert.equal(await page.evaluate(()=>document.adoptedStyleSheets.length),0);
    console.log('官方模式、重新启用、服务退出后重载通过');
  }finally{await session.send('Page.stopScreencast');await session.detach();await page.close()}
});
