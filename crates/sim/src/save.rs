use crate::SimState;
use std::io::{Read, Write};
use std::path::Path;

pub const FORMAT: u32 = 34;
const LEGACY_FORMAT: u32 = 28;
const MAGIC: [u8; 8] = *b"BEAVSAVE";

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Header {
    pub format: u32,
    pub version: String,
    pub map: String,
    pub day: f64,
    pub population: usize,
    pub saved_at: u64,
}

fn header_for(sim: &SimState, map: &str) -> Header {
    Header {
        format: FORMAT,
        version: env!("CARGO_PKG_VERSION").to_string(),
        map: map.to_string(),
        day: sim.time_days,
        population: sim.colony.population(),
        saved_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
    }
}

fn encode_with_header(sim: &SimState, header: &Header) -> Result<Vec<u8>, String> {
    let head = postcard::to_stdvec(header).map_err(|e| format!("could not write the header: {e}"))?;
    let body = postcard::to_stdvec(sim).map_err(|e| format!("could not write the world: {e}"))?;
    let mut out = Vec::with_capacity(8 + 4 + head.len() + body.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&(head.len() as u32).to_le_bytes());
    out.extend_from_slice(&head);
    out.extend_from_slice(&body);
    out.extend(postcard::to_stdvec(&sim.ponds.rotation_turns).map_err(|e| format!("could not write directive rotation: {e}"))?);
    let targets: std::collections::BTreeMap<_, _> = sim.agents.by_id.values().filter(|a| a.retarget || a.watch_days > 0.0).map(|a| (a.id, (a.retarget, a.watch_days))).collect();
    out.extend(postcard::to_stdvec(&targets).map_err(|e| format!("could not write target progress: {e}"))?);
    let excluded: std::collections::BTreeMap<_, _> = sim.agents.by_id.values().filter_map(|a| a.excluded_target.map(|c| (a.id, c))).collect();
    out.extend(postcard::to_stdvec(&excluded).map_err(|e| format!("could not write retarget exclusions: {e}"))?);
    Ok(out)
}

fn split(bytes: &[u8]) -> Result<(Header, &[u8]), String> {
    if bytes.len() < 12 || bytes[..8] != MAGIC {
        return Err("not a saved game".into());
    }
    let n = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let head = bytes.get(12..12 + n).ok_or("the save is cut short")?;
    let header: Header = postcard::from_bytes(head).map_err(|e| format!("unreadable header: {e}"))?;
    if !(LEGACY_FORMAT..=FORMAT).contains(&header.format) {
        return Err(format!("saved in format {} by version {}; this build reads format {FORMAT}", header.format, header.version));
    }
    Ok((header, &bytes[12 + n..]))
}

pub fn decode(bytes: &[u8]) -> Result<(Header, SimState), String> {
    let (header, body) = split(bytes)?;
    let legacy;
    let body = if header.format == LEGACY_FORMAT {
        legacy = [body, &[0; 7]].concat();
        &legacy
    } else {
        body
    };
    let unreadable = |e| format!("this save was made by a different build ({}) and cannot be read: {e}", header.version);
    let (mut sim, rest): (SimState, _) = postcard::take_from_bytes(body).map_err(unreadable)?;
    let rest = if header.format >= 32 {
        let (turns, rest) = postcard::take_from_bytes(rest).map_err(unreadable)?;
        sim.ponds.rotation_turns = turns;
        rest
    } else if header.format == 30 {
        postcard::take_from_bytes::<std::collections::BTreeSet<crate::colony::BeaverId>>(rest)
            .map_err(unreadable)?.1
    } else { rest };
    let rest = if header.format >= 33 {
        let (targets, rest) = postcard::take_from_bytes::<std::collections::BTreeMap<crate::colony::BeaverId, (bool, f32)>>(rest).map_err(unreadable)?;
        for (who, (retarget, days)) in targets { if let Some(a) = sim.agents.by_id.get_mut(&who) { a.retarget = retarget; a.watch_days = days; } }
        rest
    } else { rest };
    let rest = if header.format >= 34 {
        let (excluded, rest) = postcard::take_from_bytes::<std::collections::BTreeMap<crate::colony::BeaverId, crate::water::Cell>>(rest).map_err(unreadable)?;
        for (who, cell) in excluded { if let Some(a) = sim.agents.by_id.get_mut(&who) { a.excluded_target = Some(cell); } }
        rest
    } else { rest };
    if !rest.is_empty() { return Err("Unexpected data after the saved world".into()); }
    sim.water.sky = crate::weather::Sky::for_seed(sim.seed);
    sim.water.sync_switches();
    sim.colony.sky = sim.water.sky;
    sim.resources.rebuild_index();
    for b in &sim.buildings.buildings {
        let want = b.kind.spec().slots.len();
        if let Ok(p) = sim.work.place_mut(b.id) {
            if p.slots.len() > want {
                p.slots.truncate(want);
            }
        }
    }
    crate::gates::restore(&mut sim);
    crate::dams::refresh_all(&mut sim);
    crate::ponds::invalidate(&mut sim);
    crate::ponds::step(&mut sim);
    if header.format == LEGACY_FORMAT {
        for agent in sim.agents.by_id.values().filter(|a| a.load.is_some()) {
            if let crate::agents::Task::Raft { from, .. } = agent.task {
                sim.ponds.load_owners.insert(agent.id, crate::ponds::pond_of_building(&sim, from));
            }
        }
    }
    crate::names::name_ponds(&mut sim);
    crate::ponds::clear_unavailable_directives(&mut sim);
    crate::raft_landing::step(&mut sim);
    sim.instance = crate::next_instance();
    Ok((header, sim))
}

pub fn save(sim: &SimState, map: &str, path: &Path) -> Result<Header, String> {
    let header = header_for(sim, map);
    let bytes = encode_with_header(sim, &header)?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    f.write_all(&bytes).and_then(|_| f.sync_all()).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(|e| format!("could not replace {}: {e}", path.display()))?;
    Ok(header)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    Ok(bytes)
}

pub fn load(path: &Path) -> Result<(Header, SimState), String> {
    decode(&read(path)?)
}

pub fn peek(path: &Path) -> Result<Header, String> {
    let fail = |e: std::io::Error| format!("could not read {}: {e}", path.display());
    let mut f = std::fs::File::open(path).map_err(fail)?;
    let mut start = [0u8; 12];
    f.read_exact(&mut start).map_err(|_| "not a saved game".to_string())?;
    let n = u32::from_le_bytes(start[8..12].try_into().unwrap()) as usize;
    if start[..8] != MAGIC || n > 1 << 20 {
        return Err("not a saved game".into());
    }
    let mut bytes = start.to_vec();
    bytes.resize(12 + n, 0);
    f.read_exact(&mut bytes[12..]).map_err(fail)?;
    split(&bytes).map(|(h, _)| h)
}
