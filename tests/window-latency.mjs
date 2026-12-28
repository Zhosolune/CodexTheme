// 以同一个 Node 单调时钟测量真实点击到保存及另一窗口计算样式生效的延迟。
import {readFile} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import assert from 'node:assert/strict';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';

function stats(samples){
  const times=samples.toSorted((a,b)=>a-b);
  return {n:times.length,median:Math.round((times[49]+times[50])/2),
    p95:Math.round(times[94]),max:Math.round(times.at(-1))};
}

// 持久化和跨窗同步分别采样，后一次操作须等两项都完成。
async function measure(host){
  const client=await openClient(host,{service:false});
  const first=await client.stageZero();
  const second=await host.browser.newPage();
  const path=join(host.folder,'.local','resident','choice');
  const panel=first.locator('[data-codex-theme-studio]');
  const changes=[['纸白','3','#2563bb'],['草墨石砚','4','#386b4b']];
  const remote=[],saved=[];
  const color=async expected=>{
    const handle=await second.waitForFunction(c=>getComputedStyle(document.documentElement)
      .getPropertyValue('--studio-accent').trim()===c,expected,{timeout:10000,polling:10});
    const t=performance.now();
    await handle.dispose();
    return t;
  };
  const disk=async expected=>{
    const deadline=performance.now()+10000;
    do{
      if(JSON.parse(await readFile(path,'utf8')).choice===expected)return performance.now();
      await delay(10,null,{signal:host.signal});
    }while(performance.now()<deadline);
    assert.fail('主题选择落盘超时');
  };
  try{
    await second.goto(previewUrl+'?target=main');
    await color(changes[1][2]);
    await client.verify('theme',2);
    // 独立测试页临时模拟窗口间状态不一致，确认只读诊断不会把单页结果当成全部就绪。
    const mismatch=await second.evaluateHandle(()=>{
      const sheet=new CSSStyleSheet();
      sheet.replaceSync(':root{--codex-theme-mode:native!important}');
      document.adoptedStyleSheets=[...document.adoptedStyleSheets,sheet];
      return sheet;
    });
    try{await client.verify('mixed',2)}
    finally{
      await mismatch.evaluate(sheet=>{document.adoptedStyleSheets=document.adoptedStyleSheets.filter(s=>s!==sheet)});
      await mismatch.dispose();
    }
    await client.verify('theme',2);
    for(let i=0;i<104;i++){
      const [name,id,accent]=changes[i%2];
      const button=panel.getByRole('button',{name,exact:true});
      await button.waitFor({state:'visible'});
      const start=performance.now();
      await button.click({timeout:5000});
      const [a,b]=await Promise.all([color(accent),disk(id)]).catch(async error=>{
        const status=await Promise.all([first,second].map(p=>p.evaluate(()=>{
          const css=getComputedStyle(document.documentElement);
          return ['--codex-theme-ready','--codex-theme-mode','--studio-accent'].map(k=>css.getPropertyValue(k).trim());
        })));
        console.log('双窗采样失败',JSON.stringify({i,id,status,disk:JSON.parse(await readFile(path,'utf8')).choice,
          saveError:await panel.getByText(/保存失败/).count()}));
        throw error;
      });
      if(i>=4){remote.push(a-start);saved.push(b-start)}
    }
    await client.verify('theme',2);
    console.log(JSON.stringify({unit:'ms',crossWindow:stats(remote),disk:stats(saved),failures:0}));
  }finally{await second.close();await client.close()}
}
await withHost({edge:true,service:true},measure);
