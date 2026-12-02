use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::json;
use tetelestui::builders::{calendar, canvas, chart, rat_widget_date_input, scrollbar, sparkline};
use tetelestui::runtime::{RuntimeCore, render_runtime_to_buffer};

#[test]
fn chart_and_canvas_render_changed_coordinates() {
    let area = Rect::new(0, 0, 40, 12);
    for (mut node, path) in [
        (
            json!({
                "id": "chart", "type": "rChart", "props": {
                    "datasets": [{"data": [[1, 2]], "marker": "braille"}],
                    "x_axis": {"bounds": [0, 10]},
                    "y_axis": {"bounds": [0, 10]}
                }
            }),
            "/props/datasets/0/data",
        ),
        (
            json!({
                "id": "canvas", "type": "rCanvas", "props": {
                    "x_bounds": [0, 10], "y_bounds": [0, 10],
                    "marker": "braille",
                    "paint": [{"type": "points", "coords": [[1, 2]], "color": "yellow"}]
                }
            }),
            "/props/paint/0/coords",
        ),
    ] {
        let mut first = Buffer::empty(area);
        let mut second = Buffer::empty(area);
        let render: fn(Rect, &mut Buffer, &serde_json::Value) -> anyhow::Result<()> =
            if node["type"] == "rChart" {
                chart::render_schema_chart_to_buffer
            } else {
                canvas::render_schema_canvas_to_buffer
            };
        render(area, &mut first, &node).unwrap();
        *node.pointer_mut(path).unwrap() = json!([[8, 8]]);
        render(area, &mut second, &node).unwrap();
        assert_ne!(first, second);
    }
}

#[test]
fn calendar_date_and_chart_constraint_reject_overflow() {
    for date in [
        json!({"year": 4294969322_i64, "month": 1, "day": 1}),
        json!({"year": 2026, "month": 257, "day": 1}),
        json!({"year": 2026, "month": 1, "day": 257}),
    ] {
        assert!(calendar::schema_monthly_from_value(&json!({"date": date})).is_err());
    }
    assert!(chart::constraint_from_value(&json!(65536)).is_err());
    assert!(chart::constraint_from_value(&json!({"fill": 65536})).is_err());
    assert!(chart::constraint_from_value(&json!({"ratio": [4294967296_u64, 1]})).is_err());
    assert!(chart::constraint_from_value(&json!({"length": 12})).is_ok());
}

#[test]
fn newly_documented_ratatui_widgets_render_in_registry() {
    let area = Rect::new(0, 0, 60, 20);
    for node in [
        json!({"id":"bars","type":"rBarChart","props":{"bars":[{"label":"A","value":3},{"label":"B","value":8}],"bar_width":4}}),
        json!({"id":"calendar","type":"rMonthly","props":{"date":"2026-12-01","show_weekdays_header":true,"show_month_header":true}}),
        json!({"id":"points","type":"rCanvas","props":{"x_bounds":[0,10],"y_bounds":[0,10],"paint":[{"type":"points","coords":[[1,2],[5,7]],"color":"yellow"}]}}),
        json!({"id":"chart","type":"rChart","props":{"datasets":[{"name":"Sales","data":[[0,2],[1,4],[2,3]],"graph_type":"Line"}],"x_axis":{"bounds":[0,2],"labels":["0","1","2"]},"y_axis":{"bounds":[0,5],"labels":["0","5"]}}}),
        json!({"id":"list","type":"rList","props":{"items":["One","Two","Three"]}}),
        json!({"id":"table","type":"rTable","props":{"header":["Name","Count"],"rows":[["Alice",4],["Bob",9]],"widths":["fill:1",8]}}),
    ] {
        let mut runtime = RuntimeCore::new(node.clone()).unwrap();
        let mut buffer = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buffer, &mut runtime)
            .unwrap_or_else(|error| panic!("{} example failed: {error:#}", node["type"]));
    }
}

