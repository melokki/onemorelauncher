use oml_plugin_sdk::{
    framing::{read_frame, write_frame},
    presentation::{Accessory, Filter, FilterOption, Group, Icon, ListPresentation, RowPresentation, Summary, SummaryItem, Tone, MAX_ACCESSORIES, MAX_FILTER_OPTIONS},
    protocol::{Action, Response, ResponseMessage, SearchResult, validate_results},
};
use std::io::Cursor;

fn results() -> Vec<SearchResult> {
    ["first", "second", "third"].into_iter().map(|id| SearchResult {
        id: id.into(), title: format!("Result {id}"), subtitle: None, preview: None,
        actions: vec![Action { id: "open".into(), label: "Open".into() }],
    }).collect()
}

fn presentation() -> ListPresentation {
    ListPresentation {
        search_placeholder: Some("Filter items…".into()),
        summary: Some(Summary { title: "Your schedule".into(), subtitle: Some("3 items".into()), secondary: Some(SummaryItem { label: "Next up".into(), value: "Second item".into(), detail: Some("Tomorrow at 14:30".into()) }) }),
        groups: vec![
            Group { id: "today".into(), title: "Today".into(), subtitle: Some("10 Dec".into()), result_ids: vec!["first".into(), "second".into()] },
            Group { id: "tomorrow".into(), title: "Tomorrow".into(), subtitle: None, result_ids: vec!["third".into()] },
        ],
        rows: vec![RowPresentation { result_id: "first".into(), leading_icon: Some(Icon::CheckCircle), marker_rgb: Some([230, 145, 85]), leading_text: Some("09:00".into()), tone: Tone::Muted,
            accessories: vec![Accessory { icon: Some(Icon::People), text: Some("5".into()), tone: Tone::Normal }] }],
        status: None,
        preferred_result: None,
        details_on_activate: Vec::new(),
        details: Vec::new(),
        settings_info: None,
        grid: None,
        navigation: None,
        filters: vec![Filter { id: "source".into(), label: "Source".into(), selected: "all".into(), options: vec![FilterOption { id: "all".into(), label: "All sources".into() }, FilterOption { id: "work".into(), label: "Work".into() }] }],
    }
}

#[test]
fn rich_result_wire_round_trip_preserves_actions_and_order() {
    let items = results();
    let presentation = presentation();
    assert!(validate_results(&items, 6).is_ok());
    assert!(presentation.validate(&items).is_ok());
    let response = Response { id: 2, message: ResponseMessage::PresentedResults { items, presentation } };
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &response).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("\"type\":\"presented_results\""));
    assert_eq!(read_frame::<Response>(&mut Cursor::new(bytes)).unwrap(), Some(response));
}

#[test]
fn legacy_results_keep_exact_wire_shape() {
    let response = Response { id: 2, message: ResponseMessage::Results { items: Vec::new() } };
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &response).unwrap();
    assert_eq!(bytes, b"{\"id\":2,\"message\":{\"type\":\"results\",\"data\":{\"items\":[]}}}\n");
    assert_eq!(read_frame::<Response>(&mut Cursor::new(bytes)).unwrap(), Some(response));
    assert!(ListPresentation::default().validate(&[]).is_ok());
    assert!(ListPresentation::default().validate(&results()).is_ok());
}

#[test]
fn groups_cannot_omit_duplicate_reorder_or_invent_results() {
    let items = results();
    let base = presentation();
    let mut p = base.clone();
    p.groups[0].result_ids.swap(0, 1);
    assert!(p.validate(&items).is_err());
    let mut p = base.clone();
    p.groups[1].result_ids[0] = "first".into();
    assert!(p.validate(&items).is_err());
    let mut p = base.clone();
    p.groups.pop();
    assert!(p.validate(&items).is_err());
    let mut p = base.clone();
    p.groups[1].result_ids[0] = "unknown".into();
    assert!(p.validate(&items).is_err());
    let mut p = base;
    p.groups[1].id = p.groups[0].id.clone();
    assert!(p.validate(&items).is_err());
}

#[test]
fn rows_and_accessories_are_bounded_and_reference_existing_results() {
    let items = results();
    let base = presentation();
    let mut p = base.clone();
    p.rows[0].result_id = "unknown".into();
    assert!(p.validate(&items).is_err());
    let mut p = base.clone();
    p.rows.push(p.rows[0].clone());
    assert!(p.validate(&items).is_err());
    let mut p = base.clone();
    p.rows[0].accessories = vec![Accessory { icon: Some(Icon::Video), text: None, tone: Tone::Accent }; MAX_ACCESSORIES + 1];
    assert!(p.validate(&items).is_err());
    let mut p = base;
    p.rows[0].accessories[0] = Accessory { icon: None, text: None, tone: Tone::Normal };
    assert!(p.validate(&items).is_err());
}

