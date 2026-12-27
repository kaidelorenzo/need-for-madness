//! Canonical little-endian state fingerprint for replay regression tests.
//! This is a desync detector, not a cryptographic authentication mechanism.
use crate::race::Snapshot;

pub(crate) struct Digest(u64);
impl Digest {
    pub(crate) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    pub(crate) fn finish(self) -> u64 {
        self.0
    }

    pub(crate) fn byte(&mut self, b: u8) {
        self.0 ^= u64::from(b);
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }
    pub(crate) fn u32(&mut self, n: u32) {
        for b in n.to_le_bytes() {
            self.byte(b);
        }
    }
    pub(crate) fn u64(&mut self, n: u64) {
        for b in n.to_le_bytes() {
            self.byte(b);
        }
    }
    pub(crate) fn i32(&mut self, n: i32) {
        for b in n.to_le_bytes() {
            self.byte(b);
        }
    }
    pub(crate) fn float(&mut self, n: f32) {
        self.u32(n.to_bits());
    }
    pub(crate) fn flag(&mut self, b: bool) {
        self.byte(u8::from(b));
    }
}
impl Snapshot {
    /// Canonical fingerprint of current physics, rules and behavior memory.
    #[must_use]
    pub fn digest(&self) -> u64 {
        let mut d = Digest(0xcbf2_9ce4_8422_2325);
        d.u32(self.frame);
        if self.cars.iter().any(|car| car.ai.is_some()) {
            d.byte(0xa2);
            self.planning.digest(&mut d);
        }
        self.random.digest(&mut d);
        for car in &self.cars {
            d.byte(car.id.0);
            let b = &car.body;
            digest_body_motion(&mut d, b);
            d.u64(u64::try_from(b.polygons.len()).unwrap_or(u64::MAX));
            for p in b.polygons.iter() {
                d.u64(u64::try_from(p.vertices.len()).unwrap_or(u64::MAX));
                for v in &p.vertices {
                    for &n in v {
                        d.i32(n);
                    }
                }
                for color in p.color {
                    d.byte(color);
                }
                d.byte(p.material as u8);
            }
            digest_dynamics(&mut d, &car.physics);
            digest_integration(&mut d, &car.integration);
            digest_progress(&mut d, &car.progress);
            // Sparse AI extension preserves the established human-only replay payload.
            if let Some(ai) = &car.ai {
                d.byte(0xa1);
                ai.digest(&mut d);
            }
        }
        digest_race(&mut d, &self.race);
        d.0
    }
}

pub(crate) fn digest_body_motion(d: &mut Digest, b: &crate::legacy_physics::Body) {
    for n in [b.x, b.y, b.z, b.xz, b.xy, b.zy, b.wxz] {
        d.float(n);
    }
    d.i32(b.max_radius);
    d.i32(b.geometry.grat);
    for n in b.geometry.keyx.into_iter().chain(b.geometry.keyz) {
        d.i32(n);
    }
}
pub(crate) fn digest_dynamics(d: &mut Digest, m: &crate::legacy_physics::VehicleDynamics) {
    for n in [
        m.speed, m.power, m.ucomp, m.dcomp, m.lcomp, m.rcomp, m.tilt, m.forca,
    ] {
        d.float(n);
    }
    for n in m.scx.into_iter().chain(m.scy).chain(m.scz) {
        d.float(n);
    }
    for n in [
        m.pxy, m.pzy, m.fxz, m.txz, m.mxz, m.cxz, m.travxy, m.travzy, m.travxz, m.lxz,
    ] {
        d.float(n);
    }
    for n in [
        m.cntouch,
        m.skid,
        m.dcnt,
        m.loop_state,
        m.trcnt,
        m.capcnt,
        m.xtpower,
        m.srfcnt,
        m.hitmag,
        m.squash,
        m.nbsq,
        m.cntdest,
        m.pmlt,
        m.nmlt,
    ] {
        d.i32(n);
    }
    for flag in [
        m.mtouch, m.wtouch, m.gtouch, m.capsized, m.pushed, m.pl, m.pr, m.pu, m.pd, m.rtab, m.ftab,
        m.btab, m.surfer, m.dest,
    ] {
        d.flag(flag);
    }
    for &flag in m.dominate.iter().chain(&m.caught) {
        d.flag(flag);
    }
    d.u64(u64::try_from(m.face_wear.len()).unwrap_or(u64::MAX));
    for wear in m.face_wear.iter() {
        d.i32(wear.accumulated);
        d.i32(wear.displayed);
    }
}

