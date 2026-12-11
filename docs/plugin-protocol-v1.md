# Plugin protocol v1 (Batch 11)

The `oml-plugin-sdk` crate is the typed contract for native Rust plugins. It is not a runtime, installer, or public stable SDK yet. It has no GUI, process, network or async runtime dependencies. The Launcher and Manager do not link it in Batch 11. The official plugin repository will consume a pinned SDK revision when introduced. A manifest is a declaration and is not a sandbox, an authenticity check or proof of the implementation language.

## Package manifest

`plugin.ron` is readable before executing a package. See `crates/plugin-sdk/examples/manifest.ron`. It specifies an ASCII namespaced ID, display metadata, SemVer package version, exact protocol version, executable basename, lifecycle, capabilities and activation rules. The reader limits input to 64 KiB, rejects unknown fields, unsupported versions, duplicate rules/capabilities and path traversal. A future installer must additionally verify the package, target platform, regular executable file, symlinks, permissions and provenance before activation. Package version and wire protocol version are independent.

Activation rules are explicit mode selection, an exact prefix token followed by whitespace, or a host-owned math-expression classifier. None activates automatically until the user enables the plugin. Background lifecycle requires declared Background capability and separate user opt-in. Prefix conflicts and automatic activation policy are host concerns for Batch 12/13. OnDemand starts only when relevant and may remain alive through the current result/action interaction; Session lasts at most the visible launcher session; Background is separately authorized. Disabled plugins have no process.

## Framing

Host writes UTF-8 newline-delimited JSON to stdin; plugin writes responses to stdout. stderr is diagnostics only. One frame contains exactly one JSON value followed by LF; JSON escaping handles embedded newlines. Max payload 256 KiB (excluding LF), including all results. Empty EOF is normal; malformed or truncated frames close the connection. The reader consumes at most the limit plus one byte per frame. Runtime must enforce deadlines, bound stderr, and terminate/reap children on failure; a size limit alone is not a timeout.

Every request has a nonzero ID, unique within a connection. Responses echo that ID. A request receives exactly one terminal response. Requests and responses use an envelope with a nested `message` tagged by `type` and optional `data`. A plugin must first accept `hello`, then answer `ready` with its exact manifest ID and supported version. Any mismatch fails the handshake. Host performs semantic validation after decoding. Unknown fields/types fail closed. No unsolicited messages or streaming partial results in v1.

```json
{"id":1,"message":{"type":"hello","data":{"protocol":1}}}
{"id":1,"message":{"type":"ready","data":{"protocol":1,"plugin_id":"org.onemorelauncher.calculator"}}}
{"id":2,"message":{"type":"query","data":{"text":"2+2","mode":null,"limit":6,"context":null}}}
{"id":2,"message":{"type":"results","data":{"items":[{"id":"answer","title":"4","subtitle":"2+2","preview":null,"actions":[{"id":"copy","label":"Copy result"}]}]}}}
{"id":3,"message":{"type":"invoke","data":{"query_id":2,"result_id":"answer","action_id":"copy"}}}
{"id":3,"message":{"type":"invoked","data":{"outcome":{"type":"copy_text","data":"4"}}}}
{"id":4,"message":{"type":"shutdown"}}
{"id":4,"message":{"type":"ack"}}
```

The first action is primary; other actions are available to the action palette. Result IDs and action IDs are unique in their scope. The host routes actions only for the current accepted query and verifies the result/action IDs. `cancel` targets a pending request and has its own ID; the plugin acknowledges cancellation and returns a terminal `cancelled` error for the target if still pending. If already completed, cancellation is a no-op. The host always ignores stale results, even if cancellation races completion. Runtime may terminate an unresponsive plugin. On `shutdown`, acknowledge then exit. The protocol is asynchronous-capable, not an async runtime dependency.

## Context and host effects

