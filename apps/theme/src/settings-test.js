(()=>{
// 只检查已打开的外观设置，不操作对话、配置或原生控件。
const panel=document.querySelector('[data-settings-panel] [data-codex-theme-studio=appearance]');
const shadow=panel?.shadowRoot;
const list=shadow?.querySelector('.list');
const cards=[...(list?.querySelectorAll('button')||[])];
const active=cards.find(e=>e.getAttribute('aria-pressed')==='true');
const official=shadow?.querySelector('.official');
const fonts=shadow?.querySelector('.fonts');
const width=shadow?.querySelector('.width-row');
const row=document.querySelector('[data-settings-panel] [data-settings-search-entry="appearance-theme"]');
const mode=document.querySelector('[data-settings-panel] [data-settings-search-entry="appearance-mode"]');
const title=mode?.closest('section')?.firstElementChild;
const sections=[...(shadow?.querySelectorAll('section')||[])];
const gallery=shadow?.querySelector('.theme-gallery')?.shadowRoot;
return {total:gallery?.querySelectorAll('.grid button').length,count:cards.length,name:active?.title??'原版',colors:getComputedStyle(document.documentElement).getPropertyValue('--studio-accent').trim(),
  width:panel?.offsetWidth,height:panel?.offsetHeight,fit:!!list&&list.scrollWidth<=list.clientWidth+1&&sections.every(e=>e.scrollWidth<=e.clientWidth+1),
  groups:sections.length,fonts:fonts?.hidden?0:fonts?.querySelectorAll('select').length,
  widthOptions:width?.hidden?0:width?.querySelectorAll('.width-modes button').length,
  widthMode:width?.hidden?null:width?.querySelector('[aria-pressed=true]')?.textContent,
  widthInputs:width?.querySelectorAll('input').length,
  above:!!row&&!!official&&official.getBoundingClientRect().bottom<=row.getBoundingClientRect().top+1,
  locked:!!row?.inert,
  titleBorder:title&&getComputedStyle(title).borderBottomWidth,
  panelDivider:panel&&getComputedStyle(panel,'::after').content,
  rowDivider:mode&&getComputedStyle(mode,'::after').content,
  pickerHeight:fonts&&!fonts.hidden?fonts.querySelector('select')?.offsetHeight:0,
  original:!!row};
})()
