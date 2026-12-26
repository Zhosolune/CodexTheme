import assert from 'node:assert/strict';

export const structureMarkers=['framed','rail','menubar','icon','tools','file-label','file-icon','changes']
  .map(key=>'[data-codex-theme-'+key+']').join(',');

/** 使用真实测试服务检查动态结构、长会话菜单交互和关闭设置时的样式重算。 */
export async function checkPerformance(page){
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
    const selectors=await page.evaluate(()=>Array.from(window[Symbol.for('local.codex.theme.studio.sheet')].cssRules,r=>r.cssText).join('\n'));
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
      for(let i=0;i<40;i++)turns.push(turn.cloneNode(true));
      thread.append(...turns);
      return [...menu.children].map(el=>{const r=el.getBoundingClientRect();return [r.x+20,r.y+r.height/2]});
    });
    await page.waitForTimeout(300);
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
