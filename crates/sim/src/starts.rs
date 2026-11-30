include!(concat!(env!("OUT_DIR"), "/starts_constants.rs"));
use crate::water::Cell;
use crate::SimState;

const MAP_STARTS: [(&str, Cell); 11] = [
    ("algonquin", (198, 192)),
    ("voyageurs", (96, 203)),
    ("bavarian", (360, 52)),
    ("telemark", (155, 389)),
    ("voyageurs_forks", (244, 424)),
    ("adirondacks_fork", (84, 384)),
    ("adirondacks_huntington", (168, 332)),
    ("agder_tarn", (128, 428)),
    ("voyageurs_twin", (54, 291)),
    ("algonquin_mizzy", (212, 208)),
    ("bavarian_lusen", (108, 353)),
];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum StartError {
    NoSite,
    Build(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::NoSite => write!(f, "no founding site beside the river"),
            StartError::Build(m) => write!(f, "could not build the start: {m}"),
        }
    }
}
impl std::error::Error for StartError {}

pub(crate) fn dist2(a: Cell, b: Cell) -> usize {
    a.0.abs_diff(b.0).pow(2) + a.1.abs_diff(b.1).pow(2)
}

fn settle_water(sim: &mut SimState) {
    sim.water.refresh(&sim.height);
    sim.water.time_days = 0.0;
    sim.water.reset_books();
}

fn cells_by_distance(sim: &SimState, from: Cell, r: usize) -> Vec<Cell> {
    let size = sim.world.size;
    let mut cells: Vec<Cell> = (from.1.saturating_sub(r)..=(from.1 + r).min(size - 1))
        .flat_map(|y| (from.0.saturating_sub(r)..=(from.0 + r).min(size - 1)).map(move |x| (x, y)))
        .filter(|&c| dist2(c, from) <= r * r)
        .collect();
    cells.sort_by_key(|&c| (dist2(c, from), c.1, c.0));
    cells
}

fn fallback_camp(sim: &SimState) -> Option<Cell> {
    let n = sim.world.size;
    let mid = (n / 2, n / 2);
    let mut best: Option<(usize, Cell)> = None;
    for y in (4..n.saturating_sub(4)).step_by(2) {
        for x in (4..n.saturating_sub(4)).step_by(2) {
            let c = (x, y);
            if crate::resources::is_bank(&sim.world, c) && crate::site::can_settle(sim, c).is_ok() {
                let d = dist2(c, mid);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, c));
                }
            }
        }
    }
    best.map(|(_, c)| c)
}

fn swim_cells(sim: &SimState, landing: Cell, n: usize) -> Vec<Cell> {
    use crate::nav::Goal;
    let size = sim.world.size;
    let mut nav = sim.nav.clone();
    nav.rebuild(sim);
    let who = sim.colony.beavers[0].id;
    let mut river: Vec<Cell> = (0..size * size)
        .map(|i| (i % size, i / size))
        .filter(|&(x, y)| sim.world.river.get(x, y).copied().unwrap_or(false))
        .collect();
    river.sort_by_key(|&c| (dist2(c, landing), c.1, c.0));
    let linked: Vec<Cell> = river.iter().copied()
        .filter(|&c| dist2(c, landing) <= SWIM_REACH * SWIM_REACH)
        .filter(|&c| nav.find_path(who, c, Goal::Beside(landing)).is_some())
        .take(n).collect();
    let pool = if linked.len() >= n { linked } else { river };
    let Some(&anchor) = pool.first() else { return Vec::new() };
    let mut pack = pool;
    pack.sort_by_key(|&c| (dist2(c, anchor), c.1, c.0));
    pack.truncate(n);
    pack
}

fn supplies_bank(sim: &SimState, camp: Cell) -> Option<Cell> {
    let occupied: std::collections::HashSet<Cell> = sim.resources.items().iter()
        .filter(|r| r.is_solid()).map(|r| r.cell)
        .chain(sim.buildings.buildings.iter().flat_map(|b| b.cells()))
        .collect();
    (0..sim.world.size * sim.world.size)
        .map(|i| (i % sim.world.size, i / sim.world.size))
        .filter(|&c| sim.fog.explored(c) && !occupied.contains(&c))
        .filter(|&c| crate::resources::is_bank(&sim.world, c))
        .filter(|&(x, y)| [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)]
            .into_iter().any(|(nx, ny)| sim.world.river.get(nx, ny) == Some(&true)))
        .filter(|&(x, y)| sim.water.depth.get(x, y).is_some_and(|d| *d <= crate::buildings::WET_DEPTH))
        .min_by_key(|&c| (dist2(c, camp), c.1, c.0))
}

