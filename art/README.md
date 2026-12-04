# Game art

Editable production models are in `source/`: `beaver.blend`, `wolf.blend`, `deer.blend`, `rabbit.blend`, `bird.blend`, `trees.blend`, `tree_stages.blend`, and `grasses.blend`. The `*_brushwork.png` files are editable animal textures. The game embeds the exported models from `crates/game/assets/models/`.

## Rebuilding assets

Run the builders from the repository root with Blender 5.3:

```powershell
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/build_art.py
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/build_trees.py
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/build_tree_stages.py
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/build_grasses.py
```

For a beaver-only rebuild, run `tools/build_beaver.py` with the same background arguments. Build mature trees before growth stages, which derive from the mature export.

Builders replace both editable sources and exports. After manual model edits, export the edited Blender file directly instead of rebuilding it.

## Export requirements

Use GLB, selected model and armature, +Y up, sampled Actions, vertex colors, and no compression. For animals, embed the base-color texture and UV0, and explicitly export the vertex-color layer named `Color`. Preserve bone and action names. Export both the main mesh and the mesh ending in `_LOD`. Skin weights must be normalized with at most four influences per vertex. Animation channels support translation, rotation, and scale with linear or step interpolation.

Keep the beaver's material slots ordered as coat, hide, eyes, and nose. Inherited colors and wet-coat overrides apply to the coat. `tools/beaver_anatomy.py` defines its connected body; `tools/build_beaver.py` finishes the model and animations. `tools/woodland_surface.py` generates coat layers and brushwork textures.

Trees separate bark and foliage for seasonal rendering. Grass material names start with `Grass` for foliage and `Seedheads` for seed heads. Vegetation wind weights are assigned during model import; weather movement is rendered by `foliage.wesl`.

## Reviewing assets

Capture exported animals through the game renderer:

```powershell
cargo run -p game -- --art-capture captures/art
```

Use `--art-review` for the interactive animal lineup and `--vegetation-review` for trees and grasses. Blender review tools include `tools/render_art.py` and `tools/render_beaver_motion.py`.

Generated review images, videos, reports, and historical anatomy studies are disposable outputs and excluded from version control. Keep production models and brushwork textures in `source/`, and place new game captures under `captures/`.
