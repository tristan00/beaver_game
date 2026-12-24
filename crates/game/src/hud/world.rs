#![allow(deprecated)]
use super::panels::{stage_icon, status_line};
use super::ui::*;
use super::words::*;
use super::{HudState, MapLens, Tool};
use crate::build_logic;
use crate::camera::MainCamera;
use crate::entities_render::BeaverDrawn;
use crate::flow::{cell_world, height_at, Cell, Selection};
use crate::icons::Icon;
use crate::state::Sim;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use sim::buildings::{BuildingId, Good};
use sim::colony::BeaverId;
use std::collections::{HashSet, VecDeque};

#[derive(Resource, Default, PartialEq)]
pub struct Hover {
    pub point: Option<(Cell, (f32, f32))>,
    pub thing: Selection,
    pub order: Selection,
    pub works_cell: Option<Cell>,
}

impl Hover {
    pub fn cell(&self) -> Option<Cell> { self.point.map(|p| p.0) }
}

const SNAP_M: f32 = 0.9;
const WATER_NAME_SHOW_HEIGHT: f32 = 50.0;
const WATER_NAME_FULL_HEIGHT: f32 = 65.0;
const FOAM: Color = Color::srgb(0.96, 0.98, 0.96);
const WOOD_LINE: Color = Color::srgb(0.95, 0.85, 0.66);

fn cell_y(h: &sim::grid::HeightGrid, c: Cell, y: f32) -> Vec3 { cell_world(h, (c.0 as f32 + 0.5, c.1 as f32 + 0.5)).with_y(y) }
fn cell_at(h: &sim::grid::HeightGrid, c: Cell, lift: f32) -> Vec3 {
    let p = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
    cell_world(h, p).with_y(height_at(h, p.0, p.1) + lift)
}

pub fn works_top(s: &sim::SimState, c: Cell) -> f32 {
    let g = s.height.get(c.0, c.1).copied().unwrap_or(0.0);
    (g + sim::dams::built(s, c)).max(g + s.water.depth.get(c.0, c.1).copied().unwrap_or(0.0)) + 0.12
}

fn works_cell_on_ray(s: &sim::SimState, id: BuildingId, origin: Vec3, dir: Vec3) -> Option<Cell> {
    let cells: Vec<Cell> = if let Some(d) = sim::dams::dam(s, id) {
        d.line().map(|c| c.cell).collect()
    } else {
        sim::canals::canal(s, id)?.cells.iter().map(|c| c.cell).collect()
    };
    cells.into_iter().filter_map(|c| {
        let p = cell_y(&s.height, c, works_top(s, c));
        let t = (p - origin).dot(dir);
        (t > 0.0).then(|| (c, (origin + dir * t).distance(p)))
    }).filter(|x| x.1 < SNAP_M).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
}

pub fn beaver_at(s: &sim::SimState, drawn: Option<&BeaverDrawn>, id: BeaverId) -> Option<(f32, f32)> {
    beaver_world(s, drawn, id).map(|w| crate::flow::world_cell(&s.height, w))
}

pub fn beaver_world(s: &sim::SimState, drawn: Option<&BeaverDrawn>, id: BeaverId) -> Option<Vec3> {
    let ag = s.agents.get(id)?;
    (!ag.inside).then(|| drawn.and_then(|d| d.at(id)).unwrap_or_else(|| crate::entities_render::sim_view::agent_world_pos(s, ag, 0.0)))
}

fn animal_on_ray(s: &sim::SimState, ray: Ray3d, drawn:&crate::entities_render::WildlifeDrawn) -> Option<(u32, f32)> {
    s.wildlife.animals.iter()
        .filter(|a| !crate::fog_render::unexplored(s, (a.pos.0.max(0.0) as usize, a.pos.1.max(0.0) as usize)))
        .filter_map(|a| {
            let size = a.kind.size();
            let at = drawn.0.get(&a.id).copied().unwrap_or_else(||cell_world(&s.height,a.pos)) + Vec3::Y * size * 0.6;
            let t = (at - ray.origin).dot(*ray.direction);
            (t > 0.0 && (ray.origin + *ray.direction * t).distance(at) < (size * 0.7).max(0.5)).then_some((a.id, t))
        }).min_by(|a, b| a.1.total_cmp(&b.1))
}

fn wolf_on_ray(s: &sim::SimState, ray: Ray3d) -> Option<(u32, f32)> {
    s.predators.wolves.iter()
        .filter(|w| !crate::fog_render::unexplored(s, w.cell()))
        .filter_map(|w| {
            let at = cell_world(&s.height, w.pos) + Vec3::Y * 0.55;
            let t = (at - ray.origin).dot(*ray.direction);
            (t > 0.0 && (ray.origin + *ray.direction * t).distance(at) < 0.85).then_some((w.id, t))
        }).min_by(|a, b| a.1.total_cmp(&b.1))
}

pub fn pick(s: &sim::SimState, drawn: Option<&BeaverDrawn>, cell: Cell, p: (f32, f32)) -> Selection {
    let d2 = |a: (f32, f32)| (a.0 - p.0).powi(2) + (a.1 - p.1).powi(2);
    if let Some((id, _)) = s.colony.beavers.iter().filter_map(|b| beaver_at(s, drawn, b.id).map(|q| (b.id, d2(q)))).filter(|x| x.1 < 0.81).min_by(|a, b| a.1.total_cmp(&b.1)) {
        return Selection::Beaver(id);
    }
    if let Some(w) = s.predators.wolves.iter().filter(|w| !crate::fog_render::unexplored(s, w.cell()) && d2(w.pos) < 1.44).min_by(|a, b| d2(a.pos).total_cmp(&d2(b.pos))) { return Selection::Wolf(w.id); }
    if let Some(b) = s.buildings.buildings.iter().find(|b| !b.kind.allows_buildings_inside() && b.cells().any(|c| c == cell)) { return Selection::Site(b.id); }
    if let Some(fid) = s.fields.field_at(cell) { return Selection::Field(fid); }
    if let Some(b) = s.buildings.buildings.iter().find(|b| b.kind.allows_buildings_inside() && b.cells().any(|c| c == cell)) { return Selection::Site(b.id); }
    if let Some(r) = s.resources.at(cell).find(|r| r.amount > 0.0) { return Selection::Tree(r.id); }
    Selection::Cell(cell)
}