A query can include a dedicated mode, text, result limit (1–64), and optional invocation context (`cwd`, string arguments). Context is sent only to a plugin with the granted InvocationContext capability and when the user explicitly invokes it with that context. Never send inherited environment variables or unrelated query history by default. Context is untrusted data, not an authorization credential. This is generic groundwork for future Just/terminal workflows, not an Editorial dependency.

`Outcome` supports Done, CopyText, OpenUrl, Navigate and ReplaceQuery. Host-side clipboard and URL effects require separately granted manifest capabilities. Host must validate URLs (allowlisted schemes), navigation, text size, request ownership and current selection. No generic host shell-execution command. A native plugin can itself access the user's OS privileges unless sandboxed separately; users must trust installed code. Source builds can execute build scripts and dependencies too.

Declarative preference schemas, registry metadata, installation, background event delivery, actual runtime scheduling and OS effects are intentionally deferred. Background lifecycle can be declared but is not implemented. v1 is an internal initial contract and may change before public release; version incompatible wire changes explicitly.

## Development

`just test-sdk` runs protocol/manifest contract tests. `just check`, `just test`, `just lint` and `just check-boundaries` remain the workspace gates. `cargo tree -p oml-plugin-sdk` shows its small dependency graph. No plugin is installed or executed by this batch.

### Declarative settings extension (Batch 15)

`Query.settings` is an optional map of effective typed non-secret values.
The SDK defaults missing maps to empty and omits empty maps when encoding.
See [plugin settings](plugin-settings.md) for the RON schema, JSON values,
compatibility rules and limits. Settings-bearing plugins require the updated
SDK. Settings-free peers retain their original wire representation.

### Declarative commands (Agenda milestone, batch 2)

A manifest may declare up to 16 independently invokable foreground commands:

```ron
commands: [
    (
        id: "schedule",
        title: "Open Agenda",
        description: "View your upcoming calendar events",
        mode: "schedule",
        global_shortcut: true,
    ),
],
```

IDs are stable within the plugin; use the pair `(plugin ID, command ID)` as
command identity. IDs and modes use the existing ASCII identifier validation.
Titles and descriptions are required, bounded to 128 and 512 UTF-8 bytes
respectively, and may not contain control characters. Duplicate IDs are rejected.
Commands require `Explicit` activation and a foreground lifecycle. Multiple
commands may target the same mode. `global_shortcut` defaults to false and only
advertises eligibility; it does not reserve a key, enable a plugin or run it.
The host owns shortcut assignments in a later batch.

Omitting `commands` preserves existing manifests and their serialized shape.
Older hosts with strict manifest parsing cannot read manifests containing the new
field. Install the updated host before distributing a command-bearing plugin.
The plugin wire protocol remains version 1: the host resolves a command against
the current approved manifest and sends the existing `Query` with the declared
mode and an empty text value unless the caller supplied text. The command ID is
not a new wire field in `Query`. No new permissions or host effects are granted.

### Declarative list presentation (Agenda milestone, batch 4)

Peers may return `presented_results` instead of `results` to attach optional
presentation metadata to the same flat result list. The runtime validates both
before accepting a query or granting an invocation lease. Existing `results`
messages and the Hello/Ready exchange are unchanged; there is no new capability
or permission. Older hosts do not understand the new response variant and reject
it, so install the updated host before using rich-result plugins. There is no
feature negotiation in this internal milestone.

```json
{"id":2,"message":{"type":"presented_results","data":{"items":[{"id":"first","title":"Example item","subtitle":null,"preview":null,"actions":[{"id":"open","label":"Open"}]}],"presentation":{"search_placeholder":"Filter items…","summary":{"title":"Your schedule","subtitle":"1 event","secondary":{"label":"Next up","value":"Example item"}},"groups":[{"id":"today","title":"Today","subtitle":"10 Dec","result_ids":["first"]}],"rows":[{"result_id":"first","leading_icon":"clock","leading_text":"09:00","tone":"normal","accessories":[{"icon":"video","text":"Meeting","tone":"accent"}]}],"filters":[{"id":"source","label":"Calendar","selected":"all","options":[{"id":"all","label":"All calendars"}]}]}}}}
```

