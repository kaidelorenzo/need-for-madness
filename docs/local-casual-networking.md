# Nearby multiplayer without internet

Updated: 2026-12-27. Native adapters and physical-radio qualification are separate.

| Path | Native implementation | Current platform coverage |
| --- | --- | --- |
| LAN with discovery | `mdns-sd`, TCP/UDP | Windows, Linux, macOS |
| Bluetooth-only | Shared BLE GATT service with acknowledged writes | Windows, Linux, macOS adapters; physical interoperability and capacity need qualification |
| Bluetooth discovery for hotspot | BLE setup, WPA2 association, TCP/UDP | Windows/Linux hosts, Linux/Windows/macOS clients |
| Wi-Fi Direct | Windows Services; Linux owned wpa_supplicant group | Windows to Windows, Linux to Linux with optional Fedora helper. Hardware qualification pending |
| Apple Multipeer | `multipeerconnectivity-rs` | macOS; native build and hardware qualification pending |

[Windows–Linux Wi-Fi investigation](windows-linux-nearby-wifi.md) records why
NetworkManager remains the ordinary Wi-Fi/hotspot backend while Linux Wi-Fi
Direct uses a separate group interface on the managed station's radio. The Windows Wi-Fi
Direct menu option uses ASP.
Its native session protocol differs from the Linux WPS backend. The separate
Windows hotspot option accepts ordinary Wi-Fi clients.
Mobile game builds and adapters remain future work.

[Wi-Fi Aware](wifi-aware.md) is an additional requested transport, not yet
implemented. Android and iOS/iPadOS expose public APIs; current Linux hostap
sources also include NAN data paths, with additional native-stack and radio
ownership requirements. The examined Apple SDK excludes macOS. Existing Wi-Fi
Direct and Apple Multipeer choices do not imply Wi-Fi Aware support.

## Nearby menu flow

Choose **Multiplayer → Nearby** to open the browser. **Peer-to-peer** offers manual hosting and address entry. **Server** connects to a dedicated server.

The browser lists discovered games, their connection type, occupancy and whether
a race is running. Choose a game, then Join or Spectate. Full/running games only
allow spectating. Choose **Host a public nearby game** to open a separate
connection picker; it shows only modes implemented for this operating system.
The host picker and game details show which desktops support each option.
Windows, Linux and macOS support LAN, Bluetooth and joining hotspots hosted
by Linux or Windows.
Windows and Linux offer separate Wi-Fi Direct modes. macOS offers Apple nearby. Physical
testing across hardware and operating systems is still pending.
Descriptions follow keyboard/controller focus or mouse hover. LAN uses an
existing network; the other choices explain which devices can connect and
whether Wi-Fi will be changed. The hosting choice determines visibility for
the lifetime of the room.

Connection progress distinguishes Bluetooth connection, obtaining hotspot details,
joining Wi-Fi and opening the game lobby. Hotspot creation progress/errors also
appear in the host's lobby. Back cancels the active join and returns to the game
details; Back from the host picker returns to the browser. Re-entering the picker
restores its first choice. Setup snapshots belong to individual attempts so a
canceled task cannot overwrite a newer attempt's progress.

## Hosting and discovery boundaries

The browser combines supported discovery sources. A public room advertises
only through its hosting mode. Room-control transfers preserve that choice.
Only LAN games publish LAN records. A Bluetooth
hotspot listing is a setup offer and is hidden on platforms without a hotspot
client.

For hotspot and Wi-Fi Direct rooms, the lobby can open before the OS supplies
a group address. The host reserves TCP and UDP together on that address when
the hotspot starts or Windows accepts a Wi-Fi Direct session. Pending
or failed setup never opens wildcard sockets. Subsequent Direct sessions must
use the same local group address. Guests bind outgoing control connections,
standby listeners and race sockets to the local address provided by the adapter.
Rejoining requires that address to remain available. These are address bindings,
so ordinary IP routing and firewall rules still apply to the group address.

## Connection ownership and adapter boundaries

The Windows Direct and desktop hotspot paths share one connection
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

Host creation and discovery remain platform-specific. Hotspot host status
is a single starting/ready/failed state. Windows Direct discovery and host setup use
independent snapshots, replaced on retry so old workers cannot publish into the
new setup. There is no backend-inheritance framework or replacement networking
runtime; futures orchestrate I/O and Bevy polls the resulting state.

