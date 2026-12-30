import assert from 'node:assert/strict';
import {luminance,presets,stylesheet} from '../packages/theme-core/theme.mjs';
import {checkAdjacentBlocks,checkEmoji,checkFileIcons,checkMarkdown} from './layout.mjs';

export const previewUrl=new URL('./fixtures/client.html',import.meta.url).href;

// 取自已登录的 Windows 独立实例。允许缩放造成的 1 个 CSS 像素取整差异。
async function checkPreviewLayout(client){
  const original=client.viewportSize();
  for(const [width,sidebar,reply,composer] of [
    [1280,260,736,736],[958,260,645,665],[760,260,447,467],
    [720,0,668,688],[440,0,388,408],[320,0,268,288]
  ]){
    await client.setViewportSize({width,height:640});
    const box=await client.evaluate(()=>{
      const rect=selector=>document.querySelector(selector).getBoundingClientRect();
      const main=rect('main'),editor=rect('[data-composer-surface-variant]');
      return {
        left:main.left,top:main.top,title:rect('header').height,reply:rect('.turn').width,
        bar:rect('.window>.tools').height,input:editor.width,height:editor.height,bottom:innerHeight-editor.bottom,
        align:Math.abs(rect('.turn').left+rect('.turn').width/2-editor.left-editor.width/2),
        button:rect('.send').width,overflow:document.documentElement.scrollWidth>innerWidth||
          document.querySelector('.composerbar').scrollWidth>editor.width+1
      };
    });
    assert.equal(box.left,sidebar);
    assert.deepEqual([box.top,box.bar,box.title,box.bottom,box.button],[36,36,46,16,28]);
    assert.ok(Math.abs(box.reply-reply)<=1&&Math.abs(box.input-composer)<=1&&box.align<=1&&
      Math.abs(box.height-98)<=1&&!box.overflow,JSON.stringify({width,box}));
  }
  await client.setViewportSize(original);
}

// 长目录先省略，文件名和统计保留在同一行。只替换隔离预览中克隆的示例文字。
async function checkFileLayout(page){
  const layout=await page.locator('.change-files > div').nth(1).evaluate(sample=>{
    const row=sample.cloneNode(true);
    sample.after(row);
    try{
      const file=row.querySelector('.text-default'),path=row.querySelector('.text-codex-description');
      const counts=row.querySelector('.change-count'),button=row.querySelector('button');
      const rect=el=>el.getBoundingClientRect();
      const fits=()=>rect(file).right<rect(path).left&&rect(path).right<=rect(counts).left&&
        rect(counts).right<=rect(button).right&&rect(counts).top<rect(file).bottom;
      const normal=fits()&&parseFloat(getComputedStyle(file).fontSize)-parseFloat(getComputedStyle(path).fontSize)===2&&
        getComputedStyle(path).color!==getComputedStyle(file).color;
      row.style.width='256px';
      path.textContent='project/components/'.repeat(10);
      const narrow=fits()&&file.clientWidth===file.scrollWidth&&path.clientWidth<path.scrollWidth;
      file.textContent='file-name-'.repeat(10)+'.mjs';
      return {normal,narrow,longName:fits()&&file.clientWidth<file.scrollWidth};
    }finally{row.remove()}
  });
  assert.deepEqual(layout,{normal:true,narrow:true,longName:true});
}