#[test]
fn filters_require_unique_valid_options_and_a_known_selection() {
    let items = results();
    let base = presentation();
    let mut p = base.clone();
    p.filters[0].selected = "missing".into();
    assert!(p.validate(&items).is_err());
    let mut p = base.clone();
    let option = p.filters[0].options[0].clone();
    p.filters[0].options.push(option);
    assert!(p.validate(&items).is_err());
    let mut p = base.clone();
    p.filters.push(p.filters[0].clone());
    assert!(p.validate(&items).is_err());
    let mut p = base;
    p.filters[0].options = (0..=MAX_FILTER_OPTIONS).map(|i| FilterOption { id: format!("option-{i}"), label: "Option".into() }).collect();
    assert!(p.validate(&items).is_err());
}

#[test]
fn presentation_rejects_control_characters_oversized_text_and_unknown_fields() {
    let items = results();
    let base = presentation();
    let mut p = base.clone();
    p.search_placeholder = Some("x\nnext".into());
    assert!(p.validate(&items).is_err());
    let mut p = base;
    p.summary.as_mut().unwrap().title = "x".repeat(257);
    assert!(p.validate(&items).is_err());
    assert!(serde_json::from_str::<ListPresentation>(r#"{"html":"<b>hi</b>"}"#).is_err());
    assert!(serde_json::from_str::<Icon>(r#""arbitrary-icon""#).is_err());
}

#[test]
fn status_screen_requires_message_and_at_most_one_action() {
    use oml_plugin_sdk::presentation::StatusKind;
    let mut list = ListPresentation {
        summary: Some(Summary { title: "Access required".into(), subtitle: Some("Allow access to continue.".into()), secondary: None }),
        status: Some(StatusKind::Info),
        ..Default::default()
    };
    let items = results();
    assert!(list.validate(&[]).is_ok());
    assert!(list.validate(&items[..1]).is_ok());
    assert!(list.validate(&items).is_err());
    list.summary = None;
    assert!(list.validate(&[]).is_err());
    list.status = None;
    assert!(list.validate(&[]).is_ok());
    assert!(!serde_json::to_string(&list).unwrap().contains("status"));
}

#[test]
fn interaction_hints_only_reference_current_results_with_details() {
    let mut items = results();
    items[1].preview = Some("Event details".into());
    let mut list = presentation();
    list.preferred_result = Some("second".into());
    list.details_on_activate = vec!["second".into()];
    assert!(list.validate(&items).is_ok());
    let mut invalid = list.clone();
    invalid.preferred_result = Some("missing".into());
    assert!(invalid.validate(&items).is_err());
    invalid = list.clone();
    invalid.details_on_activate.push("second".into());
    assert!(invalid.validate(&items).is_err());
    list.details_on_activate = vec!["first".into()];
    assert!(list.validate(&items).is_err());
}

#[test]
fn optional_visual_metadata_is_bounded_and_legacy_compatible() {
    let items = results();
    let mut list = presentation();
    assert!(list.validate(&items).is_ok());
    list.rows[0].leading_icon = None;
    assert!(list.validate(&items).is_err());
    list.rows[0].marker_rgb = None;
    assert!(list.validate(&items).is_ok());
    let summary = list.summary.as_mut().unwrap().secondary.as_mut().unwrap();
    summary.detail = Some("x".repeat(129));
    assert!(list.validate(&items).is_err());
    list.summary.as_mut().unwrap().secondary.as_mut().unwrap().detail = None;
    assert!(list.validate(&items).is_ok());
    let wire = serde_json::to_string(&list).unwrap();
    assert!(!wire.contains("marker_rgb") && !wire.contains("\"detail\":"));
    assert_eq!(serde_json::from_str::<ListPresentation>(&wire).unwrap(), list);
    assert!(serde_json::from_str::<[u8; 3]>("[256,0,0]").is_err());
}

#[test]
fn structured_details_and_icons_cannot_create_action_targets() {
    use oml_plugin_sdk::presentation::{ActionIcon, DetailField, ResultDetails};
    let items = results();
    let mut list = presentation();
    list.details.push(ResultDetails { result_id: "first".into(), fields: vec![DetailField {
        label: "Date".into(), value: "Tomorrow".into(), icon: Some(Icon::Calendar),
    }], action_icons: vec![ActionIcon { action_id: "open".into(), icon: Icon::Link }] });
    assert!(list.validate(&items).is_ok());
    list.details[0].action_icons[0].action_id = "missing".into();
    assert!(list.validate(&items).is_err());
    list.details[0].action_icons.clear();
    list.details[0].fields[0].value = "bad\nvalue".into();
    assert!(list.validate(&items).is_err());
    list.details[0].fields[0].value = "Tomorrow".into();
    list.details[0].result_id = "missing".into();
    assert!(list.validate(&items).is_err());
}

#[test]
fn settings_metadata_is_bounded_actionless_and_has_unique_values() {
    use oml_plugin_sdk::presentation::{SettingChoices, SettingOption, SettingsInfo};
    let mut list = ListPresentation { settings_info: Some(SettingsInfo { status: "Available".into(), choices: vec![SettingChoices {
        setting_id: "calendar".into(), options: vec![SettingOption { value: String::new(), label: "All".into() }, SettingOption { value: "id:WORK".into(), label: "Work".into() }],
    }] }), ..Default::default() };
    assert!(list.validate(&[]).is_ok());
    assert!(list.validate(&results()).is_err());
    list.settings_info.as_mut().unwrap().choices[0].options[1].value.clear();
    assert!(list.validate(&[]).is_err());
}

fn sample_grid() -> ListPresentation {
    use oml_plugin_sdk::presentation::{GridCell, GridControl, GridControlKind, GridPresentation};
    ListPresentation {
        summary: Some(Summary { title: "Sample grid".into(), subtitle: None, secondary: None }),
        preferred_result: Some("second".into()),
        grid: Some(GridPresentation {
            columns: 3,
            headings: vec!["A".into(), "B".into(), "C".into()], row_headings: Vec::new(),
            cells: [None, Some("first"), Some("second")].into_iter().map(|id| GridCell {
                label: id.unwrap_or("").into(), result_id: id.map(str::to_owned),
                tone: Tone::Normal, highlighted: false, markers: Vec::new(), preview: None,
            }).collect(),
            controls: vec![GridControl { kind: GridControlKind::Next, result_id: "third".into() }], split_preview: false, date_jump: None, recovery: None,
        }),
        ..Default::default()
    }
}

#[test]
fn compact_grid_round_trip_preserves_existing_action_targets() {
    let list = sample_grid();
    assert!(list.validate(&results()).is_ok());
    let encoded = serde_json::to_string(&list).unwrap();
    assert_eq!(serde_json::from_str::<ListPresentation>(&encoded).unwrap(), list);
    assert!(!serde_json::to_string(&ListPresentation::default()).unwrap().contains("\"grid\""));
}

#[test]
fn row_headings_are_optional_and_match_geometry() {
    let mut list = sample_grid();
    let encoded = serde_json::to_string(&list).unwrap();
    assert!(!encoded.contains("row_headings"));
    list.grid.as_mut().unwrap().row_headings = vec!["01".into()];
    assert!(list.validate(&results()).is_ok());
    let encoded = serde_json::to_string(&list).unwrap();
    assert_eq!(serde_json::from_str::<ListPresentation>(&encoded).unwrap(), list);
    list.grid.as_mut().unwrap().row_headings.push("02".into());
    assert!(list.validate(&results()).is_err());
    list.grid.as_mut().unwrap().row_headings = vec!["bad\nlabel".into()];
    assert!(list.validate(&results()).is_err());
}

#[test]
fn grid_date_jump_is_optional_and_validates_calendar_bounds() {
    use oml_plugin_sdk::presentation::GridDateJump;
    let mut list = sample_grid();
    let encoded = serde_json::to_string(&list).unwrap();
    assert!(!encoded.contains("date_jump"));
    assert_eq!(serde_json::from_str::<ListPresentation>(&encoded).unwrap(), list);
    list.grid.as_mut().unwrap().date_jump = Some(GridDateJump { year: 2028, month: 8 });
    assert!(list.validate(&results()).is_ok());
    let encoded = serde_json::to_string(&list).unwrap();
    assert_eq!(serde_json::from_str::<ListPresentation>(&encoded).unwrap(), list);
    for (year, month) in [(0, 1), (10000, 1), (2028, 0), (2028, 13)] {
        list.grid.as_mut().unwrap().date_jump = Some(GridDateJump { year, month });
        assert!(list.validate(&results()).is_err());
    }
}

#[test]
fn grid_recovery_is_optional_and_has_no_unvalidated_action_targets() {
    use oml_plugin_sdk::presentation::GridRecovery;
    let mut list = sample_grid();
    assert!(!serde_json::to_string(&list).unwrap().contains("recovery"));
    let grid = list.grid.as_mut().unwrap();
    grid.split_preview = true;
    grid.controls.clear();
    grid.recovery = Some(GridRecovery { title: "Access required".into(), message: "Allow access to display events.".into(), result_id: Some("third".into()) });
    assert!(list.validate(&results()).is_ok());
    assert_eq!(serde_json::from_str::<ListPresentation>(&serde_json::to_string(&list).unwrap()).unwrap(), list);
    for id in ["first", "unknown"] {
        let mut invalid = list.clone();
        invalid.grid.as_mut().unwrap().recovery.as_mut().unwrap().result_id = Some(id.into());
        assert!(invalid.validate(&results()).is_err());
    }
    let mut invalid = list.clone();
    invalid.grid.as_mut().unwrap().split_preview = false;
    assert!(invalid.validate(&results()).is_err());
    let mut invalid = list.clone();
    invalid.grid.as_mut().unwrap().cells[1].markers.push([1, 2, 3]);
    assert!(invalid.validate(&results()).is_err());
    list.grid.as_mut().unwrap().recovery.as_mut().unwrap().result_id = None;
    assert!(list.validate(&results()[..2]).is_ok());
    assert!(list.validate(&results()).is_err());
}

#[test]
fn grid_rejects_bad_geometry_duplicate_targets_and_control_selection() {
    let items = results();
    let mut list = sample_grid();
    list.grid.as_mut().unwrap().columns = 0;
    assert!(list.validate(&items).is_err());
    let mut list = sample_grid();
    list.grid.as_mut().unwrap().cells[2].result_id = Some("first".into());
    assert!(list.validate(&items).is_err());
    let mut list = sample_grid();
    list.grid.as_mut().unwrap().controls[0].result_id = "unknown".into();
    assert!(list.validate(&items).is_err());
    let mut list = sample_grid();
    list.preferred_result = Some("third".into());
    assert!(list.validate(&items).is_err());
    let mut list = sample_grid();
    list.grid.as_mut().unwrap().cells[1].markers = vec![[0, 0, 0]; 4];
    assert!(list.validate(&items).is_err());
    let mut list = sample_grid();
    list.search_placeholder = Some("Incompatible search".into());
    assert!(list.validate(&items).is_err());
    let mut list = sample_grid();
    list.grid.as_mut().unwrap().controls.clear();
    assert!(list.validate(&items).is_err());
    let mut list = sample_grid();
    list.grid.as_mut().unwrap().cells[0].highlighted = true;
    assert!(list.validate(&items).is_err());
}

#[test]
fn nested_query_navigation_is_bounded_and_cannot_loop() {
    use oml_plugin_sdk::presentation::QueryNavigation;
    let mut list = presentation();
    let nav = QueryNavigation { prefix: "day:2026-12-11:".into(), back_query: "2026-12-11".into() };
    assert!(nav.matches_query("day:2026-12-11:stand-up"));
    assert!(!nav.matches_query("day:2026-12-12:stand-up"));
    list.navigation = Some(nav);
    assert!(list.validate(&results()).is_ok());
    list.navigation.as_mut().unwrap().back_query = "day:2026-12-11:".into();
    assert!(list.validate(&results()).is_err());
    list.navigation.as_mut().unwrap().prefix.clear();
    assert!(list.validate(&results()).is_err());
}

#[test]
fn split_preview_is_bounded_and_cannot_create_action_targets() {
    use oml_plugin_sdk::presentation::{GridPreview, GridPreviewRow};
    let mut list = sample_grid();
    let grid = list.grid.as_mut().unwrap();
    grid.split_preview = true;
    grid.cells[1].preview = Some(GridPreview { total: 1, summary: "1 event".into(), rows: vec![GridPreviewRow {
        title: "Sample event".into(), subtitle: "All day".into(), marker_rgb: [1, 2, 3],
    }] });
    assert!(list.validate(&results()).is_ok());
    let encoded = serde_json::to_string(&list).unwrap();
    assert_eq!(serde_json::from_str::<ListPresentation>(&encoded).unwrap(), list);
    let grid = list.grid.as_mut().unwrap();
    grid.cells[0].preview = grid.cells[1].preview.clone();
    assert!(list.validate(&results()).is_err());
    let grid = list.grid.as_mut().unwrap();
    grid.cells[0].preview = None;
    grid.cells[1].preview.as_mut().unwrap().total = 6;
    assert!(list.validate(&results()).is_err());
}
