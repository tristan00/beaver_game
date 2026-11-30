use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::f32::consts::TAU;

pub const CELL: u32 = 64;
pub const COLUMNS: u32 = 16;
const MIPS: u32 = 4;

macro_rules! icons {
    ($($name:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon { $($name),* }
        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$name),*];
            pub fn index(self) -> usize { self as usize }
            pub fn named(name: &str) -> Option<Icon> {
                match name { $(stringify!($name) => Some(Icon::$name),)* _ => None }
            }
        }
    };
}

icons! {
    Food, Logs, Sticks, Mud,
    Dam, Lodge, Canal, Pond, Lock,
    StickPile, FellingCamp,
    RoleForager, RoleFeller, RoleMudDigger, RoleBuilder, RoleHauler,
    ViewWorld, ViewWater, ViewForest,
    ViewElevation, ViewDeposits,
    Idle, Unstaffed, Blocked, Full, Warn, Urgent, Up, Down,
    Check, Cross,
    Pause, Play, Fast2, Fast3, Undo, Pin, Plus, Minus, Focus,
    Expand, Colony, Jobs, Follow, Area, Haul, Back,
    Beaver, Adult, Yearling, Kit, MoodGood, MoodOk, MoodBad, Health,
    Spring, Summer, Autumn, Winter, DrySummer,
    Hourglass, Walk, Tree, Plant, MudBank, Hammer, Crest, Rise, Flood, Push, Drop, Site,
    Building, Home, Upstream, Gauge,
    Widen, Extend,
    Pebbles, Seedling, FoodCache, PebbleHeap, WaterPlant, RoleMender, HaulMound,
    RolePebbler,
    Wolf, Ledger, Territory, Journal, Lookout, RoleSentry, RaftLanding, LockGates, Raft,
    Deer, Rabbit, Bird,
    Cloud, Rain, Storm, Blizzard,
    Remove, Next, Pairing,
    Seedbed, RolePlanter, Field, Irrigated, Loam, ColonyBuild,
}

#[derive(Resource, Clone)]
pub struct Icons {
    pub image: Handle<Image>,
    pub layout: Handle<TextureAtlasLayout>,
    pub skins: Vec<Handle<Image>>,
}

impl Icons {
    pub fn skin(&self, s: crate::skins::Skin) -> Handle<Image> {
        self.skins.get(s as usize).cloned().unwrap_or_default()
    }
}

pub struct IconsPlugin;

impl Plugin for IconsPlugin {
    fn build(&self, _app: &mut App) {}

    fn finish(&self, app: &mut App) {
        let world = app.world_mut();
        let (image, skins) = match world.get_resource_mut::<Assets<Image>>() {
            Some(mut images) => {
                let atlas = images.add(atlas_image());
                let skins = crate::skins::Skin::ALL.iter().map(|s| images.add(crate::skins::image(*s))).collect();
                (atlas, skins)
            }
            None => (Handle::default(), Vec::new()),
        };
        let layout = match world.get_resource_mut::<Assets<TextureAtlasLayout>>() {
            Some(mut layouts) => layouts.add(atlas_layout()),
            None => Handle::default(),
        };
        world.insert_resource(Icons { image, layout, skins });
    }
}

pub fn icon_node(icons: &Icons, icon: Icon, px: f32, color: Color) -> (ImageNode, Node) {
    (
        ImageNode::from_atlas_image(icons.image.clone(), TextureAtlas { layout: icons.layout.clone(), index: icon.index() })
            .with_color(color),
        Node { width: Val::Px(px), height: Val::Px(px), flex_shrink: 0.0, ..default() },
    )
}

fn atlas_rows() -> u32 {
    (Icon::ALL.len() as u32).div_ceil(COLUMNS)
}

fn atlas_layout() -> TextureAtlasLayout {
    TextureAtlasLayout::from_grid(UVec2::splat(CELL), COLUMNS, atlas_rows(), None, None)
}

pub fn rasterize_atlas() -> (u32, u32, Vec<u8>) {
    let (w, h) = (COLUMNS * CELL, atlas_rows() * CELL);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for px in rgba.chunks_exact_mut(4) {
        px[..3].copy_from_slice(&[255, 255, 255]);
    }
    for &icon in Icon::ALL {
        let alpha = rasterize_icon(icon);
        let (cx, cy) = ((icon.index() as u32 % COLUMNS) * CELL, (icon.index() as u32 / COLUMNS) * CELL);
        for y in 0..CELL {
            for x in 0..CELL {
                rgba[(((cy + y) * w + cx + x) * 4 + 3) as usize] = alpha[(y * CELL + x) as usize];
            }
        }
    }
    (w, h, rgba)
}

fn atlas_image() -> Image {
    let (w, h, base) = rasterize_atlas();
    let mut data = base.clone();
    let (mut lw, mut lh, mut level) = (w, h, base);
    for _ in 1..MIPS {
        let (nw, nh) = (lw / 2, lh / 2);
        let mut next = vec![255u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let a = |dx: u32, dy: u32| level[(((2 * y + dy) * lw + 2 * x + dx) * 4 + 3) as usize] as u32;
                next[((y * nw + x) * 4 + 3) as usize] = ((a(0, 0) + a(1, 0) + a(0, 1) + a(1, 1) + 2) / 4) as u8;
            }
        }
        data.extend_from_slice(&next);
        (lw, lh, level) = (nw, nh, next);
    }
    let mut img = Image::new(
        Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        TextureDimension::D2,
        vec![0; 4],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_descriptor.size = Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    img.texture_descriptor.mip_level_count = MIPS;
    img.data = Some(data);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    img
}

