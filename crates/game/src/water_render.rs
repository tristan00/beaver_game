use crate::camera::{MainCamera};
use crate::state::Sim;
use crate::terrain_render::*;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, PrimitiveTopology};
use bevy::shader::ShaderRef;
use sim::SimState;

pub struct WaterRenderPlugin;

#[derive(Component)]
pub struct WaterSurface;

impl Plugin for WaterRenderPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "water.wesl");
        app.add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .init_resource::<WaterChunks>()
            .init_resource::<WaterfallRender>()
            .add_systems(Startup, setup_water.after(crate::terrain_render::spawn_terrain))
            .add_systems(Update, (update_water_chunks, update_waterfalls, update_water_style, hide_water_under_lens));
    }
}

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterStyle>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WaterStyle {
    #[uniform(100)]
    pub shallow: Vec4,
    #[uniform(100)]
    pub deep: Vec4,
    #[uniform(100)]
    pub foam: Vec4,
    #[uniform(100)]
    pub ice: Vec4,
    #[uniform(100)]
    pub sky: Vec4,
    #[uniform(100)]
    pub look: Vec4,
    #[uniform(100)]
    pub map_info: Vec4,
    #[texture(101)]
    #[sampler(102)]
    pub ground_tex: Handle<Image>,
    #[texture(103)]
    #[sampler(104)]
    pub strata_tex: Handle<Image>,
}

impl MaterialExtension for WaterStyle {
    fn fragment_shader() -> ShaderRef {
        "embedded://beaver_colony/water.wesl".into()
    }
}

#[derive(Default)]
struct WSlot {
    entity: Option<Entity>,
    mesh: Handle<Mesh>,
    hash: u64,
    step: usize,
    seen: Option<(u64, crate::terrain_render::View)>,
    wet: bool,
}

#[derive(Resource, Default)]
struct WaterChunks {
    slots: Vec<WSlot>,
    material: Handle<WaterMaterial>,
}

#[derive(Resource, Default)]
struct WaterfallRender {
    entity: Option<Entity>,
    mesh: Handle<Mesh>,
    hash: u64,
    instance: u64,
    timer: f32,
}

fn style_for(p: &Palette, flow_t: f32, overcast: f32, map_dims: (usize, usize), gt: &GroundTextures) -> WaterStyle {
    let sky = crate::palette::mix(p.sky, [0.62, 0.66, 0.71], 0.58 * overcast);
    let to_v4 = |c: [f32; 3], w: f32| {
        let l = lin(c, w);
        Vec4::from_array(l)
    };
    WaterStyle {
        shallow: to_v4(crate::palette::mix(SURFACE_SHALLOW, crate::palette::WATER_SHALLOW, 0.15), overcast),
        deep: to_v4(crate::palette::mix(SURFACE_DEEP, crate::palette::WATER_DEEP, 0.15), 1.0),
        foam: to_v4(crate::palette::FOAM, p.winter),
        ice: to_v4(p.ice, 1.0),
        sky: to_v4(sky, 0.0),
        look: Vec4::new(WATER_DEEP_M, WATER_FILM_ALPHA, WATER_DEEP_ALPHA, flow_t),
        map_info: Vec4::new(map_dims.0 as f32 * CELL_SIZE, map_dims.1 as f32 * CELL_SIZE, 0.0, 0.0),
        ground_tex: gt.ground.clone(),
        strata_tex: gt.strata.clone(),
    }
}

const SURFACE_SHALLOW: [f32; 3] = [0.22, 0.51, 0.56];
const SURFACE_DEEP: [f32; 3] = [0.10, 0.32, 0.45];
const WATER_DEEP_M: f32 = 0.95;
const WATER_FILM_ALPHA: f32 = 0.16;
const WATER_DEEP_ALPHA: f32 = 0.90;

#[derive(Resource, Clone)]
pub struct SharedWater(pub Handle<WaterMaterial>);

pub fn water_sheet(corners: [Vec3; 4], depth: f32, ice: f32) -> Mesh {
    let tri = [0usize, 1, 2, 0, 2, 3];
    let pos: Vec<[f32; 3]> = tri.iter().map(|&i| corners[i].to_array()).collect();
    let n = pos.len();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, pos.iter().map(|p| [p[0], p[2]]).collect::<Vec<_>>())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0f32, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[depth, 0.0, ice, 1.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_indices(Indices::U32((0..n as u32).collect()))
}

fn setup_water(
    mut commands: Commands,
    sim: Res<Sim>,
    season: Res<Season>,
    gt: Res<GroundTextures>,
    mut water: ResMut<WaterChunks>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    let dims = (sim.0.height.width(), sim.0.height.height());
    water.material = materials.add(WaterMaterial {
        base: StandardMaterial { base_color: Color::WHITE, alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.3, reflectance: 0.06, cull_mode: None, ..default() },
        extension: style_for(&Palette::at(season.phase), 0.0, 0.0, dims, &gt),
    });
    commands.insert_resource(SharedWater(water.material.clone()));
    let (cols, rows) = chunk_dims(&sim.0);
    water.slots = (0..cols * rows).map(|_| WSlot::default()).collect();
}

