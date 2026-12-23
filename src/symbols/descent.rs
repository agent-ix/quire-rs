//! A walk over a syntax tree that keeps its place on the heap (FR-051-AC-75).
//!
//! The author chooses how deep a tree is, so no adapter calls itself for a child
//! node: a deep file would overflow the stack and abort the process.
//! `Node::parent` and `Node::prev_sibling` search from the root of the tree on
//! every call, which makes a deep file quadratic; [`Place`] answers both from the
//! walk itself.

use quire_code_extraction::tree_sitter::Node;

/// How many declarations that give their name to what they enclose may enclose
/// one another. The names and spans of nested declarations repeat each other, so
/// their size grows with the square of this depth.
#[allow(dead_code)] // Python alone needs no limit: its grammar refuses deep blocks.
pub(crate) const MAX_SCOPES: usize = 4096;

/// The per-file reason for a declaration below more than [`MAX_SCOPES`] others.
#[allow(dead_code)] // As above.
pub(crate) fn too_many_scopes(node: Node<'_>) -> String {
    format!(
        "line {}: this declaration is nested in {MAX_SCOPES} or more others",
        node.start_position().row + 1
    )
}

/// Where the walk goes from a node, with the state for what it finds there.
#[allow(dead_code)] // No adapter uses every form, and each adapter is a feature.
pub(crate) enum Below<'t, S> {
    /// To every child, named or not.
    All(S),
    /// To every named child.
    Named(S),
    /// To this child alone.
    Only(Node<'t>, S),
    /// To no child.
    Nothing,
    /// To no further node at all.
    Stop,
}

enum Take<'t> {
    All,
    Named,
    Only(Node<'t>),
}

/// The children of one node on the path from the root, and the one the walk is at.
#[derive(Clone, Copy)]
struct Level {
    start: usize,
    at: usize,
    end: usize,
}

/// A node together with its ancestors, and the siblings of each.
#[derive(Clone, Copy)]
pub(crate) struct Place<'a, 't> {
    nodes: &'a [Node<'t>],
    /// Never empty: the last level holds the node.
    levels: &'a [Level],
}

#[allow(dead_code)] // No adapter uses every method, and each adapter is a feature.
impl<'a, 't> Place<'a, 't> {
    fn level(self) -> Level {
        self.levels[self.levels.len() - 1]
    }

    pub(crate) fn node(self) -> Node<'t> {
        self.nodes[self.level().at]
    }

    /// The siblings before the node, named or not, in source order.
    pub(crate) fn before(self) -> &'a [Node<'t>] {
        let level = self.level();
        &self.nodes[level.start..level.at]
    }

    /// The siblings after the node, named or not, in source order.
    pub(crate) fn after(self) -> &'a [Node<'t>] {
        let level = self.level();
        &self.nodes[level.at + 1..level.end]
    }

    /// The node together with all its siblings, in source order.
    pub(crate) fn siblings(self) -> &'a [Node<'t>] {
        let level = self.level();
        &self.nodes[level.start..level.end]
    }

    pub(crate) fn parent(self) -> Option<Self> {
        let levels = &self.levels[..self.levels.len() - 1];
        (!levels.is_empty()).then_some(Self { levels, ..self })
    }

    /// The number of ancestors.
    pub(crate) fn depth(self) -> usize {
        self.levels.len() - 1
    }

    /// The ancestor that itself has `depth` ancestors.
    pub(crate) fn ancestor(self, depth: usize) -> Self {
        Self {
            levels: &self.levels[..=depth],
            ..self
        }
    }
}

/// Visits `root` and what `visit` chooses below each node: a parent before its
/// children, and siblings in source order.
pub(crate) fn descend<'t, S>(
    root: Node<'t>,
    state: S,
    mut visit: impl FnMut(Place<'_, 't>, &S) -> Below<'t, S>,
) {
    let mut cursor = root.walk();
    let mut nodes = vec![root];
    let mut levels = vec![Level {
        start: 0,
        at: 0,
        end: 1,
    }];
    let mut states = vec![(Take::All, state)];
    while let (Some(level), Some((take, state))) = (levels.last_mut(), states.last()) {
        if level.at == level.end {
            nodes.truncate(level.start);
            levels.pop();
            states.pop();
            if let Some(outer) = levels.last_mut() {
                outer.at += 1;
            }
            continue;
        }
        let node = nodes[level.at];
        let taken = match take {
            Take::All => true,
            Take::Named => node.is_named(),
            Take::Only(child) => node == *child,
        };
        if !taken {
            level.at += 1;
            continue;
        }
        let place = Place {
            nodes: &nodes,
            levels: &levels,
        };
        let next = match visit(place, state) {
            Below::All(state) => (Take::All, state),
            Below::Named(state) => (Take::Named, state),
            Below::Only(child, state) => (Take::Only(child), state),
            Below::Nothing => {
                if let Some(level) = levels.last_mut() {
                    level.at += 1;
                }
                continue;
            }
            Below::Stop => return,
        };
        let start = nodes.len();
        nodes.extend(node.children(&mut cursor));
        levels.push(Level {
            start,
            at: start,
            end: nodes.len(),
        });
        states.push(next);
    }
}
