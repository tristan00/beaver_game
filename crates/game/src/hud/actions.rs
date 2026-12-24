use super::*;

pub(super) fn commit_line(sim: &mut sim::SimState, hud: &mut HudState) -> Option<BuildingId> {
    if hud.line.is_empty() || !hud.tool.is_line() { return None; }
    let cells = hud.line.clone();
    let command = match (hud.tool, hud.extending) {
        (Tool::Place(kind), Some(dam)) if kind.is_dam() => sim::Command::GrowDam { dam, growth: sim::DamGrowth::Extend, cells },
        (Tool::Place(_), Some(canal)) => sim::Command::GrowCanal { canal, growth: sim::CanalGrowth::Extend, cells },
        (Tool::Place(kind), None) => sim::Command::PlaceLine { kind, cells },
        _ => return None,
    };
    if !cmd(sim, hud, command) { return None; }
    let id = hud.extending.or_else(|| sim.buildings.buildings.last().map(|b| b.id));
    if hud.extending.is_none() {
        hud.undo.extend(id);
        hud.dam_cells.clear();
    }
    hud.finish_placement();
    id
}

pub(super) fn undo_last(sim: &mut sim::SimState, hud: &mut HudState, sel: &mut Selection) {
    while let Some(id) = hud.undo.pop() {
        let Some(b) = sim.buildings.building(id) else { continue };
        if b.is_complete() && !b.kind.is_waterworks() { continue; }
        let kind = b.kind;
        let stock: Vec<(sim::buildings::Good, f32)> = sim::buildings::Good::all().map(|g| (g, sim.buildings.stores.amount(g))).collect();
        match sim.apply(sim::Command::CancelSite { building: id }).map(|_| stock.iter().map(|(g, a)| (*g, sim.buildings.stores.amount(*g) - a)).collect::<Vec<_>>()) {
            Ok(back) => {
                clean_removed_site(sim, hud, sel, id);
                let refund = back.iter().filter(|a| a.1 > 0.05).max_by(|a, b| a.1.total_cmp(&b.1)).map(|a| format!("+{}", a.1.round() as i64));
                let icon2 = back.iter().filter(|a| a.1 > 0.05).max_by(|a, b| a.1.total_cmp(&b.1)).map(|a| (good_icon(a.0), good_color(a.0)));
                hud.msg = Some(Msg { icon: Some((Icon::Undo, INK)), icon2: icon2.or(Some((building_icon(kind), INK))), text: refund.unwrap_or_default() });
            }
            Err(e) => hud.say(Some((Icon::Undo, INK)), Some((Icon::Cross, BAD)), sim_error(&e.to_string())),
        }
        return;
    }
}

