use sim::fog::EXPLORED;
use crate::state::Sim;
use crate::terrain_render::CELL_SIZE;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::render::render_resource::PrimitiveTopology;
use bevy::prelude::*;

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
}

fn no_fog() -> bool {
    static NO_FOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *NO_FOG.get_or_init(|| std::env::var_os("BC_NO_FOG").is_some())
}

pub fn unexplored(s: &sim::SimState, cell: (usize, usize)) -> bool {
    !no_fog() && !s.fog.explored(cell)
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
    sheets: Query<(Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>), With<FogSheet>>,
) {
    let _p = ::sim::prof::scope("game/update fog");
    if no_fog() {
        return;
    }
    let winter = crate::seasonal::snow(season.phase);
    let tint = Color::srgb(1.0 + 0.28 * winter, 1.0 + 0.22 * winter, 1.0 + 0.55 * winter);
    if season.is_changed() {
        for (_, _, mat) in &sheets {
            if let Some(mut m) = materials.get_mut(&mat.0) {
                m.base_color = tint;
            }
        }
    }
    let now = time.elapsed_secs();
    let fresh = state.instance != Some(sim.0.instance);
    if !fresh && (state.revision == sim.0.fog.revision || now < state.next) {
        return;
    }
    state.next = now + REBUILD_SECS;
    state.revision = sim.0.fog.revision;
    let mesh = fog_mesh(&sim.0);
    if fresh {
        for (e, _, _) in &sheets {
            commands.entity(e).despawn();
        }
        let material = materials.add(StandardMaterial { base_color: tint, unlit: true, alpha_mode: AlphaMode::Blend, double_sided: true, cull_mode: None, ..default() });
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material), Transform::IDENTITY, FogSheet, bevy::light::NotShadowCaster));
        state.instance = Some(sim.0.instance);
    } else if let Some((_, m, _)) = sheets.iter().next() {
        if let Some(mut old) = meshes.get_mut(&m.0) {
            *old = mesh;
        }
    }
}

fn fog_mesh(s: &sim::SimState) -> Mesh {
    let (fog, h) = (&s.fog, &s.height);
    let n = fog.size;
    let (ox, oz) = (h.width() as f32 * CELL_SIZE / 2.0, h.height() as f32 * CELL_SIZE / 2.0);
    let mut top_h = vec![0.0f32; n * n];
    let mut uns_h = vec![0.0f32; n * n];
    let (hs, ds) = (h.as_slice(), s.water.depth.as_slice());
    for y in 0..n {
        let row = y * n;
        for x in 0..n {
            let (mut top, mut u) = (f32::MIN, 0.0f32);
            for dx in -3i32..=3 {
                let cx = (x as i32 + dx).clamp(0, n as i32 - 1) as usize;
                let i = row + cx;
                top = top.max(hs[i] + ds[i].max(0.0));
                u += 1.0 - (fog.seen[i] / EXPLORED).min(1.0);
            }
            top_h[row + x] = top;
            uns_h[row + x] = u;
        }
    }
    let g = n + 2;
    let (mut pos, mut nor, mut col) = (Vec::with_capacity(g * g), Vec::with_capacity(g * g), Vec::with_capacity(g * g));
    let lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let (lr, lg, lb) = (lin(UNEXPLORED_COLOR[0]), lin(UNEXPLORED_COLOR[1]), lin(UNEXPLORED_COLOR[2]));
    let apron = 340.0f32;
    let coord = |k: usize, o: f32| match k {
        0 => 0.5 * CELL_SIZE - o - apron,
        k if k > n => (n as f32 - 0.5) * CELL_SIZE - o + apron,
        k => (k as f32 - 0.5) * CELL_SIZE - o,
    };
    for gy in 0..g {
        let y = gy.saturating_sub(1).min(n - 1);
        for gx in 0..g {
            let x = gx.saturating_sub(1).min(n - 1);
            let outer = gx == 0 || gy == 0 || gx > n || gy > n;
            let (mut top, mut u) = (f32::MIN, 0.0f32);
            for dy in -3i32..=3 {
                let cy = (y as i32 + dy).clamp(0, n as i32 - 1) as usize;
                let i = cy * n + x;
                top = top.max(top_h[i]);
                u += uns_h[i];
            }
            let s = if outer { 1.0 } else { ((u / 49.0).clamp(0.0, 1.0) / 0.55).clamp(0.0, 1.0) };
            let a = s * s * (3.0 - 2.0 * s) * DENSITY;
            let m = if outer { 1.0 } else { 0.96 + 0.04 * ((x as f32 * 0.17).sin() * (y as f32 * 0.19).cos()) };
            pos.push([coord(gx, ox), top + LIFT + 1.1 * s + if outer { 2.5 } else { 0.0 }, coord(gy, oz)]);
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
