> **Changed for Crumpet Fetch.** This is librqbit-tracker-comms 9.1.0 as published on
> crates.io (Apache-2.0, by the authors of rqbit; the licence's text is
> `LICENSE-APACHE` at the top of this repository), with one change, of December 2026, in
> `src/tracker_comms_udp.rs`: `UdpTrackerClient::new` opened its socket on `[::]` and
> nothing else, so on a system with IPv6 switched off (`ipv6.disable=1`, some containers)
> no torrent session started at all, whatever `SessionOptions::ipv4_only` said. It now
> falls back to `0.0.0.0`. rqbit's main branch had the same line on 2026-12-24. Once a
> release of librqbit has it right, this folder and the `[patch.crates-io]` that points
> at it go.

This package is a dependency of [rqbit](https://github.com/ikatson/rqbit) torrent client.
It can be used by itself too. See more [at the rqbit Github page](https://github.com/ikatson/rqbit).
