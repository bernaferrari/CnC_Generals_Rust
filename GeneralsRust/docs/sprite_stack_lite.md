# Sprite Lite preview

The opt-in WGPU path draws models from horizontal pixel slices. The normal launcher keeps its existing behavior. Both paths currently require a configured game installation. Run these commands from GeneralsRust with the usual local data paths set.

```bash
cargo build --locked -p generals_main --features gpui-menu,network --bin generals --bin pack_sprite_stack
scripts/run_sprite_lite.sh
```

Play a skirmish and quit normally. Only meshes encountered during play enter the cache. The preview limits horizontal resolution to 40 pixels and height to 32 layers per mesh. To pack that cache and test with a fresh fallback directory, use a new output name for each bake.

```bash
target/debug/pack_sprite_stack target/sprite-lite target/skirmish.zhs
GENERALS_SPRITE_STACK_PACK="$PWD/target/skirmish.zhs" \
GENERALS_SPRITE_STACK_CACHE_DIR="$PWD/target/sprite-lite-check" \
scripts/run_sprite_lite.sh
```

The pack stores independent lossless zstd records. The renderer reads the index at startup and decodes individual meshes on demand. Missing records fall back to loose strips or the original model conversion. New PNGs in the check directory identify gaps in coverage. The web exporter uses loose files. Rebuild from a clean cache when changing source art or mods because mesh keys do not fingerprint the source content.

The 20,000,000-byte limit applies only to this graphics pack. It excludes the executable, model hierarchy and animation, terrain, maps, rules, UI, sound and movies. Skipping intro playback does not remove campaign movie dependencies. This preview is for local testing with existing assets.
