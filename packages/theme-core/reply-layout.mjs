// 工作室、QuickJS 校验和 CSS 编译共用同一份参数表。数值依次为默认值、下限、上限和单位。
export const layoutGroups=[
  ['正文与段落','body',{
    lineHeight:['正文行高',1.65,1.2,2.4,'倍'],
    paragraphGap:['段落间距',.85,0,2,'em']
  }],
  ['标题层级','heading',{
    h1Scale:['一级标题字号',1.2,.8,2,'倍'],
    h2Scale:['二级标题字号',1.1,.8,2,'倍'],
    h3Scale:['三级标题字号',1,.8,2,'倍'],
    h1Gap:['一级标题上下间距',1,0,3,'em'],
    headingBefore:['二、三级标题上间距',1,0,3,'em'],
    headingAfter:['二、三级标题下间距',.5,0,2,'em']
  }],
  ['列表与缩进','list',{
    listIndent:['首层缩进',1.5,1,3,'em'],
    nestedIndent:['每级额外缩进',1.8,1,3,'em'],
    itemGap:['列表项间距',.35,0,1.5,'em'],
    listGap:['列表与正文间距',.75,0,2,'em']
  }],
  ['引用','quote',{
    quoteInset:['引用左内边距',.9,.25,2,'em'],
    quoteWidth:['引用竖线宽度',4,0,8,'px'],
    quoteGap:['引用上下间距',.85,0,2,'em'],
    quoteInk:['引用文字浓度',82,60,100,'%']
  }],
  ['分割线','divider',{
    dividerGap:['分割线上下间距',2,0,4,'em'],
    dividerWidth:['分割线粗细',1,0,4,'px']
  }],
  ['代码块与表格','blocks',{
    codeGap:['代码块上下间距',1,0,3,'em'],
    tableGap:['表格与正文间距',1,0,3,'em']
  }]
];
const fields=Object.assign({},...layoutGroups.map(([,,group])=>group));
export const layoutDefaults={...Object.fromEntries(Object.entries(fields).map(([key,[,value]])=>[key,value])),markers:'depth'};

/** 只保留用户显式指定的排版项。限制精度与范围，禁止将任意字符串传入样式表。 */
export function validateLayout(input){
  if(!input||typeof input!=='object'||Array.isArray(input)) throw Error('回答排版格式无效。');
  const result={};
  for(const [key,value] of Object.entries(input)){
    if(key==='markers'){
      if(!['native','depth'].includes(value)) throw Error('列表标记模式无效。');
    }else{
      if(!Object.hasOwn(fields,key)) throw Error('无法识别回答排版选项。');
      const [label,,min,max,unit]=fields[key];
      const integer=unit==='px'||unit==='%';
      if(!Number.isFinite(value)||value<min||value>max||
          (integer?!Number.isInteger(value):Number(value.toFixed(2))!==value)) throw Error(label+'数值无效。');
    }
    result[key]=value;
  }
  return result;
}

