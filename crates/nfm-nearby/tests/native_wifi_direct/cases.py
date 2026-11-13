"""Real Linux P2P investigation, not radio mocks or cross-OS qualification.

One NM-owned radio runs the actual Rust probe; two independent native
supplicants supply participants. AF_PACKET checks actual wireless delivery:
ordinary IP sockets in this single guest namespace could shortcut via loopback.
"""
import os
import secrets
import socket
import subprocess
import time

import dbus

NM = "org.freedesktop.NetworkManager"
ROOT = "/org/freedesktop/NetworkManager"
BUS = dbus.SystemBus()
MANAGER = dbus.Interface(BUS.get_object(NM, ROOT), NM)


def report(*values):
    print("NFM_NATIVE:", *values, flush=True)


def run(*arguments):
    result = subprocess.run(arguments, text=True, capture_output=True, timeout=15)
    if result.returncode:
        raise RuntimeError(f"{arguments[0]}: {result.stderr.strip()} {result.stdout.strip()}")
    return result.stdout.strip()


def cli(role, *arguments, interface=None):
    directory = "/run/wpa_supplicant" if role == 0 else f"/run/peer{role}"
    return run("wpa_cli", "-p", directory, "-i", interface or f"wlan{role}", *arguments)


def prop(path, interface, name):
    properties = dbus.Interface(BUS.get_object(NM, path), "org.freedesktop.DBus.Properties")
    return properties.Get(interface, name)


def until(read, seconds=25):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = read()
        if value:
            return value
        time.sleep(0.25)
    raise TimeoutError("Native operation did not complete")


def group(role):
    return next((name for name in os.listdir("/sys/class/net") if name.startswith(f"p2p-wlan{role}-")), None)


def reset_peers():
    for role in (1, 2):
        interface = group(role)
        if interface:
            cli(role, "p2p_group_remove", interface)
        cli(role, "p2p_stop_find")
        cli(role, "p2p_flush")


def associated(role):
    interface = group(role)
    if role == 0 and interface:
        supplicant = dbus.Interface(BUS.get_object("fi.w1.wpa_supplicant1", "/fi/w1/wpa_supplicant1"), "fi.w1.wpa_supplicant1")
        path = supplicant.GetInterface(interface)
        props = dbus.Interface(BUS.get_object("fi.w1.wpa_supplicant1", path), "org.freedesktop.DBus.Properties")
        if str(props.Get("fi.w1.wpa_supplicant1.Interface", "State")) == "completed":
            return interface
    elif interface and os.path.exists(f"/run/peer{role}/{interface}") and "wpa_state=COMPLETED" in cli(role, "status", interface=interface):
        return interface
    return None


def wireless_frame(source, destination):
    def mac(interface):
        with open(f"/sys/class/net/{interface}/address") as file:
            return bytes.fromhex(file.read().strip().replace(":", ""))

    payload = b"NFM-native-test-" + secrets.token_bytes(16)
    # IEEE local experimental EtherType. No application credentials are logged.
    with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(0x88B5)) as sender:
        with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(0x88B5)) as receiver:
            sender.bind((source, 0))
            receiver.bind((destination, 0))
            receiver.settimeout(3)
            frame = mac(destination) + mac(source) + b"\x88\xb5" + payload
            sender.send(frame.ljust(60, b"\0"))
            data, origin = receiver.recvfrom(2048)
            assert origin[0] == destination and origin[2] != socket.PACKET_OUTGOING
            assert data[:12] == frame[:12] and payload in data
    report("wireless_frame", source, destination, "PASS")


def start_probe(peer, hold, host=False):
    with open("/run/nfm-probe.toml", "w") as file:
        file.write(f'interface = "wlan0"\nscan_seconds = 6\nhold_seconds = {hold}\nhost = {str(host).lower()}\n')
        if peer:
            file.write(f'peer = "{peer}"\nmode = "join_existing"\n')
    with open("/run/probe-report.toml", "w") as stdout, open("/run/probe-error.log", "w") as stderr:
        return subprocess.Popen(["/opt/nfm-lab/nfm-tools", "wifi-direct-probe", "/run/nfm-probe.toml"],
                                stdout=stdout, stderr=stderr)


def project_forms_three_device_group(addresses):
    reset_peers()
    process = start_probe(None, 90, host=True)
    try:
        def ready():
            if process.poll() is not None:
                raise RuntimeError(open("/run/probe-error.log").read())
            return group(0)
        owner = until(ready, 45)
        until(lambda: "local_address" in open("/run/probe-report.toml").read(), 20)
        device = MANAGER.GetDeviceByIpIface("wlan0")
        assert not prop(device, NM + ".Device", "Managed")
        cli(1, "p2p_find", "10")
        until(lambda: "device_name=" in cli(1, "p2p_peer", addresses[0]), 15)
        assert cli(1, "p2p_connect", addresses[0], "pbc", "join") == "OK"
        first = until(lambda: associated(1))
        # The Rust host observes admission and opens WPS for the next client.
        time.sleep(1)
        cli(2, "p2p_find", "10")
        until(lambda: "device_name=" in cli(2, "p2p_peer", addresses[0]), 15)
        assert cli(2, "p2p_connect", addresses[0], "pbc", "join") == "OK"
        second = until(lambda: associated(2))
        assert associated(1) == first
        for source, destination in ((owner, first), (first, owner), (owner, second),
                                    (first, second), (second, first)):
            wireless_frame(source, destination)
        assert process.wait(timeout=110) == 0, open("/run/probe-error.log").read()
        until(lambda: bool(prop(device, NM + ".Device", "Managed")))
        until(lambda: group(0) is None)
        report("owned_wpa_three_device_group_and_nm_restore", "PASS")
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=10)


def existing_group_join_control(addresses):
    reset_peers()
    assert cli(1, "p2p_group_add", "freq=2412") == "OK"
    owner = until(lambda: group(1))
    cli(1, "wps_pbc", interface=owner)
    process = start_probe(addresses[1], 8)
    try:
        joined = until(lambda: associated(0), 55)
        until(lambda: "local_address" in open("/run/probe-report.toml").read(), 15)
        wireless_frame(owner, joined)
        wireless_frame(joined, owner)
        assert process.wait(timeout=30) == 0, open("/run/probe-error.log").read()
        device = MANAGER.GetDeviceByIpIface("wlan0")
        until(lambda: bool(prop(device, NM + ".Device", "Managed")))
        until(lambda: group(0) is None)
        report("native_existing_group_join_and_nm_restore", "PASS")
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=10)


def main():
    addresses = {}
    for role in (0, 1, 2):
        status = dict(line.split("=", 1) for line in cli(role, "status").splitlines() if "=" in line)
        addresses[role] = status["p2p_device_address"].lower()
    project_forms_three_device_group(addresses)
    existing_group_join_control(addresses)
    report("observations_complete", "PASS", "(not full Wi-Fi Direct qualification)")


if __name__ == "__main__":
    main()
