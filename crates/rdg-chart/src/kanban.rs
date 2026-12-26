//! Kanban boards: equal columns side by side, cards stacked in each.
//!
//! Every column is as wide as the theme's `kanban.width` (wider only when a word could
//! not fit a card), on one light surface, its header the column's name and its card
//! count, `cards / wip` when it has a work-in-progress limit. A column over its limit
//! says so in a pill of the status palette's critical colour, text and colour together.
//! The cards stack from the top in the author's order: tag pills (each tag a tint of its
//! palette slot, in order of first use), the label wrapped to the card, then a muted
//! line with the assignee and the priority's word. A priority also draws a bar along
//! the card's left edge in the status colour that carries its meaning (urgent critical,
//! high serious, medium warning; low a neutral grey). Columns share one header height,
//! so their first cards line up, and one height, the tallest column's; columns never
//! wrap. In draw.io a column is a swimlane and a card a container, so a card moves with
//! its column and its tags with the card.

use rdg_layout::wrap_label;
use rdg_schema::chart::{ChartPayload, ColumnDef, Priority};

use crate::Issue;
use crate::chrome::{Ctx, Header, assemble};
use crate::mindmap::tint;
use crate::scene::{Anchor, Baseline, Card, Corners, Frame, Item, Name, Rect, Role, Scene, Shape, Text};

/// Every problem with a kanban payload; `palette` is the theme's tag colour limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize) -> Vec<Issue> {
    let mut issues = crate::not_for(
        "kanban",
        &[
            ("categories", !p.categories.is_empty()),
            ("series", !p.series.is_empty()),
            ("data", p.data.is_some()),
            ("x", p.x.is_some()),
            ("y", p.y.is_some()),
            ("slices", !p.slices.is_empty()),
            ("root", p.root.is_some()),
            ("sections", !p.sections.is_empty()),
            ("tasks", !p.tasks.is_empty()),
            ("events", !p.events.is_empty()),
            ("links", !p.links.is_empty()),
            ("rows", !p.rows.is_empty()),
            ("values", !p.values.is_empty()),
            ("items", !p.items.is_empty()),
            ("people", !p.people.is_empty()),
        ],
    );
    if p.columns.is_empty() {
        issues.push(Issue::error("columns", "a kanban needs `columns`: each a `name` with its `cards`"));
    }
    if p.legend == Some(true) {
        issues.push(Issue::warning("legend", "a kanban names every tag on its pill; `legend` is ignored"));
    }
    for (i, col) in p.columns.iter().enumerate() {
        if col.name.trim().is_empty() {
            issues.push(Issue::error(&format!("columns[{i}].name"), "a column needs a name"));
        }
        if col.wip.is_some_and(|w| !(w >= 1.0 && w.fract() == 0.0)) {
            issues.push(Issue::error(&format!("columns[{i}].wip"), "a work-in-progress limit is a whole number of cards, 1 or more"));
        }
        for (j, card) in col.cards.iter().enumerate() {
            if card.label.trim().is_empty() {
                issues.push(Issue::error(&format!("columns[{i}].cards[{j}].label"), "a card needs a label"));
            }
        }
    }
    let tags = tag_order(&p.columns);
    if tags.len() > palette {
        let grey: Vec<String> = tags[palette..].iter().map(|t| format!("`{t}`")).collect();
        issues.push(Issue {
            hint: Some(format!("keep {palette} tags: give the cards tagged {} one of the first {palette} (`{}`, …), or no tag", grey.join(", "), tags[0])),
            ..Issue::warning("columns", &format!("{} distinct tags, but the theme's palette has {palette} colours: tags after the first {palette} share the neutral grey", tags.len()))
        });
    }
    issues
}

/// The kanban fields on a heatmap, whose `columns` are labels only.
pub(crate) fn cards_on_heatmap(p: &ChartPayload) -> Vec<Issue> {
    let mut issues = Vec::new();
    for (i, col) in p.columns.iter().enumerate() {
        if !col.cards.is_empty() {
            issues.push(Issue::error(&format!("columns[{i}].cards"), "`cards` is a kanban field; a heatmap column is a label"));
        }
        if col.wip.is_some() {
            issues.push(Issue::error(&format!("columns[{i}].wip"), "`wip` is a kanban field; a heatmap column is a label"));
        }
    }
    issues
}