#[test]
fn changing_custom_symbols_changes_the_rendered_buffer() {
    let area = Rect::new(0, 0, 12, 4);
    let mut node = json!({"orientation":"horizontal_bottom","thumb_symbol":"A"});
    let mut state = ratatui::widgets::ScrollbarState::new(30).position(4);
    let mut first = Buffer::empty(area);
    scrollbar::render_schema_scrollbar_to_buffer(area, &mut first, &node, &mut state).unwrap();
    node["thumb_symbol"] = json!("B");
    let mut second = Buffer::empty(area);
    scrollbar::render_schema_scrollbar_to_buffer(area, &mut second, &node, &mut state).unwrap();
    assert_ne!(first, second);

    let mut node = json!({"data":[1,2,3],"bar_set":{
        "full":"A","seven_eighths":"7","three_quarters":"6",
        "five_eighths":"5","half":"4","three_eighths":"3",
        "one_quarter":"2","one_eighth":"1","empty":" "
    }});
    let mut first = Buffer::empty(area);
    sparkline::render_schema_sparkline_to_buffer(area, &mut first, &node).unwrap();
    node["bar_set"]["full"] = json!("B");
    let mut second = Buffer::empty(area);
    sparkline::render_schema_sparkline_to_buffer(area, &mut second, &node).unwrap();
    assert_ne!(first, second);
}

#[test]
fn date_input_rejects_wrapping_date_and_cursor_values() {
    for value in [
        json!({"year":4294969322_i64,"month":1,"day":1}),
        json!({"year":2026,"month":4294967297_u64,"day":1}),
        json!({"year":2026,"month":1,"day":4294967297_u64}),
    ] {
        assert!(
            rat_widget_date_input::rat_widget_date_input_state_from_value(
                &json!({"state":{"value":value}})
            )
            .is_err()
        );
    }
    for key in ["offset", "cursor"] {
        let mut state = json!({"state":{}});
        state["state"][key] = json!(4294967296_u64);
        assert!(rat_widget_date_input::rat_widget_date_input_state_from_value(&state).is_err());
    }
    assert!(
        rat_widget_date_input::rat_widget_date_input_state_from_value(
            &json!({"state":{"value":"2026-12-01"}})
        )
        .is_ok()
    );
}

#[test]
fn documented_rat_widget_examples_render_in_registry() {
    let area = Rect::new(0, 0, 60, 20);
    for node in [
        json!({"type":"rwRadio","id":"radio","props":{"items":[{"value":"fast","label":"Fast"},{"value":"slow","label":"Slow"}],"direction":"vertical"},"bind":"$/widgets/mode","state":{"value":"fast"}}),
        json!({"type":"rwList","id":"list","props":{"items":["A","B","C"]},"bind":"$/widgets/index","state":{"selected":1}}),
        json!({"type":"rwTextArea","id":"textarea","props":{"text_wrap":"word"},"bind":"$/widgets/text","state":{"value":"First line\nSecond line","tab_width":4}}),
        json!({"type":"rwParagraph","id":"paragraph","props":{"text":"A long paragraph\nSecond line","wrap":true},"state":{"line_offset":0}}),
        json!({"type":"rwPaired","id":"paired","props":{"first":"Name","second":"Alice","split":"fix1:12","spacing":1}}),
        json!({"type":"rwLineNumber","id":"linenumber","props":{"start":1,"end":20,"cursor":7,"relative":true}}),
        json!({"type":"rwStatusLine","id":"statusline","props":{"layout":["length:14","fill","length:16"],"separator":" │ "},"state":{"status":["Ready","Saved","100%"]}}),
        json!({"type":"rwStatusLineStacked","id":"statuslinestacked","props":{"start":["Ready"],"center":"Tetelestui","end":["Saved"],"center_margin":2}}),
        json!({"type":"rwShadow","id":"shadow","props":{"direction":"bottom_right","style":{"fg":"dark_gray"}}}),
        json!({"type":"rwDateInput","id":"dateinput","props":{"compact":false},"bind":"$/widgets/date","state":{"value":"2026-12-01"}}),
        json!({"type":"rwCalendar","id":"calendar","props":{"date":"2026-12-01","show_year":true},"bind":"$/widgets/date","state":{"selected":"2026-12-01"}}),
        json!({"type":"rwTable","id":"table","props":{"rows":[[1,"Alex"],[2,"Maria"]],"widths":["length:6","fill:1"],"header":["ID","Name"]},"bind":"$/widgets/rows","state":{"selected_rows":[0]}}),
        json!({"type":"rwTabbed","id":"tabbed","props":{"tabs":["Overview","Details"],"tab_type":"attached","placement":"top"},"children":[{"id":"overview","type":"rParagraph","props":{"text":"Overview"}},{"id":"details","type":"rParagraph","props":{"text":"Details"}}],"state":{"selected":0}}),
    ] {
        let mut runtime = RuntimeCore::new(node.clone()).unwrap();
        let mut buffer = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buffer, &mut runtime)
            .unwrap_or_else(|error| panic!("{} example failed: {error:#}", node["type"]));
    }
}

