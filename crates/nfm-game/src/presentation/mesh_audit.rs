//! Mesh checks use authored coordinates, independently of GPU output.
use super::model_mesh::polygon_mesh;
use super::*;

fn projected_points(polygon: &nfm_sim::model::Polygon, axes: [usize; 2]) -> Vec<[f64; 2]> {
    polygon
        .vertices
        .iter()
        .map(|v| axes.map(|axis| f64::from(v[axis])))
        .collect()
}

fn cross([ax, ay]: [f64; 2], [bx, by]: [f64; 2], [cx, cy]: [f64; 2]) -> f64 {
    (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
}

fn signed_area(points: &[[f64; 2]]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum()
}

fn valid_coverage(polygon: &nfm_sim::model::Polygon, triangles: &[[usize; 3]]) -> bool {
    [[1, 2], [0, 2], [0, 1]].into_iter().any(|axes| {
        let points = projected_points(polygon, axes);
        let area = signed_area(&points);
        if area == 0.0 {
            return false;
        }
        let covered = triangles
            .iter()
            .map(|[a, b, c]| cross(points[*a], points[*b], points[*c]).abs())
            .sum::<f64>();
        triangles
            .iter()
            .all(|[a, b, c]| cross(points[*a], points[*b], points[*c]) * area > 0.0)
            && (covered - area.abs()).abs() < 0.001
    })
}

fn builtin_models() -> Vec<(&'static str, nfm_sim::model::Model)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let mut models = nfm_sim::catalog::OBJECT_NAMES
        .iter()
        .map(|name| {
            (
                *name,
                nfm_sim::model::Model::parse_object(
                    &std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap(),
                )
                .unwrap(),
            )
        })
        .collect::<Vec<_>>();
    for name in nfm_sim::catalog::CAR_NAMES {
        models.push((
            name,
            nfm_content::Catalog::embedded()
                .car(name)
                .unwrap()
                .model()
                .clone(),
        ));
    }
    models
}

#[test]
fn checkpoint_letter_triangles_preserve_the_authored_outline_and_winding() {
    let model = nfm_sim::model::Model::parse_object(include_str!(
        "../../../../assets/models/checkpoint.rad"
    ))
    .unwrap();
    for reverse in [false, true] {
        let mut polygon = model.polygons()[26].clone();
        if reverse {
            polygon.vertices.reverse();
        }
        assert!(
            polygon
                .vertices
                .iter()
                .all(|v| v[2] == polygon.vertices[0][2])
        );
        let points = projected_points(&polygon, [0, 1]);
        let area = signed_area(&points);
        let triangles = triangulate_polygon(&polygon);
        triangles.first().expect("the letter must remain visible");
        let mut covered = 0.0;
        for [a, b, c] in triangles {
            let triangle_area = cross(points[a], points[b], points[c]);
            assert!(
                triangle_area * area > 0.0,
                "checkpoint letter produced a reversed triangle"
            );
            covered += triangle_area.abs();
        }
        assert!(
            (covered - area.abs()).abs() < 0.001,
            "triangles overlap or extend outside the checkpoint letter"
        );
    }
}

#[test]
fn small_valid_faces_are_not_treated_as_degenerate() {
    let polygon = nfm_sim::model::Polygon {
        vertices: vec![[0, 0, 0], [1, 0, 0], [0, 0, 1]],
        color: [255; 3],
        material: nfm_sim::model::PolygonMaterial::Opaque,
        paint: nfm_sim::model::PaintChannel::Fixed,
        light: nfm_sim::model::LightChannel::None,
        surface: nfm_sim::model::SurfaceSemantics::default(),
    };
    assert!(polygon_normal(&polygon).is_some());
    assert_eq!(triangulate_polygon(&polygon).len(), 1);
    assert_eq!(polygon_mesh(&[polygon], None, None).count_vertices(), 3);
}

#[test]
fn complex_builtin_panels_remain_visible() {
    for (name, index) in [
        ("2000tornados", 20),
        ("2000tornados", 28),
        ("maxrevenge", 56),
        ("audir8", 27),
        ("masheen", 110),
        ("radicalone", 14),
    ] {
        let car = nfm_content::Catalog::embedded().car(name).unwrap();
        let polygon = &car.model().polygons()[index];
        let triangles = triangulate_polygon(polygon);
        triangles
            .first()
            .unwrap_or_else(|| panic!("{name} panel {index} disappeared"));
        assert!(
            valid_coverage(polygon, &triangles),
            "{name} panel {index} has invalid coverage"
        );
    }
}

#[test]
fn builtin_face_outlines_are_preserved_without_overlapping_triangles() {
    for (name, model) in builtin_models() {
        for (index, polygon) in model.polygons().iter().enumerate() {
            if polygon_normal(polygon).is_none() {
                continue;
            }
            let triangles = triangulate_polygon(polygon);
            triangles
                .first()
                .unwrap_or_else(|| panic!("{name} polygon {index} disappeared"));
            assert!(
                valid_coverage(polygon, &triangles),
                "{name} polygon {index} has overlapping or reversed triangles"
            );
        }
    }
}

#[test]
#[ignore = "bounded inventory of rejected or invalid authored outlines"]
fn report_authored_triangle_coverage() {
    let mut invalid = 0;
    let mut omitted = 0;
    for (name, model) in builtin_models() {
        for (index, polygon) in model.polygons().iter().enumerate() {
            if polygon_normal(polygon).is_none() {
                continue;
            }
            let triangles = triangulate_polygon(polygon);
            if triangles.is_empty() {
                omitted += 1;
                if omitted <= 12 {
                    println!(
                        "OMITTED model={name} polygon={index} vertices={}",
                        polygon.vertices.len()
                    );
                }
            } else if !valid_coverage(polygon, &triangles) {
                invalid += 1;
                if invalid <= 12 {
                    println!("INVALID model={name} polygon={index}");
                }
            }
        }
    }
    println!("TRIANGLE_SUMMARY invalid_coverage={invalid} omitted={omitted}");
}
