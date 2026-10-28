//! Compact summaries of the descriptive landing report.
use std::{collections::BTreeMap, fmt::Write, path::Path};

#[derive(Default)]
struct Counts {
    total: usize,
    cycles: usize,
    alarms: usize,
    penetration: usize,
    recovery: usize,
    incomplete: usize,
    nonfinite: usize,
}

pub fn write(path: &Path) {
    let source = std::fs::read_to_string(path).unwrap();
    let mut lines = source.lines();
    let header: Vec<_> = lines.next().unwrap().split('\t').collect();
    let column = |name| header.iter().position(|&value| value == name).unwrap();
    let mut groups = BTreeMap::<Vec<&str>, Counts>::new();
    for line in lines {
        let row: Vec<_> = line.split('\t').collect();
        assert_eq!(row.len(), header.len());
        let get = |name| row[column(name)];
        let counts = groups
            .entry(vec![get("family"), get("surface"), get("mode"), get("hz")])
            .or_default();
        counts.total += 1;
        counts.cycles += usize::from(get("returned") == "1");
        counts.alarms += usize::from(!get("motion_alarm").is_empty());
        counts.penetration += usize::from(get("penetration_cm").parse::<f64>().unwrap() > 0.1);
        counts.recovery += usize::from(!get("recovery_step").is_empty());
        counts.incomplete += usize::from(matches!(
            get("scenario_status"),
            "no_launch" | "no_landing" | "no_contact"
        ));
        counts.nonfinite += usize::from(get("finite") != "1");
    }
    let mut report = String::from(
        "# Landing comparison matrix\n\nDescriptive observations, not cross-rate acceptance budgets. Java uses original movement and stunt/recovery bookkeeping with deformation panels omitted; runtime cases use full car models. Rough ground uses seed 0 only. Authored ramps have no independent Java reference here. Motion alarms are evaluated only for Rust. Penetration counts include only points inside collision envelopes; they do not detect every possible tunneling case. Completed cycles end at first recontact after rebound; rotation/clearance otherwise cover the remaining observation window.\n\n| Family | Surface | Mode | Hz | Cases | Completed cycles | Motion alarms | Penetration > 0.1 cm | Stable recovery | No contact/launch/landing | Nonfinite |\n|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for (key, count) in groups {
        let alarms = if key[2] == "Java" {
            "n/a".into()
        } else {
            count.alarms.to_string()
        };
        writeln!(
            report,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            key[0],
            key[1],
            key[2],
            key[3],
            count.total,
            count.cycles,
            alarms,
            count.penetration,
            count.recovery,
            count.incomplete,
            count.nonfinite
        )
        .unwrap();
    }
    std::fs::write(path.with_extension("md"), report).unwrap();
}