#[allow(clippy::too_many_arguments)]
fn update_water_style(
    sim: Res<Sim>,
    time: Res<Time>,
    clock: Option<Res<crate::sim_driver::SimClock>>,
    season: Res<Season>,
    gt: Res<GroundTextures>,
    water: Res<WaterChunks>,
    mut materials: ResMut<Assets<WaterMaterial>>,
    mut last: Local<Option<(u32, u32, usize, usize)>>,
    mut smooth_overcast: Local<Option<f32>>,
    mut flow_t: Local<f32>,
) {
    let paused = clock.as_ref().is_some_and(|c| c.paused);
    let dt = time.delta_secs();
    if !paused {
        *flow_t = (*flow_t + dt).rem_euclid(10_000.0);
    }
    let now = sim.0.weather_now();
    let falling = ((now.rain + now.snow) * 1000.0 / 20.0).clamp(0.0, 1.0);
    let target = (now.cloud * 0.75 + falling * 0.25).clamp(0.0, 1.0);
    let was = smooth_overcast.unwrap_or(target);
    let overcast = was + (target - was) * (1.0 - (-dt * 0.6).exp());
    *smooth_overcast = Some(overcast);
    let bucket = season.bucket();
    let overcast_q = (overcast * 256.0) as u32;
    let dims = (sim.0.height.width(), sim.0.height.height());
    let key = (bucket, overcast_q, dims.0, dims.1);
    if paused && *last == Some(key) {
        return;
    }
    if let Some(mut m) = materials.get_mut(&water.material) {
        if *last != Some(key) {
            *last = Some(key);
            m.extension = style_for(&Palette::at(season.phase), *flow_t, overcast, dims, &gt);
        } else if !paused {
            m.extension.look.w = *flow_t;
        }
    }
}

fn hide_water_under_lens(
    active: Option<Res<crate::hud::ActiveLens>>,
    added: Query<(), Added<WaterSurface>>,
    mut last: Local<Option<bool>>,
    mut q: Query<&mut Visibility, With<WaterSurface>>,
) {
    let hide = active.is_some_and(|l| matches!(
        l.0,
        crate::hud::MapLens::Water
            | crate::hud::MapLens::Rafts
            | crate::hud::MapLens::Ecology
            | crate::hud::MapLens::Groundwater
            | crate::hud::MapLens::Soil
            | crate::hud::MapLens::Erosion
    ));
    if *last == Some(hide) && added.is_empty() {
        return;
    }
    *last = Some(hide);
    let want = if hide { Visibility::Hidden } else { Visibility::Inherited };
    for mut v in &mut q {
        v.set_if_neq(want);
    }
}

const WATER_REBUILD_BUDGET_S: f32 = 0.002;
pub const WATER_PAD: i32 = 3;
#[derive(Clone, Copy)]
struct WV {
    p: [f32; 3],
    edge: f32,
    depth: f32,
    white: f32,
    vel: [f32; 2],
    ice: f32,
}

fn lerp_wv(a: &WV, b: &WV, t: f32) -> WV {
    let l = |x: f32, y: f32| x + (y - x) * t;
    WV { p: [l(a.p[0], b.p[0]), l(a.p[1], b.p[1]), l(a.p[2], b.p[2])], edge: l(a.edge, b.edge), depth: l(a.depth, b.depth), white: l(a.white, b.white), vel: [l(a.vel[0], b.vel[0]), l(a.vel[1], b.vel[1])], ice: l(a.ice, b.ice) }
}

fn clip_poly(poly: &[WV]) -> Vec<WV> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for k in 0..poly.len() {
        let (a, b) = (&poly[k], &poly[(k + 1) % poly.len()]);
        let (ia, ib) = (a.edge >= 0.0, b.edge >= 0.0);
        if ia {
            out.push(*a);
        }
        if ia != ib {
            out.push(lerp_wv(a, b, -a.edge / (b.edge - a.edge)));
        }
    }
    out
}

const WET_EDGE: f32 = 0.225;
const EDGE_M: f32 = 1.2;
const DIAG_LEVEL_M: f32 = 0.6;

use crate::seasonal::smooth as smooth_step;
const SURFACE_LIFT: f32 = 0.01;
const PUDDLE_SURFACE_MIN_M: f32 = 0.035;

