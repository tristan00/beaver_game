use crate::camera::MainCamera;
use crate::state::Sim;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::Indices;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, PrimitiveTopology, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use sim::SimState;

pub const CELL_SIZE: f32 = 1.0;
pub const CHUNK: usize = sim::grid::TILE;
const REBUILD_BUDGET: usize = 10;
const LOD1_DISTANCE: f32 = 150.0;
pub const WET_EPS: f32 = 0.02;

pub struct TerrainRenderPlugin;

#[derive(Component)]
pub struct Terrain;

#[derive(Component)]
pub struct TerrainDetail;

#[derive(Resource, Clone, Copy, Debug)]
pub struct Season {
    pub phase: f32,
}

impl Season {
    pub fn bucket(&self) -> u32 {
        (self.phase * 120.0) as u32
    }
}

impl Plugin for TerrainRenderPlugin {
    fn build(&self, app: &mut App) {
        let start = crate::seasonal::phase(app.world().resource::<Sim>().0.time_days);
        bevy::asset::embedded_asset!(app, "terrain_shadow.wesl");
        app.add_plugins(MaterialPlugin::<TerrainMaterial>::default());
        app.insert_resource(Season { phase: start })
            .init_resource::<TerrainChunks>()
            .init_resource::<GroundTextures>()
            .init_resource::<LensOverlay>()
            .add_systems(Startup, spawn_terrain)
            .add_systems(Update, (update_season, update_sky_and_light, update_ground_textures, update_terrain_chunks).chain().after(crate::sim_driver::step_sim))
            .add_systems(Update, update_lens_overlay.after(update_terrain_chunks).after(crate::hud::HudSet));
    }
}

use crate::palette::{self as pal, mix, rgb, Rgb};
pub fn lin(c: Rgb, a: f32) -> [f32; 4] {
    let l = Color::srgb(c[0], c[1], c[2]).to_linear();
    [l.red, l.green, l.blue, a]
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub grass: Rgb,
    pub grass_light: Rgb,
    pub grass_deep: Rgb,
    pub rock: Rgb,
    pub wetland: Rgb,
    pub snow: Rgb,
    pub sky: Rgb,
    pub sun: Rgb,
    pub sun_lux: f32,
    pub ambient: Rgb,
    pub ambient_lux: f32,
    pub ice: Rgb,
    pub winter: f32,
    pub autumn: f32,
    pub bloom: f32,
}

const GRASS_LIGHT: [Rgb; 4] = [rgb(0xAFD97A), rgb(0x91C66B), rgb(0xD7BC70), rgb(0xB6B9B0)];
const GRASS: [Rgb; 4] = [rgb(0x82BE64), rgb(0x69A65A), rgb(0xB39A59), rgb(0x8C948D)];
const GRASS_DEEP: [Rgb; 4] = [rgb(0x519B58), rgb(0x408568), rgb(0x827F48), rgb(0x626C6A)];
const WETLAND: [Rgb; 4] = [rgb(0x64AD82), rgb(0x4B997E), rgb(0x9C9D59), rgb(0x6B7A7E)];
const SKY: [Rgb; 4] = [rgb(0xA7D9ED), rgb(0x84C6ED), rgb(0xC5D1D9), rgb(0xAAC6DB)];
const SUN: [Rgb; 4] = [pal::SUN, rgb(0xFFF2CC), pal::SUN_AUTUMN, rgb(0xE5EEFF)];
const SUN_LUX: [f32; 4] = [4_800.0, 5_200.0, 4_600.0, 3_800.0];
const AMBIENT: [Rgb; 4] = [[0.92, 0.94, 1.0], [0.90, 0.94, 1.0], [0.98, 0.91, 0.94], [0.86, 0.91, 0.98]];
pub const AMBIENT_LUX: f32 = 1_850.0;

use crate::seasonal::blend as cyc;
use crate::seasonal::smooth;

impl Palette {
    pub fn at(phase: f32) -> Palette {
        let c = |k: &[Rgb; 4]| cyc(k, phase, mix);
        Palette {
            grass: c(&GRASS),
            grass_light: c(&GRASS_LIGHT),
            grass_deep: c(&GRASS_DEEP),
            rock: pal::STONE,
            wetland: c(&WETLAND),
            snow: [0.85, 0.89, 0.93],
            sky: c(&SKY),
            sun: c(&SUN),
            sun_lux: cyc(&SUN_LUX, phase, |a, b, t| a + (b - a) * t),
            ambient: c(&AMBIENT),
            ambient_lux: AMBIENT_LUX,
            ice: [0.43, 0.68, 0.79],
            winter: crate::seasonal::snow(phase),
            autumn: crate::seasonal::autumn(phase),
            bloom: crate::seasonal::bloom(phase),
        }
    }
}

pub(crate) fn update_season(sim: Res<Sim>, mut season: ResMut<Season>) {
    let phase = crate::seasonal::phase(sim.0.time_days);
    let next = Season { phase };
    if next.bucket() != season.bucket() {
        *season = next;
    }
}

#[allow(clippy::too_many_arguments)]
fn update_sky_and_light(
    sim: Res<Sim>,
    season: Res<Season>,
    time: Res<Time>,
    chunks: Res<TerrainChunks>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    mut overcast: Local<Option<f32>>,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut suns: Query<&mut DirectionalLight>,
    mut fogs: Query<&mut DistanceFog, With<MainCamera>>,
) {
    let now = sim.0.water.sky.at(sim.0.time_days);
    let falling = ((now.rain + now.snow) * 1000.0 / 20.0).clamp(0.0, 1.0);
    let target = (now.cloud * 0.75 + falling * 0.25).clamp(0.0, 1.0);
    let was = overcast.unwrap_or(target);
    let k = was + (target - was) * (1.0 - (-time.delta_secs() * 0.6).exp());
    if !season.is_changed() && overcast.is_some_and(|o| (o - k).abs() < 1e-3) {
        return;
    }
    *overcast = Some(k);
    let p = Palette::at(season.phase);
    let grey = [0.62, 0.66, 0.71];
    let sky = mix(p.sky, grey, 0.58 * k);
    let sky_col = Color::srgb(sky[0], sky[1], sky[2]);
    clear.0 = sky_col;
    ambient.color = Color::srgb(p.ambient[0], p.ambient[1], p.ambient[2]);
    ambient.brightness = p.ambient_lux * (1.0 + 0.14 * k);
    for mut s in &mut suns {
        let sun = mix(p.sun, [0.9, 0.92, 0.95], k);
        s.color = Color::srgb(sun[0], sun[1], sun[2]);
        s.illuminance = p.sun_lux * (1.0 - 0.52 * k);
    }
    for mut fog in &mut fogs {
        fog.color = sky_col;
    }
    if let Some(mut m) = materials.get_mut(&chunks.material) {
        m.extension.env = Vec4::new(p.winter, k, 0.0, 0.0);
    }
}

pub fn at(g: &sim::Grid<f32>, x: i32, y: i32) -> f32 {
    let x = x.clamp(0, g.width() as i32 - 1) as usize;
    let y = y.clamp(0, g.height() as i32 - 1) as usize;
    g.as_slice()[y * g.width() + x]
}

pub fn region_hash(s: &SimState, cx: usize, cy: usize, pad: i32, extra: u64, with_veg: bool) -> u64 {
    let extra = extra ^ locks_hash_for(s, cx, cy);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ extra.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let (x0, y0) = ((cx * CHUNK) as i32 - pad, (cy * CHUNK) as i32 - pad);
    let n = CHUNK as i32 + 2 * pad;
    for y in y0..=y0 + n {
        for x in x0..=x0 + n {
            let d = at(&s.water.depth, x, y);
            let dq = if !with_veg {
                (d * 500.0).round() as i32
            } else {
                sim::water::shore_step(d) as i32
            };
            let hq = (at(&s.height, x, y) * 200.0).round() as i32 as u32 as u64;
            let mut v = hq ^ ((dq as u32 as u64) << 32);
            v ^= (at(&s.water.dam_height, x, y).to_bits() as u64).rotate_left(9);
            if with_veg {
                let vq = if d >= 0.03 { 0 } else { (at(&s.forestry.vegetation, x, y) * sim::forestry::COVER_STEPS).round() as i32 };
                v ^= (vq as u32 as u64).rotate_left(17);
                let bq = (at(&s.water.riverbed, x, y) * sim::water::RIVERBED_STEPS).round() as u64;
                v ^= bq.rotate_left(41);
                let fq = (at(&s.forestry.flood_days, x, y) / 3.0).floor() as u64;
                v ^= fq.rotate_left(49);
            } else {
                let ix = x.clamp(0, s.height.width() as i32 - 1) as usize;
                let iy = y.clamp(0, s.height.height() as i32 - 1) as usize;
                let (vx, vy) = *s.water.velocity.get(ix, iy).unwrap();
                v ^= ((vx * 20.0).round() as i32 as u64).rotate_left(13);
                v ^= ((vy * 20.0).round() as i32 as u64).rotate_left(37);
                v ^= ((at(&s.water.ice, x, y) * 100.0).round() as u64).rotate_left(51);
                if crate::fog_render::unexplored(s, (ix, iy)) {
                    v ^= 0x9e37_79b9_7f4a_7c15;
                }
            }
            h = (h ^ v).wrapping_mul(0x100_0000_01b3);
            h ^= h >> 29;
        }
    }
    h
}

pub fn lod_step(cam: Vec3, centre: Vec3) -> usize {
    if cam.distance(centre) > LOD1_DISTANCE { 2 } else { 1 }
}

pub fn wet_ground(s: &SimState, cx: usize, cy: usize) -> bool {
    for y in (cy * CHUNK).saturating_sub(2)..((cy + 1) * CHUNK + 3).min(s.height.height()) {
        for x in (cx * CHUNK).saturating_sub(2)..((cx + 1) * CHUNK + 3).min(s.height.width()) {
            let i = y * s.height.width() + x;
            let bed = (s.water.riverbed.as_slice()[i] * sim::water::RIVERBED_STEPS).round() >= 2.0;
            if sim::water::shore_step(s.water.depth.as_slice()[i]) > 0 || bed || s.water.canal.as_slice()[i] || s.world.river.as_slice()[i] {
                return true;
            }
        }
    }
    false
}

fn fold(h: u64, v: u64) -> u64 {
    let h = (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^ h >> 29
}

macro_rules! stamp_near {
    ($cx:expr, $cy:expr, $($g:expr),+) => {{
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        $( h = fold(fold(h, $g.origin()), $g.tile_stamp($cx, $cy)); )+
        h
    }};
}

pub(crate) type View = (u8, u32);

pub(crate) fn locks_hash(s: &SimState) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for l in sim::locks::built(s) {
        h = fold(h, (l.cell.0 as u64) | ((l.cell.1 as u64) << 20) | ((l.building.0 as u64) << 40));
    }
    h
}

pub(crate) fn locks_hash_for(s: &SimState, cx: usize, cy: usize) -> u64 {
    let (x0, y0) = ((cx * CHUNK).saturating_sub(8), (cy * CHUNK).saturating_sub(8));
    let (x1, y1) = ((cx + 1) * CHUNK + 8, (cy + 1) * CHUNK + 8);
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for l in sim::locks::built(s) {
        if (x0..=x1).contains(&l.cell.0) && (y0..=y1).contains(&l.cell.1) {
            h = fold(h, (l.cell.0 as u64) | ((l.cell.1 as u64) << 20) | ((l.building.0 as u64) << 40));
        }
    }
    h
}

fn ground_stamp(s: &SimState, cx: usize, cy: usize) -> u64 {
    fold(stamp_near!(cx, cy, s.height, s.water.dam_height, s.water.shore, s.forestry.vegetation, s.forestry.flood_days, s.water.riverbed, s.water.canal), locks_hash_for(s, cx, cy))
}

fn ground_stamps(s: &SimState, locks: u64) -> [(u64, u64); 8] {
    [s.height.stamp(), s.water.dam_height.stamp(), s.water.shore.marked_stamp(), s.forestry.vegetation.marked_stamp(), s.forestry.flood_days.stamp(), s.water.riverbed.marked_stamp(), s.water.canal.stamp(), (locks, 0)]
}

