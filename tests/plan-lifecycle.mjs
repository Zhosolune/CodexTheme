import assert from 'node:assert/strict';
import {planCards} from './plan-card.mjs';

// 复现原生列表已自行补偿的测高行为。用测试节点模拟滚动增量，不改宿主滚动 API。
async function measureHost(create){
  const owner=document.createElement('span'),list=document.createElement('section');
  owner.dataset.sidebarArchiveThreadId='host-fixture';
  owner.dataset.appActionSidebarThreadHostId='local';
  list.dataset.appActionTimelineScroll='';
  list.style.cssText='position:fixed;top:0;left:0;width:440px;height:280px;overflow:auto;overflow-anchor:none';
  list.innerHTML='<div data-virtualized-turn><div data-turn-key="history"><div style="display:contents" data-content-search-turn-key="test">'+
    '<div data-turn-transcript><div data-user-message-bubble>测试指令</div><div data-turn-response>正文</div></div></div></div></div>'+
    '<div style="height:2000px"></div><div hidden data-above-composer-conversation-id="host-fixture"></div>';
  document.body.append(owner,list);
  const key=JSON.stringify(['local','host-fixture','test']);
  const states=new Map([[key,{plan:[{step:'检查',status:'inProgress'}]}]]);
  const settle=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>requestAnimationFrame(r))));
  const results=[];
  try{
    for(const mode of ['cold','input','reading','partial','measured']){
      list.scrollTop=mode==='reading'?500:0;
      const renderer=create(states,()=>true,list);
      let expected,atNextFrame;
      const observer=new MutationObserver(()=>{
        const card=list.querySelector('[data-plan-card]');
        if(!card)return;
        observer.disconnect();
        const height=card.getBoundingClientRect().height;
        list.scrollTop+=mode==='partial'?height/2:height;
        if(mode==='input')list.dispatchEvent(new WheelEvent('wheel',{deltaY:5}));
        expected=['cold','measured'].includes(mode)?0:list.scrollTop;
        if(mode==='measured'){
          // 模拟宿主在测高阶段同步提交虚拟行高度，下一帧前应已校正。
          list.firstChild.style.setProperty('--measured','1');
          queueMicrotask(()=>{atNextFrame=list.scrollTop});
        }
      });
      try{
        observer.observe(list,{subtree:true,childList:true});
        renderer.change(key);await settle();
        const before=renderer.stats();
        list.firstChild.style.minHeight='1px';
        await settle();
        results.push([before.active,Math.abs(list.scrollTop-expected)<=1,renderer.stats().frames===before.frames,
          mode!=='measured'||atNextFrame===0]);
      }finally{observer.disconnect();renderer.close()}
    }
    return results;
  }finally{list.remove();owner.remove()}
}

/** 逐条核对当前窗口唯一回复的内容、位置、终态和自动折叠。 */
export async function checkCard(page,expected){
  const result=await page.evaluate(async()=>{
    await new Promise(requestAnimationFrame);
    const cards=document.querySelectorAll('[data-plan-card]');
    if(!cards.length)return null;
    const [e]=cards;
    const title=e.firstChild.textContent;
    return {
      unique:cards.length===1&&!!e.previousElementSibling?.querySelector('[data-user-message-bubble]')&&
        e.parentElement.hasAttribute('data-turn-transcript'),
      plan:[...e.querySelectorAll('li')].map(x=>({step:x.textContent.slice(2),status:x.dataset.state})),
      end:title.includes('回复完成')?'completed':title.includes('中断')?'interrupted':title.includes('失败')?'failed':null,
      fold:e.lastChild.hidden
    };
  });
  assert.deepEqual(result,expected?{unique:true,...expected}:null);
}

