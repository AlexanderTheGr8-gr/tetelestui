use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, KeyCode},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::universal::render_schema_tui;
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    loop {
        terminal.draw(render)?;
        if let Some(key) = event::read()?.as_key_press_event() {
            if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc) {
                break Ok(());
            }
        }
    }
}

fn render(frame: &mut Frame<'_>) {
    if let Err(err) = try_render(frame) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>) -> Result<()> {
    render_schema_tui(frame, frame.area(), &schema())
}

fn schema() -> Value {
    load_example_schema_or("universal", fallback_schema)
}

fn fallback_schema() -> Value {
    json!({
        "type": "rBlock",
        "props": {
            "constructor": "bordered",
            "title": " Universal schema renderer: q/Esc quit ",
            "border_type": "rounded",
            "border_style": { "fg": "cyan" },
            "padding": { "left": 1, "right": 1, "top": 0, "bottom": 0 }
        },
        "children": [{
            "type": "rLayout",
            "props": {
                "direction": "vertical",
                "constraints": ["len:3", "len:10", "len:10", "len:10", "fill"],
                "spacing": 1
            },
            "children": [
                {
                    "type": "rTabs",
                    "props": {
                        "titles": ["Overview", "Widgets", "Stateful", "Charts"],
                        "select": 1,
                        "style": { "fg": "gray" },
                        "highlight_style": { "fg": "black", "bg": "yellow", "bold": true },
                        "divider": { "content": " • ", "style": { "fg": "dark_gray" } },
                        "padding": { "left": " ", "right": " " },
                        "block": {
                            "type": "rBlock",
                            "props": { "constructor": "bordered", "title": "Tabs", "border_style": { "fg": "cyan" } }
                        }
                    }
                },
                {
                    "type": "rLayout",
                    "props": { "direction": "horizontal", "constraints": ["25%", "25%", "25%", "25%"], "spacing": 1 },
                    "children": [
                        {
                            "type": "rParagraph",
                            "props": {
                                "text": [
                                    "Paragraph widget",
                                    "Block + Text + Wrap",
                                    "This whole screen is one JSON tree."
                                ],
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "Paragraph" } },
                                "wrap": { "trim": true },
                                "style": { "fg": "white" }
                            }
                        },
                        {
                            "type": "rLine",
                            "props": {
                                "spans": [
                                    { "content": "Line ", "style": { "fg": "yellow", "bold": true } },
                                    { "content": "with ", "style": { "fg": "white" } },
                                    { "content": "spans", "style": { "fg": "cyan", "italic": true } }
                                ],
                                "alignment": "center"
                            }
                        },
                        {
                            "type": "rSpan",
                            "props": {
                                "constructor": "styled",
                                "content": "Standalone Span",
                                "style": { "fg": "light_green", "bold": true }
                            }
                        },
                        {
                            "type": "rBlock",
                            "props": {
                                "constructor": "bordered",
                                "title": "Clear overlay cell",
                                "border_style": { "fg": "magenta" }
                            },
                            "children": [
                                { "type": "rClear", "props": {} },
                                {
                                    "type": "rParagraph",
                                    "props": {
                                        "text": "Clear rendered first, then Paragraph over it.",
                                        "wrap": { "trim": true },
                                        "style": { "fg": "yellow" }
                                    }
                                }
                            ]
                        }
                    ]
                },
                {
                    "type": "rLayout",
                    "props": { "direction": "horizontal", "constraints": ["25%", "25%", "25%", "25%"], "spacing": 1 },
                    "children": [
                        {
                            "type": "rList",
                            "state": { "selected": 1 },
                            "props": {
                                "items": [
                                    "List item 1",
                                    { "content": "selected item", "style": { "fg": "yellow", "bold": true } },
                                    { "line": { "spans": ["line ", { "content": "item", "style": { "fg": "cyan" } }] } }
                                ],
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "List" } },
                                "highlight_symbol": "> ",
                                "highlight_style": { "fg": "black", "bg": "yellow" },
                                "highlight_spacing": "always"
                            }
                        },
                        {
                            "type": "rTable",
                            "state": { "selected": 0, "selected_column": 1 },
                            "props": {
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "Table" } },
                                "widths": [{ "length": 6 }, { "percentage": 35 }, { "fill": 1 }],
                                "header": { "cells": ["ID", "Name", "Status"], "style": { "bold": true, "fg": "white" } },
                                "rows": [
                                    ["1", "Gauge", "ok"],
                                    ["2", "Chart", "ok"],
                                    ["3", "Canvas", "ok"]
                                ],
                                "highlight_symbol": "» ",
                                "row_highlight_style": { "fg": "black", "bg": "yellow", "bold": true }
                            }
                        },
                        {
                            "type": "rGauge",
                            "props": {
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "Gauge" } },
                                "percent": 67,
                                "label": "67%",
                                "gauge_style": { "fg": "light_green", "bg": "black" },
                                "use_unicode": true
                            }
                        },
                        {
                            "type": "rLineGauge",
                            "props": {
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "LineGauge" } },
                                "ratio": 0.42,
                                "label": "0.42",
                                "filled_symbol": "━",
                                "unfilled_symbol": "─",
                                "filled_style": { "fg": "cyan", "bold": true },
                                "unfilled_style": { "fg": "dark_gray" }
                            }
                        }
                    ]
                },
                {
                    "type": "rLayout",
                    "props": { "direction": "horizontal", "constraints": ["25%", "25%", "25%", "25%"], "spacing": 1 },
                    "children": [
                        {
                            "type": "rSparkline",
                            "props": {
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "Sparkline" } },
                                "data": [0, 2, 3, 4, 1, 4, 10, 8, 7, 3, 1, 6],
                                "max": 10,
                                "direction": "left_to_right",
                                "style": { "fg": "light_green" },
                                "bar_set": "nine_levels"
                            }
                        },
                        {
                            "type": "rBarChart",
                            "props": {
                                "constructor": "grouped",
                                "data": [
                                    { "label": "A", "bars": [{ "label": "A0", "value": 4 }, { "label": "A1", "value": 7 }] },
                                    { "label": "B", "bars": [{ "label": "B0", "value": 5 }, { "label": "B1", "value": 9 }] }
                                ],
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "BarChart" } },
                                "bar_width": 3,
                                "bar_gap": 1,
                                "group_gap": 2,
                                "bar_set": "nine_levels",
                                "max": 10,
                                "bar_style": { "fg": "green" },
                                "value_style": { "fg": "white", "bold": true },
                                "label_style": { "fg": "gray" },
                                "direction": "vertical"
                            }
                        },
                        {
                            "type": "rChart",
                            "props": {
                                "datasets": [
                                    {
                                        "name": "line",
                                        "graph_type": "line",
                                        "marker": "braille",
                                        "style": { "fg": "cyan" },
                                        "data": [[0.0, 1.0], [1.0, 3.0], [2.0, 2.0], [3.0, 5.0], [4.0, 4.0], [5.0, 7.0]]
                                    },
                                    {
                                        "name": "scatter",
                                        "graph_type": "scatter",
                                        "marker": "dot",
                                        "style": { "fg": "yellow" },
                                        "data": [[0.5, 5.0], [1.5, 2.0], [2.5, 6.0], [3.5, 3.0], [4.5, 8.0]]
                                    }
                                ],
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "Chart" } },
                                "x_axis": { "bounds": [0.0, 5.0], "labels": ["0", "2.5", "5"], "style": { "fg": "gray" } },
                                "y_axis": { "bounds": [0.0, 10.0], "labels": ["0", "5", "10"], "style": { "fg": "gray" } },
                                "legend_position": "top_right"
                            }
                        },
                        {
                            "type": "rCanvas",
                            "props": {
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "Canvas" } },
                                "x_bounds": [-180.0, 180.0],
                                "y_bounds": [-90.0, 90.0],
                                "background_color": "reset",
                                "marker": "braille",
                                "paint": [
                                    { "type": "map", "resolution": "low", "color": "dark_gray" },
                                    { "type": "layer" },
                                    { "type": "line", "x1": -120.0, "y1": -20.0, "x2": 120.0, "y2": 40.0, "color": "yellow" },
                                    { "type": "circle", "x": 45.0, "y": 20.0, "radius": 12.0, "color": "red" },
                                    { "type": "points", "coords": [[0.0, 0.0], [10.0, 10.0], [20.0, 5.0]], "color": "cyan" }
                                ]
                            }
                        }
                    ]
                },
                {
                    "type": "rLayout",
                    "props": { "direction": "horizontal", "constraints": ["20%", "20%", "20%", "20%", "20%"], "spacing": 1 },
                    "children": [
                        {
                            "type": "rMonthly",
                            "props": {
                                "display_date": "2024-06-29",
                                "events": {
                                    "today": { "fg": "red", "bold": true },
                                    "items": [
                                        { "date": "2024-06-29", "style": { "fg": "blue", "italic": true, "bold": true } },
                                        { "date": "2024-06-01", "style": { "fg": "yellow", "underlined": true } }
                                    ]
                                },
                                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "Monthly" } },
                                "show_surrounding": { "fg": "dark_gray" },
                                "show_month_header": { "bold": true, "fg": "yellow" },
                                "show_weekdays_header": { "italic": true, "fg": "light_green" },
                                "default_style": { "fg": "white" }
                            }
                        },
                        {
                            "type": "rLogo",
                            "props": { "constructor": "small" }
                        },
                        {
                            "type": "rMascot",
                            "props": { "eye": "red" }
                        },
                        {
                            "type": "rScrollbar",
                            "state": { "content_length": 100, "position": 35, "viewport_content_length": 20 },
                            "props": {
                                "orientation": "vertical_right",
                                "begin_symbol": "↑",
                                "end_symbol": "↓",
                                "thumb_style": { "fg": "yellow", "bold": true },
                                "track_style": { "fg": "dark_gray" }
                            }
                        },
                        {
                            "type": "yMargin",
                            "props": { "vertical": 1, "horizontal": 1 },
                            "children": [{
                                "type": "rParagraph",
                                "props": {
                                    "text": "Margin container node",
                                    "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "Margin" } },
                                    "alignment": "center"
                                }
                            }]
                        }
                    ]
                }
            ]
        }]
    })
}
