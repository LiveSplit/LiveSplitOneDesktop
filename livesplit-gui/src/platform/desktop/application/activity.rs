//! Transition-only ownership of a platform's background activity assertion.
//!
//! Native policy supplies an RAII token; dropping it must end the assertion.
//! This owner adds no timers, notifications or frames, and never reacquires an
//! unchanged lease. The application session clears it during explicit shutdown.

/// One activity token retained across ordinary reconciliation boundaries.
pub struct Lease<T> {
    token: Option<T>,
}

impl<T> Default for Lease<T> {
    fn default() -> Self {
        Self { token: None }
    }
}

impl<T> Lease<T> {
    /// Only a transition to active invokes the native acquisition callback.
    pub fn sync(&mut self, needed: bool, begin: impl FnOnce() -> T) {
        if !needed {
            self.clear();
        } else if self.token.is_none() {
            self.token = Some(begin());
        }
    }

    /// Release at most once, including repeated shutdown or idle callbacks.
    pub fn clear(&mut self) {
        self.token = None;
    }
}

#[cfg(test)]
mod tests {
    use super::Lease;
    use std::cell::Cell;

    struct Token<'a>(&'a Cell<usize>);

    impl Drop for Token<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn repeated_reconciliation_does_not_reacquire_and_idle_releases_once() {
        let acquisitions = Cell::new(0);
        let releases = Cell::new(0);
        let mut lease = Lease::default();

        let begin = || {
            acquisitions.set(acquisitions.get() + 1);
            Token(&releases)
        };

        for _ in 0..3 {
            lease.sync(false, || panic!("idle must not acquire a native assertion"));
        }

        for _ in 0..3 {
            lease.sync(true, begin);
        }

        assert_eq!(acquisitions.get(), 1);
        assert_eq!(releases.get(), 0);
        lease.sync(false, begin);
        lease.clear();
        assert_eq!(releases.get(), 1);
        lease.sync(true, begin);
        assert_eq!(acquisitions.get(), 2);
        drop(lease);
        assert_eq!(releases.get(), 2);
    }
}