fn rasterize_icon(icon: Icon) -> Vec<u8> {
    let mut c = Canvas::new(Xf::ID);
    draw(icon, &mut c);
    c.d.iter().map(|&d| ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect()
}

struct S(Box<dyn Fn(Vec2) -> f32>);

impl S {
    fn new(f: impl Fn(Vec2) -> f32 + 'static) -> S {
        S(Box::new(f))
    }
    fn at(&self, p: Vec2) -> f32 {
        (self.0)(p)
    }
    fn or(self, o: S) -> S {
        S::new(move |p| self.at(p).min(o.at(p)))
    }
    fn minus(self, o: S) -> S {
        S::new(move |p| self.at(p).max(-o.at(p)))
    }
    fn and(self, o: S) -> S {
        S::new(move |p| self.at(p).max(o.at(p)))
    }
    fn grow(self, k: f32) -> S {
        S::new(move |p| self.at(p) - k)
    }
    fn outline(self, w: f32) -> S {
        S::new(move |p| self.at(p).abs() - w * 0.5)
    }
    fn rot(self, cx: f32, cy: f32, deg: f32) -> S {
        let c = v(cx, cy);
        let r = Vec2::from_angle(-deg.to_radians());
        S::new(move |p| self.at(c + r.rotate(p - c)))
    }
    fn above(self, y: f32) -> S {
        S::new(move |p| self.at(p).max(p.y - y))
    }
}

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn union(shapes: Vec<S>) -> S {
    S::new(move |p| shapes.iter().map(|s| s.at(p)).fold(f32::MAX, f32::min))
}

pub(crate) fn sd_circle(p: Vec2, c: Vec2, r: f32) -> f32 {
    (p - c).length() - r
}

pub(crate) fn sd_ellipse(p: Vec2, c: Vec2, r: Vec2, deg: f32) -> f32 {
    let q = if deg == 0.0 { p - c } else { Vec2::from_angle(-deg.to_radians()).rotate(p - c) }.abs();
    let k0 = (q / r).length();
    let k1 = (q / (r * r)).length();
    if k1 < 1e-6 { -r.x.min(r.y) } else { k0 * (k0 - 1.0) / k1 }
}

pub(crate) fn sd_round_rect(p: Vec2, c: Vec2, h: Vec2, r: f32) -> f32 {
    let q = (p - c).abs() - h + Vec2::splat(r);
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - r
}

pub(crate) fn sd_seg(p: Vec2, a: Vec2, b: Vec2, r: f32) -> f32 {
    seg_dist(p, a, b) - r
}

pub(crate) fn sd_poly(p: Vec2, pts: &[Vec2]) -> f32 {
    let n = pts.len();
    let mut d = (p - pts[0]).length_squared();
    let mut s = 1.0f32;
    let mut j = n - 1;
    for i in 0..n {
        let (vi, vj) = (pts[i], pts[j]);
        let e = vj - vi;
        let w = p - vi;
        let b = w - e * (w.dot(e) / e.dot(e).max(1e-9)).clamp(0.0, 1.0);
        d = d.min(b.dot(b));
        let c0 = p.y >= vi.y;
        let c1 = p.y < vj.y;
        let c2 = e.x * w.y > e.y * w.x;
        if (c0 && c1 && c2) || (!c0 && !c1 && !c2) {
            s = -s;
        }
        j = i;
    }
    s * d.sqrt()
}

fn circle(cx: f32, cy: f32, r: f32) -> S {
    let c = v(cx, cy);
    S::new(move |p| sd_circle(p, c, r))
}

fn ring(cx: f32, cy: f32, r: f32, w: f32) -> S {
    circle(cx, cy, r).outline(w)
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> S {
    let (c, r) = (v(cx, cy), v(rx, ry));
    S::new(move |p| sd_ellipse(p, c, r, 0.0))
}

fn rect(cx: f32, cy: f32, hw: f32, hh: f32, rad: f32) -> S {
    let (c, h) = (v(cx, cy), v(hw, hh));
    S::new(move |p| sd_round_rect(p, c, h, rad))
}

fn rect_c(x0: f32, y0: f32, x1: f32, y1: f32, rad: f32) -> S {
    rect((x0 + x1) * 0.5, (y0 + y1) * 0.5, (x1 - x0) * 0.5, (y1 - y0) * 0.5, rad)
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (pa, ba) = (p - a, b - a);
    let t = (pa.dot(ba) / ba.dot(ba).max(1e-6)).clamp(0.0, 1.0);
    (pa - ba * t).length()
}

fn seg(x0: f32, y0: f32, x1: f32, y1: f32, w: f32) -> S {
    let (a, b) = (v(x0, y0), v(x1, y1));
    S::new(move |p| sd_seg(p, a, b, w * 0.5))
}

fn polyline_v(pts: Vec<Vec2>, w: f32) -> S {
    S::new(move |p| pts.windows(2).map(|s| seg_dist(p, s[0], s[1])).fold(f32::MAX, f32::min) - w * 0.5)
}

fn polyline(pts: &[(f32, f32)], w: f32) -> S {
    polyline_v(pts.iter().map(|&(x, y)| v(x, y)).collect(), w)
}

fn poly_v(pts: Vec<Vec2>) -> S {
    S::new(move |p| sd_poly(p, &pts))
}

fn poly(pts: &[(f32, f32)]) -> S {
    poly_v(pts.iter().map(|&(x, y)| v(x, y)).collect())
}

fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, w: f32) -> S {
    let c = v(cx, cy);
    let span = a1 - a0;
    let e0 = c + Vec2::from_angle(a0.to_radians()) * r;
    let e1 = c + Vec2::from_angle(a1.to_radians()) * r;
    S::new(move |p| {
        let q = p - c;
        let a = q.y.atan2(q.x).to_degrees();
        let t = (a - a0).rem_euclid(360.0);
        let d = if t <= span { (q.length() - r).abs() } else { (p - e0).length().min((p - e1).length()) };
        d - w * 0.5
    })
}

fn qbez_pts(a: Vec2, c: Vec2, b: Vec2, n: usize) -> Vec<Vec2> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            a * (1.0 - t) * (1.0 - t) + c * 2.0 * t * (1.0 - t) + b * t * t
        })
        .collect()
}

fn qbez(a: (f32, f32), c: (f32, f32), b: (f32, f32), w: f32) -> S {
    polyline_v(qbez_pts(v(a.0, a.1), v(c.0, c.1), v(b.0, b.1), 20), w)
}

fn leaf(a: (f32, f32), b: (f32, f32), width: f32) -> S {
    let (a, b) = (v(a.0, a.1), v(b.0, b.1));
    let m = (a + b) * 0.5;
    let n = (b - a).perp().normalize() * width;
    let mut pts = qbez_pts(a, m + n, b, 16);
    pts.extend(qbez_pts(b, m - n, a, 16).into_iter().skip(1));
    poly_v(pts)
}

fn wave(x0: f32, x1: f32, y: f32, amp: f32, periods: f32, w: f32) -> S {
    let pts = (0..=40)
        .map(|i| {
            let t = i as f32 / 40.0;
            v(x0 + (x1 - x0) * t, y - amp * (t * periods * TAU).sin())
        })
        .collect();
    polyline_v(pts, w)
}

fn radial(n: usize, cx: f32, cy: f32, f: impl Fn() -> S) -> S {
    union((0..n).map(|i| f().rot(cx, cy, i as f32 * 360.0 / n as f32)).collect())
}

#[derive(Clone, Copy)]
struct Xf {
    o: Vec2,
    k: f32,
    r: Vec2,
}

impl Xf {
    const ID: Xf = Xf { o: Vec2::ZERO, k: 1.0, r: Vec2::X };
    fn to_local(&self, p: Vec2) -> Vec2 {
        v(self.r.x, -self.r.y).rotate(p - self.o) / self.k
    }
    fn then(&self, child: Xf) -> Xf {
        Xf { o: self.o + self.r.rotate(child.o) * self.k, k: self.k * child.k, r: self.r.rotate(child.r) }
    }
}

struct Canvas {
    d: Vec<f32>,
    xf: Xf,
}

const W: f32 = 5.5;
const GAP: f32 = 3.0;

impl Canvas {
    fn new(xf: Xf) -> Self {
        Canvas { d: vec![1e3; (CELL * CELL) as usize], xf }
    }
    fn each(&mut self, s: &S, op: impl Fn(f32, f32) -> f32) {
        for y in 0..CELL {
            for x in 0..CELL {
                let p = v(x as f32 + 0.5, y as f32 + 0.5);
                let i = (y * CELL + x) as usize;
                let d = s.at(self.xf.to_local(p)) * self.xf.k;
                self.d[i] = op(self.d[i], d);
            }
        }
    }
    fn add(&mut self, s: S) {
        self.each(&s, f32::min);
    }
    fn cut(&mut self, s: S) {
        self.each(&s, |a, b| a.max(-b));
    }
    fn knock(&mut self, s: S) {
        let g = GAP * self.xf.k;
        self.each(&s, move |a, b| a.max(g - b).min(b));
    }
    fn part(&mut self, cx: f32, cy: f32, k: f32, deg: f32, gap: f32, f: impl FnOnce(&mut Canvas)) {
        let r = Vec2::from_angle(deg.to_radians());
        let child = Xf { o: v(cx, cy) - r.rotate(v(32.0, 32.0)) * k, k, r };
        let mut sub = Canvas::new(self.xf.then(child));
        f(&mut sub);
        let g = gap * self.xf.k;
        for (a, &b) in self.d.iter_mut().zip(&sub.d) {
            *a = if gap > 0.0 { a.max(g - b).min(b) } else { a.min(b) };
        }
    }
    fn cut_part(&mut self, cx: f32, cy: f32, k: f32, deg: f32, grow: f32, f: impl FnOnce(&mut Canvas)) {
        let r = Vec2::from_angle(deg.to_radians());
        let child = Xf { o: v(cx, cy) - r.rotate(v(32.0, 32.0)) * k, k, r };
        let mut sub = Canvas::new(self.xf.then(child));
        f(&mut sub);
        let g = grow * self.xf.k;
        for (a, &b) in self.d.iter_mut().zip(&sub.d) {
            *a = a.max(g - b);
        }
    }
}

