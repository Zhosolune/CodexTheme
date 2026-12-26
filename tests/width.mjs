import assert from 'node:assert/strict';

// 在独立测试页复现桌面端的列宽、额外表格留白和独立输入框。保留同样使用列宽变量的非对话页作对照。
async function addColumns(page){
  await page.evaluate(()=>{
    const fixture=document.createElement('div');
    fixture.id='width-test';
    fixture.innerHTML=`<style>
      #width-test{position:fixed;left:0;top:0;width:1560px;visibility:hidden;pointer-events:none;--padding-toolbar:16px;
        --thread-content-max-width:768px;--thread-content-responsive-max-width:768px}
      #width-test *{box-sizing:border-box;scrollbar-width:thin}
      #width-test [data-app-shell-main-pane]{position:relative}
      #width-test .thread-scroll-container{overflow:auto;scrollbar-gutter:stable both-edges}
      #width-test [data-thread-scroll-footer]{position:absolute;inset-inline:0;bottom:0}
      .thread-composer-column{display:contents}
      #width-test .band{--thread-content-max-width:var(--thread-content-responsive-max-width);
        --thread-body-max-width:calc(var(--thread-content-max-width) + 2 * var(--thread-body-inline-padding,0px));
        width:100%;max-width:var(--thread-body-max-width);margin-inline:auto;
        padding-inline:var(--thread-body-inline-padding,var(--padding-toolbar))}
      #width-test [data-markdown-table]{--markdown-table-gutter:46px;--markdown-table-panel-gutter:var(--markdown-table-gutter);
        margin-inline:calc(-1 * var(--markdown-table-panel-gutter));width:calc(100% + 2 * var(--markdown-table-panel-gutter))}
      #width-test [data-horizontal-scroll],#width-test pre{display:block;overflow-x:auto;margin:0}
      #width-test table,#width-test code{display:block;min-width:2000px}
      #width-test .field{width:100%}
    </style>
    <div data-app-shell-main-pane>
      <div data-app-action-timeline-scroll class="thread-scroll-container electron:[scrollbar-gutter:stable_both-edges]">
        <div class="band max-w-(--thread-body-max-width)" data-thread-user-message-navigation-content>
        <div data-markdown-text-style="assistant-message">
          <p>示例回答</p>
          <div data-markdown-table data-wide-block data-scrollable><div data-horizontal-scroll>
            <table><tbody><tr><td>长表格</td></tr></tbody></table>
          </div></div>
          <div data-code-block><pre><code>单行示例</code></pre></div>
        </div></div>
        <div data-thread-scroll-footer><div class="thread-composer-column">
          <div class="band max-w-(--thread-body-max-width)"><div class="field" data-composer-input></div></div>
        </div></div>
      </div>
    </div>
    <div class="band max-w-(--thread-body-max-width)"><div class="control">文档</div></div>`;
    document.body.append(fixture);
  });
}

// 检查回答、表格外框、代码块和编辑器四条边线，超宽内容应留在各自的滚动区中。
async function measure(page,expected,available=1560,inset=16){
  const result=await page.locator('#width-test').evaluate((root,{available,inset})=>{
    root.style.width=available+'px';
    root.style.setProperty('--thread-body-inline-padding',inset===16?'initial':inset+'px');
    const rect=selector=>root.querySelector(selector).getBoundingClientRect();
    const columns=['p','[data-markdown-table]','[data-code-block]','.field'].map(selector=>{
      const {x,width}=rect(selector);
      return [x,width];
    });
    const scroll=['[data-horizontal-scroll]','pre'].every(selector=>{
      const el=root.querySelector(selector);
      return el.clientWidth>0&&el.scrollWidth>el.clientWidth;
    });
    const room=root.querySelector('.thread-scroll-container').clientWidth;
    const railSpace=rect('[data-thread-user-message-navigation-content]').left-rect('.thread-scroll-container').left;
    const column=getComputedStyle(root.querySelector('.thread-composer-column')).display;
    return {columns,scroll,room,railSpace,column,control:rect('.control').width,overflow:root.scrollWidth>root.clientWidth+1};
  },{available,inset});
  const rail=Math.max(0,Math.min(49,result.room-320));
  const width=Math.min(result.room-2*inset-rail,expected);
  const left=Math.max((available-width)/2,(available-result.room)/2+rail+inset);
  assert.equal(result.column,'grid');
  assert.deepEqual(result.columns,Array(4).fill([left,width]));
  if(result.room>=369)assert.ok(result.railSpace>=48,'左侧目录条需要至少 48px');
  assert.ok(left+width<=available-inset,'右侧内边距不能被挤占');
  assert.equal(result.control,Math.min(available-2*inset,inset===16?736:768));
  assert.ok(result.scroll&&!result.overflow,JSON.stringify(result));
}

/** 通过真实设置面板验证四档宽度、目录条留白、动态收窄、主题切换和官方还原。 */
export async function checkConversationWidth(page,panel,saved){
  await addColumns(page);
  const controls=panel.getByRole('group',{name:'对话区宽度'});
  const pick=async name=>{
    const button=controls.getByRole('button',{name,exact:true});
    await button.click();
    assert.equal(await button.getAttribute('aria-pressed'),'true');
  };
  const original=()=>page.locator('#width-test p,#width-test [data-markdown-table],#width-test .field')
    .evaluateAll(els=>els.map(el=>el.getBoundingClientRect().width));
  try{
    const baseline=await original();
    assert.deepEqual(baseline,[736,828,736]);
    assert.deepEqual(await controls.getByRole('button').allTextContents(),['窄','默认','宽','填充']);
    assert.equal(await panel.locator('.width-row input').count(),0);
    for(const [name,mode,expected] of [['宽','wide',960],['填充','full',Infinity],['窄','narrow',640]]){
      await pick(name);
      for(const width of [1560,1060,740,620,368,322])await measure(page,expected,width);
      await measure(page,expected,480,20);
      await measure(page,expected,1490,24);
      await measure(page,expected);
      await saved('4',s=>s.conversationWidth?.mode===mode);
    }
    await pick('默认');
    assert.deepEqual(await original(),baseline);
    await saved('4',s=>s.conversationWidth?.mode==='default');
    await pick('窄');
    await panel.getByRole('button',{name:'薄荷',exact:true}).click();
    await measure(page,640);
    await panel.getByRole('button',{name:'切至 ChatGPT 基础主题'}).click();
    assert.deepEqual(await original(),baseline);
    await panel.getByRole('button',{name:'草墨石砚',exact:true}).click();
    await measure(page,640);
  }finally{
    await page.locator('#width-test').evaluate(el=>el.remove());
  }
}
