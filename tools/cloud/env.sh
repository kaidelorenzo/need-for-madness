# Source this file in the managed Debian cloud environment only.
export CARGO_HOME=/workspace/.cargo
export RUSTUP_HOME=/workspace/.rustup
export PATH="/workspace/.cargo/bin:/workspace/sysroot/usr/lib/jvm/java-21-openjdk-amd64/bin:$PATH"
export LD_LIBRARY_PATH="/workspace/sysroot/usr/lib/x86_64-linux-gnu:/usr/lib/jvm/java-21-openjdk-amd64/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export NFM_JAVAC=/workspace/sysroot/usr/lib/jvm/java-21-openjdk-amd64/bin/javac
export VK_ICD_FILENAMES=/workspace/sysroot/usr/share/vulkan/icd.d/lvp_icd.json
export WGPU_BACKEND=vulkan
export MESA_SHADER_CACHE_DIR=/workspace/.cache/mesa

case ":${PKG_CONFIG_PATH:-}:" in
    *:/workspace/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig:*) ;;
    *) export PKG_CONFIG_PATH="/workspace/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}" ;;
esac
