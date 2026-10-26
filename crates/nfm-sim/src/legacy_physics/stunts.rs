//! Mad.drive's post-repair stunt, power and capsized recovery phase.
//! [Java Mad.drive L1703–1849](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1703).
//! Rates and counters use authored-frame units supplied by the fixed-step adapter.
// Keep Mad.drive's branch order for comparison with the original.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::if_not_else,
    clippy::too_many_lines
)]
use super::movement::{Body, CarSpec, Mad};

impl Mad {
    // Java Mad.drive stunt bookkeeping: https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1703
    pub(crate) fn stunts(
        &mut self,
        body: &mut Body,
        cd: CarSpec,
        wall_contact: bool,
        dt: f32,
        integration: &mut crate::legacy_physics::Integration,
    ) {
        let travel = |rate: f32| {
            if dt == 1.0 {
                rate as i32 as f32
            } else {
                rate * dt
            }
        };
        if !self.mtouch {
            if self.trcnt != 1 {
                self.trcnt = 1;
                self.lxz = body.xz;
                integration.stunt_landing_time = 0.0;
            }
            if self.loop_state == 2 || self.loop_state == -1 {
                self.travxy += travel(self.rcomp - self.lcomp);
                if self.travxy.abs() > 135.0 {
                    self.rtab = true;
                }
                self.travzy += travel(self.ucomp - self.dcomp);
                if self.travzy > 135.0 {
                    self.ftab = true;
                }
                if self.travzy < -135.0 {
                    self.btab = true;
                }
            }
            if self.lxz != body.xz {
                self.travxz += self.lxz - body.xz;
                self.lxz = body.xz;
            }
            if integration.stunt_surface_time < 10.0 {
                if wall_contact {
                    self.surfer = true;
                }
                integration.stunt_surface_time += dt;
                self.srfcnt = integration.stunt_surface_time.min(10.0) as i32;
            }
            integration.stunt_landing_time = 0.0;
        } else if !self.dest {
            if !self.capsized {
                // At high rates the elapsed clock can be positive while its
                // legacy integer mirror truncates to zero. Clear both when
                // upright so separate capsized episodes cannot share a timer.
                if self.capcnt != 0 || integration.capsized_time != 0.0 {
                    self.capcnt = 0;
                    integration.capsized_time = 0.0;
                }
                if self.gtouch && self.trcnt != 0 {
                    let previous_landing_phase = self.trcnt;
                    integration.stunt_landing_time += dt;
                    self.trcnt = (1 + integration.stunt_landing_time as i32).min(10);
                    if integration.stunt_landing_time >= 9.0 && previous_landing_phase < 10 {
                        let mut powerup = 0.0;
                        if self.travxy.abs() > 90.0 {
                            powerup += self.travxy.abs() / 24.0;
                        } else if self.rtab {
                            powerup += 30.0;
                        }
                        if self.travzy.abs() > 90.0 {
                            powerup += self.travzy.abs() / 18.0;
                        } else {
                            if self.ftab {
                                powerup += 40.0;
                            }
                            if self.btab {
                                powerup += 40.0;
                            }
                        }
                        if self.travxz.abs() > 90.0 {
                            powerup += self.travxz.abs() / 18.0;
                        }
                        if self.surfer {
                            powerup += 30.0;
                        }
                        self.power += powerup;
                        if self.power > 98.0 {
                            self.power = 98.0;
                            self.xtpower = if powerup > 150.0 { 200 } else { 100 };
                            integration.power_boost_remainder = 0.0;
                        }
                    }
                    if integration.stunt_landing_time >= 10.0 {
                        self.reset_stunt(integration);
                    }
                }
            } else {
                if self.trcnt != 0 {
                    self.reset_stunt(integration);
                }
                self.self_right(body, cd, dt, integration);
            }
            if self.trcnt == 0 && self.speed != 0.0 {
                if self.xtpower == 0 {
                    if self.power > 0.0 {
                        self.power -=
                            self.power * self.power * self.power / cd.powerloss as f32 * dt;
                    } else {
                        self.power = 0.0;
                    }
                } else {
                    let elapsed = integration.power_boost_remainder + dt;
                    let whole = elapsed as i32;
                    self.xtpower = (self.xtpower - whole).max(0);
                    integration.power_boost_remainder = if self.xtpower == 0 {
                        0.0
                    } else {
                        elapsed - whole as f32
                    };
                }
            }
        }
    }
    /// The driving full-support latch is not required for an overturned car
    /// resting on uneven ground. Count real partial contact as supported time.
    pub(super) fn recover_from_partial_support(
        &mut self,
        body: &mut Body,
        cd: CarSpec,
        dt: f32,
        integration: &mut crate::legacy_physics::Integration,
    ) {
        if self.mtouch || self.dest {
            return; // The full-support branch already ran this tick.
        }
        if !self.capsized {
            self.capcnt = 0;
            integration.capsized_time = 0.0;
        } else if self.wtouch {
            if self.trcnt != 0 {
                self.reset_stunt(integration);
            }
            self.self_right(body, cd, dt, integration);
        }
    }

