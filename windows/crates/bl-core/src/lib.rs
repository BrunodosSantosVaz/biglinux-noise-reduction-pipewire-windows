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

pub mod pipeline;