// 模拟客户端固定在底部的输入框，让两类高层级工具栏随回复滚入和滚出遮挡区。
async function checkReplyLayout(page){
  await page.setContent(`<style>
    body{margin:0;font-size:16px}
    main{height:300px;overflow:auto}
    article{padding-block:300px}
    section{position:relative;height:220px}
    header{position:sticky;top:0;z-index:10}
    [data-block-actions]{position:absolute;right:0;top:0;z-index:50}
    footer{position:relative;display:flow-root;margin-top:-100px;height:100px;background:white}
    h1{font-size:1.5em;margin:16px 0 8px}h2{font-size:1.25em}h3{font-size:1.125em}
  </style>
  <main><article data-markdown-text-style="assistant-message">
    <h1>一级</h1><h2>二级</h2><h3>三级</h3><p>正文</p>
    <section data-code-block><header data-markdown-copy="exclude"><button>复制</button></header></section>
    <section data-markdown-table><div data-block-actions><div><button>展开</button></div></div></section>
  </article></main><footer><h3>输入框</h3></footer>`);
  const meadow=presets.find(p=>p.name==='草墨石砚');
  await page.addStyleTag({content:stylesheet({...meadow,css:''})});
  const hits=await page.evaluate(()=>{
    const main=document.querySelector('main');
    return [...main.querySelectorAll('button')].map(button=>{
      const top=button.closest('section').getBoundingClientRect().top+main.scrollTop;
      return [220,80].map(y=>{
        main.scrollTop=top-y;
        const rect=button.getBoundingClientRect();
        if(Math.abs(rect.top-y)>15) throw new Error('工具栏未滚动到测试位置');
        return document.elementFromPoint(rect.x+5,rect.y+5).closest('footer,button')?.tagName;
      });
    });
  });
  assert.deepEqual(hits,[['FOOTER','BUTTON'],['FOOTER','BUTTON']]);
  const sizes=()=>page.locator('h1,h2,h3,p').evaluateAll(nodes=>nodes.map(n=>parseFloat(getComputedStyle(n).fontSize)));
  assert.deepEqual(await sizes(),[19.2,17.6,16,16,18]);
  assert.ok(await page.locator('h1').evaluate(el=>{
    const style=getComputedStyle(el);
    return style.marginTop===style.marginBottom&&parseFloat(style.marginTop)>=16;
  }));
  const custom=await page.addStyleTag({content:stylesheet({...meadow,css:'',appearance:{chat:{size:20}}})});
  assert.deepEqual(await sizes(),[24,22,20,20,18]);
  await custom.evaluate(el=>el.remove());
  await page.addStyleTag({content:stylesheet({...meadow,css:'',appearance:{heading:{size:21}}})});
  assert.deepEqual((await sizes()).slice(0,3),[21,21,21]);
}

