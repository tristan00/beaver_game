# Game art

The production beaver now uses the connected body from `tools/beaver_anatomy.py`, finished and exported by `tools/build_beaver.py`. Its proportions follow the selected B concept: a raised, fuller head, substantial chest, defined wrists and fingers, and larger hind feet. The finished asset includes directional coat geometry, painted color, separate coat/hide/eye/nose materials, a 32-bone rig, and 21 action clips. `source/beaver.blend` is the editable source; `source/game-renders/beaver-game.png` shows the exported asset in the actual game renderer. The earlier gray study in `source/beaver-anatomy/` is retained as development history, not a pending approval checkpoint.

Editable Blender sources are in `source/`. The game embeds the exported GLB files from `crates/game/assets/models/`, so releases still ship as one executable.

The animal files use the selected painterly woodland direction: continuous skinned bodies, layered fur or feather surfaces, painted vertex colors, embedded brushwork textures, named skeleton bones and action clips, and a lower-detail mesh. Select the skeleton and choose an action in Blender's Action Editor to inspect or edit movement. The tree library separates bark and foliage so the game can apply seasonal colors, leaf loss, and snow.

Build the initial art library with Blender 5.3:

```powershell
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/build_art.py
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/build_trees.py
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/build_tree_stages.py
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/build_grasses.py
```

For a beaver-only rebuild, run `tools/build_beaver.py` with the same Blender background arguments. `build_art.py -- beaver` delegates to that builder. Keep the four material slots in order: coat, hide, eyes, nose. Inherited fur colors and wet-coat overrides apply only to the coat; the other materials retain their exported roughness and color. Mouth and paw load anchors track the revised muzzle and hands.

The beaver has separate front-hand and hind-foot constructions: small unwebbed forepaws with five unequal fingers, and elongated hind feet with five splayed toes, closed interdigital membranes, blunt nails, and a split second grooming claw. The webbing shares the hind-foot skin weights and is included in both detail levels. This distinction follows the [Smithsonian anatomy reference](https://nationalzoo.si.edu/animals/beaver) and [Vermont beaver fact sheet](https://dec.vermont.gov/sites/dec/files/wsm/wetlands/docs/Beaver%20FactSheet.pdf). `beaver-paws.png` and `beaver-paws-lod.png` provide close views of the two exported mesh versions.

Ten front-finger bones curl the hands during carrying, handling, gnawing and grooming. Digging alternates front-hand reach and pull, while the hind feet support the body. Swimming tucks the front hands and alternates broad hind-foot power strokes with angled recovery strokes. Walking lifts the longer hind feet higher during recovery and keeps them flat during contact. Run `tools/render_beaver_motion.py` in Blender background mode to generate MP4 previews of walking, swimming, gnawing and digging from the saved rig.

These scripts rebuild the sources as well as the exports. After manual art edits, export the edited Blender file directly instead of rebuilding it. Use GLB, selected model and armature, +Y up, sampled Actions, vertex colors, and no compression. For animals, embed the PNG base-color texture and UV0. Explicitly export the vertex-color layer named `Color` as COLOR_0; automatic material detection can otherwise export a white placeholder. Preserve bone names and action names. Export both the main mesh and the mesh ending in `_LOD`. All vertices require normalized weights with at most four influences. The runtime accepts translation, rotation, and scale animation channels with linear or step interpolation. `woodland_surface.py` builds the layered coat and brushwork atlas; the PNG and packed image in each Blender file are editable.

Use `cargo run -p game -- --art-capture art/source/game-renders` for the preferred review workflow. It renders every animal using the game renderer into PNG files, creates no window, and exits after capture. Blender review also runs without a UI: `blender --background --factory-startup --python tools/render_art.py -- beaver wolf deer rabbit bird` saves three-quarter, side, and walking frames from the actual source models.

`--art-review` remains available for manual inspection. Keys 1–5 focus the beaver, wolf, deer, rabbit, or bird; Space focuses the next animal; Home returns to the lineup; P toggles pause. Actual gameplay supplies movement, load attachments, wet materials, inherited proportions, and environmental effects.

Rapids use the simulation's depth and velocity, shader foam, and a bounded spray mesh. Their appearance is implemented in `water.wesl` and `rapids.rs`, rather than a fixed water animation asset.

`tree_stages.blend` adds seedling, young, and old models for every species, with three detail levels. Mature trees retain the original library. Growth changes both the model and its scale. Seasonal palettes, leaf loss, evergreen retention, and snow apply to every stage. Rebuild mature trees before rebuilding growth stages; the old trees derive from the mature export.

`grasses.blend` contains meadow tufts, meadow seedheads, dry tufts, sedges, reed canary grass, horsetail, and cattails, each with two detail levels. Meadow tufts populate the terrain detail batches; the four wetland species replace the corresponding resource models. The seedhead variant is available in the library and review scene. Keep material names beginning with `Grass` for green foliage and `Seedheads` for brown heads.

Vegetation movement runs in `foliage.wesl`, including the shadow pass. UV0 is required by the standard material pipeline; UV1 contains bend and flutter weights, assigned during mesh import. Roots stay anchored. Shared wind drives flexible stems, leaf flutter, rain drift, snow drift, and autumn leaf fall. Rain darkens vegetation and adds impact rings; seasonal snow compresses grasses and damps movement. Pausing the simulation freezes these animations. These are interactive weather effects, not baked Blender animation clips.

Use `cargo run -p game -- --vegetation-review` to inspect the growth-stage lineup and grasses. Keys 1–4 select spring, summer, autumn, and winter; W cycles wind strength; R toggles rain; Space pauses movement. Preview screenshots are in `source/vegetation-*.png`.
The images in `concepts/beaver/` record the five original style proposals. B was selected and guides the current animal assets; those concept illustrations remain reference targets rather than screenshots of the game models. Their exact image-generation prompts are in `concepts/beaver/prompts.json`.

Buildings retain the game's original mud, branch, and natural mound designs. Their construction, storage contents, foundations, and seasonal changes remain driven by the existing building generators.