/// Every tag, in order of first use (its palette slot).
fn tag_order(columns: &[ColumnDef]) -> Vec<&str> {
    let mut tags: Vec<&str> = Vec::new();
    for tag in columns.iter().flat_map(|c| &c.cards).flat_map(|c| &c.tag) {
        if !tags.contains(&tag.as_str()) {
            tags.push(tag);
        }
    }
    tags
}

/// The text of a column's count: the cards, over the limit when there is one.
fn count_text(col: &ColumnDef) -> (String, bool) {
    let n = col.cards.len();
    match col.wip {
        Some(w) => (format!("{n} / {w}"), n as f64 > w),
        None => (n.to_string(), false),
    }
}

/// One card's parts, measured; placed once the column's top is known.
struct CardPlan {
    /// Tag pills: text, fill, x from the card's left, row.
    tags: Vec<(String, String, f64, usize)>,
    tag_rows: usize,
    label: Vec<String>,
    assignee: Option<String>,
    priority: Option<Priority>,
    h: f64,
    name: String,
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    let c = &ctx.theme.chart;
    let k = &c.kanban;
    let ink = &ctx.theme.text;
    let tags = tag_order(&p.columns);
    let tag_fill = |tag: &str| {
        let slot = tags.iter().position(|t| *t == tag).and_then(|i| c.palette.get(i)).unwrap_or(&c.other);
        tint(slot, &k.card, k.tag_tint)
    };
    let (name_lh, count_lh, label_lh, meta_lh) = (ctx.line_height(k.name_size), ctx.line_height(k.count_size), ctx.line_height(k.label_size), ctx.line_height(k.meta_size));
    let longest_word = |s: &str, size: f64, bold: bool| ctx.tokens.widest(s.split_whitespace(), size, bold);
    // The count's width in a column's header: plain text, or the over-limit pill.
    let over_text = |col: &ColumnDef| format!("{} over limit", count_text(col).0);
    let count_w = |col: &ColumnDef| match count_text(col) {
        (_, true) => ctx.bold_width(&over_text(col), k.count_size - 1.0) + 2.0 * k.tag_padding,
        (t, false) => ctx.text_width(&t, k.count_size),
    };

    // --- Width: the theme's, unless a word or a header could not fit ---------------------
    let header_gap = k.padding;
    let need = p
        .columns
        .iter()
        .flat_map(|col| {
            let header = 2.0 * k.padding + longest_word(&col.name, k.name_size, true) + header_gap + count_w(col);
            let cards = col.cards.iter().map(|card| {
                let tag = card.tag.iter().map(|t| ctx.text_width(t, k.tag_size) + 2.0 * k.tag_padding).fold(0.0, f64::max);
                2.0 * (k.padding + k.padding_x) + longest_word(&card.label, k.label_size, false).max(tag)
            });
            std::iter::once(header).chain(cards)
        })
        .fold(k.width, f64::max);
    let lane_w = need.ceil();
    let card_w = lane_w - 2.0 * k.padding;
    let text_w = card_w - 2.0 * k.padding_x;
    let chars = |size: f64| ((text_w / ctx.tokens.char_width(size)).floor() as usize).max(1);

    // --- Headers: one height for all, so the first cards line up -------------------------
    let names: Vec<Vec<String>> = p
        .columns
        .iter()
        .map(|col| {
            let room = lane_w - 2.0 * k.padding - header_gap - count_w(col);
            wrap_label(&col.name, ((room / ctx.tokens.char_width(k.name_size)).floor() as usize).max(1))
        })
        .collect();
    let header_h = names.iter().map(|n| (n.len() as f64 * name_lh).max(k.tag_height)).fold(count_lh, f64::max) + 2.0 * k.padding;

