import assert from 'node:assert/strict';
import {planCards} from './plan-card.mjs';

// 夹具边界和滚动容器由驱动指定。内部复现首阶段记录的属性和位置键，不借用宿主私有状态。
function timeline({thread,turn,history}){
  // 同一文档内换会话时更换列表，保留渲染器所在的外层夹具。
  const scope=document.querySelector('[data-plan-fixture]')??document.createElement('main');
  scope.dataset.planFixture='';
  scope.style.cssText='position:fixed;inset:0 auto auto 0;z-index:99999;width:480px;background:white;color:#222';
  const owner=document.createElement('span');
  owner.dataset.sidebarArchiveThreadId=thread;
  owner.dataset.appActionSidebarThreadHostId='local';
  const list=document.createElement('div');
  list.dataset.planTimeline='';
  list.style.cssText='height:500px;overflow:auto;overflow-anchor:none';
  const composer=document.createElement('button');
  composer.dataset.aboveComposerConversationId=thread;
  composer.textContent='输入区';
  function row(id){
    const e=document.createElement('article');
    e.dataset.virtualizedTurn='';
    e.dataset.turnKey='history-'+id;
    e.innerHTML='<div style="display:contents" data-content-search-turn-key><div style="display:flow-root" data-turn-transcript>'+
      '<div><div data-user-message-bubble>用户消息</div></div><div data-turn-activity-window>活动</div>'+
      '<div data-turn-response>回答正文</div></div></div>';
    e.firstChild.dataset.contentSearchTurnKey=id;
    return e;
  }
  for(let i=0;i<history;i++)list.append(row('old-'+i));
  list.append(row(turn),composer,composer.cloneNode(true));
  scope.replaceChildren(owner,list);
  if(!scope.isConnected)document.body.append(scope);
  list.scrollTop=list.scrollHeight;
  window.planDOM={scope,list,owner,composer,row};
}

/** 只向当前测试页的具名隔离世界传入渲染函数，关闭后由原试验代次负责释放。 */
export async function prepareCards(page,enabled,{thread='t',turn='u',history=0}={}){
  await page.evaluate(timeline,{thread,turn,history});
  if(!enabled)return;
  const session=await page.context().newCDPSession(page);
  try{
    const {frameTree:{frame}}=await session.send('Page.getFrameTree');
    const {executionContextId:contextId}=await session.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'CodexTheme'});
    const {result,exceptionDetails}=await session.send('Runtime.evaluate',{contextId,
      expression:'window.__themePlanTrial.mount('+planCards+')',returnByValue:true});
    assert.equal(result.value,true,exceptionDetails?.exception?.description);
  }finally{await session.detach()}
}
