//! Sequence diagram layout.
//!
//! Participants sit left to right (a group's members kept together), each with a
//! lifeline; the script (`CompiledGraph::sequence`) is laid out top to bottom, one row
//! per message, note, fragment boundary or divider.
//!
//! Horizontal spacing is solved from what has to fit between lifelines — message
//! labels, self-call loops, notes, fragment headers — rather than a fixed pitch: each
//! requirement is a minimum distance between two lifelines, applied narrowest span
//! first by widening the gaps it spans evenly (widening never breaks one already met).
//!
//! Activations: each reply answers one call, the most recent unanswered call from its
//! receiver to its sender, and a call that a reply answers opens a bar on its receiver
//! (a reply closes its sender's innermost bar); `activate` / `deactivate` on a message
//! override that. The operands of a fragment with several (`alt` / `else`, `par` /
//! `and`) each start from the state the fragment started in: a reply never answers a
//! call made in a sibling operand, the bars open when the fragment began are drawn
//! again from each further operand's separator, and bars still open at an operand's
//! end close at the separator that ends it, so each operand shows who is mid-call in
//! it. Bars nest, each level offset by half a bar, and arrows meet the bar's edge, not
//! the lifeline.
//!
//! A destroy ends the receiver's lifeline in an ✕. Inside an operand of an `alt`, `opt`,
//! `loop` or `break` (the innermost such fragment; `par`, `critical` and `region` run
//! every operand and do not count), the operand may not run, so the lifeline comes back
//! where that operand ends: at the next separator, else the fragment's bottom. Elsewhere,
//! or for a participant created in that operand, it ends for good.
//!
//! On a tall diagram (or always, or never, by the theme's `sequence.foot_heads`), each
//! participant not destroyed for good gets its head again under the end of its lifeline,
//! all on one row, as Mermaid and PlantUML draw them.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use petgraph::stable_graph::{EdgeIndex, NodeIndex};

use rdg_graph::{CompiledGraph, NotePlacement, SeqItem};

use crate::{DesignTokens, LayoutConfig, LayoutResult, NodeLayout, estimate_node_box, node_lines, wrap_label};

/// One message arrow.
#[derive(Debug, Clone)]
pub struct SequenceMessageLayout {
    pub edge_idx: EdgeIndex,
    pub from_node: NodeIndex,
    pub to_node: NodeIndex,
    /// The arrow's y (a self-call: the top of its loop).
    pub y: f64,
    /// Where the arrow leaves the sender and meets the receiver — the facing edge of
    /// an activation bar, a created participant's box, or the lifeline.
    pub from_x: f64,
    pub to_x: f64,
    pub is_self_call: bool,
    pub is_reply: bool,
    /// Centre x of the label above the arrow: the middle, or, when a lifeline, bar or
    /// group border is in the way there, the middle of the clear stretch of the arrow
    /// nearest it that the label fits. Self-calls: unused (the label is right of the loop).
    pub label_x: f64,
    /// Self-calls: how far the loop reaches right, and how tall it is.
    pub loop_w: f64,
    pub loop_h: f64,
}

/// A stretch of a participant's lifeline (from under its box, or from where it comes back
/// after a branch that destroyed it, to its end or destruction).
#[derive(Debug, Clone)]
pub struct SeqLifeline {
    pub node: NodeIndex,
    pub x: f64,
    pub y0: f64,
    pub y1: f64,
    /// Ends in an ✕ (destroyed by a message).
    pub destroyed: bool,
}

/// An activation bar (`x` is its left edge).
#[derive(Debug, Clone)]
pub struct SeqActivation {
    pub node: NodeIndex,
    pub x: f64,
    pub y0: f64,
    pub y1: f64,
    pub width: f64,
}

