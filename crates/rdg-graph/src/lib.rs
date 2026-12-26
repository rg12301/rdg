//! Graph construction layer.
//!
//! Converts a [`DiagramPayload`] into a [`petgraph::stable_graph::StableDiGraph`].
//! A stable graph is required because hierarchical layout algorithms temporarily
//! insert and delete dummy nodes to route long edges across layers — node indices
//! must not shift during this process.
//!
//! This module also implements a greedy **Feedback Arc Set (FAS)** cycle-breaker
//! so that DAG-only layout engines (e.g. Sugiyama) can process any input safely.

use anyhow::Result;
use petgraph::{
    Direction,
    algo::is_cyclic_directed,
    stable_graph::{EdgeIndex, NodeIndex, StableDiGraph},
    visit::EdgeRef,
};
use std::collections::HashMap;

use rdg_schema::{DiagramPayload, GroupDef, GroupTree, NodeText};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Data attached to every graph node.
#[derive(Debug, Clone)]
pub struct NodeData {
    /// Original user-supplied identifier.
    pub id: String,
    /// The node's text as one string (see [`rdg_schema::NodeDef::resolved_label`]).
    pub label: String,
    /// Title / subtitle / description as the author set them, when they did; drawn as
    /// given. `None`: `label` is drawn, its lines classified by `rdg_layout::classify_label`.
    pub text: Option<NodeText>,
    /// Semantic type string (maps to a draw.io style).
    pub node_type: String,
    /// Optional free-text annotation.
    pub metadata: Option<String>,
    /// Optional list of table columns or class members.
    pub fields: Vec<String>,
    /// Optional programming language used to code this component (e.g. `rust`, `go`, `python`).
    pub language: Option<String>,
    /// Optional technology stack or framework subtitle (e.g. `Axum + Tokio`, `FastAPI`).
    pub technology: Option<String>,
    /// Optional database engine (e.g. `postgres`, `mysql`, `redis`, `mongodb`).
    pub db_type: Option<String>,
    /// Resolved icon key for visual rendering.
    pub icon: Option<String>,
    /// Optional custom accent/border color, overriding the semantic-type color table.
    pub color: Option<String>,
    /// Optional explicit width in pixels (skips automatic content-based sizing).
    pub width: Option<f64>,
    /// Optional explicit height in pixels (skips automatic content-based sizing).
    pub height: Option<f64>,
    /// Optional cloud provider hint (`aws`, `gcp`, `azure`) for icon/shape selection.
    pub provider: Option<String>,
    /// Optional raw draw.io style fragment appended verbatim (draw.io backend only).
    pub style_extra: Option<String>,
    /// Optional URL making the rendered shape clickable (draw.io backend only).
    pub link: Option<String>,
    /// Explicit semantic category (else the theme derives one from the type).
    pub category: Option<String>,
    /// `card` / `icon` (else the theme decides).
    pub display: Option<String>,
    /// Layout hint: the rank the author pinned this node to.
    pub rank: Option<u32>,
    /// Appearance overrides, as written (see `rdg_schema::NodeDef`).
    pub fill: Option<String>,
    pub text_color: Option<String>,
    pub font: Option<String>,
    pub font_size: Option<f64>,
    pub stroke_width: Option<f64>,
    /// The author's shape (`card`, `rounded`, `cylinder`, …), winning over the theme.
    pub shape_override: Option<String>,
    /// Drawn shape, resolved from the theme before layout: `card`, `cylinder`,
    /// `ellipse`, `diamond`, `icon`, or a marker (`start`, `end`, `choice`). `None`
    /// before resolution — consumers then fall back to the node type.
    pub shape: Option<String>,
}

/// Data attached to every graph edge.
#[derive(Debug, Clone)]
pub struct EdgeData {
    /// Optional edge label.
    pub label: Option<String>,
    /// Optional text at the drawn source end and at the drawn target end (the YAML's
    /// `from_label` and `to_label`: a multiplicity, a role).
    pub from_label: Option<String>,
    pub to_label: Option<String>,
    /// Optional semantic edge style (e.g. `async`, `error`, `data`, `bidirectional`).
    pub edge_style: Option<String>,
    /// `true` when this edge was reversed to break a cycle.
    /// The renderer uses this flag to flip arrow direction.
    pub reversed: bool,
    /// Optional custom stroke color (e.g. `#ef4444`, `#0284c7`).
    pub color: Option<String>,
    /// Optional stroke width/thickness in pixels.
    pub width: Option<f64>,
    /// Optional line pattern (`solid`, `dashed`, `dotted`).
    pub line_style: Option<String>,
    /// Optional arrow head marker type.
    pub head: Option<String>,
    /// Optional arrow tail marker type.
    pub tail: Option<String>,
    /// Optional explicit source port face (`top`, `bottom`, `left`, `right`).
    pub source_port: Option<String>,
    /// Optional explicit target port face (`top`, `bottom`, `left`, `right`).
    pub target_port: Option<String>,
    /// Optional raw draw.io style fragment appended verbatim (draw.io backend only).
    pub style_extra: Option<String>,
    /// Flow-step badge text (`3`, `3a`, `3.1`) — see [`rdg_schema::resolve_steps`];
    /// `None` means no badge.
    pub step: Option<String>,
    /// Whether the edge takes part in ranking (`constraint: false` in the YAML opts out:
    /// the edge is routed and drawn, but never pushes its target to a later rank).
    pub constraint: bool,
    /// Label appearance overrides, as written.
    pub label_color: Option<String>,
    pub font: Option<String>,
    pub font_size: Option<f64>,
    /// The set this edge is a member of (an index into [`CompiledGraph::sets`]) when it
    /// came from an arrow whose `from` or `to` listed several nodes.
    pub set: Option<usize>,
    /// How far the tail's and the head's markers reach along the line from the node, in
    /// px (0 for none): resolved from the theme before layout, so an end label keeps
    /// clear of them.
    pub end_marks: [f64; 2],
}

