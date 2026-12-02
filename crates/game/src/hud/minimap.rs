use super::*;
use super::ui::TagComp;
use bevy::asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::RelativeCursorPosition;

const RES: usize = 160;
const MIN_SPAN: f32 = 48.0;
const MARGIN: f32 = 4.0;

#[derive(Resource)]
pub(super) struct MinimapImage {
    pub(super) image: Handle<Image>,
    pub(super) view: (f32, f32, f32),
    pub(super) yaw: f32,
}

impl MinimapImage {
    fn axes(&self) -> ((f32, f32), (f32, f32)) {
        let (s, c) = self.yaw.sin_cos();
        ((-s, -c), (c, -s))
    }
    fn centre(&self) -> (f32, f32) {
        (self.view.0 + self.view.2 / 2.0, self.view.1 + self.view.2 / 2.0)
    }
    pub(super) fn to_map(&self, c: (f32, f32)) -> (f32, f32) {
        let ((fx, fy), (rx, ry)) = self.axes();
        let (cx, cy) = self.centre();
        let d = (c.0 - cx, c.1 - cy);
        ((d.0 * rx + d.1 * ry) / self.view.2 + 0.5, 0.5 - (d.0 * fx + d.1 * fy) / self.view.2)
    }
    pub(super) fn from_map(&self, u: f32, v: f32) -> (f32, f32) {
        let ((fx, fy), (rx, ry)) = self.axes();
        let (cx, cy) = self.centre();
        let (a, b) = ((u - 0.5) * self.view.2, (0.5 - v) * self.view.2);
        (cx + a * rx + b * fx, cy + a * ry + b * fy)
    }
}

