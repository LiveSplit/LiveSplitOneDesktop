//! Routes keyboard ownership between the focused application and the native hook.
//!
//! The window backends report application activation. Editors and dialogs can
//! suspend both routes independently. Native key capture belongs to Core, and
//! this module never interprets timer commands or polls focus during a keypress.
//!
//! It also defines the permission state that each backend reports to Settings.
//! Backends report that state as data; choosing localized guidance for it is
//! the UI's job, so nothing in this layer produces application text.

use livesplit_core::{
    HotkeyConfig, HotkeySystem,
    event::CommandSink,
    hotkey::{self, Permission},
};
use livesplit_gui::diagnostics;
use std::sync::{Arc, Mutex, Weak};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod unrestricted;

#[cfg(target_os = "macos")]
pub use macos::{request, settings_help};
#[cfg(not(target_os = "macos"))]
pub use unrestricted::{request, settings_help};

/// What Settings can offer while no native hook exists.
// Only macOS gates keyboard hooks behind a grant that Settings can request;
// the other backends report no help, so their non-test builds construct no
// variant. The shared UI still maps every variant, which keeps the mapping
// compiled and tested on every host instead of only on macOS. Those tests
// construct the variants, so the expectation excludes test builds.
#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(dead_code, reason = "only the macOS backend reports permission help")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionHelp {
    /// No missing grant is known, so Settings offers an explicit retry.
    Retry,
    /// The hotkey library reports that this native grant is missing.
    Required(Permission),
}

/// A focused timer can still use its saved bindings after native initialization
/// fails. When a hook exists, exactly one route owns ordinary timer shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Global,
    Focused,
    Suspended,
}

fn owner(application_active: bool, suspended: bool, has_hook: bool) -> Owner {
    if suspended {
        Owner::Suspended
    } else if application_active || !has_hook {
        Owner::Focused
    } else {
        Owner::Global
    }
}

/// Created on the UI thread before any foreground notification. Background
/// launches keep their global bindings until the OS reports activation.
pub struct Routing<S> {
    application_active: bool,
    system: Option<Arc<Mutex<HotkeySystem<S>>>>,
}

impl<S: CommandSink + Clone + Send + 'static> Routing<S> {
    pub fn new(system: Option<HotkeySystem<S>>) -> Self {
        Self {
            application_active: false,
            system: system.map(|system| Arc::new(Mutex::new(system))),
        }
    }

    pub fn has_hook(&self) -> bool {
        self.system.is_some()
    }

    /// Display labels may outlive a broken or replaced registration. They must
    /// never keep that hook listening after routing has relinquished ownership.
    pub fn display_hook(&self) -> Option<Weak<Mutex<HotkeySystem<S>>>> {
        self.system.as_ref().map(Arc::downgrade)
    }

    pub fn set_application_active(&mut self, active: bool, suspended: bool) {
        if self.application_active != active {
            self.application_active = active;
            self.sync_registration(suspended);
        }
    }

    /// Registration intent survives an unavailable hook and a trip through a
    /// menu or Settings, so retry uses the last reported process activation.
    pub fn wants_global_registration(&self, suspended: bool) -> bool {
        owner(self.application_active, suspended, true) == Owner::Global
    }

    pub fn sync_registration(&mut self, suspended: bool) {
        let Some(system) = &self.system else { return };
        let global = self.wants_global_registration(suspended);
        let result = {
            let mut hook = system
                .lock()
                .expect("hotkey system lock should not be poisoned");
            if global {
                hook.activate()
            } else {
                hook.deactivate()
            }
        };

        if let Err(error) = result {
            // Core registers individual bindings in sequence. A failed transition
            // can leave a subset registered; release the worker and its remaining
            // bindings before admitting a local press or retrying in Settings.
            self.system = None;
            diagnostics::report(format_args!(
                "Cannot set global hotkeys active={global}: {error}"
            ));
        }
    }

    /// Only a real key event delivered to the timer may use this route.
    pub fn accepts_focused_key(&self, suspended: bool) -> bool {
        owner(self.application_active, suspended, self.has_hook()) == Owner::Focused
    }

    pub fn bindings(&self, saved: impl FnOnce() -> HotkeyConfig) -> HotkeyConfig {
        self.system.as_ref().map_or_else(saved, |system| {
            system
                .lock()
                .expect("hotkey system lock should not be poisoned")
                .config()
        })
    }

    /// Updating an existing hook reports invalid assignments to Settings.
    /// Failure to construct a missing hook still allows saving local bindings.
    pub fn configure(
        &mut self,
        config: HotkeyConfig,
        suspended: bool,
        initialize: impl FnOnce(HotkeyConfig) -> hotkey::Result<HotkeySystem<S>>,
    ) -> hotkey::Result<()> {
        if let Some(system) = &self.system {
            let result = system
                .lock()
                .expect("hotkey system lock should not be poisoned")
                .set_config(config);
            if let Err(error) = result {
                // A multi-binding update can fail after changing earlier rows.
                // Settings keeps the previous saved configuration on error.
                self.system = None;
                return Err(error);
            }
        } else {
            match initialize(config) {
                Ok(system) => self.system = Some(Arc::new(Mutex::new(system))),
                Err(error) => diagnostics::report(format_args!(
                    "Global hotkeys remain unavailable after Settings apply: {error}"
                )),
            }
        }
        self.sync_registration(suspended);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Owner, owner};

    #[test]
    fn focus_background_and_editor_choose_a_single_owner() {
        for has_hook in [false, true] {
            assert_eq!(owner(true, false, has_hook), Owner::Focused);
            for foreground in [true, false] {
                assert_eq!(owner(foreground, true, has_hook), Owner::Suspended);
            }
        }
        assert_eq!(owner(false, false, true), Owner::Global);
        assert_eq!(owner(false, false, false), Owner::Focused);
    }
}
