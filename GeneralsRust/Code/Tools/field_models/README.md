# Infantry skins

Enhanced mode uses a single replacement for each matching W3D container and mesh. The actor still supplies the animation, attachment points, combat state and collision shape. Classic keeps the source model.

The bundled Ranger is an original Blender model. Regenerate it from this directory with a Blender installation on your path.

```sh
blender --background --factory-startup --python ranger.py
```

The game embeds the exported GLB at build time. Players do not need Blender. To preview an alternate skin without rebuilding, set `GENERALS_MODEL_LIBRARY` to an absolute directory, place the replacement at `fork/AIRNGR_SKN.AIRNGR-SKN.glb` inside it, and restart. The directory is read once when the forward renderer starts. A matching file takes precedence over the bundled skin. Rejected geometry falls through to the bundled skin for compatible rigs, then to W3D. Remove the file to use the bundled Ranger again.

## Choosing models and presentation

Set `GENERALS_MODEL_SOURCE=w3d` before launch to keep source models, including wheels and missiles, while retaining Enhanced gameplay. Leave it unset for the usual Enhanced replacements. Classic uses source models either way.

Independently set `GENERALS_SPRITE_STACK=1` for pixel stacks or leave it unset for mesh rendering. Both paths use the same model choice and the actor's bone transforms. Rigid strips are cached on disk. Joint strips are reused in memory during play. Neither path converts the game archives to glTF on startup. GLB support covers the skin profile below and still requires the original actor.

## Authoring contract

This is a narrow glTF 2.0 profile. It targets rigidly weighted infantry. Each mesh node needs an integer `extras.joint` present in the source skin. Vertices are local to that joint in game units. Node transforms place parts in the Blender preview. At runtime the game replaces those transforms with the animated joint palette. Apply geometry edits to the vertices before exporting.

Export indexed triangles with packed float POSITION and NORMAL attributes, unsigned 16-bit indices and flat base-color factors. A material named `band` takes the owning team's color. The loader combines the parts into one indexed mesh and one palette texture, with up to 64 colors and 65,535 vertices. Disk overrides are limited to 4 MiB each. Textured materials, multiple weights per vertex and independent glTF animation clips are outside this profile.

The original assets remain in the installed game. No converted retail geometry is distributed here.

In Enhanced mode the bundled kit also fits compatible military infantry by named joints. It adapts to separate forearms and calves and keeps equipment triangles on their source pivots. The Ranger uses its own rifle. Other compatible rigs omit the kit rifle and carry their original equipment. Missing joints or incompatible skin weights leave the original mesh in place. Per-mesh GLB overrides take priority and use the source joint indices directly.