fn head(c: &mut Canvas) {
    c.add(circle(15.0, 17.5, 7.2).or(circle(49.0, 17.5, 7.2)));
    c.add(ellipse(32.0, 32.5, 22.0, 18.5));
    c.add(ellipse(32.0, 39.5, 23.0, 11.5));
    c.cut(circle(22.5, 28.5, 3.8).or(circle(41.5, 28.5, 3.8)));
    c.cut(ellipse(32.0, 37.5, 6.2, 4.0));
    c.knock(rect_c(25.5, 45.5, 38.5, 57.5, 2.2));
    c.cut(seg(32.0, 46.5, 32.0, 59.0, 2.6));
}

fn mallet(c: &mut Canvas) {
    c.part(32.0, 32.0, 1.0, -40.0, 0.0, |c| {
        c.add(rect_c(12.0, 11.0, 52.0, 29.0, 5.0));
        c.add(rect_c(27.0, 27.0, 37.0, 58.0, 4.0));
        c.cut(seg(19.0, 14.0, 19.0, 26.0, 2.6).or(seg(45.0, 14.0, 45.0, 26.0, 2.6)));
    });
}

fn axe(c: &mut Canvas) {
    c.part(32.0, 32.0, 1.0, -40.0, 0.0, |c| {
        c.add(qbez((30.0, 10.0), (26.0, 34.0), (31.0, 58.0), 7.5));
        c.add(
            poly(&[(25.0, 14.0), (49.0, 8.0), (54.0, 23.0), (48.0, 38.0), (26.0, 29.0)])
                .grow(2.0),
        );
        c.cut(qbez((46.0, 12.0), (49.0, 23.0), (45.0, 34.0), 3.2));
    });
}

fn shovel(c: &mut Canvas) {
    c.part(32.0, 32.0, 1.0, -40.0, 0.0, |c| {
        c.add(rect_c(21.0, 5.0, 43.0, 16.0, 4.0).outline(5.0));
        c.add(rect_c(28.0, 15.0, 36.0, 36.0, 3.0));
        c.add(poly(&[(18.0, 34.0), (46.0, 34.0), (44.0, 50.0), (32.0, 59.0), (20.0, 50.0)]).grow(2.0));
    });
}

fn pebbles_shape(c: &mut Canvas) {
    c.add(poly(&[(6.0, 48.0), (11.0, 31.0), (26.0, 29.0), (34.0, 41.0), (28.0, 54.0), (13.0, 55.0)]).grow(2.2));
    c.knock(poly(&[(30.0, 25.0), (37.0, 12.0), (52.0, 13.0), (57.0, 25.0), (49.0, 34.0), (36.0, 34.0)]).grow(2.2));
    c.knock(ellipse(47.0, 48.0, 11.0, 8.2));
}

fn berries(c: &mut Canvas) {
    c.add(circle(21.0, 44.0, 12.0));
    c.knock(circle(43.0, 41.0, 12.0));
    c.cut(circle(16.5, 40.0, 3.0).or(circle(38.5, 37.0, 3.0)));
    c.add(qbez((21.0, 33.0), (24.0, 18.0), (35.0, 10.0), 4.8));
    c.add(qbez((43.0, 30.0), (41.0, 18.0), (35.0, 10.0), 4.8));
    c.add(leaf((35.0, 11.0), (57.0, 7.0), 11.5));
}

fn eye(c: &mut Canvas) {
    c.add(circle(32.0, 52.0, 32.0).and(circle(32.0, 12.0, 32.0)).grow(1.0));
    c.cut(circle(32.0, 32.0, 11.5));
    c.add(circle(32.0, 32.0, 6.2));
}

fn pine(c: &mut Canvas) {
    c.add(
        poly(&[
            (32.0, 6.0),
            (46.0, 21.0),
            (40.0, 21.0),
            (52.0, 35.0),
            (45.0, 35.0),
            (56.0, 48.0),
            (8.0, 48.0),
            (19.0, 35.0),
            (12.0, 35.0),
            (24.0, 21.0),
            (18.0, 21.0),
        ])
        .grow(1.2),
    );
    c.add(rect_c(27.0, 44.0, 37.0, 58.0, 1.5));
}

fn round_tree(c: &mut Canvas) {
    c.add(seg(32.0, 34.0, 32.0, 58.0, 8.0));
    c.knock(circle(32.0, 22.0, 15.0).or(circle(19.0, 31.0, 11.5)).or(circle(45.0, 31.0, 11.5)).or(rect_c(19.0, 28.0, 45.0, 42.5, 8.0)));
}

fn mud_pile(c: &mut Canvas) {
    c.add(ellipse(30.0, 48.0, 25.0, 9.0));
    c.add(ellipse(24.0, 39.0, 15.0, 11.0));
    c.add(ellipse(41.0, 44.0, 13.0, 7.5));
    c.add(poly(&[(14.0, 38.0), (24.0, 19.0), (35.0, 36.0)]).grow(3.0));
    c.add(ellipse(49.0, 21.0, 6.8, 8.8).rot(49.0, 21.0, 28.0));
}

fn watchtower(c: &mut Canvas) {
    c.add(seg(23.0, 28.0, 13.0, 58.0, 6.5).or(seg(41.0, 28.0, 51.0, 58.0, 6.5)));
    c.add(seg(19.0, 40.0, 45.0, 40.0, 5.5).or(seg(16.0, 51.0, 48.0, 51.0, 5.5)));
    c.add(rect_c(13.0, 23.0, 51.0, 30.0, 2.0));
    c.add(seg(19.0, 14.0, 19.0, 25.0, 5.2).or(seg(45.0, 14.0, 45.0, 25.0, 5.2)));
    c.add(poly(&[(32.0, 5.0), (55.0, 16.0), (9.0, 16.0)]).grow(1.5));
}

fn drop_shape() -> S {
    circle(32.0, 40.0, 16.0).or(poly(&[(32.0, 5.0), (46.1, 32.5), (17.9, 32.5)]).grow(0.8))
}

fn heart() -> S {
    circle(21.0, 24.0, 12.2)
        .or(circle(43.0, 24.0, 12.2))
        .or(poly(&[(10.2, 28.5), (32.0, 53.0), (53.8, 28.5), (32.0, 25.0)]).grow(0.8))
}

fn cloud() -> S {
    union(vec![circle(21.0, 36.0, 11.0), circle(35.0, 28.0, 15.0), circle(48.0, 37.0, 10.0), rect_c(10.0, 36.0, 58.0, 47.0, 5.5)])
}

fn sun(c: &mut Canvas, r: f32, ray0: f32, ray1: f32) {
    c.add(circle(32.0, 32.0, r));
    c.add(radial(8, 32.0, 32.0, || seg(32.0, 32.0 - ray0, 32.0, 32.0 - ray1, 5.5)));
}

fn face(c: &mut Canvas) {
    c.add(circle(32.0, 32.0, 25.0));
    c.cut(circle(22.5, 26.5, 4.0).or(circle(41.5, 26.5, 4.0)));
}

fn sprout(c: &mut Canvas) {
    c.add(leaf((32.0, 57.0), (32.0, 6.0), 17.0));
    c.knock(leaf((30.0, 57.0), (5.0, 26.0), 13.0));
    c.knock(leaf((34.0, 57.0), (59.0, 26.0), 13.0));
}

