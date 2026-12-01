use bevy::prelude::Resource;
use std::path::PathBuf;

pub const USAGE: &str = "usage: beaver_colony [--map ID] [--load FILE]";

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Cli {
    pub map: Option<String>,
    pub load: Option<PathBuf>,
}

impl Cli {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Cli, String> {
        let mut cli = Cli { map: None, load: None };
        let mut it = args.into_iter();
        while let Some(arg) = it.next() {
            let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} requires a value"));
            match arg.as_str() {
                "--map" => {
                    let m = value("--map")?;
                    if !sim::maps::all().iter().any(|i| i.id == m) {
                        let ids: Vec<String> = sim::maps::all().into_iter().map(|i| i.id).collect();
                        return Err(format!("--map: unknown map '{m}' (maps: {})", ids.join(", ")));
                    }
                    cli.map = Some(m);
                }
                "--load" => cli.load = Some(PathBuf::from(value("--load")?)),
                other => return Err(format!("unknown argument '{other}'")),
            }
        }
        Ok(cli)
    }
}
