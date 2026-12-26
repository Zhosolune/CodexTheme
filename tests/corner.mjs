import assert from 'node:assert/strict';
import {presets,stylesheet} from '../packages/theme-core/theme.mjs';
import {watchStructure} from '../apps/theme/src/structure.mjs';

// 复现 Windows 停靠侧栏。原生外框从菜单下沿开始，正文比它低 8 px，标题控件悬浮在正文上方。
const shell=`<style>
  body{margin:0}
  [data-app-shell-frame]{isolation:isolate;position:relative;height:160px}
  [data-app-shell-surface-backing]{position:absolute;inset:12px 0 0 12px;border-radius:12px 0 0 12px}
  [data-app-shell-surface-backing]::before,[data-app-shell-surface-backing]::after{
    content:"";position:absolute;inset:0;border-radius:inherit}
  [data-app-shell-surface-backing]::before{z-index:-1;background:white}
  body.reference [data-app-shell-surface-backing]::before{background:var(--studio-chat)!important}
  [data-app-shell-surface-backing]::after{z-index:45;outline:1px solid #1a1c1f14}
  [data-app-shell-titlebar]{position:fixed;inset:12px 0 auto 12px;height:8px;z-index:30}
  [data-app-shell-main-titlebar]{position:relative;margin-top:8px;height:46px}
  [data-app-shell-main-surface]{position:absolute;inset:20px 0 0 12px;border-left:1px solid transparent;
    border-radius:12px 0 0 12px;clip-path:border-box}
  [data-app-shell-main-pane]{height:100%}
  /* 保持合成层和布局不变，只移除正文、标题栏的额外绘制。 */
  body.reference [data-app-shell-frame][data-app-shell-sidebar-open] :is(
    [data-app-shell-titlebar],[data-app-shell-main-titlebar],[data-app-shell-main-surface],[data-app-shell-main-pane]){
    background:transparent!important;border-color:transparent!important;box-shadow:none!important}
</style><div data-app-shell-frame data-app-shell-application-menu-bar="true"
  data-app-shell-responsive-sidebar="false" data-app-shell-sidebar-open="true">
  <div data-app-shell-surface-backing="true"></div>
  <div data-app-shell-titlebar><div data-app-shell-main-titlebar></div></div>
  <div data-app-shell-main-surface="default"><div data-app-shell-main-pane></div></div>
</div>`;

/** 对照只绘制原生外框时的像素，捕获第二条弧线、重复描边和标题栏色差。 */
export async function testCorner(browser){
  for(const scale of [1.5,1,1.25,2]){
    const page=await browser.newPage({viewport:{width:96,height:72},deviceScaleFactor:scale});
    try{
      await page.setContent(shell);
      const stop=await page.evaluateHandle(watchStructure);
      for(const id of ['4','chuanban-forest-night-dark','3']){
        const theme=presets.find(p=>p.id===id);
        const style=await page.addStyleTag({content:stylesheet({...theme,css:''})});
        const background=await page.evaluate(()=>getComputedStyle(
          document.querySelector('[data-app-shell-surface-backing]'),'::before').backgroundColor);
        assert.equal(background,'rgb('+theme.colors.chat.slice(1).match(/../g).map(v=>parseInt(v,16)).join(', ')+')');
        const actual=await page.screenshot();
        await style.evaluate((el,css)=>el.textContent=css,stylesheet({...theme,css:''},{panel:true}));
        assert.ok(actual.equals(await page.screenshot()),theme.name+' 的常驻面板与独立预览圆角不一致');
        await page.evaluate(()=>document.body.classList.add('reference'));
        const reference=await page.screenshot();
        assert.ok(actual.equals(reference),theme.name+' 在 '+scale*100+'% 缩放时有额外绘制');
        await page.evaluate(()=>document.body.classList.remove('reference'));
        await style.evaluate(el=>el.remove());
      }
      await stop.evaluate(cleanup=>cleanup());
    }finally{await page.close()}
  }
  console.log('浅色、深色和原有预设的左上角在四档缩放下均与单层外框一致。');
}