#[test]
fn rat_widget_table_scalar_cells_render_like_text_cells() {
    let area = Rect::new(0, 0, 60, 12);
    let mut schema = json!({
        "id": "table", "type": "rwTable", "props": {
            "widths": [12, 12, 12],
            "header": ["Number", "Boolean", "Styled"],
            "rows": [
                [42, true, {"value": -1.5, "style": {"fg": "cyan"}}],
                [null, false, {"text": null}],
                123
            ]
        }
    });
    let mut scalar = Buffer::empty(area);
    let mut runtime = RuntimeCore::new(schema.clone()).unwrap();
    render_runtime_to_buffer(area, &mut scalar, &mut runtime).unwrap();

    schema["props"]["rows"] = json!([
        ["42", "true", {"value": "-1.5", "style": {"fg": "cyan"}}],
        ["", "false", {"text": ""}],
        "123"
    ]);
    let mut textual = Buffer::empty(area);
    let mut runtime = RuntimeCore::new(schema).unwrap();
    render_runtime_to_buffer(area, &mut textual, &mut runtime).unwrap();
    assert_eq!(scalar, textual);

    let mut screen = String::new();
    for y in 0..area.height {
        for x in 0..area.width {
            screen.push_str(scalar[(x, y)].symbol());
        }
        screen.push('\n');
    }
    for value in ["42", "true", "-1.5", "false", "123"] {
        assert!(screen.contains(value), "missing table value {value}");
    }
}

#[test]
fn borrowed_menu_rendering_matches_the_compatibility_builder() {
    use ratatui::widgets::StatefulWidget;
    use tetelestui::builders::rat_widget_menu as menu;

    let area = Rect::new(0, 0, 40, 4);
    let mut node = json!({"type":"rwMenuLine","id":"menu","props":{
        "items":["_Open", {"text":"Close", "parsed":false,"borrowed":true},
            {"label":"Quit","parsed":false}],
        "calls":[{"method":"item_parsed","item":"_Help"}]
    }});
    let mut state = menu::rat_widget_menu_state_from_value(&node).unwrap();
    let mut compatibility_state = menu::rat_widget_menu_state_from_value(&node).unwrap();
    let mut borrowed = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    menu::render_schema_rat_widget_menu_to_buffer(area, &mut borrowed, &node, &mut state).unwrap();
    StatefulWidget::render(
        menu::schema_rat_widget_menu_from_value(&node).unwrap(),
        area,
        &mut compatibility,
        &mut compatibility_state,
    );
    assert_eq!(borrowed, compatibility);
    node["props"]["items"][0] = json!("_Save");
    let mut changed = Buffer::empty(area);
    menu::render_schema_rat_widget_menu_to_buffer(area, &mut changed, &node, &mut state).unwrap();
    assert_ne!(borrowed, changed);
}