pub fn thing_tip(s: &sim::SimState, t: Selection) -> Tip {
    match t {
        Selection::None => Tip::default(),
        Selection::Beaver(id) => {
            let Some(b) = s.colony.beaver(id) else { return Tip::default() };
            let mut tip = Tip::titled(Some((stage_icon(b.stage), INK)), b.name.clone());
            if let Some(role) = sim::jobs::role_of(s, id) { tip.push(TipLine::new(role.name(), "").icon(job_icon(role), INK)); }
            let (icon, col, doing) = super::inspect::activity(s, b);
            tip.push(TipLine::new(doing, "").icon(icon, col));
            if let Some(a) = s.agents.get(id) {
                if let Some(l) = &a.load {
                    tip.push(TipLine::new(l.good.name(), num(l.amount)).icon(good_icon(l.good), good_color(l.good)));
                    let walk = sim::agents::travel_pace(&s.nav, a);
                    if (walk - 1.0).abs() > 0.005 { tip.push(TipLine::new("Walk", format!("×{walk:.2}")).icon(Icon::Walk, MUTED)); }
                }
            }
            let (mi, mc) = mood_icon(b.mood);
            tip.push(TipLine::new("Mood", format!("{:.0}", b.mood * 100.0)).icon(mi, mc));
            tip.push(TipLine::new("Health", format!("{:.0}", b.health * 100.0)).icon(Icon::Health, if b.health < 0.5 { BAD } else { GOOD }));
            tip
        }
        Selection::Site(id) => {
            let Some(b) = s.buildings.building(id) else { return Tip::default() };
            let mut tip = Tip::titled(Some((building_icon(b.kind), INK)), b.kind.spec().name.as_str());
            if let Some((icon, words, goods, col)) = status_line(s, id) {
                let mut l = TipLine::new(words, "").color(col);
                if let Some(i) = icon { l = l.icon(i, col); }
                tip.push(l);
                for g in goods { tip.push(TipLine::new(g.name(), "").icon(good_icon(g), good_color(g)).sub()); }
            }
            if let Some(pl) = s.work.place(id).filter(|p| !p.slots.is_empty() && p.site.is_none()) {
                tip.push(TipLine::new("Beavers", format!("{}/{}", pl.filled(), pl.slots.len())).icon(job_icon(pl.slots[0].role), INK));
            }
            if b.is_complete() && b.kind.is_seedbed() {
                tip.push(TipLine::new("Seed stock", format!("{}/{}", s.fields.total_stock(id), sim::fields::SEEDBED_CAPACITY)).icon(Icon::Seedling, GOOD));
                for (sp, have) in s.fields.seedbed_species(id) {
                    tip.push(TipLine::new(sp.name(), format!("{have}")).icon(species_icon(sp), species_color(sp)).sub());
                }
            }
            if b.is_complete() && sim::agents::is_store(b.kind) {
                for g in Good::all().filter(|&g| sim::agents::accepts(b.kind, g) && (g.row().edible || g.row().exposed_decay > 0.0)) {
                    tip.push(TipLine::new(format!("{} decay", g.name()), super::panels::storage_decay(s, b.kind, g)).icon(good_icon(g), good_color(g)));
                }
            }
            for (g, r) in s.ledger.building_rates(id) {
                tip.push(TipLine::new(g.name(), format!("{}/d", num(r))).icon(good_icon(g), good_color(g)).color(GOOD));
            }
            tip
        }
        Selection::Tree(rid) => {
            let Some(r) = s.resources.get(rid) else { return Tip::default() };
            let mut tip = Tip::titled(Some((resource_icon(r.kind), GOOD)), r.plant.map(|p| p.name()).or(r.species.map(|t| t.name())).unwrap_or(resource_name(r.kind)));
            let yields = match r.kind {
                k if k.is_tree() => {
                    tip.push(TipLine::new("Age", days(r.age_days)).icon(Icon::Hourglass, MUTED));
                    tip.push(TipLine::new("Fell work", num(r.amount)).icon(Icon::Hammer, MUTED));
                    r.species.and_then(|sp| r.stage()?.fell_yield(sp))
                }
                k if k.is_felled() => Some((r.amount, r.branches, r.bark)),
                _ => { tip = tip.with_value(num(r.amount)); None }
            };
            if let Some((logs, branches, bark)) = yields {
                let wood = sim::resources::ResourceKind::felled().yields()[0];
                for (name, g, v) in [(wood.name(), wood, logs + branches), ("Bark", Good::food(), bark)] {
                    if v > 0.0 { tip.push(TipLine::new(name, num(v)).icon(good_icon(g), good_color(g))); }
                }
            }
            if let Some(sp) = sim::fields::Species::of_resource(r) {
                let habitat = sim::ecology::HabitatMap::of(s);
                if let Some(growth) = habitat.growth(&s.fields, sp, r.cell) {
                    tip = tip.line("Local growth", format!("×{growth:.2}"));
                } else {
                    tip = tip.line("Unsuitable habitat", "");
                }
            }
            let works = |p: &sim::work::Workplace| p.slots.iter().any(|sl| {
                sl.role.duty() == sim::content::Duty::Gather && sim::jobs::gather_kind(sl.role).is_some_and(|k| k.gather_sources().contains(&r.kind))
            });
            if let Some(b) = s.work.places.iter().find(|p| p.area.is_some_and(|a| a.contains(r.cell)) && works(p)).and_then(|p| s.buildings.building(p.building)) {
                tip.push(TipLine::new(format!("{}'s area", b.kind.spec().name.as_str()), "").icon(Icon::Area, MUTED));
            }
            tip
        }
        Selection::Wolf(id) => Tip::titled(Some((Icon::Wolf, BAD)), s.predators.wolf(id).map_or("Predator",|w|w.kind.name())),
        Selection::Field(fid) => {
            let Some(f) = s.fields.get(fid) else { return Tip::default() };
            let planted = sim::fields::planted_count(s, f);
            let gb = sim::fields::growth_breakdown(s, f);
            let mut tip = Tip::titled(Some((Icon::Field, ACCENT)), "Field");
            tip.push(TipLine::new(f.species.name(), format!("{planted} / {}", f.cells.len())).icon(species_icon(f.species), species_color(f.species)));
            tip.line("Average local growth", format!("×{:.2}", gb.total))
                .line("Suitable cells", format!("{} / {}", gb.suitable, f.cells.len()))
        }
        Selection::Animal(id) => {
            let Some(a) = s.wildlife.get(id) else { return Tip::default() };
            let (icon, doing) = animal_doing(a);
            let mut tip = Tip::titled(Some((animal_icon(a.kind), INK)), animal_name(a.kind));
            tip.push(TipLine::new(doing, "").icon(icon, MUTED));
            tip
        }
        Selection::Cell(c) => {
            let mut tip = Tip::default();
            for (i, col, name, v) in cell_rows(s, c) { tip.push(TipLine::new(name, v).icon(i, col)); }
            tip
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn world_hover(
    windows: Query<&Window, With<PrimaryWindow>>, cams: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    sim: Res<Sim>, over: Res<super::PointerOverUi>, hud: Res<HudState>, active: Res<super::ActiveLens>, mut hover: ResMut<Hover>,
    mut tips: ResMut<Tips>, menu: Res<super::MenuOpen>, picker: crate::picking::Picker,
    sel: Res<Selection>, drawn: Option<Res<BeaverDrawn>>, wild_drawn:Res<crate::entities_render::WildlifeDrawn>,
    mut last_tip: Local<Option<(Selection, Option<Cell>, MapLens, Tool, u64, u64)>>,
) {
    let (mut model, mut on_works_cell) = (Selection::None, None);
    let p = (|| {
        if over.0 || menu.0 { return None; }
        let (cam, gt) = cams.single().ok()?;
        let ray = cam.viewport_to_world(gt, windows.single().ok()?.cursor_position()?).ok()?;
        if let Selection::Site(id) = *sel { on_works_cell = works_cell_on_ray(&sim.0, id, ray.origin, *ray.direction); }
        let ground = crate::flow::ray_surface(ray.origin, *ray.direction, &sim.0.height, &sim.0.water.depth);
        let hit = picker.cast_at(ray, ground.as_ref().map(|g| g.2));
        model = hit.map_or(Selection::None, |(t, _)| Selection::from(t));
        let mut hit_d = hit.map_or(f32::INFINITY, |(_, d)| d);
        if let Some((id, t)) = wolf_on_ray(&sim.0, ray) {
            if t < hit_d { model = Selection::Wolf(id); hit_d = t; }
        }
        if let Some((id, t)) = animal_on_ray(&sim.0, ray, &wild_drawn) {
            if t < hit_d { model = Selection::Animal(id); }
        }
        let on_works = hit.and_then(|(t, d)| match t {
            crate::picking::Target::Building(id) => sim.0.buildings.building(id).filter(|b| b.kind.is_waterworks()).map(|_| d),
            _ => None,
        });
        if let Some(d) = on_works {
            let (x, y) = crate::flow::world_cell(&sim.0.height, ray.origin + *ray.direction * d);
            let n = sim.0.world.size as f32;
            (x >= 0.0 && y >= 0.0 && x < n && y < n).then_some(((x as usize, y as usize), (x, y)))
        } else {
            ground.map(|(c, hit, _)| (c, crate::flow::world_cell(&sim.0.height, hit)))
        }
    })();
    if p.is_some_and(|(c, _)| crate::fog_render::unexplored(&sim.0, c)) { model = Selection::None; }
    let ground = p.filter(|(c, _)| !crate::fog_render::unexplored(&sim.0, *c)).map_or(Selection::None, |(c, p)| {
        let g = pick(&sim.0, drawn.as_deref(), c, p);
        if matches!(active.0, MapLens::Ecology | MapLens::Groundwater | MapLens::Soil | MapLens::Erosion) && matches!(g, Selection::Tree(_)) { Selection::Cell(c) } else { g }
    });
    let t = match (model, ground) {
        (Selection::None, _) | (Selection::Tree(_), Selection::Beaver(_)) => ground,
        _ => model,
    };
    let order = if matches!(model, Selection::Animal(_)) { ground } else { t };
    let next = Hover { point: p, thing: t, order, works_cell: on_works_cell };
    if *hover != next { *hover = next; }
    let tip_sig = (t, p.map(|x| x.0), active.0, hud.tool, sim.0.instance, sim.0.steps);
    if *last_tip == Some(tip_sig) {
        return;
    }
    *last_tip = Some(tip_sig);
    if active.0 == MapLens::Ecology
        && hud.tool == Tool::None
        && let (Some((c, _)), Selection::Cell(_)) = (p, t)
    {
        let rad = crate::terrain_render::ECOLOGY_RADIUS;
        let max_c = sim.0.world.size.saturating_sub(1);
        let lo = (c.0.saturating_sub(rad), c.1.saturating_sub(rad));
        let hi = ((c.0 + rad).min(max_c), (c.1 + rad).min(max_c));
        let mut counts = std::collections::BTreeMap::<sim::fields::Species, usize>::new();
        for r in sim.0.resources.in_area(lo, hi) {
            if sim.0.fog.explored(r.cell)
                && r.cell.0.abs_diff(c.0) <= rad
                && r.cell.1.abs_diff(c.1) <= rad
                && let Some(sp) = sim::fields::Species::of_resource(r)
            {
                *counts.entry(sp).or_default() += 1;
            }
        }
        let mut ranked: Vec<_> = counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let s = &sim.0;
        let habitat = sim::ecology::HabitatMap::of(s);
        let mut tip = Tip::titled(Some((Icon::Plant, GOOD)), "Ecology zone")
            .line("Cell moisture", format!("{:.0}%", habitat.moisture(c) * 100.0))
            .line("Cell soil fertility", format!("{:.0}%", habitat.fertility(c) * 100.0));
        if let Some((f, _)) = s.fields.at(c) {
            let value = habitat.growth(&s.fields, f.species, c)
                .map_or_else(|| "Unsuitable habitat".into(), |rate| format!("×{rate:.2} local growth"));
            tip = tip.line(f.species.name(), value);
        }
        if ranked.is_empty() {
            tip.push(TipLine::new("No plant species coverage", "").color(MUTED));
        } else {
            let total: usize = ranked.iter().map(|(_, n)| *n).sum();
            for (sp, n) in ranked.into_iter().take(5) {
                let pct = (n * 100 + total / 2) / total.max(1);
                tip.push(TipLine::new(sp.name(), format!("{pct}%")).icon(species_icon(sp), species_color(sp)));
            }
        }
        tips.world = Some((t.tip_key(), tip));
        return;
    }
    if matches!(active.0, MapLens::Groundwater | MapLens::Soil | MapLens::Erosion)
        && hud.tool == Tool::None
        && let (Some((c, _)), Selection::Cell(_)) = (p, t)
    {
        tips.world = Some((t.tip_key(), env_lens_tip(&sim.0, active.0, c)));
        return;
    }
    if let (Some((c, _)), Tool::None, Selection::Cell(_)) = (p, hud.tool, t) {
        let here: Vec<_> = sim.0.work.piles.items.iter().filter(|q| q.cell == c).collect();
        if let Some(first) = here.first() {
            let mut tip = Tip::titled(Some((good_icon(first.good), good_color(first.good))), "On the ground");
            for q in &here { tip.push(TipLine::new(q.good.name(), num(q.amount)).icon(good_icon(q.good), good_color(q.good))); }
            let left = here.iter().map(|q| q.days_left(sim.0.time_days)).fold(f64::INFINITY, f64::min);
            tip.push(TipLine::new("Rots in", format!("{left:.0} d")));
            tips.world = Some((u64::MAX - 1 - first.id, tip));
            return;
        }
    }
    tips.world = match (t, hud.tool) { (t, Tool::None) if t != Selection::None => Some((t.tip_key(), thing_tip(&sim.0, t))), _ => None };
}

#[allow(clippy::too_many_arguments)]
pub fn markers(s: &sim::SimState, drawn: Option<&BeaverDrawn>, cam: &Camera, gt: &GlobalTransform, scale: f32, hud: &HudState, sel: Selection, problems: &[sim::hud::Problem], pops: &[super::Pop], now: f32, wolf_at: Option<Vec3>) -> Vec<VNode> {
    let mut out = Vec::new();
    let project = |mut w: Vec3, lift: f32| { w.y += lift; cam.world_to_viewport(gt, w).ok().map(|v| v / scale.max(0.01)) };
    let place = |p: (f32, f32), lift: f32| project(cell_world(&s.height, p), lift);
    let pin = |pos: Vec2, icon: Icon, col: Color, skin: Skin, side: f32| {
        let mut v = VNode::new(Node { position_type: PositionType::Absolute, left: Val::Px(pos.x - side / 2.0), top: Val::Px(pos.y - side), width: Val::Px(side), height: Val::Px(side), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() });
        let mut ui = Ui::default();
        ui.icon(icon, side * 0.5, col);
        v.children = ui.nodes;
        v.skin(skin);
        v
    };
    let mut pin_cells = HashSet::new();
    for p in problems {
        if !super::panels::shows_world_pin(p) || hud.snoozed.contains_key(&p.kind) { continue; }
        let Some(f) = p.focus else { continue };
        if p.kind != sim::hud::ProblemKind::Wolf && !pin_cells.insert(f) { continue; }
        let at = match (p.kind, wolf_at) {
            (sim::hud::ProblemKind::Wolf, Some(w)) => project(w, 2.4),
            (sim::hud::ProblemKind::Wolf, None) => None,
            _ => place((f.0 as f32 + 0.5, f.1 as f32 + 0.5), 2.4),
        };
        let Some(pos) = at else { continue };
        let (icon, col, _, _, skin) = super::panels::alert_token(s, p);
        let mut v = pin(pos, icon, col, skin, 34.0);
        let act = match (p.kind, p.subject, p.fix) {
            (sim::hud::ProblemKind::Overcrowded | sim::hud::ProblemKind::Food, Some(sim::hud::Subject::Pond(pid)), _) => super::HudAction::GoTo(super::NoticeAt::Pond(pid)),
            (_, _, sim::hud::Fix::OpenBuilding { .. } | sim::hud::Fix::InspectCandidate(_)) => super::HudAction::Fix(p.fix, p.focus),
            _ => super::HudAction::Fix(sim::hud::Fix::Focus, p.focus),
        };
        v.action(act).tip(super::panels::alert_tip_in(s, p)).pin();
        out.push(v);
    }
    for b in s.buildings.buildings.iter() {
        if let Some(k) = b.canal.as_deref() {
            if let Some(st) = &k.status && st.cells > 0 && st.silted * 2 >= st.cells {
                let mid = k.cells[k.cells.len() / 2].cell;
                if !pin_cells.contains(&mid) && let Some(pos) = place((mid.0 as f32 + 0.5, mid.1 as f32 + 0.5), 1.8) {
                    let mut v = pin(pos, building_icon(b.kind), WARN, Skin::Pebble, 24.0);
                    v.action(super::HudAction::GoTo(super::NoticeAt::Building(b.id)))
                        .tip(Tip::titled(Some((building_icon(b.kind), WARN)), "Canal silting").line("Silted", format!("{}/{}", st.silted, st.cells))).pin();
                    out.push(v);
                }
            }
            continue;
        }
        if b.kind.is_dam() { continue; }
        let preview = hud.tool.is_dam() && hud.dam_settled().is_some_and(|r| r.drowned.contains(&b.id));
        let icon = if preview {
            Some((Icon::Flood, BAD, "This dam would flood it"))
        } else if pin_cells.contains(&b.pos) {
            None
        } else if sim::buildings::flooded(b, &s.water.depth) {
            Some((Icon::Flood, BAD, "Flooded"))
        } else if b.is_complete() && s.buildings.stranded(b, &s.water.depth) {
            Some((Icon::Flood, WARN, "High and dry"))
        } else {
            s.work.place(b.id).and_then(|pl| {
                let workers: Vec<BeaverId> = pl.slots.iter().filter_map(|s| s.beaver)
                    .chain(s.agents.by_id.values().filter(|a| a.work_target() == Some(b.id)).map(|a| a.id))
                    .collect();
                if pl.is_open_site() && sel == Selection::Site(b.id) && !pl.paused && sim::agents::site_workers(s, b.id) == 0 {
                    Some((job_icon(sim::jobs::Job::with_duty(sim::content::Duty::Build)), WARN, "No builder"))
                } else if !pl.paused && !workers.is_empty() && workers.iter().all(|id| s.agents.get(*id).is_some_and(|a| a.stuck_ticks > 96)) {
                    Some((Icon::Blocked, BAD, "Beavers can't get there"))
                } else { None }
            })
        };
        if let (Some((i, c, words)), Some(pos)) = (icon, place(b.centre(), 2.2)) {
            let mut v = pin(pos, i, c, Skin::Pebble, 28.0);
            v.action(super::HudAction::GoTo(super::NoticeAt::Building(b.id))).tip(Tip::titled(Some((building_icon(b.kind), INK)), b.kind.spec().name.as_str()).line(words, "")).pin();
            out.push(v);
        }
    }
    let mut distress: Vec<(u8, BeaverId, Icon, Color, &'static str)> = s.colony.beavers.iter().filter_map(|b| {
        if b.in_lodge { return None; }
        let (prio, icon, col, why) = if s.agents.fleeing.contains(&b.id) {
            (0, Icon::Wolf, BAD, "Fleeing predator")
        } else if b.needs.food < 0.15 {
            (1, good_icon(Good::food()), BAD, "Starving")
        } else if b.needs.warmth < 0.2 {
            (2, Icon::Winter, WARN, "Freezing")
        } else if b.health < 0.35 {
            (3, Icon::Health, BAD, "Injured")
        } else {
            return None;
        };
        Some((prio, b.id, icon, col, why))
    }).collect();
    distress.sort_by_key(|d| (d.0, d.1));
    for (_, id, icon, col, why) in distress.into_iter().take(8) {
        if let Some(p) = beaver_world(s, drawn, id).and_then(|w| project(w, 1.5)) {
            let mut v = pin(p, icon, col, Skin::Pebble, 22.0);
            let name = s.colony.beaver(id).map_or_else(String::new, |b| b.name.clone());
            v.action(super::HudAction::GoTo(super::NoticeAt::Beaver(id))).tip(Tip::titled(Some((icon, col)), name).line(why, "")).pin();
            out.push(v);
        }
    }
    for id in sim::hud::idle_beavers(s) {
        if let Some(p) = beaver_world(s, drawn, id).and_then(|w| project(w, 1.2)) {
            let mut v = VNode::new(Node { position_type: PositionType::Absolute, left: Val::Px(p.x - 5.0), top: Val::Px(p.y - 10.0), width: Val::Px(10.0), height: Val::Px(10.0), border: UiRect::all(Val::Px(1.5)), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() });
            v.bg(ACCENT).border(BorderColor::all(PANEL));
            out.push(v);
        }
    }
    for &id in hud.selected.iter().filter(|id| s.colony.beaver(**id).is_some()) {
        if let Some(p) = beaver_world(s, drawn, id).and_then(|w| project(w, 0.2)) {
            let mut v = VNode::new(Node { position_type: PositionType::Absolute, left: Val::Px(p.x - 13.0), top: Val::Px(p.y - 13.0), width: Val::Px(26.0), height: Val::Px(26.0), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(13.0)), ..default() });
            v.border(BorderColor::all(SELECT));
            out.push(v);
        }
    }
    for p in pops {
        if let super::PopAt::Cell(c) = p.at { if let Some(at) = place(c, 2.0) { out.push(pop_node(p, at, now)); } }
    }
    out
}

fn water_anchor(cells: &[Cell]) -> Option<Cell> {
    if cells.is_empty() { return None; }
    let (sx, sy) = cells.iter().fold((0.0f32, 0.0f32), |a, c| (a.0 + c.0 as f32, a.1 + c.1 as f32));
    let (cx, cy) = (sx / cells.len() as f32, sy / cells.len() as f32);
    cells.iter().copied().min_by(|a, b| ((a.0 as f32 - cx).powi(2) + (a.1 as f32 - cy).powi(2)).total_cmp(&((b.0 as f32 - cx).powi(2) + (b.1 as f32 - cy).powi(2))))
}

pub(super) struct Probe {
    instance: u64,
    pub lens: MapLens,
    pub cell: Cell,
    label: &'static str,
    details: Survey,
}

enum Survey {
    Dam(DamStudy),
    Raft { initial: String, approaches: Vec<(BuildingId, Cell, String)>, path: Vec<Cell>, before: Counts },
}

struct DamStudy {
    id: BuildingId,
    view: Option<crate::camera::OrbitCamera>,
    before: DamReading,
    work: Option<sim::DamGrowth>,
    completed: Option<f64>,
    after: Option<DamReading>,
}

struct DamReading {
    day: f64,
    spill: Option<sim::dams::Spill>,
    complete: bool,
    condition: f32,
    depth: String,
    levels: String,
    flow: String,
}

impl DamReading {
    fn sample(s: &sim::SimState, d: &sim::dams::Dam, cell: Cell) -> Self {
        let pond = d.pond.as_ref();
        let gap = super::dam_panel::lowest_crest(s, d).zip(pond).map(|((_, crest), p)| (crest - p.level).max(0.0));
        let metres = |v: Option<f32>| v.map_or_else(|| "—".into(), |m| format!("{m:.2} m"));
        let (x, y) = s.water.velocity.get(cell.0, cell.1).copied().unwrap_or_default();
        let flow = pond.map_or_else(|| "No pond reading".into(), |p| format!("in/out {:.1}/{:.1} per day · {:.2} m/s at pin", p.inflow, p.outflow, x.hypot(y)));
        let drop = sim::dams::drop(s, d);
        let levels = format!("{} to spill · drop {}", metres(gap), metres(drop));
        Self {
            day: s.time_days, spill: pond.map(|p| p.spill), complete: gap.is_some() && drop.is_some(),
            condition: sim::dams::health(s, d) * 100.0, depth: reading(s, cell, MapLens::Water), levels, flow,
        }
    }

    fn state(&self) -> String {
        use sim::dams::Spill;
        match self.spill {
            Some(Spill::Around((x, y))) => format!("Bank escape ({x}, {y})"),
            Some(Spill::Over((x, y))) => format!("Over crest ({x}, {y})"),
            Some(Spill::Gate((x, y))) => format!("Gate ({x}, {y})"),
            Some(Spill::None) => "No escape detected".into(),
            None => "No pond reading".into(),
        }
    }

    fn comparison(&self, after: &Self) -> &'static str {
        if self.spill.is_none() || after.spill.is_none() { "Incomplete reading" }
        else if self.spill != after.spill { "Spill path changed" }
        else if !self.complete || !after.complete { "Incomplete reading" }
        else if self.levels == after.levels && self.flow == after.flow && self.depth == after.depth { "Neutral at shown precision" }
        else { "Same spill path · readings changed" }
    }
}

