# Terminal integration — foundation

The existing named-command activation, private IPC, invocation context grant
and foreground Session lifecycle are sufficient for the first stage of
Editorial's migration. The host remains terminal-agnostic. No new daemon,
terminal emulator, shell integration, terminal command execution or plugin is
introduced in this batch.

## SDK convention

`oml_plugin_sdk::terminal::TmuxTarget` is an optional helper for Terminal,
Just, Recipes and other plugins that explicitly consume a terminal target.
It uses protocol 1's existing `InvocationContext` fields:

| Field | Required | Meaning |
| --- | --- | --- |
| `cwd` | Yes | Absolute pane working-directory snapshot |
| `terminal.backend` | Yes | `tmux` |
| `terminal.socket` | Yes | Absolute server socket path |
| `terminal.server-pid` | Yes | Positive server PID, decimal |
| `terminal.session` | Yes | Session ID, e.g. `$1` |
| `terminal.window` | Yes | Window ID, e.g. `@2` |
| `terminal.pane` | Yes | Pane ID, e.g. `%3` |
| `terminal.client` | No | Exact tmux client name, if known |

`TmuxTarget::to_invocation()` builds the generic context and
`TmuxTarget::from_invocation(query.context.as_ref())` decodes it. The latter
returns `Ok(None)` when there is no terminal namespace, `Ok(Some(target))`
for a structurally valid snapshot, or an error for an incomplete, unknown or
invalid terminal namespace. Other argument namespaces remain available.
The host does not parse the tmux-specific fields; the consuming plugin must
use the helper and handle errors. The existing generic bounds and protocol
version remain unchanged.

A plugin must declare `InvocationContext` and receive the corresponding
version-specific approval. No context is attached to ordinary app search,
automatic math, prefixes or context-free named commands. Context is retained
across edits in the same explicitly selected command. A changed caller
context invalidates old results, stops the previous worker and drops old view
hints. Context does not get persisted by this change.

## Caller contract and future effects

A terminal caller must capture the intended target before opening the launcher.
Use an explicit socket, server PID and IDs from the same server snapshot;
never infer the target from the launcher's working directory. Terminal IDs are
not names and are scoped to a server. A PID plus socket is a useful identity
check but not a proof of lifetime or authorization (PID reuse is possible).
A plugin must verify that the server, session, window, pane and any requested
client still match immediately before acting. Re-read the live pane cwd and
check it against the captured directory before running a project-specific
command. Do not select another pane or client on mismatch, and never implicitly
start a tmux server. Actions that need a client must fail or ask the user to
select one if it is missing. Native plugins are not sandboxed; the context
grant governs host forwarding, not the plugin's OS permissions.

The next phase will implement read-only tmux discovery and real target
validation in a separate official plugin. Command insertion, execution,
focus restoration and tmux bindings are deliberately deferred. No shared
plugin-to-plugin RPC is necessary for this first stage; future plugins can
consume the same SDK convention without requiring the Terminal plugin process.

## Manual developer fixture

Build and approve the existing developer fixture as described in
[plugin search](plugin-search.md). Then invoke this synthetic example (no tmux
server is contacted; the IDs below are intentionally illustrative):

```fish
oml open --plugin org.example.fixture --mode terminal-context \
    --cwd '/tmp/My Project' \
    --arg terminal.backend=tmux \
    --arg terminal.socket=/tmp/tmux-1000/default \
    --arg terminal.server-pid=1234 \
    --arg 'terminal.session=$1' \
    --arg terminal.window=@2 \
    --arg terminal.pane=%3 \
    --arg terminal.client=/dev/pts/2
```

Expect the row title `%3` and subtitle `/tmp/My Project`. Edit the search
text and confirm the same pane remains visible. Reopen with `terminal.pane=%4`
and confirm the previous result is replaced. Omitting a required terminal
argument produces an error in the fixture, while omitting the entire context
returns no rows. Without the `InvocationContext` approval, the host rejects
contextual activation. No command in this mode sends keys to tmux.

Run the SDK, IPC, runtime and launcher tests:

```fish
cargo test -p oml-plugin-sdk -p oml-ipc
cargo test -p oml-plugin-runtime --features test-peer
cargo test -p one-more-launcher
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p oml-plugin-runtime --all-targets --features test-peer -- -D warnings
```

There is no marketplace or official plugin version change in this batch.