#[test]
fn borrowed_chart_and_gauge_symbols_match_compatibility_rendering() {
    use ratatui::widgets::Widget;
    use tetelestui::builders::{barchart, gauge};

    let area = Rect::new(0, 0, 40, 8);
    let mut node = json!({"ratio":0.5,"filled_symbol":"A","unfilled_symbol":"-"});
    let mut first = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    gauge::render_schema_line_gauge_to_buffer(area, &mut first, &node).unwrap();
    Widget::render(
        gauge::schema_line_gauge_from_value(&node).unwrap(),
        area,
        &mut compatibility,
    );
    assert_eq!(first, compatibility);
    node["filled_symbol"] = json!("B");
    let mut changed = Buffer::empty(area);
    gauge::render_schema_line_gauge_to_buffer(area, &mut changed, &node).unwrap();
    assert_ne!(first, changed);

    let mut node = json!({"bars":[{"label":"A","value":10}],"max":10,"bar_width":4,
        "bar_set":{"full":"A","seven_eighths":"7","three_quarters":"6",
            "five_eighths":"5","half":"4","three_eighths":"3",
            "one_quarter":"2","one_eighth":"1","empty":" "}});
    let mut first = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    barchart::render_schema_barchart_to_buffer(area, &mut first, &node).unwrap();
    Widget::render(
        barchart::schema_barchart_from_value(&node).unwrap(),
        area,
        &mut compatibility,
    );
    assert_eq!(first, compatibility);
    node["bar_set"]["full"] = json!("B");
    let mut changed = Buffer::empty(area);
    barchart::render_schema_barchart_to_buffer(area, &mut changed, &node).unwrap();
    assert_ne!(first, changed);
}

#[test]
fn documented_theme_palette_styles_and_precedence_match_runtime() {
    use tetelestui::registry::SchemaElementRegistry;
    use tetelestui::schema::ThemeRuntime;

    let palette =
        ThemeRuntime::from_schema(&json!({"theme":{"engine":"rat-theme4","palette":"Imperial"}}))
            .unwrap();
    let names = [
        "label-fg",
        "input",
        "text-focus",
        "text-select",
        "focus",
        "select",
        "disabled",
        "invalid",
        "title",
        "header",
        "footer",
        "hover",
        "shadows",
        "key-binding",
        "button-base",
        "menu-base",
        "status-base",
        "container-base",
        "container-border-fg",
        "container-arrows-fg",
        "document-base",
        "document-border-fg",
        "document-arrows-fg",
        "popup-base",
        "popup-border-fg",
        "popup-arrow-fg",
        "dialog-base",
        "dialog-border-fg",
        "dialog-arrow-fg",
    ];
    assert_eq!(palette.style.len(), names.len());
    for name in names {
        let style = palette
            .style(name)
            .unwrap_or_else(|| panic!("missing palette style {name}"));
        tetelestui::builders::style::style_from_value(style).unwrap();
    }

    let schema = json!({"theme":{"styles":{
        "RatatuiParagraph":{"style":{"fg":"white","bg":"black"}},
        "rParagraph":{"style":{"fg":"cyan"}}
    }},"type":"rParagraph","id":"message","style":{"style":{"bold":true}},
        "props":{"text":"Notice","style":{"fg":"yellow"}}});
    let resolved = ThemeRuntime::from_schema(&schema)
        .unwrap()
        .resolve_schema(&schema, &SchemaElementRegistry::core())
        .unwrap();
    assert_eq!(
        resolved["props"]["style"],
        json!({"fg":"yellow","bg":"black","bold":true})
    );
}

#[test]
fn structural_block_borrows_custom_borders_during_rendering() {
    use ratatui::widgets::Widget;
    use tetelestui::builders::block;

    let area = Rect::new(0, 0, 12, 4);
    let mut node = json!({"type":"rBlock","id":"border","props":{
        "constructor":"bordered","border_set":{
            "top_left":"+","top_right":"+","bottom_left":"+","bottom_right":"+",
            "vertical_left":"|","vertical_right":"|","horizontal_top":"A","horizontal_bottom":"-"
        }
    }});
    let mut first = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    block::render_schema_block_to_buffer(area, &mut first, &node).unwrap();
    Widget::render(
        block::schema_block_from_value(&node).unwrap(),
        area,
        &mut compatibility,
    );
    assert_eq!(first, compatibility);
    node["props"]["border_set"]["horizontal_top"] = json!("B");
    let mut changed = Buffer::empty(area);
    tetelestui::builders::structural::block_child_areas(area, &mut changed, &node, &[]).unwrap();
    assert_ne!(first, changed);
}

