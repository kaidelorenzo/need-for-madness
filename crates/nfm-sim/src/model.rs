//! Original car geometry, decoded once at race creation. No asset I/O during ticks.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Polygon {
    pub vertices: Vec<[i32; 3]>,
    pub color: [u8; 3],
    pub glass: bool,
}
/// Decode the compile-time car model.
///
/// # Panics
/// Panics if the checked-in model is malformed.
#[must_use]
pub fn tornado() -> Vec<Polygon> {
    let source = include_str!("../../../assets/cars/2000tornados.rad");
    let mut polygons = Vec::new();
    let mut current = None;
    let mut scale = 1.0_f32;
    for line in source.lines().map(str::trim) {
        if let Some(values) = values(line, "idiv") {
            scale = values[0] as f32 / 100.0;
        }
        if line == "<p>" {
            current = Some(Polygon {
                vertices: Vec::new(),
                color: [120; 3],
                glass: false,
            });
        }
        if let Some(polygon) = &mut current {
            if let Some(v) = values(line, "c") {
                polygon.color =
                    std::array::from_fn(|k| u8::try_from(v[k]).expect("embedded color"));
            }
            if line == "glass" {
                polygon.glass = true;
            }
            if let Some(v) = values(line, "p") {
                polygon
                    .vertices
                    .push(std::array::from_fn(|k| (v[k] as f32 * scale) as i32));
            }
        }
        if line == "</p>" {
            polygons.push(current.take().expect("embedded polygon"));
        }
    }
    polygons
}
fn values(line: &str, key: &str) -> Option<Vec<i32>> {
    let suffix = line.strip_prefix(key)?.strip_prefix('(')?;
    let (values, _) = suffix.split_once(')')?;
    Some(
        values
            .split(',')
            .map(|n| n.trim().parse().expect("validated embedded RAD numbers"))
            .collect(),
    )
}

#[must_use]
pub fn max_radius(polygons: &[Polygon]) -> i32 {
    polygons
        .iter()
        .flat_map(|p| &p.vertices)
        .map(|v| libm::sqrt(f64::from(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])) as i32)
        .max()
        .unwrap_or(0)
}