// 用预览中的真实按钮模拟客户端背景，验证悬停、按下、键盘及复制确认互不干扰。
async function checkCodeActions(page){
  const meadow=presets.find(p=>p.name==='草墨石砚');
  await page.emulateMedia({reducedMotion:'reduce'});
  const style=await page.addStyleTag({content:
    'button:hover{background:black;box-shadow:0 0 4px black}'+stylesheet({...meadow,css:''})});
  const button=page.locator('.codebar button').first(),icon=button.locator('svg');
  const value=(el,key)=>el.evaluate((node,key)=>getComputedStyle(node)[key],key);
  try{
    assert.equal(await value(icon,'transitionDuration'),'0s');
    assert.equal(await value(icon,'opacity'),'0.7');
    await button.hover();
    assert.equal(await value(button,'backgroundColor'),'rgba(0, 0, 0, 0)');
    assert.equal(await value(button,'boxShadow'),'none');
    assert.equal(await value(icon,'opacity'),'1');
    assert.equal(await value(icon,'strokeWidth'),'2px');
    await page.mouse.down();
    assert.equal(await value(icon,'color'),'rgb('+meadow.colors.accent.slice(1).match(/../g).map(v=>parseInt(v,16)).join(', ')+')');
    await page.mouse.up();
    await button.evaluate(el=>el.dataset.copied='true');
    assert.equal(await value(icon,'color'),'rgb(32, 118, 69)');
    assert.match(await value(icon,'clipPath'),/^polygon/);
    await page.mouse.move(0,0);
    await button.focus();
    await page.keyboard.press('Tab');
    assert.equal(await value(page.locator('.codebar button:focus-visible'),'outlineStyle'),'solid');
    // 表格复用图标效果，窄窗口将工具栏移出表头，整个页面不应横向溢出。
    const tools=page.locator('[data-markdown-table] [data-block-actions]');
    const expand=tools.locator('button').first();
    const table=page.locator('[data-markdown-table] table');
    // 测量表格与后续内容的实际空隙。标题沿用自身间距，末尾表格不额外占高。
    const gaps=await table.evaluate(el=>{
      const root=el.closest('[data-markdown-table]');
      const gap=(tag,size)=>{
        const next=document.createElement(tag);
        next.style.fontSize=size+'px';
        if(tag==='ul'||tag==='ol'){
          next.style.marginTop='0'; // 客户端列表默认无上间距。
          next.append(document.createElement('li'));
        }
        (next.firstElementChild??next).textContent='后续内容';
        root.after(next);
        const distance=next.getBoundingClientRect().top-root.getBoundingClientRect().bottom;
        next.remove();
        return distance;
      };
      return [gap('p',14),gap('ul',16),gap('ol',20),gap('h3',16),parseFloat(getComputedStyle(root).marginBottom)];
    });
    // 标题只取自身的 1em 上间距，跟随预览正文的 14px。
    assert.deepEqual(gaps,[14,16,20,14,0]);
    assert.equal(await value(table,'borderRadius'),'12px');
    assert.equal(await value(table.locator('th').first(),'backgroundColor'),'rgb(233, 237, 233)');
    assert.equal(await value(table.locator('td').first(),'backgroundColor'),'rgb(250, 251, 249)');
    assert.equal(await value(table.locator('td+td').first(),'borderLeftColor'),'rgb(214, 221, 214)');
    assert.equal(await value(table.locator('tbody tr+tr td').first(),'borderTopWidth'),'1px');
    assert.equal(await value(tools,'position'),'absolute');
    assert.equal(await value(expand.locator('svg'),'opacity'),'0.7');
    await expand.hover();
    assert.equal(await value(expand,'boxShadow'),'none');
    assert.equal(await value(expand,'backgroundColor'),'rgba(0, 0, 0, 0)');
    assert.equal(await value(expand.locator('svg'),'opacity'),'1');
    const original=page.viewportSize();
    await page.setViewportSize({width:320,height:640});
    assert.equal(await value(tools,'position'),'static');
    assert.ok(await table.evaluate(el=>{
      const scroll=el.closest('[data-horizontal-scroll]'),area=el.closest('.thread-scroll-container');
      return scroll.scrollWidth>scroll.clientWidth&&area.scrollWidth===area.clientWidth;
    }));
    await page.setViewportSize(original);
    await checkFileLayout(page);
    // 模拟客户端无实体边框且文件行有底色的情况，防止预览自带的边框掩盖回归。
    const card=page.locator('[data-studio-changes]');
    await card.evaluate(el=>{
      el.style.border='none';
      el.querySelector('.change-files div button').style.backgroundColor='rgba(255,255,255,.7)';
    });
    const edges=()=>card.evaluate(el=>{
      const box=el.getBoundingClientRect(),row=el.querySelector('.change-files div button').getBoundingClientRect();
      return [row.left>box.left,row.right<box.right,getComputedStyle(el).boxShadow];
    });
    assert.deepEqual(await edges(),[true,true,'none']);
    await card.locator('.change-files div button').first().hover();
    assert.deepEqual(await edges(),[true,true,'none']);
    await card.evaluate(el=>{
      el.style.removeProperty('border');
      el.querySelector('.change-files div button').style.removeProperty('background-color');
    });
    await page.emulateMedia({reducedMotion:'no-preference'});
    assert.equal(await value(icon,'transitionDuration'),'0.12s, 0.12s, 0.12s');
  }finally{
    await button.evaluate(el=>delete el.dataset.copied);
    await style.evaluate(el=>el.remove());
    await page.emulateMedia({reducedMotion:null});
  }
}

// 宿主更新入口从下载按钮切换为进度条时保留圆形色块，其他侧栏图标仍用侧栏色。
async function checkSidebarUpdate(page){
  const badge='<span class="size-6 rounded-full bg-accent-solid text-accent-solid"><svg></svg></span>';
  await page.setContent(`<style>.bg-accent-solid{background:#234567}.text-accent-solid{color:white}</style>
    <aside data-app-shell-leading-sidebar>
      <button class="sidebar-item rounded-full" aria-label="更新" aria-busy="false">${badge}</button>
      <span class="sidebar-item" role="progressbar">${badge}</span>
      <button class="sidebar-item" aria-label="其他"><svg></svg></button>
    </aside>`);
  const update=page.locator('button').first();
  const background=()=>update.locator('span').evaluate(el=>getComputedStyle(el).backgroundColor);
  const rgb=hex=>'rgb('+hex.slice(1).match(/../g).map(v=>parseInt(v,16)).join(', ')+')';
  for(const [id,ink] of [['4','#ffffff'],['0','#000000']]){
    const theme=presets.find(p=>p.id===id);
    const style=await page.addStyleTag({content:stylesheet({...theme,css:''},{panel:true})});
    assert.deepEqual(await page.locator('svg').evaluateAll(nodes=>nodes.map(el=>getComputedStyle(el).color)),
      [rgb(ink),rgb(ink),rgb(theme.colors.sideIcon)]);
    assert.equal(await background(),rgb(theme.colors.accent));
    await update.hover();
    assert.notEqual(await background(),rgb(theme.colors.accent));
    await page.mouse.move(0,0);
    if(id==='4'){
      await page.keyboard.press('Tab');
      assert.equal(await update.evaluate(el=>getComputedStyle(el).outlineStyle),'solid');
    }
    await style.evaluate(el=>el.remove());
  }
}

