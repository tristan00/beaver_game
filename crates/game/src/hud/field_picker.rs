use super::panels::Ctx;
use super::ui::*;
use super::words::*;
use super::HudAction;
use crate::icons::Icon;
use bevy::prelude::*;
use sim::buildings::Good;
use sim::fields::{self, Species};
use sim::forestry::TreeStage;
use sim::plants::Habitat;

const PICKER_W: f32 = 720.0;

fn cell(w: f32) -> Node {
    Node { width: Val::Px(w), flex_shrink: 0.0, overflow: Overflow::clip(), ..row_node(4.0) }
}

fn header_row(u: &mut Ui, cols: &[(Icon, &str, f32)]) {
    u.row(6.0, |r| {
        for &(icon, label, w) in cols {
            r.node(cell(w), |h| {
                h.icon(icon, 13.0, MUTED);
                h.text(label, 11.0, MUTED);
            });
        }
    });
    u.rule();
}

fn habitat_label(h: Habitat) -> (&'static str, Color) {
    match h {
        Habitat::Upland => ("Upland", MUD),
        Habitat::Meadow => ("Meadow", GOOD),
        Habitat::Shore => ("Shore", WATER),
        Habitat::Water => ("Water", WATER),
    }
}

fn depth_label(min_d: f32, max_d: f32) -> String {
    if max_d <= 0.0 {
        "Dry".into()
    } else if min_d <= 0.0 {
        format!("≤ {} m", num(max_d))
    } else {
        format!("{}–{} m", num(min_d), num(max_d))
    }
}

