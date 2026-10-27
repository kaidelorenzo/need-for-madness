use nfm_sim::{
    car::{BUILTIN_SPECS, CarDefinition},
    input::Input,
    legacy_physics::{CarSpec, Geometry, TORNADO},
    model::{
        LightChannel, Model, ModelSemantics, PaintChannel, PolygonMaterial, RimStyle,
        SurfaceSemantics,
    },
    race::{Simulation, Track},
    rollback::SyncTest,
};
use std::sync::Arc;

const MODEL: &str = include_str!("../../../assets/models/2000tornados.rad");
const LEAFY_TREE: &str = include_str!("../../../assets/models/tree6.rad");

#[test]
fn leafy_tree_ground_shadow_does_not_inherit_its_leaf_material() {
    let model = Model::parse_object(LEAFY_TREE).unwrap();
    let shadow = model.polygons().last().unwrap();
    assert_eq!(shadow.color, [81, 138, 24]);
    assert_eq!(shadow.material, PolygonMaterial::GroundShadow);
}

#[test]
fn decoded_tornado_matches_the_previous_geometry() {
    let model = Model::parse_car(MODEL).unwrap();
    assert_eq!(
        model.geometry(),
        Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        }
    );
    assert!(!model.polygons().is_empty());
    assert!(model.max_radius() > 0);
}

#[test]
fn original_paint_directives_label_only_non_glass_channel_polygons() {
    let model = Model::parse_car(MODEL).unwrap();
    assert_eq!(
        model.paint_colors(),
        [Some([133, 186, 255]), Some([255, 150, 89])]
    );
    assert!(
        model
            .polygons()
            .iter()
            .any(|polygon| polygon.paint == PaintChannel::Primary)
    );
    assert!(
        model
            .polygons()
            .iter()
            .any(|polygon| polygon.paint == PaintChannel::Secondary)
    );
    assert!(
        model
            .polygons()
            .iter()
            .filter(|polygon| polygon.material == PolygonMaterial::Glass)
            .all(|polygon| polygon.paint == PaintChannel::Fixed)
    );
}

#[test]
fn original_rim_directive_is_retained_as_presentation_metadata() {
    let model = Model::parse_car(MODEL).unwrap();
    assert_eq!(
        model.rim_style(),
        RimStyle {
            color: [140, 140, 140],
            radius: 20,
            depth: 20,
        }
    );
}

#[test]
fn rad_surface_directives_are_retained_as_presentation_metadata() {
    let source = "shadow()\ndecorative()\nroad()\ngwgr(-16)\n<p>\nc(1,2,3)\ngr(-14)\nfs(-1)\nnoOutline\np(0,0,0)\np(10,0,0)\np(0,0,10)\nnotroad()\n</p>\n<p>\nc(4,5,6)\np(0,0,0)\np(0,10,0)\np(0,0,10)\n</p>\nw(-10,8,4,11,10,10)\nw(10,8,4,11,-10,10)\nw(-10,8,-4,0,10,10)\nw(10,8,-4,0,-10,10)";
    let model = Model::parse_car(source).unwrap();

    assert_eq!(
        model.semantics(),
        ModelSemantics {
            casts_shadow: true,
            decorative: true,
        }
    );
    assert_eq!(
        model.polygons()[0].surface,
        SurfaceSemantics {
            road: false,
            outline: false,
            legacy_shading: -14,
            legacy_facing: -1,
        }
    );
    assert_eq!(
        model.polygons()[1].surface,
        SurfaceSemantics {
            outline: true,
            ..SurfaceSemantics::default()
        }
    );
    assert!(
        model
            .wheels()
            .iter()
            .all(|wheel| wheel.legacy_shading == -16)
    );
}

