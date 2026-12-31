//! Cross-platform accessibility tree normalizer and short label mapper (`@e1`, `@e2`, ...).
//!
//! Keeps raw HarmonyOS / Android UI dumps compact for the LLM and provides a label-to-bounds
//! lookup map so coordinate fallback works seamlessly when a semantic click isn't supported.

use std::collections::BTreeMap;

use agent_proto::{Bounds, UiNode};
use serde::{Deserialize, Serialize};

/// Platform-agnostic raw node shape emitted by HarmonyOS or Android tree collectors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawUiNode {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub content_desc: Option<String>,
    pub bounds: Bounds,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub clickable: bool,
    #[serde(default)]
    pub scrollable: bool,
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub children: Vec<RawUiNode>,
}

fn default_true() -> bool {
    true
}

/// Label-to-node metadata mapping generated alongside normalized trees.
#[derive(Debug, Clone, Default)]
pub struct UiLabelMap {
    nodes: BTreeMap<String, Bounds>,
}

impl UiLabelMap {
    pub fn get_bounds(&self, label: &str) -> Option<Bounds> {
        self.nodes.get(label).copied()
    }

    pub fn center_point(&self, label: &str) -> Option<(i32, i32)> {
        self.nodes.get(label).map(|b| {
            let cx = b.left + (b.right - b.left) / 2;
            let cy = b.top + (b.bottom - b.top) / 2;
            (cx, cy)
        })
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// Normalizes a raw accessibility tree, assigning short sequential labels (`@e1`, `@e2`, ...)
/// to visible interactive or text-bearing nodes while dropping noisy invisible wrappers.
pub fn normalize_ui_tree(raw: &RawUiNode) -> (Vec<UiNode>, UiLabelMap) {
    let mut counter: usize = 0;
    let mut labels = UiLabelMap::default();
    let roots = collect_meaningful(raw, &mut counter, &mut labels);
    (roots, labels)
}

fn collect_meaningful(
    raw: &RawUiNode,
    counter: &mut usize,
    labels: &mut UiLabelMap,
) -> Vec<UiNode> {
    if !raw.visible {
        return Vec::new();
    }

    let mut children = Vec::new();
    for child in &raw.children {
        children.extend(collect_meaningful(child, counter, labels));
    }

    let has_area = raw.bounds.right > raw.bounds.left && raw.bounds.bottom > raw.bounds.top;
    let clean_text = raw
        .text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let clean_desc = raw
        .content_desc
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let is_interactive = raw.clickable || raw.scrollable || raw.editable;
    let is_meaningful = has_area && (is_interactive || clean_text.is_some() || clean_desc.is_some());

    if is_meaningful {
        *counter += 1;
        let id = format!("@e{counter}");
        labels.nodes.insert(id.clone(), raw.bounds);
        vec![UiNode {
            id,
            role: if raw.role.trim().is_empty() {
                "node".to_owned()
            } else {
                raw.role.trim().to_owned()
            },
            text: clean_text,
            content_desc: clean_desc,
            bounds: raw.bounds,
            clickable: raw.clickable,
            scrollable: raw.scrollable,
            editable: raw.editable,
            enabled: raw.enabled,
            children,
        }]
    } else {
        // Hoist meaningful descendants past pure layout containers.
        children
    }
}

/// Renders normalized UI nodes into a compact line-oriented representation for LLM context.
pub fn render_compact_tree(nodes: &[UiNode]) -> String {
    let mut out = String::new();
    for node in nodes {
        write_node(node, 0, &mut out);
    }
    out
}

fn write_node(node: &UiNode, depth: usize, out: &mut String) {
    for _ in 0..depth {
        out.push_str("  ");
    }
    let mut flags = Vec::new();
    flags.push(node.role.as_str());
    if node.clickable {
        flags.push("clickable");
    }
    if node.editable {
        flags.push("editable");
    }
    if node.scrollable {
        flags.push("scrollable");
    }
    if !node.enabled {
        flags.push("disabled");
    }
    out.push_str(&format!("{} [{}]", node.id, flags.join(" ")));
    if let Some(text) = &node.text {
        out.push_str(&format!(" \"{text}\""));
    }
    if let Some(desc) = &node.content_desc {
        out.push_str(&format!(" desc=\"{desc}\""));
    }
    out.push_str(&format!(
        " ({},{})-({},{})\n",
        node.bounds.left, node.bounds.top, node.bounds.right, node.bounds.bottom
    ));
    for child in &node.children {
        write_node(child, depth + 1, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_hoists_meaningful_nodes() {
        let raw = RawUiNode {
            role: "Column".to_owned(),
            text: None,
            content_desc: None,
            bounds: Bounds { left: 0, top: 0, right: 1080, bottom: 2400 },
            visible: true,
            enabled: true,
            clickable: false,
            scrollable: false,
            editable: false,
            children: vec![
                RawUiNode {
                    role: "Text".to_owned(),
                    text: Some("Hidden".to_owned()),
                    content_desc: None,
                    bounds: Bounds { left: 0, top: 0, right: 100, bottom: 50 },
                    visible: false,
                    enabled: true,
                    clickable: false,
                    scrollable: false,
                    editable: false,
                    children: vec![],
                },
                RawUiNode {
                    role: "Button".to_owned(),
                    text: Some("Sign In".to_owned()),
                    content_desc: None,
                    bounds: Bounds { left: 100, top: 900, right: 980, bottom: 1020 },
                    visible: true,
                    enabled: true,
                    clickable: true,
                    scrollable: false,
                    editable: false,
                    children: vec![],
                },
            ],
        };

        let (nodes, labels) = normalize_ui_tree(&raw);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].id, "@e1");
        assert_eq!(labels.center_point("@e1"), Some((540, 960)));

        let rendered = render_compact_tree(&nodes);
        assert!(rendered.contains("@e1 [Button clickable] \"Sign In\" (100,900)-(980,1020)"));
        assert!(!rendered.contains("Hidden"));
    }
}