/** 只调整助手回复中的 Markdown 排版，保留任务框、代码内部、输入框和原生菜单。 */
export function layoutStyles({layout={},partial,appearance={},colors},reply,set,panel=false){
  const f=partial?layout:{...layoutDefaults,...layout};
  if(partial&&!Object.keys(f).length) return '';
  let css='';
  const skip=':not(:where(pre *,[data-code-block] *,[data-composer-input] *,[contenteditable="true"] *,[contenteditable="plaintext-only"] *,button *,[role="menu"] *))';
  const rule=(selector,styles,pseudo='')=>{
    if(styles) css+=reply+' '+selector+skip+pseudo+'{'+styles+'}\n';
  };
  // 独立预览直接匹配后继节点。常驻版由局部监听维护标记，保持原选择器的标签或属性权重。
  function before(subject,following,kinds){
    let condition=':has(+ '+following+')';
    if(panel){
      const markers=kinds.map(kind=>'[data-codex-theme-next~="'+kind+'"]').join(',');
      condition=kinds.includes('code')||kinds.includes('table')?
        ':is('+markers+')':':where('+markers+'):is(p,ul,ol)';
    }
    rule(subject+condition,set('margin-block-end',0));
  }
  const em=(property,value)=>value===undefined?'':set(property,value+'em');
  const body=appearance.chat?.size;
  const relative=value=>body?'calc('+body+'px * '+value+')':value+'em';
  // 原生正文可能含有不同字号的代码块，此时不能靠修改整条消息的字号来缩放列表。
  if(body&&(f.listIndent!==undefined||f.nestedIndent!==undefined)) rule(':is(ol,ul)',set('font-size',body+'px'));
  if(f.lineHeight!==undefined) rule(':is(p,li,blockquote)',set('line-height',f.lineHeight));
  if(f.paragraphGap!==undefined){
    before('p','p',['p']);
    rule('p + p',em('margin-block-start',f.paragraphGap));
  }
  if(!partial&&!appearance.strong?.weight) rule(':is(strong,b)',set('font-weight',600));
  // 已有的固定标题字号优先。标题与正文共享字号基准，一级标题上下使用同一间距。
  for(const level of [1,2,3]){
    const scale=f['h'+level+'Scale'];
    if(scale!==undefined&&!appearance.heading?.size)
      rule('h'+level,set('font-size',relative(scale))+set('line-height',1.5));
  }
  const space=value=>body?value*body+'px':'calc(var(--markdown-space, .25em) * '+(4*value)+')';
  if(f.h1Gap!==undefined) rule('h1',set('margin-block',space(f.h1Gap)));
  if(f.headingBefore!==undefined) rule(':is(h2,h3)',set('margin-block-start',space(f.headingBefore)));
  if(f.headingAfter!==undefined) rule(':is(h2,h3)',set('margin-block-end',space(f.headingAfter)));

  // 无序标记只按 ul 祖先计数。ol 影响缩进，不改变下一层圆点的形状。
  const normal=':not([class*="TaskList-"],[data-task-list],:has(> li > input[type="checkbox"]))';
  const list=':is(ol,ul)';
  if(f.markers==='depth'){
    for(const [depth,shape] of ['disc','circle','square'].entries()){
      rule('ul '.repeat(depth)+'ul'+normal,set('list-style-type',shape));
    }
  }
  if(f.listIndent!==undefined) rule(list+normal+':not('+reply+' '+list+' '+list+')',em('padding-inline-start',f.listIndent));
  if(f.nestedIndent!==undefined) rule(list+' '+list+normal,em('padding-inline-start',f.nestedIndent));
  if(f.itemGap!==undefined){
    rule('li + li',em('margin-block-start',f.itemGap));
    rule(':is(li,[data-markdown-list-item-content]) > '+list,em('margin-block-start',f.itemGap)+set('margin-block-end',0));
  }
  if(f.listGap!==undefined){
    before('p',list,['list']);
    rule('p + '+list,em('margin-block-start',f.listGap));
    before(list,'p',['p']);
    rule(list+' + p',em('margin-block-start',f.listGap));
  }
  const line=colors.line??'var(--border-medium, currentColor)';
  if(f.quoteWidth!==undefined){
    // 原生引用通过伪元素画线，统一改用边框，避免叠出第二条竖线。
    rule('blockquote',set('border-inline-start',f.quoteWidth+'px solid '+line));
    rule('blockquote',set('content','none'),'::after');
  }
  rule('blockquote',em('padding-inline-start',f.quoteInset));
  if(f.quoteGap!==undefined){
    rule('blockquote',em('margin-block',f.quoteGap)+set('padding-block',0));
    rule('blockquote > p:first-child',set('margin-block-start',0));
    rule('blockquote > p:last-child',set('margin-block-end',0));
  }
  if(f.quoteInk!==undefined&&!appearance.quote?.color){
    rule('blockquote',set('color','color-mix(in srgb, '+(colors.text??'currentColor')+' '+f.quoteInk+'%, '+(colors.chat??'Canvas')+')'));
  }
  rule('hr',(f.dividerGap===undefined?'':set('margin-block',relative(f.dividerGap)))+
    (f.dividerWidth===undefined?'':set('border',0)+set('border-top',f.dividerWidth+'px solid '+line)));
  // 不依赖相邻外边距折叠。原生段落带有间距，在列表项等容器内会使零间距仍有留白。
  const spaced=[],kinds=[];
  if(f.quoteGap!==undefined){spaced.push('blockquote');kinds.push('quote')}
  if(f.codeGap!==undefined){spaced.push('[data-code-block]','[class*="CodeViewport-"]');kinds.push('code')}
  if(f.dividerGap!==undefined){spaced.push('hr');kinds.push('hr')}
  if(spaced.length){
    const block=':is('+spaced.join(',')+')';
    before('p',block,kinds);
    rule(block+' + p',set('margin-block-start',0));
  }
  if(f.codeGap!==undefined){
    rule('[data-code-block]',set('margin-block',relative(f.codeGap)));
    // 预览与客户端都可能将代码拆成独立回复节点，首尾外距留给父容器处理。
    rule(':is('+reply+',li,[data-markdown-list-item-content]) > [data-code-block]:only-child',set('margin-block',0));
  }
  if(f.tableGap!==undefined){
    before(':is(p,ul,ol)','[data-markdown-table]',['table']);
    rule('[data-markdown-table] + :is(p,ul,ol)',em('margin-block-start',f.tableGap));
    rule(':is(p,ul,ol) + [data-markdown-table]',em('margin-block-start',f.tableGap));
  }
  return css;
}
