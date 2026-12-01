use super::ui::{ACCENT, BARK, GROOVE};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::ui::{FocusPolicy, RelativeCursorPosition, UiGlobalTransform};
use bevy::window::PrimaryWindow;

pub const TRACK_W: f32 = 8.0;
const THUMB_W: f32 = 6.0;
const MIN_THUMB: f32 = 24.0;
const WHEEL_PX_PER_LINE: f32 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis { X, Y }

impl Axis {
    fn pick(self, v: Vec2) -> f32 { match self { Axis::X => v.x, Axis::Y => v.y } }
    fn get(self, p: &ScrollPosition) -> f32 { match self { Axis::X => p.x, Axis::Y => p.y } }
    fn set(self, p: &mut ScrollPosition, v: f32) { match self { Axis::X => p.x = v, Axis::Y => p.y = v } }
}

#[derive(Component, Clone, Copy)]
pub struct ScrollViewport { pub x: bool, pub y: bool }

impl ScrollViewport {
    pub const Y: Self = Self { x: false, y: true };
    fn allows(self, a: Axis) -> bool { match a { Axis::X => self.x, Axis::Y => self.y } }
}

#[derive(Component)]
pub struct ScrollTrack { pub target: Entity, pub axis: Axis }

#[derive(Component)]
pub struct ScrollThumb { pub target: Entity, pub axis: Axis }

#[derive(Clone, Copy)]
struct DragState { target: Entity, track: Entity, axis: Axis, grab_offset: f32 }

#[derive(Resource, Default)]
pub struct ScrollDrag(Option<DragState>);

pub fn bar_geometry(view: f32, content: f32, scroll: f32, track: f32) -> Option<(f32, f32, f32)> {
    let max_scroll = content - view;
    if view <= 1.0 || track <= 1.0 || max_scroll <= 1.5 { return None; }
    let thumb = ((view / content) * track).clamp(MIN_THUMB.min(track), track);
    let travel = (track - thumb).max(0.0);
    Some((thumb, (scroll.clamp(0.0, max_scroll) / max_scroll) * travel, max_scroll))
}

pub fn spawn_scrollbar(parent: &mut ChildSpawnerCommands, target: Entity, axis: Axis, start: f32, end: f32, edge: f32) {
    let (track_node, thumb_node) = match axis {
        Axis::Y => (
            Node { position_type: PositionType::Absolute, top: Val::Px(start), bottom: Val::Px(end), right: Val::Px(edge), width: Val::Px(TRACK_W), border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(TRACK_W * 0.5)), ..default() },
            Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), width: Val::Px(THUMB_W), height: Val::Px(MIN_THUMB), border_radius: BorderRadius::all(Val::Px(THUMB_W * 0.5)), ..default() },
        ),
        Axis::X => (
            Node { position_type: PositionType::Absolute, left: Val::Px(start), right: Val::Px(end), bottom: Val::Px(edge), height: Val::Px(TRACK_W), border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(TRACK_W * 0.5)), ..default() },
            Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), width: Val::Px(MIN_THUMB), height: Val::Px(THUMB_W), border_radius: BorderRadius::all(Val::Px(THUMB_W * 0.5)), ..default() },
        ),
    };
    parent
        .spawn((ScrollTrack { target, axis }, track_node, BackgroundColor(GROOVE), BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.08)), Interaction::default(), FocusPolicy::Block, super::Blocks, Visibility::Hidden))
        .with_children(|track| {
            track.spawn((ScrollThumb { target, axis }, thumb_node, BackgroundColor(BARK.with_alpha(0.84)), Interaction::default(), FocusPolicy::Block, super::Blocks));
        });
}

