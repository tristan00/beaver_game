use bevy::{camera::primitives::Aabb, ecs::system::SystemParam, mesh::Indices, prelude::*};
use bevy::picking::mesh_picking::ray_cast::{Backfaces, ray_aabb_intersection_3d, ray_mesh_intersection};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Building(sim::buildings::BuildingId),
    Beaver(sim::colony::BeaverId),
    Resource(sim::resources::ResourceId),
}

#[derive(SystemParam)]
pub struct Picker<'w, 's> {
    meshes: Res<'w, Assets<Mesh>>,
    targets: Query<'w, 's, (&'static Target, &'static Mesh3d, &'static GlobalTransform, &'static InheritedVisibility, &'static Aabb, Option<&'static bevy::mesh::skinning::SkinnedMesh>, Option<&'static crate::entities_render::TreeLod>)>,
}

impl Picker<'_, '_> {

    pub fn cast_at(&self, ray: Ray3d, ground_distance: Option<f32>) -> Option<(Target, f32)> {
        let mut nearest = ground_distance.unwrap_or(f32::INFINITY);
        let mut picked = None;
        let ro = ray.origin;
        let rd = *ray.direction;
        for (target, handle, transform, visible, bounds, skin, tree) in &self.targets {
            if !visible.get() || tree.is_some_and(|t| t.cutaway) { continue; }
            let pos = transform.translation();
            let oc = pos - ro;
            let proj = oc.dot(rd);
            let max_r = (bounds.center.length() + bounds.half_extents.length()) * 3.0 + 1.5;
            if proj + max_r < 0.0 || proj - max_r > nearest { continue; }
            let perp2 = oc.length_squared() - proj * proj;
            if perp2 > max_r * max_r { continue; }
            let transform = transform.affine();
            let bounds = Aabb3d::new(bounds.center, bounds.half_extents);
            let Some(distance) = ray_aabb_intersection_3d(ray, &bounds, &transform) else { continue; };
            if distance > nearest { continue; }
            if skin.is_some() {
                nearest = distance;
                picked = Some((*target, distance));
                continue;
            }
            let Some(mesh) = self.meshes.get(&handle.0) else { continue; };
            if let Some(distance) = mesh_hit(ray, &transform, mesh).filter(|d| *d <= nearest) {
                nearest = distance;
                picked = Some((*target, distance));
            }
        }
        picked
    }
}

fn mesh_hit(ray: Ray3d, transform: &bevy::math::Affine3A, mesh: &Mesh) -> Option<f32> {
    let positions = mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).ok()?.as_float3()?;
    let hit = match mesh.try_indices().ok() {
        Some(Indices::U16(indices)) => ray_mesh_intersection(ray, transform, positions, None, Some(indices.as_slice()), None, Backfaces::Include),
        Some(Indices::U32(indices)) => ray_mesh_intersection(ray, transform, positions, None, Some(indices.as_slice()), None, Backfaces::Include),
        None => ray_mesh_intersection::<u32>(ray, transform, positions, None, None, None, Backfaces::Include),
    }?;
    Some(hit.distance)
}
