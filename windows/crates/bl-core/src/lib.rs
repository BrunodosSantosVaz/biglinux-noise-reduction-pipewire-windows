//! The BigLinux "Filtrar ruídos" settings model and filter-graph builders,
//! compiled straight from the original sources in
//! `biglinux-noise-reduction-pipewire` (nothing copied, nothing rewritten).
//!
//! On Linux those builders render PipeWire filter-chain configs that PipeWire
//! executes; on Windows the `bl-chain` crate executes the same graphs.

#![allow(dead_code)]

#[path = "../../../../src"]
mod upstream {
    pub mod config;
    pub mod gain_policy;
}

pub use upstream::{config, gain_policy};

/// The original's level controller (`src/agc/`, unchanged) and the Windows
/// driver that feeds it. The driver is a child of the controller's module
/// because the controller's items are `pub(super)`.
#[path = "../../../../src/agc"]
pub mod agc {
    mod control;
    mod features;
    #[path = "../../windows/crates/bl-core/src/level.rs"]
    pub mod level;
}
pub use agc::level;

pub mod pipeline;