fn clean_removed_site(s: &sim::SimState, hud: &mut HudState, sel: &mut Selection, building: BuildingId) {
    if s.buildings.building(building).is_none() {
        hud.pinned.retain(|p| *p != Selection::Site(building) && !matches!(p, Selection::Field(fid) if s.fields.get(*fid).is_none()));
        hud.dam_cells.clear();
        if matches!(hud.tool, Tool::Field(_)) && sim::fields::completed_seedbeds(s).next().is_none() {
            hud.set_tool(Tool::None);
        }
        if *sel == Selection::Site(building) || matches!(*sel, Selection::Field(fid) if s.fields.get(fid).is_none()) {
            *sel = Selection::None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn button_actions(
    queue: Option<ResMut<crate::player::Buttons>>,
    q: Query<(&Interaction, &HudAction), Changed<Interaction>>,
    rq: Query<(&Interaction, &ui::RightAction)>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut sim: ResMut<Sim>,
    mut hud: ResMut<HudState>,
    mut clock: ResMut<SimClock>,
    mut flow: ResMut<Flow>,
    mut sel: ResMut<Selection>,
    mut lens: ResMut<MapLens>,
    mut orbit: ResMut<crate::camera::OrbitCamera>,
) {
    let now = time.elapsed_secs();
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let mut actions: Vec<HudAction> = q.iter().filter(|(i, _)| **i == Interaction::Pressed).map(|(_, a)| a.clone()).collect();
    if mouse.just_pressed(MouseButton::Right) {
        actions.extend(rq.iter().filter(|(i, _)| **i != Interaction::None).map(|(_, a)| a.0.clone()));
    }
    if let Some(mut queue) = queue { actions.append(&mut queue.0); }
    for a in actions {
        let s = &mut sim.0;
        match a {
            HudAction::Cmd(c) => {
                let clear_pair = matches!(c, sim::Command::PairBeavers { .. });
                let clear_migrate = matches!(c, sim::Command::MigrateFamily { .. });
                let close_cand = matches!(c, sim::Command::AnswerJoin { .. });
                let close_pond = matches!(c, sim::Command::SetPondDirective { .. } | sim::Command::SetPondLeader { .. });
                if cmd(s, &mut hud, c) {
                    if close_pond { hud.pond_options = None; }
                    if clear_pair { hud.pair_pick = None; }
                    if clear_migrate {
                        hud.migrate_pick = None;
                        if let Some(lodge) = hud.migrate_lodge.take() {
                            hud.set_overlay(Some(Overlay::Ledger(LedgerView::lodge(lodge))));
                        }
                    }
                    if close_cand && matches!(hud.detail(), Some(Detail::Candidate(_))) { hud.page_back(); }
                }
            }
            HudAction::Fix(fix, at) => match fix {
                Fix::Place(kind) => hud.set_tool(Tool::of(kind)),
                Fix::OpenJobs => hud.set_overlay(Some(Overlay::Colony(ColonyTab::Work))),
                Fix::InspectCandidate(id) => hud.set_overlay(Some(Overlay::Ledger(LedgerView::candidate(id)))),
                Fix::OpenBuilding { building } => {
                    if hud.ledger().is_some() { hud.set_overlay(None); }
                    hud.select_building(s, &mut sel, &mut flow, building);
                    if let Some(c) = at {
                        flow.focus = Some(cell_world(&s.height, (c.0 as f32 + 0.5, c.1 as f32 + 0.5)));
                    }
                }
                Fix::Focus => {
                    if let Some(c) = at {
                        flow.focus = Some(cell_world(&s.height, (c.0 as f32 + 0.5, c.1 as f32 + 0.5)));
                    }
                }
                f => {
                    if let Err(e) = sim::hud::apply_fix(s, f) {
                        hud.refuse(sim_error(&e));
                    }
                }
            },
            HudAction::CycleIdle => {
                if shift {
                    hud.set_overlay(Some(Overlay::Colony(ColonyTab::Work)));
                } else {
                    next_idle(s, &mut hud, &mut sel, &mut flow);
                }
            }
            HudAction::Pause => {
                clock.toggle_pause();
                hud.set_changed();
            }
            HudAction::Speed(sp) => {
                clock.pick_speed(sp);
                hud.set_changed();
            }
            HudAction::Pick(kind) if s.unlocked(kind).is_err() => {}
            HudAction::Pick(kind) => hud.pick_building(kind, &mut sel),
            HudAction::BuildCategory(cat) => {
                hud.build_cat = if hud.build_cat == Some(cat) { None } else { Some(cat) };
            }
            HudAction::CancelTool => hud.set_tool(Tool::None),
            HudAction::GrowDam(dam, growth) => {
                let cells = if growth == sim::DamGrowth::Raise { picks_on(s, dam, &hud.dam_cells) } else { Vec::new() };
                cmd(s, &mut hud, sim::Command::GrowDam { dam, growth, cells });
                hud.dam_cells.clear();
            }
            HudAction::Opening(dam, o) => {
                if hud.opening() == Some((dam, o)) {
                    hud.set_tool(Tool::None);
                } else {
                    hud.set_tool(Tool::Opening(dam, o));
                    hud.swallow_click();
                    hud.dam_cells.clear();
                    hud.select(&mut sel, Selection::Site(dam));
                    let mid = sim::dams::dam(s, dam).and_then(|d| d.line().nth(d.line().count() / 2).map(|c| c.cell))
                        .or_else(|| sim::canals::canal(s, dam).and_then(|k| k.route().nth(k.route().count() / 2).map(|c| c.cell)));
                    if let Some(mid) = mid {
                        let (vx, vy) = crate::flow::world_cell(&s.height, orbit.target);
                        if (vx - mid.0 as f32).hypot(vy - mid.1 as f32) > 24.0 {
                            flow.focus = Some(cell_world(&s.height, (mid.0 as f32 + 0.5, mid.1 as f32 + 0.5)));
                        }
                    }
                }
            }
            HudAction::GateChip(building, cell) => {
                hud.gate_sel = if hud.gate_sel == Some((building, cell)) { None } else { Some((building, cell)) };
                if hud.opening().is_some() { hud.set_tool(Tool::None); }
                flow.focus = Some(cell_world(&s.height, (cell.0 as f32 + 0.5, cell.1 as f32 + 0.5)));
            }
            HudAction::GrowCanal(canal, growth) => {
                if growth == sim::CanalGrowth::Extend {
                    if let Some(end) = sim::canals::canal(s, canal).map(|k| k.end()) {
                        let kind = s.buildings.building(canal).map_or_else(BuildingKind::canal, |b| b.kind);
                        hud.set_tool(Tool::Place(kind));
                        hud.extending = Some(canal);
                        hud.corners = vec![end];
                        hud.swallow_click();
                    }
                } else {
                    let cells = picks_on(s, canal, &hud.dam_cells);
                    cmd(s, &mut hud, sim::Command::GrowCanal { canal, growth, cells });
                    hud.dam_cells.clear();
                }
            }
            HudAction::DamCell(c) => {
                if let Some((id, o)) = hud.opening()
                    && let Some(cell) = super::works::opening_cell(s, id, c)
                {
                    super::works::place_opening(s, &mut hud, id, cell, o, shift);
                    continue;
                }
                match hud.dam_cells.iter().position(|x| *x == c) {
                    Some(i) => { hud.dam_cells.remove(i); }
                    None if shift => hud.dam_cells.push(c),
                    None => hud.dam_cells = vec![c],
                }
            }
            HudAction::DamTab(t) => hud.dam_tab = t,
            HudAction::ConfirmLine => {
                if let Some(id) = commit_line(s, &mut hud) {
                    hud.select(&mut sel, Selection::Site(id));
                }
            }
            HudAction::ToggleLenses => {
                hud.set_overlay(None);
                hud.lenses_open = !hud.lenses_open;
            }
            HudAction::Capacity(pid, wet) => {
                hud.capacity_detail = hud.capacity_detail.is_none_or(|(id, _)| id != pid).then_some((pid, wet));
            }
            HudAction::TraceApproach(_) | HudAction::TraceRaft(..) | HudAction::TraceSpill(_) | HudAction::RevisitProbe => {
                if a != HudAction::RevisitProbe {
                    let Some(probe) = world::Probe::new(s, a) else { continue };
                    hud.probe = Some(probe);
                }
                let Some(probe) = &mut hud.probe else { continue };
                *lens = probe.lens;
                flow.focus = Some(probe.focus(s, &mut orbit));
                let dam = probe.dam_id();
                hud.set_overlay(None);
                hud.follow = None;
                if let Some(id) = dam { hud.select(&mut sel, Selection::Site(id)); }
            }
            HudAction::SetLens(l) => {
                if hud.overlay.is_some() { hud.set_overlay(None); }
                hud.lenses_open = false;
                *lens = l;
                hud.set_changed();
            }
            HudAction::PathsOnly(r) => {
                hud.paths_only = if hud.paths_only == Some(r) { None } else { Some(r) };
            }
            HudAction::EcologyOnly(sp) => {
                hud.ecology_only = if hud.ecology_only == Some(sp) { None } else { Some(sp) };
            }
            HudAction::Overlay(o) => {
                if o.is_some() { hud.lenses_open = false; }
                hud.set_overlay(o);
            }
            HudAction::PageBack => hud.page_back(),
            HudAction::CloseWelcome => flow.welcome = false,
            HudAction::Kin(f) => hud.kin = f,
            HudAction::Span(sp) => hud.span = sp,
            HudAction::Sort(col) => {
                hud.sort = if hud.sort.0 == col { (col, !hud.sort.1) } else { (col, !matches!(col, BeaverCol::Pond | BeaverCol::Name | BeaverCol::Family | BeaverCol::Job | BeaverCol::Doing)) };
            }
            HudAction::Journal(open) => hud.journal_open = open,
            HudAction::JournalExpand(day, group) => {
                let key = (day, group);
                if !hud.journal_expanded.remove(&key) {
                    hud.journal_expanded.insert(key);
                }
            }
            HudAction::GoTo(at) => {
                if hud.ledger().is_some() { hud.set_overlay(None); }
                match at {
                    NoticeAt::Beaver(id) => hud.select_beaver(s, &mut sel, &mut flow, id),
                    NoticeAt::Building(id) => hud.select_building(s, &mut sel, &mut flow, id),
                    NoticeAt::Spot(p) => flow.focus = Some(cell_world(&s.height, p)),
                    NoticeAt::Wolf(fallback) => {
                        if let Some(to) = sim::predators::in_sight(s).or_else(|| sim::predators::last_seen(s)).or(fallback) {
                            flow.focus = Some(cell_world(&s.height, to));
                        }
                    }
                    NoticeAt::Pond(pid) => {
                        hud.selected_pond = pid;
                        if let Some(c) = sim::ponds::pond_focus(s, pid) {
                            flow.focus = Some(cell_world(&s.height, (c.0 as f32 + 0.5, c.1 as f32 + 0.5)));
                        }
                    }
                }
            }
            HudAction::SelectPond(pid) => {
                hud.selected_pond = pid;
                hud.pond_options = None;
            }
            HudAction::TogglePondOptions(pid, options) => {
                hud.pond_options = if hud.pond_options == Some((pid, options)) { None } else { Some((pid, options)) };
            }
            HudAction::PickPair(id) => {
                hud.pair_pick = if hud.pair_pick == id { None } else { id };
                if hud.pair_pick.is_some() && hud.colony() != Some(ColonyTab::Pairing) {
                    hud.set_overlay(Some(Overlay::Colony(ColonyTab::Pairing)));
                }
            }
            HudAction::PickMigrate(fid) => {
                hud.migrate_pick = if hud.migrate_pick == fid { None } else { fid };
            }
            HudAction::MigrateInto(lodge) => {
                hud.set_overlay(Some(Overlay::Colony(ColonyTab::Families)));
                hud.migrate_pick = None;
                hud.migrate_lodge = Some(lodge);
            }
            HudAction::ExileBeaver(beaver) => {
                if hud.exile_armed.is_some_and(|(b, t)| b == beaver && now - t <= super::REMOVE_ARM_SECS) {
                    hud.exile_armed = None;
                    if cmd(s, &mut hud, sim::Command::ExileBeaver { beaver }) {
                        hud.pinned.retain(|p| *p != Selection::Beaver(beaver));
                        if *sel == Selection::Beaver(beaver) { hud.clear_selection(&mut sel); }
                        if hud.detail() == Some(Detail::Beaver(beaver)) { hud.page_back(); }
                    }
                } else {
                    hud.exile_armed = Some((beaver, now));
                }
            }
            HudAction::BeaverFilter(f) => hud.beaver_filter = f,
            HudAction::LedgerPond(p) => hud.ledger_pond = p,
            HudAction::ToggleEmptyLodges => hud.only_empty_lodges = !hud.only_empty_lodges,
            HudAction::WorksTab(wt) => hud.works_tab = wt,
            HudAction::LodgeTab(lt) => hud.lodge_tab = lt,
            HudAction::OpenLodge(id, lt) => {
                hud.lodge_tab = lt;
                hud.set_overlay(Some(Overlay::Ledger(LedgerView::lodge(id))));
            }
            HudAction::ManagePond(pid) => {
                hud.selected_pond = pid;
                hud.set_overlay(Some(Overlay::Colony(ColonyTab::Ponds)));
            }
            HudAction::OpenWorks(id) => {
                hud.works_tab = match s.buildings.building(id) {
                    Some(b) if b.kind.is_dam() => WorksTab::Dams,
                    Some(b) if b.kind.is_canal() => WorksTab::Canals,
                    Some(b) if b.kind.docks_rafts() => WorksTab::Rafts,
                    _ => WorksTab::Buildings,
                };
                hud.set_overlay(Some(Overlay::Ledger(LedgerView::works(id))));
            }
            HudAction::OpenSupply(pid) => {
                hud.set_overlay(Some(Overlay::Colony(ColonyTab::Ponds)));
                hud.selected_pond = pid;
                hud.pond_options = Some((pid, super::PondOptions::Supply));
            }
            HudAction::OpenRafts => {
                hud.works_tab = WorksTab::Rafts;
                hud.set_overlay(Some(Overlay::Ledger(LedgerView::tab(LedgerTab::Works))));
            }
            HudAction::PlanFounding(plan) => {
                hud.set_overlay(Some(Overlay::Colony(ColonyTab::Ponds)));
                hud.founding = plan;
            }
            HudAction::Borders => {
                hud.borders = !hud.borders;
                hud.set_overlay(None);
                hud.swallow_click();
            }
            HudAction::ChooseShore(a, b, food, restore) => {
                hud.set_overlay(None);
                hud.build_cat = None;
                hud.clear_selection(&mut sel);
                hud.set_tool(Tool::Found(a, b, food, restore));
                hud.swallow_click();
            }
            HudAction::StartField(species) => {
                hud.set_overlay(None);
                hud.build_cat = BuildingKind::field().category();
                hud.set_tool(Tool::Field(species));
                hud.swallow_click();
            }
            HudAction::RemoveField(field) => {
                if cmd(s, &mut hud, sim::Command::RemoveField { field }) {
                    hud.pinned.retain(|p| *p != Selection::Field(field));
                    if *sel == Selection::Field(field) { hud.clear_selection(&mut sel); }
                }
            }
            HudAction::Follow(id) => hud.follow = if hud.follow == Some(id) { None } else { Some(id) },
            HudAction::Badge(key) => hud.open_badge = if hud.open_badge.as_ref() == Some(&key) { None } else { Some(key) },
            HudAction::SnoozeAlert(kind) => {
                hud.snooze_instance = s.instance;
                hud.snoozed.insert(kind, s.time_days + sim::calendar::SEASON_DAYS);
                if hud.open_badge.as_deref() == Some(format!("alert:{kind:?}").as_str()) {
                    hud.open_badge = None;
                }
            }
            HudAction::RestoreSnoozed => hud.snoozed.clear(),
            HudAction::ClearPicks => hud.dam_cells.clear(),
            HudAction::ClosePanel(p, selected) => {
                hud.pinned.retain(|x| *x != p);
                if selected {
                    hud.clear_selection(&mut sel);
                }
            }
            HudAction::RemoveSite(building, confirm) => {
                if !confirm || hud.remove_armed.is_some_and(|(b, t)| b == building && now - t <= super::REMOVE_ARM_SECS) {
                    hud.remove_armed = None;
                    cmd(s, &mut hud, sim::Command::CancelSite { building });
                    clean_removed_site(s, &mut hud, &mut sel, building);
                } else {
                    hud.remove_armed = Some((building, now));
                }
            }
            HudAction::Pin(p) => {
                if let Some(i) = hud.pinned.iter().position(|x| *x == p) {
                    hud.pinned.remove(i);
                } else {
                    hud.pinned.push(p);
                    if hud.pinned.len() > 3 {
                        hud.pinned.remove(0);
                    }
                }
            }
        }
    }
}

fn picks_on(s: &sim::SimState, id: sim::buildings::BuildingId, picks: &[Cell]) -> Vec<Cell> {
    let Some(b) = s.buildings.building(id) else { return Vec::new() };
    let on = |c: &Cell| b.dam.as_ref().is_some_and(|d| d.line().any(|x| x.cell == *c)) || b.canal.as_ref().is_some_and(|k| k.cells.iter().any(|x| x.cell == *c));
    picks.iter().copied().filter(|c| on(c)).collect()
}

fn cmd(s: &mut sim::SimState, hud: &mut HudState, c: sim::Command) -> bool {
    let order = match c {
        sim::Command::GrowDam { dam, growth, .. } => Some((dam, growth)),
        _ => None,
    };
    if let Err(e) = s.apply(c) {
        hud.refuse(sim_error(&e.to_string()));
        return false;
    }
    if let Some((id, growth)) = order {
        hud.dam_ghost = None;
        if let Some(pin) = &mut hud.probe { pin.ordered(s, id, growth); }
    }
    true
}
