FROM debian:trixie-slim@sha256:a72b4433de1cf7d6bae0c4cee74d0547f58601a643b3375f070c51600d63b6b2
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    qemu-system-x86 linux-image-amd64 network-manager wpasupplicant iw iproute2 \
    dbus python3 python3-dbus busybox-static kmod dnsmasq-base e2fsprogs udev \
    && rm -rf /var/lib/apt/lists/*
COPY nfm-tools guest-init.sh cases.py run.sh /opt/nfm-lab/
RUN chmod 755 /opt/nfm-lab/guest-init.sh /opt/nfm-lab/nfm-tools \
    && mkdir /opt/nfm-lab/root \
    && (tar -C / --exclude=./opt/nfm-lab/root --exclude=./proc --exclude=./sys \
        --exclude=./dev --exclude=./run -cf - . | tar -C /opt/nfm-lab/root -xf -) \
    && mkdir -p /opt/nfm-lab/root/dev /opt/nfm-lab/root/proc \
        /opt/nfm-lab/root/sys /opt/nfm-lab/root/run \
    && truncate -s 2G /opt/nfm-lab/rootfs.img \
    && mkfs.ext4 -q -F -d /opt/nfm-lab/root /opt/nfm-lab/rootfs.img \
    && rm -rf /opt/nfm-lab/root
CMD ["sh", "/opt/nfm-lab/run.sh"]
