// 在第二个受管窗口强制冷加载两种更纱字体。控制操作、样式与注册均走正式路径。
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {preparePanel} from './panel-context.mjs';

await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:false});
  const first=await client.stageZero(),second=await host.browser.newPage();
  const panel=first.locator('[data-codex-theme-studio]');
  const click=name=>panel.getByRole('button',{name,exact:true}).click({timeout:7000});
  const remove=await preparePanel(second,()=>{
    window.FontFace=class extends FontFace{
      constructor(name,src,opts){
        super(name,name==='Studio Probe'?'local("Missing Studio Fixture Font")':src,opts);
        if(name==='Studio Probe'&&src.includes('Sarasa'))document.documentElement.dataset.probed='1';
      }
    };
  });
  const waitFor=color=>second.waitForFunction(c=>getComputedStyle(document.documentElement)
    .getPropertyValue('--studio-accent').trim()===c,color,{polling:10,timeout:6000});
  const loaded=()=>second.evaluate(()=>[...document.fonts].filter(f=>f.status==='loaded'&&
    f.family.startsWith('Studio Sarasa')).length);
  const times=[];
  try{
    await second.goto(previewUrl+'?target=main');
    await waitFor('#386b4b');
    await second.waitForFunction(()=>document.documentElement.dataset.probed==='1',null,{timeout:4000});
    const deadline=performance.now()+45000;
    while(await loaded()<2){
      if(performance.now()>=deadline){
        console.log('切换次数和已注册字体',times.length,await second.evaluate(()=>[...document.fonts].map(f=>[f.family,f.status])));
        assert.fail('两款更纱未完成注册');
      }
      const even=times.length%2===0;
      const begin=performance.now();
      await click(even?'薄荷':'草墨石砚');
      await waitFor(even?'#79e5ba':'#386b4b');
      times.push(Math.round(performance.now()-begin));
    }
    await client.verify('theme',2);
    times.sort((a,b)=>a-b);
    assert.ok(times.length>=5);
    await second.reload();
    await second.waitForFunction(()=>document.documentElement.dataset.probed==='1',null,{timeout:5000});
    await delay(900);
    assert.ok(await loaded()<2);
    const start=performance.now();
    await click('进入安全模式');
    await waitFor('');
    for(const page of [first,second])await page.waitForFunction(()=>{
      const css=getComputedStyle(document.documentElement);
      return css.getPropertyValue('--codex-theme-ready').trim()==='1'&&
        css.getPropertyValue('--codex-theme-mode').trim()==='native';
    },null,{timeout:6000});
    await client.verify('native',2);
    const safeMs=Math.round(performance.now()-start);
    await delay(6800);
    assert.equal(await loaded(),0);
    await client.verify('native',2);
    console.log(JSON.stringify({samples:times.length,p95:times[Math.ceil(.95*times.length)-1],max:times.at(-1),safeMs}));
    await click('退出安全模式');
    await second.waitForFunction(()=>getComputedStyle(document.documentElement)
      .getPropertyValue('--codex-theme-mode').trim()==='theme',null,{timeout:6000});
  }finally{await remove();await second.close();await client.close()}
});
