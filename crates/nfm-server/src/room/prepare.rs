//! Blocking content work for a room, with readiness integrated into its task.
use futures::{FutureExt, future::Future};
use nfm_content::{RaceOptions, manifest::Manifest};
use nfm_net::lobby::View;
use nfm_sim::{definition::RaceDefinition, player::PlayerSelection, roster::PlayerCount};
use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};

pub(super) struct Worker<T> {
    task: Option<nfm_runtime::Task<io::Result<T>>>,
    result: Option<io::Result<T>>,
}
impl<T: Send + 'static> Worker<T> {
    fn spawn(work: impl FnOnce() -> T + Send + 'static) -> io::Result<Self> {
        Ok(Self {
            task: Some(nfm_runtime::spawn_blocking(work)?),
            result: None,
        })
    }
    pub(super) fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if self.result.is_some() {
            return Poll::Ready(());
        }
        if let Some(task) = &mut self.task
            && let Poll::Ready(result) = Pin::new(task).poll(cx)
        {
            self.result = Some(result);
            self.task = None;
            return Poll::Ready(());
        }
        Poll::Pending
    }
    pub(super) fn take(&mut self) -> Option<io::Result<T>> {
        if let Some(result) = self.result.take() {
            return Some(result);
        }
        let result = self.task.as_mut()?.now_or_never()?;
        self.task = None;
        Some(result)
    }
}

pub(super) struct ReadyStart {
    pub options: RaceOptions,
    pub definition: RaceDefinition,
    pub lobby_manifest: Vec<u8>,
    pub publication: Vec<u8>,
}
pub(super) struct Start {
    pub view: View,
    pub worker: Worker<Result<ReadyStart, String>>,
}
impl Start {
    pub fn new(view: View, bytes: Vec<u8>) -> io::Result<Self> {
        let snapshot = view.clone();
        let worker = Worker::spawn(move || {
            let humans = snapshot.players().map_err(|e| e.to_string())?;
            let options = Manifest::decode(&bytes, humans)
                .and_then(|m| m.local_options())
                .map_err(|e| e.to_string())?;
            let settings = &snapshot.settings;
            if options.tick_hz != settings.tick_hz
                || options.experimental_scaling != settings.experimental_scaling
                || options.contact_history != settings.contact_history
                || options.scheduled_roughness != settings.scheduled_roughness
                || options.ai_planning_interval_ticks != settings.ai_planning_interval_ticks
                || options.java_bug_fixes != settings.java_bug_fixes
                || options.bots != settings.bots
                || options.laps != settings.laps
            {
                return Err("start does not match room settings".into());
            }
            let definition = (*options.load(humans).map_err(|e| e.to_string())?).clone();
            Ok(ReadyStart {
                options,
                definition,
                lobby_manifest: bytes.clone(),
                publication: bytes,
            })
        })?;
        Ok(Self { view, worker })
    }
}

pub(super) struct Publication {
    pub selections: Vec<PlayerSelection>,
    pub worker: Worker<Result<(RaceDefinition, Vec<u8>), String>>,
}
impl Publication {
    pub fn new(options: RaceOptions, selections: Vec<PlayerSelection>) -> io::Result<Self> {
        let selected = selections.clone();
        let worker = Worker::spawn(move || {
            let humans = PlayerCount::new(selected.len()).map_err(|e| e.to_string())?;
            let options = options.with_players(&selected).map_err(|e| e.to_string())?;
            let definition = (*options.load(humans).map_err(|e| e.to_string())?).clone();
            let manifest = Manifest::pack(&options, humans, options.directory.as_deref())
                .and_then(|m| m.encode())
                .map_err(|e| e.to_string())?;
            Ok((definition, manifest))
        })?;
        Ok(Self { selections, worker })
    }
}

#[cfg(test)]
mod tests {
    use super::{Start, Worker};
    use std::time::Duration;

    #[test]
    fn slow_content_work_does_not_block_runtime_and_wakes_the_room() {
        let (started, observing) = std::sync::mpsc::channel();
        let (release, waiting) = std::sync::mpsc::channel();
        let mut worker = Worker::spawn(move || {
            started.send(()).unwrap();
            waiting.recv().unwrap();
            42
        })
        .unwrap();
        observing.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(worker.take().is_none());
        nfm_runtime::block_on(async { nfm_runtime::sleep(Duration::from_millis(1)).await })
            .unwrap();
        release.send(()).unwrap();
        nfm_runtime::block_on(futures::future::poll_fn(|cx| worker.poll_ready(cx))).unwrap();
        assert_eq!(worker.take().unwrap().unwrap(), 42);
    }

    #[test]
    fn prepared_start_keeps_the_validated_definition_and_exact_package() {
        use nfm_net::lobby::{Kind, Member, Settings, View};
        use nfm_sim::{player::PlayerSelection, roster::PlayerCount};
        let members = (1..=2)
            .map(|id| Member {
                id,
                address: format!("127.0.0.1:{}", 7000 + id)
                    .parse::<std::net::SocketAddr>()
                    .unwrap()
                    .into(),
                selection: PlayerSelection::default(),
                ready: true,
            })
            .collect();
        let view = View {
            kind: Kind::Authoritative,
            owner: 1,
            departed: Vec::new(),
            room_key: None,
            listed: false,
            visibility_revision: 0,
            settings: Settings::default(),
            generation: 1,
            settings_revision: 0,
            members,
            spectators: Vec::new(),
        };
        let options = nfm_content::RaceOptions::default();
        let humans = PlayerCount::new(2).unwrap();
        let bytes = nfm_content::manifest::Manifest::pack(&options, humans, None)
            .unwrap()
            .encode()
            .unwrap();
        let expected = options.load(humans).unwrap().fingerprint();
        let mut start = Start::new(view, bytes.clone()).unwrap();
        nfm_runtime::block_on(futures::future::poll_fn(|cx| start.worker.poll_ready(cx))).unwrap();
        let ready = start.worker.take().unwrap().unwrap().unwrap();
        assert_eq!(ready.definition.fingerprint(), expected);
        assert_eq!(ready.lobby_manifest, bytes);
        assert_eq!(ready.publication, bytes);
        assert_eq!(ready.options, options);
    }
}
