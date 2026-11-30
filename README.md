# Beaver Colony

A beaver colony builder and river simulation. Dam streams, flood valleys into ponds, dig canals and locks, manage timber and food through the seasons, and keep your families safe from wolves.

## How to Play

Download the latest `beaver_colony-*-windows-x86_64.exe` from [Releases](https://github.com/tristan00/beaver_game/releases/latest) and double-click it to start playing.

---

## Game

Beaver-themed survival city builder focused on water management.

You are a beaver family that found its spot to start a colony. Water is your safety and your road. Plan out your dams and canals to build up an interconnected network of ponds and you will thrive.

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

![](docs/pictures/18-family-tree.png)

---

## Controls

| Action | Input |
| --- | --- |
| Select / Multi-select | `LMB` / `Shift+LMB` / Drag box |
| Order selected beavers (move, cut tree, gather food, work) | `RMB` (`Shift+RMB` queues) |
| Pan / Rotate / Zoom | `WASD` or Arrows / `Q E` or Middle-drag / Wheel |
| Place Dam / Canal / Dug pond / Lodge / Stick pile / Food cache | `Z` / `V` / `G` / `X` / `C` / `B` |
| Place Pebble heap / Seedbed / Field / Haul mound / Lookout / Raft landing | `N` / `F` / `T` / `H` / `O` / `P` |
| Confirm dam or canal line / Step back | `Enter` / `RMB` or `Esc` |
| Undo unfinished site | `Ctrl+Z` |
| Lenses (Water, Ecology, Elevation, Deposits, Paths, Rafts) / Peek Water | `F1`–`F6` / Hold `Alt` |
| Toggle tree canopies | `F8` |
| Colony / Ledger / Journal / Next free beaver | `Tab` / `L` / `J` / `I` |
| Pause / Speed | `Space` / `1` `2` `3` |
| Quick save / Quick load | `Ctrl+S` / `Ctrl+L` |
| Volume (Master / Effects / Ambience) / Mute | `- =` / `; '` / `, .` / `M` |

---

## Roles & Jobs

| Role | Max Slots | Workplace | What They Do |
| --- | --- | --- | --- |
| **Builder** | Unlimited | None | Builds structures, dams, canals, dug ponds, gates, and locks wherever work is active. |
| **Forager** | Unlimited | None | Gathers land food plants, water plants, and bark from felled trees. |
| **Feller** | Unlimited | None | Fells trees and gnaws logs and branches into sticks. |
| **Mud digger** | Unlimited | None | Digs mud from mud banks and river mud deposits (pauses when ground freezes). |
| **Mender** | Unlimited | None | Repairs worn buildings and dams, clears canal and dug pond silt, and applies refits, prioritizing critical repairs and nearby work. |
| **Hauler** | 1 per Haul mound | Haul mound | Moves goods between stores and balances store levels within a pond. |
| **Rafter** | 2 per Raft landing | Raft landing | Sails rafts to move and balance goods across connected docks and ponds (pauses when water freezes). |
| **Planter** | Unlimited | Seedbed | Gathers wild seedlings and plant slips to stock Seedbeds, plants chosen species in Fields, mixes mud into soil, and weeds and tends fields (pauses when ground freezes). |
| **Sentry** | 1 per Lookout | Lookout | Watches for wolves at extended range and slaps tail to warn nearby beavers. |
| **Pebbler** | 1 per Pebble heap | Pebble heap | Collects river pebbles for pebble-facing dams, dug ponds, and buildings (pauses when ground freezes). |

---

## Buildings & Waterworks

| Building | Footprint | Cost | Prerequisites | Storage / Capacity | Seats | Function |
| --- | --- | --- | --- | --- | --- | --- |
| **Dam** | Freeform line | 4 Sticks / step | None | — | Open (Builders) | Holds back water to form ponds and raise water levels; can be raised, widened, extended, pebble-faced, or fitted with gates and locks. |
| **Canal** | Freeform line | Digging labour | None | — | Open (Builders) | Cuts channels to route water or connect ponds for swimming and rafts; can be deepened, widened, extended, or fitted with gates and locks. |
| **Dug pond** | Freeform box | Digging labour | Pebble heap, Raft landing, Canal, 200 beavers | — | Open (Builders) | Excavates a canal-fed pond basin; can be pebble-lined to slow silting. |
| **Lodge** | 3×3 (water) | 18 Sticks, 8 Mud | None | 1 family (12 beavers) | — | Family home with a 100-cell work & order radius where beavers rest, shelter from bitter weather, and raise kits. |
| **Stick pile** | 3×3 (water) | 16 Sticks, 5 Mud | Lodge | 300 Sticks, 300 Mud | — | Stores sticks and mud gathered by fellers and mud diggers. |
| **Food cache** | 3×3 (water) | 14 Sticks, 4 Mud | Lodge | 300 Food | — | Stores food plants and bark for the pond. Spoilage pauses during freezes. |
| **Pebble heap** | 2×2 (water) | 12 Sticks, 3 Mud | Stick pile | 120 Pebbles | 1 Pebbler | Stores river pebbles and provides a Pebbler seat (bounded by the worker's lodge radius). |
| **Seedbed** | 3×3 (water) | 14 Sticks, 6 Mud | Lodge | 60 seed stock | Open (Planters) | Stores gathered seedlings and plant slips, unlocks Planters, and tends planting Fields within a 45-cell radius. |
| **Field** | Freeform box (4–80 cells) | None | Seedbed | — | Open (Planters) | Designates a plot within Seedbed range to plant, weed, enrich with mud, and tend a chosen tree or food plant species (boosted by moisture or adjacent irrigation), with configurable harvest timing. |
| **Haul mound** | 2×2 (water) | 10 Sticks, 3 Mud | Stick pile | — | 1 Hauler | Coordinates haulers to balance stores and fulfill fill orders within a pond. |
| **Lookout** | 2×2 (water) | 12 Sticks, 2 Mud | Lodge | — | 1 Sentry | Watch post where a Sentry spots wolves from far away and warns nearby beavers. |
| **Raft landing** | 3×3 (water) | 22 Sticks, 6 Mud | Haul mound | 120 each good, 2 Rafts | 2 Rafters | Launches log rafts so Rafters can carry bulk loads and balance goods across deep connected water and locks. |

### Waterworks Upgrades

| Upgrade | Built On | Cost | Prerequisites | Function |
| --- | --- | --- | --- | --- |
| **Gate** | Dam or Canal cell | 6 Sticks | Haul mound | Opens, shuts, or holds water at a target level. |
| **Lock** | Dam or Canal gate | 12 Sticks, 4 Mud | Raft landing | Twin-gate chamber that lets rafts pass between two different water levels. |

---

## Trees

Yields below are multipliers applied to base mature yield (`3.6` logs, `4.8` branches, `2.0` bark, `2.0` fell work).

| Tree | Type | Growth Speed | Logs / Branches / Bark | Fell Work | Flood Tolerance |
| --- | --- | --- | --- | --- | --- |
| **Aspen** | Deciduous | 1.00× | 1.00× / 1.00× / 2.00× | 0.80× | Up to 0.15 m |
| **Willow** | Deciduous | 1.00× | 0.35× / 1.50× / 1.75× | 0.50× | Wet-tolerant (up to 0.60 m) |
| **Birch** | Deciduous | 0.53× | 0.90× / 1.00× / 0.75× | 0.90× | Up to 0.20 m |
| **Alder** | Deciduous | 1.30× | 0.80× / 1.00× / 0.50× | 0.80× | Wet-tolerant (up to 0.50 m) |
| **Pine** | Evergreen | 0.40× | 1.35× / 0.75× / 0.00× | 1.20× | Up to 0.10 m |
| **Maple** | Deciduous | 0.20× | 1.20× / 1.00× / 1.00× | 1.30× | Up to 0.15 m |
| **Spruce** | Evergreen | 0.27× | 1.40× / 0.75× / 0.00× | 1.20× | Up to 0.15 m |
| **Beech** | Deciduous | 0.20× | 1.60× / 1.00× / 0.25× | 1.60× | Up to 0.10 m |

---

## Food Plants

### Land & Bank Plants

| Plant | Max Food | Regrow / Day | Winter Keep | Habitat |
| --- | --- | --- | --- | --- |
| **Sedge** | 6 | 0.40 | 25% | Shore (0.00–0.15 m) |
| **Reed canary grass** | 5 | 0.55 | 5% | Meadow (0.00–0.10 m) |
| **Meadowsweet** | 6 | 0.35 | 5% | Meadow (0.00–0.05 m) |
| **Joe-Pye weed** | 6 | 0.35 | 5% | Meadow (0.00–0.05 m) |
| **Wild raspberry** | 8 | 0.25 | 35% | Upland (dry land) |
| **Water horsetail** | 4 | 0.45 | 25% | Shore (0.00–0.30 m) |
| **Cattail** | 10 | 0.45 | 45% | Shore (0.00–0.50 m) |

### Water Plants

Water plants grow in ponds and slow shallows, and become inaccessible when water freezes over in winter.

| Plant | Water Depth | Max Food | Regrow / Day | Winter Keep |
| --- | --- | --- | --- | --- |
| **Arrowhead** | 0.05 – 0.50 m | 9 | 0.40 | 40% |
| **Yellow pond lily** | 0.25 – 2.50 m | 16 | 0.60 | 55% |
| **White water lily** | 0.20 – 2.00 m | 14 | 0.55 | 45% |
| **Pondweed** | 0.20 – 2.20 m | 9 | 0.90 | 15% |

---

## Animals

| Animal | Role | Max on Map | Diet / Target | Behavior & Colony Interaction |
| --- | --- | --- | --- | --- |
| **Beaver** | Colonist | Unlimited | Food plants, water plants, tree bark | Your colonists. Live in family lodges, swim fast in water, flee wolves to water, and work assigned roles. |
| **Rabbit** | Wildlife | 36 | Food plants, seedlings, ground food piles | Grazes near the valley edges, bolts from both beavers and wolves, and is hunted by wolves. |
| **Deer** | Wildlife | 15 | Food plants, seedlings | Grazes across the valley; unafraid of beavers, flees wolves, and is hunted by wolves. |
| **Bird** | Wildlife | 10 | Food plants, ground food piles | Roams and pecks at plants and dropped food; flies away from beavers and wolves. |
| **Wolf** | Predator | 3 | Beavers on land, rabbits, deer | Hunts on land and shallows (up to 0.15 m) and never enters deep water. Beavers spotted far from deep water are at risk; Sentries at Lookouts spot wolves early and warn nearby beavers. |