The `oml_plugin_sdk::presentation` module defines the types and validation.
All metadata is optional at the list level. Groups, when present, must partition
all results in the exact flat-list order; empty groups, duplicate group IDs and
unknown results are rejected. Rows reference distinct existing result IDs.
Groups and metadata cannot become action targets: action ownership is still
bound to the query ID, result ID and action ID. Semantic icons and tones are a
closed enumeration; the host controls their actual rendering and accessibility.

Limits: at most 64 groups, one row presentation per result, four accessories
per row, four filters, and 64 options per filter. Filter IDs and option IDs must
be valid and unique within their respective scopes, with an existing selected
option. Presentation text is nonempty when present, bounded by UTF-8 byte length
(128–512 depending on field), and excludes control characters. The existing
query result limit (1–64, currently six in the launcher) and 256 KiB frame limit
still apply. No HTML, URLs as action targets, arbitrary images, colours or widget
code are introduced by the presentation model.

Batch 4 validates and exposes rich metadata on `ResultBatch.presentation`.
The current launcher still renders the existing flat results. Batch 5 will
implement native layout and navigation, including a larger bounded list viewport.
Filters are descriptors only in this batch: there is no filter input event or
selection transport yet. Detail views, provider-specific artwork and session
reuse are separate future work. Plugins must not rely on presentation metadata
for critical warnings or mandatory actions until the host renders it.

### Interactive filters and details (Agenda milestone, batch 10B)

`Query.filters` is an optional map of filter IDs to selected option IDs. It is
omitted when empty. The host offers selection only in a live dedicated Session
command and only for options from the current validated presentation. Selecting
an option issues a new query with the original text and settings; no invocation
context or capability is granted. Selections persist across edits within the
same worker and clear when that worker is replaced. A plugin must return the
selected option in its response and should keep IDs stable within its snapshot.
The host drops selections not acknowledged in a returned presentation. Older
peers that declare filters must be updated before accepting nonempty filter maps.
Legacy peers without filters retain the original query encoding.

Click the filter button or press Alt+Down to open the first filter's keyboard
selection menu. Escape cancels. Rich results with nonempty `preview` also offer
a host-local View details action; it displays the preview as plain text and
retains the original authorized plugin action targets. Viewing details does not
invoke a plugin action or start a new process. Escape returns to the list.

### Foreground interactions (Agenda milestone, batch 13A)

List presentations may specify `preferred_result` (an existing result ID) and
`details_on_activate` (distinct existing result IDs with nonempty previews).
These fields are optional and omitted when unused. They cannot be combined
with a status presentation. The host highlights the preferred result without
invoking it. Activating a detail-target row by keyboard or mouse opens its
host-rendered preview instead of invoking its first action. All original
plugin actions remain available through the action menu and details view.

A successful action on a reusable rich list consumes its invocation lease.
The host keeps the visible list while issuing a fresh query on the same worker,
blocks other actions until the new lease arrives, and restores the previous
selection by ID if it still exists. Failed refreshes discard the retained list.
A clipboard write request is acknowledged in the footer, without replacing the
list. The acknowledgement clears on navigation or another query/action.
Legacy flat results retain their existing copy workflow. Successful URL opens
from a rich command view dismiss the launcher. No new capabilities or host
side effects are granted by the presentation hints. Older hosts reject these
new fields, so update the host and pin the corresponding SDK before publishing
plugins that use them.

### Compact list visuals (Agenda milestone, batch 13B)

`SummaryItem.detail` is an optional nonempty, control-free line of up to
128 bytes, separate from the summary value. `RowPresentation.marker_rgb`
is an optional three-byte sRGB array and requires a leading icon. The host
limits this colour to the identity marker, adjusts it for contrast, and
retains ownership of row text, selected backgrounds and semantic tones.
Omitted fields preserve the previous wire shape. Older hosts cannot read
these new fields when present. A single filter moves into the search header;
while a new query is pending its cached label is disabled and never supplies
an action target. No artwork or executable UI is involved.