pub(crate) fn water_stamp(s: &SimState, cx: usize, cy: usize) -> u64 {
    fold(stamp_near!(cx, cy, s.height, s.water.dam_height, s.water.depth, s.water.velocity, s.water.ice, s.water.shore, s.forestry.flood_days, s.water.riverbed, s.water.canal), locks_hash_for(s, cx, cy))
}

pub(crate) fn water_stamps(s: &SimState, locks: u64) -> [(u64, u64); 10] {
    [s.height.stamp(), s.water.dam_height.stamp(), s.water.depth.marked_stamp(), s.water.velocity.marked_stamp(), s.water.ice.marked_stamp(), s.water.shore.marked_stamp(), s.forestry.flood_days.stamp(), s.water.riverbed.marked_stamp(), s.water.canal.stamp(), (locks, 0)]
}

pub fn chunk_centre(s: &SimState, cx: usize, cy: usize) -> Vec3 {
    let (w, d) = (s.height.width() as f32, s.height.height() as f32);
    Vec3::new(
        (cx * CHUNK) as f32 + CHUNK as f32 / 2.0 + GRID_OFFSET - w / 2.0,
        8.0,
        (cy * CHUNK) as f32 + CHUNK as f32 / 2.0 + GRID_OFFSET - d / 2.0,
    ) * Vec3::new(CELL_SIZE, 1.0, CELL_SIZE)
}

pub const GRID_OFFSET: f32 = 0.5;

pub fn world_pos(s: &SimState, x: i32, y: i32) -> (f32, f32) {
    (
        (x as f32 + GRID_OFFSET - s.height.width() as f32 / 2.0) * CELL_SIZE,
        (y as f32 + GRID_OFFSET - s.height.height() as f32 / 2.0) * CELL_SIZE,
    )
}

pub const CHANNEL_CUT_M: f32 = 0.12;

fn river_cell(s: &SimState, x: i32, y: i32) -> f32 {
    let (w, h) = (s.height.width() as i32, s.height.height() as i32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0.0;
    }
    let i = (y * w + x) as usize;
    if s.water.canal.as_slice()[i] || s.water.dam_height.as_slice()[i] > 0.0 {
        return 0.0;
    }
    let wear = smooth(0.18, 0.65, s.water.riverbed.as_slice()[i]);
    let tagged = if s.world.river.as_slice()[i] { 0.55 } else { 0.0 };
    wear.max(tagged)
}

pub fn blur8(f: impl Fn(i32, i32) -> f32, x: i32, y: i32) -> f32 {
    0.45 * f(x, y)
        + 0.095 * (f(x - 1, y) + f(x + 1, y) + f(x, y - 1) + f(x, y + 1))
        + 0.0425 * (f(x - 1, y - 1) + f(x + 1, y - 1) + f(x - 1, y + 1) + f(x + 1, y + 1))
}

pub fn blur_field(src: &Field, cx: usize, cy: usize) -> Field {
    let p1 = Field::new(cx, cy, |x, y| blur8(|i, j| src.get(i, j), x, y));
    Field::new(cx, cy, |x, y| blur8(|i, j| p1.get(i, j), x, y))
}

pub fn warp_amp_field(s: &SimState, cx: usize, cy: usize) -> Option<Field> {
    let (x0, y0) = ((cx * CHUNK).saturating_sub(Field::PAD as usize), (cy * CHUNK).saturating_sub(Field::PAD as usize));
    let (x1, y1) = (((cx + 1) * CHUNK + Field::PAD as usize + 1).min(s.height.width()), ((cy + 1) * CHUNK + Field::PAD as usize + 1).min(s.height.height()));
    let mut any = false;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = y * s.height.width() + x;
            if s.water.canal.as_slice()[i] || s.water.dam_height.as_slice()[i] > 0.0 {
                any = true;
                break;
            }
        }
        if any { break; }
    }
    if !any {
        return None;
    }
    let raw = Field::new(cx, cy, |x, y| {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = ((x + dx).clamp(0, s.height.width() as i32 - 1) as usize, (y + dy).clamp(0, s.height.height() as i32 - 1) as usize);
                let i = ny * s.height.width() + nx;
                if s.water.canal.as_slice()[i] || s.water.dam_height.as_slice()[i] > 0.0 {
                    return 0.0;
                }
            }
        }
        1.0
    });
    Some(Field::new(cx, cy, |x, y| blur8(|i, j| raw.get(i, j), x, y)))
}

pub fn river_warp(x: f32, y: f32, amp: f32) -> (f32, f32) {
    if amp <= 0.0 {
        return (x, y);
    }
    let wx = (patch_noise(x, y, 4.5, 21) * 0.36 + patch_noise(x, y, 2.1, 22) * 0.14) * amp;
    let wy = (patch_noise(x, y, 4.5, 23) * 0.36 + patch_noise(x, y, 2.1, 24) * 0.14) * amp;
    (x + wx, y + wy)
}

fn river_mask(s: &SimState, x: i32, y: i32) -> f32 {
    blur8(|i, j| river_cell(s, i, j), x, y)
}

fn cut_of_mask(m: f32) -> f32 {
    CHANNEL_CUT_M * smooth(0.16, 0.45, m)
}

pub fn channel_cut(s: &SimState, x: i32, y: i32) -> f32 {
    cut_of_mask(river_mask(s, x, y))
}

pub fn bilinear(f: impl Fn(i32, i32) -> f32, x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (x - ix as f32, y - iy as f32);
    let top = f(ix, iy) + (f(ix + 1, iy) - f(ix, iy)) * u;
    let bot = f(ix, iy + 1) + (f(ix + 1, iy + 1) - f(ix, iy + 1)) * u;
    top + (bot - top) * v
}

fn tri_interp(a: f32, b: f32, c: f32, e: f32, u: f32, v: f32, ae: bool) -> f32 {
    if ae {
        if u >= v { a + u * (b - a) + v * (e - b) } else { a + v * (c - a) + u * (e - c) }
    } else if u + v <= 1.0 {
        a + u * (b - a) + v * (c - a)
    } else {
        e + (1.0 - u) * (c - e) + (1.0 - v) * (b - e)
    }
}

pub fn ground_at(s: &SimState, x: i32, y: i32) -> f32 {
    at(&s.height, x, y) - channel_cut(s, x, y)
}

pub fn split_ae(a: f32, b: f32, c: f32, e: f32) -> bool {
    a + e < b + c - 1e-4
}

pub fn chunk_dims(s: &SimState) -> (usize, usize) {
    (s.height.width().div_ceil(CHUNK), s.height.height().div_ceil(CHUNK))
}

pub fn max_height(s: &SimState) -> f32 {
    s.height.as_slice().iter().cloned().fold(1.0, f32::max)
}

pub fn min_height(s: &SimState) -> f32 {
    s.height.as_slice().iter().cloned().fold(f32::MAX, f32::min).min(max_height(s) - 0.5)
}

pub const WATER_LENS: u8 = 1;
pub const ECOLOGY_LENS: u8 = 3;
pub const ELEVATION_LENS: u8 = 4;
pub const ECOLOGY_RADIUS: usize = 3;

type EcologyKey = (u64, i64, usize, u64, Option<sim::fields::Species>);
type SpeciesCells = std::collections::BTreeMap<sim::fields::Species, Vec<(usize, u32)>>;

#[derive(Default)]
struct EcologyField {
    key: Option<EcologyKey>,
    size: usize,
    dominant: Vec<Option<sim::fields::Species>>,
    cover: Vec<f32>,
}

fn box_blur_1d(src: &[u32], dst: &mut [u32], n: usize, r: usize, horizontal: bool) {
    for a in 0..n {
        let mut acc = 0u32;
        for b in 0..=r.min(n - 1) {
            acc += if horizontal { src[a * n + b] } else { src[b * n + a] };
        }
        for b in 0..n {
            let idx = if horizontal { a * n + b } else { b * n + a };
            dst[idx] = acc;
            if b + r + 1 < n {
                acc += if horizontal { src[a * n + b + r + 1] } else { src[(b + r + 1) * n + a] };
            }
            if b >= r {
                acc -= if horizontal { src[a * n + b - r] } else { src[(b - r) * n + a] };
            }
        }
    }
}

impl EcologyField {
    fn samples(s: &SimState, only: Option<sim::fields::Species>) -> SpeciesCells {
        let n = s.world.size;
        let mut by_sp = SpeciesCells::new();
        for r in s.resources.items() {
            let Some(sp) = sim::fields::Species::of_resource(r) else { continue };
            if only.is_some_and(|p| p != sp) || r.cell.0 >= n || r.cell.1 >= n {
                continue;
            }
            let w = if sp.is_tree() { 10u32 } else { 12u32 };
            by_sp.entry(sp).or_default().push((r.cell.1 * n + r.cell.0, w));
        }
        by_sp
    }

    fn build(key: EcologyKey, n: usize, by_sp: SpeciesCells) -> Self {
        let len = n * n;
        let mut best_sp = vec![None; len];
        let mut best_val = vec![0u32; len];
        let mut buf_a = vec![0u32; len];
        let mut buf_b = vec![0u32; len];
        for (sp, cells) in by_sp {
            buf_a.fill(0);
            for (idx, w) in cells {
                buf_a[idx] += w;
            }
            box_blur_1d(&buf_a, &mut buf_b, n, 2, true);
            box_blur_1d(&buf_b, &mut buf_a, n, 2, false);
            box_blur_1d(&buf_a, &mut buf_b, n, 2, true);
            box_blur_1d(&buf_b, &mut buf_a, n, 2, false);
            for i in 0..len {
                let v = buf_a[i];
                if v >= 80 && v > best_val[i] {
                    best_val[i] = v;
                    best_sp[i] = Some(sp);
                }
            }
        }
        let cover = best_val.into_iter().map(|v| if v >= 80 { ((v - 80) as f32 / 600.0).clamp(0.0, 1.0) } else { 0.0 }).collect();
        Self { size: n, dominant: best_sp, cover, key: Some(key) }
    }

    fn at(&self, x: i32, y: i32) -> (Option<sim::fields::Species>, f32) {
        if self.size == 0 {
            return (None, 0.0);
        }
        let cx = x.clamp(0, self.size as i32 - 1) as usize;
        let cy = y.clamp(0, self.size as i32 - 1) as usize;
        let i = cy * self.size + cx;
        (self.dominant[i], self.cover[i])
    }
}

pub fn elevation_ramp(t: f32) -> Rgb {
    const STOPS: [Rgb; 4] = [[0.25, 0.36, 0.39], [0.45, 0.57, 0.47], [0.76, 0.71, 0.53], [0.96, 0.92, 0.80]];
    let t = t.clamp(0.0, 1.0) * (STOPS.len() - 1) as f32;
    let i = (t.floor() as usize).min(STOPS.len() - 2);
    mix(STOPS[i], STOPS[i + 1], t - i as f32)
}

pub const ELEVATION_WATER: Rgb = [0.31, 0.56, 0.86];