const BLOCKS: [&str; 5] = ["Shallow", "Land", "Dam", "Ice", "Blocked surface"];
type Counts = [usize; BLOCKS.len()];

fn depth_at(s: &sim::SimState, (x, y): Cell) -> f32 {
    s.water.depth.get(x, y).copied().unwrap_or_default()
}

fn blockage(s: &sim::SimState, cell: Cell) -> Option<usize> {
    use sim::raft_landing::{water_class, WaterClass, RAFT_DEPTH};
    match water_class(s, cell) {
        WaterClass::Raftable => None,
        _ if sim::dams::built(s, cell) > 0.0 => Some(2),
        WaterClass::Dry => Some(1),
        WaterClass::Frozen => Some(3),
        WaterClass::Shallow if depth_at(s, cell) >= RAFT_DEPTH => Some(4),
        WaterClass::Shallow => Some(0),
    }
}

fn obstacles(s: &sim::SimState, cells: &[Cell]) -> Counts {
    let mut counts = Counts::default();
    for &c in cells {
        if let Some(i) = blockage(s, c) { counts[i] += 1; }
    }
    counts
}

fn reading(s: &sim::SimState, cell: Cell, lens: MapLens) -> String {
    let d = depth_at(s, cell);
    if lens == MapLens::Water { return format!("{d:.2} m deep"); }
    let kind = blockage(s, cell).map_or("Passable", |i| BLOCKS[i]);
    format!("{kind} {d:.2} m")
}

fn approach(s: &sim::SimState, b: &sim::buildings::Building) -> Option<Cell> {
    use sim::raft_landing as raft;
    raft::approaches(s, b).filter(|&c| s.fog.explored(c))
        .max_by(|&a, &b| raft::raft_water(s, a).cmp(&raft::raft_water(s, b))
            .then_with(|| depth_at(s, a).total_cmp(&depth_at(s, b))))
}

pub(super) fn peers(s: &sim::SimState, id: BuildingId) -> impl Iterator<Item = &sim::buildings::Building> + Clone {
    let pond = sim::ponds::pond_of_building(s, id);
    s.buildings.buildings.iter().filter(move |o| o.is_complete() && o.kind.docks_rafts() && sim::ponds::pond_of_building(s, o.id) != pond)
}

pub(super) fn approach_row(s: &sim::SimState, u: &mut Ui, b: &sim::buildings::Building) {
    let Some(c) = approach(s, b) else {
        u.text("Explore the landing edge", 12.0, WARN);
        return;
    };
    let (label, color, action) = if sim::raft_landing::raft_water(s, c) {
        ("Approach", WATER, super::HudAction::TraceApproach(b.id))
    } else {
        ("No deep water", WARN, super::HudAction::TraceRaft(b.id, None))
    };
    u.bold(format!("{label} ↗ · {},{} · {}", c.0, c.1, reading(s, c, MapLens::Rafts)), 12.0, color).action(action);
}

pub(super) struct Channel {
    pub from: BuildingId,
    pub to: BuildingId,
    cells: Vec<Cell>,
    ends: Vec<Cell>,
}

impl Channel {
    pub fn summary(&self, s: &sim::SimState) -> String {
        let counts = obstacles(s, &self.cells);
        let excluded: usize = obstacles(s, &self.ends).iter().sum();
        let parts = counts.iter().enumerate().filter(|(_, n)| **n > 0)
            .map(|(i, n)| format!("{} {n}", BLOCKS[i])).collect::<Vec<_>>();
        let interior = if parts.is_empty() { "No interior blocks".into() } else { parts.join(" · ") };
        let block = self.cells.iter().find(|&&c| blockage(s, c).is_some()).map(|&c| {
            let pid = sim::raft_landing::waterworks_on(s, &[c]).first()
                .map_or_else(|| sim::ponds::pond_of_cell(s, c), |&id| sim::ponds::pond_of_building(s, id));
            let area = if pid == sim::ponds::PondId::NONE { "Wilderness".into() } else { sim::ponds::pond_name(s, pid) };
            format!(" · {area} ({}, {})", c.0, c.1)
        }).unwrap_or_default();
        format!("{interior}{block} ↗ · {excluded} at ends")
    }
}

pub(super) fn channels(s: &sim::SimState) -> Vec<Channel> {
    sim::raft_landing::potential_routes(s).into_iter().filter_map(|r| {
        let a = s.buildings.building(r.from)?;
        let b = s.buildings.building(r.to)?;
        let ends: HashSet<_> = a.cells().chain(b.cells()).chain(sim::raft_landing::approaches(s, a)).chain(sim::raft_landing::approaches(s, b)).collect();
        let (ends, cells) = r.cells.into_iter().partition(|c| ends.contains(c));
        Some(Channel { from: r.from, to: r.to, cells, ends })
    }).collect()
}

impl Probe {
    pub fn dam_id(&self) -> Option<BuildingId> {
        match &self.details { Survey::Dam(study) => Some(study.id), Survey::Raft { .. } => None }
    }

    pub(super) fn revisit(&self, s: &sim::SimState, u: &mut Ui, dam: Option<BuildingId>) {
        if self.instance == s.instance && self.dam_id() == dam {
            let label = match &self.details {
                Survey::Dam(study) if study.after.is_some() => "Compare after construction",
                _ => "Recheck",
            };
            u.bold(format!("{label} {}, {} ↗", self.cell.0, self.cell.1), 12.0, WATER).action(super::HudAction::RevisitProbe);
        }
    }

    pub fn focus(&mut self, s: &sim::SimState, orbit: &mut crate::camera::OrbitCamera) -> Vec3 {
        let at = cell_y(&s.height, self.cell, works_top(s, self.cell));
        if let Survey::Dam(study) = &mut self.details {
            let view = *study.view.get_or_insert(crate::camera::OrbitCamera { target: at, ..*orbit });
            *orbit = view;
            return view.target;
        }
        at
    }

    pub fn ordered(&mut self, s: &sim::SimState, id: BuildingId, growth: sim::DamGrowth) {
        if let Survey::Dam(study) = &mut self.details && self.instance == s.instance && study.id == id {
            study.work = Some(growth);
            study.completed = None;
            study.after = None;
        }
    }

    pub fn observe(&mut self, s: &sim::SimState) {
        let Survey::Dam(study) = &mut self.details else { return };
        if self.instance != s.instance || study.work.is_none() || study.after.is_some() { return; }
        let Some(d) = sim::dams::dam(s, study.id) else { return };
        if sim::dams::has_work_for(s, study.id, false) {
            study.completed = None;
        } else if s.time_days - *study.completed.get_or_insert(s.time_days) >= 1.0 {
            study.after = Some(DamReading::sample(s, d, self.cell));
        }
    }

    pub fn new(s: &sim::SimState, action: super::HudAction) -> Option<Self> {
        use sim::raft_landing as raft;
        let mut path = Vec::new();
        let mut approaches = Vec::new();
        let (cell, label) = match action {
            super::HudAction::TraceSpill(id) => {
                let d = sim::dams::dam(s, id)?;
                let (c, label) = match d.pond.as_ref()?.spill {
                    sim::dams::Spill::Around(c) => (c, "Bank gap"),
                    sim::dams::Spill::Over(c) => (c, "Crest spill"),
                    _ => return None,
                };
                return Some(Self {
                    instance: s.instance, lens: MapLens::Water, cell: c, label,
                    details: Survey::Dam(DamStudy {
                        id, view: None, before: DamReading::sample(s, d, c), work: None, completed: None, after: None,
                    }),
                });
            }
            super::HudAction::TraceApproach(id) | super::HudAction::TraceRaft(id, _) => {
                let b = s.buildings.building(id)?;
                let local = approach(s, b)?;
                let other = if let super::HudAction::TraceRaft(_, to) = action { to } else { None };
                let mut peers = peers(s, id).filter(|o| other.is_none_or(|to| to == o.id));
                if other.is_none() && !raft::raft_water(s, local) {
                    (local, "No deep water · Landing approach")
                } else if matches!(action, super::HudAction::TraceApproach(_)) {
                    (local, "Landing approach")
                } else if let Some(o) = peers.clone().find(|o| raft::route_operational(s, id, o.id)) {
                    (local, if raft::route_staffed(s, id) || raft::route_staffed(s, o.id) { "Operating" } else { "Needs rafter" })
                } else {
                    let channel = channels(s).into_iter().find(|r| (r.from == id || r.to == id)
                        && other.is_none_or(|to| to == r.from || to == r.to));
                    let peer = if let Some(r) = channel {
                        path = r.cells;
                        if r.from != id { path.reverse(); }
                        s.buildings.building(if r.from == id { r.to } else { r.from })
                    } else { peers.next() };
                    for end in std::iter::once(b).chain(peer) {
                        if let Some(c) = approach(s, end) {
                            approaches.push((end.id, c, reading(s, c, MapLens::Rafts)));
                        }
                    }
                    if let Some(c) = path.iter().copied().find(|&c| blockage(s, c).is_some()) {
                        (c, "No operating route · Channel block")
                    } else if let Some(o) = peer {
                        if !raft::raft_water(s, local) { (local, "No deep water · Landing approach") }
                        else if raft::docks(s, o).is_empty() { (approach(s, o)?, "No deep water · Far approach") }
                        else if !sim::stock::open_store(s, b) { (local, "Landing closed") }
                        else if !sim::stock::open_store(s, o) { (approach(s, o)?, "Far landing closed") }
                        else if s.weather_now().ground_frozen() { (local, "Frozen season") }
                        else { (local, "No connected channel found") }
                    } else {
                        (local, "Need another pond’s landing")
                    }
                }
            }
            _ => return None,
        };
        let before = obstacles(s, &path);
        let details = Survey::Raft { initial: reading(s, cell, MapLens::Rafts), approaches, path, before };
        Some(Self { instance: s.instance, lens: MapLens::Rafts, cell, label, details })
    }

    pub fn draw(&self, s: &sim::SimState, cam: &Camera, gt: &GlobalTransform, scale: f32, lens: MapLens, out: &mut Vec<VNode>) {
        if self.instance != s.instance || lens != self.lens { return; }
        let (x, y) = self.cell;
        let Ok(at) = cam.world_to_viewport(gt, cell_y(&s.height, self.cell, works_top(s, self.cell))) else { return };
        let at = at / scale.max(0.01);
        let mut ui = Ui::default();
        let card = ui.col(2.0, |u| {
            u.bold(format!("Pinned · {} · {x}, {y}", self.label), 13.0, WARN);
            match &self.details {
                Survey::Dam(study) => {
                    let Some(d) = sim::dams::dam(s, study.id) else { return };
                    let live = DamReading::sample(s, d, self.cell);
                    let result = study.after.as_ref().unwrap_or(&live);
                    let when = if study.after.is_some() { "After" } else { "Now" };
                    for (label, sample, color) in [("Before", &study.before, MUTED), (when, result, WATER)] {
                        u.bold(format!("{label} · {} · {}", sample.state(), sample.levels), 12.0, color);
                        u.text(format!("{:.1} days elapsed · {:.0}% condition · {}", sample.day, sample.condition, sample.depth), 12.0, color);
                        u.text(&sample.flow, 12.0, color);
                    }
                    if let Some(work) = study.work {
                        let outcome = match &study.after {
                            Some(after) => study.before.comparison(after),
                            None if study.completed.is_some() => "Built · sampling after one day",
                            None => "Construction pending",
                        };
                        u.bold(format!("{work:?} · {outcome}"), 13.0, INK);
                        if study.after.is_some() {
                            u.text(format!("Live · {} · {}", live.state(), live.depth), 12.0, INK);
                        }
                    } else {
                        u.text("Extend, raise or widen to compare one day after completion", 12.0, INK);
                    }
                    u.text("Other changes in flow or weather may affect readings", 12.0, MUTED);
                }
                Survey::Raft { initial, approaches, path, before } => {
                    u.text(format!("Was {initial} → {}", reading(s, self.cell, lens)), 12.0, INK);
                    u.text(format!("Required depth {:.2} m", sim::raft_landing::RAFT_DEPTH), 12.0, WATER);
                    for (id, c, was) in approaches {
                        let live = reading(s, *c, lens);
                        u.text(format!("Approach #{} ({}, {}) · {was} → {live}", id.0, c.0, c.1), 12.0, INK);
                    }
                    if !path.is_empty() {
                        let now = obstacles(s, path);
                        let counts = (0..BLOCKS.len()).filter(|&i| i < 2 || before[i] + now[i] > 0)
                            .map(|i| format!("{} {} → {}", BLOCKS[i], before[i], now[i])).collect::<Vec<_>>();
                        u.bold(format!("Channel · {}", counts.join(" · ")), 12.0, WATER);
                        u.text("Original path excluding both landings and approaches", 12.0, MUTED);
                    }
                    if s.weather_now().ground_frozen() {
                        u.bold("Frozen season · sailing stops at any depth", 12.0, WARN);
                    }
                }
            }
            u.bold("▼", 13.0, WARN);
        });
        card.node.position_type = PositionType::Absolute;
        card.node.left = Val::Px(at.x - 210.0);
        card.node.bottom = Val::Px(cam.logical_viewport_size().unwrap_or_default().y / scale.max(0.01) - at.y + 6.0);
        card.node.width = Val::Px(420.0);
        card.node.align_items = AlignItems::Center;
        card.node.padding = UiRect::all(Val::Px(4.0));
        card.skin(Skin::Plate).click_through();
        out.extend(ui.nodes);
    }
}

#[cfg(test)]
#[test]
fn diagnostic_tracks_original_cell() {
    let mut s = crate::terrain_render::test_flat_sim(32);
    use sim::buildings::{Building, BuildingKind, Status};
    s.fog.set_disabled(true);
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    let id = BuildingId(s.buildings.fresh_id());
    s.buildings.buildings.push(Building::new(id, BuildingKind::of("RaftLanding"), (5, 16), Status::Complete));
    let cell = (4, 16);
    let i = 16 * 32 + 4;
    assert_eq!(reading(&s, cell, MapLens::Rafts), "Land 0.00 m");
    s.water.depth[i] = sim::raft_landing::RAFT_DEPTH * 0.75;
    let button = |s: &sim::SimState| {
        let mut ui = Ui::default();
        approach_row(s, &mut ui, s.buildings.building(id).unwrap());
        ui.nodes.pop().unwrap().action.unwrap()
    };
    assert_eq!(button(&s), super::HudAction::TraceRaft(id, None));
    let pin = Probe::new(&s, button(&s)).unwrap();
    assert_eq!(pin.cell, cell);
    assert_eq!(pin.label, "No deep water · Landing approach");
    s.water.depth[i] = 0.5;
    s.nav.surface[i] = sim::nav::Surface::Water;
    assert_eq!(button(&s), super::HudAction::TraceApproach(id));
    assert_eq!(Probe::new(&s, button(&s)).unwrap().cell, pin.cell);
    let Survey::Raft { initial, .. } = pin.details else { panic!() };
    assert!(initial.starts_with("Shallow"));
    assert!(reading(&s, pin.cell, pin.lens).starts_with("Passable"));
    s.water.ice[i] = sim::raft_landing::RAFT_ICE_M;
    assert_eq!(reading(&s, pin.cell, pin.lens), "Ice 0.50 m");
}

