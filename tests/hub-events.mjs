// 两个受管窗口交替与并发操作，强制制造测试目录写入失败，并验证服务重启。
import assert from 'node:assert/strict';
import {mkdir,readFile,rename,rmdir} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {panelEvaluate} from './panel-context.mjs';

process.env.THEME_TEST_HUB='1';
await withHost({edge:true,service:true},async host=>{
  const client=await openClient(host,{service:false});
  const a=await client.stageZero(),b=await host.browser.newPage();
  const file=join(host.folder,'.local','resident','choice');
  const read=async()=>JSON.parse(await readFile(file,'utf8'));
  const panel=p=>p.locator('[data-codex-theme-studio]');
  const button=(p,name)=>panel(p).getByRole('button',{name,exact:true});
  const selected=async(p,name)=>{
    await panel(p).getByRole('button',{name,exact:true,pressed:true}).waitFor({timeout:6500});
  };
  await b.goto(previewUrl+'?target=main');
  await b.evaluate(()=>{
    const settings=document.createElement('div');
    settings.dataset.settingsPage='appearance';
    document.body.append(settings);
  });
  await selected(b,'草墨石砚');
  await Promise.all([button(a,'纸白').click(),button(b,'窄').click()]);
  for(const p of [a,b]){await selected(p,'窄');await selected(p,'纸白')}
  const saved=await read();
  assert.equal(saved.choice,'3');
  assert.equal(saved.conversationWidth.mode,'narrow');
  await client.verify('theme',2);
  // 独立测试目录内以非文件目标触发原子替换失败，结束后恢复上次成功快照。
  await rename(file,file+'.saved');
  try{
    await mkdir(file);
    try{
      await button(a,'草墨石砚').click();
      await panel(a).getByText(/保存失败/).waitFor({timeout:4000});
      await selected(a,'纸白');
      await selected(b,'纸白');
    }finally{await rmdir(file)}
  }finally{await rename(file+'.saved',file)}
  await panelEvaluate(a,()=>{
    const s=window[Symbol.for('local.codex.theme.studio.sheet')];
    const packet={owner:s.owner,scope:s.channel,id:1,op:{type:'SetTheme',id:'4'}};
    for(const variant of [packet,{...packet,id:100,scope:'stale'},{...packet,id:101,owner:'stale'},
      {...packet,id:102,op:{...packet.op,path:'bad'}}])window.__codexThemeBridge(JSON.stringify(variant));
  });
  await delay(350);
  assert.deepEqual(await read(),saved);
  await button(b,'宽').click();
  await selected(a,'宽');
  await client.close();
  const next=await host.startService();
  await selected(b,'宽');await selected(b,'纸白');
  await next.verify('theme');
  await next.stop();await b.close();
  console.log('双窗并发合并、写盘失败回滚、过期与重复请求拒绝、重启恢复通过');
});