pub const DEPOSIT_LENS: u8 = 5;
pub const RAFT_LENS: u8 = 6;
pub const GROUNDWATER_LENS: u8 = 7;
pub const SOIL_LENS: u8 = 8;
pub const EROSION_LENS: u8 = 9;
pub const RAFT_OK_COL: Rgb = [0.16, 0.72, 0.80];
pub const RAFT_SHALLOW_COL: Rgb = [0.90, 0.64, 0.20];
pub const RAFT_FROZEN_COL: Rgb = [0.70, 0.84, 0.96];
pub const GW_DRY_COL: Rgb = [0.84, 0.77, 0.61];
pub const GW_DAMP_COL: Rgb = [0.54, 0.72, 0.56];
pub const GW_MOIST_COL: Rgb = [0.24, 0.64, 0.68];
pub const GW_SAT_COL: Rgb = [0.16, 0.50, 0.80];
pub const GW_SPRING_COL: Rgb = [0.18, 0.94, 0.90];
pub const GW_WATER_COL: Rgb = [0.16, 0.34, 0.58];
pub const SOIL_GRAVEL_COL: Rgb = [0.58, 0.62, 0.68];
pub const SOIL_SAND_COL: Rgb = [0.86, 0.76, 0.46];
pub const SOIL_CLAY_COL: Rgb = [0.76, 0.40, 0.26];
pub const SOIL_MUD_COL: Rgb = [0.46, 0.30, 0.18];
pub const SOIL_BEDROCK_COL: Rgb = [0.28, 0.30, 0.34];
pub const EROSION_SCOUR_COL: Rgb = [0.96, 0.18, 0.36];
pub const EROSION_CUT_COL: Rgb = [0.84, 0.28, 0.20];
pub const EROSION_SILT_COL: Rgb = [0.92, 0.78, 0.24];
pub const EROSION_SUSP_COL: Rgb = [0.45, 0.76, 0.72];
pub const EROSION_ARMOR_COL: Rgb = [0.42, 0.72, 0.68];
pub const SHORE_DEPTH: f32 = sim::buildings::WET_DEPTH;
pub const BED_FILM: f32 = 0.003;

pub fn underwater_deposit(s: &SimState, r: &sim::resources::Resource) -> bool {
    r.kind.aquatic() && at(&s.water.depth, r.cell.0 as i32, r.cell.1 as i32) > BED_FILM
}

pub fn deposit_color(k: sim::resources::ResourceKind) -> Rgb {
    k.row().lens_colour
}

pub fn shown_deposits(s: &SimState) -> impl Iterator<Item = &sim::resources::Resource> {
    s.resources.items().iter().filter(|r| r.has_yield())
}

fn noise(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x85eb_ca6b) ^ (y as u32).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65535.0 * 2.0 - 1.0
}

const GRADE_MID: f32 = 0.58;
const GRADE_PATCH: f32 = 1.3;
const GRADE_SUN: f32 = 1.2;

#[derive(Default)]
struct Slot {
    entity: Option<Entity>,
    detail_entity: Option<Entity>,
    hash: u64,
    step: usize,
    seen: Option<(u64, u32)>,
    wet: bool,
    detail: bool,
}

#[derive(Resource, Default)]
pub struct TerrainChunks {
    slots: Vec<Slot>,
    material: Handle<TerrainMaterial>,
}

#[derive(Resource, Default)]
pub struct GroundTextures {
    pub ground: Handle<Image>,
    pub strata: Handle<Image>,
    dims: (usize, usize),
    instance: u64,
    ground_key: [(u64, u64); 4],
    strata_key: ((u64, u64), u64),
    next_paint: f32,
    row: usize,
    pending: [bool; 2],
    buffers: [Vec<u8>; 2],
}

