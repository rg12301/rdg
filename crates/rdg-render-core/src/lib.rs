//! Shared style resolution, typography, and edge-routing geometry consumed by every
//! `rdg` render backend (draw.io, SVG).
//!
//! Each backend encodes the results into its own output format; this crate is where the
//! two backends can't drift apart on what a given node type or edge style *means*.

pub mod annotate;
pub mod canvas;
pub mod frame;
pub mod lineup;
pub mod look;
pub mod channels;
pub mod compact;
pub mod ortho;
pub mod polish;
pub mod review;
pub mod routing;
pub mod siblings;
pub mod sides;
pub mod spread;
pub mod tiers;
pub mod tracks;
pub mod trunk;
pub mod style;
pub mod surface;
pub mod theme;
pub mod typography;
