//! Bake the opt-in native sprite cache into a bounded, lossless graphics pack.
use generals_main::graphics::sprite_stack::cache::pack;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [root, output] = args.as_slice() else {
        return Err("usage: pack_sprite_stack CACHE_DIR NEW_OUTPUT_FILE".into());
    };
    let size = pack::bake(root, output, 20_000_000)?;
    println!(
        "{} bytes of sprite data written to {}",
        size,
        output.display()
    );
    Ok(())
}
