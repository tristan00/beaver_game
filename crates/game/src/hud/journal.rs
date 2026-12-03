use super::panels::Ctx;
use super::ui::*;
use super::words::*;
use super::{HudAction, Notice, NOTICE_SECS};
use crate::icons::Icon;
use bevy::prelude::*;
use std::collections::HashMap;

const W: f32 = 286.0;
const ROW: f32 = 20.0;
const COLLAPSED_H: f32 = 220.0;
const EXPANDED_H: f32 = 520.0;

struct Entry<'a> {
    day_i: i64,
    group: Option<String>,
    items: Vec<&'a Notice>,
}

fn consolidate<'a>(journal: &'a [Notice]) -> Vec<Entry<'a>> {
    let mut out: Vec<Entry<'a>> = Vec::new();
    let mut index: HashMap<(i64, String), usize> = HashMap::new();
    for e in journal.iter().rev() {
        let day_i = e.day.floor() as i64;
        if let Some(grp) = &e.group {
            let key = (day_i, grp.clone());
            if let Some(&idx) = index.get(&key) {
                out[idx].items.push(e);
            } else {
                index.insert(key, out.len());
                out.push(Entry { day_i, group: Some(grp.clone()), items: vec![e] });
            }
        } else {
            out.push(Entry { day_i, group: None, items: vec![e] });
        }
    }
    out
}

fn group_summary(group: &str, count: usize) -> String {
    match group {
        "starved" => format!("{count} beavers starved"),
        "froze" => format!("{count} beavers froze"),
        "injury" => format!("{count} died of injury"),
        "exhaustion" => format!("{count} worked to death"),
        "old_age" => format!("{count} died of old age"),
        "predator" => format!("{count} killed by predators"),
        "born" => format!("{count} kits born"),
        "grown" => format!("{count} beavers grown"),
        "left" => format!("{count} beavers left"),
        "dispersed" => format!("{count} left · no free lodge"),
        "joined" => format!("{count} beavers joined"),
        "moved_out" => format!("{count} moved out"),
        "built" => format!("{count} buildings finished"),
        "lost" => format!("{count} buildings lost"),
        "flooded" => format!("{count} buildings flooded"),
        "wolf" => format!("{count} predators sighted"),
        _ => format!("{count} events"),
    }
}