#[test]
fn borrowed_popup_and_menubar_rendering_matches_compatibility_builders() {
    use rat_widget::menu::PopupConstraint;
    use ratatui::widgets::StatefulWidget;
    use tetelestui::builders::rat_widget_menu as menu;

    let area = Rect::new(0, 0, 40, 10);
    let node = json!({"type":"rwPopupMenu","id":"popup","props":{
        "items":["_Open",{"label":"_Quit"}]
    },"state":{"active":true,"selected":0}});
    let mut state = menu::rat_widget_popup_menu_state_from_value(&node).unwrap();
    let mut compatibility_state = menu::rat_widget_popup_menu_state_from_value(&node).unwrap();
    let mut borrowed = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    menu::render_schema_rat_widget_popup_menu_surface_to_buffer(
        area,
        &mut borrowed,
        &node,
        &mut state,
    )
    .unwrap();
    let widget = menu::schema_rat_widget_popup_menu_from_value(&node)
        .unwrap()
        .constraint(PopupConstraint::Position(area.x, area.y))
        .boundary(area);
    StatefulWidget::render(widget, area, &mut compatibility, &mut compatibility_state);
    assert_eq!(borrowed, compatibility);

    let node = json!({"type":"rwMenubar","id":"menu","props":{
        "menus":[{"label":"_File","items":["_Open","_Quit"]},
                 {"label":"_Help","items":["_About"]}]
    }});
    let mut state = menu::rat_widget_menubar_state_from_value(&node).unwrap();
    let mut compatibility_state = menu::rat_widget_menubar_state_from_value(&node).unwrap();
    let mut borrowed = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    menu::render_schema_rat_widget_menubar_main_to_buffer(area, &mut borrowed, &node, &mut state)
        .unwrap();
    let (main, popup) = menu::schema_rat_widget_menubar_from_value(&node)
        .unwrap()
        .into_widgets();
    StatefulWidget::render(main, area, &mut compatibility, &mut compatibility_state);
    assert_eq!(borrowed, compatibility);
    state.bar.select(Some(0));
    compatibility_state.bar.select(Some(0));
    state.set_popup_active(true);
    compatibility_state.set_popup_active(true);
    menu::render_schema_rat_widget_menubar_popup_to_buffer(area, &mut borrowed, &node, &mut state)
        .unwrap();
    StatefulWidget::render(popup, area, &mut compatibility, &mut compatibility_state);
    assert_eq!(borrowed, compatibility);
}

#[test]
fn dialog_constraints_and_dimensions_reject_integer_overflow() {
    use tetelestui::builders::{
        rat_widget_dialog_frame, rat_widget_file_dialog, rat_widget_msgdialog,
    };

    for props in [
        json!({"width":65536}),
        json!({"height":{"type":"length","value":65536}}),
        json!({"size":{"width":65536,"height":8}}),
        json!({"position":{"x":1,"y":65536}}),
        json!({"width":{"type":"ratio","num":4294967296_u64,"den":2}}),
        json!({"width":{"type":"ratio","num":1,"den":4294967296_u64}}),
        json!({"calls":[{"method":"width","width":65536}]}),
    ] {
        assert!(
            rat_widget_dialog_frame::schema_rat_widget_dialog_frame_from_value(&props).is_err(),
            "DialogFrame accepted {props}"
        );
        assert!(
            rat_widget_file_dialog::schema_rat_widget_file_dialog_from_value(&props).is_err(),
            "FileDialog accepted {props}"
        );
        assert!(
            rat_widget_msgdialog::schema_rat_widget_msgdialog_from_value(&props).is_err(),
            "MsgDialog accepted {props}"
        );
    }
    let valid = json!({"size":{"width":40,"height":8},"position":{"x":2,"y":1}});
    assert!(rat_widget_dialog_frame::schema_rat_widget_dialog_frame_from_value(&valid).is_ok());
    assert!(rat_widget_file_dialog::schema_rat_widget_file_dialog_from_value(&valid).is_ok());
    assert!(rat_widget_msgdialog::schema_rat_widget_msgdialog_from_value(&valid).is_ok());
}

