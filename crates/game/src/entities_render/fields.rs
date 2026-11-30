use super::meshgen::{hex, mix, v, Mb};
use super::models::{col, stick_c};
use super::sim_view::cell_xz;
use crate::flow::height_at;
use crate::palette;
use crate::state::Sim;
use bevy::prelude::*;
use sim::fields::{Field, FieldId};
use sim::water::Cell;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct FieldSync {
    key: Option<(u64, u64)>,
    entities: Vec<(FieldId, Entity)>,
}

fn edge_pts(sim: &sim::SimState, c: Cell, dx: i32, dy: i32, y_at: impl Fn(f32, f32) -> f32) -> (Vec3, Vec3) {
    let (cx, cy) = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
    let (ex, ey) = (cx + dx as f32 * 0.48, cy + dy as f32 * 0.48);
    let (tx, ty) = (-dy as f32 * 0.48, dx as f32 * 0.48);
    let p0 = cell_xz(sim, (ex - tx, ey - ty));
    let p1 = cell_xz(sim, (ex + tx, ey + ty));
    (v(p0.x, y_at(ex - tx, ey - ty), p0.y), v(p1.x, y_at(ex + tx, ey + ty), p1.y))
}

fn build_field_mesh(sim: &sim::SimState, f: &Field) -> Mesh {
    let mut mb = Mb::new();
    let set: HashSet<Cell> = f.cells.iter().map(|fc| fc.cell).collect();
    let dirs = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)];
    let bark = col(palette::BARK);
    let rail = mix(col(palette::BARK_LIGHT), col(palette::PEELED), 0.35);
    let stake_col = col(palette::PEELED);
    let water_col = hex(0x3B84A6);
    let marker_col = f.species.colour();

    if f.species.aquatic() {
        let surf = |x: f32, y: f32| {
            let (ix, iy) = (x.floor().max(0.0) as usize, y.floor().max(0.0) as usize);
            let d = sim.water.depth.get(ix, iy).copied().unwrap_or(0.0).max(0.0);
            height_at(&sim.height, x, y) + d
        };
        for fc in &f.cells {
            let c = fc.cell;
            for &(dx, dy) in &dirs {
                let (nx, ny) = (c.0 as i32 + dx, c.1 as i32 + dy);
                if nx >= 0 && ny >= 0 && set.contains(&(nx as usize, ny as usize)) { continue; }
                let (a, b) = edge_pts(sim, c, dx, dy, surf);
                stick_c(&mut mb, a + v(0.0, 0.02, 0.0), b + v(0.0, 0.02, 0.0), 0.055, rail);
                stick_c(&mut mb, a + v(0.0, -0.45, 0.0), a + v(0.0, 0.28, 0.0), 0.036, bark);
            }
        }
        if let Some(first) = f.cells.first() {
            let (x, y) = (first.cell.0 as f32 + 0.25, first.cell.1 as f32 + 0.25);
            let p = cell_xz(sim, (x, y));
            let wy = surf(x, y);
            stick_c(&mut mb, v(p.x, wy - 0.5, p.y), v(p.x, wy + 0.62, p.y), 0.045, stake_col);
            mb.cuboid(v(p.x, wy + 0.54, p.y), v(0.14, 0.10, 0.05), Quat::IDENTITY, marker_col, mix(marker_col, hex(0x202020), 0.25));
        }
        return mb.build();
    }

    let ground = |x: f32, y: f32| height_at(&sim.height, x, y);
    for fc in &f.cells {
        let c = fc.cell;
        let (cx, cy) = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
        let soil = mix(hex(0x947650), hex(0x3F2A1A), fc.loam.clamp(0.0, 1.0));
        let top = mix(soil, hex(0xB09268), 0.22 * (1.0 - fc.loam.clamp(0.0, 1.0)));
        for ox in [-0.30f32, 0.0, 0.30] {
            let p = cell_xz(sim, (cx + ox, cy));
            let gy = ground(cx + ox, cy);
            mb.cuboid(v(p.x, gy + 0.03, p.y), v(0.10, 0.045, 0.44), Quat::IDENTITY, top, soil);
        }
        if f.irrigated {
            for ox in [-0.15f32, 0.15] {
                let p = cell_xz(sim, (cx + ox, cy));
                let gy = ground(cx + ox, cy);
                mb.cuboid(v(p.x, gy + 0.022, p.y), v(0.048, 0.014, 0.45), Quat::IDENTITY, water_col, mix(water_col, hex(0x1E4C64), 0.3));
            }
        }
        for &(dx, dy) in &dirs {
            let (nx, ny) = (c.0 as i32 + dx, c.1 as i32 + dy);
            if nx >= 0 && ny >= 0 && set.contains(&(nx as usize, ny as usize)) { continue; }
            let (a, b) = edge_pts(sim, c, dx, dy, ground);
            stick_c(&mut mb, a + v(0.0, -0.08, 0.0), a + v(0.0, 0.26, 0.0), 0.032, bark);
            stick_c(&mut mb, a + v(0.0, 0.09, 0.0), b + v(0.0, 0.09, 0.0), 0.024, rail);
            stick_c(&mut mb, a + v(0.0, 0.19, 0.0), b + v(0.0, 0.19, 0.0), 0.024, rail);
        }
    }
    if let Some(first) = f.cells.first() {
        let (x, y) = (first.cell.0 as f32 + 0.2, first.cell.1 as f32 + 0.2);
        let p = cell_xz(sim, (x, y));
        let gy = ground(x, y);
        stick_c(&mut mb, v(p.x, gy - 0.1, p.y), v(p.x, gy + 0.72, p.y), 0.042, stake_col);
        mb.cuboid(v(p.x, gy + 0.64, p.y), v(0.15, 0.10, 0.05), Quat::IDENTITY, marker_col, mix(marker_col, hex(0x202020), 0.25));
    }
    mb.build()
}

pub(super) fn sync_sim_fields(
    mut commands: Commands,
    sim: Res<Sim>,
    models: Option<Res<super::Models>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut st: Local<FieldSync>,
) {
    let Some(models) = models else { return };
    let s = &sim.0;
    let key = (s.instance, s.fields.revision);
    if st.key == Some(key) { return; }
    for (_, e) in st.entities.drain(..) {
        commands.entity(e).despawn();
    }
    st.key = Some(key);
    for f in &s.fields.items {
        let mesh = meshes.add(build_field_mesh(s, f));
        let mat = if f.irrigated { models.damp.clone() } else { models.white.clone() };
        let e = commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(mat),
            Transform::IDENTITY,
            bevy::light::NotShadowCaster,
        )).id();
        st.entities.push((f.id, e));
    }
}
