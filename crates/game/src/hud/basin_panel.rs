use super::panels::Ctx;
use super::ui::*;
use super::words::*;
use super::works::{self, cap, DEEP, EARTH, SHALLOW, VIEW_W};
use super::{DamTab, HudAction};
use crate::flow::Selection;
use crate::icons::Icon;
use bevy::prelude::*;
use sim::basins::Basin;
use sim::buildings::BuildingId;

fn portrait(p: &mut Ui, dry: bool) {
    p.node(Node { width: Val::Px(42.0), height: Val::Px(42.0), overflow: Overflow::clip(), ..default() }, |p| {
        p.add(VNode::new(works::abs_box(0.0, 0.0, 42.0, 42.0))).bg(EARTH);
        p.add(VNode::new(Node { border_radius: BorderRadius::all(Val::Px(10.0)), ..works::abs_box(5.0, 8.0, 32.0, 26.0) }))
            .bg(if dry { MUD } else { DEEP });
        if !dry {
            p.add(VNode::new(works::abs_box(12.0, 20.0, 18.0, 2.0))).bg(SHALLOW.with_alpha(0.8));
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fix {
    None,
    Assign,
    Upkeep,
}

fn status(s: &sim::SimState, id: BuildingId, k: &Basin) -> (&'static str, Color, &'static str, Fix) {
    let waiting = sim::basins::has_work_for(s, id, false);
    if waiting && !works::has_builders(s, id) {
        return ("No diggers", WARN, "Excavation is waiting and nobody is on it", Fix::Assign);
    }
    if waiting {
        return ("Digging", WARN, "Diggers are excavating the pond", Fix::None);
    }
    match k.status.as_ref() {
        None => ("Dry", MUTED, "Connect a canal to fill this pond", Fix::None),
        Some(st) if st.wet == 0 => ("Dry", WARN, "Connect a canal from water to fill this pond", Fix::None),
        Some(st) if st.silted > 0 && !k.upkeep => ("Silting", WARN, "Silt is filling the basin and nobody clears it", Fix::Upkeep),
        Some(st) if st.wet * 2 < st.cells => ("Filling", WATER, "Water is entering the basin", Fix::None),
        Some(_) => ("Holding", GOOD, "Canal-fed pond holding water", Fix::None),
    }
}

fn face_button(s: &sim::SimState, r: &mut Ui, id: BuildingId) {
    let Some(b) = s.buildings.building(id) else { return };
    if b.pebbled {
        let slower = format!("{}× slower", num(sim::maintenance::lasts(b.kind, sim::maintenance::Refit::Facing)));
        r.stat(Icon::Pebbles, GOOD, "Lined", None, GOOD, Tip::name("Pebble-lined banks").line("Silts", slower));
    } else if s.maintenance.jobs.get(&id) == Some(&sim::maintenance::Refit::Facing) {
        r.small_button(Some(Icon::Pebbles), Some("Stop"), Some(HudAction::Cmd(sim::Command::Refit { building: id, refit: None })), Tip::name("Lining with pebbles").line("Stop", ""), Small::On);
    } else {
        let tip = super::inspect::refit_tip(b, sim::maintenance::Refit::Facing, "Line banks with pebbles", true);
        r.small_button(Some(Icon::Pebbles), Some("Line"), Some(HudAction::Cmd(sim::Command::Refit { building: id, refit: Some(sim::maintenance::Refit::Facing) })), tip, Small::Idle);
    }
}

fn history(u: &mut Ui, k: &Basin) {
    if k.history.is_empty() {
        u.icon(Icon::Hourglass, 14.0, MUTED).tip(Tip::name("No days recorded yet"));
        return;
    }
    let depth_top = k.history.iter().map(|h| h.mean_depth).fold(0.0, f32::max).max(0.5);
    let silt_top = k.history.iter().map(|h| h.silted).fold(0.0, f32::max).max(1.0);
    let (n, max) = (k.history.len(), sim::basins::HISTORY_DAYS);
    works::history_row(u, Icon::Drop, WATER, "Wet share", n, max, k.history.iter().map(|h| h.wet_share));
    works::history_row(u, Icon::Gauge, SHALLOW, "Mean depth", n, max, k.history.iter().map(|h| h.mean_depth / depth_top));
    works::history_row(u, Icon::Down, BAD, "Silted cells", n, max, k.history.iter().map(|h| h.silted / silt_top));
}

pub fn basin_panel(c: &Ctx, id: BuildingId, k: &Basin) -> VNode {
    let s = c.s;
    let health = sim::basins::health(s, k);
    let dry = k.status.as_ref().is_none_or(|st| st.wet == 0);
    let (word, col, why, fix) = status(s, id, k);
    let title = sim::names::pond_name(s, id).unwrap_or(sim::buildings::BuildingKind::basin().name());
    let silted = k.status.as_ref().map_or(0, |st| st.silted);
    let cond_tip = Tip::name("Condition").with_value(format!("{:.0}%", health * 100.0)).line("Silted cells", format!("{silted}"));
    works::works_panel(c, id, title, c.sel == Selection::Site(id), health, cond_tip, |p| portrait(p, dry), |u| {
        if c.hud.dam_tab == DamTab::History {
            history(u, k);
            return;
        }
        u.node(Node { width: Val::Px(VIEW_W), padding: UiRect::all(Val::Px(10.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() }, |box_ui| {
            box_ui.row(8.0, |r| {
                r.bold(word, 13.0, col).tip(Tip::name(word).line(why, ""));
                r.spacer();
                if let Some(st) = k.status.as_ref() {
                    r.text(format!("{}/{} wet", st.wet, st.cells), 12.0, WATER);
                    r.text(format!("{:.1} m", st.mean_depth), 12.0, INK);
                } else {
                    r.text(format!("{} cells", k.cells.len()), 12.0, MUTED);
                }
            });
            let done = k.cells.iter().filter(|c| c.done).count();
            box_ui.row(8.0, |r| {
                r.text("Excavated", 11.0, MUTED);
                r.ticks(done as f32 / k.cells.len().max(1) as f32, 10, 140.0, 10.0, ACCENT);
                r.spacer();
                r.bold(format!("{done}/{}", k.cells.len()), 11.0, INK);
            });
        }).bg(FAINT);
        u.row(6.0, |r| {
            let labour = sim::basins::deepen_labour(s, id);
            let (cost, action, tip) = match &labour {
                Ok(d) => (Some((Icon::Beaver, FUR, format!("{}d", d.ceil().max(1.0) as i64))), Some(HudAction::Cmd(sim::Command::DeepenBasin { basin: id })), Tip::name("Deepen").line("Dig the basin one step deeper", "").line("Beaver-days", num(*d))),
                Err(e) => (Some((Icon::Beaver, FUR, "-".into())), None, Tip::name("Deepen").line(cap(e), "")),
            };
            r.big_button(BigButton { icon: Icon::Down, word: "Deepen", cost, action, tip, hint: false, on: false });
        });
        if k.status.as_ref().is_some_and(|st| st.wet >= 4) {
            super::dam_panel::pond_resources_row(s, u, sim::ponds::PondId::of_dam(id));
        }
        super::costs::upkeep_row(c, u, id);
        let crew = sim::agents::builders_on(s, id);
        u.row(6.0, |r| {
            works::crew_button(r, crew, Icon::Beaver, "Diggers here", fix == Fix::Assign);
            works::upkeep_button(r, k.upkeep, HudAction::Cmd(sim::Command::SetUpkeep { building: id, on: !k.upkeep }), "Menders clear silt", fix == Fix::Upkeep);
            face_button(s, r, id);
            works::pause_button(r, s, id);
            r.spacer();
            let has_pond = k.status.as_ref().is_some_and(|st| st.wet >= 4);
            let ptip = if has_pond { Tip::name("Pond jobs & leader") } else { Tip::name("Pond jobs & leader").line("No pond yet", "") };
            r.pebble_opt(Icon::Drop, 12.0, has_pond.then_some(HudAction::ManagePond(sim::ponds::PondId::of_dam(id))), if has_pond { Peb::Idle } else { Peb::Faded }).tip(ptip);
            super::costs::page_button(c, r, id);
            works::remove_button(c, r, id);
        });
    })
}
