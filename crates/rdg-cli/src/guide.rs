//! Help text: the short `--help` an agent reads first, and the `--guide <topic>` pages
//! it can pull for detail. Kept plain (no box-drawing art) and factual — every field,
//! type and style named here is one the parser and renderers actually accept, and
//! `rdg --check` enforces the same rules.

use clap::ValueEnum;

/// `rdg --help`: everything needed for a typical diagram, in one screen.
pub const LONG_ABOUT: &str = "\
rdg compiles a YAML description of a diagram (nodes, edges, groups) into a laid-out
draw.io (.drawio) or SVG (.svg) file. You describe WHAT to draw; rdg decides WHERE:
positions, sizes, arrow routes, label and badge placement. Never write coordinates.
This help is written for an LLM agent: read it once in full, then follow WORKFLOW.

WORKFLOW (agent)
  1. Decide the diagram type and read its rules:  rdg --guide rules
     (what to include, how to name and label, how many nodes/groups, what to leave
     out — for HLD, LLD/class, sequence, flowchart, state, ERD, pipeline, deployment).
  2. Write the YAML (template: rdg --example; every field: rdg --guide schema).
  3. Validate:  rdg --check -i diagram.yaml --format json
     Fix every error (the `hint` names the right key or id) and every warning.
  4. Render:    rdg -i diagram.yaml -o diagram.svg      (or .drawio for editing)
     Read stderr / the JSON: `anomalies`, `quality.exceeded` (crossings over
     half the edge count, bends over two per edge, a route over five bends, a
     detour, a floating label), layout advisories, the scale warning and
     \"cycles were broken\" are content problems first (too many edges, a hub
     with eight arrows, a back-reference, long labels) — simplify before
     adding layout hints.
  5. Look at the output when you can (render .svg to .png). If it is cramped or
     tangled: fewer edges, shorter labels, split the diagram, then hints (LAYOUT).

