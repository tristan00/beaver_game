# Beaver model proposals

These images are visual targets produced with the built-in image generation tool, not screenshots or completed meshes. B, painterly woodland, was selected and now guides the animal assets in `art/source/` and the game. Exact prompts are in `prompts.json`.

| Proposal | Strengths | Tradeoffs | Production approach |
| --- | --- | --- | --- |
| A — Grounded naturalism | Believable anatomy, clear species identity, detailed fur without a toy finish | Fine hair detail disappears at the normal colony camera distance | Sculpt anatomical forms in Blender, retopologize, bake fur flow and roughness, add sparse silhouette tufts and a skinned rig |
| B — Painterly woodland | Warm colors and deliberate fur strokes suit the current trees; readable from above | Requires careful texture painting; deliberately less photographic | Blender sculpt and rig, hand-painted coat and tail textures, baked normals and a few mesh tufts |
| C — Sculpted fur planes | Strong silhouette and broad fur clumps remain visible when zoomed out; efficient distant detail levels | Can read as feathers or armor if clumps are too sharp | Sculpt layered clumps, bake smaller shapes onto the body, retain only larger tufts in geometry |
| D — Cinematic woodland | Expressive face and detailed coat make individual animals engaging in close-ups | Highest facial animation and groom workload; small-scale benefit may be limited | Facial shape keys, eyelid/jaw controls, richer fur cards, multiple groom detail levels |
| E — River naturalist | Convincing wet coat and restrained anatomy emphasize river life | Dark coat is harder to read at a distance; material lighting must avoid an oily appearance | Anatomical sculpt with clumped fur, wetness masks, dry/wet roughness and normal blending |

A is the strongest general direction for more believable animals. B is a close alternative if matching the woodland palette is the priority. E's wet-coat treatment could complement either A or B rather than requiring a separate model style. C is the most economical route to stronger zoomed-out fur definition. D puts the most production effort into close-up character appeal.

The implemented pass adds layered coat geometry, brushwork textures, and embedded texture import to all five species while preserving the existing runtime animation names. The reference's dense fine hair is interpreted through painted strokes and opaque mesh tufts suitable for the colony camera, rather than a full cinematic hair groom. Review the actual models in `--art-review`.
