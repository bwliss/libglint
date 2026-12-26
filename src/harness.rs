// SPDX-License-Identifier: Apache-2.0
//! Deterministic interaction and snapshot harness for driving real.

use crate::input::{InteractionState, UiEvent, UiInput};
use crate::render::{RenderError, RenderedImage, Renderer, Scene};

#[derive(Clone, Debug, Default)]
pub struct Harness {

    pub width: u32,

    pub height: u32,

    pub interaction: InteractionState,

    pub events: Vec<UiEvent>,
}

impl Harness {

    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            interaction: InteractionState::new(),
            events: Vec::new(),
        }
    }

    pub fn handle(&mut self, input: UiInput) -> &[UiEvent] {
        let start = self.events.len();
        self.events.extend(self.interaction.handle(input));
        &self.events[start..]
    }

    pub fn tick(&mut self, dt_ms: f32) -> &[UiEvent] {
        self.handle(UiInput::Tick { dt_ms })
    }

    pub fn capture_with<F>(
        &self,
        renderer: &mut Renderer,
        build: F,
    ) -> Result<RenderedImage, RenderError>
    where
        F: FnOnce(&InteractionState) -> Scene,
    {
        let scene = build(&self.interaction);
        renderer.render_to_image(&scene, self.width, self.height)
    }

    pub fn capture_png<F>(
        &self,
        renderer: &mut Renderer,
        build: F,
        path: impl AsRef<std::path::Path>,
    ) -> Result<RenderedImage, RenderError>
    where
        F: FnOnce(&InteractionState) -> Scene,
    {
        let image = self.capture_with(renderer, build)?;
        image.save_png(path)?;
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{HitTarget, Key, Modifiers, PointerButton};
    use crate::render::Rect;

    #[test]
    fn harness_records_interaction_sequence_and_time() {
        let mut harness = Harness::new(640, 360);
        harness
            .interaction
            .register(HitTarget::new("play", Rect::new(20.0, 20.0, 80.0, 40.0)).label("Play"));
        harness.handle(UiInput::PointerMove { x: 30.0, y: 30.0 });
        harness.handle(UiInput::PointerDown {
            x: 30.0,
            y: 30.0,
            button: PointerButton::Primary,
        });
        harness.handle(UiInput::PointerUp {
            x: 30.0,
            y: 30.0,
            button: PointerButton::Primary,
        });
        harness.handle(UiInput::Key {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        });
        harness.tick(16.0);
        assert_eq!(harness.interaction.time_ms, 16.0);
        assert!(harness.events.contains(&UiEvent::Clicked("play".into())));
        assert_eq!(harness.events.len() >= 7, true);
    }
}
