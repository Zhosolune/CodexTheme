import assert from 'node:assert/strict';
import {checkResidentCss} from './css-performance.mjs';
import {probeBrowser} from './browser-probe.mjs';
import {panelEvaluate} from './panel-context.mjs';

export const structureMarkers=['framed','rail','menubar','icon','tools','file-label','file-icon','changes','next','reference','glyph','symbols']
  .map(key=>'[data-codex-theme-'+key+']').join(',');

// 统计真实服务在流式输出、菜单变化及文件改名时的文档查询，防止局部更新退回全页扫描。
async function checkLocalUpdates(fixture){
  const result=await fixture.evaluate(async({turns,menu})=>{
    const reply=turns.at(-1).querySelector('[data-markdown-text-style="assistant-message"]');
    const name=turns.at(-1).querySelector('[data-codex-theme-file-icon] > .text-default');
    const before=name.parentElement.querySelector('[data-studio-file-icon]').dataset.studioFileIcon;
    const history=turns[0].querySelector('[data-markdown-text-style="assistant-message"]');
    let historyWrites=0;
    const observer=new MutationObserver(changes=>{historyWrites+=changes.length});
    observer.observe(history,{subtree:true,childList:true,attributeFilter:['data-codex-theme-next','data-codex-theme-reference','href']});
    const scans=[];
    const original=Document.prototype.querySelectorAll,one=Document.prototype.querySelector;
    Document.prototype.querySelectorAll=function(s){scans.push(s);return original.call(this,s)};
    Document.prototype.querySelector=function(s){scans.push(s);return one.call(this,s)};
    try{
      const p=document.createElement('p'),code=document.createElement('div');
      reply.append(p,code);
      code.setAttribute('data-code-block','');
      for(let i=0;i<12;i++){
        p.textContent='正在输出 '+i;
        await Promise.resolve();
      }
      menu.firstChild.append(document.createElementNS('http://www.w3.org/2000/svg','svg'));
      menu.firstChild.setAttribute('role','menuitem');
      menu.firstChild.removeAttribute('role');
      name.firstChild.data='local-update.rs';
      await new Promise(resolve=>setTimeout(resolve,180));
      const after=name.parentElement.querySelector('[data-studio-file-icon]').dataset.studioFileIcon;
      return {changed:before!==after,kind:p.getAttribute('data-codex-theme-next'),scans,historyWrites};
    }finally{
      Document.prototype.querySelectorAll=original;
      Document.prototype.querySelector=one;
      observer.disconnect();
    }
  });
  // CDP 保活可能查询客户端根节点，排除与正文、文件、工具栏及设置无关的查询。
  assert.deepEqual(result.scans.filter(s=>/markdown|turn-diff|settings|block-actions|svg|menubar|composer-surface|file-reference|file-icon/.test(s)),[]);
  assert.deepEqual([result.changed,result.kind,result.historyWrites],[true,'code',0]);
}

