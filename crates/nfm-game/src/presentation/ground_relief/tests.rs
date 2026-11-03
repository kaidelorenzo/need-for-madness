use super::*;
use bevy::{
    asset::RenderAssetUsages,
    math::{DVec3, DVec4},
    mesh::{PrimitiveTopology, VertexAttributeValues},
};

fn quad(points: [[f32; 3]; 4], color: [f32; 4]) -> Mesh {
    let positions = vec![
        points[0], points[1], points[2], points[0], points[2], points[3],
    ];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 6])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![color; 6])
}
fn positions(mesh: &Mesh) -> &[[f32; 3]] {
    let Some(VertexAttributeValues::Float32x3(v)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        panic!("positions")
    };
    v
}
fn colors(mesh: &Mesh) -> &[[f32; 4]] {
    let Some(VertexAttributeValues::Float32x4(v)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else {
        panic!("colors")
    };
    v
}
#[expect(
    clippy::many_single_char_names,
    reason = "Conventional ray/triangle intersection notation"
)]
fn hit(origin: DVec3, direction: DVec3, p: [DVec3; 3]) -> Option<f64> {
    let e1 = p[1] - p[0];
    let e2 = p[2] - p[0];
    let cross = direction.cross(e2);
    let determinant = e1.dot(cross);
    if determinant.abs() < 1e-12 {
        return None;
    }
    let relative = origin - p[0];
    let u = relative.dot(cross) / determinant;
    let q = relative.cross(e1);
    let v = direction.dot(q) / determinant;
    let t = e2.dot(q) / determinant;
    (u >= -1e-7 && v >= -1e-7 && u + v <= 1.0 + 1e-7 && t > 0.0).then_some(t)
}

#[test]
#[expect(
    clippy::float_cmp,
    reason = "Colors identify source faces exactly in the ray oracle"
)]
#[expect(
    clippy::too_many_lines,
    reason = "Independent oracle covers intersecting surfaces from several cameras"
)]
fn split_painter_order_matches_nearest_geometry_for_crossing_surfaces() {
    let mut sources = vec![
        quad(
            [
                [-200.0, -2.0, -1.0],
                [200.0, -2.0, 1.0],
                [200.0, 2.0, 1.0],
                [-200.0, 2.0, -1.0],
            ],
            [1.0, 0.0, 0.0, 1.0],
        ),
        quad(
            [
                [-200.0, -2.0, 1.0],
                [200.0, -2.0, -1.0],
                [200.0, 2.0, -1.0],
                [-200.0, 2.0, 1.0],
            ],
            [0.0, 1.0, 0.0, 1.0],
        ),
    ];
    // Force spatial partitioning as well as face-plane splitting. The broad
    // crossing faces span these partitions, while distant faces miss test rays.
    sources.extend((0_u16..40).map(|i| {
        let x = 10.0 + f32::from(i) * 3.0;
        quad(
            [
                [x, -2.0, 0.0],
                [x + 1.0, -2.0, 0.0],
                [x + 1.0, 2.0, 0.0],
                [x, 2.0, 0.0],
            ],
            [0.0, 0.0, 1.0, 1.0],
        )
    }));
    let mut builder = Builder::default();
    for source in &sources {
        builder.push(source, Transform::default(), 0, false);
    }
    let prepared = builder.finish().unwrap();
    for (eye, orthographic) in [
        (DVec3::new(0.0, 0.0, 8.0), false),
        (DVec3::new(4.0, 2.0, 8.0), false),
        (DVec3::new(-4.0, -2.0, 8.0), false),
        (DVec3::new(0.0, 0.0, -8.0), false),
        (DVec3::new(0.0, 0.0, 8.0), true),
    ] {
        let mut order = Vec::new();
        prepared.tree.order(
            if orthographic {
                DVec4::new(0.0, 0.0, 1.0, 0.0)
            } else {
                eye.extend(1.0)
            },
            true,
            &mut order,
        );
        let mut comparisons = 0;
        for x in -7..=7 {
            for y in -7..=7 {
                let target = DVec3::new(f64::from(x) * 0.25, f64::from(y) * 0.25, 0.0);
                let origin = if orthographic {
                    target + DVec3::Z * 8.0
                } else {
                    eye
                };
                let direction = target - origin;
                let mut intersections = Vec::new();
                for source in &sources {
                    for (i, triangle) in positions(source).as_chunks::<3>().0.iter().enumerate() {
                        if let Some(distance) = hit(
                            origin,
                            direction,
                            std::array::from_fn(|v| Vec3::from_array(triangle[v]).as_dvec3()),
                        ) {
                            intersections.push((distance, colors(source)[i * 3]));
                        }
                    }
                }
                intersections.sort_by(|a, b| a.0.total_cmp(&b.0));
                let Some(expected) = intersections.first() else {
                    continue;
                };
                if intersections
                    .iter()
                    .any(|p| (p.0 - expected.0).abs() < 1e-5 && p.1 != expected.1)
                {
                    continue;
                }
                let mut painted = None;
                for triangle in order.as_chunks::<3>().0 {
                    if hit(
                        origin,
                        direction,
                        std::array::from_fn(|v| {
                            Vec3::from_array(positions(&prepared.mesh)[triangle[v] as usize])
                                .as_dvec3()
                        }),
                    )
                    .is_some()
                    {
                        painted = Some(colors(&prepared.mesh)[triangle[0] as usize]);
                    }
                }
                assert_eq!(
                    painted,
                    Some(expected.1),
                    "eye={eye:?} orthographic={orthographic} target={target:?}"
                );
                comparisons += 1;
            }
        }
        assert!(
            comparisons > 100,
            "oracle covers overlap, rather than merely empty pixels"
        );
    }
}

