//! AppKit menu construction, target validation and ownership of native callbacks.
//!
//! This renderer accepts caller-localized publications; it knows no application
//! commands or timer state. Immutable targets publish tokens through the session's
//! weak producer. Never swap a tracked hierarchy, and detach targets/delegates
//! before releasing their Rust owners because AppKit does not retain them.

use crate::{
    host::menu::{Command as MenuCommand, Definition, Group, Item, Role, Shortcut, SystemAction},
    input::Navigation,
    platform::{
        desktop::application::{menu_tracking::Tracking, queue::Producer},
        os::macos::application::editing,
    },
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSMenu,
    NSMenuDelegate, NSMenuItem, NSMenuItemValidation,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use std::ptr;

struct Action {
    producer: Producer,
    command: MenuCommand,
    enabled: bool,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiMenuTarget"]
    #[ivars = Action]
    struct Target;

    // SAFETY: NSObject supplies the inherited protocol implementation.
    unsafe impl NSObjectProtocol for Target {}

    // SAFETY: The generated selector signature matches NSMenuItemValidation.
    // Only immutable, UI-thread cached availability is read during tracking.
    unsafe impl NSMenuItemValidation for Target {
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, _item: &NSMenuItem) -> bool { self.ivars().enabled }
    }

    impl Target {
        #[unsafe(method(performApplicationCommand:))]
        fn perform(&self, _item: &NSMenuItem) {
            let action = self.ivars();

            if action.enabled { action.producer.menu_command(action.command); }
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker, action: Action) -> Retained<Self> {
        // SAFETY: Initialize declared Rust ivars before NSObject initialization,
        // on the main thread required by this subclass and all AppKit callbacks.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(action)), init] }
    }
}

struct Observation {
    tracking: Tracking,
    producer: Producer,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiMenuObserver"]
    #[ivars = Observation]
    struct Observer;

    // SAFETY: NSObject supplies the inherited protocol implementation.
    unsafe impl NSObjectProtocol for Observer {}

    // SAFETY: Selectors match NSMenuDelegate and are confined to the main thread.
    // Their explicit shared counter owns no application or native menu references.
    unsafe impl NSMenuDelegate for Observer {
        #[unsafe(method(menuWillOpen:))]
        fn opened(&self, _menu: &NSMenu) {
            self.ivars().tracking.opened();
        }

        #[unsafe(method(menuDidClose:))]
        fn closed(&self, _menu: &NSMenu) {
            if self.ivars().tracking.closed() {
                self.ivars().producer.wake();
            }
        }
    }
);

impl Observer {
    fn new(mtm: MainThreadMarker, observation: Observation) -> Retained<Self> {
        // SAFETY: Rust ivars are initialized before NSObject, on the main thread.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(observation)), init] }
    }
}

struct CommandItem {
    item: Retained<NSMenuItem>,
    // NSMenuItem's target is non-owning. Release only after clearing that pointer.
    _target: Retained<Target>,
}

impl Drop for CommandItem {
    fn drop(&mut self) {
        // SAFETY: Removing a target cannot introduce a selector/type mismatch.
        unsafe {
            self.item.setTarget(None);
        }
    }
}

struct Publication {
    revision: u64,
    root: Retained<NSMenu>,
    menus: Vec<Retained<NSMenu>>,
    targets: Vec<CommandItem>,
    observer: Retained<Observer>,
    tracking: Tracking,
    services: Option<Retained<NSMenu>>,
    windows: Option<Retained<NSMenu>>,
}

impl Publication {
    fn new(app: &NSApplication, bar: &Definition, producer: &Producer) -> Self {
        let mtm = app.mtm();
        let tracking = Tracking::default();

        let observer = Observer::new(
            mtm,
            Observation {
                tracking: tracking.clone(),
                producer: producer.clone(),
            },
        );

        let mut publication = Self {
            revision: bar.revision,
            root: NSMenu::new(mtm),
            menus: Vec::new(),
            targets: Vec::new(),
            observer,
            tracking,
            services: None,
            windows: None,
        };

        for menu in &bar.menus {
            let submenu = publication.menu(mtm, menu, producer);
            let item = menu_item(mtm, &menu.title, None, "");
            item.setSubmenu(Some(&submenu));
            publication.root.addItem(&item);
        }

        publication
    }

    fn menu(
        &mut self,
        mtm: MainThreadMarker,
        model: &Group,
        producer: &Producer,
    ) -> Retained<NSMenu> {
        let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(&model.title));
        menu.setDelegate(Some(ProtocolObject::from_ref(&*self.observer)));
        self.menus.push(menu.clone());

        if matches!(model.role, Role::Window) {
            self.windows = Some(menu.clone());
        }

        for item in &model.items {
            let native = match item {
                Item::Separator => NSMenuItem::separatorItem(mtm),
                Item::System { title, action } => system_item(mtm, title, *action),
                Item::Edit { title, action } => {
                    let (selector, shortcut) = editing::binding(*action);
                    let item = menu_item(mtm, title, Some(selector), "");

                    if let Some(shortcut) = shortcut {
                        set_shortcut(&item, shortcut);
                    }

                    item
                }
                Item::Services(title) => {
                    let services = NSMenu::new(mtm);
                    let item = menu_item(mtm, title, None, "");
                    item.setSubmenu(Some(&services));
                    self.services = Some(services);
                    item
                }
                Item::Submenu(model) => {
                    let submenu = self.menu(mtm, model, producer);
                    let item = menu_item(mtm, &model.title, None, "");
                    item.setSubmenu(Some(&submenu));
                    item
                }
                Item::Command {
                    title,
                    command,
                    enabled,
                    selected,
                    shortcut,
                } => {
                    let target = Target::new(
                        mtm,
                        Action {
                            producer: producer.clone(),
                            command: *command,
                            enabled: *enabled,
                        },
                    );

                    let item = menu_item(mtm, title, Some(sel!(performApplicationCommand:)), "");
                    // SAFETY: Target implements this exact one-NSMenuItem action
                    // and stays retained until CommandItem clears the pointer.
                    unsafe {
                        item.setTarget(Some(&target));
                    }
                    item.setEnabled(*enabled);
                    item.setState(if *selected {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });

                    if let Some(shortcut) = shortcut {
                        set_shortcut(&item, *shortcut);
                    }

                    self.targets.push(CommandItem {
                        item: item.clone(),
                        _target: target,
                    });
                    item
                }
            };

            menu.addItem(&native);
        }

        menu
    }
}

