use sim::fog::EXPLORED;
use crate::state::Sim;
use crate::terrain_render::CELL_SIZE;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::render::render_resource::PrimitiveTopology;
use bevy::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static FOG_REMOVED: AtomicBool = AtomicBool::new(false);

pub fn fog_removed() -> bool {
    FOG_REMOVED.load(Relaxed)
}

pub fn set_fog_removed(removed: bool) {
    FOG_REMOVED.store(removed, Relaxed);
}

const LIFT: f32 = 1.0;
const DENSITY: f32 = 1.0;
pub const UNEXPLORED_COLOR: [f32; 3] = [0.20, 0.23, 0.17];
const REBUILD_SECS: f32 = 0.25;

#[derive(Component)]
struct FogSheet;

#[derive(Resource, Default)]
struct FogState {
    instance: Option<u64>,
    revision: u64,
    next: f32,
    disabled: bool,
}

pub fn unexplored(s: &sim::SimState, cell: (usize, usize)) -> bool {
    !s.fog.explored(cell)
}

pub struct FogRenderPlugin;

impl Plugin for FogRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FogState>().add_systems(Update, update_fog);
    }
}

fn update_fog(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    season: Res<crate::terrain_render::Season>,
    mut state: ResMut<FogState>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sheets: Query<(Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>, &mut Visibility), With<FogSheet>>,
) {
    if sim.0.fog.disabled {
        for (_, _, _, mut vis) in &mut sheets {
            vis.set_if_neq(Visibility::Hidden);
        }
        state.disabled = true;
        return;
    }
    let toggled = state.disabled;
    state.disabled = false;
    let winter = crate::seasonal::snow(season.phase);
    let tint = Color::linear_rgb(1.0 + 0.35 * winter, 1.0 + 0.30 * winter, 1.0 + 0.65 * winter);
    for (_, _, mat, mut vis) in &mut sheets {
        vis.set_if_neq(Visibility::Inherited);
        if season.is_changed() || toggled {
            if let Some(mut m) = materials.get_mut(&mat.0) {
                m.base_color = tint;
            }
        }
    }
    let now = time.elapsed_secs();
    let fresh = state.instance != Some(sim.0.instance);
    if !fresh && !toggled && (state.revision == sim.0.fog.revision || now < state.next) {
        return;
    }
    state.next = now + REBUILD_SECS;
    state.revision = sim.0.fog.revision;
    let mesh = fog_mesh(&sim.0);
    if fresh {
        for (e, _, _, _) in &sheets {
            commands.entity(e).despawn();
        }
        let material = materials.add(StandardMaterial { base_color: tint, unlit: true, alpha_mode: AlphaMode::Blend, double_sided: true, cull_mode: None, ..default() });
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material), Transform::from_xyz(0.0, 24.0, 0.0), Visibility::Inherited, FogSheet, bevy::light::NotShadowCaster));
        state.instance = Some(sim.0.instance);
    } else if let Some((_, m, _, _)) = sheets.iter().next() {
        if let Some(mut old) = meshes.get_mut(&m.0) {
            *old = mesh;
        }
    }
}

fn fog_mesh(s: &sim::SimState) -> Mesh {
    const STRIDE: usize = 4;
    let (fog, h) = (&s.fog, &s.height);
    let n = fog.size;
    let gn = n.div_ceil(STRIDE).max(1);
    let (ox, oz) = (h.width() as f32 * CELL_SIZE / 2.0, h.height() as f32 * CELL_SIZE / 2.0);
    let (hs, ds) = (h.as_slice(), s.water.depth.as_slice());
    let mut cell_top = vec![f32::MIN; gn * gn];
    let mut cell_uns = vec![0.0f32; gn * gn];
    for gy in 0..gn {
        let y0 = gy * STRIDE;
        let y1 = (y0 + STRIDE).min(n);
        for gx in 0..gn {
            let x0 = gx * STRIDE;
            let x1 = (x0 + STRIDE).min(n);
            let (mut top, mut u, mut cnt) = (f32::MIN, 0.0f32, 0.0f32);
            for y in y0..y1 {
                let row = y * n;
                for x in x0..x1 {
                    let i = row + x;
                    top = top.max(hs[i] + ds[i].max(0.0));
                    u += 1.0 - (fog.seen[i] / EXPLORED).min(1.0);
                    cnt += 1.0;
                }
            }
            let gi = gy * gn + gx;
            cell_top[gi] = top;
            cell_uns[gi] = u / cnt.max(1.0);
        }
    }
    let mut top_h = vec![0.0f32; gn * gn];
    let mut uns_h = vec![0.0f32; gn * gn];
    for y in 0..gn {
        let row = y * gn;
        for x in 0..gn {
            let (mut top, mut u) = (f32::MIN, 0.0f32);
            for dx in -1i32..=1 {
                let cx = (x as i32 + dx).clamp(0, gn as i32 - 1) as usize;
                let i = row + cx;
                top = top.max(cell_top[i]);
                u += cell_uns[i];
            }
            top_h[row + x] = top;
            uns_h[row + x] = u;
        }
    }
    let g = gn + 2;
    let (mut pos, mut nor, mut col) = (Vec::with_capacity(g * g), Vec::with_capacity(g * g), Vec::with_capacity(g * g));
    let lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let (lr, lg, lb) = (lin(UNEXPLORED_COLOR[0]), lin(UNEXPLORED_COLOR[1]), lin(UNEXPLORED_COLOR[2]));
    let apron = 340.0f32;
    let coord = |k: usize, o: f32| match k {
        0 => 0.5 * CELL_SIZE - o - apron,
        k if k > gn => (n as f32 - 0.5) * CELL_SIZE - o + apron,
        k => (((k - 1) * STRIDE) as f32 + (STRIDE as f32) * 0.5).min(n as f32 - 0.5) * CELL_SIZE - o,
    };
    for gy in 0..g {
        let y = gy.saturating_sub(1).min(gn - 1);
        for gx in 0..g {
            let x = gx.saturating_sub(1).min(gn - 1);
            let outer = gx == 0 || gy == 0 || gx > gn || gy > gn;
            let (mut top, mut u) = (f32::MIN, 0.0f32);
            for dy in -1i32..=1 {
                let cy = (y as i32 + dy).clamp(0, gn as i32 - 1) as usize;
                let i = cy * gn + x;
                top = top.max(top_h[i]);
                u += uns_h[i];
            }
            let s = if outer { 1.0 } else { ((u / 9.0).clamp(0.0, 1.0) / 0.55).clamp(0.0, 1.0) };
            let a = s * s * (3.0 - 2.0 * s) * DENSITY;
            let wx = (x * STRIDE) as f32;
            let wy = (y * STRIDE) as f32;
            let m = if outer { 1.0 } else { 0.96 + 0.04 * ((wx * 0.17).sin() * (wy * 0.19).cos()) };
            pos.push([coord(gx, ox), top + LIFT + 1.1 * s + if outer { 2.5 } else { 0.0 } - 24.0, coord(gy, oz)]);
            nor.push([0.0, 1.0, 0.0]);
            col.push([lr * m, lg * m, lb * m, a]);
        }
    }
    let mut idx = Vec::with_capacity((g - 1) * (g - 1) * 6);
    for y in 0..g - 1 {
        for x in 0..g - 1 {
            let i = (y * g + x) as u32;
            let (a, b, c, e) = (i, i + 1, i + g as u32, i + g as u32 + 1);
            idx.extend_from_slice(&[a, c, b, b, c, e]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}
