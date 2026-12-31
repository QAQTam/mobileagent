//! Cross-platform accessibility tree normalizer and short label mapper (`@e1`, `@e2`, ...).
//!
//! Keeps raw HarmonyOS / Android UI dumps compact for the LLM and provides a label-to-bounds
//! lookup map so coordinate fallback works seamlessly when a semantic click isn't supported.

use std::collections::BTreeMap;

use agent_proto::{Bounds, UiNode};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ToolError;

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
    let is_meaningful =
        has_area && (is_interactive || clean_text.is_some() || clean_desc.is_some());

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

/// Parses a HarmonyOS `uitest dumpLayout` JSON document into a `RawUiNode`.
///
/// Accepts a single window object (`attributes` + `children`) or an array of windows.
/// Boolean attributes are strings (`"true"` / `"false"` / `""`). `opacity <= 0` forces
/// the node and its descendants invisible even when `visible` is `"true"`.
pub fn parse_ohos_uitest_json(raw: &str) -> Result<RawUiNode, ToolError> {
    let value: Value = serde_json::from_str(raw)
        .map_err(|err| ToolError::UiParse(format!("invalid json: {err}")))?;
    parse_ohos_uitest_value(&value)
}

/// Parses an already-decoded HarmonyOS uitest tree.
pub fn parse_ohos_uitest_value(value: &Value) -> Result<RawUiNode, ToolError> {
    if let Some(nodes) = value.as_array() {
        let children = nodes
            .iter()
            .map(parse_ohos_node)
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(synthetic_root(children));
    }
    parse_ohos_node(value)
}

/// Accepts either a normalized `RawUiNode`, a HarmonyOS uitest dump, a JSON string of
/// either shape, or an object wrapping the dump under `tree` / `layout` / `uitest`.
pub fn coerce_host_ui_tree(value: &Value) -> Result<RawUiNode, ToolError> {
    match value {
        Value::String(raw) => {
            let parsed: Value = serde_json::from_str(raw)
                .map_err(|err| ToolError::UiParse(format!("invalid json string: {err}")))?;
            coerce_host_ui_tree(&parsed)
        }
        Value::Array(_) => parse_ohos_uitest_value(value),
        Value::Object(map) => {
            if map.contains_key("attributes") {
                return parse_ohos_uitest_value(value);
            }
            for key in ["tree", "layout", "uitest"] {
                if let Some(inner) = map.get(key) {
                    return coerce_host_ui_tree(inner);
                }
            }
            serde_json::from_value(value.clone())
                .map_err(|err| ToolError::UiParse(format!("not a ui tree: {err}")))
        }
        _ => Err(ToolError::UiParse(
            "ui tree payload must be an object, array, or json string".to_owned(),
        )),
    }
}

fn synthetic_root(children: Vec<RawUiNode>) -> RawUiNode {
    let bounds = children.iter().fold(
        Bounds {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        |acc, child| Bounds {
            left: acc.left.min(child.bounds.left),
            top: acc.top.min(child.bounds.top),
            right: acc.right.max(child.bounds.right),
            bottom: acc.bottom.max(child.bounds.bottom),
        },
    );
    RawUiNode {
        role: "Windows".to_owned(),
        text: None,
        content_desc: None,
        bounds,
        visible: true,
        enabled: true,
        clickable: false,
        scrollable: false,
        editable: false,
        children,
    }
}

fn parse_ohos_node(value: &Value) -> Result<RawUiNode, ToolError> {
    let obj = value
        .as_object()
        .ok_or_else(|| ToolError::UiParse("uitest node must be an object".to_owned()))?;
    let attrs = obj
        .get("attributes")
        .and_then(Value::as_object)
        .ok_or_else(|| ToolError::UiParse("uitest node missing attributes".to_owned()))?;
    let role = attr_str(attrs, "type").unwrap_or("").to_owned();
    let text = first_nonempty(&[attr_str(attrs, "text"), attr_str(attrs, "originalText")]);
    let content_desc = first_nonempty(&[attr_str(attrs, "description"), attr_str(attrs, "hint")]);
    let bounds = match attr_str(attrs, "bounds") {
        Some(raw) => parse_bounds(raw)?,
        None => Bounds {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
    };
    let opacity = parse_opacity(attrs.get("opacity"));
    let visible = parse_bool(attrs.get("visible"), true) && opacity > 0.001;
    let mut children = Vec::new();
    if let Some(raw_children) = obj.get("children").and_then(Value::as_array) {
        for child in raw_children {
            children.push(parse_ohos_node(child)?);
        }
    }
    Ok(RawUiNode {
        editable: parse_bool(attrs.get("editable"), false) || is_editable_role(&role),
        role,
        text,
        content_desc,
        bounds,
        visible,
        enabled: parse_bool(attrs.get("enabled"), true),
        clickable: parse_bool(attrs.get("clickable"), false),
        scrollable: parse_bool(attrs.get("scrollable"), false),
        children,
    })
}

fn attr_str<'a>(attrs: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    attrs.get(key).and_then(Value::as_str)
}

fn first_nonempty(candidates: &[Option<&str>]) -> Option<String> {
    candidates
        .iter()
        .copied()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_owned)
}