#[derive(Debug, Clone)]
pub struct SeqNote {
    /// Wrapped lines (the first carries the kind's mark).
    pub lines: Vec<String>,
    /// `note`, `info`, `warning`, `error` or `success`.
    pub kind: String,
    /// The participants it is over (or beside), as written.
    pub over: Vec<NodeIndex>,
    /// The message it follows in the script (the first one when none comes before it).
    pub after: Option<EdgeIndex>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A combined fragment (`alt`, `loop`, …): a frame with its keyword in a tab at the
/// top left, the guard beside it, and a dashed separator above each further branch.
#[derive(Debug, Clone)]
pub struct SeqFragment {
    pub kind: String,
    pub label: Option<String>,
    /// Where the tab guard's text starts (beside the tab, or past an activation bar).
    pub label_x: f64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Height of the keyword tab.
    pub tab_h: f64,
    /// `(y, guard, guard text x)` of each `else` / `and` separator.
    pub separators: Vec<(f64, Option<String>, f64)>,
    pub depth: usize,
}

/// A full-width separator.
#[derive(Debug, Clone)]
pub struct SeqDivider {
    pub label: String,
    pub y: f64,
}

/// A participant group's box (`group` indexes `CompiledGraph::groups`).
#[derive(Debug, Clone)]
pub struct SeqGroupBox {
    pub group: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Everything a renderer needs to draw a sequence diagram, besides the participant
/// boxes in `LayoutResult::positions`.
#[derive(Debug, Clone)]
pub struct SequenceLayoutInfo {
    /// Participant → lifeline x.
    pub lifeline_x: HashMap<NodeIndex, f64>,
    /// Bottom of the (top-row) participant boxes.
    pub lifeline_top_y: f64,
    /// Bottom of the lifelines.
    pub lifeline_bottom_y: f64,
    /// One or more stretches per participant, top to bottom: several when a destroy in a
    /// conditional operand cuts it and it comes back after the operand.
    pub lifelines: Vec<SeqLifeline>,
    pub messages: Vec<SequenceMessageLayout>,
    pub activations: Vec<SeqActivation>,
    pub notes: Vec<SeqNote>,
    /// Outer fragments before the ones nested in them (draw in order).
    pub fragments: Vec<SeqFragment>,
    pub dividers: Vec<SeqDivider>,
    pub groups: Vec<SeqGroupBox>,
    /// The participant heads repeated under the lifelines' ends when the lifelines are
    /// long (theme `sequence.foot_heads` forces it on or off), one per participant not
    /// destroyed for good, all tops on one row; drawn like the heads in
    /// `LayoutResult::positions`, with no arrows attached.
    pub foot: Vec<(NodeIndex, NodeLayout)>,
    /// Horizontal extent of the content (dividers span it).
    pub min_x: f64,
    pub max_x: f64,
}

impl SequenceLayoutInfo {
    /// Moves everything down by `dy` (the heads in `LayoutResult::positions` are the caller's).
    pub fn shift_down(&mut self, dy: f64) {
        // Every field is named, so a new one cannot be left behind unnoticed.
        let Self { lifeline_x: _, lifeline_top_y, lifeline_bottom_y, lifelines, messages, activations, notes, fragments, dividers, groups, foot, min_x: _, max_x: _ } = self;
        let ys = [lifeline_top_y, lifeline_bottom_y]
            .into_iter()
            .chain(lifelines.iter_mut().flat_map(|l| [&mut l.y0, &mut l.y1]))
            .chain(messages.iter_mut().map(|m| &mut m.y))
            .chain(activations.iter_mut().flat_map(|a| [&mut a.y0, &mut a.y1]))
            .chain(notes.iter_mut().map(|n| &mut n.y))
            .chain(fragments.iter_mut().flat_map(|f| std::iter::once(&mut f.y).chain(f.separators.iter_mut().map(|s| &mut s.0))))
            .chain(dividers.iter_mut().map(|d| &mut d.y))
            .chain(groups.iter_mut().map(|g| &mut g.y))
            .chain(foot.iter_mut().map(|(_, nl)| &mut nl.y));
        for y in ys {
            *y += dy;
        }
    }
}

/// Font metrics used throughout.
struct Metrics {
    lbl_lh: f64,
    note_lh: f64,
    bar_w: f64,
}

impl Metrics {
    fn new(t: &DesignTokens) -> Self {
        Self {
            lbl_lh: t.line_height(t.edge_label_font_size),
            note_lh: t.line_height(t.detail_font_size),
            bar_w: t.seq_activation_width,
        }
    }
}

/// A message's label lines, with its step number prefixed when numbered.
pub fn message_label_lines(compiled: &CompiledGraph, e: EdgeIndex) -> Vec<String> {
    let ed = &compiled.graph[e];
    let mut lines: Vec<String> = ed.label.as_deref().map(|l| l.lines().map(str::to_string).collect()).unwrap_or_default();
    if let Some(n) = &ed.step {
        match lines.first_mut() {
            Some(first) => *first = format!("{n}. {first}"),
            None => lines.push(format!("{n}.")),
        }
    }
    lines
}

/// Padding of a message label's backdrop beyond its widest line (renderers draw it).
pub const MESSAGE_LABEL_PAD: f64 = 4.0;

/// Width of a message's label lines.
fn label_text_w(lines: &[String], t: &DesignTokens) -> f64 {
    t.widest(lines, t.edge_label_font_size, false)
}

/// Width of a fragment's keyword in its tab.
fn keyword_w(kind: &str, t: &DesignTokens) -> f64 {
    t.text_width(kind, t.edge_label_font_size, true)
}

/// Width of a fragment's guard, in the brackets it is drawn with.
fn guard_w(guard: &str, t: &DesignTokens) -> f64 {
    t.text_width(&format!("[{guard}]"), t.edge_label_font_size, false)
}

/// Side of a note's folded top-right corner (renderers draw it).
const NOTE_FOLD: f64 = 8.0;

impl SeqNote {
    /// The folded corner's side: smaller on a note too low to hold it whole.
    pub fn fold(&self) -> f64 {
        NOTE_FOLD.min(self.h / 3.0)
    }
}

/// A note's wrapped lines and box size. The fold has a column of its own right of the
/// text's padding, so every line ends as far from it as it starts from the left edge.
fn note_box(text: &str, kind: &str, t: &DesignTokens, m: &Metrics) -> (Vec<String>, f64, f64) {
    let mark = match kind {
        "info" => "ℹ ",
        "warning" => "⚠ ",
        "error" => "✖ ",
        "success" => "✔ ",
        _ => "",
    };
    let mut lines = wrap_label(text, t.seq_note_wrap_chars);
    if let Some(first) = lines.first_mut() {
        first.insert_str(0, mark);
    }
    let w = t.widest(&lines, t.detail_font_size, false) + t.px(2.0) + NOTE_FOLD;
    let h = lines.len() as f64 * m.note_lh + t.px(1.5);
    (lines, w.max(t.px(6.0)), h)
}

/// Width a fragment's header needs: the keyword tab plus the widest guard.
fn fragment_header_w(kind: &str, sections: &[(Option<String>, Vec<SeqItem>)], t: &DesignTokens) -> f64 {
    let tab = keyword_w(kind, t) + t.px(2.5);
    let guard = sections
        .iter()
        .filter_map(|(g, _)| g.as_ref())
        .map(|g| guard_w(g, t))
        .fold(0.0, f64::max);
    tab + guard + t.px(2.0)
}

/// Where a guard's text of width `w` starts: at `x`, or past the right side of each
/// activation bar (`bars`, x ranges at the guard's height) its plate would overlap, with
/// the plate `clear` from it.
fn guard_x(mut x: f64, w: f64, bars: &[(f64, f64)], clear: f64) -> f64 {
    let half = MESSAGE_LABEL_PAD / 2.0;
    while let Some(&(_, r)) = bars.iter().find(|&&(l, r)| l < x + w + half && r > x - half) {
        x = r + half + clear;
    }
    x
}

/// Drawn as a stick figure, not a box.
fn is_actor(compiled: &CompiledGraph, n: NodeIndex) -> bool {
    compiled.graph[n].shape.as_deref() == Some("actor")
}

/// Participant box size: a card sized to its label, or an actor figure with the label
/// underneath.
fn participant_size(compiled: &CompiledGraph, n: NodeIndex, t: &DesignTokens) -> (f64, f64) {
    let nd = &compiled.graph[n];
    if is_actor(compiled, n) {
        let lines = node_lines(nd, t.wrap_chars_normal);
        let w = lines.iter().map(|l| t.text_width(&l.text, t.font_size, !l.is_subtitle)).fold(0.0, f64::max);
        return ((w + t.px(1.0)).max(t.px(6.0)), actor_figure_h(t) + lines.len() as f64 * t.line_height(t.font_size));
    }
    estimate_node_box(nd, nd.icon.is_some(), t.px(12.0), t.px(5.0), t)
}

/// Height of an actor's stick figure (the label goes under it).
pub fn actor_figure_h(t: &DesignTokens) -> f64 {
    t.px(4.5)
}

/// A message, flattened out of the script tree.
struct Msg {
    edge: EdgeIndex,
    src: NodeIndex,
    dst: NodeIndex,
    activate: Option<bool>,
    deactivate: Option<bool>,
    create: bool,
    destroy: bool,
    is_reply: bool,
    /// A call that a reply answers.
    answered: bool,
}

/// Flattens the script into its messages and pairs each reply with the call it answers:
/// the most recent call in `pending` (calls not answered yet) from the reply's receiver
/// to its sender. Each operand of a fragment starts from the calls pending when the
/// fragment began; the script goes on from the last operand's.
fn flatten(items: &[SeqItem], compiled: &CompiledGraph, out: &mut Vec<Msg>, pending: &mut Vec<usize>) {
    for it in items {
        match it {
            SeqItem::Message { edge, activate, deactivate, create, destroy } => {
                let (src, dst) = compiled.graph.edge_endpoints(*edge).expect("message edge");
                let style = compiled.graph[*edge].edge_style.as_deref().unwrap_or("");
                let (is_reply, is_async) = (matches!(style, "reply" | "return" | "response"), style == "async");
                if src != dst && is_reply {
                    if let Some(i) = pending.iter().rposition(|&c| out[c].src == dst && out[c].dst == src) {
                        let c = pending.remove(i);
                        out[c].answered = true;
                    }
                } else if src != dst && !is_async {
                    pending.push(out.len());
                }
                out.push(Msg {
                    edge: *edge,
                    src,
                    dst,
                    activate: *activate,
                    deactivate: *deactivate,
                    create: *create,
                    destroy: *destroy,
                    is_reply,
                    answered: false,
                });
            }
            SeqItem::Fragment { sections, .. } => {
                let before = pending.clone();
                for (si, (_, s)) in sections.iter().enumerate() {
                    if si > 0 {
                        pending.clone_from(&before);
                    }
                    flatten(s, compiled, out, pending);
                }
            }
            _ => {}
        }
    }
}

/// An activation bar, by message index: it is beside messages `start..=end` (none when
/// `end < start`: a restored bar in an operand without messages).
#[derive(Debug, Clone)]
struct Interval {
    node: NodeIndex,
    start: usize,
    end: usize,
    /// Opened by a self-call: starts where the loop comes back.
    from_self: bool,
    /// Restored in a further operand: starts on that operand's separator (boundary
    /// `b`, in the order the walk meets separators) and is active before `start` too.
    from: Option<usize>,
    /// Ends on boundary `b`, the separator after the operand it was open in, rather
    /// than at message `end`.
    until: Option<usize>,
    depth: usize,
}

/// The walk over the script that opens and closes activation bars.
struct Bars<'a> {
    msgs: &'a [Msg],
    /// Index of the next message.
    k: usize,
    /// Separators met so far.
    bounds: usize,
    open: Vec<Interval>,
    done: Vec<Interval>,
}

impl Bars<'_> {
    fn walk(&mut self, items: &[SeqItem]) {
        for it in items {
            match it {
                SeqItem::Message { .. } => {
                    let k = self.k;
                    self.k += 1;
                    let m = &self.msgs[k];
                    let is_self = m.src == m.dst;
                    if m.deactivate.unwrap_or(m.is_reply && !is_self) {
                        if let Some(i) = self.open.iter().rposition(|iv| iv.node == m.src) {
                            let mut iv = self.open.remove(i);
                            iv.end = k;
                            self.done.push(iv);
                        }
                    }
                    if m.activate.unwrap_or(m.answered) {
                        let depth = 1 + self.open.iter().filter(|iv| iv.node == m.dst).count();
                        let iv = Interval { node: m.dst, start: k, end: k, from_self: is_self, from: None, until: None, depth };
                        if is_self {
                            // A self-call's nested bar covers the work it returns to: a short bar.
                            self.done.push(iv);
                        } else {
                            self.open.push(iv);
                        }
                    }
                }
                SeqItem::Fragment { sections, .. } => {
                    let before = self.open.clone();
                    for (si, (_, body)) in sections.iter().enumerate() {
                        if si > 0 {
                            let b = self.bounds;
                            self.bounds += 1;
                            for mut iv in self.open.drain(..) {
                                (iv.end, iv.until) = (self.k - 1, Some(b));
                                self.done.push(iv);
                            }
                            self.open = before.iter().map(|iv| Interval { start: self.k, end: self.k, from: Some(b), ..iv.clone() }).collect();
                        }
                        self.walk(body);
                    }
                }
                _ => {}
            }
        }
    }
}

fn activation_intervals(items: &[SeqItem], msgs: &[Msg]) -> Vec<Interval> {
    let mut bars = Bars { msgs, k: 0, bounds: 0, open: Vec::new(), done: Vec::new() };
    bars.walk(items);
    let Bars { open, mut done, .. } = bars;
    // Still open at the end: close at that participant's last message (a restored bar
    // with none after its separator is dropped).
    for mut iv in open {
        match msgs.iter().rposition(|m| m.src == iv.node || m.dst == iv.node).filter(|&e| e >= iv.start) {
            Some(e) => iv.end = e,
            None if iv.from.is_some() => continue,
            None => {}
        }
        done.push(iv);
    }
    done.sort_by_key(|iv| (iv.start, iv.node.index(), iv.depth));
    done
}

