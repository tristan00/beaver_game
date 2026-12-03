# Beaver anatomy study

These gray renders record an earlier body study. The finished, colored production model is now `../beaver.blend`, exported by `tools/build_beaver.py` and embedded in the game. The study's low head and large back dome diverged from the selected B concept; the current shared body generator has a raised, fuller head, stronger chest, and revised paws. The saved gray images predate that correction. This folder is development history, not a pending approval checkpoint.

`beaver-anatomy.blend` contains an editable quad control mesh with subdivision, one connected surface for the head, torso and all four limbs, separate primary tail and ear shapes, and simple eye and nose placement markers. The rig provides Idle, Walk and Run deformation studies. These are anatomy checks rather than the complete production animation set.

Real-animal references informed connectivity and limb placement. The selected painterly woodland concept remains the visual target for proportions and expression. Fur, individual digits, claws, incisors and facial surfaces are authored in the production builder. Regenerating this study uses the current shared geometry; it does not overwrite the production export.

Reference sources:

- [Smithsonian National Zoo: beaver anatomy](https://nationalzoo.si.edu/animals/beaver)
- [Missouri Department of Conservation: American beaver](https://mdc.mo.gov/discover-nature/field-guide/american-beaver)
- [Beaver Trust: beaver biology](https://beavertrust.org/beaver-basics/beaver-biology/)
- [Walking beaver photograph, Maria de Bruyn](https://mybeautifulworldblog.com/wp-content/uploads/2023/09/beaver-p3222522c2a9-maria-de-bruyn-res-sgd.jpg)

Generate and inspect without opening a window:

```powershell
& 'C:/Program Files/Blender Foundation/Blender 5.3/blender.exe' --background --factory-startup --python-exit-code 1 --python tools/review_beaver_anatomy.py
```

The output includes side, front, top, three-quarter, alert and walking PNGs, a GLB with subdivision applied, and `geometry-check.json`. The checks verify a closed, connected body and normalized source and exported skin weights. They do not certify artistic quality or a final match to the selected style.