/// An arrow written with several nodes at one end, or the generalisation arrows of one
/// parent's children: its member edges are drawn as one trunk with a branch per
/// listed node, its label and badge once.
#[derive(Debug, Clone)]
pub struct EdgeSet {
    /// The listed nodes, in order.
    pub members: Vec<NodeIndex>,
    /// The node at the other end.
    pub shared: NodeIndex,
    /// `true` when the listed nodes are the sources (`from: [..]`).
    pub fan_in: bool,
    /// Not written by the author but read from the edges (a parent's generalisation
    /// arrows): drawn as a trunk only where that reads better than the arrows apart.
    pub implied: bool,
}

/// The fully-validated, cycle-free compiled graph.
pub struct CompiledGraph {
    /// The petgraph stable directed graph.
    pub graph: StableDiGraph<NodeData, EdgeData>,
    /// Maps user-supplied string IDs to petgraph [`NodeIndex`] values.
    pub node_map: HashMap<String, NodeIndex>,
    /// `true` when at least one cycle was detected and broken.
    pub had_cycles: bool,
    /// The arrows reversed to break those cycles, as the author wrote them: `from`
    /// id, `to` id and label, in the order they were reversed.
    pub cycle_arrows: Vec<(String, String, Option<String>)>,
    /// Visual groups / swimlanes, as declared (`nodes` rewritten to the node ids each
    /// group holds directly — see [`Self::group_tree`]).
    pub groups: Vec<GroupDef>,
    /// How `groups` nest.
    pub group_tree: GroupTree,
    /// Nodes each group holds directly (inner groups' nodes excluded), in listed order.
    pub group_nodes: Vec<Vec<NodeIndex>>,
    /// Optional diagram title banner.
    pub title: Option<String>,
    /// Optional diagram description / subtitle.
    pub description: Option<String>,
    /// Canonical diagram category (e.g. `flowchart`, `sequence`, `er`, `class`, `state`).
    pub diagram_type: String,
    /// Sequential order of edges as declared in input payload.
    pub edge_order: Vec<petgraph::stable_graph::EdgeIndex>,
    /// Draw a legend (`None`: the theme decides).
    pub legend: Option<bool>,
    /// Interactive effects the SVG carries (docs section 300); all off by default.
    pub interactive: rdg_schema::Interactive,
    /// Layout hint: lists of node/group ids that share a rank (`same_rank:` as written,
    /// plus the members of every [`EdgeSet`]; the layout resolves ids to nodes or tiers).
    pub same_rank: Vec<Vec<String>>,
    /// Arrows written with several nodes at one end, in declaration order.
    pub sets: Vec<EdgeSet>,
    /// Sequence diagrams: the script in order (messages refer to graph edges). Built
    /// from `sequence:`, or from `edges` as a plain list of messages.
    pub sequence: Vec<SeqItem>,
}

impl NodeData {
    /// The node's name: its explicit title, else its label (the header of a table or
    /// class card, whose other lines are its fields).
    pub fn heading(&self) -> &str {
        self.text.as_ref().map_or(self.label.as_str(), |t| t.title.as_str())
    }
}

impl CompiledGraph {
    /// The group holding node `n` directly, if any.
    pub fn group_of(&self, n: NodeIndex) -> Option<usize> {
        self.group_nodes.iter().position(|ns| ns.contains(&n))
    }

    /// Every node inside group `g`, nested groups included.
    pub fn nodes_within(&self, g: usize) -> Vec<NodeIndex> {
        (0..self.groups.len())
            .filter(|&d| self.group_tree.contains(g, d))
            .flat_map(|d| self.group_nodes[d].iter().copied())
            .collect()
    }
}

