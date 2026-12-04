use super::models::Season;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::PrimitiveTopology;
use std::sync::OnceLock;

struct Part { positions: Vec<[f32;3]>, normals: Vec<[f32;3]>, colors: Vec<[f32;4]>, indices: Vec<u32>, leaves: bool }
struct TreeMesh { name: String, parts: Vec<Part> }

fn library() -> &'static [TreeMesh] {
    static LIBRARY: OnceLock<Vec<TreeMesh>> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        [include_bytes!("../../assets/models/trees.glb").as_slice(),include_bytes!("../../assets/models/tree_stages.glb").as_slice()].into_iter().flat_map(|bytes| {
        let file = gltf::Gltf::from_slice(bytes).expect("tree asset");
        file.nodes().filter_map(|n|n.mesh().map(|m|TreeMesh {
            name:n.name().unwrap().to_owned(),
            parts:m.primitives().map(|p| {
                let r=p.reader(|_|file.blob.as_deref());
                Part {positions:r.read_positions().unwrap().collect(),normals:r.read_normals().unwrap().collect(),colors:r.read_colors(0).unwrap().into_rgba_f32().collect(),indices:r.read_indices().unwrap().into_u32().collect(),leaves:p.material().name().is_some_and(|n|n.starts_with("Foliage"))}
            }).collect(),
        })).collect::<Vec<_>>()
        }).collect()
    })
}

pub(super) fn mesh(t: sim::trees::Tree, season: Season, lod: u8, dark: [f32;3], light: [f32;3], cover: f32, stage: sim::forestry::TreeStage) -> Mesh {
    let name=if matches!(stage,sim::forestry::TreeStage::Mature|sim::forestry::TreeStage::Snag) {format!("{}_{}",t.key(),lod)} else {format!("{}_{stage:?}_{}",t.key(),lod)};
    let source=library().iter().find(|m|m.name==name).expect("tree species mesh");
    let snow=crate::seasonal::snow(season.phase());
    let mut wind=Vec::new();let mut positions=Vec::new();let mut normals=Vec::new();let mut colors=Vec::new();let mut indices=Vec::new();
    for part in &source.parts {
        if part.leaves && cover<0.025 {continue;}
        let base=positions.len() as u32;
        positions.extend_from_slice(&part.positions);normals.extend_from_slice(&part.normals);
        wind.extend(part.positions.iter().map(|p|[(p[1].max(0.0)/6.0).powi(2)*0.38,if part.leaves {1.0} else {0.0}]));
        for ((p,n),c) in part.positions.iter().zip(&part.normals).zip(&part.colors) {
            let mut color=if part.leaves {
                let shade=(c[1]*2.5+0.25).clamp(0.0,1.0);
                super::meshgen::mix(dark,light,shade)
            } else {[c[0],c[1],c[2]]};
            let cap=snow*crate::seasonal::smooth(0.15,0.85,n[1])*crate::seasonal::smooth(0.1,0.5,p[1]);
            color=super::meshgen::mix(color,super::meshgen::hex(0xDCE8EE),cap*0.88);
            colors.push([color[0],color[1],color[2],1.0]);
        }
        for (i,tri) in part.indices.chunks_exact(3).enumerate() {
            let hash=((i/6) as u32).wrapping_mul(2654435761);
            if part.leaves && (hash % 1000) as f32 / 1000.0>cover {continue;}
            indices.extend(tri.iter().map(|i|i+base));
        }
    }
    let uv=vec![[0.0,0.0];positions.len()];
    Mesh::new(PrimitiveTopology::TriangleList,RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION,positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL,normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR,colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1,wind)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0,uv)
        .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_tree_contract() {
        for species in sim::trees::Tree::all() {
            let mut counts=Vec::new();
            for lod in 0..3 {
                let name=format!("{}_{}",species.key(),lod);
                let source=library().iter().find(|m|m.name==name).unwrap();
                assert!(source.parts.iter().any(|p|p.leaves));
                assert!(source.parts.iter().any(|p|!p.leaves));
                let summer=mesh(species,Season::at(0.3),lod,[0.1;3],[0.5;3],1.0,sim::forestry::TreeStage::Mature);
                let bare=mesh(species,Season::at(0.85),lod,[0.1;3],[0.5;3],0.0,sim::forestry::TreeStage::Mature);
                assert!(summer.count_vertices()>bare.count_vertices());
                counts.push(summer.count_vertices());
                for part in &source.parts {
                    assert!(part.positions.iter().flatten().all(|v|v.is_finite()));
                    assert!(part.indices.iter().all(|&i|(i as usize)<part.positions.len()));
                }
            }
            assert!(counts[0]>counts[1] && counts[1]>counts[2]);
        }
    }

    #[test]
    fn growth_stages_preserve_seasons_and_roots() {
        use sim::forestry::TreeStage::*;
        for species in sim::trees::Tree::all() {
            for stage in [Seedling,Young,Mature,Old] {
                for lod in 0..3 {
                    let summer=super::super::trees::tree_mesh(species,Season::at(0.34),lod,stage);
                    let winter=super::super::trees::tree_mesh(species,Season::at(0.86),lod,stage);
                    assert!(summer.count_vertices()>0 && winter.count_vertices()>0);
                    if species.row().look.evergreen {assert_eq!(summer.count_vertices(),winter.count_vertices());}
                    else if !species.row().look.keeps_leaves {assert!(summer.count_vertices()>winter.count_vertices());}
                    let bevy::mesh::VertexAttributeValues::Float32x3(pos)=summer.attribute(Mesh::ATTRIBUTE_POSITION).unwrap() else {panic!()};
                    let bevy::mesh::VertexAttributeValues::Float32x2(flex)=summer.attribute(Mesh::ATTRIBUTE_UV_1).unwrap() else {panic!()};
                    assert!(pos.iter().flatten().all(|v|v.is_finite()));
                    assert!(pos.iter().zip(flex).any(|(p,f)|p[1]<0.02&&f[0]<0.001),"{} {stage:?} LOD {lod}",species.key());
                    assert!(summer.indices().unwrap().iter().all(|i|i<pos.len()));
                }
            }
        }
    }
}
