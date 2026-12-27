import assert from 'node:assert/strict';
import {presets,stylesheet} from '../packages/theme-core/theme.mjs';
import {createTypography} from '../packages/theme-core/typography.mjs';
import {createFileLabels} from '../packages/theme-core/file-labels.mjs';
import {createReplyTracker} from '../apps/theme/src/replies.mjs';
import {watchStructure} from '../apps/theme/src/structure.mjs';

/** 用显式彩色变体作像素基准，同时核对普通符号、中英文与显式文本变体的排版。 */
export async function checkEmoji(page){
  const css=createTypography().fontCss({ui:'google',body:'serif',code:'slab'},'meadow');
  await page.setContent(`<style>
    @font-face{font-family:"Studio Sarasa Slab";src:url("../../assets/fonts/SarasaMonoSlabSC-Regular.ttf")}
    body{margin:0;color:black;background:white;font-size:24px;line-height:48px}
    ${css}
  </style>
  <article data-markdown-text-style="assistant-message"><span>✅ ❌ ❎</span>
    中文 Aa09 ✓ × → ★ ☑ ✔ © ™ ❤ ✔\uFE0F ✔\uFE0E</article>
  <div data-composer-input><div class="ProseMirror"><span>✅ ❌ ❎</span> 输入 abc 123</div></div>`);
  await page.evaluate(async()=>{
    await document.fonts.load('24px "Studio Sarasa Slab"');
    await document.fonts.ready;
  });
  const capture=()=>page.screenshot({clip:{x:0,y:0,width:800,height:96}});
  const actual=await capture();
  // 同一位置只改变表情呈现方式，避免不同机器的字体版本和像素取整差异。
  await page.evaluate(()=>{
    for(const el of document.querySelectorAll('article,.ProseMirror'))
      el.style.setProperty('font-variant-emoji','normal','important');
  });
  const original=await capture();
  await page.evaluate(()=>{
    for(const span of document.querySelectorAll('span'))span.textContent='✅\uFE0F ❌\uFE0F ❎\uFE0F';
  });
  const expected=await capture();
  assert.ok(!original.equals(expected),'更纱 Slab 未复现单色表情');
  assert.ok(actual.equals(expected),'默认表情应与显式彩色变体一致，其他字形与排版应保持不变');
}

