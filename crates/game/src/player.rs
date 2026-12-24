mod pilot;
mod view;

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
pub struct Pointer(Option<Cell>, Option<bool>);

pub fn pointer(
    mut point: ResMut<Pointer>,
    mut hover: ResMut<Hover>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut cursor: ResMut<hud::CursorUi>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::camera::MainCamera>>,
    scale: Res<UiScale>,
    sim: Res<Sim>,
) {
    if let Some((x, y)) = point.0 {
        let center = (x as f32 + 0.5, y as f32 + 0.5);
        let world = crate::flow::cell_world(&sim.0.height, center);
        if let Ok((cam, transform)) = cameras.single()
            && let Ok(pos) = cam.world_to_viewport(transform, world)
            && cam.logical_viewport_rect().is_some_and(|rect| rect.contains(pos))
        {
            hover.point = Some(((x, y), center));
            cursor.0 = Some(pos / scale.0);
        }
    }
    match point.1.take() {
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
    let distance = if hud.tool.is_line() || matches!(hud.tool, Tool::District(_)) {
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
    Balance(BuildingId),
    Supply(BuildingId),
    District(Cell, Cell),
    Cancel(BuildingId),
    Candidate(sim::society::RequestId),
    Leader(PondId, BeaverId),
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
    Place(Kind, Cell, Cell),
    Mouse(Cell, bool),
    ToolbarClick,
    Accept(sim::society::RequestId),
    Resume,
}

fn focus(a: Cell, b: Cell) -> H {
    H::GoTo(NoticeAt::Spot(((a.0 + b.0) as f32 * 0.5 + 0.5, (a.1 + b.1) as f32 * 0.5 + 0.5)))
}

fn place(q: &mut Steps, k: Kind, a: Cell, b: Cell, note: Option<String>) {
    q.push_back((1.6, Step::Place(k, a, b)));
    if let Some(text) = note {
        q.push_back((6., Step::Note(text)));
    }
    q.extend([(0.4, Step::Mouse(a, true)), (1.6, Step::Mouse(b, false))]);
    if a != b {
        q.push_back((1.8, Step::Button(H::ConfirmLine)));
    }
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
            Step::Show(b) => out.push(b),
            Step::Place(k,a,b) => {
                point.0 = Some(a);
                out.extend([focus(a,b), H::Pick(k)]);
            }
            Step::Button(b) => {
                if actions.iter().any(|a| *a == b) {
                    out.push(b);
                }
            }
            Step::ToolbarClick => {
                mouse.press(MouseButton::Left);
                mouse.release(MouseButton::Left);
            }
            Step::Mouse(c, down) => {
                if !down || (matches!(hud.tool, Tool::Place(_) | Tool::District(_)) && sim.0.fog.explored(c)) {
                    *point = Pointer(Some(c), Some(down));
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
                point.0 = None;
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
            let trial = k.docks_rafts() && view.link.is_some();
            place(q, k, a, b, trial.then(|| format!("Test landing at {}, {}  /  keep the freight route open\nCheck the gap to deep water before cutting a canal.", a.0, a.1)));
        }
        Move::District(a, b) => {
            out.extend([focus(a, b), H::DrawDistrict(None)]);
            point.0 = Some(a);
            p.next = now + 0.1;
            q.push_back((1.5, ToolbarClick));
            q.push_back((0.4, Mouse(a, true)));
            q.push_back((1.6, Mouse(b, false)));
        }
        Move::Adjust(pond, role, delta) => {
            out.extend([H::SelectPond(pond), H::Overlay(Some(Overlay::Colony(ColonyTab::Work)))]);
            q.push_back((1.4, Button(H::Cmd(sim::Command::AdjustRole { pond, role, delta }))));
            wait = 0.65;
        }
        Move::Leader(pond, id) => {
            out.extend([
                H::SelectPond(pond),
                H::Overlay(Some(Overlay::Colony(ColonyTab::Ponds))),
                H::TogglePondOptions(pond, hud::PondOptions::Leader),
            ]);
            q.push_back((2., Button(H::Cmd(sim::Command::SetPondLeader { pond, beaver: Some(id) }))));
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
        Move::Balance(id) | Move::Supply(id) => {
            out.push(H::GoTo(NoticeAt::Building(id)));
            let cmd = if matches!(action, Move::Balance(_)) {
                sim::Command::SetBalance { building: id, on: true }
            } else {
                sim::Command::PreparePond { store: id, on: true }
            };
            q.push_back((1.6, Button(H::Cmd(cmd))));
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
