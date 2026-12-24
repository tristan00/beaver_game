mod pilot;
mod variety;
mod view;

use variety::Action;

use crate::{
    camera::OrbitCamera,
    flow::{Flow, Selection},
    hud::{self, ColonyTab, Hover, HudAction as H, HudState, LedgerTab, LedgerView, MapLens, NoticeAt, Overlay, Tool},
    menu::Menu,
    sim_driver::{SimClock, Speed},
    state::Sim,
};
use bevy::prelude::*;
use sim::{
    buildings::{BuildingId, BuildingKind as Kind},
    colony::BeaverId,
    jobs::Job,
    ponds::PondId,
    water::Cell,
};

#[derive(Default, Resource)]
pub struct Buttons(pub Vec<H>);

#[derive(Default, Resource)]
pub struct Pointer {
    cell: Option<Cell>,
    left: Option<bool>,
    work: Option<BuildingId>,
}

pub fn pointer(
    mut point: ResMut<Pointer>,
    mut hover: ResMut<Hover>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut cursor: ResMut<hud::CursorUi>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::camera::MainCamera>>,
    scale: Res<UiScale>,
    sim: Res<Sim>,
) {
    let work = point.work.take();
    if let Some((x, y)) = point.cell {
        hover.point = None;
        hover.works_cell = None;
        let center = (x as f32 + 0.5, y as f32 + 0.5);
        let world = crate::flow::cell_world(&sim.0.height, center);
        if let Ok((cam, transform)) = cameras.single()
            && let Ok(pos) = cam.world_to_viewport(transform, world)
            && cam.logical_viewport_rect().is_some_and(|rect| rect.contains(pos))
        {
            hover.point = Some(((x, y), center));
            cursor.0 = Some(pos / scale.0);
            if let Some(id) = work && sim.0.fog.explored((x, y))
                && hud::pick(&sim.0, None, (x, y), center) == Selection::Site(id) {
                hover.order = Selection::Site(id);
                mouse.press(MouseButton::Right);
                mouse.release(MouseButton::Right);
            }
        }
    }
    match point.left.take() {
        Some(true) if hover.point.is_some() => mouse.press(MouseButton::Left),
        Some(false) => mouse.release(MouseButton::Left),
        _ => (),
    }
}

pub fn install(app: &mut App) {
    hud::connect_player(app);
    app.add_systems(PreUpdate, zoom.after(bevy::input::InputSystems));
    app.init_resource::<Buttons>()
        .init_resource::<Pointer>()
        .add_systems(PostStartup, start)
        .add_systems(Update, play.run_if(crate::recording::started).before(hud::HudSet));
}

fn zoom(
    mut wheel: ResMut<bevy::input::mouse::AccumulatedMouseScroll>,
    orbit: Res<OrbitCamera>,
    lens: Res<MapLens>,
    selection: Res<Selection>,
    hud: Res<HudState>,
    time: Res<Time>,
) {
    if hud.overlay.is_some() {
        return;
    }
    let distance = if hud.tool.is_line() {
        38.
    } else if *lens != MapLens::World {
        45.
    } else if matches!(*selection, Selection::Beaver(_)) && hud.tool == Tool::None {
        11.
    } else {
        20.
    };
    let lines = (distance / orbit.distance).ln() / 0.9f32.ln();
    if lines.abs() > 0.01 {
        wheel.unit = bevy::input::mouse::MouseScrollUnit::Line;
        wheel.delta.y = lines * (time.delta_secs() * 4.).min(1.);
    }
}

fn start(
    sim: Res<Sim>,
    mut flow: ResMut<Flow>,
    mut clock: ResMut<SimClock>,
    mut orbit: ResMut<OrbitCamera>,
    mut selection: ResMut<Selection>,
    mut menu: ResMut<Menu>,
) {
    crate::startflow::begin_play(&sim.0, &mut flow, &mut clock, &mut orbit, &mut selection);
    menu.screen = None;
}

