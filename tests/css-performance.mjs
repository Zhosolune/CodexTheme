import assert from 'node:assert/strict';

// 仅允许常驻版已有的局部判断。独立预览、导入主题原文和用户扩展不参与这项检查。
const localConditions=[
  '[data-composer-surface-variant]:not([data-home-feed-composer]*):not(:has(.composer-surface-chrome))',
  '[data-markdown-table]:has(>[data-block-actions]):not(:has(th:nth-child(5)))',
  ':has(>li>input[type="checkbox"])',
  ':has(:is(a[href],[role="link"],[data-markdown-raw-link-label],[data-prompt-link-href],[data-file-reference],[data-prompt-link-text]))',
  ':has([data-code-block],pre)',
  '[data-app-shell-leading-sidebar]:has([data-sidebar-navigation-root])',
  // 外观面板的标题边框及非默认宽度下的输入框。
  '[data-settings-panel]section>:first-child:not([data-settings-search-entry]):has(+[data-codex-theme-studio="appearance"])',
  '.thread-composer-column:not(:has([data-composer-match-home-size]))',
  '[class~="max-w-(--thread-body-max-width)"]:has([data-composer-input],.composer-surface-chrome)'
];

/** 检查生成的常驻 CSS，新增关系或位置选择器必须经过性能复测。 */
export function checkResidentCss(css){
  let rest=css.replace(/\/\*[\s\S]*?\*\//g,'').replace(/\s+/g,'');
  for(const condition of localConditions)rest=rest.replaceAll(condition,'');
  const match=/:has\(|:nth-[a-z-]+\(|:empty\b/i.exec(rest);
  if(match)assert.fail('新增高开销选择器，请用长会话复测：'+rest.slice(Math.max(0,match.index-75),match.index+70));
}
