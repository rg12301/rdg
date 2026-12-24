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
ends so the author can reorder. ⚠ (only a generic "cycles were broken" line).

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
of arrows is ignored, and `--check` says which pair. Before, the levelling chased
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
(`trunk::fillet`) so the merge room and the path builder agree. The trunk overlay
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
the whole line gives them (`path::fillet_radii`), so a cut beside a corner does not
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
`test_the_titles_bet_judges_the_finished_drawings` (rdg-cli; youtube is the fixture
whose choice depends on the basis alone).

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