/// One compiled step of a sequence diagram.
#[derive(Debug, Clone)]
pub enum SeqItem {
    Message {
        edge: EdgeIndex,
        /// Explicit `activate` / `deactivate` (None: the default rule decides).
        activate: Option<bool>,
        deactivate: Option<bool>,
        create: bool,
        destroy: bool,
    },
    Note { text: String, placement: NotePlacement, over: Vec<NodeIndex>, kind: String },
    /// `sections[0]` is the body; later sections are `else` / `and` branches.
    Fragment { kind: String, sections: Vec<(Option<String>, Vec<SeqItem>)> },
    Divider(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotePlacement {
    Over,
    LeftOf,
    RightOf,
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Flowchart marker drawn as a small fixed shape with its caption underneath, from a
/// node's type (any case): `start`, `end`, `choice`, and the UML pseudo-states
/// `junction`, `history`, `deep_history` and `terminate`; or `bar`, a fork or join's
/// synchronisation bar, whose label sits beside it (docs sections 114 and 116). The one list of
/// marker aliases: what is drawn as a marker is also what drops an unlabelled caption
/// (docs section 106).
pub fn marker_shape(node_type: &str) -> Option<&'static str> {
    match node_type.to_ascii_lowercase().as_str() {
        "start" | "start_state" | "initial" | "initial_state" => Some("start"),
        "end" | "end_state" | "final" | "final_state" => Some("end"),
        "choice" | "branch" => Some("choice"),
        "fork" | "join" | "sync" | "synchronization" | "bar" => Some("bar"),
        "junction" => Some("junction"),
        "history" | "shallow_history" | "history_shallow" | "h" => Some("history"),
        "deep_history" | "history_deep" | "h*" => Some("deep_history"),
        "terminate" => Some("terminate"),
        _ => None,
    }
}

/// Build a [`CompiledGraph`] from a [`DiagramPayload`].
///
/// Steps:
/// 1. Add all nodes, populating `node_map`.
/// 2. Add all edges, validating that source and target IDs exist.
/// 3. Detect cycles; if any exist, run Eades-Lin-Smyth FAS to reverse
///    back-edges until the graph is acyclic.
///
/// # Errors
///
/// Returns an error if any edge references an unknown node ID.
pub fn build_graph(payload: &DiagramPayload) -> Result<CompiledGraph> {
    let mut graph: StableDiGraph<NodeData, EdgeData> = StableDiGraph::new();
    let mut node_map: HashMap<String, NodeIndex> = HashMap::with_capacity(payload.nodes.len());
    let mut edge_order: Vec<EdgeIndex> = Vec::with_capacity(payload.edges.len());

    let diagram_type = payload.resolved_diagram_type().to_string();
    let is_sequence = diagram_type == "sequence";

    // --- 1. Group nesting, then container languages and icon inheritance --------
    let group_tree = payload.group_tree();
    let mut node_to_group_lang: HashMap<String, String> = HashMap::new();
    let mut compiled_groups = payload.groups.clone();
    for (group, direct) in compiled_groups.iter_mut().zip(&group_tree.nodes) {
        group.nodes = direct.clone();
    }

    for group in &mut compiled_groups {
        let explicit_or_label_lang = group.resolved_language();
        let common_lang = if let Some(l) = explicit_or_label_lang {
            Some(l)
        } else {
            // Check if member nodes in this group share a common language
            let member_langs: Vec<String> = group
                .nodes
                .iter()
                .filter_map(|nid| {
                    payload
                        .nodes
                        .iter()
                        .find(|n| &n.id == nid)
                        .and_then(|n| n.resolved_language())
                })
                .collect();
            // Only when *every* node in it is written in that language: one Ruby member
            // among untyped ones doesn't make a Ruby group.
            if !member_langs.is_empty() && member_langs.len() == group.nodes.len() && member_langs.iter().all(|l| l == &member_langs[0]) {
                Some(member_langs[0].clone())
            } else {
                None
            }
        };

        if let Some(lang) = common_lang {
            if group.language.is_none() {
                group.language = Some(lang.clone());
            }
            if group.icon.is_none() {
                group.icon = Some(lang.clone());
            }
            for nid in &group.nodes {
                node_to_group_lang.insert(nid.clone(), lang.clone());
            }
        }
    }

    // --- 2. Add nodes ---------------------------------------------------------
    // `effective_node` resolves any `class:` style preset before we read fields off of it, so
    // presets and per-node explicit fields both flow through the same `resolved_*()` accessors.
    for node_def in &payload.nodes {
        let node_def = payload.effective_node(node_def);
        let node_lang = node_def.resolved_language();
        let mut icon = node_def.resolved_icon();

        // If the node belongs to a group with the same language, and the node did NOT explicitly
        // set a custom icon or specific database engine, suppress the redundant language icon on the shape!
        // The icon would only repeat the language its group already shows — drop it
        // (an explicit `icon:` or a database/broker logo is a different fact; kept).
        if let Some(grp_lang) = node_to_group_lang.get(&node_def.id) {
            let has_explicit_icon = node_def.icon.as_ref().is_some_and(|i| !i.trim().is_empty());
            if !has_explicit_icon && icon.as_deref() == Some(grp_lang.as_str()) {
                icon = None;
            }
        }

        let data = NodeData {
            id: node_def.id.clone(),
            // A start/end dot or a choice diamond with no label stays unlabelled: its
            // id is a handle for edges, not a caption to print.
            label: if node_def.label.trim().is_empty() && node_def.text().is_none() && marker_shape(&node_def.node_type).is_some() {
                String::new()
            } else {
                node_def.resolved_label()
            },
            text: node_def.text(),
            node_type: node_def.node_type.clone(),
            metadata: node_def.metadata.clone(),
            fields: node_def.resolved_fields(),
            language: node_lang,
            technology: node_def.resolved_technology(),
            db_type: node_def.resolved_db_type(),
            icon,
            color: node_def.color.clone(),
            width: node_def.width,
            height: node_def.height,
            provider: node_def.provider.clone(),
            style_extra: node_def.style_extra.clone(),
            link: node_def.link.clone(),
            category: node_def.category.clone(),
            display: node_def.display.clone(),
            rank: node_def.rank,
            fill: node_def.fill.clone(),
            text_color: node_def.text_color.clone(),
            font: node_def.font.clone(),
            font_size: node_def.font_size,
            stroke_width: node_def.stroke_width,
            shape_override: node_def.shape.as_deref().map(str::to_ascii_lowercase),
            shape: None,
        };
        let idx = graph.add_node(data);
        node_map.insert(node_def.id.clone(), idx);
    }

    // --- 2. Add edges -----------------------------------------------------------
    let numbered = payload.is_numbered();
    let steps = rdg_schema::resolve_steps(&payload.edges, numbered);
    let mut sets: Vec<EdgeSet> = Vec::new();
    let mut same_rank = payload.same_rank.clone();
    for (i, (edge_def, step)) in payload.edges.iter().zip(steps).enumerate() {
        let edge_def = payload.effective_edge(edge_def);
        let resolve = |id: &str, what: &str| node_map.get(id).copied().ok_or_else(|| anyhow::anyhow!("edge references unknown {what} node id '{id}'"));
        let froms: Vec<NodeIndex> = edge_def.from.iter().map(|id| resolve(id, "source")).collect::<Result<_>>()?;
        let tos: Vec<NodeIndex> = edge_def.to.iter().map(|id| resolve(id, "target")).collect::<Result<_>>()?;
        // An end that lists several nodes makes a set: one member edge per listed node,
        // drawn as a trunk with branches, the label said once.
        if froms.len() > 1 && tos.len() > 1 {
            anyhow::bail!("edges[{i}]: both ends list several nodes; only one end of an arrow may fan out");
        }
        if is_sequence && (froms.len() > 1 || tos.len() > 1) {
            anyhow::bail!("edges[{i}]: a sequence message has one sender and one receiver");
        }
        let set = (froms.len() > 1 || tos.len() > 1).then(|| {
            let fan_in = froms.len() > 1;
            let (members, shared, ids) = if fan_in { (froms.clone(), tos[0], &edge_def.from) } else { (tos.clone(), froms[0], &edge_def.to) };
            same_rank.push(ids.ids().to_vec());
            sets.push(EdgeSet { members, shared, fan_in, implied: false });
            sets.len() - 1
        });
        // UML draws the generalisation arrow from the child up to its parent: the edge
        // is stored parent -> child (so the layout ranks the parent above) and flagged
        // `reversed`, which the renderers undo when they draw it.
        // A class diagram's plain arrow is a navigable association: UML draws it with an
        // open head, never the flow's filled one.
        let style = edge_def.resolved_style().or_else(|| (diagram_type == "class").then(|| "directed_association".to_string()));
        let points_up = !is_sequence && style.as_deref().is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "inheritance" | "realization" | "generalization" | "extends" | "implements"));
        for &src in &froms {
            for &dst in &tos {
                let (src, dst) = if points_up { (dst, src) } else { (src, dst) };
                let e_idx = graph.add_edge(
                    src,
                    dst,
                    EdgeData {
                        label: edge_def.label.clone(),
                        from_label: edge_def.from_label.clone(),
                        to_label: edge_def.to_label.clone(),
                        edge_style: style.clone(),
                        reversed: points_up,
                        color: edge_def.color.clone(),
                        width: edge_def.width,
                        line_style: edge_def.line_style.clone(),
                        head: edge_def.head.clone(),
                        tail: edge_def.tail.clone(),
                        source_port: edge_def.source_port.clone(),
                        target_port: edge_def.target_port.clone(),
                        style_extra: edge_def.style_extra.clone(),
                        step: step.clone(),
                        constraint: edge_def.constraint.unwrap_or(true),
                        label_color: edge_def.label_color.clone(),
                        font: edge_def.font.clone(),
                        font_size: edge_def.font_size,
                        set,
                        end_marks: [0.0; 2],
                    },
                );
                edge_order.push(e_idx);
            }
        }
    }

