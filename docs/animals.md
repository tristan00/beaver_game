# Regional animals

The species roster in `crates/world/src/fauna.rs` is shared by the simulation, renderer, and main-menu map descriptions. Beavers use the North American or Eurasian model according to the map. Runtime animals use the named species assets from `crates/game/assets/models/species/`, including their locomotion stride metadata.

| Map | Resident roster, including seasonal visitors |
| --- | --- |
| Flambeau | North American beaver, white-tailed deer, snowshoe hare, American robin, belted kingfisher, gray wolf |
| Penobscot | North American beaver, white-tailed deer, moose, snowshoe hare, belted kingfisher, Canada jay, eastern coyote |
| Ohe | Eurasian beaver, roe deer, red deer, European brown hare, white-throated dipper, grey wagtail, Eurasian lynx |
| Osterdalen | Eurasian beaver, moose, roe deer, mountain hare, white-throated dipper, common sandpiper, Eurasian lynx |

Wildlife starts in suitable habitat throughout the map. Subsequent visitors arrive at suitable map edges. Woodland animals prefer tree cover, moose prefer wooded wetlands, brown hares and robins prefer open areas, and river birds require shore or stream habitat. Population targets are intentionally small, and not every eligible species is guaranteed to appear when its habitat is absent.

Birds rest at night and return to dry ground after aquatic feeding. Hares and predators rest through the middle of the day. Short bird movements use ground locomotion; longer trips, water crossings, and escape use flight. Kingfishers alternate hovering and diving over open water. Dippers feed in shallow flowing water. Wagtails and sandpipers seek insects near water. Robins and Canada jays can also eat berries and exposed food. Fishing and insect feeding do not consume colony stocks. Natural prey is represented by habitat suitability, not separate simulated fish or invertebrate populations.

Browsers eat land plants and seedlings, with more twig browsing in winter. Moose can reach aquatic plants from adjacent walkable banks. Common sandpipers have a restricted spring-to-autumn visiting season. Grey wagtails and kingfishers leave for winter. Canada jays and dippers remain resident, but frozen water stops aquatic feeding.

Gray wolves can hunt deer, hares, and beavers exposed on land. Coyotes focus on hares. Lynx target roe deer and hares at close range, have a short pursuit window, and are limited to one visiting individual. Predators rest after a kill instead of immediately starting another hunt. Species names appear in selection panels and hover labels.

Save format is 29 because animal identities and natural feeding targets are now serialized explicitly. Format-28 saves are rejected with the existing version message rather than being interpreted as different species.

Regional and dietary references:

- [Wisconsin DNR: Turtle-Flambeau wildlife](https://dnr.wisconsin.gov/topic/lands/turtleflambeau/recreation/hunting)
- [Wisconsin Society for Ornithology: Flambeau birds](https://wsobirds.org/haunts/haunts-sawyer/1308-flambeau-river-state-forest)
- [Maine wildlife agency: eastern coyote](https://www1.maine.gov/ifw/fish-wildlife/wildlife/species-information/mammals/coyote.html)
- [National Park Service: Katahdin birds](https://www.nps.gov/kaww/planyourvisit/birding.htm)
- [Bavarian Forest: stream habitats](https://www.nationalpark-bayerischer-wald.bayern.de/forschung/projekte/doc/life_plus/d_projektbericht_life.pdf)
- [Bavarian Forest: mammal monitoring](https://www.nationalpark-bayerischer-wald.bayern.de/service/downloads/doc/berichte/bericht_huftiermonitoring_2023.pdf)
- [Norwegian bird atlas: white-throated dipper](https://www.birdlife.no/fuglekunnskap/fugleatlas/pdf/fossekall.pdf)
- [Common sandpiper: distribution and migration](https://snl.no/strandsnipe)

Automated coverage checks the four rosters, habitat-aware spawning, migration, night rest, aquatic-food availability, colony-food accounting, predator rest, save/load species identity, and the model/clip contract. `--art-capture DIRECTORY` now renders all 18 species in the game renderer. `--menu-capture DIRECTORY` captures each shipped map’s menu for layout review.

Validation: 32 focused model, behavior, and simulation checks passed single threaded with a five-second limit per test. In-engine captures covered all 18 models; all four menu layouts were inspected at 1280×720. A summer population check on the shipped terrain produced every eligible non-predator species, with one of the two target moose spawning in Penobscot’s available wetland habitat.
