use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::PrimitiveTopology;

pub fn hex(rgb: u32) -> [f32; 3] {
    crate::palette::display_linear(crate::palette::rgb(rgb))
}

pub fn build_mesh(meshes: &mut Assets<Mesh>, f: impl FnOnce(&mut Mb)) -> Handle<Mesh> {
    let mut mb = Mb::new();
    f(&mut mb);
    meshes.add(mb.build())
}

pub fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

pub struct Rng(pub u32);
impl Rng {
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((self.0 >> 8) & 0xffff) as f32 / 65535.0
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.next() }
}

#[derive(Default)]
pub struct Mb {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Mb {
    pub fn new() -> Self { Self::default() }

    fn push(&mut self, m: &Mat4, nm: &Mat3, p: Vec3, n: Vec3, c: [f32; 3]) -> u32 {
        let i = self.pos.len() as u32;
        self.pos.push(m.transform_point3(p).to_array());
        self.nor.push((*nm * n).normalize_or_zero().to_array());
        self.col.push([c[0], c[1], c[2], 1.0]);
        i
    }

    pub fn lathe(&mut self, m: Mat4, prof: &[(f32, f32)], seg: usize, ca: [f32; 3], cb: [f32; 3], smooth: bool) {
        let nm = Mat3::from_mat4(m).inverse().transpose();
        let n = prof.len();
        if n < 2 {
            return;
        }
        let snorm = |i: usize| {
            let (r0, y0) = prof[i];
            let (r1, y1) = prof[i + 1];
            let (dr, dy) = (r1 - r0, y1 - y0);
            let l = (dr * dr + dy * dy).sqrt().max(1e-6);
            (dy / l, -dr / l)
        };
        let ring = |this: &mut Mb, r: f32, y: f32, nrm: (f32, f32), c: [f32; 3]| -> Vec<u32> {
            (0..=seg)
                .map(|j| {
                    let a = j as f32 / seg as f32 * std::f32::consts::TAU;
                    let (s, co) = a.sin_cos();
                    let nr = if r < 1e-4 { 0.0 } else { nrm.0 };
                    this.push(&m, &nm, Vec3::new(r * co, y, r * s), Vec3::new(nr * co, nrm.1, nr * s), c)
                })
                .collect()
        };
        let t_of = |i: usize| i as f32 / (n - 1) as f32;
        let mut bands: Vec<(Vec<u32>, Vec<u32>)> = Vec::new();
        if smooth {
            let rs: Vec<Vec<u32>> = (0..n)
                .map(|i| {
                    let a = if i == 0 { snorm(0) } else { snorm(i - 1) };
                    let b = if i == n - 1 { snorm(n - 2) } else { snorm(i) };
                    let nn = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
                    ring(self, prof[i].0, prof[i].1, nn, mix(ca, cb, t_of(i)))
                })
                .collect();
            for i in 0..n - 1 {
                bands.push((rs[i].clone(), rs[i + 1].clone()));
            }
        } else {
            for i in 0..n - 1 {
                let s = snorm(i);
                let lo = ring(self, prof[i].0, prof[i].1, s, mix(ca, cb, t_of(i)));
                let hi = ring(self, prof[i + 1].0, prof[i + 1].1, s, mix(ca, cb, t_of(i + 1)));
                bands.push((lo, hi));
            }
        }
        for (i, (lo, hi)) in bands.into_iter().enumerate() {
            let (r_lo, r_hi) = (prof[i].0, prof[i + 1].0);
            for j in 0..seg {
                let (a, b, c, d) = (lo[j], hi[j], lo[j + 1], hi[j + 1]);
                if r_lo > 1e-4 { self.idx.extend_from_slice(&[a, b, c]); }
                if r_hi > 1e-4 { self.idx.extend_from_slice(&[c, b, d]); }
            }
        }
    }

    pub fn ellipsoid_m(&mut self, m: Mat4, seg: usize, rings: usize, ca: [f32; 3], cb: [f32; 3]) {
        let prof: Vec<(f32, f32)> = (0..=rings)
            .map(|i| {
                let phi = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / rings as f32;
                (phi.cos().max(0.0), phi.sin())
            })
            .collect();
        self.lathe(m, &prof, seg, ca, cb, true);
    }

    pub fn ellipsoid(&mut self, c: Vec3, r: Vec3, col: [f32; 3]) { self.ellipsoid_g(c, r, col, col, 10, 7) }

    pub fn ellipsoid_g(&mut self, c: Vec3, r: Vec3, ca: [f32; 3], cb: [f32; 3], seg: usize, rings: usize) {
        self.ellipsoid_m(Mat4::from_translation(c) * Mat4::from_scale(r), seg, rings, ca, cb);
    }