    // --- Cards, measured -----------------------------------------------------------------
    let plans: Vec<Vec<CardPlan>> = p
        .columns
        .iter()
        .map(|col| {
            col.cards
                .iter()
                .map(|card| {
                    let (mut x, mut row, mut placed) = (0.0, 0usize, Vec::new());
                    for tag in &card.tag {
                        let w = ctx.text_width(tag, k.tag_size) + 2.0 * k.tag_padding;
                        if x > 0.0 && x + w > text_w {
                            (x, row) = (0.0, row + 1);
                        }
                        placed.push((tag.clone(), tag_fill(tag), x, row));
                        x += w + k.tag_gap;
                    }
                    let tag_rows = if placed.is_empty() { 0 } else { row + 1 };
                    let label = wrap_label(&card.label, chars(k.label_size));
                    let meta = card.assignee.is_some() || card.priority.is_some();
                    let tags_h = if tag_rows > 0 { tag_rows as f64 * k.tag_height + (tag_rows - 1) as f64 * k.tag_gap + k.row_gap } else { 0.0 };
                    let meta_h = if meta { k.row_gap + meta_lh } else { 0.0 };
                    let h = (2.0 * k.padding_y + tags_h + label.len() as f64 * label_lh + meta_h).ceil();
                    CardPlan { tags: placed, tag_rows, label, assignee: card.assignee.clone(), priority: card.priority, h, name: card.label.trim().to_string() }
                })
                .collect()
        })
        .collect();
    let stack_h = |cards: &[CardPlan]| cards.iter().map(|c| c.h).sum::<f64>() + cards.len().saturating_sub(1) as f64 * k.card_gap;
    let lane_h = (header_h + plans.iter().map(|c| stack_h(c)).fold(0.0, f64::max) + k.padding).ceil();

    // --- Items: a column frame, then its count, then its cards (each a frame of its own) --
    let mut items: Vec<Item> = Vec::new();
    let text = |x: f64, y: f64, s: &str, anchor: Anchor, size: f64, bold: bool, color: &str| Text {
        x,
        y,
        text: s.to_string(),
        anchor,
        baseline: Baseline::Hanging,
        size,
        bold,
        color: color.to_string(),
        rotate: 0.0,
        width: ctx.tokens.text_width(s, size, bold),
        height: ctx.line_height(size),
    };
    let mut overs = 0;
    let mut datum = 0;
    for (i, (col, cards)) in p.columns.iter().zip(&plans).enumerate() {
        let x = i as f64 * (lane_w + k.gap);
        let lane = items.len();
        let mut members = Vec::new();
        let name_top = k.padding + ((header_h - 2.0 * k.padding) - names[i].len() as f64 * name_lh) / 2.0;
        let lines = names[i].iter().enumerate().map(|(r, l)| text(x + k.padding, name_top + r as f64 * name_lh, l, Anchor::Start, k.name_size, true, &ink.primary)).collect();
        let frame = Frame { card: Card { x, y: 0.0, w: lane_w, h: lane_h, fill: Some(k.lane.clone()), radius: k.lane_radius, underline: None, lines }, header: header_h, members: Vec::new() };
        items.push(Item { role: Role::Grid, series: None, name: None, datum: None, shape: Shape::Frame(frame) });

        // The count, or the over-limit pill: right-aligned, centred on the header.
        let mid = header_h / 2.0;
        let right = x + lane_w - k.padding;
        let (count, over) = count_text(col);
        members.push(items.len());
        if over {
            overs += 1;
            let s = over_text(col);
            let w = (ctx.bold_width(&s, k.count_size - 1.0) + 2.0 * k.tag_padding).ceil();
            let t = text(right - w / 2.0, mid - ctx.line_height(k.count_size - 1.0) / 2.0, &s, Anchor::Middle, k.count_size - 1.0, true, ctx.ink_on(&k.over));
            let pill = Card { x: right - w, y: mid - k.tag_height / 2.0, w, h: k.tag_height, fill: Some(k.over.clone()), radius: k.tag_height / 2.0, underline: None, lines: vec![t] };
            items.push(Item { role: Role::Label, series: None, name: Some(Name::new(col.name.trim(), ": ", &s)), datum: None, shape: Shape::Card(pill) });
        } else {
            items.push(Item { role: Role::Label, series: None, name: None, datum: None, shape: Shape::Text(text(right, mid - count_lh / 2.0, &count, Anchor::End, k.count_size, false, &ink.muted)) });
        }

        let mut y = header_h;
        for plan in cards {
            let cx = x + k.padding;
            let inner = cx + k.padding_x;
            let mut top = y + k.padding_y;
            // The card's own parts, after it: its bar, tags and muted line.
            let mut parts: Vec<Item> = Vec::new();
            if let Some(pr) = plan.priority {
                let fill = match pr {
                    Priority::Urgent => &k.priority.urgent,
                    Priority::High => &k.priority.high,
                    Priority::Medium => &k.priority.medium,
                    Priority::Low => &k.priority.low,
                };
                let bar = Rect { x: cx + k.bar_inset, y: y + k.bar_inset, w: k.bar_width, h: plan.h - 2.0 * k.bar_inset, fill: fill.clone(), corners: Corners::uniform(k.bar_width / 2.0), hatch: None };
                parts.push(Item { role: Role::Mark, series: None, name: None, datum: Some(datum), shape: Shape::Rect(bar) });
            }
            for (tag, fill, tx, row) in &plan.tags {
                let ty = top + *row as f64 * (k.tag_height + k.tag_gap);
                let w = (ctx.text_width(tag, k.tag_size) + 2.0 * k.tag_padding).ceil();
                let t = text(inner + tx + w / 2.0, ty + (k.tag_height - ctx.line_height(k.tag_size)) / 2.0, tag, Anchor::Middle, k.tag_size, false, &ink.primary);
                let pill = Card { x: inner + tx, y: ty, w, h: k.tag_height, fill: Some(fill.clone()), radius: k.tag_height / 2.0, underline: None, lines: vec![t] };
                parts.push(Item { role: Role::Label, series: None, name: None, datum: Some(datum), shape: Shape::Card(pill) });
            }
            if plan.tag_rows > 0 {
                top += plan.tag_rows as f64 * k.tag_height + (plan.tag_rows - 1) as f64 * k.tag_gap + k.row_gap;
            }
            let lines: Vec<Text> = plan.label.iter().enumerate().map(|(r, l)| text(inner, top + r as f64 * label_lh, l, Anchor::Start, k.label_size, false, &ink.primary)).collect();
            top += plan.label.len() as f64 * label_lh + k.row_gap;
            if let Some(a) = &plan.assignee {
                parts.push(Item { role: Role::Label, series: None, name: None, datum: Some(datum), shape: Shape::Text(text(inner, top, a.trim(), Anchor::Start, k.meta_size, false, &ink.muted)) });
            }
            if let Some(pr) = plan.priority {
                parts.push(Item { role: Role::Label, series: None, name: None, datum: Some(datum), shape: Shape::Text(text(cx + card_w - k.padding_x, top, pr.word(), Anchor::End, k.meta_size, false, &ink.muted)) });
            }
            let card = items.len();
            members.push(card);
            let frame = Frame { card: Card { x: cx, y, w: card_w, h: plan.h, fill: Some(k.card.clone()), radius: k.card_radius, underline: None, lines }, header: 0.0, members: (card + 1..=card + parts.len()).collect() };
            items.push(Item { role: Role::Mark, series: None, name: Some(plan.name.clone().into()), datum: Some(datum), shape: Shape::Frame(frame) });
            items.extend(parts);
            datum += 1;
            y += plan.h + k.card_gap;
        }
        if let Shape::Frame(f) = &mut items[lane].shape {
            f.members = members;
        }
    }

