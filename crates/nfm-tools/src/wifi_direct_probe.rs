//! Actual native-network qualification, independent of rendering or game rules.
use nfm_nearby::direct::linux as p2p;
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::{
    path::Path,
    time::{Duration, Instant},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    interface: String,
    #[serde(default)]
    host: bool,
    peer: Option<String>,
    #[serde(default)]
    mode: p2p::ConnectMode,
    #[serde(default = "scan_default")]
    scan_seconds: u32,
    #[serde(default = "hold_default")]
    hold_seconds: u32,
}
fn scan_default() -> u32 {
    4
}
fn hold_default() -> u32 {
    60
}
impl Config {
    fn parse(text: &str) -> crate::Result<Self> {
        let config: Self = toml::from_str(text)?;
        if !(1..=10).contains(&config.scan_seconds) || !(1..=300).contains(&config.hold_seconds) {
            return Err("scan_seconds must be 1–10 and hold_seconds must be 1–300".into());
        }
        if config.host && config.peer.is_some() {
            return Err("host and peer are mutually exclusive".into());
        }
        if config.mode == p2p::ConnectMode::JoinExisting && config.peer.is_none() {
            return Err("join_existing requires a peer".into());
        }
        Ok(config)
    }
}
#[derive(Serialize)]
struct Report {
    #[serde(skip_serializing_if = "Option::is_none")]
    local_address: Option<String>,
    peers: Vec<Peer>,
}
#[derive(Serialize)]
struct Peer {
    name: String,
    address: String,
}
pub(super) fn run(path: &Path) -> crate::Result<()> {
    let config = Config::parse(&std::fs::read_to_string(path)?)?;
    nfm_runtime::block_on(observe(config))?
}
async fn observe(config: Config) -> crate::Result<()> {
    let radio = p2p::Radio::open(&config.interface).await?;
    radio.find().await?;
    let start = Instant::now();
    let mut peers = Vec::new();
    while start.elapsed() < Duration::from_secs(u64::from(config.scan_seconds)) {
        peers = radio.peers().await?;
        if config.peer.as_ref().is_some_and(|address| {
            peers
                .iter()
                .any(|p| p.address().eq_ignore_ascii_case(address))
        }) {
            break;
        }
        nfm_runtime::sleep(Duration::from_millis(50)).await;
    }
    let mut report = Report {
        peers: peers
            .iter()
            .map(|p| Peer {
                name: p.name().into(),
                address: p.address().into(),
            })
            .collect(),
        local_address: None,
    };
    let group = if config.host {
        Some(radio.host().await?)
    } else if let Some(address) = config.peer {
        let peer = peers
            .into_iter()
            .find(|p| p.address().eq_ignore_ascii_case(&address))
            .ok_or("Requested peer was not discovered")?;
        Some(radio.connect(peer, config.mode).await?)
    } else {
        radio.close().await;
        None
    };
    let result: crate::Result<()> = async {
        let mut enrollment = if config.host {
            Some(
                group
                    .as_ref()
                    .ok_or("Missing host group")?
                    .enrollment()
                    .await?,
            )
        } else {
            None
        };
        if let Some(group) = &group {
            report.local_address = Some(group.endpoint(0).await?.to_string());
            if config.host {
                group.admit().await?;
            }
        }
        writeln!(std::io::stdout(), "{}", toml::to_string_pretty(&report)?)?;
        if let Some(group) = &group {
            let until = Instant::now() + Duration::from_secs(u64::from(config.hold_seconds));
            if let Some(enrollment) = &mut enrollment {
                while Instant::now() < until {
                    let complete = Box::pin(enrollment.next());
                    let deadline = Box::pin(nfm_runtime::sleep(
                        until.saturating_duration_since(Instant::now()),
                    ));
                    match futures::future::select(complete, deadline).await {
                        futures::future::Either::Left((result, _)) => {
                            result?;
                            group.admit().await?;
                        }
                        futures::future::Either::Right(_) => break,
                    }
                }
            } else {
                nfm_runtime::sleep(until.saturating_duration_since(Instant::now())).await;
            }
        }
        Ok(())
    }
    .await;
    if let Some(group) = group {
        group.close().await;
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bad_probe_configs_are_rejected_before_touching_the_system_bus() {
        assert!(Config::parse("interface = 'wlan0'").unwrap().peer.is_none());
        for text in [
            "scan_seconds = 0",
            "scan_seconds = 11",
            "hold_seconds = 0",
            "hold_seconds = 301",
            "change_network_manager = true",
            "mode = 'join_existing'",
            "mode = 'guess_from_ip'",
            "[asp]\ncontrol_socket = 'relative'\nprotocol = 144",
            "peer = '02:00:00:00:00:01'\n[asp]\ncontrol_socket = '/run/wpa_supplicant/p2p0'\nprotocol = 144",
        ] {
            assert!(Config::parse(&format!("interface = 'wlan0'\n{text}")).is_err());
        }
        assert!(
            Config::parse(include_str!(
                "../../../examples/networking/wifi-direct-probe.toml"
            ))
            .is_ok()
        );
    }
}
