use bevy::prelude::*;
use sim::SimState;

const MENU_MAPS: [(&str, Difficulty); 4] = [
    ("ohe_four_forks", Difficulty::Easy),
    ("flambeau_bends", Difficulty::Medium),
    ("osterdalen_bend", Difficulty::Medium),
    ("penobscot_forks", Difficulty::Hard),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
}

impl Difficulty {
    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Medium => "Medium",
            Difficulty::Hard => "Hard",
        }
    }
    pub fn level(self) -> usize {
        self as usize + 1
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapChoice(pub String);

impl MapChoice {
    pub fn first() -> MapChoice {
        MapChoice::menu().into_iter().next()
            .or_else(|| sim::maps::all().first().map(|m| MapChoice(m.id.clone())))
            .expect("at least one shipped map")
    }

    pub fn menu() -> Vec<MapChoice> {
        let shipped = sim::maps::all();
        MENU_MAPS.iter().filter(|(id, _)| shipped.iter().any(|m| m.id == *id)).map(|(id, _)| MapChoice(id.to_string())).collect()
    }

    pub fn difficulty(&self) -> Option<Difficulty> {
        MENU_MAPS.iter().find(|(m, _)| *m == self.0).map(|(_, d)| *d)
    }

    pub fn build(&self) -> Result<SimState, String> {
        sim::starts::new_game_on_map(&self.0)
    }

    pub fn label(&self) -> String {
        sim::maps::all().into_iter().find(|m| m.id == self.0).map_or_else(|| self.0.clone(), |m| format!("{}, {}", m.name, m.place))
    }
}

#[derive(Resource, Clone, Debug)]
pub struct CurrentMap(pub MapChoice);

#[derive(Resource)]
pub struct Sim(pub SimState);

pub struct StatePlugin;

impl Plugin for StatePlugin {
    fn build(&self, app: &mut App) {
        let cli = app.world().resource::<crate::cli::Cli>();
        if let Some(path) = &cli.load {
            let (header, sim) = sim::save::load(path).unwrap_or_else(|e| {
                eprintln!("error: cannot load {}: {e}", path.display());
                std::process::exit(1);
            });
            app.insert_resource(Sim(sim)).insert_resource(CurrentMap(crate::savegame::map_from(&header.map)));
            return;
        }
        let choice = cli.map.as_ref().map_or_else(MapChoice::first, |id| MapChoice(id.clone()));
        let sim = choice.build().unwrap_or_else(|e| {
            eprintln!("error: cannot build the new game: {e}");
            std::process::exit(1);
        });
        app.insert_resource(Sim(sim)).insert_resource(CurrentMap(choice));
    }
}
