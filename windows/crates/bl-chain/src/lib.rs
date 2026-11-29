//! Runs the filter graphs that the original BigLinux code builds. On Linux
//! PipeWire's filter-chain executes them; this crate is the part of it the
//! Windows port needs: an SPA-JSON reader, the builtin nodes, a LADSPA host
//! and the graph runner.

pub mod builtin;
pub mod graph;
pub mod ladspa;
pub mod plugin;
pub mod spa_json;

pub use graph::{Graph, GraphSpec, MAX_BLOCK};
pub use ladspa::SearchPath;
