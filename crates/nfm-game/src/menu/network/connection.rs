//! Own one address-entry attempt or its connected stream until handoff.
//! Editing/leaving cancels the attempt; consumers take the stream exactly once.
use super::{Action, Choice, NetworkMenu, Page};
use bevy::prelude::MessageWriter;
use std::net::SocketAddr;

#[derive(Default)]
pub(super) enum Connection {
    #[default]
    Idle,
    Pending(PendingConnection),
    Ready {
        input: String,
        choice: Choice,
        stream: nfm_net::link::Stream,
    },
}
pub(super) struct PendingConnection {
    input: String,
    choice: Choice,
    attempt: nfm_net::address::Connecting,
}

impl NetworkMenu {
    fn endpoint(&self) -> nfm_net::Result<nfm_net::address::Address> {
        let port = if self.choice == Choice::Server {
            nfm_config::Server::default().bind.port()
        } else {
            nfm_net::lobby::DEFAULT_PORT
        };
        nfm_net::address::Address::parse(&self.address, port)
    }
    pub fn can_join(&self) -> bool {
        matches!(
            self.choice,
            Choice::Server | Choice::JoinCasual | Choice::SpectateCasual
        ) && !self.connecting()
            && self.endpoint().is_ok()
    }
    pub fn connect_discovered(
        &mut self,
        addresses: Vec<SocketAddr>,
        spectating: bool,
        local: Option<SocketAddr>,
    ) -> nfm_net::Result<()> {
        let first = *addresses
            .first()
            .ok_or(nfm_net::Error::Setup("no discovered address"))?;
        self.choice = if spectating {
            Choice::SpectateCasual
        } else {
            Choice::JoinCasual
        };
        self.address = first.to_string();
        self.connection = Connection::Pending(PendingConnection {
            input: self.address.clone(),
            choice: self.choice,
            attempt: nfm_net::address::Connecting::candidates_from(addresses, local)?,
        });
        Ok(())
    }
    pub fn connect_native(
        &mut self,
        hub: nfm_net::nearby::Hub,
        address: nfm_net::NativeAddress,
        spectating: bool,
    ) -> nfm_net::Result<()> {
        self.choice = if spectating {
            Choice::SpectateCasual
        } else {
            Choice::JoinCasual
        };
        self.address = address.to_string();
        self.connection = Connection::Pending(PendingConnection {
            input: self.address.clone(),
            choice: self.choice,
            attempt: nfm_net::address::Connecting::on_network(
                nfm_net::link::Network::Nearby(hub),
                address.into(),
            )?,
        });
        Ok(())
    }
    pub fn connecting(&self) -> bool {
        matches!(self.connection, Connection::Pending(_))
    }
    pub fn cancel_connection(&mut self) {
        self.connection = Connection::Idle;
    }
    pub fn join_address(&self) -> nfm_net::Result<nfm_net::link::Route> {
        if let Some(address) = self.connected_address() {
            return Ok(address);
        }
        if let nfm_net::address::Address::Socket(address) = self.endpoint()? {
            return Ok(address.into());
        }
        self.connected_address()
            .ok_or(nfm_net::Error::Setup("hostname has not been connected"))
    }
    pub fn connected_address(&self) -> Option<nfm_net::link::Route> {
        match &self.connection {
            Connection::Ready {
                input,
                choice,
                stream,
            } if input == &self.address && *choice == self.choice => stream.peer_addr().ok(),
            _ => None,
        }
    }
    /// Return true once the entered endpoint is ready for connection.
    pub fn prepare_connection(&mut self) -> nfm_net::Result<bool> {
        if self.join_address().is_ok() {
            return Ok(true);
        }
        if !self.connecting() {
            self.connection = Connection::Pending(PendingConnection {
                input: self.address.clone(),
                choice: self.choice,
                attempt: self.endpoint()?.connect()?,
            });
        }
        Ok(false)
    }
    pub(super) fn poll_connection(&mut self, page: Page, actions: &mut MessageWriter<Action>) {
        let Connection::Pending(pending) = &mut self.connection else {
            return;
        };
        if !matches!(page, Page::Address | Page::NearbyConnecting)
            || pending.input != self.address
            || pending.choice != self.choice
        {
            self.cancel_connection();
            return;
        }
        let Some(result) = pending.attempt.poll() else {
            return;
        };
        let Connection::Pending(pending) = std::mem::take(&mut self.connection) else {
            unreachable!("polled pending connection")
        };
        match result {
            Ok(stream) => {
                if page == Page::NearbyConnecting {
                    bevy::log::info!("Nearby lobby stream opened");
                }
                self.connection = Connection::Ready {
                    input: pending.input,
                    choice: pending.choice,
                    stream,
                };
                actions.write(Action::Connected);
            }
            Err(error) => {
                if page == Page::NearbyConnecting {
                    bevy::log::warn!(%error, "Nearby lobby connection failed");
                }
                self.error = Some(format!("Cannot connect: {error}"));
            }
        }
    }

    pub(super) fn take_connection(&mut self) -> Option<nfm_net::link::Stream> {
        self.connected_address()?;
        match std::mem::take(&mut self.connection) {
            Connection::Ready { stream, .. } => Some(stream),
            _ => unreachable!("validated ready connection"),
        }
    }
}
