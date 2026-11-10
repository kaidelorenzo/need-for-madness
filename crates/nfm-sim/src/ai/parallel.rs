//! AI work never shares the frame-critical ECS pool. Scoped jobs retain their
//! borrowed snapshot until all decisions finish, including nested forecasts.
use bevy_tasks::{TaskPool, TaskPoolBuilder};
use std::sync::LazyLock;

// Preserve the existing forecast pool's bounded allocation; all per-car work
// shares it rather than creating another pool for every layer or car.
pub(super) static POOL: LazyLock<TaskPool> = LazyLock::new(|| {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(4);
    TaskPoolBuilder::new()
        .num_threads(threads)
        .thread_name("nfm ai".to_owned())
        .build()
});
