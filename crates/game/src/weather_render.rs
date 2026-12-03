use crate::camera::OrbitCamera;
use crate::state::Sim;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

pub struct WeatherRenderPlugin;

impl Plugin for WeatherRenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (spawn_precip,spawn_surface_fx)).add_systems(Update, (fall,surface_fx).after(crate::sim_driver::step_sim));
    }
}

const RAIN: usize = 900;
const SNOW: usize = 700;

#[derive(Component)]
struct Precip {
    snow: bool,
    i: u32,
}

fn spawn_precip(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let streak = meshes.add(Cuboid::new(0.015, 0.95, 0.015));
    let flake = meshes.add(Cuboid::new(0.32, 0.14, 0.32));
    let unlit = |c: Color| StandardMaterial { base_color: c, unlit: true, alpha_mode: AlphaMode::Blend, ..default() };
    let rain = materials.add(unlit(Color::srgba(0.84, 0.91, 0.98, 0.22)));
    let snow = materials.add(unlit(Color::srgba(0.98, 0.99, 1.0, 0.78)));
    for (n, is_snow, mesh, mat) in [(RAIN, false, &streak, &rain), (SNOW, true, &flake, &snow)] {
        for i in 0..n {
            commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::default(), Visibility::Hidden, NotShadowCaster, Precip { snow: is_snow, i: i as u32 }));
        }
    }
}

