# Sprite Lite preview

The opt-in WGPU path draws models from horizontal pixel slices. The normal launcher keeps its existing behavior. Both paths currently require a configured game installation. Run these commands from GeneralsRust with the usual local data paths set.

```bash
cargo build --locked -p generals_main --features gpui-menu,network --bin generals --bin pack_sprite_stack
scripts/run_sprite_lite.sh
```

Play a skirmish and quit normally. Only meshes encountered during play enter the cache. Without a pack the launcher defaults to `fine`, with 80 pixels across and up to 48 layers in `target/sprite-lite-fine`. With a pack it defaults to `compact`, with 40 pixels across ordinary meshes, 64 across vehicles, 80 across wide PRG rock groups and up to 32 layers. Set `GENERALS_LITE_DETAIL` explicitly to override the default. Match the setting used to bake the pack. Use separate cache directories when overriding the cache path.

The preview launcher sets `GENERALS_LITE_TONES=1` to synthesize short effects through the existing audio mixer. Music, voice recordings and ambient loops are omitted. Pass `-noaudio` for silence. To inspect generated events, set `RUST_LOG=info,sprite_lite_audio=trace`. Shadows still use the original model geometry.

Opaque vehicle parts switch between horizontal and vertical cuts of the same pixel data as they turn. Other meshes use original geometry at grazing angles. This keeps falling trees, thin branches and vehicle wheels continuous as the view approaches the horizon. Keep the original meshes and their textures in local test data even when a strip is available. To check this transition, watch the opening of MD_USA01 through the motorcycle charge and the overhead camera cut.

To bake compact data, run the compact preview first. Use a new output name for each bake.

```bash
GENERALS_LITE_DETAIL=compact scripts/run_sprite_lite.sh
target/debug/pack_sprite_stack target/sprite-lite target/skirmish.zhs
GENERALS_SPRITE_STACK_PACK="$PWD/target/skirmish.zhs" \
GENERALS_SPRITE_STACK_CACHE_DIR="$PWD/target/sprite-lite-check" \
scripts/run_sprite_lite.sh
```

The pack stores independent lossless zstd records. The renderer reads the index at startup and decodes individual meshes on demand. Missing records fall back to loose strips or the original model conversion. New PNGs in the check directory identify gaps in coverage. The web exporter uses loose files. Rebuild from a clean cache when changing source art or mods because mesh keys do not fingerprint the source content.

The 20,000,000-byte limit applies only to this graphics pack. It excludes the executable, model hierarchy and animation, terrain, maps, rules, UI, sound and movies. Skipping intro playback does not remove campaign movie dependencies. This preview is for local testing with existing assets.

## Measuring dependencies locally

Trace a representative run with the pack enabled. Collect additional logs for different maps, factions and late-game units. The staging script takes directories containing the Zero Hour and base BIG files, the baked pack, a new destination and one or more logs. It preserves archive precedence by keeping separate files in both roots.

```bash
RUST_LOG=info,sprite_lite_assets=trace \
GENERALS_SPRITE_STACK_PACK="$PWD/target/skirmish.zhs" \
scripts/run_sprite_lite.sh >target/lite.log 2>&1
python3 scripts/stage_sprite_lite.py "$ZH_ROOT" "$BASE_ROOT" \
  target/skirmish.zhs target/lite-data target/lite.log
```

The resulting byte count covers staged data before compression. The script keeps definitions and loose script, cursor and water resources, filters graphics and maps by observed reads, retains companion files in each observed Maps/Name/Name.map directory, and omits music, speech, sound effects and movies. Coverage depends on which scenes ran. Test with a clean cache and check archive paths in the log, since installation discovery can otherwise conceal missing files. The output is a local test fixture derived from your installation.

Run the staged preview and measure a compressed local archive with the following commands. The launcher selects the staged roots for this process. It leaves normal installation discovery enabled. Use an isolated test machine or block access to other installs when verifying coverage.

```bash
GENERALS_LITE_DATA="$PWD/target/lite-data" scripts/run_sprite_lite.sh
tar -cf - -C target/lite-data base zh sprites.zhs | zstd -12 -o target/lite-data.tar.zst
wc -c target/lite-data.tar.zst
```

The staging script includes prewarmed animation variants, idle and construction poses for encountered skeletons. If a run reports a missing W3D companion, include its log along with the original trace when staging to a fresh destination. A startup trace cannot establish coverage for a complete match or campaign.
