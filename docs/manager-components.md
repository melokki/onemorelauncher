# Manager components

Batch 20.3 introduces compact theme-aware button variants in `components/controls.rs`, a shared hover surface in `components/list_item.rs`, and an independent anchored menu in `components/dropdown_menu.rs`. These are Manager-only widgets using Iced's advanced widget API; the launcher retains its existing UI. The menu is 212 logical pixels wide; the trigger is 28 × 28. Menu items are 30 px high. The same palette is used for both built-in themes.

The extension row's navigation button and install/update action are separate hit targets, inside the same hover surface. No second navigation button is rendered. The details update panel uses the same compact update control; it opens the shared review overlay on the current page.

Icons remain optional validated `icon.png` sidecars. The installed icon wins; if absent, the offered icon is used (including from the persisted catalogue). The generic package art remains the last fallback. A successful refresh replaces the previous catalogue; a failed refresh retains it. No independent persistent icon store or SDK/manifest change is introduced.

## Native acceptance checks

- Refresh the catalogue with Calculator 0.1.1 installed and 0.1.2 offered. The offered icon should appear on the list and details page before updating.
- Hover across the extension row, including Update. The background should surround both; Update must not open settings.
- Open the header's three-dot menu; it should anchor to the right, with no layout change. Test outside-click and Escape, arrows and Enter after opening, and Tab/Shift+Tab traversal to the trigger.
- Verify selecting Uninstall opens the existing confirmation, not an inline section. Cancel it and confirm the extension remains installed.
- Open details with an available update; the compact version panel should lead to the normal update review. Update and verify artwork persists, then roll back; missing installed artwork should use the current catalogue artwork.
- Test resizing and scrolling while a menu is open, both themes, and ordinary application search after reinstall.

The custom widget and visual behavior require native validation; no automatic plugin execution or source build behavior is changed.

## Batch 20.4 stabilization

The popup content element belongs to its trigger widget; its text/layout state belongs to a persistent child tree. The temporary overlay borrows both instead of recreating a blank tree for each layout/draw pass. This targets the missing text in the tiny-skia screenshots. Unavailable actions remain visible, are dimmed, and cannot be invoked by mouse or keyboard. Arrow navigation skips them. The trigger retains its compact dimensions.

Single-plugin installation/update reviews and Update all now use the same centered confirmation overlay as local management actions. Opening a review does not change page, filter, selection, or scroll position. Confirming a details-page update is allowed only for the selected plugin and when there are no unapplied settings. A build started there displays progress in place; completion refreshes the snapshot and settings without automatic navigation. Other views keep their existing progress indicators. Source trust and permission review are still required.

Extension rows and preferences use tighter spacing; the plugin header includes its description and status. The Updates count is attached to its tab, catalogue age is calculated on ordinary redraws without polling, and the main scrollbar has a narrower thumb. Refresh and the plugin toggle have hover tooltips.

### Regression checklist (native tiny-skia)

- Open the toolbar menu with a catalogue loaded. Verify both labels and icons appear, including after moving the mouse, opening twice, changing scale or scrolling. Select Storage & caches; confirm navigation occurs only on selection.
- Open the Calculator menu with defaults and no rollback. Verify Restore defaults and Rollback are visible but dimmed, cannot be clicked, and are skipped by keyboard navigation. Uninstall must be visible and open the confirmation. Escape closes without acting. Repeat after changing a preference and after a successful update.
- Start an update from Calculator details. Cancel the review with Escape and by clicking outside. Reopen, confirm, expand build logs, and verify completion remains in details with the new version and preserved settings. Repeat from All, Installed, and Updates; check that each filter remains selected. Test a failed build or cancellation; the old version should remain available.
- Verify catalogue age after opening, refreshing, and reopening with an old cache. Inspect both themes and a narrower window. Verify footer, toast, menu, and dialog do not overlap or unexpectedly scroll.

Unit tests cover persistent menu state reconciliation, disabled-action traversal, catalogue age boundaries and the allowed Marketplace review targets. They do not assert rendered pixels. Actual tiny-skia rendering requires a native smoke test; the component gallery and automated screenshot harness are deferred. Menu glyphs are retained for now to avoid adding another icon rendering path in the stabilization patch.

## Batch 20.8 — design unification

The Extensions interface is the reference for Manager's visual language. Preferences, System and plugin settings share semantic palette values, preference rows, grouped surfaces, control variants and confirmation overlays. Keep the existing persistence and operation handlers separate from the views.

### Status and scrolling

The Extensions list toolbar stays above the scrollable list. The footer shows catalogue freshness for All, Installed and Updates; an active operation takes precedence. A failed refresh identifies the saved catalogue as cached, or reports catalogue unavailability. Full errors remain available in the page. Relative timestamps are evaluated on ordinary redraws rather than a polling subscription.

Diagnostics shows the age of the locally loaded snapshot, not an assertion that the process is still responding. Use Run checks for a new snapshot.

### Component Gallery

In a build with `dev-tools`, open **System → Components**. The gallery demonstrates the same buttons, preference groups, stepper, menu, accordion, confirmation overlay, toast, progress indicator, command console and illustration used by the Manager. Example preferences, notices and log scroll positions are independent of real settings and builds. Copy output copies sample text only. Progress animation is opt-in and stops when leaving the gallery. No real plugin operations are performed there.

