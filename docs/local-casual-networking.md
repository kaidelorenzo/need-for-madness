# Nearby multiplayer without internet

Updated: 2026-11-13. The five paths below have different implementation and native
platform coverage. Linux Wi-Fi Direct remains a connection/discovery foundation,
not a completed in-game mode. Radio latency and interoperability remain unqualified.

[Windows–Linux Wi-Fi investigation](windows-linux-nearby-wifi.md) distinguishes
NetworkManager's supported P2P operations, our ASP choice and the additional
requirements for a persistent multi-player group. It recommends extending hosted
Wi-Fi interoperability first; a privileged replacement backend is not selected.

| Path | Native implementation | Current platform coverage |
| --- | --- | --- |
| LAN with discovery | `mdns-sd`, TCP/UDP | Desktop LAN path; physical cross-OS qualification remains |
| Bluetooth-only (LE) | BlueR/BlueZ and CoreBluetooth discovery with encrypted LE L2CAP streams | Linux and macOS adapters share discovery/framing; physical interoperability remains unqualified |
| Bluetooth-only (Classic) | Windows native RFCOMM service discovery and encrypted streams | Windows; a different bearer from the Linux/macOS BLE implementation |
| Bluetooth discovery for hotspot | Bluetooth setup service, NetworkManager-owned WPA2 group and association, then TCP/UDP | Linux; AP-capable hardware, NetworkManager and its shared-network dependencies required |
| Wi-Fi Direct | Windows Wi-Fi Direct Services; Linux NetworkManager connection foundation | Windows menu integration; Linux native discovery/activation and hardware probe, with game integration still pending |
| Apple Multipeer | `multipeerconnectivity-rs`, native reliable/unreliable messages | macOS adapter; native Swift linking/hardware qualification remains |

Windows/macOS hotspot association adapters remain missing. Windows' public
Bluetooth APIs do not expose the same LE L2CAP channel API, so its new adapter
uses RFCOMM rather than pretending those streams interoperate. Mobile game builds
and mobile adapters remain future work. Native Windows and macOS Bluetooth code
is implemented and API-checked; actual radio operation, permissions, capacity and
cross-device latency remain unqualified.

## Nearby menu flow

The browser lists discovered games, their connection type, occupancy and whether
a race is running. Choose a game, then Join or Spectate. Full/running games only
allow spectating. Choose **Host a public nearby game** to open a separate
connection picker; it shows only modes implemented for this operating system.
Host-choice descriptions and discovered-game details state the supported desktop
platforms: LAN supports all three, BLE supports Linux/macOS, Windows Bluetooth
Classic and Windows Direct support Windows, hotspot setup currently supports
Linux, and Apple nearby supports macOS. These describe implemented adapters,
not a claim that every OS/hardware combination has passed physical testing.
Descriptions follow keyboard/controller focus or mouse hover. LAN uses an
existing network; the other choices explain which devices can connect and
whether Wi-Fi will be changed. Public hosting is explicit; room visibility can
still be changed inside the lobby.

Connection progress distinguishes Bluetooth connection, obtaining hotspot details,
joining Wi-Fi and opening the game lobby. Hotspot creation progress/errors also
appear in the host's lobby. Back cancels the active join and returns to the game
details; Back from the host picker returns to the browser. Re-entering the picker
restores its first choice. Setup snapshots belong to individual attempts so a
canceled task cannot overwrite a newer attempt's progress.

## Connection ownership and adapter boundaries

The existing Windows Direct and Linux hotspot paths share one connection
controller in `menu::nearby::connection`. Its state is idle, connecting, or
connected. A new attempt cancels the previous one. Progress uses a bounded,
attempt-local channel, so a late callback cannot update a subsequent attempt.
Back cancels setup before a completed native result can start a lobby connection.

Platform adapters implement the native setup future and return game endpoints
with an owned physical lease. The existing lobby connector validates and bounds
those endpoints before socket I/O. The common controller applies the
operation timeout, hands endpoints to the existing TCP lobby once, and retains
the lease on the I/O executor across lobby/race transitions. The lobby owns
player identity, admission, content and race settings; physical group ownership
does not transfer when lobby controls change. Releasing the session cancels the
lease owner; platform-specific deactivation/restoration stays in the adapter.

Host creation and discovery remain platform-specific. Linux hotspot host status
is a single starting/ready/failed state. Windows discovery and host setup use
independent snapshots, replaced on retry so old workers cannot publish into the
new setup. There is no backend-inheritance framework or replacement networking
runtime; futures orchestrate I/O and Bevy polls the resulting state.

Linux's P2P adapter requires an explicit `ConnectMode`: `Negotiate` or
`JoinExisting`. The latter returns `Unsupported` before contacting system
services; it does not silently negotiate a replacement group or inject unknown
NM profile properties. The developer probe defaults to `mode = "negotiate"` and
performs the same preflight before scanning. The native investigation lab
deliberately exercises negotiation against an existing GO to retain the original
OS-level failure/control comparison. A supported NM join API is still needed.

This refactor does not enable Linux Direct in the menu, replace Windows ASP with
the basic API, or introduce the proposed fixed-membership group screens. Those
remain separate implementation work. Existing lobby joining/spectating behavior
is preserved while physical connection ownership is shared.

## Linux Bluetooth and hotspot paths

Nearby Games scans Bluetooth alongside LAN discovery. Choose **Host a public
nearby game**, then **Bluetooth** or **Wi-Fi hotspot**. Permission, adapter
and daemon failures are displayed without blocking LAN discovery. The game uses
BlueR (`bluer` 0.17.4), the official BlueZ Rust interface, for native scanning,
advertising and encrypted LE credit-based L2CAP channels. BlueR handles negotiated
MTUs and partial writes; `tokio-util::codec::LengthDelimitedCodec` handles bounded
16 KiB message framing. The existing Yamux/lobby/GGRS stack handles the game.
There is no custom radio fragmentation, DHCP server or replacement race protocol.

