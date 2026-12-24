// SPDX-License-Identifier: Apache-2.0
//! Accessible node/role model consumed by screen readers and test harnesses.

use crate::render::Rect;

/// Semantic role of an interactive or presentational node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// Application role value.
    Application,
    /// Window role value.
    Window,
    /// Group role value.
    Group,
    /// Button role value.
    Button,
    /// Toggle button role value.
    ToggleButton,
    /// Checkbox role value.
    Checkbox,
    /// Radio button role value.
    RadioButton,
    /// Switch role value.
    Switch,
    /// Control for changing a numeric value.
    Slider,
    /// Text input role value.
    TextInput,
    /// Label role value.
    Label,
    /// Heading role value.
    Heading,
    /// Image role value.
    Image,
    /// List role value.
    List,
    /// List item role value.
    ListItem,
    /// Tab list role value.
    TabList,
    /// Tab role value.
    Tab,
    /// Menu role value.
    Menu,
    /// Menu item role value.
    MenuItem,
    /// Progress indicator role value.
    ProgressIndicator,
    /// Scroll bar role value.
    ScrollBar,
    /// Other role value.
    Other,
}

impl Role {
    /// Stable lowercase role name suitable for accessibility dumps.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::Window => "window",
            Self::Group => "group",
            Self::Button => "button",
            Self::ToggleButton => "toggle-button",
            Self::Checkbox => "checkbox",
            Self::RadioButton => "radio-button",
            Self::Switch => "switch",
            Self::Slider => "slider",
            Self::TextInput => "text-input",
            Self::Label => "label",
            Self::Heading => "heading",
            Self::Image => "image",
            Self::List => "list",
            Self::ListItem => "list-item",
            Self::TabList => "tab-list",
            Self::Tab => "tab",
            Self::Menu => "menu",
            Self::MenuItem => "menu-item",
            Self::ProgressIndicator => "progress-indicator",
            Self::ScrollBar => "scroll-bar",
            Self::Other => "other",
        }
    }
}

/// Interactive state exposed to assistive technology.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodeState {
    /// Whether the item has keyboard focus.
    pub focused: bool,
    /// Whether the pointer is over the item.
    pub hovered: bool,
    /// Whether the item is pressed.
    pub pressed: bool,
    /// Whether the item is disabled.
    pub disabled: bool,
    /// Whether the item is checked.
    pub checked: Option<bool>,
    /// Whether the node is expanded.
    pub expanded: Option<bool>,
}

/// One node in a flat accessibility tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Stable identifier used for lookup and tree updates.
    pub id: String,
    /// Semantic role exposed to assistive technology.
    pub role: Role,
    /// Human-readable label.
    pub label: String,
    /// Accessible description of the node.
    pub description: String,
    /// Optional current value exposed to assistive technology.
    pub value: Option<String>,
    /// Bounds in logical coordinates.
    pub bounds: Rect,
    /// Current interaction state of the node.
    pub state: NodeState,
}

impl Node {
    /// Creates a labelled node with default state.
    pub fn new(id: impl Into<String>, role: Role, label: impl Into<String>, bounds: Rect) -> Self {
        Self {
            id: id.into(),
            role,
            label: label.into(),
            description: String::new(),
            value: None,
            bounds,
            state: NodeState::default(),
        }
    }

    /// Formats one line for `dump()` output.
    pub fn summary(&self) -> String {
        let mut text = format!("{} {} \"{}\"", self.role.name(), self.id, self.label);
        if let Some(value) = &self.value {
            text.push_str(&format!(" value=\"{value}\""));
        }
        if self.state.focused {
            text.push_str(" focused");
        }
        if self.state.hovered {
            text.push_str(" hovered");
        }
        if self.state.pressed {
            text.push_str(" pressed");
        }
        if self.state.disabled {
            text.push_str(" disabled");
        }
        if let Some(checked) = self.state.checked {
            text.push_str(if checked { " checked" } else { " unchecked" });
        }
        if let Some(expanded) = self.state.expanded {
            text.push_str(if expanded { " expanded" } else { " collapsed" });
        }
        text
    }
}

/// Ordered accessibility tree with helpers for focus queries and snapshots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessibilityTree {
    /// Accessibility nodes in tree order.
    pub nodes: Vec<Node>,
}

impl AccessibilityTree {
    /// Creates an empty tree.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces a node by id, preserving insertion order.
    pub fn upsert(&mut self, node: Node) {
        if let Some(existing) = self.nodes.iter_mut().find(|n| n.id == node.id) {
            *existing = node;
        } else {
            self.nodes.push(node);
        }
    }

    /// Looks up a node by id.
    pub fn get(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Looks up a mutable node by id.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// Removes a node by id.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.nodes.len();
        self.nodes.retain(|n| n.id != id);
        self.nodes.len() != before
    }

    /// Returns the first focused node.
    pub fn focused(&self) -> Option<&Node> {
        self.nodes.iter().find(|n| n.state.focused)
    }

    /// Returns the topmost node containing `(x, y)` in reverse paint order.
    pub fn node_at(&self, x: f32, y: f32) -> Option<&Node> {
        self.nodes.iter().rev().find(|n| n.bounds.contains(x, y))
    }

    /// Renders a readable multi-line snapshot suitable for tests or logs.
    pub fn dump(&self) -> String {
        self.nodes
            .iter()
            .map(Node::summary)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Builds an accessibility tree from iterable nodes.
pub fn tree_from_nodes(nodes: impl IntoIterator<Item = Node>) -> AccessibilityTree {
    let mut tree = AccessibilityTree::new();
    for node in nodes {
        tree.upsert(node);
    }
    tree
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_replaces_and_dump_reports_state() {
        let mut tree = AccessibilityTree::new();
        let mut node = Node::new(
            "save",
            Role::Button,
            "Save",
            Rect::new(10.0, 20.0, 80.0, 32.0),
        );
        node.state.focused = true;
        tree.upsert(node);
        let mut updated = Node::new(
            "save",
            Role::Button,
            "Save changes",
            Rect::new(10.0, 20.0, 80.0, 32.0),
        );
        updated.state.focused = true;
        updated.state.disabled = true;
        tree.upsert(updated);
        assert_eq!(tree.nodes.len(), 1);
        let text = tree.dump();
        assert!(
            text.contains("button save \"Save changes\" focused disabled"),
            "{text}"
        );
        assert_eq!(tree.focused().unwrap().id, "save");
        assert_eq!(tree.node_at(50.0, 30.0).unwrap().id, "save");
        assert!(tree.node_at(5.0, 5.0).is_none());
    }

    #[test]
    fn checked_and_value_are_serialized() {
        let mut node = Node::new(
            "wifi",
            Role::Switch,
            "Wi-Fi",
            Rect::new(0.0, 0.0, 10.0, 10.0),
        );
        node.state.checked = Some(true);
        node.value = Some("on".into());
        let summary = node.summary();
        assert!(summary.contains("value=\"on\""));
        assert!(summary.contains("checked"));
        assert_eq!(Role::TabList.name(), "tab-list");
    }
}
