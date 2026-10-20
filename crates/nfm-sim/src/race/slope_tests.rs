//! Isolated experimental contact model; production physics remains unchanged.
//! Prescribed geometry separates velocity response from grip and chassis rotation.
use crate::{
    input::Input,
    legacy_physics::{
        self, Body, Geometry, Integration, PhysicsRandom, Step, TORNADO, VehicleDynamics,
    },
};

struct SplitContact;
impl SplitContact {
    /// Extend the slope's coupled penetration/gravity response in authored time.
    /// Existing geometric compression acts as a load; only newly accumulated
    /// penetration estimates incoming normal motion. Treating both as motion
    /// divides the existing compression by the smaller timestep repeatedly.
    ///
    /// For fixed geometry, Java gives `v_next = r*(v + 7*c) - c*p0/D`,
    /// where c is the vertical component of the plane normal and r = 1-c/D.
    /// Integrate that affine recurrence over elapsed time, with the existing
    /// increment-before-position gravity convention. Contact cannot attract
    /// a separating wheel, so the resulting correction is unilateral.
    /// <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1187>
    #[allow(clippy::cast_possible_truncation)] // Solver velocities are binary32.
    fn correction(
        h: f32,
        penetration: f32,
        previous_penetration: f32,
        normal_y: f32,
        divisor: f32,
    ) -> f32 {
        if h.to_bits() == 1.0_f32.to_bits() {
            return penetration / divisor;
        }
        let h = f64::from(h);
        let c = f64::from(normal_y);
        if c == 0.0 {
            let existing = f64::from(previous_penetration.max(0.0));
            return ((f64::from(penetration) - existing + existing * h) / f64::from(divisor))
                .max(0.0) as f32;
        }
        let a = c / f64::from(divisor);
        let removed = -libm::expm1(h * libm::log1p(-a));
        let existing = f64::from(previous_penetration.max(0.0));
        let motion = f64::from(penetration) - existing;
        let gravity = 7.0 * (removed * (h.midpoint(1.0) + (1.0 - a) / a) - h);
        ((removed / c * (motion / h + existing) - gravity).max(0.0)) as f32
    }
}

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
        polygons: vec![].into(),
        max_radius: 220,
    }
}

// A constrained fixture: reset geometry and support bookkeeping between steps
// to isolate slope velocity response from chassis reconstruction and drive grip.
fn constrained_slope_velocity(
    angle: i32,
    incoming: f32,
    compression: f32,
    subdivisions: u32,
) -> f32 {
    let cosine = legacy_physics::cos(angle as f32);
    let sine = legacy_physics::sin(angle as f32);
    let tracker = legacy_physics::Tracker {
        x: 0,
        y: -200,
        z: 8_000,
        radx: 1_000,
        rady: 2_000,
        radz: 1_500,
        xy: 0,
        zy: -angle,
        skid: 0,
        damage: 0,
        notwall: false,
    };
    let mut body = body();
    let mut physics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    physics.scz = [100.0 * cosine; 4];
    physics.scy = [-100.0 * sine + incoming / cosine; 4];
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    for _ in 0..subdivisions {
        body.x = 0.0;
        body.y = -200.0 + (compression - body.geometry.grat as f32) / cosine;
        body.z = 8_000.0;
        body.xz = 0.0;
        physics.pzy = angle as f32;
        physics.pxy = 0.0;
        physics.mtouch = false;
        physics.wtouch = false;
        let step = Step {
            scale: 1.0 / subdivisions as f32,
        };
        let before_velocity = physics.scy;
        legacy_physics::advance_motion(
            &mut physics,
            &mut body,
            Input::NEUTRAL,
            TORNADO,
            std::slice::from_ref(&tracker),
            &[],
            &mut random,
            &mut legacy_physics::MotionStep::new(step, &mut integration),
        );
        if subdivisions > 1 {
            let divisor = (1.0 + (50 - angle) as f32 / 30.0).max(1.0);
            for (velocity, before) in physics.scy.iter_mut().zip(before_velocity) {
                let original_impulse = before + 7.0 * step.scale - *velocity;
                // Geometry is prescribed in this fixture. Replacing only the
                // measured contact impulse isolates the proposed constitutive
                // law; it does not switch the production solver or mock contact.
                let converted = SplitContact::correction(
                    step.scale,
                    original_impulse * divisor,
                    compression,
                    cosine,
                    divisor,
                );
                *velocity += original_impulse - converted;
            }
        }
    }
    physics.scy.iter().sum::<f32>() / 4.0 * cosine + physics.scz.iter().sum::<f32>() / 4.0 * sine
}

#[test]
fn experimental_contact_law_matches_the_source_with_prescribed_geometry() {
    // Prescribed geometry deliberately removes rotation, grip and reconstruction
    // feedback. Qualify the contact law separately before testing their coupling.
    for angle in [10, 15, 30, 45, 60, 75] {
        for incoming in [5.0, 20.0, 80.0] {
            for compression in [0.0, 2.0, 10.0] {
                let source = constrained_slope_velocity(angle, incoming, compression, 1);
                for subdivisions in [2, 3, 6, 12] {
                    let actual =
                        constrained_slope_velocity(angle, incoming, compression, subdivisions);
                    assert!(
                        (actual - source).abs() < 0.002,
                        "{angle} degrees, incoming {incoming}, compression {compression}, {subdivisions} parts: {actual} != {source}"
                    );
                }
            }
        }
    }
}

#[test]
fn slope_velocity_response_never_attracts_separating_wheels() {
    for hz in [30, 60, 120, 240] {
        let h = Step::at(hz).scale;
        for angle in [10, 30, 45, 75] {
            let normal_y = legacy_physics::cos(angle as f32);
            let divisor = (1.0 + (50 - angle) as f32 / 30.0).max(1.0);
            for compression in [0.0, 1.0, 10.0, 100.0] {
                // Remaining penetration is smaller than previous compression:
                // the wheel is separating, rather than adding penetration.
                let correction = SplitContact::correction(h, 0.1, compression, normal_y, divisor);
                assert!(correction >= 0.0 && correction.is_finite());
            }
        }
    }
}

#[test]
fn experimental_contact_law_has_a_finite_vertical_plane_limit() {
    for hz in [30, 120, 240] {
        let h = Step::at(hz).scale;
        for c in [0.0, 0.000_001] {
            let correction = SplitContact::correction(h, 1.0, 0.5, c, 1.0);
            let limit = 0.5 + 0.5 * h;
            assert!((correction - limit).abs() < 0.000_01);
        }
    }
}