fn wheel_axis(viewports: &mut Query<(&ScrollViewport, &ComputedNode, &RelativeCursorPosition, &mut ScrollPosition)>, axis: Axis, delta: f32) -> bool {
    let mut best: Option<(f32, f32, Mut<ScrollPosition>)> = None;
    for (vp, computed, rel, pos) in viewports.iter_mut() {
        if !vp.allows(axis) || !rel.normalized.is_some_and(|p| p.x.abs() <= 0.5 && p.y.abs() <= 0.5) { continue; }
        let inv = computed.inverse_scale_factor();
        let max_scroll = (axis.pick(computed.content_size()) - axis.pick(computed.size())) * inv;
        if max_scroll <= 1.5 { continue; }
        let area = computed.size().x * computed.size().y;
        if best.as_ref().is_none_or(|b| area < b.0) { best = Some((area, max_scroll, pos)); }
    }
    let Some((_, max_scroll, mut pos)) = best else { return false };
    let next = (axis.get(&pos) + delta).clamp(0.0, max_scroll);
    axis.set(&mut pos, next);
    true
}

pub fn scroll_wheel(
    scroll: Res<AccumulatedMouseScroll>,
    keys: Res<ButtonInput<KeyCode>>,
    mut viewports: Query<(&ScrollViewport, &ComputedNode, &RelativeCursorPosition, &mut ScrollPosition)>,
) {
    if scroll.delta == Vec2::ZERO { return; }
    let scale = match scroll.unit { MouseScrollUnit::Line => -WHEEL_PX_PER_LINE, MouseScrollUnit::Pixel => -1.0 };
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let (dx, dy) = if shift && scroll.delta.x == 0.0 {
        (scroll.delta.y * scale, 0.0)
    } else {
        (scroll.delta.x * scale, scroll.delta.y * scale)
    };
    if dx != 0.0 { wheel_axis(&mut viewports, Axis::X, dx); }
    if dy != 0.0 && !wheel_axis(&mut viewports, Axis::Y, dy) {
        wheel_axis(&mut viewports, Axis::X, dy);
    }
}

fn apply_drag(axis: Axis, cp: Vec2, grab_offset: f32, track_comp: &ComputedNode, track_tf: &UiGlobalTransform, vp_comp: &ComputedNode, pos: &mut ScrollPosition) -> Option<f32> {
    let inv = vp_comp.inverse_scale_factor();
    let track_inv = track_comp.inverse_scale_factor();
    let view = axis.pick(vp_comp.size()) * inv;
    let content = axis.pick(vp_comp.content_size()) * inv;
    let track = axis.pick(track_comp.size()) * track_inv;
    let (thumb, _, max_scroll) = bar_geometry(view, content, axis.get(pos), track)?;
    let track_start_phys = axis.pick(track_tf.translation) - axis.pick(track_comp.size()) * 0.5;
    let local = (axis.pick(cp) - track_start_phys) * track_inv;
    let travel = (track - thumb).max(1.0);
    let offset = if grab_offset < 0.0 { thumb * 0.5 } else { grab_offset };
    axis.set(pos, ((local - offset) / travel).clamp(0.0, 1.0) * max_scroll);
    Some(thumb)
}

#[allow(clippy::too_many_arguments)]
pub fn scroll_drag(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut drag: ResMut<ScrollDrag>,
    thumbs: Query<(&ScrollThumb, &Interaction, &ComputedNode, &UiGlobalTransform, &ChildOf)>,
    tracks: Query<(Entity, &ScrollTrack, &Interaction, &ComputedNode, &UiGlobalTransform)>,
    mut viewports: Query<(&ComputedNode, &mut ScrollPosition), With<ScrollViewport>>,
) {
    let cursor_phys = windows.single().ok().and_then(|w| w.cursor_position().map(|p| p * w.scale_factor()));

    if mouse.just_pressed(MouseButton::Left) && let Some(cp) = cursor_phys {
        for (thumb, inter, thumb_comp, thumb_tf, parent) in &thumbs {
            if *inter != Interaction::None {
                let start_phys = thumb.axis.pick(thumb_tf.translation) - thumb.axis.pick(thumb_comp.size()) * 0.5;
                let grab_offset = (thumb.axis.pick(cp) - start_phys) * thumb_comp.inverse_scale_factor();
                drag.0 = Some(DragState { target: thumb.target, track: parent.parent(), axis: thumb.axis, grab_offset });
                break;
            }
        }
        if drag.0.is_none() {
            for (track_e, track, inter, track_comp, track_tf) in &tracks {
                if *inter != Interaction::None {
                    if let Ok((vp_comp, mut pos)) = viewports.get_mut(track.target)
                        && let Some(thumb) = apply_drag(track.axis, cp, -1.0, track_comp, track_tf, vp_comp, &mut pos)
                    {
                        drag.0 = Some(DragState { target: track.target, track: track_e, axis: track.axis, grab_offset: thumb * 0.5 });
                    }
                    break;
                }
            }
        }
    }

    if !mouse.pressed(MouseButton::Left) { drag.0 = None; return; }
    let (Some(state), Some(cp)) = (drag.0, cursor_phys) else { return };
    let (Ok((_, _, _, track_comp, track_tf)), Ok((vp_comp, mut pos))) = (tracks.get(state.track), viewports.get_mut(state.target)) else {
        drag.0 = None;
        return;
    };
    apply_drag(state.axis, cp, state.grab_offset, track_comp, track_tf, vp_comp, &mut pos);
}

