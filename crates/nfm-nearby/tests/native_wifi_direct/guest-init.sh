#!/bin/sh
# Only the isolated guest creates/manages radios. The host network is untouched.
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
mount -t proc proc /proc 2>/dev/null || true
mount -t sysfs sysfs /sys 2>/dev/null || true
mount -t devtmpfs devtmpfs /dev 2>/dev/null || true
mount -t tmpfs tmpfs /run
mkdir -p /run/dbus /run/wpa_supplicant /run/peer1 /run/peer2
dbus-uuidgen --ensure=/etc/machine-id
/usr/lib/systemd/systemd-udevd --daemon
modprobe mac80211_hwsim radios=3 support_p2p_device=1
udevadm trigger
udevadm settle --timeout=10
dbus-daemon --system --fork --nopidfile
cat > /run/nfm-NM.conf <<'EOF'
[main]
plugins=keyfile
dhcp=internal
no-auto-default=*
auth-polkit=false
[keyfile]
unmanaged-devices=interface-name:wlan1;interface-name:wlan2
[device]
wifi.scan-rand-mac-address=no
EOF
wpa_supplicant -u -B -O /run/wpa_supplicant -g /run/wpa-global -f /run/wpa-nm.log
NetworkManager --debug --config /run/nfm-NM.conf > /run/nm.log 2>&1 &
sleep 4
nmcli radio wifi on
for n in 1 2; do
cat > /run/peer$n.conf <<EOF
ctrl_interface=/run/peer$n
device_name=NFM-native-peer$n
device_type=1-0050F204-1
config_methods=virtual_push_button
p2p_go_intent=0
EOF
wpa_supplicant -B -D nl80211 -i wlan$n -c /run/peer$n.conf -f /run/peer$n.log
done
sleep 3
uname -r
NetworkManager --version
wpa_supplicant -v
python3 /opt/nfm-lab/cases.py
result=$?
echo "NFM_NATIVE_LAB_RESULT=$result"
if [ "$result" -ne 0 ]; then
    tail -n 40 /run/nm.log
    tail -n 35 /run/wpa-nm.log
    tail -n 25 /run/peer1.log
    cat /run/probe-report.toml /run/probe-error.log
fi
sync
/bin/busybox poweroff -f