/** 对照独立 SVG、变更列表和两种原生图标坐标系的实际渲染像素。 */
export async function checkFileIcons(page){
  await page.setContent(`<style>
    body{margin:0;color:#386b4b;background:white}
    button{padding:0;border:0;background:white;color:inherit}
    svg,img{display:block;width:16px;height:16px}
    main{display:flex;align-items:flex-start}
    section{zoom:2;width:180px;font:14px/24px Georgia}
    section button{display:flex;font:14px/24px Consolas}
    section svg{display:inline-block}
    section [data-file-reference] svg{margin-right:7px}
  </style><main></main><section></section>`);
  await page.evaluate(`(()=>{
    const create=${createFileLabels};
    const labels=create({panel:true}),preview=create();
    const sheet=new CSSStyleSheet();
    sheet.replaceSync(labels.css);
    document.adoptedStyleSheets=[sheet];
    const main=document.querySelector('main');
    for(const name of ['example.mjs','README.md','code.rs','a.png','demo.bin','openai.yaml','a.go','a.vue']){
      const column=document.createElement('div');
      for(const source of [preview,labels]){
        const row=document.createElement('div');
        row.className='group/turn-diff-file-row';
        row.innerHTML='<button><span><span class="text-default">'+name+'</span></span></button>';
        source.sync(document,'',[row]);
        column.append(row.querySelector('svg'));
      }
      for(const size of [16,10]){
        const link=document.createElement('span');
        link.dataset.fileReference='true';
        link.dataset.promptLinkHref='/src/'+name;
        link.innerHTML='<svg viewBox="0 0 '+size+' '+size+'" data-user-message-file-icon="workspace"><path d="M0 0h10v10H0z"/></svg>';
        labels.reference(link.firstChild,true);
        column.append(link.firstChild);
      }
      // 对照原生 img 的矢量栅格化结果，避免嵌套坐标系重复缩小、裁切或受宿主描边影响。
      const original=new Image();
      original.src=column.querySelector('image').getAttribute('href');
      column.append(original);
      main.append(column);
    }
    const list=document.querySelector('section');
    for(const name of ['Cargo.toml','tests.rs','README.md','CodexTheme.txt','run.sh']){
      const row=document.createElement('div');
      row.className='group/turn-diff-file-row';
      row.innerHTML='<button><span data-codex-theme-file-icon><span class="text-default">'+name+'</span></span></button>';
      list.append(row);
    }
    labels.sync(document);
    const link=document.createElement('span');
    link.dataset.fileReference='true';
    link.dataset.promptLinkHref='/src/service.rs:371';
    link.innerHTML='<span data-underline-on-hover><span><svg viewBox="0 0 16 16" data-user-message-file-icon="workspace"></svg></span><span>service.rs (line 371)</span></span>';
    labels.reference(link.querySelector('svg'),true);
    list.append(link);
  })()`);
  await page.evaluate(()=>Promise.all([...document.images].map(image=>image.decode())));
  const slice=y=>page.screenshot({clip:{x:0,y,width:128,height:16}});
  const original=await slice(64);
  for(const y of [0,16,32,48])assert.ok(original.equals(await slice(y)),'文件图标不一致，位置 '+y);
  // 外框对齐时字形仍可能偏移。用两倍缩放下的可见像素核对图标列和文字中线。
  const list=page.locator('section');
  const pixels=await list.screenshot();
  const offsets=await list.evaluate(async(root,src)=>{
    const image=new Image();
    image.src=src;
    await image.decode();
    const canvas=document.createElement('canvas');
    canvas.width=image.width;
    canvas.height=image.height;
    const ctx=canvas.getContext('2d');
    ctx.drawImage(image,0,0);
    const height=image.height/root.childElementCount;
    function center(x,y,width){
      const {data}=ctx.getImageData(x,y,width,height);
      let left=width,right=-1,top=height,bottom=-1;
      for(let i=0;i<data.length;i+=4){
        if(Math.min(data[i],data[i+1],data[i+2])>205)continue;
        const col=i/4%width,row=Math.floor(i/4/width);
        left=Math.min(left,col);right=Math.max(right,col);
        top=Math.min(top,row);bottom=Math.max(bottom,row);
      }
      if(right<0)throw Error('缺少可见图标或文字');
      return [(left+right+1)/2,(top+bottom+1)/2,right-left+1,bottom-top+1];
    }
    return [...root.children].map((row,i)=>{
      const {width,top}=row.querySelector('svg').getBoundingClientRect();
      const [x,y,w,h]=center(0,i*height,width);
      const [,textY]=center(width,i*height,image.width-width);
      const iconY=top-root.getBoundingClientRect().top-i*height+width/2;
      return {name:row.textContent,dx:x-width/2,dy:y-iconY,text:y-textY,width,w,h};
    });
  },'data:image/png;base64,'+pixels.toString('base64'));
  for(const {name,dx,dy,text,width,w,h} of offsets){
    assert.equal(width,32,name+' 应保留 16px 占位');
    // 原版 Markdown 轮廓占 24 单位视窗中的 18 × 7.71，允许一像素取整差异。
    if(name==='README.md')assert.ok(Math.abs(w-24)<=1&&Math.abs(h-10)<=1,'Markdown 比例 '+[w,h]);
    assert.ok(Math.abs(dx)<=1&&Math.abs(dy)<=1.5,name+' 图标偏移 '+[dx,dy]);
    assert.ok(Math.abs(text)<=3,name+' 图标与文字中线偏差 '+text);
  }
}

