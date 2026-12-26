//! Every process-environment switch rdg reads, in one place.
//!
//! Debug topics (`RDG_DEBUG_<TOPIC>=1`) print a stage's decisions to stderr and change
//! nothing drawn. The other switches change the layout: they exist for A/B comparisons
//! and tuning runs over the fixtures, not for everyday use, and nothing else in the
//! workspace reads `std::env` for them. A new switch is added here, so `rg RDG_` over
//! this file lists them all.

/// A stage whose decisions `RDG_DEBUG_<TOPIC>=1` prints to stderr.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    /// The review's anomaly findings and its quality retries.
    Anomalies,
    /// Edge label placement.
    Annotate,
    /// Flow-number badge placement.
    Badges,
    /// Collector trunks (bundled same-meaning arrows).
    Bundle,
    /// The channel router and the final router choice.
    Channels,
    /// The compaction of the routed drawing.
    Compact,
    /// Pass-through corridors reserved for long arrows.
    Corridors,
    /// Per-candidate label costs.
    Cost,
    /// Group tiering and the tight-titles bet.
    Groups,
    /// Gutters between units of the compound layout.
    Gutters,
    /// The spacing metrics a plan is scored by.
    Metrics,
    /// The grid search router (`=pins` lists the pins tried, `=costs` the cost terms).
    Ortho,
    /// The polish pass over finished routes.
    Polish,
    /// Side columns for sinks and collectors.
    Side,
    /// The spacing report printed by the CLI.
    Spacing,
    /// The pass that parts parallel legs a lane apart.
    Spread,
    /// Straightening of long edges in the layered layout.
    Straighten,
    /// Tracks in the gaps between rows and columns.
    Tracks,
}

impl Topic {
    fn var(self) -> &'static str {
        match self {
            Topic::Anomalies => "RDG_DEBUG_ANOMALIES",
            Topic::Annotate => "RDG_DEBUG_ANNOTATE",
            Topic::Badges => "RDG_DEBUG_BADGES",
            Topic::Bundle => "RDG_DEBUG_BUNDLE",
            Topic::Channels => "RDG_DEBUG_CHANNELS",
            Topic::Compact => "RDG_DEBUG_COMPACT",
            Topic::Corridors => "RDG_DEBUG_CORRIDORS",
            Topic::Cost => "RDG_DEBUG_COST",
            Topic::Groups => "RDG_DEBUG_GROUPS",
            Topic::Gutters => "RDG_DEBUG_GUTTERS",
            Topic::Metrics => "RDG_DEBUG_METRICS",
            Topic::Ortho => "RDG_DEBUG_ORTHO",
            Topic::Polish => "RDG_DEBUG_POLISH",
            Topic::Side => "RDG_DEBUG_SIDE",
            Topic::Spacing => "RDG_DEBUG_SPACING",
            Topic::Spread => "RDG_DEBUG_SPREAD",
            Topic::Straighten => "RDG_DEBUG_STRAIGHTEN",
            Topic::Tracks => "RDG_DEBUG_TRACKS",
        }
    }
}

/// Whether `RDG_DEBUG_<TOPIC>` is set, to anything.
pub fn debug(topic: Topic) -> bool {
    std::env::var_os(topic.var()).is_some()
}

/// Whether `RDG_DEBUG_<TOPIC>` is set to exactly `value` (`RDG_DEBUG_ORTHO=costs`).
pub fn debug_is(topic: Topic, value: &str) -> bool {
    std::env::var(topic.var()).is_ok_and(|v| v == value)
}

/// Whether any `RDG_DEBUG_<TOPIC>` is set.
fn any_debug() -> bool {
    std::env::vars_os().any(|(name, _)| name.to_string_lossy().starts_with("RDG_DEBUG_"))
}

/// `RDG_THREADS=<n>`: how many threads may route candidate drawings at once (`1` is
/// serial); without it, as many as the machine runs. Any debug topic makes it 1, so a
/// trace reads in order. Changes the run time only, never the drawing.
pub fn threads() -> usize {
    if any_debug() {
        return 1;
    }
    value("RDG_THREADS")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, std::num::NonZero::get))
        .max(1)
}

fn set(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

fn value(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// `RDG_LEGACY_ROUTER=1`: the face-first heuristic planner alone, no search router.
pub fn legacy_router() -> bool {
    set("RDG_LEGACY_ROUTER")
}

/// `RDG_ROUTER=channels|composite|search|ortho`: force one router instead of scoring them
/// (`ortho` is the search router with no channel candidates built at all).
pub fn forced_router() -> Option<String> {
    value("RDG_ROUTER")
}

/// `RDG_NO_BUNDLE=1`: collectors' arrows keep their own lines instead of joining a trunk.
pub fn no_bundle() -> bool {
    set("RDG_NO_BUNDLE")
}

/// `RDG_NO_COMB=1`: a bundle's members keep their routed tails instead of dropping
/// straight from the bus where they can.
pub fn no_comb() -> bool {
    set("RDG_NO_COMB")
}

/// `RDG_NO_SPREAD=1`: skip the passes that part parallel legs, assign tracks and align
/// sibling turns.
pub fn no_spread() -> bool {
    set("RDG_NO_SPREAD")
}

/// `RDG_TRACKS=off`: leave the gaps between rows and columns to the spread pass alone.
pub fn tracks_off() -> bool {
    value("RDG_TRACKS").as_deref() == Some("off")
}

/// `RDG_REGRID=off`: the review keeps its chosen layout's routes as searched on the
/// one grid instead of judging the grids two px either way as well.
pub fn regrid_off() -> bool {
    value("RDG_REGRID").as_deref() == Some("off")
}

/// `RDG_NO_QUALITY_RETRY=1`: no wider retry of a layout that is over its crossing ceiling.
pub fn no_quality_retry() -> bool {
    set("RDG_NO_QUALITY_RETRY")
}

/// `RDG_NO_COMPACT=1`: no tighter-spacing try of a clean layout.
pub fn no_compaction() -> bool {
    set("RDG_NO_COMPACT")
}

/// `RDG_NO_COMPACT_PASS=1`: no compaction of the routed drawing (`render_core::compact`).
pub fn no_compact_pass() -> bool {
    set("RDG_NO_COMPACT_PASS")
}

/// `RDG_TITLES=tight|wide`: settle the tight-group-titles bet by hand.
pub fn forced_titles() -> Option<String> {
    value("RDG_TITLES")
}

/// `RDG_SIDE=on|off`: settle the side-columns bet by hand.
pub fn forced_side_columns() -> Option<String> {
    value("RDG_SIDE")
}

/// `RDG_FOLD=on|off`: settle the strip-fold bet by hand.
pub fn forced_fold() -> Option<String> {
    value("RDG_FOLD")
}

/// `RDG_TIERS=wide|plain`: settle the sub-flow-gaps-in-containers bet by hand.
pub fn forced_tiers() -> Option<String> {
    value("RDG_TIERS")
}

/// `RDG_PASS=on|off`: settle the pass-through-lanes bet by hand.
pub fn forced_pass_through() -> Option<String> {
    value("RDG_PASS")
}

/// `RDG_TUNE_<NAME>=<value>`: override one search-router weight for a tuning run
/// (`RDG_TUNE_W_BEND=40`); `default` is the shipped value.
pub fn tune(name: &str, default: f64) -> f64 {
    value(&format!("RDG_TUNE_{name}")).and_then(|v| v.parse().ok()).unwrap_or(default)
}
