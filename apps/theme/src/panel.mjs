/** 在独立设置页或兼容外观页挂载面板，保留官方控件的 DOM 和事件树。 */
export function attachPanel(sheet,items,createGallery,createTypography,createFileLabels,watchStructure,createReplyTracker,revision,createSettingsNav) {
  const fileLabels=createFileLabels({panel:true,directoryEvent:sheet.directoryEvent});
  let current=null;
  const host=document.createElement('div');
  host.setAttribute('data-codex-theme-studio','appearance');
  host.style.cssText='display:block;width:100%;min-width:0;flex-shrink:0;grid-column:1/-1;container-type:inline-size;padding-block:4px 12px';
  // 只在面板紧接「视觉风格」标题时省去标题底边。移除面板，原生边框自动恢复。
  const panelStyle=`
    [data-settings-panel] section > :first-child:not([data-settings-search-entry]):has(+ [data-codex-theme-studio="appearance"]){border-bottom:0 !important}
    [data-settings-panel] > [data-codex-theme-covered]{display:none!important}
    [data-settings-nav-scroll-container] [data-codex-theme-muted]:not(:hover){background:transparent!important;box-shadow:none!important;color:inherit!important}
    [data-settings-nav-scroll-container] [data-codex-theme-nav]{cursor:var(--cursor-interaction,pointer)}
    [data-settings-nav-scroll-container] [data-codex-theme-nav][aria-current="page"]{background:var(--studio-selected,var(--color-background-secondary-ghost-hover,#8882))}
    [data-codex-theme-link]:hover span{text-decoration:underline}
  `;
  const shadow=host.attachShadow({mode:'open'});
  const style=document.createElement('style');
  style.textContent=`
    *{box-sizing:border-box}
    [hidden]{display:none!important}
    :host{color:var(--studio-text,var(--color-text,CanvasText));font-size:14px;line-height:1.5;
      --line:var(--studio-line,color-mix(in srgb,currentColor 16%,transparent));
      --surface:var(--studio-input,Canvas);--ink:var(--studio-inputText,CanvasText);
      --accent:var(--studio-accent,var(--color-text,currentColor));
      --track:var(--studio-side,color-mix(in srgb,currentColor 7%,transparent))}
    /* 旧版外观页只有逐行容器，禁止宿主给插入的面板额外绘制行尾线。 */
    :host::after{content:none!important}
    .surface{border:1px solid var(--line);border-radius:16px;min-width:0}
    section{min-width:0;margin:0;padding:15px 16px 16px}
    .row,.heading,.actions,.intro,.commands{display:flex;align-items:center;flex-wrap:wrap;gap:8px;min-width:0}
    .row{justify-content:space-between;gap:10px}
    .heading{flex:1 1 175px;gap:4px 10px}
    .actions{gap:10px}
    .maintenance{padding:12px 16px;border-top:1px solid var(--line);overflow-wrap:anywhere}
    .maintenance .row{justify-content:flex-start;gap:6px 10px}
    .maintenance p:not(:empty){margin-top:6px}
    .maintenance .notes{white-space:pre-wrap;max-height:9em;overflow:auto;user-select:text}
    .maintenance label{display:flex;align-items:center;gap:5px;cursor:pointer}
    .maintenance input{margin:0;accent-color:var(--accent)}
    .maintenance strong{font-size:13px;font-weight:500;flex:auto}
    .official{padding:11px 16px;border-radius:0 0 15px 15px;background:color-mix(in srgb,currentColor 4%,transparent)}
    .intro{flex:1 1 280px;gap:4px 10px}
    h3,p{margin:0}
    h3{font:inherit;font-weight:600;flex:none}
    .official h3{display:flex;align-items:center;gap:6px;font-size:13px;font-weight:500}
    .official h3 svg{width:15px;height:15px;color:color-mix(in srgb,currentColor 75%,transparent)}
    .badge{display:block;min-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;
      font-size:12px;line-height:21px;border-radius:99px;padding:0 8px;color:var(--accent);
      font-weight:500;background:color-mix(in srgb,var(--accent) 10%,transparent)}
    .badge::before{content:"";display:inline-block;vertical-align:2px;width:6px;height:6px;border-radius:50%;margin-right:6px;background:currentColor}
    .surface.native .badge{color:inherit;background:color-mix(in srgb,currentColor 6%,transparent)}
    .surface.native .badge::before{display:none}
    p,label{font-size:12px;line-height:18px;color:color-mix(in srgb,currentColor 72%,transparent)}
    .list{display:flex;align-items:center;gap:2px;padding:3px;max-width:100%;background:var(--track);border-radius:999px;
      box-shadow:inset 0 0 0 1px #1929190e,inset 0 1px 3px #15291709}
    button{font:inherit;display:inline-flex;align-items:center;justify-content:center;gap:6px;cursor:pointer;
      color:var(--ink);background:var(--surface);border:1px solid var(--line);
      border-radius:999px;min-height:28px;max-width:100%;padding:3px 11px;font-size:13px;font-weight:500}
    button:hover:not(:disabled){background:color-mix(in srgb,var(--ink) 5%,var(--surface))}
    button:disabled{opacity:.48;cursor:default}
    .commands svg,.reset svg{width:14px;height:14px}
    .commands [aria-expanded=true] svg{transform:rotate(180deg)}
    .commands [aria-expanded=true]{border-color:var(--accent);color:var(--accent)}
    .list button{border:none;display:grid;place-items:center;background:none;color:inherit;
      border-radius:999px;width:32px;min-width:22px;height:26px;min-height:0;padding:0}
    .list button:hover:not(:disabled),.reset:hover:not(:disabled){background:color-mix(in srgb,currentColor 7%,transparent)}
    .list button[aria-pressed=true]{box-shadow:0 1px 3px #14251519,0 0 0 1px #1425150d;background:var(--surface);color:var(--accent)}
    :focus-visible{outline:2px solid var(--accent);outline-offset:2px}
    svg{width:16px;height:16px;display:block;fill:none;stroke:currentColor;stroke-width:1.75;stroke-linecap:round;stroke-linejoin:round}
    .feedback:not(:empty),details{margin-top:12px;font-size:13px;overflow-wrap:anywhere}
    .feedback:not(:empty){display:flex;align-items:center;flex-wrap:wrap;gap:8px}
    .feedback span,details span{flex:1 1 120px}
    details summary{cursor:pointer}
    details .row{margin-top:7px}
    details [aria-pressed=true]{color:var(--accent);border-color:var(--accent)}
    .fonts{display:grid;grid-template-columns:repeat(3,minmax(0,1fr)) auto;gap:12px;align-items:end;margin-top:16px}
    label{display:grid;gap:6px;min-width:0}
    /* 与外观页的字体按钮共用胶囊尺寸。保留 select 的键盘操作、表单值和无障碍语义。 */
    .picker{position:relative;display:block;min-width:0;color:var(--studio-text,CanvasText)}
    .picker svg{position:absolute;inset-inline-end:12px;top:7px;width:14px;height:14px;opacity:.5;pointer-events:none}
    select{appearance:none;display:block;width:100%;min-width:0;height:28px;cursor:var(--cursor-interaction,default);
      border-radius:9999px;border:1px solid var(--line);background:var(--studio-chat,var(--surface));color:inherit;
      padding:0 30px 0 12px;font:inherit;font-size:13px;font-weight:430;line-height:18px;text-overflow:ellipsis;white-space:nowrap}
    select:hover,select:open{background:var(--studio-hover,var(--track))}
    @supports (appearance:base-select){
      select,select::picker(select){appearance:base-select}
      select{display:flex;align-items:center;overflow:hidden}
      select::picker-icon{display:none}
      /* 清除浏览器为弹层附加的触发器最小宽度，宽屏下仍保持官方菜单的尺寸。 */
      select::picker(select){min-inline-size:0;width:min(240px,calc(100vw - 24px));max-height:min(350px,70vh);overflow:auto;
        color:var(--studio-menuText,var(--studio-text,CanvasText));background:var(--studio-menu,var(--surface));border:0;border-radius:16px;
        padding:6px;margin-block:4px;box-shadow:0 0 0 .5px var(--line),0 8px 16px -4px #0002}
      option{font-size:13px;font-weight:430;line-height:1.4286;display:flex;align-items:center;gap:8px;
        padding:5px 8px;border-radius:12px;cursor:var(--cursor-interaction,default)}
      option:hover,option:focus-visible{background:color-mix(in srgb,currentColor 9%,transparent);outline:none}
      option::checkmark{order:1;margin-inline-start:auto;color:var(--accent)}
    }
    .reset{font-size:12px;font-weight:430;padding:3px 5px;background:transparent;color:inherit;border:0}
    .width-row,.plans-row{margin-top:16px;gap:8px 16px}
    .width-title{display:flex;flex-wrap:wrap;align-items:baseline;gap:2px 10px;font-size:13px;font-weight:500}
    .width-title small{font-size:12px;font-weight:400;color:color-mix(in srgb,currentColor 68%,transparent)}
    .width-modes{display:flex;gap:2px;padding:3px;border-radius:99px;background:var(--track)}
    .width-modes button{min-width:50px;min-height:26px;padding:2px 10px;border:0;background:transparent;color:inherit;white-space:nowrap}
    .width-modes button:hover{background:color-mix(in srgb,currentColor 7%,transparent)}
    .width-modes button[aria-pressed=true]{background:var(--surface);color:var(--accent);box-shadow:0 1px 3px #14251519,0 0 0 1px #1425150d}
    @container (max-width:655px){
      .heading{flex-basis:100%}.actions{width:100%;justify-content:space-between}
      .fonts{gap:8px}.reset{width:28px}.reset span{display:none}
    }
    @container (max-width:550px){
      section{padding:13px}.official{padding:10px 13px}.intro{flex-basis:170px}
      .fonts{grid-template-columns:1fr;margin-top:14px}
      label{grid-template-columns:66px minmax(0,1fr);align-items:center}
      .reset{width:auto;justify-self:end;min-height:22px}.reset span{display:inline}
      .width-row,.plans-row{margin-top:12px}
    }
    @container (max-width:455px){
      .list,.commands,.width-modes{width:100%}.list button,.width-modes button{flex:1}
      .commands button{flex:1 1 auto;padding-inline:8px;white-space:nowrap}
      .official button{width:100%}.intro{flex-basis:100%}
    }
    @container (max-width:285px){.commands svg{display:none}.width-modes button{min-width:0;padding-inline:4px}}
    /* 独立页沿用官方阅读列与行密度。紧凑面板可回退到外观页。 */
    .dedicated{display:none}
    button.setting-switch{width:32px;min-width:32px;min-height:0;height:19px;padding:2px;border:0;
      background:color-mix(in srgb,currentColor 26%,transparent);color:inherit}
    .setting-switch::before{content:"";width:15px;height:15px;border-radius:50%;margin-right:auto;
      background:white;box-shadow:0 1px 2px #0002}
    button.setting-switch[aria-checked=true],button.setting-switch[aria-checked=true]:hover:not(:disabled){
      background:var(--studio-accent,var(--app-color-background-accent,#187353))}
    .setting-switch[aria-checked=true]::before{margin-left:auto;margin-right:0}
    button.setting-switch:hover:not(:disabled){filter:brightness(.92)}
    button.setting-switch[aria-checked=false]:hover:not(:disabled){background:color-mix(in srgb,currentColor 38%,transparent)}
    .plans-row .width-title,.theme-row .width-title{flex:1 1 120px}
    :host([data-standalone]){
      max-width:48rem;margin-inline:auto!important;font-size:13px;line-height:1.43;
      --line:var(--studio-line,var(--color-border,color-mix(in srgb,currentColor 14%,transparent)));
      --muted:var(--color-text-secondary,color-mix(in srgb,currentColor 67%,transparent));
      --surface:var(--studio-chat,var(--app-color-background-surface,Canvas));
      --ink:var(--studio-text,var(--color-text,CanvasText));
      color:var(--ink);
      .dedicated{display:block}
      .official{display:none}
      .surface{border:0;border-radius:0;padding-bottom:20px}
      h1{font-size:24px;font-weight:400;line-height:1.2;margin:0 0 32px}
      h2{font-size:13px;font-weight:500;line-height:1.43;margin:0;padding-bottom:10px;border-bottom:1px solid var(--line)}
      section,.maintenance{padding:0;border:0}
      .theme-row,.plans-row,.width-row,.theme-options,.fonts label,.maintenance .row{
        display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px 12px;
        min-height:44px;margin:0;padding:10px 0;font-size:13px;font-weight:400;color:inherit}
      .theme-row,.fonts label,.plans-row:not(:last-child){border-bottom:1px solid var(--line)}
      .width-title{flex-direction:column;align-items:flex-start;gap:2px;font-weight:400}
      .width-title small,p{font-size:13px;color:var(--muted);line-height:1.43}
      .theme-options h3{font-size:13px;font-weight:400}
      .brand{display:none}
      .theme-options .dedicated{display:inline}
      .heading{flex-basis:auto}
      .theme-options,.actions,.commands{gap:8px}
      .fonts{display:block;margin:0}
      .fonts .picker{width:min(230px,58%)}
      .font-heading{display:flex;align-items:center;justify-content:space-between;border-bottom:1px solid var(--line);padding-bottom:8px;gap:8px}
      .font-heading h2{border:none;padding:0}
      .font-heading,.enhancements,.maintenance{margin-top:var(--settings-section-gap,36px)}
      .enhancements p{margin:6px 0 0}
      .font-heading .reset{width:auto}
      .font-heading .reset span{display:inline}
      .maintenance .row{justify-content:flex-start}
      .maintenance strong{font-size:13px;font-weight:400}
      .maintenance label{display:flex;align-items:center;gap:6px;font-size:13px}
      .maintenance input{accent-color:var(--accent)}
      .maintenance p:not(:empty){margin-top:4px}
      @container (max-width:455px){
        .actions{width:100%}
        .fonts .picker{width:62%}
        .maintenance strong{flex-basis:100%}
      }
    }
  `;
  const el=(tag,text,cls)=>{const node=document.createElement(tag);if(text)node.textContent=text;if(cls)node.className=cls;return node};
  // 装饰图标随主题着色，可访问名称由所在控件提供。
  function icon(d,size=24){
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.setAttribute('viewBox','0 0 '+size+' '+size);
    svg.setAttribute('aria-hidden','true');
    const path=document.createElementNS(svg.namespaceURI,'path');
    path.setAttribute('d',d);
    svg.append(path);
    return svg;
  }
  const action=(text,run,cls)=>{
    const button=el('button',text,cls);
    button.type='button';
    button.addEventListener('click',event=>{if(event.isTrusted)run()});
    return button;
  };
  const surface=el('div','','surface'),section=el('section'),top=el('div','','row'),heading=el('div','','heading');
  const status=el('span','','badge'),list=el('div','','list'),fields=el('div','','fonts');
  const official=el('section','','official row'),intro=el('div','','intro'),note=el('p');
  section.setAttribute('aria-label','Codex Theme');
  official.setAttribute('aria-label','官方基础主题');
  status.setAttribute('aria-live','polite');
  list.setAttribute('role','group');
  list.setAttribute('aria-label','内置配色');
  const reset=action('',()=>{
    const fonts={...current.fonts};
    delete fonts[current.last];
    commit({...current,fonts},{type:'ResetFonts',theme:current.last});
  },'reset');
  reset.title='恢复默认字体';
  reset.setAttribute('aria-label',reset.title);
  reset.append(icon('M3 4v6h6M3 10a9 9 0 1 1 2.2 8.1'),el('span',reset.title));
  const restore=action('启用 Codex Theme',()=>choose(current.last));
  const native=action('切至 ChatGPT 基础主题',()=>choose('native'));
  const title=el('h1','Codex Theme','dedicated');
  const themeRow=el('div','','row theme-row dedicated');
  const themeLabel=el('div','主题美化','width-title');
  function toggle(name,run){
    const control=action('',run,'setting-switch');
    control.setAttribute('role','switch');
    control.setAttribute('aria-label',name);
    return control;
  }
  const themeToggle=toggle('主题美化',()=>choose(current.choice==='native'?current.last:'native'));
  themeRow.append(themeLabel,themeToggle);
  const paletteTitle=el('h3');
  paletteTitle.append(el('span','Codex Theme','brand'),el('span','配色方案','dedicated'));
  heading.append(paletteTitle,status);
  top.classList.add('theme-options');
  const actions=el('div','','actions'),commands=el('div','','commands');
  const gallery=createGallery(items.filter(item=>item.id!=='native'),item=>choose(item.id));
  gallery.trigger.append(icon('m6 9 6 6 6-6'));
  const upload=el('input');
  upload.type='file';
  upload.accept='.cdtheme';
  upload.hidden=true;
  const add=action('导入主题',()=>upload.click());
  add.prepend(icon('M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4'));
  const library=el('div','','library'),feedback=el('div','','feedback');
  feedback.setAttribute('role','status');
  const busyHint=el('span','其他窗口正在导入主题');
  const removalButtons=[];
  busyHint.setAttribute('role','status');
  busyHint.hidden=true;
  let request=null,importBusy=false,libraryPending=false,token=null;
  function syncImport(){
    busyHint.hidden=!importBusy;
    upload.disabled=add.disabled=importBusy||libraryPending||!!token;
    for(const button of removalButtons)button.disabled=add.disabled;
  }
  function clearPrompt(){
    token=null;
    feedback.replaceChildren();
    syncImport();
  }
  function cancel(){
    if(token)post({type:'Library',op:{action:'cancel',token}});
    clearPrompt();
  }
  function send(op){
    if(disposed||importBusy||libraryPending)return;
    libraryPending=true;
    post({type:'Library',op});
    syncImport();
    feedback.textContent='正在处理主题包…';
  }
  function confirmChange(label,text,op){
    feedback.replaceChildren(el('span',text),action(label,()=>send(op)),action('取消',cancel));
  }
  function respond(result){
    libraryPending=false;
    if(result.cancelled){syncImport();return}
    if(result.error){clearPrompt();feedback.textContent=result.error;return}
    if(!host.isConnected){
      post({type:'Library',op:{action:'cancel',token:result.token}});
      clearPrompt();
      return;
    }
    token=result.token;
    syncImport();
    const {author,version,description,license}=result.meta;
    const msg=[result.name,author,'v'+version,description,license,
      result.previous?'更新「'+result.previous+'」并应用？':'导入并应用？','请只安装可信来源的主题。'].filter(Boolean).join(' · ');
    confirmChange(result.previous?'确认更新':'确认导入',msg,{action:'install',token:result.token});
  }
  upload.onchange=()=>{
    const file=upload.files[0];
    upload.value='';
    if(!file||add.disabled)return;
    if(!/\.cdtheme$/i.test(file.name)||file.size>512*1024){respond({error:'请选择不超过 512 KB 的 .cdtheme 文件。'});return}
    const reader=new FileReader();
    reader.onload=()=>send({action:'inspect',data:reader.result.split(',')[1]});
    reader.onerror=()=>respond({error:'主题包读取失败。'});
    reader.readAsDataURL(file);
  };
  commands.append(gallery.trigger,add,busyHint);
  actions.append(list,commands);
  const imported=items.filter(v=>v.id.startsWith('user-'));
  const personal=[];
  if(imported.length){
    const details=el('details');
    details.append(el('summary','我的主题 · '+imported.length));
    for(const item of imported){
      const row=el('div','','row');
      const select=action(item.name,()=>choose(item.id));
      const remove=action('移除',()=>confirmChange('确认移除','移除「'+item.name+'」？原始主题包会保留。',{action:'remove',id:item.id}));
      remove.setAttribute('aria-label','移除 '+item.name);
      removalButtons.push(remove);
      const meta=el('span',[item.meta.author,'v'+item.meta.version].filter(Boolean).join(' · '));
      meta.title=item.meta.description;
      row.append(select,meta,remove);
      personal.push([item.id,select]);
      details.append(row);
    }
    library.append(details);
  }
  top.append(heading,actions);
  const fontHeading=el('div','','font-heading dedicated');
  fontHeading.append(el('h2','字体与排版'));
  const enhancements=el('div','','enhancements');
  enhancements.append(el('h2','对话增强','dedicated'));
  section.append(el('h2','主题','dedicated'),themeRow,top,gallery.host,library,upload,feedback,fontHeading,fields);
  const officialTitle=el('h3','官方基础主题');
  const lock=icon('M7 10V7a5 5 0 0 1 10 0v3M5 10h14v11H5zM12 14v3');
  officialTitle.prepend(lock);
  intro.append(officialTitle,note);
  official.append(intro,native,restore);
  // 更新说明始终以纯文本展示。只传递枚举操作，安装目标由本地进程重新校验。
  const maintenance=el('div','','maintenance'),tools=el('div','','row');
  maintenance.setAttribute('role','group');
  maintenance.setAttribute('aria-label','版本与更新');
  const versions=el('strong'),compat=el('p'),notice=el('p'),notes=el('p','','notes');
  notice.setAttribute('role','status');
  let state;
  function maintain(maintenance,values={}){
    if(request)return;
    request={maintenance,...values};
    post({type:'Maintenance',op:request});
    // 请求处理结束后状态可能与上次完全相同，避免留下过期的进度文案。
    if(maintenance==='update')notice.textContent='正在准备更新…';
  }
  const check=action('检查更新',()=>maintain('check'));
  const update=action('立即更新',()=>maintain('update',{version:state.release.latest}));
  const safe=action('进入安全模式',()=>maintain('safe-mode',{on:!state.safe}));
  const automatic=el('label'),auto=el('input');
  auto.type='checkbox';
  auto.addEventListener('change',event=>{if(event.isTrusted)maintain('auto-check',{on:auto.checked})});
  automatic.append(auto,'自动检查');
  tools.append(versions,check,update,automatic,safe);
  maintenance.append(el('h2','关于与更新','dedicated'),tools,compat,notice,notes);
  surface.append(title,section,maintenance,official);
  function showMaintenance(info){
    if(!info||JSON.stringify(info)===JSON.stringify(state))return;
    state=info;
    const {release,safe:paused,configured,busy}=info;
    versions.textContent='v'+info.current+(release?' · 最新 v'+release.latest:'');
    safe.textContent=paused?'退出安全模式':'进入安全模式';
    section.hidden=official.hidden=paused;
    auto.checked=info.auto;
    auto.disabled=!configured;
    check.disabled=busy||!configured;
    update.hidden=!release?.available;
    update.disabled=busy;
    const mode=info.installMode==='full'?'完整安装':info.installMode==='service-only'?'仅服务':'';
    compat.textContent=[mode,paused?'安全模式':''].filter(Boolean).join(' · ');
    notice.textContent=info.message||(!configured?'未配置在线更新源。':'');
    notes.textContent=release?.notes?'更新说明\n'+release.notes:'';
  }
  shadow.append(style,surface);

  const {textFonts,codeFonts,defaults:fontDefaults,faces,fontCss}=createTypography();
  const defaults=id=>fontDefaults(items.find(v=>v.id===id));
  const inputs={};
  for(const [key,label,choices] of [['ui','界面字体',textFonts],['body','正文字体',textFonts],['code','代码字体',codeFonts]]){
    const row=el('label',label),select=el('select');
    select.setAttribute('aria-label',label);
    for(const [id,[name,family]] of Object.entries(choices)){
      const option=el('option',name);
      option.value=id;
      option.style.fontFamily=family;
      select.append(option);
    }
    select.onchange=event=>{
      if(!event.isTrusted||current.choice==='native'||!Object.hasOwn(choices,select.value))return;
      const id=current.choice;
      const next={...(current.fonts[id]??defaults(id)),[key]:select.value};
      commit({...current,fonts:{...current.fonts,[id]:next}},{type:'SetFont',theme:id,slot:key,font:select.value});
    };
    inputs[key]=select;
    const picker=el('span','','picker');
    picker.append(select,icon('m3 6 5 5 5-5',16));
    row.append(picker);
    fields.append(row);
  }
  fields.append(reset);

  // 宽度属于本机阅读偏好。更换配色和重置字体都不改变它。
  const widthRow=el('div','','width-row row'),widthTitle=el('div','对话区宽度','width-title');
  const widthHint=el('small'),modes=el('div','','width-modes');
  const defaultWidth={mode:'default'};
  const widthModes=[
    ['narrow','窄','最大 640 px'],['default','默认','跟随客户端'],
    ['wide','宽','最大 960 px'],['full','填充','预留边距和目录空间']
  ];
  modes.setAttribute('role','group');
  modes.setAttribute('aria-label','对话区宽度');
  for(const [mode,label,hint] of widthModes){
    const option=action(label,()=>{
      const width=current.conversationWidth??defaultWidth;
      if(mode!==width.mode)commit({...current,conversationWidth:{mode}},{type:'SetWidth',mode});
    });
    option.title=hint;
    modes.append(option);
  }
  widthTitle.append(widthHint);
  widthRow.append(widthTitle,modes);
  section.append(widthRow);

  // 全局工具和回复偏好只在用户点击时写入，与本机显示选项分开。
  const preferences=new Map();
  const styles=el('div','','enhancements');
  styles.append(el('h2','回复样式','dedicated'));
  function option(key,name,hint,local=false){
    const row=el('div','','plans-row row'),label=el('div',name,'width-title');
    const control=toggle(name,()=>{
      const enabled=!current.preferences[key];
      commit({...current,preferences:{...current.preferences,[key]:enabled}},{type:'SetPreference',key,enabled});
    });
    control.title=hint;
    row.append(label,control);
    preferences.set(key,{control,hint,local});
    (local?styles:enhancements).append(row);
  }
  option('updatePlan','任务规划（update_plan）','允许模型调用规划工具，不强制每轮生成计划');
  const plansRow=el('div','','plans-row row'),plansTitle=el('div','动态任务清单','width-title');
  const plans=toggle('动态任务清单',()=>{
    const enabled=!current.taskPlans;
    commit({...current,taskPlans:enabled},{type:'SetPlans',enabled});
  });
  plansRow.append(plansTitle,plans);
  enhancements.append(plansRow);
  option('visualize','主动可视化','按需使用图表和交互式演示');
  const globalHint=el('p','任务规划和主动可视化会修改全局配置，重启后在新会话生效。');
  enhancements.append(globalHint);
  option('formatting','排版优化','段落、标题、列表缩进、引用、代码和表格',true);
  option('diagrams','Mermaid 图表配色','新渲染的图表使用主题节点配色',true);
  option('fileIcons','文件图标与路径','替换回复和变更列表中的文件图标，补全目录',true);
  section.append(enhancements,styles);

  // 官方模式保留选择，切回 Codex Theme 时恢复。宽度设置不写入主题包。
  function showWidth(width,enabled){
    widthRow.hidden=!enabled;
    widthModes.forEach(([mode,,hint],i)=>{
      const active=mode===width.mode;
      modes.children[i].setAttribute('aria-pressed',String(active));
      if(active)widthHint.textContent=hint;
    });
  }

  // 原生对话列的上限包含左右内边距。使用内容宽度计算外框，保留侧栏、分屏和滚动条的空间。
  function conversationCss({mode}){
    const limit=mode==='narrow'?'640px':mode==='wide'?'960px':mode==='full'?'100%':null;
    if(!limit)return '';
    const timeline=':is(.thread-scroll-container,[data-app-action-timeline-scroll],[data-app-action-timeline])';
    const band='[class~="max-w-(--thread-body-max-width)"]';
    const reply=timeline+' [data-markdown-text-style="assistant-message"]';
    const outer=mode==='full'?'100%':'calc('+limit+' + 2 * var(--thread-body-inline-padding,var(--padding-toolbar,16px)))';
    // 桌面端正文为滚动条在左右各留一份宽度，绝对定位的页脚不占这份空间。
    // 用空网格列同步系统滚动条宽度，跳过已由客户端处理的首页输入框。
    const footer='.thread-scroll-container[class~="electron:[scrollbar-gutter:stable_both-edges]"] '+
      '[data-thread-scroll-footer] .thread-composer-column:not(:has([data-composer-match-home-size]))';
    // 客户端仅在正文外框左侧至少有 48px 时才挂载目录条。额外 1px 防止缩放取整，
    // 不能依赖目录条本身判断是否留白。极窄窗口优先保证对话列和输入框的操作空间。
    const rail=timeline+'[data-codex-theme-rail] '+band;
    return `@media screen {
      ${timeline} ${band},${band}:has([data-composer-input],.composer-surface-chrome){
        --thread-content-max-width:${limit}!important;
        --thread-body-max-width:${outer}!important;
      }
      ${rail}{
        --studio-rail:clamp(0px,100% - 320px,49px);
        --thread-body-max-width:min(${outer},100% - var(--studio-rail))!important;
        margin-left:max(var(--studio-rail),(100% - var(--thread-body-max-width)) / 2)!important;
        margin-right:auto!important;
      }
      ${footer}{display:grid;grid-template-columns:auto minmax(0,1fr) auto}
      ${footer}::before,${footer}::after{
        content:"";overflow:hidden;scrollbar-gutter:stable;scrollbar-width:inherit;
      }
      ${reply} [data-markdown-table]{
        --markdown-table-gutter:0px!important;--markdown-table-panel-gutter:0px!important;
      }
      ${reply} :is([data-code-block],[data-markdown-table]){
        width:100%!important;max-width:100%!important;min-width:0!important;
      }
    }`;
  }

  // 优先使用本机字体。便携字体仅加入当前文档，回到官方主题或移除面板时一并释放。
  const loaded=new Map(),waiting=new Set(),checked=new Set();
  let disposed=false,transfer=null;
  function releaseFonts(){
    transfer=null;
    for(const face of loaded.values())document.fonts.delete(face);
    loaded.clear();
    checked.clear();
    waiting.clear();
  }
  function requestFonts(fonts){
    const needed=new Set([fonts.ui,fonts.body,fonts.code,'slab']);
    if([fonts.ui,fonts.body].some(id=>textFonts[id][1].includes('Studio Sarasa UI')))needed.add('sarasa');
    for(const id of needed){
      if(!Object.hasOwn(faces,id)||checked.has(id))continue;
      checked.add(id);
      new FontFace('Studio Probe','local("'+faces[id][0]+'")').load().catch(()=>{
        if(!disposed&&current?.choice!=='native'&&!loaded.has(id)){
          waiting.add(id);
          post({type:'Font',id});
        }
      });
    }
  }
  function loadFace(id,bytes){
    const [,family,weight]=faces[id];
    const face=new FontFace(family,bytes,{weight});
    loaded.set(id,face);
    face.load().then(()=>{
      if(loaded.get(id)===face)document.fonts.add(face);
    }).catch(()=>{if(loaded.get(id)===face)loaded.delete(id)});
  }
  // 服务逐块投递同一份已校验字体。撤销后不允许旧编号影响下一轮传输。
  function fontBlock(token,kind,id,offset,data){
    if(disposed||current?.choice==='native'||!waiting.has(id))return false;
    if(kind==='begin'){
      const sizes={googleCode:126224,google:3910784,inter:876576,slab:25733364,sarasa:24049996};
      if(!Object.hasOwn(sizes,id)||offset!==sizes[id])return false;
      transfer={token,id,bytes:new Uint8Array(offset),next:0};
      return true;
    }
    if(!transfer||transfer.token!==token||transfer.id!==id)return false;
    const job=transfer;
    transfer=null;
    if(kind==='cancel')return true;
    if(offset!==job.next)return false;
    if(kind==='chunk'){
      if(typeof data!=='string'||data.length>349528)return false;
      const chunk=Uint8Array.fromBase64?Uint8Array.fromBase64(data):Uint8Array.from(atob(data),c=>c.charCodeAt(0));
      if(!chunk.length||chunk.length>262144||offset+chunk.length>job.bytes.length)return false;
      job.bytes.set(chunk,offset);
      job.next+=chunk.length;
      transfer=job;
      return true;
    }
    if(kind!=='finish'||offset!==job.bytes.length)return false;
    waiting.delete(id);
    loadFace(id,job.bytes);
    return true;
  }

  const paths={
    0:'M5 14 12 3v11zm9-6 4 6h-4zM3 17h18l-3 3H7z',
    1:'M12 21v-7M12 15C5 15 3 12 3 7c6 0 9 3 9 8Zm0-4c0-5 3-8 9-8 0 5-3 8-9 8Z',
    2:'M20 15A9 9 0 0 1 9 4a9 9 0 1 0 11 11ZM17 3v6m-3-3h6',
    3:'M12 6C9 4 5 4 2 5v14q5-2 10 0 5-2 10 0V5q-5-1-10 1v13M5 9h4m6 0h4M5 13h4m6 0h4',
    4:'M5 18C1 9 10 4 20 3c1 10-4 19-13 15M3 21 14 10'
  };
  const buttons=[];
  for(const key of ['0','1','3','4','2']){
    const item=items.find(v=>v.id===key);
    if(!item)continue;
    const button=action('',()=>choose(key));
    button.title=item.name;
    button.setAttribute('aria-label',item.name);
    button.append(icon(paths[key]));
    buttons.push([key,button]);
    list.append(button);
  }

  function choose(id){
    if(current.choice===id)return;
    commit({...current,choice:id,last:id==='native'?current.last:id},{type:'SetTheme',id});
  }
  const outstanding=new Map();
  let sequence=0,version=0n,confirmed;
  function post(op){
    if(disposed||!sheet.channel)return;
    const id=++sequence;
    if(op.type!=='Font')outstanding.set(id,op.type);
    window.__codexThemeBridge(JSON.stringify({owner:sheet.owner,scope:sheet.channel,id,op}));
  }
  function commit(next,op){
    apply(next);
    post(op);
  }
  // 确认和快照相互独立。尚有后续预览时先记住最新权威值，避免旧确认造成闪回。
  function snapshot(message){
    if(disposed||message.owner!==sheet.owner||message.scope!==sheet.channel)return false;
    const kind=outstanding.get(message.ack);
    if(kind)outstanding.delete(message.ack);
    if(kind==='Maintenance'){request=null;state=null}
    if(message.controls)showMaintenance(message.controls);
    if(typeof message.importBusy==='boolean'){
      importBusy=message.importBusy;
      if(importBusy&&!libraryPending)clearPrompt();
      else syncImport();
    }
    if(message.importExpired)respond({error:'导入确认已过期，请重新选择文件。'});
    // 双窗同一时刻送达时，失败方已有实时占用提示，释放后不留下过期的错误文本。
    if(message.library){
      if(importBusy&&message.library.error){libraryPending=false;clearPrompt()}
      else respond(message.library);
    }
    if(message.error){
      if(token)cancel();
      respond({error:message.error});
    }
    if(message.selection&&/^\d{1,20}$/.test(message.version)&&BigInt(message.version)>=version){
      version=BigInt(message.version);
      confirmed=message.selection;
    }
    if(confirmed&&![...outstanding.values()].some(x=>x.startsWith('Set')||x==='ResetFonts')&&
      JSON.stringify(confirmed)!==JSON.stringify(current))apply(confirmed);
    return true;
  }
  // 切回官方时只保留面板自身的布局规则，不覆盖官方主题或字体。
  let stopTracking,tracking;
  function apply(next){
    const item=items.find(v=>v.id===next.last);
    const enabled=next.choice!=='native';
    const fonts=next.fonts[next.last]??defaults(next.last);
    const width=next.conversationWidth??defaultWidth;
    gallery.mark(next.choice);
    for(const [key,button] of personal)button.setAttribute("aria-pressed",String(key===next.choice));
    const prefs=next.preferences??{};
    const formatting=enabled&&prefs.formatting!==false,icons=enabled&&prefs.fileIcons!==false;
    const track=enabled?JSON.stringify([formatting,icons]):'';
    if(track!==tracking){
      stopTracking?.();
      if(!icons)fileLabels.clear(document);
      const labels=icons?fileLabels:null;
      const replies=formatting||icons?createReplyTracker(labels,formatting):null;
      stopTracking=enabled?watchStructure(labels,replies,formatting):null;
      tracking=track;
    }
    // 诊断读取实际层叠结果，区分主动切回官方外观和主题样式未加载。
    const marker=':root{--codex-theme-mode:'+(enabled?'theme':'native')+'}'+(mountedOnce?readyMarker:'');
    const theme=enabled?[
      fontCss(fonts,item.finish,formatting,item.partial),icons?fileLabels.css:'',
      prefs.diagrams!==false?item.diagramCss:'',item.css,formatting?item.replyCss:'',
      item.customCss,lockStyle,conversationCss(width)
    ].join(''):'';
    sheet.replaceSync(panelStyle+theme+marker);
    current=next;
    if(enabled)requestFonts(fonts);
    else releaseFonts();
    for(const [key,button] of buttons)button.setAttribute('aria-pressed',String(key===current.choice));
    for(const [key,input] of Object.entries(inputs))input.value=fonts[key];
    surface.classList.toggle('native',!enabled);
    showWidth(width,enabled);
    themeToggle.setAttribute('aria-checked',String(enabled));
    fontHeading.hidden=!enabled;
    styles.hidden=!enabled;
    plans.setAttribute('aria-checked',String(!!next.taskPlans));
    for(const [key,{control,hint,local}] of preferences){
      const unavailable=typeof prefs[key]!=='boolean';
      control.disabled=unavailable||local&&!enabled;
      control.title=unavailable?'无法读取配置，请检查文件格式和权限':local&&!enabled?'启用主题美化后生效':hint;
      control.setAttribute('aria-checked',String(!!prefs[key]));
    }
    plans.title=next.taskPlans?'关闭后停止接收和恢复清单，保留已有本地历史':'启用任务清单和本地历史，使用官方外观时也可开启';
    fields.hidden=native.hidden=!enabled;
    reset.disabled=!next.fonts[next.last];
    restore.hidden=enabled;
    lock.toggleAttribute('hidden',!enabled);
    status.textContent=(enabled?'':'上次 · ')+item.name;
    status.title=(enabled?'使用中 · ':'上次使用 · ')+item.name;
    note.textContent=enabled?'切换后可编辑下方设置，当前主题会保留。':'正在使用，可在下方调整配色与字体。';
    syncOfficial();
  }
  let mountedOnce=false;
  const readyMarker=':root{--codex-theme-ready:1;--codex-theme-owner:ct-'+sheet.owner+'}';
  function refresh(selected,info){
    showMaintenance(info);
    if(JSON.stringify(current)!==JSON.stringify(selected))apply(selected);
    // 首次连接可能已在外观页。后续挂载由设置节点变化驱动，保活不再扫描文档。
    if(!mountedOnce){
      mount();
      sheet.insertRule(readyMarker,sheet.cssRules.length);
      mountedOnce=true;
    }
  }

  // 只锁定当前外观页中会与主题冲突的行。inert 同时阻止鼠标和键盘操作，不修改宿主的配置值。
  const officialRows=['appearance-mode','appearance-separate-modes','appearance-theme','appearance-accent-color',
    'appearance-background-color','appearance-foreground-color','appearance-font-family','appearance-ui-font-style',
    'appearance-content-font','appearance-code-font'].map(id=>'[data-settings-search-entry="'+id+'"]').join(',');
  const locked=new Set();
  const lockStyle='\n[data-codex-theme-locked][inert]{opacity:.55 !important}';
  const navigation=createSettingsNav(host,icon,()=>{
    if(token&&!libraryPending)cancel();
  },sheet.settingsRoot,()=>{if(!state?.safe)post({type:'RefreshPreferences'})});
  delete sheet.settingsRoot;
  let appearanceRoot,appearanceParent,appearanceAnchor;
  function syncOfficial(){
    const panel=current&&current.choice!=='native'&&appearanceRoot?.isConnected&&appearanceRoot;
    navigation.hint(panel?appearanceParent:null,appearanceAnchor);
    for(const row of locked){
      if(panel&&panel.contains(row)&&row.matches(officialRows))continue;
      row.removeAttribute('data-codex-theme-locked');
      row.inert=false;
      locked.delete(row);
    }
    if(!panel)return;
    for(const row of panel.querySelectorAll(officialRows)){
      if(row.inert||row.contains(host))continue;
      row.setAttribute('data-codex-theme-locked','');
      row.inert=true;
      locked.add(row);
    }
  }
  function mount(){
    const row=document.querySelector('[data-settings-panel] [data-settings-search-entry="appearance-theme"]');
    const mode=row?.closest('[data-settings-panel]')?.querySelector('[data-settings-search-entry="appearance-mode"]');
    let anchor=mode?.parentElement?.contains(row)?mode:row;
    // 将面板插在分区标题与整组控件之间，避免成为会自动绘制分隔线的官方设置行。
    // 旧版没有独立分区标题时，仍就近挂载到首个外观控件前。
    const title=anchor?.closest('section')?.firstElementChild;
    // 两种布局插入的自有节点都不参与选锚，避免提示行在标题和控件组间反复移动。
    let group=title?.nextElementSibling;
    while(group&&(group===host||group.hasAttribute('data-codex-theme-link')))group=group.nextElementSibling;
    if(group?.contains(anchor)&&group.contains(row)&&!title.matches('[data-settings-search-entry]')&&
       !title.querySelector('[data-settings-search-entry]'))anchor=group;
    const parent=anchor?.parentElement??document.querySelector('[data-settings-page="appearance"],[data-testid="appearance-settings"]');
    appearanceRoot=parent?.closest('[data-settings-panel],[data-settings-page="appearance"],[data-testid="appearance-settings"]');
    appearanceParent=parent;appearanceAnchor=anchor;
    const standalone=navigation.sync();
    const resetParent=standalone?fontHeading:fields;
    if(reset.parentElement!==resetParent)resetParent.append(reset);
    if(standalone){syncOfficial();return}
    if(!parent){
      if(token&&!libraryPending)cancel();
      host.remove();syncOfficial();return;
    }
    // 不移动 React 管理的原生节点，避免重渲染时丢失官方控件的状态。
    if(host.parentElement!==parent||anchor&&host.nextElementSibling!==anchor)parent.insertBefore(host,anchor??parent.firstChild);
    syncOfficial();
  }
  // 关注设置区和导航列表的挂载、移除和复用，忽略其他侧栏及聊天区的选中变化。
  const settings='[data-settings-nav-scroll-container],[data-settings-panel-slug="appearance"],[data-settings-panel],[data-settings-page="appearance"],[data-testid="appearance-settings"]';
  const observer=new MutationObserver(records=>{
    for(const {type,target,attributeName,oldValue,addedNodes,removedNodes} of records){
      if(type==='attributes'&&attributeName==='aria-current'&&!target.matches('[data-settings-panel-slug]'))continue;
      if(type==='attributes'&&attributeName==='data-testid'&&oldValue!=='appearance-settings'&&
         !target.matches('[data-testid="appearance-settings"]'))continue;
      if(type==='attributes'||target.closest(settings)){
        mount();
        return;
      }
      for(const nodes of [addedNodes,removedNodes])for(const node of nodes){
        if(node.nodeType===1&&(node===host||node.matches(settings)||node.querySelector(settings))){
          mount();
          return;
        }
      }
    }
  });
  observer.observe(document.body,{childList:true,subtree:true,attributeOldValue:true,attributeFilter:[
    'data-settings-panel','data-settings-page','data-settings-search-entry','data-testid',
    'data-settings-nav-scroll-container','data-settings-panel-slug','aria-current'
  ]});
  sheet.panel={activeRoot:navigation.active,refresh,fontBlock,revision,respond,snapshot,dispose(){
    disposed=true;
    outstanding.clear();
    sheet.stopDirectory?.();
    sheet.replaceSync('');
    stopTracking?.();
    releaseFonts();
    observer.disconnect();
    navigation.detach();appearanceRoot=appearanceParent=appearanceAnchor=null;
    fileLabels.clear(document);
    host.remove();
    syncOfficial();
  }};
}
