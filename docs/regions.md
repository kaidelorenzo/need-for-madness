# Regional servers and planned maintenance

A region can run multiple `nfm-server` instances without a database or separate
room-list service. Each instance owns its rooms and holds an in-memory directory
of the region. Browsing any instance shows all listed rooms in that region;
private invitation keys also resolve across instances. Joining connects directly
to the instance hosting the room. The browser connection moves there after the
new directory responds; gameplay is never proxied through the original instance.

## Running a regional pool

Two local instances are configured in
[region-a.toml](../examples/servers/region-a.toml) and
[region-b.toml](../examples/servers/region-b.toml). Set the same strong secret in
the environment of both processes, then run them in separate terminals:

```sh
export NFM_REGION_SECRET="$(openssl rand -hex 32)"
cargo run --release -p nfm-server -- examples/servers/region-a.toml
cargo run --release -p nfm-server -- examples/servers/region-b.toml
```

When using separate terminals or containers, provision the **same** generated
secret to both. Do not generate a different secret in each process. The config
contains the environment variable's name, never the secret itself.

`name` identifies the region. `bind` is the internal TCP listener;
`advertise` is its peer-reachable endpoint. `public` is this instance's directly
reachable public directory endpoint, distinct from a regional load balancer.
`peers` supplies seed addresses. Authenticated peers exchange membership and
establish a regional mesh; every pair must be reachable. Different region names
or secrets cannot exchange directories or room transfers.

Open the public directory's TCP port and the next 64 TCP/UDP ports for rooms.
Room ports are advertised unchanged; configure firewall/NAT rules accordingly.
The internal listener must be restricted to the regional private network or an
encrypted tunnel. Challenge-bound keyed BLAKE3 authentication protects integrity
and replay across connections, but **does not encrypt** room data. Room transfers
include private credential verifiers and custom content.

A region supports up to 32 instances, with 64 rooms per instance. New room creation
happens on the browser's current instance. Use a regional ingress/load balancer
to distribute initial connections. All instances return the same regional list,
so players do not need to select an individual game server.

## How directory replication works

Each instance publishes only its own rooms. Creation, removal, player counts,
visibility and race-state changes push ordered deltas to peers. New connections
receive a full snapshot; missed revisions request a new snapshot. Heartbeats and
bounded expiry remove unreachable instances' listings without blocking browsers.
Private rooms are replicated internally but filtered from public lists.

Room IDs and invitation keys survive migration. Ownership generations increase
on each move. When two directory records overlap during handoff, the newer
generation wins. The destination publishes its new generation before acknowledging
commit, so the source does not withdraw the old listing first. Discovery expiry
never elects another owner or reconstructs a lost room.

## Rolling maintenance

1. Start a replacement instance with compatible client and internal protocols.
   Seed it from an existing regional instance and allow directory synchronization.
2. Stop routing new ingress connections to the old instance. Keep its directly
   advertised directory and room endpoints reachable during draining.
3. Send **SIGTERM** or Ctrl+C to the old process. A regional instance marks itself
   draining and chooses a connected, nondraining destination. Browser connections
   move automatically and pending create/find requests follow them.
4. Waiting rooms freeze edits and migrate immediately. Running races remain on
   the old instance, discoverable and open to spectators. They return to their
   room when the official race finishes, then migrate. A normal group return can
   also reach this handoff boundary sooner.
5. The process exits successfully after its rooms and browser connections leave,
   including a short forwarding grace for joins already in flight.
   Do not terminate it merely because the usual short shutdown grace has elapsed.

`Service::drain_to` selects an explicit destination for embedded orchestration;
`Service::drain` chooses an available peer. `Service::is_drained` indicates when
shutdown is safe. Without regional configuration, signals retain normal immediate
shutdown behavior. Drain one instance at a time and leave sufficient destination
capacity. If no destination is available, the process logs the reason and keeps
serving rather than discarding its races. A rejected preparation is retried.

The source freezes edits before exporting. The destination stages an unlisted,
fenced copy containing selections, settings, bot configuration, room owner,
spectators, reconnect verifiers, uploaded cars and portable track/music content.
Only an explicit commit activates it. Repeated prepare/commit messages are
idempotent. After committing, the source remains fenced and redirects clients;
it cannot roll ownership back on a timeout. A client retains its source control
connection until the destination accepts its existing identity. Readiness resets
for the next race. Client reconnect tickets and the browser address update to the
new instance.

Staged preparations do not expire unilaterally: once a destination acknowledges
preparation, the source may already have committed even if a network link fails.
They are bounded by room capacity. This favors preserving ownership safety over
silently reclaiming a potentially committed room after a partition.

## Limits

This is planned maintenance, not crash failover. Directory information and room
state are in memory. A restarted process has a new instance identity and learns
its regional directory again; its own lost rooms are not reconstructed. No live
physics, rollback history or race outcome is copied to another authority.

A stable regional ingress, healthy destination, reachable endpoints and sufficient
shutdown grace are deployment responsibilities. DNS/load-balancer changes alone
do not preserve existing TCP connections. Keep the old instance running until it
drains. Updates that change the wire or content format require a separate client
upgrade plan; no legacy protocol compatibility is retained.

Tests cover real multi-instance sockets, simultaneous seed joins, snapshots,
deltas/removals, region/secret rejection, expiry, private-key lookup and waiting
room transfer. A native Bevy test browses through one server, joins another,
continues racing during draining, discovers the running race from the replacement,
returns, migrates and starts the next race.
