# Optional Fedora Wi-Fi Direct helper

Use this experimental package for Linux-to-Linux games with one managed
Wi-Fi adapter per computer. Both adapters need a dedicated P2P management
device, concurrent station and group support, and IPv6 link-local addressing.
The driver must support the channel combination used by the access point
and game. Scanning and playing can temporarily reduce Wi-Fi throughput.
Windows uses a different service protocol. For a
Windows and Linux pair, choose Wi-Fi hotspot, Bluetooth or LAN.

## Build and install

Build on the target Fedora release with the project's Rust toolchain,
native build dependencies and `rpm-build`. From the repository root, run
`packaging/fedora/build-rpm.sh`. The script packages the locked release
binary under `target/fedora/RPMS/`. The RPM is unsigned and intended for
local testing. Build and install only from a checkout you trust.

Use release 0.1.0-2 with the updated game on both machines. The game
requests a shared session explicitly and refuses the old exclusive helper.
After upgrading a running helper on regular Fedora, exit active games and
restart the service or reboot so D-Bus uses the updated binary.

On regular Fedora, use `sudo dnf install ./target/fedora/RPMS/*/nfm-wifi-direct-0.1.0-2.*.rpm`.
On Silverblue, use `sudo rpm-ostree install ./target/fedora/RPMS/*/nfm-wifi-direct-0.1.0-2.*.rpm`
on the host, then reboot into the new deployment. Install the package on
both computers. Start the game as your usual desktop user. D-Bus starts
the helper on demand. No service enablement is necessary.

## Play

1. Stay connected to your normal Wi-Fi network. Open **Multiplayer → Nearby**.
2. On the host, select **Host a public nearby game → Wi-Fi Direct** and
   approve the system authorization request. Note the four-character game ID.
3. On the other computer select **Search Wi-Fi Direct** and authorize it.
   Match the Linux game ID. Discovery shows the initial lobby snapshot.
4. When the guest is ready, choose **Allow one Wi-Fi Direct guest** on the
   host. The guest should press **Join** within 45 seconds. Repeat for the
   next player. Push-button enrollment can admit a nearby device during
   the window. Only open it when an expected guest is present.
5. Leave the session to release the game group. NetworkManager keeps
   managing the internet connection throughout discovery and play.
   The group owner must stay connected. The game uses UDP 47001 for IPv6
   group announcements and the lobby's TCP/UDP port for play.

The helper checks the radio layout with `iw dev` before hosting or joining.
If it cannot establish a separate group, it reports an error. It never
falls back to disconnecting the station. The optional `wifi-direct-probe`
diagnostic is separate and still takes exclusive control in the virtual lab.

The helper never changes the default supplicant bus policy. The active
local user must authorize each new lease with administrator credentials.
A missing package leaves the other game modes available. For troubleshooting
check `journalctl -u nfm-wifi-direct.service` and the game log.

Exit the game before removing the helper. Use `sudo dnf remove nfm-wifi-direct`
on Fedora or `sudo rpm-ostree uninstall nfm-wifi-direct` and reboot on Silverblue.