impl Drop for Publication {
    fn drop(&mut self) {
        // AppKit may retain a menu after it stops being the main menu. Remove
        // every non-owning delegate before releasing its Rust observer owner.
        for menu in &self.menus {
            menu.setDelegate(None);
        }
    }
}

/// Session-local menu owner. Restore prior registrations only while still owning
/// their native identities; embedding code may have replaced any of them.
pub struct Owner {
    app: Retained<NSApplication>,
    producer: Producer,
    installed: Option<Publication>,
    previous_main: Option<Retained<NSMenu>>,
    previous_services: Option<Retained<NSMenu>>,
    previous_windows: Option<Retained<NSMenu>>,
}

impl Owner {
    /// Retain prior menu registrations without replacing them until publication.
    pub fn new(app: Retained<NSApplication>, producer: Producer) -> Self {
        Self {
            previous_main: app.mainMenu(),
            previous_services: app.servicesMenu(),
            previous_windows: app.windowsMenu(),
            app,
            producer,
            installed: None,
        }
    }

    /// Replace changed publications only outside tracking; unchanged/blocked
    /// calls allocate nothing and do not schedule another attempt.
    pub fn sync(&mut self, model: Option<&Definition>) {
        if self
            .installed
            .as_ref()
            .is_some_and(|installed| installed.tracking.active())
        {
            return;
        }

        let Some(model) = model else {
            self.shutdown();
            return;
        };

        if self
            .installed
            .as_ref()
            .is_some_and(|installed| installed.revision == model.revision)
        {
            return;
        }

        // Construction/retention completes before native registration. Never
        // retain application borrows or dynamically borrowed mailbox state here.
        let publication = Publication::new(&self.app, model, &self.producer);
        self.app.setServicesMenu(publication.services.as_deref());
        self.app.setWindowsMenu(publication.windows.as_deref());
        self.app.setMainMenu(Some(&publication.root));
        self.installed = Some(publication);
    }