#[cfg(test)]
#[test]
fn diagnostic_tracks_intervening_land() {
    use sim::buildings::{Building, BuildingKind, Status};
    let (mut s, _) = diagnostic_pond();
    s.resources.keep(|_| false);
    s.water.depth.as_mut_slice().fill(0.0);
    s.water.ice.as_mut_slice().fill(0.0);
    let [a, b] = [5, 24].map(|y| {
        let id = BuildingId(s.buildings.fresh_id());
        s.buildings.buildings.push(Building::new(id, BuildingKind::of("RaftLanding"), (17, y), Status::Complete));
        id
    });
    for y in 4..28 {
        if y != 15 {
            s.water.depth[32 * y + 16] = 0.5;
            s.nav.surface[32 * y + 16] = sim::nav::Surface::Water;
        }
    }
    crate::hud::test_settlements(&mut s);
    let pin = Probe::new(&s, super::HudAction::TraceRaft(a, Some(b))).unwrap();
    assert_eq!(pin.cell, (16, 15));
    assert_eq!(Probe::new(&s, super::HudAction::TraceRaft(b, None)).unwrap().cell, pin.cell);
    assert_ne!(Probe::new(&s, super::HudAction::TraceApproach(a)).unwrap().cell, pin.cell);
    let Survey::Raft { approaches, path, before, .. } = pin.details else { panic!() };
    assert_eq!(approaches.len(), 2);
    let route = channels(&s).pop().unwrap();
    assert_eq!(route.cells, path);
    assert!(!route.ends.is_empty());
    assert!(route.summary(&s).contains("Land 1"));
    assert_eq!(before, [0, 1, 0, 0, 0]);
    let i = 32 * 15 + 16;
    s.nav.surface[i] = sim::nav::Surface::Water;
    s.water.depth[i] = sim::raft_landing::RAFT_DEPTH * 0.75;
    assert_eq!(obstacles(&s, &path), [1, 0, 0, 0, 0]);
    s.water.depth[i] = 0.5;
    assert_eq!(obstacles(&s, &path), [0, 0, 0, 0, 0]);
}

#[cfg(test)]
fn diagnostic_pack(s: &mut sim::SimState, id: BuildingId, cell: Cell) {
    for _ in 0..32 {
        if !sim::dams::cell_needs_work(s, id, cell, false) { return; }
        sim::dams::pack(s, id, cell, sim::dams::sticks_per_step(), sim::ponds::PondId::of_dam(id), None, sim::buildings::Use::Sites);
    }
}

#[cfg(test)]
fn diagnostic_pond() -> (sim::SimState, BuildingId) {
    use sim::dams::{Pond, Spill};
    let mut s = crate::terrain_render::test_flat_sim(32);
    s.fog.set_disabled(true);
    s.water.depth[16 * 32 + 15] = 0.5;
    let id = sim::dams::place(&mut s, &[(15, 16)]).unwrap();
    diagnostic_pack(&mut s, id, (15, 16));
    s.buildings.buildings.last_mut().unwrap().dam.as_mut().unwrap().pond = Some(Pond {
        level: 4.0, full_level: 4.0, bottom: 3.0, area: 1, volume: 1.0,
        max_depth: 1.0, inflow: 1.0, outflow: 1.0, days_to_full: 0.0,
        spill: Spill::Around((14, 16)), flooded: vec![(15, 15)],
    });
    sim::ponds::step(&mut s);
    (s, id)
}

#[test]
fn diagnostic_compares_completed_extension_at_original_bank() {
    let (mut s, id) = diagnostic_pond();
    let mut pin = Probe::new(&s, super::HudAction::TraceSpill(id)).unwrap();
    let mut orbit = crate::camera::OrbitCamera { target: Vec3::ZERO, yaw: 0.7, pitch: 0.8, distance: 23.0 };
    let at = pin.focus(&s, &mut orbit);
    let eye = orbit.eye();
    let mut hud = HudState { probe: Some(pin), ..default() };
    hud.set_tool(Tool::Place(sim::buildings::BuildingKind::dam()));
    hud.extending = Some(id);
    hud.line = vec![(15, 16), (14, 16)];
    assert_eq!(super::actions::commit_line(&mut s, &mut hud), Some(id));
    let pin = hud.probe.as_mut().unwrap();
    pin.observe(&s);
    let Survey::Dam(study) = &pin.details else { panic!() };
    assert_eq!(study.work, Some(sim::DamGrowth::Extend));
    assert!(study.completed.is_none());
    diagnostic_pack(&mut s, id, (14, 16));
    assert!(!sim::dams::has_work_for(&s, id, false));
    pin.observe(&s);
    s.time_days += 1.0;
    sim::dams::step(&mut s);
    pin.observe(&s);
    orbit.yaw += 1.0;
    assert_eq!(pin.focus(&s, &mut orbit), at);
    assert_eq!(orbit.eye(), eye);
    let Survey::Dam(study) = &pin.details else { panic!() };
    assert!(study.after.is_some());
    assert_eq!(study.before.comparison(&study.before), "Neutral at shown precision");
    assert_eq!(pin.cell, (14, 16));
}

#[test]
fn diagnostic_tracks_bank_after_crest_change() {
    let (mut s, id) = diagnostic_pond();
    let pin = Probe::new(&s, super::HudAction::TraceSpill(id)).unwrap();
    let pond = s.buildings.buildings.last_mut().unwrap().dam.as_mut().unwrap().pond.as_mut().unwrap();
    pond.spill = sim::dams::Spill::Over((15, 16));
    pond.outflow = 2.0;
    let crest = Probe::new(&s, super::HudAction::TraceSpill(id)).unwrap();
    let Survey::Dam(study) = &pin.details else { panic!() };
    let Survey::Dam(next) = &crest.details else { panic!() };
    assert!(study.before.flow.contains("1.0/1.0"));
    assert!(next.before.flow.contains("1.0/2.0"));
    assert_eq!(study.before.comparison(&next.before), "Spill path changed");
    assert_eq!(pin.cell, (14, 16));
    assert_eq!(crest.cell, (15, 16));
    assert_ne!(pin.label, crest.label);
}

