# Infantry skins

Enhanced mode uses a single replacement for each matching W3D container and mesh. The actor still supplies the animation, attachment points, combat state and collision shape. Classic keeps the source model.

The bundled Ranger is an original Blender model. Regenerate it from this directory with a Blender installation on your path.

```sh
blender --background --factory-startup --python ranger.py
```

The game embeds the exported GLB at build time. Players do not need Blender. To preview an alternate skin without rebuilding, set `GENERALS_MODEL_LIBRARY` to an absolute directory, place the replacement at `fork/AIRNGR_SKN.AIRNGR-SKN.glb` inside it, and restart. The directory is read once when the forward renderer starts. A matching file takes precedence over the bundled skin. Rejected geometry falls back to the existing W3D mesh. Remove the file to use the bundled Ranger again.

## Choosing models and presentation

The default is Enhanced. Set these environment variables before launch. Restart after changing a model or option.

| `GENERALS_MODEL_SOURCE` | Original geometry | Enhanced replacements |
| --- | --- | --- |
| unset or `enhanced` | GLB cache, populated on first use | Matching fork skins, bundled skins, procedural wheels and missiles |
| `original` | Same GLB cache | Disabled |
| `w3d` | Decode directly from Westwood data, bypass GLB reads and writes | Disabled |

Classic keeps original models. Independently set `GENERALS_SPRITE_STACK=1` for pixel stacks or leave it unset for mesh rendering. Both use the actor's bone transforms. The sprite cache stores rigid strips on disk and keeps joint strips in memory.

## Geometry cache

`GENERALS_MODEL_LIBRARY` defaults to `UserData/Models` relative to the working directory. The game reads authored skins from `fork/` and only writes generated geometry under `original/v1/`. It converts each encountered mesh once, without a startup scan. The filename is the SHA-256 of the source mesh chunk. Changed content gets a new entry. Deleting the generated directory while the game is closed is safe. Old versions are not automatically pruned.

Each GLB contains indexed positions, normals, primary UVs and vertex colors. A trailing checksum chunk detects damaged cache files. Missing or rejected entries are rebuilt from the original data. An unwritable cache leaves the decoded geometry usable. Set `RUST_LOG=generals_main::assets::models::geometry_glb=debug` to see builds and hits.

The cache represents local geometry. Skinned vertices are joint-local and need the actor's bone palette for assembly. Materials, additional UV layers, animation, effects and attachments still come from the original files. Keep the game archives installed. To author a replacement, use the profile below. Editing generated files will invalidate their checksum.

## Authoring contract

This is a narrow glTF 2.0 profile. It targets rigidly weighted infantry. Each mesh node needs an integer `extras.joint` present in the source skin. Vertices are local to that joint in game units. Node transforms place parts in the Blender preview. At runtime the game replaces those transforms with the animated joint palette. Apply geometry edits to the vertices before exporting.

Export indexed triangles with packed float POSITION and NORMAL attributes, unsigned 16-bit indices and flat base-color factors. A material named `band` takes the owning team's color. The loader combines the parts into one indexed mesh and one palette texture, with up to 64 colors and 65,535 vertices. Disk overrides are limited to 4 MiB each. Textured materials, multiple weights per vertex and independent glTF animation clips are outside this profile.

The original assets remain in the installed game. No converted retail geometry is distributed here.

In Enhanced mode the bundled kit also fits compatible military infantry by named joints. It adapts to separate forearms and calves and keeps equipment triangles on their source pivots. The Ranger uses its own rifle. Other compatible rigs omit the kit rifle and carry their original equipment. Missing joints or incompatible skin weights leave the original mesh in place. Per-mesh GLB overrides take priority and use the source joint indices directly.