pub fn screen(c: &Ctx) -> Vec<VNode> {
    let s = c.s;
    let (trees, land, water) = fields::flora_species(s);
    let plants: Vec<_> = land.into_iter().chain(water).collect();
    let wood_icon = good_icon(sim::resources::ResourceKind::felled().yields()[0]);
    let wood_col = good_color(sim::resources::ResourceKind::felled().yields()[0]);
    let food_icon = good_icon(Good::food());
    let food_col = good_color(Good::food());

    Ui::book_shell(
        PICKER_W,
        |r| {
            r.icon(Icon::Field, 18.0, ACCENT);
            r.bold("Plant a field", 15.0, INK);
            r.text("Click a species to draw a field", 12.0, MUTED);
            r.spacer();
            r.close_button(HudAction::Overlay(None), true);
        },
        |u| {
            if !trees.is_empty() {
                header_row(u, &[
                    (Icon::Tree, "Trees", 148.0),
                    (wood_icon, "Wood", 66.0),
                    (food_icon, "Bark", 62.0),
                    (Icon::Hourglass, "Growth", 72.0),
                    (Icon::Hammer, "Fell", 60.0),
                    (Icon::Drop, "Depth", 74.0),
                    (Icon::Seedbed, "Stock", 66.0),
                    (Icon::Seedling, "Wild", 58.0),
                ]);
                u.col(3.0, |rows| {
                    for (idx, t) in trees.iter().copied().enumerate() {
                        let sp = Species::Tree(t);
                        let spec = t.spec();
                        let (wood, bark) = TreeStage::Mature.fell_yield(t).map_or((0.0, 0.0), |(l, br, bk)| (l + br, bk));
                        let stock = s.fields.species_stock(sp);
                        let wild = fields::wild_count(s, sp);
                        let mature_days = sim::forestry::MATURE_AGE / spec.growth.max(0.01);
                        let tip = Tip::titled(Some((species_icon(sp), species_color(sp))), t.name())
                            .line("Mature in", days(mature_days))
                            .line("Mature wood", num(wood))
                            .line("Mature bark", if bark > 0.0 { num(bark) } else { "None".into() })
                            .line("In seedbeds", format!("{stock}"))
                            .line("Wild seedlings", format!("{wild}"));
                        let row = rows.node(
                            Node { padding: UiRect::axes(Val::Px(6.0), Val::Px(5.0)), border_radius: BorderRadius::all(Val::Px(5.0)), ..row_node(6.0) },
                            |r| {
                                r.node(cell(148.0), |x| {
                                    x.icon(species_icon(sp), 15.0, species_color(sp));
                                    x.bold(t.name(), 12.0, INK);
                                });
                                r.node(cell(66.0), |x| { x.bold(num(wood), 12.0, wood_col); });
                                r.node(cell(62.0), |x| {
                                    if bark > 0.0 { x.bold(num(bark), 12.0, food_col); } else { x.text("—", 12.0, MUTED); }
                                });
                                r.node(cell(72.0), |x| { x.text(format!("×{}", num(spec.growth)), 12.0, INK); });
                                r.node(cell(60.0), |x| { x.text(format!("×{}", num(spec.fell_work)), 12.0, MUTED); });
                                r.node(cell(74.0), |x| { x.text(format!("≤ {} m", num(spec.max_depth)), 12.0, WATER); });
                                r.node(cell(66.0), |x| { x.bold(format!("{stock}"), 12.0, if stock > 0 { GOOD } else { MUTED }); });
                                r.node(cell(58.0), |x| { x.bold(format!("{wild}"), 12.0, if wild > 0 { INK } else { WARN }); });
                            },
                        );
                        if idx % 2 == 1 { row.bg(FAINT); }
                        row.action(HudAction::StartField(sp)).tip(tip);
                    }
                });
            }
            if !trees.is_empty() && !plants.is_empty() {
                u.add(VNode::new(Node { height: Val::Px(10.0), ..default() }));
            }
            if !plants.is_empty() {
                header_row(u, &[
                    (Icon::Plant, "Plants", 148.0),
                    (Icon::ViewWorld, "Habitat", 66.0),
                    (food_icon, "Food", 62.0),
                    (Icon::Hourglass, "Regrow", 72.0),
                    (Icon::Winter, "Winter", 60.0),
                    (Icon::Drop, "Depth", 74.0),
                    (Icon::Seedbed, "Stock", 66.0),
                    (Icon::Seedling, "Wild", 58.0),
                ]);
                u.col(3.0, |rows| {
                    for (idx, p) in plants.iter().copied().enumerate() {
                        let sp = Species::Plant(p);
                        let spec = p.spec();
                        let (hab_name, hab_col) = habitat_label(spec.habitat);
                        let stock = s.fields.species_stock(sp);
                        let wild = fields::wild_count(s, sp);
                        let depth = depth_label(spec.min_depth, spec.max_depth);
                        let tip = Tip::titled(Some((species_icon(sp), species_color(sp))), p.name())
                            .line("Habitat", hab_name)
                            .line("Max food", num(spec.food))
                            .line("Regrowth", format!("+{}/d", num(spec.regrow)))
                            .line("Winter keep", format!("{:.0}%", spec.keep * 100.0))
                            .line("In seedbeds", format!("{stock}"))
                            .line("Wild plants", format!("{wild}"));
                        let row = rows.node(
                            Node { padding: UiRect::axes(Val::Px(6.0), Val::Px(5.0)), border_radius: BorderRadius::all(Val::Px(5.0)), ..row_node(6.0) },
                            |r| {
                                r.node(cell(148.0), |x| {
                                    x.icon(species_icon(sp), 15.0, species_color(sp));
                                    x.bold(p.name(), 12.0, INK);
                                });
                                r.node(cell(66.0), |x| { x.text(hab_name, 11.0, hab_col); });
                                r.node(cell(62.0), |x| { x.bold(num(spec.food), 12.0, food_col); });
                                r.node(cell(72.0), |x| { x.text(format!("+{}/d", num(spec.regrow)), 12.0, GOOD); });
                                r.node(cell(60.0), |x| { x.text(format!("{:.0}%", spec.keep * 100.0), 12.0, MUTED); });
                                r.node(cell(74.0), |x| { x.text(depth, 12.0, if spec.max_depth > 0.0 { WATER } else { MUTED }); });
                                r.node(cell(66.0), |x| { x.bold(format!("{stock}"), 12.0, if stock > 0 { GOOD } else { MUTED }); });
                                r.node(cell(58.0), |x| { x.bold(format!("{wild}"), 12.0, if wild > 0 { INK } else { WARN }); });
                            },
                        );
                        if idx % 2 == 1 { row.bg(FAINT); }
                        row.action(HudAction::StartField(sp)).tip(tip);
                    }
                });
            }
            if trees.is_empty() && plants.is_empty() {
                u.text("No species available on this map.", 12.0, MUTED);
            }
        },
    )
}