fn water_surface_shown(s: &SimState, x: i32, y: i32) -> bool {
    let (w, h) = (s.height.width() as i32, s.height.height() as i32);
    let (cx, cy) = (x.clamp(0, w - 1) as usize, y.clamp(0, h - 1) as usize);
    let i = cy * s.height.width() + cx;
    if s.water.ice.as_slice()[i] > sim::water::SHOW_MIN_M {
        return true;
    }
    if !s.water.shown(x, y) {
        return false;
    }
    let persistent = cell_flow_wear(s, i) >= 0.15 || cell_flood_maturity(s, i) >= 0.08;
    persistent || s.water.depth.as_slice()[i] >= PUDDLE_SURFACE_MIN_M
}

fn vertex_water(s: &SimState, x: i32, y: i32, step: i32) -> Option<(f32, [f32; 2], f32, f32)> {
    let n = s.height.width() as i32;
    let (mut level, mut vx, mut vy, mut white, mut k) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut ice = 0.0;
    for by in 0..step {
        for bx in 0..step {
            let (cx, cy) = ((x + bx).clamp(0, n - 1), (y + by).clamp(0, n - 1));
            let h = at(&s.water.depth, cx, cy);
            if !water_surface_shown(s, cx, cy) {
                continue;
            }
            let (u, v) = s.water.velocity.get(cx as usize, cy as usize).copied().unwrap_or((0.0, 0.0));
            let speed = (u * u + v * v).sqrt();
            let froude = speed / (9.81 * h.max(1e-5)).sqrt();
            white = white.max(smooth_step(0.55, 1.0, froude) * smooth_step(0.2, 0.8, speed));
            level += at(&s.height, cx, cy) + at(&s.water.dam_height, cx, cy) + s.water.surface_depth(cx as usize, cy as usize);
            vx += u;
            vy += v;
            ice += (at(&s.water.ice, cx, cy) / sim::tuning::water::ICE_COVER_M).min(1.0);
            k += 1.0;
        }
    }
    (k > 0.0).then(|| (level / k, [vx / k, vy / k], white, ice / k))
}

const SMOOTH_CELLS: i32 = 2;
const FALL_KEEP_M: f32 = 0.25;
const SHOWN_ABOVE_GROUND_M: f32 = 0.03;

const FALL_WHITE_M: [f32; 2] = [0.4, 0.8];

type CellWater = Option<(f32, [f32; 2], f32, f32)>;

struct WaterField {
    x0: i32,
    y0: i32,
    n: i32,
    cells: Vec<CellWater>,
    wet: Field,
}

impl WaterField {
    fn new(s: &SimState, cx: usize, cy: usize) -> WaterField {
        let (x0, y0, n) = ((cx * CHUNK) as i32 - Field::PAD, (cy * CHUNK) as i32 - Field::PAD, CHUNK as i32 + 2 * Field::PAD + 1);
        let mut cells = Vec::with_capacity((n * n) as usize);
        for j in 0..n {
            for i in 0..n {
                cells.push(vertex_water(s, x0 + i, y0 + j, 1));
            }
        }
        let raw: Vec<Option<f32>> = cells.iter().map(|c| c.map(|w| w.0)).collect();
        for j in 0..n {
            for i in 0..n {
                let Some(l0) = raw[(j * n + i) as usize] else { continue };
                let (mut sum, mut k) = (0.0f32, 0.0f32);
                for dj in -SMOOTH_CELLS..=SMOOTH_CELLS {
                    for di in -SMOOTH_CELLS..=SMOOTH_CELLS {
                        let (a, b) = (i + di, j + dj);
                        if a < 0 || b < 0 || a >= n || b >= n { continue; }
                        if let Some(l) = raw[(b * n + a) as usize].filter(|l| (l - l0).abs() < FALL_KEEP_M) {
                            let w = 1.0 / (1.0 + (di * di + dj * dj) as f32);
                            sum += l * w;
                            k += w;
                        }
                    }
                }
                if let Some(c) = cells[(j * n + i) as usize].as_mut() { c.0 = sum / k; }
            }
        }
        let get = |cells: &Vec<CellWater>, i: i32, j: i32| if i < 0 || j < 0 || i >= n || j >= n { None } else { cells[(j * n + i) as usize] };
        let mut flow = vec![[0.0f32; 2]; (n * n) as usize];
        for j in 0..n {
            for i in 0..n {
                let Some(w) = get(&cells, i, j) else { continue };
                let (mut gx, mut kx, mut gy, mut ky) = (0.0, 0.0, 0.0, 0.0);
                for d in -1..=1 {
                    if let (Some(a), Some(b)) = (get(&cells, i - 1, j + d), get(&cells, i + 1, j + d)) { gx += (b.0 - a.0) / 2.0; kx += 1.0; }
                    if let (Some(a), Some(b)) = (get(&cells, i + d, j - 1), get(&cells, i + d, j + 1)) { gy += (b.0 - a.0) / 2.0; ky += 1.0; }
                }
                if kx == 0.0 {
                    if let Some(b) = get(&cells, i + 1, j) { gx = b.0 - w.0; kx = 1.0; } else if let Some(a) = get(&cells, i - 1, j) { gx = w.0 - a.0; kx = 1.0; }
                }
                if ky == 0.0 {
                    if let Some(b) = get(&cells, i, j + 1) { gy = b.0 - w.0; ky = 1.0; } else if let Some(a) = get(&cells, i, j - 1) { gy = w.0 - a.0; ky = 1.0; }
                }
                let grad = [if kx > 0.0 { gx / kx } else { 0.0 }, if ky > 0.0 { gy / ky } else { 0.0 }];
                flow[(j * n + i) as usize] = shown_flow(w.1, grad);
            }
        }
        for j in 0..n {
            for i in 0..n {
                if get(&cells, i, j).is_none() { continue; }
                let (mut sum, mut k) = ([0.0f32; 2], 0.0f32);
                for dj in -1..=1 { for di in -1..=1 {
                    if get(&cells, i + di, j + dj).is_some() {
                        let f = flow[((j + dj) * n + i + di) as usize];
                        sum = [sum[0] + f[0], sum[1] + f[1]];
                        k += 1.0;
                    }
                } }
                if let Some(c) = cells[(j * n + i) as usize].as_mut() { c.1 = [sum[0] / k, sum[1] / k]; }
            }
        }
        let shown = Field::new(cx, cy, |x, y| water_surface_shown(s, x, y) as i32 as f32);
        let wet = blur_field(&shown, cx, cy);
        WaterField { x0, y0, n, cells, wet }
    }

