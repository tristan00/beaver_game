use env::{BorderCondition, EnvConfig, EnvWorld, FaceControl, FaceDir, Material, Strata};
use std::time::Instant;

fn barrier(crest_z: f32) -> FaceControl {
    FaceControl { crest_z, ..FaceControl::open(1.0) }
}

fn dry_cfg() -> EnvConfig {
    EnvConfig {
        cell_m: 1.0,
        enable_weather: false,
        enable_groundwater: false,
        enable_erosion: false,
        threads: 1,
        ..Default::default()
    }
}

fn step_full(e: &mut EnvWorld, duration: f64, step_s: f64) {
    let mut elapsed = 0.0;
    while duration - elapsed > 1.0e-9 {
        let dt = step_s.min(duration - elapsed);
        let m = e.step(dt);
        assert!(m.advanced_s > 0.0 && m.advanced_s <= dt + 1.0e-9, "invalid advanced_s={} for dt={dt}", m.advanced_s);
        elapsed += m.advanced_s;
    }
}

fn reference_1x1_step(
    w: usize,
    ht: usize,
    z: &[f64],
    h: &mut [f64],
    fx: &[FaceControl],
    fy: &[FaceControl],
    borders: [&[BorderCondition]; 4],
    n_manning: f64,
    duration: f64,
    dt: f64,
) -> (f64, f64) {
    let n = w * ht;
    let xm = w - 1;
    let ym = ht - 1;
    let g_sqrt = 9.81_f64.sqrt();
    let weir_cd = 0.544_f64;
    let mut qx = vec![0.0f64; xm * ht];
    let mut qy = vec![0.0f64; w * ym];
    let mut tot_in = 0.0f64;
    let mut tot_out = 0.0f64;
    let steps = (duration / dt).round() as usize;
    let step_dt = duration / steps.max(1) as f64;
    let face_q = |za: f64, ha: f64, zb: f64, hb: f64, fc: FaceControl| -> f64 {
        let ea = za + ha;
        let eb = zb + hb;
        let diff = ea - eb;
        if diff.abs() <= 1.0e-12 || (ha <= 1.0e-9 && hb <= 1.0e-9) {
            return 0.0;
        }
        let sgn = diff.signum();
        let (zu, hu, eu, ed) = if diff >= 0.0 { (za, ha, ea, eb) } else { (zb, hb, eb, ea) };
        let s = diff.abs();
        let bed = za.max(zb);
        let crest = fc.crest_z as f64;
        let ap = fc.aperture as f64;
        let mut q = 0.0;
        if !fc.is_default() {
            if fc.opening_h > 0.0 && ap > 0.0 && (fc.sill_z as f64) < crest {
                let sill = (fc.sill_z as f64).max(bed);
                let open_h = (eu - sill).max(0.0).min(fc.opening_h as f64).min((crest - sill).max(0.0));
                if open_h > 1.0e-9 {
                    let mid = sill + 0.5 * open_h;
                    let dh = if ed >= mid { s } else { (eu - mid).max(0.0) };
                    q += 0.62 * ap * (2.0_f64 * 9.81).sqrt() * open_h * (dh / (dh + 1.0e-4).sqrt());
                }
            }
            if fc.seepage_k > 0.0 && crest > bed {
                let hw = (eu.min(crest) - bed).max(0.0);
                q += (fc.seepage_k as f64 / (fc.barrier_thickness as f64).max(0.1)) * hw * s;
            }
        }
        let zf = bed.max(crest);
        let hc = (zu + hu - zf).max(0.0);
        if ap > 0.0 && hc > 1.0e-9 {
            let q_man = (ap / n_manning) * hc.powf(5.0 / 3.0) * (s / (s + 1.0e-4).sqrt());
            let cap_k = if crest > bed { weir_cd } else { 1.25 };
            let q_cap = cap_k * ap * g_sqrt * hc * hc.sqrt();
            q += q_man / (1.0 + (q_man / q_cap.max(1.0e-18)).powi(2)).sqrt();
        }
        sgn * q
    };
    let border_q = |bc: BorderCondition, zi: f64, hi: f64| -> f64 {
        match bc {
            BorderCondition::Closed => 0.0,
            BorderCondition::Inflow(q) => -(q as f64),
            BorderCondition::Open => {
                if hi <= 1.0e-9 { 0.0 } else { weir_cd * g_sqrt * hi * hi.sqrt() }
            }
            BorderCondition::FixedStage(st) => {
                let stage = st as f64;
                if stage <= zi {
                    if hi <= 1.0e-9 { 0.0 } else { weir_cd * g_sqrt * hi * hi.sqrt() }
                } else {
                    let hb = hi.max((stage - zi).max(0.01));
                    let sq = (9.81 * hb).sqrt();
                    let q_raw = sq.min(4.0) * (zi + hi - stage);
                    let q_cap = hb * sq.min(6.0);
                    q_raw.clamp(-q_cap, q_cap)
                }
            }
        }
    };
    let mut out_v = vec![0.0f64; n];
    let mut sc = vec![1.0f64; n];
    let mut bq_w = vec![0.0f64; ht];
    let mut bq_e = vec![0.0f64; ht];
    let mut bq_n = vec![0.0f64; w];
    let mut bq_s = vec![0.0f64; w];
    for _ in 0..steps {
        out_v.fill(0.0);
        for y in 0..ht {
            for x in 0..xm {
                let i = y * w + x;
                let fi = y * xm + x;
                let dv = face_q(z[i], h[i], z[i + 1], h[i + 1], fx[fi]) * step_dt;
                qx[fi] = dv;
                if dv > 0.0 { out_v[i] += dv; } else { out_v[i + 1] -= dv; }
            }
        }
        for y in 0..ym {
            for x in 0..w {
                let i = y * w + x;
                let dv = face_q(z[i], h[i], z[i + w], h[i + w], fy[i]) * step_dt;
                qy[i] = dv;
                if dv > 0.0 { out_v[i] += dv; } else { out_v[i + w] -= dv; }
            }
        }
        for y in 0..ht {
            let iw = y * w;
            let ie = iw + xm;
            bq_w[y] = border_q(borders[0][y], z[iw], h[iw]) * step_dt;
            bq_e[y] = border_q(borders[1][y], z[ie], h[ie]) * step_dt;
            if bq_w[y] > 0.0 { out_v[iw] += bq_w[y]; }
            if bq_e[y] > 0.0 { out_v[ie] += bq_e[y]; }
        }
        for x in 0..w {
            let is = ym * w + x;
            bq_n[x] = border_q(borders[2][x], z[x], h[x]) * step_dt;
            bq_s[x] = border_q(borders[3][x], z[is], h[is]) * step_dt;
            if bq_n[x] > 0.0 { out_v[x] += bq_n[x]; }
            if bq_s[x] > 0.0 { out_v[is] += bq_s[x]; }
        }
        for i in 0..n {
            sc[i] = if out_v[i] > h[i] && out_v[i] > 0.0 { (h[i] / out_v[i]).clamp(0.0, 1.0) } else { 1.0 };
        }
        for y in 0..ht {
            for x in 0..xm {
                let i = y * w + x;
                let dv = qx[y * xm + x];
                let s = if dv > 0.0 { sc[i] } else { sc[i + 1] };
                h[i] -= dv * s;
                h[i + 1] += dv * s;
            }
        }
        for y in 0..ym {
            for x in 0..w {
                let i = y * w + x;
                let dv = qy[i];
                let s = if dv > 0.0 { sc[i] } else { sc[i + w] };
                h[i] -= dv * s;
                h[i + w] += dv * s;
            }
        }
        let apply_b = |h: &mut [f64], i: usize, dv: f64, s: f64, tot_in: &mut f64, tot_out: &mut f64| {
            let d = if dv > 0.0 { dv * s } else { dv };
            h[i] = (h[i] - d).max(0.0);
            if d < 0.0 { *tot_in += -d; } else { *tot_out += d; }
        };
        for y in 0..ht {
            let iw = y * w;
            let ie = iw + xm;
            apply_b(h, iw, bq_w[y], sc[iw], &mut tot_in, &mut tot_out);
            apply_b(h, ie, bq_e[y], sc[ie], &mut tot_in, &mut tot_out);
        }
        for x in 0..w {
            let is = ym * w + x;
            apply_b(h, x, bq_n[x], sc[x], &mut tot_in, &mut tot_out);
            apply_b(h, is, bq_s[x], sc[is], &mut tot_in, &mut tot_out);
        }
    }
    (tot_in, tot_out)
}

