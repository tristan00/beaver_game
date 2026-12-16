pub mod climate;
pub mod erosion;
pub mod groundwater;
pub mod primitives;
mod solver;
pub mod strata;
pub mod water;
pub mod world;

pub use climate::{ClimateProfile, WeatherKind, WeatherState};
pub use primitives::{BorderCondition, FaceControl, FaceDir, SurfaceMod};
pub use strata::{Material, MaterialProps, Strata};
pub use water::{WaterMetrics, Waterfall};
pub use world::{ConservationReport, EnvConfig, EnvWorld, StepProfile};