Linux Wi-Fi Direct uses the optional system helper described below. Windows
continues to use ASP.

## Shared Bluetooth bearer

All three desktops publish the same BLE GATT service and use `bluest` 0.7.0 for
connections. On Linux, the game uses BlueR directly for OPEN and DATA
and selects `WriteOp::Request` because the default Linux write through
`bluest` 0.7.0 sends an unacknowledged command. Windows filters advertisements in a native
watcher before opening devices so unrelated BLE traffic cannot fill the scan
queue. Linux and macOS use `bluest` for scanning. Small server adapters use
BlueR/BlueZ on Linux, `corebluetooth-rs` on macOS and generated Windows SDK
bindings. There are no RFCOMM/L2CAP compatibility modes. Apple Multipeer remains
an independent transport with independent discovery and session ownership.

Every node is a central and a peripheral. OPEN writes carry protocol, node ID
and a local connection epoch. Each side waits for its write acknowledgement
and the other side's encrypted OPEN, in either order. The STATUS characteristic
remains readable for older clients. DATA
writes carry both epochs and a piece of the byte stream. Both directions use
ATT Write With Response; the server acknowledges only after validating and
queuing the value. This avoids a second notification/retransmission protocol.
Chunks respect the negotiated ATT value size (20–512 bytes); bounded ingress
queues reject overflow instead of silently corrupting a reliable stream.

The shared nine-byte beacon carries a 48-bit process identity, protocol and room
flags/counts. Linux publishes it as 128-bit service data. Linux also
sends the compact local name used by macOS, which supplies a service UUID and
local name. Discovery accepts either format without requiring a separate UUID
list. Service data takes priority because BlueZ can cache a device alias.
Windows advertises the game UUID alone and checks that advertising starts.
This avoids repeating the 128-bit UUID in an additional service data section
and keeps the advertisement running as the lobby changes. Windows checks
peripheral support and reports the Bluetooth error from the advertising
status event. A transient Aborted event with error code zero can precede
Started, so Windows keeps waiting within the three-second startup timeout.
While hosting a listed room, Windows checks the advertising status once a
second and logs partial advertisements and stops. On Linux, BlueZ reports the
adapter's total active advertisements. A zero count detects a missing beacon,
but another application's advertisement can mask a loss. On both platforms,
two consecutive inactive checks while idle trigger a restart. A successful
check resets the retry budget. If the restart fails or the next two checks
still show no advertising, the host closes the lobby, logs the failure and
shows the reason in Nearby. Refresh or host again to restart Bluetooth.
If the unlisted beacon fails, it tries publishing only the GATT service for
connections the browser initiates, without waiting for a beacon event. Scanning remains
available even if publication fails. Joining requires a working return path.
Hosting requires a discoverable advertisement. For a busy adapter, Windows
retries once with scanning paused and resumes scanning after hosting.

Leaving Nearby Games releases the browser's radio handles unless a native
lobby, race or hotspot host still needs them. This stops scanning and
advertising once the last session releases its handle. The game leaves
system-wide Bluetooth connections and cached devices alone during browser cleanup.

Browsers read the same nine bytes from a public GATT presence characteristic
when only the game UUID is advertised. This can connect
the devices while browsing, before joining a room. Each browser tracks up to
eight such probes and refreshes successful reads every two seconds. On Linux,
the browser also checks already connected devices for the game service every
four seconds. BlueZ links can outlive the browser that first read them, and
the scan stream skips connected devices. If a host
missed the advertisement before the link opened, it can identify the incoming
OPEN writer by BlueZ address on Linux or by Bluetooth device ID on Windows.
On Linux, a connected device can retain its private address in the BlueZ
object path after pairing reveals its identity address. The host checks
both before choosing the handle for the return connection.
Beacons contain no SSID, Wi-Fi password or private room key. Hidden presence keeps
peer addressing available without listing a public room.

Linux requests LE discoverability on the listed game's advertisement only.
When a listed Bluetooth or hotspot lobby opens on Linux, the game automatically
allows incoming pairing requests if BlueZ was blocking them. This affects the
whole adapter. The game temporarily handles system pairing prompts so the host
can approve or decline each guest in the lobby. Confirm only matching guest
codes or a guest device you can identify. If pairing was already enabled, the
game leaves the system settings and pairing handler alone.

