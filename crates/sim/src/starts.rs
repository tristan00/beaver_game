use crate::water::Cell;
use crate::SimState;

const MAP_STARTS: [(&str, Cell); 4] = [
    ("voyageurs_twin", (54, 291)),
    ("algonquin_mizzy", (212, 208)),
    ("agder_tarn", (128, 428)),
    ("voyageurs_forks", (244, 424)),
];

pub(crate) fn dist2(a: Cell, b: Cell) -> usize {
    a.0.abs_diff(b.0).pow(2) + a.1.abs_diff(b.1).pow(2)
}

fn river_cells(sim: &SimState, near: Cell, n: usize) -> Vec<Cell> {
    let size = sim.world.size;
    let mut river: Vec<Cell> = (0..size * size)
        .map(|i| (i % size, i / size))
        .filter(|&(x, y)| sim.world.river.get(x, y).copied().unwrap_or(false))
        .collect();
    let Some(&anchor) = river.iter().min_by_key(|&&c| (dist2(c, near), c.1, c.0)) else {
        return vec![near];
    };
    river.sort_by_key(|&c| (dist2(c, anchor), c.1, c.0));
    river.truncate(n);
    river
}

pub fn new_game_on_map(id: &str) -> Result<SimState, String> {
    let (info, world) = crate::maps::world(id).map_err(|e| format!("could not load map {id}: {e}"))?;
    let near = MAP_STARTS.iter().find(|&&(k, _)| k == info.id).map_or((world.size / 2, world.size / 2), |&(_, c)| c);
    let mut sim = SimState::from_world_with_flora(info.seed(), world, &info.id);
    let cells = river_cells(&sim, near, 4);
    sim.colony.spawn_founders(&cells);
    for &c in &cells {
        sim.fog.reveal((c.0 as f32 + 0.5, c.1 as f32 + 0.5), crate::fog::ARRIVAL_SIGHT);
    }
    crate::agents::place_beavers(&mut sim);
    Ok(sim)
}
