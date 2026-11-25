//! One modal screen selection, tied to the specific picker that requested it.
//! The desktop backend owns selection UI. The normal popup result route applies
//! the opaque color to the active editor and propagates it to its owner.

use crate::{
    BackgroundTask, PopupResult, PopupSourceId, PopupValue, WindowId, diagnostics,
    host::file_chooser::ModalGuard,
    platform::{
        desktop::screen_color::{self, Answer},
        window::popup::OWNER_HOSTS_POPUP_INPUT,
        windowing::NativeWindowOps,
    },
    runtime::application::{Application, Runner},
};

pub(crate) struct ScreenPick {
    pub(crate) owner: WindowId,
    source: PopupSourceId,
    task: BackgroundTask<Answer>,
    _modal: ModalGuard,
}

impl<A: Application> Runner<A> {
    pub(crate) fn start_screen_pick(&mut self, owner: WindowId, source: PopupSourceId) {
        if self.native_modal.is_open() {
            return;
        }
        // On Windows the popup is a no-activate surface. Owning a native
        // modal with that HWND makes Windows activate it at teardown and then
        // blur it when the editor resumes, dismissing the surviving picker.
        let native_owner = if OWNER_HOSTS_POPUP_INPUT {
            self.top_level_owner_window_id(owner).unwrap_or(owner)
        } else {
            owner
        };
        let Some((_, window)) = self.parent_window_for_id(native_owner) else {
            return;
        };
        let guard = window.modal_host(self.native_modal.clone()).modal_guard();
        let task = screen_color::pick_color(window.window.native(), &self.executor);
        self.popups.refocused(owner);
        self.screen_pick = Some(ScreenPick {
            owner,
            source,
            task,
            _modal: guard,
        });
    }

    pub(crate) fn finish_screen_pick(&mut self) {
        let Some(operation) = &mut self.screen_pick else {
            return;
        };
        let Some(answer) = operation.task.take_result() else {
            return;
        };
        let ScreenPick { owner, source, .. } =
            self.screen_pick.take().expect("the task just completed");
        // A late response must not edit a replacement picker. Both standalone
        // and embedded editors check the per-instance source identity.
        if self.parent_window_for_id(owner).is_none() {
            return;
        }
        if !OWNER_HOSTS_POPUP_INPUT
            && let Some(popup) = self.popups.iter().find(|p| p.id() == owner)
        {
            popup.window_state.window.native().focus_window();
        }
        match answer.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(Some(color)) => {
                self.deliver_popup_result(
                    owner,
                    &PopupResult::new(source, PopupValue::Color(color)),
                );
            }
            Ok(None) => {}
            Err(error) => diagnostics::report(format_args!("Cannot pick screen color: {error}")),
        }
    }
}
