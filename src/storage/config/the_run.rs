//! Serializable therun.gg preferences shared by configuration and the client.
//! An empty key keeps the feature selections available for a later login.

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct TheRunSettings {
    pub upload_key: String,
    pub live_tracking: bool,
    pub stats_uploading: bool,
}

impl Default for TheRunSettings {
    fn default() -> Self {
        // Match the web app: entering a key enables both features; an empty
        // key disables the integration without losing the toggle preferences.
        Self {
            upload_key: String::new(),
            live_tracking: true,
            stats_uploading: true,
        }
    }
}
