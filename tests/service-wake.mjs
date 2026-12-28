// 在与常驻采样相同的单窗夹具中，从服务外改变标记，检查静默期间的控制响应。
import assert from 'node:assert/strict';
import {rename,rm,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';

const stats=values=>{
  const a=values.slice().sort((a,b)=>a-b);
  return {n:a.length,median:a[Math.floor((a.length-1)/2)],p95:a[Math.ceil(a.length*.95)-1],max:a.at(-1)};
};

await withHost({edge:true,service:true,sampling:true},async host=>{
  const dir=join(host.folder,'.local','resident');
  const samples={'auto-check':[],'safe-mode':[],stop:[]};
  for(let round=0;round<5;round++){
    const client=await openClient(host,{service:false});
    const page=await client.stageZero();
    const child=host.sampleProcess;
    for(const key of ['auto-check','safe-mode']){
      for(const on of [true,false,true,false]){
        // 每次都在新一轮等待期间触发。启用使用同目录原子替换，关闭直接删除。
        await delay(75+round*19,null,{signal:host.signal});
        const path=join(dir,key);
        const start=performance.now();
        if(on){
          await writeFile(path+'.tmp','1');
          await rename(path+'.tmp',path);
        }else await rm(path);
        const match=await page.waitForFunction(({key,on})=>{
          const root=document.querySelector('[data-codex-theme-studio]')?.shadowRoot;
          const box=root?.querySelector('[aria-label="版本与更新"] input[type="checkbox"]');
          if(key==='auto-check')return box?.checked===on;
          const css=getComputedStyle(document.documentElement);
          return !!box&&css.getPropertyValue('--codex-theme-ready').trim()==='1'&&
            css.getPropertyValue('--codex-theme-mode').trim()===(on?'native':'theme');
        },{key,on},{polling:5,timeout:4000}).catch(error=>{
          console.error('外部控制未生效',{round,key,on});
          throw error;
        });
        samples[key].push(Math.round(performance.now()-start));
        await match.dispose();
      }
    }
    await client.verify('theme');
    await delay(100+round*31,null,{signal:host.signal});
    const exited=new Promise(resolve=>child.once('exit',()=>resolve(performance.now())));
    const start=performance.now();
    await client.close();
    samples.stop.push(Math.round(await exited-start));
    assert.equal(child.exitCode,0);
  }
  console.log(JSON.stringify(Object.fromEntries(Object.entries(samples).map(([k,v])=>[k,stats(v)]))));
});