    // Mad.drive L1794. Preserve the original low-speed condition, supported
    // delay and half-roll; revised mode also allows partial support to count.
    fn self_right(
        &mut self,
        body: &mut Body,
        cd: CarSpec,
        dt: f32,
        integration: &mut crate::legacy_physics::Integration,
    ) {
        // `capcnt` is the legacy integer display/state field. At a
        // higher fixed rate its fractional elapsed time can still
        // truncate to zero, so use the integration clock to tell a
        // newly capsized car from one already waiting to self-right.
        if integration.capsized_time == 0.0 {
            if (0..4).all(|k| self.scz[k].abs() < 70.0 && self.scx[k].abs() < 70.0) {
                self.capcnt = 1;
                integration.capsized_time = dt;
            }
        } else {
            integration.capsized_time += dt;
            self.capcnt = integration.capsized_time as i32;
            if integration.capsized_time >= 30.0 {
                self.speed = 0.0;
                body.y += cd.flipy as f32;
                self.pxy += 180.0;
                body.xy += 180.0;
                self.capcnt = 0;
                integration.capsized_time = 0.0;
            }
        }
    }

    fn reset_stunt(&mut self, integration: &mut crate::legacy_physics::Integration) {
        self.travxy = 0.0;
        self.travzy = 0.0;
        self.travxz = 0.0;
        self.ftab = false;
        self.rtab = false;
        self.btab = false;
        self.trcnt = 0;
        self.srfcnt = 0;
        self.surfer = false;
        integration.stunt_surface_time = 0.0;
        integration.stunt_landing_time = 0.0;
    }
}

#[cfg(all(test, feature = "legacy-oracle"))]
mod tests {
    use super::*;
    use crate::legacy_physics::{Geometry, Integration, TORNADO};

