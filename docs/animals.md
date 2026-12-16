# Regional animals

The species roster in `crates/world/src/fauna.rs` is shared by the simulation, renderer, and main-menu map descriptions. Beavers use the North American or Eurasian model according to the map. The two beaver species use embedded GLB assets and authored locomotion stride metadata from `crates/game/assets/models/species/`. The other 16 species currently use procedural meshes and articulated animation in `entities_render/wildlife.rs` and `wolf.rs`. The exported GLBs for those species remain an asset production library; they are not the models shown during play.

| Map | Resident roster, including seasonal visitors |
| --- | --- |
| Flambeau | North American beaver, white-tailed deer, snowshoe hare, American robin, belted kingfisher, gray wolf |
| Penobscot | North American beaver, white-tailed deer, moose, snowshoe hare, belted kingfisher, Canada jay, eastern coyote |
| Ohe | Eurasian beaver, roe deer, red deer, European brown hare, white-throated dipper, grey wagtail, Eurasian lynx |
| Osterdalen | Eurasian beaver, moose, roe deer, mountain hare, white-throated dipper, common sandpiper, Eurasian lynx |

Wildlife starts in suitable habitat throughout the map. Subsequent visitors arrive at suitable map edges. Woodland animals prefer tree cover, moose prefer wooded wetlands, brown hares and robins prefer open areas, and river birds require shore or stream habitat. Population targets are intentionally small, and not every eligible species is guaranteed to appear when its habitat is absent.

Birds rest at night and return to dry ground after aquatic feeding. Hares and predators rest through the middle of the day. Short bird movements use ground locomotion; longer trips, water crossings, and escape use flight. Kingfishers alternate hovering and diving over open water. Dippers feed in shallow flowing water. Wagtails and sandpipers seek insects near water. Robins and Canada jays can also eat berries and exposed food. Fishing and insect feeding do not consume colony stocks. Natural prey is represented by habitat suitability, not separate simulated fish or invertebrate populations.

Browsers eat land plants and seedlings, with more twig browsing in winter. Moose can reach aquatic plants from adjacent walkable banks. Common sandpipers have a restricted spring-to-autumn visiting season. Grey wagtails and kingfishers leave for winter. Canada jays and dippers remain resident, but frozen water stops aquatic feeding.

Gray wolves prioritize exposed beavers and also hunt deer and hares. Coyotes prefer hares but can hunt exposed beavers. Lynx prefer roe deer and hares, but also hunt exposed beavers at close range. Prey lists, preference, population limits, detection and warning ranges, movement speeds, pursuit duration, rest duration, and roaming radius are defined in `crates/world/content/predators.toml`. All three use the same pursuit logic. These values tune gameplay; they are not measured ecological encounter rates. Predators rest after a kill instead of immediately starting another hunt. Species names appear in selection panels and hover labels.

Save format 35 preserves the runtime state required for deterministic continuation, including accumulated plant growth, courtship, predator memory, and navigation and waterworks caches. The loader accepts formats 28 through 36. Older saves are migrated; runtime state absent from an older file cannot be recovered retroactively. Format 36 also restores shared weather and clock state; older saves retain their physical season while gameplay adopts that weather. Current-format saves restore their existing state without rerunning migration repairs.

Exposed food is considered at 75% of food-search opportunities within 64 cells. Ordinary colony avoidance is capped at 32 cells and does not exclude exposed stores from this search. Animals must physically reach food to consume it. Protected food caches remain excluded. Birds with specialized aquatic diets continue using their natural food.

At 512 × 512 cells, non-predator population targets are 4 per deer species, 2 moose, 8 per hare species, and 5 per bird species. These targets scale with map area and suitable habitat; predator limits are 3 wolves, 2 coyotes, or 1 lynx according to the regional roster.

Regional and dietary references:

- [Washington Department of Fish and Wildlife: beaver predators](https://wdfw.wa.gov/species-habitats/species/castor-canadensis)
- [NatureScot review 86: Eurasian lynx ecology, including beaver prey](https://www.nature.scot/sites/default/files/2025-06/naturescot-review-86.pdf)
- [Wisconsin DNR: Turtle-Flambeau wildlife](https://dnr.wisconsin.gov/topic/lands/turtleflambeau/recreation/hunting)
- [Wisconsin Society for Ornithology: Flambeau birds](https://wsobirds.org/haunts/haunts-sawyer/1308-flambeau-river-state-forest)
- [Maine wildlife agency: eastern coyote](https://www1.maine.gov/ifw/fish-wildlife/wildlife/species-information/mammals/coyote.html)
- [National Park Service: Katahdin birds](https://www.nps.gov/kaww/planyourvisit/birding.htm)
- [Bavarian Forest: stream habitats](https://www.nationalpark-bayerischer-wald.bayern.de/forschung/projekte/doc/life_plus/d_projektbericht_life.pdf)
- [Bavarian Forest: mammal monitoring](https://www.nationalpark-bayerischer-wald.bayern.de/service/downloads/doc/berichte/bericht_huftiermonitoring_2023.pdf)
- [Norwegian bird atlas: white-throated dipper](https://www.birdlife.no/fuglekunnskap/fugleatlas/pdf/fossekall.pdf)
- [Common sandpiper: distribution and migration](https://snl.no/strandsnipe)

Automated coverage checks the four rosters, habitat-aware spawning, migration, night rest, aquatic-food availability, colony-food accounting, predator rest, save/load species identity, and the model/clip contract. `--art-capture DIRECTORY` now renders all 18 species in the game renderer. `--menu-capture DIRECTORY` captures each shipped map’s menu for layout review.


Run `python tools/check.py` for the current behavior suite. It compiles first, then runs each test serially with an external five-second deadline. CI and release both require this check.
