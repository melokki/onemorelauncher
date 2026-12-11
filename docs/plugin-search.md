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
mode are visible in the results heading. The host treats terminal arguments as opaque data. See
[terminal context](terminal-context.md) for the opt-in SDK convention.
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
search, and CLI activation with context. The fixture accepts context. Its `terminal-context` mode echoes a validated
synthetic target for manual testing; normal modes do not render context. `just test-plugin-search`, `just test-runtime` and `just test-sdk`
exercise the associated code separately.

## Scheduling and limitations

Only the newest queued query is retained. Ordinary replacement queries cancel
in-flight work; dismissal or a different command/activation also cancels it.
While the initial explicit command request runs, subsequent edits coalesce;
if it opts into Session, the connection is reused after that request completes.
Results and row clicks carry a host
query generation; stale responses cannot invoke host effects. The worker owns
its direct child process and reaps it; the GUI never waits on the child's I/O.
At most two worker threads can be live (one active and one cleaning up); when
cleanup cannot keep up, the UI asks the user to retry. Idle app search starts no
plugin worker. Normal quit cancels and joins plugin workers asynchronously.

Ordinary search and OnDemand plugins start fresh processes per query. A successful
result keeps the process alive until its first action, another query or dismissal.
Dedicated explicit commands with `lifecycle: Session` reuse the same process
across query edits, empty results and successful actions. The reuse scope is the
same plugin, command, mode and invocation context; changing scope starts a new
process. Each reused query/action rechecks the installed manifest, grants and
resolved settings. An error stops the connection; the next edit or reopening
starts fresh. A successful explicit configuration reload dismisses a command
view to release its snapshot. Changes that do not trigger a configuration
reload (including saved plugin settings and manual file edits) are checked on
the next query/action, not continuously monitored.
`Done`, `CopyText`, `ReplaceQuery`, same-plugin `Navigate` and authorized HTTP(S)
URL outcomes are supported; internal mode navigation still starts a fresh
connection. Numeric quick selection and background plugins are deferred. Descendant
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
The dedicated command search field contains only query text; editing or clearing
it retains the command. A plugin Navigate outcome replaces it with the requested
mode. Command discovery in ordinary application search is not implemented.
Global shortcut registration is supported on macOS (see below). Existing
Calculator activation is unchanged.

The optional development fixture now declares `schedule`. Build and install it
using the existing fixture instructions (or use an isolated test configuration),
then invoke the above command. It should show `Fixture schedule` even without
query text. Try an unknown command ID and verify the error; disable the fixture
and verify the command is rejected. No calendar data or Agenda binary is required.
Use `just test-sdk`, `cargo test -p oml-ipc`, `cargo test -p one-more-launcher`,
and `just test-runtime` for regression coverage.


## Global command shortcuts (macOS)

Installed, enabled extensions can expose commands with `global_shortcut: true`.
Assign or clear a binding in Preferences > Shortcuts or in the extension's
Shortcuts section. Press a modified key to record it; Escape or loss of Manager
focus cancels recording. Recording an extension shortcut applies it immediately
through the existing host preferences transaction. OS conflicts or duplicate
active combinations reject the change, leaving the previous configuration
intact on ordinary registration failure. If a rollback of native registration
itself fails, restart the launcher to reconcile native state.

The host stores assignments in `shortcuts.plugin_commands` in config.ron, keyed
by plugin ID and command ID. The default list is empty; extensions cannot claim
a combination automatically. The launcher owns the registrations and inspects
approved manifests without executing them. Native registration is refreshed at
startup, configuration reload and Manager-managed enable/disable, update,
rollback and removal. Disabling retains saved bindings but removes active
registrations on a successful reload. Uninstall removes assignments; a failed
cleanup or reload is reported. External package edits need a configuration
reload; shortcut activation independently checks current package eligibility.
An unavailable command is not registered, even if an old assignment remains
in config.ron. Startup registration conflicts leave the main shortcut available
if its registration succeeded; resolve conflicting assignments and reload.
`--hotkey` and `--no-hotkey` bypass plugin shortcut registration.

