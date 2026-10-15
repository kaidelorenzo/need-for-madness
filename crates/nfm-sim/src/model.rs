//! Decode original RAD car geometry before race creation, without I/O or Bevy assets.
// Binary32 scale operations and truncation follow ContO.java/Wheels.java.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
use crate::physics::Geometry;
use std::{fmt, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Polygon {
    pub vertices: Vec<[i32; 3]>,
    pub color: [u8; 3],
    pub glass: bool,
}
#[derive(Clone, Debug)]
pub struct CarModel {
    polygons: Arc<[Polygon]>,
    geometry: Geometry,
    max_radius: i32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError {
    pub line: usize,
    pub message: &'static str,
}
impl ModelError {
    pub(crate) fn new(line: usize, message: &'static str) -> Self {
        Self { line, message }
    }
}
impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RAD line {}: {}", self.line, self.message)
    }
}
impl std::error::Error for ModelError {}
struct Decoder {
    polygons: Vec<Polygon>,
    current: Option<Polygon>,
    geometry: Geometry,
    wheels: usize,
    scale: f32,
    width: f32,
    axes: [f32; 3],
    color: [u8; 3],
    glass: bool,
}
impl CarModel {
    /// Supported simulation subset: polygons, colors, glass, four wheel anchors,
    /// div/idiv/iwid and ScaleX/Y/Z. Rendering-only directives are ignored.
    /// Collision trackers and custom handling blocks are rejected, not silently lost.
    /// # Errors
    /// Rejects malformed recognized commands, incomplete geometry, unsupported
    /// simulation blocks, excessive coordinates, and oversized model content.
    pub fn parse(source: &str) -> Result<Self, ModelError> {
        if source.len() > 1_048_576 {
            return Err(ModelError::new(0, "model exceeds 1 MiB"));
        }
        let mut decoder = Decoder {
            polygons: Vec::new(),
            current: None,
            geometry: Geometry {
                keyx: [0; 4],
                keyz: [0; 4],
                grat: 0,
            },
            wheels: 0,
            scale: 1.0,
            width: 1.0,
            axes: [1.0; 3],
            color: [0; 3],
            glass: false,
        };
        for (index, line) in source.lines().enumerate() {
            decoder.line(line.trim(), index + 1)?;
        }
        if decoder.current.is_some() || decoder.polygons.is_empty() || decoder.wheels != 4 {
            return Err(ModelError::new(
                source.lines().count(),
                "expected closed polygons and exactly four wheels",
            ));
        }
        let max_radius = max_radius(&decoder.polygons);
        Ok(Self {
            polygons: decoder.polygons.into(),
            geometry: decoder.geometry,
            max_radius,
        })
    }
    #[must_use]
    pub fn polygons(&self) -> &Arc<[Polygon]> {
        &self.polygons
    }
    #[must_use]
    pub fn geometry(&self) -> Geometry {
        self.geometry
    }
    #[must_use]
    pub fn max_radius(&self) -> i32 {
        self.max_radius
    }
}
impl Decoder {
    fn line(&mut self, line: &str, number: usize) -> Result<(), ModelError> {
        let error = |message| ModelError::new(number, message);
        if line.is_empty() || line.starts_with("//") {
            return Ok(());
        }
        if line == "<p>" {
            if self.current.is_some() || self.polygons.len() >= 210 {
                return Err(error("nested or excessive polygons"));
            }
            self.current = Some(Polygon {
                vertices: Vec::new(),
                color: self.color,
                glass: self.glass,
            });
        } else if line == "</p>" {
            let polygon = self
                .current
                .take()
                .ok_or_else(|| error("unmatched polygon end"))?;
            if polygon.vertices.len() < 3 {
                return Err(error("polygon needs at least three vertices"));
            }
            self.polygons.push(polygon);
        } else if line == "glass" || line == "glass()" {
            self.glass = true;
            self.current
                .as_mut()
                .ok_or_else(|| error("glass outside polygon"))?
                .glass = true;
        } else if line == "<track>" || line.starts_with("tracks(") || line == "<physics>" {
            return Err(error(
                "simulation block is not supported by the car model decoder",
            ));
        } else if let Some((key, _)) = line.split_once('(') {
            match key {
                "idiv" | "div" | "iwid" | "ScaleX" | "ScaleY" | "ScaleZ" => {
                    let [value] = values(line, number)?;
                    let scale = value as f32 / if key == "div" { 10.0 } else { 100.0 };
                    if scale <= 0.0 || scale > 100.0 {
                        return Err(error("scale must be positive and at most 100"));
                    }
                    match key {
                        "div" | "idiv" => self.scale = scale,
                        "iwid" => self.width = scale,
                        "ScaleX" => self.axes[0] = scale,
                        "ScaleY" => self.axes[1] = scale,
                        _ => self.axes[2] = scale,
                    }
                }
                "p" => {
                    let vertex: [i32; 3] = values(line, number)?;
                    let vertex = [
                        coordinate(
                            vertex[0] as f32 * self.scale * self.width * self.axes[0],
                            number,
                        )?,
                        coordinate(vertex[1] as f32 * self.scale * self.axes[1], number)?,
                        coordinate(vertex[2] as f32 * self.scale * self.axes[2], number)?,
                    ];
                    let polygon = self
                        .current
                        .as_mut()
                        .ok_or_else(|| error("vertex outside polygon"))?;
                    if polygon.vertices.len() >= 100 {
                        return Err(error("polygon exceeds 100 vertices"));
                    }
                    polygon.vertices.push(vertex);
                }
                "c" => {
                    let color: [i32; 3] = values(line, number)?;
                    let color = color.map(u8::try_from);
                    let [Ok(r), Ok(g), Ok(b)] = color else {
                        return Err(error("color must be 0..255"));
                    };
                    let polygon = self
                        .current
                        .as_mut()
                        .ok_or_else(|| error("color outside polygon"))?;
                    polygon.color = [r, g, b];
                    polygon.glass = false;
                    self.color = [r, g, b];
                    self.glass = false;
                }
                "stat" | "physics" => {
                    return Err(error("custom handling blocks need a separate decoder"));
                }
                "w" => self.wheel(values(line, number)?, number)?,
                "fs" | "gr" | "rims" | "gwgr" | "shadow" | "1stColor" | "2ndColor" | "disp"
                | "disline" | "grounded" => {} // Presentation-only metadata in this subset.
                _ => return Err(error("unsupported RAD command")),
            }
        }
        Ok(())
    }
    fn wheel(&mut self, values: [i32; 6], line: usize) -> Result<(), ModelError> {
        if self.wheels == 4 || self.current.is_some() || values[5] <= 0 {
            return Err(ModelError::new(line, "invalid wheel placement or size"));
        }
        self.geometry.keyx[self.wheels] =
            coordinate(values[0] as f32 * self.scale * self.axes[0], line)?;
        self.geometry.keyz[self.wheels] =
            coordinate(values[2] as f32 * self.scale * self.axes[2], line)?;
        let y = coordinate(values[1] as f32 * self.scale * self.axes[1], line)?;
        let height = coordinate(values[5] as f32 * self.scale, line)?;
        // Wheels.make uses the last wheel's ground value, not max(y + radius).
        self.geometry.grat = coordinate(y as f32 + 13.0 * (height as f32 / 10.0), line)?;
        self.wheels += 1;
        Ok(())
    }
}
fn coordinate(value: f32, line: usize) -> Result<i32, ModelError> {
    // Keep integer radius-square sums inside i32, including malformed external models.
    if !value.is_finite() || value.abs() > 10_000.0 {
        return Err(ModelError::new(line, "coordinate exceeds supported range"));
    }
    Ok(value as i32)
}
fn values<const N: usize>(line: &str, number: usize) -> Result<[i32; N], ModelError> {
    let error = || ModelError::new(number, "invalid numeric command or argument count");
    let (_, tail) = line.split_once('(').ok_or_else(error)?;
    let (arguments, _) = tail.split_once(')').ok_or_else(error)?;
    let mut result = [0; N];
    let mut fields = arguments.split(',');
    for value in &mut result {
        let number = fields
            .next()
            .ok_or_else(error)?
            .trim()
            .parse::<f32>()
            .map_err(|_| error())?;
        if !number.is_finite() {
            return Err(error());
        }
        *value = number as i32;
    }
    if fields.next().is_some() {
        return Err(error());
    }
    Ok(result)
}
fn max_radius(polygons: &[Polygon]) -> i32 {
    polygons
        .iter()
        .flat_map(|p| &p.vertices)
        .map(|v| libm::sqrt(f64::from(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])) as i32)
        .max()
        .unwrap_or(0)
}
