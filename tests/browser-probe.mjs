// 仅供阶段 0 使用。连接由本轮测试驱动创建的浏览器，禁止枚举其他实例。
import assert from 'node:assert/strict';
import {once} from 'node:events';
import {readFile} from 'node:fs/promises';
import {randomUUID} from 'node:crypto';
import {replayPlans} from './plan-replay.mjs';
import {checkFontPressure} from './font-pressure.mjs';

// 校验测试进程给出的端口及目标，拒绝重定向和非本机调试地址。
async function connect(port,expected,fixture){
  assert.ok(Number.isSafeInteger(port)&&port>0&&port<=65535);
  const address='127.0.0.1:'+port;
  const reply=await fetch('http://'+address+'/json/version',{redirect:'error',signal:AbortSignal.timeout(3500)});
  assert.ok(reply.ok);
  const {webSocketDebuggerUrl:url}=await reply.json();
  const prefix='ws://'+address+'/devtools/browser/';
  assert.ok(url.startsWith(prefix)&&/^[a-zA-Z0-9_-]+$/.test(url.slice(prefix.length)),'非预期的测试地址');
  const ws=new WebSocket(url),pending=new Map(),events=[];
  let seq=0,sessionId;
  function fail(){
    for(const {reject} of pending.values())reject(Error('测试连接关闭'));
    pending.clear();
  }
  ws.addEventListener('close',fail);
  ws.addEventListener('error',fail);
  ws.addEventListener('message',({data})=>{
    const {id,result,error,params,method,sessionId:scope}=JSON.parse(data);
    if(!id){
      if(scope===sessionId&&(method==='Runtime.bindingCalled'||method==='Runtime.executionContextCreated'
        ||method==='Page.frameNavigated'))events.push({method,params});
      return;
    }
    const p=pending.get(id);
    if(!p)return;
    pending.delete(id);
    if(error||scope!==p.scope)p.reject(Error(p.method+' 调用失败 '+(error?.code??'会话不符')));
    else p.resolve(result);
  });
  function request(method,params,scope){
    if(ws.readyState!==WebSocket.OPEN)return Promise.reject(Error('测试连接不可用'));
    const id=++seq;
    const {promise,resolve,reject}=Promise.withResolvers();
    const timeout=setTimeout(()=>{pending.delete(id);reject(Error(method+' 超时'))},10000);
    pending.set(id,{resolve,reject,method,scope});
    ws.send(JSON.stringify({id,method,params,sessionId:scope}));
    return promise.finally(()=>clearTimeout(timeout));
  }
  const send=(method,params)=>request(method,params,sessionId);
  async function close(){
    try{
      if(ws.readyState===1&&sessionId)await request('Target.detachFromTarget',{sessionId});
    }finally{ws.close()}
  }
  try{
    await once(ws,'open',{signal:AbortSignal.timeout(4000)});
    const {product}=await request('Browser.getVersion');
    await request('Target.setDiscoverTargets',{discover:true});
    const {targetInfos}=await request('Target.getTargets');
    const target=targetInfos.find(t=>t.targetId===expected);
    assert.ok(target?.type==='page'&&(fixture?target.url===fixture:target.url.split(/[?#]/)[0]==='app://-/index.html'),
      '测试页面不匹配');
    ({sessionId}=await request('Target.attachToTarget',{targetId:expected,flatten:true}));
    await send('Page.enable');await send('Runtime.enable');
    const {frameTree:{frame}}=await send('Page.getFrameTree');
    assert.ok(!frame.parentId&&frame.url===target.url.split('#')[0]);
    const name='CodexThemeProbe';
    const {executionContextId}=await send('Page.createIsolatedWorld',{frameId:frame.id,worldName:name});
    const context=events.find(e=>e.params.context?.id===executionContextId)?.params.context;
    assert.ok(context?.name===name&&context.auxData?.frameId===frame.id&&!context.auxData.isDefault);
    const evaluate=async(expression,isolated=true)=>{
      const {result,exceptionDetails}=await send('Runtime.evaluate',{expression,awaitPromise:true,
        returnByValue:true,contextId:isolated?executionContextId:undefined});
      assert.ok(!exceptionDetails,'阶段 0 脚本异常 '+(exceptionDetails?.exception?.className??''));
      return result.value;
    };
    return {evaluate,send,events,close,name,executionContextId,product,connected:()=>ws.readyState===WebSocket.OPEN};
  }catch(error){await close();throw error}
}

// 同一文档绑定两次，核验跨世界样式、默认世界只读标记、归属和具名 Binding。
async function verifyWorld(session,key,owner,install){
  const {evaluate,send,name,events,executionContextId}=session;
  const binding='__themeStageZero';
  await send('Runtime.addBinding',{name:binding,executionContextName:name});
  assert.equal(await evaluate('typeof window.'+binding,false),'undefined');
  await evaluate('window.'+binding+'("probe")');
  assert.ok(events.some(x=>x.method==='Runtime.bindingCalled'&&x.params.name===binding&&
    x.params.executionContextId===executionContextId&&x.params.payload==='probe'));
  await send('Runtime.removeBinding',{name:binding});
  await evaluate('delete window.'+binding);
  if(install){
    await evaluate(`(()=>{
      const sheet=new CSSStyleSheet();
      window[${key}]={sheet,owner:${owner}};
      sheet.replaceSync(':root{--theme-stage-zero:preview}');
      document.adoptedStyleSheets=[...document.adoptedStyleSheets,sheet];
    })()`);
  }
  assert.equal(await evaluate(`window[${key}]?.owner===${owner}&&document.adoptedStyleSheets.includes(window[${key}].sheet)`),true,'同名世界未保留原对象');
  const check=()=>evaluate("getComputedStyle(document.documentElement).getPropertyValue('--theme-stage-zero').trim()",false);
  assert.equal(await check(),install?'preview':'ready');
  await evaluate(`window[${key}].sheet.replaceSync(':root{--theme-stage-zero:ready}')`);
  assert.equal(await check(),'ready');
  await evaluate(`void (window[${key}].sheet.disabled=true)`);
  assert.equal(await check(),'');
  await evaluate(`void (window[${key}].sheet.disabled=false)`);
  assert.equal(await check(),'ready');
}

// 同一份测试规则分两次写入。只在创建表的世界比较引用，不依赖跨世界包装对象相等。
async function verifyStyles({evaluate},key){
  const read=()=>evaluate(`(()=>{
    const root=getComputedStyle(document.documentElement);
    return [root.getPropertyValue('--probe-comparison').trim(),
      document.adoptedStyleSheets.filter(s=>s.cssRules[0]?.cssText.includes('--probe-comparison')).length];
  })()`,false);
  for(const isolated of [false,true]){
    const state='window['+key+']';
    await evaluate(`(()=>{
      const original=[...document.adoptedStyleSheets];
      const sheet=new CSSStyleSheet();
      sheet.replaceSync(':root{--probe-comparison:initial-color}');
      window[${key}]={original,sheet};
      document.adoptedStyleSheets=[...original,sheet];
    })()`,isolated);
    try{
      assert.deepEqual(await read(),['initial-color',1]);
      await evaluate(`${state}.sheet.replaceSync(':root{--probe-comparison:updated}')`,isolated);
      assert.deepEqual(await read(),['updated',1]);
      await evaluate(`void (${state}.sheet.disabled=true)`,isolated);
      assert.deepEqual(await read(),['',1]);
    }finally{
      assert.equal(await evaluate(`(()=>{
        const {original,sheet}=${state};
        document.adoptedStyleSheets=document.adoptedStyleSheets.filter(s=>s!==sheet);
        delete ${state};
        return original.every(s=>document.adoptedStyleSheets.includes(s));
      })()`,isolated),true,'原样式表丢失');
    }
    assert.deepEqual(await read(),['',0]);
  }
}

// 先传输较小的随包代码字体，检查默认世界中文混排尺寸及移除后的回退。
async function verifyFont({evaluate},key){
  const bytes=await readFile(new URL('../assets/fonts/GoogleSansCode.ttf',import.meta.url));
  const measure=()=>evaluate(`(()=>{
    const c=document.createElement('canvas').getContext('2d');
    c.font='24px ThemeProbeCode, serif';
    return ['iiiWWW0123456789','项目 Codex 012'].map(t=>c.measureText(t).width);
  })()`,false);
  const before=await measure();
  await evaluate(`(async()=>{
    const b=Uint8Array.from(atob("${bytes.toString('base64')}"),c=>c.charCodeAt(0));
    const face=window[${key}].font=new FontFace("ThemeProbeCode",b);
    await face.load();document.fonts.add(face);
  })()`);
  const after=await measure();
  assert.ok(after.every((v,i)=>v!==before[i]),'默认世界未应用测试字体');
  assert.equal(await evaluate(`document.fonts.delete(window[${key}].font)`),true);
  assert.deepEqual(await measure(),before);
}

// 使用试验专有变量，绝不伪造正式就绪标记。默认世界只读计算值，挂起的控制器另行判定。
async function verifyMarkers({evaluate},key){
  const marker='--theme-stage-zero-';
  const read=()=>evaluate(`(()=>{
    const s=getComputedStyle(document.documentElement);
    const get=k=>s.getPropertyValue('${marker}'+k).trim();
    if(get('ready')!=='1'||get('owner')!=='current')return null;
    if(get('mode')==='theme'&&get('accent'))return 'theme';
    return get('mode')==='native'?'native':null;
  })()`,false);
  const root='window['+key+']';
  assert.equal(await read(),null);
  for(const [owner,mode,accent,expected] of [
    ['old','theme','green',null],['current','theme','',null],['current','theme','green','theme'],
    ['current','native','','native'],['current','unknown','',null]
  ]){
    const css=`:root{${marker}owner:${owner};${marker}mode:${mode};${marker}ready:1;${marker}accent:${accent}}`;
    await evaluate(`${root}.sheet.replaceSync(${JSON.stringify(css)})`);
    assert.equal(await read(),expected);
    await evaluate(`void (${root}.sheet.disabled=true)`);
    assert.equal(await read(),null);
    await evaluate(`void (${root}.sheet.disabled=false)`);
  }
  await evaluate(`${root}.sheet.replaceSync(':root{--theme-stage-zero:ready}')`);
}

// 验证已注册的新文档预注、同名世界复用和注册撤销，仅在独立测试目标上重载。
async function verifyNavigation(session,key){
  const {send,name}=session;
  const {identifier}=await send('Page.addScriptToEvaluateOnNewDocument',{
    worldName:name,source:`if(window===top)window[${key}]={preload:true}`
  });
  async function reload(expected){
    const {frameTree:{frame:old}}=await send('Page.getFrameTree');
    await send('Page.reload');
    const deadline=performance.now()+12000;
    while(performance.now()<deadline){
      const {frameTree:{frame}}=await send('Page.getFrameTree');
      if(frame.loaderId!==old.loaderId&&frame.url===old.url){
        const {executionContextId:contextId}=await send('Page.createIsolatedWorld',{frameId:frame.id,worldName:name});
        const {result}=await send('Runtime.evaluate',{contextId,returnByValue:true,
          expression:`document.readyState==='complete'?[window[${key}]?.preload===true,!!window[${key}]?.owner]:null`});
        if(result.value){assert.deepEqual(result.value,[expected,false]);return}
      }
      await new Promise(resolve=>setTimeout(resolve,50));
    }
    assert.fail('新文档未就绪');
  }
  try{await reload(true)}
  finally{await send('Page.removeScriptToEvaluateOnNewDocument',{identifier})}
  await reload(false);
}

/** 在经过隔离测试驱动确认的单一页面验证阶段 0 能力。 */
export async function probeBrowser({port,id,fixture,benchmark=false,storeOwner,fonts=false,navigation=false}){
  const key=JSON.stringify('stage0-'+randomUUID()),owner=JSON.stringify(randomUUID());
  const open=()=>connect(port,id,fixture);
  let session=await open(),success=false;
  try{
    if(!fixture){
      assert.match(storeOwner,/^[0-9a-f-]{36}$/);
      assert.equal(await session.evaluate(`getComputedStyle(document.documentElement).getPropertyValue('--codex-theme-owner').trim()===${JSON.stringify('ct-'+storeOwner)}`,false),true,
        '未核实本轮独立 Store 实例的主题归属');
    }
    await verifyStyles(session,key);
    await verifyWorld(session,key,owner,true);
    await verifyMarkers(session,key);
    await verifyFont(session,key);
    await session.close();
    session=await open();
    await verifyWorld(session,key,owner,false);
    await verifyFont(session,key);
    const report=await replayPlans(session.send,benchmark);
    const pressure=fonts?await checkFontPressure(session,key):undefined;
    const viewport=await session.evaluate('({width:innerWidth,height:innerHeight,dpr:devicePixelRatio,scale:visualViewport.scale})');
    success=true;
    return {product:session.product,report,pressure,viewport};
  }finally{
    if(session.connected())try{
      await session.evaluate(`(()=>{
        const state=window[${key}];
        if(state?.owner!==${owner})return;
        if(state.font)document.fonts.delete(state.font);
        document.adoptedStyleSheets=document.adoptedStyleSheets.filter(s=>s!==state.sheet);
        delete window[${key}];
      })()`);
      assert.equal(await session.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--theme-stage-zero')",false),'');
      if(success&&navigation)await verifyNavigation(session,key);
    }finally{await session.close()}
  }
}