    pub fn ellipsoid_r(&mut self, c: Vec3, r: Vec3, rot: Quat, col: [f32; 3]) {
        self.ellipsoid_m(Mat4::from_rotation_translation(rot, c) * Mat4::from_scale(r), 10, 7, col, col);
    }

    pub fn cyl(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, ca: [f32; 3], cb: [f32; 3], seg: usize) {
        let d = b - a;
        let len = d.length();
        if len < 1e-5 {
            return;
        }
        let m = Mat4::from_rotation_translation(Quat::from_rotation_arc(Vec3::Y, d / len), a);
        self.lathe(m, &[(0.0, 0.0), (r0, 0.0), (r1, len), (0.0, len)], seg, ca, cb, false);
    }

    pub fn log(&mut self, a: Vec3, b: Vec3, r: f32, bark: [f32; 3], end: [f32; 3], seg: usize) {
        let d = b - a;
        let len = d.length();
        if len < 1e-5 {
            return;
        }
        let m = Mat4::from_rotation_translation(Quat::from_rotation_arc(Vec3::Y, d / len), a);
        self.lathe(m, &[(0.0, 0.0), (r, 0.0)], seg, end, end, false);
        self.lathe(m, &[(r, 0.0), (r, len)], seg, bark, bark, false);
        self.lathe(m, &[(r, len), (0.0, len)], seg, end, end, false);
    }

