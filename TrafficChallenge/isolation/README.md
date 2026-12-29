# Run a round in Docker

Use a trusted Traffic Challenge checkout on a disposable Unix runner with Python 3.10+,
a local Linux Docker daemon and working CPU, memory and PID limits. Keep the checkout,
the staging directory and the report destination under organizer control. Accept only
compiled Wasm files. Never build an entrant's checkout or Dockerfile.

## Build and smoke test

From the Traffic Challenge root, build the judge once, ahead of accepting submissions.
The build needs the base images and Cargo dependencies. The round runs offline.

```sh
docker build --pull -f isolation/Dockerfile -t traffic-judge:0.4 .
image=$(docker image inspect --format '{{.Id}}' traffic-judge:0.4)
printf '%s\n' "$image"
python3 -m unittest isolation.test_run
python3 scripts/bench.py build runs/starter.wasm
python3 isolation/run.py runs/starter.wasm --image "$image" --scene quick --out runs/smoke.json
```

The unit tests exercise the command, snapshot permissions, input checks, output
channels and timeout cleanup without Docker. The last command exercises the actual
image. Building the trusted starter locally requires the Rust Wasm target described in
the [project README](../README.md). The judge host can instead receive a known-good
starter binary from a separate build machine.

## Run a private pack

Generate a fresh pack before the round and publish its hash. Freeze the image ID,
judge revision, starter, entrant modules and machine settings for the whole round.
Record the image ID separately alongside the report, which already contains the
judge binary hash and the submitted module hashes. Base image tags can move.
Retain the built image if you need to reproduce its exact bytes later.

```sh
python3 scripts/bench.py pack ../private.json --layouts 4 --orders 2
python3 isolation/run.py runs/starter.wasm ../entries/*.wasm \
  --image "$image" --pack ../private.json --reference starter.wasm \
  --repeat 3 --round-timeout 7200 --out runs/round.json
python3 scripts/bench.py report runs/round.json --out runs/round.html
```

The runner requires a new JSON path. It accepts up to 32 regular files of at most
4 MiB each, with unique names such as `team-1.wasm`, and an optional pack up to
1 MiB. The local image defaults to `traffic-judge:0.4`. Set `--image` to the inspected
image ID to guard against retagging. Use `--scene quick`, `--scene all` (default),
`--scene extreme` or an individual course. The judge's `--timeout` applies per seed,
order and repeat. The separate `--round-timeout` defaults to 3,600 seconds for the
whole container. Measure the planned round on known modules before setting a limit.

A rejected module makes the command exit nonzero. A complete JSON report is still
saved when other entries finish. Check for the file before rendering it. A killed
round, missing report or invalid container output requires investigation. Keep reports
and terminal logs private until the pack is retired. Follow the [protocol](../PROTOCOL.md)
for comparisons and publication.

## Boundaries

* The host snapshots only the specified files into a private staging area. The sole
  host bind mount exposes these snapshots read-only. No checkout, credentials,
  writable results directory or Docker socket is passed through.
* One container runs the trusted orchestration script and fixed judge executable.
  Each trial launches a fresh judge process. Wasm compilation and evaluation share
  a one-CPU quota, 2 GiB memory limit, 64-task limit and 256 MiB temporary filesystem.
  The container uses UID/GID 65532, a read-only root, no added privileges, no Linux
  capabilities and no external network. The runner disables Docker log storage,
  bounds diagnostics to 4 MiB and accepts up to 64 MiB of JSON over stdout.
* A round shares the same container, kernel and input snapshots across entries.
  A runtime compromise could expose the pack and other submissions or manipulate
  results. Resource exhaustion can abort the round. Containers do not guarantee
  timing fairness or protect against every host vulnerability. Use an updated,
  dedicated VM without secrets or outbound access for public intake. Verify limits
  on the actual host. Avoid mixing timings across different machines or quotas.
* On a timeout or keyboard interrupt, the wrapper attempts to remove the named
  container. A host crash or forced termination can interrupt cleanup. Check
  `docker ps -a --filter name=traffic-` before the next round.
