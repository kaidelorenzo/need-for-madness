//! Actual native-network qualification, independent of rendering or game rules.
use nfm_nearby::wifi::p2p;
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::{
    path::Path,
    time::{Duration, Instant},
};
mod services;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    peer: Option<String>,
    #[serde(default)]
    mode: p2p::ConnectMode,
    #[serde(default = "scan_default")]
    scan_seconds: u32,
    #[serde(default = "hold_default")]
    hold_seconds: u32,
    /// Optional native ASP service discovery. This does not provision a group.
    asp: Option<services::Config>,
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
        if config.asp.is_some() && config.peer.is_some() {
            return Err("ASP discovery cannot be combined with legacy PBC peer activation".into());
        }
        if config.mode == p2p::ConnectMode::JoinExisting && config.peer.is_none() {
            return Err("join_existing requires a peer".into());
        }
        if let Some(asp) = &config.asp {
            asp.validate()?;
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
    if let Some(asp) = &config.asp {
        return services::run(asp, Duration::from_secs(u64::from(config.scan_seconds)));
    }
    nfm_runtime::block_on(observe(config))?
}
async fn observe(config: Config) -> crate::Result<()> {
    config.mode.require_supported()?;
    let discovery = p2p::Discovery::new()
        .await
        .map_err(|error| format!("NetworkManager Wi-Fi Direct discovery failed: {error}"))?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(u64::from(config.scan_seconds)) {
        nfm_runtime::sleep(Duration::from_millis(250)).await;
    }
    let peers = discovery.peers().await?;
    let mut report = Report {
        peers: peers
            .iter()
            .map(|peer| Peer {
                name: peer.name().into(),
                address: peer.address().into(),
            })
            .collect(),
        local_address: None,
    };
    let lease = if let Some(address) = config.peer {
        let peer = peers.iter().find(|peer| peer.address().eq_ignore_ascii_case(&address))
            .ok_or("Requested peer was not discovered; check its P2P device address and that discovery is running on both devices")?;
        Some(peer.connect(config.mode).await?)
    } else {
        None
    };
    let result: crate::Result<()> = async {
        if let Some(lease) = &lease {
            report.local_address = Some(lease.local_address().await?.to_string());
        }
        writeln!(std::io::stdout(), "{}", toml::to_string_pretty(&report)?)?;
        if lease.is_some() {
            nfm_runtime::sleep(Duration::from_secs(u64::from(config.hold_seconds))).await;
        }
        Ok(())
    }
    .await;
    if let Some(lease) = lease {
        lease.close().await;
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bad_probe_configs_are_rejected_before_touching_the_system_bus() {
        assert!(Config::parse("").unwrap().peer.is_none());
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
            assert!(Config::parse(text).is_err());
        }
        assert!(
            Config::parse(include_str!(
                "../../../examples/networking/wifi-direct-services-probe.toml"
            ))
            .is_ok()
        );
    }
}
