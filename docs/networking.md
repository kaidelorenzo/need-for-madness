# Networking library assessment

The runtime currently uses cooperative `nfm-sim::rollback::Session` sessions with
`nfm-net` providing discovery and direct/relayed UDP input delivery. Packet
encoding uses Serde/Postcard instead of a handwritten byte codec.

## GGRS 0.13.0

The executable assessment is
[`ggrs_evaluation.rs`](../crates/nfm-sim/src/ggrs_evaluation.rs). It feeds changing
inputs into the actual simulation, services GGRS save/load/advance requests, and
checks the complete state digest against uninterrupted execution after every
frame. It forces restoration and replay with 1, 3, and 256 players at 30, 60,
and 240 Hz respectively. This qualifies the simulation adapter, not live
256-peer networking or performance.

| Requirement | Assessment |
| --- | --- |
| Cooperative peer-owned inputs and rollback | Supported by GGRS P2P sessions |
| Simulation independent of Bevy rendering/version | Supported by its request API; the executable spike passes |
| Configurable player counts and tick frequency | Builder accepts these settings; the spike covers the roster boundary |
| Direct or server-relayed UDP | A custom `NonBlockingSocket` can implement either; discovery and relay routing still need an application adapter |
| Eight seconds of recoverable prediction at 30–240 Hz | Conflicts with fixed upstream input and pending-output queues of 128 frames |

The packaged source is commit
[`d8e2cf1`](https://github.com/gschup/ggrs/tree/d8e2cf1e16abe5c761ee6b01bab2888084c5e74c).
Its [`input_queue.rs`](https://github.com/gschup/ggrs/blob/d8e2cf1e16abe5c761ee6b01bab2888084c5e74c/src/input_queue.rs)
sets `INPUT_QUEUE_LENGTH = 128`, and
[`network/protocol.rs`](https://github.com/gschup/ggrs/blob/d8e2cf1e16abe5c761ee6b01bab2888084c5e74c/src/network/protocol.rs)
sets `PENDING_OUTPUT_SIZE = 128`. Increasing the public prediction-window setting
does not increase either queue. Our existing contract retains 240 frames at
30 Hz and 1,920 at 240 Hz and resumes when missing inputs repair an exhausted
history. Silently selecting a smaller window would change that behavior.

Keep GGRS as a development-only compatibility test for now. Revisit runtime
adoption if upstream makes both capacities configurable, or if we deliberately
change the recovery contract. This avoids maintaining an upstream fork or
shipping two rollback engines. Adoption would also need real direct/relay
transport tests; the synchronous replay spike does not establish that integration.

## Wire protocol

Protocol 8 uses an explicit `NFMR`/version envelope and a Postcard-derived packet
schema. Peers must use matching builds; there is no protocol-7 compatibility
codec. Canonical content and state fingerprints are separate encodings and did
not change with this migration.

A 1,200-byte fixed serialization buffer enforces the UDP budget. Bounded Serde
visitors reject excessive sequence lengths before allocation, including nested
complete-frame inputs. Domain deserialization validates player counts and control
bits. Semantic validation checks complete frame sizes and player slots, and
rejects trailing data. Complete-frame batch sizes account for worst-case variable
integer widths, tested for every supported roster size.

This is a cooperative protocol. Endpoint/session/nonce checks correlate inputs;
they are not cryptographic authentication. See [architecture](architecture.md#udp-protocol)
for routing, retransmission, confirmation, and the current Internet-play limitations.
