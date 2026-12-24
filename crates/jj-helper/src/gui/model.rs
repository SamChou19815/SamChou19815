use std::collections::{HashMap, HashSet};

use crate::dag::{Dag, Preview};
use crate::github::PrInfo;
use crate::tui::render::relative_time;

#[derive(Clone, Debug)]
pub struct GuiNode {
    pub id: String,
    pub commit_id: String,
    pub change_id: String,
    pub short_change: String,
    pub change_prefix_len: usize,
    pub short_commit: String,
    pub title: String,
    pub body: String,
    pub author_name: String,
    pub author_email: String,
    pub relative_time: String,
    pub bookmarks: Vec<String>,
    pub remote_bookmarks: Vec<String>,
    pub tags: Vec<String>,
    pub is_wc: bool,
    pub immutable: bool,
    pub empty: bool,
    pub conflict: bool,
    pub divergent: bool,
    pub trunk: bool,
    pub landed: bool,
    pub truncated: bool,
    pub lane: usize,
    pub row: usize,
    pub preview: Option<Preview>,
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub struct GuiEdge {
    pub from: String,
    pub to: String,
    pub from_lane: usize,
    pub elided: bool,
    pub ghost: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GraphModel {
    pub nodes: Vec<GuiNode>,
    pub edges: Vec<GuiEdge>,
    pub max_lanes: usize,
}

impl GraphModel {
    pub fn from_dag(dag: &Dag) -> Self {
        let (row_lanes, max_lanes) = lane_layout(dag);
        let landed = dag.landed();
        let mut nodes = Vec::with_capacity(dag.order.len());
        let mut edges = Vec::new();
        for (row, id) in dag.order.iter().enumerate() {
            let n = &dag.nodes[id];
            let c = &n.commit;
            for (p, elided) in &n.parents {
                if dag.nodes.contains_key(p) {
                    edges.push(GuiEdge {
                        from: id.clone(),
                        to: p.clone(),
                        from_lane: row_lanes[row],
                        elided: *elided,
                        ghost: id.starts_with("ghost:") || p.starts_with("ghost:"),
                    });
                }
            }
            nodes.push(GuiNode {
                id: id.clone(),
                commit_id: c.commit_id.clone(),
                change_id: c.change_id.clone(),
                short_change: c.short_change.clone(),
                change_prefix_len: c.change_prefix_len,
                short_commit: c.short_commit.clone(),
                title: c.title().to_string(),
                body: c.body(),
                author_name: c.author_name.clone(),
                author_email: c.author_email.clone(),
                relative_time: relative_time(&c.timestamp),
                bookmarks: c.bookmarks.clone(),
                remote_bookmarks: c.remote_bookmarks.clone(),
                tags: c.tags.clone(),
                is_wc: c.is_wc,
                immutable: c.immutable,
                empty: c.empty,
                conflict: c.conflict,
                divergent: c.divergent,
                trunk: c.trunk,
                landed: n.preview.is_none() && landed.contains(id),
                truncated: n.truncated,
                lane: row_lanes[row],
                row,
                preview: n.preview,
                note: n.note.clone(),
            });
        }
        GraphModel {
            nodes,
            edges,
            max_lanes,
        }
    }

    pub fn node(&self, id: &str) -> Option<&GuiNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn trunk_id(&self) -> Option<String> {
        self.nodes.iter().find(|n| n.trunk).map(|n| n.id.clone())
    }

    pub fn wc_id(&self) -> Option<String> {
        self.nodes.iter().find(|n| n.is_wc).map(|n| n.id.clone())
    }

    pub fn matches(&self, node: &GuiNode, query: &str, prs: &HashMap<String, PrInfo>) -> bool {
        if query.trim().is_empty() {
            return true;
        }
        let q = query.to_lowercase();
        if node.title.to_lowercase().contains(&q)
            || node.author_name.to_lowercase().contains(&q)
            || node.short_change.to_lowercase().contains(&q)
            || node.change_id.to_lowercase().contains(&q)
            || node.bookmarks.iter().any(|b| b.to_lowercase().contains(&q))
        {
            return true;
        }
        if let Some(pr) = pr_for(node, prs) {
            if pr.title.to_lowercase().contains(&q) || format!("#{}", pr.number).contains(&q) {
                return true;
            }
        }
        false
    }

    pub fn matching_ids(
        &self,
        query: &str,
        prs: &HashMap<String, PrInfo>,
    ) -> Option<HashSet<String>> {
        if query.trim().is_empty() {
            return None;
        }
        Some(
            self.nodes
                .iter()
                .filter(|n| self.matches(n, query, prs))
                .map(|n| n.id.clone())
                .collect(),
        )
    }
}

fn lane_layout(dag: &Dag) -> (Vec<usize>, usize) {
    let mut lanes: Vec<Option<String>> = vec![];
    let mut row_lanes = Vec::with_capacity(dag.order.len());
    let mut max_lanes = 1usize;
    for id in &dag.order {
        let node = &dag.nodes[id];
        let matching: Vec<usize> = lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.as_ref() == Some(id))
            .map(|(i, _)| i)
            .collect();
        let col = match matching.first() {
            Some(&c) => c,
            None => match lanes.iter().position(|l| l.is_none()) {
                Some(free) => free,
                None => {
                    lanes.push(None);
                    lanes.len() - 1
                }
            },
        };
        for &m in matching.iter().skip(1) {
            lanes[m] = None;
        }
        lanes[col] = node.parents.first().map(|p| p.0.clone());
        for (p, _) in node.parents.iter().skip(1) {
            if lanes
                .iter()
                .enumerate()
                .any(|(i, l)| i != col && l.as_ref() == Some(p))
            {
                continue;
            }
            let k = match lanes
                .iter()
                .enumerate()
                .position(|(i, l)| i > col && l.is_none())
            {
                Some(k) => k,
                None => {
                    lanes.push(None);
                    lanes.len() - 1
                }
            };
            lanes[k] = Some(p.clone());
        }
        row_lanes.push(col);
        while lanes.last().is_some_and(|l| l.is_none()) {
            lanes.pop();
        }
        max_lanes = max_lanes.max(lanes.len()).max(col + 1);
    }
    (row_lanes, max_lanes)
}

pub fn pr_for<'a>(node: &GuiNode, prs: &'a HashMap<String, PrInfo>) -> Option<&'a PrInfo> {
    let found: Vec<&PrInfo> = node.bookmarks.iter().filter_map(|b| prs.get(b)).collect();
    found
        .iter()
        .find(|p| p.is_open())
        .or(found.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_model_has_lanes_and_ordered_parent_edges() {
        let d = crate::dag::tests::graph(&[
            ("@c", &["b"]),
            ("b", &["a"]),
            ("x", &["T"]),
            ("a", &["T"]),
            ("T", &[]),
        ]);
        let m = GraphModel::from_dag(&d);
        assert_eq!(m.nodes.len(), 5);
        assert!(m.max_lanes >= 2);
        for e in &m.edges {
            let from = m.node(&e.from).unwrap();
            let to = m.node(&e.to).unwrap();
            assert!(to.row > from.row);
        }
        assert!(m.matches(&m.nodes[0], &m.nodes[0].short_change, &HashMap::new()));
    }
}