pub(crate) fn settle(sim: &mut SimState, cell: Cell) -> Result<(), crate::SimError> {
    let invalid = |m: String| crate::SimError::InvalidCommand(m);
    if sim.colony.is_founded() {
        return Err(invalid("the colony is already founded".into()));
    }
    if !sim.height.in_bounds(cell.0, cell.1) {
        return Err(invalid(format!("cell {cell:?} is off the map")));
    }
    if !sim.fog.explored(cell) {
        return Err(invalid(format!("cell {cell:?} is unexplored")));
    }
    if let Err(e) = crate::site::can_settle(sim, cell) {
        if e == crate::site::SettleError::NoRoom {
            return Err(invalid(format!("cell {cell:?}: NoRoom for a store and a burrow nearby")));
        }
    }
    if sim.water.depth.get(cell.0, cell.1).is_some_and(|d| *d > crate::buildings::WET_DEPTH)
        || sim.world.river.get(cell.0, cell.1).copied().unwrap_or(false)
        || sim.world.lake.get(cell.0, cell.1).copied().unwrap_or(false)
    {
        return Err(invalid(format!("cell {cell:?} is water: beavers cannot settle there")));
    }
    let supplies = supplies_bank(sim, cell)
        .ok_or_else(|| invalid("no clear, dry riverbank for starting supplies".into()))?;
    let land = crate::WorldLand { world: &sim.world, depth: &sim.water.depth };
    sim.colony.arrive((cell.0 as f32 + 0.5, cell.1 as f32 + 0.5), &land).map_err(|e| invalid(format!("{e:?}")))?;
    let swim = swim_cells(sim, supplies, sim.colony.beavers.len());
    let near = swim.first().is_some_and(|&c| dist2(c, supplies) <= SWIM_REACH * SWIM_REACH);
    if near && swim.len() == sim.colony.beavers.len() {
        for (b, c) in sim.colony.beavers.iter_mut().zip(swim) {
            b.pos = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
        }
    }
    for &(g, a) in &crate::content::content().start {
        sim.buildings.stores.produce_at(crate::agents::SUPPLIES, crate::ponds::PondId::HOME, g, a, crate::buildings::Producer::Other).map_err(|e| invalid(e.to_string()))?;
    }
    sim.work.supplies = Some(supplies);
    sim.fog.reveal((cell.0 as f32 + 0.5, cell.1 as f32 + 0.5), crate::fog::SETTLE_SIGHT);
    crate::agents::place_beavers(sim);
    Ok(())
}

fn prepare(mut sim: SimState, preset: Option<Cell>) -> Result<(SimState, Cell), StartError> {
    settle_water(&mut sim);
    let camp = preset.or_else(|| fallback_camp(&sim)).ok_or(StartError::NoSite)?;
    sim.fog = crate::fog::Fog::unseen(sim.world.size);
    sim.fog.reveal((camp.0 as f32 + 0.5, camp.1 as f32 + 0.5), crate::fog::ARRIVAL_SIGHT);
    mud_near_camp(&mut sim, camp);
    Ok((sim, camp))
}

pub(crate) fn mud_near(sim: &SimState, camp: Cell) -> f32 {
    let r = START_MUD_REACH;
    sim.resources.items().iter()
        .filter(|x| x.kind == crate::content::content().roles.bank_mud && dist2(x.cell, camp) <= r * r)
        .map(|x| x.amount)
        .sum()
}

fn mud_near_camp(sim: &mut SimState, camp: Cell) {
    let mut have = mud_near(sim, camp);
    if have >= START_MUD {
        return;
    }
    let mut clear: std::collections::HashSet<Cell> = sim.resources.items().iter().map(|r| r.cell)
        .chain(sim.buildings.buildings.iter().flat_map(|b| b.cells()))
        .collect();
    clear.extend(supplies_bank(sim, camp));
    let river = |(x, y): Cell| sim.world.river.get(x, y) == Some(&true);
    let spots: Vec<Cell> = cells_by_distance(sim, camp, START_MUD_REACH).into_iter()
        .filter(|&c| dist2(c, camp) > START_MUD_CLEAR * START_MUD_CLEAR && !clear.contains(&c) && sim.fog.explored(c))
        .filter(|&c| crate::resources::is_bank(&sim.world, c) && sim.water.depth.get(c.0, c.1).is_some_and(|d| *d <= crate::buildings::WET_DEPTH))
        .filter(|&(x, y)| [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)].into_iter().any(river))
        .collect();
    let mut placed: Vec<Cell> = Vec::new();
    for c in spots {
        if have >= START_MUD {
            break;
        }
        if placed.iter().all(|&p| dist2(p, c) >= START_MUD_SPACING * START_MUD_SPACING) {
            sim.resources.add(crate::content::content().roles.bank_mud, c, crate::resources::MUD_AMOUNT);
            placed.push(c);
            have += crate::resources::MUD_AMOUNT;
        }
    }
}

pub fn preset_camp(id: &str) -> Option<Cell> {
    MAP_STARTS.iter().find(|&&(k, _)| k == id).map(|&(_, c)| c)
}

pub fn new_game(seed: u64) -> Result<(SimState, Cell), StartError> {
    prepare(SimState::new(seed), None)
}

pub fn new_game_on_map(id: &str) -> Result<(SimState, Cell), StartError> {
    let (info, world) = crate::maps::world(id).map_err(|e| StartError::Build(e.to_string()))?;
    prepare(on_flora(SimState::from_world(info.seed(), world), &info.id), preset_camp(&info.id))
}

pub fn new_game_on_world(info: &crate::maps::MapInfo, world: crate::worldgen::World) -> Result<(SimState, Cell), StartError> {
    prepare(on_flora(SimState::from_world(info.seed(), world), &info.id), preset_camp(&info.id))
}

fn on_flora(mut sim: SimState, map: &str) -> SimState {
    crate::wetland::set_flora(&mut sim, map);
    sim
}
