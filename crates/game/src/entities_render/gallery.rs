use super::scene::Pose;
use super::{models, BeaverSprite};
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct GalleryBeaver(Vec3, bool);

#[derive(Component, Clone, Copy, PartialEq)]
pub(super) enum GalleryLoop {
    Fall,
    Slap,
    Dive,
}

const POSES: [Pose; 10] = [Pose::Idle, Pose::Walk, Pose::Carry, Pose::Gnaw, Pose::Work, Pose::Dig, Pose::Forage, Pose::Climb, Pose::Rest, Pose::Swim];

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_gallery(
    mut commands: Commands,
    sim: Res<crate::state::Sim>,
    season: Res<crate::terrain_render::Season>,
    models: Option<Res<super::Models>>,
    wolf_meshes: Option<Res<super::wolf::WolfMeshes>>,
    wild_meshes: Option<Res<super::wildlife::WildMeshes>>,
    raft_landing_meshes: Option<Res<super::raft_landing::RaftLandingMeshes>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut orbit: ResMut<crate::camera::OrbitCamera>,
    mut done: Local<bool>,
) {
    let Some(m) = models else { return };
    let Ok(spec) = std::env::var("BC_GALLERY") else { return };
    let s = &sim.0;
    if *done || s.height.width() < 80 {
        return;
    }
    *done = true;
    let (w, h) = (s.height.width(), s.height.height());
    let mut best = (f32::MAX, (w / 2, h / 2));
    for y in (20..h - 50).step_by(3) {
        for x in (20..w - 50).step_by(3) {
            let (mut lo, mut hi, mut wet) = (f32::MAX, f32::MIN, false);
            for dy in 0..26 {
                for dx in 0..40 {
                    let v = s.height.get(x + dx, y + dy).copied().unwrap_or(0.0);
                    lo = lo.min(v);
                    hi = hi.max(v);
                    wet |= s.water.depth.get(x + dx, y + dy).is_some_and(|d| *d > 0.001);
                }
            }
            if !wet && hi - lo < best.0 {
                best = (hi - lo, (x + 20, y + 13));
            }
        }
    }
    let (cx, cz) = crate::terrain_render::world_pos(s, best.1 .0 as i32, best.1 .1 as i32);
    let ground = |x: f32, z: f32| crate::flow::height_at_world(&s.height, x, z);
    let cam: Vec<f32> = spec.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    orbit.target = Vec3::new(cx + cam.get(4).copied().unwrap_or(0.0), ground(cx, cz), cz + cam.get(3).copied().unwrap_or(0.0));
    orbit.distance = cam.first().copied().unwrap_or(20.0);
    orbit.yaw = cam.get(1).copied().unwrap_or(0.0);
    orbit.pitch = cam.get(2).copied().unwrap_or(0.75);
    let what = std::env::var("BC_GALLERY_WHAT").unwrap_or_else(|_| "all".into());
    let white = m.white.clone();
    if what == "all" || what == "build" {
        let stages: Vec<u8> = (0..=models::STAGES).chain([models::DRY_STAGE]).collect();
        for (row, kind) in sim::buildings::BuildingKind::all().filter(|k| !k.is_waterworks() && !k.is_field()).enumerate() {
            for (i, &stage) in stages.iter().enumerate() {
                let (x, z) = (cx + (i as f32 - stages.len() as f32 / 2.0) * 4.0, cz - 3.0 - row as f32 * 4.5);
                let base = (0..9).map(|k| ground(x + (k % 3) as f32 - 1.0, z + (k / 3) as f32 - 1.0)).fold(f32::MIN, f32::max);
                let look_bits = models::season_band(season.phase) | 8 | 32;
                let mesh = meshes.add(models::struct_mesh(kind, stage, look_bits, false));
                commands.spawn((Mesh3d(mesh), MeshMaterial3d(white.clone()), Transform::from_xyz(x, base, z).with_scale(Vec3::splat(super::sim_sync::BUILDING_SIZE))));
            }
        }
        use super::structures::{dam_cell_mesh, DamStage};
        let sb = models::season_band(season.phase);
        for (k, st) in [DamStage::Staked, DamStage::Rising, DamStage::Done].into_iter().enumerate() {
            for i in 0..4u8 {
                let (x, z) = (cx - 8.0 + k as f32 * 6.0 + i as f32, cz - 40.0);
                let mesh = meshes.add(dam_cell_mesh(4 + (i % 2) * 2, 1.35, i as u32, st, false, sb, false));
                commands.spawn((Mesh3d(mesh), MeshMaterial3d(white.clone()), Transform::from_xyz(x, ground(x, z), z)));
            }
        }
        for (i, steps) in [1u8, 2, 4, 4, 6, 8, 8, 12].into_iter().enumerate() {
            let (x, z) = (cx - 4.0 + i as f32, cz - 46.0);
            let mesh = meshes.add(dam_cell_mesh(steps, 1.35, i as u32 % 3, DamStage::Done, true, sb, false));
            commands.spawn((Mesh3d(mesh), MeshMaterial3d(white.clone()), Transform::from_xyz(x, ground(x, z), z).with_rotation(Quat::from_rotation_y(std::f32::consts::PI))));
        }
    }
    if what == "trees" {
        let tree = super::sim_sync::TREE_SCALE;
        for (row, phase) in [0.125f32, 0.375, 0.6, 0.875].into_iter().enumerate() {
            for (i, sp) in sim::trees::Tree::all().enumerate() {
                let (x, z) = (cx + (i as f32 - 3.5) * 9.0, cz - row as f32 * 11.0);
                let mesh = m.tree(sp, models::Season::at(phase), 0);
                commands.spawn((Mesh3d(mesh), MeshMaterial3d(m.tree_tints[0].clone()), Transform::from_xyz(x, ground(x, z) - 0.05, z).with_scale(Vec3::splat(tree))));
            }
        }
    }
    if what == "res" {
        let place = |commands: &mut Commands, mesh: Handle<Mesh>, mat: &Handle<StandardMaterial>, x: f32, z: f32, s: f32| {
            commands.spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone()), Transform::from_xyz(x, ground(x, z), z).with_scale(Vec3::splat(s))));
        };
        for (row, phase) in [0.125f32, 0.4, 0.62, 0.875].into_iter().enumerate() {
            for (i, p) in sim::plants::Plant::all().enumerate() {
                let (x, z) = (cx + (i as f32 - 5.0) * 1.3, cz - row as f32 * 1.6);
                place(&mut commands, m.plant(p, models::Season::at(phase)), &white, x, z, 1.0);
            }
        }
        for (i, b) in m.boulders.iter().enumerate() {
            place(&mut commands, b.clone(), &white, cx + (i as f32 - 3.5) * 1.8, cz - 8.5, 1.0 + 0.1 * (i % 3) as f32);
        }
        for q in 0..4 {
            place(&mut commands, m.pebble_heaps[q].clone(), &white, cx - 6.0 + q as f32 * 1.4, cz - 11.0, 1.0);
            place(&mut commands, m.gravel_bars[q].clone(), &white, cx + 1.0 + q as f32 * 1.4, cz - 11.0, 1.0);
        }
        place(&mut commands, m.mud_heaps[0].clone(), &m.damp, cx - 2.0, cz - 13.0, 1.0);
        place(&mut commands, m.river_mud.clone(), &m.wet, cx + 1.0, cz - 13.0, 1.0);
    }
    if let (true, Some(hm)) = (what == "raft_landing", raft_landing_meshes.as_deref()) {
        super::raft_landing::spawn_gallery(&mut commands, hm, &m, Vec3::new(cx, 0.0, cz), ground);
    }
    if let (true, Some(wm)) = (what == "wild", wild_meshes.as_deref()) {
        super::wildlife::spawn_gallery(&mut commands, wm, &m, Vec3::new(cx, 0.0, cz), ground);
    }
    if let (true, Some(wm)) = (what == "wolf", wolf_meshes.as_deref()) {
        super::wolf::spawn_gallery_wolves(&mut commands, wm, &m, Vec3::new(cx, 0.0, cz), ground);
    }
    if what == "life" {
        use super::Look;
        let yaw = std::env::var("BC_GALLERY_YAW").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0f32);
        let only: Option<u64> = std::env::var("BC_GALLERY_POSE").ok().and_then(|v| v.parse().ok());
        let entry = |id: u64| if id >= 140 { id - 140 + 9 } else if id >= 120 { 7 + (id - 120) / 2 } else { id - 100 };
        let mut put = |id: u64, pose: Pose, look: Look, x: f32, z: f32, yaw: f32, paces: bool, lp: Option<GalleryLoop>| {
            let (x, z) = match only {
                Some(o) if o != entry(id) => return,
                Some(_) => (cx + if (120..140).contains(&id) { if id % 2 == 0 { -0.62 } else { 0.62 } } else { 0.0 }, cz),
                None => (x, z),
            };
            let base = Vec3::new(x, ground(x, z), z);
            let mut e = commands.spawn((
                BeaverSprite { id, pose, load: None, yaw, slope: Vec2::ZERO, wet: pose == Pose::Swim, kit: 0.0, look, features: Default::default() },
                GalleryBeaver(base, paces),
                Transform::from_translation(base).with_scale(Vec3::splat(super::sim_sync::BEAVER_SIZE)),
                Visibility::Inherited,
            ));
            if let Some(l) = lp {
                e.insert(l);
            }
        };
        let d = Look::default();
        let step = 1.6;
        let row = [
            (Pose::Run, d, true, None),
            (Pose::Handle, d, false, None),
            (Pose::Mend, d, false, None),
            (Pose::Watch, d, false, None),
            (Pose::Caught, d, false, None),
            (Pose::Dead, Look { dead: Some((0.0, false)), ..d }, false, Some(GalleryLoop::Fall)),
            (Pose::Dead, Look { dead: Some((0.0, true)), ..d }, false, Some(GalleryLoop::Fall)),
        ];
        for (i, (pose, look, paces, lp)) in row.into_iter().enumerate() {
            put(100 + i as u64, pose, look, cx + (i as f32 - 3.0) * step, cz + 1.5, yaw, paces, lp);
        }
        for (k, pose) in [Pose::Court, Pose::Groom].into_iter().enumerate() {
            let x = cx + (k as f32 * 2.0 - 1.0) * 2.4;
            let z = cz - 1.5;
            put(120 + 2 * k as u64, pose, d, x - 0.62, z, std::f32::consts::FRAC_PI_2, false, None);
            put(121 + 2 * k as u64, pose, d, x + 0.62, z, -std::f32::consts::FRAC_PI_2, false, None);
        }
        let looks = [
            (Pose::Walk, Look { thin: 1.0, ..d }, true, None),
            (Pose::Idle, Look { cold: 1.0, ..d }, false, None),
            (Pose::Walk, Look { hurt: 1.0, ..d }, true, None),
            (Pose::Idle, Look { tired: 1.0, ..d }, false, None),
            (Pose::Idle, Look { old: 1.0, ..d }, false, None),
            (Pose::Walk, Look { sad: 1.0, ..d }, true, None),
            (Pose::Idle, Look { belly: 1.0, ..d }, false, None),
            (Pose::Idle, d, false, Some(GalleryLoop::Slap)),
            (Pose::Idle, d, false, Some(GalleryLoop::Dive)),
        ];
        for (i, (pose, look, paces, lp)) in looks.into_iter().enumerate() {
            put(140 + i as u64, pose, look, cx + (i as f32 - 4.0) * step, cz + 4.5, yaw, paces, lp);
        }
    }
    if what == "all" || what == "beaver" {
        let only: Option<usize> = std::env::var("BC_GALLERY_POSE").ok().and_then(|v| v.parse().ok());
        let yaw = std::env::var("BC_GALLERY_YAW").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let mut spawn = |id: u64, pose: Pose, load: Option<sim::buildings::Good>, x: f32, z: f32, size: f32| {
            let base = Vec3::new(x, ground(x, z), z);
            let paces = matches!(pose, Pose::Walk | Pose::Carry | Pose::Climb | Pose::Swim);
            commands.spawn((
                BeaverSprite { id, pose, load: load.map(|g| (g, sim::agents::load_size(g))), yaw, slope: Vec2::ZERO, wet: pose == Pose::Swim, kit: ((1.0 - size) / 0.45).clamp(0.0, 1.0), look: Default::default(), features: Default::default() },
                GalleryBeaver(base, paces),
                Transform::from_translation(base).with_scale(Vec3::splat(super::sim_sync::BEAVER_SIZE * size)),
                Visibility::Inherited,
            ));
        };
        for (i, pose) in POSES.into_iter().enumerate() {
            if only.is_some_and(|o| o != i) {
                continue;
            }
            let x = if only.is_some() { cx } else { cx + (i as f32 - POSES.len() as f32 / 2.0) * 1.4 };
            let good = std::env::var("BC_GALLERY_LOAD").ok().and_then(|v| v.parse::<usize>().ok()).and_then(|i| sim::buildings::Good::all().nth(i));
            let load = if pose == Pose::Carry { Some(good.unwrap_or(sim::dams::material())) } else { good };
            spawn(i as u64 + 1, pose, load, x, cz + 1.5, 1.0);
        }
        if only.is_none() {
            for (i, g) in sim::buildings::Good::all().enumerate() {
                spawn(20 + i as u64, Pose::Carry, Some(g), cx + (i as f32 - 1.0) * 1.6, cz + 4.0, 1.0);
            }
            for (i, age) in [sim::colony::KIT_DAYS * 0.5, (sim::colony::KIT_DAYS + sim::colony::ADULT_DAYS) * 0.5, sim::colony::ADULT_DAYS].into_iter().enumerate() {
                spawn(30 + i as u64, Pose::Idle, None, cx + 4.0 + i as f32 * 1.4, cz + 4.0, super::age_scale_days(age));
            }
        }
    }
}