/** 用独立预览作参照，比较局部更新后的几何、外边距及选择器权重。 */
export async function checkAdjacentBlocks(page){
  await page.setContent(`<style>
    article,section{display:flex;flex-direction:column}p,ul,ol{margin:11px 0 17px}
  </style><article data-markdown-text-style="assistant-message">
    <p>介绍</p> <!-- 间隔 --> <p>说明</p><ol><li><p>列表内</p><p>说明</p></li></ol>
    <p>引用</p><blockquote>引用内容</blockquote><p>代码</p><div class="CodeViewport-demo">代码</div>
    <p>分隔线</p><hr><p>表格</p><div data-markdown-table>表格</div>
    <ul><li>项</li></ul><div data-markdown-table>表格</div>
    <pre><p>代码区域</p><p>不改变间距</p></pre><section></section>
  </article><article data-markdown-text-style="user-message"><p>用户</p><p>文本</p></article>`);
  const cleanup=await page.evaluateHandle('('+watchStructure+')(undefined,('+createReplyTracker+')())');
  const value={...presets.find(p=>p.id==='4'),css:''};
  const cases=[value,...['paragraphGap','listGap','quoteGap','codeGap','dividerGap','tableGap'].map(key=>
    ({partial:true,colors:{},layout:{[key]:0},css:''}))];
  const styles=cases.map(t=>[stylesheet(t),stylesheet(t,{panel:true})]);
  const checks=await page.evaluate(async styles=>{
    const sheet=new CSSStyleSheet();
    document.adoptedStyleSheets=[sheet];
    const reply=document.querySelector('article'),other=reply.nextElementSibling,tail=reply.querySelector('section');
    const result=[];
    function render(css){
      sheet.replaceSync(css);
      return JSON.stringify([...document.querySelectorAll('article,article *')].map(el=>{
        const r=el.getBoundingClientRect(),s=getComputedStyle(el);
        return [r.x,r.y,r.width,r.height,s.marginBlockStart,s.marginBlockEnd,s.listStyleType];
      }));
    }
    async function compare(label,all=false){
      await Promise.resolve();
      for(const [reference,tracked] of all?styles:styles.slice(0,1)){
        if(render(reference)!==render(tracked))result.push(label);
      }
    }
    await compare('初始排版',true);
    tail.innerHTML='<p>流式段落</p> <!-- 占位 --> <div>待定</div>';
    await compare('新增段落');
    const block=tail.lastElementChild;
    block.className='CodeViewport-late';
    await compare('复用为代码块');
    block.removeAttribute('class');
    block.setAttribute('data-markdown-table','');
    await compare('复用为表格');
    block.removeAttribute('data-markdown-table');
    block.setAttribute('data-code-block','');
    await compare('切换代码属性');
    block.before(document.createElement('ul'));
    await compare('插入列表',true);
    tail.querySelector('ul').remove();
    block.remove();
    await compare('移除尾部');
    const moved=reply.firstElementChild;
    other.append(moved);
    await compare('跨消息移动');
    if(moved.hasAttribute('data-codex-theme-next'))result.push('移动后标记残留');
    other.dataset.markdownTextStyle='assistant-message';
    await compare('转为助手消息');
    other.dataset.markdownTextStyle='user-message';
    await compare('转回用户消息');
    reply.remove();
    await Promise.resolve();
    if(reply.querySelector('[data-codex-theme-next]'))result.push('卸载后标记残留');
    document.body.prepend(reply);
    await compare('重新挂载');
    document.adoptedStyleSheets=[];
    return result;
  },styles);
  await cleanup.evaluate(fn=>fn());
  assert.deepEqual(checks,[]);
  assert.equal(await page.locator('[data-codex-theme-next]').count(),0);
  await checkTableGrid(page);
}