A ten-byte beacon carries a 48-bit process identity, LE PSM, protocol and room
flags/counts. A 128-bit service UUID and flags fit the legacy advertisement;
the base64 beacon and a short room title fit a separate 26-byte local-name scan
response. Linux and macOS publish the same format because CoreBluetooth cannot
publish arbitrary service-data advertisements. One UUID covers Linux Bluetooth
and hotspot setup; switching modes cannot leave conflicting cached UUIDs.
Beacons contain no SSID, Wi-Fi password or private room key.
Known advertisements expire; connected links retain their addressing. Duplicate
physical connections use a stable identity ordering and generation checks, so
bytes from an old connection cannot enter a replacement reliable stream.

Bluetooth-only race packets share a reliable L2CAP link. This can introduce head
of line delay, and controller airtime/connection limits may constrain player
count and tick rate. Those are hardware latency/bandwidth questions for the next
qualification pass, not evidence from localhost transport tests.

For hotspot play, the host creates an ordinary local WPA2 Wi-Fi network through
NetworkManager and opens a separate reliable Bluetooth setup service. After Join,
the client requests connection details through the existing bounded/versioned
control codec over the encrypted
Bluetooth connection, asks NetworkManager to associate, then opens the ordinary
TCP lobby. Bluetooth disconnects after association or cancellation; race and
custom-content traffic use Wi-Fi. This is an ordinary hotspot, **not** Linux
Wi-Fi Direct or a multi-hop mesh.

The NetworkManager boundary uses zbus 6 rather than a higher-level hotspot
builder that saves profiles: these operations explicitly require
`AddAndActivateConnection2`, `persist=volatile` and `bind-activation=dbus-client`.
A dedicated bus owner and lease control each activation. Setup and cleanup are
serialized within the app, so a new operation cannot snapshot another game's
temporary network while its teardown is still running. Profiles disable
autoconnect, use WPA2/RSN, and never enter a save file. Native calls allow OS
interactive authorization. The activation RPC is allowed to finish on cancellation
so cleanup knows the exact connection to deactivate. Dropping the lease restores
the previous connection when the game still owns the active connection; it leaves
an externally changed connection alone. Restoration is best effort if the daemon,
permissions or previous profile are no longer available.

BlueZ and NetworkManager must be installed/running. Bluetooth pairing may use
the desktop's native agent. No system-settings navigation is part of joining.
The app may enable the Bluetooth adapter for nearby discovery; it does not power
it off on exit and disrupt unrelated applications. Physical group ownership is
separate from room-controls ownership: leaving the hotspot-owning device can
still remove connectivity even after logical host migration.

Tests exercise compact beacons, the library codec, native setup request/reply,
protocol rejection, service teardown, and real menu/lobby/GGRS traffic through the
message adapter. A private D-Bus test service verifies NetworkManager method
signatures/options and cleanup after cancellation inside the activation RPC.
That test emulates the OS service boundary; it does not qualify Wi-Fi hardware.

## Windows and macOS Bluetooth-only paths

Both platforms offer **Bluetooth** in the host connection picker. macOS retains
**Apple nearby** as a separate choice. Each radio has independent discovery,
advertisement and session ownership; joining or hosting selects the matching
radio for the lobby and automatic rejoin. An Apple nearby room is never advertised
as a Bluetooth-only room, or vice versa.
Back during native connection setup cancels the lobby attempt and requests carrier
disconnection, including pending invitations; a late completion cannot reopen the
lobby after leaving setup.

**macOS:** `corebluetooth-rs` 0.4.2 provides safe CoreBluetooth central/peripheral
APIs. One native I/O owner publishes an encrypted LE L2CAP listener, scans the
shared Linux/macOS beacon, and opens peer channels. The native wrapper's stream
handles stay on that owner thread. It uses nonblocking availability checks and
a 2 ms background readiness timer because the wrapper does not expose Foundation
stream readiness callbacks. No polling runs in the render or simulation loop.
The application plist supplies `NSBluetoothAlwaysUsageDescription`; a sandboxed
distribution also needs the Bluetooth device entitlement. Native permission and
pairing prompts remain OS-owned. Swift/Xcode are required for the wrapper's native
build. The Linux cross-check skips that build and verifies Rust API use only.

