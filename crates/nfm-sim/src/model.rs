//! Decode original RAD car and stage-object geometry before race creation, without I/O.
//!
//! Pinned Java reference:
//! - [ContO RAD constructor](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L92).
//! - [Wheels.make](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Wheels.java#L38).
// Binary32 scale operations and truncation follow ContO.java/Wheels.java.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
use crate::legacy_physics::{Geometry, Tracker};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum PaintChannel {
    #[default]
    Fixed,
    Primary,
    Secondary,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum LightChannel {
    #[default]
    None,
    Front,
    Rear,
}

/// Mutually exclusive material treatment authored by a RAD polygon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum PolygonMaterial {
    #[default]
    Opaque,
    Glass,
    /// Ground-colored shadow footprint resolved against the active stage.
    GroundShadow,
}

/// Authored surface intent retained from RAD without carrying the original
/// camera-dependent painter algorithm into simulation or presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceSemantics {
    /// The polygon belongs to a driveable road surface. In the Java renderer
    /// this primarily selected an outline treatment.
    pub road: bool,
    /// The Java renderer drew a polygon edge unless this was disabled.
    pub outline: bool,
    /// Original `gr` classification used by painter shading and distance tests.
    pub legacy_shading: i32,
    /// Original `fs` face-order hint used by painter orientation tests.
    pub legacy_facing: i32,
}
impl Default for SurfaceSemantics {
    fn default() -> Self {
        Self {
            road: false,
            outline: true,
            legacy_shading: 0,
            legacy_facing: 0,
        }
    }
}