pub fn water_labels(s: &sim::SimState, cam: &Camera, gt: &GlobalTransform, scale: f32, hover: Option<Cell>, orbit: &crate::camera::OrbitCamera, active_lens: MapLens, cache: &mut RaftRouteCache) -> Vec<VNode> {
    let (in_water, in_rafts) = (active_lens == MapLens::Water, active_lens == MapLens::Rafts);
    let cam_h = (orbit.eye().y - orbit.target.y).max(0.0);
    let name_alpha = if in_water || in_rafts { 1.0 } else if active_lens == MapLens::World && cam_h >= WATER_NAME_SHOW_HEIGHT {
        ((cam_h - WATER_NAME_SHOW_HEIGHT) / (WATER_NAME_FULL_HEIGHT - WATER_NAME_SHOW_HEIGHT)).clamp(0.25, 1.0)
    } else { 0.0 };
    if !in_water && !in_rafts && name_alpha <= 0.0 { return Vec::new(); }
    let n = s.height.width() as i32;
    let depth = |c| depth_at(s, c);
    let surface = |c: Cell| s.height.get(c.0, c.1).copied().unwrap_or(0.0) + depth(c);
    let wet = |c: Cell| depth(c) > sim::buildings::WET_DEPTH;
    let project_cell = |c: Cell, level: f32| cam.world_to_viewport(gt, cell_y(&s.height, c, level + 1.3)).ok().map(|v| v / scale.max(0.01));
    let mut entries: Vec<(Option<String>, Option<f32>, Vec2, bool)> = Vec::new();
    let mut seen_names = HashSet::new();
    for b in &s.buildings.buildings {
        let Some(d) = b.dam.as_deref() else { continue };
        let name = sim::names::pond_name(s, b.id).map(|n| n.to_string());
        if !in_water && name.is_none() { continue; }
        let on_dam: HashSet<Cell> = d.cells.iter().map(|c| c.cell).collect();
        let (ux, uy) = (-d.downstream.0, -d.downstream.1);
        let face: Vec<Cell> = d.line().filter_map(|c| {
            (1..=d.rows as i32 + 2).map(|k| (c.cell.0 as i32 + ux * k, c.cell.1 as i32 + uy * k))
                .find(|&(x, y)| x < 0 || y < 0 || x >= n || y >= n || !on_dam.contains(&(x as usize, y as usize)))
                .filter(|&(x, y)| x >= 0 && y >= 0 && x < n && y < n)
                .map(|(x, y)| (x as usize, y as usize))
        }).filter(|&c| wet(c)).collect();
        let flooded: Vec<Cell> = d.pond.iter().flat_map(|p| p.flooded.iter().copied()).filter(|&c| wet(c)).collect();
        if flooded.is_empty() && face.is_empty() { continue; }
        let Some(mid) = water_anchor(if !flooded.is_empty() { &flooded } else { &face }) else { continue };
        let level = d.pond.as_ref().map_or_else(
            || if !face.is_empty() { face.iter().map(|&c| surface(c)).sum::<f32>() / face.len() as f32 } else { surface(mid) },
            |p| p.level,
        );
        let Some(at) = project_cell(mid, level) else { continue };
        if let Some(ref nm) = name { if !seen_names.insert(nm.clone()) { continue; } }
        else if entries.iter().any(|e| e.1.is_some_and(|l| (l - level).abs() < 0.05) && e.2.distance(at) < 90.0) { continue; }
        let settled = sim::names::pond_settled(s, b.id);
        entries.push((name, in_water.then_some(level), at, settled));
    }
    if name_alpha > 0.0 {
        for pond in &s.names.ponds {
            if pond.dam.is_none() || pond.name.is_empty() || seen_names.contains(&pond.name) { continue; }
            let wet_cells: Vec<Cell> = pond.cells().iter().copied().filter(|&c| wet(c)).collect();
            if wet_cells.is_empty() { continue; }
            let Some(mid) = water_anchor(&wet_cells) else { continue };
            let Some(at) = project_cell(mid, surface(mid)) else { continue };
            seen_names.insert(pond.name.clone());
            entries.push((Some(pond.name.clone()), None, at, pond.settled()));
        }
    }
    let pointed = in_water.then(|| hover.filter(|&c| wet(c)).map(surface)).flatten();
    let reference = if in_water && (pointed.is_some() || entries.iter().filter(|e| e.1.is_some()).count() >= 2) {
        pointed.or_else(|| entries.iter().filter_map(|e| e.1).reduce(f32::min))
    } else { None };
    let mut out = Vec::new();
    let mut pond_pts: Vec<Vec2> = Vec::new();
    for (name, level, at, settled) in entries {
        let show_name = name.as_deref().filter(|_| name_alpha > 0.0);
        let dz = level.zip(reference).map(|(l, r)| l - r);
        if show_name.is_none() && dz.is_none() { continue; }
        pond_pts.push(at);
        let mut wrap = VNode::new(Node { position_type: PositionType::Absolute, left: Val::Px(at.x - 110.0), top: Val::Px(at.y - 18.0), width: Val::Px(220.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(3.0), ..default() });
        let mut ui = Ui::default();
        if let Some(name) = show_name {
            let (icon_col, text_col, bg_alpha, border_alpha) = if settled {
                (WATER.with_alpha(name_alpha), INK.with_alpha(name_alpha), 0.80 * name_alpha, 0.45 * name_alpha)
            } else {
                (MUTED.with_alpha(name_alpha * 0.75), MUTED.with_alpha(name_alpha * 0.85), 0.58 * name_alpha, 0.22 * name_alpha)
            };
            let pill = ui.row(5.0, |r| { r.icon(Icon::Drop, 12.0, icon_col); r.bold(name, 13.0, text_col); });
            pill.node.padding = UiRect::axes(Val::Px(9.0), Val::Px(3.0));
            pill.node.border = UiRect::all(Val::Px(1.0));
            pill.node.border_radius = BorderRadius::all(Val::Px(6.0));
            pill.bg(Color::srgba(0.07, 0.10, 0.14, bg_alpha)).border(BorderColor::all(WATER.with_alpha(border_alpha))).click_through();
        }
        if let Some(dz) = dz {
            let even = dz.abs() < 0.05;
            let lvl = ui.row(3.0, |r| {
                if !even { r.icon(if dz > 0.0 { Icon::Up } else { Icon::Down }, 12.0, if dz > 0.0 { ACCENT } else { WATER }); }
                r.bold(if even { "0 m".into() } else { format!("{} m", num(dz.abs())) }, 12.0, INK);
            });
            lvl.node.padding = UiRect::axes(Val::Px(7.0), Val::Px(3.0));
            lvl.skin(Skin::Plate).tip(Tip::name(if pointed.is_some() { "Pond level, against the water pointed at" } else { "Pond level, against the lowest pond" })).click_through();
        }
        wrap.children = ui.nodes;
        out.push(wrap);
    }
    if in_rafts {
        let mut service = Ui::default();
        let card = service.col(2.0, |u| {
            u.bold(format!("{} trips completed", s.run.raft_trips), 13.0, WATER);
            for raft in s.fleet.rafts.iter().filter(|r| r.hauler.is_some()).take(3) {
                let Some(sim::agents::Task::Raft { good, leg, .. }) = raft.hauler.and_then(|id| s.agents.get(id)).map(|a| &a.task) else { continue };
                let phase = match leg { 0..=1 => "Fetching", 2 => "Loading", 3 => "Sailing", 4 => "Unloading", _ => "Returning" };
                u.text(format!("Raft #{} · {phase} · {}", raft.id + 1, good.name()), 12.0, INK);
            }
            if let Some(f) = s.fleet.flows.last() {
                u.text(format!("Last unload · {:.0} {} at #{}", f.amount, f.good.name(), f.to.0), 12.0, GOOD);
            }
        });
        card.node.position_type = PositionType::Absolute;
        card.node.top = Val::Px(86.0);
        card.node.left = Val::Percent(40.0);
        card.node.padding = UiRect::all(Val::Px(6.0));
        card.skin(Skin::Plate).click_through();
        out.extend(service.nodes);
        let key = (s.instance, s.water.revision / 8, s.buildings.buildings.len(), s.fleet.rafts.len());
        if cache.key != Some(key) {
            cache.routes = channels(s);
            cache.connected = sim::raft_landing::connected_routes(s);
            cache.key = Some(key);
        }
        let routes = &cache.connected;
        let mut by_dir: std::collections::BTreeMap<(sim::ponds::PondId, sim::ponds::PondId), (sim::buildings::BuildingId, sim::buildings::BuildingId, Vec<(sim::buildings::Good, f32, u32)>)> = std::collections::BTreeMap::new();
        for f in sim::raft_landing::flow_edges(s) {
            let e = by_dir.entry((f.from_pond, f.to_pond)).or_insert((f.from, f.to, Vec::new()));
            e.2.push((f.good, f.amount, f.active));
        }
        let mut ranked: Vec<_> = by_dir.into_iter().collect();
        ranked.sort_by(|a, b| {
            let aa = a.1.2.iter().any(|g| g.2 > 0);
            let ba = b.1.2.iter().any(|g| g.2 > 0);
            let as_: f32 = a.1.2.iter().map(|g| g.1).sum();
            let bs_: f32 = b.1.2.iter().map(|g| g.1).sum();
            ba.cmp(&aa).then_with(|| bs_.total_cmp(&as_))
        });
        let mut placed: Vec<(Vec2, f32)> = pond_pts.into_iter().map(|p| (p, 150.0)).collect();
        for ((fp, tp), (from_id, to_id, goods)) in ranked.into_iter().take(8) {
            let mid_cell = s.fleet.route_paths.get(&(from_id, to_id))
                .or_else(|| s.fleet.route_paths.get(&(to_id, from_id)))
                .filter(|p| !p.is_empty())
                .map(|p| p[p.len() / 2])
                .or_else(|| routes.iter().find(|r| (r.from_pond == fp && r.to_pond == tp) || (r.from_pond == tp && r.to_pond == fp)).filter(|r| !r.cells.is_empty()).map(|r| r.cells[r.cells.len() / 2]))
                .or_else(|| {
                    let a = s.buildings.building(from_id)?.pos;
                    let b = s.buildings.building(to_id)?.pos;
                    Some(((a.0 + b.0) / 2, (a.1 + b.1) / 2))
                });
            let Some(mid) = mid_cell else { continue };
            let Some(base) = project_cell(mid, surface(mid)) else { continue };
            let half_w = 135.0;
            let mut at = base;
            for step in 0..14i32 {
                let dy = if step == 0 { 0.0 } else { ((step + 1) / 2) as f32 * 28.0 * if step % 2 == 1 { 1.0 } else { -1.0 } };
                let cand = Vec2::new(base.x, base.y + dy);
                if !placed.iter().any(|&(p, hw)| (p.x - cand.x).abs() < hw + half_w && (p.y - cand.y).abs() < 26.0) {
                    at = cand;
                    break;
                }
            }
            placed.push((at, half_w));
            let from_lbl = sim::ponds::pond_label(s, fp);
            let to_lbl = sim::ponds::pond_label(s, tp);
            let active = goods.iter().any(|g| g.2 > 0);
            let mut ui = Ui::default();
            let pill = ui.row(5.0, |r| {
                r.bold(format!("{from_lbl} → {to_lbl}"), 11.0, if active { INK } else { MUTED });
                for &(g, amt, act) in goods.iter().take(3) {
                    r.icon(good_icon(g), 12.0, good_color(g));
                    let lbl = if amt >= 0.5 { format!("{}", amt.round() as i64) } else if act > 0 { "live".into() } else { "0".into() };
                    r.bold(lbl, 11.0, good_color(g));
                }
            });
            pill.node.position_type = PositionType::Absolute;
            pill.node.left = Val::Px(at.x - 90.0);
            pill.node.top = Val::Px(at.y - 12.0);
            pill.node.padding = UiRect::axes(Val::Px(8.0), Val::Px(3.0));
            pill.node.border = UiRect::all(Val::Px(1.0));
            pill.node.border_radius = BorderRadius::all(Val::Px(6.0));
            pill.bg(Color::srgba(0.08, 0.08, 0.09, 0.88))
                .border(BorderColor::all(if active { GOOD.with_alpha(0.75) } else { WATER.with_alpha(0.55) }))
                .click_through();
            out.extend(ui.nodes);
        }
    }
    out
}

pub fn screen_pops(pops: &[super::Pop], now: f32) -> Vec<VNode> {
    pops.iter().filter_map(|p| match p.at { super::PopAt::Screen(at) => Some(pop_node(p, at, now)), _ => None }).collect()
}

fn pop_node(p: &super::Pop, at: Vec2, now: f32) -> VNode {
    let age = (now - p.born).max(0.0);
    let fade = (1.0 - age / super::POP_SECS).clamp(0.0, 1.0);
    let mut v = VNode::new(Node { position_type: PositionType::Absolute, left: Val::Px(at.x - 24.0), top: Val::Px(at.y - 20.0 - age * 16.0), padding: UiRect::axes(Val::Px(9.0), Val::Px(5.0)), ..row_node(5.0) });
    let mut ui = Ui::default();
    for (i, c) in &p.icons { ui.icon(*i, 16.0, c.with_alpha(fade)); }
    if !p.text.is_empty() { ui.bold(p.text.clone(), 13.0, INK.with_alpha(fade)); }
    v.children = ui.nodes;
    v.skin(Skin::Plate);
    v.skin = Some((Skin::Plate, Color::srgba(1.0, 1.0, 1.0, fade)));
    v
}

pub fn frame_target(cam: &Camera, gt: &GlobalTransform, win: Vec2, s: &sim::SimState, target: Vec3, p: Vec3) -> Option<Vec3> {
    let v = cam.world_to_viewport(gt, p).ok()?;
    if v.x > win.x * 0.15 && v.x < win.x * 0.72 && v.y > win.y * 0.08 && v.y < win.y * 0.78 { return None; }
    let ray = cam.viewport_to_world(gt, Vec2::new(win.x * 0.435, win.y * 0.43)).ok()?;
    let (_, hit, _) = crate::flow::ray_heightfield(ray.origin, *ray.direction, &s.height)?;
    let d = target - hit;
    Some(Vec3::new(p.x + d.x, target.y, p.z + d.z))
}

fn bed_y(s: &sim::SimState, x: f32, y: f32) -> f32 {
    height_at(&s.height, x, y) - crate::terrain_render::channel_cut(s, x.round() as i32, y.round() as i32)
}

#[derive(Resource, Default)]
pub struct WaterContours {
    key: Option<(u64, [usize; 4])>,
    stamps: Option<((u64, u64), (u64, u64))>,
    next_check: f32,
    segs: Vec<(Vec3, Vec3, Color)>,
}

fn draw_contours(g: &mut Gizmos, s: &sim::SimState, (tx, ty): (usize, usize), r: usize, now: f32, cache: &mut WaterContours) {
    let n = s.world.size;
    if n < 2 { return; }
    let snap = |v: usize| (v / 16) * 16;
    let r_snap = r.div_ceil(16) * 16;
    let x0 = snap(tx.saturating_sub(r_snap));
    let y0 = snap(ty.saturating_sub(r_snap));
    let x1 = (snap(tx + r_snap) + 16).min(n - 1);
    let y1 = (snap(ty + r_snap) + 16).min(n - 1);
    let win = [x0, y0, x1, y1];
    let stamps = (s.water.depth.stamp(), s.height.stamp());
    let moved = cache.key != Some((s.instance, win));
    if moved || (cache.stamps != Some(stamps) && now >= cache.next_check) {
        cache.key = Some((s.instance, win));
        cache.stamps = Some(stamps);
        cache.next_check = now + 0.25;
        cache.segs.clear();
        let depth = |x: usize, y: usize| s.water.depth.get(x, y).copied().unwrap_or(0.0);
        let line = Color::srgba(0.05, 0.18, 0.35, 0.55);
        let (near, max) = crate::terrain_render::flood_depths();
        let mut levels = vec![(crate::terrain_render::SHORE_DEPTH, Color::srgba(1.0, 1.0, 1.0, 0.9)), (sim::raft_landing::RAFT_DEPTH, line), (near, line), (max, line)];
        levels.extend(crate::terrain_render::DEPTH_BANDS.iter().map(|b| b.0).filter(|&d| d.is_finite() && d < near).map(|d| (d, line)));
        let point = |x: f32, y: f32| cell_world(&s.height, (x, y)).with_y(bed_y(s, x, y) + 0.05);
        for y in y0..y1 {
            for x in x0..x1 {
                let c = [depth(x, y), depth(x + 1, y), depth(x + 1, y + 1), depth(x, y + 1)];
                let low = c[0].min(c[1]).min(c[2].min(c[3]));
                let high = c[0].max(c[1]).max(c[2].max(c[3]));
                if low == high { continue; }
                let pos = [(x as f32, y as f32), (x as f32 + 1.0, y as f32), (x as f32 + 1.0, y as f32 + 1.0), (x as f32, y as f32 + 1.0)];
                for &(level, colour) in &levels {
                    if level <= low || level > high { continue; }
                    let mut hits = [Vec3::ZERO; 4];
                    let mut k = 0;
                    for e in 0..4 {
                        let (a, b) = (c[e], c[(e + 1) % 4]);
                        if (a < level) != (b < level) {
                            let t = (level - a) / (b - a);
                            let (pa, pb) = (pos[e], pos[(e + 1) % 4]);
                            hits[k] = point(pa.0 + (pb.0 - pa.0) * t, pa.1 + (pb.1 - pa.1) * t);
                            k += 1;
                        }
                    }
                    if k >= 2 { cache.segs.push((hits[0], hits[1], colour)); }
                    if k == 4 { cache.segs.push((hits[2], hits[3], colour)); }
                }
            }
        }
    }
    for &(a, b, colour) in &cache.segs {
        g.line(a, b, colour);
    }
}

fn footprint_outline(g: &mut Gizmos, s: &sim::SimState, b: &sim::buildings::Building, colour: Color) {
    let ((w, d), (x0, y0)) = (b.kind.spec().footprint, (b.pos.0 as f32, b.pos.1 as f32));
    let at = |x: f32, y: f32| cell_world(&s.height, (x, y)).with_y(height_at(&s.height, x, y) + s.water.depth.get(x.max(0.0) as usize, y.max(0.0) as usize).copied().unwrap_or(0.0) + 0.12);
    for i in 0..w { let x = x0 + i as f32; g.line(at(x, y0), at(x + 1.0, y0), colour); g.line(at(x, y0 + d as f32), at(x + 1.0, y0 + d as f32), colour); }
    for j in 0..d { let y = y0 + j as f32; g.line(at(x0, y), at(x0, y + 1.0), colour); g.line(at(x0 + w as f32, y), at(x0 + w as f32, y + 1.0), colour); }
}

fn surface_y(s: &sim::SimState, c: Cell) -> Option<f32> {
    let d = depth_at(s, c);
    (d > 0.02).then(|| s.height.get(c.0, c.1).copied().unwrap_or(0.0) + d)
}

fn cell_outline(g: &mut Gizmos, h: &sim::grid::HeightGrid, c: Cell, y: Option<f32>, colour: Color) {
    let (x, z) = (c.0 as f32, c.1 as f32);
    let pts: Vec<Vec3> = [(x, z), (x + 1.0, z), (x + 1.0, z + 1.0), (x, z + 1.0)].into_iter().map(|(a, b)| cell_world(h, (a, b)).with_y(y.unwrap_or(height_at(h, a, b)) + 0.08)).collect();
    for i in 0..4 { g.line(pts[i], pts[(i + 1) % 4], colour); }
}

fn area_outline(g: &mut Gizmos, h: &sim::grid::HeightGrid, a: sim::work::Area, colour: Color, surface: Option<&sim::SimState>) {
    let (x0, y0, x1, y1) = (a.min.0 as f32, a.min.1 as f32, a.max.0 as f32 + 1.0, a.max.1 as f32 + 1.0);
    for (from, to) in [((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))] {
        let p = |t: f32| {
            let q = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            let y = surface.and_then(|s| surface_y(s, (q.0 as usize, q.1 as usize))).unwrap_or(f32::NEG_INFINITY);
            cell_world(h, q).with_y(height_at(h, q.0, q.1).max(y) + 0.15)
        };
        for i in (0..24).step_by(2) { g.line(p(i as f32 / 24.0), p((i + 1) as f32 / 24.0), colour); }
    }
}

#[allow(clippy::too_many_arguments)]
fn dashed_ellipse(g: &mut Gizmos, h: &sim::grid::HeightGrid, at: (f32, f32), rx: f32, ry: f32, n: usize, lift: f32, colour: Color) {
    let p = |i: usize| {
        let t = i as f32 / n as f32 * std::f32::consts::TAU;
        let q = (at.0 + rx * t.cos(), at.1 + ry * t.sin());
        cell_world(h, q).with_y(height_at(h, q.0, q.1) + lift)
    };
    for i in (0..n).step_by(2) { g.line(p(i), p(i + 1), colour); }
}

fn draw_work_area(g: &mut Gizmos, h: &sim::grid::HeightGrid, a: sim::work::Area, round: bool, colour: Color) {
    if round {
        let (rx, ry) = ((a.max.0 - a.min.0) as f32 / 2.0 + 0.5, (a.max.1 - a.min.1) as f32 / 2.0 + 0.5);
        dashed_ellipse(g, h, ((a.min.0 + a.max.0) as f32 / 2.0 + 0.5, (a.min.1 + a.max.1) as f32 / 2.0 + 0.5), rx, ry, 96, 0.15, colour);
    } else {
        area_outline(g, h, a, colour, None);
    }
}

fn shown_lookouts(s: &sim::SimState, hud: &HudState, hover: Option<Cell>, sel: Selection, thing: Selection) -> Vec<((f32, f32), f32)> {
    let mut out: Vec<((f32, f32), f32)> = [match sel { Selection::Site(id) => Some(id), _ => None }, match thing { Selection::Site(id) => Some(id), _ => None }]
        .into_iter().flatten().filter_map(|id| s.buildings.building(id).filter(|b| b.kind.watches()).map(|b| (sim::predators::lookout_centre(b), sim::predators::lookout_sight(s, b)))).collect();
    if let (Some(kind), Some(c)) = (hud.tool.site_kind(), hover) && kind.watches() {
        let b = sim::buildings::Building::new(BuildingId(0), kind, build_logic::anchor(kind, c), sim::buildings::Status::Site);
        out.push((sim::predators::lookout_centre(&b), sim::predators::LOOKOUT_SIGHT));
    }
    out.dedup();
    out
}

#[allow(clippy::too_many_arguments)]
pub fn lookout_range(
    mut commands: Commands, sim: Res<Sim>, hud: Res<HudState>, hover: Res<Hover>, sel: Res<Selection>,
    mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>,
    mut shown: Local<Option<(Entity, (i32, i32, i32))>>,
) {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};
    let s = &sim.0;
    let want = shown_lookouts(s, &hud, hover.cell(), *sel, hover.thing).first().copied();
    let key = want.map(|(c, r)| ((c.0 * 2.0) as i32, (c.1 * 2.0) as i32, (r * 4.0) as i32));
    if shown.map(|x| x.1) == key && (key.is_none() || shown.is_some()) { return; }
    if let Some((e, _)) = shown.take() { commands.entity(e).despawn(); }
    let (Some((at, r)), Some(key)) = (want, key) else { return };
    let (h, rings, segs) = (&s.height, 24usize, 120usize);
    let ground = |q: (f32, f32)| cell_world(h, q).with_y(height_at(h, q.0, q.1) + s.water.depth.get(q.0.max(0.0) as usize, q.1.max(0.0) as usize).copied().unwrap_or(0.0).max(0.0) + 0.3);
    let mut pos = vec![ground(at).to_array()];
    for i in 1..=rings {
        let rr = r * i as f32 / rings as f32;
        for j in 0..segs { let t = j as f32 / segs as f32 * std::f32::consts::TAU; pos.push(ground((at.0 + rr * t.cos(), at.1 + rr * t.sin())).to_array()); }
    }
    let ring = |i: usize, j: usize| (1 + (i - 1) * segs + j % segs) as u32;
    let mut idx = Vec::new();
    for j in 0..segs { idx.extend([0, ring(1, j + 1), ring(1, j)]); }
    for i in 1..rings { for j in 0..segs { let (a, b, c, d) = (ring(i, j), ring(i, j + 1), ring(i + 1, j), ring(i + 1, j + 1)); idx.extend([a, b, c, b, d, c]); } }
    let n = pos.len();
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos).with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]).with_inserted_indices(Indices::U32(idx));
    let mat = materials.add(StandardMaterial { base_color: ACCENT.with_alpha(0.14), alpha_mode: AlphaMode::Blend, unlit: true, double_sided: true, cull_mode: None, depth_bias: 50.0, ..default() });
    *shown = Some((commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mat), Transform::default(), bevy::light::NotShadowCaster)).id(), key));
}