pub fn sync_scrollbars(
    drag: Res<ScrollDrag>,
    mut viewports: Query<(&ComputedNode, &mut ScrollPosition), With<ScrollViewport>>,
    mut tracks: Query<(&ScrollTrack, &ComputedNode, &mut Visibility)>,
    mut thumbs: Query<(&ScrollThumb, &Interaction, &mut Node, &mut BackgroundColor)>,
) {
    let mut track_lens = std::collections::HashMap::new();
    for (track, track_comp, mut vis) in &mut tracks {
        let Ok((vp_comp, mut pos)) = viewports.get_mut(track.target) else {
            if *vis != Visibility::Hidden { *vis = Visibility::Hidden; }
            continue;
        };
        let inv = vp_comp.inverse_scale_factor();
        let view = track.axis.pick(vp_comp.size()) * inv;
        let content = track.axis.pick(vp_comp.content_size()) * inv;
        let track_len = (track.axis.pick(track_comp.size()) * track_comp.inverse_scale_factor()).max(view - 8.0);
        let cur = track.axis.get(&pos);
        if let Some((_, _, max_scroll)) = bar_geometry(view, content, cur, track_len) {
            let clamped = cur.clamp(0.0, max_scroll);
            if clamped != cur { track.axis.set(&mut pos, clamped); }
            if *vis != Visibility::Inherited { *vis = Visibility::Inherited; }
            track_lens.insert((track.target, track.axis), track_len);
        } else {
            if cur != 0.0 { track.axis.set(&mut pos, 0.0); }
            if *vis != Visibility::Hidden { *vis = Visibility::Hidden; }
        }
    }

    for (thumb, inter, mut node, mut bg) in &mut thumbs {
        let Some(&track_len) = track_lens.get(&(thumb.target, thumb.axis)) else { continue };
        let Ok((vp_comp, pos)) = viewports.get(thumb.target) else { continue };
        let inv = vp_comp.inverse_scale_factor();
        let view = thumb.axis.pick(vp_comp.size()) * inv;
        let content = thumb.axis.pick(vp_comp.content_size()) * inv;
        if let Some((len, start, _)) = bar_geometry(view, content, thumb.axis.get(&pos), track_len) {
            let (wl, ws) = (Val::Px(len), Val::Px(start));
            match thumb.axis {
                Axis::Y => {
                    if node.height != wl { node.height = wl; }
                    if node.top != ws { node.top = ws; }
                }
                Axis::X => {
                    if node.width != wl { node.width = wl; }
                    if node.left != ws { node.left = ws; }
                }
            }
        }
        let active = drag.0.is_some_and(|d| d.target == thumb.target && d.axis == thumb.axis) || *inter != Interaction::None;
        let want = if active { ACCENT } else { BARK.with_alpha(0.84) };
        if bg.0 != want { bg.0 = want; }
    }
}
