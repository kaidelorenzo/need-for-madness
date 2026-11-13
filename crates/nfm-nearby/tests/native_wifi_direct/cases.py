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
        raise RuntimeError(f"{arguments[0]}: {result.stderr.strip()}")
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
    directory = "/run/wpa_supplicant" if role == 0 else f"/run/peer{role}"
    return next((name for name in os.listdir(directory) if name.startswith(f"p2p-wlan{role}-")), None)


def reset_peers():
    for role in (1, 2):
        interface = group(role)
        if interface:
            cli(role, "p2p_group_remove", interface)
        cli(role, "p2p_stop_find")
        cli(role, "p2p_flush")


def associated(role):
    interface = group(role)
    if interface and "wpa_state=COMPLETED" in cli(role, "status", interface=interface):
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


def p2p_device():
    return next(path for path in MANAGER.GetDevices() if prop(path, NM + ".Device", "DeviceType") == 30)


def find_peer(address):
    device = p2p_device()
    dbus.Interface(BUS.get_object(NM, device), NM + ".Device.WifiP2P").StartFind(
        {"timeout": dbus.Int32(20)}
    )

    def found():
        return next((path for path in prop(device, NM + ".Device.WifiP2P", "Peers")
                     if str(prop(path, NM + ".WifiP2PPeer", "HwAddress")).lower() == address), None)

    return until(found, 20)


def start_probe(peer, hold):
    with open("/run/nfm-probe.toml", "w") as file:
        file.write(f'peer = "{peer}"\nscan_seconds = 6\nhold_seconds = {hold}\n')
    with open("/run/probe-report.toml", "w") as stdout, open("/run/probe-error.log", "w") as stderr:
        return subprocess.Popen(["/opt/nfm-lab/nfm-tools", "wifi-direct-probe", "/run/nfm-probe.toml"],
                                stdout=stdout, stderr=stderr)


def active_group():
    for path in prop(ROOT, NM, "ActiveConnections"):
        if str(prop(path, NM + ".Connection.Active", "Type")) == "wifi-p2p":
            if prop(path, NM + ".Connection.Active", "State") == 2:
                return path
    return None


def project_forms_three_device_group(addresses):
    reset_peers()
    cli(1, "p2p_listen", "60")
    find_peer(addresses[1])
    cli(1, "p2p_find", "15")
    until(lambda: addresses[0] in cli(1, "p2p_peers"), 15)
    cli(1, "p2p_stop_find")
    assert cli(1, "p2p_connect", addresses[0], "pbc", "auth", "go_intent=0") == "OK"
    cli(1, "p2p_listen", "100")
    process = start_probe(addresses[1], 40)
    try:
        def ready():
            if process.poll() is not None:
                raise RuntimeError(open("/run/probe-error.log").read())
            return active_group()

        active = until(ready, 70)
        owner = until(lambda: group(0))
        first = until(lambda: associated(1))
        cli(2, "p2p_find", "10")
        time.sleep(3)
        # A separate native admission operation, not an NM capability claim.
        assert cli(0, "wps_pbc", interface=owner) == "OK"
        assert cli(2, "p2p_connect", addresses[0], "pbc", "join") == "OK"
        second = until(lambda: associated(2))
        assert associated(1) == first
        for source, destination in ((owner, first), (first, owner), (owner, second),
                                    (first, second), (second, first)):
            wireless_frame(source, destination)
        assert prop(active, NM + ".Connection.Active", "State") == 2
        assert process.wait(timeout=65) == 0, open("/run/probe-error.log").read()
        assert "local_address" in open("/run/probe-report.toml").read()
        until(lambda: active not in prop(ROOT, NM, "ActiveConnections"))
        report("project_group_formation_and_cleanup", "PASS")
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=10)


def existing_group_join_control(addresses):
    reset_peers()
    assert cli(1, "p2p_group_add", "freq=2412") == "OK"
    owner = until(lambda: group(1))
    run("ip", "addr", "replace", "10.77.0.1/24", "dev", owner)
    with open("/run/native-dhcp.log", "w") as output:
        dhcp = subprocess.Popen(["dnsmasq", "--no-daemon", "--bind-interfaces", "--interface=" + owner,
                                 "--listen-address=10.77.0.1", "--port=0",
                                 "--dhcp-range=10.77.0.10,10.77.0.30,255.255.255.0,5m",
                                 "--dhcp-option=3", "--dhcp-option=6",
                                 "--pid-file=/run/native-dhcp.pid",
                                 "--dhcp-leasefile=/run/native-dhcp.leases"],
                                stdout=output, stderr=subprocess.STDOUT)
    process = None
    try:
        assert cli(1, "wps_pbc", interface=owner) == "OK"
        find_peer(addresses[1])
        log_offset = os.path.getsize("/run/nm.log")
        process = start_probe(addresses[1], 2)
        code = process.wait(timeout=75)
        # Report the native limitation rather than pretending all functionality
        # passed. A future NM improvement may make this observation supported.
        report("stock_nm_existing_group_join", "SUPPORTED" if code == 0 else "UNSUPPORTED")
        if code:
            with open("/run/nm.log", "rb") as log:
                log.seek(log_offset)
                assert b"supplicant-timeout" in log.read(), "Unexpected native failure, not the known enrollment limit"
            report("project_join_error", open("/run/probe-error.log").read().strip())
        cli(2, "p2p_find", "10")
        time.sleep(4)
        assert cli(1, "wps_pbc", interface=owner) == "OK"
        assert cli(2, "p2p_connect", addresses[1], "pbc", "join") == "OK"
        client = until(lambda: associated(2))
        wireless_frame(owner, client)
        wireless_frame(client, owner)
        report("explicit_native_join_control", "PASS")
    finally:
        if process and process.poll() is None:
            process.terminate()
            process.wait(timeout=10)
        dhcp.terminate()
        dhcp.wait(timeout=10)
        reset_peers()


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
