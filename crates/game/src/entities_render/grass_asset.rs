use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::PrimitiveTopology;
use std::sync::OnceLock;

pub(crate) struct Grass {
    name:String,
    pub positions:Vec<[f32;3]>,pub normals:Vec<[f32;3]>,pub colors:Vec<[f32;4]>,pub indices:Vec<u32>,
    green:Vec<bool>,
}

fn library()->&'static [Grass] {
    static DATA:OnceLock<Vec<Grass>>=OnceLock::new();
    DATA.get_or_init(|| {
        let file=gltf::Gltf::from_slice(include_bytes!("../../assets/models/grasses.glb")).expect("grass library");
        file.nodes().filter_map(|n|n.mesh().map(|m| {
            let mut g=Grass {name:n.name().unwrap().into(),positions:Vec::new(),normals:Vec::new(),colors:Vec::new(),indices:Vec::new(),green:Vec::new()};
            for p in m.primitives() {
                let r=p.reader(|_|file.blob.as_deref());let base=g.positions.len() as u32;
                let positions:Vec<_>=r.read_positions().unwrap().collect();
                g.green.extend(std::iter::repeat_n(p.material().name().is_some_and(|n|n.starts_with("Grass")),positions.len()));
                g.positions.extend(positions);g.normals.extend(r.read_normals().unwrap());g.colors.extend(r.read_colors(0).unwrap().into_rgba_f32());
                g.indices.extend(r.read_indices().unwrap().into_u32().map(|i|i+base));
            }
            g
        })).collect()
    })
}

pub(crate) fn geometry(name:&str,lod:u8)->&'static Grass {
    let key=format!("{name}_{lod}");library().iter().find(|m|m.name==key).expect("grass model")
}

pub(super) fn supports(p:sim::plants::Plant)->bool {matches!(p.key(),"Sedge"|"CanaryGrass"|"Horsetail"|"Cattail")}

pub(super) fn mesh(name:&str,season:super::models::Season,lod:u8)->Mesh {
    let g=geometry(name,lod);let phase=season.phase();
    let green=crate::seasonal::leaves(phase);let autumn=crate::seasonal::autumn(phase);let snow=crate::seasonal::snow(phase);
    let straw=(1.0-green).max(autumn*0.65);
    let mut colors=Vec::with_capacity(g.colors.len());let mut positions=g.positions.clone();let mut flex=Vec::with_capacity(positions.len());
    for (i,p) in positions.iter_mut().enumerate() {
        let c=g.colors[i];let mut col=[c[0],c[1],c[2]];
        if g.green[i] {col=super::meshgen::mix(col,super::meshgen::hex(0x9E8E5A),straw*0.78);}
        col=super::meshgen::mix(col,super::meshgen::hex(0xDCE8EE),snow*(0.30+0.50*g.normals[i][1].max(0.0)));
        p[1]*=1.0-snow*0.22;
        colors.push([col[0],col[1],col[2],1.0]);
        flex.push([p[1].max(0.0).powi(2)*0.60,p[1].clamp(0.0,1.0)]);
    }
    Mesh::new(PrimitiveTopology::TriangleList,RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION,positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL,g.normals.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR,colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1,flex)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0,vec![[0.0,0.0];g.positions.len()])
        .with_inserted_indices(Indices::U32(g.indices.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grass_models_have_pinned_roots_and_detail_levels() {
        for name in ["MeadowTuft","MeadowSeedheads","DryTuft","Sedge","CanaryGrass","Horsetail","Cattail"] {
            assert!(geometry(name,0).indices.len()>geometry(name,1).indices.len());
            for lod in 0..2 {
                let g=geometry(name,lod);
                assert!(g.indices.iter().all(|&i|(i as usize)<g.positions.len()));
                assert!(g.positions.iter().any(|p|p[1].abs()<0.001));
                for phase in [0.05,0.3,0.62,0.86] {assert!(mesh(name,super::super::models::Season::at(phase),lod).count_vertices()>0);}
            }
        }
    }
}