    #[test]
    #[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
    fn stunt_power_and_recovery_boundaries_match_extracted_java() {
        for line in include_str!("../../tests/fixtures/stunts.csv").lines() {
            let fields = line.split(',').collect::<Vec<_>>();
            let scenario: u8 = fields[0].parse().unwrap();
            let mut dynamics = Mad {
                power: 75.0,
                mtouch: true,
                ..Mad::default()
            };
            let mut body = Body {
                x: -300.0,
                y: 206.0,
                z: 0.0,
                xz: 0.0,
                xy: 0.0,
                zy: 0.0,
                wxz: 0.0,
                geometry: Geometry {
                    keyx: [-65, 65, -65, 65],
                    keyz: [55, 55, -147, -147],
                    grat: 44,
                },
                polygons: Vec::new().into(),
                max_radius: 220,
            };
            let mut integration = Integration::default();
            match scenario {
                0 => dynamics.speed = 100.0,
                1 => {
                    dynamics.speed = 100.0;
                    dynamics.xtpower = 100;
                }
                2 => {
                    dynamics.capsized = true;
                    dynamics.capcnt = 29;
                }
                3 => dynamics.capsized = true,
                4..=6 => {
                    dynamics.gtouch = true;
                    dynamics.trcnt = 7 + i32::from(scenario) - 4;
                    dynamics.travxy = 240.0;
                    dynamics.travzy = 360.0;
                    dynamics.travxz = 180.0;
                    dynamics.surfer = true;
                }
                7 => {
                    dynamics.gtouch = true;
                    dynamics.trcnt = 10;
                    dynamics.travxy = 240.0;
                }
                8 => {
                    dynamics.mtouch = false;
                    dynamics.loop_state = 2;
                    dynamics.ucomp = 5.5;
                    dynamics.rcomp = 6.5;
                }
                9 => {
                    dynamics.dest = true;
                    dynamics.speed = 100.0;
                    dynamics.xtpower = 20;
                }
                _ => unreachable!(),
            }
            integration.capsized_time = dynamics.capcnt as f32;
            integration.stunt_landing_time = (dynamics.trcnt - 1).max(0) as f32;
            dynamics.stunts(&mut body, TORNADO, scenario == 8, 1.0, &mut integration);
            assert_eq!(
                dynamics.power.to_bits(),
                u32::from_str_radix(fields[1], 16).unwrap(),
                "power scenario {scenario}"
            );
            let actual = [
                dynamics.xtpower as f32,
                dynamics.capcnt as f32,
                dynamics.trcnt as f32,
                dynamics.srfcnt as f32,
                dynamics.travxy,
                dynamics.travzy,
                dynamics.travxz,
                f32::from(u8::from(dynamics.rtab)),
                f32::from(u8::from(dynamics.ftab)),
                f32::from(u8::from(dynamics.btab)),
                f32::from(u8::from(dynamics.surfer)),
                body.y,
                dynamics.pxy,
                body.xy,
            ];
            let expected: [f32; 14] =
                std::array::from_fn(|index| fields[index + 2].parse().unwrap());
            assert_eq!(actual, expected, "stunt scenario {scenario}");
        }
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use crate::legacy_physics::{Integration, TORNADO};
    #[test]
    fn revised_recovery_counts_contact_once_and_pauses_in_flight() {
        use crate::legacy_physics::{PhysicsMode, Step, finish_stunts};
        for hz in [21, 120, 240] {
            let mut body = crate::race::Simulation::default().snapshot().cars[0]
                .body
                .clone();
            body.xy = 180.0;
            let mut physics = Mad {
                capsized: true,
                wtouch: true,
                pxy: 180.0,
                ..Mad::default()
            };
            let mut integration = crate::legacy_physics::Integration::default();
            let step = Step::at(hz).in_mode(PhysicsMode::Revised);
            finish_stunts(&mut physics, &mut body, TORNADO, step, &mut integration);
            assert!((integration.capsized_time - step.scale).abs() < 0.00001);
            physics.wtouch = false;
            for _ in 0..hz * 2 {
                finish_stunts(&mut physics, &mut body, TORNADO, step, &mut integration);
                assert_eq!(integration.capsized_time, step.scale);
                assert_eq!(body.xy, 180.0, "self-righted while airborne");
            }
            physics.wtouch = true;
            let mut contact_time = step.scale;
            while contact_time + step.scale < 30.0 {
                finish_stunts(&mut physics, &mut body, TORNADO, step, &mut integration);
                contact_time += step.scale;
                assert_eq!(body.xy, 180.0, "recovery occurred before supported delay");
            }
            finish_stunts(&mut physics, &mut body, TORNADO, step, &mut integration);
            assert_eq!(body.xy, 360.0);
            assert_eq!(integration.capsized_time, 0.0);
        }
    }

    #[test]
    fn upright_contact_clears_fractional_self_righting_time() {
        for hz in [20, 21, 60, 120, 144, 240] {
            let dt = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
            let mut physics = Mad {
                mtouch: true,
                capsized: true,
                ..Mad::default()
            };
            let mut body = crate::race::Simulation::new(crate::race::Track::default())
                .snapshot()
                .cars[0]
                .body
                .clone();
            let mut integration = Integration::default();
            for _ in 0..100 {
                // Briefly capsized, then upright again before one authored
                // update elapses. Each episode must start its own timer.
                physics.capsized = true;
                physics.stunts(&mut body, TORNADO, false, dt, &mut integration);
                physics.stunts(&mut body, TORNADO, false, dt, &mut integration);
                physics.capsized = false;
                physics.stunts(&mut body, TORNADO, false, dt, &mut integration);
                assert_eq!(
                    integration.capsized_time, 0.0,
                    "{hz} Hz retained a stale clock"
                );
                assert_eq!(physics.capcnt, 0);
                assert_eq!(body.xy, 0.0, "{hz} Hz flipped across separate episodes");
            }
            // A continuous episode still retains the original recovery delay.
            physics.capsized = true;
            let mut elapsed = 0.0;
            while elapsed + dt < 30.0 {
                physics.stunts(&mut body, TORNADO, false, dt, &mut integration);
                elapsed += dt;
                assert_eq!(body.xy, 0.0, "{hz} Hz self-righted too early");
            }
            for _ in 0..2 {
                physics.stunts(&mut body, TORNADO, false, dt, &mut integration);
            }
            assert_eq!(body.xy, 180.0, "{hz} Hz did not self-right after the delay");
        }
    }
}
