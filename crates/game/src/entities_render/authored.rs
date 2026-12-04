use super::*;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::DynamicSkinnedMeshBounds;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, VertexAttributeValues, skinning::{SkinnedMesh, SkinnedMeshInverseBindposes}};
use bevy::render::render_resource::{Face, PrimitiveTopology, TextureFormat};
use gltf::animation::util::ReadOutputs;

#[derive(Clone)]
struct Node { name: String, parent: Option<usize>, rest: Transform }
struct Primitive { node: usize, mesh: Handle<Mesh>, skin: Option<usize>, lod: bool, material: usize }
struct Skin { bind: Handle<SkinnedMeshInverseBindposes>, joints: Vec<usize> }
struct Channel { node: usize, property: gltf::animation::Property, times: Vec<f32>, values: Vec<Vec4>, step: bool }
struct Clip { name: String, stride: f32, duration: f32, channels: Vec<Channel> }
struct Joints {
    root: Option<usize>, torso: Option<usize>, chest: Option<usize>, head: Option<usize>,
    mouth: Option<usize>, tail: Option<usize>, front_l: Option<usize>,
    foot_l: Option<usize>, foot_r: Option<usize>, hind_l: Option<usize>, hind_r: Option<usize>,
    eye_l: Option<usize>, eye_r: Option<usize>, eyelid_l: Option<usize>, eyelid_r: Option<usize>,
}
struct Model { nodes: Vec<Node>, primitives: Vec<Primitive>, skins: Vec<Skin>, clips: Vec<Clip>, bind_world: Vec<Mat4>, joints: Joints }

#[derive(Resource)]
pub(super) struct Art { models: Vec<Model>, materials: Vec<Vec<Handle<StandardMaterial>>> }

#[derive(Component)]
pub(super) struct Motion { pub species: usize, pub clip: &'static str, pub altitude: f32 }

#[derive(Component, Default)]
pub(super) struct Preview(pub Option<f32>);

#[derive(Component)]
pub(super) struct ArtRig {
    species: usize, nodes: Vec<Entity>, draws: Vec<(Entity, bool, usize)>, clip: usize, time: f32, blend: f32,
    from: Vec<Transform>, pose: Vec<Transform>, scratch: Vec<Transform>, world: Vec<Mat4>, done: Vec<bool>,
    last: Vec3, pending: f32, near: bool, wetness: f32, prev_yaw: f32, turn: f32, props: Option<[Entity; 3]>,
    last_load: Option<(sim::buildings::Good, f32)>, released: Option<(sim::buildings::Good, f32, f32)>,
}

fn pose_clip(pose: Pose) -> &'static str {
    match pose {
        Pose::Idle => "Idle",
        Pose::Walk => "Walk",
        Pose::Run => "Run",
        Pose::Swim => "Swim",
        Pose::Push => "Push",
        Pose::Gnaw => "Gnaw",
        Pose::Buck => "Buck",
        Pose::Carry => "Carry",
        Pose::Climb => "Climb",
        Pose::Work => "Work",
        Pose::Dig => "Dig",
        Pose::Forage => "Forage",
        Pose::Handle => "Handle",
        Pose::Mend => "Mend",
        Pose::Rest => "Rest",
        Pose::Watch => "Watch",
        Pose::Court => "Court",
        Pose::Groom => "Groom",
        Pose::Dead => "Dead",
        Pose::Caught => "Caught",
    }
}

fn resolve_world(nodes: &[Node], pose: &[Transform], world: &mut [Mat4], done: &mut [bool]) {
    done.fill(false);
    fn resolve(i: usize, nodes: &[Node], pose: &[Transform], world: &mut [Mat4], done: &mut [bool]) {
        if done[i] { return; }
        let parent = if let Some(p) = nodes[i].parent { resolve(p, nodes, pose, world, done); world[p] } else { Mat4::IDENTITY };
        world[i] = parent * pose[i].to_matrix();
        done[i] = true;
    }
    for i in 0..nodes.len() { resolve(i, nodes, pose, world, done); }
}

fn transforms(nodes: &[Node], pose: &[Transform]) -> Vec<Mat4> {
    let mut world = vec![Mat4::IDENTITY; nodes.len()];
    let mut done = vec![false; nodes.len()];
    resolve_world(nodes, pose, &mut world, &mut done);
    world
}

fn same_value(prop: gltf::animation::Property, a: Vec4, b: Vec4) -> bool {
    match prop {
        gltf::animation::Property::Rotation => a.dot(b).abs() > 0.999999,
        _ => (a.truncate() - b.truncate()).length_squared() < 1e-8,
    }
}

fn rest_value(rest: Transform, prop: gltf::animation::Property) -> Vec4 {
    match prop {
        gltf::animation::Property::Translation => rest.translation.extend(0.0),
        gltf::animation::Property::Scale => rest.scale.extend(0.0),
        gltf::animation::Property::Rotation => Vec4::from_array(rest.rotation.to_array()),
        _ => Vec4::ZERO,
    }
}

