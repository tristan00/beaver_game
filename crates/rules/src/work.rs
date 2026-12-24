pub use crate::tuning::work::*;
use std::collections::BTreeSet;

use crate::agents::{Agent, Load, Task, WorkKind};
use crate::buildings::{Amount, BuildingId, BuildingKind, Good, Use};
use crate::colony::BeaverId;
use crate::jobs::Job;
use crate::supply::Spot;
use crate::water::Cell;
use crate::works::Spend;
use crate::SimState;

pub const EPS: f32 = 1e-3;

pub use crate::content::Area;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Slot {
    pub role: Job,
    pub beaver: Option<BeaverId>,
}

impl Slot {
    pub fn empty(role: Job) -> Self {
        Slot { role, beaver: None }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Workplace {
    pub building: BuildingId,
    pub kind: BuildingKind,
    pub slots: Vec<Slot>,
    pub area: Option<Area>,
    pub site: Option<SiteProgress>,
    pub paused: bool,
}

impl Workplace {
    pub fn new(building: BuildingId, kind: BuildingKind, slots: Vec<Slot>, area: Option<Area>, site: Option<SiteProgress>) -> Self {
        Workplace { building, kind, slots, area, site, paused: false }
    }
    pub fn filled(&self) -> usize {
        self.slots.iter().filter(|s| s.beaver.is_some()).count()
    }
    pub fn is_open_site(&self) -> bool {
        self.site.as_ref().is_some_and(|s| !s.is_done())
    }
    pub fn open_seat(&self, want: impl Fn(Job) -> bool) -> Option<(usize, Job)> {
        let i = self.slots.iter().position(|s| s.beaver.is_none() && want(s.role))?;
        Some((i, self.slots[i].role))
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SiteProgress {
    pub needed: Vec<Amount>,
    pub delivered: Vec<Amount>,
    pub labour_done: f32,
    pub labour_needed: f32,
}

impl SiteProgress {
    pub fn new(needed: &[Amount], labour: f32) -> Result<Self, WorkError> {
        let ok = |x: f32| x.is_finite() && x >= 0.0;
        if !ok(labour) || needed.iter().any(|a| !ok(a.1)) {
            return Err(WorkError::InvalidAmount);
        }
        let needed: Vec<Amount> = Good::all().filter_map(|g| {
            let total: f32 = needed.iter().filter(|a| a.0 == g).map(|a| a.1).sum();
            (total > 0.0).then_some((g, total))
        }).collect();
        Ok(SiteProgress {
            delivered: needed.iter().map(|a| (a.0, 0.0)).collect(),
            needed,
            labour_done: 0.0,
            labour_needed: labour,
        })
    }
    pub fn missing(&self, good: Good) -> f32 {
        let sum = |v: &[Amount]| v.iter().filter(|a| a.0 == good).map(|a| a.1).sum::<f32>();
        (sum(&self.needed) - sum(&self.delivered)).max(0.0)
    }
    pub fn is_done(&self) -> bool {
        self.needed.iter().all(|a| self.missing(a.0) <= EPS) && self.labour_done >= self.labour_needed - EPS
    }
    pub fn material_fraction(&self) -> f32 {
        let need: f32 = self.needed.iter().map(|a| a.1).sum();
        let got: f32 = self.delivered.iter().map(|a| a.1).sum();
        if need > 0.0 { (got / need).min(1.0) } else { 1.0 }
    }
    pub fn labour_open(&self) -> bool {
        self.labour_done < self.labour_needed * self.material_fraction() - EPS
    }
    pub fn fraction(&self) -> f32 {
        let need: f32 = self.needed.iter().map(|a| a.1).sum();
        let got: f32 = self.delivered.iter().map(|a| a.1).sum();
        let mat = if need > 0.0 { (got / need).min(1.0) } else { 1.0 };
        let lab = if self.labour_needed > 0.0 { (self.labour_done / self.labour_needed).min(1.0) } else { 1.0 };
        0.5 * (mat + lab)
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum WorkError {
    NoSuchWorkplace,
    SlotTaken,
    SlotOutOfRange,
    NotASite,
    AlreadyRegistered,
    InvalidAmount,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Work {
    pub places: Vec<Workplace>,
    pub balanced: BTreeSet<BuildingId>,
    pub fills: BTreeSet<BuildingId>,
    pub piles: crate::piles::Piles,
}

impl Work {
    pub fn place(&self, b: BuildingId) -> Option<&Workplace> {
        self.places.iter().find(|p| p.building == b)
    }
    pub fn place_mut(&mut self, b: BuildingId) -> Result<&mut Workplace, WorkError> {
        self.places.iter_mut().find(|p| p.building == b).ok_or(WorkError::NoSuchWorkplace)
    }
    pub fn slot_of(&self, who: BeaverId) -> Option<(BuildingId, usize, Job)> {
        self.places.iter().find_map(|p| {
            p.slots.iter().position(|s| s.beaver == Some(who)).map(|i| (p.building, i, p.slots[i].role))
        })
    }
    pub fn assign(&mut self, b: BuildingId, slot: usize, who: BeaverId) -> Result<(), WorkError> {
        let s = self.place_mut(b)?.slots.get(slot).ok_or(WorkError::SlotOutOfRange)?;
        if s.beaver.is_some() {
            return Err(WorkError::SlotTaken);
        }
        self.vacate(who);
        self.place_mut(b)?.slots[slot].beaver = Some(who);
        Ok(())
    }
    pub fn unassign(&mut self, b: BuildingId, slot: usize) -> Result<(), WorkError> {
        let s = self.place_mut(b)?.slots.get_mut(slot).ok_or(WorkError::SlotOutOfRange)?;
        s.beaver = None;
        Ok(())
    }
    pub fn vacate(&mut self, who: BeaverId) {
        for p in &mut self.places {
            for s in p.slots.iter_mut().filter(|s| s.beaver == Some(who)) {
                s.beaver = None;
            }
        }
    }
    pub fn add_site(&mut self, b: BuildingId, kind: BuildingKind, needed: &[Amount], labour: f32) -> Result<(), WorkError> {
        if self.place(b).is_some() {
            return Err(WorkError::AlreadyRegistered);
        }
        let site = SiteProgress::new(needed, labour)?;
        self.places.push(Workplace::new(b, kind, Vec::new(), None, Some(site)));
        Ok(())
    }
    pub fn start_site(&mut self, b: BuildingId, needed: &[Amount], labour: f32) -> Result<(), WorkError> {
        let site = SiteProgress::new(needed, labour)?;
        self.place_mut(b)?.site = Some(site);
        Ok(())
    }
    pub fn clear_site(&mut self, b: BuildingId) {
        if let Ok(p) = self.place_mut(b) { p.site = None; }
    }
    fn site_mut(&mut self, b: BuildingId) -> Result<&mut SiteProgress, WorkError> {
        self.place_mut(b)?.site.as_mut().ok_or(WorkError::NotASite)
    }
    pub fn deliver(&mut self, b: BuildingId, good: Good, amount: f32) -> Result<f32, WorkError> {
        if !amount.is_finite() || amount < 0.0 {
            return Err(WorkError::InvalidAmount);
        }
        let site = self.site_mut(b)?;
        let take = amount.min(site.missing(good));
        if let Some(d) = site.delivered.iter_mut().find(|d| d.0 == good) {
            d.1 += take;
            let need: f32 = site.needed.iter().filter(|n| n.0 == good).map(|n| n.1).sum();
            if need - d.1 < EPS {
                d.1 = need;
            }
        }
        Ok(take)
    }
    pub fn add_labour(&mut self, b: BuildingId, amount: f32) -> Result<(), WorkError> {
        if !amount.is_finite() || amount < 0.0 {
            return Err(WorkError::InvalidAmount);
        }
        let s = self.site_mut(b)?;
        s.labour_done += amount;
        if s.labour_done > s.labour_needed - EPS {
            s.labour_done = s.labour_needed;
        }
        Ok(())
    }
    pub fn progress(&self, b: BuildingId) -> Option<f32> {
        self.place(b)?.site.as_ref().map(SiteProgress::fraction)
    }
    pub fn add_complete(&mut self, b: &crate::buildings::Building) -> Result<(), WorkError> {
        if self.place(b.id).is_some() {
            return Err(WorkError::AlreadyRegistered);
        }
        let slots = b.kind.spec().slots.iter().map(|&role| Slot::empty(role)).collect();
        self.places.push(Workplace::new(b.id, b.kind, slots, b.work_area(), None));
        self.balance_from_the_start(b.id, b.kind);
        Ok(())
    }
    pub fn finish_site(&mut self, b: BuildingId, slots: &[Job], area: Option<Area>) -> Result<(), WorkError> {
        let p = self.place_mut(b)?;
        p.slots = slots.iter().map(|&role| Slot::empty(role)).collect();
        p.site = None;
        p.area = area;
        let kind = p.kind;
        self.balance_from_the_start(b, kind);
        Ok(())
    }
    fn balance_from_the_start(&mut self, b: BuildingId, kind: BuildingKind) {
        if kind.balances() {
            self.balanced.insert(b);
        }
    }
}

pub enum Order {
    Work { cell: Option<Cell>, kind: WorkKind },
    Supply(Spot),
    Carry { good: Good, want: f32, target: Cell },
}

pub fn keeps_load(sim: &SimState, b: BuildingId, load: Load) -> bool {
    if sim.maintenance.jobs.contains_key(&b) { return false; }
    let Some(bd) = sim.buildings.building(b) else { return false };
    (bd.dam.is_some() && load.good == crate::dams::material())
        || (bd.canal.is_some() && Some(load.good) == crate::canals::spoil_good())
}

pub fn carry_want(sim: &SimState, target: Option<BuildingId>, cap: f32) -> f32 {
    match target {
        Some(id) if sim.buildings.building(id).is_some_and(|b| b.canal.is_some()) => crate::canals::FILL_MUD_PER_STEP.min(cap),
        Some(_) => crate::dams::sticks_per_step().min(cap),
        None => (cap / crate::fields::MUD_PER_CELL).floor().max(1.0) * crate::fields::MUD_PER_CELL,
    }
}

pub fn needs_work(sim: &SimState, b: BuildingId, upkeep: bool) -> bool {
    if upkeep {
        if sim.work.place(b).is_some_and(|p| p.paused) { return false; }
        let Some(bd) = sim.buildings.building(b) else { return false };
        !sim.buildings.unusable(bd, &sim.water.depth) && (crate::maintenance::needs_mending(sim, bd)
            || (sim.maintenance.jobs.get(&b).is_some_and(|&r| r != crate::maintenance::Refit::Repair) && sim.work.place(b).is_some_and(|p| p.is_open_site()))
            || crate::dams::has_work_for(sim, b, true)
            || crate::canals::has_work_for(sim, b, true))
    } else {
        sim.work.place(b).is_some_and(|p| crate::agents::place_open(sim, p) && (crate::agents::is_site(sim, p)
            || crate::dams::has_work_for(sim, b, false)
            || crate::canals::has_work_for(sim, b, false)))
    }
}

pub fn wait_reason(sim: &SimState, p: &Workplace, upkeep: bool) -> Option<crate::jobs::Wait> {
    use crate::jobs::Wait;
    if p.paused { return Some(Wait::Paused); }
    let bd = sim.buildings.building(p.building)?;
    let repairing = upkeep && (crate::maintenance::needs_mending(sim, bd)
        || crate::dams::has_work_for(sim, p.building, true) || crate::canals::has_work_for(sim, p.building, true));
    if !repairing && let Some(g) = crate::agents::site_waits_on(sim, p) { return Some(Wait::Good(g)); }
    let pond = crate::ponds::pond_of_building(sim, p.building);
    if repairing && crate::maintenance::needs_mending(sim, bd) && !crate::maintenance::mend_ready(sim, p.building) {
        let spot = Spot::building(p.building);
        if let Some((good, _)) = crate::supply::needs(sim, spot).into_iter().find(|&(g, _)|
            crate::supply::missing(sim, spot, g) > EPS && !crate::agents::has_good_source(sim, pond, g)) {
            return Some(Wait::Good(good));
        }
    }
    if bd.dam.is_some() && crate::dams::has_work_for(sim, p.building, upkeep) {
        let mat = crate::dams::material();
        if !crate::agents::has_good_source(sim, pond, mat) { return Some(Wait::Good(mat)); }
    }
    if bd.canal.is_some() && crate::canals::has_work_for(sim, p.building, upkeep) {
        if crate::agents::frozen(sim) { return Some(Wait::Frozen); }
        if crate::canals::has_raise_work(sim, p.building, upkeep)
            && let Some(mat) = crate::canals::spoil_good()
            && !crate::agents::has_good_source(sim, pond, mat)
        {
            return Some(Wait::Good(mat));
        }
    }
    None
}

pub fn urgency(sim: &SimState, b: BuildingId) -> f32 {
    let Some(bd) = sim.buildings.building(b) else { return 0.0 };
    if let Some(d) = bd.dam.as_deref() {
        let worst = d.cells.iter()
            .filter(|c| crate::dams::cell_needs_work(sim, b, c.cell, true))
            .map(|c| crate::dams::integrity(sim, c.cell))
            .fold(1.0f32, f32::min);
        return (1.0 - worst).clamp(0.05, 1.0);
    }
    if let Some(k) = bd.canal.as_deref() {
        let worst = k.cells.iter()
            .filter(|c| crate::canals::cell_needs_work(sim, b, c.cell, true))
            .map(|c| ((sim.height.get(c.cell.0, c.cell.1).copied().unwrap_or(c.target) - c.target).abs() / crate::canals::DIG_STEP).clamp(0.0, 1.0))
            .fold(0.0f32, f32::max);
        return (0.15 + 0.55 * worst).clamp(0.05, 0.75);
    }
    if crate::maintenance::needs_mending(sim, bd) {
        return (1.0 - bd.condition).clamp(0.05, 1.0);
    }
    0.35
}

pub fn orders(sim: &SimState, site: BuildingId, ag: &Agent, upkeep: bool) -> Vec<Order> {
    let Some(bd) = sim.buildings.building(site) else { return Vec::new() };
    let mut out = Vec::new();
    if upkeep && crate::maintenance::needs_mending(sim, bd) {
        if crate::predators::building_in_view(sim, site) { return out; }
        if crate::maintenance::mend_ready(sim, site) {
            out.push(Order::Work { cell: None, kind: WorkKind::Mend });
        } else {
            out.push(Order::Supply(Spot::building(site)));
        }
        return out;
    }
    let has_refit = sim.maintenance.jobs.contains_key(&site);
    if bd.dam.is_some() && (upkeep || !has_refit) {
        if !upkeep {
            if let Some(c) = crate::dams::gate_job(sim, site, &crate::dams::gates_claimed(sim, site, ag.id)) {
                out.push(Order::Work { cell: Some(c), kind: WorkKind::Gate });
            }
            for g in bd.gates().iter().filter(|g| crate::agents::work_cell_in_range(sim, ag.id, site, g.cell)) {
                out.push(Order::Supply(Spot::cell(site, g.cell)));
            }
        }
        if let Some(c) = crate::dams::next_cell(sim, site, ag.cell, &crate::dams::claimed(sim, site, ag.id), upkeep) {
            let mat = crate::dams::material();
            if ag.load.is_some_and(|l| l.good == mat) {
                out.push(Order::Work { cell: Some(c), kind: WorkKind::Dam });
            } else {
                out.push(Order::Carry { good: mat, want: crate::dams::sticks_per_step(), target: c });
            }
        }
        if !out.is_empty() || !has_refit { return out; }
    }
    if bd.canal.is_some() && (upkeep || !has_refit) {
        let job = crate::canals::next_job(sim, site, ag.cell, &crate::canals::claimed(sim, site, ag.id), upkeep);
        if let Some((c, true)) = job {
            out.push(Order::Work { cell: Some(c), kind: WorkKind::Gate });
        }
        if !upkeep {
            for g in bd.gates().iter().filter(|g| crate::agents::work_cell_in_range(sim, ag.id, site, g.cell)) {
                out.push(Order::Supply(Spot::cell(site, g.cell)));
            }
        }
        if let Some((c, false)) = job && !crate::agents::frozen(sim) {
            if crate::canals::cell_raises(sim, site, c) {
                if let Some(mat) = crate::canals::spoil_good() {
                    if ag.load.is_some_and(|l| l.good == mat) {
                        out.push(Order::Work { cell: Some(c), kind: WorkKind::Dig });
                    } else {
                        out.push(Order::Carry { good: mat, want: crate::canals::FILL_MUD_PER_STEP, target: c });
                    }
                }
            } else {
                out.push(Order::Work { cell: Some(c), kind: WorkKind::Dig });
            }
        }
        if !out.is_empty() || !has_refit { return out; }
    }
    if bd.is_complete() && !has_refit { return out; }
    if let Some(progress) = sim.work.place(site).and_then(|p| p.site.as_ref()) {
        if progress.labour_open() && !crate::predators::building_in_view(sim, site) {
            out.push(Order::Work { cell: None, kind: WorkKind::Build });
        }
        out.push(Order::Supply(Spot::building(site)));
    }
    out
}

pub fn validate_work(sim: &SimState, ag: &mut Agent, on_site: bool, is_mend: bool, site: BuildingId, cell: Option<Cell>, kind: WorkKind, upkeep: bool) -> bool {
    if cell.is_some_and(|c| !crate::agents::work_cell_in_range(sim, ag.id, site, c)) {
        crate::agents::abandon(ag);
        return false;
    }
    match kind {
        WorkKind::Mend => {
            if !is_mend
                || sim.work.place(site).is_some_and(|p| p.paused)
                || !sim.buildings.building(site).is_some_and(|b| crate::maintenance::needs_mending(sim, b))
            {
                crate::agents::abandon(ag);
                return false;
            }
        }
        WorkKind::Build => {
            let open = on_site && sim.work.place(site).is_some_and(|p| !p.paused && crate::agents::is_site(sim, p) && p.site.as_ref().is_some_and(|s| s.labour_open()));
            if !open { crate::agents::abandon(ag); return false; }
        }
        WorkKind::Dam => {
            if ag.load.filter(|l| l.good == crate::dams::material()).is_none() { ag.path = None; ag.task = Task::Idle; return false; }
            if !on_site { crate::agents::abandon(ag); return false; }
            let c = cell.expect("dam cell");
            if !crate::dams::cell_needs_work(sim, site, c, upkeep) {
                ag.path = None;
                if upkeep {
                    ag.clear_target(site);
                    ag.task = Task::Idle;
                    return false;
                }
                ag.task = crate::agents::carry_task(ag.load);
                return false;
            }
        }
        WorkKind::Dig | WorkKind::Gate => {
            if !on_site || (kind == WorkKind::Dig && crate::agents::frozen(sim)) { crate::agents::abandon(ag); return false; }
            let c = cell.expect("waterworks cell");
            if kind == WorkKind::Dig && crate::canals::cell_raises(sim, site, c) {
                let mat = crate::canals::spoil_good();
                if ag.load.filter(|l| Some(l.good) == mat).is_none() { ag.path = None; ag.task = Task::Idle; return false; }
            }
            let still = if kind == WorkKind::Gate {
                crate::canals::gate_owner(sim, c) == Some(site) && crate::gates::ready_at(sim, site, c)
            } else {
                crate::canals::cell_needs_work(sim, site, c, upkeep)
            };
            if !still { ag.path = None; ag.task = Task::Idle; return false; }
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub fn apply_labour(sim: &mut SimState, ag: &mut Agent, site: BuildingId, cell: Option<Cell>, kind: WorkKind, progress: f32, labour: f32, spend: Spend, upkeep: bool) -> bool {
    let bkind = sim.buildings.building(site).map(|b| b.kind);
    let credit = |sim: &mut SimState, k: Option<BuildingKind>, amount: f32| {
        if spend == Spend::Upkeep { sim.deeds.repaired(ag.id, site, k, amount); } else if let Some(k) = k { sim.deeds.worked(ag.id, site, k, amount); }
    };
    crate::works::note(sim, site, spend, labour, None);
    match kind {
        WorkKind::Build => {
            sim.work.add_labour(site, labour).expect("duty checked site");
            credit(sim, bkind, labour);
            true
        }
        WorkKind::Mend => {
            let mended = crate::maintenance::mend(sim, site, labour);
            if mended { credit(sim, bkind, labour); }
            let done = !sim.buildings.building(site).is_some_and(|b| crate::maintenance::needs_mending(sim, b));
            if done { ag.clear_target(site); }
            if !mended || done { ag.task = Task::Idle; }
            mended
        }
        WorkKind::Dam => {
            let (c, load) = (cell.unwrap(), ag.load.unwrap());
            let p = progress + labour;
            if p + EPS < crate::dams::pack_labour() { ag.task = Task::Work { site, cell, kind, progress: p }; return true; }
            let failing = crate::dams::built(sim, c) > 0.0 && crate::dams::integrity(sim, c) < crate::deeds::LEAK_INTEGRITY;
            let src = (!load.booked).then(|| crate::agents::producer(sim, ag));
            let use_kind = if spend == Spend::Upkeep { Use::Repairs } else { Use::Sites };
            let pond = crate::ponds::pond_of_beaver(sim, ag.id);
            let used = crate::dams::pack(sim, site, c, load.amount, pond, src, use_kind);
            if used > 0.0 {
                crate::works::note(sim, site, spend, 0.0, Some((load.good, used)));
                crate::agents::record_carry_deeds(sim, ag, site, load.good, used, load.booked);
                if spend == Spend::Upkeep {
                    sim.deeds.repaired(ag.id, site, Some(BuildingKind::dam()), crate::dams::pack_labour());
                    if failing { sim.deeds.of(ag.id).leaks += 1; }
                } else {
                    sim.deeds.packed(ag.id, site, crate::dams::pack_labour());
                }
            }
            ag.load = (load.amount - used > EPS).then_some(Load { amount: load.amount - used, ..load });
            if upkeep { ag.clear_target(site); }
            ag.task = Task::Idle;
            true
        }
        WorkKind::Gate => {
            let (c, k) = (cell.unwrap(), bkind.unwrap_or_else(BuildingKind::canal));
            match crate::gates::work(sim, site, c, labour) {
                Ok(Some(_)) => {
                    credit(sim, Some(k), crate::canals::GATE_WORK);
                    if spend == Spend::Build { let r = sim.deeds.of(ag.id); r.gates += 1; r.work(site, Some(k)).loads += 1; }
                    ag.task = Task::Idle;
                    true
                }
                Ok(None) if !crate::gates::ready_at(sim, site, c) => { ag.task = Task::Idle; true }
                Ok(None) => { ag.task = Task::Work { site, cell, kind, progress: 0.0 }; true }
                Err(_) => { ag.task = Task::Idle; false }
            }
        }
        WorkKind::Dig => {
            let (c, k) = (cell.unwrap(), bkind.unwrap_or_else(BuildingKind::canal));
            let need = k.spec().work;
            let p = progress + labour;
            if p + EPS < need { ag.task = Task::Work { site, cell, kind, progress: p }; return true; }
            let ok = if crate::canals::cell_raises(sim, site, c) {
                let Some(load) = ag.load else { ag.task = Task::Idle; return false; };
                let src = (!load.booked).then(|| crate::agents::producer(sim, ag));
                let use_kind = if spend == Spend::Upkeep { Use::Repairs } else { Use::Sites };
                let pond = crate::ponds::pond_of_beaver(sim, ag.id);
                let used = crate::canals::fill(sim, site, c, load.amount, pond, src, use_kind);
                if used > 0.0 {
                    crate::works::note(sim, site, spend, 0.0, Some((load.good, used)));
                    crate::agents::record_carry_deeds(sim, ag, site, load.good, used, load.booked);
                }
                ag.load = (load.amount - used > EPS).then_some(Load { amount: load.amount - used, ..load });
                used > 0.0
            } else {
                crate::canals::dig(sim, site, c).is_ok()
            };
            if ok {
                credit(sim, Some(k), need);
                if spend == Spend::Build {
                    let pid = crate::ponds::pond_of_building(sim, site);
                    if let Some(f) = sim.colony.beaver(ag.id).and_then(|b| sim.colony.family(b.family)) {
                        *sim.ponds.history.entry(pid).or_default().earthwork.entry(f.name.clone()).or_default() += 1;
                    }
                    let r = sim.deeds.of(ag.id);
                    if k.is_pond_excavation() { r.basin_cells += 1; } else { r.canal_cells += 1; }
                    r.work(site, Some(k)).loads += 1;
                }
            }
            if upkeep { ag.clear_target(site); }
            ag.task = Task::Idle;
            ok
        }
    }
}