MINIMAL YAML
  title: \"Checkout Service\"              # optional banner; `description:` adds a subtitle
  direction: tb                          # tb (top-to-bottom, default) | lr
  numbered: true                         # optional: number edges 1,2,3… in declaration order
  groups:                                # optional containers; a group id in `nodes` nests it
    - {id: platform, label: \"Platform\", nodes: [core, gateway]}
    - {id: core, label: \"Core Services\", nodes: [api, db]}
  nodes:
    - id: api                            # required, unique, no spaces
      title: \"order-api-service\"        # bold heading, drawn as written (never split)
      subtitle: \"REST · Port 8080\"       # muted line under it; `description:` for more
      type: service                      # see NODE TYPES
      technology: \"Axum\"                 # shown as [Axum]
      language: rust                     # icon (see `rdg --list-icons`)
    - {id: db, label: \"orders\", type: database, db_type: postgres}
    - {id: gateway, label: \"Gateway\", type: proxy}
  edges:
    - {from: gateway, to: api}
    - {from: api, to: db, label: \"SQL\", edge_style: data, step: 2a}   # branches: 2a, 2b, 2.1

TEN RULES (the rest: rdg --guide rules)
  1. One question per diagram; 8-25 nodes; split anything bigger.
  2. Titles are real names written whole; role/technology in subtitle; prose in
     description (≤ 2 lines) or metadata (not drawn).
  3. `type` says what a node is and sets its colour; never `color:` to tell nodes apart.
  4. Every edge points from caller to callee / writer to store; label with protocol
     or action, ≤ 22 chars per line, ≤ 2 lines; edge_style for meaning (async, data,
     reply, error).
  5. Group by one criterion (domain, tier, boundary); 3-7 groups, ≤ 2 levels deep,
     ≥ 2 members each, titles ≤ 32 chars.
  6. Declare in reading order: triggers/clients first, then services, then stores
     and third parties; the returning edge of a cycle goes last.
  7. `numbered: true` only for one walkthrough (≤ 20 steps; 3a/3b for branches).
  8. Sequence: 3-8 participants in first-use order; one-line messages; fragments
     only for real control flow; replies as `style: reply`.
  9. Class/ERD: inheritance child → parent (drawn upward); 2-6 fields per class;
     multiplicity at an association's ends (from_label, to_label).
 10. No hints unless the picture is wrong: same_rank, rank, constraint: false, lr.

NODE FIELDS   id, title, subtitle, description (or the `label` shorthand), type, category,
              display (card|icon), technology, language, db_type, icon, provider (aws|gcp),
              metadata (tooltip), fields (table rows / class members), color, width, height,
              link, class (a node_styles preset), style_extra (raw draw.io style),
              rank (layout hint: pin to a tier),
              appearance: fill, text_color, font, font_size, stroke_width, shape
EDGE FIELDS   from, to (a node id, or on ONE end a list: `to: [a, b, c]` is one arrow
              fanning out to all three, drawn as a trunk with a branch per node, the
              nodes side by side with no box; `from: [a, b]` fans in), label,
              from_label / to_label (small text at that end: a multiplicity, a role),
              edge_style, color, width, line_style (solid|dashed|dotted),
              label_color, font, font_size, head, tail,
              source_port / target_port (top|bottom|left|right),
              step (3, or a branch: 3a, 3b, 3.1), constraint (false: the edge is drawn
              but does not push its target down a rank), class (an edge_styles preset),
              style_extra
TOP LEVEL     title, description, diagram_type, direction, fold, theme, legend, numbered,
              interactive (SVG: true, or {highlight, tooltips, flow, steps}),
              icons (name: svg file or inline <svg>), groups (id, label, nodes: node or
              group ids, parent, rank, fill, text_color, font, font_size, stroke_width,
              line_style), nodes, edges, same_rank (lists of ids to draw side by side),
              node_styles, edge_styles, canvas {margin, background},
              spacing {rank, node, group_gap_x, group_gap_y}
Unknown keys are errors (with a did-you-mean), so a typo can't silently drop a field.

NODE TYPES    service|server|backend  proxy|gateway|api  database|db|storage (cylinder)
              table|entity|record (cylinder)  queue|broker|bus (ellipse)  cache|redis
              function|lambda|faas  client|user|browser  decision|condition (diamond)
              start  end  choice  state  class|interface|abstract_class|struct|enum
              fork|join|sync|synchronization|bar (a bar)  junction
              history|shallow_history|h  deep_history|history_deep|h*  terminate
              participant|actor   Anything else renders as a neutral card (--check warns).
EDGE STYLES   flow (default)  async  sync|call  reply|return  data  stream  error|fallback
              bidirectional  one_to_many  many_to_many  one_to_one  zero_to_many
              one_to_zero_or_one
              inheritance  realization  composition  aggregation  dependency
              association|assoc  directed_association|navigable

DIAGRAM TYPES architecture (default) | flowchart | sequence | erd | class | state
SEQUENCE      `participants:` + an ordered `sequence:` of messages, notes, fragments
              (alt/else, opt, loop, par/and, critical, break, region) and dividers;
              activations, create/destroy and numbering are automatic or per message.
              See `rdg --guide sequence`.

COLOUR = MEANING  Every node has a category (from its type, or `category:`): frontend,
              backend, database, messagebus, cloud, security, external, neutral. The
              category alone sets its colour; edge styles reuse them (async = messaging
              hue, data = database hue, error/auth = security hue), and a legend
              explains them. Containers stay neutral. Infra with a logo (postgres,
              redis, kafka, …) is drawn as its logo; `display: card` keeps a box.
THEMES        --theme light|dark|mono-light|mono-dark|classic, or a theme YAML file.
              `rdg --guide theming` explains overriding any colour/font/size.

NODE TEXT     `title` (the name, bold, never split — write service names whole, e.g.
              \"payments-bank-connector-service\"), `subtitle` (one short muted line),
              `description` (muted, wrapped for you). `label` is a shorthand whose
              first line is the title and later lines are details.
LABEL TIPS    Edge labels: ≤ ~22 characters per line, ≤ 2 lines; name the protocol or
              action (\"gRPC\", \"publish order\"). Good: \"Verify Credentials\\n& User State\".
              Group titles longer than 32 characters are wrapped onto two lines.
NESTING       A group inside a group: list its id in the outer group's `nodes` (or set
              `parent:`). Each container is sized around everything inside it.
BRANCHES      With `numbered: true`, `step: 3a` / `3b` (or `3.1`, `3.2`) marks parallel
              or alternative paths; unnumbered edges continue after the last step.

OUTPUT        A header band holds the title (bold), description and legend above a
              rule; the drawing starts below it. The picture is laid out to read
              squarely (tiers wrap, long top-to-bottom chains fold into columns);
              groups are tight around their content; arrows keep a lane apart, meet
              boxes at their middle, run with the flow, never along a border and
              never through a container neither end is in; three or more arrows of
              one meaning between a group and a node share a trunk (junction dots);
              two arrows forking off one face turn on one line; a label sits by its
              own arrow or hangs off a thin leader; a step badge sits by its arrow's
              start, with a second before the head of a long arrow; past ten
              crossings lines hop over each other.
EXIT CODES    0 written (warnings may be printed)   1 invalid input or failure
              With --strict, also 1 when layout anomalies remain.

MORE          rdg --guide <rules|schema|nodes|edges|groups|styles|theming|sequence|
                           typography|layout|output|charts|all>
              rdg --example   rdg --schema (JSON Schema)   rdg --list-icons
";

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    /// What makes a good HLD, LLD, sequence, flowchart, state, ERD or pipeline diagram: read before writing YAML.
    Rules,
    /// Every field, with aliases.
    Schema,
    /// Node types, shapes, icons, sizing.
    Nodes,
    /// Edge styles, arrows, numbering, port hints.
    Edges,
    /// Groups/containers and how they are arranged.
    Groups,
    /// Reusable node_styles / edge_styles presets.
    Styles,
    /// Themes: built-ins, overriding colours/fonts/sizes, custom theme files.
    Theming,
    /// Sequence diagrams: messages, activations, notes, fragments, groups.
    Sequence,
    /// Inline formatting in labels.
    Typography,
    /// Layout engines, routing, spacing, self-review.
    Layout,
    /// Output formats, --format json, exit codes.
    Output,
    /// Data charts (bar/column, line, area, pie, donut, mindmap, gantt, timeline, sankey, heatmap, treemap, scatter/bubble, quadrant, tree, gitgraph, venn, radar, histogram, waterfall, funnel, kanban, journey): the schema and what makes a chart read well.
    Charts,
    /// All of the above.
    All,
}

const RULES: &str = "\
RULES FOR GOOD TECHNICAL DIAGRAMS (read before writing YAML; rdg enforces the
layout, you control the content — these rules are about the content)

GENERAL (every diagram type)
  Scope   One diagram answers one question. 8-25 nodes reads well; above ~35 split
          it (one overview with groups as single nodes, then one diagram per group).
          Do not draw every edge: show the ones a reader needs to follow the story.
  Names   Node titles are the real names (service, table, class, queue) written
          whole: \"payments-bank-connector-service\", not \"Payments Bank\\nConnector\".
          Put role or technology in `subtitle` / `technology`, prose in `description`
          (1-2 short lines) or `metadata` (a tooltip, not drawn).
  Types   Pick the `type` that matches the thing (service, gateway, database, queue,
          cache, client, external, decision, …): type sets colour and glyph, and the
          legend explains them. Never set `color:` to tell nodes apart; set
          `category:` when no type fits.
  Edges   Every edge has a direction that means something (calls, reads/writes,
          publishes, inherits). Label it with the protocol or action, ≤ 22 characters
          per line, at most 2 lines (\"gRPC\", \"publish OrderPaid\", \"SQL\\nread replica\").
          Use `edge_style` for meaning: async for events/queues, data for reads and
          writes, reply for returns, error for failure paths. Do not label the obvious.
  Groups  Group by one criterion per diagram (domain, tier, deployment boundary,
          namespace) — 3-7 groups; nest at most two deep. Short titles (≤ 32
          characters). A group needs ≥ 2 members; an empty group is dropped.
  Flow    Declare nodes and edges in reading order: sources first (clients, triggers),
          then what they call, then stores and third parties. The layout follows
          declaration order on ties, cycles are broken at the edge that returns, so a
          back-reference declared last is the one drawn against the flow.
  Numbers `numbered: true` only for a walkthrough of one request/path; number ≤ 20
          steps; use `step: 3a` / `3b` for parallel branches. Do not number a
          structural diagram (ERD, class, deployment).
  Hints   Prefer no hints. Use `same_rank` to put peers side by side, `rank` to pin a
          tier, `constraint: false` on an edge that must not pull its target down
          (monitoring, back-references, cross-cutting arrows), `direction: lr` for
          pipelines and sequences of stages.

HLD / ARCHITECTURE (diagram_type: architecture — the default)
  - Tiers top to bottom: clients → edge (CDN, WAF, gateway, auth) → services (grouped
    by domain) → messaging → data stores → third parties / observability at the side.
    Left to right only for pipelines (ingest → process → store → serve).
  - One node per deployable component; replicas are one node (say \"x3\" in subtitle).
    Infra with a logo: `db_type: postgres|redis|kafka|...` draws the logo.
  - Edges: synchronous calls plain, events `edge_style: async`, persistence
    `edge_style: data`. Point an arrow from the caller to the callee; a reply is not
    an edge. Each service → ≤ 3-4 outgoing edges; more means the diagram is a map,
    not a design — split it.
  - Cross-cutting concerns (observability, auth, config) get their own group at the
    edge of the diagram with `constraint: false` edges, or are left out.
  - A good HLD: 12-30 nodes, 3-6 groups, 15-45 edges, labels on the edges that
    carry a protocol or payload, a title and one-line description.

LLD / CLASS (diagram_type: class)
  - `type: class | interface | abstract_class | struct | enum`; `fields:` is the list
    of members in UML notation (\"+ send(msg: Message): Result\", \"- id: UUID\",
    \"# retries: int\"). 2-6 fields per class: the ones that explain the design.
    An operation has its `(` before any `:`; `cb: Fn(i32)` is an attribute. An
    `enum` (or `enumeration`) lists its literals as bare names (\"PENDING\").
  - Relations: `association` (a plain line), `directed_association` (navigable one
    way: open head; an edge with no style draws so in a class diagram),
    `inheritance` (child → parent), `realization` (class → interface),
    `composition` (owner → part, part cannot live alone), `aggregation` (owner →
    part), `dependency` (user → used), `one_to_many` etc. for data models.
    Inheritance points UP: declare the child → parent edge and rdg draws parents on
    top. Put multiplicities and roles at the ends: `from_label: \"1\"`,
    `to_label: \"0..* orders\"`, drawn beside the line near each class.
  - One inheritance tree per diagram plus its collaborators; 8-20 classes.
  - No getters/setters, no framework base classes, no utility classes.

SEQUENCE (participants + sequence)
  - 3-8 participants, left to right in the order they are first used: actor, UI,
    API, services, stores, external. `type: actor` for people.
  - 10-30 messages; each label is one short line (verb + object or an API call:
    \"POST /orders\", \"authorize(amount)\"). Replies `style: reply` with the result
    (\"201 Created\", \"order_id\"); async events `style: async`.
  - Fragments for control flow only: alt (branches with guards), opt, loop (with a
    bound), par, break, critical. Nest ≤ 2 deep. Notes for invariants and
    idempotency keys, not for narration. Use `divider:` between phases.
  - Activations are automatic (call + reply); set `activate:` only to correct them.

FLOWCHART (diagram_type: flowchart)
  - `type: start` / `end` for the terminals (label them: \"Push to main\", \"Released\"),
    `decision` for a question (label it as a question), everything else a step.
  - A decision has 2-3 outgoing edges labelled with the answers (\"yes\" / \"no\",
    \"[authorized]\"). The main path goes straight down; exceptions branch sideways.
  - `numbered: true` with `step:` branches (3a, 3b) to narrate; ≤ 25 steps.
  - Loops: the edge back to an earlier step is drawn against the flow — declare it
    last and label it (\"retry\", \"< 3 attempts\").
  - --check warns on a flow that makes no sense: an end with an arrow out, an arrow
    into a start, a decision with one exit or two exits saying the same answer, a
    fork with one branch or a join with one arrival, a node no start reaches, a step
    nothing leaves. The same holds for state machines.

STATE MACHINE (diagram_type: state)
  - `type: start` (unlabelled or with the entry event), `state` for every state,
    `choice` for a guard split, `end` for terminals. Transition labels are
    \"event [guard] / action\", short. 6-15 states; one diagram per entity.
  - Concurrency: `fork` splits one transition into parallel regions and `join`
    merges them; both draw as a short thick bar across the flow, a label (a name or
    `{joinSpec = ...}`) printed beside the bar's end. `junction` (a small dot) merges
    or splits plain transitions; `history` (H) and `deep_history` (H*) re-enter a
    group's last state; `terminate` (a cross) ends the machine.
  - The happy path is declared first so it runs down the middle; cancellations and
    error states branch off; a terminal state shared by several paths is fine.

ERD (diagram_type: erd)
  - `type: table` with `fields:` of \"name TYPE [PK|FK]\" rows; 6-15 tables; name
    tables as in the schema. Edges `edge_style: one_to_many | many_to_many |
    one_to_one | zero_to_many | one_to_zero_or_one` from parent to child,
    labelled with the verb (\"publishes\", \"holds\") when it adds meaning.
  - Each end states a minimum and a maximum, the maximum at the table: `||`
    exactly one, `o|` zero or one, `o<` zero or many, a bare crow's foot many.
    one_to_many: one parent `||`, many children (crow's foot).
    zero_to_many: one parent `||`; a parent has zero or many children `o<`.
    one_to_one: exactly one at both ends `||`.
    one_to_zero_or_one: one parent `||`; a parent has zero or one child `o|`.
    many_to_many: a crow's foot at both ends.
  - Junction tables are tables; do not draw columns that exist only to join.

DATA PIPELINE / ETL (direction: lr)
  - Stages left to right: sources → ingestion → storage layers → compute → serving.
    Group by stage; `edge_style: data` for data movement, `async` for streams.
  - Orchestration (schedulers) with `constraint: false` edges so it does not become
    a stage; or leave it out.

DEPLOYMENT / INFRASTRUCTURE
  - Groups are boundaries (cloud account → region → VPC → subnet / namespace);
    nest ≤ 3 deep. Nodes are instances, pods, managed services with `provider:` or
    `db_type:` for logos. Edges only for traffic and replication.

SELF-CHECK BEFORE RENDERING
  - Every node id is used by ≥ 1 edge or is deliberately standalone.
  - No edge label > 22 characters per line; no node title split across lines.
  - No `color:` on nodes/groups; one `type` per node that matches its role.
  - Groups: ≤ 7, nested ≤ 2 deep, each with ≥ 2 members, short titles.
  - Run `rdg --check -i diagram.yaml --format json`: fix every error (unknown id,
    unknown key — the hint names the correct one) and read every warning.
  - After rendering, read stderr: \"cycles in the graph were broken\" means a
    back-reference was drawn against the flow (expected for retries/loops; otherwise
    reorder edges or add `constraint: false`); \"anomalies remain\" means the layout
    could not satisfy itself — simplify (fewer edges, split the diagram, shorter
    labels) rather than adding hints.
";

const SEQUENCE: &str = "\
SEQUENCE DIAGRAMS

Declare participants left to right (`participants:` = `nodes:`), then the script in
order under `sequence:`. Setting `sequence:` makes the diagram a sequence diagram.

  title: Checkout
  numbered: true                       # prefix messages with 1., 2., …
  participants:
    - {id: user, label: Shopper, type: actor}      # stick figure (theme actor_types)
    - {id: web, label: Web App, type: client}
    - {id: api, label: Orders API, type: service}
    - {id: db, label: orders, type: database, db_type: postgres}
  groups:                              # boxes around participants (kept adjacent)
    - {id: backend, label: Backend, category: backend, nodes: [api, db]}
  sequence:
    - {from: user, to: web, label: \"place order\"}
    - {from: web, to: api, label: \"POST /orders\"}
    - {note: \"idempotency key checked\", right_of: api}
    - alt: \"in stock\"
      steps:
        - {from: api, to: db, label: \"INSERT order\"}
        - {from: db, to: api, label: \"id\", style: reply}
        - {from: api, to: web, label: \"201 Created\", style: reply}
      else:
        label: \"out of stock\"
        steps:
          - {from: api, to: web, label: \"409 Conflict\", style: reply}
    - divider: \"later\"
    - loop: \"every 30s\"
      steps:
        - {from: web, to: api, label: \"GET /orders/:id\"}

Step kinds (exactly one per step)
  message    from, to, label (text), style (flow | reply | return | async), color,
             activate, deactivate, create, destroy
  note       note: text, plus over: id | [id, id] | left_of: id | right_of: id;
             kind: note (default) | info | warning | error | success — each kind has
             its own colour and a leading mark (ℹ ⚠ ✖ ✔); use them for invariants,
             caveats, failure outcomes and confirmed results
  fragment   alt | opt | loop | par | critical | break | region: \"guard\",
             steps: [...], else: {label, steps} or a list (alt), and: … (par)
  divider    divider: \"label\"   (a full-width separator)

Messages
  style: reply (or return) is a dashed return arrow; async a solid open-headed one.
  A self-message (from == to) draws a loop with its label on the right.
  create: true — the receiver's box appears at this message instead of the top row.
  destroy: true — the receiver's lifeline ends here with an ✕ (in an alt/opt/loop/break
    branch, only until that branch ends); --check warns on a message to or from it, or a
    note by it, while it is gone.

Activations (the bars on lifelines, filled in the participant's colour)
  Automatic: a call opens a bar on the receiver when a reply answers it, and that
  reply closes it; bars nest. A reply answers one call: the latest unanswered one from
  its receiver to its sender. Each else / and branch starts from the state before the
  fragment: a bar open then is drawn again from the branch's separator, a bar still
  open at a branch's end stops at the next separator, and a reply never answers a call
  made in another branch. Arrows meet the bar's edge.
  activate: true / false on a message forces or suppresses the receiver's bar (on a
  self-message: a short nested bar); deactivate: true ends the sender's bar.

Layout
  Lifelines are spaced to fit each message label, note and fragment header between
  them — no widths needed. Keep message labels on one line (they run along the
  arrow, moved off the middle to a clear stretch when a lifeline, bar or group
  border is in the way); split notes with \\n or let them wrap (theme
  sequence.note.wrap_chars).
  Colours, spacing, note/fragment styles: the theme's `sequence:` section.

Plain `edges:` (in order) still work as a message list without fragments or notes.
";

const SCHEMA: &str = "\
SCHEMA — every accepted key (aliases in parentheses). Unknown keys are rejected.

Top level
  title (name)                 banner text above the diagram
  description (subtitle, desc) one-line subtitle under the title
  diagram_type (type, kind)    architecture | flowchart | sequence | erd | class | state
  direction (flow)             tb | lr
  theme                        light | dark | mono-light | mono-dark | classic,
                               or {extends: <name>, …overrides} (see --guide theming)
  legend                       true: legend of the categories and edge styles used
                               (in architecture, the plain arrow too: Call / request)
  numbered                     true: badge each edge with its step number
  interactive                  true: SVG hover/click highlight + tooltips + step
                               playback; or pick {highlight: bool, tooltips: bool,
                               flow: bool, steps: bool}; flow (marching dashes) only
                               this way (see --guide output)
  rank_spacing, node_spacing   px overrides (default: proportional to node size)
  canvas                       {margin: px, background: \"#hex\"}
  spacing                      {rank, node, group_gap_x, group_gap_y}
  node_styles, edge_styles     named presets (see --guide styles)
  groups (containers, swimlanes), nodes (participants), edges
  sequence                     sequence-diagram script (see --guide sequence)

Node
  id                            required, unique across nodes and groups
  title (name)                  bold heading, drawn exactly as written (wraps only at
                                spaces; `\\n` forces a break); never demoted to detail
  subtitle (sub_label, detail)  a short muted line under the title
  description (desc, body)      muted body text, wrapped to the card
  label                         shorthand: line 1 = title, further lines = details
                                (ignored when `title` is set)
  type (kind, shape)            see --guide nodes
  category                      colour by meaning: frontend, backend, database,
                                messagebus, cloud, security, external, neutral
  display (render_as)           card (a box) | icon (the logo, label underneath)
  technology (tech, stack)      rendered as a [bracketed] detail line
  language (lang, runtime)      language icon: rust, go, python, typescript, java, …
  db_type (engine, db)          database icon: postgres, mysql, redis, mongodb, kafka, …
  icon (logo, badge)            any key from `rdg --list-icons`
  provider (cloud)              aws | gcp
  metadata (tooltip)            hover text (not drawn)
  fields (columns, attributes)  rows for table/entity/class cards
  color (stroke, accent)        border colour override, \"#hex\" — replaces the
                                category colour; avoid unless the colour means something
  width, height                 px size override (rdg sizes nodes itself otherwise)
  link (url, href)              click-through URL
  class (preset, style)         name of a node_styles preset
  style_extra (drawio_style)    raw draw.io style fragment, appended verbatim

Edge
  from (source, src), to (target, dst)   node ids (required)
  label (text)                  short text placed beside the line; ≤ 22 chars per
                                line, split longer ones with \\n (max 2 lines)
  edge_style (style, type)      see --guide edges
  bidirectional (bidir)         arrows on both ends
  color, width, line_style      stroke overrides; line_style: solid | dashed | dotted
  head, tail                    arrowhead overrides (draw.io marker names, e.g. open, block, none)
  source_port, target_port      force the face: top | bottom | left | right
  step (order, sequence)        badge text: 3, or a branch 3a / 3b / 3.1 (≤ 6 chars);
                                later unnumbered edges continue from its number
  class (preset), style_extra

Group
  id, label (title, name), nodes (members, node_ids: node ids and nested group ids),
  parent (in, inside: the enclosing group's id), category, color, language, icon
";

const NODES: &str = "\
NODES

Types → category (colour) and shape, in the default theme
  service | server | backend | function | lambda   backend      card
  proxy | gateway | api | cdn                       cloud        card
  load_balancer | lb | dns | nat                    cloud        card
  database | db | storage | table | entity          database     cylinder
  cache | redis | memcache                          database     card
  queue | broker | bus                              messagebus   card
  client | user | person | browser | frontend       frontend     card
  auth | firewall                                   security     card
  external | third_party                            external     card
  decision | condition                                           diamond
  Any node can set `category:`; themes can remap types and shapes.
  start, end, choice             small markers, caption (title/subtitle) underneath
  junction, history (H), deep_history (H*), terminate (a cross)   UML pseudo-state markers
  fork | join | sync | bar       a synchronisation bar across the flow, label beside its end
  class | interface | abstract_class | struct | enum   UML card with `fields`
  participant | actor            sequence-diagram participants
  anything else                  neutral card (rdg --check warns)

Text
  title / subtitle / description state each part's role, and rdg draws them as
  given: the title bold (all of it — a long unbreakable name widens the card
  instead of being cut), the subtitle and description muted and wrapped.
    - {id: bank, title: \"payments-bank-connector-service\", subtitle: \"Go\",
       description: \"Partner bank APIs · payouts · enquiries\"}
  `label` is a shorthand: its first line is the title, later lines (split with \\n)
  are details; lines in (parentheses) or [brackets] are always details, and a line
  starting or ending with -, _, ., / or :: continues the title. rdg sizes every node
  to fit its text; set width/height only when you must.

Tiles (architecture diagrams)
  A component is drawn as a small square in its category's colour with the
  category's glyph (a service, a client, a gateway, …) and the title and details
  underneath — no box around the text. A user, load_balancer, cdn, dns or nat has a
  glyph of its own, so a person or a load balancer stands apart from its category. Its language or product logo is a small badge
  on the tile's corner. Databases, caches and queues with a real logo (db_type:
  postgres, redis, kafka, …) are drawn *as* the logo with the label below. Arrows meet
  a tile or logo at the middle of its face. Flowcharts, state machines, tables and
  classes keep boxes with the text inside; `diagram_type: flowchart` forces boxes,
  `display: card` keeps one node a box, `display: icon` forces the logo, and the
  `classic` theme (or `node: {style: card}` in a theme) boxes everything.

Icons
  Chosen from, in order: `icon`, `language`, `db_type`, `provider`, then a language
  or framework named in `technology` (FastAPI → Python). A label or metadata never
  picks one, and a group's logo comes only from its own `language`/`icon` (or every
  member stating the same language). A store's label may name its engine
  (`Orders Postgres` on a database). In a box the icon sits inline before the title.
  `rdg --list-icons` prints every key.
  Custom icons: a top-level `icons:` map of name → SVG file (relative to the YAML) or
  inline `<svg …>` markup; the name then works anywhere a key does (`icon:`,
  `db_type:`, a group's `icon:`). A node's `icon: ./logo.svg` loads the file directly.
  Custom icons are drawn as full-colour logos (a database with one is drawn as it).

Appearance (per node, or once in a `node_styles` preset via `class:`)
  fill, text_color (#rrggbb, #rrggbbaa or @category), font, font_size (the box is
  sized to fit), stroke_width, shape (card | rounded | cylinder | ellipse | diamond |
  tile | icon). Groups take fill, text_color, font, font_size, stroke_width and
  line_style (solid | dashed | dotted); edges take label_color, font, font_size.
  Colour means category by default — override it for the odd component that must
  stand out, not to decorate (--check warns). Black-and-white themes ignore colours.
";

const EDGES: &str = "\
EDGES

Styles (edge_style)
  flow (default)        solid line, filled arrow
  async                 dashed amber line, open arrow (events, queues; solid in sequences)
  sync | call           synchronous call
  reply | return        dashed return arrow
  data                  thicker indigo line (reads/writes)
  stream                thicker indigo long-dashed line (streams, replication)
  error | fallback      dashed red line, hollow arrow
  bidirectional         arrows at both ends
  one_to_many, many_to_many, one_to_one, zero_to_many,
  one_to_zero_or_one    ER crow's-foot ends; the child end of zero_to_many is
                        \"zero or many\" (o<), of one_to_zero_or_one \"zero or one\" (o|)
  inheritance, realization, composition, aggregation, dependency   UML ends
  association | assoc   plain line, no head (UML association)
  directed_association | navigable   open head (navigable association; the default
                        for an unstyled edge in a class diagram)

Placement (automatic)
  Arrows are routed orthogonally around every node and group title, choosing the
  faces, with few bends and crossings; parallel arrows get separate lanes. Labels are
  placed beside a clear straight stretch of their arrow, wrapped onto two lines when
  that fits better. `numbered: true` puts a step badge beside each arrow near its
  start, on the other side from the label, clear of boxes and of other arrows'
  heads and tails (on its own line when both sides are taken); an arrow of 600 px or
  more carries a smaller second badge before its arrowhead. Numbering follows
  declaration order; `step:` sets a badge explicitly — a number, or a branch of one
  (`3a`, `3b`, `3.1`) for parallel or alternative paths — and the edges after it
  continue from its number (after 3a, 3b comes 4).

Fans (one arrow, several nodes at one end)
  - {from: gateway, to: [orders, users, billing], label: gRPC}
  - {from: [orders, users, billing], to: metrics, label: scrape, edge_style: async}
  A list on one end draws one arrow that branches to (or gathers from) every listed
  node: a trunk with junction dots, one arrowhead per node on a fan-out, one on the
  shared node on a fan-in, the label and step badge said once on the trunk. The
  listed nodes are levelled on one tier and laid out side by side, with no
  container drawn — the way to say these belong together without a box. Only
  one end may be a list; a list on both ends is an error.

Overrides
  source_port / target_port: top | bottom | left | right — pin an end to one face.
  color, width, line_style, head, tail, style_extra — the line; label_color, font,
  font_size — the label. An `edge_styles` preset (`class:`) sets any of these once.
  Without label_color the label takes the line's colour, shaded to read at 4.5:1.
";

const GROUPS: &str = "\
GROUPS

  groups:
    - {id: data, label: \"Data Tier\", nodes: [db, cache]}
    - {id: backend, label: \"Backend\", nodes: [api, data]}     # `data` nests inside
    - {id: jobs, label: \"Jobs\", parent: backend, nodes: [cron]}  # or say `parent:`

Containers are drawn neutral so the colours of the nodes inside them keep their
meaning. Set `category:` on a group only when everything in it is one kind (it is
then tinted in that category's colour); avoid `color:` (--check warns).
Groups nest to any depth: list a group's id among another group's `nodes`, or set
its `parent:`. A group whose nodes are all listed by a bigger group too is taken to
be nested in it. Each node belongs to one group (the innermost that lists it); a
node listed by two groups that don't nest stays in the first (--check warns).
Every container is sized around everything inside it — its nodes, its inner
groups and their titles — with the same padding on every side, and is never
narrower than its own title. A node in the top row that an arrow enters from above
is moved right only as far as gives that arrow one entry past the title text (the
far port of a card, the far edge of a tile), so a long title does not leave a band
of empty room left of the content; where that costs crossings the review keeps the
roomier layout (`RDG_TITLES=tight|wide` forces either).
Groups are arranged in tiers by the flow between them: a group sits below (or,
with `direction: lr`, right of) the groups that feed it, groups that call each
other both ways share a tier, and a tier that gets too wide wraps. Within a tier,
each group slides toward what it connects to, so arrows between tiers stay short;
inside a group, its nodes and inner groups are laid out the same way.
Ungrouped nodes are placed the same way, without a container.
`language`/`icon` on a group shows that icon on its title instead of on every member.
";

const STYLES: &str = "\
STYLES (reusable presets)

  node_styles:
    payment: {category: security, technology: \"Rust\"}
  edge_styles:
    event: {edge_style: async, width: 1.5}
  nodes:
    - {id: pay, label: Payments, class: payment}
  edges:
    - {from: pay, to: bus, class: event}

A preset fills in only what the node/edge leaves unset. Node presets accept color,
technology, language, db_type, icon, width, height, provider, style_extra; edge presets
accept edge_style, color, width, line_style, head, tail, style_extra.
A `class` naming an undefined preset is an error.
";

const THEMING: &str = "\
THEMING

Built-in themes (`rdg --list-themes`):
  light       flat, colour by meaning, monospace (default)
  dark        the same meanings on a midnight canvas
  mono-light  black on white: categories keep their glyphs, edges their dashes
  mono-dark   white on black
  classic     elevated white cards with coloured borders, Inter type

Pick one:   theme: dark            (YAML)     --theme dark      (CLI; wins over YAML)
Override:   theme:
              extends: dark
              font: {family: \"Inter, sans-serif\", node_title_size: 13}
              categories:
                security: {stroke: \"#f43f5e\"}
              edge_styles:
                async: {dash: \"2 3\"}
Custom:     rdg --print-theme light > my-theme.yaml   (edit anything)
            rdg -i diagram.yaml --theme my-theme.yaml

Every visual value lives in the theme: canvas background and grid, text colours,
fonts and sizes, node corner radius / stroke / shadow, group border, edge colour /
width / arrowheads / label colours, badge colours and size, icon style (colour logos
or mono glyphs) and sizes, which node types are drawn as their logo, the category
list with each hue and glyph, type → category and type → shape maps, and each edge
style's colour (a hex value or @category), dash and ends; sequence.message_styles
override, in sequence diagrams, the fields they set of the edge style of the same name
(async: {dash: null}: solid, colour from edge_styles.async); each participant's
head repeats under its lifeline when the lifelines are over 800 px long
(sequence.foot_heads: true always, false never). A theme file may itself `extends:` a
built-in. Unknown keys are errors.
";

const TYPOGRAPHY: &str = "\
TYPOGRAPHY (in node, edge and group labels)

  `code`        monospace          **bold**      bold
  *italic*      italic             __under__     underline
  ~~strike~~    strikethrough      H~2~O         subscript
  O(N^2^)       superscript        $\\alpha$      LaTeX math (MathJax in draw.io)
  \\n            line break (node labels: first line title, rest details)
";

const LAYOUT: &str = "\
LAYOUT

  --layout auto (default) inspects the graph and picks: layered (hierarchies, flows,
  grouped architectures, separate pieces side by side), force (dense webs, >2 edges
  per node). --layout fcose lays disconnected pieces out with a spring embedder. The
  choice is printed to stderr.
  direction: tb | lr sets the main flow.
  fold: auto | straight | fold decides a long top-to-bottom chain: auto folds it into
    columns only when that judges better, straight keeps one column, fold always folds.
  Spacing scales with node size; override with rank_spacing / node_spacing (px).

Hints (when the automatic tiers are not what you meant)
  same_rank: [[primary, replica], [api, worker]]   ids (nodes or groups) drawn side by
    side on one tier — the list is levelled to its deepest member.
  rank: 2 on a node or group pins it to that tier (0 = first along the flow); what it
    feeds still moves below it, nothing pushes it.
  constraint: false on an edge keeps it from pushing its target to a later rank (a back
    reference, a side link between peers, a monitoring arrow); it is routed as usual.
  Groups: a group sits one tier below whatever feeds it; two groups fed by the same unit
  stay side by side when at most two edges run between them; two groups wired both ways
  follow the direction with more edges; a group of unwired nodes is laid out as a grid.

Routing
  Every layered diagram is planned up to three ways and the plan that reads better is
  kept, scored by crossings (far more at a port or a bend), bends, border hugs, steps,
  ports off a face's middle, arrows cutting through a container neither end is in,
  detours round the drawing, two arrows a lane apart, and length:
  - the channel router draws arrows the way a layered engine does: out of the source
    across the flow (or by a side face when the line lies beyond the box, a diamond's
    corner for a branch), along a track in the channel between two rows, down a lane
    in the gutter between two nodes, into the target's face at its middle — 0, 2 or 4
    bends; tracks are ordered so legs cross as little as possible and lanes packed a
    pitch apart in the order their arrows carry on; a back edge loops round the side
    or runs straight up (an inheritance arrow), whichever bends less;
  - the search router is an orthogonal search over node outlines and channel
    midlines weighing length, bends, crossings, shared lanes, running along a face or
    a border and cutting through a foreign container, followed by a simplification
    pass (straight, L, Z, U or three bends when that adds no crossing). A foreign
    container is an obstacle to it, crossed only along a public corridor (an
    arrow-free gutter running border to border) or a lane the layout reserved;
  - the composite keeps every arrow the channel router placed and searches only the
    rest around them.
  Edges that name a source_port / target_port always use it. On the finished routes:
  parallel legs are spread a lane apart; three or more arrows of one meaning from a
  group to one node (or from one node into a group) join a trunk with junction dots
  and one arrowhead; two arrows forking off one face turn on one line; past ten
  crossings the SVG and draw.io lines hop over each other.
  The layout itself is tried in variants and judged by the same score: a sink or
  collector that only gathers arrows may stand in a side column, and an arrow that
  spans several tiers gets a corridor between units, or a reserved lane through a
  group it must pass.
  RDG_ROUTER=channels|composite|ortho forces a router; RDG_SIDE=off, RDG_PASS=off
  and RDG_TITLES=tight|wide settle a layout bet; RDG_NO_BUNDLE=1 and RDG_NO_SPREAD=1
  skip trunks and spreading; RDG_DEBUG_GROUPS=1 prints each group's padding and the
  tight-against-wide title scores, RDG_DEBUG_BADGES=1 every badge spot tried,
  RDG_DEBUG_BUNDLE=1 each trunk join and why one was skipped. RDG_DEBUG_SPACING=1 prints the bends, length, crossings (and those near
  a bend), hugs, off-centre faces, foreign crossings, close pairs, detours, worst
  route and sibling turns to judge a plan by; RDG_DEBUG_CHANNELS=1 prints the channel
  router's bands, lanes and routes and why it left an arrow to the search;
  RDG_DEBUG_CORRIDORS, RDG_DEBUG_SIDE, RDG_DEBUG_BUNDLE, RDG_DEBUG_SPREAD and
  RDG_DEBUG_ANNOTATE trace the corridors, side columns, trunks, spreading and label
  placement; RDG_TUNE_W_BEND, W_CROSS, W_SHARE, W_CROWD, W_ALONG_BORDER,
  W_ALONG_NODE, W_OFF_CENTRE, BORDER_LANES, NODE_ZONE override the search weights for
  tuning runs.

Self-review
  After layout rdg checks for overlapping nodes, arrows through nodes, arrows drawn on
  top of each other and zig-zag routes, and retries with wider spacing if needed.
  It always writes its best attempt; --strict makes remaining problems exit 1.
  A route that loops round the drawing (over 2.5 times the straight distance) or
  takes more than five bends is a *layout advisory*: printed, never failed on, since
  wider spacing cannot fix it — fewer edges or a split diagram can. The quality
  line / JSON object (see --guide output) says which ceilings the diagram exceeds.
";

const OUTPUT: &str = "\
OUTPUT

  -o file.drawio   editable draw.io XML (open in draw.io / diagrams.net)
  -o file.svg      SVG (uses the draw.io CLI when installed, else the built-in renderer;
                   force with --svg-engine drawio|native)

Interactive SVG: `interactive: true` in the YAML (or --interactive) adds hover,
keyboard-focus and click highlighting (a node, its arrows and its neighbours stay, the
rest fades; a bus's shared trunk lights with every member; a legend row lights its nodes
or arrows; a group's title lights its members, their arrows and what those reach; click,
Enter or Space pins; holding a node, or Shift+Enter, pins its entire flow, all that leads
to it and all it leads to; Esc or a background click clears) and tooltips (heading,
technology, `metadata`). Pick effects with `interactive: {highlight: true, tooltips:
false}`. It uses the built-in renderer, draws the same picture at rest, and needs a viewer
that runs the SVG's script (a browser opening the file, inline HTML, <object>); with
scripts stripped, hovering still fades the rest; in <img> (a README) nothing moves.
On a numbered diagram (`numbered: true` or per-edge `step`) it also adds step playback
(`steps`): a small control in a free corner of the canvas (previous, play/pause, next,
\"2/7\", an icon that sets the arrows moving, as marching dashes or as fading streaks, and a
power icon that turns all interactivity off, leaving only itself; drag it anywhere) and ←/→,
Home and End light one step at a time, its arrows and their ends at full strength, earlier
steps at half; play advances every 1.6 s and stops at the last step; Esc or a background
click goes back; clicking a badge jumps to its step.
Flow is motion, so `true` leaves it off: `interactive: {flow: true}` (with or without the
others) marches the dashes of every dashed arrow towards its head, by CSS alone (so also
in <img>), still under reduced motion; with highlight or steps only the lit arrows move
while something is lit. It adds flowAnimation=1 to those edges in the
.drawio. Off, the output is unchanged. Otherwise the .drawio and sequence diagrams stay
static.

--format json prints one JSON object to stdout when rdg finishes:
  {\"ok\": true, \"output\": \"out.drawio\", \"layout\": \"sugiyama\",
   \"errors\": [{\"path\": \"edges[2].to\", \"message\": \"unknown node id `dbb`\",
               \"hint\": \"did you mean `db`?\"}],
   \"warnings\": [...], \"anomalies\": [{\"kind\": \"EdgeThroughNode\", \"message\": \"...\"}],
   \"advisories\": [{\"kind\": \"Detour\", \"message\": \"...\"}],
   \"quality\": {\"edges\": 48, \"crossings\": 46, \"crossing_ceiling\": 24, \"bends\": 92,
               \"bend_ceiling\": 96, \"max_bends\": 7, \"close_parallels\": 3,
               \"foreign_crossings\": 2, \"crossings_near_bend\": 2, \"detours\": 0,
               \"floating_labels\": 1, \"exceeded\": [\"crossings\", \"max_bends\", ...]}}
  `ok` is false when nothing was written. With --check, `output` is null and there
  is no `quality` (nor for a sequence diagram). `exceeded` names the ceilings a
  readable diagram keeps and this one does not; in text mode the same is one
  `ℹ quality:` line on stderr, and the scale warning from --check names the hubs
  and collectors to cut. `advisories` are layout problems wider spacing cannot fix
  (a detour round the drawing, a route over five bends): reported, never failed on,
  even with --strict.

Exit codes: 0 success; 1 invalid input or failure (or anomalies, with --strict).
";

const CHARTS: &str = "\
CHARTS

A chart kind draws numbers, not boxes and arrows: `diagram_type: bar` (alias
`column`), `line`, `area`, `pie`, `donut`, `gantt`, `timeline`, `scatter` (alias
`bubble`), `quadrant`, `tree` (alias `orgchart`), `gitgraph`, `venn`, `radar`, `histogram`, `waterfall`, `funnel`, `kanban` or `journey`. It has no nodes, edges or groups; title, description, theme,
legend and canvas work as in every diagram.
`interactive: true` (or --interactive) makes the SVG answer the pointer: hover, tab to or
click a mark, its label or a legend row and its series stays lit while the rest fades (a
kind or chart without two series lights the one bar or card; a sankey, tree, mindmap,
gitgraph or gantt lights all that leads to the mark and all it leads to; a heatmap lights
the cell's row and column); a click, Enter or Space pins, Esc or a background click clears.
A panel gives the value and name pointed at (`tooltips`); on a line or area chart a guide
lists every series at the nearest x, and the arrow keys move it. `steps` and `flow` do
nothing on a chart.

  diagram_type: bar
  title: Quarterly revenue
  categories: [Q1, Q2, Q3, Q4]         # one label per value
  series:                              # one entry per colour, at most 8
    - {name: North, values: [4.2, 4.8, 5.6, 6.3]}
    - {name: South, values: [3.1, 3.5, 3.4, 4.1], color: \"#f47230\"}
  stack: none                          # none (grouped) | stacked | percent
  orientation: vertical                # vertical | horizontal
  sort: none                           # none | asc | desc (by category total)
  labels: auto                         # auto (one short series) | true | false
  x: {title: Quarter}                  # the category axis: a title only
  y: {title: Revenue ($M), min: 0, max: 8, format: auto}   # auto | ~s | ,

  One series, written short:          data: {Python: 51.2, Go: 13.8, Rust: 12.6}

RULES
  Zero    Bars start at zero: `y.min` above 0 or `y.max` below 0 is an error.
          Negative values grow down (or left); in a stack they stack below zero.
  Series  At most as many series as the theme's palette (8). Fold the rest into
          one \"Other\" series. Colours follow the series' order, never its rank.
  Axes    One value axis. No dual axes: two measures of different scale are two
          charts.
  Labels  Keep category labels short. When the longest is wider than its column
          the chart turns horizontal by itself (and says so); text never rotates.
  Percent `stack: percent` shows each category as shares of 100%; values >= 0.

LINE AND AREA

  diagram_type: line                   # or area
  title: Checkout API latency
  categories: [2026-01-05, 2026-01-12, 2026-01-19]   # ISO dates, numbers or labels
  series:
    - {name: p50, values: [118, null, 131]}          # null leaves a gap
    - {name: p99, values: [455, 480, 690]}
  markers: auto                        # auto (<= 12 points a series) | true | false
  stack: none                          # area only: none | stacked | percent
  x: {title: Week}
  y: {title: Latency (ms), min: 0, max: 900, format: auto}

  Points instead of categories:       - {name: gzip, points: [[256, 910], [1024, 820]]}
                                      (x all numbers or all ISO dates)

  X axis  ISO dates (2026, 2026-03, 2026-03-02, 2026-03-02T14:30) give a time axis,
          labelled `Jan 2026`, `Feb`, `Mar` (the year where it changes); numbers a
          linear axis; anything else evenly spaced labels.
  Zero    A line's axis need not include 0; an area's does (`y.min` above 0 is an
          error). Stacked areas need the same x values in every series, values >= 0.
  Names   Two to four named series are labelled at their line ends, not in a
          legend; more series (or `legend: true`) take a legend. At most 8 series.
  Lines   Straight between points, never smoothed; one value axis.

PIE AND DONUT

  diagram_type: donut                  # or pie
  title: Cloud spend, November
  data: {Compute: 48200, Storage: 21400, Network: 12100, Support: 5800}
  # or slices: [{label: Compute, value: 48200, color: \"#257de0\"}, ...]
  center: \"$87.5K\"                     # donut only; default the total; \"\" for none
  center_label: per month              # donut only: small text under it
  sort: desc                           # desc (largest first) | none (author order)
  other: 5                             # keep the 5 largest, fold the rest into Other
  labels: auto                         # false: a legend instead of slice labels

RULES
  Whole   A pie shows the parts of one whole, read at a glance: values >= 0 (a
          negative is an error, a zero slice draws nothing). To compare close
          values, or parts across several wholes, draw bars.
  Slices  Six at most reads well; more warns. Past 8 (the palette) the smallest
          fold into \"Other\" by themselves. \"Other\" is always last, in grey.
  Order   From 12 o'clock, clockwise, largest first; colours follow the slice
          (author order), never its rank.
  Labels  Every slice says its name and percent (they add up to 100): inside when
          the text fits and reads on the fill, else outside with a leader. No
          legend unless `labels: false`.

MINDMAP
  A central topic with branches: `diagram_type: mindmap`. Write the tree as nested
  `children` (never by indentation inside a string); a topic with no children may
  be a plain label.

  diagram_type: mindmap
  title: v2.0 launch plan
  layout: balanced                     # balanced (left and right) | right
  root:
    label: v2.0 launch
    children:                          # first-level branches, at most 8
      - label: Engineering
        children: [Load test, {label: Runbooks, children: [Rollback]}]
      - {label: Marketing, children: [Blog post, Demo video]}
      - {label: Legal, color: \"#ec4647\"}   # a branch colour (custom_colors themes)

  Sides   `balanced` splits the first-level branches so the two sides hold about
          as many leaves, keeping author order: the first ones go right, the rest
          left, each side read top to bottom. `right` puts them all on the right.
  Colour  Each first-level branch takes the next palette slot, in order; its whole
          subtree inherits it. More than 8 first-level branches is an error:
          group some under a shared topic.
  Labels  Keep topics to a few words. A label wider than the theme's wrap width
          goes on two lines; text is never clipped.
  Depth   More than 4 levels below the root warns: move the detail into a second
          map.

GANTT

  diagram_type: gantt
  title: Mobile app launch
  today: 2026-04-08                    # a dashed Today line; never read from the clock
  weekends: true                       # shade Saturdays and Sundays
  sections:                            # each section one palette colour, at most 8
    - name: Build
      tasks:
        - {id: api, label: Public API, start: 2026-03-16, duration: 3w, progress: 40}
        - {id: app, label: Mobile app, start: 2026-03-23, end: 2026-04-17}
        - {id: qa, label: QA, after: [api, app], duration: 5d}
        - {label: Beta, after: qa, milestone: true}

  Or one list:                        tasks: [{label: QA, section: Build, ...}]

RULES
  Dates   ISO dates, or date-times (2026-05-16T22:30) for a plan within a day.
  Spans   `start`, else the latest end of every `after` id (finish to start);
          `end`, else start + `duration`: <n>h, <n>d or <n>w (d is a calendar day,
          weekends included; 0.5h for half an hour). `end` and
          `duration` together, an unknown id, a cycle or an end before its start are
          errors at the task's path. `id` defaults to the label, slugged.
  Marks   One row per task; a milestone is a diamond at its date, its date beside
          it. Progress darkens the done part of the bar; the percent is in the
          tooltip, not printed.
  Axis    Along the top, in two tiers when the plan crosses a month (or a day, for
          hours): months over weeks or days, days over hours.
  Arrows  Each dependency is an elbow from the end of one bar to the start of the
          next, detouring through the gaps between rows to keep off other bars; in
          draw.io a real edge.

TIMELINE

  diagram_type: timeline
  title: How rdg got here
  direction: horizontal                # horizontal (default) | vertical
  events:                              # any order; drawn by date
    - {date: 2023-02, label: First commit, detail: A Python script, section: Releases}
    - {date: 2023-09, end: 2024-03, label: Rust rewrite, section: Engineering}
    - {date: 2026-03-14T02:05, label: Alert fires}   # a time of day

RULES
  Dates   Written to their precision and printed so: 2019, Jun 2019, Mar 14, 2021,
          02:05 (a time names its date at the first and where the date changes).
  Marks   A point is a dot on the axis with a stem to its label (date, label, then
          `detail`, muted and wrapped); a period (`end`) a rounded bar on its own lane
          under the axis, its label beneath it (down: beside it, where there is room).
  Labels  Across, labels go above or below the axis, whichever is lower, and climb a
          level rather than overlap a label or cross a stem; a tick label steps aside
          from a stem. Down, the axis runs on the left and every label stands in one
          column, moved apart in order; the axis grows (up to 1.5 plot heights) to
          keep each label by its date, then cuts long empty stretches out, each
          marked by a break with a tick either side.
  Sections Each section a palette colour (at most 8); two or more take a legend.

SANKEY
  Flows between stages, each band as wide as its value: `diagram_type: sankey`.
  Nodes are named by the links; declare them only to fix their order, labels or
  colours.

  diagram_type: sankey
  title: Signup funnel
  units: users                         # written after every value: \"Signed up 1,200 users\"
  align: justify                       # justify (sinks last) | left | right | center
  link_color: source                   # source | target | neutral
  links:
    - {from: Visits, to: Signup, value: 1200}
    - {from: Visits, to: Bounced, value: 3800}
    - {from: Signup, to: Paid, value: 300}
  nodes:                               # optional: this order within each column
    - {id: Visits, label: Site visits}
    - {id: Paid, color: \"#008a17\"}     # custom_colors themes
    - Bounced

  Flow    Links run one way: a cycle (or a link to itself) is an error naming its
          path. Values are 0 or more; a node is as tall as the larger of what
          flows in and out.
  Columns A node's column is its longest path from a source; with `justify`
          every sink is in the last column. Undeclared nodes are placed where
          their flows pull them (d3-sankey's relaxation); declared nodes keep
          their order.
  Colour  Nodes take palette slots in order. Past 8 nodes, whole columns from the
          left keep their colours and the rest are grey (the report says so).
  Labels  Every node says its name and value, outside its bar toward the middle.

HEATMAP
  A matrix of values, each cell coloured by its value: `diagram_type: heatmap`.

  diagram_type: heatmap
  title: Production deploys by weekday and hour
  rows: [Mon, Tue, Wed]                # top to bottom, in this order
  columns: [\"00\", \"06\", \"12\", \"18\"]    # left to right; keep them short
  values:                              # one list per row, one value per column
    - [2, 18, 34, 12]
    - [1, 22, null, 15]                # null: no data (an empty, outlined cell)
    - [2, 21, 41, 14]
  scale: sequential                    # sequential | diverging
  midpoint: 0                          # diverging: the value drawn in grey
  min: 0                               # optional colour domain (default: the data's,
  max: 50                              #   made round)
  labels: auto                         # auto | true | false: the value in each cell
  format: auto                         # auto | ~s | ,
  legend_title: Deploys                # over the gradient legend

  Colour  `sequential` (one hue, light to dark) for how much; `diverging` (two hues
          through grey) for above or below a baseline, symmetric about `midpoint`.
          Never a rainbow; the ramps are the theme's.
  Labels  `auto` prints values when every cell is at least 24 px and there are at
          most 400 cells; text is black or white, whichever reads on the cell.
          Column labels never rotate: shorten them when validation warns.
  Shape   Every row holds one value per column; a mismatch is an error naming the
          row (`values[3]`).

TREEMAP
  Nested rectangles, each as big as its value: `diagram_type: treemap`.

  diagram_type: treemap
  title: Monthly cloud spend by service
  units: $K                            # written after every value
  depth: 2                             # levels drawn (default: all, at most 3)
  items:                               # top level: at most 8, a colour each
    - label: Compute
      children:                        # a parent's value is its children's sum
        - {label: EC2, value: 182}
        - {label: Lambda, value: 21}
    - {label: Storage, value: 74, children: [{label: S3, value: 47}, {label: EBS, value: 27}]}
    - {label: Network, value: 41}      # a leaf needs a value

  Use it  For a hierarchy and the rough share of each part. Areas are hard to
          compare: to rank values, use a bar chart.
  Values  A parent's stated value must equal its children's sum (else an error
          naming both). 0 has no area and is not drawn; negatives are errors.
  Layout  Squarified (d3): each level largest first from the top-left, cells as
          square as possible, parted by a 2 px gap. A parent's name is on a
          header strip in its colour; its children sit under it in a tint.
  Labels  Each leaf shows its name and value at its top-left, the name wrapped at
          spaces; a label that does not fit is left off, never clipped (the report
          counts them). A legend appears only when a top-level block is too small
          for its name.
SCATTER AND BUBBLE
  diagram_type: scatter                # alias `bubble`
  x: {title: p50 latency (ms), log: true}   # min, max, format; log: true for a log axis
  y: {title: Error rate (%)}           # no zero forced: both axes fit the data
  series:                              # at most 3; or one unnamed `points:` list
    - name: User-facing
      points:
        - {x: 42, y: 0.31, label: checkout}
        - [120, 1.8]                   # short form: [x, y]
  labels: auto                         # auto (skip crowded) | true (leaders) | false
  trend: false                         # true: a dashed least-squares line per series
  size: {title: Revenue ($M)}          # bubbles: give every point a `size`

  Bubbles    Area is proportional to `size` (from 0); a size legend sits on the right.
  Log axes   Every value must be above 0; ticks at 1, 10, 100 (2 and 5 between when
             they fit).
  Series     More than 3 is an error: use small multiples or an \"Other\" series.

QUADRANT
  diagram_type: quadrant
  x: {title: Effort, low: Low, high: High}   # min/max default 0 and 1
  y: {title: Impact, low: Low, high: High}
  split: {x: 0.5, y: 0.5}              # where the dividers cross (default: middle)
  quadrants: {top_left: Quick wins, top_right: Big bets,
              bottom_left: Fill-ins, bottom_right: Money pits}
  ticks: false                         # true: numbers on both axes
  points:
    - {label: SSO, x: 0.25, y: 0.82}   # a label is required; `color` optional

  Every point is labelled; labels move (with a leader if far), points never do.
  A point outside [min, max] is an error naming it (points[3].x).

TREE AND ORG CHART
  A top-down hierarchy of cards: `diagram_type: tree` (alias `orgchart`), for org
  charts, file trees and breakdowns. Nest it under `root`, or list it flat.

  diagram_type: orgchart
  title: Platform engineering
  branch_colors: true                  # each top-level branch a palette tint
  root:
    label: VP Engineering
    detail: Priya Raman                # a muted second line
    children:
      - {label: SRE Manager, detail: Jonas Berg, children: [SRE, SRE]}
      - {label: Security Lead, color: \"#ec4647\"}   # custom_colors themes

  Or flat, as HR exports it:          people:
                                         - {id: vp, label: VP Engineering}
                                         - {label: SRE Manager, parent: vp}

  Flat    `id` defaults to the label; `parent` (or `manager`) names an id.
          Exactly one entry has no parent. A parent no one has, two top nodes,
          a cycle or a clashing id is an error naming the entry (people[3].parent).
  Layout  A tidy tree: each parent centred over its children, a level gap under
          it, joined by square elbows along a shared bus. Cards side by side on a
          level share one height.
  Width   When the tree is wider than the theme's 960 px, whole levels of leaf
          groups stack under their parents, one leaf under another off a trunk,
          as org charts draw individual contributors (the report says so).
  Colour  One neutral card by default; `branch_colors` tints each top-level
          branch in its palette slot (at most 8). Text is always in the text inks.

GIT GRAPH
  Commits in order, one lane per branch: `diagram_type: gitgraph` (or gitGraph).

  diagram_type: gitgraph
  title: Release 2.4
  orientation: horizontal              # horizontal (time left to right) | vertical
  commits:                             # in the order they happened
    - {branch: main, message: Release 2.3, tag: v2.3.0}
    - {branch: develop, message: Start 2.4}      # a new branch starts here
    - {branch: feature/sso, id: 0c47e8a, message: Add SAML login}
    - {message: Map IdP groups}        # no branch: the branch of the entry before
    - {branch: hotfix, from: main, message: Fix token refresh}   # from: where it starts
    - {merge: hotfix, into: main, tag: v2.3.1}   # into: default, the branch before
    - {merge: feature/sso, into: develop}
    - {cherry_pick: 0c47e8a, branch: main}       # a copy of the commit with that id
    - Update changelog                 # a plain string: a commit with that message
  # type: normal | highlight (a square) | reverse (a crossed dot)

  Branches A branch exists once a commit names it; it starts at the head of `from`
          (default: the branch of the entry before). Main is lane 0 and palette
          slot 0, then each branch by its start; at most 8 branches. A lane is
          taken again by a branch starting after the merge of a branch that did
          nothing since.
  Lines   A branch-off leaves its parent across the lanes and turns along the new
          lane; a merge runs along its lane and turns into the merge commit (a
          ring). Both are drawn in the colour of the branch that moves; a
          cherry-pick is a dashed grey line.
  Labels  The branch name (at its first commit), tags, then the message. Across,
          labels stand above their dot (wrapped at 24 characters, the id only when
          there is no message) and commits spread apart until no label meets
          another or a line. Down, one row per commit, labels in a column on the
          right with the id before the message.
  Errors  Each names its entry: a merge of an unknown branch (commits[5].merge),
          a merge into itself or of nothing new, `from` naming a branch that does
          not exist yet, a duplicate id, a cherry-pick of an unknown id.

VENN
  diagram_type: venn
  units: services                      # optional, after every set size
  sets:                                # 2 or 3; 4 or more is an error (use a bar chart)
    - {id: slo, label: No SLO, size: 96}
    - {id: runbook, label: No runbook, size: 71}   # or just `No runbook`: no sizes at all
  overlaps:
    - {sets: [slo, runbook], size: 44, label: Both}   # everything the sets share

  With a size on every set the circles are area-proportional: two sets exactly, three
  as close as circles allow (a note says when a region is off by more than 1 %). With
  no sizes the classic symmetric drawing is used. Set names sit outside their circles;
  each region shows its label and its own count (a pair's size less what all three
  share), outside on a leader when it does not fit. An overlap larger than one of its
  sets, or naming an unknown set, is an error.

RADAR
  The profile of one to three things over 3 to 8 measures on one scale:
  `diagram_type: radar`. Spokes run from 12 o'clock clockwise, in `axes` order.

  diagram_type: radar
  title: Choosing the orders database
  max: 5                               # the value at the rim (default: data, nice'd)
  axes: [Read latency, Write throughput, Horizontal scaling, Operability]
  series:                              # at most 3; one value per axis, in order
    - {name: PostgreSQL, values: [4.5, 3.5, 2, 4.5]}
    - {name: CockroachDB, values: [3, 3.5, 5, 3]}
  markers: auto                        # false: no dot at each value
  format: auto                         # how ring values are written

  Own scale  {name: Cost, max: 9000} gives a spoke its own rim; then the rings
          mark shares of each rim and every spoke names its max (the report says so).
  Zero    The centre is 0 on every spoke: values >= 0 (a negative is an error,
          and so is `min`). A value past its rim is an error naming it.
  Axes    Fewer than 3 is an error: draw bars. More than 8 warns: a radar's area
          and shape depend on the axes' order, and crowded spokes stop reading.
  Series  At most 3 polygons overlap legibly; more is an error (small multiples).
          Two or more take a legend. Every ring's value is written once, on
          its ring, in the gap between two spokes the data leaves clear.

HISTOGRAM
  How one measure is spread: `diagram_type: histogram`, from the raw numbers.

  diagram_type: histogram
  title: Checkout API response times
  x: {title: Response time (ms)}       # no min/max: the edges come from the data
  y: {title: Requests}                 # the count axis, from 0
  bins: 10                             # a rough count (default: Sturges); or
  bin_width: 25                        # an exact width, edges on its multiples
  values: [132, 118, 245, 97, 160, 410]   # one flat list (not rows)

  Bins    As d3: the count is rounded to round edges (1, 2 or 5 times a power of
          ten), so `bins: 10` may give 8 or 12. Each bin holds its lower edge;
          the last also holds its upper one.
  Drawing Bars touch but for the 2 px gap, one colour; the x axis is continuous
          with ticks on bin edges. Counts sit over the bars when there are 12
          bins or fewer and they fit (`labels: true` forces, `false` hides).

WATERFALL
  How a total moves from one value to another: `diagram_type: waterfall`.

  diagram_type: waterfall
  title: ARR bridge, Q3
  y: {title: ARR ($K)}                 # zero always shown; no min above it
  steps:
    - {label: Opening ARR, value: 12400, total: true}   # first total: the start
    - {label: New business, value: 1850}                # a change floats
    - {label: Churn, value: -640}
    - {label: Closing ARR, total: true}                 # value optional: the sum

  Colour  Rises and falls in the theme's diverging pair (blue, red), totals in a
          neutral grey; the legend names the three. Hatched themes hatch them.
  Totals  Stand on zero. A later total's stated value must equal the running
          total (else an error naming both).
  Labels  Each bar shows its change signed (+1,850, −640) past the end it runs
          to; totals show their value. A thin line joins each end to the next start.

FUNNEL
  How many reach each stage: `diagram_type: funnel`, stages in order.

  diagram_type: funnel
  title: Signup funnel
  data:                                # stage: count, widest first
    Visited pricing page: 48200
    Started signup: 9640
    Upgraded to paid: 520
  # or `steps: [{label: Visited, value: 48200}, ...]`

  Drawing Centred bars as wide as their counts (not trapezoids: nothing is drawn
          between stages), a 2 px gap between rows, one hue stepping lighter.
  Shares  Each row shows its count, then its % of the first stage and of the
          stage before in one column (`8.9% · 60%`; the first row just `100%`).
          A stage larger than the one before is a warning.

KANBAN
  A board of equal columns, cards stacked in each: `diagram_type: kanban`.

  diagram_type: kanban
  title: Sprint 42
  columns:
    - To do                            # a bare label: an empty column
    - name: In progress
      wip: 3                           # header shows \"4 / 3\"; over it, a pill says so
      cards:
        - Fix login                    # a bare label: a card with nothing else
        - label: Retry payment calls with backoff
          tag: [payments, infra]       # pills, one colour per tag (first use order)
          assignee: Ana Ruiz           # a muted line
          priority: urgent             # urgent | high | medium | low

  Columns  Equal width (wider only for a word that cannot fit), one height, side
           by side; a board never wraps. Tall columns are fine.
  Priority A bar on the card's left edge in the status colour that carries it
           (urgent critical, high serious, medium warning, low grey), and its
           word on the muted line.
  draw.io  A column is a swimlane, a card a container inside it: drag a card and
           its tags come with it, drag a column and its cards do.

JOURNEY
  A user journey: steps left to right under section bands, each scored 1 to 5.

  diagram_type: journey
  title: New admin onboarding
  sections:
    - name: Sign up
      steps:
        - {label: Find the pricing page, score: 4, actors: [Admin]}
        - {label: Verify the email address, score: 2, actors: [Admin, Mailer]}
    - name: Set up
      steps:
        - {label: Connect single sign-on, score: 1, actors: [Admin, IT team]}

  Score    A whole number, 1 (bad) to 5 (good), 3 neutral. The track above the
           cards draws a line through every score and a dot in a red, grey, blue
           ramp with the number in it. Missing or outside 1..5 is an error naming
           the step (sections[1].steps[0].score).
  Actors   A chip per actor on each card, in palette order of first appearance
           (at most 8), named in the legend.
  Sections A gantt's `sections` too: a journey's hold `steps`, a gantt's `tasks`,
           and each kind refuses the other's.
";

pub fn text(topic: Topic) -> String {
    match topic {
        Topic::Rules => RULES.into(),
        Topic::Schema => SCHEMA.into(),
        Topic::Nodes => NODES.into(),
        Topic::Edges => EDGES.into(),
        Topic::Groups => GROUPS.into(),
        Topic::Styles => STYLES.into(),
        Topic::Theming => THEMING.into(),
        Topic::Sequence => SEQUENCE.into(),
        Topic::Typography => TYPOGRAPHY.into(),
        Topic::Layout => LAYOUT.into(),
        Topic::Output => OUTPUT.into(),
        Topic::Charts => CHARTS.into(),
        Topic::All => [RULES, SCHEMA, NODES, EDGES, GROUPS, STYLES, THEMING, SEQUENCE, TYPOGRAPHY, LAYOUT, OUTPUT, CHARTS].join("\n"),
    }
}