    fn cell(&self, s: &SimState, x: i32, y: i32) -> CellWater {
        let (i, j) = (x - self.x0, y - self.y0);
        if i < 0 || j < 0 || i >= self.n || j >= self.n {
            return vertex_water(s, x, y, 1);
        }
        self.cells[(j * self.n + i) as usize]
    }
}

fn shown_flow(vel: [f32; 2], grad: [f32; 2]) -> [f32; 2] {
    let slope = (grad[0] * grad[0] + grad[1] * grad[1]).sqrt();
    let speed = smooth_step(FLOW_SLOPE[0], FLOW_SLOPE[1], slope) * (0.3 + 3.0 * slope).min(0.8);
    let sim = (vel[0] * vel[0] + vel[1] * vel[1]).sqrt();
    if sim >= speed || slope <= 0.0 {
        return vel;
    }
    [-grad[0] / slope * speed, -grad[1] / slope * speed]
}
const FLOW_SLOPE: [f32; 2] = [0.0008, 0.006];

fn water_sample(s: &SimState, field: &WaterField, x: f32, y: f32, step: usize) -> (CellWater, bool) {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (x - ix as f32, y - iy as f32);
    if u == 0.0 && v == 0.0 {
        let w = if step == 1 { field.cell(s, ix, iy) } else { vertex_water(s, ix, iy, step as i32) };
        return (w, w.is_some());
    }
    let c = [
        field.cell(s, ix, iy),
        field.cell(s, ix + 1, iy),
        field.cell(s, ix, iy + 1),
        field.cell(s, ix + 1, iy + 1),
    ];
    let diag_ok = |a: CellWater, b: CellWater, d: f32| match (a, b) {
        (Some(wa), Some(wb)) => d <= 0.35 && (wa.0 - wb.0).abs() < DIAG_LEVEL_M,
        _ => false,
    };
    let on_diag = diag_ok(c[0], c[3], (u - v).abs()) || diag_ok(c[1], c[2], (u + v - 1.0).abs());
    let (mut level, mut vx, mut vy, mut white, mut ice, mut total) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut all_wet = true;
    for (k, w) in c.into_iter().enumerate() {
        let (dx, dy) = (k & 1, k >> 1);
        let weight = (if dx == 0 { 1.0 - u } else { u }) * (if dy == 0 { 1.0 - v } else { v });
        if weight <= 0.0 { continue; }
        if let Some(w) = w {
            level += w.0 * weight;
            vx += w.1[0] * weight;
            vy += w.1[1] * weight;
            white += w.2 * weight;
            ice += w.3 * weight;
            total += weight;
        } else {
            all_wet = false;
        }
    }
    ((total > 0.0).then(|| (level / total, [vx / total, vy / total], white / total, ice / total)), total > 0.0 && (all_wet || on_diag))
}

