# Developer builds and performance lab

The Manager's System > Developer page is compiled only with the opt-in
`dev-tools` Cargo feature. This is intentionally independent of `debug_assertions`:
we need optimized builds for meaningful timing measurements. The ordinary
System > Diagnostics page remains in public builds for support information.

## Build and install

Close Manager and quit the installed launcher before replacing either executable.

```fish
~/.local/bin/one-more-launcher quit
just install-dev
```

Open the installed desktop application normally and navigate to System > Developer.
Both binaries must be developer builds for live timings and benchmark support.
`just build-dev` uses `target/dev-tools/release`, separate from `target/release`.
This avoids confusing development artifacts with public release artifacts, at the
cost of an additional build cache. `just install-local` restores ordinary builds
at the same installed paths and preserves existing settings and login entries.
The developer feature is not enabled by default, even in Cargo's debug profile.

## Measurements

- **Sample resources** retrieves live timing counters through the private Unix
  socket, samples both processes via `ps`, and reports companion executable sizes.
  macOS additionally runs `vmmap -summary`; Linux reports peak RSS from `/proc`.
  OS permissions and tool availability can prevent individual measurements.
- First and latest window opening are task-completion times, not first paint.
  Discovery, filter and icon measurements are latest observations, not percentiles.
- **Run benchmark** invokes the companion developer launcher with `--dev-benchmark`
  before it acquires a daemon lock or starts a GUI. The existing synthetic
  benchmark uses 256 apps, 128 usage records and 900 timed queries. It reports min,
  median, p95 and max; no personal history or real app catalogue is used.
- CPU is the value reported by `ps`, not a controlled idle interval. RSS and
  macOS physical footprint are distinct measurements; do not compare them directly.
- Copy each report to the clipboard. No samples are uploaded or retained on disk.

Measure the hidden launcher first, then open it twice, search, dismiss it and
sample again. The Manager is measured separately. The live snapshot retains only
bounded counters, not queries or paths. No periodic sampling or resident worker
is added; resource tools run only on request in a short-lived Manager worker.

## Validation

Run `just check-dev` in addition to the normal workspace checks. Both feature
configurations are exercised by CI. The production variant rejects the developer
IPC opcode and does not compile the developer page, synthetic benchmark command,
or live timing collection. Existing explicitly enabled CLI `--metrics` remains
available independently for troubleshooting. A dedicated first-paint probe,
controlled idle CPU intervals and GPU memory measurements are future work.
