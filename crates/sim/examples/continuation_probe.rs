use serde_json::{Value, json};
use sim::SimState;

fn snapshot(s: &SimState) -> Value {
    fn hash<T: serde::Serialize>(x: &T) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        postcard::to_stdvec(x).unwrap().hash(&mut h);
        h.finish()
    }
    let mut forest = serde_json::to_value(&s.forestry).unwrap();
    for field in ["vegetation", "flood_days"] {
        forest[field].as_object_mut().unwrap().remove("revision");
        forest[field].as_object_mut().unwrap().remove("identity");
    }
    json!({"colony":s.colony,"agents":s.agents,"resources":hash(&s.resources),"buildings":hash(&s.buildings),
        "environment":{"water":hash(&s.water.env.water),"groundwater":hash(&s.water.env.groundwater),
            "climate":hash(&s.water.env.climate),"strata":hash(&s.water.env.strata),"erosion":hash(&s.water.env.erosion)},
        "depth":hash(&s.water.depth),"ice":hash(&s.water.ice),"height":hash(&s.height),
        "fields":s.fields.items,"fleet":s.fleet,"wildlife":s.wildlife,"predators":s.predators,
        "forestry":hash(&forest)})
}

fn differences(a: &Value, b: &Value, path: &str, out: &mut Vec<Value>) {
    if a == b || out.len() >= 20 { return; }
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => for (k, v) in a {
            differences(v, b.get(k).unwrap_or(&Value::Null), &format!("{path}/{k}"), out);
        },
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => for (i, (a, b)) in a.iter().zip(b).enumerate() {
            differences(a, b, &format!("{path}/{i}"), out);
        },
        (Value::Array(a), Value::Array(b)) => out.push(json!({"path":path,"before_len":a.len(),"after_len":b.len()})),
        _ => out.push(json!({"path":path,"before":a,"after":b})),
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let (header, mut a) = if let Some(path) = args.get(1) { sim::save::load(std::path::Path::new(path)).unwrap() }
        else { sim::save::decode(include_bytes!("../tests/fixtures/format-28.sav")).unwrap() };
    for _ in 0..97 { sim::step(&mut a, sim::STEP_DAYS).unwrap(); }
    let path = std::env::temp_dir().join(format!("beaver-continuation-{}.sav", std::process::id()));
    sim::save::save(&a, &header.map, &path).unwrap();
    let (_, mut b) = sim::save::load(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let end = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(96);
    let mut count = 0;
    for tick in 0..=end {
        if tick > 0 { sim::step(&mut a, sim::STEP_DAYS).unwrap(); sim::step(&mut b, sim::STEP_DAYS).unwrap(); }
        if ![0, 1, 12, 96, end].contains(&tick) { continue; }
        let mut diff = Vec::new();
        differences(&snapshot(&a), &snapshot(&b), "", &mut diff);
        count += diff.len();
        println!("{}", json!({"tick":tick,"day":a.time_days,"differences":diff}));
    }
    if count > 0 { std::process::exit(1); }
}