pub(super) fn setup_minimap(mut commands: Commands, sim: Res<Sim>, mut images: ResMut<Assets<Image>>) {
    let r = RES as u32;
    let img = Image::new_fill(Extent3d { width: r, height: r, depth_or_array_layers: 1 }, TextureDimension::D2, &[0, 0, 0, 0], TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    let n = sim.0.world.size as f32;
    commands.insert_resource(MinimapImage { image: images.add(img), view: (0.0, 0.0, n), yaw: 0.0 });
}

fn explored_view(s: &sim::SimState) -> Option<(f32, f32, f32)> {
    let n = s.world.size;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..n {
        for x in 0..n {
            if s.fog.explored((x, y)) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x0 == usize::MAX {
        return None;
    }
    let nf = n as f32;
    let span = ((x1 - x0).max(y1 - y0) as f32 + 1.0 + 2.0 * MARGIN).max(MIN_SPAN).min(nf);
    let (cx, cy) = ((x0 + x1) as f32 / 2.0 + 0.5, (y0 + y1) as f32 / 2.0 + 0.5);
    let left = (cx - span / 2.0).clamp(0.0, nf - span);
    let top = (cy - span / 2.0).clamp(0.0, nf - span);
    Some((left, top, span))
}

pub(super) fn update_minimap(time: Res<Time>, mut next: Local<f32>, mut turn_next: Local<f32>, mut last_fog: Local<u64>, mut cached_maxh: Local<(u64, f32)>, sim: Res<Sim>, season: Res<crate::terrain_render::Season>, orbit: Res<crate::camera::OrbitCamera>, img: Option<ResMut<MinimapImage>>, mut images: ResMut<Assets<Image>>) {
    let Some(mut img) = img else { return; };
    let now = time.elapsed_secs();
    let fog_changed = *last_fog != sim.0.fog.revision;
    let turned = (orbit.yaw - img.yaw).abs() > 0.01 && now >= *turn_next;
    if now < *next && !turned && !fog_changed {
        return;
    }
    let s = &sim.0;
    if now >= *next || fog_changed {
        *next = now + 1.0;
        *last_fog = s.fog.revision;
        let Some(view) = explored_view(s) else { return };
        img.view = view;
    }
    if turned {
        *turn_next = now + 0.05;
    }
    img.yaw = orbit.yaw;
    let view = img.view;
    let n = s.world.size;
    if cached_maxh.0 != s.instance {
        *cached_maxh = (s.instance, s.height.as_slice().iter().copied().fold(1.0f32, f32::max));
    }
    let maxh = cached_maxh.1;
    let pal = crate::terrain_render::Palette::at(season.phase);
    let px = view.2 / RES as f32;
    let cell_at = |x: f32, y: f32| -> Option<(usize, usize)> {
        let (cx, cy) = (x.floor(), y.floor());
        (cx >= 0.0 && cy >= 0.0 && (cx as usize) < n && (cy as usize) < n).then_some((cx as usize, cy as usize))
    };
    let mut buf = vec![0u8; RES * RES * 4];
    for py in 0..RES {
        for qx in 0..RES {
            let at = img.from_map((qx as f32 + 0.5) / RES as f32, (py as f32 + 0.5) / RES as f32);
            let Some((x, y)) = cell_at(at.0, at.1) else { continue };
            if !s.fog.explored((x, y)) {
                continue;
            }
            let i = y * n + x;
            let h = s.height.as_slice()[i] / maxh;
            let d = s.water.depth.as_slice()[i];
            let c: [f32; 3] = if d > sim::buildings::WET_DEPTH {
                let k = (d / 3.0).clamp(0.0, 1.0).sqrt();
                let open = [0.40 - 0.30 * k, 0.66 - 0.32 * k, 0.86 - 0.24 * k];
                let iced = (s.water.ice.as_slice()[i] / sim::water::ICE_COVER_M).clamp(0.0, 1.0);
                crate::palette::mix(open, crate::palette::mix(pal.ice, pal.snow, 0.45), iced)
            } else {
                let lo = crate::palette::mix(pal.grass_deep, pal.grass, h);
                let base = crate::palette::mix(lo, pal.grass_light, h * 0.65);
                let hs = s.height.as_slice();
                let gx = hs[y * n + (x + 1).min(n - 1)] - hs[y * n + x.saturating_sub(1)];
                let gz = hs[(y + 1).min(n - 1) * n + x] - hs[y.saturating_sub(1) * n + x];
                let shade = (1.0 + (-gx - gz) * 0.14).clamp(0.82, 1.16);
                let land = crate::palette::mix(base, pal.snow, pal.winter * (0.72 + 0.22 * h));
                [(land[0] * shade).min(1.0), (land[1] * shade).min(1.0), (land[2] * shade).min(1.0)]
            };
            let o = (py * RES + qx) * 4;
            buf[o..o + 4].copy_from_slice(&[(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, 255]);
        }
    }
    let mut dot = |c: (f32, f32), r: i32, col: [u8; 3]| {
        let m = img.to_map(c);
        let (u, v) = ((m.0 * RES as f32) as i32, (m.1 * RES as f32) as i32);
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (u + dx, v + dy);
                if x >= 0 && y >= 0 && (x as usize) < RES && (y as usize) < RES {
                    let o = (y as usize * RES + x as usize) * 4;
                    buf[o..o + 4].copy_from_slice(&[col[0], col[1], col[2], 255]);
                }
            }
        }
    };
    let big = i32::from(px < 0.6);
    for b in &s.buildings.buildings {
        for c in b.cells().filter(|c| s.fog.explored(*c)) {
            dot((c.0 as f32 + 0.5, c.1 as f32 + 0.5), big, [245, 245, 245]);
        }
    }
    for bv in &s.colony.beavers {
        dot((bv.pos.0, bv.pos.1), big, [232, 132, 58]);
    }
    if let Some(mut image) = images.get_mut(&img.image) {
        image.data = Some(buf);
    }
}

pub(super) fn minimap_click(q: Query<(&Interaction, &RelativeCursorPosition, &TagComp)>, map: Option<Res<MinimapImage>>, sim: Res<Sim>, mut orbit: ResMut<crate::camera::OrbitCamera>) {
    let Some(map) = map else { return };
    for (i, rel, tag) in &q {
        if tag.0 != super::ui::Tag::Minimap || *i != Interaction::Pressed {
            continue;
        }
        let Some(n) = rel.normalized else { continue };
        let size = sim.0.world.size as f32;
        let c = map.from_map(n.x + 0.5, n.y + 0.5);
        let cell = (c.0.clamp(0.0, size - 1.0), c.1.clamp(0.0, size - 1.0));
        orbit.target = cell_world(&sim.0.height, cell);
    }
}
