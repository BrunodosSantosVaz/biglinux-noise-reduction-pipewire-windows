//! The filter graph: parses the `filter.graph` the original code renders and
//! runs it, as `filter-graph.c` does — nodes in link order, one buffer per
//! output port, unconnected inputs reading silence, controls clamped to the
//! port range.

use crate::builtin;
use crate::ladspa::{Loaded, SearchPath};
use crate::plugin::{Dir, Kind, Plugin};
use crate::spa_json::{self, Value};
use std::collections::HashMap;

/// Largest block `process` hands a node; longer requests are split.
pub const MAX_BLOCK: usize = 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct NodeSpec {
    pub kind: String,
    pub name: String,
    pub plugin: String,
    pub label: String,
    pub control: Vec<(String, f32)>,
    pub config: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphSpec {
    pub nodes: Vec<NodeSpec>,
    /// (output node, port) → (input node, port).
    pub links: Vec<((String, String), (String, String))>,
    pub inputs: Vec<(String, String)>,
    pub outputs: Vec<(String, String)>,
    /// The whole parsed config (capture/playback props, AEC args…).
    pub root: Value,
}

fn port_ref(s: &str) -> Result<(String, String), String> {
    let (n, p) = s.split_once(':').ok_or_else(|| format!("bad port reference {s}"))?;
    Ok((n.to_string(), p.to_string()))
}

impl GraphSpec {
    /// Parses a module args body as `build_mic_conf`/`build_output_conf` render it.
    pub fn parse(conf: &str) -> Result<Self, String> {
        let root = spa_json::parse(conf)?;
        let g = root.get("filter.graph").ok_or("no filter.graph")?;
        let mut nodes = Vec::new();
        for n in g.get("nodes").and_then(Value::as_array).unwrap_or_default() {
            let s = |k: &str| n.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let control = n
                .get("control")
                .and_then(Value::as_object)
                .unwrap_or_default()
                .iter()
                .map(|(k, v)| Ok((k.clone(), v.as_f32().ok_or(format!("control {k}"))?)))
                .collect::<Result<Vec<_>, String>>()?;
            nodes.push(NodeSpec {
                kind: s("type"),
                name: s("name"),
                plugin: s("plugin"),
                label: s("label"),
                control,
                config: n.get("config").cloned(),
            });
        }
        let mut links = Vec::new();
        for l in g.get("links").and_then(Value::as_array).unwrap_or_default() {
            let o = l.get("output").and_then(Value::as_str).ok_or("link output")?;
            let i = l.get("input").and_then(Value::as_str).ok_or("link input")?;
            links.push((port_ref(o)?, port_ref(i)?));
        }
        let refs = |k: &str| -> Result<Vec<(String, String)>, String> {
            g.get(k)
                .and_then(Value::as_array)
                .unwrap_or_default()
                .iter()
                .map(|v| port_ref(v.as_str().unwrap_or("")))
                .collect()
        };
        Ok(Self {
            nodes,
            links,
            inputs: refs("inputs")?,
            outputs: refs("outputs")?,
            root,
        })
    }

    /// Everything but control values: two specs with the same topology can be
    /// switched by live control updates, without rebuilding the graph.
    pub fn same_topology(&self, other: &Self) -> bool {
        self.links == other.links
            && self.inputs == other.inputs
            && self.outputs == other.outputs
            && self.nodes.len() == other.nodes.len()
            && self.nodes.iter().zip(&other.nodes).all(|(a, b)| {
                a.kind == b.kind
                    && a.name == b.name
                    && a.plugin == b.plugin
                    && a.label == b.label
                    && a.config == b.config
                    && a.control.iter().map(|c| &c.0).eq(b.control.iter().map(|c| &c.0))
            })
    }
}

struct RunNode {
    name: String,
    plugin: Box<dyn Plugin>,
    /// One value per port; control ports point here.
    controls: Box<[f32]>,
    /// Port index → buffer index for audio ports.
    audio: Vec<Option<usize>>,
}

/// A runnable graph at one sample rate.
pub struct Graph {
    nodes: Vec<RunNode>,
    buffers: Vec<Box<[f32]>>,
    /// Buffers the graph inputs are copied into.
    in_bufs: Vec<usize>,
    out_bufs: Vec<usize>,
    rate: u32,
}

const SILENCE: usize = 0;

impl Graph {
    pub fn build(spec: &GraphSpec, rate: u32, search: &SearchPath) -> Result<Self, String> {
        let mut libs: HashMap<(String, String), Loaded> = HashMap::new();
        let mut nodes = Vec::new();
        for n in &spec.nodes {
            let plugin: Box<dyn Plugin> = match n.kind.as_str() {
                "builtin" => builtin::make(&n.label, n.config.as_ref(), rate)
                    .ok_or_else(|| format!("builtin {} not ported", n.label))??,
                "ladspa" => {
                    let key = (n.plugin.clone(), n.label.clone());
                    if !libs.contains_key(&key) {
                        let path = search.resolve(&n.plugin);
                        libs.insert(key.clone(), Loaded::open(&path, &n.label)?);
                    }
                    Box::new(libs[&key].instantiate(rate).map_err(|e| format!("{}: {e}", n.name))?)
                }
                other => return Err(format!("node type {other} not supported")),
            };
            let ports = plugin.ports();
            let mut controls = vec![0.0f32; ports.len()].into_boxed_slice();
            for (i, p) in ports.iter().enumerate() {
                if p.kind == Kind::Control {
                    controls[i] = p.ranges(rate).0;
                }
            }
            let mut node = RunNode {
                name: n.name.clone(),
                audio: vec![None; ports.len()],
                plugin,
                controls,
            };
            for (k, v) in &n.control {
                set_control(&mut node, k, *v, rate)
                    .ok_or_else(|| format!("{}: no control port {k}", n.name))?;
            }
            nodes.push(node);
        }

        // Buffer 0 is shared silence for unconnected inputs.
        let mut buffers: Vec<Box<[f32]>> = vec![vec![0.0; MAX_BLOCK].into_boxed_slice()];
        let find = |nodes: &[RunNode], node: &str, port: &str, dir: Dir| -> Result<(usize, usize), String> {
            let ni = nodes
                .iter()
                .position(|x| x.name == node)
                .ok_or_else(|| format!("no node {node}"))?;
            let pi = nodes[ni]
                .plugin
                .ports()
                .iter()
                .position(|p| p.name == port && p.dir == dir && p.kind == Kind::Audio)
                .ok_or_else(|| format!("no audio port {node}:{port}"))?;
            Ok((ni, pi))
        };
        // Every audio output gets its own buffer.
        for node in nodes.iter_mut() {
            for (pi, p) in node.plugin.ports().iter().enumerate() {
                if p.kind == Kind::Audio && p.dir == Dir::Out {
                    buffers.push(vec![0.0; MAX_BLOCK].into_boxed_slice());
                    node.audio[pi] = Some(buffers.len() - 1);
                }
            }
        }
        // Links point inputs at their source's buffer.
        let mut deps: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        for ((on, op), (inn, ip)) in &spec.links {
            let (oi, opi) = find(&nodes, on, op, Dir::Out)?;
            let (ii, ipi) = find(&nodes, inn, ip, Dir::In)?;
            if nodes[ii].audio[ipi].is_some() {
                return Err(format!("{inn}:{ip} has two links (mixing is not ported)"));
            }
            nodes[ii].audio[ipi] = nodes[oi].audio[opi];
            deps[ii].push(oi);
        }
        let mut in_bufs = Vec::new();
        for (n, p) in &spec.inputs {
            let (ni, pi) = find(&nodes, n, p, Dir::In)?;
            buffers.push(vec![0.0; MAX_BLOCK].into_boxed_slice());
            nodes[ni].audio[pi] = Some(buffers.len() - 1);
            in_bufs.push(buffers.len() - 1);
        }
        let mut out_bufs = Vec::new();
        for (n, p) in &spec.outputs {
            let (ni, pi) = find(&nodes, n, p, Dir::Out)?;
            out_bufs.push(nodes[ni].audio[pi].expect("outputs have buffers"));
        }

        // Topological order (filter-graph.c sorts the same way).
        let mut order = Vec::with_capacity(nodes.len());
        let mut done = vec![false; nodes.len()];
        while order.len() < nodes.len() {
            let before = order.len();
            for i in 0..nodes.len() {
                if !done[i] && deps[i].iter().all(|&d| done[d]) {
                    done[i] = true;
                    order.push(i);
                }
            }
            if order.len() == before {
                return Err("graph has a cycle".into());
            }
        }
        let mut slots: Vec<Option<RunNode>> = nodes.into_iter().map(Some).collect();
        let mut nodes: Vec<RunNode> = order.into_iter().map(|i| slots[i].take().unwrap()).collect();

        // Connect and activate.
        for node in nodes.iter_mut() {
            let nports = node.plugin.ports().len();
            for pi in 0..nports {
                let p = &node.plugin.ports()[pi];
                let ptr = match p.kind {
                    Kind::Control => &mut node.controls[pi] as *mut f32,
                    Kind::Audio => {
                        let b = node.audio[pi].unwrap_or(SILENCE);
                        // Unconnected outputs still need somewhere to write.
                        let b = if p.dir == Dir::Out && node.audio[pi].is_none() {
                            buffers.push(vec![0.0; MAX_BLOCK].into_boxed_slice());
                            buffers.len() - 1
                        } else {
                            b
                        };
                        buffers[b].as_mut_ptr()
                    }
                };
                // SAFETY: control storage and buffers are boxed slices owned by
                // this graph, never reallocated after this point.
                unsafe { node.plugin.connect_port(pi, ptr) };
            }
            node.plugin.activate();
        }
        Ok(Self {
            nodes,
            buffers,
            in_bufs,
            out_bufs,
            rate,
        })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn n_inputs(&self) -> usize {
        self.in_bufs.len()
    }
    pub fn n_outputs(&self) -> usize {
        self.out_bufs.len()
    }

    /// Runs `inputs` (one slice per graph input) through the graph into
    /// `outputs` (one per graph output), all the same length.
    pub fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        let n = outputs.first().map_or(0, |o| o.len());
        let mut off = 0;
        while off < n {
            let len = MAX_BLOCK.min(n - off);
            for (k, &b) in self.in_bufs.iter().enumerate() {
                let dst = &mut self.buffers[b][..len];
                match inputs.get(k) {
                    Some(src) => dst.copy_from_slice(&src[off..off + len]),
                    None => dst.fill(0.0),
                }
            }
            for node in &mut self.nodes {
                node.plugin.run(len);
            }
            for (k, &b) in self.out_bufs.iter().enumerate() {
                if let Some(o) = outputs.get_mut(k) {
                    o[off..off + len].copy_from_slice(&self.buffers[b][..len]);
                }
            }
            off += len;
        }
    }

    /// Live control update (`port_set_control_value`): clamped to the range.
    pub fn set_control(&mut self, node: &str, port: &str, value: f32) -> bool {
        let rate = self.rate;
        self.nodes
            .iter_mut()
            .find(|n| n.name == node)
            .and_then(|n| set_control(n, port, value, rate))
            .is_some()
    }

    /// Applies every control value of `spec` (same topology) live.
    pub fn apply_controls(&mut self, spec: &GraphSpec) {
        for n in &spec.nodes {
            for (k, v) in &n.control {
                self.set_control(&n.name, k, *v);
            }
        }
    }

    /// An output control port's value, e.g. a plugin's `latency`.
    pub fn read_control(&self, node: &str, port: &str) -> Option<f32> {
        let n = self.nodes.iter().find(|n| n.name == node)?;
        let i = n.plugin.ports().iter().position(|p| p.name == port && p.kind == Kind::Control)?;
        Some(n.controls[i])
    }
}

fn set_control(node: &mut RunNode, port: &str, value: f32, rate: u32) -> Option<()> {
    let ports = node.plugin.ports();
    let i = ports
        .iter()
        .position(|p| p.name == port && p.dir == Dir::In && p.kind == Kind::Control)?;
    let (_, min, max) = ports[i].ranges(rate);
    node.controls[i] = value.clamp(min, max);
    Some(())
}
