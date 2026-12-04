//! Reads WinRT UI text size on the UI thread and owns its event registration.
//! The callback can run on a different thread. It may invalidate the originating
//! monitor but must never read a window, publish an appearance or perform layout.

use crate::{
    appearance::theme::TextScale, diagnostics,
    platform::os::windows::preferences::observer::Pending,
};
use std::sync::Arc;
use windows::{Foundation::TypedEventHandler, UI::ViewManagement::UISettings};

pub(crate) struct TextSize {
    settings: UISettings,
    token: Option<i64>,
}

impl TextSize {
    pub(crate) fn new(pending: &Arc<Pending>) -> Option<Self> {
        let settings = UISettings::new()
            .inspect_err(|error| {
                diagnostics::report(format_args!("Cannot activate Windows UISettings: {error}"));
            })
            .ok()?;
        // Subscribe before the first read. A callback racing teardown can
        // only upgrade the weak reference while its original monitor is live.
        let pending = Arc::downgrade(pending);
        let token = settings
            .TextScaleFactorChanged(&TypedEventHandler::new(move |_, _| {
                if let Some(pending) = pending.upgrade() {
                    pending.invalidate();
                }
                Ok(())
            }))
            .inspect_err(|error| {
                // Focus/resume still samples the value if registration fails.
                diagnostics::report(format_args!("Cannot observe Windows text size: {error}"));
            })
            .ok();
        Some(Self { settings, token })
    }

    pub(crate) fn read(&self) -> Option<TextScale> {
        let factor = self
            .settings
            .TextScaleFactor()
            .inspect_err(|error| {
                diagnostics::report(format_args!("Cannot read Windows text size: {error}"));
            })
            .ok()?;
        let scale = TextScale::new(factor);
        if scale.is_none() {
            diagnostics::report(format_args!("Invalid Windows text size: {factor}"));
        }
        scale
    }
}

impl Drop for TextSize {
    fn drop(&mut self) {
        if let Some(token) = self.token
            && let Err(error) = self.settings.RemoveTextScaleFactorChanged(token)
        {
            diagnostics::report(format_args!(
                "Cannot unsubscribe from Windows text size: {error}"
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::wake::WakeHandle;

    #[test]
    #[ignore = "reads the current Windows text size and registers a WinRT event; opens no window"]
    fn native_text_scale_subscription_reads_the_current_preference() {
        let pending = Arc::new(Pending::new(WakeHandle::from_callback(|| {})));
        let size = TextSize::new(&pending).expect("Windows UISettings activates");
        assert!(
            size.token.is_some(),
            "Windows accepted the text change handler"
        );
        let factor = size
            .read()
            .expect("UISettings supplies the current factor")
            .apply(1.0);
        assert!(factor >= 1.0);
    }
}