pub fn build_water_mesh(s: &SimState, cx: usize, cy: usize, step: usize) -> Option<Mesh> {
    let (x0, y0) = ((cx * CHUNK) as i32, (cy * CHUNK) as i32);
    let (mw, mh) = (s.height.width() as i32 - 1, s.height.height() as i32 - 1);
    let explored_near = |gx: i32, gy: i32| {
        (-2..=2).any(|dy| (-2..=2).any(|dx| {
            !crate::fog_render::unexplored(s, ((gx + dx).clamp(0, mw) as usize, (gy + dy).clamp(0, mh) as usize))
        }))
    };
    let any_explored = (y0 - 2..=y0 + CHUNK as i32 + 2).step_by(2).any(|gy| {
        (x0 - 2..=x0 + CHUNK as i32 + 2).step_by(2).any(|gx| {
            !crate::fog_render::unexplored(s, (gx.clamp(0, mw) as usize, gy.clamp(0, mh) as usize))
        })
    });
    if !any_explored {
        return None;
    }
    let subdivisions = canal_subdivisions(s, cx, cy);
    let spacing = step as f32 / subdivisions as f32;
    let side = CHUNK / step * subdivisions + 1;
    let ext = side + 2;
    let field = WaterField::new(s, cx, cy);
    let ground_field = GroundField::new(s, cx, cy, subdivisions == 4);
    let mut own = Vec::with_capacity(ext * ext);
    let mut any = false;
    for j in -1..=side as i32 {
        for i in -1..=side as i32 {
            let (w, wet) = water_sample(s, &field, x0 as f32 + i as f32 * spacing, y0 as f32 + j as f32 * spacing, step);
            any |= w.is_some();
            own.push((w, wet));
        }
    }
    if !any {
        return None;
    }
    let mut verts: Vec<WV> = Vec::with_capacity(side * side);
    let mut grounds: Vec<f32> = Vec::with_capacity(side * side);
    for j in 0..side {
        for i in 0..side {
            let (x, y) = (x0 as f32 + i as f32 * spacing, y0 as f32 + j as f32 * spacing);
            let at_ext = |di: i32, dj: i32| own[(j as i32 + 1 + dj) as usize * ext + (i as i32 + 1 + di) as usize].0;
            let all_wet = own[(j + 1) * ext + (i + 1)].1;
            let (level, vel, white, ice) = match at_ext(0, 0) {
                Some(w) => {
                    let mut drop = 0.0f32;
                    for (di, dj) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                        if let Some(o) = at_ext(di, dj) {
                            drop = drop.max((w.0 - o.0).abs() / spacing);
                        }
                    }
                    (w.0, w.1, w.2.max(smooth_step(FALL_WHITE_M[0], FALL_WHITE_M[1], drop)), w.3)
                }
                None => {
                    let (mut l, mut k, mut vx, mut vy, mut ice) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    for (di, dj) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                        if let Some(w) = at_ext(di, dj) {
                            l += w.0;
                            vx += w.1[0];
                            vy += w.1[1];
                            ice += w.3;
                            k += 1.0;
                        }
                    }
                    if k > 0.0 { (l / k, [vx / k, vy / k], 0.0, ice / k) } else { (f32::NEG_INFINITY, [0.0, 0.0], 0.0, 0.0) }
                }
            };
            let bare = if subdivisions > 1 { ground_field.fine(s, x, y) } else { terrain_sample(s, x, y, step) };
            let ground = bare + at(&s.water.dam_height, x.round() as i32, y.round() as i32);
            let level = if all_wet { level.max(ground + SHOWN_ABOVE_GROUND_M) } else { level };
            let depth = if level.is_finite() { level - ground } else { -1.0 };
            let (wx_s, wy_s) = ground_field.warped(x, y);
            let mut edge = depth.min((field.wet.bicubic(wx_s, wy_s).clamp(0.0, 1.0) - WET_EDGE) * EDGE_M);
            let (wx, wz) = ((x + GRID_OFFSET - s.height.width() as f32 / 2.0) * CELL_SIZE, (y + GRID_OFFSET - s.height.height() as f32 / 2.0) * CELL_SIZE);
            let shown = if level.is_finite() { level } else { ground - 1.0 };
            let mut depth = depth.min(edge.max(0.0) * 6.0);
            if !explored_near(x.round() as i32, y.round() as i32) {
                edge = -1.0;
                depth = -1.0;
            }
            verts.push(WV { p: [wx, shown + SURFACE_LIFT, wz], edge, depth, white, vel, ice });
            grounds.push(bare);
        }
    }
    let (mut pos, mut col, mut uv, mut uv1, mut idx) = (vec![], vec![], vec![], vec![], vec![]);
    let mut index_map: std::collections::HashMap<[i32; 3], u32> = std::collections::HashMap::new();
    let holes = crate::entities_render::raft_landing::chamber_holes(s);
    let in_hole = |t: &[WV; 3]| {
        let c = Vec2::new(t[0].p[0] + t[1].p[0] + t[2].p[0], t[0].p[2] + t[1].p[2] + t[2].p[2]) / 3.0;
        holes.iter().any(|&(m, a, half, w)| (c - m).dot(a).abs() < half && (c - m).dot(a.perp()).abs() < w)
    };
    let origin = chunk_centre(s, cx, cy);
    for j in 0..side - 1 {
        for i in 0..side - 1 {
            let (a, b, c, e) = (j * side + i, j * side + i + 1, (j + 1) * side + i, (j + 1) * side + i + 1);
            let tris = if split_ae(grounds[a], grounds[b], grounds[c], grounds[e]) { [[a, c, e], [a, e, b]] } else { [[a, c, b], [b, c, e]] };
            for tri in tris {
                let t = [verts[tri[0]], verts[tri[1]], verts[tri[2]]];
                if t.iter().all(|v| v.edge <= 0.0) || in_hole(&t) {
                    continue;
                }
                let poly = clip_poly(&t);
                for k in 1..poly.len().saturating_sub(1) {
                    for v in [&poly[0], &poly[k], &poly[k + 1]] {
                        let p = [v.p[0] - origin.x, v.p[1], v.p[2] - origin.z];
                        let key = [(p[0] * 1000.0).round() as i32, (p[1] * 1000.0).round() as i32, (p[2] * 1000.0).round() as i32];
                        let vi = *index_map.entry(key).or_insert_with(|| {
                            let id = pos.len() as u32;
                            pos.push(p);
                            uv.push([v.p[0], v.p[2]]);
                            uv1.push(v.vel);
                            col.push([v.depth.max(0.0), v.white, v.ice, 1.0]);
                            id
                        });
                        idx.push(vi);
                    }
                }
            }
        }
    }
    if pos.is_empty() {
        return None;
    }
    let count = pos.len();
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, uv1)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
            .with_inserted_indices(Indices::U32(idx)),
    )
}

