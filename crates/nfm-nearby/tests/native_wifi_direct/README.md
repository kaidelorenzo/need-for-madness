# Native Linux Wi-Fi Direct investigation

Opt-in Linux/x86-64 integration lab. It runs the actual Rust `wifi-direct-probe`
against real NetworkManager, wpa_supplicant and three `mac80211_hwsim` radios inside
a software-emulated VM. No privileged container, host kernel module, physical
radio or modification to the host's networking is required. Docker must be usable.
The first build downloads Linux packages; allow several GB of temporary storage.

From the repository root, using a Linux/x86-64 `nfm-tools` executable compatible
with Debian 13's glibc (a binary built on a newer host may need a compatible build):

```sh
cargo build --locked -p nfm-tools
lab_dir=$(mktemp -d)
cp crates/nfm-nearby/tests/native_wifi_direct/{Dockerfile,guest-init.sh,cases.py,run.sh} "$lab_dir/"
cp target/debug/nfm-tools "$lab_dir/nfm-tools"
docker build -t nfm-native-wifi-lab "$lab_dir"
rm -rf "$lab_dir"
docker run --rm --network none nfm-native-wifi-lab
```

The daemon and wireless operations run only inside the guest. The VM has no
external network interface and uses a disposable disk snapshot. The fixture's
two participant radios use independent native supplicants; they are **not**
instances of our Linux client adapter. The Rust adapter takes ownership of wlan0
from NetworkManager, then performs native supplicant group operations directly.

The lab forms an autonomous owner group, admits two participants sequentially,
checks owner/client and client/client wireless frames, reads the Rust group's
scoped link-local IPv6 endpoint, and verifies that closing removes the group and
restores NetworkManager. It then tests the actual Rust client explicitly joining
an already-running autonomous group, followed by the same cleanup checks.

Station authorization after WPS/key exchange, rather than provisional membership, controls admission of the
next participant. Successful registration disables the previous PBC window;
opening a replacement before completion can silently close the new window.

Ordinary IP sockets in this guest namespace can shortcut through loopback. The
uniquely tagged Ethernet-frame checks prove wireless delivery; they do not claim
an end-to-end multiplayer UDP qualification. `NFM_NATIVE_LAB_RESULT=0` means both
native scenarios passed. This lab is opt-in, outside ordinary Cargo tests.

Physical radio capacity, Windows interoperability, normal desktop permissions and
the Linux in-game permission broker/UI remain separate qualification/integration
work. No modified NetworkManager or native-call interception is used.
