# Launcher window and plugin timing baseline

The launcher uses a 620 logical-pixel width, a 14px outer radius, an opaque theme
surface on a transparent window, and 40px application rows. A 2px clear
inset separates the rounded panel from the native surface edge; the 620px
outer width and 14px total content inset are preserved. This is a visual
experiment, not a confirmed native shadow fix. The Manager and
shared keycap implementation are unchanged. The application list keeps a steady
420px height when results exist; settled empty results and plugin/action views
request a smaller height. A single settled plugin result uses 216px instead
of 232px; status-only views retain 232px for wrapped details. Pending plugin
queries keep the previous window size. Application and action lists reserve a
small gutter for a passive viewport indicator, shown only when more than six
rows exist. The Actions viewport follows the same centered selection rule as
application search. Existing keycaps and keyboard/wheel controls are unchanged.
Position is restored after the resize where the window system exposes it;
Wayland controls placement itself. No resize animation, blur or periodic timer
is introduced. Native transparency, shadow and geometry require testing with
tiny-skia on each compositor (transparent corners may not work everywhere).

## Measure before changing process lifecycle

The `dev-tools` build adds bounded, in-memory first/latest successful plugin
query observations to System > Performance Lab > resource sampling. The last
activation-index scan, first/latest window-open task, first/latest focus
acquisition and current-generation error count are reported too. Measurements
include worker queue time, package validation, authorization and settings,
process creation (including executable resolution), Hello/Ready, query exchange
and validation, artwork preparation, worker total, and time from query
input/dispatch to acceptance by the UI. They are wall-clock durations; not all
phases are exhaustive and the input-to-reply time is not first paint. Focus
acquisition is a closer proxy for the launcher becoming interactive than the
window-open task, but it is still not a first-paint measurement. No expression,
query text, context or returned result is included in the report.

1. Restart the launcher with a developer installation. Open it and type a complete
   expression, e.g. `1+1`. Let the result settle without activating the copy action.
2. Edit the expression to `1+12`, let it settle, then dismiss the launcher.
3. Open Manager from the tray, go to System > Performance Lab, and sample resources.
4. Compare first/latest accepted replies for the same plugin. Repeat after a
   restart if necessary. Neither observation guarantees a cold OS filesystem cache.
5. Compare the first window-open task with the first focus-acquisition timing.
   If the gap is large, the delay is likely after window creation rather than in
   application discovery.
6. Compare ordinary application search benchmark and hidden physical footprint
   against the previous build.

The runtime still starts a new process per query and cancels superseded queries.
There is no speculative preload or change in authorization, invocation leases,
or child cleanup. Evaluate session reuse after observing native timings. The
instrumentation and reporting are compiled out of ordinary release builds.

Regression checks: `just check`, `just test`, `just lint`, `just check-dev`,
`cargo test -p oml-plugin-runtime --features test-peer,dev-tools`.

## Batch 23 visual acceptance (native desktop)

- Open and dismiss repeatedly in both themes; check the rounded panel against
  light and dark backgrounds, including at non-integer display scaling. The
  compositor may still draw a rectangular native outline or shadow.
- Navigate the application list by keyboard and wheel from first to last result;
  the indicator should follow the visible range and disappear for six or fewer
  results. Search field and footer must not shift horizontally.
- Type `1+1` and edit the expression rapidly. The settled result should fit in
  the 216px window; pending results must retain their previous window height.
  Check that all footer keycaps and copy behavior match the preceding build.
- Search for an absent application; check discovery, empty and error states.
  Use the existing calculator and developer test peer to inspect empty replies,
  query failures and multi-action menus. No additional plugin is needed.
- Open Actions, move through a list longer than six entries, and verify that
  clicking or invoking a visible choice still targets the original action.
  Return with Escape; the search field must recover focus.
- Repeat on macOS and Linux (including Wayland where available). Do not treat
  passing geometry unit tests as evidence of correct native compositing.

Known limitation: the native outer rectangle remains visible in the supplied macOS screenshots; native transparency requires further investigation.