#[test]
fn borrowed_dialog_and_form_rendering_matches_compatibility_builders() {
    use ratatui::widgets::StatefulWidget;
    use tetelestui::builders::{
        rat_widget_dialog_frame as dialog, rat_widget_file_dialog as file, rat_widget_form as form,
    };

    let area = Rect::new(0, 0, 80, 24);
    let custom_block = json!({"constructor":"bordered","border_set":{
        "top_left":"+","top_right":"+","bottom_left":"+","bottom_right":"+",
        "vertical_left":"|","vertical_right":"|","horizontal_top":"A","horizontal_bottom":"-"
    }});
    let node = json!({"type":"rwDialogFrame","id":"dialog","props":{
        "size":{"width":40,"height":8}, "block":custom_block,
        "ok_text":"Apply","cancel_text":"Cancel"
    }});
    let mut borrowed = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    let mut state = dialog::rat_widget_dialog_frame_state_from_value(&node).unwrap();
    let mut other_state = dialog::rat_widget_dialog_frame_state_from_value(&node).unwrap();
    dialog::render_schema_rat_widget_dialog_frame_to_buffer(area, &mut borrowed, &node, &mut state)
        .unwrap();
    StatefulWidget::render(
        dialog::schema_rat_widget_dialog_frame_from_value(&node).unwrap(),
        area,
        &mut compatibility,
        &mut other_state,
    );
    assert_eq!(borrowed, compatibility);
    assert_eq!(state.widget_area, other_state.widget_area);

    let node = json!({"type":"rwFileDialog","id":"file","props":{
        "ok_text":"Choose", "cancel_text":"Cancel", "block":custom_block
    },"state":{"dialog":{"mode":"open","path":"."}}});
    let mut borrowed = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    let mut state = file::rat_widget_file_dialog_state_from_value(&node).unwrap();
    let mut other_state = file::rat_widget_file_dialog_state_from_value(&node).unwrap();
    file::render_schema_rat_widget_file_dialog_to_buffer(area, &mut borrowed, &node, &mut state)
        .unwrap();
    StatefulWidget::render(
        file::schema_rat_widget_file_dialog_from_value(&node).unwrap(),
        area,
        &mut compatibility,
        &mut other_state,
    );
    assert_eq!(borrowed, compatibility);

    let node = json!({"type":"rwForm","id":"form","props":{
        "block":custom_block,"first_page_mark":"First","last_page_mark":"Last",
        "layout":{"page_size":{"width":30,"height":8},"page_count":1,"items":[]}
    }});
    let mut borrowed = Buffer::empty(area);
    let mut compatibility = Buffer::empty(area);
    let mut state = form::rat_widget_form_state_from_value(&node).unwrap();
    let mut other_state = form::rat_widget_form_state_from_value(&node).unwrap();
    form::render_schema_rat_widget_form_to_buffer(area, &mut borrowed, &node, &mut state).unwrap();
    let _ = form::schema_rat_widget_form_from_value(&node)
        .unwrap()
        .into_buffer(area, &mut compatibility, &mut other_state);
    assert_eq!(borrowed, compatibility);
}

#[test]
fn nested_blocks_render_like_compatibility_builders() {
    use ratatui::widgets::Widget;
    use tetelestui::builders::{gauge, paragraph};

    let area = Rect::new(0, 0, 30, 8);
    let mut block = json!({"constructor":"bordered","border_set":{
        "top_left":"+","top_right":"+","bottom_left":"+","bottom_right":"+",
        "vertical_left":"|","vertical_right":"|","horizontal_top":"A","horizontal_bottom":"-"
    }});
    let node = json!({"text":"Example","block":block});
    let mut actual = Buffer::empty(area);
    let mut expected = Buffer::empty(area);
    paragraph::render_schema_paragraph_to_buffer(area, &mut actual, &node).unwrap();
    Widget::render(
        paragraph::paragraph_from_schema(&node).unwrap(),
        area,
        &mut expected,
    );
    assert_eq!(actual, expected);

    let node = json!({"ratio":0.5,"block":block});
    let mut actual = Buffer::empty(area);
    let mut expected = Buffer::empty(area);
    gauge::render_schema_gauge_to_buffer(area, &mut actual, &node).unwrap();
    Widget::render(
        gauge::schema_gauge_from_value(&node).unwrap(),
        area,
        &mut expected,
    );
    assert_eq!(actual, expected);
    block["border_set"]["horizontal_top"] = json!("B");
    let mut changed = Buffer::empty(area);
    gauge::render_schema_gauge_to_buffer(area, &mut changed, &json!({"ratio":0.5,"block":block}))
        .unwrap();
    assert_ne!(actual, changed);
}

