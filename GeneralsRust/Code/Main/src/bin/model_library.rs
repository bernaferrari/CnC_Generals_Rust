//! Build a portable actor library from the installed game or specified BIG files.
fn main() -> anyhow::Result<()> {
    generals_main::assets::models::convert_library(
        std::env::args_os().skip(1).map(Into::into).collect(),
    )
}
