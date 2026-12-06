//! The undo history tree (spec §6.5.2, §7.19, §8.5).
//!
//! Every state is a stored `Arc<Document>`, so undo can never drift out of
//! sync with redo. Undoing and then editing starts a new branch instead of
//! discarding the redo path.

use crate::command::{Command, CommandError};
use crate::document::Document;
use std::sync::Arc;
use std::time::SystemTime;

/// Identifies one continuous gesture (a knob drag, a fader move). Commands
/// in the same gesture coalesce into one undo step.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GestureId(pub u64);

#[derive(Debug)]
struct Node {
    doc: Arc<Document>,
    parent: Option<usize>,
    children: Vec<usize>,
    /// The child that redo follows: the most recently created or visited.
    preferred: Option<usize>,
    label: String,
    gesture: Option<GestureId>,
    created: SystemTime,
    seq: u64,
}

/// A read-only view of one history node, for a history panel.
#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub index: usize,
    pub parent: Option<usize>,
    pub label: String,
    pub created: SystemTime,
    pub is_current: bool,
}

#[derive(Debug)]
pub struct History {
    nodes: Vec<Option<Node>>,
    root: usize,
    current: usize,
    live: usize,
    max_nodes: usize,
    seq: u64,
}

impl History {
    pub const DEFAULT_MAX_NODES: usize = 500;

    pub fn new(doc: Document) -> Self {
        Self::with_limit(doc, Self::DEFAULT_MAX_NODES)
    }

    pub fn with_limit(doc: Document, max_nodes: usize) -> Self {
        let root = Node {
            doc: Arc::new(doc),
            parent: None,
            children: Vec::new(),
            preferred: None,
            label: "Open project".into(),
            gesture: None,
            created: SystemTime::now(),
            seq: 0,
        };
        Self {
            nodes: vec![Some(root)],
            root: 0,
            current: 0,
            live: 1,
            max_nodes: max_nodes.max(2),
            seq: 0,
        }
    }

    fn node(&self, i: usize) -> &Node {
        self.nodes[i].as_ref().expect("live history node")
    }

    fn node_mut(&mut self, i: usize) -> &mut Node {
        self.nodes[i].as_mut().expect("live history node")
    }

    pub fn current(&self) -> &Arc<Document> {
        &self.node(self.current).doc
    }

    pub fn current_index(&self) -> usize {
        self.current
    }

    /// Applies `cmd` to the current document. Returns `Ok(false)` if the
    /// command changed nothing (no history entry is made).
    ///
    /// With a `gesture`, consecutive commands of that gesture replace the
    /// current entry instead of adding new ones.
    pub fn apply(
        &mut self,
        cmd: &Command,
        gesture: Option<GestureId>,
        label: Option<String>,
    ) -> Result<bool, CommandError> {
        let new = cmd.apply(self.current())?;
        debug_assert_eq!(new.validate(), Ok(()), "command {cmd:?} broke an invariant");
        if new == **self.current() {
            return Ok(false);
        }
        let label = label.unwrap_or_else(|| cmd.label());
        let cur = self.node(self.current);
        let coalesce = gesture.is_some()
            && cur.gesture == gesture
            && cur.children.is_empty()
            && self.current != self.root;
        if coalesce {
            let n = self.node_mut(self.current);
            n.doc = Arc::new(new);
            n.label = label;
            return Ok(true);
        }
        self.seq += 1;
        let idx = self.nodes.len();
        self.nodes.push(Some(Node {
            doc: Arc::new(new),
            parent: Some(self.current),
            children: Vec::new(),
            preferred: None,
            label,
            gesture,
            created: SystemTime::now(),
            seq: self.seq,
        }));
        let parent = self.current;
        let p = self.node_mut(parent);
        p.children.push(idx);
        p.preferred = Some(idx);
        self.current = idx;
        self.live += 1;
        self.prune();
        Ok(true)
    }

    pub fn can_undo(&self) -> bool {
        self.node(self.current).parent.is_some()
    }

    pub fn can_redo(&self) -> bool {
        !self.node(self.current).children.is_empty()
    }

    /// Label of the step `undo` would revert.
    pub fn undo_label(&self) -> Option<&str> {
        self.can_undo()
            .then(|| self.node(self.current).label.as_str())
    }

    /// Label of the step `redo` would re-apply.
    pub fn redo_label(&self) -> Option<&str> {
        self.redo_target().map(|i| self.node(i).label.as_str())
    }

    fn redo_target(&self) -> Option<usize> {
        let n = self.node(self.current);
        n.preferred.or_else(|| n.children.last().copied())
    }

    pub fn undo(&mut self) -> bool {
        match self.node(self.current).parent {
            Some(p) => {
                let cur = self.current;
                self.node_mut(p).preferred = Some(cur);
                self.current = p;
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo_target() {
            Some(c) => {
                self.current = c;
                true
            }
            None => false,
        }
    }

    /// Jumps to any node in the tree.
    pub fn goto(&mut self, index: usize) -> bool {
        if self.nodes.get(index).is_some_and(Option::is_some) {
            // Make redo from each ancestor lead back here.
            let mut child = index;
            while let Some(p) = self.node(child).parent {
                self.node_mut(p).preferred = Some(child);
                child = p;
            }
            self.current = index;
            true
        } else {
            false
        }
    }

    pub fn entries(&self) -> Vec<HistoryEntry> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                n.as_ref().map(|n| HistoryEntry {
                    index: i,
                    parent: n.parent,
                    label: n.label.clone(),
                    created: n.created,
                    is_current: i == self.current,
                })
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    fn on_current_path(&self, mut i: usize, target: usize) -> bool {
        loop {
            if i == target {
                return true;
            }
            match self.node(i).parent {
                Some(p) => i = p,
                None => return false,
            }
        }
    }

    /// Keeps the tree within `max_nodes`: drops the oldest root while it has
    /// a single child, otherwise the oldest leaf that is not an ancestor of
    /// the current state.
    fn prune(&mut self) {
        while self.live > self.max_nodes {
            let root = self.node(self.root);
            if self.root != self.current && root.children.len() == 1 {
                let child = root.children[0];
                self.nodes[self.root] = None;
                self.node_mut(child).parent = None;
                self.root = child;
                self.live -= 1;
                continue;
            }
            let victim = self
                .nodes
                .iter()
                .enumerate()
                .filter_map(|(i, n)| n.as_ref().map(|n| (i, n)))
                .filter(|(i, n)| {
                    n.children.is_empty()
                        && *i != self.root
                        && !self.on_current_path(self.current, *i)
                })
                .min_by_key(|(_, n)| n.seq)
                .map(|(i, _)| i);
            let Some(v) = victim else { break };
            let parent = self.node(v).parent.expect("non-root has a parent");
            let p = self.node_mut(parent);
            p.children.retain(|&c| c != v);
            if p.preferred == Some(v) {
                p.preferred = p.children.last().copied();
            }
            self.nodes[v] = None;
            self.live -= 1;
        }
    }
}
