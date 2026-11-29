//! The graph-building half of the original `pipeline` module. The original
//! `pipeline.rs` root also writes the configs and drives systemd/PipeWire;
//! that half is Linux-only and is replaced by the Windows runtime.

#[path = "../../../../src/pipeline"]
mod upstream {
    pub mod echo_cancel;
    pub mod gain_safety;
    pub mod graph;
    pub mod mic;
    pub mod nodes;
    pub mod output;
}

#[allow(unused_imports)]
pub(crate) use upstream::gain_safety::{mic_headroom, output_headroom};
#[allow(unused_imports)]
pub(crate) use upstream::mic::mic_min_snr_gate_db;
#[allow(unused_imports)]
pub(crate) use upstream::echo_cancel::{AEC_LIBRARY, AEC_NODE_LATENCY};
pub use upstream::echo_cancel::{EC_CAPTURE_NODE_NAME, EC_SOURCE_NAME, ECHO_CANCEL_CONF_FILE};
pub use upstream::mic::{
    MIC_CAPTURE_NODE_NAME, MIC_CONF_FILE, MIC_DESCRIPTION, MIC_NODE_NAME, ai_node_in_mic_chain,
    build_mic_conf, cascade_mic_off, mic_chain_wanted,
};
pub use upstream::output::{
    OUTPUT_CONF_FILE, OUTPUT_DESCRIPTION, OUTPUT_NODE_NAME, build_output_conf,
    output_ai_processing,
};