    let notes = if overs > 0 { vec![format!("{overs} column(s) over their work-in-progress limit")] } else { Vec::new() };
    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    let canvas = p.canvas.as_ref();
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_render_core::theme::Theme;

    const BOARD: &str = "diagram_type: kanban\ncolumns:\n  - name: To do\n    cards:\n      - {label: Write the release notes for the spring launch, tag: [docs, web], priority: urgent}\n      - Fix login\n  - name: Doing\n    wip: 1\n    cards: [{label: A, assignee: Ana}, {label: B, priority: low}]\n  - Done\n";

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn frames(s: &Scene) -> Vec<(usize, &Frame)> {
        s.items.iter().enumerate().filter_map(|(i, it)| if let Shape::Frame(f) = &it.shape { Some((i, f)) } else { None }).collect()
    }

    #[test]
    fn more_tags_than_colours_names_the_tags_drawn_grey() {
        let cards: Vec<String> = (1..=10).map(|i| format!("{{label: C{i}, tag: t{i}}}")).collect();
        let board = |n: usize| ChartPayload::from_yaml(&format!("diagram_type: kanban\ncolumns:\n  - name: To do\n    cards: [{}]\n", cards[..n].join(", "))).unwrap();
        assert!(issues(&board(8), 8).is_empty());
        let found = issues(&board(10), 8);
        assert_eq!(found.len(), 1);
        assert!(!found[0].error && found[0].path == "columns" && found[0].message.starts_with("10 distinct tags, but the theme's palette has 8 colours"));
        assert_eq!(found[0].hint.as_deref(), Some("keep 8 tags: give the cards tagged `t9`, `t10` one of the first 8 (`t1`, …), or no tag"));
    }

