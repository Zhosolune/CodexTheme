import {presets} from '../packages/theme-core/theme.mjs';
import {join} from 'node:path';
import {mkdir,readFile,writeFile} from 'node:fs/promises';
import {setTimeout as delay} from 'node:timers/promises';
import assert from 'node:assert/strict';
import {checkMeadowFonts} from './layout.mjs';
import {checkConversationWidth} from './width.mjs';
import {checkPerformance,structureMarkers} from './performance.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {panelEvaluate,preparePanel} from './panel-context.mjs';

// 只使用带有测试标记的本地预览页面。未带标记的对照页面必须始终不受服务影响。
async function createControl(browser,folder){
  const independent=await browser.newPage();
  await independent.goto(previewUrl);
  const catalog=join(folder,'.local','themes.json');
  await mkdir(join(folder,'.local'),{recursive:true});
  await writeFile(catalog,JSON.stringify({themes:[],marker:'独立测试'}),{flag:'wx'});
  return {independent,catalog,before:await readFile(catalog,'utf8')};
}

/** 启动真实隔离服务。选择服务组时才需要主题包和对照页面。 */
export async function openClient({folder,browser,startService,port},{service,hasPackage}){
  const dir=join(folder,'.local','resident');
  const control=service?await createControl(browser,folder):null;
  const daily=await browser.newPage();
  await daily.goto(previewUrl+'?target=main');
  const setup=(flat=false)=>daily.evaluate(flat=>{
    const settings=document.createElement('div');
    settings.setAttribute('data-settings-panel','true');
    // 模拟桌面客户端的标题底边和逐行伪元素，最后一行与其他设置分区也要保持原样。
    settings.innerHTML=`<style>
      .visual-title{border-bottom:1px solid #888}
      .official-rows > :not(:last-child)::after{content:"";display:block;height:1px;background:#888}
    </style><section><div class="visual-title">视觉风格</div><div><div class="official-rows">
      <div data-settings-search-entry="appearance-mode"><button role="radio">浅色</button></div>
      <div><div data-settings-search-entry="appearance-theme">
        <button id="export-preset" aria-haspopup="dialog">导出</button><button id="copy-preset">复制</button><button id="native-theme" aria-haspopup="menu">ChatGPT</button></div>
        <div data-settings-search-entry="appearance-background-color"><input value="#fafbf9"></div>
        <div data-settings-search-entry="appearance-font-family"><button id="native-font" aria-haspopup="menu">系统</button></div></div>
      </div></div></section><section><div class="visual-title">其他设置</div></section>
      <div data-settings-search-entry="appearance-code-font" inert><button id="unavailable">未启用</button></div>
      <div data-settings-search-entry="appearance-reduced-motion"><button id="unrelated">减少动画</button></div>`;
    // 旧版外观页没有独立标题，面板会与原生行共用同一容器。
    if(flat)settings.querySelector('section').replaceWith(settings.querySelector('.official-rows'));
    settings.querySelector('#native-font').onclick=()=>{settings.dataset.opened='yes'};
    settings.style.cssText='position:fixed;inset:0;z-index:9999;background:white;color:#222;padding:10px;overflow:auto';
    document.body.append(settings);
    // 在同一点击事件的冒泡阶段读取结果，排除后台轮询后才生效的假阳性。
    settings.addEventListener('click',event=>{
      settings.dataset.accent=getComputedStyle(document.documentElement).getPropertyValue('--studio-accent').trim();
      settings.dataset.elapsed=String(performance.now()-event.timeStamp);
    });
  },flat);
  const panel=daily.locator('[data-codex-theme-studio]');
  const borders=()=>daily.locator('[data-settings-panel]').evaluate(settings=>{
    const [visual,other]=settings.querySelectorAll('.visual-title');
    const mode=settings.querySelector('[data-settings-search-entry="appearance-mode"]');
    return [visual,other].map(el=>parseFloat(getComputedStyle(el).borderBottomWidth)>0)
      .concat(getComputedStyle(mode,'::after').content!=='none');
  });
  const select=async(name,expected)=>{
    await panel.getByRole('button',{name,exact:true}).click({timeout:7000});
    const info=await daily.locator('[data-settings-panel]').evaluate(el=>({...el.dataset}));
    assert.equal(info.accent,expected,name+' 应在点击时同步换色');
    return Number(info.elapsed);
  };
  const saved=async (key,verify=()=>true)=>{
    for(let i=0;i<100;i++){
      // 服务首次写入前文件可能不存在。原子写入后的格式或读盘错误要直接报告。
      const state=await readFile(join(dir,'choice'),'utf8').then(JSON.parse).catch(error=>{
        if(error.code==='ENOENT')return null;
        throw error;
      });
      if(state?.choice===key&&verify(state))return;
      await delay(75);
    }
    assert.fail('未保存内置主题 '+key);
  };
  const color=code=>daily.waitForFunction(value=>{
    const style=getComputedStyle(document.documentElement);
    return style.getPropertyValue('--studio-accent').trim()===value
      &&style.getPropertyValue('--codex-theme-ready').trim()==='1'
      &&style.getPropertyValue('--codex-theme-mode').trim()===(value?'theme':'native');
  },code,{timeout:9500});
  await setup();
  const {stop,verify}=await startService({fixture:service&&!hasPackage});
  await panel.waitFor({state:'attached',timeout:10000});
  const fonts=async()=>daily.evaluate(()=>['[data-settings-panel]','[data-markdown-text-style] p','pre code',
    '.change-tools button','.change-files .text-default','.change-files .text-codex-description',
    '.change-head .text-codex-git-added','.change-head .text-codex-git-deleted',
    '.change-files .text-codex-git-added','.change-files .text-codex-git-deleted'].map(
    q=>getComputedStyle(document.querySelector(q)).fontFamily));
  // 标题操作使用界面字体，路径和两组增删行数跟随代码字体。
  const checkChanges=([uiFont,,codeFont,button,...files])=>{
    assert.equal(button,uiFont);
    for(const family of files) assert.equal(family,codeFont);
  };
  const icons=daily.locator('[data-studio-file-icon]'),dirs=daily.locator('[data-studio-file-dir]');
  const ui=panel.getByLabel('界面字体'),body=panel.getByLabel('正文字体'),code=panel.getByLabel('代码字体');
  const locked=daily.locator('[data-codex-theme-locked][inert]');
  const nativeInput=daily.locator('[data-settings-search-entry="appearance-background-color"] input');
  const checkLock=async()=>{
    for(const field of [daily.locator('#native-font'),daily.locator('#native-theme'),nativeInput,
      daily.locator('[data-settings-search-entry="appearance-mode"] button')]){
      assert.equal(await field.evaluate(node=>{node.focus();return node===document.activeElement}),false);
      await field.click({force:true});
    }
    assert.equal(await daily.locator('[data-settings-panel]').getAttribute('data-opened'),null);
    assert.equal(await nativeInput.inputValue(),'#fafbf9');
    await daily.locator('#unrelated').click();
    await color('#386b4b');
  };
  // 选择器保留原生键盘事件；新版 Chromium 可直接检查弹出层的尺寸。
  const chooseFont=async (control,index)=>{
    await control.click();
    if(await control.evaluate(el=>CSS.supports('appearance','base-select'))){
      const size=await control.evaluate(el=>{
        const picker=getComputedStyle(el,'::picker(select)'),option=getComputedStyle(el.options[0]);
        return [el.matches(':open'),picker.width,picker.borderRadius,option.padding,option.borderRadius];
      });
      assert.deepEqual(size,[true,'240px','16px','5px 8px','12px']);
    }
    await daily.keyboard.press('Home');
    for(let i=0;i<index;i++)await daily.keyboard.press('ArrowDown');
    await daily.keyboard.press('Enter');
  };

  // 仅给局部测试补齐跨场景偏好。全量运行时沿用宽度组的实际操作结果。
  const widthPanel=panel.getByRole('group',{name:'对话区宽度'});
  const assertNarrow=async()=>{
    assert.equal(await panel.locator('.width-modes [aria-pressed=true]').textContent(),'窄');
    assert.equal(await widthPanel.getByRole('button',{name:'窄',exact:true}).getAttribute('aria-pressed'),'true');
  };
  async function prepareWidth(){
    await widthPanel.getByRole('button',{name:'窄',exact:true}).click();
    await saved('4',s=>s.conversationWidth.mode==='narrow');
  }

  // 单跑宽度也需验证重载持久化。
  async function width(){
    await select('草墨石砚','#386b4b');
    await checkConversationWidth(daily,panel,saved);
    await saved('4',s=>s.conversationWidth.mode==='narrow');
    await daily.reload();
    await color('#386b4b');
    await setup();
    await panel.waitFor({state:'attached'});
    await assertNarrow();
  }

  // 外观组覆盖新旧两种挂载位置、原生设置保护和全套主题库默认值。
  async function appearance(){
    const geometry=()=>daily.evaluate(()=>{
      const read=selector=>getComputedStyle(document.querySelector(selector));
      const card=read('[data-studio-changes]');
      const selectors=['main','[data-app-action-sidebar-thread-selected]','[data-user-message-bubble]',
        'p code','[data-code-block]','[data-studio-changes]','.composer-surface-chrome','table','[role=link]','.send'];
      const components=selectors.map(selector=>{
        const s=read(selector);
        return [s.borderRadius,s.borderWidth,s.borderStyle,s.padding,s.fontSize,s.lineHeight,s.textUnderlineOffset,
          s.boxShadow.replace(/(?:rgba?|color)\([^)]*\)/g,'')];
      });
      return {components,card:[card.borderWidth,card.borderStyle,card.borderRadius,card.boxShadow],
        fonts:['.change-tools button','.ProseMirror','pre code'].map(q=>read(q).fontFamily)};
    });
    await select('草墨石砚','#386b4b');
    // 确认首次选择已保存，避免快速切回初始基础主题时两次操作被同一轮保活合并。
    await saved('4');
    assert.equal(await panel.locator('section[aria-label]').count(),2);
    assert.equal(await panel.locator('select').count(),3);
    assert.deepEqual(await borders(),[false,true,true]);
    assert.equal(await panel.evaluate(el=>getComputedStyle(el,'::after').content),'none');
    assert.ok(await panel.getByRole('button',{name:'恢复默认字体'}).isDisabled());
    // 检查长主题名能换到标题下方，各档宽度的下拉框和操作按钮也不越界。
    const fits=await panel.evaluate((host,name)=>{
      const root=host.shadowRoot,badge=root.querySelector('.badge');
      const old=host.style.width,original=badge.textContent;
      try{
        badge.textContent=name;
        return [768,656,620,551,454,320,272].filter(width=>{
          host.style.width=width+'px';
          const rows=root.querySelectorAll('.surface,.row,.badge,.actions,.commands,.fonts,.official,select,.width-modes');
          return [...rows].some(el=>el.scrollWidth>el.clientWidth+1)||
            [...root.querySelectorAll('.commands button')].some(el=>el.offsetHeight>30);
        });
      }finally{host.style.width=old;badge.textContent=original}
    },presets.find(p=>p.id==='catppuccin-macchiato').name);
    assert.deepEqual(fits,[]);
    await locked.first().waitFor({state:'attached'});
    assert.equal(await locked.count(),4);
    await checkLock();
    // 模拟切换设置分区后，React 替换其中一行。原先由宿主禁用的控件必须始终保持禁用。
    await nativeInput.evaluate(node=>{
      const row=node.parentElement,replacement=document.createElement('div');
      replacement.dataset.settingsSearchEntry=row.dataset.settingsSearchEntry;
      replacement.append(node.cloneNode());row.replaceWith(replacement);
    });
    await daily.waitForFunction(()=>document.querySelector('[data-settings-search-entry="appearance-background-color"]').inert);
    await checkLock();
    await color('#386b4b');
    await select('切至 ChatGPT 基础主题','');
    assert.deepEqual(await borders(),[false,true,true]);
    assert.ok(await panel.locator('.width-row').isHidden());
    assert.equal(await locked.count(),0);
    assert.equal(await daily.locator('#unavailable').evaluate(el=>el.parentElement.inert),true);
    assert.ok(await body.isHidden());
    assert.equal(await daily.locator('#native-font').textContent(),'系统');
    assert.equal(await nativeInput.inputValue(),'#fafbf9');
    await saved('native',state=>state.last==='4');
    await daily.reload();
    assert.equal(await panel.count(),0);
    await setup(true);
    await select('启用 Codex Theme','#386b4b');
    assert.deepEqual(await panel.evaluate(host=>[
      host.parentElement.classList.contains('official-rows'),
      getComputedStyle(host,'::after').content,
      getComputedStyle(host.nextElementSibling,'::after').content!=='none'
    ]),[true,'none',true]);
    await checkLock();
    await select('切至 ChatGPT 基础主题','');
    await daily.locator('#native-font').click();
    assert.equal(await daily.locator('[data-settings-panel]').getAttribute('data-opened'),'yes');
    await nativeInput.fill('#fffabc');
    await daily.locator('#native-theme').click();
    await daily.locator('[data-settings-search-entry="appearance-mode"] button').click();
    await color('');
    await select('启用 Codex Theme','#386b4b');
    assert.equal(await nativeInput.inputValue(),'#fffabc');
    await saved('4');
    await daily.reload();
    await color('#386b4b');
    await setup();
    // 模拟商店版的内阴影和覆盖其上的文件行，不能依赖预览自带的实体边框。
    const nativeCard=await daily.addStyleTag({content:
      '.resource-card[data-studio-changes]{border:0;box-shadow:inset 0 0 0 1px #0001;border-radius:9px}'+
      '.change-files button{background:#fafafccc}'});
    const reference=await geometry();
    assert.deepEqual(reference.card,['1px','solid','13px','none']);
    const checkComponents=async name=>assert.deepEqual(await geometry(),reference,name+' 的组件尺寸和描边');
    await select('切至 ChatGPT 基础主题','');
    assert.equal(await panel.getByRole('button',{name:'跟随工作室'}).count(),0);
    for(const id of ['1','2','0','3']){
      const item=presets.find(p=>p.id===id);
      await select(item.name,item.colors.accent);
      await checkComponents(item.name);
    }
    await saved('3');
    await color('#2563bb');
    const browse=panel.getByRole('button',{name:'浏览全部主题'});
    await browse.click();
    assert.equal(await panel.locator('.grid button').count(),23);
    await panel.getByRole('button',{name:/^深色 /}).click();
    assert.equal(await panel.locator('.grid button:visible').count(),14);
    await browse.click();
    for(const item of presets.filter(p=>p.id.length>1)){
      await browse.click();
      await select(item.name,item.colors.accent);
      await checkComponents(item.name);
      assert.equal(await ui.inputValue(),'google');
      assert.equal(await body.inputValue(),item.serif?'serif':'google');
    }
    await nativeCard.evaluate(el=>el.remove());
  }

  // 字体组独立建立偏好，验证官方往返、重置范围和真实字体加载。
  async function fontsSuite({afterWidth}){
    await select('草墨石砚','#386b4b');
    if(!afterWidth)await prepareWidth();
    const initial=await fonts();
    await checkMeadowFonts(daily);
    assert.match(initial[2],/^"Anthropic Mono"/);
    checkChanges(initial);
    assert.deepEqual(await ui.evaluate(el=>{
      const s=getComputedStyle(el);
      return [s.height,s.borderRadius,s.fontSize,el.parentElement.querySelector('svg').clientWidth];
    }),['28px','9999px','13px',14]);
    assert.equal(await ui.inputValue(),'google');
    await chooseFont(ui,1);
    await chooseFont(body,3);
    await chooseFont(code,1);
    const custom=await fonts();
    assert.match(custom[0],/^"Microsoft YaHei UI"/);
    assert.match(custom[1],/^"Anthropic Serif"/);
    assert.match(custom[2],/^"Sarasa Mono Slab SC"/);
    const checkEmojiStyle=async expected=>{
      const styles=await daily.evaluate(()=>Object.fromEntries(['p','li','th','td','h3','code','pre code','.ProseMirror']
        .map(selector=>[selector,getComputedStyle(document.querySelector(selector)).fontVariantEmoji])));
      for(const [selector,value] of Object.entries(styles))assert.equal(value,expected,selector+' 的表情呈现方式');
    };
    await checkEmojiStyle('unicode');
    assert.equal(await daily.locator('[data-markdown-text-style] p').first().evaluate(el=>
      getComputedStyle(el).fontVariationSettings),'normal','自选字体不继承 Google Sans Flex 的字宽轴');
    assert.match(await daily.locator('.ProseMirror').evaluate(el=>getComputedStyle(el).fontFamily),/^"Sarasa Mono Slab SC"/);
    checkChanges(custom);
    await saved('4',state=>state.fonts['4']?.code==='slab');
    await select('薄荷','#79e5ba');
    assert.equal(await body.inputValue(),'google');
    assert.match(await daily.locator('.ProseMirror').evaluate(el=>getComputedStyle(el).fontFamily),/^"Sarasa Mono Slab SC"/);
    await select('草墨石砚','#386b4b');
    assert.deepEqual(await fonts(),custom);
    await select('切至 ChatGPT 基础主题','');
    assert.ok((await fonts()).every(v=>!v.includes('Anthropic')&&!v.includes('Sarasa')));
    await checkEmojiStyle('normal');
    await saved('native',state=>state.last==='4');
    await daily.reload();
    assert.equal(await panel.count(),0);
    await setup(true);
    await select('启用 Codex Theme','#386b4b');
    await assertNarrow();
    assert.deepEqual(await fonts(),custom);
    await checkLock();
    await select('恢复默认字体','#386b4b');
    await assertNarrow();
    assert.ok(await panel.getByRole('button',{name:'恢复默认字体'}).isDisabled());
    assert.equal(await code.inputValue(),'mono');
    await saved('4',state=>!state.fonts['4']);
    await daily.reload();
    await color('#386b4b');
    await setup();
    await panel.getByRole('button',{name:'浏览全部主题'}).click();
    const tokyo=presets.find(p=>p.id==='tokyo-night-day');
    await select(tokyo.name,tokyo.colors.accent);
    await chooseFont(ui,6);
    await chooseFont(body,5);
    await chooseFont(code,4);
    await saved('tokyo-night-day',s=>s.fonts['tokyo-night-day']?.code==='googleCode');
    // 仅在隔离页面模拟未安装字体，仍由浏览器实际解码和注册随包的五个文件。
    const removeProbe=await preparePanel(daily,()=>{
      window.FontFace=class extends FontFace{
        constructor(name,src,opts){
          super(name,name==='Studio Probe'?'local("Missing Studio Fixture Font")':src,opts);
        }
      };
    });
    try{
      await daily.reload();
      await color('#006a83');
      assert.equal(await panelEvaluate(daily,()=>FontFace.toString().includes('Missing Studio Fixture Font')),true,
        '缺字夹具未进入当前面板世界');
    }finally{await removeProbe()}
    await setup();
    assert.equal(await code.inputValue(),'googleCode');
    assert.equal(await ui.inputValue(),'inter');
    assert.equal(await body.inputValue(),'google');
    await daily.waitForFunction(()=>[...document.fonts].filter(f=>
      f.family.startsWith('Studio ')&&f.status==='loaded').length===5,null,{timeout:30000}).catch(async error=>{
        console.log('字体测试进度',await panelEvaluate(daily,()=>[...document.fonts].filter(f=>f.family.startsWith('Studio ')).map(f=>[f.family,f.status])));
        throw error;
      });
    await select('切至 ChatGPT 基础主题','');
    assert.equal(await daily.evaluate(()=>[...document.fonts].some(f=>f.family.startsWith('Studio '))),false);
    await saved('native');
  }

  // 独立服务验证客户端样式注入、真实主题包往返、主题库隔离和退出还原。
  async function serviceSuite({afterWidth}){
    const {independent,catalog,before}=control;
    // 分别模拟组件提供工作目录、文件属性直接给出完整路径和缺少元数据的文件行。
    await daily.evaluate(()=>{
      const rows=document.querySelectorAll('.change-files > div');
      rows[1].querySelector('button').__reactFiber$example={return:{memoizedProps:{cwd:'C:\\Example'}}};
      rows[2].dataset.filePath='D:\\Repo\\tests\\library-ui.mjs';
    });
    const elapsed=await select('草墨石砚','#386b4b');
    console.log('草墨石砚点击至读到新颜色 '+elapsed.toFixed(1)+' ms');
    await saved('4');
    await verify('theme');
    const owner=await readFile(join(dir,'owner'),'utf8');
    const version=(await panel.locator('.maintenance strong').innerText()).match(/^v([\d.]+)/)[1];
    assert.equal(await readFile(join(dir,'ready'),'utf8'),owner+' '+version);
    // 模拟外部禁用样式，服务和面板仍在时也必须识别实际失效。
    const disabled=value=>panelEvaluate(daily,flag=>{
      window[Symbol.for('local.codex.theme.studio.sheet')].disabled=flag;
    },value);
    await disabled(true);
    try{await verify('disabled')}finally{await disabled(false)}
    // 客户端从根元素读取图表配色，再生成 SVG。图表专用变量不能改动按钮和链接共用的强调色。
    const diagramColors=await daily.evaluate(()=>{
      const root=getComputedStyle(document.documentElement);
      const read=name=>root.getPropertyValue(name).trim();
      const node='--mermaid-node-color';
      const colors=[read(node),read('--app-color-background-accent'),read('--app-color-text-accent')];
      const custom=document.createElement('style');
      custom.textContent=':root{--mermaid-node-color:#abc123}';
      document.head.append(custom);
      try{return [...colors,read(node)]}finally{custom.remove()}
    });
    assert.deepEqual(diagramColors,['#e3eae4','#386b4b','#386b4b','#abc123']);
    const skin=await daily.evaluate(()=>{
      const paint=s=>getComputedStyle(document.querySelector(s));
      // 让同一浏览器计算上游的混色值，避免把屏幕采样结果或颜色序列化格式写死。
      const source=document.createElement('span');
      source.style.cssText='background-color:color-mix(in srgb,#141614 6.5%,#fff);border:1px solid color-mix(in srgb,#d6ddd6 75%,transparent)';
      document.body.append(source);
      const link=document.createElement('span');
      link.setAttribute('data-file-reference','');
      link.setAttribute('role','button');
      link.style.cssText='background:red;border:2px solid red';
      link.innerHTML='<span data-underline-on-hover style="background:red;color:blue;box-shadow:0 0 1px red">文件</span>';
      document.querySelector('[data-markdown-text-style="assistant-message"] p').append(link);
      const shadow=document.querySelector('[data-codex-theme-studio]').shadowRoot;
      const options=[...shadow.querySelectorAll('.list button')];
      const list=shadow.querySelector('.list');
      const selected=shadow.querySelector('.list button[aria-pressed=true]');
      // 模拟客户端从发送切换到停止，检查白色图标和相邻的普通中性色按钮。
      const action=document.querySelector('.send');
      const sendColor=getComputedStyle(action).backgroundColor;
      action.className='size-token-button-composer rounded-full bg-neutral-solid text-neutral-solid';
      action.style.cssText='background-color:#141614;color:black';
      const neighbor=document.createElement('button');
      neighbor.className='bg-neutral-solid text-neutral-solid';
      neighbor.style.cssText=action.style.cssText;
      action.after(neighbor);
      document.querySelector('.ProseMirror').focus();
      return {side:paint('[data-sidebar-navigation-root]').backgroundColor,
        chat:paint('[data-thread-navigation-content]').backgroundColor,
        titlebar:paint('[data-app-shell-titlebar]').backgroundColor,
        title:paint('[data-app-shell-main-titlebar]').backgroundColor,
        sendColor,stop:getComputedStyle(action).backgroundColor,
        symbol:getComputedStyle(action.querySelector('svg')).color,neighbor:getComputedStyle(neighbor).backgroundColor,
        bubble:paint('[data-user-message-bubble]').backgroundColor,
        edge:paint('[data-user-message-bubble]').boxShadow,
        ring:paint('.composer-surface-chrome').boxShadow,
        inline:paint('p code').backgroundColor,
        expectedFill:getComputedStyle(source).backgroundColor,expectedBorder:getComputedStyle(source).border,
        inlineBorder:paint('p code').border,inlineShadow:paint('p code').boxShadow,
        link:paint('[role=link]').color,file:getComputedStyle(link.firstChild).color,
        fileFill:getComputedStyle(link.firstChild).backgroundColor,fileEdge:getComputedStyle(link).borderWidth,
        compact:list.clientWidth<=246&&list.clientHeight<=33&&options.length===5&&options.every(b=>b.querySelector('svg')&&b.title),
        label:selected.title,icon:getComputedStyle(selected).color};
    });
    assert.equal(skin.side,'rgb(233, 237, 233)');
    assert.equal(skin.chat,'rgb(250, 251, 249)');
    assert.equal(skin.titlebar,skin.chat);
    assert.ok([skin.chat,'rgba(0, 0, 0, 0)'].includes(skin.title));
    assert.equal(skin.sendColor,'rgb(56, 107, 75)');
    assert.equal(skin.stop,skin.sendColor);
    assert.equal(skin.symbol,'rgb(253, 253, 253)');
    assert.equal(skin.neighbor,'rgb(20, 22, 20)');
    assert.equal(skin.bubble,'rgb(255, 255, 255)');
    assert.match(skin.edge,/214, 221, 214/);
    assert.match(skin.ring,/128, 199, 118, 0.2/);
    assert.equal(skin.inline,skin.expectedFill);
    assert.equal(skin.inlineBorder,skin.expectedBorder);
    assert.equal(skin.inlineShadow,'none');
    assert.equal(skin.file,skin.link);
    assert.equal(skin.fileFill,'rgba(0, 0, 0, 0)');
    assert.equal(skin.fileEdge,'0px');
    assert.equal(skin.link,'rgb(51, 112, 68)');
    assert.ok(skin.compact,JSON.stringify(skin));
    assert.equal(skin.label,'草墨石砚');
    assert.equal(skin.icon,'rgb(56, 107, 75)');
    assert.equal(await icons.count(),5);
    // 在同一时点记录路径，保留原断言到组尾，让导入、安全模式与移除也能独立暴露问题。
    const directories=await dirs.allTextContents();
    const firstTitle=await dirs.first().getAttribute('title');
    const eventName=await panelEvaluate(daily,()=>window[Symbol.for('local.codex.theme.studio.sheet')].directoryEvent);
    {
      assert.match(eventName,/^codex-theme-file-/);
      assert.deepEqual(await daily.evaluate(name=>{
        const row=document.querySelector('.change-files > div').cloneNode(true);
        const button=row.querySelector('button');
        let reads=0;
        button.__reactFiber$example={memoizedProps:{get cwd(){reads++;return 'C:\\ignored'}}};
        document.body.append(row);
        try{
          button.dispatchEvent(new Event(name,{bubbles:true}));
          button.__reactFiber$example={memoizedProps:{cwd:'C:\\ignored'}};
          button.dispatchEvent(new CustomEvent(name,{bubbles:true,detail:{path:'C:\\forged'}}));
          row.removeAttribute('class');
          button.dispatchEvent(new Event(name,{bubbles:true}));
          return [reads,row.querySelectorAll('[data-studio-file-dir]').length,typeof window.__codexThemeBridge];
        }finally{row.remove()}
      },eventName),[0,0,'undefined']);
    }
    if(!afterWidth)await prepareWidth();
    await select('切至 ChatGPT 基础主题','');
    assert.equal(await icons.count(),0);
    assert.equal(await dirs.count(),0);
    assert.equal(await daily.locator('.change-files .text-codex-description').first().textContent(),'public/');
    const upload=panel.locator('input[type=file]');
    await upload.setInputFiles({name:'bad.cdtheme',mimeType:'application/zip',buffer:Buffer.from('bad')});
    await panel.getByText(/主题包损坏/).waitFor({timeout:8000});
    const file=join(folder,'Codex - 星夜.cdtheme');
    for(const label of ['确认导入','确认更新']){
      await upload.setInputFiles(file);
      await panel.getByRole('button',{name:label}).click({timeout:8000});
      await panel.locator('.feedback:empty').waitFor({state:'attached',timeout:8000});
      await color('#ab3366');
      assert.equal(await body.inputValue(),'inter');
      await assertNarrow();
      const leading=await daily.locator('[data-markdown-text-style="assistant-message"] p').first()
        .evaluate(el=>parseFloat(getComputedStyle(el).lineHeight)/parseFloat(getComputedStyle(el).fontSize));
      assert.ok(Math.abs(leading-1.74)<.01,'导入主题的回答排版未生效');
      assert.equal(await panel.locator('details summary').textContent(),'我的主题 · 1');
    }
    // 在已应用个人样式时进入安全模式，重载后仍然隔离，退出后还原。
    const choiceFile=join(dir,'choice');
    const prior=await readFile(choiceFile,'utf8');
    assert.match(await panel.locator('.maintenance strong').innerText(),/^v\d+\.\d+\.\d+/);
    assert.ok(await panel.getByRole('button',{name:'检查更新'}).isDisabled());
    assert.match(await panel.getByRole('group',{name:'版本与更新'}).innerText(),/未配置在线更新源/);
    // 只在当前同步帧展示模拟发行数据，不接入下载进程。说明中的标签必须保持纯文本。
    const updateView=await panelEvaluate(daily,selected=>{
      const {panel}=window[Symbol.for('local.codex.theme.studio.sheet')];
      const root=document.querySelector('[data-codex-theme-studio]').shadowRoot;
      const data={current:'1.0.0',host:'99.0.0.0',compatibility:'unknown',configured:true,auto:true,
        release:{latest:'1.1.0',notes:'<b>纯文本说明</b>',available:true}};
      const row=root.querySelector('.maintenance');
      panel.refresh(selected,{...data,installMode:'service-only'});
      const lite=row.innerText.includes('仅服务')&&row.innerText.includes('立即更新');
      panel.refresh(selected,{...data,installMode:'full'});
      return [lite,row.innerText.includes('完整安装'),row.innerText.includes('最新 v1.1.0'),!/客户端|兼容性|99\.0\.0\.0/.test(row.innerText),
        row.innerText.includes('立即更新'),row.querySelector('input').checked,
        row.querySelector('.notes').textContent,row.querySelectorAll('b').length];
    },JSON.parse(prior));
    assert.deepEqual(updateView,[true,true,true,true,true,true,'更新说明\n<b>纯文本说明</b>',0]);
    await panel.getByRole('button',{name:'进入安全模式'}).click();
    await color('');
    await verify('native');
    assert.equal(await locked.count(),0);
    assert.equal(await panel.locator('details summary').count(),0);
    assert.equal(await readFile(choiceFile,'utf8'),prior);
    await daily.reload();
    await setup();
    await panel.getByRole('button',{name:'退出安全模式'}).click({timeout:8000});
    await color('#ab3366');
    await verify('theme');
    assert.equal(await readFile(choiceFile,'utf8'),prior);
    await daily.reload();
    await color('#ab3366');
    await setup();
    await panel.locator('details summary').click();
    await panel.getByRole('button',{name:'移除 星夜'}).click();
    await panel.getByRole('button',{name:'确认移除'}).click();
    await saved('native',s=>s.conversationWidth.mode==='narrow');
    await color('');
    await verify('native');
    assert.equal(await daily.evaluate(()=>getComputedStyle(document.documentElement)
      .getPropertyValue('--mermaid-node-color').trim()),'','基础主题不保留节点底色');
    assert.equal(await panel.count(),1);
    assert.equal(await independent.evaluate(()=>document.adoptedStyleSheets.length),0);
    assert.equal(await readFile(catalog,'utf8'),before);
    await select('草墨石砚','#386b4b');
    assert.equal(await locked.count(),4);
    if(eventName)assert.equal(await daily.evaluate(name=>{
      const row=document.querySelector('.change-files > div').cloneNode(true);
      const button=row.querySelector('button');
      button.__reactFiber$example={memoizedProps:{cwd:'C:\\expired'}};
      document.body.append(row);
      try{
        button.dispatchEvent(new Event(name,{bubbles:true}));
        return row.querySelectorAll('[data-studio-file-dir]').length;
      }finally{row.remove()}
    },eventName),0);
    assert.deepEqual(directories,['C:\\Example\\public','D:\\Repo\\tests']);
    assert.equal(firstTitle,'C:\\Example\\public\\app.mjs');
  }

  // 既能单独启动，也能接续导入和重载后的会话。
  async function performanceSuite(){
    await select('草墨石砚','#386b4b');
    await widthPanel.getByRole('button',{name:'宽',exact:true}).click();
    await saved('4',s=>s.conversationWidth.mode==='wide');
    await checkPerformance(daily,port);
    await select('切至 ChatGPT 基础主题','');
    assert.equal(await daily.locator(structureMarkers).count(),0);
    await select('启用 Codex Theme','#386b4b');
    assert.ok(await daily.locator(structureMarkers).count()>0);
  }

  // 所有服务组均检查正常退出。完整回归还验证最后一次应用的样式和锁定状态均已撤销。
  async function close(){
    await stop();
    assert.equal(await daily.evaluate(()=>document.adoptedStyleSheets.length),0);
    assert.equal(await panel.count(),0);
    assert.equal(await daily.locator(structureMarkers).count(),0);
    if(service){
      assert.deepEqual(await borders(),[true,true,true]);
      assert.equal(await locked.count(),0);
      assert.equal(await daily.locator('#unavailable').evaluate(el=>el.parentElement.inert),true);
      await daily.locator('#native-font').click();
      await control.independent.close();
    }
    await daily.close();
  }
  return {width,appearance,fonts:fontsSuite,service:serviceSuite,performance:performanceSuite,close,
    verify,
    async stageZero(){
      await select('草墨石砚','#386b4b');
      await saved('4');
      return daily;
    }};
}