Starting a race, leaving the lobby or losing host status closes the temporary
window and restores the previous settings. Returning to the host lobby opens
a fresh window. The game renews the 120-second BlueZ timeout every 90 seconds
while hosting. If a late renewal misses expiry, the game reopens its window.
An early disable or timeout change stops renewal. After three consecutive
failed checks or attempts to enable pairing, the game closes the lobby and
reports the error. A guest's failed join alone does not close the lobby.
Normal shutdown waits up to two seconds for
cleanup. After a crash, BlueZ still expires the window, but the timeout setting
may remain at 120 seconds.

If BlueZ rejects the full advertisement, Linux retries without the local name
and then with just the service UUID. With the UUID alone, browsers read room
details from GATT. If all formats fail, the browser keeps scanning and serving
GATT. Joining then depends on the host identifying the incoming connection.
For a listed game, Linux also retries with scanning paused. If publication
still fails, the lobby shows the Bluetooth error.

Each stream uses the existing NFMB protocol/identity handshake and two-byte
little-endian length codec, bounded to 16 KiB. The existing Yamux/lobby/GGRS stack
is unchanged. Epochs reject delayed writes from either end of an old connection;
native disconnection and reliable queue overflow close the link visibly. Native
I/O stays off the render and simulation loops.

Bluetooth-only races use the original lobby listener as a relay. Guests need a
Bluetooth link only to that computer. The host forwards guest-to-guest race
datagrams using the sender's connected node ID and the original service ports.
Both endpoints must belong to the committed driver roster. Each driver still
runs the same GGRS simulation and owns their inputs. Transferring room controls
does not move the relay. If the original host leaves, the Bluetooth session
ends because guests have no independent links for electing a replacement.

LAN, Wi-Fi and Apple Multipeer retain their direct race paths. Wi-Fi via
Bluetooth uses Bluetooth only to set up Wi-Fi.

Reliable BLE writes can introduce head-of-line latency. Airtime, peripheral-role
support and simultaneous connection limits are hardware constraints: API checks
and minimum-MTU framing tests do not qualify eight-device racing or custom music
throughput. Browsing reads public presence without pairing. On Windows and
Linux, Join and Spectate check the selected peer's pairing before sending
the encrypted opening write. Existing bonds are reused. Declining stops
setup before the write. On Apple and Android, only a security rejection can
trigger a retry of that write. The Bluetooth setup countdown allows up to
60 seconds for discovery, pairing and the encrypted opening exchange. The OS
may close a pairing dialog sooner. Opening the lobby stream has another
10 seconds. Use Back to decline.

Windows and Linux ask for consent or numeric comparison in the game.
If Windows reports a generic failure before asking for consent, the game
retries pairing once with confirmation alone, still requiring encryption.
It never retries pairing after a prompt or an explicit rejection. Linux
uses a private BlueZ agent for the selected device on outgoing joins.
The host may also see an operating system dialog. On Windows, press Alt+Tab
to switch to the prompt from fullscreen. Pair devices that
require typed entry separately. Apple Multipeer bypasses Bluetooth pairing.

On Windows and Linux, **Settings → Keep Bluetooth pairings** defaults to Off. The choice
applies locally when hosting or joining Bluetooth games and Bluetooth hotspot
setup. The host records existing pairings before publishing the game. Only a
guest identified by an encrypted game opening message can qualify for removal.
If the host cannot check prior pairings it preserves them. The joining device
tracks pairings created by its own request. Each side asks the OS to remove
temporary pairings when its Bluetooth stream closes, including failed setup.
Streams still needed for a race stay open. Existing bonds are left alone.
On Windows, leaving a room also disconnects its Bluetooth streams when
the Nearby browser stays open. Windows can add a separate Classic audio
pairing during LE pairing. The game only removes that companion if it was
absent before pairing and Windows identifies exactly one matching Classic
endpoint in the same device container. A matching name alone is insufficient.
On normal application exit, Windows and Linux stop the Bluetooth workers and
wait up to three seconds for those workers and pending removal jobs to finish.

Cleanup is best effort. A crash, an OS error or a failure before the host
receives the opening message can leave a saved pairing. For regular play
with the same computer, turn the setting on **on both devices** before hosting
or joining. If only one side retains the pairing, forget it in system settings
before pairing again.