    // --- 2a. Generalisation fans --------------------------------------------------
    // UML draws the subclasses of one parent into one arrowhead: the arrows join a
    // short bus and one trunk meets the parent. Two or more inheritance or realization
    // arrows into one parent (stored parent -> child, see above) make a set like an
    // arrow written with several sources, unless one is numbered or names a port.
    if !is_sequence {
        let mut fans: Vec<(NodeIndex, String, Vec<EdgeIndex>)> = Vec::new();
        for &e in &edge_order {
            let d = &graph[e];
            if !d.reversed || d.set.is_some() || d.step.is_some() || d.source_port.is_some() || d.target_port.is_some() {
                continue;
            }
            let (parent, _) = graph.edge_endpoints(e).expect("an edge of the graph has ends");
            let style = d.edge_style.clone().unwrap_or_default();
            match fans.iter_mut().find(|(p, st, _)| *p == parent && *st == style) {
                Some((_, _, es)) => es.push(e),
                None => fans.push((parent, style, vec![e])),
            }
        }
        for (parent, _, es) in fans.into_iter().filter(|(_, _, es)| es.len() >= 2) {
            let k = sets.len();
            let members = es.iter().map(|&e| graph.edge_endpoints(e).expect("an edge of the graph has ends").1).collect();
            for e in es {
                graph[e].set = Some(k);
            }
            sets.push(EdgeSet { members, shared: parent, fan_in: true, implied: true });
        }
    }

    // --- 2b. Sequence script -----------------------------------------------------
    let sequence = if is_sequence {
        if payload.sequence.is_empty() {
            edge_order
                .iter()
                .map(|&edge| SeqItem::Message { edge, activate: None, deactivate: None, create: false, destroy: false })
                .collect()
        } else {
            if !payload.edges.is_empty() {
                anyhow::bail!("a sequence diagram takes its messages from `sequence:` or `edges:`, not both");
            }
            let mut counter = 0u32;
            compile_steps(&payload.sequence, &node_map, &mut graph, &mut edge_order, numbered, &mut counter)?
        }
    } else {
        Vec::new()
    };

    // --- 3. Cycle detection & breaking (skipped for sequence diagrams) -------
    // (A self-loop is a cycle with nothing to reverse: `had_cycles` counts it.)
    let had_cycles = !is_sequence && is_cyclic_directed(&graph);
    let cycle_arrows = if had_cycles { break_cycles(&mut graph) } else { Vec::new() };

    let group_nodes = group_tree
        .nodes
        .iter()
        .map(|ids| ids.iter().filter_map(|id| node_map.get(id).copied()).collect())
        .collect();
    Ok(CompiledGraph {
        graph,
        node_map,
        had_cycles,
        cycle_arrows,
        groups: compiled_groups,
        group_tree,
        group_nodes,
        title: payload.title.clone(),
        description: payload.description.clone(),
        diagram_type,
        edge_order,
        legend: payload.legend,
        interactive: payload.interactive.unwrap_or_default(),
        same_rank,
        sets,
        sequence,
    })
}