fn map_image(w: usize, d: usize, format: TextureFormat) -> Image {
    let mut img = Image::new_fill(
        Extent3d { width: w.max(1) as u32, height: d.max(1) as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0; 4],
        format,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    img
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
pub(crate) fn cell_flow_wear(s: &SimState, i: usize) -> f32 {
    let mut w = s.water.riverbed.as_slice()[i];
    if s.world.river.as_slice()[i] {
        w = w.max(0.65);
    }
    if s.water.canal.as_slice()[i] {
        w = w.max(0.9);
    }
    w.clamp(0.0, 1.0)
}

#[inline]
pub(crate) fn cell_flood_maturity(s: &SimState, i: usize) -> f32 {
    if s.water.lake_level.as_slice()[i].is_finite() && s.water.depth.as_slice()[i] > 0.02 {
        return 1.0;
    }
    ((s.forestry.flood_days.as_slice()[i] - 0.5) / 13.5).clamp(0.0, 1.0)
}

fn paint_ground_tex(s: &SimState, data: &mut [u8], cells: std::ops::Range<usize>) {
    let depths = s.water.depth.as_slice();
    let springs = &s.water.env.groundwater.spring_rate;
    for i in cells {
        let d = depths[i];
        let wear = cell_flow_wear(s, i);
        let flood = cell_flood_maturity(s, i);
        let surf_wet = smooth(0.0015, 0.035, d);
        let receded = if d <= 0.002 { (flood * 0.65).min(0.60) } else { 0.0 };
        let spring = if springs.get(i).copied().unwrap_or(0.0) > 1.0e-7 { 0.55 } else { 0.0 };
        let wet = surf_wet.max(receded).max(spring).clamp(0.0, 1.0);
        let depth_n = (d / 0.85).clamp(0.0, 1.0);
        let p = i * 4;
        data[p] = to_u8(wear);
        data[p + 1] = to_u8(flood);
        data[p + 2] = to_u8(wet);
        data[p + 3] = to_u8(depth_n);
    }
}

fn paint_strata_tex(s: &SimState, data: &mut [u8], cells: std::ops::Range<usize>) {
    let st = &s.water.env.strata;
    for i in cells {
        let tot = st.total_soil(i);
        let cover = smooth(0.02, 0.14, tot);
        let act = st.active_thickness(i).max(1.0e-5);
        let p = i * 4;
        data[p] = to_u8(st.active[0][i] / act * cover);
        data[p + 1] = to_u8(st.active[1][i] / act * cover);
        data[p + 2] = to_u8(st.active[2][i] / act * cover);
        data[p + 3] = to_u8(st.active[3][i] / act * cover);
    }
}

fn paint_rows(row: &mut usize, height: usize, mut paint: impl FnMut(usize)) -> bool {
    let started = std::time::Instant::now();
    while *row < height {
        paint(*row);
        *row += 1;
        if *row < height && started.elapsed().as_micros() >= 1000 { return false; }
    }
    true
}

impl GroundTextures {
    fn refresh(&mut self, s: &SimState, now: f32, images: &mut Assets<Image>) {
        let (w, h) = (s.height.width(), s.height.height());
        let reset = self.dims != (w, h) || self.instance != s.instance;
        if reset || self.row == 0 {
            if !reset && now < self.next_paint { return; }
            let ground = [s.water.depth.marked_stamp(), s.water.riverbed.marked_stamp(), s.forestry.flood_days.stamp(), s.water.canal.stamp()];
            let strata = (s.height.stamp(), s.water.revision);
            self.pending = [reset || self.ground_key != ground, reset || self.strata_key != strata];
            if self.pending == [false; 2] { return; }
            (self.dims, self.instance, self.ground_key, self.strata_key) = ((w, h), s.instance, ground, strata);
            self.next_paint = now + 0.15;
            self.row = 0;
            if reset {
                for buffer in &mut self.buffers { buffer.resize(w * h * 4, 0); }
            }
        }
        let [ground, strata] = &mut self.buffers;
        let done = paint_rows(&mut self.row, h, |y| {
            let cells = y * w..(y + 1) * w;
            if self.pending[0] { paint_ground_tex(s, ground, cells.clone()); }
            if self.pending[1] { paint_strata_tex(s, strata, cells); }
        });
        if !done { return; }
        for (i, handle) in [&self.ground, &self.strata].into_iter().enumerate() {
            if self.pending[i] && let Some(mut img) = images.get_mut(handle) {
                if (img.width() as usize, img.height() as usize) != (w, h) { *img = map_image(w, h, TextureFormat::Rgba8Unorm); }
                std::mem::swap(img.data.as_mut().unwrap(), &mut self.buffers[i]);
            }
        }
        self.row = 0;
    }
}

fn update_ground_textures(time: Res<Time>, sim: Res<Sim>, mut gt: ResMut<GroundTextures>, mut images: ResMut<Assets<Image>>) {
    gt.refresh(&sim.0, time.elapsed_secs(), &mut images);
}

#[derive(Resource, Default)]
pub struct LensOverlay {
    tex: Handle<Image>,
    dims: (usize, usize),
    instance: u64,
    last_lens: u8,
    last_only: Option<sim::fields::Species>,
    last_stamp: u64,
    next_paint: f32,
    painting: Option<LensPaint>,
    growing: Option<bevy::tasks::Task<EcologyField>>,
    ecology: EcologyField,
    ready: bool,
}

pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, PlumShadow>;

pub const SHADOW_BLEND: f32 = pal::SHADOW_MIX;
const SHADOW_EDGE: [f32; 2] = [0.22, 0.78];
const LIGHT_RELIEF: f32 = 0.78;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct PlumShadow {
    #[uniform(100)]
    pub plum: Vec4,
    #[uniform(100)]
    pub edge: Vec4,
    #[uniform(100)]
    pub env: Vec4,
    #[uniform(100)]
    pub lens_info: Vec4,
    #[texture(101)]
    #[sampler(102)]
    pub lens_tex: Handle<Image>,
    #[texture(103)]
    #[sampler(104)]
    pub ground_tex: Handle<Image>,
    #[texture(105)]
    #[sampler(106)]
    pub strata_tex: Handle<Image>,
}

impl Default for PlumShadow {
    fn default() -> Self {
        let p = pal::PLUM;
        PlumShadow {
            plum: Vec4::new(p[0], p[1], p[2], SHADOW_BLEND),
            edge: Vec4::new(SHADOW_EDGE[0], SHADOW_EDGE[1], 0.0, LIGHT_RELIEF),
            env: Vec4::ZERO,
            lens_info: Vec4::ZERO,
            lens_tex: Handle::default(),
            ground_tex: Handle::default(),
            strata_tex: Handle::default(),
        }
    }
}

impl MaterialExtension for PlumShadow {
    fn fragment_shader() -> ShaderRef {
        "embedded://beaver_colony/terrain_shadow.wesl".into()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_terrain(
    mut commands: Commands,
    sim: Res<Sim>,
    mut chunks: ResMut<TerrainChunks>,
    mut gt: ResMut<GroundTextures>,
    mut overlay: ResMut<LensOverlay>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    season: Res<Season>,
    cam: Query<&Transform, With<MainCamera>>,
) {
    let (mw, md) = (sim.0.height.width(), sim.0.height.height());
    let tex = images.add(map_image(mw, md, TextureFormat::Rgba8UnormSrgb));
    gt.ground = images.add(map_image(mw, md, TextureFormat::Rgba8Unorm));
    gt.strata = images.add(map_image(mw, md, TextureFormat::Rgba8Unorm));
    loop {
        gt.refresh(&sim.0, 0.0, &mut images);
        if gt.row == 0 { break; }
    }
    overlay.tex = tex.clone();
    overlay.dims = (mw, md);
    overlay.instance = 0;
    overlay.last_lens = 0;
    let mut ext = PlumShadow::default();
    ext.env.x = Palette::at(season.phase).winter;
    ext.lens_info = Vec4::new(0.0, mw as f32 * CELL_SIZE, md as f32 * CELL_SIZE, 0.0);
    ext.lens_tex = tex;
    ext.ground_tex = gt.ground.clone();
    ext.strata_tex = gt.strata.clone();
    chunks.material = materials.add(TerrainMaterial {
        base: StandardMaterial { perceptual_roughness: 1.0, reflectance: 0.05, ..default() },
        extension: ext,
    });
    let (w, d) = (mw as f32 * CELL_SIZE / 2.0, md as f32 * CELL_SIZE / 2.0);
    let slab = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[-w, -2.5, -d], [w, -2.5, -d], [w, -2.5, d], [-w, -2.5, d]])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, -1.0, 0.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0, 0.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![lin([0.45, 0.38, 0.30], 1.0); 4])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    commands.spawn((Terrain, bevy::camera::visibility::NoFrustumCulling, Mesh3d(meshes.add(slab)), MeshMaterial3d(chunks.material.clone())));
    let (cols, rows) = chunk_dims(&sim.0);
    chunks.slots = (0..cols * rows).map(|_| Slot::default()).collect();
    let campos = cam.iter().next().map(|t| t.translation).unwrap_or(Vec3::new(0.0, 100.0, 100.0));
    let maxh = max_height(&sim.0);
    let bucket = season.bucket();
    for idx in 0..cols * rows {
        let (cx, cy) = (idx % cols, idx / cols);
        let slot = &mut chunks.slots[idx];
        slot.wet = wet_ground(&sim.0, cx, cy);
        let centre = chunk_centre(&sim.0, cx, cy);
        slot.step = if slot.wet { 1 } else { lod_step(campos, centre) };
        slot.detail = campos.distance_squared(centre) < 60.0 * 60.0;
        slot.hash = region_hash(&sim.0, cx, cy, 2, bucket as u64, true);
        slot.seen = Some((ground_stamp(&sim.0, cx, cy), bucket));
        build_chunk(&mut commands, &mut chunks, &mut meshes, &sim.0, &season, cx, cy, cols, maxh);
    }
}

#[allow(clippy::too_many_arguments)]
fn build_chunk(
    commands: &mut Commands,
    chunks: &mut TerrainChunks,
    meshes: &mut Assets<Mesh>,
    s: &SimState,
    season: &Season,
    cx: usize,
    cy: usize,
    cols: usize,
    maxh: f32,
) {
    let idx = cy * cols + cx;
    let material = chunks.material.clone();
    let slot = &mut chunks.slots[idx];
    let (mesh, detail) = build_chunk_mesh(s, &Palette::at(season.phase), cx, cy, slot.step, slot.detail, maxh);
    let surface = Mesh3d(meshes.add(mesh));
    if let Some(e) = slot.entity {
        commands.entity(e).insert(surface).remove::<bevy::camera::primitives::Aabb>();
    } else {
        slot.entity = Some(commands.spawn((surface, MeshMaterial3d(material.clone()))).id());
    }
    match (detail, slot.detail_entity) {
        (Some(dm), Some(e)) => {
            commands.entity(e).insert(Mesh3d(meshes.add(dm))).remove::<bevy::camera::primitives::Aabb>();
        }
        (Some(dm), None) => {
            slot.detail_entity = Some(commands.spawn((TerrainDetail, Mesh3d(meshes.add(dm)), MeshMaterial3d(material), bevy::light::NotShadowCaster)).id());
        }
        (None, Some(e)) => {
            commands.entity(e).despawn();
            slot.detail_entity = None;
        }
        (None, None) => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn update_terrain_chunks(
    mut commands: Commands,
    sim: Res<Sim>,
    season: Res<Season>,
    mut chunks: ResMut<TerrainChunks>,
    mut meshes: ResMut<Assets<Mesh>>,
    cam: Query<&Transform, With<MainCamera>>,
    mut cursor: Local<usize>,
    mut settled: Local<Option<[(u64, u64); 8]>>,
) {
    let Some(campos) = cam.iter().next().map(|t| t.translation) else { return };
    let (cols, rows) = chunk_dims(&sim.0);
    if chunks.slots.len() != cols * rows {
        for slot in chunks.slots.drain(..) {
            if let Some(e) = slot.entity { commands.entity(e).despawn(); }
            if let Some(e) = slot.detail_entity { commands.entity(e).despawn(); }
        }
        chunks.slots = (0..cols * rows).map(|_| Slot::default()).collect();
        *settled = None;
        *cursor = 0;
    }
    let s = &sim.0;
    let bucket = season.bucket();
    let locks = locks_hash(s);
    let stamps = ground_stamps(s, locks);
    let still = *settled == Some(stamps);
    let mut budget = REBUILD_BUDGET;
    let started = std::time::Instant::now();
    let total = cols * rows;
    let mut maxh = None;
    for k in 0..total {
        let idx = (*cursor + k) % total;
        let (cx, cy) = (idx % cols, idx / cols);
        let slot = &mut chunks.slots[idx];
        let stamp = match slot.seen {
            Some((stamp, _)) if still => stamp,
            _ => ground_stamp(s, cx, cy),
        };
        if slot.seen.map(|seen| seen.0) != Some(stamp) {
            slot.wet = wet_ground(s, cx, cy);
        }
        let centre = chunk_centre(s, cx, cy);
        let step = if slot.wet { 1 } else { lod_step(campos, centre) };
        let detail = campos.distance_squared(centre) < if slot.detail { 68.0 * 68.0 } else { 60.0 * 60.0 };
        let same_lod = slot.step == step && slot.detail == detail;
        let known = slot.seen == Some((stamp, bucket));
        if known && same_lod {
            continue;
        }
        if budget == 0 || (k > 0 && started.elapsed().as_micros() >= 1500) {
            *cursor = idx;
            return;
        }
        let hash = if known { slot.hash } else { region_hash(s, cx, cy, 2, bucket as u64, true) };
        if slot.entity.is_some() && slot.hash == hash && same_lod {
            slot.seen = Some((stamp, bucket));
            continue;
        }
        budget -= 1;
        slot.detail = detail;
        (slot.hash, slot.step, slot.seen) = (hash, step, Some((stamp, bucket)));
        let maxh = *maxh.get_or_insert_with(|| max_height(s));
        build_chunk(&mut commands, &mut chunks, &mut meshes, s, &season, cx, cy, cols, maxh);
    }
    *settled = Some(stamps);
}

fn lens_stamp(s: &SimState, lens: u8) -> u64 {
    let mut h = fold(s.instance, lens as u64);
    let hs = s.height.stamp();
    h = fold(h, hs.0 ^ hs.1);
    match lens {
        WATER_LENS => {
            let ds = s.water.depth.marked_stamp();
            fold(fold(h, ds.0 ^ ds.1), locks_hash(s))
        }
        RAFT_LENS => {
            let ds = s.water.depth.marked_stamp();
            let is = s.water.ice.marked_stamp();
            fold(fold(fold(h, ds.0 ^ ds.1), is.0 ^ is.1), locks_hash(s))
        }
        ECOLOGY_LENS => {
            let ds = s.water.depth.marked_stamp();
            fold(fold(fold(h, ds.0 ^ ds.1), s.fields.revision), s.time_days.floor() as u64 ^ (s.resources.items().len() as u64).rotate_left(32))
        }
        DEPOSIT_LENS => fold(fold(h, s.resources.items().len() as u64), (s.time_days * 4.0) as u64),
        GROUNDWATER_LENS | SOIL_LENS | EROSION_LENS => fold(fold(h, s.water.revision), (s.time_days * 4.0) as u64),
        _ => h,
    }
}

#[allow(clippy::too_many_arguments)]
fn update_lens_overlay(
    time: Res<Time>,
    sim: Res<Sim>,
    active: Res<crate::hud::ActiveLens>,
    hud: Res<crate::hud::HudState>,
    chunks: Res<TerrainChunks>,
    mut overlay: ResMut<LensOverlay>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    added_detail: Query<(), Added<TerrainDetail>>,
    mut detail_vis: Query<&mut Visibility, With<TerrainDetail>>,
    mut last_detail: Local<Option<bool>>,
) {
    let s = &sim.0;
    let lens = active.0.code();
    let show_detail = lens == 0 && hud.tool == crate::hud::Tool::None;
    if *last_detail != Some(show_detail) || !added_detail.is_empty() {
        *last_detail = Some(show_detail);
        let want = if show_detail { Visibility::Inherited } else { Visibility::Hidden };
        for mut v in &mut detail_vis {
            v.set_if_neq(want);
        }
    }
    let (w, d) = (s.height.width(), s.height.height());
    let only = hud.ecology_only;
    let switched = overlay.last_lens != lens || overlay.last_only != only || overlay.dims != (w, d) || overlay.instance != s.instance;
    if switched {
        overlay.painting = None;
        overlay.growing = None;
        overlay.ready = false;
        overlay.last_lens = lens;
        overlay.last_only = only;
        overlay.dims = (w, d);
        overlay.instance = s.instance;
    }
    if let Some(task) = &mut overlay.growing
        && let Some(field) = bevy::tasks::block_on(bevy::tasks::futures_lite::future::poll_once(task))
    {
        overlay.ecology = field;
        overlay.growing = None;
    }
    let overlay = &mut *overlay;
    let now = time.elapsed_secs();
    if lens != 0 && overlay.painting.is_none() && (!overlay.ready || now >= overlay.next_paint) {
        let stamp = lens_stamp(s, lens);
        if !overlay.ready || overlay.last_stamp != stamp {
            overlay.last_stamp = stamp;
            overlay.next_paint = now + 0.25;
            if lens == ECOLOGY_LENS {
                let key = (s.instance, s.time_days.floor() as i64, s.resources.items().len(), s.fields.revision, only);
                if overlay.ecology.key != Some(key) {
                    let samples = EcologyField::samples(s, only);
                    overlay.growing = Some(bevy::tasks::AsyncComputeTaskPool::get().spawn(async move {
                        EcologyField::build(key, w, samples)
                    }));
                }
            }
            overlay.painting = Some(LensPaint::new(s, lens));
        }
    }
    if overlay.growing.is_none() && let Some(paint) = &mut overlay.painting
        && paint.advance(s, lens, &overlay.ecology) && let Some(mut img) = images.get_mut(&overlay.tex)
    {
        *img = overlay.painting.take().unwrap().image;
        overlay.ready = true;
    }
    let want_info = Vec4::new(if overlay.ready { 1.0 } else { 0.0 }, w as f32 * CELL_SIZE, d as f32 * CELL_SIZE, 0.0);
    if materials.get(&chunks.material).is_some_and(|m| m.extension.lens_info != want_info) {
        materials.get_mut(&chunks.material).unwrap().extension.lens_info = want_info;
    }
}

struct LensPaint {
    image: Image,
    range: (f32, f32),
    locks: Vec<bool>,
    strata: Vec<(sim::jobs::Job, Rgb)>,
    row: usize,
}

impl LensPaint {
    fn new(s: &SimState, lens: u8) -> Self {
        let (w, d) = (s.height.width(), s.height.height());
        let mut locks = Vec::new();
        if lens == WATER_LENS {
            locks.resize(w * d, false);
            for l in sim::locks::built(s) {
                for (x, y) in sim::locks::lock_cells(s, &l) {
                    if x < w && y < d { locks[y * w + x] = true; }
                }
            }
        }
        let strata = if lens == DEPOSIT_LENS {
            sim::jobs::Job::all().filter_map(|j| j.strata().map(|st| (j, st.lens_colour))).collect()
        } else { Vec::new() };
        Self { image: map_image(w, d, TextureFormat::Rgba8UnormSrgb), range: terrain_range(s, lens), locks, strata, row: 0 }
    }

    fn advance(&mut self, s: &SimState, lens: u8, ecology: &EcologyField) -> bool {
        let data = self.image.data.as_mut().unwrap();
        let put = |buf: &mut [u8], i: usize, c: Rgb| {
            buf[4 * i..4 * i + 4].copy_from_slice(&[to_u8(c[0]), to_u8(c[1]), to_u8(c[2]), 255]);
        };
        let (w, d) = (s.height.width(), s.height.height());
        let (lo, hi) = self.range;
        let done = paint_rows(&mut self.row, d, |row| {
            let y = row as i32;
            for x in 0..w as i32 {
                let i = row * w + x as usize;
                let c = match lens {
                    ECOLOGY_LENS => ecology_lens_color(s, hi, x, y, ecology),
                    ELEVATION_LENS => elevation_color(s, lo, hi, x, y),
                    WATER_LENS => water_lens_color(s, hi, x, y, self.locks[i]),
                    RAFT_LENS => raft_lens_color(s, hi, x, y),
                    GROUNDWATER_LENS => groundwater_lens_color(s, x, y),
                    SOIL_LENS => soil_lens_color(s, x, y),
                    EROSION_LENS => erosion_lens_color(s, hi, x, y),
                    _ => {
                        let base = lens_color(s, hi, x, y);
                        let mut best = (0.0, base);
                        for &(role, col) in &self.strata {
                            let amt = sim::agents::strata_raw_amount(s, (x as usize, row), role);
                            let weight = (amt / 6.0).clamp(0.35, 1.0);
                            if amt > 0.0 && weight > best.0 { best = (weight, col); }
                        }
                        mix(base, best.1, best.0)
                    }
                };
                put(data, i, c);
            }
        });
        if !done { return false; }
        if lens == DEPOSIT_LENS {
            for r in shown_deposits(s) {
                if r.cell.0 < w && r.cell.1 < d {
                    put(data, r.cell.1 * w + r.cell.0, deposit_color(r.kind));
                }
            }
        }
        true
    }
}

const STONE_SHADE_ALBEDO: Rgb = rgb(0x8C8290);

fn patch_noise(x: f32, y: f32, scale: f32, seed: i32) -> f32 {
    let (fx, fy) = (x / scale, y / scale);
    let (ix, iy) = (fx.floor(), fy.floor());
    let (tx, ty) = (smooth(0.0, 1.0, fx - ix), smooth(0.0, 1.0, fy - iy));
    let n = |dx: i32, dy: i32| noise(ix as i32 + dx + seed * 131, iy as i32 + dy - seed * 17);
    let top = n(0, 0) + (n(1, 0) - n(0, 0)) * tx;
    let bot = n(0, 1) + (n(1, 1) - n(0, 1)) * tx;
    top + (bot - top) * ty
}

fn sobel_gradient(h: impl Fn(i32, i32) -> f32, st: i32) -> (f32, f32) {
    let gx = (h(1, -1) - h(-1, -1) + 2.0 * (h(1, 0) - h(-1, 0)) + h(1, 1) - h(-1, 1)) / 8.0;
    let gz = (h(-1, 1) - h(-1, -1) + 2.0 * (h(0, 1) - h(0, -1)) + h(1, 1) - h(1, -1)) / 8.0;
    (gx / (st as f32 * CELL_SIZE), gz / (st as f32 * CELL_SIZE))
}

fn smooth_gradient(s: &SimState, x: i32, y: i32, st: i32) -> (f32, f32) {
    sobel_gradient(|dx, dy| at(&s.height, x + dx * st, y + dy * st), st)
}

fn slope_at(s: &SimState, x: i32, y: i32) -> f32 {
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    (gx * gx + gz * gz).sqrt()
}

pub fn rock_weight(slope: f32) -> f32 {
    if slope <= pal::ROCK_SLOPE_MIN {
        return 0.0;
    }
    smooth(pal::ROCK_SLOPE_MIN, pal::ROCK_SLOPE_MIN + pal::ROCK_SLOPE_BLEND, slope)
}

fn ecology_lens_color(s: &SimState, maxh: f32, x: i32, y: i32, ecology: &EcologyField) -> Rgb {
    let base = lens_color(s, maxh, x, y);
    let (Some(sp), cover) = ecology.at(x, y) else {
        return base;
    };
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    let sunny = ((gx + gz) * -0.5).clamp(-0.5, 0.5);
    let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().any(|(dx, dy)| ecology.at(x + dx, y + dy).0 != Some(sp));
    let tinted = mix(base, sp.colour(), 0.48 + 0.34 * cover);
    let shade = (0.90 + 0.22 * sunny) * if edge { 0.78 } else { 1.0 };
    [(tinted[0] * shade).min(1.0), (tinted[1] * shade).min(1.0), (tinted[2] * shade).min(1.0)]
}

fn raft_lens_color(s: &SimState, maxh: f32, x: i32, y: i32) -> Rgb {
    let ground = at(&s.height, x, y);
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    let sunny = ((gx + gz) * -0.5).clamp(-0.5, 0.5);
    let shade = |c: Rgb, k: f32| [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0)];
    let cx = x.clamp(0, s.height.width() as i32 - 1) as usize;
    let cy = y.clamp(0, s.height.height() as i32 - 1) as usize;
    match sim::raft_landing::water_class(s, (cx, cy)) {
        sim::raft_landing::WaterClass::Raftable => shade(RAFT_OK_COL, 0.9 + 0.25 * sunny),
        sim::raft_landing::WaterClass::Shallow => shade(RAFT_SHALLOW_COL, 0.9 + 0.25 * sunny),
        sim::raft_landing::WaterClass::Frozen => shade(RAFT_FROZEN_COL, 0.9 + 0.25 * sunny),
        sim::raft_landing::WaterClass::Dry => {
            let t = (ground / maxh).clamp(0.0, 1.0);
            let g = (0.50 + 0.28 * t) * (0.86 + 0.28 * sunny);
            [g, g * 0.985, g * 0.955]
        }
    }
}

fn elevation_color(s: &SimState, minh: f32, maxh: f32, x: i32, y: i32) -> Rgb {
    let t = (at(&s.height, x, y) - minh) / (maxh - minh).max(0.5);
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    let sunny = ((gx + gz) * -0.5).clamp(-0.5, 0.5);
    let c = elevation_ramp(t);
    let k = 0.92 + 0.2 * sunny;
    let land = [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0)];
    mix(land, ELEVATION_WATER, smooth(WET_EPS, 0.15, at(&s.water.depth, x, y)))
}

pub const RAFT_SHALLOWS: Rgb = [0.78, 0.86, 0.70];
pub const DEPTH_BANDS: [(f32, Rgb); 2] = [(0.5, [0.55, 0.78, 0.93]), (f32::INFINITY, [0.30, 0.56, 0.86])];
pub const FLOOD_RISK: Rgb = [0.96, 0.62, 0.18];
pub const FLOODED: Rgb = [0.86, 0.20, 0.24];
pub const FLOOD_NEAR: f32 = 0.2;

pub fn flood_depths() -> (f32, f32) {
    let max = sim::buildings::MAX_BUILDING_DEPTH;
    ((max - FLOOD_NEAR).max(0.0), max)
}

pub fn water_band(depth: f32) -> u8 {
    let (near, max) = flood_depths();
    if depth >= max {
        return DEPTH_BANDS.len() as u8 + 2;
    }
    if depth >= near {
        return DEPTH_BANDS.len() as u8 + 1;
    }
    if depth < sim::raft_landing::RAFT_DEPTH {
        return 0;
    }
    1 + DEPTH_BANDS.iter().position(|b| depth < b.0).unwrap_or(DEPTH_BANDS.len() - 1) as u8
}

pub fn band_color(band: u8) -> Rgb {
    match band as usize {
        0 => RAFT_SHALLOWS,
        b if b <= DEPTH_BANDS.len() => DEPTH_BANDS[b - 1].1,
        b if b == DEPTH_BANDS.len() + 1 => FLOOD_RISK,
        _ => FLOODED,
    }
}

fn water_lens_color(s: &SimState, maxh: f32, x: i32, y: i32, lock: bool) -> Rgb {
    let ground = at(&s.height, x, y);
    let depth = at(&s.water.depth, x, y);
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    let sunny = ((gx + gz) * -0.5).clamp(-0.5, 0.5);
    let shade = |c: Rgb, k: f32| [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0)];
    if depth > WET_EPS || lock {
        let band = water_band(depth).max(lock as u8);
        return shade(band_color(band), 0.9 + 0.3 * sunny);
    }
    let t = (ground / maxh).clamp(0.0, 1.0);
    let g = (0.56 + 0.3 * t) * (0.86 + 0.28 * sunny);
    [g, g * 0.985, g * 0.955]
}

