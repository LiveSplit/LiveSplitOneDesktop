//! UI-thread appearance publication and readers for one application.
//!
//! The application owns preference/system-theme policy and publishes the resolved
//! value before refreshing consumers. Readers own no application, native resources
//! or callbacks. Keeping the publisher uncloneable makes the write authority
//! explicit; cloned readers share only this small derived value.

use crate::appearance::theme::Appearance;
use std::{cell::Cell, rc::Rc};

/// The sole publisher of one application's resolved paint appearance.
/// Selection and OS observation remain with the caller; there is no ambient default.
pub struct LiveAppearance(AppearanceHandle);

impl LiveAppearance {
    /// Allocate one UI-thread cell for existing and future consumers of this owner.
    pub fn new(appearance: Appearance) -> Self {
        Self(AppearanceHandle(Rc::new(Cell::new(appearance))))
    }

    /// Read the last published value without observing preferences or the OS.
    pub fn get(&self) -> Appearance {
        self.0.get()
    }

    /// Replace the resolved value before consumer callbacks or redraw requests.
    /// Publication allocates nothing and invokes no consumer code.
    pub fn set(&mut self, appearance: Appearance) {
        self.0.0.set(appearance);
    }

    /// Retain a read-only view without retaining the application or allocating.
    pub fn reader(&self) -> AppearanceHandle {
        self.0.clone()
    }
}

/// Read-only access to the originating application's resolved paint appearance.
/// Reads and clones allocate nothing and cannot redirect another owner's readers.
/// A retained reader remains valid after its publisher is dropped.
#[derive(Clone)]
pub struct AppearanceHandle(Rc<Cell<Appearance>>);

impl AppearanceHandle {
    /// Copy the current value without a lock, dynamic borrow or callback.
    pub fn get(&self) -> Appearance {
        self.0.get()
    }
}

#[cfg(test)]
mod tests {
    //! Reader identity, publication and lifetime without process-current state.

    use crate::appearance::theme::live::*;

    #[test]
    fn readers_follow_only_their_publisher_and_retain_its_last_value() {
        let mut first = LiveAppearance::new(Appearance::Dark);
        let mut second = LiveAppearance::new(Appearance::Light);
        let retained = first.reader();
        let cloned = retained.clone();
        assert!(Rc::ptr_eq(&retained.0, &cloned.0));
        assert!(!Rc::ptr_eq(&retained.0, &second.reader().0));

        for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
            first.set(appearance);
            assert_eq!(first.get(), appearance);
            assert_eq!(retained.get(), appearance);
            assert_eq!(cloned.get(), appearance);
            assert_eq!(first.reader().get(), appearance);
            assert_eq!(second.get(), Appearance::Light);
        }

        drop(first);
        second.set(Appearance::Dark);
        assert_eq!(retained.get(), Appearance::Light);
        assert_eq!(cloned.get(), Appearance::Light);
        assert_eq!(second.get(), Appearance::Dark);
    }
}