/// Compile sequence steps, adding each message as a graph edge (in order).
fn compile_steps(
    steps: &[rdg_schema::SeqStep],
    node_map: &HashMap<String, NodeIndex>,
    graph: &mut StableDiGraph<NodeData, EdgeData>,
    edge_order: &mut Vec<EdgeIndex>,
    numbered: bool,
    counter: &mut u32,
) -> Result<Vec<SeqItem>> {
    use rdg_schema::SeqStepKind;
    let node = |id: &str| node_map.get(id).copied().ok_or_else(|| anyhow::anyhow!("sequence step references unknown participant '{id}'"));
    let mut out = Vec::with_capacity(steps.len());
    for step in steps {
        match step.kind()? {
            SeqStepKind::Message { from, to } => {
                let (src, dst) = (node(from)?, node(to)?);
                *counter += 1;
                let edge = graph.add_edge(
                    src,
                    dst,
                    EdgeData {
                        label: step.label.clone(),
                        from_label: None,
                        to_label: None,
                        edge_style: step.edge_style.as_ref().map(|s| s.to_ascii_lowercase()),
                        reversed: false,
                        color: step.color.clone(),
                        width: None,
                        line_style: None,
                        head: None,
                        tail: None,
                        source_port: None,
                        target_port: None,
                        style_extra: None,
                        step: numbered.then(|| counter.to_string()),
                        constraint: true,
                        label_color: None,
                        font: None,
                        font_size: None,
                        set: None,
                        end_marks: [0.0; 2],
                    },
                );
                edge_order.push(edge);
                out.push(SeqItem::Message {
                    edge,
                    activate: step.activate,
                    deactivate: step.deactivate,
                    create: step.create.unwrap_or(false),
                    destroy: step.destroy.unwrap_or(false),
                });
            }
            SeqStepKind::Note => {
                let (placement, ids): (NotePlacement, Vec<&str>) = if let Some(l) = step.left_of.as_deref() {
                    (NotePlacement::LeftOf, vec![l])
                } else if let Some(r) = step.right_of.as_deref() {
                    (NotePlacement::RightOf, vec![r])
                } else if !step.over.is_empty() {
                    (NotePlacement::Over, step.over.iter().map(String::as_str).collect())
                } else {
                    anyhow::bail!("a note needs `over`, `left_of` or `right_of`");
                };
                let over = ids.into_iter().map(node).collect::<Result<Vec<_>>>()?;
                let kind = step.kind.as_deref().unwrap_or("note").trim().to_ascii_lowercase();
                if !matches!(kind.as_str(), "note" | "info" | "warning" | "error" | "success") {
                    anyhow::bail!("unknown note kind `{kind}` — use note, info, warning, error or success");
                }
                out.push(SeqItem::Note { text: step.note.clone().unwrap_or_default(), placement, over, kind });
            }
            SeqStepKind::Fragment { kind, label } => {
                let mut sections = vec![(Some(label.to_string()).filter(|l| !l.is_empty()), compile_steps(&step.steps, node_map, graph, edge_order, numbered, counter)?)];
                for b in step.else_.iter().chain(&step.and) {
                    sections.push((b.label.clone(), compile_steps(&b.steps, node_map, graph, edge_order, numbered, counter)?));
                }
                out.push(SeqItem::Fragment { kind: kind.to_string(), sections });
            }
            SeqStepKind::Divider(label) => out.push(SeqItem::Divider(label.to_string())),
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Cycle breaking
// ---------------------------------------------------------------------------

/// Reverses one edge per cycle so the graph is a DAG, keeping the flow the author wrote.
///
/// A depth-first search in declaration order (nodes as listed, each node's edges as
/// listed) finds an edge back to a node still on the search stack: that closes a cycle,
/// the stack from that node down plus the edge. Of the cycle's edges the one reversed
/// is the one that returns furthest back in reading order — authors list a flow in the
/// order it reads, so the edge from the latest-declared node to the earliest is the
/// return ("retry" back to "run tests", a warehouse's "write back" to the CRM it was
/// loaded from), never the forward step; the search's own back edge is only the first
/// edge found, which depends on which root the search left from (a CRM reached through
/// its write-back before the search ever started at it had its forward edge reversed,
/// and its container then shared a tier with the one it feeds). Then the search runs
/// again until no cycle is left. Deterministic: only declaration order is consulted.
/// Returns the arrows it reversed, as written: `from` id, `to` id and label.
fn break_cycles(graph: &mut StableDiGraph<NodeData, EdgeData>) -> Vec<(String, String, Option<String>)> {
    let mut arrows = Vec::new();
    /// A node on the search stack, the edge that led to it, its out-edges (declaration
    /// order) and how many of them were taken.
    type Frame = (NodeIndex, Option<EdgeIndex>, Vec<(EdgeIndex, NodeIndex)>, usize);
    let out_edges = |g: &StableDiGraph<NodeData, EdgeData>, u: NodeIndex| -> Vec<(EdgeIndex, NodeIndex)> {
        let mut out: Vec<(EdgeIndex, NodeIndex)> = g.edges_directed(u, Direction::Outgoing).map(|e| (e.id(), e.target())).collect();
        out.sort_by_key(|&(e, _)| e);
        out
    };
    // One cycle per search: its edges in order, the closing edge last.
    let find_cycle = |g: &StableDiGraph<NodeData, EdgeData>| -> Option<Vec<EdgeIndex>> {
        let nodes: Vec<NodeIndex> = g.node_indices().collect();
        let mut state: HashMap<NodeIndex, u8> = nodes.iter().map(|&n| (n, 0u8)).collect(); // 0 new, 1 on stack, 2 done
        for &root in &nodes {
            match state.get_mut(&root) {
                Some(s) if *s == 0 => *s = 1,
                _ => continue,
            }
            let mut stack: Vec<Frame> = vec![(root, None, out_edges(g, root), 0)];
            while let Some((u, _, edges, next)) = stack.last_mut() {
                if *next < edges.len() {
                    let (e, v) = edges[*next];
                    *next += 1;
                    match state.get(&v).copied().unwrap_or(2) {
                        0 => {
                            state.insert(v, 1);
                            let es = out_edges(g, v);
                            stack.push((v, Some(e), es, 0));
                        }
                        1 if v != *u => {
                            let from = stack.iter().position(|f| f.0 == v).expect("a node on the stack has a frame");
                            let mut cycle: Vec<EdgeIndex> = stack[from + 1..].iter().filter_map(|f| f.1).collect();
                            cycle.push(e);
                            return Some(cycle);
                        }
                        _ => {}
                    }
                } else {
                    state.insert(*u, 2);
                    stack.pop();
                }
            }
        }
        None
    };
    while let Some(cycle) = find_cycle(graph) {
        // The edge that returns furthest back in reading order; the closing edge on a tie.
        let drop = |e: &EdgeIndex| {
            let (s, t) = graph.edge_endpoints(*e).expect("a cycle's edge is in the graph");
            s.index() as i64 - t.index() as i64
        };
        let best = cycle.iter().rev().copied().max_by_key(|e| (drop(e), std::cmp::Reverse(cycle.iter().position(|x| x == e)))).expect("a cycle has an edge");
        let best = if drop(&best) > 0 { best } else { *cycle.last().expect("a cycle has an edge") };
        let (s, t) = graph.edge_endpoints(best).expect("a cycle's edge is in the graph");
        let data = graph.remove_edge(best).expect("a cycle's edge is in the graph");
        // An arrow stored against its drawn direction (a generalisation) was written t -> s.
        let (from, to) = if data.reversed { (t, s) } else { (s, t) };
        arrows.push((graph[from].id.clone(), graph[to].id.clone(), data.label.clone()));
        graph.add_edge(t, s, EdgeData { reversed: !data.reversed, set: None, ..data });
    }
    arrows
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use petgraph::visit::IntoEdgeReferences;
    use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};

    fn make_payload(nodes: &[(&str, &str)], edges: &[(&str, &str)]) -> DiagramPayload {
        DiagramPayload {
            diagram_type: "flowchart".to_owned(),
            nodes: nodes
                .iter()
                .map(|(id, label)| NodeDef {
                    id: id.to_string(),
                    label: label.to_string(),
                    ..Default::default()
                })
                .collect(),
            edges: edges
                .iter()
                .map(|(from, to)| EdgeDef {
                    from: from.to_string().into(),
                    to: to.to_string().into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn test_build_simple_graph() {
        let payload = make_payload(&[("n1", "Node 1"), ("n2", "Node 2")], &[("n1", "n2")]);
        let compiled = build_graph(&payload).expect("build should succeed");
        assert_eq!(compiled.graph.node_count(), 2);
        assert_eq!(compiled.graph.edge_count(), 1);
        assert!(!compiled.had_cycles);
    }

    #[test]
    fn test_unknown_source_node_returns_error() {
        let payload = make_payload(&[("n1", "Node 1")], &[("ghost", "n1")]);
        assert!(build_graph(&payload).is_err());
    }

    #[test]
    fn test_unknown_target_node_returns_error() {
        let payload = make_payload(&[("n1", "Node 1")], &[("n1", "ghost")]);
        assert!(build_graph(&payload).is_err());
    }

    #[test]
    fn test_cycle_breaking_reverses_the_returning_edge() {
        // A retry loop written in reading order: the edge that *returns* (flaky -> test)
        // is the one reversed, never the forward step.
        let yaml = "nodes: [{id: start}, {id: test}, {id: ok}, {id: flaky}, {id: done}]\nedges: [{from: start, to: test}, {from: test, to: ok}, {from: ok, to: flaky}, {from: flaky, to: test}, {from: ok, to: done}]\n";
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        assert!(compiled.had_cycles);
        let reversed: Vec<(String, String)> = compiled
            .graph
            .edge_references()
            .filter(|e| e.weight().reversed)
            .map(|e| (compiled.graph[e.source()].id.clone(), compiled.graph[e.target()].id.clone()))
            .collect();
        // Stored test -> flaky (so the layout ranks flaky below test) and drawn flaky -> test.
        assert_eq!(reversed, vec![("test".to_string(), "flaky".to_string())]);
        // Reported as the author wrote it.
        assert_eq!(compiled.cycle_arrows, vec![("flaky".to_string(), "test".to_string(), None)]);
        // A self-loop is a cycle, and the layout is chosen as for one, but nothing is reversed.
        let compiled = build_graph(&DiagramPayload::from_yaml("nodes: [{id: a}, {id: b}]\nedges: [{from: a, to: b}, {from: b, to: b}]\n").unwrap()).unwrap();
        assert!(compiled.had_cycles && compiled.cycle_arrows.is_empty());
    }

    #[test]
    fn test_cycle_breaking_keeps_the_forward_steps_when_the_search_enters_through_the_return() {
        // A root declared first reaches the CRM through its write-back, so the search's
        // own closing edge is the forward step mart -> etl; the edge reversed is still
        // the return, etl -> crm, the one that goes furthest back in reading order.
        let yaml = "nodes: [{id: x}, {id: crm}, {id: loader}, {id: mart}, {id: etl}]\nedges: [{from: x, to: etl}, {from: crm, to: loader}, {from: loader, to: mart}, {from: mart, to: etl}, {from: etl, to: crm}]\n";
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        let reversed: Vec<(String, String)> = compiled
            .graph
            .edge_references()
            .filter(|e| e.weight().reversed)
            .map(|e| (compiled.graph[e.source()].id.clone(), compiled.graph[e.target()].id.clone()))
            .collect();
        assert_eq!(reversed, vec![("crm".to_string(), "etl".to_string())]);
    }

    #[test]
    fn two_subclasses_of_one_parent_make_a_fan_and_one_does_not() {
        let yaml = "nodes: [{id: a, type: class}, {id: b, type: class}, {id: base, type: class}, {id: other, type: class}]\nedges: [{from: a, to: base, edge_style: inheritance}, {from: b, to: base, edge_style: inheritance}, {from: a, to: other, edge_style: inheritance}]\n";
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        assert_eq!(compiled.sets.len(), 1);
        let set = &compiled.sets[0];
        assert!(set.fan_in && set.implied && set.shared == compiled.node_map["base"]);
        assert_eq!(set.members, vec![compiled.node_map["a"], compiled.node_map["b"]]);
        let with_set = compiled.graph.edge_references().filter(|e| e.weight().set == Some(0)).count();
        assert_eq!(with_set, 2);
        assert!(compiled.same_rank.is_empty(), "no rank constraint from a generalisation fan");
    }

    #[test]
    fn test_inheritance_is_stored_parent_to_child_and_drawn_child_to_parent() {
        let yaml = "nodes: [{id: child, type: class}, {id: base, type: class}]\nedges: [{from: child, to: base, edge_style: inheritance}]\n";
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        assert!(!compiled.had_cycles);
        let e = compiled.graph.edge_references().next().unwrap();
        assert_eq!(compiled.graph[e.source()].id, "base");
        assert_eq!(compiled.graph[e.target()].id, "child");
        assert!(e.weight().reversed, "drawn from the child up to its parent");
    }

    #[test]
    fn a_listed_end_expands_into_a_set_of_member_edges() {
        let yaml = "numbered: true\nnodes: [{id: g}, {id: a}, {id: b}, {id: c}, {id: m}]\nedges: [{from: g, to: [a, b, c], label: gRPC}, {from: [a, b], to: m}]\n";
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        assert_eq!(compiled.graph.edge_count(), 5);
        assert_eq!(compiled.sets.len(), 2);
        assert!(!compiled.sets[0].fan_in && compiled.sets[0].members.len() == 3 && compiled.sets[0].shared == compiled.node_map["g"]);
        assert!(compiled.sets[1].fan_in && compiled.sets[1].shared == compiled.node_map["m"]);
        // Every member carries the set, the label and the one step of its arrow.
        let members: Vec<_> = compiled.graph.edge_indices().filter(|&e| compiled.graph[e].set == Some(0)).collect();
        assert_eq!(members.len(), 3);
        assert!(members.iter().all(|&e| compiled.graph[e].label.as_deref() == Some("gRPC") && compiled.graph[e].step.as_deref() == Some("1")));
        // The listed nodes are levelled.
        assert!(compiled.same_rank.contains(&vec!["a".to_string(), "b".to_string(), "c".to_string()]));
        // A list on both ends is refused.
        let both = "nodes: [{id: a}, {id: b}, {id: c}, {id: d}]\nedges: [{from: [a, b], to: [c, d]}]\n";
        assert!(build_graph(&DiagramPayload::from_yaml(both).unwrap()).is_err());
    }

    #[test]
    fn test_edge_constraint_and_same_rank_reach_the_compiled_graph() {
        let yaml = "same_rank: [[a, c]]\nnodes: [{id: a}, {id: b}, {id: c}]\nedges: [{from: a, to: b, constraint: false}, {from: b, to: c}]\n";
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        assert_eq!(compiled.same_rank, vec![vec!["a".to_string(), "c".to_string()]]);
        let flags: Vec<bool> = compiled.edge_order.iter().map(|&e| compiled.graph[e].constraint).collect();
        assert_eq!(flags, vec![false, true]);
    }

    #[test]
    fn test_cycle_detection_and_breaking() {
        // n1 → n2 → n3 → n1  (cycle)
        let payload = make_payload(
            &[("n1", "A"), ("n2", "B"), ("n3", "C")],
            &[("n1", "n2"), ("n2", "n3"), ("n3", "n1")],
        );
        let compiled = build_graph(&payload).expect("build should succeed");
        assert!(compiled.had_cycles, "cycle should have been detected");
        assert!(
            !is_cyclic_directed(&compiled.graph),
            "result graph must be acyclic after FAS"
        );
    }

    #[test]
    fn test_empty_graph() {
        let payload = make_payload(&[], &[]);
        let compiled = build_graph(&payload).expect("empty graph should build");
        assert_eq!(compiled.graph.node_count(), 0);
        assert_eq!(compiled.graph.edge_count(), 0);
        assert!(!compiled.had_cycles);
    }

    #[test]
    fn test_sequence_diagram_preserves_ping_pong_edges() {
        let seq_yaml = r#"
diagram_type: sequence
nodes:
  - id: client
    label: "Browser"
  - id: server
    label: "Server"
edges:
  - from: client
    to: server
    label: "GET /data"
  - from: server
    to: client
    label: "200 OK"
"#;
        let payload = DiagramPayload::from_yaml(seq_yaml).unwrap();
        let compiled = build_graph(&payload).unwrap();
        assert_eq!(compiled.graph.node_count(), 2);
        assert_eq!(compiled.graph.edge_count(), 2);
        assert!(
            !compiled.had_cycles,
            "sequence diagrams must not treat ping-pong calls as cycles"
        );
        assert_eq!(compiled.edge_order.len(), 2);
    }

    #[test]
    fn test_numbered_edges_get_declaration_order_step() {
        let yaml = r#"
numbered: true
nodes:
  - id: n1
    label: "A"
  - id: n2
    label: "B"
  - id: n3
    label: "C"
edges:
  - from: n1
    to: n2
  - from: n2
    to: n3
"#;
        let payload = DiagramPayload::from_yaml(yaml).unwrap();
        let compiled = build_graph(&payload).unwrap();
        let steps: Vec<Option<&str>> = compiled
            .edge_order
            .iter()
            .map(|&idx| compiled.graph[idx].step.as_deref())
            .collect();
        assert_eq!(steps, vec![Some("1"), Some("2")]);
    }

    #[test]
    fn test_unnumbered_edges_have_no_step() {
        let payload = make_payload(&[("n1", "A"), ("n2", "B")], &[("n1", "n2")]);
        let compiled = build_graph(&payload).unwrap();
        assert_eq!(compiled.graph[compiled.edge_order[0]].step, None);
    }

    #[test]
    fn test_explicit_step_overrides_declaration_order() {
        let yaml = r#"
numbered: true
nodes:
  - id: n1
    label: "A"
  - id: n2
    label: "B"
edges:
  - from: n1
    to: n2
    step: 42
"#;
        let payload = DiagramPayload::from_yaml(yaml).unwrap();
        let compiled = build_graph(&payload).unwrap();
        assert_eq!(compiled.graph[compiled.edge_order[0]].step.as_deref(), Some("42"));
    }

    #[test]
    fn test_node_style_preset_applied_in_graph() {
        let yaml = r##"
node_styles:
  critical:
    color: "#ef4444"
nodes:
  - id: n1
    label: "A"
    class: critical
edges: []
"##;
        let payload = DiagramPayload::from_yaml(yaml).unwrap();
        let compiled = build_graph(&payload).unwrap();
        let idx = compiled.node_map["n1"];
        assert_eq!(compiled.graph[idx].color.as_deref(), Some("#ef4444"));
    }

    #[test]
    fn test_duplicate_node_ids_last_one_wins_in_node_map() {
        // Not an error today — documents current behavior so a future change is deliberate,
        // not an accidental silent regression.
        let payload = make_payload(&[("dup", "First"), ("dup", "Second")], &[]);
        let compiled = build_graph(&payload).expect("build should succeed");
        assert_eq!(compiled.graph.node_count(), 2);
        assert_eq!(compiled.node_map.len(), 1);
        let idx = compiled.node_map["dup"];
        assert_eq!(compiled.graph[idx].label, "Second");
    }

    #[test]
    fn test_self_loop_edge_builds_without_error() {
        let payload = make_payload(&[("n1", "A")], &[("n1", "n1")]);
        let compiled = build_graph(&payload).expect("self-loop should build");
        assert_eq!(compiled.graph.edge_count(), 1);
    }

    #[test]
    fn test_fully_connected_small_graph_breaks_cycles() {
        let nodes = [("a", "A"), ("b", "B"), ("c", "C"), ("d", "D")];
        let mut edges = Vec::new();
        for (from, _) in &nodes {
            for (to, _) in &nodes {
                if from != to {
                    edges.push((*from, *to));
                }
            }
        }
        let payload = make_payload(&nodes, &edges);
        let compiled = build_graph(&payload).expect("fully-connected graph should build");
        assert!(compiled.had_cycles);
        assert!(!is_cyclic_directed(&compiled.graph));
    }

    #[test]
    fn uml_pseudo_states_resolve_to_their_markers() {
        for (ty, marker) in [
            ("fork", "bar"), ("Join", "bar"), ("sync", "bar"), ("synchronization", "bar"), ("bar", "bar"),
            ("junction", "junction"),
            ("history", "history"), ("shallow_history", "history"), ("history_shallow", "history"), ("H", "history"),
            ("deep_history", "deep_history"), ("history_deep", "deep_history"), ("H*", "deep_history"),
            ("terminate", "terminate"),
        ] {
            assert_eq!(marker_shape(ty), Some(marker), "{ty}");
        }
        // A labelled bar and a labelled history keep their labels (docs section 116).
        let mut payload = make_payload(&[("f", "Split"), ("h", "Resume")], &[("f", "h")]);
        payload.nodes[0].node_type = "fork".into();
        payload.nodes[1].node_type = "history".into();
        let compiled = build_graph(&payload).expect("build should succeed");
        assert_eq!(compiled.graph[compiled.node_map["f"]].label, "Split");
        assert_eq!(compiled.graph[compiled.node_map["h"]].label, "Resume");
    }

    #[test]
    fn test_single_node_no_edges() {
        let payload = make_payload(&[("solo", "Solo")], &[]);
        let compiled = build_graph(&payload).expect("single node should build");
        assert_eq!(compiled.graph.node_count(), 1);
        assert_eq!(compiled.graph.edge_count(), 0);
        assert!(!compiled.had_cycles);
    }

    #[test]
    fn test_large_graph_builds_without_excessive_cost() {
        // A 500-node chain plus a long-range back edge, to exercise FAS on a graph much
        // larger than the hand-written fixtures above without taking real wall-clock time.
        const N: usize = 500;
        let ids: Vec<String> = (0..N).map(|i| format!("n{i}")).collect();
        let id_refs: Vec<(&str, &str)> = ids.iter().map(|s| (s.as_str(), s.as_str())).collect();
        let mut edges: Vec<(&str, &str)> = id_refs.windows(2).map(|w| (w[0].0, w[1].0)).collect();
        edges.push((ids[N - 1].as_str(), ids[0].as_str())); // one back-edge to force FAS to run
        let payload = make_payload(&id_refs, &edges);
        let compiled = build_graph(&payload).expect("large graph should build");
        assert_eq!(compiled.graph.node_count(), N);
        assert_eq!(compiled.graph.edge_count(), N); // (N-1) chain edges + 1 back-edge
        assert!(compiled.had_cycles);
        assert!(!is_cyclic_directed(&compiled.graph));
    }
}