    /// Cancel active native tracking before restoring registrations. Repeated
    /// cleanup is inert, including Session's explicit ordering followed by Drop.
    pub fn shutdown(&mut self) {
        let Some(installed) = self.installed.take() else {
            return;
        };

        if installed.tracking.active() {
            // Error/quit teardown may occur during native menu tracking. End
            // that interaction before detaching its hierarchy or Rust targets.
            for menu in &installed.menus {
                menu.cancelTrackingWithoutAnimation();
            }
        }

        // Inspect ownership before changing any registration: AppKit may adjust
        // related menu registrations while replacing the main menu.
        let owns_main = owns(self.app.mainMenu().as_deref(), Some(&installed.root));

        let owns_services = owns(
            self.app.servicesMenu().as_deref(),
            installed.services.as_deref(),
        );

        let owns_windows = owns(
            self.app.windowsMenu().as_deref(),
            installed.windows.as_deref(),
        );

        if owns_main {
            self.app.setMainMenu(self.previous_main.as_deref());
        }

        if owns_services {
            self.app.setServicesMenu(self.previous_services.as_deref());
        }

        if owns_windows {
            self.app.setWindowsMenu(self.previous_windows.as_deref());
        }

        // Drop detaches all item targets and menu observers before releasing them.
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn owns(current: Option<&NSMenu>, installed: Option<&NSMenu>) -> bool {
    current
        .zip(installed)
        .is_some_and(|(current, installed)| ptr::eq(current, installed))
}

fn menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<Sel>,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: All callers use either this module's NSMenuItem target selector,
    // documented one-sender AppKit responder actions, or no selector at all.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    }
}

fn set_shortcut(item: &NSMenuItem, shortcut: Shortcut) {
    item.setKeyEquivalent(&NSString::from_str(&shortcut.key.to_string()));
    let mut modifiers = NSEventModifierFlags::Command;

    if shortcut.shifted {
        modifiers |= NSEventModifierFlags::Shift;
    }

    item.setKeyEquivalentModifierMask(modifiers);
}

fn system_item(mtm: MainThreadMarker, title: &str, action: SystemAction) -> Retained<NSMenuItem> {
    let (selector, key, modifiers) = match action {
        SystemAction::Quit => (sel!(terminate:), "q", NSEventModifierFlags::Command),
        SystemAction::Navigate(Navigation::Back) => {
            (sel!(goBack:), "[", NSEventModifierFlags::Command)
        }
        SystemAction::Navigate(Navigation::Forward) => {
            (sel!(goForward:), "]", NSEventModifierFlags::Command)
        }
        SystemAction::Close => (sel!(performClose:), "w", NSEventModifierFlags::Command),
        SystemAction::Hide => (sel!(hide:), "h", NSEventModifierFlags::Command),
        SystemAction::HideOthers => (
            sel!(hideOtherApplications:),
            "h",
            NSEventModifierFlags::Command | NSEventModifierFlags::Option,
        ),
        SystemAction::ShowAll => (
            sel!(unhideAllApplications:),
            "",
            NSEventModifierFlags::empty(),
        ),
        SystemAction::Minimize => (
            sel!(performMiniaturize:),
            "m",
            NSEventModifierFlags::Command,
        ),
        SystemAction::Zoom => (sel!(performZoom:), "", NSEventModifierFlags::empty()),
        SystemAction::BringAllToFront => (sel!(arrangeInFront:), "", NSEventModifierFlags::empty()),
    };

    let item = menu_item(mtm, title, Some(selector), key);
    item.setKeyEquivalentModifierMask(modifiers);
    item
}
