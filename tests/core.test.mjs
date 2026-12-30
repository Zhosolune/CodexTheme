import test from 'node:test';
import assert from 'node:assert/strict';
import {keys,presets,styleParts,stylesheet,validate,luminance,checkCss,inlineBorderWidth} from '../packages/theme-core/theme.mjs';
import {createFileLabels} from '../packages/theme-core/file-labels.mjs';
import {layoutDefaults,layoutGroups} from '../packages/theme-core/reply-layout.mjs';
import {updateSheet} from '../apps/theme/src/sheet.mjs';
import {checkResidentCss} from './css-performance.mjs';
import {summarize} from './plan-replay.mjs';

test('清单计时按同轮配对，保留失败、缺失、平局和批大小差异',()=>{
  const input=[
    ['D',0,2,4],['C',1,5,1],['D',1,10,4],['C',2,1,1],['D',2,2,2],
    ['D',3,1,1,'超时'],['C',3,1,1]
  ].map(([group,round,ms,n,error])=>({name:'small',group,round,ms,n,error}));
  const s=summarize(input).small;
  assert.deepEqual([s.wins,s.pairs,s.missing,s.ties,s.failures,s.winRate],[1,2,18,1,1,0.5]);
  assert.deepEqual(s.D,{n:3,median:1000,p95:2500,max:2500});
});

const theme={colors:presets[0].colors,css:'.sidebar-item {color: pink}'};