pub(super) fn shuffle_gallery(clock: Res<super::RenderClock>, mut q: Query<(&mut Transform, &GalleryBeaver, &mut BeaverSprite, Option<&GalleryLoop>)>) {
    let speed: f32 = std::env::var("BC_GALLERY_SPEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let t = clock.0;
    for (mut tr, g, mut s, lp) in &mut q {
        match lp {
            Some(GalleryLoop::Fall) => s.look.dead = s.look.dead.map(|(_, c)| (t - t.rem_euclid(3.0), c)),
            Some(GalleryLoop::Slap) => s.look.slap = t - t.rem_euclid(1.5),
            Some(GalleryLoop::Dive) => {
                let k = t.rem_euclid(3.0);
                s.look.sink = (k / 0.7).min(1.0) * (1.0 - ((k - 1.5) / 0.7).clamp(0.0, 1.0));
            }
            None => {}
        }
        if !g.1 {
            continue;
        }
        let pace = if s.pose == Pose::Run { 3.2 } else { 1.0 };
        let fwd = Vec3::new(s.yaw.sin(), 0.0, s.yaw.cos());
        tr.translation = g.0 + fwd * (t * speed * pace).rem_euclid(2.0 * pace);
    }
}

pub(super) fn show_welcome(flow: Option<ResMut<crate::flow::Flow>>, mut done: Local<bool>) {
    if *done || std::env::var_os("BC_WELCOME").is_none() {
        return;
    }
    if let Some(mut flow) = flow {
        flow.welcome = true;
        *done = true;
    }
}

pub(super) fn select_home(sim: Res<crate::state::Sim>, sel: Option<ResMut<crate::flow::Selection>>, hud: Option<ResMut<crate::hud::HudState>>) {
    if std::env::var_os("BC_SELECT_HOME").is_none() {
        return;
    }
    let nth = std::env::var("BC_SELECT_HOME").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1) - 1;
    let (Some(mut sel), Some(l)) = (sel, sim.0.buildings.buildings.iter().filter(|b| b.is_home_ready()).nth(nth)) else { return };
    if let Some(mut hud) = hud.filter(|h| std::env::var_os("BC_DETAILS").is_some() && h.detail() != Some(crate::hud::Detail::Lodge(l.id))) {
        hud.overlay = Some(crate::hud::Overlay::Ledger(crate::hud::LedgerView::lodge(l.id)));
    }
    let want = crate::flow::Selection::Site(l.id);
    if *sel != want {
        *sel = want;
    }
}