fn is_editable_role(role: &str) -> bool {
    let role = role.to_ascii_lowercase();
    role.contains("textinput")
        || role.contains("textarea")
        || role.contains("textfield")
        || role.contains("richeditor")
        || role == "search"
}

fn parse_bool(value: Option<&Value>, default: bool) -> bool {
    match value {
        None | Some(Value::Null) => default,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(num)) => num.as_i64().unwrap_or(0) != 0,
        Some(Value::String(raw)) => {
            let raw = raw.trim();
            if raw.is_empty() {
                default
            } else {
                matches!(raw.to_ascii_lowercase().as_str(), "true" | "1")
            }
        }
        Some(_) => default,
    }
}

fn parse_opacity(value: Option<&Value>) -> f32 {
    match value {
        None | Some(Value::Null) => 1.0,
        Some(Value::Number(num)) => num.as_f64().unwrap_or(1.0) as f32,
        Some(Value::String(raw)) => {
            let raw = raw.trim();
            if raw.is_empty() {
                1.0
            } else {
                raw.parse::<f32>().unwrap_or(1.0)
            }
        }
        Some(_) => 1.0,
    }
}

fn parse_bounds(raw: &str) -> Result<Bounds, ToolError> {
    let raw = raw.trim();
    let Some(rest) = raw.strip_prefix('[') else {
        return Err(ToolError::UiParse(format!("bad bounds: {raw}")));
    };
    let Some((left_top, rest)) = rest.split_once(']') else {
        return Err(ToolError::UiParse(format!("bad bounds: {raw}")));
    };
    let Some(rest) = rest.trim().strip_prefix('[') else {
        return Err(ToolError::UiParse(format!("bad bounds: {raw}")));
    };
    let Some(right_bottom) = rest.strip_suffix(']') else {
        return Err(ToolError::UiParse(format!("bad bounds: {raw}")));
    };
    let (left, top) = split_pair(left_top)?;
    let (right, bottom) = split_pair(right_bottom)?;
    Ok(Bounds {
        left,
        top,
        right,
        bottom,
    })
}

fn split_pair(raw: &str) -> Result<(i32, i32), ToolError> {
    let Some((a, b)) = raw.split_once(',') else {
        return Err(ToolError::UiParse(format!("bad bounds pair: {raw}")));
    };
    let left = a
        .trim()
        .parse::<i32>()
        .map_err(|err| ToolError::UiParse(format!("bad bounds number: {err}")))?;
    let top = b
        .trim()
        .parse::<i32>()
        .map_err(|err| ToolError::UiParse(format!("bad bounds number: {err}")))?;
    Ok((left, top))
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
            bounds: Bounds {
                left: 0,
                top: 0,
                right: 1080,
                bottom: 2400,
            },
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
                    bounds: Bounds {
                        left: 0,
                        top: 0,
                        right: 100,
                        bottom: 50,
                    },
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
                    bounds: Bounds {
                        left: 100,
                        top: 900,
                        right: 980,
                        bottom: 1020,
                    },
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

    #[test]
    fn parses_redacted_ohos_uitest_fixture() {
        let raw = include_str!("../../../fixtures/ohos-uitest-sample.json");
        let tree = parse_ohos_uitest_json(raw).unwrap();
        assert_eq!(tree.role, "root");
        assert_eq!(
            tree.bounds,
            Bounds {
                left: 0,
                top: 0,
                right: 2800,
                bottom: 1840
            }
        );

        let (nodes, labels) = normalize_ui_tree(&tree);
        let rendered = render_compact_tree(&nodes);
        assert!(
            rendered.contains("@e1 [Column clickable] desc=\"Settings\" (184,1556)-(298,1670)")
        );
        assert!(rendered.contains("@e2 [Text] \"Thursday\" (1139,536)-(1324,586)"));
        assert!(rendered.contains("@e3 [TextInput clickable editable disabled] desc=\"Search\""));
        assert!(!rendered.contains("Hidden overlay"));
        assert!(!rendered.contains("Should not label"));
        assert_eq!(labels.center_point("@e1"), Some((241, 1613)));
        assert_eq!(labels.len(), 3);

        let wrapped = serde_json::json!({ "layout": serde_json::from_str::<Value>(raw).unwrap() });
        let coerced = coerce_host_ui_tree(&wrapped).unwrap();
        assert_eq!(coerced.role, "root");
    }
}
