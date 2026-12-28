// 所有测试进程、调试端口和数据目录都由本次运行持有。
import {execFile,spawn} from 'node:child_process';
import {createRequire} from 'node:module';
import {promisify} from 'node:util';
import {homedir,tmpdir} from 'node:os';
import {join} from 'node:path';
import {existsSync} from 'node:fs';
import {mkdtemp,readFile,rm} from 'node:fs/promises';
import {setTimeout as delay} from 'node:timers/promises';
import assert from 'node:assert/strict';

// 优先使用指定模块或项目依赖，兼容本机 Codex 提供的 Playwright。
function playwright(){
  const require=createRequire(import.meta.url);
  if(process.env.PLAYWRIGHT_PATH)return require(process.env.PLAYWRIGHT_PATH);
  let path;
  try{path=require.resolve('playwright')}catch{
    path=join(homedir(),'.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
    assert.ok(existsSync(path),'未找到 Playwright，请安装模块或设置 PLAYWRIGHT_PATH。');
  }
  return require(path);
}

// 一轮只调用一次 Cargo，纯前端测试不编译任何程序。
async function build(name,signal){
  const args=['test','--workspace','--locked','--offline','--no-run','--message-format=json','--bin',name];
  const {stdout}=await promisify(execFile)('cargo',args,{windowsHide:true,maxBuffer:32*1024*1024,timeout:240000,signal})
    .catch(error=>{
      // Cargo 的 JSON 输出包含编译错误，保留诊断，省略依赖构建流水。
      for(const line of (error.stdout??'').split(/\r?\n/)){
        if(line.includes('"compiler-message"')&&line.includes('"level":"error"'))console.error(JSON.parse(line).message.rendered);
      }
      throw error;
    });
  const bins={};
  for(const line of stdout.trim().split(/\r?\n/)){
    const item=JSON.parse(line);
    if(item.profile?.test&&item.executable)bins[item.target.name]=item.executable;
  }
  assert.ok(bins[name],'未找到测试程序 '+name);
  return bins[name];
}

// 等待被测进程在专属目录发布就绪标志，启动失败时立即报告进程日志。
async function ready(path,child,signal){
  const deadline=performance.now()+20000;
  while(performance.now()<deadline){
    signal.throwIfAborted();
    if(child.exitCode!==null||child.signalCode)throw Error('测试进程提前退出');
    try{
      const text=await readFile(path,'utf8');
      if(text.trim())return text;
    }catch(error){if(error.code!=='ENOENT')throw error}
    await delay(60,undefined,{signal});
  }
  throw Error('等待测试就绪超时 '+path);
}

// 使用进程在隔离数据目录内写出的随机端口，不探测用户端口。
async function endpoint(profile,child,signal,ports){
  const raw=await ready(join(profile,'DevToolsActivePort'),child,signal);
  const [line,path]=raw.trim().split(/\r?\n/);
  const port=Number(line);
  assert.ok(Number.isInteger(port)&&port>0&&port<=65535&&/^\/devtools\/browser\/[\w-]+$/.test(path),'调试端点无效');
  ports.add(port);
  return {port,url:'ws://127.0.0.1:'+port+path};
}

// Windows 上已关闭的连接可处于 TIME_WAIT。只检查监听状态，不重绑端口或连接任何客户端。
async function checkReleased(ports){
  if(!ports.size)return;
  const script=`
    $ErrorActionPreference='Stop'
    $ports=@(${[...ports].join(',')})
    $network=[System.Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties()
    for($i=0; $i -le 20; $i++){
      $busy=$network.GetActiveTcpListeners() | Where-Object { $_.Port -in $ports }
      if(!$busy){exit 0}
      Start-Sleep -Milliseconds 100
    }
    throw "CDP listener still active on $($busy.Port)"
  `;
  await promisify(execFile)('powershell.exe',['-NoProfile','-NonInteractive','-Command',script],
    {windowsHide:true,timeout:8000});
}

// 只结束本轮创建的子进程。正常退出、断言失败和信号处理共用一次清理。
function launch(exe,test,folder,vars,stop,limit){
  const env={...process.env,...vars,STUDIO_TEST_DIR:folder};
  delete env.WEBVIEW2_USER_DATA_FOLDER;
  delete env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS;
  const child=spawn(exe,['--exact','tests::'+test,'--ignored','--nocapture'],{env,windowsHide:true});
  let log='',closing;
  for(const pipe of [child.stdout,child.stderr])pipe.on('data',data=>{log=(log+data).slice(-1800)});
  const exit=new Promise(resolve=>child.once('error',err=>{log+=err.message;resolve(-1)}).once('exit',resolve));
  async function shutdown(){
    try{
      await stop();
      const code=await Promise.race([exit,delay(limit,'timeout',{ref:false})]);
      assert.notEqual(code,'timeout',test+' 退出超时。'+log);
      assert.equal(code,0,test+' 异常退出。'+log);
    }finally{
      if(child.pid&&child.exitCode===null&&!child.signalCode){child.kill();await exit}
    }
  }
  // 只终止启动器持有的测试子进程，保留归属文件和页面以复现异常交接。
  async function crash(){
    assert.ok(child.exitCode===null&&!child.signalCode&&child.kill(),'未能终止本轮测试服务');
    await exit;
  }
  return {child,close:()=>closing??=shutdown(),crash:()=>closing??=crash()};
}

/** 按需启动本项目测试进程。由同一作用域按逆序回收资源。 */
export async function withHost({headed=false,service=false,edge=false,sampling=false},run){
  if(!headed)delete process.env.PWDEBUG;
  const {chromium}=playwright();
  const controller=new AbortController(),{signal}=controller;
  const interrupt=()=>controller.abort(Error('UI 测试已中断'));
  const signals=['SIGINT','SIGTERM','SIGBREAK'];
  const cleanups=[],errors=[],ports=new Set();
  let timer,folder,server,browser,worker,port,starts=0;
  for(const name of signals)process.on(name,interrupt);
  try{
    const exe=service?await build('CodexThemeService',signal):null;
    signal.throwIfAborted();
    folder=await mkdtemp(join(tmpdir(),'studio-test-'));
    console.log('隔离测试目录 '+folder);
    if(edge||service){
      server=await chromium.launchServer({host:'127.0.0.1',channel:'msedge',headless:!headed,
        handleSIGINT:false,handleSIGTERM:false,handleSIGHUP:false,timeout:25000,
        args:service?['--enable-automation','--remote-debugging-address=127.0.0.1','--remote-debugging-port=0']:[]});
      cleanups.push(()=>server.close());
      browser=await chromium.connect(server.wsEndpoint(),{timeout:12000});
      cleanups.push(()=>browser.close());
      if(service){
        const session=await browser.newBrowserCDPSession();
        const {arguments:args}=await session.send('Browser.getBrowserCommandLine');
        await session.detach();
        const profile=args.find(arg=>arg.startsWith('--user-data-dir='))?.slice('--user-data-dir='.length);
        assert.ok(profile,'未找到本轮 Edge 独立配置目录');
        ({port}=await endpoint(profile,server.process(),signal,ports));
      }
    }
    async function startService({fixture=false}={}){
      signal.throwIfAborted();
      assert.ok(service&&!worker,'本轮主题服务只能启动一次');
      const enabled=join(folder,'.local','resident','enabled');
      starts++;
      worker=launch(exe,'service_host',folder,{
        STUDIO_EDGE_PID:String(server.process().pid),STUDIO_EDGE_PORT:String(port),STUDIO_TEST_PACKAGE:fixture?'1':'0',
        CODEX_THEME_HEALTH:'1',...sampling?{THEME_TEST_SAMPLE:'1'}:{}
      },()=>rm(enabled,{force:true}),8000);
      cleanups.push(worker.close);
      await ready(enabled,worker.child,signal);
      // 单独进程读取本轮服务标记，沿用正式版的只读窗口探针。
      async function verify(mode,expectedWindows=1){
        const env={...process.env,STUDIO_TEST_DIR:folder,STUDIO_EDGE_PID:String(server.process().pid),
          STUDIO_EDGE_PORT:String(port),STUDIO_VERIFY_MODE:mode,STUDIO_VERIFY_WINDOWS:String(expectedWindows)};
        await promisify(execFile)(exe,['--exact','tests::verify_host','--ignored','--nocapture'],
          {env,windowsHide:true,timeout:12000,signal});
      }
      const current=worker;
      async function stop(abrupt=false){
        if(abrupt)await current.crash();else await current.close();
        if(worker===current)worker=null;
      }
      return {stop:()=>stop(),crash:()=>stop(true),verify};
    }
    signal.throwIfAborted();
    timer=setTimeout(()=>controller.abort(Error('UI 测试总耗时超限')),sampling?1500000:240000);
    const interrupted=new Promise((_,reject)=>signal.addEventListener('abort',()=>reject(signal.reason),{once:true}));
    await Promise.race([interrupted,run({folder,browser,startService,port,signal,
      get sampleProcess(){return sampling?worker?.child:undefined}})]);
  }catch(error){errors.push(error)}
  finally{
    clearTimeout(timer);
    for(const close of cleanups.reverse()){
      try{await close()}catch(error){if(!errors.includes(error))errors.push(error)}
    }
    try{await checkReleased(ports)}catch(error){errors.push(error)}
    if(folder){
      try{
        await rm(folder,{recursive:true,force:true,maxRetries:12,retryDelay:150});
        assert.ok(!existsSync(folder),'未能清理测试目录 '+folder);
      }catch(error){errors.push(error)}
    }
    for(const name of signals)process.off(name,interrupt);
    console.log('启动次数 · Edge '+Number(!!server)+' · 主题服务 '+starts);
  }
  if(errors.length>1)throw new AggregateError(errors,errors.map(e=>e.message).join('\n'));
  if(errors.length)throw errors[0];
}
