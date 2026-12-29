use rquickjs::{Context, Function, Module, Runtime};
use serde_json::Value;

use crate::Result;

// 与 WebView 共用原始模块。仅加载编译时内嵌的代码，用户数据始终作为 JSON 参数传入。
const RULES: &str = concat!(
    include_str!("../theme.mjs"),
    r#"
globalThis.runRule = (action, text, panel) => {
  try {
    const value = JSON.parse(text);
    const styles = item => panel ? styleParts(item) : {css:stylesheet(item)};
    const result = ({
      name: () => themeName(value),
      stored: () => validate(value, {stored:true}),
      validate: () => validate(value),
      css: () => stylesheet(value),
      catalog: () => presets.map(p=>({...p,typography:typefaces.defaults(p),swatches:[p.colors.side,p.colors.selected,p.colors.accent],...styles({...p,css:''})})),
      entry: () => {
        const c={side:'#eceff4',selected:'#d4dff1',accent:'#2563bb',chat:'#fafbfd',...value.colors};
        return {name:value.name,short:value.name,meta:value.meta,typography:value.typography,colors:value.colors,partial:value.partial,finish:value.finish,mode:luminance(c.chat)>.35?'light':'dark',
          swatches:[c.side,c.selected,c.accent],...styles(value)};
      }
    })[action]();
    return JSON.stringify({result});
  } catch (e) {
    return JSON.stringify({error:e.message});
  }
};
"#
);

/// 驻留在工作线程的主题规则。与预览共用校验和样式编译逻辑，无需 Node.js。
pub struct Rules {
    context: Context,
    panel: bool,
}

impl Rules {
    /// 初始化没有文件、网络和宿主 API 的脚本上下文。
    pub fn new() -> Result<Self> {
        let init = || -> rquickjs::Result<Self> {
            let runtime = Runtime::new()?;
            let context = Context::full(&runtime)?;
            context.with(|ctx| {
                Module::declare(ctx.clone(), "palettes.mjs", include_str!("../palettes.mjs"))?;
                Module::declare(ctx.clone(), "typography.mjs", crate::TYPOGRAPHY)?;
                Module::declare(
                    ctx.clone(),
                    "reply-layout.mjs",
                    include_str!("../reply-layout.mjs"),
                )?;
                Module::evaluate(ctx, "theme.mjs", RULES)?.finish::<()>()
            })?;
            Ok(Self {
                context,
                panel: false,
            })
        };
        init().map_err(|_| "主题规则初始化失败。".into())
    }

    /// 仅为维护结构标记的常驻面板生成目录条目。独立 CSS 和主题包格式不变。
    pub fn for_panel(mut self) -> Self {
        self.panel = true;
        self
    }

    // 从固定入口取回结果，校验错误保留原有中文行列提示。
    fn run(&self, action: &str, input: &Value) -> Result<Value> {
        let response: String = self
            .context
            .with(|ctx| {
                let call: Function = ctx.globals().get("runRule")?;
                call.call((action, input.to_string(), self.panel))
            })
            .map_err(|_: rquickjs::Error| "执行主题规则失败。")?;
        let mut data: Value =
            serde_json::from_str(&response).map_err(|_| "解析主题规则结果失败。")?;
        if let Some(error) = data["error"].as_str() {
            return Err(error.to_owned());
        }
        Ok(data["result"].take())
    }

    // 字符串结果与 JSON 主题分开处理，避免类型异常时应用空样式。
    fn text(&self, action: &str, value: &Value) -> Result<String> {
        self.run(action, value)?
            .as_str()
            .map(String::from)
            .ok_or_else(|| "主题规则返回格式无效。".into())
    }

    /// 校验并规范化主题名。
    pub fn name(&self, value: &Value) -> Result<String> {
        self.text("name", value)
    }

    /// 旧文件允许保留待修复的语法错误，外部资源仍一律拒绝。
    pub fn validate(&self, value: &Value, stored: bool) -> Result<Value> {
        self.run(if stored { "stored" } else { "validate" }, value)
    }

    /// 生成完整或增量样式。
    pub fn css(&self, value: &Value) -> Result<String> {
        self.text("css", value)
    }

    /// 生成设置面板的固定预设。
    pub fn catalog(&self) -> Result<Value> {
        self.run("catalog", &Value::Null)
    }

    /// 将已验证主题映射为与内置配色相同的面板数据。
    pub fn entry(&self, value: &Value) -> Result<Value> {
        self.run("entry", value)
    }
}