fn chunk_fog_hash(s: &SimState, cx: usize, cy: usize) -> u32 {
    let (mw, mh) = (s.height.width() as i32 - 1, s.height.height() as i32 - 1);
    let (x0, y0) = ((cx * CHUNK) as i32 - WATER_PAD, (cy * CHUNK) as i32 - WATER_PAD);
    let n = CHUNK as i32 + 2 * WATER_PAD;
    let mut h = 0x811c_9dc5u32;
    let mut word = 0u32;
    let mut bits = 0u32;
    for y in y0..=y0 + n {
        let iy = y.clamp(0, mh) as usize;
        for x in x0..=x0 + n {
            let ix = x.clamp(0, mw) as usize;
            if crate::fog_render::unexplored(s, (ix, iy)) {
                word |= 1u32 << bits;
            }
            bits += 1;
            if bits == 32 {
                h = (h ^ word).wrapping_mul(0x0100_0193);
                word = 0;
                bits = 0;
            }
        }
    }
    if bits > 0 {
        h = (h ^ word).wrapping_mul(0x0100_0193);
    }
    h
}

#[allow(clippy::too_many_arguments)]
fn update_water_chunks(
    mut commands: Commands,
    sim: Res<Sim>,
    mut water: ResMut<WaterChunks>,
    mut meshes: ResMut<Assets<Mesh>>,
    cam: Query<&Transform, With<MainCamera>>,
    mut first: Local<bool>,
    mut cursor: Local<usize>,
    mut backlog: ResMut<MeshBacklog>,
    mut settled: Local<Option<[(u64, u64); 10]>>,
    mut settled_fog: Local<Option<u64>>,
) {
    backlog.water = true;
    let Some(campos) = cam.iter().next().map(|t| t.translation) else { return };
    let (cols, rows) = chunk_dims(&sim.0);
    if water.slots.len() != cols * rows {
        for slot in water.slots.drain(..) {
            if let Some(e) = slot.entity { commands.entity(e).despawn(); }
        }
        water.slots = (0..cols * rows).map(|_| WSlot::default()).collect();
        *settled = None;
        *settled_fog = None;
        *cursor = 0;
    }
    let s = &sim.0;
    let mut budget = if *first { 10 } else { usize::MAX };
    *first = true;
    let started = std::time::Instant::now();
    let n_chunks = cols * rows;
    let mut rebuilt = false;
    let fog_still = *settled_fog == Some(s.fog.revision);
    let locks = crate::terrain_render::locks_hash(s);
    let stamps = crate::terrain_render::water_stamps(s, locks);
    let still = *settled == Some(stamps);
    for k in 0..n_chunks {
        let idx = (*cursor + k) % n_chunks;
        let (cx, cy) = (idx % cols, idx / cols);
        let slot = &mut water.slots[idx];
        let stamp = match slot.seen {
            Some((stamp, _)) if still => stamp,
            _ => crate::terrain_render::water_stamp(s, cx, cy),
        };
        if slot.seen.map(|seen| seen.0) != Some(stamp) {
            slot.wet = crate::terrain_render::wet_ground(s, cx, cy);
        }
        if !slot.wet && slot.entity.is_none() && slot.seen.map(|seen| seen.0) == Some(stamp) {
            continue;
        }
        let view = match slot.seen {
            Some((_, view)) if fog_still => view,
            _ => (0u8, chunk_fog_hash(s, cx, cy)),
        };
        let step = if slot.wet { 1 } else { crate::terrain_render::lod_step(campos, crate::terrain_render::chunk_centre(s, cx, cy)) };
        let known = slot.seen == Some((stamp, view));
        if known && slot.step == step {
            continue;
        }
        if budget == 0 || (k > 0 && started.elapsed().as_secs_f32() > WATER_REBUILD_BUDGET_S) {
            *cursor = idx;
            return;
        }
        let hash = if known { slot.hash } else { region_hash(s, cx, cy, WATER_PAD, 0, false).max(1) };
        if slot.hash == hash && slot.step == step {
            slot.seen = Some((stamp, view));
            continue;
        }
        budget -= 1;
        rebuilt = true;
        let mesh = build_water_mesh(s, cx, cy, step);
        let material = water.material.clone();
        let slot = &mut water.slots[idx];
        (slot.hash, slot.step, slot.seen) = (hash, step, Some((stamp, view)));
        match (mesh, slot.entity) {
            (Some(m), Some(e)) => {
                slot.mesh = meshes.add(m);
                commands.entity(e).insert(Mesh3d(slot.mesh.clone())).remove::<bevy::camera::primitives::Aabb>();
            }
            (Some(m), None) => {
                slot.mesh = meshes.add(m);
                let origin = chunk_centre(s, cx, cy);
                slot.entity = Some(commands.spawn((WaterSurface, Mesh3d(slot.mesh.clone()), MeshMaterial3d(material), Transform::from_xyz(origin.x, 0.0, origin.z), bevy::light::NotShadowCaster)).id());
            }
            (None, Some(e)) => {
                commands.entity(e).despawn();
                slot.entity = None;
            }
            (None, None) => {}
        }
    }
    *settled = Some(stamps);
    *settled_fog = Some(s.fog.revision);
    backlog.water = rebuilt;
}

