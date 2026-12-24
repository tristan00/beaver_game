# Headless control API

Build with `cargo build -p sim --bin beaver_headless --locked`. Run `target/debug/beaver_headless.exe` on Windows, or `target/debug/beaver_headless` elsewhere. This executable uses the same simulation step and command handlers as the game and creates no window, audio device, network listener, or desktop input.

Send one JSON object per line on standard input. Read one JSON response per line from standard output. Responses contain `ok`, `elapsed_ms`, and either `data` or `error`. Requests execute sequentially. Closing standard input exits the process. Invalid JSON and rejected requests return errors and leave the session available for further requests.

| Operation | Request | Result |
| --- | --- | --- |
| Map catalog | `{"op":"maps"}` | Shipped map metadata |
| New game | `{"op":"new","map":"ohe_four_forks"}` | Initial summary |
| Load | `{"op":"load","path":"scenario.sav"}` | Loaded summary |
| Save | `{"op":"save","path":"scenario.sav"}` | Save header |
| Summary | `{"op":"status"}` | Time, population, stock and counts |
| Inspect | `{"op":"inspect"}` | Beavers, jobs, buildings, events, society, ledger, fleet and fields |
| Observation | `{"op":"observe"}` | HUD problems, individual needs, health, stock and ecology |
| Environment | `{"op":"environment","points":[[208,244]]}` | Physical and gameplay weather/ice, elevations, water volumes and cumulative fluxes |
| Profile | `{"op":"profile","steps":960,"budget_ms":2000}` | Advances normal simulation with one flow-solver thread, returning per-tick phase and environmental CPU timings, elapsed physical clocks, substeps, and active-tile capacity; restores the original thread setting |
| Ecology | `{"op":"ecology"}` | Predator visits, kills, pursuit states, visibility, wildlife feeding targets and proximity |
| Transport | `{"op":"transport"}` | Landing access and staffing, working/potential routes, recent cargo flows, stores and field/seed counts |
| Earthwork preview | `{"op":"plan_area","kind":"Reshape","area":{"min":[201,244],"max":[203,246]}}` | Normal unlock/placement checks, cut/fill plan and estimated labor |
| Canal preview | `{"op":"plan_canal","cells":[[208,247],[209,247],[210,247]]}` | Normal canal plan, errors and estimated labor |
| Field candidates | `{"op":"field_sites","seedbed":11,"species":{"Plant":"Horsetail"},"near":[204,240],"radius":12}` | Legal field cells with ideal/workable suitability; does not plant |
| Map area | `{"op":"area","min":[200,230],"max":[220,250]}` | Terrain, water, ice, navigation surface, boulders, building blockers and resources |
| Placement candidates | `{"op":"sites","kind":"Stockpile","near":[212,242],"radius":12}` | Legal positions, nearest first |
| Gameplay command | `{"op":"command","command":{"SetAutoAssign":{"pond":0,"on":true}}}` | Updated summary or gameplay error |
| Advance | `{"op":"step","steps":96,"budget_ms":1000,"sample_every":12}` | Completed and remaining steps, summary, events and periodic observations |
| Basic invariants | `{"op":"validate"}` | Finite terrain, nonnegative water/stock, valid needs and agent bounds |

`command` accepts the existing `sim::Command` JSON representation from `crates/rules/src/command.rs`. Content IDs use their TOML keys, such as `Stockpile`, `Food`, and `Builder`. Entity IDs are integers from `inspect`. Placement and work commands retain ordinary resource, progression, and accessibility rules. There is no free construction or resource injection.

Canal planning and placement require a finished dam, lodge and store. The starting ground stockpile qualifies. All excavation shapes use the same work per 0.25 m visit for construction and upkeep. The preview is labour time and excludes travel and material deliveries.

Found a pond with a mated pair or two eligible adults. Use the top-left cell of a lodge footprint at an explored shore. Food is set aside in one store in the first adult's pond at departure order. The household collects it there before travelling. Set `restore` to an abandoned pond ID to resettle it. Inspect shows the founding lodge and founder. Transport lists expeditions by lodge ID.

```json
{"op":"command","command":{"FoundPond":{"a":1,"b":2,"pos":[205,226],"food":4,"restore":null}}}
{"op":"command","command":{"RecallExpedition":{"lodge":17}}}
{"op":"command","command":{"TransferBuilding":{"building":8,"pond":17}}}
```

Each settled pond can retain goods, share surplus above a reserve, or seek imports up to a reserve. Set a preferred destination only for Share. A selected local project adds its missing materials to the target. Clear the project or the successor with null. Housing and storage permissions apply when the pond has a management objective.

