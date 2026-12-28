# Windows–Linux nearby Wi-Fi investigation

Decision updated 2026-11-13: Bluetooth now uses a common BLE GATT bearer across
Windows, Linux and macOS. Linux Wi-Fi Direct uses a directly owned wpa_supplicant
backend, with NetworkManager handing off only the selected radio. NetworkManager
remains the normal Wi-Fi/hotspot backend. The Linux menu now uses an optional
[polkit helper](../packaging/fedora/README.md). Windows basic-P2P alignment remains pending. The experiments
below explain that decision.

Checked 2026-11-13 against the upstream revisions linked below, followed by real
Linux-stack experiments with three virtual radios. This is not physical-radio
or Windows–Linux interoperability qualification. Mock service tests alone do not
qualify these paths.

## Requirements

Create or join an offline game from inside the application; no router or manual
network-settings workflow. The initial target is simple local group play:

- Form the group and admit participants in the lobby, before starting the race.
- Lock the participant list for the race; mid-race arrivals and new spectators
  can wait for a later lobby.
- Keep the same group through the race and restarts. Re-forming it between races
  is acceptable when membership changes.
- A disconnect does not require seamless radio-network migration. Continue only
  if the carrier and game session can support the remaining group; otherwise
  report the loss and return to discovery/group setup.
- Accept that losing the physical owner, or NM's selected peer, can require
  re-forming the group. Logical lobby-host transfer does not migrate the radio.

The target remains up to eight participants, subject to native hardware limits.
Native permission/consent prompts are acceptable. These reduced requirements
apply to the proposed radio-group lifecycle, rather than removing existing LAN
or server-room joining/spectating features.

The standard specifies capabilities that particular OS APIs and drivers may not
expose. An eight-player game limit is not proof that a Wi-Fi adapter supports eight
associated devices or forwarding between all of them.

## Native Linux results under the reduced requirements

An isolated QEMU/TCG guest ran Debian's Linux 6.12.116, NetworkManager 1.52.1 and
wpa_supplicant 2.10 with three `mac80211_hwsim` radios. The guest had no external
network interface. This works even though the cloud host cannot load radio
modules: software emulation provides a separate kernel with its own modules.

| Scenario | Observation |
| --- | --- |
| Actual Rust probe forms a new group through NM | Activated, became GO and read its real native IP configuration |
| A third participant joins through explicit native WPS enrollment | Both original and new participants remained associated; NM stayed active |
| Wireless delivery between owner and clients, and client to client | Passed using uniquely tagged Ethernet frames through the radio interfaces |
| Rust probe exits normally | NM-owned activation was withdrawn and native lease cleanup completed |
| Stock NM joins an already-running autonomous group | Activation failed at the daemon's approximately 45-second supplicant timeout |
| Explicit native join against the same running group | Association and wireless delivery succeeded |
| Controlled experiment changes only NM's native `Connect.join` argument to true | NM became a client, obtained DHCP configuration and exchanged frames with the GO and another client |

The last experiment used temporary call instrumentation confined to the guest,
preserving NM's real activation/IP/state machinery. **It is not a shipping
workaround, an app configuration setting, or an upstream fix already installed.**
It isolates a missing connection-mode choice. Always forcing `join=true` would
be wrong for initial negotiation; an eventual NM API must distinguish forming a
group from joining one. Current upstream NM still hard-codes false.

The controlled call kept the peer path, WPS method `pbc`, `persistent=false`,
group-owner intent 7, completion callback and cancellation arguments unchanged.
Only `Connect`'s `join` boolean changed. A supported implementation would need
an actual NM profile/API property, validation, daemon forwarding and tests for
both modes. Merely inserting an unknown property into our Rust profile cannot
enable it on today's daemon.

The newer native `auto_join` option is not a universal shortcut either: this
guest's wpa_supplicant 2.10 rejected that D-Bus argument. The supported explicit
`join` argument succeeded. Version and native API support must be checked before
proposing an upstream change.

The owner-side enrollment test used a separate native WPS command; it does not
prove NM exposes an additional-client admission method. A narrow discovery/WPS
supplement is worth investigating under fixed membership, without assuming it
must own association, DHCP or the adapter. Normal-user permission/ownership
checks for such a supplement remain unresolved.

[Reusable stock-stack lab](../crates/nfm-nearby/tests/native_wifi_direct/README.md)
exercises the actual Rust probe, group formation, third-participant enrollment,
frame delivery, cleanup, and the stock-join/explicit-join comparison. It includes
no call instrumentation or modified daemon. Raw participant supplicants are
test controls, not already-complete instances of the game client. Same-namespace
IP sockets could bypass the radios through loopback, so the wireless checks
deliberately use Ethernet frames and do not claim end-to-end game UDP testing.

These results narrow the outstanding native work: existing-group join selection,
incoming discovery/admission, and permissions. Fixed membership makes the selected
peer lifetime restriction acceptable for the first version, provided loss is
reported and group re-creation is explicit. Three radios do not qualify eight
devices, Windows interoperability or physical driver behavior.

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

For deployment on unmodified OS networking stacks, extending the existing
**Wi-Fi via Bluetooth** mode remains the clearest fallback. The virtual-radio
results make native P2P a narrower investigation than the earlier suggestion of
adapter takeover, but do not expose the missing NM join setting to applications:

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

GATT is now the common setup and Bluetooth-only bearer. Windows does not expose
the Linux/macOS LE L2CAP stream API. All desktop adapters instead share a GATT
service and acknowledged writes, using `bluest` for central operations and small
native servers. Physical cross-platform qualification remains.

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

For the simplified first version, the prerequisite proof is: form a group, admit
a third participant in the lobby, exchange game traffic, and preserve the group
through a race/restart. Removing the first client while keeping the group alive
and admitting replacements is deferred; a clean failure/re-form flow suffices.
Check both Linux and Windows as owner, peer-to-peer traffic and native teardown.
Linux virtual radios can exercise the Linux stack; cross-OS and driver behavior
still require physical qualification later. Mocks can test our sequencing and
cleanup, but cannot prove absent OS features or radio forwarding capabilities.

The new Linux implementation uses a separate owned wpa_supplicant interface:
NetworkManager releases only the selected radio, and regains it after native
teardown. It does not inject an unsupported NM profile setting or intercept NM's
native calls. See the current [backend description](local-casual-networking.md#linux-wi-fi-direct-backend)
for ownership, permission and remaining integration limits.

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
