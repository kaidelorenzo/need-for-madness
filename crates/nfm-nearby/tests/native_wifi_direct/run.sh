#!/bin/sh
# Software emulation needs neither /dev/kvm nor privileged host networking.
set -eu
log_file=/tmp/nfm-native-wifi.log
if ! timeout 240 qemu-system-x86_64 -accel tcg,thread=multi -smp 2 -m 1024 \
    -display none -serial stdio -monitor none -no-reboot -nic none -snapshot \
    -device virtio-rng-pci -kernel /boot/vmlinuz-* -initrd /boot/initrd.img-* \
    -drive file=/opt/nfm-lab/rootfs.img,format=raw,if=virtio \
    -append 'root=/dev/vda rw console=ttyS0 loglevel=3 net.ifnames=0 init=/opt/nfm-lab/guest-init.sh' \
    > "$log_file" 2>&1; then
    cat "$log_file"
    exit 1
fi
cat "$log_file"
grep -q 'NFM_NATIVE_LAB_RESULT=0' "$log_file"
