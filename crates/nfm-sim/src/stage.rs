//! Original stage text and immutable object placement. No file I/O during simulation.
//!
//! Pinned Java reference:
//! - [GameSparker.loadstage](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L2344).
//! - [ContO placement constructor](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L872).
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
use crate::{
    legacy_physics::Tracker,
    legacy_physics::{cos, sin},
    model::{Model, ModelError, values},
    race::{Axis, Checkpoint, Track},
};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub struct PlacedObject {
    /// Generated perimeter artwork; presentation can hide it in previews.
    pub boundary: bool,
    pub model: Arc<Model>,
    pub position: [i32; 3],
    pub yaw: i32,
}
/// World-space support generated from visible rough-road polygons. This modern
/// stage representation composes with, but is not part of, the Java physics port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriveSurface {
    pub vertices: [[i32; 3]; 3],
}
impl DriveSurface {
    pub(crate) fn height_at(self, x: f32, z: f32) -> Option<f32> {
        const EDGE_TOLERANCE: f64 = -0.000_001;
        let [[ax, ay, az], [bx, by, bz], [cx, cy, cz]] = self.vertices;
        let (x, z) = (f64::from(x), f64::from(z));
        let (ax, az) = (f64::from(ax), f64::from(az));
        let (bx, bz) = (f64::from(bx), f64::from(bz));
        let (cx, cz) = (f64::from(cx), f64::from(cz));
        let area = (bx - ax) * (cz - az) - (bz - az) * (cx - ax);
        if area == 0.0 {
            return None;
        }
        let ab = ((bx - x) * (cz - z) - (bz - z) * (cx - x)) / area;
        let bc = ((cx - x) * (az - z) - (cz - z) * (ax - x)) / area;
        let ca = 1.0 - ab - bc;
        if ab < EDGE_TOLERANCE || bc < EDGE_TOLERANCE || ca < EDGE_TOLERANCE {
            return None;
        }
        Some((ab * f64::from(ay) + bc * f64::from(by) + ca * f64::from(cy)) as f32)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutePoint {
    pub position: [i32; 3],
    pub kind: i8,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepairStation {
    pub position: [i32; 3],
    pub rotated: bool,
    pub special: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridPosition {
    pub x: i32,
    pub z: i32,
    pub yaw: i32,
}
/// Discover external model dependencies without loading geometry or constructing a track.
/// Full command validation still belongs to `Track::parse_stage`.
/// # Errors
/// Rejects excessive source data or invalid IDs in model-bearing commands.
pub fn object_ids(source: &str) -> Result<std::collections::BTreeSet<usize>, ModelError> {
    if source.len() > 2_097_152 {
        return Err(ModelError::new(0, "stage exceeds 2 MiB"));
    }
    let mut ids = std::collections::BTreeSet::new();
    for (line, text) in source.lines().enumerate() {
        let text = text.trim();
        match text.split('(').next().unwrap_or(text) {
            "set" | "chk" | "fix" => {
                let values = arguments(text, line + 1)?;
                let id = values
                    .first()
                    .ok_or_else(|| ModelError::new(line + 1, "placement needs an object ID"))?;
                ids.insert(
                    usize::try_from(*id)
                        .map_err(|_| ModelError::new(line + 1, "invalid object ID"))?,
                );
            }
            "maxr" | "maxl" | "maxt" | "maxb" => {
                ids.insert(39);
            }
            _ => {}
        }
    }
    Ok(ids)
}
/// Read a stage's display name without resolving models or building geometry.
#[must_use]
pub fn title(source: &str) -> Option<String> {
    source
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.split('(').next() == Some("name"))
        .map(parse_title)
}
fn parse_title(command: &str) -> String {
    command
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'))
        .map_or("Untitled", |(name, _)| name)
        .replace('|', ",")
}
impl Track {
    /// Load original stage commands, resolving stage object IDs (10–77) externally.
    /// # Errors
    /// Rejects malformed commands, missing models, missing checkpoints, or excessive content.
    #[allow(clippy::too_many_lines)]
    pub fn parse_stage(
        source: &str,
        mut resolve: impl FnMut(usize) -> Result<Arc<Model>, ModelError>,
    ) -> Result<Self, ModelError> {
        let mut track = Self {
            name: "Untitled".into(),
            trackers: Vec::new(),
            surfaces: Vec::new(),
            checkpoints: Vec::new(),
            objects: Vec::new(),
            route: Vec::new(),
            repairs: Vec::new(),
            laps: 3,
            grid: original_grid(),
            ..Self::default()
        };
        if source.len() > 2_097_152 {
            return Err(ModelError::new(0, "stage exceeds 2 MiB"));
        }
        for (line, text) in source.lines().enumerate() {
            let number = line + 1;
            let text = text.trim();
            if text.is_empty() || text.starts_with("//") {
                continue;
            }
            let key = text.split('(').next().unwrap_or(text);
            match key {
                "set" | "chk" => {
                    track.placement(key, text, number, &mut resolve)?;
                }
                "fix" => {
                    let [id, x, z, y, yaw]: [i32; 5] = values(text, number)?;
                    let model = resolve(
                        usize::try_from(id)
                            .map_err(|_| ModelError::new(number, "invalid repair object"))?,
                    )?;
                    track.place(model, [x, y, z], yaw);
                    track.repairs.push(RepairStation {
                        position: [x, y, z],
                        rotated: yaw != 0,
                        special: text.contains(")s"),
                    });
                }
                "pile" => {
                    let [seed, width, height, x, z] = values(text, number)?;
                    let (model, trackers) =
                        crate::pile::generate(seed, width, height, [x, 250, z], track.ground);
                    track.objects.push(PlacedObject {
                        boundary: false,
                        model,
                        position: [x, 250, z],
                        yaw: 0,
                    });
                    track.trackers.extend(trackers);
                }
                "maxr" | "maxl" | "maxt" | "maxb" => {
                    let [count, edge, start] = values(text, number)?;
                    if !(1..=1024).contains(&count) {
                        return Err(ModelError::new(number, "invalid boundary length"));
                    }
                    let model = resolve(39)?;
                    track.boundary(key, count, edge, start, &model);
                }
                "nlaps" => {
                    let [laps] = values(text, number)?;
                    track.laps = u8::try_from(laps.clamp(1, 15)).unwrap_or(1);
                }
                "sky" | "ground" => {
                    let color: [i32; 3] = values(text, number)?;
                    let color = color.map(|n| u8::try_from(n.clamp(0, 255)).unwrap_or(0));
                    if key == "sky" {
                        track.sky = color;
                    } else {
                        track.ground = color;
                    }
                }
                "fog" | "clouds" | "fadefrom" | "density" => {
                    track.set_atmosphere(key, text, number)?;
                }
                "snap" | "texture" | "mountains" => {
                    track.set_scenery(key, text, number)?;
                }
                "name" => {
                    track.name = parse_title(text);
                }
                "lightson" => track.atmosphere.lights_on = true,
                "lightning" => track.atmosphere.sky_flash = true,
                "polys" | "soundtrack" | "stagemaker" | "publish" => {}
                _ if !text.contains('(') => {}
                _ => return Err(ModelError::new(number, "unknown stage command")),
            }
            if track.objects.len() > 20000
                || track.trackers.len() > 30000
                || track.route.len() > 4096
            {
                return Err(ModelError::new(
                    number,
                    "stage exceeds supported object/route capacity",
                ));
            }
        }
        if track.checkpoints.is_empty() {
            return Err(ModelError::new(0, "stage needs checkpoints"));
        }
        Ok(track)
    }
    fn set_atmosphere(&mut self, key: &str, text: &str, number: usize) -> Result<(), ModelError> {
        match key {
            "fog" => {
                let color: [i32; 3] = values(text, number)?;
                self.atmosphere.fog = color.map(|n| u8::try_from(n.clamp(0, 255)).unwrap_or(0));
            }
            "clouds" => {
                let [r, g, b, blend, height]: [i32; 5] = values(text, number)?;
                self.atmosphere.clouds =
                    [r, g, b].map(|n| u8::try_from(n.clamp(0, 255)).unwrap_or(0));
                self.atmosphere.cloud_sky_blend = u8::try_from(blend.clamp(0, 10)).unwrap_or(0);
                self.atmosphere.cloud_height = height.clamp(-20_000, 20_000);
            }
            "fadefrom" => {
                let [distance]: [i32; 1] = values(text, number)?;
                self.atmosphere.fade_from = distance.clamp(100, 100_000);
            }
            _ => {
                let [density]: [i32; 1] = values(text, number)?;
                self.atmosphere.density = u8::try_from(density.clamp(0, 10)).unwrap_or(0);
            }
        }
        Ok(())
    }
    fn set_scenery(&mut self, key: &str, text: &str, number: usize) -> Result<(), ModelError> {
        match key {
            "snap" => {
                let color: [i32; 3] = values(text, number)?;
                self.scenery.color_snap = color.map(|value| {
                    i16::try_from(value.clamp(-255, 255)).expect("clamped scenery color")
                });
            }
            "texture" => {
                let [r, g, b, blend]: [i32; 4] = values(text, number)?;
                self.scenery.texture =
                    [r, g, b].map(|value| u8::try_from(value.clamp(0, 255)).unwrap_or(0));
                self.scenery.texture_blend = u8::try_from(blend.clamp(20, 60)).unwrap_or(20);
            }
            _ => {
                let [seed]: [i32; 1] = values(text, number)?;
                self.scenery.mountain_seed = u32::try_from(seed.max(0)).unwrap_or(0);
            }
        }
        Ok(())
    }
    fn placement(
        &mut self,
        key: &str,
        text: &str,
        number: usize,
        resolve: &mut impl FnMut(usize) -> Result<Arc<Model>, ModelError>,
    ) -> Result<(), ModelError> {
        let nums = arguments(text, number)?;
        if nums.len() < 4 {
            return Err(ModelError::new(number, "placement needs four arguments"));
        }
        let id =
            usize::try_from(nums[0]).map_err(|_| ModelError::new(number, "invalid object ID"))?;
        let model = resolve(id)?;
        let y = if key == "chk" && id == 64 {
            *nums
                .get(4)
                .ok_or_else(|| ModelError::new(number, "air checkpoint needs height"))?
        } else {
            250 - model.geometry().grat
        };
        let position = [nums[1], y, nums[2]];
        let yaw = nums[3];
        self.place(model, position, yaw);
        if key == "chk" {
            let axis = if yaw == 0 { Axis::Z } else { Axis::X };
            self.checkpoints.push(Checkpoint {
                x: position[0],
                z: position[2],
                axis,
                y,
            });
            self.route.push(RoutePoint {
                position,
                kind: if yaw == 0 { 1 } else { 2 },
            });
        } else if text.contains(")p") {
            let kind = if text.contains(")pt") {
                -1
            } else if text.contains(")pr") {
                -2
            } else if text.contains(")po") {
                -3
            } else if text.contains(")ph") {
                -4
            } else {
                0
            };
            self.route.push(RoutePoint {
                position: [position[0], 0, position[2]],
                kind,
            });
        }
        Ok(())
    }
    fn place(&mut self, model: Arc<Model>, position: [i32; 3], yaw: i32) {
        if model
            .trackers()
            .iter()
            .any(|tracker| matches!(tracker.skid, 3 | 4) && tracker.rady == 0)
        {
            self.surfaces
                .extend(transformed_surfaces(&model, position, yaw));
        }
        self.trackers.extend(
            model
                .trackers()
                .iter()
                .map(|tracker| transformed_tracker(tracker, position, yaw)),
        );
        self.objects.push(PlacedObject {
            boundary: false,
            model,
            position,
            yaw,
        });
    }
    fn boundary(&mut self, key: &str, count: i32, edge: i32, start: i32, model: &Arc<Model>) {
        let edge_index = match key {
            "maxl" => 0,
            "maxr" => 1,
            "maxb" => 2,
            _ => 3,
        };
        self.scenery.boundaries[edge_index] = Some(edge);
        let vertical = key == "maxr" || key == "maxl";
        let positive = key == "maxr" || key == "maxt";
        let yaw = match key {
            "maxr" => 0,
            "maxl" => 180,
            "maxt" => 90,
            _ => -90,
        };
        for index in 0..count {
            let position = if vertical {
                [edge, 250 - model.geometry().grat, index * 4800 + start]
            } else {
                [index * 4800 + start, 250 - model.geometry().grat, edge]
            };
            self.place(model.clone(), position, yaw);
            self.objects.last_mut().expect("placed boundary").boundary = true;
        }
        let center = count * 4800 / 2 + start - 2400;
        self.trackers.push(Tracker {
            x: if vertical {
                edge + if positive { 500 } else { -500 }
            } else {
                center
            },
            z: if vertical {
                center
            } else {
                edge + if positive { 500 } else { -500 }
            },
            y: -5000,
            radx: if vertical { 600 } else { count * 4800 / 2 },
            radz: if vertical { count * 4800 / 2 } else { 600 },
            rady: 7100,
            xy: if vertical {
                if positive { 90 } else { -90 }
            } else {
                0
            },
            zy: if vertical {
                0
            } else if positive {
                90
            } else {
                -90
            },
            skid: 0,
            damage: 1,
            notwall: false,
        });
    }
}

fn transformed_surfaces(
    model: &Model,
    position: [i32; 3],
    yaw: i32,
) -> impl Iterator<Item = DriveSurface> + '_ {
    model.polygons().iter().flat_map(move |polygon| {
        let origin = polygon.vertices[0];
        polygon.vertices[1..].windows(2).filter_map(move |edge| {
            let vertices = [origin, edge[0], edge[1]].map(|vertex| {
                [
                    (position[0] as f32 + vertex[0] as f32 * cos(yaw as f32)
                        - vertex[2] as f32 * sin(yaw as f32)) as i32,
                    position[1] + vertex[1],
                    (position[2] as f32
                        + vertex[2] as f32 * cos(yaw as f32)
                        + vertex[0] as f32 * sin(yaw as f32)) as i32,
                ]
            });
            let projected_area = i64::from(vertices[1][0] - vertices[0][0])
                * i64::from(vertices[2][2] - vertices[0][2])
                - i64::from(vertices[1][2] - vertices[0][2])
                    * i64::from(vertices[2][0] - vertices[0][0]);
            (projected_area != 0).then_some(DriveSurface { vertices })
        })
    })
}
/// `ContO`'s placement transform, including the legacy radius-envelope calculation.
#[must_use]
pub fn transformed_tracker(source: &Tracker, position: [i32; 3], yaw: i32) -> Tracker {
    let mut extent = yaw.abs();
    if extent == 180 {
        extent = 0;
    }
    Tracker {
        x: (position[0] as f32 + source.x as f32 * cos(yaw as f32)
            - source.z as f32 * sin(yaw as f32)) as i32,
        z: (position[2] as f32
            + source.z as f32 * cos(yaw as f32)
            + source.x as f32 * sin(yaw as f32)) as i32,
        y: position[1] + source.y,
        xy: (source.xy as f32 * cos(yaw as f32) - source.zy as f32 * sin(yaw as f32)) as i32,
        zy: (source.zy as f32 * cos(yaw as f32) + source.xy as f32 * sin(yaw as f32)) as i32,
        radx: (source.radx as f32 * cos(extent as f32) + source.radz as f32 * sin(extent as f32))
            .abs() as i32,
        radz: (source.radx as f32 * sin(extent as f32) + source.radz as f32 * cos(extent as f32))
            .abs() as i32,
        ..source.clone()
    }
}
fn arguments(text: &str, line: usize) -> Result<Vec<i32>, ModelError> {
    let body = text
        .split_once('(')
        .and_then(|(_, s)| s.split_once(')'))
        .ok_or_else(|| ModelError::new(line, "malformed stage arguments"))?
        .0;
    body.split(',')
        .map(|n| {
            n.trim()
                .parse()
                .map_err(|_| ModelError::new(line, "invalid stage integer"))
        })
        .collect()
}
fn original_grid() -> Vec<GridPosition> {
    [0, -350, 350, 0, -350, 350, 0]
        .into_iter()
        .zip([-760, -380, -380, 0, 380, 380, 760])
        .map(|(x, z)| GridPosition { x, z, yaw: 0 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarDefinition;

    #[test]
    fn generated_stage_boundaries_use_the_original_wall_damage() {
        let model = Arc::new(CarDefinition::tornado().model().clone());
        for key in ["maxr", "maxl", "maxt", "maxb"] {
            let mut track = Track::default();
            track.trackers.clear();
            track.boundary(key, 2, 10_000, -2_000, &model);
            let boundary = track.trackers.last().unwrap();
            assert_eq!(boundary.damage, 1, "{key}");
            assert!(track.objects.iter().all(|object| object.boundary));
            track.place(model.clone(), [0, 250, 0], 0);
            assert!(
                !track.objects.last().unwrap().boundary,
                "an authored wall remains ordinary track artwork"
            );
        }
    }

    #[test]
    fn rough_surface_models_derive_support_triangles_without_changing_rad() {
        let model = Arc::new(
            Model::parse_object(
                "tracks(1)\n<track>\nradx(10)\nradz(10)\nskid(3)\n</track>\n<p>\np(-10,0,-10)\np(10,-1,-10)\np(10,-1,10)\np(-10,0,10)\n</p>",
            )
            .unwrap(),
        );
        let mut track = Track::default();
        track.surfaces.clear();
        track.place(model, [100, 250, 200], 0);
        assert_eq!(track.surfaces.len(), 2);
        assert!(
            track
                .surfaces
                .iter()
                .flat_map(|surface| surface.vertices)
                .any(|vertex| vertex[1] == 249)
        );
    }
    #[test]
    fn circuit_boundary_excludes_auxiliary_roads_without_removing_required_gates() {
        let points = |kinds: &[i8]| {
            kinds
                .iter()
                .map(|&kind| RoutePoint {
                    position: [0; 3],
                    kind,
                })
                .collect()
        };
        let mut track = Track {
            route: points(&[0, 1, 0, 1, 0, -3, 0, 0, -3]),
            ..Track::default()
        };
        assert_eq!(track.racing_route().len(), 5);
        assert_eq!(
            track.route.len(),
            9,
            "keep authored auxiliary roads available"
        );
        // Stage 26 also has an off-route marker before required gates. It
        // cannot define the end of the circuit or truncate those checkpoints.
        track.route = points(&[0, 1, -3, 0, 1, 0]);
        assert_eq!(track.racing_route().len(), 6);
        track.route.extend(points(&[-3, 0, 0]));
        assert_eq!(track.racing_route().len(), 6);
    }
}
