//! Distinguish simultaneous real contacts from a history of independent hits.
use super::*;
mod fit;
use crate::legacy_physics::contact_trace::patch;

#[test]
#[ignore = "actual horizontal-contact ledger for a possible shared three-contact response"]
fn report_three_contact_rebound_scope() {
    let mut summary = String::from(
        "case,hz,first_tick,third_distinct_ms,fourth_distinct_ms,max_arriving_same_step,max_final_patch,max_patch_before_fourth,three_arrival_steps_before_fourth,three_patch_steps_before_fourth\n",
    );
    let mut events = String::from("case,hz,tick,wheel,tracker,x,y,z,incoming,outgoing,reflected\n");
    for (name, case) in selected() {
        for mode in [MODES[3], MODES[4]] {
            let mut sim = rotation::simulation_with_rotation(
                mode.hz,
                mode.fixes,
                mode.scaling,
                mode.rotation,
                case,
            );
            let mut seen = 0_u8;
            let mut first = None;
            let mut third = None;
            let mut fourth = None;
            let mut max_arriving = 0;
            let mut max_patch = 0;
            let mut max_before = 0;
            let mut arriving_three = 0;
            let mut patch_three = 0;
            for _ in 0..mode.frames() {
                let pass = patch::capture(|| advance(&mut sim, mode));
                let tick = sim.snapshot().frame;
                let mut arriving = 0_u8;
                for c in pass.contacts {
                    if c.reflected() {
                        first.get_or_insert(tick);
                        arriving |= 1 << c.wheel;
                    }
                    writeln!(
                        events,
                        "{name},{},{tick},{},{},{},{},{},{},{},{}",
                        mode.hz,
                        c.wheel,
                        c.tracker.map_or(String::new(), |v| v.to_string()),
                        c.point[0],
                        c.point[1],
                        c.point[2],
                        c.incoming,
                        c.outgoing,
                        c.reflected()
                    )
                    .unwrap();
                }
                let same_plane = pass
                    .final_planes
                    .iter()
                    .flatten()
                    .map(|plane| {
                        pass.final_planes
                            .iter()
                            .filter(|p| **p == Some(*plane))
                            .count()
                    })
                    .max()
                    .unwrap_or(0);
                if fourth.is_none() && (seen | arriving).count_ones() < 4 {
                    max_before = max_before.max(same_plane);
                    arriving_three += usize::from(arriving.count_ones() >= 3);
                    patch_three += usize::from(same_plane >= 3);
                }
                max_arriving = max_arriving.max(arriving.count_ones());
                max_patch = max_patch.max(same_plane);
                seen |= arriving;
                if seen.count_ones() >= 3 {
                    third.get_or_insert(tick);
                }
                if seen.count_ones() == 4 {
                    fourth.get_or_insert(tick);
                }
            }
            let first = first.unwrap();
            let elapsed = |tick: Option<u32>| {
                tick.map_or(String::new(), |t| {
                    (f64::from(t - first) * 1000.0 / mode.rate()).to_string()
                })
            };
            let row = format!(
                "{name},{},{first},{},{},{max_arriving},{max_patch},{max_before},{arriving_three},{patch_three}\n",
                mode.hz,
                elapsed(third),
                elapsed(fourth)
            );
            print!("THREE_CONTACT_SCOPE {row}");
            summary.push_str(&row);
        }
    }
    let dir = std::env::temp_dir();
    fs::write(dir.join("nfm-three-contact-scope.csv"), summary).unwrap();
    fs::write(dir.join("nfm-three-contact-events.csv"), events).unwrap();
}
