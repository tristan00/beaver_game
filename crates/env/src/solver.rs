use crate::climate::ICE_DENSITY_RATIO;
use crate::primitives::{BorderCondition, FaceControl, FaceDir};
use crate::strata::Strata;
use crate::water::{Water, WaterMetrics, Waterfall};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug)]
struct OrdF64(f64);

impl PartialEq for OrdF64 {
    fn eq(&self, other: &Self) -> bool { self.0.to_bits() == other.0.to_bits() }
}
impl Eq for OrdF64 {}
impl PartialOrd for OrdF64 {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(other)) }
}
impl Ord for OrdF64 {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering { self.0.total_cmp(&other.0) }
}

const G: f64 = 9.81;
const G_SQRT: f64 = 3.132091952673165;
const WEIR_CD: f64 = 0.544;
const H_FLOAT: f64 = 0.002;
const WET_EPS: f64 = 1.0e-9;
const MAX_THROW_CELLS: usize = 16;

#[derive(Clone, Copy, Debug)]
struct ActiveFace {
    a: usize,
    b: usize,
    aa: usize,
    ab: usize,
    zf: f64,
}

#[derive(Clone, Debug, Default)]
struct BicgScratch {
    r: Vec<f64>,
    r0: Vec<f64>,
    p: Vec<f64>,
    v: Vec<f64>,
    phat: Vec<f64>,
    s: Vec<f64>,
    shat: Vec<f64>,
    t: Vec<f64>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SolverScratch {
    z: Vec<f64>,
    ice: Vec<f64>,
    n_sq: Vec<f64>,
    h_old: Vec<f64>,
    h_next: Vec<f64>,
    eta: Vec<f64>,
    eta_init: Vec<f64>,
    reach: Vec<f64>,
    q_lat: Vec<f64>,
    has_inflow: Vec<bool>,
    active_map: Vec<usize>,
    active_cells: Vec<usize>,
    seed_cells: Vec<usize>,
    runoff_cells: Vec<usize>,
    active_faces: Vec<ActiveFace>,
    in_q: Vec<bool>,
    neg_q: Vec<usize>,
    qx_dv: Vec<f64>,
    qy_dv: Vec<f64>,
    bw_dv: Vec<f64>,
    be_dv: Vec<f64>,
    bn_dv: Vec<f64>,
    bs_dv: Vec<f64>,
    out_vol: Vec<f64>,
    in_vol: Vec<f64>,
    rhs: Vec<f64>,
    lmass: Vec<f64>,
    deta: Vec<f64>,
    edges: Vec<(usize, usize, f64, f64)>,
    bicg: BicgScratch,
}

impl SolverScratch {
    fn resize(&mut self, w: usize, ht: usize) {
        let n = w * ht;
        let xm = w.saturating_sub(1);
        let ym = ht.saturating_sub(1);
        if self.z.len() == n && self.qx_dv.len() == xm * ht && self.qy_dv.len() == w * ym {
            return;
        }
        self.z.resize(n, 0.0);
        self.ice.resize(n, 0.0);
        self.n_sq.resize(n, 0.0);
        self.h_old.resize(n, 0.0);
        self.h_next.resize(n, 0.0);
        self.eta.resize(n, 0.0);
        self.eta_init.resize(n, 0.0);
        self.reach.resize(n, 0.0);
        self.q_lat.resize(n, 0.0);
        self.has_inflow.resize(n, false);
        self.active_map.resize(n, usize::MAX);
        self.in_q.resize(n, false);
        self.qx_dv.resize(xm * ht, 0.0);
        self.qy_dv.resize(w * ym, 0.0);
        self.bw_dv.resize(ht, 0.0);
        self.be_dv.resize(ht, 0.0);
        self.bn_dv.resize(w, 0.0);
        self.bs_dv.resize(w, 0.0);
        self.out_vol.resize(n, 0.0);
        self.in_vol.resize(n, 0.0);
    }
}

#[inline]
fn fast_cbrt(x: f64) -> f64 {
    let mut y = f64::from_bits(x.to_bits() / 3 + 0x2a9f_7893_0000_0000);
    let y3 = y * y * y;
    y *= (y3 + 2.0 * x) / (2.0 * y3 + x);
    let y3 = y * y * y;
    y * (y3 + 2.0 * x) / (2.0 * y3 + x)
}

#[inline]
fn fast_pow06(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let b = ((x.to_bits() as i64 - 0x3ff0_0000_0000_0000i64) * 3 / 5 + 0x3ff0_0000_0000_0000i64) as u64;
    let mut y = f64::from_bits(b);
    let x3 = x * x * x;
    let y4 = y * y * y * y;
    y -= (y4 * y - x3) / (5.0 * y4);
    let y4 = y * y * y * y;
    y - (y4 * y - x3) / (5.0 * y4)
}

#[inline]
fn depth_and_deriv_from_eta(z: f64, ice_load: f64, eta: f64) -> (f64, f64) {
    if eta <= z {
        return (0.0, 0.0);
    }
    if ice_load <= 0.0 {
        return (eta - z, 1.0);
    }
    let eta_float = z + H_FLOAT + ice_load;
    if eta >= eta_float {
        (eta - z - ice_load, 1.0)
    } else {
        let slope = H_FLOAT / (H_FLOAT + ice_load);
        ((eta - z) * slope, slope)
    }
}

#[inline]
fn eta_from_depth(z: f64, ice_load: f64, h: f64) -> f64 {
    if h <= 1.0e-14 {
        return z;
    }
    if ice_load <= 0.0 {
        return z + h;
    }
    if h >= H_FLOAT {
        z + h + ice_load
    } else {
        z + h * (H_FLOAT + ice_load) / H_FLOAT
    }
}

#[inline]
fn face_z_open(za: f64, zb: f64, fc: FaceControl) -> f64 {
    let bed = za.max(zb);
    if fc.is_default() {
        return bed;
    }
    if fc.opening_h > 0.0 && fc.aperture > 0.0 && fc.sill_z < fc.crest_z {
        (fc.sill_z as f64).max(bed)
    } else if fc.seepage_k > 0.0 && (fc.crest_z as f64) > bed {
        bed
    } else if fc.aperture > 0.0 {
        bed.max(fc.crest_z as f64)
    } else {
        f64::INFINITY
    }
}

#[inline]
fn is_waterfall_face(
    za: f64,
    zb: f64,
    iu: f64,
    h_c: f64,
    ed: f64,
    z_f: f64,
    fc: FaceControl,
    nat_fall: f64,
    ctrl_fall: f64,
) -> bool {
    if iu > 0.0 || fc.aperture <= 0.0 || ed >= z_f {
        return false;
    }
    let drop = z_f - ed;
    if fc.is_default() {
        (za - zb).abs() >= nat_fall && h_c > 0.02 && drop >= nat_fall
    } else {
        h_c > 0.004 && drop >= ctrl_fall
    }
}

#[inline]
fn face_flux_impl<const DERIV: bool>(
    za: f64,
    zb: f64,
    ia: f64,
    ib: f64,
    ea: f64,
    eb: f64,
    n_inv: f64,
    dx: f64,
    fc: FaceControl,
    nat_fall: f64,
) -> (f64, f64, f64, f64) {
    let (ha, dha_dea) = depth_and_deriv_from_eta(za, ia, ea);
    let (hb, dhb_deb) = depth_and_deriv_from_eta(zb, ib, eb);
    if ha <= WET_EPS && hb <= WET_EPS {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let diff = ea - eb;
    let a_up = diff >= 0.0;
    let sign = if a_up { 1.0 } else { -1.0 };
    let (zu, hu, dh_du, eu, ed) = if a_up {
        (za, ha, dha_dea, ea, eb)
    } else {
        (zb, hb, dhb_deb, eb, ea)
    };
    let s = diff.abs();
    let eps_s = 1.0e-4 * dx;
    let mut q_sub = 0.0;
    let mut q_surf = 0.0;
    let mut ju = 0.0;
    let mut jd = 0.0;

    let bed = za.max(zb);
    let crest_fc = fc.crest_z as f64;
    let ap = fc.aperture as f64;
    let liquid_top = zu + hu;

    if !fc.is_default() {
        if fc.opening_h > 0.0 && ap > 0.0 && (fc.sill_z as f64) < crest_fc {
            let sill = (fc.sill_z as f64).max(bed);
            let max_sub = (crest_fc - sill).max(0.0);
            let avail = (liquid_top - sill).max(0.0);
            let open_h = avail.min(fc.opening_h as f64).min(max_sub);
            if open_h > 1.0e-9 {
                let mid = sill + 0.5 * open_h;
                let submerged = ed >= mid;
                let dh = if submerged { s } else { (eu - mid).max(0.0) };
                if dh > 0.0 || submerged {
                    let c = 0.62 * ap * dx * (2.0 * G).sqrt();
                    let denom = (dh + eps_s).sqrt();
                    let r = dh / denom;
                    q_sub += c * open_h * r;
                    if DERIV {
                        let d_open = if avail < (fc.opening_h as f64).min(max_sub) { dh_du } else { 0.0 };
                        let dr = ((dh + 2.0 * eps_s) / (2.0 * denom * (dh + eps_s))).max(0.75 / denom);
                        let d_dh_u = if submerged { 1.0 } else { (1.0 - 0.5 * d_open).max(0.0) };
                        ju += c * (d_open * r + open_h * dr * d_dh_u);
                        if submerged {
                            jd += c * open_h * dr;
                        }
                    }
                }
            }
        }
        if fc.seepage_k > 0.0 && crest_fc > bed {
            let h_wet = (liquid_top.min(crest_fc) - bed).max(0.0);
            if h_wet > 1.0e-9 {
                let c = (fc.seepage_k as f64) * dx / (fc.barrier_thickness as f64).max(0.1);
                q_sub += c * h_wet * s;
                if DERIV {
                    let d_wet = if liquid_top < crest_fc { dh_du } else { 0.0 };
                    ju += c * (d_wet * s + h_wet);
                    jd += c * h_wet;
                }
            }
        }
    }

    let z_f = bed.max(crest_fc);
    let h_c = (liquid_top - z_f).max(0.0);
    if ap > 0.0 && h_c > 1.0e-9 {
        let w_eff = ap * dx;
        let sq = h_c.sqrt();
        let denom = (dx * (s + eps_s)).sqrt();
        let r = s / denom;
        let cbrt_h = fast_cbrt(h_c);
        let hc_23 = cbrt_h * cbrt_h;
        let hc_53 = h_c * hc_23;
        let coeff = w_eff * n_inv;
        let q_man = coeff * hc_53 * r;
        let cap_k = if crest_fc > bed || (za - zb).abs() >= nat_fall { WEIR_CD } else { 1.25 };
        let c = cap_k * w_eff * G_SQRT;
        let q_cap = c * h_c * sq;
        if q_cap > 1.0e-18 {
            let t = q_man / q_cap;
            let s2 = 1.0 + t * t;
            let inv_s = 1.0 / s2.sqrt();
            q_surf = q_man * inv_s;
            if DERIV {
                let w_flat = (1.0 - s / (0.02 * dx)).clamp(0.0, 1.0);
                let dr = ((s + 2.0 * eps_s) / (2.0 * denom * (s + eps_s))).max((0.5 + 0.35 * w_flat) / denom);
                let dq_cap = 1.5 * c * sq * dh_du;
                let inv_s3 = inv_s / s2;
                let dm_du = coeff * ((5.0 / 3.0) * hc_23 * dh_du * r + hc_53 * dr);
                let dm_dd = coeff * hc_53 * dr;
                let ju_s = inv_s3 * dm_du + (t * t * t * inv_s3) * dq_cap;
                let jd_s = inv_s3 * dm_dd;
                ju += ju_s;
                jd += jd_s;
            }
        }
    }

    let q_tot = sign * (q_sub + q_surf);
    let q_s = sign * q_surf;
    if !DERIV {
        (q_tot, q_s, 0.0, 0.0)
    } else if a_up {
        (q_tot, q_s, ju.max(0.0), jd.max(0.0))
    } else {
        (q_tot, q_s, jd.max(0.0), ju.max(0.0))
    }
}

#[inline]
fn face_flux(
    za: f64,
    zb: f64,
    ia: f64,
    ib: f64,
    ea: f64,
    eb: f64,
    n_inv: f64,
    dx: f64,
    fc: FaceControl,
    nat_fall: f64,
) -> (f64, f64, f64, f64) {
    face_flux_impl::<true>(za, zb, ia, ib, ea, eb, n_inv, dx, fc, nat_fall)
}

#[inline]
fn face_flux_q(
    za: f64,
    zb: f64,
    ia: f64,
    ib: f64,
    ea: f64,
    eb: f64,
    n_inv: f64,
    dx: f64,
    fc: FaceControl,
    nat_fall: f64,
) -> (f64, f64) {
    let (qt, qs, _, _) = face_flux_impl::<false>(za, zb, ia, ib, ea, eb, n_inv, dx, fc, nat_fall);
    (qt, qs)
}

#[inline]
fn border_flux(cond: BorderCondition, z: f64, ice: f64, eta: f64, dx: f64, inflow: f64) -> (f64, f64) {
    let (h, dh_de) = depth_and_deriv_from_eta(z, ice, eta);
    let open = || {
        if h <= WET_EPS {
            return (0.0, 0.0);
        }
        let h_eff = (eta - z).max(1.0e-12);
        let sq = h_eff.sqrt();
        let c = WEIR_CD * dx * G_SQRT;
        (c * h * sq, c * (dh_de * sq + 0.5 * h / sq))
    };
    match cond {
        BorderCondition::Closed => (0.0, 0.0),
        BorderCondition::Inflow(q) => (-((q * inflow as f32) as f64), 0.0),
        BorderCondition::Open => open(),
        BorderCondition::FixedStage(st) => {
            let stage = st as f64;
            if stage <= z {
                return open();
            }
            let d = eta - stage;
            let low = (stage - z).max(0.01);
            let h_bar = h.max(low);
            let d_hbar = if h >= low { dh_de } else { 0.0 };
            let sq = (G * h_bar).sqrt();
            let v = sq.min(4.0);
            let q_raw = dx * v * d;
            let dq_raw = dx * (v + if sq < 4.0 { 0.5 * sq / h_bar * d_hbar * d } else { 0.0 });
            let vc = sq.min(6.0);
            let q_cap = dx * h_bar * vc;
            if q_raw.abs() > q_cap {
                let sgn = q_raw.signum();
                let dq = if sgn > 0.0 {
                    dx * d_hbar * vc * if sq < 6.0 { 1.5 } else { 1.0 }
                } else {
                    0.0
                };
                (sgn * q_cap, dq.max(0.0))
            } else {
                (q_raw, dq_raw.max(0.0))
            }
        }
    }
}

#[inline]
fn cell_border_sum(
    water: &Water,
    x: usize,
    y: usize,
    zi: f64,
    ii: f64,
    ei: f64,
    dx: f64,
    inflow: f64,
) -> (f64, f64) {
    let (mut q, mut dq) = (0.0, 0.0);
    if x == 0 {
        let (a, b) = border_flux(water.border_west[y], zi, ii, ei, dx, inflow);
        q += a;
        dq += b;
    }
    if x + 1 == water.width {
        let (a, b) = border_flux(water.border_east[y], zi, ii, ei, dx, inflow);
        q += a;
        dq += b;
    }
    if y == 0 {
        let (a, b) = border_flux(water.border_north[x], zi, ii, ei, dx, inflow);
        q += a;
        dq += b;
    }
    if y + 1 == water.height {
        let (a, b) = border_flux(water.border_south[x], zi, ii, ei, dx, inflow);
        q += a;
        dq += b;
    }
    (q, dq)
}

fn trace_waterfall(
    w: usize,
    ht: usize,
    dx: f32,
    z: &[f32],
    h: &[f32],
    fx: &[FaceControl],
    fy: &[FaceControl],
    qx: &[f32],
    qy: &[f32],
    u: usize,
    dir: FaceDir,
    crest_z: f32,
    h_crest: f32,
    q_surf: f32,
) -> Waterfall {
    let xm = w - 1;
    let ym = ht - 1;
    let ux = u % w;
    let uy = u / w;
    let (sx, sy, q_up): (isize, isize, f32) = match dir {
        FaceDir::East => (1, 0, if ux > 0 { qx[uy * xm + ux - 1] } else { 0.0 }),
        FaceDir::West => (-1, 0, if ux < xm { -qx[uy * xm + ux] } else { 0.0 }),
        FaceDir::South => (0, 1, if uy > 0 { qy[(uy - 1) * w + ux] } else { 0.0 }),
        FaceDir::North => (0, -1, if uy < ym { -qy[uy * w + ux] } else { 0.0 }),
    };
    let q_use = if q_up > 1.0e-5 { q_up } else { q_surf };
    let v_app = (q_use / (dx * h[u].max(0.02))).clamp(0.0, 4.0);
    let h_c = (2.0 / 3.0) * h_crest;
    let v_h = ((9.81 * h_c).sqrt() + 0.45 * v_app).clamp(0.25, 7.5);
    let z_lip = crest_z + 0.5 * h_c;

    let mut land_idx = ((uy as isize + sy) as usize) * w + ((ux as isize + sx) as usize);
    let mut land_surf = z[land_idx] + h[land_idx];
    for step in 1..=MAX_THROW_CELLS {
        let cx_i = ux as isize + sx * step as isize;
        let cy_i = uy as isize + sy * step as isize;
        if cx_i < 0 || cy_i < 0 || cx_i >= w as isize || cy_i >= ht as isize {
            break;
        }
        let (cx, cy) = (cx_i as usize, cy_i as usize);
        let ci = cy * w + cx;
        let surf_c = z[ci] + h[ci];
        if step > 1 {
            let t_entry = ((step - 1) as f32 * dx) / v_h;
            let z_jet_entry = z_lip - 0.5 * 9.81 * t_entry * t_entry;
            let (px, py) = ((cx_i - sx) as usize, (cy_i - sy) as usize);
            let f_crest = match dir {
                FaceDir::East => fx[py * xm + px].crest_z,
                FaceDir::West => fx[cy * xm + cx].crest_z,
                FaceDir::South => fy[py * w + px].crest_z,
                FaceDir::North => fy[cy * w + cx].crest_z,
            };
            if f_crest > z_jet_entry || z[ci] > z_jet_entry || surf_c > z_lip {
                break;
            }
        }
        let t = ((step as f32 - 0.5).max(0.25) * dx) / v_h;
        let z_jet = z_lip - 0.5 * 9.81 * t * t;
        land_idx = ci;
        land_surf = surf_c;
        if z_jet <= surf_c {
            break;
        }
    }
    let drop_m = (z_lip - land_surf).max(0.05);
    let throw_m = v_h * (2.0 * drop_m / 9.81).sqrt();
    let impact_speed_m_s = (v_h * v_h + 2.0 * 9.81 * drop_m).sqrt();
    let impact_power_w = 1000.0 * 9.81 * q_surf * drop_m;
    Waterfall {
        origin_x: ux,
        origin_y: uy,
        landing_x: land_idx % w,
        landing_y: land_idx / w,
        dir,
        crest_z,
        landing_z: land_surf,
        drop_m,
        throw_m,
        discharge_m3_s: q_surf,
        impact_speed_m_s,
        impact_power_w,
    }
}

struct GraphLevel {
    n: usize,
    mass: Vec<f64>,
    head: Vec<u32>,
    mid: Vec<u32>,
    to: Vec<u32>,
    k_fwd: Vec<f64>,
    k_rev: Vec<f64>,
    diag: Vec<f64>,
    inv_ilu: Vec<f64>,
    agg: Vec<u32>,
    x: Vec<f64>,
    b: Vec<f64>,
    r: Vec<f64>,
}

impl GraphLevel {
    fn from_edges(n: usize, mass: Vec<f64>, edges: &[(usize, usize, f64, f64)]) -> Self {
        let mut deg_lo = vec![0u32; n];
        let mut deg_hi = vec![0u32; n];
        for &(a, b, _, _) in edges {
            if b < a { deg_lo[a] += 1; deg_hi[b] += 1; } else { deg_hi[a] += 1; deg_lo[b] += 1; }
        }
        let mut head = vec![0u32; n + 1];
        let mut mid = vec![0u32; n];
        for i in 0..n {
            mid[i] = head[i] + deg_lo[i];
            head[i + 1] = mid[i] + deg_hi[i];
        }
        let m = head[n] as usize;
        let mut to = vec![0u32; m];
        let mut k_fwd = vec![0.0; m];
        let mut k_rev = vec![0.0; m];
        let mut cur_lo = head[..n].to_vec();
        let mut cur_hi = mid.clone();
        let mut diag = mass.clone();
        for &(a, b, kab, kba) in edges {
            let pa = if b < a { let p = cur_lo[a] as usize; cur_lo[a] += 1; p } else { let p = cur_hi[a] as usize; cur_hi[a] += 1; p };
            to[pa] = b as u32; k_fwd[pa] = kab; k_rev[pa] = kba; diag[a] += kab;
            let pb = if a < b { let p = cur_lo[b] as usize; cur_lo[b] += 1; p } else { let p = cur_hi[b] as usize; cur_hi[b] += 1; p };
            to[pb] = a as u32; k_fwd[pb] = kba; k_rev[pb] = kab; diag[b] += kba;
        }
        let mut inv_ilu = vec![0.0; n];
        for i in 0..n {
            let mut d = diag[i];
            for e in (head[i] as usize)..(mid[i] as usize) {
                let j = to[e] as usize;
                d -= k_rev[e] * k_fwd[e] * inv_ilu[j];
            }
            inv_ilu[i] = 1.0 / d.max(mass[i] * 0.25).max(1.0e-30);
        }
        Self { n, mass, head, mid, to, k_fwd, k_rev, diag, inv_ilu, agg: Vec::new(), x: vec![0.0; n], b: vec![0.0; n], r: vec![0.0; n] }
    }

    fn apply(&self, x: &[f64], out: &mut [f64]) {
        for i in 0..self.n {
            let mut sum = self.diag[i] * x[i];
            for e in (self.head[i] as usize)..(self.head[i + 1] as usize) {
                sum -= self.k_rev[e] * x[self.to[e] as usize];
            }
            out[i] = sum;
        }
    }

    fn smooth_dilu(&mut self, sweeps: usize, zero_x: bool) {
        let mut res = std::mem::take(&mut self.r);
        for sw in 0..sweeps {
            let init_zero = sw == 0 && zero_x;
            if init_zero {
                res.copy_from_slice(&self.b);
            } else {
                self.apply(&self.x, &mut res);
                for i in 0..self.n { res[i] = self.b[i] - res[i]; }
            }
            for i in 0..self.n {
                let mut val = res[i];
                for e in (self.head[i] as usize)..(self.mid[i] as usize) {
                    val += self.k_rev[e] * res[self.to[e] as usize];
                }
                res[i] = val * self.inv_ilu[i];
            }
            for i in (0..self.n).rev() {
                let mut sum = 0.0;
                for e in (self.mid[i] as usize)..(self.head[i + 1] as usize) {
                    sum += self.k_rev[e] * res[self.to[e] as usize];
                }
                res[i] += sum * self.inv_ilu[i];
                if init_zero { self.x[i] = res[i]; } else { self.x[i] += res[i]; }
            }
        }
        self.r = res;
    }

    fn solve_dense(&mut self) {
        let n = self.n;
        let mut a = vec![0.0f64; n * n];
        let mut rhs = self.b.clone();
        for i in 0..n {
            a[i * n + i] = self.diag[i];
            for e in (self.head[i] as usize)..(self.head[i + 1] as usize) {
                a[i * n + self.to[e] as usize] -= self.k_rev[e];
            }
        }
        for k in 0..n {
            let mut piv = k;
            let mut max_v = a[k * n + k].abs();
            for i in (k + 1)..n {
                let v = a[i * n + k].abs();
                if v > max_v { max_v = v; piv = i; }
            }
            if max_v <= 1.0e-30 { continue; }
            if piv != k {
                for j in k..n { a.swap(k * n + j, piv * n + j); }
                rhs.swap(k, piv);
            }
            let inv = 1.0 / a[k * n + k];
            for i in (k + 1)..n {
                let f = a[i * n + k] * inv;
                if f == 0.0 { continue; }
                for j in (k + 1)..n { a[i * n + j] -= f * a[k * n + j]; }
                rhs[i] -= f * rhs[k];
            }
        }
        for i in (0..n).rev() {
            let mut s = rhs[i];
            for j in (i + 1)..n { s -= a[i * n + j] * self.x[j]; }
            let d = a[i * n + i];
            self.x[i] = if d.abs() > 1.0e-30 { s / d } else { 0.0 };
        }
    }
}

fn build_hierarchy(fine: GraphLevel) -> Vec<GraphLevel> {
    let mut levels = vec![fine];
    loop {
        let cur = levels.last().unwrap();
        if cur.n <= 48 { break; }
        let n = cur.n;
        let mut agg = vec![u32::MAX; n];
        let mut next_id = 0usize;
        for i in 0..n {
            if agg[i] != u32::MAX { continue; }
            let mut max_w = 0.0f64;
            for e in (cur.head[i] as usize)..(cur.head[i + 1] as usize) {
                max_w = max_w.max(cur.k_fwd[e].max(cur.k_rev[e]));
            }
            let thresh = (0.10 * max_w).max(cur.mass[i] * 0.1);
            let (mut best_j, mut best_w) = (usize::MAX, thresh);
            for e in (cur.head[i] as usize)..(cur.head[i + 1] as usize) {
                let j = cur.to[e] as usize;
                if agg[j] != u32::MAX { continue; }
                let w = cur.k_fwd[e].max(cur.k_rev[e]);
                if w > best_w { best_w = w; best_j = j; }
            }
            if best_j == usize::MAX { continue; }
            let cid = next_id as u32;
            next_id += 1;
            agg[i] = cid;
            agg[best_j] = cid;
            for &u in &[i, best_j] {
                let (mut bk, mut bw) = (usize::MAX, thresh);
                for e in (cur.head[u] as usize)..(cur.head[u + 1] as usize) {
                    let v = cur.to[e] as usize;
                    if agg[v] != u32::MAX { continue; }
                    let w = cur.k_fwd[e].max(cur.k_rev[e]);
                    if w > bw { bw = w; bk = v; }
                }
                if bk != usize::MAX { agg[bk] = cid; }
            }
        }
        for i in 0..n {
            if agg[i] != u32::MAX { continue; }
            let (mut best_c, mut best_w) = (u32::MAX, cur.mass[i] * 0.1);
            for e in (cur.head[i] as usize)..(cur.head[i + 1] as usize) {
                let cj = agg[cur.to[e] as usize];
                if cj == u32::MAX { continue; }
                let w = cur.k_fwd[e].max(cur.k_rev[e]);
                if w > best_w { best_w = w; best_c = cj; }
            }
            if best_c != u32::MAX { agg[i] = best_c; }
        }
        if next_id == 0 || next_id * 100 >= n * 85 { break; }
        let mut c_mass = vec![0.0; next_id];
        for i in 0..n {
            if agg[i] != u32::MAX { c_mass[agg[i] as usize] += cur.mass[i]; }
        }
        let mut raw_edges: Vec<(usize, usize, f64, f64)> = Vec::new();
        let mut mark = vec![u32::MAX; next_id];
        let mut pos = vec![0u32; next_id];
        let mut b_cnt = vec![0u32; next_id];
        for &ca in &agg {
            if ca != u32::MAX {
                b_cnt[ca as usize] += 1;
            }
        }
        let mut b_head = vec![0u32; next_id + 1];
        for ca in 0..next_id {
            b_head[ca + 1] = b_head[ca] + b_cnt[ca];
        }
        let mut b_cur = b_head[..next_id].to_vec();
        let mut b_nodes = vec![0u32; b_head[next_id] as usize];
        for (i, &ca) in agg.iter().enumerate() {
            if ca != u32::MAX {
                let c = ca as usize;
                b_nodes[b_cur[c] as usize] = i as u32;
                b_cur[c] += 1;
            }
        }
        for ca in 0..next_id {
            let ca_u = ca as u32;
            for &iu in &b_nodes[(b_head[ca] as usize)..(b_head[ca + 1] as usize)] {
                let i = iu as usize;
                for e in (cur.head[i] as usize)..(cur.head[i + 1] as usize) {
                    let j = cur.to[e] as usize;
                    let cb_u = agg[j];
                    if cb_u == u32::MAX {
                        c_mass[ca] += cur.k_fwd[e];
                        continue;
                    }
                    let cb = cb_u as usize;
                    if cb > ca {
                        if mark[cb] != ca_u {
                            mark[cb] = ca_u;
                            pos[cb] = raw_edges.len() as u32;
                            raw_edges.push((ca, cb, cur.k_fwd[e], cur.k_rev[e]));
                        } else {
                            let idx = pos[cb] as usize;
                            raw_edges[idx].2 += cur.k_fwd[e];
                            raw_edges[idx].3 += cur.k_rev[e];
                        }
                    }
                }
            }
        }
        levels.last_mut().unwrap().agg = agg;
        levels.push(GraphLevel::from_edges(next_id, c_mass, &raw_edges));
    }
    levels
}

fn v_cycle(levels: &mut [GraphLevel], idx: usize) {
    if idx + 1 == levels.len() {
        if levels[idx].n <= 48 {
            levels[idx].solve_dense();
        } else {
            levels[idx].smooth_dilu(if levels[idx].n <= 128 { 4 } else { 1 }, true);
        }
        return;
    }
    {
        let (fine_slice, coarse_slice) = levels.split_at_mut(idx + 1);
        let (fine, coarse) = (&mut fine_slice[idx], &mut coarse_slice[0]);
        coarse.b.fill(0.0);
        coarse.x.fill(0.0);
        for i in 0..fine.n {
            let c = fine.agg[i];
            if c != u32::MAX { coarse.b[c as usize] += fine.b[i]; }
        }
    }
    v_cycle(levels, idx + 1);
    {
        let (fine_slice, coarse_slice) = levels.split_at_mut(idx + 1);
        let (fine, coarse) = (&mut fine_slice[idx], &mut coarse_slice[0]);
        for i in 0..fine.n {
            let c = fine.agg[i];
            fine.x[i] = if c != u32::MAX { coarse.x[c as usize] } else { 0.0 };
        }
        fine.smooth_dilu(1, false);
    }
}

#[inline]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn solve_bicgstab(
    levels: &mut [GraphLevel],
    rhs: &[f64],
    x: &mut [f64],
    ws: &mut BicgScratch,
    rel_tol: f64,
    max_it: usize,
) -> usize {
    let n = rhs.len();
    x.fill(0.0);
    ws.r.clear(); ws.r.extend_from_slice(rhs);
    ws.r0.clear(); ws.r0.extend_from_slice(rhs);
    let norm0 = dot(&ws.r, &ws.r);
    if norm0 <= 1.0e-36 { return 0; }
    let target = norm0 * rel_tol * rel_tol;
    ws.p.clear(); ws.p.resize(n, 0.0);
    ws.v.clear(); ws.v.resize(n, 0.0);
    ws.phat.clear(); ws.phat.resize(n, 0.0);
    ws.s.clear(); ws.s.resize(n, 0.0);
    ws.shat.clear(); ws.shat.resize(n, 0.0);
    ws.t.clear(); ws.t.resize(n, 0.0);
    let (mut rho_old, mut alpha, mut omega) = (1.0, 1.0, 1.0);
    let mut iters = 0usize;
    for it in 0..max_it {
        iters = it + 1;
        let rho = dot(&ws.r0, &ws.r);
        if rho.abs() < 1.0e-40 { return iters; }
        let beta = (rho / rho_old) * (alpha / omega);
        for i in 0..n { ws.p[i] = ws.r[i] + beta * (ws.p[i] - omega * ws.v[i]); }
        levels[0].b.copy_from_slice(&ws.p);
        levels[0].x.fill(0.0);
        v_cycle(levels, 0);
        ws.phat.copy_from_slice(&levels[0].x);
        levels[0].apply(&ws.phat, &mut ws.v);
        let denom = dot(&ws.r0, &ws.v);
        if denom.abs() < 1.0e-40 { return iters; }
        alpha = rho / denom;
        for i in 0..n { ws.s[i] = ws.r[i] - alpha * ws.v[i]; }
        if dot(&ws.s, &ws.s) <= target {
            for i in 0..n { x[i] += alpha * ws.phat[i]; }
            return iters;
        }
        levels[0].b.copy_from_slice(&ws.s);
        levels[0].x.fill(0.0);
        v_cycle(levels, 0);
        ws.shat.copy_from_slice(&levels[0].x);
        levels[0].apply(&ws.shat, &mut ws.t);
        let tt = dot(&ws.t, &ws.t);
        if tt < 1.0e-40 { return iters; }
        omega = dot(&ws.t, &ws.s) / tt;
        for i in 0..n {
            x[i] += alpha * ws.phat[i] + omega * ws.shat[i];
            ws.r[i] = ws.s[i] - omega * ws.t[i];
        }
        if dot(&ws.r, &ws.r) <= target || omega.abs() < 1.0e-40 || !omega.is_finite() { return iters; }
        rho_old = rho;
    }
    iters
}

fn clear_fluxes(water: &mut Water) {
    water.qx.fill(0.0);
    water.qy.fill(0.0);
    water.q_west.fill(0.0);
    water.q_east.fill(0.0);
    water.q_north.fill(0.0);
    water.q_south.fill(0.0);
    water.waterfalls.clear();
}

#[inline]
fn eff_manning(water: &Water, strata: &Strata, ice_m: &[f32], i: usize) -> f64 {
    let base = strata.bed_manning(i) + water.surface_mod[i].extra_manning;
    let ice = ice_m[i];
    let nm = if ice > 0.01 {
        base * (1.0 + 0.35 * (ice / 0.15).min(1.0))
    } else {
        base
    };
    nm.max(0.005) as f64
}

fn finalize_diagnostics(
    water: &mut Water,
    strata: &Strata,
    ice_m: &[f32],
    advanced_s: f64,
    substeps: usize,
    active_cells: usize,
    max_dh_dt: f32,
) -> WaterMetrics {
    let w = water.width;
    let ht = water.height;
    let xm = w - 1;
    let dx = water.cell_m;
    let area = dx * dx;
    let z = &strata.z;
    water.plunge_power.fill(0.0);
    water.whitewater.fill(0.0);

    for wf in &water.waterfalls {
        let l = wf.landing_y * w + wf.landing_x;
        let u = wf.origin_y * w + wf.origin_x;
        water.plunge_power[l] += wf.impact_power_w / area;
        water.whitewater[l] = (water.whitewater[l] + (wf.impact_power_w / (area * 120.0)).min(1.0)).min(1.0);
        water.whitewater[u] = water.whitewater[u].max(0.45);
    }

    let mut max_depth = 0.0f32;
    let mut max_speed = 0.0f32;
    let face_vel = |q: f32, za: f32, ha: f32, zb: f32, hb: f32, fc: FaceControl| -> (f32, bool) {
        if q.abs() <= 1.0e-8 {
            return (0.0, false);
        }
        let (hu, eta_u) = if za + ha >= zb + hb { (ha, za + ha) } else { (hb, zb + hb) };
        let zf = za.max(zb).max(fc.crest_z);
        let h_over = (eta_u - zf).max(0.0);
        if h_over <= 1.0e-5 && fc.opening_h <= 0.0 && fc.seepage_k <= 0.0 {
            return (0.0, false);
        }
        let hf = if h_over > 0.01 && fc.opening_h > 0.0 {
            (h_over + fc.opening_h.min(hu)).max(0.02)
        } else if h_over > 0.01 {
            h_over
        } else if fc.opening_h > 0.0 {
            fc.opening_h.min(hu).max(0.02)
        } else {
            hu.max(0.02)
        };
        let w_eff = if h_over > 0.01 || fc.opening_h > 0.0 {
            fc.aperture.max(0.1) * dx
        } else {
            dx
        };
        let v = q / (w_eff * hf);
        (v.clamp(-8.0, 8.0), true)
    };

    for y in 0..ht {
        let row = y * w;
        let frow = y * xm;
        for x in 0..w {
            let i = row + x;
            let hv = water.h[i];
            if hv <= 1.0e-6 {
                water.vx[i] = 0.0;
                water.vy[i] = 0.0;
                water.shear[i] = 0.0;
                continue;
            }
            if hv > max_depth {
                max_depth = hv;
            }
            let mut vx_sum = 0.0f32;
            let mut vx_cnt = 0.0f32;
            if x > 0 {
                let fi = frow + x - 1;
                let (v, ok) = face_vel(water.qx[fi], z[i - 1], water.h[i - 1], z[i], hv, water.fx_ctrl[fi]);
                if ok { vx_sum += v; vx_cnt += 1.0; }
            }
            if x < xm {
                let fi = frow + x;
                let (v, ok) = face_vel(water.qx[fi], z[i], hv, z[i + 1], water.h[i + 1], water.fx_ctrl[fi]);
                if ok { vx_sum += v; vx_cnt += 1.0; }
            }
            let mut vy_sum = 0.0f32;
            let mut vy_cnt = 0.0f32;
            if y > 0 {
                let fi = i - w;
                let (v, ok) = face_vel(water.qy[fi], z[i - w], water.h[i - w], z[i], hv, water.fy_ctrl[fi]);
                if ok { vy_sum += v; vy_cnt += 1.0; }
            }
            if y + 1 < ht {
                let fi = i;
                let (v, ok) = face_vel(water.qy[fi], z[i], hv, z[i + w], water.h[i + w], water.fy_ctrl[fi]);
                if ok { vy_sum += v; vy_cnt += 1.0; }
            }
            let mut vx = if vx_cnt > 0.0 { vx_sum / vx_cnt } else { 0.0 };
            let mut vy = if vy_cnt > 0.0 { vy_sum / vy_cnt } else { 0.0 };
            let eta_i = z[i] + hv;
            if x > 0 && water.h[i - 1] <= 1.0e-5 && eta_i <= z[i - 1] { vx = vx.max(0.0); }
            if x < xm && water.h[i + 1] <= 1.0e-5 && eta_i <= z[i + 1] { vx = vx.min(0.0); }
            if y > 0 && water.h[i - w] <= 1.0e-5 && eta_i <= z[i - w] { vy = vy.max(0.0); }
            if y + 1 < ht && water.h[i + w] <= 1.0e-5 && eta_i <= z[i + w] { vy = vy.min(0.0); }
            let sp = vx.hypot(vy);
            if sp > max_speed { max_speed = sp; }
            water.vx[i] = vx;
            water.vy[i] = vy;
            let nm = eff_manning(water, strata, ice_m, i) as f32;
            let n2_grain = (nm * nm).min(0.026 * 0.026);
            water.shear[i] = 1000.0 * crate::water::G * n2_grain * sp * sp / hv.max(0.02).cbrt();
            if hv > 0.08 && sp > 0.75 {
                let fr = sp / (crate::water::G * hv).sqrt();
                if fr > 0.78 {
                    water.whitewater[i] = water.whitewater[i].max(((fr - 0.78) / 0.55).clamp(0.0, 1.0));
                }
            }
        }
    }

    WaterMetrics {
        advanced_s,
        substeps,
        active_cells,
        waterfall_count: water.waterfalls.len(),
        max_depth,
        max_speed,
        max_dh_dt,
    }
}

pub(crate) fn step(water: &mut Water, strata: &Strata, ice_m: &[f32], inflow_scale: f32, dt_total: f64) -> WaterMetrics {
    let w = water.width;
    let ht = water.height;
    let n = w * ht;
    let xm = w - 1;
    let ym = ht - 1;
    let dx = water.cell_m as f64;
    let dx_f = water.cell_m;
    let area = dx * dx;
    let inflow_f64 = inflow_scale as f64;
    let nat_fall = (1.35 * dx).max(0.95);
    let ctrl_fall = (0.80 * dx).max(0.40);

    let mut sc = std::mem::take(&mut water.scratch);
    sc.resize(w, ht);

    let mut any_active = false;
    let mut map_has_outlet = false;
    sc.has_inflow.fill(false);
    for y in 0..ht {
        if matches!(water.border_west[y], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
            sc.has_inflow[y * w] = true;
            any_active = true;
        }
        if matches!(water.border_east[y], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
            sc.has_inflow[y * w + xm] = true;
            any_active = true;
        }
        if matches!(water.border_west[y], BorderCondition::Open | BorderCondition::FixedStage(_))
            || matches!(water.border_east[y], BorderCondition::Open | BorderCondition::FixedStage(_))
        {
            map_has_outlet = true;
        }
    }
    for x in 0..w {
        if matches!(water.border_north[x], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
            sc.has_inflow[x] = true;
            any_active = true;
        }
        if matches!(water.border_south[x], BorderCondition::Inflow(_) | BorderCondition::FixedStage(_)) {
            sc.has_inflow[ym * w + x] = true;
            any_active = true;
        }
        if matches!(water.border_north[x], BorderCondition::Open | BorderCondition::FixedStage(_))
            || matches!(water.border_south[x], BorderCondition::Open | BorderCondition::FixedStage(_))
        {
            map_has_outlet = true;
        }
    }

    sc.seed_cells.clear();
    for i in 0..n {
        let zi = strata.z[i] as f64;
        let im = ice_m[i];
        let il = if im > 0.0 { (ICE_DENSITY_RATIO * im) as f64 } else { 0.0 };
        let hi = water.h[i] as f64;
        sc.z[i] = zi;
        sc.ice[i] = il;
        let nm = eff_manning(water, strata, ice_m, i);
        sc.n_sq[i] = nm * nm;
        sc.h_old[i] = hi;
        let e0 = eta_from_depth(zi, il, hi);
        sc.eta[i] = e0;
        sc.eta_init[i] = e0;
        if hi > WET_EPS || sc.has_inflow[i] {
            any_active = true;
            sc.seed_cells.push(i);
        }
    }

    if !any_active {
        clear_fluxes(water);
        water.scratch = sc;
        return finalize_diagnostics(water, strata, ice_m, dt_total, 0, 0, 0.0);
    }

    let mut still = true;
    for y in 0..ht {
        let iw = y * w;
        let ie = iw + xm;
        if sc.has_inflow[iw] || sc.has_inflow[ie] { still = false; break; }
        if matches!(water.border_west[y], BorderCondition::Open) && sc.h_old[iw] > WET_EPS { still = false; break; }
        if matches!(water.border_east[y], BorderCondition::Open) && sc.h_old[ie] > WET_EPS { still = false; break; }
    }
    if still {
        for x in 0..w {
            let is = ym * w + x;
            if sc.has_inflow[x] || sc.has_inflow[is] { still = false; break; }
            if matches!(water.border_north[x], BorderCondition::Open) && sc.h_old[x] > WET_EPS { still = false; break; }
            if matches!(water.border_south[x], BorderCondition::Open) && sc.h_old[is] > WET_EPS { still = false; break; }
        }
    }
    if still {
        for &a in &sc.seed_cells {
            if sc.h_old[a] <= WET_EPS { continue; }
            let x = a % w;
            let y = a / w;
            let ea = sc.eta[a];
            let za = sc.z[a];
            if x > 0 {
                let b = a - 1;
                let zf = face_z_open(sc.z[b], za, water.fx_ctrl[y * xm + x - 1]);
                if (ea > zf || sc.eta[b] > zf) && (ea as f32 != sc.eta[b] as f32) { still = false; break; }
            }
            if x < xm {
                let b = a + 1;
                let zf = face_z_open(za, sc.z[b], water.fx_ctrl[y * xm + x]);
                if (ea > zf || sc.eta[b] > zf) && (ea as f32 != sc.eta[b] as f32) { still = false; break; }
            }
            if y > 0 {
                let b = a - w;
                let zf = face_z_open(sc.z[b], za, water.fy_ctrl[b]);
                if (ea > zf || sc.eta[b] > zf) && (ea as f32 != sc.eta[b] as f32) { still = false; break; }
            }
            if y < ym {
                let b = a + w;
                let zf = face_z_open(za, sc.z[b], water.fy_ctrl[a]);
                if (ea > zf || sc.eta[b] > zf) && (ea as f32 != sc.eta[b] as f32) { still = false; break; }
            }
        }
    }
    if still {
        clear_fluxes(water);
        water.scratch = sc;
        return finalize_diagnostics(water, strata, ice_m, dt_total, 0, 0, 0.0);
    }

    let fx = &water.fx_ctrl;
    let fy = &water.fy_ctrl;

    let is_border_open = |x: usize, y: usize| -> bool {
        (x == 0 && !matches!(water.border_west[y], BorderCondition::Closed))
            || (x == xm && !matches!(water.border_east[y], BorderCondition::Closed))
            || (y == 0 && !matches!(water.border_north[x], BorderCondition::Closed))
            || (y == ym && !matches!(water.border_south[x], BorderCondition::Closed))
    };
    let has_ctrl_adj = |c: usize, x: usize, y: usize| -> bool {
        (x > 0 && !fx[y * xm + x - 1].is_default())
            || (x < xm && !fx[y * xm + x].is_default())
            || (y > 0 && !fy[c - w].is_default())
            || (y < ym && !fy[c].is_default())
    };

    sc.q_lat.fill(0.0);
    if dt_total > 600.0 && map_has_outlet && sc.seed_cells.len() > 1024 {
        sc.runoff_cells.clear();
        let is_hill_cell = |c: usize, h_old: &[f64], z: &[f64], ice: &[f64], has_in: &[bool]| -> bool {
            if h_old[c] >= 0.035 || ice[c] > 0.0 || has_in[c] {
                return false;
            }
            let x = c % w;
            let y = c / w;
            if is_border_open(x, y) || has_ctrl_adj(c, x, y) {
                return false;
            }
            let zi = z[c];
            (x > 0 && z[c - 1] < zi - 1.0e-4)
                || (x < xm && z[c + 1] < zi - 1.0e-4)
                || (y > 0 && z[c - w] < zi - 1.0e-4)
                || (y < ym && z[c + w] < zi - 1.0e-4)
        };
        for &i in &sc.seed_cells {
            if sc.h_old[i] > WET_EPS && is_hill_cell(i, &sc.h_old, &sc.z, &sc.ice, &sc.has_inflow) {
                sc.in_q[i] = true;
                sc.runoff_cells.push(i);
            }
        }
        if sc.runoff_cells.len() > 512 {
            let mut head_r = 0usize;
            while head_r < sc.runoff_cells.len() {
                let i = sc.runoff_cells[head_r];
                head_r += 1;
                let x = i % w;
                let y = i / w;
                let zi = sc.z[i];
                let mut try_push = |nb: usize| {
                    if !sc.in_q[nb] && sc.z[nb] < zi - 1.0e-4 && is_hill_cell(nb, &sc.h_old, &sc.z, &sc.ice, &sc.has_inflow) {
                        sc.in_q[nb] = true;
                        sc.runoff_cells.push(nb);
                    }
                };
                if x > 0 { try_push(i - 1); }
                if x < xm { try_push(i + 1); }
                if y > 0 { try_push(i - w); }
                if y < ym { try_push(i + w); }
            }
            let mut keyed: Vec<(u32, usize)> = Vec::with_capacity(sc.runoff_cells.len());
            for &i in &sc.runoff_cells {
                let b = (sc.z[i] as f32).to_bits();
                let k = if (b & 0x8000_0000) != 0 { !b } else { b ^ 0x8000_0000 };
                keyed.push((!k, i));
            }
            keyed.sort_unstable();
            for &(_, i) in &keyed {
                let hi = sc.h_old[i];
                let qi_in = sc.q_lat[i];
                let v_avail = hi * area + qi_in * dt_total;
                if v_avail <= WET_EPS * area { continue; }
                let x = i % w;
                let y = i / w;
                let zi = sc.z[i];
                let mut nbs = [0usize; 4];
                let mut ws = [0.0f64; 4];
                let mut cnt = 0usize;
                let mut w_sum = 0.0f64;
                let mut s_max = 0.0f64;
                let mut add_d = |nb: usize| {
                    let drop = zi - sc.z[nb];
                    if drop > 1.0e-4 && (sc.in_q[nb] || sc.z[nb] + sc.h_old[nb] < zi) {
                        let wt = drop.sqrt();
                        nbs[cnt] = nb;
                        ws[cnt] = wt;
                        cnt += 1;
                        w_sum += wt;
                        if drop > s_max { s_max = drop; }
                    }
                };
                if x > 0 { add_d(i - 1); }
                if x < xm { add_d(i + 1); }
                if y > 0 { add_d(i - w); }
                if y < ym { add_d(i + w); }
                if cnt == 0 || w_sum <= 0.0 { continue; }
                let q_i = v_avail / dt_total;
                let slope = s_max / dx;
                let n_m = sc.n_sq[i].sqrt();
                let h_eq = fast_pow06(q_i * n_m / (dx * slope.sqrt()));
                let mut h_rem = h_eq.min(v_avail / area);
                if h_rem < 5.0e-5 {
                    h_rem = 0.0;
                }
                let v_out = (v_avail - h_rem * area).max(0.0);
                if v_out > 0.0 {
                    sc.h_old[i] = h_rem;
                    sc.q_lat[i] = 0.0;
                    let q_out_r = v_out / dt_total;
                    let inv_w = q_out_r / w_sum;
                    for k in 0..cnt {
                        sc.q_lat[nbs[k]] += ws[k] * inv_w;
                    }
                }
            }
            for i in 0..n {
                if sc.q_lat[i] > 0.0 && !sc.has_inflow[i] && sc.ice[i] <= 0.0 {
                    let x = i % w;
                    let y = i / w;
                    if !is_border_open(x, y) && !has_ctrl_adj(i, x, y) {
                        let mut z_rim = f64::INFINITY;
                        if x > 0 { z_rim = z_rim.min(sc.z[i - 1]); }
                        if x < xm { z_rim = z_rim.min(sc.z[i + 1]); }
                        if y > 0 { z_rim = z_rim.min(sc.z[i - w]); }
                        if y < ym { z_rim = z_rim.min(sc.z[i + w]); }
                        let dh_lat = sc.q_lat[i] * dt_total / area;
                        let h_full = sc.h_old[i] + dh_lat;
                        if sc.z[i] + h_full <= z_rim || (dh_lat < 1.0e-4 && sc.h_old[i] < 0.02 && water.vx[i].abs() + water.vy[i].abs() <= 1.0e-3) {
                            sc.h_old[i] = h_full;
                            sc.q_lat[i] = 0.0;
                        }
                    }
                }
            }
            sc.seed_cells.clear();
            for i in 0..n {
                let was_runoff = sc.in_q[i];
                sc.in_q[i] = false;
                let hi = sc.h_old[i];
                let e0 = eta_from_depth(sc.z[i], sc.ice[i], hi);
                sc.eta[i] = e0;
                sc.eta_init[i] = e0;
                if sc.has_inflow[i] || sc.q_lat[i] > 1.0e-12 || hi > if was_runoff { 0.015 } else { WET_EPS } {
                    sc.seed_cells.push(i);
                }
            }
        } else {
            for &i in &sc.runoff_cells {
                sc.in_q[i] = false;
            }
        }
    }
    if dt_total > 600.0 && map_has_outlet && sc.seed_cells.len() > 1024 {
        let mut write = 0usize;
        for idx in 0..sc.seed_cells.len() {
            let i = sc.seed_cells[idx];
            let mut keep = sc.has_inflow[i]
                || sc.q_lat[i] > 1.0e-12
                || water.vx[i].abs() + water.vy[i].abs() > 1.0e-3;
            if !keep {
                let x = i % w;
                let y = i / w;
                let ea = sc.eta[i];
                let za = sc.z[i];
                if is_border_open(x, y) {
                    keep = true;
                }
                if !keep && x > 0 {
                    let fc = fx[y * xm + x - 1];
                    let b = i - 1;
                    let zf = face_z_open(sc.z[b], za, fc);
                    if !fc.is_default() || ((ea > zf || sc.eta[b] > zf) && (ea - sc.eta[b]).abs() > 5.0e-5) {
                        keep = true;
                    }
                }
                if !keep && x < xm {
                    let fc = fx[y * xm + x];
                    let b = i + 1;
                    let zf = face_z_open(za, sc.z[b], fc);
                    if !fc.is_default() || ((ea > zf || sc.eta[b] > zf) && (ea - sc.eta[b]).abs() > 5.0e-5) {
                        keep = true;
                    }
                }
                if !keep && y > 0 {
                    let fc = fy[i - w];
                    let b = i - w;
                    let zf = face_z_open(sc.z[b], za, fc);
                    if !fc.is_default() || ((ea > zf || sc.eta[b] > zf) && (ea - sc.eta[b]).abs() > 5.0e-5) {
                        keep = true;
                    }
                }
                if !keep && y < ym {
                    let fc = fy[i];
                    let b = i + w;
                    let zf = face_z_open(za, sc.z[b], fc);
                    if !fc.is_default() || ((ea > zf || sc.eta[b] > zf) && (ea - sc.eta[b]).abs() > 5.0e-5) {
                        keep = true;
                    }
                }
            }
            if keep {
                sc.seed_cells[write] = i;
                write += 1;
            }
        }
        sc.seed_cells.truncate(write);
    }

    let ninv_pair = |a: usize, b: usize, n_sq: &[f64]| -> f64 {
        1.0 / (0.5 * (n_sq[a] + n_sq[b])).sqrt()
    };

    let gs_cell = |i: usize, eta: &mut [f64], h_old: f64, q_lat_i: f64, inv_dt: f64, max_it_gs: usize, z: &[f64], ice: &[f64], n_sq: &[f64]| -> f64 {
        let x = i % w;
        let y = i / w;
        let zi = z[i];
        let ii = ice[i];
        let mut ec = eta[i].max(zi);
        let (mut lo, mut hi) = (zi, f64::INFINITY);
        let v_old = h_old * area;
        for it_gs in 0..max_it_gs {
            let (hc, dhc) = depth_and_deriv_from_eta(zi, ii, ec);
            let mut f = (hc * area - v_old) * inv_dt - q_lat_i;
            let mut df = dhc * area * inv_dt;
            if x > 0 {
                let nb = i - 1;
                let fi = y * xm + x - 1;
                let zf = face_z_open(z[nb], zi, fx[fi]);
                if ec > zf || eta[nb] > zf {
                    let (q, _, _, jb) = face_flux(z[nb], zi, ice[nb], ii, eta[nb], ec, ninv_pair(nb, i, n_sq), dx, fx[fi], nat_fall);
                    f -= q;
                    df += jb;
                }
            }
            if x < xm {
                let nb = i + 1;
                let fi = y * xm + x;
                let zf = face_z_open(zi, z[nb], fx[fi]);
                if ec > zf || eta[nb] > zf {
                    let (q, _, ja, _) = face_flux(zi, z[nb], ii, ice[nb], ec, eta[nb], ninv_pair(i, nb, n_sq), dx, fx[fi], nat_fall);
                    f += q;
                    df += ja;
                }
            }
            if y > 0 {
                let nb = i - w;
                let fi = nb;
                let zf = face_z_open(z[nb], zi, fy[fi]);
                if ec > zf || eta[nb] > zf {
                    let (q, _, _, jb) = face_flux(z[nb], zi, ice[nb], ii, eta[nb], ec, ninv_pair(nb, i, n_sq), dx, fy[fi], nat_fall);
                    f -= q;
                    df += jb;
                }
            }
            if y < ym {
                let nb = i + w;
                let fi = i;
                let zf = face_z_open(zi, z[nb], fy[fi]);
                if ec > zf || eta[nb] > zf {
                    let (q, _, ja, _) = face_flux(zi, z[nb], ii, ice[nb], ec, eta[nb], ninv_pair(i, nb, n_sq), dx, fy[fi], nat_fall);
                    f += q;
                    df += ja;
                }
            }
            if x == 0 || x == xm || y == 0 || y == ym {
                let (qb, dqb) = cell_border_sum(water, x, y, zi, ii, ec, dx, inflow_f64);
                f += qb;
                df += dqb;
            }
            if f.abs() <= 1.0e-6 { break; }
            if f < 0.0 { lo = ec; } else { hi = ec; }
            if ec == zi && f >= 0.0 { break; }
            let mut next = if hc <= 1.0e-4 && f < 0.0 {
                (ec + 0.02).min(if hi.is_finite() { 0.5 * (lo + hi) } else { ec + 0.02 })
            } else {
                let max_up = (0.15 + 0.6 * hc).min(1.0);
                let step = if df > 1.0e-12 { (f / df).clamp(-max_up, 1.0) } else if f < 0.0 { -0.05 } else { 0.05 };
                (ec - step).max(zi)
            };
            if it_gs == 0 && (next - ec).abs() < 2.0e-4 && next > lo && next < hi { ec = next; break; }
            if (next - ec).abs() < 1.0e-5 { ec = next; break; }
            if next <= lo || next >= hi {
                next = if hi.is_finite() { 0.5 * (lo + hi) } else { lo + 0.05 };
            }
            ec = next;
        }
        let old = eta[i];
        eta[i] = ec;
        ec - old
    };

    let mut rem = dt_total;
    let mut dt = dt_total;
    let mut substeps = 0usize;
    let mut attempts = 0usize;
    let mut active_last = 0usize;
    let mut total_in = 0.0f64;
    let mut total_out = 0.0f64;

    while rem > 1.0e-9 && substeps < 128 && attempts < 256 {
        attempts += 1;
        dt = dt.min(rem);
        let inv_dt = 1.0 / dt;

        for &i in &sc.active_cells {
            let e0 = eta_from_depth(sc.z[i], sc.ice[i], sc.h_old[i]);
            sc.eta[i] = e0;
            sc.eta_init[i] = e0;
            sc.in_q[i] = false;
            sc.active_map[i] = usize::MAX;
        }
        sc.active_cells.clear();
        for &i in &sc.seed_cells {
            let e0 = eta_from_depth(sc.z[i], sc.ice[i], sc.h_old[i]);
            sc.eta[i] = e0;
            sc.eta_init[i] = e0;
            sc.active_map[i] = sc.active_cells.len();
            sc.active_cells.push(i);
        }

        let mut converged = false;
        let mut direct_eta = false;
        let mut flood_fills = 0usize;
        let mut def_0 = 0.0f64;
        let mut prev_na = 0usize;
        let mut cut_dt_hint: Option<f64> = None;
        let mut nit_used = 0usize;
        let max_nit = 36usize;
        for nit in 0..max_nit {
            nit_used = nit;
            let old_na = sc.active_cells.len();
            for &i in &sc.active_cells {
                sc.reach[i] = sc.eta[i];
            }
            let expand_rings = if nit == 0 { 16 } else { 8 };
            let mut ring_start = 0usize;
            for ring in 0..expand_rings {
                let cur_len = sc.active_cells.len();
                for k in ring_start..cur_len {
                    let i = sc.active_cells[k];
                    let ri = sc.reach[i];
                    if ring == 0 && ri <= sc.z[i] + WET_EPS && sc.h_old[i] <= WET_EPS && !sc.has_inflow[i] && sc.q_lat[i] <= 1.0e-12 { continue; }
                    let h_carry = (ri - sc.z[i]).max(0.0);
                    if ring >= 2 && dt > 600.0 && h_carry < 0.012 && !sc.has_inflow[i] { continue; }
                    let halo = ri - 1.0e-7;
                    let x = i % w;
                    let y = i / w;
                    let mut try_add = |nb: usize, zf: f64| {
                        if halo > zf && halo > sc.z[nb] && sc.active_map[nb] == usize::MAX {
                            sc.active_map[nb] = sc.active_cells.len();
                            sc.active_cells.push(nb);
                            sc.reach[nb] = ri.min(sc.z[nb] + h_carry).max(sc.eta[nb]);
                        }
                    };
                    if x > 0 { try_add(i - 1, face_z_open(sc.z[i - 1], sc.z[i], fx[y * xm + x - 1])); }
                    if x < xm { try_add(i + 1, face_z_open(sc.z[i], sc.z[i + 1], fx[y * xm + x])); }
                    if y > 0 { try_add(i - w, face_z_open(sc.z[i - w], sc.z[i], fy[i - w])); }
                    if y < ym { try_add(i + w, face_z_open(sc.z[i], sc.z[i + w], fy[i])); }
                }
                let na_now = sc.active_cells.len();
                if na_now == cur_len { break; }
                ring_start = cur_len;
            }
            let na = sc.active_cells.len();
            if na > old_na && dt > 60.0 {
                for k in old_na..na {
                    let i = sc.active_cells[k];
                    gs_cell(i, &mut sc.eta, sc.h_old[i], sc.q_lat[i], inv_dt, 3, &sc.z, &sc.ice, &sc.n_sq);
                }
            }
            active_last = na;
            if na == 0 {
                converged = true;
                break;
            }

            if nit == 0 || na != prev_na {
                let eta_ref = &sc.eta;
                sc.active_cells.sort_unstable_by(|&a, &b| eta_ref[b].total_cmp(&eta_ref[a]).then_with(|| a.cmp(&b)));
                for (ai, &i) in sc.active_cells.iter().enumerate() {
                    sc.active_map[i] = ai;
                }
                prev_na = na;
            }

            sc.rhs.clear(); sc.rhs.resize(na, 0.0);
            sc.lmass.clear(); sc.lmass.resize(na, 0.0);
            sc.edges.clear();
            sc.active_faces.clear();

            for (ai, &i) in sc.active_cells.iter().enumerate() {
                let x = i % w;
                let y = i / w;
                let (hc, dhc) = depth_and_deriv_from_eta(sc.z[i], sc.ice[i], sc.eta[i]);
                sc.rhs[ai] += (sc.h_old[i] - hc) * area * inv_dt + sc.q_lat[i];
                sc.lmass[ai] += dhc.max(1.0) * area * inv_dt;
                if x == 0 || x == xm || y == 0 || y == ym {
                    let (qb, dqb) = cell_border_sum(water, x, y, sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64);
                    sc.rhs[ai] -= qb;
                    sc.lmass[ai] += dqb;
                }
                if x < xm {
                    let nb = i + 1;
                    let fi = y * xm + x;
                    let fc = fx[fi];
                    let zf = face_z_open(sc.z[i], sc.z[nb], fc);
                    if zf.is_finite() {
                        let ab = sc.active_map[nb];
                        let n_inv = ninv_pair(i, nb, &sc.n_sq);
                        if ab == usize::MAX && !map_has_outlet {
                            sc.active_faces.push(ActiveFace { a: i, b: nb, aa: ai, ab, zf });
                        }
                        if sc.eta[i] > zf || sc.eta[nb] > zf {
                            let (q, _, ja, jb) = face_flux(sc.z[i], sc.z[nb], sc.ice[i], sc.ice[nb], sc.eta[i], sc.eta[nb], n_inv, dx, fc, nat_fall);
                            sc.rhs[ai] -= q;
                            if ab != usize::MAX {
                                sc.rhs[ab] += q;
                                if ja > 0.0 || jb > 0.0 {
                                    sc.edges.push((ai, ab, ja, jb));
                                }
                            } else {
                                sc.lmass[ai] += ja;
                            }
                        }
                    }
                }
                if x > 0 && sc.active_map[i - 1] == usize::MAX {
                    let nb = i - 1;
                    let fi = y * xm + x - 1;
                    let fc = fx[fi];
                    let zf = face_z_open(sc.z[nb], sc.z[i], fc);
                    if zf.is_finite() {
                        let n_inv = ninv_pair(nb, i, &sc.n_sq);
                        if !map_has_outlet {
                            sc.active_faces.push(ActiveFace { a: nb, b: i, aa: usize::MAX, ab: ai, zf });
                        }
                        if sc.eta[nb] > zf || sc.eta[i] > zf {
                            let (q, _, _, jb) = face_flux(sc.z[nb], sc.z[i], sc.ice[nb], sc.ice[i], sc.eta[nb], sc.eta[i], n_inv, dx, fc, nat_fall);
                            sc.rhs[ai] += q;
                            sc.lmass[ai] += jb;
                        }
                    }
                }
                if y < ym {
                    let nb = i + w;
                    let fi = i;
                    let fc = fy[fi];
                    let zf = face_z_open(sc.z[i], sc.z[nb], fc);
                    if zf.is_finite() {
                        let ab = sc.active_map[nb];
                        let n_inv = ninv_pair(i, nb, &sc.n_sq);
                        if ab == usize::MAX && !map_has_outlet {
                            sc.active_faces.push(ActiveFace { a: i, b: nb, aa: ai, ab, zf });
                        }
                        if sc.eta[i] > zf || sc.eta[nb] > zf {
                            let (q, _, ja, jb) = face_flux(sc.z[i], sc.z[nb], sc.ice[i], sc.ice[nb], sc.eta[i], sc.eta[nb], n_inv, dx, fc, nat_fall);
                            sc.rhs[ai] -= q;
                            if ab != usize::MAX {
                                sc.rhs[ab] += q;
                                if ja > 0.0 || jb > 0.0 {
                                    sc.edges.push((ai, ab, ja, jb));
                                }
                            } else {
                                sc.lmass[ai] += ja;
                            }
                        }
                    }
                }
                if y > 0 && sc.active_map[i - w] == usize::MAX {
                    let nb = i - w;
                    let fi = nb;
                    let fc = fy[fi];
                    let zf = face_z_open(sc.z[nb], sc.z[i], fc);
                    if zf.is_finite() {
                        let n_inv = ninv_pair(nb, i, &sc.n_sq);
                        if !map_has_outlet {
                            sc.active_faces.push(ActiveFace { a: nb, b: i, aa: usize::MAX, ab: ai, zf });
                        }
                        if sc.eta[nb] > zf || sc.eta[i] > zf {
                            let (q, _, _, jb) = face_flux(sc.z[nb], sc.z[i], sc.ice[nb], sc.ice[i], sc.eta[nb], sc.eta[i], n_inv, dx, fc, nat_fall);
                            sc.rhs[ai] += q;
                            sc.lmass[ai] += jb;
                        }
                    }
                }
            }

            let mut def = 0.0f64;
            for &r in &sc.rhs {
                let d = r.abs() * dt / area;
                if d > def { def = d; }
            }
            if nit == 0 {
                def_0 = def;
            }
            let macro_grid = na > 1024;
            let tol = if nit == 0 { 1.0e-6 } else if macro_grid && dt > 60.0 { 5.0e-3 } else { 1.0e-4 };
            if def < tol || (nit + 1 == max_nit && macro_grid && def < 2.0e-2) {
                converged = true;
                break;
            }
            if dt > 600.0 && macro_grid {
                let r_rms = (dot(&sc.rhs, &sc.rhs) / (na as f64)).sqrt();
                let r_max = def * area / dt;
                let ok_pre = if nit == 0 {
                    r_rms < 2.0e-3 && r_max < 0.02
                } else {
                    r_rms < 1.5e-2 || (nit + 1 == max_nit && r_rms < 3.0e-2)
                };
                if ok_pre {
                    let (mut q_in_t, mut q_out_t, mut v_o_t, mut v_e_t) = (0.0, 0.0, 0.0, 0.0);
                    for &i in &sc.active_cells {
                        v_o_t += sc.h_old[i] * area + sc.q_lat[i] * dt;
                        v_e_t += depth_and_deriv_from_eta(sc.z[i], sc.ice[i], sc.eta[i]).0 * area;
                        let x = i % w;
                        let y = i / w;
                        if x == 0 { let q = border_flux(water.border_west[y], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0; if q < 0.0 { q_in_t -= q; } else { q_out_t += q; } }
                        if x == xm { let q = border_flux(water.border_east[y], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0; if q < 0.0 { q_in_t -= q; } else { q_out_t += q; } }
                        if y == 0 { let q = border_flux(water.border_north[x], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0; if q < 0.0 { q_in_t -= q; } else { q_out_t += q; } }
                        if y == ym { let q = border_flux(water.border_south[x], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0; if q < 0.0 { q_in_t -= q; } else { q_out_t += q; } }
                    }
                    let r_cap = if nit == 0 {
                        0.02
                    } else if nit + 1 == max_nit {
                        0.60_f64.max(0.25 * q_in_t)
                    } else {
                        0.25_f64.max(0.15 * q_in_t)
                    };
                    let bal_tol = if nit == 0 { 0.02 } else { 0.06 };
                    let v_out_ex = v_o_t + q_in_t * dt - v_e_t;
                    let q_out_vol = q_out_t * dt;
                    if r_max < r_cap && q_out_t > 1.0e-4 && v_out_ex >= 0.0 && (v_out_ex - q_out_vol).abs() <= bal_tol * q_out_vol.max(v_o_t) {
                        converged = true;
                        direct_eta = true;
                        break;
                    }
                }
            }
            if nit >= 18 && def > def_0.max(2.0) * 0.9 && dt > 5.0 && !(dt > 600.0 && macro_grid) && attempts < 128 {
                cut_dt_hint = Some((dt * 0.35).max(2.0));
                break;
            }

            let mut fine = GraphLevel::from_edges(na, sc.lmass.clone(), &sc.edges);
            sc.deta.clear(); sc.deta.resize(na, 0.0);
            if na <= 48 {
                fine.b.copy_from_slice(&sc.rhs);
                fine.solve_dense();
                sc.deta.copy_from_slice(&fine.x);
            } else {
                let b2 = dot(&sc.rhs, &sc.rhs);
                let rel_tol = if macro_grid && map_has_outlet {
                    if dt > 600.0 {
                        let rms = (b2 / (na as f64)).sqrt();
                        if rms > 3.0e-3 { 0.05 } else if rms > 5.0e-4 { 0.015 } else { 2.0e-3 }
                    } else if b2 > 0.5 {
                        0.06
                    } else if b2 > 1.0e-3 {
                        8.0e-3
                    } else {
                        1.0e-3
                    }
                } else {
                    (0.01 * (def / 0.5).min(1.0)).clamp(1.0e-6, 0.01)
                };
                fine.b.copy_from_slice(&sc.rhs);
                fine.smooth_dilu(1, true);
                let mut res_chk = std::mem::take(&mut fine.r);
                fine.apply(&fine.x, &mut res_chk);
                let r2: f64 = sc.rhs.iter().zip(&res_chk).map(|(a, b)| (a - b) * (a - b)).sum();
                fine.r = res_chk;
                if r2 <= b2 * rel_tol * rel_tol {
                    sc.deta.copy_from_slice(&fine.x);
                } else {
                    let mut levels = build_hierarchy(fine);
                    let max_bi = if na > 50_000 { 8 } else if macro_grid && map_has_outlet { 12 } else { 24 };
                    solve_bicgstab(&mut levels, &sc.rhs, &mut sc.deta, &mut sc.bicg, rel_tol, max_bi);
                }
            }
            let mut max_d = 0.0f64;
            for (ai, &i) in sc.active_cells.iter().enumerate() {
                let hc = (sc.eta[i] - sc.z[i]).max(0.0);
                if hc <= WET_EPS && sc.rhs[ai] <= 1.0e-12 {
                    sc.deta[ai] = 0.0;
                    continue;
                }
                let d_lo = -(0.15 + 0.5 * hc).min(0.6);
                let d_hi = (0.08 + 0.35 * hc).min(0.4);
                let d = sc.deta[ai].clamp((sc.z[i] - sc.eta[i]).max(d_lo), d_hi);
                sc.deta[ai] = d;
                let a = d.abs();
                if a > max_d { max_d = a; }
            }

            if !map_has_outlet && flood_fills < 2 {
                let mut overtops_inactive = false;
                for f in &sc.active_faces {
                    if f.ab == usize::MAX && sc.eta[f.a] + sc.deta[f.aa] > f.zf + 1.0e-4 {
                        overtops_inactive = true;
                        break;
                    }
                    if f.aa == usize::MAX && sc.eta[f.b] + sc.deta[f.ab] > f.zf + 1.0e-4 {
                        overtops_inactive = true;
                        break;
                    }
                }
                let v_excess: f64 = sc.rhs.iter().sum::<f64>().max(0.0) * dt;
                if v_excess > 1.0e-4 && (overtops_inactive || (nit == 0 && v_excess > 0.02 * area * (na as f64))) {
                        flood_fills += 1;
                        let mut heap: BinaryHeap<Reverse<(OrdF64, usize)>> = BinaryHeap::new();
                        let mut seen = vec![false; n];
                        let mut pool: Vec<usize> = Vec::new();
                        for (ai, &i) in sc.active_cells.iter().enumerate() {
                            if sc.deta[ai] > 0.02 || (!overtops_inactive && sc.eta[i] > sc.z[i] + WET_EPS) {
                                seen[i] = true;
                                heap.push(Reverse((OrdF64(sc.eta[i]), i)));
                            }
                        }
                        let mut wl = -f64::INFINITY;
                        let mut pool_area = 0.0;
                        let mut v_rem = v_excess;
                        while let Some(Reverse((OrdF64(zc), c))) = heap.pop() {
                            if pool_area > 0.0 && zc > wl {
                                let dv = (zc - wl) * pool_area;
                                if dv >= v_rem {
                                    wl += v_rem / pool_area;
                                    v_rem = 0.0;
                                    break;
                                }
                                v_rem -= dv;
                                wl = zc;
                            } else if pool_area == 0.0 {
                                wl = zc;
                            }
                            pool.push(c);
                            pool_area += area;
                            if sc.active_map[c] == usize::MAX {
                                sc.active_map[c] = sc.active_cells.len();
                                sc.active_cells.push(c);
                            }
                            let x = c % w;
                            let y = c / w;
                            let mut try_nb = |nb: usize, fc: FaceControl, z_a: f64, z_b: f64| {
                                if seen[nb] { return; }
                                let zf = face_z_open(z_a, z_b, fc);
                                if zf.is_finite() {
                                    seen[nb] = true;
                                    let key = zf.max(sc.z[nb]).max(sc.eta[nb]);
                                    heap.push(Reverse((OrdF64(key), nb)));
                                }
                            };
                            if x > 0 { try_nb(c - 1, fx[y * xm + x - 1], sc.z[c - 1], sc.z[c]); }
                            if x < xm { try_nb(c + 1, fx[y * xm + x], sc.z[c], sc.z[c + 1]); }
                            if y > 0 { try_nb(c - w, fy[c - w], sc.z[c - w], sc.z[c]); }
                            if y < ym { try_nb(c + w, fy[c], sc.z[c], sc.z[c + w]); }
                        }
                        if v_rem > 0.0 && pool_area > 0.0 {
                            wl += (v_rem / pool_area).min(20.0);
                        }
                        for &c in &pool {
                            if wl > sc.eta[c] {
                                sc.eta[c] = wl;
                            }
                        }
                        continue;
                }
            }

            let omega = if dt > 60.0 && max_d > 0.08 { 0.6 } else { 1.0 };
            for (ai, &i) in sc.active_cells.iter().enumerate() {
                sc.eta[i] = (sc.eta[i] + omega * sc.deta[ai]).max(sc.z[i]);
            }
            if dt > 60.0 && (map_has_outlet || max_d > 0.02) {
                let is_macro_step = macro_grid && dt > 600.0;
                let max_it_gs = if is_macro_step { 3 } else { 5 };
                let gs_thresh = if na > 50_000 { 5.0e-3 } else if macro_grid { 3.0e-3 } else { 0.0 };
                for (ai, &i) in sc.active_cells.iter().enumerate() {
                    if sc.deta[ai].abs() > gs_thresh || sc.rhs[ai].abs() > gs_thresh {
                        gs_cell(i, &mut sc.eta, sc.h_old[i], sc.q_lat[i], inv_dt, max_it_gs, &sc.z, &sc.ice, &sc.n_sq);
                    }
                }
                for (ai, &i) in sc.active_cells.iter().enumerate().rev() {
                    if sc.deta[ai].abs() > gs_thresh || sc.rhs[ai].abs() > gs_thresh {
                        gs_cell(i, &mut sc.eta, sc.h_old[i], sc.q_lat[i], inv_dt, max_it_gs, &sc.z, &sc.ice, &sc.n_sq);
                    }
                }
            }
        }

        if !converged {
            if dt > 1.0e-4 && attempts < 256 {
                dt = cut_dt_hint.unwrap_or(dt * 0.4).min(dt * 0.5).max(1.0e-4);
                continue;
            }
            break;
        }

        if direct_eta {
            let (mut v_o_t, mut v_n_t, mut step_in) = (0.0, 0.0, 0.0);
            sc.seed_cells.clear();
            for &i in &sc.active_cells {
                v_o_t += sc.h_old[i] * area + sc.q_lat[i] * dt;
                let hn = depth_and_deriv_from_eta(sc.z[i], sc.ice[i], sc.eta[i]).0.max(0.0);
                v_n_t += hn * area;
                let x = i % w;
                let y = i / w;
                if x == 0 { let q = border_flux(water.border_west[y], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0; if q < 0.0 { step_in += -q * dt; } }
                if x == xm { let q = border_flux(water.border_east[y], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0; if q < 0.0 { step_in += -q * dt; } }
                if y == 0 { let q = border_flux(water.border_north[x], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0; if q < 0.0 { step_in += -q * dt; } }
                if y == ym { let q = border_flux(water.border_south[x], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0; if q < 0.0 { step_in += -q * dt; } }
                sc.h_old[i] = hn;
                if hn > WET_EPS || sc.has_inflow[i] || sc.q_lat[i] > 1.0e-12 {
                    sc.seed_cells.push(i);
                }
            }
            let step_out = (v_o_t + step_in - v_n_t).max(0.0);
            total_in += step_in;
            total_out += step_out;
            rem -= dt;
            substeps += 1;
            dt = (dt * 2.0).min(dt_total);
            continue;
        }

        for &i in &sc.active_cells {
            let x = i % w;
            let y = i / w;
            sc.out_vol[i] = 0.0;
            sc.in_vol[i] = sc.q_lat[i] * dt;
            if x < xm { sc.qx_dv[y * xm + x] = 0.0; }
            if x > 0 { sc.qx_dv[y * xm + x - 1] = 0.0; }
            if y < ym { sc.qy_dv[i] = 0.0; }
            if y > 0 { sc.qy_dv[i - w] = 0.0; }
            if x == 0 { sc.bw_dv[y] = 0.0; }
            if x == xm { sc.be_dv[y] = 0.0; }
            if y == 0 { sc.bn_dv[x] = 0.0; }
            if y == ym { sc.bs_dv[x] = 0.0; }
        }
        for &i in &sc.active_cells {
            let x = i % w;
            let y = i / w;
            if x < xm {
                let nb = i + 1;
                if sc.active_map[nb] != usize::MAX {
                    let fi = y * xm + x;
                    let zf = face_z_open(sc.z[i], sc.z[nb], fx[fi]);
                    if sc.eta[i] > zf || sc.eta[nb] > zf {
                        let dv = face_flux_q(sc.z[i], sc.z[nb], sc.ice[i], sc.ice[nb], sc.eta[i], sc.eta[nb], ninv_pair(i, nb, &sc.n_sq), dx, fx[fi], nat_fall).0 * dt;
                        sc.qx_dv[fi] = dv;
                        if dv > 0.0 { sc.out_vol[i] += dv; sc.in_vol[nb] += dv; }
                        else if dv < 0.0 { sc.out_vol[nb] -= dv; sc.in_vol[i] -= dv; }
                    }
                }
            }
            if y < ym {
                let nb = i + w;
                if sc.active_map[nb] != usize::MAX {
                    let fi = i;
                    let zf = face_z_open(sc.z[i], sc.z[nb], fy[fi]);
                    if sc.eta[i] > zf || sc.eta[nb] > zf {
                        let dv = face_flux_q(sc.z[i], sc.z[nb], sc.ice[i], sc.ice[nb], sc.eta[i], sc.eta[nb], ninv_pair(i, nb, &sc.n_sq), dx, fy[fi], nat_fall).0 * dt;
                        sc.qy_dv[fi] = dv;
                        if dv > 0.0 { sc.out_vol[i] += dv; sc.in_vol[nb] += dv; }
                        else if dv < 0.0 { sc.out_vol[nb] -= dv; sc.in_vol[i] -= dv; }
                    }
                }
            }
            if x == 0 {
                let dv = border_flux(water.border_west[y], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0 * dt;
                sc.bw_dv[y] = dv;
                if dv > 0.0 { sc.out_vol[i] += dv; } else { sc.in_vol[i] -= dv; }
            }
            if x == xm {
                let dv = border_flux(water.border_east[y], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0 * dt;
                sc.be_dv[y] = dv;
                if dv > 0.0 { sc.out_vol[i] += dv; } else { sc.in_vol[i] -= dv; }
            }
            if y == 0 {
                let dv = border_flux(water.border_north[x], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0 * dt;
                sc.bn_dv[x] = dv;
                if dv > 0.0 { sc.out_vol[i] += dv; } else { sc.in_vol[i] -= dv; }
            }
            if y == ym {
                let dv = border_flux(water.border_south[x], sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0 * dt;
                sc.bs_dv[x] = dv;
                if dv > 0.0 { sc.out_vol[i] += dv; } else { sc.in_vol[i] -= dv; }
            }
        }

        sc.neg_q.clear();
        for &i in &sc.active_cells {
            sc.in_q[i] = false;
            sc.h_next[i] = sc.h_old[i] + (sc.in_vol[i] - sc.out_vol[i]) / area;
            if sc.h_next[i] < -1.0e-12 {
                sc.in_q[i] = true;
                sc.neg_q.push(i);
            }
        }
        let mut qh = 0usize;
        let max_neg = (sc.active_cells.len() * 16).max(64);
        while qh < sc.neg_q.len() && qh < max_neg {
            let i = sc.neg_q[qh];
            qh += 1;
            sc.in_q[i] = false;
            if sc.h_next[i] >= -1.0e-12 { continue; }
            let x = i % w;
            let y = i / w;
            let mut out_c = 0.0;
            if x > 0 && sc.qx_dv[y * xm + x - 1] < 0.0 { out_c += -sc.qx_dv[y * xm + x - 1]; }
            if x < xm && sc.qx_dv[y * xm + x] > 0.0 { out_c += sc.qx_dv[y * xm + x]; }
            if y > 0 && sc.qy_dv[i - w] < 0.0 { out_c += -sc.qy_dv[i - w]; }
            if y < ym && sc.qy_dv[i] > 0.0 { out_c += sc.qy_dv[i]; }
            if x == 0 && sc.bw_dv[y] > 0.0 { out_c += sc.bw_dv[y]; }
            if x == xm && sc.be_dv[y] > 0.0 { out_c += sc.be_dv[y]; }
            if y == 0 && sc.bn_dv[x] > 0.0 { out_c += sc.bn_dv[x]; }
            if y == ym && sc.bs_dv[x] > 0.0 { out_c += sc.bs_dv[x]; }
            if out_c <= 0.0 { continue; }
            let cut = ((-sc.h_next[i] * area) / out_c).clamp(0.0, 1.0);
            let push_nb = |nb: usize, red: f64, h_next: &mut [f64], in_q: &mut [bool], neg_q: &mut Vec<usize>| {
                h_next[i] += red / area;
                if sc.active_map[nb] != usize::MAX {
                    h_next[nb] -= red / area;
                    if h_next[nb] < -1.0e-12 && !in_q[nb] { in_q[nb] = true; neg_q.push(nb); }
                }
            };
            if x > 0 && sc.qx_dv[y * xm + x - 1] < 0.0 {
                let fi = y * xm + x - 1;
                let red = -sc.qx_dv[fi] * cut;
                sc.qx_dv[fi] *= 1.0 - cut;
                push_nb(i - 1, red, &mut sc.h_next, &mut sc.in_q, &mut sc.neg_q);
            }
            if x < xm && sc.qx_dv[y * xm + x] > 0.0 {
                let fi = y * xm + x;
                let red = sc.qx_dv[fi] * cut;
                sc.qx_dv[fi] *= 1.0 - cut;
                push_nb(i + 1, red, &mut sc.h_next, &mut sc.in_q, &mut sc.neg_q);
            }
            if y > 0 && sc.qy_dv[i - w] < 0.0 {
                let fi = i - w;
                let red = -sc.qy_dv[fi] * cut;
                sc.qy_dv[fi] *= 1.0 - cut;
                push_nb(i - w, red, &mut sc.h_next, &mut sc.in_q, &mut sc.neg_q);
            }
            if y < ym && sc.qy_dv[i] > 0.0 {
                let fi = i;
                let red = sc.qy_dv[fi] * cut;
                sc.qy_dv[fi] *= 1.0 - cut;
                push_nb(i + w, red, &mut sc.h_next, &mut sc.in_q, &mut sc.neg_q);
            }
            if x == 0 && sc.bw_dv[y] > 0.0 { let r = sc.bw_dv[y] * cut; sc.bw_dv[y] -= r; sc.h_next[i] += r / area; }
            if x == xm && sc.be_dv[y] > 0.0 { let r = sc.be_dv[y] * cut; sc.be_dv[y] -= r; sc.h_next[i] += r / area; }
            if y == 0 && sc.bn_dv[x] > 0.0 { let r = sc.bn_dv[x] * cut; sc.bn_dv[x] -= r; sc.h_next[i] += r / area; }
            if y == ym && sc.bs_dv[x] > 0.0 { let r = sc.bs_dv[x] * cut; sc.bs_dv[x] -= r; sc.h_next[i] += r / area; }
        }

        let (mut v_old_tot, mut v_new_tot) = (0.0, 0.0);
        let (mut q_b0, mut q_b1) = (0.0, 0.0);
        for &i in &sc.active_cells {
            v_old_tot += sc.h_old[i] * area;
            v_new_tot += sc.h_next[i].max(0.0) * area;
            let x = i % w;
            let y = i / w;
            if x == 0 || x == xm || y == 0 || y == ym {
                q_b0 += cell_border_sum(water, x, y, sc.z[i], sc.ice[i], sc.eta_init[i], dx, inflow_f64).0;
                q_b1 += cell_border_sum(water, x, y, sc.z[i], sc.ice[i], sc.eta[i], dx, inflow_f64).0;
            }
        }
        let v_floor = 0.002 * area * (n as f64);
        let v_ref = v_old_tot.max(v_new_tot).max(v_floor);
        let tol_v = 0.30;
        let rel_change = (v_new_tot - v_old_tot).abs() / v_ref;
        let lte_rel = 0.5 * (q_b1 - q_b0).abs() * dt / v_ref;
        let dt_acc_min = (dt_total * 1.0e-4).max(0.05);
        if v_old_tot > 1.0e-6 && rel_change > tol_v && lte_rel > 0.15 && dt > dt_acc_min && substeps + 1 < 128 && attempts < 256 {
            let dt_ratio = dt * (0.8 * tol_v / rel_change).clamp(0.1, 0.5);
            let dt_rate = if q_b0.abs() > 1.0e-12 { 0.8 * tol_v * v_ref / q_b0.abs() } else { dt_ratio };
            dt = dt_ratio.min(dt_rate).max(dt_acc_min);
            continue;
        }

        let (mut step_in, mut step_out) = (0.0, 0.0);
        sc.seed_cells.clear();
        for &i in &sc.active_cells {
            let x = i % w;
            let y = i / w;
            if x == 0 { let dv = sc.bw_dv[y]; if dv < 0.0 { step_in += -dv; } else { step_out += dv; } }
            if x == xm { let dv = sc.be_dv[y]; if dv < 0.0 { step_in += -dv; } else { step_out += dv; } }
            if y == 0 { let dv = sc.bn_dv[x]; if dv < 0.0 { step_in += -dv; } else { step_out += dv; } }
            if y == ym { let dv = sc.bs_dv[x]; if dv < 0.0 { step_in += -dv; } else { step_out += dv; } }
            let hn = sc.h_next[i].max(0.0);
            sc.h_old[i] = hn;
            if hn > WET_EPS || sc.has_inflow[i] || sc.q_lat[i] > 1.0e-12 {
                sc.seed_cells.push(i);
            }
        }
        total_in += step_in;
        total_out += step_out;
        rem -= dt;
        substeps += 1;
        let err_m = rel_change.min(lte_rel * 2.0);
        let mut grow = if err_m > 1.0e-6 { (0.9 * tol_v / err_m).clamp(1.1, 8.0) } else { 8.0 };
        if nit_used <= 6 { grow = grow.min(5.0); }
        else if nit_used <= 12 { grow = grow.min(3.0); }
        else if nit_used <= 18 { grow = grow.min(2.2); }
        else { grow = grow.min(1.8); }
        dt = (dt * grow).min(dt_total);
    }

    water.cum_inflow_m3 += total_in;
    water.cum_outflow_m3 += total_out;

    let advanced_s = (dt_total - rem).max(0.0);
    let mut max_dh = 0.0f32;
    for i in 0..n {
        let h_new = sc.h_old[i] as f32;
        if h_new != water.h[i] {
            let dh = (h_new - water.h[i]).abs();
            if dh > max_dh { max_dh = dh; }
            water.h[i] = h_new;
        }
        sc.eta[i] = eta_from_depth(sc.z[i], sc.ice[i], sc.h_old[i]);
    }

    clear_fluxes(water);
    for y in 0..ht {
        let iw = y * w;
        let ie = iw + xm;
        water.q_west[y] = border_flux(water.border_west[y], sc.z[iw], sc.ice[iw], sc.eta[iw], dx, inflow_f64).0 as f32;
        water.q_east[y] = border_flux(water.border_east[y], sc.z[ie], sc.ice[ie], sc.eta[ie], dx, inflow_f64).0 as f32;
    }
    for x in 0..w {
        let is = ym * w + x;
        water.q_north[x] = border_flux(water.border_north[x], sc.z[x], sc.ice[x], sc.eta[x], dx, inflow_f64).0 as f32;
        water.q_south[x] = border_flux(water.border_south[x], sc.z[is], sc.ice[is], sc.eta[is], dx, inflow_f64).0 as f32;
    }

    let fx_ro = &water.fx_ctrl;
    let fy_ro = &water.fy_ctrl;
    for &i in &sc.active_cells {
        let x = i % w;
        let y = i / w;
        if x < xm {
            let nb = i + 1;
            let fi = y * xm + x;
            let fc = fx_ro[fi];
            let zf = face_z_open(sc.z[i], sc.z[nb], fc);
            if sc.eta[i] > zf || sc.eta[nb] > zf {
                let (q_tot, q_surf) = face_flux_q(sc.z[i], sc.z[nb], sc.ice[i], sc.ice[nb], sc.eta[i], sc.eta[nb], ninv_pair(i, nb, &sc.n_sq), dx, fc, nat_fall);
                let a_up = sc.eta[i] >= sc.eta[nb];
                let (u, eu, ed) = if a_up { (i, sc.eta[i], sc.eta[nb]) } else { (nb, sc.eta[nb], sc.eta[i]) };
                let hu = depth_and_deriv_from_eta(sc.z[u], sc.ice[u], eu).0;
                let z_crest = sc.z[i].max(sc.z[nb]).max(fc.crest_z as f64);
                let h_c = (sc.z[u] + hu - z_crest).max(0.0);
                let mut q_face = q_tot;
                if q_surf.abs() > 1.0e-5 && is_waterfall_face(sc.z[i], sc.z[nb], sc.ice[u], h_c, ed, z_crest, fc, nat_fall, ctrl_fall) {
                    let dir = if a_up { FaceDir::East } else { FaceDir::West };
                    let wf = trace_waterfall(w, ht, dx_f, &strata.z, &water.h, fx_ro, fy_ro, &water.qx, &water.qy, u, dir, z_crest as f32, h_c as f32, q_surf.abs() as f32);
                    water.waterfalls.push(wf);
                    q_face = q_tot - q_surf;
                }
                water.qx[fi] = q_face as f32;
            }
        }
        if y < ym {
            let nb = i + w;
            let fi = i;
            let fc = fy_ro[fi];
            let zf = face_z_open(sc.z[i], sc.z[nb], fc);
            if sc.eta[i] > zf || sc.eta[nb] > zf {
                let (q_tot, q_surf) = face_flux_q(sc.z[i], sc.z[nb], sc.ice[i], sc.ice[nb], sc.eta[i], sc.eta[nb], ninv_pair(i, nb, &sc.n_sq), dx, fc, nat_fall);
                let a_up = sc.eta[i] >= sc.eta[nb];
                let (u, eu, ed) = if a_up { (i, sc.eta[i], sc.eta[nb]) } else { (nb, sc.eta[nb], sc.eta[i]) };
                let hu = depth_and_deriv_from_eta(sc.z[u], sc.ice[u], eu).0;
                let z_crest = sc.z[i].max(sc.z[nb]).max(fc.crest_z as f64);
                let h_c = (sc.z[u] + hu - z_crest).max(0.0);
                let mut q_face = q_tot;
                if q_surf.abs() > 1.0e-5 && is_waterfall_face(sc.z[i], sc.z[nb], sc.ice[u], h_c, ed, z_crest, fc, nat_fall, ctrl_fall) {
                    let dir = if a_up { FaceDir::South } else { FaceDir::North };
                    let wf = trace_waterfall(w, ht, dx_f, &strata.z, &water.h, fx_ro, fy_ro, &water.qx, &water.qy, u, dir, z_crest as f32, h_c as f32, q_surf.abs() as f32);
                    water.waterfalls.push(wf);
                    q_face = q_tot - q_surf;
                }
                water.qy[fi] = q_face as f32;
            }
        }
    }

    for &i in &sc.active_cells {
        sc.in_q[i] = false;
        sc.active_map[i] = usize::MAX;
    }
    sc.active_cells.clear();
    water.scratch = sc;
    let max_dh_dt = if advanced_s > 0.0 { (max_dh as f64 / advanced_s) as f32 } else { 0.0 };
    finalize_diagnostics(water, strata, ice_m, advanced_s, substeps, active_last, max_dh_dt)
}