fn mipmapped(mut img: Image, srgb: bool) -> Image {
    let fmt = img.texture_descriptor.format;
    if !matches!(fmt, TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb) { return img; }
    let Some(base) = img.data.as_ref() else { return img; };
    let (mut w, mut h) = (img.texture_descriptor.size.width as usize, img.texture_descriptor.size.height as usize);
    if w == 0 || h == 0 || base.len() != w * h * 4 { return img; }
    let to_lin = |u: u8| { let c = u as f32 / 255.0; if srgb { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } } else { c } };
    let from_lin = |c: f32| { let v = if srgb { if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } } else { c }; (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8 };
    let mut out = base.clone();
    let mut prev = base.clone();
    let mut mips = 1u32;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            let (y0, y1) = ((y * 2).min(h - 1), (y * 2 + 1).min(h - 1));
            for x in 0..nw {
                let (x0, x1) = ((x * 2).min(w - 1), (x * 2 + 1).min(w - 1));
                let idx = [(y0 * w + x0) * 4, (y0 * w + x1) * 4, (y1 * w + x0) * 4, (y1 * w + x1) * 4];
                let dst = (y * nw + x) * 4;
                if srgb {
                    for ch in 0..3 { next[dst + ch] = from_lin(idx.iter().map(|&i| to_lin(prev[i + ch])).sum::<f32>() * 0.25); }
                    next[dst + 3] = (idx.iter().map(|&i| prev[i + 3] as u32).sum::<u32>() / 4) as u8;
                } else {
                    let mut n = Vec3::ZERO;
                    for &i in &idx { n += Vec3::new(prev[i] as f32 / 127.5 - 1.0, prev[i + 1] as f32 / 127.5 - 1.0, prev[i + 2] as f32 / 127.5 - 1.0); }
                    let n = n.normalize_or(Vec3::Z);
                    next[dst] = ((n.x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    next[dst + 1] = ((n.y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    next[dst + 2] = ((n.z * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    next[dst + 3] = 255;
                }
            }
        }
        out.extend_from_slice(&next);
        prev = next;
        (w, h) = (nw, nh);
        mips += 1;
    }
    img.data = Some(out);
    img.texture_descriptor.mip_level_count = mips;
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    img
}

fn load_gltf(gltf: &gltf::Gltf, meshes: &mut Assets<Mesh>, bindposes: &mut Assets<SkinnedMeshInverseBindposes>) -> Model {
    let data = |_: gltf::Buffer<'_>| gltf.blob.as_deref();
    let mut nodes: Vec<Node> = gltf.nodes().map(|n| {
        let (p, q, s) = n.transform().decomposed();
        Node { name: n.name().unwrap_or("").to_owned(), parent: None, rest: Transform { translation: Vec3::from_array(p), rotation: Quat::from_array(q), scale: Vec3::from_array(s) } }
    }).collect();
    for n in gltf.nodes() { for c in n.children() { nodes[c.index()].parent = Some(n.index()); } }
    let skins = gltf.skins().map(|s| Skin {
        bind: bindposes.add(SkinnedMeshInverseBindposes::from(s.reader(data).read_inverse_bind_matrices().expect("bind matrices").map(|m| Mat4::from_cols_array_2d(&m)).collect::<Vec<_>>())),
        joints: s.joints().map(|n| n.index()).collect(),
    }).collect();
    let mut primitives = Vec::new();
    for n in gltf.nodes() {
        let Some(m) = n.mesh() else { continue; };
        for p in m.primitives() {
            let r = p.reader(data);
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, r.read_positions().expect("positions").collect::<Vec<_>>());
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, r.read_normals().expect("normals").collect::<Vec<_>>());
            let has_uv = if let Some(uv) = r.read_tex_coords(0) { mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv.into_f32().collect::<Vec<_>>()); true } else { false };
            if let Some(c) = r.read_colors(0) { mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, c.into_rgba_f32().collect::<Vec<_>>()); }
            if let Some(j) = r.read_joints(0) { mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(j.into_u16().collect())); }
            if let Some(w) = r.read_weights(0) { mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, w.into_f32().collect::<Vec<_>>()); }
            mesh.insert_indices(Indices::U32(r.read_indices().expect("triangles").into_u32().collect()));
            if has_uv && p.material().normal_texture().is_some() { let _ = mesh.generate_tangents(); }
            if n.skin().is_some() { mesh.generate_skinned_mesh_bounds().expect("skinned mesh bounds"); }
            primitives.push(Primitive { node: n.index(), mesh: meshes.add(mesh), skin: n.skin().map(|s| s.index()), lod: n.name().unwrap_or("").ends_with("_LOD"), material: p.material().index().unwrap_or(0) });
        }
    }
    let clips = gltf.animations().map(|a| {
        let mut duration = 0.0f32;
        let mut channels = Vec::new();
        for c in a.channels() {
            let interpolation = c.sampler().interpolation();
            assert_ne!(interpolation, gltf::animation::Interpolation::CubicSpline, "export sampled animation curves");
            let r = c.reader(data);
            let times: Vec<f32> = r.read_inputs().expect("animation times").collect();
            if let Some(&last) = times.last() { duration = duration.max(last); }
            let values: Vec<Vec4> = match r.read_outputs().expect("animation values") {
                ReadOutputs::Translations(v) | ReadOutputs::Scales(v) => v.map(|v| Vec3::from_array(v).extend(0.0)).collect(),
                ReadOutputs::Rotations(v) => v.into_f32().map(Vec4::from_array).collect(),
                _ => panic!("unsupported authored animation channel"),
            };
            let node = c.target().node().index();
            let property = c.target().property();
            let rest = rest_value(nodes[node].rest, property);
            if values.iter().all(|&v| same_value(property, v, rest)) { continue; }
            if values.len() > 1 && values.iter().all(|&v| same_value(property, v, values[0])) {
                channels.push(Channel { node, property, times: vec![times[0]], values: vec![values[0]], step: true });
            } else {
                channels.push(Channel { node, property, times, values, step: interpolation == gltf::animation::Interpolation::Step });
            }
        }
        Clip { stride: 0.0, name: a.name().expect("named action").to_owned(), duration, channels }
    }).collect();
    let find = |name: &str| nodes.iter().position(|n| n.name == name);
    let joints = Joints {
        root: find("Root"), torso: find("Torso"), chest: find("Chest"), head: find("Head"),
        mouth: find("Mouth"), tail: find("Tail"), front_l: find("Front.L"),
        foot_l: find("FootFront.L"), foot_r: find("FootFront.R"), hind_l: find("Hind.L"), hind_r: find("Hind.R"),
        eye_l: find("Eye.L"), eye_r: find("Eye.R"), eyelid_l: find("Eyelid.L"), eyelid_r: find("Eyelid.R"),
    };
    let rest: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    let bind_world = transforms(&nodes, &rest);
    Model { nodes, primitives, skins, clips, bind_world, joints }
}