// 目录和浮层不在同一个子树。模拟宿主用变量绘制刻度、预览边线和书签，保留其他提示框作对照。
async function checkMessageNavigation(page){
  await page.setContent(`<style>
    :root{--color-codex-description:#686868;--color-surface-elevated-secondary:white;--color-text-tertiary:#999}
    nav span,.summary,.text-codex-description{color:var(--color-codex-description)}
    nav span::after{content:"";background-color:currentColor}
    nav button:is([aria-current=true],:hover,:focus-visible,[data-scrub-target]) span{color:var(--color-text)}
    .preview{background:var(--color-surface-elevated-secondary);color:var(--color-text);border:1px solid var(--color-border);border-radius:12px}
    .preview button{color:var(--color-text-tertiary);border:1px solid transparent;border-radius:50%}
    .preview button:is(:hover,:active,[aria-pressed=true]){color:var(--color-text);background:var(--color-background-secondary-ghost-hover,#ddd)}
    .preview button:focus-visible{box-shadow:0 0 0 2px #111;outline:2px solid #111}
  </style>
  <nav data-thread-user-message-navigation-rail-list>
    <button><span>普通</span></button><button aria-current="true"><span>当前</span></button>
    <button data-scrub-target><span>拖动</span></button><button><span data-bookmarked>书签</span></button>
  </nav>
  <div role="dialog" data-slot="popover-content" aria-labelledby="turn-marker">
    <div class="preview" data-thread-user-message-navigation-tooltip-preview>
      <div>问题 <button aria-pressed="false">收藏</button></div>
      <div class="summary" data-markdown-text-style="small">回复</div><div class="text-codex-description">附件</div>
    </div>
  </div>
  <div role="tooltip" class="text-codex-description">其他提示</div>`);
  const card=page.locator('.preview'),bookmark=card.locator('button'),wrapper=page.locator('[data-slot]');
  const skin=await page.addStyleTag({content:'/* 导航主题 */'});
  const apply=(theme,panel)=>skin.evaluate((el,css)=>el.textContent=css,stylesheet({css:'',...theme},{panel}));
  const color=el=>el.evaluate(node=>getComputedStyle(node).color);
  const checkBookmark=async (ink,keyboard=false)=>assert.deepEqual(await bookmark.evaluate(el=>{
    const s=getComputedStyle(el);
    return [s.color,s.backgroundColor,s.boxShadow,s.outlineStyle,s.borderBottomColor];
  }),[ink,'rgba(0, 0, 0, 0)','none','none',keyboard?ink:'rgba(0, 0, 0, 0)']);
  const rgb=hex=>'rgb('+hex.slice(1).match(/../g).map(v=>parseInt(v,16)).join(', ')+')';
  const snapshot=()=>page.evaluate(()=>{
    const read=(s,pseudo)=>getComputedStyle(document.querySelector(s),pseudo);
    const card=read('.preview');
    return [read('nav span').color,read('[aria-current] span').color,read('[data-scrub-target] span').color,
      read('[data-bookmarked]','::after').backgroundColor,read('[data-slot]').backgroundColor,card.backgroundColor,
      card.color,card.borderColor,card.borderRadius,read('.summary').color,read('.preview .text-codex-description').color,
      read('.preview button').color,read('body > .text-codex-description').color];
  });
  const baseline=await snapshot();
  for(const p of presets){
    const {muted,accent,menu,menuText,line}=p.colors;
    await apply(p,true);
    const values=await snapshot(),description=values[9];
    const ink='#'+description.match(/\d+/g).map(v=>Number(v).toString(16).padStart(2,'0')).join('');
    const ratio=hex=>(luminance(hex)+.05)/(luminance(menu)+.05);
    assert.ok(Math.max(ratio(ink),1/ratio(ink))>=4.5,p.name+' 预览摘要对比度');
    if(Math.max(ratio(muted),1/ratio(muted))>=4.5)assert.equal(description,rgb(muted),p.name);
    assert.deepEqual(values,[rgb(muted),rgb(accent),rgb(accent),rgb(accent),'rgba(0, 0, 0, 0)',rgb(menu),
      rgb(menuText),rgb(line),'12px',description,description,description,baseline.at(-1)],p.name);
    await bookmark.evaluate(el=>el.setAttribute('aria-pressed','true'));
    await checkBookmark(rgb(accent));
    await bookmark.evaluate(el=>el.setAttribute('aria-pressed','false'));
  }
  await wrapper.evaluate(el=>el.setAttribute('role','tooltip'));
  await apply({...presets[0],appearance:{menu:{radius:6}}},false);
  assert.equal(await card.evaluate(el=>getComputedStyle(el).borderRadius),'6px');
  const idle=rgb(presets[0].colors.muted);
  await checkBookmark(idle);
  await bookmark.hover();
  await checkBookmark(idle);
  await page.mouse.down();
  await checkBookmark(idle);
  await page.mouse.up();
  await bookmark.evaluate(el=>el.setAttribute('aria-pressed','true'));
  await checkBookmark(rgb(presets[0].colors.accent));
  await page.mouse.move(0,0);
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Tab');
  assert.equal(await bookmark.evaluate(el=>el.matches(':focus-visible')),true);
  await checkBookmark(rgb(presets[0].colors.accent),true);
  await bookmark.evaluate(el=>el.setAttribute('aria-pressed','false'));
  await checkBookmark(idle,true);
  await page.locator('nav button').first().focus();
  assert.equal(await color(page.locator('nav span').first()),rgb(presets[0].colors.accent));
  await page.locator('nav button').first().blur();
  await apply({partial:true,colors:{chat:'#112233'}},true);
  assert.deepEqual(await snapshot(),baseline);
  await skin.evaluate(el=>el.remove());
  assert.deepEqual(await snapshot(),baseline);
}