#[test]
fn surface_dry_banks_hold_water_at_every_offset() {
    let n = 64usize;
    for &(ridge, h0) in &[(0.08f32, 0.05f32), (0.15, 0.10), (0.25, 0.10), (0.50, 0.25)] {
        for wall in 16..=23 {
            let mut dem = vec![1.0f32; n * n];
            for y in 0..n {
                dem[y * n + wall] = 1.0 + ridge;
            }
            let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
            e.set_all_borders(BorderCondition::Closed);
            for y in 0..n {
                for x in 0..(wall / 2) {
                    e.water.h[y * n + x] = h0;
                }
            }
            e.reset_conservation_baseline();
            step_full(&mut e, 43_800.0, 43_800.0);
            let at_wall = e.water.h[(n / 2) * n + (wall - 1)];
            assert!(at_wall > h0 * 0.25, "ridge={ridge} wall={wall}: water failed to reach bank ({at_wall})");
            let right: f64 = (0..n).flat_map(|y| ((wall + 1)..n).map(move |x| y * n + x)).map(|i| e.water.h[i] as f64).sum();
            let crest = (0..n).map(|y| e.water.h[y * n + wall]).fold(0.0f32, f32::max);
            assert_eq!(right, 0.0, "ridge={ridge} wall={wall} leaked {right} m3");
            assert_eq!(crest, 0.0, "ridge={ridge} wall={wall} wetted crest {crest}");
            assert!(e.conservation_report().water_rel_error < 1.0e-4);
        }
    }
    let mut dem = vec![1.0f32; n * n];
    for y in 0..n {
        dem[y * n + 20] = 1.25;
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    for y in 0..n {
        for x in 0..20 {
            e.water.h[y * n + x] = 0.10;
        }
    }
    e.reset_conservation_baseline();
    step_full(&mut e, 1.0, 0.05);
    let right: f64 = (0..n).flat_map(|y| (21..n).map(move |x| y * n + x)).map(|i| e.water.h[i] as f64).sum();
    assert_eq!(right, 0.0, "short steps leaked {right} m3 across 25 cm bank");
}

#[test]
fn tall_bank_keeps_shallow_floodplain_hollow_dry_until_overtopped() {
    let n = 64usize;
    for offset in [16usize, 18, 20, 22] {
        let mut dem = vec![1.50f32; n * n];
        for y in 8..56 {
            for x in 4..offset {
                dem[y * n + x] = 1.00;
            }
            for x in (offset + 1)..(offset + 5) {
                dem[y * n + x] = 1.40;
            }
        }
        let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
        e.set_all_borders(BorderCondition::Closed);
        for y in 8..56 {
            for x in 4..offset {
                e.water.h[y * n + x] = 0.45;
            }
        }
        e.reset_conservation_baseline();
        step_full(&mut e, 43_800.0, 43_800.0);
        let hollow_below: f64 = (8..56)
            .flat_map(|y| ((offset + 1)..(offset + 5)).map(move |x| y * n + x))
            .map(|i| e.water.h[i] as f64)
            .sum();
        assert_eq!(hollow_below, 0.0, "offset={offset}: water jumped 50 cm bank into 10 cm hollow ({hollow_below} m3)");
        for y in 8..56 {
            for x in 4..offset {
                e.water.h[y * n + x] += 0.25;
            }
        }
        e.reset_conservation_baseline();
        step_full(&mut e, 43_800.0, 43_800.0);
        let hollow_over: f64 = (8..56)
            .flat_map(|y| ((offset + 1)..(offset + 5)).map(move |x| y * n + x))
            .map(|i| e.water.h[i] as f64)
            .sum();
        assert!(hollow_over > 1.0, "offset={offset}: hollow failed to fill after bank overtopped ({hollow_over} m3)");
        assert!(e.conservation_report().water_rel_error < 1.0e-4);
    }
}

fn carve_labyrinth(dem: &mut [f32], w: usize, x0: usize, y0: usize) -> Vec<(usize, usize)> {
    let mut path = Vec::new();
    let legs = 5usize;
    let leg_len = 13usize;
    for leg in 0..legs {
        let y = y0 + leg * 2;
        if leg % 2 == 0 {
            for dx in 0..leg_len {
                path.push((x0 + dx, y));
            }
            if leg + 1 < legs {
                path.push((x0 + leg_len - 1, y + 1));
            }
        } else {
            for dx in (0..leg_len).rev() {
                path.push((x0 + dx, y));
            }
            if leg + 1 < legs {
                path.push((x0, y + 1));
            }
        }
    }
    let len = path.len();
    for (k, &(x, y)) in path.iter().enumerate() {
        dem[y * w + x] = 2.0 + (len - 1 - k) as f32 * 0.004;
    }
    path
}

#[test]
fn serpentine_one_cell_labyrinth_follows_full_path_without_short_circuiting() {
    let n = 64usize;
    let mut dem = vec![3.2f32; n * n];
    let x0 = 18usize;
    let y0 = 18usize;
    let path = carve_labyrinth(&mut dem, n, x0, y0);
    let mut in_path = vec![false; n * n];
    for &(x, y) in &path {
        in_path[y * n + x] = true;
    }
    for x in 0..x0 {
        dem[y0 * n + x] = dem[y0 * n + x0] + (x0 - x) as f32 * 0.004;
        in_path[y0 * n + x] = true;
    }
    let &(ex, ey) = path.last().unwrap();
    for x in (ex + 1)..n {
        dem[ey * n + x] = dem[ey * n + ex] - (x - ex) as f32 * 0.004;
        in_path[ey * n + x] = true;
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    let q_in = 0.04f32;
    e.water.border_west[y0] = BorderCondition::Inflow(q_in);
    e.water.border_east[ey] = BorderCondition::Open;
    e.reset_conservation_baseline();
    step_full(&mut e, 86_400.0, 21_600.0);
    assert!(e.conservation_report().water_rel_error < 1.0e-4);

    for y in (y0 - 1)..=(ey + 1) {
        for x in (x0 - 1)..=(ex + 1) {
            let i = y * n + x;
            if !in_path[i] {
                assert_eq!(e.water.h[i], 0.0, "labyrinth wall cell ({x},{y}) wetted: {}", e.water.h[i]);
            }
        }
    }
    let mut prev_eta = f64::INFINITY;
    for &(x, y) in &path {
        let i = y * n + x;
        assert!(e.water.h[i] > 0.02, "labyrinth cell ({x},{y}) stayed dry: {}", e.water.h[i]);
        let eta = e.strata.z[i] as f64 + e.water.h[i] as f64;
        assert!(eta <= prev_eta + 0.015, "non-monotone stage at ({x},{y}): {eta} > {prev_eta}");
        prev_eta = eta;
    }
    for leg in 0..5 {
        let y = y0 + leg * 2;
        let mid_x = x0 + 6;
        let q = e.water.qx[y * (n - 1) + mid_x];
        let expected = if leg % 2 == 0 { q_in } else { -q_in };
        assert!(
            (q - expected).abs() <= 0.12 * q_in,
            "leg {leg} discharge {q} deviated from {expected}"
        );
    }
}

#[test]
fn parallel_high_and_low_canals_stay_independent() {
    let n = 64usize;
    let mut dem = vec![4.0f32; n * n];
    let y_hi = 20usize;
    let y_lo = 22usize;
    for x in 0..n {
        dem[y_hi * n + x] = 2.6 - x as f32 * 0.002;
        dem[y_lo * n + x] = 1.2 + x as f32 * 0.002;
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    e.water.border_west[y_hi] = BorderCondition::Inflow(0.05);
    e.water.border_east[y_hi] = BorderCondition::Open;
    e.water.border_east[y_lo] = BorderCondition::Inflow(0.02);
    e.water.border_west[y_lo] = BorderCondition::Open;
    e.reset_conservation_baseline();
    step_full(&mut e, 86_400.0, 21_600.0);
    assert!(e.conservation_report().water_rel_error < 1.0e-4);

    for x in 0..n {
        assert_eq!(e.water.h[(y_hi + 1) * n + x], 0.0, "dividing levee wetted at x={x}");
    }
    let q_hi_out = e.water.q_east[y_hi];
    let q_lo_out = e.water.q_west[y_lo];
    assert!((q_hi_out - 0.05).abs() < 0.005, "high canal outflow={q_hi_out}");
    assert!((q_lo_out - 0.02).abs() < 0.003, "low canal outflow={q_lo_out}");
    assert!(e.water.vx[y_hi * n + n / 2] > 0.05, "high canal vx should flow east");
    assert!(e.water.vx[y_lo * n + n / 2] < -0.05, "low canal vx should flow west");
}

#[test]
fn diagonal_dam_impounds_without_corner_leakage() {
    let n = 48usize;
    let mut dem = vec![3.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let d = (x as isize - y as isize).abs();
            if d <= 3 {
                dem[y * n + x] = 1.6 - (x + y) as f32 * 0.003;
            }
        }
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    let wall_sum = 44usize;
    for y in 0..n {
        for x in 0..n {
            if x + y == wall_sum {
                e.shift_bedrock(x, y, 0.9);
                e.water.surface_mod[y * n + x].root_binding = 100.0;
                let sealed = barrier(e.strata.z[y * n + x]);
                e.set_face_control(x, y, FaceDir::East, sealed);
                e.set_face_control(x, y, FaceDir::South, sealed);
            }
        }
    }
    for y in 4..20 {
        for x in 4..20 {
            if (x as isize - y as isize).abs() <= 3 && x + y < wall_sum {
                e.water.h[y * n + x] = 0.25;
            }
        }
    }
    e.reset_conservation_baseline();
    step_full(&mut e, 43_800.0, 43_800.0);
    let down_vol: f64 = (0..n)
        .flat_map(|y| (0..n).map(move |x| (x, y)))
        .filter(|&(x, y)| x + y > wall_sum)
        .map(|(x, y)| e.water.h[y * n + x] as f64)
        .sum();
    let up_vol: f64 = (0..n)
        .flat_map(|y| (0..n).map(move |x| (x, y)))
        .filter(|&(x, y)| x + y < wall_sum)
        .map(|(x, y)| e.water.h[y * n + x] as f64)
        .sum();
    assert!(up_vol > 10.0, "upstream pond lost volume: {up_vol}");
    let h_at_dam = e.water.h[21 * n + 22];
    assert!(h_at_dam > 0.20, "water did not impound against diagonal dam: h={h_at_dam}");
    assert_eq!(down_vol, 0.0, "diagonal dam leaked {down_vol} m3 through corners");
    assert!(e.conservation_report().water_rel_error < 1.0e-4);
}

#[test]
fn shoreline_faces_never_push_discharge_or_velocity_into_dry_banks() {
    let n = 64usize;
    let mut dem = vec![5.0f32; n * n];
    for y in 0..34 {
        for x in 18..=21 {
            dem[y * n + x] = 2.0 + (64 - y) as f32 * 0.002;
        }
    }
    for y in 31..=34 {
        for x in 18..n {
            dem[y * n + x] = 2.0 + (64 - 34) as f32 * 0.002 - (x - 18) as f32 * 0.002;
        }
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    for x in 18..=21 {
        e.water.border_north[x] = BorderCondition::Inflow(0.05);
    }
    for y in 31..=34 {
        e.water.border_east[y] = BorderCondition::Open;
    }
    e.reset_conservation_baseline();
    step_full(&mut e, 86_400.0, 21_600.0);
    assert!(e.conservation_report().water_rel_error < 1.0e-4);
    let q_out: f32 = (31..=34).map(|y| e.water.q_east[y]).sum();
    assert!(q_out > 0.15, "channel did not establish flow: q_out={q_out}");
    assert!(e.water.vy[16 * n + 19] > 0.05, "north leg has no flow");
    assert!(e.water.vx[32 * n + 40] > 0.05, "east leg has no flow");

    let xm = n - 1;
    let z = &e.strata.z;
    let h = &e.water.h;
    for y in 0..n {
        for x in 0..xm {
            let a = y * n + x;
            let b = a + 1;
            let a_wet = h[a] > 1.0e-4;
            let b_wet = h[b] > 1.0e-4;
            if a_wet && !b_wet && z[a] + h[a] <= z[b] {
                assert!(e.water.qx[y * xm + x].abs() <= 1.0e-6, "wet->dry x-face ({x},{y}) has qx={}", e.water.qx[y * xm + x]);
                assert!(e.water.vx[a] <= 1.0e-3, "shoreline cell ({x},{y}) velocity pushes east into dry bank: vx={}", e.water.vx[a]);
            }
            if b_wet && !a_wet && z[b] + h[b] <= z[a] {
                assert!(e.water.qx[y * xm + x].abs() <= 1.0e-6, "dry<-wet x-face ({x},{y}) has qx={}", e.water.qx[y * xm + x]);
                assert!(e.water.vx[b] >= -1.0e-3, "shoreline cell ({},{y}) velocity pushes west into dry bank: vx={}", x + 1, e.water.vx[b]);
            }
        }
    }
    for y in 0..(n - 1) {
        for x in 0..n {
            let a = y * n + x;
            let b = a + n;
            let a_wet = h[a] > 1.0e-4;
            let b_wet = h[b] > 1.0e-4;
            if a_wet && !b_wet && z[a] + h[a] <= z[b] {
                assert!(e.water.qy[a].abs() <= 1.0e-6, "wet->dry y-face ({x},{y}) has qy={}", e.water.qy[a]);
                assert!(e.water.vy[a] <= 1.0e-3, "shoreline cell ({x},{y}) velocity pushes south into dry bank: vy={}", e.water.vy[a]);
            }
            if b_wet && !a_wet && z[b] + h[b] <= z[a] {
                assert!(e.water.qy[a].abs() <= 1.0e-6, "dry<-wet y-face ({x},{y}) has qy={}", e.water.qy[a]);
                assert!(e.water.vy[b] >= -1.0e-3, "shoreline cell ({x},{}) velocity pushes north into dry bank: vy={}", y + 1, e.water.vy[b]);
            }
        }
    }
}

#[test]
fn steady_channel_bend_constriction_and_split_match_continuity() {
    let n = 64usize;
    let mut dem = vec![6.0f32; n * n];
    for y in 0..n {
        let z_y = 2.0 + (n - 1 - y) as f32 * 0.002;
        if y < 22 || y > 40 {
            for x in 29..=31 {
                dem[y * n + x] = z_y;
            }
        } else if y <= 31 {
            dem[y * n + 30] = z_y;
        } else {
            dem[y * n + 26] = z_y;
            dem[y * n + 34] = z_y;
            if y == 32 {
                for x in 26..=34 {
                    dem[y * n + x] = z_y;
                }
            }
            if y == 40 {
                for x in 26..=34 {
                    dem[y * n + x] = z_y;
                }
            }
        }
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    for y in 33..=39 {
        e.water.surface_mod[y * n + 34].extra_manning = 0.08;
    }
    let q_total = 0.09f32;
    for x in 29..=31 {
        e.water.border_north[x] = BorderCondition::Inflow(q_total / 3.0);
        e.water.border_south[x] = BorderCondition::Open;
    }
    e.reset_conservation_baseline();
    step_full(&mut e, 86_400.0, 21_600.0);
    assert!(e.conservation_report().water_rel_error < 1.0e-4);

    let q_row = |y: usize, xs: std::ops::RangeInclusive<usize>| -> f32 {
        xs.map(|x| e.water.qy[y * n + x]).sum()
    };
    let q_top = q_row(10, 29..=31);
    let q_narrow = q_row(26, 30..=30);
    let q_left = q_row(36, 26..=26);
    let q_right = q_row(36, 34..=34);
    let q_bot = q_row(52, 29..=31);
    assert!((q_top - q_total).abs() <= 0.10 * q_total, "top Q={q_top}");
    assert!((q_narrow - q_total).abs() <= 0.10 * q_total, "narrow Q={q_narrow}");
    assert!(((q_left + q_right) - q_total).abs() <= 0.10 * q_total, "split sum={}", q_left + q_right);
    assert!((q_bot - q_total).abs() <= 0.10 * q_total, "bottom Q={q_bot}");
    assert!(q_left > q_right * 1.4, "smoother branch ({q_left}) should carry more than rough branch ({q_right})");
    let v_wide = e.water.vy[10 * n + 30];
    let v_narrow = e.water.vy[26 * n + 30];
    assert!(v_narrow > v_wide * 1.3, "constriction must accelerate flow: wide={v_wide}, narrow={v_narrow}");
}

#[test]
fn stagnant_side_cove_levels_to_river_and_stays_calm() {
    let n = 64usize;
    let mut dem = vec![5.0f32; n * n];
    for y in 0..n {
        let z_y = 2.0 + (n - 1 - y) as f32 * 0.002;
        for x in 20..=22 {
            dem[y * n + x] = z_y;
        }
    }
    let mouth_z = dem[32 * n + 22];
    dem[32 * n + 23] = mouth_z;
    for y in 30..=34 {
        for x in 24..=27 {
            dem[y * n + x] = mouth_z;
        }
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    for x in 20..=22 {
        e.water.border_north[x] = BorderCondition::Inflow(0.06);
        e.water.border_south[x] = BorderCondition::Open;
    }
    e.reset_conservation_baseline();
    step_full(&mut e, 86_400.0, 21_600.0);
    assert!(e.conservation_report().water_rel_error < 1.0e-4);

    let eta_mouth = e.strata.z[32 * n + 22] + e.water.h[32 * n + 22];
    assert!(e.water.h[32 * n + 22] > 0.05, "river stayed too shallow");
    for y in 30..=34 {
        for x in 24..=27 {
            let i = y * n + x;
            let eta = e.strata.z[i] + e.water.h[i];
            assert!((eta - eta_mouth).abs() < 0.03, "cove ({x},{y}) eta={eta} vs mouth={eta_mouth}");
            let sp = e.water.vx[i].hypot(e.water.vy[i]);
            assert!(sp < 0.05, "stagnant cove ({x},{y}) has spurious speed {sp}");
        }
    }
}

#[test]
fn terraced_dam_cascade_and_side_spillway_match_hydraulics() {
    let n = 64usize;
    let mut dem = vec![6.0f32; n * n];
    for y in 0..n {
        let z_y = 5.0 - y as f32 * 0.10;
        for x in 18..=21 {
            dem[y * n + x] = z_y;
        }
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    let q_in = 0.24f32;
    for x in 18..=21 {
        e.water.border_north[x] = BorderCondition::Inflow(q_in / 4.0);
        e.water.border_south[x] = BorderCondition::Open;
    }
    let dam_ys = [16usize, 28, 40];
    let mut crests = Vec::new();
    for &dy in &dam_ys {
        let c = dem[dy * n + 19] + 0.90;
        crests.push(c);
        for x in 18..=21 {
            e.set_face_control(x, dy, FaceDir::South, barrier(c));
        }
    }
    e.reset_conservation_baseline();
    step_full(&mut e, 86_400.0, 21_600.0);
    assert!(e.conservation_report().water_rel_error < 1.0e-4);

    let h_weir = (q_in as f64 / (0.544 * 4.0 * 9.81_f64.sqrt())).powf(2.0 / 3.0);
    for (&dy, &c) in dam_ys.iter().zip(&crests) {
        let eta = e.strata.z[(dy - 1) * n + 19] as f64 + e.water.h[(dy - 1) * n + 19] as f64;
        let expected = c as f64 + h_weir;
        assert!((eta - expected).abs() < 0.05, "dam y={dy}: eta={eta} expected={expected}");
    }
    assert!(e.water.waterfalls.len() >= 3, "expected waterfalls across terraced dams, got {}", e.water.waterfalls.len());

    let mut dem2 = vec![6.0f32; n * n];
    for y in 0..n {
        for x in 18..=21 {
            dem2[y * n + x] = 1.5;
        }
        if y >= 24 && y <= 38 {
            dem2[y * n + 26] = 1.9;
        }
    }
    for x in 22..=26 {
        dem2[24 * n + x] = 1.8;
        dem2[38 * n + x] = 1.4;
    }
    let mut e2 = EnvWorld::from_dem(n, n, &dem2, dry_cfg());
    e2.set_all_borders(BorderCondition::Closed);
    for x in 18..=21 {
        e2.water.border_north[x] = BorderCondition::Inflow(0.015);
        e2.water.border_south[x] = BorderCondition::Open;
        e2.set_face_control(x, 30, FaceDir::South, barrier(2.4));
    }
    e2.reset_conservation_baseline();
    step_full(&mut e2, 86_400.0, 21_600.0);
    let eta_main = e2.strata.z[29 * n + 19] + e2.water.h[29 * n + 19];
    assert!(eta_main > 1.9 && eta_main < 2.35, "pond should spill at 1.9 side notch, got eta={eta_main}");
    let q_main_over: f32 = (18..=21).map(|x| e2.water.qy[30 * n + x].abs()).sum();
    assert!(q_main_over < 1.0e-4, "main 2.4 crest should not overtop: {q_main_over}");
    let q_side = e2.water.qy[31 * n + 26];
    assert!((q_side - 0.06).abs() < 0.01, "side spillway discharge={q_side} expected ~0.06");
}

#[test]
fn lock_chamber_sluice_switches_and_darcy_seepage_behave_within_bounds() {
    let n = 32usize;
    let mut dem = vec![4.0f32; n * n];
    for x in 0..n {
        dem[16 * n + x] = 1.0;
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    e.water.border_west[16] = BorderCondition::FixedStage(1.8);
    e.water.border_east[16] = BorderCondition::FixedStage(1.2);
    let closed = barrier(3.0);
    let open = FaceControl::open(1.0);
    e.set_face_control(14, 16, FaceDir::East, open);
    e.set_face_control(18, 16, FaceDir::East, closed);
    e.reset_conservation_baseline();
    step_full(&mut e, 3_600.0, 600.0);
    let ch_fill = e.water.h[16 * n + 16];
    assert!((ch_fill - 0.8).abs() < 0.03, "lock failed to fill to upstream stage: {ch_fill}");

    e.set_face_control(14, 16, FaceDir::East, closed);
    let held_before = e.water.h[16 * n + 16];
    step_full(&mut e, 3_600.0, 3_600.0);
    assert!((e.water.h[16 * n + 16] - held_before).abs() < 1.0e-4, "closed lock drifted");

    e.set_face_control(18, 16, FaceDir::East, open);
    step_full(&mut e, 3_600.0, 600.0);
    let ch_drain = e.water.h[16 * n + 16];
    assert!((ch_drain - 0.2).abs() < 0.03, "lock failed to drain to downstream stage: {ch_drain}");
    assert!(e.conservation_report().water_rel_error < 1.0e-4);

    let mut drops = Vec::new();
    for ap in [0.25f32, 0.5, 1.0] {
        let mut g = EnvWorld::from_dem(n, n, &dem, dry_cfg());
        g.set_all_borders(BorderCondition::Closed);
        g.water.border_west[16] = BorderCondition::Inflow(0.12);
        g.water.border_east[16] = BorderCondition::Open;
        g.set_face_control(16, 16, FaceDir::East, FaceControl {
            crest_z: 3.0,
            sill_z: 1.0,
            opening_h: 0.30,
            aperture: ap,
            seepage_k: 0.0,
            barrier_thickness: 1.0,
        });
        step_full(&mut g, 7_200.0, 1_800.0);
        drops.push(g.water.h[16 * n + 16] - g.water.h[16 * n + 17]);
    }
    assert!(drops[0] > drops[1] && drops[1] > drops[2], "gate head drops not monotone with aperture: {drops:?}");

    let mut sw = EnvWorld::from_dem(n, n, &vec![2.0f32; n * n], dry_cfg());
    sw.set_all_borders(BorderCondition::Open);
    sw.water.h[16 * n + 16] = 0.5;
    let b = barrier(5.0);
    sw.set_face_control(16, 16, FaceDir::East, b);
    sw.set_face_control(16, 16, FaceDir::South, b);
    step_full(&mut sw, 10.0, 1.0);
    assert_eq!(sw.water.qx[16 * (n - 1) + 16], 0.0, "blocked east face leaked");
    assert_eq!(sw.water.qy[16 * n + 16], 0.0, "blocked south face leaked");

    let mut sp = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    sp.set_all_borders(BorderCondition::Closed);
    sp.water.border_west[16] = BorderCondition::FixedStage(1.6);
    sp.water.border_east[16] = BorderCondition::FixedStage(1.1);
    let k = 0.005f32;
    sp.set_face_control(16, 16, FaceDir::East, FaceControl {
        crest_z: 3.0,
        sill_z: 3.0,
        opening_h: 0.0,
        aperture: 0.0,
        seepage_k: k,
        barrier_thickness: 1.0,
    });
    step_full(&mut sp, 14_400.0, 3_600.0);
    let q_seep = sp.water.qx[16 * (n - 1) + 16];
    let q_darcy = k * 0.6 * 0.5;
    assert!((q_seep - q_darcy).abs() <= 0.20 * q_darcy, "seepage={q_seep} vs darcy={q_darcy}");
}

#[test]
fn isolated_puddles_level_out_and_floating_ice_holds_equilibrium() {
    let n = 64usize;
    for &(sz, ox, oy) in &[(2usize, 24usize, 24usize), (4, 26, 25), (8, 24, 24), (8, 28, 29)] {
        let mut dem = vec![3.0f32; n * n];
        for y in oy..(oy + sz) {
            for x in ox..(ox + sz) {
                dem[y * n + x] = 1.0;
            }
        }
        let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
        e.set_all_borders(BorderCondition::Closed);
        for y in oy..(oy + sz) {
            for x in ox..(ox + sz / 2) {
                e.water.h[y * n + x] = 0.4;
            }
        }
        e.reset_conservation_baseline();
        step_full(&mut e, 43_800.0, 43_800.0);
        let (mut lo, mut hi) = (f32::INFINITY, 0.0f32);
        for y in oy..(oy + sz) {
            for x in ox..(ox + sz) {
                let h = e.water.h[y * n + x];
                lo = lo.min(h);
                hi = hi.max(h);
            }
        }
        assert!((lo - 0.2).abs() < 0.01 && (hi - 0.2).abs() < 0.01, "sz={sz} ({ox},{oy}): lo={lo} hi={hi}");
        assert!(e.conservation_report().water_rel_error < 1.0e-5);
    }

    let mut ice_e = EnvWorld::from_dem(32, 32, &vec![2.0; 32 * 32], dry_cfg());
    ice_e.set_all_borders(BorderCondition::Closed);
    ice_e.water.h.fill(0.5);
    for y in 0..32 {
        for x in 0..16 {
            ice_e.climate.ice_m[y * 32 + x] = 0.3;
            ice_e.water.h[y * 32 + x] -= env::climate::ICE_DENSITY_RATIO * 0.3;
        }
    }
    let init = ice_e.water.h.clone();
    ice_e.reset_conservation_baseline();
    step_full(&mut ice_e, 43_800.0, 43_800.0);
    let max_dh = ice_e.water.h.iter().zip(&init).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(max_dh < 1.0e-4, "floating ice drifted by {max_dh}");
}

#[test]
fn rotation_and_shift_invariance_on_asymmetric_bend_with_dam() {
    let n = 48usize;
    let rot_pt = |x: usize, y: usize, r: usize| -> (usize, usize) {
        match r % 4 {
            0 => (x, y),
            1 => (n - 1 - y, x),
            2 => (n - 1 - x, n - 1 - y),
            _ => (y, n - 1 - x),
        }
    };
    let run = |rot: usize, sx: usize, sy: usize| -> (f64, f64) {
        let mut dem = vec![5.0f32; n * n];
        let mut cells = Vec::new();
        for x in (8 + sx)..=(22 + sx) {
            cells.push((x, 14 + sy));
            cells.push((x, 15 + sy));
        }
        for y in (16 + sy)..=(30 + sy) {
            cells.push((21 + sx, y));
            cells.push((22 + sx, y));
        }
        for &(bx, by) in &cells {
            let (rx, ry) = rot_pt(bx, by, rot);
            dem[ry * n + rx] = 2.0;
        }
        let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
        e.set_all_borders(BorderCondition::Closed);
        for x in 0..8 + sx {
            for y in [14 + sy, 15 + sy] {
                let (rx, ry) = rot_pt(x, y, rot);
                e.strata.bedrock[ry * n + rx] -= 3.0;
                e.strata.recompute_z(ry * n + rx);
            }
        }
        for y in (31 + sy)..n {
            for x in [21 + sx, 22 + sx] {
                let (rx, ry) = rot_pt(x, y, rot);
                e.strata.bedrock[ry * n + rx] -= 3.0;
                e.strata.recompute_z(ry * n + rx);
            }
        }
        let set_b = |e: &mut EnvWorld, x: usize, y: usize, bc: BorderCondition| {
            if x == 0 { e.water.border_west[y] = bc; }
            else if x == n - 1 { e.water.border_east[y] = bc; }
            else if y == 0 { e.water.border_north[x] = bc; }
            else if y == n - 1 { e.water.border_south[x] = bc; }
        };
        for y in [14 + sy, 15 + sy] {
            let (rx, ry) = rot_pt(0, y, rot);
            set_b(&mut e, rx, ry, BorderCondition::Inflow(0.04));
        }
        for x in [21 + sx, 22 + sx] {
            let (rx, ry) = rot_pt(x, n - 1, rot);
            set_b(&mut e, rx, ry, BorderCondition::Open);
        }
        let dam_dir = match rot % 4 {
            0 => FaceDir::South,
            1 => FaceDir::West,
            2 => FaceDir::North,
            _ => FaceDir::East,
        };
        for x in [21 + sx, 22 + sx] {
            let (rx, ry) = rot_pt(x, 24 + sy, rot);
            e.set_face_control(rx, ry, dam_dir, barrier(2.5));
        }
        e.reset_conservation_baseline();
        step_full(&mut e, 43_800.0, 10_950.0);
        let (px, py) = rot_pt(21 + sx, 23 + sy, rot);
        let pond_h = e.water.h[py * n + px] as f64;
        (e.water.total_volume_m3(), pond_h)
    };
    let (v0, h0) = run(0, 0, 0);
    assert!(h0 > 0.5, "pond failed to impound: h0={h0}");
    for &(rot, sx, sy) in &[(1, 0, 0), (2, 0, 0), (3, 0, 0), (0, 3, 5)] {
        let (v, h) = run(rot, sx, sy);
        assert!((h - h0).abs() < 0.04, "rot={rot} shift=({sx},{sy}): h={h} vs h0={h0}");
        assert!((v - v0).abs() <= 0.08 * v0, "rot={rot} shift=({sx},{sy}): v={v} vs v0={v0}");
    }
}

#[test]
fn transient_drainage_wave_and_breach_track_fine_reference_within_bounds() {
    let n = 16usize;
    let z16 = vec![2.0f64; n * n];
    let mut h_ref = vec![0.5f64; n * n];
    let fx16 = vec![FaceControl::open(1.0); (n - 1) * n];
    let fy16 = vec![FaceControl::open(1.0); n * (n - 1)];
    let open16 = vec![BorderCondition::Open; n];
    let nm_default = EnvWorld::from_dem(n, n, &vec![2.0; n * n], dry_cfg()).strata.bed_manning(0) as f64;
    reference_1x1_step(n, n, &z16, &mut h_ref, &fx16, &fy16, [&open16, &open16, &open16, &open16], nm_default, 120.0, 0.05);
    let v_ref_120: f64 = h_ref.iter().sum();

    let run_res = |dur: f64| -> f64 {
        let mut e = EnvWorld::from_dem(n, n, &vec![2.0; n * n], dry_cfg());
        e.set_all_borders(BorderCondition::Open);
        e.water.h.fill(0.5);
        e.reset_conservation_baseline();
        step_full(&mut e, dur, dur);
        assert!(e.conservation_report().water_rel_error < 1.0e-4);
        e.water.total_volume_m3()
    };
    let v60 = run_res(60.0);
    let v60_001 = run_res(60.001);
    assert!((v60 - v60_001).abs() < 0.05, "discontinuity at 60s: {v60} vs {v60_001}");
    let v120 = run_res(120.0);
    assert!((v120 - v_ref_120).abs() <= 0.35 * v_ref_120, "120s drain single={v120} vs 1x1 ref={v_ref_120}");

    let (w, ht) = (32usize, 12usize);
    let mut dem = vec![4.0f32; w * ht];
    for x in 0..w {
        dem[6 * w + x] = 1.0;
    }
    let z_w: Vec<f64> = dem.iter().map(|&v| v as f64).collect();
    let mut h_w = vec![0.0f64; w * ht];
    let fx_w = vec![FaceControl::open(1.0); (w - 1) * ht];
    let fy_w = vec![FaceControl::open(1.0); w * (ht - 1)];
    let mut bw = vec![BorderCondition::Closed; ht];
    let be = vec![BorderCondition::Closed; ht];
    let bn = vec![BorderCondition::Closed; w];
    let bs = vec![BorderCondition::Closed; w];
    bw[6] = BorderCondition::FixedStage(1.4);
    reference_1x1_step(w, ht, &z_w, &mut h_w, &fx_w, &fy_w, [&bw, &be, &bn, &bs], nm_default, 120.0, 0.005);
    let wave_ref: f64 = h_w.iter().sum();

    let mut ew = EnvWorld::from_dem(w, ht, &dem, dry_cfg());
    ew.set_all_borders(BorderCondition::Closed);
    ew.water.border_west[6] = BorderCondition::FixedStage(1.4);
    ew.reset_conservation_baseline();
    step_full(&mut ew, 120.0, 120.0);
    let wave_got = ew.water.total_volume_m3();
    assert!((wave_got - wave_ref).abs() <= 0.25 * wave_ref, "canal wave single={wave_got} vs ref={wave_ref}");
}

#[test]
fn coupled_groundwater_seepage_scales_with_soil_and_distance_without_phantom_ponds() {
    let run_levee = |mat: Material| -> f64 {
        let (w, ht) = (24usize, 12usize);
        let n = w * ht;
        let mut bedrock = vec![0.0f32; n];
        for y in 0..ht {
            bedrock[y * w + 12] = 0.6;
        }
        let mut layers = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
        layers[mat.idx()].fill(1.5);
        let strata = Strata::from_surface_and_layers(w, ht, bedrock, layers);
        let cfg = EnvConfig {
            cell_m: 1.0,
            enable_weather: false,
            enable_groundwater: true,
            enable_erosion: false,
            initial_wt_depth: 0.8,
            threads: 1,
            ..Default::default()
        };
        let mut e = EnvWorld::from_strata(strata, cfg);
        e.set_all_borders(BorderCondition::Closed);
        for y in 0..ht {
            for x in 0..12 {
                e.water.h[y * w + x] = 0.4;
            }
        }
        let right_before: f64 = (0..ht)
            .flat_map(|y| (13..w).map(move |x| y * w + x))
            .map(|i| (e.water.h[i] + e.groundwater.water_m[i] + e.groundwater.vadose_m[i]) as f64)
            .sum();
        e.reset_conservation_baseline();
        step_full(&mut e, 86_400.0 * 2.0, 21_600.0);
        let right_after: f64 = (0..ht)
            .flat_map(|y| (13..w).map(move |x| y * w + x))
            .map(|i| (e.water.h[i] + e.groundwater.water_m[i] + e.groundwater.vadose_m[i]) as f64)
            .sum();
        assert!(e.conservation_report().water_rel_error < 1.0e-4);
        right_after - right_before
    };
    let seep_gravel = run_levee(Material::Gravel);
    let seep_clay = run_levee(Material::Clay);
    assert!(seep_gravel > seep_clay * 5.0 + 0.05, "gravel ({seep_gravel}) should seep much faster than clay ({seep_clay})");

    let n = 48usize;
    let mut bedrock = vec![0.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let i = y * n + x;
            let river = if x >= 10 && x <= 14 { 0.0 } else { 1.0 };
            let hollow = if x >= 24 && x <= 28 && y >= 18 && y <= 26 { -0.35 } else { 0.0 };
            bedrock[i] = 2.0 + river + hollow - y as f32 * 0.002;
        }
    }
    let layers = [
        vec![0.3f32; n * n],
        vec![0.4f32; n * n],
        vec![0.6f32; n * n],
        vec![0.2f32; n * n],
    ];
    let strata = Strata::from_surface_and_layers(n, n, bedrock, layers);
    let cfg = EnvConfig {
        cell_m: 1.0,
        enable_weather: false,
        enable_groundwater: true,
        enable_erosion: false,
        initial_wt_depth: 0.7,
        threads: 1,
        ..Default::default()
    };
    let mut e = EnvWorld::from_strata(strata, cfg);
    e.set_all_borders(BorderCondition::Closed);
    for x in 10..=14 {
        e.water.border_north[x] = BorderCondition::Inflow(0.06);
        e.water.border_south[x] = BorderCondition::Open;
        e.set_face_control(x, 28, FaceDir::South, barrier(e.strata.z[28 * n + x] + 0.75));
    }
    let moist_before = e.groundwater.moisture[22 * n + 15];
    e.reset_conservation_baseline();
    step_full(&mut e, 86_400.0 * 5.0, 43_800.0);
    let moist_after = e.groundwater.moisture[22 * n + 15];
    assert!(moist_after > moist_before + 0.01, "riparian bank should moisten: {moist_before} -> {moist_after}");
    let h_ref = &e.water.h;
    let hollow_max = (18..=26)
        .flat_map(|y| (24..=28).map(move |x| h_ref[y * n + x]))
        .fold(0.0f32, f32::max);
    assert!(hollow_max < 0.01, "dry hollow 10 m away became a phantom pond: max_h={hollow_max}");
    assert!(e.conservation_report().water_rel_error < 1.0e-4);
}

fn run_embedded_village_check(n: usize, days: usize, rain_m_day: f32) -> f64 {
    let mut dem = vec![4.0f32; n * n];
    let cx = n / 2;
    for y in 0..n {
        let z_y = 2.0 + (n - 1 - y) as f32 * 0.002;
        if rain_m_day > 0.0 {
            for x in 0..n {
                let d = (x as isize - cx as isize).unsigned_abs();
                dem[y * n + x] = z_y + 1.0 + d.saturating_sub(2) as f32 * 0.025;
            }
        }
        for x in (cx - 2)..=(cx + 1) {
            dem[y * n + x] = z_y;
        }
    }
    let hy0 = n / 2 - 6;
    let hx0 = cx + 3;
    let river_z = dem[hy0 * n + cx];
    for y in hy0..(hy0 + 8) {
        dem[y * n + (cx + 2)] = river_z + 0.50;
        for x in hx0..(hx0 + 4) {
            dem[y * n + x] = river_z + 0.40;
        }
    }
    let cove_y = n / 2 + 8;
    let cove_z = dem[cove_y * n + (cx + 1)];
    dem[cove_y * n + (cx + 2)] = cove_z;
    for y in (cove_y - 1)..=(cove_y + 2) {
        for x in (cx + 3)..=(cx + 6) {
            dem[y * n + x] = cove_z;
        }
    }
    let lx0 = cx - 22;
    let ly0 = n / 2 - 6;
    let lab_path = carve_labyrinth(&mut dem, n, lx0, ly0);
    for x in 0..lx0 {
        dem[ly0 * n + x] = dem[ly0 * n + lx0] + (lx0 - x) as f32 * 0.004;
    }
    let &(lex, ley) = lab_path.last().unwrap();
    for x in (lex + 1)..(cx - 2) {
        dem[ley * n + x] = dem[ley * n + lex] - (x - lex) as f32 * 0.004;
    }

    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    for x in (cx - 2)..=(cx + 1) {
        e.water.border_north[x] = BorderCondition::Inflow(0.05);
        e.water.border_south[x] = BorderCondition::Open;
        e.set_face_control(x, hy0 + 8, FaceDir::South, barrier(river_z + 0.35));
    }
    e.water.border_west[ly0] = BorderCondition::Inflow(0.03);
    e.reset_conservation_baseline();

    let t0 = Instant::now();
    for _ in 0..days {
        if rain_m_day > 0.0 {
            for y in 0..n {
                for x in 0..n {
                    if x < cx - 30 || x > cx + 30 {
                        e.water.h[y * n + x] += rain_m_day;
                    }
                }
            }
            e.reset_conservation_baseline();
        }
        for _ in 0..2 {
            step_full(&mut e, 43_200.0, 43_200.0);
        }
        assert!(e.conservation_report().water_rel_error < 1.0e-4, "mass err={:?}", e.conservation_report());
    }
    let ms_per_day = t0.elapsed().as_secs_f64() * 1000.0 / days as f64;

    if rain_m_day == 0.0 {
        let h_slice = &e.water.h;
        let hollow_vol: f64 = (hy0..(hy0 + 8))
            .flat_map(|y| (hx0..(hx0 + 4)).map(move |x| h_slice[y * n + x] as f64))
            .sum();
        assert_eq!(hollow_vol, 0.0, "n={n}: dammed river jumped 50 cm bank into hollow ({hollow_vol} m3)");
    }

    let eta_cove_mouth = e.strata.z[cove_y * n + (cx + 1)] + e.water.h[cove_y * n + (cx + 1)];
    for y in (cove_y - 1)..=(cove_y + 2) {
        for x in (cx + 3)..=(cx + 6) {
            let i = y * n + x;
            let eta = e.strata.z[i] + e.water.h[i];
            assert!((eta - eta_cove_mouth).abs() < 0.04, "n={n}: cove ({x},{y}) eta={eta} vs {eta_cove_mouth}");
            let sp = e.water.vx[i].hypot(e.water.vy[i]);
            assert!(sp < 0.06, "n={n}: cove ({x},{y}) speed={sp}");
        }
    }

    let mut prev_eta = f64::INFINITY;
    for &(x, y) in &lab_path {
        let i = y * n + x;
        assert!(e.water.h[i] > 0.015, "n={n}: labyrinth cell ({x},{y}) dry");
        let eta = e.strata.z[i] as f64 + e.water.h[i] as f64;
        assert!(eta <= prev_eta + 0.02, "n={n}: labyrinth non-monotone at ({x},{y})");
        prev_eta = eta;
    }

    let xm = n - 1;
    for y in (hy0 - 2)..(hy0 + 10) {
        let a = y * n + (cx + 1);
        let b = a + 1;
        if e.water.h[a] > 1.0e-4 && e.water.h[b] <= 1.0e-5 && e.strata.z[a] + e.water.h[a] <= e.strata.z[b] {
            assert!(e.water.qx[y * xm + (cx + 1)].abs() <= 1.0e-6, "n={n}: bank face qx leaked into bank");
            assert!(e.water.vx[a] <= 1.0e-3, "n={n}: shoreline vx pushed into bank: {}", e.water.vx[a]);
        }
    }
    ms_per_day
}

#[test]
fn embedded_one_meter_structures_inside_large_grid_hold_bounds() {
    let _ = run_embedded_village_check(96, 1, 0.0);
}

#[test]
fn mid_run_dam_build_and_collapse_on_steady_macro_river() {
    let n = 96usize;
    let mut dem = vec![12.0f32; n * n];
    let x0 = 40usize;
    let x1 = 55usize;
    for y in 0..n {
        let bed = 6.0 - y as f32 * 0.008;
        for x in 0..n {
            if x >= x0 && x <= x1 {
                dem[y * n + x] = bed;
            } else {
                let d = if x < x0 { x0 - x } else { x - x1 } as f32;
                dem[y * n + x] = bed + 1.2 + d * 0.04;
            }
        }
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    let q_cell = 0.08f32;
    let q_in = q_cell as f64 * (x1 - x0 + 1) as f64;
    for x in x0..=x1 {
        e.water.border_north[x] = BorderCondition::Inflow(q_cell);
        e.water.border_south[x] = BorderCondition::Open;
        for y in 0..n {
            e.water.h[y * n + x] = 0.25;
        }
    }
    e.reset_conservation_baseline();

    for _ in 0..4 {
        step_full(&mut e, 43_200.0, 43_200.0);
    }
    let probe_y = 54usize;
    let dam_y = 56usize;
    let h_base = e.water.h[probe_y * n + 48];
    let q_out_base: f64 = (x0..=x1).map(|x| e.water.q_south[x] as f64).sum();
    assert!((q_out_base - q_in).abs() < 0.12 * q_in, "steady q_out={q_out_base} vs q_in={q_in}");

    for _ in 0..2 {
        step_full(&mut e, 43_200.0, 43_200.0);
    }
    let h_calm = e.water.h[probe_y * n + 48];
    assert!((h_calm - h_base).abs() < 0.03, "calm drift: {h_base} -> {h_calm}");

    let crest = dem[dam_y * n + 48] + 0.60;
    for x in x0..=x1 {
        e.set_face_control(x, dam_y, FaceDir::South, barrier(crest));
    }
    for _ in 0..3 {
        step_full(&mut e, 43_200.0, 43_200.0);
    }
    let h_impound = e.water.h[probe_y * n + 48];
    let q_out_impound: f64 = (x0..=x1).map(|x| e.water.q_south[x] as f64).sum();
    assert!(h_impound > h_base + 0.35, "dam failed to impound on steady macro river: base={h_base} impound={h_impound}");
    assert!((q_out_impound - q_in).abs() < 0.15 * q_in, "overtopping q_out={q_out_impound} vs q_in={q_in}");
    assert!(e.conservation_report().water_rel_error < 1.0e-4);

    for x in x0..=x1 {
        e.set_face_control(x, dam_y, FaceDir::South, FaceControl::open(1.0));
    }
    for _ in 0..3 {
        step_full(&mut e, 43_200.0, 43_200.0);
    }
    let h_after = e.water.h[probe_y * n + 48];
    assert!((h_after - h_base).abs() < 0.08, "dam collapse failed to drain back: base={h_base} after={h_after}");
    assert!(e.conservation_report().water_rel_error < 1.0e-4);
}

#[test]
fn hillside_thin_film_rain_drains_into_valley_without_stalling() {
    let n = 80usize;
    let mut dem = vec![10.0f32; n * n];
    for y in 0..n {
        let ch_z = 5.0 - y as f32 * 0.01;
        for x in 0..n {
            if x < 54 {
                dem[y * n + x] = ch_z + 0.4 + (54 - x) as f32 * 0.03;
            } else if x <= 61 {
                dem[y * n + x] = ch_z;
            } else if x <= 63 {
                dem[y * n + x] = ch_z + 1.2;
            } else if x <= 73 && (15..65).contains(&y) {
                dem[y * n + x] = ch_z + 0.1;
            } else {
                dem[y * n + x] = ch_z + 1.2;
            }
        }
    }
    let mut e = EnvWorld::from_dem(n, n, &dem, dry_cfg());
    e.set_all_borders(BorderCondition::Closed);
    for x in 54..=61 {
        e.water.border_south[x] = BorderCondition::Open;
    }
    let mut initial_hill = 0.0f64;
    for y in 10..70 {
        for x in 10..52 {
            e.water.h[y * n + x] = 0.008;
            if x < 42 {
                initial_hill += 0.008;
            }
        }
    }
    e.reset_conservation_baseline();

    for _ in 0..2 {
        step_full(&mut e, 43_200.0, 43_200.0);
    }
    let h_slice = &e.water.h;
    let rem_hill: f64 = (10..70)
        .flat_map(|y| (10..42).map(move |x| h_slice[y * n + x] as f64))
        .sum();
    let drained_frac = 1.0 - rem_hill / initial_hill;
    assert!(drained_frac > 0.85, "hillside rain stalled: drained_frac={drained_frac:.3} rem={rem_hill:.3}/{initial_hill:.3}");
    let hollow_vol: f64 = (15..65)
        .flat_map(|y| (64..=73).map(move |x| h_slice[y * n + x] as f64))
        .sum();
    assert_eq!(hollow_vol, 0.0, "rain runoff crossed levee into dry hollow: {hollow_vol}");
    assert!(e.conservation_report().water_rel_error < 1.0e-4);
}

#[test]
fn macro_river_winter_freeze_up_and_thaw_converges_smoothly() {
    let n = 96usize;
    let mut dem = vec![12.0f32; n * n];
    let x0 = 40usize;
    let x1 = 55usize;
    for y in 0..n {
        let bed = 6.0 - y as f32 * 0.006;
        for x in 0..n {
            if x >= x0 && x <= x1 {
                let edge = (x - x0).min(x1 - x) as f32;
                dem[y * n + x] = bed + if edge < 2.0 { 0.12 * (2.0 - edge) } else { 0.0 };
            } else {
                let d = if x < x0 { x0 - x } else { x - x1 } as f32;
                dem[y * n + x] = bed + 1.0 + d * 0.04;
            }
        }
    }
    let cfg = EnvConfig {
        cell_m: 1.0,
        enable_weather: true,
        enable_groundwater: false,
        enable_erosion: false,
        threads: 1,
        ..Default::default()
    };
    let mut e = EnvWorld::from_dem(n, n, &dem, cfg);
    e.climate.precip_scale = 0.0;
    e.climate.evap_scale = 0.0;
    e.climate.start_day = 15.0;
    e.climate.temp_offset_c = -12.0;
    e.set_all_borders(BorderCondition::Closed);
    for x in x0..=x1 {
        e.water.border_north[x] = BorderCondition::Inflow(0.06);
        e.water.border_south[x] = BorderCondition::Open;
        for y in 0..n {
            e.water.h[y * n + x] = 0.25;
        }
    }
    e.reset_conservation_baseline();

    for _ in 0..10 {
        e.step(43_200.0);
    }
    let ice_peak = e.climate.ice_water_volume_m3(e.cell_area());
    let max_h_freeze = e.water.h.iter().copied().fold(0.0f32, f32::max);
    assert!(ice_peak > 1.0, "expected winter ice growth on macro river, got {ice_peak}");
    assert!(max_h_freeze < 2.5, "winter freeze-up stage spiked: max_h={max_h_freeze}");
    assert!(e.conservation_report().water_rel_error < 1.0e-4, "freeze err={:?}", e.conservation_report());

    e.climate.temp_offset_c = 22.0;
    for _ in 0..8 {
        e.step(43_200.0);
    }
    let ice_after = e.climate.ice_water_volume_m3(e.cell_area());
    assert!(ice_after < ice_peak * 0.5, "spring thaw did not melt ice: {ice_peak} -> {ice_after}");
    assert!(e.conservation_report().water_rel_error < 1.0e-4, "thaw err={:?}", e.conservation_report());
}

#[test]
#[ignore]
fn embedded_one_meter_structures_inside_512_watershed_with_speed_budget() {
    let ms_per_day = run_embedded_village_check(512, 3, 0.0);
    assert!(ms_per_day < 333.3, "512x512 embedded village exceeded 333.3 ms/day (<10s/mo) budget: {ms_per_day:.1} ms/day");
}

#[test]
#[ignore]
fn embedded_one_meter_structures_inside_512_rainstorm_with_speed_budget() {
    let ms_per_day = run_embedded_village_check(512, 4, 0.008);
    assert!(ms_per_day < 333.3, "512x512 rainstorm exceeded 333.3 ms/day (<10s/mo) budget: {ms_per_day:.1} ms/day");
}