test('Mermaid 节点底色兼顾流程图强调字和其他图表正文，保留局部主题边界',()=>{
  const ratio=(a,b)=>{
    const x=luminance(a)+.05,y=luminance(b)+.05;
    return Math.max(x,y)/Math.min(x,y);
  };
  const nodeColor=value=>stylesheet({...value,css:''},{panel:true}).match(/--mermaid-node-color:(#[\da-f]{6});/)?.[1];
  for(const preset of presets){
    const fill=nodeColor(preset);
    assert.ok(fill,preset.name);
    assert.ok(ratio(fill,preset.colors.accent)>=3,preset.name+' 流程图');
    assert.ok(ratio(fill,preset.colors.text)>=4.5,preset.name+' 其他图表');
  }
  assert.equal(nodeColor({partial:true,colors:{chat:'#112233'}}),undefined);
  assert.ok(ratio(nodeColor({partial:true,colors:{accent:'#386b4b'}}),'#386b4b')>=4.5);
  const mid=nodeColor({partial:true,colors:{accent:'#ffffff',text:'#000000'}});
  for(const ink of ['#ffffff','#000000'])assert.ok(ratio(mid,ink)>=4.5);
});

test('常驻面板单独编译结构选择器，独立预览和用户 CSS 保留原始语义',()=>{
  const custom='.project:has(svg){color:blue}';
  for(const preset of presets){
    const value={...preset,css:custom};
    const preview=stylesheet(value);
    const panel=stylesheet(value,{panel:true});
    assert.ok(panel.endsWith(custom));
    checkResidentCss(panel.slice(0,-custom.length));
    assert.doesNotMatch(preview,/data-codex-theme-/);
    assert.match(panel,/data-codex-theme-framed/);
    assert.match(panel,/data-codex-theme-roomy/);
    assert.match(panel,/data-codex-theme-chrome/);
    assert.match(preview,/@container \(min-width:560px\)/);
    assert.doesNotMatch(panel.slice(0,-custom.length),/:has\(\[data-app-shell-surface-backing|:has\(svg\)|:has\(> \.text-default|:has\(> \[data-studio-file-icon/);
  }
  assert.doesNotMatch(createFileLabels({panel:true}).css,/:has\(/);
});

test('常驻排版禁止相邻反查及未经评估的位置选择器，覆盖完整和局部主题',()=>{
  for(const selector of ['body:has(.new)','body:has(.composer-surface-chrome)','p:has(+ p)','li:nth-child(2)','div:nth-last-of-type(3)','p:empty',
    '[data-composer-surface-variant]:not([data-home-feed-composer] *):not(:has(.composer-surface-chrome))',
    '[data-markdown-table]:has(> [data-block-actions]):not(:has(th:nth-child(5)))','@container (min-width:560px)','table{container-type:inline-size}',
    'td:is(thead + tbody > tr:first-child > *)']){
    assert.throws(()=>checkResidentCss(selector+'{color:red}'),/新增高开销选择器/);
  }
  for(const [,,fields] of layoutGroups)for(const [key,[,value]] of Object.entries(fields)){
    checkResidentCss(stylesheet({partial:true,colors:{},css:'',layout:{[key]:value}},{panel:true}));
  }
});

test('回答排版可独立覆盖，完整预设采用推荐排版，空增量和旧包不产生额外字段',()=>{
  const empty={partial:true,colors:{},css:''};
  assert.deepEqual(validate({...empty,layout:{}}),empty);
  for(const preset of presets){
    const value={...preset,css:''};
    assert.equal(stylesheet(value),stylesheet({...value,layout:layoutDefaults}));
    assert.match(stylesheet(value),/list-style-type:disc/);
  }
  for(const [,,fields] of layoutGroups) for(const [key,[,value,min,max]] of Object.entries(fields)){
    const item={...empty,layout:{[key]:value}};
    assert.deepEqual(validate(item),item);
    assert.match(stylesheet(item),/data-markdown-text-style="assistant-message"/);
    for(const bad of [min-1,max+1,'1',NaN,Infinity,null,{}])
      assert.throws(()=>validate({...empty,layout:{[key]:bad}}));
  }
  for(const layout of [null,[],false,{missing:1},{markers:'url(x)'},{lineHeight:1.651},{quoteWidth:2.5},
    JSON.parse('{"__proto__":1}')]) assert.throws(()=>validate({...empty,layout}));
  const partial=stylesheet({...empty,layout:{paragraphGap:.8}});
  assert.match(partial,/margin-block-start:0.8em/);
  assert.doesNotMatch(partial,/list-style|line-height|font-size|blockquote|hr\b/);
  assert.doesNotMatch(stylesheet({...theme,layout:{markers:'native'}}),/list-style-type/);
  assert.ok(stylesheet({...theme,layout:{lineHeight:1.8}}).endsWith(theme.css));
});

test('各系列预设包含全部色值，输出的样式按分区独立',()=>{
  assert.equal(new Set(presets.map(p=>p.id)).size,23);
  assert.deepEqual(Object.values(Object.groupBy(presets,p=>p.family)).map(g=>g.length),[4,8,4,3,4]);
  assert.equal(presets.filter(p=>p.mode==='light').length,9);
  const meadow=presets.find(p=>p.name==='草墨石砚').colors;
  assert.deepEqual([meadow.chat,meadow.side,meadow.send,meadow.selected],['#fafbf9','#e9ede9','#386b4b','#d5e2d5']);
  for(const preset of presets){
    assert.equal(Object.keys(preset.colors).length,keys.length);
    const value=validate({...preset,css:''});
    assert.equal(value.finish,preset.finish);
    const css=stylesheet(value);
    assert.doesNotMatch(css,/undefined|NaN/);
    if(preset.family==='船板')assert.ok(css.includes('.hljs-keyword'));
    for(const k of keys) assert.ok(css.includes('--studio-'+k+':'+preset.colors[k]));
  }
  assert.equal(luminance('#000000'),0);
  assert.equal(luminance('#ffffff'),1);
  assert.ok(stylesheet(theme).endsWith(theme.css));
});

test('完整主题共用组件尺寸和边框，颜色来源与是否有预设质感无关',()=>{
  for(const panel of [true,false]){
    for(const p of [...presets,theme]){
      const {css,replyCss}=styleParts({...p,css:''},panel);
      for(const radius of [12,9,22,20])assert.ok(css.includes('border-radius:'+radius+'px'),p.name);
      assert.match(replyCss,/border-radius:4px/);
      assert.match(replyCss,/border-radius:12px/);
      assert.match(replyCss,/border-radius:13px/);
      const card=panel?'[class][data-codex-theme-changes]':'[class]:has(> [class~="group/turn-diff-header"])';
      assert.ok(replyCss.includes(':where('+card+'){border:1px solid '),p.name);
      assert.ok(!css.includes(card));
      assert.doesNotMatch(css+replyCss,/undefined|NaN/);
    }
  }
  assert.equal(inlineBorderWidth({}),1);
  assert.equal(inlineBorderWidth({},'meadow'),1);
  assert.equal(inlineBorderWidth({},{partial:true}),0);
  const {replyCss}=styleParts({...presets[3],css:''});
  assert.match(replyCss,/data-codex-theme-changes\]\)\{border:1px solid #dee4ed !important;box-shadow:none/);
  const changes={borderWidth:0,radius:0,cardLine:'#334455'};
  const modified=styleParts({...theme,appearance:{changes,code:{radius:7},inline:{borderVisible:false}}});
  assert.ok(!modified.replyCss.includes('border-radius:13px'));
  assert.match(modified.replyCss,/data-codex-theme-changes\]\{border-radius:0px/);
  assert.match(modified.replyCss,/border-top-color:#334455/);
  assert.match(modified.replyCss,/border-radius:7px/);
  assert.match(modified.replyCss,/border:0px solid/);
  assert.equal(modified.customCss,theme.css);
  for(const finish of [undefined,'meadow']){
    assert.equal(stylesheet({partial:true,finish,colors:{},css:''}),'');
  }
});

test('草墨石砚保留独立质感，区域覆盖优先，切换其他配色不残留',()=>{
  const preset=presets.find(p=>p.name==='草墨石砚');
  const stored=validate(JSON.parse(JSON.stringify({...preset,css:''})));
  assert.equal(stored.finish,'meadow');
  assert.equal(stored.colors.bubble,'#ffffff');
  assert.ok(!Object.hasOwn(stored.colors,'header'));
  const css=stylesheet(stored);
  assert.ok(css.includes('color-mix(in srgb, #141614 6.5%, #ffffff)'));
  assert.ok(css.includes('1px solid color-mix(in srgb, #d6ddd6 75%, transparent)'));
  assert.ok(css.includes('0 0 0 3px rgba(128, 199, 118, 0.20)'));
  assert.ok(css.includes('#2d593d'));
  const custom=stylesheet({...stored,appearance:{inline:{borderWidth:2,opacity:70}}});
  assert.ok(custom.includes('2px solid color-mix(in srgb, #d6ddd6 75%, transparent)'));
  assert.ok(custom.includes('color-mix(in srgb, color-mix(in srgb, #141614 6.5%, #ffffff) 70%, transparent)'));
  assert.ok(!stylesheet({...stored,appearance:{input:{borderEnabled:true,borderColor:'#994466'}}}).includes('rgba(128, 199, 118, 0.20)'));
  assert.ok(!stylesheet({...presets[0],css:''}).includes('rgba(128, 199, 118, 0.20)'));
});

test('增量主题只输出已编辑的颜色和属性，清空时不注入样式',()=>{
  const empty={partial:true,colors:{},css:''};
  assert.equal(stylesheet(empty),'');
  assert.equal(stylesheet({...empty,css:theme.css}),theme.css);
  assert.equal(stylesheet({...empty,appearance:{bubble:{radius:0}}}),
    ':is([data-user-message-bubble],[data-studio-bubble]){border-radius:0px !important;}\n');
  for(const key of keys){
    const one={...empty,colors:{[key]:'#2176ab'}};
    assert.deepEqual(validate(one),one);
    const css=stylesheet(one);
    assert.deepEqual(css.match(/--studio-[a-zA-Z]+:/g),['--studio-'+key+':']);
    assert.doesNotMatch(css,/undefined|NaN|color-scheme:|font-size:|border-radius:/);
    assert.ok(css.match(/#2176ab/g).length>=2);
  }
  const numbers=stylesheet({...empty,appearance:{input:{radius:7,size:13},chat:{radius:17}}});
  assert.doesNotMatch(numbers,/background|color:|line-height|--studio-/);
  assert.match(numbers,/border-top-left-radius:17px/);
  const opacity=stylesheet({...empty,appearance:{bubble:{opacity:60},input:{glowEnabled:true}}});
  assert.match(opacity,/color-mix\(in srgb, var\(--user-message-background-color/);
  assert.doesNotMatch(opacity,/#|undefined|NaN|inset/);
  for(const colors of [null,[],{nope:'#112233'},{text:'red'}]) assert.throws(()=>validate({...empty,colors}));
  assert.throws(()=>validate({...empty,partial:'true'}));
});

test('旧版 15 色主题补齐独立分区，已指定的颜色不会被覆盖',()=>{
  const colors=Object.fromEntries(Object.entries(theme.colors).slice(0,15));
  const migrated=validate({colors,css:theme.css});
  assert.deepEqual(migrated,theme);
  migrated.colors.input='#432165';
  migrated.colors.chat='#876543';
  assert.equal(validate(migrated).colors.send,colors.accent);
  assert.equal(validate(migrated).colors.menu,colors.input);
  assert.equal(validate(migrated).colors.chat,'#876543');
  assert.throws(()=>validate({...theme,colors:{...colors,send:'red'}}));
});

test('旧版标题样式合入内容区，正文优先，保留仅修改标题的增量主题',()=>{
  const old={partial:true,colors:{header:'#333333',headerText:'#abcdef'},appearance:{header:{size:13}},css:''};
  assert.deepEqual(validate(old),{partial:true,colors:{chat:'#333333',text:'#abcdef'},appearance:{chat:{size:13}},css:''});
  const merged=validate({...old,colors:{...old.colors,chat:'#112233'},appearance:{...old.appearance,chat:{size:16}}});
  assert.deepEqual(merged.colors,{chat:'#112233',text:'#abcdef'});
  assert.deepEqual(merged.appearance,{chat:{size:16}});
  const css=stylesheet(merged);
  assert.match(css,/data-app-shell-main-titlebar.*background-color:#112233/);
  assert.match(css,/data-app-shell-main-titlebar.*font-size:16px/);
  assert.doesNotMatch(css,/--studio-header/);
});

test('区域样式保留零值，旧主题与空设置等价，并拒绝越界值或字体注入',()=>{
  const appearance={bubble:{opacity:0,radius:0,font:'SimSun',size:18},code:{size:10},send:{radius:48}};
  assert.deepEqual(validate({...theme,appearance}),{...theme,appearance});
  assert.deepEqual(validate({...theme,appearance:{input:{}}}),theme);
  assert.equal(stylesheet({...theme,appearance:{}}),stylesheet(theme));
  const css=stylesheet({...theme,appearance});
  assert.match(css,/rgb\(49 67 99 \/ 0%\)/);
  assert.match(css,/border-radius:0px/);
  assert.ok(css.endsWith(theme.css));
  for(const bad of [null,[],{sidebar:{}},{send:{font:'Arial'}},{input:null},{project:{opacity:-1}},
    {code:{size:33}},{side:{size:9}},{input:{radius:49}},{header:{opacity:101}},{chat:{size:'15'}},
    {input:{size:15.5}},{menu:{font:'Arial";background:url(x)'}},{thread:{extra:1}}]){
    assert.throws(()=>validate({...theme,appearance:bad}));
  }
});

test('文字格式和边框辉光保留零值、限制作用区域，拒绝非法导入',()=>{
  const appearance={
    inline:{background:'#443322',opacity:0,weight:'600',font:'Consolas',size:18},
    link:{color:'#1122aa',hoverColor:'#bbccff',decoration:'underline'},
    input:{borderWidth:0,glowColor:'#123456',glowOpacity:0,glowMode:'interactive'}
  };
  assert.deepEqual(validate({...theme,appearance}).appearance,appearance);
  const css=stylesheet({...theme,appearance});
  assert.ok(css.includes('rgb(68 51 34 / 0%)'));
  assert.ok(css.includes('0 0 12px rgb(18 52 86 / 0%)'));
  assert.ok(css.includes('box-shadow:none !important'));
  for(const bad of [{inline:{weight:600}},{quote:{glow:1}},{heading:{hoverColor:'#ffffff'}},
    {chat:{decoration:'none'}},{link:{decoration:'inherit'}},{strong:{color:'#123456;'}},
    {input:{glowColor:'red'}},{code:{glow:37}},{side:{borderWidth:9}},{menu:{glowOpacity:-1}},
    {send:{glowMode:'__proto__'}},{link:{weight:'constructor'}}]){
    assert.throws(()=>validate({...theme,appearance:bad}));
  }
});

test('边框和辉光开关互相独立，关闭时保留参数并恢复原有样式',()=>{
  const input={borderColor:'#123456',borderWidth:3,glowColor:'#abcdef',glow:17,glowOpacity:64,glowMode:'interactive'};
  const make=fields=>({...theme,appearance:{input:fields}});
  const css=fields=>stylesheet(make(fields));
  const off={...input,borderEnabled:false,glowEnabled:false};
  assert.deepEqual(validate(make(off)).appearance.input,off);
  assert.equal(css(off),stylesheet(theme));
  assert.equal(css({...input,borderEnabled:true,glowEnabled:true}),css(input));
  assert.equal(css({...input,borderEnabled:false}),css({glowColor:'#abcdef',glow:17,glowOpacity:64,glowMode:'interactive'}));
  assert.equal(css({...input,glowEnabled:false}),css({borderColor:'#123456',borderWidth:3}));
  assert.equal(css({glowMode:'interactive'}),stylesheet(theme));
  assert.equal(css({borderEnabled:true}),css({borderWidth:1}));
  assert.equal(css({glowEnabled:true}),css({glow:12,glowOpacity:55}));
  for(const appearance of [{input:{borderEnabled:1}},{input:{glowEnabled:'false'}},
    {inline:{borderEnabled:true}},{link:{glowEnabled:true}}]){
    assert.throws(()=>validate({...theme,appearance}));
  }
});

test('仅聚焦辉光使用组件内焦点，不响应单独悬停',()=>{
  const input={glowEnabled:true,glowMode:'focus'};
  const value={partial:true,colors:{},css:'',appearance:{input}};
  assert.deepEqual(validate(value),value);
  const css=stylesheet(value);
  assert.match(css,/:focus-within\{box-shadow:/);
  assert.doesNotMatch(css,/:hover/);
  assert.equal(stylesheet({...value,appearance:{input:{...input,glowEnabled:false}}}),'');
});

test('行内代码支持独立内边距和隐藏状态，旧数据与其他分区保持不变',()=>{
  const make=inline=>({...theme,appearance:{inline}});
  const inline={paddingX:0,paddingY:12,background:'#234567',borderColor:'#654321',borderWidth:3};
  const css=stylesheet(make(inline));
  assert.ok(css.includes('padding-inline:0px'));
  assert.ok(css.includes('padding-block:12px'));
  assert.ok(css.includes('border:3px solid #654321'));
  const hidden=make({...inline,backgroundVisible:false,borderVisible:false});
  assert.deepEqual(validate(hidden),hidden);
  assert.ok(stylesheet(hidden).includes('border:0px solid #654321'));
  assert.ok(!stylesheet(hidden).includes('rgb(35 69 103'));
  assert.ok(stylesheet(make({borderVisible:true})).includes('border:1px solid color-mix(in srgb, '+theme.colors.line));
  assert.ok(!stylesheet({...make({color:'#abcdef'}),partial:true,colors:{}}).includes('box-decoration-break'));
  for(const invalid of [{paddingX:-1},{paddingX:25},{paddingY:13},{paddingY:1.5},
    {borderVisible:'false'},{backgroundVisible:1},{borderColor:'red'},{glow:2},{borderWidth:9}]){
    assert.throws(()=>validate(make(invalid)));
  }
  for(const appearance of [{input:{paddingX:1}},{strong:{borderWidth:1}},{chat:{borderVisible:false}},
    {link:{backgroundVisible:true}}]) assert.throws(()=>validate({...theme,appearance}));
});

test('表格样式限定在 Markdown 表格，校验独立配色、字重、网格和内边距',()=>{
  const table={tableHeader:'#113355',tableHeaderText:'#eeeeee',tableBg:'#112233',tableText:'#ffffff',
    weight:'500',borderWidth:0,borderColor:'#aabbcc',paddingX:0,paddingY:12,opacity:70,radius:8};
  const value={partial:true,colors:{},appearance:{table},css:''};
  assert.deepEqual(validate(value).appearance.table,table);
  const css=stylesheet(value);
  assert.match(css,/\[data-markdown-table\] table/);
  assert.match(css,/\[data-markdown-table\] \+ :is\(p,ul,ol\)\{margin-block-start:1em/);
  assert.match(css,/rgb\(17 51 85 \/ 70%\)/);
  assert.ok(css.includes('padding:12px 0px')&&css.includes('border:0px solid #aabbcc'));
  assert.ok(!css.includes('[data-code-block]'));
  for(const preset of presets) assert.ok(stylesheet({...preset,css:''}).includes('[data-markdown-table]'));
  for(const appearance of [{table:{weight:'900'}},{table:{tableBg:'red'}},{table:{paddingX:25}},
    {table:{glowEnabled:true}},{table:{borderEnabled:true}},{inline:{tableHeader:'#ffffff'}}]){
    assert.throws(()=>validate({...value,appearance}));
  }
});

test('Symbols 文件名、复合后缀、语言和目录映射均可离线解析',()=>{
  const {iconFor}=createFileLabels();
  for(const [name,id] of Object.entries({
    'README.MD':'markdown','openai.yaml':'yaml','package.json':'node','foo.MJS':'js',
    'index.d.ts':'ts-types','lib.actions.ts':'redux-actions','.gitignore':'git',
    'main.rs':'rust','index.vue':'vue','base.less':'brackets-sky','test.jsonc':'brackets-yellow',
    'view.tsx':'react-ts','Dockerfile':'docker','unknown.ext':'document','constructor':'document'
  }))assert.equal(iconFor(name),id,name);
  assert.equal(iconFor('src',true),'folder-orange-code');
  assert.equal(iconFor('unknown',true),'folder');
});

test('绝对目录只使用文件自身或所属项目的信息',()=>{
  const {resolvePath}=createFileLabels();
  assert.equal(resolvePath('a.rs','src/','C:\\work\\demo').path,'C:\\work\\demo\\src\\a.rs');
  assert.equal(resolvePath('a.rs','src/','C:\\work','D:\\other\\src\\a.rs').directory,'D:\\other\\src');
  assert.equal(resolvePath('a.rs','src/','C:\\work','D:\\other\\b.rs').directory,'C:\\work\\src');
  assert.equal(resolvePath('a.rs','..\\src','\\\\server\\repo\\tools').directory,'\\\\server\\repo\\src');
  assert.equal(resolvePath('a.rs','/opt/project/src/').directory,'/opt/project/src');
  assert.equal(resolvePath('a.rs','','/').path,'/a.rs');
  assert.equal(resolvePath('a.rs','src/'),null);
  assert.equal(resolvePath('a.rs','…/src/','C:\\work'),null);
  assert.equal(resolvePath('a.rs','../../','C:\\work'),null);
});

test('变更列表只淡化默认文件名，保留目录层次和主题显式配色',()=>{
  for(const panel of [false,true]){
    const rows=changes=>stylesheet({...theme,appearance:{changes}},{panel}).split('\n')
      .filter(line=>line.includes('turn-diff-file-row')&&line.includes('color:')).join('\n');
    const defaults=rows({});
    assert.match(defaults,/> \.text-default\{color:color-mix\(in srgb, currentColor 80%, transparent\)/);
    assert.match(defaults,/> \.text-codex-description\{.*currentColor 60%, transparent/);
    const custom=rows({cardFile:'#456789'});
    assert.doesNotMatch(custom,/currentColor 80%/);
    assert.match(custom,/color:#456789/);
  }
});

test('文件变更摘要只保存显式设置，限制颜色字段和卡片作用域',()=>{
  const appearance={changes:{cardBg:'#112233',cardAdded:'#42aa73',cardDeleted:'#cf536a',opacity:65,radius:10}};
  assert.deepEqual(validate({...theme,appearance}).appearance,appearance);
  assert.ok(!stylesheet({...theme,partial:true,colors:{}}).includes('turn-diff-header'));
  const css=stylesheet({...theme,appearance});
  assert.ok(css.includes('rgb(17 34 51 / 65%)'));
  for(const line of css.split('\n').filter(s=>s.includes('text-codex-git-'))){
    assert.ok(line.includes('turn-diff-header'));
  }
  for(const invalid of [{changes:{cardAdded:'red'}},{changes:{cardBg:'#ffffff;'}},
    {code:{cardAdded:'#112233'}},{changes:{paddingX:1}},{changes:{cardPath:null}}]){
    assert.throws(()=>validate({...theme,appearance:invalid}));
  }
});

test('拒绝缺失、异常色值及外部资源',()=>{
  assert.throws(()=>validate({}));
  assert.throws(()=>validate({...theme,colors:{...theme.colors,side:'#fff;}'}}));
  for(const css of ['@import "x";','a{background:Url(x)}','a{background:image-set("x" 1x)}','a{background:u/**/rl(x)}','a{color:red','a{background:u\\72l(x)}','x'.repeat(20001)])
    assert.throws(()=>validate({...theme,css}));
});

test('心跳续期，异常断开后仅移除工作室样式',t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  const original={};
  globalThis.document={adoptedStyleSheets:[original],querySelector:()=>true};
  globalThis.window={};
  globalThis.CSSStyleSheet=class {replaceSync(){}};
  try{
    updateSheet('a{}');
    t.mock.timers.tick(16000);
    updateSheet('a{}');
    t.mock.timers.tick(5000);
    assert.equal(document.adoptedStyleSheets.length,2);
    updateSheet('b{}');
    t.mock.timers.tick(16000);
    assert.equal(document.adoptedStyleSheets[1].source,'b{}');
    t.mock.timers.tick(4000);
    assert.deepEqual(document.adoptedStyleSheets,[original]);
  }finally{
    delete globalThis.document;delete globalThis.window;delete globalThis.CSSStyleSheet;
  }
});

test('重复应用不叠加，恢复保留原有和之后新增的样式表',()=>{
  const old={},added={};
  globalThis.document={adoptedStyleSheets:[old],querySelector:()=>true};
  globalThis.window={};
  globalThis.CSSStyleSheet=class {replaceSync(value){this.value=value}};
  try {
    updateSheet('a{}');
    const sheet=document.adoptedStyleSheets[1];
    updateSheet('a{}');
    assert.equal(document.adoptedStyleSheets[1],sheet);
    document.adoptedStyleSheets.push(added);
    updateSheet('b{}');
    assert.equal(document.adoptedStyleSheets.length,3);
    updateSheet(null);
    updateSheet(null);
    assert.deepEqual(document.adoptedStyleSheets,[old,added]);
  } finally {
    delete globalThis.document;delete globalThis.window;delete globalThis.CSSStyleSheet;
  }
});

test('CSS 错误定位到原始行列，允许注释、字符串和嵌套选择器',()=>{
  checkCss('/* 一行 */\n.a { content:";{}"; color:var(--a, rgb(1, 2, 3)); &:hover{color:red} }');
  checkCss('.a[data-label="a:b"] { --demo: "a;b"; }');
  assert.throws(()=>checkCss('a {content:"/*";background:url(x);/* 注释 */}'),/本地 CSS/);
  for(const [css,where] of [
    ['.a {\n  color red;\n}',/第 2 行，第 3 列/],
    ['.a {\n  color:;\n}',/缺少属性值/],
    ['.a {\n  color: rgb(1,2;\n}',/括号/],
    ['a{content:"test}',/引号/],['a{}\n/* unfinished',/第 2 行，第 1 列/],
    ['/* 注释 */\n.a { background: url(x) }',/第 2 行/],['a{color:red}}',/多余/]
  ]) assert.throws(()=>checkCss(css),e=>Number.isInteger(e.offset)&&where.test(e.message));
});

test('只读诊断不替换样式，第二个管理器不能覆盖或移除已有主题',()=>{
  globalThis.document={adoptedStyleSheets:[],querySelector:s=>s.includes('#root')};
  globalThis.window={};
  globalThis.CSSStyleSheet=class {replaceSync(){}};
  try{
    updateSheet('a{}','first');
    const sheet=document.adoptedStyleSheets[0];
    assert.deepEqual(updateSheet(undefined,'second'),{ready:true,login:false,active:true,occupied:true});
    assert.deepEqual(updateSheet('b{}','second'),{occupied:true});
    assert.deepEqual(updateSheet(null,'second'),{occupied:true});
    assert.equal(document.adoptedStyleSheets[0],sheet);
    assert.equal(updateSheet('b{}','first','x{bad}',checkCss).invalid.includes('冒号'),true);
    assert.equal(document.adoptedStyleSheets[0],sheet);
  }finally{
    updateSheet(null,'first');
    delete globalThis.document;delete globalThis.window;delete globalThis.CSSStyleSheet;
  }
});