fn draw_sight(g: &mut Gizmos, s: &sim::SimState, drawn: Option<&BeaverDrawn>, hud: &HudState, hover: Option<Cell>, sel: Selection, thing: Selection) {
    let h = &s.height;
    let mut beavers: Vec<BeaverId> = [match sel { Selection::Beaver(b) => Some(b), _ => None }, match thing { Selection::Beaver(b) => Some(b), _ => None }].into_iter().flatten().collect();
    beavers.dedup();
    for b in beavers {
        if let Some(at) = beaver_at(s, drawn, b) {
            let r = sim::predators::beaver_sight(s, b);
            dashed_ellipse(g, h, at, r, r, ((r * 4.0) as usize).clamp(48, 400) & !1, 0.2, Color::WHITE.with_alpha(0.75));
        }
    }
    for w in s.predators.wolves.iter().filter(|w| sel == Selection::Wolf(w.id) || (w.seen && thing == Selection::Wolf(w.id))) {
        let r = w.kind.hunt_range();
        dashed_ellipse(g, h, w.pos, r, r, ((r * 4.0) as usize).clamp(48, 400) & !1, 0.2, Color::srgb(0.92, 0.36, 0.3));
    }
    for (at, r) in shown_lookouts(s, hud, hover, sel, thing) {
        let n = 360usize;
        let p = |i: usize, dr: f32| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            let q = (at.0 + (r + dr) * t.cos(), at.1 + (r + dr) * t.sin());
            cell_world(h, q).with_y(height_at(h, q.0, q.1) + s.water.depth.get(q.0.max(0.0) as usize, q.1.max(0.0) as usize).copied().unwrap_or(0.0).max(0.0) + 0.35)
        };
        for i in 0..n { for dr in [0.0, -0.3] { g.line(p(i, dr), p(i + 1, dr), ACCENT); } }
    }
}

pub fn current_colour(speed: f32) -> Color {
    let (slow, mid, fast) = (Vec3::new(0.05, 0.16, 0.4), Vec3::ONE, Vec3::new(1.0, 0.55, 0.15));
    let c = if speed < 0.3 { slow.lerp(mid, speed / 0.3) } else { mid.lerp(fast, ((speed - 0.3) / 0.7).min(1.0)) };
    Color::srgb(c.x, c.y, c.z)
}

#[derive(Default)]
pub struct CurrentCache {
    key: Option<(u64, i32, i32, i32)>,
    stamps: [(u64, u64); 2],
    next_check: f32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    ww: usize,
    field: Vec<Option<(Vec2, f32, u16)>>,
    open: Vec<u8>,
}

fn draw_currents(g: &mut Gizmos, s: &sim::SimState, (tx, ty): (f32, f32), distance: f32, now: f32, cache: &mut CurrentCache) {
    const MIN_DEPTH: f32 = 0.01;
    const SPREAD: u16 = 24;
    const OPEN: u8 = 4;
    let (h, n, r) = (&s.height, s.world.size as i32, (distance * 1.4).clamp(30.0, 120.0) as i32);
    let stride = if r <= 60 { 2 } else if r <= 95 { 3 } else { 4 };
    let (cx0, cy0) = (tx as i32, ty as i32);
    let wet = |x: i32, y: i32| s.water.depth.get(x as usize, y as usize).copied().unwrap_or(0.0) >= MIN_DEPTH;
    let key = (s.instance, cx0 / 8, cy0 / 8, r / 8);
    let stamps = [s.water.velocity.marked_stamp(), s.water.depth.marked_stamp()];
    if cache.key != Some(key) || (now >= cache.next_check && stamps != cache.stamps) {
        let ((x0, y0), (x1, y1)) = (((cx0 - r - 16).max(0), (cy0 - r - 16).max(0)), ((cx0 + r + 16).min(n), (cy0 + r + 16).min(n)));
        let (ww, wh) = ((x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize);
        let idx = |x: i32, y: i32| (y - y0) as usize * ww + (x - x0) as usize;
        let mut field: Vec<Option<(Vec2, f32, u16)>> = vec![None; ww * wh];
        let mut queue = VecDeque::new();
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some(v) = s.water.velocity.get(x as usize, y as usize).map(|v| Vec2::new(v.0, v.1)).filter(|v| v.length() > 1e-4) {
                    field[idx(x, y)] = Some((v.normalize(), v.length(), 0));
                    queue.push_back((x, y));
                }
            }
        }
        while let Some((x, y)) = queue.pop_front() {
            let Some((d, v, k)) = field[idx(x, y)].filter(|x| x.2 < SPREAD) else { continue };
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= x0 && ny >= y0 && nx < x1 && ny < y1 && wet(nx, ny) && field[idx(nx, ny)].is_none() {
                    field[idx(nx, ny)] = Some((d, v, k + 1));
                    queue.push_back((nx, ny));
                }
            }
        }
        let mut dist = vec![OPEN; ww * wh];
        let mut q = VecDeque::new();
        for y in y0..y1 { for x in x0..x1 { if !wet(x, y) { dist[idx(x, y)] = 0; q.push_back((x, y)); } } }
        let spread = |grid: &mut Vec<u8>, q: &mut VecDeque<(i32, i32)>, grow: bool| {
            while let Some((x, y)) = q.pop_front() {
                let k = grid[idx(x, y)];
                if (grow && k + 1 >= OPEN) || (!grow && k <= 1) { continue; }
                let next = if grow { k + 1 } else { k - 1 };
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx >= x0 && ny >= y0 && nx < x1 && ny < y1 && wet(nx, ny) {
                        let j = idx(nx, ny);
                        if (grow && grid[j] > next) || (!grow && grid[j] < next) { grid[j] = next; q.push_back((nx, ny)); }
                    }
                }
            }
        };
        spread(&mut dist, &mut q, true);
        let mut open = vec![0u8; ww * wh];
        for (i, &d) in dist.iter().enumerate() { if d >= OPEN { open[i] = OPEN; q.push_back(((i % ww) as i32 + x0, (i / ww) as i32 + y0)); } }
        spread(&mut open, &mut q, false);
        *cache = CurrentCache { key: Some(key), stamps, next_check: now + 0.2, x0, y0, x1, y1, ww, field, open };
    }
    let (x0, y0, x1, y1, ww) = (cache.x0, cache.y0, cache.x1, cache.y1, cache.ww);
    let idx = |x: i32, y: i32| (y - y0) as usize * ww + (x - x0) as usize;
    let current = |c: (i32, i32)| (c.0 >= x0 && c.1 >= y0 && c.0 < x1 && c.1 < y1).then(|| cache.field[idx(c.0, c.1)].map(|(d, v, k)| (d, v / (1.0 + k as f32)))).flatten();
    let surface = |p: (f32, f32)| {
        let c = (p.0.max(0.0) as usize, p.1.max(0.0) as usize);
        cell_world(h, p).with_y(h.get(c.0, c.1).copied().unwrap_or(0.0) + s.water.depth.get(c.0, c.1).copied().unwrap_or(0.0) + 0.15)
    };
    for y in ((cy0 - r).max(1)..(cy0 + r).min(n - 1)).filter(|y| y.rem_euclid(stride) == 0) {
        let shift = if (y / stride) % 2 == 1 { stride / 2 } else { 0 };
        for x in ((cx0 - r).max(1)..(cx0 + r).min(n - 1)).filter(|x| (x - shift).rem_euclid(stride) == 0) {
            if !wet(x, y) { continue; }
            let (i, j) = ((x - shift) / stride, y / stride);
            if x >= x0 && y >= y0 && x < x1 && y < y1 && cache.open[idx(x, y)] > 0 && (j % 3 != 0 || (i + j / 3) % 3 != 0) { continue; }
            let Some((mut dir, speed)) = current((x, y)) else { continue };
            let col = current_colour(speed);
            let mut p = (x as f32 + 0.5, y as f32 + 0.5);
            let mut tip = surface(p);
            let mut step = |d: Vec2, v: f32| {
                let delta = d * (0.8 + 0.6 * v.sqrt()).min(1.5);
                p = (p.0 + delta.x, p.1 + delta.y);
                let next = surface(p);
                g.line(tip, next, col);
                tip = next;
                (p.0 as i32, p.1 as i32)
            };
            let c = step(dir, speed);
            if let Some((d, v)) = current(c) && wet(c.0, c.1) {
                dir = d;
                step(dir, v);
            }
            let (d3, side) = (Vec3::new(dir.x, 0.0, dir.y), Vec3::new(-dir.y, 0.0, dir.x));
            g.line(tip, tip - d3 * 0.42 + side * 0.24, col);
            g.line(tip, tip - d3 * 0.42 - side * 0.24, col);
        }
    }
}

#[derive(Resource, Default)]
pub struct RaftRouteCache {
    key: Option<(u64, u64, usize, usize)>,
    routes: Vec<Channel>,
    connected: Vec<sim::raft_landing::ConnectedRoute>,
}

fn draw_directed_route(g: &mut Gizmos, lift: &dyn Fn(Cell, f32) -> Vec3, cells: &[Cell], dy: f32, side_off: f32, col: Color, step: usize) {
    if cells.len() < 2 { return; }
    let shifted: Vec<Vec3> = cells.iter().enumerate().map(|(i, &c)| {
        let prev = cells[i.saturating_sub(1)];
        let next = cells[(i + 1).min(cells.len() - 1)];
        let dx = next.0 as f32 - prev.0 as f32;
        let dz = next.1 as f32 - prev.1 as f32;
        let len = dx.hypot(dz).max(1e-3);
        let side = Vec3::new(-dz / len, 0.0, dx / len) * side_off;
        lift(c, dy) + side
    }).collect();
    for w in shifted.windows(2) {
        g.line(w[0], w[1], col);
    }
    if step == 0 { return; }
    let mut i = step / 2;
    while i + 1 < shifted.len() {
        let a = shifted[i];
        let b = shifted[i + 1];
        let d = (b - a).normalize_or_zero();
        if d.length_squared() > 0.5 {
            let side = Vec3::new(-d.z, 0.0, d.x);
            let tip = a.lerp(b, 0.65);
            g.line(tip, tip - d * 0.95 + side * 0.55, col);
            g.line(tip, tip - d * 0.95 - side * 0.55, col);
        }
        i += step;
    }
}

fn draw_raft_lens(g: &mut Gizmos, s: &sim::SimState, cache: &RaftRouteCache) {
    let h = &s.height;
    let lift = |c: Cell, dy: f32| {
        let d = depth_at(s, c).max(0.0);
        let g0 = s.height.get(c.0, c.1).copied().unwrap_or(0.0);
        cell_y(h, c, g0 + d + dy)
    };
    let pending = sim::economy::shipments(s);
    for r in &cache.connected {
        for a in pending.iter().filter(|a| (a.from == r.from && a.to == r.to) || (a.from == r.to && a.to == r.from)) {
            let mut cells = r.cells.clone();
            if a.from != r.from { cells.reverse(); }
            draw_directed_route(g, &lift, &cells, 0.30, -0.36, good_color(a.good), 5);
        }
        draw_directed_route(g, &lift, &r.cells, 0.22, 0.0, WATER.with_alpha(0.62), 0);
    }
    for r in &cache.routes {
        let n: usize = obstacles(s, &r.cells).iter().sum();
        let col = if n == 0 {
            GOOD.with_alpha(0.9)
        } else if n <= 5 {
            Color::srgba(0.88, 0.90, 0.28, 0.9)
        } else if n <= 15 {
            WARN.with_alpha(0.88)
        } else {
            BAD.with_alpha(0.82)
        };
        for w in r.cells.windows(2) {
            g.line(lift(w[0], 0.20), lift(w[1], 0.20), col);
        }
        for &bc in &r.cells {
            let Some(i) = blockage(s, bc) else { continue };
            let bcol = if i == 0 { WARN } else { BAD };
            cell_outline(g, h, bc, surface_y(s, bc), bcol);
        }
    }
    let mut lane_counts: std::collections::HashMap<(sim::ponds::PondId, sim::ponds::PondId), usize> = std::collections::HashMap::new();
    for f in sim::raft_landing::flow_edges(s) {
        let cells: Option<Vec<Cell>> = s.fleet.route_paths.get(&(f.from, f.to)).cloned()
            .or_else(|| s.fleet.route_paths.get(&(f.to, f.from)).map(|p| p.iter().rev().copied().collect()))
            .or_else(|| cache.connected.iter().find_map(|r| {
                if r.from_pond == f.from_pond && r.to_pond == f.to_pond { Some(r.cells.clone()) }
                else if r.from_pond == f.to_pond && r.to_pond == f.from_pond { Some(r.cells.iter().rev().copied().collect()) }
                else { None }
            }));
        let Some(cells) = cells else { continue };
        let lane = lane_counts.entry((f.from_pond, f.to_pond)).or_default();
        let off = 0.34 + *lane as f32 * 0.28;
        *lane += 1;
        let col = good_color(f.good).with_alpha(if f.active > 0 { 0.98 } else { 0.82 });
        draw_directed_route(g, &lift, &cells, 0.32 + *lane as f32 * 0.03, off, col, 6);
    }
    let active_col = Color::srgba(0.95, 1.0, 1.0, 0.95);
    for ag in s.agents.by_id.values() {
        if let sim::agents::Task::Raft { good, leg, .. } = ag.task
            && let Some(p) = &ag.path
        {
            let mut pts = vec![ag.cell];
            pts.extend(p.steps.iter().map(|s| s.0));
            let col = if leg <= 4 { good_color(good) } else { active_col.with_alpha(0.6) };
            draw_directed_route(g, &lift, &pts, 0.42, 0.0, col, 5);
        }
    }
    for raft in &s.fleet.rafts {
        let cargo = raft.hauler.and_then(|id| s.agents.get(id)).and_then(|a| a.load);
        double_ring(g, lift(raft.cell, 0.35), 0.7, 0.52, 0.04,
            cargo.map_or(if raft.hauler.is_some() { active_col } else { WATER }, |l| good_color(l.good)));
    }
    for b in s.buildings.buildings.iter().filter(|b| b.is_complete() && b.kind.docks_rafts()) {
        let ok = !sim::raft_landing::docks(s, b).is_empty();
        let ctr = (b.pos.0 + b.kind.spec().footprint.0 / 2, b.pos.1 + b.kind.spec().footprint.1 / 2);
        double_ring(g, lift(ctr, 0.3), 1.0, 0.82, 0.0, if ok { GOOD } else { WARN });
    }
}

#[derive(Default)]
pub struct Borders {
    homes: Vec<(sim::ponds::PondId, Cell)>,
    edges: Vec<(Cell, Cell, sim::ponds::PondId, sim::ponds::PondId)>,
}