// 正文和变更行必须共用图案，标签与原生图标槽仍归客户端管理。
async function checkReferences(page){
  const result=await page.evaluate(async()=>{
    const reply=document.createElement('article');
    reply.dataset.markdownTextStyle='assistant-message';
    reply.innerHTML=`<span data-file-reference="true" role="button" tabindex="0" data-prompt-link-href="/src/foo.MJS#L42">
      <span data-underline-on-hover><span><svg width="16" height="16" viewBox="0 0 16 16" data-user-message-file-icon="workspace"><path d="M0 0h16v16H0z"/></svg></span><span>foo.MJS</span></span>
      </span><a href="https://example.org/foo.mjs"><svg data-user-message-file-icon="workspace"></svg></a>`;
    const link=reply.firstElementChild,svg=link.querySelector('svg'),path=svg.firstChild;
    const row=document.querySelector('[data-studio-file-icon="js"] use');
    const original=link.textContent;
    const id=()=>svg.querySelector('use')?.getAttribute('href');
    let clicks=0;
    link.addEventListener('click',()=>clicks++);
    document.body.append(reply);
    try{
      await Promise.resolve();
      const glyph=svg.querySelector('use');
      const js=id(),symbol=js&&document.getElementById(js.slice(1));
      const imageFor=id=>document.getElementById(id.slice(1))?.querySelector('image')?.getAttribute('href');
      const shared=!!symbol&&imageFor(js)?.startsWith('data:image/svg+xml;base64,')&&js===row?.getAttribute('href');
      const native=getComputedStyle(path).display==='none'&&svg.getBoundingClientRect().width===16;
      link.click();
      link.dataset.promptLinkHref='C:/src/example.rs:4:12';
      await Promise.resolve();
      const renamed=id()!==js&&svg.querySelector('use')===glyph&&!!imageFor(id())&&imageFor(id())!==imageFor(js);
      const text=link.textContent===original&&link.tabIndex===0&&clicks===1;
      link.removeAttribute('data-file-reference');
      await Promise.resolve();
      const restored=!id()&&svg.firstChild===path&&getComputedStyle(path).display!=='none';
      link.dataset.fileReference='true';
      link.dataset.promptLinkHref='/other.js';
      await Promise.resolve();
      svg.replaceChildren(path);
      await Promise.resolve();
      const remounted=id()===js&&svg.querySelectorAll('use').length===1;
      const ignored=!reply.querySelector('a use');
      reply.dataset.markdownTextStyle='user-message';
      await Promise.resolve();
      return {shared,native,renamed,text,restored,remounted,ignored,removed:!id()};
    }finally{reply.remove()}
  });
  assert.deepEqual(result,{shared:true,native:true,renamed:true,text:true,restored:true,remounted:true,ignored:true,removed:true});
}

// 同一轮布局同时改变多张表格的宽度，重算次数应与单表接近。
async function checkTableRecalcs(page){
  const session=await page.context().newCDPSession(page);
  const group=await page.evaluateHandle(()=>{
    const root=document.createElement('div');
    root.style.cssText='position:fixed;left:0;top:0;width:630px;visibility:hidden';
    document.body.append(root);
    return root;
  });
  try{
    await session.send('Performance.enable');
    const count=async()=>(await session.send('Performance.getMetrics')).metrics.find(x=>x.name==='RecalcStyleCount').value;
    async function sample(n){
      await group.evaluate(async(root,n)=>{
        root.innerHTML='<section data-markdown-table><div data-block-actions></div><table><thead><tr><th>列</th></tr></thead></table></section>'.repeat(n);
        await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
      },n);
      const before=await count();
      await group.evaluate(root=>{
        for(const width of [600,640,620]){
          root.style.width=width+'px';
          root.getBoundingClientRect();
        }
      });
      return await count()-before;
    }
    const single=await sample(1),many=await sample(20);
    console.log('同步变宽样式重算 · 单表 '+single+' 次 · 20 张表 '+many+' 次');
    assert.ok(single>=3&&many<=single+5,'表格数量增加导致额外样式重算');
  }finally{
    await group.evaluate(root=>root.remove());
    await group.dispose();
    await session.detach();
  }
}