fn waterfall_hash(s: &SimState) -> u64 {
    let mut h = 0xcbf29ce484222325u64 ^ s.fog.revision;
    for wf in &s.water.env.water.waterfalls {
        for v in [
            wf.origin_x as u64,
            wf.origin_y as u64,
            wf.landing_x as u64,
            wf.landing_y as u64,
            (wf.crest_z * 20.0) as i32 as u64,
            (wf.landing_z * 20.0) as i32 as u64,
            (wf.discharge_m3_s * 100.0) as u64,
        ] {
            h = (h ^ v).wrapping_mul(0x100000001b3);
        }
    }
    h
}

fn build_waterfalls_mesh(s: &SimState) -> Option<(Vec3, Mesh)> {
    let wfs = &s.water.env.water.waterfalls;
    if wfs.is_empty() {
        return None;
    }
    let mut pos: Vec<[f32; 3]> = Vec::new();
    let mut norm: Vec<[f32; 3]> = Vec::new();
    let mut uv0: Vec<[f32; 2]> = Vec::new();
    let mut uv1: Vec<[f32; 2]> = Vec::new();
    let mut col: Vec<[f32; 4]> = Vec::new();
    let mut idx: Vec<u32> = Vec::new();

    for wf in wfs {
        if wf.drop_m < 0.25 || wf.discharge_m3_s < 1e-3 || crate::fog_render::unexplored(s, (wf.origin_x, wf.origin_y)) {
            continue;
        }
        let dir2 = match wf.dir {
            sim::env::FaceDir::North => Vec2::new(0.0, -1.0),
            sim::env::FaceDir::South => Vec2::new(0.0, 1.0),
            sim::env::FaceDir::West => Vec2::new(-1.0, 0.0),
            sim::env::FaceDir::East => Vec2::new(1.0, 0.0),
        };
        let side2 = Vec2::new(-dir2.y, dir2.x);
        let p0 = crate::flow::cell_xz(&s.height, (wf.origin_x as f32 + 0.5, wf.origin_y as f32 + 0.5)) + dir2 * (CELL_SIZE * 0.42);
        let raw_p1 = crate::flow::cell_xz(&s.height, (wf.landing_x as f32 + 0.5, wf.landing_y as f32 + 0.5));
        let fwd_dist = (raw_p1 - p0).dot(dir2).max(CELL_SIZE * 0.45);
        let p1 = p0 + dir2 * fwd_dist;
        let y0 = wf.crest_z + 0.04;
        let y1 = wf.landing_z - 0.04;
        let dy = (y0 - y1).max(0.25);
        let half_w = (0.36 + (wf.discharge_m3_s * 0.45).sqrt().min(0.48)) * 0.5 * CELL_SIZE;
        let depth_c = (0.28 + wf.discharge_m3_s.sqrt() * 0.28).clamp(0.25, 0.9);
        let speed_v = [dir2.x * 2.6, dir2.y * 2.6];

        const SEGS: usize = 8;
        let base = pos.len() as u32;
        for step in 0..=SEGS {
            let t = step as f32 / SEGS as f32;
            let xz = p0.lerp(p1, t);
            let y = y0 - dy * t * t;
            let tan = Vec3::new(p1.x - p0.x, -2.0 * dy * t, p1.y - p0.y).normalize_or(Vec3::NEG_Y);
            let side3 = Vec3::new(side2.x, 0.0, side2.y);
            let n = side3.cross(tan).normalize_or(Vec3::new(dir2.x, 0.2, dir2.y).normalize());
            let w_t = half_w * (1.0 + 0.28 * t);
            let foam = (0.52 + 0.44 * t * t).clamp(0.45, 0.98);
            for &sgn in &[-1.0f32, 1.0] {
                let p = Vec3::new(xz.x + side2.x * sgn * w_t, y, xz.y + side2.y * sgn * w_t);
                pos.push(p.to_array());
                norm.push(n.to_array());
                uv0.push([sgn * w_t, t * (dy + fwd_dist)]);
                uv1.push(speed_v);
                col.push([depth_c, foam, 0.0, 1.0]);
            }
        }
        for step in 0..SEGS as u32 {
            let a = base + step * 2;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }

        let r = half_w * 1.45;
        let py = wf.landing_z + 0.03;
        let pb = pos.len() as u32;
        pos.push([p1.x, py, p1.y]);
        norm.push([0.0, 1.0, 0.0]);
        uv0.push([p1.x, p1.y]);
        uv1.push(speed_v);
        col.push([depth_c * 0.70, 0.92, 0.0, 1.0]);
        const RIM: u32 = 8;
        for k in 0..RIM {
            let a = k as f32 * std::f32::consts::TAU / RIM as f32;
            let (ca, sa) = (a.cos(), a.sin());
            let px = p1.x + side2.x * ca * r + dir2.x * sa * r * 0.78;
            let pz = p1.y + side2.y * ca * r + dir2.y * sa * r * 0.78;
            pos.push([px, py, pz]);
            norm.push([0.0, 1.0, 0.0]);
            uv0.push([px, pz]);
            uv1.push(speed_v);
            col.push([0.0, 0.0, 0.0, 1.0]);
        }
        for k in 0..RIM {
            idx.extend_from_slice(&[pb, pb + 1 + k, pb + 1 + (k + 1) % RIM]);
        }
    }
    if pos.is_empty() {
        return None;
    }
    let mut c = Vec3::ZERO;
    for p in &pos { c += Vec3::from_array(*p); }
    c /= pos.len() as f32;
    for p in &mut pos {
        p[0] -= c.x;
        p[1] -= c.y;
        p[2] -= c.z;
    }
    Some((
        c,
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, norm)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv0)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, uv1)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
            .with_inserted_indices(Indices::U32(idx)),
    ))
}