fn visible_rows(c: &Ctx, entries: &[Entry<'_>]) -> usize {
    entries.iter().map(|e| {
        let expanded = e.items.len() > 1 && e.group.as_ref().is_some_and(|g| c.hud.journal_expanded.contains(&(e.day_i, g.clone())));
        1 + if expanded { e.items.len() } else { 0 }
    }).sum()
}

pub fn height(c: &Ctx) -> f32 {
    if c.journal.is_empty() {
        return 36.0;
    }
    let entries = consolidate(c.journal);
    let rows = visible_rows(c, &entries);
    let max_h = if c.hud.journal_open { EXPANDED_H } else { COLLAPSED_H };
    let list_h = (rows as f32 * (ROW + 2.0)).min(max_h);
    16.0 + 24.0 + list_h
}

fn render_notice_row(u: &mut Ui, c: &Ctx, e: &Notice, indent: f32) {
    let fresh = c.now - e.born < NOTICE_SECS;
    let d = sim::calendar::Date::at(e.day);
    let row = u.row(5.0, |r| {
        if indent > 0.0 {
            r.node(Node { width: Val::Px(indent), flex_shrink: 0.0, ..default() }, |_| {});
        } else {
            r.node(Node { width: Val::Px(34.0), flex_shrink: 0.0, ..row_node(2.0) }, |x| {
                x.icon(season_icon(d.season), 10.0, MUTED);
                x.text(format!("{}", d.day), 11.0, MUTED);
            });
        }
        for (i, col) in &e.icons {
            r.icon(*i, 13.0, *col);
        }
        r.text(e.text.clone(), 12.0, if fresh { INK } else { MUTED }).style(|n| n.overflow = Overflow::clip());
    });
    row.node.height = Val::Px(ROW);
    row.node.overflow = Overflow::clip();
    if fresh {
        row.bg(Color::srgba(1.0, 1.0, 1.0, 0.05));
    }
    let mut tip = Tip::titled(e.icons.first().copied(), e.text.clone()).line(date(e.day), "");
    if e.focus.is_some() {
        tip = tip.line("Go there", "");
    }
    row.tip(tip);
    if let Some(at) = e.focus {
        row.action(HudAction::GoTo(at));
    }
}

pub fn screen(c: &Ctx) -> Vec<VNode> {
    let mut ui = Ui::default();
    let open = c.hud.journal_open;
    let entries = consolidate(c.journal);
    let empty = entries.is_empty();
    let max_h = if open { EXPANDED_H } else { COLLAPSED_H };
    let v = ui.node(Node { position_type: PositionType::Absolute, right: Val::Px(12.0), bottom: Val::Px(12.0), width: if empty { Val::Auto } else { Val::Px(W) }, flex_direction: FlexDirection::Column, row_gap: Val::Px(2.0), ..default() }, |u| {
        u.row(6.0, |r| {
            r.icon(Icon::Journal, 16.0, MUTED);
            if !empty {
                r.text(format!("{}", c.journal.len()), 11.0, MUTED);
            }
            r.spacer();
            if !empty {
                r.pebble(if open { Icon::Down } else { Icon::Up }, 9.0, HudAction::Journal(!open), Peb::Bare).tip(Tip::name(if open { "Compact" } else { "Expand" }).key("J"));
            }
        })
        .tip(Tip::name("Journal").key("J"));
        if !empty {
            u.node(Node { width: Val::Percent(100.0), max_height: Val::Px(max_h), flex_direction: FlexDirection::Column, row_gap: Val::Px(2.0), ..default() }, |list| {
                for entry in &entries {
                    if entry.items.len() == 1 || entry.group.is_none() {
                        render_notice_row(list, c, entry.items[0], 0.0);
                        continue;
                    }
                    let grp = entry.group.as_ref().unwrap();
                    let first = entry.items[0];
                    let fresh = entry.items.iter().any(|e| c.now - e.born < NOTICE_SECS);
                    let expanded = c.hud.journal_expanded.contains(&(entry.day_i, grp.clone()));
                    let d = sim::calendar::Date::at(first.day);
                    let summary = group_summary(grp, entry.items.len());
                    let row = list.row(5.0, |r| {
                        r.node(Node { width: Val::Px(34.0), flex_shrink: 0.0, ..row_node(2.0) }, |x| {
                            x.icon(season_icon(d.season), 10.0, MUTED);
                            x.text(format!("{}", d.day), 11.0, MUTED);
                        });
                        for (i, col) in &first.icons {
                            r.icon(*i, 13.0, *col);
                        }
                        r.bold(summary.clone(), 12.0, if fresh { INK } else { MUTED }).style(|n| { n.overflow = Overflow::clip(); n.flex_grow = 1.0; n.min_width = Val::Px(0.0); });
                        r.icon(if expanded { Icon::Down } else { Icon::Next }, 9.0, MUTED);
                    });
                    row.node.height = Val::Px(ROW);
                    row.node.overflow = Overflow::clip();
                    if fresh {
                        row.bg(Color::srgba(1.0, 1.0, 1.0, 0.05));
                    }
                    let mut tip = Tip::titled(first.icons.first().copied(), summary).line(date(first.day), "");
                    for item in entry.items.iter().take(16) {
                        tip = tip.line(item.text.clone(), "");
                    }
                    if entry.items.len() > 16 {
                        tip = tip.line(format!("+{} more", entry.items.len() - 16), "");
                    }
                    tip = tip.line("Click", if expanded { "collapse" } else { "expand" });
                    row.tip(tip).action(HudAction::JournalExpand(entry.day_i, grp.clone()));
                    if expanded {
                        for item in &entry.items {
                            render_notice_row(list, c, item, 16.0);
                        }
                    }
                }
            }).scroll_y();
        }
    });
    panel(v);
    v.node.padding = UiRect::axes(Val::Px(10.0), Val::Px(8.0));
    ui.nodes
}
