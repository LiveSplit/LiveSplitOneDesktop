//! Owns the timer's rendered layout: the scene renderer, the layout state it
//! draws, the image cache both share and the fonts used for sizing.
//!
//! The view does not own the layout or the timer. Callers pass the shared
//! layout, the live timer and the saved-language choice on every call, and
//! decide what to do with a size recommendation. Calls happen on the UI
//! thread. Drawing holds the timer's read lock only while it updates layout
//! state, never while drawing. Sizing holds it until the recommendation is
//! computed, which includes building the replacement layout's scene.

use crate::layout::{
    renderer::{Renderer, recommended_layout_resolution},
    shared::SharedLayout,
};
use livesplit_core::{
    Lang, SharedTimer,
    layout::{Layout, LayoutState},
    settings::ImageCache,
};
use livesplit_gui::{FontContext, dpi::LogicalSize, graphics::WindowFrame};

pub struct TimerView {
    layout_state: LayoutState,
    image_cache: ImageCache,
    renderer: Renderer,
    // Published explicitly by rendering the last scene. Scheduling reads this
    // in constant time; external commands request a fresh scene through a wake.
    animates: bool,
    // Sizing can run outside drawing, so it retains the same validated font context
    // supplied by the runtime rather than consulting an ambient current runtime.
    fonts: Option<FontContext>,
}

impl TimerView {
    pub fn new() -> Self {
        Self {
            layout_state: LayoutState::default(),
            image_cache: ImageCache::new(),
            renderer: Renderer::new(),
            animates: false,
            fonts: None,
        }
    }

    /// Supply the runtime's validated font context once, before window callbacks.
    pub fn set_fonts(&mut self, fonts: FontContext) {
        self.fonts = Some(fonts);
    }

    /// Whether time alone can change the last rendered scene.
    pub fn animates(&self) -> bool {
        self.animates
    }

    /// Draw the current timer state at `size` and return the layout's own
    /// size recommendation, if it has one.
    pub fn render(
        &mut self,
        frame: WindowFrame<'_>,
        fonts: &FontContext,
        layout: &SharedLayout,
        timer: &SharedTimer,
        lang: Lang,
        size: [f32; 2],
    ) -> Option<[f32; 2]> {
        {
            let timer = timer.read().expect("timer lock should not be poisoned");

            layout.update_state(
                &mut self.layout_state,
                &mut self.image_cache,
                &timer.snapshot(),
                lang,
            );
        }

        let output =
            self.renderer
                .render(frame, fonts, &self.layout_state, &self.image_cache, size);

        self.animates = output.animation;
        // Collection is required; its count is not used for rendering decisions.
        let _ = self.image_cache.collect();

        output.recommended_size
    }

    /// The window size `next` recommends when it replaces the current layout,
    /// or the current window size before fonts arrive or without a
    /// recommendation.
    pub fn recommended_size(
        &mut self,
        current: &SharedLayout,
        next: &mut Layout,
        timer: &SharedTimer,
        lang: Lang,
    ) -> LogicalSize<f64> {
        let current_window_size = current.window_size();
        let timer = timer.read().expect("timer lock should not be poisoned");
        let snapshot = timer.snapshot();

        current.update_state(
            &mut self.layout_state,
            &mut self.image_cache,
            &snapshot,
            lang,
        );

        let next_state = next.state(&mut self.image_cache, &snapshot, lang);

        self.fonts
            .as_ref()
            .and_then(|fonts| {
                recommended_layout_resolution(
                    fonts,
                    &self.layout_state,
                    [
                        current_window_size.width as f32,
                        current_window_size.height as f32,
                    ],
                    &next_state,
                    &self.image_cache,
                )
            })
            .map(|[width, height]| LogicalSize::new(width.max(1.0) as f64, height.max(1.0) as f64))
            .unwrap_or(current_window_size)
    }
}
