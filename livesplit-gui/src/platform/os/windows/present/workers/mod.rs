//! Refresh waits and compositor clocks for presentation. The presenter retains worker handles until signaling shutdown.

pub(crate) mod compositor_clock;
pub(crate) mod frame_wait;
#[cfg(test)]
pub(crate) mod test_support;
