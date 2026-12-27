# Embedding the Nearby Bluetooth adapter

The workspace provides Bluetooth transport and pairing coordination in
`nfm-nearby`. It has no Android Activity or iOS app target. Use the adapter
in a foreground app with a single live Bluetooth node. Neither platform
exposes the desktop game's temporary bond cleanup option.

## Android 13 and later

1. Include `android/src` in the app's Java sources. Merge
   `android/AndroidManifest.xml` and include `android/consumer-rules.pro`
   if shrinking the application.
2. Link the Rust code that calls `nfm_nearby::radio::bluetooth` into the app's
   native library. Load that library before installing the application-scoped
   bridge once from Java.
   ```java
   NearbyBluetooth radio = new NearbyBluetooth(getApplicationContext());
   if (!radio.nativeInstall()) {
       throw new IllegalStateException("Could not install Bluetooth bridge");
   }
   ```
3. Request `BLUETOOTH_CONNECT`, `BLUETOOTH_SCAN` and `BLUETOOTH_ADVERTISE`
   at runtime before starting the node. Handle denied permissions in the app.
   The Bluetooth adapter must be enabled. Hosting requires LE advertising.
4. Keep the host app active through the system pairing prompt. The Java
   adapter serializes operations for each device and reports acknowledged
   writes back to Rust. Back cancels the pending operation. Android owns the
   bond and any active system dialog.

## iOS 17 and later

Merge the Bluetooth usage description from `ios/Info.plist` into the app's
property list. Build on macOS with Xcode. The pinned Core Bluetooth crate
chooses a macOS Swift triple even for iOS. Use the scoped Swift wrapper for
both the library and final app build so SwiftPM builds its bridge for the
same SDK and CPU as the Rust target.

```sh
PATH="$PWD/packaging/ios/toolchain:$PATH" IPHONEOS_DEPLOYMENT_TARGET=17.0 \
  cargo build --locked -p nfm-nearby --target aarch64-apple-ios
```

Link the Swift runtime, Foundation and CoreBluetooth in the host app.
Do not set `DOCS_RS` during a native build. A simulator compile can validate
the interface, but testing pairing requires physical hardware.

## Checking a join

Use the same game protocol version on both devices. Choose a listed game
and join it with a previously unpaired device. Confirm only matching codes.
Repeat with Back during pairing, then with an existing pairing. Check that
the lobby opens only after approval, that another game cannot receive the
old approval, and that existing bonds remain after leaving. Check both host
directions. This covers Bluetooth LE, independent of any mobile Wi-Fi setup.
