import {createTypography} from './typography.mjs';
import {validateLayout,layoutStyles} from './reply-layout.mjs';
const typefaces=createTypography();
import {chuanban,community} from './palettes.mjs';

// 每项按分区排列，预览与桌面端共用同一份配色。
export const groups = [
  ['侧边栏', {side:'背景', sideText:'文字', hover:'悬停', selected:'选中会话'}],
  ['对话区', {chat:'背景', text:'正文', bubble:'我的气泡', bubbleText:'气泡文字', code:'代码背景'}],
  ['输入框', {input:'背景', inputText:'输入文字', outline:'边框'}],
  ['通用', {accent:'强调色', muted:'辅助文字', line:'分隔线'}],
  ['侧栏细节', {sideIcon:'侧栏图标',focus:'侧栏焦点'}],
  ['输入与菜单', {toolbar:'工具栏文字',send:'发送按钮',menu:'菜单和弹窗',menuText:'菜单文字',scroll:'滚动条'}]
];
export const keys = groups.flatMap(([,items])=>Object.keys(items));
export const formats={
  inline:'行内代码',link:'超链接',strong:'粗体',emphasis:'斜体',heading:'标题',quote:'引用',list:'列表项',strike:'删除线'
};
// 摘要卡片颜色单独保存，未调整时沿用客户端的原生状态色。
export const changeColors={
  cardBg:['卡片背景','chat'],cardHeader:['标题背景','chat'],cardTitle:['标题文字','text'],
  cardFile:['文件名','text'],cardPath:['目录路径','muted'],cardAdded:['新增行数','#16a34a'],
  cardDeleted:['删除行数','#dc2626'],cardLine:['分隔线','line'],cardHover:['文件悬停','hover'],
  cardButton:['按钮背景','input'],cardButtonText:['按钮文字','inputText']
};
// 表格默认沿用主题的侧栏、对话和分隔线色，手动调整后独立保存。
export const tableColors={
  tableHeader:['表头背景','side'],tableHeaderText:['表头文字','sideText'],
  tableBg:['表格背景','chat'],tableText:['表格文字','text']
};
export const regions={
  side:'侧边栏',project:'项目行',thread:'会话行',chat:'对话区与回复',
  bubble:'用户气泡',code:'代码块',table:'表格',changes:'文件变更摘要',input:'输入框',toolbar:'输入工具栏',send:'发送按钮',menu:'菜单与弹窗',...formats
};
export const fonts=['Microsoft YaHei UI','Microsoft YaHei','DengXian','SimSun','SimHei','KaiTi','Segoe UI','Arial','Georgia','Consolas','Cascadia Mono'];
export const ranges={opacity:[0,100],radius:[0,48],size:[10,32],borderWidth:[0,8],glow:[0,36],glowOpacity:[0,100],paddingX:[0,24],paddingY:[0,12]};
export const choices={
  weight:{400:'常规',500:'中等',600:'半粗',700:'粗体',800:'特粗'},
  decoration:{none:'无',underline:'下划线','line-through':'删除线'},
  glowMode:{interactive:'悬停或聚焦时',focus:'仅聚焦时'}
};
export const effects=['borderEnabled','borderColor','borderWidth','glowEnabled','glowColor','glow','glowOpacity','glowMode'];

/** 旧主题按原有参数推断开关，单设显示时机不产生辉光。 */
export function effectState(fields){
  return {
    borderEnabled:fields.borderEnabled??(fields.borderColor!==undefined||fields.borderWidth!==undefined),
    glowEnabled:fields.glowEnabled??(fields.glow!==undefined||fields.glowColor!==undefined||fields.glowOpacity!==undefined)
  };
}

