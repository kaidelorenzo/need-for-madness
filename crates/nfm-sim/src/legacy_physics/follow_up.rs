//! Isolate repeated wheel transfers from the full-strength entry pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rule {
    Duration,
    Closing,
    NewPair,
    AxisDuration,
    /// Only uninterrupted same-axis transfers receive a time weight.
    Consecutive,
    Fractional(super::fractional::Method),
    /// Also require the previous shove to have left the attacker dominant.
    Residual,
    AxisClosing,
    HalfRepeat,
    Tune {
        push: u8,
        reverse: u8,
        threshold: u8,
        repeat: u8,
    },
    Peak,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Outgoing {
    pub touched: u16,
    pub spent: [u16; 2],
    pub peaks: [[f32; 16]; 2],
    pub channels: [[f32; 4]; 4],
}

impl Outgoing {
    pub fn weights(
        &self,
        rule: Rule,
        dt: f32,
        [j, k]: [usize; 2],
        incoming: [[f32; 4]; 4],
        delta: [f32; 2],
    ) -> [f32; 2] {
        if rule == Rule::Peak {
            return [1.; 2];
        }
        if rule == Rule::Duration {
            return [dt.min(1.); 2];
        }
        if rule == Rule::NewPair && self.touched & (1 << (4 * j + k)) == 0 {
            return [1.; 2];
        }
        // Project both samples onto the current approach direction. With fixed
        // masses the reduced mass cancels in the ratio of closing momenta.
        std::array::from_fn(|axis| {
            if matches!(
                rule,
                Rule::AxisDuration
                    | Rule::Consecutive
                    | Rule::Fractional(_)
                    | Rule::Residual
                    | Rule::AxisClosing
                    | Rule::HalfRepeat
                    | Rule::Tune { .. }
            ) {
                if self.spent[axis] & (1 << (4 * j + k)) == 0 {
                    return 1.;
                }
                if matches!(
                    rule,
                    Rule::AxisDuration | Rule::Consecutive | Rule::Fractional(_) | Rule::Residual
                ) {
                    return if rule == Rule::AxisDuration {
                        dt.min(1.)
                    } else {
                        dt
                    };
                }
            }
            let relative = |v: &[[f32; 4]; 4]| v[axis][j] - v[axis + 2][k];
            let now = relative(&incoming);
            if now * delta[axis] <= 0. {
                return 0.;
            }
            let old = (relative(&self.channels) * now.signum()).max(0.);
            ((now.abs() - old) / now.abs()).clamp(0., 1.)
        })
    }
}

pub(super) fn scaled(hit: Option<(f32, f32, f32)>, weight: f32) -> Option<(f32, f32, f32)> {
    let (reverse, push, lift) = hit?;
    (weight > 0.).then_some((reverse * weight, push * weight, lift * weight))
}

#[test]
fn only_the_increase_in_closing_speed_renews_a_spent_axis() {
    let mut old = Outgoing {
        touched: 1,
        spent: [1, 0],
        peaks: [[0.; 16]; 2],
        channels: [[0.; 4]; 4],
    };
    old.channels[0][0] = 30.;
    let mut incoming = old.channels;
    incoming[1][0] = -40.;
    let weights = |rule, channels| old.weights(rule, 0.25, [0, 0], channels, [10., 10.]);
    assert_eq!(weights(Rule::Closing, incoming), [0., 0.]);
    incoming[0][0] = 40.;
    assert_eq!(weights(Rule::Closing, incoming), [0.25, 0.]);
    assert_eq!(weights(Rule::AxisClosing, incoming), [0.25, 1.]);
    assert_eq!(weights(Rule::Duration, incoming), [0.25, 0.25]);
    assert_eq!(weights(Rule::AxisDuration, incoming), [0.25, 1.]);
    assert_eq!(
        old.weights(Rule::NewPair, 0.25, [1, 0], incoming, [10., 10.]),
        [1., 1.]
    );
    assert_eq!(scaled(Some((40., -80., 8.)), 0.25), Some((10., -20., 2.)));
    assert_eq!(scaled(Some((40., -80., 8.)), 0.), None);
}

// Only scope the deformation calls for a single transferred axis. Keep the
// default threshold for all other contacts, including walls and ground.
thread_local! {
    static DEFORMATION: std::cell::Cell<(f32,f32)> = const { std::cell::Cell::new((1.,100.)) };
}

pub(super) struct Restore((f32, f32));
impl Drop for Restore {
    fn drop(&mut self) {
        DEFORMATION.set(self.0);
    }
}

pub(super) fn deformation(
    mode: super::CarImpact,
    weight: f32,
    peak: &mut f32,
    push: f32,
    reverse: f32,
) -> Option<Restore> {
    if matches!(
        mode,
        super::CarImpact::Decay(super::decay::Curve::Wear(_), _)
    ) {
        return Some(Restore(DEFORMATION.replace((weight, 100.))));
    }
    let super::CarImpact::Deform(rule) = mode else {
        return None;
    };
    let scale = match rule {
        Rule::Peak => peak_weight(peak, push, reverse),
        Rule::HalfRepeat => weight.midpoint(1.),
        Rule::Tune { repeat, .. } => weight + (1. - weight) * f32::from(repeat) / 100.,
        _ => weight,
    };
    let threshold = if let Rule::Tune { threshold, .. } = rule {
        f32::from(threshold)
    } else {
        100.
    };
    Some(Restore(DEFORMATION.replace((scale, threshold))))
}

pub(super) fn deforming_force(force: f32) -> f32 {
    force * DEFORMATION.get().0
}

/// Credit only the increase in the largest capped impulse during contact.
/// The separate wheel-pair and axis slots reset on loss of car contact.
fn peak_weight(peak: &mut f32, push: f32, reverse: f32) -> f32 {
    let strength = push.abs().max(reverse.abs());
    if strength <= *peak {
        return 0.;
    }
    let weight = (strength - *peak) / strength;
    *peak = strength;
    weight
}

#[test]
fn only_new_peaks_deform_the_same_axis_again() {
    let mut peak = 0.;
    assert_eq!(peak_weight(&mut peak, 0., 0.).to_bits(), 0_f32.to_bits());
    assert_eq!(
        peak_weight(&mut peak, 100., -150.).to_bits(),
        1_f32.to_bits()
    );
    assert_eq!(
        peak_weight(&mut peak, -130., 120.).to_bits(),
        0_f32.to_bits()
    );
    assert_eq!(
        peak_weight(&mut peak, -300., 240.).to_bits(),
        0.5_f32.to_bits()
    );
}

pub(super) fn threshold() -> f32 {
    DEFORMATION.get().1
}

#[test]
fn tuning_only_changes_deformation_inside_the_transfer() {
    let mode = super::CarImpact::Deform(Rule::Tune {
        push: 100,
        reverse: 100,
        threshold: 90,
        repeat: 50,
    });
    for (weight, expected) in [(0., 40_f32), (0.25, 50.), (1., 80.)] {
        let scope = deformation(mode, weight, &mut 0., 200., 120.).unwrap();
        assert_eq!(threshold().to_bits(), 90_f32.to_bits());
        assert_eq!(deforming_force(80.).to_bits(), expected.to_bits());
        drop(scope);
        assert_eq!(threshold().to_bits(), 100_f32.to_bits());
        assert_eq!(deforming_force(80.).to_bits(), 80_f32.to_bits());
    }
}