```json
{"op":"command","command":{"SetSupply":{"pond":1,"good":"Food","policy":{"mode":"Share","reserve":25,"priority":8}}}}
{"op":"command","command":{"SetSupply":{"pond":8,"good":"Food","policy":{"mode":"Import","reserve":15,"priority":null}}}}
{"op":"command","command":{"SetPondProject":{"pond":8,"building":20}}}
{"op":"command","command":{"SetRoutine":{"pond":8,"housing":true,"storage":false}}}
{"op":"command","command":{"SetSuccessor":{"pond":8,"beaver":24}}}
```

Pond inspection includes orders, leadership history, lesson days, cumulative deliveries and the current project. Transport inspection lists allocations in `shipments`. Each allocation gives landing IDs, the good, amount allocated, amount ready to load and priority. Cargo already aboard is separate. Only unloading changes pond ownership.

Format 40 adds pond orders to the founding lodges, history and active journeys stored in format 39. Older saves start with local retention and no routine construction permissions. Loading formats 37 and 38 replaces drawn borders with occupied lodge reach and discards preparation orders.

For example, after finding a legal stockpile position:

```json
{"op":"command","command":{"PlaceSite":{"kind":"Stockpile","pos":[210,240]}}}
{"op":"command","command":{"Assign":{"who":[2],"to":{"Build":null},"queue":false}}}
```

Each simulation step is `1/96` of a day. `step` stops on colony collapse or its wall-clock budget, returning actual progress. The budget defaults to 1000 ms and must be between 1 and 4000 ms. It is checked between steps, so a single slow simulation step may exceed it; use an external process timeout for a strict deadline. At most 1,000,000 steps can be requested at once. Area requests are limited to 4096 cells; placement searches to radius 32.

`sample_every` defaults to zero, which disables sampling. Positive values sample at absolute simulation-step multiples, including across separate requests. A value of 12 samples eight times per day; 96 samples once per day. Samples include the actual HUD problem generator, not reconstructed warning heuristics. Events cover the completed portion of each request. Fleet flow history is bounded by the game; archive regular `transport` responses for long-term delivery totals. Some routes disappear seasonally, and `routes` requires an operational, staffed link; use `potential` and landing details to diagnose missing links.

For environmental baselines only, `"stop_on_collapse":false` continues the real simulation after the colony has failed. Label such runs explicitly; they are not evidence of viable colony play. Environment requests accept at most 128 in-bounds points. `render_base_m` follows the rendered surface: terrain plus dam height, liquid depth, and physical ice thickness. `floating_ice_head_m` is the water-equivalent head and `floating_ice_top_m` is the floating upper surface. Gameplay ice thickness is synchronized from the physical inventory. Low conservation residuals do not establish physical accuracy: inspect where exports are booked and whether process clocks agree.

Controlled engine experiments are available through `cargo build -p sim --example environment_probe --example wildlife_probe --locked`. Run `environment_probe ice` or `environment_probe snow` for sealed-basin ice and snowmelt diagnostics. Run `wildlife_probe predators SEED` for six forced predator/refuge combinations at one seed, or `wildlife_probe theft` for adjacent exposed/protected food-store controls. These experiments construct explicit diagnostic conditions and are separate from ordinary command-driven campaigns. Each produces JSON lines. Run each seed separately under the five-second external test deadline.

`validate` reports the physics engine's water and sediment conservation errors alongside basic invariant checks. Its `valid` flag covers the basic invariants only. The process runs synchronously without the desktop's prediction, snapshot delivery, diagnostic logging, or renderer. Measure those paths separately. Use only trusted local command inputs and save files. Saves write to the explicit supplied path; use a separate audit directory to preserve player saves.

For offscreen gameplay and HUD captures, build the game and run `beaver_colony --scene-capture DIRECTORY --load scenario.sav`, or replace `--load` with `--map ID`. This renders close, overview, water, colony-work, and stock-ledger views at 1280 by 720 using the game's rendering and HUD systems. It disables the native window/input loop and audio output, freezes the simulation, and does not autosave. It requires a working graphics adapter and exits when all five PNGs have been written. Existing `--art-capture`, `--work-capture`, and `--menu-capture` modes also render offscreen.

Run tests single-threaded with an external five-second deadline, as required by `AGENTS.md`. Build test executables separately with `cargo test -p sim --bin beaver_headless --no-run --locked` before executing the reported test binary with `--test-threads=1`.

