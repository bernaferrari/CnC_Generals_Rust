// Split from `gui/shell/base.rs` dump. Included by `base/mod.rs`.
/// Residual: last ShellMap action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualShellMapAction {
    None = 0,
    Show = 1,
    Hide = 2,
    Toggle = 3,
}
