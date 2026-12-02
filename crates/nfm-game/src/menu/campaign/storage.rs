//! Serialize progress writes and retry the latest unsaved snapshot.
use super::Campaigns;
use bevy::{
    prelude::*,
    tasks::{IoTaskPool, Task, block_on, futures::check_ready},
};
use nfm_content::user_data::save_progress;
use std::{
    io,
    time::{Duration, Instant},
};

const RETRY_DELAY: Duration = Duration::from_secs(1);

#[derive(Resource, Default)]
struct Writer {
    writing: Option<Task<io::Result<()>>>,
    retry_at: Option<Instant>,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Writer>()
        .add_systems(Update, poll.after(super::record))
        .add_systems(Last, flush_on_exit.in_set(bevy::app::OnAppExitSystems));
}

impl Writer {
    fn completed(&mut self, campaigns: &mut Campaigns, result: io::Result<()>, now: Instant) {
        campaigns.error = result.err().map(|error| error.to_string());
        self.retry_at = campaigns.error.as_ref().map(|_| now + RETRY_DELAY);
        if self.retry_at.is_some() {
            campaigns.dirty = true;
        }
    }

    fn poll(&mut self, campaigns: &mut Campaigns, now: Instant) {
        if let Some(result) = self.writing.as_mut().and_then(check_ready) {
            self.writing = None;
            self.completed(campaigns, result, now);
        }
        if self.writing.is_none()
            && campaigns.dirty
            && self.retry_at.is_none_or(|retry_at| now >= retry_at)
            && let Some(path) = campaigns.path.clone()
        {
            campaigns.dirty = false;
            let progress = campaigns.progress.clone();
            self.writing =
                Some(IoTaskPool::get().spawn(async move { save_progress(&path, &progress) }));
        }
    }

    fn flush(&mut self, campaigns: &mut Campaigns) {
        if let Some(task) = self.writing.take() {
            self.completed(campaigns, block_on(task), Instant::now());
        }
        // The earlier write is finished. Persist the current snapshot last,
        // including a final attempt after a failed background write.
        if campaigns.dirty
            && let Some(path) = &campaigns.path
        {
            campaigns.dirty = false;
            let result = save_progress(path, &campaigns.progress);
            self.completed(campaigns, result, Instant::now());
        }
    }
}

fn poll(mut writer: ResMut<Writer>, mut campaigns: ResMut<Campaigns>) {
    if writer.writing.is_some() || campaigns.dirty {
        writer.poll(&mut campaigns, Instant::now());
    }
}

fn flush_on_exit(
    mut writer: ResMut<Writer>,
    mut campaigns: ResMut<Campaigns>,
    exits: MessageReader<AppExit>,
) {
    if !exits.is_empty() && (writer.writing.is_some() || campaigns.dirty) {
        writer.flush(&mut campaigns);
        if let Some(error) = &campaigns.error {
            warn!(%error, "Could not save campaign progress on exit");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_content::{campaign::Edition, user_data::load_progress};
    use std::fs;

    #[test]
    fn a_failed_save_retries_the_latest_progress() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let directory = tempfile::tempdir().unwrap();
        let parent = directory.path().join("profile");
        fs::create_dir(&parent).unwrap();
        let path = parent.join("progress.toml");
        let mut campaigns = Campaigns::at_path(path.clone());
        fs::remove_dir(&parent).unwrap();
        fs::write(&parent, b"blocks creation of the save directory").unwrap();

        assert!(campaigns.progress.win(Edition::Nfm1, 0));
        campaigns.queue_save();
        let mut writer = Writer::default();
        let now = Instant::now();
        writer.poll(&mut campaigns, now);
        let result = block_on(writer.writing.take().unwrap());
        assert!(result.is_err());
        writer.completed(&mut campaigns, result, now);
        assert!(campaigns.error.is_some());
        assert!(campaigns.dirty);

        fs::remove_file(&parent).unwrap();
        assert!(campaigns.progress.win(Edition::Nfm1, 1));
        campaigns.queue_save();
        writer.poll(&mut campaigns, now);
        assert!(writer.writing.is_none(), "retry is delayed");
        let due = now + RETRY_DELAY;
        writer.poll(&mut campaigns, due);
        let result = block_on(writer.writing.take().unwrap());
        writer.completed(&mut campaigns, result, due);
        assert!(campaigns.error.is_none());
        assert!(!campaigns.dirty);
        assert_eq!(load_progress(&path).unwrap().completed(Edition::Nfm1), 2);
    }

    #[test]
    fn exit_flushes_newer_progress_after_an_in_flight_save() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("progress.toml");
        let mut campaigns = Campaigns::at_path(path.clone());
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        install(&mut app);
        let mut writer = Writer::default();
        assert!(campaigns.progress.win(Edition::Nfm1, 0));
        campaigns.queue_save();
        writer.poll(&mut campaigns, Instant::now());
        assert!(writer.writing.is_some());

        campaigns.reset = Some(crate::menu::network::Choice::Nfm1);
        campaigns.reset_confirmed();
        assert!(campaigns.progress.win(Edition::Nfm2, 0));
        campaigns.queue_save();
        app.insert_resource(campaigns).insert_resource(writer);
        app.world_mut().write_message(AppExit::Success);
        app.update();

        let progress = load_progress(&path).unwrap();
        assert_eq!(progress.completed(Edition::Nfm1), 0);
        assert_eq!(progress.completed(Edition::Nfm2), 1);
        assert!(!app.world().resource::<Campaigns>().dirty);
        assert!(app.world().resource::<Writer>().writing.is_none());
    }
}
