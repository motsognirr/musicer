//! The processing graph the audio thread executes (spec §8.6.1).

use musicer_engine_api::{
    AudioBuffer, Event, MAX_BLOCK, MAX_EVENTS_PER_NODE, NodeKey, ProcessContext, ProcessStatus,
    Processor, TransportInfo, push_event,
};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// One node: a processor, its inputs and its pre-allocated buffers.
pub struct Node {
    key: NodeKey,
    processor: Option<Box<dyn Processor>>,
    /// Take the processor from the previous plan at swap time.
    carry: bool,
    /// Indices of earlier nodes whose outputs are summed into this node.
    inputs: Vec<usize>,
    output: AudioBuffer,
    output_silent: bool,
    events: Vec<Event>,
    sleeping: bool,
    failed: bool,
}

impl Node {
    /// A node with a new, already activated processor.
    pub fn new(key: NodeKey, processor: Box<dyn Processor>, inputs: Vec<usize>) -> Self {
        Self::build(key, Some(processor), false, inputs)
    }

    /// A node whose processor carries over from the current plan.
    pub fn carried(key: NodeKey, inputs: Vec<usize>) -> Self {
        Self::build(key, None, true, inputs)
    }

    fn build(
        key: NodeKey,
        processor: Option<Box<dyn Processor>>,
        carry: bool,
        inputs: Vec<usize>,
    ) -> Self {
        Self {
            key,
            processor,
            carry,
            inputs,
            output: AudioBuffer::new(2, MAX_BLOCK),
            output_silent: true,
            events: Vec::with_capacity(MAX_EVENTS_PER_NODE),
            sleeping: false,
            failed: false,
        }
    }

    pub fn key(&self) -> NodeKey {
        self.key
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum PlanError {
    #[error("node {0:?} reads from a node that does not run before it")]
    NotTopological(NodeKey),
    #[error("node key {0:?} appears twice")]
    DuplicateKey(NodeKey),
    #[error("the plan has no master node")]
    NoMaster,
}

pub struct RenderPlan {
    nodes: Vec<Node>,
    /// `(key, node index)` sorted by key, for lookups without allocation.
    index: Vec<(NodeKey, usize)>,
    master: usize,
    metronome: Option<usize>,
    scratch: AudioBuffer,
    generation: u64,
}

impl RenderPlan {
    /// `nodes` must be in execution order: every input index is lower than
    /// the node's own index.
    pub fn new(nodes: Vec<Node>, generation: u64) -> Result<Self, PlanError> {
        for (i, n) in nodes.iter().enumerate() {
            if n.inputs.iter().any(|&src| src >= i) {
                return Err(PlanError::NotTopological(n.key));
            }
        }
        let mut index: Vec<(NodeKey, usize)> =
            nodes.iter().enumerate().map(|(i, n)| (n.key, i)).collect();
        index.sort_by_key(|(k, _)| *k);
        if let Some(w) = index.windows(2).find(|w| w[0].0 == w[1].0) {
            return Err(PlanError::DuplicateKey(w[0].0));
        }
        let find = |k| {
            index
                .binary_search_by_key(&k, |(key, _)| *key)
                .ok()
                .map(|i| index[i].1)
        };
        let master = find(NodeKey::Master).ok_or(PlanError::NoMaster)?;
        let metronome = find(NodeKey::Metronome);
        Ok(Self {
            nodes,
            index,
            master,
            metronome,
            scratch: AudioBuffer::new(2, MAX_BLOCK),
            generation,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn keys(&self) -> impl Iterator<Item = NodeKey> + '_ {
        self.nodes.iter().map(|n| n.key)
    }

    pub(crate) fn find(&self, key: NodeKey) -> Option<usize> {
        self.index
            .binary_search_by_key(&key, |(k, _)| *k)
            .ok()
            .map(|i| self.index[i].1)
    }

    pub(crate) fn metronome(&self) -> Option<usize> {
        self.metronome
    }

    /// Queues an event for `node`. Returns false if the node is unknown or
    /// its event list is full.
    pub(crate) fn push_event_at(&mut self, node: usize, event: Event) -> bool {
        push_event(&mut self.nodes[node].events, event)
    }

    pub(crate) fn push_event(&mut self, key: NodeKey, event: Event) -> bool {
        match self.find(key) {
            Some(i) => self.push_event_at(i, event),
            None => false,
        }
    }

    /// Moves processors for carried nodes out of `old`. Real-time safe.
    pub(crate) fn take_processors_from(&mut self, old: &mut RenderPlan) {
        for node in self
            .nodes
            .iter_mut()
            .filter(|n| n.carry && n.processor.is_none())
        {
            if let Some(i) = old.find(node.key) {
                let src = &mut old.nodes[i];
                node.processor = src.processor.take();
                node.sleeping = src.sleeping;
                node.failed = src.failed;
                // Events queued for the old node (parameter changes) follow it.
                for e in src.events.drain(..) {
                    push_event(&mut node.events, e);
                }
            }
        }
    }

    pub(crate) fn clear_events(&mut self) {
        for n in &mut self.nodes {
            n.events.clear();
        }
    }

    /// Runs every node once. Returns the number of nodes that failed
    /// (panicked) during this block.
    pub(crate) fn run(&mut self, frames: usize, transport: &TransportInfo) -> u32 {
        let mut failures = 0;
        let RenderPlan { nodes, scratch, .. } = self;
        for i in 0..nodes.len() {
            let (before, rest) = nodes.split_at_mut(i);
            let node = &mut rest[0];
            scratch.clear(frames);
            let mut input_silent = true;
            for &src in &node.inputs {
                let s = &before[src];
                if !s.output_silent {
                    scratch.add_from(&s.output, frames);
                    input_silent = false;
                }
            }
            let idle = node.sleeping && input_silent && node.events.is_empty();
            if idle || node.failed || node.processor.is_none() {
                if !node.output_silent {
                    node.output.clear(frames);
                    node.output_silent = true;
                }
                continue;
            }
            node.events
                .sort_unstable_by_key(|e| (e.offset, e.kind.order()));
            let processor = node.processor.as_mut().expect("checked above");
            let mut ctx = ProcessContext {
                input: scratch,
                output: &mut node.output,
                events: &node.events,
                transport,
                frames,
            };
            match catch_unwind(AssertUnwindSafe(|| processor.process(&mut ctx))) {
                Ok(status) => {
                    node.sleeping = status == ProcessStatus::Sleep;
                    node.output_silent = false;
                }
                Err(_) => {
                    // The processor is left in place and dropped with the
                    // plan on the collector thread, never here.
                    node.failed = true;
                    node.output.clear(frames);
                    node.output_silent = true;
                    failures += 1;
                }
            }
        }
        failures
    }

    pub(crate) fn mix_outputs_into(&self, out: &mut AudioBuffer, frames: usize) {
        let master = &self.nodes[self.master];
        if !master.output_silent {
            out.add_from(&master.output, frames);
        }
        if let Some(m) = self.metronome {
            let n = &self.nodes[m];
            if !n.output_silent {
                out.add_from(&n.output, frames);
            }
        }
    }
}