// 表头后的首行和同一表体的后续行才有上边框。相同权重的自定义规则仍可覆盖。
async function checkTableGrid(page){
  await page.setContent(`<div data-markdown-table><table>
    <thead><tr><th>表头</th></tr></thead>
    <tbody><tr><td>甲</td></tr><tr><th>乙</th></tr></tbody>
    <tbody><tr><td>丙</td></tr><tr><td>丁</td></tr></tbody>
    </table></div>`);
  const theme={partial:true,colors:{},appearance:{table:{borderWidth:2}},css:''};
  const custom='[data-markdown-table] table > tbody > tr > td:is(tbody tr:first-child > td){border-top:3px solid red !important}';
  const result=await page.evaluate(([base,override])=>{
    const sheet=new CSSStyleSheet();
    document.adoptedStyleSheets=[sheet];
    const borders=()=>[...document.querySelectorAll('tbody tr > *')].map(el=>getComputedStyle(el).borderTopWidth);
    sheet.replaceSync(base);
    const original=borders();
    sheet.replaceSync(override);
    const replaced=borders();
    sheet.replaceSync(base);
    document.querySelector('thead').remove();
    const noHead=borders();
    document.adoptedStyleSheets=[];
    return [original,replaced,noHead];
  },[stylesheet(theme,{panel:true}),stylesheet({...theme,css:custom},{panel:true})]);
  assert.deepEqual(result,[['2px','2px','0px','2px'],['3px','2px','3px','2px'],['0px','2px','0px','2px']]);
}

/** 核对草墨石砚字体、数字字形和变更记录样式。 */
export async function checkMeadowFonts(page){
  const inspect=await page.locator('body').evaluate(root=>{
    const font=(selector,pseudo)=>{
      const style=getComputedStyle(root.querySelector(selector),pseudo);
      return [style.fontFamily.split(',')[0].replaceAll('"',''),Number(style.fontWeight),
        Number(style.fontVariationSettings.match(/"wdth" (\d+)/)?.[1]??0)];
    };
    return {
      title:font('header button'),sidebar:font('[data-app-action-sidebar-thread-row]'),
      user:font('[data-markdown-text-tone="user-message"]'),text:font('[data-markdown-text-style] p'),
      list:font('[data-markdown-text-style] ul li','::marker'),quote:font('blockquote'),
      heading:font('[data-markdown-text-style] h3'),strong:font('p strong'),
      inline:font('p code'),code:font('pre code'),input:font('.ProseMirror'),
      th:font('[data-markdown-table] th'),td:font('[data-markdown-table] td'),
      toolbar:font('[data-composer-trailing-controls] button:not(.bg-composer-primary)'),
      file:font('.change-files .text-default'),delta:font('.change-files .text-codex-git-added'),
      italic:getComputedStyle(root.querySelector('li em')).fontVariationSettings,
      inlineSize:getComputedStyle(root.querySelector('p code')).fontSize,
      titleSize:getComputedStyle(root.querySelector('[data-markdown-text-style] h3')).fontSize
    };
  });
  const google='Google Sans Flex',body=[google,400,100],bold=[google,600,100];
  for(const key of ['text','user','quote','list','td'])assert.deepEqual(inspect[key],body,key);
  for(const key of ['heading','strong','th'])assert.deepEqual(inspect[key],bold,key);
  assert.deepEqual(inspect.title,[google,400,92]);
  assert.deepEqual(inspect.sidebar,[google,450,92]);
  assert.deepEqual(inspect.toolbar,[google,500,92]);
  assert.deepEqual(inspect.input,['Sarasa Mono Slab SC',400,0]);
  assert.match(inspect.italic,/"slnt" -10/);
  assert.equal(inspect.inlineSize,'12.6px');
  assert.equal(inspect.titleSize,'14px');
  for(const key of ['code','inline'])assert.deepEqual(inspect[key],['Anthropic Mono',400,0],key);
  for(const key of ['file','delta'])assert.deepEqual(inspect[key],['Anthropic Mono',430,0],key);
}