fn groundwater_lens_color(s: &SimState, x: i32, y: i32) -> Rgb {
    let n = s.world.size;
    let cx = x.clamp(0, n as i32 - 1) as usize;
    let cy = y.clamp(0, n as i32 - 1) as usize;
    let i = cy * n + cx;
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    let sunny = ((gx + gz) * -0.5).clamp(-0.5, 0.5);
    let k = 0.88 + 0.24 * sunny;
    let gw = &s.water.env.groundwater;
    let base = if gw.spring_rate[i] > 1.0e-7 {
        GW_SPRING_COL
    } else if s.water.depth.as_slice()[i] > WET_EPS {
        GW_WATER_COL
    } else {
        let m = sim::forestry::moisture_at(s, (cx, cy)).clamp(0.0, 1.0);
        let d_wt = (s.water.env.strata.z[i] - gw.head[i]).max(0.0);
        let c = if m < 0.30 {
            mix(GW_DRY_COL, GW_DAMP_COL, m / 0.30)
        } else if m < 0.60 {
            mix(GW_DAMP_COL, GW_MOIST_COL, (m - 0.30) / 0.30)
        } else {
            mix(GW_MOIST_COL, GW_SAT_COL, ((m - 0.60) / 0.40).clamp(0.0, 1.0))
        };
        if d_wt < 0.25 {
            mix(c, GW_SAT_COL, (1.0 - d_wt / 0.25) * 0.45)
        } else {
            c
        }
    };
    [(base[0] * k).min(1.0), (base[1] * k).min(1.0), (base[2] * k).min(1.0)]
}

fn soil_lens_color(s: &SimState, x: i32, y: i32) -> Rgb {
    let n = s.world.size;
    let cx = x.clamp(0, n as i32 - 1) as usize;
    let cy = y.clamp(0, n as i32 - 1) as usize;
    let i = cy * n + cx;
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    let sunny = ((gx + gz) * -0.5).clamp(-0.5, 0.5);
    let k = 0.88 + 0.24 * sunny;
    let st = &s.water.env.strata;
    let tot = st.total_soil(i);
    let base = if tot < 0.04 {
        SOIL_BEDROCK_COL
    } else {
        let act = st.active_thickness(i).max(1.0e-5);
        let cols = [SOIL_GRAVEL_COL, SOIL_SAND_COL, SOIL_CLAY_COL, SOIL_MUD_COL];
        let mut c = [0.0f32; 3];
        let mut best_f = 0.0f32;
        let mut best_c = SOIL_MUD_COL;
        for m in 0..4 {
            let f = (st.active[m][i] / act).clamp(0.0, 1.0);
            c[0] += cols[m][0] * f;
            c[1] += cols[m][1] * f;
            c[2] += cols[m][2] * f;
            if f > best_f {
                best_f = f;
                best_c = cols[m];
            }
        }
        let sharp = mix(c, best_c, 0.45);
        let depth_t = (tot / 0.45).clamp(0.0, 1.0);
        mix(SOIL_BEDROCK_COL, sharp, 0.35 + 0.65 * depth_t)
    };
    [(base[0] * k).min(1.0), (base[1] * k).min(1.0), (base[2] * k).min(1.0)]
}

fn erosion_lens_color(s: &SimState, maxh: f32, x: i32, y: i32) -> Rgb {
    let n = s.world.size;
    let cx = x.clamp(0, n as i32 - 1) as usize;
    let cy = y.clamp(0, n as i32 - 1) as usize;
    let i = cy * n + cx;
    let mut c = lens_color(s, maxh, x, y);
    let env = &s.water.env;
    let root = env.water.surface_mod[i].root_binding.max(1.0);
    if root >= 5.0 {
        c = mix(c, EROSION_ARMOR_COL, 0.55);
    }
    let dz = s.height.as_slice()[i] - s.world.height.as_slice()[i];
    if dz < -0.008 {
        c = mix(c, EROSION_CUT_COL, (-dz / 0.18).clamp(0.28, 0.90));
    } else if dz > 0.008 {
        c = mix(c, EROSION_SILT_COL, (dz / 0.14).clamp(0.28, 0.90));
    }
    let sed = env.erosion.sed[0][i] + env.erosion.sed[1][i] + env.erosion.sed[2][i] + env.erosion.sed[3][i];
    if sed > 1.0e-4 {
        c = mix(c, EROSION_SUSP_COL, (sed / 0.015).clamp(0.22, 0.72));
    }
    let depth = s.water.depth.as_slice()[i];
    if depth > 1.0e-3 {
        let tau = env.water.shear[i] + env.erosion.plunge_shear[i];
        let tc = env.critical_shear(i);
        if tc > 0.0 && tau > tc * 0.85 {
            let w = ((tau / tc - 0.85) / 1.5).clamp(0.30, 0.95);
            c = mix(c, EROSION_SCOUR_COL, w);
        }
    }
    c
}

fn lens_color(s: &SimState, maxh: f32, x: i32, y: i32) -> Rgb {
    let t = (at(&s.height, x, y) / maxh).clamp(0.0, 1.0);
    let depth = at(&s.water.depth, x, y);
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    let sunny = ((gx + gz) * -0.5).clamp(-0.5, 0.5);
    let g = (0.52 + 0.36 * t) * (0.86 + 0.28 * sunny);
    let land = [g, g * 0.985, g * 0.955];
    let wet = smooth(WET_EPS, 0.3, depth);
    mix(land, [0.62, 0.69, 0.75], wet)
}

