//! AppKit-session-owned process activity while timing work needs prompt execution.
//!
//! Foundation's process singleton is required by this API but is not used as an
//! application mailbox. Each acquired token has one explicit end in Drop. The
//! session invokes this on its UI thread and releases it on idle or shutdown;
//! no OS settings, wake schedule, display sleep or system sleep are changed.

use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, ns_string};

/// A balanced native activity, independent of rendering or window visibility.
pub struct Activity {
    process: Retained<NSProcessInfo>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Activity {
    pub fn begin() -> Self {
        let process = NSProcessInfo::processInfo();

        // Prevent App Nap for a speedrun/auto splitter even when its window is
        // occluded. Do not request LatencyCritical or disable idle sleep: those
        // stronger policies are unnecessary and would waste laptop power.
        let token = process.beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
            // This is a diagnostic activity identifier, not user-visible UI.
            ns_string!("org.LiveSplit.LiveSplitOne.timer"),
        );

        Self { process, token }
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        // SAFETY: This private token is the retained object returned by this
        // process's begin call. It never escapes, and Drop ends it exactly once
        // before releasing either the token or the process object.
        unsafe { self.process.endActivity(&self.token) };
    }
}