// 同时测独立列表、混合层级、带包装的列表项和任务列表。外层的列表不参与回复内的计数。
export async function checkMarkdown(page){
  await page.setContent(`<style>
    article{font-size:16px;--markdown-space:4px}
    ul,ol{margin:0;padding-inline-start:26px}
    :is(ol,ul) ul{list-style-type:circle}
    :is(ol,ul) :is(ol,ul) ul{list-style-type:square}
    .TaskList-sample{list-style-type:none}
    blockquote::after{content:""}
    p{margin:8px 0 4px}
  </style>
  <ol><li><article data-markdown-text-style="assistant-message">
    <h1>排版</h1><p>说明</p><p>下一段</p>
    <ul><li>一级<ul><li>二级</li></ul></li></ul>
    <ol><li><div data-markdown-list-item-content><p>步骤</p>
      <ul><li>第一项</li><li>第二项<ul><li>细节<ul><li>提示</li></ul></li></ul></li></ul>
      <blockquote>提示</blockquote><div data-code-block><pre><code>1</code></pre></div>
      <p>结果</p></div></li></ol>
    <hr><ul class="TaskList-sample"><li><input type="checkbox">待办</li></ul>
  </article></li></ol>
  <div data-markdown-text-style="user-message"><ol><li><ul><li>用户</li></ul></li></ol></div>`);
  const value={...presets.find(p=>p.name==='草墨石砚'),css:''};
  const markers=()=>page.locator('ul').evaluateAll(nodes=>nodes.map(n=>getComputedStyle(n).listStyleType));
  const original=await markers();
  assert.equal(original[2],'square');
  const faces=createTypography();
  const fonts=faces.fontCss(faces.defaults(value),value.finish);
  const style=await page.addStyleTag({content:fonts+stylesheet(value)});
  assert.deepEqual(await markers(),['disc','circle','disc','circle','square','none','circle']);
  const metrics=()=>page.locator('article').evaluate(el=>{
    const style=sel=>getComputedStyle(el.querySelector(sel));
    const number=(sel,k)=>+parseFloat(style(sel)[k]).toFixed(2);
    return {
      line:number('p','lineHeight'),gap:number('p+p','marginBlockStart'),
      indent:number('ul','paddingInlineStart'),nested:number(':scope > ol ul','paddingInlineStart'),
      item:number('li+li','marginBlockStart'),quote:number('blockquote','borderInlineStartWidth'),
      before:number('h1','marginBlockStart'),after:number('h1','marginBlockEnd'),
      code:number('[data-code-block]','marginBlockStart'),hr:number('hr','marginBlockEnd'),
      afterLine:getComputedStyle(el.querySelector('blockquote'),'::after').content
    };
  });
  assert.deepEqual(await metrics(),{line:26.4,gap:13.6,indent:24,nested:28.8,item:5.6,quote:4,
    before:16,after:16,code:16,hr:32,afterLine:'none'});
  const modified={...value,appearance:{chat:{size:20}},layout:{lineHeight:1.75,paragraphGap:0,markers:'native',
    h1Gap:1.5,quoteWidth:2,codeGap:0,dividerGap:1}};
  await style.evaluate((el,css)=>el.textContent=css,fonts+stylesheet(modified));
  assert.deepEqual(await markers(),original);
  const actual=await metrics();
  assert.equal(actual.line,35);
  assert.equal(actual.gap,0);
  assert.equal(actual.before,30);
  assert.equal(actual.after,30);
  assert.equal(actual.quote,2);
  assert.equal(actual.code,0);
  assert.equal(actual.indent,30);
  assert.equal(actual.nested,36);
  assert.equal(actual.hr,20);
  assert.equal(await page.locator('[data-code-block] + p').evaluate(el=>getComputedStyle(el).marginTop),'0px');
  await style.evaluate(el=>el.remove());
  assert.deepEqual(await markers(),original);
}
