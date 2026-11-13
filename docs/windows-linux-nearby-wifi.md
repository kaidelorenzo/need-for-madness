# Windows–Linux nearby Wi-Fi investigation

Checked 2026-11-13 against the upstream revisions linked below. These findings
come from API documentation and source inspection, not radio interoperability
tests. The existing adapters' simulated-service tests do not qualify these paths.

## Requirements

Create or join an offline game from inside the application; no router or manual
network-settings workflow. A room should admit the normal eight participants,
including later arrivals, without renegotiating away existing connections. The
network's lifetime must be explicit. The logical lobby host is separate from the
physical network owner. Native permission/consent prompts are acceptable.

The standard specifies capabilities that particular OS APIs and drivers may not
expose. An eight-player game limit is not proof that a Wi-Fi adapter supports eight
associated devices or forwarding between all of them.

## What existing implementations establish

**NetworkManager supports Wi-Fi Direct.** GNOME Network Displays creates a
`wifi-p2p` profile and activates it through `AddAndActivateConnection2`, using
native discovery and automatic IP configuration. It is a concrete application
pattern for connecting to a selected display. It does not demonstrate arbitrary
multi-player group hosting or additional-client admission.

**Windows has a simpler connection API than our ASP implementation.** Microsoft's
basic Wi-Fi Direct sample supports advertisement, explicit pairing, incoming
connection approval, endpoint lookup, retained connections to multiple devices,
and autonomous group ownership. Its optional legacy-client mode exposes an SSID
and passphrase for ordinary Wi-Fi clients. Neither discovery nor native connection
formation requires our game to use `WiFiDirectServiceSession`/ASP.

**Replacing ASP does not eliminate all NetworkManager limitations.** Current NM:

- Requires a selected peer in `NMSettingWifiP2P`; it has no equivalent to the
  Windows autonomous-owner flag in that setting.
- Sends native `Connect` with `join=false`, no `auto_join`, and group-owner
  intent 7. The native supplicant exposes separate join/auto-join controls; its
  explicit join branch is not selected by those NM arguments. This is a reason
  to investigate enrollment, not a claim that every hardware/peer combination
  necessarily fails.
- Associates the active connection with that selected peer. If it ceases to be
  joined, NM schedules a five-second timeout and fails the connection. When Linux
  is the group owner, the original client's departure can therefore affect the
  group independently of the logical lobby host.
- Exposes device identity and Wi-Fi Display IEs in discovered peers, but not a
  general application-IE property. Windows' sample exposes custom IEs through
  `System.Devices.WiFiDirect.InformationElements`. Matching room discovery needs
  its own supported boundary; physical device discovery is not a room catalogue.

These are separate issues from the ASP provisioning/adoption gap. Sharing the
announcement format does not solve them. A discovery-only supplement cannot
change connection lifetime rules inside NM.

**Taking over an adapter is an established but invasive alternative.**
MiracleCast spawns its own supplicant and documents stopping NetworkManager and
the system supplicant. It demonstrates the extra network-management ownership
involved, rather than a drop-in application library that completes our NM path.
We should not adopt its system-wide shutdown workflow for this game.

LocalSend, by comparison, advertises operation over an existing local network.
Offline LAN discovery is useful but does not establish routerless network creation.

## Recommended deployable route

Extend the existing **Wi-Fi via Bluetooth** mode across Windows and Linux first:

| Operation | Windows | Linux |
| --- | --- | --- |
| Discover games and exchange setup details | Native BLE GATT client/server | BlueZ/BlueR GATT client/server |
| Create the temporary network | Basic Wi-Fi Direct autonomous owner with legacy clients enabled | Existing NetworkManager WPA2 hotspot lease |
| Associate with either host | Native ordinary Wi-Fi association | Existing NetworkManager Wi-Fi association |
| Run the room and race | Existing TCP/UDP lobby, content transfer and casual rollback | Same |

This is **hosted Wi-Fi**: Linux's AP is not a native P2P group, and an ordinary
Wi-Fi client joining a Windows Direct-owned AP is a legacy client. Keep the
existing honest mode label instead of calling every path native Wi-Fi Direct.
Windows' access-point mode here provides local application connectivity; it is
not a requirement for internet sharing or enabling Windows Mobile Hotspot.

GATT is a proposed common setup transport because Windows' public APIs do not
provide the Linux LE L2CAP interface used by our existing Bluetooth implementation.
Microsoft provides a native GATT client/server sample. Windows support and the
Linux GATT setup service still need implementation; the existing Linux L2CAP
bootstrap is not already interoperable with them.

BLE discovery publishes room identity and status, not Wi-Fi credentials. Exchange
ephemeral credentials and the endpoint only over an approved encrypted setup
connection, then use the existing game handshake to validate the selected room.
Later players associate with the same AP. Native OS adapters own association,
addressing and teardown; we do not introduce a DHCP server or radio-ownership
daemon. Keep using the existing libraries and native API bindings.

