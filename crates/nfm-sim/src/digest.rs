//! Canonical little-endian state fingerprint for replay regression tests.
//! This is a desync detector, not a cryptographic authentication mechanism.
use crate::race::Snapshot;

pub(crate) struct Digest(u64);
impl Digest {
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
    /// Fingerprint protocol v5 (v3 payload for human-only races): every mutable simulation field, in canonical order.
    #[must_use]
    pub fn digest(&self) -> u64 {
        let mut d = Digest(0xcbf2_9ce4_8422_2325);
        d.u32(self.frame);
        self.random.digest(&mut d);
        for car in &self.cars {
            d.byte(car.id.0);
            let b = &car.body;
            for n in [
                b.x,
                b.y,
                b.z,
                b.xz,
                b.xy,
                b.zy,
                b.wxz,
                b.max_radius,
                b.geometry.grat,
            ] {
                d.i32(n);
            }
            for n in b.geometry.keyx.into_iter().chain(b.geometry.keyz) {
                d.i32(n);
            }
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
                d.flag(p.glass);
            }
            let m = &car.physics;
            for n in [
                m.speed, m.power, m.ucomp, m.dcomp, m.lcomp, m.rcomp, m.tilt, m.forca,
            ] {
                d.float(n);
            }
            for n in m.scx.into_iter().chain(m.scy).chain(m.scz) {
                d.float(n);
            }
            for n in [
                m.pxy,
                m.pzy,
                m.cntouch,
                m.fxz,
                m.txz,
                m.mxz,
                m.cxz,
                m.skid,
                m.dcnt,
                m.loop_state,
                m.travxy,
                m.travzy,
                m.travxz,
                m.lxz,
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
                m.mtouch, m.wtouch, m.gtouch, m.capsized, m.pushed, m.pl, m.pr, m.pu, m.pd, m.rtab,
                m.ftab, m.btab, m.surfer, m.dest,
            ] {
                d.flag(flag);
            }
            for &flag in m.dominate.iter().chain(&m.caught) {
                d.flag(flag);
            }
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

fn digest_progress(d: &mut Digest, progress: &crate::race::Progress) {
    d.u64(u64::try_from(progress.next_checkpoint).unwrap_or(u64::MAX));
    d.byte(progress.completed_laps);
    d.flag(progress.finished_at.is_some());
    d.u32(progress.finished_at.unwrap_or(0));
    d.flag(progress.eliminated_at.is_some());
    d.u32(progress.eliminated_at.unwrap_or(0));
    d.flag(progress.repair.remaining.is_some());
    d.byte(progress.repair.remaining.unwrap_or(0));
    d.u64(progress.repair.last_station.map_or(u64::MAX, |n| n as u64));
    d.u32(progress.repair.repairs);
}

fn digest_race(d: &mut Digest, race: &crate::race::RaceState) {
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

fn digest_integration(d: &mut Digest, integration: &crate::legacy_physics::Integration) {
    for &value in integration.position.iter().chain(&integration.angles) {
        d.float(value);
    }
    for &value in integration.wheels.iter().flatten() {
        d.float(value);
    }
    d.float(integration.steering);
    d.flag(integration.steering_initialized);
    d.float(integration.previous_heading);
    d.flag(integration.heading_initialized);
    d.float(integration.ground_contact_time);
    for value in integration.stunt_remainder {
        d.float(value);
    }
    d.float(integration.stunt_surface_time);
    d.float(integration.stunt_landing_time);
    d.float(integration.capsized_time);
    d.float(integration.power_boost_remainder);
    d.float(integration.destruction_time);
    d.flag(integration.wall_contact);
    for &contact in &integration.contacts {
        d.flag(contact);
    }
    for &contact in &integration.wall_contacts {
        d.flag(contact);
    }
    for &contact in &integration.next_wall_contacts {
        d.flag(contact);
    }
}
