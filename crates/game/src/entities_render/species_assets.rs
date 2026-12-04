pub const BYTES: [&[u8]; 2] = [
    include_bytes!("../../assets/models/species/north_american_beaver.glb"),
    include_bytes!("../../assets/models/species/eurasian_beaver.glb"),
];
pub const STRIDES: [&[(&str, f32)]; 2] = [
    &[("Walk", 0.472942), ("Run", 0.989539), ("Carry", 0.387812), ("CarryMouth", 0.472942), ("Climb", 0.472942)],
    &[("Walk", 0.478437), ("Run", 1.001038), ("Carry", 0.392319), ("CarryMouth", 0.478437), ("Climb", 0.478437)],
];
