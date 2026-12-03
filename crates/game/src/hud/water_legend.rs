use super::ui::*;
use super::words::{num, species_color, species_icon};
use crate::icons::Icon;
use crate::palette::Rgb;
use crate::terrain_render as tr;
use bevy::prelude::*;
use sim::fields::Species;
use std::collections::BTreeMap;

fn rgb(c: Rgb) -> Color {
    Color::srgb(c[0], c[1], c[2])
}

fn swatch(u: &mut Ui, c: Color) {
    u.add(VNode::new(Node { width: Val::Px(14.0), height: Val::Px(10.0), ..default() })).bg(c);
}

pub(super) fn legend_box(node: Node, icon: Icon, icon_col: Color, title: &str, key: &str, body: impl FnOnce(&mut Ui)) -> Option<VNode> {
    let mut ui = Ui::default();
    ui.node(
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            row_gap: Val::Px(5.0),
            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
            ..node
        },
        |u| {
            u.row(6.0, |r| {
                r.icon(icon, 14.0, icon_col);
                r.bold(title, 12.0, INK);
            }).tip(Tip::name(title).key(key));
            u.rule();
            body(u);
        },
    );
    let mut v = ui.nodes.pop()?;
    panel(&mut v);
    Some(v)
}

pub fn legend(s: &sim::SimState, active: super::MapLens, ecology_only: Option<Species>, node: Node) -> Option<VNode> {
    match active {
        super::MapLens::Ecology => ecology_legend(s, ecology_only, node),
        super::MapLens::Deposits => deposits_legend(node),
        super::MapLens::Rafts => raft_legend(s, node),
        super::MapLens::Water => water_legend(node),
        super::MapLens::Groundwater => groundwater_legend(node),
        super::MapLens::Soil => soil_legend(node),
        super::MapLens::Erosion => erosion_legend(node),
        _ => None,
    }
}

fn swatch_legend(node: Node, icon: Icon, icon_col: Color, title: &str, key: &str, rows: &[(Rgb, &str, &str)]) -> Option<VNode> {
    legend_box(node, icon, icon_col, title, key, |u| {
        for &(c, label, tip) in rows {
            u.row(6.0, |x| {
                swatch(x, rgb(c));
                x.text(label, 11.0, INK);
            }).tip(Tip::name(tip));
        }
    })
}

fn groundwater_legend(node: Node) -> Option<VNode> {
    swatch_legend(node, Icon::Irrigated, WATER, "Groundwater", "F7", &[
        (tr::GW_DRY_COL, "Dry", "Deep water table, low moisture"),
        (tr::GW_DAMP_COL, "Damp", "Moderate soil moisture"),
        (tr::GW_MOIST_COL, "Moist", "Fertile ground and mud digging"),
        (tr::GW_SAT_COL, "Saturated", "Shallow water table"),
        (tr::GW_SPRING_COL, "Spring", "Groundwater seeping to surface"),
        (tr::GW_WATER_COL, "Surface water", "Open river, pond, or canal"),
    ])
}

fn soil_legend(node: Node) -> Option<VNode> {
    swatch_legend(node, Icon::Loam, MUD, "Soil", "F9", &[
        (tr::SOIL_MUD_COL, "Mud", "Fertile, soft, harvestable"),
        (tr::SOIL_CLAY_COL, "Clay", "Watertight, holds pond water"),
        (tr::SOIL_SAND_COL, "Sand", "Drains fast, erodes easily"),
        (tr::SOIL_GRAVEL_COL, "Gravel", "Armored bed, pebble source"),
        (tr::SOIL_BEDROCK_COL, "Bedrock", "Solid rock, no soil"),
    ])
}

fn erosion_legend(node: Node) -> Option<VNode> {
    swatch_legend(node, Icon::Push, WARN, "Erosion", "F10", &[
        (tr::EROSION_SCOUR_COL, "Active scour", "Shear exceeds bed strength"),
        (tr::EROSION_CUT_COL, "Eroded", "Bed or bank lowered"),
        (tr::EROSION_SILT_COL, "Silting", "Sediment deposited"),
        (tr::EROSION_SUSP_COL, "Suspended", "Sediment carried in flow"),
        (tr::EROSION_ARMOR_COL, "Armored", "Root-bound or lined bank"),
    ])
}

fn deposits_legend(node: Node) -> Option<VNode> {
    legend_box(node, Icon::ViewDeposits, ACCENT, "Deposits", "F4", |u| {
        for k in sim::resources::ResourceKind::all() {
            u.row(6.0, |x| {
                swatch(x, rgb(k.row().lens_colour));
                x.text(k.name(), 11.0, INK);
            });
        }
        for j in sim::jobs::Job::all() {
            let Some(st) = j.strata() else { continue };
            u.row(6.0, |x| {
                swatch(x, rgb(st.lens_colour));
                x.text(st.good.name(), 11.0, INK);
            });
        }
    })
}

