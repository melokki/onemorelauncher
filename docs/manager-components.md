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
