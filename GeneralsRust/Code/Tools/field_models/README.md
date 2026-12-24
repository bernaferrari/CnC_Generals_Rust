# Portable actor library and replacement skins

Enhanced mode uses a single replacement for each matching W3D container and mesh. The actor still supplies the animation, attachment points, combat state and collision shape. Classic keeps the source model.

The bundled Ranger is an original Blender model. Regenerate it from this directory with a Blender installation on your path.

```sh
blender --background --factory-startup --python ranger.py
blender --background --factory-startup --python ranger.py -- --distant
```

The game embeds both GLBs at build time. Regenerate them together to keep joints and palette slots aligned. In opaque batches the GPU chooses the distant skin below about 90 pixels of standing height. Both levels use the same pose and team colors. Single draws, custom skins and devices without indirect first-instance support keep the full mesh.

Players do not need Blender. To preview an alternate skin without rebuilding, set `GENERALS_MODEL_LIBRARY` to an absolute directory, place the replacement at `fork/AIRNGR_SKN.AIRNGR-SKN.glb` inside it, and restart. The directory is read once when the forward renderer starts. A matching file takes precedence over the bundled skin. Rejected geometry falls back to the existing W3D mesh. Remove the file to use the bundled Ranger again.

## The soldier

With the Wild look every infantryman is one modelled body with interchangeable gear, so an army is drawn from two small meshes. `soldier.py` sculpts it and `render_pipeline/soldier` picks the kit, aims the rifle, plants the feet and takes over as a ragdoll when he falls. Regenerate both levels together:

```sh
blender --background --factory-startup --python soldier.py
blender --background --factory-startup --python soldier.py -- --distant
```

Every trade wears its own mix of head, gear, weapon and colours, listed in `Outfit::of`. A test fails when two armed trades share all but their colours.

`-- --preview out.png` renders a look at it. The muzzle position is shared with the rules through `gunnery::stance`, and a test fails if the two drift apart.

## Choosing models and presentation

The default is Enhanced. Set these environment variables before launch. Restart after changing a model or option.

| `GENERALS_MODEL_SOURCE` | Original geometry | Enhanced replacements |
| --- | --- | --- |
| unset or `enhanced` | GLB cache, populated on first use | Matching fork skins, bundled skins, procedural wheels and missiles |
| `original` | Same GLB cache | Disabled |
| `glb` | Read-only GLB library, no W3D or source texture fallback in the model loader | Enhanced replacements |
| `w3d` | Decode directly from Westwood data, bypass GLB reads and writes | Disabled |

Classic keeps original models. Independently set `GENERALS_SPRITE_STACK=1` for pixel stacks or leave it unset for mesh rendering. Both use the actor's bone transforms. The sprite cache stores rigid strips on disk and keeps joint strips in memory. A strip spanning two bones follows both attachment points, so bending a knee moves the same pixels used for picking.

## Conversion and playback

Ordinary play populates the library on demand. To convert the mounted game before playing, run the following from GeneralsRust. Use a separate library for each mod or source installation.

```sh
export GENERALS_MODEL_LIBRARY="$HOME/GeneralsModels"
cargo run --locked -p generals_main --bin model_library
GENERALS_MODEL_SOURCE=glb cargo run --locked -p generals_main --features gpui-menu --bin generals -- --ui gpui
```

The converter accepts explicit BIG files or directories containing BIG files after `--`. With no arguments it uses the default archive search. Check the conversion summary for unresolved assets. A library populated by ordinary play covers only the assets already requested. Run conversion again for changed content before using read-only mode.

The root defaults to `UserData/Models` relative to the working directory. Move the complete `original/v2/` tree and any authored `fork/` files together. The old per-mesh v1 cache is no longer used. Keep the source installation until conversion has been verified. This covers model presentation. Maps, terrain data, game definitions, UI, audio and movies retain their existing loaders.

## GLB format

Actor GLBs have indexed mesh primitives with standard positions, normals, UVs and colors. The optional `GENERALS_actor` extension points to a Zstandard-compressed MessagePack buffer view. It carries the source-specific material passes, HTree pivots, skin links, level-of-detail and attachment records, effects and embedded clips. Joint-local vertices require the game's pose evaluation. Generic glTF viewers can inspect the meshes but cannot play these animations or reconstruct Westwood material passes.

Shared textures and external clips are separate GLBs with that extension. Their keys are the normalized texture request and the exact hierarchy/animation pair. Keeping them separate avoids duplicating texture pixels and motion channels across actors. The converter stores physical texture names once. A request for a missing TGA can resolve to the matching DDS and vice versa. Compressed DDS blocks and authored mip ranges survive conversion. TGA sources become lossless RGBA pixels compressed with Zstandard on disk. Playback never needs the TGA decoder for these records. No GPU resources or W3D file payloads are serialized.

Generated files are written atomically. Checksums catch corruption. Ordinary play checks the source file or archive location, size and modification time and can regenerate damaged packages. The `glb` mode never repairs or replaces files. Use `RUST_LOG=generals_main::assets::models::packages=debug` to inspect hits and writes. Use only trusted libraries. To author a skin, use the profile below.

## Authoring contract

This is a narrow glTF 2.0 profile. It targets rigidly weighted infantry. Each mesh node needs an integer `extras.joint` present in the source skin. Vertices are local to that joint in game units. Node transforms place parts in the Blender preview. At runtime the game replaces those transforms with the animated joint palette. Apply geometry edits to the vertices before exporting.

Export indexed triangles with packed float POSITION and NORMAL attributes, unsigned 16-bit indices and flat base-color factors. A material named `band` takes the owning team's color. The loader combines the parts into one indexed mesh and one palette texture, with up to 64 colors and 65,535 vertices. Disk overrides are limited to 4 MiB each. Textured materials, multiple weights per vertex and independent glTF animation clips are outside this profile.

The original assets remain in the installed game. No converted retail geometry is distributed here.

In Enhanced mode the bundled kit also fits compatible military infantry by named joints. It adapts to separate forearms and calves and keeps equipment triangles on their source pivots. The Ranger uses its own rifle. Other compatible rigs omit the kit rifle and carry their original equipment. Missing joints or incompatible skin weights leave the original mesh in place. Per-mesh GLB overrides take priority and use the source joint indices directly.
