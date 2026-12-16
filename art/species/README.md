# Species model and animation library

This is the editable asset and animation library for the regional roster in `crates/world/src/fauna.rs`. The game currently embeds the two beaver GLBs. Its other 16 species use procedural meshes and animation; their exported GLBs here are production and review assets, not runtime dependencies. `crates/game/src/entities_render/species_assets.rs` is the authoritative embedded-model list.

`source/` contains editable Blender scenes and per-species animation metadata. Exports are in `crates/game/assets/models/species/`. `review/` contains rendered views, motion previews, and exported-asset validation results. `inputs/` preserves the exact four starting mammal scenes used for reproducible builds; their SHA-256 hashes appear in the species metadata.

Build with Blender 5.3:

```powershell
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/species/build.py
```

Pass species IDs after `--` for a selective rebuild. The complete roster is in `tools/species/catalog.py`. This is an asset production pipeline; rerunning it replaces generated scenes and exports. Preserve manual scene edits separately before rebuilding.

Each export contains a weighted main mesh, a reduced-detail mesh, named bones, vertex colors, UVs, and sampled linear animation channels. Mammal brushwork textures remain embedded. Bird markings use vertex colors. Assets use model-relative units inherited from the existing art library; sizes must be chosen by the integrating renderer.

Clip metadata records exact sampled duration, looping versus one-shot behavior, and distance per locomotion cycle. Use that distance to synchronize root translation and foot placement. Do not infer cycle duration from action names. Dead, Caught, SetDown, Slap, Takeoff, Land, and Dive are one-shot clips. Swim and Push are authored relative to a water surface rather than a floor.

Beavers include locomotion, swimming, pushing, gnawing, bucking, paw and mouth carrying, climbing, building, digging, handling, setting down, mending, watching, courting, grooming, and tail slapping. Other mammals have a smaller locomotion, feeding, rest, look, and death set, with attack, grooming, and howling where appropriate. Birds have articulated shoulder, forewing, and hand bones, flight transitions, preening, and species-specific actions such as diving and bobbing.

Validate an exported species with `python tools/species/validate.py SPECIES_ID`. Validation is single-threaded and should run under five seconds per species. It checks finite data, indices, normalized skin weights, required vertex attributes, exact timing, loop closure, and sampled ground contact. Rendering and visual review remain necessary: these checks do not prove anatomical accuracy or visual quality.

Render motion previews with the Blender command above using `tools/species/motion_review.py`. This needs the Python `imageio_ffmpeg` package. Existing previews can be regenerated for selected species using `-- SPECIES_ID`.

## Shared presentation standard

Species must remain recognizable from their silhouette at gameplay zoom. Use smooth body normals, restrained coat markings, and the shared matte dry-fur finish (`DRY_FUR`) for beavers and procedural wildlife. Wet beavers retain their darker, smoother material. Keep feet in contact with terrain and use the same physical ice surface for grounded animals.

Review the runtime result with `beaver_colony --art-capture DIRECTORY`; Blender previews alone do not establish how an asset appears in play. Compare the idle, locomotion, feeding, and rest poses under the same lighting and ground plane. The beavers retain more geometric and texture detail than procedural wildlife; material consistency does not imply equal anatomical detail.
