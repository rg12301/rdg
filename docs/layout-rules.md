# rdg layout rules — a specification for diagrams that stay readable as they grow

Status: proposal, written 2026-11-26 against commit `6ccd100` (v1.3.0). It is the result of
(a) rendering all 45 bundled fixtures and inspecting the six largest by eye, (b) reading the
layout, routing, label and review code, and (c) a survey of the graph-drawing literature and
the industrial engines (dot, ELK, yFiles, libavoid, draw.io, Mermaid).

The complaint it answers: small diagrams look good; above about 30 nodes the arrows tangle,
labels float between arrows, and a reader can no longer tell which line a label or arrowhead
belongs to. Every rule below is stated so that it can be *measured* and either enforced as a
hard gate or charged as a cost, and every rule carries its status in the current code:

| Mark | Meaning |
|---|---|
| ✅ | enforced today (hard, or a cost high enough that the fixtures never violate it) |
| ⚠ | exists only as a soft cost or heuristic; the fixtures still violate it |
| ❌ | absent |

Rule ids: **P** priorities, **G** graph preparation, **L** layering and tiers, **O** ordering,
**X** coordinates, **R** routing, **A** labels and badges, **C** containers, **V** verification.
"MUST" rules are invariants a render may not violate (an anomaly, retried, then `--strict`
fails); "SHOULD" rules are costs the search minimises in the priority order of section 1.

Numbers are in px at the default token scale (`unit` = 8 px; lane = `channel_pitch` 18 px;
port pitch `min_port_pitch` 16 px; stub `stub_clearance` 24 px; border lane 22 px).

---

## 1. Priorities (P): the order every tie is broken in

The empirical ranking (Purchase 1997/2002; Ware 2002; Huang 2010/2014; Marriott 2012;
HOLA 2016) is stable across studies, and it is *not* the order rdg's router weights encode
today. From most to least important for a reader:

| # | Property | Evidence | rdg today |
|---|---|---|---|
| P1 | **Invariants**: nothing drawn through a node, through a foreign container, or over text | all engines treat these as 1000× a crossing (yFiles node crossing 3000, port violation 10000; libavoid cluster crossing 4000) | node ✅, foreign container ⚠ (400, violated 2–8× on big fixtures), text ⚠ |
| P2 | **Crossings on the path being read**, above all crossings at a port, a bend or an arrowhead (adjacent-edge crossings) | Purchase 1997 "by far the most important"; Ware 2002: crossings on the followed path matter, total count much less; yFiles charges an adjacent-edge crossing 7× an ordinary one | crossing 100, near-bend +180 ⚠ (ride-hailing: 3 near a port) |
| P3 | **Continuity**: a route reads as one line: few bends, monotonic in the flow, no detour round the canvas | Ware 2002 (continuity second only to path length); HOLA R7/R8 (bends, long edges disliked) | bends 75 ⚠; no detour rule ❌ (8-bend perimeter loops) |
| P4 | **Label ownership**: a label is nearer its own line than any other by a wide margin, and sits where the reader looks for it (branch labels at the branch, long edges near the source) | Kakoulis & Tollis 1997 "clear graphic association"; ELK label-edge 2 px vs edge-edge 10 px; Schulze 2018 | 4 px beside ✅, foreign line ≥ 12 px soft ⚠, position policy ❌ |
| P5 | **Flow direction**: forward edges run with the flow, back edges are the exception and look like one | dot aesthetic A1; UML study 61 % prefer "arrows going down"; Marriott 2012 orthogonality/collinearity aid recall | against-flow 45 ⚠ |
| P6 | **Separation**: parallel lines a full lane apart; lines clear of node faces and borders | ELK conflict threshold 0.5 × spacing; yFiles node-to-edge 10 px, group-to-edge 10 px; libavoid shape buffer | spread pass ✅, hugging 0.5–2/px ⚠ (budget 58 hugs) |
| P7 | **Compactness, symmetry, alignment** | Purchase 1997 symmetry inconclusive; Marriott 2012 symmetry recalled; HOLA: 2–4× area still preferred when crossings/bends are fewer | aspect-targeted tiers ✅ |

Consequences for the cost model (V2): P1 and the port/bend crossings of P2 become gates, not
weights; a perimeter detour (P3) must cost more than the crossings it avoids; a label that
cannot be owned (P4) is an anomaly, not a tie-break; length (0.1/px) stays the last term.

---

## 2. Vocabulary

- **Flow frame**: `main` along the flow (y in `tb`), `cross` across it. All rules are stated in it.
- **Tier / band**: a row of units across the flow. **Channel**: the gap between two bands.
  **Gutter**: the gap between two units of one band. **Track**: a horizontal run inside a
  channel. **Lane**: a vertical run inside a gutter. Tracks and lanes are a pitch apart.
- **Stub**: the first and last straight leg of a route, ≥ `stub_clearance` long.
- **Foreign container**: a group neither end of the edge belongs to (at any nesting level).
- **Tier span** of an edge: the bands from its source's band to its target's band inclusive,
  extended across the flow to the outer edges of the units in those bands. A leg outside the
  tier span is a **perimeter leg**.
- **Hub**: a node with ≥ 5 incident edges, or ≥ 3 on one face.
- **Collector**: a node whose incident edges come from ≥ 3 different top-level groups and
  carry the same label or style (observability, auth, config).
- **Sink unit**: a node or group with inbound edges only; **source unit**: outbound only.
- **Back edge**: an edge reversed by cycle breaking; it is drawn against the flow.
- **Tight loop**: a pair A→B, B→A.

---

## 3. Graph preparation (G)

**G1 Scale budget (MUST warn).** Let N = nodes, E = edges, D = E/N.
- N ≤ 25 and D ≤ 1.5: one page. 25 < N ≤ 40 or 1.5 < D ≤ 2: `--check` and the render emit a
  warning naming the hubs (G6) and collectors (G7) as the things to split or collapse.
  N > 40 or D > 2 (and the graph is not a dense block): the warning says the diagram will not
  read as a design and should be split into an overview (groups as nodes) plus one diagram
  per group. The render still runs.
- Source: the guide's own 8–25 / split above 35; Mermaid C4 guidance; arc42 D-7.
- Status ✅ (`validate.rs`): `--check` and every render warn above 25 nodes or 1.5 edges
  per node, and more strongly above 40 or 2.0, naming the hubs (degree ≥ 5) and the
  collectors (fed from ≥ 3 groups). Ride-hailing: "38 nodes and 48 edges … hubs: gateway
  (8 arrows), payments (7), trip_svc (7), flink (5); collectors: feature_store".

**G2 Cycle breaking.** Depth-first search in declaration order; the back edge is the one that
returns to a node still on the stack. ✅ (`rdg-graph::break_cycles`). Add: a reversed edge
whose label reads as a forward step (not retry/again/back/loop/< n) is reported with its
ends so the author can reorder. ⚠ (the warning names every reversed arrow with its ends
and label, whatever the label reads).

**G3 Tight loop (A→B and B→A).** Drawn as two legs one lane apart, each entering its target
at its own port, labels on the *outer* side of each (never between the two), arrowheads at
opposite ends of the pair. Never two stacked dashed lines (ride-hailing: trip-events ↔
stream-processor). Source: ELK label rule 3 (Schulze 2018); C4 "split bidirectional lines".
Status ⚠ (spread separates them; no pairing, labels may fall between).

**G4 Multi-edges (same pair, same direction).** Fan out side by side at multiples of the
port pitch, ordered, labels stacked outward from the pair; never merged. Source: dot
(displacement = multiples of nodesep); Mermaid warns they overlap otherwise. Status ⚠.

**G5 Self-loops.** Loop on the node's least populated face, extent = stub + lane, label
outside the apex; nested for several. Source: dot §5.1.3; ELK NORTH/STACKED; yFiles cost 9
for a loop leaving and entering different faces. Status ⚠ (drawn by the legacy fallback).

**G6 Hubs.** A hub's edges are ordered by the cross-flow position of their other end before
ports are assigned (O2); when demand on one face exceeds its capacity `(0.7·len / 16) − 1`
the overflow spills to the adjacent face in cross order; when ≥ 4 in-edges of one style
arrive from one band, they join a **trunk** one lane above the face (junction dots, one
arrowhead) instead of four parallel arrowheads 16 px apart. Source: ELK `mergeEdges`/
hyperedge junctions, yFiles bus routing, Bach 2017 (bundle only by connectivity, never by
proximity). Status: capacity/usage penalties ✅, ordering ⚠, trunks ✅ for both directions when the
other ends share a group (`trunk.rs`: a fan-in bundles into a trunk that keeps the
arrowhead, a fan-out branches off a trunk at the group's border, every branch starting
at a junction dot via `EdgeRoutingPlan::start`). A rung is laid on the first ladder line
clear of every other arrow's parallel leg (within a lane, overlapping ≥ 12 px);
before that, rungs lay on arrows that passed the border at the same depth (healthcare
and video-conferencing had rungs 2 px from other legs; fixing it took the fixtures
from 24 to 16 close pairs and 243 to 236 crossings). Measured on the fan-outs the user
pointed at: ride-hailing's gateway (four `gRPC` arrows into Core platform services) and
fintech's channel BFF now run as one trunk each; ride-hailing crossings 52 → 46, totals
249 → 243. An arrow written with several nodes at one end (`to: [a, b, c]`, `EdgeEnd` in the
schema) is an explicit set: its member edges bundle whatever their number, style,
ports or numbering, from the box round the listed nodes (their obstacle boxes do not
block the ladder), the listed nodes are levelled (`same_rank`) and laid out side by
side with no container, and the label and badge are said once on the trunk
(`EdgeData::set`, `CompiledGraph::sets`; example `fan_arrows`).
Still a ribbon: same-meaning arrows to targets that share *no* group (then
nothing marks where the trunk should split), and a hub's different-meaning arrows,
which rightly stay separate and are only spread a lane apart.

**G7 Collectors.** A collector's N edges with identical label from ≥ 3 members of one group
collapse into one edge from that group's border to the collector, labelled once; the
collector unit sits at the *side* of the tier span of its feeders (a side column), not in
the bottom tier. Source: HOLA R1 (trees and leaves outside the core), ELK
`highDegreeNodes.treatment`, the guide's own "cross-cutting concerns at the edge".
Status ⚠ half done. Bundling ✅ (`trunk.rs`, runs last on the finished routes): three or
more arrows of one meaning (same label, style, line, colour, head; never numbered ones)
from members of one group to one node outside it join a trunk — the shortest member
route leaving by the majority face; each other member is cut at the group's border, drops
a clearance plus one lane per rung past it and runs across to the trunk's line, ending in
a junction dot (SVG circle, draw.io `endArrow=oval` with a `targetPoint`), members nearer
the trunk joining first so no rung crosses another's drop; a rung that would clip a node
leaves that member alone. The plan carries the end as `EdgeRoutingPlan::junction`, which
the path helpers, the canvas and frame shifts, pixel snapping and the own-node check all
honour. Measured over the fixtures: total crossings 262 → 253, marketplace 25 → 18.
Placing the collector unit at the side of its feeders' tier span is not done (it is the
L1 side-column case, which the score settles per diagram).

**G8 Disconnected components.** Laid out separately, packed, 20 px apart, never interleaved.
✅ (fCoSE path).

**G9 Repeated labels.** Identical text on ≥ 3 edges leaving one node, or entering one node,
is drawn once at the shared end (fan label), and the other copies are dropped; identical
protocol labels on *every* edge of a diagram are reported by `--check` ("say it in the
legend or the node"). Status ✅ (`annotate.rs`: the label stays on the arrow in the middle
of the fan by the far ends' cross-flow order, or on a bundle's trunk; the others are in
`EdgeAnnotations::folded`, which both renderers honour — draw.io would otherwise draw the
edge's value itself; `--check` warns when one label sits on ≥ 5 and at least half of the
labelled edges). Ride-hailing's five `gRPC` round the gateway are now one.

---

## 4. Layering and tiers (L)

**L1 Where units sit along the flow.**
- A unit sits one tier below the lowest of its feeders (✅). A pure source sits directly above
  the first unit it feeds (✅). Two units wired both ways share a tier (✅); a cycle
  through three or more drops its lightest link and ranks as a chain (section 51).
- A **sink unit fed from ≥ 3 tiers** (a stores group fed by every service tier) does not go
  to the bottom tier: it becomes a **side column** spanning its feeders' tiers, placed on the
  side that minimises crossings, so every feeder reaches it by a short horizontal run. The
  bottom tier is for sinks fed from the tier above only. Source: HOLA R1; ELK high-degree
  treatment; dot "keep edges short".
  Status ⚠ measured, kept as a scored candidate (`compound.rs`: a top-level unit wired
  to ≥ 3 tiers that only answers its feeders, under 35 % of the area, is laid out
  portrait and hung beside those tiers with a gutter of one lane per arrow; the review
  routes both this and the plain tiering and keeps the better `plan_score`;
  `RDG_SIDE=on|off` forces it). On the five fixtures where a unit qualifies the column
  won once (video-conferencing: detour gone, length −9 %, crossings +4) and lost four
  times (fintech crossings 25 → 51, youtube 5 → 17): with partners spread across a wide
  body, every arrow into the column crosses the vertical arrows between its partner and
  the side. Ride-hailing's ribbon is untouched because its stores are fed by *one*
  top-level unit (Core platform services, four sub-groups), which the unit-level rule
  cannot see into. Next: decide the side and the column's position by counted crossings
  against the routed body, not by the partners' mean, and apply the rule inside a parent
  group as well as at the top level.
- A cross-cutting/collector group (G7) is also a side column. ❌
- A group wired both ways with the tier it feeds and nothing above sits beside that tier ✅
  (round 9).

**L2 Long edges (span ≥ 2 tiers) get a reserved corridor.** For each intermediate band the
edge gets a dummy item (a zero-width column) that takes part in ordering (O1) and widens the
gutter it lands in by one lane; its route is then a straight drop through those gutters with
at most two bends, never a perimeter loop. Source: dot virtual nodes with straightening
weight 8 on virtual–virtual segments ("spaghetti effect" without it); ELK long-edge dummies.
Status ⚠ partly done (`compound.rs`): inside a group every edge spanning ≥ 2 layers is a
chain of zero-width dummies that take part in the median ordering (`order_with_corridors`)
and are re-placed by the settle pass next to what they line up with; at the top level a
long edge gets a corridor slot in every tier it passes, placed by its chain neighbours;
in both the gutter the corridor sits in is the one widened (`corridor_x`). Measured: three
fixtures changed, marketplace's worst route 6 → 3 bends, adtech −4 bends, game backend +1
crossing, totals flat. **Pass-through corridors** are in too (`open_pass_through`, `LayoutResult::corridors`,
`Grid::reserved_v/h`): when a long edge's corridor falls well inside a group of the tier
it passes, that group gets a request at that cross coordinate, places a corridor at it in
every layer, then opens one straight band through all its layers (two clearances plus two
lanes wide, at the rightmost of the layers' gutter bounds, past the title), moving the
items beyond it outward where a layer's gutter is too narrow; units beside a group that
grew move over. The band is handed to the router as a reserved line: a grid line in its
own right, open to foreign edges, and crossing the group's border along it costs what an
own border does. Like side columns it is a bet settled per diagram on the routed result
(`LayoutConfig::pass_through`, `RDG_PASS=on|off`, variants judged on the first review
pass by `plan_score` + 500 per anomaly, the choice kept for the wider retries). Measured
over the 45 fixtures against the step before: total crossings 284 → 262; game backend
41 → 19 (length −16 %), fintech 25 → 21, lakehouse 10 → 9, adtech 9 → 6; healthcare
18 → 21 and ride-hailing 50 → 52 where the score preferred the variant for its other
terms. A group that holds only sub-groups was never settled before this round (its
settle pass returned on an empty node list), which also kept it from opening a lane.
Still open: the tier swap step counts no unit-versus-corridor crossings (only slot
placement sees corridors), and a lane is one straight band per edge, never shared.

**L3 Fold policy.** A strip (≥ 4 tiers, aspect > 2.2) may fold into columns only if
- the number of continuation edges (bottom of column k → top of column k+1) is ≤ 2, and
- they are routed **up the gutter between the two columns**, which is reserved for them
  (width = continuations × lane + 2 × border lane), entering the column head from the top;
  never around the far side of the canvas; and
- labels/badges of a continuation edge sit on its vertical run in that gutter, not on the
  top track.
Otherwise do not fold: a tall page beats three arrows looping round the whole drawing.
Alternative when the author prefers a page: paired on-page connectors (ISO 5807) at the
fold. Source: ISO 5807 connectors; HOLA (compactness is weak against crossings/bends).
Status ✅ (`fold.rs`, `compound.rs`: a strip folds only when no column boundary carries
more than three continuation arrows (`FOLD_MAX_CONTINUATIONS`); each continuation gets a
lane hint at the centre of the gutter between its columns (`LayoutResult::lane_hints`),
which the router makes a grid line and charges 0.6/px for running its long leg a lane or
more away from (`W_OFF_LANE`). Measured: document-approval 3 → 1 crossings and 22 → 13
bends, incident-triage and loan-approval each a bend fewer; on-page connectors as the
alternative are not done.

**L4 Tier width.** A tier is ≤ 2 × its widest unit and ≤ √(2.5 × total area) ✅. Add: a wide
tier directly under a narrow one is re-split so that no edge between them runs further
across the flow than 3 × the wider tier's tallest unit (else L1 side column). ❌

**L5 Cross-flow placement of units.** Units slide toward their connections (4 sweeps ✅),
with labelled edges and multi-edges weighted 2 and edges to hubs weighted 1/degree. ⚠
(unweighted).

**L6 Gap sizing.** Channel height = (deepest pile of turning edges + 1) × lane + labels
crossing it along the flow; gutter width = lanes passing through + 1, × lane, + labels
beside a vertical leg. ✅ (`gaps_for_tracks`, `label_across`, `label_along`). Add the trunk
junction row for hubs (G6) ❌. Source: ELK routing width = (slots + 1) × edge spacing.

**L7 No voids.** Inside a group the content box is at most 1.8 × the sum of its item boxes
(area fill ≥ 55 %); a group that fails is re-packed (inner group under the title row, nodes
in a grid beside it) before anything is routed. A void is where foreign legs and labels end
up and read as members. Status ❌ (ride-hailing "Core platform services" left half; fintech
"Lending" right half, which then hosts `gRPC`/`post` of foreign edges).

---

**L9 A levelling hint cannot contradict the flow.** A `same_rank` list (written, or
made by a fan arrow for its listed nodes) whose members feed one another by a chain
of arrows is ignored, and `--check` says which pair. Only an arrow that pushes its
target down is a link of such a chain: a `constraint: false` arrow between two members
contradicts nothing, and the list holds in every layout (the plain layered layout once
dropped it, and `--check` warned, while the container layout kept it). Before, the levelling chased
itself: the fed member rose to the feeder's rank, the edge pushed it down again, and
so on to the iteration cap, which put a user's data layer in a group of twenty-one
layers, nineteen of them empty, 700 px below everything else (the fan arrow
`app → [affiliate_db, clickhouse]` with `affiliate_db → debezium → clickhouse`
inside). Status ✅ (`compound.rs` `unit_ranks`, `validate.rs`).

## 5. Ordering (O)

**O1 Crossing minimisation** over real nodes *and* long-edge dummies (L2): weighted median
sweep up to 24 iterations keeping the best count, then transpose, ties broken alternately.
Source: dot §3; ELK layer sweep + two-sided greedy switch. Status: median × 3 + transpose
✅ for real nodes, no dummies ❌.

**O2 Port order = neighbour order.** On every face the ports are in the cross-flow order of
the other ends, so no two edges of one node cross within a stub of it. Source: ELK FREE port
ordering by crossing minimisation; yFiles adjacent-edge crossing 7. Status: channel router
✅ (`assign_ports`), grid search ⚠ (only `W_PORT_TAKEN`).

**O3 Group members contiguous** ✅ (by construction). **O4 Same-tier edges run with the
reading direction** ✅.

---

## 6. Coordinates (X)

**X1 Chains straight**: a node with one in and one out edge sits on the line between them;
long-edge corridors are straight. Source: dot priority method (weights 1/2/8); ELK
Brandes–Köpf with the 2020 erratum. Status ⚠ (`straighten_layers`, a lighter heuristic).

**X2 Parent centred over the span of its children** ✅ heuristic.

**X3 Grid**: node centres on the 8 px unit grid, route legs on the lane grid of their
channel/gutter, whole pixels after polish ✅ (`spread::snap`, `snap_to_pixels`).

**X4 Entry at the face centre** unless another port is there or a bend is saved ✅
(`W_OFF_CENTRE`).

---

## 7. Routing (R)

Invariants:

**R1 Never through a node** (MUST) ✅ — obstacle in the search and an anomaly.

**R2 Never through a foreign container** (MUST). The interior of a foreign container is an
obstacle, with one exception: a gutter of it that is a *public corridor* (an edge-free gutter
that reaches from its top border to its bottom border) may be crossed straight through, at
most once, perpendicular to the borders, and costs 160. A lane the layout reserved for a
passing edge (L2 pass-through) is such a corridor by construction and costs no more than an
own border. Crossing a border of an *own*
container happens exactly once per nesting level, perpendicular to it. Source: yFiles
group-node crossing 60 vs edge crossing 1; libavoid cluster crossing 4000; Mermaid treats a
title-band crossing as an error. Status ✅ (`ortho.rs`: a foreign interior is an obstacle
to the search except along its public corridors — grid lines a border lane inside the
box and clear of every member box plus clearance and every inner box plus a border lane;
a relaxed search that only charges for it runs when no route exists, and on the 45
fixtures it never had to). Fintech went from 8 foreign crossings to 0 (crossings 23 → 25,
bends 68 → 77), ride-hailing 4 → 2 and marketplace 2 → 2, the remaining ones being
corridor crossings. Before: `W_FOREIGN_BORDER` 400 was a cost only.

**R3 Clearance** (MUST for runs ≥ 48 px). A leg runs ≥ 24 px (stub clearance) from any node
face it does not end on and ≥ 22 px (border lane) from any container border, unless it is
crossing it. Shorter runs may approach to 12 px. Source: yFiles node-to-edge 10 and
group-to-edge 10 with cost 10 each; ELK edge-node 10. Status ⚠ (0.5/px and 2/px costs;
`border_hugs` budget 58; fintech `PaymentMissed` rides the Core-domains bottom border,
game-backend three lines ride the Platform-services bottom).

**R4 Lane pitch** (MUST). Two legs of different edges that run side by side for ≥ 12 px are
≥ 18 px apart (one lane); for ≥ 160 px, ≥ 27 px. `close_parallels` must be 0 after spread;
if not, the gutter or channel they share is widened by one lane and the layout retried.
Source: ELK conflict threshold 0.5 × edge spacing; libavoid separation constraints.
Status ⚠ (spread ✅, 1–5 close pairs remain on the big fixtures, no retry). Measured (2026-11-26, 45 fixtures): 16 pairs
of legs of different arrows stand under a lane apart, four of them under 10 px; all
are leftovers of the spreading pass, each refused by a box, a border band, a crossing
it would add, or a neighbour pinned at its port. Five changes to the pass were tried
and measured worse or neutral (packing a cluster by the ranges' middles so pinned
stubs can trade places, judging a pending neighbour by its target, applying moves
outward first, a second try at refused moves, counting a leg laid on another as a
crossing): the pass is at a local optimum, and the way past it is the layout (wider
gutters where more legs drop) rather than the pass. A port pitch equal to the lane
(18 px instead of 16) cost 13 crossings and was kept out.

**R5 Stubs and arrowheads** (MUST). First and last legs are straight and ≥ 24 px; no
crossing within 20 px of any port, bend or arrowhead of either route (`crossings_near_bend`
= 0); no bend within 10 px of an arrowhead. Source: yFiles min last segment 10, cost 12,
adjacent-edge crossing 7; Wybrow 2010 (crossings only at the end of a shared run, never at
a connector end); Mermaid flags a bend in the last 10 px. Status ⚠ (`W_CROSS_NEAR_BEND`
180; ride-hailing 3, social 1, hybrid 1 remain).

**R6 Bends.** A route has 0, 2 or 4 bends by structure; 3 only for an L to a side face; a
5th bend is allowed only to clear an obstacle the layout could not move (a title band),
and > 5 is an anomaly that triggers a layout retry, never a drawn result. Source: channel
routing (ELK: bends only where direction changes); Purchase: bends second to crossings.
Status ⚠ (`review.rs`: a searched route with > 5 bends is a `TangledRoute` advisory,
reported on stderr and in `max_bends=` but, since wider spacing never removed one on the
fixtures and chased a worse layout on adtech, it does not drive the retry nor fail
`--strict` until L1/L2 give the retry something to do; fintech still has an 8-bend route,
incident-triage a 7-bend one).

**R7 Monotonic flow** (SHOULD, cost ≥ a crossing). A forward edge has no leg running against
the flow except a final approach ≤ 24 px into a side face. A back edge has exactly one
against-flow run. Source: yFiles monotonic path restriction (cost 14); dot A1.
Status ⚠ (`W_AGAINST_FLOW` 45 < one crossing).

**R8 No perimeter detours** (MUST). A route stays inside its tier span, extended by one lane
on each side; it may leave it only when it is a back edge or a fold continuation (L3), and
then by the side nearest both its ends, at most one lane beyond the outermost unit of the
tiers it passes. Detour ratio = route length ÷ Manhattan distance of its ports ≤ 2.5;
above that the route is an anomaly (a layout problem: L1/L2/L7) and the layout is retried,
not the route. Source: HOLA R8 (long edges disliked), dot A3 (short edges), Bach 2017
(a ribbon of parallel lines cannot be followed). Status ⚠ (`review.rs`: ratio > 2.5 with
excess > 160 px is a `Detour` advisory, counted in `detours=` and charged 200 per route in
the router-choice score; advisory for the same reason as R6 — the fix is L1/L2/L7, not
spacing. Three fixtures carry one each: adtech `openrtb_gw → ssp`, video-conferencing
`transcoder → recordings`, and ride-hailing's margin ribbon reads as 0 detours because
each line's ports really are that far apart, which is the L1 sink-column case).

**R9 Ports and faces.** Forward edge: leaves the face toward the target in the flow frame
(bottom for a lower tier, side for the same tier), enters the top face; the port along the
face follows O2; start and end markers are never entered under their caption ✅ (section
112), icon nodes only at a price (`W_UNDER_LABEL`). A
face holds at most `capacity` ports 16 px apart; past that, spill to the adjacent face in
order ✅; a trunk when G6 applies ❌. Decisions take arrows only at their corners ✅; the
`yes`/main branch continues down, the exception branch leaves a side corner (flowchart
convention) ⚠ (not enforced).

**R10 Tight loops**: see G3. **R11 Back edges**: leave the source's side face nearest the
target column, run up the nearest gutter, enter the target's side face; they enter a *top*
face only when the target is a column head (fold). Source: yFiles back-loop routing; ELK
feedback edges "routed around the nodes" nearest the target. Status: channel router ✅
(`Kind::Up`), grid search ⚠ (social-graph loops over the top row).

**R12 Shared corridors keep one order**: edges sharing a track or lane are ordered by where
they leave the corridor, so a crossing occurs only at the end of the shared run (Wybrow
2010, Theorem 3; ELK slot dependency graph, crossing penalty 16 vs conflict 1). ✅ in both
routers (`nudge`, `pack_lanes`, `assign_tracks`).

**R17 Sibling forks turn on one line.** Two arrows that leave one face of a node (or
arrive at one) along its normal and then turn *opposite* ways turn at the same depth,
the way a person draws a fork: one bar across, branches off it. Arrows turning the
*same* way keep their own lanes (R4). Only turns within two lanes of each other count;
further apart they are in different channels for a reason. The nearer turn moves out
to the farther one's line, never inward, never past its next bend (a clearance before
the leg beyond), never onto a node, never within a lane of another arrow's parallel
leg, and never into more crossings than it had. Source: HOLA (aligned edge segments
read as one structure), Purchase 2002 (orthogonality and alignment). Status ✅
(`siblings.rs`, run after `spread` in `routing.rs`; `siblings=u/p` on the spacing
line). Measured: 26 of 49 same-channel sibling pairs aligned, every fixture's crossings,
bends and length unchanged (totals 243 → 243); the 23 left are blocked by one of the
guards. An unbounded version that moved to any partner's depth moved turns hundreds of
px and cost 7 crossings, hence the two-lane bound.

**R3a Off the border band.** A leg that runs along a group border within a border
lane (1.25 lanes) and is not on it is moved off, to the band's edge on its own side,
by the spread pass — the other passes only ever moved legs to part a close pair, so a
hugging leg stayed. Measured on the fixtures: hugs 35 → 27 (the rest are end legs or
legs pinned by their own bends), close pairs 20 → 18, crossings 254 → 251. Status ✅
(`spread.rs`, `hug_target`).

**R4a A jog moves as one leg.** Two legs of one arrow on the same axis joined by a jog
shorter than a readable one (under `polish_min_jog`, 24 px) are one leg to the spread
pass: it moves both together within both ranges, so parting a close pair cannot leave
half of a jogged arrow behind (the Slack/ClickHouse pair at 4 px for 322 px was one
leg of a 19 px jog whose other half was pinned by its own bend). Measured on the
fixtures: crossings 251 → 241, hugs 27 → 24, close pairs 18 → 20 (two new pairs at a
lane less a pixel). Status ✅ (`spread.rs` `Leg::k2`).

**R18 Two arrows never run as one line past a bend.** Two legs that meet at a *port*
(a fork out of one port, a join into one) share a line on purpose; two that meet at a
*bend* do not, however they got there (two arrows that cross, turn at the same point
and run on together are the worst close pair there is). The spread pass and the review
excuse a shared point only when it is a port, and a leg lying on another's counts as a
crossing it already has, so lifting it off may cost one. Measured: the shared-bend
overlaps on ride-hailing and the social graph are gone; close pairs 19 → 20 under the
wider definition, crossings flat. Status ✅ (`spread.rs` `alongside`, `review.rs`).

**R19 Ladders.** A fan arrow's branches leave its trunk on rungs one lane apart,
starting one clearance past the face they leave: the box of the group the listed
nodes share (and the other end does not), else the box round the listed nodes, else
— when those stand apart or leave their box by different faces — the shared node's
own face, so the arrow leaves (or reaches) that node as one line and branches a
clearance out. A rung takes, of the lines within the ladder's room, the first not
crowded that crosses the fewest other arrows with its drop and rung (not merely the
first free one); it keeps a lane from other arrows' legs and a border lane from
group borders; a trunk or member that turns before the ladder has its bend pushed
out when the leg beyond stays clear; the rank gap reserves a track per member. Before,
rungs lay 5 px from the border of the group round the listed nodes (6 hugs on one
diagram), and a set whose targets stood apart was drawn as separate arrows. Status ✅
(`trunk.rs` `fan_at_shared`, `extend_trunk`, `crowded_by`; `gaps.rs`).

**R20 Tracks in the gaps.** Every interior leg of a search-routed arrow that lies in
a gap between rows (horizontal legs) or between columns (vertical legs) takes a
track: the legs of one gap are ordered so that the connectors rising and falling from
them cross least (a leg goes above another when that crosses less, legs of one arrow
keep their order), packed into as few tracks as their overlaps allow, and the tracks
are spaced a pitch apart about the gap's middle, a clearance off the rows. A gap's
moves stand only when they add no crossing over the drawing. Runs before the spread
pass, which keeps the leftovers (end legs, border bands, jogs). Measured on the
fixtures with the quality retry (V5): crossings 241 → 242, close pairs 20 → 18, hugs
24 → 25, bends 1000 → 1003; alone it cost 8 crossings, all on video-conferencing,
because it fixed the overlap that had been forcing a wider retry (see V5). What it
buys is not in the numbers: the arrows crossing a gap run on shared lines instead of
each at its own height (youtube's API layer). Status ✅ (`tracks.rs`,
`RDG_TRACKS=off`, `RDG_DEBUG_TRACKS=1`). Section 13 step 2; step 1 (ports by rule)
can follow once the channel router consumes the same tracks.

**R13 Crossings are 90°** by construction ✅; **crossings per route ≤ 3**, else the route is
an anomaly ❌ (not measured per route).

**R14 Line jumps are the last resort.** When a diagram still has ≥ 10 crossings after
layout and routing, horizontal legs jump (arc, width 10, height 5) over vertical ones,
always in that direction, in both renderers. Source: yFiles BridgeManager (horizontal over
vertical), draw.io `jumpStyle`. Status ✅ (`routing::JUMPS_FROM_CROSSINGS` = 10; SVG:
`path.rs` hops a horizontal leg over every crossing vertical one with a 5 px half
circle, sweeping with the direction of travel; draw.io: `jumpStyle=arc` on every edge
under the same rule or the theme's `edge.line_jumps`). Ride-hailing draws 47 hops.

**R15 Determinism** ✅ (declaration order everywhere; no hash-map iteration reaches output).

**R16 Router composition.** The structural router (channels) plans every edge it can; the
grid search plans only the rest *with the structural plan's ports and lanes reserved*; the
choice is per edge, not per diagram. Status ✅ as a third candidate (`channels::
route_channels_partial` keeps the plans that stood and counts the rest;
`ortho::route_orthogonal_with` seeds the search's occupancy with those plans' cells, bends
and ports and routes only the rest; `plan_all_edge_routes` scores channels, composite and
search and keeps the best, `RDG_ROUTER=composite` forces it). Measured: the channel router
places 48 of 48 ride-hailing edges but one failed check used to send the whole diagram to
the search; across the 54 router choices on the fixtures the composite now wins 3,
channels 5, search 46 — the search still scores best on most big diagrams because its
plans have fewer bends and shorter length, which the score weighs after crossings.

---

## 8. Labels and badges (A)

**A1 Ownership** (MUST). Let g be the gap between the label box and its own line (4 px
beside, or 0 on the line with a knock-out). Every other line is ≥ g + 18 px (one lane
further than the own line) from the box, and the label box lies within the perpendicular
band of its own leg. A sibling arrow on the far side of the own line one port pitch away
therefore passes; a line on the label's own side within a lane does not.
Status ✅ as a cost (another line inside the band costs 8/px, fading with distance) and as
a report: `RDG_DEBUG_SPACING` prints `labels: floating=N` with one line per violation.
Still floating on the fixtures after this (14 of ~450 labels): hub fan-ins where three
arrows share one face (fintech `post entry`), and parallel pairs with no room on either
side; those are G6/R4 work, not label work. A label
that cannot satisfy this anywhere on its edge is an anomaly (A7 applies). Source: ELK
label-edge 2 vs edge-edge 10 (≥ 1:5), Schulze 2018 ("noticeably smaller"); Kakoulis &
Tollis "a label that floats between edges". Before this round: `W_NEAR_LINE` 4/px over a flat 12 px band, so a label 4 px from one
line and 14 px from the next cost nothing extra.

**A2 No overlap** (MUST). The label box, padded 2 px, overlaps no node, title, border, other
label, badge or foreign line. Status ⚠ (costs 60/px², 80/px, 30/px; healthcare `ResultReady`
sits on the Stores border).

**A3 Position along the edge** (the rule that fixes the floating `gRPC`s). Candidates in
order; the first that satisfies A1–A2 wins, later ones only break ties:
1. **Branch labels** (edge leaving a decision/choice, or a state transition): on the first
   leg, within 24 px of the exit corner, on the outer side of the branch. Source: BPMN
   Method & Style, UML guards, ELK TAIL_LAYER for transitions.
2. **Tail position**: on the first straight leg after the stub, within one node height of
   the source; this is where a reader following the arrow starts.
3. **Longest straight leg inside the tier span** (section 2), nearer the source on ties.
4. **Head position**: the last leg, before the arrowhead clearance.
Never on a perimeter leg (R8), never inside a foreign container, never on a leg that is a
shared corridor with ≥ 2 other edges. Source: Kakoulis & Tollis preference "closer to the
source"; Schulze 2018 (median-layer labels make users "search a large area"); Graphviz
head/tail labels. Status ✅ (`annotate.rs`: 0.15/px drift from the source, branch labels within 40 px of the
corner or of the end of the stub the branches share, +600 on a leg outside the two nodes'
box, +300 inside a foreign container). Before: longest leg anywhere + 0.03/px drift, which
is why `gRPC`/`verify`/`report`/`sessions` sat 500–1000 px from both ends. Repeated
labels now cluster at their shared source (five `gRPC` round the gateway): G9 is next.

**A4 Side.** One consistent side per orientation (above a horizontal leg, right of a
vertical one) ✅; for a tight loop or two parallel legs, the outer sides, never between ✅
(the ownership cost fades with distance, so the side further from the other line wins;
unit test `a_label_between_two_parallel_arrows_moves_to_the_outer_side`); the outermost
edge of a run puts its label outside the run ✅ (same mechanism). Source: ELK
side-selection rules 1–3.

**A5 Short edges.** Edge shorter than label + 2 stubs: the label goes on the line (knock-out,
one line of text) ✅, or the gap between the ranks is widened for it at layout time ✅ (`lr`
only — `tb` relies on the label standing beside the vertical leg, which needs gutter width:
✅ `label_across`).

**A6 Knock-out.** Every label and badge has a plate in the canvas colour, 2 px pad ✅ both
renderers. Source: Schulze 2018 (on-edge labels with background rank highest); Imhof halos.

**A7 Leader line.** When no candidate within 40 px of the edge satisfies A1–A2, the label is
placed in the nearest whitespace and a 1 px leader joins it to its leg's midpoint. Source:
Graphviz `decorate=true`. Status ✅ (`annotate.rs`: candidate gaps of 16, 28 and 40 px at
rising prices, `LabelSpot::leader` from 16 px; a leader label's ownership band is one lane,
since the leader is the ownership; SVG draws a 0.8 px line from the anchor to the nearest
point of the box, draw.io a thin edge cell `<edge>_leader` between those points). Thirteen
labels across the fixtures take a leader; floating labels went from 12 to 11.

**A8 Repeated labels**: see G9 ❌.

**A9 Badges.** A flow number sits beside its arrow's first stretch, as near the source
as the scene allows (drift 0.6/px, up to 600 px down a crowded arrow), on the right hand
of travel so the label takes the other side; never on a node (8 px of air, so it never
touches a corner), a title, a line, a label or another badge; nearer its own line than
any other by 6 px, and clear of every other arrow's head and tail (a number beside an
arrowhead reads as that arrow's); badges of arrows leaving one face of one node line up
at one distance on one side; when both sides of the arrow are taken for its whole reach
(three arrows a port pitch apart off a logo) the badge sits on its own line, on a
straight stretch, its plate hiding the line. An arrow of 600 px or more carries a
second badge at 0.8 size before its arrowhead, so the number can be read at the far
end too. Source: BPMN tooling (numbers on the line), Bertin (a mark belongs to the
nearest line). Status ✅ (`annotate.rs`: `BADGE_NODE_AIR`, `BADGE_OWN_MARGIN`,
`END_ZONE`, `W_BADGE_FAN`, `BADGE_REACH`, `BADGE_ON_LINE`, `END_BADGE_FROM`,
`EdgeAnnotations::end_badges`; both renderers draw the end badge). Before: within
96 px of the source whatever stood there, 2 px from boxes (badges touched corners in
loan and swiggy), and adtech's 15 sat on the arrowhead of 25 beside events.

**A10 Labels are reserved in layout.** A labelled edge widens the gutter/channel it uses by
its label's extent ✅ partial (L6); a dummy that takes part in ordering ❌ (L2).

**A11 Distance from bends and heads.** ≥ 10 px from a bend ✅ (was 2 px), ≥ 14 px from
the arrowhead ✅.

**A12 Wrapping**: ≤ 22 characters per line, ≤ 2 lines; on-line labels are one line ✅.

**A13 Colour is never the only cue**: a dashed orange label beside a dashed orange line is
still subject to A1 ✅ (A1 applies to all).

---

## 9. Containers (C)

**C0 Room under the title.** A group's content sits a flat padding from its box on
every side. A node in the top layer that an arrow enters from above must offer that
arrow an entry past the title text (a stub beyond its end): the content is shifted
right by no more than that — the far port of a card (ports span the middle 84 % of a
face), the far edge of a tile's or logo's mark — and the routers keep off the title.
Before, the node's *whole* face had to clear the title, which left 100–240 px of
empty room left of the content under every long title (k8s: 239 px of padding on the
left of a 221 px content, 32 on the right). The old rule stays as a bet settled on the
*final* result (`LayoutConfig::tight_titles = false`, `RDG_TITLES=wide|tight`): the
whole review runs tight and wide, and the result with the lower plan score plus
anomalies plus 2 points per px of room under titles wins (judging on the first pass
alone was blind to the retries, which turned tighter boxes into crossings). Measured
on the fixtures: room under titles 3981 → 2619 px for crossings 241 → 246; at 3
points per px it would be 1599 px for 252 crossings and seven more close pairs. The
worst shift left, 157 px, is a tile under a long title, which cannot do better without
routing round the title. Status ✅ (`compound.rs` `title_reach`, `review.rs`
`W_TITLE_ROOM`).
(Since section 65 the bet is judged on the compacted, finished drawings at 1 point
per px of room; the numbers above are the 2026-12-03 basis.)

**C1 Padding and title**: 32 px sides, title band is an obstacle and no arrow passes through
it ✅. **C2 Border crossings**: once per level, perpendicular (R2/R3) ⚠. **C3 Group-level
edges**: ≥ 3 members of a group to one outside node collapse to a border edge (G7) ❌.
**C4 Inner group placement**: an inner group is one item of its parent's layers and the
parent's remaining items fill around it; L7 bounds the void ❌. **C5 Title clear of arrows**
✅. **C6 Foreign legs and labels never inside a container** (R2, A3) ⚠.

---

## 10. Verification (V)

**V1 Gates** (anomaly → retry with wider spacing → `--strict` fails). Today: node overlap,
edge through node, label overflow, extreme aspect, congested corridor, overlapping paths,
excessive bend (non-searched routes only), through own node. **Advisories** (reported,
not retried, not failed on, because only a layout change can clear them): `Detour` (R8)
and `TangledRoute` (R6) ✅. Still to add as gates: hug ≥ 48 px (R3), close pair (R4),
crossing within 20 px of a port/bend (R5), label ownership (A1), label overlap (A2) ❌;
foreign crossing (R2) is now prevented at the source instead.

**V2 Score** (used to pick between candidate plans). Re-weight to section 1: gates first;
then crossings 100, adjacent/near-port crossings 300 (not 70 — they are the worst kind, not
a milder one), perimeter detour 200 per route, bends 40, against-flow legs 50, border hugs
40 per 48 px, off-centre 20, close pairs 100, length 0.1/px. ⚠

**V3 Per-diagram ceilings** (relative to size, reported in `--format json`): crossings ≤
0.5 E, bends ≤ 2 E, max bends per route ≤ 5, close = 0, foreign = 0, near_bend = 0, label
ownership violations = 0, routes with detour ratio > 2.5 = 0. The fixed fixture budgets in
`crates/rdg-cli/tests/cli.rs` (crossings 300, near-bend 14, hugs 58 over 49 fixtures) stay
as regression guards. ✅ (`report.rs`: a `quality` object in the JSON with every measure,
its ceiling and the `exceeded` list; in text mode one `ℹ quality:` line when any ceiling
is exceeded. Fintech today: crossings 21 of 18 allowed, max bends 6, 3 close pairs,
2 foreign crossings, 2 floating labels.)

**V4 `--check` scale report** (G1, G6, G7, G9): node and edge counts against the budget,
the hubs by degree, the collectors, repeated labels. ✅ (G1's warning plus the
repeated-label warning; both on `--check` and on every render).

---

**V5 Retries are quality-driven too.** The review widens the spacing and retries on
anomalies only; a pass that comes back clean but over its crossing ceiling (more than
half the edge count) gets one wider try, kept when it judges better (plan score plus
anomalies). Found when the track pass removed an overlap on video-conferencing and the
clean first pass kept 19 crossings where the forced wider retry had reached 12. Status
✅ (`review.rs`, `RDG_NO_QUALITY_RETRY=1`).

## 11. Edge-case catalogue

Each case names the symptom seen in a bundled fixture (rendered at 6ccd100), the rules that
cover it and the current status.

| # | Case | Symptom (fixture) | Rules | Status |
|---|---|---|---|---|
| 1 | Fold continuation edges | 3 arrows loop round the far side of the canvas and converge on one top face (loan_approval 8/9/10; incident_triage page_lead→bridge, attach→close, ticket→close) | L3, R8, R11, A9 | ⚠ |
| 2 | Sink group fed from ≥ 3 tiers | stores at bottom right; five 1500 px verticals on the right margin (ride_hailing); `ledger`/`customers` (fintech) | L1 side column, R8, G6 | ❌ (layout); routes no longer cut containers on the way) |
| 3 | Collector node (observability, ML, auth) | `traces` ×3, `metrics`, `score`, `features` from everywhere to the bottom tier (ride_hailing, marketplace) | G7, L1 | ❌ |
| 4 | Long edge spanning ≥ 2 tiers | routed round the outside with 6–8 bends (`idp → customer_db`, fintech `channel BFF → accounts`) | L2, R6, R8 | ⚠ reported (`TangledRoute`/`Detour` advisories); layout fix pending |
| 5 | Back edge | loops over the top row and enters a top face (social_graph; incident_triage `escalate → ack`) | R11, R7 | ⚠ |
| 6 | Tight loop A↔B | two stacked dashed lines, heads at both ends (ride_hailing trip-events ↔ stream-processor / trip-service) | G3, A4 | ⚠ |
| 7 | Multi-edge same direction | — (not in fixtures; would overlap) | G4 | ⚠ |
| 8 | Self-loop | learning_platform `categories → categories` 13 px from its neighbour | G5, R4 | ⚠ |
| 9 | Hub fan-in beyond face capacity | ledger-service: 3 heads within 40 px on the right face + top + left (fintech); `trips`/`ehr` 4–6 heads | G6, O2, R9 | ⚠ (trunk ❌) |
| 10 | Identical labels near each other | `gRPC` ×5, `HTTPS` ×4, `WebSocket` ×3, `traces` ×3, `conform` ×2 | G9, A8 | ❌ |
| 11 | Label on a perimeter leg | `gRPC`, `verify`, `report`, `sessions`, `features`, `parquet`, `SIP`, `results`, `match events`, `write back` 500–1000 px from both ends | A3, R8 | ✅ labels (routes still loop: R8 ❌) |
| 12 | Label between parallel lines | right-margin ribbon (ride_hailing): label 4 px from one line, 14 px from the next | A1, A4, R4 | ✅ labels, ⚠ where no side has room |
| 13 | Label on a short edge | handled: on-line or gap widened | A5 | ✅ |
| 14 | Label at a bend | 2 px inside the segment was allowed | A11 | ✅ (10 px) |
| 15 | Label at a crossing | soft cost only | A2 | ⚠ |
| 16 | Label over a container border | `ResultReady`/`reports` near the Stores border (healthcare) | A2, C6 | ⚠ |
| 17 | Label (or foreign leg) in a container void | `gRPC`, `post` inside the empty half of Lending (fintech) | L7, R2, A3 | ✅ legs and labels kept out (R2, A3); the void itself remains (L7 ❌) |
| 18 | Decision branch label away from the diamond | `no` placed after the bend 100 px below Known issue?; `yes` on the far side of a loop (incident_triage) | A3.1, R9 | ✅ (within 40 px of the corner, or of the shared stub's end) |
| 19 | Decision with ≥ 4 branches | — | R9, guide (chain decisions) | ⚠ |
| 20 | Edge must leave a container by the side away from its target | gateway edges out of Edge group sideways then round (marketplace API Gateway → catalog) | R7, `W_BACK_EXIT` | ⚠ |
| 21 | Edge between two sub-groups inside one parent | runs cut between Payments and Lending inside Core domains (fintech) and read as members | R2 (own container), L7, R3 | ✅ sibling sub-groups are foreign and now obstacles |
| 22 | Same-tier groups wired both ways | Commerce ↔ Fulfilment: long horizontal runs at several y (marketplace) | O4, R12, L5 | ⚠ |
| 23 | Wide tier under a narrow tier | four groups in the bottom tier (ride_hailing) force 1000 px horizontal runs | L4, L1 | ❌ |
| 24 | Void inside a group | Core platform services left half empty (ride_hailing), Lending right half (fintech) | L7 | ❌ |
| 25 | Disconnected components | — | G8 | ✅ |
| 26 | Dense graph (E > 2 N) | √n block, every back edge loops outside (social_graph) | G1 warning, R11, R14 jumps | ⚠ |
| 27 | Left-to-right diagram, labels along the flow | lakehouse: fine; `write back` on a 1200 px return | A3, L3 (no lr fold ✅) | ⚠ |
| 28 | Arrowhead hidden by a crossing line | not seen, cost only | R5 | ⚠ |
| 29 | Bends of different routes stacking at one x/y | prevented by lane grid + spread | X3, R4 | ✅ |
| 30 | Entering against the flow after a loop | `Player auth → players` enters from the right after circling (game_backend) | R7, R11 | ⚠ |
| 31 | Ribbon of ≥ 3 parallel lines on a margin | ride_hailing right margin; game_backend bottom | R8, L1, G6 | ❌ |
| 32 | Diagram above the budget | all six worst fixtures (32–49 nodes) | G1, V4 | ❌ |
| 33 | Cycle broken at the wrong edge (author order) | not in fixtures; reported generically only | G2 | ⚠ |
| 34 | Router falls back wholesale | every big fixture goes to the grid search | R16 | ❌ |
| 35 | Hugging a border for a long run | `PaymentMissed` along Core-domains bottom (fintech); three lines along Platform-services bottom (game_backend) | R3 | ⚠ |
| 36 | Crossing at a port | ride_hailing 3, social 1, hybrid 1 | R5, O2 | ⚠ |

---

## 12. Where the implementation stands, and what to do first

The pipeline today: `rdg-layout` (longest-path ranks, median + transpose, chain
straightening, compound tiers, fold) → `routing::plan_all_edge_routes` (channel router or
grid search, chosen per diagram by `spacing_metrics`; then `spread`, `polish`) →
`annotate::place_edge_annotations` (labels and badges scored against the finished routes) →
`review` (anomalies, retry with `retry_spacing_factor`). The big diagrams fail because
everything that keeps a route readable is a *cost* inside a 12-term grid search, labels are
placed *after* routing with "longest leg" as their preference, and the layout never reserves
corridors for long edges, sinks or collectors — so the search is left to thread 40 edges
through a layout with no room, and does it by going round the outside.

Order of work, by reader impact per change:

1. **Label policy (A1 cost + report, A3 order, A4 pairs, A11)** — done in this round
   (`annotate.rs`, `main.rs`): routes unchanged on every fixture, labels moved to their
   sources and decision corners; 14 labels still float, all at hub fan-ins or parallel
   pairs. A1 as a hard gate (anomaly + retry) and A7 leader lines remain.
2. **Foreign interiors as obstacles, detour and tangled-route advisories (R2, R8, R6)** —
   done in this round (`ortho.rs`, `review.rs`, `routing.rs` score): foreign crossings
   gone except through public corridors; detours and > 5-bend routes reported as
   advisories and charged in the router choice. Making them retry-driving gates waits
   for step 3, which is the only thing that can clear them.
3. **Sinks and collectors as side columns, long-edge dummies (L1, L2, G7, O1)** —
   side columns done as a scored candidate (`compound.rs`, `review.rs`): wins on one of
   five fixtures where it applies; see L1 for why and what to try next. Long-edge
   corridors done between units, inside groups and straight through foreign groups
   (reserved lanes the router honours), each a scored candidate; total crossings on the
   fixtures 284 → 262. Collectors (G7) remain.
4. **Hub trunks and repeated-label folding (G6, G9, A8)** — done for collectors (G7
   bundles, fan-in and fan-out: `trunk.rs`) and fan labels (G9: `annotate.rs`,
   `validate.rs`); a trunk for same-meaning arrows whose other ends share no group
   remains.
5. **Fold continuation in the inter-column gutter, or no fold (L3)** — done (lane hints
   from `fold.rs` and `compound.rs`, `W_OFF_LANE` in `ortho.rs`, at most three
   continuations per boundary).
6. **Scale report and relative ceilings (G1, V3, V4)** — done (`validate.rs` scale
   warning with hubs and collectors, `report::Quality` in the JSON and a text note).
7. **Per-edge router composition (R16)**, **line jumps (R14)** and **leader lines (A7)** —
   done; all three are measured as modest (the composite wins 3 of 54 choices, jumps and
   leaders change no metric but what a reader can tell apart).
16. **Tracks for the search router (R20) and quality retries (V5)** — done, section 13
   step 2 in its first form: tracks assigned per gap after the search, before
   spreading; a clean pass over its crossing ceiling gets a wider try.
15. **User feedback round three (R4a, R19, R9)** — done: a jogged arrow moves as one
   leg; a rung is placed by fewest crossings. Not done: arrow 4 of the user's diagram
   entering the app from the left as an L costs a crossing with arrow 3, which the
   search weighs above the Z's two bends (measured: 3 → 5 crossings with the left
   face pinned); the face weights stay until a wider measure says otherwise.
14. **User feedback round two (R3, R18, R19)** — done: ladders clear of borders and
   with a source-side fallback and pushed-out trunks; shared-bend overlaps counted
   and lifted; legs hugging a group border moved off the band by the spread pass.
13. **Contradictory levelling (L9)** — done: a `same_rank` list with a path inside
   is ignored and reported, instead of stretching a group by nineteen empty layers.
12. **Room under group titles (C0)** — done: a fed node needs one entry past the
   title, not its whole face; the old rule is a judged variant.
11. **Fan arrows (G6, schema)** — done: `from`/`to` lists on one end make an explicit
   set, bundled unconditionally, levelled, label and badge once.
10. **Flow-number badges (A9)** — done: ownership, node air, foreign arrow ends,
   fan alignment, on-line fallback, far-end badge on long arrows.
9. **Close parallels after v1.4.0 (R4, G6)** — the user saw arrows of different
   types running a few px apart in the released version; measured, the new trunk
   rungs were the cause (laid at a fixed depth over whatever arrow passed there), and
   rungs now keep a lane from other legs. The spreading pass's own leftovers (16 pairs
   on 45 fixtures) resisted five measured changes; see R4.
8. **Hub feedback round (G6 fan-out trunks, R17 sibling forks)** — done; fan-out
   trunks measured 249 → 243, sibling-fork alignment metric-neutral. Z-jogs: the
   off-centre port on the nearest face already exists (overlap ports in `routing.rs`);
   the jogs that remain come from tile marks in neighbouring columns not lining up,
   which is a layout matter (X), not a routing one.

Measure every step with `RDG_DEBUG_SPACING=1` over the 45 fixtures (`crossings`,
`near_bend`, `bends`, `zigzags`, `foreign`, `close`, `border_hugs`), plus the new per-route
detour ratio and per-label ownership margin, and look at ride_hailing, fintech, marketplace,
game_backend, healthcare and loan_approval before and after.

---

## 13. Where the approach itself has gaps

Written after three rounds of the user's feedback on a 20-node, 6-group diagram. Every
defect they pointed at was real, and each fix was local: a rule added to one pass.
The defects keep coming because of how the passes relate, not because a rule is
missing. The gaps, with the evidence from this session, then what would close them.

**Gap 1: a chain of passes, each blind to the next.** Layout → per-edge search →
spread → sibling turns → bundling → annotation → review → polish, each fixing what it
can see and freezing it for the next. Evidence: bundling runs after spreading, so a
rung lands on a stub the spread left there (the app's fan could not form because the
Slack arrow turns 22 px past the face, exactly where the rungs go); the spread cannot
part two legs because the search pinned their ports and bends (the 4 px pair);
polish removes jogs the spread would have moved as one; the review judged side
columns and pass-through on the first pass while the retries changed the result (the
title bet now judges the final result; the other two still judge pass one). Five
measured attempts to improve the spread pass were worse because the pass is at a
local optimum of a problem it should not own.

**Gap 2: no track model in the search router.** The channel router shares tracks out
by the classic rule (a leg gets the track that keeps the order its arrows carry on);
the search has grid lines wherever ports and lanes happen to fall and a soft charge
for sharing one. Lanes are emergent, which is why a spreading pass exists at all, and
why the layout's reserved tracks (`gaps_for_tracks`) are reserved by the layout and
never consumed by the search. The search wins the scoring on every big fixture (46
of 54 choices), so the diagrams the user cares about are the ones without tracks.

**Gap 3: faces and ports are chosen per edge, by cost, at search time.** Each arrow
picks its faces alone, with crossings at 100, a bend at 75 and a side face at 5 to 8.
That is why arrow 4 takes a Z into a crowded top face instead of an L into the free
left face: the L crosses arrow 3 once, and one crossing outweighs the two bends —
but arrow 3 would not be there if the node's ports had been assigned together.
ELK, yFiles and libavoid assign a node's ports as one step before routing: faces by
the direction to the other end and the flow, capacity per face, order along a face
by the other end's cross-flow position (no crossing at the face by construction),
and only then route between fixed ports.

**Gap 4: nothing owns the space round a node.** A node's clearance band is an
obstacle inflation and nothing more; any arrow may turn inside it. The user's
"cleaner node surroundings" is this: stubs, hooks and branches of other arrows
inside the band where a node's own arrows need to leave and join. A port zone (the
clearance band belongs to the node's own arrows; a foreign leg may cross it only
straight through) is a rule, not a weight.

**Gap 5: bundles are assembled after routing, not routed.** A trunk and its branches
are independent routes merged by cutting and re-joining, so the ladder depends on
what every member's route happened to do past the face, and on what else got there
first. Fan arrows are a first-class element in the schema now; they should be
routed as one: route the trunk, then route each branch from its junction.

**Gap 6: what is not measured is not optimised.** The quality report counts
crossings, bends, close pairs, foreign crossings, detours and floating labels; the
things the user sees are also hooks (a Z whose offset is under a lane), stubs
shorter than a clearance, foreign legs in a node's band, ladders that failed, a
branch point within a bend's reach of a crossing, and arrows entering a face from
the side the flow does not expect. Border hugs were 34 on the fixtures for weeks
because no one looked at the number.

**What would close them, in order of leverage.**

1. *Port assignment as a stage* (Gap 3, Gap 4): one pass over nodes, before any
   routing, giving every edge its faces and port order, and reserving each node's
   band for its own stubs. Both routers then route between fixed ports. This is the
   single change that decides cases like arrow 4 by rule.
2. *Tracks in the search* (Gap 2): after the search finds each route's corridor
   sequence, assign tracks per channel globally, the way the channel router does;
   retire the spread pass to a check. The layout's reserved tracks become the
   search's lines.
3. *Route bundles as bundles* (Gap 5): trunk first, branches from junctions, with
   the ladder's room reserved in the rank gap (already) and in the port zone.
4. *Judge every bet on the final result* (Gap 1): side columns and pass-through
   the way titles are judged now, as whole pipelines compared at the end.
5. *Measure the rest* (Gap 6): hooks, short stubs, band intrusions, failed ladders,
   branch points near crossings, in `quality` and in the spacing line, with the
   per-fixture before/after table this document already uses.

Each step is a few days, each measurable on the 46 fixtures, and the first two
remove more code than they add.

**Step 1, first attempt, measured (2026-11-26).** A port plan as a pass in front of
the search: forward edges' faces by rule (an L into the side facing the source when
the target lies beyond the source's side, else the flow faces), capacity per face
with spill to the sides, ports ordered along each face by the other end's position
and spaced a pitch apart, the search then restricted to the planned pins. On the 46
fixtures (crossings / close pairs / hugs / bends): without the plan 241 / 20 / 24 /
1000; with it 301 / 38 / 28 / 1259; faces only, positions free, 337 / 49 / 27 /
1155; flow faces only with capacity spill, 321 / 42 / 33 / 1231. The search's
freedom to take an off-centre port, and a side face when its cost says so, does real
work against obstacles and crossings that a rule laid down beforehand cannot see.
Removed. A pass untangling ports after routing (two arrows whose routes cross right
outside their face trading ports) was tried next and never fired: the fixtures carry
7 near-port crossings in all, because the search already charges 180 for one within
a bend's reach of a port. Removed too. Step 1 proper needs the router built around
fixed ports with a track model (step 2 first), not a plan bolted on in front of this
search; until then the search's face choice stands, arrow 4 included.

## 14. Judging whole layouts (2026-12-01)

The user's brief for this round: the output still reads as machine-made (arrows not the
routes a person would draw, spacing and alignment off), and the tool should be smart,
dynamic and willing to revise at every scale. Three findings by eye and by measure over
the 49 fixtures, then what changed, each change measured.

**What the reader saw that the score did not.** (1) Sprawl: canvases 0.3 to 0.5 as wide
as tall (document_approval 0.34, hld 0.30, kubernetes 0.48), 50 to 140 thousand px per
node, rank gaps of 150 to 250 px between 60 px states. Nothing in `plan_score` measures
the page: a 1000 px detour cost one crossing (len 0.1/px), area and shape cost nothing.
(2) Strips that never folded: the fold refused any cut where more than three arrows
crossed the column boundary and only ever tried the even split (document_approval has
four there, two one tier earlier), and a continuation that did not land on the next
column's first tier got no gutter hint, so it looped round the outside (incident
triage's `attach -> close`, 1249 px). (3) Gaps sized for arrows that pass straight
through: the ungrouped layered layout sized every rank gap for every arrow spanning it
(`gaps_for_spans`), so a state machine with long back edges got a track's room in every
gap the back edge passed; the compound layout already counted only the turns
(`gaps_for_tracks_with`).

**What the literature adds** (sources in `Sources`). Readers pay most for crossings on
the path they trace and for lost continuity (Ware 2002); crossing angles under 70
degrees cost two to four times the reading time, which orthogonal routing avoids by
construction (Huang 2008); proximity grouping is unambiguous only when the gap between
groups is at least 1.5 times the gap inside them (Kubovy, in Wagemans 2012); edge
density predicts perceived clutter better than any texture measure (Chu 2025); a
horizontal or snaked strip reads faster than a tall one (Luebke 2021). Production
engines iterate by scoring whole candidates and keeping the best (dot keeps the best of
24 orderings, ELK restarts crossing minimisation and post-compacts, TALA runs three
seeds), and ELK wraps tall layerings at edge-aware cuts with the wrapped edges run in
the gutter between chunks (Rueegg 2018). None runs a closed loop from routing back into
layering.

**Changed.**

- *The judge reads the page.* `review::badness` (one function for every whole-layout
  choice: side columns, pass-through, fold, titles, the spacing tries) is the plan score
  plus 500 per anomaly plus `W_AREA` (0.6) per px of the canvas's side (sqrt of its
  area) plus `W_ASPECT` (600) times the log overshoot of the aspect outside 0.6 to 2.0.
  Router candidates still compare by `plan_score` alone (they share one layout).
  `RDG_DEBUG_ANOMALIES=1` prints each candidate's breakdown (plan, anomalies, page,
  shape, canvas).
- *A tighter try.* A clean result gets one try at 0.8 of the spacing, kept when it
  judges better (`RDG_NO_COMPACT=1` turns it off); the wider try over the crossing
  ceiling stays. Measured: small, because rank gaps floor at the tracks they hold and
  group padding dominates nested groups.
- *The fold is a bet.* `fold::columns` cuts the strip within two tiers of the even split
  where the fewest arrows cross, gives every arrow crossing a boundary the gutter lane
  (not only those landing on the first tier), sizes the gutter for them (a lane each, up
  to six) and the review judges the folded layout against the unfolded one on the routed
  result (`LayoutConfig::fold`, `RDG_FOLD=on|off`).
- *Rank gaps by turns.* `sugiyama::restack_for_tracks` re-stacks the ungrouped layered
  layout after ordering, each gap sized for the turns that pile up in it; a fan arrow
  takes its gap as a block (every member's rung across the fan's whole width, plus the
  trunk), measured on fan_arrows, whose second fan-in stopped bundling until it did.
  Totals over the fixtures: arrow length 338 k to 308 k px, canvas side 50.9 k to 49.1 k,
  crossings 246 to 227 (hospital 9 to 4, warehouse 11 to 8, order_state 2 to 0).
- *Measured, now.* `broken_ladders` (a fan member drawn on its own while its siblings
  joined the trunk) is a spacing metric, 150 in `plan_score` and on the spacing line
  as `ladders_broken=`; a stub into a captioned node's bottom face is measured to the
  box, since the drawn line stops a caption's air short of it by design; the search
  grid's outermost lines keep a stub and a lane from every face (16 px before, so a
  route round the drawing hooked into its node: crossings 235 to 228 on its own).
- *Reported.* The `quality` object and the text note carry `width`, `height` and
  `aspect`, and `exceeded` names `aspect` outside 0.5 to 2.5, so an agent can turn or
  split a diagram the review could not reshape.

**Tried and dropped, with the numbers.** Crossing weight 150 or 200 in `plan_score`:
total crossings 246 to 231 or 229, but foreign crossings 6 to 10 and crossings near
bends 6 to 9; kept at 100. `W_OFF_LANE` 2.0 (a stronger pull of continuations into the
gutter): document_approval unfolded instead, order_state 2 to 4 crossings. Fold threshold
1.6 instead of 2.2: no strip's fold won the judgement and video_conferencing lost three
crossings to the extra candidate. Back arrows of a folded column hinted to its outer
margin: identical metrics on every forced fold, so removed. Moving every captioned
node's bottom pin 6 px lower (so the stub is measured from the drawn end) re-routed
most of the fixtures (crossings 228 to 212 but close pairs 16 to 28, crossings at bends
4 to 12, detours 1 to 5): the search grid is that sensitive to where its lines fall,
which is section 13's gap 2 in one number; measured to the box instead. Over the whole
round the totals went crossings 242 to 227, bends 1021 to 964, close pairs 18 to 16,
foreign 14 to 10, crossings at bends 7 to 4, floating labels 10 to 6, border hugs 26 to
25, length down 11 percent, canvas side down 4 percent.

**Compaction and interior lines, measured and dropped (the same day).** Four tries at
the empty space inside nested containers and the routes round the outside, each as a
candidate the review judges or as a probe switch, each measured on the 49 fixtures
against the committed state (crossings 227, canvas side 49.1 k, foreign 10):
scaling the container gap with the tighter and wider spacing tries moved the canvas
side by one px and cost two foreign crossings (the tighter layouts lose on routing in
every nested-group fixture: k8s 3089 against 2672, ride_hailing 17925 against 15992,
plan score, not page); a container gap of 48 px instead of 64 made the canvas side
larger (49.3 k), foreign crossings 10 to 22 and border hugs 25 to 28, because the
retries widened again on anomalies; routing a detour through the foreign containers it
loops round, kept when the search's own cost is lower, never fired (no fixture's
outside route is a detour by the 2.5x rule, ride_hailing's included); grid lines at the
thirds of wide gaps, so a route could use a container's empty quarter, cost six
crossings and 3 k px of length. Where the room is: a tier gap between two containers
is the inner padding of each (32 px), the title band of each nested level (52 px) and
the 64 px container gap, all design tokens, and the empty quarter of a container is a
tier narrower than the one below it, which a layered layout cannot fill. What remains
is a topology-preserving one-dimensional compaction of the routed drawing (nodes and
route segments as rectangles, scanline constraint graph, longest-path placement), the
only form that shrinks a gap where nothing runs while keeping the room where tracks
do; it is a few days, and the measure for it is already here.

**Still open, in order of reader impact.** That compaction; spacing as grouping
(sub-flows without a container set apart by at least 1.5 times their own spacing);
continuity scored along traced paths rather than as a bend count; the search's
sensitivity to where its grid lines fall (a track model, section 13 step 2). Each is a
judged candidate in the same loop, measured the same way.

## 15. Compacting the routed drawing (2026-12-01)

Section 14 ended with the one form of compaction that can take the empty space out of
nested containers without costing routes: a topology-preserving one-dimensional
compaction of the *routed* drawing, after ELK's post-layout compaction (Rueegg et al.,
Kiel report 1601). It is `render_core::compact`, the last of the whole-layout choices
in the review: it runs on the layout the bets have settled on, before polish, and is
kept when `badness` judges the compacted drawing better (`RDG_NO_COMPACT_PASS=1` turns
it off, `RDG_DEBUG_COMPACT=1` prints each pass and the measures before and after).

**How it works.** Four passes, each along one axis in one direction: along the flow
toward its start, then toward its end (so a tier nothing precedes does not hold the gap
above it open), then across the flow both ways. In a pass, everything that lies across
the axis is a rectangle: node boxes (widened by the 6 px a route must keep off a box),
each group's two border lines and its title box, label boxes with their ownership band
(a lane past the gap to their own line, what other arrows keep out of), badges, and the
route segments across the axis; segments along the axis stretch between the rectangles
they join. A scanline over the axis finds every pair of rectangles that overlap across
it and orders them along it; the separation kept is the smaller of the gap they have and
the spacing their kinds want: node to node the layout's own minimum rank gap along the
flow and its node spacing across it, edge to edge a lane (the channel pitch), node to
edge a stub, border to border the group gap, border to edge the band the review counts
as a hug. Every spacing sits half a pixel over its whole-pixel ceiling, because the
snap to whole pixels after the pass otherwise rounds a leg pulled to exactly 22.5 px
from a border to 22 and the review reads a hug. Rectangles that overlap in both
directions move as one block (a label on its line, a trunk and the arrows that join it,
a stub and the node it leaves), as do the nodes of a row (each box's centre line within
the other's extent, which is how marks line up) along the flow, and a diagonal's two
ends. A group's content keeps its padding from the border lines by explicit
constraints, its top (left) border is pulled down to whatever follows it allows once
everything else has settled, and across the flow a group keeps the width its title
and its tier need; the pass writes the boxes it placed into
`LayoutResult::fixed_group_rects`, which `groups::group_rects` returns as they are,
so the padding is what was kept and not one recomputed from the smaller content.
Placement is longest path by relaxation rather than a topological order: a rigid
column of nodes bounds a label's band from both sides, which is consistent but a ring,
and a ring nothing precedes keeps its place as one. Waypoints move with the rectangle
that owns them (the segment across the axis at either end, else the node, else a point
of their own that is ordered like any rectangle), so no crossing, bend, port or junction
changes.

**Proof over the 49 fixtures.** With the debug topic on, the measures of the chosen
layout before and after the pass (before polish) were compared on every fixture:
crossings, crossings at bends, bends, micro-jogs, foreign crossings and broken ladders
are identical on all 49 (one micro-jog on fintech disappears, since a leg between two
tracks only ever grows when something else holds one of them), and border hugs and close
pairs move by one on a few, because a leg that stretches along the axis can run beside a
border or another leg for longer or shorter than before. The final rendered quality
objects over the set: crossings 227 to 226, bends 964, crossings at bends 4, foreign
crossings 10, zigzags 38, detours 1, micro-jogs 2 to 1, border hugs 25 to 20, close
pairs 16 to 17, floating labels 6 to 5 (one label took a cheaper spot of annotate's own
choosing on clickstream, one stopped floating on iot); total arrow length 307,875 to
286,801 px (7 percent), the canvases' widths 50,256 to 49,524 (1.5 percent) and
heights 55,671 to 52,953 (5 percent). The pass costs nothing measurable (the 49
fixtures render in 9.9 s either way). The nested-group fixtures the round was about,
final output:

| fixture | crossings | bends | hugs | foreign | close | arrow length | canvas |
|---|---|---|---|---|---|---|---|
| k8s_deployment | 3 to 2 | 16 | 1 | 0 | 0 | 5762 to 5243 | 1046x1698 to 1046x1544 |
| ride_hailing_platform | 47 | 89 | 4 to 2 | 2 | 1 | 42085 to 40318 | 1973x2608 to 1978x2461 |
| fintech_core_banking | 21 | 64 | 2 to 1 | 2 | 3 | 25134 to 22290 | 2553x2244 to 2553x1983 |
| marketplace_platform | 22 | 57 | 2 | 0 | 1 to 2 | 22686 to 21689 | 1727x2490 to 1641x2346 |

The judge rejects the compacted drawing on six fixtures: hybrid_cloud (arrow length up
9 percent for 10 px of height, since a column that nothing above it holds stays while
the column beside it moves and the arrows between them stretch, which no one-dimensional
pass can close), social_graph, notification and payment (the aspect term, as a drawing
already wider than tall gets wider still), custom_style and swiggy (nothing to gain).

**Tried and dropped, with the numbers.** Rows as every pair of nodes whose extents
overlap: a tall card touching the next tier's top tied two tiers and the across pass
cycled on 16 fixtures. Columns rigid across the flow (nodes whose extents overlap in
x): chained through 2 px overlaps into one block per drawing. A border pulled to
exactly its padding from the content: no fixpoint exists when a track runs in the
padding band (it needs a lane from the border and a stub from the node, more than the
padding), so the border is pulled as far as its own successors allow instead. The
label's band as a rectangle that unites with whatever it overlaps: rigid blocks across
the drawing, and the same cycles; a band holds other arrows off and unites with nothing.
Judging the compaction inside each title bet (tight and wide compacted and compared):
the judge then traded two foreign crossings for page size on youtube, so the pass runs
once, on the settled layout, and the quality counts stay those of the uncompacted one. (Revisited in section 65 with
today's routing: compacting both variants inside the bet costs no foreign crossing on
youtube and saves two over the set, and it is how the bet is judged now.)

**Still open (as of 2026-12-01).** Slack between columns that only arrows join
(hybrid_cloud; settled below, it was a loop and an inert second pass); the empty
quarter of a container beside a taller one, which needs the layered placement itself
to use the room (section 13 step 2); spacing as grouping, continuity along traced
paths, and the search's grid sensitivity, as in section 14.

### 2026-12-02: the second pass follows the arrows

The slack hybrid_cloud kept was not between two columns. With the pass forced
(`RDG_X_KEEP_COMPACT`, a probe) and every node's and route point's shift printed per
pass, the +458 px the judge refused was one arrow: ALB to app (az-a) loops over the
top of Region A, and the pass toward the start took that loop's segment from y 413 to
132, as far up as the Cloud account's border allows, while the row it joins moved 73
px (held by the ERP-calls and egress loops above it), so each leg grew 208 px. The pass
toward the end, which exists to close exactly that, moved nothing: on every fixture
with nested groups it reported 0 nodes moved, because `groups` united each title box
with the frame's top border line, which in a flipped frame is the real bottom border;
the title also touches the real top border after the first pass, so both borders of
every group became one rigid block and the padding constraints pinned the content.
The title now unites with the line it sits on (the frame-bottom line when the frame is
flipped). That alone (form *title*) frees the second pass but gains nothing on
hybrid_cloud (8,575 to 8,577 px): the loop comes down, and other things move down to
the bottom of their containers and stretch other arrows.

Forms measured on the 49 fixtures (final quality objects; base is cae72d1: crossings
219, bends 920, crossings at bends 2, hugs 12, foreign 16, close 13, jogs 4, zigzags
34, floating 4, arrow length 285,839 px, widths 50,814, heights 53,321; the judge
rejects the compacted drawing on 8: booking, healthcare, hybrid_cloud, learning,
notification, payment, social_graph, swiggy):

| form | length | hugs | close | other counts | judge rejects | hybrid_cloud length |
|---|---|---|---|---|---|---|
| title fix alone | 285,106 (-0.3 %) | 13 | 12 | detours 1, jogs 2 | 7 | 8,577 |
| + locks, second passes (Rueegg) | 282,867 (-1.0 %) | 13 | 11 | same | 7 | 7,979 |
| + locks, every pass | 296,861 (+3.9 %) | 15 | 11 | crossings 220, heights +4.7 % | 6 | 7,843 |
| + follow legs, second passes | 278,561 (-2.5 %) | 14 | 12 | same | 6 | 7,988 |
| + follow legs, every pass | 278,357 (-2.6 %) | 15 | 12 | crossings 220, off-centre 230 | 6 | 7,874 |
| + follow legs with free blocks (kept) | 278,281 (-2.6 %) | 13 | 11 | same | 6 | 7,979 |

*Locks* are ELK's edge-aware locking: a block keeps its place in the second pass when
its route legs toward the pass's direction are no more than those the other way. They
take hybrid_cloud but freeze any chain whose every member has an arrow from above:
fintech's upper part could no longer come down 243 px to its bottom row (length and
height +12 %), and fan_arrows and custom_style lost their compaction. *Follow legs*
are the same intent as constraints: every route leg between two blocks holds its ahead
end to moving no further than its behind end, with the gap it has now as the
separation (`follow_constraints`), so a leg shrinks in the pass and never grows, and a
chain moves as one because each member may move as far as the one it hangs from. The
first attempt moved nothing where it mattered: the placement seeds the blocks nothing
precedes at their place, and the legs made every block preceded, so the stuck fallback
put everything at its anchor; the legs now take part in the relaxation but not in the
choice of sources. In the first pass the legs are wrong (a chain held at its far end
then holds every tier before it: heights +2.5 %, hugs 15), so they run in the second
pass of each axis only. The *free blocks* exemption is the lock's rule turned round: a
block with more legs ahead than behind is held by none of them, since moving it
shortens more than it lengthens; it gives back the two fixtures the plain legs lost
(incident_triage 4,459 to 4,630 to 4,458 px: the base's across pass moves two nodes
230 and 172 px toward a far leg; plugin_system 5,345 to 5,376 to 5,345).

Kept form over the set: arrow length 285,839 to 278,281 px (-2.6 %), close pairs 13 to
11, border hugs 12 to 13, off-centre ports 229 to 228, widths 50,814 to 50,656,
heights 53,321 to 53,026; crossings, bends, crossings at bends, foreign crossings,
jogs, zigzags and floating labels identical; 26 fixtures differ, 23 of them shorter.
hybrid_cloud is accepted: 8,575 to 7,979 px (-7 %), 1744x2150 to 1744x2141, the loop
22.5 px over Region A's top border and Region A level with Region B. booking (6,799 to
5,795 px, height 1,042 to 915) and learning (5,043 to 4,299, 1,456 to 1,286) are
accepted too. fan_arrows is now rejected, by a blind spot of the judge: the
edge-through-node check runs the straight leg from a fan member's last waypoint to its
target, ignoring the junction the drawn path ends at, and with the legs the metrics
node stays 0.8 px inside that phantom leg's 6 px margin where the base's across pass
had moved it 3 px away; the drawn arrow is 56 px clear. Run time over the set 17.6 to
18.3 s (within the run-to-run spread). Hand-checked pictures: hybrid_cloud better;
ride_hailing, youtube, k8s and fintech the same drawings to the eye; fan_arrows and
incident_triage the base drawings.

**Tried and dropped.** Locks per block (above). Follow legs in the first pass (above).
The judge's through-node check made junction-aware was first set aside here as a
judge round of its own, then landed the same day (next heading). Of the forms proposed for this round, (a) a node following its moved neighbour by
min(d, room) is what the legs do inside one placement (the longest path moves a block
exactly as far as the block it hangs from), and (c) the pass per connected component
would not have separated anything: the stretch was inside one component, a loop and
its own row.

**Still open.** The empty quarter of a container beside a taller one (section 13 step
2); the rest as in section 14.

### 2026-12-02, later: the through-node check follows the trunk

The check now judges the path as drawn (`p1` from the plan's start, `p2` from its
junction, as `edge_full_path` builds it). Measured against 6538c4f over the 49
fixtures: crossings 219 to 209, foreign crossings 16 to 14, border hugs 13 to 12,
floating labels 4 to 3, off-centre ports 228 to 224, bends 920 to 930, zigzags 34 to
38, arrow length 278,281 to 278,338 px, widths 50,656 to 50,357, heights 53,026 to
52,980; the judge keeps the compacted drawing on 44 of 49 (fan_arrows back, 2,382 to
2,054 px). Five fixtures re-decide their bets, since a false anomaly (500 each) had
been steering them: fan_arrows, marketplace (crossings 26 to 25), hybrid_cloud (width
1744 to 1716, bends 23 to 24), k8s and ride_hailing. On k8s the judge now takes the
tighter spacing (plan 1,808 against 1,916, nearly all of it five fewer off-centre
ports; length 5,115 to 5,270 px, bends 16 to 17) whose kafka arrow runs round the
outside of ns:shop; the former drawing ran its postgres arrow round the same way, so
the two are equal by eye and the tighter one stands. On ride_hailing the judge takes
the candidate it had refused for a phantom leg of web to WAF through CDN: crossings
50 to 41 and foreign 4 to 2 against bends 83 to 91 and zigzags 4 to 8, which is P2
over P3 in section 1's order, so no weight moves. The judge's plan score has no
zigzag term; at a hug's weight it would not have changed this choice (14,403 + 320
against 15,087 + 160).

## 16. The main path and the sub-flows (2026-12-02)

Section 14 left "spacing as grouping" and "continuity along traced paths" open. Looked
at by eye after the compaction, every flowchart fixture shared one defect the measures
had not named: the main path staggered across the page, half a node per decision,
because the straightening centres each decision between its next step and its reject;
and a step of a side branch stood as close to the main path across the flow (36 px) as
the path's own steps stand along it (52 px and more), so the eye grouped rows where the
author meant columns. Both are placement, in `sugiyama::straighten_layers`, and both
apply to a flow (flowchart, state, architecture); a class or ER schema has no path a
reader traces and keeps the plain placement (on it the spine cost 44 percent of arrow
length and a third more bends on booking, and the gaps 11 percent of length on
library).

**The spine.** The heaviest chain of forward arrows from a source to a sink, an
error-styled arrow counting a third of a plain one, ties to the arrow declared first,
and a fan arrow ending it (its members are one group centred under the trunk). Every
node on it is held to one line across the flow: in each sweep the node asks for the
line at ten times a branch node's weight, and the rank is then slid so it sits on the
line exactly, the rank's gaps holding (an isotonic weight alone left it 14 px off in a
rank with one reject beside it). The branches arrange themselves around it as before.

**Sub-flow gaps.** The gap between two neighbours of one rank is the plain node spacing
only when they are siblings of one fan-out with a leaf among them (a decision's next
step beside its reject, which is no sub-flow) or members of one fan arrow; otherwise
it is one and a half rank gaps (78 px at the defaults, `RDG_TUNE_SUBFLOW_RATIO`), the
ratio at which a gap reads as a boundary between groups (Kubovy and van den Berg,
Psychological Review 2008). Two chains that fork at a decision then stand as two
columns, further apart than their own steps.

**Measured over the 49 fixtures** (against the compacted baseline): bends 964 to 940,
crossings 226 to 227 (one on ci_pipeline, where the give-up arrow now crosses the
retry), floating labels 5 to 4, arrow length up 0.7 percent, canvas sides up 0.6
percent; the 18 fixtures that take the compound path and the 12 schemas are unchanged
to the byte. The flow fixtures:

| fixture | bends | arrow length | canvas side | what changed to the eye |
|---|---|---|---|---|
| loan_approval_flow | 17 to 10 | 2517 to 2251 | 1071 to 1033 | the thirteen-step path one straight column; rejects to the right |
| incident_triage_flow | 22 to 14 | 4274 to 4459 | 1002 to 1097 | the SEV-1 path straight; SEV-2 and SEV-3 two columns to its right |
| ci_pipeline_retries | 16 to 8 | 3901 to 3883 | 975 to 1139 | no longer folds; the retry loop a column to the right |
| order_state_machine | 11 to 9 | 3470 to 3799 | 854 to 813 | the happy path one column |
| tcp_connection_states | 10 to 12 | 3218 to 3823 | 733 to 734 | CLOSED to TIME_WAIT one column, SYN_SENT and CLOSING beside it |
| document_approval_states | 12 | 3165 to 3961 | 783 to 838 | the eight states one column, Withdrawn and Changes requested beside it |
| swiggy_order_flow | 1 | 567 to 642 | 677 to 716 | the failure branch a column of its own |

The state machines pay in arrow length (their loops run further) for a path that
reads top to bottom; a reader traces the path first (Ware 2002), so the trade is taken
without a judge, as placement.

**Tried and dropped.** The spine and the gaps on every diagram type: on the schemas
crossings rose (hospital 4 to 9, warehouse 8 to 11) and booking's arrows grew 44
percent, since a schema has no main path and its "sub-flows" are relationships. The
spine through a fan arrow's member: fan_arrows grew 49 percent in arrow length with the
fan off-centre under its trunk. Fan members as sub-flows: the same fixture's rungs
spread; the author grouped them under one arrow, so they stay at the plain spacing.

**Inside containers: a bet, not placement.** The same gap rule between two nodes of
a tier in the compound path (`Compound::tier_gaps`; a group beside a node keeps the
node spacing, its border has its own gutter) measured both ways as placement: over the
18 container fixtures close pairs 17 to 9, border hugs 20 to 15, crossings at bends 4
to 0 and foreign crossings 10 to 8, but crossings 227 to 231 (ride_hailing 47 to 56,
iot 10 to 14), floating labels 4 to 10, arrow length up 0.4 percent; at twice the rank
gap crossings fell to 211 and foreign crossings to 6 while iot's whole tier order
flipped and length rose 2.8 percent. A rule that helps one drawing and hurts the next
is a whole-layout choice, so it joined the review's bets (`LayoutConfig::sub_flow_gaps`,
the "plain tiers" variant, `RDG_TIERS=wide|plain`): the judge keeps the wide tiers on
youtube (badness 5121 against 7070) and the plain ones on ride_hailing's first pass
(16719 against 16761). Judged, over the 49 fixtures against the previous commit:
crossings 227 to 226, bends 940 to 930, close pairs 17 to 10, crossings at bends 4 to
0, border hugs 20 to 13, arrow length down 0.4 percent, canvas sides up 1.3 percent;
foreign crossings 10 to 16 and floating labels 4 to 10, which the judge weighs lightly
or not at all (labels are placed after it). `RDG_TIERS=plain` reproduces the previous
commit's container layouts to the byte.

**The floating labels were the measure's.** Seven of the ten labels the container
bet left "floating" sat 4 px from their own line with the nearest other arrow 19 to
22 px off, and the test (rule A1) asked for the own gap plus a lane, 22 px: a 1 px
shortfall, read as a label a reader would attach to the wrong arrow, which nobody
would. The test now asks for a lane and twice the label's own gap (`attached_from`,
the proximity ratio again), and the placement cost keeps the wider band, so labels
still take room where there is room: floating labels 10 to 3 over the fixtures, every
other count unchanged, and the three left are real (another arrow 9 to 14 px off).
Charging the judge per floating label (placing the labels inside `badness`, 120 each)
was tried first: it moved one label on one fixture and cost 27 percent of the run time
(12.6 s against 9.9 s for the 49 fixtures), so it was dropped. A foreign crossing
already costs the judge 160 against 100 for a plain one; the container bet's extra
foreign crossings are what it traded for close pairs and hugs, not a blind spot.

**Continuity along the spine was already there.** The instrument first: the layout
names the main path's arrows (`LayoutResult::spine`) and the quality report counts
their bends apart (`spine_bends=` on the spacing line and in the judge's breakdown).
Over the 49 fixtures: 12 spine bends, ten of them on social_graph_dense, a mesh with
no main path to speak of, two on layout_hints; 47 drawings run their main path as one
line. Charging the judge 55, 110 or 200 per spine bend changed no pick on any fixture:
the straightening holds the path, and no bet moves it off. The charge was dropped and
the count kept. The two on layout_hints were a placement fault the count pointed at:
its `same_rank` pair primary, replica feeds one another, and the plain layered path
levelled the pair to the iteration cap (nine empty ranks under app, the cache leaf
centred on the main path's line between app and primary, the path looping round the
cache, and the compaction then moving primary 110 px off the line without changing a
bend). The plain path now ignores such a list, as the compound path and `--check`
already did: bends 5 to 4, spine bends 2 to 0, arrow length 1195 to 887 px on that
fixture, every other fixture to the byte.

**Still open.** None from this round; the search's grid sensitivity is section 17.

## 17. The search grid's sensitivity, measured (2026-12-02)

Section 14 saw it in one number: moving every captioned node's bottom pin 6 px
re-routed most of the fixtures. Measured properly, with two probes that move only the
search's grid and nothing the polish or the layout does: shifting every gap midline
(`with_midpoints`) by 3 px either way moves crossings 226 to 223 or 225 and bends by
one to three; shifting the obstacle outlines and the pin points (the `clearance` the
grid is built from, 24 px) by a pixel moves crossings 226 to 211 (minus one) or 238
(plus one), bends 929 to 953 or 961, close pairs 10 to 16 at plus one, foreign
crossings 16 to 8 at plus one, floating labels 3 to 4 or 6; at minus two, 215; at plus
two, 222 with bends 995. No trend, noise: the swing is a twentieth of the crossings
per pixel, and it sits on the big container drawings (ride_hailing 54 against 39, 46,
41, 46 over the five grids; marketplace 26 against 18, 30, 23, 21; video_conferencing
17 against 18, 22, 13, 13), while 34 fixtures do not move at all. The best of the five
grids per fixture would be 194 crossings against 226.

Where the lines come from (a census on ride_hailing): 702 raw coordinates per axis, of
which 412 are candidate ports (each face offers its middle, up to seven evenly spaced
points and an alignment point per neighbour), the rest obstacle outlines, container
borders, reserved corridors and the gap midlines; after the 3 px port snap and the 4
px line collapse, 208 by 148 lines, about one every 10 px. The thresholds are the
discontinuity: two lines 3.9 px apart are one lane, 4.1 px apart two, and the A* then
takes a different route through a grid whose costs are near-tied; the pins a bigger
inflation swallows (a face's point inside a neighbour's box) drop out, and the search
takes another face.

**Judged regridings.** Until the grid is built from tracks rather than from wherever
ports fall (section 13 step 2 proper), the noise is harvested the way the review
harvests every other bet. Three grids on every layout candidate (the search and the
composite each at minus one, zero and plus one px) took crossings 226 to 221 and
bends 929 to 918 at 3.9 times the run time (13 s to 50 s over the 49 fixtures), and
at two px either way 226 to 205 with border hugs 13 to 17; too dear. The chosen
layout alone, routed again on the grids two px either way after the layout bets are
settled and judged by `badness` (`RDG_REGRID=off` keeps the one grid): crossings 226
to 219, bends 929 to 920, detours 1 to 0, border hugs 13 to 12, arrow length down 0.5
percent, canvas side down 0.2 percent, against close pairs 10 to 13, crossings at
bends 0 to 2 and floating labels 3 to 4, for 42 percent of the run time (15.7 s to
22.3 s). ride_hailing 54 to 50 crossings, video_conferencing 17 to 13, hybrid_cloud's
bends 30 to 23, document_approval's strip a tenth narrower; 34 fixtures unchanged.
The extra cost is two more runs of the whole dispatcher, channel router included,
though only the search and the composite read the offset: sharing the channel plans
across the three would cut the extra to the searches alone.

**The track grid, tried and dropped (2026-12-02).** The grid built from tracks instead
of ports was tried in three forms, each measured over the 49 fixtures with
`RDG_REGRID=off` against 226 crossings, 929 bends, 10 close pairs, 16 foreign
crossings, no crossing near a bend, 12.1 s. In every form the lines are the tracks of
every gap between two consecutive outline coordinates, a lane pitch (18 px) apart
about the gap's middle and half a pitch clear of its ends (a gap of 80 px holds three,
one of 50 one, one under a pitch none), and a face offers the tracks crossing its port
range as its ports, the middle of the range too unless a track stands within 4 px of
it; the port-derived lines, the 3 px port snap and the alignment points go. (1) That
alone: 241 crossings, 1001 bends, 14 close pairs, 8 foreign, 2 near a bend, 51
zigzags against 36, 17.6 s; ride_hailing's grid 181 by 166 lines against 208 by 148.
The bends are the alignment points' loss: two nodes whose middles differ by a few px
no longer meet in a straight arrow. (2) Every face's middle made a line of the grid
too, so aligned middles meet straight and a face in line with a neighbour's middle
offers that port: 235 crossings, 995 bends, 13 close, 20 border hugs against 13, 17.7
s. (3) The outlines taken out of the grid altogether and each pin's grid point put on
the first track beyond its inflated outline, so the clearance decides nothing but
which cells are blocked: 304 crossings, 1016 bends, 35 close pairs, 27 hugs, 12 near a
bend, and in the pictures the stubs are long and a route round a container goes the
whole way round the page (youtube's origin fetch, its metadata cache); the grid 111
by 130 and the run 10.9 s, the one gain. The clearance probe (plus and minus one and
two px) on each: (1) 254, 237, 264, 259; (2) 265 and 257 at one px; (3) 301, 318, 317,
314 — none of them under today's 211 and 238 by much, and (3), where the probe no
longer moves a single grid line, still re-routes 17 to 26 fixtures.

The diagnostic that explains it: with grid (2) in place, every track shifted by one px
(`RDG_TUNE_TRACK_SHIFT=1`, a probe since removed), the grid's structure untouched,
re-routes 26 fixtures and moves crossings 235 to 251. A pixel decides because the
search's costs are near-tied, a px of length between two routes of the same shape,
and the rip-up order and the review's layout choice then amplify the flip; where the
lines come from does not enter it. So the regriding bet above stands, and the grid
stays as it was. Found on the way and kept: a node whose pins all fell off the grid
left the search with no goal, where the heuristic is infinite everywhere and the
heap's prefer-deeper tie-break turns A* worst-first, re-improving every state for
hours; `search` now answers `None` to an empty pin list.

**Lane-quantised costs, tried and dropped (2026-12-02).** The open idea above, that
the ties and not the grid decide, was measured in three forms, each a probe in
`step_cost` (removed again), over the 49 fixtures with `RDG_REGRID=off` and the
clearance moved by minus two to plus two px: (a) a step's length rounds to whole lanes
(18 px) and every per-px term (sharing, crowding, along a border or a node) is charged
on the rounded length, the raw px entering only as a tie-break at a ten-thousandth
(under a third of a px over the longest route, so it never outweighs a lane or the
smallest weight); (b) the same without the px tie-break, so equal routes resolve on
the heap's state index, which is already the y index, then x, then direction (the
"index tie-break" of the idea is today's code; a px decides inside f, not after it);
(c) one lane per grid cell whatever its px, so no px length enters the cost at all.
Crossings over the five grids, today's costs first: 215, 211, 226, 238, 222 (bends 916,
953, 929, 961, 995); (a) 215, 222, 212, 223, 211 (bends 944, 934, 926, 952, 962);
(b) the same to the fixture, bar one off-centre port; (c) 238, 221, 227, 227, 208
(bends 901, 931, 932, 941, 946). The fixtures re-routed between one grid and the next
one px over: today 29 to 30, (a) 25 to 34, (c) 25 to 32. The sensitivity does not
move. At offset zero against the base of 226 crossings, 929 bends, 10 close pairs,
13 hugs, 16 foreign, 3 floating labels: (a) 212, 926, 13, 19, 18, 7, with four
crossings near a bend against none, and 33 fixtures re-routed (ride_hailing 54 to 46
crossings, marketplace 26 to 18, against healthcare 17 to 19 with five close pairs,
hybrid_cloud 6 to 9, multiplayer 14 to 16); (c) 227, 932, 20, 17, 14, 4, zigzags 36
to 46 and the off-centre ports doubled, at 15 percent more run time (the heuristic
overestimates once a step costs a lane, and the search opens more). The pictures of
(a): youtube's Web Client leaves by two parallel runs round the Edge box and a route
jogs under the API Gateway, hybrid_cloud and ride_hailing reshuffle without reading
better; a metric win on crossings with a worse drawing.

Why no cost rule can do it: the probe moves the grid's structure, not only its px.
A line-count census per fixture (`xs.len()` by `ys.len()` of the first search grid)
differs from the zero grid on 38 to 40 of the 41 fixtures that have one at every
offset (ride_hailing 188 by 116, 189 by 116, 191 by 119, 190 by 121, 191 by 120 over
the five): the 3 px port snap and the 4 px collapse take lines in and out, the pins a
bigger inflation swallows drop, the midlines that need a gap over twice the clearance
come and go. Rounding the lengths to lanes only moves the discontinuity to the half
lane, and with the lines about 10 px apart, half a lane is where most steps sit. So
the costs stay in px with their px-level preferences, the regriding bet above stands
(crossings 226 to 219, bends 929 to 920 at 42 percent of the run time, reproduced),
and the hang guard (`search` answers `None` to an empty pin list) stays. What would
take the px out is a grid whose lines do not depend on the clearance at all, which
the track grid above tried and lost on other grounds.

- Purchase, "Which aesthetic has the greatest effect on human understanding?", GD 1997;
  Purchase, Carrington, Allder, JGAA 2002 (UML preferences); Purchase, Pilcher, Plimmer,
  TVCG 2012 (user sketches).
- Ware, Purchase, Colpoys, McGill, "Cognitive measurements of graph aesthetics", Information
  Visualization 2002.
- Huang, "Using eye tracking to investigate graph layout effects", 2008; Huang, Eades, Hong,
  "Larger crossing angles make graphs easier to read", JVLC 2014.
- Marriott, Purchase, Wybrow, Goncu, "Memorability of visual features in network diagrams",
  TVCG 2012.
- Kieffer, Dwyer, Marriott, Wybrow, "HOLA: human-like orthogonal network layout", TVCG 2016.
- Gansner, Koutsofios, North, Vo, "A technique for drawing directed graphs", TSE 1993;
  Graphviz attribute reference (`splines`, `concentrate`, `decorate`, `labelangle`).
- Brandes, Köpf, "Fast and simple horizontal coordinate assignment", GD 2001; erratum
  arXiv:2008.01252.
- Wybrow, Marriott, Stuckey, "Orthogonal connector routing", GD 2009/2010; libavoid
  `router.h` (nudging distance 4, penalties).
- Eclipse Layout Kernel: `org.eclipse.elk.layered` option reference; `OrthogonalRoutingGenerator`
  (conflict 1, crossing 16, threshold 0.5 × spacing); Weber, "Improved vertical segment
  routing for Sugiyama layouts", Kiel 2019.
- Schulze, Wechselberg, von Hanxleden, "Edge label placement in layered graph drawing",
  Diagrams 2018, and Kiel TR 1802 (label side rules, on-edge labels, 2 vs 10 px).
- Kakoulis, Tollis, "An algorithm for labeling edges of hierarchical drawings", GD 1997;
  Doğrusöz, Kakoulis, Madden, Tollis, "Edge labeling in the Graph Layout Toolkit", GD 1998.
- yFiles for HTML: `EdgeRouterCosts`, `EdgeRouterEdgeDescriptor`, `HierarchicalLayout`,
  `PreferredPlacementDescriptor`, `BridgeManager` documentation.
- Bach, Riche, Hurter, Marriott, Dwyer, "Towards unambiguous edge bundling", TVCG 2017.
- Niedermann et al., "A simple pipeline for orthogonal graph drawing", arXiv:2309.01671.
- draw.io connector styles and line jumps; Mermaid layout-makers guide (validator: bend 1,
  crossing 3, label off its edge rejected); PlantUML layout engines (`linetype ortho` label
  defect).
- ISO 5807:1985 flowchart symbols and conventions; Silver, BPMN Method & Style (gate
  labels); C4 model notation and review checklist (Brown).
- Imhof, "Positioning names on maps", 1975; Yoeli, "The logic of automated map lettering",
  1972.

## 18. Simple routes untaken: the instrument, and routing the compacted drawing again (2026-12-02)

The reader's complaint after the rounds above: a drawing improves in one place and a
place that read well degrades, and arrows take a complicated path where a simple one is
there to see. Two instruments first, then the forms tried.

**The instrument.** `spacing_metrics` now counts, per whole arrow (a trunk member's
drawn piece excluded), the fewest bends of an orthogonal route its two boxes allow:
a straight line between facing attachable spans (the mark of a captioned node, a
cylinder's body, via `ortho::port_range`), an L round one corner, or a Z through the
gap between them, each leg clear of every other node by the 6 px a route keeps off a
box and of every container neither end is in, and never ending under a caption; an
arrow with more bends than that is *overbent*, and the bends over it are its *excess*
(`overbent=`/`excess=` on the spacing line, `RDG_DEBUG_METRICS=1` names each). Over the
49 fixtures at b923fdf: 104 overbent arrows carrying 141 excess bends of 930, 15
percent of all bends; the worst fixtures multiplayer 11, adtech 9, ride_hailing 8,
fintech 7. Checked by eye on youtube: every one named is an arrow a person would
redraw (Mobile App sits over API Gateway and its arrow leaves to the right with three
bends; Metadata Service to its cache takes three where one would do). All 104 are
routes of the grid search; 9 fixtures take the channel router's set and 3 the
composite, and none of their routes is overbent. Without the compaction pass the
count is 94: the pass creates a tenth of them, since it moves nodes with their routes
and keeps the routes' shapes, so a straight chance it makes stays unused.

The second instrument is a contact sheet: `render_all.sh` and `sheet.py` in the shared
notes folder render every fixture under two binaries side by side into one page, so a
round is judged on all 49 pictures and not on a total.

**Why the search leaves the simple route.** The search already chooses faces (the
faces fall out of the A* from every pin of every face), so the question is its costs
and its order. Read on youtube's Mobile App arrow with `RDG_DEBUG_ORTHO=costs`: the
straight route needs the port under the gateway's centre, 7 px from the port the
shorter Mobile-to-CDN arrow took first, inside the port pitch, so it pays the
taken-port penalty (400) and loses to a three-bend tour (about 715 against 760). The
rip-up rounds re-route one edge at a time, and neither arrow can move while the other
holds its place. Elsewhere two extra bends (150) are cheaper than one crossing near a
bend (100 + 180), which is P2 over P3 and intended.

**Forms, measured on all 49 against b923fdf** (crossings 219, bends 920, near-bend 2,
hugs 13, foreign 16, close 11, zigzags 34, floating 4, length 278,281 px, 17.5 s):

| form | crossings | bends | foreign | close | hugs | zigzags | overbent / excess | length | time |
|---|---|---|---|---|---|---|---|---|---|
| A: search order by simplest free route first | 221 | 928 | 12 | 10 | 11 | 31 | 101 / 136 | +1.8 % | 17.6 s |
| B: pair rip-up (an overbent edge lifted with the edges sharing its ends, routed first, kept when the summed cost falls) | 204 | 917 | 18 | 14 | 13 | 36 | 100 / 137 | -0.6 % | 25.0 s |
| C: the compacted drawing routed again, kept when it judges better (kept) | 200 | 913 | 12 | 8 | 18 | 37 | 103 / 136 | +0.8 % | 18.9 s |

A changes little and costs crossings (the order was not the lever). B straightens the
arrows it lifts on youtube and kubernetes_cluster, but most lifts come back at the
identical cost (the search prefers those bends on its own terms), the bets re-decide
layouts around the changed routes and pick up four foreign crossings, and it costs 43
percent more time inside every bet; dropped. C is a dozen lines in `review::compacted`:
after the compaction, the compacted layout is routed afresh and the judge keeps the
fresh routes when `badness` falls; it does on 12 fixtures (adtech, clickstream,
fintech, incident_triage, lakehouse, learning, ml_training, notification, tcp,
video_conferencing, youtube, lld). Crossings 219 to 200 and foreign 16 to 12 (fintech
19 to 13 crossings, adtech 8 to 6), close pairs 11 to 8, bends 920 to 913, the worst
routes 131 to 126 bends in all; hugs 13 to 18, since a fresh route on the tightened
layout runs in the padding band where the moved one had been held a band off the
border, zigzags 34 to 37, one detour advisory on lakehouse (Airflow to dbt already ran
round Spark jobs and now passes the 2.5 ratio: 729 px for 245), length +0.8 percent,
run time +8 percent. Pictures: youtube's Mobile App arrow drops straight into the
gateway and its Metadata to cache route is clean, fintech's core reads with fewer
crossings, adtech, lakehouse and kubernetes_cluster comparable, none worse.

**What the instrument leaves for the next round.** 103 overbent arrows remain, all the
search's, and their causes are its costs: the port pitch on a 44 px mark (two arrows a
face at most, the first one taking the centre), two bends priced under one crossing
near a bend, and the one-at-a-time rip-up. The count is the target for round 3
(repricing the search against the simplest route for the pair) and the contact sheet
its guard.

### 2026-12-02, round 3: repricing the search, measured and not landed

**The instrument corrected first.** A probe inside the search (a second router over
the same grid with the bend weight at 100,000 finds each overbent edge's fewest-bend
route; the normal router prices both against the same occupancy) showed that for 29
percent of the overbent edges no route with the instrument's bend count exists on the
grid at all: the instrument kept 6 px off a node where the router keeps the stub
clearance. It now uses the stub clearance, and the honest count at 0b55589 is 88
overbent arrows with 113 excess bends (of 913). The forced-search and forced-channel
sets both carry about a hundred (103 and 110), and no pass after the routers makes
them (polish off 103, tracks off 99, spread off 100 with close pairs at 37, bundling
off 110, compaction off 94).

**What holds the search off the straightest route**, over 1,314 probe lines (every
final routing of every fixture, the search forced; the straightest route priced by the
normal weights): the dominant extra term is the pin cost on 449 (a captioned node's
bottom exit is charged a whole bend, 75, against 5 for a side face, so an arrow leaves
an icon sideways and bends), a crossing on 376 (P2 over P3, intended), running along a
border on 257 (2 px per px: a 40 px run costs more than a bend), a taken port on 137
(400 within the pitch), length on 57. Summed over the lines: crossings 251k, along a
border 134k, taken ports 114k, pins 87k, sharing 40k. On 185 lines the straightest
route is cheaper than the chosen one by the same weights: the rip-up rounds do not
converge, since each edge was priced against the occupancy of its moment.

**Forms, against the corrected baseline** (crossings 200, bends 913, near-bend 1,
hugs 18, foreign 12, close 8, zigzags 37, floating 4, overbent 88, length 280,596 px):

| form | crossings | bends | foreign | hugs | close | zigzags | floating | overbent / excess | length |
|---|---|---|---|---|---|---|---|---|---|
| along a border 2 to 0.5 px/px | 207 | 897 | 6 | 33 | 12 | 35 | 4 | 83 / 105 | +0.4 % |
| captioned bottom exit 75 to 0 | 186 | 904 | 16 | 18 | 9 | 38 | 5 | 81 / 110 | -0.3 % |
| captioned bottom exit 75 to 20 | 192 | 908 | 18 | 19 | 9 | 38 | 5 | 83 / 107 | -1.1 % |
| both | 193 | 892 | 10 | 28 | 9 | 37 | 5 | 74 / 96 | -0.5 % |
| foreign crossing 160 to 500 in the judge | 202 | 928 | 4 | 23 | 8 | 37 | 3 | 82 / 112 | +2.7 % |
| judge 500 + exit 0 | 205 | 929 | 4 | 19 | 10 | 40 | 6 | 81 / 115 | +1.6 % |
| judge 500 + exit 0 + border 0.5 | 198 | 899 | 2 | 37 | 9 | 34 | 5 | 73 / 99 | +0.3 % |

Every form buys one priority with another, and the pictures say the same: the
caption-exit change drops ride_hailing from 41 to 35 crossings and marketplace from 25
to 17 with the clients' arrows dropping straight, and on youtube sends the CDN's
arrow straight through the API Layer container (a P1 violation the judge prices at
160, less than two crossings); the border change runs legs along containers (hugs 18
to 33); pricing a foreign crossing like an anomaly (500) clears them (12 to 4) by
re-deciding layouts where iot_fleet's purple arrows loop round the top of the whole
drawing and video_conferencing grows 21 percent taller with three more crossings.
Nothing landed; the two weights are tunable now (`RDG_TUNE_W_CAPTION_EXIT`,
`RDG_TUNE_W_FOREIGN_JUDGE`) and the search's cost line reports the taken ports.

**Diagnosis.** The router's weights are not the lever while the judge sums its terms:
any repricing moves the routed scores of every candidate, the bets re-decide, and the
drawing that wins is the one whose sum fell, whatever it traded. The next round is
the judge's structure, which section 1 already prescribes: P1 (a line through a
foreign container) as a gate, not a weight, and a per-drawing worst-arrow term beside
the sums, so a layout cannot buy crossings with one tour round the canvas. With that
in place the three repricings above can be measured again, each against the
instrument, which then falls or does not for the right reason.

### 2026-12-02, round 4: the judge's structure, measured and not landed

Three terms, each a tunable at zero by default (`RDG_TUNE_W_ZIGZAG` per route of four
or more bends, `RDG_TUNE_W_WORST` per bend of the worst route past three,
`RDG_TUNE_W_EXCESS` per excess bend over the simplest route), and the foreign crossing
at 500 as before, swept against the round 3 baseline (crossings 200, bends 913, hugs
18, foreign 12, close 8, zigzags 37, overbent 88):

| form | crossings | bends | foreign | hugs | close | zigzags | overbent / excess | length |
|---|---|---|---|---|---|---|---|---|
| zigzag 150 | 214 | 900 | 12 | 17 | 4 | 27 | 79 / 101 | +1.1 % |
| worst 100 | 205 | 900 | 14 | 14 | 9 | 35 | 78 / 103 | +0.2 % |
| excess 40 | 209 | 902 | 14 | 16 | 3 | 32 | 81 / 99 | +1.1 % |
| foreign 500 + zigzag 150 | 203 | 925 | 4 | 29 | 6 | 32 | 84 / 114 | +1.1 % |
| foreign 500 + excess 40 | 206 | 927 | 6 | 22 | 9 | 38 | 78 / 107 | +2.5 % |
| foreign 500 + zigzag + excess | 224 | 896 | 8 | 16 | 7 | 29 | 73 / 100 | +0.9 % |

Each term lowers what it names and raises crossings, which is what section 1's
"a detour must cost more than the crossings it avoids" asks for; the pictures refuse
it anyway: the zigzag charge takes ride_hailing back to its 50-crossing layout with
six parallel lines down its right side, gives warehouse two loops round its left for
three more crossings, and moves iot_fleet's storage to where its arrows loop round the
top; the gate makes video_conferencing taller with jogs. Nothing landed.

**Diagnosis, and where the lever is.** The judge chooses among a handful of candidates
per bet (title width, side columns, tiers, the fold, two spacings, three grids), and
on these fixtures every candidate carries defects; a re-weighting picks a different
defect, it does not remove one. Rounds 3 and 4 together say selection cannot fix what
generation does not offer: the arrows that loop round a container, the bundles down
one side and the long detours all come from where the placement puts a node relative
to its partners across container walls (hybrid_cloud's ALB at the far end of its
subnet from the apps it feeds; iot_fleet's storage on the wrong side of its
producers). The next round is generation: order nodes and child groups inside a
container by their outside partners and put them on the facing side, measured by the
instrument and the contact sheet, with the judge as it is.

## 19. Placement by arrival: a tied pair stacks under the member a reader reaches first (2026-12-02)

Rounds 3 and 4 (section 18) ended on generation: hybrid_cloud's ALB sits at the far
end of its subnet from the apps it feeds. Read in `compound::unit_ranks`, the cause is
one tier up. Inside the VPC the public and private subnets call each other both ways
with equal counts (ALB to the two apps; the worker to the NAT and an app to the VPN
gateway), and the tier rule keeps a tie side by side; a second rule then keeps a group
nothing above feeds *beside* the tier it feeds whenever any edge comes back from that
tier, reading the counts before the majority settled them. Side by side, the ALB can
only be ordered by the mean of its partners (the WAF far above right, the apps left),
and every arrow between the subnets runs round the private subnet's end.

Two forms of a tie-break, each behind a probe and measured on the 49 fixtures against
0710170 (crossings 200, bends 913, hugs 18, foreign 12, close 8, zigzags 37):

- *Declaration order* (the member listed first goes above, for group pairs or for every
  pair: the same result, since only groups tie on these fixtures): hybrid_cloud
  crossings 7 to 2, length 7,958 to 5,950 px, width 1716 to 1224, the public subnet
  over the private over the data subnet with the ALB dropping straight onto the apps;
  but fintech's Batch & reporting, listed before the Data stores it exchanges one edge
  each way with, is lifted into the Core domains' row (crossings 13 to 18, bends 59 to
  72, hugs 2 to 6). The listing is not where a reader arrives.
- *Arrival* (kept): of a tied pair, the member fed from outside the scope by something
  the scope does not feed back goes above; both or neither, side by side as before.
  Public is fed by the WAF; neither Batch nor the Data stores is fed from outside the
  top level, so they stay beside each other. Only hybrid_cloud changes, as above; over
  the set crossings 200 to 195, bends 913 to 911, zigzags 37 to 36, one more jog,
  everything else identical. The beside-the-tier rule now reads the settled direction
  for a pair that tied, so the lifted member is not pulled back down beside the other.

One unit test on `unit_ranks` pins the rule: a pair wired once each way ranks `[0, 0]`
with no arrival and `[0, 1]` when the first member is arrived at.

**Still open on the generation side.** The arrival rule only acts on ties; a group fed
from outside that *loses* the majority still goes below. The barycentre inside a tier
weighs a partner above the same as one beside, so a node with one partner above and
two beside can still sit at the far end from the two (the ALB case would have remained
had the subnets stayed side by side); a tier-aware weight is the next placement
candidate, with the contact sheet as its guard. Container sizing beside a taller
sibling (section 15) and title placement remain as listed.

### 2026-12-02, round 6: a tier-aware barycentre, measured and dropped

The candidate from section 19's open list: a partner beside an item (its extent along
the flow overlapping the item's, in another group) weighs more than one above or below
in the order key, both inside groups (`settle_group`) and at the top level (a unit in
the same row). Swept at weights 2, 3 and 5 against e8bd617 (crossings 195, bends 911,
hugs 18, foreign 12, close 8, zigzags 36, overbent 89):

| form | crossings | bends | foreign | hugs | close | zigzags | overbent |
|---|---|---|---|---|---|---|---|
| both sites, 2 | 211 | 891 | 10 | 14 | 11 | 35 | 80 |
| both sites, 3 | 224 | 906 | 12 | 16 | 9 | 34 | 96 |
| both sites, 5 | 224 | 884 | 14 | 18 | 7 | 32 | 88 |
| inside groups only, 2 | 222 | 880 | 8 | 12 | 16 | 30 | 77 |
| top level only, 2 | 206 | 905 | 16 | 13 | 19 | 37 | 85 |

Fourteen fixtures re-order under every form; bends, zigzags and the overbent count
fall, crossings rise by 11 to 29 (adtech 6 to 15 at every weight) and close pairs
double. Pulling items toward the partners beside them puts their other arrows across
each other, and P2 outranks P3: dropped, code reverted. The remaining placement items
are container sizing beside a taller sibling (section 15) and title placement.

## 20. The room beside a narrow tier, and a chain laid across the flow (2026-12-03)

**The instrument.** `spacing_metrics` now sums, per container, the room beside each
row of its direct items (items whose extents along the flow overlap form a row; the
box's extent across the flow less the row's, times the row's extent along it), in
thousands of px², as `box_slack` on the spacing line (`RDG_DEBUG_METRICS=1` names each
container with its rows' widest and narrowest). Over the 49 fixtures at e8bd617: 5,327
k px²; hybrid_cloud 843 k (31 percent of its canvas), ride_hailing 755 k, k8s 436 k,
marketplace 397 k. Of 89 multi-row containers, 46 have a row under half their widest.
The four worst containers share one shape, a narrow feeder row over a wide consumer
row: hybrid_cloud's Global edge column (152 px) over its two regions (1,010), ride_
hailing's trip domain (466) over marketplace and growth (1,257), k8s's monitoring and
ingress (422) over ns:shop (843), multi_region's single node (108) over four regions
(822). A layered layout cannot fill that room: the feeder has to sit in its own tier.

**The remedy that reads as drawn by hand.** When the narrow row is a single child
group that is a chain (three or more items, one per layer) and the row is narrower
than a third of the container's widest, the chain is laid out again as one layer
across the flow and the container arranged again (`Compound::flat`, in
`layout_group`): DNS, CDN and WAF in a row at the top of the Cloud account instead of
a column beside empty room. Only hybrid_cloud qualifies among the fixtures: height
2,219 to 1,979 px, its `box_slack` 843 to 557 k, one more bend, everything else on the
set identical. The chain keeps the order it was declared in. One layout test pins it:
a chain of three over two wide groups comes out on one y in chain order.

**What the instrument leaves.** The other three shapes (a narrow group of several
rows, two narrow groups side by side, a single node) have no chain to lay across; for
them the room is the price of the tier, unless the feeder is drawn beside its
consumers as a side column, which the side-column rule (`SIDE_MIN_RANKS`) reserves for
units wired to three or more tiers. Title placement remains as listed.

## 21. Titles: the room they push content into, measured; wrapping a character earlier (2026-12-03)

**The instrument.** `spacing_metrics` reports `title_room`, the sum of
`LayoutResult::group_title_shift` (how far a container's content is pushed right of
its title so an arrow from above clears the text; `RDG_DEBUG_METRICS=1` names each
container). Over the 49 fixtures at 91d48fa: 2,076 px on 15 fixtures; k8s 310 (two
28-character deployment titles over two and three icons, 149 and 157 px each), fintech
239 (External rails 117, a 14-character title over a fed 44 px icon), hybrid_cloud 193
(On-premises 73), youtube 184. Against the fixtures' widths (49,907 px) the room is
0.4 percent; what a reader sees is a lopsided box, the first node 150 px in from the
border under a title.

**A title at the right end**, measured and dropped: the layout put the title at the
right when every fed top node cleared it there with no shift (a new set on the
result, the title rectangle taking the side, the routing zones, the compaction and
both renderers following). It fires on 2 of the 15 (youtube's Data Stores, marketplace's
Data stores; elsewhere a fed node sits under the right end too), saves 128 px of the
2,076, re-decides those two fixtures' routing (youtube length +8 percent, marketplace
two foreign crossings), and a right-hand title is an unusual convention for a reader.

**Wrapping a character earlier**, kept: the title wraps onto two lines past 27
characters instead of 32 (`group_title_wrap_chars`). Swept at 24 (four fixtures move:
youtube re-routes, length +12 percent) and 27 (k8s and a 15 px change on lld): k8s
width 1,009 to 911 px, title room 310 to 138, bends 17 to 15, the two deployment boxes
flush with their content; set totals bends 912 to 910, everything else identical. One
test pins the width.

**Open.** The principled form wraps only when the title would push the content
(fintech's External rails and hybrid_cloud's On-premises would then wrap at 14 and 11
characters, which needs the decision stored per group and read by every caller of
`group_title_lines`); it would reach about 1,300 of the remaining 1,900 px.

## 22. Nearly straight arrows, counted (2026-12-03)

`spacing_metrics` reports `near_straight`: arrows of exactly two bends between two
nodes whose centres across the flow differ by less than the default node spacing
(36 px), where a slide of one node would make the arrow straight (`RDG_DEBUG_METRICS=1`
names them with the offset). Over the 49 fixtures at 330694a: 16 (video_conferencing
4, marketplace 3, adtech 2, hybrid_cloud 2), under a percent of the 910 bends; the
placement's sliding toward partners already takes the rest. An alignment nudge before
the compaction's re-route would remove at most those 32 bends, and every placement
change so far has re-decided bets on a dozen fixtures (sections 18 to 20), so none is
tried; the count stands guard.

### 2026-12-03, later: a title split on the layout's demand

The principled form from section 21's open list: in `layout_group`, when a title on
one line would push the content right (a fed node under it) and the title has twenty
or more characters with a space, the shift is computed again with the title split
onto two lines; a split that saves at least a stub is taken and recorded on the result
(`LayoutResult::group_title_wrapped`), which the title helpers, the routing's title
zones, the compaction and both renderers read. At a twelve-character floor the split
reached short titles ("Third parties", "External rails") that read worse on two lines,
and the bets re-decided twelve fixtures (close pairs 8 to 12, fintech crossings 13 to
20); at twenty, four fixtures change: title room 1,904 to 1,474 px, crossings 195 to
191, close pairs 8 to 7, jogs 6 to 5, hugs 19 to 21, zigzags 36 to 38, widths -0.3
percent; hybrid_cloud's On-premises data centre and youtube's Video Processing
Pipeline split, youtube re-routes with two crossings instead of five. Two layout tests
pin it (a long title over a fed node splits; one that cannot split still shifts).

## 23. Hooks and loops: the wrong face, and the long way round (2026-12-03)

A visual inspection of all 49 fixtures (notes and report beside the harness) found the
two patterns a reader names first: an arrow that leaves a node's side face at node
height and turns at once, or comes into a side face from above, where the bottom (or
top) with a small jog would read as one stroke; and a route that goes round a box, a
margin or the page for a target one or two rows away. Both are now counted.

`hooks` (`review::is_hook`): an arrow end on a face whose axis is not the one the two
icons are apart on (a side face while the icons' columns overlap within a stub, a top
or bottom face while they sit side by side), or on the face that faces away. Measured
from the icons, not the caption-wide boxes, else every captioned node is "stacked"
with its neighbour; the side faces of a back edge are exempt (a flowchart's loop up
the side). `loops`: routes whose length exceeds the Manhattan distance of their ends
by 30 percent or 160 px, whichever is more (the stricter `detours`, 2.5 times, fired
once on the set). `RDG_DEBUG_METRICS=1` names both, and `metrics: final` marks the
lines of the drawing that is kept among the candidates'.

Over the set at 75b725d: 101 hooks, 23 loops, every hook on an arrow the grid search
planned. The search priced a side pin at 5 and a captioned node's bottom exit at a bend
(75), so a side exit with one bend beat a bottom exit with two on every stacked pair.
`W_HOOK` (ortho.rs) now adds a bend's worth to a hook pin: hooks 101 to 70, crossings
191 to 181, foreign 12 to 10, near-straight 15 to 11, against bends 910 to 936, close
pairs 7 to 13 and zigzags 38 to 44, length +0.2 percent; eighteen fixtures change.
By eye: youtube's clients drop straight into the gateway and the data stores spread
under their services; lakehouse's partner files reach the loader straight; video
conferencing's PSTN carrier is entered from above instead of below; healthcare,
ride_hailing and fintech read the same. Measured and not kept: the hook cost at 40
(crossings 194), 100 (212), 150 (208) and 300 (212), a cheaper caption exit beside it
(foreign 12 to 16), the channel router's side-exit margin at 2 and 4 pitches (six and
seven fixtures, hooks -2, crossings +3 at 4), and charging hooks or loops in the judge
(20 and 50 per hook: three and seven fixtures, crossings 179 and 184; 100 and 200 per
loop: no change, then crossings 188). A unit test pins the hook rule.

## 24. The one slanted arrow (2026-12-03)

architecture's gateway-to-orders arrow was drawn as a straight slanted line among
orthogonal ones, and nothing counted it: `segment_orientation` returns `None` for a
diagonal and every caller skips it. The plan behind it was orthogonal in the channel
router's frame: a left exit on the gateway's caption-wide box edge, no lane between the
bands, and an entry on the orders node's top that `assign_ports` had moved under the
exit's x (a port with no lane chases the other port's coordinate), so the stub had
zero length and the route was one vertical leg down the box's edge. The renderers
draw a captioned node's arrow from its icon (`attach_point` pushes a side port inward
to the mark), 56 px to the right, and with no horizontal leg to absorb the move the
vertical became a diagonal.

Two changes. `assign_ports` leaves both ports where the plan put them when the two
faces are at right angles with no lane between (a corner route keeps its stub). And
`spacing_metrics` counts `diagonals`, segments that are neither vertical nor
horizontal, charged 300 each in `plan_score` so no candidate with one is chosen while
an orthogonal one exists; a judge test pins both the count and the charge. Over the
set: diagonals 1 to 0, six fixtures change (architecture bends 7 to 9 for the stub and
its turn, plugin_system crossings 3 to 2 and hooks 6 to 3, layout_hints' scrape arrow
enters the primary's side and its shortest arrow grows from 24 to 48 px), totals
crossings 181 to 180, hooks 70 to 68.

## 25. A parent's subclasses share one arrowhead (2026-12-03)

UML draws the generalisation arrows of one parent's children into one trunk: a short
bus beside the siblings, one line to the parent. rdg routed each one on its own, one
straight into the parent's bottom and the rest hooking into its left and right faces
(section 23's inspection, finding C). The trunk machinery for arrows written with
several ends (`trunk.rs`, a ladder outside the members' box, or at the shared node)
does the drawing; what was missing was the set. `build_graph` now forms an `EdgeSet`
from two or more inheritance or realization arrows into one parent (one style, no
step, no named port), flagged `implied`, with no rank constraint added.

An implied set is a bet, not a rule: in `plan_all_edge_routes` each one is bundled on a
copy of the plans and kept when `plan_score` is no worse. Bundling every fan as written
sets would have taken compiler_pipeline from one crossing to nine (AstNode's children
Module, Item and Expr sit on three ranks across the page, and the bus to reach them ran
across the Driver and Parser arrows) and broken two ladders in warehouse. Judged: six
fixtures change, crossings 180 unchanged, bends 940 to 935, overbent 88 to 81, length
+0.2 percent; kept are BaseNotifier's three notifiers (notification), Plugin's four
realizations and Loader's two (plugin_system), Movement's four subclasses (warehouse),
CancellationPolicy's and DomainEvent's pairs (booking) and Visitor's implementors
(compiler); dropped are AstNode's and Expr's (compiler), AggregateRoot's (booking),
PaymentMethod's (payment) and PickingStrategy's (warehouse) on some candidates.
`RDG_DEBUG_BUNDLE=1` prints each fan's score against the plans without it. A graph test
pins the set (two subclasses make one, a lone one does not, no rank constraint).

## 26. One bus, not a ladder (2026-12-03)

A bundle's members each joined the trunk on a rung of their own, a lane deeper than
the last ("so no ladder rung crosses another's drop"), which drew three to five
junction dots stacked 15 px apart on the trunk (healthcare's audit-proxy, multiplayer's
gateway, fan_arrows, k8s' ingress: section 23's finding D). A member now tees into the
rung of the member before it on its flank of the trunk, at that member's drop, so the
members share one line with a dot per member; a deeper rung only when that line is
taken (`trunk::shared_rung`, in both the ladder at the members and the one at the
shared node). Over the set: thirteen fixtures change, length 280,100 to 273,903 px
(-2.2 percent), healthcare crossings 17 to 12, hugs 24 to 21, jogs 5 to 3, zigzags 45
to 43; ride_hailing 36 to 38 crossings and video conferencing 11 to 13 on re-decided
bets, both read the same. Not pursued from the same finding: a hub icon's one face
taking three or four arrows 15 px apart (SFU, video_blobs, admissions). An icon's top
face holds three or four ports, the sources sit above, and spreading the rest to the
side faces is what the ports already do; the pitch is the look of a busy node.

## 27. The band above a container's first row (2026-12-03)

Section 23's finding F named containers whose first row sat far below the box top:
multiplayer's Telemetry 412 px, lakehouse's Serving 272 px, ride_hailing's Growth 93
px (`band_room` on the spacing line, 968 px over the set, measured against the title's
padding). Without the compaction pass there is no band, so the pass made it: its
`settle` floors a top border down by the least slack to the items it precedes, and
among those was an arrow's label that had slid up its own leg to just under the border
in the placement (the Serving box: "write back" above reverse ETL, slack 0, while the
nodes had 272). The slack is now taken over the content alone, nodes and inner
borders; the floor then pushes the label back down its leg through the ordinary
constraints. Over the set: band_room 968 to 135, eleven fixtures change, length -0.6
percent, overbent 82 to 79, crossings 180 to 178, hugs 21 to 26 (ride_hailing's bets
re-decided, 3 to 8; it reads the same). A compaction test pins it.

Measured and dropped on the way, before the cause was found: keeping the channel
router's tracks out of a group only one end of the arrow is in (one fixture changed,
band unchanged), and raising the search's price for a leg inside such a group from
0.1 to 1 and 3 px (crossings 194 and 183, band_room up). The band was never the
routers' lanes.

## 28. Chain snap and repeated labels, measured and dropped (2026-12-03)

Section 23's findings G and I. The final drawings carry eleven nearly straight arrows
(offsets 16 to 34 px: adtech's SSP to gateway, hybrid_cloud's standby ALB to app,
k8s' ingress to web-1). A nudge before routing that slides the target, else the
source, onto its partner's line when the row has the room and no other partner already
lines up with it (`align_near_straight`, tried in `compute_layout`) changed thirty
fixtures: near_straight 11 to 10, crossings 178 to 210 (ride_hailing 35 to 49, fintech
14 to 21), close pairs 10 to 15, hooks 69 to 72, against bends 929 to 904 and length
-1.1 percent. Section 22's prediction held: a placement change re-decides the bets
everywhere, and the one arrow it straightens is not worth that. Dropped.

Repeated labels: the same text on two arrows leaving (or entering) one node drew
twice, 20 px apart (kubernetes_cluster's two "scale signal"). Folding at two instead of
three (`annotate.rs`) removed a label in sixteen fixtures, among them state machines
where the two arrows are two transitions into one state ("withdraw" from Draft and from
Submitted, "cancel" into Cancelled) and the one left unlabelled misreads. Dropped; the
fold stays at three, where the middle arrow of a fan carries the text. The sequence
notes stretched over 760 px (blue_green, saga) are written `over: [a, b]` and span the
two participants named: by spec.

## 29. Two containers under one outside feeder stand side by side (2026-12-03)

A second inspection with new fixtures (beside the harness: `fixtures/`). A deployment
nested four deep, two regions under one DNS, came out as a strip 609 by 2,312 px:
the US region stacked under the EU region because of the one replication arrow
between their databases, and the failover label sat 450 px from its arrow. The rule
that keeps two sibling groups side by side across a light link (section 19,
`SIBLING_LINK_MAX`) asked for a shared feeder *inside* the scope; the DNS sits outside
the account. `RankHints::fed_by` now carries each item's outside feeders (the ones
behind `upstream`), and two groups fed by one of them count as siblings too. The
fixture (now `examples/deep_nesting`) comes out 809 by 1,404 px with the regions side
by side and no crossing.

It is a bet (`LayoutConfig::outside_siblings`, the "stacked siblings" variant in the
review's list, `RDG_DEBUG_SIDE=1` prints the verdict): two domains under one gateway
may route better stacked. Forced on, fintech and ride_hailing changed (crossings 178
to 187 over the set); judged, ride_hailing keeps its stacked drawing (the variant wins
alone, but the other bets are tried again on top of it, and no pass-through on the
stacked tiers wins back) and fintech keeps the pair: its three domains in one row with
the stores beside them, 2,561 by 1,990 px to 2,195 by 1,683, crossings 14 to 17. Set:
crossings 178 to 181, length -0.9 percent. A unit test pins the rule and its report.

## 30. A route that leaves its own box must come back (2026-12-03)

Of the loops left after section 23 (lakehouse's Airflow to dbt out of its Compute box
and back with 65 px of gutter free inside, netflix's CMS to catalog, deep_nesting's
ALB to the second app round the whole account), the search's cost breakdown
(`RDG_DEBUG_ORTHO=costs`) showed the cause: an own-border crossing costs 12, so out
and back costs 24 against a lane inside the box that runs beside a node (`along_node`)
or a border; and the lane nudge then centred the lone outside leg in the free space
beyond the box (Airflow's leg slid from x 1162 to 1426). `Constraints::both_groups`
now names the groups both ends are in, and crossing one of their borders adds
`W_EXCURSION` (300) per crossing. At 100 the lakehouse loop stayed; 300 and 1,000
agree: three fixtures change, loops 21 to 19, bends 940 to 933, crossings 181 to 180,
hugs 29 to 36 (the inside lanes run beside nested borders; deep_nesting takes six of
the seven). By eye all three read better: Airflow to dbt runs down inside its box and
the Serving box sits beside Compute; CMS to catalog stays inside Content Operations;
deep_nesting's second apps are fed inside their regions and the failover label sits
beside its source.

Measured first and dropped: a lane nudge that leaves a lone leg where the search put
it instead of centring it (crossings 181 to 194, the centring is what keeps legs off
each other), and letting the simplifier take an equal-bend alternative that crosses
fewer borders (hooks 73 to 83, close pairs 10 to 15 on re-decided bets).

## 31. Labels, hugs and self-loops: looked at, left (2026-12-03)

Label anchoring (inspection finding I). The placer already prefers the start of an
arrow (`0.15` per px along the route in `annotate.rs`), so a label 300 px from the
target (kubernetes_cluster's "DNS resolve", "svc routing") sits where a reader starts
following the arrow, by design. The placements that cost most on the final drawings
(`RDG_DEBUG_ANNOTATE=1`) are youtube's "HTTPS video playback", floating because its
arrow shares a lane with another the whole way, and deep_nesting's replication and
failover labels, priced for the perimeter they sit on and placed beside their arrows
since section 30. Nothing to change in the rule.

Border hugs (finding, sections 18 and 27: 12 at the branch's start, 36 now). On the
final drawings they are lanes beside nested borders (deep_nesting eight, ride_hailing
eight) and legs within the 22 px band of a box edge. The search's price for running
beside a border (`W_ALONG_BORDER`, 2 per px) at 4 and 8 takes hugs to 20 and 12 but
crossings to 190 and 200 and loops to 28 and 25; a wider border lane (`BORDER_LANES`
2) takes hugs to 30 for crossings 196 and close pairs 18. A hug is the look of a lane
beside a box, and every lever that removes it sends the arrow somewhere worse. Left.

Self-loops (the new LR fixture's scheduler "tick"): one arrow in one fixture, drawn
as a small hook under the icon with its label touching the caption. No fixture in the
bundled set has one; left as a note.

## 32. The far-end badge is hollow (2026-12-03)

A numbered arrow longer than 600 px carries its step twice, at the source and again
before the arrowhead (`END_BADGE_FROM`), so the number can be read at either end. Drawn
alike, the two read as two arrows with one number (ci_pipeline's 4, 8 and 9,
clickstream's 7, the LR flowchart's 6, 11 and 15: inspection finding I). The far-end
badge is now hollow in both backends: the badge colour as a ring and as the number,
the canvas behind, 0.8 of the size as before. An echo of the badge at the source, not a
second step. No metric moves; both backends' badge tests check it.

## 33. Wrapper-group voids, looked at, left (2026-12-03)

The last finding of the inspections: a wrapper holding sub-groups a third to a half
empty (ride_hailing's Core platform services with Trip domain alone in its top row set
right, kubernetes_cluster's app namespace with the autoscaler alone top right). The
room beside each row is measured (`box_slack`, section 20): 4,977 k px² over the 50
fixtures, ride_hailing 760 k, hybrid_cloud 546 k, k8s 391 k. In every case the row
that leaves the room holds one child placed under its feeder by the barycentre (Trip
domain under the gateway, the autoscaler beside the frontend) and feeding both
children of the row below, so it cannot join that row; sliding it to the wrapper's
edge would trade the room for a slanted feed and a longer drop, which section 22's
near-straight measure and section 28's chain-snap trial already priced. The one form
that was a defect, two siblings stacked for a light link under an outside feeder, is
section 29. Left.

## 34. An arrow keeps a gap from the border it runs beside (2026-12-03)

The complaint: arrows running parallel to a container border with no gap, or an
uneven one — in deep_nesting the ALB-to-app arrows lay on the AZ boxes' sides, in
lakehouse the CRM export ran down the Ingestion box's left edge for 600 px, in lld a
trunk lay along a crate's top. The judge's `border_hugs` (section 11) counted 36 over
the 50 fixtures, and the per-hug distance printed under `RDG_DEBUG_METRICS=1` showed
seven of them within 2 px of the line and sixteen within 10. Four separate causes,
found by printing the hugs the search router itself leaves (none within 4 px) against
the final drawing's:

- *The cost model could not tell on from beside.* Running within a lane of a border
  cost a flat 2 per px, the same on the line as 20 px off it, and every group border
  is a grid line. The along-border price now grows as the gap shrinks: 2 per px at a
  lane's distance rising to 3 on the line (`W_TIGHT_BORDER`, 1 per px at zero gap);
  a title strip counts as zero gap. At 2 and above the search left more borders but
  crossed more (183, 188 at 4, 188 at 8); an extra price inside the 4 px smear band
  (8 per px) moved nothing the graded one had not.
- *The grid had no line in a narrow corridor.* Between a nested box's side and its
  parent's, 32 px apart, the only lines were the two borders themselves: a midpoint
  line was added only to gaps over twice the stub clearance. Every gap of 20 px or
  more between two border lines (the outermost lines included) now gets its middle
  line. The same rule for gaps beside one border — a border and a node, say — was
  measured and dropped: it gave iot_fleet a loop and adtech three crossings.
- *The nudge gave up.* A segment with open space on one side was skipped outright;
  one with a border under it and a title strip beside it was pinned, since the
  border counted as lying on the open side. Now a corridor too narrow for a full lane
  off both sides takes its middle, a border exactly under a segment counts as lying
  on the side with less room, and a leg with open space on one side backs off the
  other side's limit by a lane and no further.
- *The spread pass and the simplifier put legs on borders.* Spread walks a blocked
  leg back from its target a pixel at a time and took the first spot that touched no
  *new* border, so a leg already within a lane of one stopped on the line; now a move
  may not bring a leg nearer than half a lane to a border it is already beside. The
  simplifier chose fewer-bends candidates on grid lines regardless of borders; a
  candidate may not run along more borders than the route it replaces.

Over the 50 fixtures: border hugs 36 to 20, of which one within 2 px (hybrid_cloud's
app-to-directory leg, 95 px long, in a 4 px corridor between two nested left sides)
and deep_nesting's two app-to-database legs in the 8 px corridor between its two
private boxes' right sides, where no line is a lane off anything; crossings 180 to
177, foreign unchanged at 10, close pairs 11 to 13, jogs 4 to 7, length within 0.1 %.
Render time 20.6 to 21.1 s for the set.

## 35. A side exit's line through the group's padding takes the padding's room (2026-12-03)

The complaint, from a picture: hybrid_cloud's LDAP arrow leaves app (az-a) by its
left face, runs 75 px down the private subnet's left border at 1 px from it, then
steps 12 px right under the subnet and drops into Active Directory — three bends where
one would do, on the border the whole way.

Traced, stage by stage (a temporary probe printing the edge's path after each pass of
`plan_all_edge_routes`, then of the channel router's phases):

- *The kept plan set is the channel router's.* Its set scores 2138–2489 against the
  search's 2590–4119 on every variant of this fixture, so the search router's clean
  one-bend route for this edge (which spread then parts 8 px from the border) is never
  what the drawing shows. The compaction pass carries the shape it is given.
- *The channel router's line is the target's box centre.* The line through the band
  between is picked from the target's centre (154) and the source's; the target's
  label-wide box is centred 2 px inside the subnet's left border. `side_faces` then
  carries that line up through the source band for a side exit although nothing in
  the band's 32 px padding is an allowed lane (a lane there would need the border lane,
  22.5, plus the lane clearance, 18): the exception for a line within 1.5 clearances of
  the face lets it through, on the border.
- *The jog is the title's doing.* The on-premises group's title covers the left end
  of Active Directory's top face, so the face starts 1 px right of the line; the lone
  port goes to the face's centre (165.8) and `snap_runs` cannot pull the run over,
  because the source band allows nothing there. The 12 px step is the difference.
- *Why a side exit at all:* leaving a captioned node's bottom face costs a bend
  (`W_CAPTION_EXIT`) and both bottom port slots lie within a pitch of the cache arrow's
  port (`W_PORT_TAKEN`, 400 each), so the left face is the only sane exit, and the
  32 px padding cannot hold a leg 24 off the node box and 22.5 off the border.

The rule (`channels::padding_middle`): a side exit's or entry's line that runs through
the group's padding — between the face and the nearest border of a group the edge is
in, or within a lane past that border — takes the padding's middle, pushed to a pitch
off the face when the middle leaves the stub shorter than that, provided that puts it
farther from the border, every band of the run allows it, and the port at the run's
far end can sit on it. The lanes move only once the side exit's own checks pass: a
first version moved them before, and an arrow in docs/architecture whose line lay
under another node (refused as a side exit, rightly) came out 59 px off its target's
centre. One unit test: a node at its group's left edge, a target below and to the
left with a row between, the line a pitch off the face and the target entered on it.

Measured and dropped, both for the same reason — room moves whole layouts:

- *Group side padding of what a leg needs, 47 px (24 clearance + 22.5 hug band),
  everywhere:* crossings 177 to 192, hugs 20 to 22 (deep_nesting 11 to 2 but iot 1 to
  4, ride_hailing 2 to 5), width +3 %, length +4 %. At 40 px much the same.
- *Placing a unit alone in its tier under the one partner its edge could run straight
  to* (a geometric `drops_straight` — a stub's width of clear air along the flow out
  of the unit — weighting that edge's pull 1 against 0.05 for an edge that will bend
  whatever the place): crossings 177 to 188, foreign 10 to 16, loops 23 to 30, 15
  fixtures move, and hybrid_cloud's own LDAP went round the outside of the cloud: the
  two units chase each other across the placement sweeps.

Over the 50 fixtures only hybrid_cloud changes: bends 23 to 21, jogs 1 to 0; set
totals jogs 7 to 6, bends 931 to 929, length −25 px, hugs 20 (the LDAP leg is now
14 px from the border, inside the judge's 22.5 px band still, clear by eye). What is
left is placement: Active Directory sits 62 px left of app (az-a), so the arrow bends
once however it is routed; and a 32 px padding never holds a leg a lane off both the
node and the border, which is why the remaining hugs are the 12–22 px ones in nested
paddings.

## 36. A fold's continuation enters the next column by whichever face is straighter (2026-12-03)

From the user's second look at the whole set, four defects and an audit:

- *lld: the "acyclic CompiledGraph" arrow loops over the top of the layout column to
  enter Sugiyama Hierarchy from above, when its left face is right there.* The fold
  (section on strips) hinted "top" for every continuation landing on the next column's
  first tier, by analogy with text; the hint also sent the whole diagram to the search
  router. With the hint gone the router takes the gutter between the columns and the
  left face: 5 bends to 2, 400 px shorter. Only lld changes over the 50 fixtures. The
  hint, its `LayoutResult` field and `Columns::entry` are removed; the lanes up the
  gutter stay.
- *fintech: API gateway, channel BFF, payment-orchestrator and fraud-detection are
  15–18 px off one spine.* Within the Payments group each layer is placed by the mean
  of its partners' targets (`settle_group`); the orchestrator has eight partners,
  seven of them to the right and below, so the mean is nowhere near the BFF above or
  the fraud service below, and the single arrows in and out each step sideways. A
  spine (the longest chain, as the flat layout's `spine` pin does) would need its own
  priority here; not done this round.
- *healthcare: the audit-proxy fan looks odd at its joints.* Three of its five members
  enter their targets by a side face rather than the top: the Clinical domain's title
  swallows patient-service's left top pins (the title zone is an obstacle inflated by
  a clearance), the search router paid crossings for the top entries elsewhere, and
  the bundle keeps each member's tail as routed, so the bus ends in bends into side
  faces instead of drops. Not changed this round.
- *hybrid: the S-bends between app (standby) and RDS replica, and into it.* The two
  subnets are single-item layers of VPC B, each left-packed: the replica's target is
  the mean of app (standby) above (+34) and RDS primary beside the region (−203),
  clamped to 0, so the replica sits 48 px left of the app. Every way of lining the two
  up was measured and lost on the set — see below.

Measured and dropped (all against the committed state, crossings 177):

- *Same-tier partners ignored in a group's within-layer placement:* crossings 224,
  12 fixtures move; also for the order (ordering kept, position only): 203.
- *Each partner's target clamped into the layer before averaging, then snapped onto
  the nearest along-flow partner within a pitch:* near-straight pairs 16 to 7, excess
  106 to 92, but crossings 196 (ride_hailing 31 to 49 as its whole shape changes,
  lakehouse 3 to 8), foreign 10 to 18. Clamp alone: 203. Snap alone: crossings 173 but
  hugs 23, close pairs 16, near-bend crossings 8. Along-flow partners only, lateral
  ones as a fallback: 206/207. Lateral partners clamped only: 199/209.
- The lateral pulls these variants weakened keep items near the side an arrow from
  the neighbouring unit arrives on; losing them costs crossings across the set even
  where one arrow straightens.

The audit of fixed numbers (`rg` over `const` in the crates): 104 numeric constants.
About 30 are cost weights of the search router, the judge and the badge placer
(`W_BEND` 75, `W_CROSS` 100, `W_PORT_TAKEN` 400 …), dimensionless and relative to one
another; about 40 are raw pixel thresholds (`CORRIDOR_MIN` 20, `NEAR_BEND` 20,
`SAME_LANE` 4, `DETOUR_MIN_EXCESS` 160, `LONG_RUN` 160, the badge margins, the
tolerances); the rest are counts and ratios (sweeps, fold tiers, aspect bounds). The
geometry the drawing is built from (padding, pitch, clearance, lanes, port spacing)
comes from the design tokens and scales with the unit and the fonts; the raw pixel
thresholds do not, and the weights adapt to nothing about the diagram beyond the
variants the review judges (routers, spacing, fold, side columns, compaction). Making
the thresholds token multiples is a mechanical change checked byte for byte; making
the weights answer to the diagram's nature is a design.

## 37. Thresholds are design units (2026-12-03)

The audit in section 36 counted about forty raw pixel thresholds among the constants.
Those that are distances now come from the tokens' unit (`DesignTokens::px`), so a
theme with a larger unit scales them with the drawing; the costs stay plain numbers
and the sub-pixel tolerances (`TOL`, `EPS`, `SNAP`, `SAME_LANE`, a stroke's worth)
stay pixels, since they are about rendering precision, not the design's scale.

Converted, as unit multiples: the corridor minimum and the near-bend reach of the
search router (2.5), the detour excess (20), the overlap minimum of the review, the
polish and the de-overlap pass (1.5), the parallel-run minimum and the long run of the
spread pass (1.5, 20), the track share gap (3), the stub's air and the clip margin
(0.5, 0.75), the caption clearance (0.75), the badge air, own margin, end zone and reach
(1, 0.75, 1.25, 75), the far-end badge threshold (75), the label's bend clearance,
leader distance, branch reach and span padding (1.25, 2, 5, 8), the legend's item gap
(2.5), the line-jump radius (0.625) and the cylinder cap, which already was a token but
was ignored for type-based cylinders. Where a free function had no tokens the value is
a parameter; `clip_margin`, `caption_clearance`, `min_parallel` and the review's two
thresholds are functions of the tokens.

Checked byte for byte: every fixture's SVG and draw.io output, 100 files, identical
before and after at the default unit. The check caught the one mistake on the way: the
leader threshold's constant changed to units while one comparison still read it as
pixels, and every label two pixels off its line grew a leader. What is still raw: a
few inline literals (the 16 px badge start and the 140 px short arrow in the badge
drift, the legend's 30 px swatch width, the label gap table's 45/90/110/130 costs are
costs), and the weights, which adapt to nothing about the diagram.

## 38. A chain of single items in a group lines up (2026-12-03)

The complaint (section 36): hybrid_cloud's app (standby) and RDS replica, each alone
in its subnet, stood 48 px apart, so the arrow between them was an S; fintech's BFF
and payment orchestrator likewise. Inside a group each layer was placed at the mean
of every partner's target, and the replica's partners were the app above (+34) and
the primary in the region alongside (−203, clamped to 0): a sideways pull decided a
vertical arrow's shape.

The rule, in `settle_group`: an item alone in its layer with exactly one partner
before it along the flow sits straight under that partner; and a chain of single
items settles on its widest member, which fills the group and cannot move, each item
above it lining up over its child and each below it under its parent. Partners beside
the tier (the primary) keep their say in the order and in every other item's mean,
which is what the earlier variants lost (section 36: crossings 196–224). Measured
against the state before (177 crossings): crossings 182, bends 928 to 905, excess 105
to 92, near-straight pairs 16 to 7, jogs 6 to 3, zigzags 46 to 44, length −1.6 %;
border hugs 20 to 28 (four within 10 px: a line the channel router lays on a port
beside a subnet border, the next round's subject), close pairs 13 to 16. ride_hailing
takes a different shape (aspect 0.80 to 1.18, length −25 %, zigzags 8 to 4, crossings
31 to 32), compact rather than tangled by eye. Region B's four nodes now stand on one
vertical line; fintech's BFF and orchestrator do too. One unit test: a region whose
replica is the widest box of its subnets stands under its app.

Measured and dropped: the same rule for an item with siblings (the first in order
takes the parent, the rest pack after it): crossings 186, near-bend crossings 9, and
fraud-detection under the orchestrator but the orchestrator still 207 px off the BFF,
since the Payments group's own place is the mean of eight cross edges. A spine (the
flat layout's heaviest chain, cut at sideways hops, pulled to one line at ten times
the weight at both levels): hugs 38, crossings 187, and the chain not even straight —
one line across side-by-side groups over-constrains them. The sibling case and the
group's own placement under its one feeder are the open halves of the fintech spine.

## 39. A hug on the line costs twice one with room, and tracks keep off borders (2026-12-03)

Two of the four tight hugs left by section 38 traced to the same two gaps. The
tracks pass (section 13, step 2) spaced its tracks about a gap's middle with no
regard for group borders, so a track could fall on a border line; a track now keeps
the hug band off every border its leg would run beside, moved to the band's edge on
the side it was on. And the judge charged every hug 40 points whatever its distance,
so between a variant with a leg on a border line and one with the same leg 20 px off
it had no preference, and multi_region's ALB-to-app leg lay on the public subnet's
side (0 px) in the kept variant. A hug now also adds its tightness — 1 on the line,
fading to 0 at the band's edge — charged another 40 (`W_TIGHT_HUG`), so a hug on
the line costs twice one with room.

Over the fixtures: hugs 28 to 16, of which two within 10 px (adtech's lake-to-enrich
leg at 8, ride_hailing's ETA leg at 3); crossings 182 to 183, bends 905 to 909,
loops 23 to 27, length +0.4 %. deep_nesting's eleven hugs go: its arrows now run
round the AZ boxes through the region's padding instead of down the 8 px corridors
between them, four loops and a third more length for lines a reader can tell from the
boxes. multi_region's drop stands 20 px off the subnet.

Looked at and left, the healthcare fan (section 36): a comb — each bundled member's
routed tail replaced by a straight drop from the rung into the face that looks at it,
on a free port slot, when the drop and the rung clip nothing and cross nothing — was
built and measured. It never fires on the healthcare fan (the orange event arrow runs
a lane above the bus, so every rung extension is crowded) and fires on the ER
diagrams' fan-ins, where it costs bends (warehouse 35 to 40). Dropped. The fan's
side entries remain: the Clinical domain's title keeps patient-service's top out of
reach of the router, and the others pay crossings for a top entry. A pin penalty for
a port on a border line was tried too and changed nothing: the port in question sits
below the subnet, only its approach runs on the border.

## 40. A bundle's members drop straight from the bus (2026-12-04)

The healthcare fan (section 36, the user's second defect): audit-proxy's five arrows
into the Clinical domain joined one bus, but three members kept the tails the search
router had given them — a route leaving the proxy's side face and arriving at the
service's side face, since the per-edge search prices faces by its own far end: for
patient-service the side-to-side path was shortest and crossed the same orange event
arrow as the drop, so nothing in the costs told them apart. Forcing a fan's members
onto the fan's face in the search (a face restriction, then a penalty of one and two
bends' worth) was measured and lost on the set every time (crossings 183 to 187–233):
the search cannot see the bus the bundle will draw, and where no bus forms the forced
face is simply the wrong one.

The bundle step owns the bus, so the tail is re-drawn there. After bundling, each
member's tail — from its junction on the bus to its own end — becomes a straight drop
from the bus into the face that looks at it (the top for a bus above the node), on the
face's middle port or the first free port a pitch out, when the drop and the bus piece
to it clip no node or title, the drop runs no closer than a lane to a parallel leg, and
the new tail crosses no more arrows than the old one did. A drop whose bus piece would
retrace a line already there starts at the drop instead. The round-28 comb demanded a
tail that crossed nothing and a rung piece clear of every parallel line, so a bus with
another arrow a lane above it never qualified; this one asks only that nothing get
worse. Fan-ins mirror it (a member's climb from its bottom face to the bus).

Over the fixtures: crossings 183 to 180, bends 909 to 898, near-bend crossings 8 to 6,
close parallels 16 to 12, hooks 77 to 75, length −0.7 %. healthcare's patient and
encounter services are entered by straight drops (results stays a side entry: its
column is under orders-service's caption); notification's subclass arrows form the
UML bus with every subclass on a straight line; warehouse's strategy and movement
fan-ins join by straight climbs; fintech's BFF fan and the game backend's gateway fan
drop straight. healthcare's bends rise 54 to 58 for a picture with three clean joints
and no close parallel; nothing else loses.

## 41. A leg keeps off the border it is already near (2026-12-04)

The two tight hugs section 39 left, traced stage by stage with a per-stage path probe
(the route after the search, the tracks, the spread, the siblings, the bundle, each
compaction pass, the polish). ride_hailing's ETA leg: the search put it 8 px inside
the trip domain's border, in the only corridor there is between the border and the
leg's own stub (the padding is 32 px, the stub 24), and the spread pass's lane
alignment then slid it to 3 px: that step checked only that a move touched no border
the leg was not already within a lane of, while the apply step beside it also forbids
coming nearer than half a lane to one. adtech's lake-to-enrich leg: the same slide,
toward the campaign box's border, on a four-bend route the compaction later folded to
two. The alignment now keeps the apply step's rule.

With the slide gone the ETA leg still stood 8 px inside the border, where the search's
nudge had left it: no lane fits between the border and the stub, and the nudge took
the corridor's middle (section 34). A leg squeezed inside a group between its border
and its own stub now steps out to the lane outside that border, when the room is there
and the step enters no other group (a leg in the gutter between two boxes keeps the
gutter's middle, as before). One unit test for the step; the alignment guard mirrors a
tested rule.

Over the fixtures the totals are flat (crossings 180 to 181, bends 898 to 896, hugs 16
to 15, foreign crossings 12 to 10, excess bends 95 to 90): adtech's events line runs
clear of the campaign box and its route loses two bends, ride_hailing's ETA leg stands
a lane outside the trip domain; adtech's lake arrow takes a loop 67 px wider for it
and a 13 px hug appears on its dashboard line, in the band's outer half.

Measured and dropped on the way, the two halves of fintech's spine (section 38): a
chain child — of the next layer's items fed by a single item alone, the one heading
the most nodes downstream, which the item lines up over when that row fills the group
or lines up over its own child in turn — cost 10 crossings alone (180 to 190) and 20
with its sibling half, which weights that child's pull above its siblings' together so
it sits under the parent when the row can move: crossings 183, hooks 75 to 86, loops
26 to 33 alone. In fintech the Payments row fills its box, so lining the orchestrator
over fraud-detection moved the group off the BFF instead (orchestrator 92 px off it):
the spine across side-by-side groups over-constrains them, as section 38 found. The
gateway-to-BFF step (60 px) and the orchestrator-to-fraud step (45 px) stay.

## 42. A chain runs on through the child that carries it (2026-12-04)

Fintech's spine, second attempt. Section 41 dropped a chain-child rule that lined a
lone item over whichever child it fed alone headed the most nodes: it cost ride_hailing
12 crossings, where trip-service lined up over matching-service (4 nodes downstream)
instead of eta-service (3), a near tie, and marketplace 3, where the chosen child
headed one node. Where the rule won — fintech (BFF 21 against the identity service's
1), iot (MQTT 14 against 0, the anomaly detector 7 against 2), healthcare (audit-proxy
13 against 0) — the child was dominant by a wide margin. The rule now asks for that: the
chain child heads at least two nodes and at least twice what the rest of its row heads
together; otherwise the row is a fan and the parent keeps its mean. A single child
still lines up as section 38 had it. Over the fixtures: crossings 181 to 176, bends 896
to 878, zigzags 47 to 41; fintech's API gateway, channel BFF and payment orchestrator
stand on one vertical line, iot's crossings 7 to 3, healthcare's bends 58 to 48.

The new layouts exposed two routing gaps, both the same shape: a stage that
straightens a route compared border hugs by count. The route simplification (section
17) swapped a five-bend route for a three-bend one whose last leg ran 135 px along the
Clients box in the game backend, 6 px off its border, because the old route already
brushed that border's end for 26 px and one hug is no more than one. The jog removal
before the nudge never looked at borders at all. Both now compare the length run along
borders, and jog removal refuses a move that hugs a border the old leg did not.
Hugs 17 to 7 over the set, foreign crossings 10 to 6, crossings 176 to 172, at a cost
of 16 bends, mostly ride_hailing's (86 to 94), whose purple store arrows now take
wider loops; adtech's and the game backend's lines stand clear of their boxes.

The fourth node of the spine, fraud-detection, stays 43 px off the orchestrator. Its
row (fraud, sanctions, fx: three leaves) has no dominant child, and the two ways to
line it up both lost: letting a chain run on through the first leaf when the siblings
head nothing (the orchestrator moved over fraud-detection, and the Payments group,
placed by the mean of its eight cross edges, did not follow: the orchestrator 135 px
off the BFF, fintech 14 to 21 crossings), and a weight that pulls the chain child under
its parent when the row can move (nothing in fintech, where the row fills its box;
video_conferencing traded 2 crossings for 3 loops elsewhere). The orchestrator's
first leaf is the first in declared order and nothing in the graph makes it the
spine's continuation; a parent centred over a fan of leaves is the shape a reader
expects, and that the orchestrator cannot have either while it stands under the BFF.
Measured and dropped (sweeps r31leaf, r31leaf2, r31leaf3, r31stuck, r31sib).

One more thing the new layouts turned up: the judge's port pitch counted a bundle
member's end on the bus as a port on the shared node's face (its stale port fraction),
so a comb drop at the face's middle read as two ports 0 px apart and the review's
cramped check vetoed the variant. An end on a bus holds no port; the judge now skips
it. ride_hailing settles on a different variant for it (crossings 31 to 34, three
hugs of 15 to 20 px).

Whole turn: crossings 181 to 175, bends 896 to 899, hugs 15 to 9, foreign 10 unchanged,
zigzags 47 to 46, near-straight pairs 8 to 13, excess bends 90 to 108, length −2.0 %.

## 43. Two nearly aligned ports become one straight line (2026-12-04)

The S-bends again (the user's fourth defect): thirteen Z routes between nodes whose
centres stood 3 to 34 px apart across the flow. Traced on fintech's branch-to-gateway
arrow (11 px): both faces had a pin on a shared column, and the search found the
straight route at cost 372 when offered only those pins, yet returned a Z at 518 with
every pin — the WAF's arrow, routed first (shortest first), had taken the gateway's top
centre and the straight column crossed its approach. More rip-up rounds changed nothing
(sweeps rr1, rr4). Routing nearly aligned edges first fixed seven of the thirteen and
lost six crossings, and on fintech it flipped the review's layout bet to the compact
variant, which cannot hold the spine (the orchestrator 148 px off the BFF): dropped.
A judge term for a Z into a single-parent node, at 55, 100 and 150 points, never
brought the spine variant back and cost crossings at every weight: dropped (cs0–cs150).

What stays is a simplification candidate (section 17): where a Z runs between two
faces that share a column (or row, left-to-right) within both faces' port ranges, the
straight line on that column with both ports slid to it, the ports' middle first,
then the range's ends and the columns a pitch off each port the faces already hold,
the first that is a pitch clear of those ports; it then passes the simplification's
usual tests (clear of boxes, no new crossing, lane, hugs, length). The chosen ports
move with the line. Over the fixtures: crossings 175 to 173, bends 899 to 885, foreign
crossings 10 to 6, excess bends 108 to 101, nearly-straight pairs 13 to 11; marketplace
and ride_hailing each lose one, fan_arrows two crossings. The seven left are pairs
whose shared column is taken (fintech's gateway top by the WAF's arrow, 11 px) or whose
faces share none (34 px). One unit test.

## 44. A cycle is broken at the edge that returns furthest back (2026-12-04)

A survey of all fifty drawings for the next visible defect: lakehouse_pipeline, a
left-to-right flow, had its Sources container stacked on top of Ingestion in one tier,
so every source's arrow left by the side, ran down the margin and hooked into the
loader from the left (eight hooks, two loops). The two containers shared a tier
because they fed each other: the cycle CRM, batch loader, raw tables, customers, sales
mart, reverse ETL, CRM had been broken by reversing CRM-to-batch-loader, the forward
step, instead of the write-back. The breaker ran a depth-first search in declaration
order and reversed whichever edge closed a cycle; the first root, the app database,
reached the CRM through the write-back before the search ever started at the CRM, so
the closing edge was the forward one. (Section 36 of the compiler notes chose the
search over a degree heuristic for exactly this reason — a retry decision once landed
at the top of its chart — but the search only honours reading order from the root it
happens to leave from.)

The breaker now finds one cycle at a time and reverses, of that cycle's edges, the one
that returns furthest back in reading order: the edge from the latest-declared node to
the earliest, since authors list a flow in the order it reads and the return is the
edge that goes back up it (ties, and a cycle with no edge going back, keep the closing
edge). Then it searches again until no cycle is left. Over the fixtures only two of
the twelve cyclic ones change: lakehouse's Sources and Ingestion stand in their own
tiers (hooks 8 to 2, loops 2 to 0, bends 28 to 26, one crossing more, the page 13 %
wider) and ml_training's retrain loop runs the same way with one bend fewer. Totals:
crossings 173 to 174, bends 885 to 882, hugs 10 to 9. One unit test: a cycle entered
through its return from a root declared before its head keeps its forward steps.

## 45. A tier gap makes room for the runs into a side column (2026-12-04)

The judge's close-parallel pairs, listed for the first time (a `close:` line per pair
under `RDG_DEBUG_METRICS`): seventeen over the fixtures, three in fintech, one of them
two lines 5 px apart for 494 px. Those were the orchestrator's arrow to the payments
store, the ledger's EntryPosted event and the PaymentMissed return, all running along
the 74 px gap between the Core domains box and the batch row, with a hug band to keep
off each border and 29 px left for three lines. The gap is sized for the arrows that
turn in it, but those are counted among the arrows between tiers, and the stores box
is a side column — a sink wired to several tiers that hangs beside them — so its
arrows were in no tier gap's count. Every arrow from a tier into a side column now
counts as a turn in the gap under that tier, as wide as the tiers (where the run lands
is the router's choice; the gap above takes it as often, and is then over-provided).
Only fintech changes: close pairs 3 to 1, bends 63 to 58, loops 4 to 2, zigzags 5 to
3, the page 79 px taller. One unit test: three first-tier arrows into a side store
get a gap for three runs.

Measured and dropped this round: weighting a node's pull toward its parents above
its pull toward its children (0.5, 2 and 3 times: bends +14, hugs +5, or crossings
+15); a snap after the layout that slides a node with one parent under it when within
two to four units (bends +5 to +15, hugs +3, marketplace and video worse by eye). The
173 single-port faces whose arrow meets them a pitch off the middle are the same
misalignments, absorbed by a slid port; neither lever moved them without a cost.

## 46. A label that would float takes its line (2026-12-04)

The JSON report's advisories and the quality block over the fixtures: six tangled
routes (over five bends) and four floating labels — hospital's "attends", library's
"reserves", ride_hailing's "multiplier", each between its own arrow and another a
few pixels further. The label pass scores every spot on both sides of every leg,
on the line itself (the background masking the stroke) and on a leader, and only
afterwards tests the winner for ownership: the nearest other line must stay a lane
off, or twice the label's own distance. hospital's "attends" sits on a 68 px straight
drop between two parallel arrows; its left side is crossed by the schema's bus lines
(costs of 2,000 to 6,000), its right side was the cheapest spot at 238 and floated,
and the spot on the line — unambiguous, since the text sits on the arrow — cost more
for the same neighbour inside its band plus its own 45.

The ownership test is now part of the score: a spot beside the line whose nearest
other line is inside the attachment band costs `W_FLOATING` (150) more, so the line
itself or a leader wins where there is one; and a label on its own line is attached
whatever runs beside it, so the report no longer lists it. hospital's and library's
labels move onto their lines (floating labels 4 to 2, nothing else changes over the
set); ride_hailing's "multiplier" keeps its spot, 4 px off its line with the other
arrow 17 px away, one short of the band, where the line itself would cost more.
`LabelSpot` carries `on_line` for the renderers and the report.

## 47. A long arrow orders the layers it passes through (2026-12-05)

The advisories over the fixtures: six routes over five bends. learning_platform's
`enrolments -> quiz_submissions` had seven — the table stood left of `questions`
under the quizzes although its parents' middle pointed right, so the arrow dropped
past the row, curled up through a 64 px gap and hooked in from the side. The flat
layout (a diagram without containers) sorted each tier by its neighbours in the
tiers next to it only, so an arrow spanning more than one tier had no say in the
tiers between; the compound layout already threads such arrows through as dummies
(section 11's corridors). The flat layout now does the same, through the shared
`order_through`: warehouse's `order -> entity` went 6 bends to 3 and hospital lost
six bends, but incident_triage's "Create ticket" moved to the far side of its only
arrow's target and booking gained a crossing.

The trace showed two biases in the median sort. An item with no neighbour on the
side being sorted was pushed to the end of its tier (incident's "Escalate", whose
one arrow is reversed), and its parents' medians followed it there past the chains
beside them; it now keeps its slot. And the upper median ties a node under two
parents with a chain passing it on one side (incident's "Resolved?" over its two
ends, against the ticket chain into one of them), which the transpose step cannot
untangle once two chains converge from both sides; ties now break on the mean of
the neighbours. Both rules hold for the flat layout only, whose tiers are seeded in
topological order: on the compound layout's groups they measured worse
(ride_hailing +6 crossings, marketplace -4, hooks 73 to 84).

Over the set: crossings 174 to 166, bends 877 to 850, zigzags 43 to 37, routes over
five bends 6 to 4; learning_platform's route 7 bends to 4, warehouse crossings 8 to
3, hospital 4 to 1, compiler bends 19 to 11; off-centre ports 212 to 216 and
near-straight legs 12 to 16 are the cost. Dropped on measurement: the mean of the
two middle neighbours for an even count (crossings 179), the plain barycentre
(184), either rule on both layouts (171). Three unit tests in sugiyama.rs.

## 48. A stair takes one of its lines (2026-12-05)

The four routes still over five bends sit in containers. fintech's
`loan_origination -> ledger` (6 bends) left the top face, ran left along the corridor
above the domains, dropped into the gap between the Accounts and Payments boxes, and
there stepped 25 px sideways before dropping on: the grid search had taken one lane
to pass the box border and another to clear its lane, a stair of two legs running
the same way joined by a step too long for a jog (section 7 removes steps under
`polish_min_jog`). The simplifier's candidate shapes could not reach it either: for two
parallel faces it tries one middle line (a Z) and, past four bends, two lines at
right angles — a detour's four bends were never offered.

A stair is now a candidate of its own, drawn from the route itself: every interior
step between two legs running the same way is tried with both legs on the earlier
line and both on the later, under the same tests as the other candidates (the new
leg clear of boxes, no lane shared, no more crossings, border crossings or runs along
a border, length within the margin). A U-turn (legs running opposite ways) is not a
stair and keeps its step.

fintech's route goes 6 bends to 4 and loses a crossing; adtech's
`pacing -> budget_cache` stays at six, since the lane between the bidders and the
lane beside the campaign box do not meet (the bidder's clearance and the box's lane
overlap by nothing), which is the layout's to fix. ride_hailing settles on another
of its layout variants: hooks 5 to 2, close pairs 4 to 1, jogs 2 to 0, but one more
loop and "top up" now floats beside a lane. Set: crossings 166 to 165, bends 850 to
847, hooks 73 to 70, close 14 to 11, routes over five bends unchanged at four.
Dropped first: a gutter for the flat layout's long arrows, as the compound layout
has (section 11) — warehouse bundled its lines down one gutter, crossings 3 to 7.
One unit test in ortho.rs.

## 49. A straight line through either port (2026-12-05)

hybrid_cloud's `alb_a -> app_a2` stood straight below its parent and was drawn with
a 5 px step halfway down. Three passes each did their part. The channel router had
packed the ALB's two exits onto a 22 px face, closer than a pitch, and then would not
snap the route's two ports onto one line because the snapped port would sit "within
a pitch" of its neighbour — although it already did, and the move took it no nearer.
The search router's straight-line candidate (section 43) tried only the ports'
middle, which the same neighbour ruled out, never the line through either port with
the other end slid to it. And the spread pass, meeting the half-pixel Z the channel
router left, counted its two legs as separate (its rule joined legs across a jog
only when the jog was wider than half a pixel) and moved the lower one four pixels
to clear a lane, which is where the step came from.

Three rules, one idea: a port that stays where it is takes nothing, and a line
through a port the face already holds is the first line to try. The channel
router's snap tries the line through either port where the other face can hold it,
else the ports' middle, always within the stretch both faces share (none shared: no
snap), and refuses only a move that brings a port nearer to another than it stands;
a step shorter than a readable jog (`polish_min_jog`) is snapped, not only one
under a pitch. The search router's candidate list gains the two through-port lines,
and a port that does not move is not asked whether its spot is free. The spread pass
joins two legs across any jog under a readable one, hairlines included.

hybrid_cloud: the step is gone, bends 18 to 16. clickstream settles on its channel
plan (jogs 0 to 1: `batch -> warehouse`, whose faces overlap by nothing, which is the
layout's to align). Set: bends 847 to 845, overbent routes 74 to 73, near-straight
legs 16 to 15, hooks 70 to 71. Three unit tests (ortho.rs, spread.rs).

## 50. A node nearly on its partner's line takes it (2026-12-05)

k8s_deployment's `ingress -> web1` stem (the trunk of the three-pod fan) stood 25 px
off: the ingress namespace wanted to sit over the middle pod, the monitoring
namespace beside it wanted to sit over its api pod, the two could not both have
their line, and the placement (weighted isotonic regression, section 38) split the
shortfall by weight: ingress 24 px right of its line, prometheus 123 px left of its.
A reader does not see a least-squares optimum; a reader sees a line that lines up or
one that does not, and a step shorter than a node spacing (the review's own
near-straight threshold) reads as a kink in a line meant to be straight. Fifteen
near-straight routes across the set were of this kind.

The rule: once the sweeps have settled, a last pass over every layer of every group
and every tier moves nothing by its targets again — one more sweep by targets changed
what no reader would ask to move (crossings 165 to 169, hooks 71 to 77) — but lets
an item standing less than a node spacing off a line of its own (where a wire to a
partner on another tier runs dead straight) slide onto it where it stands, the
layer's gaps kept, its neighbours moving over as far as the gaps need. Three
guards: an item takes only the line it asked for (one wire, several to one line, or a
fan whose middle line is its mean — a wide container is not moved for one of its
many wires, which cost 13 crossings when tried); a neighbour that stands on a line of
its own is not pushed off it; and a partner with one wire (a load balancer over its
ingress) neither holds an item nor draws one — it follows, which the pass runs twice
for, groups first then the tiers.

k8s: the stem is straight, the ladder clean, the web pods line up over the api pods
(bends 15 to 13, overbent 1 to 0, the cluster 59 px wider). iot: nothing visible.
ml_training and youtube settle on other title/variant bets on the changed scores
(ml: overbent 3 to 1, near-straight 2 to 0, hooks 0 to 3; youtube: crossings 4 to 3,
close 2 to 0, bends 28 to 34, hooks 2 to 4): judged a wash by eye each, the stores
cleaner and the clients' drops looser in youtube, the serving group restacked in ml.
Set: near-straight 15 to 12, overbent 73 to 71, close 11 to 9, crossings 165 to
164, bends 845 to 850, hooks 71 to 76. The pass with the snap disabled is
byte-identical to the previous tip over all 50 fixtures. One unit test
(`snap_to_lines`, compound.rs).

## 51. A cycle of three groups is a pipeline with a feedback arrow (2026-12-05)

multiplayer_game_backend: matchmaking allocates the game servers (three wires), the
servers report to telemetry (three), telemetry's results feed the ranking back in
matchmaking (one). The tier rule for groups that call each other both ways — share a
tier — was applied to the whole cycle: all three groups sat side by side in one tier,
the servers and telemetry beside a matchmaking box three layers tall. Every wire
between them then had to run sideways: the servers' three async arrows climbed over
their own group to reach the collector's top and left faces, the results arrow ran
back along the same channel 18 px above them, and the canvas was 2607 px wide for 29
nodes. That tier held the set's worst overbent count (9) and three of its zigzags.

The rule: two units wired both ways still share a tier (section 4). A cycle through
three or more units is not a pair calling each other: it is a pipeline with one
feedback arrow, and a reader expects to see it top-down with the feedback drawn back
up. The lightest link of such a cycle (fewest wires; a tie drops the link into the
earliest-declared unit, the one the author put first) is set aside for the ranking,
the rest ranks as a chain, and the link is drawn like any other back edge. The
dropping repeats until no cycle of three or more remains, so a tangle of groups
unwinds one feedback at a time.

Only multiplayer has such a cycle among the 50 fixtures. There: the fleet sits under
matchmaking, telemetry under the fleet, the three match-events arrows drop into the
collector, the results arrow runs up the left margin; bends 56 to 40, overbent 9 to
3, zigzags 3 to 0, foreign crossings 2 to 0, max bends 5 to 3, canvas 2607x1594 to
1995x1993. The price is the back edge and the relay's drops past the platform
group (hooks 2 to 6, near-straight 0 to 3, loops 0 to 2). One unit test
(`unit_ranks`, compound.rs).

## 52. A bus member keeps its piece until another line covers it (2026-12-05)

ride_hailing_platform's four client arrows into the WAF tee into one bus: partner
integrations' arrow is the trunk, web and the rider app join it, the driver app tees
into the rider app's rung at its drop (section 4's shared rung). Drawn, the rider
app's drop ended at a dot with the driver app's tail, and nothing ran on to the
trunk: the comb (the pass that straightens a member's tail into a drop from the bus)
took "the bus piece is drawn already" to mean the drop point lies on some other
line, and the driver app's tee ends exactly there. The piece from the drop to the
trunk was nobody's. The same loose end stood in six of the 50 fixtures (fintech,
hybrid cloud, marketplace, multiplayer, warehouse, ride) and in variants of two more
(compiler, fan arrows), where the judge happened to pick a whole drawing.

Three rules, all in the comb:

- A member starts at its drop only when one other line holds the whole piece from
  its junction to the drop (a member further out along the same bus). A line that
  merely ends at the drop is a tee into this member, and needs the piece kept.
- A drop may move out along the bus past a tee, never back before it: a member
  whose middle port is taken drops from the next free port outward only if that
  port is no nearer the junction than any tee on its piece (multiplayer's fleet
  manager: game servers (us) moved its drop to port 0.60 and left game servers
  (apac)'s tee ten pixels past the end of its piece).
- A tee stays exactly on the drop. The drop is recomputed from its port fraction and
  lands a few ten-thousandths of a pixel from the junction the tee stored; the
  compaction's scanline (section 18) reads the two as separate points, puts them in
  different blocks, and pulls them 250 px apart (warehouse's Adjustment).

The review counts the loose ends (`dangling`: a junction no other arrow's line runs
through, in the spacing line) and charges each like a foreign
crossing, so no variant with one wins; the bundled-fixture test asserts zero. Over
the set: crossings 163 to 168, bends 834 to 856, length +0.6 %, every change in the
nine fixtures whose bus was broken or whose judge saw a broken variant (fan arrows'
publish arrow leaves by the side face, compiler's Module column moved; both read
whole where the shorter drawings were not).

## 53. A second drop on a small mark sits a face pitch beside the first (2026-12-05)

fan_arrows' three services each carry two fan members out of their bottom face
(publish and scrape) and ride_hailing's driver app carries its HTTPS member beside
its location ping. Drawn, one of each pair left by a side face and hooked round into
the bus: the publish bus took users-service's member from its right face, orders'
scrape member came off its left face, the driver app's arrow left by its right face.
The comb had found the middle port taken and every other port "crowded": the port
rule on a captioned mark (a logo tile) places ports a face pitch apart (the mark's
width over 3.5, 14 px here, section 4), but the comb's crowding test asked a full
lane (18 px) from every other line, the sibling's drop included. The tool's two rules
contradicted each other, so a second drop on a small mark never passed. Four rules
make the pair of drops the normal drawing:

- Sibling stubs into the same face keep the face's pitch, the spacing the port rule
  gives them; every other line keeps a lane off the drop. On a face too narrow for
  the ladder's second step (the driver app: a 26 px port range, one pitch to either
  side falls outside it) a port a pitch beside a taken one is tried as well, where
  the port rule itself puts a second arrow.
- The bus piece from the junction to the drop keeps a lane from the lines of other
  bundles. Its own bundle's pieces lie on the same line by design; another bundle's
  rung on that line (both fans had taken rung 0) would run along it, and the
  anomaly retry then threw the whole pass away for an 84 px overlap.
- The bundle picks each member's rung with the comb's drop in mind: a member that
  left by a side face and crosses the border elsewhere needs its rung line clear
  along the piece from its own face's middle port too, so the publish bus takes
  rung 1 under the scrape bus instead of sharing its line and leaving the comb no
  room.
- The tees at a drop move with it, so the members' pieces abut at the drop instead
  of one running along the other; a drop stops short of a teeing member's own drop,
  and never moves to the junction's other side past a tee (section 52's rule read
  distances without their sign: orders' drop moved 106 px right of its junction
  while billing's tee sat 20 px left of it, and the tee dangled).

The comb judges a straight drop against the routed tail by the review's own weights
(a crossing 100, a bend 55, a px 0.1; `review::W_CROSSING`, `W_BEND`, `W_LEN`, the
same constants `plan_score` sums) rather than refusing any added crossing: a drop
that crosses one more arrow but spares the tail two bends round a neighbour is
taken. On the fixtures that rule changed nothing by itself; orders' scrape member in
fan_arrows still hooks round, because its drop would cross the publish trunk for one
bend saved. `RDG_DEBUG_BUNDLE=1` now says why no drop was found (too close, before a
tee, port taken, clips, crowded).

Over the 50 fixtures: crossings 168 to 168, bends 856 to 849, hooks 78 to 76, length
-0.2 %, six fixtures changed. fan_arrows' publish bus drops from all three bottoms
(crossings 3 to 2, bends 11 to 9, no off-centre face), ride_hailing's Clients bus has
the driver app dropping beside its ping, compiler_pipeline_classes is 216 px narrower
with four bends fewer for one crossing more, and healthcare, video_conferencing and
multiplayer move one port each by a pitch.

## 54. A track never stands inside a row's stub clearance (2026-12-05)

ride_hailing's "nearby drivers" arrow left matching-service's bottom face and bent
after 5 px, hugging the caption's baseline before it ran right. The grid search had
routed it with a 19 px stub; the track pass (section 13, step 2) then set every
horizontal leg in the gap between the rows a pitch apart about the gap's middle and a
stub clearance off both rows — and pushed each track a hug band off any group border
it would run beside (section 39), with nothing keeping that push out of the clearance
it had just measured. A border 9 px below the track sent it 22 px up, 10 px off the
face. The rows the pass measures are also bands over the page's whole width, so a
leg's own node could stand short of its band's edge and the clearance it was given
was the band's, not the face's. Two rules:

- A border pushes a track a hug band off it, never into a row's clearance: the track
  takes the nearest place that is both, on either side of the border, and where no
  place does both the leg keeps the router's position.
- A leg joined to a port keeps that port's stub the clearance long, on the side it
  already leaves by, whatever the band's edge is.

k8s_deployment's dotted bus between the web and api deployments moved with the first
rule as well: it had stood a hug band off the web box's bottom border, the push's
first stop, and now stands between the two borders. Over the fifty fixtures the
counts do not move; the two pictures do.

## 55. A stub that stops short costs the bend it saves (2026-12-06)

ml_training_pipeline's "trials" arrow left the hyperparameter tuner's top face and
turned after 14 px, under the group's title, to run into the trainer's side. The grid
search had routed it out of the tuner's right face with a jog: two bends, both stubs
whole. The channel router (section 7, R16) had the one-bend route with the short stub,
since a band squeezed between a row and a title keeps only a third of its room off
the row. The score that picks between the routers' sets (section 7, R16) measured
the arrowhead's leg and nothing at the other end, so one bend fewer won by fifteen
points and the arrow left its node by a few pixels.

An arrow end that turns inside its stub clearance now costs the fraction of the
clearance it falls short by, in bend weight: a 14 px stub under a 24 px clearance
costs most of a bend, a 22 px one a twelfth. Both ends count, the leg leaving the
source and the leg carrying the arrowhead, on every end that holds a port (a bus
member's junction holds none). The route that saves a bend by leaving its node short
now loses to the route that leaves it properly, and a stub a pixel or two short stays
cheaper than a bend. The "trials" arrow is a straight line between the two side faces
on the compacted drawing, 82 px shorter; multi_region_aws's app-to-primary arrow
drops straight into the database's top instead of hugging the subnet's border into
its side. Over the 54 fixtures the counts hold (crossings 193, bends 961 → 962,
border hugs 15 → 14, length −310 px); the 18–19 px stubs that remain stand where a
band under a group title has no more room, and cost less than the bend each would
take to fix.

## 56. A corner that holds a tee is square (2026-12-07)

The user pointed at a junction dot on a bus: the dot sat on the line, and the branch
that joined there curved into the line a radius to the right of it, as if it joined
beside the dot. Every corner of every drawn line takes a fillet (section 7's R-rules:
a radius of a quarter of the shorter leg, four to fourteen px). A bundle's members
abut at the drop, so a member's junction dot sits exactly on the corner where the
trunk, or the member before it, turns (section 52's pieces); the fillet cuts that
corner away and the dot stays where the corner was. Twenty-two of the fifty-four
fixtures' dots sat on such a corner (scan: a dot within a fillet's radius of its
control point).

A corner that holds a tee is drawn square: the SVG path builder takes every junction
and bus-start point, and a corner with one of them within its fillet's radius keeps
its two straight legs. The draw.io edge that turns on a tee is written `rounded=0`
(mxGraph rounds a whole edge or none). The routing is untouched: the harness reads
the same numbers, and twelve fixtures change only at those corners.

Since section 60 a member curves into the line it joins and the dot is gone; the
corner it lands on stays square, so the curve meets a straight leg. The rule holds
for the dots that remain: a member that meets its line head-on.

## 57. An arrowhead stands a pitch in from a tile's corner (2026-12-07)

ride_hailing's arrow into trip-service's right face landed 5 px under the tile's top
corner, the arrowhead's edge on the corner. A square mark's side and top faces take
ports over the middle 80 % of the mark (`ortho::port_range`): the outermost port is 4.4 px
from the corner on a 44 px tile, and a 9 px arrowhead there touches it. The scan
(an arrow end within 6 px of a tile corner) counted 170 over the 54 fixtures.

Two ways through the search lost. Narrowing the range (round 46: one pitch either
side of the middle, 0.73 r, side faces only) cost 15–35 crossings, since fewer
distinct pins mean more edges contend for the same ones. Pricing a pin by its
distance to the corner (a bend's worth at the corner, nothing a face pitch in; for
entries only as well) moved 18 fixtures: video_conferencing settled on a layout
404 px taller and fintech gained five crossings, because every candidate's routes
scored differently and the layout and router choices flipped with them.

The rule that holds is a slide after every choice is made: `spread::slide_corner_ends`
runs once on the finished drawing (in `review::finish`, before polish). An arrow end
on a square mark's top or side face within a port pitch (`style::mark_pitch`) of the
mark's corner moves to a pitch in from it, bounded by the face's range and a pitch
from the face's other ports, when the move is clear by the spread pass's own test
(`clear_move`: no box it did not already touch, no new border band, a lane from every
leg it runs alongside, no new crossing) and brings the leg no nearer to a group
border it runs within a lane of. A bus member's end on a junction holds no port and
stays, and so does a leg another member's junction stands on (the first version
slid healthcare's `lake` entry out from under a bus dot, which then hung in the
air). Measured against the tip over the 54 fixtures: crossings, bends, hugs, close
pairs and every other count unchanged, off-centre faces 230 → 189, length +315 px,
corner ends 170 → 120; the arrows into trip-service now meet its faces a pitch
under the corner. The ends that remain at a corner are those with no room: three
ports on one face, a leg that carries a junction, or a slide that would cross a
line or close on one.

## 58. A bundle's trunk is drawn heavier (2026-12-07)

A bus drawn at one weight throughout reads as one more line among its branches: the
eye has to find the dots to tell the trunk from a member. The stretch of a line its
bundle shares — from the source to the farthest dot a member branches off at, and
from the nearest dot a member joins at to the target — is now drawn under the line
at `edge.trunk_width` times the edge's width (1.6 in the light theme), with the
same dash. A member's run past another member's join is shared too, so a ladder
thickens rung by rung toward the trunk, and the trunk's own run before its first
join (one flow) stays at the edge's width. The heavier line stops a head's length
short of an arrowhead, so it never shows beside the head. `trunk::shared_runs`
finds the runs from the finished routes (a dot on a line: inside a segment, or at a
vertex that is not the path's end, the test `review::dangling_junctions` uses); the
SVG draws them as extra paths before the edge, the draw.io file as extra edge cells
(`<id>_trunk<n>`, no arrowheads, unrounded at a dot) under it. Nothing in the
layout or the routes changes: the measurement is identical to the tip.

## 59. A label sits on its line (2026-12-07)

A label beside its line, with a dotted line and a bend near it, reads as loose text:
observability's "investigate" stood above the on-call engineer's dotted arrow with
the line turning under it. The placer scored the spot on the line itself (the
background masking the stroke) at 45 more than the spot beside it (section 46); it
is now the first choice, where the leg shows on both sides of the box — the box's
half-length along the leg inside the bend and end clearances (section 46's 10 px
from a bend) — and the spot beside the line costs the 45 instead, ahead of the
leaders. On a vertical leg the box straddles the line; on a short leg, or one whose
ends are bends, the label stays beside it, so a label never hides a whole leg.

The first version let the compaction pass see the new seats and 35 of 54 layouts
moved (crossings 193 → 197, cicd_environments 1 → 4 with a new loop, video
conferencing 92 px taller with a new border hug): a label on its line holds less
room beside the line, the compactor pulled boxes into it, and the routes re-rolled.
The seat is a drawing choice and must move no box, so `annotate::Seat` says which
spot comes first: the compactor keeps the room a label beside its line takes
(`Seat::Beside`), the drawing seats it on the line (`Seat::OnLine`). Measured: every
count and every route identical to the tip; canvas width −66 px over the set (a
label no longer stands past the last node), floating labels 2 → 1 (ride_hailing's
"multiplier" is on its line now).

## 60. A member curves into the line it joins (2026-12-07)

The user looked at observability's OTLP bus — five dashed members ending at dots on
a spine, the trunk leaving by a stub and a step — and asked for something cleaner.
A dot marks a join the way a wiring diagram does; a diagram reads a join from the
line's shape. A member now bends into the line it joins: its last leg (first, for a
fan-out's start) turns through a quarter circle of up to 14 px onto the joined line
in the flow's direction, and the dot is not drawn. `trunk::merge` finds the bend
from the finished routes: the tee, the member's own direction at it, and the joined
line's direction away from the tee downstream (upstream at a start), with the
radius capped by half the member's leg and by the room to the joined line's next
corner less that corner's fillet, so the curve never runs past a corner (auth's
jog in observability did, on the first try). A member that meets its line head-on
(the joined line continuing straight through the tee against it) keeps its dot:
there is no direction to curve to. A member on the line's own axis gets a straight
continuation, the curve degenerate; it simply flows on.

The SVG path starts (`M from Q tee to`) or ends (`Q tee to`) with the curve and
the circle is left out when a merge exists; the draw.io edge gets `sourcePoint` /
`targetPoint` at the curve's far end, the tee as a waypoint, and `endArrow=none`
instead of the oval. The fillet rule (section 7) moved into render-core
(`trunk::fillet`; `trunk::corner_radii` since section 430) so the merge room and the path builder agree. The trunk overlay
(section 58) scales the dash with its weight (`6 4` × 1.6) so the heavier line
keeps the same rhythm. Nothing in the routes changes: dots over the fixtures 61 →
0, every count identical.

## 61. A trunk's step folds onto the rung line (2026-12-07)

The same bus, after the curves: the trunk (auth → otel-agent) ran 18 px past the
spine, stepped up 25 px, and ran in — a stub and a jog beside the spine the members
share. The trunk was routed before its members joined it, with its port spread for
six arrows into the agent's mark, so its leg past the border sits a lane beyond
the rung line and the step comes after. Straightening the entry is not an answer:
the trunk's own line (y 524) misses the mark's face (the captioned mark's port
range, section 57) and would hit the caption; a straightening pass tried first
changed nothing on any fixture and was dropped.

`trunk::fold_trunk` runs once per bundle after its members joined: when the
trunk's route past the border is exactly a leg, a step across and a leg in, and the
leg's end lies within a lane past the farthest rung line its members tee at, the
two corners move back to the rung line — the trunk turns where the members join and
runs along the spine to its port's line. A member whose piece ran along the spine
past the new turn now ends at it (catalog's junction moved from the trunk's old
line to the turn); a member whose drop lies inside the turn would leave a piece
hanging, so such a bundle is left alone. The leg along the spine must be covered by
a member's piece or be clear; the leg in must clip no node or title, keep its lane,
and the folded step must cross no more than the old. Measured r51a → r51c: one
fixture changes (observability, length −35 px, width −2), every count identical;
the step on every other bundled trunk is two lanes or more past its rung line
(booking 36, multiplayer 21 to 54, ride_hailing up to 275) and stays as it is.

## 62. A line is drawn once, its dashes meeting at the joins (2026-12-07)

The curved joins (section 60) left the dashed OTLP bus messy: the heavy run
(section 58) was drawn under the edge's own thin path, and on the shared stretch the
thin dashes, with their own period and phase, showed inside the heavy line's gaps; a
member's curve landed wherever the heavy pattern happened to be, often in a gap, so
the join read as a thin dash crossing a thick one. Solid buses hid the overlap.

Each line is now drawn once, cut into strokes (`trunk::strokes`): thin where it is
the arrow's own, heavy where its bundle shares it. The cut where a member meets a
line is where its curve lands (`Merge::to` / `Merge::from`), not the tee, so the
heavy stretch begins where the second line actually merges in; a member that kept
its dot cuts at the tee. The heavy stretch is cut again at every such point and the
dashes are anchored there: a dash of the heavy line starts at each join and ends at
each branch, a line that ends by joining another ends on a whole dash, the thin
stretch before the first join ends on a whole dash, and the thin piece left under an
arrowhead ends on a dash at the tip. A stroke that must both start and end on a dash
has its pattern stretched to a whole number of periods plus one dash (a small change
on a long stroke; a short curve becomes one solid stroke). Corners keep the radius
the whole line gives them (`path::fillet_radii`; `trunk::corner_radii` since section 430), so a cut beside a corner does not
tighten its curve. The SVG writes `stroke-dashoffset` for the anchoring
(`fit_dash`, with `path::path_length` measuring the curves and jumps); draw.io
cannot offset a dash, so each piece's pattern starts at its beginning, which is the
join, and a free piece that must end on a dash is written backwards. The heavy
draw.io cell is the edge's own style at the wider stroke: mxGraph multiplies
`dashPattern` by the stroke width unless `fixDash=1`, so the old `trunk_style` had
scaled the pattern twice (since section 66 every draw.io dash carries `fixDash=1`, so
the pattern is in px at any width, as in the SVG). The label stays on the piece that carries the edge's id,
the arrowhead on the piece that reaches the target. Measured: 0 fixtures differ,
every total identical; 19 fixtures with a bus redrawn, the rest byte-identical.

## 63. A trunk's step folds however far it stands (2026-12-07)

Section 61 folded the step only within a lane of the rung line: a cap, not a rule.
Folding never changes a route's length or bend count (the leg beyond the last tee
moves to the other side of the step), so the jog belongs at the join, where the line
already turns, and the free leg to the node runs straight. The cap is gone; the
safety checks stay (the leg along the spine covered by a member's piece or clear,
the leg in clipping no node or title and keeping its lane, no more crossings, no
member's drop inside the turn). The remaining refusals over the set are 15 "leg in
not free" and 2 "crosses more".

Measured r52a → r53a: five fixtures change. hybrid_cloud's batch worker trunk lost
its 35 px jog 19 px below the bus (one pixel over the old cap); multiplayer's
api_gw fan-out trunk drops straight from the bus; edge_cdn's "miss" trunk rides
the spine instead of an S-jog beside it (the compaction then moved the origin
shield 82 px left, so the return arrow is 82 px longer); healthcare's ehr bus
trunk drops straight and the layout is 22 px shorter (three labels now sit on the
Stores border instead of one). marketplace got worse (bends 54 → 61, foreign
crossings 0 → 2, a hop where Web's "static" arrow crosses the HTTPS bus) and the
fold is not the cause: the fold improves both of its title variants (final judge
score wide 8763 → 8659, tight 9633 → 9219), but the tight-titles bet is settled
before compaction on the plan score, where tight now reads 9671 against wide's 9814
(before: 10578 against 9951), so the bet flipped to the drawing the final judge
rates worse. Totals: crossings 193 → 192, bends 962 → 969 (all seven marketplace),
length −829, width −82. The bet is the next round's defect: it should pick the
variant whose finished drawing scores better.

## 64. One branching point per bus (2026-12-07)

The user, on the OTLP bus after sections 60 to 63: "there should always be single
point of branching", "bring back the dot at the branching joint", "its okay to
overlap the branch arrow if its running along same lane". A bus was a ladder of
per-member tees along a spine (section 52's `shared_rung`: six tee points on
observability's spine), then the same with curves (section 60).

A bundle has one junction, drawn as a dot, where the rung line crosses the trunk's
leg (`trunk::seat`). When members take different rungs, the point is the junction
of the deepest rung, the one farthest along the trunk's leg toward the shared node;
a member whose rung meets the leg nearer runs on along the leg to it, over the
trunk, so members on one flank overlap along the rung line and nobody tees into
another member's rung. When the trunk folds onto the rung line (sections 61, 63),
the point moves to where the trunk leaves the spine, and members from the far side
run along the spine over the trunk to it; a route never runs past the dot and
back (`ride`). A fan-out branches at the same single point; `fan_at_shared` too.
The comb (section 52) still drops a member straight into its own face, but every
member keeps its whole piece to the bus point: no member starts at its drop, no
tee moves. The trunk is drawn heavy from the dot to its target (source to the dot
for a fan-out); members stay thin (no rung-by-rung thickening, section 58). Every
line that ends at the dot ends on a whole dash and the heavy line keeps the same
dash pattern, so the overlapping lines stay in phase (section 62's anchoring at
the one point). The dot is an SVG circle over the lines, a draw.io `endArrow=oval`
/ `startArrow=oval` with a loose target or source point (as before section 60); a
corner that holds it stays square (section 56). Lines of one bus overlap by
design: the spread pass's close-pair check, the review's overlap anomaly and the
spacing metrics (crossings counted once, shared length counted once:
`trunk::bus_points`, `crossings_once`, `overlapped_len`, `one_bus`) exempt them.
Removed: `merge`, `Merge`, `shared_rung`, `scale_dash`, the comb's covered-start
and tee rules, the curve handling in both renderers.

Two fixes found while measuring: the comb's node-clip margin now uses the
review's `clip_margin` (a drop 4 px from healthcare's results-service raised an
edge-through-node anomaly and flipped the chosen layout), and the comb compares a
new tail against the whole old tail including the run along the trunk's leg.
Measured r53a → r54a: eight fixtures differ; crossings 192 → 193 (healthcare:
orders → ehr now drops straight, one more crossing for two fewer bends, the
comb's own trade), bends 969 → 967 (ride_hailing +2: the nearer gRPC members'
turn onto the trunk's leg, drawn over the trunk but counted), close 11 → 12,
length −217 (shared stretches counted once), width −75; observability 50 px
narrower. Supersedes section 60, the covered-start and tee rules of 52, the
rung-by-rung thickening of 58, the re-seating of 61 and 63, and the landing
points of 62. Open: the OTLP label now sits on auth's thin stretch before the
dot rather than on the heavy trunk; draw.io still scales the heavy cell's dash by
its stroke width. (Both closed in section 66.)

## 65. The titles bet is judged on the finished drawings (2026-12-07)

The tight-titles bet (section 21) ran the review with tight and with wide titles,
judged each before compaction, and compacted and finished only the winner. Compaction
and the re-route after it change crossings, bends and page size, so the bet could pick
the layout compaction made worse: after section 63, marketplace_platform's finished
drawings scored wide 8659 against tight 9219, but the pre-compaction bet read tight
9671 against wide 9814 and kept a line hop over the HTTPS bus, two foreign crossings
and six extra bends. Now each variant is compacted, re-routed where that judges
better, polished, snapped and given its margin, and only then are the two compared:
plan score, plus the anomalies left, plus `W_TITLE_ROOM` per px of room left under
titles. The winner is returned as it is (no second finishing pass; the fixtures whose
bet does not flip render byte-identical).

The weight was re-measured on that basis (2026-12-03's 2 points per px dated from a
set with about 246 crossings):

| W per px | crossings | bends | foreign | hugs | title room | width |
|---|---|---|---|---|---|---|
| tip (old basis, 2) | 193 | 967 | 8 | 14 | 1300 | 53843 |
| 2 | 195 | 964 | 8 | 12 | 1375 | 53892 |
| 1 | 194 | 956 | 6 | 11 | 1969 | 54260 |
| 0.5 | 194 | 956 | 6 | 11 | 2139 | 54322 |
| 0 | 188 | 956 | 8 | 8 | 3031 | 54840 |

At 1 the room reads as breathing room (custom_style's HTTPS arrow no longer cuts
through its group title; kubernetes_cluster's SQL arrow drops straight into postgres
instead of lapping the left side); from 0.5 down it reads as empty columns inside
groups (hld at 0.5; lld, architecture at 0, lld 37 % wider). So `W_TITLE_ROOM` is 1:
a crossing buys 100 px of room. Five fixtures change against the tip: marketplace
(crossings 21 → 20, bends 61 → 55, foreign 2 → 0, the hop over the HTTPS bus gone,
the page 127 px wider), custom_style and kubernetes_cluster better, youtube even (a
square page, shorter routes, an empty top-left corner), cicd_environments a trade
(crossings 1 → 3: "revert PR" runs straight up from rollback with two hops instead of
lapping the page's right edge; its border hug, close pair and both zigzags gone, three
bends fewer; it flips at every weight on this basis). Totals: crossings 193 → 194,
bends 967 → 956, foreign 8 → 6, hugs 14 → 11, zigzags 38 → 34. Cost: both variants are
finished, about 9 % more time over the fixtures (18.4 → 20.1 s). Test:
`test_the_titles_bet_judges_the_finished_drawings` (rdg-cli; youtube was the fixture
whose choice depended on the basis alone, uncompacted 3876 tight against 3947 wide,
finished 3803 against 3780).
Section 411 took out the bad arrow end that had made
youtube's wide drawing cheap, and its finished drawings now tie (3799 tight against
3800 wide), so the test moved to custom_style. Section 421 measures that example's group
title in its own font, and in `light` tight now wins at every stage (finished 677 against
700), so the test renders it in `mono-light`: uncompacted 860 tight against 915 wide,
compacted 761 against 851, finished 716 against 698.

## 66. A bus's label is drawn on its shared stretch; draw.io dashes in px (2026-12-07)

After section 64 observability's "OTLP" label sat on auth's short thin run before the
bus dot, where it read as auth's own label. The members' labels fold into the
trunk's, so the trunk's label names the whole bus, and it belongs on the stretch
every member shares: from the dot to the target for a fan-in, from the source to the
dot for a fan-out, the stretch drawn heavy (read from `trunk::strokes`). The drawn
label now looks there first, in the usual order (on the line, beside it, on a
leader). A spot qualifies only when its box lies whole on that stretch (a box over
the dot reads as a member's label too) and, with the clearance the placer already
gives it, stays off every group border and title (`Scene::clear_of_groups`: the
same box the placer's border and title costs use, as a hard reject, since the
on-line seat would otherwise outrank the border's cost). When no spot qualifies the
label is placed on the whole line as before.

The first version let the compactor reserve the label's room on the shared stretch
too (consistent with the drawing, as section 59 prefers): observability's layout
moved (the room sat in the gap the compactor closes between the bus dot and the
Collection border; search's member then jogged up between the columns, checkout left
by its bottom face, bends +2, the page 43 px wider), a worse drawing for a better
label. So the pass runs for `Seat::OnLine` only; the compactor keeps the tip's
reservation and no box moves. Measured: 0 fixtures differ; seven labels move.
observability's OTLP stands on a short leader above the heavy stretch between the
dot and the Collection border; video_conferencing's WebSocket moves from Room
device's thin run to the heavy drop into the signalling gateway; cicd's publish and
report leaders tie to the heavy stretch; five others move by a pixel or so.

draw.io: mxGraph multiplies `dashPattern` by the stroke width unless the style says
`fixDash=1`, while the SVG writes every pattern as given, so draw.io drew "6 4" as
7.5/5 on thin lines and 12/8 on the heavy trunk. Every draw.io dash (edges, the
heavy trunk, group borders, legend lines, sequence groups, separators, dividers and
lifelines) now goes through `style::dash_style`, which writes `fixDash=1`: the thin
and heavy lines keep one pattern, as in the SVG. draw.io still cannot offset a dash
(section 62), so its phases at a join can differ from the SVG's. Tests:
`a_bus_label_sits_on_the_stretch_its_members_share` (annotate; also checks the
compactor's seat is unchanged), `test_every_dash_is_in_px_at_any_stroke_width`
(drawio).

## 67. Two groups side by side keep a group's padding apart (2026-12-07)

After section 65 cicd's wide variant won the titles bet, and in it the CI group stood
against the Source group: their borders shared x = 330 over 55 px, so CI's corner ran
into Source. The compactor (`compact.rs`) orders only pairs that overlap across the
axis, keeping the smaller of their gap and the spacing their kinds want. In the routed
wide drawing CI stood 0.02 px across from Source, so the pass along the flow did not
order them and slid CI up beside Source; the pass across then ordered the pair and
kept the 0 px it now had.

Two rules, both in `scanline_constraints`:

- **Floor.** Two groups that face each other and are not nested keep at least a
  group's padding (`tokens.group_pad()`, 32.5 px in the default theme), opened if they
  have less; a larger gap keeps the old smaller-of rule, so no layout that was already
  clear moves.
- **Reach.** In the passes across the flow, which run last, two groups standing less
  than the floor apart across are ordered too, keeping the gap they have, so a pass
  cannot bring one alongside the other closer than the floor.

The floor is a fixed token, not the diagram's node spacing: `node_spacing` scales with
the diagram (youtube's is about 63) and opened pairs that were fine. A first version
gave side-by-side groups the full group gap (64 px) and also let a route's step close
fully when nothing held it. That made cicd straighter still, but it moved 20 fixtures
and flipped youtube's bet to tight, whose Edge / Delivery lines then crossed the group
and Global CDN. The step rule drove most of youtube's change, and the floor alone
straightens cicd's revert PR line, so the step rule was dropped.

Measured: 2 fixtures differ. In cicd, Source and CI stand 33 px apart, the revert PR
line runs straight into Pull request (it jogged before), and budget burnt sits beside
its line; bends 21 to 18. "same digest" now leaves the registry at the bottom and goes
round staging, and metrics hops revert PR. In observability, Instrumented services
sits 32 px under Consumption (it was 23 px). youtube is byte-identical. Over every
example and doc SVG, group pairs side by side closer than 24 px went from 2 to 0. Test:
`test_side_by_side_groups_keep_a_group_padding_apart` (cli).

## 68. A straight arrow meets its faces at their middles (2026-12-07)

In cicd the build stage's bus member came straight down into lint + audit 16 px right
of lint's middle. The compound layout (`compound.rs` `settle_group`) puts each item at
the weighted mean of its partners' targets: build's mean over pr, unit and lint is 275
while lint sits at 259, and `snap_to_lines` (section 50) only snaps onto a line the item
itself asked for, so build stays put. The router then drops the trunk from build's
middle into the overlap of the two faces, and the compactor carries the arrow and both
nodes as one rigid block. The same near miss stood on 240 straight route ends over
the set (more than 3 px off their face's middle; 165 of them alone on their face).

The fix is a pass on the finished drawing, `lineup::line_up_straight_arrows` (since section 70 `line_up_arrows`), first in
`review::finish`, so each titles variant is lined up before the bet judges it (since section 69 the bet judges the variants without it and the pass lines up the winner only). Only
there are straightness, bus trunks and port ranges final. Snapping in the layout was
restricted on purpose (section 50: it cost crossings), and compaction freezes offsets.

- **What it lines up.** A route whose every leg lies on one line, with both ends on node
  ports (a bus member's end on its trunk is not a port), where an end that holds its
  face alone is off that face's middle. An end whose face holds other ports keeps its
  place on the face.
- **The move.** One of the two nodes slides across the flow (layered layouts keep
  their rows) so the line meets the lone faces at their middles. When the middles
  already agree, only the line slides. The node holding fewer straight routes, then
  fewer ends, moves first.
- **The rest of the node's routes keep their shape.** A first leg across the move goes
  with the node and the leg it turns into stretches, keeping its direction and at least
  a jog. A first leg along the move stretches, keeping at least a stub. Another
  straight line from the node moves whole only if its far end holds its face alone,
  stays in the face's port range, and comes no further off that face's middle. A bus
  member's end on a moved line goes with it.
- **Clearances.** The moved box keeps node spacing (or the gap it had, if less) from
  every node. It stays within its groups' padding (or as far as their content already
  reaches), keeps a group's padding from groups it is not in, and comes onto no title
  it was not already on. Every changed route keeps its clearance from the boxes it
  passes.
- **The judge.** A move is kept only when the summed distance from lone faces'
  middles drops, no count the review takes (crossings, bends, hugs, hooks, off-centre
  faces, anomalies and the rest) rises, and stubs and hugs get no tighter.

A first version let a followed straight line drift off its far face's middle. In iot
that lined up gateway → lb but pushed lb → mqtt 6 px off a centred end, so the
followed-line rule was added.

Measured over the 54 harness drawings: off-centre faces 174 to 147, overbent arrows 79
to 77, excess bends 102 to 99, hooks 83 to 81. Crossings, bends, hugs, close
parallels, foreign crossings, titles room, width and height are unchanged. Box slack
goes 5077 to 5080 and total length rises 0.25 % (288761 to 289471). Straight ends more
than 3 px off their face's middle: 240 to 184 (alone on their face: 165 to 109).
27 fixtures change and no titles bet flips. cicd's build now stands over lint, SLO
monitor's line runs straight into rollout, and revert PR meets pull request at its
middle. In the ER and class diagrams a child box now stands under its parent
(questions under quizzes, books under publishers, Channel under Message, NativePlugin
under NativeLoader). Some ends stay off: cicd's publish into the registry (the
registry is held by the CI group's padding and lint by the build line), staging's
deploy → e2e → approve (the group's left bound, and perf gate's spacing) and iot's
gateway → lb. Test: `test_a_straight_arrow_meets_a_lone_face_at_its_middle` (cli).

## 69. A column slides as one, and a fixed group grows round it (2026-12-08)

Section 68 left 184 straight route ends more than 3 px off their face's middle, 110 of
them alone on their face. Asking the pass why each of those 110 stayed put gave the
blocking rules: another straight line from the moving node could not follow (68 of
110), node spacing (50), a stretched leg that would turn back or fall short (21), the
group's padding (17), a route's clearance from a box (8), no move across the flow at
all (10), the port range (6); most ends had two reasons. cicd's publish arrow came
down 22 px right of the Container registry's middle: lint, which it leaves, is tied to
build by the build line, and the registry sits on the CI group's padding, which the
compactor had fixed. iot's gateway → lb was held by lb's straight line on to mqtt.

The pass (`lineup.rs`) now moves more than one node, and lets a group grow:

- **A column slides as one.** When another straight line from a moving node cannot
  follow on its own (its far face holds other ports, the line would leave the face's
  port range or come further off its middle), its far node moves too, and the move is
  tried again. A node within the node spacing ahead of the move is pushed along the
  same way. A route between two moving nodes moves whole. The anchor (the arrow's
  other end) never moves, and a column takes at most six nodes.
- **A fixed group grows round its content.** After compaction the group boxes no
  longer follow their content (`fixed_group_rects`). A moved node that would reach
  past its group's padding now widens the box by as much (inner groups first, so an
  outer group grows round a grown inner one), instead of blocking the move. The box is
  measured from the drawing before the pass, so a later move gives back what an
  earlier one took. A grown box keeps a group's padding (or the gap it had, if less)
  from the groups it does not nest with and from the nodes outside it, and brings no
  node onto a title.
- **Routes keep their distance from each other.** A changed route keeps the gap it had
  from every route it does not share a node with, or the port pitch if that is less.
  Without it clickstream's raw-events move brought a route's corner up against
  another route.
- **The titles bet is judged without the lineup.** Section 68 lined up each titles
  variant before the bet. With columns and growth a variant that admitted more moves
  won: kubernetes flipped to its tight titles at a worse picture. The bet now judges
  the two drawings finished without the pass, and the pass runs on the winner alone.

Rejected: letting a group grow only inside the drawing's current bounds kept
kubernetes as it was but lost cicd's publish (the CI group has to grow past the left
edge). Letting a followed straight line stretch into a dog-leg instead of taking its
far node along changed 4 drawings for 2 off-centre faces. Growing a
group from its current box rather than the pass's start ratcheted: clickstream's
Ingest group kept 13 px it no longer needed after raw-events moved back up.

Measured over the 54 harness drawings: off-centre faces 147 to 137; crossings, bends,
hugs, close parallels, foreign crossings, hooks, titles room and height unchanged.
Overbent arrows 77 to 79: learning's users → enrolments keeps its two bends where its
ends' new placement would admit one, and hybrid's NAT gateway move adds the other; no
route gains a bend. Box slack 5080 to
5109, length +0.18 %, width +210 px over 7 drawings (payment +53, hospital +40,
kubernetes +28, marketplace +26, cicd +22, ecommerce +22, warehouse +19). Straight
ends more than 3 px off: 184 to 152 (alone on their face: 110 to 78). 20 fixtures
change; no titles bet flips. cicd's lint, build and unit tests slide 22 px onto the
registry and the CI group grows by as much; iot's ingestion and stream-processing row
moves up 7 px so gateway → lb runs straight; orders stand over payments in the
e-commerce schema, invoices under admissions under patients in the hospital schema,
Transaction under PaymentProcessor. Still off: staging's deploy → e2e → approve
column (growing staging left hugs the same-digest route, and pushing perf gate right
grows staging into the metrics route) and every bent or shared end (a bent last leg's
slide is not tried). Test: `test_a_group_grows_to_let_a_straight_arrow_meet_a_face_middle`
(cli).

## 70. A bent arrow meets a face it holds alone at its middle; no lined-up arrow crosses a title (2026-12-08)

Section 69 left every bent route end where the router put it, and 126 of them sat more
than 3 px off the middle of a face they held alone (cicd's build → unit tests branch,
"promote" and "metrics"; fintech's balances and token check; 14 in healthcare). The
offsets came in two sizes, and both come from the router. The search router
(`ortho.rs`, `face_fracs`) offers a face's whole port range as pins, its middle and
evenly spaced slots out to its ends, and takes whichever pin makes the route shortest,
so an arrow arriving from one side lands at the near end of the range, about 20 px off
on a 64 px mark. `spread::slide_corner_ends` later moves an end within a pitch of the
corner one pitch inwards, to about 11 px. Changing the search re-routes most drawings
(its costs are full of ties), so the fix is on the finished drawing, in the lineup pass
(`lineup::line_up_arrows`, was `line_up_straight_arrows`):

- **A bent end slides to its face's middle.** After the straight arrows are lined up,
  each bent route's end that holds its face alone slides along the face onto its
  middle. No node moves: the leg into the face moves with the end and the leg it turns
  from stretches or shrinks (`move_end`). A bus member's own drop moves, never the
  trunk or the joint dot; when the slid route is the trunk itself the members' dot
  moves with the leg it sits on. The slide is refused when a stretched leg would turn
  back or fall short of a jog, or leave the far end's own leg shorter than a stub.
  Labels are placed after the pass and follow their legs.
- **A lined-up arrow keeps off group titles.** A move, of a straight line or a bent
  end, is refused when it brings a route onto a group's title zone it kept off.
  Section 68 had no such check: lld's "raw YAML" and "NodeDef / EdgeDef" lines and
  hld's YAML → rdg line moved onto their faces' middles straight through the
  crates/rdg-schema, crates/rdg-graph and "rdg Compilation Pipeline" titles. They are
  back beside them. The zone is the title's box, a little wider than its text, so
  four straight moves that cleared the text by 8 to 11 px are refused too (k8s
  lb → ingress, hybrid alb_b → app_b1 and app_b1 → db_replica, video TURN → sfu).
- **What the pass lowers counts bent ends too.** The summed off-middle distance now
  includes bent ends alone on their face; a move is kept, as before, only when that
  sum drops and no count the review keeps rises.

Measured over the 54 harness drawings: off-centre faces 137 to 116, border hugs 11 to
10, micro jogs 1 to 0, length +0.38 %; crossings, bends, overbent arrows, close
parallels, width and height unchanged. 27 fixtures change: fintech 7 off-centre faces
to 3, healthcare 8 to 4, ride hailing 7 to 2, social graph 3 to 0, youtube 5 to 3,
video conferencing 4 to 2; lld 3 to 7 and hld 3 to 5 as their lines leave the titles.
Bent ends more than 3 px off: 126 to 45. Still off, each tried and refused: 12 the
review judged worse (hospital admissions → lab orders, healthcare patient service →
ehr), 11 that would come onto a title (lld's ±64 px backend arrows, multi-region's
route53 drops through "public subnet"), 11 too close to a box, 6 whose stretched leg
would turn back (fintech payment orchestrator → SWIFT), 4 too close to another route,
1 bus end. Tests: `test_a_bent_arrow_meets_a_lone_face_at_its_middle` and
`test_a_lined_up_arrow_keeps_off_a_group_title` (cli).

## 71. A straight arrow slides along a shared face onto a lone face's middle; why fan-outs stay off (2026-12-08)

Section 70 left 116 off-centre faces, most in the class and ER diagrams (compiler 14,
warehouse 11, booking 11, plugin 9, hospital 8). Asking the lineup pass why each
straight end stayed put showed that most are not near misses but fan-outs. The layered
sweep (`straighten_layers`) puts a box at the mean of its partners, so a parent stands
between its two or three children, and the router draws each arrow straight through
the overlap of the two faces at the end of the port range. In 32 of the 148 straight
ends off a lone face's middle, that middle lies outside the parent's port range
altogether: two children 160 to 210 px wide cannot both stand under a parent's range of
120 to 190 px. Lining one up needs a bend, and moving a child hits its sibling at the
node spacing. The rest are held by local floors (a jog or stub that would fall short,
a route that would pass too close to a box, a push that would cascade), and 28 of the
116 are faces holding several ports, which the pass does not move.

One case was within reach. A straight arrow that holds one face alone and shares the
face at its other end, when neither node can move to line it up, now slides along the
shared face onto the lone face's middle: the last option the pass tries for it. The
shared face's port range has to reach there, and the moved port keeps a port pitch (or
the gap it had, if less) from that face's other ports. The same clearances, title check
and judge apply. booking's AggregateRoot → DomainEvent now meets DomainEvent at its
middle; warehouse's Order → OrderLine and learning's enrolments → payments do too, but
the parent's face becomes the off-centre one there, so the count stays; healthcare's
de-identification → research lake meets the lake's middle.

Measured and dropped: judging the port range by "no further out than before" (ports
sit 1 to 3 px past the range after compaction), letting an inner jog turn the other
way, letting a Z whose jog would shrink run straight, retrying the pass's edges after
each kept move: no change. A 40-node column: warehouse −1 off-centre face, overbent +1.
Lining a box up with its median partner instead of the mean, in the sweep: off-centre
116 to 106 but bends +2 (compiler +7, hospital +3), overbent +4, close +2; as a review
bet it picked notification and plugin, not the class diagrams, for 117. Sliding before
the node moves pre-empted a better move (payment 0 to 2); a partial slide with the node
moving the rest: 120.

Measured over the 54 harness drawings: off-centre faces 116 to 115, length −9 px;
everything else unchanged; 4 drawings change. What remains in the class and ER
diagrams is the fan-out floor, which only an added bend or a looser count (a symmetric
port pair on a shared face read as centred) would move. Decision (2026-12-08): a
fan-out keeps its straight arrows; a child is not centred at the cost of a bend. Test:
`test_a_straight_arrow_slides_onto_a_lone_face_middle` (cli).

## 72. The lineup measures a title by its text; a refused pixel snap keeps the drawn line (2026-12-08)

Two leftovers of sections 69 and 70, and one older flaw they exposed.

- **Overbent in hybrid and learning is a count, not a bend.** Section 69 raised the
  overbent arrows from 77 to 79. Neither arrow changed: hybrid's NAT gateway move left
  WAF → ALB as it was but moved the NAT box 16 px further from a one-bend route the
  review checks for, so that route now counts as free and the drawn two-bend route as
  one bend too many; learning's instructors/courses column opened room for users →
  enrolments the same way. Adding overbent and excess bends to the lineup's judge
  refuses exactly those three moves and undoes both pictures (hybrid's egress arrow
  back 16 px off batch worker's middle, learning's instructors / courses / modules
  column staggered), so the judge stays as it is. Taking the simpler route a move
  opens would be a re-route after the lineup.
- **A title is its text.** Section 70 refused a lineup move that brought a route onto
  a group's title zone, the router's box from the group's left border to a unit past
  the text. Lines that stayed 7 px clear of the text were refused with it (k8s
  lb → ingress, hybrid alb_b → app_b1, video TURN → SFU, multi-region's route53
  drops). The lineup now measures a title by its text as drawn: from the title inset,
  `title_text_width` wide with its icon, as many lines high as are drawn, widened by
  half a unit, the gap an edge label keeps from its line. A move is refused only when
  it brings a route that clear of that box into it. The router's zone is unchanged.
  Correction to section 70: hybrid app_b1 → db_replica does touch "data subnet"
  (0.35 px past the text's end) and stays refused.
- **A refused pixel snap keeps the drawn line.** `polish::snap_to_pixels` rounds every
  node box to whole pixels and then snaps each edge; an edge whose snap is refused
  (a port off its face, a leg off the axis, a clip of a box or title zone) kept its
  waypoints but kept its ports as fractions of a box that had just moved by up to
  half a pixel, so its first or last leg came out slanted by a fraction of a pixel (5
  such legs at section 71, in healthcare and observability; 12 with the title change,
  whose lines now pass inside the router's zone, which the snap counts as a clip). A
  refused edge now has its port fractions re-expressed on the snapped boxes from its
  old end points, so each port stays on the leg it starts.

Measured over the 54 harness drawings: 9 drawings change; every count unchanged,
length +27 px; legs slanted by under a pixel 5 to 0. k8s's lb → ingress-nginx and
the ingress → web branch, hybrid's region-B ALB → app (standby) and its failover end,
video's TURN relay over the SFU, and multi-region's two route53 drops meet their
middles. Off-centre faces stay 115 (these faces are not among the ones the count
flags). Tests: `test_a_lined_up_arrow_passes_beside_a_group_title`,
`test_no_leg_slants_by_a_fraction_of_a_pixel` (cli).

## 73. A grown group keeps title room only where an arrow enters from above (2026-12-08)

cicd's staging column stayed lopsided through sections 68 to 72: deploy staging stood
left of e2e suite, the "report" join came into Release manager 20 px left of its
middle. The lineup did try the four moves that would fix it (each bus's straight line
has a port at both ends), and every one passed its clearances, but the judge refused
each for one border hug: moving deploy staging or Release manager left grew the
staging box 16 px further than its padding, to within 19 to 21 px of the "same digest"
route, and moving e2e right pushed perf gate and grew staging against the "metrics"
route. The judge was right about the hugs; the extra 16 px was the flaw.
`grow_groups` (section 69) kept the layout's title shift (`group_title_shift`) as
padding to the left of every node. That shift only exists so an arrow coming into a
top-row node from above passes beside the group's title; in staging no arrow comes in
from above ("promote" enters deploy staging's side, the bus lines come from inside).

The rule now: a group the compactor sized keeps the room its title asked for only to
the left of a node that an arrow from outside the group enters over its top face; any
other node needs the group's padding alone. Titles are still checked directly
(section 72), so no route comes onto a title's text. deploy staging and Release
manager slide 26 and 20 px left, staging grows 4 px, and both buses meet e2e suite and
Release manager at their middles. Release manager → canary keeps its S-bend, with a
wider jog: canary under the column would run "approve" through the production title,
a column right of it grows staging into the metrics route, and centring the column
over e2e and perf gate costs a bend in each bus (the fan-out decision of section 71).
healthcare's Interoperability box gives back 19 px it had grown for terminology-service,
so its HL7 ORU line now passes 10 px beside the title's text; kubernetes' data
namespace gives back 4 px.

Measured over the 54 harness drawings: off-centre faces 115 to 114, box slack −3,
length +59 px (the wider approve jog); every other count, width and height unchanged.
3 drawings change. Test: `test_a_bus_meets_its_faces_at_their_middles_in_a_titled_group`
(cli).

## 74. A refused bent end slides part way; a moved leg keeps off group borders (2026-12-08)

Section 70 left 45 bent ends alone on their face more than 3 px off its middle; the
narrower title check and group growth of sections 72 and 73 freed 8. A census of the
37 left, each retried at the end of the pass for its refusal: 12 the judge scored
worse, every one for a real defect (6 border hugs, 3 legs landing about 10 px from
another route's bend or line, one through another route, one on top of another
route, one across a foreign group); 11 a node box (the moved leg would pass 0 to
5 px from a box or through it; the router keeps the same 24 px); 6 whose stretched
leg would turn back or fall short; 4 another route; 3 lld's titles; 1 a bus end.

- **A partial slide.** An end more than a port pitch off whose full slide breaks a
  clearance now slides as far toward the middle as still passes every check and the
  judge, in half-pixel steps, but only when that leaves it within half a pitch. A
  slide the judge refused is not tried shorter: adtech's pacing → budget cache,
  shortened, stopped exactly on the near-bend threshold and drew a crossing's hop
  almost on another arrow's corner. A partial slide that would lengthen the leg
  leaving the other node is refused too: that leg's bend only moves out along the
  other node, and with it the arrow's label. Marketplace's web → CDN, slid part way,
  stretched the leg under Web by 6 px, enough for "static" to leave the long leg for
  a spot beside Web's own title, for an end still 5 px off.
- **A moved leg keeps off group borders.** A changed route may not run along a group
  border closer than the review's hug band, or than it already did. The partial for
  observability's feature flags → recommend ran the dotted line on the Storage group's
  corner for 20 px, too short for the hug count to see.

Measured and dropped: a two-leg slide for turn-backs (fintech's payment orchestrator →
SWIFT, the one case it reached, then passes 19 px from the sanctions label); partial
reach limits of 4, 8 and 16 px (1, 8 and 10 ends move; past 8 the moves are slivers);
keeping a label 6 to 18 px from nodes level with it (labels move in 25 to 31 drawings,
because the compactor reserves label room the same way: its own round).

Measured over the 54 harness drawings: off-centre faces 114 to 112, length −10 px;
every other count, width and height unchanged; 3 drawings change. ride's trip service →
ETA comes to 3 px off eta-service's middle (was 11), youtube's publish to 4.5 (19.7),
fintech's identity → customers to 5 (17.9). Test:
`test_a_bent_end_slides_part_way_to_a_lone_face_middle` (cli).

## 75. The arrows on a shared face spread round its middle (2026-12-08)

Sections 68 to 74 line up arrows on faces they hold alone. A face two or more arrows
share kept the ports the router and the corner slide gave it: 176 shared faces over
the set had their ports' centre more than a quarter pitch off the face's middle
(ride hailing 15, social graph 12, hospital 8; document approval's Changes requested
took three arrows at −46, −18 and +1 px from its middle).

A third stage of the lineup pass now spreads them, last, after the lone-face stages,
so their decisions are untouched. The ports of a shared face spread round its middle
keeping their order: evenly at their present spread, or else moved along together. No
node moves, and each end moves as before: a bent end slides its leg (section 70), a
straight line moves whole only when the face at its other end lets it (a pitch clear
of that face's other ports, and no further off its middle when it holds the line
alone; section 71), a bus member's line stays. So a fan-out keeps its straight arrows
and no arrow gains a bend. A move is kept only when the shared faces' ports end up
nearer their middles in all, no lone face moves off its middle, the judge counts no
more of anything, and in the finished drawing (corner ends slid, boxes snapped) no
label goes onto a leader or floats, comes more than a quarter pitch nearer a node box,
another label or another line than it was, or ends nearer another line than its own.

Two kinds of face are left as routed:

- **A rounded face's corners.** A state's pill is drawn with a corner radius of
  0.4 of its height, so its side face is straight over a fifth of it; the port range
  (12 % to 88 %) reaches into the curve. The stage keeps its ports on the straight part,
  the corner radius (`node_corner_radius` for a card, 6 px by default) plus a quarter
  pitch from each end. tcp's CLOSED and document approval's Technical review, whose two
  or three side ports do not fit there, stay as they were; the router itself still
  uses the wider range (8 arrow ends over tcp, order and document approval sit within a
  corner radius of a pill's end: a router change for another round).
- **A table's sides.** A port on the side of a table or class box reads as pointing at
  a row; spread evenly it can land on a row divider (learning's enrolments). Nothing
  anchors a port to a row, so the stage leaves the left and right faces of a node with
  field rows alone. It costs three balances that read better (plugin's MetricsPlugin,
  warehouse's StockItem and booking's Room, where HEAD's ports sit near a corner or a
  divider); a rule that keeps a side port on a row's middle would bring them back.

Measured and dropped: judging straight moves by the summed lone-face distance (it let
booking's StayPeriod line trade from 92 to 120 px off its middle); a label check with
no slack (refused moves for sub-pixel noise); checking labels before the pixel snap,
which re-seats them (a tcp label jumped 55 px).

Measured over the 54 harness drawings: lopsided shared faces 176 to about 96;
off-centre faces 112 to 110 (deep nesting 1 to 0, ride 2 to 1); width −25 px
(document approval −11, order state −14); length −33 px; every other count and the
height unchanged. 24 drawings change. Test:
`test_shared_face_ports_spread_round_its_middle` (cli).

## 76. A table's side port names a row; an arrow meets a state's rounded outline (2026-12-08)

Two port defects section 75 stepped round.

- **A table's side port sits on a row.** A port on the side of an ER table or a class
  box reads as pointing at a row, but nothing placed it on one: ports are face
  fractions, so they landed on row dividers, on the title band's underline or in the
  corner curve (29 of 37 table side faces had a port off its rows). The row positions
  lived only in the renderer; `rdg_layout::field_row_middles` now gives each row's
  middle from the tokens (header, stereotype line, compartment divider, row height).
  The lineup's shared-face stage handles a table's side face again, but moves its
  ports to the nearest free row middles, in order and at least a port pitch apart,
  leaving the face as routed when they do not fit. A lone port whose face middle falls
  on a divider or the title band (an odd number of rows, or one) goes to the nearest
  row middle instead. A port never sits on a divider, the title band or the corner
  curve. The lineup's judge does not count a table side face whose port is on a row
  middle as off-centre; the review's own count still does (making it row-aware moved
  booking's layout: crossings +1, width +126).
- **An arrow meets a state's rounded outline.** State pills were treated as
  rectangles: the router's port range (12 % to 88 % of the face) reaches into the
  curve, since a tcp pill's straight side is 18 px, and the arrow end stopped at the
  box edge, up to 8 px short of the drawn curve. A new `Outline::Pill` (corner radius
  min(0.4 height, width/2)) sets an end on the curve in by the curve's depth, so it
  meets the drawn outline, and `spread::slide_corner_ends` slides an end on the curve
  onto the face's straight part as far as the port pitch and leg clearance allow. The
  router's range is unchanged: a strict straight-part range cost 5 bends, and every
  narrower range reshuffled tcp's layout (a crossing, a floating label).

Measured over the 54 harness drawings: table side faces with a port off its rows 8 of
37 faces to 1 (plugin's MetricsPlugin, two ports on a one-row box, stays as routed);
pill ends short of the outline by more than a pixel 5 to 0; ends meeting a pill's curve
more than 20° off square 4 to 3 (crowded faces: tcp's CLOSED and SYN_SENT, document
approval's Technical review). Crossings, bends, hugs, close parallels and width
unchanged; height −4 px (tcp), length −42 px; off-centre faces 110 to 112 (booking,
plugin and warehouse ports moved from a title band onto a row, which the review's
count reads as off the face middle; tcp −1). 13 drawings change. Tests:
`test_a_table_side_port_sits_on_a_row`, `test_an_arrow_end_meets_a_pill_outline`
(cli), `test_field_row_middles_follow_the_drawn_rows` (layout).

## 77. A label keeps off a caption's text (2026-12-08)

Arrow labels kept 2 px from node boxes (`inflate(r, 2.0)` in `Scene::cost`). Beside a
bordered box or table that reads fine: the border separates the two. The caption under
a logo, tile or flowchart mark has no border, so a label beside or under it reads as
another line of it. A census of the 54 drawings found 15 such labels in 11 drawings,
standing level beside a caption within 18 px or above or below one within 12 px
(youtube's "HTTPS video playback" 6 px over "Web client", kubernetes' "DNS resolve",
architecture's "HTTPS / GraphQL" over the mobile client's caption, marketplace's
"charge", netflix's "SQL"); about 40 labels under a caption at 18.5 px read fine.

A drawn label now keeps a lane (18 px) from a caption's text when level beside it and
1.5 units (12 px) when above or below it; a label diagonal to a caption, a corner
apart, reads apart and pays nothing. The caption box is the name, detail and
technology lines under the mark, from the mark plus the caption gap, in the node's own
font size. The rule is a placement cost (`Scene::near_caption`) on the drawing seat
only: the compactor's seat (`Seat::Beside`), which reserves room for labels, is
unchanged, so no box moves.

Measured and dropped: a square lane round the label (29 labels moved, "manifests" and
"ERP calls" onto leaders, labels jumping 100 to 600 px); a lane both ways; 8 px over
and under (left "manifests" and "SQL" at 12 px). A cost for a label lined up with
another arrow's leg fixed tcp's "active open / SYN", which reads as the close/timeout
leg's, but every label cost feeds the lineup's label check (section 75), so lineup
decisions changed in four drawings: tcp is left for its own round.

Measured over the 54 harness drawings: every count, width and height unchanged; 16
labels move in 11 drawings, all judged better or the same; two arrows move 9 px through
the lineup (ride hailing's traces, edge CDN's manifests). Test:
`test_a_label_keeps_off_a_caption` (cli).

## 78. A label does not continue another arrow's leg (2026-12-08)

Text reads along its line, so the eye runs from a horizontal leg straight on into a
label standing level with it a little further along, and the label then names that
leg's arrow, whatever lies in the gap. In tcp, "active open / SYN" (CLOSED to
SYN_SENT) sat beside its own drop at exactly the height of the close/timeout leg
ending 31 px short of it; lakehouse's right "schedule", netflix's "gRPC" (level with
"GET manifest"'s leg) and 19 more labels in 15 drawings did the same. The nearest-gap
checks (section 77 and before) never saw it: the label was still nearest its own line.

A drawn label beside its line now pays a small cost (`Scene::in_line`, weight 10) when
another arrow's horizontal leg runs level with it (within its height plus half a unit
above or below) and ends 0 to 4.5 units (two lanes) short of it. A label on its own
line or on a leader is exempt: there the eye follows the label's own line. The weight
only buys a short move along the label's own line, never a wrap, a leader or the other
side, and the rule is on the drawing seat only, so the compactor's room and every box
stay put. Section 77's note that such a cost changed lineup decisions held for a large
weight; at this weight no route moves.

Measured and dropped: weights 150 and 45 (netflix "gRPC", cicd "publish" and the
architecture's "POST /v1/charge" onto leaders or wrapped); an 8 px level margin (the
architecture's "HTTPS / GraphQL" onto a leader). Ten labels stay in line where no
cheap spot exists (the architecture's two, netflix "charge" and "origin pull",
multiplayer, warehouse, data mesh, adtech, ecommerce).

Measured over the 54 harness drawings: every count, width, height and length
unchanged; labels move in 6 drawings (tcp, lakehouse and netflix better; fintech,
ride hailing and marketplace the same or slightly better). Test:
`test_a_label_does_not_continue_another_arrows_leg` (cli).

## 79. A card under another meets it by a straight line (2026-12-08)

In plugin, MetricsPlugin stood under Handler with 57 px of their widths in common, yet
"MetricsPlugin realizes Handler" left MetricsPlugin's right face at its title band and
turned up into the middle of Handler's bottom: one bend where none was needed, and a
second port on a face with one row, so the arrow to Plugin could not sit on the row
(section 76 leaves a face with more ports than rows as routed). The search priced the
straight line's two ports, each 40 to 60 px off its face's middle (off-centre weight
about 2 per px, 230 together), above a bend and a side exit (75 plus the centred
ports, 165 together). The simplification (section 17) tried straight lines only
between the faces the search took.

It now also tries the straight line between the faces two nodes turn to each other,
whichever faces the search took: when one node stands wholly above the other (or wholly
beside it) and the two facing faces' port ranges overlap, the line runs through the
overlap's middle, else a pitch clear of the ports the two faces already hold, nearest
the middle first, never out of a captioned node's bottom (under its caption), never
between faces closer than the search's pins reach (twice its clearance plus the grid
offset) and never against a port the author named (`source_port`/`target_port`). The
candidate passes the simplification's usual tests (clear of boxes, no lane shared, no
new crossing, hugs, length), and when kept, the route's two faces change with it. The
lineup (section 68) then slides MetricsPlugin onto Handler's middle, and the arrow to
Plugin takes MetricsPlugin's right face alone, on its row.

Over the 54 drawings two change, both better: plugin (bends 17 to 16, overbent 3 to 2,
loops 1 to 0) and compiler (FunctionDecl left its left face and joined StructDecl's
bus into Item with a hook; both now rise straight into Item's bottom, bends 12 to 10,
off-centre ports 14 to 17 as two arrows share Item's bottom). Every other count is
unchanged. Of the 13 arrows the review counts as bent where a straight line would do,
the rest have no overlap of port ranges when routed (compaction and lineup make it
later), or the shared range is a pitch from another arrow's port on the face
(incident's Ticket and Attach into Close, a merge). Test:
`test_a_card_under_another_meets_it_by_a_straight_line` (cli).

## 80. The arrows on a crowded state face move onto its straight part together (2026-12-08)

Section 76 slid an arrow end on a state pill's curve onto the face's straight part, one
end at a time, as far as the port pitch and the leg clearance allow. On a crowded face
the neighbour's leg holds the end back, and three ends still met a curve at a slant,
which reads as a glancing touch: tcp's "close / timeout" entered CLOSED's lower-left
curve 42° off square and left SYN_SENT's top on its curve at 29°, and document
approval's "reject" left Technical review's curve at 22°. A pill's side face is mostly
curve (a 92 px CLOSED has 18 px of straight side for three arrows), so the ends cannot
all fit at the pitch.

The lineup's shared-face stage (section 75), which spreads a face's ports round its
middle, now also tries, for a state's face whose ports reach so far onto a curve that
an arrow meets it more than 20° off square, the ports moved along together, keeping
their pitch: onto the straight part, or centred on it when they span more than it does.
Each end moves as in section 75 (a bent end slides its leg; a straight line only where
its far face lets it). When the judge refuses the full move, shorter ones follow, half
a pixel at a time, down to the one that leaves the farthest end where the curve has
turned 20°; the longest that passes is kept. The judge is section 75's: the shared
faces' ports stand nearer their middles, no defect count rises, and no label goes onto
a leader or comes nearer a box, a label or a line. A face's lone port stays the corner
slide's (section 76).

Measured and dropped: the same block move in the final corner slide, unjudged. It put
every end square (tcp 15°, document approval 4°), but tcp's "active open / SYN" went
onto a leader across the arrow to the final state and "close / timeout" stood 4 px
from "passive open", reading as one line of text; and since the lineup's label check
runs the corner slide, it also changed two shared-face choices (order's Cancelled,
tcp's SYN_SENT centred). Steps down only to a quarter pitch onto the curve (about 8°):
the judge refused every one on tcp's SYN_SENT ("close / timeout" again beside "passive
open") and on Technical review ("reject" 2 px from its box).

Measured over the 54 harness drawings: ends meeting a pill's curve more than 20° off
square 3 to 0 (CLOSED's three left ends at 15°, 0° and 14°; SYN_SENT's "close /
timeout" 18°; "reject" 16°, with the arrow into Technical review's left face 7 px
above its middle); every count, width and height unchanged; length +54 px; smallest
port pitch on document approval 18 to 22 px. Two drawings change, both better: tcp
(both labels keep their seats beside their lines) and document approval. Test:
`test_an_arrow_meets_a_crowded_pill_face_near_square` (cli).

## 81. A bent arrow whose nodes come to overlap goes straight (2026-12-08)

Section 79 offers the router's simplification a straight line between the faces two
nodes turn to each other, but only where those faces' port ranges overlap when the
routes are drawn. Compaction and the lineup (sections 68 to 75) move boxes after that,
and on the finished drawings the review still counted 11 arrows bent where a straight
line would do: data mesh's crm into sales (a 127 px C round the left of two nodes
stacked in one column), iot's digital-twin "read" latest state (a 25 px step), multiplayer's
game events into anti-cheat (a 24 px Z), warehouse's PickList "assignee" User (down and
into User's left face, 22 px of widths in common), and seven more.

The lineup now starts with a stage on the finished drawing: a bent arrow whose two
nodes stand one wholly above the other (or wholly beside it), with the straight parts
of the faces they turn to each other overlapping, becomes the straight line through
the overlap. The line goes nearest the two faces' middles, else at the overlap's ends
or a pitch off a port the two faces hold, always a pitch clear of those ports; never
into a captioned node's bottom (under its caption) and never against a port the author
named. A bus trunk stays (its members' joints sit on its legs). The move keeps the
lineup's clearances (boxes, other routes, group borders, title text), and the judge
keeps it when the bends fall, no other count the review keeps rises, and no label goes
onto a leader or nearer a box, a label or a line. When the line alone lands so far off
a face's middle that the off-centre count rises, the node move that lines it up there
(section 68's) is tried with it. The later stages then centre the line where they can.

Left bent, and why: adtech's bidder (video) into creative-service (the line crosses
the "Campaign services" title text); marketplace's Partner API clients into WAF (a bus
trunk another arrow joins); edge CDN's shield "miss" waf and fintech's Branch teller UI
into API gateway (the overlap lies on the far side of another arrow's port on the same
face, so the line crosses that arrow); incident's Ticket into Close, observability's
feature-flags "poll flags" recommend and youtube's Mobile App into API Gateway (the
overlap is within a pitch of another arrow's port: a merge).

Measured and dropped: section 79's rule against leaving a captioned node's bottom
(the search prices that exit as a bend) kept data mesh's crm and multiplayer's game
events bent (bends +4, hooks +2); the line is drawn below the caption anyway, as the
search's own exits there are. The straight line alone, without the node move, left
warehouse's assignee bent (the line would run 66 px off User's middle, an off-centre
face the judge refuses; bends +1, hooks +1).

Measured: the four arrows above go straight, and warehouse's Order into Auditable,
a Z with a 33 px step, goes straight too once User has moved. Over the 54 harness
drawings bends 950 to 941, overbent 77 to 73, excess bends 99 to 92, near-straight
17 to 13, hooks 81 to 78, length -271 px; crossings, close pairs, off-centre faces,
widths and heights unchanged; run time 19.5 to 20.4 s. Four drawings change, all
better: data mesh (crm slides onto sales' middle), iot (digital-twin slides onto latest
state's middle), multiplayer (the line runs 12 px off both middles, where the judge
refused moving either node) and warehouse (User slides under PickList; its approver
arrow takes User's top middle). Test:
`test_a_bent_arrow_between_cards_that_come_to_overlap_goes_straight` (cli).

## 82. A bus keeps one meeting point when the lineup slides it (2026-12-14)

Section 64 gives every bus one branching point under one dot. Since section 70 the
lineup could split it: multiplayer's three HTTPS arrows into API gateway drew two dots
5 px apart (PC and Console clients' feeders ended at x 1061, Mobile's at 1066, with a
5 px stub between), and marketplace's and video conferencing's buses two dots 1 px
apart. Section 70 slid the trunk's drop (Console's) onto API gateway's middle, and the
members whose ends sat on the trunk were to follow it. Each member looked for the moved
route it sat on, the first in edge order: PC's end found the trunk, and moved with its
drop; Mobile's end, at the same point, found PC's route first, whose last leg had only
stretched over the point, so it stayed. Snapping to pixels split the same way at a
sub-pixel scale: a trunk whose rounded line would clip a box keeps its geometry
(ride hailing's partner trunk at x 1537.3), while its members' ends round to 1537.

A member's end now follows the route that carries the point on a leg: a sibling member
that only ends there carries nothing, so every member of a bus moves its end with the
trunk and they keep one meeting point. Moves that a member left behind used to block
now pass, and the judge weighs them as any other. After the pixel snap,
a member's end takes the coordinate of the trunk leg it meets, along its own last leg
and only within half a pixel, so no leg slants.

Measured over the 54 harness drawings: junction dots within 40 px of another 3 pairs
to 0; off-centre faces 115 to 112; length -23 px; width +39 px (fan arrows +20,
compiler +10, notification +9); crossings, bends, hugs, close pairs and every other
count unchanged; no slanted leg. Nine drawings change. Better: multiplayer, marketplace
and video conferencing (one dot each); hybrid cloud (the bus trunk drops onto
db_primary's middle); iot (Fleet console's REST bus meets device-registry's middle);
ride hailing (Partner integrations' trunk drops straight onto WAF's middle); compiler
(Expr stands over CallExpr, the inheritance trunk on both middles); fan arrows
(users-service stands under api-gateway, at a wider canvas). Same: notification (the
Message-Channel line is lined up by moving Channel instead of Message, a 9 px wider
canvas). Test: `test_bundled_diagrams_keep_arrows_and_ports_readable` (cli), through `split_bus_dots`.

## 83. Two arrows that leave as one line say their label once (2026-12-14)

lld's review loop sends "pass: clean" to both backends: two arrows out of its bottom
corner, drawn down one line for 58 px before they part. Section 28 folds a repeated
label only at three arrows, because two arrows drawn apart (two transitions into one
state) misread when one of them goes bare; so the shared line carried the text twice,
on leaders either side of it. Two arrows of one node with the same text now say it
once when their lines run together from that node (or into it) for at least the
label's length along the line plus the bend and end clearances: the text stands on
the stretch they share, where it names both. Arrows that part sooner keep a label
each, as before. The stretch is held only for the drawn label, like a bus's (section
66), so no box moves for it.

Measured over the bundled drawings: one drawing changes, lld (one "pass: clean",
beside the shared line under the review loop); every other output is byte-identical.
Test: `test_two_arrows_that_leave_as_one_line_say_their_label_once` (cli).

## 84. A bent arrow drops a step a moved box no longer needs (2026-12-14)

The search router steps a leg sideways round a box's inflated outline; compaction then
moves the box aside but keeps every route's shape, so the step survives where the
straight continuation is now clear. ride hailing's "TripUpdated" from trip-service to
trip-events stepped 25 px across inside the streaming backbone, five bends where three
do; youtube's "query" from the recommendation service steps 24 px under video_blobs
(the two-bend route had been blocked by 1 px before compaction moved video_blobs left).

The lineup now drops such a step: two bends that only shift a leg sideways between two
legs running the same way. One of the two legs moves onto the other's line, never an
end's own leg, so no port moves; the leg beyond it stretches, keeping its direction
and at least a jog (a stub when it is an end leg). It is judged as a straight line is
(section 81): bends fall, no defect count rises, every clearance holds, labels keep
their air. It runs after the node moves of the lineup and before the bent-end slides;
run before the node moves it blocked marketplace's shipping move (the straightened
arrow ran 19 px from shipping's caption).

Measured over the 54 harness drawings: bends 941 to 939, border hugs 10 to 9, zigzags
34 to 33, excess 92 to 90; crossings, off-centre, hooks, length and size unchanged.
One drawing changes, ride hailing (better: "TripUpdated" five bends to three, its label
on the leg above trip-service). youtube's "query" stays stepped: without the step its
label moves onto the long leg 14 px from "GET", under the labels' floor of a stub less
a quarter pitch (20 px), and the judge refuses it. Its "GET" keeps four bends, the
fewest round the video_metadata table into Metadata Cache's top (the three-bend entry
into the side face is a hook, section 23). Test:
`test_a_bent_arrow_drops_a_step_between_legs_that_run_on` (cli).

## 85. A label keeps the air the lineup holds labels to (2026-12-23)

Section 84 left youtube's "query" stepped: without the step its label moved onto the
long leg 14 px from "GET", and the lineup's label guard (`labels_keep`, a stub less a
quarter pitch, 20 px) refused it. The guard re-places every label before it judges,
but the placer itself kept labels only 3 px apart, so it seated the very label the
guard then refused. The placer now pays two points per px a label stands nearer than
a stub (24 px) to a label already placed (`Scene::near_label`, the drawn seat only, so
no box moves), the same gap the guard measures. youtube's "query" drops its step (four
bends to two): "GET" moves down its own leg and "query" sits on its long leg, 42 px apart.

Measured over the 54 harness drawings: bends 939 to 935 (youtube -2, fintech -2, the
ISO 8583 arrow's step), zigzags 33 to 32, length -43 px; crossings, hooks, off-centre,
floating and size unchanged. Eight drawings change. Better: youtube, fintech (also
"balances" no longer stacked under "accruals"), data mesh ("discover" no longer paired
with "enforce"), kubernetes (the two "scale signal" labels no longer stack into one
block), observability ("remote write" off "rules"), video conferencing (the summarizer's
orange arrow meets the tile, not its corner). Same: order state machine ("if paid" 20 px
lower), tcp ("SYN+ACK / ACK" onto its vertical leg, "SYN / SYN+ACK" under its leg).
Test: `test_a_label_keeps_the_air_the_lineup_holds_labels_to` (cli).

## 86. Activation bars follow fragment operands (2026-12-23)

UML: the operands of a combined fragment with several of them (`alt` / `else`, `par` /
`and`) are alternatives, each starting from the state the fragment started in. The
activation pass read the script as one flat list instead: a call opened a bar when any
later reply went back from its receiver to its caller, wherever that reply stood, and
one reply could serve several calls. So saga's "16. release items", which has no reply
in its operand, found "21. released" in the outer `else` and drew Inventory's bar across
the `[card declined]` separator down to 21, with a nested bar at 20; blue/green's
"4. create green deployment" kept a bar on Kubernetes past its destroy ✕ down to 18,
because "7. ready 3/3" (the answer to 6) counted for 4 as well; and checkout, login,
OAuth device flow and saga drew no bar at all in their `else` operands, though the
participants there were still mid-call (their replies are in that operand).

Each reply now answers one call: the most recent unanswered call from the reply's
receiver to its sender, in the current state. The pairing walks the script tree: the
calls pending when a fragment with several operands starts are saved, every further
operand starts from them again, and after the fragment the script goes on from the
last operand's. A call opens a bar only when a reply answers it (`activate` /
`deactivate` still override, and a bar still open at the end still closes at its
participant's last message). Bars follow the same state: at each further operand's
separator the bars open when the fragment started are drawn again, at the same nesting
depth, from the separator line; bars still open at the end of an operand stop at the
separator that ends it. A bar open across the whole fragment is two segments meeting at
the separator, so it reads as one. Single-operand fragments (`opt`, `loop`, `critical`,
`break`) change nothing. Arrows meet the bar segment of their operand.

Measured over the bundled drawings, six sequence diagrams change and every other
drawing is byte-identical (incident response and OAuth sequence too). Bars (count,
total height in px): blue/green 4 → 4, 1023 → 193 (Kubernetes keeps only the 6-7 bar;
Monitoring's bar is restored in `[SLO breached]` down to 13); checkout 7 → 12, 1897 →
2616 (in `[declined]` web app, gateway, orders-api, payments-api and Stripe are active
down to 20, 19, 18, 16, 15); login 7 → 8, 2036 → 1790 (OTP Session's bar from its
create 8 goes, 14 answers 13; auth-api active in `[invalid password]` down to 18; API
Gateway's bar is split at the separator); OAuth device flow 8 → 10, 508 → 590 (the
authorization server active in `[slow_down]` and `[approved]` down to 13 and 14); saga
8 → 11, 1088 → 1464 (Inventory's bars only at 4-5 and 20-21, none for 16; the
orchestrator active in every operand down to 12, 18 and 24; Payment in `[card
declined]` down to 19, Shipping in `[no carrier capacity]` down to 13); webhook retry
2 → 4, 112 → 194 (Customer endpoint active in `[5xx or timeout]` and `[4xx]` down to
503 and 410). Tests: `a_reply_answers_one_call`,
`each_alt_operand_starts_from_the_bars_open_before_it`,
`a_call_in_one_operand_does_not_reach_into_the_next` (rdg-layout sequence),
`test_an_activation_bar_is_restored_in_each_alt_operand` (cli).

## 87. An async message is a solid line in a sequence diagram (2026-12-23)

UML draws an asynchronous message as a solid line with an open arrowhead, and keeps
the dashed line for a reply (a return value); Mermaid (`-)`) and PlantUML (`->>`) do the
same. The theme's edge styles are global, and there `async` is dashed with an open head,
which suits architecture drawings (dashed = event) but in a sequence diagram made an
async message and a reply both dashed lines with open heads, told apart only by colour
and dash length. In the black-and-white themes even the colour is gone, so login's
"10. SMS code" read like "5. count", and checkout's "26. email receipt" like a return to
the Shopper.

The theme's `sequence:` section now has `message_styles`, edge styles that replace the
`edge_styles` entry of the same name, whole, in sequence diagrams only (a key-by-key
merge could not say "no dash"). The built-in themes set `async: {color: "@messagebus",
head: open, head_fill: false, label: Async message}`: solid, open head, the messaging
colour. Both renderers and the legend read it (the draw.io message has no `dashed=1`,
the legend sample is a solid line), and replies stay dashed. Architecture and flow
drawings are untouched. (Section 98 lifts the trade-off: a message style now overrides only
the fields it sets, and `dash: null` says "no dash".)

Measured over the bundled drawings, the seven sequence diagrams change (SVG and draw.io)
and every other drawing is byte-identical: async messages turn solid in blue/green (3),
checkout (4), incident response (6), login (2), OAuth device flow (1), saga (2) and
webhook retry (5), and each legend's async sample turns solid and reads "Async message"
for "Async / event". No geometry moves. Tests:
`every_theme_draws_an_async_message_solid_and_a_reply_dashed` (rdg-render-core theme),
`test_an_async_message_is_solid_and_a_reply_dashed_in_a_sequence` (cli, light and
mono-light).

## 88. A message label sits in a clear stretch of its arrow (2026-12-23)

A message label is drawn above its arrow on an opaque backdrop, and it used to be centred
over the whole arrow. When the arrow passes other participants the middle often falls on
one of their lifelines or activation bars, or on a group box's border, and the backdrop
then cuts it: the bar reads as interrupted and the text sits on a line. Login's
"10. SMS code" sat on API Gateway's bar, blue/green's "8. GET /healthz" on the
Kubernetes lifeline, the OAuth device flow's "1. POST /device_authorization" across the
Phone browser lifeline and the User devices border. Mermaid centres labels, PlantUML
starts them at the sender, Ambler's UML style guide puts them by an arrow end; what they
share is that a lifeline must not strike through a label, so the label goes to a clear
stretch of its own arrow.

The layout now computes each label's centre (`SequenceMessageLayout::label_x`) and both
renderers draw it there (the draw.io label as an offset from the arrow's middle). Along
the arrow, between its two attach points, the uprights are the lifelines and activation
bars beside the label's height (a bar at its full width) and the vertical borders of
group boxes. A label whose middle placement clears them all, by a quarter unit beyond
its backdrop, stays in the middle. Otherwise it is centred in the clear stretch between
uprights, each a quarter unit short of its ends, that it fits and that lies nearest the
middle (a tie goes to the sender's side). When it fits none, group borders may run
under it (a dashed box edge reads through a label, a lifeline cut by a backdrop does
not) and the stretches between lifelines and bars are tried the same way. When it fits
none of those either, it stays in the middle, where the spacing solver already made
room for it. The spacing solver is unchanged: this is placement within the room that
exists, and a moved label never leaves its arrow.

"Nearest the middle" rather than "first from the sender": the first-from-sender rule
was rendered too, and it sent labels of long arrows to the far end while their clear
neighbours stayed centred (OAuth device flow's "15. GET /profile" at the TV app,
"24. 401 invalid_token" at the resource server, under a centred "23."). Over the eight
sequence drawings it put 40 of 157 labels more than a quarter of their arrow off its
middle (up to 356 px) and 62 consecutive pairs more than 100 px apart; nearest the
middle, 17 (up to 179 px) and 36, with the same 20 labels left over something.

Measured over the bundled drawings with a scan of the SVGs (a label backdrop that
overlaps a lifeline, a bar or a group box's vertical border), the eight sequence
diagrams change (SVG and draw.io) and every other drawing is byte-identical. Labels over
something, before → after (of which on a lifeline or bar): blue/green 5 (5) → 0;
checkout 14 (2) → 4 (0); incident response 11 (8) → 2 (0); login 12 (3) → 5 (0); OAuth
device flow 19 (13) → 7 (1); OAuth sequence 6 (6) → 0; saga 13 (8) → 1 (0); webhook
retry 6 (3) → 1 (0); in all 86 (48) → 20 (1) of 157 labels. The one left on a lifeline
is the OAuth device flow's "2. device_code, user_code, verification_uri", wider than any
stretch of its arrow; the 19 on a group border are labels of arrows that cross a group's
edge where no stretch between borders is wide enough (login's "17. 200 + token" across
the gap between the Auth Service and Edge boxes). Tests:
`a_label_moves_off_a_lifeline_into_a_clear_stretch`,
`a_label_crosses_a_group_border_rather_than_a_lifeline`,
`a_message_label_clears_an_active_bar_it_passes` (rdg-layout sequence),
`test_a_message_label_does_not_sit_on_a_lifeline_or_bar_it_passes` (cli).

## 89. An activation bar hides the lifeline under it (2026-12-23)

UML draws an execution specification as a rectangle over the lifeline: PlantUML fills it
white, Mermaid with a solid colour, and neither lets the lifeline show through. Our bar
was the participant's category colour at 0.28 opacity, drawn over the dashed lifeline,
so every bar read as a hollow box with a dashed line down its middle (login's API
Gateway), and over a group box's tint its colour shifted with the tint behind it.

The bar now takes the same tint as a solid colour: the category colour at 0.28 mixed
over the canvas background (`theme::tint_over`), so it keeps its hue in every theme,
hides the lifeline, and looks the same inside and outside group boxes. Both renderers
draw it after the lifeline; the SVG rect has no `fill-opacity` and the draw.io cell no
`fillOpacity`. A theme whose activation `fill` is a colour of its own is drawn as
before.

Measured over the bundled drawings, only the activation bars of the eight sequence
diagrams change (SVG and draw.io, the fill alone) and every other drawing is
byte-identical: blue/green 4 bars, checkout 12, incident response 5, login 8, OAuth
device flow 10, OAuth sequence 6, saga 11, webhook retry 4. Tests:
`a_tint_over_a_background_is_solid` (rdg-render-core theme),
`test_an_activation_bar_hides_the_lifeline_under_it` (cli, light and mono-light, and
draw.io).

## 90. Participant heads repeat at the foot of the lifelines (2026-12-23)

Every bundled sequence drawing is 1,200-1,700 px tall, and its participant heads stood
only at the top: at the bottom a reader saw seven to nine bare dashed lines and had to
scroll up to learn whose they were. Mermaid (`mirrorActors`, on by default) and PlantUML
(the foot box, shown unless `hide footbox`) repeat the heads under the lifelines;
sequencediagram.org and WebSequenceDiagrams offer it, and UML allows it.

The theme's `sequence:` section has `foot_heads` (true in light, so in every built-in
theme). When it is on, the layout puts each participant whose lifeline is not ended by
a destroy ✕ a second time under its lifeline (`SequenceLayoutInfo::foot`): the same box
as its head, the same width and height, an actor as its stick figure and name, all tops
on one row where the lifelines end, so each lifeline ends at its foot box's top edge. A
participant created mid-diagram gets one too; one destroyed (login's OTP Session,
blue/green's Kubernetes) does not, its line still ends in the ✕. Group boxes close
under the foot row, as far below its tallest box as their sides are from the heads, and
the canvas (and a legend placed under the lifelines) moves down with it. Both renderers
draw a foot head with the same call as the head (in draw.io a cell `<id>_foot` of the
same style; SVG icon ids numbered past the top row's, so no id repeats); no arrow
attaches to one. With `foot_heads: false` every drawing is byte-identical to before.

Measured over the bundled drawings, the eight sequence diagrams change (SVG and draw.io)
and every other drawing is byte-identical; with the switch off all of them are. Each
grows by its foot row's height: blue/green 1396 → 1466 px, checkout 1631 → 1701,
incident response 1470 → 1540, login 1555 → 1625, saga 1581 → 1651, webhook retry
1378 → 1448 (+70 each, the tallest head a card with a subtitle), OAuth device flow
1702 → 1754 (+52), OAuth sequence 684 → 734 (+50). Tests:
`heads_repeat_in_one_row_at_the_lifelines_feet` (rdg-layout sequence),
`test_participant_heads_repeat_at_the_foot_of_the_lifelines` (cli).

Since section 92 the foot row is drawn by default only on a tall diagram; OAuth sequence
has none.

## 91. A participant destroyed in one branch comes back after it (2026-12-23)

A destroy ended the receiver's lifeline for good wherever it stood. In blue/green the
destroy of Kubernetes ("15. delete green") sits in the `else` operand of an `alt` inside
the rollout `loop`, yet message "18. scale blue to 0", after the loop, went to
Kubernetes: its arrow pointed at empty canvas under the ✕.

UML reads an operand of `alt`, `opt`, `loop` and `break` as one that may not run (a
guard that fails, a loop of zero passes, a break not taken), so a participant it
destroys may still exist after the fragment; `par` and `critical` run every operand
(and `region` its one), so a destroy there is a destroy of the whole sequence. The rule
now: a destroy ends the lifeline in its ✕ only within the operand of the innermost
`alt`, `opt`, `loop` or `break` that encloses it (`par`, `critical` and `region` are
looked through). The lifeline is absent for the rest of that operand and comes back
where the operand ends: at the separator before the next operand, so the other branch
shows the participant alive, else at the fragment's bottom. A destroy inside no such
fragment ends the lifeline for good, as before, and so does one of a participant created
in that same operand (it is gone after the operand whether it ran or not; login's OTP
Session, created and discarded inside `opt: MFA enabled`, keeps its ✕ and no line after
it). A participant whose last stretch ends in a destroy for good gets no foot head
(section 90); one destroyed only inside a branch gets one.

`SequenceLayoutInfo::lifelines` now holds one or more stretches per participant, top to
bottom, each ending in the ✕ or at the lifelines' end; the renderers draw each as
before. In draw.io a participant's first stretch keeps the ids `<id>_lifeline` and
`<id>_destroy` and later ones take `_2`, `_3`, …, so drawings with no such destroy are
byte-identical.

Measured over the bundled drawings, only blue/green changes (SVG and draw.io): the
Kubernetes lifeline comes back at the bottom of the `alt` and runs to a foot head under
the lifelines, so message 18 ends on it; every other drawing is byte-identical. Tests:
`a_participant_destroyed_in_one_branch_comes_back_after_it` (rdg-layout sequence: an
`alt`, a `par`, a participant created and destroyed in one `opt`),
`test_a_participant_destroyed_in_one_branch_comes_back_after_it` (cli).

## 92. Participant heads repeat at the foot only on a tall diagram (2026-12-23)

The foot row (section 90) is there for a tall drawing, where the heads at the top are
off screen while the last messages are read. On a short one they are a glance away and
the row only adds weight: on a 4-message diagram it is a third of the content's height.
Short drawings compared with and without it, by lifeline length: a 4-message diagram 200
px, a 7-message one 321 px, an 11-message one 587 px and the bundled OAuth sequence 556
px all read better without; the seven other bundled sequence drawings, at 1216-1539 px,
need it.

The rule: the layout draws the foot row when the lifelines are longer than 100 units
(800 px at the default 8 px unit), measured from under the heads to where the lifelines
end, which is the longest lifeline. 800 px is about one laptop screen of drawing below
the heads, and it falls in the gap between 587 and 1216 px, so no measured drawing sits
near it. The theme's `sequence.foot_heads` stays the override, now with three settings:
absent (the default, in every built-in theme), only on a tall diagram; `true`, always;
`false`, never. `light.yaml` no longer sets it and documents the three settings in a
comment, so the themes that extend it leave it absent too; `--print-theme` prints it only
when a theme sets it. `SequenceTheme::foot_heads` and `DesignTokens::seq_foot_heads` are
`Option<bool>`.

Measured over the bundled drawings, only OAuth sequence changes (SVG and draw.io): its
foot row goes and it is 734 → 684 px again, byte-identical to its output before section
90; every other drawing is byte-identical. Tests:
`heads_repeat_at_the_foot_only_on_a_tall_diagram` (rdg-layout sequence: a short diagram
has no foot row by default and one with `true`, a tall one has one by default and none
with `false`), `test_a_short_sequence_diagram_has_no_foot_row` (cli: each head drawn
once). The section 90 tests and the section 91 layout test, on short diagrams, now set
`foot_heads: true`.

## 93. A plain message's label is in the label colour, not the line's grey (2026-12-23)

In a sequence diagram the message labels are what the drawing says, yet they were its
faintest text. The light theme sets `edge_label: {color: "#5b6474", use_edge_color:
true}`, so a label took its arrow's colour: a plain message's the edge grey `#8b95a5`, a
reply's the reply style's lighter `#9aa3b2`, both at 10 px on the `#f7f8fa` canvas. That
is 2.85:1 and 2.39:1, under WCAG AA's 4.5:1 for small text, while `edge_label.color`
(the theme's muted text, 5.61:1) went unused. The dark theme had the same pattern: edge
`#64748b` (4.24:1) and reply `#475569` (2.66:1) on `#020617`, with `edge_label.color`
`#94a3b8` (7.87:1) unused.

The rule, in sequence diagrams only: a message drawn in one of the theme's plain greys,
the edge colour or the reply style's colour (both compared as resolved colours), has its
label in `edge_label.color`. A message with a colour of its own, a style's or a
category's (async's orange `@messagebus`, an error's red, a message's own `color:`),
keeps that colour on its label when `use_edge_color` is on, as before. Self-call labels
follow the same rule.
The line itself is unchanged: a thin grey line reads at 2.4-2.9:1, a 10 px word does
not. Architecture and flow drawings are untouched (byte-identical).

The light and dark themes change. mono-light, mono-dark and classic set `use_edge_color:
false` and already drew every label in `edge_label.color`, so they do not change. It is a
theme choice: a diagram that wants labels in the line's grey again sets its label colour
to the edge colour, e.g. `theme: {extends: light, edge_label: {color: "#8b95a5"}}`
(replies then take the edge grey too rather than their own lighter one).
`look::message_label_color` decides it, and both renderers call it.

Measured over the bundled drawings, the eight sequence drawings change (SVG and draw.io),
each only in its plain and reply labels' colour (`#8b95a5` and `#9aa3b2` to `#5b6474`);
every other drawing is byte-identical. Test:
`test_a_plain_message_label_is_in_the_label_colour` (cli: a plain message's and a reply's
label in `#5b6474`, an async one's in a colour of its own; section 94 darkens it).

## 94. A coloured message's label is darkened to read, its line keeps its colour (2026-12-24)

Section 93 left a message with a colour of its own labelled in that colour. In the light
theme an async message is `@messagebus`, `#ea580c`, and that orange as 10 px text on the
`#f7f8fa` label background is 3.35:1, under WCAG AA's 4.5:1. The dark theme's async
`#fb923c` on `#020617` is 8.91:1 and was fine.

The rule, in sequence diagrams only: a label that takes its message's colour keeps that
colour's hue but reaches 4.5:1 against `edge_label.background` (WCAG 2 relative
luminance). A colour that already reaches it is used as written, byte for byte. One that
does not is mixed toward black on a light label background (luminance over 0.179, where
black and white tie) or toward white on a dark one, by the least fraction that reaches
4.5:1 once the mix is rounded to `#rrggbb` (bisection over the fraction). The light
async label becomes `#c64a0a` (4.51:1), still orange and apart from the plain label
colour `#5b6474`. The line itself keeps `#ea580c`: only the label text changes. A colour
that is not `#rrggbb` (a name, or one with alpha) is left as written. Plain and reply
labels (section 93) are untouched, and so are the themes with `use_edge_color: false`.
`look::message_label_color` decides it, through `look::readable_on`, and both renderers
call it.

Architecture and flow edge labels are not changed by this rule. Tests:
`look::tests::a_label_colour_too_faint_for_its_background_is_darkened_to_aa` (core: the
orange reaches 4.5:1 and stays orange, a passing colour is unchanged) and
`test_a_coloured_message_label_reaches_aa_contrast` (cli: the light async label is at
least 4.5:1 on `#f7f8fa`, is neither `#5b6474` nor `#ea580c`, and the line stays
`#ea580c`).

## 95. `--check` warns on a message to a destroyed participant (2026-12-24)

Before section 91 a message after a destroy pointed at empty canvas under the ✕ and
nothing said so; section 91 fixed the one case where the participant should have come
back (blue/green's message 18), but a script can still send a message to a participant
that is gone, and the drawing then shows an arrow ending on no lifeline.

`rdg --check`, and the diagnostics a render prints, now warn on every message whose
sender or receiver is destroyed at that point, by section 91's rule: a destroy inside no
`alt`, `opt`, `loop` or `break` operand removes the participant for good; one inside such
an operand (the innermost; `par`, `critical` and `region` are looked through) removes it
until that operand ends, so a later message in the same operand warns and one in the
next `else` branch or after the fragment does not; a participant created in that operand
and destroyed there stays gone. A destroy of a participant already gone is a message to
it and warns too. A created receiver is not judged (its arrow ends on its new box), a
self-message neither creates nor destroys (the layout skips both for one), and a note
`over`, `left_of` or `right_of` a destroyed participant warns as well. Each warning names
the step's field, the participant and the step that destroyed it, e.g.
``sequence[3].from: `b` was destroyed at sequence[2], so this arrow starts on no
lifeline — move the message before the destroy, or drop `destroy` ``; inside the
operand the message says "earlier in this operand" and the hint adds "or after the
operand". It is a warning, not an error: the drawing is still made.

The check walks the YAML steps (`lifeline_gaps` in rdg-cli's validate.rs), not the
layout, which runs only after validation passes; the layout's `walk` keeps its own copy
of the rule with geometry attached. A test pins the two together:
`lifeline_warnings_agree_with_the_drawn_lifelines` lays out every bundled sequence
diagram and four small scripts and checks that a message end is warned about exactly
when it meets no drawn lifeline stretch. None of the bundled diagrams warns (blue/green
and login, the two with a destroy, included); no drawing changes. Tests (rdg-cli
validate): `warns_on_a_message_to_a_participant_destroyed_for_good`,
`warns_on_a_message_later_in_the_operand_that_destroyed_it`,
`a_participant_destroyed_in_an_operand_is_back_after_it_and_in_the_next_branch`,
`a_participant_created_and_destroyed_in_one_operand_stays_gone`,
`a_destroy_inside_a_par_is_for_good`, `warns_on_a_note_by_a_destroyed_participant`, and
`test_check_warns_on_a_message_to_a_destroyed_participant` (cli).

## 96. A self-call's label keeps off group borders (2026-12-24)

A self-call's label is drawn right of its loop, and the column spacing made room for it
up to the next participant's lifeline, but nothing kept it off a group box's border
between the two. A group's border sits a group padding outside its members' heads,
whatever they draw, so when the caller was the last member of its group the label ran
out across its own group's border, and often the next group's as well: login's
"9. generate code" on OTP Session crossed both the Auth Service and the Data borders,
webhook retry's "sign payload (HMAC)" on Delivery worker the Delivery pipeline border.
The same happens when the caller stands just left of a group (the next group's border
is a group padding left of that member's head).

A self-call's loop and label now count as content of the caller's column. A group's box
encloses its members' self-call loops and labels as well as their heads (the label's
right end plus the group padding, measured on the placed loop). And where a group
border runs between the caller and its right neighbour, the gap between their lifelines
is at least the label's reach (a bar, the loop, the quarter-unit gap and the text) plus
what lies right of a head's edge at such a boundary by default (two group paddings, the
participant gap and half the neighbour's head): the next column stands from the label as
it would from a head. Without a group border in between, the existing rule (room up to
the neighbour's lifeline) is unchanged, so drawings without groups do not widen.

Two other remedies were weighed. Moving the label to the left of the lifeline when the
right is blocked costs no width, but rendered on login it reads as detached from its
loop, across the lifeline and bar from it; UML tools draw the label beside the loop.
Wrapping cannot help: login's label starts 28 px before the border. Growing the
caller's group is the one rule that holds both cases and keeps the label by its loop.

Measured with a scan of the SVGs (a self-call label line's text box, at 6 px a character
and 13.5 px a line, against group box borders, lifelines and activation bars), over the
eight bundled sequence diagrams: 3 crossings (all group borders, 2 of 6 label lines)
before, 0 after; no self-call label crossed a lifeline or bar before or after. Two
drawings change, SVG and draw.io, the rest are byte-identical: login (the Auth Service
box 336 → 416 px, the Data group and everything right of it 85 px further right, the
drawing 1372 → 1457 px wide) and webhook retry (the Delivery pipeline box 568 → 631 px,
the drawing 1428 → 1501 px wide); neither grows taller. On login the `opt` fragment
round the call now ends 2 px from the Data box's left border (its edge sits a fragment
padding past the label, the border a group padding and participant gap past it), the
same near-coincidence of a fragment edge and a group border the drawing already had at
the Edge box; keeping fragment edges off group borders is left to its own rule. Tests:
`a_group_box_holds_its_members_self_call_labels` (rdg-layout sequence),
`test_a_self_call_label_does_not_cross_a_group_border` (cli).

## 97. A fragment's side keeps off a group border (2026-12-24)

A combined fragment's frame is sized from what it holds (its messages, notes and
nested frames, plus a padding of half a bar, the keyword's width and three units), and a
participant group's box from its members' heads and self-call labels (plus the group
padding). Nothing kept the two apart, so a frame's vertical side could land a few pixels
from a group's border, which runs the full height of the drawing: two parallel lines
0-5 px apart read as one thick line, and the reader cannot tell which box it belongs to.
On login the `opt` round the OTP challenge ended 2 px left of the Data box (an `opt`'s
padding, 47 px, about equals a group padding plus the participant gap past the label it
pads), and the `loop` round the token refresh 2 px right of the Edge box.

A frame's side now stands at least a group padding (1.5 units, 12 px by default) off
every group border. That is the room a group box already keeps between its border and
its members' heads, the smallest gap the drawing uses to tell a box's border from what
stands next to it; every other side-to-border pair on the bundled drawings was 15 px or
more apart already. A side nearer than that moves to exactly that gap inside or outside
the border, whichever is nearer its first place (a tie, a side right on the border, goes
toward the frame's content), among the places that keep the frame round what it holds:

- the left side never comes nearer its content than its full padding, which is what
  keeps the keyword tab clear of the outermost lifeline's activation bar;
- the right side keeps half a bar and the three-unit margin past its content (the
  padding without the keyword, which only the left side's tab needs), or its full
  padding where a nested frame is what reaches that side, so nesting gaps never shrink;
- the frame stays as wide as its header (keyword tab and widest guard);
- the new place must itself be clear of every group border.

When neither place qualifies the side stays where it was. The move happens as each frame
is closed, before its parent is sized, so a parent pads round its children's moved sides
as usual. To have the borders then, the group boxes' sides (members' heads and self-call
loops and labels) are computed before the walk over the script instead of after it, with
the same values (all bundled drawings byte-identical with that step alone).

Measured with a scan of the SVGs (each fragment rect's vertical sides against each group
rect's, where their heights overlap) over the eight bundled sequence diagrams: 2 pairs
nearer than 12 px before (both login, 2 px each), 0 after; the nearest pairs after are
12 px (the two moved sides), then 15 px as before. The nearest lifeline to a fragment
side stays as it was on every drawing (login 47 px), no fragment side crosses a label
backdrop, note or head before or after, and no self-call label crosses a border, lifeline
or bar (section 96's scan). Only login changes, SVG and draw.io, the rest are
byte-identical: the `opt` frame's right side moves 10 px in (972 → 962 px wide, now 12 px
left of the Data box, 37 px past the "9. generate code" label), and the `loop` frame's
right side 10 px out (304 → 314 px wide, now 12 px right of the Edge box, in the gutter
before the Auth Service box). The drawing keeps its size (1457 x 1625). Tests:
`a_fragment_side_moves_a_clear_gap_off_a_group_border` (rdg-layout sequence),
`test_a_fragment_side_keeps_off_a_group_border` (cli).

## 98. A message style overrides only the fields it sets (2026-12-24)

Section 87's `sequence.message_styles` replaced the edge style of the same name whole,
because a key-by-key merge of parsed styles could not tell "no dash" from "dash not set".
The light theme (which every built-in extends) therefore restated the whole async style
(`color: "@messagebus", head: open, head_fill: false`) to change two things, the dash and
the legend label. A user who overrode `edge_styles.async` (a diagram's
`theme: {edge_styles: {async: {color: "#d00"}}}`, or a theme file that `extends: light`)
saw the override in flow and architecture drawings and not in sequence diagrams, where the
built-in message style won whole.

A message style now overrides only the fields it sets: in sequence diagrams each
`message_styles` entry is laid key by key over the `edge_styles` entry of the same name.
The entry is kept as the YAML mapping it was written as (`sequence.message_styles.<name>`
is a mapping of edge-style fields, checked like one when the theme loads, unknown keys and
`@category` colours included), so `dash: null` says "solid" and differs from no `dash`
("the edge style's"); the parsed edge style alone cannot hold that difference. The light
theme's entry says only what differs, `async: {dash: null, label: Async message}`, and
`rdg --print-theme` shows it so. No theme key is added. Precedence, lowest first: the
built-in edge style, the user's `edge_styles` override, the built-in message style, the
user's `message_styles` override, each field on its own. So a user's
`edge_styles.async.color` reaches async messages, which stay solid and keep the
"Async message" legend label, while a user's `message_styles.async.color` wins over both.
An entry that names every field (as an older `--print-theme` wrote it, nulls included)
still replaces the edge style whole; one written by hand without a `dash` now takes the
edge style's dash, so a custom theme that copied section 87's async entry needs
`dash: null` added to stay solid.

The other built-in themes (dark, mono-light, mono-dark, classic) set no `message_styles`
of their own and inherit the light theme's. The resolved async message look is the same
as before for every built-in theme, so every bundled drawing is byte-identical (SVG and
draw.io). Tests: `unknown_keys_and_categories_are_errors` (rdg-render-core theme, an
unknown key in a message style),
`test_an_edge_style_override_reaches_a_sequence_message` (cli: an `edge_styles.async`
colour reaches the message, which stays solid; a `message_styles.async` colour wins).

## 99. An edge's label is darkened to read, its line keeps its colour (2026-12-24)

Section 94 made a sequence message's label readable and left every other diagram as it
was. Flowchart, architecture, ER, class and state edges share one label path, and with
`use_edge_color` their labels took the line's colour as written. In the light theme on
the `#f7f8fa` label background that is 2.85:1 for a plain edge (`#8b95a5`), 2.39:1 for a
reply (`#9aa3b2`), 3.55:1 for backend green, 3.35:1 for the messaging orange of `async`,
3.47:1 for cloud teal, 2.76:1 for security amber, 2.41:1 for neutral grey; in the dark
theme on `#020617` a plain edge (`#64748b`) is 4.24:1, a reply 2.66:1, error red 4.18:1.
Edge labels are 10-11 px text, and WCAG AA asks 4.5:1 of text that size.

The rule, for every non-sequence diagram: an edge's label text takes the colour it took
before (the edge colour under `use_edge_color`, else `edge_label.color`) passed through
section 94's `readable_on` against `edge_label.background`. A colour that reaches 4.5:1
is used as written; one that does not is mixed toward black on a light label background
or white on a dark one by the least fraction that reaches it, so it keeps its hue. The
light plain label becomes `#6b7380`, the reply `#6c737d`, async `#c64a0a`; the dark
plain label `#69798f`, the reply `#6d7888`. No option, flag or theme key is added.

Untouched: every line. The edge stroke and the leader line of a label standing off its
line (SVG and draw.io) keep the unadjusted colour; only the label text changes. An
explicit `label_color` on an edge (or its `edge_styles` preset) is the author's word and
is used as written. Sequence labels keep section 94's rule (`message_label_color`). The
classic, mono-light and mono-dark themes set `use_edge_color: false` with label colours
at 7.58, 10.37 and 13.36:1, so their drawings do not change; the light and dark themes
do. `look::edge_label_color` decides it; the SVG renderer reads it for the label text's
`fill`, draw.io for the edge's `fontColor`.

Tests: `look::tests::an_edge_label_reaches_aa_unless_the_author_chose_its_colour`
(core: the light plain label reaches 4.5:1, an explicit `label_color` is returned as
written, a passing colour is unchanged) and `test_an_edge_label_reaches_aa_contrast`
(cli: a plain and an async label in the light theme and both in the dark theme reach
4.5:1 in SVG and draw.io, and the lines keep `#8b95a5`, `#ea580c` and `#64748b`).

## 100. An ER end states its minimum and maximum (2026-12-23)

In crow's-foot notation every end of a relationship states a minimum and a maximum,
the maximum nearest the table: `||` exactly one, `o|` zero or one, `|<` one or many,
`o<` zero or many (Mermaid, PlantUML's IE notation and draw.io's ER markers all draw
it so). rdg had it wrong three ways. `zero_to_many` drew "zero or one" at the parent
and a bare crow's foot at the child, which says a child's parent is optional, the
reverse of what the style and its aliases (`0..*`, `0:n`) mean and of how the bundled
schemas use it (a lesson may have no quiz, every quiz has its lesson). The SVG knew
only three of draw.io's six ER markers, so `ERzeroToMany` and `ERoneToMany` fell back
to the flow arrowhead, and it drew `ERone` as two bars where draw.io draws one, so the
bundled .drawio files showed a bare `|` where the SVG showed `||`. And an optional
one-to-one ("a loan may incur a fine") could only be drawn as exactly one at both ends.

The SVG now draws each of draw.io's six ER markers as draw.io does, from one table of
(maximum, minimum) marks: `ERmandOne` two bars, `ERone` one bar, `ERzeroToOne` ring
and bar, `ERmany` the crow's foot alone, `ERoneToMany` bar and crow's foot,
`ERzeroToMany` ring and crow's foot; the maximum sits at the table, the minimum
further out along the line, and nothing ER-like falls back to the arrowhead. The
theme gives every "exactly one" end `ERmandOne`, so both backends show `||`:
`zero_to_many` is `||` at the parent (`from`) and `o<` at the child, `one_to_many`
keeps its bare crow's foot at the child and gets `||` at the parent, `one_to_one` is
`||` at both ends, `many_to_many` is unchanged. A new style `one_to_zero_or_one`
(aliases `1:0..1`, `0..1`) draws `||` at the parent and `o|` at the child.

Measured over the 54 harness drawings: no fixture differs in any metric (markers
only; no box or line moves). Five drawings change, all in their markers: learning
platform's three `zero_to_many` arrows (lessons to quizzes, enrolments to reviews and
to certificates) now read `||` at the parent and `o<` at the child in both backends;
in ecommerce, hospital, library and learning platform the .drawio files show `||`
where they showed `|` at every one-end, and the SVGs only rename those markers
(`marker-er-mand-one`); the architecture doc's one `one_to_many` arrow likewise.
Test: `test_an_er_end_states_its_minimum_and_maximum` (cli).

## 101. A draw.io file names every cell once (2026-12-24)

mxGraph keys a file's cells by id: when two cells share one, draw.io keeps one of them
and the other arrow, or its step badge, is lost or attached to the wrong cell. The
draw.io writer named each arrow `e_<from>_<to>` from the graph's endpoints, which for an
arrow reversed by cycle breaking are the swapped pair, so a two-way pair (a state
machine's A to B and B to A) came out as one id twice, and so did two parallel arrows,
with every cell named after them (`step_<id>`, `<id>_end`, `<id>_leader`,
`<id>_trunk<n>`). Five bundled files carried such twins: tcp (`e_closed_syn_sent`),
incident triage (`e_ack_escalate`), loan approval (`e_offer_accepted` and its badge),
the dense social graph (three pairs) and ad tech (`e_ssp_openrtb_gw` and its badge).

An arrow's id is now built as the author wrote it, `e_<from>_<to>` (the same pair its
cell's `source` and `target` already name), and when an earlier arrow holds that id it
takes `_2`, `_3`, ... in edge order; every cell derived from the arrow follows its
final id. A two-way pair is then `e_a_b` and `e_b_a`, two parallel arrows `e_a_b` and
`e_a_b_2`. Node, group, legend, title and sequence-message ids (`msg_<n>`) were checked
over the bundled files and have no twins.

Measured over the bundled drawings: no SVG changes and no geometry, style or label
changes in any .drawio. Twenty .drawio files change in id values only: the five above,
and fifteen whose reversed arrows (class diagrams' inheritance, a state machine's
backward transitions) now read in the author's direction (booking's
`e_aggregate_booking` is `e_booking_aggregate`, matching `from: booking, to:
aggregate`). Tests: `test_a_drawio_file_names_every_cell_once`,
`test_every_bundled_drawio_names_every_cell_once` (cli).

## 102. A class card files and holds every row it lists (2026-12-24)

UML writes an attribute as `name: Type [= default]` and an operation as
`name(params)[: Return]`, and on a class card the compartment says which is which.
rdg filed every `fields` entry holding a `(` as an operation, so `- cb: Fn(i32)`,
`+ origin: Point = (0, 0)` or `items: List<Map(K,V)>` were drawn below the divider as
one left-aligned line, read as methods; on a table, `status: VARCHAR(32)` lost its
type column. And the renderers drew a field card for any node with `fields`, while the
size estimator reserved rows only for table and class types, so a natural
`type: enum` (or a service with fields) drew its second row past the bottom of its box.

An entry is now an operation only when a `(` comes before its first `:`; otherwise it
is an attribute split at that colon (an entry with no colon is a name alone, which is
how an enumeration's literals read). One predicate, `is_field_card`, says whether a
node is drawn as a field card: it has fields and is not a mark with a caption under it
(a flowchart marker, a logo node, a tile), which has no box for rows. The size
estimator, the port rows (section 76) and both renderers ask it, so a card of any type
is sized for exactly the rows it draws. `enum` and `enumeration` join the UML
classifier types: they are known types (`--check` no longer warns), their card shows
an «enumeration» line above the title the way `interface` and `abstract_class` show
theirs, and operations after their literals get the compartment divider. An attribute
listed after an operation still sits below the divider: rows keep the author's order.

Measured over the 54 harness drawings: no fixture differs in any metric. One bundled
drawing changes: the architecture doc's `orders` table draws `status` and
`VARCHAR(32)` in its name and type columns like its other rows (same box, no line
moves). Its .drawio also stops drawing a table over the logos of the two logo nodes
that list fields (the Redis cache and the lakehouse): it shows their caption, as the
SVG already did; that logo nodes do not draw `fields` is a gap of its own. Tests:
`test_an_operation_has_its_parameter_list_before_any_colon` (rdg-layout),
`test_a_card_holds_every_row_it_lists` (cli).

## 103. A stray node keeps the diagram layered (2026-12-24)

The automatic layout sent every graph of more than one connected component without
groups to the fCoSE spring embedder, on the premise that the layered layout had no
handling for disconnected structure. One stray node was enough: an unconnected
`Priority` enum in a UML class diagram turned the whole hierarchy over (superclasses
under their subclasses, inheritance arrows entering from the side, the shared
generalization tree lost), a flowchart of two separate flows drew arrows pointing up
and crossing, and an architecture diagram with one unconnected tile lost its flow
direction. Forcing the layered engine (`--layout sugiyama`) on the same inputs showed
the premise was out of date: it ranks each component in its own layers, side by side,
flowing down, and an isolated node simply takes a slot in the first rank.

Disconnection alone no longer leaves the layered layout: a graph of several components
stays on `Sugiyama`, as the grouped case already did. The massive and dense rules are
unchanged, and `--layout fcose` still asks for the embedder. The dispatch report names
the components ("3 disconnected components — each ranked in its own layers, side by
side").

The shapes the embedder was meant for were checked before settling. Four separate
chains, two class hierarchies and an ER schema with an unconnected lookup table all
came out layered and plainly better than under fCoSE (every arrow down, each hierarchy
whole). One shape came out worse: twelve nodes with no arrows beside a three-step
chain put all twelve in the first rank, a single row 1,658 px wide (top to bottom) or
a column 1,253 px tall (left to right), where fCoSE packed them in a grid. A node with
no arrows has no rank to show, so the strays now keep their slot in the first rank only
while it stays no wider than the widest rank of the rest or a compact block of all the
nodes (about √(1.3 n), the width the dense rule already uses); past that they fill a
block of their own after the last rank, in rows as even as that width allows, in the
order they were written. The same input is now 532 × 791 px top to bottom and
838 × 457 px left to right, the chain flowing down (or across) above (or beside) a 4 × 3
block. A lone stray beside a hierarchy (the `Priority` enum) keeps its slot. A graph
with no arrows at all, which also went to fCoSE, becomes that block.

Measured over the 54 harness drawings: no fixture differs in any metric, and no bundled
drawing changes (none of them was disconnected without groups). Separate components
are still placed in reverse declaration order (the last-declared piece leftmost),
because the topological order lists unconnected sources last first; reordering it would
move ties in connected drawings too, so it is left for its own round. Tests:
`test_dispatch_disconnected_graph_stays_layered` (rdg-dispatch),
`strays_fill_a_block_after_the_flow_once_they_would_string_the_first_rank_out`
(rdg-layout), `test_a_stray_node_keeps_the_hierarchy_layered` and
`test_layout_auto_on_disconnected_graph_stays_layered` (cli).

## 104. A state transition keeps its trigger (2026-12-24)

Three or more arrows of one node with the same text were said once, on the middle
arrow of the fan, whatever their lines did (section 28). In a UML state machine an
unlabelled transition is a completion transition: it fires by itself when the state's
activity ends. So three `fault` transitions into `Error` from Idle, Active and
Stopped, drawn as three separate arrows, printed one "fault", and the other two read
as "Active and Stopped fall into Error on their own".

In a state diagram a fan member's label is now folded only when its line runs along
the kept arrow's line from the shared node for the label's length plus the bend and
end clearances, the test two arrows already pass to share a label (section 83); the
kept label then stands on the stretch every folded member shares. Members drawn apart
keep their own label and go through the normal placement. An arrow written with
several nodes at one end (`from: [a, b, c]`) still says its label once: the author
wrote one transition with one trigger. Other diagram types keep the fan fold: in an
architecture drawing a fan of three or more identical labels leaving a component
reads as one statement about that component, and a bare arrow means no more than an
unnamed flow.

Measured over the 54 harness drawings: no fixture differs in any metric, and no
bundled drawing changes (the three state fixtures have no label repeated three times).
On the probe each `fault` stands beside its own arrow. Test:
`test_a_state_transition_keeps_its_trigger` (cli).

## 105. A badge states only what the author declared (2026-12-24)

A node's language badge and its `[…]` caption, and a group's title logo, read as the
author's statement of a technology choice: in C4 every element names its technology,
and the reader takes that name as decided, not guessed. rdg guessed. It searched a
node's label and its `metadata` tooltip, as well as `technology`, for language and
framework words, and a group's title for the same words plus any "cargo" or "crates/".
Ordinary words came out as facts: the fintech drawing's SWIFT (the bank network) carried
the Swift-language badge and a "[Swift]" caption, and its "External rails" group the
Ruby on Rails logo; on a probe "Spring cleanup jobs" gave a group the Java logo,
"Phoenix sweeper" an Elixir badge, "Gin reconciler" a "[Go]" caption, and a tooltip
"ported from Python last year" a "[Python]" caption on a service that set no language.

Visible technology now comes only from the fields an author states it in. A node's badge
comes from `icon`, `language`, `db_type`, `provider`, or a language or framework named
in `technology` (`technology: FastAPI` still shows the Python logo); its caption is its
`technology`, else the name of its `language`. The label and `metadata` are never read
for a language. A group's logo comes from its own `icon` or `language`, or from every
member stating the same language, never from its title; the "cargo" / "crates/" rule is
gone (a logistics diagram's "Cargo tracking" group was one word from a Rust logo).

Database engines are a separate question and keep one label rule. A node typed as a
store (database, db, storage, queue, broker, bus, cache) still takes its engine from its
label when no field names one: a database named "Orders Postgres" is the author stating
the engine in the name, and a store has no other engine to be mistaken for. Any other
node's label no longer picks an engine logo: an "Elastic load balancer" proxy drew the
Elasticsearch logo and a "Kafka consumer" service the Kafka one. Tables, entities and
records keep the plain table glyph.

Measured before the change, over every node and group of the 51 bundled examples and
three docs drawings: nine items drew a badge, caption or logo that came from a guess.
Two were false facts, now removed: fintech's SWIFT badge and "[Swift]" caption, and the
Rails logo on "External rails". Seven were lld's `crates/…` groups, true (rdg is Rust):
five keep their logo because every member states `language: rust`; the two render
groups hold an `output.*` file node with no language, so they lose the title logo and
their backend nodes, which state Rust, show it themselves instead. No fixture took a
language from `metadata`, and none took an engine from a label (every store sets
`db_type`). `--check` did not rely on the guess and is unchanged.

Of the harness drawings two differ. lld moves only by the two badges (width 1047 to
1029). Fintech is laid out again: the "External rails" title lost its 15 px icon, the
review's "no side columns" variant then scored under the side-column layout (8509
against 8695) and won, putting the data stores in a row under the domains instead of a
column beside them; crossings 13 to 20, total length 20,371 to 17,536 px, the canvas
2115 × 1730 to 2072 × 1638. By the review's own score the finished drawing is worse
(8328 against 7759): variants are compared before the finishing passes, which favoured
the side-column layout by more than they did the other. That choice is left for its own
round. Tests: `test_technology_comes_only_from_fields_that_state_it` and
`test_a_label_names_a_store_engine_only_on_a_store` (rdg-schema),
`a_label_names_an_engine_only_on_a_store` (rdg-icons),
`test_a_badge_states_only_what_the_author_declared` (cli).

## 106. An unlabelled marker prints no caption (2026-12-24)

A start dot, an end dot or a choice diamond with no label is a handle for arrows, not a
named state: in UML the initial pseudostate, the final state and a choice carry no name
unless the author gives one. rdg dropped the caption only for the types `start`, `end`
and `choice`, written in lower case, while the drawing took eleven names as markers
(`start`, `start_state`, `initial`, `initial_state`; `end`, `end_state`, `final`,
`final_state`; `choice`, `branch`) in any case. So a node typed `initial`, `final_state`
or `Branch` with no label was drawn as a dot or a diamond with its id printed under it,
and "s0", "done" or "j" read as states of those names.

One function now holds the aliases, `marker_shape` in rdg-graph (rdg-layout re-exports
it under the same name, so its callers are unchanged), and it decides both questions: a
node it names is drawn as a marker, and the same node with no label and no `text` has no
caption. The names that count as markers are the same as before. The schema's guess of
a flowchart for an unspecified diagram type keeps its own list, which also takes
`decision`, `condition` and `state`.

No bundled drawing changes (every unlabelled marker in them is typed `start`, `end` or
`choice`), and none of the 54 harness drawings differs in any metric. On the probe the
initial dot, the final dot and the branch diamond stand without captions and the
layout closes up the room their captions took. Test:
`test_an_unlabelled_marker_prints_no_caption` (cli).

## 107. A relationship meets the rows its keys name (2026-12-24)

In an ER diagram an arrow that ends on a table's left or right face reads as naming the
row it meets: the parent's key at one end, the child's foreign key at the other. rdg
chose that row by geometry: the router took any pin on the face and the lineup snapped
each side port to the nearest free row middle (section 76), so 16 of the 22 side-face
ends in the four bundled ER drawings met the wrong row. Hospital's `wards` entered
`admissions` at `patient_id`, `admissions` sent four arrows out of its `ward_id` and
`attending_id` rows, library's `members` entered `loans` at `copy_id`, and e-commerce's
`orders` left for `order_items` from `user_id`.

Each end of a relationship (an edge styled `one_to_many`, `many_to_many`, `one_to_one`,
`zero_to_many` or `one_to_zero_or_one`) on a table with `fields` is now bound to a row
(`bound_row` in rdg-render-core's lineup):

- the parent end (the edge's `from`) to its primary key: the first field marked `PK`
  (a word of its own, as in `id UUID PK` or `id: UUID [PK]`) or `PRIMARY KEY`, else a
  field named `id`;
- the child end to the foreign key named for the parent: the first field named
  `<stem>_id` where the stem is the parent's id or label (spaces and dashes as `_`),
  as written or singular (`-ies` to `-y`, `-es`, `-s`), or the last `_` part of one
  (`membership_tiers` names `tier_id`). The schema has no explicit binding, so the
  name decides;
- an end no row resolves (a key named for its role: `attending_id`, `recorded_by`,
  `parent_id`) goes to the title band, which names the table, never to an attribute
  row that would name the wrong column. The face's middle was the other choice; on
  a table it falls on an arbitrary row.

A bound end on a side face stands at its row's middle, within a quarter row
(`on_bound_place`). The ortho search takes only pins there (the row's middle is one of
the grid's lines), its simplify and jog passes keep a port there, and the lineup moves
a shared face's ports there instead of to the nearest free rows; ends that name one
row fan across it half a pitch apart. The parent's key may also use the title band, so
a second arrow from the key leaves a pitch above the first instead of crowding it. A
bound end may still take the top or bottom face, where no row is named; how far to
prefer the sides is left to the router's costs. The review counts an end off its place
(`off_rows`) and the lineup refuses a move that adds one. The router choice does not
charge for them: charged at two crossings each, they put every left-to-right row right
but let the ortho router beat the channel router, which ignores the rows, with drawings
twice as bent and visibly tangled (hospital LR: 5 crossings and 33 bends against 2 and
12), so the judge still picks the plainer drawing and a few left-to-right ends stay
off their rows.

The four bundled ER drawings change, and no other of the 54 harness drawings. All 14
side-face ends a key names now meet their rows, and the one no key names
(staff→admissions, `attending_id`) meets the title band. E-commerce's `orders` leaves
from its bottom into `order_items`'s `order_id` row; hospital is 55 px narrower, with one more crossing (departments→wards
no longer loops over insurers but hops the insurers line) and one close pair under
`admissions`; learning platform takes five more bends, as `enrolments` sends four
arrows down from its bottom instead of from three wrong rows on its sides; library's
`books`→`reservations` enters at `book_id` and `members`→`loans` at `member_id`. Over
left-to-right variants of hospital and library, where the channel router still wins,
ends off their rows drop from 30 to 15 with the drawings as plain as before. Test:
`test_a_relationship_meets_the_rows_its_keys_name` (cli).

## 108. A layout bet is settled on the finished drawings (2026-12-24)

The review tries up to six variants of the layout bets (side columns, pass-through
lanes, both off, the fold, sub-flow tiers, outside siblings) and picked one by its
badness on the freshly routed layout, before the passes that settle and finish it
(regrid, retries, compaction, polish). Those passes change a variant's badness by 0.66
to 1.005 of its raw value (median 0.92), and not by the same amount for every variant,
so a close bet could go to a drawing the later passes made worse. Fintech showed it
after section 105 removed a 15 px logo from "External rails": the variant without side
columns scored 8509 raw against the side-column layout's 8695 and won, then finished at
8282 against 7692; the shipped drawing had 20 crossings for 13, a border hug, and its
data arrows ran through the Accounts group.

The best variant by raw badness is now settled, compacted and finished (without the
lineup, which runs on the winner alone, as in the titles bet of section 65) and judged
by its finished badness, and so is the second best when its raw badness is within 10 %
of the best's. Measured by finishing every variant of every bet over the 54 harness
drawings (80 bets, 47 with two or more variants): the finished winner was the raw best
in 31 and the raw second in 13; the second finished better than the first in 12 of the
26 bets where it stood within 10 % of it and in 2 of the 21 beyond (at 10.5 % and
29.8 %). Finishing changes two variants' badness by 7 % of each other at the median and
13 % at the third quartile, so a 10 % gap is about what it can close. The 15 % rule gave
the same 54 drawings for 4 % more time; finishing the second always added architecture
(two fewer bends, three off-centre faces) for 17 % more.

Finishing more drawings let the judge pick two that broke budgets the bundled drawings
are held to and badness did not price, so both are now in the plan score:

- an arrow under 20 px (2.5 units, `min_arrow`) makes a plan cramped (1000), the floor
  `test_bundled_diagrams_keep_arrows_and_ports_readable` holds every drawing to; the
  cutoff was 0.6 of the stub clearance, 14.4 px, and lakehouse's "plain tiers" variant
  finished with an 18 px arrow and won by 393;
- an arrow end on a state pill's rounded end more than 20° off square
  (`slanted_ends`, the same 20° as section 80's `SQUARE_DEG`, read by
  `lineup::off_square`) costs what a crossing does (100), a glancing touch the reader
  cannot tell meets the state; document approval's folded variant finished 37 under the
  unfolded one with an end 27° off square on Technical review.

Alone, the two terms change none of the 54 drawings (they only bite on the variants
finishing now reaches). With the finishing rule, six drawings differ; totals crossings
202 to 195, border hugs 10 to 7, bends 941 to 944, near-bend crossings 9 to 8, length
+0.2 %. Fintech is back to its side-column picture (crossings 20 to 13, the data stores
in a column beside the domains, 2115 × 1730); observability lays the pipeline out left
to right with consumption at the end (crossings 5 to 3, length 9250 to 7964 px); swiggy
folds its eight-step strip into two columns (aspect 0.37 to 0.91, one arrow climbs the
gutter to the second column); marketplace takes wide titles and a smaller page (1848 ×
2346 to 1633 × 2268, title room 480 to 166 px) for two more crossings and four more
bends; ml training straightens "register" and "predictions" while "online features"
goes over the top (bends 17 to 15); data mesh moves Finance under the platform (one
bend and one close pair more, one hug less).

Cost: the harness over the 54 drawings took 25.2 and 25.9 s of CPU at HEAD against
33.5 and 31.6 s with the rule, run alternately under the same load (1.27×; real 28.1
and 29.2 s against 38.2 and 34.6 s). Finishing the two best always cost 1.51×.
Test: `test_a_layout_bet_is_settled_on_the_finished_drawing` (cli, fintech's crossings
at most 13; 20 before).

## 109. A long chain folds as the YAML says (2026-12-24)

A top-to-bottom layout more than 2.2 times as tall as it is wide, with at least four
tiers, folds into two or three columns at the cut the fewest arrows cross (`fold.rs`,
and the same rule inside a container in `compound.rs`). Whether the fold ships has been
a layout bet: the review lays the diagram out folded and straight and keeps the drawing
that judges better. Since section 108 judges the finished drawings, swiggy's order flow
folds (folded 648 against straight 680; on the raw drawings straight had won, 681
against 688), and step 5 climbs the gutter to the top of the second column. Whether a
reader wants a two-column page or one straight column depends on where the drawing goes,
which the judge cannot know, so the author can now say:

- `fold: auto`, the default: the bet as before, judged on the finished drawings;
- `fold: straight`: the layout never folds, and the review tries no folded variant;
- `fold: fold`: a strip folds whenever the rule above finds one, and the review tries no
  straight variant.

A left-to-right flow never folds, whatever the setting (a folded ribbon drags its
arrows back across the page). `LayoutConfig::fold` carries the schema's own `Fold`
enum; `RDG_FOLD=on|off` still overrides the YAML for a measurement run. With no bundled
YAML naming the field, all 54 drawings are byte-identical. Swiggy with `fold: straight`
is byte-identical to its drawing before section 108 (one column, 459 × 1240), and with
`fold: fold` to today's.
Test: `a_long_chain_folds_as_the_yaml_says` (render-core: a twelve-step chain stays one
column under `straight` and folds under `fold`; under `auto` the review folds it, so
the test fails when the setting is ignored).

## 110. A self-loop is drawn outside its node (2026-12-24)

An edge from a node to itself (`from: busy, to: busy`) went to the heuristic planner,
the fallback for what the ortho search and the channel router leave out. It chose the
faces as for any pair (`choose_edge_sides`: the two centres coincide, so bottom to top)
and routed between them with the edge's own ends taken out of the obstacles
(`route_edge`), so the line ran straight through its own box. A state Busy at
x 138..258, y 232..282 had its "retry" loop leave the bottom face, run up at x = 242
inside the box and come back down into the top; the box's fill hid the middle, so the
reader saw two brackets, one with the arrowhead and one with the label under the box.
Learning platform's `categories.parent` left the table's bottom at x = 70, hopped the
`categories`→`course_categories` arrow, ran up at x = 136 through all three rows and
came back down into the title.

A self-loop is now a small loop outside its node, at one of its corners
(`routing::loop_self_edges`):

- it leaves the left or right face a stub (`stub_clearance`) from the corner, goes a
  stub out, round, and enters the top or bottom face a stub from the corner, coming in
  a stub straight; each end stays on its face's straight part (a pill's side at its
  middle, a captioned node's ends on its mark, a table's side end on the row or title
  band its key names, section 107), on whole pixels;
- of the four corners (the top two only under a caption, which the bottom face carries)
  it takes the one that meets no other node or group title and costs least: the plan
  score of the whole drawing with the loop there (crossings, group borders crossed or
  hugged), plus a bend's price for each other arrow's end on its two faces; a node's
  second loop takes another corner;
- the planners leave self-loops out, so they take no port on any face; the loops are
  placed last in `plan_all_edge_routes`, and again on the finished drawing after the
  pixel snap, so no pass after routing (compaction, lineup, polish) moves one back. The
  draw.io output reads the same plan: an exit on the side face, three points, an entry
  on the top or bottom face.

Its label is placed like any other (section 8's search) and lands beside the loop.
Section 31 had noted a self-loop as a small hook under an icon and left it.
Only learning platform changes of the 54 harness drawings (the only bundled YAML with a
self-loop): the loop leaves `categories`'s right face at the title band, goes up past
the table's top-right corner and enters its title from above, "parent" beside it; the
crossing goes (1 to 0), one bend and one zigzag less, 154 px less arrow, and the page
19 px shorter (1234 to 1215), the label no longer standing above the loop. Same CPU
time over the harness (36.7 s against 36.6 s at HEAD, run back to back).
Test: `a_self_loop_is_drawn_outside_its_node_at_a_corner_of_its_own` (render-core: a
state with two loops; each end on the face its plan names, no leg inside the box, the
two loops on different corners; it fails on the old planner, whose leg runs through
the box).

## 111. A decision corner carries one arrow (2026-12-24)

A diamond's faces are its four corners (`port_range` gives each one point), and a
flowchart reads them as ports: the arrow comes in at the entry vertex and each branch
leaves by a corner of its own, labelled beside it (ISO 5807). The channel router chose
each end's face alone (`side_faces`): a lane beyond the box's side turns the end onto
that side, with no margin on a diamond. In loan approval, arrow 9 from "Senior credit
review" ran down beside the "Approved?" diamond and came in at its left corner
(x 211, y 972), and the red "no" branch to "Reject (credit)" left the same corner, so
the two shared 45 px of line (x 211 to 166) and the "no" label stood above on a stub,
away from its branch. The search router already kept them apart (a taken port costs
400), but the channel router's plan won the judge, and the self-review's congested
corridor warning did not stop the drawing.

After the channel router's first phase, `channels::free_shared_corners` holds every
decision corner to one arrow end; only the entry vertex (the top, in the flow's frame)
takes several, and only arrivals:

- an arrival that took a side corner another end uses drops in on the top vertex
  instead, beside the other arrivals, when no branch leaves there;
- an end that still shares a corner (an arrival at a branch's corner, a branch at the
  top, a second branch at one corner) leaves the channel plan: branches keep a corner
  before arrivals, and of two branches the one whose target lies nearest keeps it.
  The composite plan routes the others with the search router, which keeps corners
  apart, and the judge picks as before.

The search router, the later passes and the judge are unchanged: a corner term in the
search (an end on a corner another end holds) and one in the judge (each end past the
first, as a crossing) each changed none of the 54 drawings, and the search term moved
a probe's arrival off the entry vertex, so neither was kept. Where every free corner
costs a detour (a decision with one arrival and three branches all to one side), the
search still lets two branches share a corner, as it did before.

A count of corners carrying more than one arrow end (arrivals joining at the top
excepted) over the 54 bundled drawings went from 2 to 1; the one left is lld's
`review_loop`, whose two edges name `source_port: bottom`. Two drawings change. Loan
approval: arrow 9 runs across under "Senior credit review" and joins arrow 8 at the
top vertex, and "no" leaves the left corner alone with its label beside it (one bend
and 70 px of arrow more, the page 3 px narrower). Incident triage: the channel plan had put
"Acknowledged in 5 min?"'s "yes" branch and "repage" arrival on the "no" branch's
bottom corner and lost to the search's; those two are now searched, the composite plan
wins, and "Attach to open incident" comes into "Close incident" from the side
instead of looping under it (three bends, two hooks and 296 px of arrow less, the page
25 by 24 px smaller). Crossings stay at 194 over the set. Same CPU time over the harness
(28.1 s against 28.3 s at HEAD). Test: `channels::tests::a_decision_corner_carries_one_arrow`
(rdg-render-core: a loan-like flowchart through the whole review; it fails on the old
router, whose "Score band?" sends two branches out of its left corner and whose
"Approved?" takes arrow and branch at its left).

## 112. An arrow meets a captioned node's mark, not its caption (2026-12-24)

A flowchart's or a state diagram's start and end markers (`marker_shape`, section 106:
`start`, `end`, `initial`, `final` and their aliases) are drawn as a dot or a bullseye
with the caption under it, and the box's bottom face lies under the caption. An arrow
leaving downward starts there, the way mark, caption and arrow read top to bottom. An
arrow arriving there points up into the words, as if it targeted "Close incident" and
not the marker above it, and an arrow leaving there against the flow reads the same
way in reverse. Every planner offered that face: the search router (`ortho.rs`) priced
an arrival under a caption but kept it among its pins; the channel router's upward plan
(`plan_up_best`) routes an up arrow as the reversed down route, whose exit is the
target's bottom face; `choose_edge_sides`, the polish pass's face moves and the bus comb
chose faces with no caption rule; and compaction could slide a node above a marker whose
arrow left by the caption face. The bundled incident triage had "Attach to open
incident" loop under the drawing and come up into "Close incident"'s caption until
section 111.

An end may sit on a captioned marker's bottom face only when it leaves there and its
other end's middle lies below the box (`routing::caption_end_ok`); every other end
meets the mark, on its top, left or right face. A face the edge names
(`source_port`/`target_port`) is kept. The rule is a filter on the faces each planner
offers, not a repair afterwards:

- the search router drops the face from an end's pins (`pins_for`);
- the channel router keeps it out of side exits and entries (`side_faces`), refuses a
  reversed up plan that would end there or start there against the flow, and sends an
  edge left only that face to the search router (the composite plan, section 111);
- the heuristic planner (`choose_edge_sides`), the polish pass's face moves and the bus
  comb skip it the same way;
- compaction holds the target of an arrow leaving a marker's caption face below the
  marker's box (a constraint in its pass, top-to-bottom frames).

In a left-to-right flow the rule is the same: the bottom face is never an arrival.

With the bottom face gone, a marker's entry face (the top, or the left across a
left-to-right flow) has to take every arrival, as a decision's entry vertex does
(section 111). The search router kept ports a pitch apart, and a marker's top is about a
pitch wide, so a second arrival there cost a taken port (400) and went round to a side
face. Arrivals now join on a marker's entry face half a pitch apart (`Constraints::join`).

Icon and logo tiles keep their price instead of the ban. All six bundled arrivals under a
caption are on architecture tiles (observability's grafana "query" into Mimir, hybrid
cloud's "egress" into the NAT gateway, fintech's `PaymentMissed` into collections-worker,
healthcare's cohort-builder into the research lake, lakehouse's Airflow into dbt, cicd's
rollback into Pull request), where the search weighs an arrival under the caption (700
for an icon, two bends for a tile) against crossings and detours. A ban there was tried:
it took those six away but cost healthcare a loop over its Analytics group and a
"features" arrow the length of the page, and 24 bends and 11 zigzags over the set, for
eight fewer crossings. A tile's caption is a label beside a large mark, and an arrow
under it still reads as meeting the tile; a marker's caption names a dot that is smaller
than the arrowhead.

A count of arrow ends under a caption over the 54 bundled drawings, from the final
plans: on markers, arrivals 0 to 0 and downward leaves 10 to 10; on tiles, 6
arrivals, 2 leaves against the flow and 217 downward leaves, as before. On the probes
(an end ranked above its last step, a left-to-right flowchart's end fed from below)
marker arrivals go 2 to 0: "Write audit trail" goes round to "Finished"'s right face,
and "cancel" joins "Ship" on "Done"'s left face. A retry loop round an end also lays out
better (the end below its last step, where before it stood at the top right). A state
end reached by a back edge and the tile probes are unchanged. One bundled drawing
changes: incident triage, whose search plan had to stop arriving under "Close incident"
and now drops "Create ticket" straight in beside "yes, SEV-3"; the drawing is HEAD's
but 6 px wider (12 px more arrow). Every other output is byte-identical. Same CPU time
over the harness, within the machine's noise.
Test: `routing::tests::an_arrow_fed_from_below_meets_an_end_marker_on_its_mark`
(rdg-render-core: an end marker ranked above its last step, through the whole review;
no arrival on a captioned node's bottom face and no leave there against the flow; it
fails on the old routers, where "Write audit trail" comes up into "Finished"'s caption).

## 113. A class association draws plain, and an end states its multiplicity (2026-12-24)

UML draws a class diagram's relations by their ends: an association is a plain line,
or a line with an open head when it is navigable one way; inheritance and realization
end in a hollow triangle, composition and aggregation in a diamond at the whole, a
dependency in an open head on a dashed line. rdg had every one but the association, so
an edge with no style in a class diagram got the flow's filled arrowhead, which is not
UML; and multiplicities and role names could only go in the one label at the middle of
the edge, so "1" and "0..*" could not stand at their ends.

Two styles fill the gap (`resolved_style`, the theme's `edge_styles`):

- `association` (`assoc`): a solid line with no marker at either end;
- `directed_association` (`navigable`): a solid line with an open head at the `to` end.

In a class diagram an edge with no `edge_style` is a `directed_association`
(`build_graph`): a class pointing at another reads as one knowing the other. None of the
six bundled class diagrams has an unstyled edge, so none of them changes.

Two edge fields, `from_label` and `to_label` (aliases `source_label`/`target_label`,
`tail_label`/`head_label`, `from_multiplicity`/`to_multiplicity`), put small text at
an end of any edge in any diagram: a multiplicity, a role name, or both
(`"0..* orders"`). Each is placed by the label search (section 8) as one more label,
after the step badges and before the mid labels, with candidates anchored near its end
instead of along the clear stretches:

- along the line from 2 px to six units from the node, never past the arrow's middle,
  where it would read as the other end's, at the gaps a label keeps (half a unit, one,
  one and a half), on either side of the line;
- every arrow's end markers are obstacles, its own and its neighbours' on the same
  face: a rect from the node face as long as the marker reaches (a head, two heads
  for a diamond, 2.8 for a crow's foot with its ring, resolved from the theme before
  layout into `EdgeData::end_marks`) and 0.75 units to either side;
- each spot pays what a label pays (boxes, titles, other lines, captions, other labels,
  standing level with another arrow's leg, standing nearer a foreign line than its own)
  plus half a point per px from its node, so of two clear spots the nearer wins;
- the text is always beside its line, never on it: a plate on the stroke cuts it into
  dashes, and a plain association would read as a dependency. Where the ends on one
  face stand too close for text between them, the least-cost spot beside the line
  wins, however crowded;
- a set's shared end (a fan's trunk) carries no end label: a member starting or ending
  on the trunk has none there.

The placed spots go into `EdgeAnnotations::end_labels`, keyed by edge and end, and
`EdgeAnnotations::all_labels` hands them with the mid labels to everyone who treats
labels as obstacles: the lineup's label room, the canvas bounds, compaction's label
items, the floating-label metric and the refinement sweep, which now finds an edge's own
box by its rect (it had taken the edge's first placed label, by then an end label, and
let the mid label collide with its own old box). Texts of one arrow (its name, its
ends') no longer keep the label air from each other (`near_label`), so "1" beside the
"lives at" label of its own short edge does not push either off the line; mid labels of
different arrows keep it as before.

The SVG draws an end label like any edge label, on its plate. draw.io gets the edge's
own label cells, as draw.io writes them: `<id>_from` and `<id>_to`, `connectable="0"`,
parented to the stroke that carries that end, with relative geometry `x="-1"` (the
source end) or `x="1"` (the target end) and an `offset` from the end point to the
label's centre, so they move with the edge when it is edited.

Measured over the 54 bundled drawings: every metric and every output unchanged (no
bundled diagram has an end label or an unstyled class edge). The probes (two
associations with both ends labelled and a role, a composition with its diamond, a
navigable association, three relations on one class face, an `lr` flow with labels and
end labels) place every end text beside its own end, clear of the boxes and markers,
but one: three relations leaving one class face 20 px apart, with texts 20 to 30 px
wide, left no clear spot beside the middle line short of its middle, so its "0..*"
took the least-cost spot, on the neighbour's leg near its corner. The label search
cannot move ports; since section 117 the ports of ends with text stand far enough apart.
Same CPU time over the harness.
Tests: `tests::an_association_resolves_and_its_ends_carry_labels` (rdg-schema: the
styles and the fields with their aliases), and in rdg-cli
`test_an_association_draws_plain_and_its_ends_state_their_multiplicities` (no marker on
an association; "1" and "0..*" near their own ends, clear of both class boxes; the two
draw.io label cells at x=-1 and x=1) and `test_an_unstyled_class_edge_gets_an_open_head`.

## 114. A state machine forks, joins and remembers (2026-12-24)

UML 2 state machines use more pseudo-states than the initial and final states and the
choice rdg drew (`marker_shape`, section 106): a fork splits one transition into
concurrent regions and a join merges them, both drawn as a synchronisation bar, a short
thick bar across the flow; a junction is a small filled dot; a shallow history is a
ring with H in it, a deep history one with H*; a terminate is a cross. rdg had none of
them, so `type: fork` or `type: history` fell through to a plain card with its id in it.

`marker_shape` now resolves them (any case):

- `fork`, `join`, `sync`, `synchronization`, `bar` → `bar`. Fork and join share the
  shape; they differ only in meaning (one arrow in and several out, or the reverse);
- `junction` → `junction`;
- `history`, `shallow_history`, `history_shallow`, `h` → `history`;
- `deep_history`, `history_deep`, `h*` → `deep_history` (YAML reads `h*` and `H*` as
  plain strings; only a leading `*` would be an alias);
- `terminate` → `terminate`.

Junction, history and terminate are captioned markers like `start` and `end`, so the
rules for markers hold for them unchanged: no caption when unlabelled (section 106),
arrivals on the mark and never under the caption (section 112), a self-loop at the
mark's top corners (section 110). Their marks: the junction's dot is two units (smaller
than the initial state's three and a half), the history ring three and a half (wide
enough for H*), the cross three. All take the theme's ink, as start and end do; the
history ring is filled with the canvas colour so the letter reads on a grid.

The bar is not a captioned mark: its box is the bar. Across the flow it is as long as
the ports of its busier side need at the minimum port pitch, with at least three
(`bar_size`: `(n + 1) × pitch / 0.7`, the rule `grow_for_degree` sizes a face by; that
is the length it is placed with, and once placed it stretches across the nodes it
meets, section 115), and along it three quarters of a unit (6 px) thick; it stands horizontal in a top-to-bottom
flow and vertical in `direction: lr`. Its outline is a rectangle, so the routers spread
ports along its faces as on any box. What a box does not have is the face rule: an
arrow meets a bar only on the long face toward its other end (since section 115: the
downstream face for an arrow leaving the bar, the upstream one for an arrow arriving) (`routing::caption_end_ok`,
through `bar_face`), never on its short ends and never on the far face. The filter sits
where section 112's caption rule sits, so the search router's pins, the channel
router's faces, the polish pass's face moves and the bus comb all apply it; the
heuristic planner (`choose_edge_sides`, the routers' fallback and `RDG_LEGACY_ROUTER`)
moves a bar end it put elsewhere onto that face. A face the edge names is kept.

The far-face part of the rule was found on a test render: with only the short ends
ruled out, one branch of a three-way fork left the bar's top face, went up and over the
drawing and came down into its target.

A bar printed no caption: a label on a fork or join was dropped at build time
(`build_graph`) and `--check` warned about it; since section 116 the label prints
beside the bar's end. The SVG draws
the bar as a filled rect with fully rounded ends; draw.io as a vertex with
`rounded=1;arcSize=50;fillColor=<ink>;strokeColor=none;` and an empty value, the cell
the edges connect to. The other marks are child cells as for start and end: a junction
an `ellipse`, a history an `ellipse` with no fill whose value is `H` or `H*`, a
terminate draw.io's own `shape=umlDestroy`.

Measured over the 54 bundled drawings: every metric and every output unchanged (none
uses the new types). Probes: an order lifecycle where Paid forks to Packing and
Invoicing, which join before Shipped; the same in `direction: lr`, where both bars
stand vertical; a four-way fork and join; a player whose "Active" group is re-entered
through H and H*, with a terminate; a junction merging two transitions. Every branch
leaves the bar's bottom face straight down from its own point and every arrival meets
its top face, spread along it; the main path stays straight through both bars and the
other branches step sideways off them (section on fan-outs: no bend is added to centre
a child; section 115 stretches the bar over the branches, so they drop straight). The same probes through each router alone (`RDG_ROUTER=channels|ortho|composite`,
`RDG_LEGACY_ROUTER=1`) keep every end on a long face. Same CPU time over the harness.
Tests: `tests::uml_pseudo_states_resolve_to_their_markers` (rdg-graph: every alias, and
a labelled fork drops its caption while a labelled history keeps it; since section 116
both keep theirs),
`tests::a_fork_is_a_bar_whose_branches_leave_its_long_face_square_and_spread`
(rdg-render-svg: one bar and no card text; three branches from three points on its
bottom face, each leaving straight down; nothing on its ends; the history shows H),
`tests::a_fork_is_a_filled_bar_cell_and_a_history_a_ring_with_its_letter`
(rdg-render-drawio: the cells parse; the bar's style and empty value; H and H*), and in
rdg-cli `validate::tests::uml_pseudo_states_are_known_and_a_labelled_bar_warns` (since
section 116 `uml_pseudo_states_are_known`, with no warning).

## 115. A fork's bar spans its branches (2026-12-24)

Section 114 sized a fork or join bar before placement, from its port count alone: about
a hundred px for up to three arrows a side. The states it forks to are placed by their
own widths, so four branches spread wider than the bar, and the outer ones left its
bottom face near the middle and stepped sideways under it to reach their states: a bend
each and a long horizontal under the bar. UML draws the bar across its branches, each
dropping straight from the bar into its state.

The bar now stretches once its neighbours are placed (`stretch_bars`, rdg-layout, run on
the Sugiyama or compound placement before it is moved onto the margin):

- across the centres of the nodes on its busier side, by arrow direction (a fork's
  branches, a join's arrivals; both sides when they tie), from the outermost to the
  outermost, plus half a port pitch beyond each;
- never shorter than `bar_size`: a span that fits keeps the placed bar, slid only as far
  as needed to cover it;
- only nodes in the bar's own group (or nested in it) count, so a branch leaving the group
  does not drag the bar across its border;
- a node level with the bar (overlapping its band along the flow) keeps it a node spacing
  away, cutting only the stretch, never the placed bar.

The placement itself is unchanged: the bar's placed width still feeds the x-placement,
and the stretch happens after it, so no node moves for it. The review's later passes
(compaction, the lineup, polish) move the bar and its branches together: over the probes
and every router the bar still spans its branches on the finished drawing.

A bar has its own outline now (`Outline::Bar`): its port range is the whole long face
but the rounded ends (half its thickness from each end), where a box keeps 12% clear
of its corners. With that, each router puts an end in line with its node: the grid
search has a pin at every neighbour's centre already (its alignment pins), the channel
router asks for the neighbours' centres, and the heuristic planner (`RDG_LEGACY_ROUTER`)
sets each end on a bar face at its node's centre, clamped to the face, while those stand
a port pitch apart (else the count-based spread as before). The lineup's straight range
keeps an arrowhead off the rounded ends.

The face rule of section 114 now goes by the arrow's direction, not by where its other
end lies: an arrow leaving a bar meets its downstream face (bottom, or right in `lr`),
an arrow arriving its upstream face. Found on the probes: with the stretched bar, the
review's tighter retry folded the order lifecycle into two columns (the fold, sections 36 and 109), Paid at
the foot of the first and the fork at the head of the second, so Paid lay below the fork
and its arrow came up into the bar's bottom face beside the branches leaving it, one face
carrying a fork's way in and its ways out. By direction, that arrow must meet the top face,
the folded variant routes worse, and the straight one wins as before.

Measured over the 54 bundled drawings: every metric and every output unchanged (none
has a bar). Probes: four branches and a join (every branch and arrival now a straight
drop, the bars spanning 8 px past the outer states, where four of eight arrows bent);
the order lifecycle top to bottom and `lr` (both branches straight, where one bent each
way); branches of very different widths (a two-letter state beside a three-line one:
straight drops, the bar spanning them); a fork whose second branch also hangs off a
wide fan of another state (the bar reaches it); a bar with a state level with it (the
bar stops a node spacing short and the branch beyond it enters from the side, as it
did); a fork in a group with one branch outside it (the bar stays inside the group);
the history probe (no bar, unchanged). draw.io's bar cell has the stretched geometry.
Through each router alone (`RDG_ROUTER=ortho|channels`, `RDG_LEGACY_ROUTER=1`) the
four-branch probe bent six arrows of twelve on HEAD with every router; now the grid
search bends none, the channel router two (one branch and its arrival, whose state
compaction moved after the route was laid) and the heuristic planner two (every branch
and arrival straight, but compaction slid the bars and branches off the main path, so the
arrows in to the fork and out of the join step sideways). Same CPU time over the harness.
Test: `routing::tests::a_forks_bar_spans_its_branches_and_each_drops_straight_into_its_state`
(rdg-render-core, through the review: every branch and arrival of a four-way fork and
join is one straight segment at its state's middle, and each bar spans its outermost
states' middles; on HEAD the outer branch to "Log audit" bent twice).

## 116. A labelled fork or join keeps its name (2026-12-24)

UML lets a fork or join carry a name, and a join a join specification
(`{joinSpec = A and B}`); authors label bars too ("split order", "all done"). Section
114 dropped the label at build time and `--check` warned about it, so the author's words
were lost. The label now prints beside the bar, out of the flow: a bar's thickness
(6 px) past its end, in a top-to-bottom flow past the right end and vertically centred on
the bar, in `direction: lr` past the bottom end and centred across the bar. The build no
longer drops it and `--check` no longer warns.

The label is part of the node's box, as a marker's caption is (section 106), not a label
placed by the label search (section 8): the layout then keeps room for it, the routers
treat it as part of an obstacle, and the label search keeps edge labels off it, with no
new kind of placed label. `bar_size` grows the box along the bar by the gap and the
label (its caption lines in the caption font, `bar_label_size`); in `lr` the box is also
as wide as the label, the bar centred across it. `bar_parts` (rdg-layout) is the one
place that splits a box back into the drawn bar and the label's box, and everything
that needs the bar asks it: `stretch_bars` stretches the bar alone and carries the room
past its far end (and a node level with the bar keeps the label, not only the bar, a node
spacing away); `Outline::Bar` carries the thickness and the label size, so its port
range is the bar's straight face only, `attach_point` takes an end from the box's face
to the bar's (in `lr` the box's long faces stand off the bar by half the label's width,
as a captioned mark's sides stand off its caption box), the lineup's straight range
keeps off the bar's rounded ends, and the face rule (`bar_face`) reads the bar's own
orientation. The box keeps the bar's thickness across the flow in a top-to-bottom flow,
so a two-line label stands a few px above and below the bar's band without moving its
faces.

The SVG draws the bar and then the label's lines with the caption's text
(`node_text`), centred in the label's box. draw.io keeps the bar cell an empty filled
vertex, now with the bar's geometry rather than the box's, its edges' exit and entry
points taken against that cell, and writes the label as a text cell `<id>_label`
(`text;html=1;strokeColor=none;fillColor=none;align=center;verticalAlign=middle;…`, the
caption's font and colour) in the label's box, in the bar's parent.

Measured over the 54 bundled drawings: every metric and every output unchanged (none has
a bar); same CPU time over the harness (37.2 s user against 36.8 s on HEAD). Every
unlabelled probe of section 115 renders byte-identically in SVG and draw.io. Probes,
each with "split order into parallel work" on the fork and "all done" on the join: the
four-way fork and join, the order lifecycle top to bottom and `lr`, the bar with a
neighbour, uneven branch widths, a branch pulled aside, one branch far off, a fork in a
group, and `{joinSpec = A and B}` on a join: every label sits 6 px past its bar's end,
clear of every arrow and box, with each router (`RDG_ROUTER=ortho|channels`,
`RDG_LEGACY_ROUTER=1`) and the review. In the grouped probe the review picks another
route for the branch leaving the group (down the middle with one hopped crossing, where
the unlabelled drawing goes round the group's left side), since the box is wider. Tests:
`tests::a_labelled_fork_and_join_print_their_labels_beside_their_bars_clear_of_the_arrows`
(rdg-render-svg, through the review in both directions: each label's lines lie past the
bar's end, within three thicknesses of it, centred on the bar, crossing no arrow
segment; on HEAD the label is not printed) and
`tests::a_fork_is_a_filled_bar_cell_and_a_history_a_ring_with_its_letter` (rdg-render-drawio:
the bar cell stays empty and its label is a text cell; on HEAD there is no label cell);
`tests::uml_pseudo_states_resolve_to_their_markers` (rdg-graph) now has the labelled fork
keep its label, and rdg-cli's `validate::tests::uml_pseudo_states_are_known` expects no
warning.

## 117. Ends that carry text stand apart (2026-12-24)

Section 113 left one crowded case: three relations leaving one class face, their ports
a port pitch (about 20 px) apart, with end texts 20 to 30 px wide. No spot beside the
middle line was clear of its neighbours, so its "0..*" lay on the auditor's leg near
the corner and its plate cut a 28 px gap in the stroke. The label search only picks
spots once the routes are laid; the room has to come from the ports.

Two neighbouring ends on one face that both carry end text now stand at least their
room apart (`end_pitch`, rdg-layout). An end's room is `end_text_room`: its text's
plate across the line (the plate's width on a top or bottom face, where the line leaves
vertically, its height on a side face), plus the half unit a label keeps from its own
line, plus the lane every other line keeps from a label (`channel_pitch`, at least
10 px). That is the room the label search needs to put the text beside its own line
and still count it clear of the next one. The pair keeps the larger of the two rooms
and the port pitch. Ends without text, and a pair where only one end has text, keep
the port pitch as before. On a face with only two ends the rule does not apply: each
text stands on its outer side, with nothing to cross.

Every pass that spreads or moves ports keeps the wider pitch:

- the grid search's port pins (`Occupancy::ports_near`, through each `Pin`'s `room`)
  and its straightening and jog passes, which slide a port only where it keeps the room
  from the face's other ports;
- the channel router's port assignment (`assign_ports`): the cluster about the face's
  middle steps by each pair's pitch, shrunk to the face only where the face is too
  short, and a pinned port pushes its neighbours its room away;
- the heuristic planner (`RDG_LEGACY_ROUTER`): where the even spread leaves two ends
  with text closer than their room, the face's ends pack about its middle at their
  pitches, shrunk to the face's range if need be;
- the parallel spread (`spread_parallels`, `Ends::port_range`) and the polish pass,
  whose guard refuses a move that brings an end with text nearer a neighbour with text
  than both their room and where it stood.

The box grows to admit it (`grow_for_degree`): across the flow (its width top to bottom,
its height in `direction: lr`) a box holds the busier direction's ends with text at the
widest room: `(k - 1) × room / 0.7`, for k of three or more, as the degree rule sizes a
face. Here k counts every end that names its port and half of the others, since the
routers spread unnamed ends onto the side faces, as the degree rule does.

Measured over the 54 bundled drawings: every metric and every output unchanged (no
bundled diagram has an end label); same CPU time over the harness (53.9 s user against
53.3 s on HEAD over two interleaved runs). Probes,
before and after: three relations on Account's bottom face, with named and unnamed
ports; four relations with long role names ("0..* holders", "1 primary owner") on one
face top to bottom and in `lr`, named and unnamed; arrivals into one top face; a wide
fan; labelled and plain ends mixed on one face; the probes of section 113. With three
named ports on Account's bottom face, the ports stand about 61 px apart in the
160 px box and every text sits beside its own line, with no plate on another arrow's
stroke. With four named ports and long role names, Account grows from 160 to 508 px and
both plates that lay on strokes clear. The unnamed probes and the two-end faces render
byte-identically: the routers already split those ends across faces. Through each
router alone (`RDG_ROUTER=channels|ortho|composite`, `RDG_LEGACY_ROUTER=1`) the three-
and four-relation probes clear on every router. One plate on a stroke remains, and it
has another cause: in the `lr` probe with named ports, "0..* accounts" lies on its own
arrow's vertical leg, because the stub before the turn (about 44 px) is shorter than
the 84 px text. It does so on HEAD as well. The channel router alone also keeps
HEAD's "0..* accounts" on a side-face leg in the unnamed four-relation probe.
Test: `annotate::tests::three_labelled_ends_on_one_face_stand_apart_so_each_text_clears_the_other_lines`
(rdg-render-core, through the review: three relations with text at both ends leave one
class face by named ports, and no end label's box touches another arrow's line; on
HEAD Account's "0..*" lies on the auditor's leg).

## 118. One decision does not make a component diagram a flowchart (2026-12-24)

A chart without `diagram_type` was a flowchart as soon as one node had a flow type
(`decision`, `start`, `end`, `state`, `fork`, …), and an architecture diagram otherwise.
ml_training_pipeline has sixteen components (queues, databases, services, functions,
storage, a client, with their `db_type` and `language` logos) and one `approval gate`
of `type: decision`, and that one diamond made the whole chart a flowchart: every
component a box with its text inside instead of a tile (tiles are drawn in
architecture diagrams only; `rdg --guide nodes`, "Tiles").

The rule now weighs the two kinds: without `diagram_type`, a chart is a flowchart when
it has flow nodes and its components are no more than twice as many; otherwise it is an
architecture diagram. Components are the types a theme gives a category
(`COMPONENT_TYPES`, rdg-schema, which a test keeps equal to `type_categories` in the
light theme): client, user, browser, frontend, service, server, backend, function,
lambda, faas, database, db, storage, table, entity, record, cache, redis, memcache,
queue, broker, bus, proxy, gateway, api, cdn, auth, firewall, external, third_party.
Untyped nodes and any other type count for neither side. An explicit `diagram_type`
still wins.

Why two to one and not one to one: the 22 bundled charts without `diagram_type` give
no bound but ml_training_pipeline (1 flow node, 16 components; every other one has no
flow node), so the bound comes from the bundled flowcharts, which name their type but
show how flowcharts are written here: steps typed `service` or `function` for their
colour, beside the decisions and terminals. Their flow and component counts are
loan_approval 9 and 9, ci_pipeline_retries 7 and 8, incident_triage 7 and 10,
swiggy_order 4 and 7. Without their `diagram_type`, "not outnumbered" would turn three
of the four into architecture diagrams; twice as many keeps all four flowcharts (the
closest, swiggy, at 1.75) and leaves ml_training_pipeline (16) far on the other side.
docs/lld.yaml (2 decisions among 14 components, `diagram_type: flowchart` like its
flow-free sibling hld.yaml, for the boxes) would resolve to architecture without its
type; it names its type, so it does not change.

An architecture diagram keeps a decision's diamond and the terminals' markers: the tile
rule (`prepare_graph`) leaves a type whose theme shape is a diamond alone, and markers
are chosen before any tile, so in SVG the gate is the same four-point path and in
draw.io a `rhombus` cell, as in a flowchart.

Measured over the 54 bundled drawings: ml_training_pipeline is the only output that
changes, and it renders as the other architecture diagrams do, components as tiles with
their logo badges. Its crossings stay at 1 and the canvas shrinks from 3733 x 683 to
3435 x 624; it has more bends (15 to 19), one zigzag and one hook more, and
`off_centre` falls from 3 to 0. The main line from the registry through the gate,
the deployer and online inference to the drift detector is now straight. The decision's
diamond keeps its card size, large beside 44 px tiles. Same CPU time over the harness
(about 34 s user on both, interleaved). Tests:
`tests::one_decision_among_components_stays_architecture_and_a_flow_of_steps_stays_flowchart`
(rdg-schema: six components and one decision resolve to architecture, start, end, two
decisions, two components and a plain step to flowchart, and two flow nodes with four
components still to flowchart; on HEAD the first is a flowchart),
`tests::a_decision_in_an_architecture_diagram_stays_a_diamond_and_its_terminals_markers`
(rdg-render-drawio: the gate is a `rhombus` cell, start and end are markers, a service
is a tile; on HEAD the chart is a flowchart) and
`theme::tests::the_component_types_are_the_types_with_a_category` (rdg-render-core).

## 119. --check reads a flow's structure (2026-12-24)

`rdg --check` reported bad references, scale, unknown types, styles and icons, and
sequence-step mistakes, and said nothing about the shape of a flow: swiggy_order_flow
has an `end` ("Payment Failed") with an arrow out to "Refund Initiated" and a decision
with one exit, lld two decisions with one answer each, and both printed `✓ valid`.
BPMN validators and UML's well-formedness rules flag exactly these.

For a chart that resolves to `flowchart` or `state` (`diagram_type`, or section 118's
rule without it), `--check` now warns, never errors; rendering is unchanged. A node's
kind comes from its marker (`marker_shape`, rdg-graph: start, end, choice, bar, history,
terminate) or its type (`decision`, `condition`). Arrows count per drawn pair (an edge
with a list at one end is several), a self-loop both in and out; groups are ignored.

1. An end (`end`, `final`, `final_state`, …) or `terminate` with an arrow out: "an end
   has no way out", at the edge's `from`.
2. A start (`start`, `initial`, …) with an arrow in: "nothing leads into a start", at
   the edge's `to`.
3. A decision (`decision`, `condition`, `choice`, `branch`) with fewer than two arrows
   out: "a decision needs two ways out"; with two or more, two whose labels say the
   same (trimmed, any case): "two branches of `d` both say 'yes'".
4. A `fork` with fewer than two arrows out: "a fork splits into two or more"; a `join`
   with fewer than two in: "a join merges two or more"; a generic `bar`, `sync` or
   `synchronization` with fewer than two on either side: "a bar splits into two or more
   or merges two or more".
5. In a chart with a start, a node no start reaches along the arrows (one search from
   every start): "nothing reaches `x` from the start".
6. In a chart with an end, a node other than an end with arrows in and none out: "`x`
   is a dead end: nothing leaves it". A node with no arrows at all (a free-standing
   note) is left alone, and so is a history state, which resumes its group's last state
   and needs no arrow out. A decision, fork or bar already warned by rules 3 or 4 is not
   warned twice.

Each warning names its YAML path (`edges[4].from`, `nodes[1]`) and a hint, as the other
diagnostics do. Architecture, ER, class and sequence charts get none of them.

Measured over the 54 bundled drawings: every output byte-identical, and five new
warnings, all real. swiggy_order_flow: "Payment Failed" is an end with a way out,
"Validate Cart & Address" has one exit, and "Refund Initiated", the true last step of
that branch, is a dead end. lld: "FAS Cycle Breaker" has one exit (it asks nothing),
and "Self-Review Validator" leaves by two arrows both labelled "pass: clean", with no
fail branch. The other flowcharts and the three state machines stay clean. Tests:
`validate::tests::a_flow_that_makes_no_sense_is_flagged_once_per_rule` (rdg-cli: a tiny
chart per rule, each giving that warning and nothing else, and an architecture chart
with an end leading on giving none; on HEAD every case gives nothing) and
`validate::tests::a_well_formed_flowchart_and_state_machine_pass_clean` (a flowchart
with a decision and a loop, and a state machine with a fork, a join, a choice and a
history state in a group: no diagnostics). `validate::tests::uml_pseudo_states_are_known`
now gives its fork two branches and its join two arrivals, so it stays warning-free.

## 120. An architecture key names every arrow and tells its kinds apart (2026-12-24)

The legend of an architecture diagram listed its categories and the labelled edge
styles (`Async / event`, `Data read/write`, …) and nothing for the arrow most diagrams
are made of: about 60 % of the bundled edges carry no style and draw in the theme's
plain grey line, and the key left the reader to guess what that line means. C4's advice
is that every diagram needs a key and every arrow kind belongs in it. Two more gaps hid
behind the colours. In the black-and-white themes every category's swatch resolved to
the same fill and stroke (a black square for every tile), so the key showed three or
five identical squares beside different words. And a tile shows its category's glyph,
so a person and a web app (both `frontend`) drew the same browser window, and a load
balancer, DNS and NAT (no category: the neutral square) could not be told from each
other.

Three changes, in `look.rs` (rdg-render-core) and both backends' legends:

1. *The plain arrow has an entry.* In a diagram that resolves to `architecture`, when
   any drawn arrow resolves to the plain line (the same colour, width, dash and ends as
   an arrow with no style: `edge_look` against `theme.edge_look(None)`), the legend
   lists it as "Call / request" (`PLAIN_ARROW`) with a sample of that line. Entries keep
   one order: categories first, then the arrow kinds, the plain one first and then the
   labelled styles in order of first use. Flowcharts, state machines, ER, class and
   sequence diagrams get no such entry: there an arrow means "then", a transition, a
   relation or a message, which their kind already says. The entry never brings a
   legend on by itself: the theme's default still asks for two meanings besides it, so
   a one-colour diagram of plain arrows stays without a key.
2. *Swatches that would look alike carry their glyph.* `legend_items` compares the
   category swatches as they would be drawn (a solid tile: its colour; a tinted box: its
   fill, opacity and stroke). When any two match, every category swatch carries a glyph
   (`LegendItem::Category::glyph`): a solid swatch becomes an 18 px tile of the category
   colour with its glyph in the canvas colour, as the tiles draw it; a box swatch
   becomes the glyph alone, 16 px, in the category's stroke. The glyph is the
   category's own when one of its nodes draws it, else that of its first node (a
   category holding only people shows the person). In the colour themes no two swatches
   match and the legend draws as before.
3. *A type that must stand apart inside its category has its own glyph* (`node_glyph`):
   `user`, `person` and `actor` draw the existing person glyph (`glyph-user`, until now
   unused by the themes), and four new glyphs in the house style (24-unit stroke paths,
   round caps, rdg-icons) mark network pieces: `glyph-lb`, one arrow splitting into
   three, for `load_balancer` and `lb`; `glyph-cdn`, an origin ringed by three edge
   nodes, for `cdn`; `glyph-dns`, a signpost, for `dns`; `glyph-nat`, two arrows
   crossing a dashed boundary, for `nat`. Every other type keeps its category's glyph.
   `client` stays a web app: most of the 59 bundled `client` nodes are apps (Web, iOS,
   Android, Browser, Smart TV, dashboards); the people among them are social_graph_dense's
   eight followers (a flowchart), oauth_sequence's User and multi_region_aws's Users,
   and a person is better typed `user`. `load_balancer`, `lb`, `dns` and `nat` join the
   `cloud` category and `person` joins `frontend` (`type_categories` in the light
   theme, and so `COMPONENT_TYPES`, the list section 118 weighs). `actor` keeps no
   category, since a sequence diagram's actors colour their activations by it.

Measured over the 54 bundled drawings: every layout metric unchanged (crossings 194,
bends 945, length 287790, and the rest). 26 bundled diagrams change, each pair of
outputs (SVG and draw.io): all 26 architecture diagrams with a legend gain the "Call /
request" entry; four of them also change a tile's glyph, cicd_environments ("Release
manager"), data_mesh_domains ("ML team") and observability_platform ("On-call
engineer") a `user` to the person, marketplace_platform's `cdn` to the CDN glyph. Four
grow taller because the longer legend no longer fits beside the title or wraps once
more: k8s_deployment, multi_region_aws and video_conferencing_platform by one band
(43 px), layout_hints by one legend row (24 px). The flowcharts with a legend (hld,
lld, swiggy_order_flow, …) and the sequences are byte-identical. Same CPU time over the
harness (26.5 s against 27.0 s on HEAD). Tests:
`tests::plain_arrows_are_named_in_the_legend_after_the_categories` (rdg-render-svg and
rdg-render-drawio: a client, a service and a queue joined by a plain and an async arrow
list Messaging, then "Call / request", then "Async / event"; the same chart as a
flowchart lists no plain arrow; on HEAD there is no entry),
`tests::black_and_white_legend_swatches_tell_categories_apart` (rdg-render-svg: in
mono-light, mono-dark and light the three swatches differ once their places are
stripped; on HEAD mono-light draws three equal black squares) and
`look::tests::a_person_a_web_app_and_each_network_piece_show_their_own_glyph`
(rdg-render-core: `user`, `browser`, `load_balancer`, `cdn`, `dns` and `nat` draw six
different glyphs in light and mono-light; on HEAD `user` and `browser` both draw
`glyph-frontend` and three of the network types the neutral square).

## 121. A decision is as big as its question (2026-12-24)

Every single-line decision was drawn 280 x 100 whatever it asked: "ok?" as large as
"approval gate", in loan approval, incident triage, ci_pipeline_retries and
ml_training_pipeline, where the gate stood beside 44 px tiles. The estimator
(`estimate_from_lines`, rdg-layout `wrap.rs`) padded the text like a card, floored it
at the minimum card size (120 x 44) and only then multiplied by 2.3 and 2.2, so the
floor was doubled with the text and a short question got a diamond made for none.

A rhombus with half-diagonals a and b holds a centred W x H box when
W/(2a) + H/(2b) <= 1. The box here is the text padded as a card pads it (W the widest
line plus 28 px, H the lines plus 20 px for one line, 24 for more), and the minimum
card size no longer applies. On that line the least area is a = W, b = H, a diamond
twice its box each way, and that is the diamond unless it would be flatter than 2:1.
A one-line question is three to four times as wide as its padded box is tall, which
gives a sliver whose side corners are sharper than 53 degrees; past 2:1 the diamond is
the point of the same line with a = 2b, so a = W/2 + H and b = W/4 + H/2, still
holding the box exactly. Diamond titles wrap at 14 characters (`wrap_chars_diamond`), so
a box is rarely more than 3.6 times as wide as tall, and the 2:1 diamond is then at most
8 % larger in area than the least one. Both sides are rounded up to the 10 px grid as
before. A diamond's arrows meet its four corners (sections 111 and 112), so it needs no
size for its ports; `grow_for_degree` still applies and binds no bundled decision.
Both backends draw the node's box (the SVG path through its side midpoints, the draw.io
`rhombus` cell on its geometry), so the label stays inside the drawn diamond in both:
draw.io lays the text over the cell less 12 px a side, wider than the padded box.

A cache type sized by its type (drawn as a tile or an icon by the bundled themes, so
its estimate only feeds the average node size the default spacing comes from) keeps the
old factors: shrinking it moved the spacing of 14 architecture diagrams with no
diamond in them.

Measured over the 54 bundled drawings: the six with decisions change and no other.
The single-line diamonds go from 280 x 100 to 170-200 x 90-100 ("approval gate"
200 x 100), the two-line ones from 280 x 120 to 230 x 120 (loan's from 280 x 120 to
180-190 x 110), lld's from 290-300 x 210 to 250-260 x 190. Crossings stay at 194 and
bends at 945 over the set. ci_pipeline_retries: 110 px narrower, one loop less;
incident triage: 52 px narrower, "Resolved?"'s "yes, SEV-3" now comes down 15 px from
"Create ticket"'s arrival at "Close incident" (19 before), one close pair more;
loan approval: 18 px narrower and 40 px shorter, 97 px of arrow more;
ml_training_pipeline: 100 px narrower, the same arrangement, one overbent arrow more and
the canary arrow 18 px off the deployer's middle; swiggy_order_flow: 27 px narrower, so
its legend no longer fits beside the title and the page grows 86 px; lld: 37 px
narrower and 23 px shorter. A flat a = W, b = H diamond (250 x 80 for the gate)
reshuffled ml_training_pipeline's training group (the trainer off the main line, the
page 79 px taller), which the 2:1 diamond does not. No exit label touches a diamond,
and every diamond's text reaches at most 0.78 of the way to its border. Same CPU time
over the harness (four interleaved pairs, 0.97 to 1.14, 31.2 s against 32.3 s user in
the quietest). Test:
`tests::a_decision_diamond_is_the_rhombus_its_question_needs` (rdg-render-svg: "ok?"
and "approval gate" hold their padded text, sit within the grid of the fit line, are no
flatter than 2:1 and are drawn on their boxes; on HEAD "ok?" is 280 x 100, fit 0.54).

## 122. A line drawn its own way is in the key (2026-12-24)

Section 120 keyed the plain arrow and every labelled style, but an edge can also set its
look itself instead of naming a style: `line_style: dashed|dotted|solid`, `color:` and
`width:` (and `head:`, `tail:`) on the edge. 21 bundled arrows in seven architecture
diagrams are dotted or dashed that way (edge_cdn_delivery's "resolve" and "purge",
layout_hints' and k8s_deployment's "scrape", deep_nesting's "failover writes", …) and
one is red (cicd_environments' "budget burnt"). The key listed none of them, so a dotted
arrow drawn beside an "Async / event" entry read as one more event.

In an architecture diagram every line an arrow draws now has one entry. After the
categories, the plain arrow and the labelled styles (unchanged), `legend_items` resolves
each arrow (`edge_look`) and compares its line, the colour, width and dash, with the
lines already keyed. A line none of them draws gets an entry named for how it differs
from the plain line (`line_name`): its colour's hue when that differs from the plain
line's ("Red", from `colour_name`), "thick" or "thin", "dotted" (the `2 3` dash) or
"dashed", then "line": "Dotted line", "Dashed line", "Red line", "Thick dashed line".
The name is generic, not the arrow's label: the label is already on the arrow, and the
key cannot name the line better than the drawing does. A line equal to a listed one adds
nothing: an `async` arrow given `line_style: dashed` is still "Async / event", an
unstyled one given `line_style: solid` is "Call / request". Two lines of one name (two
reds) keep the first entry. The entries come after the styles, in order of first use.

Only the line counts. The key's samples draw no arrowheads, so an arrow that differs only
in its ends (docs/architecture's `one_to_many` crow's feet, a two-way arrow) would get an
entry whose sample is the "Call / request" sample under another name; its ends speak for
themselves on the arrow. A named style without a label (`reply`, `return`) is keyed the
same way when an architecture diagram draws it (no bundled one does).

These entries do not bring a legend on: `legend_enabled` counts only categories and
labelled styles towards the theme default's two meanings, so the generic entries are
left out like the plain arrow. A generic name states no meaning of its own; it keeps a
key that exists from leaving a line out or letting it pass for another, and with no key
there is nothing to misread. No bundled legend turns on or off.

Measured over the 54 bundled drawings: every layout metric unchanged (crossings 194,
bends 945, length 287327, and the rest). Seven diagrams change, each pair of outputs:
cicd_environments, data_mesh_domains, edge_cdn_delivery, k8s_deployment, layout_hints
and observability_platform gain "Dotted line", deep_nesting "Dashed line", and
cicd_environments also "Red line". Only cicd_environments grows: its two new entries
wrap the legend onto a second row, 24 px taller. In the black-and-white themes, which
ignore an edge's own `color:`, "Red line" is not drawn and the red arrow is a call.
docs/architecture is byte-identical (its crow's feet differ only in their ends), and so
are the flowcharts and sequences. Same CPU time over the harness (two interleaved pairs,
35.4 and 36.4 s user against 35.9 and 35.5 s on HEAD). Tests:
`tests::a_line_drawn_its_own_way_is_in_the_legend_after_the_styles` (rdg-render-svg and
rdg-render-drawio: a plain, an async and a `line_style: dotted` arrow list "Call /
request", "Async / event", then "Dotted line", with a dotted sample in draw.io; an async
arrow given `line_style: dashed` and a plain one given `line_style: solid` add nothing;
on HEAD there is no "Dotted line").

Kept on review (2026-12-25): a pixel audit flagged these entries as naming a look, not a
meaning, and proposed dropping them. The user chose to keep the legend as it is: the entry
is what stops a dotted arrow passing for "Async / event". Do not remove them as noise.

## 123. Separate parts keep the order they were written in (2026-12-24)

A diagram of several parts with no arrow between them (two class hierarchies, a flow
beside a stray group of steps, an architecture of unconnected pipelines) came out in
reverse: the part written last stood leftmost top to bottom and topmost left to right.
Two chains `a → b` and `c → d`, written in that order, drew `c → d` first. Section 103
left this behind. The cause was the topological sort that seeds the layered layout
(`petgraph::algo::toposort`): it lists the last-written of several unconnected parts
first, the ranks are filled in that order, and crossing minimisation, which sees no
arrow between two parts, keeps the seeded order. Authors write the main part first and
expect it first. Grouped diagrams (the compound layout) already kept the written order.

The layered layout now sorts the topological order by part before it ranks: the parts
are found over every arrow (a `constraint: false` arrow is drawn between them, so it
joins them too), each part goes by its first node in `nodes:`, and the sort is stable,
so the order inside a part, and with it the crossing minimisation and the sibling order
there, is what it was. Rank hints set ranks, not order, and are untouched. A lone stray
beside a flow now stands in its written place among the parts (an enum written last
ends the first rank instead of starting it), and the block of strays was already in the
written order.

Inside a part, siblings that nothing else orders still come last written first
(`Square` before `Circle` under `Shape`), from the same sort; reordering them moves ties
in connected drawings too, so it is left for its own round.

Measured over the 54 harness drawings: no fixture differs in any metric, and no bundled
drawing changes (none of them is disconnected without groups). Probes of two and three
parts, as flowcharts, class and architecture diagrams, in both directions, all read in
the written order; the grouped probes are byte-identical. Same CPU time over the
harness (37.1 and 38.1 s user against 37.7 and 39.8 s on HEAD). Test:
`separate_parts_keep_the_order_they_were_written_in` (rdg-layout: on HEAD `c` stands
left of `a`, x 24 against 222).

## 124. A logo stands on a backing it shows against (2026-12-24)

Brand logos are drawn for a light page, and in the `dark` theme three of the places a
logo stands were filled with the canvas colour, `#020617`. A tile's badge disc took the
canvas colour (both backends), and the logo before a group's caption stood on the
group's 7 % tint of nearly the same colour. Dark marks vanished. Rust's mark sets no
fill at all, so it draws black, 1.04:1 on that disc, and showed as an empty black ring;
the crate logo before every lld caption was gone. AWS's wordmark (`#252f3e`) was 1.5:1
and Sentry's purple 1.6:1, and only the red steam of Java's cup stood out. An icon
node's halo and a card's inline logo already sat on the theme's light plate,
`icon.backdrop` (`#e2e8f0` in `dark`, null elsewhere), added for the same reason.

The rule: a brand logo is always drawn on a backing it contrasts with. The badge disc
and the caption logo now take `icon.backdrop` where the theme sets one, and the canvas
colour where it does not, so the plate is one key for every logo in a theme. The disc
keeps its ring in the category colour; the caption logo gets the card's plate, a
rounded square 1 px larger than the logo each way. draw.io draws the same: the ring
cell's `fillColor` is the plate, and the caption's `<img>` carries the card's
`background-color`. Recolouring logo by logo was the other way, and it is fragile: every
new logo would need its own light variant. A light disc is what draw.io's own shape
libraries and the icon sets assume.

A logo shape with no `fill` paints SVG's default black (Rust's, Go's gopher outlines,
Postgres's outline, …): on the light plate that reads, so the logos are left as shipped.

In the one-ink themes (`mono-light`, `mono-dark`) a logo is drawn in the theme's ink.
The hand-drawn AWS mark (Simple Icons carries no Amazon logo) was a filled tile with the
smile on it, so painting both in the ink gave a solid square. Its tile is now an
outline, and the one ink shows a square with the smile in it. A logo that has only a
full-colour form is drawn desaturated, which on `mono-dark`'s near-black disc made a
dark mark (Sentry) disappear. When the ink is light (Rec. 709 luma over one half), the
grey logo is now drawn as its negative, so its marks come out on the ink's side.
`mono-light`'s ink is dark, and it keeps the plain desaturation byte for byte.

Measured over the 54 harness drawings: no metric changes (crossings 194, bends 945, and
the rest). The bundled outputs, all in light themes, are byte-identical.
The badge disc goes from 1.04:1 to 17:1 for Rust, 1.5 to 11:1 for AWS and 1.6 to
10:1 for Sentry. Tests: `tests::a_brand_logo_stands_on_a_badge_it_shows_against`
(rdg-render-svg: a `language: rust` tile and a `provider: aws` tile in `dark` and
`mono-light`, where the paint of each badge logo's shape with the most path data (a
shape with no fill counting as black) stands at least 3:1 against the disc, and no filled
straight-edged shape covers half the logo's box. On HEAD it fails two ways: Rust's black
path at 1.04:1 on `#020617`, and in `mono-light` the AWS tile `M2 3h20v18H2z` filled in
the ink). Also the draw.io tile test (the dark
ring is `#e2e8f0`) and the rdg-icons mono test (a light ink draws the negative).

## 125. A group's title reads on its own tint (2026-12-24)

A group's caption (11 px bold) took its border colour: the default category's stroke for
a plain group, the category's hue for a categorised one, the author's `color:` for a
coloured one. The plain border is a faint grey on purpose, so the caption was the
faintest text on the page. It stands on the group's own tint, the border colour at
`group.fill_opacity` over whatever is beneath, and a nested group's tint stacks on its
parents'. In `light`, `#94a3b8` read 2.33:1 on a top-level group and 2.09:1 four deep
(hybrid_cloud_deployment's subnets, multi_region_aws, deep_nesting); in `dark`,
`#475569` read 2.57 and 2.29:1; in `classic`, `#cbd5e1` read 1.37 and 1.26:1. The hues
did little better in the light themes: `cloud` 3.28:1, `backend` 3.35, `messagebus`
3.16, `security` 2.63 in `light`, and 1.6 to 2.8 in `classic`. Small text needs 4.5:1.

The rule: a group's title reads at least 4.5:1 on its own tint, four groups deep (the
deepest any bundled drawing nests), in every built-in theme, whatever colour tints the
group. The caption now takes a colour of its own, `group.title_color`, as a node's
caption takes the theme's ink rather than its category's hue: the border and the tint
still say what the group is, and the title is text. An author's `text_color` still wins,
and so does a category's `text` where a theme sets one. The colours are slate greys of
the old caption's hue, the lightest that pass with room on the worst tint, so the order
node caption, group title, edge label stays: `#525f73` in `light` (and `classic`, which
inherits it), `#8090a5` in `dark`. The black-and-white themes keep the grey they had,
`#737373` and `#a3a3a3` (the tint there is 0 %), set explicitly so they do not inherit
the slate. A theme file that names no `title_color` gets `#525f73`, as one without a
`rule_color` gets the light rule, so a full theme printed from an older rdg still loads.

Measured on the tints the renderer paints: `light` 5.88:1 on a top-level group and 5.28
four deep, `dark` 5.98 and 5.32, `classic` 5.98 and 5.51, `mono-light` 4.74 and
`mono-dark` 7.85 (unchanged). On one more group inside those four, tinted by any
category or by a saturated `color:` (red, green, amber, cyan, indigo, pink, violet,
orange), the caption stays at 4.88:1 or more in `light`, 4.66 in `dark` and 4.72 in
`classic`. A group's own opaque `fill:` is the author's choice and no theme colour can
promise to read on every one: custom_style's `#eef2ff` gives 5.79:1 in `light` but 2.91
in `dark`, where the title used to take the author's indigo; a `text_color` fixes it.

The other muted text was measured too and passes, so it is left as it is: node detail
lines (`light` `#5b6474`, 4.54:1 at worst on an entity card's tint; `dark` `#94a3b8`,
5.90), the legend's entries and the title's description line (`light` 5.61, `dark` 7.87,
`classic` 4.55 on the canvas).

Only colours change: in the 32 bundled drawings with groups, both outputs, every
difference is a group title's colour (`fill` in SVG, `fontColor` in draw.io), and masking
the colours leaves the files identical. No layout metric moves over the 54 harness
drawings. Test: `tests::a_group_title_reads_on_its_own_tint` (rdg-render-svg: in every
built-in theme, the caption of a plain group one to four deep, and of a group tinted by
each category or by eight saturated colours inside those four, reads at least 4.5:1 on
the stacked tint; on HEAD it fails at once, `light`'s top-level caption at 2.33:1).

## 126. One ink still says what each thing is (2026-12-24)

The one-ink themes (`mono-light`, `mono-dark`) turn on `icon.category_glyphs`, so a box
shows its category's glyph before its text in place of the colour it cannot have. A box
of no category took the default category's glyph too, `glyph-generic`, an empty rounded
square: every state of a state machine ("☐ Draft", "☐ CLOSED"), every flowchart decision
("☐ Identity verified?") and ml_training_pipeline's approval gate read as an unticked
checkbox, which `light` and `dark` never draw. The legends had two more faults. Section
120 gives the swatches glyphs only when two of them are drawn exactly alike, and a
flowchart's Backend (white box, `#0a0a0a` border) and Other (white box, `#737373`
border) differ by a grey, so both stayed plain boxes, neither like what is drawn: the
service steps carry `<>` and the Other nodes are diamonds. And the legend counted boxes
and tiles only, never a node drawn as its logo. In the one-ink themes any store with a
brand becomes its logo (a colour theme needs a colour logo), so where `light` keys the
data lake and warehouse as Data tiles, `mono-light` drew bare cylinders and dropped
"Data" from 19 of the 54 drawings, and "Messaging" from 15 (queues drawn as their logos, Kafka's and the like).

Three rules, in `look.rs` (rdg-render-core) and both backends' legends:

1. *A glyph that says nothing is not drawn before the text.* The default category's
   glyph is what any node of no category would show, so it names no kind
   (`says_nothing`): `prepare_graph` gives a box no glyph when its glyph is that one.
   A box whose type has a glyph of its own keeps it (an `actor` its person), and every
   real category keeps its glyph (Backend `<>`, Frontend, Data, …). Tiles are not
   boxes: a tile shows its glyph, the neutral square included, as in the colour themes,
   and a node drawn as an icon keeps its glyph too.
2. *Swatches that look alike show what their nodes are drawn with.* Two swatches look
   alike when they are of one kind (solid tile or tinted box) and match once every pure
   grey (channels within 5 % of each other) is taken as one colour, since a grey's
   shade names no kind. The colour themes' greys are slates with a hue (`light`'s Other
   `#94a3b8`, External `#64748b`), so their swatches still differ and draw as before;
   in the one-ink themes any two categories now look alike, and every swatch carries
   what its nodes show: the glyph of a tile, a logo or a box (the category's own when
   one of its nodes shows it, else the first shown, as in section 120). A category whose
   nodes show no glyph, the default category's boxes, keeps a box swatch, and when every
   one of its nodes is a decision the swatch is a small diamond instead
   (`LegendItem::Category::diamond`; an 18 by 16 px rhombus in the category's fill and
   border, SVG polygon and draw.io `rhombus`). A flowchart's key now reads `<>` Backend,
   ◇ Other.
3. *Every category drawn has its entry, however its nodes are drawn.* Logos count, as
   boxes and tiles do (markers and custom-coloured nodes still do not), and a category
   takes its place in the key from its first node that is not a logo. When the
   swatches carry glyphs, a category drawn only as logos is listed with its glyph, on a
   solid tile when the diagram draws tiles. When the swatches are colours it is not:
   a logo carries its brand's colours and none of its category's, so an orange
   Messaging swatch beside a Kafka logo would point at nothing on the page, or at the
   orange async arrows. Colour themes key what they keyed before.

Measured over the 54 harness drawings: no fixture differs in any metric (crossings 194,
bends 945, length 287327, and the rest), and every bundled output, all in light themes,
is byte-identical; so are all 54 drawings in `light`, `dark` and `classic`. In
`mono-light` and `mono-dark` 29 drawings change each: the generic glyph leaves every
state, decision and plain step (their boxes narrow by the glyph and its gap, and the
routes follow), 19 legends gain Data and 15 Messaging, and the flowchart and state keys
with an Other entry draw it as a box or a diamond beside glyph swatches. No legend
turns on or off. Same CPU time over the harness (26.2 s user). Tests:
`look::tests::a_node_whose_glyph_says_nothing_has_no_glyph_before_its_text`
(rdg-render-core: in `mono-light` and `mono-dark` the states of a state machine and a
flowchart's decision and plain step show no glyph, its service `glyph-service`; on HEAD
`Draft` shows `glyph-generic`),
`look::tests::every_category_drawn_has_a_legend_entry_in_one_ink` (rdg-render-core: a
service and a `postgres` store drawn as its logo key Backend and Data with glyphs in
both one-ink themes, and Backend alone in `light`; on HEAD `mono-light` keys Backend
alone), `tests::one_ink_flowchart_legend_shows_what_each_category_draws`
(rdg-render-svg: a service and a decision key Backend as its glyph and Other as a
polygon, no box between them; on HEAD both are plain rects) and
`tests::one_ink_flowchart_legend_draws_other_as_its_decisions_diamond`
(rdg-render-drawio: the Backend swatch is a glyph cell and Other a `rhombus`; on HEAD
neither).

Kept on review (2026-12-25): the same audit flagged rule 3's entries (a category drawn only
as logos, listed with its glyph in one ink) as explaining tiles that are not in the
picture. The user chose to keep them (see the note in section 122).

## 127. Text on an author's fill reads on that fill (2026-12-24)

A group's `fill:` is drawn as the author wrote it, opaque and in any theme, but the text
the renderer sets straight on it took the theme's colours, which are chosen for the
theme's own canvas and tints. custom_style's core group is filled `#eef2ff` (pale
indigo): in `light` its title reads 5.79:1 and the caption under its `orders-api` tile
15.86:1, but in `dark` the title took `#8090a5` (2.91:1, section 125), the caption the
dark theme's light ink `#f8fafc` (1.07:1, gone) and the tile's detail line `[Go]`
`#94a3b8` (2.29:1). A dark fill in `light` fails the same way: on `#1e293b` the title
read 2.26:1, a caption 1.21:1, a detail line 2.45:1.

The rule: text the renderer draws straight on a group's fill reads at least 4.5:1
against what lies under it, wherever an author's `fill:` is part of that. "Straight on"
means a group's title, and the caption and detail lines of a node drawn without a card
of its own: a tile, a node drawn as its logo, a flowchart or state marker (start, end,
choice, junction, history, terminate) whose caption sits under the mark, and a fork or
join bar's label. What lies under it is the group's paint over every enclosing group's
over the canvas (a fill at its alpha, inner over outer), so a theme-tinted group inside
an author's fill counts too. Such text keeps the colour it had when that colour passes;
otherwise it takes whichever of the theme's two inks reads better there: its text
colour (`text.primary`) or its canvas colour (`canvas.background`, the ink a tile's glyph
already takes on its tile). On a mid-tone fill where neither reaches 4.5:1, pure black
or pure white, whichever reads better (one of them always reaches 4.58:1). An author's
`text_color` on the group or the node wins, as written. The fill is never recoloured:
it is the author's colour, and the text is what has to read on it.

Stacks with no author's `fill:` are left alone (section 125 already makes the theme's
tints read), as are the one-ink themes, which ignore `fill:`. The same applies to a
sequence diagram's participant groups. Not covered: edge labels, which stand on their
own background chip (section 99), and a node with a card of its own, whose text stands
on that card; a card whose tint is translucent shows the group's fill through it, which
this rule does not measure.

custom_style in `dark` now draws its title, `orders-api` and `[Go]` in `#020617`
(18.04:1 on `#eef2ff`); on `#1e293b` in `light` they take `#f7f8fa` (13.77:1), and in
`dark` the title moves from `#8090a5` (4.49:1) to `#f8fafc` while the caption and detail
line, which pass, keep theirs. Over the 54 harness drawings in `light`, `dark`,
`mono-light`, `mono-dark` and `classic`, SVG and draw.io, only custom_style in `dark`
changes: those three colours (`fill` in SVG, `fontColor` and the detail line's `color`
in draw.io). Every bundled output is byte-identical, and no layout metric moves. Test:
`tests::text_on_an_authors_group_fill_reads_on_that_fill` (rdg-render-svg: a tile in a
group filled `#eef2ff` in `dark` and `#1e293b` in `light`; the title, the caption and
the detail line each read at least 4.5:1 on the fill, and a group's own `text_color`
is drawn as written; on HEAD it fails at once, `dark`'s title at 2.91:1).

## 128. A label points only at its own arrow (2026-12-24)

When an edge label cannot stand on or beside its own arrow it stands off it, and a thin
leader runs from the arrow to the box (section 8, rule A7). The eye follows a leader to the
first line it meets, so a leader that crosses another arrow on its way names that
arrow. The placer did not see it: a label on a leader only keeps a lane off its box
(`Scene::band`), and the line the leader cut through lay outside that lane. Over the 54
harness drawings in `light`, `dark` and `mono-light`, seven labels did this:
fintech_core_banking's `post entry` (its leader dropped across the `accruals` arrow
running 20 px under its own into `ledger-service`), kubernetes_cluster's upper
`scale signal` (across the other `scale signal` arrow beside it, with no hop) and, in
`mono-light` only, observability_platform's `investigate` (up across the `flip flag`
arrow).

A related case was a decision's branch labels sitting on the trunk the branches share
before they part (incident_triage_flow's `SEV-2` and `SEV-3` in an earlier review). A
branch label keeps within reach of its decision, measured from where its line parts
from its siblings' (section 8, rule A3); that point was the shared prefix of their vertex lists,
so a branch that runs straight on past the point where its sibling turns off (no vertex
of its own there) shared nothing, and the reach pulled both labels back onto the trunk,
on leaders, where nothing tells which branch each names.

The rule: a label's spot pays 300 for every other arrow its leader crosses between the
arrow and the box (the leader drawn as both renderers draw it, from its anchor to the
nearest point of the box; a line through the anchor itself does not count). And a
branch label's reach is measured from where its line stops being drawn along a
sibling's, collinear legs included, not from the last vertex they share. A spot on its
own arrow past the parting comes first; a leader that crosses nothing next; a crossing
leader only where nothing else is left. The change is local to label placement: no
route changes, and the compactor's room follows the label, so a box moves only to give
a label the room on its own line.

Leader crossings over those 162 drawings go from 7 to 0. `post entry` now stands above
its own line (`ledger-service` moves 17 px right to make the room), the two
`scale signal` labels stand side by side, each beside its own arrow (kubernetes_cluster
grows 17 px taller), and `investigate` sits on its line. No other drawing changes; no
crossing, bend, close pair or zigzag moves (totals 194, 945, 14, 37). The new reach
changes no harness drawing (the incident_triage case no longer arises), and is pinned by
a test. Not covered: hospital_schema's `covers` sits on the one stretch of its 53 px
arrow clear of both ends, where another arrow crosses it, so its box masks that arrow;
it already pays for that, and moving it needs room the leg does not have. lld's
`pass: clean` stands on a trunk on purpose: both branches carry that text, so it is said
once for both (section 28). Tests: `tests::a_leader_crosses_no_other_arrow_on_its_way`
(rdg-render-core: a labelled arrow under a node with another arrow 30 px below; the label
stands under its own line, not on a leader across the other; on HEAD its leader crosses)
and `tests::a_branch_label_stands_past_the_trunk_its_branches_share` (rdg-render-core:
two branches share a 120 px trunk out of a decision, one running straight on; both labels
stand past it; on HEAD `SEV-2` sits on the trunk 24 px down).

## 129. Every line the drawing uses is in the key (2026-12-24)

Sections 120 and 122 keyed every line an architecture diagram draws, but a style the
theme gives no label was keyed nowhere else, and two styles drew one line. docs/hld and
docs/lld are flowcharts made of `flow` and `data` arrows (4 of 8 and 8 of 15 are
`flow`): their legends listed "Data read/write" (and hld's "Async / event") and nothing
for the other half of the arrows. And `stream` drew exactly as `data` (the database
hue, 1.75 px, solid) under the same label, so deep_nesting's, layout_hints' and
multi_region_aws' replication streams could not be told from a read or write, on the
page or in the key.

The rule: in every diagram that has a legend, sequence diagrams aside, every edge style
an arrow uses has one entry, unless its line (colour, width, dash) is already in the
key. Sequence diagrams are left as they were: their legend keys the categories and the
labelled styles only (their messages are a separate piece of work).

1. *The plain arrow, by name.* In an architecture diagram the plain line stays "Call /
   request". Elsewhere it is keyed when an arrow names a style that draws it (`flow`,
   `sync`, `call`: no colour, width, dash or ends of their own), under that style's
   name, "Flow", in the same place: after the categories, before the other arrows.
   Arrows with no style still bring no entry there (section 120: a flowchart's arrow
   means "then"). In an architecture diagram a `flow` arrow is the plain arrow, so it is
   "Call / request" and adds nothing.
2. *A style without a label is keyed by its name* (`style_name`: "Reply", "Directed
   association") when it draws a line the key does not hold yet (an architecture
   diagram's `reply` is "Reply", where section 122 called it by its dash; its alias
   `return` draws the same line and adds nothing). A style that draws the plain line
   with ends of its own (crow's feet, UML ends, a two-way arrow) is left to its ends, as
   section 122 left arrows that differ only there.
3. *Lines drawn their own way* (section 122) are keyed in every diagram with a legend
   but a sequence, not only in architecture.
4. *`stream` has a look of its own*: the data hue and width, long-dashed (`dash: "12
   4"`), labelled "Stream". It is the only theme entry changed (light; dark, mono-light,
   mono-dark and classic inherit it). The long dash sets it apart from every other
   pattern in the theme (`async` `6 4`, `error` `6 3`, `auth` `4 3`, `reply` `4 4`,
   dotted `2 3`), and from `data` by dash alone, so it holds in the black-and-white
   themes, where both are black.

Entries keep one order: categories, the plain arrow, the styles in order of first use,
then lines arrows draw their own way. None of the new names brings a legend on:
`legend_enabled` still counts only categories and labelled styles, so "Flow" and the
generic lines are left out of the theme default's two meanings ("Stream" has a
label and counts, like "Data read/write"). No bundled legend turns on or off.

Measured over the 54 bundled drawings: every layout metric unchanged (crossings 194,
bends 945, length 287461, and the rest); only deep_nesting's height moves. Five diagrams
change, each pair of outputs, and nothing in them but the legend and the stream strokes
(checked by stripping both and comparing): hld and lld gain "Flow"; deep_nesting,
layout_hints and multi_region_aws gain "Stream" and draw their stream long-dashed. Only
deep_nesting grows: its longer legend no longer fits beside the title and takes a row of
its own, 43 px taller. docs/architecture is byte-identical (its `flow` and `sync` arrows
are "Call / request"), and so are the eight sequence diagrams in all five themes, though
their replies still go unkeyed; no bundled sequence draws `stream`. Same CPU time over
the harness (26.4 s user against 27.4 s on HEAD). Tests:
`tests::a_flow_arrow_is_in_the_key_of_every_diagram_type` (rdg-render-svg: a flowchart
whose plain arrow is `flow` lists Frontend, Backend, Messaging, "Flow", "Async / event";
the same chart as an architecture diagram lists "Call / request" and no "Flow"; on HEAD
the flowchart lists no arrow but "Async / event") and
`tests::stream_and_data_draw_apart_and_are_both_keyed` (rdg-render-svg: a `data` and a
`stream` arrow draw different strokes and list "Data read/write" and "Stream", in
`light` and `mono-light`; on HEAD both draw `stroke="#7c3aed" stroke-width="1.8"`).

Kept on review (2026-12-25): see the note in section 122; the user chose to keep every
line in the key.

## 130. Every crossing hops (2026-12-24)

Where one arrow crosses another, the horizontal line hops over the vertical one in a
5 px half circle (section 8, rule R14), so a crossing cannot be read as a junction. Some
crossings were drawn plain in drawings where every other crossing hops:
social_graph_dense's erin and frank arrows, healthcare_records_platform's two lines
over the vertical at x = 830, hybrid_cloud_deployment's `alb_a` arrow over `app_a1`'s.
A hop was only drawn on the straight part of a horizontal leg, at least its radius plus
1 px (6 px) inside both ends of that part, and the straight part stops where a corner's
fillet starts, up to 14 px before the bend. So a vertical line crossing within about
20 px of a bend was skipped, and that is exactly one lane: where the router puts the
next parallel line. Counted over the 54 harness drawings (every pair of arrow strokes
that properly cross, and whether a hop is drawn within 1.5 px of the point), 26 of 208
crossings had no hop in `light` and `dark` and 25 of 205 in `mono-light`; every one was
a crossing 13 to 20 px from the bend of the leg that should hop. netflix_architecture
and incident_triage_flow drew no hop at all: their one crossing was such a case. The
discover and enforce arrows of data_mesh_domains the review named already hop on HEAD
(the layout has moved since); its two plain crossings were others.

The rule: every crossing of two arrows' strokes hops. A fillet ends at least the hop's
radius plus 1 px short of any crossing on either of its legs: it shrinks, and a corner
whose fillet would come under 1 px is square. Both lines are then straight across the
hop, the one that hops and the one hopped over. Where even a square corner leaves less
room, the hop is drawn smaller: it keeps 1 px of straight line on each side along its
leg, and stays 1 px under the upper end or bend of the line it crosses (a hop rises
above its leg, and that is where the crossing line turns back across it); a hop that
would come under 1 px is left out (no drawing has one). The fillets of corners with no
crossing near them, the hop's 5 px radius and the rule that two crossings closer than
two radii share one hop are unchanged. Hops are drawn after layout, so no route changes.
The draw.io output is unchanged: draw.io draws its own jumps (`jumpStyle=arc`) and was
not checked here.

Unhopped crossings over the 54 drawings go from 26 to 0 in `light` and `dark` and from
25 to 0 in `mono-light`. 24 take a full hop beside a fillet trimmed by up to 5 px (by none
where the crossing sat exactly 6 px inside the straight part, which the old strict
test refused); two take a
smaller one: netflix_architecture's (radius 4, beside a square corner: the vertical
line runs 5 px from the bend) and social_graph_dense's (radius 3: the erin and frank
arrows run 4 px apart for 14 px before they cross, so the vertical one turns 4 px above
the crossing, and its corner goes square). Both read as crossings now; both are cramped,
and the cause there is the routing, not the hop. Fifteen bundled SVGs change, each only
in the paths of arrows that cross near a bend (four of them only by a fillet 1 or 2 px
smaller on a line another hops over); no layout metric moves (crossings 194, bends 945,
close pairs 14, length 287461). Tests: `path::tests::a_crossing_one_lane_before_a_bend_still_hops`
(rdg-render-svg: a horizontal leg crossed 15 px before its bend hops, its fillet 9 px;
on HEAD it draws no hop under a 14 px fillet) and
`path::tests::a_crossing_too_near_a_bend_takes_a_smaller_hop` (rdg-render-svg: crossed
4 px before the bend, the corner is square and the hop's radius 3, and a crossing line
that turns 4 px above leaves the same room; on HEAD no hop).

Changed by section 430: a hop is always 5 px, and a crossing less than 10 px from a bend is
drawn plain where this section gave it a smaller hop on a square corner (2 crossings in
`light`, 5 in `mono-light`). The second test went with that rule; the first still holds.

## 131. An arrow keeps off a tile's badge (2026-12-24)

A tile carries its language or provider logo on a disc at its lower-right corner
(section 124). The disc's centre is `0.35 b` in from the tile's corner, and its radius is
`b / 2 + 1.5` (10.5 px at the default `b` of 18). An arrow on the tile's right face is
drawn from half the badge's overhang right of the tile (9.3 px right of the disc's
centre). So any end in the lower half of the face runs through the logo. Counted over
the 54 harness drawings (the first and last point of each arrow path, within the disc
or 2 px of it), 25 ends in 12 drawings sat under a badge, all on a tile's right face:
marketplace_platform 6, video_conferencing_platform 4, observability_platform 3, two
each in adtech, healthcare and ride_hailing, and one each in six others. No arrow ran
through a disc elsewhere.

Narrowing every router's port range on such a face made the review re-decide its layout
bets: observability_platform shipped a much worse variant, and marketplace gained four
crossings. So the fix runs on the chosen drawing alone, after every bet. The review's
own finish of a candidate leaves it out, so no bet turns on it.

The rule: on the finished drawing, an arrow end on a tile's right face within its
badge's disc, or 2 px of it, slides up the face, and its end leg moves with it and stays
straight. It goes to the nearest place where the disc's ring, 2 px of air and half an
arrowhead (3.5 px) stay clear of the line: 25.1 px under the mark's top at the default
sizes. It goes no higher than a pitch under the mark's top (the corner, section 57). It
stays within the leg's own range, so the legs beside it keep their direction and a
readable length. It also keeps a pitch from every other end on the faces it reaches. A
straight arrow between two side faces is one leg, and it slides with both its ends. The
move must also be clear, as for the corner slide: no box newly touched, no group border
come nearer, no leg alongside within a lane, no new crossing. Otherwise the end stays
where it is. `style::tile_badge` gives the disc as both renderers draw it, and
`spread::slide_off_badges` runs in the review's finish for the chosen drawing.

Over the 54 drawings, 3 of the 25 ends clear. These are marketplace's email-worker →
Mailgun and video_conferencing's auth-service → Enterprise, straight arrows now level
with the tile's middle, and adtech's pacing-controller, whose entry moves up 11 px.
Only those three drawings change, each in one leg. Every total is unchanged (crossings
194, bends 945, close pairs 14, zigzags 37); the arrow length grows 11 px, and two ends
are no longer off-centre. 22 stay under the badge. In 18 of them another end is a pitch
above on the same face: the face holds two ends 20 px apart about its middle, and the
upper one sits where the lower one would need to go. In three (observability_platform)
the leg beside the end would turn back or come under its readable length. In one
(marketplace) every place in reach crosses another arrow or comes within a lane of one.
Freeing those faces means moving more than one end, or a different port choice: a router
change, which the bets react to. Test:
`tests::an_arrow_keeps_off_a_tiles_badge` (rdg-render-svg, through the review: four
badged tiles and a database; no arrow ends within a disc or 2 px of it. On HEAD the
straight arrow from n0 to n1 left from under n0's badge).

## 132. Code in a label keeps its own spacing (2026-12-25)

A label or detail line may hold inline code in backticks, drawn in the theme's code face.
In the SVG it showed spaces the source does not have: ``(`serde_yaml`)`` read as
"( serde_yaml )", and ``(`node_styles` /`` as "( node_styles /". The cause was the
writer, not the parser or the layout. Each styled run of a line is its own `<tspan>`,
and the SVG writer indents its output, so a line break and an indent stood between two
tspans. SVG draws that whitespace as one space. A first fix wrote the tspans as one run.
That showed a second fault: librsvg drops a space at the start or end of an element's
text, so ``(`petgraph` + FAS)`` became "(petgraph+ FAS)". Browsers keep it.

The rule: a line's text is written as one run, with no whitespace between its pieces
that the source does not have. A space at the edge of a styled piece goes outside its
tspan, between the elements, where every renderer keeps it. The characters of each
printed line are then the source line without its markup, in SVG and draw.io. The
draw.io label was right already: its HTML puts the `<code>` run right beside its
neighbours. Widths do not change. The size estimate (`strip_markdown_tokens`, and the
inline icon's text width) counted the characters without the extra spaces already. Only
the drawing changes.

Of the 54 bundled drawings, 44 SVGs change, and only in where whitespace sits inside
`<text>`. A plain line now reads `<text …><tspan>Created</tspan></text>` on one line, and
an empty label drops its empty tspan. No .drawio changes, and every layout total is the
same (crossings 194, bends 945, width 53812, height 58407). Only hld and lld show a
difference you can see: every code span in their labels loses its stray spaces. Test:
`tests::code_in_a_label_keeps_its_own_spacing`, in rdg-render-svg and rdg-render-drawio.
The labels are ``(`serde_yaml`)``, ``a `b` c`` and ``(`petgraph` + FAS)``. Each printed line's
characters, joined in order, are the source without backticks, and no tspan's text
starts or ends with a space. On HEAD the SVG test failed: "(serde_yaml)" read as
"\n    (\n    serde_yaml\n    )\n  ".

## 133. An arrow reaches the mark it points at (2026-12-25)

A node drawn as its logo (a brand store such as Postgres or Kafka, and in the one-ink
themes any store with a brand, section 126) stands in a halo: a circle, or a square,
`icon.node_size + 2 × icon.halo.padding` across (64 px by default), with the 48 px logo
centred in it. The routers end arrows on the halo, so a line keeps clear of the logo's
corners. The dark theme fills the halo with a plate (`icon.backdrop`), and there the
arrow meets something. Every other built-in theme draws no plate, so the arrowhead
stopped in the air, 8 px short of the logo's square and more short of its ink.

Measured over the 54 harness drawings in `light` and `mono-light` (an arrow path's first
and last point within 14 px of a 48 px logo's drawn square, the nested `<svg>`'s x, y,
width and height), there were 309 such ends in 48 drawings: 255 heads and 54 tails.
299 sat more than 1 px from the square, 232 of them 6 px or more (186 at exactly 8 px,
on a side face's middle), and the mean was 6.5 px. The ends a little off a face's
middle meet the circle nearer the square, 1 to 4 px away.

Ending arrows on the logo's square as the outline the layout reads moved more than the
ends. Labels sit on their legs, the compaction makes room for labels, and a leg 8 px
longer moves its label 4 px: architecture, clickstream_pipeline and ml_training_pipeline
came out 3 to 4 px wider or narrower. So the run-on is drawing only. The layout, its
bets and the labels still see the halo.

The rule: when a theme draws no plate on a logo's halo, an arrow end on the logo's side
or top face runs on, straight along its end leg, to where that leg enters the logo's
square. The arrow's tip, or its tail, then sits on the square's edge. An end under the
caption (the bottom face) stays where it is, and so does an end whose leg misses the
square, and every end in a theme with a plate. The square is the logo's viewBox as
drawn. A mark can sit a little inside it (Kafka's does), and the line stops at the
square, not at the mark's outline. `routing::run_on_to_logo` gives the point. The SVG
moves its path's end there, and draw.io its `exitX`/`entryX` point, so both backends
draw the same line.

After: 305 of the 309 ends are on the square (0 px). In the crops looked at, no arrowhead overlaps a mark.
Four stay on the halo, 5 to 11 px off. Their port is on a side face below the logo's
span, so the leg passes under the square: youtube_architecture's lowest entry into
video_blobs (in both themes), and one end each in marketplace_platform and
observability_platform (mono-light). Every layout total is unchanged (crossings 194,
bends 945, close pairs 14, width 53812, height 58407), as is every label. 22 bundled
drawings change in their .svg and .drawio, and only in arrow end coordinates. Test:
`tests::an_arrow_reaches_the_logo_it_points_at` (rdg-render-svg, through the review: a
`postgres` store drawn as its logo in `light` and a database in `mono-light`, each with
an arrow in and an arrow out; both ends lie within 1 px of the logo's square. On HEAD
the arrow into the logo ended 8 px short of it).

## 134. Every arrow of a list says what it does (2026-12-25)

An arrow written with several nodes at one end (`from: [a, b, c]`, `to: [a, b]`) is one
statement, "a, b and c register with the catalog", so its label was said once: on the
member that still reaches the other end (the trunk), with every other member folded.
That is right when the members are drawn as one trunk with branches. It was wrong when
the bundle could not ladder them and they were drawn apart: the fold still kept only
the first member's label, and the others carried no text, so they read as different,
unnamed flows. data_mesh_domains' "register" and "land" (three sources in three domain
boxes into the Platform box: the bundle finds no rung, so the arrows run apart) each
printed once of three, and edge_cdn_delivery's "resolve" kept Browser's own arrow and
left the Mobile/Partner/TV bus into GeoDNS, a second trunk of the same list, bare.

The rule: a list's label is said once on each line it is drawn with. A member that
joins a trunk (a junction or branch point on another member's line) says nothing; the
trunk names it, on the stretch the bus is drawn heavy along (section 66). A member
drawn to the other end by a line of its own says the label, unless its line runs along
one that already does, from the shared node, for the label's length plus the bend and
end clearances (the test of section 83): then it folds, and the kept label stands on
the stretch they share. No merge is forced and no bend added; the members are drawn as
the router left them, and only who says the label changes. Lines that run together
keep one label (lld's "pass: clean", section 83, is untouched).

A set the graph implied (two or more inheritance or realization arrows into one
parent, the compiler's generalisation fans) is folded by the same rule. When the bundle is judged worse and dropped, each
arrow keeps the label its author wrote: payment_class_diagram's WalletPayment now says
"implements" as CreditCardPayment does.

Counted over every labelled list in the bundled drawings (13 lists, members read from
the .drawio: a member is bare when it has no text and no stretch along, or junction on,
a labelled member's line): 7 bare members on HEAD (data_mesh_domains 2 + 2,
edge_cdn_delivery 3), 0 after. Measured over the 54 harness drawings: one fixture
differs, data_mesh_domains (the four new labels widen it 4 px and heighten it 14 px;
close pairs 2 to 1, border hugs 0 to 1, crossings and bends unchanged). Totals:
crossings 194, bends 945, zigzags 37 unchanged; close pairs 14 to 13; border hugs 7 to 8.
Bundled drawings changed: data_mesh_domains, edge_cdn_delivery (one label, no layout
move), payment_class_diagram (one label, no layout move).

Not changed: three separate arrows with the same text into one node (marketplace's
three "traces" into otel-collector) are a fan, not a list, and outside a state machine
the fan still says its text once on its middle arrow (sections 28 and 104).

Test: `test_every_arrow_of_a_list_says_what_it_does` (cli): `from: [a, b]` from two boxes
into a third, drawn apart, prints "register" twice; the second list, which joins one
trunk, prints "land" once. On HEAD "register" printed once.

## 135. A fragment guard sits on a plate, clear of activation bars (2026-12-24)

A fragment's guard, the `[until ready]` beside a `loop`, `alt`, `opt`, `break`, `par` or
`critical` tab and each operand's guard such as `[declined]` under an `else` / `and`
separator, had no backing and was drawn before the lifelines and activation bars. Across
the seven bundled sequence examples with guards, a dashed lifeline ran through 35 of the
41 guards (in login_sequence the User lifeline through `[password valid]`). In
incident_response_sequence the `break [rate < 1%]` guard started at x 477, on Runbook
bot's lifeline, and that participant's opaque activation bar (x 472-482) was drawn over
it and hid the `[`. In oauth_device_flow `[approval and polling]` crossed the "User
devices" group's left border.

The rule: a guard reads like a message label. It sits on a plate of
`edge_label.background` as wide as its text plus the message label padding
(`MESSAGE_LABEL_PAD`) and one line high, drawn after the lifelines, activation bars and
group boxes, so they run under it. The plate stays inside its frame: in the tab's row it
is half a unit under the frame's top line, under a separator it starts below the dashed
line, and the frame's sides hold it. Where the plate would overlap an activation bar in
the guard's row, the guard starts past that bar's right side with the plate a quarter
unit clear of it, again past any bar it then meets. The layout decides this x (the bars'
heights as far as its walk has reached, a bar still open counting as open to the end)
and carries it on `SeqFragment` (`label_x` for the tab guard, the third field of each
separator), so both renderers read one number; the fragment's header width grows to hold
a shifted guard, its right side moving out. The text stays where it was otherwise: in
the examples only the break guard moves, from x 477 to 486, and no frame or canvas
changes size. draw.io writes the guard cells after the lifeline and bar cells (later
cells draw on top) with `labelBackgroundColor` set to the label background, as message
labels carry it. No option, flag or theme key is added.

Untouched: messages, their labels, notes, frames, separators, keyword tabs, dividers and
every non-sequence diagram; the drawings change only by the plates and the one shifted
guard. Tests: `sequence::tests::a_guard_starts_past_an_activation_bar_in_its_row`
(layout: a loop whose leftmost participant is mid-call puts its guard's plate past that
participant's bar and inside the frame) and
`test_a_fragment_guard_sits_on_a_plate_clear_of_activation_bars` (cli: in SVG each guard
comes after every lifeline and bar, has a backdrop rect just before it that covers its
text, and does not overlap a bar; in draw.io each guard cell comes after the lifeline
and bar cells and has a label background).

## 136. A note's kind colours follow the theme (2026-12-24)

A sequence note with a kind (`info`, `warning`, `error`, `success`, drawn with a leading
ℹ ⚠ ✖ ✔) takes its colours from `sequence.note.kinds`, and a kind the theme does not
list falls back to one built-in light pastel palette (info `#dbeafe` / `#3b82f6` /
`#1e3a8a` as fill / stroke / text, warning `#fef3c7`, error `#fee2e2`, success
`#dcfce7`). No built-in theme listed any kind, so every theme drew those pastels. In
`dark` (canvas `#020617`) an info note was a `#dbeafe` box at 16.5:1 against the canvas,
beside plain notes in dark olive (`#3f3a1c`); `mono-dark` did the same on `#0a0a0a`. In
`mono-light` and `mono-dark`, whose premise is that meaning survives without colour,
kind notes were blue, yellow, red and green.

The rule: every built-in theme gives each note kind colours of its own mode. `dark`
lists dark fills of each hue, the text at 10.3-12.3:1 on its fill and every fill at
luminance about 0.02 (1.25-1.38:1 against the canvas, as a plain note sits):

| kind    | fill      | stroke    | text      |
|---------|-----------|-----------|-----------|
| info    | `#172554` | `#3b82f6` | `#bfdbfe` |
| warning | `#422006` | `#d97706` | `#fde68a` |
| error   | `#450a0a` | `#dc2626` | `#fecaca` |
| success | `#052e16` | `#16a34a` | `#bbf7d0` |

`mono-light` gives all four kinds its plain note's colours (`#f5f5f5` / `#525252` /
`#0a0a0a`) and `mono-dark` its own (`#171717` / `#a3a3a3` / `#fafafa`), listing all
four so none is inherited from mono-light; the leading mark carries the kind. The change
is in the theme files only; `SeqNoteStyle::colours` is unchanged. No option, flag or
theme key is added.

Untouched: `light` and `classic` list no kinds and keep the built-in palette, so their
drawings do not change, nor does any bundled example (none uses a dark or mono theme).
Plain notes keep their colours in every theme. A custom theme that lists kinds gets what
it lists; one that lists none still gets the built-in palette, and one extending `dark`
or a mono theme inherits that theme's kinds. Tests:
`theme::tests::every_theme_gives_note_kinds_colours_of_its_own_mode` (core: for every
built-in theme and kind the text reaches 4.5:1 on the fill, the fill's luminance is
below 0.179 exactly when the theme is dark, and in themes with `custom_colors: false`
fill, stroke and text are greys) and `test_a_notes_kind_colours_follow_the_theme` (cli:
an info and an error note under `--theme dark` and `--theme mono-light`, in SVG and
draw.io, are filled `#172554` / `#450a0a` and `#f5f5f5`, never the pastels).

## 150. A bus's dot stands on its trunk's turn, not a jog short of it (2026-12-24)

Section 64 seats a bus's members on a rung line a clearance and a lane past the
border, and the trunk's leg runs on at least a lane beyond it before it turns to the
shared node. When a member's rung leaves the dot on the line the trunk's turned leg
runs on, the two parallel lines stand that far apart. The lineup's moves then slide
the trunk's turned leg (its end onto a face's middle, section 70) and only stretch the
leg the dot sits on, so the gap can shrink to a few pixels: on the diagram-types
branch, observability's "query" fan-out from grafana rose at x 1295 to the dot, stepped
7 px aside, and Tempo's branch carried on up at x 1288.

Last in the lineup, a meeting point that stands less than a jog (24 px) short of its
trunk's turn moves onto the turn, along the leg it sits on, when a member's rung
leaves it on the side away from the leg the trunk turns into (so rung and turned leg
are one line through the dot). Every member there moves its end with it: a rung moves
across and the leg before it stretches, keeping its direction and at least a jog
(the lineup's `move_end`); a member riding the trunk's leg to the dot rides on. No
member may meet the point from the side the trunk turns to (it would run over the
turned leg). The move keeps the lineup's clearances and judge: no defect count rises
and labels keep their air. A rung a jog or more short of the turn reads as a bend of
its own (plugin system's inheritance trunk turns 81 px past its dot) and stays.

Measured over the bundled drawings: every output is byte-identical (none has a dot a
jog short of its trunk's turn). On the diagram-types branch only observability changes:
the trunk, the dot and Tempo's branch share x 1295. Test:
`lineup::tests::a_bus_point_a_jog_short_of_the_trunks_turn_moves_onto_it`
(rdg-render-core).

## 200. Charts are drawn from a scene, not a graph (2026-12-23)

A bar chart has no nodes, arrows or groups, so nothing in the graph pipeline (build,
layout passes, routing, review) has anything to do. A chart payload (`diagram_type:
bar`, alias `column`) is read by its own schema (`ChartPayload`), checked with field
paths (`series[1].values`, `y.min`), laid out by `rdg-chart` straight into a scene of
primitives in canvas pixels (rects with per-corner radii, lines, polylines, paths,
circles, text, each with a role, a series index and a name), and the two writers
encode the scene: SVG one element per primitive, draw.io one ungrouped cell per
primitive (`chart-<n>`), lines as free edges with no arrows, filled paths as stencils.
Every colour, size and gap comes from the theme's `chart:` block (palette, axis, grid,
bar, value label, legend, hatch), so a theme restyles charts as it restyles diagrams.
The header is the graph kinds' own: title and description in their fonts, the legend
two units under them, the rule a unit and a half under the band and the plot three
units under the rule, with the same margins. A title wider than the plot widens the
canvas instead of being clipped. Graph kinds are untouched: the CLI branches to the
chart pipeline right after reading the YAML, when its `diagram_type` is a chart kind.

Measured over the 54 harness drawings: every graph-kind file byte-identical, every
.drawio parses; three chart examples added (quarterly revenue, cloud costs, language
popularity). Test: `the_header_matches_the_graph_kinds` (rdg-chart),
`test_bar_chart_renders_to_svg_and_drawio` (cli).

## 201. A bar starts at zero and fills its band (2026-12-23, widths 2026-12-24)

A bar's length is its value, so the value axis always holds zero: the domain is the
data's extent widened to zero and made round (d3's `nice`, about one tick per 40 px of
a vertical plot or 80 px of a horizontal one), and a `y.min` above zero or `y.max`
below it is an error, not a clipped bar. One 1 px baseline in the axis colour sits at
zero over the bars; negative bars grow down (or left), and in a stack the negatives
stack below zero on their own (d3's diverging offset), series one nearest the
baseline. The band sets a bar's thickness: a bar, or a band's group of bars, fills its
category's band less `bar.padding` (0.2 between bands, half that at the ends), so a
single bar is 80 % of its band, as in Vega-Lite (`barBandPaddingInner` 0.1, nested
bands 0.2) and Observable Plot (band `padding` 0.1). Grouped bars share the group's
width, parted by the 2 px surface gap that also parts stack segments. A bar is never
thicker than `bar.max_thickness`, 128 px, a guard against slabs only: on the default
640 px plot a single bar reaches 128 px at four categories (a 160 px band), so the cap
binds at three or fewer and never for typical counts. A horizontal chart's band runs
down: its plot is the theme's plot height, taller only where a bar would be thinner
than a line of its label text, so long lists stay legible. Only a bar's data end is
rounded (4 px, or half a thinner bar), the end at zero stays square.
Gridlines run along the value axis only; the category axis has labels and no ticks.
The label gutter is the widest label plus its padding and no wider: an axis title above
the labels starts at their left edge and reaches right over the plot.
When the widest category label is wider than its column, the chart is drawn
horizontally instead (and says so): labels right-aligned left of the bars, never
rotated. Value labels sit just past a bar's end in the text colour, inside a stack
segment only when they fit with padding, in the fill's more legible ink.

Measured on the examples: quarterly revenue's two regions are 63 px bars, 2 px apart,
filling 128 px of each 160 px band (24 px bars before: half of each band was gap);
cloud costs' stacks are 85 px in 107 px bands (24 px before), the credits stacking 2 px
gaps apart below the 0 line on a [−10K, 40K] axis; language popularity's longest label
(25 characters, 165 px) is wider than its 57 px column, so it turns horizontal: nine
32 px bars in 40 px bands of a 360 px plot (24 px in 270 px before), sorted largest
first, each labelled. Test: `a_bar_fills_most_of_its_band` (four categories on 640 px:
each bar at least 70 % of its band; the 24 px cap gave 15 %),
`two_categories_are_capped_not_slabs`,
`bars_grow_from_the_zero_baseline_and_are_never_fat`,
`stack_segments_are_contiguous_with_the_gap_and_negatives_stack_below`,
`long_category_labels_turn_the_chart_horizontal`,
`the_gutter_is_the_widest_tick_label_plus_its_padding` (rdg-chart).

## 202. A line is named at its end, and an area stands on zero (2026-12-24)

Lines and areas show change over a continuous x, so they share one layout
(`diagram_type: line` and `area`, `rdg-chart`'s `line.rs`) and differ only where their
marks do. The x axis follows the data: ISO dates (`2026`, `2026-03`, `2026-03-02`,
`2026-03-02T14:30`) make a time axis, plain numbers a linear one, anything else evenly
spaced points (d3's `scalePoint`, half a step of air at each end); `categories` +
`values` or per-series `points: [[x, y], ...]` give the positions. A time axis takes
d3-time's tick ladder (1 s up to 1 year, the step nearest the span over the tick
count by ratio, weeks starting on Monday) but never finer than the data (monthly
data takes no weekly ticks), and its labels are one line each: the tick's own unit
(`Apr`, `Jan 12`, `14:00`), with the coarser unit added at the first tick and where it
changes (`Jan 2024`, `Apr`, `Jul`, `Oct`, `Jan 2025`). When the data starts at most half
a tick step past a tick of the chosen interval, the axis starts on that tick, so the first
period is named: weekly data from Monday 5 January starts a monthly axis at 1 January,
labelled `Jan 2026`, where it used to start at the first point and name February first.
The far end stays at the last point, where the names stand. Gantt charts and timelines
share the ticker but already widen both ends to kept ticks (`nice`), so the rule changes
nothing there. A time or number axis gets tick
marks and no vertical gridlines; gridlines run along the value axis only. Lines are
2 px with round joins and caps, straight between points (no smoothing, which invents
values), and a `null` breaks the line instead of bridging it; a point alone between
gaps still shows, as a marker. Markers (radius 4, a 2 px surface ring) show when every
series has at most 12 points. A line's value axis is the data's extent made round and
need not hold zero (a latency line between 450 and 810 ms should use the height); an
area's length is its value, so its axis holds zero and `y.min` above it is an error,
like a bar's. An unstacked area is its line over a 10 % fill of its colour down to
zero; stacked areas are opaque bands parted by a 2 px surface line, series one at the
bottom, and `stack: percent` stacks each x to 100 %.

With two to four named series the names replace the legend: each stands right of the
last x, a short key in the series colour then the name in the text colour, at the
height its line ends (the middle of its band when stacked). Names that would collide
are moved as little as possible while keeping their order and one line height plus
2 px apart: least squares under order constraints, solved by pool-adjacent-violators
on `wanted[i] − i·gap` (`labels::spread`, shared by every chart kind), then shifted as
one run inside the plot. A name moved by more than half its height, or a line that
ends before the last x, gets a thin leader back to its end. With more than four
series, or when the names cannot fit the plot's height, a legend names them instead
(the second case with a note). A ninth series is an error: fold the rest into "Other". draw.io
receives every line as a free polyline edge with no arrows and square corners, and
every band as a filled stencil shape in the cell's own coordinates, so both are
editable.

Measured on the examples: the latency chart's three percentiles end at 452, 255 and
118 ms, apart enough that no name moves and no leader is drawn; each line breaks at
the missing week of Feb 16; its 16 weekly points over 15 weeks take monthly ticks
because weekly labels do not fit 644 px, and the axis starts on 1 January, four days
before the first point, so the ticks read `Jan 2026`, `Feb`, `Mar`, `Apr`. The traffic
chart starts on a quarter already and does not move. The traffic chart's
24 months take quarterly ticks with the year at each January, four opaque bands from
zero to 17.8 B parted by three surface lines, and names at each band's middle. Plots
keep the theme's 644 × 360 size (1.8 : 1). Every existing harness drawing is
byte-identical. Test: `spans_of_hours_take_d3s_hour_and_minute_steps`,
`spans_of_days_take_days_and_monday_weeks`, `spans_of_months_and_years`,
`ticks_are_never_finer_than_the_data`, `labels_name_the_coarser_unit_where_it_changes`,
`a_start_just_past_a_tick_moves_onto_it` (time; now
`a_start_is_just_past_a_tick_up_to_half_a_step`, section 445), `colliding_labels_share_the_move_and_keep_their_order` (labels),
`a_null_breaks_the_line`, `a_line_need_not_hold_zero_but_an_area_must`,
`stacked_bands_are_contiguous_and_percent_fills_the_plot`,
`end_labels_keep_their_order_apart_and_lead_back_when_moved`,
`a_time_axis_starts_on_the_tick_just_before_its_data` (line; now
`a_time_axis_runs_from_its_first_point_to_its_last_and_names_the_first_month`, section 445),
`test_line_and_area_charts_render_to_svg_and_drawio` (cli).

Since section 445 the axis no longer moves back to the tick before its data: the plot
runs from the first point to the last, and the left edge names the first point's period
with no tick mark.

Sources: d3-time and d3-scale `scaleTime` (the tick interval ladder and multi-scale
format); d3-scale `scalePoint`; Barlow, Bartholomew, Bremner and Brunk, *Statistical
Inference under Order Restrictions* (1972), for pool-adjacent-violators; Cleveland,
*The Elements of Graphing Data* (1985), and Tufte on direct labelling over legends.

## 203. A pie starts at twelve, runs largest first, and names every slice (2026-12-24)

A pie (`diagram_type: pie`, or `donut` with a hole) shows the parts of one whole, so
its slices start at 12 o'clock and run clockwise, largest first (`sort: none` keeps the
author's order), with "Other" always last in the theme's neutral grey (`chart.other`),
never a palette colour. Readers judge slices by arc and area, not angle (Skau and
Kosara 2016), so the order makes the ranking free and the grey keeps the catch-all from
reading as one more cause. Colours follow the slice, not its rank: the kept slices take
palette slots in author order, so re-sorting never repaints them. Values must be 0 or
more (a negative is an error at its field path; a zero slice draws nothing). Past six
slices the chart warns and suggests `other: 5` or a bar chart; `other: N` keeps the N
largest and folds the rest into "Other"; past the palette's 8 colours the fold happens
by itself and the report says so. Slices are parted by a 2 px separator drawn as the
wedge's own stroke in the background colour; a donut's hole is 0.6 of its radius
(thin rings read worse, Kosara and Skau 2016) and holds the total, large, in the title
colour, with an optional `center_label` under it in the description colour, shrunk or
left off (with a note) when it is wider than the hole.
Every slice is labelled with its name and a whole percent; the percents add up to 100
by the largest-remainder method, and a slice that rounds to nothing says `<1%`. A label
goes inside its wedge only when its box, padded, lies within the wedge (tried from the
middle of the band outward) and its ink (white or near-black, whichever contrasts more)
reaches 4.5:1 on an unhatched fill; otherwise it goes outside: a leader leaves the arc
at the slice's middle, bends once outside the circle the elbow reaches, and runs level
to a label column on its side. The outside labels of each side are stacked a line
apart by isotonic regression (`labels::spread`, pool adjacent violators on
`wanted[i] - i·gap`), so they keep their order and never overlap. With every slice
named there is no legend (`labels: false` draws one instead). In draw.io each slice is
the native `mxgraph.basic.pie` or `partConcEllipse` shape (`startAngle`/`endAngle` in
turns clockwise from 12 o'clock, read from draw.io's `mxBasic.js`: `x = rx + sin(a)·rx`,
`y = ry − cos(a)·ry`; `arcWidth` the ring's share of the radius), so a slice stays
editable; a whole disc or ring is an `ellipse` or `mxgraph.basic.donut`. The SVG
writer draws exact arcs.

Measured on the examples: cloud spend's five services run 53, 23, 13, 7 and 4 % from
12 o'clock; its 48 px ring is narrower than every label, so all five sit outside on
leaders, Licences and Support pushed apart at the top left from the 13 px their
slices' middles give to 16.85 px (a line and 2 px), and the hole holds
`$91.4K` over "per month". Incident causes' eight causes with `other: 4` become 40, 22,
12, 9 and an "Other" of 17 % (raw shares 39.6, 21.9, 12.5, 9.4, 16.7 round up where the
remainders are largest); the three wide slices are labelled inside, Capacity and
Dependency outage outside on the left. Test: `slices_turn_once_clockwise_from_twelve_o_clock`,
`largest_first_other_last_and_colours_follow_the_slice`,
`other_folds_the_tail_and_the_palette_forces_a_fold`,
`largest_remainder_percents_add_up_to_one_hundred`,
`a_donut_ring_is_six_tenths_and_holds_the_total`,
`every_slice_is_labelled_and_outside_labels_never_overlap` (rdg-chart),
`a_crowded_pair_shares_the_shortfall` (labels), `test_donut_chart_renders_to_svg_and_drawio` (cli).

## 204. A gantt task starts when the last task it waits for ends (2026-12-24)

A gantt chart (`diagram_type: gantt`) is a plan, so its dates are derived, not typed
twice: a task starts at its `start` or else when the last of its `after` tasks ends
(finish to start, the only link kind, as in Mermaid's `after`), and ends at its `end`
or after its `duration` (`<n>h`, `<n>d`, `<n>w`; a day is a calendar day, weekends
included, and decimals work: `0.5h`). Moving one task moves every task after it.
Dates are ISO (`2026-03-02`, or `2026-03-02T22:30` for a plan within a day), never a
declared `dateFormat`, the source of most Mermaid gantt bugs (#7026, #8055, #5231);
`today:` is read from the YAML, never from the clock, so a render is reproducible. An
id defaults to the label, slugged (`Write spec` is `write-spec`). Every inconsistency is
an error at its path: no `start` and no `after`, an unknown `after` id (with the
nearest id as a hint), a dependency cycle (named, `a → c → b → a`, found by a depth-first
walk), an end before the start, or `end` and `duration` together. A task that starts
before a task it follows ends only warns; a task of no length is drawn as a milestone.
More sections than the palette's 8 colours is an error. Sections come from `sections:`
(named groups) or from one flat `tasks:` list whose tasks name their `section`.

The drawing is the convention of planning tools: the time axis runs along the top over
the plan's span widened to whole ticks (`time::nice`, the shared time scale extended
in place: line and area output is unchanged), at the d3 tick interval whose labels fit
their spacing. When a coarser unit's boundary falls inside the span the axis takes two
tiers: the lower names each tick by its own part (`Mar 9`, `03:00`), the upper names
each month (or day, over hours) at its left where the name fits its span, the year
once and where it changes, with a hairline at each boundary; a span inside one month
keeps one tier. Hairline gridlines run down from each lower tick. One row per task
(`chart.gantt.row_height`), each section led by a row with its name in bold at the left
of the label column and its tasks' names right-aligned against the chart; every other
section sits on a tinted band (`band`) that spans the column and the chart, and
`weekends: true` shades Saturdays and Sundays (`weekend`). A bar is 0.6 of its row
(`bar`), rounded, in its section's colour; progress draws the whole bar pale (the fill
at `remainder` opacity) and the done part solid over it, the percent left to the
tooltip. A milestone is a diamond of bar height in primary ink at its date, with that
date (`Apr 24`, or `03:30` on an hour axis) right of it; its name is in the column like
every task's. A dependency is an orthogonal elbow in the muted arrow colour, 1 px, with
a 5 px head, tried in this order and taking the first route that touches no other
bar, diamond or milestone date: onto a milestone that falls within the predecessor's
span, straight down to its top corner (since section 440 only where that drop leaves the
flat of the bar's edge and is 13 px or longer; else down and right into the diamond's left
corner); to a successor that starts later, right along
the predecessor's row and down onto the successor 8 px in from its start (`arrow_stub`);
to one that starts at the end, down from 8 px inside the predecessor's end and right
into the successor's start; otherwise down into the gap under the predecessor's row,
back left, down and right into the start (a successor starting no later than the way
down, a milestone followed by a task on the same date). Every bar, diamond and
milestone date that is not one of the arrow's two ends counts, in every row the route
passes, not only the rows of its ends. When all four cross something, the arrow
detours through the gaps between rows: down from the predecessor's end into the gap
past its row, along that gap to a column one to three stubs left of a blocking box's
start or right of its end (inside the plot), down that column to the gap before the
successor's row, along it and into the start; the shortest such detour wins that
crosses nothing and runs along no arrow already drawn (two arrows sharing a column
read as one). Only when no route is clear does the arrow take the one with the fewest
crossings, and a surface-coloured line `arrow_halo` (2 px) wider each side lies under
each piece where it crosses. In draw.io a bar is a rect
vertex, a milestone a `rhombus` vertex and each arrow a real `orthogonalEdgeStyle` edge
from its predecessor's cell to its successor's, with fixed exit and entry points and
the elbow as waypoints, so moving a bar in draw.io keeps its links. The today line is
dashed in the reference style over the rows, with "Today" above the axis; a `today`
outside the plan warns and draws nothing.

Measured on the examples: the product launch's 12 tasks in 3 sections span Mar 2 to Apr
27, weekly ticks on Mondays under "Mar 2026" and "Apr"; its 12 dependencies are 9
elbows, 2 straight drops onto milestones (QA to Beta, the listing to the launch), one
step back (the beta to the store listing, which starts the same day) and one detour:
visual design to the app ran straight down through the Public API bar in the first cut
(every plain route crossed it and the fallback took the first), and now runs left
along the gap under its row to a column two stubs before the API bar's start (one stub
would run along the arrow into the API), down, and in. No arrow crosses a bar it does
not connect in either example (checked on the SVG). The migration
plan's 8 tasks run 22:00 to 05:30 on an hour axis from 22:00 to 06:00 under "May 16,
2026" and "May 17"; its two milestones each lead into a task on the same minute by a
step back. Test: `after_starts_at_the_latest_end_it_waits_for`,
`durations_read_hours_days_and_weeks`, `a_cycle_is_named_and_unknown_ids_get_a_hint`,
`a_milestone_is_a_diamond_of_bar_height_at_its_date`,
`an_arrow_runs_from_the_predecessors_end_to_the_successors_start`,
`no_label_overlaps_a_bar`, `output_is_the_same_on_every_run_and_today_is_only_what_the_yaml_says`,
`a_two_month_plan_has_two_tiers_and_an_hour_plan_hour_ticks`,
`an_arrow_blocked_on_every_plain_route_detours_through_the_gaps`,
`with_no_clear_route_an_arrow_takes_the_fewest_crossings`,
`progress_draws_the_done_part_solid_over_a_pale_bar` (rdg-chart),
`nice_widens_to_kept_boundaries` (time), `a_diamond_is_a_polygon_and_an_arrow_ends_in_a_head`
(svg), `a_dependency_arrow_is_an_edge_attached_to_its_bars` (drawio),
`gantt_and_timeline_payloads_parse` (schema), `test_gantt_chart_renders_to_svg_and_drawio`,
`test_gantt_chart_errors_name_the_cycle_and_the_unknown_id` (cli).

## 205. A timeline's labels climb a level rather than overlap (2026-12-24)

A timeline (`diagram_type: timeline`) puts dated `events` on one proportional time axis
(the shared time scale, its domain widened to whole ticks so every date lies on it); a
linear, chronological layout is the most common and the most readable of the timeline
designs Brehmer et al. surveyed (Timelines Revisited, 2017). A point event is a dot
(`dot_radius` 5, ringed in the canvas colour) with a stem to its label: the date in the
muted colour, the label, then `detail` muted and wrapped (`wrap`). Dates print at the
precision they were written, read from the text, since `2022-01` and `2022` are the same
instant: `2019`, `Jun 2019`, `Mar 14, 2021`, and a time of day names its date only at
the first event and where the date changes (`Mar 14 02:05`, then `02:11`). A period (an
event with `end`) is a rounded bar from its date to its end on a lane of its own,
lanes packed first fit, its label beneath it and its dates sharing their context
(`Jan – Sep 2022`, `02:10 – 02:52`). Sections take palette slots in order of first
mention; two or more take a legend, and an event of no section beside named ones is the
neutral grey.

Across (the default), periods take lanes under the axis's tick labels, a period's
detail wrapped to its bar's width (no narrower than its date and label), so the dots
beside it can still stand below the axis. Each label is a flag: the stem at the date,
the text just right of it. Right to left, a flag takes on each side the level above
every placed label it would cover (its own box and the label spacing), so no two labels
on a level overlap and no stem, rising to its own level, crosses a lower label; it goes
to the side where that level is lower, alternating on a tie, and above wherever a stem
below would cross a period's bar or label. A tick label a stem below would meet
steps aside instead (section 229; since section 450 the label stays on its tick and the
event's flag goes above the axis). Down (`direction: vertical`), the axis runs
down the left with its tick labels left of it, periods on lanes right of it, and every
label stands in one column right of the lanes, as near its date as the others allow:
isotonic regression on the targets less the heights above them (`labels::spread` with
no gap), clipped so the first name is no higher than the axis's top (for ascending
targets the clipped free fit is the bounded one, so the later labels stay where they
were); a period's label may stand anywhere along its bar (section 229). The axis is
at least the plot's height, or the labels' total height when that is more, and then
grows (2 % a step, the scale staying linear: time is the data) until every name sits
within one text line of its date, up to `stretch` (1.5) plot heights; where the cap
comes first, the long empty stretches are cut out behind a marked break and the axis
grown again (section 229); past that the spread does the rest, and the leaders carry
the labels that stray. A
moved label's leader runs level from its dot past the lanes, then slants to the label,
running across at least half the longest stray (never less than `stem`), so every
slant of the fan is gentle enough to follow and the column moves right by that run. Leaders are drawn over the period bars they
cross (a dot's leader must pass the lanes between the axis and the column) and under
the dots.

Measured on the examples: the project history's 12 events (10 points, 2 periods) stand
6 above the axis on 5 levels and 4 below on 3; strict alternation with every dot near a
period forced above (the first cut) stacked 8 levels above. The Rust rewrite's detail wraps to its
80 px bar in two lines. The incident's 9 events run 02:05 to 03:20 down the page. At the
plot's height (the first cut) the labels between 02:09 and 02:52 drifted down in a
block, "02:31" about 140 px and "02:52" about 85 px below their dots. A cap of 3 plot
heights grew the axis to 1080 px and the page to 1262 px (02:09 and 02:10 are a minute
apart, too close for any length under the cap) for labels within 50 px of their dots,
with 14 px slants too steep to follow; at 1.5 the axis is 540 px and the page 722 px,
the labels stray up to 127 px and the seven slants run 64 px across, a fan of parallel
leaders that reads as clearly. Caps of 1 and 2 were rendered too: at 1 the ticks crowd
the period bar, at 2 the page is 900 px for strays a third shorter. Test:
`flags_alternate_then_climb_over_what_they_would_cover`,
`labels_never_overlap_and_stems_never_cross_them` (20 random sets, fixed seed),
`a_period_bar_spans_exactly_its_dates`, `vertical_and_horizontal_give_the_same_order`,
`the_domain_holds_every_date`, `times_of_day_name_their_date_once`,
`down_the_axis_grows_until_each_name_is_within_a_line_of_its_date`,
`labels_that_stray_far_keep_a_short_axis_and_leaders_that_slant_gently` (rdg-chart),
`test_timeline_renders_to_svg_and_drawio_across_and_down` (cli). Section 229 changed
the incident's picture: its labels now stray at most 38 px, on the same 722 px page.

## 206. A mindmap is a tidy tree, split by leaves and coloured by branch (2026-12-24)

A mindmap (`diagram_type: mindmap`) is a central topic and its nested `children`,
drawn as a horizontal tidy tree. With `layout: balanced` (the default) the
first-level branches are split in author order, the first ones right and the rest
left, at the cut whose two halves hold the most nearly equal number of leaves (the
right half the larger on a tie; both sides keep a branch); each side reads top to
bottom. `layout: right` puts every branch on the right. A topic's children start
`mindmap.level_gap` past its own outer edge, as XMind and MindNode place them, not in
a column as wide as the widest topic of their level: with columns, one long label
pushed every topic of the next level out, and a short parent reached its children by
a long straight stem (the postmortem's "Root cause" ran about 250 px straight to "Pool
size cut…"). Siblings still start at one x, their parent's edge plus the gap. Each
side is laid out by Reingold and Tilford's rule, made aware of x: a subtree's contour
holds, per level, its vertical extent and how far out it runs, the band of a level
reaching back to the edge its curves leave from; a subtree is packed under its elder
siblings' wherever two levels' bands meet across the page, any level against any
level, since a long sibling can now reach out under a short one's children. The gap is
`sibling_gap` between topics with one parent, `cousin_gap` between deeper topics of
neighbouring subtrees and `branch_gap` between first-level branches; the packing is done from the
top and from the bottom and averaged, so a small subtree between two big ones floats
midway (Walker's and Buchheim's improvement, here by the symmetric average), and a
parent's branch point (a box's middle, an underline) is centred on its first and last
child's. A lone child is the exception: centred, it sat on its parent's line, its
underline running on from the parent's so the two read as one long label ("Validate pool
settings in CI Owner Payments team"). It hangs from that line instead, its top on it, so
its branch bends down across the level gap like any sibling's and the parent's line
visibly ends before the child's begins. The root's sides keep the centring: a box joined
to a box reads as two topics either way. The cost is the contours' squared
length per packing, levels times levels for each pair of neighbouring subtrees. A level's
band is the union of its topics' spans, so it can hold two subtrees further apart than
their topics alone would need; it never lets them meet.

The root is a pill in the theme's primary text ink with the more legible of the value
label inks on it. First-level branches take the palette's slots in order (at most as
many branches as slots, 8; more is an error asking for a shared topic), and every
descendant inherits its branch's colour, so a branch reads as one hue (Buzan; Mermaid
#5156). A first-level topic is bold text on a `tint` share of its colour over the
canvas; a deeper topic is plain text standing on an underline in its colour,
markmap-style, so the map needs no boxes; text is always in the text ink. Branches are
curves from a parent's edge (a box's side middle, an underline's end) to the child's
start, their slope at the middle a cubic S-curve's, 3, 2 and 1.5 px wide into levels 1,
2 and 3+ (`stroke_widths`), the underline as wide as the branch into it and as long as
its own label. A branch leaves its parent's edge and bends at once; since the band of
the children's level reaches back over that gap, no sibling's label lies in a curve's
way. A label wider than `wrap_width` goes on two lines,
broken at the space that balances them (the first line the longer on a tie); nothing
is clipped. A map more than 4 levels deep warns.

In draw.io a topic is one cell (a rounded filled box, or a `partialRectangle` with only
its bottom border), and a branch is a `curved=1` edge with no arrows attached to its two
topics by fixed exit and entry points, so dragging a topic keeps its branches on it;
the SVG draws each branch with the same quadratic pieces draw.io draws through the
waypoints, so the two outputs agree.

Measured on the examples: the launch plan's five branches hold 5, 4, 2, 2 and 2
leaves; the cut after two puts 9 right and 6 left (the next cut, 11 against 4, is
worse), and no two of its 24 topics' boxes meet. The postmortem (`layout: right`) puts
its four branches one under another, each branch point centred on its children's, with long
causes on two lines; every child starts 44 px past its own parent, so "Pool size cut…"
sits a gap from "Root cause" and hangs below its middle, "Owner Payments team" a gap
from "Validate pool settings in CI" and below its underline, each on a bent branch, and "Alerts" stands on an underline as long as its word, its sub-topics pushing
"Canary ran at 1% traffic" below them because that label reaches out under them. Sources: Reingold & Tilford (1981), "Tidier Drawings of Trees";
Walker (1990); Buchheim, Jünger & Leipert (2002); markmap's underlined topics; XMind and
FreeMind's balanced layout; XMind's and MindNode's per-parent child placement. Test: `no_two_topics_overlap`,
`a_child_sits_on_its_parents_side`, `a_child_starts_a_level_gap_past_its_own_parent`,
`the_balanced_split_equalises_leaf_counts`,
`colours_are_inherited_down_a_branch`, `a_parents_branch_point_is_centred_on_its_children`,
`a_lone_child_hangs_from_its_parents_line_on_a_curve`,
`a_long_label_wraps_onto_two_lines` (rdg-chart), `test_mindmap_renders_to_svg_and_drawio`
(cli).

## 207. A scatter reads both axes, and a bubble's area is its size (2026-12-24)

A scatter's points are read against both axes, so both are value axes: each is the
data's extent made round (d3's `nice`, about one tick per 80 px across and per 40 px
down) with no zero pulled in, since a point's position, not a length, carries its
value, and hairline gridlines run both ways. `log: true` makes an axis logarithmic
(any value at or below 0 there is an error naming the point): it ends at the nearest
1-2-5 values outside the data (5 to 1,000 for latencies of 9 to 820 ms, not 1 to
1,000), ticks at powers of ten, with 2× and 5× between them when every one fits the
tick count, and each tick is written in its own precision (0.01, 0.1, 1, 10K); when
only every n-th power is ticked, the top power is moved up to a whole number of strides
so the axis still ends on one. Each axis ends on a tick at the plot's edge: its domain
is made round, then widened to the next round value wherever a mark (its radius and
ring, a bubble's own radius, not the largest's) would run past the edge, and made round
again until every mark fits, since the scale shrinks as the domain grows. The first
cut instead inset the range by the largest mark, which left a tickless strip past the
last gridline on every side (the bubble chart's y ran 14 px below −10).
A point is a dot of `point.radius` (4 px) in its series' colour at 0.85 opacity,
inside a 2 px ring in the surface colour, so overlapping points stay apart. When any
point carries `size` the chart is a bubble chart (every point then needs one): the
area is proportional to the size, the radius `bubble_max`·√(size / max) over a domain
from 0 (28 px for the largest), the largest drawn first so small ones sit on top, at
0.7 opacity; a size legend to the right nests circles for three 1-2-5 reference values
(the largest at or under the maximum, then a quarter and a sixteenth of it), their
labels spread a line and the legend's `gap` apart where small circles' tops crowd (a
line alone set "200" and "50" touching). A scatter keeps to
`point.max_series` (3) series, the palette slots that stay apart in every pair; more is
an error that suggests small multiples or an "Other" series. Point labels (on points
that carry `label`, in the text colour) go right of their point, else left, above or
below, at the first of those that covers no point and no other label; the most hemmed-in
label chooses first, and one with no clear spot is left off and reported (`labels:
false` drops them all; `labels: true` also tries the diagonals and spots further out,
with a leader). `trend: true` adds a dashed least-squares line per series (in the axes'
own units, so a log axis fits a power law), clipped to the plot.
Points and labels are separate cells in draw.io (points as ellipses with their fill
opacity), so a reader can move a label by hand.

A point is one type for every kind that has points (`PointDef`): `[x, y]` or
`{x, y, label, size, color}`, `x` kept as written and a `null` y read as a gap. A line
reads `x` as a number or an ISO date; a scatter or quadrant reads it as a number, and a
date, a word or a `null` y there is an error naming the field
(`series[0].points[2].x`). A line point's `label`, `size` or `color` is an error, as is
a scatter or quadrant field on any other kind.

Measured on the examples: service latency (14 services, two series, x on a log axis
from 5 to 1,000 ms) places all 14 labels with none left off; the bubble markets chart
(nine segments, 95 to 1,850 $M) draws Enterprise storage at 28 px and Edge compute at
6.3 px (area ratio 19.5, the size ratio), with a 1,000 / 200 / 50 size legend whose
labels stand 21 px apart. Its axes now run −5 to 40 and −10 to 35, each ending on a
gridline (Enterprise storage's 28 px bubble at 31 needs the 35 above it); the latency
chart's error rate runs 0 to 2.6, a tick past payments' 2.4. Test:
`both_axes_are_nice_with_no_forced_zero`, `a_log_axis_ticks_at_powers_of_ten`,
`each_axis_ends_on_a_tick_with_every_mark_inside`,
`size_legend_labels_stand_a_line_and_a_gap_apart`,
`bubble_area_is_proportional_to_size`, `points_are_translucent_dots_in_a_surface_ring`,
`placed_labels_never_overlap_points_or_each_other` (40 rounds of up to 44 random
points, a fixed seed, both placement modes), `a_label_tries_right_then_left_then_above`,
`a_trend_line_follows_least_squares` (rdg-chart),
`test_scatter_chart_renders_to_svg_and_drawio` (cli). Sources: Cleveland and McGill
(position on a common scale), Observable Plot's dot mark (r ∝ √value from 0, 30 px
maximum) and the dataviz mark specs (r ≥ 4, a 2 px surface ring, at most three series
for a scatter).

## 208. A quadrant is a square of four named regions, every point labelled (2026-12-24)

A quadrant chart (`diagram_type: quadrant`) sorts items into four regions by two
scores, so the position within the square matters more than the numbers: the plot is
a square of `quadrant.size` (440 px), its axes run over `[min, max]` (0 to 1 unless
given) and carry no numbers unless `ticks: true`; instead each axis has its `low` and
`high` words at its ends and its title in the middle, as in strategy charts (under the
square for x; to its left, right-aligned and never rotated, for y). Two dividers in the
axis colour, 1.5 px, cross at `split` (each axis' middle unless given; a split on or
outside an end is an error). Each quadrant is tinted with a palette slot at 5 %
opacity, so the regions read without competing with the points, and named in muted
text, regular weight, in its outer corner (top names at the top, left names left), out
of the way of points, which cluster toward the middle. Points are drawn as a scatter's
are, and every point is labelled: beside it where there is room (right, left, above,
below, then the diagonals), else up to five line heights further out with a leader;
labels keep off points, other labels, the quadrant names and the dividers, and leaders
off other points, labels and leaders where any such spot is left. The points never
move. A point outside the axes is an error naming it (`points[3].x`) with a hint to
widen the axis; so is a point without a label.

Measured on the example (ten roadmap features): every label sits beside its point with
no leader, none crosses a divider (Usage alerts, 0.38 from a divider at 0.5, takes its
left), and none touches a quadrant name. A stress test of twelve points 9 px apart
labels all twelve with no label over a point or another label, the inner points through
leaders. Test: `the_dividers_cross_at_the_split_on_a_square_plot`,
`every_point_is_labelled_and_no_number_is_shown_by_default`, `ticks_true_shows_numbers`,
`an_out_of_range_point_is_rejected_with_its_path` (rdg-chart),
`test_quadrant_chart_renders_and_rejects_a_point_off_the_square` (cli). Sources:
Mermaid's `quadrantChart` (axis words, four quadrant titles, points in [0, 1]) and the
dataviz design notes (square aspect, muted corner names, faint tints, direct labels with
nudging).

## 209. A heatmap colours each cell by its value, and prints it where it fits (2026-12-24)

A heatmap (`diagram_type: heatmap`) is a matrix: `rows` and `columns` label it, and
`values` holds one list per row, one number per column, `null` for a cell with no
data. Rows and columns keep the author's order (the natural order of weekdays, hours
or regions). Both are bands with no padding (Vega-Lite's `rectBandPaddingInner` 0):
cells are as big as the theme's plot allows, square, at most `heatmap.max_cell`
(56 px), so a small matrix stays compact instead of stretching to the plot. A column
widens past square only to hold its label (and its values), never past an equal share
of the plot's width; a row grows only to hold a line of its label, the plot growing
down for it. Band edges fall on whole pixels and every cell is inset by half of the
2 px surface gap, so cells are parted by the canvas colour and never stroked.
Column labels stand over the matrix and row labels at its left, right-aligned, with
no ticks and no gridlines. Labels never rotate: when the widest column label is wider
than an equal share of the plot, validation warns and asks for shorter labels.

Colour comes from the theme's ramps, mixed in OKLab between their stops (evenly
spaced), so lightness changes evenly along the ramp and never turns back. `scale:
sequential` uses `chart.sequential`, one hue light (low) to dark (high); the dark theme
reverses it, so low values recede into the dark canvas, as the dataviz method asks
("flips anchor in dark"). `scale: diverging` uses `chart.diverging` (low pole, neutral
grey, high pole) with the neutral at `midpoint` (default 0) and a domain symmetric
about it, so equal distances above and below the midpoint get equal colour distances
and the smaller side is not exaggerated. The domain is the data's extent made round
(d3's `nice`; a diverging arm made round on its own), and `min` and `max` replace the
round ends; a value beyond them takes the ramp's end colour and warns. No rainbow is
possible: a ramp is one hue, or two hues through grey.

A value is printed in its cell when `labels` says so: `auto` prints when every cell
is at least `label_min_cell` (24 px) on both sides, there are at most
`label_max_cells` (400) cells, and every value fits with the value label's padding;
`true` prints every value that fits. Text is the theme's near-black or white ink,
whichever contrasts more with the cell, and every cell shares one number format (the
legend's, with as many decimals as the values need). A cell with no data is drawn
empty, outlined by a dashed line in the axis colour, and the legend gains a "No data"
key so the hole is explained.

The legend sits over the matrix, under the header: its title (`legend_title`), a
200 × 10 px gradient bar and up to `legend_ticks` (5) round ticks inside the domain
(the most that d3's `ticks` gives without exceeding five). The first tick label starts
at the title's edge. The bar is cut into one piece per ramp interval, each a two-stop
gradient, so draw.io draws it with its own `gradientColor`/`gradientDirection=east`
cells; the SVG uses one `linearGradient` per piece (since section 439 the SVG draws one bar
with a stop per ramp colour, and each draw.io cell reaches 1 px under the next). In draw.io every cell is a rect
vertex, the empty ones too (no fill, dashed outline).

Mono themes hatch the upper arm of a diverging scale, so the sign does not rest on
the printed values (section 233).

Measured on the examples: deploys by weekday and 3-hour slot is a 7 × 8 matrix of
square 51 px bands (360 px over seven rows, under the 56 px cap; each cell 49 or 50 px inside its gap), its 0–41 deploys on a
0–50 domain with ticks 0, 20 and 40, all 56 values printed, the darkest cells' labels
in white; the latency change by service and region is 7 × 5, its columns 85 px wide
for "eu-central-1", its −31 % to +41 % on a symmetric −50 to 50 domain (ticks −40 to
40), three empty cells outlined and a "No data" key. Sources: Wilkinson & Friendly
(2009), "The History of the Cluster Heat Map"; Vega-Lite's rect heatmap; d3-scale's
`scaleDiverging`; Ottosson (2020), "A perceptual color space for image processing"
(OKLab); the dataviz method's sequential, diverging and in-fill label rules. Test:
`min_midpoint_and_max_take_the_ramp_ends_and_the_neutral`,
`a_diverging_domain_is_symmetric_about_its_midpoint`,
`the_legend_has_three_to_five_round_ticks_and_hugs_the_data`,
`oklab_interpolation_is_monotonic_in_lightness`,
`a_cell_label_flips_to_white_on_a_dark_cell`, `a_null_cell_has_no_fill_and_no_label`,
`a_matrix_of_the_wrong_shape_names_the_row`,
`cells_are_square_and_parted_by_the_surface_gap`,
`column_labels_sit_on_top_and_row_labels_right_aligned_at_the_left`,
`the_legend_is_one_gradient_piece_per_ramp_interval` (now
`the_colour_scale_is_one_bar_with_a_stop_per_ramp_colour`, section 439),
`values_are_left_off_cells_too_small_to_hold_them`,
`column_labels_too_wide_for_the_plot_warn`, `a_dark_theme_starts_the_ramp_from_the_canvas`
(rdg-chart), `test_heatmap_renders_to_svg_and_drawio`,
`test_heatmap_check_prints_valid_and_a_ragged_matrix_fails` (cli).

## 210. A sankey is d3-sankey's layout, its bands as wide as their flows (2026-12-24)

A sankey (`diagram_type: sankey`) draws `links` (`{from, to, value}`) as bands
between node bars, each band as wide as its flow, so the eye reads where a quantity
goes by width alone. The layout is d3-sankey's (`sankey.js`, `align.js`), ported step
for step rather than re-invented, because its output is what readers of sankeys
know and its relaxation is deterministic: a node's value is the larger of what flows
in and what flows out; its depth is its longest path from a source and its height its
longest path to a sink (breadth first, each visit overwriting); its column is the
alignment's: `justify` (the default) keeps a node at its depth but puts every sink
in the last column, `left` is the depth, `right` the last column less the height,
`center` the depth with a source moved to just before its nearest target. One
value-to-pixel scale `ky` serves every column, the smallest of `(plot height −
(n − 1)·py) / Σ value` over the columns, so the most crowded column fills the plot
height and node heights compare across columns; `py` is `chart.sankey.node_padding`
(8 px, or less when a column holds too many nodes for it). Each column is stacked
from the top with `py` gaps and its slack shared out evenly; then six rounds of
relaxation, `alpha = 0.99^i` and `beta = max(1 − alpha, (i + 1)/6)`: right to left,
each node moves `alpha` of the way to the weighted mean of where its bands would run
level to their targets (weight = value × columns spanned), then left to right toward
its sources; after each column the nodes are re-sorted by y and their collisions
resolved from the middle node out and back inside the plot with strength `beta`, so
the last round leaves every pair of a column at least `py` apart. A node's bands are
stacked from its top in the order of their other ends' y (then author order), which
removes the crossings a fixed order would make. Declared `nodes` (a list of ids or
`{id, label, color}`) fix the order within each column, d3's `nodeSort`: relaxation
still moves them, but never past each other (Mermaid's most asked-for sankey fix,
#5684); undeclared nodes follow the declared ones in the order the links name them.
A cycle, including a link to itself, is an error that names the path (`the links
run in a circle: A → B → C → A`), found by a depth-first search in author order; a
declared node no link names is an error with a did-you-mean.

Nodes are bars `chart.sankey.node_width` (24 px) wide with no stroke, in palette
slots by node order, so a node's colour follows it, not its column or rank. Past
the palette's 8 colours, whole columns from the left keep their colours while they
fit and every later column is the neutral `chart.other` grey, with a report note: a
grey column reads as "the endpoints", where grey scattered within a column would
read as a category. Bands are filled ribbons, not thick strokes, so draw.io and the
SVG agree: the band's edges are the two cubic curves of d3's `sankeyLinkHorizontal`
(both control points at the horizontal middle) a band-width apart vertically, its
ends square on the node faces. A band takes its source's colour (`link_color:
target` its target's, `neutral` the grey) at `link_opacity` 0.35, and every band is
drawn beneath the nodes, so crossings show as a darker overlap. Every node is named
with its value (`Signed up 6.2K users`: one SI prefix for the chart, the decimals
each value needs, `units` after it) outside its bar toward the chart's middle, as in
d3's examples: right of the bar in the left half of the columns (the middle column
of an odd count included), left of it in the right half. Labels of one column and
side that would overlap are stacked a line apart by `labels::spread` (isotonic
regression). The columns are `(plot width − node width)/(columns − 1)` apart, or
more when a gap must hold a label wider than it (every label clears the next
column's bars) or two labels facing each other at one height (the right-side label
of the column before and the left-side label of the column after, within a line of
each other). A label that would widen its gap moves inside one of its node's bands
instead, on either side of the node, where the band holds it: the label stays within
the gap at the default spacing, the band's middle drifts so little over the label's
width that the band still holds a line plus `value_label.padding` above and below, no
other band crosses that box, and no label beside a node of the same column and side
comes within a line of it. Among those spots the move that narrows the columns most
goes first, then the one nearest the node's middle, until no move narrows them; the
label sits at the middle of what the band holds, right of the node in an outgoing band
and left of it in an incoming one. A band only lengthens when the columns spread, so a
spot that holds at the default spacing holds at any wider one. Text inside a band takes
`ctx.ink_on` of the band as drawn (its colour at `link_opacity` over the canvas), the
contrast flip heatmap cells use. Only a label that widens a gap moves: a label already
beside its node, even over bands, stays at its node's middle, so a chart whose labels
fit is drawn as before. In draw.io a node is a plain rect vertex and a band a `shape=stencil`
vertex whose box is the band's bounds (the curves' control points lie inside them)
and whose `fillOpacity` is the theme's.

Measured on the examples: the signup funnel's four columns are Site visits, Signed
up, Started trial and the four sinks (Paid, Churned, Never activated, Bounced, in
their declared order); the sinks' column sets `ky` (336 px for 48,000 users, 0.007
px a user), so Bounced's band is 292.6 px and Paid's 7.7 px. Beside their nodes,
Signed up's and Started trial's labels face each other 12.3 px apart, which set the
columns 332.4 px apart (a 1,070 px page); Signed up now sits inside the 43.4 px band it
comes in by from Site visits, right-aligned at its node in near-black ink on the light
blue, and the columns are 207.6 px apart (Never activated's label alone needs 2.3 px
over the default 205.3, its 16 px band too thin to hold it), a 695 px page. Started
trial's own band from Signed up would hold it too, but the two labels would still face
each other there. The cloud cost allocation's labels all fit beside their nodes, so it
is unchanged. Its twelve nodes (a budget, four teams,
seven services) keep colours for the budget and teams and draw the services grey;
the services' column sets `ky` (312 px for $412K); relaxation lifts Product above Data
in the teams' column, since Data's flows run to Storage and Data warehouse near the
bottom. Sources: d3-sankey (Bostock, `src/sankey.js`, `src/align.js`,
`src/sankeyLinkHorizontal.js`); Schmidt (2008), "The Sankey Diagram in Energy and
Material Flow Management"; Riehmann, Hanfler & Froehlich (2005), "Interactive Sankey
Diagrams". Test: `bands_carry_each_nodes_flow_through`,
`a_nodes_height_is_its_value_on_one_scale`,
`columns_follow_the_longest_path_and_the_alignment`, `no_two_nodes_of_a_column_overlap`,
`declared_nodes_keep_their_order`, `a_cycle_is_rejected_with_its_path`,
`a_band_meets_its_nodes_exactly`, `labels_face_the_middle_and_never_overlap`,
`a_label_that_would_widen_its_gap_sits_inside_a_band_that_holds_it`,
`past_the_palette_whole_columns_turn_grey`, `validation_names_the_field` (rdg-chart),
`test_sankey_renders_to_svg_and_drawio`, `test_sankey_cycle_is_rejected_with_its_path`
(cli).

## 211. A treemap is squarified, its cells as big as their values (2026-12-24)

A treemap (`diagram_type: treemap`) draws `items`, a hierarchy written as nested YAML
(a `label` with a `value`, or with `children`), as rectangles whose areas are their
values. It is for a hierarchy and the rough share of each part: area is among the
least accurate encodings (Cleveland & McGill 1984; Heer & Bostock 2010 rank
rectangular area last), so every leaf is printed with its value, and a reader who
must rank values is better served by a bar chart. A parent's value is the sum of its
children's; a parent that also states `value` must match that sum, else validation
fails naming both numbers and the path (`items[1].value`: "`Storage` states 20, but
its children sum to 21"). A leaf needs a value; a negative one is an error, and 0 has
no area, warns and is not drawn. Items are reused mindmap topics (`MindmapNode` with a
`value`), so the two kinds share one nested shape; a `value` on a mindmap topic is an
error.

The plot is the theme's plot size (640 × 360 px), so a treemap keeps the plot's
aspect. Each level is laid out by d3-hierarchy's `treemapSquarify`, ported step for
step: children are sorted largest first (ties keep author order), and rows are laid
along the shorter side of the space left; a row takes the next child while that does
not raise its worst aspect ratio, `max(maxValue/β, β/minValue)` with
`β = sum² · max(dy/dx, dx/dy) / (value · φ)`, φ the golden ratio d3 aims at. A row is
diced across the top when the space is taller than wide, else sliced down its left
side; the last row and each row's last cell end exactly at the space's edge, so
neighbours share an edge bit for bit. On Bruls, Huizing and van Wijk's own example
(6, 6, 4, 3, 2, 2, 1 in a 3 : 2 box) every cell's aspect stays under 3, where slicing
alone makes one 16 times taller than wide. Cells are never stroked: each level is laid
out in its space grown by half the surface gap (2 px), then every box is rounded to
whole pixels and shrunk by half a gap, so neighbours are exactly a gap apart and the
outer cells meet the space's edge.

At most three levels are drawn (`depth`, default all); a cell at the last drawn level
stands for its whole subtree, its value the sum. A parent shows its name, bold, on a
header strip (`chart.treemap.header`, 18 px) over its children, a gap under it; a
block too short for a strip and a strip's height of children gives its whole area to
its children. Top-level items take palette slots in author order (at most the
palette's 8; more is an error asking to fold the rest into one "Other" item) and
every cell below inherits that colour, so colour says which branch a cell belongs to
and never its rank: a top-level header is the colour itself, a deeper header a lighter
shade (`inner_tint`, 0.8 of the colour over the canvas), a leaf a tint (`leaf_tint`,
0.6). In the dark theme the same mix runs toward the dark canvas.

A leaf is labelled at its top-left, inside `padding` (4 px): its name, wrapped at
spaces to the cell's width, then its value with `units`, each value written at its own
size (889, 2,643, 12.3K), in the theme's near-black or white, whichever contrasts more
with the fill. When name and value do not fit, the name alone is tried; when that does
not fit either, the cell is drawn bare and the report counts it ("4 of 15 cells are
too small for a label"); text is never clipped or shrunk. A header's name follows the
same rule. There is no legend while every top-level block shows its name; when one
cannot (its block too short for a strip, or too narrow for its name), a swatch legend
names every top-level item (`legend: true` or `false` overrides). In hatched (mono)
themes a leaf carries its slot's hatch and its label sits on a chip of the plain fill
at its top-left, so the hatch never runs through text.

In draw.io every header and leaf is one rect vertex whose value is its text (lines
joined by `<br>`), so a label is edited in place and moves with its cell; a hatched
leaf is a rect plus its chip. Every cell names its path and value on hover
(`Network › NAT gateway: 6 $K`, the path joined by `›`): in SVG a `<title>` in the
cell's group, in draw.io the cell's `tooltip`, which draw.io keeps on a `UserObject`
wrapping the cell (its text moves to the `label` attribute, the style and geometry stay
on the `mxCell`). A cell too small for its label needs it most, but a labelled cell
gets one too: its label may have dropped the value for room, a header shows its name
alone, and a reader hovering across the chart should not find some cells silent. The
scene carries this as `Scene::tooltips`, on for treemaps only: every chart kind's SVG
already titles its named marks, and turning tooltips on in draw.io for the other
kinds would change every chart file for no complaint.

Measured on the examples: the cloud bill (4 groups, 15 services, 640 $K) names 11
of its 15 leaves, "Data transfer out" wrapped to two lines in the 98 px Network
column; NAT gateways, CloudFront, load balancers and backups are under the width of
their names. Lines of Rust in rdg (3 levels, 4 areas, 11 crates and groups, 43
modules) names 30 of 43 modules and every area and crate. Sources: Bruls, Huizing &
van Wijk (2000), "Squarified Treemaps", *VisSym*, 33–42; d3-hierarchy
`squarify.js`, `dice.js`, `slice.js` (padding by growing and shrinking half a gap,
as `treemap.paddingInner`); Shneiderman (1992), "Tree visualization with tree-maps";
Heer & Bostock (2010), "Crowdsourcing graphical perception"; the dataviz method's
fixed-order categorical colour and in-fill label rules. Test:
`squarified_boxes_are_proportional_and_tile_their_box`,
`squarify_is_no_worse_than_slice_and_dice`, `cells_tile_their_parent_with_no_overlap`,
`labels_never_exceed_their_cell`, `a_leaf_names_itself_and_its_value_at_its_top_left`,
`a_long_name_wraps_at_spaces_in_a_narrow_cell`,
`deeper_cells_inherit_their_top_level_colour`,
`depth_draws_a_parent_as_one_cell_for_its_subtree`,
`a_parent_child_sum_mismatch_names_both_numbers_and_its_path`,
`more_top_level_items_than_colours_is_an_error_asking_for_other`,
`a_block_too_small_for_its_name_brings_a_legend`,
`a_hatched_leaf_keeps_its_text_off_the_hatch`, `a_value_on_a_mindmap_topic_is_an_error`,
`every_cell_names_its_path_and_value_on_hover` (rdg-chart),
`a_named_mark_carries_its_name_as_a_tooltip_when_the_scene_asks` (rdg-render-drawio), `a_treemap_payload_reads_nested_items_with_values` (rdg-schema),
`test_treemap_renders_to_svg_and_drawio`,
`test_treemap_check_prints_valid_and_a_sum_mismatch_fails` (cli).

## 212. A tree is a top-down tidy tree of cards, its wide levels stacked (2026-12-24)

A tree (`diagram_type: tree`, alias `orgchart`) is a hierarchy drawn top-down: an org
chart, a file tree, a breakdown. It is given nested under `root` (the mindmap's node
form, plus a `detail` line), or flat as `people: [{id, label, detail, parent}]`, the
shape an HR export has; `id` defaults to the label, `parent` (or `manager`,
`reports_to`) names an id, and siblings keep list order. A flat list is checked before
anything is drawn, and every fault names the entry: a parent no one has
(`people[4].parent`, with the closest id offered), two entries with no parent ("`CEO`
has no parent, and neither has `CFO` (people[2]): a tree has one top node"), a cycle
reported at its first member ("a cycle: a → c → b → a"), an `id` written twice, or a
parent naming a label several entries share. A tree has exactly one of the two forms.

Each node is a card: its label (bold whenever any card has a detail, so the role reads
as the heading over the name), then its `detail` in the muted text ink and a size
smaller, both centred, wrapped at `tree.wrap_width`, the card at least
`tree.min_width` wide. Cards side by side on one level share that level's tallest
height, so a row lines up (Finance with no detail is as tall as Engineering with one).
The layout is the mindmap's contour packing (section 206) turned on its side:
Reingold and Tilford's rule, each subtree's contour holding per level its horizontal
extent, subtrees packed against their elder siblings at `sibling_gap` (one parent) or
`cousin_gap` (neighbouring subtrees), from both ends and averaged as Walker and
Buchheim do, each parent centred over its first and last child, children
`level_gap` below. Connectors are the org chart's square elbows: down from the
parent's bottom middle to a bus halfway down the gap, along it, down into the child's
top middle; a lone child centred under its parent is one straight drop. They carry no
heads: in a hierarchy the direction is the page's. In SVG a parent's connectors are
one path, each stretch drawn once (section 226).

A wide level is the org chart's problem: twenty people with three or four reports per
manager drew 1,681 px wide, the file tree below 2,970 px, both of them mostly one long
row of leaves. Org-chart tools answer by stacking a manager's individual contributors
in a column under the manager (Visio's and OrgChart's "vertical" child layout), and so
does rdg, by a rule that only decides when: while the tree is wider than
`tree.max_width` (960 px), the level of leaf groups (parents whose two or more
children are all leaves) whose stacking narrows the tree most is stacked, every group
on that level at once so cousins are drawn alike, until the tree fits or no level
narrows it. A stacked group hangs from a trunk `indent` in from its parent's left
edge, each leaf `2 × indent` in, one under another `stack_gap` apart and joined to the
trunk by a short arm into its left middle; its leaves share their widest width, so the
column has one right edge. The report says how many groups were stacked. Stacking
greedily group by group (the first try) stacked three of the org chart's managers and
left Mobile's two reports side by side on another row, which read as a different kind
of team; whole levels fixed it. A tree that still does not fit, because its width is
in levels with no leaf groups, goes on one run of siblings at a time, each hung in a
column off a trunk from the bus (section 222); rdg never reorders a hierarchy. Cards
and their positions are whole pixels, a card's width even, so every connector meets
its card on a pixel.

Colour: one neutral card (`tree.fill`) by default, since the hierarchy, not a
category, is the content. `branch_colors: true` gives each top-level branch a `tint`
share of its palette slot over the canvas, in slot order, inherited by everything
under it, the root staying neutral (at most as many branches as slots; more is an
error naming `branch_colors`); a node's own `color` wins where the theme has
`custom_colors`. Text is always in the text inks. Lines are `tree.line_color`, a
recessive grey, in every theme.

In draw.io every card is one rounded vertex whose value is its label and, in a span
with its own size, colour and weight, its detail, so it is edited in place; every
connector is an `orthogonalEdgeStyle` edge attached to both cards (exit and entry
constraints at the points the elbow leaves and enters, the bus as waypoints), so a
dragged card keeps its links.

Measured on the examples: the engineering org (20 people, 4 levels, branch colours)
stacks 4 groups and draws 848 × 530 px, from 1,681 px side by side; the rdg source
tree (34 nodes, 5 levels) stacks 3 groups and then 2 runs (section 222), and draws
993 × 961 px, from 2,970 px side by side and 1,443 with the leaf groups alone. Sources:
Reingold & Tilford (1981), "Tidier drawings of trees", *IEEE TSE* 7(2); Walker
(1990), "A node-positioning algorithm for general trees", *SP&E* 20(7); Buchheim,
Jünger & Leipert (2002), "Improving Walker's algorithm to run in linear time", *GD
2002*; d3-hierarchy `tree.js`; Microsoft Visio and Lucidchart org-chart layouts
(stacked "vertical" subordinates); the dataviz method's fixed-order categorical
colour and text-ink rules. Test: `no_two_cards_overlap`,
`connectors_are_square_elbows_through_a_bus_halfway_down`,
`a_parent_is_centred_over_its_first_and_last_child`,
`cards_side_by_side_on_a_level_line_up`,
`a_tree_too_wide_stacks_whole_levels_of_leaf_groups`,
`the_flat_list_draws_the_nested_tree`, `a_broken_flat_list_names_the_entry`,
`branch_colours_tint_a_whole_branch_and_text_keeps_its_inks`,
`tree_fields_are_refused_by_the_kinds_that_share_its_nodes` (rdg-chart),
`a_tree_reads_nested_nodes_with_details_or_a_flat_people_list` (rdg-schema),
`a_diamond_is_a_polygon_and_an_arrow_ends_in_a_head` (rdg-render-svg),
`a_tree_card_keeps_its_muted_detail_and_its_elbow_has_no_head` (rdg-render-drawio),
`test_tree_renders_to_svg_and_drawio_and_names_a_broken_entry` (cli).

## 213. A git graph gives each branch a lane, and its labels never meet (2026-12-24)

`diagram_type: gitgraph` draws `commits` in the order written, each its own step
along the time axis (left to right, or top to bottom with `orientation: vertical`).
A commit is a `{branch, from, message, id, tag, type}` map, a plain string (a
message), a `{merge, into, tag}` or a `{cherry_pick: <id>, branch}`. A branch exists
once a commit names it and starts at the head of `from`, by default the branch of the
entry before; an entry with no branch goes on that branch too, as Mermaid's
`checkout` does. Every error names its entry: a merge or `into` of a branch that
does not exist yet (with the closest name as a hint), a merge into itself, a merge
of nothing new (the head is already an ancestor of the target), `from` on a branch
that has started or naming one that has not, a duplicate id, a cherry-pick of an id
no earlier commit has or of a commit already on the branch. More branches than the
palette's eight is an error: colour is the branch's identity and is never cycled.

**Lanes.** Main is lane 0 and slot 0; every later branch takes a palette slot in the
order it starts and the first lane whose branch merged, did nothing since, and
merged strictly before the new branch's start commit, else a new lane. Strictly:
a branch starting at the merge commit itself would leave down the line the merge
came up, so it reads as one branch running through. A lane is never reused while
its branch can still commit, so a lane always holds one line at a time.

**Lines.** A branch-off leaves its parent across the lanes at the parent's time and
turns along the new lane; a merge runs along its lane and turns across at the merge
commit. Each turn is a rounded elbow (`corner`, clamped to half of either leg),
drawn as a `Link` (draw.io's curved edge through waypoints) in the colour of the
branch that moves: the new branch at a branch-off, the merged branch at a merge.
Connectors that would share a run stand side by side (section 454); longer ones are
drawn first, which matters only where lines cross. A merge commit is a ring in its branch's colour;
`highlight` is a square, `reverse` a dot crossed in the surface colour; a
cherry-pick is a thin dashed grey line from the copied commit. In a hatching theme
the greys repeat past slot 4, so those branches' lines are dashed (`hatch_dash`).

**Labels.** A label is the branch's name in a pill tinted from its colour (at the
branch's first commit) and tag pills on one row, with the message under them. Across,
it stands above its dot like a flag, left edge at the dot's right edge, in the band
over its lane (section 447); each band is as
tall as its tallest label and the lanes move apart for it. The commits are then
placed left to right, each at the least x it may take: `commit_gap` past the last,
and a commit where a line turns across lanes `corner + label_gap` past every label in
the bands it crosses. A label keeps `label_spacing` from the previous label or line
in its band and from every other dot of its lane, so it never reads as that dot's
flag, and no dot of its lane sits under it. No label meets another label, a dot
or a line, and each commit takes only the room its label needs (section 221). The
message wraps at `wrap` characters; the id shows only when there
is no message, since seven characters per commit widened the release example by a
third for little. Down, each commit is a row `row_height` tall and the labels stand
in one column right of all lanes, id then message on one line.

In draw.io every commit is a vertex (an ellipse, the merge ring stroked, the
highlight square a rounded rect) and every connector an edge whose `source` and
`target` are those vertices, so dragging a commit drags its lines; labels are text
and pill vertices.

Measured on the examples: the release flow (15 entries, 5 branches, 5 lanes, 3 tags)
is 1327 × 445 px (1511 wide before section 221); no lane is reused because every branch starts before the first
merge. The vertical hotfix example (8 entries, 3 branches, a cherry-pick, a
highlight and a reverse commit) is 3 lanes wide with every label on its row.
Sources: Mermaid gitGraph syntax (`commit id/type/tag`, `branch`, `checkout`,
`merge`, `cherry-pick`, lane order by creation, `parallelCommits` off);
GitKraken's and `git log --graph`'s lane reuse once a branch ends; the dataviz
method's fixed-order categorical colour, 2 px surface rings, and text in text
inks. Test: `errors_name_the_entry`,
`lanes_go_main_first_then_by_start_and_free_once_merged`,
`connectors_join_dots_in_the_colour_of_the_branch_that_moves`,
`labels_meet_no_label_dot_or_connector`,
`every_commit_label_starts_at_one_offset_from_its_dot`,
`pills_stand_over_the_message_so_the_flags_stay_narrow`,
`vertical_runs_time_down_and_lanes_across` (rdg-chart), `git_commits_parse_as_maps_or_plain_messages` (rdg-schema),
`test_gitgraph_chart_renders_and_rejects_a_merge_of_an_unknown_branch` (cli).

## 214. A venn's circles are as big as their sets, and its labels keep to their regions (2026-12-24)

A venn diagram (`diagram_type: venn`) draws two or three `sets` as circles and their
`overlaps` as the regions between them. With a `size` on every set the drawing is
area-proportional, because a reader judges a circle by its area: each radius is
√(size/π), and two circles stand at the distance where their lens has the overlap's
area, found by bisection on the closed-form lens area (it falls as the circles part),
so two sets are exact. Three circles have three distances but seven regions to match,
so they cannot always be exact: as venn.js does, the third circle starts where its two
distances put it, and Nelder–Mead then moves the second and third circles to the least
squared error over every region (the regions found by inclusion–exclusion from the
pair lenses and the three-circle common area, which is the polygon of the crossings
inside all three plus a circular segment per arc). The fit is measured as eulerr's
`diagError`, the largest difference between a region's share of the drawing and its
share of the data; above 1 % the chart says so in a note naming the region, its drawn
size and its wanted size. Sets that share nothing stand apart, and a set wholly inside
another sits halfway between concentric and touching, so no edges meet at a point.
Without sizes the classic drawing is used: equal circles one radius apart (two sets) or
on an equilateral triangle (three). The first set is on the left, the second level
with it on the right, the third below.

Circles are palette fills at `venn.opacity` (25 %; 35 % on dark canvases, where a
quarter of a hue vanishes) in a 2 px ring of the canvas colour, so every edge reads
across the others' fills; in draw.io each is an ellipse vertex with `fillOpacity`, so
it stays editable. A set's name (bold) and size stand outside its circle, on the side
away from the other circles' centre, and turn by 5° steps until they clear every circle
and other label, so a name never lies across an intersection. Every region with items
shows its own count, the part only those sets hold (a pair's size less what all three
share; a set's size less its overlaps), with the overlap's `label` above it, at the
point of the region farthest from every edge for a box of that size (a grid of 80 by
80 over the region's bounds, refined once), in the ink that reads on the blended fill
there. A label that does not fit inside stands outside all circles, as close as it can
to the region, on a leader from the region's pole of inaccessibility. Four or more sets
are an error: an area-proportional venn past three sets is an unsolved problem (and
circles cannot show every overlap), so the hint suggests an UpSet-style bar chart. An
overlap larger than one of its sets, naming an unknown set (with a did-you-mean), or
leaving a region below zero (overlaps that take more than a set holds, a triple larger
than one of its pairs) is an error; so is a size on some sets and not others.

Measured on the examples: two sets (48.2K web and 31.5K app users sharing 12.9K) have a
lens within 0.01 % of its size; three sets (96, 71 and 38 services, pairs 44, 23 and 19,
14 in all three) fit within 1.7 % of the whole, the worst region the 5 services only in
No runbook and No on-call rotation, drawn as 2.7, and the chart notes it. Every region
count of both fits inside its region with no leader. Sources: Frederickson, venn.js
(`distanceFromIntersectArea`, `intersectionArea`, the greedy start and Nelder–Mead
refinement); Wilkinson (2012), "Exact and approximate area-proportional circular Venn
and Euler diagrams", *IEEE TVCG* 18(2), and Larsson's eulerr (`diagError`, region
loss); Micallef & Rodgers (2014), "eulerAPE"; Chow & Ruskey (2004), "Drawing
area-proportional Venn and Euler diagrams"; Lex et al. (2014), "UpSet: Visualization of
Intersecting Sets"; the dataviz rules (translucent fills with a 2 px surface ring,
direct labels in text inks). Test: `the_lens_formula_matches_a_numeric_count`,
`three_circles_share_what_a_grid_count_finds`,
`two_sets_overlap_by_their_size_within_half_a_percent`,
`three_sets_fit_their_overlaps_and_say_when_they_cannot`,
`no_sizes_draws_the_classic_symmetric_venn`,
`circles_are_translucent_palette_fills_in_a_surface_ring`,
`set_names_stay_outside_every_circle_and_region_labels_inside_theirs`,
`a_region_too_small_for_its_label_takes_a_leader`,
`four_sets_are_refused_with_the_reason_and_an_alternative`,
`an_overlap_larger_than_a_set_or_naming_an_unknown_one_is_refused`,
`sizes_that_leave_a_region_below_zero_are_refused` (rdg-chart),
`a_venn_payload_reads_sets_in_long_and_short_form` (rdg-schema),
`test_venn_renders_circles_to_svg_and_drawio_and_refuses_four_sets` (cli).

## 215. A histogram bins raw numbers as d3 does, its bars touching on round edges (2026-12-24)

A histogram (`diagram_type: histogram`) shows how one measure is spread. It takes the
raw numbers, not counts, as one flat `values: [...]` list. `values` is the heatmap's
field (a matrix of rows), so rather than a second field for one list of numbers the
schema reads a flat list as a single row: a heatmap gains nothing it can misread (a
one-row matrix was already legal), a histogram refuses more than one row, and a list
mixing rows and numbers is an error. `null`, `.nan` and `.inf` are errors naming the
item (`values[3]`): a histogram has no "missing" bin.

Bins follow d3-array's `bin()`: the count is Sturges' rule (⌈log₂ n⌉ + 1) unless
`bins` gives one; the domain is niced to that count and the thresholds are the ticks
of the niced domain, so edges land on 1, 2 or 5 times a power of ten and `bins: 10`
may give 8 or 12 (d3's "thresholds are a hint"). When the maximum lands on the last
edge, d3 adds one more step so it is counted, and so does rdg. `bin_width` instead
puts the edges on its multiples, floor(min) to past the max. Each bin holds its lower
edge and not its upper (half-open), the last one closed. Equal values make one bin a
unit wide. More than 200 bins is an error: past that the bars are under a pixel.

The bars are the bar chart's, reused, not copied: one palette slot 0 fill, the 4 px
rounded data end on top, standing on the zero rule. They touch: each bin is exactly
its edges' width on a linear x scale, less the bar `gap` (2 px) as a surface seam, so
an empty bin is a visible hole rather than a narrower gap. The x axis is continuous,
the line chart's ticked axis, with labels on bin edges: every edge when they fit,
else every 2nd, 5th or 10th (round multiples of the bin width), never rotated. The
y axis is the bar chart's value axis on whole counts (no 0.5 ticks) from zero; a
`y.min` above zero is refused as for bars. Counts sit over the bars when there are
12 bins or fewer and every count fits its bar (`labels: true` forces them as far as
they fit, `false` hides them). No legend: one series.

Measured on the example (252 API response times, 54–508 ms): Sturges gives 9, niced
to 10 bins of 50 ms from 50 to 550, drawn 722 × 570 px; the slow tail of cache misses
(12 requests over 380 ms) shows as its own low hump, which a box plot or a mean would
hide. Sources: Sturges (1926), "The choice of a class interval", *JASA* 21(153);
d3-array `bin.js`, `threshold/sturges.js` and `ticks.js`; Wilkinson, *The Grammar of
Graphics* (2005), ch. 7; the dataviz method's 2 px surface gap and rounded data end.
Tests: `sturges_bins_sit_on_round_edges_as_in_d3`,
`a_bin_width_puts_edges_on_its_multiples_half_open`,
`bars_touch_but_for_the_gap_and_stand_on_zero`,
`edge_labels_thin_out_on_round_multiples_and_counts_are_whole`,
`validation_names_the_field` (rdg-chart),
`values_are_rows_or_one_flat_list_and_steps_read_totals` (rdg-schema),
`test_histogram_renders_bins_on_round_edges_and_refuses_rows` (cli).

## 216. A waterfall floats each change from the running total, totals on zero (2026-12-24)

A waterfall (`diagram_type: waterfall`) shows how a total moves from one value to
another: a P&L bridge, an ARR bridge, a headcount plan. It takes `steps: [{label,
value, total}]`. A change is a bar from the running total to the total after it; a
`total: true` step is a bar from zero to the running total. The first step may be a
total with a `value`, the opening balance; a later total's `value` is optional and,
when given, must equal the running sum (else an error naming both numbers, as a
treemap's parent sum is checked). A change without a value is an error.

Colour is polarity, not identity, so it is not taken from the series slots: rises and
falls are the theme's diverging poles (`chart.waterfall.increase`, a blue, and
`decrease`, the accounting red), totals a neutral grey (`total`), since slot 0 is the
same blue as a rise. The pair is diverging, not good/critical: a fall in cost is good
news, so the colours say direction and the signed labels say the rest. Hatched themes
hatch rises and falls in opposite directions and leave totals solid; the mono themes
step the three greys apart. A legend names the kinds drawn.

The value axis, band, gaps and rounded data end are the bar chart's: zero is always
in the extent, so totals are honest lengths, and each bar is rounded at the end it
runs to (the top of a rise, the bottom of a fall). A connector, the axis colour at
the axis width, runs level from each bar's end across the band gap to the next bar's
start, so the eye carries the running total. Each bar is labelled past that same end
(over a rise, under a fall), changes signed with `+` and the true minus `−`, totals
plain, all in one format; a label under the plot pushes the step labels down. Labels
show when every one fits its band step, else none (a note says so). Step labels wrap
at spaces to the bar's width, never rotate; when one word is wider than a bar the
plot widens until it fits, as the bar chart's labels do. A first version wrapped
labels to the band step (the bar plus its padding), which let "Opening ARR" and "New
business" run into each other with one character between them; wrapping to the bar
keeps the padding as air.

Measured on the example (a Q3 ARR bridge, 7 steps from 12,400 to 14,480): 738 ×
591 px, every label on one or two lines. Sources: Ethan Rasiel, *The McKinsey Way*
(1999) on bridge charts; Vega-Lite's waterfall example (running-sum transform, level
rules between bars); IBCS (International Business Communication Standards) SUCCESS
rules for variance colouring; the dataviz method's diverging-pair and status-reserved
rules. Tests: `changes_float_from_the_running_total_and_totals_stand_on_zero`,
`a_connector_joins_each_end_to_the_next_start`,
`every_bar_is_labelled_signed_past_the_end_it_runs_to`,
`long_labels_wrap_at_spaces_and_a_long_word_widens_the_plot`,
`validation_names_the_step` (rdg-chart),
`values_are_rows_or_one_flat_list_and_steps_read_totals` (rdg-schema),
`test_waterfall_renders_signed_steps_and_names_a_wrong_total` (cli).

## 217. A funnel is centred bars as wide as their stages, with both shares (2026-12-24)

A funnel (`diagram_type: funnel`) shows how many reach each stage of a process. It
takes the bar chart's `data:` map (stage: count, in order) or `steps: [{label,
value}]`. Counts are 0 or more and the first above 0 (a share of nothing is
undefined); a stage larger than the one before is a warning, not an error, since
re-entry and late tracking make it real data.

Each stage is a bar centred on one vertical axis, as wide as its count against the
largest stage's (the widest `funnel.width`, 480 px; section 223), in a row of
`funnel.row` (40 px) parted from the next by the bar
`gap` (2 px), corners the bar radius. Bars rather than trapezoids: a trapezoid's
slanted sides draw a narrowing between stages that the data does not have, and its
area overstates every stage but the last; centred bars keep the funnel silhouette
while a stage's width is its count and nothing else. Stages are ordinal, so they
take one hue stepping from dark to light along the theme's sequential ramp
(`funnel.first` 0.9 to `funnel.last` 0.45 of it), the dataviz method's ordinal job,
the lightest step still well off the surface; the dark theme's ramp runs the other
way, light to dark, as its heatmaps do.

A stage's name stands right-aligned left of the widest bar; its count sits in its bar
in the ink that reads on the fill when it fits, else just past the bar's end in the
text ink. One column, `funnel.column_gap` right of the plot and headed "of first ·
of previous", gives each stage's share of the first and of the one before as one
text, `8.9% · 60%`, every row's `·` under the header's (section 223; the first row,
with no stage before it, reads just `100%`): whole percent from 10 %, one decimal
under it, `<0.1%` for a sliver, so a 1.1 % conversion is not rounded to 1 %. No
legend, no axis: every number is written.

Measured on the example (a six-stage signup funnel, 48,200 visitors to 520 paid
accounts): 828 × 407 px (1,010 with two share columns and the 640 px plot); the last
stage is 1.1 % of the first, a 5 px bar with its count beside it. Sources: the dataviz method's ordinal (sequential) colour job and
2 px gap; Few, *Show Me the Numbers* (2012) on bar length against area; Plotly's and
ECharts' funnel series (centred stages, percent of initial and of previous). Tests:
`stages_are_centred_bars_as_wide_as_their_values_a_gap_apart`,
`each_stage_shows_its_value_and_its_shares_of_the_first_and_the_previous`,
`both_shares_share_one_column_their_separators_aligned`,
`validation_names_the_stage` (rdg-chart),
`test_funnel_renders_shares_and_warns_on_a_widening_stage` (cli).

## 218. A radar starts at zero, at twelve, and shows at most three profiles (2026-12-24)

A radar (`diagram_type: radar`) shows the profile of one to three things over 3 to 8
measures that share a scale, so every spoke starts at zero in the centre and the
first runs to 12 o'clock, the rest clockwise in `axes` order. Radial axes are not
aligned and a polygon's area grows with the square of its values, so a radar misleads
more easily than bars (Few 2005; Albo et al. 2016); rdg keeps it to the cases where
the shape is the message. Fewer than 3 axes is an error that suggests a bar chart; a
negative value is an error (a polygon's area means nothing below zero), as are `min`,
a `null` (a hole in the polygon) and a value past the rim; past 8 axes the chart warns
that the shape now depends on the axes' order more than on the data. At most 3 series
(the scatter's limit, the palette slots that stay apart pairwise): more overlaid
polygons stop reading, so the error suggests small multiples.

The grid is concentric polygons, not circles, at the nice ticks of one scale from 0 to
`max` (default: the data's largest value made round, about one ring per
`radar.ring_spacing` of radius), so a value between spokes lies on a straight ring
line as the series' own edges do. Every ring's value is written once, on its ring,
in the gap between two neighbouring spokes that the outlines, dots and names leave
clear (sections 224 and 225), each on a small chip of the surface colour (since section
449: the colour seen behind it, and one chip size per chart) drawn over
the series so the fills never hide a number. A spoke
may carry its own scale (`{name: Cost, max: 9000}`): then the rings mark shares of
each rim, no ring carries a value, every spoke names its rim value in a muted line
under its name, and the report says so.

Each series is one closed path: a 2 px outline in its palette colour over a 15 %
fill (`radar.fill_opacity`; the dataviz method's light area fill), the larger areas
first so a smaller profile lies on top, then a dot (the line kind's marker: radius 4
in a 2 px surface ring) at every value, `markers: false` leaving them off. Two or
more series take the header legend; one takes none. Spoke names sit `radar.label_gap`
outside the rim, anchored away from it by their angle: right of the centre they start
at their point, left of it they end there, at 12 and 6 o'clock they are centred; the
box slides vertically with the angle's cosine, from standing on its point at 12 to
hanging under it at 6, so no name reaches back over the rim. Names wider than
`radar.wrap_width` wrap, and the names on each side are kept a box apart by isotonic
regression (`labels::spread`) when many spokes crowd one side. In draw.io each
polygon and ring is one stencil (fill opacity kept), each spoke a free line, each
name a text cell and each ring value a chip with its text, so all of it edits in place.

Measured on the examples: the database evaluation (2 series, 6 axes, `max: 5`) draws
rings at 1 to 5 and is 598 × 544 px; the service maturity scorecard (1 series, 7
axes, values up to 90) nices its rim to 100 with rings every 20, has no legend and is
564 × 495 px. Sources: Few (2005), "Keep radar graphs below the radar – far below",
*DM Review*; Albo, Lanir, Bak & Rafaeli (2016), "Off the radar: comparative
evaluation of radial visualization solutions for composite indicators", *IEEE TVCG*
22(1); Mermaid `radar` (`graticule polygon`, one shared `max`); ECharts radar
`indicator.max` (a spoke's own scale); Chart.js radial-linear tick backdrops. Test:
`spokes_start_at_twelve_and_run_clockwise`,
`the_grid_is_polygons_at_nice_ticks_labelled_between_the_first_two_spokes`,
`a_series_is_a_closed_translucent_polygon_with_a_dot_per_value`,
`spoke_names_sit_outside_the_rim_anchored_by_their_angle`,
`spokes_with_their_own_max_name_it_and_rings_carry_no_values`,
`a_radar_refuses_what_its_shape_would_misstate` (rdg-chart),
`radar_axes_are_names_or_a_name_with_its_own_max` (rdg-schema),
`test_radar_chart_renders_to_svg_and_drawio` (cli).

## 219. A kanban board is equal lanes of stacked cards, its limits said in words (2026-12-24)

A kanban board (`diagram_type: kanban`) is `columns`, each a `name` with its `cards`
and an optional work-in-progress limit `wip`; a bare label is a column with no cards,
and a bare label among the cards a card with nothing but its label. A card has a
`label`, optional `tag` pills (one or a list), an `assignee` and a `priority`
(`urgent`, `high`, `medium`, `low`, with the usual synonyms: `critical`, `blocker`,
`normal`, `minor`). The two common boards, Jira's and Trello's, and Mermaid's `kanban`
draw the same thing: equal columns side by side, a header with the column's name and
count, cards stacked in the author's order. rdg draws that, and nothing it does not
know: it never reorders cards, wraps the board onto a second row, or scrolls a column.

Every column is `kanban.width` wide (248 px), or wider when a single word of a label,
a tag or a header with its count could not fit; all columns are as wide as the widest,
so the eye reads lanes, not sizes. They share one header height (a name wraps when its
count needs the room, and every header grows to the tallest) so the first cards line
up across the board, and one height, the tallest stack's: a tall column makes a tall
board, which is the honest picture of a column with too much in it. A card stacks its
tag pills (each tag a `tag_tint` share of its palette slot over the card, in order of
first use, so `payments` is one colour on every card; tags past the palette share the
neutral grey, with a warning), the label wrapped to the card's inner width with
`rdg_layout::wrap_label`, and a muted line with the assignee at the left and the
priority's word at the right. Text is in the text inks, never in a tag's colour.

A limit shows in the header as `cards / wip`. A column over it does not say so by
colour alone: the count becomes a pill in the status palette's critical colour that
reads "4 / 3 over limit", and the report adds an advisory naming how many columns are
over. Priority is the status palette's job, used only for the meanings its colours
hold: urgent is critical, high serious, medium warning, and low a neutral grey (green
means "good", which a low priority is not). It draws as a `bar_width` bar inset along
the card's left edge, the Jira and Linear habit, and is written out on the muted line,
so the bar is never the only cue.

In draw.io a column is a `swimlane` container whose header is the column's name, and
each card a container cell inside it holding its bar, pills and muted line as child
cells, their geometry relative to their parent: drag a card and its tags come with it,
drag a column and its cards do. The scene carries this as a new `Frame` primitive, a
card with a header height and the indices of the items it holds; the SVG writer draws
it as a card, the draw.io writer as the container, and a frame's members must come
after it in the scene so every parent is written before its children.

Measured on the example: the sprint board (4 columns, 13 cards, In progress at 4 of
3) draws 1,076 × 584 px. At the first width (232 px) "In progress" wrapped beside its
over-limit pill; the theme width went to 248. Sources: Mermaid `kanban` syntax and
its open requests (priority, assignee, tickets); Jira and Trello board layouts; Linear
priority markers; Anderson (2010), *Kanban*, on work-in-progress limits; the dataviz
method's status palette (never colour alone) and text-ink rules. Test:
`columns_are_equal_lanes_with_their_cards_stacked_inside`,
`a_column_over_its_limit_says_so_in_words`,
`bad_columns_name_their_path_and_heatmaps_refuse_cards` (rdg-chart),
`a_kanban_payload_reads_columns_and_cards_as_maps_or_bare_labels` (rdg-schema),
`a_frame_is_a_container_whose_members_are_its_children` (rdg-render-drawio),
`test_kanban_renders_lanes_and_cards_and_names_a_bad_limit` (cli).

## 220. A user journey scores each step on one track, in words and colour (2026-12-24)

A user journey (`diagram_type: journey`) is `sections` of `steps`, each step a
`label`, a `score` from 1 (bad) to 5 (good) and the `actors` taking part. It is
Mermaid's `journey`, the one diagram of its kind with a text syntax, and rdg keeps its
model while fixing what its users ask for: Mermaid draws faces whose meaning is the
face, actors as coloured circles with no legend beside the step, and a score with no
number. Here the steps run left to right in equal columns (`step_width`), `step_gap`
apart and `section_gap` between sections, under one band per section with its name;
the bands are a neutral fill, because the palette's colours already name the actors.

Under the bands is the score track: five levels, 5 at the top and 1 at the bottom,
`level_gap` apart, with grid lines in the chart's grid colour and the level numbers on
the left in the axis ink. A line in `line_color` runs through every step's score in
order, and each step has a dot on it coloured by a five-step diverging ramp, red at 1
through a neutral grey at 3 to blue at 5 (the dataviz method's rule: two hues and a
grey midpoint, never a hue in the middle; red and blue, not red and green, for colour
vision deficiency). The dot has a ring of the canvas colour where the line meets it,
and its score is printed inside it in the ink that reads on its fill, so the number
is there for anyone who cannot tell the colours apart. Position on the track is the
primary encoding, colour the second, text the third.

Under the track each step is a card: its label wrapped and centred, then a chip per
actor in the actor's palette colour, hatched in the mono themes, in order of first
appearance, named in the legend. Cards share one height. A score that is missing, not
a whole number or outside 1..5 is an error naming the step ("step `Pay` scores 7,
outside 1..5", at `sections[1].steps[0].score`); more actors than the palette has
colours is an error with a hint to fold the rest.

`sections` is a gantt's field too (a list of named sections with their `tasks`). A
journey reuses the same section type with a `steps` list beside `tasks` rather than a
new top-level field, so `sections` means one thing in the schema: a named group of a
chart's items. Each kind refuses the other's list (`sections[0].steps` on a gantt is
"a journey field"), and a gantt's own parsing, warnings and "did you mean" hints are
unchanged (a `taks` typo still offers `tasks`). In draw.io a step card is a container
holding its actor chips.

Measured on the example: the onboarding journey (3 sections, 8 steps, 3 actors)
draws 1,165 × 421 px. The ramp is checked by eye against the light, dark and mono
surfaces rather than by the categorical validator, which, by design, fails a grey
midpoint on its chroma floor; the printed score is the relief. Sources: Mermaid
`journey` syntax and its issues (actor legend, score shown as text); Nielsen Norman
Group, "Journey mapping 101"; the dataviz method's diverging-palette and
never-colour-alone rules. Test:
`scores_sit_on_their_level_in_the_ramp_colour_with_the_number_printed`,
`each_step_card_holds_a_chip_per_actor_named_in_the_legend`,
`a_score_outside_one_to_five_names_its_step`,
`gantt_and_journey_sections_refuse_each_others_lists` (rdg-chart),
`journey_steps_share_the_gantt_sections_and_keep_both_hints` (rdg-schema),
`test_journey_renders_its_score_track_and_names_a_bad_score` (cli).

## 221. A git graph's commits take only the room their labels need (2026-12-24)

The release-flow example was 1511 px wide, with long empty runs of lane between
commits. The placement was already greedy, each commit at the least x its band
allowed, so neither a uniform step nor a spreading loop was the cause. The gaps came
from the label model: a label was always a flag starting at its dot, and a merge's
line crosses every band between its two lanes. So every merge waited for the whole
label of the commit before it on each band it crossed. The hotfix merge into main
waited for "Usage-based invoices" (259 px) and "Fix token refresh race" (254 px);
the billing merge waited for "Invoice PDF export"; and everything after a merge moved
along with it, because commits keep their written order.

This section first answered that by letting a label hang back over its own dot, as far
as ending at it, which took the example from 1511 to 1365 px wide. That rule is gone
(2026-12-26, section 447): a label lying left of its dot no longer said which dot it
belongs to.

Now every label across starts at its dot's right edge (dot centre + `dot`), and the
label itself takes less of the lane. Its pills (branch name, tags) stand on one row and
the message goes under them, wrapped at `wrap`, so a label is as wide as its pills or
its message, whichever is wider, where before it was both end to end. A merge still
waits for the whole label of the commit before it on each band it crosses; that label
is now the narrower one. Each commit takes the least step its labels need. A label
keeps `label_spacing` from every other label and from every other dot of its lane, so
it never reads as that dot's flag, and no dot sits under or against an earlier label of
its lane. The vertical orientation is unchanged.

On the release flow all 12 labels start 6 px from their dots, and the example is
1327 x 445 px in light (1365 x 364 with hanging labels, 1511 wide before this
section), with no label meeting another label, a dot or a line. The long runs that
remain are forced. Develop's "Upgrade Postgres driver" starts the billing branch, and
that line crosses the feature/sso band after "Map IdP groups to roles". The merges
into main cross every band, because lanes go in start order. Labels centred over their
dots were tried in a simulation and measured 1452 px: each merge still waits for half
of every label. Tests: `every_commit_label_starts_at_one_offset_from_its_dot`,
`pills_stand_over_the_message_so_the_flags_stay_narrow` (rdg-chart);
`labels_meet_no_label_dot_or_connector` still holds on both orientations.

## 222. A wide tree stacks its leaf runs until it fits (2026-12-24)

Section 212's width rule stacked whole levels of leaf groups, parents whose two or
more children are all leaves, and stopped when no such level was left. The rdg source
tree stopped there at 1,443 px, half again the theme's 960: its width was in groups
that are not leaf groups. Five crates under `crates/`, each a small subtree; `rdg-cli/`
holding a stacked `src/` beside a `tests/` with one file; the root holding `crates/`
beside two folders with one file each. None of those levels has a parent whose
children are all leaves, so the rule had nothing left to stack. Card labels were not
the cause: the widest card is 210 px, while the five crate subtrees side by side took
1,150 px on their own.

So a tree still too wide after the whole levels goes on a run at a time. Any run of
two or more consecutive siblings may hang in a column, as org charts hang a manager's
individual contributors beside the managers under them: each member's card sits
`indent` right of a trunk, one under another `stack_gap` below the subtree before, the
cards sharing their widest width; the trunk drops from the parent's bus where the run
stands in the family, so the parent stays centred over its bus and the run keeps its
place in author order, while the other siblings stay side by side. A member with
children of its own is drawn as an outline, every family under it stacked under its
parent and indented again, as a file tree is listed, so nothing in a column reaches
left of its trunk. A run that is the whole family is section 212's stack, the trunk
down the parent's left side. Each step tries every run of every family still side by
side and takes the one whose drawing is the least tall, then the narrowest, among
those that narrow it, until the tree fits or nothing narrows it. Least tall first
because height is the price of a column: choosing by area took the whole tree to a
370 px strip 2,047 tall (an outline is compact, but a file listing is not a tree
drawing), while least height found the columns that hang in the depth the tree
already had. A run never splits a run of leaf siblings, so people with no reports are
drawn alike: without that guard the six staff of the test tree below went four in a
column and two side by side, the fault section 212 records for stacking group by
group. Two columns never stand side by side in one family; a run that meets another
takes it in.

Measured: the rdg source tree hangs `rdg-render-svg/`, `rdg-render-drawio/` and
`rdg-cli/` in a column off the crates' bus, and `docs/` and `examples/` in a column
off the root's, and draws 993 × 961 px (the tree 945 wide), from 1,443 × 961: the
columns hang beside `rdg-chart/`'s ten files, so the height is unchanged. The
engineering org fits after its whole levels and is byte-identical (848 × 530 px). The
test tree, a head with one team of three leads beside six staff of its own, drew
1,231 px wide and now 616, the staff in one column. Sources: Microsoft Visio and
Lucidchart org-chart layouts (stacked subordinates beside side-by-side managers);
the indented file-tree listing. Test:
`a_wide_tree_with_mixed_groups_stacks_its_runs_until_it_fits`,
`a_parent_is_centred_over_its_first_and_last_child`, `no_two_cards_overlap` (rdg-chart).

## 223. A funnel's two shares share one column (2026-12-24)

The funnel of section 217 first wrote its shares in two right-aligned columns, "% of
first" and "% of previous", 16 px apart, right of a plot as wide as every other
chart's (640 px). The bars narrow fast (the example's second stage is a fifth of the
first), so both columns stood a long way right of most of the bars, and the second
column's own header and gap made the example 1,010 px wide for two short numbers a
row.

Now the two shares are one text per stage, `8.9% · 60%`, under one header, "of first
· of previous": the order of the header is the order of the numbers, so the column
needs no second header and no gap of its own. The first stage has no stage before it
and reads just `100%`. Each row is placed so the middle of its `·` stands on the
header's: the shares of the first stage end at one edge and the shares of the
previous start at another, so both read as aligned columns whatever their widths
(`100%` against `8.9%`, `5.0%` against `40%`), which right-aligning the whole text
would not give. The first row's `100%` ends where the others' first shares do. Text
widths are the theme font's character count times its advance, and the theme font is
monospace, so the alignment is exact in the renderers.

The funnel's widest stage now has its own width, `funnel.width` (480 px), rather than
the shared `plot.width`: a funnel has no value axis to need the room, and a narrower
plot keeps the share column near the bars. `funnel.column_gap` (16 px) is now only the
space between the plot and the share column; there is no second column to part. The
dark and mono themes inherit both from `light`, so every theme draws the same funnel
geometry. Text keeps the text inks (axis title ink for the header, value-label ink
for the shares), never the bar colour. In draw.io each share stays one editable text
cell.

Measured on the example (the six-stage signup funnel): 1,010 × 407 px before, 828 ×
407 px after; the last stage's bar is 5 px (was 7 px). Test:
`both_shares_share_one_column_their_separators_aligned` (rdg-chart, fails on the two
columns: one share text per stage, each `·` under the header's),
`test_funnel_renders_shares_and_warns_on_a_widening_stage` (cli).

## 224. A radar's ring values stand between two spokes, never on one (2026-12-24)

*Section 225 replaces two parts of this rule: the values now take whichever gap the
data leaves clear rather than always the first, and no value is left out.*

Section 218 first wrote the ring values up the first spoke, at 12 o'clock, a little to
its right. Every value on that spoke has its dot there too, so a series scoring 3
put its dot beside the "3" chip, and the reader met two marks at one place, one data
and one scale. The values now stand between spokes 0 and 1, where no value ever
lies: each chip is centred on its ring's edge in that wedge, at the point with equal
room from both spokes. That point is the bisector for a chip as wide as it is tall
and slides along the ring's edge by a few pixels otherwise, so a column of equal
chips stays a straight line parallel to the bisector; it is found by halving the
edge, since the room from one spoke only shrinks as the room from the other grows.
Chart.js and ECharts write the values up a spoke, behind backdrops; rdg moves them
off it because a radar's dots only ever lie on spokes.

A chip must keep a dot's reach (`line.marker_radius` plus half the surface ring) and
`radar.tick_gap` (now 1 px) from both spokes, so no dot anywhere on either spoke can
touch it, whatever the data. Near the centre the wedge narrows, and a chip that does
not fit is left out rather than pushed onto a spoke: the rings are evenly spaced, so
the next value out still reads the scale. The chips keep the axis ink on a chip of the
surface colour (since section 449 the colour seen behind it, fills included), drawn over the series, so the numbers read where the translucent
fills cover them, in the dark theme as in the light; an outline crossing the wedge
passes under a chip for a few pixels, as it passed under the old chips at the spoke.

Measured on the examples: the database evaluation (6 spokes, rings 1 to 5) keeps all
five values; the service maturity scorecard (7 spokes, rings every 20) leaves out
"20", whose chip would come within a dot's reach of the second spoke; both keep their
size (598 × 544 and 564 × 495 px). Sources: Chart.js radial-linear tick backdrops and
ECharts radar `axisLabel`, both on a spoke; the dataviz method's rule that labels
never compete with the data. Test:
`ring_values_stand_between_two_spokes_clear_of_every_spoke_and_dot` (3 to 12 spokes,
dots on every ring value of the first two spokes) and
`the_grid_is_polygons_at_nice_ticks_labelled_between_the_first_two_spokes`
(rdg-chart).

## 225. A radar's ring values take the gap the data leaves clear, all of them (2026-12-24)

Section 224 put the column of ring values between spokes 0 and 1 and left out a chip
that could not keep a dot's reach from both. Review rejected it. In the service
maturity scorecard the outline from Observability (85) to Testing (72) ran straight
through the "80" chip, and "20" was missing; in the database evaluation both
outlines passed under "4" and "3". A ring value the reader cannot read, or that is
not there, is worse than one on a spoke. Dots never lie between spokes, but outlines
do, so the place for the values depends on the data.

So every gap between neighbouring spokes is a candidate. In each, every chip is first
placed as section 224 places it: on its ring's edge, at the point with equal room
from both spokes, a dot's reach plus `radar.tick_gap` from both. A chip whose place
meets an outline slides along its ring's edge towards either spoke, half a pixel at a
time, to the nearest place that meets nothing and still keeps that room. Then the gap
is scored by what its chips meet: an outline segment within half its stroke plus the
chip's own padding (2 px), a dot within its radius and surface ring plus the padding,
a spoke line, or a spoke name. The gap whose chips meet the fewest wins. Ties go to
the gap whose chips all kept a dot's reach from the spokes (see below), then to the
one whose chips slid least, since a straight column reads as a scale, then to the
first clockwise from 12 o'clock. A profile that leaves the first gap clear therefore
keeps section 224's place, and the values move only when the data is in the way.

No value is left out. A chip that cannot keep a dot's reach from both spokes, which
happens near the centre where the gap narrows, first shrinks its padding from 2 px
towards 1 px, then is pushed out along the gap's bisector half a pixel at a time.
Pushed, it no longer sits centred on its ring, so the reading has to stay
unambiguous: **a ring value names the ring whose line runs under its chip.** A centred
chip has its ring through its middle. A pushed chip may go out only while its own
ring's line still runs at least a stroke's width (2 px) into it, and never so far that
the next ring's line, or the next ring's chip, reaches it; so every chip covers
exactly one ring line, its own, and the values still climb in order from the centre.
This is the least ambiguous of the places tried. A chip half way between two rings,
or one resting on its ring from outside, reads as a value between them or as the
next ring's; a chip just outside the gap, or on a leader, breaks the column. When
pushing within that limit is not enough, the chip keeps only the spoke line's own
clearance (half the grid stroke and `tick_gap`) instead of a dot's reach. The scoring
then sees any dot the chip meets, so a gap that needs no such chip wins a tie. In
the last resort, which none of the tests reach on 3 to 8 spokes, the chip stays
centred on its ring with 1 px padding, wherever the spokes are, and is still drawn.

The chips keep the axis ink on a backing of the surface colour, drawn over the series,
in the dark theme as in the light. What the rule cannot do: a profile can cross the
column in every gap, most easily on three or four spokes, where the chips stand
nearly edge to edge along the bisector, or with a small profile that crosses the
innermost rings everywhere. Then the gap that meets the least wins, and its chips
stay on their rings, drawn over the outline.

Measured on the examples. The database evaluation takes the gap between Ecosystem and
Cost at our scale (9 o'clock): every chip is centred, "1" with 1 px padding and pushed
1.5 px. Every gap but the first can be made clear, and only this one needs no slide.
The service maturity scorecard takes the gap between Capacity planning and
Observability: "20" is back, with 1 px padding and pushed 6 px, and "60" slides
10.5 px along its ring towards Capacity planning, clear of the outline from Capacity
planning to Observability. The gaps from Observability to Testing, Security to
Documentation and Incident response to Deployment safety are clear too, but need
slides of 38, 21.5 and 31.5 px; the other three only clear with "20" given less than
a dot's reach from a spoke.
Both examples keep their size (598 × 544 and 564 × 495 px), and no chip in either
comes within 2 px of an outline or a dot. Sources: as section 224; the dataviz
method's rule that labels never compete with the data. Test:
`no_ring_value_meets_a_series_outline_or_dot` (72 generated radars: 3 to 8 spokes, 1
to 3 series, scales written with one to three digits, the first series running along
a ring between the first two spokes, where the old rule's chips stood; each outline
sampled every quarter pixel at its stroke's width), `every_ring_value_has_its_chip` (3
to 12 spokes, five scales: one chip per ring, its own ring's line under it), both
failing on section 224's rule; `ring_values_stand_between_two_spokes_clear_of_every_spoke_and_dot`
(now 3 to 8 spokes, every value present) and
`the_grid_is_polygons_at_nice_ticks_labelled_between_the_first_two_spokes` (a profile
that leaves the first gap clear keeps the values there) (rdg-chart).

## 226. A tree draws each connector stretch once (2026-12-24)

Section 212 drew each parent-to-child connector as its own polyline: down from the
parent, along the bus, down into the child. Siblings therefore all drew their
parent's drop, and every child right of the first drew again the stretch of bus its
elder siblings had drawn; the columns of section 222 did the same down their trunks.
The stroke is opaque, but the anti-aliased edges of the copies stack, so a shared
stretch read heavier than a lone one: the bus right of `crates/` in the rdg source
tree was visibly darker than its left half, and the drop under `rdg/` darker than any
child's. On the rdg source tree 3,615 of 6,816 drawn px of connector were a second
or later copy, on the engineering org 577 of 2,421.

Now the SVG writer draws the plain connectors (no head) that leave one mark in one
stroke as one path. Its pieces are the connectors' straight pieces, each merged with
the collinear pieces it overlaps or touches, so the parent's drop, the bus from its
leftmost to its rightmost foot, each child's own drop, a trunk and each member's arm
are each drawn once. Two pieces that end at one point, and nothing else ending there,
are one subpath, so an elbow at the end of a bus or the foot of a trunk keeps its
mitred square corner, as the polyline drew it. A piece ending inside another (a drop
from the bus, an arm off a trunk) ends on the other's centre line, inside its stroke,
and a path's stroke is one shape, painted once, so a T junction gets no double ink
either. The path stands where the first connector of the family stood, under every
card. A family of one keeps its polyline.

draw.io is unchanged: each connector stays one `orthogonalEdgeStyle` edge attached
to its parent's and its child's cells (section 212), so a dragged card keeps its
connector; overlapping edges are draw.io's normal form. The scene is unchanged too:
the merge is the SVG writer's, keyed on the arrows' `from` and stroke, so draw.io
keeps the per-child edges it needs. Mindmaps draw their links as tapering curves of
their own (section 206), not as connectors, and gantt dependency arrows carry heads,
so neither is merged.

Measured: the rdg source tree draws 3,201 px of connector in 15 elements, from 6,816
px in 33; the engineering org 1,844 px in 8, from 2,421 in 19, every distinct stretch
still drawn; the layouts and the draw.io files are byte-identical. Zoomed to 6x at
the junctions, the shared stretches match the lone ones and every elbow is square
with no gap. Test:
`a_tree_draws_each_connector_stretch_once_and_leaves_none_out` (rdg-render-svg; on
the old writer two pieces share the 18 px drop under `rdg/`).

## 227. Every mark clears 3:1 against its surface, every label 4.5:1 (2026-12-24)

A reader review sampled the themes' pixels and found three colour defects that no
layout rule could fix, because they were in the themes and in the ink chooser.

**Series greys.** The mono palettes held a grey that stood about 1.5:1 off the canvas
(`#d4d4d4` on white, `#404040` on `#0a0a0a`) and one at 2.5:1 (`#a3a3a3` on white).
Bars and wedges carry a hatch beside their grey, but a line, a dot, a git lane, a
mindmap branch or an area's edge carries only the grey, so whole series nearly
vanished: the `feature/billing` lane of the release flow, the LATAM band and its key
in the traffic areas, the last branch of both mindmaps. And the second mono grey,
`#737373`, was the axis ink, so the timeline's second series sat on the axis as bumps
in it. A mark needs 3:1 against the surface it stands on (WCAG 1.4.11), and it must not
take the axis or grid ink, or it reads as chart furniture.

So each mono theme now draws its series from four greys that all clear 3:1 and sit
0.15 OkLab lightness apart, the dataviz validator's normal-vision floor for
neighbours: `#141414`, `#393939`, `#636363`, `#919191` on white (18.4, 11.6, 6.0 and
3.15:1), and `#f2f2f2`, `#bebebe`, `#8d8d8d`, `#606060` on `#0a0a0a` (17.7, 10.7, 6.0 and
3.15:1). Four greys under one 3:1 ceiling cannot be further apart than that, so the
order does the rest: the first two series take the end grey and the third, 0.31
apart, so the common two-series chart gets the widest pair; slots 4 to 7 reuse the
greys in another order, and the hatch by slot (none, 45°, 135°, both), the dashed git
lanes past the fourth and the direct labels keep every slot a different pair. "Other"
is the grey nearest the canvas, unhatched, a pair no slot uses. The axis moves outside
the greys' range, lighter than all four on white (`#b3b3b3`, 2.1:1, the light
theme's own recessive axis is 2.4:1) and darker than all four on black (`#404040`),
so no series equals or neighbours it. The coloured themes needed nothing: dark's eight
hues clear 5.4:1 on its canvas. The light and classic themes keep the validated
reference palette, whose orange, aqua, yellow and magenta sit at 1.9 to 2.7:1 on their
near-white canvases by the palette's own design; every series there is named by a
legend or a direct label (the dataviz relief rule), and those four are the only
exceptions the test allows. Keeping them was put to the user and decided (2026-12-24):
they stay, so this is settled, not an open question.

**The dark title rule.** `dark` set no `title.rule_color`, so it inherited light's
`#d0d5de`: on `#020617` a 13.7:1 near-white bar, brighter than every gridline and axis
under it. mono-light and mono-dark inherited it too (a blue-grey on a grey theme, and
a bright bar on black). Each now names a hairline for its own canvas, about as faint
as light's 1.39:1: dark `#273449` (1.61:1), mono-light `#d9d9d9` (1.41:1), mono-dark
`#333333` (1.57:1). classic inherits light's, which suits its `#f8fafc` (1.41:1).

**Text at 4.45:1.** The value-label ink picks whichever of the theme's `on_dark` and
`on_light` contrasts more with the fill. On a mid-tone fill both fall just short:
`#0b0b0b` on `#dc3c3d` (the kanban's over-limit pill) is 4.46:1 and white 4.41:1, and
the same on the heatmap's `#2778d6` and the treemap's `#008871`. Now, when the better
theme ink is under 4.5:1, the label takes pure black or pure white, whichever
contrasts more; on any fill one of them reaches 4.58:1 (where they tie). A theme ink
that passes is kept, so only those labels change (black 4.74 to 4.76:1 on the three
fills); the hatch ink, chosen the same way, follows. The quadrant chart's region
names, `#6b7280` on light's tinted quadrants, came out at 4.29 to 4.40:1; light now
uses its muted text ink `#5b6474` (5.29:1 and up). dark and the mono themes already
cleared 4.5:1. classic's muted slate `#64748b` failed more widely: 4.22:1 on the
quadrants and down to 3.67:1 on tree cards, kanban lanes and gantt bands (50 labels
over the chart examples). classic now takes slate-600 `#475569`, already its arrow
label ink, for every muted text role (5.8:1 and up on those tints); its arrows keep
`#64748b`.

Measured over every chart example in light, dark, mono-light and mono-dark by pixel
sampling: labels under 4.5:1 went from 9 to 0; in classic from 50 to 0. Tests (rdg-chart, chrome):
`every_series_colour_stands_off_its_canvas`, `the_header_rule_is_a_hairline_on_every_theme`
(at most 2:1) and `ink_on_any_fill_reaches_aa` (a 4,096-colour sweep in every theme);
all three fail on the old themes and chooser.

## 228. In mono, a sankey's bands and a venn's circles keep their own cue (2026-12-24)

A reader review of the mono themes found two kinds that lean on colour alone. In
`sankey_cloud_cost_allocation` every band was its end node's grey at 35 % with no
hatch, so the Data and ML research bands were the same grey, and Product's
(`#d4d4d4` at 35 % on white, about `#f0f0f0`, 1.14:1) almost vanished; the nodes told
the teams apart by hatch, but the bands did not carry it, and a reader could not trace
which team's money went where. In the venns each circle was a 25 % (mono-dark 35 %)
fill in a 2 px ring of the canvas colour, so a single-set region had almost no edge
(1.24:1 in mono-light, 1.47:1 in mono-dark), and in every theme only the last circle
drawn kept an unbroken rim: the later fills covered the earlier rims, which made one
set look picked out.

Now, where the theme hatches, a sankey band carries its end node's hatch (the source
by default, the target with `link_color: target`) over its tint, as the node draws
it: same kind, same spacing, in lines moved from the tint toward the text ink until
they clear 3:1 on it. Every band there is also outlined (`sankey.link_edge`, 1 px) in
its tint moved toward the canvas's text ink until it clears 3:1 on the canvas, so a
light band keeps its shape (about `#949494` on white, `#5f5f5f` on mono-dark's
`#0a0a0a`). A node shorter than two hatch periods (`2 × hatch_spacing`, 12 px) draws
plain, since a hatch there reads as a smudge (the 7 px Paid in `sankey_signup_funnel`),
and its bands draw plain with it, so a band always shows its node's cue as drawn. A
label whose box meets a hatched band stands on a chip, as a treemap leaf's does
(section 211), so no hatch line runs through the letters: the chip is what most of the
label would sit on without the hatch, sampled on a 12 × 4 grid over its box (at each
point every band there, tinted over the canvas in drawing order), and the text takes
the ink that contrasts with the chip. So "Started trial", mostly over the band in from
Signed up, sits on that band's tint and the band reads on through it, while "Paid",
over a 7 px band but mostly over the canvas, sits on the canvas. The light and dark
themes tell bands apart by hue and draw exactly as before.

A venn now draws every fill first, with no stroke, then every outline (`venn.ring`,
2 px), so no rim is painted over and none stands out. An outline is its set's colour
moved toward the text ink until it clears 3:1 on the canvas (the light theme's orange
`#e66c2e`, its green `#01a384`). Where the theme hatches the greys are too close to
tell the sets apart, so every outline is one grey of one weight, the canvas moved
toward the ink until it clears 3:1 on the canvas and on every set's fill, since it
crosses them all (`#6d6d6d` in mono-light, `#a2a2a2` in mono-dark), and the second and
third sets' outlines are dashed (`venn.hatch_dashes`, `6 4` and `2 3`). The region
labels keep their places and their ink.

The scene has a new shape, a hatched path (`Shape::Hatched`): the SVG writer draws its
fill, then its hatch pattern, then its stroke over both. In draw.io a hatched band is
its stencil with its fill and outline, still one editable shape, and since section 238
a second stencil over it carries the hatch; a chip is a plain rect under its label; a venn
outline is an unfilled ellipse over its filled one. The signup funnel's subtitle said
"under a fifth of those who start a trial pay"; 1.1K of 3.9K is 28 %, and the fifth
(17.7 %) is of those who sign up, so it now says that.

Measured on the four examples in all four themes: in mono every band's outline clears
3:1 on the canvas and every hatch 3:1 on its band's tint; every venn outline clears
3:1 in every theme; the light and dark sankeys are byte-identical. Test:
`in_mono_a_band_carries_its_source_nodes_hatch_and_clears_3_to_1`,
`a_node_too_short_for_two_hatch_periods_is_drawn_plain`,
`a_label_over_a_hatched_band_stands_on_a_chip_of_what_it_mostly_covers` (rdg-chart;
on the old code no band is hatched or outlined, Paid is hatched and no label has a
chip), and `every_circle_is_outlined_at_3_to_1_over_every_fill` (rdg-chart, in all
five built-in themes; on the old code every rim is the canvas colour, 1:1), which
replaces `circles_are_translucent_palette_fills_in_a_surface_ring`.

## 229. A timeline's labels stay near their dots, and leaders keep off the ticks (2026-12-24)

Down, the incident's labels drifted far below their dots: "Trust store patched on one
canary" stood 127 px under its dot, "Rollout to every pod" 126 px, on leaders up to
171 px long that ran as a fan of near-parallel slants the reader had to trace one by
one, while the axis from 02:55 to 03:15 held nothing. Eight events crowd 02:05-02:52,
their labels 31 to 61 px tall; at the 1.5 plot-height cap of section 205 the axis gave
them 7.2 px a minute, and the clipped column pushed the whole pile down from the
first label. Two rules, each general, bring them back.

A period's label may stand anywhere along its bar, since its date line names both
ends and its leader can leave the bar's side at any height. Of the bar's start (the
old place), its end and the midpoints between the other labels' aims along it, the
label takes the place that leaves every name nearest its date: the worst stray, then
the sum of the squared strays, the earlier place on a tie; periods choose one after
another in date order, and the column is spread with each label in the order of its
aim. A name beside its bar has no stray, and its leader runs level from the bar's
side, crossing no bar. "Checkout degraded" moves from 02:10, where three labels
crowd, to 02:45, where 02:38 and 02:52 leave room. A label moves only where that
brings some name nearer; on a tie it keeps its bar's start.

Where the linear axis reaches its cap with a name still more than a line from its
date, the long empty stretches are cut out, and the axis grows again to the same cap
at the higher rate. A stretch is the time between two neighbouring taken spans (an
event's date, or a period's start to its end, merged where they meet); its cut runs
from the first tick after the one span to the last tick before the other, and only
where that hides a tick (three ticks inside). Each cut is drawn two axis-label lines
long (30 px): a tick and its label either side, the axis line stopping a third of the
way in from each, and a short slanted stroke across each end, the usual mark of a
broken axis, so no one reads the two sides as continuous; both sides keep one rate,
so every distance off the break is true. The cut axis is kept only when its worst
stray is smaller. The incident's cut is 02:55 to 03:15: 9.3 px a minute instead of
7.2 on the same 540 px axis.

Measured on the incident (model of the column first, then rendered): linear at the cap,
the worst stray was 127 px; the floating period alone gives 67, the cut alone 77, both
38, and that one is "On-call acknowledges", four minutes after a four-line label and
a minute before the period: no reasonable rate places both, and freeing the column
above the axis's top would only trade it for a label above the axis. The page stays
722 px tall (the uncapped stretch was 1,262), every other name is within 18 px of
its dot (a line is 16 px), the longest leader is 71 px (from 171), and since a slant runs
across half the longest stray the column moves left, the page 431 px wide (from 476).
The four dots inside the period's span still cross its 8 px bar on their way right:
with the lanes and the column both right of the axis that cannot be avoided, and
every other leader keeps off it.

Across, the history's v2.0 (Jan 12, 2026) stood below the axis with its stem through
the "2026" tick label, which a knock-out cut so the stem looked detached from its dot.
A tick label now keeps half a flag gap from every stem below: it moves off its tick
just past the stems it would meet, to the nearer side where it meets no other stem
and keeps its label gap from both neighbours; only where neither side will do do
those stems' flags go above, and the flags are placed again. The knock-out is gone.
"2026" moves 11.4 px left, its box ending 3 px short of the stem and 2 px past its
tick, so it still reads as that tick's; nothing else in the picture moves.
Sending the flag above instead (the first cut) re-stacked the chart, from 722 to
778 px with the below side four levels deep, and was dropped. (Section 450 takes that
cut after all, with a second placement that keeps the height: the label never leaves its
tick.) Test:
`a_dense_vertical_timeline_keeps_each_name_near_its_dot_on_a_page_and_a_half` (every
name within three lines of its dot, the page under 1.5 plot heights plus 200 px, a tick
either side of the break and none inside; the old layout fails at 100 px) and
`no_stem_or_leader_crosses_a_tick_label` (both examples, the history down, 20 random
sets; the old layout fails on "2026") (rdg-chart).

## 230. A treemap tile shows as much label as it can hold (2026-12-24)

Section 211 labelled a leaf with its name over its value, else its name alone, else
nothing. That left big tiles bare: in the cloud bill NAT gateways (55 × 92 px) and
CloudFront (41 × 92) stood blank in the Network column, and in the rdg treemap
annotate (52 × 108) was blank beside the smaller trunk, which was named. A tile with
room for its value, or for its name on two lines, should not be silent.

Now a leaf shows the first of these that fits inside its padding (4 px), each line of
it no wider than the room and the lines no taller: its name over its value; its name
alone; its name cut short over its value; the cut name alone; its value alone;
nothing, the tooltip of section 211 still naming it. The name wraps at spaces as
before; when a word is still wider than the tile, the name may also break after a `-`
or `_` (which stays at the line's end) and before a capital that follows a small
letter (`Cloud` / `Front`), never inside a plain word. The value wraps only at the
space before its units. A name is cut short with an ellipsis only where the cut still
names the tile: every word but the last stays whole, so a one-word name is never cut;
at least half the last word's letters stay, and at least 3; and no other label in the
chart starts with what is kept ("Load balanc…" is refused when "Load balancing" is
there too). Otherwise the value alone is shown, which the reader can match to the
tile's tooltip, rather than a stem the reader has to guess. Text is still never
clipped, and never shrunk: the theme gives treemap leaves one size (11 px), which is
also the smallest chart text it has (axis, legend and value labels), so there is no
smaller label size to step down to. The padding, the header strips and the ink
contrast rule are as before, and a tile that fitted a label before shows the same one.

Group headers still show their names alone. A total beside the name ("Compute 317")
was considered and left out: in draw.io a card's text lines are one value joined by
line breaks, so a total in its own weight beside the bold name would need a second
line or a writer change; the narrow headers (Network, render-drawio, cli) have no room
for it, so totals would appear on some groups and not others; and every header
already names its total on hover.

Measured on the examples, blank leaves before and after: the cloud bill 4 of 15 to 0
(NAT gateways shows "NAT", "gatewa…", 16; CloudFront "Cloud", "Front", 12; Load
balancers, one line high, "Load balance…"; Backups its value, 9); lines of Rust in
rdg 13 of 43 to 0, every one of the 13 a one-word name wider than its tile, so each
shows its value (annotate 1,357, spread 1,249, sugiyama 977, sequence 819). The other
leaves and every header are unchanged. Sources: the dataviz method's in-fill label
rule (text inside the mark, never clipped, a tooltip for what does not fit);
Shneiderman (1992). Test: `a_tall_narrow_leaf_shows_some_label_never_nothing` (a
55 × 92 px leaf named "NAT gateways" gets a label, and no leaf of either example is
bare; fails on section 211's rule), `a_name_breaks_at_hyphens_underscores_and_capitals`,
`a_name_is_cut_short_only_where_it_still_names_its_cell`, and
`labels_never_exceed_their_cell`, now over both examples and a column of thin tiles
with hyphenated, snake-case, camel-case and two-word names (rdg-chart).

## 231. A gantt dependency keeps clear of other arrows and of the bars it passes (2026-12-24)

Section 204's detour took the shortest route through the gaps between rows that
crossed no bar and ran along no drawn arrow, "along" meaning on the same line. In the
product launch, visual design to the app had to get round the Public API bar, and the
detour it took was a backward loop: down from visual design's end, left along the gap
to a column two stubs before the API bar, down past the API row, back right along the
gap under it, and down into the app. Its column ran 8 px from the flows-to-API arrow
for 39 px and crossed it, so a reader could not tell which arrow came from where, and
its return leg ran 5 px under the API bar's bottom edge for 106 px, reading as an
underline of that bar. Nothing measured either: 8 px is not on the same line, and the
bars counted only when crossed.

Now a route is clean only when it crosses no bar, diamond or milestone date; runs
alongside no edge of one closer than a stub (8 px, `arrow_stub`); and runs alongside
no arrow already drawn closer than two stubs (16 px), where "alongside" means parallel
and side by side for more than a stub, so an entry stub passing over a leg is no run.
Two arrows that leave or reach the same point may still share a line: that is one
trunk, as before. The plain routes of section 204 are tried in order and the first
clean one wins, as before. Otherwise the detours are judged together, and there are
now two kinds: the old one, which comes back along the gap before the successor's row
and in, and a new one that goes down its column to the successor's own row and right
into its start, when the column is left of it. They rank by bars crossed, then bar
edges hugged and arrows crowded, then arrows crossed, then bends, then length, so a
crossing is taken only where every clean route has one, and the simpler route wins
over the shorter. A gap between two bars is 10.4 px, so a leg along it passes 5.2 px
from a bar on either side and counts as a hug wherever a bar lies over or under it;
that is what sends the arrow down into the successor's row instead. When no detour is
clean the least flawed route of all is drawn, with halos where it crosses a bar, as
before.

Measured on the examples: visual design to the app now runs down from its end, left
under visual design to a column three stubs before the API bar (16 px from the
flows-to-API arrow, which it crosses once, as any route round the left of the API bar
must), down to the app's row and right into its start: 3 bends where it had 5, no leg
along a bar it does not end at (SVG `464.29,269.8 464.29,275 342,275 342,327 464.29,327 464.29,340`
became `464.29,269.8 464.29,275 334,275 334,340`, head excluded). Round the right of
the API bar, the way back would hug the API bar's bottom, and the API-to-QA arrow
(drawn later) would cross it. The product launch's other 11 arrows and every arrow of
the migration plan are unchanged, byte for byte. Test:
`arrows_keep_two_stubs_apart_and_a_stub_off_the_bars_they_pass` (in both examples no
two arrows run closer than two stubs, bar a shared trunk, and no leg crosses or hugs a
bar it does not end at; on section 204's rule the flows-to-API arrow runs 8 px beside
visual design's detour), and `an_arrow_blocked_on_every_plain_route_detours_through_the_gaps`,
which still holds (rdg-chart).

## 232. A radar's coinciding markers stand side by side (2026-12-24)

Section 218 put each series' dot on its value, later series on top. Where two series
score the same on a spoke the dots fall on one point, and the last one drawn hides the
others: in the database evaluation both databases score 3.5 on Write throughput, and
CockroachDB's dot covered PostgreSQL's completely, so the reader saw one value where
there were two. Review rejected it.

So dots of different series that come closer on one spoke than a dot's width (twice
`line.marker_radius`), where one would cover part of another's coloured core, stand
side by side across the spoke, a dot's width apart from centre to centre: two dots
kiss ring to ring, so each core stays whole and the later dot's surface ring parts
them. Each dot is turned about the centre rather than shifted, so it keeps its own
distance from the centre, which is its value; only its angle changes, by about 2
degrees on the example. A run of three stands with the middle dot on the spoke. Each
dot goes to the side its own outline leans to (the sum of the steps from its value to
its two neighbours, measured across the spoke), so a dot sits by its own lines; ties
keep the series order. The outlines keep the true points, so a profile's shape is
unchanged and both lines still meet on the spoke, between the two dots. A dot nearer
the centre than its step across the spoke cannot turn that far and stays on its
value, among the dots of every spoke that crowd the centre anyway. The ring values
treat the moved dots as dots: a gap whose chips would hide one now loses to any gap
whose chips hide none, before outlines crossed are counted, since a chip over a dot
hides data where an outline only passes under it for a few pixels.

Turning the dots is the honest choice: drawing a later series as a ring leaves one
mark for two series, which in the mono themes reads as a third style, and a split
dot leaves each series half of a core 6 px across. Side by side, the mono themes
tell the two apart by their shades as everywhere else on the chart.

The ring value at the rim has no visible chip in the database evaluation while 1 to 4
have one. That is the same treatment: every chip is a patch of the surface colour, so
it shows only where it covers a fill; "5" stands outside both fills, and its chip
still parts the rim line under it as the others part theirs. A visible chip on the
bare surface would need a tint or a border on every value, ink the scale does not
need.

Measured on the examples: in the database evaluation the two dots on Write throughput
both stood at (391.99, 271); now PostgreSQL's stands at (389.93, 267.57), towards Read
latency, and CockroachDB's at (393.93, 274.5), towards Horizontal scaling, 8 px apart,
each 112 px from the centre. Nothing else moves, the ring values included, and the
service maturity scorecard (one series) is unchanged. Sources: ggplot2
`position_dodge` (marks that share a place set side by side); Cleveland (1985), *The
Elements of Graphing Data*, on jittering overplotted points; Chart.js and ECharts
radars, which draw coinciding points on top of each other. Test:
`no_dot_covers_another_series_dot_and_each_keeps_its_value` (3 to 8 spokes, 2 or 3
series, every series on one value at every spoke and series a step under a dot's
width apart; no two series' dots closer than a dot's width, each dot at its value's
distance from the centre, each outline on its true points), failing on section 218's
rule; `ring_values_stand_between_two_spokes_clear_of_every_spoke_and_dot`, whose three
series share a value on most spokes, now also guards the chips against the moved dots
(rdg-chart).

## 233. In mono, a diverging heatmap carries its sign in a pattern (2026-12-24)

A reader review of the latency-change heatmap in mono found that the colour could not
answer the chart's question, faster or slower. mono-light's diverging ramp ran from
`#262626` (low) through `#efefef` to `#737373` (high), so the two arms were two grey
ramps of different depth, and a cell of either sign could land on any grey both arms
reach: −22.3 and +38.4 were both exactly `#8e8e8e`, −12.5 `#b8b8b8` beside +22.7
`#b5b5b5`; in mono-dark −15.2 was `#646464` and +38.4 `#656565`. Only the printed
numbers told them apart, and with `labels: false` nothing did. mono-dark's high pole
also stood only 2.5:1 off its neutral `#383838`. Lightness is one channel; it cannot
carry both a size and a sign.

So where the theme hatches (`chart.hatch`, the mono themes) a diverging scale gives
each job its own cue. Lightness carries the size: both arms of the mono ramps now run
from the neutral to the same grey (`#262626` in mono-light, 12.7:1 off `#efefef`;
`#d4d4d4` in mono-dark, 7.9:1 off `#383838`), so equal distances from the midpoint get
equal fills (−22.3 is `#8e8e8e`, +22.7 `#8d8d8d`). A pattern carries the sign: every
cell above the midpoint takes the 45° hatch, cells below it and at it stay plain. The
hatch is the grey nearest the fill, on the side of the fill's text ink, that still
stands 3:1 off it (WCAG 1.4.11 for a mark that carries meaning), not the text ink
itself: a near-black hatch at 1.25 px every 6 px darkened the pale cells and a white
one lightened the dark cells, so the hatched arm read larger near zero and smaller
at the ends; the faint one keeps the arms' tones level while the
stripes stay plain to see. A value on a hatched cell sits on a chip of the plain fill,
its padding wide and half its padding taller than its line, so no stripe runs through
the text (the treemap's rule, section 211); its ink is chosen as before and clears
4.5:1. The legend's bar shows the same cue: over its upper arm lie hatched pieces a
hatch spacing wide, each with the hatch of the value at its middle, so the key reads
plain below 0 and striped above it. A sequential scale has one arm and stays
unhatched, and the light and dark themes are unchanged: their poles are two hues
(blue and red) of about the same lightness, so their sign was never in doubt.

In draw.io a hatched rect is two cells, the fill and over it a cell in draw.io's own
pattern fill (`fillStyle=hatch`, or `cross-hatch` for both directions, its lines in
`fillColor` on a clear ground, `hachureGap` and `fillWeight` the theme's spacing and
width, `hachureAngle` −45 or 45 so the stripes run as the SVG's), both editable. Until
now draw.io dropped every hatch, so mono bars and treemap tiles in draw.io gain it too;
pie and donut slices and sankey bands gain theirs in section 238.

Measured on the examples in mono-light and mono-dark: of the latency change's 32
cells the 18 above zero are hatched and the 14 below are plain, the nearest pair
across zero (−22.3 and +22.7) one grey level apart, and labels under 4.5:1 stay at 0. The
deploys-by-hour heatmap (sequential) and both heatmaps in light and dark are byte for
byte unchanged, as are the bundled examples, which render in light. Sources: the
dataviz method's diverging rule (two arms, a neutral midpoint, one secondary encoding
where colour cannot carry the reading); WCAG 2.2 success criterion 1.4.11; Brewer
(1994) on diverging schemes. Test: `in_mono_a_diverging_cell_carries_its_sign_in_a_hatch`
(equal fills and opposite cues for −20/+20 and −35/+35 in both mono themes, the hatch
3:1 off its cell, the value on a chip inside its cell, the legend hatched right of 0
only; fails on the old ramps) (rdg-chart) and
`a_hatched_rect_is_its_fill_then_a_pattern_cell_over_it` (rdg-render-drawio).

## 234. A scatter's series differ by marker shape, not by grey alone (2026-12-24)

A reader review of the service latency chart in mono-dark and mono-light could not
tell its two series apart: User-facing and Background workers were the same dot in two
greys, and even at 250 % zoom the "notifications" dot (Background) and the
"catalog" dot (User-facing) read as one kind. Section 227 widened the greys (the first
two slots are the end grey and the third, 0.31 OkLab lightness apart), but lightness is
weak on a mark 8 px across, and bars and areas get a hatch in mono for exactly this
reason while a point has no room for one. The dataviz method asks that identity is
never carried by colour alone.

So a scatter's series now differ by marker shape as well as colour: by series slot, a
dot, a square, a triangle pointing up and a diamond, repeating. This holds in every
theme, not only the mono ones: a hatch is a mono-only device because a bar has room for
it in any theme and its area carries colour well, but a point is the mark where hue is
weakest (8 px of colour), and a shape costs nothing in a colour theme while it keeps
the series apart in print, in greyscale and for a colour-blind reader. Slot 0 stays the dot, so a single-series scatter and every quadrant
chart are unchanged. Sizes follow the dot (radius 4, 8 px across): a triangle, its
centroid on the point, and a diamond have the dot's area (10.8 × 9.3 px and 10.0 px
across); a square at the dot's area would be 7.1 px, under the 8 px the dataviz mark
specs ask of a marker, so it is as wide as the dot (8 px, 1.27 times the area). Each
keeps the 2 px surface ring (its outline pushed a ring's half outward, mitred, so the
visible fill is exactly the glyph), so overlapping marks of different shapes still part
cleanly. A label keeps off a dot's ring and off every corner of a glyph's fill, which
for a square or diamond is the same circle as a dot's, so labels stand as far beside
every shape (the triangle's base corners reach 0.2 px further); an axis still ends where
the whole mark, ring corners included, stays inside the plot.

The legend shows each series' marker in place of the square swatch, in its colour at
the points' opacity, centred where the swatch was. Bubbles keep the dot in every series,
and their legend shows dots: a bubble's area is its size, and readers compare areas
across different shapes unevenly, so a square bubble would read larger than a round
one of the same size; their series stay apart by colour, a legend and their labels, and
their marks are large enough (6 to 28 px) for colour to carry. draw.io gets the markers
as its own shapes, `rounded=0` for the square, `triangle;direction=north` and
`rhombus`, with `fillOpacity` and the surface stroke, so each stays an editable cell; the
scene has one new primitive for them (`Marker`, a glyph in a box), written by both
writers.

Measured on the examples: service latency's five Background workers become squares in
all four themes and its legend shows a dot and a square; every label and tick keeps its
place (the text of the SVG is byte-identical). The bubble markets and quadrant examples
are unchanged in every theme. Test: `series_differ_by_marker_shape_and_each_legend_swatch_matches`
(three series in light, dark, mono-light and mono-dark: one shape per series, dot,
square, triangle, and each legend swatch the shape of its series; fails on the old
circles and square swatches), `every_marker_is_at_least_the_dot_across_and_about_its_area`,
`bubbles_stay_dots_whatever_the_series` (rdg-chart). Sources: the dataviz method
(identity never by colour alone; markers of at least 8 px in a 2 px surface ring;
composite encoding of hue and shape) and d3's `symbol` set (circle, square, triangle,
diamond at one area).

## 235. In mono, a tree's teams keep their own cue (2026-12-24)

A reader review of the engineering org chart in mono-light and mono-dark found its
subtitle's promise, "one team colour per director", broken: with `branch_colors`
each card takes an 18 % tint of its branch's palette slot over the canvas (section
212), and a tint of a grey keeps 18 % of the gap between the greys. The three teams
came out `#d8d8d8`, `#e6e6e6` and `#eeeeee` on white, the VP `#ececec`; on black
`#2e2e2e`, `#262626` and `#1d1d1d`. Security and the VP were the same card, and no
two teams stood further apart than 1.2:1. The palette greys themselves (section 227)
are fine; the tint is what collapses them, as it would collapse any palette whose
slots differ in lightness alone.

The mono themes already say how their slots are told apart: grey plus hatch (none,
45°, 135°, both by slot), the hatch drawn in whichever ink contrasts more with the
grey. The treemap keeps its hatch off the text by setting labels on a chip of the
plain fill (section 211). A card is mostly text, so a hatched card would be a hatched
rim around a chip whose width changes with every name, a ragged picture. The three
other cues were compared on the example. An outline in the slot grey separates greys
only 1.6:1 apart (`#141414` from `#393939`), and dashed outlines mean an open role in
an org chart. A thin left bar has the same 1.6:1 problem, and no room for a hatch.
A strip across the card's top has room for both.

So now, in a theme that hatches (`chart.hatch`, the themes whose palette is greys), a
card with a colour, its branch's or its own, also wears that colour in full as a band
across its top, `tree.band` (6 px) tall, rounded with the card's top corners, carrying
its branch's hatch; the card grows by the band and its text sits under it, centred in
the rest. The top node, uncoloured, has no band. Every team then differs from every
other in pattern (solid, 45°, 135°, both), and from the top node by having a band;
each band stands at least 3:1 off the canvas, the greys' own guarantee (mono-light
18.4, 6.0 and 11.6:1 for the three teams; mono-dark 17.7, 6.0 and 10.7:1). The tint
stays, and the text inks on it are unchanged (4.5:1 and up). The coloured themes keep
their tints alone: dark's and light's hues tell the branches apart, and a band there
would only repeat them; their output is byte for byte the same, as is every tree
without `branch_colors`, such as the rdg source tree.

In draw.io the card becomes a container cell holding the band, so the band moves with
its card and the connectors still attach to the card; the band's hatch is a second
cell over it in the same container, as for any hatched rect (section 233).

Measured on the engineering org: in mono-light and mono-dark 19 of 20 cards carry a
band, the drawing goes from 848 × 530 to 848 × 560 px (6 px for each of the five cards
down its tallest column), and the teams read apart at a glance; light and dark are
unchanged. Test: `in_a_hatching_theme_each_branch_keeps_its_own_cue` (rdg-chart): in
both mono themes, cards of one branch share a cue; cards of different branches, or a
branch and the top node, differ in hatch, in having a band, or in greys at least 3:1
apart; every band clears 3:1 on the canvas and every text line 4.5:1 on its card; the
coloured themes draw no bands. It fails on the old code, where no card had a band.

## 236. Every mark setting clears 3:1, not only the series slots (2026-12-24)

Section 227 put the series slots at 3:1, but a theme colours marks in other settings
too, and a reader review of the mono pictures found two of them still near the
canvas: the kanban's low priority `#d4d4d4` (1.5:1 on mono-light's white card,
`#404040` 1.6:1 on mono-dark's `#1f1f1f`), so a "Low" card looked like a card with no
priority although the word was printed, and the waterfall's rise `#a3a3a3` (2.5:1),
whose hatch carried it but whose edge was weak. A walk over every chart colour
setting of the mono and dark themes found 10 under 3:1, those two among them: 5 in
mono-light, 3 in mono-dark and 2 in dark.

A mark here is anything that stands for a datum or a relation between data, and it
needs 3:1 against what it stands on (WCAG 1.4.11): a kanban bar against its card, the
over-limit pill against its lane, everything else against the canvas. That covers
"Other", the diverging poles, the funnel's stages (the stretch of the sequential ramp
the funnel uses), the waterfall's rise, fall and total, the kanban priorities, the
journey's score dots and line, the tree's connectors, the gantt's dependency arrows,
milestones and today line, and the git graph's cherry-pick arrows. Three kinds of
setting are out, each for its job. Tints only fill an area behind text: gantt bands and
weekends, kanban lanes and cards, tree fills, journey bands and cards, tag pills.
The heatmap's ramps fill cells that carry their own values, and their low end and
diverging midpoint mean "nothing", so they meet the canvas by design. Furniture is
the axis, the grid, the timeline's stems (a leader from a label to its own dot) and
the waterfall's connectors (axis ink).

Light and classic keep theirs. Their under-3:1 settings come from the same validated
reference palette as the four series hues section 227 kept, and stand on the same
footing under the relief rule: the kanban's status colours (high `#f18a59`, medium
`#fbb315`, low `#9ca3af`) always print their word, the journey's lighter dots
(`#e69797`, `#c9ced6`, `#89afde`) carry their score, "Other" (`#9ca3af`) and the funnel's
last stage are named by a label, and the tree and journey lines and the gantt and
cherry-pick arrows (`#9aa3b2`, `#8792a2`, classic's `#94a3b8`) are connectors. That was
decided with the user (2026-12-24), as for the series hues; recolouring them would
restyle ten bundled light examples, and a darker amber made the light kanban a
slightly worse picture. The test names these settings in one list for light and
classic and holds every other theme to 3:1.

What changed, with the contrast on the surface named above:

- **mono-light**: kanban priorities step through the four series greys in order,
  urgent `#141414`, high `#393939`, medium `#636363`, low `#919191` (18.4, 11.6, 6.0 and
  3.15:1; were `#0a0a0a`, `#525252`, `#a3a3a3` 2.5:1, `#d4d4d4` 1.5:1). The waterfall's
  rise is `#919191` (3.15:1, was 2.5:1); fall and total keep `#525252` and `#262626`.
  Journey scores were `#737373`, `#b1b1b1` 2.1:1, `#d4d4d4` 1.5:1, `#8a8a8a`, `#262626`;
  now the neutral 3 is the lightest grey, `#919191`, each step out is darker, 2 and 4
  `#636363`, and the ends darkest, 1 `#393939` and 5 `#141414`, the good end darkest of all.
- **mono-dark**: priorities `#f2f2f2`, `#bebebe`, `#8d8d8d` and low `#6c6c6c` (14.7, 8.9,
  5.0 and 3.1:1 on the card; were `#fafafa`, `#a3a3a3`, `#737373`, `#404040` 1.6:1). Low
  is not the fourth series grey `#606060`, which is 3.15:1 on the canvas but 2.6:1 on
  the card, lighter than the canvas. Journey scores mirror mono-light's: `#bebebe`,
  `#8d8d8d`, `#606060`, `#8d8d8d`, `#f2f2f2` (were `#565656` 2.7:1 and `#404040` 1.9:1 among them).
- **dark**: "Other" and the journey's neutral score `#545f6d` (3.1:1, was `#4b5563`
  2.7:1). Its status hues, inherited from light, already clear 3.3:1 and more on its card.

The funnel's stages already clear 3:1 in mono and dark at `funnel.last` 0.45, so it
stays. An ordered scale stays ordered: where lightness is the only cue (the mono
themes) each priority stands further off its card than the next.

In the pictures every low bar now shows, in mono-light and mono-dark alike, and the
three greys of the priorities read apart; the waterfall's rise holds its edge and is
still clearly the lightest bar; the journey's score-3 dot is a dot again. The bundled
examples render in light, so none of them changes. Test:
`every_mark_setting_stands_off_its_surface` (rdg-chart, chrome), beside
`every_series_colour_stands_off_its_canvas`: it walks these settings in every theme,
relieves light's and classic's by name, checks the priorities' order in the mono
themes, and lists the 10 misses on the old mono and dark themes.

## 237. A treemap tile too narrow for its one-word name shows it cut short (2026-12-24)

Section 230 never cut a one-word name, so a tile a character or two too narrow for its
name fell to its value alone. In the rdg treemap that left 13 tiles showing only a
number (annotate 1,357 at 52 × 108 px, spread 1,249, sugiyama 977, sankey 806,
timeline 629, heatmap 577 and others), and a reader of the static picture could not
tell which module was which: the number names nothing, and there is no hover on paper.
The theme's one treemap label size (11 px) is also its smallest chart text, so a
smaller font was not available.

Now a one-word name may be cut short too, on the same rung as before (after the whole
name, before the value), as long as the cut keeps 4 letters, or 60 % of a word too short
for that (3 of 5), and never under 3; the multi-word rule (every word but the last whole,
at least half the last word and 3 letters) is unchanged, as is the check that no other
label in the chart starts with what is kept, so "time…" for timeline is refused beside
the leaf "time" and that tile keeps its value. A one-word name stands alone, so it keeps
more of itself than the last word of a longer name, whose earlier words already name
the tile. The cut name goes over the value when both fit, and alone when only one line
does; tiles that still fit neither keep their value or nothing, and every tile keeps
its tooltip. A tile that fitted a label before shows the same one.

Two other ways were weighed and left out. Turning the name 90° on tall narrow tiles
would reach two more tiles here (sequence 37 × 88 and main 32 × 80), but every other
chart kind keeps its text level (bar, heatmap, waterfall and quadrant all say so),
turned text reads more slowly, and in draw.io a tile's lines are one value, so the name
cannot turn while the value stays level. Hyphenating a word across two lines
("anno-/tate") needs a dictionary to break at syllables, and a guessed break reads
worse than a clean stem with an ellipsis.

Measured on the examples, tiles showing their value alone, before and after: lines of
Rust in rdg 13 of 43 to 4 (now annot…, spre…, sugi…, disp…, sank…, timel…, heatm…,
sce… and render-svg's oth…, each over its value; sequence, mindmap, time and main
are too narrow for 4 letters or 60 % and keep their values); the cloud bill 1 of 15
to 1 (Backups, 37 px wide, would keep only "Bac"). Every other tile and every header
is unchanged, in all four themes. Test:
`a_one_word_name_too_wide_for_its_tile_is_cut_short_not_dropped` (a 44 × 88 px leaf
named "sugiyama" shows "sugi…" over its value, and "sugi…" alone with one line of room;
"time…" is refused beside "time"; it fails on section 230's rule, which showed the
value alone), with `a_name_is_cut_short_only_where_it_still_names_its_cell`,
`a_tall_narrow_leaf_shows_some_label_never_nothing` and
`labels_never_exceed_their_cell` updated (rdg-chart).

## 238. draw.io carries a mark's hatch whatever its shape (2026-12-24)

In the mono themes the hatch is what tells series apart, and the SVG draws it on
every mark that has one: bars, cells and tiles, but also pie and donut slices and
sankey bands. The draw.io writer drew it only on rects (section 233). A mono sankey
in draw.io lost the hatch that ties each band to its team, and mono pie and donut
slices lost theirs.

The comment that kept bands plain said draw.io patterns fill only rects. draw.io's
source says otherwise. `mxShape` reads `fillStyle`, `hachureGap`, `fillWeight` and
`hachureAngle` from any cell's style and hands them to its canvas in
`configureCanvas`, outside sketch mode as in it; `mxSvgCanvas2D.updateFill` then
fills whatever path the shape draws with `getFillPattern`'s `<pattern>`, rotated by
`90 + hachureAngle`. A stencil (`shape=stencil(...)`) draws through `mxStencil`,
whose `fill` and `fillstroke` ops call the same canvas, and the pie, ring and donut
shapes (`mxShapeBasicPie`, `mxShapeBasicPartConcEllipse`, `mxShapeBasicDonut`) build
their outline and call `fillAndStroke` on it. So the pattern fills a stencil or a
slice as it fills a rect (draw.io 33.0.9, `mxgraph/src/shape/mxShape.js`,
`util/mxSvgCanvas2D.js`, `shapes/mxBasic.js`).

So every hatched mark is now written the way a hatched rect is: its own cell, then
right after it, under the same parent and on the same geometry, a cell
`<id>-hatch` of the same shape with `fillColor` the hatch ink and the pattern style
(one helper for every shape, so the angle is the rect's: −45 for 45° and both, 45 for
135°, the SVG's direction). A band's pattern cell is its stencil again, filled; a
slice's is the same `mxgraph.basic.pie` or `partConcEllipse` with the same angles.
Where the mark has a stroke (a band's 3:1 outline, a slice's separator) the pattern
cell carries it too, because the SVG draws that stroke over the hatch; the stroke
then lies twice on one line in one opaque ink, which looks as once. Both cells stay
editable, and the mark keeps its tooltip. No hatched band or slice sits in a frame
today, but the pattern cell takes its mark's parent whatever it is, as the tree's
bands already do.

Measured with the debug `rdg` on six examples in mono-light and mono-dark, the
draw.io holds as many pattern cells as the SVG holds hatched fills: cloud cost
allocation 13 (10 band stencils, 3 node rects), incident causes 3 pie slices, cloud
spend 3 ring slices, engineering org 10 band rects, each inside its card's container,
cloud costs 21 bars, latency change 35 cells and legend pieces; before, the first
three had 3, 0 and 0. Every pattern cell follows its mark, with its parent and
geometry; every parent exists and comes first, and every child's geometry lies
inside its parent. With the pattern cells dropped, each file is byte for byte the
old writer's. In light, dark and classic all eighteen files are unchanged, as are the
bundled examples, which render in light. Not checked by eye: no draw.io renderer was
at hand. Test: `a_hatched_band_or_slice_gets_a_pattern_cell_of_its_own_shape`
(rdg-render-drawio; the cloud sankey, a pie and a donut in both mono themes: each
hatched band or slice has one pattern cell after it, on its geometry and outline, in
its hatch, and the file holds one pattern cell per hatched mark; on the old code the
first band has none).

## 239. A treemap tile's text runs the way the tile does (2026-12-24)

Section 237 kept every tile's text level and cut the name of a tall narrow tile short,
or showed its value alone. The user asked for treemap text to follow the tile's
direction and size instead, so for treemap leaves this supersedes 237's clause that
weighed turning the name 90° and left it out: the house rule that chart text never
turns yields here, for treemap leaves only. Group headers stay level, and every other
kind keeps its text level as before (bar, heatmap, waterfall and quadrant still say
so).

Now a leaf's label ladder (sections 230 and 237: name over value; name alone; cut name
over value, then cut name alone; value alone; nothing) runs twice: level, in the
tile's inner width × height, and turned a quarter to read bottom to top, in its inner
height × width. The label turns only when that shows more, judged in this order: a
full name beats a cut one; a name with its value beats a name alone; any name beats
the value alone; the value beats nothing; then, of two cut names, the one keeping more
letters. A tie stays level, so wide and square tiles, and every tile that already
shows its full name and value level, do not change. The cut-name rules, the padding,
the ink chosen by contrast and the tooltip are as before, in whichever direction wins.
A turned label starts at the tile's bottom-left corner, inside the padding, and reads
upward, mirroring the level label's top-left start: the name's line comes first,
nearest the left edge, the value's line to its right. On a hatched (mono) tile the
chip of plain fill turns with the text, standing at the bottom-left, so the hatch
still never runs through it.

In the SVG each turned line is `rotate(-90 x y)` about its own start, through the
scene text's existing `rotate` field. In draw.io the tile is still one editable cell
holding its lines, with `horizontal=0`: draw.io's source lays such a label out in the
cell's box with its sides swapped and turns it -90° about the box's centre
(`mxCellRenderer.getLabelBounds` swaps the bounds for `isPaintBoundsInverted`,
`mxShape.getTextRotation` adds `mxText.verticalTextRotation`, -90), so with
`align=left` and `verticalAlign=top` the label's left is the box's bottom and its top
the box's left; the writer measures `spacingLeft` from the bottom and `spacingTop`
from the left edge, which puts the text where the SVG has it (draw.io 33.0.9,
`mxgraph/src/view/mxCellRenderer.js`, `shape/mxShape.js`, `shape/mxText.js`). The
rectangle itself is not inverted (`mxShape.isPaintBoundsInverted` follows `direction`
only). Not checked by eye: no draw.io renderer was at hand.

Measured on the examples (the same in all four themes), before and after, tiles
showing their full name, a cut name, their value alone, and turned text: lines of Rust
in rdg 30, 9, 4, 0 to 40, 3, 0, 11 (annotate, spread, sankey and sugiyama now show
their names with their values; dispa… keeps one more letter than disp…, over its
value; sequence, mindmap, time and main, which showed only numbers, and scene, which
showed sce… over its value, now show their whole names alone; render-svg's other shows
"other 858"; timel… and heatm… are wide tiles and stay level and cut); the cloud bill
12, 2, 1, 0 to 14, 1, 0, 2 (NAT gateways shows its whole name over 16, where it was cut
to "gatewa…"; Backups shows its name where it showed 9; Load balance… stays level).
A tile that now shows its name without its value still names it, with the value, on
hover. That order, a full name alone over a cut name with its value, was put to the
user and decided (2026-12-25): the full name wins, so this is settled, not an open
question. Test: `a_tall_narrow_tile_turns_its_label_when_that_shows_more` (a 44 × 120 px
leaf named "sugiyama" shows its whole name over its value, turned, where section 237
showed "sugi…"; the same tile lying down and a square one stay level; in a chart the
turned lines start at the tile's bottom-left), `labels_never_exceed_their_cell`, now
over turned boxes in all four themes (and every mono chip inside its tile), and, in
rdg-render-drawio, `a_turned_treemap_label_is_a_vertical_label_from_the_tiles_bottom_left`
(a turned leaf's cell, or its mono chip, carries `horizontal=0` with its insets from the
bottom and left edges; level cards carry none). On the old code the first test shows
"sugi…" level and the draw.io test finds no turned cell.

## 300. An SVG can answer "what talks to this?" when you point at a node (2026-12-24)

`interactive: true` at the top of the YAML (or `--interactive` on the command line, which
adds the same set to whatever the YAML asks for) turns on the recommended interactive
effects in the SVG output: **highlight**, **tooltips** and **steps** (section 303). A mapping picks them one
by one: `interactive: {highlight: true, tooltips: false}`; a key the mapping does not know
is an error. The expansion of `true` lives in one place (`Interactive::RECOMMENDED` in
rdg-schema), so later effects join it there; **flow** (section 302) is motion and
stays out of it, asked for only by name. With any effect on, SVG output uses the built-in
renderer: the draw.io CLI export cannot carry it (a `→` note says so). The .drawio output
does not change (flow aside, section 302). Sequence diagrams have their own structure on
the same terms (section 304).

**Off, nothing changes.** With `interactive` unset or `false` the renderer writes none of
the structure below: every bundled example renders to exactly the bytes it did before,
SVG and .drawio (checked by rendering all of them before and after and comparing bytes).

**The structure (only when on).** The drawn geometry and its paint order stay exactly as
before; the renderer only adds wrappers, so the picture at rest is unchanged.

- The root `<svg>` gets `id="rdg-<hash>"` (8 hex digits, FNV-1a over the title and the
  node ids, so it is the same on every render and two diagrams on one page do not clash),
  `class="rdg"`, `role="graphics-document"` (not `img`, which would hide the focusable
  items) and `aria-roledescription="diagram"`.
- Layers in paint order: `<g class="rdg-groups">`, `rdg-edges`, `rdg-dots`, `rdg-nodes`,
  `rdg-labels` (edge labels and step badges), `rdg-legend`. Labels keep their own layer
  above the nodes, as before, and point at their arrows instead of sitting inside them.
- Each node: `<g class="rdg-node" id="rdg-<hash>-n<k>" data-id="<id>" tabindex="0"
  aria-label="<heading>">`. Each arrow: `<g class="rdg-edge" id="rdg-<hash>-e<k>"
  data-edge="e<k>" data-from data-to [data-step] tabindex="0" aria-label="A to B: label">`
  around all its strokes (`data-from` and `data-to` as written, also for an arrow drawn
  reversed to break a cycle). A bus junction dot: `class="rdg-dot"` with `data-edges`
  naming every arrow with a stroke ending at it. A label: `<g class="rdg-label"
  data-edge>` (leader, box, text); a badge: `<g class="rdg-badge" data-edge>`. A label
  or badge said once for several arrows (a fan arrow's, or one text folded for three
  arrows from one node) names all of them in `data-edge`, separated by spaces, so it
  stays lit with any of them. A group: `<g class="rdg-group" data-group="<id>">`.

**Tooltips.** A `<title>` as the first child of each node group: the heading, then the
technology and the `metadata` note when present, one per line; for an arrow
"From → To: label". The `aria-label`s stay either way.

**Highlight, script tier.** A `<style>` and a CDATA `<script>` inside `<defs>` (about
6.5 KB together with sections 301 and 304; every CSS rule scoped by the root id; no fetches, no
`eval`; plain ES2017). Hover or keyboard-focus a node: it, its arrows (with their labels,
badges and dots) and its direct neighbours stay at full strength, every other node, arrow
stroke, label, badge and dot fades to 0.18, and so do the legend rows that describe
nothing lit (section 301); groups go to 0.5, and the legend's heading stays. An arrow fades
stroke by stroke, not as one group, so one stroke of it can stay lit while the rest
fades (the shared trunk below). Hover an arrow (or its label):
the arrow, its labels, badges and dots and its two end nodes stay; moving between its
stroke, its label and its badge rebuilds nothing, since they show the same thing. Click, or Enter or
Space on a focused item, pins it: it stays when the pointer leaves, and hover does nothing
while pinned; clicking it again, clicking the background or Esc clears. At start-up the
script adds a transparent 12 px hit path over each stroke of every arrow (the file carries
no bytes for them), and a top layer `<g class="rdg-top" pointer-events="none">` that holds
`<use>` copies of what is lit while something is focused (arrows, dots, nodes, then labels
and badges, in paint order), so a focused item that something dimmed overlaps is seen
whole; originals never move, so tab order and hover stay. No copy may take the pointer:
the layer's `none` is inherited, so nothing inside a raised item sets `pointer-events` of
its own (a transparent stroke is hit by default). The hit paths once did, and a still
pointer on an arrow flickered: the copy took the pointer, the highlight cleared, the copy
went, the arrow took it again (135 class changes in 1.5 s; now it is built once). While its copy shows, a raised
original paints nothing (`.rdg-up`: fill and stroke opacity 0, pointer events kept), so a
translucent fill (the tinted cards, 0.122) is not laid twice and a lit item looks exactly
as at rest; the rule is scoped by the root id, which the copy, a clone in its own shadow
tree, has no ancestor of. Measured in Chrome on "Classify severity" (triage flow): the
card's fill reads (216, 232, 229) at rest and lit, and (193, 220, 213) lit without the
rule, the darker green of the browser finding. Fill and stroke opacity rather than
`opacity`, which eases: the original would blink back in over 150 ms when the copy goes. Opacity changes take 150 ms, none under
`prefers-reduced-motion: reduce`. A focused node or arrow shows a 2 px outline in the
theme's text colour, which stands out from the canvas in light, dark and mono themes.

**A node's entire flow.** Hold the primary button, a finger or a pen on a node for 450 ms
without moving more than 8 px (or press Shift+Enter on a focused one) and everything that
leads to it and everything it leads to lights, pinned like a click: the click that ends
the press does not unpin it; clicking the node or the background, or Esc, clears. A short
click still pins the direct neighbourhood. It is part of `highlight`, with no switch of its
own; while a step shows (section 303) it does nothing. The rule (`walk` in the script):

- Back edges first: a depth-first walk over all arrows in document order, from the nodes
  nothing enters, then from any left over; an arrow to a node still on the walk closes a
  loop.
- Up: from the node, arrows walked backwards, back edges skipped; those nodes and only the
  arrows walked light, so an ancestor's other branches stay dark.
- Down: from the node, arrows walked forwards; every arrow leaving a reached node lights,
  but the walk does not go on from a node of the way up or the start. A retry shows its
  return arrow without pulling in what else its target leads to.

On `interactive_ci_pipeline`: "Push to main" lights all 15 nodes and 17 arrows; "Deploy to
staging" 14 nodes and 13 arrows (not "Flaky retry"); "Flaky retry" 8 and 8, with its retry
arrow back to "Run tests" but nothing past the "yes" of "Tests pass?"; "Failed" 12 and 13 (not the
approval branch, nor the retry arrow). On a touch screen the press opens no context menu and
selects no text (`user-select: none` on nodes where a coarse pointer exists, so a mouse-only
machine can still select a node's text).

**Highlight, CSS tier.** Where scripts are stripped but CSS runs (an SVG inlined through
`innerHTML`), the root never gets the `rdg-js` class the script adds, and rules scoped
`#id:not(.rdg-js):has(.rdg-node:hover)` (and the same for arrows and keyboard focus) fade
every other node, arrow, label, badge and dot, and a sequence diagram's notes and frames;
no neighbour knowledge needed.

| Place | CSS `:hover` | inline `<script>` | What works |
|---|---|---|---|
| SVG opened directly in a browser | yes | yes | everything |
| SVG inlined in HTML (parsed with the page) | yes | yes | everything |
| SVG inlined via `innerHTML` (React, many doc sites) | yes | no | CSS tier, tooltips |
| `<object>` / `<iframe>` | yes | yes (unless sandboxed) | everything |
| `<img src>`, GitHub README, Confluence, draw.io import | no | no | the static picture |

**A bus's shared trunk lights with every member.** A bus's trunk (the heavy stroke a
fan's members share between their junction dot and the shared node, section 64) is drawn
inside one member's arrow group, so it used to light only with that member: hovering
another member (or its source node) lit its branch, the dot and the shared node, and the
arrow seemed to stop at the dot. Now every stroke a bus shares (the heavy strokes of
`trunk::strokes` and the thin stroke under the trunk's head) carries `data-edges` naming
the trunk and every member that rides it (`trunk::riders`: a member that branches off at
or after the stroke's end, or joins at or before its start), and the script lights such a
stroke whenever any arrow it names is lit, raising it with the rest. Hovering the shared
stroke itself (or the junction dot) lights every member, their ends, labels and badges.
The CSS tier still fades whole arrows.

Not yet: keyboard focus follows paint order (groups' titles, every arrow, every node, the
legend).

Tests: `interactive_off_writes_no_structure`, `interactive_on_wraps_every_node_arrow_label_and_badge`,
`interactive_picks_one_effect_at_a_time`,
`interactive_a_raised_copy_never_takes_the_pointer`,
`interactive_a_shared_trunk_stroke_names_every_member_of_its_bus` (rdg-render-svg);
`interactive_takes_a_switch_or_a_mapping_and_rejects_unknown_keys` (rdg-schema).
Examples: `interactive_fan_services`, `interactive_triage_flow`.

## 301. A legend row or a group's title lights what it stands for (2026-12-24)

With highlight on (section 300), the legend and group titles join the things a reader can
point at.

**Legend rows.** Each legend item becomes `<g class="rdg-legend-item" data-category="<c>"
tabindex="0" aria-label="Legend: <label>">` for a category swatch, or the same with
`data-style="<label>"` for an arrow style. Its members carry the same key: every node the
row was built from carries `data-category` (the rule is one function, `look::legend_category`:
a box, not a logo or a marker, not wearing a custom `color:`, keyed by its category), every
arrow whose style has a legend label carries `data-style` (`look::legend_style`; rows are
keyed by that label, since the legend merges styles that share one, such as `data` and
`stream`). Hover, focus or click a row: the nodes of that category, or the arrows of that
style with their labels, badges, dots and shared strokes, stay lit with the row itself;
everything else fades. The whole row is the target, the gap between swatch and text
included: the script lays a transparent rectangle over it (no bytes in the file). The keys
are written only when a legend is drawn, on sequence diagrams too (section 304).

**The legend follows the highlight.** Whatever is lit (a node, an arrow, a group's title, a
row, a held node's flow, a step), the rows that describe a lit item stay full: a category's
row when a lit node has it, a style's row when a lit arrow has it. Every other row fades to
0.18 like the rest of the picture; the heading stays full, since it names the rows still
lit. In step playback the rows follow
the current step, not the earlier ones.

**Group titles.** A group's title text (and its icon) is wrapped in `<g
class="rdg-group-title" data-group="<id>" data-nodes="n2 n3" data-groups="g0 g1"
tabindex="0" aria-label="Group <label>">`; the group's own `<g class="rdg-group">` gets
`id="rdg-<hash>-g<k>"`. Only the title is a target: a pointer crossing the box's empty
area between nodes does not flip to the group. Pointing at it treats the group as one
super-node: its member nodes (nested groups included, `data-nodes` by node element id),
all their arrows, and the nodes those arrows reach outside the group stay lit, with the
group's box and the boxes nested in it (`data-groups`); the rest fades. A group with no
title has no target.

Pinning (click, Enter or Space), Esc and the background click work as for nodes; the lit
nodes, arrows, labels and dots are raised as for nodes, the boxes and rows are not (a raised
box would cover the lit nodes inside it).

Tests: `interactive_legend_rows_and_their_members_share_keys`,
`interactive_a_group_title_names_its_members` (rdg-render-svg). Examples:
`interactive_fan_services` (a group and the theme's legend), `interactive_triage_flow`
(`legend: true`), `interactive_event_flow`.

## 302. Dashed arrows can march from source to head (2026-12-24)

`interactive: {flow: true}` (alone or with the other effects) animates every dashed arrow
(async, data with a dash, error, any arrow whose look has a dash pattern): its dashes march
from its source towards its arrowhead, one pattern period per 0.8 s, linear, forever. It is
**not** part of `interactive: true` or `--interactive`: motion stays opt-in.

**SVG.** Every stroke of a dashed arrow gets `class="rdg-flow"` and its own custom
properties, `style="--o:3.2;--p:10"`: `--o` is the stroke's anchored dash phase (the
`stroke-dashoffset` that `fit_dash` gives it, section 62; omitted at 0) and `--p` one
period of its pattern. One rule, `#rdg-<hash> .rdg-flow{animation:rdg-<hash>-flow .8s linear
infinite}`, and `@keyframes rdg-<hash>-flow` from `stroke-dashoffset: --o` to `--o − --p`,
both named by the root id so two diagrams on a page do not share them. A falling offset
moves the dashes along the path; the path runs from the arrow's source to its target, and
when the arrow's head is drawn at the path's start only (`head: none` with a `tail`), `--p`
is negative and the dashes march the other way, to that head. The phase each stroke is
anchored to at rest is the animation's first frame, so nothing jumps when it starts. The
animation sits inside `@media (prefers-reduced-motion: no-preference)`: under reduced motion
the arrows stand still, exactly as drawn without flow. It is pure CSS and needs no script,
so it also plays where the SVG is shown as an image (`<img>`, a GitHub README). With flow on
and highlight off, the file carries only what flow needs: the root `id`, the style and the
per-stroke properties; no layers, no `class="rdg"`, no script. A legend's sample line stays
still.

**Only lit arrows move.** With `highlight` or the step control in the file, its script moves
the dashes and the style's march stands down (`rdg-still`): the style cannot reach a raised
copy, so the arrow pointed at stood still while the faded ones went on. While anything is lit
(a hover, a pin, a held node, a legend row, a group, the current step) only the lit strokes
move; faded ones, and in step playback the half-faded earlier steps, stand. Dashes stop where
they are. When the light goes out they start from there and run half as fast again until
they are in step with the others, at most 1.6 s, so no pattern jumps. Streaks (section 303)
fade out to the plain line in 150 ms, as the arrow fades, and come back in 300 ms. With
highlight on but the script stripped, hovering pauses the march of the arrows it fades.

**draw.io.** With flow on, every dashed edge cell of the .drawio gets `flowAnimation=1;`,
which the draw.io viewer, lightbox and its SVG export animate (from the cell's source to its
target). A dashed stroke cell that section 62 writes from its far end to land its dashes is
written in the arrow's own direction instead, so it flows the right way. With flow off the
.drawio is byte-identical to before.

Measured: with every effect off all 108 bundled outputs are byte-identical. Flow adds 218
bytes of style and about 25 bytes per dashed stroke (fan services: +469 alone). On top of
highlight and tooltips it also brings the script that moves only the lit arrows (+2,501).

Tests: `interactive_flow_marches_every_dashed_stroke_towards_its_head` (rdg-render-svg),
`flow_marks_exactly_the_dashed_edges_and_nothing_else_changes` (rdg-render-drawio),
`interactive_takes_a_switch_or_a_mapping_and_rejects_unknown_keys` (rdg-schema). Example:
`interactive_event_flow`.

## 303. A numbered diagram can be played one step at a time (2026-12-24)

A numbered diagram (`numbered: true`, or arrows with their own `step:`) already badges each
arrow with its step. `interactive: {steps: true}`, and `interactive: true` (it joins the
recommended set: it shows nothing on a diagram without steps and never moves unless the
reader presses play), lets a reader play those badges as a story.

**The order.** The distinct step texts of the drawn arrows, in the order the badges read:
by number, a branch after its trunk, so `16a` comes after `16` wherever it was declared, and
`3.2` before `3.10` (runs of digits compare as numbers, the rest as text). The members of a
set carry one step, so they are one step; two arrows given the same `step:` are one step
too. The renderer writes the order on the root, `data-steps="1 2 3 16 16a 17"`; each arrow's
group carries its `data-step` as before (section 300). Step labels hold no spaces (a number
and an optional branch, at most 6 characters), so the list is space-separated.

**What each step shows.** Step 0, before the first, is the resting picture. At step k the
step's arrows (every stroke, the shared strokes of a bus they ride, their labels, badges,
far-end badges and junction dots) and the two end nodes of each are at full strength and
raised over anything covering them (`<use>` copies in a top layer, as highlight raises),
with the legend rows that describe them (section 301);
the arrows of earlier steps and the nodes they touched sit at 0.5, so the path so far
reads as history; every other node, arrow, label, badge, dot and legend row fades to 0.18,
groups to 0.5, the same fade as highlight's. Opacity changes take
150 ms, none under `prefers-reduced-motion: reduce`.

**The control.** The script draws it (the file carries no bytes for it beyond the script
and style): a pill, 20 px high, with ◀ (previous), ▶ / ❚❚ (play, pause), ▶| (next), the
count `2/7` (0.8 px tighter than the font sets it, in a slot as wide as the widest count),
an arrow for the arrows' animation and a power icon for all interactivity. With 17 steps it
is 120 px wide; it was 28 px high and about 150 wide, which weighed too much over a small
diagram. Its colours come from custom properties the
style sets on the root: the canvas background at 0.92 opacity for the pill, a border in
the theme's muted text colour, the step badge colour for the buttons, the text colour for
the count; a button that cannot act (previous at step 0, next at the last) dims to 0.35.
It sits 8 px inside the canvas at the first free spot of: the top-right corner, the
top-left corner, along the top edge from right to left (8 px at a time); the same 4 px
from the edge, at full size and at 0.8 and 0.65 of it; the bottom edge at full size. Free
means its rectangle (4 px of air around it) overlaps no node, label, badge, group title,
title or legend (their `getBBox`); the hairline under the title may pass behind it. With none
free, top-right. The smaller sizes are for a wide diagram shown small: over
`interactive_checkout_sequence` in a 630 px column the full control covered the legend and
a participant.
The top comes first because a tall diagram opens at its top: with the
bottom first, a reader of the CI pipeline (1,432 px tall) never saw the control. On a diagram
shown smaller than its own size (an inline SVG scaled to its column) the control grows
by the same factor, up to 4, and on one shown larger it shrinks, down to a quarter, so it
keeps its size on screen. Where the main pointer is a finger it is 1.4 times as large.

**Moving it.** The control can be dragged by any part of it, buttons too: a press that moves
4 px is a drag and does not click. It stays inside the picture, whole or, switched off, by
its one icon. A reload puts it back.

**The arrow icon** steps through the ways the arrows can move, and is drawn as the current
one: a plain grey arrow (off), a dashed one (`dashes`, section 302's march, only where some
arrow is dashed) and one with speed lines behind it (`streaks`). It starts at `dashes` where the file has `flow`
on and the reader has not asked for reduced motion, else at off; a click is the reader's own
wish. Under `prefers-reduced-motion: reduce` nothing moves: the icon is dimmed and does
nothing.

*Streaks* run along every arrow, solid ones too, from source to head. The line goes pale, 55 %
of the way to the canvas colour, and a stretch 64 px long in the arrow's own colour runs along
it with a tail that fades into the pale line; the next one follows 200 px behind, at 110 px a
second. The tail says which way it goes, on light, dark and mono and in a still. A streak is
0.8 px wider than the line, else it was faint on thin grey arrows. It is eight see-through
strokes, each 8 px longer than the last, laid over the drawn path by `stroke-dasharray`, so it
follows a hop's arc and a rounded bend exactly and stays under the labels. On a dashed arrow
it covers the gaps too, and the dashes show between streaks. It stops 8 px before a head and
runs into it. The pale line is a mixed colour, not a see-through one: where members of a fan
share a line, see-through ones added up to a darker stretch. Switched to another way, or off,
the arrow has its own colour back.

Streaks meet at a junction: every stroke of a fan starts from its distance along the fan, so
those of a bus's members arrive together and go on as one, and those of a fan-out leave
together. Each fan starts at a phase of its own, so the picture does not blink as one. An arrow
shorter than the gap between streaks is only pale for part of each round. In a picture shown
small they grow by the square root of the scale. Only the reader turns them on: they need the
script, and a page of them is too restless to open with.

Two earlier looks were dropped. *Waves*, a sine that bent the line itself, kinked at hops and
bends, tangled where members share a bus line, and a sine looks the same both ways. *Pulses*,
teardrops 1.4 px wider than the line on either side, showed the way but looked odd: the
line's thickness kept changing, which reads as a drawing fault. Also tried: a small lopsided
wave (reads as a shaky line) and chevrons (turn askew on a hop, pass for arrowheads).

**The power icon** (`role="switch"`, "Interactivity") turns every effect off and on again.
Off, the control is only that icon, which stays where it was, so a second click undoes the
first; the picture is the resting one and answers nothing: no hover, click, long press,
badge or arrow key, no tooltip, no tab stop but the icon, no pointer cursor, and the arrows
stand still. Turning it off stops the playback and drops a pin. The root carries `rdg-off`,
under which highlight's selector finds no item; the `<title>`s and `tabindex`es are taken
out and put back. It is on whenever the file is opened. Only a diagram with steps has the
control.

**Keys and clicks.** The buttons are focusable (`tabindex="0"`, `role="button"`,
`aria-label` "Previous step", "Play" / "Pause", "Next step"; the count is `aria-live`) and
work with Enter or Space. With the diagram focused (any node, arrow or button of it, or the
diagram itself: the script makes the root focusable with `tabindex="-1"`, so a click on
the background focuses it; the root alone draws no focus outline, which a browser drew
round the whole SVG on such a click, while items and buttons keep their `:focus-visible`
rings) ← and → step back and forth, Home and End jump to the first and
last step. Play moves to the next step at once and then every 1.6 s, and stops at the last
step; play at the last step starts again from the first; pause holds; a manual step pauses.
Esc or a click on the background goes back to step 0. Clicking a badge
jumps to its step, also from the resting picture.

**How it meets hover.** While a step shows, hover, focus, clicks and long presses on items
and Enter or Space on them do nothing to the view: capture listeners on the root stop those events before the
highlight script sees them. Entering a step clears highlight's state (a pin, a hover) and
leaving it resets highlight's notion of the hovered item, both by sending it the events it
already answers (Esc, the pointer leaving), so back at step 0 hover works as before. With
steps on and highlight off the file carries the same layers and item groups (with the
shared strokes' `data-edges` and the legend's keys), the step style and only the steps script.

**Where it works.** Script tier only (section 300's table): a browser opening the file,
inline HTML parsed with the page, `<object>`. Where scripts are stripped or the SVG is an
image nothing is drawn and the picture is the resting one. The .drawio is unchanged.
Sequence diagrams always have steps: their messages (section 304).

**Off, nothing changes.** Steps off, or a diagram without steps, writes nothing for steps:
`interactive: {steps: true}` on a diagram without badges renders exactly as without
`interactive`. Measured: with every effect off all 108 bundled outputs are byte-identical,
and of the existing interactive examples only `interactive_fan_services` (numbered)
changes, by the steps style and script and its `data-steps`. On top of highlight and
tooltips, steps add 1,717 bytes of style, 10,522 bytes of script and the `data-steps`
attribute (CI pipeline: 17 steps, +12,294 bytes; fan services: +12,262).

Tests: `interactive_steps_play_the_badges_in_reading_order`,
`interactive_steps_write_nothing_when_off_or_without_steps` (rdg-render-svg);
`interactive_takes_a_switch_or_a_mapping_and_rejects_unknown_keys` (rdg-schema). Example:
`interactive_ci_pipeline`.

## 304. A sequence diagram answers "who talks to this?" and plays its messages (2026-12-24)

Sequence diagrams have their own renderer, so the effects of sections 300 to 303 used to
stop at them: `interactive: true` drew the same static picture. Now they join on the same
terms: the same root (`id`, `class="rdg"`, roles), the same style and scripts, the same
step control; off, nothing changes (every sequence example renders to the bytes it did).

**The structure (only when on).** The drawing and its paint order stay as before; the
renderer adds wrappers. Layers in today's paint order: `rdg-groups` (participant groups,
each `<g class="rdg-group" data-group>`), `rdg-frames` (fragments, each `<g
class="rdg-fragment">`, and dividers), `rdg-lifelines` (lifelines, then activation bars),
`rdg-edges` (messages), `rdg-notes`, `rdg-nodes` (participant boxes and actor figures),
`rdg-legend`.

- A participant is drawn in parts at different places in that order: its lifeline (with
  its ✕ when destroyed), each activation bar, its box or figure. Each part is its own `<g
  class="rdg-node" data-id="<id>">`; only the box carries the element id
  (`rdg-<hash>-n<k>`), `tabindex="0"`, the `aria-label` and the tooltip, so keyboard focus
  lands once per participant and ids stay unique. The highlight and steps scripts now
  gather every element with one `data-id`, so a participant lights whole (on flowcharts a
  node has one part and nothing changes). A lifeline gets a 12 px transparent hit line
  from the script, as arrows do, so pointing anywhere along it works.
- Each message is `<g class="rdg-edge" id="rdg-<hash>-e<k>" data-edge="e<k>" data-from
  data-to data-step tabindex="0" aria-label="A to B: label">` around its path, followed by
  its label (backdrop and text) in `<g class="rdg-label" data-edge="e<k>">`, a sibling, so
  the paint order is the same and the label fades as other labels do. `data-step` is the
  message's place in the script, 1-based, or its own number when the diagram is numbered.
- A note is `<g class="rdg-note" data-over="a b" data-after="e3">`, naming the
  participants it is over (or beside), as written, and the message it follows in the YAML
  (the last one written above it, also across the branches of a fragment; a note before any
  message goes with the first); `SeqNote::over` and `SeqNote::after` carry them out of the
  layout.
- With a legend drawn, its rows are the `rdg-legend-item` groups of section 301; a
  participant's box carries `data-category` and a message `data-style`.

**Highlight.** Hover or focus a participant (any part of it): its lifeline, bars and box,
its messages with their labels, and the participants at their other ends stay lit, with
the notes over the participant itself; everything else fades to 0.18, the loop, alt and par
frames with their guards and the dividers included, participant groups to 0.5. Hover a
message (or its label): it, its label, its two participants and the notes that follow it
stay. A note over a mere neighbour fades: lit with any lit participant, as it was at first,
a note hardly ever faded. Legend rows light their participants or messages, and follow the
highlight, as in section 301. Holding a participant lights its entire flow (section 300;
replies come out as back edges), with the notes that follow a lit message. Pin, Esc and the background click as elsewhere. Raised copies go in
paint order (section 300), so a lit bar does not cover a lit message crossing it. CSS
tier: hovering a part fades the participant's other parts, which CSS cannot tie together.

**Tooltips.** On the participant's box: the heading, then the technology and the
`metadata` note; on a message: "From → To: label".

**Steps.** A sequence diagram always has an order, so with `steps` on (part of
`interactive: true`) the root carries `data-steps` with every message's step in script
order and the section 303 control walks them, one message per step: the current message,
its label, its two participants (every part) and the notes that follow it at full strength
and raised; earlier messages, their participants and their notes at 0.5; later ones and the
frames faded. A diagram
whose script repeats a step (two messages given one `step:`) plays them together.
Measured in Chrome on `interactive_checkout_sequence` (1,737 × 1,631 px): both top
corners are taken (title and legend), so the control slides along the top edge to x =
808, where the reader sees it on opening; the CI pipeline keeps the top-right corner.

**Flow.** With `flow` on, every dashed message (replies, async) marches from sender to
receiver like other dashed arrows (`class="rdg-flow"`, `--p`; a message has no anchored
phase, so no `--o`); lifelines stay still. In the .drawio every dashed message cell gets
`flowAnimation=1;` and nothing else changes.

**Bytes.** On minus off, `interactive: true`: checkout +31,615 (27 messages, 9
participants), login +29,558, OAuth +25,190 (style about 3.0 KB and scripts about 15.7 KB
of that, the rest the wrappers); flow alone adds 781, 531 and 467.

Tests: `interactive_sequence_lights_participants_and_steps_through_messages`,
`interactive_sequence_legend_rows_and_their_members_share_keys`,
`interactive_sequence_notes_name_the_message_they_follow`,
`interactive_frames_and_legend_rows_fade_like_the_rest`,
`interactive_sequence_off_writes_no_structure_and_flow_marches_only_dashed_messages`
(rdg-render-svg); `flow_marks_exactly_the_dashed_messages_of_a_sequence_diagram`
(rdg-render-drawio). Example: `interactive_checkout_sequence`.

## 305. Pointing at a chart lights the series, or the datum (2026-12-25)

A chart with four lines asks the reader to follow one of them by colour alone. A chart kind
now takes the same `interactive:` field and `--interactive` flag as a diagram. Off (the
default) the SVG is byte for byte as before, and the .drawio is the same either way.

**What means something.** `highlight` writes the structure, a style and a script.
`tooltips` draws the readout of section 308 (a chart's named marks have always had a
`<title>`, on or off).
`interactive: true` is both. `steps` and `flow` play a diagram's arrows, so writing either
out on a chart is a warning (`interactive.steps`, `interactive.flow`); `true` and
`--interactive` are not.

**What lights.** Every item of the scene that draws data carries the number of its datum: a
bar and its value, a slice with its leader and label, a kanban card with its bar, tags and
names share one. `Scene::lights` says what pointing at one lights:

- *Series*: bar, line, area, pie, donut, radar, scatter, bubble, timeline, treemap and
  venn. Every mark, label and leader of the series stays, and its legend row. With fewer
  than two series among the marks there is nothing to tell apart, so the chart lights data,
  but for line, area and radar: one line, band or outline lights with its dots, never
  without them.
- *Datum*: histogram, waterfall, funnel, quadrant, kanban and journey. The mark and what
  belongs to it stay. The legend rows of the series among what is lit
  stay full too: the people on a journey's step, a waterfall's rise, fall or total.
- *Flow*: sankey, tree, mind map, git graph and gantt; section 306.
- *Cross*: heatmap; section 307.

All other marks, labels and legend rows fade to 0.18, as in section 300. Titles, axes,
ticks and grid keep full strength, since the lit data is read against them, and so do the
words that belong to no datum: a donut's total, a quadrant's name, a kanban column's count.
Pointing at a legend row, its gap included, lights its series, in a chart that lights data
too (a journey's actor, a waterfall's rises). A venn region's count belongs to every set the
region lies in (`Lights::Sets`, `data-series="0 1"`): it lights with any of them, and pointing
at it lights them all. Click, Enter or Space pins; a click on what is pinned (a bar or its legend row) or on
the background, or Esc, clears.

**Structure.** The root has the id, class and `role` of section 300,
`aria-roledescription="chart"` and `data-lights`. Consecutive items of one datum are one
group, `rdg-mark` or `rdg-label`, with `data-datum` and `data-series`; a legend row is one
`rdg-legend-item`. The items inside are written as with the effects off. The root id is a
hash of the whole plain SVG, and the ids of patterns and gradients (`hatch-0`, `ramp-0`)
start with it, since an inline SVG shares its page's ids.

**Raising.** Lit groups are raised with `<use>` copies as in section 300. A baseline or a
gantt's today line is drawn over the marks, and a raised bar would cover it, so frame items
that come after a mark and touch one (`rdg-over`) are raised too, in paint order.

**Reaching a thin mark.** The script gives each line, link, leader, dot, glyph and radar
outline an invisible stroke 12 px wide. These lie in one layer under the marks, so what is
drawn wins over a neighbour's margin, but over the translucent fills of an area or radar
chart, which would swallow them. Neither they nor the copies set `pointer-events` (the
flicker of section 300).

**Lines between marks.** A waterfall's connectors and a journey's track are no datum of the
reader's: their group is `rdg-tie`, which fades with the rest and has no hit shape, so
touching one does not put the whole chart out for a line.

**Keyboard and names.** Each datum's first group has `role="graphics-symbol"` and its mark's
name, a legend row `role="button"`; both take tab focus. With more than 60 named data
tabbing would not end, so then only the legend rows and the first mark of each series take it.

**Without the script** (stripped, CSS kept) hovering a mark fades the other marks and
labels. CSS cannot tie a series together, so only the group under the pointer stays.

**Shared source.** The two highlight scripts are lists of strings: the state, the legend
rows' hit boxes and clearing, the raising, and the pointer, focus and key handling are the
same constants, and each kind adds its keys, its hit shapes and what it lights. The script a
diagram gets is byte for byte the one it had.

**Measured** in Chrome with the pointer resting 2 s on a mark: 2 writes of the root's
class, one clearing and one setting `rdg-focus`, on bar, line, pie, scatter, radar, kanban,
treemap, gantt, sankey, git graph and heatmap. Style and script are 4.4 KB; on minus off,
`interactive_bar_revenue` (12 bars) is +7,447 bytes and `interactive_line_latency` (4 lines,
32 points) +9,933.

Tests: `every_mark_of_every_example_has_a_datum_and_its_labels_share_it`,
`a_chart_lights_series_only_where_it_draws_two`,
`a_venn_region_belongs_to_every_set_it_lies_in`,
`steps_and_flow_written_out_on_a_chart_warn` (rdg-chart);
`a_chart_with_highlight_off_has_no_interactive_structure`,
`a_legend_row_its_marks_and_their_labels_share_a_series_key`,
`a_venn_count_names_every_set_its_region_lies_in`,
`an_interactive_charts_own_ids_carry_its_root_id`,
`past_sixty_marks_tabbing_visits_one_mark_per_series`,
`a_trees_merged_connectors_name_every_datum_they_draw`,
`a_line_between_marks_fades_but_does_not_answer_the_pointer`,
`no_copy_or_hit_shape_of_a_chart_sets_pointer_events` (rdg-render-svg). Examples:
`interactive_bar_revenue`, `interactive_line_latency`.

## 306. Pointing at a joined mark lights its path (2026-12-25)

A sankey, a tree or a plan is asked "where does this come from, and what hangs on it?".
Lighting the one bar or card under the pointer answers neither, so in the kinds that join
their marks, sankey, tree (org chart), mind map, git graph and gantt, pointing at a mark
lights all that leads to it and all it leads to.

**The rule** is the long press of section 300, with the same `walk` (one constant, `WALK`,
in both scripts): up from the mark, then down from it, never down again from something met
on the way up. So the other branches of an ancestor fade.

- *Sankey*: the bands, the bars and their labels.
- *Tree, mind map*: the line to the root and the whole subtree.
- *Git graph*: a commit's history and its descendants with their labels. A branch's name is
  no commit's label: it lights when a lit commit is on the branch, and pointing at it lights
  the branch. A cherry-pick's dashed line is no history: it lights, with the commit at its
  other end, when either of its commits is pointed at, and is walked only when pointed at.
- *Gantt*: every task it waits for and every task that waits for it, with the arrows, the
  names of the rows and the dates. Section names, bands and the today line stay.

**Pointing at a link** lights it, what leads to its start and what follows its end: the walk
starts from a point put in its middle. Its start's other links fade.

**Structure.** `data-lights="flow"`. `Lights::Flow` holds each link with the two data it
joins, read from the scene's links and arrows (a sankey, whose bands are plain shapes, lists
its own), and the SVG writes them on the link's group as `data-from`, `data-to` and, on a
cherry-pick, `data-aside`. A gantt's row label has its task's datum.

**A tree parent's connectors** are one path, so overlaid elbows do not darken; their group
has every child's number in `data-datum` and, in the same order, every child in `data-to` and
its line in `data-ways`. When only some of the children are lit the path fades whole, and
the lines to those children are drawn over it as one path. Drawing a fading path for each
child instead would double the shared stretch. The last stretch of a line, past the bus,
belongs to one child and answers for it alone; the shared stretch answers for all of them.
A line that runs straight down gets a point where its siblings leave it, so its last
stretch starts there.

**Measured** in Chrome: 2 writes of the root's class with the pointer resting 2 s on a
connector. Style and script are 6.0 KB against 4.4 KB in a chart without links, which does
not get the walk. On minus off: `interactive_sankey_water_use` +9,909 bytes,
`interactive_gantt_store_opening` +9,758, `tree_engineering_org` +10,308,
`mindmap_launch_plan` +11,321, `gitgraph_release_flow` +10,561.

Tests: `a_kind_that_joins_its_marks_lights_along_the_joins` (rdg-chart);
`every_link_of_a_flow_chart_names_the_marks_it_joins`,
`the_ways_of_a_tree_parents_connectors_are_its_drawn_path`,
`a_gantts_row_label_and_a_branchs_name_light_with_their_marks` (rdg-render-svg). Examples:
`interactive_sankey_water_use`, `interactive_gantt_store_opening`.

## 307. Pointing at a heatmap cell lights its row and column (2026-12-25)

A cell far from both labels is read by running a finger to the left and another to the top.
Pointing at a cell now lights its row, its column and their two labels, and outlines the
cell where they meet; the other cells and labels fade. Pointing at a row's label lights the
row and outlines nothing. The columns' labels all stay then, since a row is read by them,
and the rows' labels when a column is pointed at. The colour legend never fades: it is the
key to every cell.

**The outline** is 2 px of the theme's text colour in the gap round the cell, with a 1 px
line of the canvas's colour on both sides, without which it would sink into a dark cell. It
is over the raised cells and takes no pointer.

**Reaching a cell.** Each cell has an invisible rect under it that reaches 1 px into the
gaps, so moving across the matrix does not put the light out between two cells, and a cell
without data, drawn unfilled, answers inside too.

**Structure.** `data-lights="cross"`. `Lights::Cross` has the counts of rows and columns; the
data are the cells row by row, then the row labels, then the column labels. A cell's group
has `data-row` and `data-col`, a row's label only the first, a column's only the second.

**Measured** in Chrome: 2 writes of the root's class with the pointer resting 2 s on a cell,
and no point of the matrix without a cell under it. Style and script are 5.1 KB. On minus
off: `interactive_heatmap_library_visits` (49 cells) +13,350 bytes, `heatmap_latency_change`
(35) +11,665, `heatmap_deploys_by_hour` (56) +14,374.

Tests: `the_data_are_the_cells_then_the_row_and_column_labels` (rdg-chart);
`a_heatmaps_cells_and_labels_name_their_row_and_column` (rdg-render-svg). Example:
`interactive_heatmap_library_visits`.

## 308. A chart says its values where the reader points (2026-12-25)

A mark's value was in its `<title>`: the browser shows it after a second, in its own font,
as one line in which the value is the last word, and never to the keyboard or a finger.
With `tooltips` (part of `interactive: true`, and working without `highlight`) the script
draws it at once, in the theme.

**The panel.** Pointing at a named mark, its label or its hit shape shows the value, bold,
and under it the name, muted, with the mark's own swatch (hatch included) where the chart
tells two series apart. Keyboard focus shows it by the mark's box; a tap shows it and a tap
elsewhere hides it, as Esc does. A mark without a name (a connector, a tree's card, which
says all it knows) shows none, and a chart with no named mark gets neither structure nor
script. The script takes the `<title>`s out, so there is one tooltip, not two; without the
script they stay.

**Where it stands.** Above, right, left or below the pointer, the first place inside the
picture that covers none of the mark, sampled on the mark's real shape and not its box, up
to 96 px away. A mark too large to clear keeps the panel beside the pointer. The panel is
drawn in the SVG, so a chart scaled down scales it up again (at most 4 times, and never
larger than the picture), and it takes no pointer.

**Name and value apart.** `Item::name` is a `Name`: the one text of the `<title>` with the
place where the value starts, so `data-name` and `data-value` are written apart and a label
with ": " in it is not cut. A journey step's card has its name only; it takes the value of
the step's dot.

**The guide of a line or area chart.** Aiming at a 3 px dot to read a line is work, and the
question is mostly "what were they all that month?". So there, anywhere in the plot, a
vertical hairline snaps to the nearest x, with a dot on each series, and the panel lists the
x and every series' value, top to bottom as drawn at that x. A stacked area adds the total;
a percent stack shows the shares. A gap is left out, also in a stack, which draws it as 0
(the total counts it as 0). Values are written as the marks' names write them, and a date in
full as the axis names it (`Feb 9, 2026`). Over empty plot nothing fades; pointing at a line
lights its series as before and marks its row.

`Scene::guide` holds this, set by line.rs in the scene's px, and one attribute, `data-guide`,
writes it. The script's transparent plot rectangle lies under every mark, so pointing at the
marks works as before. It is one tab stop, a slider: Left and Right move, Home and End jump,
Esc hides, and `aria-valuetext` reads the whole list. The dots then need no tab stops of
their own: tabbing stops at the plot and once per series, where the arrows work too.

**Measured** in Chrome with the pointer resting 2 s on a line: 2 writes of the root's class,
as in section 305. Over every mark of the 34 bundled charts with a readout, in light and
mono-dark, and with tooltips alone, no panel left the picture, covered its mark or took
over 2 ms. On top of highlight a readout costs 4.4 to 7.7 KB: `interactive_bar_revenue`
+4,956 bytes, `interactive_line_latency` +5,647 (the guide's script is longer),
`interactive_area_signups` +6,319. Alone, 5.4 to 16.7 KB.

Tests: `a_marks_name_knows_where_its_value_starts`,
`the_guide_reads_each_series_at_every_x_where_it_is_drawn`,
`the_guide_of_a_stack_totals_values_and_of_a_percent_stack_shows_shares` (rdg-chart);
`tooltips_alone_write_each_marks_name_and_value_and_no_highlight`,
`a_journey_steps_card_reads_the_score_of_its_dot`,
`a_line_chart_carries_its_values_by_x_for_the_guide`,
`the_readouts_layer_takes_no_pointer` (rdg-render-svg). Examples: `interactive_bar_revenue`,
`interactive_line_latency`, `interactive_area_signups`.

## 400. A sequence's header rule clears its legend (2026-12-25)

A sequence diagram puts its legend beside the title when one row of it fits there. The
layout kept room above the participants for the title and the description only, because it
knows no legend. The legend is two lines tall: its heading, then the row of swatches. Under
a title with no description it was taller than the room, and the swatches touched the thin
rule under the header.

The rule now: the header is tall enough for everything in it. When the legend beside the
title ends less than `px(1.5)` above the rule, the whole scene moves down. It moves to where
a description would have put it, so the header has one height whether it holds a
description or a legend. If the legend needs more than that, it moves further. The legend
itself keeps its place and its size.

The move happens in `place_frame`, where the graph kinds get their header too: it is the
first step that knows both the theme's legend and the finished layout. It shifts the heads
and every other part of the sequence by the same whole number of pixels, before either
writer runs, so the SVG and the draw.io file agree.

Measured in the bundled sequences, in all five themes:

- lowest edge of a swatch: 52.2 (light theme), before and after;
- the rule: 52 before, 75 after. The clear gap goes from none to 22.8 px;
- a sequence with a description had its rule at 75 already, and does not move.

Limits: a legend too wide for the header still goes under the lifelines, and then nothing
moves. A sequence with no title but with a legend is covered too: its legend used to be
drawn over the participants' row, and now has a header of its own, with a rule.

Tests: `a_sequences_header_rule_clears_the_legend_beside_its_title`,
`a_sequence_with_a_description_stays_where_it_was_laid_out` (rdg-render-core).
Example: `checkout_sequence`.

## 401. In mono, a sankey's labels stand clear of the hatched ribbons (2026-12-25)

In `mono-light` and `mono-dark` a sankey's ribbons carry their source's hatch, and every
label over a hatched ribbon stood on an opaque chip (section 228). The chip was the line
of text plus 4 px on every side, 22.85 px tall. On a real chart that made a row of grey
boxes over the places where ribbons leave and arrive. In `sankey_signup_funnel` the chip
under "Paid" was 107 px wide over a ribbon 7.7 px thick, so that much of the ribbon was
gone.

Now a label first looks for a place with no hatch:

- *An end column* (the first or the last) with a hatched ribbon has all its labels on the
  outer side of its bars, over the bare canvas. The chart grows by their width.
- *A middle column* with a label on a hatch moves its labels inside plain ribbons of their
  own nodes, on either side. A ribbon must hold the whole line of text with no other
  ribbon crossing it, and the move may not widen a gap between columns. Of several, the
  one nearest the node's middle wins.
- *A label with no such place* keeps a chip, now one line of text tall (14.85 px) and as
  far past the text's ends as the line reaches past the letters (1.9 px), so the hatch
  runs up to the words.

The ribbon area hidden by chips, in square px, before and after (the same in both mono
themes): cloud costs 20,283 and 0; signup funnel 10,034 and 2,409; campus water 22,493
and 0. The one chip left is under "Started trial", whose ribbons are hatched on both
sides. Text keeps at least 4.5:1 on what is behind it.

The cost is width: cloud costs go from 688 to 840 px, the signup funnel from 695 to 866,
campus water from 688 to 964. The columns stay as far apart as before (the funnel's come
about 2 px closer). A kept chip can still cross a ribbon's edge when its node's middle
falls between two ribbons. Light, dark and classic have no hatch, so they draw as before,
byte for byte. Both writers draw the same scene, so draw.io shows the same places.

Tests: `in_mono_a_sankeys_labels_leave_its_hatched_bands_in_sight`,
`a_label_over_a_hatched_band_stands_on_a_chip_of_what_it_mostly_covers` (rdg-chart).
Example: `sankey_cloud_cost_allocation`.

## 402. A cylinder's lid is a whole ellipse with no line across it (2026-12-25)

A database drawn as a cylinder had a straight stroke across the middle of its lid, so the
lid looked like a coin with a line through it. The lower half of the lid was also darker
than the upper half. Both showed in the light and dark themes.

The body was a closed path whose top edge ran straight from side to side, at the height of
the lid's centre. Closing the path stroked that edge. The lid was a second shape drawn over
it with the same see-through fill, so the stroke showed through, and the half of the lid
that lay over the body took the tint twice.

The rule now: a cylinder strokes only what a real one shows, which is its two sides, its
bottom curve and the whole lid. The body's path closes along the back edge of the lid, so
one fill covers the lid and the body in one even tint. The front edge of the lid is a
second path with a stroke and no fill. draw.io's own cylinder shape is built the same way,
so the two outputs now match.

| One cylinder | before | after |
|---|---|---|
| straight strokes across the lid | 1 | 0 |
| filled shapes | 2 | 1 |
| tints inside the lid (light, dark) | 2 | 1 |

The classic theme had the same stroke, hidden by its solid lid. The mono themes draw a plain
database as a bare logo; with `shape: cylinder` they draw a solid one, which hid the stroke
too. All five themes now follow the rule, so a custom theme with a see-through fill is safe.

Limits: the lid has the same tint as the body, so only its outline sets it apart. The
node's size, its outline for arrow ends and the depth of the lid (`node.cylinder_cap`) are
unchanged: every arrow ends where it did. The draw.io file is unchanged.

Tests: `a_cylinders_lid_is_a_whole_ellipse_with_no_line_across_it` (rdg-render-svg).
Example: `hld`.

## 403. "Today" stands on its line (2026-12-25)

A Gantt chart with `today:` draws a dashed line through the rows and the bold word "Today".
The word stood above both rows of dates and the line began under them. In
`gantt_product_launch` 51.7 units lay between the two, with the month and the day names in
the gap, so the word read as a stray heading.

The word and its line are now one mark. The word has a row of its own, directly over the
rows of bars, and the dates stand one row higher. The word is centred on the line, and the
line runs unbroken from the bottom of the rows to 4 units under the word's baseline.

The word's row used to be the top row of the header, so the header keeps the same number
of rows. Because the dates are all above the word, the line can never strike one. The rule
is the same for the first day, the last day, the first of a month and a day with a date
label. No label has to move aside.

The gridlines reach up through the word's row to their dates. A gridline that would run
through the word, or within 3 units of it, stops under it.

Measured on `gantt_product_launch`: the gap goes from 51.7 to 4. The drawing is 3 units
taller (590 to 593), because the month divider is now the topmost mark.

Limits: on the last day the word is still centred, so half of it stands right of the plot.
It stays inside the canvas, since the canvas is sized to its contents. A chart without
`today`, or with a `today` outside its plan, keeps its header as it was.

Tests: `today_stands_on_its_line_clear_of_every_date_on_any_day` (rdg-chart).
Example: `gantt_product_launch`.

## 404. Text in the code font is measured in the code font (2026-12-25)

**What the reader saw.** In `classic`, a class box was narrower than its methods.
`+ quote(h: Hotel, p: StayPeriod, rt: RoomType): Money` in `booking_domain_model` ended
11.1 px past the right border. Of the 599 rows in the six bundled class diagrams and four
ERDs, 17 passed the border, all of them in class boxes.

**Why.** Every width was characters x size x the theme's `font.char_width_ratio`. Classic
sets 0.55 for its proportional family. Member rows and table columns are drawn in the
code font, which is monospace and takes 0.6 em a character in every theme.

**The rule.** Text drawn in the code font is measured at 0.6 em a character
(`DesignTokens::code_char_width`). Text drawn in the theme's family keeps the theme's
ratio. The code font draws two things, and both follow the rule:

- the rows of a class, table or other field card (`estimate_from_lines`);
- a `` `code` `` span in a node's label (`line_width`), for the card's width, for a caption
  under a logo or tile, and for the place of an icon beside the first line.

The header of a field card is in the theme's family and is measured as before. Both
writers draw the box the layout sized, so draw.io has the same boxes as the SVG.

**Measured** at 6.02 px a character (Menlo at 10 px), in `classic`: rows past the border
17 before, 0 after; the least room right of a row -11.1 px before, 11.2 px after, the same
as in `light`. The `PricingService` box went from 320 to 350 px. Wider boxes move their
neighbours, so nine of these ten classic drawings were laid out again (all but
`learning_platform_schema`, whose rows are short). In the four
monospace themes, whose ratio is already 0.6, the ten come out byte for byte the same.

**Limits.** A field card is still at most 360 px wide (45 units), in every theme. A row of
more than 57 characters passes its border there. No bundled example has one. Classic's
flat width per character for its own proportional family is unchanged.

Tests: `a_class_or_table_row_ends_inside_its_box_in_every_theme`,
`code_in_a_label_is_measured_in_the_code_font` (rdg-render-core). Example:
`booking_domain_model`.

## 405. In every theme a label's plate is the canvas colour (2026-12-25)

An arrow label has a small plate behind it, so a line does not run through the letters. In
`classic` the plate was `#ffffff` on a `#f8fafc` canvas, so every label showed as a white box.
The other four themes already used the canvas colour (rule A6). Now `classic` does too:
`edge_label.background` is `#f8fafc`. On the open canvas the plate reads as a gap in the line.
This covers arrow labels, sequence messages and guards, in SVG and in draw.io. The label text
`#475569` goes from 7.58:1 to 7.24:1 on its plate.

Limits: inside a tinted group the plate keeps the canvas colour, so a faint edge stays
(`#f8fafc` on `#f4f6f9`; it was `#ffffff`). A theme that extends `classic` with its own canvas
colour must set `edge_label.background` as well.

Tests: `a_label_on_the_open_canvas_sits_on_a_plate_of_the_canvas_colour` (rdg-render-core).
Example: `kubernetes_cluster` with `--theme classic`.

## 407. No lifeline runs through a divider's label (2026-12-25)

A sequence diagram's divider is a line across the lifelines, with its words in a pill at the
middle. The pill was drawn before the lifelines. When a participant stood near the middle, its
dashed lifeline ran over the pill and through the letters: the "e" of "postmortem", the "r" of
"later". The draw.io file stacked its cells the same way.

Now the pill and its words are drawn after the lifelines and the activation bars, in SVG and in
draw.io. The pill is filled with the canvas colour, so it hides what is behind it. The
divider's own line stays under the lifelines: it is background, and a lifeline should read as
one line across it. In an interactive SVG the pill is in the same layer as the fragment guards
(`rdg-frames rdg-guards`), so it still fades with the frames and does nothing on a click.

**Measured** in the bundled sequences: pills with a lifeline over them, 10 of 30 before (two
examples in five themes), 0 after. No position or size changes, only the drawing order. A
sequence with no labelled divider comes out byte for byte the same.

Tests: `no_lifeline_is_drawn_over_a_dividers_label` (rdg-render-svg, rdg-render-drawio).
Example: `incident_response_sequence`.

## 408. The participants of a sequence stand in one row of equal boxes (2026-12-25)

Each participant's box was as tall as its own content: 40 px for a name alone, 50 with a
logo, 70 with a logo and a technology line. All hung from one top line, so the row's
bottom edge was ragged, the names sat at different heights, and the lifelines started at
different places. The foot row of a long diagram repeated the same unevenness.

The rule now: every participant's box has the height of the tallest participant. The
content stays centred in its box. All heads stand on one line, and every lifeline in the
head row starts from that line. The feet have the same height and hang from the line
where the lifelines end.

- **An actor** drawn as a stick figure keeps its own size. In the head row it stands on
  the common line, so its lifeline starts right under its name. In the foot row it hangs
  from the line above it, like the boxes.
- **A participant created by a message** still sits lower, at that message, and the arrow
  still meets the middle of its side. Its box has the row's height too. What follows
  moves down by the height the box gained.
- **A group box** keeps its padding: the row it holds is no taller than before.

In `login_sequence` the boxes were 40, 50 and 70 px and the lifelines started at 161.8,
171.8, 174.1 (the actor) and 191.8. Now every box is 70 px and they all start at 191.8.
Widths do not change. Nothing else moves in the seven bundled sequences without a
`create` message. In `login_sequence` and `blue_green_rollout_sequence` the created box
grows from 40 to 70 px, so its message moves down 15 px, what follows moves down 30 px,
and the canvas is 30 px taller.

Limits: the tallest participant sets the row, so one very tall label makes every box
tall. If a created participant or an actor is the tallest, it sets the row too.

Tests: `participant_boxes_are_of_one_height_and_their_lifelines_start_on_one_line`
(rdg-layout). Example: `login_sequence`.

## 409. A card's rows and its stereotype stand centred between their rules (2026-12-25)

In a table or a class box the rows rode high. The first row's capitals stood 5.5 px under
the header's rule and the last row's baseline 13.5 px over the bottom border. In a class box
the operations started 3 px further under their divider than the attributes under theirs. A
`«interface»` or `«abstract»` line was jammed against the top border, far from its name.

Now a card's spare height is shared equally: every compartment has the same padding above
its first row and under its last (`field_compartment_pad`). The card is exactly as high as
before. A stereotype and its name are one pair. Their baselines are one line apart at the
mean of the two font sizes (`field_stereotype_baselines`), and the pair is centred in the
header.

Measured in the light theme, in px (a capital counted as 0.7 em; before, then after):

- table, air over the first row and under the last: 5.5 and 13.5, then 9.5 and 9.5;
- class, attributes: 5.5 and 8.5, then 9 and 9;
- class, operations: 8.5 and 13.5, then 9 and 9;
- header with a stereotype, air over and under the pair: 4.9 and 9.8, then 10.1 and 10.1;
- stereotype to name, baseline to baseline: 20.3, then 14.9.

The draw.io file's HTML table uses the same numbers. Its stereotype is now set at the detail
size, and a rule's own width comes off the padding of the row it is drawn on. In a browser
its baselines stand within about 1 px of the SVG's.

Arrows move with the rows (sections 76 and 107). A tall card's port range used to stop short
of the last row; it now runs on to it. When a card's side holds several arrows and none
names a row, they are judged by how far each stands off its row, not by how far their middle
is from the face's middle. The old measure left three arrows of `Room` off their rows. When
one straight arrow of a side is under a pixel off its row and cannot move without leaving
the middle of the box at its other end, it stays, and the side's other arrows still go to
theirs.

Limits: a class has 14 px of spare height for four paddings and a table 8 px for two, so a
class's compartment has 0.5 px less at each end. An arrow of a class names no particular
row, so it may meet the row next to the one it met before.

Tests: `a_cards_rows_and_its_stereotype_stand_centred_between_their_rules` (rdg-render-svg),
`a_cards_rows_have_the_same_air_above_and_under_them` and
`a_stereotype_and_its_name_are_centred_as_a_pair` (rdg-layout),
`test_a_table_side_port_sits_on_a_row` and
`test_a_relationship_meets_the_rows_its_keys_name` (rdg-cli). Example:
`booking_domain_model`.

## 410. A gridline breaks for a label (2026-12-25)

A value over a bar, or a point's name beside its dot, is drawn straight on the plot. A
gridline ran through its letters. A point on a gridline's own value always got it: "Hardware
resale" in `scatter_bubble_markets` has its baseline at y 380.16, and the line at y 376 struck
it through from end to end.

Rule: where a gridline would run through a label's letters, a pad in the canvas colour lies
under the label and the line breaks there. The label does not move and the grid keeps every
line.

- The pad is painted right after the grid and before everything else, so it can never cover a
  mark, an axis or another label. A translucent bubble or area tints it as it tints the canvas.
- The pad is the label's line box plus 2 px at each end. It reaches the label's own mark when
  at most 8 px of the line would be left between them, so no crumb of line stands there.
- A gridline that clears the letters by a pixel stays whole. The pad stops short of it.
- A label that lies on an opaque bar or dot gets no pad: the mark already hides the grid.
- Over a Gantt chart's section bands and weekends, the pad carries the bands on, so only the
  line is gone.

It is one rule for all kinds, in `assemble` (`rdg-chart/src/chrome.rs`). It acts in bar,
histogram, scatter, bubble, waterfall and Gantt charts. Line and area charts name their
series right of the plot, and a quadrant chart has no gridlines, so theirs do not change.

A pad is a plain rectangle, so the SVG and draw.io draw the same thing. A halo would need an
outline on the letters, which draw.io text does not have. In an interactive chart the pad is
part of the grid and has no class of its own. It does not dim, and it is not raised with a lit
label, where it would cover the marks beside it.

Measured: in the eight charts that change, the SVG grows by 64 to 926 bytes and the draw.io
file by 218 to 3082.

Limit: a pad is as wide as the label's estimated width. In classic, whose font is
proportional, the estimate is wide, so a break can run up to about 25 px past the last letter.

Tests: `no_gridline_runs_through_a_label_on_open_plot`,
`a_label_inside_a_bar_or_off_the_gridlines_gets_no_pad`,
`a_pad_carries_the_bands_under_it_and_arrows_keep_their_marks` (rdg-chart).
Example: `scatter_bubble_markets`.

## 411. An arrow meets the picture, never the gap over its name (2026-12-25)

A node drawn as a picture has its name under it. In `youtube_architecture` the "PUT
segments" arrow ran straight past the side of the `video_blobs` logo and stopped 11 px
below it, just over the name. Marketplace's `ledger` and observability's "remote write"
did the same in the mono themes. Many more arrows ended 1 px under a tile's bottom edge.

There were two causes. `ortho::remove_jogs` turns a small jog into one straight line by
sliding an end along its face, and it allowed any place on 80 % of the node's whole box,
name included. And the search measures a tile with its badge's overhang (50 px), so its
lowest side port lies 1 px under the 44 px tile that is drawn.

The rule now: a jog is taken out only when the end still meets the mark. On a logo or a
marker, and on a tile's top edge, the end may slide across the drawn square
(`style::drawn_mark`) or as far as the search puts its own ports, and no further. If one
leg may not move, the other is tried; if neither may, the jog stays. A tile's side end is
lifted onto the tile on the finished drawing, by the pass that clears badges
(`spread::slide_off_badges`): 2 px over the bottom edge, or 1 where a neighbour is close.
That pass runs after every layout has been judged, so it changes no layout.

Ends in the gap or beside the mark, over 100 graph examples: light 19 to 0, mono-light 23
to 2. Crossings stay at 197 and 196. Bends go from 984 to 985 and from 986 to 989. Close
parallels stay at 14 and 11. One drawing is laid out afresh in light (youtube) and two in
mono (youtube, observability); the others move an end and its label by a few pixels.
Youtube's titles bet flips with it, from wide to tight by one point (3799 against 3800),
so the guard of section 65 moved to `custom_style` (tight 676 against wide 635).

Limits. Two ends in `ml_training_pipeline`, mono, stay 1 to 2 px under their tiles: each
is a straight arrow whose other end cannot follow. Bounding a tile's sides in
`remove_jogs` as well was tried: it re-routed observability in light, from 3 crossings to
5, to gain 1 px. Ends under a caption on the bottom face are as before (sections 57, 112).

Tests: `a_jog_is_not_removed_onto_the_gap_under_a_logo` and
`an_arrow_end_just_under_a_tile_slides_up_onto_it` (rdg-render-core). Example:
`youtube_architecture`.

## 412. The titles bet counts the labels with no seat on their own line (2026-12-25)

Symptom: after section 411 `youtube_architecture` came out in its tight-titles layout,
and it read worse than the wide one it replaced. "PUT segments" stood on a leader
between two parallel lines, and "PUT thumbnail" and "consume" beside their lines.

Cause: the bet between tight and wide titles (section 65) judged arrows, page and the
room under titles, and no label. Tight titles let a group's content climb beside its
title, so the groups come out smaller (the processing group 228 wide for 292) and the
straight runs a label can sit on shorter. On youtube the two finished drawings stood a point apart (tight 3799,
wide 3800): wide better on arrows by 149 (a bend, 277 px of line, two off-centre
faces), worse by 128 for room under titles and by 21 for the page. The tight drawing
set seven labels off their lines, the wide one five, and the judge did not see it. The
one point had been 23 the other way before section 411 took a bad arrow end out of
the wide drawing.

Rule: the bet's judge places each finished drawing's labels and charges 20 per label
with no seat on its own line, and 20 more when it stands off on a leader
(`W_LABEL_OFF_LINE` in `review.rs`; 20 is what an off-centre face costs). The term is
in this bet alone: it is the one whose two drawings differ by the room inside groups.
No drawing is named in the code.

Measured on the 28 bundled bets: one turns, `youtube_architecture`, back to wide
(3959 tight against 3920 wide), and it turns at 10 as at 20. `custom_style` keeps its
choice and its margin (696 against 655), so section 65's test stands as it is. From 27
`multiplayer_game_backend` would turn too (tight by 25 at 20); its wide drawing sends
a line round the whole page and reads worse, so the weight stays under that. Run time
over all 100 examples is unchanged (27 to 28 s before and after): the labels are
placed once more per variant.

Limits: the judge's drawings are finished without the lining-up pass (section 69), so
it counts labels a few px from where the winner's will stand. Labels are not yet in
the other layout bets (section 108).

Tests: `test_the_titles_bet_counts_labels_with_no_seat_on_their_line` (rdg-cli; fails
without the term). Example: `youtube_architecture`.

## 413. Text in a proportional font is measured by its letters (2026-12-25)

In the `classic` theme a label's plate was too narrow for its word ("MMR" stuck out of it) or up
to 12.5 px too wide, a logo touched its title or stood 15 px away from it, and the gaps in a
legend varied. Every width was the number of characters times one average (0.55 em). That is
exact in the monospace themes. `classic` asks for Inter or Helvetica, where an "M" is almost four
times as wide as an "i".

The rule: when a theme's UI font is proportional, a string is as wide as its letters. The widths
come from one table, `crates/rdg-layout/src/advances.rs`: Helvetica's own, which Arial shares,
regular and bold, for ASCII and Latin-1. Other alphabets count 0.65 em, and symbols, CJK and
emoji a full em. Plates, titles, logos, legends, node sizes, sequence diagrams and charts all
measure through it, and text drawn bold is measured bold. `char_width_ratio` still scales the
result (0.55 is the table as it is). Code spans keep the code font's width (section 404).

No theme key was added: a family stack that names a monospace font (`mono`, `courier`,
`consolas`, `menlo` or a name like `Fira Code`) is monospace, and any other is proportional.
The four monospace themes keep their arithmetic and their output.

Measured at 100 px against `rsvg-convert`, which draws `classic` in Helvetica here:

| text | drawn | before | now |
|---|---|---|---|
| MMR | 239 | 165 | 238.8 |
| win notice | 445 | 550 | 444.6 |
| GeoDNS (bold) | 406 | 330 | 405.6 |
| AVAILABILITY ZONE A (bold) | 1075 | 1045 | 1094.5 |

Limits. Kerning is not modelled, so a kerned word is measured up to 2 % wide. The
number of characters at which text wraps still comes from the average, so a line of wide
capitals can pass its limit. A `font:` set on one node is measured as the theme's family. Inter
is not installed here, so its widths were not compared.

Tests: `a_label_in_a_proportional_family_is_as_wide_as_its_letters` (rdg-layout),
`text_is_measured_by_its_letters_only_in_a_proportional_family` (rdg-render-core).
Example: `multi_region_aws` in `classic`.

## 414. An arrow meets the tile that is drawn, corners included (2026-12-25)

A tile is a 44 px square with corners of radius 10. The routers see a box 50 px wide,
which leaves room for the badge. So every arrow on a tile's side stopped 3 px short of
it, and an arrow near a corner stopped up to 6 px short, beside the curve. Marketplace's
`orders-service` had four such ends. In `adtech_realtime_bidding` and `custom_style` an
arrowhead hung over the empty corner of a tile.

There are two rules now. The first is drawing only. An arrow end on a tile's side or top
runs on, straight, to what is drawn there: the straight edge, the corner's arc, or the
ring of the badge, whichever the line meets first. This extends section 133's run-on to a
logo, in the same function (`routing::run_on_to_logo`), so the SVG and draw.io files
agree. The layout, its labels and its bets still see the box.

An end with a head of any kind stops at the arc only where the arc faces the arrow, within
45 degrees. Nearer the tile's edge line than that (2.9 px for a radius of 10) the arc is
almost upright. A head taken there lay along the tile's side, half behind it. Such an end
stops level with the face instead, beside the corner. A bare end has nothing to hide, so it
always runs on to the arc. The badge's ring needs no such rule: it only ever stops a
line before the tile's own face.

The second moves ends a little. Section 57's slide takes an end to a pitch in from the
corner, but only if the whole move is clear. One line nearby was enough to leave the end
at the corner. On the chosen drawing, after every bet, the slide now runs once more and
goes as far as it can, a pixel at a time (`spread::slide_corner_ends`, `near`). It keeps
the same guards: no new crossing, no box touched, a lane from its neighbours.

Measured over the 100 bundled examples (a tip more than half a stroke off the outline):

- in a corner's zone: light 89 of 118 to 11 of 116, mono-light 90 of 114 to
  16 of 114. All 11, and 14 of the 16, are heads held level with the face, 2.8 to 4.1 px
  from the curve;
- on the straight part of a side: light 321 to 0, mono-light 290 to 0;
- less than 4 px from a tile's edge line: light 41 to 33, mono-light 46 to 35.

Crossings (197 and 196), bends (984 and 988) and close parallels (14 and 11) are the
same. Arrow length grows by 48 and 41 px in all. No drawing is laid out afresh.

Limits. The heads held level with the face still hang beside the corner, as before, but 3 px
nearer on a side. Freeing them needs another port or a bend. Two ends in
`ml_training_pipeline`, mono-light, still stop 7 px off. They run 1 px under their tiles, so
a straight line misses the tile (section 411). About 115 ends still stand in a corner's zone
in each theme: most now touch the curve, but they are not a radius in from the corner.

Tests: `an_arrow_meets_the_rounded_corner_of_a_tile` (rdg-render-svg) and
`an_arrow_end_at_a_crowded_corner_slides_in_as_far_as_it_can` (rdg-render-core).
Example: `marketplace_platform`.

## 415. A label never cuts a line it does not name (2026-12-25)

In `hospital_schema`, "covers" names the short arrow from insurers to patients. Its plate
stood on the departments to wards line and hid 42 px of it, so the text read as that line's
name. In `multiplayer_game_backend`, the plate of "reserve" hid half the width of the purple
line above it.

Both arrows are short (53 and 50 px) and another line crosses them near the middle. The
placer keeps a label a bend's room (10 px) from each end of a leg, on top of the room for the
arrowhead. On a short arrow that left about 12 px of the line to try, and every spot there
lay on the crossing line. The placer saw the overlap and charged for it, but it had no clean
spot to choose. Both labels were on leaders, and the floating check skips those, so it
printed 0.

The rule now:

- A drawn label's plate keeps 3 px or more from the centre of every line it does not name.
- When the best spot breaks that, the placer looks again. This time the arrow's own two ends
  do not count as bends: the label may stand up to 14 px from either end.
- A bus's shared stretch counts as clean only when the plate cuts no other line there. If it
  has no clean spot, the label goes anywhere on the line that carries it, as it already did
  for a group border.
- An arrow folded into the label (same text, said once) is not another arrow.

Measured over the bundled drawings (716 labels a theme), plates that cut another line: light
and dark 2 to 0, both mono themes 3 to 0, classic 2 to 0. No label beside its line was nearer
another line, before or after. Labels on leaders: 25 before and after in light and dark, 23 to
22 in the mono themes, 16 to 15 in classic, where `youtube_architecture`'s "HTTPS video
playback" now sits on its own arrow. "covers" is 4.6 px from the edge of the stroke it used to
cover, and "reserve" 5.3 px.

Limits: when no spot on the whole arrow is clear, the label stays where it was. The room the
layout holds for labels is unchanged, so no box moves for this rule. A bus label that leaves
the shared stretch stands on one member's line (`edge_cdn_delivery`, mono themes).

Tests: `a_short_arrows_label_never_cuts_the_line_that_crosses_it`,
`a_bus_label_leaves_a_shared_stretch_that_another_line_cuts` (rdg-render-core).
Example: `hospital_schema`.

## 416. A node keeps the group gap from a group nested beside it (2026-12-25)

In `multi_region_aws` the second line of Route 53's name, "latency routing", stood on the
dashed top border of `us-east-1`. The baseline was at 439.4 and the border at 443, so the
tails of the letters touched it. In classic the bottom edge of the Route 53 card lay exactly
on that border.

The layout had left room there. The compaction pass, which closes empty space after the
arrows are routed, took it away. That pass keeps a group gap between a border and a node
outside the group, but it counted any two things in nested groups as related, with no gap to
keep. Route 53 is in `aws` and `us-east-1` is nested in `aws`, so the border was free to rise
until it met the node.

The rule now: a border is related to a node only when its group holds the node, directly or
through a group nested in it. Every other border keeps the group gap (`group_gap_x` or
`group_gap_y`, 64 px by default) from the node's whole box: the card, or the picture with all
its caption lines. Two borders of nested groups are still related both ways.

Measured over the 100 bundled examples in each theme:

- Route 53 to `us-east-1`: 0 px before, 65 px after, in all five themes.
- Nodes nearer than the group gap to a group they are not in: light and dark 21 to 18,
  both mono themes 20 to 17, classic 19 to 17.
- Crossings, bends and foreign crossings: the same totals in every theme. Arrow length grows
  by less than 0.1 %.
- `multi_region_aws` is 64 px taller. `data_mesh_domains` is 12 px taller in all but classic,
  where "data catalog" now stands 64 px over "Lakehouse" instead of 52. Nothing else moves.

Limits: the pass keeps a gap, it does not open one the layout never gave. The nodes still
under 64 px are sequence diagram participants beside a lane box (24 px or more, another
layout), "feature_flags" in `observability_platform` (48 px to the side, light and dark), and
"policy engine" in `data_mesh_domains`, which stands diagonally off the box (35 px across and
52 px down).

Tests: `a_node_keeps_the_group_gap_from_a_group_nested_beside_it` (rdg-render-core).
Example: `multi_region_aws`.

## 417. What is drawn on an author's fill takes its colours for that fill (2026-12-25)

A `fill:` of the author's own is drawn as written in every theme (section 127). Titles and
captions on it already took an ink that reads there. The rest kept colours chosen for the
theme's canvas. In `custom_style` with `--theme dark`, on the group's pale `#eef2ff`, the label
"SOAP" sat in a black box, and the orange and purple lines were faint. On other diagrams the
text of a card inside such a group, or of a card with a pale `fill:`, vanished, and so did a
start, end or fork mark.

The fill still never changes. The rule now, for groups and nodes, light and dark themes, SVG
and draw.io, sequence diagrams too:

- A label whose centre is on the fill has the fill as its plate, and ink that reads 4.5:1.
- A line that runs over the fill is as clear there as on the canvas, or 3:1 where the canvas
  gives more. It is darkened or lightened by the least that does, so it keeps its hue. It has
  one colour from end to end, clear on every surface it crosses. A bundle's arrows share one.
- A card's text reads on its own `fill:`, or on its tint laid over the group's fill.
- A start, end, junction, terminate or bar mark takes an ink that reads on the fill.

An author's `color:`, `label_color:` or `text_color:` stays as written. Section 405 still holds:
on the canvas and on the theme's own tints a plate is the canvas colour. The black-and-white
themes ignore `fill:`, so nothing changes there.

| `custom_style`, against `#eef2ff` | dark before | dark after | after, on the canvas |
|---|---|---|---|
| "SOAP" | 3.97:1 (in a `#020617` box) | 4.50:1, no box | - |
| orange line | 2.02:1 (`#fb923c`) | 3.04:1 (`#cb7631`) | 5.93:1 |
| purple line | 2.43:1 (`#a78bfa`) | 3.02:1 (`#957cdf`) | 5.98:1 |
| grey line | 4.26:1 (`#64748b`) | unchanged | 4.24:1 |

In `light` and `classic` the same drawing loses its label box, and three lines darken slightly
(`light` grey 2.71 to 2.85:1; `classic` orange 2.02 to 2.20:1, purple 2.43 to 2.64:1).

Limits: the legend shows the theme's colour, so a recoloured line is a little darker than its
row. A label across a fill's edge has one plate, so a corner of it shows on the other side. When
a line crosses surfaces that no one colour can clear, it takes the best for the worst of them.
A key's name in a table card, a tile's colour and the canvas `background:` are not covered.

Tests: `what_is_drawn_on_an_authors_fill_takes_its_colours_for_that_fill` (rdg-render-svg),
`a_label_and_a_line_on_an_authors_fill_take_their_colours_for_it` (rdg-render-drawio),
`a_line_over_an_authors_fill_reads_on_every_surface_it_crosses` and
`the_arrows_of_a_bundle_keep_one_colour_when_one_of_them_meets_a_fill` (rdg-render-core).
Example: `custom_style` with `--theme dark`.

## 418. An arrow meets a marker on its own shape (2026-12-25)

In a state diagram the arrow out of the start dot began 8 px below it, and the arrow out
of the bottom of a choice diamond began 6 px below its corner. Both lines hung in the air,
while the diamond's side exits and top arrival did touch.

There were two causes. An arrow on the bottom face of a node drawn over its name stops
6 px short, so that it does not grow out of the text (sections 57 and 112). A marker with
no name has no text there (section 106), and the gap was kept all the same. The start dot
is also drawn 2 px inside its box, so it missed by 2 px on every side.

The rule now: an arrow end on a marker runs on, straight, to the shape that is drawn. That
is a circle for the start dot, the end's ring, a junction and a history ring, the slanted
sides for a choice, and the square around its ink for a terminate cross. On the bottom
face this holds only for a marker with no name. A named one keeps its gap, since its arrow
starts under the words. This extends the run-on of sections 133 and 414, in the same
function (`routing::run_on_to_logo`), and it is drawing only: the layout, its labels and
its bets see the same ends as before. The SVG and the draw.io file both use it. A draw.io
dot fills its cell where the SVG's is 2 px smaller, so each file meets its own dot.

Measured over the 100 bundled examples, from each arrow's first and last point along its
end leg to the drawn outline (off means more than 0.8 px), the same in light and
mono-light:

- start dot: 3 of 3 off, by 8 px, to 0;
- choice diamond: 2 of 6 off, by 6 px, to 0;
- end ring (19 ends), decision diamond (50), state pill (97), card (474) and cylinder,
  lid and bottom included (13 and 9): none off, before or after.

No example has a junction, a history ring or a terminate cross. On two probes, junctions
went from 8 px (bottom) and 2 px (elsewhere) to 0, the cross from 3.6 to 0, and an arrow
out of an end's bottom from 6 to 0. Crossings, bends and arrow length do not change.

Limits. Two arrows out of the bottom of one junction stand 11 px apart, and its dot is
12 px wide, so the second passes beside the dot and still starts in the air. That needs
another port, which is the layout's to choose.

Tests: `an_arrow_leaves_the_start_dot_and_the_choice_diamond_themselves` (rdg-render-svg)
and `an_arrow_leaves_an_unnamed_marker_from_its_cells_edge` (rdg-render-drawio).
Example: `document_approval_states`.

## 419. An arrow meets the ink of a logo, not its square (2026-12-25)

A bare logo is drawn in a 48 px square that nobody sees. Section 133 ran arrows on to that
square. MongoDB's leaf is 20 px wide, so two arrowheads in `iot_fleet_platform` stopped in
the air, 14 and 21 px short of it, while Redis below was touched. The side arrow into the
Postgres replica of `hybrid_cloud_deployment` stopped 23 px short of the trunk.

The rule now: an arrow on a bare logo runs on, straight, until it meets the drawing.
`rdg_icons::icon_outline` reads the logo's own SVG into short lines, custom icons included,
and `routing::run_on_to_logo` finds the first one ahead. The gap is 0, as on a tile, a
card or a marker (sections 414 and 418). There are three details:

- A head is 7 px wide, so its side can meet the ink before its tip does. The head stops
  there. Without this, heads drove in between Kafka's rings.
- No arrow goes deeper than the logo's middle.
- A line that meets nothing before the middle stops level with the nearest ink under the
  head's width. If there is none, it stops level with the nearest edge of the drawing.

This is drawing only. The SVG and the draw.io file share the function. Where a plate is
drawn (dark), the arrow still ends on the plate.

Measured over the 100 bundled examples: each end on a bare logo, from the end to the first
ink pixel, for the whole head (its tip or its side) or for a bare line:

- light, 118 ends: within 1 px 19 to 112; more than 6 px off 46 to 5; mean 7.2 to 0.7 px;
- mono-light, 160 ends: within 1 px 19 to 146; more than 6 px off 87 to 9; mean 7.8 to
  0.7 px, with 2 ends that meet no ink at all, before and after.

In light 24 drawings change and in mono-light 28, only in arrow ends. Dark is identical.
Crossings, bends and arrow length are the same, and so is the run time.

Limits. Four ends per theme pass beside Kafka's right rings and would first meet ink just
past the middle. They stop level with the rings, 9 px nearer than before but still beside
them. A few more pass a corner of a logo in the same way. Those need another port. The
outline leaves out `<use>` copies and does not apply clip paths, and it counts white ink
as ink.

Tests: `an_arrow_meets_the_ink_of_a_logo` (rdg-render-svg),
`an_arrow_ends_on_a_logos_ink_and_not_on_its_square` (rdg-render-drawio),
`an_outline_follows_groups_strokes_and_every_path_command` and
`every_icon_has_an_outline_that_fills_most_of_its_box` (rdg-icons).
Example: `iot_fleet_platform`.

## 420. A one-colour icon in a card has no plate (2026-12-25)

In `dark`, every icon beside a card's title stood on a pale square, 22 px, `#e2e8f0`. The
plate is there for brand logos with dark ink (section 124). But a plain grey person or a
database shape had it too, and the square was the brightest thing in its card
(`social_graph_dense`: eight people on eight white squares).

The rule for the icon beside a card's title, in every theme:

- A one-colour mark takes the ink of the card's title and has no plate. A mark is one-colour
  when `rdg-icons` holds a drawing of it to tint and no full-colour logo: the glyphs, the
  person, the database, and three brands it has only as a flat shape.
- Where the theme has no plate colour (`light`, `classic`), the mark keeps its own colour as
  long as that reads 3:1 on the card. On an author's `fill:` where it does not, it takes the
  title's ink.
- A logo keeps its colours. It has a plate only when one of its colours (a fill, a stroke, a
  gradient stop, or black where a shape sets no fill) is under 3:1 on the card.
- That plate has the shape of a bare logo's halo: a disc in `dark`, 24 px, with the logo at
  16 px in the middle of it. No text moves.

draw.io draws the same: both writers ask `NodeLook::card_icon` and `style::card_plate`.

Measured over the bundled drawings in `dark`: 87 card icons, 87 plates before, 46 after. The 25
one-colour marks (21 people, 4 databases) go from 3.9:1 or less on their plate to 15.8:1 or more
on the card. 16 logos (TypeScript, Kotlin, Prometheus) lose the plate; their weakest colour is
3.59:1. Go, Kafka, Postgres, Python, Redis and Rust keep it, as a disc. `mono-dark` had no
plates: its 196 card icons read 17:1 or more. `light`, `mono-light`, `mono-dark` and `classic`
are byte-identical over the 100 drawings.

Limits: logos with and without a disc can stand in one row (`checkout_sequence`). A colour not
written as `#rgb` or `#rrggbb` counts as failing, so the logo keeps its plate. The logo before a
group's caption, a tile's badge and a bare logo's halo are as they were (section 124).

Tests: `a_one_colour_icon_takes_an_ink_that_reads_on_its_card_and_only_a_failing_logo_a_plate`
(rdg-render-core), `a_one_colour_icon_in_a_dark_card_has_no_plate_and_a_dark_logo_a_disc`
(rdg-render-svg and rdg-render-drawio),
`a_logos_colours_are_read_from_its_drawing_and_a_glyph_has_one` (rdg-icons).
Example: `social_graph_dense` with `--theme dark`.

## 421. An arrow keeps off a group's title as it is drawn (2026-12-25)

In classic `custom_style` the arrow into orders-api ran through the last letter of "Core
(custom look)". In `ml_training_pipeline` (mono) and `multi_region_aws` (classic) an arrow
came down 4 to 5 px beside a title, and in `observability_platform` a dashed line ran just
under one. The router keeps off titles. The faults came from three other places:

- **The title was measured in the wrong font.** A group's own `font:` and `font_size:` were
  ignored. The title is now measured in its own size. A font the author names has no letter
  table here, so its text is given a fifth more than the same letters in Helvetica (or a
  monospace face's width, when that is wider). Georgia Bold needs up to 16 % more over the
  152 bundled titles, Tahoma 15 %. Verdana needs up to 27 % and can still come up short.
- **The line-up pass allowed 4 px.** An arrow it moves now keeps the 6 px an arrow keeps
  from a node's caption (`caption_clearance`), on all four sides of the title.
- **The track pass did not know about titles.** When it spreads parallel arrows it now keeps
  each leg, and the two legs joined to it, out of the same box.

One more fix came with it. A leg that already stood within a lane of a node could be slid on
into the node, through its caption. It may still slide within that margin, but not into the
node's box.

Over the 100 bundled drawings (184 titles, 181 in classic), arrows through a title or nearer
than 6 px went from 2 to 0 in light and dark, 1 to 0 in the mono themes and 3 to 0 in
classic. No crossing total rises by more than one.

**Limits.** The clearance is 6 px, not 8. At 8 px eight more drawings moved in light and
dark, for lines that already read as clear. Between 6 and 8 px there are still 15 legs in
light and dark, 17 in the mono themes and 1 in classic. In classic `multi_region_aws` the
arrow into the ALB now lands 9 px right of the box's middle.

Tests: `test_no_arrow_runs_through_or_along_a_groups_title` (rdg-cli),
`a_title_in_an_authors_font_and_size_has_room_for_its_letters` (rdg-layout),
`a_track_never_runs_along_a_groups_title`,
`an_arrow_end_never_slides_into_a_box_it_passes_under` (rdg-render-core). Example:
`custom_style`.

## 422. A sankey's label has one colour behind it (2026-12-25)

A sankey's name stood beside the middle of its node, whatever ran there. Where a node's
ribbons split near its middle, the split ran through the words. In
`sankey_cloud_cost_allocation` 9 of 12 labels had more than one colour behind them. In
`sankey_signup_funnel` "Paid 1.1K users" was taller than its 7.7 px ribbon, whose edges
ran through the letters.

A label now keeps its place only when every ribbon there runs behind all of its line of
text, or behind none of it. One that does not is moved, in this order:

- *Inside a ribbon of its own node*, on either side, the thickest that holds the line of
  text over the label's whole width with no other ribbon crossing it. It stands in the
  middle of that ribbon. When a label changes side, the rest of its column follows where
  it can, so a column reads as one.
- *Outside the flow.* When a label of the first or last column has no such ribbon, the
  whole column goes to the outer side of its bars, over the bare canvas.
- *Just above or below its node*, for a middle column, where the canvas there is clear and
  no other node of the column stands beside it.
- *On a chip*, when there is none of these: one line of text tall, in the colour most of
  the label sits on (section 401).

No move may widen a gap between columns. The usual ink stays where it reads at 4.5:1; a
moved label takes the ink that contrasts with its ribbon.

Labels on more than one colour, before and after (the same in light, dark and classic):
cloud costs 9 and 0 of 12; signup funnel 2 and 0 of 7; campus water 1 and 0 of 11. The
lowest contrast is 10.8:1. On 300 random sankeys, 1,895 of 3,733 labels were cut before;
none is now, and 392 of them stand on a chip.

The cost is width, as in mono: in light, cloud costs go from 688 to 840 px and the signup
funnel from 695 to 866. Campus water keeps its 688. In a dense chart a chip can hide a
short piece of a thin ribbon. In mono, "Started trial" now stands above its ribbon, so
the last chip of section 401 is gone; the other two mono charts draw as before.

Tests: `a_sankeys_label_never_lies_across_a_bands_edge`,
`a_middle_node_thinner_than_its_name_is_named_off_its_bands` (rdg-chart). Example:
`sankey_cloud_cost_allocation`.

## 423. A label's plate is the colour of the groups behind it (2026-12-25)

An arrow label has a small plate behind it, so a line does not run through the letters. The
plate was the canvas colour everywhere (section 405). A group lays a faint tint over what is
under it, 5 % in `light`, 7 % in `dark`, 10 % in `classic`, and nested groups add up. So inside
a group each label sat in a box: pale in `light`, black in `dark`. It was worst four groups
deep, in `hybrid_cloud_deployment`: `#f7f8fa` on `#e5e8ee`, and `#020617` on `#131a2c`.

The rule now: the plate is the canvas with the tint of every group round the label's centre
laid over it, outer first. An author's `fill:` counts too, as before (section 417). The ink is
checked against that plate and keeps its hue: where it reads under 4.5:1 it is darkened or
lightened by the least that does. This holds for arrow labels, end labels, sequence messages
and guards, in SVG and draw.io. Lines keep their colours. On the open canvas nothing changes.

The plate was left alone until now because label inks were only checked against the canvas
colour. Section 417 checks them against the plate itself, so the plate can follow the tint.

Over all bundled drawings, 792 labels per theme (17 of them name git branches or commits):

| | `light` | `dark` | `classic` |
|---|---|---|---|
| plates off the colour behind their centre, before | 314 | 314 | 300 |
| after | 0 | 0 | 0 |
| label inks changed | 192 | 166 | 0 |
| the faintest of those on the new plate, old ink | 3.90:1 | 3.91:1 | - |
| the same, new ink | 4.51:1 | 4.50:1 | - |

Most changes are one small step of the plain grey: `#6b7380` to `#69707d` in `light`,
`#69798f` to `#6b7b90` in `dark`. Nothing moves: only plate and label text colours differ. The
black-and-white themes have no tint and are byte-identical.

Limits: a plate across a group's border takes the side its centre is on, so a corner of it can
show on the other side. A viewer rounds each tint it lays, so four groups deep the plate can be
up to 3 levels of 255 off the drawn tint (it was 21). An author's `label_color:` stays as
written. The hollow step badge near an arrowhead keeps the canvas colour inside.

Tests: `a_labels_plate_is_the_colour_of_the_groups_behind_it` (rdg-render-svg),
`a_label_in_nested_groups_has_the_colour_behind_it_as_its_background` (rdg-render-drawio).
Example: `hybrid_cloud_deployment`.

## 424. Two nodes nearly in one column meet part way (2026-12-25)

In `ride_hailing_platform` the API Gateway stood 12 px right of the WAF above it. The
arrow between them was straight, but it left the WAF 13 px off its middle, so the pair read
as a mistake: neither one column nor two.

The pass that lines arrows up already tried to close such a gap. It moved one of the two
nodes the whole way and left the other alone. Here both moves were refused. The gateway
could not go 12 px left without one more line hugging a border, and the WAF could not go
12 px right without pushing the CDN too close to its own arrow's turn.

The rule now: when neither node can go the whole way, both may move part of the way and
meet on one middle (`lineup::shared_moves`). The parts are tried a pixel at a time. It
applies to a straight arrow that runs along the flow, when each node holds that side for
this arrow alone and the middles are less than half a tile (22 px) apart. The result must
pass the same test as any other move of the pass: no count of the review may rise.

In ride the WAF moves 1 px and the gateway 11, and Identity below follows, so the three
stand in one column. The CDN moves 1 px and the group grows by a few pixels.

**The rule gains one bundled drawing today**: ride, in light and mono-light. No other
drawing's geometry changes. Straight vertical arrows more than 2 px off a side's middle,
between nodes less than 22 px apart: 13 to 12 in light, 10 to 9 in mono-light, 13 and 13 in
classic. Crossings, bends, close pairs, border hugs and `off_centre` do not change in any
of the three; arrow length grows by 10 px in light and in mono-light. In 1,200 random
diagrams of 5 to 8 nodes, 6 use the rule, and all 6 look better.

**Limits.** The other light drawings keep their offset, for these reasons:

- *a spacing rule refuses every move*: `marketplace_platform`, `multiplayer_game_backend`,
  `kubernetes_cluster`, `booking_domain_model`. In marketplace the gateway's move brings a
  cart line within 8.7 px of Identity. Leaving the review's `near_straight` count out of
  the test was tried: it frees none of them;
- *the middles are equal already* and the line keeps off a group's title: `hld`, `lld`,
  `hybrid_cloud_deployment`; or off another arrow on that side: `hospital_schema`;
- *not looked into*: `learning_platform_schema` and the links of two gantt charts.

Test: `test_two_nodes_nearly_in_one_column_meet_part_way` (cli). Example:
`ride_hailing_platform`.

## 425. No line runs inside a hollow arrowhead (2026-12-25)

A hollow head has a meaning of its own: a hollow diamond is an aggregation and a filled one
a composition, a circle at a crow's foot says "zero". The SVG drew each hollow head with
nothing inside and ran the arrow's line on to its tip, so the line cut the triangle, the
diamond and the circle in two. A split hollow diamond read close to a filled one, and a
dashed error arrow left a loose red dash in its triangle.

The rule: the line of an arrow ends at the back of its hollow head. That is the base of a
triangle, the back point of a diamond, the far edge of a circle. It holds at either end of
an arrow, for solid and dashed lines, in flow, class, ER and sequence diagrams and in every
theme. The tip stays where it was, on the outline of the box (sections 133, 414, 418, 419).

- The line gives up the length of the head: 7 px for a triangle, 14 for a diamond, 18.55
  for zero-or-many and 12.95 for zero-or-one. The marker is anchored that much further back.
- At a crow's foot or a bar with a circle, the marker itself draws the short line from the
  circle to the table.
- A dashed line ends at the head's back on a whole dash. Its pattern stretches or shrinks a
  little to fit, as it does between two bus points (section 62): 6 3 became 5.96 2.98.
- A shared trunk keeps its heavier line up to the head's back.
- A last leg shorter than its head keeps 1 px of line, so the head still points along the
  leg. The line may then show beside or inside the head; no bundled example has this.
- In an interactive drawing an unseen path covers the stretch under the head, so the
  pointer still finds the arrow there. The moving streaks still stop 8 px before the end of
  the line, so they now stop 8 px before the head's back.

Filled heads, open heads, bars and crow's feet without a circle are drawn as before. Filling
the head with the colour behind it was not used: that colour is not one colour over a tinted
group, a grid dot or another line. The draw.io file is unchanged; it names the same heads
with `endFill=0` and `startFill=0`, and draw.io draws them itself.

Over the bundled examples, in each of the five themes, 73 of 73 hollow heads had a line
inside (46 triangles, 24 diamonds, 3 circles); now 0 do. Fifteen drawings change, and the
other 85 are byte for byte the same. No tip moved, and crossings (198) and bends (981) are
unchanged in light.

Tests: `no_line_runs_inside_a_hollow_head`, `interactive_a_hollow_head_can_be_pointed_at`,
`a_leg_shorter_than_its_hollow_head_keeps_a_px_of_line` (rdg-render-svg). Example:
`booking_domain_model`.

## 426. A note's text keeps clear of its folded corner (2026-12-25)

A sequence note has its top right corner folded over. The box was sized as the text plus
8 px on each side, and the fold is 8 px wide, so it used up all of the right padding: the
text started 8 px from the left edge and ended on the fold. In `webhook_retry_sequence`
"backoff" touched the fold, and in `incident_response_sequence` "min" ran under it.

The rule now: the fold has a column of its own. A note is as wide as its widest line, plus
8 px on each side, plus the fold's width. The text ends as far from the fold as it starts
from the left edge. The padding on the other sides is what it was.

The room is kept for every line, not only for the first one, which is the only line beside
the fold. The text then stands in one even block, and a note does not change its width
because its longest line moved from the first row to the second.

The lanes are spaced from the same note width, so they make room for the wider note: it
stops as far from the next lifeline as before, and the page grows where it has to. Both
backends take the fold's size from the layout. In draw.io the text box also stops before
the fold (`spacingRight` 12 instead of 4), so text edited there wraps clear of it.

Measured on the drawn letters of the 23 notes in the bundled examples, in all five themes:

- Fifteen notes had no room to spare. Their gap to the fold was -1 to 2 px in the
  monospaced themes and 0 to 4.5 px in classic. It is now 7 to 10 px, and 8 to 12.5 px
  in classic. Each of these notes is 8 px wider.
- Eight notes span several lifelines and had room to spare. They keep their size.
- `checkout_sequence` and its interactive twin are 8 px wider (not in classic),
  `incident_response_sequence` 16 px and `oauth_device_flow` 4 px. The other four pages
  keep their size, and no page is taller.

Limits: the text is measured, not drawn, so a mark such as "ℹ" from a fallback font that is
wider than one letter can take a pixel of the gap. Notes do not look at group borders: in
`oauth_device_flow` the wider "increase interval by 5s" now starts on its group's border.

Tests: `a_notes_text_keeps_its_left_padding_from_the_fold` (rdg-layout),
`a_notes_text_box_stops_before_its_fold` (rdg-render-drawio).
Example: `webhook_retry_sequence`.

## 427. A tall state has the corners of a short one (2026-12-25)

A state's corner radius was 0.4 of its box's height. A box grows with the number of
arrows on it, so in one diagram the states had several shapes. In `tcp_connection_states`
all boxes are 120 px wide, and LISTEN (50 px tall) had a radius of 20, SYN_SENT (72 px)
28.8 and CLOSED (92 px) 36.8. The tall ones read as lozenges, as if they were another
kind of thing.

The rule now: one kind of shape has one radius. A `rounded` box, which is what a state is
drawn as, has corners of 20 px at any height (`style::PILL_RADIUS`). That is what a
one-line state had already, so the common case looks the same. Only a box under 40 px in
height or width gets less: half its shorter side. The SVG file and the draw.io file both
read this number; draw.io's `arcSize` is now absolute.

The line between a rounded box and a full pill has not moved. Fork and join bars, step
badges, sequence dividers and chart tags still have fully round ends, each with its own
radius. `shape: rounded` on any node (the "Mainframe bridge" in `custom_style`) is the same
box as a state, so it follows the new rule. There is no fully round node shape.

Everything that asks where the curve is reads the same function (`style::pill_radius`):
where an arrow end meets the outline, the corner slide of section 76 and the shared faces
of section 80. A tall box now has a longer straight side, so its arrows spread out more.
CLOSED's left side is straight for 52 px, where it was 18.

Measured in light and in mono-light, on the three state examples:

- radii in use: 20, 28.8 and 36.8 px, to 20 px alone;
- arrow ends more than 1 px off the outline: 0 of 96 before and after;
- arrow ends on a curve: 5 to 1. The one left is "close / timeout" on SYN_SENT's top,
  5 px on to the curve and about 14 degrees off square, inside section 80's limit of 20;
- crossings and bends do not change. Arrow length: tcp +3 px, order +5, document -8.

One layout moves. In tcp everything below CLOSED stands 3 px lower. SYN_SENT's outline
under the "close / timeout" arrow is now 3 px higher, because the corner is smaller, and
the compaction keeps the arrow the same room. That label also breaks into two lines, and
CLOSED's two right-hand arrows stand 35 px apart instead of 18.

Tests: `test_a_tall_state_has_the_corners_of_a_short_one`,
`test_an_arrow_end_meets_a_pill_outline`,
`test_an_arrow_meets_a_crowded_pill_face_near_square` (cli). Example:
`tcp_connection_states`.

## 428. A legend's entries are set from ink to ink (2026-12-25)

A legend's marks did not line up. Each mark sat somewhere inside a slot 22 px wide, and the
word began 30 px from the slot's start. A square swatch is 14 px wide, so it began 4 px to
the right of the "Legend" heading and ended 12 px before its word. A line sample fills the
slot, so it began under the heading and ended 8 px before its word. An outlined swatch, for
a category drawn as cards, was 22 px wide beside the 14 px filled ones.

The rule now: a row is set from the ink of its marks, not from slots.

- The first mark of a row starts on the legend's left line, under the heading.
- Every word starts 8 px after its mark's ink ends.
- Every mark starts 20 px (`px(2.5)`) after the word before it.
- An outlined swatch is 14 px square with its stroke, the size of a filled one.

The row layout and both writers read `LegendItem::mark_ink`. It counts the stroke round a
swatch or a diamond, the margin of a bare glyph, and a dash pattern that ends on a gap.

In draw.io, text also stood 2 px too far right, as draw.io pads it unless told not to, and a
heading on the right stopped short of the rule's end. Both now stand where the SVG has them.

Measured in the 45 bundled drawings with a legend, in `light`, `mono-light` and `classic`:

- first mark from the heading's line: 0, 2, 4 or 5 px before, 0 now;
- mark to word: 7.5 to 13.5 px before (draw.io 9.5 to 15.5), 8 now;
- word to next mark: 19.5 to 25.5 px before (draw.io 17.5 to 23.5), 20 now.

Legends are a little narrower. In three drawings that saves a row or puts the legend beside
the title, and all below it moves up: `multi_region_aws` (`classic`) and `swiggy_order_flow`
(`light`) by 43 px, `cicd_environments` (`light`) by 24 px. Elsewhere only the legend moves.

Limits: a bare glyph's ink is exact to about half a pixel. Chart legends have a layout of
their own and are not touched.

Tests: `a_legends_marks_start_on_its_left_line_and_stand_one_gap_from_their_words`
(rdg-render-svg), `a_legends_heading_marks_and_words_stand_on_the_same_lines_as_in_the_svg`
(rdg-render-drawio). Example: `custom_style`.

## 429. Two arrows on a badged face both clear the badge (2026-12-25)

A tile's language badge covers the lower part of its right face and sticks out 4 px beyond
it. In `healthcare_records_platform` an arrowhead stopped on the Java badge, and in
`adtech_realtime_bidding` a purple line grew out of the Kotlin badge. The arrow seemed to
belong to the logo, not to the service. Section 131 slides such an end up the face, but it
gave up when another arrow stood above. That is the usual case: a face with two arrows holds
them 15 and 35 px down a 44 px tile, and the lower one needs the place of the upper one.

The rule now: when the next end up the face is in the way, it goes up first, just as far as
the two need. The pair then stands 12 and 26 px down the tile, 14 px apart. Each move must be
clear in the way section 131 asks: no new crossing, no box touched, no bend added. If either
move is not clear, both ends stay. The two lines keep the pitch of their face between them,
not a full lane, as the count of close pairs already allows. A straight arrow never gives
way. Moved off its middle, `clickstream_pipeline`'s "lookup" lost its label's place and had
to hang it on a leader.

The clear place is now measured from the tile that is drawn (section 414), not from the
wider box round it: the line stands 2 px off the badge's ring, 26 px down instead of 25.
The pass still runs on the chosen drawing alone (`spread::slide_off_badges`), so no layout or
titles bet turns on it. The SVG and the draw.io file share it.

Measured over the 100 bundled examples, 221 badges per theme, ends on the ring or less than
2 px from it: light 25 to 11, mono-light 19 to 6. No line of another node comes within 2 px
of a badge, before or after. Crossings (198 and 196), bends (981 and 988) and close pairs
(14 and 11) are the same. Arrow length grows by 60 and 44 px in all. No label loses its place
on its line. One label beside its line, marketplace's "OrderCreated" in mono, gains a leader.

Limits. Of the 11 ends left in light, five are the lowest of three on one face: 44 px does
not hold three ends above the badge. Two share the face with a straight arrow. The other four
are held by another line, a caption or a junction. Barring the badge's stretch to the router
frees all of them, but it was measured and dropped: crossings go from 198 to 223 in light and
from 196 to 220 in mono-light, bends rise by 10 and 8, and more lines cross foreign groups.

Tests: `two_arrows_on_a_badged_face_both_stand_clear_of_the_badge`,
`a_straight_arrow_does_not_give_way_to_one_under_the_badge` (rdg-render-core).
Example: `healthcare_records_platform`.

## 430. An arrow has one corner radius, and no hop sits on a bend (2026-12-25)

One arrow could turn with a round corner, then with two tight ones: adtech's path to its
events had radii of 14, 6.7 and 4.8. Each corner took 28 % of its own shorter leg, up to 14
px, and shrank again beside a crossing. In mono healthcare_records_platform one call line
had corners of 2 and 0. Hops were squeezed too: one of radius 1 stood on that line's square
corner, and others of 4 and 3 on corners of netflix_architecture and social_graph_dense.

The rule:

- Every corner of an arrow has the same radius: the largest that all of them can take, at
  most 14 px. A corner takes at most half of each leg beside it, so the two corners of a
  jog share the jog. It ends 1 px short of a hop, and never reaches a junction dot.
- A round corner is never tighter than 4 px. A leg under 8 px has square
  corners, both ends of a jog alike, and the arrow's other corners keep their radius.
- A hop is always 5 px. It is drawn only where it clears a corner of 4 px at every bend
  beside it (10 px from the bend). That holds for the line that hops, the line it hops
  over, and a line it runs along. Any other crossing is drawn plain. This replaces the
  smaller hops and the square corners beside them of section 130.
- draw.io gets the same radius as `arcSize`; its own default is 10 px. It measures a leg
  between two corners from the end of the first curve, so there the radius is also at most
  a third of such a leg, which keeps both of its corners alike.

One radius for the whole arrow was chosen over a smaller one for the jog alone. Half a leg
is far more than 28 % of it, so the common radius stays large: 423 of the 563 arrows with a
bend have the full 14 px in `light`, and the smallest radius is 5.2.

Over the bundled examples in `light`, arrows with more than one radius go from 145 to 0,
square corners without a dot from 2 to 0, small hops from 2 to 0 and hops by a bend from 2
to 0. In `mono-light` they go from 144, 3, 3 and 5 to 0. 47 drawings change in each theme.
No arrow moves: the points of all 943 arrows are the same, and so are crossings and bends.

Limits: a few crossings beside a bend have no hop (netflix_architecture,
social_graph_dense, mono healthcare_records_platform). Lines 2 to 5 px apart cause them,
which only the routing can part. draw.io places and sizes its own hops.

Tests: `every_corner_of_an_arrow_has_one_radius`, `no_hop_sits_on_a_bend`
(rdg-render-svg), `an_arrows_corners_have_the_radius_of_the_svg` (rdg-render-drawio).
Example: `adtech_realtime_bidding`.

## 432. A description fills its header (2026-12-25)

`interactive_event_flow` set its 76-character description on three lines of about 27
characters, under a rule 501 px long. One line needs 501.6 px, so it missed by a hair. The
next width the layout tried was the title's, so the text became a narrow column at the left.

The rule now: a description that does not fit on one line fills the width its header has.

- With no legend, or with the legend under it, that is the whole header, margin to margin.
- With the legend at the right of the title, it is the room up to the legend, less a gap of
  four units. If that room is under 40 average characters, the legend goes under the
  description and the description takes the whole header.
- The last line is not one stray word when the line before it can spare another.
- A word longer than the room keeps a line to itself. Only then can text widen the canvas.

A description that fits on one line is set as before, and so is the legend with it.
Charts wrapped at the right width but then evened their lines out, so two lines filled about
half of the header. They now use the same function, `fill_lines` in rdg-layout.

Measured over the 55 examples with a description, in five themes, before and after:

- `interactive_event_flow` (all but `classic`): 3 lines to 2, longest line 27 to 64
  characters. Its drawing moves up 14 px, and nothing in it changes.
- `hld` (`mono-light`, `mono-dark`): 2 lines still, longest 31 to 39. One line needs 376 px
  and the header has 371.
- `heatmap_latency_change` 45 to 73, `scatter_service_latency` 53 to 96, `treemap_repo_size`
  53 to 91, `venn_service_safeguards` 38 to 59, `interactive_heatmap_library_visits` 35 to
  54: 2 lines still, so nothing moves.

Limits: a sequence diagram keeps its description on one line and grows its canvas for it.

Tests: `a_description_fills_its_header_and_not_the_width_of_its_title`,
`a_long_description_stops_short_of_the_legend_or_has_the_header_to_itself`
(rdg-render-core), `a_filled_paragraph_leaves_no_stray_word_and_breaks_no_long_one`
(rdg-layout). Example: `interactive_event_flow`.

## 433. A language is shown under its proper name (2026-12-25)

Some languages stood in lower case under a node: "[scala]" and "[elixir]" beside "[Go]",
"[TypeScript]" and "[Kotlin]". The table that turns a key into a name had only twelve
entries. Scala, Elixir, PHP, Dart, R, Perl and Lua have a logo, but they were not in it, so
the raw key was printed. A language `language:` has no logo for, such as Haskell, printed
nothing at all.

The rule now: `language:` is looked up in one table, whatever case it is typed in.

- A known key or a common spelling shows the proper name: `scala`, `SCALA` and `Scala` give
  "[Scala]", `golang` gives "[Go]", `cpp` gives "[C++]", `fsharp` gives "[F#]".
- The table's name wins over the author's own capitals when the key matches.
- A runtime keeps its own name: `node` and `nodejs` give "[Node.js]", where they gave
  "[JavaScript]". The logo is still JavaScript's.
- A word the table does not know is shown exactly as typed: `myLang` gives "[myLang]".
- `technology:` is the author's own text. It is never changed, and it still wins over
  `language:`.

The same text goes to the SVG, to draw.io and to the tooltip of an interactive drawing.
`rdg` still warns when a language gets no logo. The warning now says that no icon is drawn,
not that the language is left out.

Measured over all 100 bundled diagrams, SVG in five themes and draw.io in two:

- lower-case captions: 11 nodes in 8 diagrams before (8 Scala, 3 Elixir), 0 now;
- no other bracketed caption changes;
- no layout moves: in those 8 diagrams only the name itself differs, in `classic` too.

Limits: a caption is left out when the node's label already contains it, letter for letter.
A one-letter name is easily found there, so "Cache" with `language: c` shows no "[C]".
Some languages have a logo for `icon:` that `language:` does not pick, such as Haskell.

Tests: `a_language_is_shown_under_its_proper_name_and_an_unknown_one_as_typed` (rdg-schema).
Example: `multiplayer_game_backend`.

## 434. A key's name and a box's outline read in every theme (2026-12-25)

In `classic` the most important row of a table was the hardest to read. The name of a
`[PK]` field took the table's outline colour as it was, `#a78bfa`, 2.72:1 on white. Class
boxes had a `#cbd5e1` outline, 1.42:1 on the canvas, and their inner rules were 1.17:1.
No contrast test looked at key names or outlines. With one in place, `light` and `dark`
fail too: their class outlines were 2.41:1 and 2.36:1, and `light`'s key name 4.49:1.

The rule now, for tables and class boxes (`NodeLook`, so SVG and draw.io agree):

- The outline stands 3:1 off the canvas and off the box's own fill. A fainter colour is
  mixed toward black or white, so it keeps its hue, by the least that does.
- A key's name is the outline's hue, taken on by the least that reads 4.5:1 on the fill.
- The rules inside a box show the outline at 40 %, so they are always quieter than it. No
  floor existed for such a rule. `light` drew 1.41:1, a hairline like the one under the
  title (section 227), so the test asks for 1.4:1.

It works on the theme's own colours, so a custom theme gets it too. No theme file changed.

| theme, box | outline on canvas | outline on fill | rule | key name |
|---|---|---|---|---|
| `classic` table | 2.60 → 3.04 | 2.72 → 3.18 | 1.44 → 1.52 | 2.72 → 4.50 |
| `classic` class | 1.42 → 3.05 | 1.48 → 3.19 | 1.17 → 1.50 | - |
| `light` table | 5.36 | 4.49 | 1.77 | 4.49 → 4.51 |
| `light` class | 2.41 → 3.01 | 2.56 → 3.20 | 1.41 → 1.50 | - |
| `dark` table | 7.41 | 6.29 | 2.08 | 6.29 |
| `dark` class | 2.66 → 3.45 | 2.36 → 3.06 | 1.35 → 1.49 | - |

The black-and-white themes passed (4.74:1 at worst) and their SVGs keep their colours. Names
and types already read 4.7:1 or more everywhere. draw.io used to draw the inner rules in
`text.dim`; it now uses the SVG's colour, so they change there in all five themes.

Limits: an author's `color:` stays as written on the outline; the key name still takes a step
of it that reads. Other cards keep their category's colour (`classic`'s green service is
1.9:1), so a table's violet is a shade darker than a cache's beside it or the legend's. The
outline is checked against the canvas, not a group's faint tint: 2.94:1 in a `classic` group.

Tests: `a_tables_and_a_classs_outline_rules_and_names_stand_off_their_card_in_every_theme`
(rdg-render-core), `a_key_fields_name_is_drawn_in_a_step_of_the_accent_that_reads`
(rdg-render-svg), `a_tables_key_and_rules_have_the_colours_of_the_svg` (rdg-render-drawio).
Examples: `ecommerce_erd`, `booking_domain_model`.

## 435. A logo drawn on a solid square has a tile's corners (2026-12-25)

A store drawn as its logo is a bare drawing: Redis, Kafka and Postgres have a shape of their
own. DynamoDB's logo is a blue square with a drawing on it. It stood as a hard 48 px block
with sharp corners in diagrams where every tile, card and group is rounded (`video_blobs` in
`youtube_architecture`, `inventory` in `multiplayer_game_backend`). In `dark` the four
corners also stuck out of the light disc behind the logo, by 2 px.

The rule now: a logo node whose artwork is a solid square gets a tile's round corners. The
radius is the theme's `icon.tile.radius` scaled from the tile's size to the logo's: 10 on
44 px is 10.9 on 48 px. In `dark` the logo now stays inside its disc.

The artwork decides, not a list of names. `rdg_icons::square_inset` looks for one filled
shape with a corner within 2 % of each corner of the icon's box. A frame does not count,
nor does a square that is already rounded. Of all bundled icons four are such a square in
colour: ClickHouse, DynamoDB, JavaScript and TypeScript. The last two stand 1 % in from
their box, and the corners are cut from the square itself. In the one-ink themes DynamoDB is
a drawing with no square, so it is untouched; ClickHouse and JavaScript are still squares
there, and are rounded. A custom icon follows the same rule.

The logo keeps its 48 px. At a tile's 44 px it stood smaller than the logos beside it and
2 px off its arrows, and the router reads that size.

Arrows follow the new shape. `routing::run_on_to_logo` gives such a logo the corners it
gives a tile (section 414), so an end near a corner runs on to the curve.

The corners are cut in the logo's own SVG (`rdg_icons::logo_document`), and draw.io gets
that document as its image. No draw.io style clips an image to round corners.

Measured on all 100 bundled examples in five themes, SVG and .drawio, with the rule on and
off: only the two examples above change, in `light` and `dark`. In `light` three arrow ends
of `youtube_architecture` move, by 0.2, 1.7 and 2.5 px, onto the curve. Every other point of
every route is the same, and so are the totals (crossings, bends, length).

Limits. Only a node drawn as its logo is rounded. The small logos in a card, on a tile's
badge and before a group's caption keep TypeScript's sharp square, at 13 to 20 px. A solid
rectangle that is not square is not rounded. The draw.io image was checked as an SVG, not in
draw.io itself.

Tests: `a_logo_drawn_on_a_solid_square_gets_round_corners_and_no_other_logo_does` (rdg-icons),
`a_logo_on_a_solid_square_has_a_tiles_corners_and_an_arrow_meets_them` (rdg-render-svg),
`a_logo_on_a_solid_square_is_an_image_with_a_tiles_corners` (rdg-render-drawio).
Example: `youtube_architecture`.

## 436. In one ink, an author's icon keeps its drawing (2026-12-25)

In `mono-light` and `mono-dark` the Storefront badge of `custom_style` was a flat disc. The
author's icon is an amber circle with a white triangle on it, and every `#` colour in a custom
icon was painted in the theme's ink, so the triangle had the circle's colour (1:1). Colours
written another way (`orange`, a gradient's stops) were not touched at all and stayed in colour.

An author's icon now maps its colours to tones by lightness. The darkest colour takes the ink.
Near-white (luma over 0.9) takes the paper: white in a dark ink, black in a light one. The
colours between take even steps, up to 0.6 of the way to the paper, so the lightest of them
still shows on the paper. The steps go by order and not by amount, so a red ground and a green
figure of nearly the same lightness come apart too. An icon of one colour is all ink, as
before. A shape that sets no fill counts as black, unless it is a line that sets its stroke.

| Icon | Before | mono-light | mono-dark |
|---|---|---|---|
| white triangle on amber | 1:1 | 19.8:1 | 20.1:1 |
| green triangle on red, near one lightness | 1:1 | 7.3:1 | 5.7:1 |

Bundled icons do not lose their drawing. The marks with a one-ink glyph are drawn for one
colour, with real holes. The logos with only a colour form are drawn in greys (section 124)
and stay byte-identical, except three. `argocd`, `grpc` and `memcached` link their own parts
with `xlink:href`, and their grey form did not declare that prefix. An SVG page declares it,
so they showed there; draw.io embeds each icon as its own image, and that image did not parse.
The prefix is now declared.

Both writers take the icon from `icon_document`, so SVG and draw.io agree. The colour form of
all bundled icons is byte-identical to before.

Limits: colour names other than black and white, and `rgb()` or `hsl()`, count as middle
lightness. They stay apart, but their order may be wrong, and `rgba()` loses its transparency
(`#rrggbbaa` keeps it). Values in single quotes and pictures inside an icon keep their colours.

Tests: `a_custom_icons_figure_still_shows_on_its_ground_in_one_ink`,
`a_line_with_no_fill_of_its_own_does_not_grey_a_custom_icons_ground`,
`a_one_ink_logo_that_links_its_parts_parses_alone` (rdg-icons). Example: `custom_style`.

## 437. A label on its line shows straight line on both sides (2026-12-25)

A label that sits on its arrow often began exactly where a corner's curve ended, or a few
px inside the curve. The reader could not see where the line turned, and the text looked
pushed against the bend. In `ride_hailing_platform`, "ETA" and "request driver" did this
though each had 100 px of free line below. The old rule measured 10 px from the corner
point. Since section 430 the curve reaches up to 14 px from that point, and the pull
towards the source put the label at the very start of its leg.

A label on its line now keeps 12 px of straight line between its plate and a corner's
curve, or the back of an arrowhead. When its first seat lacks that, it looks once more:

- it takes the middle of its leg, but no more than 80 px down the leg, so it stays near its
  source;
- a leg that cannot give the 12 px loses to another leg of the same arrow that can;
- the new seat is at most 160 px along the arrow from the old one. Without this limit, two
  labels went to the far end of their arrows and read worse;
- it cuts no other line, and every earlier rule on nodes, titles, captions, other labels
  and a fan's shared stretch still holds. If nothing fits, the label stays where it was.

This look comes last, on the drawing only. The compactor and the lineup still judge the
first seat, so no box, route or titles bet changes.

In the SVG, a dashed line leaves no dot beside a plate. Its dashes stretch or shrink by up
to 12 % until each piece that shows beside the plate is a gap long or more.

Labels with under 12 px on a side: light 114 to 10, mono-light 111 to 7, classic 112 to 11.
Dash pieces under 3 px: light 34 to 1, mono-light 24 to 2. No label left its line, went
onto a leader or cut another line, and all routing totals are the same.

Limits: a leg too short for text and clearance, with no other leg in reach, keeps its label
as it was. draw.io moves the labels too, but cannot shift a dash, so a dot can still show
there. Labels on their line next to siblings beside theirs (3 fans in light, 4 in mono)
are unchanged.

Tests: `a_label_on_its_line_stands_clear_of_the_bends_curve`,
`a_label_leaves_a_leg_it_fills_for_one_with_straight_line_on_both_sides` (rdg-render-core),
`a_dashed_line_leaves_no_dot_beside_its_labels_plate` (rdg-render-svg). Example:
`ride_hailing_platform`.

## 438. Titles in one row stand on one line, under tiles and logos alike (2026-12-25)

In `marketplace_platform` the title "search", under a brand logo, stood 7 px below "media"
and "warehouse", under tiles in the same row. Four other large drawings had it.

A row was already lined up by its marks, but by the slot each mark takes, not by the mark
as drawn. A tile is 44 px in a slot of 50 (its badge hangs 6 px over the corner); a logo is
48 px in a slot of 64 (its halo). With the slots' middles level, the drawn middles were 3
px apart and the slots' feet, where the titles hang, were 7 px apart. A row of nodes
outside any group was placed by the boxes' tops or centres instead, which put titles up to
20 px apart (`fan_arrows`).

The rule now:
- The caption starts one distance below the middle of a tile or a logo, 32 px: right at the
  halo's foot, and a caption gap below a badge. A tile's caption stays where it was; a
  logo's comes up 4 px. A logo's box keeps its height, so its arrows and ports do not move
  and sections 414 and 419 hold as they were.
- In a top-to-bottom row the drawn middles of the marks are on one line, in a group, in a
  tier of loose nodes, and in a drawing with no groups. Their tops are 2 px apart, half the
  difference in size. The lines under the titles hang free at the foot.

Light: neighbouring titles 1 to 16 px apart, 26 pairs to 17, none of them left inside one
top-to-bottom row; mono-light 20 to 17. Crossings 198 to 199, bends 981 to 989, length
+0.3 %; mono-light 196 to 196, 988 to 987, +0.1 %; classic (no such marks) does not move.
A trial shift of 1 or 2 px gave 199 to 202 crossings, so this is noise. The dearest are
`video_conferencing_platform` (light: length +4 %, crossings 17 to 19) and
`data_mesh_domains` (mono-light: length +5 %, crossings 9 to 8).

Limits. Left to right, an arrow meets a tile 3 px below its drawn middle (the middle of its
slot), so a tile's title is 2 to 3 px above that of a logo it is joined to
(`iot_fleet_platform`). Moving the tile's port closes that, but re-routed 27 drawings and
made the video one 31 % longer. Nodes in different groups side by side can still differ.

Tests: `a_rows_tiles_and_logos_stand_on_one_line_and_so_do_their_titles` (rdg-render-svg),
`a_rows_tile_and_logo_cells_start_their_titles_on_one_line` (rdg-render-drawio). Example:
`marketplace_platform`.

## 439. A heatmap's colour scale is one bar, flush with its title (2026-12-25)

The colour scale over a heatmap showed thin lines across it, light on a light canvas and
dark on a dark one. They were not in the data. The bar was drawn as one rect per pair of
ramp colours, set edge to edge. At a zoom such as 150 % some of those edges fall on half a
pixel, both neighbours are drawn half clear there, and the canvas shows through. On the
deploys heatmap four of the five joins (x = 61, 95, 161 and 195) showed at 1.5x.

Now the scale is one shape. In the SVG it is one rect filled by one `linearGradient` with a
stop per ramp colour, each stop where its value lies, so a midpoint off the middle takes
its neutral stop with it. There is no join left to show, at any zoom. The gradient keeps
its id, `ramp-0`, with the chart's own prefix when the chart is interactive (section 300).

draw.io's gradients have two colours, so there the bar is still one cell per pair of stops.
Each cell now reaches 1 px under the next one, so no two of them only touch.

The scale also starts on one line in every bundled heatmap: the left edge of its title and
of the header. A scale whose first tick stands at its very start (0 on the deploys and
library heatmaps) used to move in by half of that tick's label, to x = 28 under a title at
24, while the diverging scale stood at 24. The reason still holds: the first label must not
stick out left of the title (section 209). So now the label gives way, not the bar: it is
drawn off its tick's centre and starts at the title's edge. Every other label stays
centred on its tick.

| | Before | After |
|---|---|---|
| Shapes in the bar, sequential / diverging (SVG) | 6 / 2 | 1 / 1 |
| Seams seen at 1.5x, deploys and library | 4 each | 0 |
| Bar's left edge, sequential / diverging | 28 / 24 | 24 / 24 |

Limits: the first label gives way only as far as it stays a label gap (6 px) clear of the
second. Where wide labels stand close (1,000 to 3,000 in steps of 500), the bar still moves
in by what is left over (6 px there). In the mono themes the stripes over a diverging bar's
upper arm (section 233) are still pieces side by side; no line was seen between them at
1.5x. The draw.io overlap is checked in the file, not in a draw.io window. This replaces
section 209's "one piece per ramp interval" for the SVG.

Tests: `the_colour_scale_is_one_bar_with_a_stop_per_ramp_colour`,
`the_colour_scale_and_its_first_label_start_under_the_legend_title` (rdg-chart),
`a_colour_scale_is_a_cell_per_pair_of_stops_each_reaching_under_the_next`
(rdg-render-drawio). Example: `heatmap_deploys_by_hour`.

## 440. A gantt arrow starts on the bar, not in the air at its corner (2026-12-25)

A milestone usually falls exactly where the task before it ends. Section 204 sent that
arrow straight down from the bar's end onto the diamond's top corner. But a bar has round
corners (radius 4): at its very end the edge stops 4 px above its bottom line, so the
arrow began in the air beside the corner, joined to nothing. When the diamond was on the
next row the whole arrow was 10.4 px long, 5.4 of line and 5 of head, and read as a blob.

Now an arrow leaves or enters a bar's top or bottom edge only on its flat part, at least
the corner radius in from either end. At the sides it still meets the middle of the end
face, and at a diamond it meets a corner. The drop straight onto a milestone stays, but
only where the milestone lies over the flat part of the bar and the drop is at least a
head and a stub long (5 + 8 = 13 px). Otherwise the arrow goes down from the bar a stub
(8 px) before the diamond's left corner, then right into that corner: the same "down, then
right" as between two bars. This changes the first of section 204's plain routes; the
others, their order and the clearances of section 231 are as they were.

A bar too short for that keeps the old way out: 8 px before its end, or its middle when it
is under 16 px wide, then back left through the gap, down, and right into the diamond. Two
milestones on one date in neighbouring rows are joined the same way, since the straight
drop between them is 10.4 px. No bar, diamond, label or date moves.

Measured over the three gantt examples in five themes (155 arrows): starts off the flat of
the edge 25 before (5 in each theme), 0 now; ends 0 and 0; arrows under 13 px long 20
before, 0 now. In the migration plan "Verify row counts" ends at x 591: its arrow left at
591 and now leaves at 575.2 and enters the diamond at 583.2. The other 26 arrows of each
theme are unchanged. The draw.io edges carry the same points.

Limits: such an arrow leaves 15.8 px before the bar's end, where one to a following bar
leaves 8 before it. When a second task runs into the same milestone, its arrow may now
join the first at the left corner instead of coming down onto the top one.

Tests: `an_arrow_meets_the_flat_of_a_bars_edge_or_a_corner_of_a_diamond`,
`an_arrow_runs_from_the_predecessors_end_to_the_successors_start` (rdg-chart). Example:
`gantt_migration_plan`.

## 441. A treemap label stands as far from the top of its tile as from the side (2026-12-25)

A treemap label sat 4 px from the left edge of its tile, but its capitals stood 7.9 px under
the top edge, nearly twice as far. A turned label had the same fault on its side: 4 px from
the bottom edge, 7.9 px from the left one. The 4 px padding was measured to the line's box,
and a line's box has almost 4 px of air over its capitals.

Now the padding is measured to the letters. `chart.treemap.padding` is 5 px (it was 4), and it
is the distance from the tile's edge to the start of the text and to the top of its capitals
(0.7 em tall, as in section 409). A turned label has the same two distances in its own
direction. It still starts at the tile's bottom-left and reads upward, as section 239 decided.
A group header's name also starts 5 px in, so it lines up with the names under it.

The far ends of a label need less air than its corner: 3 px past the longest line, and 3 px
under the last line's box (`FAR_PAD`). So a line has exactly the room it had before
(4 + 4 = 5 + 3), and no name is cut that was whole. Down the tile a label now needs 3.9 px
less, so some tiles gain their value. The order of what a tile shows (sections 230, 237 and
239) is unchanged: a tight tile still shows its full name alone.

Measured on both examples in all five themes, start edge and capitals, before then after:

- level labels: 4 and 7.9, then 5 and 5;
- turned labels: 4 and 7.9, then 5 and 5;
- headers: 4 and 5.5, then 5 and 5.5 (the name stays centred in its strip).

Labels that changed form, the same in every theme: Backups (cloud bill), sequence, mindmap,
scene and cli's other (rdg lines) showed the name alone and now show the value too. In classic,
cli's other already had both but turned, and is now level. No label lost anything.

Limits: a name in small letters with no tall first letter looks a little lower than one with a
capital. "Load balance…", "heatm…", "timel…", "dispa…" and "Cloud / Front" are as they were. In
the mono themes the strip of hatch left beside a label that nearly fills its tile is up to
2 px narrower, and a tile that gained its value (mindmap, scene, Backups) keeps only a rim.

Tests: `a_labels_capitals_are_as_far_from_the_tiles_edge_as_its_first_letter` (rdg-chart);
`a_turned_treemap_label_is_a_vertical_label_from_the_tiles_bottom_left` (rdg-render-drawio).
Example: `treemap_cloud_costs`, `treemap_repo_size`.

## 442. What almost lines up in one tier lines up (2026-12-25)

In `adtech_realtime_bidding` the Event pipeline group stood beside Reporting with its top
border 8 px lower, and so did its tiles. The two boxes ended on the same line below. The
same slip of 5 to 16 px showed in most of the large drawings: compaction closes each
group up by its own rows, and a group centred in its tier is off by half of what its
content is shorter.

A last pass on the chosen drawing (`tiers.rs`) now levels the tier. A slip is a
difference of at most two units (16 px); more is a real difference and stays.

- **Rows.** In a top-to-bottom drawing, a row of nodes that misses the row beside it, in
  another group or its own, slides up or down onto its line. Arrows into its top or
  bottom faces get longer or shorter; an arrow into a side face takes its leg along.
- **Borders.** Of two sibling groups side by side, the one whose top or bottom stops
  short grows to the other's line. No content moves, and no border grows more than 16 px.

A step is kept only when it brings no group or node nearer than the group gap (a padding
when they stand side by side), sweeps over no arrow and hugs none, keeps the group's
title clear, keeps the edge labels their room, makes the page no taller, and leaves every
count of the review as low as it was. The pass runs after all bets, so it flips none.

Sibling groups a slip apart, before and after: tops 12 to 1 and bottoms 15 to 2 in light,
12 to 3 and 12 to 1 in mono-light, 12 to 1 and 13 to 2 in classic. Neighbouring nodes a
slip apart: 54 to 42, 53 to 39, 41 to 23. Crossings, bends, close pairs, border hugs and
canvas sizes are the same in all three themes; arrow length grows by 0.03 % at most.

Limits: a row stays where a label would lose its room. In `healthcare_records_platform`
API edge and Interoperability share their borders now, but the FHIR gateway is still
12 px low, since "FHIR R4" would touch a node. The same holds for two rows of
`fintech_core_banking` (9 px). Rows of a left-to-right drawing do not move
(`iot_fleet_platform`: marks 1 to 3 px apart), as their arrows run along the row.

Tests: `rows_a_few_px_apart_in_two_groups_side_by_side_stand_on_one_line`,
`the_shorter_of_two_groups_side_by_side_grows_to_the_others_line` (rdg-render-core).
Example: `adtech_realtime_bidding`, `multiplayer_game_backend`.

## 443. Two arrows never run side by side as one smudged line (2026-12-25)

In `netflix_architecture` the billing service's SQL arrow came down 5 px beside the dunning
worker's retry arrow; in `social_graph_dense` two arrows ran 4 px apart between Erin and Frank;
in `kubernetes_cluster` (mono) two calls came down 5 px apart for 159 px. At normal size each
pair read as one thick line, and it was hard to see which arrow went where. The passes that
set the arrows (spread, line-up) keep the number of close pairs from rising, but did not look
at how close each pair is.

**Rule.** After every layout choice is made, any two legs of different arrows that run side by
side for 12 px or more under a tile's port pitch (14 px) are parted: to a lane (18 px) where
there is room, else to that pitch. The gentlest move that works is taken:
one arrow drops a short jog of its own or slides over; or the two trade the lines they turn
on, so they cross and never run side by side; or both slide apart.
A move is kept only when it passes no closer to a box, a border or another arrow than the
spacing rules allow, and when no count of the review rises: crossings, bends, jogs, border
hugs, labels off their line and the rest. Lines that share a trunk or a bus stay one line.

**Numbers**, before and after, over all examples. Pairs drawn within 7 px of each other: light
2 to 0, mono-light 4 to 0, classic 3 to 2. The review's own close pairs (under a lane): light
14 to 12, mono-light 12 to 9, classic 14 to 15. Crossings stay at 199, 196 and 184; bends 989,
987 to 985, and 872. No title placement changes. Six examples move; the rest are the same to
the byte.

**Limits.** Two pairs within 7 px stay, both in classic, because the gap they run in cannot
hold both lines and their stubs: `adtech_realtime_bidding` (7 px) and
`healthcare_records_platform` (6 px). Some 8 to 12 px pairs stay for the same reason or because
parting them would push a label off its line (`fintech_core_banking`, `hospital_schema`,
`kubernetes_cluster` light, `youtube_architecture`). In `social_graph_dense` the 4 px pair is
now 13 px, and the arrow that moved leaves Erin 14 px below its neighbour, which the review
counts as one more close pair.

Tests: `two_arrows_never_run_side_by_side_as_one_smudged_line`,
`two_arrows_with_no_room_to_slide_trade_the_lines_they_turn_on` (rdg-render-core). Example:
`netflix_architecture`.

## 444. A thin chart line that carries meaning reads in every theme (2026-12-25)

A pie's leader lines, the rings of a bubble chart's size legend and the dashed outline of a
heatmap cell with no data almost vanished. They were drawn in the axis colour, which is
quiet on purpose (section 227): 1.9:1 on mono-dark's canvas, 2.1:1 in mono-light, 2.4:1 in
light and classic. But an axis line only frames the plot. These lines say something no other
mark says: which slice a label names, how big a bubble is, which cell is missing.

Now such a line takes the axis colour moved toward the text ink by the least step that
reaches 3:1 (WCAG 1.4.11) on everything it crosses: the canvas (the author's
`canvas.background` when set), a quadrant's four tints, and a venn's fills and their
overlaps. It is worked out at draw time (`Ctx::telling_stroke`, with the `graphic_ink` step
of section 228), so a custom theme gets it too and there is no new theme key. A colour that
already passes is kept. The width stays the axis width.

On the canvas, before and after (pie and donut leaders, legend rings, no-data outlines, and
a scatter's leaders):

| theme | before | after |
|---|---|---|
| light | `#9aa3b2` 2.39:1 | `#868e9b` 3.11:1 |
| dark | `#64748b` 4.24:1 | the same |
| mono-light | `#b3b3b3` 2.10:1 | `#919191` 3.15:1 |
| mono-dark | `#404040` 1.91:1 | `#5f5f5f` 3.10:1 |
| classic | `#94a3b8` 2.45:1 | `#8491a3` 3.06:1 |

A quadrant's leader goes from 1.75 to 2.31:1 on its worst tint to at least 3:1 (dark already
passed). A venn's leader starts on an overlap, where it was 1.08 to 1.80:1, and is now at
least 3:1 there, so it stands well off the canvas (`#646973` in light, `#c6c6c6` in
mono-dark). Draw.io draws the same colours.

What stays quiet: axis lines, ticks, gridlines, a quadrant's dividers, and the two that
section 236 calls furniture, a timeline's stems and a waterfall's connectors. Light's and
classic's gantt arrows, cherry-pick arrows and tree and journey lines also stay as they
are (2.4 to 3:1): the user chose that in section 236.

Limits: in the mono themes the new grey is the palette's faintest grey or next to it
(`#919191`, `#606060`); a 1 px line is not mistaken for a hatched wedge or a bubble.

Tests: `a_line_that_carries_meaning_reads_and_an_axis_line_stays_quiet` (rdg-chart).
Example: `pie_incident_causes`, `donut_cloud_spend`, `scatter_bubble_markets`,
`heatmap_latency_change`, `interactive_heatmap_library_visits`.

## 445. A chart over time runs from its first point to its last (2026-12-25)

A weekly area chart that began on 5 January had 29 px of empty plot on its left and none
on its right. The gridlines and the axis ran on past the sheer left edge of the fill,
which looked like missing data. The cause was a rule of section 202: when the data starts
at most half a tick step past a tick, the axis started on that tick, so that the first
month was named. The far end always stayed at the last point.

The plot of a line or area chart over time now spans the data exactly, at both ends. Tick
marks stand only at round times inside that span. The purpose of the old rule is kept:
when the data starts just past a tick, the plot's left edge carries the name of the
period the data starts in (`Jan 2026`), and the ticks after it read `Feb`, `Mar`, `Apr`.
That name has no tick mark, because no month starts there. It is always the first
point's own period: quarterly ticks over data from 10 February open with `Feb 2026`, not
with January.

Measured, left edge of the plot to the first point: `interactive_area_signups` 29.1 px
before, 0 now (light, dark and both mono themes); `line_api_latency` 23.5 px before, 0
now (all five themes). The last point is on the right edge before and after. In classic
the signups chart fits weekly ticks, starts on one, and does not change. The readout of
an interactive chart takes its stops from the same positions, so it follows.

Limits: a name that would touch the first tick's label is left out, and the first tick
carries the year instead (daily data from a Thursday on weekly ticks opens with
`Mar 9, 2026`). Data that starts more than half a step past a tick gets no name at the
edge, as before. Number axes, gantt charts and timelines are unchanged: the last two
still widen both ends to whole ticks (`time::nice`).

Tests: `a_time_axis_runs_from_its_first_point_to_its_last_and_names_the_first_month`,
`a_first_period_with_no_room_for_its_name_leaves_the_year_to_the_first_tick`,
`a_start_is_just_past_a_tick_up_to_half_a_step` (rdg-chart).
Example: `interactive_area_signups`, `line_api_latency`.

## 446. A label inside a pie slice stands in the middle of its width (2026-12-25)

"Other 17%" in the incident pie stood 5 px from the divider on its right and 28 px from
the edge on its left. An inside label was centred on the slice's bisector (section 203),
at the first radius where its padded box fitted. The bisector halves the angle, not the
width: in a slice with one upright and one slanted edge, a level line of text on it is
pushed against the upright one.

Now the label takes the middle of the room it has. At each radius from the middle of the
band outward (4 px steps, as before) the box slides left and right at that height for as
long as it keeps the same clearance (the 4 px padding and half the separator) from both
dividers, the rim and a donut's inner edge. It stands in the middle of that run. Of the
radii, the one with the longest run wins, and the first one on a tie. So the labels of
one pie stay near the middle of the band, and one moves outward only when that gives it
more room.

The rules of section 203 are kept: the same clearance, the same 4.5:1 ink on an
unhatched fill, and a leader for a label that fits nowhere. "Fits" now means anywhere
across the slice at that height, not only on the bisector, so a few labels come inside
that had a leader before. None can go the other way.

Measured on `pie_incident_causes`, free px left / right of the label at its height:

| label             | light, before | light, now  | classic, before | classic, now |
|-------------------|---------------|-------------|-----------------|--------------|
| Other 17%         | 28.0 / 5.4    | 17.9 / 16.1 | 23.4 / 4.8      | 21.3 / 19.5  |
| Bad deploy 40%    | 9.7 / 13.1    | 11.2 / 11.6 | 15.8 / 19.2     | 17.3 / 17.7  |
| Config change 22% | 11.0 / 7.9    | 9.7 / 9.1   | 8.9 / 6.4       | 17.6 / 17.5  |
| Capacity 12%      | leader        | leader      | leader          | 6.8 / 8.4    |

Dark reads as light; the mono themes do too, but hatch Config change, which keeps its
leader. Over 60 generated pies and donuts the mean difference between the two sides went
from 19.5 to 0.9 px, and 15 of 114 leaders became inside labels.

Limits: the clearance is measured square to each edge, so beside a slanted or curved edge
the two level gaps can differ by a few px (11 px at most, in a donut's ring). In a donut a
label can stand away from the ring's bisector, where the ring runs level enough to hold
it. The bundled donut's labels all stay outside.

Tests: `a_label_inside_its_slice_stands_in_the_middle_of_the_width_there` (rdg-chart).
Example: `pie_incident_causes`.

## 448. A group's members stand centred between its sides (2026-12-25)

In `docs/lld` the cards of `rdg-layout` stood 84 px from the group's left border and 32 px
from its right one, with nothing on the left but an arrow passing through. In `deep_nesting`
the two regions hold the same things, yet AZ eu-1b stood 12 px and AZ us-1b 26 px off the
middle of its region. The layout sets room aside left of a group's content before the arrows
are final, for a lane or for an arrow that comes in past the end of the title. Later passes
move the arrow and leave the room.

A last pass on the chosen drawing (`sides.rs`, after section 442's), inner groups first:

- **Borders.** Where the sides differ by more than 8 px, the border on the wider side moves
  in, all the way if it can, else as far as it can. No node or arrow moves.
- **A nested group alone in its row** slides, with all in it, to the middle of the group
  round it, when its arrows leave by a side face and only get longer or shorter. A straight
  arrow is never bent for it.

An arrow, a self-loop, a label or the title that uses the wider side keeps its room. A border
in one line with a sibling's stays, and so do section 442's shared lines. No count of the
review may rise, except that a slide does not count "nearly straight" arrows.

Groups uneven by more than 8 px, of 172: light 73 to 40, mono-light 74 to 40, classic 54 to
4; summed, 2,607 to 1,215 px, 2,899 to 1,216 and 1,633 to 97. Crossings, bends and close
pairs are the same; arrows are 24 px longer in all in light and mono-light. Seven canvases
get narrower in light (`edge_cdn_delivery` 1204 to 1098) and none grows. No titles bet flips.

Limits: most groups left have an arrow, a label or the title in the way. In `custom_style`
the SQL arrow runs down the wide side. A nested group fed straight from above stays off the
middle (`k8s_deployment`'s data namespace, 92 px).

Tests: `a_groups_member_stands_centred_when_nothing_uses_the_wider_side`,
`a_groups_border_keeps_off_an_arrow_that_runs_down_its_wider_side`,
`a_groups_border_brings_its_title_onto_no_arrow_from_above`,
`a_nested_group_alone_in_its_row_stands_in_the_middle_of_the_group_round_it`
(rdg-render-core). Example: `lld`, `deep_nesting`.

## 449. A radar's ring values share one pad, in the colour behind it (2026-12-25)

*Replaces one part of sections 218, 224 and 225: the backing of a ring value is no longer
always the surface colour. Where the values stand is unchanged.*

Each ring value stands on a small pad that hides its ring's line. The pads were painted in
the canvas colour over the series, so inside a tinted shape they showed as bright boxes
(dark ones in the dark themes). They also differed in one column: a value that had no room
near the centre kept 1 px of padding and a 1 px corner (section 225), the others 2 px and
2 px, so "1" and "20" looked like another kind of label.

Now, once section 225 has placed the column:

- **One pad per chart.** Every pad takes the least padding any value of the column had to
  shrink to, and the same corner radius and height. A pad only ever gets smaller, about
  its own centre, so nothing section 225 cleared can touch it again.
- **The colour behind it.** A pad is the canvas with the fill of every series that covers
  its centre laid over it, in drawing order. It hides the ring's line and nothing else shows.
- **One ink that reads.** The values keep the axis ink. When it falls under 4.5:1 on any
  pad of the column, the ink of all of them moves toward the text ink just until it passes.

Measured on both radar examples in the five themes. Pad against what lies behind it: up to
53 levels of 255 apart before, at most 1 now (rounding, classic only). Padding either side
of the text: 1 or 2 px before, 1 px everywhere now. Lowest contrast: 4.55:1. The ink moved
in the database chart only, in light (`#5b6474` to `#555d6c`) and mono-dark (`#a3a3a3` to
`#a5a5a5`). draw.io gets the same pads and inks, as one cell per value.

Kept on purpose from section 225: "1" stands 1.5 px and "20" 6 px outside their rings
(5.5 px in classic), to keep a dot's reach from the spokes, and "60" is slid along its ring
to clear an outline. Every other value is centred on its ring's line to 0.01 px.

Limits. When a profile crosses the column in every gap, a pad still covers a few pixels of
an outline, as before, and takes the colour at its centre, so part of it can differ from
the fill on the far side of that outline. In an interactive radar a faded series fades
away from under its pads, which keep their colour while the other series is lit.
Tests: `ring_values_share_one_pad_in_the_colour_behind_it_and_read_on_it` (rdg-chart).
Examples: `radar_database_evaluation`, `radar_service_maturity`.

## 450. A timeline's tick labels stand on their ticks, and ticks show past the dots (2026-12-25)

On the project history, "2026" stood 11 px left of its tick, 3 px from v2.0's stem, and
all but 0.4 px of the tick was hidden under v2.0's dot. The reader could not tell what
the label marked. The shift was section 229's: a tick label that a stem below would cross
stepped aside. Its purpose stays (no stem crosses a tick label); its means change.

A tick label is always centred on its tick. Across, a stem below that would come within
half a flag gap of a tick label is not drawn: that event's flag goes above the axis, as
it already did over a period. The tick labels are all below, so above is always free.

Section 229 had tried this and dropped it, since the flags left of the turned one stacked
again and the history grew from 722 to 778 px. So after a flag is kept above for a tick
label, each flag still free to stand below is tried above too, from the left, and stays
there where that makes the chart shorter. In the history "SVG output" goes above with
v2.0: six levels above and two below, where it was five and three, on the same height.
A timeline where no dot is near a tick label is stacked as before.

A tick is as long as a dot's radius, half its ring and the theme's `tick_length` together
(10 px in the bundled themes, from 4), across and down. So a tick under a dot still shows
its 4 px beyond the dot's ring, and one just beside a dot is no longer a sliver.

Measured in all five themes, SVG and draw.io alike: the worst label offset is 0 (from
11.4 px, 10.4 in classic); the shortest visible tick is 4 px (from none: "2025", "02:05"
and "03:20" were wholly hidden). The history is 728 px tall (from 722) and the incident
437 px wide (from 431), both from the longer ticks. On 60 random timelines of 10 events
the mean height is within 11 px of the old one for years, months and days alike.

Limits: single timelines can come out taller or shorter (-106 to +118 px on the random
sets), and where dates crowd the tick labels most flags stand above. This replaces the
last paragraph of section 229 and "steps aside instead" in section 205.

Tests: `a_tick_label_stands_centred_on_its_tick_and_the_tick_shows_past_every_dot`,
`a_flag_kept_off_a_tick_label_leaves_the_history_as_short_as_before` and, unchanged,
`no_stem_or_leader_crosses_a_tick_label` (rdg-chart). Examples: `timeline_rdg_history`,
`timeline_incident_vertical`.

## 451. The step control is evenly spaced and keeps the drawing's margin (2026-12-26)

The step control (section 303) looked uneven. Its buttons stood at equal steps, but an icon
does not fill its button: a play triangle is 5.6 px wide, the arrow 11. So the gaps one sees,
from the ink of one icon to the ink of the next, were 12.1, 10, 6.3, 4.3 and 7.1 px, with
7.6 px of padding on the left and 4.4 on the right. The pill also sat 8 px from the canvas's edges,
where everything else keeps 24.

**Spacing.** Now every gap is the same, measured on the ink. The count is one item, in a slot
as wide as its widest value (`17/17`). The gap is 11.4 px, the least at which the narrowest icons
still get a press area 17 px wide with none overlapping. Both ends have 7.5 px of padding. An
icon that changes in place (play and pause; the arrow standing, marching, streaking) keeps the
same ink width, so nothing shifts when it is pressed.

**Place.** The control first looks for a free spot on the drawing's own margin: 24 px from the
sides and at the height where the header starts (28 px in a graph with a header, 12 px in a
sequence diagram). There it must also be clear of the boxes round the arrows, the group borders and
the header's rule, because so far inside the canvas it is among the drawing. With no free spot
it goes where it went before: 8 px from the edge, then 4 px, then smaller, then the bottom
edge (section 303), clear of nodes, labels, badges, titles and the legend.

Measured in a browser at natural size:

| | before | after |
|---|---|---|
| gaps between inks | 12.1, 10, 6.3, 4.3, 7.1 | 11.4 each, at the widest count |
| padding, left and right | 7.6 and 4.4 | 7.5 and 7.5 |
| from the canvas's side | 8 | 24 |
| press areas | 17 wide | 17 wide, none overlap |
| pill, one- and two-digit counts | 109 and 120 wide | 130 and 141 wide |

Limits: a count narrower than the widest leaves its slot's spare room on both sides (`0/17`
stands 14.4 px from its neighbours). `layout_hints`, `loan_approval_flow` and
`swiggy_order_flow` have no free spot on the margin and keep the control 4 px from the edge.

Tests: `interactive_the_step_controls_icons_stand_evenly_apart`,
`interactive_the_step_control_keeps_the_drawings_margin` (rdg-render-svg).
Example: `interactive_ci_pipeline`, `interactive_checkout_sequence`, `interactive_fan_services`.

## 452. A value panel leaves clear what its mark is read against (2026-12-26)

Pointing at a heatmap cell lights its row and its column, so the reader can compare it with
them. The value panel (section 308) then covered one or two of those very cells. Its place only had to
clear the cell itself.

Now a place must also clear what the mark is read against:

- *a heatmap cell*: every cell and label in its row and column, cells with no data included;
- *any other mark*: the nearest mark on each of its four sides, the nearest one there of its
  own series, and the data before and after it, each with its labels.

The panel tries the same distances as before, 12 to 96 px, now at eight places: above, right,
left, below, and the four corners. A corner clears a row and a column at once, so that is where
a heatmap's panel goes: above right, or flipped to another corner near an edge of the picture.
It stands by the cell, not by the pointer, so it does not move while the pointer crosses the
cell. If the pointer's own surroundings have no such place, the same search runs round the
mark's box. If that finds none, the old rule holds: a place that clears the mark itself.

A line or area chart keeps its panel beside the guide line (section 308). There the values
compared are on the guide, and the panel lists them all.

Measured in a browser, pointing at each of the 524 named marks of the 33 bundled charts with
such panels, at natural size:

| panels that cover | before | after |
|---|---|---|
| a cell of the lit row or column (132 cells, three heatmaps) | 111 | 0 |
| a neighbour as defined above | 243 | 10 |
| the mark itself | 9 | 1 |
| the canvas's edge | 0 | 0 |

By keyboard, all 49 cells of `interactive_heatmap_library_visits` keep their row and column clear.

Limits: ten marks in six charts have no clear place and cover a neighbour (`gantt_migration_plan` 1,
`radar_database_evaluation` 2, `radar_service_maturity` 2, `timeline_incident_vertical` 2,
`timeline_rdg_history` 2, `treemap_cloud_costs` 1), and `gitgraph_hotfix_vertical`'s cherry-pick is
still covered by its own panel. With the chart shrunk to 400 px the panel is larger beside
the marks, and 43 marks cover a neighbour (298 before) and 3 heatmap cells a cell of their row or column
(111 before). On a crowded chart the panel can hide axis or category labels.

Tests: `a_panel_stands_clear_of_what_its_mark_is_read_against` (rdg-render-svg).
Example: `interactive_heatmap_library_visits`, `heatmap_deploys_by_hour`, `interactive_bar_revenue`.

## 453. A focus ring follows the node, and a lit node's groups stay strong (2026-12-26)

**The ring.** A click on a node and then Esc left a square ring round it. A click alone
does not draw the ring (`:focus-visible`), but the browser takes any key pressed later, Esc
too, as a sign that the keyboard is in use, and draws it then. The ring was also a plain rectangle
round tile and caption together, whatever the node's shape.

Now the script marks the root (`rdg-ptr`) while the focus came from a pointer, and no ring shows
then. Esc keeps the mark; any other key removes it, so someone who goes on with Tab sees where they are.
For the keyboard the ring is a copy of the node's own first shape, 4 px out: rounded round a
tile, a circle round a start dot, a diamond round a decision. A bare logo has no box and a person's first shape is only
the head, so those get a rounded ring round logo or figure and caption. It is 2 px at any zoom, in
the theme's text colour as before (section 300), which is at least 3:1 on the canvas in all five
themes. Arrows, legend rows, group titles and chart marks keep the outline they had, and lose it
after a click in the same way. Without the script a node keeps the plain outline.

**The groups.** While a node was lit, every group faded to half, the one round the node too.
Now each group fades alone, and a group with anything lit in it does not, nor does any group
round that one. This holds for highlighting and for step playback, in graphs and in sequence
diagrams. A group with nothing lit in it fades to half as before.

Measured in a browser over every bundled diagram with groups that the check covered, with a
small nested one added: pointing at 395 nodes, a group round a lit node was faded 387 times,
now 0; over 201 steps, 164 times, now 0. A group with nothing lit is at 0.5 in every case, before and after.

Tests: `interactive_a_lit_nodes_groups_keep_their_strength`,
`interactive_only_a_keyboards_focus_is_ringed_and_in_the_nodes_shape` (rdg-render-svg).
Example: `interactive_event_flow`, `interactive_fan_services`, `interactive_checkout_sequence`.

## 447. A git graph's labels all start at one place from their dots (2026-12-26)

In the release flow, "Invoice PDF export" lay almost wholly left of its dot: it started
109.6 px before the dot's centre, where other labels start 6 px after it. The
"hotfix/2.3.1" pill started 24.6 px before its dot. Both came from section 221, which let
a label hang back over its dot so that the merge after it need not wait for the whole
label. That kept the chart narrow, but the label no longer said which dot it belongs to.

Now every label across starts at its dot's right edge (dot centre + `dot`, 6 px), and
the steps between commits make the room. This replaces section 221's hanging back and
its second pass. The rest of that section stands: each commit still takes the least step
its labels need, and a label keeps `label_spacing` from other labels and dots.

To keep section 221's purpose, a narrow chart, the label itself takes less of the lane.
Its pills (branch name, tags) stand on one row and the whole message goes under them,
where before the message ran on after the pills. The messages of one lane share one line
just over it, whether or not a label has pills. The message still wraps at `wrap`.

Measured on the release flow, before and after:

- light, dark, mono-light, mono-dark: 1365 x 364 to 1327 x 445 px;
- classic: 1195 x 364 to 1154 x 445 px (its two labels were 18 and 82 px before the dot);
- all 12 labels start 6 px from their dot in all five themes (10 of 12 before);
- no label meets a line, a dot or another label.

The vertical orientation already had one column for all labels, 14 px right of the last
lane, on one line each. It is unchanged: the hotfix example is byte-identical.

Limits. A lane that has a label with both pills and a message is one text line (16.2 px)
taller, so the release flow is 81 px taller. A long message with no pill before a merge
has nothing to stack, so the merge now waits for all of it. The small chart that tested
section 221's rule goes from 353 to 473 px wide.

Tests: `every_commit_label_starts_at_one_offset_from_its_dot`,
`pills_stand_over_the_message_so_the_flags_stay_narrow` (rdg-chart); they replace
`a_label_hangs_back_over_its_dot_so_the_merge_after_it_need_not_wait`. Example:
`gitgraph_release_flow`.

## 454. Two git graph lines that share a run stand side by side (2026-12-26)

In the release flow, `develop` (orange) and `hotfix/2.3.1` (pink) both start at main's first
commit and ran down one vertical line. The line painted last hid the other, so pink seemed
to grow out of the orange branch where orange turned away. Later the hotfix's two merges, one
into main and one into develop, ran along one horizontal line and then forked. In the mono
themes both are dashed, and the dashes ran together at the fork.

Now connectors that would share a run stand side by side, a line and a ring's width apart
(`line_width` + `ring`, 4.5 px between centres, so 2 px of page shows between them). Each one
is in sight from its dot to its turn, and each still starts at the dot, not beside it.

- Across the lanes at one commit: the branches it starts and the merge that comes into it.
  The branch to the nearest lane stands last in time, because it turns first; a merge
  stands first. So no line crosses its neighbour.
- Along a lane: the merges that leave one commit. The first to turn stands outermost, on the
  side it turns to. If the branch goes on after the merge, its own line keeps the lane and
  the merges stand beside it.
- Lines that share a run are centred on where the one line was. Going up from a commit in the
  across orientation, the last line keeps its place, because the commit's label starts just
  right of it.

Both orientations use the rule, and draw.io gets the same points: each edge leaves its commit
at its own place on the dot and stays attached to it.

Measured on the release flow in light: the two stems were both at x 31 for 53 px, and are now
at x 28.75 and 33.25. The two merges were both at y 409.25 for 170 px, and are now at
y 407 and 411.5. The canvas is as before (1327 x 445 px; classic 1154 x 445). The vertical
hotfix example has no shared run and does not change.

Limits. The outermost line must still meet the dot, so with four or more lines at one side of
a commit they stand closer: four are 3.2 px apart, and from five on they touch, as stripes of
at least 1.6 px each. This replaces section 213's rule that the nearer branch's corner stays
on top of the farther one's run; the paint order now matters only where lines cross.

Tests: `connectors_sharing_a_run_stand_side_by_side_and_leave_their_dot` (rdg-chart).
Example: `gitgraph_release_flow`.

## 455. A git graph's lines end the same way at every mark (2026-12-26)

A line stopped 2 px short of an ordinary commit's dot and of a reverse commit's crossed dot,
but ran right into a highlight's square and a merge's ring. So on one lane some marks looked
detached and others joined.

The 2 px gap is a chosen rule: section 213 takes the dataviz method's surface ring, a ring in
the page's colour round each mark (`ring`). A dot carries it as its outline. A merge's outline
is its own colour and a square has none, so those two had no surface ring.

Now they have one too, as a shape in the page's colour under the mark: a disc under the merge
ring, and a rounded square under the highlight. The square's corners are rounded by the
mark's radius plus the ring, so the gap is the same at its corners as on its sides. The colour
is the surface the chart stands on: the theme's background, or the chart's own
`canvas.background`. A cherry-pick's dashed line and the side-by-side lines of section 454
end at the same gap.

Measured from the mark's edge to where a line comes out, in 24 directions round each mark:

| Mark | Before | Now |
|---|---|---|
| dot, reverse | 2 px | 2 px |
| highlight (square) | 0 px | 2 px |
| merge (ring) | 0 px | 2 px |

It holds in all five themes. Both examples keep their canvas size (1327 x 445 and 442 x 333
px in light).

In draw.io the ring under a merge or a highlight is a cell of its own, and the lines stay
attached to the mark, so dragging a commit still drags its lines.

Limits. In draw.io that cell stays where it was when only the mark is dragged, as a reverse
commit's cross already did. It has the page's colour, so it shows only where it lies on a line.
Select both to move both.

Tests: `every_line_ends_as_far_from_every_mark_shape` (rdg-chart).
Example: `gitgraph_hotfix_vertical`.

## 456. A group's sides are even to what shows of its members (2026-12-26)

In `observability_platform` the Collection group stood 54 px left of its first tile's caption
and 40 px right of its last one's, with nothing but an arrow passing through. Section 448 had
called it even: a logo or a tile stands in a box wider than its caption (a short name, or
room for many arrows), and the sides were taken to that box, which no reader sees.

The rule of section 448 now runs twice on each group. First to the members' boxes, as before.
Then, where the sides still differ by more than 8 px, to what is drawn: the mark and its
caption for a logo, a tile or a flowchart marker; the box for a card; the border for a nested
group. The second run has the same guards as the first: no arrow, label or title loses its
room, no count of the review rises, no node or arrow moves. The border never passes into a
member's box, though that box does not show.

Three groups are centred by it, in light and in mono-light: `observability_platform`'s
Collection (54 and 40 px to 40 and 40), `ml_training_pipeline`'s Model registry (42 and 32 to
32 and 32) and `data_mesh_domains`' Platform (32 and 41 to 32 and 32; the canvas is 9 px
narrower). Groups uneven by more than 8 px, of 172: light 40 to 37, mono-light 40 to 37,
classic 4 and 4; summed, 1,215 to 1,182 px, 1,216 to 1,183, 97 and 97. Crossings, bends,
length, close pairs and border hugs are the same in all three.

Limits, the 37 left in light by what holds the border:

- 16, the title: moved in by even 8 px, it would come within a caption's air of an arrow
  from above (one of them, `signalling`, also has a label there).
- 9, an arrow's leg runs down the wider side (`custom_style`'s SQL arrow).
- 1, a label stands in it (`lakehouse_pipeline`'s lake).
- 7, a nested group alone in its row: evened, its own box would stand as far, or nearly as
  far, off the middle of the group round it (`deep_nesting`'s four subnets).
- 2, the border is one line with a sibling's over or under it (`ride_hailing_platform`'s
  core with its data stores, 26 px), which section 448 keeps.
- 2, the sides differ by 8 px and a fraction, too little to move.

`multi_region_aws`' public subnet is one of the 16, and stays 16 px off the middle of its
VPC: a straight arrow feeds it from above. So does `k8s_deployment`'s data namespace, 92 px.

Tests: `a_groups_sides_are_even_to_the_tile_that_shows_not_to_the_box_it_stands_in`
(rdg-render-core). Example: `observability_platform`.

## 457. A value panel covers nothing where there is room (2026-12-26)

Section 452 made a value panel leave clear what its mark is read against. Two holes were left.
The search tried eight places only, so a wide panel by a small dot often found all eight taken
while a place a little to one side was free. And it saw only the mark's neighbours: a panel
could hide the label of an event, a tick or a tile that was no neighbour.

Now a panel counts everything a reader could lose: every named mark, and every text of the
chart (labels, ticks, categories, legend, title). Lines that lead to a label, grids, axes and
the fill of an area are not counted. The search goes ring by ring, 12 to 60 px out. On each
ring it tries above, right, left, below and the corners, then slides along the ring's four
sides, 4 px a step. The nearest place that covers nothing is taken.

With no such place within 36 px, these rules choose:

- *The mark itself* is never covered.
- *What the mark is read against* (section 452) is covered only if every place near does so.
- *Its own label* is next to free, as the panel repeats it. So a dot on a timeline has its panel
  over its own label, close by, and not in an empty spot far off.
- *Any other mark or text* counts by the share of it that is hidden, times the distance. A
  corner of a big tile is cheaper than a whole number. A slide must save a fifth to be worth it.
- *From 36 to 60 px* a place is taken only if it covers nothing and the near one costs more
  than the mark's own label or a sliver, or if it spares what the mark is read against and hides
  little else. Past 36 px a panel begins to read as another mark's; past 60 px it does.

A mark under 24 px has its panel by the mark, not by the pointer, so it stands still. A
heatmap's cell and keyboard focus did this already; all use the one search. A line or area chart
keeps its panel beside the guide line (section 308).

Measured in a browser over the 533 named marks of the 33 bundled charts with such panels, both
versions by the same count (any overlap at all; section 452 counted more coarsely):

| panels that cover | natural, before | after | 400 px wide, before | after |
|---|---|---|---|---|
| a cell of the lit row or column | 0 | 0 | 4 | 3 |
| another mark it is read against | 12 | 7 | 41 | 38 |
| any other mark | 302 | 231 | 369 | 285 |
| a label of another mark, a tick or other text | 175 | 54 | 276 | 153 |
| the mark's own label | 0 | 21 | 0 | 21 |
| the mark itself | 1 | 0 | 2 | 0 |
| the canvas's edge | 0 | 0 | 0 | 0 |
| nothing at all | 131 | 268 | 53 | 166 |

Keyboard focus (514 marks), in the same order: 0 to 0, 15 to 7, 293 to 230, 203 to 56, 0 to 21,
0 to 0, 0 to 0, and nothing at all 105 to 248; at 400 px 4 to 3, 46 to 39, 354 to 286, 268 to
142, 0 to 19, 0 to 0, 0 to 0, 49 to 155.

A move of the pointer within a mark costs 0.03 ms (median, 0.17 before), 2.0 ms at worst (4.9
before). The first move onto a mark costs 0.4 ms (0.5 before), 7.4 ms at worst (5.2 before):
the first one on a chart also finds what there is to cover. The script grows by 1,235 bytes.

Limits: tiles, flows and heatmap cells fill their charts, so most panels there must stand on some
mark. `treemap_cloud_costs`' Lambda tile keeps its panel over the empty foot of the tile above.
Three tiles of `treemap_repo_size`, one flow of `sankey_cloud_cost_allocation` and one dot of
`journey_onboarding` (by 8 px²) now touch a neighbour that a panel further off used to clear.

Tests: `a_panel_hides_no_other_mark_and_no_label_of_the_chart`,
`a_panel_slides_along_its_mark_to_a_place_that_covers_nothing`,
`a_panel_stands_clear_of_what_its_mark_is_read_against` (rdg-render-svg).
Example: `radar_database_evaluation`, `timeline_incident_vertical`, `timeline_rdg_history`.

## 500. The arrows move by CSS animations the script only switches (2026-12-25)

Dashes (section 302) look as before and streaks (section 303) nearly so; what moves them has
changed. This section replaces what those two say about how the script moves the arrows and
how a stroke that stood still catches up.

**Why.** A script moved the arrows on `requestAnimationFrame`, 30 times a second. A streak
travels 110 px a second, so it went in jumps of 3.7 px, and on a 120 Hz screen three frames
in four showed no movement. Each update of the streaks wrote about 1,060 attributes on 288
strokes (core banking, 36 arrows). The script did this because the style's own march cannot
reach a raised `<use>` copy: a rule that names the root matches nothing inside one.

**What.** A rule with no ancestor selector does apply inside a copy, animations included. So
the march for script files is `.rdg-<hash>-m{animation:rdg-<hash>-flow ..}`, and the streaks'
is `.rdg-<hash>-s>path`, named by the root id so that two diagrams on one page do not share them.
The script adds and removes these classes when the reader switches the mode, and writes
nothing per frame. The rules that name the root stop or fade what is not lit; a copy matches
none of them, which is right, since a copy is always lit. Steps without `flow` carry the
keyframes too, and the script gives each dashed stroke its `--o` and `--p` while it marches.

**Streaks.** (Four strokes then, three since section 505.)
After each stroke stands one group with four see-through strokes, made the first
time streaks are chosen and taken out when they are switched off. Their dashes all end at one
common offset, so they share one animation and one delay. Their path is cut 8 px before the
end that carries the head. A stroke's distance along its fan is a negative delay, so streaks
still meet at a junction and go on as one. Each of the four carries the animation itself:
with one animation on the group, inherited by its strokes, the page cost more than twice as
much, since a browser works out an inherited value again for every stroke below it.

*Four strokes, not eight.* The cost grows with the strokes, and at 60 updates a second eight
cost too much. The four are 64, 48, 32 and 16 px long at strengths .30, .46, .53 and .61, which
add up to .30, .62, .82 and .93 from the tail's tip to the head. Eight strokes of 8 to 64 px at
.28 each gave .28 .48 .63 .73 .81 .86 .90 .93. So the tail is as long and the head as strong,
but it fades in four steps of 16 px and not in eight of 8 px. The table is in the script
(`chain`).

**One clock.** All arrows run on one clock, which starts when the mode is switched on; the
script reads it from the page's own animation time. When what is lit changes, before the next
paint, every stroke that moves is set to it, and once more a frame later, since an animation
that starts again takes a frame to start.

**A raised copy** starts its animations at zero, so the script gives every stroke in it a
delay, `--d`, of minus the clock. The original hidden under it stands still: with both moving,
every lit arrow was animated twice. When the light goes out the original goes on at the clock.
A copy starts late by the frames its first picture takes: one or two as a rule (3.7 px for
streaks), up to seven seen on core banking (13 px). By that much a stroke moves on when its
copy goes.

**What behaves differently.**
- A dashed stroke that stood still no longer runs half as fast again to catch up: it is set to
  the clock. It therefore jumps by up to one dash period (10 px for most dashes) while its
  opacity changes, and the dashes of two arrows on one line fall on each other again; six
  bundled drawings have such a pair, up to 168 px long.
- Streaks that faded stand still, and are put back in step the same way, while still unseen.
- In a raised copy the pale line and the streak are there at once; they do not ease in over
  300 ms, since a new element has nothing to ease from. On the arrows not raised the times are
  as before: out in 150 ms, in again in 300 ms.

Reduced motion, `flow` alone, a stripped script and effects off work as in section 302.

**Measured** in a headless Chromium at 60 Hz, drawing 900 px wide, main thread work in ms a
second (mean of five runs), before and after. The arrows now move on every frame, twice as
often as before.

| | core banking | checkout sequence |
|---|---|---|
| dashes | 12.1, 18.7 | 10.9, 15.5 |
| dashes, one node lit | 3.0, 2.4 | 12.4, 12.3 |
| streaks | 43.0, 47.7 | 32.2, 32.0 |
| streaks, one node lit | 17.2, 27.5 | 16.7, 19.2 |

The numbers move by a third from run to run on a busy machine. What the arrows cost more is
paint: the browser paints a new picture 60 times a second, not 30 (with one node lit on core
banking 15.8 ms a second, 7.7 before). The script writes nothing per frame.

The head, the tail's end and the cut of the four strokes against the old script's of the same
lengths, on four drawings (98 strokes, four of them backward): within 0.17 px. With every
effect off all outputs are byte-identical. Highlight with flow grows by 870 bytes, steps by
2,196.

Tests: `interactive_arrows_move_by_css_animations_that_reach_raised_copies`,
`interactive_flow_marches_every_dashed_stroke_towards_its_head`,
`interactive_steps_play_the_badges_in_reading_order` (rdg-render-svg).

## 501. An icon's drawing is written once per SVG (2026-12-25)

A logo or glyph used to be copied into the SVG at every node, badge, group title, table row
and legend row that shows it. Over the 100 bundled drawings icons were 52 % of all SVG bytes,
and 23 % of all bytes were second and later copies of an icon already in the same file
(marketplace_platform: 72 KB of 150).

Now each distinct drawing is one `<symbol>` at the end of the file's `<defs>`, in the order
first used, and each place that shows it is a `<use class="node-tech-icon">` with its x, y,
width and height, referenced by `xlink:href`, which older renderers need (the root declares
the namespace). A symbol keeps the aspect ratio the same way the nested `<svg>` did, so the
picture is the same.

The symbol's id is `rdg-` and the FNV-1a hash of the drawing (what the icon's key and style
resolve to), so it does not depend on the order of the nodes, one icon in two inks is two
symbols, aliases of one drawing share one, and two files inlined in one page share an id only
for the same drawing. Ids inside the drawing (gradients, clip paths, the one-ink filter) take
the symbol's id as prefix. An icon used once is a symbol too: one rule, for a few bytes
(custom_style, whose icons barely repeat, grows by 486).

In an interactive file the hidden original of a raised item (section 300) also gets
`.rdg-up use{opacity:0}`: shapes behind a `<use>` that set their own fill or stroke opacity
(elixir, memcached, argocd, firebase, supabase) are out of reach of the rule that hides the
rest, and `opacity` keeps the pointer events, so hovering still works. The rule is 36 bytes
in every interactive file.

The draw.io output does not change.

Measured on the 100 drawings: plain SVG 3,124,017 to 2,469,947 bytes (20.9 % less; gzip 4.3 %
less), interactive 4,666,477 to 4,021,679 (13.8 % less; gzip 3.0 % less). marketplace_platform
150,126 to 83,437, ride_hailing_platform 159,847 to 94,435, adtech_realtime_bidding 120,827 to
63,648. Rasterised at twice the size (rsvg-convert), no pixel differs in any of the 200 files,
light theme; dark and the one-ink themes were compared on six icon-heavy drawings, also with
no pixel different. Every .drawio is byte-identical.

Tests: `an_icon_is_drawn_once_and_shown_by_reference`, `no_two_icon_drawings_share_an_id`,
`a_symbols_inner_ids_take_its_id`.

## 502. The arrows' layer is kept apart while arrows move (2026-12-25)

The arrows cross the whole drawing, so at 60 pictures a second (section 500) a browser drew
nodes, icons and text again under and over them each time. The page's own thread shows little of
this; the work is in the browser's graphics process.

While arrows move the root has the class `rdg-move`, and the arrows' layer, `.rdg-edges`, gets
`will-change:opacity`. The browser then keeps that layer apart, and what lies under and over it
as pictures that stay, and draws only the arrows again. With the arrows off, by the control or
by reduced motion, the class is gone and the file is drawn as before.

With something lit, the moving arrows are the raised copies, which are not named in the rule.
A trace shows that only the layer of the copies is drawn again: the lit arrows with their own
nodes, labels and badges, 4 to 9 texts where it was 76 to 153. The rest of the drawing stands.

**Measured** in a headless Chromium, drawing 1,300 px wide, CPU as % of one core, page process
+ graphics process, median of five runs of 4 s: the script before section 500, section 500
alone, and now. Another program was busy on the machine throughout, so a point is noise.

| | before 500 | 500 | now |
|---|---|---|---|
| core banking, dashes | 2.5 + 3.0 | 4.0 + 5.7 | 4.7 + 3.2 |
| core banking, streaks | 6.5 + 6.0 | 10.0 + 10.3 | 7.5 + 5.5 |
| core banking, streaks, one node lit | 2.7 + 7.0 | 4.7 + 12.8 | 3.5 + 3.5 |
| checkout sequence, dashes | 2.2 + 2.7 | 3.5 + 5.7 | 3.0 + 3.7 |
| checkout sequence, streaks | 5.5 + 5.2 | 6.0 + 9.7 | 5.5 + 4.5 |
| checkout sequence, streaks, one node lit | 2.5 + 5.2 | 6.5 + 11.2 | 2.7 + 3.0 |

**What still differs in the picture.** What is kept apart is set on the screen's grid by itself,
so a thin line or edge can be drawn a fraction of a pixel off while arrows move. Pixels that
differ by more than 6 of 255 levels from the same frame without the rule, streaks stopped at
one moment, drawing 1,300 px wide; the same page taken twice differs in none:

| | every still layer kept | only the arrows' layer (now) |
|---|---|---|
| core banking | 2,699 | 2,404 |
| checkout sequence | 24,012 | 1,463 |
| data mesh | 10,285 | 9,744 |
| ad bidding | 20,248 | 19,498 |

**Why only this layer.** The first form kept every layer but the arrows' (groups, lifelines,
nodes, labels and so on) with `will-change:transform`. It saved as much, but a sequence
diagram's lifelines and activation bars went from crisp to soft while arrows moved. With
the present form the pixels that differ at all are 38,000 to 74,000, where the first form had
467,000 to 771,000. The first form also needed every new layer to be named. `will-change:transform` on the arrows' layer and the raised copies
is worse than either: core banking's streaks took 11.6 + 9.3, against 8.1 + 6.0 for `opacity`
on the same layers in the same run.

**Memory.** The browser holds 5 to 20 layers of 6 to 11 million pixels together, the page's own
2 million included, so roughly 25 to 45 MB while arrows move, and more on a sharper screen. The
first form held 13.1 million for the checkout sequence, now 6.2, and 12.2 for core banking, now
11.1; for the data mesh it held less, 6.0 against 7.4.

Text smoothing on Windows, where a layer kept apart may lose the coloured kind, is untested.

The rule and the class add 94 bytes to a file whose script moves arrows; no other file changes.

Test: `interactive_only_the_arrows_layer_is_kept_apart_while_arrows_move` (rdg-render-svg).

## 503. Arrows stand still while the drawing is out of view (2026-12-25)

A page with several drawings moved the arrows of all of them, seen or not: a browser skips
drawing what is scrolled away, but still works out every moving stroke's style on each frame.

The script now watches the drawing with an `IntersectionObserver`. When no part of it is in
view the arrows are switched off as the control's `off` does it: no animations, no streak
strokes, no layer kept apart (section 502). When any part is back the mode the reader chose runs
again, from its start, and streaks fade in over 300 ms as when they are switched on. The
control shows the chosen mode all along and is not redrawn; a mode chosen, the switch turned or
reduced motion set in between counts when the drawing is back; what is pinned stays pinned.

It works for a drawing inlined in a page, in an `<object>` and opened by itself, with the step
control and with highlight and flow alone. A browser without `IntersectionObserver` moves the
arrows all the time, as before. An SVG with `flow` alone has no script and is not watched.

**Measured** in a headless Chromium with the drawing scrolled away, main thread work in ms a
second, median of five runs, before and after:

| | arrows moving, before | arrows moving, now | arrows off |
|---|---|---|---|
| core banking, dashes | 8.5 | 1.6 | 1.4 |
| core banking, streaks | 107 | 1.7 | 1.4 |
| checkout sequence, dashes | 9.7 | 1.4 | 1.3 |
| checkout sequence, streaks | 53 | 1.7 | 1.3 |
| core banking, highlight and flow alone | 7.8 | 1.5 | - |

The drawing was inlined in the page; in an `<object>` the numbers now are 1.5 to 2.1. The
streaks' "before" runs spread widely on a busy machine (20 to 148 for the checkout sequence).

It adds 155 bytes to a file whose script moves arrows; no other file changes.

Test: `interactive_arrows_stand_still_out_of_view` (rdg-render-svg).

## 504. The search router does the same search in less time (2026-12-25)

A profile of the release build on the slowest bundled drawing (`ride_hailing_platform`, 6.2 s)
put all of the time under `review::compute_reviewed_layout`, on one thread: `Router::step_cost`
37 %, `Router::search` 28 %, hashing 15 % (the occupancy counters were hash maps keyed by a
dense grid id, read several times per move), `simplify_routes` 6 %. Twenty-six of the 100
bundled drawings took over 100 ms and the ten slowest 0.8 to 6.2 s.

Six changes, none of which alters a route, a cost or a tie-break:

- The counters of what routed edges occupy (`Occupancy`: passes, moves and bends per grid
  point) are dense arrays indexed by the grid id.
- Every tuning weight is read once per routing (`W_EXCURSION` was looked up in the
  environment inside `step_cost`).
- One visit table serves all searches of a routing; each search resets only the states the
  last one reached, where every search allocated three tables of `nx * ny * 4`.
- A move is priced in full only if its length and bend alone could still improve the state it
  leads to. The other terms are never negative, so a move dropped there could not have won.
- When a route is simplified, a leg is sampled only against the boxes its own extent meets.
- The open list compares its keys (cost, depth, state) in one step, in the same total order,
  so states leave it in the same order.

The pruning and the key comparison rely on no weight being negative, which holds for every
shipped weight; an `RDG_TUNE_W_*` override must not be negative.

Measured: every bundled drawing renders byte for byte as before (200 SVG and draw.io files and
the 100 interactive SVGs, compared with renders of the previous release).
All 100 to SVG, one after another, best of three runs each on a machine other work shared:
27.4 s before, 12.9 s after. The ten slowest:

| drawing | before (ms) | after (ms) |
|---|---|---|
| ride_hailing_platform | 6252 | 2557 |
| fintech_core_banking | 3393 | 1858 |
| video_conferencing_platform | 2551 | 1046 |
| marketplace_platform | 2474 | 1047 |
| multiplayer_game_backend | 1708 | 768 |
| healthcare_records_platform | 1476 | 650 |
| iot_fleet_platform | 1394 | 630 |
| adtech_realtime_bidding | 957 | 496 |
| lakehouse_pipeline | 925 | 440 |
| observability_platform | 666 | 311 |

Peak memory is as before (17.3 MB at most before, 17.5 MB after). What is left is the search
itself (`Router::search` half of the time, `step_cost` a sixth) and that the dozen candidate
routings of a drawing run one after another on one thread.

Tests: `no_router_weight_is_negative` (rdg-render-core) pins what the pruning and the key
comparison rely on. That no route changed is not a unit test: it is the byte comparison of all
300 renders, and the crate's other tests pass unchanged.

## 505. A streak's tail is three layers, not four (2026-12-25)

A streak is a group of see-through strokes laid over each other (section 500), and each stroke
is animated. What a browser does per frame grows with the number of animated strokes, so a
streak now has three where it had four.

The three are 64, 43 and 21 px long at strengths .30, .60 and .75, which add up to .30 at the
tail's tip, .72 in the middle and .93 at the head. The four gave .30, .62, .82 and .93. So the
tail is as long and the head as strong, but it fades in three steps of about 21 px and not in
four of 16 px. Everything else is as in section 500: speed, colour, meeting at junctions, and
how streaks behave when lit, stepped through, raised, out of view and under reduced motion.

**Measured** in a headless Chromium at 60 Hz, core banking with steps (36 arrows), drawing
1,300 px wide, mean of three runs of 4 s; task and style are main thread work in ms a second,
CPU is % of one core. The rows with fewer layers are the four-layer file with layers hidden,
so they show what the number of layers costs, not these lengths and strengths:

| layers per streak | animations | task | style | page process CPU | graphics process CPU |
|---|---|---|---|---|---|
| 4 (before) | 144 | 62.4 | 20.3 | 9.3 | 7.7 |
| 3 (now) | 108 | 49.5 | 15.6 | 7.7 | 6.6 |
| 2 | 72 | 39.3 | 11.0 | 6.5 | 6.1 |
| 1 | 36 | 25.6 | 6.0 | 4.5 | 4.8 |
| the script before section 500, 30 updates a second | 0 | 46.2 | 11.8 | 7.4 | 6.6 |

Three layers take 21 % off the main thread's work, close to what the script took for half as
many updates. The build with these three, measured against the one before it in one run of
four passes (two other builds were compiling, so the totals swing; style work is the steady
figure): core banking style 20.1 to 15.1 ms a second and task 58.6 to 49.8, the checkout
sequence (27 arrows) style 14.2 to 11.8. In stills of the four layers and these three side
by side no difference shows at the size a drawing is read at; magnified four times the tail
shows three tones where it showed four.

**Considered and not taken.**
- *Two layers* would save more (39.3 ms a second), but magnified the streak shows as two tones.
  Decided by the user on 2026-12-25: the tail stays at three layers.
- *Plain numbers in the keyframes* in place of `var(--t)` measured the same, 37.4 ms a second
  against 36.0 with the variable, within noise (four layers, in a run of its own).
- *`steps()` timing at 30 updates a second* cut 28 % (62.4 to 44.7 ms a second, four layers),
  but that is the update rate arrows had before section 500.
- *The still layers under a `foreignObject`.* Part of the cost does not depend on the streaks:
  the browser's paint pass walks the whole drawing on every frame, 9.7 of 24.9 ms a second with
  four dashed arrows marching. Moving the still layers under a `foreignObject` at run time gave
  them a paint layer of their own and cut that to 4.4, but it changes the document's structure
  under the highlight script and is untested outside Chromium.

Only the table in the script (`chain`) changes, so only interactive files with steps differ;
with every effect off all outputs are byte-identical.

Test: `interactive_a_streak_is_three_layers_that_stack_to_a_strong_head` (rdg-render-svg).

## 506. Colour logos carry their path data at two decimals (2026-12-25)

Since section 501 the icon drawings are the largest part of an SVG: 36 % of the bytes of the
100 bundled drawings and over half of the gzipped ones. Nearly all of that is the 134
full-colour logos, whose path data the devicon files write to three decimals: 1/128,000 of
the logo's width, on a logo drawn 28 to 40 px wide.

The build script of `rdg-icons` now embeds a copy of each file with its path data at two
decimals. The files in `assets/color` stay as they came, and adding a logo is still adding
the file. SVG and draw.io both get the copy.

**How.** Every position is rounded as an absolute position, and each command is written
absolute or relative, whichever is shorter. The relative form starts from the rounded current
point, so rounding never adds up along a path: no number is more than half a hundredth of a
unit (1/25,600 of the width) from where it was. Commands keep their kind and number. A letter
or space that is not needed is left out, except the spaces round an arc's flags, which some
readers need. Path data that does not parse would stay as it is; no logo has any.

**The picture.** No position moves by more than 0.005 of a unit, about 0.0015 px on a logo
drawn 40 px wide, so what can change is how a rasteriser rounds the cover of a pixel on an
edge. Three measures, each of the drawings before against after, light theme:
- *rsvg-convert at twice the size*, all 100 plain drawings: 32 have pixels more than 5 of 255
  levels apart, 479 pixels in all (of about a thousand million), at most 49 in one drawing,
  none more than 15 levels apart, every one on an edge inside a logo and 332 of them in
  python's. The interactive files give the same numbers. The old logos moved whole by 0.004
  of a unit, their path data untouched, differ by as much (11 to 72 pixels a drawing, up to
  13 levels, on three drawings).
- *Chromium, software rasteriser*, four logo-heavy drawings 1,300 px wide: 0, 3, 6 and 11
  pixels more than 5 levels apart, every one inside an icon's box, the largest 41 levels on
  one pixel.
- *Chromium, GPU rasteriser* (what a screen shows), eight drawings: 0 to 74 pixels more than
  5 levels apart per drawing, up to 64 levels, and most of them not in a logo at all (109 of
  143 on the four drawings counted): runs of 9 to 13 pixels along the straight edges of node
  tiles that carry a logo, drawn by a `<rect>` that did not change. A quarter of full cover is
  one sample of four, which fits a rasteriser that antialiases a pass with four samples a
  pixel or analytically depending on the paths in it; that reading is not proven, but the same
  file rendered twice gives no difference and the software rasteriser shows none of these
  runs, so it is the GPU path's choice and not the logos' shapes. An edge row a quarter step
  lighter or darker does not show at reading size (magnified crop kept with the measurements).

**Measured** over the 100 bundled drawings, bytes:

| | before | now | |
|---|---|---|---|
| plain SVG | 2,478,617 | 2,402,593 | -3.1 % |
| plain SVG, gzip -9 | 648,597 | 601,752 | -7.2 % |
| interactive SVG | 4,068,644 | 3,992,620 | -1.9 % |
| interactive SVG, gzip -9 | 1,085,922 | 1,038,276 | -4.4 % |
| .drawio | 5,671,816 | 5,506,788 | -2.9 % |
| .drawio, gzip -9 | 896,795 | 825,679 | -7.9 % |
| the 134 logos | 406,295 | 356,552 | -12.2 % |
| the `rdg` binary | 5,679,248 | 5,629,712 | -0.9 % |

The 37 drawings with a colour logo change, in their symbols and the symbols' ids only (an id
is a hash of the drawing); the other 63 are byte-identical in all three outputs. The build
script takes 0.08 s.

**Left alone.**
- One decimal would save 26 % of the logos' bytes (37 % gzipped), but it moves edges by up to
  0.05 of a unit, ten times as far: in a prototype 112 of the 134 logos then showed differing
  pixels when drawn 512 px wide, against 53 at two decimals.
- Keeping coordinates that sit on an eighth of a unit at three decimals (in case logo edges
  drawn on a grid caused the differences) cost 0.2 % and changed no pixel count: not the cause.
- The single-colour glyphs are drawn in 24 units, not 128, where a hundredth is five times as
  much, and they are only 27 KB of the bundled output.
- Icons a user registers are embedded as given: their viewBox may be one unit wide.
- Attributes other than `d` (transforms, gradients, circles) are not touched.

Tests: `a_chain_of_small_relative_steps_does_not_drift`,
`path_data_is_read_and_written_compactly`, `only_path_data_that_parses_changes`,
`every_embedded_logo_is_its_file_with_path_data_at_two_decimals` (rdg-icons).

## 507. The review tries its drawings side by side, and each takes half the work (2026-12-25)

Every bundled drawing renders byte for byte as before each of the eight changes below: 200 SVG
and draw.io files and the 100 interactive SVGs, three times on threads and once with
`RDG_THREADS=1`. "Serial CPU" is user plus system time of the ten slowest bundled drawings with
`RDG_THREADS=1`, best of three, all from one run on a machine other work shared; the total was
11.20 s before. The count of instructions, which that load does not disturb, fell from 136.7 to
81.1 thousand million.

**The candidates run at the same time**. The review lays out and routes several
whole drawings (tight and wide titles, each layout bet, the grids two px either way) and keeps
the one that judges best. They share nothing, so they now run on scoped threads of the standard
library, at most as many as the machine has cores, nested tries included. The results are put
back in listed order before they are judged, so the choice, ties included, is the serial one.
`RDG_THREADS=<n>` sets the number, 1 is serial, and any `RDG_DEBUG_*` topic makes it serial so
the trace keeps its order. The ten slowest: 13.53 s of waiting before, 3.95 s after; peak
memory 22 MB before, 47 MB after. Two tests hold the order and the thread limit, a third
compares a review on eight threads with a serial one.

**The open list is a heap only where it is read**. Most states a search opens cost
more than the route it ends with, so only the lowest band of cost (8 px wide) is a heap and the
bands above are plain lists until their turn. A later band holds only larger costs, and no two
entries are equal (a state is opened again only at a lower cost), so the order of the pops is
one heap's exactly; a test compares the two. Serial CPU 11.29 to 10.00 s.

**Crowding and near bends are counted as routes are laid**. Pricing a move looked
round it for arrows within a lane and bends close by, and mostly found none. The counts are now
kept when a route is added or taken away, as whole numbers; where there is something, the same
terms are added in the same order. Serial CPU 10.00 to 9.20 s.

**The fallback planner runs only when needed**. The face-first heuristic planned
every edge of every candidate, and the search's routes then replaced those plans. It now runs
only when an edge between two placed nodes has no searched route, or `RDG_LEGACY_ROUTER` asks
for it. Serial CPU 9.20 to 8.10 s.

**What a grid point holds lies together**. A move read a dozen arrays at the same two
or three places; the grid's facts and the routes' counts are one record per point each. The
values are the same. Serial CPU 8.10 to 7.61 s.

**A label seat that has lost is not priced to the end**. No term of a seat's cost is
negative, so once the sum reaches the best seat's cost the rest cannot change the choice. A
segment wholly to one side of the box has no length in it, which its ends alone tell. Serial
CPU 7.61 to 6.80 s.

**The grid's rows look only at nearby boxes**. Every point was tested against every
node, group and title. Each row first keeps the boxes its height comes near, a pixel more than
the tests reach, and its points run the same tests on those. Serial CPU 6.80 to 6.07 s.

**A target's pins are looked for only where a search can end**. The estimated
distance left is zero exactly at a pin, so only a state whose estimate equals its cost is
compared with the pins. Serial CPU 6.07 to 5.83 s.

Stopping a seat's sum and the search's own pruning rely on no weight being negative, which holds
for every shipped weight; an `RDG_TUNE_W_*` override must not be negative.

All 100 bundled drawings to SVG, one after another, best of three rounds (load 25 to 35): 17.0 s
before, 9.7 s with `RDG_THREADS=1`, 4.5 s on threads. The ten slowest, waiting time, the two
columns of one run:

| drawing | before (ms) | after (ms) |
|---|---|---|
| ride_hailing_platform | 4030 | 740 |
| fintech_core_banking | 2300 | 270 |
| video_conferencing_platform | 1550 | 220 |
| marketplace_platform | 1500 | 210 |
| multiplayer_game_backend | 1060 | 140 |
| healthcare_records_platform | 790 | 190 |
| iot_fleet_platform | 750 | 120 |
| adtech_realtime_bidding | 640 | 160 |
| lakehouse_pipeline | 550 | 100 |
| observability_platform | 360 | 80 |

Peak memory over the ten: 22 MB before; 28 MB serial and 70 MB on threads after.

A second run of the same measure on the merged branch, made apart from the first (best of
three, load 31 falling to 15): all 100 drawings 14.9 s before, 9.6 s with `RDG_THREADS=1`,
4.2 s on threads; CPU time 13.1, 7.9 and 9.1 s, so threads cost about a seventh more work than
the serial run for less than half its waiting. ride_hailing_platform 4.19 s to 0.64 s.

**Left alone.** A band 2 or 32 px wide for the open list (no better than 8), replacing the
heap's top in place of a pop and a push (1 %), a mask of open directions per grid point
(0.8 %), and the titles judge reusing the settled drawing's finish (0.9 % of the profile).
Of the review's candidates, "stacked siblings" won none of the 6 runs that tried it over the
bundled drawings, and the grid 2 px up won 8 of 104 settlings against 38 for 2 px down.
Both stay: 4 bundled drawings ship on the upper grid, and that no bundled drawing is better
with its siblings stacked does not say that none is. Dropping a candidate changes drawings,
which is not this section's business.