#[test]
fn original_light_directives_retain_front_and_rear_semantics() {
    let model = Model::parse_car(MODEL).unwrap();
    assert_eq!(
        model
            .polygons()
            .iter()
            .filter(|polygon| polygon.light == LightChannel::Front)
            .count(),
        2
    );
    assert_eq!(
        model
            .polygons()
            .iter()
            .filter(|polygon| polygon.light == LightChannel::Rear)
            .count(),
        2
    );
}

#[test]
fn rad_scaling_preserves_the_original_wheel_and_body_conversion_order() {
    let source = "idiv(125)\niwid(150)\nScaleX(80)\nScaleY(120)\nScaleZ(50)\n<p>\nc(1,2,3)\np(-10,2,4)\np(10,2,4)\np(10,4,-4)\n</p>\nw(-10,8,4,11,10,10)\nw(10,8,4,11,-10,10)\nw(-10,8,-4,0,10,10)\nw(10,8,-4,0,-10,10)";
    let model = Model::parse_car(source).unwrap();
    assert_eq!(model.polygons()[0].vertices[0], [-15, 3, 2]);
    assert_eq!(model.polygons()[0].color, [1, 2, 3]);
    assert_eq!(
        model.geometry(),
        Geometry {
            keyx: [-10, 10, -10, 10],
            keyz: [2, 2, -2, -2],
            grat: 27,
        }
    );
}
#[test]
fn malformed_external_content_is_rejected_before_race_creation() {
    for bad in [
        MODEL.replacen("c(133,186,255)", "c(999,186,255)", 1),
        MODEL.replacen("rims(140,140,140,20,20)", "rims(999,140,140,20,20)", 1),
        MODEL.replacen("rims(140,140,140,20,20)", "rims(140,140,140,1001,20)", 1),
        MODEL.replacen("idiv(205)", "idiv(0)", 1),
        MODEL.replacen("p(-32,-10,55)", "p(999999,-10,55)", 1),
        MODEL.replace("w(32,9,-72,0,-13,10)", ""),
        format!("<p>\n{MODEL}"),
        format!("{MODEL}\nphysics(1,2,3)"),
        format!("{MODEL}\ntracks(-1)"),
        format!("{MODEL}\n<p>"),
    ] {
        assert!(Model::parse_car(&bad).is_err(), "accepted malformed model");
    }
    let error = Model::parse_car("<p>\np(1,2)\n").unwrap_err();
    assert_eq!(error.line, 2);
    assert!(
        CarDefinition::from_rad(
            MODEL,
            CarSpec {
                moment: f32::NAN,
                ..TORNADO
            }
        )
        .is_err()
    );
    assert!(
        CarDefinition::from_rad(
            MODEL,
            CarSpec {
                powerloss: 0,
                ..TORNADO
            }
        )
        .is_err()
    );
}
#[test]
fn mixed_car_race_preserves_definitions_through_rollback_without_mutating_assets() {
    let original = CarDefinition::tornado();
    let formula = Arc::new(CarDefinition::from_rad(MODEL, BUILTIN_SPECS[1]).unwrap());
    let cars = vec![original.clone(), formula];
    let mut reference = Simulation::with_cars(Track::default(), cars.clone()).unwrap();
    let mut peer = SyncTest::new(Simulation::with_cars(Track::default(), cars).unwrap()).unwrap();
    let initial_model = original.model().polygons().clone();
    let up = Input::from_bits(Input::UP).unwrap();
    for _ in 0..100 {
        reference.step([up, up]);
        peer.step([up, up]).unwrap();
    }
    assert_eq!(peer.snapshot(), reference.snapshot());
    assert!(peer.state.rollbacks > 0);
    assert_eq!(original.model().polygons(), &initial_model);
    assert_ne!(
        reference.snapshot().cars[0].physics.speed.to_bits(),
        reference.snapshot().cars[1].physics.speed.to_bits()
    );
    assert!(Simulation::with_cars(Track::default(), vec![]).is_err());
}