/** 使用空白文档测试 Markdown 和工具栏遮挡，无需工作室或原生服务。 */
export async function testLayout(page){
  await checkMessageNavigation(page);
  await checkSidebarUpdate(page);
  await checkMarkdown(page);
  await checkReplyLayout(page);
  await checkAdjacentBlocks(page);
  await checkFileIcons(page);
  await page.goto(previewUrl);
  await checkEmoji(page);
}

// 预览与常驻版本都要允许主题作者替换公共外观，含零值及简单的 CSS 类选择器。
async function checkComponentOverrides(page){
  const skin=await page.addStyleTag({content:'/* 主题覆盖测试 */'});
  const card=page.locator('[data-studio-changes]').first();
  await card.evaluate(el=>el.dataset.codexThemeChanges='');
  try{
    for(const panel of [false,true]){
      const item={...presets[3],appearance:{
        changes:{radius:0,borderColor:'#7a2345',borderWidth:3,cardLine:'#112233'},
        code:{radius:7},bubble:{radius:0},inline:{paddingX:8,borderVisible:false},
        input:{radius:6,borderWidth:0}
      },css:''};
      const apply=value=>skin.evaluate((el,css)=>el.textContent=css,stylesheet(value,{panel}));
      await apply(item);
      const actual=await page.evaluate(()=>{
        const read=q=>getComputedStyle(document.querySelector(q));
        const card=read('[data-studio-changes]'),input=read('.composer-surface-chrome'),inline=read('p code');
        return [card.borderRadius,card.boxShadow,read('.change-files').borderTopColor,read('[data-code-block]').borderRadius,
          read('[data-user-message-bubble]').borderRadius,inline.paddingLeft,inline.borderWidth,input.borderRadius,input.boxShadow];
      });
      assert.deepEqual(actual,['0px','rgb(122, 35, 69) 0px 0px 0px 3px','rgb(17, 34, 51)','7px','0px','8px','0px','6px','none']);
      await apply({...presets[3],css:'.resource-card{border:2px dashed #123456 !important;border-radius:6px !important}'});
      assert.deepEqual(await card.evaluate(el=>{
        const s=getComputedStyle(el);return [s.borderWidth,s.borderStyle,s.borderRadius];
      }),['2px','dashed','6px']);
    }
  }finally{
    await skin.evaluate(el=>el.remove());
    await card.evaluate(el=>delete el.dataset.codexThemeChanges);
  }
}

/** 验证真实预览页面的控件、文件行和各档视口。 */
export async function testPreview(page){
  await page.goto(previewUrl);
  await checkComponentOverrides(page);
  await checkCodeActions(page);
  await checkPreviewLayout(page);
}
