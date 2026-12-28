# Local dependency patch

Baseline: iroh 1.7.0, upstream `https://github.com/n0-computer/iroh`, the revision in `.cargo_vcs_info.json`. Copied
from the published crates.io source on 2026-12-13, without its `Cargo.lock`. The licence files the crate ships are
retained. Three changes in `src/net_report.rs`, one in `src/socket.rs` and `src/endpoint.rs`, and one in `src/socket.rs`.

# A kept address-discovery connection answers the next report

`src/net_report.rs`, `run_probe_v4` and `run_probe_v6`: the connection's `observer` starts with the report the probe
has just made, not with nothing.

Upstream keeps one address-discovery (QAD) connection to a relay for each family, so that a later report reads the
address from it (`QadConns::current_v4`, `current_v6`) and probes nothing. That read asks the `observer`, and upstream
fills the `observer` only when the relay reports an address a second time, which it does when the address changes. So
the kept connection never answers, `needs_v4_probe` is true in every report, and every report (one every 20 to 26
seconds, for as long as the endpoint lives) opens a new QUIC connection to every relay, for each family that has an
address: a TLS handshake each, with its certificate chain verified. The new connections are then closed, because one is
already kept.

Seen on 2026-12-13, before the change:

* Linux, 80 s of `athena serve --internet` with `iroh::net_report=trace`: 4 reports (1 full, 3 incremental), and
  "v4 QAD probe starting" 16 times: four relays in each of the four reports.
* A phone (arm64, Android 16), Athena in the background, 12 s of `simpleperf`: 40 % of the process's cycles under
  `webpki` certificate verification, reached from `iroh_relay::quic::QuicClient::create_conn`.

After the change a report that is not full reads the kept connection; every relay is still probed in a full report
(the first, one every five minutes, and one at every major change of network), which is where the preferred relay is
chosen. A kept connection that closes is dropped and probed for again, as before. The measurements after the change are
in `docs/engineering-log.md`, E-007.

What it does not change: a device that has an IPv6 address and no IPv6 route still starts its IPv6 probes in every
report; they cost a lookup and no handshake, since nothing is sent.

# The kept connection owns its watcher

The task that renews the kept address when the relay reports a new one ran under the token of the round of probes
that made the connection, and that token is cancelled when the round has enough answers. So the address kept was the
first one for as long as the connection lasted. The task now belongs to the kept connection (it is aborted when the
connection is dropped, as before) and `QadConn::_handle` is an `AbortOnDropHandle<()>`.

Not tested: a public address that changes under a kept connection. No test here changes one.

# A full report once an hour

`FULL_REPORT_INTERVAL` is an hour, where upstream has five minutes. A full report probes every relay again, by QUIC and
by HTTPS, to choose the preferred relay anew. Seen on Linux on 2026-12-14, `athena serve --internet` with nobody
connected, 9 minutes under `strace` with the two changes above already made: the two full reports in that time (the
first minute and the sixth) sent 37 and 39 kB and received 97 and 92 kB; every other minute sent 1.0 to 1.5 kB and
received 0.4 to 0.8 kB. So the full reports were about nineteen twentieths of an idle endpoint's traffic, some 37 MB a
day of roughly 40.

What it costs: a preferred relay that became slow or went away is chosen again within the hour instead of within five
minutes, unless the network changes, which makes a full report at once, as does a report that found no UDP behind a
captive portal. The measurements after it are in `docs/engineering-log.md`, E-011.

# No periodic report while the device rests

`Endpoint::rest(true)` stops the report made every 20 to 26 seconds; `rest(false)` makes one at once and goes on. Athena
rests the endpoint of a phone whose screen is off (`athena_app::owner::Owner::rest`).

The first change above does not help a phone that suspends: the kept address-discovery connection lives by a keep-alive
every 25 s and dies after 35 s, and a suspended phone sends none, so nearly every report found it dead and shook hands
with every relay again. Seen on 2026-12-22 on a phone (arm64, Android 16) with its screen off, reading the network
thread's CPU time each second for five minutes: about 200 ms of work every 29 s, which is nearly all of the 24 minutes of
CPU the process had used in 51 hours.

What it costs: a public address that changes while the phone rests, with no change the phone itself can see, is known
when it wakes. Until then it is reached through the relay, whose connection stays.

# Fewer reports while nobody answers

While no relay answers in any way, each periodic report waits twice as long as the one before, up to sixteen times 20 to
26 seconds (`Actor::ask_less_while_unanswered` in `src/socket.rs`). A change of the network, and a report that somebody
answered, begin again.

A report that reaches nobody asks for the name of every relay again and again, over IPv4 and over IPv6. Seen on
Linux on 2026-12-28, a desktop service in a network with a route and nobody behind it, under `strace`: 1875 questions for
the four relays in 127 s, in bursts every 20 to 26 seconds, before the change; 1234 in 620 s with it, none of them in the
last six minutes. What remains then is the publishing of the device's address, which waits a second
longer after each time it fails, as upstream has it.

What it costs: a computer that was started without the internet, on a network that does not change when the internet comes
back, is reached through a relay after at most twice the time it was without. One that had a relay before is not affected:
the relay's own connection is tried again by itself.

Upstream knows: n0-computer/iroh issues 4715 (open, the first change proposed, with measurements), 4589 (open: pause
the periodic report while nothing is connected), 4752 (closed: both changes described) and 4523 (closed); pull request
4524 with the first change was closed unmerged. The maintainers' objection, which holds here too: the relay reports an
address again only when the client sends something (its keep-alive, every 25 s), and a kept connection that died is
noticed only when its idle timer fires (35 s). So after a change of the public address that the device itself cannot
see, a report may repeat the old address for up to a minute, where upstream's fresh handshakes would have seen it at
once. A change of the local network makes a full report, which probes anew, and so does every fifth minute. That is
accepted here: a relay path remains meanwhile. Their rule asks for an issue labelled `ready-for-pr` before any pull
request; none of these has it, so nothing was sent from here.

Removal: drop this copy when a released iroh fills the `observer` at once, stops keeping the connection, or pauses the
report while idle. Until then, at every iroh update: copy the new source, make the same changes, and repeat the
Linux count above (it must say four, not sixteen). Upstream `main` (395220b, 2026-12-10) still had the empty `observer`.