fn integer(value: &str) -> i32 {
    value.parse().unwrap()
}
fn float(value: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(value, 16).unwrap())
}
#[test]
fn all_builtin_handling_stats_match_independently_executed_java() {
    for (spec, line) in BUILTIN_SPECS
        .iter()
        .zip(include_str!("fixtures/car_stats.csv").lines())
    {
        let mut expected = spec_from_columns(line.split_once(',').unwrap().1);
        let slot: usize = line.split_once(',').unwrap().0.parse().unwrap();
        expected.minimum_grip = if slot == 8 { 5.0 } else { 1.0 };
        assert_eq!(*spec, expected);
    }
    assert_eq!(
        include_str!("fixtures/car_stats.csv").lines().count(),
        BUILTIN_SPECS.len()
    );
}

#[test]
fn decoded_model_matches_extracted_java_geometry_and_metadata() {
    let model = Model::parse_car(MODEL).unwrap();
    let mut lines = include_str!("fixtures/model.csv").lines();
    for polygon in model.polygons().iter() {
        let fields = lines.next().unwrap().split(',').collect::<Vec<_>>();
        assert_eq!(fields[0], "p");
        assert_eq!(
            polygon.color,
            std::array::from_fn(|k| fields[k + 1].parse::<u8>().unwrap())
        );
        assert_eq!(
            polygon.material,
            if fields[4] == "1" {
                PolygonMaterial::Glass
            } else {
                PolygonMaterial::Opaque
            }
        );
        let expected = fields[5..]
            .iter()
            .map(|n| n.parse::<i32>().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            polygon
                .vertices
                .iter()
                .flatten()
                .copied()
                .collect::<Vec<_>>(),
            expected
        );
    }
    let geometry = lines
        .next()
        .unwrap()
        .split(',')
        .skip(1)
        .map(|n| n.parse::<i32>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        geometry,
        model
            .geometry()
            .keyx
            .into_iter()
            .chain(model.geometry().keyz)
            .chain([model.geometry().grat, model.max_radius()])
            .collect::<Vec<_>>()
    );
    assert!(lines.next().is_none());
}

fn spec_from_columns(line: &str) -> CarSpec {
    let mut values = line.split(',');
    let mut next = || values.next().unwrap();
    let expected = CarSpec {
        swits: std::array::from_fn(|_| integer(next())),
        acelf: std::array::from_fn(|_| float(next())),
        handb: integer(next()),
        airs: float(next()),
        airc: integer(next()),
        turn: integer(next()),
        grip: float(next()),
        minimum_grip: 1.0,
        bounce: float(next()),
        flipy: integer(next()),
        powerloss: integer(next()),
        dammult: float(next()),
        clrad: integer(next()),
        msquash: integer(next()),
        maxmag: integer(next()),
        moment: float(next()),
        comprad: float(next()),
        push: integer(next()),
        revpush: integer(next()),
        lift: integer(next()),
        revlift: integer(next()),
    };
    assert!(values.next().is_none());
    expected
}

#[test]
fn custom_handling_matches_the_original_java_conversion() {
    for line in include_str!("fixtures/custom_car.csv").lines() {
        let columns = line.split(',').collect::<Vec<_>>();
        let source = format!(
            "{MODEL}\nstat({})\nphysics({})",
            columns[..5].join(","),
            columns[5..21].join(",")
        );
        let definition = CarDefinition::custom(&source).unwrap();
        let expected = spec_from_columns(&columns[25..].join(","));
        assert_eq!(definition.spec(), expected, "stats={:?}", &columns[..5]);
    }
}

#[test]
fn model_wide_outline_flags_suppress_existing_and_later_faces() {
    let source = include_str!("../../../assets/models/2000tornados.rad");
    for flag in ["stonecold", "newstone"] {
        for flagged in [format!("{flag}\n{source}"), format!("{source}\n{flag}")] {
            let model = nfm_sim::model::Model::parse_car(&flagged).unwrap();
            assert!(
                model
                    .polygons()
                    .iter()
                    .all(|polygon| !polygon.surface.outline)
            );
        }
    }
}