fn digest_progress(d: &mut Digest, progress: &crate::race::Progress) {
    d.u64(u64::try_from(progress.next_checkpoint).unwrap_or(u64::MAX));
    d.byte(progress.completed_laps);
    d.u32(progress.elapsed_ticks);
    d.u32(progress.lap_started_at);
    d.flag(progress.best_lap_ticks.is_some());
    d.u32(progress.best_lap_ticks.unwrap_or(0));
    d.flag(progress.finished_at.is_some());
    d.u32(progress.finished_at.unwrap_or(0));
    d.flag(progress.eliminated_at.is_some());
    d.u32(progress.eliminated_at.unwrap_or(0));
    if progress.last_collision.is_some() || progress.wasted_by.is_some() {
        d.byte(0xc1);
        d.flag(progress.last_collision.is_some());
        if let Some(credit) = progress.last_collision {
            d.byte(credit.player.0);
            d.u32(credit.frame);
        }
        d.flag(progress.wasted_by.is_some());
        if let Some(player) = progress.wasted_by {
            d.byte(player.0);
        }
    }
    d.flag(progress.repair.remaining.is_some());
    d.byte(progress.repair.remaining.unwrap_or(0));
    d.u64(progress.repair.last_station.map_or(u64::MAX, |n| n as u64));
    d.u32(progress.repair.repairs);
}

fn digest_race(d: &mut Digest, race: &crate::race::RaceState) {
    if race.restart != crate::rules::RestartState::default() {
        d.byte(0xb1);
        d.u32(race.restart.round);
        d.u32(race.restart.start_ticks);
        d.u64(race.restart.votes.len() as u64);
        for player in &race.restart.votes {
            d.byte(player.0);
        }
    }
    d.u64(race.standings.len() as u64);
    for id in &race.standings {
        d.byte(id.0);
    }
    match race.outcome {
        crate::race::Outcome::Racing => d.byte(0),
        crate::race::Outcome::Draw => d.byte(1),
        crate::race::Outcome::Won { player, by } => {
            d.byte(2);
            d.byte(player.0);
            d.byte(match by {
                crate::race::Victory::Race => 0,
                crate::race::Victory::Elimination => 1,
            });
        }
    }
}

pub(crate) fn digest_integration(d: &mut Digest, integration: &crate::legacy_physics::Integration) {
    // Preserve the existing encoding for an empty set. The next field is
    // a boolean, so 2 unambiguously introduces the extra contact words.
    #[cfg(test)]
    if integration.car_contacts != crate::legacy_physics::CarContacts::default() {
        d.byte(2);
        for word in integration.car_contacts.0 {
            d.u64(word);
        }
    }
    #[cfg(test)]
    if !integration.contact_speeds.is_empty() {
        d.byte(3);
        d.u64(integration.contact_speeds.len() as u64);
        for (&slot, &speed) in &integration.contact_speeds {
            d.u64(slot as u64);
            d.i32(speed);
        }
    }
    if !integration.impact_load.is_empty() {
        d.byte(4);
        d.u64(integration.impact_load.len() as u64);
        for (&slot, &load) in &integration.impact_load {
            d.u64(slot as u64);
            d.float(load);
        }
    }
    d.flag(integration.contact_history.is_some());
    if let Some(history) = &integration.contact_history {
        for value in history.residual.into_iter().flatten().chain(history.pose) {
            d.float(value);
        }
        d.i32(history.support_offset);
    }
    d.float(integration.ground_contact_time);
    d.flag(integration.grip_heading_sampled);
    d.u64(integration.roughness_phase.to_bits());
    d.float(integration.skid_time);
    d.float(integration.stunt_surface_time);
    d.float(integration.stunt_landing_time);
    d.float(integration.capsized_time);
    d.float(integration.power_boost_remainder);
    d.float(integration.destruction_time);
    d.flag(integration.wall_contact);
}
