// SPDX-License-Identifier: Apache-2.0
//! Input dispatch, hit testing, focus navigation and interactive.

use std::collections::BTreeMap;

use crate::a11y::{AccessibilityTree, Node, NodeState, Role};
use crate::render::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerButton {

    Primary,

    Secondary,

    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {

    Tab,

    Enter,

    Space,

    Escape,

    Backspace,

    ArrowLeft,

    ArrowRight,

    ArrowUp,

    ArrowDown,

    Home,

    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {

    pub shift: bool,

    pub ctrl: bool,

    pub alt: bool,

    pub logo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiInput {

    PointerMove {

        x: f32,

        y: f32,
    },

    PointerDown {

        x: f32,

        y: f32,

        button: PointerButton,
    },

    PointerUp {

        x: f32,

        y: f32,

        button: PointerButton,
    },

    Scroll {

        x: f32,

        y: f32,

        delta_x: f32,

        delta_y: f32,
    },

    Key {

        key: Key,

        modifiers: Modifiers,
    },

    Text(char),

    Tick {

        dt_ms: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {

    HoverChanged(Option<String>),

    Pressed(String),

    Released(String),

    Clicked(String),

    SecondaryClicked(String),

    FocusChanged {

        id: Option<String>,

        visible: bool,
    },

    Scrolled {

        id: Option<String>,

        delta_x: f32,

        delta_y: f32,
    },

    Key {

        key: Key,

        modifiers: Modifiers,
    },

    TextInput {

        id: String,

        text: String,
    },

    ValueChanged {

        id: String,

        value: f32,
    },

    Tick {

        dt_ms: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HitTarget {

    pub id: String,

    pub rect: Rect,

    pub z: i32,

    pub enabled: bool,

    pub focusable: bool,

    pub role: Role,

    pub label: String,

    pub value: Option<String>,
}

impl HitTarget {

    pub fn new(id: impl Into<String>, rect: Rect) -> Self {
        let id = id.into();
        Self {
            label: id.clone(),
            id,
            rect,
            z: 0,
            enabled: true,
            focusable: true,
            role: Role::Button,
            value: None,
        }
    }

    pub fn z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }
}

pub fn slider_fraction(rect: Rect, x: f32) -> f32 {
    if !rect.w.is_finite() || rect.w <= 0.0 || !x.is_finite() {
        return 0.0;
    }
    let handle_w = 4.0_f32.min(rect.w);
    let travel = (rect.w - handle_w).max(1.0);
    ((x - rect.x - handle_w * 0.5) / travel).clamp(0.0, 1.0)
}

#[derive(Clone, Debug, Default)]
pub struct InteractionState {

    pub targets: Vec<HitTarget>,

    pub pointer: (f32, f32),

    pub hovered: Option<String>,

    pub pressed: Option<String>,

    pub focused: Option<String>,

    pub focus_visible: bool,

    pub text_values: BTreeMap<String, String>,

    pub values: BTreeMap<String, f32>,

    pub time_ms: f32,
}

impl InteractionState {

    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, target: HitTarget) {
        if let Some(existing) = self.targets.iter_mut().find(|t| t.id == target.id) {
            *existing = target;
        } else {
            self.targets.push(target);
        }
    }

    pub fn unregister(&mut self, id: &str) {
        self.targets.retain(|t| t.id != id);
        if self.hovered.as_deref() == Some(id) {
            self.hovered = None;
        }
        if self.pressed.as_deref() == Some(id) {
            self.pressed = None;
        }
        if self.focused.as_deref() == Some(id) {
            self.focused = None;
        }
        self.text_values.remove(id);
        self.values.remove(id);
    }

    pub fn clear(&mut self) {
        self.targets.clear();
        self.hovered = None;
        self.pressed = None;
        self.focused = None;
        self.focus_visible = false;
        self.text_values.clear();
        self.values.clear();
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<&HitTarget> {
        self.targets
            .iter()
            .enumerate()
            .filter(|(_, target)| target.enabled && target.rect.contains(x, y))
            .max_by(|(ia, a), (ib, b)| a.z.cmp(&b.z).then(ia.cmp(ib)))
            .map(|(_, target)| target)
    }

    pub fn target(&self, id: &str) -> Option<&HitTarget> {
        self.targets.iter().find(|t| t.id == id)
    }

    pub fn text_value(&self, id: &str) -> &str {
        self.text_values.get(id).map(String::as_str).unwrap_or("")
    }

    pub fn value(&self, id: &str) -> f32 {
        self.values.get(id).copied().unwrap_or(0.0)
    }

    fn ordered_focusable(&self) -> Vec<&str> {
        self.targets
            .iter()
            .filter(|t| t.enabled && t.focusable)
            .map(|t| t.id.as_str())
            .collect()
    }

    pub fn move_focus(&mut self, delta: i32) -> Option<String> {
        let ids = self.ordered_focusable();
        if ids.is_empty() {
            self.focused = None;
            return None;
        }
        let current = self
            .focused
            .as_deref()
            .and_then(|id| ids.iter().position(|candidate| *candidate == id));
        let next = match (current, delta >= 0) {
            (Some(index), true) => (index + delta as usize) % ids.len(),
            (Some(index), false) => {
                (index + ids.len() - ((-delta) as usize % ids.len())) % ids.len()
            }
            (None, true) => 0,
            (None, false) => ids.len() - 1,
        };
        self.focused = Some(ids[next].to_owned());
        self.focused.clone()
    }

    pub fn handle(&mut self, input: UiInput) -> Vec<UiEvent> {
        let mut events = Vec::new();
        match input {
            UiInput::Tick { dt_ms } => {
                if dt_ms.is_finite() && dt_ms > 0.0 {
                    self.time_ms += dt_ms;
                    events.push(UiEvent::Tick { dt_ms });
                }
            }
            UiInput::PointerMove { x, y } => {
                self.pointer = (x, y);
                if let Some(id) = self.pressed.clone() {
                    if self.target(&id).is_some_and(|t| t.role == Role::Slider) {
                        self.update_slider_at(&id, x, &mut events);
                    }
                }
                let next = self.hit_test(x, y).map(|t| t.id.clone());
                if next != self.hovered {
                    self.hovered = next;
                    events.push(UiEvent::HoverChanged(self.hovered.clone()));
                }
            }
            UiInput::PointerDown { x, y, button } => {
                self.pointer = (x, y);
                let hit = self.hit_test(x, y).map(|t| (t.id.clone(), t.focusable));
                if let Some((id, focusable)) = hit {
                    if button == PointerButton::Primary {
                        self.pressed = Some(id.clone());
                        events.push(UiEvent::Pressed(id.clone()));
                        if focusable && self.focused.as_deref() != Some(id.as_str()) {
                            self.focused = Some(id.clone());
                            events.push(UiEvent::FocusChanged {
                                id: self.focused.clone(),
                                visible: false,
                            });
                        }
                        self.focus_visible = false;
                        if self.target(&id).is_some_and(|t| t.role == Role::Slider) {
                            self.update_slider_at(&id, x, &mut events);
                        }
                    }
                } else {
                    self.pressed = None;
                    if self.focused.is_some() {
                        self.focused = None;
                        self.focus_visible = false;
                        events.push(UiEvent::FocusChanged {
                            id: None,
                            visible: false,
                        });
                    }
                }
            }
            UiInput::PointerUp { x, y, button } => {
                self.pointer = (x, y);
                let hit = self.hit_test(x, y).map(|t| t.id.clone());
                let pressed = self.pressed.take();
                if let Some(id) = pressed {
                    events.push(UiEvent::Released(id.clone()));
                    let is_slider = self.target(&id).is_some_and(|t| t.role == Role::Slider);
                    if is_slider && button == PointerButton::Primary {
                        self.update_slider_at(&id, x, &mut events);
                    } else if hit.as_deref() == Some(id.as_str()) {
                        if button == PointerButton::Secondary {
                            events.push(UiEvent::SecondaryClicked(id));
                        } else if button == PointerButton::Primary {
                            events.push(UiEvent::Clicked(id));
                        }
                    }
                }
            }
            UiInput::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => {
                self.pointer = (x, y);
                let id = self.hit_test(x, y).map(|t| t.id.clone());
                events.push(UiEvent::Scrolled {
                    id,
                    delta_x,
                    delta_y,
                });
            }
            UiInput::Key { key, modifiers } => {
                events.push(UiEvent::Key { key, modifiers });
                match key {
                    Key::Tab => {
                        let id = self.move_focus(if modifiers.shift { -1 } else { 1 });
                        self.focus_visible = true;
                        events.push(UiEvent::FocusChanged { id, visible: true });
                    }
                    Key::Enter | Key::Space => {
                        if let Some(id) = self.focused.clone() {
                            events.push(UiEvent::Pressed(id.clone()));
                            events.push(UiEvent::Released(id.clone()));
                            events.push(UiEvent::Clicked(id));
                        }
                    }
                    Key::Escape => {
                        if self.focused.take().is_some() {
                            self.focus_visible = false;
                            events.push(UiEvent::FocusChanged {
                                id: None,
                                visible: false,
                            });
                        }
                    }
                    Key::Backspace => {
                        if let Some(id) = self.focused.clone() {
                            if self.target(&id).is_some_and(|t| t.role == Role::TextInput) {
                                let mut text =
                                    self.text_values.get(&id).cloned().unwrap_or_default();
                                text.pop();
                                self.text_values.insert(id.clone(), text.clone());
                                events.push(UiEvent::TextInput { id, text });
                            }
                        }
                    }
                    Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::Home
                    | Key::End
                    | Key::ArrowUp
                    | Key::ArrowDown => {
                        if let Some(id) = self.focused.clone() {
                            if self.target(&id).is_some_and(|t| t.role == Role::Slider) {
                                let delta = match key {
                                    Key::ArrowLeft | Key::ArrowDown => -0.05,
                                    Key::ArrowRight | Key::ArrowUp => 0.05,
                                    _ => 0.0,
                                };
                                let mut value = self.value(&id);
                                value = match key {
                                    Key::Home => 0.0,
                                    Key::End => 1.0,
                                    _ => (value + delta).clamp(0.0, 1.0),
                                };
                                self.values.insert(id.clone(), value);
                                events.push(UiEvent::ValueChanged { id, value });
                            }
                        }
                    }
                }
            }
            UiInput::Text(ch) => {
                if let Some(id) = self.focused.clone() {
                    if self.target(&id).is_some_and(|t| t.role == Role::TextInput) {
                        let mut text = self.text_values.get(&id).cloned().unwrap_or_default();
                        text.push(ch);
                        self.text_values.insert(id.clone(), text.clone());
                        events.push(UiEvent::TextInput { id, text });
                    }
                }
            }
        }
        events
    }

    fn update_slider_at(&mut self, id: &str, x: f32, events: &mut Vec<UiEvent>) {
        let Some(rect) = self.target(id).map(|t| t.rect) else {
            return;
        };
        let value = slider_fraction(rect, x);
        if (self.value(id) - value).abs() > f32::EPSILON {
            self.values.insert(id.to_owned(), value);
            events.push(UiEvent::ValueChanged {
                id: id.to_owned(),
                value,
            });
        }
    }

    pub fn accessibility_tree(&self) -> AccessibilityTree {
        let mut tree = AccessibilityTree::new();
        for target in &self.targets {
            let role_ref = target.role;
            let value = if role_ref == Role::TextInput {
                Some(self.text_value(&target.id).to_owned())
            } else if role_ref == Role::Slider {
                Some(format!("{:.2}", self.value(&target.id)))
            } else {
                target.value.clone()
            };
            let mut node = Node::new(&target.id, role_ref, &target.label, target.rect);
            node.value = value;
            node.state = NodeState {
                focused: self.focused.as_deref() == Some(target.id.as_str()),
                hovered: self.hovered.as_deref() == Some(target.id.as_str()),
                pressed: self.pressed.as_deref() == Some(target.id.as_str()),
                disabled: !target.enabled,
                checked: None,
                expanded: None,
            };
            tree.upsert(node);
        }
        tree
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(id: &str, x: f32, y: f32, w: f32, h: f32) -> HitTarget {
        HitTarget::new(id, Rect::new(x, y, w, h))
    }

    #[test]
    fn hit_test_prefers_z_then_later_registration() {
        let mut state = InteractionState::new();
        state.register(button("a", 0.0, 0.0, 100.0, 100.0));
        state.register(button("b", 0.0, 0.0, 100.0, 100.0));
        assert_eq!(state.hit_test(10.0, 10.0).unwrap().id, "b");
        state.register(button("c", 0.0, 0.0, 100.0, 100.0).z(5));
        assert_eq!(state.hit_test(10.0, 10.0).unwrap().id, "c");
        state.register(button("d", 0.0, 0.0, 100.0, 100.0).z(5).enabled(false));
        assert_eq!(state.hit_test(10.0, 10.0).unwrap().id, "c");
    }

    #[test]
    fn pointer_transitions_emit_hover_press_and_click() {
        let mut state = InteractionState::new();
        state.register(button("ok", 10.0, 10.0, 80.0, 30.0));
        assert_eq!(
            state.handle(UiInput::PointerMove { x: 20.0, y: 20.0 }),
            vec![UiEvent::HoverChanged(Some("ok".into()))]
        );
        let events = state.handle(UiInput::PointerDown {
            x: 20.0,
            y: 20.0,
            button: PointerButton::Primary,
        });
        assert!(events.contains(&UiEvent::Pressed("ok".into())));
        assert!(events.contains(&UiEvent::FocusChanged {
            id: Some("ok".into()),
            visible: false
        }));
        let events = state.handle(UiInput::PointerUp {
            x: 20.0,
            y: 20.0,
            button: PointerButton::Primary,
        });
        assert!(events.contains(&UiEvent::Clicked("ok".into())));
        assert_eq!(state.pressed, None);
        let events = state.handle(UiInput::PointerUp {
            x: 20.0,
            y: 20.0,
            button: PointerButton::Primary,
        });
        assert!(!events.iter().any(|e| matches!(e, UiEvent::Clicked(_))));
    }

    #[test]
    fn keyboard_focus_cycles_and_activates() {
        let mut state = InteractionState::new();
        state.register(button("first", 0.0, 0.0, 10.0, 10.0));
        state.register(button("skip", 0.0, 0.0, 10.0, 10.0).focusable(false));
        state.register(button("second", 0.0, 0.0, 10.0, 10.0));
        let tab = UiInput::Key {
            key: Key::Tab,
            modifiers: Modifiers::default(),
        };
        state.handle(tab);
        assert_eq!(state.focused.as_deref(), Some("first"));
        assert!(state.focus_visible);
        state.handle(tab);
        assert_eq!(state.focused.as_deref(), Some("second"));
        state.handle(UiInput::Key {
            key: Key::Tab,
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        assert_eq!(state.focused.as_deref(), Some("first"));
        let events = state.handle(UiInput::Key {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        });
        assert!(events.contains(&UiEvent::Clicked("first".into())));
    }

    #[test]
    fn text_input_and_slider_update_state_and_a11y() {
        let mut state = InteractionState::new();
        state.register(
            button("name", 0.0, 0.0, 100.0, 30.0)
                .role(Role::TextInput)
                .label("Name"),
        );
        state.register(
            button("volume", 0.0, 40.0, 100.0, 30.0)
                .role(Role::Slider)
                .label("Volume"),
        );
        state.pointer = (10.0, 10.0);
        state.handle(UiInput::PointerDown {
            x: 10.0,
            y: 10.0,
            button: PointerButton::Primary,
        });
        state.handle(UiInput::PointerUp {
            x: 10.0,
            y: 10.0,
            button: PointerButton::Primary,
        });
        state.handle(UiInput::Text('h'));
        state.handle(UiInput::Text('i'));
        assert_eq!(state.text_value("name"), "hi");
        state.handle(UiInput::Key {
            key: Key::Backspace,
            modifiers: Modifiers::default(),
        });
        assert_eq!(state.text_value("name"), "h");
        state.handle(UiInput::PointerDown {
            x: 10.0,
            y: 50.0,
            button: PointerButton::Primary,
        });
        state.handle(UiInput::Key {
            key: Key::Home,
            modifiers: Modifiers::default(),
        });
        state.handle(UiInput::Key {
            key: Key::ArrowRight,
            modifiers: Modifiers::default(),
        });
        assert!((state.value("volume") - 0.05).abs() < 1e-6);
        let tree = state.accessibility_tree();
        assert_eq!(tree.get("name").unwrap().value.as_deref(), Some("h"));
        assert_eq!(tree.get("volume").unwrap().value.as_deref(), Some("0.05"));
        assert!(tree.get("volume").unwrap().state.focused);
    }
    #[test]
    fn slider_pointer_drag_updates_value_and_respects_disabled() {
        let mut state = InteractionState::new();
        let rect = Rect::new(10.0, 10.0, 100.0, 44.0);
        state.register(
            button("vol", 10.0, 10.0, 100.0, 44.0)
                .role(Role::Slider)
                .label("Volume"),
        );
        let events = state.handle(UiInput::PointerDown {
            x: 60.0,
            y: 30.0,
            button: PointerButton::Primary,
        });
        assert!(events.iter().any(|e| matches!(e, UiEvent::ValueChanged { id, value } if id == "vol" && (*value - 0.5).abs() < 0.01)));
        let events = state.handle(UiInput::PointerMove { x: 36.0, y: 30.0 });
        assert!(events.iter().any(
            |e| matches!(e, UiEvent::ValueChanged { value, .. } if (*value - 0.25).abs() < 0.01)
        ));
        state.handle(UiInput::PointerUp {
            x: 36.0,
            y: 30.0,
            button: PointerButton::Primary,
        });
        assert!((state.value("vol") - 0.25).abs() < 0.01);
        let up_events = state.handle(UiInput::PointerUp {
            x: 36.0,
            y: 30.0,
            button: PointerButton::Primary,
        });
        assert!(!up_events.iter().any(|e| matches!(e, UiEvent::Clicked(_))));
        let _ = rect;

        let mut disabled = InteractionState::new();
        disabled.register(
            button("vol", 10.0, 10.0, 100.0, 44.0)
                .role(Role::Slider)
                .enabled(false),
        );
        disabled.handle(UiInput::PointerDown {
            x: 60.0,
            y: 30.0,
            button: PointerButton::Primary,
        });
        assert_eq!(disabled.value("vol"), 0.0);
    }
}