pub(super) fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut binds: ResMut<Assets<SkinnedMeshInverseBindposes>>, mut materials: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>, models: Res<Models>) {
    let mut loaded_models = Vec::with_capacity(super::species_assets::BYTES.len());
    let mut surfaces = Vec::with_capacity(super::species_assets::BYTES.len());
    for (sp, bytes) in super::species_assets::BYTES.into_iter().enumerate() {
        let file = gltf::Gltf::from_slice(bytes).expect("valid authored GLB");
        let normal_imgs: Vec<usize> = file.materials().filter_map(|m| m.normal_texture().map(|t| t.texture().source().index())).collect();
        let textures: Vec<_> = file.images().enumerate().map(|(idx, i)| {
            let gltf::image::Source::View { view, mime_type } = i.source() else { panic!("embed animal textures"); };
            let data = &file.blob.as_ref().unwrap()[view.offset()..view.offset() + view.length()];
            let srgb = !normal_imgs.contains(&idx);
            let raw = Image::from_buffer(data, bevy::image::ImageType::MimeType(mime_type), bevy::image::CompressedImageFormats::NONE, srgb, ImageSampler::linear(), RenderAssetUsages::RENDER_WORLD).expect("painted texture");
            images.add(mipmapped(raw, srgb))
        }).collect();
        let mats: Vec<_> = file.materials().enumerate().map(|(slot, m)| {
            let pbr = m.pbr_metallic_roughness();
            let c = pbr.base_color_factor();
            let rough = pbr.roughness_factor();
            let (perceptual_roughness, reflectance) = if rough < 0.15 { (0.14, 0.28) } else if rough < 0.40 { (rough, 0.30) } else { (rough, 0.18) };
            let double_sided = slot == 0 && m.double_sided();
            let gain = ENTITY_GAIN;
            materials.add(StandardMaterial {
                base_color: Color::linear_rgba(c[0] * gain, c[1] * gain, c[2] * gain, c[3]),
                base_color_texture: pbr.base_color_texture().map(|t| textures[t.texture().source().index()].clone()),
                normal_map_texture: m.normal_texture().map(|t| textures[t.texture().source().index()].clone()),
                perceptual_roughness,
                metallic: pbr.metallic_factor(),
                reflectance,
                cull_mode: if double_sided { None } else { Some(Face::Back) },
                double_sided,
                ..default()
            })
        }).collect();
        let src = materials.get(&mats[0]).unwrap();
        let (tex, norm) = (src.base_color_texture.clone(), src.normal_map_texture.clone());
        for handle in models.fur[sp].iter().flatten().flatten() {
            let mut mat = materials.get_mut(handle).unwrap();
            mat.base_color_texture = tex.clone();
            mat.normal_map_texture = norm.clone();
        }
        let mut model = load_gltf(&file, &mut meshes, &mut binds);
        for c in &mut model.clips { c.stride = super::species_assets::STRIDES[sp].iter().find(|s| s.0 == c.name).map_or(0.0, |s| s.1); }
        surfaces.push(mats);
        loaded_models.push(model);
    }
    commands.insert_resource(Art { models: loaded_models, materials: surfaces });
}

