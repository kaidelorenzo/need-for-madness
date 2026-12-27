//! Windows autonomous Wi-Fi Direct group with ordinary WPA2 station access.
use std::{io, net::Ipv4Addr};

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(super) use windows::start;

// Windows assigns the group owner's address. Never assume a fixed gateway
// or offer an address on the host's existing wireless network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Address {
    adapter: u128,
    ip: Ipv4Addr,
}

fn group_address(before: &[Address], now: &[Address]) -> io::Result<Option<Address>> {
    let mut candidates = now.iter().filter(|entry| {
        entry.ip.is_private()
            && !before
                .iter()
                .any(|old| old.adapter == entry.adapter || old.ip == entry.ip)
    });
    let first = candidates.next().copied();
    if candidates.next().is_some() {
        return Err(io::Error::other(
            "Cannot identify the Wi-Fi hotspot among multiple new networks",
        ));
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_for_a_distinct_private_group_address() {
        let lan = Address {
            adapter: 1,
            ip: "192.168.137.1".parse().unwrap(),
        };
        let group = Address {
            adapter: 2,
            ip: "192.168.49.1".parse().unwrap(),
        };
        let pending = Address {
            ip: "169.254.2.1".parse().unwrap(),
            ..group
        };
        assert_eq!(group_address(&[lan], &[lan, pending]).unwrap(), None);
        assert_eq!(group_address(&[lan], &[lan, group]).unwrap(), Some(group));
        assert!(group_address(&[], &[lan, group]).is_err());
        assert_eq!(
            group_address(
                &[lan],
                &[Address {
                    ip: group.ip,
                    ..lan
                }]
            )
            .unwrap(),
            None
        );
        assert_eq!(
            group_address(
                &[lan],
                &[Address {
                    ip: lan.ip,
                    ..group
                }]
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn each_session_has_a_fresh_wpa2_key_even_when_reusing_the_radio() {
        let first = crate::bootstrap::Credentials::generate(123).unwrap();
        let next = crate::bootstrap::Credentials::generate(123).unwrap();
        first.validate().unwrap();
        next.validate().unwrap();
        assert_eq!(first.ssid, next.ssid);
        assert_ne!(first.password, next.password);
    }
}