fn update_waterfalls(
    mut commands: Commands,
    sim: Res<Sim>,
    time: Res<Time>,
    water: Res<WaterChunks>,
    mut wf: ResMut<WaterfallRender>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut transforms: Query<&mut Transform>,
) {
    let s = &sim.0;
    wf.timer -= time.delta_secs();
    if wf.instance == s.instance && wf.timer > 0.0 {
        return;
    }
    wf.timer = 0.2;
    let hash = waterfall_hash(s);
    if wf.instance == s.instance && wf.hash == hash {
        return;
    }
    wf.instance = s.instance;
    wf.hash = hash;
    match (build_waterfalls_mesh(s), wf.entity) {
        (Some((c, m)), Some(e)) => {
            wf.mesh = meshes.add(m);
            commands.entity(e).insert(Mesh3d(wf.mesh.clone()));
            if let Ok(mut tr) = transforms.get_mut(e) { tr.translation = c; }
        }
        (Some((c, m)), None) => {
            wf.mesh = meshes.add(m);
            wf.entity = Some(
                commands
                    .spawn((
                        WaterSurface,
                        Mesh3d(wf.mesh.clone()),
                        MeshMaterial3d(water.material.clone()),
                        Transform::from_translation(c),
                        bevy::camera::visibility::NoFrustumCulling,
                        bevy::light::NotShadowCaster,
                    ))
                    .id(),
            );
        }
        (None, Some(e)) => {
            commands.entity(e).despawn();
            wf.entity = None;
        }
        (None, None) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_rain_film_suppresses_water_surface_while_deeper_puddle_and_channel_show() {
        let mut s = crate::terrain_render::test_flat_sim(32);
        let i = 16 * 32 + 4;
        for dy in -1isize..=1 {
            for dx in -1isize..=1 {
                let k = (16 + dy) as usize * 32 + (4 + dx) as usize;
                s.world.river[k] = false;
                s.water.riverbed[k] = 0.0;
                s.water.depth[k] = 0.015;
            }
        }
        assert!(!water_surface_shown(&s, 4, 16));
        s.water.depth[i] = 0.05;
        assert!(water_surface_shown(&s, 4, 16));
        s.water.depth[i] = 0.015;
        s.water.riverbed[i] = 0.5;
        assert!(water_surface_shown(&s, 4, 16));
    }
}
