//! Linux ASP control messages; native discovery/provisioning stays in
//! `wpa_supplicant`. No group creation, WPS or IP configuration is performed here.
//!
//! Wire/event layout: `wpa_supplicant/p2p_supplicant_sd.c`,
//! `wpas_sd_p2ps_serv_response`; commands: `wpa_supplicant/ctrl_iface.c`.
use super::{Advertisement, MAX_SERVICE_INFO, service_name};
use std::{io, num::NonZeroU32};

/// Register an announcement without automatically accepting provisioning.
/// The caller owns this advertisement ID and must delete it on shutdown.
/// # Errors
/// Rejects invalid native discovery metadata.
pub fn register(id: NonZeroU32, advertisement: &Advertisement) -> io::Result<String> {
    // 0: explicit provisioning response required; 1: available service;
    // 0x1000: P2PS default configuration method, not legacy WPS pushbutton.
    // ServiceInfo's ASCII envelope requires no control-interface escaping.
    Ok(format!(
        "P2P_SERVICE_ADD asp 0 {id:x} 1 1000 {} svc_info='{}'",
        service_name(advertisement.protocol),
        advertisement.service_info()?
    ))
}

#[must_use]
pub fn unregister(id: NonZeroU32) -> String {
    format!("P2P_SERVICE_DEL asp {id:x}")
}

/// Register a native service query. Scan ownership remains with `NetworkManager`.
#[must_use]
pub fn query(protocol: u8) -> String {
    format!(
        "P2P_SERV_DISC_REQ 00:00:00:00:00:00 asp 1 {}",
        service_name(protocol)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub address: String,
    pub advertisement_id: NonZeroU32,
    /// ASP wire status; deliberately not a cast of `WinRT`'s service-status enum.
    pub status: u8,
    pub configuration_methods: u16,
    pub advertisement: Advertisement,
}

/// Decode a native ASP response using the same `ServiceInfo` as the Windows API.
/// Unrelated control events and other games/versions are ignored.
/// # Errors
/// Rejects malformed ASP responses and untrusted discovery metadata.
pub fn response(event: &str, protocol: u8) -> io::Result<Option<Found>> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    if event.len() > MAX_SERVICE_INFO + 192 {
        return Err(invalid());
    }
    let event = event.trim_end_matches('\n');
    let event = if let Some(priority) = event.strip_prefix('<') {
        let (level, event) = priority.split_once('>').ok_or_else(invalid)?;
        level.parse::<u8>().map_err(|_| invalid())?;
        event
    } else {
        event
    };
    let Some(body) = event.strip_prefix("P2P-SERV-ASP-RESP ") else {
        return Ok(None);
    };
    let mut fields = body.splitn(7, ' ');
    let mut next = || fields.next().filter(|f| !f.is_empty()).ok_or_else(invalid);
    let address = next()?;
    let octets: Vec<_> = address.split(':').collect();
    if octets.len() != 6 || octets.iter().any(|s| s.len() != 2) {
        return Err(invalid());
    }
    let octets: Vec<_> = octets
        .into_iter()
        .map(|s| u8::from_str_radix(s, 16))
        .collect::<Result<_, _>>()
        .map_err(|_| invalid())?;
    if octets[0] & 1 != 0 || octets.iter().all(|b| *b == 0) {
        return Err(invalid());
    }
    let _transaction = u8::from_str_radix(next()?, 16).map_err(|_| invalid())?;
    let advertisement_id =
        NonZeroU32::new(u32::from_str_radix(next()?, 16).map_err(|_| invalid())?)
            .ok_or_else(invalid)?;
    let status = u8::from_str_radix(next()?, 16).map_err(|_| invalid())?;
    let configuration_methods = u16::from_str_radix(next()?, 16).map_err(|_| invalid())?;
    if next()? != service_name(protocol) {
        return Ok(None);
    }
    let info = next()?
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .ok_or_else(invalid)?;
    Ok(Some(Found {
        address: address.to_ascii_uppercase(),
        advertisement_id,
        status,
        configuration_methods,
        advertisement: Advertisement::from_service_info(info.as_bytes(), protocol)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn announcement() -> Advertisement {
        Advertisement {
            id: 4,
            protocol: 42,
            title: "Local race".into(),
            port: 7000,
            players: 2,
            capacity: 7,
            racing: false,
        }
    }
    #[test]
    fn windows_service_info_and_linux_native_event_share_one_wire_format() {
        let a = announcement();
        let info = a.service_info().unwrap();
        // Independent postcard + base64 golden; includes the native game version.
        assert_eq!(info, "nfm:BCoKTG9jYWwgcmFjZdg2AgcA");
        let command = register(NonZeroU32::new(0xab).unwrap(), &a).unwrap();
        assert_eq!(
            command,
            format!(
                "P2P_SERVICE_ADD asp 0 ab 1 1000 org.needformadness.casual.v42 svc_info='{info}'"
            )
        );
        let event = format!(
            "<3>P2P-SERV-ASP-RESP 02:ab:cd:00:00:01 1 ab 1 1000 {} '{info}'\n",
            service_name(42)
        );
        let found = response(&event, 42).unwrap().unwrap();
        assert_eq!(found.advertisement, a);
        assert_eq!(found.advertisement_id.get(), 0xab);
        assert_eq!(found.address, "02:AB:CD:00:00:01");
        assert!(response(&event, 43).unwrap().is_none());
        assert_eq!(unregister(found.advertisement_id), "P2P_SERVICE_DEL asp ab");
    }
    #[test]
    fn metadata_survives_quoted_utf8_control_interfaces_without_escaping() {
        let a = Advertisement {
            title: "夏 ' \\".into(),
            ..announcement()
        };
        let info = a.service_info().unwrap();
        assert!(
            info.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_:".contains(&b))
        );
        assert_eq!(
            Advertisement::from_service_info(info.as_bytes(), 42).unwrap(),
            a
        );
        for bytes in [
            b"nfm:AAAA=".as_slice(),
            b"nfm:\0",
            b"nfm:\xff",
            b"other:BCo",
        ] {
            assert!(Advertisement::from_service_info(bytes, 42).is_err());
        }
        assert!(Advertisement::from_service_info(&vec![b'a'; MAX_SERVICE_INFO + 1], 42).is_err());
        let a = Advertisement {
            title: "夏".repeat(64),
            ..announcement()
        };
        assert!(a.service_info().unwrap().len() <= MAX_SERVICE_INFO);
    }
    #[test]
    fn corrupt_native_events_never_become_joinable_rooms() {
        let good = format!(
            "P2P-SERV-ASP-RESP 02:00:00:00:00:01 1 a 1 1000 {} '{}'",
            service_name(42),
            announcement().service_info().unwrap()
        );
        for bad in [
            good.replace("02:00", "03:00"),
            good.replace(" 1 a ", " 1 0 "),
            good.replace(" 1000 ", " 10000 "),
            good.replace("nfm:", "bad:"),
            format!("{good} trailing"),
            "P2P-SERV-ASP-RESP ".into(),
        ] {
            assert!(response(&bad, 42).is_err(), "{bad}");
        }
        assert!(
            response("<3>P2P-DEVICE-FOUND ignored", 42)
                .unwrap()
                .is_none()
        );
    }
}
