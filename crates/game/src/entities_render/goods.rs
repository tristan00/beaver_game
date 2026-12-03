use super::meshgen::{hex, mix, v, Mb, Rng};
use bevy::prelude::*;
use sim::buildings::Good;
use std::f32::consts::TAU;

pub const PILE_ITEMS: u8 = 16;
pub const LOAD_ITEMS: u8 = 4;

pub fn count(amount: f32, capacity: f32, limit: u8) -> u8 {
    if amount <= 0.0 { 0 } else { (amount / capacity.max(0.001) * limit as f32).ceil().clamp(1.0, limit as f32) as u8 }
}

pub fn stored_count(bits: u32, good: Good) -> u8 { ((bits >> (2 + good.index() * 5)) & 31).min(PILE_ITEMS as u32) as u8 }

fn leaf(mb: &mut Mb, base: Vec3, tip: Vec3, width: f32, colour: [f32; 3]) {
    let side = (tip - base).cross(Vec3::Y).normalize_or_zero() * width;
    let ridge = base.lerp(tip, 0.48) + Vec3::Y * width * 0.35;
    let edge = base.lerp(tip, 0.42);
    for sign in [-1.0, 1.0] {
        let rim = edge + side * sign;
        mb.tri2([base, rim, ridge], mix(colour, hex(0x233B18), 0.16));
        mb.tri2([ridge, rim, tip], colour);
        for t in [0.3, 0.55, 0.75] {
            let a = base.lerp(tip, t) + Vec3::Y * 0.008;
            mb.cyl(a, a + side * sign * (1.0 - t) * 0.8 + (tip - base) * 0.1, 0.002, 0.001, hex(0xA0AD59), colour, 4);
        }
    }
    mb.cyl(base, tip, 0.004, 0.001, hex(0x9AA350), colour, 5);
}

pub(super) fn timber(mb: &mut Mb, a: Vec3, b: Vec3, radius: f32, seed: u32) {
    let start = mb.len();
    let mut rng = Rng(seed);
    let axis = (b - a).normalize();
    let side = axis.cross(Vec3::Y).normalize();
    let up = side.cross(axis);
    let bark = mix(hex(0x4D3826), hex(0xA28558), rng.next());
    mb.log(a, b, radius, bark, hex(0xE0BE82), 12);
    for end in [a - axis * 0.002, b + axis * 0.002] {
        for r in [0.35, 0.67] {
            for k in 0..16 {
                let p = |k: usize| { let angle = k as f32 * TAU / 16.0; end + (side * angle.cos() + up * angle.sin()) * radius * r };
                mb.cyl(p(k), p(k + 1), radius * 0.022, radius * 0.022, hex(0xAC8354), hex(0xAC8354), 4);
            }
        }
    }
    for k in 0..8 {
        let angle = k as f32 * TAU / 8.0;
        let offset = (side * angle.cos() + up * angle.sin()) * radius * 0.98;
        let from = a.lerp(b, rng.range(0.04, 0.2)) + offset;
        let to = a.lerp(b, rng.range(0.65, 0.96)) + offset;
        mb.cyl(from, to, radius * 0.045, radius * 0.018, mix(bark, hex(0x291E18), 0.45), bark, 4);
    }
    let knot = a.lerp(b, 0.65);
    mb.log(knot, knot + up * radius * 2.8 + axis * radius * 1.5, radius * 0.35, bark, hex(0xD5B480), 8);
    mb.displace(start, |p| {
        let t = (p - a).dot(axis) / (b - a).length();
        let centre = a.lerp(b, t);
        centre + (p - centre) * (1.12 - 0.32 * t + 0.06 * (t * 19.0 + seed as f32).sin())
            + side * (t * std::f32::consts::PI).sin() * radius * 0.7
            + up * (t * TAU).sin() * radius * 0.28
    });
    mb.renormal(start);
    mb.paint(start, |p, n, c| {
        let t = (p - a).dot(axis);
        let fleck = (t * 37.0 + (p.dot(side) * 83.0).sin()).sin() * (p.dot(up) * 63.0).sin();
        if n.dot(axis).abs() > 0.8 { c } else { mix(c, hex(0x30271D), (0.16 + 0.18 * fleck).max(0.0)) }
    });
}

