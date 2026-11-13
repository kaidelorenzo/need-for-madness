//! Application-facing content agreement and runtime dispatch for both network policies.
//! Asset decoding stays outside networking; accepted content moves a join into synchronization.
use crate::{
    Error, Result,
    casual::{Peer, setup::Setup},
    client::Client,
    diagnostics::Diagnostics,
    identity::new_nonce,
    session::SessionView,
};
use nfm_sim::{definition::RaceDefinition, input::Input, roster::PlayerCount};
use std::{net::SocketAddr, sync::Arc};

pub struct Settings<'a> {
    pub players: PlayerCount,
    pub manifest: &'a [u8],
}
pub enum Agreement<'a> {
    Connecting,
    WaitingForPlayers { joined: u16, players: PlayerCount },
    ReceivingSettings,
    Settings(Settings<'a>),
    Agreed,
}
enum State {
    JoiningAuthority(Box<Client>),
    JoiningCasual(Box<Setup>),
    Authority(Box<Client>),
    PreparingCasual(Box<Setup>),
    Casual(Box<Peer>),
}
pub struct Connection {
    state: State,
}
impl Connection {
    /// # Errors
    /// Reports invalid selections or setup socket failures.
    pub fn authoritative(
        server: SocketAddr,
        selection: nfm_sim::player::PlayerSelection,
    ) -> Result<Self> {
        Ok(Self {
            state: State::JoiningAuthority(Box::new(Client::join(
                server,
                new_nonce()?,
                selection,
            )?)),
        })
    }
    /// # Errors
    /// Reports invalid selections, endpoints or setup socket failures.
    pub fn casual_join(
        host: SocketAddr,
        bind: Option<SocketAddr>,
        advertise: Option<SocketAddr>,
        selection: nfm_sim::player::PlayerSelection,
    ) -> Result<Self> {
        let setup = Setup::join(host, bind, advertise, new_nonce()?, selection)?;
        Ok(Self {
            state: State::JoiningCasual(Box::new(setup)),
        })
    }
    /// # Errors
    /// Reports invalid selections or unavailable setup endpoints.
    pub fn casual_host(
        bind: SocketAddr,
        advertise: Option<SocketAddr>,
        players: PlayerCount,
        selection: nfm_sim::player::PlayerSelection,
    ) -> Result<Self> {
        Ok(Self {
            state: State::JoiningCasual(Box::new(Setup::host(
                bind,
                advertise,
                players,
                new_nonce()?,
                selection,
            )?)),
        })
    }
    /// Retire a departed casual input stream without rebuilding the session.
    /// # Errors
    /// Rejects non-casual sessions and invalid/local slots.
    pub fn disconnect_player(&mut self, slot: u8) -> Result<()> {
        match &mut self.state {
            State::Casual(peer) => peer.disconnect(slot),
            _ => Err(Error::MatchChanged),
        }
    }
    #[must_use]
    pub fn selections(&self) -> Option<Vec<nfm_sim::player::PlayerSelection>> {
        match &self.state {
            State::JoiningCasual(setup) => setup.selections(),
            _ => None,
        }
    }
    /// # Errors
    /// Rejects content publication outside host roster selection.
    pub fn publish_content(
        &mut self,
        definition: &RaceDefinition,
        manifest: Vec<u8>,
    ) -> Result<()> {
        match &mut self.state {
            State::JoiningCasual(setup) => {
                setup.publish_content(definition.fingerprint(), manifest)
            }
            _ => Err(Error::MatchChanged),
        }
    }
    /// # Errors
    /// Reports failures reading the bound UDP address.
    pub fn local_addr(&self) -> Result<crate::link::Route> {
        match &self.state {
            State::JoiningAuthority(client) | State::Authority(client) => {
                client.local_addr().map(Into::into)
            }
            State::JoiningCasual(setup) | State::PreparingCasual(setup) => {
                setup.local_addr().map(Into::into)
            }
            State::Casual(peer) => peer.local_addr(),
        }
    }
    #[must_use]
    pub fn agreement(&self) -> Agreement<'_> {
        match &self.state {
            State::JoiningAuthority(client) => match (client.config(), client.manifest()) {
                (Some(config), Some(manifest)) => Agreement::Settings(Settings {
                    players: config.players,
                    manifest,
                }),
                (Some(_), None) => Agreement::ReceivingSettings,
                _ => client
                    .waiting()
                    .map_or(Agreement::Connecting, |(joined, players)| {
                        Agreement::WaitingForPlayers { joined, players }
                    }),
            },
            State::JoiningCasual(setup) => match (setup.players(), setup.manifest()) {
                (Some(players), Some(manifest)) => {
                    Agreement::Settings(Settings { players, manifest })
                }
                _ if setup.connected() => Agreement::ReceivingSettings,
                _ => Agreement::Connecting,
            },
            _ => Agreement::Agreed,
        }
    }
    /// A successful fingerprint check consumes the joining state exactly once.
    /// # Errors
    /// Rejects mismatched content or a connection that already accepted its content.
    pub fn accept_content(self, definition: Arc<RaceDefinition>) -> Result<Self> {
        let state = match self.state {
            State::JoiningAuthority(mut client) => {
                client.provide_definition(definition)?;
                State::Authority(client)
            }
            State::JoiningCasual(mut setup) => {
                setup.provide_definition(definition)?;
                State::PreparingCasual(setup)
            }
            _ => return Err(Error::MatchChanged),
        };
        Ok(Self { state })
    }
    /// # Errors
    /// Reports protocol, content agreement, disconnect and simulation synchronization failures.
    pub fn poll(&mut self) -> Result<()> {
        let peer = match &mut self.state {
            State::JoiningAuthority(client) | State::Authority(client) => {
                client.poll()?;
                None
            }
            State::JoiningCasual(setup) => {
                setup.poll()?;
                None
            }
            State::PreparingCasual(setup) => {
                setup.poll()?;
                setup.take_peer()?
            }
            State::Casual(peer) => {
                peer.poll()?;
                None
            }
        };
        if let Some(peer) = peer {
            self.state = State::Casual(Box::new(peer));
        }
        Ok(())
    }
    /// # Errors
    /// Reports input transport, rollback, disconnect or desynchronization failures.
    pub fn advance(&mut self, input: Input) -> Result<bool> {
        match &mut self.state {
            State::Authority(client) => client.advance(input),
            State::Casual(peer) => peer.advance(input),
            _ => Ok(false),
        }
    }
    #[must_use]
    pub fn player(&self) -> Option<u8> {
        match &self.state {
            State::JoiningAuthority(client) | State::Authority(client) => client.player(),
            State::JoiningCasual(setup) | State::PreparingCasual(setup) => setup.player(),
            State::Casual(peer) => Some(peer.player()),
        }
    }
    #[must_use]
    pub fn ready(&self) -> bool {
        match &self.state {
            State::Authority(client) => client.started(),
            State::Casual(peer) => peer.started(),
            _ => false,
        }
    }
    #[must_use]
    pub fn session(&self) -> Option<&dyn SessionView> {
        match &self.state {
            State::Authority(client) => client.session().map(|s| s as &dyn SessionView),
            State::Casual(peer) => Some(peer.as_ref()),
            _ => None,
        }
    }
    #[must_use]
    pub fn diagnostics(&self) -> Option<Diagnostics> {
        match &self.state {
            State::Authority(client) => client.diagnostics(),
            State::Casual(peer) => Some(peer.diagnostics()),
            _ => None,
        }
    }
}
impl From<Peer> for Connection {
    fn from(peer: Peer) -> Self {
        Self {
            state: State::Casual(Box::new(peer)),
        }
    }
}

impl nfm_io::Ready for Connection {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        match &mut self.state {
            State::JoiningAuthority(client) | State::Authority(client) => client.poll_ready(cx),
            State::JoiningCasual(setup) | State::PreparingCasual(setup) => setup.poll_ready(cx),
            State::Casual(peer) => peer.poll_ready(cx),
        }
    }
}
