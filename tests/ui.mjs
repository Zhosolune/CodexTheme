// 默认运行全部回归。只指定一个组时，只初始化该组真正需要的进程。
import {copyFile,constants} from 'node:fs/promises';
import {join} from 'node:path';
import {parseArgs} from 'node:util';
import {testCorner} from './corner.mjs';
import {testLayout,testPreview} from './frontend-ui.mjs';
import {openClient} from './service-ui.mjs';

const front=['corner','layout','preview'];
const client=['width','appearance','fonts','service','performance'];
const all=[...front,...client];

// 参数错误时不创建进程，也不猜测用户是否希望显示窗口。
function options(){
  const {values:{suite,headed,help,'import-fixture':fixture}}=parseArgs({options:{
    'import-fixture':{type:'string'},suite:{type:'string',default:'all'},headed:{type:'boolean',default:false},help:{type:'boolean',short:'h'}
  }});
  if(!['all',...all].includes(suite))throw Error('未知测试组。运行 node tests/ui.mjs --help 查看可用组。');
  const groups=suite==='all'?all:[suite];
  if(fixture!==undefined&&(!groups.includes('service')||!fixture.endsWith('.cdtheme')))
    throw Error('--import-fixture 仅用于 service 或 all，请指定 .cdtheme 路径。');
  return {groups,headed,help,fixture};
}

// 纯前端测试之间隔离上下文，复用一个浏览器进程。
async function frontend(browser,name){
  if(name==='corner')return testCorner(browser);
  const page=await browser.newPage();
  try{
    if(name==='layout')await testLayout(page);
    else await testPreview(page);
  }finally{
    await page.close();
  }
}

// 可选择在隔离目录导入另一版本工作室生成的测试样本。
async function main({groups,headed,fixture}){
  const begin=performance.now();
  const elapsed=start=>((performance.now()-start)/1000).toFixed(2)+' s';
  const parts=groups.filter(name=>front.includes(name));
  const service=groups.filter(name=>client.includes(name));
  console.log('UI '+(headed?'可见调试':'静默')+' · '+groups.join(' / '));
  let current=groups[0];
  const step=async(name,run)=>{
    current=name;
    const start=performance.now();
    try{await run()}
    catch(error){console.error('失败 · '+name+' · '+elapsed(start));throw error}
    console.log('通过 · '+name+' · '+elapsed(start));
  };
  try{
    const {withHost}=await import('./host.mjs');
    await withHost({headed,service:!!service.length,edge:true},async host=>{
      for(const name of parts)await step(name,()=>frontend(host.browser,name));
      if(fixture)await copyFile(fixture,join(host.folder,'Codex - 星夜.cdtheme'),constants.COPYFILE_EXCL);
      let instance;
      for(const name of service)await step(name,async()=>{
        instance??=await openClient(host,{service:service.includes('service'),hasPackage:!!fixture});
        await instance[name]({afterWidth:service.includes('width')});
        if(name===service.at(-1))await instance.close();
      });
    });
  }catch(error){
    console.error('重试命令  node tests/ui.mjs --suite '+current+(headed?' --headed':'')+(fixture&&current==='service'?' --import-fixture "'+fixture+'"':''));
    throw error;
  }finally{
    console.log('UI 总耗时 '+elapsed(begin));
  }
}

try{
  const request=options();
  if(request.help){
    console.log([
      'node tests/ui.mjs [--suite <组名>] [--headed] [--import-fixture <路径.cdtheme>]',
      '默认静默运行 all。仅 --headed 显示调试窗口。',
      '独立浏览器  '+front.join(' / '),
      '隔离服务    '+client.join(' / ')
    ].join('\n'));
  }else await main(request);
}catch(error){
  console.error(error.stack??String(error));
  process.exitCode=1;
}