pub(super) fn bundle(mb: &mut Mb, model: &str, seed: u32, count: usize) {
    let mut rng = Rng(seed);
    match model {
        "sticks" => for k in 0..count as u32 {
            let y = (k / 2) as f32 * 0.095 - 0.045;
            let z = (k % 2) as f32 * 0.12 - 0.06;
            timber(mb, v(-rng.range(0.42, 0.58), y, z), v(rng.range(0.4, 0.57), y + 0.015, z + 0.025), rng.range(0.038, 0.053), seed + k);
        },
        "food" => {
            for k in 0..count {
                let a = v(-0.25 + k as f32 * 0.06, -0.06, rng.range(-0.06, 0.06));
                let b = v(0.22 + k as f32 * 0.035, 0.08, rng.range(-0.08, 0.08));
                mb.cyl(a, b, 0.018, 0.009, hex(0xB6A266), hex(0x5B7334), 8);
                for j in 0..4 {
                    let base = a.lerp(b, 0.18 + j as f32 * 0.23);
                    let side = if (j + k) % 2 == 0 { 1.0 } else { -1.0 };
                    leaf(mb, base, base + v(0.1, rng.range(0.04, 0.12), side * rng.range(0.13, 0.23)), 0.06, mix(hex(0x3B642E), hex(0x8EA54C), rng.next()));
                }
                let root = a - Vec3::X * 0.04;
                mb.ellipsoid_g(root, v(0.08, 0.035, 0.04), hex(0x896244), hex(0xDEC591), 12, 8);
                mb.cyl(root - Vec3::X * 0.05, root - v(0.14, 0.025, 0.025), 0.009, 0.001, hex(0xAD8A58), hex(0xDAC297), 6);
                let c = v(-0.13 + k as f32 * 0.13, 0.10, 0.02);
                for j in 0..7 {
                    let angle = j as f32 * TAU / 7.0;
                    let p = c + v(angle.cos() * 0.027, 0.01 * (j % 2) as f32, angle.sin() * 0.027);
                    mb.ellipsoid_g(p, Vec3::splat(0.021), hex(0x782838), hex(0xBF5361), 8, 5);
                }
            }
        }
        "mud" | "pebbles" => for k in 0..count {
            let mud = model == "mud";
            let c = v((k % 2) as f32 * 0.20 - 0.10, (k / 2) as f32 * 0.075 - 0.05, rng.range(-0.07, 0.07));
            let radius = rng.range(0.11, 0.15);
            let shade = if mud { mix(hex(0x493B2C), hex(0x81694B), rng.next()) } else { super::rocks::pebble_colour(&mut rng, false) };
            let start = mb.len();
            mb.ellipsoid_g(c, v(radius * 1.2, radius * 0.76, radius), mix(shade, hex(0x302B25), 0.3), shade, 14, 9);
            mb.displace(start, |p| c + (p - c) * (1.0 + 0.08 * (p.x * 41.0 + p.z * 29.0).sin() * (p.y * 37.0).cos()));
            mb.renormal(start);
            mb.paint(start, |p, _, colour| {
                let grain = (p.x * 113.0 + (p.z * 71.0).sin()).sin() * (p.y * 137.0).sin();
                let vein = if !mud { (1.0 - ((p.x + p.z * 0.6) * 29.0).sin().abs() * 16.0).max(0.0) * 0.38 } else { 0.0 };
                mix(colour.map(|c| c * (1.0 + grain * 0.11)), hex(0xD0C7B0), vein)
            });
            if mud {
                mb.cyl(c + v(-0.07, 0.08, 0.0), c + v(0.06, 0.10, 0.02), 0.007, 0.004, hex(0xA28B62), hex(0x70603D), 5);
            }
        },
        _ => panic!("unknown good model {model}"),
    }
}

pub fn load_mesh(good: Good, count: u8) -> Mesh {
    let mut mb = Mb::new();
    bundle(&mut mb, &good.row().model, 421 + good.index() as u32, count as usize);
    mb.build()
}

pub(super) fn heap(mb: &mut Mb, good: Good, count: usize) {
    for k in 0..count {
        let start = mb.len();
        bundle(mb, &good.row().model, 421 + k as u32 * 31 + good.index() as u32, 1);
        let layer = k / 4;
        let yaw = layer as f32 * std::f32::consts::FRAC_PI_2;
        let offset = if good.row().model == "sticks" { v(0.0, 0.11 + layer as f32 * 0.12, (k % 4) as f32 * 0.15 - 0.225) }
            else { v((k % 2) as f32 * 0.25 - 0.125, 0.16 + layer as f32 * 0.18, ((k / 2) % 2) as f32 * 0.25 - 0.125) };
        mb.place(start, Mat4::from_rotation_y(yaw) * Mat4::from_translation(offset));
    }
}

pub fn heap_mesh(good: Good, count: u8) -> Mesh {
    let mut mb = Mb::new();
    heap(&mut mb, good, count as usize);
    mb.build()
}

pub(super) fn stored_heap(mb: &mut Mb, good: Good, count: u8, at: Vec3, size: f32) {
    let start = mb.len();
    heap(mb, good, count as usize);
    mb.place(start, Mat4::from_scale_rotation_translation(Vec3::splat(size), Quat::IDENTITY, at));
}