impl Borders {
    fn draw(&mut self, g: &mut Gizmos, s: &sim::SimState, selected: sim::ponds::PondId) {
        if self.homes.iter().ne(s.ponds.anchors.values()) {
            self.homes = s.ponds.anchors.values().copied().collect();
            self.edges.clear();
            let n = s.world.size;
            for y in 0..n {
                for x in 0..n {
                    let p = s.ponds.cell_pond((x, y));
                    for (to, end) in [((x + 1, y), (x + 1, y + 1)), ((x, y + 1), (x + 1, y + 1))] {
                        if to.0 >= n || to.1 >= n { continue; }
                        let q = s.ponds.cell_pond(to);
                        if p != q { self.edges.push((to, end, p, q)); }
                    }
                }
            }
        }
        for &(a, b, p, q) in &self.edges {
            if !s.fog.explored(a) { continue; }
            let point = |c: Cell| {
                let pos = (c.0 as f32, c.1 as f32);
                cell_world(&s.height, pos).with_y(height_at(&s.height, pos.0, pos.1).max(surface_y(s, a).unwrap_or_default()) + 0.21)
            };
            g.line(point(a), point(b), if selected != sim::ponds::PondId::NONE && [p, q].contains(&selected) { ACCENT } else { WATER });
        }
        for (&home, &(id, at)) in &s.ponds.anchors {
            let color = if id == selected { ACCENT } else { WATER };
            let radius = if s.ponds.founding.get(&id) == Some(&home) { 2.8 } else { 1.8 };
            ring(g, cell_y(&s.height, at, works_top(s, at) + 0.2), radius, color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_world_overlay(mut g: Gizmos, time: Res<Time>, sim: Res<Sim>, hud: Res<HudState>, hover: Res<Hover>, sel: Res<Selection>, active: Res<super::ActiveLens>, orbit: Res<crate::camera::OrbitCamera>, drawn: Option<Res<BeaverDrawn>>, mut water_contours: ResMut<WaterContours>, mut currents: Local<CurrentCache>, mut borders: Local<Borders>, raft_cache: Res<RaftRouteCache>) {
    let (s, h, lens) = (&sim.0, &sim.0.height, active.0);
    if hud.borders || matches!(hud.tool, Tool::Found(..)) { borders.draw(&mut g, s, hud.selected_pond); }
    if let Some(p) = hud.probe.as_ref().filter(|p| p.instance == s.instance && p.lens == lens) {
        double_ring(&mut g, cell_y(h, p.cell, works_top(s, p.cell)), 0.72, 0.58, 0.05, WARN);
        if let Survey::Raft { approaches, .. } = &p.details {
            for &(_, cell, _) in approaches {
                if cell != p.cell { cell_outline(&mut g, h, cell, Some(works_top(s, cell)), WATER); }
            }
        }
    }
    let (tx, ty) = crate::flow::world_cell(h, orbit.target);
    let (utx, uty) = (tx.max(0.0) as usize, ty.max(0.0) as usize);
    if lens == MapLens::Water {
        draw_currents(&mut g, s, (tx, ty), orbit.distance, time.elapsed_secs(), &mut currents);
        let r = (orbit.distance * 1.4).clamp(30.0, 110.0) as usize;
        draw_contours(&mut g, s, (utx, uty), r, time.elapsed_secs(), &mut water_contours);
        let nearby = s.resources.in_area((utx.saturating_sub(r), uty.saturating_sub(r)), (utx + r, uty + r));
        for d in nearby.filter(|d| d.has_yield() && d.cell.0.abs_diff(utx) <= r && d.cell.1.abs_diff(uty) <= r && crate::terrain_render::underwater_deposit(s, d)) {
            let [cr, cg, cb] = crate::terrain_render::deposit_color(d.kind);
            cell_outline(&mut g, h, d.cell, Some(bed_y(s, d.cell.0 as f32 + 0.5, d.cell.1 as f32 + 0.5)), Color::srgb(cr, cg, cb));
        }
        let [fr, fg, fb] = crate::terrain_render::FLOODED;
        for b in s.buildings.buildings.iter().filter(|b| sim::buildings::flooded(b, &s.water.depth)) { footprint_outline(&mut g, s, b, Color::srgb(fr, fg, fb)); }
    } else if lens == MapLens::Deposits {
        for d in crate::terrain_render::shown_deposits(s).filter(|d| !d.kind.is_tree() && d.cell.0.abs_diff(utx) <= 40 && d.cell.1.abs_diff(uty) <= 40) {
            let depth = s.water.depth.get(d.cell.0, d.cell.1).copied().unwrap_or(0.0);
            let [cr, cg, cb] = crate::terrain_render::deposit_color(d.kind);
            cell_outline(&mut g, h, d.cell, (depth > 0.03).then(|| h.get(d.cell.0, d.cell.1).copied().unwrap_or(0.0) + depth), Color::srgb(cr, cg, cb));
        }
    } else if lens == MapLens::Rafts {
        draw_raft_lens(&mut g, s, &raft_cache);
    } else if lens == MapLens::Erosion {
        let [sr, sg, sb] = crate::terrain_render::EROSION_SCOUR_COL;
        let col = Color::srgb(sr, sg, sb);
        for wf in &s.water.env.water.waterfalls {
            if wf.landing_x.abs_diff(utx) <= 80 && wf.landing_y.abs_diff(uty) <= 80 {
                let c = (wf.landing_x, wf.landing_y);
                double_ring(&mut g, cell_at(h, c, 0.2), 0.72, 0.52, 0.04, col);
            }
        }
    }
    if let Some(c) = hover.works_cell {
        let at = cell_y(h, c, works_top(s, c) + 0.06);
        ring(&mut g, at, 0.55, Color::WHITE.with_alpha(0.95));
        ring(&mut g, at, 0.48, Color::WHITE.with_alpha(0.6));
    }
    if let Selection::Site(id) = *sel {
        if let Some(b) = s.buildings.building(id) {
            if let Some(d) = b.dam.as_deref() {
                draw_dam(&mut g, s, &hud, b.id, d);
            } else if let Some(k) = b.canal.as_deref() {
                if b.kind.excavation().is_some_and(|e| e.shape == sim::content::DigShape::Rect) {
                    for c in &k.cells {
                        cell_outline(&mut g, h, c.cell, Some(works_top(s, c.cell) + 0.04), WATER.with_alpha(0.75));
                    }
                } else {
                    draw_canal(&mut g, s, &hud, b.id, k);
                }
            } else {
                for c in b.cells() { cell_outline(&mut g, h, c, surface_y(s, c), SELECT); }
                if let Some(a) = s.work.place(id).and_then(|p| p.area) { draw_work_area(&mut g, h, a, b.kind.row().round_area, SELECT); }
            }
        }
    }
    if let Selection::Field(fid) = *sel {
        if let Some(f) = s.fields.get(fid) {
            for fc in &f.cells { cell_outline(&mut g, h, fc.cell, surface_y(s, fc.cell), SELECT); }
        }
    }
    if let Selection::Animal(id) = *sel {
        if let Some(a) = s.wildlife.get(id) { double_ring(&mut g, cell_world(h, a.pos).with_y(height_at(h, a.pos.0, a.pos.1) + 0.15), 0.6, 0.53, 0.0, SELECT); }
    }
    if let Selection::Tree(id) = *sel {
        if let Some(r) = s.resources.get(id) { double_ring(&mut g, cell_at(h, r.cell, 0.15), 0.55, 0.48, 0.0, SELECT); }
    }
    if hud.tool == Tool::None {
        let hover_col = Color::WHITE.with_alpha(0.8);
        match hover.thing {
            Selection::Tree(id) => if let Some(r) = s.resources.get(id) { ring(&mut g, cell_at(h, r.cell, 0.15), if r.kind.is_tree() || r.kind.is_felled() { 0.6 } else { 0.45 }, hover_col); }
            Selection::Beaver(id) => if let Some(w) = beaver_world(s, drawn.as_deref(), id) { ring(&mut g, w + Vec3::Y * 0.1, 0.45, hover_col); }
            Selection::Site(id) => if let Some(b) = s.buildings.building(id) { for c in b.cells() { cell_outline(&mut g, h, c, surface_y(s, c), hover_col); } }
            Selection::Field(fid) => if let Some(f) = s.fields.get(fid) { for fc in &f.cells { cell_outline(&mut g, h, fc.cell, surface_y(s, fc.cell), hover_col); } }
            _ => if let (Some(c), Selection::Cell(_)) = (hover.cell(), hover.order) { ring(&mut g, cell_at(h, c, 0.15), 0.4, hover_col); }
        }
        let picked = hud.selected_beavers(*sel);
        let mut drawn_areas = Vec::new();
        for id in picked {
            if let Some(area) = sim::agents::lodge_area(s, id) && !drawn_areas.contains(&area) {
                draw_work_area(&mut g, h, area, true, SELECT.with_alpha(0.55));
                drawn_areas.push(area);
            }
            let Some(ag) = s.agents.get(id) else { continue };
            if let Some(sim::agents::Assignment::Go(to)) = ag.assignment { double_ring(&mut g, cell_at(h, to, 0.15), 0.4, 0.3, 0.0, ACCENT); }
            let queued = ACCENT.with_alpha(0.7);
            let mut from = ag.assignment.and_then(|a| order_cell(s, a)).unwrap_or(ag.cell);
            for &order in &ag.queue {
                let Some(c) = order_cell(s, order) else { continue };
                g.line(cell_at(h, from, 0.15), cell_at(h, c, 0.15), queued);
                ring(&mut g, cell_at(h, c, 0.15), 0.3, queued);
                from = c;
            }
        }
    }
    match hud.tool {
        Tool::None | Tool::Opening(_, _) => {}
        Tool::Found(_, _, _, restore) => if let Some(cell) = hover.cell() {
            let kind = sim::buildings::BuildingKind::home();
            let pos = build_logic::anchor(kind, cell);
            let site = sim::expedition::site(s, pos, restore);
            let color = if site.is_ok() { GOOD } else { BAD };
            let cells = match site {
                Ok(Some(id)) => sim::agents::place_cells(s, id),
                _ => sim::buildings::Buildings::footprint(kind, pos),
            };
            for c in cells.into_iter().filter(|c| c.0 < s.world.size && c.1 < s.world.size) {
                cell_outline(&mut g, h, c, surface_y(s, c), color);
            }
            if let Some(area) = kind.work_area_at(pos) { draw_work_area(&mut g, h, area, true, color.with_alpha(0.65)); }
        }
        Tool::Place(kind) => match kind.placement() {
            sim::content::Placement::Site => if let Some(c) = hover.cell() {
                let pv = build_logic::site_preview(s, kind, c);
                if let Some(a) = kind.work_area_at(pv.pos) { draw_work_area(&mut g, h, a, kind.row().round_area, Color::WHITE.with_alpha(0.6)); }
                for &c in &pv.cells {
                    cell_outline(&mut g, h, c, None, if pv.is_valid() { Color::WHITE } else { BAD });
                    if !pv.is_valid() {
                        let p = |dx: f32, dz: f32| cell_world(h, (c.0 as f32 + 0.5 + dx, c.1 as f32 + 0.5 + dz)) + Vec3::Y * 0.1;
                        g.line(p(-0.35, -0.35), p(0.35, 0.35), BAD);
                        g.line(p(0.35, -0.35), p(-0.35, 0.35), BAD);
                    }
                }
            },
            sim::content::Placement::Line if kind.is_dam() => draw_line_ghost(&mut g, s, &hud, hover.cell()),
            sim::content::Placement::Line => draw_canal_ghost(&mut g, s, &hud, hover.cell()),
            sim::content::Placement::Rect => if let Some(cell) = hover.cell() {
                let a = hud.drag_from.unwrap_or(cell);
                let area = sim::work::Area { min: (a.0.min(cell.0), a.1.min(cell.1)), max: (a.0.max(cell.0), a.1.max(cell.1)) };
                let ok = hud.drag_from.is_none() || sim::canals::plan_area(s, kind, area).and_then(|p| sim::canals::check(&p)).is_ok();
                draw_work_area(&mut g, h, area, false, if ok { WATER } else { BAD });
            },
            sim::content::Placement::Field => {}
        },
        Tool::Field(sp) => {
            use sim::fields::CellFit;
            let r = sim::fields::FIELD_RANGE;
            for b in sim::fields::completed_seedbeds(s) {
                let (w, d) = b.kind.spec().footprint;
                let ctr = (b.pos.0 + w / 2, b.pos.1 + d / 2);
                dashed_ellipse(&mut g, h, (ctr.0 as f32 + 0.5, ctr.1 as f32 + 0.5), r as f32, r as f32, 96, 0.15, Color::WHITE.with_alpha(0.35));
            }
            if let Some(cell) = hover.cell() {
                let a = hud.drag_from.unwrap_or(cell);
                let area = sim::fields::box_area(a, cell);
                let (w, hh, cells) = sim::fields::box_cells(a, cell);
                let ok = hud.drag_from.is_none()
                    && sim::fields::cell_fit_any(s, sp, cell) != CellFit::Invalid
                    || sim::fields::check_box(s, sp, a, cell).is_ok();
                draw_work_area(&mut g, h, area, false, if ok { GOOD } else { BAD });
                if w * hh <= sim::fields::MAX_FIELD_CELLS {
                    let sb = sim::fields::seedbed_for_cells(s, &cells);
                    for c in cells {
                        let fit = sb.map_or(CellFit::Invalid, |id| sim::fields::cell_fit(s, id, sp, c));
                        let col = match fit {
                            CellFit::Ideal => GOOD,
                            CellFit::Workable => WARN,
                            CellFit::Invalid => BAD,
                        };
                        cell_outline(&mut g, h, c, surface_y(s, c), col);
                    }
                }
            }
        }
    }
    draw_sight(&mut g, s, drawn.as_deref(), &hud, hover.cell(), *sel, hover.thing);
    draw_dam_wear(&mut g, s);
}

fn shoreline(g: &mut Gizmos, h: &sim::grid::HeightGrid, cells: &[Cell], y: f32, col: Color) {
    let set: HashSet<Cell> = cells.iter().copied().collect();
    for &c in cells {
        for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
            if usize::try_from(c.0 as i64 + dx).ok().zip(usize::try_from(c.1 as i64 + dy).ok()).is_some_and(|n| set.contains(&n)) { continue; }
            let ((cx, cz), (ox, oz)) = ((c.0 as f32 + 0.5 + dx as f32 * 0.5, c.1 as f32 + 0.5 + dy as f32 * 0.5), (dy as f32 * 0.5, dx as f32 * 0.5));
            g.line(cell_world(h, (cx - ox * 0.6, cz - oz * 0.6)).with_y(y), cell_world(h, (cx + ox * 0.2, cz + oz * 0.2)).with_y(y), col);
        }
    }
}

fn draw_line_corners(g: &mut Gizmos, h: &sim::grid::HeightGrid, hud: &HudState, hover: Option<Cell>, double: bool) {
    for &c in &hud.corners {
        let p = cell_at(h, c, 0.15);
        if double { double_ring(g, p, 0.3, 0.22, 0.0, ACCENT); } else { ring(g, p, 0.3, ACCENT); }
    }
    match (hud.corners.last(), hover) {
        (Some(&last), Some(to)) if hud.drag_from.is_none() && last != to => {
            let (a, b) = (cell_at(h, last, 0.3), cell_at(h, to, 0.3));
            let n = ((a - b).length() * 2.0).ceil().max(1.0) as usize;
            for i in (0..n).step_by(2) { g.line(a.lerp(b, i as f32 / n as f32), a.lerp(b, ((i + 1) as f32 / n as f32).min(1.0)), Color::WHITE.with_alpha(0.45)); }
        }
        (None, Some(to)) => ring(g, cell_at(h, to, 0.15), 0.3, Color::WHITE.with_alpha(0.7)),
        _ => {}
    }
}

fn draw_line_ghost(g: &mut Gizmos, s: &sim::SimState, hud: &HudState, hover: Option<Cell>) {
    let h = &s.height;
    if let Some(pv) = hud.dam_preview() {
        if let Some(r) = hud.dam_settled().filter(|r| !r.water.flooded.is_empty()) {
            shoreline(g, h, &r.water.flooded, r.water.level + 0.06, FOAM);
            for &t in &r.trees { double_ring(g, cell_at(h, t, 0.25), 0.55, 0.5, 0.04, WATER); }
        }
        if let Some(r) = hud.dam_settled() {
            for b in r.drowned.iter().filter_map(|id| s.buildings.building(*id)) { footprint_outline(g, s, b, BAD); }
        }
        if let Some(c) = pv.spill_at.filter(|c| !hud.line.contains(c)) {
            ring(g, cell_y(h, c, pv.level.max(height_at(h, c.0 as f32 + 0.5, c.1 as f32 + 0.5)) + 0.1), 0.6, BAD);
        }
    }
    draw_line_corners(g, h, hud, hover, true);
}

fn draw_canal_ghost(g: &mut Gizmos, s: &sim::SimState, hud: &HudState, hover: Option<Cell>) {
    let h = &s.height;
    let square = |g: &mut Gizmos, c: Cell, r: f32, col: Color| {
        let p = cell_at(h, c, 0.12);
        let corners = [Vec3::new(-r, 0.0, -r), Vec3::new(r, 0.0, -r), Vec3::new(r, 0.0, r), Vec3::new(-r, 0.0, r)].map(|o| p + o);
        for i in 0..4 { g.line(corners[i], corners[(i + 1) % 4], col); }
    };
    match hud.canal_plan.as_ref().filter(|p| p.0 == hud.line).map(|p| &p.1) {
        Some(Ok(p)) => {
            for (i, c) in p.cells.iter().enumerate() {
                let d = p.expected.get(i).copied().unwrap_or(0.0);
                let col = if p.too_deep.contains(&c.cell) { BAD } else if d >= sim::canals::FLOAT_DEPTH { WATER } else if d >= sim::canals::WET_DEPTH { Color::srgb(0.6, 0.88, 0.92) } else { Color::srgb(0.85, 0.72, 0.52) };
                square(g, c.cell, 0.36, col);
                square(g, c.cell, 0.3, col);
            }
            double_ring(g, cell_at(h, p.gate, 0.2), 0.45, 0.38, 0.04, WOOD_LINE);
        }
        _ => for &c in &hud.line { square(g, c, 0.34, Color::WHITE.with_alpha(0.6)); },
    }
    draw_line_corners(g, h, hud, hover, false);
}

fn draw_dam_wear(g: &mut Gizmos, s: &sim::SimState) {
    let h = &s.height;
    for d in s.buildings.buildings.iter().filter_map(|b| b.dam.as_deref()) {
        let line: Vec<_> = d.line().collect();
        for w in line.windows(2) {
            if sim::dams::built(s, w[0].cell) <= 1e-3 || sim::dams::built(s, w[1].cell) <= 1e-3 {
                g.line(cell_at(h, w[0].cell, 0.95), cell_at(h, w[1].cell, 0.95), WOOD_LINE);
            }
        }
        let dir = Vec3::new(d.downstream.0 as f32, 0.0, d.downstream.1 as f32);
        let side = Vec3::new(-dir.z, 0.0, dir.x);
        for c in &d.cells {
            let built = sim::dams::built(s, c.cell);
            let integ = sim::dams::integrity(s, c.cell);
            if built <= 0.0 || integ >= 0.65 { continue; }
            let severity = ((0.65 - integ) / 0.65).clamp(0.0, 1.0);
            let col = if integ < 0.35 { BAD.with_alpha(0.85) } else { WATER.mix(&FOAM, 0.45).with_alpha(0.55 + 0.35 * severity) };
            let p = cell_at(h, c.cell, built * 0.65);
            let streams = if integ < 0.35 { 3 } else { 2 };
            for i in 0..streams {
                let k = (i as f32 - (streams - 1) as f32 * 0.5) * 0.28;
                let a = p + dir * 0.32 + side * k;
                let b = a + dir * (0.28 + 0.16 * severity) + side * k * 0.35 + Vec3::Y * (0.06 * severity);
                let foot = b + dir * 0.26 - Vec3::Y * (built * 0.62 + 0.08);
                g.line(a, b, col);
                g.line(b, foot, col);
            }
            if integ < 0.35 {
                ring(g, cell_at(h, c.cell, built + 0.08), 0.42, BAD.with_alpha(0.8));
            }
        }
    }
}

fn ring(g: &mut Gizmos, at: Vec3, r: f32, col: Color) {
    for i in 0..18 {
        let (a0, a1) = (i as f32 / 18.0 * std::f32::consts::TAU, (i + 1) as f32 / 18.0 * std::f32::consts::TAU);
        g.line(at + Vec3::new(r * a0.cos(), 0.0, r * a0.sin()), at + Vec3::new(r * a1.cos(), 0.0, r * a1.sin()), col);
    }
}

fn double_ring(g: &mut Gizmos, at: Vec3, r1: f32, r2: f32, dy: f32, col: Color) {
    ring(g, at, r1, col);
    ring(g, at + Vec3::Y * dy, r2, col);
}

fn draw_opening_cells(g: &mut Gizmos, s: &sim::SimState, hud: &HudState, id: BuildingId, cells: &[Cell]) {
    let Some((_, o)) = hud.opening().filter(|p| p.0 == id) else { return };
    let h = &s.height;
    for &c in cells {
        if super::works::opening_fits(s, id, c, o).is_ok() {
            cell_outline(g, h, c, Some(works_top(s, c) + 0.1), GOOD);
            cell_outline(g, h, c, Some(works_top(s, c) + 0.14), GOOD.with_alpha(0.6));
        } else {
            cell_outline(g, h, c, Some(works_top(s, c) + 0.1), Color::WHITE.with_alpha(0.15));
        }
    }
}

fn draw_canal(g: &mut Gizmos, s: &sim::SimState, hud: &HudState, id: BuildingId, k: &sim::canals::Canal) {
    let h = &s.height;
    for c in &k.cells {
        let picked = hud.dam_cells.contains(&c.cell);
        cell_outline(g, h, c.cell, Some(works_top(s, c.cell) + if picked { 0.12 } else { 0.04 }), if picked { SELECT } else { WATER.with_alpha(0.75) });
    }
    let route: Vec<Cell> = k.route().map(|c| c.cell).collect();
    draw_opening_cells(g, s, hud, id, &route);
    let end = k.end();
    let at = cell_y(h, end, works_top(s, end) + 0.08);
    for r in [0.34, 0.28, 0.12] { ring(g, at, r, ACCENT); }
}

fn draw_dam(g: &mut Gizmos, s: &sim::SimState, hud: &HudState, id: BuildingId, d: &sim::dams::Dam) {
    let h = &s.height;
    let line: Vec<Cell> = d.line().map(|c| c.cell).collect();
    for w in line.windows(2) {
        for k in 0..4 {
            let off = Vec3::new(0.0, k as f32 * 0.04, (k as f32 - 1.5) * 0.06);
            let a = cell_y(h, w[0], works_top(s, w[0])) + off;
            let b = cell_y(h, w[1], works_top(s, w[1])) + off;
            g.line(a, b, ACCENT.with_alpha(0.85));
        }
    }
    for c in &d.cells {
        if sim::dams::built(s, c.cell) > 0.0 && sim::dams::integrity(s, c.cell) < sim::dams::REPAIR_BELOW {
            double_ring(g, cell_y(h, c.cell, works_top(s, c.cell)), 0.62, 0.56, 0.04, BAD);
        }
        if hud.dam_cells.contains(&c.cell) { cell_outline(g, h, c.cell, Some(works_top(s, c.cell) + 0.12), SELECT); }
    }
    draw_opening_cells(g, s, hud, id, &line);
    for &end in [line.first(), line.last()].into_iter().flatten() {
        let at = cell_y(h, end, works_top(s, end) + 0.08);
        for r in [0.34, 0.28, 0.12] { ring(g, at, r, ACCENT); }
    }
    if let Some(sim::dams::Spill::Around(cell)) = d.pond.as_ref().map(|p| p.spill) {
        cell_outline(g, h, cell, Some(works_top(s, cell)), WARN);
    }
    if let Some(p) = &d.pond { shoreline(g, h, &p.flooded, p.full_level + 0.05, WATER.with_alpha(0.8)); }
    if let Some(ghost) = hud.dam_ghost.as_ref().filter(|g| g.key.1 == id) {
        for &c in &ghost.cells { cell_outline(g, h, c, Some(works_top(s, c) + 0.08), WOOD_LINE); }
    }
}

pub fn mood_icon(m: f32) -> (Icon, Color) {
    if m >= 0.66 { (Icon::MoodGood, GOOD) } else if m >= 0.4 { (Icon::MoodOk, WARN) } else { (Icon::MoodBad, BAD) }
}

fn env_lens_tip(s: &sim::SimState, lens: MapLens, (x, y): Cell) -> Tip {
    let n = s.world.size;
    if x >= n || y >= n { return Tip::default(); }
    let i = y * n + x;
    let env = &s.water.env;
    let d = s.water.depth.as_slice()[i];
    match lens {
        MapLens::Groundwater => {
            let gw = &env.groundwater;
            let moist = sim::forestry::moisture_at(s, (x, y)) * 100.0;
            let d_wt = (env.strata.z[i] - gw.head[i]).max(0.0);
            let fert = (sim::forestry::soil_fertility_at(s, (x, y)) * 100.0).clamp(0.0, 100.0);
            let mut tip = Tip::titled(Some((Icon::Irrigated, WATER)), "Groundwater");
            tip.push(TipLine::new("Moisture", format!("{moist:.0}%")).icon(Icon::Drop, if moist >= 55.0 { WATER } else { MUTED }));
            tip.push(TipLine::new("Water table", if d_wt <= 0.02 { "At surface".into() } else { format!("-{d_wt:.2} m") }).icon(Icon::ViewElevation, MUTED));
            tip.push(TipLine::new("Fertility", format!("{fert:.0}%")).icon(Icon::Plant, GOOD));
            if gw.spring_rate[i] > 1.0e-7 {
                tip.push(TipLine::new("Spring", "Seeping").icon(Icon::Rise, WATER));
            }
            if d > 0.01 {
                tip.push(TipLine::new("Surface depth", format!("{d:.2} m")).icon(Icon::Drop, WATER));
            }
            tip
        }
        MapLens::Soil => {
            let st = &env.strata;
            let tot = st.total_soil(i);
            let mut tip = Tip::titled(Some((Icon::Loam, MUD)), "Soil strata");
            tip.push(TipLine::new("Soil depth", if tot < 0.02 { "Bedrock".into() } else { format!("{tot:.2} m") }).icon(Icon::ViewElevation, MUTED));
            let act = st.active_thickness(i);
            if act > 1.0e-4 {
                let mut mats = [
                    ("Mud", st.active[3][i] / act),
                    ("Clay", st.active[2][i] / act),
                    ("Sand", st.active[1][i] / act),
                    ("Gravel", st.active[0][i] / act),
                ];
                mats.sort_by(|a, b| b.1.total_cmp(&a.1));
                for (name, f) in mats {
                    if f >= 0.03 {
                        tip.push(TipLine::new(name, format!("{:.0}%", f * 100.0)));
                    }
                }
            }
            let k = st.column_k_sat(i);
            let drain = if k >= 1.0e-3 { "Fast" } else if k >= 1.0e-4 { "Medium" } else if k >= 5.0e-6 { "Slow" } else { "Watertight" };
            tip.push(TipLine::new("Drainage", drain).icon(Icon::Drop, WATER));
            tip.push(TipLine::new("Fertility", format!("{:.0}%", sim::forestry::soil_fertility_at(s, (x, y)) * 100.0)).icon(Icon::Plant, GOOD));
            tip
        }
        MapLens::Erosion => {
            let dz_cm = (s.height.as_slice()[i] - s.world.height.as_slice()[i]) * 100.0;
            let tau = env.water.shear[i] + env.erosion.plunge_shear[i];
            let root = env.water.surface_mod[i].root_binding.max(1.0);
            let sed_mm = (env.erosion.sed[0][i] + env.erosion.sed[1][i] + env.erosion.sed[2][i] + env.erosion.sed[3][i]) * 1000.0;
            let mut tip = Tip::titled(Some((Icon::Push, WARN)), "Erosion & sediment");
            let chg = if dz_cm.abs() < 0.5 { "Unchanged".into() } else { format!("{dz_cm:+.1} cm") };
            let ccol = if dz_cm < -0.5 { BAD } else if dz_cm > 0.5 { WARN } else { MUTED };
            tip.push(TipLine::new("Bed change", chg).color(ccol));
            if d > 0.005 {
                let scouring = tau > env.critical_shear(i);
                tip.push(TipLine::new("Shear", format!("{tau:.1} Pa ({})", if scouring { "scouring" } else { "stable" })).color(if scouring { BAD } else { GOOD }));
                if sed_mm >= 0.1 {
                    tip.push(TipLine::new("Suspended", format!("{sed_mm:.1} mm")).icon(Icon::Drop, WATER));
                }
            }
            tip.push(TipLine::new("Bank armor", if root >= 5.0 { format!("Armored (×{root:.0})") } else { format!("×{root:.1}") }).icon(Icon::Crest, if root >= 5.0 { GOOD } else { MUTED }));
            tip
        }
        _ => Tip::default(),
    }
}

pub fn cell_rows(s: &sim::SimState, (x, y): Cell) -> Vec<(Icon, Color, &'static str, String)> {
    let (h, d) = (s.height.get(x, y).copied().unwrap_or(0.0), s.water.depth.get(x, y).copied().unwrap_or(0.0));
    let asl = s.world.sea_level_m;
    let mut rows = vec![(Icon::ViewElevation, MUTED, "Elevation", format!("{:.1} m", h + asl))];
    if d > 0.01 {
        rows.push((Icon::Drop, WATER, "Depth", format!("{d:.2} m")));
        rows.push((Icon::Crest, WATER, "Level", format!("{:.2} m", h + d + asl)));
        let (vx, vy) = s.water.velocity.get(x, y).copied().unwrap_or((0.0, 0.0));
        let spd = vx.hypot(vy);
        if spd > 0.02 {
            rows.push((Icon::Push, WATER, "Current", format!("{spd:.2} m/s")));
        }
    }
    for role in sim::jobs::Job::all() {
        let Some(st) = role.strata() else { continue };
        let amt = sim::agents::strata_amount(s, (x, y), role);
        if amt > 0.05 {
            rows.push((good_icon(st.good), good_color(st.good), st.good.name(), num(amt)));
        }
    }
    rows
}

fn order_cell(s: &sim::SimState, order: sim::agents::Assignment) -> Option<Cell> {
    use sim::agents::Assignment;
    match order {
        Assignment::Go(c) => Some(c),
        Assignment::Resource(id, _) => s.resources.get(id).map(|r| r.cell),
        Assignment::Area(_, a) | Assignment::Strata(_, a) => Some(((a.min.0 + a.max.0) / 2, (a.min.1 + a.max.1) / 2)),
        Assignment::Work(b) | Assignment::Build(Some(b)) | Assignment::Mend(Some(b)) => s.buildings.building(b).map(|b| b.pos),
        Assignment::Mend(None) | Assignment::Build(None) | Assignment::Farm => None,
    }
}
