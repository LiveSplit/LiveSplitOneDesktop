//! Native Linux window lifetime and teardown tests. The harness runs once per selected display protocol.

// The harness observes winit's window destruction notifications, which the
// windowing contract does not carry. The Win32 backend destroys a window
// synchronously when its last owner drops, so native destruction follows the
// runner's release order, which the runner's own tests cover. Of winit's
// platforms, only Linux runs it; macOS keeps its event loop on the main thread.
mod native_teardown;
