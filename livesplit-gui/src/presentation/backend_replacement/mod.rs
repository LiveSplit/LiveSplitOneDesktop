//! Backend slot ownership through creation, preparation and installation.
//!
//! The caller retains UI-thread window/context state and supplies native factories;
//! this module owns only the old/replacement values and their publication order.
//! Callbacks run at most once. Creation/preparation errors leave the slot empty and
//! release any uninstalled value; they do not restore the old backend or retry work.
//! Native resource timing, platform policy and implicit field Drop remain separate.

use crate::GuiResult;

#[cfg(test)]
mod tests;

pub(crate) fn replace<B, S>(
    backend: &mut Option<B>,
    create: impl FnOnce() -> GuiResult<S>,
    prepare: impl FnOnce(&mut S) -> GuiResult<()>,
    wrap: impl FnOnce(S) -> B,
) -> GuiResult<()> {
    // Detach the composition target before changing native styles. Keeping
    // a stale visual attached would hide successfully rendered GDI frames.
    backend.take();
    let mut replacement = create()?;
    prepare(&mut replacement)?;
    *backend = Some(wrap(replacement));
    Ok(())
}