fn world_color(s: &SimState, p: &Palette, x: i32, y: i32) -> Rgb {
    let (gx, gz) = smooth_gradient(s, x, y, 1);
    let slope = (gx * gx + gz * gz).sqrt();
    let veg = at(&s.forestry.vegetation, x, y).clamp(0.0, 1.0);
    let patch = patch_noise(x as f32, y as f32, 14.0, 1) * 0.55 + patch_noise(x as f32, y as f32, 6.0, 2) * 0.25;
    let sunny = ((gx + gz) * -0.5).clamp(-0.5, 0.5);
    let g = (GRADE_MID + patch * GRADE_PATCH + sunny * GRADE_SUN - veg * 0.12).clamp(0.0, 1.0);
    let mut c = if g < 0.5 { mix(p.grass_deep, p.grass, g * 2.0) } else { mix(p.grass, p.grass_light, g * 2.0 - 1.0) };
    let rock = rock_weight(slope);
    let rock_c = mix(STONE_SHADE_ALBEDO, p.rock, (0.55 + sunny * 0.9 + patch * 0.3).clamp(0.0, 1.0));
    let soil = smooth(0.35, pal::ROCK_SLOPE_MIN, slope) * (1.0 - rock);
    c = mix(c, pal::MUD, soil * 0.55);
    let litter = smooth(0.15, 0.6, patch_noise(x as f32, y as f32, 5.0, 3) * 0.5 + 0.5) * p.autumn * veg.max(0.4);
    c = mix(c, pal::AUTUMN_RUST, litter * 0.35 * (1.0 - rock));
    c = mix(c, rock_c, rock);
    let drift = smooth(-0.45, 0.25, patch_noise(x as f32, y as f32, 12.0, 11) * 0.7
        + patch_noise(x as f32, y as f32, 4.0, 12) * 0.3);
    let cover = p.winter * (0.76 + 0.24 * drift) * (1.0 - rock * 0.78) * (1.0 - sunny * 0.14) * (1.0 - 0.58 * smooth(0.55, 1.25, slope));
    c = mix(c, p.snow, cover);
    let lo = mix(p.grass_deep, STONE_SHADE_ALBEDO, rock);
    [c[0].max(lo[0] * 1.05), c[1].max(lo[1] * 1.05), c[2].max(lo[2] * 1.05)]
}

const BED_PEBBLE: Rgb = rgb(0x746D62);
const BED_DARK: Rgb = rgb(0x3F3C36);
const SHORE_WET: Rgb = rgb(0x4E4234);

struct ShoreField {
    depth: Field,
    wet: Field,
    bed: Field,
    near: Field,
    level: Field,
}

impl ShoreField {
    fn new(s: &SimState, cx: usize, cy: usize) -> Option<ShoreField> {
        if !wet_ground(s, cx, cy) {
            return None;
        }
        let raw_depth = Field::new(cx, cy, |x, y| at(&s.water.depth, x, y));
        let depth = Field::new(cx, cy, |x, y| blur8(|i, j| raw_depth.get(i, j), x, y));
        let raw_wet = Field::new(cx, cy, |x, y| smooth(0.0015, 0.035, raw_depth.get(x, y)));
        let wet = Field::new(cx, cy, |x, y| blur8(|i, j| raw_wet.get(i, j), x, y));
        let raw_bed = Field::new(cx, cy, |x, y| {
            let ix = x.clamp(0, s.height.width() as i32 - 1) as usize;
            let iy = y.clamp(0, s.height.height() as i32 - 1) as usize;
            cell_flow_wear(s, iy * s.height.width() + ix)
        });
        let bed = Field::new(cx, cy, |x, y| blur8(|i, j| raw_bed.get(i, j), x, y));
        let raw_bank = Field::new(cx, cy, |x, y| {
            let d = raw_depth.get(x, y);
            let fd = at(&s.forestry.flood_days, x, y);
            let pond = smooth(0.035, 0.12, d) * smooth(0.8, 3.0, fd);
            raw_bed.get(x, y).max(pond)
        });
        let near = Field::new(cx, cy, |x, y| {
            let mut m = 0.0f32;
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let src = raw_bank.get(x + dx, y + dy);
                    if src <= 0.05 { continue; }
                    let d = ((dx * dx + dy * dy) as f32).sqrt();
                    m = m.max(src * (1.0 - smooth(0.15, 1.85, d)));
                }
            }
            m
        });
        let near = Field::new(cx, cy, |x, y| blur8(|i, j| near.get(i, j), x, y));
        let level = Field::new(cx, cy, |x, y| {
            let d = raw_depth.get(x, y);
            if d > BED_FILM {
                return at(&s.height, x, y) + d;
            }
            let (mut sum, mut w) = (0.0f32, 0.0f32);
            for dy in -3..=3 {
                for dx in -3..=3 {
                    let nd = raw_depth.get(x + dx, y + dy);
                    let nb = raw_bed.get(x + dx, y + dy);
                    let src = if nd > BED_FILM {
                        Some((at(&s.height, x + dx, y + dy) + nd, 1.0))
                    } else if nb > 0.25 {
                        Some((at(&s.height, x + dx, y + dy), nb * 0.4))
                    } else {
                        None
                    };
                    if let Some((lvl, sw)) = src {
                        let k = sw * (1.0 - smooth(0.0, 3.2, ((dx * dx + dy * dy) as f32).sqrt()));
                        sum += lvl * k;
                        w += k;
                    }
                }
            }
            if w > 0.0 { sum / w } else { f32::NEG_INFINITY }
        });
        Some(ShoreField { depth, wet, bed, near, level })
    }

    fn level_at(&self, x: f32, y: f32) -> f32 {
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (u, v) = (x - ix as f32, y - iy as f32);
        let (mut sum, mut w) = (0.0f32, 0.0f32);
        for dy in 0..=1 {
            for dx in 0..=1 {
                let l = self.level.get(ix + dx, iy + dy);
                if l.is_finite() {
                    let k = (if dx == 0 { 1.0 - u } else { u }) * (if dy == 0 { 1.0 - v } else { v });
                    sum += l * k;
                    w += k;
                }
            }
        }
        if w > 0.0 { sum / w } else { f32::NEG_INFINITY }
    }

    fn sample(&self, mut c: Rgb, p: &Palette, wx: f32, wy: f32, h: f32, mask: f32) -> (Rgb, [f32; 2], [f32; 2]) {
        let near = self.near.bicubic(wx, wy).clamp(0.0, 1.0);
        let bed_raw = self.bed.bicubic(wx, wy).clamp(0.0, 1.0).max(smooth(0.32, 0.65, mask) * 0.7);
        let depth = self.depth.bicubic(wx, wy).max(0.0);
        let wet_raw = self.wet.bicubic(wx, wy).clamp(0.0, 1.0);
        if near <= 0.01 && bed_raw <= 0.02 && wet_raw <= 0.01 && depth <= 0.001 {
            return (c, [0.0, 0.0], [0.0, 0.0]);
        }
        let lvl = self.level_at(wx, wy);
        let bank_h = if lvl.is_finite() { h - lvl } else { 1.0 };

        let riparian = smooth(0.08, 0.55, near) * (1.0 - smooth(0.12, 0.68, bank_h));
        c = mix(c, mix(p.wetland, p.grass_deep, 0.35), riparian * 0.48);

        let low_bank = 1.0 - smooth(-0.02, 0.28, bank_h);
        let shore_w = (near * low_bank).max(bed_raw * low_bank * 0.85).clamp(0.0, 1.0);
        let bed_w = (bed_raw * (1.0 - smooth(0.04, 0.22, bank_h))).clamp(0.0, 1.0);
        let wet_w = ((1.0 - smooth(-0.02, 0.14, bank_h)) * wet_raw.max(smooth(0.0015, 0.03, depth))).clamp(0.0, 1.0);
        let depth_w = (depth / 0.55).clamp(0.0, 1.0);
        (c, [bed_w, shore_w], [wet_w, depth_w])
    }
}

fn terrain_range(s: &SimState, lens: u8) -> (f32, f32) {
    (if lens == ELEVATION_LENS { min_height(s) } else { 0.0 }, max_height(s))
}

pub const RIVER_SUBDIVISIONS: usize = 3;
pub fn canal_subdivisions(s: &SimState, cx: usize, cy: usize) -> usize {
    let (x0, y0) = ((cx * CHUNK).saturating_sub(2), (cy * CHUNK).saturating_sub(2));
    let (x1, y1) = (((cx + 1) * CHUNK + 3).min(s.height.width()), ((cy + 1) * CHUNK + 3).min(s.height.height()));
    if sim::locks::built(s).any(|l| l.cell.0 + 6 >= x0 && l.cell.0 <= x1 + 6 && l.cell.1 + 6 >= y0 && l.cell.1 <= y1 + 6) {
        return 4;
    }
    let mut fine = 1;
    for y in y0..y1 {
        for x in x0..x1 {
            if *s.water.canal.get(x, y).unwrap() { return 4; }
            if *s.world.river.get(x, y).unwrap() || *s.water.depth.get(x, y).unwrap() > 0.035 || *s.water.riverbed.get(x, y).unwrap() >= 0.2 {
                fine = RIVER_SUBDIVISIONS;
            }
        }
    }
    fine
}

pub fn terrain_sample(s: &SimState, x: f32, y: f32, step: usize) -> f32 {
    let st = step as f32;
    let (gx, gy) = ((x / st).floor(), (y / st).floor());
    let (u, v) = (x / st - gx, y / st - gy);
    let (ix, iy) = (gx as i32 * step as i32, gy as i32 * step as i32);
    let h = |dx: i32, dy: i32| ground_at(s, ix + dx * step as i32, iy + dy * step as i32);
    let (a, b, c, e) = (h(0, 0), h(1, 0), h(0, 1), h(1, 1));
    tri_interp(a, b, c, e, u, v, split_ae(a, b, c, e))
}

pub struct Field {
    x0: i32,
    y0: i32,
    n: i32,
    v: Vec<f32>,
}

impl Field {
    pub const PAD: i32 = 6;

    pub fn new(cx: usize, cy: usize, f: impl Fn(i32, i32) -> f32) -> Field {
        let (x0, y0, n) = ((cx * CHUNK) as i32 - Self::PAD, (cy * CHUNK) as i32 - Self::PAD, CHUNK as i32 + 2 * Self::PAD + 1);
        let mut v = Vec::with_capacity((n * n) as usize);
        for j in 0..n {
            for i in 0..n {
                v.push(f(x0 + i, y0 + j));
            }
        }
        Field { x0, y0, n, v }
    }

    pub fn get(&self, x: i32, y: i32) -> f32 {
        let (i, j) = ((x - self.x0).clamp(0, self.n - 1), (y - self.y0).clamp(0, self.n - 1));
        self.v[(j * self.n + i) as usize]
    }

    pub fn bilinear(&self, x: f32, y: f32) -> f32 {
        bilinear(|i, j| self.get(i, j), x, y)
    }

    pub fn bicubic(&self, x: f32, y: f32) -> f32 {
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (u, v) = (x - ix as f32, y - iy as f32);
        let cr = |p0: f32, p1: f32, p2: f32, p3: f32, t: f32| {
            let t2 = t * t;
            0.5 * (2.0 * p1 + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t2 * t)
        };
        let row = |dy: i32| cr(self.get(ix - 1, iy + dy), self.get(ix, iy + dy), self.get(ix + 1, iy + dy), self.get(ix + 2, iy + dy), u);
        cr(row(-1), row(0), row(1), row(2), v)
    }

    pub fn bicubic_valley(&self, x: f32, y: f32) -> f32 {
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (u, v) = (x - ix as f32, y - iy as f32);
        let (a, b, c, e) = (self.get(ix, iy), self.get(ix + 1, iy), self.get(ix, iy + 1), self.get(ix + 1, iy + 1));
        let dip = 16.0 * u * (1.0 - u) * v * (1.0 - v);
        let valley = ((a + e).min(b + c) * 0.5 - (a + b + c + e) * 0.25).min(0.0);
        self.bicubic(x, y) + valley * dip
    }
}