    pub fn hex(&mut self, p: [Vec3; 8], ca: [f32; 3], cb: [f32; 3]) {
        let faces: [[usize; 4]; 6] = [[0, 1, 2, 3], [7, 6, 5, 4], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]];
        let id = Mat4::IDENTITY;
        let im = Mat3::IDENTITY;
        for f in faces {
            let n = (p[f[1]] - p[f[0]]).cross(p[f[3]] - p[f[0]]);
            let base = self.pos.len() as u32;
            for &k in &f {
                let c = if k >= 4 { cb } else { ca };
                self.push(&id, &im, p[k], n, c);
            }
            self.idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    pub fn cuboid(&mut self, c: Vec3, half: Vec3, rot: Quat, ca: [f32; 3], cb: [f32; 3]) {
        let s = |x: f32, y: f32, z: f32| c + rot * Vec3::new(x * half.x, y * half.y, z * half.z);
        self.hex(
            [s(-1., -1., -1.), s(1., -1., -1.), s(1., -1., 1.), s(-1., -1., 1.), s(-1., 1., -1.), s(1., 1., -1.), s(1., 1., 1.), s(-1., 1., 1.)],
            ca,
            cb,
        );
    }

    pub fn disc(&mut self, c: Vec3, rx: f32, rz: f32, col: [f32; 3], seg: usize) {
        let m = Mat4::from_translation(c) * Mat4::from_scale(Vec3::new(rx, 1.0, rz));
        self.lathe(m, &[(1.0, 0.0), (0.0, 0.0)], seg, col, col, false);
    }

    pub fn extrude_x(&mut self, prof: &[(f32, f32)], x0: f32, x1: f32, ca: [f32; 3], cb: [f32; 3]) {
        let n = prof.len();
        if n < 3 {
            return;
        }
        let (m, nm) = (Mat4::IDENTITY, Mat3::IDENTITY);
        let (ylo, yhi) = prof.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        let col = |y: f32| mix(ca, cb, ((y - ylo) / (yhi - ylo).max(1e-5)).clamp(0.0, 1.0));
        let base = self.pos.len() as u32;
        for i in 0..n {
            let (a, b) = (prof[i.saturating_sub(1)], prof[(i + 1).min(n - 1)]);
            let (dz, dy) = (b.0 - a.0, b.1 - a.1);
            let nrm = Vec3::new(0.0, dz, -dy);
            for x in [x0, x1] {
                self.push(&m, &nm, Vec3::new(x, prof[i].1, prof[i].0), nrm, col(prof[i].1));
            }
        }
        for i in 0..n as u32 - 1 {
            let (a0, b0, a1, b1) = (base + 2 * i, base + 2 * i + 1, base + 2 * i + 2, base + 2 * i + 3);
            self.idx.extend_from_slice(&[a0, a1, b0, b0, a1, b1]);
        }
        let cy = prof.iter().map(|p| p.1).sum::<f32>() / n as f32;
        let cz = prof.iter().map(|p| p.0).sum::<f32>() / n as f32;
        for (x, s) in [(x0, -1.0f32), (x1, 1.0)] {
            let c = self.push(&m, &nm, Vec3::new(x, cy, cz), Vec3::X * s, col(cy));
            let first = self.pos.len() as u32;
            for p in prof {
                self.push(&m, &nm, Vec3::new(x, p.1, p.0), Vec3::X * s, col(p.1));
            }
            for i in 0..n as u32 - 1 {
                if s > 0.0 {
                    self.idx.extend([c, first + i, first + i + 1]);
                } else {
                    self.idx.extend([c, first + i + 1, first + i]);
                }
            }
        }
    }

    pub fn loft(&mut self, rings: &[(Vec3, f32, f32)], seg: usize, col: [f32; 3]) {
        let n = rings.len();
        if n < 2 {
            return;
        }
        let (m, nm) = (Mat4::IDENTITY, Mat3::IDENTITY);
        let base = self.pos.len() as u32;
        let mut pts = Vec::with_capacity(n * (seg + 1));
        for i in 0..n {
            let t = (rings[(i + 1).min(n - 1)].0 - rings[i.saturating_sub(1)].0).normalize_or(Vec3::Z);
            let up = t.cross(Vec3::X).normalize_or(Vec3::Y);
            let side = up.cross(t);
            let (c, hw, hh) = rings[i];
            for j in 0..=seg {
                let (s, co) = (j as f32 / seg as f32 * std::f32::consts::TAU).sin_cos();
                pts.push((c + side * hw * co + up * hh * s, c, t));
            }
        }
        let at = |i: usize, j: usize| pts[i * (seg + 1) + j % seg].0;
        for i in 0..n {
            for j in 0..=seg {
                let (p, c, t) = pts[i * (seg + 1) + j];
                let along = at((i + 1).min(n - 1), j) - at(i.saturating_sub(1), j);
                let round = at(i, j + 1) - at(i, (j + seg - 1) % seg);
                let mut nrm = along.cross(round).normalize_or(p - c);
                if nrm.length_squared() < 1e-6 || along.length_squared() < 1e-8 {
                    nrm = (p - c).normalize_or(t);
                }
                if nrm.dot(p - c) < 0.0 {
                    nrm = -nrm;
                }
                self.push(&m, &nm, p, nrm, col);
            }
        }
        for i in 0..n as u32 - 1 {
            for j in 0..seg as u32 {
                let r = seg as u32 + 1;
                let (a, b, c, d) = (base + i * r + j, base + (i + 1) * r + j, base + i * r + j + 1, base + (i + 1) * r + j + 1);
                for tri in [[a, b, c], [c, b, d]] {
                    let [p0, p1, p2] = tri.map(|k| Vec3::from(self.pos[k as usize]));
                    let out = Vec3::from(self.nor[tri[0] as usize]) + Vec3::from(self.nor[tri[1] as usize]) + Vec3::from(self.nor[tri[2] as usize]);
                    if (p1 - p0).cross(p2 - p0).dot(out) >= 0.0 {
                        self.idx.extend_from_slice(&tri);
                    } else {
                        self.idx.extend_from_slice(&[tri[0], tri[2], tri[1]]);
                    }
                }
            }
        }
    }

    pub fn len(&self) -> usize { self.pos.len() }

    pub fn paint(&mut self, from: usize, f: impl Fn(Vec3, Vec3, [f32; 3]) -> [f32; 3]) {
        for i in from..self.pos.len() {
            let c = self.col[i];
            let n = f(Vec3::from(self.pos[i]), Vec3::from(self.nor[i]), [c[0], c[1], c[2]]);
            self.col[i] = [n[0], n[1], n[2], c[3]];
        }
    }

    pub fn displace(&mut self, from: usize, f: impl Fn(Vec3) -> Vec3) {
        for p in &mut self.pos[from..] {
            *p = f(Vec3::from(*p)).to_array();
        }
    }

    pub fn renormal(&mut self, from: usize) {
        let len = self.pos.len();
        if from >= len {
            return;
        }
        let mut buckets: std::collections::HashMap<[i32; 3], Vec3> = std::collections::HashMap::new();
        let key = |p: [f32; 3]| [(p[0] * 1e4).round() as i32, (p[1] * 1e4).round() as i32, (p[2] * 1e4).round() as i32];
        for t in self.idx.chunks_exact(3) {
            let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
            if a < from || b < from || c < from {
                continue;
            }
            let (pa, pb, pc) = (Vec3::from(self.pos[a]), Vec3::from(self.pos[b]), Vec3::from(self.pos[c]));
            let n = (pb - pa).cross(pc - pa);
            for i in [a, b, c] {
                *buckets.entry(key(self.pos[i])).or_insert(Vec3::ZERO) += n;
            }
        }
        for i in from..len {
            if let Some(&n) = buckets.get(&key(self.pos[i])) {
                if n.length_squared() > 1e-12 {
                    let old = Vec3::from(self.nor[i]);
                    let n = n.normalize();
                    self.nor[i] = if n.dot(old) < 0.0 { (-n).to_array() } else { n.to_array() };
                }
            }
        }
    }

    pub fn crease(&mut self, from: usize, cos_limit: f32) {
        let len = self.pos.len();
        if from >= len {
            return;
        }
        let key = |p: [f32; 3]| [(p[0] * 1e4).round() as i32, (p[1] * 1e4).round() as i32, (p[2] * 1e4).round() as i32];
        let mut keep = Vec::with_capacity(self.idx.len());
        let mut tris = Vec::new();
        let mut buckets: std::collections::HashMap<[i32; 3], Vec<Vec3>> = std::collections::HashMap::new();
        for t in self.idx.chunks_exact(3) {
            let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
            if a < from || b < from || c < from {
                keep.extend_from_slice(t);
                continue;
            }
            let (pa, pb, pc) = (Vec3::from(self.pos[a]), Vec3::from(self.pos[b]), Vec3::from(self.pos[c]));
            let area_n = (pb - pa).cross(pc - pa);
            if area_n.length_squared() < 1e-12 {
                continue;
            }
            for i in [a, b, c] {
                buckets.entry(key(self.pos[i])).or_default().push(area_n);
            }
            tris.push(([a, b, c], area_n.normalize()));
        }
        let old_pos = self.pos.split_off(from);
        let old_nor = self.nor.split_off(from);
        let old_col = self.col.split_off(from);
        self.idx = keep;
        for (tri, fnrm) in tris {
            let base = self.pos.len() as u32;
            for i in tri {
                let k = i - from;
                let p = old_pos[k];
                let sum = buckets.get(&key(p)).map_or(fnrm, |list| {
                    list.iter().filter(|n| n.normalize_or_zero().dot(fnrm) >= cos_limit).copied().sum::<Vec3>()
                });
                let mut n = sum.normalize_or(fnrm);
                if n.dot(Vec3::from(old_nor[k])) < 0.0 {
                    n = -n;
                }
                self.pos.push(p);
                self.nor.push(n.to_array());
                self.col.push(old_col[k]);
            }
            self.idx.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }

    pub fn place(&mut self, from: usize, m: Mat4) {
        let nm = Mat3::from_mat4(m).inverse().transpose();
        for i in from..self.pos.len() {
            self.pos[i] = m.transform_point3(Vec3::from(self.pos[i])).to_array();
            self.nor[i] = (nm * Vec3::from(self.nor[i])).normalize_or_zero().to_array();
        }
    }

    pub fn quad2(&mut self, q: [Vec3; 4], col: [f32; 3]) {
        let (m, nm) = (Mat4::IDENTITY, Mat3::IDENTITY);
        let n = (q[1] - q[0]).cross(q[3] - q[0]).normalize_or(Vec3::Y);
        let a = self.pos.len() as u32;
        for p in q { self.push(&m, &nm, p, n, col); }
        let b = self.pos.len() as u32;
        for p in q { self.push(&m, &nm, p, -n, col); }
        self.idx.extend_from_slice(&[a, a + 1, a + 2, a, a + 2, a + 3, b, b + 2, b + 1, b, b + 3, b + 2]);
    }

    pub fn tri2(&mut self, t: [Vec3; 3], col: [f32; 3]) {
        let (m, nm) = (Mat4::IDENTITY, Mat3::IDENTITY);
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Y);
        let a = self.pos.len() as u32;
        for p in t { self.push(&m, &nm, p, n, col); }
        let b = self.pos.len() as u32;
        for p in t { self.push(&m, &nm, p, -n, col); }
        self.idx.extend_from_slice(&[a, a + 1, a + 2, b, b + 2, b + 1]);
    }

    pub fn weather(&mut self, to: [f32; 3], t: f32) {
        for c in &mut self.col {
            for k in 0..3 {
                c[k] += (to[k] - c[k]) * t;
            }
        }
    }

    pub fn build_with(self, usage: RenderAssetUsages) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, usage)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32(self.idx))
    }

    pub fn build(self) -> Mesh { self.build_with(RenderAssetUsages::default()) }

    pub fn build_render(self) -> Mesh { self.build_with(RenderAssetUsages::RENDER_WORLD) }
}

pub fn v(x: f32, y: f32, z: f32) -> Vec3 { Vec3::new(x, y, z) }
