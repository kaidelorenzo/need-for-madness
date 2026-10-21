//! Rejoin the outgoing road after a wide corner instead of circling its old marker.
use crate::world::WorldPose;

pub(super) fn outgoing(pose: WorldPose, corner: [i32; 3], next: [i32; 3], corridor: u16) -> bool {
    let segment = [
        f64::from(next[0] - corner[0]),
        f64::from(next[2] - corner[2]),
    ];
    let length2 = segment[0] * segment[0] + segment[1] * segment[1];
    if length2 < 1.0 {
        return false;
    }
    let delta = [
        f64::from(pose.position[0]) - f64::from(corner[0]),
        f64::from(pose.position[2]) - f64::from(corner[2]),
    ];
    let along = (delta[0] * segment[0] + delta[1] * segment[1]) / length2;
    let cross = delta[0] * segment[1] - delta[1] * segment[0];
    let yaw = f64::from(pose.yaw).to_radians();
    along > 0.0
        && along < 1.0
        && cross * cross <= f64::from(corridor).powi(2) * length2
        && -libm::sin(yaw) * segment[0] - libm::cos(yaw) * segment[1] > 0.0
}
