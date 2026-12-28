// 仅在隔离测试服务内采样，不附加日常进程。默认各采样十分钟，--quick 用于验证入口。
import {execFile} from 'node:child_process';
import assert from 'node:assert/strict';
import {promisify} from 'node:util';
import {setTimeout as delay} from 'node:timers/promises';
import {parseArgs} from 'node:util';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';

const {values:{quick}}=parseArgs({options:{quick:{type:'boolean'}}});
const seconds=quick?12:600;

// 用测试子进程的匿名管道读取累计值，CPU 和内存由系统进程计数器提供。
async function sample(child){
  const wire=await new Promise((resolve,reject)=>{
    let input='';
    function finish(error,data){
      clearTimeout(timer);
      child.stderr.off('data',receive);
      if(error)reject(error);else resolve(data);
    }
    function receive(chunk){
      input+=chunk;
      const found=input.match(/THEME_SAMPLE (\{[^\r\n]*\})\r?\n/);
      if(found)finish(null,found[1]);
    }
    const timer=setTimeout(()=>finish(Error('测试服务计数超时')),4000);
    child.stderr.on('data',receive);
    child.stdin.write('sample\n');
  });
  const time=performance.now();
  const {stdout}=await promisify(execFile)('pwsh',['-NoProfile','-Command',
    '$p=Get-Process -Id '+child.pid+';[pscustomobject]@{cpuMs=$p.TotalProcessorTime.TotalMilliseconds;workingSet=$p.WorkingSet64;privateBytes=$p.PrivateMemorySize64}|ConvertTo-Json -Compress'
  ],{windowsHide:true,timeout:5000});
  return {...JSON.parse(wire),time,...JSON.parse(stdout)};
}

await withHost({edge:true,service:true,sampling:true},async host=>{
  const client=await openClient(host,{service:false});
  const page=await client.stageZero();
  for(const mode of ['appearance','idle']){
    if(mode==='idle')await page.locator('[data-settings-panel]').evaluate(el=>el.remove());
    await delay(4000,null,{signal:host.signal});
    const first=await sample(host.sampleProcess);
    const memory=[];
    // 按同一时钟确定采样终点，中间样本不累计 PowerShell 启动耗时。
    const begin=performance.now();
    if(!quick)for(let minute=1;minute<10;minute++){
      await delay(begin+minute*60000-performance.now(),null,{signal:host.signal});
      const {workingSet,privateBytes}=await sample(host.sampleProcess);
      memory.push([workingSet,privateBytes]);
    }
    await delay(begin+seconds*1000-performance.now(),null,{signal:host.signal});
    const last=await sample(host.sampleProcess);
    const delta=Object.fromEntries(Object.keys(first).map(k=>[k,Math.round((last[k]-first[k])*100)/100]));
    assert.equal(first.hub,1,'未使用唯一持久连接');
    assert.deepEqual([delta.hub,delta.handshakes,delta.lists],[0,0,0]);
    // 稳定单窗只有续期需要定时唤醒，留一次采样边界余量。信号返回单独记录。
    assert.ok(delta.localTimeouts<=Math.ceil(delta.time/6000)+1,
      mode+' 主循环出现额外定时等待 '+JSON.stringify(delta));
    assert.equal(await page.evaluate(()=>typeof window[Symbol.for('local.codex.theme.studio.sheet')]),'undefined');
    await client.verify('theme');
    console.log(JSON.stringify({mode,seconds,delta,workingSet:last.workingSet,privateBytes:last.privateBytes,memory}));
  }
  await client.close();
});