#[test]
fn documented_property_aliases_and_calls_render_equivalently() {
    use serde_json::Value;

    fn render(kind: &str, props: Value) -> Buffer {
        let area = Rect::new(0, 0, 60, 8);
        let mut runtime = RuntimeCore::new(json!({
            "type": kind, "id": "subject", "props": props
        }))
        .unwrap();
        let mut buffer = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
        buffer
    }

    for (kind, direct, alias, calls, changed) in [
        (
            "rParagraph",
            json!({"text":"Hello","alignment":"right","style":{"fg":"cyan"}}),
            json!({"content":"Hello","alignment":"right","style":{"fg":"cyan"}}),
            json!({"text":"Hello","alignment":"left","calls":[
                {"method":"right_aligned"},{"method":"style","value":{"fg":"cyan"}}
            ]}),
            json!({"text":"Hello","alignment":"left","style":{"fg":"cyan"}}),
        ),
        (
            "rGauge",
            json!({"percent":65,"label":"Progress","gauge_style":{"fg":"green"}}),
            json!({"ratio":0.65,"label":"Progress","gauge_style":{"fg":"green"}}),
            json!({"calls":[{"method":"percent","value":65},
                {"method":"label","label":"Progress"},
                {"method":"gauge_style","style":{"fg":"green"}}]}),
            json!({"percent":20,"label":"Progress","gauge_style":{"fg":"green"}}),
        ),
        (
            "rTabs",
            json!({"titles":["One","Two"],"select":1,"highlight_style":{"fg":"yellow"}}),
            json!({"items":["One","Two"],"selected":1,"selected_style":{"fg":"yellow"}}),
            json!({"calls":[{"call":"new","items":["One","Two"]},
                {"method":"selected","index":1},
                {"method":"selected_style","value":{"fg":"yellow"}}]}),
            json!({"titles":["One","Two"],"select":0,"highlight_style":{"fg":"yellow"}}),
        ),
        (
            "rwCheckbox",
            json!({"text":"Checked","true_str":"[X]","false_str":"[ ]","checked":true}),
            json!({"label":"Checked","checked_str":"[X]","unchecked_str":"[ ]","checked":true}),
            json!({"checked":true,"calls":[{"call":"content","value":"Checked"},
                {"method":"checked_str","true_str":"[X]"},
                {"method":"unchecked_str","false_str":"[ ]"}]}),
            json!({"text":"Different","true_str":"[X]","false_str":"[ ]","checked":true}),
        ),
        (
            "rwButton",
            json!({"text":"Done","alignment":"right","focus_style":{"fg":"cyan"}}),
            json!({"label":"Done","alignment":"right","focus":{"fg":"cyan"}}),
            json!({"text":"Before","calls":[{"call":"content","value":"Done"},
                {"method":"right_aligned"},{"method":"focus","value":{"fg":"cyan"}}]}),
            json!({"text":"Other","alignment":"right","focus_style":{"fg":"cyan"}}),
        ),
        (
            "rwSlider",
            json!({"direction":"horizontal","range":[0,10],"step":1,"value":3,
                "lower_bound":"Low","upper_bound":"High","horizontal_knob":"X"}),
            json!({"orientation":"horizontal","range":[0,10],"step":1,"value":3,
                "lower_label":"Low","upper_label":"High","h_knob":"X"}),
            json!({"range":[0,10],"step":1,"value":3,"calls":[
                {"method":"orientation","value":"horizontal"},
                {"method":"lower_label","value":"Low"},
                {"method":"upper_label","value":"High"},
                {"method":"h_knob","value":"X"}]}),
            json!({"direction":"horizontal","range":[0,10],"step":1,"value":3,
                "lower_bound":"Low","upper_bound":"High","horizontal_knob":"Y"}),
        ),
    ] {
        let expected = render(kind, direct);
        assert_eq!(expected, render(kind, alias), "{kind}: property aliases");
        assert_eq!(expected, render(kind, calls), "{kind}: builder calls");
        assert_ne!(expected, render(kind, changed), "{kind}: property ignored");
    }
}