pub struct GroundField {
    height: Field,
    mask: Field,
    warp: Option<Field>,
    canal: bool,
    half_dims: (f32, f32),
    chambers: Vec<(Vec2, Vec2, f32, f32, f32)>,
}

impl GroundField {
    pub fn new(s: &SimState, cx: usize, cy: usize, canal: bool) -> GroundField {
        let half_dims = (s.height.width() as f32 / 2.0, s.height.height() as f32 / 2.0);
        let (wx0, wz0) = (((cx * CHUNK) as f32 + GRID_OFFSET - half_dims.0) * CELL_SIZE, ((cy * CHUNK) as f32 + GRID_OFFSET - half_dims.1) * CELL_SIZE);
        let (wx1, wz1) = (wx0 + CHUNK as f32 * CELL_SIZE, wz0 + CHUNK as f32 * CELL_SIZE);
        let chambers = crate::entities_render::raft_landing::chamber_floors(s)
            .into_iter()
            .filter(|&(centre, _, half, w, _)| {
                let reach = half.max(w) + 2.0;
                centre.x + reach >= wx0 && centre.x - reach <= wx1 && centre.y + reach >= wz0 && centre.y - reach <= wz1
            })
            .collect();
        let raw_river = Field::new(cx, cy, |x, y| river_cell(s, x, y));
        GroundField {
            height: Field::new(cx, cy, |x, y| at(&s.height, x, y)),
            mask: blur_field(&raw_river, cx, cy),
            warp: warp_amp_field(s, cx, cy),
            canal,
            half_dims,
            chambers,
        }
    }

    pub fn warped(&self, x: f32, y: f32) -> (f32, f32) {
        let amp = self.warp.as_ref().map_or(1.0, |w| w.bilinear(x, y));
        river_warp(x, y, amp)
    }

    pub fn at(&self, x: i32, y: i32) -> f32 {
        self.height.get(x, y) - cut_of_mask(self.mask.get(x, y))
    }

    pub fn fine(&self, s: &SimState, x: f32, y: f32) -> f32 {
        let (wx, wy) = self.warped(x, y);
        let base = self.height.bicubic_valley(x, y) - cut_of_mask(self.mask.bicubic(wx, wy).clamp(0.0, 1.0));
        let mut h = if self.canal { canal_blend(s, x, y, base) } else { base };
        if !self.chambers.is_empty() {
            let p = Vec2::new((x + GRID_OFFSET - self.half_dims.0) * CELL_SIZE, (y + GRID_OFFSET - self.half_dims.1) * CELL_SIZE);
            for &(centre, axis, half, half_w, floor) in &self.chambers {
                let d = p - centre;
                let a = d.dot(axis).abs();
                let w = d.dot(axis.perp()).abs();
                if a <= half + 0.35 && w <= half_w + 0.35 {
                    let k = (1.0 - smooth(half, half + 0.35, a)) * (1.0 - smooth(half_w, half_w + 0.35, w));
                    h += (h.min(floor) - h) * k;
                }
            }
        }
        h
    }

    fn fine_gradient(&self, s: &SimState, x: f32, y: f32) -> (f32, f32) {
        let e = 0.33;
        let gx = (self.fine(s, x + e, y) - self.fine(s, x - e, y)) / (2.0 * e * CELL_SIZE);
        let gz = (self.fine(s, x, y + e) - self.fine(s, x, y - e)) / (2.0 * e * CELL_SIZE);
        (gx, gz)
    }

    fn gradient(&self, x: i32, y: i32, st: i32) -> (f32, f32) {
        sobel_gradient(|dx, dy| self.at(x + dx * st, y + dy * st), st)
    }
}

fn canal_blend(s: &SimState, x: f32, y: f32, base: f32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let mut any_canal = false;
    for dy in 0..=1 { for dx in 0..=1 {
        let (cx, cy) = (ix + dx, iy + dy);
        if cx >= 0 && cy >= 0 && s.water.canal.get(cx as usize, cy as usize).copied().unwrap_or(false) {
            any_canal = true;
        }
    } }
    if !any_canal {
        return base;
    }
    let (mut sum, mut weight) = (0.0, 0.0);
    for dy in 0..=1 { for dx in 0..=1 {
        let (cx, cy) = (ix + dx, iy + dy);
        if cx < 0 || cy < 0 { continue; }
        let is_canal = s.water.canal.get(cx as usize, cy as usize).copied().unwrap_or(false);
        let is_water = s.water.depth.get(cx as usize, cy as usize).copied().unwrap_or(0.0) > WET_EPS;
        if !is_canal && !is_water { continue; }
        let d = (x - cx as f32).abs().max((y - cy as f32).abs());
        let w = 1.0 - smooth(0.25, 0.75, d);
        sum += at(&s.height, cx, cy) * w;
        weight += w;
    } }
    if weight > 0.0 { base + (sum / weight - base) * weight.min(1.0) } else { base }
}

#[allow(clippy::too_many_arguments)]
fn build_chunk_mesh(s: &SimState, p: &Palette, cx: usize, cy: usize, step: usize, detail: bool, maxh: f32) -> (Mesh, Option<Mesh>) {
    let (w, d) = (s.height.width() as i32, s.height.height() as i32);
    let subdivisions = canal_subdivisions(s, cx, cy);
    let n = CHUNK / step * subdivisions;
    let spacing = step as f32 / subdivisions as f32;
    let (x0, y0) = ((cx * CHUNK) as i32, (cy * CHUNK) as i32);
    let st = step as i32;
    let base_side = CHUNK / step + 1;
    let mut colours = Vec::with_capacity(base_side * base_side);
    for j in 0..base_side { for i in 0..base_side {
        colours.push(world_color(s, p, x0 + (i * step) as i32, y0 + (j * step) as i32));
    } }
    let (mut pos, mut nor, mut col, mut uv, mut uv1) = (vec![], vec![], vec![], vec![], vec![]);
    let field = GroundField::new(s, cx, cy, subdivisions == 4);
    let shore = ShoreField::new(s, cx, cy);
    let mut vert = |x: f32, y: f32, drop: f32, shade: f32| {
        let (wx, wz) = ((x + GRID_OFFSET - w as f32 / 2.0) * CELL_SIZE, (y + GRID_OFFSET - d as f32 / 2.0) * CELL_SIZE);
        let h = if subdivisions > 1 { field.fine(s, x, y) } else { field.at(x as i32, y as i32) };
        pos.push([wx, h - drop, wz]);
        let (gx, gz) = if subdivisions > 1 { field.fine_gradient(s, x, y) } else { field.gradient(x.round() as i32, y.round() as i32, st) };
        nor.push(Vec3::new(-gx, 1.0, -gz).normalize().to_array());
        let (fx, fy) = ((x - x0 as f32) / step as f32, (y - y0 as f32) / step as f32);
        let (i, j) = ((fx.floor() as usize).min(base_side - 1), (fy.floor() as usize).min(base_side - 1));
        let get = |di: usize, dj: usize| colours[(j + dj).min(base_side - 1) * base_side + (i + di).min(base_side - 1)];
        let base_c = mix(mix(get(0, 0), get(1, 0), fx.fract()), mix(get(0, 1), get(1, 1), fx.fract()), fy.fract());
        let (c, mut u0, mut u1) = match &shore {
            Some(sh) if drop == 0.0 => {
                let (swx, swy) = field.warped(x, y);
                sh.sample(base_c, p, swx, swy, h, field.mask.bicubic(swx, swy).clamp(0.0, 1.0))
            }
            _ => (base_c, [0.0, 0.0], [0.0, 0.0]),
        };
        if drop == 0.0 && !field.chambers.is_empty() {
            let wp = Vec2::new(wx, wz);
            if field.chambers.iter().any(|&(centre, axis, half, half_w, _)| {
                let dv = wp - centre;
                dv.dot(axis).abs() <= half + 0.15 && dv.dot(axis.perp()).abs() <= half_w + 0.15
            }) {
                u0[0] = 1.0;
                u1[0] = 1.0;
                u1[1] = u1[1].max(0.5);
            }
        }
        col.push(lin([c[0] * shade, c[1] * shade, c[2] * shade], 1.0));
        uv.push(u0);
        uv1.push(u1);
    };
    let side = n + 1;
    for j in 0..=n {
        for i in 0..=n {
            vert(x0 as f32 + i as f32 * spacing, y0 as f32 + j as f32 * spacing, 0.0, 1.0);
        }
    }
    let mut idx: Vec<u32> = Vec::with_capacity(n * n * 6);
    let skirt = 2.5;
    let edges: [(fn(usize, usize) -> (usize, usize), bool); 4] = [
        (|k, _| (k, 0), false),
        (|k, n| (k, n), true),
        (|k, _| (0, k), true),
        (|k, n| (n, k), false),
    ];
    for (e, (f, flip)) in edges.into_iter().enumerate() {
        let base = (side * side + e * (n + 1)) as u32;
        for k in 0..=n {
            let (i, j) = f(k, n);
            vert(x0 as f32 + i as f32 * spacing, y0 as f32 + j as f32 * spacing, skirt, 0.78);
        }
        for k in 0..n {
            let (i0, j0) = f(k, n);
            let (i1, j1) = f(k + 1, n);
            let (a, b) = ((j0 * side + i0) as u32, (j1 * side + i1) as u32);
            let (sa, sb) = (base + k as u32, base + k as u32 + 1);
            if flip {
                idx.extend_from_slice(&[a, b, sa, b, sb, sa]);
            } else {
                idx.extend_from_slice(&[a, sa, b, b, sa, sb]);
            }
        }
    }
    for j in 0..n {
        for i in 0..n {
            let a = (j * side + i) as u32;
            let (b, c, e) = (a + 1, a + side as u32, a + side as u32 + 1);
            let y = |k: u32| pos[k as usize][1];
            if split_ae(y(a), y(b), y(c), y(e)) {
                idx.extend_from_slice(&[a, c, e, a, e, b]);
            } else {
                idx.extend_from_slice(&[a, c, b, b, c, e]);
            }
        }
    }
    let detail = if detail {
        let (mut dp, mut dn, mut dc, mut du0, mut du1, mut di) = (vec![], vec![], vec![], vec![], vec![], vec![]);
        let mut d = Detail { pos: &mut dp, nor: &mut dn, col: &mut dc, uv: &mut du0, uv1: &mut du1, idx: &mut di };
        scatter_detail(s, p, maxh, x0, y0, &field, &mut d);
        (!dp.is_empty()).then(|| {
            Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, dp)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, dn)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, du0)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, du1)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, dc)
                .with_inserted_indices(Indices::U32(di))
        })
    } else {
        None
    };
    let terrain = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, uv1)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx));
    (terrain, detail)
}

struct Detail<'a> {
    pos: &'a mut Vec<[f32; 3]>,
    nor: &'a mut Vec<[f32; 3]>,
    col: &'a mut Vec<[f32; 4]>,
    uv: &'a mut Vec<[f32; 2]>,
    uv1: &'a mut Vec<[f32; 2]>,
    idx: &'a mut Vec<u32>,
}

fn blob(d: &mut Detail, centre: Vec3, r: Vec3, yaw: f32, lean: f32, dark: Rgb, light: Rgb) {
    const SEG: usize = 6;
    const RINGS: usize = 3;
    let rot = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(lean);
    let base = d.pos.len() as u32;
    for j in 0..=RINGS {
        let v = j as f32 / RINGS as f32;
        let (sv, cv) = (v * std::f32::consts::PI).sin_cos();
        for i in 0..SEG {
            let a = i as f32 / SEG as f32 * std::f32::consts::TAU;
            let unit = Vec3::new(sv * a.cos(), cv, sv * a.sin());
            let p = centre + rot * (unit * r);
            let n = (rot * (unit / r).normalize_or_zero()).to_array();
            d.pos.push(p.to_array());
            d.nor.push(n);
            let dc = crate::palette::display_linear(mix(light, dark, v));
            d.col.push([dc[0], dc[1], dc[2], 1.0]);
            d.uv.push([0.0, 0.0]);
            d.uv1.push([0.0, 0.0]);
        }
    }
    for j in 0..RINGS as u32 {
        for i in 0..SEG as u32 {
            let (a, b) = (base + j * SEG as u32 + i, base + j * SEG as u32 + (i + 1) % SEG as u32);
            let (c, e) = (a + SEG as u32, b + SEG as u32);
            d.idx.extend_from_slice(&[a, b, c, b, e, c]);
        }
    }
}

