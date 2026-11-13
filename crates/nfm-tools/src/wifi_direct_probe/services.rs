//! Blocking native diagnostics run only in the CLI process. The game never
//! performs control-socket requests or polling on its renderer/I/O executor.
use nfm_nearby::{
    direct::{Advertisement, asp},
    wifi::p2p,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io,
    num::NonZeroU32,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    control_socket: PathBuf,
    protocol: u8,
    advertise: Option<Advertisement>,
}
impl Config {
    pub(super) fn validate(&self) -> crate::Result<()> {
        if !self.control_socket.is_absolute() {
            return Err("ASP control_socket must be an absolute interface-socket path".into());
        }
        if let Some(advertisement) = &self.advertise {
            if advertisement.protocol != self.protocol {
                return Err("ASP advertisement must use the requested protocol".into());
            }
            advertisement.service_info()?;
        }
        Ok(())
    }
}

struct Session {
    client: wpactrl::ClientAttached,
    // Every client gets its own directory: the library's PID-based socket names
    // must not collide with another diagnostic running in this process.
    _directory: tempfile::TempDir,
    advertisement: Option<NonZeroU32>,
    query: Option<String>,
}
impl Session {
    fn open(config: &Config) -> crate::Result<Self> {
        let directory = tempfile::tempdir()?;
        let client = wpactrl::Client::builder()
            .cli_path(directory.path())
            .ctrl_path(config.control_socket.as_path())
            .open()?
            .attach()?;
        let mut session = Self {
            client,
            _directory: directory,
            advertisement: None,
            query: None,
        };
        if let Some(advertisement) = &config.advertise {
            let id = loop {
                let mut bytes = [0; 4];
                getrandom::fill(&mut bytes)?;
                if let Some(id) = NonZeroU32::new(u32::from_ne_bytes(bytes)) {
                    break id;
                }
            };
            session.ok(&asp::register(id, advertisement)?)?;
            session.advertisement = Some(id);
        }
        let query = session.client.request(&asp::query(config.protocol))?;
        let query = query.trim();
        // Native request handle, not a service or game ID. Never pass arbitrary
        // daemon output back into a control command.
        if query.is_empty()
            || query.len() > 16
            || !query.bytes().all(|b| b.is_ascii_hexdigit())
            || u64::from_str_radix(query, 16)? == 0
        {
            return Err(
                "wpa_supplicant rejected ASP discovery (P2PS support may be absent)".into(),
            );
        }
        session.query = Some(query.into());
        Ok(session)
    }
    fn ok(&mut self, command: &str) -> crate::Result<()> {
        if self.client.request(command)?.trim() != "OK" {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "wpa_supplicant rejected the native ASP operation",
            )
            .into());
        }
        Ok(())
    }
    fn close(&mut self) -> crate::Result<()> {
        let mut result = Ok(());
        if let Some(query) = self.query.take() {
            result = self.ok(&format!("P2P_SERV_DISC_CANCEL_REQ {query}"));
        }
        if let Some(id) = self.advertisement.take() {
            let withdrawn = self.ok(&asp::unregister(id));
            if result.is_ok() {
                result = withdrawn;
            }
        }
        result
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Err(error) = self.close() {
            eprintln!("ASP discovery cleanup failed: {error}");
        }
    }
}

#[derive(Serialize)]
struct Report {
    services: Vec<Service>,
    malformed_responses: u64,
}
#[derive(Serialize)]
struct Service {
    address: String,
    advertisement_id: u32,
    status: u8,
    configuration_methods: u16,
    advertisement: Advertisement,
}

