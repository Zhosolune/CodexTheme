/** 设置页和编辑器共用的预设浏览器。只展示构建时已知的色板，切换不访问网络。 */
export function createGallery(items,choose){
  const el=(tag,text,cls)=>{
    const node=document.createElement(tag);
    if(tag==='button')node.type='button';
    if(text)node.textContent=text;
    if(cls)node.className=cls;
    return node;
  };
  const trigger=el('button','全部主题 · '+items.length);
  trigger.setAttribute('aria-label','浏览全部主题');
  trigger.setAttribute('aria-expanded','false');
  const host=el('div');
  host.className='theme-gallery';
  host.hidden=true;
  const root=host.attachShadow({mode:'open'});
  const style=el('style');
  style.textContent=`
    :host{display:block;container-type:inline-size;min-width:0;margin-top:10px;font:inherit;color:inherit;
      --edge:var(--line,var(--border));--highlight:var(--accent,var(--mint))}
    :host([hidden]),[hidden]{display:none!important}
    *{box-sizing:border-box}
    button{font:inherit;font-size:12px;cursor:pointer;color:inherit;background:transparent;
      border:1px solid transparent;border-radius:8px;padding:5px 10px}
    button:hover{background:color-mix(in srgb,currentColor 6%,transparent)}
    button:focus-visible{outline:2px solid var(--highlight);outline-offset:-2px}
    :is(.grid,.filters) button[aria-pressed=true]{background:color-mix(in srgb,var(--highlight) 11%,transparent);
      border-color:var(--highlight);font-weight:600}
    .filters{display:flex;gap:3px;flex-wrap:wrap;padding:6px 0;border-block:1px solid var(--edge)}
    .scroll{max-height:min(500px,48vh);overflow:auto;overscroll-behavior:contain;
      scrollbar-width:thin;padding:0 4px 6px 0}
    h4{font-size:12px;margin:12px 0 5px;font-weight:600;opacity:.8}
    .grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(min(136px,100%),1fr));gap:6px}
    .grid button{display:flex;align-items:center;gap:7px;min-height:37px;padding:5px 8px;border-color:var(--edge)}
    .colors{display:flex;gap:1px;flex:none}
    i{display:block;width:11px;height:18px;border-radius:3px;box-shadow:inset 0 0 0 1px #80808030}
    span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
    @container(max-width:320px){.grid{grid-template-columns:repeat(2,minmax(0,1fr))}.grid button{gap:4px;padding:5px}i{width:9px}}
    @container(max-width:250px){.grid{grid-template-columns:1fr}}
  `;
  const filters=el('div','','filters'),scroll=el('div','','scroll');
  filters.setAttribute('role','group');
  filters.setAttribute('aria-label','筛选明暗');
  root.append(style,filters,scroll);
  const groups=new Map(),cards=new Map();
  for(const item of items){
    if(!groups.has(item.family)){
      const group=el('section'),grid=el('div','','grid');
      group.append(el('h4',item.family),grid);
      groups.set(item.family,grid);
      scroll.append(group);
    }
    const button=el('button'),colors=el('span','','colors');
    button.title=item.name;
    button.setAttribute('aria-label',item.name);
    button.dataset.mode=item.mode;
    const swatches=item.swatches??[item.colors.side,item.colors.selected,item.colors.accent];
    for(const color of swatches){
      const chip=el('i');
      chip.style.backgroundColor=color;
      colors.append(chip);
    }
    button.append(colors,el('span',item.short));
    button.onclick=event=>{
      if(!event.isTrusted)return;
      choose(item);
      open(false);
    };
    groups.get(item.family).append(button);
    cards.set(item.id,button);
  }
  function filter(mode){
    for(const button of filters.children)button.setAttribute('aria-pressed',String(mode===button.dataset.mode));
    for(const card of cards.values())card.hidden=!!mode&&card.dataset.mode!==mode;
    for(const grid of groups.values())grid.parentElement.hidden=![...grid.children].some(b=>!b.hidden);
    scroll.scrollTop=0;
  }
  for(const [mode,name] of [['','全部'],['light','浅色'],['dark','深色']]){
    const button=el('button',name+' '+items.filter(item=>!mode||item.mode===mode).length);
    button.dataset.mode=mode;
    button.onclick=()=>filter(mode);
    filters.append(button);
  }
  function open(visible){
    host.hidden=!visible;
    trigger.setAttribute('aria-expanded',String(visible));
    if(!visible){trigger.focus({preventScroll:true});return}
    filter('');
    const selected=scroll.querySelector('[aria-pressed=true]');
    if(selected)scroll.scrollTop=selected.offsetTop-scroll.offsetTop-scroll.clientHeight/2;
  }
  trigger.onclick=()=>open(host.hidden);
  host.addEventListener('keydown',event=>{
    if(event.key==='Escape'){event.stopPropagation();event.preventDefault();open(false)}
  });
  function mark(id){
    for(const [key,button] of cards)button.setAttribute('aria-pressed',String(key===id));
  }
  return {trigger,host,mark};
}
