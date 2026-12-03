use super::*;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::DynamicSkinnedMeshBounds;
use bevy::mesh::{Indices, VertexAttributeValues, skinning::{SkinnedMesh, SkinnedMeshInverseBindposes}};
use bevy::render::render_resource::PrimitiveTopology;
use gltf::animation::util::ReadOutputs;

#[derive(Clone)]
struct Node { name: String, parent: Option<usize>, rest: Transform }
struct Primitive { node: usize, mesh: Handle<Mesh>, skin: Option<usize>, lod: bool, material:usize }
struct Skin { bind: Handle<SkinnedMeshInverseBindposes>, joints: Vec<usize> }
struct Channel { node: usize, property: gltf::animation::Property, times: Vec<f32>, values: Vec<Vec4>, step: bool }
struct Clip { name: String, stride:f32, duration: f32, channels: Vec<Channel> }
struct Model { nodes: Vec<Node>, primitives: Vec<Primitive>, skins: Vec<Skin>, clips: Vec<Clip>, bind_world: Vec<Mat4> }

#[derive(Resource)]
pub(super) struct Art { models: Vec<Model>, materials: Vec<Vec<Handle<StandardMaterial>>> }

#[derive(Component)]
pub(super) struct Motion { pub species: usize, pub clip: &'static str, pub altitude: f32 }

#[derive(Component, Default)]
pub(super) struct Preview(pub Option<f32>);

#[derive(Component)]
pub(super) struct ArtRig {
    species: usize, nodes: Vec<Entity>, draws: Vec<(Entity,bool,usize)>, clip: usize, time: f32, blend: f32,
    from: Vec<Transform>, pose: Vec<Transform>, last: Vec3, pending: f32, props: Option<[Entity;4]>,
    last_load: Option<(sim::buildings::Good, f32)>, released: Option<(sim::buildings::Good, f32, f32)>,
}

fn transforms(nodes: &[Node], pose: &[Transform]) -> Vec<Mat4> {
    let mut world = vec![Mat4::IDENTITY; nodes.len()];
    fn resolve(i: usize, nodes: &[Node], pose: &[Transform], world: &mut [Mat4], done: &mut [bool]) {
        if done[i] { return; }
        let parent = if let Some(p) = nodes[i].parent { resolve(p,nodes,pose,world,done); world[p] } else { Mat4::IDENTITY };
        world[i] = parent * pose[i].to_matrix();
        done[i] = true;
    }
    let mut done = vec![false;nodes.len()];
    for i in 0..nodes.len() { resolve(i,nodes,pose,&mut world,&mut done); }
    world
}

fn load(bytes: &[u8], meshes: &mut Assets<Mesh>, bindposes: &mut Assets<SkinnedMeshInverseBindposes>) -> Model {
    let gltf = gltf::Gltf::from_slice(bytes).expect("valid authored GLB");
    let data = |_: gltf::Buffer<'_>| gltf.blob.as_deref();
    let mut nodes: Vec<Node> = gltf.nodes().map(|n| {
        let (p,q,s) = n.transform().decomposed();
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
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION,r.read_positions().expect("positions").collect::<Vec<_>>());
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL,r.read_normals().expect("normals").collect::<Vec<_>>());
            if let Some(uv)=r.read_tex_coords(0) {mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0,uv.into_f32().collect::<Vec<_>>());}
            if let Some(c) = r.read_colors(0) { mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR,c.into_rgba_f32().collect::<Vec<_>>()); }
            if let Some(j) = r.read_joints(0) { mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX,VertexAttributeValues::Uint16x4(j.into_u16().collect())); }
            if let Some(w) = r.read_weights(0) { mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT,w.into_f32().collect::<Vec<_>>()); }
            mesh.insert_indices(Indices::U32(r.read_indices().expect("triangles").into_u32().collect()));
            if n.skin().is_some() {mesh.generate_skinned_mesh_bounds().expect("skinned mesh bounds");}
            primitives.push(Primitive {node:n.index(),mesh:meshes.add(mesh),skin:n.skin().map(|s|s.index()),lod:n.name().unwrap_or("").ends_with("_LOD"),material:p.material().index().unwrap_or(0)});
        }
    }
    let clips = gltf.animations().map(|a| {
        let channels: Vec<Channel> = a.channels().map(|c| {
            let interpolation=c.sampler().interpolation();
            assert_ne!(interpolation,gltf::animation::Interpolation::CubicSpline,"export sampled animation curves");
            let r = c.reader(data);
            let values = match r.read_outputs().expect("animation values") {
                ReadOutputs::Translations(v) | ReadOutputs::Scales(v) => v.map(|v|Vec3::from_array(v).extend(0.0)).collect(),
                ReadOutputs::Rotations(v) => v.into_f32().map(Vec4::from_array).collect(),
                _ => panic!("unsupported authored animation channel"),
            };
            Channel {node:c.target().node().index(),property:c.target().property(),times:r.read_inputs().expect("animation times").collect(),values,step:interpolation==gltf::animation::Interpolation::Step}
        }).collect();
        Clip {stride:0.0,name:a.name().expect("named action").to_owned(),duration:channels.iter().filter_map(|c|c.times.last().copied()).fold(0.0,f32::max),channels}
    }).collect();
    let rest: Vec<_> = nodes.iter().map(|n|n.rest).collect();
    let bind_world = transforms(&nodes,&rest);
    Model {nodes,primitives,skins,clips,bind_world}
}

