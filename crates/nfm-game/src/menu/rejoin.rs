//! Local reconnect credentials survive menu/race transitions and application restarts.
use super::network::{Choice, NetworkMenu, Session};
use bevy::prelude::*;
use nfm_net::lobby::Ticket;
use std::{net::SocketAddr, path::PathBuf};

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Target {
    pub ticket: Ticket,
    pub server: Option<SocketAddr>,
    pub choice: Choice,
}
#[derive(Resource, Default)]
pub(crate) struct LastLobby {
    pub(super) target: Option<Target>,
    path: Option<PathBuf>,
}
impl LastLobby {
    pub fn load() -> Self {
        let Ok(root) = nfm_content::user_data::data_dir() else {
            return Self::default();
        };
        Self::open(root.join("rejoin.bin"))
    }
    fn open(path: PathBuf) -> Self {
        let target = std::fs::read(&path)
            .ok()
            .filter(|b| b.len() <= 8192)
            .and_then(|b| postcard::from_bytes(&b).ok());
        Self {
            path: Some(path),
            target,
        }
    }
    pub(super) fn clear(&mut self) {
        self.target = None;
        if let Some(path) = &self.path {
            let _ = std::fs::remove_file(path);
        }
    }
    fn set(&mut self, target: Target) {
        if self.target.as_ref() == Some(&target) {
            return;
        }
        if let Some(path) = &self.path {
            let result = postcard::to_allocvec(&target)
                .map_err(std::io::Error::other)
                .and_then(|bytes| nfm_content::user_data::atomic_write(path, &bytes));
            if let Err(error) = result {
                warn!(%error, "could not save reconnect credentials");
            }
        }
        self.target = Some(target);
    }
}
pub(super) fn remember(
    mut last: ResMut<LastLobby>,
    network: Option<Res<NetworkMenu>>,
    session: Option<Res<Session>>,
) {
    let context = network
        .as_ref()
        .and_then(|n| {
            n.lobby.as_ref().map(|l| {
                (
                    l,
                    n.choice,
                    (n.choice == Choice::Server)
                        .then(|| n.join_address().ok())
                        .flatten(),
                )
            })
        })
        .or_else(|| session.as_ref().and_then(|s| s.rejoin_context()));
    let Some((lobby, choice, server)) = context else {
        return;
    };
    if let Some(ticket) = lobby.rejoin_ticket() {
        last.set(Target {
            ticket,
            server,
            choice,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_credentials_roundtrip_and_malformed_files_are_ignored() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("rejoin.bin");
        let mut store = LastLobby::open(path.clone());
        let target = Target {
            ticket: Ticket {
                host: "127.0.0.1:7000".parse().unwrap(),
                local: u64::MAX,
                credential: "abcd".repeat(8),
                key: Some("1234".repeat(8)),
                spectating: false,
                selection: nfm_sim::player::PlayerSelection::default(),
            },
            server: None,
            choice: Choice::JoinCasual,
        };
        store.set(target.clone());
        let loaded = LastLobby::open(path.clone());
        assert!(loaded.target.as_ref() == Some(&target));
        store.clear();
        assert!(!path.exists());
        std::fs::write(&path, b"invalid credential file").unwrap();
        assert!(LastLobby::open(path).target.is_none());
    }
}