pub(super) fn attach(mut commands: Commands, art: Res<Art>, models: Res<Models>, sim: Option<Res<crate::state::Sim>>, q: Query<(Entity, &Transform, Option<&BeaverSprite>, Option<&Motion>), (Without<ArtRig>, Or<(With<BeaverSprite>, With<Motion>)>)>) {
    for (root, tr, beaver, motion) in &q {
        let species = motion.map_or_else(|| sim.as_ref().map_or(0, |s| sim::fauna::beaver(&s.0.resources.flora).index()), |m| m.species);
        if species >= art.models.len() { continue; }
        let model = &art.models[species];
        let nodes: Vec<_> = model.nodes.iter().map(|n| commands.spawn((Name::new(n.name.clone()), n.rest, Visibility::Inherited)).id()).collect();
        for (i, n) in model.nodes.iter().enumerate() { commands.entity(nodes[i]).insert(ChildOf(n.parent.map_or(root, |p| nodes[p]))); }
        let mut draws = Vec::new();
        let wetness = beaver.map_or(0.0, |s| if s.wet { 1.0 } else { 0.0 });
        for p in &model.primitives {
            let mat = beaver.filter(|_| p.material == 0).map_or_else(|| art.materials[species][p.material].clone(), |s| models.fur(species, &s.features, wetness));
            let mut e = commands.spawn((Mesh3d(p.mesh.clone()), MeshMaterial3d(mat), Transform::IDENTITY, if p.lod { Visibility::Hidden } else { Visibility::Inherited }, ChildOf(nodes[p.node]), DynamicSkinnedMeshBounds));
            if let Some(s) = p.skin { let skin = &model.skins[s]; e.insert(SkinnedMesh { inverse_bindposes: skin.bind.clone(), joints: skin.joints.iter().map(|&i| nodes[i]).collect() }); }
            if let Some(s) = beaver { e.insert(crate::picking::Target::Beaver(sim::colony::BeaverId(s.id))); }
            draws.push((e.id(), p.lod, p.material));
        }
        let props = beaver.map(|_| {
            let load_e = commands.spawn((Mesh3d(models.loads[0][0].clone()), MeshMaterial3d(models.white.clone()), Transform::IDENTITY, Visibility::Hidden, bevy::light::NotShadowCaster, ChildOf(root))).id();
            let wake_e = commands.spawn((Mesh3d(models.wake.clone()), MeshMaterial3d(models.wake_mat.clone()), Transform::from_xyz(0.0, 0.02, 0.88), Visibility::Hidden, bevy::light::NotShadowCaster, ChildOf(root))).id();
            let chip_e = commands.spawn((Mesh3d(models.chips.clone()), MeshMaterial3d(models.white.clone()), Transform::IDENTITY, Visibility::Hidden, bevy::light::NotShadowCaster, ChildOf(root))).id();
            [load_e, wake_e, chip_e]
        });
        let pose: Vec<_> = model.nodes.iter().map(|n| n.rest).collect();
        let len = model.nodes.len();
        commands.entity(root).insert(ArtRig {
            species, nodes, draws, clip: usize::MAX, time: 0.0, blend: 1.0,
            from: pose.clone(), scratch: pose.clone(), pose, world: vec![Mat4::IDENTITY; len], done: vec![false; len],
            last: tr.translation, pending: 0.0, near: true, wetness, prev_yaw: beaver.map_or(0.0, |s| s.yaw), turn: 0.0,
            props, last_load: None, released: None,
        });
    }
}