pub(super) fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut binds: ResMut<Assets<SkinnedMeshInverseBindposes>>, mut materials: ResMut<Assets<StandardMaterial>>, mut images:ResMut<Assets<Image>>, models:Res<Models>) {
    let bytes=super::species_assets::BYTES;
    let surfaces:Vec<Vec<_>>=bytes.iter().map(|b| {
        let file=gltf::Gltf::from_slice(b).expect("animal material");
        let textures:Vec<_>=file.images().map(|i| {
            let gltf::image::Source::View {view,mime_type}=i.source() else {panic!("embed animal textures");};
            let data=&file.blob.as_ref().unwrap()[view.offset()..view.offset()+view.length()];
            images.add(Image::from_buffer(data,bevy::image::ImageType::MimeType(mime_type),bevy::image::CompressedImageFormats::NONE,true,bevy::image::ImageSampler::linear(),RenderAssetUsages::default()).expect("painted texture"))
        }).collect();
        file.materials().map(|m| {
            let pbr=m.pbr_metallic_roughness();let c=pbr.base_color_factor();
            materials.add(StandardMaterial {base_color:Color::linear_rgba(c[0]*0.90,c[1]*0.90,c[2]*0.90,c[3]),base_color_texture:pbr.base_color_texture().map(|t|textures[t.texture().source().index()].clone()),perceptual_roughness:pbr.roughness_factor(),metallic:pbr.metallic_factor(),reflectance:0.18,cull_mode:if m.double_sided() {None} else {Some(bevy::render::render_resource::Face::Back)},double_sided:m.double_sided(),..default()})
        }).collect()
    }).collect();
    let texture=materials.get(&surfaces[0][0]).unwrap().base_color_texture.clone();
    for handle in models.fur.iter().flatten().flatten() {materials.get_mut(handle).unwrap().base_color_texture=texture.clone();}
    let models = bytes.into_iter().enumerate().map(|(i,b)| {let mut m=load(b,&mut meshes,&mut binds);for c in &mut m.clips {c.stride=super::species_assets::STRIDES[i].iter().find(|s|s.0==c.name).map_or(0.0,|s|s.1);}m}).collect();
    commands.insert_resource(Art {models,materials:surfaces});
}

