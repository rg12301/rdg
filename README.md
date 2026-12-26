# rdg — Render Diagram

> **Deterministic diagram compiler for LLM-generated semantic graphs.**  
> You describe *what* to draw in token-efficient YAML. `rdg` figures out *where* to draw it.

[![Rust](https://img.shields.io/badge/rust-1.85%2B-orange?logo=rust)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

---

## Why rdg?

Large Language Models are excellent at semantic reasoning but fail at 2D spatial layout. When forced to write raw draw.io XML or SVG, they produce:

- Overlapping nodes and crossing edges  
- Hallucinated pixel coordinates  
- Invalid XML that silently breaks draw.io  
- Massive token waste on geometry boilerplate  

**rdg decouples the two concerns:**

| You (the LLM) | rdg |
|---|---|
| Decide which nodes exist | Compute pixel-perfect x/y coordinates |
| Decide how they connect | Apply Sugiyama hierarchical layout |
| Choose semantic types | Map types to draw.io styles |
| Emit compact YAML | Serialise strict mxfile XML or SVG |

### What's new

- **Unreleased — the CLI for agents**:
  - *Help that covers every kind*: `rdg --help` is a map of 8 KB (it was 14 KB): the
    workflow, all 6 diagram kinds and 22 chart kinds, one small diagram, the canonical keys,
    node types and edge styles, and which page has what. `rdg --guide` lists 39 pages, one
    per kind and per feature, each with a minimal example that passes `--check` and renders
    clean; `rdg --guide gant` answers "did you mean `gantt`?".
  - *An example of any kind*: `rdg --example gantt` (or `sequence`, `donut`, `layout`,
    `interactive`, ...) prints that page's YAML to start from; `rdg --example` alone is
    still the long template.
  - *Errors that say what to write*: a key in the wrong place says where it belongs
    ("`rank` is a key of a node or of a group, not of the top level"), an unquoted comma
    inside `{…}` is named as such, a misspelt `diagram_type` gets the nearest kind, and an
    unknown key lists that part's own keys. New warnings: an unknown `direction`, an empty
    document, a category written as a node `type`, a preset name written as `edge_style`.
    `auth` is no longer reported as an unknown edge style. A document that does not scan
    (a `"\$"` escape, which YAML does not have) is told the YAML error first; for a chart
    the answer used to be `unknown field` with a diagram's key list.
  - *The JSON report names the kind*: `"diagram_type"` says what rdg read the YAML as
    (`flowchart`, `erd`, `gantt`, ...), so a diagram read as the wrong kind shows before
    it is drawn. `rdg --guide output` documents every key of the report.
  - *One spelling for the way a chart runs*: bar charts, timelines and git graphs take
    `direction: tb | lr`, as diagrams do. `orientation:` and the words `vertical` and
    `horizontal` still read and draw the same chart; `--check` answers them with the one
    spelling ("write `direction: lr`").
  - *Warnings that name the thing*: the cycle warning names each arrow it drew against the
    flow, with its ends and label ("`flaky` → `test` ("retry") points against the flow"),
    and is no longer given for a node's arrow to itself. An inline mark that is not drawn
    (`**bold**` in a diagram title, an edge label, any chart text) is reported with where
    marks do work: a node's `title`, `subtitle`, `description` and `label`. The kanban
    warning for more tags than colours names the tags drawn grey. A misspelt `diagram_type`
    is answered with the kind's own name (`flowchat`: "did you mean `flowchart`?").
  - *`same_rank` holds across an arrow that pushes nothing down*: a list whose members are
    joined only by a `constraint: false` arrow is levelled in every layout; the plain
    layered layout dropped it, and `--check` warned. No bundled drawing has the case.
  - Tests keep it so: every `diagram_type` and every schema key must be on a page, and
    every example must validate and render. No bundled drawing changes.
- **v1.10.0 — fixes**:
  - *A sequence's header rule clears its legend*: in a sequence diagram with a title and no
    description, the legend's swatches touched the thin line under the header. The header
    now makes room for the legend, as it does for a description, and the diagram starts a
    little lower. It shows in eight bundled sequences, `checkout_sequence` among them, in
    every theme, in SVG and draw.io; docs section 400.
  - *In black and white, a sankey's labels stand clear of the hatched ribbons*: labels of
    the end columns sit outside their bars and middle ones inside a plain ribbon, in place
    of grey plates over the flow; a label with no such place keeps a plate one line tall.
    It shows in `mono-light` and `mono-dark`, where these charts get wider; docs section 401.
  - *A cylinder's lid is a whole ellipse with no line across it*: a database's cylinder no
    longer shows a straight stroke through the middle of its lid, nor a lid that is half
    darker than the other half. Seen in the light and dark themes, for example in
    `docs/hld.yaml`; docs section 402.
  - *"Today" stands on its line*: in a Gantt chart with `today:`, the word now sits
    directly on top of its dashed line, under the dates, instead of floating above the
    month names. It holds for any day of the plan, and the line never crosses a date.
    See `gantt_product_launch`; docs section 403.
  - *Class and table rows stay inside their box in every theme*: rows and `code` in labels
    are measured in the code font they are drawn in, not in the theme's own family. In
    `classic`, 17 method rows of the bundled class diagrams ran past the right border and
    none does now; the monospace themes are unchanged; docs section 404.
  - *In every theme a label's plate is the canvas colour*: in the `classic` theme, arrow
    labels, sequence messages and guards no longer sit in white boxes on the open canvas; the
    plate now reads as a gap in the line, as in the other themes. SVG and draw.io; docs
    section 405.
  - *No lifeline runs through a divider's label*: in a sequence diagram, the pill that names a
    divider ("later", "postmortem") is drawn over the lifelines and activation bars, so no
    dashed line crosses its words. It shows in `incident_response_sequence` and
    `oauth_device_flow`, in SVG and draw.io; docs section 407.
  - *The participants of a sequence stand in one row of equal boxes*: every participant's
    box, at the head, at the foot or created on the way, is as tall as the tallest one,
    with its name centred. The lifelines all start from one line, and an actor's figure
    stands on it too. It shows in every sequence diagram; docs section 408.
  - *A card's rows and its stereotype stand centred between their rules*: the rows of a
    table or class box have the same air above the first and under the last, in each
    compartment, and `«interface»` sits close over its name with the pair centred in the
    header. It shows in every ERD and class diagram; no box changes size; docs section 409.
  - *A gridline breaks for a label*: a value over a bar, a point's name or a milestone's date
    is no longer struck through by the grid. The line stops either side of the words, and
    bars, dots and bands stay as they were. It shows in bar, histogram, scatter, bubble,
    waterfall and Gantt charts, in SVG and draw.io; docs section 410.
  - *An arrow meets the picture, never the gap over its name*: an arrow into a logo or a
    tile from the side could stop under the picture, just above the name, pointing at
    nothing. It now ends on the picture itself. It shows most at `video_blobs` in
    `youtube_architecture`, and at `ledger` and Mimir in the mono themes of
    `marketplace_platform` and `observability_platform`; docs section 411.
  - *The titles bet counts the labels with no seat on their own line*: when rdg chooses
    between a layout with tight group titles and one with wide titles, it now also counts
    the labels each drawing has to set beside their arrows or on a leader. It shows in
    `youtube_architecture`, which keeps the wider layout where "PUT segments" and "PUT
    thumbnail" sit on their own lines; docs section 412.
  - *Text in a proportional font is measured by its letters*: in the `classic` theme a label's
    plate now fits its word, a logo stands the same distance from every title, and legend gaps
    are even, in diagrams and charts alike. Custom themes with a proportional `font.family` get
    the same. The monospace themes do not change; docs section 413.
  - *An arrow meets the tile that is drawn, corners included*: arrows used to stop 3 px
    short of a tile's side, and up to 6 px short beside a rounded corner. They now run on to
    the edge, the curve or the badge's ring, in SVG and draw.io. A head at the very edge
    of a corner stops level with the face, and an end at a crowded corner moves in as far as
    it can. It shows in every diagram with tiles, for example `marketplace_platform`; docs
    section 414.
  - *A label never cuts a line it does not name*: on a short arrow crossed by another line,
    the label moves towards an end of its own arrow instead of covering the crossing line, and
    a bus's label leaves the shared stretch when another line runs through it. Shows in
    `hospital_schema` ("covers") and `multiplayer_game_backend` ("reserve"); docs section 415.
  - *A node keeps the group gap from a group nested beside it*: closing up empty space no
    longer pulls a group's border against a node that stands outside it in the same parent
    group. In `multi_region_aws`, "latency routing" stood on the top border of `us-east-1`
    and now has 65 px of clear air under it, in every theme; docs section 416.
  - *What is drawn on your own fill reads on it*: a group or node `fill:` keeps the colour you
    wrote in every theme. A label on it has no box of the canvas colour, lines over it keep
    their hue but darken or lighten until they are clear, and card text and start, end and
    fork marks no longer vanish. `custom_style` in `dark` shows it; docs section 417.
  - *An arrow meets a marker on its own shape*: in a state diagram, the arrow out of the
    start dot or out of the bottom of an unnamed choice diamond starts on the shape. It
    began 6 to 8 px away before. The same holds for end, junction, history and terminate
    marks, in SVG and draw.io (`document_approval_states`); docs section 418.
  - *An arrow meets the ink of a logo, not its square*: arrows into a logo with no plate
    behind it, such as MongoDB's narrow leaf or the Postgres elephant's trunk, now touch the
    drawing. They used to stop at an invisible 48 px square, up to 24 px away. It holds for
    custom icons too, in SVG and draw.io, in the light and mono-light themes; docs section
    419.
  - *A one-colour icon in a card has no plate*: in the dark theme a person or a database shape
    beside a card's title takes the title's ink, where it was grey or blue on a pale square. A
    brand logo stands on a light disc only when one of its colours would fail on the card.
    Shows in `social_graph_dense` and the sequence diagrams; docs section 420.
  - *An arrow keeps off a group's title as it is drawn*: no arrow runs through a group's
    title or closer than 6 px to its letters, in every theme. A title with its own `font:`
    or `font_size:` is measured in them. It shows in `custom_style`, `multi_region_aws`,
    `ml_training_pipeline` and `observability_platform`; docs section 421.
  - *A sankey's label has one colour behind it*: a name no longer lies across the edge
    between two ribbons. It stands inside its node's thickest ribbon that holds it, or
    outside the flow when none does, so the chart may be wider. See
    `sankey_cloud_cost_allocation` and `sankey_signup_funnel`; docs section 422.
  - *A label's plate is the colour of the groups behind it*: an arrow label inside a tinted
    group no longer sits in a pale box (`light`, `classic`) or a black one (`dark`). The plate
    takes the tint of every group around it, and the text still reads at 4.5:1 there. Arrow
    labels, sequence messages and guards, SVG and draw.io; docs section 423.
  - *Two nodes nearly in one column meet part way*: when a straight arrow joins two nodes
    whose middles are a few pixels apart and neither has room to move the whole way, both
    now move a little and share one middle. It shows in the ride-hailing platform, where
    the WAF, API Gateway and Identity stand in one column; docs section 424.
  - *No line runs inside a hollow arrowhead*: the arrow's line now stops at the back of a
    hollow triangle, a hollow diamond or the "zero" circle of a crow's foot, so an
    aggregation no longer looks like a composition. It shows in the class diagrams, the
    learning platform schema and every dashed error arrow, in all themes; docs section 425.
  - *A note's text keeps clear of its folded corner*: the text of a sequence note used to
    run right up to the fold, with 8 px of padding on the left and none on the right. A
    note is now wider by the fold, so the text has the same padding on both sides, in SVG
    and draw.io alike; docs section 426.
  - *A tall state has the corners of a short one*: every state in a diagram now has the same
    20 px corners, where a taller box used to get rounder ones and turn into a lozenge. It
    shows in the TCP, order and document approval state diagrams, and on any node with
    `shape: rounded`, in SVG and draw.io alike; docs section 427.
  - *A legend's entries are evenly set*: swatches started a little to the right of the
    "Legend" heading and stood further from their words than the line samples did. Every
    mark now starts on the heading's line, every word is 8 px from its mark, and an outlined
    swatch is as wide as a filled one, in the SVG and in draw.io; docs section 428.
  - *Two arrows on a badged face both clear the badge*: the lower of two arrows on a tile's
    right side often ended on the language badge, as if it belonged to the logo. The upper
    arrow now makes room, and both meet the tile's clean side. It shows in ad tech, healthcare,
    ride hailing and seven more, with no new crossing or bend. A side with three arrows still
    has one at the badge; docs section 429.
  - *An arrow has one corner radius, and no hop sits on a bend*: every corner of an arrow
    turns alike, with the largest radius its shortest leg allows, up to 14 px, where a small
    jog used to have tight corners under a round one. A hop is always full size, and a
    crossing right beside a bend is drawn plain. draw.io files carry the same radius; docs
    section 430.
  - *A description fills its header*: a description too long for one line runs to the right
    margin, or to the legend beside it, where it used to wrap at the title's width. If a
    legend would leave it under 40 characters, the legend goes below. Charts follow the same
    rule. Seen in `interactive_event_flow`; docs section 432.
  - *A language is shown under its proper name*: a node with `language: scala` or `elixir`
    now reads "[Scala]" or "[Elixir]", like "[Go]" and "[TypeScript]" beside it, whatever
    case the key is typed in. Languages without a logo get their name too, and an unknown
    one is shown as typed; it shows in `multiplayer_game_backend`; docs section 433.
  - *A key's name and a box's outline read in every theme*: in tables and class boxes the
    outline is at least 3:1 on the canvas and on the box, and a `[PK]` name at least 4.5:1,
    each in the nearest step of the theme's own colour. Most visible in `classic`, where
    both were faint; `light` and `dark` class outlines are a little stronger; docs section 434.
  - *A logo on a solid square has round corners*: DynamoDB's logo was a hard blue block
    among rounded tiles (`youtube_architecture`, `multiplayer_game_backend`). A logo node
    whose artwork fills its square now has a tile's corners, in the SVG and in draw.io, and
    an arrow near a corner meets the curve; docs section 435.
  - *An author's icon keeps its drawing in one ink*: in `mono-light` and `mono-dark` a custom
    icon's colours become tones by lightness (darkest in the ink, white in the paper), so a
    white triangle on an amber disc no longer turns into a plain disc. The `argocd`, `grpc`
    and `memcached` logos now also show in mono draw.io files; docs section 436.
  - *A label on its line shows straight line on both sides*: a label no longer starts where
    its arrow's corner ends. It keeps 12 px of straight line on each side, in the middle of
    its leg or on another leg nearby, and a dashed line leaves no dot beside it. It shows in
    most large diagrams, such as "ETA" and "request driver" in `ride_hailing_platform`; docs
    section 437.
  - *Titles in one row stand on one line*: a node drawn as a tile and one drawn as a brand
    logo, side by side in a top-to-bottom row, now have their marks centred on one line and
    their titles level, however many lines hang below (they were 7 px apart in
    `marketplace_platform`, up to 20 in `fan_arrows`); docs section 438.
  - *A heatmap's colour scale is one bar, flush with its title*: the scale is drawn as one
    shape with one gradient, so no thin lines cross it at 150 % zoom, and it starts at the
    title's left edge where its tick labels leave room (it stood 4 px in on some); docs
    section 439.
  - *A gantt arrow starts on the bar, not in the air at its corner*: the arrow from a task
    to the milestone at its end used to begin beside the bar's rounded corner, touching
    nothing. It now leaves from the flat of the bar's bottom edge and goes right into the
    diamond's left corner, and no arrow is shorter than 13 px. It shows in all three gantt
    examples; docs section 440.
  - *A treemap label stands as far from the top of its tile as from the side*: the capitals
    are 5 px under the top edge and the text starts 5 px from the side, where it was 7.9 and
    4; turned labels follow the same rule. Five tiles in the two examples gain their value
    and no label loses anything; docs section 441.
  - *What almost lines up in one tier lines up*: groups side by side whose top or bottom
    borders missed each other by a few px now share one line, and so do their rows of
    tiles where the arrows and labels leave room. Shows in `adtech_realtime_bidding`,
    `multiplayer_game_backend` and most large diagrams; docs section 442.
  - *Two arrows never run side by side as one smudged line*: arrows that ran 4 or 5 px apart
    now keep a lane between them, or a tile's port pitch where room is short; or they trade
    the lines they turn on and simply cross. Shows in `netflix_architecture`,
    `social_graph_dense` and `kubernetes_cluster` (mono); docs section 443.
  - *A thin chart line that carries meaning reads in every theme*: a pie's leader lines, the
    rings of a bubble chart's size legend and the dashed outline of a cell with no data now
    stand at least 3:1 off what is behind them (they were 1.9 to 2.5:1 in every theme but
    dark), and so do the leaders of a scatter, a quadrant and a venn. Axis lines, ticks and
    gridlines stay as quiet as they were; docs section 444.
  - *A chart over time runs from its first point to its last*: a line or area chart whose
    data starts just after a month begins no longer has an empty strip on its left. The
    month is still named at the plot's left edge, without a tick mark. Shows in
    `interactive_area_signups` and `line_api_latency`; docs section 445.
  - *A label inside a pie slice stands in the middle of its width*: "Other 17%" had 5 px
    on its right and 28 px on its left; it now has 16 and 18. An inside label is centred
    in the room its slice has at that height, and a label that fits there no longer needs
    a leader ("Capacity 12%" in the classic theme); docs section 446.
  - *A group's members stand centred between its sides*: empty room that nothing uses on
    one side of a group is taken away, and a nested group alone in its row stands in the
    middle, so mirrored halves match. Room an arrow, a label or the title needs stays. It
    shows in `docs/lld`, `deep_nesting` and most large drawings; docs section 448.
  - *A radar's ring values share one pad, in the colour behind it*: the numbers on a
    radar's rings no longer sit in bright boxes cut into the tinted shapes. Every pad in a
    chart has the same padding and corners, takes the colour of the fills under it, and its
    number reads at 4.5:1 or better, in the SVG and in draw.io; docs section 449.
  - *A timeline's tick labels stand on their ticks*: a year or time label is always
    centred on its tick, and an event whose stem would cross it goes above the axis
    instead. Ticks are long enough to show past an event's dot. It shows on "2026" in
    `timeline_rdg_history`; docs section 450.
  - *The step control is evenly spaced and keeps the drawing's margin*: its icons and the count
    stand the same distance apart by what is drawn (they were 4 to 12 px), the pill has equal
    padding at both ends, and it sits on the margin the drawing keeps from the canvas edge
    where there is room, not 8 px from it; press areas are as large as before; docs section 451.
  - *A value panel leaves clear what its mark is read against*: in an interactive heatmap the
    panel stands off the lit cell's row and column (it covered two cells of them), and in the
    other charts with panels it also avoids the nearest marks on each side; docs section 452.
  - *Focus rings follow the node, and a lit node's groups stay strong*: tabbing to a node of an
    interactive diagram rings it in its own shape, not a rectangle, and a click followed by
    Esc leaves no ring; the groups round anything lit, outer ones too, keep their title and
    border at full strength, also during step playback; docs section 453.
  - *A git graph's labels all start at one place from their dots*: a commit's label no
    longer slides left over its dot. The branch name and tags stand over the message, and
    the steps between commits make the room, so the release flow is slightly narrower
    (1365 to 1327 px) and one text line taller per lane; docs section 447.
  - *Two git graph lines that share a run stand side by side*: branches that start at one
    commit, and merges that leave one commit, no longer cover each other. Each line is in
    sight from its dot to its turn, in both orientations and in draw.io. It shows in the
    release flow at main's first commit and after the hotfix; docs section 454.
  - *A git graph's lines end the same way at every mark*: a highlight's square and a merge's
    ring now have the same 2 px gap to their lines as an ordinary commit's dot, at the
    corners too. It shows in both git graph examples, in every theme and in draw.io; docs
    section 455.
  - *A group's sides are even to what shows of its members*: a tile or a logo with a short
    caption stands in a wider box that no reader sees, and the group's border kept its
    distance from that box. The border now moves in until the drawn tiles and captions stand
    as far from the left side as from the right, where nothing needs the room. It shows in
    `observability_platform`, `ml_training_pipeline` and `data_mesh_domains`; docs section 456.
  - *A value panel covers nothing where there is room*: the panel of an interactive chart now
    looks along each side of its mark for the nearest place that hides no other mark and no
    label. With no room near, it stands over its own mark's label, which it repeats, or hides
    the least it can; docs section 457.
- **v1.10.0 — speed and size**:
  - *Faster rendering*: the search router does the same search in less time, so every
    drawing comes out byte for byte as before in less than half the time (all 100 bundled
    drawings: 27.4 s to 12.9 s; the slowest, 6.3 s to 2.6 s); docs section 504.
  - *Smoother arrows*: in an interactive SVG the marching dashes and the streaks are CSS
    animations now and move on every frame of the screen, where a script moved them 30 times
    a second; dashed arrows on one line keep their dashes together after a highlight, and a
    streak's tail fades in a few steps, not eight; docs section 500.
  - *Smaller SVGs*: each icon's drawing is written once per file and referenced wherever
    it appears: about 21 % fewer bytes over the bundled drawings, up to 47 % on icon-heavy
    ones, with the picture unchanged pixel for pixel; docs section 501.
  - *Lighter moving arrows*: while arrows move, the browser keeps their layer apart and
    draws only it again, not the nodes and text it crosses, which takes a third to three
    quarters off the graphics process's work; docs section 502.
  - *Still when out of view*: arrows stop while no part of the drawing is on screen and
    move again when it is back, so a page of many drawings costs only what it shows; docs
    section 503.
  - *Lighter streaks*: a streak's tail is three layers, not four, which takes about a fifth
    off the browser's main thread work while streaks run (62.4 to 49.5 ms a second on the core
    banking example); docs section 505.
  - *Lighter logos*: full-colour logos are embedded with their path data at two decimals, not
    three: over the bundled drawings 7 % fewer gzipped bytes in a plain SVG and 8 % in a
    draw.io file; no edge moves by more than 0.005 of a logo's 128 units; docs section 506.
  - *Faster rendering, on every core*: the review's candidate drawings are laid out and routed
    at the same time, on as many threads as the machine has cores, and the search, the grid and
    label placement each do the same work in fewer steps. Every drawing is byte for byte the
    same; all 100 bundled drawings take 4.2 s where they took 14.9 s (9.6 s on one thread), the
    slowest 0.64 s where it took 4.2 s, for a peak of 70 MB of memory where it was 22.
    `RDG_THREADS=<n>` sets the number of threads (1 is serial); docs section 507.
- **v1.9.0 — features**:
  - *Interactive SVG*: `interactive: true` (or `--interactive`) makes the SVG answer
    "what talks to this?": hover, tab to or click a node or arrow and it, its arrows
    and its neighbours stay while the rest fades; a click or Enter pins it, Esc or a
    background click clears; hold a node (a long press, or Shift+Enter) to light its
    entire flow, everything that leads to it and everything it leads to; arrows get wide invisible hit areas, focused items are
    raised over anything covering them, and each node and arrow carries a tooltip
    (heading, technology, `metadata`) and an accessible name. A scoped style and
    script of about 6.5 KB, no fetches; on, the SVG draws the same picture at rest and
    the .drawio is unchanged; off, every output is byte for byte as before; docs
    section 300.
  - *A bus's shared trunk lights with every member*: in an interactive SVG, hovering any
    arrow of a fan (or its node) now lights the heavy shared stroke to the dot's far
    node too, so the arrow no longer seems to stop at the dot; hovering the shared stroke
    or the dot lights every member; docs section 300.
  - *Legend rows and group titles highlight their members*: hover, tab to or click a
    legend row and the nodes of that category, or the arrows of that style, stay lit
    (sequence diagrams too), and the rows that describe what is lit stay with it;
    hover a group's title (not its box) and the group acts as one node: its members,
    their arrows and the nodes they reach stay lit; docs section 301.
  - *Flow animation*: `interactive: {flow: true}` marches the dashes of every dashed
    arrow (async, error, …) from its source to its head, by CSS alone, so it plays in
    `<img>` and GitHub READMEs too, and stops under reduced motion; the .drawio gets
    `flowAnimation=1` on the same edges. Motion is opt-in: `interactive: true` leaves it
    off. While something is highlighted only the lit arrows move, dashes and streaks alike;
    docs section 302.
  - *Step playback*: on a numbered diagram, `interactive: true` (or `{steps: true}`) lets
    a reader play the arrows as a story: a small control the script draws in a free corner
    of the canvas (previous, play/pause, next, "2/7", an icon that sets the arrows moving,
    as marching dashes or as fading streaks, and a power icon that turns all interactivity off and
    leaves only itself; drag it anywhere) and ←/→, Home and End light one step at a time,
    its arrows and their ends at full strength and the steps before it at half; play moves
    every 1.6 s and stops at the last step; Esc or a background click goes back to the
    resting picture; a badge click jumps to its step. Steps read in badge order (`16a`
    after `16`), a set's members as one step. A diagram without steps gets nothing; docs
    section 303.
  - *Interactive sequence diagrams*: `interactive: true` now reaches sequence diagrams:
    hover, tab to or click a participant and its lifeline, bars, messages and the
    participants it talks to stay lit (with the notes over it); hover a message for it,
    its two ends and the notes that follow it; tooltips name participants and messages; the step control
    walks the messages in script order, one per step; with `flow`, replies and async
    messages march (in the .drawio too). A lit item now looks exactly as at rest (its
    raised copy no longer doubles a tinted fill), the step control opens at the top of
    a tall diagram, and a background click no longer outlines the whole SVG; docs
    section 304.
  - *Interactive charts*: `interactive: true` (or `--interactive`) reaches the chart kinds:
    hover, tab to or click a bar, line, slice, point or legend row and its whole series
    stays lit, values, leaders and legend row included, while the rest fades and the axes
    stay readable; kinds without series (kanban, funnel, …) light the one datum. Lines
    and dots get wide invisible hit areas; click pins, Esc clears. About 4.3 KB of style
    and script plus the wrappers; off, and in the .drawio, nothing changes; docs section
    305.
  - *Paths in a chart*: with `interactive: true`, pointing at a sankey bar or band, a tree
    or mind-map card, a commit or a gantt task lights all that leads to it and all it
    leads to, links and labels included; docs section 306.
  - *Rows and columns of a heatmap*: pointing at a cell lights its row, its column and
    their labels and outlines the cell; pointing at a label lights that row or column;
    docs section 307.
  - *Chart values where you point*: with `tooltips` (part of `interactive: true`) a panel by
    the pointer, the focused mark or a tap gives the value, then the name, in the theme's
    colours and at a readable size however small the chart is shown. On a line or area chart a
    vertical guide snaps to the nearest x anywhere in the plot and lists every series there,
    with a stack's total; the arrow keys, Home and End move it. Docs section 308.
- **v1.9.0 — fixes**:
  - *Two arrows that leave as one line say their label once*: two arrows of one node
    with the same text, drawn down one line before they part, write it once on the
    stretch they share instead of once beside it for each (lld's "pass: clean");
    arrows drawn apart keep a label each; docs section 83.
  - *A bent arrow drops a step a moved box no longer needs*: two bends that only
    shift a leg sideways, left by the router round a box that compaction then moved
    aside, are dropped when the straight continuation is clear and nothing gets worse
    (ride hailing's "TripUpdated", five bends to three); docs section 84.
  - *A label keeps the air the lineup holds labels to*: the label placer pays for a
    label nearer than a stub to another, the same gap the lineup's label guard
    measures, so labels no longer stack into one block (kubernetes' "scale signal")
    and youtube's "query" drops its step; docs section 85.
  - *An ER end states its minimum and maximum*: each crow's-foot end shows its
    minimum and maximum, the maximum at the table, the same in SVG and draw.io:
    `zero_to_many` is now `||` at the parent and `o<` at the child (it drew the
    reverse), every "exactly one" end is `||`, and the new `one_to_zero_or_one`
    (`1:0..1`) draws `o|` at the child; docs section 100.
  - *A draw.io file names every cell once*: an arrow's cell id reads as the author
    wrote it (`e_<from>_<to>`, not the pair cycle breaking reversed), and a second
    arrow between the same two nodes takes `_2`, so a two-way pair or two parallel
    arrows no longer share an id and draw.io no longer drops one of them or its step
    badge (tcp, loan approval, ad tech, incident triage, social graph); docs section 101.
  - *A class card files and holds every row it lists*: an entry is an operation only
    when its `(` comes before its first `:`, so `cb: Fn(i32)` and `origin: Point =
    (0, 0)` stay attributes (the architecture doc's `status: VARCHAR(32)` gets its type
    column); a node of any type with `fields` is sized for every row it draws, and the
    new `enum` / `enumeration` types show «enumeration»; docs section 102.
  - *A stray node keeps the diagram layered*: a graph of several separate pieces no
    longer goes to the spring embedder, which turned a class hierarchy over for one
    unconnected enum and pointed a flow's arrows up; each piece is ranked in its own
    layers, side by side, and many nodes with no arrows fill an even block after the
    flow instead of one long row (`--layout fcose` still asks for the embedder); docs
    section 103.
  - *A state transition keeps its trigger*: in a state diagram three or more
    transitions into (or out of) one state with the same trigger, drawn as separate
    arrows, each keep their label, since a bare transition reads as one that fires by
    itself; members drawn along one line, and arrow sets (`from: [a, b, c]`), still
    say it once, and architecture fans still fold; docs section 104.
  - *A badge states only what the author declared*: a language badge, a `[…]`
    caption or a group logo comes only from `icon`, `language`, `db_type`,
    `provider` or a language named in `technology`, never from a label, a tooltip or
    a group title, so fintech's SWIFT (the bank network) loses its Swift badge and
    "[Swift]" caption and "External rails" its Rails logo; a store's label may still
    name its engine ("Orders Postgres"), any other node's may not; docs section 105.
  - *An unlabelled marker prints no caption*: every type drawn as a start, end or
    choice marker, in any case (`initial`, `final_state`, `Branch`...), drops its
    caption when it has no label, as `start`, `end` and `choice` already did, instead
    of printing its id ("s0", "done") under the dot or diamond; docs section 106.
  - *A relationship meets the rows its keys name*: an ER arrow on a table's side
    leaves the parent at its primary key and enters the child at the foreign key
    named for the parent (`<parent>_id`, singular or plural), or at the title band
    when no key names it (`attending_id`), instead of the nearest free row: hospital's
    wards enter admissions at `ward_id`, not `patient_id`, and library's members
    enter loans at `member_id`, not `copy_id`; docs section 107.
  - *A layout bet is settled on the finished drawings*: the review finishes the best
    layout variant by its raw score and the second when it scores within 10 %, and
    keeps the one that finishes better, so fintech is back to its side columns (20
    crossings to 13); a plan with an arrow under 20 px, or an arrow meeting a state's
    rounded end more than 20° off square, now scores as the defect it is; docs section
    108.
  - *A long chain folds as the YAML says*: `fold: auto | straight | fold` decides a long
    top-to-bottom chain of tiers. `auto` (the default) keeps today's behaviour: the
    review tries the drawing folded into columns and straight and keeps the better.
    `straight` keeps one column, `fold` folds whenever the drawing is a long strip. A
    left-to-right flow never folds; docs section 109.
  - *A self-loop is drawn outside its node*: an arrow from a node to itself is a small
    loop at the node's free corner, out of a side face and back in through the top or
    bottom a stub clear of the box, with its label beside it, instead of a line through
    the box; learning platform's `categories` "parent" loop no longer crosses the table
    or its other arrow; docs section 110.
  - *A bus's dot stands on its trunk's turn*: a meeting point left less than a jog
    short of the trunk's turn, where a member's rung carries the turned leg on, moves
    onto the turn, so trunk and branch are one line through the dot instead of a
    sideways step (observability's "query" fan-out on the diagram-types branch);
    docs section 150.
  - *A decision corner carries one arrow*: an arrow and a branch, or two branches, no
    longer meet at one corner of a diamond and read as one line; an arrival that took a
    branch's corner comes in at the top vertex beside the other arrivals, and each
    branch keeps its corner and its label (loan approval's arrow 9 and its red "no"
    branch, incident triage's "Close incident" no longer looped under);
    docs section 111.
  - *An arrow meets an end marker's mark, not its caption*: an arrow no longer
    comes up into the caption under a flowchart or state start or end marker, nor
    leaves from under it against the flow; it meets the dot's top or sides, and
    arrivals join on its top half a pitch apart; icon tiles keep their priced caption
    face (incident triage's "Create ticket" still drops straight into "Close incident");
    docs section 112.
  - *A class association draws plain, and an end states its multiplicity*: a new
    `edge_style: association` (`assoc`) draws UML's plain line and
    `directed_association` (`navigable`) its open head, which an unstyled edge in a
    class diagram now gets instead of the flow's filled one; `from_label` / `to_label`
    put a multiplicity or role beside the line at each end, placed and judged like
    any label, clear of the boxes and the end markers, and in draw.io as the edge's
    own label cells at its ends; docs section 113.
  - *A state machine forks, joins and remembers*: `type: fork` and `join` (`sync`,
    `synchronization`, `bar`) draw UML's synchronisation bar, a short thick bar across
    the flow (vertical in `direction: lr`), as long as its busier side's arrows need
    (its label prints beside it, docs section 116); every arrow meets one of its long
    faces square, spread along it, never its ends. `junction` draws a small dot,
    `history` (`shallow_history`, `h`) a ring with H, `deep_history` (`history_deep`,
    `h*`) one with H*, and `terminate` a cross, all markers like `start` and `end` (no
    caption when unlabelled, arrivals on the mark); before, each was a plain card; docs
    section 114.
  - *A fork's bar spans its branches*: once the states around it are placed, a fork
    or join bar reaches across the middles of its branches (or arrivals) and half a
    port pitch beyond the outermost, so each branch drops straight from the bar into
    its state instead of stepping sideways under a short bar; it stops short of any
    other box level with it and stays inside its own group. Arrows into a bar meet its
    upstream face and arrows out its downstream one, whichever way a fold turned the
    drawing; docs section 115.
  - *A labelled fork or join keeps its name*: a fork or join's label (a name, or a join
    specification such as `{joinSpec = A and B}`) was dropped and `--check` warned
    about it; now it prints beside the bar, a bar's thickness past its end, out of the
    flow: past the right end in a top-to-bottom flow, centred on the bar, and past the
    bottom end in `direction: lr`, centred across it. The layout keeps room for it, so
    no box or arrow lands on it, and the arrows still meet the bar's long faces; in
    draw.io the bar stays an empty filled cell and the label is a text cell beside it.
    Unlabelled bars draw as before; docs section 116.
  - *Ends that carry text stand apart*: when three or more arrows meet one face of a
    box and their ends carry `from_label` / `to_label` text, their ports now stand far
    enough apart for each text to sit beside its own line, clear of the next arrow's
    line (three class relations leaving one face, where "0..*" lay across a
    neighbour's leg and cut it); the box grows along that face where it is too short.
    Ends without text keep the port pitch, and no bundled drawing changes; docs
    section 117.
  - *One decision does not make a component diagram a flowchart*: without
    `diagram_type`, a chart is a flowchart when it has flow nodes (`decision`, `start`,
    `end`, `state`, `fork`, …) and its components (`service`, `database`, `queue`,
    `client`, … — every type with a category) are no more than twice as many;
    otherwise it is an architecture diagram. Before, one flow node was enough, so
    ml_training_pipeline's single approval gate among sixteen components drew every
    component as a box instead of a tile; it now draws as an architecture diagram, the
    gate still a diamond. An explicit `diagram_type` still wins; docs section 118.
  - *`--check` reads a flow's structure*: for a flowchart or state machine it now warns
    when an end has a way out, an arrow leads into a start, a decision has fewer than two
    exits (or two that say the same answer), a fork has one branch or a join one arrival,
    a node no start reaches, or a step nothing leaves in a chart that has an end.
    Warnings only; rendering is unchanged. Among the bundled charts it flags
    swiggy_order_flow's "Payment Failed" end that leads on and its one-exit decision,
    and lld's two one-answer decisions; docs section 119.
  - *An architecture key names every arrow and tells its kinds apart*: the legend of an
    architecture diagram lists the plain arrow as "Call / request" (categories first,
    then the arrows, the plain one before the styled ones; it never brings a legend on
    by itself), so the unstyled line most arrows are drawn in is no longer left
    unexplained (26 bundled diagrams). In black-and-white themes, where every category
    swatch was the same black square, the swatches carry their category's glyph. A
    `user` (`person`, `actor`) tile draws a person instead of the web app's window, and
    `load_balancer` (`lb`), `cdn`, `dns` and `nat` draw their own marks (an arrow
    splitting in three, an origin ringed by edge nodes, a signpost, two arrows crossing
    a boundary); the four join the edge & cloud category; docs section 120.
  - *A decision is as big as its question*: a diamond is the smallest rhombus that
    holds its text padded as a card pads it, no flatter than 2:1, and the minimum card
    size no longer doubles with it. Every one-line decision was 280 x 100 whatever it
    asked; "approval gate" is now 200 x 100 and "Build OK?" 170 x 90, and the six
    bundled charts with decisions are 18 to 110 px narrower. The label stays inside the
    drawn diamond in SVG and draw.io; docs section 121.
  - *A line drawn its own way is in the key*: in an architecture diagram an arrow that
    sets its own `line_style:`, colour or width has a legend entry named for its line
    ("Dotted line", "Dashed line", "Red line"), after the styles, unless a style or the
    plain arrow already draws that line; a dotted "resolve" or "scrape" no longer goes
    unexplained or passes for "Async / event" (seven bundled diagrams). The entries
    never bring a legend on by themselves; docs section 122.
  - *Separate parts keep the order they were written in*: parts of a diagram with no
    arrow between them (two class hierarchies, unconnected pipelines, a flow and a
    stray group) are laid out in the order their first nodes appear in `nodes:`,
    first at the left top to bottom and at the top left to right, instead of last
    written first. The order inside each part is unchanged, and no bundled drawing
    changes; docs section 123.
  - *A logo stands on a backing it shows against*: in the `dark` theme a tile's badge
    disc and the logo before a group's caption sit on the theme's light plate
    (`icon.backdrop`), as icon nodes and card logos already did, in SVG and draw.io, so
    dark marks show: Rust's went from 1.04:1 to 17:1 and AWS's from 1.5:1 to 11:1. In
    the one-ink themes AWS is no longer a solid
    square, and on `mono-dark` a logo with only a colour form is drawn as its negative.
    Light outputs render as before; docs section 124.
  - *A group's title reads on its own tint*: group and boundary captions take a theme
    colour of their own (`group.title_color`: slate `#525f73` in `light` and `classic`,
    `#8090a5` in `dark`) instead of the border's faint grey or a category's light hue,
    and read at least 4.5:1 four groups deep in every built-in theme (light was 2.09:1,
    dark 2.29:1, classic 1.26:1; now 5.28, 5.32 and 5.51). A `text_color` still wins.
    Only those colours change in the grouped drawings; docs section 125.
  - *One ink still says what each thing is*: in `mono-light` and `mono-dark` a state,
    a decision or a plain step no longer shows the empty square of the default
    category before its text (it read as an unticked checkbox); real categories keep
    their glyphs. When two legend swatches would differ only by a grey, each shows what
    its nodes are drawn with: its glyph, or for Other a box, or a diamond when its nodes
    are decisions. Logos now count toward the key, so a one-ink legend keeps Data and
    Messaging for stores and queues drawn as their logos; colour themes key colours on
    the page only, and render as before; docs section 126.
  - *Text on an author's fill reads on that fill*: a group's title, and the caption
    and detail lines of a tile, logo, marker or bar inside it, take the theme's text or
    canvas ink, whichever reads, when the colour they had falls under 4.5:1 on the
    group's own `fill:` (in `dark`, custom_style's pale `#eef2ff` group showed its title
    at 2.91:1 and the `orders-api` caption at 1.07:1; both now 18:1). The fill stays as
    written and a `text_color` still wins; only that drawing in `dark` changes;
    docs section 127.
  - *A label points only at its own arrow*: a label standing off its line no longer
    takes a leader that crosses another arrow on its way (fintech_core_banking's
    `post entry`, kubernetes_cluster's `scale signal`, observability_platform's
    `investigate` in `mono-light`: 7 such leaders to 0), and a decision's branch label
    keeps within reach of where its line parts from its siblings', so it is not pulled
    back onto the trunk they share. Only those drawings change; docs section 128.
  - *Every line the drawing uses is in the key*: in every diagram with a legend but a
    sequence, each edge style its arrows use has an entry unless its line is already
    keyed. A flowchart's `flow` arrows are "Flow" (hld and lld left half their arrows
    out), and `stream` is drawn long-dashed in the data colour with an entry of its own
    instead of passing for `data` ("Data read/write"), in the black-and-white themes
    too. Arrows with no style and ends-only styles (crow's feet, UML) bring no entry;
    sequence diagrams are left as they were; only deep_nesting grows (43 px); docs
    section 129.
  - *Every crossing hops*: a crossing a lane beside a bend no longer goes without its
    hop (26 such crossings over the bundled drawings, among them social_graph_dense's
    erin and frank arrows and the line at x = 830 in healthcare_records_platform). A
    fillet stops 6 px short of a crossing on either leg, so both lines are straight
    across the hop; where a square corner still leaves too little room the hop is drawn
    smaller. No route changes; draw.io keeps its own jumps; docs section 130.
  - *An arrow keeps off a tile's badge*: an arrow end under a tile's language or
    provider badge slides up the tile's right face, its leg straight, where there is
    room a lane from the face's other ends and the move adds no crossing or close
    pair. It runs on the finished drawing only, so no layout choice changes:
    marketplace's email-worker → Mailgun, video_conferencing's auth-service →
    Enterprise and an adtech entry move; 3 of 25 such ends clear, and the rest share a
    full face; docs section 131.
  - *Code in a label keeps its own spacing*: a backtick code span in a label or detail
    line no longer gets a space on either side in the SVG (hld's "( serde_yaml )" is
    "(serde_yaml)" again). The tspans of a line are written as one run, and a space
    at a piece's edge sits between the elements, where librsvg keeps it too. The
    draw.io labels were right already; no width or layout changes; docs section 132.
  - *An arrow reaches the mark it points at*: an arrow into or out of a node drawn as
    its logo (Postgres's elephant, Kafka's mark, the one-ink themes' stores) no longer
    stops 8 px short in the empty halo around it. In every theme without a plate behind
    the logo, its end leg runs on, straight, to the logo's square, in SVG and draw.io
    alike. Over the harness drawings in light and mono-light, 305 of 309 such ends now
    reach the square. Drawing only, so no layout or label moves; docs section 133.
  - *Every arrow of a list says what it does*: an arrow written with several nodes at
    one end (`from: [a, b, c]`) and drawn as separate arrows, not one trunk, now names
    each of them, where only the first carried the label (data_mesh's "register" and
    "land"); a second trunk of the same list says it too (edge_cdn's "resolve" bus).
    Members that join a trunk, or run along a labelled line, still say it once; docs
    section 134.
  - *Every mark clears 3:1, every label 4.5:1*: the mono themes' series greys all
    stand 3:1 off the canvas and off the axis ink, dark and mono draw a faint title
    rule of their own instead of light's near-white one, a label on a mid-tone fill
    falls back to pure black or white, and quadrant region names read 4.5:1; docs
    section 227. In mono and dark the mark settings outside the series slots follow
    (kanban priorities, waterfall rises, "Other", journey scores): each clears 3:1 on
    what it stands on, and mono's priorities step through its four greys in order;
    light and classic keep theirs under the relief rule, as decided; docs section 236.
- **v1.9.0 — new diagram kinds**:
  - *Bar charts*: `diagram_type: bar` (or `column`) draws grouped, stacked or
    100 % stacked bars from `categories` + `series` (or a `data:` map), every bar
    from a zero baseline, filling its band less 0.2 padding (Vega-Lite and Plot's
    band padding), horizontal by itself when category labels are too wide for their
    columns; colours, sizes and gaps from the theme's new `chart:` block, SVG and
    editable draw.io; `rdg --guide charts`; docs sections 200 and 201.
  - *Line and area charts*: `diagram_type: line` and `area` plot series over ISO
    dates (a time axis whose labels name the year or day where it changes), numbers
    or plain labels; a `null` breaks the line, up to four series are named at their
    line ends instead of a legend, and areas stand on zero, stacked or 100 %
    stacked; docs section 202.
  - *Pie and donut charts*: `diagram_type: pie` or `donut` draws the parts of one
    whole from a `data:` map (or `slices:`), from 12 o'clock clockwise, largest
    first, the tail folded into a grey "Other" (`other: N`, and by itself past the
    8-colour palette); every slice labelled with its name and a percent that adds up
    to 100, inside when it fits and reads, else outside on a leader with the labels
    of each side stacked apart; the donut's hole holds the total; slices are draw.io's
    own pie and ring shapes, hatched there in mono as in the SVG, as sankey bands now
    are; docs sections 203 and 238.
  - *Mindmaps*: `diagram_type: mindmap` draws a central topic and its nested
    `children` as a two-sided tidy tree, first-level branches split left and right
    by leaf count (or `layout: right`), each in its own palette colour inherited by
    its subtree, deeper topics on underlines joined by tapering curves; in draw.io
    every topic is one cell and every branch an edge attached to its topics; docs
    section 206.
  - *Gantt charts*: `diagram_type: gantt` draws tasks as bars on a calendar, one row
    each, grouped in `sections` (each a palette colour) with bold names in a left
    column; a task starts at `start` or when the last of its `after` tasks ends and
    runs to `end` or for a `duration` (`5d`, `2w`, `1.5h`), so a plan reflows when
    one task moves; milestones are diamonds with their date, progress darkens the
    done part, dependencies are elbow arrows from end to start (real edges in
    draw.io) that detour round a bar two stubs clear of other arrows and a stub
    clear of the bars they pass, the axis runs along the top in two tiers when the
    plan crosses a month, and `today:` adds a dashed line; a cycle or an unknown id
    is an error naming it; docs sections 204 and 231.
  - *Timelines*: `diagram_type: timeline` puts dated `events` on one proportional
    axis: a point is a dot with a stem to its date, label and wrapped detail, a
    period (`end`) a rounded bar on a lane of its own; across, labels go above or
    below the axis and climb a level rather than overlap or cross a stem; down
    (`direction: vertical`) every label stands in one column, a crowded axis cutting
    long empty stretches out behind a marked break; dates print at the
    precision they were written (`2019`, `Jun 2019`, `02:05`), and two or more
    sections take a legend; docs sections 205 and 229.
  - *Sankey diagrams*: `diagram_type: sankey` draws `links` (`{from, to, value}`)
    as bands as wide as their flows between node bars, laid out by a port of
    d3-sankey (longest-path columns with `justify`, `left`, `right` or `center`
    alignment, one value scale from the most crowded column, six rounds of
    relaxation, bands stacked by their other end); declared `nodes` fix the order
    within a column and give labels and colours; a cycle is an error naming its
    path; every node is named with its value (`units`) toward the middle, and the
    columns widen until facing labels fit; in mono a band carries its node's hatch
    and a 3:1 outline, and a label over one stands on a chip; bands are draw.io
    stencils; docs sections 210 and 228.
  - *Heatmaps*: `diagram_type: heatmap` colours a `rows` × `columns` matrix of
    `values` from the theme's one-hue `sequential` ramp (reversed in the dark theme)
    or its `diverging` ramp about a `midpoint`, mixed in OKLab; square cells parted
    by a 2 px gap, values printed in the cells that hold them in black or white by
    the fill, `null` cells empty and outlined, column labels on top and a gradient
    legend with round ticks; draw.io cells are rectangles and the legend draw.io's
    own gradients; in the mono themes a diverging scale's two arms share one grey
    ramp and the arm above the midpoint is hatched, in the cells and the legend, so
    the sign reads without the numbers; docs sections 209 and 233.
  - *Treemaps*: `diagram_type: treemap` draws nested `items` (a `label` with a
    `value`, or with `children` whose values it sums) as rectangles as big as their
    values, squarified as d3-hierarchy does (largest first, rows along the shorter
    side, aspect ratios near φ), up to three levels (`depth`); top-level items take
    palette colours, a parent's name sits on a header strip and its children under
    it in a tint, cells are parted by a 2 px gap, and each leaf is named with its
    value (`units`) at its top-left when that fits, else with as much as fits (the
    name broken at `-`, `_` or capitals, cut short, a one-word name too, to 4
    letters or 60 %, or the value alone), turned to read bottom to top on a tall tile
    where that shows more; a stated parent value that is not its children's sum is an
    error naming both; docs sections 211, 230, 237 and 239.
  - *Scatter and bubble charts*: `diagram_type: scatter` (or `bubble`) plots up to
    three series of points on two nice'd value axes with no forced zero (either one
    logarithmic with `log: true`), translucent markers in a surface ring (each series
    its own shape, dot, square, triangle, in the legend too), labels beside
    their points where there is room (the rest counted in a note), an optional
    least-squares `trend`, and bubbles whose area is a third number with a nested
    size legend; docs sections 207 and 234.
  - *Quadrant charts*: `diagram_type: quadrant` draws a square split into four tinted,
    named regions at `split`, axes with low/high words instead of numbers, and every
    point labelled, labels nudged off points, names and dividers (with a leader when
    crowded) while points never move; a point off the square is an error naming it;
    docs section 208.
  - *Trees and org charts*: `diagram_type: tree` (or `orgchart`) draws a hierarchy,
    nested under `root` or listed flat as `people` naming their `parent`, as a
    top-down tidy tree of cards (a label over a muted `detail`) joined by square
    elbows along a shared bus, each stretch drawn once (section 226); a tree wider than 960 px stacks whole levels of leaf
    groups under their parents, as org charts draw individual contributors, then
    runs of siblings in columns off the bus until it fits (section 222); cards
    are one neutral fill or, with `branch_colors`, a tint per top-level branch,
    which the mono themes back with a band in the branch's grey and hatch across
    each card's top (section 235); draw.io cards are single cells and connectors real attached edges; a broken
    flat list names the entry; docs section 212.
  - *Git graphs*: `diagram_type: gitgraph` draws `commits` (commit, merge,
    cherry-pick, with tags and Mermaid's normal/highlight/reverse types) in order,
    one lane and palette colour per branch (main first, a merged lane reused),
    branch-offs and merges as rounded elbows in the moving branch's colour, merge
    commits as rings, and labels spread so none meets another or a line, each commit
    taking only the room its label needs (a label hangs back over its dot where that
    frees room); across or `orientation: vertical`; errors name the entry; docs
    sections 213 and 221.
  - *Venn diagrams*: `diagram_type: venn` draws 2 or 3 sets as translucent circles, each
    outlined at 3:1 over every fill (one grey, dashed per set, in mono), area-proportional when sized (two sets exact by bisection, three by
    minimising the error over every region, with a note when a region is off by more
    than 1 % of the whole) and the classic symmetric drawing otherwise; set names sit
    outside their circles, region counts at each region's most open point or on a
    leader; 4 or more sets, an overlap larger than a set, or an unknown set is an
    error; docs sections 214 and 228.
  - *Radar charts*: `diagram_type: radar` draws up to three `series` over 3 to 8
    `axes`: spokes from 12 o'clock clockwise, zero at the centre, concentric
    polygon rings at nice ticks, every ring's value written once, in the gap
    between two spokes that the outlines, dots and names leave clear (the
    straightest column, then the first clockwise), and each series a closed 2 px
    outline over a 15 % fill with a dot per value, dots of series that score
    alike standing side by side across their spoke at their own radius; spoke
    names sit outside the rim, anchored away from it by their angle; `max` (or a
    spoke's own `{name, max}`) sets the rim; fewer than 3 axes, a negative value
    or a missing one is an error, past 8 axes a warning; polygons are draw.io
    stencils; docs sections 218, 224, 225 and 232.
  - *Histograms*: `diagram_type: histogram` bins one flat `values` list of raw
    numbers as d3 does (Sturges' count on round edges, or `bins`, or an exact
    `bin_width`), bars touching but for the 2 px gap over a continuous axis ticked on
    bin edges, a count axis from zero and counts over the bars when they fit; docs
    section 215.
  - *Waterfalls*: `diagram_type: waterfall` draws `steps` (a `label` and a change
    `value`, or `total: true`) as bars floating from the running total, rises and
    falls in the theme's diverging pair and totals in neutral grey on zero, a thin
    connector from each bar's end to the next start and every bar labelled signed;
    a stated total that is not the running sum is an error naming both; docs
    section 216.
  - *Funnels*: `diagram_type: funnel` draws stages from a `data:` map (or `steps`)
    as centred bars as wide as their counts, a row each parted by the 2 px gap, one
    hue stepping lighter, each row with its count, its % of the first stage and its
    % of the one before, both in one column (`8.9% · 60%`) aligned on the `·`; a
    stage larger than the last is a warning; docs sections 217 and 223.
  - *Kanban boards*: `diagram_type: kanban` draws `columns` as equal lanes side by
    side, each headed by its name and card count (`3 / 4` against a `wip` limit, and
    a pill that says "over limit" when it is), cards stacked in order with tag pills,
    the label wrapped, a muted assignee and the priority's word, plus a left bar in
    the status colour that carries it; in draw.io a column is a swimlane and a card
    a container, so cards move with their column; docs section 219.
  - *User journeys*: `diagram_type: journey` draws `sections` of `steps` left to
    right under section bands, a score track above the step cards with a line
    through every 1-5 `score` and a dot in a red-grey-blue diverging ramp with the
    number printed in it, and a chip per actor on each card named in the legend; a
    score outside 1..5 is an error naming the step; docs section 220.
- **v1.8.1 — fixes**:
  - *A bus keeps one dot when the lineup slides it*: every member of a bus moves its
    end with the trunk, not with a sibling that ends at the same point, and after the
    pixel snap takes the trunk's line, so a slid trunk no longer leaves a second dot
    beside the first (multiplayer's HTTPS bus, 5 px apart; marketplace and video
    conferencing, 1 px); docs section 82.
- **v1.8.0 — the finished drawing decides**:
  - *The titles bet is judged on the finished drawings*: the review's tight-or-wide
    group titles choice compacts and finishes both layouts before comparing them, at
    one point per px of room left under titles (was two, judged before compaction),
    so it no longer picks a layout compaction then makes worse (marketplace's hop over
    the HTTPS bus and six extra bends gone); docs section 65.
  - *A bus's label names the bus*: the folded label of a bundle is drawn on the
    heavy stretch every member shares, clear of group borders and titles, instead
    of on one member's thin run; no box moves for it; docs section 66.
  - *draw.io dashes match the SVG*: every dashed style carries `fixDash=1`, so
    draw.io no longer stretches a dash by the stroke width and the heavy trunk
    keeps the thin lines' pattern; docs section 66.
  - *Groups side by side never touch*: the compactor keeps a group's padding between
    two groups that stand alongside each other (cicd's CI and Source had shared a
    border); docs section 67.
  - *Straight arrows meet faces at their middles*: on the finished drawing a node
    slides across the flow when that lines a straight arrow up with the middle of
    the face it holds alone, and only when no spacing, group padding or review
    count gets worse (cicd's build now stands over lint + audit; 27 fixtures, off-centre
    faces 174 to 147); docs section 68.
  - *A column slides as one*: when lining up a straight arrow, a node joined to the
    moving one by another straight line, or standing in its way, moves with it, and a
    group box fixed by compaction grows round a node moved past its padding (cicd's
    publish arrow now meets the Container registry's middle; 20 fixtures, off-centre
    faces 147 to 137); docs section 69.
  - *Bent arrows meet faces at their middles too*: a bent arrow's end that holds its
    face alone slides along the face onto its middle, its last leg moving and the leg
    before stretching, with no node moved (cicd's unit tests branch, promote and
    metrics; 27 fixtures, off-centre faces 137 to 116); a lined-up line no longer
    runs through a group title (lld, hld); docs section 70.
  - *A straight arrow slides along a shared face*: when neither node can move, a
    straight arrow slides along the face it shares onto the middle of the face it
    holds alone, a port pitch from the shared face's other ports (booking's
    DomainEvent); docs section 71.
  - *A title is its text; snapped lines stay straight*: lined-up arrows may pass
    beside a group title's text, not just beside its wider routing zone (k8s,
    hybrid, video, multi-region arrows now meet their middles), and an arrow the
    pixel snap leaves alone no longer slants by a fraction of a pixel at its ends;
    docs section 72.
  - *A group keeps title room only where it is needed*: a box the lineup grows keeps
    its title's extra room only beside a node an arrow enters from above, so cicd's
    staging column lines up and both its buses meet their tiles' middles; docs
    section 73.
  - *A blocked bent end slides part way*: when a clearance stops a bent arrow's end
    short of its face's middle, it slides as far as every check allows if that
    leaves it within half a port pitch, and a moved leg keeps off group borders
    (ride's ETA, youtube's publish, fintech's identity arrows); docs section 74.
  - *Arrows on a shared face spread round its middle*: the ports of a face two or
    more arrows share now sit evenly round its middle, keeping their order, with no
    node moved and no bend added; a state's rounded corners and a table's sides are
    left as routed (24 drawings, lopsided shared faces 176 to about 96); docs
    section 75.
  - *A table's side port names a row; arrows meet rounded states*: an arrow on the
    side of an ER table or class box lands on a row's middle, never a divider or the
    title band, and an arrow into a state's pill meets its drawn curve; docs
    section 76.
  - *A label keeps off a caption*: an arrow label keeps a lane beside and 12 px
    above or below the unbordered caption under a logo or tile, so it no longer reads
    as a line of the node's name (16 labels in 11 drawings; no box moves); docs
    section 77.
  - *A label does not continue another arrow's leg*: a label no longer stands level
    with a different arrow's horizontal leg ending just short of it, where it read as
    that arrow's label (tcp's "active open / SYN"; 6 drawings, labels only); docs
    section 78.
  - *A card under another meets it by a straight line*: two nodes one above the
    other (or side by side) whose facing faces share a port range are joined by one
    straight line through the overlap, whatever faces the search took (plugin's
    MetricsPlugin to Handler, compiler's FunctionDecl to Item); docs section 79.
  - *The arrows on a crowded state face move onto its straight part together*: where
    a state's face is too short for its arrows to slide off its rounded corner one at
    a time, they move along together as far as the labels allow, so no arrow meets the
    curve more than 20° off square (tcp's CLOSED and SYN_SENT, document approval's
    Technical review); docs section 80.
  - *A bent arrow whose nodes come to overlap goes straight*: when compaction or the
    lineup leaves two nodes one above the other (or side by side) with their facing
    faces overlapping, a bent arrow between them becomes the straight line through the
    overlap, a pitch clear of the faces' other ports, when the judge counts nothing
    more (data mesh's crm to sales, iot's digital-twin to latest state, multiplayer's
    game events to anti-cheat, warehouse's PickList to User); docs section 81.

- **v1.7.0 — the review judges the page, one dot per bus**:
  - *Page shape and size count*: every whole-layout choice (side columns, pass-through
    lanes, tight titles, the strip fold, wider and tighter spacing) is judged on the
    routed result with the canvas's size and aspect in the score, and
    `RDG_DEBUG_ANOMALIES=1` prints each candidate's breakdown.
  - *Tighter when it reads as well*: a clean layout gets one try at 0.8 of the spacing
    (`RDG_NO_COMPACT=1` turns it off).
  - *The routed drawing is compacted*: after routing, every node, container border,
    label and route segment is a rectangle in a one-dimensional compaction along the
    flow and then across it (ELK's post-layout compaction): a gap that holds nothing
    closes to its spacing, a gap with tracks in it keeps them a lane apart, rows stay
    rows, borders follow their content, and no crossing, bend, port or junction
    changes; the return pass along each axis brings back what the first pulled away
    from the arrows it is joined to (an arrow leg shrinks there, never grows), so a
    loop over a row of nodes sits close to them instead of at the container's edge.
    Kept when the whole judges better; `RDG_NO_COMPACT_PASS=1` turns it off,
    `RDG_DEBUG_COMPACT=1` prints what moved and the measures before and after.
  - *The compacted drawing is routed again*: after the compaction, the arrows are
    planned afresh on the tightened layout and kept when the whole judges better, so
    a node the pass lined up under its partner gets the straight arrow instead of the
    one moved with it. The spacing line (`RDG_DEBUG_SPACING=1`) now reports `overbent`
    and `excess`: arrows with more bends than the straight line, L or Z their two boxes
    allow clear of other nodes and foreign containers, and the bends over that.
  - *The far-end badge is hollow*: the second badge a long numbered arrow carries
    before its head is drawn as a ring with the number, an echo of the one at the
    source rather than a second step.
  - *An arrow keeps a gap from the border it runs beside*: running along a
    container border costs the grid search more the closer it is, the corridor
    between a nested box and its parent's side has a lane down its middle, and the
    passes that slide legs afterwards (nudge, spread, simplify) keep off border lines
    instead of stopping on them.
  - *A side exit's line runs down the middle of its group's padding*: the channel
    router's line through the rows below falls on the target's centre, which can be
    the border itself; a line through the padding beside the node it leaves now takes
    the padding's room, a pitch off the node, and the far port follows it.
  - *A fold's continuation enters the next column by whichever face is straighter*:
    the arrow from the foot of one column to the head of the next is no longer told
    to come in from above; up the gutter and into the side face is two bends where the
    loop over the top was five.
  - *Thresholds are design units*: every distance the router, judge, badge and label
    placer and legend measure by (corridor and jog minimums, detour excess, badge air
    and reach, the leader distance, the line-jump radius) is a multiple of the token
    unit, so a theme with a larger unit scales them with the drawing; at the default
    unit the output is byte for byte what it was.
  - *A chain of single items in a container lines up*: a node alone in its tier
    with one node feeding it from the tier before stands straight under it, and a
    chain of such nodes settles on its widest member, so a load balancer, an app and
    its database each alone in their subnet draw as one vertical line.
  - *A hug on the line costs twice one with room*: the judge adds each border hug's
    tightness to its count, so a variant whose leg lies on a border line loses to one
    with the same leg a lane off it, and the tracks pass keeps its tracks the hug
    band off every border a leg would run beside.
  - *A bundle's members drop straight from the bus*: each member of a fan whose
    routed tail went round into a side face now drops from the bus straight into
    the face that looks at it, on a free port, when the drop and the bus piece to it
    clip no node or title and the tail crosses no more arrows than it did
    (`RDG_NO_COMB=1` keeps the routed tails).
  - *A leg keeps off the border it is already near*: the spread pass's lane
    alignment no longer slides a leg that is within a lane of a group border closer
    to it, and a leg the search squeezed inside a group between its border and the
    leg's own stub steps out to the lane outside the border when the room is there.
  - *A chain runs on through the child that carries it*: a node alone in its tier
    of a container lines up over the child that heads the main path below (at least
    two nodes, twice what its siblings head together) when that row fills the
    container, the way a single child already did; fintech's gateway, BFF and
    orchestrator stand on one line. The route simplification and jog removal no
    longer straighten a line onto a container border: they compare the length run
    along borders, not the count. The review's port pitch no longer counts a bundle
    member's end on the bus as a port.
  - *Two nearly aligned ports become one straight line*: where a Z runs between
    two faces that share a column (or row) within both faces' port ranges, the route
    simplification slides both ports to that line and draws it straight, a pitch
    clear of the faces' other ports.
  - *A cycle is broken at the edge that returns furthest back*: of a cycle's edges the
    one reversed for the layout is the one from the latest-declared node to the
    earliest (a warehouse's write-back to the CRM it was loaded from), not whichever
    edge the search happened to close the cycle on; lakehouse's Sources and Ingestion
    containers stand in their own tiers again.
  - *A tier gap makes room for the runs into a side column*: the arrows from a tier
    into a store hanging beside the tiers count as turns in the gap under that tier,
    so three of fintech's data arrows no longer share a 74px gap 5px apart.
  - *A label that would float takes its line*: a spot beside the arrow that another
    arrow comes nearer to than the attachment allows now costs more than the line
    itself or a leader, and a label on its own line counts as attached; the floating
    labels over the examples go 4 to 2.
  - *A long arrow orders the layers it passes through*: in a diagram without
    containers an arrow spanning several tiers now takes part in ordering every tier
    between its ends (as it already did inside containers), a node with no arrow on
    the side being sorted keeps its place instead of going to the end, and ties break
    on the mean of the neighbours; crossings over the examples go 174 to 166 and bends
    877 to 850, and the learning platform's seven-bend route becomes four.
  - *A stair takes one of its lines*: two legs running the same way joined by a
    sideways step now share a line where that line is clear, so a route that took
    one lane to pass a container's border and another to clear it loses two bends
    (the core banking example's disbursement arrow goes six to four).
  - *A straight line through either port*: an arrow between two nearly aligned
    faces now tries the line through each port it already has, not only the ports'
    middle, a port that stays put is not counted against itself, and the spread pass
    moves two legs joined by a hairline as one, so a child straight below its
    parent no longer picks up a five-pixel step.
  - *A node nearly on its partner's line takes it*: once the tiers have settled, a
    node or container that packing left less than a node spacing off the line where
    its wire would run straight slides onto it, its neighbours moving over as the
    gaps need (never one that stands on a line of its own), so an ingress over the
    middle of three pods gets a straight stem instead of a 25 px kink.
  - *A cycle of three groups is a pipeline with a feedback arrow*: groups that call
    each other both ways still share a tier, but a cycle through three or more drops
    its lightest link and ranks as a chain, the link drawn back up like any back
    edge (multiplayer: bends 56 to 40, overbent 9 to 3, the canvas square instead of
    1.6 wide; docs section 51).
  - *A bus member keeps its whole piece*: a fan's member runs from its drop all
    the way to the bus point, over any other member on the same line (lines of one
    bus overlap by design). The review counts loose ends (`dangling=` in the spacing
    line) and no variant with one wins; docs sections 52 and 64.
  - *A second drop on a small mark sits a face pitch beside the first*: two fan
    members out of one logo tile drop side by side at the face's port pitch (the comb
    had asked a full lane and sent one round by a side face), a bus piece keeps a
    lane from other bundles' lines, the bundle picks a rung line clear along the drop
    the comb will draw, tees move with a moved drop, and the comb weighs a drop
    against the routed tail by the review's own crossing and bend weights; docs
    section 53.
  - *A track never stands inside a row's stub clearance*: a group border pushes a
    track a hug band off it but never into the clearance off the rows, and a leg
    joined to a port keeps the stub its clearance long (ride_hailing's "nearby
    drivers" arrow bent 5 px off its face); docs section 54.
  - *A stub that stops short costs the bend it saves*: the review charges an arrow
    end that turns inside its stub clearance the fraction of a bend it falls short by,
    at either end, so a one-bend route leaving its node by 14 px loses to the two-bend
    route that leaves it properly (ml_training_pipeline's "trials" arrow is now a
    straight line); docs section 55.
  - *A corner that holds a tee is square*: a junction dot on a bus sits where a line
    turns, and the corner's fillet curved the line away from the dot; such a corner
    now keeps its two straight legs in SVG, and the draw.io edge is written unrounded;
    docs section 56.
  - *An arrowhead stands a pitch in from a tile's corner*: on the finished drawing an
    arrow end within a port pitch of a square mark's corner slides a pitch in, when
    the face has the room and the move crosses nothing, closes on nothing and nears
    no border (ride_hailing's arrows into trip-service landed 5 px under its corner;
    170 → 120 corner ends over the fixtures, every other count unchanged); docs
    section 57.
  - *A bundle's trunk is drawn heavier*: from the bus point to the target (or the
    source to the bus point) the trunk is drawn at `edge.trunk_width` times the
    edge's width (1.6 in the light theme), so it reads as the main line and the
    members as its branches; SVG and draw.io; docs sections 58 and 64.
  - *A label sits on its line*: the spot on the line itself, the background masking
    the stroke, is now the first choice where the leg shows on both sides of the
    label; beside the line is the fallback, then a leader. The layout keeps the room
    a label beside its line takes, so no box or route moves; docs section 59.
  - *One branching point per bus*: a bundle has one junction, drawn as a dot, where
    the rung line crosses the trunk's leg (where the trunk leaves the spine, once its
    step is folded); every member runs along the rung line to it, overlapping the
    others and the trunk where they share a lane, and nobody tees into another
    member's rung. The curved joins of an earlier build are gone; docs section 64.
  - *A trunk's step folds onto the rung line*: a trunk that stepped across to its
    port past the spine its members share now turns on the spine itself and runs
    along it to its port's line, the bus point moving to that turn, however far past
    the rung line the step stood (observability's OTLP bus, hybrid's batch worker,
    multiplayer's gateway fan-out); docs sections 61, 63 and 64.
  - *A line is drawn once, its dashes meeting at the dot*: a bus is cut into
    strokes, thin where the arrow's own and heavy where shared, every line that ends
    at the bus point ending on a whole dash, so the overlapping members and the heavy
    trunk keep one dash phase and a dashed bus reads as one line; the draw.io heavy
    cell no longer scales its dash twice; docs sections 62 and 64.
  - *Four more bundled fixtures*: an observability platform (left-to-right, a six-way
    fan-in and dotted feedback lines), a CI/CD pipeline across environments, edge
    delivery through cache tiers, and a data mesh with cross-domain products
    (`examples/observability_platform`, `cicd_environments`, `edge_cdn_delivery`,
    `data_mesh_domains`); the spacing test and the measurement harness cover them.
  - *An arrow stays inside the box both its ends share*: leaving that box costs the
    grid search a detour's worth per border crossing, so a route takes the lane
    inside instead of looping round the outside.
  - *Two containers under one outside feeder stand side by side*: two regions under
    one DNS, or two domains under one gateway, are laid out as a pair across a light
    link between them (a replication arrow) instead of one stacked under the other;
    the review judges the stacked layout too.
  - *A container hugs its first row*: the compaction no longer lets an arrow label
    that slid up to the box top hold the border there; the spacing line reports any
    room left above the first row as `band_room`.
  - *A bundle is one bus*: the arrows that join a trunk run along one line to one
    dot, instead of a ladder of rungs a lane apart.
  - *Subclasses share one arrowhead*: two or more inheritance or realization arrows
    into one parent are drawn as one trunk with a short bus to the siblings, the way
    UML draws them, wherever that judges no worse than the arrows apart
    (`RDG_DEBUG_BUNDLE=1` prints the verdict per parent).
  - *No slanted arrows*: a side exit whose stub had shrunk to nothing kept a
    straight drop that the renderer, drawing from the icon inside the caption-wide
    box, turned into a diagonal; corner routes keep their stub, and the review counts
    any slanted segment (`diagonals` on the spacing line) and rejects the candidate.
  - *An arrow leaves by the face that faces its target*: a side exit of a node whose
    target sits under it (or a top exit of one whose target sits beside it) costs the
    grid search a bend, so the arrow drops out of the bottom with a jog instead of
    hooking out of the side; the spacing line reports such ends as `hooks` and routes
    that run 30 percent longer than the way between their ends as `loops`.
  - *Titles wrap when they would push the content*: a container title past 27
    characters goes onto two lines (was 32), and one of twenty or more splits whenever
    one line would push the nodes under it right of the border by more than a stub;
    the spacing line reports that room as `title_room`.
  - *A chain in a narrow tier runs across the flow*: a container's child that is a
    chain of three or more, alone in a tier narrower than a third of the container's
    widest, is laid out as a row (DNS, CDN, WAF across the top of a cloud account)
    instead of a column beside empty room; the spacing line reports the room beside
    each container's rows as `box_slack`.
  - *A tied pair of containers stacks under the one a reader reaches first*: two
    groups that call each other both ways with equal counts sat side by side; now the
    one fed from outside their container (a public subnet the WAF feeds) goes above
    the other, so the arrows between them run straight down instead of round the end.
  - *A fan member is judged as drawn*: the check for an arrow cutting through a node
    follows a bundled arrow to its junction on the trunk (and from its branch point)
    instead of a straight leg to its port, so a bundle no longer carries a false
    anomaly into the choice between layouts.
  - *The main path runs straight and the branches stand apart*: in a flowchart or
    state machine the heaviest chain of arrows is held to one line and the branches
    hang off it; two neighbours of a rank that belong to different sub-flows stand one
    and a half rank gaps apart, so a side branch reads as a column of its own
    (`RDG_TUNE_SUBFLOW_RATIO`). Inside containers the review judges the wide and the
    plain tiers (`RDG_TIERS=wide|plain`). Class and ER schemas keep the plain placement.
  - *A label floats by proximity*: the quality report counts a label as floating when
    another arrow is nearer than a lane or than twice the label's distance to its own
    line, instead of the old lane-plus-gap band that read a 1 px shortfall as a fault.
  - *Strips*: a long chain of states or steps folds at the column boundary the fewest
    arrows cross, every continuation runs up the gutter, and the fold is kept only when
    it judges better than the strip (`RDG_FOLD=on|off`); rank gaps of an ungrouped
    layout are sized for the arrows that turn in them, not every arrow passing through,
    so state machines and flowcharts are about a tenth shorter in arrow length.
  - *Reported*: the `quality` object carries `width`, `height` and `aspect`, and names
    `aspect` among the exceeded ceilings when the drawing is a strip or a ribbon; the
    spacing line counts fan members left out of their trunk (`ladders_broken=`) and
    the bends on the flow's main path (`spine_bends=`).
  - *The search's grid is judged a pixel either way*: the grid search's lines fall
    where ports and outlines happen to lie, and a pixel's shift moves a twentieth of
    the crossings over the fixtures, so the review routes its chosen layout on the
    grids two px either way as well and keeps the routed whole that judges best
    (crossings 226 to 219, bends 929 to 920 over the fixtures, for 42 percent more
    run time); `RDG_REGRID=off` keeps the one grid. Section 17 of the rules doc has
    the sensitivity measurement, and the grid built from tracks instead of ports that
    was tried against it and measured worse in three forms.
  - *A `same_rank` list whose members feed one another is ignored in a plain layout
    too*, as `--check` warns and the container layout already did, instead of being
    levelled rank by rank to the iteration cap with the main path looping round the
    leaf left between.
  - *Measured on the 49 bundled fixtures*: crossings 242 to 227, bends 1021 to 964,
    arrow length down 11 percent, canvas side down 4 percent.
  - *Rules doc*: section 14 of [`docs/layout-rules.md`](docs/layout-rules.md) records the
    round with its measurements, what was tried and dropped, and what is still open.

- **v1.6.0 — tracks**:
  - *Tracks*: arrows crossing a gap between rows or columns run on shared lines, a
    lane apart, ordered so their turns cross least (the structural router's rule,
    now applied to the search router's routes too); `RDG_TRACKS=off` disables it.
  - *Quality retries*: a layout that comes back clean but still over its crossing
    ceiling gets one wider try, kept when it reads better.
- **v1.5.1 — spacing round from user feedback**:
  - *Arrows keep off borders and off each other*: a leg running along a group border
    within a lane is moved off the band; two arrows that meet at a bend and run on as
    one line are pulled apart (only a shared port excuses a shared leg).
  - *Jogged arrows move as one*: the pass that parts arrows running too close moves
    a short-jogged arrow as a whole, so one half can no longer be left beside another
    arrow; a fan arrow's branch leaves its trunk where it crosses the fewest arrows.
  - *Fan-arrow ladders*: branches leave their trunk from the box of the group the
    listed nodes share, or from the shared node's own face when the listed nodes
    stand apart; rungs keep a lane from other arrows and from borders, and a trunk
    that turned too early is pushed out to make room.
  - *Levelling*: a `same_rank` list (or a fan arrow's listed nodes) whose members
  feed one another is ignored, with a `--check` warning naming the pair; before, the
  levelling chased itself and stretched the group by empty layers (a data layer 700 px
  below everything else).
- **v1.5.0 — close arrows, badges, fan arrows, tight titles**:
  - *Trunk rungs keep a lane from other arrows*: the arrows of a bundle join their
    trunk on the first ladder line clear of every other arrow (they lay 2 px from
    others in 1.4.0): 24 → 16 close parallel pairs and 243 → 236 crossings on the
    bundled examples.
  - *Flow-number badges*: a badge keeps 8 px from every box, sits nearer its own
    arrow than any other and clear of other arrows' heads and tails, lines up with
    its siblings off one face, may drift down a crowded arrow or sit on its own line
    as a last resort, and an arrow of 600 px or more carries a smaller second badge
    before its arrowhead.
  - *Tight containers*: a node an arrow enters from above needs only one port past
    the group's title, not its whole face, so the empty room left of a group's
    content under a long title is gone or much smaller (the old rule stays as a
    judged layout variant).
  - *Fan arrows*: `from` or `to` may list several nodes (`to: [orders, users,
    billing]`): one arrow fanning out to (or in from) all of them, drawn as a trunk
    with junction dots and a branch per node, its label and step badge said once; the
    listed nodes are levelled and laid out side by side with no container — the way
    to group related nodes without a box. Only one end may be a list.
  - *Rules doc*: [`docs/layout-rules.md`](docs/layout-rules.md) records every rule
    with its measured status, and the `--guide` texts describe the new behaviour.
- **v1.4.0 — layout rules pass** (research-backed rules in
  [`docs/layout-rules.md`](docs/layout-rules.md); measured on 45 fixtures, total
  crossings 284 → 243, fintech's arrows through foreign containers 8 → 0, game
  backend 41 → 19):
  - *Labels own their arrow*: a label sits in a band beside its own leg and nowhere
    near another's, branch labels at the source or the decision corner, clear of
    bends and arrowheads; a label with no room hangs off a thin leader line; the
    same label on three or more arrows of a fan is written once, on the middle one.
  - *Foreign containers are obstacles*: an arrow crosses a container neither end is
    in only along a public corridor (an arrow-free gutter running border to border)
    or a lane the layout reserved for it; a route that loops round the drawing or
    takes more than five bends is reported as a layout advisory.
  - *Layout variants, scored*: sinks and collectors may stand in a side column, long
    arrows get corridors between units and reserved lanes through the groups they
    pass, folded strips continue in the gutter — each tried and kept only when the
    routed plan measures better. A composite router keeps the structural plan and
    searches only the arrows it could not place.
  - *Hubs*: three or more arrows of one meaning between a group and a node share a
    trunk with junction dots (fan-in and fan-out); two arrows forking off one face
    turn on one line; past ten crossings lines hop over each other.
  - *Agents*: `--check` warns on scale (over 25 nodes or 1.5 arrows per node,
    naming the hubs and collectors to cut) and on a label repeated across the
    diagram; a render reports a `quality` object (`--format json`) or one
    `ℹ quality:` line with the ceilings the diagram exceeds.
- **v1.3.0 — tiles, clean connections, layout quality pass** (battle-tested on 16 new
  diagrams, easy to very complex, every diagram type):
  - *Every component is configurable*: per node `fill`, `text_color`, `font`,
    `font_size`, `stroke_width` and `shape` (`card`, `rounded`, `cylinder`, `ellipse`,
    `diamond`, `tile`, `icon`); per group `fill`, `text_color`, `font`, `font_size`,
    `stroke_width`, `line_style`; per edge `label_color`, `font`, `font_size`; all of
    them in `node_styles` / `edge_styles` presets too. States are pills.
  - *Custom icons*: an `icons:` map of name → SVG file or inline `<svg>` (or
    `icon: ./logo.svg` on a node) adds any mark the library lacks; it is drawn as a
    full-colour logo, as a tile badge, or as the node itself for a database.
  - *Arrows a lane apart, bends on shared lines*: a spreading pass runs on the
    finished routes — any two legs of different arrows running side by side closer
    than a lane are pushed a lane apart (an end leg by sliding its port along the
    face, a pitch from the face's other ports), then every leg snaps to the lane grid
    of the channel it runs in, so arrows turning in one gap turn on the same few
    lines. A leg that reached a port along its own face is lifted a clearance off it.
    The grid router charges an arrow for leaving its container by the side facing
    away from its target, and far more for cutting through a foreign container.
  - *Squarer pages*: a strip of tiers many times taller than wide folds into two or
    three columns (left to right the bands snake back), the tier width is chosen for
    the squarest page, and a rank gap holds only as many tracks as the deepest pile
    of turning arrows needs, not one per edge.
  - *Tight containers*: a group's box is refitted to where its items settled, its
    padding scales with the content's shorter side, a long title wraps onto two
    balanced lines (`group_title_wrap_chars`, 32), an item nothing enters from above
    takes the slot under the title, and the marks of a row of tiles sit on one line.
  - *Header band*: the title (now 20px bold), description and legend sit in a band
    above the drawing, legend right-aligned on the title row when it fits, with a
    rule (`title.rule_color`) between the band and the diagram — sequence diagrams
    too.
  - *Sequence theming*: notes take `kind: info | warning | error | success` (own
    colours under `sequence.note.kinds`, a leading mark), activation bars are filled
    in the participant's colour (`activation.fill: "@category"`), fragment tabs
    clear the bars. Tiers order their units so same-tier arrows run with the reading
    direction; a self-referencing table no longer breaks the layout.
  - *Round 7 fixes*: a label sits snug beside its own arrow or on it, never a lane
    away where it reads as orphaned; an unlabelled start/end dot is exactly its mark,
    so its arrow touches it; security is gold (red stays for errors); parallel legs
    are packed exactly, a lane apart (half a lane more over long runs), hopping
    over container borders instead of piling up against them; bends cost more.
  - *Round 9*: a group nothing feeds from above that is wired both ways with the tier
    it feeds (an analytics box reading one store and writing another) sits beside
    that tier instead of in a tier of its own across the main flow; on the healthcare
    fixture that took crossings from 30 to 18 and removed every foreign-container
    crossing.
  - *Round 8*: an arrow that continues a folded strip enters the next column's first
    node from above (a layout entry hint the routers honour); crossing another arrow
    right beside its port costs the grid router far more; badges on a short arrow
    may sit anywhere past the arrowhead and can step a little further out from a
    crossing; error edges are explicitly red; a zigzag route is swapped for a
    two-bend one whenever a clear corridor exists (`zigzags` in the spacing line).
  - *Labels and badges*: a label prefers the longest straight stretch of its own
    arrow, nearer the source; fragments in sequence diagrams start left of the
    outermost activation bar; an unlabelled start/end/choice marker has no caption.
  - *Help for agents*: `rdg --help` opens with the agent workflow and ten content
    rules; `rdg --guide rules` is the full set — what to include, name, label and
    leave out of an HLD, LLD/class, sequence, flowchart, state, ERD, pipeline or
    deployment diagram, with a self-check list. Twenty-six new fixtures of every type, up to 40 nodes (core banking, ride-hailing,
    healthcare records, ad-tech bidding, game backend, class models, sagas, OAuth
    device flow, state machines, schemas, pipelines, hybrid deployment) join the
    bundled examples.
  - *A second, structural router*: a channel router draws arrows the way a layered
    engine does — across the flow out of the source, along a track in the channel
    between two rows, down a lane in the gutter between two nodes, into the target's
    face at its middle (0, 2 or 4 bends), tracks ordered so legs cross least, lanes a
    pitch apart in the order their arrows carry on, a branch leaving a decision by its
    corner, a back edge looping round the side or running straight up (inheritance),
    never inside a container neither end is in. Every layered diagram is planned by
    both routers and the plan that measures better is kept (crossings first, then
    bends, hugs, steps, off-centre ports, foreign containers, length);
    `RDG_ROUTER=channels|ortho` forces one.
  - *Layout gutters grow with the arrows that drop through them*: the gap between two
    units on a tier (and between two items in a group's row) widens by a lane for
    every edge that has to pass through it — including arrows leaving a group from a
    node that is not on its bottom row — so lanes no longer pile up against a border
    or cut through a neighbouring container. A group's title is cleared by the whole
    mark an arrow enters, not just the box's centre.
  - *Routes*: a final simplification pass replaces a route by the simplest clear line
    between its ports (straight, L, Z, U or three bends) when that adds no crossing;
    running alongside a node's face or a container border costs the search per pixel
    (but not beside the route's own node); ports prefer the middle of a face at the
    price of length, decisions take arrows only at their corners; sharing a lane costs
    a quarter of what it did, so routes stop zigzagging to avoid each other and let the
    lane fan-out separate them instead. `RDG_DEBUG_SPACING=1` also reports off-centre
    faces and arrows through foreign containers.
  - *Components as tiles*: in an architecture diagram a service, client or gateway is a
    small square in its category colour with the category glyph and the caption under
    it, its language or product logo as a corner badge — colour says what kind, the
    glyph what it is, and no box is drawn around text. Flowcharts, states, tables and
    classes keep boxes; `diagram_type` is now inferred (`auto`) from the node types.
  - *Connections*: arrows meet a face at its midpoint unless another arrow is already
    there (a port a pixel off-centre no longer wins on length); lanes are 18px apart
    and ports 16px; steps under 24px are straightened where the line is clear.
  - *Padding*: cards get 28px of side padding and wrap at 300px, so text never touches
    or leaks past a border.
  - *Cycles break where the author expects*: a returning edge ("retry" back to "run
    tests") is the one reversed, never the forward step — the chart no longer puts a
    retry decision at the top. Class diagrams rank parents above children: inheritance
    and realization arrows point up.
  - *Tiers*: two groups wired both ways follow the direction with more edges; two
    groups fed by the same unit stay side by side across a light link (a replication
    arrow between regions); a group of unwired nodes becomes a landscape grid; tiers
    fill a 3:2 canvas instead of a one-group-per-row stack; a node fed from above is
    kept clear of its group's title; sources sit next to the first node they feed.
  - *Dense graphs* (more than 2 edges per node) fill a compact block of ranks instead of
    a chain or a force-directed tangle.
  - *Routing*: an arrow never cuts through a container it does not belong to; a crowded
    face spreads its ports before an arrow sets off against the flow; decision-branch
    labels stay next to the decision.
  - *Cards*: a table or class card is exactly as tall as its rows (no blank band);
    operations such as `+ process(txn: Transaction): Result` are never split at their
    first colon and get their own UML compartment; ER crow's feet fan onto the entity.
  - *Layout hints* when the automatic tiers are not what you meant: `same_rank:` lists,
    `rank:` on a node or group, `constraint: false` on an edge (`rdg --guide layout`).
  - *Schema*: `type: state`, `title: ""` for a caption-less start/end marker, `and:` /
    `else:` as a plain list of steps, every `--list-icons` key accepted by `icon:`.
- **Sequence diagrams, properly**: an ordered `sequence:` script with notes, fragments
  (`alt`/`else`, `opt`, `loop`, `par`/`and`, `critical`, `break`, `region`), dividers,
  participant groups, actors, automatic activation bars (a call that a reply answers
  activates the callee, and each `else`/`and` branch starts from the bars open before
  it), `create`/`destroy` lifecycles and autonumbering. Lifelines are spaced to fit the
  labels, notes and fragment headers between them.
- **Logos with halos, centred cards**: a node drawn as its logo gets an invisible circle
  around the logo that arrows start and end on; a card's icon sits inline before its
  title and the two are centred together. Long node lines wrap into balanced lines;
  long edge labels wrap onto two lines, and `--check` asks agents to split them.

- **Themes with meaning**: every colour, font, size, shape and arrow style comes from a
  YAML theme — nothing design-related is hardcoded. Five built-ins: `light` (default,
  flat and minimal), `dark`, `mono-light`, `mono-dark` (black & white) and `classic`.
  Colour encodes a node's *category* (frontend, backend, data, messaging, edge/cloud,
  security, external), and a legend can list them. Infra with an official logo —
  Postgres, Redis, Kafka, … — is drawn as the enlarged full-colour logo instead of a box.

- **Search-based arrow routing**: every edge is routed by an orthogonal A* search over
  node outlines and channel midlines that picks the faces itself (instead of guessing
  them first), weighing length, bends, crossings, shared lanes and group borders; edges
  are then re-routed with all others in place, and parallel segments are fanned out into
  evenly spaced lanes. Arrows touch the real outline of ellipses, cylinders and diamonds.
  `RDG_LEGACY_ROUTER=1` switches back to the previous heuristic router for comparison.
- **Tiered group layout**: groups are stacked in rows by the flow between them (groups
  that call each other share a row, pure sources sit right above what they call, overly
  wide rows wrap), then slid toward what they connect to — so arrows between tiers stay
  short and straight.
- **Label and badge placement**: edge labels are placed beside a clear straight stretch
  of their own arrow (wrapped onto two lines when that fits better), scored against every
  node, line, group title and other label; flow-number badges sit beside their arrow
  near its start instead of on it. Node labels read as a bold title plus smaller detail
  lines, and icons sit inside their shape.
- **Agent-friendly CLI**: unknown YAML keys are errors with a did-you-mean; `--check`
  validates without writing and lists every problem (bad ids, unknown types/styles/icons,
  a sequence message to a destroyed participant, a flow's structure: an end that leads
  on, a one-exit decision, a node no start reaches) with its YAML path; `--format json`
  reports results as one JSON object;
  `--guide <topic>` and `--list-icons` replace the old 27 KB help page.
- **Topology-dispatched layout**: `rdg` inspects each input graph (cyclicity, edge
  density, compound/nested group structure, connected components) and automatically
  picks between three layout frameworks — the Sugiyama layered layout (dense webs get
  it too, as a compact block of ranks), a Barnes-Hut force-directed engine (`--layout
  force`, or very large graphs), and an fCoSE-style compound spring embedder (`--layout
  fcose`; a disconnected graph stays layered, each component in its own ranks, side by
  side). `--layout auto` (the default) reports its choice
  on stderr; `--layout sugiyama|force|fcose` forces one explicitly. See
  [`crates/rdg-dispatch`](crates/rdg-dispatch) for the decision logic.
- **Self-review**: every render runs a deterministic geometry check (overlaps, edges
  cutting through nodes, an explicit size too small for its content, a lopsided canvas)
  and retries with wider spacing before writing anything; `--strict` turns unresolved
  anomalies into a non-zero exit code for CI/agent pipelines.
- **Consistent whitespace**: rank gaps, node gaps, group padding and the canvas margin
  scale with how connected a component is (arrows never shrink below a readable stub,
  parallel edges get their own lanes, a hub's faces are sized to hold its ports), and the
  configured margin holds on all four sides of everything drawn.
- **Polish pass**: the last stage reviews the routed diagram for small imperfections — an
  arrow with a needless micro-jog, an avoidable crossing, two edges drawn on top of each
  other — and fixes each with a small guarded adjustment (sliding a port along its face,
  swapping two edges' ports, moving one edge to another face). A fix is kept only if it
  breaks no rule (no node hit, no extra bend, no shorter arrow) and strictly improves the
  diagram, so the pass is deterministic and idempotent; nodes are never moved. It also
  snaps geometry to whole pixels so draw.io draws exactly what was routed. `--no-polish`
  turns it off; `RDG_DEBUG_POLISH=1` prints every adjustment.
- **Real brand logos**: ~60 languages/clouds/databases/frameworks now use vendored
  [Simple Icons](https://simpleicons.org) artwork (CC0) instead of hand-drawn
  approximations — see [`crates/rdg-icons/assets/THIRD_PARTY_LICENSES.md`](crates/rdg-icons/assets/THIRD_PARTY_LICENSES.md).
- **Flow numbering**: `numbered: true` puts a sequence badge (①②③…) on each edge in
  declaration order, so a reader can trace the flow.
- **Reusable style presets**: define a named `node_styles`/`edge_styles` preset once,
  reference it from any node/edge via `class:` instead of repeating the same overrides.
- **Chain straightening**: a lightweight coordinate-alignment pass keeps simple chains
  vertically/horizontally aligned instead of zigzagging, and centers a node over its
  children's span.
- **More granular control**: per-node `color`/`width`/`height`/`provider`/`link`
  overrides, a draw.io-only `style_extra` raw-style escape hatch, and `canvas`/`spacing`
  config objects for margin and gap tuning.

---

## Architecture

### High-Level Design

![HLD diagram](docs/hld.svg)

> Source: [`docs/hld.yaml`](docs/hld.yaml) — generated with `rdg --input docs/hld.yaml --output docs/hld.svg`

**Pipeline:**

```
LLM / Agent
    │  emits token-efficient YAML
    ▼
rdg CLI (--input / stdin)
    │
    ├─► Schema Parser    (serde_yaml → DiagramPayload)
    ├─► Graph Builder    (petgraph StableDiGraph + FAS cycle breaking)
    ├─► Layout Engine    (deterministic layered layout: topological ranking,
    │                     barycentric crossing minimisation, compound group grid)
    └─► Renderer (shared style/routing core + two backends)
            ├─► draw.io XML  (.drawio)
            └─► SVG          (.svg)
```

### Low-Level Design

![LLD diagram](docs/lld.svg)

> Source: [`docs/lld.yaml`](docs/lld.yaml) — generated with `rdg --input docs/lld.yaml --output docs/lld.svg`

**Crate breakdown** (`rdg` is a Cargo workspace, `crates/*`):

| Crate | Responsibility |
|---|---|
| `rdg-schema` | `serde` structs for YAML input: `DiagramPayload`, `NodeDef`, `EdgeDef` |
| `rdg-graph` | Build `StableDiGraph<NodeData, EdgeData>`; Eades–Lin–Smyth greedy Feedback Arc Set cycle-breaker |
| `rdg-layout` | Deterministic layered layout: topological ranking, barycentric crossing minimisation, compound 2D group grid placement |
| `rdg-icons` | Built-in flat vector icons for languages/databases; language & DB engine detection heuristics |
| `rdg-render-core` | Style/typography/routing shared by both render backends, so they can't drift apart on what a node type or edge style means |
| `rdg-render-drawio` | draw.io (`mxfile`) XML backend |
| `rdg-render-svg` | SVG backend |
| `rdg-cli` | The `rdg` binary: CLI parsing, I/O, ties the pipeline together |

---

## Installation

### Prerequisites

- [Rust](https://rustup.rs) 1.85 or later
- Cargo (bundled with Rust)

### Build from source

```bash
git clone https://github.com/rg12301/rdg.git
cd rdg
cargo build --release
```

The binary is at `target/release/rdg`. Copy it anywhere on your `$PATH`:

```bash
# macOS / Linux
sudo cp target/release/rdg /usr/local/bin/rdg

# Or without sudo, into your home bin:
cp target/release/rdg ~/.local/bin/rdg
```

### Download precompiled binary

**Recommended:** grab a precompiled binary for your platform from the [latest release](https://github.com/rg12301/rdg/releases):

- **macOS**: `rdg-macos-x86_64` (Intel) or `rdg-macos-aarch64` (Apple Silicon)
- **Linux**: `rdg-linux-x86_64` (glibc, x86_64) or `rdg-linux-aarch64` (ARM64)
- **Windows**: `rdg-windows-x86_64.exe`

Unzip/untar and place the binary on your `$PATH`:

```bash
# macOS / Linux example:
tar xzf rdg-macos-aarch64.tar.gz
sudo mv rdg /usr/local/bin/

# Or without sudo:
mv rdg ~/.local/bin/
```

### Verify installation

```bash
rdg --version
# rdg 1.2.1

rdg --help
# Prints the full LLM-friendly usage guide
```

---

## Usage

### Input schema (YAML)

```yaml
diagram_type: flowchart        # required — logical category
theme: light                   # optional — built-in name, or a mapping that overrides one
legend: true                   # optional — list the colour categories used
numbered: true                 # optional — step badges on the edges
fold: auto                     # optional — long tb chains: auto (judged) | straight | fold
groups:                        # optional — visual containers, nestable
  - id: g1
    label: "Ingestion Tier"
    nodes: [n1, g2]            # node ids, and group ids to nest (or `parent:` on the inner one)
  - id: g2
    label: "Storage"
    nodes: [n2]
nodes:
  - id: n1                     # required — unique, short, no spaces
    title: "api-gateway"       # bold heading, drawn exactly as written
    subtitle: "v2.4"           # optional muted line; `description:` for longer text
    type: gateway              # optional — picks category, shape and glyph
  - id: n2
    label: "orders"
    type: database
    db_type: postgres          # official logo; database-like types render as the logo
    display: card              # optional — force a card instead of the logo
edges:
  - from: n1                   # source node id
    to: n2                     # target node id
    label: "SQL queries"       # optional edge label
    from_label: "1"            # optional — small text at the `from` end (multiplicity, role)
    to_label: "0..*"           # optional — the same at the `to` end
    edge_style: data           # optional: flow | async | data | auth | error | bidirectional | ...
    step: 2a                   # optional — badge text; branches 2a / 2b / 2.1, later edges continue at 3
```

`label: "API Gateway\nv2.4"` is a shorthand for `title` + details (first line bold, later
lines muted); use the explicit fields when the name itself is long or hyphenated.

### Theming

Run `rdg --list-themes`, `rdg --print-theme light` (the full, commented YAML) and
`rdg --guide theming`. Pick a theme with `theme:` in the YAML or `--theme <name|file.yaml>`
(the CLI wins). A theme file can `extends: dark` and override only what it changes;
a `theme:` *mapping* in the diagram YAML is deep-merged over the chosen theme:

```yaml
theme:
  extends: dark
  font: {family: "Inter, sans-serif"}
  categories:
    database: {stroke: "#22c55e"}
  edge_styles:
    async: {dash: "2 2"}
```

**Colour = meaning.** A node's colour is its category, taken from `category:` or its
`type` (via the theme's `type_categories`) — and nothing else: containers are drawn
neutral so they never compete with the nodes inside them, category glyphs are left out
of colour themes (the colour already says it; black-and-white themes use the glyphs
instead), and a legend explains the colours whenever there are at least two (in an
architecture diagram it also names the plain arrow, "Call / request", before the styled
ones; black-and-white themes draw each category's glyph in its swatch). A
hand-picked `color:` on a node, group or edge still works, but `rdg --check` warns,
because it breaks the code. Every diagram type — architecture, flowchart, ER, class,
state, sequence — is coloured by the same rules unless the YAML customises it:

| Category | Default types | Light theme stroke |
|---|---|---|
| `frontend` | client, user, person, browser, frontend | blue `#2563eb` |
| `backend` | service, server, backend, function, lambda | green `#059669` |
| `database` | database, db, storage, table, cache, redis | violet `#7c3aed` |
| `messagebus` | queue, broker, bus | orange `#ea580c` |
| `cloud` | proxy, gateway, api, cdn, load_balancer, lb, dns, nat | teal `#0891b2` |
| `security` | auth, firewall | red `#dc2626` |
| `external` | external, third_party | slate `#64748b` |
| `neutral` | anything else | grey `#94a3b8` |

Edge styles also carry meaning: `async` is dashed in the messaging colour with an open
head, `data` is thicker in the data colour and `stream` long-dashed in it, `auth` and `error`/`fallback` use
the security colour; ER (`one_to_many`, …) and UML (`association`, `inheritance`,
`composition`, …) ends are built in; in a class diagram an edge with no style is a
navigable association (`directed_association`, an open head). Shapes (`database` → cylinder, `decision` → diamond), icon sizes,
which types render as a bare logo (`icon.node_types`), the icon style (`color` or
`mono`) and every font size and colour live in the theme too. An edge label without its
own `label_color` is darkened or lightened until it reads at 4.5:1 (WCAG AA); its line keeps its colour.

State machines' UML pseudo-states are built-in markers in the theme's ink: `start`,
`end`, `choice`, `junction` (a small dot), `history` (H), `deep_history` (H*),
`terminate` (a cross), and `fork` / `join` (`sync`, `synchronization`, `bar`), a
synchronisation bar across the flow with its label, if any, beside its end.

Brand logos are the full-colour [devicon](https://devicon.dev) set (MIT); see
[`crates/rdg-icons/assets/THIRD_PARTY_LICENSES.md`](crates/rdg-icons/assets/THIRD_PARTY_LICENSES.md).

### Sequence diagrams

```yaml
title: Checkout
numbered: true
participants:
  - {id: user, label: Shopper, type: actor}
  - {id: web, label: Web App, type: client}
  - {id: api, label: Orders API, type: service}
  - {id: db, label: orders, type: database, db_type: postgres}
groups:
  - {id: backend, label: Backend, nodes: [api, db]}
sequence:
  - {from: user, to: web, label: "place order"}
  - {from: web, to: api, label: "POST /orders"}
  - {note: "idempotency key checked", right_of: api}
  - alt: "in stock"
    steps:
      - {from: api, to: db, label: "INSERT order"}
      - {from: db, to: api, label: "id", style: reply}
      - {from: api, to: web, label: "201 Created", style: reply}
    else:
      label: "out of stock"
      steps:
        - {from: api, to: web, label: "409 Conflict", style: reply}
  - divider: "later"
  - loop: "every 30s"
    steps:
      - {from: web, to: api, label: "GET /orders/:id"}
```

Each step is one of: a message (`from`, `to`, `label`, `style: flow|reply|async`,
`activate`, `deactivate`, `create`, `destroy`), a note (`note` + `over`/`left_of`/
`right_of`), a fragment (`alt`, `opt`, `loop`, `par`, `critical`, `break`, `region`
with nested `steps`, plus `else` / `and` branches) or a `divider`. Activation bars are
automatic: a call opens one on the receiver when a reply answers it (each reply answers
the latest unanswered call between the two), and each `else` / `and` branch starts from
the bars open before the fragment. Colours and spacing live in the theme's `sequence:`
section; its `message_styles` override, in sequence diagrams, the fields they set of the
edge style of the same name (`async: {dash: null}` makes an async message a solid line,
as in UML, where a dashed line is a reply; its colour still comes from `edge_styles.async`),
and a diagram whose lifelines are over 800 px long repeats each participant's head under
its lifeline (the section's `foot_heads`: `true` always, `false` never).
`rdg --guide sequence` has the details;
[`examples/login_sequence/login_sequence.yaml`](examples/login_sequence/login_sequence.yaml) uses every feature.

### CLI flags

```
rdg [OPTIONS] [INPUT]

  -i, --input <FILE>         YAML input (omit or - for stdin)
  -o, --output <FILE>        Output; extension picks the format (.drawio | .svg) [default: output.drawio]
      --check                Validate only: list every error/warning, write nothing
      --format <text|json>   Diagnostics as text on stderr, or one JSON object on stdout
      --guide [TOPIC]        A kind (flowchart, sequence, gantt, ...), a feature (schema, nodes, edges, groups,
                             styles, theming, typography, layout, interactive, output, rules) or all; no topic lists them
      --list-icons           Every icon key for icon:/language:/db_type:
      --example [KIND]       A minimal valid YAML of a kind or feature; no name: a long commented template
      --schema               JSON Schema of the YAML format
  -l, --layout <LAYOUT>      auto | sugiyama | force | fcose [default: auto]
  -t, --theme <NAME|FILE>    light | dark | mono-light | mono-dark | classic, or a theme YAML
      --list-themes          Built-in themes, one per line
      --print-theme <NAME>   Print a theme's full YAML (a starting point for your own)
      --direction <DIR>      tb | lr [default: tb]
      --rank-spacing <PX>    Gap between ranks (default: proportional to node size)
      --node-spacing <PX>    Gap between neighbouring nodes (default: proportional)
      --strict               Exit 1 if layout anomalies remain (the file is still written)
      --no-polish            Skip the final polish pass
      --svg-engine <ENGINE>  auto | drawio | native [default: auto]
      --interactive          SVG: hover/click highlight + tooltips (as `interactive: true`)
      --design-config <FILE> Design-token overrides (spacing unit, font size, thresholds)
```

### Examples

```bash
# Minimal — read from stdin, write draw.io
rdg --output architecture.drawio << 'EOF'
diagram_type: flowchart
nodes:
  - id: n1
    label: "Client"
    type: client
  - id: n2
    label: "API"
    type: proxy
  - id: n3
    label: "DB"
    type: database
edges:
  - from: n1
    to: n2
    label: "HTTPS"
  - from: n2
    to: n3
    label: "SQL"
EOF

# From file → SVG with custom spacing
rdg --input diagram.yaml --output diagram.svg --rank-spacing 80 --node-spacing 50

# Pipe from LLM output → draw.io → open in browser
cat llm_output.yaml | rdg -o diagram.drawio && open diagram.drawio
```

### Output formats

| Extension | Format | Open with |
|---|---|---|
| `.drawio` | Uncompressed mxfile XML | [draw.io desktop](https://github.com/jgraph/drawio-desktop), [diagrams.net](https://app.diagrams.net) |
| `.svg` | Scalable Vector Graphics | Any browser, embed in Markdown / HTML |

---

## For LLM Agents

`rdg --help` is written for agents: the workflow, every diagram and chart kind, a
minimal YAML example, the canonical keys, node types and edge styles, and which
`--guide` page has what. `rdg --guide <kind>` is one short page per kind (and per
feature: `schema`, `nodes`, `edges`, `groups`, `styles`, `theming`, `layout`,
`interactive`, `output`), with a minimal example that `rdg --example <kind>` prints on
its own. Mistakes fail loudly instead of rendering something wrong: an unknown key, a
typo'd node id or an undefined preset is an error naming its YAML path and the key,
id or value to write, and `--format json` makes that machine-readable:

```
$ rdg --check --format json -i diagram.yaml
{"ok":false,"diagram_type":"architecture","output":null,"layout":null,
 "errors":[{"path":"edges[3].to","message":"unknown node id `auth_svc`","hint":"did you mean `auth_api`?"}],
 "warnings":[{"path":"nodes[1].type","message":"unknown node type `servce` renders as a plain card","hint":"did you mean `service`?"}],
 "anomalies":[]}
```

A render adds an `advisories` list (layout problems that only less content can fix,
such as a detour round the drawing) and a `quality` object: edge count, crossings, bends, worst route, close
parallels, foreign crossings, crossings at ports, detours and floating labels, with
an `exceeded` list naming the ceilings a readable diagram keeps and this one does
not. An agent that sees `exceeded` non-empty should simplify the content (fewer
arrows, a split diagram) before reaching for layout hints.

`rdg --guide rules` is the content guide an agent should read before writing a
diagram: scope (8-25 nodes, split beyond that), naming, edge labels, grouping,
declaration order, and per-type rules for HLD, LLD/class, sequence, flowchart, state,
ERD, pipeline and deployment diagrams, ending in a self-check list.

**Recommended system prompt addition:**

```
You have access to the `rdg` CLI. To draw a diagram or chart, read `rdg --help` once
and `rdg --guide <kind>` for the kind you need, write it as rdg YAML (start from
`rdg --example <kind>`), then run
  rdg --check --format json -i diagram.yaml     # fix every error and warning it lists
  rdg -i diagram.yaml -o diagram.svg            # or .drawio for editing
Never compute coordinates or write draw.io XML/SVG yourself.
```

---

## Generating the design diagrams

The HLD and LLD for this project were generated using `rdg` itself:

```bash
# High-Level Design
rdg --input docs/hld.yaml --output docs/hld.drawio
rdg --input docs/hld.yaml --output docs/hld.svg

# Low-Level Design
rdg --input docs/lld.yaml --output docs/lld.drawio --rank-spacing 90 --node-spacing 60
rdg --input docs/lld.yaml --output docs/lld.svg    --rank-spacing 90 --node-spacing 60
```

---

## Project structure

A Cargo workspace of nine crates under `crates/`, dependencies pointing inward:

```
crates/
├── rdg-schema          # YAML payload types and parsing (serde)
├── rdg-graph           # petgraph construction, Feedback Arc Set cycle breaking
├── rdg-dispatch        # picks a layout and router from the graph's shape
├── rdg-layout          # Sugiyama layers, compound group placement, sequence layout,
│                       #   design tokens; `switches.rs` lists every `RDG_*` env switch
├── rdg-icons           # built-in and custom SVG icons
├── rdg-render-core     # what both backends share: themes, typography, edge routing,
│                       #   frames, labels, the review that scores a plan
├── rdg-render-drawio   # draw.io (mxfile) XML backend
├── rdg-render-svg      # SVG backend
└── rdg-cli             # the `rdg` binary (clap), validation, guides
docs/                   # hld/lld/architecture inputs and their rendered outputs
examples/<name>/        # one YAML plus its .drawio and .svg per example
```

---

## Running tests

```bash
cargo test --workspace
# or, faster: cargo nextest run --workspace
```

Debug and A/B switches (`RDG_DEBUG_<TOPIC>=1`, `RDG_ROUTER=...`, `RDG_LEGACY_ROUTER=1`, `RDG_THREADS=<n>`, ...) are
all read in `crates/rdg-layout/src/switches.rs`, which documents each one.

---

## Dependencies

| Crate | Version | Purpose |
|---|---|---|
| `clap` | 4.6 | CLI argument parsing with derive macros |
| `serde` + `serde_yaml` | 1 / 0.9 | YAML deserialization into typed structs |
| `petgraph` | 0.6 | `StableDiGraph` — stable node indices for layout |
| `layout-rs` | 0.1 | Sugiyama hierarchical layout engine |
| `quick-xml` | 0.36 | Low-overhead XML writer for mxfile + SVG |
| `anyhow` | 1 | Application error handling |
| `thiserror` | 2 | Typed library error definitions |

---

## License

MIT © rdg contributors