Both Performance Lab and the Component Gallery are omitted at compile time in ordinary builds. To inspect dark and light rendering, select the desired theme in Appearance and return to the gallery. Test keyboard navigation and overlays at the minimum window size as well as the default size.

### Regression checks

- Exercise all three Extensions filters with a long list or expanded build console; the toolbar should not scroll away.
- Refresh the catalogue with and without a connection; check footer status and retained error details.
- Check the normal preference save paths, shortcut validation, login entry repair and theme loading. Cancel destructive dialogs with Escape and by clicking outside.
- Run a resource sample and benchmark from Performance Lab; copy both outputs.
- Test gallery controls and notification dismissal without changing a real preference or plugin. Confirm ordinary builds do not expose either development page.

## Keyboard presentation and launcher results

`oml-design-system::keycap` renders compact and regular key hints from the active
semantic palette. The Manager shortcut recorder captures a supported modified
key, then requires Apply before using the existing transactional registration
flow. Escape, navigation and window focus loss cancel recording. Modifier-only
presses and unsupported keys are ignored. Linux global activation is still
managed by the desktop environment; the configured macOS shortcut is not shown
as a registered Linux shortcut. Setup retains manual entry.

The macOS tray uses the existing native menu accelerator API for the registered
activation shortcut. No second global-hotkey registration is made. Verify that
opening via the tray and toggling via the global shortcut each perform exactly
one action on native macOS. No new Preferences or Quit keyboard bindings are
assigned by this change.

The launcher uses manifest names instead of plugin IDs and a bounded local PNG
thumbnail (64 x 64 maximum), cached for the active plugin/version and released
when leaving plugin mode. No plugin code is executed to obtain artwork. The
activation index provides approved display names even before a query returns.
macOS application bundle IDs remain searchable through keywords rather than
being displayed as descriptions. Runtime/session optimization and adaptive
window height are intentionally separate follow-up work.

## Batch 27 — Manager visual refinement

The existing Preferences / Extensions / System navigation remains in place.
Manager tabs and sidebar rows use a Manager-only navigation style, with the
selected text and surface derived from the palette. The sidebar can scroll
independently when needed. Shared page and section headings, 8 × 12 logical
pixel preference-row insets, and inset separators keep grouped controls
consistent across Preferences, System, plugin settings, and the gallery.
Disabled outlined/primary/destructive controls retain a neutral outline. The
extension list distinguishes enabled, disabled and unavailable status with
semantic colors and text, without changing its independent action hit targets.

Persistent configuration and extension errors use a shared inline feedback
surface. Confirmation panels have a bounded, scrollable content area; short
reviews should remain compact. Onboarding and local package inspection use
explicit primary actions, as does applying extension text edits. The existing
confirmation and save handlers are unchanged. The Manager still uses the same
native window size and minimum dimensions (900 × 660 and 720 × 520 logical
pixels); no dependency, renderer, launcher, or keycap changes are introduced.

### Native visual acceptance

- Visit each Preferences and System page at both sizes in both built-in themes.
  Verify the sidebar, grouped controls and headings remain readable, and that
  content scrolls without hiding the top navigation or footer.
- Inspect All, Installed, Updates, and an extension's details page. Check
  enabled/disabled states, menu and update/install actions, and the fixed toolbar.
- Open installation/permission and destructive confirmations; verify short
  dialogs stay compact and long content scrolls to the action buttons. Check
  outside-click, Escape, cancellation and keyboard interaction as before.
- Replay setup; verify Continue, Back and Finish setup and disabled controls.
- Inspect a long error or toast, and the Component Gallery (developer build).
  Verify the existing notice lifetime and dismissal behavior.
- Run a Performance Lab sample; the measurement indicator remains static.

The style regression test checks selected and disabled control colors for both
built-in palettes; native layout and pixel rendering still require smoke tests.

### Workflow recovery checks (Batch 28)

- Built-in theme cards leave the custom path field empty. Only an absolute path
  can be submitted from that field; the existing theme loader still validates
  the file before saving. Invalid files should preserve the last applied theme.
- When a save fails, retryable theme/shortcut input and extension drafts are
  preserved only if their persisted baseline is unchanged. If a concurrent
  edit or an unreadable snapshot is detected, review the refreshed values first.
- Uninstall stays on the extension detail page until success. If removal fails,
  review the refreshed installation state and the error before retrying.
- A manual catalogue refresh reports success; the existing progress and failure
  presentation is retained. Automatic refresh does not clear a save error or
  start while an extension draft is dirty.
- Verify Appearance and the extension select control in both built-in themes,
  including opening and dismissing the dropdown. Test shortcut rejection and
  offline preference saves, and replay the welcome setup.

### Official catalogue marker

Extension list and detail titles use the same compact, theme-aware Official
badge when the extension ID appears in the loaded official catalogue. It
replaces the duplicate Official metadata in the list. This indicates catalogue
membership, not verification of the installed executable or authorization.
Local extensions without a matching catalogue entry retain their Local label.
