/** 变更卡片与正文文件引用共用本地图标，不访问文件系统或加载外部资源。 */
export function createFileLabels({panel=false}={}){
  const rowSelector='[class~="group/turn-diff-file-row"]';
  // 文件图标以扩展名分组，特殊文件名优先于扩展名。
  const glyphs=new Map();
  for(const [names,mark,color] of [
    ['md mdx markdown','M↓','#5798f6'],['js mjs cjs jsx','JS','#c18a12'],['ts mts cts tsx','TS','#3987d8'],
    ['json jsonc json5','{}','#c18a12'],['yaml yml','Y','#9d7bea'],['toml ini cfg conf env .env','⚙','#8391a5'],
    ['rs','R','#d4774d'],['py pyw pyi','Py','#478ac4'],['css scss sass less','#','#6693ef'],
    ['html htm xml vue svelte','<>','#df7852'],['go','Go','#13a2ba'],['c h','C','#7291cb'],
    ['cpp cc cxx hpp','C+','#5784d5'],['cs','C#','#a071ce'],['java kt','J','#db784e'],
    ['sh bash zsh ps1 psm1 cmd bat','>_','#438ed9'],['sql','DB','#3e9ea9'],
    ['png jpg jpeg svg webp gif ico avif','image','#59aa82'],['.gitignore .gitattributes .gitmodules','git','#dd7859'],
    ['dockerfile','D','#468ae3'],['lock','lock','#8a95a5'],['txt log','file','#8592a5']
  ])for(const name of names.split(' '))glyphs.set(name,[mark,color]);

  function iconFor(filename){
    const name=filename.toLowerCase();
    const suffix=name.includes('.')?name.split('.').pop():'';
    return glyphs.get(name)??glyphs.get(suffix)??['file','currentColor'];
  }

  const paths={
    // Markdown 使用 18 × 8 的扁宽轮廓，避免字体回退改变箭头的高度和间距。
    'M↓':'M1 14V6h2.5l2.2 3.2L7.9 6h2.5v8H8V9.7L5.7 13 3.4 9.7V14z M14 6h2.5v4H19l-3.75 4-3.75-4H14z',
    file:'M4.5 3h6l5 5v9h-11z M10.5 3v5h5M7 11h6M7 14h4',
    lock:'M4 9h12v9H4z M6 9V6a4 4 0 0 1 8 0v3M10 12v3',
    image:'M2 3h16v14H2z M2 14l5-5 4 4 3-3 4 4 M13 6h1v1h-1z'
  };
  const node=(doc,name)=>doc.createElementNS('http://www.w3.org/2000/svg',name);
  const family='"Segoe UI", sans-serif';
  let measure;
  // 用大字号测量实际笔画，避开小字号取整。按可见边界居中，给宽字符和下伸笔画留白。
  function centerMark(text,mark){
    if(!measure){
      measure=text.ownerDocument.createElement('canvas').getContext('2d');
      measure.font='700 100px '+family;
      measure.direction='ltr';
    }
    const {actualBoundingBoxLeft:left,actualBoundingBoxRight:right,
      actualBoundingBoxAscent:top,actualBoundingBoxDescent:bottom}=measure.measureText(mark);
    // 在 20 × 20 的坐标系中限制字号为 17，笔画范围不超过 18 × 13。
    const scale=Math.min(17/100,18/(left+right),13/(top+bottom));
    text.setAttribute('x',10+(left-right)*scale/2);
    text.setAttribute('y',10+(top-bottom)*scale/2);
    text.setAttribute('text-rendering','geometricPrecision');
    text.style.font='700 '+(100*scale)+'px '+family;
    text.style.direction='ltr';
    text.style.letterSpacing='normal';
  }
  // 仅构造固定的本地 SVG。文件名本身不会拼入标记或样式。
  function draw(svg,mark,color){
    const doc=svg.ownerDocument;
    // 以 (10, 10) 为中心将视窗从 20 扩到 25，仅在图案定义处缩至 80%，保留宿主占位。
    svg.setAttribute('viewBox','-2.5 -2.5 25 25');
    if(paths[mark]){
      const p=node(doc,'path');
      p.setAttribute('d',paths[mark]);
      const solid=mark==='M↓';
      p.setAttribute('fill',solid?color:'none');
      p.setAttribute('stroke',solid?'none':color);
      if(!solid)p.setAttribute('stroke-width','1.6');
      svg.append(p);
    }else{
      const text=node(doc,'text');
      centerMark(text,mark);
      text.setAttribute('fill',color);
      text.setAttribute('stroke','none');
      text.textContent=mark;
      svg.append(text);
    }
  }

  // 同一图案只定义一次。引用节点不含文字，复制文件名时不会混入 JS、TS 等徽标。
  const symbols=new Map();
  let library;
  function symbolId(doc,mark,color){
    const key=mark+':'+color;
    if(symbols.has(key))return symbols.get(key);
    if(!library){
      library=node(doc,'svg');
      library.setAttribute('aria-hidden','true');
      library.setAttribute('data-codex-theme-symbols','');
      library.style.display='none';
      doc.body.append(library);
    }
    const symbol=node(doc,'symbol');
    draw(symbol,mark,color);
    let index=symbols.size;
    do{symbol.id='codex-theme-file-'+index++}while(doc.getElementById(symbol.id));
    library.append(symbol);
    symbols.set(key,symbol.id);
    return symbol.id;
  }

  // 常驻版两处共用图案。独立预览保留可单独复制的完整 SVG。
  function makeIcon(doc,mark,color,href){
    const svg=node(doc,'svg');
    svg.setAttribute('aria-hidden','true');
    svg.setAttribute('data-studio-file-icon',mark);
    if(panel){
      svg.setAttribute('viewBox','0 0 20 20');
      const use=node(doc,'use');
      use.setAttribute('href',href);
      svg.append(use);
    }else draw(svg,mark,color);
    return svg;
  }

  /** 只装饰助手回复的原生文件图标，保留尺寸、交互、文本和原始图形。 */
  function reference(svg,active){
    const link=active&&svg.matches('[data-user-message-file-icon="workspace"]')&&svg.closest('[data-file-reference]');
    const href=link&&link.getAttribute('data-prompt-link-href');
    const use=svg.querySelector(':scope > [data-codex-theme-glyph]');
    const name=href&&href.split(/[?#]/,1)[0].replace(/:\d+(?::\d+)?$/,'').split(/[\\/]/).pop();
    if(!name){
      use?.remove();
      svg.removeAttribute('data-codex-theme-reference');
      return;
    }
    const doc=svg.ownerDocument;
    const id='#'+symbolId(doc,...iconFor(name));
    if(use?.getAttribute('href')===id)return;
    const glyph=use??node(doc,'use');
    glyph.setAttribute('href',id);
    if(!use){
      glyph.setAttribute('data-codex-theme-glyph','');
      glyph.setAttribute('aria-hidden','true');
      svg.append(glyph);
      svg.setAttribute('data-codex-theme-reference','');
    }
  }

  // 目录只用于显示。保留 Windows 盘符、UNC 共享和远程 POSIX 根目录，不访问磁盘。
  const absolute=s=>typeof s==='string'&&/^(?:[a-z]:[\\/]|\/|\\\\[^\\])/i.test(s);
  function resolvePath(file,dir='',cwd='',full=''){
    const slash=s=>s.replaceAll('\\','/');
    if(!file||/[\\/\0]/.test(file)||typeof dir!=='string')return null;
    const relative=dir?slash(dir).replace(/\/+$/,'')+'/'+file:file;
    const explicit=absolute(full)&&slash(full).split('/').pop()===file;
    if(!explicit&&(/…|^(?:~|[a-z]:[^\\/]|[a-z]+:\/\/)/i.test(dir)||(!absolute(relative)&&!absolute(cwd))))return null;
    const path=slash(explicit?full:absolute(relative)?relative:slash(cwd).replace(/\/+$/,'')+'/'+relative);
    const root=path.match(/^(?:[A-Za-z]:\/|\/\/[^/]+\/[^/]+\/|\/(?!\/))/)?.[0];
    if(!root)return null;
    const parts=[];
    for(const part of path.slice(root.length).split('/')){
      if(part==='.'||!part)continue;
      if(part==='..'){
        if(!parts.length)return null;
        parts.pop();
      }else parts.push(part);
    }
    if(parts.pop()!==file)return null;
    const sep=root==='/'?'/':'\\';
    const directory=(root+parts.join('/')).replaceAll('/',sep);
    return {directory,path:directory+(parts.length?sep:'')+file};
  }

  // 原生行没有路径属性的版本，只查该按钮的上层组件，取最近的 cwd 和匹配文件名的路径。
  function metadata(button,file){
    let cwd=button.closest('[data-cwd]')?.getAttribute('data-cwd');
    let full=button.closest('[data-file-path]')?.getAttribute('data-file-path');
    const key=Object.keys(button).find(k=>k.startsWith('__reactFiber$'));
    let node=key&&button[key];
    for(let depth=0;node&&depth<48;depth++,node=node.return){
      const p=node.memoizedProps;
      if(!p)continue;
      if(!absolute(cwd)&&absolute(p.cwd))cwd=p.cwd;
      // 上层工作区可能包含其他文件的 path，只在文件行附近采信文件元数据。
      if(depth<8&&!absolute(full)){
        full=[p.absolutePath,p.filePath,p.path,p.file?.path,p.change?.path]
          .find(s=>absolute(s)&&s.split(/[\\/]/).pop()===file);
      }
      if(absolute(full)||(depth>=7&&absolute(cwd)))break;
    }
    return {cwd,full};
  }

  // 只增删标记过的装饰节点，保留原始标签和客户端处理点击、复制的逻辑。
  const marker=':is([data-studio-file-icon],[data-studio-file-dir])';
  function clear(doc){
    for(const node of doc.querySelectorAll(rowSelector+' '+marker))node.remove();
    library?.remove();
    library=null;
    symbols.clear();
  }
  // 常驻面板只传入发生变化的行，独立预览仍可同步整个文档。
  function sync(doc,previewRoot,rows=doc.querySelectorAll(rowSelector)){
    for(const row of rows){
      const file=row.querySelector('button .text-default');
      if(!file)continue;
      const label=file.parentElement;
      const name=file.textContent.trim();
      const [mark,color]=iconFor(name);
      const icon=label.querySelector(':scope > [data-studio-file-icon]');
      const href=panel?'#'+symbolId(doc,mark,color):null;
      if(icon?.dataset.studioFileIcon!==mark||(panel&&icon.firstElementChild?.getAttribute('href')!==href)){
        icon?.remove();
        file.before(makeIcon(doc,mark,color,href));
      }
      const original=label.querySelector(':scope > .text-codex-description:not([data-studio-file-dir])');
      const {cwd,full}=previewRoot?{cwd:previewRoot}:metadata(file.closest('button'),name);
      const info=resolvePath(name,original?.textContent.trim(),cwd,full);
      const old=label.querySelector(':scope > [data-studio-file-dir]');
      if(!info){old?.remove();continue}
      if(old?.title===info.path)continue;
      const dir=old??doc.createElement('span');
      dir.className='text-codex-description';
      dir.setAttribute('data-studio-file-dir','');
      dir.textContent=info.directory;
      dir.title=info.path;
      if(!old){
        if(original)original.before(dir);
        else file.after(dir);
      }
    }
  }
  // 装饰节点独立于原始路径，退出主题时直接移除，保留客户端原有文本。
  const withIcon=panel?'[data-codex-theme-file-icon]':':has(> [data-studio-file-icon])';
  const css=(panel?`
    [data-codex-theme-reference]{vertical-align:middle!important}
    [data-codex-theme-reference] > :not([data-codex-theme-glyph]){display:none!important}
    [data-codex-theme-glyph]{pointer-events:none!important}
  `:'')+`
    [data-studio-file-icon]{
      order:-2!important;flex:none!important;align-self:center!important;width:16px!important;height:16px!important;
      pointer-events:none!important;overflow:visible!important
    }
    [data-studio-file-dir]~.text-codex-description{display:none!important}
    [data-studio-file-dir]{min-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
    ${rowSelector} ${withIcon}{display:flex;align-items:baseline;min-width:0;column-gap:.5em}
    ${rowSelector} ${withIcon} > .text-default{order:-1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  `;
  return {sync,clear,css,resolvePath,iconFor,reference};
}