**Windows:** the existing `windows` 0.62.2 bindings provide RFCOMM advertising,
device discovery and encrypted `StreamSocket` connections. A bounded device watcher
feeds up to four concurrent SDP queries, with oldest-first refresh so busy devices
cannot starve later discoveries. A private SDP text attribute carries bounded
base64 metadata; its protocol, identity, room and length are validated before
listing. Unlisted presence retains mesh addressing without listing a room. All
native callbacks are bounded, pending/accepted sockets have explicit closing
owners, and shutdown unregisters callbacks and stops advertising. Packaged builds
need the Bluetooth capability/service declaration described by Microsoft's
[RFCOMM chat sample](https://github.com/microsoft/Windows-universal-samples/tree/main/Samples/BluetoothRfcommChat).
Normal native device-access/consent policies still apply.

RFCOMM is Bluetooth Classic, not Apple's/Linux's BLE L2CAP bearer. Windows Bluetooth
therefore currently interoperates only with Windows game clients. Linux and macOS
share the BLE implementation, subject to physical qualification. Adding Linux
RFCOMM or a common Windows-compatible BLE transport is separate work; the UI
does not claim that sharing message framing makes different bearers compatible.

All Bluetooth streams use the shared two-byte little-endian length framing,
16 KiB bound, protocol/peer handshake and the existing lobby/Yamux/rollback stack.
Windows/macOS share bounded stream ownership, simultaneous-invite resolution,
generation checks and visible disconnection on reliable queue overflow. Tests
run this ordinary protocol/lifecycle code on Linux. OS API checks are distinct
from actual native radio, pairing, throughput and eight-device qualification.

## Implemented LAN discovery

`nfm-nearby::lan` uses `mdns-sd` 0.21.7 for `_nfm._tcp.local.` discovery.
The game advertises visible casual rooms from their physical TCP listener, even
when room-controls ownership transfers or a race temporarily owns the UDP socket.
It withdraws private/closed rooms. Existing direct-host rooms start private;
“Host public LAN game” explicitly opts into discovery. Listings contain a protocol
version, public title, player count, capacity and race status, not credentials.

Discovery resolves IPv4/IPv6 endpoints (including receiving-interface IPv6 scope),
bounds untrusted records and events, and tries alternate addresses asynchronously.
The existing lobby handshake still validates membership, settings and content.
The game offers Join/Spectate after selecting a listing. This works on an already
connected network; it does not associate disconnected radios. Physical cross-OS,
multihomed and IPv6 race-mesh qualification remains separate from DNS-SD parsing
and localhost integration tests.

## Implemented native adapters

**macOS:** Nearby Games browses Apple Multipeer Connectivity and offers
“Host a public nearby game” → “Apple nearby.” The safe `multipeerconnectivity-rs` 0.5.2 wrapper owns
advertising, browsing, encrypted native sessions and invitations on one native
I/O thread per application (the SDK handles are not Send). All participants
advertise presence so the race mesh can invite other participants; only a public
room's metadata appears in the browser. Private rooms withdraw their listing
without closing established links. The framework chooses its supported nearby
mediums; our game does not access SSIDs/passwords for these Apple-only sessions.

Native peers have explicit node/service addresses, never synthetic IP addresses.
Yamux 0.14.1 supplies reliable, ordered, flow-controlled control streams over
Multipeer's reliable messages. Race input datagrams use its unreliable messages.
The existing framing, lobby membership, settings/content exchange, role changes,
majority recovery and GGRS simulation use this transport boundary. Native
callbacks have bounded queues; reliable overflow terminates the transport
visibly instead of silently corrupting the control stream. Service opening has
a 10-second timeout. The framework's eight-device session limit includes spectators.

Build macOS with Xcode command-line tools/Swift installed. The wrapper requires
macOS 13 or newer. `packaging/macos/Info.plist` supplies the local-network usage
message and Bonjour declarations for `_nfm-casual._tcp`, `_nfm-casual._udp` and
LAN `_nfm._tcp`. Package the executable in an application bundle using that plist;
if sandboxing/signing the app, also enable network client/server entitlements.
For a development bundle, run from the repository root after building:

```sh
mkdir -p target/NeedForMadness.app/Contents/MacOS
cp packaging/macos/Info.plist target/NeedForMadness.app/Contents/Info.plist
cp target/release/nfm-game target/NeedForMadness.app/Contents/MacOS/nfm-game
target/NeedForMadness.app/Contents/MacOS/nfm-game
```

The selected wrapper is macOS-only. iOS needs its own supported native adapter
and game build; do not infer iOS support from the framework's name.

**Windows:** Nearby Games additionally scans Windows Wi-Fi Direct Services and
offers “Host a public nearby game” → “Wi-Fi Direct.” The host owns the native service advertiser and
accepted sessions for the room/race lifetime. A joining player establishes the
native group, retains its session lease, then connects to the actual IP endpoints
reported by Windows, preserving IPv6 scope and address fallback. Discovery,
association, updates and native teardown run on I/O tasks; the menu polls bounded
snapshots. Pairing/association has a 20-second timeout. The shared lobby and race
continue using ordinary TCP/UDP. A room-controls transfer does not close the
physical group. Leaving the physical group owner can still destroy that link;
logical game-host migration cannot replace a missing radio network.

This is Windows' native **Services** mode, not a legacy SSID/password hotspot.
Do not promise Linux/Android/Apple interoperability with that service protocol.
It requires compatible Wi-Fi Direct hardware/drivers and native authorization.
Packaged Windows applications need the `proximity` device capability and network
capabilities; see Microsoft's WiFiDirectServices sample manifest. Native permission
and desktop packaging behavior must be checked on actual Windows installations.

Verification in the Linux workspace covers real game-menu/lobby/GGRS traffic
through the native message interface, multi-megabyte reliable flow control,
best-effort packet identity, service rejection/reuse, and normal IP regressions.
The Windows adapter is checked against `x86_64-pc-windows-gnu`. The macOS Rust API
check uses `DOCS_RS=1` to skip the vendor Swift build on Linux; it is explicitly
**not** a native macOS build/link or hardware test.

## Linux Wi-Fi Direct backend investigation

Checked 2026-11-13. The Linux NetworkManager connection foundation is implemented
in `nfm-nearby::wifi::p2p`. It is not yet a playable game-menu mode. The existing
Bluetooth-assisted NetworkManager hotspot remains an ordinary AP, not Wi-Fi Direct.

NetworkManager exposes `Device.WifiP2P.StartFind`, `StopFind`, peers and activation
of a `wifi-p2p` connection against a specified peer. That is useful peer-connection
support, but does not expose standalone group hosting or P2P service registration
for our browser. Its current supplicant adapter starts peer negotiation with
`join=false` and a fixed group-owner intent of 7. Its device implementation
ignores externally started groups unless its own activation is in progress.
A separate application calling wpa_supplicant `GroupAdd` is therefore not an
ordinary supported extension of our existing NetworkManager lease.

ConnMan has a more complete high-level boundary: `RegisterPeerService` binds a
service to the registering D-Bus owner and supports a `master` service requiring
local group ownership; P2P technology scanning and `GetPeers` provide discovery;
`Peer.Connect` and peer IPv4 properties provide association and actual local/remote
addresses. ConnMan owns DHCP and supports in-game authorization through its agent
API. This could reuse zbus and the existing IP lobby/controller without a custom
DHCP server or privileged game process. Its peer/service interfaces are marked
experimental and require qualification against the installed daemon.

The selected architecture keeps NetworkManager as the primary owner. The new
adapter uses its P2P discovery and `wifi-p2p` activation APIs through zbus. It
shares the hotspot adapter's volatile profiles, bus-bound activation, serialized
ownership, cancellation-safe RPC completion and restoration rules. Scans use a
native ten-second timeout; this reader never calls global `StopFind`. Refresh
rejects known active/activating devices and our owned connection operations,
rather than replacing their search. Another application's simultaneous activity
remains subject to the shared native API.

A game lobby may exist before a physical group. Both endpoints participate in
negotiation; the game's host need not become Wi-Fi group owner. IPv4 stays `auto`
so NetworkManager chooses DHCP server/client configuration from the negotiated
radio role. Local addresses are read from native IP configuration, not guessed
from a standard subnet. Normal shutdown can explicitly await `Lease::close`;
Drop remains the asynchronous best-effort fallback.

The existing discovery prototype uses **Wi-Fi Direct Services (ASP/P2PS)**,
matching our current Windows implementation. This is not a final cross-platform
architecture decision; see the newer [investigation](windows-linux-nearby-wifi.md).
Both discovery paths use
`org.needformadness.casual.v{protocol}` and the same bounded `ServiceInfo` format:
`nfm:` followed by unpadded URL-safe base64 of the validated postcard announcement.
This ASCII envelope is necessary because the Linux native control API accepts a
quoted UTF-8 C string; the previous raw Windows payload could contain NUL or
non-UTF-8 bytes. No fallback for that unreleased raw format is retained. Shared
golden tests check both the Windows buffer decoder and the native Linux ASP
response layout, including malformed data and unrelated protocol versions.

The Linux supplemental **discovery probe** uses the existing `wpactrl` library
for control-socket requests. It registers only its own query/optional random-ID
announcement, consumes bounded native ASP responses and withdraws those records
on normal completion or failure. A private temporary socket directory isolates
library clients. Registration requires explicit provisioning approval, so the
probe never automatically accepts a session or creates a group. NetworkManager
alone initiates the bounded physical scan. The tool's blocking requests remain
in the standalone diagnostic process, outside the game/render/I/O executors.

**Provisioning is an API integration gap, not just missing hardware testing.**
Native `wpas_p2ps_prov_complete` may create the GO interface/group before emitting
`P2PS-PROV-DONE`. NM's `supplicant_iface_group_started_cb` explicitly ignores a
group started outside its activation. For client/new-group roles, upstream P2PS
tests use `P2P_CONNECT ... p2ps ... join` or PIN-specific negotiation. NM currently
uses `join=false` and does not expose the P2PS provisioning context. Calling its
ordinary WPS-PBC profile after ASP provisioning is therefore not an established
handoff. A permission helper does not resolve those missing lifecycle semantics.

Completing this particular ASP design would need an explicit NM-supported
handoff/adoption boundary, including existing-group enrollment. The newer
investigation also identifies group-lifetime and basic-P2P enrollment concerns
that replacing ASP alone would not resolve. No helper or NM fork is selected.
Bluetooth-assisted ordinary Wi-Fi is already implemented on Linux and is the
recommended first target for cross-platform expansion. Native Windows ASP
session establishment still needs qualification; matching discovery metadata
alone does not establish a session.

Upstream wpa_supplicant system-bus policy restricts both calls and signals to
root by default; distributions may differ. A desktop game cannot simply assume
access. The supplemental interface may need a narrow privileged helper, while
NetworkManager keeps association/IP/DHCP ownership. Do not run the game as root,
change the user's network manager, or call external `GroupAdd` behind NM's back.
No such helper or permission-policy change is installed by this implementation.
The native control socket can likewise be missing or restricted. The probe does
not change permissions, start another supplicant, switch network managers, or
install a daemon. Unlike the NM bus-bound connection lease, supplemental ASP
records are not automatically owned by a client lifetime: forced termination or
a lost registration reply can leave a record until daemon cleanup/restart. That
must be solved at a service ownership boundary before production integration.

### Native link qualification probe

```sh
cargo run -p nfm-tools -- wifi-direct-probe examples/networking/wifi-direct-probe.toml
```

The default config lists physical P2P device names/addresses. On two Linux machines,
run that scan on both, then set each config's `peer` to the other device's P2P
address and run on both again. NetworkManager handles native authorization and
negotiation; radio concurrency limits may interrupt an existing Wi-Fi connection. The probe prints its actual local address and holds the connection
for `hold_seconds`, then awaits its cleanup attempt. Let the bounded hold finish
for explicit restoration; forceful termination only guarantees loss of the
bus-bound temporary activation, not completion of restoration. This is a native
link probe, not a game/lobby session or pre-association game-service browser.

Private D-Bus service tests cover native method signatures, role-neutral profiles,
IP reads, stale discovery, cancellation during activation, explicit cleanup,
external changes and refusing to refresh an active device. They emulate the OS
boundary, not radio negotiation. The actual probe was retried outside the cloud
sandbox and failed because `/var/run/dbus/system_bus_socket` does not exist here.
Physical formation, additional-player admission and permissions remain unqualified.

To inspect ASP services independently, use the same tool with
`examples/networking/wifi-direct-services-probe.toml`. Set `asp.control_socket`
to the existing managed **interface** socket and `asp.protocol` to the game
version; the optional `asp.advertise` table publishes diagnostic metadata. This
mode cannot be combined with the earlier PBC `peer` activation. Its TOML report
contains native advertising IDs, device addresses, status/configuration methods
and decoded room announcements. It never connects to those announcements. Private
Unix-socket tests verify native commands and resource cleanup, including partial
setup failure. Windows–Linux service visibility and third-device admission still
require actual radios; this cloud environment has neither radios nor system NM.

Upstream references:

- [NetworkManager Wi-Fi P2P API](https://github.com/NetworkManager/NetworkManager/blob/main/introspection/org.freedesktop.NetworkManager.Device.WifiP2P.xml)
- [NetworkManager P2P activation/group handling](https://github.com/NetworkManager/NetworkManager/blob/main/src/core/devices/wifi/nm-device-wifi-p2p.c)
- [NetworkManager supplicant peer negotiation](https://github.com/NetworkManager/NetworkManager/blob/main/src/core/supplicant/nm-supplicant-interface.c)
- [NetworkManager WPS enrollment](https://github.com/NetworkManager/NetworkManager/blob/main/src/core/devices/wifi/nm-device-wifi.c)
- [wpa_supplicant system-bus policy](https://github.com/latelee/hostapd/blob/master/wpa_supplicant/dbus/dbus-wpa_supplicant.conf)
- [Native P2PS response encoding](https://github.com/greearb/hostap-ct/blob/master/wpa_supplicant/p2p_supplicant_sd.c) (`wpas_sd_p2ps_serv_response`)
- [Native P2PS provisioning/group creation](https://github.com/greearb/hostap-ct/blob/master/wpa_supplicant/p2p_supplicant.c) (`wpas_p2ps_prov_complete`)
- [Upstream P2PS scenarios](https://github.com/latelee/hostapd/blob/master/tests/hwsim/test_p2ps.py) (`p2ps_connect_pd`)
- [ConnMan manager peer-service API](https://github.com/jku/connman/blob/master/doc/manager-api.txt)
- [ConnMan peer/IP API](https://github.com/jku/connman/blob/master/doc/peer-api.txt)
- [ConnMan peer authorization API](https://github.com/jku/connman/blob/master/doc/agent-api.txt)

## Remaining platform adapters

- Windows/macOS native hotspot association; Bluetooth Classic/LE interoperability
  needs a shared bearer adapter rather than only a common game wire format.
- Complete Linux Wi-Fi Direct game discovery, incoming admission and multi-client
  integration; the native NetworkManager connection foundation/probe is available.
- Mobile game builds and Android/iOS native adapters.
- Actual radio interoperability, connection-capacity and latency qualification.

## How Bluetooth establishes Wi-Fi in the hotspot path

Bluetooth supplies a small discovery and setup channel, not the Wi-Fi radio
itself. The host first creates an owned Wi-Fi group through a native Wi-Fi API,
then advertises a game service over Bluetooth. After the player selects Join,
the setup channel exchanges the chosen network's identity/credentials and game
endpoint. The client asks its OS to associate, waits for usable IP connectivity,
and switches lobby, content and input traffic to Wi-Fi. Cancellation tears down
only connections owned by that attempt; normal exit releases the temporary group.
Credentials should be exchanged after joining, not placed in public advertisements.

Apple Multipeer Connectivity already owns nearby discovery/medium negotiation
internally. Its transport does not expose a generic Wi-Fi network or credentials
that Windows/Android clients can use.

There are no Bluetooth/Wi-Fi interfaces or system NetworkManager bus in the
cloud workspace. Linux radio interoperability and Apple/Windows/mobile native
execution therefore require physical-device qualification in addition to code
and target compilation. Mobile game builds are not currently shipped.

## Recommended starting point

One computer creates a normal local Wi-Fi network; the other players join it.
The game discovers the casual lobby on that network and uses the existing TCP
lobby/content setup and UDP/GGRS input mesh. No dedicated game server, external
rendezvous service, internet route or NAT traversal service is required.

This creates a LAN locally; it does not require the players to arrive on the same
LAN. It is a one-hop Wi-Fi group, not a multi-hop radio mesh. Players beyond the
host radio's range do not gain connectivity merely because another player is
between them and the host.

The required product flow is entirely in-game: create, discover, select and join
a nearby room. Do not send players to operating-system settings to create or join
Wi-Fi. Native OS permission/pairing dialogs are acceptable; manually configuring
the connection is not the planned user flow. The earlier manual-association
proposal is superseded. Keep native adapters outside simulation and rollback.
A desktop game library cannot supply radio capabilities that the OS or driver lacks.

A simpler first UI can use **in-game Wi-Fi scanning and an entered join code**:
advertise a recognizable game network, show it in Nearby games, request its
credential in the game and invoke native association. This avoids making
Bluetooth a prerequisite. Wi-Fi scanning/association permissions and platform
capabilities still need qualification; mixed-platform adapters for that mode remain outstanding. The Linux Bluetooth
bootstrap path above already automates discovery and credential exchange.

An existing Wi-Fi/Ethernet LAN is also useful and needs no internet. Existing
casual address-based joining works over ordinary IP; automatic LAN discovery is
a separate convenience. A direct Ethernet link can provide an offline connection
between two computers where link-local addressing and interface discovery work;
more players need a switch or another shared network.

## Options and platform constraints

| Option | What it supplies | Assessment for our desktop targets |
| --- | --- | --- |
| Device-hosted Wi-Fi access point | Ordinary IP connectivity to nearby clients | Best interoperable starting point. Windows Wi-Fi Direct legacy mode can advertise an SSID/password; NetworkManager can create a Linux hotspot. Both need compatible drivers. Windows, Linux and Mac computers can join an ordinary compatible Wi-Fi network. Creating an offline network from a Mac requires separate capability testing; do not promise symmetric hosting support. |
| Native Wi-Fi Direct | Nearby discovery and a negotiated group, without a router | Windows and Android have public APIs; Linux support depends on its networking stack and driver. This is not one portable API across all five targets. Windows legacy mode is useful because a Mac can join as an ordinary Wi-Fi client. A Wi-Fi Direct group is not automatically an 802.11s mesh. |
| Linux 802.11s | Actual multi-hop layer-2 radio mesh | Linux has mesh support, subject to driver capabilities. Not a portable stock Windows/macOS game feature. Requires more radio/network administration than discovering a game. |
| Apple Multipeer Connectivity | Apple nearby sessions, with reliable and unreliable data modes | Useful for iOS/macOS-only rooms: both devices can advertise and invite peers. It does not expose an ordinary access point for Windows/Linux/Android clients. Qualify native peer limits and actual radio behavior. |
| Open Wireless Link (AWDL) | Reverse-engineered Apple ad hoc radio networking | The project is unmaintained and requires active monitor-mode/frame-injection hardware, privileged access and native dependencies. Its documented platforms are Linux/macOS, not Windows. Useful research, unsuitable as our default shipping dependency. |
| Google Nearby Connections | Discovery, connection and transport-medium negotiation | A serious mobile SDK candidate. The current repository contains a Swift package and Apple BLE/hotspot-client adapters, while its C++ README matrix is more limited. Do not infer complete Apple support from that matrix alone. Linux still has no implemented mediums according to the README. Its reliable payload API needs latency qualification; it is not a drop-in UDP socket. |
| Bluetooth/BLE | Nearby advertisement and limited data links | Potentially useful for finding a host before Wi-Fi association. Does not itself create an IP mesh; not the first choice for many-player racing and custom music transfer. For example, `btleplug` supports central mode only, so it does not by itself implement the advertising/peripheral half of symmetric discovery. |
| Wi-Fi Aware/NAN | Standards-based nearby discovery/data paths, different from Wi-Fi Direct | Android has Wi-Fi Aware APIs; the iOS 26 SDK now exposes public publishing/subscribing and capability queries. That SDK explicitly marks macOS unavailable. Pairing, hardware and actual iOS/Android interoperability still need qualification; this is not a five-platform solution by itself. |

Iroh, WebRTC/Matchbox and libp2p solve transport/discovery problems on top of
available connectivity. They do not make disconnected laptop Wi-Fi interfaces
form a local wireless network. Internet signaling, STUN and relay infrastructure
are unnecessary for the proposed offline access-point setup.

## Apple hosting, ad hoc networks and mobile targets

“Ad hoc” can mean three different things. An old **802.11 IBSS**
computer-to-computer network is different from a normal hotspot and from Apple's
peer-to-peer links. The public CoreWLAN `startIBSSModeWithSSID` method was deprecated
in macOS 11. Do not base a current desktop/mobile feature on old Mac IBSS support;
it does not establish a supported iOS hosting or joining path.

Apple devices **can host logical game rooms**. Multipeer Connectivity supplies
advertising, invitations and reliable/unreliable messaging between Apple peers.
It manages its supported nearby links, rather than giving our game a generic
Wi-Fi Direct access point that arbitrary platforms can join. It requires a
transport adapter, not a new deterministic simulation.

For mixed-device rooms, the strongest initial IP-network candidate is a
Windows/Android Wi-Fi Direct group with legacy station support, or a Linux
access point. Android's public `WifiP2pManager.createGroup` specifically describes
accepting both P2P devices and ordinary Wi-Fi clients. iOS can request joining a
known normal network through `NEHotspotConfigurationManager`; macOS can use its
native Wi-Fi association API. Permission/consent dialogs are part of native
association and remain allowed; there is no trip to system settings in the
required product flow. Actual group capacity and client-to-client traffic need
physical-device tests.

An ordinary iOS app does not have a general public API to turn on Personal
Hotspot or create an arbitrary Wi-Fi access point. Its hotspot configuration
API configures **joining** networks. Also, iOS apps do not get unrestricted
nearby-SSID scanning. The desktop Wi-Fi-scan UI cannot simply be copied to iOS:
use a known credential from in-game entry, QR or Bluetooth discovery instead.

The new **iOS 26 Wi-Fi Aware** API is a distinct candidate: the SDK supplies
`WACapabilities`, `WAPublisherListener`, `WASubscriberBrowser`, paired-device
selection and a realtime data-path parameter preset. Android also has Wi-Fi
Aware. This is evidence of public APIs, not evidence that arbitrary phones can
already pair and race together. Check entitlement/service declarations, pairing,
OS/hardware support and cross-platform data paths before selecting it. The
examined SDK explicitly excludes macOS.

Keep **room owner** and **radio/network owner** separate. An iPhone may choose the
track and own the room while an Android peer supplies the physical Wi-Fi group.
Discovery/control can negotiate which participant has a suitable radio before
association. Room-host transfer does not itself transfer a hotspot, and losing
the radio owner can require reconnecting the group.

## Existing platforms and SDKs

- **Multipeer Connectivity:** the most direct Apple-only nearby-session candidate.
  It is not an interoperable Windows/Android radio protocol.
- **Google Nearby Connections:** inspect the supported Android SDK and Swift SDK
  rather than treating the repository's C++ table as the entire product. Its
  Swift package declares iOS/macOS targets and its current Apple sources include
  BLE and hotspot-client code. The API negotiates supported media, but Linux
  support and reliable-payload latency remain open for our use case.
- **Steamworks/Steam lobbies:** useful for Steam integration and online discovery;
  not an offline Wi-Fi/Bluetooth network-creation service.
- **Valve GameNetworkingSockets:** a separate open-source transport that does
  not require Steam; the repository includes mobile build targets. It can use
  an available IP link, but does not create that link. Steam authentication,
  signaling and relay services are additional Steam-specific capabilities.

Bluetooth remains an explicit prototype target. BLE discovery can exchange
identity/credentials, and BLE-only game traffic deserves measurements for two
players and a full room before rejecting it. Measure packet age, jitter, loss,
rollback/stalls and concurrent content transfer. Do not assume arbitrary
Bluetooth Classic/RFCOMM is available to an ordinary iOS app. Core Bluetooth's
BLE central/peripheral roles are the more relevant Apple APIs. A high-level
Nearby SDK may save work if its actual media and delivery behavior qualify.
No native radio integration or mobile client support is implemented by this document.

## Wi-Fi Direct versus Bluetooth

Wi-Fi Direct is a serious option for the radio setup step. It negotiates a group
owner and establishes Wi-Fi connectivity without an existing access point or
internet connection. After association, normal TCP/UDP can carry our existing
lobby, content transfers and GGRS inputs. The group owner is a radio/network role,
not an authoritative physics server; the race can remain casual P2P.

Microsoft's sample exposes advertisement, discovery, pairing and legacy mode.
Legacy mode supplies an SSID/password so non-Wi-Fi-Direct clients can join as
ordinary Wi-Fi stations. That is a plausible Windows-host/Mac-client path.
Linux needs the corresponding networking-stack and driver integration. Neither
a Wi-Fi Direct group nor its group owner guarantees direct radio delivery between
every pair, multi-hop range extension, or portable automatic group-owner migration.
Qualify client-to-client reachability and capacity on actual hardware. Our existing
TCP/UDP code can remain behind this association step.

Bluetooth needs three separate evaluations:

- **BLE discovery:** useful for advertising that a game exists before devices
  share an IP network. A BLE discovery implementation still needs both advertiser
  and scanner roles; `btleplug` alone supplies the central/scanner side. Discovering
  a nearby host does not automatically join its Wi-Fi network.
- **Bluetooth as the race transport:** technically possible, particularly for a
  small input-only group. It is not correct to dismiss it solely because an input
  contains few bytes. Connection interval, packet overhead, reliability/ordering,
  simultaneous links and jitter matter. It needs a separate transport adapter and
  physical-device measurements. The illustrative eight-player full-mesh load
  below is already about 5.38 Mbit/s before radio overhead; do not assume a BLE
  implementation can carry it. Bluetooth Classic can offer different capacity,
  but portable access to the necessary desktop profiles/APIs is a separate task.
  A Bluetooth PAN could expose IP where supported; support for hosting that PAN
  must be established on each OS, rather than inferred from Bluetooth support.
- **Bluetooth Mesh:** the standard managed-flooding networking model is a different
  feature from BLE connections or a Wi-Fi group. It is not the default choice for
  frequent, latency-sensitive all-player input exchange or music downloads.

The practical combination worth prototyping is Bluetooth for nearby discovery
if needed, Wi-Fi Direct/legacy Wi-Fi for data, and the existing casual game protocol
above that. This requires both native network management and discovery before
association, not merely an mDNS browser. Nothing here requires an internet
rendezvous/relay service.

## Entirely in-game connection flow

1. **Host nearby game** queries native radio capabilities and requests permissions.
   On Windows, evaluate Wi-Fi Direct group creation with legacy Wi-Fi compatibility.
   On Linux, evaluate a temporary NetworkManager access point through D-Bus. Do
   not persist a reconnecting network profile or leave the radio group behind
   when the session ends. On Android, qualify `WifiP2pManager.createGroup` with
   legacy station support. iOS does not expose this generic AP-creation flow.
2. For an initial Wi-Fi-only flow, scan game network names in the game and
   request the join credential there. For automatic discovery/credential exchange,
   advertise a small game/service identity before Wi-Fi association. Windows
   Wi-Fi Direct discovery may serve compatible devices; cross-platform discovery
   likely needs BLE advertising and scanning. `btleplug` alone is insufficient
   because hosting needs the advertiser/peripheral role too. Select the native
   adapter/library only after verifying both roles on each target.
3. **Nearby games** discovers hosts inside the game. Selecting one establishes a
   control connection and negotiates the Wi-Fi group credentials, then invokes
   the native association API. Room privacy and explicit joining still apply;
   network credentials do not belong in a public advertisement.
4. Once the IP link is ready, open the existing casual lobby and transfer the
   agreed settings/content. Verify every-pair UDP connectivity before racing.
   Expose progress, permission denial, unsupported hardware, cancellation and
   retry in the game, rather than leaving a generic connection screen spinning.
5. Leaving or canceling closes discovery and temporary radio resources and
   restores the previous connection where the OS API permits. A native network
   owner failure remains distinct from room-host migration.

Windows/Android/Linux network owners with ordinary Wi-Fi clients are the first
mixed-platform candidates. The logical room owner may be a different device.
Mac clients require native discovery plus association (evaluate CoreWLAN for the
Wi-Fi step). Fully automatic Mac hosting still lacks a qualified cross-platform
public-API path in this research; do not present that capability as implemented.
Apple-only nearby sessions may be an alternative, but do not by themselves solve
Windows/Linux interoperability. Permission, capability and restoration behavior
must be checked on real OS/hardware combinations.

Implement these as actual platform I/O adapters, with safe native boundaries and
runtime-neutral orchestration. Do not add unused abstraction crates or pretend
that an unimplemented adapter creates connectivity. Native radio management is not implemented. LAN DNS-SD discovery is implemented.

## Discovery and code boundaries

Discovery starts **after IP connectivity exists**. mDNS/DNS-SD is a good fit:
`mdns-sd` advertises Windows/Linux/macOS and IPv4/IPv6 support, has a safe Rust
API, and offers synchronous/asynchronous channel reception without requiring an
async runtime. Internally it owns a daemon thread; account for that when deciding
on integration rather than describing it as a Tokio-native task.

Implemented LAN flow:

1. The host creates a casual room using the current lobby implementation.
2. A discovery adapter advertises the public room's existing TCP setup endpoint
   and a small protocol/version/name/capacity record. For example, a game-owned
   `_nfm._tcp.local.` service. Private rooms remain unlisted.
3. Nearby clients browse services, then use the existing join/spectate flow.
   A discovery result is only a connection hint; the normal handshake validates
   settings, membership and content. Do not transfer assets through TXT records.
4. The host distributes the peer roster and agreed race definition. Players
   exchange UDP input packets directly using the existing casual socket.
5. Discovery entries are removed on room closure and expire when a host vanishes.
   Interface changes must remove stale addresses. Preserve manual address entry
   when multicast is blocked or unavailable.

Existing integration points are `nfm-net/src/lobby.rs`,
`nfm-net/src/casual/setup` and `nfm-net/src/transport.rs`. GGRS already addresses
peers by roster slot through `NonBlockingSocket<u8>`; adding discovery does not
require changing deterministic simulation, AI timing or rollback semantics.
Platform Wi-Fi management would have a separate safe interface from discovery;
any necessary native unsafe bindings belong in a dedicated boundary crate.
Avoid adding a general transport framework merely to list nearby rooms.

Before starting, every pair of players needs working UDP connectivity. An access
point with client isolation can allow everyone to reach the host while blocking
player-to-player traffic. Real-device testing must include that check. Firewall
permissions can separately affect TCP setup, UDP race inputs and multicast
service discovery.

The **Wi-Fi access-point owner** and **room control host** are distinct roles.
Existing majority-based room-host migration cannot move an OS-created Wi-Fi
network. If the access-point device leaves or sleeps, clients may lose all radio
connectivity and need to join a new network. Do not promise seamless recovery of
that physical failure from the current application-level host election.

## Bandwidth and latency

A full input mesh has `n*(n-1)/2` peer pairs. Per-player transmit traffic grows
with `n-1`; total room traffic grows with `n*(n-1)`. The supported simulation
roster size is not a claim that a particular laptop access point can sustain
that many wireless clients.

For an **illustrative eight-player** room, assuming one 100-byte UDP/IP packet
to each peer 120 times per second:

- Each player sends 84 kB/s and receives another 84 kB/s.
- The room sends 672 kB/s total, approximately 5.38 Mbit/s before Wi-Fi overhead.
- There are 28 peer pairs and 6,720 directed packets per second.

These are assumptions, not measurements of our GGRS transport. Compression,
redundancy, batching, spectators and actual send frequency change the result.
Physics tick rate and network send frequency are separate quantities. Small-packet
airtime, MAC acknowledgments, interference and power-saving behavior matter as
much as payload throughput. With a conventional access point, traffic between
two wireless clients usually consumes both an uplink and a downlink transmission.
It remains casual P2P at the game layer; it is not a direct radio link per pair.
A true multi-hop radio mesh would add forwarding airtime and jitter for each hop.

Custom music/track/car transfers can dwarf input traffic. Reuse the existing
content hashes, owner-selected transfer and cache. Complete initial content
synchronization before the race; measure and constrain transfers to late joiners
so they do not monopolize the radio during racing. Discovery should advertise a
small room record, not all peer state or game inputs.

## Qualification before calling this supported

Use Windows, Linux and Android offline network owners, with Windows, Linux,
macOS, iOS and Android clients. Separately test Apple-only Multipeer sessions,
BLE-only two-player/full-room cases and iOS 26/Android Wi-Fi Aware pairing/data
paths on supported hardware. Do not infer mobile game support from an SDK header.
Disconnect any internet/upstream link. Verify association, TCP lobby setup,
public/private room visibility, every-pair UDP reachability, content transfer,
start, spectate/rejoin and host migration. Repeat after sleep/interface changes
and with firewall rules enabled. Measure actual packet sizes/rates, per-peer RTT,
jitter, loss and rollback stalls with several physical clients, both with and
without content downloads. Check host radio capacity and client isolation.

The cloud workspace can test discovery/socket logic but cannot establish Wi-Fi
chipset interoperability or real shared-channel latency. Those require physical
machines. The shipped experience must use native in-game network setup and discovery;
qualify native association/discovery on actual devices before exposing the nearby
mode as supported. Manual OS configuration may help developers diagnose hardware,
but is not an acceptable substitute for the in-game feature.

## Primary sources reviewed

- [Microsoft Wi-Fi Direct sample](https://github.com/microsoft/Windows-universal-samples/tree/main/Samples/WiFiDirect): advertisement, pairing, legacy SSID/password mode, TCP/UDP use and driver requirements.
- [NetworkManager nmcli reference source](https://github.com/NetworkManager/NetworkManager/blob/main/man/nmcli.xml): `device wifi hotspot` and joining an SSID. Prefer secure WPA-capable hardware; the source also describes legacy security fallbacks.
- [Linux mac80211 mesh implementation](https://github.com/torvalds/linux/blob/master/net/mac80211/mesh.h): mesh peer/link/path machinery; not a Windows/macOS API.
- [Apple MCSession public header](https://github.com/phracker/MacOSX-SDKs/blob/master/MacOSX11.3.sdk/System/Library/Frameworks/MultipeerConnectivity.framework/Versions/A/Headers/MCSession.h): native session interface, reliable/unreliable delivery and native peer limits. This is a historical public SDK snapshot, not proof of current radio interoperability.
- [Google Nearby Connections platform matrix](https://github.com/google/nearby/blob/main/connections/README.md): Linux/macOS limitations and medium negotiation.
- [Rust mdns-sd](https://github.com/keepsimple1/mdns-sd): supported platforms, IP versions and daemon/channel architecture.
- [Open Wireless Link](https://github.com/seemoo-lab/owl): AWDL research implementation, maintenance status and hardware/privilege requirements.
- [Rust btleplug](https://github.com/deviceplug/btleplug): cross-platform Bluetooth LE API and platform limitations.

Sources describe capabilities; none replaces a cross-platform physical-device test.


Additional public API/source references checked for mobile scope:

- [iOS 26 Wi-Fi Aware Swift interface](https://github.com/xybp888/iOS-SDKs/blob/master/iPhoneOS26.0.sdk/System/Library/Frameworks/WiFiAware.framework/Modules/WiFiAware.swiftmodule/arm64e-apple-ios.swiftinterface): Apple SDK mirror; availability, capability queries, publish/subscribe and paired devices.
- [iOS 26 hotspot configuration header](https://github.com/xybp888/iOS-SDKs/blob/master/iPhoneOS26.0.sdk/System/Library/Frameworks/NetworkExtension.framework/Headers/NEHotspotConfigurationManager.h): Apple SDK mirror; join/configure APIs and user-denied errors, not generic hotspot creation.
- [CoreWLAN interface header](https://github.com/phracker/MacOSX-SDKs/blob/master/MacOSX11.3.sdk/System/Library/Frameworks/CoreWLAN.framework/Versions/A/Headers/CWInterface.h): Apple SDK mirror; IBSS creation deprecated in macOS 11.
- [Android Wi-Fi P2P API source](https://github.com/Reginer/aosp-android-jar/blob/main/android-35/src/android/net/wifi/p2p/WifiP2pManager.java): Android SDK source mirror; `createGroup` and legacy Wi-Fi clients.
- [Android Wi-Fi Aware API source](https://github.com/Reginer/aosp-android-jar/blob/main/android-35/src/android/net/wifi/aware/WifiAwareManager.java): Android SDK source mirror; availability, publish and subscribe APIs.
- [Nearby Swift package](https://github.com/google/nearby/blob/main/Package.swift), [connection manager](https://github.com/google/nearby/blob/main/connections/swift/NearbyConnections/Sources/ConnectionManager.swift) and [Apple hotspot client](https://github.com/google/nearby/blob/main/internal/platform/implementation/apple/wifi_hotspot.mm).
- [Valve GameNetworkingSockets](https://github.com/ValveSoftware/GameNetworkingSockets): Steam-independent transport and its Steam-specific service boundaries.

Live Apple/Android/Steam documentation domains were blocked by this environment's
network policy during this review. The API claims above use public SDK mirrors
and vendor-maintained source; physical interoperability remains untested.

Native implementation references inspected in this pass:

- [NetworkManager Wi-Fi P2P D-Bus interface](https://github.com/NetworkManager/NetworkManager/blob/main/introspection/org.freedesktop.NetworkManager.Device.WifiP2P.xml).
- [NetworkManager activation/lifetime options](https://github.com/NetworkManager/NetworkManager/blob/main/introspection/org.freedesktop.NetworkManager.xml).
- [Microsoft advertiser/session ownership sample](https://github.com/microsoft/Windows-universal-samples/blob/main/Samples/WiFiDirect/cs/Scenario1_Advertiser.xaml.cs).
- [BLE peripheral adapters](https://github.com/rohitsangwan01/ble-peripheral-rust).
- [NetworkManager Rust bindings](https://github.com/freedesktop-rs/nmrs).
- [Apple Rust framework bindings](https://github.com/madsmtm/objc2/tree/master/framework-crates/objc2-multipeer-connectivity).