pub(super) fn stockpile(mb: &mut Mb, bits: u32) {
    let edge = 3.55;
    for side in [-1.0, 1.0] {
        let (outer, inner) = (side * edge, side * (edge - 0.05));
        for k in 0..8 {
            let a = -edge + k as f32 * edge / 4.0;
            let b = a + edge / 4.0;
            mb.quad2([v(a, 0.035, outer), v(b, 0.035, outer), v(b, 0.035, inner), v(a, 0.035, inner)], hex(0xD0C196));
            mb.quad2([v(outer, 0.035, a), v(outer, 0.035, b), v(inner, 0.035, b), v(inner, 0.035, a)], hex(0xD0C196));
        }
    }
    for (i, good) in Good::all().enumerate() {
        stored_heap(mb, good, stored_count(bits, good), v(if i % 2 == 0 { -1.5 } else { 1.5 }, 0.025, if i < 2 { -1.5 } else { 1.5 }), 1.6);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn positions(mesh: &Mesh) -> &[[f32; 3]] {
        let VertexAttributeValues::Float32x3(p) = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap() else { panic!() };
        p
    }

    fn assert_contains(full: &Mesh, partial: &Mesh) {
        let mut available: std::collections::HashMap<[u32; 3], usize> = Default::default();
        for p in positions(full) { *available.entry(p.map(f32::to_bits)).or_default() += 1; }
        for p in positions(partial) {
            let n = available.get_mut(&p.map(f32::to_bits)).expect("remaining vertices must exist in the full pile");
            assert!(*n > 0, "depletion moved or resized an item");
            *n -= 1;
        }
    }

    #[test]
    fn empty_stockpile_is_only_a_flat_perimeter() {
        let mut mb = Mb::new();
        stockpile(&mut mb, 0);
        let mesh = mb.build();
        let vertices = positions(&mesh);
        assert!(!vertices.is_empty());
        assert!(vertices.iter().all(|p| p[1] >= 0.0 && p[1] < 0.05));
        let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
        for triangle in indices.chunks_exact(3) {
            let center = triangle.iter().map(|&i| Vec3::from_array(vertices[i])).sum::<Vec3>() / 3.0;
            assert!(center.x.abs().max(center.z.abs()) > 3.49, "stockpile surface fills its interior");
        }
    }

    #[test]
    fn depletion_removes_whole_items_without_moving_or_resizing_survivors() {
        for good in Good::all() {
            for (full, partial) in [(heap_mesh(good, 16), heap_mesh(good, 8)), (heap_mesh(good, 8), heap_mesh(good, 2)), (load_mesh(good, 4), load_mesh(good, 1))] {
                let (all, kept) = (positions(&full), positions(&partial));
                assert!(!kept.is_empty() && kept.len() < all.len(), "{good:?}");
                assert_eq!(&all[..kept.len()], kept, "{good:?} survivors changed shape or position");
            }
            assert!(positions(&heap_mesh(good, 0)).is_empty());
        }
    }

    #[test]
    fn storage_depletion_preserves_structure_and_remaining_item_geometry() {
        for kind in sim::buildings::BuildingKind::all().filter(|k| !k.row().stores.is_empty()) {
            for &good in &kind.row().stores {
                for far in [false, true] {
                    let mesh = |n: u32| super::super::models::struct_mesh(kind, super::super::models::STAGES, n << (2 + good.index() * 5), far);
                    let (full, partial, empty) = (mesh(8), mesh(3), mesh(0));
                    let (all, kept, base) = (positions(&full), positions(&partial), positions(&empty));
                    assert!(all.len() > kept.len() && kept.len() > base.len(), "{kind:?}/{good:?}/{far}");
                    assert_contains(&full, &partial);
                }
            }
        }
    }

    #[test]
    fn collecting_felled_logs_does_not_shrink_or_move_remaining_branches() {
        let tree = sim::trees::Tree::of("Aspen");
        let season = super::super::models::Season::at(0.35);
        for snag in [false, true] {
            let full = super::super::trees::felled_tree_mesh(tree, season, 3, true, snag);
            let branches = super::super::trees::felled_tree_mesh(tree, season, 0, true, snag);
            assert!(positions(&full).len() > positions(&branches).len());
            assert_contains(&full, &branches);
        }
    }

    #[test]
    fn quantity_steps_are_monotonic_and_empty_means_no_items() {
        assert_eq!(count(0.0, 80.0, PILE_ITEMS), 0);
        assert_eq!(count(0.01, 80.0, PILE_ITEMS), 1);
        assert_eq!(count(80.0, 80.0, PILE_ITEMS), PILE_ITEMS);
        assert!(count(40.0, 80.0, PILE_ITEMS) < count(80.0, 80.0, PILE_ITEMS));
        for n in 1..80 { assert!(count(n as f32, 80.0, PILE_ITEMS) <= count((n + 1) as f32, 80.0, PILE_ITEMS)); }
    }
}