enum Move {
    Build(Kind, Cell, Cell),
    Lodge(Cell, Option<(PondId, usize)>, String),
    Adjust(PondId, Job, i32),
    Repair(BuildingId),
    Explore(&'static str, Action),
    Cancel(BuildingId),
    Candidate(sim::society::RequestId),
    Visit(NoticeAt, MapLens),
    Ledger(LedgerTab),
    Housing(Option<(PondId, usize)>, Vec<(BeaverId, String)>),
    Recheck(bool),
    Routes(BuildingId, BuildingId, Option<BuildingId>),
    Trial(BuildingId, BuildingId, Option<BuildingId>, Option<(Cell, Cell)>),
}

type Steps = std::collections::VecDeque<(f32, Step)>;

#[derive(Default)]
struct Playback {
    last_review: f64,
    caption: Option<Entity>,
    pilot: pilot::Pilot,
    next: f32,
    steps: Steps,
}
enum Step {
    Note(String),
    Button(H),
    Show(H),
    Category(Kind),
    Mouse(Cell, bool),
    Work(BeaverId, BuildingId),
    ToolbarClick,
    Level(BuildingId, Cell),
    Harvest(sim::fields::HarvestAt),
    Accept(sim::society::RequestId),
    Resume,
}

fn focus(a: Cell, b: Cell) -> H {
    H::GoTo(NoticeAt::Spot(((a.0 + b.0) as f32 * 0.5 + 0.5, (a.1 + b.1) as f32 * 0.5 + 0.5)))
}

fn place(q: &mut Steps, k: Kind, a: Cell, b: Cell, note: Option<String>) {
    q.extend([(0.6, Step::Category(k)), (0.7, Step::Button(H::Pick(k))), (1.3, Step::Show(focus(a, b)))]);
    if let Some(text) = note {
        q.push_back((6., Step::Note(text)));
    }
    q.extend([(0.4, Step::Mouse(a, true)), (1.6, Step::Mouse(b, false))]);
    if Tool::Place(k).is_line() {
        q.push_back((1.8, Step::Button(H::ConfirmLine)));
    }
}

fn demonstrate(q: &mut Steps, action: Action) {
    use sim::Command as C;
    use Step::*;
    let site = |id| Show(H::GoTo(NoticeAt::Building(id)));
    let pond_panel = |id, panel| [(0.8, Show(H::ManagePond(id))), (1.4, Button(H::TogglePondOptions(id, panel)))];
    match action {
        Action::Order(cmd) => {
            match cmd {
                C::SetAutoAssign { pond, .. } => q.extend([
                    (0.4, Show(H::SelectPond(pond))), (1.1, Show(H::Overlay(Some(Overlay::Colony(ColonyTab::Work))))),
                ]),
                C::SetSupply { pond, .. } | C::SetPondProject { pond, .. } => q.push_back((1.6, Show(H::OpenSupply(pond)))),
                C::SetSuccessor { pond, .. } | C::SetPondLeader { pond, .. } => q.extend(pond_panel(pond, hud::PondOptions::Leader)),
                C::SetPondDirective { pond, .. } | C::SetRoutine { pond, .. } => q.extend(pond_panel(pond, hud::PondOptions::Directive)),
                C::MigrateFamily { lodge, .. } => q.extend([(1.2, site(lodge)), (1.3, Button(H::MigrateInto(lodge)))]),
                C::PairBeavers { a, .. } => q.extend([
                    (1.0, Show(H::Overlay(Some(Overlay::Colony(ColonyTab::Pairing))))),
                    (1.5, Button(H::PickPair(Some(a)))),
                ]),
                C::SetBalance { building, .. } | C::SetPaused { building, .. } | C::StaffBuilding { building, .. }
                | C::SetUpkeep { building, .. } | C::TransferBuilding { building, .. } | C::Refit { building, .. }
                | C::FillStore { store: building, .. } => q.push_back((1.6, site(building))),
                _ => return,
            }
            q.push_back((1.6, Button(H::Cmd(cmd))));
        }
        Action::Work(who, id, cell) => q.extend([
            (1.5, Show(H::GoTo(NoticeAt::Beaver(who)))), (0.4, Button(H::Follow(who))),
            (1.4, Show(focus(cell, cell))), (1.6, Work(who, id)),
        ]),
        Action::Found(a, b, food, cell) => {
            let plan = hud::Founding { food: 4, ..default() };
            let pair = hud::Founding { first: Some(a), ..plan };
            q.extend([
                (0.8, Show(H::Overlay(Some(Overlay::Colony(ColonyTab::Ponds))))),
                (1.2, Button(H::PlanFounding(Some(plan)))),
                (1.2, Button(H::PlanFounding(Some(pair)))),
            ]);
            if food != plan.food { q.push_back((0.6, Button(H::PlanFounding(Some(hud::Founding { food, ..pair }))))); }
            q.push_back((0.4, Button(H::ChooseShore(a, b, food, None))));
            draw(q, cell, cell);
        }
        Action::Plant(sp, a, b) => {
            q.extend([(0.6, Category(Kind::field())), (1.4, Button(H::Pick(Kind::field()))), (0.4, Button(H::StartField(sp)))]);
            draw(q, a, b);
            q.push_back((1.6, Harvest(if sp.is_tree() { sim::fields::HarvestAt::Early } else { sim::fields::HarvestAt::Full })));
        }
        Action::Dig(kind, a, b) => place(q, kind, a, b, None),
        Action::Opening(id, cell, kind) => {
            q.extend([(1.5, site(id)), (0.6, Button(H::Opening(id, kind)))]);
            draw(q, cell, cell);
        }
        Action::Level(id, cell) => q.extend([(1.2, site(id)), (0.9, Button(H::GateChip(id, cell))), (1.7, Level(id, cell))]),
        Action::Dam(id, growth) => q.extend([(1.5, site(id)), (1.8, Button(H::GrowDam(id, growth)))]),
        Action::Canal(id, growth) => q.extend([(1.5, site(id)), (1.8, Button(H::GrowCanal(id, growth)))]),
    }
}

fn draw(q: &mut Steps, a: Cell, b: Cell) {
    q.extend([(0.2, Step::ToolbarClick), (1.3, Step::Show(focus(a, b))),
        (0.7, Step::Mouse(a, true)), (1.7, Step::Mouse(b, false))]);
}

fn play(
    mut commands: Commands,
    journal: Res<hud::Notices>,
    time: Res<Time<Real>>,
    sim: Res<Sim>,
    problems: Res<hud::LastProblems>,
    hud: Res<HudState>,
    mut playback: Local<Playback>,
    mut buttons: ResMut<Buttons>,
    mut point: ResMut<Pointer>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    actions: Query<&H>,
    flow: Res<Flow>,
    selection: Res<Selection>,
) {
    let now = time.elapsed_secs();
    let p = &mut *playback;
    if now < 5. || now < p.next || crate::recording::end_reason(&sim.0).is_some() {
        return;
    }
    let out = &mut buttons.0;
    if flow.welcome {
        out.push(H::CloseWelcome);
    }
    if let Some((delay, step)) = p.steps.pop_front() {
        p.next = now + delay;
        if let Some(entity) = p.caption.take() {
            commands.entity(entity).despawn();
        }
        match step {
            Step::Note(text) => {
                p.caption = Some(commands.spawn((
                    Text::new(text), hud::font(16., true), TextColor(Color::WHITE),
                    Node {
                        position_type: PositionType::Absolute, left: percent(20), top: percent(13),
                        width: percent(60), padding: UiRect::all(px(10)), ..default()
                    },
                    GlobalZIndex(1100), BackgroundColor(Color::srgb(0.06, 0.13, 0.15)),
                    bevy::ui::FocusPolicy::Pass, Pickable::IGNORE,
                )).id());
            }
            Step::Show(b) => {
                if let H::GoTo(NoticeAt::Spot((x, y))) = b { point.cell = Some((x as usize, y as usize)); }
                out.push(b);
            }
            Step::Category(k) => {
                if let Some(cat) = k.category() && hud.build_cat != Some(cat) {
                    out.push(H::BuildCategory(cat));
                }
            }
            Step::Button(b) => {
                if matches!(b, H::GateChip(id, c) if hud.gate_sel == Some((id, c))) { return; }
                if actions.iter().any(|a| *a == b) {
                    out.push(b);
                } else {
                    p.steps.retain(|(_, step)| matches!(step, Step::Resume));
                }
            }
            Step::Work(who, id) => {
                if hud.tool == Tool::None && hud.selected_beavers(*selection) == [who] {
                    point.work = Some(id);
                }
            }
            Step::ToolbarClick => {
                mouse.press(MouseButton::Left);
                mouse.release(MouseButton::Left);
            }
            Step::Mouse(c, down) => {
                if !down || (matches!(hud.tool, Tool::Place(_) | Tool::Found(..) | Tool::Field(_) | Tool::Opening(..)) && sim.0.fog.explored(c)) {
                    point.cell = Some(c);
                    point.left = Some(down);
                }
            }
            Step::Level(id, at) => {
                if let Some(b) = actions.iter().find(|b| matches!(b, H::Cmd(sim::Command::SetGate { building, cell, setting: sim::GateSetting::Level(_) })
                    if *building == id && *cell == at)) { out.push(b.clone()); }
            }
            Step::Harvest(harvest) => {
                if let Selection::Field(field) = *selection {
                    let b = H::Cmd(sim::Command::SetFieldHarvest { field, harvest });
                    if actions.iter().any(|a| *a == b) { out.push(b); }
                }
            }
            Step::Accept(request) => {
                if let Some(a) = actions
                    .iter()
                    .find(|a| matches!(a, H::Cmd(sim::Command::AnswerJoin { id, answer: sim::society::Answer::Accept, .. }) if *id == request))
                {
                    out.push(a.clone());
                }
            }
            Step::Resume => {
                point.cell = None;
                out.extend([H::CancelTool, H::Overlay(None), H::Speed(Speed::X3)]);
            }
        }
        return;
    }
    let view = view::View::new(&sim.0, &problems.0);
    let action = p.pilot.decide(&view);
    let lens = match action {
        Move::Visit(_, lens) => lens,
        Move::Build(k, _, _) if k.docks_rafts() => MapLens::Rafts,
        _ => MapLens::World,
    };
    out.extend([H::SetLens(lens), H::Speed(Speed::X1)]);
    use Step::*;
    let mut wait = 2.;
    p.next = now + 1.6;
    let q = &mut p.steps;
    let ledger = |tab| H::Overlay(Some(Overlay::Ledger(LedgerView::tab(tab))));
    let ponds = |q: &mut Steps, capacity: Option<(PondId, usize)>| {
        q.push_back((2., Show(ledger(LedgerTab::Ponds))));
        if let Some((id, wet)) = capacity {
            q.push_back((5., Button(H::Capacity(id, wet))));
            q.push_back((0.3, Button(H::Capacity(id, wet))));
        }
    };
    match action {
        Move::Lodge(a, capacity, note) => {
            out.push(H::Pause);
            if capacity.is_some() {
                ponds(q, capacity);
                q.push_back((0.3, Show(H::Overlay(None))));
            }
            place(q, Kind::home(), a, a, Some(note));
        }
        Move::Build(k, a, b) => {
            p.next = now;
            let trial = k.docks_rafts() && !view.links.is_empty();
            place(q, k, a, b, trial.then(|| format!("Test landing at {}, {}  /  keep the freight route open\nCheck the gap to deep water before cutting a canal.", a.0, a.1)));
        }
        Move::Explore(why, action) => {
            let note = if let Action::Order(sim::Command::SetSupply { pond, good, policy }) = &action {
                format!("{why} · {}\n{} in store · {} {} · reserve {}", view.pond_name(*pond), view.local(*pond, *good), match policy.mode {
                    sim::economy::Mode::Retain => "Retain", sim::economy::Mode::Share => "Share", sim::economy::Mode::Import => "Import",
                }, good.name(), policy.reserve)
            } else { why.into() };
            q.push_back((2.3, Note(note)));
            demonstrate(q, action);
        }
        Move::Adjust(pond, role, delta) => {
            out.extend([H::SelectPond(pond), H::Overlay(Some(Overlay::Colony(ColonyTab::Work)))]);
            q.push_back((1.4, Button(H::Cmd(sim::Command::AdjustRole { pond, role, delta }))));
            wait = 0.65;
        }
        Move::Candidate(id) => {
            out.push(H::Overlay(Some(Overlay::Ledger(LedgerView::candidate(id)))));
            p.next = now + 3.;
            q.push_back((1.5, Accept(id)));
        }
        Move::Cancel(id) => {
            out.push(H::GoTo(NoticeAt::Building(id)));
            q.push_back((1., Button(H::RemoveSite(id, false))));
        }
        Move::Repair(building) => {
            out.push(H::GoTo(NoticeAt::Building(building)));
            if let Some(problem) = problems.0.iter().find(|p| p.fix == (sim::hud::Fix::RepairBuilding { building })) {
                q.push_back((1.5, Button(H::Fix(problem.fix, problem.focus))));
            }
        }
        Move::Visit(at, _) => {
            out.push(H::GoTo(at));
            wait = 5.;
        }
        Move::Ledger(tab) => {
            out.push(ledger(tab));
            p.next = now + 4.;
        }
        Move::Housing(capacity, moved) => {
            out.extend([H::Pause, H::Overlay(Some(Overlay::Colony(ColonyTab::Families)))]);
            p.next = now + 3.;
            q.push_back((3., Show(H::Overlay(Some(Overlay::Colony(ColonyTab::Pairing))))));
            q.push_back((4., Show(ledger(LedgerTab::Lodges))));
            ponds(q, capacity);
            if !moved.is_empty() {
                q.push_back((0.3, Show(H::Overlay(None))));
                q.push_back((5., Show(H::Journal(true))));
                for page in moved.chunks(4) {
                    let lines = page.iter()
                        .map(|(id, name)| view.outcome(*id, name, &journal.0, p.last_review))
                        .collect::<Vec<_>>();
                    q.push_back((7., Note(format!("Pilot household check  /  {} completed vacancies left\n{}", view.vacant, lines.join("\n")))));
                }
                q.push_back((0.3, Show(H::Journal(false))));
            }
            p.last_review = journal.1;
            for page in view.movers.chunks(6) {
                let names = page.iter().map(|m| m.1.as_str()).collect::<Vec<_>>().join(", ");
                q.push_back((5., Note(format!("Pilot forecast at age {}  /  up to {} homes\n{} completed vacancies colony-wide, {} unfinished\n{names}",
                    sim::colony::LEAVE_HOME_AGE_YEARS, view.movers.len(), view.vacant, view.pending))));
            }
            for page in view.habitats.chunks(4) {
                q.push_back((5., Note(format!("Pilot habitat check  /  include more wet cells to ease crowding\n{}", page.join("\n")))));
            }
        }
        Move::Recheck(added) => {
            out.extend([H::Pause, H::OpenRafts]);
            p.next = now + 5.;
            if !added {
                q.push_back((5., Note("No new canal confirmed. Recheck the existing obstruction.".into())));
            }
            q.push_back((10., Button(H::RevisitProbe)));
        }
        Move::Routes(a, b, shallow) | Move::Trial(a, b, shallow, _) => {
            out.extend([H::Pause, H::OpenRafts]);
            p.next = now + 5.;
            if let Some(id) = shallow {
                q.push_back((6., Button(H::TraceRaft(id, None))));
            }
            if let Move::Trial(_, _, _, cut) = action {
                if shallow.is_some() {
                    q.push_back((4., Show(H::OpenRafts)));
                }
                q.push_back((8., Button(H::TraceRaft(a, Some(b)))));
                if let Some((x, y)) = cut {
                    place(q, Kind::of("Canal"), x, y, Some(format!(
                        "Canal test  /  {}, {} to {}, {}\nRecheck the marked path after digging. Depth may still fall short.",
                        x.0, x.1, y.0, y.1
                    )));
                } else {
                    q.push_back((6., Note("No valid new short canal found from explored deep water across the marked gap.".into())));
                }
            } else {
                q.push_back((0.3, Show(H::SetLens(MapLens::Rafts))));
                q.push_back((3., Show(H::GoTo(NoticeAt::Building(a)))));
                q.push_back((4., Button(H::TraceRaft(a, Some(b)))));
            }
        }
    }
    q.push_back((wait, Resume));
}
