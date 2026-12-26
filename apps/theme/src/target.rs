/// 正式服务只使用主窗口。独立配置仅用于隔离测试。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Independent,
    Main,
}