`cargo build -p sim --example continuation_probe --locked` builds a save-continuation diagnostic. `continuation_probe [SAVE] [TICKS]` compares uninterrupted and reloaded worlds at several checkpoints. It compares simulation state, excluding renderer-only grid identities and dirty revisions. Compile separately and apply an external five-second deadline when running it.

The workspace-wide gate is `python tools/check.py`; it discovers every compiled test target and applies the required deadline to each individual test.

For environmental profiling, build `cargo build -p sim --bin beaver_headless --example environment_audit --release --locked`. `profile` accepts 1–100000 steps and a 1–4000 ms budget. Timed phases exclude JSON construction and response serialization, which are included in request wall time. Environmental timers exclude publication, navigation, and other gameplay work. Active-cell counts include tile padding. Profiling advances the colony even after collapse; it is a diagnostic operation, not an observation-only query.

`environment_audit CASE SIZE HYD_SECONDS PARTS [WEATHER_SECONDS]` runs synthetic `pulse`, `gate`, `infiltration`, `rain`, `snow`, `erosion`, or `ice_head` controls. The default elapsed weather interval is 43800 seconds; the hydraulic budget and elapsed weather time are divided equally among `PARTS`. `hyd_seconds` is the requested budget; `actual_hyd_seconds` reports integrated flow time and can be smaller after the solver settles. `weather MAP` compares gameplay and physics weather consumers across one year, `copy SAVE` measures snapshot costs, and `dam_displacement` checks water accounting in an enclosed construction cell. These cases are diagnostic setups, not player campaigns. Compile separately and run each invocation single-threaded with an external five-second deadline.

The shared atmosphere uses a 365-day physical year mapped to the 360-day game calendar (87600 physical seconds per game day). `environment` separates `game_clock_seconds`, processed `climate_seconds`, `pending_weather_seconds`, and actual `physics_seconds`. `weather_at_game_time` allows comparisons at identical timestamps; `physical_weather` samples the last completed climate update. Flow is still limited to short hydraulic intervals; the diagnostic clocks expose that remaining imbalance. `applied_inflow_multiplier` replaces the obsolete product of two independent hydrographs.

Save format 36 binds gameplay weather to the saved physical calendar and clears legacy forcing caches, while preserving its season, water, snow, ice and terrain inventory. New games start on physical day 90. Existing saves keep their physical weather sequence; gameplay weather and cold exposure now follow it. New-format continuation preserves the shared calendar and pending update phase. The fixed-stage and gate ice tests distinguish pressure head from liquid flow space; gate geometry never counts ice as available liquid.

Inactive rain, evaporation, ice-rate, open-edge and roughness entries in the old `WaterConfig` are private compatibility storage, preserving the binary save layout. Atmospheric forcing and material properties are authoritative. The remaining `seepage` setting belongs to the dam preview's rough fill-time estimate; it does not calibrate the groundwater solver. Fill-time estimates remain approximate until the hydraulic-timescale work is complete.

`liquid_depth_m` excludes ice. `floating_ice_head_m` adds the water-equivalent weight of floating ice (0.917 times its thickness); `floating_ice_top_m` includes the full ice thickness. Flow-driving pressure and available liquid aperture are different quantities. Navigation still checks liquid depth and its separate ice-walkability rule. Grounded ice without liquid does not contribute a floating load in this simplified model.

Build `cargo build -p env --example routing_reference --release --locked` for controlled surface-water references. Run `routing_reference CASE SIZE DURATION_SECONDS MAX_STEP_SECONDS [CELL_METRES]` with `pulse`, `gate`, `closed_gate`, `basin`, `channel`, `ice` or `reservoir`. `basin_line` uses two identical rows for an efficient planar-wave reference; divide its inventories by the strip width (two cell widths) when comparing different resolutions. It reports actual integrated time, volume, inflow/outflow, the right-half inventory, depths and elapsed wall time. Each invocation must have an external five-second deadline. Halve `MAX_STEP_SECONDS` to assess temporal convergence. To refine the mesh while preserving domain size, double `SIZE` and halve `CELL_METRES`; the fixtures retain the physical gate and channel widths.

Momentum smoothing now scales with the fraction of a CFL step actually taken. A shortened step no longer applies a full step's smoothing. The full-CFL coefficient is unchanged. The surface-water driver still uses the existing short hydraulic budget: the investigated implicit replacement did not pass accuracy and large-grid performance gates and is not part of the game build.

## Settlement history and earthworks

Area and canal plans report materials.mud and materials.pebbles recovered and materials.fill required. These are estimates based on current strata. Inspect lists history per pond with the founding day, restorations, construction visits by family and inter-pond food delivered by raft.
