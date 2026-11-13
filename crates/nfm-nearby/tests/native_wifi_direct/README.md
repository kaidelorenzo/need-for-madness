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
instances of our Linux client adapter. The group owner is controlled by our
actual Rust adapter through NetworkManager.

The lab verifies initial negotiation, a third participant admitted through an
explicit native WPS operation, retention of the original participant, native IP
lookup and normal Rust lease cleanup. It sends uniquely tagged Ethernet frames
through the simulated wireless interfaces, including between clients. Ordinary
IP sockets within this single guest namespace could shortcut through loopback,
so these checks deliberately prove wireless frame delivery rather than claiming
an end-to-end multiplayer UDP qualification.

It then observes whether the Rust adapter can join an existing autonomous group
with stock NetworkManager. Debian's NM 1.52.1/wpa_supplicant 2.10 timed out in the
investigation, while a separate explicit native-join control succeeded. A
nonzero probe result is accepted as this known observation only if NM records a
`supplicant-timeout`; unrelated failures fail the lab. Future native improvements
may report `SUPPORTED` instead.

`NFM_NATIVE_LAB_RESULT=0` means the diagnostic scenarios completed with their
controls. **It does not mean existing-group joining is supported**: read the
`stock_nm_existing_group_join` observation. This is not enabled in ordinary Cargo
tests or CI. Eight-device capacity, Windows interoperability, adapter-specific
behavior, permissions for a normal desktop user and in-game UI remain separate
qualification work.

No native-call interception or modified NetworkManager is included in this
fixture. The separate argument-isolation experiment is described in
[the investigation](../../../../docs/windows-linux-nearby-wifi.md).
