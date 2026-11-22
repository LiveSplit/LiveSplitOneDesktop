//! Per-window content, presentation state, identity and resource lifetimes. The runner coordinates updates across windows.

pub(crate) mod content;
pub(crate) mod lifetime;
pub(crate) mod registry;
pub(crate) mod state;