// 以独立预览选择器为参照，检查容器内容宽度、列数和输入框复用，不依赖屏幕可见性。
async function checkSurfaces(page){
  const result=await page.evaluate(async()=>{
    const box=document.createElement('div');
    box.style.cssText='position:fixed;left:0;top:0;visibility:hidden';
    box.innerHTML=`<section data-markdown-table style="position:relative;box-sizing:content-box;padding:0 10px;width:559px">
      <div data-block-actions><div><button>复制</button></div></div>
      <table><thead><tr><th>一</th><th>二</th><th>三</th><th>四</th></tr></thead></table>
      </section><div data-composer-surface-variant><div><span></span></div></div>`;
    const table=box.firstElementChild,actions=table.firstElementChild,row=table.querySelector('tr');
    const surface=box.lastElementChild,child=surface.querySelector('span');
    const roomy='data-codex-theme-roomy',chrome='data-codex-theme-chrome';
    const errors=[];
    const check=async label=>{
      await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
      const wide=table.matches('[data-markdown-table]:has(> [data-block-actions]):not(:has(th:nth-child(5)))')&&
        parseFloat(getComputedStyle(table).width)>=560;
      if(table.hasAttribute(roomy)!==wide)errors.push(label+'表格标记');
      if(actions.hasAttribute('data-block-actions')&&table.hasAttribute('data-markdown-table')&&
        (getComputedStyle(actions).position==='absolute')!==wide)errors.push(label+'工具栏');
      if(surface.hasAttribute(chrome)!==surface.matches('[data-composer-surface-variant]:has(.composer-surface-chrome)'))
        errors.push(label+'输入框');
    };
    document.body.append(box);
    const writes=[];
    const changes=new MutationObserver(records=>writes.push(...records));
    try{
      await check('窄表');
      table.style.width='560px';
      child.className='composer-surface-chrome';
      await check('临界宽度');
      changes.observe(box,{subtree:true,attributeFilter:[roomy,chrome]});
      table.style.width='690px';
      row.lastChild.textContent='流式内容';
      child.classList.add('focus');
      await check('宽度同侧');
      if(writes.length)errors.push('无关变化重复写入');
      changes.disconnect();
      row.append(document.createElement('th'));
      child.remove();
      await check('第五列');
      row.lastChild.remove();
      surface.append(child);
      await check('移除第五列');
      actions.removeAttribute('data-block-actions');
      child.className='';
      await check('复用');
      actions.setAttribute('data-block-actions','');
      child.className='composer-surface-chrome';
      await check('恢复');
      table.removeAttribute('data-markdown-table');
      surface.removeAttribute('data-composer-surface-variant');
      await check('取消标识');
      table.setAttribute('data-markdown-table','');
      surface.setAttribute('data-composer-surface-variant','');
      await check('重新挂载');
      box.remove();
      await Promise.resolve();
      if(table.hasAttribute(roomy)||surface.hasAttribute(chrome))errors.push('卸载残留');
      return errors;
    }finally{changes.disconnect();box.remove()}
  });
  assert.deepEqual(result,[]);
}

