# Declarative plugin settings (Batch 15)

Manager → Extensions → Installed displays statically registered packages and
renders their manifest settings. Inspecting, editing and saving settings never
executes the plugin, grants capabilities or enables it. Installation, enablement
and marketplace controls are separate future work.

## Manifest contract

Add an optional `settings` list to `plugin.ron`. Existing manifests without it
continue to work. For example:

```ron
settings: [
    (id: "precision", label: "Decimal precision", description: "Digits after the decimal point.", kind: Integer(min: 1, max: 15), default: Integer(8)),
    (id: "automatic", label: "Automatic detection", kind: Boolean, default: Boolean(false)),
    (id: "angle", label: "Angle units", kind: Select(options: ["degrees", "radians"]), default: Text("degrees")),
    (id: "label", label: "Display label", kind: Text(max_bytes: 64), default: Text("Calculator")),
],
```

This is illustrative, not the Calculator implementation. The host supports
boolean, bounded signed integer, enumerated string and bounded single-line text.
IDs are stable ASCII identifiers; duplicate IDs/options, invalid defaults and
out-of-range values are rejected. There are at most 32 fields, 16 options per
select and 1024 UTF-8 bytes per text value. No secrets, arbitrary paths, custom
UI, script execution or conditional forms are supported by this schema.

Settings have a separate Save button, so a partially typed integer cannot be
persisted accidentally. Restore defaults updates the draft, then Save commits
it. Switching plugins or refreshing discards unsaved edits. A save checks the
manifest and current effective values against the Manager's last snapshot.
It does not provide a transactional lock against concurrent manual writers.

## Persistence and migration

Each plugin has a private RON file at `config/plugin-settings/<id>.ron` (under
Application Support on macOS, or the XDG configuration root on Linux). Example:

```ron
(version: 1, values: {"precision": Integer(12)})
```

Only values that differ from manifest defaults are stored. Missing fields take
the current manifest default; adding a field does not require migrating data.
Renaming/removing a persisted field or changing its constraints incompatibly
requires an explicit migration or manual repair. Incompatible, corrupted or
unknown data is rejected and preserved, not silently reset. The current Manager
cannot repair corrupt files; back up the original before manually correcting it.
Plugin versions do not own these files. A future installer can preserve them
across upgrades. Do not store credentials in these files.

## Runtime contract

On explicit plugin activation the launcher reads only the selected package's
settings, validates them, and passes effective values in `Query.settings`.
No settings file is accessed during ordinary application search. Example JSON
query data (inside the existing request envelope):

```json
{"text":"2+2","mode":null,"limit":6,"context":null,"settings":{"precision":{"Integer":12}}}
```

An empty settings map is omitted from the wire for older settings-free peers.
The SDK accepts earlier query messages without this field. Rust source callers
must add `settings: Default::default()` to their `Query` initializers. A plugin
with a nonempty settings schema must use the updated SDK to read its values.
The host checks that settings still match the original query before invoking
an action. Changes take effect at the next query, without restarting the daemon.
Native plugins run with the user's permissions; this is not a sandbox.

## Verification

Run `just test-plugin-settings`, `just test-runtime`, `just check-boundaries`,
and the normal and developer build checks. The optional native fixture in
`docs/plugin-search.md` declares all four controls. Rebuild and copy its
manifest and binary into the local package directory. The fixture echoes
`precision` in the result subtitle; it does not implement calculation or use
the other three example settings. In Manager → Extensions → Installed, select
the fixture, change precision from 8 to 12, save and query again. Verify invalid
precision is rejected, settings persist across restarts, Restore defaults plus
Save restores 8, and a query action from before a setting change is rejected.
No fixture is automatically installed or approved.
