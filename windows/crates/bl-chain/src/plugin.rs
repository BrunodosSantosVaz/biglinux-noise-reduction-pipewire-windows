//! The plugin model of PipeWire's filter-graph (`audio-plugin.h`): every node,
//! builtin or LADSPA, is a set of ports the host connects to buffers, then
//! `activate` and `run`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    In,
    Out,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Control,
}

#[derive(Debug, Clone)]
pub struct PortInfo {
    pub name: String,
    pub dir: Dir,
    pub kind: Kind,
    pub def: f32,
    pub min: f32,
    pub max: f32,
    /// Bounds and default are fractions of the sample rate (`SPA_FGA_HINT_SAMPLE_RATE`).
    pub sample_rate: bool,
}

impl PortInfo {
    pub fn audio(name: &str, dir: Dir) -> Self {
        Self {
            name: name.into(),
            dir,
            kind: Kind::Audio,
            def: 0.0,
            min: 0.0,
            max: 0.0,
            sample_rate: false,
        }
    }
    pub fn control(name: &str, dir: Dir, def: f32, min: f32, max: f32) -> Self {
        Self {
            name: name.into(),
            dir,
            kind: Kind::Control,
            def,
            min,
            max,
            sample_rate: false,
        }
    }
    pub fn rate_scaled(mut self) -> Self {
        self.sample_rate = true;
        self
    }

    /// `get_ranges` in filter-graph.c: default, min and max at `rate`.
    pub fn ranges(&self, rate: u32) -> (f32, f32, f32) {
        if self.sample_rate {
            let r = rate as f32;
            (self.def * r, self.min * r, self.max * r)
        } else {
            (self.def, self.min, self.max)
        }
    }
}

/// One instantiated node. Mirrors the LADSPA calling contract: the host owns
/// all buffers and passes raw pointers that stay valid for every `run`.
pub trait Plugin: Send {
    fn ports(&self) -> &[PortInfo];
    /// # Safety
    /// `data` must stay valid (for at least the block size samples, or one
    /// value for control ports) until it is reconnected or the plugin dropped.
    unsafe fn connect_port(&mut self, port: usize, data: *mut f32);
    fn activate(&mut self) {}
    fn run(&mut self, samples: usize);
}
