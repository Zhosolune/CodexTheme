import assert from 'node:assert/strict';
import {presets,stylesheet} from '../packages/theme-core/theme.mjs';
import {createTypography} from '../packages/theme-core/typography.mjs';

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