fn sample_into(model: &Model, clip: usize, t: f32, pose: &mut [Transform]) {
    for (p, n) in pose.iter_mut().zip(&model.nodes) { *p = n.rest; }
    for c in &model.clips[clip].channels {
        let hi = c.times.partition_point(|&x| x <= t).min(c.times.len() - 1);
        let lo = hi.saturating_sub(1);
        let k = if lo == hi || c.step { 0.0 } else { ((t - c.times[lo]) / (c.times[hi] - c.times[lo]).max(1e-6)).clamp(0.0, 1.0) };
        let (a, b) = (c.values[lo], c.values[hi]);
        match c.property {
            gltf::animation::Property::Translation => pose[c.node].translation = a.lerp(b, k).truncate(),
            gltf::animation::Property::Scale => pose[c.node].scale = a.lerp(b, k).truncate(),
            gltf::animation::Property::Rotation => pose[c.node].rotation = Quat::from_array(a.to_array()).slerp(Quat::from_array(b.to_array()), k),
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn animate(
    art: Res<Art>, models: Res<Models>, clock: Res<RenderClock>, camera: Query<&GlobalTransform, With<MainCamera>>, focus: Res<portrait::PortraitFocus>,
    mut roots: Query<(&mut Transform, &mut ArtRig, Option<&BeaverSprite>, Option<&Motion>, Option<&SetDown>, Option<&Preview>, &Visibility)>,
    mut parts: Query<&mut Transform, Without<ArtRig>>, mut visibility: Query<&mut Visibility, Without<ArtRig>>,
    mut meshes: Query<&mut Mesh3d>, mut materials: Query<&mut MeshMaterial3d<StandardMaterial>>,
) {
    let dt = clock.1;
    let cam = camera.iter().next().map(|c| c.translation());
    for (mut root, mut rig, beaver, motion, set_down, preview, visible) in &mut roots {
        let model = &art.models[rig.species];
        let delta_xz = root.translation.xz() - rig.last.xz();
        let moved = delta_xz.length();
        rig.last = root.translation;
        if *visible == Visibility::Hidden { continue; }
        let size = root.scale.x.max(0.01);
        let speed = if dt > 0.0 && moved < 6.0 { moved / dt / size } else { 0.0 };
        let forward_moved = beaver.map_or(moved, |s| delta_xz.dot(Vec2::new(s.yaw.sin(), s.yaw.cos())).max(0.0));
        let mut want = motion.map_or("Idle", |m| m.clip);
        if let Some(s) = beaver {
            if s.load.is_none() && let Some((good, amount)) = rig.last_load { rig.released = Some((good, amount, clock.0)); }
            rig.last_load = s.load;
            if s.load.is_some() || speed > 0.15 || s.wet || s.look.dead.is_some() || rig.released.is_some_and(|r| clock.0 - r.2 >= 0.8) { rig.released = None; }
            let pose = if set_down.is_some_and(|d| clock.0 < d.until) { Pose::Handle } else { s.pose };
            want = pose_clip(pose);
            if pose == Pose::Carry && s.load.is_some_and(|l| !l.0.row().held_in_paws) { want = "CarryMouth"; }
            if rig.released.is_some() { want = "SetDown"; }
            if s.look.dead.is_some_and(|(_, curled)| curled) { want = "Rest"; }
            if (0.0..0.7).contains(&(clock.0 - s.look.slap)) { want = "Slap"; }
            let slope = if !s.wet { Quat::from_rotation_x(s.slope.x) * Quat::from_rotation_z(s.slope.y) } else { Quat::IDENTITY };
            root.rotation = root.rotation.slerp(Quat::from_rotation_y(s.yaw) * slope, if rig.clip == usize::MAX { 1.0 } else { 1.0 - (-dt * 10.0).exp() });
            rig.wetness = if s.wet { (rig.wetness + dt * 4.0).min(1.0) } else { (rig.wetness - dt * 0.35).max(0.0) };
            let mut dy = s.yaw - rig.prev_yaw;
            if dy > std::f32::consts::PI { dy -= std::f32::consts::TAU; }
            if dy < -std::f32::consts::PI { dy += std::f32::consts::TAU; }
            rig.prev_yaw = s.yaw;
            let want_turn = if dt > 1e-4 && rig.clip != usize::MAX && preview.is_none() && s.look.dead.is_none() { (dy / dt * 0.08).clamp(-0.22, 0.22) } else { 0.0 };
            rig.turn += (want_turn - rig.turn) * if dt > 0.0 { 1.0 - (-dt * 12.0).exp() } else { 1.0 };
        } else if want == "Move" { want = if speed > 3.0 { "Run" } else if speed > 0.12 { "Walk" } else { "Idle" }; }
        let clip = model.clips.iter().position(|c| c.name == want).unwrap_or_else(|| model.clips.iter().position(|c| c.name == "Idle").expect("idle clip"));
        let clip_changed = rig.clip != clip;
        if clip_changed {
            rig.blend = if rig.clip == usize::MAX || dt == 0.0 { 1.0 } else { 0.0 };
            let rig_ref = &mut *rig;
            rig_ref.from.copy_from_slice(&rig_ref.pose);
            rig_ref.clip = clip;
            rig_ref.time = if want == "Idle" { beaver.map_or(0.0, |s| (s.id % 97) as f32 * 0.029) } else { 0.0 };
        }
        let near = beaver.is_some_and(|b| focus.0 == Some(b.id)) || cam.is_none_or(|c| c.distance(root.translation) < if rig.near { 46.0 } else { 40.0 } * size);
        rig.near = near;
        for &(e, lod, surface) in &rig.draws {
            if let Ok(mut v) = visibility.get_mut(e) { v.set_if_neq(if lod == near { Visibility::Hidden } else { Visibility::Inherited }); }
            if let Some(s) = beaver.filter(|_| surface == 0) { if let Ok(mut m) = materials.get_mut(e) { let mat = models.fur(rig.species, &s.features, rig.wetness); if m.0 != mat { m.0 = mat; } } }
        }
        if dt == 0.0 && !clip_changed && preview.is_none() && rig.blend >= 1.0 { continue; }
        let duration = model.clips[clip].duration.max(0.01);
        let locomotion = matches!(want, "Walk" | "Run" | "Carry" | "CarryMouth" | "Climb");
        let stride = model.clips[clip].stride.max(0.01);
        rig.time += if locomotion { if preview.is_some() { dt } else if moved < 6.0 { (forward_moved / size / stride).min(dt * 5.5) * duration } else { 0.0 } } else if want == "Swim" && beaver.is_some() { dt * (speed * 1.3).clamp(0.16, 1.6) } else { dt };
        if let Some(phase) = preview.and_then(|p| p.0) { rig.time = phase * duration; rig.blend = 1.0; }
        rig.blend = (rig.blend + dt / 0.18).min(1.0);
        rig.pending += dt;
        if !near && !clip_changed && rig.pending < 0.09 && rig.blend >= 1.0 { continue; }
        rig.pending = 0.0;
        let time = if matches!(want, "Dead" | "Caught" | "Slap" | "SetDown") { rig.time.min(duration) } else { rig.time.rem_euclid(duration) };
        let rig_ref = &mut *rig;
        sample_into(model, clip, time, &mut rig_ref.scratch);
        let k = rig_ref.blend * rig_ref.blend * (3.0 - 2.0 * rig_ref.blend);
        for i in 0..rig_ref.pose.len() {
            let (from, to) = (rig_ref.from[i], rig_ref.scratch[i]);
            let p = Transform {
                translation: from.translation.lerp(to.translation, k),
                rotation: from.rotation.slerp(to.rotation, k),
                scale: from.scale.lerp(to.scale, k),
            };
            rig_ref.pose[i] = p;
            rig_ref.scratch[i] = p;
        }
        let j = &model.joints;
        if let Some(s) = beaver {
            let shape = looks_shape(&s.features);
            let torso_scale = shape.0 * Vec3::new(1.0 - 0.18 * s.look.thin + 0.14 * s.look.belly, 1.0 - 0.08 * s.look.cold, 1.0);
            let inv_torso = Vec3::ONE / torso_scale.max(Vec3::splat(0.25));
            if let Some(i) = j.torso { rig_ref.scratch[i].scale *= torso_scale; }
            for i in [j.chest, j.tail, j.hind_l, j.hind_r].into_iter().flatten() { rig_ref.scratch[i].scale *= inv_torso; }
            if let Some(i) = j.chest { rig_ref.scratch[i].rotation *= Quat::from_rotation_y(rig_ref.turn * 0.45); }
            if let Some(i) = j.head {
                rig_ref.scratch[i].scale *= shape.1 * (1.0 + 0.18 * s.kit);
                rig_ref.scratch[i].rotation *= Quat::from_rotation_y(rig_ref.turn * 0.55) * Quat::from_rotation_x(0.15 * s.look.tired + 0.12 * s.look.sad);
            }
            if let Some(i) = j.tail { rig_ref.scratch[i].scale *= shape.2 * (1.0 - 0.15 * s.kit); }
            if let Some(i) = j.root {
                rig_ref.scratch[i].translation.y -= 1.3 * s.look.sink + 0.40 * s.look.fade;
                rig_ref.scratch[i].rotation *= Quat::from_rotation_x(0.55 * s.look.sink) * Quat::from_rotation_z(0.025 * s.look.cold * (clock.0 * 42.0 + s.id as f32).sin());
            }
            if let Some(i) = j.front_l.filter(|_| s.look.hurt > 0.0) { rig_ref.scratch[i].rotation *= Quat::from_rotation_x(-0.35 * s.look.hurt); }
            let droop = 0.55 * s.look.tired.max(s.look.old * 0.65);
            if droop > 0.0 {
                if let (Some(l), Some(r)) = (j.eyelid_l, j.eyelid_r) {
                    let close_l = Quat::from_rotation_z(1.22) * Quat::from_rotation_x(0.28);
                    let close_r = Quat::from_rotation_z(-1.22) * Quat::from_rotation_x(0.28);
                    rig_ref.scratch[l].rotation = rig_ref.scratch[l].rotation.slerp(close_l, droop);
                    rig_ref.scratch[r].rotation = rig_ref.scratch[r].rotation.slerp(close_r, droop);
                } else {
                    for i in [j.eye_l, j.eye_r].into_iter().flatten() { rig_ref.scratch[i].scale.y *= 1.0 - 0.35 * s.look.tired.max(s.look.old * 0.7); }
                }
            }
        }
        if preview.is_some() && let Some(i) = j.root && let Some(m) = motion { rig_ref.scratch[i].translation.y += m.altitude / size; }
        for (i, &p) in rig_ref.scratch.iter().enumerate() { if let Ok(mut t) = parts.get_mut(rig_ref.nodes[i]) { *t = p; } }
        if let (Some(s), Some(props)) = (beaver, rig_ref.props) {
            let work = work_phase(s.pose, rig_ref.time, s.id as f32);
            let working = match s.pose {
                Pose::Dig if (0.32..0.90).contains(&work) => sim::buildings::Good::all().find(|g| g.row().worked_in_paws),
                Pose::Work | Pose::Mend if (0.08..0.76).contains(&work) => sim::buildings::Good::all().find(|g| g.row().worked_in_paws),
                Pose::Forage if (0.26..0.92).contains(&work) => Some(sim::buildings::Good::food()),
                _ => None,
            };
            let released = rig_ref.released.filter(|r| clock.0 - r.2 < 0.57).map(|r| (r.0, r.1));
            let load = s.load.or(released).or_else(|| working.map(|g| (g, sim::agents::load_size(g) * 0.3)));
            let carrying = load.map(|l| l.0);
            let paws = working.is_some() && s.load.is_none() || carrying.is_some_and(|g| g.row().held_in_paws);
            let (burst_kind, burst_tr) = action_burst(s.pose, rig_ref.time, s.id as f32);
            for (i, &e) in props.iter().enumerate() {
                let on = match i { 0 => carrying.is_some(), 1 => shows_wake(s.pose, s.wet) && speed > 0.08, _ => rig_ref.released.is_none() && burst_kind > 0 };
                if let Ok(mut v) = visibility.get_mut(e) { v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden }); }
            }
            if let Some((good, amount)) = load {
                resolve_world(&model.nodes, &rig_ref.scratch, &mut rig_ref.world, &mut rig_ref.done);
                let count = goods::count(amount, sim::agents::load_size(good), goods::LOAD_ITEMS).max(1);
                let want_mesh = models.loads[good.index()][(count - 1) as usize].clone();
                if let Ok(mut m) = meshes.get_mut(props[0]) { if m.0 != want_mesh { m.0 = want_mesh; } }
                if let Ok(mut t) = parts.get_mut(props[0]) {
                    let held = if paws && let (Some(fl), Some(fr)) = (j.foot_l, j.foot_r) {
                        let left = rig_ref.world[fl].transform_point3(Vec3::new(0.0, -0.015, 0.075));
                        let right = rig_ref.world[fr].transform_point3(Vec3::new(0.0, -0.015, 0.075));
                        let across = (right - left).normalize_or_zero();
                        let forward = across.cross(Vec3::Y).normalize_or_zero();
                        let up = forward.cross(across).normalize_or_zero();
                        Mat4::from_cols(across.extend(0.0), up.extend(0.0), forward.extend(0.0), ((left + right) * 0.5 + up * 0.04).extend(1.0))
                    } else if let Some(mouth) = j.mouth {
                        rig_ref.world[mouth] * Mat4::from_translation(Vec3::new(0.0, -0.01, 0.06))
                    } else {
                        let head = j.head.unwrap();
                        rig_ref.world[head] * model.bind_world[head].inverse() * Mat4::from_translation(Vec3::new(0.0, 0.61, 1.04))
                    };
                    *t = Transform::from_matrix(held);
                    t.scale *= LOAD_LOOK * 1.25 * if paws { 0.56 } else { 0.60 };
                }
            }
            if burst_kind > 0 {
                let want_mesh = match burst_kind { 2 => models.dig_clods.clone(), 3 => models.forage_bits.clone(), _ => models.chips.clone() };
                if let Ok(mut m) = meshes.get_mut(props[2]) { if m.0 != want_mesh { m.0 = want_mesh; } }
                if let Ok(mut t) = parts.get_mut(props[2]) { *t = burst_tr; }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(model: &Model, clip: usize, t: f32) -> Vec<Transform> {
        let mut pose = vec![Transform::IDENTITY; model.nodes.len()];
        sample_into(model, clip, t, &mut pose);
        pose
    }

    #[test]
    fn authored_beaver_asset_and_rig_contracts() {
        let mut meshes = Assets::<Mesh>::default();
        let mut binds = Assets::<SkinnedMeshInverseBindposes>::default();
        for (species, bytes) in super::super::species_assets::BYTES.into_iter().enumerate() {
            let file = gltf::Gltf::from_slice(bytes).unwrap();
            let texture = file.materials().next().unwrap().pbr_metallic_roughness().base_color_texture().expect("painted coat texture");
            assert!(matches!(texture.texture().source().source(), gltf::image::Source::View { .. }));
            let materials: Vec<_> = file.materials().collect();
            assert_eq!(materials.len(), 4);
            assert!(materials[0].normal_texture().is_some(), "beaver {species} missing normal map");
            assert!(materials[2].pbr_metallic_roughness().roughness_factor() < materials[0].pbr_metallic_roughness().roughness_factor());
            let model = load_gltf(&file, &mut meshes, &mut binds);
            assert!(model.nodes.iter().any(|n| n.name == format!("{}_Mesh", sim::fauna::Species::ALL[species].asset())));
            for &(name, stride) in super::super::species_assets::STRIDES[species] { assert!(stride.is_finite() && stride > 0.0 && model.clips.iter().any(|c| c.name == name)); }
            for name in ["Idle", "Walk", "Run", "Rest", "Forage", "Caught", "Dead", "Swim", "Push", "Gnaw", "Buck", "Carry", "CarryMouth", "Climb", "Work", "Dig", "Handle", "SetDown", "Mend", "Watch", "Court", "Groom", "Slap"] {
                assert!(model.clips.iter().any(|c| c.name == name), "species {species}: {name}");
            }
            assert!(model.joints.mouth.is_some() && model.joints.eyelid_l.is_some() && model.joints.eyelid_r.is_some());
            let lod_verts: usize = model.primitives.iter().filter(|p| p.lod).map(|p| meshes.get(&p.mesh).unwrap().count_vertices()).sum();
            assert!(lod_verts < 5000, "beaver {species} LOD bloated: {lod_verts} verts");
            for surface in 0..4 {
                for lod in [false, true] { assert!(model.primitives.iter().any(|p| p.material == surface && p.lod == lod), "missing beaver surface {surface}, LOD {lod}"); }
            }
            for p in &model.primitives {
                let mesh = meshes.get(&p.mesh).unwrap();
                assert!(mesh.count_vertices() > 0);
                let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else { panic!("missing brushwork UVs"); };
                assert!(uv.iter().flatten().all(|v| v.is_finite()));
                let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!("missing coat colors"); };
                assert!(colors.iter().any(|c| c[..3].iter().any(|v| *v < 0.98)));
                let Some(VertexAttributeValues::Float32x4(weights)) = mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT) else { panic!("missing skin weights"); };
                assert!(weights.iter().all(|w| (w.iter().sum::<f32>() - 1.0).abs() < 0.002));
                let Some(VertexAttributeValues::Uint16x4(indices)) = mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX) else { panic!("missing joints"); };
                let skin = &model.skins[p.skin.unwrap()];
                assert!(indices.iter().flatten().all(|&i| (i as usize) < skin.joints.len()));
            }
            let pose = |name: &str, fraction: f32| {
                let clip = model.clips.iter().position(|c| c.name == name).unwrap();
                sample(&model, clip, model.clips[clip].duration * fraction)
            };
            let (swim_a, swim_b, idle, grip, dead_a, dead_b) = (pose("Swim", 0.0), pose("Swim", 0.25), pose("Idle", 0.0), pose("Gnaw", 0.25), pose("Dead", 0.0), pose("Dead", 0.5));
            for (a, b) in dead_a.iter().zip(&dead_b) {
                assert!(a.translation.distance(b.translation) < 1e-4 && a.rotation.angle_between(b.rotation) < 1e-4);
            }
            for side in ["L", "R"] {
                let node = |name: String| model.nodes.iter().position(|n| n.name == name).unwrap();
                let front = node(format!("Front.{side}"));
                let hind = node(format!("Hind.{side}"));
                assert!(swim_a[front].rotation.angle_between(swim_b[front].rotation) < 0.01);
                assert!(swim_a[hind].rotation.angle_between(swim_b[hind].rotation) > 0.4);
                for digit in 0..5 {
                    let finger = node(format!("FingerFront{digit}.{side}"));
                    assert!(idle[finger].rotation.angle_between(grip[finger].rotation) > 0.25);
                    assert!(model.skins.iter().any(|s| s.joints.contains(&finger)));
                }
            }
            let walk_clip = model.clips.iter().position(|c| c.name == "Walk").unwrap();
            for fraction in [0.0, 0.25, 0.5, 0.75] {
                let globals = transforms(&model.nodes, &sample(&model, walk_clip, model.clips[walk_clip].duration * fraction));
                for (i, node) in model.nodes.iter().enumerate().filter(|(_, n)| n.name.starts_with("Foot")) {
                    let up = (globals[i] * model.bind_world[i].inverse()).transform_vector3(Vec3::Y);
                    assert!(up.y > 0.97, "{} rolls at {fraction}", node.name);
                }
            }
        }
    }
}
