//! Caller-owned action identities for one captured menu or suggestion list.
//!
//! Build this map with the entries and retain it until their result is delivered.
//! It owns typed actions, never popup results or native resources. IDs are local
//! indices, so dynamic entries cannot overlap a different command's namespace.

/// One menu's typed action mapping. Insertion allocates only while building the
/// menu; result lookup is constant-time and allocates nothing.
pub struct PopupMenuActionMap<A>(Vec<A>);

impl<A> PopupMenuActionMap<A> {
    /// Starts an empty mapping for a newly built menu.
    pub fn new() -> Self {
        Self(Vec::new())
    }

    /// Retains the action and returns the ID to put on its menu entry.
    pub fn insert(&mut self, action: A) -> usize {
        let id = self.0.len();
        self.0.push(action);
        id
    }

    /// Out-of-range IDs have no action. The caller must match the result to its
    /// captured menu before lookup: IDs are meaningful only within this map.
    pub fn get(&self, id: usize) -> Option<&A> {
        self.0.get(id)
    }

    /// Consume a single-use popup's mapping and move the chosen action out.
    pub fn into_action(mut self, id: usize) -> Option<A> {
        (id < self.0.len()).then(|| self.0.swap_remove(id))
    }
}

impl<A> Default for PopupMenuActionMap<A> {
    fn default() -> Self {
        Self::new()
    }
}