pub(super) fn run(config: &Config, duration: Duration) -> crate::Result<()> {
    let mut session = Session::open(config).map_err(|error|
        format!("Native ASP discovery unavailable: {error}. The configured supplicant interface socket must exist and permit access; no permission changes are made by this probe"))?;
    // Only NM starts the physical scan; never P2P_FIND, GroupAdd or global flush
    // through the supplemental socket. Its guard protects active P2P devices.
    let _discovery = nfm_runtime::block_on(p2p::Discovery::new())??;
    let start = Instant::now();
    let mut found = BTreeMap::new();
    let mut malformed_responses = 0_u64;
    while start.elapsed() < duration {
        // Bound work even if the event monitor receives an unrelated event flood.
        for _ in 0..256 {
            let Some(event) = session.client.recv()? else {
                break;
            };
            match asp::response(&event, config.protocol) {
                Ok(Some(value)) => {
                    let key = (value.address.clone(), value.advertisement_id);
                    if found.contains_key(&key) || found.len() < 64 {
                        found.insert(key, value);
                    }
                }
                Ok(None) => {}
                Err(_) => malformed_responses += 1,
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    session.close()?;
    let report = Report {
        services: found
            .into_values()
            .map(|value| Service {
                address: value.address,
                advertisement_id: value.advertisement_id.get(),
                status: value.status,
                configuration_methods: value.configuration_methods,
                advertisement: value.advertisement,
            })
            .collect(),
        malformed_responses,
    };
    print!("{}", toml::to_string_pretty(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixDatagram;

    #[test]
    fn native_socket_contract_cleans_up_only_its_own_query_and_announcement() {
        let directory = tempfile::tempdir().unwrap();
        let socket_path = directory.path().join("p2p-wlan0");
        let socket = UnixDatagram::bind(&socket_path).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let advertisement = Advertisement {
            id: 4,
            protocol: 42,
            title: "Local race".into(),
            port: 7000,
            players: 2,
            capacity: 7,
            racing: false,
        };
        let config = Config {
            control_socket: socket_path,
            protocol: 42,
            advertise: Some(advertisement.clone()),
        };
        let server = std::thread::spawn(move || {
            let mut id = None;
            for step in 0..5 {
                let mut buffer = [0; 1024];
                let (len, peer) = socket.recv_from(&mut buffer).unwrap();
                let command = std::str::from_utf8(&buffer[..len]).unwrap();
                let reply = match step {
                    0 => {
                        assert_eq!(command, "ATTACH");
                        "OK\n"
                    }
                    1 => {
                        id = Some(
                            NonZeroU32::new(
                                u32::from_str_radix(command.split(' ').nth(3).unwrap(), 16)
                                    .unwrap(),
                            )
                            .unwrap(),
                        );
                        assert_eq!(command, asp::register(id.unwrap(), &advertisement).unwrap());
                        "OK\n"
                    }
                    2 => {
                        assert_eq!(command, asp::query(42));
                        "abc\n"
                    }
                    3 => {
                        assert_eq!(command, "P2P_SERV_DISC_CANCEL_REQ abc");
                        "OK\n"
                    }
                    4 => {
                        assert_eq!(command, asp::unregister(id.unwrap()));
                        "OK\n"
                    }
                    _ => unreachable!(),
                };
                socket
                    .send_to(reply.as_bytes(), peer.as_pathname().unwrap())
                    .unwrap();
            }
        });
        let mut session = Session::open(&config).unwrap();
        session.close().unwrap();
        drop(session);
        server.join().unwrap();
    }

    #[test]
    fn query_failure_withdraws_the_already_registered_service() {
        let directory = tempfile::tempdir().unwrap();
        let socket_path = directory.path().join("p2p-wlan0");
        let socket = UnixDatagram::bind(&socket_path).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let config = Config {
            control_socket: socket_path,
            protocol: 42,
            advertise: Some(Advertisement {
                id: 4,
                protocol: 42,
                title: "Race".into(),
                port: 7000,
                players: 1,
                capacity: 7,
                racing: false,
            }),
        };
        let server = std::thread::spawn(move || {
            let mut id = String::new();
            for step in 0..4 {
                let mut buffer = [0; 1024];
                let (len, peer) = socket.recv_from(&mut buffer).unwrap();
                let command = std::str::from_utf8(&buffer[..len]).unwrap();
                let reply = match step {
                    0 => "OK\n",
                    1 => {
                        id = command.split(' ').nth(3).unwrap().into();
                        "OK\n"
                    }
                    2 => "FAIL\n",
                    3 => {
                        assert_eq!(command, format!("P2P_SERVICE_DEL asp {id}"));
                        "OK\n"
                    }
                    _ => unreachable!(),
                };
                socket
                    .send_to(reply.as_bytes(), peer.as_pathname().unwrap())
                    .unwrap();
            }
        });
        assert!(Session::open(&config).is_err());
        server.join().unwrap();
    }
}
