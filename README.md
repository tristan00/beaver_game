# Beaver Colony

A beaver colony builder and river simulation. Dam streams, flood valleys into ponds, dig canals and locks, manage timber and food through the seasons, and keep your families safe from predators.

[Game design principles](GAME_DESIGN.md)

## How to Play

Download the latest `beaver_colony-*-windows-x86_64.exe` from [Releases](https://github.com/tristan00/beaver_game/releases/latest) and double-click it to start playing.

---

## Game

Beaver-themed survival city builder focused on water management.

You are a beaver family that found its spot to start a colony. Water is your safety and your road. Plan out your dams and canals to build up an interconnected network of ponds and you will thrive.

### Earthworks

Builders can reshape ground, dig basins and raise banks from the start. A cut recovers mud and pebbles according to the layers beneath it. Builders can carry that material directly to nearby work. Haulers can take it to storage. Provide space for the recovered material or matching fill work before digging. Ground stockpiles accept both materials.

### Pond supplies and raft routes

The first pond forms automatically. Each occupied lodge extends its pond's reach. **Colony → Ponds → Show borders** shows which lodge is nearest. A tie goes to the lower pond ID. Beyond lodge reach, land is wilderness. Every cell of a canal, dam or excavation needs coverage for construction and upkeep. Changing the water changes capacity without merging communities.

Choose **Found a pond**, select a mated pair or two eligible adults, choose how much food to pack and click an explored shore. Dependent young travel with their parents. Food comes from a store in the first adult's pond. The household leaves its jobs and travels to the site, then collects sticks and mud and builds its own lodge. Check progress or choose **Recall** in the Ponds panel. Choose **Resettle** at an abandoned pond to reuse its identity and history.

The first household gives the pond its clan name. Build ordinary lodges to expand it. Where two ponds overlap, a building keeps its owner while that pond can reach it. Select a finished workplace to transfer it and its stored goods to another pond in range. Settle two ponds to unlock leadership objectives.

Open **Colony → Ponds → Supply policies**. Goods start on **Retain**. Set a timber pond to **Share** sticks above 40. At another pond, choose **Import** and a reserve of 12. Selecting an unfinished project adds its missing materials to the local target. If a stick pile still needs 16 sticks, the importing pond seeks 28 in total. When several ponds need sticks, **Serve first** gives one pond priority.

Finish a landing in each pond and keep a continuous deep channel between them. Haulers stage requested goods from local stores. A rafter at either landing collects cargo automatically. A closed gate, ice or shallow water releases uncollected allocations. Loaded boats wait for passage. Reopening the link resumes deliveries under the same policies. A supply policy carries no guarantee of delivery.

Open the **Trade ledger** to compare targets, staging, cargo aboard and receipts. Select a shipment to trace its route. **F6** shows water depth, routes and cargo direction.

The stock ledger and supply tooltips show usable stock. The tooltips also show inaccessible stock and goods carried in transit. A raft shipment belongs to the source pond until it reaches the destination landing.

Breeding and newcomer offers do not require stored food reserves. At most two newcomer offers arrive per year, provided housing is available. Offers remain pending until accepted or turned away; failed acceptance leaves the offer pending.

Gathering and direct felling orders require storage room. Failed resource targets are excluded for that worker's next retarget instead of being blocked colony-wide. Seedbeds serve an 80-cell circular radius.

### Specialist jobs and pond leadership

With manual management, you choose specialist jobs. Optional **Auto assign** fills idle jobs starting with the least-staffed eligible role. It leaves workers who already have jobs in place. Auto assign enabled before the first dam carries over to the first pond automatically.

After settling two ponds, choose a local objective. Leaders use spare workers to cover food, trade, reserve shortfalls, approved projects and repairs. A specialty directs remaining labour toward a good. Projects puts additional builders on the selected work. A lost supply line can send workers back to local gathering. Direct assignments and queues take precedence. Switching to manual management leaves current assignments in place.

Under **Change objective**, you can allow a leader to order local homes or stores. Each needs a valid site, materials and labour. Choose major works yourself and select one as the pond project.

Choose a resident adult as leader and another as successor. Give them the same work near one another to teach the successor the leader’s stronger skill. The successor takes over when the leader leaves or dies.

![](docs/pictures/01-founding-family.png)

![](docs/pictures/02-first-dam-preview.png)

![](docs/pictures/03-dew-portrait.png)

![](docs/pictures/04-felling-trees.png)

![](docs/pictures/05-ecology-view.png)

![](docs/pictures/06-autumn-winter.png)

![](docs/pictures/07-newcomer-plash.png)

![](docs/pictures/08-plant-a-field.png)

![](docs/pictures/09-winter-branches.png)

![](docs/pictures/10-water-depth-gates.png)

![](docs/pictures/11-canal-lock-raft.png)

![](docs/pictures/12-colony-ledger.png)

![](docs/pictures/13-valley-panorama.png)

![](docs/pictures/14-families-winter.png)

![](docs/pictures/15-pairing-genetics.png)

![](docs/pictures/16-beaver-profile.png)

![](docs/pictures/17-raft-network.png)

![](docs/pictures/18-paths-busy.png)

![](docs/pictures/19-family-tree.png)

---

## Controls

| Action | Input |
| --- | --- |
| Select / Multi-select | `LMB` / `Shift+LMB` / Drag box |
| Order selected beavers to move, cut trees, gather food, or work | `RMB`, or `Shift+RMB` to queue |
| Pan / Rotate / Zoom | `WASD`, Arrows, or screen edge / `Q E` or Middle-drag / Wheel |
| Place Dam / Canal / Dug pond | `Z` / `V` / `G` |
| Hill / Reshape | `Y` / `R` |
| Place Lodge / Seedbed / Field / Lookout | `X` / `F` / `T` / `O` |
| Place Stick pile / Food cache / Pebble heap | `C` / `B` / `N` |
| Mark a free Ground stockpile | `U` |
| Place Haul mound / Raft landing | `H` / `P` |
| Confirm dam or canal line / Step back | `Enter` / `RMB` or `Esc` |
| Undo unfinished site | `Ctrl+Z` |
| Map lenses: Water, Ecology, Elevation, Deposits, Paths, Rafts / Peek Water | `F1`–`F6` / Hold `Alt` |
| Toggle tree canopies | `F8` |
| Colony / Ledger / Journal / Next free beaver | `Tab` / `L` / `J` / `I` |
| Pause / Speed | `Space` / `1` `2` `3` |
| Quick save / Quick load | `Ctrl+S` / `Ctrl+L` |
| Master / Effects / Ambience volume / Mute | `- =` / `; '` / `, .` / `M` |
| Record video / Screenshot | `F11` / `F12` |

---

## Roles & Jobs

| Role | Max Slots | Workplace | What They Do |
| --- | --- | --- | --- |
| **Builder** | Unlimited | None | Builds structures, dams, canals, dug ponds, gates, and locks wherever work is active. |
| **Forager** | Unlimited | None | Gathers land food plants, water plants, and bark from felled trees. |
| **Feller** | Unlimited | None | Fells trees and gnaws logs and branches into sticks. |
| **Mud digger** | Unlimited | None | Digs mud from mud banks and river mud deposits; pauses when ground freezes. |
| **Mender** | Unlimited | None | Repairs worn buildings and dams, clears canal and pond silt, and applies refits, prioritizing critical repairs and nearby work. |
| **Planter** | Unlimited once a Seedbed is built | None | Gathers wild slips and seeds into Seedbeds, mixes mud into soil, plants chosen species in Fields, and weeds and tends them. |
| **Hauler** | 1 per Haul mound | Haul mound | Moves goods between stores and balances store levels within a pond. |
| **Rafter** | 1 per Raft landing | Raft landing | Sails log rafts to supply shortages across established routes, canals, and locks. |
| **Sentry** | 1 per Lookout | Lookout | Watches for predators at extended range and slaps tail to warn nearby beavers. |
| **Pebbler** | 1 per Pebble heap | Pebble heap | Collects river pebbles for pebble-facing dams, dug ponds, and buildings; pauses when ground freezes. |

---

## Buildings & Waterworks

| Building | Footprint | Cost | Prerequisites | Storage / Capacity | Seats | Function |
| --- | --- | --- | --- | --- | --- | --- |
| **Dam** | Freeform line | 4 Sticks / step | None | — | Open to Builders | Holds back water to form ponds and raise water levels; can be raised, widened, extended, pebble-faced, or fitted with gates and locks. |
| **Canal** | Freeform line | Digging labour | Finished dam, lodge and storage (a ground stockpile counts) | — | Open to Builders | Cuts channels to route water or connect ponds for swimming and rafts; can be deepened, widened, extended, or fitted with gates and locks. |
| **Earthworks hill** | Box, 9–400 cells | Labour and mud | — | — | Open to Builders | Raises a bank or causeway. |
| **Reshape pond** | Box, 9–400 cells | Digging labour | — | — | Open to Builders | Cuts a shallow floor, including on wet land. |
| **Dug pond** | Box, 25–400 cells | Digging labour | — | — | Open to Builders | Excavates a canal-fed pond basin; can be pebble-lined to slow silting. |
| **Lodge** | 3×3 on water | 18 Sticks, 8 Mud | None | 1 family, up to 12 beavers | — | Family home with a 100-cell work and order radius where beavers rest, shelter from cold, and raise kits; can be pebble-faced or reinforced. |
| **Ground stockpile** | 3×3 on dry land | Free, instant | None | 25 of each good | — | Mark this square before gathering. Beavers bring resources here and builders take supplies from it. Food rots quickly and wildlife can eat it; sticks weather and mud dries out. Protected stores take priority once built, and haulers move exposed stocks into them. |
| **Stick pile** | 3×3 on water | 16 Sticks, 5 Mud | Lodge | 300 Sticks, 300 Mud | — | Stores sticks and mud gathered by fellers and mud diggers; can be pebble-faced or reinforced. |
| **Food cache** | 3×3 on water | 14 Sticks, 4 Mud | Lodge | 300 Food | — | Stores food plants and bark for the colony; spoilage pauses during freezes; can be pebble-faced or reinforced. |
| **Pebble heap** | 2×2 on water | 12 Sticks, 3 Mud | Stick pile | 120 Pebbles | 1 Pebbler | Stores river pebbles and provides a Pebbler seat. |
| **Seedbed** | 3×3 on water | 14 Sticks, 6 Mud | Lodge | 60 Seeds | — | Stores seeds and slips for Fields and enables Planters in the pond. |
| **Field** | Freeform box, 4–80 cells | Planting labour | Seedbed | — | Open to Planters | Designates a plot for growing and tending a chosen tree or food-plant species where local water, soil, and climate support growth. Mud mixed into the soil and regular tending improve growth on suitable cells. |
| **Haul mound** | 2×2 on water | 10 Sticks, 3 Mud | Stick pile | — | 1 Hauler | Coordinates haulers to move and balance goods between stores within a pond. |
| **Lookout** | 2×2 on water | 12 Sticks, 2 Mud | Lodge | — | 1 Sentry | Watch post where a Sentry spots predators from far away and warns nearby beavers. |
| **Raft landing** | 3×3 on water | 84 Sticks, 42 Mud | Haul mound | 120 of each good, 1 Raft | 1 Rafter | Launches a log raft so a Rafter can carry bulk loads across deep connected water and locks. |

### Waterworks Upgrades

| Upgrade | Built On | Cost | Prerequisites | Function |
| --- | --- | --- | --- | --- |
| **Gate** | Dam or Canal cell | 6 Sticks | Haul mound | Opens, shuts, or holds water at a target level. |
| **Lock** | Dam or Canal cell | 12 Sticks, 4 Mud | Raft landing | Twin-gate chamber that lets rafts pass between two different water levels. |

---

## Trees

Yields below are multipliers applied to the base mature yield of `3.6` logs, `4.8` branches, `2.0` bark, and `2.0` fell work.

| Tree | Type | Growth Speed | Logs / Branches / Bark | Fell Work | Flood Tolerance |
| --- | --- | --- | --- | --- | --- |
| **Aspen** | Deciduous | 1.00× | 1.00× / 1.00× / 2.00× | 0.80× | Up to 0.15 m |
| **Willow** | Deciduous | 1.00× | 0.35× / 1.50× / 1.75× | 0.50× | Wet-tolerant, up to 0.60 m |
| **Birch** | Deciduous | 0.53× | 0.90× / 1.00× / 0.75× | 0.90× | Up to 0.20 m |
| **Alder** | Deciduous | 1.30× | 0.80× / 1.00× / 0.50× | 0.80× | Wet-tolerant, up to 0.50 m |
| **Pine** | Evergreen | 0.40× | 1.35× / 0.75× / 0.00× | 1.20× | Up to 0.10 m |
| **Maple** | Deciduous | 0.20× | 1.20× / 1.00× / 1.00× | 1.30× | Up to 0.15 m |
| **Spruce** | Evergreen | 0.27× | 1.40× / 0.75× / 0.00× | 1.20× | Up to 0.15 m |
| **Beech** | Deciduous | 0.20× | 1.60× / 1.00× / 0.25× | 1.60× | Up to 0.10 m |

---

## Food Plants

### Land & Shore Plants

| Plant | Max Food | Regrow / Day | Winter Keep | Habitat |
| --- | --- | --- | --- | --- |
| **Sedge** | 6 | 0.40 | 25% | Shore, 0.00–0.15 m |
| **Reed canary grass** | 5 | 0.55 | 5% | Meadow, 0.00–0.10 m |
| **Meadowsweet** | 6 | 0.35 | 5% | Meadow, 0.00–0.05 m |
| **Joe-Pye weed** | 6 | 0.35 | 5% | Meadow, 0.00–0.05 m |
| **Wild raspberry** | 8 | 0.25 | 35% | Upland, dry land |
| **Water horsetail** | 4 | 0.45 | 25% | Shore, 0.00–0.30 m |
| **Cattail** | 10 | 0.45 | 45% | Shore, 0.00–0.50 m |

### Water Plants

Water plants grow in ponds and slow shallows, and become inaccessible when water freezes over in winter.

| Plant | Water Depth | Max Food | Regrow / Day | Winter Keep |
| --- | --- | --- | --- | --- |
| **Arrowhead** | 0.05–0.50 m | 9 | 0.40 | 40% |
| **Yellow pond lily** | 0.25–2.50 m | 16 | 0.60 | 55% |
| **White water lily** | 0.20–2.00 m | 14 | 0.55 | 45% |
| **Pondweed** | 0.20–2.20 m | 9 | 0.90 | 15% |

---

## Animals

The four maps have regional rosters totaling 18 species. See [Regional animals](docs/animals.md) for habitats, seasonal visitors, save compatibility, and the distinction between runtime models and the asset library.

| Animal group | Target on a 512 × 512 map | Colony interaction |
| --- | --- | --- |
| Beavers | Colony population | Families, work, swimming, and shelter. |
| Deer / moose | 4 per deer species / 2 moose | Browse plants and seedlings; can eat exposed food. |
| Hares | 8 per species | Browse plants and seedlings, raid exposed food, and flee nearby beavers and predators. |
| Birds | 5 per species | Species-specific feeding; robins and Canada jays can raid exposed food. |
| Gray wolf | Limit 3 | Prefers exposed beavers; also hunts deer and hares. |
| Eastern coyote | Limit 2 | Prefers hares; also hunts exposed beavers. |
| Eurasian lynx | Limit 1 | Prefers roe deer and hares; short, close-range pursuits can also target exposed beavers. |

Wildlife targets scale with map area and available habitat. Only the regional predator species visits a map. Water refuges and staffed lookouts protect exposed workers. Predator profiles are data in `crates/world/content/predators.toml`.

Beavers can explore farther than they can spot a predator. Before a warning, a beaver can spot a lynx at 6 cells, a coyote at 18 and a wolf at 22, adjusted by sight traits. A staffed lookout has a base range of 45 cells. Once spotted, each predator's hunting range determines where beavers flee and avoid work. Paths from refuge and exposed stores use an extra four cells of clearance.

Below 15% food, continuous starvation costs an adult 4% of maximum health per day and a kit 6%. These losses start when the individual gets hungry enough, which can be several days after the pond runs out of accessible food.

### Diagnostic logs

Gameplay writes JSONL event logs automatically in `logs` beside the saves directory (`%LOCALAPPDATA%\Beaver Colony\logs` on Windows). Each session starts with a full state snapshot. Records contain a sequence number, UTC Unix timestamp in milliseconds, simulation tick, precise game day, and game calendar date.

Beaver records identify names and IDs, pond and family, role, assignment, task and target, cargo and ownership, waiting reason, rest state, health, and travel. Trips record starts and ends; movement records retain the cells traversed. Role, task, cargo, target, and waiting changes are recorded after every simulation step, not just when the UI refreshes. Player commands and their results are recorded even while paused.

Building records include construction and upgrade materials/progress, pause and operational status, repair blockers, stores, staffing, gates, dam-cell integrity and height, and canal status. Building numeric changes are compared at two-decimal precision; each new game day writes full snapshots including needs, work progress, and pond resource availability. Removal records retain the previous entity state and any recorded cause of death.

Files roll at 64 MiB and the latest eight files are retained. Buffers flush every real second, after commands, and at orderly shutdown. Logging failures appear in-game. Logging starts with this build; it cannot reconstruct actions that happened before logging was enabled.

Pending facing or reinforcement upgrades no longer prevent routine repair. Repairs leave the upgrade queued and preserve its delivered materials and progress.

## Headless inspection

Build `beaver_headless` with `cargo build -p sim --bin beaver_headless --locked` to control the simulation through newline-delimited JSON without a window or desktop input. It supports ordinary gameplay commands, bounded stepping, state inspection, save/load, and diagnostics.

For offscreen gameplay and HUD images, build the game and run `beaver_colony --scene-capture DIRECTORY --load FILE`. See [the headless API guide](docs/headless-api.md) for requests, examples, limits, and capture options.

## Showcase playtesting

Run `beaver_colony --showcase "C:\Videos\colony.mp4"` with FFmpeg on PATH or set `FFMPEG` to the encoder executable. Choose a fresh absolute MP4 path outside the repository. The game records its own window until five game years elapse or the colony collapses. It writes timing and the stop reason to the adjacent JSON file.

For a local Windows build with Python’s `imageio_ffmpeg` package, use PowerShell from the repository root.

```powershell
$env:FFMPEG = python -B -c "import imageio_ffmpeg; print(imageio_ffmpeg.get_ffmpeg_exe())"
.\target\debug\beaver_colony.exe --showcase "$HOME\Videos\colony-$(Get-Date -Format yyyyMMdd-HHmmss).mp4"
```

The pilot gives unfamiliar actions extra priority when conditions allow. It alternates experiments with staffing and growth. A menu choice must still be available when the pilot tries it. It checks the result of an experiment on the next decision and waits longer after each failed attempt. A confirmed order counts as trying the control. Construction, settlement and delivery can still fail later.

| Player information | Possible response |
|---|---|
| Calendar, alerts, work board and local stores | Secure food, staff a missing role, repair a site or send an idle adult to work |
| Households, vacancies, capacity, skill and expedition choices | Build a lodge, pair adults, move a family, found a pond or choose a successor |
| Pond projects, stock targets, cargo and reachable landings | Reserve goods, share surplus, request imports, crew a landing or specialize a pond |
| Explored terrain, build previews and field picker | Place a site, drag a field or earthwork, set harvest timing or improve a waterway |
| Trade and works records, job changes and family alerts | Follow a beaver, inspect a ledger, trace a route or review the relevant map lens |

The showcase policy lives in `crates/game/src/player/pilot.rs` and `variety.rs`. `view.rs` reads the information used by those decisions. `crates/game/src/player.rs` handles HUD actions, camera movement and pointer input. The recorder is separate in `crates/game/src/recording.rs`.

## Behavior checks

Run `python tools/check.py` from the repository root. It builds all workspace test targets, then runs tests individually and serially with a five-second limit per test. CI, the GitHub release workflow, and `tools/release.ps1` require this gate before distributing a build. Local release records also record that behavior tests passed.
