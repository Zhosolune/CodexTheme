// 使用本轮测试服务生成的两个有效主题包，不读取用户库。
import assert from 'node:assert/strict';
import {readFile,readdir} from 'node:fs/promises';
import {join} from 'node:path';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';

await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:true});
  const a=await client.stageZero();
  let b=await host.browser.newPage();
  const dir=join(host.folder,'.local','resident');
  const panel=p=>p.locator('[data-codex-theme-studio]');
  const button=(p,name)=>panel(p).getByRole('button',{name,exact:true});
  const files=async()=> (await readdir(join(dir,'themes'))).filter(f=>f.endsWith('.cdtheme')).sort();
  const inspect=async(p,name,action='确认导入')=>{
    await panel(p).locator('input[type=file]').setInputFiles(join(host.folder,'Codex - '+name+'.cdtheme'));
    await button(p,action).waitFor({timeout:7000});
    assert.ok((await panel(p).locator('.feedback').textContent()).includes(name));
  };
  const pair=async n=>{
    for(const p of [a,b])await panel(p).getByText('我的主题 · '+n,{exact:true}).waitFor({timeout:8000});
  };
  const show=async p=>{
    await p.goto(previewUrl+'?target=main');
    await p.evaluate(()=>{
      const settings=document.createElement('div');
      settings.dataset.settingsPage='appearance';
      document.body.append(settings);
    });
    await button(p,'导入主题').waitFor({timeout:9000});
  };
  const blocked=async(p,expected)=>{
    await panel(p).getByText('其他窗口正在导入主题',{exact:true}).waitFor({state:expected?'visible':'hidden',timeout:6000});
    assert.equal(await button(p,'导入主题').isDisabled(),expected);
  };
  await show(b);
  await inspect(a,'星夜');
  await blocked(b,true);
  const third=await host.browser.newPage();
  await show(third);
  await blocked(third,true);
  await third.close();
  // 占用只影响主题库写入，其他窗口仍能切换现有主题。
  await button(b,'纸白').click();
  await button(a,'纸白').and(panel(a).locator('[aria-pressed=true]')).waitFor({timeout:6000});
  await button(a,'取消').click();
  await blocked(b,false);
  if(process.argv.includes('--expiry')){
    await inspect(a,'星夜');
    await blocked(b,true);
    const begin=performance.now();
    await panel(a).getByText(/导入确认已过期/).waitFor({timeout:130000});
    await blocked(b,false);
    assert.equal(await button(a,'确认导入').count(),0);
    console.log('等待确认自然过期 ms',Math.round(performance.now()-begin));
  }
  await inspect(b,'晨雾');
  await blocked(a,true);
  await b.evaluate(()=>document.querySelector('[data-settings-page="appearance"]').remove());
  await blocked(a,false);
  await show(b);
  await inspect(b,'晨雾');
  await blocked(a,true);
  await b.close();
  await blocked(a,false);
  b=await host.browser.newPage();
  await show(b);
  // 两窗同时选包，赢家由服务接收顺序决定，另一窗必须明确显示占用。
  const pages=[a,b],names=['星夜','晨雾'];
  await Promise.all(pages.map((p,i)=>panel(p).locator('input[type=file]').setInputFiles(join(host.folder,'Codex - '+names[i]+'.cdtheme'))));
  const winner=await Promise.any(pages.map(async(p,i)=>{
    await button(p,'确认导入').waitFor({timeout:6000});
    return i;
  }));
  const loser=1-winner;
  await blocked(pages[loser],true);
  assert.equal(await button(pages[loser],'确认导入').count(),0);
  await button(pages[winner],'确认导入').click();
  await pair(1);
  await blocked(pages[loser],false);
  const ids=['user-starry-night.cdtheme','user-morning-mist.cdtheme'];
  assert.deepEqual(await files(),[ids[winner]]);
  await inspect(pages[loser],names[loser]);
  await blocked(pages[winner],true);
  await button(pages[loser],'确认导入').click();
  await pair(2);
  assert.deepEqual(await files(),ids.toSorted());
  await client.verify('theme',2);
  const choice=JSON.parse(await readFile(join(dir,'choice'),'utf8')).choice;
  assert.equal(choice+'.cdtheme',ids[loser]);
  for(const p of pages){
    assert.equal(await p.evaluate(()=>getComputedStyle(document.documentElement).getPropertyValue('--studio-accent').trim()),
      choice==='user-starry-night'?'#ab3366':'#398899');
  }
  await inspect(a,'星夜','确认更新');
  await blocked(b,true);
  const previous=await panel(a).elementHandle();
  await button(a,'确认更新').click();
  // 更新前后条目均为两项，等旧面板离开，避开仍在重挂中的旧按钮。
  await a.waitForFunction(node=>!node.isConnected,previous,{timeout:8000});
  await previous.dispose();
  await pair(2);
  await blocked(b,false);
  await panel(a).getByText('我的主题 · 2',{exact:true}).click();
  await button(a,'移除 星夜').click();
  await button(a,'确认移除').click();
  await pair(1);
  assert.deepEqual(await files(),['user-morning-mist.cdtheme']);
  await client.verify('native',2);
  await client.close();
  const next=await host.startService();
  await panel(b).getByText('我的主题 · 1',{exact:true}).waitFor({timeout:9000});
  await next.verify('native');
  await next.stop();await b.close();
  console.log('双窗互斥、取消、关闭、依次导入、更新、移除和重启通过');
});
