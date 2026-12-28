// 仅用于本轮独立 Edge 测试，以与所选服务相同的世界运行原有夹具与断言。
const isolated=process.env.THEME_TEST_HUB==='1';

/** 定向检查面板对象，禁止将对象暴露给默认世界。 */
export async function panelEvaluate(page,fn,arg){
  if(!isolated)return page.evaluate(fn,arg);
  const session=await page.context().newCDPSession(page);
  try{
    const {frameTree:{frame}}=await session.send('Page.getFrameTree');
    const {executionContextId}=await session.send('Page.createIsolatedWorld',{worldName:'CodexTheme',frameId:frame.id});
    const {result,exceptionDetails}=await session.send('Runtime.evaluate',{contextId:executionContextId,
      expression:`(${fn})(${JSON.stringify(arg)})`,returnByValue:true,awaitPromise:true});
    if(exceptionDetails)throw Error('隔离面板测试表达式执行失败');
    return result.value;
  }finally{await session.detach()}
}

/** 在下一个测试文档初始化指定夹具。返回值负责撤销注册。 */
export async function preparePanel(page,fn){
  if(!isolated){await page.addInitScript(fn);return async()=>{}}
  const session=await page.context().newCDPSession(page);
  try{
    await session.send('Page.enable');
    const {identifier}=await session.send('Page.addScriptToEvaluateOnNewDocument',
      {worldName:'CodexTheme',source:`if(window===top)(${fn})()`});
    return async()=>{
      try{await session.send('Page.removeScriptToEvaluateOnNewDocument',{identifier})}
      finally{await session.detach()}
    };
  }catch(error){await session.detach();throw error}
}
