# Launcher window and plugin timing baseline

The launcher uses a 620 logical-pixel width, a 14px outer radius, an opaque theme
surface on a transparent window, and 40px application rows. The Manager and
shared keycap implementation are unchanged. The application list keeps a steady
420px height when results exist; settled empty results and plugin/action views
request a smaller height. Pending plugin queries keep the previous window size.
Position is restored after the resize where the window system exposes it;
Wayland controls placement itself. No resize animation, blur or periodic timer
is introduced. Native transparency, shadow and geometry require testing with
tiny-skia on each compositor (transparent corners may not work everywhere).

## Measure before changing process lifecycle

The `dev-tools` build adds bounded, in-memory first/latest successful plugin
query observations to System > Performance Lab > resource sampling. The last
activation-index scan and current-generation error count are reported too.
Measurements include worker queue time, package validation, authorization and
settings, process creation (including executable resolution), Hello/Ready,
query exchange and validation, artwork preparation, worker total, and time from
query input/dispatch to acceptance by the UI. They are wall-clock durations;
not all phases are exhaustive and the input-to-reply time is not first paint.
No expression, query text, context or returned result is included in the report.

1. Restart the launcher with a developer installation. Open it and type a complete
   expression, e.g. `1+1`. Let the result settle without activating the copy action.
2. Edit the expression to `1+12`, let it settle, then dismiss the launcher.
3. Open Manager from the tray, go to System > Performance Lab, and sample resources.
4. Compare first/latest accepted replies for the same plugin. Repeat after a
   restart if necessary. Neither observation guarantees a cold OS filesystem cache.
5. Compare ordinary application search benchmark and hidden physical footprint
   against the previous build.

The runtime still starts a new process per query and cancels superseded queries.
There is no speculative preload or change in authorization, invocation leases,
or child cleanup. Evaluate session reuse after observing native timings. The
instrumentation and reporting are compiled out of ordinary release builds.

Regression checks: `just check`, `just test`, `just lint`, `just check-dev`,
`cargo test -p oml-plugin-runtime --features test-peer,dev-tools`.