#[test]
#[expect(clippy::float_cmp, reason = "Colors identify source layers exactly")]
fn coplanar_source_layers_and_overview_visibility_have_stable_order() {
    let points = [
        [-1.0, 0.0, -1.0],
        [1.0, 0.0, -1.0],
        [1.0, 0.0, 1.0],
        [-1.0, 0.0, 1.0],
    ];
    let mut builder = Builder::default();
    builder.push(
        &quad(points, [0.0, 1.0, 0.0, 1.0]),
        Transform::default(),
        3,
        true,
    );
    builder.push(
        &quad(points, [1.0, 0.0, 0.0, 1.0]),
        Transform::default(),
        1,
        false,
    );
    let prepared = builder.finish().unwrap();
    for y in [-10.0, 10.0] {
        let mut order = Vec::new();
        prepared
            .tree
            .order(DVec4::new(0.0, y, 0.0, 1.0), true, &mut order);
        assert_eq!(
            colors(&prepared.mesh)[*order.last().unwrap() as usize],
            [0.0, 1.0, 0.0, 1.0]
        );
        order.clear();
        prepared
            .tree
            .order(DVec4::new(0.0, y, 0.0, 1.0), false, &mut order);
        assert_eq!(order.len(), 6);
        assert!(
            order
                .iter()
                .all(|i| colors(&prepared.mesh)[*i as usize] == [1.0, 0.0, 0.0, 1.0])
        );
    }
}

#[test]
fn source_relief_height_color_and_normals_survive_preparation() {
    for source in [
        include_str!("../../../../../assets/models/bumproad.rad"),
        include_str!("../../../../../assets/models/sideoff.rad"),
        include_str!("../../../../../assets/models/bsideoff.rad"),
    ] {
        let model = nfm_sim::model::Model::parse_object(source).unwrap();
        let original = crate::presentation::model_mesh::stage_polygon_mesh_selected(
            model.polygons(),
            None,
            [255; 3],
            None,
            |_| true,
        );
        let mut builder = Builder::default();
        builder.push(&original, Transform::default(), 1, false);
        let prepared = builder.finish().unwrap();
        let max = |mesh: &Mesh| {
            positions(mesh)
                .iter()
                .map(|p| p[1])
                .fold(f32::NEG_INFINITY, f32::max)
        };
        assert_eq!(max(&original), max(&prepared.mesh));
        assert!(
            max(&prepared.mesh) > 0.5,
            "full source relief exceeds the former 5 cm cap"
        );
        assert!(
            colors(&prepared.mesh)
                .iter()
                .all(|color| colors(&original).contains(color))
        );
        let Some(VertexAttributeValues::Float32x3(normals)) =
            prepared.mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("normals")
        };
        let Some(VertexAttributeValues::Float32x3(original_normals)) =
            original.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("source normals")
        };
        assert!(
            normals
                .iter()
                .all(|normal| original_normals.contains(normal))
        );
    }
}

#[test]
fn camera_and_overview_changes_update_indices_without_rebuilding_geometry() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
        .init_asset::<Mesh>();
    install(&mut app);
    let overview = app.world_mut().spawn(Visibility::Inherited).id();
    let camera = app
        .world_mut()
        .spawn((Camera3d::default(), Transform::from_xyz(0.0, 2.0, 8.0)))
        .id();
    let source = quad(
        [
            [-1.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [-1.0, 1.0, 0.0],
        ],
        [1.0; 4],
    );
    let mut builder = Builder::default();
    builder.push(&source, Transform::default(), 0, false);
    builder.push(&source, Transform::from_xyz(0.0, 0.0, -2.0), 0, true);
    let entity = app
        .world_mut()
        .spawn((
            Pending {
                prepared: builder.finish(),
                overview_root: overview,
            },
            Transform::default(),
            Visibility::Inherited,
        ))
        .id();
    app.update();
    let mesh = app.world().get::<Ordered>(entity).unwrap().mesh.clone();
    let original = app
        .world()
        .resource::<Assets<Mesh>>()
        .get(&mesh)
        .unwrap()
        .clone();
    let indices = |app: &App| match app
        .world()
        .resource::<Assets<Mesh>>()
        .get(&mesh)
        .unwrap()
        .indices()
        .unwrap()
    {
        Indices::U32(v) => v.clone(),
        Indices::U16(_) => unreachable!(),
    };
    let first = indices(&app);
    assert_eq!(first.len(), 12);
    *app.world_mut().get_mut::<Transform>(camera).unwrap() = Transform::from_xyz(0.0, 2.0, -8.0);
    app.update();
    assert_ne!(
        first,
        indices(&app),
        "crossing the planes changes back-to-front order"
    );
    *app.world_mut().get_mut::<Visibility>(overview).unwrap() = Visibility::Hidden;
    app.update();
    assert_eq!(
        indices(&app).len(),
        6,
        "overview hides only decorative artwork"
    );
    *app.world_mut().get_mut::<Visibility>(overview).unwrap() = Visibility::Inherited;
    *app.world_mut().get_mut::<Transform>(camera).unwrap() = Transform::from_xyz(0.0, 2.0, 8.0);
    app.update();
    assert_eq!(indices(&app), first);
    assert_eq!(
        positions(app.world().resource::<Assets<Mesh>>().get(&mesh).unwrap()),
        positions(&original)
    );
    assert_eq!(
        app.world().resource::<Assets<Mesh>>().len(),
        1,
        "all transitions reuse the mesh"
    );
    // Flush creation/reorder events. A stationary camera must not upload the mesh again.
    app.update();
    app.world_mut()
        .resource_mut::<Messages<bevy::asset::AssetEvent<Mesh>>>()
        .clear();
    app.update();
    assert!(
        app.world()
            .resource::<Messages<bevy::asset::AssetEvent<Mesh>>>()
            .is_empty()
    );
}