fn hash(i: u32, salt: u32) -> f32 {
    let mut z = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (salt as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

pub fn wind_direction(days:f64)->Vec2 {Vec2::from_angle(1.1+0.6*(days as f32*0.37).sin())}

fn wrap(x: f32, centre: f32, width: f32) -> f32 {
    centre + (x - centre + width * 0.5).rem_euclid(width) - width * 0.5
}

fn fall(time: Res<Time>, clock: Option<Res<crate::sim_driver::SimClock>>, sim: Option<Res<Sim>>, wind_state: Option<Res<crate::entities_render::foliage::Wind>>, orbit: Option<Res<OrbitCamera>>, mut anim_t: Local<f32>, mut active: Local<bool>, mut q: Query<(&Precip, &mut Transform, &mut Visibility)>) {
    let Some(orbit) = orbit else { return };
    if !clock.as_ref().is_some_and(|c| c.paused) && !wind_state.as_ref().is_some_and(|w|w.paused) {
        *anim_t = (*anim_t + time.delta_secs()).rem_euclid(10_000.0);
    }
    let (rain_mm,snow_mm,wind)=if let Some(s)=sim {
        let now=s.0.water.sky.at(s.0.time_days);
        (now.rain*1000.0,now.snow*1000.0,wind_direction(s.0.time_days)*now.wind)
    } else if let Some(w)=wind_state {(w.rain*12.0,w.snow*7.0,w.direction*w.strength)} else {return;};
    let amount = |mm: f32| if mm < 0.4 { 0.0 } else { (0.35 + mm / 22.0).min(1.0) };
    let (rain_on, snow_on) = (amount(rain_mm), amount(snow_mm));
    if rain_on == 0.0 && snow_on == 0.0 {
        if *active {
            *active = false;
            for (_, _, mut vis) in &mut q { vis.set_if_neq(Visibility::Hidden); }
        }
        return;
    }
    *active = true;
    let t = *anim_t;
    let d = orbit.distance;
    let eye = orbit.eye();
    let near_sq = (d * 0.24).max(3.5).powi(2);
    let (w, h) = ((d * 0.95).clamp(10.0, 145.0), (d * 0.65).clamp(8.0, 110.0));
    let c = orbit.target;
    let scale = (d / 40.0).clamp(0.4, 4.0);
    for (p, mut tr, mut vis) in &mut q {
        let (n, on) = if p.snow { (SNOW, snow_on) } else { (RAIN, rain_on) };
        let shown = (p.i as f32) < on * n as f32;
        if !shown {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let (hx, hz, hy) = (hash(p.i, 1), hash(p.i, 2), hash(p.i, 3));
        if p.snow {
            let speed = 1.1 + 0.6 * hash(p.i, 4);
            let fallen = t * speed * scale.sqrt() + hy * h;
            let y = c.y + h * 0.8 - fallen.rem_euclid(h);
            let sway = (t * (0.8 + hash(p.i, 5)) + hx * 6.3).sin() * 0.4 * scale;
            let x = wrap(hx * 600.0 + wind.x * fallen * 1.5 + sway, c.x, w);
            let z = wrap(hz * 600.0 + wind.y * fallen * 1.5, c.z, w);
            let pos = Vec3::new(x, y, z);
            if pos.distance_squared(eye) < near_sq {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            }
            vis.set_if_neq(Visibility::Inherited);
            let spin = Quat::from_euler(EulerRot::YXZ, t * (1.1 + hx) + hy * 6.0, t * (0.8 + hz) + hx * 4.0, t * 0.6);
            *tr = Transform::from_translation(pos).with_rotation(spin).with_scale(Vec3::splat(0.085 * scale.sqrt()));
        } else {
            let speed = 11.0 + 4.0 * hash(p.i, 4);
            let fallen = t * speed * scale.sqrt() + hy * h;
            let y = c.y + h * 0.8 - fallen.rem_euclid(h);
            let lean = wind * 0.55;
            let x = wrap(hx * 600.0 + lean.x * fallen, c.x, w);
            let z = wrap(hz * 600.0 + lean.y * fallen, c.z, w);
            let pos = Vec3::new(x, y, z);
            if pos.distance_squared(eye) < near_sq {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            }
            vis.set_if_neq(Visibility::Inherited);
            let len = 0.48 * scale.sqrt();
            let tilt = Quat::from_rotation_arc(Vec3::Y, Vec3::new(-lean.x, 1.0, -lean.y).normalize());
            *tr = Transform::from_translation(pos).with_rotation(tilt).with_scale(Vec3::new(scale.sqrt(), len, scale.sqrt()));
        }
    }
}

#[derive(Resource)]
struct SurfaceFx {mesh:Handle<Mesh>,entity:Entity,trees:Vec<Vec3>,next_refresh:f32}

fn spawn_surface_fx(mut commands:Commands,mut meshes:ResMut<Assets<Mesh>>,mut materials:ResMut<Assets<StandardMaterial>>) {
    let mesh=meshes.add(Plane3d::default().mesh().size(0.001,0.001));
    let mat=materials.add(StandardMaterial {base_color:Color::WHITE,unlit:true,alpha_mode:AlphaMode::Blend,cull_mode:None,..default()});
    let entity=commands.spawn((Mesh3d(mesh.clone()),MeshMaterial3d(mat),Transform::IDENTITY,Visibility::Hidden,NotShadowCaster,bevy::camera::visibility::NoFrustumCulling)).id();
    commands.insert_resource(SurfaceFx {mesh,entity,trees:Vec::new(),next_refresh:0.0});
}

fn surface_fx(sim:Option<Res<Sim>>,wind:Res<crate::entities_render::foliage::Wind>,orbit:Option<Res<OrbitCamera>>,mut fx:ResMut<SurfaceFx>,mut meshes:ResMut<Assets<Mesh>>,mut vis:Query<&mut Visibility>) {
    let Some(orbit)=orbit else {return;};
    let enabled=wind.rain>0.02 || wind.autumn>0.05;
    if let Ok(mut v)=vis.get_mut(fx.entity) {v.set_if_neq(if enabled {Visibility::Inherited} else {Visibility::Hidden});}
    if !enabled {return;}
    let t=wind.time;
    if t>=fx.next_refresh {
        fx.next_refresh=t+1.0;fx.trees.clear();
        if let Some(s)=&sim {
            for r in s.0.resources.items().iter().filter(|r|r.kind.is_tree()&&!r.snag) {
                let Some(species)=r.species.filter(|sp|!sp.row().look.evergreen) else {continue;};
                let p=crate::flow::cell_world(&s.0.height,(r.cell.0 as f32+0.5,r.cell.1 as f32+0.5));
                if p.distance_squared(orbit.target)>45.0*45.0 || crate::fog_render::unexplored(&s.0,r.cell) {continue;}
                let height=(species.row().look.centre+species.row().look.radius[1])*crate::entities_render::sim_sync::growing_scale(sim::forestry::TreeStage::of_age(r.age_days),r.growth()).y;
                fx.trees.push(p+Vec3::Y*(height*0.75).max(0.4));
                if fx.trees.len()>=48 {break;}
            }
        } else {for i in 0..16 {fx.trees.push(Vec3::new((i%4) as f32*4.0-6.0,4.0,(i/4) as f32*3.0-4.0));}}
    }
    let mut positions=Vec::new();let mut normals=Vec::new();let mut colors=Vec::new();let mut indices=Vec::new();
    let mut quad=|points:[Vec3;4],color:[f32;4]| {
        let base=positions.len() as u32;
        for p in points {positions.push(p.to_array());normals.push([0.0,1.0,0.0]);colors.push(color);}
        indices.extend_from_slice(&[base,base+1,base+2,base,base+2,base+3]);
    };
    let radius=(orbit.distance*0.4).clamp(5.0,30.0);
    for i in 0..(96.0*wind.rain) as u32 {
        let phase=(t*(1.4+hash(i,4)*0.7)+hash(i,3)).fract();
        let x=orbit.target.x+(hash(i,1)*2.0-1.0)*radius;let z=orbit.target.z+(hash(i,2)*2.0-1.0)*radius;
        let y=if let Some(s)=&sim {
            let c=crate::flow::world_cell(&s.0.height,Vec3::new(x,0.0,z));
            let cell=(c.0.max(0.0) as usize,c.1.max(0.0) as usize);
            if crate::fog_render::unexplored(&s.0,cell) {continue;}
            crate::flow::height_at_world(&s.0.height,x,z)+s.0.water.depth.get(cell.0,cell.1).copied().unwrap_or(0.0)+s.0.water.dam_height.get(cell.0,cell.1).copied().unwrap_or(0.0)
        } else {0.0};
        let center=Vec3::new(x,y+0.025,z);let r=0.025+phase*0.17;let color=[0.68,0.82,0.91,(1.0-phase)*0.45];
        for k in 0..10 {
            let a=k as f32*std::f32::consts::TAU/10.0;let b=(k+1) as f32*std::f32::consts::TAU/10.0;
            let u=Vec3::new(a.cos(),0.0,a.sin());let v=Vec3::new(b.cos(),0.0,b.sin());
            quad([center+u*r,center+v*r,center+v*(r+0.012),center+u*(r+0.012)],color);
        }
    }
    for (i,&origin) in fx.trees.iter().enumerate().take((48.0*wind.autumn) as usize) {
        let phase=(t*(0.16+hash(i as u32,7)*0.08)+hash(i as u32,5)).fract();
        let drift=wind.direction*wind.strength*phase*1.4;
        let ground=sim.as_ref().map_or(0.0,|s|crate::flow::height_at_world(&s.0.height,origin.x,origin.z));
        let center=origin+Vec3::new(drift.x+(t*1.8+i as f32).sin()*0.25,-phase*(origin.y-ground).max(0.0),drift.y+(t*1.4+i as f32).cos()*0.22);
        let spin=Quat::from_euler(EulerRot::XYZ,t*1.6+i as f32,t*1.2,t*0.8);
        let a=spin*Vec3::X*0.075;let b=spin*Vec3::Z*0.13;
        quad([center-a,center-b,center+a,center+b],[0.62+hash(i as u32,9)*0.20,0.24+hash(i as u32,10)*0.18,0.05,(1.0-phase).min(0.3)*3.0]);
    }
    if let Some(mut mesh)=meshes.get_mut(&fx.mesh) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION,positions);mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL,normals);mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR,colors);mesh.insert_indices(bevy::mesh::Indices::U32(indices));
    }
}
