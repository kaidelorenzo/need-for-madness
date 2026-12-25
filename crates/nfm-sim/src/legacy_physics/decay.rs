//! Diagnostic attenuation over a directed dominance encounter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Curve {
    Exponential(u8),
    Hyperbolic,
    Impulse,
    Gain,
    // Impulse decay applied to damage before or after the Java threshold.
    Damage,
    Wear(u8),
    // Restore only shoves increasing the gap along the transfer axis.
    Opening,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Pair,
    Wheel,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Load([f32; 16]);

impl Load {
    pub(super) fn weight(&self, curve: Curve, scope: Scope, wheel: usize) -> f32 {
        let n = self.0[if scope == Scope::Pair { 0 } else { wheel }];
        match curve {
            Curve::Hyperbolic => 1. / (1. + 0.25 * n),
            Curve::Exponential(percent) | Curve::Wear(percent) => {
                libm::powf(f32::from(percent) / 100., n)
            }
            Curve::Impulse | Curve::Gain | Curve::Damage | Curve::Opening => libm::powf(0.8, n),
        }
    }

    // Commit after the directed pass so every wheel gets the full entry response.
    pub(super) fn record(&mut self, curve: Curve, scope: Scope, changes: [Option<f32>; 16]) {
        let amount = |change: f32| {
            if matches!(
                curve,
                Curve::Impulse | Curve::Damage | Curve::Wear(_) | Curve::Opening
            ) {
                // One unit is two capped horizontal velocity changes.
                change / 600.
            } else {
                1.
            }
        };
        if scope == Scope::Pair {
            if changes.iter().any(Option::is_some) {
                self.0[0] += amount(changes.into_iter().flatten().sum());
            }
        } else {
            for (load, change) in self.0.iter_mut().zip(changes) {
                if let Some(value) = change {
                    *load += amount(value);
                }
            }
        }
    }
}

#[test]
fn simultaneous_wheels_count_once_and_fresh_wheels_keep_full_strength() {
    let mut changes = [None; 16];
    changes[2] = Some(30.);
    changes[5] = Some(270.);
    for scope in [Scope::Pair, Scope::Wheel] {
        let mut count = Load::default();
        count.record(Curve::Exponential(80), scope, changes);
        count.record(Curve::Exponential(80), scope, [None; 16]);
        let fresh = if scope == Scope::Wheel { 1. } else { 0.8 };
        assert!((count.weight(Curve::Exponential(80), scope, 4) - fresh).abs() < 1e-6);
        assert!((count.weight(Curve::Exponential(80), scope, 2) - 0.8).abs() < 1e-6);
        count.record(Curve::Exponential(80), scope, changes);
        assert!((count.weight(Curve::Exponential(80), scope, 5) - 0.64).abs() < 1e-6);
        assert!((count.weight(Curve::Hyperbolic, scope, 5) - 2. / 3.).abs() < 1e-6);
        let mut impulse = Load::default();
        impulse.record(Curve::Impulse, scope, changes);
        let small = impulse.weight(Curve::Impulse, scope, 2);
        let large = impulse.weight(Curve::Impulse, scope, 5);
        if scope == Scope::Pair {
            assert!((small - 0.8_f32.sqrt()).abs() < 1e-6);
        } else {
            assert!(small > large && large > 0.8);
        }
    }
}

// Velocity and deformation use the same source impulse, with independent
// factors. For Opening, a closing shove is already scaled before registration.
pub(super) fn preserve(curve: Curve, gap: f32, reverse: f32, push: f32) -> bool {
    match curve {
        Curve::Damage | Curve::Wear(_) => true,
        Curve::Opening => (reverse + push) * gap > 0.,
        _ => false,
    }
}

pub(super) fn damage_input(
    mode: super::CarImpact,
    gap: f32,
    weight: f32,
    hit @ (reverse, push, lift): (f32, f32, f32),
) -> (f32, f32, f32) {
    if let super::CarImpact::Decay(curve, _) = mode
        && !matches!(curve, Curve::Wear(_))
        && preserve(curve, gap, reverse, push)
    {
        (reverse * weight, push * weight, lift * weight)
    } else {
        hit
    }
}

#[test]
fn opening_restores_motion_without_discounting_damage_twice() {
    let mode = super::CarImpact::Decay(Curve::Opening, Scope::Wheel);
    let hit = (-40., 100., 8.);
    let half = (-20., 50., 4.);
    assert!(preserve(Curve::Opening, 10., hit.0, hit.1));
    assert!(!preserve(Curve::Opening, -10., hit.0, hit.1));
    assert!(!preserve(Curve::Opening, 10., -100., 100.));
    assert_eq!(damage_input(mode, 10., 0.5, hit), half);
    assert_eq!(damage_input(mode, -10., 0.5, half), half);
}