fn water_legend(node: Node) -> Option<VNode> {
    legend_box(node, Icon::ViewWater, WATER, "Water", "F1", |u| {
        let row = |u: &mut Ui, f: &dyn Fn(&mut Ui), label: String, tip: Option<&str>| {
            let r = u.row(6.0, |x| {
                f(x);
                x.text(label, 11.0, INK);
            });
            if let Some(t) = tip {
                r.tip(Tip::name(t));
            }
        };
        let (near, max) = tr::flood_depths();
        let n = tr::DEPTH_BANDS.len() as u8;
        for band in 0..=n + 2 {
            let edge = match band {
                0 => Some(sim::raft_landing::RAFT_DEPTH),
                b if b <= n => Some(tr::DEPTH_BANDS[b as usize - 1].0.min(near)),
                b if b == n + 1 => Some(max),
                _ => None,
            };
            let label = edge.map_or_else(|| format!("> {} m", num(max)), |e| format!("< {} m", num(e)));
            let (mark, tip) = match band {
                0 => (None, Some("Too shallow for rafts")),
                b if b == n + 1 => (Some(Icon::Warn), Some("Buildings near flooding")),
                b if b == n + 2 => (Some(Icon::Flood), Some("Buildings flood")),
                _ => (None, None),
            };
            let c = rgb(tr::band_color(band));
            row(u, &|x| {
                swatch(x, c);
                if let Some(m) = mark {
                    x.icon(m, 12.0, c);
                }
            }, label, tip);
        }
        row(
            u,
            &|x| {
                x.row(2.0, |r| {
                    for v in [0.0, 0.3, 1.0] {
                        r.add(VNode::new(Node { width: Val::Px(4.0), height: Val::Px(10.0), ..default() })).bg(super::world::current_colour(v));
                    }
                });
            },
            "Current".into(),
            Some("Slow, steady, fast"),
        );
    })
}

fn raft_legend(s: &sim::SimState, node: Node) -> Option<VNode> {
    legend_box(node, Icon::Raft, WATER, "Rafts", "F6", |u| {
        for (c, label, tip) in [
            (rgb(tr::RAFT_OK_COL), "Raftable", "Deep open water or lock"),
            (rgb(tr::RAFT_SHALLOW_COL), "Shallow", "Needs deeper water or canal"),
            (rgb(tr::RAFT_FROZEN_COL), "Frozen", "Blocked by ice"),
            (WATER, "Connected route", "Clear raftable path between ponds"),
            (WARN, "Blocked route", "Shallow cells, land, or missing lock"),
        ] {
            u.row(6.0, |x| {
                swatch(x, c);
                x.text(label, 11.0, INK);
            }).tip(Tip::name(tip));
        }
        let flows = sim::raft_landing::flow_edges(s);
        if !flows.is_empty() {
            u.rule();
            u.bold("Flows", 11.0, MUTED);
            for f in flows.iter().take(8) {
                let from_lbl = sim::ponds::pond_label(s, f.from_pond);
                let to_lbl = sim::ponds::pond_label(s, f.to_pond);
                let val = if f.amount >= 0.5 { format!("{}", f.amount.round() as i64) } else { "sailing".into() };
                u.row(5.0, |x| {
                    x.icon(super::words::good_icon(f.good), 13.0, super::words::good_color(f.good));
                    x.text(format!("{from_lbl} → {to_lbl}"), 11.0, if f.active > 0 { INK } else { MUTED });
                    x.spacer();
                    x.bold(val, 11.0, super::words::good_color(f.good));
                })
                .action(super::HudAction::GoTo(super::NoticeAt::Pond(f.to_pond)))
                .tip(Tip::name(format!("{} · {from_lbl} → {to_lbl}", f.good.name())).line("Trips", format!("{}", f.trips)));
            }
        }
    })
}

fn ecology_legend(s: &sim::SimState, only: Option<Species>, node: Node) -> Option<VNode> {
    let mut counts: BTreeMap<Species, usize> = BTreeMap::new();
    for r in s.resources.items() {
        if s.fog.explored(r.cell) && let Some(sp) = Species::of_resource(r) {
            *counts.entry(sp).or_default() += 1;
        }
    }
    let picked = only.is_some();
    legend_box(node, Icon::Plant, GOOD, "Ecology", "F2", |u| {
        if counts.is_empty() {
            u.text("No plant species explored", 11.0, MUTED);
        }
        for (sp, n) in counts {
            let on = only.is_none_or(|p| p == sp);
            let col = species_color(sp);
            let sw = if on { col } else { col.with_alpha(0.25) };
            let label_col = if on { INK } else { MUTED.with_alpha(0.5) };
            let tip = Tip::titled(Some((species_icon(sp), col)), sp.name())
                .line("Explored patches", format!("{n}"))
                .line(if picked && on { "Click to show all species" } else { "Click to isolate coverage" }, "");
            u.row(6.0, |x| {
                swatch(x, sw);
                x.text(sp.name(), 11.0, label_col);
            })
            .action(super::HudAction::EcologyOnly(sp))
            .tip(tip);
        }
    })
}