fn named_tuft(d: &mut Detail, name: &str, centre: Vec3, yaw: f32, height: f32, dark: Rgb, light: Rgb) {
    let grass = crate::entities_render::grass_asset::geometry(name, 1);
    let base = d.pos.len() as u32;
    let rot = Quat::from_rotation_y(yaw);
    for (p, n) in grass.positions.iter().zip(&grass.normals) {
        let local = Vec3::from_array(*p) * height;
        d.pos.push((centre + rot * local).to_array());
        d.nor.push((rot * Vec3::from_array(*n)).to_array());
        let dc = crate::palette::display_linear(mix(dark, light, (local.y / 0.38).clamp(0.0, 1.0)));
        d.col.push([dc[0], dc[1], dc[2], 1.0]);
        d.uv.push([0.0, 0.0]);
        d.uv1.push([local.y.max(0.0).powi(2) * 0.60, local.y.clamp(0.0, 1.0)]);
    }
    d.idx.extend(grass.indices.iter().map(|i| i + base));
}

fn grass_tuft(d: &mut Detail, centre: Vec3, yaw: f32, height: f32, dark: Rgb, light: Rgb) {
    let name = if (centre.x * 2.3 + centre.z * 1.7).sin() > 0.60 { "DryTuft" } else { "MeadowTuft" };
    named_tuft(d, name, centre, yaw, height, dark, light);
}

const DETAIL_DENSITY: f32 = 0.28;

fn scatter_detail(s: &SimState, p: &Palette, maxh: f32, x0: i32, y0: i32, field: &GroundField, d: &mut Detail) {
    let (w, h) = (s.height.width() as i32, s.height.height() as i32);
    let st = &s.water.env.strata;
    for y in y0..y0 + CHUNK as i32 {
        for x in x0..x0 + CHUNK as i32 {
            if x >= w - 1 || y >= h - 1 {
                continue;
            }
            let r = (noise(x * 7 + 3, y * 5 - 11) * 0.5 + 0.5, noise(x * 13 - 5, y * 3 + 17) * 0.5 + 0.5, noise(x - 29, y * 11 + 2) * 0.5 + 0.5);
            let (fx, fz) = (r.1 * 0.8 + 0.1, r.2 * 0.8 + 0.1);
            let depth = at(&s.water.depth, x, y);
            let mut near_channel = false;
            let mut near_marsh = false;
            let mut upland_ok = true;
            for dy in -1..=2 {
                for dx in -1..=2 {
                    let nx = (x + dx).clamp(0, w - 1) as usize;
                    let ny = (y + dy).clamp(0, h - 1) as usize;
                    let ni = ny * s.world.size + nx;
                    let nd = s.water.depth.as_slice()[ni];
                    let wear = cell_flow_wear(s, ni);
                    let flood = cell_flood_maturity(s, ni);
                    let ch = wear >= 0.25;
                    let marsh = flood >= 0.55 && wear < 0.35;
                    if nd >= 0.08 || wear >= 0.22 || flood >= 0.26 {
                        upland_ok = false;
                    }
                    if (0..=1).contains(&dx) && (0..=1).contains(&dy) {
                        near_channel |= ch;
                        near_marsh |= marsh;
                    }
                }
            }
            let (wx, wz) = world_pos(s, x, y);
            let ground = field.fine(s, x as f32 + fx, y as f32 + fz);
            let c = Vec3::new(wx + fx * CELL_SIZE, ground, wz + fz * CELL_SIZE);
            let yaw = r.2 * std::f32::consts::TAU;
            let si = y as usize * s.world.size + x as usize;
            let gravel = st.active[0][si];
            let mud = st.active[3][si];
            let bedrock = st.total_soil(si) < 0.04;
            let slope = slope_at(s, x, y);
            let cobble_chance = if gravel >= 0.015 { 0.42 } else if bedrock { 0.22 } else { 0.0 };
            if near_channel && depth < 0.42 && slope < 0.72 && r.0 < cobble_chance {
                let is_cobble = gravel >= 0.015;
                let s0 = if is_cobble { 0.11 + r.1 * 0.12 } else { 0.09 + r.1 * 0.09 };
                let s1 = if is_cobble { 0.08 + r.2 * 0.09 } else { 0.07 + r.2 * 0.07 };
                let h0 = if is_cobble { 0.045 + r.1 * 0.035 } else { 0.035 + r.1 * 0.025 };
                let tone = if bedrock && !is_cobble { pal::STONE_SHADE } else { mix(BED_PEBBLE, pal::STONE, r.1 * 0.7) };
                let dark = if depth > BED_FILM { BED_DARK } else { SHORE_WET };
                let light = if depth > BED_FILM { mix(tone, BED_DARK, (depth / 0.5).clamp(0.0, 0.45)) } else { mix(tone, p.wetland, 0.18 * (1.0 - p.winter)) };
                blob(d, c + Vec3::Y * (h0 * 0.35), Vec3::new(s0, h0, s1), yaw, (r.1 - 0.5) * 0.15, dark, light);
                continue;
            }
            if near_marsh && !near_channel && depth < 0.24 && slope < 0.45 && (mud >= 0.008 || s.forestry.flood_days.as_slice()[si] >= 10.0) && r.0 < 0.36 {
                let kind = if r.1 > 0.84 && depth < 0.14 { "Cattail" } else { "Sedge" };
                let height = (0.78 + r.2 * 0.38) * (1.0 - p.winter * 0.38);
                let base_col = mix(p.wetland, p.grass_deep, 0.45);
                let tip_col = mix(mix(p.grass_light, p.wetland, 0.35), p.snow, p.winter * 0.55);
                named_tuft(d, kind, c, yaw, height, base_col, tip_col);
                continue;
            }
            if r.0 > DETAIL_DENSITY || !upland_ok || slope > 0.45 || at(&s.height, x, y) / maxh > 0.62 {
                continue;
            }
            let kind = r.0 / DETAIL_DENSITY;
            if kind < 0.5 || (kind < 0.8 && r.2 > p.bloom) {
                let height = 1.0 - p.winter * 0.52;
                let tip = mix(p.grass_light, p.snow, p.winter * 0.65);
                grass_tuft(d, c, yaw, height, p.grass_deep, tip);
            } else if kind < 0.8 {
                let petal = if r.1 < 0.34 { pal::FLOWER_WHITE } else if r.1 < 0.67 { pal::FLOWER_PINK } else { pal::FLOWER_YELLOW };
                grass_tuft(d, c, yaw, 0.7, p.grass_deep, p.grass);
                blob(d, c + Vec3::Y * 0.07, Vec3::new(0.016, 0.08, 0.016), 0.0, 0.0, p.grass_deep, p.grass);
                blob(d, c + Vec3::Y * 0.16, Vec3::new(0.085, 0.048, 0.085), yaw, 0.0, mix(petal, p.grass_deep, 0.18), petal);
            } else {
                let warm = mix(pal::STONE, BED_PEBBLE, r.1 * 0.65);
                let top = mix(warm, p.snow, p.winter * 0.55);
                blob(d, c + Vec3::Y * 0.025, Vec3::new(0.15, 0.075, 0.11), yaw, 0.0, pal::STONE_SHADE, top);
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn test_flat_sim(n: usize) -> SimState {
    let mut z = vec![0.0f32; n * n];
    for y in 0..n {
        let slope = (n - 1 - y) as f32 * 0.015;
        for x in 0..n {
            let bank = if (13..=16).contains(&x) { 0.0 } else { 1.2 };
            z[y * n + x] = 3.0 + slope + bank;
        }
    }
    let map = sim::worldgen::RealMap {
        cell_m: 1.0,
        inflows: &[(15, 0, 1.5)],
        cover: None,
        flora: "default",
        climate: sim::env::ClimateProfile::boreal_continental(),
        sea_level_m: 380.0,
    };
    let world = sim::worldgen::from_heights(1, n, z, &map).unwrap();
    SimState::from_world_with_flora(1, world, "default")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecology_texture_updates_on_day_change() {
        let mut s = test_flat_sim(32);
        let field = EcologyField::build((s.instance, 0, s.resources.items().len(), s.fields.revision, None), 32, EcologyField::samples(&s, None));
        for lens in [ECOLOGY_LENS, WATER_LENS, RAFT_LENS] {
            let mut paint = LensPaint::new(&s, lens);
            while !paint.advance(&s, lens, &field) {}
            assert_eq!(paint.row, 32);
            let pixels = paint.image.data.unwrap();
            assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
            assert!(pixels.chunks_exact(4).any(|p| p[0] != 0));
        }
        let stamp = lens_stamp(&s, ECOLOGY_LENS);
        s.time_days += 1.0;
        assert_ne!(stamp, lens_stamp(&s, ECOLOGY_LENS));
    }

    #[test]
    fn texture_refresh_restarts_on_map_change() {
        let mut images = Assets::<Image>::default();
        let mut gt = GroundTextures {
            ground: images.add(map_image(32, 32, TextureFormat::Rgba8Unorm)),
            strata: images.add(map_image(32, 32, TextureFormat::Rgba8Unorm)),
            ..default()
        };
        for n in [32, 48, 32] {
            let s = test_flat_sim(n);
            gt.refresh(&s, 0.0, &mut images);
            while gt.row != 0 { gt.refresh(&s, 0.0, &mut images); }
            let mut expected = vec![0; n * n * 4];
            paint_ground_tex(&s, &mut expected, 0..n * n);
            assert_eq!(images.get(&gt.ground).unwrap().data.as_ref().unwrap(), &expected);
            paint_strata_tex(&s, &mut expected, 0..n * n);
            assert_eq!(images.get(&gt.strata).unwrap().data.as_ref().unwrap(), &expected);
        }
    }

    #[test]
    fn rain_puddle_does_not_carve_channel_or_stamp_flow_wear() {
        let mut s = test_flat_sim(32);
        let i = 16 * 32 + 4;
        s.world.river[i] = false;
        s.water.riverbed[i] = 0.0;
        s.water.depth[i] = 0.025;
        assert_eq!(river_cell(&s, 4, 16), 0.0);
        let mut gdata = vec![0; 32 * 32 * 4];
        paint_ground_tex(&s, &mut gdata, 0..32 * 32);
        assert_eq!(gdata[i * 4], 0);
        assert_eq!(gdata[i * 4 + 1], 0);
        assert!(gdata[i * 4 + 2] > 100);
        s.forestry.flood_days[i] = 14.0;
        paint_ground_tex(&s, &mut gdata, 0..32 * 32);
        assert_eq!(gdata[i * 4], 0);
        assert_eq!(gdata[i * 4 + 1], 255);
    }

    #[test]
    fn strata_texture_encodes_bedrock_and_active_fractions() {
        let mut s = test_flat_sim(32);
        let rock_i = 8 * 32 + 4;
        let sand_i = 16 * 32 + 4;
        let st = &mut s.water.env.strata;
        for m in 0..4 {
            st.active[m][rock_i] = 0.0;
            st.sub[m][rock_i] = 0.0;
            st.active[m][sand_i] = if m == 1 { 0.4 } else { 0.0 };
        }
        let mut sdata = vec![0; 32 * 32 * 4];
        paint_strata_tex(&s, &mut sdata, 0..32 * 32);
        assert_eq!(&sdata[rock_i * 4..rock_i * 4 + 4], &[0, 0, 0, 0]);
        assert_eq!(sdata[sand_i * 4], 0);
        assert_eq!(sdata[sand_i * 4 + 1], 255);
        assert_eq!(sdata[sand_i * 4 + 2], 0);
        assert_eq!(sdata[sand_i * 4 + 3], 0);
    }
}