/// Where a label `need` wide sits on the arrow from `from_x` to `to_x`, given the x
/// ranges of the uprights beside it: lifelines and bars, and group borders (`soft`).
/// `None` keeps it in the middle: nothing is in the way there. Otherwise it is centred
/// in the stretch between uprights, each `clear` short of its ends, that it fits and
/// that lies nearest the middle (a tie goes to the sender's side): labels stay near
/// where a reader looks for them, and consecutive messages don't zig-zag between their
/// ends. When it fits none, group borders may run under it (a dashed box edge reads
/// through a label; a lifeline or bar cut by its backdrop does not) and the stretches
/// between lifelines and bars are tried the same way; `None` again when it fits none
/// of those (the spacing solver made the whole arrow wide enough for it, so the middle
/// is the least bad).
fn label_stretch(from_x: f64, to_x: f64, need: f64, clear: f64, uprights: &[(f64, f64, bool)]) -> Option<f64> {
    let (lo, hi) = (from_x.min(to_x), from_x.max(to_x));
    let mid = (lo + hi) / 2.0;
    for with_soft in [true, false] {
        let mut cuts: Vec<(f64, f64)> = uprights.iter().filter(|u| u.1 > lo && u.0 < hi && (with_soft || !u.2)).map(|u| (u.0, u.1)).collect();
        if cuts.iter().all(|&(a, b)| b + clear <= mid - need / 2.0 || a - clear >= mid + need / 2.0) {
            return None;
        }
        cuts.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut stretches = Vec::new();
        let mut x = lo;
        for (a, b) in cuts {
            stretches.push((x, a));
            x = x.max(b);
        }
        stretches.push((x, hi));
        if from_x > to_x {
            stretches.reverse();
        }
        // `min_by` keeps the first of equals: a tie goes to the sender's side.
        let fits = stretches.into_iter().filter(|&(a, b)| b - a - 2.0 * clear >= need);
        if let Some((a, b)) = fits.min_by(|p, q| ((p.0 + p.1) / 2.0 - mid).abs().total_cmp(&((q.0 + q.1) / 2.0 - mid).abs())) {
            return Some((a + b) / 2.0);
        }
    }
    None
}

/// `x` moved off the first of `edges` it is nearer than `clear` to: to `clear` inside or
/// outside that edge, whichever is nearer `x` (a tie goes nearer `toward`), among the
/// places `ok` takes that are clear of every edge. `x` itself when it is clear already,
/// or when no such place is.
fn clear_of(x: f64, toward: f64, edges: &[f64], clear: f64, ok: impl Fn(f64) -> bool) -> f64 {
    // Rounding slack: a side put exactly `clear` from an edge is clear of it.
    const EPS: f64 = 1e-6;
    let Some(&e) = edges.iter().find(|&&e| (x - e).abs() < clear - EPS) else { return x };
    [e - clear, e + clear]
        .into_iter()
        .filter(|&c| ok(c) && edges.iter().all(|&g| (c - g).abs() >= clear - EPS))
        .min_by(|p, q| (p - x).abs().total_cmp(&(q - x).abs()).then((p - toward).abs().total_cmp(&(q - toward).abs())))
        .unwrap_or(x)
}

