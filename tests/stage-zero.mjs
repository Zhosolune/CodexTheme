// 阶段 0 显式入口。Store 模式仅由独立桌面测试进程通过标准输入传入本轮目标。
import {readFileSync} from 'node:fs';
import {writeFile} from 'node:fs/promises';
import {parseArgs} from 'node:util';
import {execFileSync} from 'node:child_process';
import {release} from 'node:os';
import {probeBrowser} from './browser-probe.mjs';

const {values:{store,timing,fonts}}=parseArgs({options:{
  store:{type:'boolean'},timing:{type:'string'},fonts:{type:'string'}
}});
const run=async opts=>{
  const {report,product,pressure,viewport}=await probeBrowser({...opts,benchmark:!!timing,fonts:!!fonts,navigation:true});
  console.log(product+' · 扁平会话、具名隔离、Binding、样式、字体、重连及计划回放通过');
  if(!report&&!pressure)return;
  const meta={revision:execFileSync('git',['rev-parse','HEAD'],{encoding:'utf8'}).trim(),
    dirty:!!execFileSync('git',['status','--porcelain'],{encoding:'utf8'}).trim(),
    entry:store?'isolated_store_stage_zero':'node tests/stage-zero.mjs',viewport,
    host:opts.hostVersion??'Edge',product,os:release(),node:process.version,theme:'4'};
  if(pressure)await writeFile(fonts,JSON.stringify({...meta,pressure})+'\n',{flag:'wx'});
  if(report){
    await writeFile(timing,JSON.stringify({...meta,...report})+'\n',{flag:'wx'});
    console.log('计时批次 '+report.rows.length+' · 混合突发 '+JSON.stringify(report.summary.burst));
    if(report.rows.some(x=>x.error))throw Error('计时有失败批次，请核对报告');
  }
};
if(store){
  const {port,id,storeOwner,hostVersion}=JSON.parse(readFileSync(0,'utf8'));
  await run({port,id,storeOwner,hostVersion});
}else{
  const {withHost}=await import('./host.mjs');
  const {openClient}=await import('./service-ui.mjs');
  await withHost({service:true,edge:true},async host=>{
    const instance=await openClient(host,{service:false});
    const page=await instance.stageZero();
    const session=await page.context().newCDPSession(page);
    try{
      const {targetInfo}=await session.send('Target.getTargetInfo');
      await run({port:host.port,id:targetInfo.targetId,fixture:page.url()});
    }finally{await session.detach();await instance.close()}
  });
}
