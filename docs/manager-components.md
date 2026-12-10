# Manager components

Batch 20.3 introduces compact theme-aware button variants in `components/controls.rs`, a shared hover surface in `components/list_item.rs`, and an independent anchored menu in `components/dropdown_menu.rs`. These are Manager-only widgets using Iced's advanced widget API; the launcher retains its existing UI. The menu is 212 logical pixels wide; the trigger is 28 × 28. Menu items are 30 px high. The same palette is used for both built-in themes.

The extension row's navigation button and install/update action are separate hit targets, inside the same hover surface. No second navigation button is rendered. The details update panel uses the same compact update control; it routes to the existing review workflow.

Icons remain optional validated `icon.png` sidecars. The installed icon wins; if absent, the offered icon is used (including from the persisted catalogue). The generic package art remains the last fallback. A successful refresh replaces the previous catalogue; a failed refresh retains it. No independent persistent icon store or SDK/manifest change is introduced.

## Native acceptance checks

- Refresh the catalogue with Calculator 0.1.1 installed and 0.1.2 offered. The offered icon should appear on the list and details page before updating.
- Hover across the extension row, including Update. The background should surround both; Update must not open settings.
- Open the header's three-dot menu; it should anchor to the right, with no layout change. Test outside-click and Escape, arrows and Enter after opening, and Tab/Shift+Tab traversal to the trigger.
- Verify selecting Uninstall opens the existing confirmation, not an inline section. Cancel it and confirm the extension remains installed.
- Open details with an available update; the compact version panel should lead to the normal update review. Update and verify artwork persists, then roll back; missing installed artwork should use the current catalogue artwork.
- Test resizing and scrolling while a menu is open, both themes, and ordinary application search after reinstall.

The custom widget and visual behavior require native validation; no automatic plugin execution or source build behavior is changed.
