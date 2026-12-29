/** 复用设置侧栏的行样式，独立管理内容区，不注册宿主路由或移动 React 节点。 */
export function createSettingsNav(host,icon,leave,resume,onOpen){
  const navSelector='[data-settings-nav-scroll-container]';
  const item='button[data-settings-panel-slug]';
  const anchor=item+'[data-settings-panel-slug="appearance"]';
  const entry=document.createElement('button');
  entry.type='button';
  entry.dataset.codexThemeNav='';
  entry.setAttribute('aria-label','Codex Theme');
  const content=document.createElement('div'),slot=document.createElement('span'),label=document.createElement('span');
  label.textContent='Codex Theme';
  label.style.cssText='white-space:nowrap;overflow:hidden;text-overflow:ellipsis;min-width:0';
  const palette=icon('M12 3a9 9 0 1 0 0 18h1a2 2 0 0 0 1.6-3.2l-.5-.7A2 2 0 0 1 15.7 14H18a3 3 0 0 0 3-3c0-4.4-4.1-8-9-8ZM7.5 12h.1M10 8h.1M15 8h.1M17 11h.1');
  palette.style.cssText='width:16px;height:16px;fill:none;stroke:currentColor;stroke-width:1.65;stroke-linecap:round;stroke-linejoin:round';
  slot.append(palette);content.append(slot,label);entry.append(content);
  const page=document.createElement('div');
  page.dataset.codexThemePage='';
  page.setAttribute('role','region');
  page.setAttribute('aria-label','Codex Theme');
  page.tabIndex=-1;
  page.style.cssText='flex:1;min-height:0;min-width:0;overflow-y:auto;scrollbar-gutter:stable both-edges;outline:none;padding:var(--padding-panel,20px);background:var(--studio-chat,var(--app-color-background-surface,Canvas));border-radius:inherit';
  const tip=document.createElement('button');
  tip.type='button';
  tip.dataset.codexThemeLink='';
  tip.textContent='当前外观由 Codex Theme 管理';
  const jump=document.createElement('span');
  jump.textContent='前往设置 →';
  jump.style.cssText='color:var(--studio-accent,currentColor);font-weight:500';
  tip.append(jump);
  tip.style.cssText='display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;background:none;border:0;border-bottom:1px solid var(--color-border,#8884);color:inherit;text-align:start;font:inherit;font-size:13px;padding:10px 0;width:100%;cursor:pointer';
  let nav,panel,appearance,covered,prior,slug,normal='',selected='';
  function paint(){
    const name=covered?selected:normal;
    if(entry.className!==name)entry.className=name;
    if(covered){
      if(!entry.hasAttribute('aria-current'))entry.setAttribute('aria-current','page');
    }else entry.removeAttribute('aria-current');
  }
  function close(){
    if(!covered)return;
    covered.removeAttribute('data-codex-theme-covered');
    if(prior){
      prior.removeAttribute('data-codex-theme-muted');
      if(nav.contains(prior)&&!nav.querySelector(item+'[aria-current="page"]')){
        prior.setAttribute('aria-current','page');
      }
    }
    covered=prior=slug=null;
    page.remove();host.remove();
    paint();leave();
  }
  function open(){
    if(!panel?.isConnected||!nav?.isConnected||covered)return;
    const body=panel.firstElementChild;
    if(!body||body===page)return;
    prior=nav.querySelector(item+'[aria-current="page"]');
    slug=prior?.dataset.settingsPanelSlug;
    if(prior){
      prior.setAttribute('data-codex-theme-muted','');
      prior.removeAttribute('aria-current');
    }
    covered=body;
    covered.setAttribute('data-codex-theme-covered','');
    page.append(host);panel.append(page);
    paint();page.scrollTop=0;
    page.focus({preventScroll:true});
    onOpen?.();
  }
  function enter(event){
    if(!event.isTrusted)return;
    event.preventDefault();event.stopPropagation();open();
  }
  function navigate(event){
    if(covered&&event.target.closest?.(item))close();
  }
  function escape(event){
    if(covered&&event.key==='Escape'&&!event.defaultPrevented&&!event.isComposing&&
       !event.composedPath().some(e=>e.tagName==='SELECT')){
      event.preventDefault();event.stopPropagation();close();
      entry.focus({preventScroll:true});
    }
  }
  entry.addEventListener('click',enter);
  tip.addEventListener('click',enter);
  page.addEventListener('keydown',escape);
  function detach(){
    close();
    nav?.removeEventListener('click',navigate,true);
    entry.remove();tip.remove();
    nav=panel=appearance=null;
    host.removeAttribute('data-standalone');
  }
  // 单一设置壳和明确的外观入口同时存在才接管。未知布局交回原内嵌面板。
  function sync(){
    const links=document.querySelectorAll(navSelector+' '+anchor);
    const panels=document.querySelectorAll('[data-settings-panel]');
    const link=links.length===1?links[0]:null;
    const root=panels.length===1?panels[0]:null;
    const list=link?.closest(navSelector);
    if(!link||!list||!root?.firstElementChild||root.contains(list)){
      detach();return false;
    }
    if(nav!==list||panel!==root){
      detach();nav=list;panel=root;
      nav.addEventListener('click',navigate,true);
    }
    const current=nav.querySelector(item+'[aria-current="page"]');
    if(covered&&(current&&current.dataset.settingsPanelSlug!==slug||
        covered.parentElement!==panel||page.parentElement!==panel||!panel.contains(host)))close();
    // 侧栏局部重建时仅认回原分区。换到其他原生分区时让宿主接管显示。
    if(covered&&current){
      prior?.removeAttribute('data-codex-theme-muted');
      prior=current;prior.setAttribute('data-codex-theme-muted','');prior.removeAttribute('aria-current');
    }
    if(appearance!==link||!covered){
      appearance=link;
      const idle=nav.querySelector(item+':not([aria-current="page"]):not([data-codex-theme-muted])');
      normal=(idle??link).className;
      selected=(current??prior)?.className??normal+' bg-secondary-ghost-hover';
      content.className=link.firstElementChild?.className||'flex items-center gap-2';
      slot.className=link.querySelector('.icon-leading-slot')?.className||'flex items-center';
    }
    if(link.nextElementSibling!==entry)link.after(entry);
    if(!host.hasAttribute('data-standalone')){
      host.remove();host.setAttribute('data-standalone','');
    }
    paint();
    if(resume===panel)open();
    resume=null;
    return true;
  }
  function hint(parent,anchor){
    if(!parent||!nav){tip.remove();return}
    if(tip.parentElement!==parent||anchor&&tip.nextElementSibling!==anchor){
      parent.insertBefore(tip,anchor??parent.firstChild);
    }
  }
  return {sync,hint,detach,active:()=>covered?panel:null};
}
