/** 两个应用共用字体编号、回退顺序和排版规则，数据包只提供编号。 */
export function createTypography(){
  // 复用已安装的船板字体。家族名使用字体内部名称，缺失时依次回退至本机字体。
  const sans='"Sarasa UI SC","更纱黑体 UI SC","Studio Sarasa UI","Microsoft YaHei UI",system-ui,sans-serif';
  const slab='"Sarasa Mono Slab SC","等距更纱黑体 Slab SC","Studio Sarasa Slab",Consolas,monospace';
  const textFonts={
    sarasa:['更纱黑体 UI',sans],
    yahei:['微软雅黑','"Microsoft YaHei UI","Microsoft YaHei",sans-serif'],
    segoe:['Segoe UI','"Segoe UI",'+sans],
    serif:['Anthropic Serif','"Anthropic Serif","Anthropic Serif Web Display Light","Anthropic Serif Web","Anthropic Serif Web Text Light","anthropic-serif","Tiempos Text","Tiempos","Sarasa Mono Slab SC","等距更纱黑体 Slab SC","Studio Sarasa Slab",Georgia,Cambria,"Times New Roman","Microsoft YaHei UI",serif'],
    song:['宋体','"SimSun","Songti SC",serif'],
    google:['Google Sans Flex','"Google Sans Flex","Studio Google Sans","Google Sans",'+sans],
    inter:['Inter','"Inter","Studio Inter",'+sans]
  };
  const codeFonts={
    mono:['Anthropic Mono','"Anthropic Mono","Anthropic Mono Web","anthropic-mono",'+slab],
    slab:['等距更纱 Slab',slab],
    cascadia:['Cascadia Mono','"Cascadia Mono",'+slab],
    consolas:['Consolas','Consolas,'+slab],
    googleCode:['Google Sans Code','"Google Sans Code","Studio Google Code",'+slab]
  };
  // 同一套默认字形避免切换色板时行宽和字号跳变。主题包字体和作者指定的衬线正文优先。
  function defaults(item){
    if(item?.typography)return item.typography;
    const ui=item?.partial?'sarasa':'google';
    return {ui,body:item?.serif?'serif':ui,code:'mono'};
  }
  const faces={
    sarasa:['Sarasa UI SC','Studio Sarasa UI','400'],
    slab:['Sarasa Mono Slab SC','Studio Sarasa Slab','400'],
    inter:['Inter','Studio Inter','100 900'],
    google:['Google Sans Flex','Studio Google Sans','100 1000'],
    googleCode:['Google Sans Code','Studio Google Code','300 800']
  };
  // 完整主题沿用草墨石砚的窄界面、常宽正文和独立的等距输入字体。
  // 只调文字节点，不调整标题层级、段落留白或变更列表。区域编辑器的显式设置优先。
  function componentTypography(fonts,formatting){
    const axes=(key,width,slant=0)=>fonts[key]==='google'?
      '"ROND" 0, "slnt" '+slant+', "wdth" '+width:'normal';
    const ui=axes('ui',92),body=axes('body',100);
    const reply=':where([data-markdown-text-style="assistant-message"])';
    const message=':where([data-markdown-text-style="assistant-message"],[data-markdown-text-tone="user-message"],[data-user-message-bubble])';
    const outsideCode=':where(:not(pre *,[data-code-block] *,[data-code-block-source] *,[data-markdown-copy="code-block"] *))';
    const title=':where([data-app-shell-titlebar],[data-app-shell-main-titlebar],[data-app-shell-inline-titlebar])';
    const side=':where([data-sidebar-navigation-root],[data-app-shell-leading-sidebar])';
    const input=':where([data-composer-input])';
    return `
      ${side},${title},:where([data-settings-panel],[role="menu"],[role="menubar"],[data-composer-leading-controls],[data-composer-trailing-controls]){
        font-weight:400 !important;font-variation-settings:${ui} !important}
      ${side} :where(.sidebar-item,[data-app-action-sidebar-thread-row],[data-app-action-sidebar-project-row],button,[data-thread-title],[data-thread-title] [dir]){
        font-weight:450 !important;font-variation-settings:${ui} !important}
      ${side} :where(.sidebar-item){font-size:.875rem !important}
      ${title} :where(button,button span,button b,h2){
        font-size:.875rem !important;font-weight:400 !important;font-variation-settings:${ui} !important}
      :where([data-composer-leading-controls],[data-composer-trailing-controls]) :where(button:not(.bg-composer-primary),[data-studio-tool]){
        font-size:.875rem !important;font-weight:500 !important;font-variation-settings:${ui} !important}
      ${formatting?`
      ${message},${message} :where(p,li,blockquote,td)${outsideCode}{
        font-weight:400 !important;font-variation-settings:${body} !important}
      ${reply} :where(li)::marker{font-weight:400 !important;font-variation-settings:${body} !important}
      ${message} :where(h1,h2,h3,h4,h5,h6,strong,b,th)${outsideCode}{
        font-weight:600 !important;font-variation-settings:${body} !important}
      ${message} :where(em,i):where(:not(.codicon,.google-symbols))${outsideCode}{
        font-style:italic !important;font-variation-settings:${axes('body',100,-10)} !important}
      ${message} :where([data-file-reference],[data-prompt-link-text],[data-file-reference] [data-underline-on-hover],[data-file-reference] [data-underline-on-hover] span)${outsideCode}{
        font-family:var(--codex-content-font-family) !important;font-weight:400 !important;font-variation-settings:${body} !important}
      ${message} :where(pre,code,kbd,samp,[data-markdown-copy="inline-code"],[data-code-block-source]){
        font-variation-settings:normal !important;font-weight:400 !important}
      ${message} :where(code,[data-markdown-copy="inline-code"])${outsideCode}:where(:not(code *,[data-markdown-copy="inline-code"] *)){
        font-size:.9em !important;font-weight:inherit !important}
      `:''}
      ${input},${input} :where([contenteditable],p,textarea){
        font-weight:400 !important;font-variation-settings:normal !important;font-feature-settings:normal !important}
    `;
  }
  /** 按选定的字体与主题生成样式。控件、正文、输入和代码各自遵循所在分区。 */
  function fontCss(fonts,finish,formatting=true,partial=false){
    const ui=textFonts[fonts.ui][1],body=textFonts[fonts.body][1],code=codeFonts[fonts.code][1];
    const common=!partial||finish==='meadow',editor=common?slab:body;
    return `
      /* 客户端的 font 简写会重置继承值，设置字体时一并恢复 Unicode 默认表情呈现。 */
      :root,body,[data-app-shell-frame],[data-settings-panel]{
        font-variant-emoji:unicode !important;
        --font-ui-family:${ui} !important;--font-sans:${ui} !important;--default-font-family:${ui} !important;
        --font-code-family:${code} !important;--font-mono:${code} !important;--default-mono-font-family:${code} !important;
        --codex-content-font-family:${body} !important;font-family:${ui} !important}
      :is([data-sidebar-navigation-root],[data-settings-panel],[data-app-shell-titlebar],[role=menu],button,select){font-family:${ui} !important}
      :is([data-markdown-text-style],[data-markdown-text-tone],[data-message-author-role],[data-user-message-bubble],.ProseMirror){
        font-family:${body} !important;--font-sans:${body} !important;font-variant-emoji:unicode !important}
      :is([data-composer-input],[data-composer-input] :where(textarea,.ProseMirror)){
        font-family:${editor} !important;--font-sans:${editor} !important;font-variant-emoji:unicode !important}
      :is(pre,code,kbd,samp,[data-code-block-source],[data-markdown-copy="inline-code"],[data-markdown-copy="code-block"]){
        font-family:${code} !important;font-variant-emoji:unicode !important}
      /* 文件路径、汇总和逐文件增删行数共用代码字体，摘要标题与操作按钮保持界面字体。 */
      :where([class~="group/turn-diff-file-row"] button) :is(.text-default,.text-codex-description),
      :where([class~="group/turn-diff-header"],[class~="group/turn-diff-file-row"]) :is(.text-codex-git-added,.text-codex-git-deleted){
        font-family:${code} !important;font-variation-settings:normal !important}
    `+(common?componentTypography(fonts,formatting):'');
  }
  return {textFonts,codeFonts,defaults,faces,fontCss};
}
