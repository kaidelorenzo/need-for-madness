//! Mad.colide, with both directed pairs evaluated in stable player order.
//!
//! The Java source leaves equal-momentum, equal-mass cars with neither side in
//! charge. Under `java_bug_fixes`, break that exact tie by stable player ID so
//! identical cars still resolve contact. Without fixes, retain Java's no-response
//! result. With fixes enabled, check the resulting horizontal shove against
//! the line of centers and limit deep overlap after all wheel pairs.
//!
//! Pinned Java reference:
//! - [Mad.colide](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2217).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

#[cfg(test)]
use super::CarImpact;
use super::{
    adaptation::{Integration, Step},
    chassis::rot,
    movement::{Body, CarSpec, Mad},
    random::PhysicsRandom,
};

fn transfer(
    #[cfg(test)] mode: CarImpact,
    a: f32,
    b: f32,
    #[cfg(test)] delta: f32,
    cd: CarSpec,
    target: CarSpec,
) -> Option<(f32, f32, f32)> {
    let dominant = (a * cd.moment).abs() > (b * target.moment).abs();
    #[cfg(test)]
    let dominant = dominant || matches!(mode, CarImpact::Centered(_) | CarImpact::ReadEntry { .. });
    if !dominant {
        return None;
    }
    let (forward, backward) = (cd.push as f32, cd.revpush as f32);
    #[cfg(test)]
    let (forward, backward) =
        if let CarImpact::Deform(super::follow_up::Rule::Tune { push, reverse, .. }) = mode {
            (
                forward * f32::from(push) / 100.,
                backward * f32::from(reverse) / 100.,
            )
        } else {
            (forward, backward)
        };
    let push = (a * forward).clamp(-300., 300.);
    let reverse = (b * backward).clamp(-300., 300.);
    #[cfg(test)]
    if matches!(mode, CarImpact::Outward | CarImpact::Relative) {
        // b gains push and a loses reverse. Equal shifts leave their relative
        // speed unchanged, even when both shifts hit the Java impulse limit.
        // With aligned centers either nonzero direction can separate them.
        let change = push + reverse;
        if change == 0.0 || (mode == CarImpact::Outward && delta * change < 0.0) {
            return None;
        }
    }
    let lift = cd.revlift as f32;
    #[cfg(test)]
    if let CarImpact::Ramp { percent, .. } | CarImpact::Centered(percent) = mode {
        // Scale after the Java caps. Otherwise a high-speed near tie can
        // still transfer the full capped amount.
        let ours = (a * cd.moment).abs();
        let theirs = (b * target.moment).abs();
        let largest = ours.max(theirs);
        if largest == 0. {
            return None;
        }
        let fraction = (ours - theirs) / (largest * (f32::from(percent) / 100.));
        let weight = if matches!(mode, CarImpact::Centered(_)) {
            (0.5 + 0.5 * fraction).clamp(0., 1.)
        } else {
            fraction.min(1.)
        };
        return (weight > 0.).then_some((reverse * weight, push * weight, lift * weight));
    }
    Some((reverse, push, lift))
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn collide(
    a: &mut Mad,
    body: &mut Body,
    b: &mut Mad,
    other: &mut Body,
    ids: [usize; 2],
    specs: [CarSpec; 2],
    rng: &mut PhysicsRandom,
    timing: Step,
) -> bool {
    collide_with_history(
        a,
        body,
        b,
        other,
        ids,
        specs,
        rng,
        timing,
        &mut Integration::default(),
        &mut false,
    )
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(crate) fn collide_with_history(
    a: &mut Mad,
    body: &mut Body,
    b: &mut Mad,
    other: &mut Body,
    ids: [usize; 2],
    specs: [CarSpec; 2],
    rng: &mut PhysicsRandom,
    timing: Step,
    history: &mut Integration,
    #[cfg(test)] transferred: &mut bool,
) -> bool {
    #[cfg(test)]
    let (clear_dominance, cap_radius, guard_opening) = match timing.car_impact {
        CarImpact::Repeated {
            clear_dominance,
            cap_radius,
            guard_opening,
        } => (clear_dominance, cap_radius, guard_opening),
        _ => (false, false, false),
    };
    let [cd, target_spec] = specs;
    // Conditional momentum transfers keep their discrete source strength and
    // damage thresholds. In contrast, the unconditional lift below is
    // applied on every overlapping-pair sample, even with no relative motion.
    // Interpret its authored per-update accumulation as an acceleration while
    // contact persists. The damage weight applies only above the deformation threshold.
    let contact_lift = if timing.experimental_scaling {
        super::rates::integrate(cd.lift as f32, timing.authored_dt)
    } else {
        cd.lift as f32
    };
    let mut contact = false;
    let [self_id, other_id] = ids;
    let (ax, ay, az) = points(body, a, cd, a.capsized);
    // The source tests the attacking car's capsized flag for both cars.
    let (bx, by, bz) = points(other, b, target_spec, a.capsized);
    #[cfg(test)]
    let previous = if timing.car_impact == CarImpact::Study(super::collision_trace::Envelope::Sweep)
    {
        assert!(ids == [0, 1] || ids == [1, 0]);
        history
            .prior_pair
            .replace(Box::new([[ax, ay, az], [bx, by, bz]]))
    } else {
        None
    };
    let broadphase = f64::from(
        body.max_radius
            .wrapping_mul(body.max_radius)
            .wrapping_add(other.max_radius.wrapping_mul(other.max_radius)),
    ) * 1.5;
    if f64::from(distance(body.x, other.x, body.y, other.y, body.z, other.z)) < broadphase {
        if !a.caught[other_id] && (a.speed != 0.0 || b.speed != 0.0) {
            let ours = (a.power * a.speed * cd.moment).abs();
            let theirs = (b.power * b.speed * target_spec.moment).abs();
            a.dominate[other_id] = if ours == theirs {
                cd.moment > target_spec.moment
                    || (timing.java_bug_fixes
                        && cd.moment == target_spec.moment
                        && self_id < other_id)
            } else {
                ours > theirs
            };
            a.caught[other_id] = true;
        }
    } else {
        a.caught[other_id] = false;
        #[cfg(test)]
        if clear_dominance {
            a.dominate[other_id] = false;
        }
    }
    if !a.caught[other_id] || !timing.experimental_scaling {
        history.impact_load.remove(&other_id);
    }
    #[cfg(test)]
    if matches!(timing.car_impact, CarImpact::Decay(..)) && !a.caught[other_id] {
        history.loads.remove(&other_id);
    }
    #[cfg(test)]
    let mut changes = [None; 16];
    #[cfg(test)]
    let mut anchors = if let CarImpact::Progress(rule) = timing.car_impact {
        assert!(ids == [0, 1] || ids == [1, 0]);
        Some((
            rule,
            history.anchors.take().unwrap_or_default(),
            half_track(body).min(half_track(other)),
        ))
    } else {
        None
    };
    #[cfg(test)]
    let previous_hit = if matches!(
        timing.car_impact,
        CarImpact::Follow(_) | CarImpact::Deform(_)
    ) {
        history.outgoing.remove(&other_id)
    } else {
        None
    };
    #[cfg(test)]
    let mut touched = 0_u16;
    #[cfg(test)]
    let mut spent = match timing.car_impact {
        CarImpact::Follow(
            super::follow_up::Rule::Consecutive
            | super::follow_up::Rule::Fractional(_)
            | super::follow_up::Rule::Residual,
        ) => [0; 2],
        _ => previous_hit.as_ref().map_or([0; 2], |old| old.spent),
    };
    #[cfg(test)]
    let mut peaks = previous_hit.as_ref().map_or([[0.; 16]; 2], |old| old.peaks);
    if !a.dominate[other_id] {
        #[cfg(test)]
        if cap_radius {
            history.contact_speeds.remove(&other_id);
        }
        return false;
    }
    // Freeze the weight through the entire directed pass, including fresh
    // wheels on the first shove. Only actual velocity changes spend load.
    let wear = timing.experimental_scaling && a.caught[other_id];
    #[cfg(test)]
    let wear = wear
        && matches!(
            timing.car_impact,
            CarImpact::Playable | CarImpact::ImpactWear
        );
    let mut exchanged = 0.;
    let weight = if wear {
        history
            .impact_load
            .get(&other_id)
            .map_or(1., |&load| libm::powf(0.95, load))
    } else {
        1.
    };

    let damage_force = |force| super::damage::DamageForce(force, weight);
    let dz = relative(a.scz, b.scz);
    let dx = relative(a.scx, b.scx);
    let n3 = ((dz * dz + dx * dx) / 16.0) as i32;
    #[cfg(test)]
    let n3 = super::collision_trace::entry_channels(ids).map_or(n3, |[first, second]| {
        let x = relative(first[0], second[0]);
        let z = relative(first[1], second[1]);
        ((z * z + x * x) / 16.0) as i32
    });
    // Multiplayer collision envelope and multiplier from the original engine.
    let envelope =
        |speed: i32| speed.wrapping_add(28000) as f32 * (target_spec.comprad + cd.comprad);
    let original = envelope(n3);
    let radius = original;
    #[cfg(test)]
    let radius = if cap_radius {
        original.min(envelope(
            *history.contact_speeds.get(&other_id).unwrap_or(&n3),
        ))
    } else {
        radius
    };
    #[cfg(test)]
    let center_separation =
        (other.x - body.x) * relative(b.scx, a.scx) + (other.z - body.z) * relative(b.scz, a.scz);
    #[cfg(test)]
    let radius = if let CarImpact::Study(mode) = timing.car_impact {
        let distance_sq = (other.x - body.x).powi(2) + (other.z - body.z).powi(2);
        // relative() sums four wheels. Project the mean onto the center line.
        let receding_sq = if center_separation > 0. && distance_sq > 0. {
            (center_separation * 0.25).powi(2) / distance_sq
        } else {
            0.
        };
        mode.squared_radius(
            (dz * dz + dx * dx) / 16.0,
            target_spec.comprad + cd.comprad,
            timing.authored_dt,
            receding_sq,
        )
    } else {
        radius
    };
    #[cfg(test)]
    let shared = if let CarImpact::Share(reach) = timing.car_impact {
        reach.neighbors(
            [[ax, ay, az], [bx, by, bz]],
            [dx, dz],
            center_separation,
            radius,
            (28000. * (target_spec.comprad + cd.comprad)).sqrt(),
            half_track(body).min(half_track(other)),
        )
    } else {
        [0.; 16]
    };
    #[cfg(test)]
    let mut raw_overlap = false;
    #[cfg(test)]
    let incoming = [a.scx, a.scz, b.scx, b.scz];
    #[cfg(test)]
    let delta = [other.x - body.x, other.z - body.z];
    for j in 0..4 {
        for k in 0..4 {
            let separation = distance(ax[j], bx[k], ay[j], by[k], az[j], bz[k]) as f32;
            #[cfg(test)]
            let separation = previous.as_ref().map_or(separation, |old| {
                let start = std::array::from_fn(|axis| old[0][axis][j] - old[1][axis][k]);
                // Only fill crossings missed by both endpoints. A departure
                // from a previously overlapping sample is not a second entry.
                if start.iter().map(|x| x * x).sum::<f32>() < radius {
                    return separation;
                }
                super::collision_trace::closest_squared(
                    start,
                    [ax[j] - bx[k], ay[j] - by[k], az[j] - bz[k]],
                )
            });
            #[cfg(test)]
            if separation >= radius
                && let Some((rule, ref mut slots, _)) = anchors
            {
                rule.miss(&mut slots[j * 4 + k], separation);
            }
            #[cfg(test)]
            {
                raw_overlap |= separation < original;
            }
            let admitted = separation < radius;
            #[cfg(test)]
            let admitted = admitted
                || (shared[j * 4 + k] > 0.
                    && matches!(timing.car_impact,CarImpact::Share(rule) if !rule.shares_motion()));
            // Two-car replay only. Preserve the original order up through a
            // selected pass, or replay just that pair without other shoves.
            #[cfg(test)]
            if let CarImpact::PairWindow { first, last } = timing.car_impact {
                let index = 16 * self_id + 4 * j + k;
                if !(usize::from(first)..=usize::from(last)).contains(&index) {
                    continue;
                }
            }
            if admitted {
                contact |= separation < radius;
                #[cfg(test)]
                let pair_separation = delta[0] * (incoming[2][k] - incoming[0][j])
                    + delta[1] * (incoming[3][k] - incoming[1][j]);
                #[cfg(test)]
                let suppress = timing.car_impact == CarImpact::Sustained
                    || (pair_separation > 0.0
                        && (timing.car_impact == CarImpact::ApproachGuard
                            || (guard_opening && center_separation > 0.0)));
                #[cfg(test)]
                let anchor = super::collision_trace::Anchor {
                    delta: [bx[k] - ax[j], by[k] - ay[j], bz[k] - az[j]],
                    depth: radius.sqrt() - separation.sqrt(),
                    entry_radius_sq: radius,
                    interrupted: false,
                };
                #[cfg(test)]
                let suppress = suppress
                    || anchors.as_ref().is_some_and(|(rule, slots, width)| {
                        slots[j * 4 + k].is_some_and(|old| !rule.allows(old, anchor, *width))
                    });
                let before = [
                    [a.scx[j], a.scy[j], a.scz[j]],
                    [b.scx[k], b.scy[k], b.scz[k]],
                ];
                #[cfg(test)]
                let damage = [a.hitmag, b.hitmag];
                #[cfg(test)]
                let mut transfers = 0;
                #[cfg(test)]
                let weights =
                    if let CarImpact::Follow(rule) | CarImpact::Deform(rule) = timing.car_impact {
                        touched |= 1 << (4 * j + k);
                        previous_hit.as_ref().map_or([1.; 2], |old| {
                            old.weights(
                                rule,
                                timing.authored_dt,
                                [j, k],
                                incoming,
                                [bx[k] - ax[j], bz[k] - az[j]],
                            )
                        })
                    } else if let CarImpact::Decay(curve, scope) = timing.car_impact {
                        [history
                            .loads
                            .get(&other_id)
                            .map_or(1., |load| load.weight(curve, scope, j * 4 + k));
                            2]
                    } else {
                        [1.; 2]
                    };
                #[cfg(not(test))]
                let impulse = |_, ours, theirs| transfer(ours, theirs, cd, target_spec);
                #[cfg(test)]
                let impulse = |axis: usize, ours, theirs| {
                    if suppress {
                        return None;
                    }
                    let (ours, theirs) =
                        if let CarImpact::ReadEntry { gate, impulse } = timing.car_impact {
                            let entry = (incoming[axis][j], incoming[axis + 2][k]);
                            let current = (ours, theirs);
                            let (a, b) = if gate { entry } else { current };
                            if (a * cd.moment).abs() <= (b * target_spec.moment).abs() {
                                return None;
                            }
                            if impulse { entry } else { current }
                        } else {
                            (ours, theirs)
                        };
                    let hit = transfer(
                        timing.car_impact,
                        ours,
                        theirs,
                        delta[axis],
                        cd,
                        target_spec,
                    );
                    match timing.car_impact {
                        CarImpact::Decay(curve, _) => {
                            let weight = weights[axis];
                            if hit.is_some_and(|(reverse, push, _)| {
                                super::decay::preserve(curve, delta[axis], reverse, push)
                            }) {
                                return hit;
                            }
                            if curve == super::decay::Curve::Gain {
                                super::fractional::Method::Gain.apply(hit, ours, theirs, cd, weight)
                            } else {
                                super::follow_up::scaled(hit, weight)
                            }
                        }
                        CarImpact::Fractional(method) => {
                            method.apply(hit, ours, theirs, cd, timing.authored_dt)
                        }
                        CarImpact::Follow(super::follow_up::Rule::Fractional(method)) => {
                            method.apply(hit, ours, theirs, cd, weights[axis])
                        }
                        CarImpact::Follow(_) => super::follow_up::scaled(hit, weights[axis]),
                        _ => hit,
                    }
                };
                if let Some((reverse, push, lift)) = impulse(0, a.scx[j], b.scx[k]) {
                    #[cfg(test)]
                    {
                        transfers |= 1;
                        spent[0] |= 1 << (4 * j + k);
                    }
                    b.scx[k] += push;
                    a.scx[j] -= reverse;
                    a.scy[j] -= lift;
                    #[cfg(test)]
                    let (reverse, push, lift) = super::decay::damage_input(
                        timing.car_impact,
                        delta[0],
                        weights[0],
                        (reverse, push, lift),
                    );
                    #[cfg(test)]
                    let _deformation = super::follow_up::deformation(
                        timing.car_impact,
                        weights[0],
                        &mut peaks[0][4 * j + k],
                        push,
                        reverse,
                    );
                    b.reg_horizontal(
                        k,
                        damage_force(push * cd.moment * 1.27),
                        other,
                        target_spec,
                        rng,
                        false,
                    );
                    a.reg_horizontal(
                        j,
                        damage_force(-reverse * cd.moment * 1.27),
                        body,
                        cd,
                        rng,
                        false,
                    );
                    b.regy(k, damage_force(lift * 7.), other, target_spec, rng);
                    let _spark = rng.random() > rng.random();
                }
                #[cfg(test)]
                let x_damage = [a.hitmag - damage[0], b.hitmag - damage[1]];
                if let Some((reverse, push, lift)) = impulse(1, a.scz[j], b.scz[k]) {
                    #[cfg(test)]
                    {
                        transfers |= 2;
                        spent[1] |= 1 << (4 * j + k);
                    }
                    b.scz[k] += push;
                    a.scz[j] -= reverse;
                    a.scy[j] -= lift;
                    #[cfg(test)]
                    let (reverse, push, lift) = super::decay::damage_input(
                        timing.car_impact,
                        delta[1],
                        weights[1],
                        (reverse, push, lift),
                    );
                    #[cfg(test)]
                    let _deformation = super::follow_up::deformation(
                        timing.car_impact,
                        weights[1],
                        &mut peaks[1][4 * j + k],
                        push,
                        reverse,
                    );
                    b.reg_horizontal(
                        k,
                        damage_force(push * cd.moment * 1.27),
                        other,
                        target_spec,
                        rng,
                        true,
                    );
                    a.reg_horizontal(
                        j,
                        damage_force(-reverse * cd.moment * 1.27),
                        body,
                        cd,
                        rng,
                        true,
                    );
                    b.regy(k, damage_force(lift * 7.), other, target_spec, rng);
                    let _spark = rng.random() > rng.random();
                }
                #[cfg(test)]
                if timing.car_impact == CarImpact::Follow(super::follow_up::Rule::Residual) {
                    for (axis, (ours, theirs)) in [(a.scx[j], b.scx[k]), (a.scz[j], b.scz[k])]
                        .into_iter()
                        .enumerate()
                    {
                        if (ours * cd.moment).abs() <= (theirs * target_spec.moment).abs() {
                            spent[axis] &= !(1 << (4 * j + k));
                        }
                    }
                }
                let exchange = || {
                    (before[0][0] - a.scx[j]).abs()
                        + (before[1][0] - b.scx[k]).abs()
                        + (before[0][2] - a.scz[j]).abs()
                        + (before[1][2] - b.scz[k]).abs()
                };
                if wear {
                    exchanged += exchange();
                }
                #[cfg(test)]
                {
                    *transferred |= transfers != 0;
                    if transfers != 0 && matches!(timing.car_impact, CarImpact::Decay(..)) {
                        changes[j * 4 + k] = Some(exchange());
                    }
                }
                #[cfg(test)]
                if transfers != 0
                    && let Some((_, ref mut slots, _)) = anchors
                {
                    let slot = &mut slots[j * 4 + k];
                    *slot = Some(super::collision_trace::Anchor {
                        entry_radius_sq: slot.map_or(radius, |old| old.entry_radius_sq),
                        ..anchor
                    });
                }
                if separation < radius {
                    b.scy[k] -= contact_lift;
                }
                #[cfg(test)]
                super::collision_trace::record(super::collision_trace::Sample {
                    ids,
                    wheels: [j, k],
                    before,
                    after: [
                        [a.scx[j], a.scy[j], a.scz[j]],
                        [b.scx[k], b.scy[k], b.scz[k]],
                    ],
                    damage: [a.hitmag - damage[0], b.hitmag - damage[1]],
                    x_damage,
                    probe_delta: [bx[k] - ax[j], by[k] - ay[j], bz[k] - az[j]],
                    probe_distance: separation.sqrt(),
                    envelope: radius.sqrt(),
                    transfers,
                    lift: if separation < radius {
                        contact_lift
                    } else {
                        0.
                    },
                    center_separation,
                    pair_separation,
                });
            }
        }
    }
    let repair = timing.java_bug_fixes;
    #[cfg(test)]
    let repair = repair && timing.car_impact == CarImpact::Playable;
    if contact && repair {
        resolve_contact(
            a,
            b,
            body,
            other,
            [cd.moment, target_spec.moment],
            timing.authored_dt,
            [dx, dz],
        );
    }
    if exchanged > 0. {
        // One unit is the sum of the two horizontal impulse caps.
        *history.impact_load.entry(other_id).or_default() += exchanged / 600.;
    }
    #[cfg(test)]
    if let CarImpact::Decay(curve, scope) = timing.car_impact
        && a.caught[other_id]
        && changes.iter().any(Option::is_some)
    {
        history
            .loads
            .entry(other_id)
            .or_default()
            .record(curve, scope, changes);
    }
    #[cfg(test)]
    if touched != 0 {
        history.outgoing.insert(
            other_id,
            super::follow_up::Outgoing {
                touched,
                spent,
                peaks,
                channels: [a.scx, a.scz, b.scx, b.scz],
            },
        );
    }
    #[cfg(test)]
    if let CarImpact::Share(rule) = timing.car_impact
        && rule.shares_motion()
        && shared.iter().any(|&w| w > 0.)
    {
        let mut wa = [0_f32; 4];
        let mut wb = [0_f32; 4];
        for (idx, w) in shared.into_iter().enumerate() {
            wa[idx / 4] = wa[idx / 4].max(w);
            wb[idx % 4] = wb[idx % 4].max(w);
        }
        rule.carry(a, [incoming[0], incoming[1]], [-dx, -dz], wa);
        rule.carry(b, [incoming[2], incoming[3]], [dx, dz], wb);
    }
    #[cfg(test)]
    if let Some((_, slots, _)) = anchors {
        history.anchors = Some(slots);
    }
    #[cfg(test)]
    super::collision_trace::scan(self_id, || {
        let dz = relative(a.scz, b.scz);
        let dx = relative(a.scx, b.scx);
        super::collision_trace::SquaredScan {
            distances: std::array::from_fn(|pair| {
                let (j, k) = (pair / 4, pair % 4);
                distance(ax[j], bx[k], ay[j], by[k], az[j], bz[k]) as f32
            }),
            radius: original,
            radius_after: envelope(((dz * dz + dx * dx) / 16.0) as i32),
        }
    });
    #[cfg(test)]
    // Dropping a pair solely because of the cap must not rearm it.
    if cap_radius {
        if raw_overlap {
            history.contact_speeds.entry(other_id).or_insert(n3);
        } else {
            history.contact_speeds.remove(&other_id);
        }
    }
    contact
}

fn half_track(car: &Body) -> f32 {
    (car.geometry.keyx[1] as f32 - car.geometry.keyx[0] as f32).abs() * 0.5
}

// The source uses moment as mass. Share relative velocity changes by
// inverse mass and respect the same per-axis limits as the authored shoves.
fn split_change(change: f32, [ours, theirs]: [f32; 2]) -> (f32, f32) {
    let scale = change / (ours + theirs);
    (
        (scale * theirs).clamp(-300., 300.),
        (scale * ours).clamp(-300., 300.),
    )
}

// A subset of wheels can exchange momentum while the two chassis still
// converge. Protect a small core inside each car, based on its axle width.
// Use velocity only so drive still owns wall, ground and chassis movement.
fn resolve_contact(
    a: &mut Mad,
    b: &mut Mad,
    body: &Body,
    other: &Body,
    masses: [f32; 2],
    dt: f32,
    [dx, dz]: [f32; 2],
) {
    let width = half_track(body) + half_track(other);
    let height = other.y - body.y;
    let x = other.x - body.x;
    let z = other.z - body.z;
    let squared = x * x + z * z;
    if squared == 0. || height.abs() >= width {
        return;
    }
    let distance = squared.sqrt();
    let gap = distance - (width * width - height * height).sqrt();
    // Allow travel up to the boundary this tick. Recover existing overlap
    // over a source update instead of demanding a one-tick correction.
    let horizon = if gap < 0. { dt.max(1.) } else { dt };
    let limit = gap / horizon;
    let closing = (x * relative(a.scx, b.scx) + z * relative(a.scz, b.scz)) * 0.25;
    // relative() sums four wheel channels. Compare the mean before and
    // after the entire directed exchange along the unnormalized center line.
    // Keep outward shoves. A hit must not increase closing speed, but
    // stopping at the outer probe radius would prevent sustained ramming.
    // Limit even unopposed motion once it would enter the chassis core.
    let entry = (x * dx + z * dz) * 0.25;
    let excess = closing - entry.min(limit * distance);
    if excess <= 0. {
        return;
    }
    let scale = excess / squared;
    for (axis, ours, theirs) in [(x, &mut a.scx, &mut b.scx), (z, &mut a.scz, &mut b.scz)] {
        let (reverse, push) = split_change(axis * scale, masses);
        for (u, v) in ours.iter_mut().zip(theirs) {
            *u -= reverse;
            *v += push;
        }
    }
}

fn points(body: &Body, mad: &Mad, cd: CarSpec, capsized: bool) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let mut x = std::array::from_fn(|k| body.x + body.geometry.keyx[k] as f32);
    let mut y = [body.y
        + if capsized {
            (cd.flipy + mad.squash) as f32
        } else {
            body.geometry.grat as f32
        }; 4];
    let mut z = std::array::from_fn(|k| body.z + body.geometry.keyz[k] as f32);
    rot(&mut x, &mut y, body.x, body.y, body.xy);
    rot(&mut y, &mut z, body.y, body.z, body.zy);
    rot(&mut x, &mut z, body.x, body.z, body.xz);
    (x, y, z)
}
fn relative(a: [f32; 4], b: [f32; 4]) -> f32 {
    a[0] - b[0] + a[1] - b[1] + a[2] - b[2] + a[3] - b[3]
}
#[allow(clippy::many_single_char_names)]
fn distance(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> i32 {
    // Mad.rpy narrows before the envelope comparison, including Java's
    // saturating conversion for distances beyond i32's range.
    ((a - b) * (a - b) + (c - d) * (c - d) + (e - f) * (e - f)) as i32
}

#[cfg(all(test, feature = "legacy-oracle"))]
mod tests {
    use super::*;
    use crate::legacy_physics::{Geometry, TORNADO};

    #[test]
    fn collision_distance_narrowing_matches_java() {
        for line in include_str!("../../tests/fixtures/collision_distance.csv").lines() {
            let fields = line.split(',').collect::<Vec<_>>();
            let values: [f32; 6] = std::array::from_fn(|index| {
                f32::from_bits(u32::from_str_radix(fields[index], 16).unwrap())
            });
            assert_eq!(
                distance(
                    values[0], values[1], values[2], values[3], values[4], values[5]
                ),
                fields[6].parse::<i32>().unwrap()
            );
        }
    }

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn multiplayer_impulses_match_java_reference() {
        let geometry = Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        };
        let mut c = Body {
            x: -300.0,
            y: 206.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
            geometry,
            polygons: vec![].into(),
            max_radius: 220,
        };
        let mut d = c.clone();
        d.x = -180.0;
        d.z = 80.0;
        d.xz = 45.0;
        let mut a = Mad {
            power: 98.0,
            speed: 120.0,
            ..Mad::default()
        };
        let mut b = Mad {
            power: 75.0,
            speed: -45.0,
            ..Mad::default()
        };
        for k in 0..4 {
            a.scx[k] = 40.0 + k as f32 * 3.0;
            a.scz[k] = 120.0 - k as f32 * 4.0;
            b.scx[k] = -20.0 + k as f32 * 2.0;
            b.scz[k] = -30.0 - k as f32 * 3.0;
        }
        let mut rng = PhysicsRandom::default();
        for (step, line) in include_str!("../../tests/fixtures/collision.csv")
            .lines()
            .enumerate()
        {
            collide(
                &mut a,
                &mut c,
                &mut b,
                &mut d,
                [0, 1],
                [TORNADO; 2],
                &mut rng,
                Step::SOURCE,
            );
            collide(
                &mut b,
                &mut d,
                &mut a,
                &mut c,
                [1, 0],
                [TORNADO; 2],
                &mut rng,
                Step::SOURCE,
            );
            let f: Vec<_> = line.split(',').collect();
            assert_eq!(
                [a.dominate[1], a.caught[1], b.dominate[0], b.caught[0]],
                std::array::from_fn(|k| f[k] == "1")
            );
            let actual = [a.scx, a.scy, a.scz, b.scx, b.scy, b.scz]
                .into_iter()
                .flatten()
                .map(f32::to_bits)
                .collect::<Vec<_>>();
            let expected = f[4..]
                .iter()
                .map(|s| u32::from_str_radix(s, 16).unwrap())
                .collect::<Vec<_>>();
            assert_eq!(actual, expected, "step {step}");
        }
    }
    #[test]
    #[allow(clippy::many_single_char_names, clippy::too_many_lines)]
    fn mixed_car_impulses_and_deformation_match_java() {
        use crate::{
            car::BUILTIN_SPECS,
            model::{PaintChannel, Polygon},
        };
        let lines = include_str!("../../tests/fixtures/mixed_collision.csv")
            .lines()
            .collect::<Vec<_>>();
        for scenario in 0..3 {
            let geometry = Geometry {
                keyx: [-65, 65, -65, 65],
                keyz: [55, 55, -147, -147],
                grat: 44,
            };
            let mut c = Body {
                x: -300.0,
                y: 206.0,
                z: 0.0,
                xz: 0.0,
                xy: 0.0,
                zy: 0.0,
                wxz: 0.0,
                geometry,
                polygons: vec![Polygon {
                    vertices: vec![[-65, -50, 55], [-40, -44, 55], [-65, -50, 80]],
                    color: [133, 186, 255],
                    material: crate::model::PolygonMaterial::Opaque,
                    paint: PaintChannel::Fixed,
                    light: crate::model::LightChannel::None,
                    surface: crate::model::SurfaceSemantics::default(),
                }]
                .into(),
                max_radius: 220,
            };
            let mut d = c.clone();
            d.x = -180.0;
            d.z = 80.0;
            d.xz = 45.0;
            d.geometry = Geometry {
                keyx: [-80, 80, -80, 80],
                keyz: [70, 70, -170, -170],
                grat: 60,
            };
            d.polygons = vec![Polygon {
                vertices: vec![[-80, -50, 70], [-55, -44, 70], [-80, -50, 95]],
                color: [133, 186, 255],
                material: crate::model::PolygonMaterial::Opaque,
                paint: PaintChannel::Fixed,
                light: crate::model::LightChannel::None,
                surface: crate::model::SurfaceSemantics::default(),
            }]
            .into();
            let mut a = Mad {
                power: if scenario == 2 { 0.0 } else { 98.0 },
                speed: if scenario == 2 { 1.0 } else { 120.0 },
                capsized: scenario == 1,
                ..Mad::default()
            };
            let mut b = Mad {
                power: if scenario == 2 { 0.0 } else { 75.0 },
                speed: if scenario == 2 { 1.0 } else { -45.0 },
                ..Mad::default()
            };
            for k in 0..4 {
                a.scx[k] = 40.0 + k as f32 * 3.0;
                a.scz[k] = 120.0 - k as f32 * 4.0;
                b.scx[k] = -20.0 + k as f32 * 2.0;
                b.scz[k] = -30.0 - k as f32 * 3.0;
            }
            let mut rng = PhysicsRandom::default();
            for step in 0..12 {
                collide(
                    &mut a,
                    &mut c,
                    &mut b,
                    &mut d,
                    [0, 1],
                    [BUILTIN_SPECS[0], BUILTIN_SPECS[1]],
                    &mut rng,
                    Step::SOURCE,
                );
                collide(
                    &mut b,
                    &mut d,
                    &mut a,
                    &mut c,
                    [1, 0],
                    [BUILTIN_SPECS[1], BUILTIN_SPECS[0]],
                    &mut rng,
                    Step::SOURCE,
                );
                let fields = lines[scenario * 12 + step].split(',').collect::<Vec<_>>();
                assert_eq!(
                    [a.dominate[1], a.caught[1], b.dominate[0], b.caught[0]],
                    std::array::from_fn(|k| fields[k + 1] == "1")
                );
                let actual = [a.scx, a.scy, a.scz, b.scx, b.scy, b.scz]
                    .into_iter()
                    .flatten()
                    .map(f32::to_bits)
                    .collect::<Vec<_>>();
                let expected = fields[5..29]
                    .iter()
                    .map(|s| u32::from_str_radix(s, 16).unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(actual, expected, "scenario={scenario}, step={step}");
                let actual = [a.hitmag, a.squash, a.nbsq, b.hitmag, b.squash, b.nbsq]
                    .into_iter()
                    .chain(
                        c.polygons
                            .iter()
                            .chain(d.polygons.iter())
                            .flat_map(|p| p.vertices.iter().flatten().copied()),
                    )
                    .collect::<Vec<_>>();
                let expected = fields[29..]
                    .iter()
                    .map(|s| s.parse::<i32>().unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(actual, expected, "damage scenario={scenario}, step={step}");
            }
        }
    }

    fn identical_pair() -> (Mad, Body, Mad, Body) {
        let geometry = Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        };
        let first_body = Body {
            x: 0.0,
            y: 206.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
            geometry,
            polygons: Vec::new().into(),
            max_radius: 220,
        };
        let mut second_body = first_body.clone();
        second_body.x = 20.0;
        let mut first = Mad {
            power: 98.0,
            speed: 100.0,
            ..Mad::default()
        };
        let mut second = first.clone();
        first.scz = [120.0; 4];
        second.scz = [-30.0; 4];
        (first, first_body, second, second_body)
    }

    #[test]
    fn angled_contact_preserves_tangential_motion_and_outward_shoves() {
        let (mut a, body, mut b, mut other) = identical_pair();
        other.x = 192.;
        other.z = 256.;
        a.scx = [20.; 4];
        a.scz = [10.; 4];
        b.scz = [0.; 4];
        // The initial mean velocity difference was (0, 0). The combined
        // shove increased closing speed. Remove just its normal component.
        resolve_contact(&mut a, &mut b, &body, &other, [3., 1.], 0.25, [0., 0.]);
        assert_eq!(
            [a.scx, a.scz, b.scx, b.scz],
            [[17.; 4], [6.; 4], [9.; 4], [12.; 4]]
        );
        // Preserve separation that existed before a pull back together.
        resolve_contact(&mut a, &mut b, &body, &other, [3., 1.], 0.25, [-48., -64.]);
        assert_eq!(
            [a.scx, a.scz, b.scx, b.scz],
            [[14.; 4], [2.; 4], [18.; 4], [24.; 4]]
        );
        // A shove that already separates the pair needs no correction.
        resolve_contact(&mut a, &mut b, &body, &other, [3., 1.], 0.25, [0., 0.]);
        assert_eq!(
            [a.scx, a.scz, b.scx, b.scz],
            [[14.; 4], [2.; 4], [18.; 4], [24.; 4]]
        );
    }

    #[test]
    fn chassis_recovery_leaves_lift_spin_and_clear_passes_alone() {
        let (mut a, body, mut b, mut other) = identical_pair();
        a.scx = [-3., -1., 1., 3.];
        let before = [a.scx, b.scx, a.scz, b.scz, a.scy, b.scy];
        other.y += 200.;
        resolve_contact(&mut a, &mut b, &body, &other, [1., 1.], 0.25, [0., 600.]);
        assert_eq!(before, [a.scx, b.scx, a.scz, b.scz, a.scy, b.scy]);
        other.y = body.y;
        resolve_contact(&mut a, &mut b, &body, &other, [1., 1.], 0.25, [0., 600.]);
        // The 130 cm track at 20 cm separation needs 110 cm of recovery.
        assert_eq!(a.scx, before[0].map(|v| v - 55.));
        assert_eq!(b.scx, [55.; 4]);
        assert_eq!(before[2..], [a.scz, b.scz, a.scy, b.scy]);
    }

    #[test]
    fn source_identical_collision_tie_matches_java_with_either_scaling() {
        let (first, first_body, second, second_body) = identical_pair();
        let java: Vec<u8> = include_str!("../../tests/fixtures/behavior_policy.csv")
            .lines()
            .find(|line| line.starts_with("collision,"))
            .unwrap()
            .split(',')
            .skip(3)
            .map(|value| value.parse().unwrap())
            .collect();
        for scaling in [false, true] {
            let (mut a, mut b) = (first.clone(), second.clone());
            let (mut c, mut d) = (first_body.clone(), second_body.clone());
            let mut random = PhysicsRandom::default();
            let timing = Step::SOURCE.with_experimental_scaling(scaling);
            assert!(!collide(
                &mut a,
                &mut c,
                &mut b,
                &mut d,
                [0, 1],
                [TORNADO; 2],
                &mut random,
                timing
            ));
            assert!(!collide(
                &mut b,
                &mut d,
                &mut a,
                &mut c,
                [1, 0],
                [TORNADO; 2],
                &mut random,
                timing
            ));
            assert_eq!(
                [
                    u8::from(a.dominate[1]),
                    u8::from(a.caught[1]),
                    u8::from(b.dominate[0]),
                    u8::from(b.caught[0])
                ]
                .as_slice(),
                java
            );
            assert_eq!(a.scz, first.scz);
            assert_eq!(b.scz, second.scz);
        }
    }

    #[test]
    fn identical_cars_use_player_id_to_resolve_an_exact_tie() {
        let (mut first, mut first_body, mut second, mut second_body) = identical_pair();
        let mut rng = PhysicsRandom::default();

        assert!(collide(
            &mut first,
            &mut first_body,
            &mut second,
            &mut second_body,
            [0, 1],
            [TORNADO; 2],
            &mut rng,
            Step::SOURCE.with_java_bug_fixes(true),
        ));
        let velocities = [
            first.scx, first.scy, first.scz, second.scx, second.scy, second.scz,
        ];
        let random = rng.clone();
        assert!(collide(
            &mut first,
            &mut first_body,
            &mut second,
            &mut second_body,
            [0, 1],
            [TORNADO; 2],
            &mut rng,
            Step::SOURCE.with_java_bug_fixes(true),
        ));
        assert_ne!(
            [
                first.scx, first.scy, first.scz, second.scx, second.scy, second.scz
            ],
            velocities,
            "persistent overlap still needs physical collision response"
        );
        assert_ne!(
            rng, random,
            "Java collision response should retain its random damage/effect draws"
        );
        collide(
            &mut second,
            &mut second_body,
            &mut first,
            &mut first_body,
            [1, 0],
            [TORNADO; 2],
            &mut rng,
            Step::SOURCE.with_java_bug_fixes(true),
        );

        assert!(first.dominate[1]);
        assert!(!second.dominate[0]);
        assert!(first.caught[1]);
        assert!(second.caught[0]);
    }
}

#[cfg(test)]
mod duration_tests {
    use super::*;
    use crate::legacy_physics::{Geometry, TORNADO};

    fn body() -> Body {
        Body {
            x: 0.0,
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
        }
    }
    fn pair() -> (Mad, Mad) {
        let a = Mad {
            dominate: vec![false, true],
            caught: vec![false, true],
            ..Mad::default()
        };
        let b = Mad {
            dominate: vec![false; 2],
            caught: vec![false; 2],
            ..Mad::default()
        };
        (a, b)
    }

    #[test]
    fn sustained_overlap_lift_accumulates_over_contact_time() {
        let spec = CarSpec {
            lift: 30,
            ..TORNADO
        };
        for divisions in [1_u16, 2, 6, 12, 24] {
            let (mut a, mut b) = pair();
            let (mut first, mut second) = (body(), body());
            let mut random = PhysicsRandom::default();
            let timing = Step {
                authored_dt: 1.0 / f32::from(divisions),
                ..Step::SOURCE
            }
            .with_experimental_scaling(true);
            for _ in 0..divisions {
                assert!(collide(
                    &mut a,
                    &mut first,
                    &mut b,
                    &mut second,
                    [0, 1],
                    [spec; 2],
                    &mut random,
                    timing
                ));
            }
            // Two attacker probes on the same axle lie inside the 167 cm
            // source envelope for each receiver channel. Pose is prescribed, so this isolates the continuous
            // contact load from driving, gravity and impact-transfer events.
            for velocity in b.scy {
                assert!(
                    (velocity + 60.0).abs() < 0.001,
                    "{divisions} subdivisions: {velocity}"
                );
            }
        }
    }

    #[test]
    fn transfer_impulses_damage_cues_and_random_draws_do_not_scale_with_duration() {
        let spec = CarSpec {
            lift: 30,
            revlift: 15,
            ..TORNADO
        };
        let run = |timing: Step| {
            let (mut a, mut b) = pair();
            let (mut first, mut second) = (body(), body());
            a.scx = [100.0; 4];
            a.scz = [150.0; 4];
            let mut random = PhysicsRandom::default();
            collide(
                &mut a,
                &mut first,
                &mut b,
                &mut second,
                [0, 1],
                [spec; 2],
                &mut random,
                timing,
            );
            (a, b, random)
        };
        for car_impact in [CarImpact::Original, CarImpact::Relative, CarImpact::Outward] {
            let (a, b, random) = run(Step {
                car_impact,
                ..Step::SOURCE
            });
            assert!(b.scz.iter().any(|&v| v > 0.0));
            for hz in [21, 60, 120, 240] {
                let (other_a, other_b, other_random) = run(Step {
                    car_impact,
                    ..Step::at(hz).with_experimental_scaling(true)
                });
                assert_eq!(
                    (other_a.scx, other_a.scy, other_a.scz),
                    (a.scx, a.scy, a.scz)
                );
                assert_eq!((other_b.scx, other_b.scz), (b.scx, b.scz));
                assert_eq!(other_b.tire_impact_events, b.tire_impact_events);
                assert_eq!(other_random, random);
            }
        }
    }
}

#[test]
fn repeated_transfers_check_relative_change_after_clamping() {
    let mut spec = crate::car::BUILTIN_SPECS[15];
    spec.push = 2;
    spec.revpush = 2;
    for sign in [-1.0, 1.0] {
        let exchange = |mode, speed| transfer(mode, speed * sign, -160.0 * sign, sign, spec, spec);
        assert_eq!(
            exchange(CarImpact::Original, 200.0),
            Some((-300.0 * sign, 300.0 * sign, spec.revlift as f32))
        );
        assert_eq!(exchange(CarImpact::Relative, 200.0), None);
        assert_eq!(
            exchange(CarImpact::Relative, -200.0),
            Some((-300.0 * sign, -300.0 * sign, spec.revlift as f32))
        );
        assert_eq!(exchange(CarImpact::Outward, 200.0), None);
        assert_eq!(exchange(CarImpact::Outward, -200.0), None);
        assert_eq!(exchange(CarImpact::Outward, 160.0), None);
        assert_eq!(
            transfer(
                CarImpact::Outward,
                100.0 * sign,
                -50.0 * sign,
                sign,
                spec,
                spec
            ),
            Some((-100.0 * sign, 200.0 * sign, spec.revlift as f32))
        );
    }
}

#[test]
fn momentum_ramp_scales_clipped_push_reverse_and_lift_together() {
    let mut car = crate::car::BUILTIN_SPECS[15];
    car.push = 2;
    car.revpush = 2;
    car.revlift = 12;
    car.moment = 2.;
    let mut other = car;
    other.moment = 1.;
    let rule = CarImpact::Ramp {
        percent: 20,
        follow_only: false,
    };
    for sign in [-1., 1.] {
        let hit = |v: f32| transfer(rule, sign * 200., -sign * v, 1., car, other);
        assert_eq!(hit(401.), None);
        assert_eq!(hit(400.), None);
        assert_eq!(hit(360.), Some((-150. * sign, 150. * sign, 6.)));
        assert_eq!(hit(320.), Some((-300. * sign, 300. * sign, 12.)));
        assert_eq!(hit(0.), Some((0., 300. * sign, 12.)));
        let (reverse, push, lift) = hit(399.999).unwrap();
        assert!(reverse.abs() < 0.01 && push.abs() < 0.01 && lift < 0.001);
    }
}

#[test]
fn centered_transfer_splits_the_cutoff_and_ignores_stationary_pairs() {
    let mut car = crate::car::BUILTIN_SPECS[15];
    car.push = 2;
    car.revpush = 2;
    car.revlift = 12;
    let hit = |a, b| transfer(CarImpact::Centered(20), a, b, 1., car, car);
    assert_eq!(hit(0., 0.), None);
    assert_eq!(hit(160., 200.), None);
    assert_eq!(hit(200., 200.), Some((150., 150., 6.)));
    assert_eq!(hit(200., 160.), Some((300., 300., 12.)));
}

#[test]
fn original_transfer_amplifies_until_momentum_dominance_changes() {
    let masheen = crate::car::BUILTIN_SPECS[13];
    let doctor = crate::car::BUILTIN_SPECS[15];
    let hit = |a, b| {
        transfer(CarImpact::Original, a, b, 1., masheen, doctor)
            .map(|(reverse, push, _)| (a - reverse, b + push))
    };
    // The first exchange multiplies the sum of squared speeds by five.
    // The second reaches the push cap. The third fails the momentum test.
    assert_eq!(hit(100., -50.), Some((200., 150.)));
    assert_eq!(hit(200., 150.), Some((-100., 450.)));
    assert_eq!(hit(-100., 450.), None);
}

#[test]
fn fractional_eligibility_can_end_before_the_second_half_step() {
    use super::fractional::Method;
    let car = crate::car::BUILTIN_SPECS[13];
    let other = crate::car::BUILTIN_SPECS[15];
    let hit = |a, b| transfer(CarImpact::Original, a, b, 1., car, other);
    for method in [Method::Post, Method::Local, Method::Linear, Method::Gain] {
        for (a, b) in [(100., 50.), (400., -180.), (-80., 35.)] {
            assert_eq!(method.apply(hit(a, b), a, b, car, 1.), hit(a, b));
        }
    }
    let (reverse, push, _) = Method::Post
        .apply(hit(100., 50.), 100., 50., car, 0.5)
        .unwrap();
    let (a, b) = (100. - reverse, 50. + push);
    assert!((a - 87.9).abs() < 0.1 && (b - 142.2).abs() < 0.1);
    assert_eq!(hit(a, b), None);
    assert_eq!(hit(100., 50.), Some((100., 200., 0.)));
}