When Bluetooth is unavailable, a separate hosted-Wi-Fi fallback can scan for a
recognizable game SSID and accept the Wi-Fi password/join information inside the
game. Microsoft's WiFiScan sample covers ordinary discovery and association.
This needs an explicit credential-entry/transfer design: public discovery must
not reveal a private network password. It trades automatic BLE setup for an
in-game join step, while still avoiding manual system-settings navigation.
It also remains hosted Wi-Fi, rather than resolving native P2P API gaps.

The physical AP owner must remain for that network to exist. Passing lobby-host
controls to another player does not move the AP. Owner loss requires network
recreation and rediscovery before the existing room-recovery protocol can run;
that recovery is additional work, not something the current lobby migration
already guarantees for an offline radio group.

## Status of genuine Wi-Fi Direct

Keep it a separate investigation. Basic Windows APIs are the right candidate
for removing our unnecessary ASP connection dependency, but do not replace the
working Windows path on the strength of a two-device API comparison alone.

The prerequisite proof is: form a group, admit a third participant, remove the
first client while keeping the group alive, and join another participant. Check
both Linux and Windows as owner, actual peer-to-peer traffic and native teardown.
Linux virtual radios can exercise the Linux stack; cross-OS and driver behavior
still require physical qualification later. Mocks can test our sequencing and
cleanup, but cannot prove absent OS features or radio forwarding capabilities.

If native P2P groups on both platforms, without Bluetooth, remain a hard
requirement, we need a supported solution for NM's hosting, enrollment and group
lifetime controls. Possible work includes an upstream NM extension or a separate
backend with explicit adapter ownership. Neither is selected or implemented.
The earlier helper-versus-patched-NM question was premature and is superseded by
this investigation; no adapter takeover is authorized merely by this document.

## Sources

- [Microsoft basic Wi-Fi Direct sample](https://github.com/microsoft/Windows-universal-samples/tree/4eb2fcb499c5bc549e918920cfd2b64396a650d9/Samples/WiFiDirect), especially `Scenario1_Advertiser.xaml.cs` and `Scenario2_Connector.xaml.cs`. The sample also places native pairing/`FromIdAsync` work on the UI thread; a Rust adapter must resolve its desktop consent/threading requirements before putting all calls on the I/O executor.
- [Microsoft legacy-client settings](https://learn.microsoft.com/en-us/uwp/api/windows.devices.wifidirect.wifidirectlegacysettings): ordinary-client access, SSID/password, and conflict with Mobile Hotspot.
- [Microsoft BLE client/server sample](https://github.com/microsoft/Windows-universal-samples/tree/4eb2fcb499c5bc549e918920cfd2b64396a650d9/Samples/BluetoothLE).
- [Microsoft ordinary Wi-Fi scanning/association sample](https://github.com/microsoft/Windows-universal-samples/tree/4eb2fcb499c5bc549e918920cfd2b64396a650d9/Samples/WiFiScan).
- [GNOME P2P connection](https://github.com/GNOME/gnome-network-displays/blob/da8f4de9e87c64c37cb2d70720d876c2b4045f98/src/nd-wfd-p2p-sink.c): `firewall_ready`, `AddAndActivateConnection2`.
- [NM P2P settings](https://github.com/NetworkManager/NetworkManager/blob/62c8e8b2caebbb86182c79223c0109048eac154e/src/libnm-core-impl/nm-setting-wifi-p2p.c): required peer and available properties.
- [NM connection parameters](https://github.com/NetworkManager/NetworkManager/blob/62c8e8b2caebbb86182c79223c0109048eac154e/src/core/supplicant/nm-supplicant-interface.c): `nm_supplicant_interface_p2p_connect`.
- [NM group lifetime](https://github.com/NetworkManager/NetworkManager/blob/62c8e8b2caebbb86182c79223c0109048eac154e/src/core/devices/wifi/nm-device-wifi-p2p.c): `check_connection_peer_joined`, `update_disconnect_on_connection_peer_missing`, `disconnect_on_connection_peer_missing_cb`.
- [Native supplicant Connect handler](https://github.com/greearb/hostap-ct/blob/c0ba42541b715aa3166648b85f97a064dbdd1651/wpa_supplicant/dbus/dbus_new_handlers_p2p.c): independent `join`/`auto_join` options and their defaults.
- [Native supplicant connection branches](https://github.com/greearb/hostap-ct/blob/c0ba42541b715aa3166648b85f97a064dbdd1651/wpa_supplicant/p2p_supplicant.c): `wpas_p2p_connect`.
- [MiracleCast requirements and setup](https://github.com/albfan/miraclecast#steps-to-use-it-as-sink).
- [LocalSend scope](https://github.com/localsend/localsend#about): existing local-network communication.