### Structured details and explicit settings information

`ListPresentation.details` optionally associates up to eight labelled fields with each existing result ID. Field and optional `action_icons` are host-owned semantic glyphs; action icons must reference an existing action on the same result and no new action targets are created. Existing `preview` remains the fallback and is required for default detail activation.

A manifest may opt in with `settings_mode: Some("settings")`. Manager only queries this mode on explicit user request for an enabled, approved package. The query has empty text, no context or filters, and limit one. Return `PresentedResults` with zero items and `presentation.settings_info` containing a bounded `status` string and optional `choices` (setting ID and value/label options). The metadata must not contain actions or ordinary presentation content. The manifest declares `dynamic_settings: ["field-id"]` for text fields that can receive dynamic choices. Manager checks every choice against the current declared text setting schema and never invokes the plugin's actions. No probing happens at discovery or startup. Older plugins omit both extensions.

### Compact grid presentation (optional)

`PresentedResults.presentation.grid` is an optional host-rendered alternative to
list, status and settings presentations. It requires a summary title, no
secondary summary, and no list groups, row decorations, filters or details.
Existing peers omit `grid`; their wire format is unchanged. A source build
constructing `ListPresentation` by listing every field must add `grid: None`
(or use a default struct update). A host predating grid support cannot render
this new metadata.

The grid has 1–7 columns, up to 6 rows, row-major cells and either zero headings
or one heading per column. A decorative cell has no `result_id`, markers or
highlight; every selectable cell points to exactly one existing result with
one primary action. Cells may have a semantic tone, a highlight and up to three
sRGB marker colours. The result batch must be partitioned exactly between
selectable cells and optional controls. Control roles (`previous`, `next`,
`previous_large`, `next_large`, `reset`) are unique and refer to ordinary
results with one action each; they are not keyboard-selected cells. Preferred
selection, if supplied, must be a cell. The host chooses the first selectable
cell otherwise. This metadata never supplies arbitrary widget code or effects.

The launcher uses a compact fixed logical-pixel window, no search input, and
arrow-key selection (horizontal across the row-major cells, vertical by column;
skip decorative blanks, stop at the edge). Page Up/Down, Shift+Page Up/Down and T
invoke the corresponding control if declared. Enter or a click invokes a cell
via the existing generation and query/action lease checks. Page actions may
return `ReplaceQuery` to load a different grid page while retaining the same
explicit Session command. `ReplaceQuery` uses its replacement query rather
than an extra refresh of the consumed result lease. No calendar computation is
part of the renderer. Cross-mode navigation and a back stack are separate work.

Use the development fixture's `grid-preview` command (fixture v0.1.3) to test
this contract with 42 positions, coloured markers and synthetic pages. It
requires no native calendar access. Activating a sample cell opens a synthetic
list, with an explicit Back to grid result. See `just build-plugin-fixture`.

### Nested queries

A foreground command may use its existing `ReplaceQuery` action to enter a
nested list or status view. Optional presentation metadata `navigation` holds
`prefix` (1–128 bytes, no control characters) and `back_query` (at most 8192
bytes, no control characters, must not start with the prefix). The runtime
rejects a response unless its prefix matches the actual query. The host strips
the prefix from the editable search field, reattaches it on edits, and replaces
the entire query with `back_query` when the user explicitly goes Back. Filters
belong to the nested view and are cleared when leaving it. The metadata cannot
create result targets or change permissions. Grid and settings-info responses
cannot carry nested navigation metadata. Omit the field for existing views.

### Terminal targeting (Terminal foundation)

The optional `oml_plugin_sdk::terminal::TmuxTarget` helper encodes a typed
target into the existing `InvocationContext.cwd` and `arguments` fields.
No new protocol fields, outcomes, capabilities or lifecycle rules are added.
The host continues to validate the generic context and enforce the existing
`InvocationContext` grant. See [terminal context](terminal-context.md) for
the reserved argument convention and target validation requirements.
