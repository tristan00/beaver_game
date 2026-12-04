import bevy_pbr::render::{mesh_functions,view_transformations::position_world_to_clip};
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex,VertexOutput,decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex,VertexOutput,decompress_vertex};

struct Flex {wind:vec4<f32>,weather:vec4<f32>}
@group(3) @binding(100) var<uniform> flex:Flex;

fn bend(p:vec3<f32>,anchor:vec3<f32>,mask:vec2<f32>,time:f32)->vec3<f32> {
    let direction=flex.wind.xy;
    let batched=dot(anchor.xz,anchor.xz)<1e-4;
    let base_xz=select(anchor.xz,p.xz,batched);
    let rise=select(p.y-anchor.y,mask.y*0.5,batched);
    let phase=dot(base_xz,direction)*0.12-time*1.7;
    let gust=0.55+0.45*sin(time*0.47-dot(p.xz,direction)*0.08);
    let strength=flex.wind.z*(1.0-flex.weather.y*0.52);
    let wave=sin(phase+rise*0.55)*0.45+gust*0.65;
    let flutter=sin(time*8.3+p.x*3.8+p.z*4.2)*sin(time*5.7+p.y*3.0)*mask.y*strength*0.028;
    let lean=mask.x*strength*wave;
    let down=abs(lean)*0.10+mask.x*flex.weather.x*0.08;
    return p+vec3(direction.x*lean+flutter,-down,direction.y*lean-flutter*0.7);
}

@vertex
fn vertex(input:Vertex)->VertexOutput {
    let v=decompress_vertex(input,input.instance_index);
    let world=mesh_functions::get_world_from_local(input.instance_index);
    var out:VertexOutput;
    let rest=mesh_functions::mesh_position_local_to_world(world,vec4(v.position,1.0));
    var mask=vec2(0.0);
    @if(VERTEX_UVS_B) {mask=v.uv_b;out.uv_b=v.uv_b;}
    out.world_position=vec4(bend(rest.xyz,world[3].xyz,mask,flex.wind.w),1.0);
    out.position=position_world_to_clip(out.world_position.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {out.unclipped_depth=out.position.z;out.position.z=min(out.position.z,1.0);}
    @if(VERTEX_NORMALS && (!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)) {
        out.world_normal=mesh_functions::mesh_normal_local_to_world(v.normal,input.instance_index);
    }
    @if(VERTEX_TANGENTS && (!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)) {
        out.world_tangent=mesh_functions::mesh_tangent_local_to_world(world,v.tangent,input.instance_index);
    }
    @if(VERTEX_UVS_A) {out.uv=v.uv;}
    @if(VERTEX_COLORS) {out.color=v.color;}
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {out.instance_index=input.instance_index;}
    @if(VISIBILITY_RANGE_DITHER) {out.visibility_range_dither=mesh_functions::get_visibility_range_dither_level(input.instance_index,world[3]);}
    @if(MOTION_VECTOR_PREPASS) {
        let previous=mesh_functions::get_previous_world_from_local(input.instance_index);
        let p=mesh_functions::mesh_position_local_to_world(previous,vec4(v.position,1.0));
        out.previous_world_position=vec4(bend(p.xyz,previous[3].xyz,mask,flex.wind.w-flex.weather.z),1.0);
    }
    return out;
}
