# Wi-Fi Aware implementation scope

Investigated 2026-11-13. Wi-Fi Aware (NAN) is separate from Wi-Fi Direct,
ordinary hotspots and Apple Multipeer Connectivity. Discovery support alone
does not provide a game connection.

## Platform evidence

| Platform | Native API | Integration status |
| --- | --- | --- |
| Android | `WifiAwareManager`: attach, publish/subscribe, discovery messages and `WifiAwareNetworkSpecifier` data paths | Public APIs exist on supported hardware. No Android game build or native adapter exists in this repository yet. |
| iOS / iPadOS 26+ | `WiFiAware`: capability queries, paired devices, publisher/listener and subscriber/browser, Network framework connections | Public API; requires supported hardware, native pairing, service declarations and entitlement. No mobile game build or adapter exists yet. |
| macOS | The examined WiFiAware SDK explicitly declares macOS and Mac Catalyst unavailable | Keep Apple Multipeer as a separate, supported adapter. Do not relabel it Wi-Fi Aware. |
| Linux | Current hostap source includes full NAN discovery, scheduling, pairing and NDP control commands | Possible native backend, but not equivalent to stock supplicant discovery support. Kernel, driver, daemon build and radio ownership must be qualified together. No Aware adapter exists yet. |
| Windows | No Wi-Fi Aware application backend established by this investigation | Existing Wi-Fi Direct Services are a different protocol. Do not advertise Aware availability from Direct support. |

These are API findings, not device interoperability results. In particular,
Android and Apple both exposing NAN APIs does not establish that their pairing,
security configuration and application service setup interoperate.

## Integration approach

Reuse the current nearby browser and casual room protocol. Do not add a sixth
game networking protocol or run discovery in the simulation/render schedules.
Show Wi-Fi Aware only after its native adapter is integrated; assess hardware,
permissions, radio availability and connection capacity at runtime. An OS version
alone is not sufficient evidence of availability.

Native discovery metadata should use the same bounded, protocol-checked room
advertisement as the other nearby transports. It is untrusted and must not
override the lobby's content or race settings. Discovery metadata must not
contain private room keys or data-path secrets.

The connection flow is: discover a game, choose Join or Spectate, perform any
native consent/pairing from the game, establish a data path, then open the
existing lobby. Back cancels the attempt and releases its native resources.
The connection lease must survive the lobby-to-race transition. Logical room
ownership remains distinct from ownership of the underlying radio connection.

### Android

Use the public SDK rather than shell commands or Android's private supplicant
socket. Check `FEATURE_WIFI_AWARE` and `WifiAwareManager.isAvailable()`, request
the applicable nearby/location permissions, then attach and retain the session.
An availability change invalidates sessions; do not reuse old peer handles.

Publish/subscribe discovers peers; a `ConnectivityManager` network request
establishes the actual data path. The adapter must wait for the requested
network and its transport information before reporting a successful connection.
The secure responder supplies the service port/transport metadata. Bind sockets
to the returned `Network`, not the application's entire process, and preserve
IPv6 scope. Ordinary Wi-Fi/default routing must not accidentally carry the game
traffic instead.

Closing or canceling releases discovery sessions, network callbacks and sockets.
Callbacks from an old attempt must not complete a new one. The app still needs
Android's ordinary socket permission even though no internet connection is used.

### Apple mobile

Use the WiFiAware and Network frameworks behind a small native Swift boundary.
`WACapabilities.supportedFeatures` and connection limits determine availability.
The examined API connects through paired-device selections; service names are
declared by the application rather than invented at runtime. Native entitlement,
service declarations and pairing are implementation requirements, not optional
packaging details.

The SDK provides realtime data-path parameters. Use those for racing, retain
the native connections for the session, and adapt their traffic to the existing
nearby transport boundary. Cross-platform pairing and data paths require device
tests before the UI promises Android interoperability.

### Linux

The examined current hostap implementation has `CONFIG_NAN` and
`NAN_NDP_REQUEST`, `NAN_NDP_RESPONSE`, `NAN_NDP_TERMINATE`, scheduling and pairing
commands. Its own tests create separate NAN management and NAN data interfaces,
configure availability schedules, discover a service, negotiate an NDP and
verify traffic between the data interfaces. NAN USD discovery alone is not this
backend.

An implementation should delegate discovery, scheduling and secure data paths
to that native stack, using ordinary scoped IP sockets after association. It
must qualify the actual driver and daemon capabilities before taking ownership
of a radio. It also needs the narrow permission/ownership service already
required by Linux Direct; do not make the game root, replace the system daemon,
or assume process-local cleanup survives a crash. Keep NetworkManager managing
ordinary Wi-Fi and other radios.

## Qualification required before enabling a backend

- Build and link the adapter against the actual target SDK/native stack.
- Cover cancellation, stale callbacks, permission refusal, radio unavailability,
  data-path loss and resource release.
- Exercise the actual game lobby, content transfer and race traffic, including
  client-to-client connections and the supported number of participants.
- Test pairing, latency, sustained throughput and cross-platform combinations
  on devices. A successful discovery event is not a successful race connection.

## Source references

The official documentation sites were unavailable through this workspace's
network policy. The following public SDK/upstream-source mirrors were read;
revisions are recorded to make the evidence reviewable.

- [Android Wi-Fi Aware SDK source](https://github.com/Reginer/aosp-android-jar/blob/262f6ae931160011572a5adfe4ec6302585e8f60/android-35/src/android/net/wifi/aware/WifiAwareManager.java)
- [Android network specifier and responder restrictions](https://github.com/Reginer/aosp-android-jar/blob/262f6ae931160011572a5adfe4ec6302585e8f60/android-35/src/android/net/wifi/aware/WifiAwareNetworkSpecifier.java)
- [iOS 26.2 WiFiAware Swift interface](https://github.com/xybp888/iOS-SDKs/blob/4a48e5409f8ea6ac422c44d91b86fa0f8ae010ff/iPhoneOS26.2.sdk/System/Library/Frameworks/WiFiAware.framework/Modules/WiFiAware.swiftmodule/arm64e-apple-ios.swiftinterface)
- [Linux supplicant NAN implementation](https://github.com/greearb/hostap-ct/blob/c0ba42541b715aa3166648b85f97a064dbdd1651/wpa_supplicant/nan_supplicant.c)
- [Linux native NAN tests, including data paths](https://github.com/greearb/hostap-ct/blob/c0ba42541b715aa3166648b85f97a064dbdd1651/tests/hwsim/test_nan.py)
- [Linux supplicant NAN build configuration](https://github.com/greearb/hostap-ct/blob/c0ba42541b715aa3166648b85f97a064dbdd1651/wpa_supplicant/defconfig)
