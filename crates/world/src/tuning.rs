pub mod agents { include!(concat!(env!("OUT_DIR"), "/agents_constants.rs")); }
pub mod buildings { include!(concat!(env!("OUT_DIR"), "/buildings_constants.rs")); }
pub mod calendar { include!(concat!(env!("OUT_DIR"), "/calendar_constants.rs")); }
pub mod canals { include!(concat!(env!("OUT_DIR"), "/canals_constants.rs")); }
pub mod colony { include!(concat!(env!("OUT_DIR"), "/colony_constants.rs")); }
pub mod dam_preview { include!(concat!(env!("OUT_DIR"), "/dam_preview_constants.rs")); }
pub mod dams { include!(concat!(env!("OUT_DIR"), "/dams_constants.rs")); }
pub mod deeds { include!(concat!(env!("OUT_DIR"), "/deeds_constants.rs")); }
pub mod ecology { include!(concat!(env!("OUT_DIR"), "/ecology_constants.rs")); }
pub mod fields { include!(concat!(env!("OUT_DIR"), "/fields_constants.rs")); }
pub mod fog { include!(concat!(env!("OUT_DIR"), "/fog_constants.rs")); }
pub mod forestry { include!(concat!(env!("OUT_DIR"), "/forestry_constants.rs")); }
pub mod growth { include!(concat!(env!("OUT_DIR"), "/growth_constants.rs")); }
pub mod ledger { include!(concat!(env!("OUT_DIR"), "/ledger_constants.rs")); }
pub mod locks { include!(concat!(env!("OUT_DIR"), "/locks_constants.rs")); }
pub mod maintenance { include!(concat!(env!("OUT_DIR"), "/maintenance_constants.rs")); }
pub mod nav { include!(concat!(env!("OUT_DIR"), "/nav_constants.rs")); }
pub mod piles { include!(concat!(env!("OUT_DIR"), "/piles_constants.rs")); }
pub mod ponds { include!(concat!(env!("OUT_DIR"), "/ponds_constants.rs")); }
pub mod predators { include!(concat!(env!("OUT_DIR"), "/predators_constants.rs")); }
pub mod raft_landing { include!(concat!(env!("OUT_DIR"), "/raft_landing_constants.rs")); }
pub mod resources { include!(concat!(env!("OUT_DIR"), "/resources_constants.rs")); }
pub mod stock { include!(concat!(env!("OUT_DIR"), "/stock_constants.rs")); }
pub mod water {
    pub const SEASON_DAYS: f64 = crate::calendar::SEASON_DAYS;
    pub const WET_EPS: f32 = 0.01;
    pub const ICE_COVER_M: f32 = 0.03;
    pub const ICE_WALK_M: f32 = 0.04;
    pub const DAM_DECAY_PER_DAY: f32 = 0.001;
    pub const OVERTOP_EROSION: f32 = 0.5;
    pub const OVERTOP_DEPTH: f32 = 0.15;
    pub const RUNOFF_M3S_PER_KM2: f32 = 0.01;
    pub const WATER_PER_CATCHMENT_CELL: f32 = RUNOFF_M3S_PER_KM2 * 1.0e-6 * env::climate::DAY_S as f32;
    pub const WEIR: f32 = 1.7;
}
pub mod wetland { include!(concat!(env!("OUT_DIR"), "/wetland_constants.rs")); }
pub mod wildlife { include!(concat!(env!("OUT_DIR"), "/wildlife_constants.rs")); }
pub mod work { include!(concat!(env!("OUT_DIR"), "/work_constants.rs")); }