/// Model-wide presentation classification from the original RAD file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelSemantics {
    pub casts_shadow: bool,
    pub decorative: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Polygon {
    pub vertices: Vec<[i32; 3]>,
    pub color: [u8; 3],
    pub material: PolygonMaterial,
    pub paint: PaintChannel,
    pub light: LightChannel,
    pub surface: SurfaceSemantics,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wheel {
    pub center: [i32; 3],
    pub width: i32,
    pub height: i32,
    pub steering: bool,
    /// Original `gwgr` painter-shading hint for generated wheel polygons.
    pub legacy_shading: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RimStyle {
    pub color: [u8; 3],
    pub radius: i32,
    pub depth: i32,
}
impl Default for RimStyle {
    fn default() -> Self {
        Self {
            color: [120; 3],
            radius: 20,
            depth: 30,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Model {
    polygons: Arc<[Polygon]>,
    geometry: Geometry,
    max_radius: i32,
    wheels: Arc<[Wheel]>,
    trackers: Arc<[Tracker]>,
    paint_colors: [Option<[u8; 3]>; 2],
    rim_style: RimStyle,
    semantics: ModelSemantics,
}
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("content line {line}: {message}")]
pub struct ModelError {
    pub line: usize,
    pub message: &'static str,
}
impl ModelError {
    pub(crate) fn new(line: usize, message: &'static str) -> Self {
        Self { line, message }
    }
}
struct Decoder {
    polygons: Vec<Polygon>,
    current: Option<Polygon>,
    geometry: Geometry,
    wheels: usize,
    scale: f32,
    width: f32,
    axes: [f32; 3],
    color: [u8; 3],
    material: PolygonMaterial,
    wheel_models: Vec<Wheel>,
    trackers: Vec<Tracker>,
    tracker: Option<Tracker>,
    track_count: Option<usize>,
    skipping_track: bool,
    paint_colors: [Option<[u8; 3]>; 2],
    rim_style: RimStyle,
    semantics: ModelSemantics,
    road: bool,
    wheel_shading: i32,
    no_outlines: bool,
}
impl Model {
    pub(crate) fn generated(polygons: Vec<Polygon>) -> Self {
        let max_radius = max_radius(&polygons);
        Self {
            polygons: polygons.into(),
            geometry: Geometry {
                keyx: [0; 4],
                keyz: [0; 4],
                grat: 0,
            },
            max_radius,
            wheels: Arc::from([]),
            trackers: Arc::from([]),
            paint_colors: [None; 2],
            rim_style: RimStyle::default(),
            semantics: ModelSemantics::default(),
        }
    }

    /// Decode body polygons, semantic paint and material metadata, inherited
    /// color/material state, scale directives, collision trackers, and four wheel
    /// placements. Custom handling is decoded separately by `CarDefinition`;
    /// dynamic rendering stays outside simulation.
    /// # Errors
    /// Rejects malformed recognized commands, incomplete geometry, unsupported
    /// simulation blocks, excessive coordinates, and oversized model content.
    pub fn parse_car(source: &str) -> Result<Self, ModelError> {
        let model = Self::parse_object(source)?;
        if model.wheels.len() != 4 {
            return Err(ModelError::new(0, "car needs exactly four wheels"));
        }
        Ok(model)
    }
    /// Decode a reusable stage object, which may have no wheels.
    /// # Errors
    /// Returns malformed geometry or tracker errors with source line numbers.
    pub fn parse_object(source: &str) -> Result<Self, ModelError> {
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
            material: PolygonMaterial::Opaque,
            wheel_models: Vec::new(),
            trackers: Vec::new(),
            tracker: None,
            track_count: None,
            skipping_track: false,
            paint_colors: [None; 2],
            rim_style: RimStyle::default(),
            semantics: ModelSemantics::default(),
            road: false,
            wheel_shading: 0,
            no_outlines: false,
        };
        for (index, line) in source.lines().enumerate() {
            decoder.line(line.trim(), index + 1)?;
        }
        if decoder.current.is_some() || decoder.polygons.is_empty() || decoder.tracker.is_some() {
            return Err(ModelError::new(
                source.lines().count(),
                "expected closed polygons and exactly four wheels",
            ));
        }
        if decoder.no_outlines {
            for polygon in &mut decoder.polygons {
                polygon.surface.outline = false;
            }
        }
        let max_radius = max_radius(&decoder.polygons);
        Ok(Self {
            polygons: decoder.polygons.into(),
            geometry: decoder.geometry,
            max_radius,
            wheels: decoder.wheel_models.into(),
            trackers: decoder.trackers.into(),
            paint_colors: decoder.paint_colors,
            rim_style: decoder.rim_style,
            semantics: decoder.semantics,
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
    #[must_use]
    pub fn wheels(&self) -> &Arc<[Wheel]> {
        &self.wheels
    }
    #[must_use]
    pub fn trackers(&self) -> &[Tracker] {
        &self.trackers
    }
    #[must_use]
    pub fn paint_colors(&self) -> [Option<[u8; 3]>; 2] {
        self.paint_colors
    }
    #[must_use]
    pub fn rim_style(&self) -> RimStyle {
        self.rim_style
    }
    #[must_use]
    pub fn semantics(&self) -> ModelSemantics {
        self.semantics
    }
}
impl Decoder {
    fn line(&mut self, line: &str, number: usize) -> Result<(), ModelError> {
        let error = |message| ModelError::new(number, message);
        if line.is_empty() || line.starts_with("//") {
            return Ok(());
        }
        if self.track_line(line, number)? {
            return Ok(());
        }
        if self.surface_line(line, number)? {
            return Ok(());
        }
        if line.starts_with("<p>") {
            self.start_polygon(number)?;
        } else if line.starts_with("</p>") {
            self.finish_polygon(number)?;
        } else if line == "gshadow" || line == "gshadow()" {
            self.material = PolygonMaterial::GroundShadow;
            if let Some(polygon) = &mut self.current {
                polygon.material = PolygonMaterial::GroundShadow;
            }
        } else if line == "glass" || line == "glass()" {
            if self.current.is_none() {
                return Ok(());
            }
            self.material = PolygonMaterial::Glass;
            self.current
                .as_mut()
                .ok_or_else(|| error("glass outside polygon"))?
                .material = PolygonMaterial::Glass;
        } else if matches!(line, "light" | "lightF" | "lightB") {
            self.set_light(line);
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
                    if self.current.is_none() {
                        return Ok(());
                    }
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
                    if self.current.is_none() {
                        return Ok(());
                    }
                    self.set_color(line, number)?;
                }
                "1stColor" | "2ndColor" => {
                    let index = usize::from(key == "2ndColor");
                    self.paint_colors[index] = Some(parse_color(line, number)?);
                }
                "rims" => self.set_rims(line, number)?,
                "light" | "lightF" | "lightB" => self.set_light(key),
                "stat" | "physics" => {
                    return Err(error("custom handling blocks need a separate decoder"));
                }
                "w" => self.wheel(values(line, number)?, number)?,
                "disp" | "disline" | "grounded" => {}
                _ => return Err(error("unsupported RAD command")),
            }
        }
        Ok(())
    }
    fn start_polygon(&mut self, number: usize) -> Result<(), ModelError> {
        if self.current.is_some() || self.polygons.len() >= 210 {
            return Err(ModelError::new(number, "nested or excessive polygons"));
        }
        self.current = Some(Polygon {
            vertices: Vec::new(),
            color: self.color,
            material: self.material,
            paint: PaintChannel::Fixed,
            light: LightChannel::None,
            surface: SurfaceSemantics {
                road: self.road,
                ..SurfaceSemantics::default()
            },
        });
        Ok(())
    }
    fn surface_line(&mut self, line: &str, number: usize) -> Result<bool, ModelError> {
        let key = line.split_once('(').map_or(line, |(key, _)| key);
        let error = |message| ModelError::new(number, message);
        match key {
            "gr" | "fs" => {
                let [value] = values(line, number)?;
                let surface = &mut self
                    .current
                    .as_mut()
                    .ok_or_else(|| error("surface hint outside polygon"))?
                    .surface;
                if key == "gr" {
                    surface.legacy_shading = value;
                } else {
                    surface.legacy_facing = value;
                }
            }
            "gwgr" => {
                let [value] = values(line, number)?;
                self.wheel_shading = value;
            }
            "shadow" => self.semantics.casts_shadow = true,
            "decorative" => self.semantics.decorative = true,
            "newstone" | "stonecold" => self.no_outlines = true,
            "road" => self.road = true,
            "notroad" => self.road = false,
            "noOutline" => {
                self.current
                    .as_mut()
                    .ok_or_else(|| error("noOutline outside polygon"))?
                    .surface
                    .outline = false;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn set_light(&mut self, key: &str) {
        if let Some(polygon) = &mut self.current {
            polygon.light = if key == "lightB" {
                LightChannel::Rear
            } else {
                LightChannel::Front
            };
        }
    }
    fn finish_polygon(&mut self, number: usize) -> Result<(), ModelError> {
        // ContO emits the retained polygon again for an unmatched closing tag.
        // The shipped DR Monstaa contains a commented-out opening tag.
        let mut polygon = self
            .current
            .take()
            .or_else(|| self.polygons.last().cloned())
            .ok_or_else(|| ModelError::new(number, "unmatched polygon end"))?;
        if polygon.vertices.len() < 3 {
            return Err(ModelError::new(
                number,
                "polygon needs at least three vertices",
            ));
        }
        // ContO passes the current model-wide road switch to Plane at `</p>`.
        polygon.surface.road = self.road;
        if polygon.material == PolygonMaterial::Opaque {
            if self.paint_colors[0] == Some(polygon.color) {
                polygon.paint = PaintChannel::Primary;
            }
            if self.paint_colors[1] == Some(polygon.color) {
                polygon.paint = PaintChannel::Secondary;
            }
        }
        self.polygons.push(polygon);
        Ok(())
    }
    fn set_color(&mut self, line: &str, number: usize) -> Result<(), ModelError> {
        let color = parse_color(line, number)?;
        let polygon = self
            .current
            .as_mut()
            .ok_or_else(|| ModelError::new(number, "color outside polygon"))?;
        polygon.color = color;
        polygon.material = PolygonMaterial::Opaque;
        self.color = color;
        self.material = PolygonMaterial::Opaque;
        Ok(())
    }
    fn set_rims(&mut self, line: &str, number: usize) -> Result<(), ModelError> {
        let [r, g, b, radius, depth]: [i32; 5] = values(line, number)?;
        let [Ok(r), Ok(g), Ok(b)] = [r, g, b].map(u8::try_from) else {
            return Err(ModelError::new(number, "rim color must be 0..255"));
        };
        if !(0..=1000).contains(&radius) || !(-1000..=1000).contains(&depth) {
            return Err(ModelError::new(
                number,
                "rim dimensions exceed supported range",
            ));
        }
        self.rim_style = RimStyle {
            color: [r, g, b],
            radius,
            depth,
        };
        Ok(())
    }
    fn track_line(&mut self, line: &str, number: usize) -> Result<bool, ModelError> {
        if line.starts_with("tracks(") {
            let [count]: [i32; 1] = values(line, number)?;
            self.track_count = Some(
                usize::try_from(count)
                    .map_err(|_| ModelError::new(number, "invalid tracker count"))?,
            );
            return Ok(true);
        }
        if line == "<track>" {
            self.skipping_track = self.track_count.is_none();
            if !self.skipping_track {
                if self.tracker.is_some() || self.trackers.len() >= 1024 {
                    return Err(ModelError::new(number, "nested or excessive trackers"));
                }
                self.tracker = Some(Tracker {
                    source_object: None,
                    x: 0,
                    y: 0,
                    z: 0,
                    radx: 0,
                    rady: 0,
                    radz: 0,
                    xy: 0,
                    zy: 0,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                });
            }
            return Ok(true);
        }
        if line == "</track>" {
            if let Some(tracker) = self.tracker.take() {
                self.trackers.push(tracker);
            }
            self.skipping_track = false;
            return Ok(true);
        }
        if self.skipping_track {
            return Ok(true);
        }
        let Some(tracker) = &mut self.tracker else {
            return Ok(false);
        };
        let key = line.split('(').next().unwrap_or(line);
        match key {
            "c" => {
                let _: [i32; 3] = values(line, number)?;
            }
            "dam" => tracker.damage = 3,
            "notwall" => tracker.notwall = true,
            "xy" | "zy" | "skid" | "tx" | "ty" | "tz" | "radx" | "rady" | "radz" => {
                let [value] = values(line, number)?;
                match key {
                    "xy" => tracker.xy = value,
                    "zy" => tracker.zy = value,
                    "skid" => {
                        tracker.skid = u8::try_from(value)
                            .map_err(|_| ModelError::new(number, "invalid skid"))?;
                    }
                    _ => {
                        let value = coordinate(value as f32 * self.scale, number)?;
                        match key {
                            "tx" => tracker.x = value,
                            "ty" => tracker.y = value,
                            "tz" => tracker.z = value,
                            "radx" => tracker.radx = value,
                            "rady" => tracker.rady = value,
                            _ => tracker.radz = value,
                        }
                    }
                }
            }
            _ => return Err(ModelError::new(number, "unknown tracker field")),
        }
        Ok(true)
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
        self.wheel_models.push(Wheel {
            center: [
                coordinate(
                    values[0] as f32 * self.scale * self.width * self.axes[0],
                    line,
                )?,
                y,
                self.geometry.keyz[self.wheels],
            ],
            width: coordinate(values[4] as f32 * self.scale * self.width, line)?,
            height,
            steering: values[3] == 11,
            legacy_shading: self.wheel_shading,
        });
        self.wheels += 1;
        Ok(())
    }
}

fn parse_color(line: &str, number: usize) -> Result<[u8; 3], ModelError> {
    let color: [i32; 3] = values(line, number)?;
    let [Ok(r), Ok(g), Ok(b)] = color.map(u8::try_from) else {
        return Err(ModelError::new(number, "color must be 0..255"));
    };
    Ok([r, g, b])
}
fn coordinate(value: f32, line: usize) -> Result<i32, ModelError> {
    // Keep integer radius-square sums inside i32, including malformed external models.
    if !value.is_finite() || value.abs() > 20_000.0 {
        return Err(ModelError::new(line, "coordinate exceeds supported range"));
    }
    Ok(value as i32)
}
pub(crate) fn values<const N: usize>(line: &str, number: usize) -> Result<[i32; N], ModelError> {
    let error = || ModelError::new(number, "invalid numeric command or argument count");
    let (_, tail) = line.split_once('(').ok_or_else(error)?;
    // ContO.getvalue accepts a missing final ')' (several shipped models use it).
    let arguments = tail
        .split_once(')')
        .map_or(tail, |(arguments, _)| arguments);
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