// 只保存显式覆盖项，缺省的字体、字号和圆角由客户端决定。
function validateAppearance(value){
  const record=v=>v && typeof v==='object' && !Array.isArray(v);
  if(!record(value)) throw Error('分区样式格式无效。');
  const result={};
  for(const [key,fields] of Object.entries(value)){
    if(!Object.hasOwn(regions,key)||!record(fields)) throw Error('无法识别样式分区。');
    const settings={};
    for(const [name,v] of Object.entries(fields)){
      if(key==='send' && (name==='font'||name==='size')) throw Error('发送按钮不支持字体或字号。');
      const format=Object.hasOwn(formats,key);
      const inline=key==='inline';
      const table=key==='table',tableColor=Object.hasOwn(tableColors,name);
      if(tableColor&&!table) throw Error('此分区不支持表格配色。');
      if(table&&!tableColor&&!['font','size','opacity','radius','borderColor','borderWidth','paddingX','paddingY','weight'].includes(name))
        throw Error('表格不支持该样式。');
      const cardColor=Object.hasOwn(changeColors,name);
      if(cardColor&&key!=='changes') throw Error('此分区不支持变更摘要配色。');
      if((format&&effects.includes(name)&&!(inline&&['borderColor','borderWidth'].includes(name)))||
        (!inline&&!table&&['paddingX','paddingY','borderVisible','backgroundVisible'].includes(name))||
        (!format&&!table&&['color','background','weight','decoration'].includes(name))||
        (name==='hoverColor'&&key!=='link')) throw Error('此分区不支持该样式。');
      if(['borderVisible','backgroundVisible','borderEnabled','glowEnabled'].includes(name)){
        if(typeof v!=='boolean') throw Error('显示选项必须为布尔值。');
      }else if(tableColor||cardColor||['color','background','hoverColor','borderColor','glowColor'].includes(name)){
        if(typeof v!=='string'||!/^#[a-f0-9]{6}$/i.test(v)) throw Error('请填写 # 加六位十六进制颜色。');
      }else if(Object.hasOwn(choices,name)){
        if(typeof v!=='string'||!Object.hasOwn(choices[name],v)) throw Error('样式选项无效。');
      }else if(name==='font'){
        if(!fonts.includes(v)) throw Error('请选择列表中的本机字体。');
      }else{
        if(!Object.hasOwn(ranges,name)) throw Error('无法识别分区样式。');
        const [min,max]=ranges[name];
        if(!Number.isInteger(v)||v<min||v>max) throw Error(regions[key]+'的样式数值超出范围。');
      }
      settings[name]=v;
    }
    if(Object.keys(settings).length) result[key]=settings;
  }
  return result;
}
// 旧主题和预设按原有分区补齐新增颜色，编辑后各自独立保存。
const defaults={sideIcon:'sideText',focus:'accent',toolbar:'inputText',send:'accent',menu:'input',menuText:'inputText',scroll:'muted'};
function complete(colors){
  const result={};
  for(const key of keys){
    const source=Object.hasOwn(colors,key)?key:(defaults[key]??key);
    result[key]=colors[source];
  }
  return result;
}
// 数字编号兼容早期主题及其字体偏好，新主题使用与展示顺序无关的固定标识。
const finishes=new Map();
function blend(ink,base,amount){
  const channel=(hex,i)=>parseInt(hex.slice(i,i+2),16);
  return '#'+[1,3,5].map(i=>Math.round(channel(ink,i)*amount+channel(base,i)*(1-amount)).toString(16).padStart(2,'0')).join('');
}
function solid(ink,base){
  return ink.length===9?blend(ink,base,parseInt(ink.slice(7),16)/255):ink;
}
function contrast(ink,bg){
  const a=luminance(ink)+.05,b=luminance(bg)+.05;
  return Math.max(a,b)/Math.min(a,b);
}
// 只有移植后对比不足的分区才调整字色，避免深底上的辅助文字和选中行难以辨认。
function readable(ink,...surfaces){
  const target=luminance(surfaces[0])>.179?'#000000':'#ffffff';
  for(let step=0;step<=20;step++){
    const color=blend(target,ink,step/20);
    if(surfaces.every(bg=>contrast(color,bg)>=4.5))return color;
  }
  return target;
}
// 流程图用强调色写字，时序图等还会在同一底色上使用正文色。优先保留主题色调。
function mermaidNodeColor({accent,chat,text}){
  const tint=blend(accent,chat??(luminance(accent)>.179?'#000000':'#ffffff'),.12);
  const fill=readable(tint,accent);
  if(!text||contrast(fill,text)>=4.5)return fill;
  // 中等亮度的强调色可能把底色推向正文色。黑白两种文字并存时还需考虑中灰。
  const score=bg=>Math.min(contrast(bg,accent),contrast(bg,text));
  return ['#ffffff','#000000','#757575'].reduce((best,bg)=>score(bg)>score(best)?bg:best);
}
function adapt(p){
  const boat=!!p.name;
  const finish=p.id==='4'?'meadow':p.id;
  const name=p.name??(p.short==='Main'||p.id==='tokyo-night-night'?p.family:p.family+' '+p.short);
  const sideText=readable(p.foreground,p.sidebar,p.hover,p.selected);
  const input=p.input??p.card;
  const colors={
    side:p.sidebar,sideText,hover:p.hover,selected:p.selected,chat:p.background,text:p.foreground,
    bubble:p.card,bubbleText:readable(p.foreground,p.card),code:p.code,input,
    inputText:p.codeForeground??readable(p.foreground,input),outline:p.outline,accent:p.primary,
    muted:p.syntax.punctuation??p.muted,line:solid(p.border,p.background),
    sideIcon:p.codeForeground??sideText,focus:p.primary,
    toolbar:p.id==='4'?'#454945':readable(p.foreground,input),send:p.send??p.primary,
    menu:p.card,menuText:readable(p.foreground,p.card),
    scroll:p.id==='4'?'#aeb7ae':blend(p.foreground,p.sidebar,.32)
  };
  finishes.set(finish,{...p,line:colors.line});
  return {id:p.id,name,short:p.short??name,family:boat?'船板':p.family,mode:p.mode,serif:!!p.serif,colors,finish};
}
export const presets = [
  ['夜航','161b26 c0cadd 242e40 324360 1e2431 e1e8f5 314363 edf4ff 151b26 272f3f e7edf8 45526c 8bb6ff 96a6bf 343f53'],
  ['薄荷','12221f c5ded4 213832 2c4c41 192c28 e1f3ed 2c5145 e5fff4 10221e 203b34 e3f8f1 406456 79e5ba 94b7aa 304c45'],
  ['暮紫','211e2e d2cce7 342f49 483e65 2a263a ede9ff 483b65 f5efff 1c1929 363047 f4ecff 564d71 c4a6ff afa5c9 433c58'],
  ['纸白','eceff4 384457 e0e5ed d4dff1 fafbfd 243044 e1edff 223f65 eff2f7 ffffff 223046 cbd3df 2563bb 62718a dee4ed'],
].map(([name,hex],index)=>({
  id:String(index),name,short:name,family:'工作室',mode:index===3?'light':'dark',
  colors:complete(Object.fromEntries(hex.split(' ').map((v,i)=>[keys[i],'#'+v])))
}));
presets.push(...[...chuanban,...community].map(adapt));

/** 校验显示名称，名称不参与本地存储路径。 */
export function themeName(value){
  const name=typeof value==='string'?value.trim().normalize('NFC'):'';
  if(!name||name.length>40||/[\u0000-\u001f\u007f]/.test(name))
    throw Error('主题名称需为 1 至 40 个字符，不可含控制字符。');
  return name;
}

/** 定位首个 CSS 错误，浏览器内再用原生解析器检查选择器及声明。 */
export function checkCss(css,stored=false){
  if(typeof css!=='string'||css.length>20000) throw Error('CSS 最多 20,000 字符。');
  if(!css.trim()) return;
  const fail=(offset,reason)=>{
    const lines=css.slice(0,offset).split('\n');
    const error=Error('CSS 第 '+lines.length+' 行，第 '+(lines.at(-1).length+1)+' 列 · '+reason);
    error.offset=offset;
    throw error;
  };
  // 保留注释所在位置，防止行列偏移。旧主题即便有语法错误也能载入编辑器修复。
  const comments=/"[^"\r\n]*"|'[^'\r\n]*'|\/\*[\s\S]*?\*\//g;
  const clean=css.replace(comments,m=>m.startsWith('/*')?' '.repeat(m.length):m);
  const blocked=/\\|@|(?:url|src|image-set|image|paint)\s*\(|<\/style/i;
  const unsafe=clean.search(blocked);
  if(unsafe!==-1||blocked.test(css.replace(comments,m=>m.startsWith('/*')?'':m)))
    fail(Math.max(unsafe,0),'仅支持本地 CSS 规则，禁止外部资源、反斜杠和 @ 规则。');
  if(stored) return;
  const native=typeof CSS!=='undefined'&&typeof CSSStyleSheet!=='undefined';
  const sheet=native?new CSSStyleSheet():null;
  const stack=[];
  let start=0,depth=0;
  for(let i=0;i<=css.length;i++){
    const ch=css[i];
    if(ch==='/'&&css[i+1]==='*'){
      const end=css.indexOf('*/',i+2);
      if(end<0) fail(i,'注释缺少结束符 */。');
      i=end+1;
      continue;
    }
    if(ch==='"'||ch==="'"){
      const end=css.indexOf(ch,i+1);
      if(end<0||/[\r\n]/.test(css.slice(i+1,end))) fail(i,'字符串缺少配对引号。');
      i=end;
      continue;
    }
    if(ch==='('||ch==='['){stack.push({ch,i});continue}
    if(ch===')'||ch===']'){
      if(stack.at(-1)?.ch!==(ch===')'?'(':'[')) fail(i,'多余或不匹配的 '+ch+'。');
      stack.pop();
      continue;
    }
    if(stack.length>depth){
      if(ch==='}'||i===css.length) fail(stack.at(-1).i,'括号没有闭合。');
      continue;
    }
    if(i<css.length&&ch!=='{'&&ch!=='}'&&ch!==';') continue;
    const raw=clean.slice(start,i),part=raw.trim(),offset=start+raw.length-raw.trimStart().length;
    if(ch==='{'){
      if(!part) fail(i,'缺少选择器。');
      if(native){
        try{
          sheet.insertRule(depth?'.scope {'+part+'{}}':part+'{}');
          if(depth&&!sheet.cssRules[0].cssRules.length) fail(offset,'嵌套选择器无效。');
          sheet.deleteRule(0);
        }catch{fail(offset,'选择器无效，请检查拼写和标点。')}
      }
      stack.push({ch,i});
      depth++;
    }else{
      if(part){
        if(!depth) fail(offset,'请把声明写在选择器的大括号内。');
        const colon=part.indexOf(':');
        if(colon<=0) fail(offset,'声明缺少属性名或冒号。');
        const key=part.slice(0,colon).trim();
        const value=part.slice(colon+1).replace(/!\s*important\s*$/i,'').trim();
        if(!value) fail(offset+colon+1,'缺少属性值。');
        if(native&&!CSS.supports(key,value)) fail(offset,'属性或值无效，请检查 '+key.slice(0,50)+' 以及上一条声明的分号。');
      }
      if(ch==='}'){
        if(!depth) fail(i,'多余的右大括号。');
        stack.pop();
        depth--;
      }
    }
    start=i+1;
  }
  if(depth) fail(stack.at(-1).i,'缺少配对的右大括号。');
}

/** 校验配色和分区设置，限制自定义规则只使用本地样式。 */
export function validate(theme,{stored=false}={}) {
  // 只有显式标记的增量主题允许省略颜色，旧版 15 色和完整主题保持原语义。
  if(theme?.partial!==undefined&&typeof theme.partial!=='boolean') throw Error('增量主题标记无效。');
  let raw=theme?.colors;
  if(!raw||typeof raw!=='object'||Array.isArray(raw)) throw Error('缺少主题颜色。');
  // 旧版独立标题配色只补缺，不覆盖已设置的正文。统一后导出不再携带旧字段。
  if(Object.hasOwn(raw,'header')||Object.hasOwn(raw,'headerText')){
    const {header,headerText,...rest}=raw;
    if(header!==undefined&&!Object.hasOwn(rest,'chat'))rest.chat=header;
    if(headerText!==undefined&&!Object.hasOwn(rest,'text'))rest.text=headerText;
    raw=rest;
  }
  if(theme.partial&&Object.keys(raw).some(k=>!keys.includes(k))) throw Error('无法识别配色分区。');
  const colors=theme.partial?{...raw}:complete(raw);
  if (Object.values(colors).some(value=>typeof value!=='string'||!/^#[a-f0-9]{6}$/i.test(value)))
    throw Error('需要完整的六位十六进制颜色。');
  const css=theme.css;
  checkCss(css,stored);
  let styles=theme.appearance===undefined?{}:theme.appearance;
  if(styles&&Object.hasOwn(styles,'header')){
    const {header,...rest}=styles;
    const legacy=validateAppearance({chat:header});
    styles={...legacy,...rest};
  }
  const appearance=validateAppearance(styles);
  const result={colors,css};
  if(theme.layout!==undefined){
    const layout=validateLayout(theme.layout);
    if(Object.keys(layout).length) result.layout=layout;
  }
  if(theme.typography!==undefined){
    const {ui,body,code}=theme.typography??{};
    if(![ui,body].every(k=>typeof k==='string'&&Object.hasOwn(typefaces.textFonts,k))||
        typeof code!=='string'||!Object.hasOwn(typefaces.codeFonts,code))throw Error('未知的主题字体。');
    result.typography={ui,body,code};
  }
  if(theme.meta!==undefined){
    const {id,author='',version='1.0.0',description='',license=''}=theme.meta??{};
    if(typeof id!=='string'||!/^[a-z0-9][a-z0-9-]{0,63}$/.test(id)||
      typeof version!=='string'||!/^\d{1,6}\.\d{1,6}\.\d{1,6}$/.test(version)||
      ![author,description,license].every((s,i)=>typeof s==='string'&&s.length<=[80,320,240][i]&&!/[\x00-\x1f\x7f]/.test(s)))
      throw Error('主题信息无效，请检查标识、作者、版本、简介和许可。');
    result.meta={id,author,version,description,license};
  }
  if(finishes.has(theme.finish)) result.finish=theme.finish;
  if(theme.partial) result.partial=true;
  if(Object.keys(appearance).length) result.appearance=appearance;
  return result;
}

const side=':is([data-app-shell-leading-sidebar], [data-sidebar-navigation-root], .sidebar-navigation, .sidebar-foreground)';
const row=':is(.sidebar-item, [data-app-action-sidebar-project-row], [data-app-action-sidebar-thread-row], [data-sidebar-cycle-item])';
// 首页的圆角在输入框内层，会话页则在外层。只给实际绘制圆角的节点加边框。
// 输入框和发送按钮共享同一层外壳，嵌套新版输入框时只绘制内层。
function composerSelectors(chrome){
  const input=':is(.composer-surface-chrome, [data-home-feed-composer] [data-composer-body], [data-composer-surface-variant]:not([data-home-feed-composer] *):not('+chrome+'))';
  return {input,send:':is([data-composer-trailing-controls],'+input+') .bg-composer-primary:not([data-composer-voice-start])'};
}
// 消息目录预览可由 tooltip 或带书签的 dialog 定位。只给内层卡片绘制菜单，避免外层底色露出方角。
const navigationPreview='[data-thread-user-message-navigation-tooltip-preview]';
const dialog='[role="dialog"]:not(:where([data-slot="popover-content"][aria-labelledby$="-marker"]))';
const popup=`:is([role="menu"],[role="listbox"],${dialog},[role="alertdialog"],dialog[open],${navigationPreview})`;
const flatSide='html[data-codex-window-type="electron"] [data-app-shell-frame][data-app-shell-page-surface="true"] [data-sidebar-navigation-root]';
const shell='[data-app-shell-frame][data-app-shell-application-menu-bar="true"]';
const docked=shell+'[data-app-shell-responsive-sidebar="false"][data-app-shell-sidebar-open="true"]';
const backing='[data-app-shell-surface-backing="true"]';
const changeHeader='[class~="group/turn-diff-header"]';
// 独立预览没有常驻脚本。面板版用等价的结构标记，避免每次焦点变化重新匹配整棵窗口树。
const standalone={
  ...composerSelectors(':has(.composer-surface-chrome)'),
  framed:docked+':has('+backing+')',menubar:':has(> [role="menubar"])',icon:':has(svg)',
  fileLabel:':has(> .text-default):has(> .text-codex-description)',tools:':has(> button)',
  withIcon:':has(> [data-studio-file-icon])',changes:'[class]:has(> '+changeHeader+')'
};
const tracked={
  ...composerSelectors('[data-codex-theme-chrome]'),
  roomy:'[data-codex-theme-roomy][data-codex-theme-roomy]:is(*,th)',
  framed:docked+'[data-codex-theme-framed]',menubar:'[data-codex-theme-menubar]',
  // 保持与 :has() 相同的选择器权重，用户自定义 CSS 的覆盖顺序不变。
  icon:':where([data-codex-theme-icon]):is(button)',
  fileLabel:'[data-codex-theme-file-label][data-codex-theme-file-label]',
  tools:':where([data-codex-theme-tools]):is(*,button)',withIcon:'[data-codex-theme-file-icon]',
  changes:'[class][data-codex-theme-changes]'
};
const project='[data-app-action-sidebar-project-row]';
const thread='[data-app-action-sidebar-thread-row]';
const toolbar=':is([data-composer-leading-controls],[data-composer-trailing-controls]) :is(button:not(.bg-composer-primary),[data-studio-tool])';
const bubble=':is([data-user-message-bubble],[data-studio-bubble])';
const code=':is([data-code-block],pre[data-markdown-copy="code-block"],[data-studio-code])';
const header=':is([data-app-shell-titlebar],[data-app-shell-main-titlebar],[data-app-shell-inline-titlebar])';
const reply='[data-markdown-text-style="assistant-message"]';
const tableRoot='[data-markdown-table]';
const tableActions=tableRoot+' > [data-block-actions]';
const codeBar='[data-code-block] > [data-markdown-copy="exclude"]';
const changeRow='[class~="group/turn-diff-file-row"]';
const surfaces={
  side:flatSide+',[data-sidebar-navigation-root],aside[data-app-shell-leading-sidebar]',
  project,thread,chat:'[data-app-shell-main-surface="default"],main[data-thread-navigation-content]',
  bubble,code,toolbar,menu:popup
};
// 文字规则只覆盖实际承载内容的节点，不改整个文档或图标字体。
const typography={
  side:`${side} :is(.sidebar-item,[data-app-action-sidebar-section-toggle],label,.profile):not(${project},${thread})`,
  project:`${project},${project} [data-app-action-sidebar-project-label],${project} span`,
  thread:`${thread},${thread} [data-thread-title],${thread} [data-thread-title] [dir]`,
  chat:`${header} :is(button,h2,b,small):not([role="menu"] *),:is(${reply},${reply} :is(p,li,td,th,blockquote)):not([data-code-block] *):not(:has([data-code-block],pre))`,
  bubble:`${bubble},${bubble} :is(p,[data-markdown-text-tone="user-message"])`,
  code:`${code},${code} code,${code} [data-code-block-source],${code} .codebar,${code} > [data-markdown-copy="exclude"]`,
  input:'[data-composer-input], [data-composer-input] :is([contenteditable],p,textarea),.composer-surface-chrome textarea',
  toolbar,menu:`${popup},${popup} :is([role="menuitem"],[role="option"],button,input,h2)`
};

// 格式仅匹配消息内部，排除代码块、编辑器与工具按钮。
const prose=`:is(${reply},[data-message-author-role="assistant"],[data-markdown-text-tone="user-message"],[data-markdown-user-message],${bubble})`;
const tags={
  inline:':is(code,[data-markdown-copy="inline-code"])',
  link:':is(a[href],[role="link"],[data-markdown-raw-link-label],[data-prompt-link-href],[data-file-reference],[data-prompt-link-text])',
  strong:':is(strong,b)',emphasis:':is(em,i)',heading:':is(h1,h2,h3,h4,h5,h6)',
  quote:'blockquote',list:'li',strike:':is(s,del)'
};
const exclude=':not(pre *,[data-code-block] *,[data-code-block-source] *,[data-markdown-copy="code-block"] *,[data-composer-input] *,[contenteditable="true"] *,button *)';
// 单独修改透明度或开启效果时，优先取客户端自身的颜色变量。
const nativeColors={
  side:'var(--app-color-background-surface-under, Canvas)',chat:'var(--app-color-background-surface, Canvas)',
  bubble:'var(--user-message-background-color, ButtonFace)',
  input:'var(--composer-background-color, Canvas)',menu:'var(--menu-background-color, Canvas)',
  code:'var(--color-token-text-code-block-background, ButtonFace)',hover:'var(--color-background-secondary-ghost-hover, ButtonFace)',
  selected:'var(--color-background-secondary-ghost-active, ButtonFace)',send:'var(--app-color-background-accent, AccentColor)',
  outline:'var(--app-color-border, currentColor)',accent:'var(--app-color-background-accent, AccentColor)'
};
const tint=(color,alpha)=>color.startsWith('#')?
  `rgb(${color.slice(1).match(/../g).map(v=>parseInt(v,16)).join(' ')} / ${alpha}%)`:
  `color-mix(in srgb, ${color} ${alpha}%, transparent)`;
const set=(name,value)=>name+':'+value+' !important;';

// 描边不占布局空间。变更卡片使用外描边以免被文件行遮挡，大面板的辉光向内绘制。
function frameStyles(rule,surface,key,fields,colors){
  const {borderColor,borderWidth,glowColor,glow,glowOpacity,glowMode}=fields;
  const {borderEnabled:border,glowEnabled}=effectState(fields);
  const blur=glowEnabled?(glow??12):0;
  if(!border&&!blur) return;
  const width=borderWidth??1;
  const edge=border?(width?`${key==='changes'?'':'inset '}0 0 0 ${width}px ${borderColor??colors.outline}`:''):
    (key==='input'&&colors.outline!==nativeColors.outline?'inset 0 0 0 1px '+colors.outline:'');
  const target=':is('+surface+')';
  if(border) rule(target,set('border-color','transparent')+set('box-shadow',edge||'none'));
  if(!blur) return;
  const inset=['side','chat'].includes(key)?'inset ':'';
  const halo=inset+'0 0 '+blur+'px '+tint(glowColor??colors.accent,glowOpacity??55);
  // 输入框的实际焦点在内部编辑器，容器和内部控件都要计入聚焦状态。
  const trigger=glowMode==='focus'?':focus-within':glowMode==='interactive'?':is(:hover,:focus-within)':'';
  rule(target+trigger,set('box-shadow',[edge,halo].filter(Boolean).join(', ')));
}

/** 完整主题默认 1 px。旧调用的第二个参数是质感名称，不再参与线宽计算。 */
export function inlineBorderWidth(fields,options){
  if(fields.borderVisible===false) return 0;
  return fields.borderWidth??(!options?.partial||fields.borderVisible||fields.borderColor?1:0);
}

// 预设可提供带透明度的原色。改过分隔线时优先使用作者指定的颜色。
function componentLine(colors,p){
  return p&&colors.line===p.line?p.border:colors.line;
}

function themedInline(colors,p){
  return {
    fill:'color-mix(in srgb, '+colors.text+' 6.5%, '+(p?.card??colors.code)+')',
    border:'color-mix(in srgb, '+componentLine(colors,p)+' 75%, transparent)'
  };
}

// 行内元素的垂直内边距不会撑开行框，增高时给相邻行留出空间。
function inlineBox(fields,outline,partial){
  const {paddingX,paddingY,borderColor,borderWidth,borderVisible}=fields;
  if([paddingX,paddingY,borderColor,borderWidth,borderVisible].every(v=>v===undefined))return '';
  const width=inlineBorderWidth(fields,{partial});
  let css='';
  if(paddingX!==undefined) css+=set('padding-inline',paddingX+'px');
  if(paddingY!==undefined) css+=set('padding-block',paddingY+'px');
  if(borderColor||borderWidth!==undefined||borderVisible!==undefined){
    css+=set('border',width+'px solid '+(borderColor??outline));
  }
  if(paddingY!==undefined||width>(partial?0:1)){
    css+=set('line-height',`max(1.45em, calc(1.2em + ${2*((paddingY??1)+width)}px))`);
  }
  return css?css+set('box-decoration-break','clone'):'';
}

// 只调整文件标签的排版与默认色，复制路径和点击打开文件仍由客户端处理。
function changeFileLayout(rule,fields,structure){
  const container=changeRow+' button :is(span,div)';
  const label=container+structure.fileLabel;
  // 无目录的行也使用同一文件名色，保留主题显式配色与目录原有的 60% 层次。
  if(!fields?.cardFile)rule(container+' > .text-default',set('color',tint('currentColor',80)));
  const ellipsis=set('min-width','0')+set('overflow','hidden')+set('white-space','nowrap')+set('text-overflow','ellipsis');
  rule(label,set('display','flex')+set('flex-direction','row')+set('align-items','baseline')+
    set('min-width','0')+set('column-gap','.5em'));
  // 目录先省略，文件名过长时也不能把右侧的统计挤出去。
  rule(label+' > .text-default',ellipsis+set('order','-1')+set('flex','0 0 auto')+set('max-width','calc(100% - .5em)'));
  rule(label+structure.withIcon+' > .text-default',set('max-width','calc(100% - 16px - 1em)'));
  rule(label+' > .text-codex-description',ellipsis+set('flex','0 1 auto')+set('font-size','max(10px, calc(1em - 2px))')+
    (fields?.cardPath?'':set('color','color-mix(in srgb, currentColor 60%, transparent)')));
}

// 行按钮自带底色。只在自定义卡片背景时清空它，避免重复混色。
function changeStyles(rule,fields,colors,changes){
  const {cardBg,cardHeader,cardTitle,cardFile,cardPath,cardAdded,cardDeleted,cardLine,
    cardHover,cardButton,cardButtonText,opacity=100}=fields;
  const head=changes+' > '+changeHeader;
  const files=head+' + div';
  const rows=files+' '+changeRow+' button';
  const more=files+' > button[aria-expanded]';
  const color=(target,value)=>{if(value) rule(target,set('color',value))};
  if(cardBg||opacity!==100){
    rule(changes,set('background-color',tint(cardBg??colors.chat,opacity)));
    rule(rows+':not(:hover)',set('background-color','transparent'));
  }
  if(cardHeader) rule(head,set('background-color',tint(cardHeader,opacity)));
  // “撤销”也有 text-default，只调整标题文字层。
  color(head+' span.text-size-chat.text-default',cardTitle);
  color(rows+' .text-default, '+more,cardFile);
  color(rows+' .text-codex-description',cardPath);
  color(changes+' .text-codex-git-added',cardAdded);
  color(changes+' .text-codex-git-deleted',cardDeleted);
  if(cardLine) rule(files,set('border-top-color',cardLine));
  if(cardHover) rule(rows+':hover, '+more+':hover',set('background-color',cardHover));
  // 标题中的透明覆盖按钮负责打开变更，不给它填色。
  const buttons=head+' > div button';
  if(cardButton) rule(buttons+':not(:hover)',set('background-color',cardButton));
  color(buttons,cardButtonText);
}

// 仅匹配 Markdown 表格。保留客户端的滚动容器、列宽和单元格对齐约定。
function tableStyles(rule,c,f={},structure){
  const {radius=12,borderWidth=1,paddingX=12,paddingY=8,opacity=100,weight='600',font,size}=f;
  const table=tableRoot+' table',cell=table+' > :is(thead,tbody) > tr > :is(th,td)';
  const line=borderWidth+'px solid '+(f.borderColor??c.line??'var(--studio-line, var(--app-color-border, currentColor))');
  const bg=color=>set('background-color',opacity===100?color:tint(color,opacity));
  const head=f.tableHeader??c.side??'var(--studio-side, '+nativeColors.side+')';
  const ink=f.tableHeaderText??c.sideText??'var(--studio-sideText, inherit)';
  rule(table,set('border-collapse','separate')+set('border-spacing','0')+set('border',line)+
    set('border-radius',radius+'px')+set('overflow','hidden')+set('font-size','inherit'));
  rule(cell,set('border','0')+set('padding',paddingY+'px '+paddingX+'px')+set('vertical-align','middle')+
    set('font-size',size?size+'px':'inherit')+set('line-height','1.45')+(font?set('font-family','"'+font+'", sans-serif'):''));
  // 网格只画单侧，避免两个相邻单元格拼出双倍线宽。
  rule(cell+':not(:first-child)',set('border-inline-start',line));
  // 在行上判断表头与表体是否相邻，避免把兄弟关系传播到通配子节点。保留原选择器权重。
  rule(table+' > tbody > tr:is(:not(:first-child),thead + tbody > tr:first-child) > :is(th,td)',set('border-top',line));
  rule(cell+':is(thead *)',bg(head)+set('color',ink)+set('font-weight',weight)+set('height','36px'));
  rule(cell+':is(tbody *)',bg(f.tableBg??c.chat??'var(--studio-chat, '+nativeColors.chat+')')+
    set('color',f.tableText??c.text??'var(--studio-text, inherit)'));
  // 工具栏与滚动层相邻。窄窗口和多列表格将操作放在表格上方，避免滚动时遮住列名。
  // 表格工具栏有独立的高层级，滚动时只能覆盖本表，不能越过输入框。
  // 常驻版由共享的 ResizeObserver 判宽，保留尺寸和样式隔离，避免每张表单独进入容器查询。
  rule(tableRoot,(structure.roomy?set('contain','inline-size style'):set('container-type','inline-size'))+set('isolation','isolate'));
  rule(tableActions,set('position','static')+set('display','flex')+set('justify-content','flex-end')+
    set('color',f.tableText??c.text??'inherit'));
  rule(tableActions+' > '+structure.tools,set('background','transparent')+set('box-shadow','none')+
    set('border-color','transparent')+set('opacity','1')+set('pointer-events','auto'));
  const roomy=tableRoot+(structure.roomy??':has(> [data-block-actions]):not(:has(th:nth-child(5)))');
  const tools=roomy+' > [data-block-actions]',last=roomy+' table > thead > tr:first-child > th:last-child';
  const overlay=set('position','absolute')+set('color',ink)+set('top',borderWidth+2+'px')+set('right','6px')+set('bottom','auto');
  const reserve=set('padding-right',paddingX+68+'px');
  if(structure.roomy){
    rule(tools,overlay);
    rule(last,reserve);
  }else rule('@container (min-width:560px)',tools+'{'+overlay+'}'+last+'{'+reserve+'}');
}

// 只让一个背景层参与混色，保留前景文字、图标及原有的点击区域。
function regionStyles(appearance,palette,partial,finish,structure,parts){
  const colors={...nativeColors,...palette};
  let css='',message=false;
  const rule=(selector,styles)=>{
    if(!styles)return;
    const text=selector+'{'+styles+'}\n';
    if(message)parts.replyCss+=text;
    else css+=text;
  };
  for(const [key,fields] of Object.entries(appearance)){
    if(key==='table') continue;
    const {opacity=100,radius,font,size,color,background,weight,decoration,hoverColor}=fields;
    const format=Object.hasOwn(tags,key);
    message=format||key==='code'||key==='changes';
    const surface=format?prose+' '+tags[key]+exclude:structure[key]??surfaces[key];
    const shade=k=>tint(colors[k],opacity);
    const bg=k=>set('background-color',shade(k));
    const clear=set('background-color','transparent');
    if(radius!==undefined) rule(surface,set('border-radius',radius+'px'));
    if(font||size){
      const fallback=key==='code'||key==='inline'?'monospace':'sans-serif';
      // 正文、列表和引用的行高统一交给回答排版，避免固定字号压过用户指定的行高。
      const leading=partial||['chat','list','quote'].includes(key)?'':set('line-height','1.45');
      const text=key==='changes'?surface+', '+surface+' :is(button,span:not(.sr-only))':typography[key]??surface;
      rule(text,(font?set('font-family','"'+font+'", '+fallback):'')+
        (size?set('font-size',size+'px')+leading:''));
    }
    if(format){
      // 文件引用用可点击的外层包裹带独立色调的文字层，保留图标与原有点击行为。
      if(key==='link'){
        const label=surface+' [data-underline-on-hover]';
        if(color) rule(label,set('color','inherit'));
        else if(hoverColor) rule(surface+':is(:hover,:focus-visible) [data-underline-on-hover]',set('color','inherit'));
        if(font) rule(label,set('font-family','inherit'));
        if(size) rule(label,set('font-size','inherit'));
        if(weight) rule(label,set('font-weight','inherit'));
        if(decoration) rule(label,set('text-decoration-line',decoration));
      }
      if(color) rule(surface,set('color',color));
      const ink=key==='inline'&&!partial?themedInline(palette,finishes.get(finish)):null;
      if(key==='inline') rule(surface,inlineBox(fields,ink?.border??colors.outline,partial));
      if(fields.backgroundVisible===false) rule(surface,clear);
      else if(background||opacity!==100) rule(surface,set('background-color',tint(background??ink?.fill??colors.code,opacity)));
      if(weight) rule(surface,set('font-weight',weight));
      if(decoration) rule(surface,set('text-decoration-line',decoration));
      if(hoverColor) rule(surface+':is(:hover,:focus-visible)',set('color',hoverColor));
      continue;
    }
    frameStyles(rule,surface,key,fields,colors);
    if(key==='changes'){
      changeStyles(rule,fields,colors,surface);
      continue;
    }
    // 仅调整内容圆角时保留外层底色，避免透明菜单与侧栏的混色随之改变。
    if(opacity===100&&(partial||radius===undefined||key==='chat')) continue;
    switch(key){
      case 'project':
      case 'thread':
        rule(`${side} ${surface}:hover`,bg('hover'));
        rule(`${side} ${surface}:is([data-app-action-sidebar-thread-selected="true"],[data-app-action-sidebar-thread-active="true"],[aria-current="page"],[aria-selected="true"])`,bg('selected'));
        break;
      case 'toolbar':
        rule(toolbar+':is(:hover,[data-state="open"])',bg('hover'));
        break;
      case 'send':
        rule(surface,set('--color-background-composer-primary',shade('send')));
        break;
      case 'side':
        rule(surface,bg(key));
        rule('[data-sidebar-navigation-root] .sidebar-foreground,[data-app-shell-leading-sidebar]:has([data-sidebar-navigation-root])',clear);
        break;
      case 'chat':
        rule('body,#root,[data-app-shell-main-pane],[data-app-shell-main-surface] [data-thread-navigation-content]',clear);
        // 透明对话区只在外层混色，内部的标题栏不叠加第二层背景。
        rule(header,clear);
        rule(surface,bg(key));
        break;
      case 'code':
        rule(surface,bg(key)+set('--color-surface','transparent'));
        rule('[data-code-block] [data-code-block-source],[data-code-block] pre,[data-code-block] > [data-markdown-copy="exclude"]',clear);
        break;
      case 'menu':
        rule(surface,bg(key)+(palette.menu?set('--menu-background-color',shade(key)):''));
        rule('[role="dialog"] :is(.unified-search-surface,[role="listbox"])',clear);
        break;
      default:
        rule(surface,bg(key));
    }
  }
  message=true;
  if(!partial||appearance.changes) changeFileLayout(rule,appearance.changes,structure);
  if(!partial||appearance.table) tableStyles(rule,palette,appearance.table,structure);
  // 旧的增量表格主题在没有独立排版参数时仍保留表后留白。
  if(partial&&appearance.table) rule(reply+' '+tableRoot+' + :is(p,ul,ol)',set('margin-block-start','1em'));
  return css;
}

// 只为明确指定的颜色输出声明，选择器没有声明时也不生成空规则。
function paletteStyles(c,appearance,partial,{framed,menubar,icon,input,send},parts){
  let css='';
  const rule=(selector,styles)=>{
    if(styles) css+=selector+'{'+styles+'}\n';
  };
  const paint=(key,properties)=>c[key]?properties.split(' ').map(p=>set(p,c[key])).join(''):'';
  const vars=Object.entries(c).map(([k,v])=>set('--studio-'+k,v)).join('');
  // 客户端在图表挂载前从文档读取此变量。只给默认节点提供底色，允许自定义配色覆盖。
  if(c.accent)parts.diagramCss=':where(:root){--mermaid-node-color:'+mermaidNodeColor(c)+';}\n';
  // 完整主题保留全局明暗和文字映射。局部改正文或背景时避免其他区域继承。
  const global=partial?'':set('color-scheme',luminance(c.chat)>.35?'light':'dark')+
    paint('chat','--app-color-background-surface --app-color-background-editor-opaque --color-surface --color-surface-canvas --color-token-main-surface-primary')+
    paint('text','--app-color-text-foreground --color-text --color-text-emphasis --color-text-prose --color-token-foreground --color-token-text-primary');
  rule(':root',vars+global+
    paint('muted','--app-color-text-foreground-secondary --app-color-text-foreground-tertiary --color-text-secondary')+
    paint('line','--app-color-border --app-color-border-light --color-border --color-token-border')+
    paint('scroll','--scrollbar-color')+paint('menu','--menu-background-color')+
    paint('accent','--app-color-background-accent --app-color-text-accent')+
    paint('code','--color-token-text-code-block-background'));
  rule((partial?'':'body, #root, ')+'[data-app-shell-main-pane], [data-app-shell-main-surface="default"], [data-thread-navigation-content], [data-studio-chat]',
    paint('chat','--chat-background-color --smoothing-background-color background-color')+(partial?'':paint('text','color')));
  rule(':root, body, #root, [data-thread-navigation-content]',
    paint('bubble','--user-message-background-color --color-background-user-message')+
    paint('bubbleText','--user-message-text-color --color-text-user-message')+
    paint('code','--codeblock-background-color')+paint('input','--composer-background-color --color-background-composer-surface'));
  rule(header,paint('text','--color-text --color-text-emphasis color')+paint('chat','background-color'));
  rule('[data-app-shell-header-divider], [data-app-shell-titlebar-divider], [role="separator"]',paint('line','border-color'));
  rule('[data-app-shell-main-surface="default"]',paint('line','border-inline-start-color'));
  rule(flatSide+', '+side,paint('side','--app-color-background-surface-under --color-surface --app-color-background-surface background-color')+
    paint('sideText','--wallpaper-sidebar-text --app-color-text-foreground --color-token-foreground --color-text --color-text-emphasis color')+
    paint('line','border-color'));
  if(c.scroll) rule('[data-app-action-sidebar-scroll], [data-app-action-timeline], .thread-scroll-container',set('scrollbar-color',c.scroll+' transparent'));
  rule(side+' '+row,paint('sideText','--color-text --color-text-emphasis color'));
  rule(side+' '+row+' svg',paint('sideIcon','color'));
  // 更新入口从按钮切换为进度条时共用圆形色块，图标应遵循色块前景色，避免被侧栏通用规则覆盖。
  if(c.sideIcon||c.accent){
    const update=side+' .sidebar-item:is(button[aria-label],[role="progressbar"])';
    const badge=' > span.rounded-full.bg-accent-solid.text-accent-solid';
    rule(update+badge+' svg',set('color','inherit'));
    if(c.accent){
      const light=luminance(c.accent)>.179;
      rule(update+badge,set('background-color',c.accent)+set('color',light?'#000000':'#ffffff'));
      rule(update+':enabled:hover'+badge,set('background-color',blend(light?'#ffffff':'#000000',c.accent,.12)));
    }
  }
  if(c.focus) rule(side+' '+row+':focus-visible',set('outline','2px solid '+c.focus)+set('outline-offset','-2px'));
  rule(side+' '+row+':hover',paint('hover','background-color'));
  rule(side+' :is([data-app-action-sidebar-thread-selected="true"],[data-app-action-sidebar-thread-active="true"],[aria-current="page"],.sidebar-item[aria-selected="true"])',
    paint('selected','background-color'));
  rule(bubble,paint('bubbleText','--color-text-prose --color-text-emphasis color')+paint('bubble','background-color'));
  rule('[data-message-author-role="assistant"], '+reply,paint('text','--color-text-prose --color-text-emphasis color'));
  rule('[data-markdown-text-tone="user-message"], [data-markdown-user-message]',paint('bubbleText','color'));
  // 两处工具栏共用图标交互，菜单及单元格中的按钮不受影响。
  const base=css;
  css='';
  const bars=[c.code&&codeBar,(!partial||appearance.table)&&tableActions].filter(Boolean);
  if(bars.length){
    const action=':is('+bars.join(',')+') button'+icon+':not(:disabled,[aria-disabled="true"],[role="menu"] *)';
    const hover=action+':is(:hover,:focus-visible)';
    const flat=set('background','transparent')+set('box-shadow','none');
    rule(action+','+hover+'::before,'+hover+'::after',flat+set('border-color','transparent'));
    rule(action+' svg',set('color','inherit')+set('opacity','.7'));
    rule(hover+' svg',set('opacity','1'));
    // 仅加粗描边图标，填充图标保留原轮廓。
    rule(hover+' svg[stroke="currentColor" i]',set('stroke-width','2'));
    rule(action+':active svg',set('color','var(--studio-accent, AccentColor)'));
    rule(action+':focus-visible',set('outline','2px solid currentColor')+set('outline-offset','-3px'));
    // 只给客户端已确认的复制反馈着色，不监听剪贴板或模拟成功。
    const copied=action+':is([data-copied="true"],[data-state="copied"],[aria-label="已复制"],[aria-label="已复制代码"],[aria-label="Copied" i]) svg';
    rule(copied,set('color',luminance(c.code??c.side??'#ffffff')>.35?'#207645':'#67d99a')+set('opacity','1')+
      set('background','currentColor')+set('clip-path','polygon(8% 52%,17% 43%,39% 65%,83% 19%,92% 28%,39% 82%)'));
    css+='@media (prefers-reduced-motion:no-preference){'+action+' svg{'+
      set('transition','opacity 120ms ease, stroke-width 120ms ease, color 120ms ease')+'}}\n';
  }
  if(c.code){
    // 保留标题栏的吸顶行为，将它的层级限制在当前代码块内。
    rule('[data-code-block]',set('isolation','isolate'));
    // 标题栏贴合原生 36px 按钮，保留完整点击区域，字号放大时允许自然增高。
    rule(codeBar,set('min-height','36px')+set('height','auto')+set('padding-block','0'));
    // 客户端和预览的滚动容器底部已有 12px。只补顶部，避免嵌套 pre 重复留白。
    rule('[data-code-block] [data-code-block-source]',set('padding-block-start','12px'));
    // 完整主题沿用原来的代码对比度补偿，单独指定背景时保留原语法配色。
    let styles=paint('code','--color-surface --codeblock-background-color background-color');
    if(!partial){
      const a=luminance(c.code),b=luminance(c.text),dark=a<.179;
      const ink=(Math.max(a,b)+.05)/(Math.min(a,b)+.05)>=4.5?c.text:(dark?'#ffffff':'#000000');
      styles+=set('color-scheme',dark?'dark':'light')+set('--app-color-text-foreground',ink)+set('--color-text',ink)+set('color',ink);
    }
    rule('[data-code-block], [data-code-block-source], pre[data-markdown-copy="code-block"], [data-markdown-copy="code-block"] pre, '+
      '[data-message-author-role="assistant"] pre, '+reply+' pre, [data-studio-code]',styles);
  }
  parts.replyCss+=css;
  css=base;
  // 完整主题的默认描边和交互阴影由组件层一次绘制。单独开启辉光时仍须保留底线。
  const baseEdge=partial||effectState(appearance.input??{}).glowEnabled;
  rule(input,paint('input','--composer-layout-surface-background --composer-background-color --color-surface-elevated background-color')+
    paint('inputText','--color-text color')+paint('outline','border-color')+(baseEdge&&c.outline?set('box-shadow','inset 0 0 0 1px '+c.outline):''));
  rule('[data-composer-input], :is([data-composer-input],'+input+') :is(textarea,[contenteditable="true"],[contenteditable="plaintext-only"],.ProseMirror)',
    paint('inputText','color')+paint('accent','caret-color'));
  rule('[data-composer-leading-controls], [data-composer-trailing-controls], [data-composer-footer-responsive]',
    paint('toolbar','--color-text --color-text-secondary --color-text-tertiary color'));
  rule(send,paint('send','--color-background-composer-primary')+
    (partial?'':set('--color-text-composer-primary',luminance(c.send)>.179?'#000000':'#ffffff')));
  rule(popup+', [role="dialog"] .unified-search-surface',
    paint('menu','--menu-background-color --color-surface-elevated --color-surface-elevated-secondary background-color')+
    paint('menuText','--color-text --color-text-emphasis color')+paint('line','border-color'));
  // 刻度由宿主根据当前项、鼠标和键盘状态切换变量，保持原有透明度和伸缩动画。
  const rail='[data-thread-user-message-navigation-rail-list]';
  rule(rail,paint('muted','--color-codex-description')+paint('accent','--color-text'));
  rule(rail+' [data-bookmarked]::after',paint('accent','background-color'));
  // 摘要的底色取自菜单，可能比正文区更暗或更亮。仅在完整主题的预览内补偿对比度。
  const description=partial?c.muted:readable(c.muted,c.menu);
  rule(navigationPreview,
    (description?set('--color-codex-description',description)+set('--color-text-tertiary',description):'')+
    paint('line','--color-border'));
  // 书签只按收藏状态着色。键盘焦点使用原有透明边框的下边，不在图标周围绘制圆环。
  const bookmark=navigationPreview+' > :first-child > button';
  if(!partial){
    rule(':where('+bookmark+'[aria-pressed])',set('color','var(--color-text-tertiary)')+
      set('background','transparent')+set('box-shadow','none')+set('outline','none')+set('border-color','transparent'));
    rule(':where('+bookmark+'[aria-pressed]:focus-visible)',set('border-radius','0')+set('border-bottom-color','currentColor'));
  }
  rule(':where('+bookmark+'[aria-pressed="true"])',paint('accent','color'));

  // 顶部菜单和侧栏共用底色，标题左上角只随对话区圆角的显式设置改变。
  const opacity=appearance.side?.opacity??100;
  if(c.side||opacity<100) rule(shell,set(partial?'background-color':'background',tint(c.side??nativeColors.side,opacity)));
  rule(shell+' > '+menubar,paint('sideText','--color-text --color-text-secondary color'));
  rule(shell+' > * > [role="menubar"] > [role="menuitem"]',paint('sideText','color'));
  rule(shell+' > '+menubar+' svg',paint('sideIcon','color'));
  if(opacity<100) rule('html[data-codex-window-type="electron"] '+docked+' '+side+', '+docked+' aside[data-app-shell-leading-sidebar]',set('background-color','transparent'));
  const radius=appearance.chat?.radius;
  const corner=radius!==undefined||!partial;
  const headerBg=c.chat||appearance.chat?.opacity<100;
  rule(docked+' [data-app-shell-titlebar]',
    (corner?set('border-top-left-radius',radius===undefined?'var(--radius-xl-base, 12px)':radius+'px'):'')+
    (headerBg?set('background-color',appearance.chat?.opacity<100?'transparent':c.chat):''));
  rule(docked+' [data-app-shell-titlebar] [data-app-shell-main-titlebar]',
    (corner?set('border-top-left-radius','inherit'):'')+(headerBg?set('background-color','transparent'):''));
  // 新版客户端用同一块底板覆盖标题栏和正文。标题占位条比面板高出 8px，
  // 给这两层分别画底色或描边会出现错开的双圆角。保留原生外框及左边框占位。
  if(headerBg){
    const alpha=appearance.chat?.opacity??100;
    const fill=c.chat??nativeColors.chat;
    rule(docked+' '+backing+'::before',set('background-color',alpha===100?fill:tint(fill,alpha)));
    rule(framed+' :is([data-app-shell-titlebar],[data-app-shell-main-surface="default"],[data-app-shell-main-pane])',
      set('background-color','transparent'));
  }
  if(c.line)rule(framed+' [data-app-shell-main-surface="default"]',set('border-inline-start-color','transparent'));
  if(radius!==undefined)rule(docked+' '+backing,set('border-top-left-radius',radius+'px'));
  return css;
}

// 所有完整主题共用组件结构。预设只补充颜色和明确指定的效果，区域覆盖随后应用。
function componentStyles(c,appearance,p,{framed,changes,input},parts){
  let css='';
  const rule=(sel,body)=>{if(body)css+=sel+'{'+body+'}\n'};
  // 保留对宿主普通规则的优先级，同时允许作者用简单的类选择器覆盖公共几何样式。
  const baseRule=(sel,body)=>rule(':where('+sel+')',body);
  const line=componentLine(c,p);
  const edge=color=>'inset 0 0 0 1px '+color;
  const shadow=(key,selector,value)=>{
    const effect=effectState(appearance[key]??{});
    if(!effect.borderEnabled&&!effect.glowEnabled)baseRule(selector,set('box-shadow',value));
  };
  const radius=(key,selector,px)=>{
    if(appearance[key]?.radius===undefined)baseRule(selector,set('border-radius',px+'px'));
  };
  // 外壳与选中行有轻微的凹凸关系，正文和侧栏之间不增加额外占位。
  const surface='[data-app-shell-main-surface="default"]';
  shadow('chat',surface+':not('+framed+' *)','inset 0 2px 5px #1425150c, '+edge('#14251512'));
  radius('chat',surface,12);
  const active=side+' :is([data-app-action-sidebar-thread-selected="true"],[data-app-action-sidebar-thread-active="true"],[aria-current="page"],.sidebar-item[aria-selected="true"])';
  shadow('thread',active,edge('#233f2910'));
  radius('thread',active,9);
  if(c.sideText)rule(side+' '+thread+':not(:is([data-app-action-sidebar-thread-selected="true"],[data-app-action-sidebar-thread-active="true"],[aria-current="page"]))',
    set('color','color-mix(in srgb, '+c.sideText+' 78%, '+c.chat+')'));
  if(c.sideIcon)rule(side+' :is(button,[role="button"]) svg',set('color',c.sideIcon));
  // 用内描边保留原有消息宽度，避免影响附件和复制操作。
  shadow('bubble',bubble,edge(line)+', 0 2px 3px #18271904, 0 12px 24px #18271905');
  radius('bubble',bubble,22);
  const base=css;
  css='';
  const inline=prose+' '+tags.inline+exclude;
  const custom=appearance.inline??{};
  // 宿主的行内代码有内阴影，先移除再画一层边框。多行路径逐行封边。
  const {fill,border}=themedInline(c,p);
  baseRule(inline,set('box-shadow','none')+set('background-image','none')+set('box-decoration-break','clone')+
    set('border','1px solid '+border)+set('padding','1px .3em'));
  if(!custom.background)baseRule(inline,set('background-color',fill));
  if(!custom.color)baseRule(inline,set('color',p?.codeForeground??readable(c.text,p?.card??c.code)));
  radius('inline',inline,4);
  // 文件引用可能带有行内代码外壳或独立的文字层，保留图标原色和可点击区域。
  const link=prose+' '+tags.link+exclude;
  const bare=set('background','transparent')+set('border','none')+set('box-shadow','none');
  const nested=link+' :is([data-underline-on-hover],'+tags.inline+')';
  const linkColor=p?.link??readable(c.accent,c.chat);
  baseRule(link,bare+set('text-underline-offset','3px')+set('--link-primary-text-color',linkColor)+
    (!appearance.link?.color?set('color',linkColor):''));
  baseRule(nested,bare+set('color','inherit'));
  baseRule(inline+':has('+tags.link+')',bare);
  baseRule(inline+' '+tags.inline,bare+set('padding','0')+set('color','inherit'));
  // 文件行的半透明底色会盖住内阴影。实体边框在子元素绘制范围之外，展开时也连续。
  if(!effectState(appearance.changes??{}).borderEnabled){
    baseRule(changes,set('border','1px solid '+line)+set('box-shadow','none'));
  }
  radius('changes',changes,13);
  // 仅给未改动背景的代码块映射上游语法色，保留用户自定背景的明暗适配。
  if(p&&c.code===p.code){
    const tokens={
      comment:'.hljs-comment,.token.comment',punctuation:'.hljs-punctuation,.token.punctuation',
      property:'.hljs-property,.token.property',deleted:'.hljs-deletion,.token.deleted',
      inserted:'.hljs-addition,.token.inserted',tag:'.hljs-name,.token.tag',constant:'.hljs-literal,.token.constant',
      number:'.hljs-number,.token.number',string:'.hljs-string,.token.string',attrName:'.hljs-attr,.token.attr-name',
      builtin:'.hljs-built_in,.token.builtin',operator:'.hljs-operator,.token.operator',variable:'.hljs-variable,.token.variable',
      attrValue:'.token.attr-value',keyword:'.hljs-keyword,.token.keyword',function:'.hljs-title.function_,.token.function',
      className:'.hljs-title.class_,.token.class-name',regex:'.hljs-regexp,.token.regex'
    };
    for(const [name,selector] of Object.entries(tokens)){
      if(p.syntax[name])rule(code+' :is('+selector+')',set('color',p.syntax[name]));
    }
  }
  shadow('code',code,edge(p?.cardBorder??line));
  radius('code',code,12);
  parts.replyCss+=css;
  css=base;
  // 输入框使用主题的描边和焦点外圈，独立的区域调节仍然生效。
  radius('input',input,20);
  if(c.outline)shadow('input',input,edge(c.outline)+', 0 1px 3px #14251508');
  shadow('input',input+':hover',edge(p?.sealHoverBorder??c.accent));
  if(c.accent){
    const focus=c.accent===p?.primary?p.sealFocusBorder??p.primary:c.accent;
    const ring=p?.sealFocusShadow??'0 0 0 3px color-mix(in srgb, '+focus+' 20%, transparent)';
    shadow('input',input+':focus-within',edge(focus)+', '+ring);
  }
  if(c.send){
    // 生成时主操作切换为中性色的停止按钮，只匹配输入框右侧的同尺寸控件。
    const stop='[data-composer-trailing-controls] button.size-token-button-composer.bg-neutral-solid.text-neutral-solid';
    const primary=':is(:is([data-composer-trailing-controls],'+input+') :is(.bg-composer-primary,[data-composer-voice-start]),'+stop+')';
    const original=c.send.toLowerCase()===p?.send;
    const ink=original?p.primaryForeground:(luminance(c.send)>.179?'#000000':'#ffffff');
    rule(primary,set('background-color',c.send)+set('color',ink));
    rule(primary+':hover',set('background-color',original?p.sendBtnHoverBg:'color-mix(in srgb, '+c.send+' 83%, black)'));
  }
  return css;
}

/** 按职责编译一次。面板切换时只组合所需样式，不解析或改写用户 CSS。 */
export function styleParts(theme,panel=true) {
  const data=validate(theme);
  const {colors,css,appearance={},partial=false,finish}=data;
  const preset=finishes.get(finish);
  const structure=panel?tracked:standalone;
  const parts={diagramCss:'',replyCss:'',customCss:css};
  parts.css=paletteStyles(colors,appearance,partial,structure,parts)+
    (partial?'':componentStyles(colors,appearance,preset,structure,parts))+
    regionStyles(appearance,colors,partial,finish,structure,parts);
  parts.replyCss+=layoutStyles(data,reply,set,panel);
  return parts;
}

/** 预览与主题包校验继续使用完整样式。 */
export function stylesheet(theme,{panel=false}={}) {
  const {css,diagramCss,replyCss,customCss}=styleParts(theme,panel);
  return diagramCss+css+replyCss+customCss;
}

// 计算 WCAG 相对亮度，供文字对比度提示使用。
export function luminance(hex) {
  return hex.slice(1).match(/../g).reduce((sum,pair,i)=>{
    const v=parseInt(pair,16)/255;
    return sum+[.2126,.7152,.0722][i]*(v<=.04045?v/12.92:((v+.055)/1.055)**2.4);
  },0);
}
