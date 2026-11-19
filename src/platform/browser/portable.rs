//! Unix launcher lifecycle. A successfully spawned child has one asynchronous
//! waiter until it exits, even if the originating window stops listening.
//! Launchers may remain alive with the viewer. Closing a window must neither
//! kill that viewer nor keep a blocking thread or the UI waiting for it.

use crate::platform::browser::{self, LaunchTask};
use livesplit_gui::BackgroundExecutor;
use std::io;
use tokio::{process::Command, task};
use url::Url;

/// A dialog may disappear before the result arrives. Dropping this task
/// cancels delivery to that dialog. The child waiter below is independent.
pub fn open_from_dialog(
    url: Url,
    executor: Option<&BackgroundExecutor>,
) -> io::Result<Option<LaunchTask>> {
    let executor = executor.ok_or(io::ErrorKind::NotConnected)?;
    Ok(Some(executor.spawn(browser::open(url))))
}

pub async fn open_with(command: &str, url: &str) -> io::Result<()> {
    let mut child = Command::new(command).arg(url).spawn()?;
    // Hand off immediately after spawning, before the first await. Dropping
    // the JoinHandle detaches the waiter rather than cancelling it. Reaping
    // therefore does not depend on another launch or a still-open editor.
    let status = task::spawn(async move { child.wait().await })
        .await
        .map_err(io::Error::other)??;

    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(status.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command as Probe, time::Duration};
    use tokio::{runtime::Builder, time};

    // Generous deadline for CI process scheduling. These helpers never open a
    // desktop application, contact a service or inspect unrelated processes.
    const DEADLINE: Duration = Duration::from_secs(10);

    #[test]
    fn reports_spawn_and_exit_failures() {
        Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                assert!(open_with("true", "one argument").await.is_ok());
                let error = open_with("false", "one argument").await.unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::Other);
                assert_eq!(
                    open_with("/nonexistent/livesplit-test-opener", "argument")
                        .await
                        .unwrap_err()
                        .kind(),
                    io::ErrorKind::NotFound
                );
            });
    }

    #[test]
    fn closing_the_origin_leaves_the_viewer_alive_and_reaps_it_after_exit() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("viewer with spaces");
        let pid_file = dir.path().join("viewer with spaces.pid");
        let release = dir.path().join("viewer with spaces.release");
        // Use the script path as the only argument, just as open/xdg-open get
        // one URL. A bounded fallback also exits the fixture if the test fails.
        fs::write(
            &script,
            r#"echo $$ > "$0.pid"
i=0
while [ ! -f "$0.release" ] && [ "$i" -lt 500 ]; do
    sleep 0.02
    i=$((i + 1))
done
"#,
        )
        .unwrap();

        Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let request =
                    task::spawn(async move { open_with("sh", script.to_str().unwrap()).await });
                let pid = time::timeout(DEADLINE, async {
                    loop {
                        if let Ok(pid) = fs::read_to_string(&pid_file)
                            && let Ok(pid) = pid.trim().parse::<u32>()
                        {
                            break pid;
                        }
                        time::sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .unwrap();

                // A long-lived viewer must not delay a second opener's result.
                assert!(
                    time::timeout(DEADLINE, open_with("false", "second"))
                        .await
                        .unwrap()
                        .is_err()
                );
                assert!(!request.is_finished());
                request.abort();
                assert!(request.await.unwrap_err().is_cancelled());
                assert!(process_exists(pid));
                fs::write(release, []).unwrap();

                // An exited but unreaped child still appears in ps. Wait for the
                // original PID to disappear without starting another browser job.
                time::timeout(DEADLINE, async {
                    while process_exists(pid) {
                        time::sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .unwrap();
            });
    }

    #[track_caller]
    fn process_exists(pid: u32) -> bool {
        let output = Probe::new("ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()
            .unwrap();
        assert!(
            matches!(output.status.code(), Some(0 | 1)),
            "ps failed: {}",
            output.status
        );
        output.status.success()
    }
}
