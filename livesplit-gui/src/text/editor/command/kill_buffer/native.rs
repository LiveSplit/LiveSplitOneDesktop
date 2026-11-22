//! No kill ring of this crate's own: a native text editor keeps its own.

/// An empty session handle. The runner still owns one and hands it to edit
/// commands, but nothing captures or yanks through it. As with the portable
/// buffer, callers create it through `Default` only.
#[derive(Clone, Default)]
pub struct KillBuffer {
    _private: (),
}