    #[test]
    fn columns_are_equal_lanes_with_their_cards_stacked_inside() {
        let s = scene(BOARD);
        let lanes: Vec<_> = frames(&s).into_iter().filter(|(_, f)| f.header > 0.0).collect();
        assert_eq!(lanes.len(), 3, "a bare label is an empty column");
        assert!(lanes.iter().all(|(_, f)| f.card.w == lanes[0].1.card.w && f.card.h == lanes[0].1.card.h));
        assert!(lanes.windows(2).all(|w| w[1].1.card.x > w[0].1.card.x + w[0].1.card.w), "side by side, never wrapped");
        let (_, todo) = lanes[0];
        let cards: Vec<&Frame> = todo.members.iter().filter_map(|&m| if let Shape::Frame(f) = &s.items[m].shape { Some(f) } else { None }).collect();
        assert_eq!(cards.len(), 2);
        assert!(cards[0].card.y >= todo.card.y + todo.header && cards[1].card.y > cards[0].card.y + cards[0].card.h, "stacked under the header");
        assert!(cards[0].card.lines.len() > 1, "a long label wraps");
        // The urgent card's bar is the status palette's critical colour; its tags are its pills.
        let parts: Vec<&Shape> = cards[0].members.iter().map(|&m| &s.items[m].shape).collect();
        assert!(matches!(parts[0], Shape::Rect(r) if r.fill == "#dc3c3d"), "{:?}", parts[0]);
        assert_eq!(parts.iter().filter(|p| matches!(p, Shape::Card(c) if c.h < cards[0].card.h)).count(), 2);
        assert!(parts.iter().any(|p| matches!(p, Shape::Text(t) if t.text == "Urgent")), "the priority in words too");
    }

    #[test]
    fn a_column_over_its_limit_says_so_in_words() {
        let s = scene(BOARD);
        let texts: Vec<String> = s.items.iter().flat_map(|it| match &it.shape {
            Shape::Text(t) => vec![t.text.clone()],
            Shape::Card(c) | Shape::Frame(Frame { card: c, .. }) => c.lines.iter().map(|l| l.text.clone()).collect(),
            _ => vec![],
        }).collect();
        assert!(texts.contains(&"2 / 1 over limit".to_string()), "{texts:?}");
        assert!(texts.contains(&"2".to_string()) && texts.contains(&"0".to_string()), "plain counts elsewhere");
        let under = scene(&BOARD.replace("wip: 1", "wip: 4"));
        assert!(under.items.iter().any(|it| matches!(&it.shape, Shape::Text(t) if t.text == "2 / 4")));
        assert!(under.notes.is_empty() && !s.notes.is_empty());
    }

    #[test]
    fn bad_columns_name_their_path_and_heatmaps_refuse_cards() {
        let theme = Theme::builtin("light").unwrap();
        let errors = |yaml: &str| -> Vec<String> { crate::validate(&ChartPayload::from_yaml(yaml).unwrap(), &theme).into_iter().filter(|i| i.error).map(|i| i.path).collect() };
        assert!(errors(BOARD).is_empty());
        assert_eq!(errors(&BOARD.replace("wip: 1", "wip: 1.5")), ["columns[1].wip"]);
        assert_eq!(errors("diagram_type: kanban\ncolumns: [{name: A, cards: [{label: ' '}]}]\n"), ["columns[0].cards[0].label"]);
        assert_eq!(errors("diagram_type: kanban\ncolumns: [A]\nrows: [x]\n"), ["rows"]);
        assert_eq!(errors("diagram_type: heatmap\nrows: [a]\ncolumns: [{name: x, cards: [y]}]\nvalues: [[1]]\n"), ["columns[0].cards"]);
        assert_eq!(errors("diagram_type: funnel\ndata: {a: 1}\ncolumns: [{name: A, cards: [x]}]\n"), ["columns"]);
    }
}
