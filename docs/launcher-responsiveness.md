# Launcher window and plugin timing baseline

The launcher uses a 620 logical-pixel width, a 14px outer radius, an opaque theme
surface on a transparent window, and 40px application rows. On macOS, the
panel is flush with the native surface; other platforms retain the 2px clear
inset. The 620px outer width and 14px total content inset are preserved.
The Manager and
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
is introduced. On macOS, the launcher uses a non-opaque AppKit window
and clips the native content layer to the same 14-point radius as the panel. This avoids depending
on alpha support in the software framebuffer. The panel is flush with the
window and the background underneath matches the theme. Linux retains the
previous layout; its compositor behaviour needs separate native validation.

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
  light and dark backgrounds, including at non-integer display scaling.
  On macOS the background must be visible outside all four rounded corners.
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

## Native corner acceptance (macOS)

- Open over a white or strongly coloured background and over a dark background.
- Confirm that all four outside corners reveal the desktop and no black frame
  appears around the panel. A normal native shadow is acceptable.
- Check the app list, calculator result, empty results and Actions palette.
- Resize between modes repeatedly, dismiss, reopen and switch themes.
- Verify Retina/non-Retina scaling where available and ensure focus still works.
- Check the launcher log for `Cannot round native launcher window` errors.

This change uses native clipping, not per-pixel alpha in softbuffer. The
renderer, window lifetime and Manager layout are unchanged. Do not mark the
issue resolved before a native visual check. Linux is not addressed by this
macOS-specific bridge.

## Batch 26: discovery and resource sampling

The directory walker uses directory-entry file types, avoiding redundant path
metadata requests for regular files and directories. Discovery roots, order,
recursion limits, bundle/desktop-file eligibility and link handling are retained.
The report separates request-to-UI delivery, actual discovery worker duration,
worker completion-to-UI delivery, catalogue indexing and desktop initialization.
The total may also include thread scheduling. These timings can overlap window
creation; do not add them together as a serial startup budget.

Performance Lab no longer animates its own progress indicator during measurement.
It waits briefly for the initial redraw, samples both process CPU counters over
one shared three-second interval using actual elapsed monotonic time, then runs
memory and marketplace diagnostics. CPU is expressed relative to one core; it
can exceed 100%. ps time precision varies by platform (notably coarse on Linux).
The interval is approximate, includes the measurement code itself and should be
run with no other interaction. There is no continuous sampler or added dependency.

For comparison, restart the launcher and open/dismiss once, then sample. Repeat
with a fresh daemon started hidden, wait until discovery finishes, open/dismiss
three times, and sample again. Compare discovery worker versus UI delivery and
first/latest open/focus, catalogue indexing and desktop initialization. A cold
process does not guarantee a cold filesystem cache. Check the same 116-app
catalogue (allowing actual installed application changes), keyboard input and
native rounded corners. Do not retain native windows or change the renderer
without a measured benefit.