pub fn compute_sequence_layout(compiled: &CompiledGraph, config: &LayoutConfig) -> Result<LayoutResult> {
    let t = &config.tokens;
    let m = Metrics::new(t);
    if compiled.graph.node_count() == 0 {
        return Ok(LayoutResult { positions: HashMap::new(), ..Default::default() });
    }

    // --- Participants, a group's members together --------------------------------
    let mut group_of: HashMap<NodeIndex, usize> = HashMap::new();
    for (gi, g) in compiled.groups.iter().enumerate() {
        for id in &g.nodes {
            if let Some(&n) = compiled.node_map.get(id) {
                group_of.entry(n).or_insert(gi);
            }
        }
    }
    let mut order: Vec<NodeIndex> = Vec::new();
    let mut seen: HashSet<NodeIndex> = HashSet::new();
    for n in compiled.graph.node_indices() {
        if seen.contains(&n) {
            continue;
        }
        match group_of.get(&n) {
            Some(&g) => {
                for mbr in compiled.graph.node_indices().filter(|x| group_of.get(x) == Some(&g)) {
                    if seen.insert(mbr) {
                        order.push(mbr);
                    }
                }
            }
            None => {
                seen.insert(n);
                order.push(n);
            }
        }
    }
    let k = order.len();
    let pos_of: HashMap<NodeIndex, usize> = order.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let mut sizes: Vec<(f64, f64)> = order.iter().map(|&n| participant_size(compiled, n, t)).collect();
    // One height for every participant's box (head, created or foot), so they read as one
    // row; an actor's figure keeps its own.
    let header_h = sizes.iter().map(|s| s.1).fold(0.0, f64::max);
    for (&n, s) in order.iter().zip(&mut sizes) {
        if !is_actor(compiled, n) {
            s.1 = header_h;
        }
    }

    let mut msgs = Vec::new();
    flatten(&compiled.sequence, compiled, &mut msgs, &mut Vec::new());
    let intervals = activation_intervals(&compiled.sequence, &msgs);

    // --- Horizontal: minimum lifeline distances ----------------------------------
    let group_pad = t.px(1.5);
    // A group border runs between participants `i` and `i + 1`.
    let boundary = |i: usize| {
        group_of.get(&order[i]) != group_of.get(&order[i + 1]) && (group_of.contains_key(&order[i]) || group_of.contains_key(&order[i + 1]))
    };
    let mut gaps: Vec<f64> = (0..k.saturating_sub(1))
        .map(|i| (sizes[i].0 + sizes[i + 1].0) / 2.0 + t.seq_participant_gap + if boundary(i) { 2.0 * group_pad } else { 0.0 })
        .collect();
    let mut cons: Vec<(usize, usize, f64)> = Vec::new();
    let loop_w = t.px(3.5);
    // A requirement `d` beside participant `i` on one side: a gap to its neighbour, or
    // room at the diagram's edge (handled by the final shift).
    let mut side = |cons: &mut Vec<(usize, usize, f64)>, i: usize, right: bool, d: f64| {
        if right && i + 1 < k {
            cons.push((i, i + 1, d));
        } else if !right && i > 0 {
            cons.push((i - 1, i, d));
        }
    };
    for msg in &msgs {
        let (a, b) = (pos_of[&msg.src], pos_of[&msg.dst]);
        let tw = label_text_w(&message_label_lines(compiled, msg.edge), t);
        let lw = tw + t.px(1.0);
        if a == b {
            side(&mut cons, a, true, loop_w + m.bar_w + lw + t.px(2.0));
            // Past a group border the label is spaced like a head: its own group's box
            // grows round it (below), and the next column keeps its usual distance from that.
            if a + 1 < k && boundary(a) {
                let reach = m.bar_w + loop_w + t.px(0.75) + tw;
                cons.push((a, a + 1, reach + 2.0 * group_pad + t.seq_participant_gap + sizes[a + 1].0 / 2.0));
            }
        } else {
            let extra = if msg.create { sizes[b].0 / 2.0 } else { 0.0 };
            cons.push((a.min(b), a.max(b), lw + t.px(3.0) + 2.0 * m.bar_w + extra));
        }
    }
    type Cons = Vec<(usize, usize, f64)>;
    #[allow(clippy::too_many_arguments)]
    fn walk_cons(
        items: &[SeqItem],
        pos_of: &HashMap<NodeIndex, usize>,
        compiled: &CompiledGraph,
        t: &DesignTokens,
        m: &Metrics,
        cons: &mut Cons,
        side: &mut dyn FnMut(&mut Cons, usize, bool, f64),
        involved: &mut Vec<usize>,
    ) {
        for it in items {
            match it {
                SeqItem::Message { edge, .. } => {
                    let (s, d) = compiled.graph.edge_endpoints(*edge).expect("message edge");
                    involved.extend([pos_of[&s], pos_of[&d]]);
                }
                SeqItem::Note { text, placement, over, kind } => {
                    let (_, nw, _) = note_box(text, kind, t, m);
                    let idx: Vec<usize> = over.iter().map(|n| pos_of[n]).collect();
                    let (a, b) = (*idx.iter().min().unwrap_or(&0), *idx.iter().max().unwrap_or(&0));
                    involved.extend([a, b]);
                    match placement {
                        NotePlacement::Over if a < b => cons.push((a, b, nw - 2.0 * t.px(2.0))),
                        NotePlacement::Over => {
                            side(cons, a, true, nw / 2.0 + t.px(1.0));
                            side(cons, a, false, nw / 2.0 + t.px(1.0));
                        }
                        NotePlacement::RightOf => side(cons, a, true, nw + m.bar_w + t.px(2.0)),
                        NotePlacement::LeftOf => side(cons, a, false, nw + m.bar_w + t.px(2.0)),
                    }
                }
                SeqItem::Fragment { kind, sections } => {
                    let mut inner = Vec::new();
                    for (_, s) in sections {
                        walk_cons(s, pos_of, compiled, t, m, cons, side, &mut inner);
                    }
                    let need = fragment_header_w(kind, sections, t);
                    if let (Some(&a), Some(&b)) = (inner.iter().min(), inner.iter().max()) {
                        if a < b {
                            cons.push((a, b, need - 2.0 * t.px(1.5)));
                        }
                    }
                    involved.extend(inner);
                }
                SeqItem::Divider(_) => {}
            }
        }
    }
    let mut involved = Vec::new();
    walk_cons(&compiled.sequence, &pos_of, compiled, t, &m, &mut cons, &mut side, &mut involved);
    cons.sort_by(|x, y| (x.1 - x.0).cmp(&(y.1 - y.0)).then(x.0.cmp(&y.0)));
    for &(a, b, d) in &cons {
        let have: f64 = gaps[a..b].iter().sum();
        if d > have {
            let add = (d - have) / (b - a) as f64;
            for g in &mut gaps[a..b] {
                *g += add;
            }
        }
    }
    let mut px_of = vec![0.0_f64; k];
    for i in 1..k {
        px_of[i] = px_of[i - 1] + gaps[i - 1];
    }
    let lx = |n: NodeIndex| px_of[pos_of[&n]];

    // --- Vertical --------------------------------------------------------------------
    let title_h = if compiled.title.is_some() { t.title_band_for(compiled.description.is_some()) } else { 0.0 };
    let group_band = if group_of.is_empty() { 0.0 } else { t.px(1.5) + t.line_height(t.group_title_font_size) + t.px(1.0) };
    let top = config.margin_y + title_h + group_band;
    let created: HashSet<NodeIndex> = msgs.iter().filter(|mm| mm.create).map(|mm| mm.dst).collect();

    let mut positions: HashMap<NodeIndex, NodeLayout> = HashMap::new();
    let mut lifeline_y0: HashMap<NodeIndex, f64> = HashMap::new();
    for (i, &n) in order.iter().enumerate() {
        if !created.contains(&n) {
            let (w, h) = sizes[i];
            // Every head stands on the line the lifelines start from: an actor's name too.
            positions.insert(n, NodeLayout { x: px_of[i] - w / 2.0, y: top + header_h - h, width: w, height: h });
            lifeline_y0.insert(n, top + header_h);
        }
    }

    // Activation bar geometry (x is known now; y comes from the walk).
    let bar_left = |iv: &Interval| lx(iv.node) - m.bar_w / 2.0 + (iv.depth - 1) as f64 * m.bar_w / 2.0;
    // Where a message at index `k` meets participant `n`, facing `toward`.
    let attach = |n: NodeIndex, k: usize, toward: f64, receiving: bool| -> f64 {
        let x = lx(n);
        let active = intervals
            .iter()
            .filter(|iv| iv.node == n && iv.end >= k && if receiving { iv.start <= k } else { iv.start < k || (iv.start == k && (iv.from_self || iv.from.is_some())) })
            .max_by_key(|iv| iv.depth);
        match active {
            Some(iv) => {
                let l = bar_left(iv);
                if toward > x { l + m.bar_w } else { l }
            }
            None => x,
        }
    };

    // Each group box's sides (its height waits for the walk): round its members' heads,
    // and their self-call loops and labels.
    let group_xs: Vec<(usize, f64, f64)> = (0..compiled.groups.len())
        .filter_map(|gi| {
            let members: Vec<usize> = (0..k).filter(|&i| group_of.get(&order[i]) == Some(&gi)).collect();
            if members.is_empty() {
                return None;
            }
            let x0 = members.iter().map(|&i| px_of[i] - sizes[i].0 / 2.0).fold(f64::MAX, f64::min) - group_pad;
            let loops = msgs.iter().enumerate().filter(|(_, mm)| mm.src == mm.dst && group_of.get(&mm.src) == Some(&gi)).map(|(j, mm)| {
                let xs = lx(mm.src);
                attach(mm.src, j, xs + 1.0, false).max(attach(mm.dst, j, xs + 1.0, true)) + loop_w + t.px(0.75) + label_text_w(&message_label_lines(compiled, mm.edge), t)
            });
            let x1 = members.iter().map(|&i| px_of[i] + sizes[i].0 / 2.0).chain(loops).fold(f64::MIN, f64::max) + group_pad;
            Some((gi, x0, x1))
        })
        .collect();
    let group_edges: Vec<f64> = group_xs.iter().flat_map(|&(_, x0, x1)| [x0, x1]).collect();

    struct Walk {
        cursor: f64,
        k: usize,
        ys: Vec<f64>,
        loop_hs: Vec<f64>,
        messages: Vec<SequenceMessageLayout>,
        notes: Vec<SeqNote>,
        fragments: Vec<SeqFragment>,
        dividers: Vec<SeqDivider>,
        /// `(participant, y, resume)` of each destroy: `resume` is where its lifeline
        /// starts again (the end of the conditional operand it sits in), `None` for good.
        kills: Vec<(NodeIndex, f64, Option<f64>)>,
        /// Per conditional operand being walked (innermost last), where it starts and its kills.
        open: Vec<(f64, Vec<usize>)>,
        /// y of each operand separator, in the order met (`Interval::from` / `until`).
        bounds: Vec<f64>,
    }
    let mut st = Walk {
        cursor: top + header_h + t.px(3.0),
        k: 0,
        ys: vec![0.0; msgs.len()],
        loop_hs: vec![0.0; msgs.len()],
        messages: Vec::new(),
        notes: Vec::new(),
        fragments: Vec::new(),
        dividers: Vec::new(),
        kills: Vec::new(),
        open: Vec::new(),
        bounds: Vec::new(),
    };
    // A bar's y range as far as the walk has come: `None` before its start, open to the
    // end while its end is still ahead.
    let bar_span = |iv: &Interval, st: &Walk, lifeline_y0: &HashMap<NodeIndex, f64>| -> Option<(f64, f64)> {
        let y0 = match iv.from {
            Some(b) => *st.bounds.get(b)?,
            None if iv.start >= st.k => return None,
            // A participant created by the opening message starts its bar under its box.
            None if msgs[iv.start].create && msgs[iv.start].dst == iv.node => lifeline_y0.get(&iv.node).copied().unwrap_or(st.ys[iv.start]),
            None => st.ys[iv.start] + if iv.from_self { st.loop_hs[iv.start] } else { 0.0 },
        };
        let y1 = match iv.until {
            Some(b) => st.bounds.get(b).copied().unwrap_or(f64::INFINITY),
            // A restored bar may end at its operand's first message.
            None if iv.end > iv.start || iv.from.is_some() => {
                if iv.end < st.k { st.ys[iv.end] + st.loop_hs[iv.end] } else { f64::INFINITY }
            }
            None => y0 + t.px(2.0),
        };
        Some((y0, y1.max(y0 + t.px(1.0))))
    };
    // The x ranges of the bars open somewhere in `ya..yb`.
    type BarsIn<'a> = dyn Fn(&Walk, &HashMap<NodeIndex, f64>, f64, f64) -> Vec<(f64, f64)> + 'a;
    let bars_in = |st: &Walk, lifeline_y0: &HashMap<NodeIndex, f64>, ya: f64, yb: f64| -> Vec<(f64, f64)> {
        intervals
            .iter()
            .filter(|iv| bar_span(iv, st, lifeline_y0).is_some_and(|(y0, y1)| y0 < yb && y1 > ya))
            .map(|iv| (bar_left(iv), bar_left(iv) + m.bar_w))
            .collect()
    };

    #[allow(clippy::too_many_arguments)]
    fn walk(
        items: &[SeqItem],
        depth: usize,
        st: &mut Walk,
        msgs: &[Msg],
        compiled: &CompiledGraph,
        t: &DesignTokens,
        m: &Metrics,
        order: &[NodeIndex],
        sizes: &[(f64, f64)],
        pos_of: &HashMap<NodeIndex, usize>,
        px_of: &[f64],
        attach: &dyn Fn(NodeIndex, usize, f64, bool) -> f64,
        bars_in: &BarsIn,
        group_edges: &[f64],
        positions: &mut HashMap<NodeIndex, NodeLayout>,
        lifeline_y0: &mut HashMap<NodeIndex, f64>,
    ) -> Option<(f64, f64)> {
        let mut ext: Option<(f64, f64)> = None;
        let grow = |ext: &mut Option<(f64, f64)>, a: f64, b: f64| {
            *ext = Some(match *ext {
                Some((x0, x1)) => (x0.min(a), x1.max(b)),
                None => (a, b),
            });
        };
        for it in items {
            match it {
                SeqItem::Message { .. } => {
                    let k = st.k;
                    st.k += 1;
                    let msg = &msgs[k];
                    let lines = message_label_lines(compiled, msg.edge);
                    let label_h = lines.len() as f64 * m.lbl_lh;
                    let label_w = label_text_w(&lines, t);
                    let (xs, xd) = (px_of[pos_of[&msg.src]], px_of[pos_of[&msg.dst]]);
                    if msg.src == msg.dst {
                        let loop_w = t.px(3.5);
                        let loop_h = t.px(3.0).max(label_h + t.px(1.0));
                        let y = st.cursor + t.px(0.75);
                        let from_x = attach(msg.src, k, xs + 1.0, false);
                        let to_x = attach(msg.dst, k, xs + 1.0, true);
                        st.ys[k] = y;
                        st.loop_hs[k] = loop_h;
                        st.cursor = y + loop_h + t.seq_message_gap;
                        grow(&mut ext, xs - m.bar_w, from_x.max(to_x) + loop_w + t.px(0.75) + label_w);
                        st.messages.push(SequenceMessageLayout {
                            edge_idx: msg.edge,
                            from_node: msg.src,
                            to_node: msg.dst,
                            y,
                            from_x,
                            to_x,
                            is_self_call: true,
                            is_reply: msg.is_reply,
                            label_x: 0.0,
                            loop_w,
                            loop_h,
                        });
                        continue;
                    }
                    let y;
                    let to_x;
                    if msg.create {
                        let i = pos_of[&msg.dst];
                        let (w, h) = sizes[i];
                        y = st.cursor + (label_h + t.px(0.75)).max(h / 2.0 + t.px(0.5));
                        positions.insert(order[i], NodeLayout { x: xd - w / 2.0, y: y - h / 2.0, width: w, height: h });
                        lifeline_y0.insert(order[i], y + h / 2.0);
                        to_x = if xs < xd { xd - w / 2.0 } else { xd + w / 2.0 };
                        st.cursor = y + h / 2.0 + t.seq_message_gap;
                    } else {
                        y = st.cursor + label_h + t.px(0.75);
                        to_x = attach(msg.dst, k, xs, true);
                        st.cursor = y + t.seq_message_gap;
                    }
                    let from_x = attach(msg.src, k, xd, false);
                    if msg.destroy {
                        // One created in the operand is gone after it whether it ran or not.
                        if let Some((start, frame)) = st.open.last_mut()
                            && lifeline_y0.get(&msg.dst).is_none_or(|y0| y0 < start)
                        {
                            frame.push(st.kills.len());
                        }
                        st.kills.push((msg.dst, y, None));
                    }
                    st.ys[k] = y;
                    grow(&mut ext, from_x.min(to_x), from_x.max(to_x));
                    st.messages.push(SequenceMessageLayout {
                        edge_idx: msg.edge,
                        from_node: msg.src,
                        to_node: msg.dst,
                        y,
                        from_x,
                        to_x,
                        is_self_call: false,
                        is_reply: msg.is_reply,
                        label_x: 0.0,
                        loop_w: 0.0,
                        loop_h: 0.0,
                    });
                }
                SeqItem::Note { text, placement, over, kind } => {
                    let (lines, nw, nh) = note_box(text, kind, t, m);
                    let xs: Vec<f64> = over.iter().map(|n| px_of[pos_of[n]]).collect();
                    let (a, b) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
                    let (x0, x1) = match placement {
                        NotePlacement::Over => {
                            let (mut x0, mut x1) = if b > a { (a - t.px(2.0), b + t.px(2.0)) } else { (a - nw / 2.0, a + nw / 2.0) };
                            if x1 - x0 < nw {
                                let c = (x0 + x1) / 2.0;
                                (x0, x1) = (c - nw / 2.0, c + nw / 2.0);
                            }
                            (x0, x1)
                        }
                        NotePlacement::RightOf => (a + m.bar_w + t.px(1.0), a + m.bar_w + t.px(1.0) + nw),
                        NotePlacement::LeftOf => (a - m.bar_w - t.px(1.0) - nw, a - m.bar_w - t.px(1.0)),
                    };
                    let y = st.cursor + t.px(0.5);
                    st.cursor = y + nh + t.seq_message_gap;
                    grow(&mut ext, x0, x1);
                    let after = msgs.get(st.k.saturating_sub(1)).map(|msg| msg.edge);
                    st.notes.push(SeqNote { lines, kind: kind.clone(), over: over.clone(), after, x: x0, y, w: x1 - x0, h: nh });
                }
                SeqItem::Fragment { kind, sections } => {
                    let slot = st.fragments.len();
                    let tab_h = m.lbl_lh + t.px(1.0);
                    let top = st.cursor + t.px(0.5);
                    st.fragments.push(SeqFragment { kind: kind.clone(), label: sections[0].0.clone(), label_x: 0.0, x: 0.0, y: top, w: 0.0, h: 0.0, tab_h, separators: Vec::new(), depth });
                    st.cursor = top + tab_h + t.px(1.0);
                    let mut inner: Option<(f64, f64)> = None;
                    let mut seps = Vec::new();
                    // An operand of these may not run, so a participant it destroys may
                    // still be there after it; `par`, `critical` and `region` run theirs.
                    let conditional = matches!(kind.as_str(), "alt" | "opt" | "loop" | "break");
                    // Kills of the operand just walked, resumed where the next one starts.
                    let mut ended: Vec<usize> = Vec::new();
                    for (si, (guard, body)) in sections.iter().enumerate() {
                        if si > 0 {
                            let sy = st.cursor + t.px(0.25);
                            seps.push((sy, guard.clone()));
                            st.bounds.push(sy);
                            st.cursor = sy + m.lbl_lh + t.px(1.0);
                            ended.drain(..).for_each(|i| st.kills[i].2 = Some(sy));
                        }
                        if conditional {
                            st.open.push((st.cursor, Vec::new()));
                        }
                        if let Some((a, b)) = walk(body, depth + 1, st, msgs, compiled, t, m, order, sizes, pos_of, px_of, attach, bars_in, group_edges, positions, lifeline_y0) {
                            grow(&mut inner, a, b);
                        }
                        if conditional {
                            ended = st.open.pop().expect("pushed for this operand").1;
                        }
                    }
                    let bottom = st.cursor - t.seq_message_gap + t.px(1.5);
                    ended.into_iter().for_each(|i| st.kills[i].2 = Some(bottom));
                    st.cursor = bottom + t.seq_message_gap;
                    // The keyword tab sits left of the outermost lifeline's activation
                    // bar, never under it.
                    let pad = m.bar_w / 2.0 + keyword_w(kind, t) + t.px(3.0);
                    let (mut x0, mut x1) = inner.map_or((px_of[0] - sizes[0].0 / 2.0, px_of[px_of.len() - 1] + sizes[sizes.len() - 1].0 / 2.0), |(a, b)| (a - pad, b + pad));
                    let mut need = fragment_header_w(kind, sections, t);
                    if x1 - x0 < need {
                        let c = (x0 + x1) / 2.0;
                        (x0, x1) = (c - need / 2.0, c + need / 2.0);
                    }
                    // A side nearly on a group box's border reads as one line with it: it
                    // moves a group's own padding inside or outside that border, whichever
                    // is nearer, as far as the frame still holds its content and header.
                    // The left side keeps its full padding (the keyword tab); the right
                    // keeps half a bar and the frame margin, or its full padding where a
                    // nested frame reaches it, so nesting gaps stay.
                    let clear = t.px(1.5);
                    if let Some((a, _)) = inner {
                        x0 = clear_of(x0, a, group_edges, clear, |x| x <= a - pad && x1 - x >= need);
                    }
                    // Each guard (on a plate over lifelines) starts past any activation bar
                    // in its row (a separator's row is as tall as the tab), and the header
                    // grows to hold it where it lands.
                    let mut place = |g: &str, x: f64, y: f64| {
                        let w = guard_w(g, t);
                        let gx = guard_x(x, w, &bars_in(st, lifeline_y0, y, y + tab_h), t.px(0.25));
                        need = need.max(gx - x0 + w + t.px(1.5));
                        gx
                    };
                    let label_x = sections[0].0.as_deref().map_or(0.0, |g| place(g, x0 + keyword_w(kind, t) + t.px(3.0), top));
                    let seps: Vec<_> = seps
                        .into_iter()
                        .map(|(sy, g)| {
                            let x = g.as_deref().map_or(0.0, |g| place(g, x0 + t.px(1.0), sy));
                            (sy, g, x)
                        })
                        .collect();
                    x1 = x1.max(x0 + need);
                    if let Some((_, b)) = inner {
                        let nested_right = st.fragments[slot + 1..].iter().any(|f| f.depth == depth + 1 && f.x + f.w >= b - 1e-6);
                        let right_pad = if nested_right { pad } else { m.bar_w / 2.0 + t.px(3.0) };
                        x1 = clear_of(x1, b, group_edges, clear, |x| x >= b + right_pad && x - x0 >= need);
                    }
                    let f = &mut st.fragments[slot];
                    (f.label_x, f.x, f.w, f.h, f.separators) = (label_x, x0, x1 - x0, bottom - top, seps);
                    grow(&mut ext, x0, x1);
                }
                SeqItem::Divider(label) => {
                    let y = st.cursor + t.px(0.5);
                    st.cursor = y + m.lbl_lh + t.seq_message_gap;
                    st.dividers.push(SeqDivider { label: label.clone(), y });
                }
            }
        }
        ext
    }
    walk(&compiled.sequence, 0, &mut st, &msgs, compiled, t, &m, &order, &sizes, &pos_of, &px_of, &attach, &bars_in, &group_edges, &mut positions, &mut lifeline_y0);

    let bottom = st.cursor + t.px(1.0);
    let activations: Vec<SeqActivation> = intervals
        .iter()
        .map(|iv| {
            let (y0, y1) = bar_span(iv, &st, &lifeline_y0).expect("the walk has met every message");
            SeqActivation { node: iv.node, x: bar_left(iv), y0, y1, width: m.bar_w }
        })
        .collect();
    // Each participant's lifeline, cut at each destroy and resumed after the operand it
    // sits in, or ended there for good.
    let mut lifelines: Vec<SeqLifeline> = Vec::new();
    for &n in &order {
        let mut y0 = Some(lifeline_y0.get(&n).copied().unwrap_or(top + header_h));
        for &(_, y, resume) in st.kills.iter().filter(|kl| kl.0 == n) {
            // A second destroy while already gone draws nothing.
            let Some(start) = y0.filter(|&s| s <= y) else { continue };
            lifelines.push(SeqLifeline { node: n, x: lx(n), y0: start, y1: y, destroyed: true });
            y0 = resume;
        }
        if let Some(start) = y0 {
            lifelines.push(SeqLifeline { node: n, x: lx(n), y0: start, y1: bottom, destroyed: false });
        }
    }
    // The foot row: each surviving participant's head again, its top where the lifeline ends.
    // By default only past about one laptop screen of lifeline (800 px at the default unit).
    let long_lifeline = t.px(100.0);
    let mut foot: Vec<(NodeIndex, NodeLayout)> = if t.seq_foot_heads.unwrap_or(bottom - (top + header_h) > long_lifeline) {
        let gone: HashSet<NodeIndex> = st.kills.iter().filter(|kl| kl.2.is_none()).map(|kl| kl.0).collect();
        order.iter().filter(|n| !gone.contains(n)).map(|&n| (n, NodeLayout { y: bottom, ..positions[&n].clone() })).collect()
    } else {
        Vec::new()
    };
    let foot_h = foot.iter().map(|(_, nl)| nl.height).fold(0.0, f64::max);
    // A group box closes under the foot row as far from it as its sides are from the heads.
    let group_bottom = if foot.is_empty() { bottom + t.px(1.0) } else { bottom + foot_h + group_pad };
    let y = top - group_band;
    let mut groups: Vec<SeqGroupBox> = group_xs.iter().map(|&(gi, x0, x1)| SeqGroupBox { group: gi, x: x0, y, w: x1 - x0, h: group_bottom - y }).collect();

    // --- Message labels: in a clear stretch of the arrow ----------------------------
    // What a label should not sit on: lifelines and bars, and group box borders (soft),
    // each as its x range over its y range.
    // Room between a label's backdrop and an upright: as much as the backdrop pads a side.
    let label_clear = t.px(0.25);
    let mut uprights: Vec<(f64, f64, f64, f64, bool)> = lifelines.iter().map(|l| (l.x, l.x, l.y0, l.y1, false)).collect();
    uprights.extend(activations.iter().map(|a| (a.x, a.x + a.width, a.y0, a.y1, false)));
    uprights.extend(groups.iter().flat_map(|g| [(g.x, g.x, g.y, g.y + g.h, true), (g.x + g.w, g.x + g.w, g.y, g.y + g.h, true)]));
    let label_at: Vec<Option<f64>> = st
        .messages
        .iter()
        .map(|msg| {
            let lines = message_label_lines(compiled, msg.edge_idx);
            if msg.is_self_call || lines.is_empty() {
                return None;
            }
            let bottom = msg.y - t.px(0.5);
            let top = bottom - lines.len() as f64 * m.lbl_lh;
            let near: Vec<(f64, f64, bool)> = uprights.iter().filter(|u| u.2 < bottom && u.3 > top).map(|u| (u.0, u.1, u.4)).collect();
            label_stretch(msg.from_x, msg.to_x, label_text_w(&lines, t) + MESSAGE_LABEL_PAD, label_clear, &near)
        })
        .collect();

    // --- Shift everything so the content starts at the margin ------------------------
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut see = |a: f64, b: f64| {
        min_x = min_x.min(a);
        max_x = max_x.max(b);
    };
    positions.values().for_each(|nl| see(nl.x, nl.x + nl.width));
    groups.iter().for_each(|g| see(g.x, g.x + g.w));
    st.notes.iter().for_each(|n| see(n.x, n.x + n.w));
    st.fragments.iter().for_each(|f| see(f.x, f.x + f.w));
    for (msg, at) in st.messages.iter().zip(&label_at) {
        let lw = label_text_w(&message_label_lines(compiled, msg.edge_idx), t);
        if msg.is_self_call {
            see(msg.from_x, msg.from_x.max(msg.to_x) + msg.loop_w + t.px(0.75) + lw);
        } else {
            let c = at.unwrap_or((msg.from_x + msg.to_x) / 2.0);
            see(msg.from_x.min(msg.to_x).min(c - lw / 2.0), msg.from_x.max(msg.to_x).max(c + lw / 2.0));
        }
    }
    let dx = config.margin_x - min_x;
    for nl in positions.values_mut() {
        nl.x += dx;
    }
    for g in &mut groups {
        g.x += dx;
    }
    for (_, nl) in &mut foot {
        nl.x += dx;
    }
    for n in &mut st.notes {
        n.x += dx;
    }
    for f in &mut st.fragments {
        f.x += dx;
        f.label_x += dx;
        f.separators.iter_mut().for_each(|s| s.2 += dx);
    }
    for (msg, at) in st.messages.iter_mut().zip(&label_at) {
        msg.from_x += dx;
        msg.to_x += dx;
        msg.label_x = at.map_or((msg.from_x + msg.to_x) / 2.0, |x| x + dx);
    }
    let mut activations = activations;
    for a in &mut activations {
        a.x += dx;
    }
    for l in &mut lifelines {
        l.x += dx;
    }
    let lifeline_x = lifelines.iter().map(|l| (l.node, l.x)).collect();

    Ok(LayoutResult {
        positions,
        sequence_info: Some(SequenceLayoutInfo {
            lifeline_x,
            lifeline_top_y: top + header_h,
            lifeline_bottom_y: bottom,
            lifelines,
            messages: st.messages,
            activations,
            notes: st.notes,
            fragments: st.fragments,
            dividers: st.dividers,
            groups,
            foot,
            min_x: min_x + dx,
            max_x: max_x + dx,
        }),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_graph::build_graph;
    use rdg_schema::DiagramPayload;

    fn layout(yaml: &str) -> (CompiledGraph, LayoutResult) {
        layout_foot(yaml, None)
    }

    /// As [`layout`], with the theme's `sequence.foot_heads` set to `foot`.
    fn layout_foot(yaml: &str, foot: Option<bool>) -> (CompiledGraph, LayoutResult) {
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        let mut config = LayoutConfig::default();
        config.tokens.seq_foot_heads = foot;
        let layout = compute_sequence_layout(&compiled, &config).unwrap();
        (compiled, layout)
    }

    #[test]
    fn calls_with_replies_activate_and_arrows_meet_the_bar() {
        let (c, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: q, label: Q}\n\
             sequence:\n  - {from: a, to: b, label: call}\n  - {from: b, to: q, label: fire, style: async}\n  - {from: b, to: a, label: done, style: reply}\n",
        );
        let s = l.sequence_info.unwrap();
        // Only the call that gets a reply opens a bar (the async one doesn't).
        assert_eq!(s.activations.len(), 1, "{:?}", s.activations);
        let bar = &s.activations[0];
        assert_eq!(bar.node, c.node_map["b"]);
        assert!((bar.y0 - s.messages[0].y).abs() < 1e-6 && (bar.y1 - s.messages[2].y).abs() < 1e-6);
        // The call ends on the bar's left edge, not the lifeline.
        assert!((s.messages[0].to_x - bar.x).abs() < 1e-6);
    }

    #[test]
    fn fragments_notes_and_created_participants() {
        let (c, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n\
             sequence:\n  - {note: \"a long note that has to wrap onto more than one line\", over: [a, b]}\n  - alt: ok\n    steps:\n      - {from: a, to: b, label: make, create: true}\n    else:\n      label: fail\n      steps:\n        - {from: a, to: a, label: retry}\n",
        );
        let s = l.sequence_info.unwrap();
        assert_eq!(s.notes.len(), 1);
        assert!(s.notes[0].lines.len() > 1);
        assert_eq!(s.fragments.len(), 1);
        let f = &s.fragments[0];
        assert_eq!(f.separators.len(), 1);
        // Everything inside the fragment is inside its frame.
        for m in &s.messages {
            assert!(m.y > f.y && m.y < f.y + f.h);
            assert!(m.from_x.min(m.to_x) > f.x && m.from_x.max(m.to_x) < f.x + f.w);
        }
        // `b` is created by the message: its box is down at that message, not in the top row.
        let b = &l.positions[&c.node_map["b"]];
        let a = &l.positions[&c.node_map["a"]];
        assert!(b.y > a.y + a.height);
        assert!((b.y + b.height / 2.0 - s.messages[0].y).abs() < 1e-6);
    }

    #[test]
    fn a_notes_text_keeps_its_left_padding_from_the_fold() {
        let (_, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: c, label: C}\n\
             sequence:\n  - {from: a, to: b, label: call}\n  - {note: deduplicated for 5 min, over: b, kind: info}\n  - {note: \"held back until every one of the earlier retries is done\", over: [a, b]}\n  - {note: backoff doubles each time, right_of: b}\n  - {note: kept in the outbox, left_of: b}\n",
        );
        let s = l.sequence_info.unwrap();
        let t = DesignTokens::default();
        assert_eq!(s.notes.len(), 4);
        for n in &s.notes {
            let text_end = n.x + t.px(1.0) + t.widest(&n.lines, t.detail_font_size, false);
            let gap = n.x + n.w - n.fold() - text_end;
            assert!(gap >= t.px(1.0) - 1e-6, "{:?}: {gap} px from the fold", n.lines);
        }
        // The wider notes beside `b` still stop short of the lifelines either side.
        let x = |i: usize| s.lifelines[i].x;
        for n in &s.notes[2..] {
            assert!(n.x > x(0) && n.x + n.w < x(2), "{:?}", n.lines);
        }
    }

    #[test]
    fn a_reply_answers_one_call() {
        // Two calls from a to b and one reply: the reply answers the later call, so only
        // that one opens a bar (the earlier one used to open a bar the reply also closed).
        let (c, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n\
             sequence:\n  - {from: a, to: b, label: create, create: true}\n  - {from: a, to: b, label: poll}\n  - {from: b, to: a, label: ready, style: reply}\n",
        );
        let s = l.sequence_info.unwrap();
        assert_eq!(s.activations.len(), 1, "{:?}", s.activations);
        let bar = &s.activations[0];
        assert_eq!(bar.node, c.node_map["b"]);
        assert!((bar.y0 - s.messages[1].y).abs() < 1e-6 && (bar.y1 - s.messages[2].y).abs() < 1e-6, "{bar:?}");
    }

    #[test]
    fn each_alt_operand_starts_from_the_bars_open_before_it() {
        // b is mid-call when the alt starts and answers in both operands: its bar ends at
        // the first operand's reply and is drawn again from the separator to the second's.
        let (c, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n\
             sequence:\n  - {from: a, to: b, label: ask}\n  - alt: ok\n    steps:\n      - {from: b, to: a, label: yes, style: reply}\n    else:\n      label: busy\n      steps:\n        - {from: b, to: a, label: no, style: reply}\n",
        );
        let s = l.sequence_info.unwrap();
        let sep = s.fragments[0].separators[0].0;
        assert_eq!(s.activations.len(), 2, "{:?}", s.activations);
        let (first, second) = (&s.activations[0], &s.activations[1]);
        assert!(first.node == c.node_map["b"] && second.node == first.node && second.x == first.x);
        assert!((first.y0 - s.messages[0].y).abs() < 1e-6 && (first.y1 - s.messages[1].y).abs() < 1e-6, "{first:?}");
        assert!((second.y0 - sep).abs() < 1e-6 && (second.y1 - s.messages[2].y).abs() < 1e-6, "{second:?}");
        // The second operand's reply leaves from the restored bar, not the lifeline.
        assert!((s.messages[2].from_x - second.x).abs() < 1e-6);
    }

    #[test]
    fn a_call_in_one_operand_does_not_reach_into_the_next() {
        // In the first operand a calls c (with an explicit bar) and d; the replies come in
        // the second operand, which starts from before both calls: neither answers them, c's
        // bar stops at the separator and d gets none.
        let (c, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: c, label: C}\n  - {id: d, label: D}\n\
             sequence:\n  - alt: one\n    steps:\n      - {from: a, to: c, label: ask, activate: true}\n      - {from: a, to: d, label: poke}\n    else:\n      label: two\n      steps:\n        - {from: c, to: a, label: late, style: reply}\n        - {from: d, to: a, label: later, style: reply}\n",
        );
        let s = l.sequence_info.unwrap();
        let sep = s.fragments[0].separators[0].0;
        assert_eq!(s.activations.len(), 1, "{:?}", s.activations);
        let bar = &s.activations[0];
        assert_eq!(bar.node, c.node_map["c"]);
        assert!((bar.y0 - s.messages[0].y).abs() < 1e-6 && (bar.y1 - sep).abs() < 1e-6, "{bar:?}");
    }

    #[test]
    fn participant_boxes_are_of_one_height_and_their_lifelines_start_on_one_line() {
        let yaml =
            "participants:\n  - {id: u, label: User, type: actor}\n  - {id: a, label: Gateway}\n  - {id: b, label: Web App, technology: TypeScript, icon: typescript}\n  - {id: d, label: Orders, type: database}\n  - {id: n, label: Job}\n\
             sequence:\n  - {from: u, to: a, label: open}\n  - {from: a, to: b, label: get}\n  - {from: b, to: d, label: read}\n  - {from: b, to: n, label: new, create: true}\n";
        let mut c = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        // The theme names the shapes before layout.
        let user = c.node_map["u"];
        c.graph[user].shape = Some("actor".into());
        let mut config = LayoutConfig::default();
        config.tokens.seq_foot_heads = Some(true);
        let l = compute_sequence_layout(&c, &config).unwrap();
        let s = l.sequence_info.unwrap();
        let head = |id: &str| &l.positions[&c.node_map[id]];
        let foot = |id: &str| &s.foot.iter().find(|(n, _)| *n == c.node_map[id]).unwrap().1;
        let start = |id: &str| s.lifelines.iter().find(|l| l.node == c.node_map[id]).unwrap().y0;
        let row = head("b");
        for id in ["a", "b", "d"] {
            assert!(head(id).y == row.y && head(id).height == row.height, "{id}: {:?}, the row {row:?}", head(id));
        }
        for id in ["u", "a", "b", "d"] {
            assert_eq!(start(id), row.y + row.height, "{id}'s lifeline starts under the row");
        }
        for id in ["a", "b", "d", "n"] {
            assert!(foot(id).y == s.lifeline_bottom_y && foot(id).height == row.height, "{id}'s foot: {:?}", foot(id));
        }
        // Created mid-diagram: lower, but of the family's height, its arrow at its middle.
        let made = s.messages.last().unwrap();
        assert!(head("n").height == row.height && (head("n").y + row.height / 2.0 - made.y).abs() < 1e-9, "{:?}", head("n"));
        // The figure keeps its own height and stands on the common line.
        let u = head("u");
        assert!(u.height < row.height && (u.y + u.height - start("u")).abs() < 1e-9, "{u:?}");
    }

    #[test]
    fn heads_repeat_in_one_row_at_the_lifelines_feet() {
        // b is created and destroyed: its lifeline ends in an ✕ and it gets no foot. The
        // others (an actor among them) get one each, top-aligned where their lifelines end.
        // The diagram is short, so the theme's switch turns the foot row on.
        let (c, l) = layout_foot(
            "participants:\n  - {id: a, label: A, type: actor}\n  - {id: b, label: B}\n  - {id: d, label: \"Data\\nstore\"}\n\
             groups:\n  - {id: g, label: G, nodes: [b, d]}\n\
             sequence:\n  - {from: a, to: b, label: make, create: true}\n  - {from: b, to: d, label: save}\n  - {from: a, to: b, label: drop, destroy: true}\n",
            Some(true),
        );
        let s = l.sequence_info.unwrap();
        let feet: Vec<NodeIndex> = s.foot.iter().map(|(n, _)| *n).collect();
        assert_eq!(feet, [c.node_map["a"], c.node_map["d"]]);
        let row = s.foot[0].1.y;
        for (n, nl) in &s.foot {
            let line = s.lifelines.iter().find(|l| l.node == *n).unwrap();
            assert!((nl.y - line.y1).abs() < 1e-9 && (nl.y - row).abs() < 1e-9, "{nl:?} {line:?}");
            let head = &l.positions[n];
            assert!(nl.x == head.x && nl.width == head.width && nl.height == head.height);
        }
        let foot_bottom = s.foot.iter().map(|(_, nl)| nl.y + nl.height).fold(f64::MIN, f64::max);
        let g = &s.groups[0];
        assert!(g.y + g.h > foot_bottom, "the group box closes under the foot row: {g:?}, {foot_bottom}");
        // With the theme's switch off, no foot row and the lifelines end as before.
        let mut config = LayoutConfig::default();
        config.tokens.seq_foot_heads = Some(false);
        let off = compute_sequence_layout(&c, &config).unwrap().sequence_info.unwrap();
        assert!(off.foot.is_empty() && off.lifeline_bottom_y == s.lifeline_bottom_y);
    }

    #[test]
    fn a_group_box_holds_its_members_self_call_labels() {
        // b is the group's last member and calls itself with a long label: the box grows
        // round the label, and d keeps the usual distance from the grown border.
        let (c, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: d, label: D}\n\
             groups:\n  - {id: g, label: G, nodes: [a, b]}\n\
             sequence:\n  - {from: a, to: b, label: go}\n  - {from: b, to: b, label: sign the payload with HMAC}\n  - {from: b, to: d, label: send}\n",
        );
        let t = DesignTokens::default();
        let s = l.sequence_info.unwrap();
        let call = &s.messages[1];
        let label_end = call.from_x.max(call.to_x) + call.loop_w + t.px(0.75) + 26.0 * t.char_width(t.edge_label_font_size);
        let g = &s.groups[0];
        assert!(g.x + g.w >= label_end + t.px(1.5) - 1e-9, "{g:?} ends before the label at {label_end}");
        let d = &l.positions[&c.node_map["d"]];
        assert!(d.x - (g.x + g.w) >= t.seq_participant_gap + t.px(1.5) - 1e-9, "{d:?} {g:?}");
    }

    #[test]
    fn a_participant_destroyed_in_one_branch_comes_back_after_it() {
        // The alt's first operand destroys b: its lifeline ends in an ✕ there, comes back
        // at the separator for the else operand, and runs on past the alt to the foot row
        // (forced on: these diagrams are too short for one by default).
        let (c, l) = layout_foot(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n\
             sequence:\n  - alt: done\n    steps:\n      - {from: a, to: b, label: drop, destroy: true}\n    else:\n      label: more\n      steps:\n        - {from: a, to: b, label: work}\n  - {from: a, to: b, label: after}\n",
            Some(true),
        );
        let s = l.sequence_info.unwrap();
        let b = c.node_map["b"];
        let lines: Vec<&SeqLifeline> = s.lifelines.iter().filter(|l| l.node == b).collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].destroyed && (lines[0].y1 - s.messages[0].y).abs() < 1e-9, "{:?}", lines[0]);
        let sep = s.fragments[0].separators[0].0;
        assert!(!lines[1].destroyed && (lines[1].y0 - sep).abs() < 1e-9, "{:?}", lines[1]);
        assert!(lines[1].y0 < s.messages[1].y && lines[1].y1 > s.messages[2].y, "{:?}", lines[1]);
        assert!(s.foot.iter().any(|(n, _)| *n == b), "b survives: it gets a foot head");
        // In a par every operand runs: the destroy there is for good.
        let (c, l) = layout_foot(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n\
             sequence:\n  - par: both\n    steps:\n      - {from: a, to: b, label: drop, destroy: true}\n    and:\n      - {from: a, to: a, label: log}\n  - {from: a, to: a, label: after}\n",
            Some(true),
        );
        let s = l.sequence_info.unwrap();
        let b = c.node_map["b"];
        let lines: Vec<&SeqLifeline> = s.lifelines.iter().filter(|l| l.node == b).collect();
        assert!(lines.len() == 1 && lines[0].destroyed && (lines[0].y1 - s.messages[0].y).abs() < 1e-9, "{lines:?}");
        assert!(s.foot.iter().all(|(n, _)| *n != b), "destroyed for good: no foot head");
        // Created and destroyed in one opt: gone after it either way.
        let (c, l) = layout_foot(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n\
             sequence:\n  - opt: once\n    steps:\n      - {from: a, to: b, label: new, create: true}\n      - {from: a, to: b, label: drop, destroy: true}\n  - {from: a, to: a, label: after}\n",
            Some(true),
        );
        let s = l.sequence_info.unwrap();
        let b = c.node_map["b"];
        assert_eq!(s.lifelines.iter().filter(|l| l.node == b).count(), 1);
        assert!(s.foot.iter().all(|(n, _)| *n != b), "created and destroyed in the opt: no foot head");
    }

    #[test]
    fn heads_repeat_at_the_foot_only_on_a_tall_diagram() {
        // Lifelines under 800 px (100 units) get no foot row unless the theme asks for one;
        // over it they get one unless the theme says never.
        let diagram = |n: usize| {
            let steps: String = (0..n).map(|i| format!("  - {{from: a, to: b, label: m{i}}}\n")).collect();
            format!("participants:\n  - {{id: a, label: A}}\n  - {{id: b, label: B}}\nsequence:\n{steps}")
        };
        let long = LayoutConfig::default().tokens.px(100.0);
        let run = |n: usize, foot: Option<bool>| {
            let s = layout_foot(&diagram(n), foot).1.sequence_info.unwrap();
            let line = s.lifelines.iter().map(|l| l.y1 - l.y0).fold(0.0, f64::max);
            (line, s.foot.len())
        };
        let (short, feet) = run(4, None);
        assert!(short < long && feet == 0, "short lifelines {short}: no foot row by default, got {feet}");
        assert_eq!(run(4, Some(true)).1, 2, "the switch on: a foot row on a short diagram");
        let (tall, feet) = run(30, None);
        assert!(tall > long && feet == 2, "tall lifelines {tall}: a foot row by default, got {feet}");
        assert_eq!(run(30, Some(false)).1, 0, "the switch off: no foot row on a tall diagram");
    }

    #[test]
    fn a_label_moves_off_a_lifeline_into_a_clear_stretch() {
        // a at 0 → c at 200 past b's lifeline at 110: centred, a 60 px label would sit on
        // b, so it goes to the stretch nearest the middle it fits, a–b, centred there.
        let x = label_stretch(0.0, 200.0, 60.0, 4.0, &[(110.0, 110.0, false)]).expect("moved");
        assert!((x - 55.0).abs() < 1e-9, "{x}");
        assert!(x + 30.0 + 4.0 <= 110.0, "the label clears b: {x}");
        // The same arrow the other way: the label stays in a–b (b–c is not nearer the middle).
        assert_eq!(label_stretch(200.0, 0.0, 60.0, 4.0, &[(110.0, 110.0, false)]), Some(55.0));
        // Too wide for either stretch: the middle, as before.
        assert_eq!(label_stretch(0.0, 200.0, 150.0, 4.0, &[(110.0, 110.0, false)]), None);
        // Nothing in the way of the middle: the middle.
        assert_eq!(label_stretch(0.0, 200.0, 60.0, 4.0, &[(10.0, 20.0, false)]), None);
    }

    #[test]
    fn a_label_crosses_a_group_border_rather_than_a_lifeline() {
        // A lifeline at 40 and a group border at 120: 140 px fits between neither, so the
        // border may run under the label (the stretch 40–200), the lifeline may not.
        let x = label_stretch(0.0, 200.0, 140.0, 4.0, &[(40.0, 40.0, false), (120.0, 120.0, true)]).expect("moved");
        assert!((x - 120.0).abs() < 1e-9, "{x}");
    }

    #[test]
    fn a_message_label_clears_an_active_bar_it_passes() {
        // b is mid-call while a tells c something: the label of that message is laid out
        // clear of b's lifeline and bar, inside its own arrow.
        let (c, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: c, label: C}\n\
             sequence:\n  - {from: a, to: b, label: ask}\n  - {from: a, to: c, label: note it}\n  - {from: b, to: a, label: done, style: reply}\n",
        );
        let s = l.sequence_info.unwrap();
        let msg = &s.messages[1];
        let half = (label_text_w(&message_label_lines(&c, msg.edge_idx), &LayoutConfig::default().tokens) + MESSAGE_LABEL_PAD) / 2.0;
        let (x0, x1) = (msg.label_x - half, msg.label_x + half);
        assert!(x0 >= msg.from_x.min(msg.to_x) && x1 <= msg.from_x.max(msg.to_x), "inside the arrow: {x0}..{x1} {msg:?}");
        let bar = s.activations.iter().find(|a| a.node == c.node_map["b"]).expect("b's bar");
        assert!(x1 <= bar.x || x0 >= bar.x + bar.width, "clear of b's bar: {x0}..{x1} {bar:?}");
        assert!((msg.label_x - (msg.from_x + msg.to_x) / 2.0).abs() > 1.0, "moved off the middle");
    }

    #[test]
    fn a_guard_starts_past_an_activation_bar_in_its_row() {
        // b is mid-call when the loop starts and is the loop's leftmost participant, so
        // beside the tab its guard would start in b's bar: it starts past the bar, and the
        // frame still holds it.
        let (c, l) = layout(
            "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: c, label: C}\n\
             sequence:\n  - {from: a, to: b, label: ask}\n  - loop: until the job is ready\n    steps:\n      - {from: b, to: c, label: poll}\n      - {from: c, to: b, label: status, style: reply}\n  - {from: b, to: a, label: done, style: reply}\n",
        );
        let s = l.sequence_info.unwrap();
        let f = &s.fragments[0];
        let w = guard_w(f.label.as_deref().expect("a guard"), &LayoutConfig::default().tokens);
        let (x0, x1) = (f.label_x - MESSAGE_LABEL_PAD / 2.0, f.label_x + w + MESSAGE_LABEL_PAD / 2.0);
        let bar = s.activations.iter().find(|a| a.node == c.node_map["b"] && a.y0 < f.y + f.tab_h && a.y1 > f.y).expect("b's bar in the tab row");
        assert!(x0 >= bar.x + bar.width, "the guard's plate {x0}..{x1} starts past b's bar {bar:?}");
        assert!(x1 < f.x + f.w, "inside the frame: {x1} {f:?}");
    }

    #[test]
    fn a_fragment_side_moves_a_clear_gap_off_a_group_border() {
        let edges = [100.0, 200.0];
        // 2 px past the border (away from the content at 150): the nearer place is further out.
        assert_eq!(clear_of(98.0, 150.0, &edges, 12.0, |_| true), 88.0);
        // That place refused (say it would cross a nested frame's gap): the far side instead.
        assert_eq!(clear_of(98.0, 150.0, &edges, 12.0, |x| x >= 95.0), 112.0);
        // On the border: a tie, which goes toward the content.
        assert_eq!(clear_of(100.0, 150.0, &edges, 12.0, |_| true), 112.0);
        // Already clear, or no place allowed: where it was.
        assert_eq!(clear_of(112.0, 150.0, &edges, 12.0, |_| true), 112.0);
        assert_eq!(clear_of(98.0, 150.0, &edges, 12.0, |_| false), 98.0);
        // A place too near another border is no place.
        assert_eq!(clear_of(98.0, 150.0, &[100.0, 80.0], 12.0, |_| true), 112.0);
    }
}
