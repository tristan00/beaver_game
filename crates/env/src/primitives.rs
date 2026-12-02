#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FaceDir {
    East,
    West,
    South,
    North,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FaceControl {
    pub crest_z: f32,
    pub sill_z: f32,
    pub opening_h: f32,
    pub aperture: f32,
    pub seepage_k: f32,
    pub barrier_thickness: f32,
}

impl FaceControl {
    pub fn open(cell_m: f32) -> Self {
        Self {
            crest_z: f32::NEG_INFINITY,
            sill_z: f32::INFINITY,
            opening_h: 0.0,
            aperture: 1.0,
            seepage_k: 0.0,
            barrier_thickness: cell_m.max(0.1),
        }
    }

    pub fn is_default(&self) -> bool {
        self.crest_z == f32::NEG_INFINITY
            && self.opening_h <= 0.0
            && (self.aperture - 1.0).abs() < 1.0e-6
            && self.seepage_k <= 0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SurfaceMod {
    pub extra_manning: f32,
    pub root_binding: f32,
}

impl Default for SurfaceMod {
    fn default() -> Self {
        Self {
            extra_manning: 0.0,
            root_binding: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum BorderCondition {
    Open,
    Closed,
    Inflow(f32),
    FixedStage(f32),
}