pub(super) fn attach(mut commands: Commands, art: Res<Art>, models: Res<Models>, sim:Option<Res<crate::state::Sim>>, q: Query<(Entity,&Transform,Option<&BeaverSprite>,Option<&Motion>), (Without<ArtRig>,Or<(With<BeaverSprite>,With<Motion>)>)>) {
    for (root,tr,beaver,motion) in &q {
        let species = motion.map_or_else(||sim.as_ref().map_or(0,|s|sim::fauna::beaver(&s.0.resources.flora).index()),|m|m.species);
        let model = &art.models[species];
        let nodes: Vec<_> = model.nodes.iter().map(|n|commands.spawn((Name::new(n.name.clone()),n.rest,Visibility::Inherited)).id()).collect();
        for (i,n) in model.nodes.iter().enumerate() { commands.entity(nodes[i]).insert(ChildOf(n.parent.map_or(root,|p|nodes[p]))); }
        let mut draws = Vec::new();
        for p in &model.primitives {
            let mat=beaver.filter(|_|p.material==0).map_or_else(||art.materials[species][p.material].clone(),|s|models.fur(&s.features,s.wet));
            let mut e = commands.spawn((Mesh3d(p.mesh.clone()),MeshMaterial3d(mat.clone()),Transform::IDENTITY,if p.lod {Visibility::Hidden} else {Visibility::Inherited},ChildOf(nodes[p.node]),DynamicSkinnedMeshBounds));
            if let Some(s) = p.skin { let skin = &model.skins[s]; e.insert(SkinnedMesh {inverse_bindposes:skin.bind.clone(),joints:skin.joints.iter().map(|&i|nodes[i]).collect()}); }
            if let Some(s) = beaver { e.insert(crate::picking::Target::Beaver(sim::colony::BeaverId(s.id))); }
            draws.push((e.id(),p.lod,p.material));
        }
        let props = beaver.map(|_| [models.loads[0][0].clone(),models.wake.clone(),models.blob.clone(),models.chips.clone()].map(|mesh|commands.spawn((Mesh3d(mesh),MeshMaterial3d(models.white.clone()),Transform::IDENTITY,Visibility::Hidden,ChildOf(root))).id()));
        let pose: Vec<_> = model.nodes.iter().map(|n|n.rest).collect();
        commands.entity(root).insert(ArtRig {species,nodes,draws,clip:usize::MAX,time:0.0,blend:1.0,from:pose.clone(),pose,last:tr.translation,pending:0.0,props,last_load:None,released:None});
    }
}

fn sample(model: &Model, clip: usize, t: f32) -> Vec<Transform> {
    let mut pose: Vec<_> = model.nodes.iter().map(|n|n.rest).collect();
    for c in &model.clips[clip].channels {
        let hi = c.times.partition_point(|&x|x<=t).min(c.times.len()-1);
        let lo = hi.saturating_sub(1);
        let k = if lo==hi || c.step {0.0} else {((t-c.times[lo])/(c.times[hi]-c.times[lo]).max(1e-6)).clamp(0.0,1.0)};
        let (a,b) = (c.values[lo],c.values[hi]);
        match c.property {
            gltf::animation::Property::Translation => pose[c.node].translation=a.lerp(b,k).truncate(),
            gltf::animation::Property::Scale => pose[c.node].scale=a.lerp(b,k).truncate(),
            gltf::animation::Property::Rotation => pose[c.node].rotation=Quat::from_array(a.to_array()).slerp(Quat::from_array(b.to_array()),k),
            _ => {}
        }
    }
    pose
}

