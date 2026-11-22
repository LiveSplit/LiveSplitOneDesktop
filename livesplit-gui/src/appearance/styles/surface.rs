//! Paint styles that can follow the surface under a retained control. The
//! presenter owns the selector. Neither style may change the control's metrics.

use std::{cell::Cell, ops::Deref, rc::Rc};

/// A plain widget keeps just its original style and an empty pointer. Popup
/// controls can share their panel's selector and precompute the glass variant
/// once, without rebuilding a focused widget when presentation changes.
pub struct SurfaceStyle<S> {
    ordinary: S,
    material: Option<Box<(Rc<Cell<bool>>, S)>>,
}

impl<S> From<S> for SurfaceStyle<S> {
    fn from(ordinary: S) -> Self {
        Self {
            ordinary,
            material: None,
        }
    }
}

impl<S> SurfaceStyle<S> {
    pub(crate) fn adaptive(ordinary: S, glass: S, visible: &Rc<Cell<bool>>) -> Self {
        Self {
            ordinary,
            material: Some(Box::new((visible.clone(), glass))),
        }
    }
}

impl<S> Deref for SurfaceStyle<S> {
    type Target = S;

    fn deref(&self) -> &S {
        if let Some(material) = &self.material
            && material.0.get()
        {
            &material.1
        } else {
            &self.ordinary
        }
    }
}
