use super::*;

#[derive(Resource,Default)]
struct Review {season:usize}
#[derive(Component)]
struct TreeSample {species:sim::trees::Tree,stage:sim::forestry::TreeStage}
#[derive(Component)]
struct GrassSample(&'static str);
#[derive(Component)]
struct Caption;

pub fn run()->AppExit {
    App::new().add_plugins(DefaultPlugins.set(WindowPlugin {primary_window:Some(Window {title:"Beaver Colony — Vegetation Review".into(),resolution:(1600,1000).into(),..default()}),..default()}))
        .add_plugins((foliage::FoliagePlugin,crate::weather_render::WeatherRenderPlugin))
        .insert_resource(foliage::Wind {preview:true,strength:1.1,..default()})
        .insert_resource(crate::camera::OrbitCamera {target:Vec3::new(0.0,1.0,1.0),yaw:0.6,pitch:0.6,distance:28.0})
        .insert_resource(ClearColor(Color::srgb(0.23,0.30,0.33)))
        .insert_resource(GlobalAmbientLight {brightness:350.0,..default()})
        .init_resource::<Review>()
        .add_systems(Startup,scene).add_systems(Update,controls).run()
}

fn phase(i:usize)->f32 {[0.02,0.34,0.62,0.86][i]}

fn scene(mut commands:Commands,mut meshes:ResMut<Assets<Mesh>>,mut materials:ResMut<Assets<StandardMaterial>>,mut fonts:ResMut<Assets<Font>>) {
    commands.spawn((MainCamera,Camera3d::default(),Transform::from_xyz(16.0,14.0,25.0).looking_at(Vec3::new(0.0,1.0,1.0),Vec3::Y),bevy::core_pipeline::tonemapping::Tonemapping::SomewhatBoringDisplayTransform));
    commands.spawn((DirectionalLight {illuminance:4500.0,shadow_maps_enabled:true,..default()},Transform::from_xyz(-4.0,10.0,7.0).looking_at(Vec3::ZERO,Vec3::Y)));
    let mat=materials.add(StandardMaterial {base_color:Color::linear_rgb(0.65,0.65,0.65),perceptual_roughness:0.9,cull_mode:None,double_sided:true,..default()});
    commands.spawn((Mesh3d(meshes.add(Plane3d::default().mesh().size(70.0,70.0))),MeshMaterial3d(materials.add(StandardMaterial {base_color:Color::srgb(0.31,0.36,0.30),perceptual_roughness:1.0,..default()})),Transform::from_xyz(0.0,-0.02,0.0)));
    for (row,species) in sim::trees::Tree::all().filter(|s|matches!(s.key(),"Aspen"|"Willow"|"Maple"|"Spruce")).enumerate() {
        use sim::forestry::TreeStage::*;
        for (col,stage) in [Seedling,Young,Mature,Old].into_iter().enumerate() {
            commands.spawn((TreeSample {species,stage},foliage::Vegetation,Mesh3d(meshes.add(trees::tree_mesh(species,Season::at(phase(0)),0,stage))),MeshMaterial3d(mat.clone()),Transform::from_xyz(col as f32*4.5-6.75,0.0,row as f32*5.0-8.0).with_scale(sim_sync::stage_scale(stage))));
        }
    }
    for (i,name) in ["MeadowTuft","MeadowSeedheads","DryTuft","Sedge","CanaryGrass","Horsetail","Cattail"].into_iter().enumerate() {
        commands.spawn((GrassSample(name),foliage::Vegetation,Mesh3d(meshes.add(grass_asset::mesh(name,Season::at(phase(0)),0))),MeshMaterial3d(mat.clone()),Transform::from_xyz(i as f32*2.0-6.0,0.0,12.0).with_scale(Vec3::splat(2.0))));
    }
    let font=fonts.add(Font::from_bytes(include_bytes!("../../assets/fonts/FiraSans-Regular.ttf").to_vec()));
    commands.spawn((Caption,Text::new(""),TextFont {font:font.into(),font_size:21.0.into(),..default()},TextColor(Color::srgb(0.95,0.95,0.86)),Node {position_type:PositionType::Absolute,left:Val::Px(24.0),top:Val::Px(20.0),padding:UiRect::all(Val::Px(14.0)),..default()},BackgroundColor(Color::srgba(0.05,0.08,0.06,0.88))));
}

fn controls(keys:Res<ButtonInput<KeyCode>>,mut review:ResMut<Review>,mut wind:ResMut<foliage::Wind>,mut meshes:ResMut<Assets<Mesh>>,mut trees_q:Query<(&TreeSample,&mut Mesh3d),Without<GrassSample>>,mut grasses:Query<(&GrassSample,&mut Mesh3d),Without<TreeSample>>,mut captions:Query<&mut Text,With<Caption>>) {
    let before=review.season;
    for (i,key) in [KeyCode::Digit1,KeyCode::Digit2,KeyCode::Digit3,KeyCode::Digit4].into_iter().enumerate() {if keys.just_pressed(key) {review.season=i;}}
    if keys.just_pressed(KeyCode::KeyW) {wind.strength=if wind.strength<0.1 {0.6} else if wind.strength<1.0 {1.5} else if wind.strength<2.0 {2.6} else {0.0};}
    if keys.just_pressed(KeyCode::KeyR) {wind.rain=1.0-wind.rain;}
    if keys.just_pressed(KeyCode::Space) {wind.paused=!wind.paused;}
    wind.snow=crate::seasonal::snow(phase(review.season));wind.autumn=crate::seasonal::autumn(phase(review.season));
    if before!=review.season {
        for (sample,mesh) in &mut trees_q {let _=meshes.insert(&mesh.0,trees::tree_mesh(sample.species,Season::at(phase(review.season)),0,sample.stage));}
        for (sample,mesh) in &mut grasses {let _=meshes.insert(&mesh.0,grass_asset::mesh(sample.0,Season::at(phase(review.season)),0));}
    }
    let season=["SPRING","SUMMER","AUTUMN","WINTER"][review.season];
    for mut caption in &mut captions {
        caption.0=format!("{season}   |   wind {:.1}   |   rain {}   |   {}\nColumns: seedling / young / mature / old\nRows: aspen / willow / maple / spruce. Grasses in front.\n1–4 seasons    W wind    R rain    Space pause",wind.strength,if wind.rain>0.0 {"on"} else {"off"},if wind.paused {"paused"} else {"playing"});
    }
}
