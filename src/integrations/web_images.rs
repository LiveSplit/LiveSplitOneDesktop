//! Starts bounded HTTPS image downloads on the caller's executor. The caller
//! owns cancellation, decoding and publication to a window.

use livesplit_core::networking::speedrun_com::{Client, Error};
use livesplit_gui::{BackgroundExecutor, BackgroundTask};

/// Core's HTTPS transport enforces its timeout and encoded response size cap
/// for both rules artwork and avatars. Window owners cancel by dropping jobs.
pub type Download = BackgroundTask<Result<Vec<u8>, Error>>;

pub fn download(client: &Client, executor: &BackgroundExecutor, url: String) -> Download {
    let client = client.clone();
    executor.spawn(async move { client.image(&url).await })
}