pub(super) fn select_debug(sim: Res<crate::state::Sim>, sel: Option<ResMut<crate::flow::Selection>>, mut hud: Option<ResMut<crate::hud::HudState>>) {
    if let (Some(page), Some(h)) = (std::env::var("BC_LEDGER").ok(), hud.as_mut()) {
        use crate::hud::{ColonyTab, LedgerTab, LedgerView, Overlay, WorksTab};
        let want = match page.as_str() {
            "colony_work" => Some(Overlay::Colony(ColonyTab::Work)),
            "colony_ponds" => Some(Overlay::Colony(ColonyTab::Ponds)),
            "colony_families" => Some(Overlay::Colony(ColonyTab::Families)),
            "colony_pairing" => Some(Overlay::Colony(ColonyTab::Pairing)),
            _ => {
                let (tab, wt) = match page.as_str() {
                    "ponds" => (LedgerTab::Ponds, None),
                    "beavers" => (LedgerTab::Beavers, None),
                    "families" | "lodges" => (LedgerTab::Lodges, None),
                    "run" => (LedgerTab::Run, None),
                    "dams" => (LedgerTab::Works, Some(WorksTab::Dams)),
                    "canals" => (LedgerTab::Works, Some(WorksTab::Canals)),
                    "buildings" => (LedgerTab::Works, Some(WorksTab::Buildings)),
                    "upkeep" => (LedgerTab::Works, Some(WorksTab::Upkeep)),
                    "stores" => (LedgerTab::Stores, None),
                    _ => (LedgerTab::Charts, None),
                };
                if let Some(wt) = wt { h.works_tab = wt; }
                Some(Overlay::Ledger(LedgerView::tab(tab)))
            }
        };
        if h.overlay != want {
            h.overlay = want;
        }
    }
    let Some(mut sel) = sel else { return };
    let s = &sim.0;
    if let Some(id) = std::env::var("BC_SELECT_BUILDING").ok().and_then(|v| v.parse::<u64>().ok()) {
        let bid = sim::buildings::BuildingId(id);
        if let Some(h) = hud.as_mut().filter(|h| std::env::var_os("BC_DETAILS").is_some() && h.detail() != Some(crate::hud::Detail::Works(bid))) {
            h.overlay = Some(crate::hud::Overlay::Ledger(crate::hud::LedgerView::works(bid)));
        }
        let want = crate::flow::Selection::Site(bid);
        if *sel != want {
            *sel = want;
        }
        return;
    }
    let pick = std::env::var("BC_SELECT_BEAVER").ok();
    let out = |b: &&sim::colony::Beaver, f: &dyn Fn(&sim::agents::Agent) -> bool| s.agents.get(b.id).is_some_and(|a| !a.inside && f(a));
    let want = if let Some(p) = pick.as_deref().filter(|p| matches!(*p, "out" | "load" | "swim")) {
        s.colony.beavers.iter().find(|b| match p {
            "load" => out(b, &|a| a.load.is_some()),
            "swim" => out(b, &|a| a.gait == sim::nav::Gait::Swim),
            _ => out(b, &|_| true),
        }).map(|b| crate::flow::Selection::Beaver(b.id))
    } else if pick.is_some() {
        s.colony.beavers.iter().find(|b| b.can_work() && sim::jobs::is_busy(s, b.id)).map(|b| crate::flow::Selection::Beaver(b.id))
    } else if std::env::var_os("BC_SELECT_LOOKOUT").is_some() {
        s.buildings.buildings.iter().find(|b| b.kind.watches()).map(|b| crate::flow::Selection::Site(b.id))
    } else {
        None
    };
    if let Some(w) = want {
        if let Some(mut hud) = hud {
            if *sel != w || (matches!(w, crate::flow::Selection::Beaver(id) if hud.selected != [id])) {
                hud.select(&mut sel, w);
            }
            if let crate::flow::Selection::Beaver(id) = w {
                if std::env::var_os("BC_DETAILS").is_some() && hud.detail() != Some(crate::hud::Detail::Beaver(id)) {
                    hud.overlay = Some(crate::hud::Overlay::Ledger(crate::hud::LedgerView::beaver(id)));
                }
            }
        } else if *sel != w {
            *sel = w;
        }
    }
}