/** 在真实双世界试验代次中补测同帧乱序、归属冲突、虚拟回收与阅读偏移。 */
export async function exerciseCards([a,b],message){
  const measured=await a.call(true,'('+measureHost+')('+planCards+')');
  assert.deepEqual(measured,Array(5).fill([1,true,true,true]));
  const stats=()=>a.call(true,'window.__themePlanTrial.stats().cards');
  const fixture=async (fn,args)=>a.page.evaluate(fn,args);
  const settle=()=>fixture(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r()))));
  const send=async(...messages)=>{
    await fixture(messages=>{
      for(const data of messages)window.dispatchEvent(new MessageEvent(window.__themePlanTrial.epoch+'-input',
        {data,origin:location.origin,source:window}));
    },messages);
    await settle();
  };
  const count=async n=>{
    await settle();
    assert.equal(await a.page.locator('[data-plan-card]').count(),n);
    assert.equal((await stats()).active,n);
  };
  const key=1000;
  const plan=(s,order)=>message(key,s,order);
  const status=()=>fixture(()=>{
    const e=document.querySelector('[data-plan-card]');
    return [e.lastChild.hidden,e.firstChild.ariaExpanded,e.lastChild.children.length,e.firstChild.textContent];
  });
  await fixture(()=>{
    const {list}=window.planDOM;
    list.querySelector('[data-virtualized-turn]').remove();
  });
  await send(plan('IPP'));await count(0);
  await fixture(()=>{
    const {composer,row}=window.planDOM;
    composer.before(row('temporary'));
  });
  await count(0);
  await fixture(()=>document.querySelector('[data-content-search-turn-key]').dataset.contentSearchTurnKey='1000');
  await count(1);
  await fixture(()=>{
    const e=document.querySelector('[data-plan-card]');
    const refs=window.planDOM;
    refs.button=e.firstChild;refs.lines=[...e.lastChild.children];refs.button.focus();
    refs.writes=0;
    refs.watch=new MutationObserver(records=>refs.writes+=records.length);
    refs.watch.observe(e,{attributes:true,childList:true,subtree:true,characterData:true});
  });
  const base=await stats();
  await send(plan('IPP'));
  assert.deepEqual(await stats(),base);
  assert.equal(await fixture(()=>window.planDOM.writes),0);
  await send(...Array.from({length:10},(_,i)=>plan(i%2?'CIP':'CCI')));
  const batch=await stats();
  assert.deepEqual([batch.frames-base.frames,batch.draws-base.draws,batch.rows-base.rows],[1,1,2]);
  assert.ok(await fixture(()=>{
    const {button,lines,watch}=window.planDOM;
    watch.disconnect();
    return document.activeElement===button&&lines.every((e,i)=>e===button.nextSibling.children[i])&&
      button.textContent.includes('1/3')&&lines[2].dataset.state==='pending';
  }));
  await a.page.keyboard.press('Enter');await settle();
  assert.deepEqual((await status()).slice(0,2),[true,'false']);
  const markup='<img src=x onerror="window.bad=1">';
  await send(plan('CI',[markup,'换行\n第二行']));
  assert.deepEqual((await status()).slice(0,3),[true,'false',2]);
  assert.ok(await fixture(text=>!window.bad&&!document.querySelector('[data-plan-card] img')&&
    document.querySelector('[data-plan-card] li').textContent.endsWith(text),markup));
  await fixture(()=>{
    const f=window.planDOM;
    delete f.button;delete f.lines;delete f.watch;
    f.list.querySelector('article').remove();
  });
  await count(0);
  await send(plan('IPP','BAC'));await count(0);
  await fixture(()=>window.planDOM.composer.before(window.planDOM.row('1000')));
  await count(1);
  assert.deepEqual(await status(),[true,'false',3,'▸ 执行中 · 0/3 · B']);
  const virtual=await fixture(async()=>{
    const {list,composer,row}=window.planDOM;
    // 用滚动事件驱动窗口化。离场时用实测行高占位，回来时生成全新的行。
    const spacer=document.createElement('div'),gap=document.createElement('div');
    spacer.style.height='24000px';list.prepend(spacer);
    let out=0,back=0;
    const recycle=()=>{
      const active=list.querySelector('article');
      if(list.scrollTop<12000&&active){
        gap.style.height=active.getBoundingClientRect().height+'px';
        active.replaceWith(gap);out++;
      }else if(list.scrollTop>=12000&&!active){
        gap.replaceWith(row('1000'));back++;
      }
    };
    composer.focus({preventScroll:true});
    list.scrollTop=list.scrollHeight;
    const scroll=async y=>{
      const moved=new Promise(resolve=>list.addEventListener('scroll',resolve,{once:true}));
      list.scrollTop=y;
      await moved;
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r())));
    };
    await new Promise(requestAnimationFrame);
    list.addEventListener('scroll',recycle);
    let error=0;
    for(let i=0;i<12;i++){
      await scroll(300);
      if(list.querySelector('[data-plan-card]'))throw Error('虚拟行离场时卡片残留');
      await scroll(list.scrollHeight);
      const cards=list.querySelectorAll('[data-plan-card]');
      if(cards.length!==1||!cards[0].lastChild.hidden||!cards[0].firstChild.textContent.endsWith(' · B'))
        throw Error('虚拟行恢复失败');
      error=Math.max(error,Math.abs(list.scrollHeight-list.scrollTop-list.clientHeight));
    }
    list.removeEventListener('scroll',recycle);spacer.remove();
    return {out,back,error,focus:document.activeElement===composer};
  });
  assert.deepEqual(virtual,{out:12,back:12,error:0,focus:true});
  for(const mode of ['duplicate','host','thread','reuse','hidden','bubble','timeline']){
    const mutate=undo=>fixture(({mode,undo})=>{
      const f=window.planDOM,e=f.list.querySelector('article');
      if(mode==='duplicate'||mode==='timeline'){
        if(undo)f.copy.remove();
        else{f.copy=mode==='duplicate'?f.row('1000'):f.list.cloneNode(false);f.scope.querySelector('[data-plan-timeline]').append(f.copy)}
      }
      if(mode==='host')f.owner.dataset.appActionSidebarThreadHostId=undo?'local':'remote';
      if(mode==='thread')f.composer.dataset.aboveComposerConversationId=undo?'b':'other';
      if(mode==='reuse')e.firstChild.dataset.contentSearchTurnKey=undo?'1000':'1001';
      if(mode==='hidden')e.hidden=!undo;
      if(mode==='bubble')e.querySelector('[data-user-message-bubble]').hidden=!undo;
    },{mode,undo});
    await mutate(false);await count(0);
    await mutate(true);await count(1);
    assert.equal((await status())[0],true);
  }
  // 同一计划在 B 窗独立展开，A 的手动操作只修改 A 的视图。
  await b.page.evaluate(()=>{
    const f=window.planDOM;
    f.list.querySelector('article').replaceWith(f.row('1000'));
  });
  await b.send(plan('IPP','BAC'));
  await checkCard(b.page,await b.view('local','b','1000'));
  await b.send(plan('failed'));
  await checkCard(b.page,await b.view('local','b','1000'));
  await fixture(()=>document.querySelector('[data-plan-card] button').click());await settle();
  const scroll=await fixture(async()=>{
    const {list,row,scope,composer}=window.planDOM;
    const active=list.querySelector('article');
    for(let i=0;i<40;i++)active.before(row('history-'+i));
    const anchor=row('reading');
    composer.before(anchor);
    for(let i=0;i<20;i++)composer.before(row('tail-'+i));
    const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r())));
    await frame();
    const send=(n)=>{
      const plan=Array.from({length:n},(_,i)=>({status:i?'pending':'inProgress',step:'中文换行验证'.repeat(12)+'\n步骤 '+i}));
      const data={type:'mcp-notification',hostId:'local',method:'turn/plan/updated',params:{threadId:'b',turnId:'1000',plan}};
      window.dispatchEvent(new MessageEvent(window.__themePlanTrial.epoch+'-input',{data,origin:location.origin,source:window}));
    };
    const bottom=[],reading=[];
    for(const [width,zoom,n] of [[480,1,6],[340,1,3],[420,1.25,6]]){
      scope.style.width=width+'px';scope.style.zoom=zoom;
      list.scrollTop=list.scrollHeight;
      send(n);await frame();
      bottom.push(list.scrollHeight-list.clientHeight-list.scrollTop);
    }
    scope.style.zoom=1;
    list.scrollTop+=anchor.getBoundingClientRect().top-list.getBoundingClientRect().top+55;
    const top=()=>anchor.getBoundingClientRect().top;
    const y=top();
    for(const n of [3,6,3]){
      send(n);await frame();reading.push(top()-y);
    }
    for(let i=0;i<2;i++){
      active.querySelector('button').click();await frame();reading.push(top()-y);
    }
    list.scrollTop=400;
    const up=list.scrollTop;
    send(6);await frame();reading.push(list.scrollTop-up);
    return {bottom,reading};
  });
  assert.ok([...scroll.bottom,...scroll.reading].every(x=>Math.abs(x)<=1),JSON.stringify(scroll));
  const before=await stats();
  await send(plan(''),plan('CCC'),plan('completed'),plan('failed'),plan('I'));
  assert.deepEqual((await status()),[true,'false',3,'▸ 回复完成 · 3/3']);
  assert.equal((await stats()).draws-before.draws,1);
  await fixture(()=>document.querySelector('[data-plan-card] button').click());await settle();
  assert.equal((await status())[0],false);
  await fixture(()=>window.planDOM.list.querySelector('[data-content-search-turn-key="1000"]').dataset.contentSearchTurnKey='1002');
  await send(message(1002,'I'));await count(1);
  await send(message(1002,''));await count(0);
  await send(message(1002,'failed'));await count(0);
  console.log('卡片生命周期通过',JSON.stringify({scroll,virtual,burst:10,draws:1,conflicts:7}));
}