/** 使用真实测试服务检查动态结构、长会话菜单交互和关闭设置时的样式重算。 */
export async function checkPerformance(page,port){
  const session=await page.context().newCDPSession(page);
  try{
    const {targetInfo}=await session.send('Target.getTargetInfo');
    const {product}=await probeBrowser({port,id:targetInfo.targetId,fixture:page.url()});
    console.log(product+' · 具名世界、样式、字体、重连、A～D 回放通过');
  }finally{await session.detach()}
  const fixture=await page.evaluateHandle(()=>{
    const frame=document.querySelector('[data-app-shell-frame]');
    const thread=document.querySelector('.thread-scroll-container');
    const backing=document.createElement('div'),nav=document.createElement('div');
    backing.dataset.appShellSurfaceBacking='true';
    nav.setAttribute('data-thread-user-message-navigation-content','');
    frame.append(backing);
    thread.prepend(nav);
    const bar=document.createElement('div');
    bar.innerHTML='<div data-block-actions><div><button><span><svg></svg></span></button></div></div>';
    thread.append(bar);
    const menu=document.createElement('div');
    menu.role='menu';
    menu.style.cssText='position:fixed;top:16px;left:12px;z-index:20000;width:230px;background:white';
    menu.innerHTML=['个性化','个人资料','设置'].map(t=>'<div role="menuitem">'+t+'</div>').join('');
    document.body.append(menu);
    return {frame,thread,backing,nav,bar,menu,turns:[]};
  });
  try{
    assert.ok(await page.locator('[data-codex-theme-changes] [data-codex-theme-file-icon]').count()>0);
    assert.ok(await page.locator('[data-codex-theme-file-label]').count()>0);
    const selectors=await panelEvaluate(page,()=>Array.from(window[Symbol.for('local.codex.theme.studio.sheet')].cssRules,r=>r.cssText).join('\n'));
    checkResidentCss(selectors);
    await checkReferences(page);
    await checkSurfaces(page);
    await checkTableRecalcs(page);
    assert.match(selectors,/data-codex-theme-next/);
    assert.doesNotMatch(selectors,/:has\(\[data-(app-shell-surface-backing|thread-user-message-navigation-content)/);
    assert.match(selectors,/data-codex-theme-rail/);
    const states=await fixture.evaluate(async({frame,thread,backing,nav,bar})=>{
      const button=bar.querySelector('button'),svg=button.querySelector('svg');
      const menu=frame.querySelector('[role="menubar"]');
      const read=()=>[frame.hasAttribute('data-codex-theme-framed'),thread.hasAttribute('data-codex-theme-rail'),
        button.hasAttribute('data-codex-theme-icon'),button.parentNode.hasAttribute('data-codex-theme-tools'),
        menu.parentNode.hasAttribute('data-codex-theme-menubar')];
      const before=read();
      backing.dataset.appShellSurfaceBacking='false';
      nav.remove();
      svg.remove();
      menu.role='group';
      await Promise.resolve();
      const removed=read();
      backing.dataset.appShellSurfaceBacking='true';
      thread.prepend(nav);
      button.firstChild.append(svg);
      menu.role='menubar';
      await Promise.resolve();
      return [before,removed,read()];
    });
    assert.deepEqual(states,[Array(5).fill(true),[false,false,false,true,false],Array(5).fill(true)]);
    const boxes=await fixture.evaluate(({thread,turns,menu})=>{
      const turn=thread.querySelector('.turn');
      for(let i=0;i<40;i++){
        const clone=turn.cloneNode(true);
        clone.querySelector('[data-markdown-text-style="assistant-message"]').insertAdjacentHTML('beforeend',
          '<span data-file-reference="true" data-prompt-link-href="/src/app.mjs"><svg data-user-message-file-icon="workspace" width="16" height="16"></svg>app.mjs</span>'.repeat(5));
        turns.push(clone);
      }
      thread.append(...turns);
      return [...menu.children].map(el=>{const r=el.getBoundingClientRect();return [r.x+20,r.y+r.height/2]});
    });
    await page.waitForTimeout(300);
    assert.deepEqual(await fixture.evaluate(({turns})=>{
      const refs=turns.flatMap(turn=>[...turn.querySelectorAll('[data-codex-theme-glyph]')]);
      return [refs.length,new Set(refs.map(el=>el.getAttribute('href'))).size];
    }),[200,1]);
    await checkLocalUpdates(fixture);
    const cost=[];
    for(let i=0;i<15;i++){
      const index=i%boxes.length;
      await page.mouse.move(...boxes[index]);
      cost.push(await fixture.evaluate(({menu},index)=>{
        const item=menu.children[index];
        if(!item.matches(':hover'))throw Error('菜单未命中');
        // 桌面端切换高亮时会同时改焦点和子节点，仅移动鼠标无法覆盖此回归。
        const start=performance.now();
        item.tabIndex=-1;
        item.focus();
        item.replaceChildren(document.createTextNode(item.textContent));
        getComputedStyle(item).backgroundColor;
        return performance.now()-start;
      },index));
    }
    const back=await page.evaluate(()=>{
      const settings=document.querySelector('[data-settings-panel]');
      const start=performance.now();
      settings.remove();
      document.body.getBoundingClientRect();
      const elapsed=performance.now()-start;
      document.body.append(settings);
      return elapsed;
    });
    const median=cost.sort((a,b)=>a-b)[7];
    console.log('同步样式与布局 · 菜单中位数 '+median.toFixed(1)+' ms · 移除设置 '+back.toFixed(1)+' ms');
    assert.ok(median<16.7,'菜单单次同步开销超过一帧');
    assert.ok(back<100,'移除设置后同步布局耗时异常');
  }finally{
    await fixture.evaluate(({menu,turns,backing,bar,nav})=>{
      for(const node of [menu,...turns,backing,bar,nav])node.remove();
    });
    await fixture.dispose();
  }
}