Pressing an assigned shortcut opens the command without search text, or dismisses
its current view if already active. The main toggle returns from a command to
application search. Commands can use either the existing flat results renderer or the richer
host-rendered presentation described below. Linux uses desktop-managed
bindings to `oml open --plugin ID --command COMMAND` (open/focus, not toggle).

### Manual smoke test using the development fixture

1. Run `just build-plugin-fixture` from the main repository. Stage a separate
   local package directory containing `examples/plugin-fixture/plugin.ron` and
   `target/debug/oml-runtime-test-peer` renamed to `peer` (executable, mode 700).
   Use Manager > Extensions > local package installation to inspect, install
   and explicitly enable this trusted development fixture. Do not overwrite
   approval files or an existing package. If already installed, update the local
   test package safely before re-enabling it.
2. Open Preferences > Shortcuts and assign an unused combination to Open fixture.
   If Raycast owns Control+Command+C, remove that binding from Raycast first or
   choose another combination. Try the shortcut outside Manager: the result
   should read `Fixture schedule`. Press it again to dismiss. With the fixture
   open, press the normal launcher shortcut to return to application search.
3. Try a duplicate/unavailable binding. If another application intercepts the
   key before the recorder receives it, cancel recording and free that key in
   the other application. Confirm the previous binding still works.
4. Disable the fixture, confirm its binding no longer activates it, and enable
   again to check restoration. Clear the binding or uninstall the fixture.
5. Restart the launcher and confirm persisted bindings restore. Run the existing
   test suite, including `just test-plugin-settings` and `just check-dev`.

## Dedicated list views (Agenda milestone, batch 5)

The runtime forwards validated `PresentedResults` to the host. A rich response
selects a 760 × 560 logical-pixel window with a five-result viewport, independent
of the number of group headings. The host repeats a group heading when the
visible range starts in its middle. Up/down and mouse wheel move the selection;
Enter and Alt+Enter reuse existing generation-scoped result actions. Escape
closes the action palette first, then dismisses the command. A regular launcher
toggle returns to application search. No new timers or renderer dependencies.

A declared command can request up to the existing protocol maximum of 64
results; ordinary search retains its six-result request limit. The older flat
renderer also bounds its visible rows for commands returning more than six.
Rich search fields use the validated placeholder. During a replacement query,
only layout hints remain; previous rows and action leases are invalidated.
A dedicated command's input is plain query text, including an empty query.
Filtering text reuses the process for an explicit command with `lifecycle:
Session`, or starts a replacement process for OnDemand plugins. Filter metadata
is displayed as a read-only summary until the protocol supports changes. The host owns icons,
semantic colors and window dimensions.

### Preview using the test fixture

Build with `just build-plugin-fixture`. Stage the fixture manifest (version
0.1.2) and the newly built peer together, then install or update through Manager
and enable the fixture. The sample contains 12 fictional events in three groups.
It neither accesses EventKit nor opens meeting URLs. Run:

```text
oml open --plugin org.example.fixture --command agenda-preview
```

Check the summary and group headers, navigate through all 12 results, and filter
with `stand-up` (three matches) and an unmatched string (empty state). Clear
search text to restore all results. Confirm the footer action matches the
selection, the action menu returns to the same selection and the main shortcut
returns to normal application search. Assign an unused global shortcut to
Agenda preview if desired. Verify both themes and rounded corners after resizing.

### Session smoke test (Agenda milestone, batch 6)

Install/update the 0.1.2 fixture and explicitly enable it. Run:

```text
oml open --plugin org.example.fixture --command schedule
```

The result subtitle shows the test peer's process ID and query count. Type and
clear text; the process ID must stay constant and the count must increase as
queries finish (intermediate rapid edits may be coalesced). Invoke Copy or Done,
then edit again: the same process must answer. Press Escape and verify the peer
exits; reopen and check a new process with query count 1. Repeat with the
`agenda-preview` command and a query with no matching events, then clear it.
The original Calculator's automatic activation should be unchanged. In a dev
build, a reused query has no spawn or handshake timing. The authorization timing
includes package revalidation. There is no background polling or calendar data
in this fixture.
