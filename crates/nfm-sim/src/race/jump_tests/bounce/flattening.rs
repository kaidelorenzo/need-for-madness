//! Observe touchdown flattening separately from eventual settling on the floor.
use super::*;
use crate::legacy_physics::contact_trace;
use std::fmt::Write;

#[derive(Default)]
struct Landed {
    first: Option<[f32; 2]>,
    all_up: Option<[f32; 2]>,
    departure: Option<[f32; 2]>,
    apex: [f32; 2],
    height: f64,
    fits: usize,
    snap: [f32; 2],
    seen: [bool; 4],
    departed: bool,
}
impl Landed {
    fn observe(&mut self, sample: Sample) -> bool {
        if self.first.is_none() && sample.contact {
            self.first = Some(sample.physical);
        }
        if self.first.is_none() {
            return false;
        }
        if self.departed && sample.contact {
            return true;
        }
        for (seen, velocity) in self.seen.iter_mut().zip(sample.velocity) {
            *seen |= velocity < 0.0;
        }
        if self.all_up.is_none() && self.seen.into_iter().all(|v| v) {
            self.all_up = Some(sample.physical);
        }
        if self.all_up.is_some() && !sample.contact && !self.departed {
            self.departure = Some(sample.physical);
            self.departed = true;
        }
        if sample.clearance > self.height {
            self.height = sample.clearance;
            self.apex = sample.physical;
        }
        false
    }
    fn print(&self, case: &str, mode: &str) {
        println!(
            "FLATTEN case={case} mode={mode} first={:?} all_up={:?} departure={:?} apex={:?} height_cm={:.2} support_fits={} snap={:?}",
            self.first, self.all_up, self.departure, self.apex, self.height, self.fits, self.snap
        );
    }
}

#[test]
#[ignore = "touchdown flattening investigation; descriptive Java/rate comparison and phase CSVs"]
fn report_touchdown_flattening() {
    for (name, roll, pitch, csv) in [
        (
            "side",
            90.0,
            0.0,
            include_str!("../../../../tests/fixtures/drop_side.csv"),
        ),
        (
            "combined",
            40.0,
            20.0,
            include_str!("../../../../tests/fixtures/drop_combined.csv"),
        ),
        (
            "pitch60",
            0.0,
            60.0,
            include_str!("../../../../tests/fixtures/drop_pitch60.csv"),
        ),
    ] {
        let mut java = Landed::default();
        for sample in java_samples(csv) {
            if java.observe(sample) {
                break;
            }
        }
        java.print(name, "Java");
        let base = contacts::definition();
        let initial = before_contact(&base, roll, pitch);
        for (mode, hz, experimental, fixes) in [
            ("current21", 21, true, true),
            ("current120", 120, true, true),
            ("extension120", 120, true, false),
            ("ordinary120", 120, false, false),
        ] {
            let definition = base
                .clone()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(experimental)
                .with_java_bug_fixes(fixes);
            let mut sim = Simulation::from_definition(&definition);
            sim.restore(&initial);
            let mut landed = Landed::default();
            let mut report = String::from(contact_trace::HEADER);
            report.push('\n');
            for tick in 0..hz * 3 {
                let mut phases = Vec::new();
                let alignment = contact_trace::capture_alignment(|| {
                    phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                });
                let after = sample(&sim.snapshot().cars[0], definition.cars()[0].spec().flipy);
                if landed.first.is_some() || after.contact {
                    landed.fits += alignment.iter().filter(|a| a.support_fit).count();
                    if let (Some(before), Some(after)) = (
                        phases.iter().find(|p| p.stage == "compressed"),
                        phases.iter().find(|p| p.stage == "reconstructed"),
                    ) {
                        for axis in 0..2 {
                            landed.snap[axis] += delta(before.pose[axis], after.pose[axis]);
                        }
                    }
                }
                for phase in phases {
                    writeln!(report, "{}", phase.row(usize::try_from(tick).unwrap())).unwrap();
                }
                if landed.observe(after) {
                    break;
                }
            }
            let path = std::env::temp_dir().join(format!("nfm-flatten-{name}-{mode}.csv"));
            std::fs::write(path, report).unwrap();
            landed.print(name, mode);
        }
    }
}
