use nfm_sim::{
    catalog::{CAR_NAMES, OBJECT_NAMES},
    model::Model,
};
#[test]
fn every_original_car_and_stage_object_decodes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let mut errors = Vec::new();
    for name in CAR_NAMES {
        let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
        if let Err(error) = Model::parse_car(&source) {
            errors.push(format!("{name}: {error}"));
        }
    }
    for name in OBJECT_NAMES {
        let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
        if let Err(error) = Model::parse_object(&source) {
            errors.push(format!("{name}: {error}"));
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn object_tracker_placement_matches_the_original_java_transform() {
    use nfm_sim::{legacy_physics::Tracker, stage::transformed_tracker};
    let sources = [
        Tracker {
            source_object: None,
            x: -123,
            y: -70,
            z: 456,
            radx: 140,
            rady: 80,
            radz: 500,
            xy: 15,
            zy: -30,
            skid: 2,
            damage: 3,
            notwall: true,
        },
        Tracker {
            source_object: None,
            x: 77,
            y: 40,
            z: -62,
            radx: 37,
            rady: 122,
            radz: 89,
            xy: -90,
            zy: 0,
            skid: 1,
            damage: 1,
            notwall: false,
        },
    ];
    for line in include_str!("fixtures/transform.csv").lines() {
        let numbers = line
            .split(',')
            .map(|n| n.parse::<i32>().unwrap())
            .collect::<Vec<_>>();
        let mut actual = Vec::new();
        for source in &sources {
            let t = transformed_tracker(source, [1234, 250, -5678], numbers[0]);
            actual.extend([
                t.x,
                t.y,
                t.z,
                t.radx,
                t.rady,
                t.radz,
                t.xy,
                t.zy,
                i32::from(t.skid),
                t.damage,
                i32::from(t.notwall),
            ]);
        }
        assert_eq!(actual, numbers[1..], "yaw {}", numbers[0]);
    }
}
