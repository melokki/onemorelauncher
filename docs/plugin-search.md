# Plugin search (Batches 13–19)

No plugins are bundled or automatically enabled. A short-lived worker reads
approvals and statically inspects approved manifests once per launcher opening.
Ordinary application keystrokes do not perform filesystem scans, execute plugins,
or send application search queries to plugins. The SDK and runtime are now linked into the launcher. The Manager still
has no runtime dependency.

## Activation

Batch 19 supports declared short prefixes and automatic math recognition. With
Calculator 0.1.1 installed and enabled, type `calc 128*32` or `128*32`.
Enter copies the displayed result and requests dismissal after the clipboard
write. Explicit ID / CLI copy behaviour is unchanged. Alt+Enter still lists
secondary actions. A prefix requires a separating space and nonempty query;
prefixes are ASCII case-insensitive. Math recognition requires a complete
arithmetic-looking expression (not a bare number, application name or ISO
date). Use a prefix or explicit ID for ambiguous expressions. The host does
not evaluate math.

The manifest must declare `Prefix("calc")` and/or `MathExpression`. Automatic
math additionally requires a resolved Boolean setting with ID `automatic` and
value true; this is a host convention using the existing protocol 1 schema.
Calculator defaults to true after explicit plugin enablement. Disable automatic
detection in Manager → Extensions → Installed → Calculator and save, then
close/reopen the launcher. Prefix and explicit activation remain available.
Explicit IDs take precedence over prefix routing, then math routing. Ambiguous
prefix or math ownership falls back to application search; use the full ID.
All rules and approvals are rechecked before running a plugin, including when
an index becomes stale during an open window. No plugin runs merely because it
was inspected. Context is never passed through automatic or prefix activation.

Type `@org.example.fixture hello` into the search field. The `@` and separating
space are required. The selected plugin must declare `Explicit`. The search
field contains the complete activation expression; remove it to return to
application search. Escape dismisses the window. Up/down, scrolling and clicking
select or invoke results; Enter invokes the first declared action.

The CLI also supports:

```text
oml open --plugin org.example.fixture --query hello
oml open --plugin org.example.fixture --mode workspaces --cwd /tmp --arg pane=%12 --query hello
```

Context is caller supplied, not a permission grant. Context is only passed when
both the manifest and the version-specific approval declare `InvocationContext`.
Context is retained when editing the query in the same explicitly selected plugin
and cleared when returning to app search or dismissing the window. Plugin ID and
mode are visible in the results heading. No terminal-specific code is included.
The CLI starts the daemon hidden if necessary and sends a bounded activation
request to the private Unix socket. Acknowledgement means queued, not that the
plugin successfully loaded.

## Manual developer fixture (optional)

The fixture is a test peer, not the Calculator. It echoes the query and its
primary action returns the fixed string `fixture answer`. Its secondary action finishes without copying. It is not installed by
`just install-local`. Build it with `just build-plugin-fixture`.

On macOS, using fish from the repository root:

```fish
set config "$HOME/Library/Application Support/one-more-launcher"
mkdir -p "$config/plugins/org.example.fixture"
cp examples/plugin-fixture/plugin.ron "$config/plugins/org.example.fixture/plugin.ron"
cp target/debug/oml-runtime-test-peer "$config/plugins/org.example.fixture/peer"
chmod 700 "$config/plugins/org.example.fixture/peer"
```

On Linux, set `config` to `$XDG_CONFIG_HOME/one-more-launcher` (or
`$HOME/.config/one-more-launcher` when XDG_CONFIG_HOME is unset). The existing
configuration directory must be private. Do not overwrite another plugin's
approval file. If `plugin-approvals.ron` does not already exist:

```fish
cp -n examples/plugin-fixture/approval.example.ron "$config/plugin-approvals.ron"
chmod 600 "$config/plugin-approvals.ron"
```

If it already exists, merge the example entry into its `plugins` list manually.
This explicitly trusts the local executable. Remove the entry to revoke approval
and dismiss the current plugin view. The package directory is named after the
manifest ID. The approval version must match exactly; this is not cryptographic
verification. Manager installation and approval UI arrive later. Native plugins
run with your account's permissions and are not sandboxed.

Test `@org.example.fixture hello`, then press Enter and paste into a scratch
editor. The clipboard action uses Iced's write task, which does not return a
success acknowledgement. The GUI therefore says that copying was requested.
Press Alt+Enter to open the result action palette; select the second action and verify the clipboard is unchanged. Escape returns to the same search.
Test rapid query edits, Escape during a query, reopening with an ordinary app
search, and CLI activation with context. The fixture accepts context but does not
render it. `just test-plugin-search`, `just test-runtime` and `just test-sdk`
exercise the associated code separately.

## Scheduling and limitations

Only the newest queued query is retained. An in-flight query or action is
cancelled on a replacement or dismissal. Results and row clicks carry a host
query generation; stale responses cannot invoke host effects. The worker owns
its direct child process and reaps it; the GUI never waits on the child's I/O.
At most two worker threads can be live (one active and one cleaning up); when
cleanup cannot keep up, the UI asks the user to retry. Idle app search starts no
plugin worker. Normal quit cancels and joins plugin workers asynchronously.

Each explicit query starts a fresh session. A successful result keeps the session
alive until its first action, another query or dismissal. `Done`, `CopyText`,
`ReplaceQuery`, same-plugin `Navigate` and authorized HTTP(S) URL outcomes are supported.
Numeric quick selection, persistent sessions and background plugins are deferred. Descendant
processes are not contained; only trusted local plugins should be used.

## Named commands (Agenda milestone, batch 2)

The host supports explicit command invocation using the existing contextual CLI:

```text
oml open --plugin org.example.fixture --command schedule
```

The optional `--command` argument selects a declared command ID. It cannot be
combined with `--mode`. Query text is optional. The private IPC activation
payload adds an optional command field; legacy activations omit it. The CLI
acknowledges queueing, not successful execution. A fresh approved package and
its current manifest are checked on the worker before a process is started.
Unknown/removed commands, invalid declarations and disabled plugins fail closed.
The current result view shows the explicit plugin query and command ID; editing
that query retains the command, and a plugin Navigate outcome replaces it with
the requested mode. Dedicated views, command search and global shortcut
registration are not implemented yet. Existing Calculator activation is unchanged.

The optional development fixture now declares `schedule`. Build and install it
using the existing fixture instructions (or use an isolated test configuration),
then invoke the above command. It should show `Fixture schedule` even without
query text. Try an unknown command ID and verify the error; disable the fixture
and verify the command is rejected. No calendar data or Agenda binary is required.
Use `just test-sdk`, `cargo test -p oml-ipc`, `cargo test -p one-more-launcher`,
and `just test-runtime` for regression coverage.
