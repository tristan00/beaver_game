use bevy::prelude::Resource;
use std::path::PathBuf;

pub const USAGE: &str = "usage: beaver_colony [--map ID] [--showcase ABSOLUTE.mp4] [--load FILE] [--art-review] [--vegetation-review] [--art-capture DIRECTORY] [--work-capture DIRECTORY] [--menu-capture DIRECTORY] [--scene-capture DIRECTORY]";

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Cli {
    pub showcase: Option<PathBuf>,
    pub map: Option<String>,
    pub load: Option<PathBuf>,
    pub art_review: bool,
    pub vegetation_review: bool,
    pub art_capture: Option<PathBuf>,
    pub work_capture: Option<PathBuf>,
    pub menu_capture: Option<PathBuf>,
    pub scene_capture: Option<PathBuf>,
}

impl Cli {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Cli, String> {
        let mut cli = Cli { showcase: None, map: None, load: None, art_review: false, vegetation_review: false, art_capture:None, work_capture:None, menu_capture:None, scene_capture:None };
        let mut it = args.into_iter();
        while let Some(arg) = it.next() {
            let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} requires a value"));
            match arg.as_str() {
                "--art-review" => cli.art_review = true,
                "--vegetation-review" => cli.vegetation_review = true,
                "--art-capture" => cli.art_capture=Some(PathBuf::from(value("--art-capture")?)),
                "--work-capture" => cli.work_capture=Some(PathBuf::from(value("--work-capture")?)),
                "--menu-capture" => cli.menu_capture=Some(PathBuf::from(value("--menu-capture")?)),
                "--scene-capture" => cli.scene_capture=Some(PathBuf::from(value("--scene-capture")?)),
                "--showcase" => cli.showcase = Some(value("--showcase")?.into()),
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
        if let Some(p) = &cli.showcase {
            if !p.is_absolute() || p.extension().is_none_or(|e| e != "mp4") || p.exists() || p.with_extension("json").exists() {
                return Err("choose a fresh absolute .mp4 path".into());
            }
            if cli.load.is_some() || cli.art_review || cli.vegetation_review || cli.art_capture.is_some() || cli.menu_capture.is_some() || cli.work_capture.is_some() || cli.scene_capture.is_some() {
                return Err("--showcase accepts only --map".into());
            }
        }
        Ok(cli)
    }
}
