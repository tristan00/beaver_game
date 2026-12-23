#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(usize)]
pub enum Material {
    Gravel = 0,
    Sand = 1,
    Clay = 2,
    Mud = 3,
}

impl Material {
    pub const ALL: [Material; 4] = [
        Material::Gravel,
        Material::Sand,
        Material::Clay,
        Material::Mud,
    ];

    #[inline]
    pub const fn idx(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn props(self) -> MaterialProps {
        PROPS[self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialProps {
    pub k_sat: f32,
    pub porosity: f32,
    pub specific_yield: f32,
    pub tau_crit: f32,
    pub erodibility: f32,
    pub settling_v: f32,
    pub repose_dry: f32,
    pub repose_wet: f32,
    pub manning_n: f32,
    pub fertility: f32,
}

pub const PROPS: [MaterialProps; 4] = [
    MaterialProps {
        k_sat: 5.0e-3,
        porosity: 0.32,
        specific_yield: 0.25,
        tau_crit: 4.5,
        erodibility: 1.8e-9,
        settling_v: 0.45,
        repose_dry: 0.78,
        repose_wet: 0.62,
        manning_n: 0.040,
        fertility: 0.05,
    },
    MaterialProps {
        k_sat: 4.0e-4,
        porosity: 0.38,
        specific_yield: 0.22,
        tau_crit: 0.85,
        erodibility: 5.0e-9,
        settling_v: 0.06,
        repose_dry: 0.65,
        repose_wet: 0.42,
        manning_n: 0.030,
        fertility: 0.15,
    },
    MaterialProps {
        k_sat: 1.5e-7,
        porosity: 0.42,
        specific_yield: 0.04,
        tau_crit: 2.60,
        erodibility: 1.2e-9,
        settling_v: 0.0008,
        repose_dry: 1.05,
        repose_wet: 0.55,
        manning_n: 0.028,
        fertility: 0.45,
    },
    MaterialProps {
        k_sat: 1.5e-5,
        porosity: 0.48,
        specific_yield: 0.10,
        tau_crit: 0.45,
        erodibility: 8.5e-9,
        settling_v: 0.0025,
        repose_dry: 0.58,
        repose_wet: 0.28,
        manning_n: 0.025,
        fertility: 1.0,
    },
];

pub const BEDROCK_MANNING: f32 = 0.035;
pub const ACTIVE_TARGET_M: f32 = 0.15;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Strata {
    pub width: usize,
    pub height: usize,
    pub bedrock: Vec<f32>,
    pub active: [Vec<f32>; 4],
    pub sub: [Vec<f32>; 4],
    pub z: Vec<f32>,
}

impl Clone for Strata {
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            bedrock: self.bedrock.clone(),
            active: self.active.clone(),
            sub: self.sub.clone(),
            z: self.z.clone(),
        }
    }

    fn clone_from(&mut self, src: &Self) {
        self.width = src.width;
        self.height = src.height;
        self.bedrock.clone_from(&src.bedrock);
        for k in 0..4 {
            self.active[k].clone_from(&src.active[k]);
            self.sub[k].clone_from(&src.sub[k]);
        }
        self.z.clone_from(&src.z);
    }
}

impl Strata {
    pub fn from_surface_and_layers(
        width: usize,
        height: usize,
        bedrock: Vec<f32>,
        layers: [Vec<f32>; 4],
    ) -> Self {
        let n = width * height;
        assert_eq!(bedrock.len(), n);
        for l in &layers {
            assert_eq!(l.len(), n);
        }
        let mut active = [vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]];
        let mut sub = [vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]];
        let mut z = vec![0.0; n];
        for i in 0..n {
            let mut rem = ACTIVE_TARGET_M;
            for m in [Material::Mud, Material::Sand, Material::Clay, Material::Gravel] {
                let mi = m.idx();
                let avail = layers[mi][i].max(0.0);
                let take = avail.min(rem);
                active[mi][i] = take;
                sub[mi][i] = avail - take;
                rem -= take;
            }
            z[i] = bedrock[i]
                + active[0][i]
                + active[1][i]
                + active[2][i]
                + active[3][i]
                + sub[0][i]
                + sub[1][i]
                + sub[2][i]
                + sub[3][i];
        }
        Self {
            width,
            height,
            bedrock,
            active,
            sub,
            z,
        }
    }