On macOS and iOS, [Core Bluetooth](https://developer.apple.com/library/archive/documentation/NetworkingInternetWeb/Conceptual/CoreBluetooth_concepts/BestPracticesForSettingUpYourIOSDeviceAsAPeripheral/BestPracticesForSettingUpYourIOSDeviceAsAPeripheral.html)
handles pairing during encrypted access. If it reports a security rejection,
the game asks before retrying. Android uses the
[system bonding dialog](https://developer.android.com/reference/android/bluetooth/BluetoothDevice#createBond())
after in-game consent. These systems manage saved bonds. Use device settings to
forget a peer. Back stops the game attempt but may leave a system dialog open.

Linux needs BlueZ. macOS needs the Bluetooth usage plist and native Swift/Xcode
build. Packaged Windows builds need the Bluetooth capability and peripheral-capable hardware.
The macOS `DOCS_RS=1` cross-check verifies Rust API use, not native linking.
The [mobile adapter notes](../packaging/mobile-bluetooth.md) describe how to
embed the Bluetooth library. The game currently ships desktop targets only.

To check local BlueZ registration with a powered adapter, run
`cargo test -p nfm-nearby --lib -- bluez_ --ignored --skip live --skip bluez_pairing_window --test-threads=1`.
These checks scan and register unlisted test beacons in all three formats. Confirm actual discovery
with two machines by hosting a listed Bluetooth game on each in turn and
checking that the other sees it appear and disappear.
For live Linux discovery, set `NFM_TEST_PROTOCOL` to the current game protocol
and run `cargo test -p nfm-nearby --lib -- bluez_finds_live_game --ignored`.
With an unpaired host advertising the game UUID, the
`bluez_live_join_reaches_consent` test declines at the first prompt.
The separate `bluez_pairing_window_restores_policy_on_lobby_exit` test requires
`NFM_TEST_ALLOW_PAIRING=1`. It briefly enables incoming pairing on a
non-pairable adapter and verifies that the original settings return.

## Bluetooth-assisted hotspot

On Windows or Linux, choose **Host a public nearby game** → **Wi-Fi hotspot**.
Linux uses NetworkManager. Windows creates an autonomous Wi-Fi Direct group
with [legacy client support](https://learn.microsoft.com/en-us/uwp/api/windows.devices.wifidirect.wifidirectlegacysettings)
so ordinary WPA2 clients can join. Leave Windows Mobile Hotspot off because
it takes precedence over Wi-Fi Direct. Windows hosts need a driver that
supports Wi-Fi Direct. Both host platforms require Bluetooth LE peripheral
support.

The Windows host waits up to 20 seconds for the publisher to start and a
single new wireless adapter to supply a private IPv4 address. It checks for
changes against a snapshot taken before starting the publisher. Ambiguous
addresses fail setup. Losing the publisher or its address closes the Bluetooth
setup service. Leaving the session stops the game's publisher.

Windows, macOS and Linux clients select **Wi-Fi via Bluetooth** in **Nearby
games** and choose **Join** or **Spectate**. The connected BLE setup channel supplies credentials and the
lobby endpoint. The client opens the TCP lobby after Wi-Fi association and IP
configuration. BLE disconnects after setup or cancellation. Races and custom
content use Wi-Fi.

Windows uses WinRT WiFiAdapter with manual reconnection. Packaged Windows
builds need the `wiFiControl` capability. Windows may require location access
to scan. macOS uses CoreWLAN and requests Location Services permission to read
network names. The game does not request coordinates. Use the bundled Info.plist
and build with Xcode and Swift. Both adapters check for a matching WPA2 network
and an IPv4 address on the selected interface in the host subnet. On exit they
attempt to disconnect only if they joined the hotspot and the same network name
is still active. The OS handles reconnection to other networks.

For physical testing, try each guest OS with both Windows and Linux hosts
without shared LAN access. On Windows check the conflict with Mobile Hotspot
and try stopping the hotspot while the game is open. Check Join and Spectate,
cancel during setup, retry, play a race, return to the lobby and leave. Verify
that switching to another network before leaving keeps that connection.
Check permission denial and recovery on each guest.

NetworkManager operations use zbus with volatile profiles and
`bind-activation=dbus-client`. Setup and cleanup share an ownership guard with
Direct setup. Cleanup restores the previous profile only while the app still
owns its activation; an externally changed connection takes precedence. Native
D-Bus lifecycle tests cover explicit close, canceled activation and preservation
of external changes.

## Implemented LAN discovery

`nfm-nearby::lan` uses `mdns-sd` 0.21.7 for `_nfm._tcp.local.` discovery.
The game advertises visible LAN rooms from their physical TCP listener, even
when room-controls ownership transfers or a race temporarily owns the UDP socket.
It withdraws closed rooms. Direct-host rooms stay unlisted. Choose “Host a public
nearby game” then “On this network (LAN)” to advertise. Listings contain a protocol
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

## Linux Wi-Fi Direct backend

`nfm-nearby::direct::linux` uses wpa_supplicant's public D-Bus API directly for
Find, autonomous GroupAdd, negotiation, explicit existing-group joining and WPS
admission. Unlike NetworkManager's P2P activation API, this exposes `join=true`
and does not require a second negotiation for each participant.
The old NM P2P adapter and supplemental ASP probe have been removed.

The desktop service borrows the existing supplicant interface through
`GetInterface`. It leaves the station, its routes and NetworkManager profile
alone. Discovery uses bounded native searches. Before group formation,
the helper checks the selected radio's `iw dev` inventory for a dedicated
P2P management device and requires `NoGroupIface=false`. The supplicant
and driver select compatible channels. Unsupported configurations fail
without an exclusive fallback.

The helper checks the new group interface, role and persistence. A joining
client also checks the selected group owner. On exit the helper disconnects
only the new interface if its group path still matches and restores the P2P
device name only if it still carries the game's tag. The daemon is pinned
by unique bus name. The separate virtual-radio diagnostic retains its
exclusive NetworkManager handoff and restoration tests.

The group uses kernel-assigned IPv6 link-local addresses and the actual interface
scope. It does not invent a DHCP server or guess a subnet. Disabled/unavailable
IPv6 produces a visible failure. The first version admits peers in the lobby;
logical lobby authority and physical group ownership are distinct.

The Linux game requests Wi-Fi Direct only after an explicit search or host
action. Install the [optional Fedora helper](../packaging/fedora/README.md)
on both computers. The system service authorizes the unique caller bus name
through polkit, then opens a shared session on the single managed Wi-Fi adapter. Only that
connection can browse, join or open enrollment. The helper subscribes to
owner loss and rechecks liveness after subscribing. Closing the private bus
connection also releases the lease if the game crashes. The helper itself
must stay running until restoration completes.

A 30-byte P2P device name identifies a compatible Linux game and its initial
lobby snapshot. The host opens push-button enrollment for one station at a
time. Once joined, the guest accepts a current announcement for the selected
game on the group's IPv6 multicast address `[ff12::4e46:4d31]:47001`.
The game binds its ordinary TCP and UDP sockets to the group address.
Interface indexes are local to each kernel. The Wi-Fi transport strips the
link-local zone from shared routes and restores its local index for I/O.
Windows uses Services/ASP and cannot discover this Linux group as a game.

Run the native diagnostic only in an authorized test environment. It detaches
the selected adapter from NetworkManager until teardown.

```sh
cargo run -p nfm-tools -- wifi-direct-probe examples/networking/wifi-direct-probe.toml
```

Set `interface`; use `host = true` for an autonomous group, or select a discovered
peer and `mode = "join_existing"`. The host reopens native push-button enrollment
after each native station authorization. The probe holds the native group, reports its
scoped address and awaits cleanup. The opt-in [virtual-radio lab](../crates/nfm-nearby/tests/native_wifi_direct/README.md)
exercises the actual daemons; ordinary unit tests cover ownership and cancellation
with a private D-Bus service. Neither qualifies physical cross-OS hardware.

## Remaining platform adapters

- macOS hotspot creation would require a supported access point API.
- Qualify Linux Wi-Fi Direct on physical radios and investigate Windows basic P2P interoperability.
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

CoreWLAN supports joining WPA2 hotspots. Its deprecated ad hoc API cannot
create the infrastructure network expected by these clients. The game has
no public API for starting and configuring macOS Internet Sharing. Macs can
host mixed-platform games over LAN or Bluetooth.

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