#[allow(clippy::too_many_arguments)]
pub(super) fn animate(
    art: Res<Art>, models: Res<Models>, clock: Res<RenderClock>, camera: Query<&GlobalTransform,With<MainCamera>>, focus: Res<portrait::PortraitFocus>,
    mut roots: Query<(&mut Transform,&mut ArtRig,Option<&BeaverSprite>,Option<&Motion>,Option<&SetDown>,Option<&Preview>,&Visibility)>,
    mut parts: Query<&mut Transform,Without<ArtRig>>, mut visibility: Query<&mut Visibility,Without<ArtRig>>,
    mut meshes: Query<&mut Mesh3d>, mut materials: Query<&mut MeshMaterial3d<StandardMaterial>>,
) {
    let dt = clock.1;
    let cam = camera.iter().next().map(|c|c.translation());
    for (mut root,mut rig,beaver,motion,set_down,preview,visible) in &mut roots {
        let model = &art.models[rig.species];
        let moved = root.translation.xz().distance(rig.last.xz());
        rig.last=root.translation;
        if *visible==Visibility::Hidden {continue;}
        let size=root.scale.x.max(0.01);
        let speed=if dt>0.0 && moved<6.0 {moved/dt/size} else {0.0};
        let mut want=motion.map_or("Idle".to_owned(),|m|m.clip.to_owned());
        if let Some(s)=beaver {
            if s.load.is_none() && let Some((good, amount))=rig.last_load {rig.released=Some((good,amount,clock.0));}
            rig.last_load=s.load;
            if s.load.is_some() || speed>0.15 || s.wet || s.look.dead.is_some() || rig.released.is_some_and(|r|clock.0-r.2>=0.8) {rig.released=None;}
            let pose=if set_down.is_some_and(|d|clock.0<d.until) {Pose::Handle} else {s.pose};
            want=format!("{pose:?}");
            if pose==Pose::Carry && s.load.is_some_and(|l|!l.0.row().held_in_paws) {want="CarryMouth".into();}
            if rig.released.is_some() {want="SetDown".into();}
            if s.look.dead.is_some_and(|(_,curled)|curled) {want="Rest".into();}
            if (0.0..0.7).contains(&(clock.0-s.look.slap)) {want="Slap".into();}
            let slope=if !s.wet {Quat::from_rotation_x(s.slope.x)*Quat::from_rotation_z(s.slope.y)} else {Quat::IDENTITY};
            root.rotation=root.rotation.slerp(Quat::from_rotation_y(s.yaw)*slope,if rig.clip==usize::MAX {1.0} else {1.0-(-dt*10.0).exp()});
        } else if want=="Move" {want=if speed>3.0 {"Run"} else if speed>0.12 {"Walk"} else {"Idle"}.into();}
        let clip=model.clips.iter().position(|c|c.name==want).unwrap_or_else(||model.clips.iter().position(|c|c.name=="Idle").expect("idle clip"));
        if rig.clip!=clip {
            rig.blend=if rig.clip==usize::MAX || dt==0.0 {1.0} else {0.0};
            rig.from=rig.pose.clone();rig.clip=clip;rig.time=if want=="Idle" {beaver.map_or(0.0,|s|(s.id%97) as f32*0.029)} else {0.0};
        }
        let duration=model.clips[clip].duration.max(0.01);
        let locomotion=matches!(want.as_str(),"Walk"|"Run"|"Carry"|"CarryMouth"|"Climb");
        let stride=model.clips[clip].stride.max(0.01);
        rig.time+=if locomotion {if preview.is_some() {dt} else if moved<6.0 {(moved/size/stride).min(dt*5.5)*duration} else {0.0}} else if want=="Swim" && beaver.is_some() {dt*(speed*1.3).clamp(0.16,1.6)} else {dt};
        if let Some(phase)=preview.and_then(|p|p.0) {rig.time=phase*duration;rig.blend=1.0;}
        rig.blend=(rig.blend+dt/0.18).min(1.0);
        let near=beaver.is_some_and(|b|focus.0==Some(b.id)) || cam.is_none_or(|c|c.distance(root.translation)<42.0*size);
        for &(e,lod,surface) in &rig.draws {
            if let Ok(mut v)=visibility.get_mut(e) {v.set_if_neq(if lod==near {Visibility::Hidden} else {Visibility::Inherited});}
            if let Some(s)=beaver.filter(|_|surface==0) {if let Ok(mut m)=materials.get_mut(e) {let mat=models.fur(&s.features,s.wet);if m.0!=mat {m.0=mat;}}}
        }
        rig.pending+=dt;
        if !near && rig.pending<0.09 && rig.blend>=1.0 {continue;}
        rig.pending=0.0;
        let time=if matches!(want.as_str(),"Dead"|"Caught"|"Slap"|"SetDown") {rig.time.min(duration)} else {rig.time.rem_euclid(duration)};
        let mut pose=sample(model,clip,time);
        for (i,p) in pose.iter_mut().enumerate() {
            let from=rig.from[i];let k=rig.blend*rig.blend*(3.0-2.0*rig.blend);
            p.translation=from.translation.lerp(p.translation,k);p.rotation=from.rotation.slerp(p.rotation,k);p.scale=from.scale.lerp(p.scale,k);
        }
        rig.pose=pose.clone();
        for (i,p) in pose.iter_mut().enumerate() {
            if let Some(s)=beaver {
                match model.nodes[i].name.as_str() {
                    "Torso" => p.scale*=looks_shape(&s.features).0*Vec3::new(1.0-0.18*s.look.thin+0.14*s.look.belly,1.0-0.08*s.look.cold,1.0),
                    "Head" => {p.scale*=looks_shape(&s.features).1*(1.0+0.18*s.kit);p.rotation*=Quat::from_rotation_x(0.15*s.look.tired+0.12*s.look.sad);},
                    "Tail" => p.scale*=looks_shape(&s.features).2*(1.0-0.15*s.kit),
                    "Root" => {
                        p.translation.y-=1.3*s.look.sink+0.40*s.look.fade;
                        p.rotation*=Quat::from_rotation_z(0.025*s.look.cold*(clock.0*42.0+s.id as f32).sin());
                    },
                    "Front.L" if s.look.hurt>0.0 => p.rotation*=Quat::from_rotation_x(-0.35*s.look.hurt),
                    "Eye.L"|"Eye.R" => p.scale.y*=1.0-0.35*s.look.tired.max(s.look.old*0.7),
                    _=>{}
                }
            }
            if preview.is_some() && model.nodes[i].name=="Root" {if let Some(m)=motion {p.translation.y+=m.altitude/size;}}
            if let Ok(mut t)=parts.get_mut(rig.nodes[i]) {*t=*p;}
        }
        if let (Some(s),Some(props))=(beaver,rig.props) {
            let globals=transforms(&model.nodes,&pose);
            let head=model.nodes.iter().position(|n|n.name=="Head").unwrap();
            let head_delta=globals[head]*model.bind_world[head].inverse();
            let work=work_phase(s.pose,rig.time,s.id as f32);
            let working=match s.pose {
                Pose::Dig if (0.32..0.90).contains(&work) => sim::buildings::Good::all().find(|g|g.row().worked_in_paws),
                Pose::Work|Pose::Mend if (0.08..0.76).contains(&work) => sim::buildings::Good::all().find(|g|g.row().worked_in_paws),
                Pose::Forage if (0.26..0.92).contains(&work) => Some(sim::buildings::Good::food()),
                _=>None,
            };
            let released=rig.released.filter(|r|clock.0-r.2<0.57).map(|r|(r.0,r.1));
            let load=s.load.or(released).or_else(||working.map(|g|(g,sim::agents::load_size(g)*0.3)));
            let carrying=load.map(|l|l.0);
            let paws=working.is_some() && s.load.is_none() || carrying.is_some_and(|g|g.row().held_in_paws);
            for (i,&e) in props.iter().enumerate() {
                let on=match i {0=>carrying.is_some(),1=>shows_wake(s.pose,s.wet)&&speed>0.08,2=>!s.wet,_=>rig.released.is_none()&&action_burst(s.pose,rig.time,s.id as f32).0>0};
                if let Ok(mut v)=visibility.get_mut(e) {v.set_if_neq(if on {Visibility::Inherited} else {Visibility::Hidden});}
            }
            if let Some((good,amount))=load {
                let count=goods::count(amount,sim::agents::load_size(good),goods::LOAD_ITEMS).max(1);
                if let Ok(mut m)=meshes.get_mut(props[0]) {m.0=models.loads[good.index()][(count-1) as usize].clone();}
                if let Ok(mut t)=parts.get_mut(props[0]) {
                    let held=if paws {
                        let paw=|name:&str,side:f32| {
                            let i=model.nodes.iter().position(|n|n.name==name).unwrap();
                            (globals[i]*model.bind_world[i].inverse()).transform_point3(Vec3::new(side*0.36,0.05,0.53))
                        };
                        let (left,right)=(paw("FootFront.L",-1.0),paw("FootFront.R",1.0));
                        let across=(right-left).normalize_or_zero();
                        let forward=across.cross(Vec3::Y).normalize_or_zero();
                        let up=forward.cross(across).normalize_or_zero();
                        Mat4::from_cols(across.extend(0.0),up.extend(0.0),forward.extend(0.0),((left+right)*0.5+up*0.04).extend(1.0))
                    } else {head_delta*Mat4::from_translation(Vec3::new(0.0,0.61,1.04))};
                    *t=Transform::from_matrix(held);
                    t.scale*=LOAD_LOOK*1.25*if paws {0.56} else {0.60};
                }
            }
            for (i,mat,pos) in [(1,models.wake_mat.clone(),Vec3::new(0.0,0.02,0.88)),(2,models.blob_mat.clone(),Vec3::new(0.0,0.03,0.0))] {
                if let Ok(mut m)=materials.get_mut(props[i]) {m.0=mat;}
                if let Ok(mut t)=parts.get_mut(props[i]) {t.translation=pos;}
            }
            let (kind,tr)=action_burst(s.pose,rig.time,s.id as f32);
            if kind>0 {
                if let Ok(mut m)=meshes.get_mut(props[3]) {m.0=match kind {2=>models.dig_clods.clone(),3=>models.forage_bits.clone(),_=>models.chips.clone()};}
                if let Ok(mut t)=parts.get_mut(props[3]) {*t=tr;}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_asset_contract() {
        let mut meshes=Assets::<Mesh>::default();
        let mut binds=Assets::<SkinnedMeshInverseBindposes>::default();
        let assets=super::super::species_assets::BYTES;
        for (species,bytes) in assets.into_iter().enumerate() {
            let file=gltf::Gltf::from_slice(bytes).unwrap();
            if !sim::fauna::Species::ALL[species].bird() {let texture=file.materials().next().unwrap().pbr_metallic_roughness().base_color_texture().expect("painted coat texture");assert!(matches!(texture.texture().source().source(),gltf::image::Source::View {..}));}
            let model=load(bytes,&mut meshes,&mut binds);
            assert!(model.nodes.iter().any(|n|n.name==format!("{}_Mesh",sim::fauna::Species::ALL[species].asset())));
            for &(name,stride) in super::super::species_assets::STRIDES[species] {assert!(stride.is_finite() && stride>0.0 && model.clips.iter().any(|c|c.name==name));}
            assert!(model.primitives.iter().any(|p|p.lod));
            assert!(model.primitives.iter().any(|p|!p.lod));
            assert!(model.nodes.iter().any(|n|n.name=="Head"));
            for name in ["Idle","Walk","Run","Rest","Forage","Caught","Dead"] {assert!(model.clips.iter().any(|c|c.name==name),"species {species}: {name}");}
            if species<2 {
                for name in ["Swim","Push","Gnaw","Buck","Carry","CarryMouth","Climb","Work","Dig","Handle","SetDown","Mend","Watch","Court","Groom","Slap"] {assert!(model.clips.iter().any(|c|c.name==name),"{name}");}
                let materials:Vec<_>=file.materials().collect();
                assert_eq!(materials.len(),4);
                assert!(materials[2].pbr_metallic_roughness().roughness_factor()<materials[0].pbr_metallic_roughness().roughness_factor());
                for surface in 0..4 {
                    for lod in [false,true] {assert!(model.primitives.iter().any(|p|p.material==surface&&p.lod==lod),"missing beaver surface {surface}, LOD {lod}");}
                }
            }
            for (i,c) in model.clips.iter().enumerate() {
                assert!(c.duration>0.0);
                for channel in &c.channels {
                    assert_eq!(channel.times.len(),channel.values.len());
                    assert!(channel.times.windows(2).all(|v|v[1]>v[0]));
                    assert!(channel.values.iter().all(|v|v.is_finite()));
                }
                for t in [0.0,c.duration*0.5,c.duration] {
                    let pose=sample(&model,i,t);
                    assert!(transforms(&model.nodes,&pose).iter().all(|m|m.is_finite()));
                }
            }
            for p in &model.primitives {
                let mesh=meshes.get(&p.mesh).unwrap();
                assert!(mesh.count_vertices()>0);
                let Some(VertexAttributeValues::Float32x2(uv))=mesh.attribute(Mesh::ATTRIBUTE_UV_0) else {panic!("missing brushwork UVs");};
                assert!(uv.iter().flatten().all(|v|v.is_finite()));
                let Some(VertexAttributeValues::Float32x4(colors))=mesh.attribute(Mesh::ATTRIBUTE_COLOR) else {panic!("missing coat colors");};
                assert!(colors.iter().any(|c|c[..3].iter().any(|v|*v<0.98)),"export actual painted colors, not white placeholders");
                let Some(VertexAttributeValues::Float32x4(weights))=mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT) else {panic!("missing skin weights");};
                assert!(weights.iter().all(|w|(w.iter().sum::<f32>()-1.0).abs()<0.002));
                let Some(VertexAttributeValues::Uint16x4(indices))=mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX) else {panic!("missing joints");};
                let skin=&model.skins[p.skin.unwrap()];
                assert!(indices.iter().flatten().all(|&i|(i as usize)<skin.joints.len()));
            }
        }
    }

    #[test]
    fn beaver_uses_hind_feet_to_swim_and_front_fingers_to_grip() {
        let mut meshes=Assets::<Mesh>::default();let mut binds=Assets::<SkinnedMeshInverseBindposes>::default();
        let model=load(include_bytes!("../../assets/models/species/north_american_beaver.glb"),&mut meshes,&mut binds);
        let pose=|name:&str,fraction:f32| {
            let clip=model.clips.iter().position(|c|c.name==name).unwrap();
            sample(&model,clip,model.clips[clip].duration*fraction)
        };
        let swim_a=pose("Swim",0.0);let swim_b=pose("Swim",0.25);let idle=pose("Idle",0.0);let grip=pose("Gnaw",0.25);
        for side in ["L","R"] {
            let node=|name:String|model.nodes.iter().position(|n|n.name==name).unwrap();
            let front=node(format!("Front.{side}"));let hind=node(format!("Hind.{side}"));
            assert!(swim_a[front].rotation.angle_between(swim_b[front].rotation)<0.01,"front hands should stay tucked during swimming");
            assert!(swim_a[hind].rotation.angle_between(swim_b[hind].rotation)>0.4,"hind feet need a propulsion stroke");
            for digit in 0..5 {
                let finger=node(format!("FingerFront{digit}.{side}"));
                assert!(idle[finger].rotation.angle_between(grip[finger].rotation)>0.25,"grasping fingers must curl");
                assert!(model.skins.iter().any(|s|s.joints.contains(&finger)),"finger must be part of the exported skin");
            }
        }
    }

    #[test]
    fn wildlife_rest_and_forage_keep_feet_above_ground() {
        let assets:[(&str,&[u8]);4]=[("wolf",include_bytes!("../../assets/models/species/gray_wolf.glb")),("deer",include_bytes!("../../assets/models/species/white_tailed_deer.glb")),("rabbit",include_bytes!("../../assets/models/species/snowshoe_hare.glb")),("bird",include_bytes!("../../assets/models/species/american_robin.glb"))];
        for (name,bytes) in assets {
            let mut meshes=Assets::<Mesh>::default();let mut binds=Assets::<SkinnedMeshInverseBindposes>::default();
            let model=load(bytes,&mut meshes,&mut binds);
            for action in ["Rest","Forage"] {
                let clip=model.clips.iter().position(|c|c.name==action).unwrap();
                for fraction in [0.0,0.25,0.5,0.75] {
                    let globals=transforms(&model.nodes,&sample(&model,clip,model.clips[clip].duration*fraction));
                    for (i,node) in model.nodes.iter().enumerate().filter(|(_,n)|n.name.starts_with("Foot")) {
                        let delta=globals[i]*model.bind_world[i].inverse();
                        let position=model.bind_world[i].transform_point3(Vec3::ZERO);
                        let sole=Vec3::new(position.x,0.02,position.z);
                        assert!(delta.transform_point3(sole).y>=-0.015,"{name} {action} {} sinks at {fraction}",node.name);
                        assert!(delta.transform_vector3(Vec3::Y).y>0.97,"{name} {action} {} rolls into the ground",node.name);
                    }
                }
            }
            if name=="bird" {
                let clip=model.clips.iter().position(|c|c.name=="Fly").unwrap();
                for fraction in [0.0,0.25,0.5,0.75] {
                    let globals=transforms(&model.nodes,&sample(&model,clip,model.clips[clip].duration*fraction));
                    for (i,_) in model.nodes.iter().enumerate().filter(|(_,n)|n.name.starts_with("Foot")) {
                        assert!(globals[i].transform_point3(Vec3::ZERO).y>0.20,"robin feet must tuck during flight");
                    }
                }
            }
        }
    }

    #[test]
    fn resting_beaver_keeps_paws_and_tail_above_ground() {
        let mut meshes=Assets::<Mesh>::default();let mut binds=Assets::<SkinnedMeshInverseBindposes>::default();
        let model=load(include_bytes!("../../assets/models/species/north_american_beaver.glb"),&mut meshes,&mut binds);
        let clip=model.clips.iter().position(|c|c.name=="Rest").unwrap();
        for fraction in [0.0,0.25,0.5,0.75] {
            let globals=transforms(&model.nodes,&sample(&model,clip,model.clips[clip].duration*fraction));
            for (i,node) in model.nodes.iter().enumerate().filter(|(_,n)|n.name.starts_with("Foot")) {
                assert!(globals[i].transform_point3(Vec3::ZERO).y>0.035,"{} sinks at {fraction}",node.name);
                assert!((globals[i]*model.bind_world[i].inverse()).transform_vector3(Vec3::Y).y>0.98);
            }
            let tail=model.nodes.iter().position(|n|n.name=="Tail").unwrap();
            assert!((globals[tail]*model.bind_world[tail].inverse()).transform_point3(Vec3::new(0.0,0.025,-2.19)).y>0.0);
        }
    }

    #[test]
    fn beaver_stride_keeps_the_belly_supported() {
        let mut meshes=Assets::<Mesh>::default();let mut binds=Assets::<SkinnedMeshInverseBindposes>::default();
        let model=load(include_bytes!("../../assets/models/species/north_american_beaver.glb"),&mut meshes,&mut binds);
        let clip=model.clips.iter().position(|c|c.name=="Walk").unwrap();
        let primitive=model.primitives.iter().find(|p|!p.lod).unwrap();
        let mesh=meshes.get(&primitive.mesh).unwrap();let skin=&model.skins[primitive.skin.unwrap()];let bind=binds.get(&skin.bind).unwrap();
        let VertexAttributeValues::Float32x3(positions)=mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap() else {panic!()};
        let VertexAttributeValues::Uint16x4(joints)=mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX).unwrap() else {panic!()};
        let VertexAttributeValues::Float32x4(weights)=mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT).unwrap() else {panic!()};
        let belly:Vec<_>=positions.iter().enumerate().filter(|(_,p)|p[0].abs()<0.30&&(0.16..0.45).contains(&p[1])&&(-0.35..0.25).contains(&p[2])).map(|(i,_)|i).collect();
        assert!(belly.len()>10);
        for fraction in [0.0,0.125,0.25,0.375,0.5,0.625,0.75,0.875] {
            let globals=transforms(&model.nodes,&sample(&model,clip,model.clips[clip].duration*fraction));
            for (i,node) in model.nodes.iter().enumerate().filter(|(_,n)|n.name.starts_with("Foot")) {
                let up=(globals[i]*model.bind_world[i].inverse()).transform_vector3(Vec3::Y);
                assert!(up.y>0.97,"{} rolls into the floor at {fraction}",node.name);
            }
            for &i in &belly {
                let point=Vec3::from_array(positions[i]);let mut animated=Vec3::ZERO;
                for k in 0..4 {let joint=joints[i][k] as usize;animated+=(globals[skin.joints[joint]]*bind[joint]).transform_point3(point)*weights[i][k];}
                assert!(animated.y>point.y-0.13,"belly pulled into stride at {fraction}: {point:?} -> {animated:?}");
            }
        }
    }
}
