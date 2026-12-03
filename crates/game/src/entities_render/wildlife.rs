use super::authored::Motion;
use super::wolf::{ground_pt, terrain_slope, WolfTrack};
use super::sim_view::cell_xz;
use crate::state::Sim;
use bevy::prelude::*;
use sim::wildlife::{Doing, Kind};

pub struct WildlifePlugin;

impl Plugin for WildlifePlugin {
    fn build(&self, app: &mut App) { app.add_systems(Update, drive); }
}

#[derive(Component)]
pub(super) struct Wild(u32);

#[derive(Component)]
pub(super) struct Carcass(u64);

#[derive(Component)]
pub(super) struct Beast { kind: Kind, size: f32, last: Option<Vec2>, speed: f32, bank: f32, yaw: f32 }

fn spawn(commands: &mut Commands, kind: Kind, id: u32, at: Transform) -> Entity {
    let (species, base) = match kind {Kind::Deer=>(2,1.0),Kind::Rabbit=>(3,0.32),Kind::Bird=>(4,0.36)};
    let size = base * (0.9 + 0.2 * (id.wrapping_mul(7919) % 1000) as f32 / 1000.0);
    commands.spawn((at.with_scale(Vec3::splat(size)),Visibility::Inherited,
        Beast {kind,size,last:None,speed:0.0,bank:0.0,yaw:at.rotation.to_euler(EulerRot::YXZ).0},
        Motion {species,clip:"Idle",altitude:0.0})).id()
}

fn carcass_key(c: &sim::wildlife::Carcass) -> u64 {
    c.died.to_bits() ^ ((c.pos.0.to_bits() as u64) << 32) ^ c.pos.1.to_bits() as u64
}

#[allow(clippy::too_many_arguments)]
pub(super) fn drive(
    mut commands: Commands, sim: Res<Sim>, render: Res<super::RenderClock>, clock: Option<Res<crate::sim_driver::SimClock>>,
    mut epoch: Local<Option<u64>>,
    mut beasts: Query<(Entity,&mut Beast,&mut Transform,&mut Visibility,&mut Motion,Option<&mut WolfTrack>,Option<&Wild>,Option<&Carcass>)>,
) {
    let s=&sim.0;
    let fresh=*epoch!=Some(s.instance);
    *epoch=Some(s.instance);
    let smoothing=clock.as_ref().map_or(1.0,|c|c.speed.smoothing());
    let now=clock.as_ref().map_or(s.time_days,|c|c.render_days(s.time_days));
    let dt=render.1;
    let (mut seen,mut dead_seen)=(Vec::new(),Vec::new());
    for (e,mut b,mut tr,mut vis,mut motion,track,wild,carcass) in &mut beasts {
        if fresh {commands.entity(e).despawn();continue;}
        if let Some(&Carcass(key))=carcass {
            let Some(c)=s.wildlife.carcasses.iter().find(|c|carcass_key(c)==key) else {commands.entity(e).despawn();continue;};
            dead_seen.push(key);
            let age=((s.time_days-c.died)/sim::wildlife::CARCASS_DAYS) as f32;
            tr.translation=ground_pt(s,cell_xz(s,c.pos))-Vec3::Y*0.3*b.size*crate::seasonal::smooth(0.8,1.0,age);
            motion.clip="Dead";
            motion.altitude=0.0;
        } else if let (Some(&Wild(id)),Some(mut track))=(wild,track) {
            let Some(a)=s.wildlife.get(id) else {commands.entity(e).despawn();continue;};
            seen.push(id);
            let (xz,going)=track.advance(s,&a.track,a.pos,60.0,6.0,now,dt.max(0.0001),smoothing);
            tr.translation=ground_pt(s,xz);
            if dt>0.0 {
                let d=b.last.map_or(0.0,|p|p.distance(xz));
                b.last=Some(xz);
                let speed=if d<6.0 {d/dt} else {0.0};
                b.speed+=(speed-b.speed)*crate::sim_driver::ease_k(dt,6.0,smoothing);
                let yaw=going.map_or(a.heading,|d|d.x.atan2(d.y));
                let turn=(yaw-b.yaw+std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)-std::f32::consts::PI;
                b.yaw=yaw;
                let flying=b.kind==Kind::Bird && matches!(a.doing,Doing::Flee|Doing::Leave);
                let altitude=if flying {3.5} else {0.0};
                motion.altitude+=(altitude-motion.altitude)*(1.0-(-dt*if flying {2.2} else {1.3}).exp());
                let bank=if motion.altitude>0.2 {(-turn/dt*0.22).clamp(-0.55,0.55)} else {0.0};
                b.bank+=(bank-b.bank)*(1.0-(-dt*5.0).exp());
                let slope=if b.kind==Kind::Bird {Quat::from_rotation_z(b.bank)} else {terrain_slope(&s.height,xz,yaw)};
                tr.rotation=tr.rotation.slerp(Quat::from_rotation_y(yaw)*slope,crate::sim_driver::ease_k(dt,8.0,smoothing));
            }
            motion.clip=if a.doing==Doing::Caught {"Caught"} else if motion.altitude>0.08 {"Fly"} else if b.speed>0.1 {"Move"} else {
                match a.doing {Doing::Feed {..}=>"Forage",Doing::Rest {..}|Doing::Digest {..}=>"Rest",_=>"Idle"}
            };
        }
        let cell=crate::flow::world_cell(&s.height,tr.translation);
        let hide=crate::fog_render::unexplored(s,(cell.0.max(0.0) as usize,cell.1.max(0.0) as usize));
        vis.set_if_neq(if hide {Visibility::Hidden} else {Visibility::Inherited});
    }
    for a in s.wildlife.animals.iter().filter(|a|!seen.contains(&a.id)) {
        let at=ground_pt(s,cell_xz(s,a.pos));
        let root=spawn(&mut commands,a.kind,a.id,Transform::from_translation(at).with_rotation(Quat::from_rotation_y(a.heading)));
        let mut track=WolfTrack::default();
        track.record_with(s.instance,s.time_days,at.xz(),60.0);
        commands.entity(root).insert((Wild(a.id),track));
    }
    for c in &s.wildlife.carcasses {
        let key=carcass_key(c);
        if dead_seen.contains(&key) {continue;}
        let root=spawn(&mut commands,c.kind,key as u32,Transform::from_translation(ground_pt(s,cell_xz(s,c.pos))).with_rotation(Quat::from_rotation_y(c.heading)));
        commands.entity(root).insert(Carcass(key));
    }
}
