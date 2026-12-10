# Native plugin runtime (Batch 12)

The `oml-plugin-runtime` crate is deliberately not linked by either desktop binary yet. Batch 13 will add bounded background work, contextual activation, enabled-plugin configuration and result integration. Existing application search and desktop installation are unchanged.

## Local package layout

```text
ROOT/
  org.example.plugin/
    plugin.ron
    executable-name
```

`discover(ROOT)` inspects at most 256 directory entries and returns static manifest results; it never runs code. `Package::load` checks matching manifest ID, protocol and regular executable files. Symlinks at the root, package, manifest and executable are rejected. The root must be trusted: inspection is not race-proof against concurrent filesystem changes. Installation, registry and provenance verification are future work.

`Session::start` requires host-owned explicit enablement and grants. OnDemand and Session use the same connection primitive. The launcher retains it across edits only for explicitly opened Session commands within the same command and invocation context; ordinary queries retain the existing one-query scheduling. Background manifests are rejected until background scheduling and approval exist. No plugin process or polling starts by default.

The runtime starts a direct child without a shell, using a local Unix socket pair connected to stdin/stdout. stderr is discarded in this batch (bounded diagnostics are future work). A blocking API belongs on a bounded worker, never the UI event loop. Each exchange uses the SDK's bounded JSON frames, a unique request ID, a deadline shared by read/write, and a cancellation flag checked at most every 25 ms during socket waits (not a hard realtime guarantee). Failure or cancellation closes the connection and kills/reaps the direct child; normal shutdown requests an acknowledgement before cleanup. OS process spawn/reaping and filesystem calls are not covered by the I/O deadline. Descendant processes are not contained or killed, and the child's OS permissions and inherited environment are not sandboxed. Only run trusted plugins.

Handshake checks protocol and plugin identity. Query context requires explicit grant; results are validated against the requested limit. Only actions belonging to the most recent successful query are invocable, and invocation consumes that result set. Host-mediated clipboard and URL outcomes require both manifest declaration and grant. Other outcomes are structurally checked. No host effect is executed in this batch; future UI must validate navigation targets and URLs again. A plugin itself can still access any resource the user account permits.

## Tests and manual probe

```sh
just test-runtime
cargo clippy -p oml-plugin-runtime --all-targets --features test-peer -- -D warnings
cargo run -p oml-plugin-runtime --example probe -- list /absolute/path/to/plugins
cargo run -p oml-plugin-runtime --example probe -- run-trusted /absolute/path/to/plugins org.example.plugin 'query'
```

The run-trusted probe command explicitly executes trusted local code without granting context or host effects. Test peer builds are feature-gated and not packaged. Native integration tests cover discovery, explicit enablement, handshake, query and invocation, stale actions, grants, symlinks, malformed frames, wrong response IDs, crash, total timeout, cancellation and shutdown. Tests run on the existing macOS/Linux CI matrix.