    pub fn from_dem_default(width: usize, height: usize, surface: &[f32], cell_m: f32) -> Self {
        let n = width * height;
        assert_eq!(surface.len(), n);
        let mut bedrock = vec![0.0; n];
        let mut gravel = vec![0.0; n];
        let mut sand = vec![0.0; n];
        let mut clay = vec![0.0; n];
        let mut mud = vec![0.0; n];
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                let z0 = surface[i];
                let gx = if x + 1 < width && x > 0 {
                    (surface[i + 1] - surface[i - 1]) / (2.0 * cell_m)
                } else {
                    0.0
                };
                let gy = if y + 1 < height && y > 0 {
                    (surface[i + width] - surface[i - width]) / (2.0 * cell_m)
                } else {
                    0.0
                };
                let slope = gx.hypot(gy);
                let soil_depth = (2.0 / (1.0 + 3.0 * slope)).clamp(0.20, 2.0);
                let steep_t = (slope / 0.8).clamp(0.0, 1.0);
                let g = soil_depth * (0.04 + 0.08 * steep_t);
                let s = soil_depth * (0.26 * (1.0 - 0.3 * steep_t));
                let c = soil_depth * (0.36 + 0.10 * steep_t);
                let m = (soil_depth - g - s - c).max(0.0);
                bedrock[i] = z0 - (g + s + c + m);
                gravel[i] = g;
                sand[i] = s;
                clay[i] = c;
                mud[i] = m;
            }
        }
        Self::from_surface_and_layers(width, height, bedrock, [gravel, sand, clay, mud])
    }

    #[inline]
    pub fn recompute_z(&mut self, i: usize) {
        self.z[i] = self.bedrock[i]
            + self.active[0][i]
            + self.active[1][i]
            + self.active[2][i]
            + self.active[3][i]
            + self.sub[0][i]
            + self.sub[1][i]
            + self.sub[2][i]
            + self.sub[3][i];
    }

    #[inline]
    pub fn total_soil(&self, i: usize) -> f32 {
        (self.z[i] - self.bedrock[i]).max(0.0)
    }

    #[inline]
    pub fn active_thickness(&self, i: usize) -> f32 {
        self.active[0][i] + self.active[1][i] + self.active[2][i] + self.active[3][i]
    }

    #[inline]
    pub fn material_thickness(&self, i: usize, m: Material) -> f32 {
        let mi = m.idx();
        self.active[mi][i] + self.sub[mi][i]
    }

    #[inline]
    pub fn deposit(&mut self, i: usize, m: Material, dz: f32) {
        if dz <= 0.0 {
            return;
        }
        let mi = m.idx();
        self.active[mi][i] += dz;
        let act = self.active_thickness(i);
        if act > ACTIVE_TARGET_M * 1.5 {
            let excess = act - ACTIVE_TARGET_M;
            let inv = 1.0 / act;
            for k in 0..4 {
                let shift = (self.active[k][i] * inv * excess).min(self.active[k][i]);
                self.active[k][i] -= shift;
                self.sub[k][i] += shift;
            }
        }
        self.recompute_z(i);
    }

    #[inline]
    pub fn replenish_active(&mut self, i: usize) {
        let act = self.active_thickness(i);
        if act >= ACTIVE_TARGET_M * 0.5 {
            return;
        }
        let sub_tot = self.sub[0][i] + self.sub[1][i] + self.sub[2][i] + self.sub[3][i];
        if sub_tot <= 1.0e-7 {
            return;
        }
        let need = (ACTIVE_TARGET_M - act).min(sub_tot);
        let frac = need / sub_tot;
        for k in 0..4 {
            let shift = (self.sub[k][i] * frac).min(self.sub[k][i]);
            self.sub[k][i] -= shift;
            self.active[k][i] += shift;
        }
    }

    pub fn erode_material(&mut self, i: usize, m: Material, dz: f32) -> f32 {
        if dz <= 0.0 {
            return 0.0;
        }
        let mi = m.idx();
        let taken = self.active[mi][i].min(dz);
        self.active[mi][i] -= taken;
        self.recompute_z(i);
        taken
    }

    pub fn harvest_material(&mut self, i: usize, m: Material, dz: f32) -> f32 {
        if dz <= 0.0 {
            return 0.0;
        }
        let mi = m.idx();
        let taken = self.active[mi][i].min(dz);
        if taken <= 0.0 {
            return 0.0;
        }
        self.active[mi][i] -= taken;
        self.replenish_active(i);
        self.recompute_z(i);
        taken
    }

    fn cut(&self, i: usize, dz: f32) -> [[f32; 4]; 2] {
        let mut out = [[0.0f32; 4]; 2];
        if dz <= 0.0 {
            return out;
        }
        let mut rem = dz;
        let act = self.active_thickness(i);
        if act > 1.0e-7 {
            let take = act.min(rem);
            let frac = take / act;
            for k in 0..4 {
                let d = (self.active[k][i] * frac).min(self.active[k][i]);
                out[0][k] = d;
            }
            rem -= take;
        }
        if rem > 1.0e-7 {
            let sub_tot = self.sub[0][i] + self.sub[1][i] + self.sub[2][i] + self.sub[3][i];
            if sub_tot > 1.0e-7 {
                let take = sub_tot.min(rem);
                let frac = take / sub_tot;
                for k in 0..4 {
                    let d = (self.sub[k][i] * frac).min(self.sub[k][i]);
                    out[1][k] = d;
                }
            }
        }
        out
    }

    pub fn preview_cut(&self, i: usize, dz: f32) -> [f32; 4] {
        let [a, b] = self.cut(i, dz);
        std::array::from_fn(|k| a[k] + b[k])
    }

    pub fn excavate(&mut self, i: usize, dz: f32) -> [f32; 4] {
        if dz <= 0.0 { return [0.0; 4]; }
        let [a, b] = self.cut(i, dz);
        let out = std::array::from_fn(|k| {
            self.active[k][i] -= a[k];
            self.sub[k][i] -= b[k];
            a[k] + b[k]
        });
        self.replenish_active(i);
        self.recompute_z(i);
        out
    }

    #[inline]
    pub fn column_props(&self, i: usize) -> (f32, f32, f32, f32) {
        let tot = self.total_soil(i);
        let act = self.active_thickness(i);
        let k_surf = if act <= 1.0e-6 {
            1.0e-8
        } else {
            let inv_act = 1.0 / act;
            let mut inv_k = 0.0f32;
            for k in 0..4 {
                inv_k += (self.active[k][i] * inv_act) / PROPS[k].k_sat;
            }
            (1.0 / inv_k).max(1.0e-8)
        };
        if tot <= 1.0e-6 {
            return (0.05, 1.0e-8, 0.05, k_surf);
        }
        let inv_tot = 1.0 / tot;
        let (mut sy, mut k_sum, mut por) = (0.0f32, 0.0f32, 0.0f32);
        for k in 0..4 {
            let t = self.active[k][i] + self.sub[k][i];
            let p = PROPS[k];
            sy += t * p.specific_yield;
            k_sum += t * p.k_sat;
            por += t * p.porosity;
        }
        (
            (sy * inv_tot).clamp(0.03, 0.35),
            (k_sum * inv_tot).max(1.0e-8),
            (por * inv_tot).clamp(0.05, 0.55),
            k_surf,
        )
    }

    #[inline]
    pub fn surface_k_sat(&self, i: usize) -> f32 {
        let act = self.active_thickness(i);
        if act <= 1.0e-6 {
            return 1.0e-8;
        }
        let mut inv_k = 0.0f32;
        for k in 0..4 {
            let w = self.active[k][i] / act;
            inv_k += w / PROPS[k].k_sat;
        }
        (1.0 / inv_k).max(1.0e-8)
    }

    #[inline]
    pub fn column_k_sat(&self, i: usize) -> f32 {
        let tot = self.total_soil(i);
        if tot <= 1.0e-6 {
            return 1.0e-8;
        }
        let mut k_sum = 0.0f32;
        for k in 0..4 {
            let t = self.active[k][i] + self.sub[k][i];
            k_sum += t * PROPS[k].k_sat;
        }
        (k_sum / tot).max(1.0e-8)
    }

    #[inline]
    pub fn column_specific_yield(&self, i: usize) -> f32 {
        let tot = self.total_soil(i);
        if tot <= 1.0e-6 {
            return 0.05;
        }
        let mut sy = 0.0f32;
        for k in 0..4 {
            let t = self.active[k][i] + self.sub[k][i];
            sy += t * PROPS[k].specific_yield;
        }
        (sy / tot).clamp(0.03, 0.35)
    }

    #[inline]
    pub fn column_porosity(&self, i: usize) -> f32 {
        let tot = self.total_soil(i);
        if tot <= 1.0e-6 {
            return 0.05;
        }
        let mut p = 0.0f32;
        for k in 0..4 {
            let t = self.active[k][i] + self.sub[k][i];
            p += t * PROPS[k].porosity;
        }
        (p / tot).clamp(0.05, 0.55)
    }

    #[inline]
    pub fn bed_manning(&self, i: usize) -> f32 {
        let act = self.active_thickness(i);
        if act <= 1.0e-6 {
            return BEDROCK_MANNING;
        }
        let mut n = 0.0f32;
        for k in 0..4 {
            n += self.active[k][i] * PROPS[k].manning_n;
        }
        n / act
    }

    #[inline]
    pub fn surface_repose(&self, i: usize, wet: bool) -> f32 {
        let act = self.active_thickness(i);
        if act <= 1.0e-6 {
            return 4.0;
        }
        let mut r = 0.0f32;
        for k in 0..4 {
            let p = if wet { PROPS[k].repose_wet } else { PROPS[k].repose_dry };
            r += self.active[k][i] * p;
        }
        r / act
    }

    #[inline]
    pub fn surface_fertility(&self, i: usize) -> f32 {
        let act = self.active_thickness(i);
        if act <= 1.0e-6 {
            return 0.0;
        }
        let mut f = 0.0f32;
        for k in 0..4 {
            f += self.active[k][i] * PROPS[k].fertility;
        }
        (f / act).clamp(0.0, 1.0)
    }

    pub fn total_material_volumes(&self, cell_area: f64) -> [f64; 4] {
        let mut out = [0.0f64; 4];
        let n = self.z.len();
        for k in 0..4 {
            let mut s = 0.0f64;
            for i in 0..n {
                s += (self.active[k][i] as f64) + (self.sub[k][i] as f64);
            }
            out[k] = s * cell_area;
        }
        out
    }
}