fn seedling(c: &mut Canvas) {
    c.add(seg(32.0, 54.0, 32.0, 24.0, 5.8));
    c.add(leaf((31.0, 37.0), (8.0, 19.0), 14.0));
    c.add(leaf((33.0, 26.0), (56.0, 8.0), 15.0));
    c.add(ellipse(32.0, 57.0, 18.0, 7.0).above(57.0));
}

fn tri_rounded(pts: &[(f32, f32)]) -> S {
    poly(pts).grow(2.5)
}

fn draw(icon: Icon, c: &mut Canvas) {
    use Icon::*;
    match icon {
        Food => berries(c),
        Logs => {
            for (x, y) in [(19.0, 45.0), (45.0, 45.0), (32.0, 22.0)] {
                c.add(circle(x, y, 12.5));
                c.cut(ring(x, y, 7.0, 3.0));
            }
        }
        Sticks => {
            c.add(seg(7.0, 42.0, 57.0, 22.0, 6.2));
            c.add(seg(13.0, 53.0, 51.0, 11.0, 6.2));
            c.add(seg(24.0, 57.0, 40.0, 7.0, 6.2));
            c.knock(seg(22.0, 22.0, 42.0, 42.0, 7.6));
        }
        Mud => mud_pile(c),
        Dam => {
            c.add(wave(4.0, 24.0, 24.0, 3.0, 0.8, 6.4));
            c.add(wave(4.0, 24.0, 40.0, 3.0, 0.8, 6.4));
            c.add(poly(&[(25.0, 12.0), (39.0, 12.0), (50.0, 54.0), (24.0, 54.0)]).grow(2.0));
            c.add(seg(50.0, 52.0, 60.0, 52.0, 6.2));
        }
        Lodge => {
            c.add(seg(24.0, 9.0, 38.0, 24.0, 5.2).or(seg(40.0, 9.0, 26.0, 24.0, 5.2)));
            c.knock(ellipse(32.0, 55.0, 26.0, 33.0).above(55.0));
            c.cut(rect_c(23.0, 34.0, 41.0, 56.0, 9.0));
            c.add(seg(6.0, 56.0, 58.0, 56.0, 5.0));
        }
        Canal => {
            c.add(poly(&[(4.0, 21.0), (12.0, 21.0), (16.0, 49.0), (48.0, 49.0), (52.0, 21.0), (60.0, 21.0), (60.0, 56.0), (4.0, 56.0)]).grow(1.5));
            c.add(wave(18.0, 46.0, 33.0, 4.2, 1.0, 8.6));
        }
        Lock => {
            c.add(rect_c(4.0, 36.0, 34.0, 56.0, 2.0));
            c.add(rect_c(30.0, 48.0, 60.0, 56.0, 2.0));
            c.add(rect_c(28.0, 12.0, 36.0, 56.0, 2.5));
            c.add(wave(4.0, 23.0, 22.0, 3.8, 1.0, 6.2));
            c.add(wave(41.0, 60.0, 37.0, 3.8, 1.0, 6.2));
            c.add(seg(50.0, 9.0, 50.0, 19.0, 5.4));
            c.add(tri_rounded(&[(50.0, 25.0), (42.0, 16.0), (58.0, 16.0)]));
        }
        StickPile => {
            c.add(seg(8.0, 51.0, 56.0, 51.0, 8.8));
            c.knock(seg(10.0, 39.0, 54.0, 23.0, 8.8));
            c.knock(seg(12.0, 22.0, 54.0, 39.0, 8.8));
        }
        FellingCamp => {
            c.add(poly(&[(14.0, 34.0), (48.0, 34.0), (50.0, 48.0), (58.0, 56.0), (6.0, 56.0), (14.0, 48.0)]).grow(1.8));
            c.cut(ellipse(31.0, 34.0, 13.0, 3.2));
            c.knock(seg(28.0, 31.0, 52.0, 9.0, 6.2));
            c.add(poly(&[(25.0, 33.0), (21.0, 17.0), (35.0, 15.0), (37.0, 26.0)]).grow(1.5));
        }

        RoleForager => {
            c.add(arc(32.0, 27.0, 21.0, 185.0, 355.0, 5.2));
            c.knock(circle(21.0, 27.0, 7.5).or(circle(32.0, 24.0, 7.8)).or(circle(43.0, 27.0, 7.5)));
            c.knock(poly(&[(8.0, 33.0), (56.0, 33.0), (49.0, 56.0), (15.0, 56.0)]).grow(2.2));
        }
        RoleFeller => axe(c),
        RoleMudDigger => shovel(c),
        RoleBuilder => {
            c.part(32.0, 32.0, 1.0, -40.0, 0.0, |c| {
                c.add(poly(&[(20.0, 6.0), (42.0, 6.0), (45.0, 44.0), (19.0, 44.0)]).grow(1.5));
                for y in [13.0, 25.0, 37.0] {
                    c.cut(tri_rounded(&[(45.0, y - 4.8), (33.0, y), (45.0, y + 4.8)]));
                }
                c.add(rect_c(16.0, 44.0, 47.0, 58.0, 4.5));
                c.cut(rect_c(24.0, 48.0, 39.0, 54.0, 2.0));
            });
        }
        RoleMender => {
            c.part(32.0, 32.0, 1.0, 42.0, 0.0, |c| {
                c.add(rect_c(26.5, 19.0, 37.5, 57.0, 5.0));
                c.add(circle(32.0, 19.0, 13.5));
                c.cut(rect_c(26.5, 4.0, 37.5, 21.0, 2.5));
            });
        }
        HaulMound => {
            c.add(qbez((12.0, 29.0), (30.0, 6.0), (49.0, 23.0), 5.8));
            c.add(tri_rounded(&[(54.0, 29.0), (50.0, 14.0), (39.0, 25.0)]));
            c.add(ellipse(32.0, 56.0, 25.0, 17.0).above(56.0));
            c.add(rect_c(7.0, 52.0, 57.0, 57.0, 2.0));
        }
        RoleHauler => {
            c.add(seg(6.0, 21.0, 18.0, 33.0, 7.4));
            c.add(circle(30.0, 24.0, 9.8).or(circle(45.0, 26.0, 9.2)));
            c.knock(poly(&[(14.0, 29.0), (58.0, 32.0), (51.0, 47.0), (20.0, 47.0)]).grow(2.0));
            c.knock(circle(44.0, 49.5, 10.2));
            c.cut(circle(44.0, 49.5, 4.0));
            c.add(seg(23.0, 44.0, 20.0, 56.0, 7.2));
        }
        RolePebbler => {
            c.part(32.0, 32.0, 1.0, -40.0, 0.0, |c| {
                c.add(rect_c(28.0, 12.0, 36.0, 58.0, 3.5));
                c.add(qbez((9.0, 24.0), (32.0, 7.0), (55.0, 24.0), 8.2));
                c.cut(circle(9.0, 26.0, 3.2).or(circle(55.0, 26.0, 3.2)));
            });
        }
        RoleSentry => {
            c.add(poly(&[(32.0, 6.0), (55.0, 15.0), (52.0, 39.0), (32.0, 58.0), (12.0, 39.0), (9.0, 15.0)]).grow(2.0));
            c.cut_part(32.0, 30.0, 0.54, 0.0, 0.0, eye);
        }
        RaftLanding => {
            c.add(seg(32.0, 5.0, 32.0, 17.0, 7.4));
            c.add(tri_rounded(&[(32.0, 24.0), (19.0, 12.0), (45.0, 12.0)]));
            c.add(rect_c(7.0, 31.0, 57.0, 42.0, 4.5));
            c.add(wave(6.0, 58.0, 55.0, 3.6, 1.5, 7.4));
        }
        LockGates => {
            c.add(rect_c(6.0, 8.0, 58.0, 16.0, 2.5));
            c.add(rect_c(8.0, 10.0, 16.0, 46.0, 2.0).or(rect_c(48.0, 10.0, 56.0, 46.0, 2.0)));
            c.add(rect_c(21.0, 19.0, 43.0, 40.0, 2.0));
            c.cut(seg(32.0, 18.0, 32.0, 41.0, 3.6));
            c.add(wave(6.0, 58.0, 54.0, 3.6, 1.5, 7.8));
        }
        Raft => {
            c.add(seg(28.0, 9.0, 28.0, 36.0, 5.4));
            c.add(poly(&[(33.0, 10.0), (54.0, 28.0), (33.0, 28.0)]).grow(1.8));
            c.add(rect_c(9.0, 34.0, 55.0, 42.0, 3.5));
            c.add(circle(16.0, 41.0, 7.0).or(circle(32.0, 41.0, 7.0)).or(circle(48.0, 41.0, 7.0)));
            c.add(wave(6.0, 58.0, 56.0, 3.4, 1.5, 7.4));
        }
        Lookout => watchtower(c),
        ViewWorld => {
            c.add(circle(47.0, 16.0, 8.0));
            c.add(poly(&[(5.0, 55.0), (22.0, 20.0), (38.0, 44.0), (47.0, 32.0), (59.0, 55.0)]).grow(1.8));
            c.cut(poly(&[(22.0, 25.0), (27.0, 33.0), (22.0, 31.0), (17.0, 33.0)]));
        }
        ViewWater => {
            c.add(wave(6.0, 58.0, 18.0, 4.2, 1.5, 6.2));
            c.add(wave(6.0, 58.0, 33.0, 4.2, 1.5, 6.2));
            c.add(wave(6.0, 58.0, 48.0, 4.2, 1.5, 6.2));
        }
        ViewForest => {
            c.part(22.0, 36.0, 0.7, 0.0, 0.0, pine);
            c.part(42.0, 31.0, 0.8, 0.0, 3.0, pine);
        }
        ViewElevation => {
            c.add(S::new(|p| {
                let q = p - v(32.0, 32.0);
                let r = q.length();
                let a = q.y.atan2(q.x);
                let d = r - (r / 18.0).min(1.0) * (3.8 * (2.0 * a - 0.8).sin() + 2.4 * (3.0 * a + 0.4).cos());
                (d - 6.0).abs().min((d - 14.8).abs()).min((d - 23.6).abs()) - 2.3
            }));
        }
        ViewDeposits => {
            c.add(poly(&[(32.0, 7.0), (42.0, 21.0), (38.0, 52.0), (26.0, 52.0), (22.0, 21.0)]).grow(1.5).rot(32.0, 52.0, 5.0));
            c.part(32.0, 32.0, 1.0, 0.0, 4.5, |c| {
                c.add(poly(&[(19.0, 20.0), (27.0, 31.0), (25.0, 52.0), (14.0, 52.0), (12.0, 32.0)]).grow(1.5).rot(22.0, 52.0, -28.0));
                c.add(poly(&[(45.0, 18.0), (53.0, 30.0), (50.0, 52.0), (39.0, 52.0), (37.0, 30.0)]).grow(1.5).rot(42.0, 52.0, 30.0));
            });
            c.add(rect_c(8.0, 51.0, 56.0, 57.0, 2.5));
        }
        Idle => {
            c.add(circle(32.0, 33.0, 23.0).minus(circle(45.0, 24.0, 19.0)));
        }
        Unstaffed => {
            c.add(circle(33.0, 21.0, 13.0));
            c.add(ellipse(33.0, 56.0, 22.5, 17.5).above(56.0));
            c.part(32.0, 32.0, 1.0, 0.0, 3.4, |c| c.add(seg(9.0, 9.0, 55.0, 55.0, 6.8)));
        }
        Blocked => {
            c.add(circle(32.0, 32.0, 26.0));
            c.cut(rect_c(15.0, 28.0, 49.0, 36.0, 2.0));
        }
        Full => {
            c.add(rect_c(10.0, 9.0, 17.5, 56.0, 2.5).or(rect_c(46.5, 9.0, 54.0, 56.0, 2.5)));
            c.add(rect_c(10.0, 48.5, 54.0, 56.0, 2.5));
            for y in [9.5, 22.5, 35.5] {
                c.add(rect_c(21.5, y, 42.5, y + 8.5, 2.2));
            }
        }
        Warn => {
            c.add(tri_rounded(&[(32.0, 8.0), (57.0, 53.0), (7.0, 53.0)]));
            c.cut(seg(32.0, 23.0, 32.0, 38.0, 5.5));
            c.cut(circle(32.0, 46.5, 3.2));
        }
        Urgent => {
            c.add(poly(&[(32.0, 7.0), (57.0, 32.0), (32.0, 57.0), (7.0, 32.0)]).grow(2.5));
            c.cut(seg(32.0, 19.0, 32.0, 36.0, 6.0));
            c.cut(circle(32.0, 45.5, 3.5));
        }
        Up => c.add(tri_rounded(&[(32.0, 12.0), (53.0, 49.0), (11.0, 49.0)])),
        Down => c.add(tri_rounded(&[(32.0, 52.0), (11.0, 15.0), (53.0, 15.0)])),
        Check => c.add(polyline(&[(11.0, 33.0), (25.0, 47.0), (53.0, 17.0)], 8.0)),
        Cross => c.add(seg(14.0, 14.0, 50.0, 50.0, 8.0).or(seg(50.0, 14.0, 14.0, 50.0, 8.0))),
        Pause => c.add(rect_c(14.0, 10.0, 27.0, 54.0, 3.0).or(rect_c(37.0, 10.0, 50.0, 54.0, 3.0))),
        Play => c.add(tri_rounded(&[(19.0, 12.0), (52.0, 32.0), (19.0, 52.0)])),
        Fast2 => {
            c.add(tri_rounded(&[(7.0, 15.0), (29.0, 32.0), (7.0, 49.0)]));
            c.knock(tri_rounded(&[(32.0, 15.0), (54.0, 32.0), (32.0, 49.0)]));
        }
        Fast3 => {
            c.add(tri_rounded(&[(6.0, 18.0), (20.0, 32.0), (6.0, 46.0)]));
            c.knock(tri_rounded(&[(24.0, 18.0), (38.0, 32.0), (24.0, 46.0)]));
            c.knock(tri_rounded(&[(42.0, 18.0), (56.0, 32.0), (42.0, 46.0)]));
        }
        Undo => {
            c.add(arc(35.0, 36.0, 18.0, 180.0, 400.0, 7.0));
            c.add(tri_rounded(&[(6.0, 31.0), (27.0, 31.0), (16.5, 45.0)]));
        }
        Pin => c.part(32.0, 32.0, 1.0, 35.0, 0.0, |c| {
            c.add(rect_c(20.0, 6.0, 44.0, 14.0, 3.0));
            c.add(poly(&[(25.0, 13.0), (39.0, 13.0), (42.0, 34.0), (22.0, 34.0)]));
            c.add(rect_c(14.0, 33.0, 50.0, 40.0, 3.0));
            c.add(seg(32.0, 40.0, 32.0, 59.0, 4.0));
        }),
        Plus => c.add(seg(32.0, 11.0, 32.0, 53.0, 9.0).or(seg(11.0, 32.0, 53.0, 32.0, 9.0))),
        Minus => c.add(seg(11.0, 32.0, 53.0, 32.0, 8.5)),
        Focus => {
            c.add(ring(32.0, 32.0, 17.0, W));
            c.add(seg(32.0, 5.0, 32.0, 18.0, W).or(seg(32.0, 46.0, 32.0, 59.0, W)));
            c.add(seg(5.0, 32.0, 18.0, 32.0, W).or(seg(46.0, 32.0, 59.0, 32.0, W)));
            c.add(circle(32.0, 32.0, 4.5));
        }
        Expand => c.add(polyline(&[(22.0, 14.0), (42.0, 32.0), (22.0, 50.0)], 8.0)),
        Colony => {
            c.add(seg(39.0, 13.0, 49.0, 24.0, 4.6).or(seg(51.0, 13.0, 41.0, 24.0, 4.6)));
            c.knock(ellipse(45.0, 54.0, 15.5, 28.0).above(54.0));
            c.cut(rect_c(40.5, 40.0, 49.5, 55.0, 4.5));
            c.part(32.0, 32.0, 1.0, 0.0, 4.4, |c| {
                c.add(seg(16.0, 17.0, 29.0, 30.0, 4.8).or(seg(31.0, 17.0, 18.0, 30.0, 4.8)));
                c.knock(ellipse(23.5, 54.0, 19.5, 25.0).above(54.0));
                c.cut(rect_c(17.0, 40.0, 30.0, 55.0, 6.5));
            });
            c.add(seg(4.0, 55.0, 60.0, 55.0, 5.0));
        }
        Jobs => {
            for y in [16.0, 32.0, 48.0] {
                c.add(circle(13.0, y, 5.0));
                c.add(rect_c(23.0, y - 4.0, 55.0, y + 4.0, 3.0));
            }
        }
        Follow => eye(c),
        Area => {
            for (x, y) in [(11.0, 13.0), (53.0, 13.0), (11.0, 51.0), (53.0, 51.0)] {
                c.add(rect(x, y, 5.5, 5.5, 1.5));
            }
            c.add(seg(23.0, 13.0, 41.0, 13.0, 4.5).or(seg(23.0, 51.0, 41.0, 51.0, 4.5)));
            c.add(seg(11.0, 25.0, 11.0, 39.0, 4.5).or(seg(53.0, 25.0, 53.0, 39.0, 4.5)));
        }
        Haul => {
            c.add(rect_c(12.0, 11.0, 52.0, 29.0, 5.0));
            c.cut(seg(32.0, 9.0, 32.0, 31.0, 5.2));
            c.add(seg(8.0, 46.0, 43.0, 46.0, 8.0));
            c.add(tri_rounded(&[(58.0, 46.0), (41.0, 35.0), (41.0, 57.0)]));
        }
        Back => {
            c.add(seg(13.0, 32.0, 53.0, 32.0, 7.0));
            c.add(polyline(&[(30.0, 14.0), (12.0, 32.0), (30.0, 50.0)], 7.0));
        }
        Beaver => head(c),
        Adult => {
            c.add(ellipse(14.0, 47.0, 12.5, 7.0).rot(14.0, 47.0, 14.0));
            c.knock(ellipse(36.0, 40.0, 15.5, 16.5));
            c.add(circle(42.0, 19.0, 11.0));
            c.add(ellipse(50.0, 22.0, 7.5, 6.2));
            c.add(circle(36.0, 10.0, 4.4));
            c.add(ellipse(51.0, 35.0, 6.0, 3.8).rot(51.0, 35.0, 15.0));
            c.cut(circle(46.0, 17.5, 2.8));
        }
        Yearling => {
            c.add(ellipse(11.0, 39.0, 11.0, 6.5).rot(11.0, 39.0, -10.0));
            c.knock(ellipse(35.0, 34.0, 17.5, 12.2).rot(35.0, 34.0, -8.0));
            c.add(circle(50.5, 26.5, 9.8));
            c.add(circle(46.0, 17.5, 4.4));
            c.add(seg(26.0, 42.0, 22.0, 55.0, 6.2).or(seg(43.0, 40.0, 49.0, 53.0, 6.2)));
            c.cut(circle(53.5, 25.0, 2.6));
        }
        Kit => {
            c.add(ellipse(11.0, 49.0, 10.0, 5.0));
            c.add(ellipse(29.0, 45.0, 14.5, 11.0).above(55.0));
            c.add(circle(43.5, 33.5, 13.5));
            c.add(ellipse(51.5, 36.5, 7.0, 6.0));
            c.add(circle(36.0, 20.5, 4.6));
            c.add(ellipse(43.5, 52.0, 5.5, 3.5));
            c.cut(circle(48.5, 31.0, 3.4));
        }
        MoodGood => {
            face(c);
            c.cut(arc(32.0, 33.0, 13.0, 28.0, 152.0, 5.2));
        }
        MoodOk => {
            face(c);
            c.cut(seg(20.0, 43.0, 44.0, 43.0, 5.2));
        }
        MoodBad => {
            face(c);
            c.cut(arc(32.0, 54.0, 13.0, 215.0, 325.0, 5.2));
        }
        Health => c.add(heart()),
        Pairing => {
            c.part(23.0, 31.0, 0.68, -10.0, 0.0, |c| c.add(heart()));
            c.part(41.0, 34.0, 0.68, 10.0, 3.2, |c| c.add(heart()));
        }
        Spring => {
            c.add(radial(5, 32.0, 32.0, || circle(32.0, 15.5, 10.0)));
            c.cut(circle(32.0, 32.0, 8.0));
        }
        Summer => sun(c, 13.0, 19.5, 27.0),
        Autumn => {
            c.part(32.0, 31.0, 1.0, 35.0, 0.0, |c| {
                c.add(leaf((32.0, 50.0), (32.0, 5.0), 40.0));
                c.add(seg(32.0, 48.0, 32.0, 61.0, 5.0));
                c.cut(seg(32.0, 18.0, 32.0, 50.0, 3.2));
                c.cut(seg(32.0, 36.0, 21.0, 27.0, 3.0).or(seg(32.0, 36.0, 43.0, 27.0, 3.0)));
            });
        }
        Winter => {
            c.add(radial(3, 32.0, 32.0, || seg(32.0, 5.0, 32.0, 59.0, 6.6)));
            c.add(radial(6, 32.0, 32.0, || polyline(&[(23.0, 7.0), (32.0, 15.0), (41.0, 7.0)], 6.0)));
        }
        DrySummer => {
            c.add(circle(32.0, 36.0, 15.5).above(36.0));
            for deg in [-52.0f32, 0.0, 52.0] {
                c.add(seg(32.0, 15.0, 32.0, 6.0, 7.6).rot(32.0, 36.0, deg));
            }
            c.add(rect_c(5.0, 43.0, 59.0, 57.0, 3.0));
            c.cut(polyline(&[(27.0, 40.0), (36.0, 50.0), (26.0, 60.0)], 8.6));
        }
        Hourglass => {
            c.add(rect_c(11.0, 5.0, 53.0, 13.0, 2.5).or(rect_c(11.0, 51.0, 53.0, 59.0, 2.5)));
            c.add(poly(&[(16.0, 13.0), (48.0, 13.0), (32.0, 33.0)]).grow(1.0));
            c.add(poly(&[(16.0, 51.0), (48.0, 51.0), (32.0, 31.0)]).grow(1.0));
            c.cut(poly(&[(22.0, 16.0), (42.0, 16.0), (32.0, 27.0)]));
        }
        Walk => {
            c.part(32.0, 33.0, 1.0, -14.0, 0.0, |c| {
                c.add(ellipse(32.0, 43.0, 15.5, 12.0));
                c.add(ellipse(14.0, 24.0, 6.5, 8.5).rot(14.0, 24.0, -24.0));
                c.add(ellipse(32.0, 16.0, 6.5, 9.0));
                c.add(ellipse(50.0, 24.0, 6.5, 8.5).rot(50.0, 24.0, 24.0));
            });
        }
        Tree => round_tree(c),
        Pebbles => pebbles_shape(c),
        Seedling => seedling(c),
        FoodCache => {
            c.add(poly(&[(19.0, 8.0), (45.0, 8.0), (37.0, 21.0), (27.0, 21.0)]).grow(2.8));
            c.cut(circle(32.0, 5.0, 5.0));
            c.add(ellipse(32.0, 41.0, 21.5, 17.5).or(ellipse(32.0, 46.0, 23.5, 12.0)));
            c.cut(rect_c(10.0, 19.0, 54.0, 25.0, 2.0));
        }
        Wolf => {
            c.add(tri_rounded(&[(12.0, 3.0), (28.0, 17.0), (11.0, 27.0)]).or(tri_rounded(&[(52.0, 3.0), (36.0, 17.0), (53.0, 27.0)])));
            c.add(poly(&[(9.0, 22.0), (22.0, 14.0), (42.0, 14.0), (55.0, 22.0), (51.0, 38.0), (38.0, 58.0), (26.0, 58.0), (13.0, 38.0)]).grow(1.0));
            c.cut(seg(19.0, 30.0, 27.0, 34.0, 4.5).or(seg(45.0, 30.0, 37.0, 34.0, 4.5)));
            c.cut(ellipse(32.0, 51.0, 5.5, 3.8));
        }
        Deer => {
            c.add(polyline(&[(24.0, 21.0), (15.0, 11.0), (11.0, 4.0)], 6.2).or(polyline(&[(15.0, 11.0), (5.0, 9.0)], 5.4)));
            c.add(polyline(&[(40.0, 21.0), (49.0, 11.0), (53.0, 4.0)], 6.2).or(polyline(&[(49.0, 11.0), (59.0, 9.0)], 5.4)));
            c.add(ellipse(14.0, 27.0, 9.0, 4.8).or(ellipse(50.0, 27.0, 9.0, 4.8)));
            c.add(poly(&[(21.0, 21.0), (43.0, 21.0), (41.0, 45.0), (36.0, 59.0), (28.0, 59.0), (23.0, 45.0)]).grow(1.8));
            c.cut(circle(26.0, 33.0, 3.0).or(circle(38.0, 33.0, 3.0)));
        }
        Rabbit => {
            c.add(ellipse(23.0, 18.0, 6.0, 16.0).or(ellipse(41.0, 18.0, 6.0, 16.0)));
            c.add(ellipse(32.0, 44.0, 18.0, 15.0));
            c.cut(circle(25.0, 41.0, 2.8).or(circle(39.0, 41.0, 2.8)));
            c.cut(ellipse(32.0, 51.0, 3.5, 2.5));
        }
        Bird => {
            c.add(ellipse(30.0, 38.0, 19.0, 13.0));
            c.add(circle(46.0, 24.0, 9.0));
            c.add(poly(&[(53.0, 20.0), (62.0, 25.0), (53.0, 28.0)]));
            c.add(poly(&[(14.0, 34.0), (2.0, 28.0), (6.0, 44.0)]));
            c.cut(qbez((16.0, 34.0), (30.0, 50.0), (42.0, 36.0), 3.0));
            c.cut(circle(47.0, 22.0, 2.2));
        }
        PebbleHeap => {
            c.add(poly(&[(5.0, 53.0), (8.0, 37.0), (20.0, 36.0), (25.0, 47.0), (21.0, 56.0), (9.0, 56.0)]).grow(1.6));
            c.part(32.0, 32.0, 1.0, 0.0, 4.8, |c| {
                c.add(poly(&[(39.0, 53.0), (42.0, 37.0), (54.0, 37.0), (59.0, 48.0), (54.0, 56.0), (42.0, 56.0)]).grow(1.6));
            });
            c.part(32.0, 32.0, 1.0, 0.0, 4.8, |c| {
                c.add(poly(&[(21.0, 53.0), (25.0, 36.0), (39.0, 36.0), (43.0, 48.0), (38.0, 56.0), (25.0, 56.0)]).grow(1.6));
            });
            c.part(32.0, 32.0, 1.0, 0.0, 4.8, |c| {
                c.add(poly(&[(19.0, 31.0), (25.0, 13.0), (39.0, 13.0), (45.0, 30.0), (37.0, 36.0), (26.0, 36.0)]).grow(1.8));
            });
        }
        WaterPlant => {
            c.add(ellipse(32.0, 46.0, 26.0, 13.0));
            c.cut(poly(&[(30.0, 46.0), (59.0, 36.0), (59.0, 56.0)]));
            c.part(32.0, 32.0, 1.0, 0.0, 4.2, |c| {
                c.add(ellipse(18.0, 27.0, 6.8, 11.0).rot(18.0, 27.0, -36.0));
                c.add(ellipse(42.0, 27.0, 6.8, 11.0).rot(42.0, 27.0, 36.0));
            });
            c.part(32.0, 32.0, 1.0, 0.0, 4.2, |c| {
                c.add(ellipse(30.0, 20.0, 7.8, 13.0));
            });
        }
        Plant => sprout(c),
        MudBank => {
            c.add(ellipse(12.0, 52.0, 26.0, 37.0).above(52.0));
            c.add(ellipse(26.0, 52.0, 18.0, 18.0).above(52.0));
            c.knock(wave(33.0, 60.0, 36.0, 3.4, 1.0, 7.2));
            c.knock(wave(28.0, 60.0, 50.0, 3.4, 1.0, 7.2));
        }
        Hammer => mallet(c),
        Crest => {
            c.add(polyline(&[(17.0, 24.0), (32.0, 10.0), (47.0, 24.0)], 7.8));
            c.add(poly(&[(14.0, 33.0), (50.0, 33.0), (58.0, 56.0), (6.0, 56.0)]).grow(2.0));
        }
        Rise => {
            c.add(seg(32.0, 22.0, 32.0, 42.0, 6.5));
            c.add(tri_rounded(&[(32.0, 7.0), (46.0, 24.0), (18.0, 24.0)]));
            c.add(wave(6.0, 58.0, 54.0, 3.5, 1.5, W));
        }
        Flood => {
            c.add(qbez((6.0, 42.0), (22.0, 10.0), (50.0, 14.0), 14.0));
            c.add(poly(&[(6.0, 42.0), (52.0, 18.0), (58.0, 44.0), (6.0, 44.0)]).grow(2.0));
            c.cut(circle(51.0, 28.0, 11.5));
            c.knock(wave(5.0, 59.0, 53.0, 4.2, 1.5, 7.8));
        }
        Push => {
            c.add(rect_c(48.0, 9.0, 57.0, 55.0, 3.0));
            c.add(seg(7.0, 32.0, 36.0, 32.0, 7.5));
            c.add(tri_rounded(&[(44.0, 32.0), (28.0, 17.0), (28.0, 47.0)]));
        }
        Drop => c.add(drop_shape().grow(1.5)),
        Cloud => c.add(cloud()),
        Rain => {
            c.part(32.0, 22.0, 0.85, 0.0, 0.0, |c| c.add(cloud()));
            for x in [20.0, 32.0, 44.0] {
                c.add(seg(x, 44.0, x - 4.0, 58.0, 4.5));
            }
        }
        Storm => {
            c.part(32.0, 20.0, 0.85, 0.0, 0.0, |c| c.add(cloud()));
            c.knock(poly(&[(35.0, 36.0), (24.0, 50.0), (31.0, 50.0), (26.0, 62.0), (41.0, 46.0), (34.0, 46.0), (39.0, 36.0)]));
        }
        Blizzard => {
            c.part(32.0, 19.0, 0.85, 0.0, 0.0, |c| c.add(cloud()));
            for (x, y) in [(16.0, 49.0), (33.0, 55.0), (49.0, 48.0)] {
                c.add(poly(&[(x, y - 8.0), (x + 8.0, y), (x, y + 8.0), (x - 8.0, y)]).grow(1.0));
            }
        }
        Remove => {
            c.add(rect_c(8.0, 13.0, 56.0, 20.0, 2.0));
            c.add(rect_c(24.0, 6.0, 40.0, 13.0, 2.0).outline(4.0));
            c.add(poly(&[(13.0, 24.0), (51.0, 24.0), (47.0, 58.0), (17.0, 58.0)]).grow(1.0));
            c.cut(seg(26.0, 31.0, 27.0, 51.0, 4.0).or(seg(38.0, 31.0, 37.0, 51.0, 4.0)));
        }
        Next => {
            c.add(seg(8.0, 32.0, 44.0, 32.0, 8.0));
            c.add(polyline(&[(32.0, 14.0), (52.0, 32.0), (32.0, 50.0)], 8.0));
        }
        Site => {
            c.add(poly(&[(32.0, 35.0), (58.0, 46.0), (32.0, 57.0), (6.0, 46.0)]).grow(1.8));
            c.cut(poly(&[(32.0, 41.0), (46.0, 46.0), (32.0, 51.0), (18.0, 46.0)]));
            c.add(seg(32.0, 6.0, 32.0, 23.0, 7.5));
            c.add(tri_rounded(&[(32.0, 30.0), (19.0, 17.0), (45.0, 17.0)]));
        }
        Building => {
            c.add(rect_c(12.0, 10.0, 21.0, 27.0, 2.0));
            c.add(poly(&[(27.0, 13.0), (48.0, 28.0), (48.0, 55.0), (7.0, 55.0), (7.0, 28.0)]).grow(1.8));
            c.add(rect_c(45.0, 31.0, 58.0, 55.0, 2.5));
            c.cut(rect_c(21.0, 38.0, 33.0, 56.0, 4.0));
        }
        Home => {
            c.add(poly(&[(32.0, 7.0), (57.0, 28.0), (51.0, 28.0), (51.0, 55.0), (13.0, 55.0), (13.0, 28.0), (7.0, 28.0)]).grow(2.0));
            c.cut_part(32.0, 41.0, 0.74, 0.0, 0.0, |c| c.add(heart()));
        }
        Upstream => {
            c.add(wave(20.0, 58.0, 32.0, 4.5, 1.0, 6.8));
            c.add(polyline(&[(29.0, 14.0), (10.0, 32.0), (29.0, 50.0)], 7.2));
        }
        Gauge => {
            c.add(arc(32.0, 45.0, 23.0, 180.0, 360.0, 7.5));
            c.add(circle(32.0, 45.0, 6.5));
            c.add(seg(32.0, 45.0, 46.0, 26.0, 6.0));
        }
        Widen => {
            c.add(rect_c(26.0, 10.0, 38.0, 54.0, 3.0));
            c.add(tri_rounded(&[(5.0, 32.0), (20.0, 19.0), (20.0, 45.0)]));
            c.add(tri_rounded(&[(59.0, 32.0), (44.0, 19.0), (44.0, 45.0)]));
        }
        Ledger => {
            c.add(rect_c(6.0, 53.0, 58.0, 58.0, 2.0));
            c.add(rect_c(10.0, 34.0, 22.0, 50.0, 2.0));
            c.add(rect_c(26.0, 20.0, 38.0, 50.0, 2.0));
            c.add(rect_c(42.0, 8.0, 54.0, 50.0, 2.0));
        }
        Territory => {
            c.add(seg(18.0, 8.0, 18.0, 49.0, 6.0));
            c.add(poly(&[(18.0, 9.0), (54.0, 20.0), (18.0, 32.0)]).grow(1.8));
            c.add(qbez((6.0, 55.0), (32.0, 42.0), (58.0, 55.0), 6.5));
        }
        Journal => {
            c.add(poly(&[(5.0, 12.0), (29.0, 18.0), (29.0, 56.0), (5.0, 50.0)]).grow(1.0));
            c.add(poly(&[(35.0, 18.0), (59.0, 12.0), (59.0, 50.0), (35.0, 56.0)]).grow(1.0));
            for y in [28.0, 41.0] {
                c.cut(seg(10.0, y - 3.0, 24.0, y, 4.2).or(seg(40.0, y, 54.0, y - 3.0, 4.2)));
            }
        }
        Extend => {
            c.add(seg(14.0, 32.0, 50.0, 32.0, 6.0));
            c.add(tri_rounded(&[(4.0, 32.0), (18.0, 20.0), (18.0, 44.0)]));
            c.add(tri_rounded(&[(60.0, 32.0), (46.0, 20.0), (46.0, 44.0)]));
        }
        Pond => {
            c.add(ellipse(35.0, 45.0, 24.5, 12.0));
            c.cut(seg(20.0, 46.0, 50.0, 46.0, 5.0));
            c.knock(seg(16.0, 10.0, 14.0, 38.0, 5.6));
            c.add(ellipse(16.0, 16.0, 5.0, 8.6));
            c.knock(seg(27.0, 16.0, 24.0, 37.0, 5.2));
            c.add(ellipse(27.0, 21.0, 4.6, 7.8));
            c.knock(qbez((14.0, 39.0), (9.0, 31.0), (5.0, 22.0), 5.0));
        }
        Seedbed => {
            c.add(poly(&[(8.0, 38.0), (56.0, 38.0), (52.0, 56.0), (12.0, 56.0)]).grow(1.5));
            c.cut(seg(16.0, 47.0, 48.0, 47.0, 3.6));
            for x in [20.0f32, 32.0, 44.0] {
                c.knock(seg(x, 38.0, x, 22.0, 4.4));
                c.add(leaf((x, 27.0), (x - 8.0, 14.0), 7.5));
                c.add(leaf((x, 25.0), (x + 8.0, 12.0), 7.5));
            }
        }
        RolePlanter => {
            c.part(22.0, 36.0, 0.62, -16.0, 0.0, seedling);
            c.part(44.0, 30.0, 0.78, 32.0, 2.5, shovel);
        }
        Field => {
            c.add(rect_c(7.0, 10.0, 57.0, 54.0, 4.0).outline(5.0));
            for y in [22.0f32, 32.0, 42.0] {
                c.add(seg(15.0, y, 49.0, y, 4.8));
            }
        }
        Irrigated => {
            c.part(22.0, 22.0, 0.55, 0.0, 0.0, |c| c.add(drop_shape().grow(1.5)));
            c.add(wave(8.0, 56.0, 40.0, 3.2, 1.5, 5.4));
            c.add(wave(8.0, 56.0, 52.0, 3.2, 1.5, 5.4));
        }
        Loam => {
            c.add(ellipse(32.0, 48.0, 25.0, 11.0).above(54.0));
            c.add(ellipse(32.0, 42.0, 17.0, 12.0).above(50.0));
            for (x, y) in [(18.0f32, 22.0), (32.0, 14.0), (46.0, 22.0)] {
                c.add(circle(x, y, 4.2));
            }
        }
        ColonyBuild => {
            c.add(seg(32.0, 7.0, 32.0, 26.0, 5.2));
            c.add(poly(&[(32.0, 7.0), (52.0, 13.5), (32.0, 20.0)]).grow(1.4));
            c.add(ellipse(32.0, 55.0, 26.0, 31.0).above(55.0));
            c.cut(rect_c(23.0, 35.0, 41.0, 56.0, 9.0));
            c.add(seg(6.0, 56.0, 58.0, 56.0, 5.0));
        }
    }
}
