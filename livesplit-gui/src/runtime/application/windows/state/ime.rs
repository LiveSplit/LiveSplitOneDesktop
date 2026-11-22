//! IME request acknowledgement, retry policy, desired cursor geometry and the
//! surrounding text shared with the input method.
//!
//! Native windows and input content stay outside this module. Callers supply
//! sanitized logical geometry and the focused field's excerpt, and submit
//! requests on the owning UI thread. Secret fields share an empty excerpt.

use crate::{
    diagnostics,
    interaction::events::{ImeHint, ImeSurrounding},
    platform::windowing::{ImeArea as Area, ImeRequest, ImeRequestError},
};
#[cfg(test)]
use dpi::{LogicalPosition, LogicalSize};
use std::rc::Rc;

#[derive(Default)]
enum Session {
    #[default]
    Unknown,
    Disabled,
    // AlreadyEnabled confirms a session, but not our requested privacy hints.
    Enabled(Option<ImeHint>),
}

#[derive(Default)]
pub(crate) struct State {
    session: Session,
    desired_area: Option<Area>,
    applied_area: Option<Area>,
    // Rejecting an unchanged request must not generate native calls or logs on
    // every frame. Retry after a focus/hint change, or a new geometry request;
    // never mark a rejected request as successfully applied.
    rejected_allowed: Option<(bool, ImeHint)>,
    rejected_area: Option<Area>,
    /// The excerpt the content shares; empty until a field shares one.
    desired_surrounding: Rc<ImeSurrounding>,
    /// What content without text shares, allocated once so the per-frame
    /// sync of such content allocates nothing.
    empty_surrounding: Rc<ImeSurrounding>,
    applied_surrounding: Option<Rc<ImeSurrounding>>,
    rejected_surrounding: Option<Rc<ImeSurrounding>>,
}

/// Fields reuse an unchanged excerpt, so comparing pointers settles the
/// steady state without comparing up to 4000 bytes every frame.
fn same(left: &Rc<ImeSurrounding>, right: &Rc<ImeSurrounding>) -> bool {
    Rc::ptr_eq(left, right) || left == right
}

impl State {
    pub(crate) fn sync_allowed(
        &mut self,
        allowed: bool,
        hint: ImeHint,
        mut submit: impl FnMut(ImeRequest) -> Result<(), ImeRequestError>,
    ) {
        let target = (allowed, hint);

        if self.rejected_allowed != Some(target) {
            self.rejected_allowed = None;
        }

        let applied = match self.session {
            Session::Disabled => !allowed,
            Session::Enabled(applied_hint) => allowed && applied_hint == Some(hint),
            Session::Unknown => false,
        };

        if applied || self.rejected_allowed == Some(target) {
            return;
        }

        // Native session state can change independently of the requested state.
        // Repair one Enable/Update mismatch immediately, without polling or an
        // unbounded retry loop. Other failures wait for a changed caller input.
        for retry in [false, true] {
            let request = if allowed {
                self.enable_or_update(hint)
            } else {
                ImeRequest::Disable
            };

            let enables = matches!(request, ImeRequest::Enable { .. });

            match submit(request) {
                Ok(()) => {
                    self.session = if allowed {
                        Session::Enabled(Some(hint))
                    } else {
                        Session::Disabled
                    };
                    self.applied_area = allowed.then_some(self.desired_area).flatten();
                    // Enabling sends the excerpt; a hint update keeps the
                    // applied one, and disabling forgets it.
                    if enables {
                        self.applied_surrounding = Some(self.desired_surrounding.clone());
                    } else if !allowed {
                        self.applied_surrounding = None;
                    }
                    self.rejected_allowed = None;
                    self.rejected_area = None;
                    self.rejected_surrounding = None;
                    return;
                }
                Err(ImeRequestError::NotEnabled) if !allowed => {
                    self.session = Session::Disabled;
                    self.applied_area = None;
                    self.applied_surrounding = None;
                    self.rejected_allowed = None;
                    return;
                }
                Err(ImeRequestError::NotEnabled) if !retry => {
                    self.session = Session::Disabled;
                    self.applied_area = None;
                    self.applied_surrounding = None;
                }
                Err(ImeRequestError::AlreadyEnabled) if allowed && !retry => {
                    self.session = Session::Enabled(None);
                    self.applied_area = None;
                    self.applied_surrounding = None;
                }
                Err(error) => {
                    self.rejected_allowed = Some(target);
                    report_failure("session update", error);
                    return;
                }
            }
        }
    }

    fn enable_or_update(&self, hint: ImeHint) -> ImeRequest {
        let area = self.desired_area.unwrap_or_default();
        // Send hints even when both fields allow IME. Updating an active session
        // preserves composition; re-enabling it would fail. The excerpt follows
        // separately (see `sync_surrounding`); secret fields share none.
        if matches!(self.session, Session::Enabled(_)) {
            ImeRequest::Update {
                hint: Some(hint),
                area,
                surrounding: None,
            }
        } else {
            ImeRequest::Enable {
                hint,
                area,
                surrounding: self.desired_surrounding.clone(),
            }
        }
    }

    /// Whether the platform acknowledged that this window's input method
    /// session is off. A native text editor takes keyboard input only then,
    /// so the root view and the editor never both interpret the key that
    /// started a composition.
    pub(crate) fn is_disabled(&self) -> bool {
        matches!(self.session, Session::Disabled)
    }

    pub(crate) fn sync_cursor_area(
        &mut self,
        area: Option<Area>,
        mut submit: impl FnMut(ImeRequest) -> Result<(), ImeRequestError>,
    ) {
        self.desired_area = area;

        if self.rejected_area != area {
            self.rejected_area = None;
        }

        let Some(new_area) = area else {
            // There is no cursor-area removal request. Losing the editable field
            // disables its session separately; a future Enable uses fresh bounds.
            self.applied_area = None;
            return;
        };

        if !matches!(self.session, Session::Enabled(_))
            || self.applied_area == area
            || self.rejected_area == area
        {
            return;
        }

        let request = ImeRequest::Update {
            hint: None,
            area: new_area,
            surrounding: None,
        };

        match submit(request) {
            Ok(()) => {
                self.applied_area = area;
                self.rejected_area = None;
            }
            Err(ImeRequestError::NotEnabled) => {
                // Re-enable with current hints on the next session sync rather
                // than repeatedly sending geometry to a session that disappeared.
                self.session = Session::Disabled;
                self.applied_area = None;
                self.applied_surrounding = None;
                self.rejected_allowed = None;
            }
            Err(error) => {
                self.rejected_area = area;
                report_failure("cursor-area update", error);
            }
        }
    }

    /// Share the focused field's excerpt with an active session. Updates go
    /// out only when it changed, with the acknowledged caret area, which an
    /// update must carry; a session without one yet receives the excerpt
    /// once its area is known.
    pub(crate) fn sync_surrounding(
        &mut self,
        surrounding: Option<Rc<ImeSurrounding>>,
        mut submit: impl FnMut(ImeRequest) -> Result<(), ImeRequestError>,
    ) {
        self.desired_surrounding = surrounding.unwrap_or_else(|| self.empty_surrounding.clone());

        if self
            .rejected_surrounding
            .as_ref()
            .is_some_and(|rejected| !same(rejected, &self.desired_surrounding))
        {
            self.rejected_surrounding = None;
        }

        let (Session::Enabled(_), Some(area)) = (&self.session, self.applied_area) else {
            return;
        };

        let current = |shared: &Option<Rc<ImeSurrounding>>| {
            shared
                .as_ref()
                .is_some_and(|shared| same(shared, &self.desired_surrounding))
        };

        if current(&self.applied_surrounding) || current(&self.rejected_surrounding) {
            return;
        }

        let request = ImeRequest::Update {
            hint: None,
            area,
            surrounding: Some(self.desired_surrounding.clone()),
        };

        match submit(request) {
            Ok(()) => {
                self.applied_surrounding = Some(self.desired_surrounding.clone());
                self.rejected_surrounding = None;
            }
            Err(ImeRequestError::NotEnabled) => {
                self.session = Session::Disabled;
                self.applied_area = None;
                self.applied_surrounding = None;
                self.rejected_allowed = None;
            }
            Err(error) => {
                self.rejected_surrounding = Some(self.desired_surrounding.clone());
                report_failure("surrounding-text update", error);
            }
        }
    }
}

fn report_failure(operation: &str, error: ImeRequestError) {
    // A missing native capability is expected on some window systems. It is
    // remembered as unsupported for this request, without claiming success.
    if error != ImeRequestError::NotSupported {
        diagnostics::report(format_args!("IME {operation} failed: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::assert_matches;

    fn area(x: f64) -> Area {
        (LogicalPosition::new(x, 20.0), LogicalSize::new(2.0, 18.0))
    }

    #[test]
    fn excerpts_are_shared_on_enable_and_resent_only_when_they_change() {
        let first = Rc::new(ImeSurrounding::around_selection("abc", 3, 3));
        let mut state = State::default();
        state.sync_cursor_area(Some(area(10.0)), |_| unreachable!());
        state.sync_surrounding(Some(first.clone()), |_| {
            panic!("a disabled session only retains the excerpt")
        });

        let mut requests = Vec::new();
        state.sync_allowed(true, ImeHint::NONE, |request| {
            requests.push(request);
            Ok(())
        });
        assert_matches!(
            requests.as_slice(),
            [ImeRequest::Enable { surrounding, .. }] if Rc::ptr_eq(surrounding, &first)
        );

        // The same excerpt, or an equal copy of it, sends nothing.
        state.sync_surrounding(Some(first.clone()), |_| panic!("unchanged"));
        state.sync_surrounding(Some(Rc::new((*first).clone())), |_| panic!("equal"));

        let second = Rc::new(ImeSurrounding::around_selection("abcd", 4, 4));
        state.sync_surrounding(Some(second.clone()), |request| {
            assert_eq!(
                request,
                ImeRequest::Update {
                    hint: None,
                    area: area(10.0),
                    surrounding: Some(second.clone()),
                }
            );
            Ok(())
        });

        // A rejected excerpt does not poll; a different one retries.
        let third = Rc::new(ImeSurrounding::around_selection("x", 1, 1));
        state.sync_surrounding(Some(third.clone()), |_| Err(ImeRequestError::NotSupported));
        state.sync_surrounding(Some(third), |_| panic!("rejected excerpts do not poll"));
        state.sync_surrounding(Some(first), |_| Ok(()));

        // Content without an excerpt shares the window's one empty excerpt.
        state.sync_surrounding(None, |_| Ok(()));
        let empty = state.desired_surrounding.clone();
        state.sync_surrounding(None, |_| panic!("an unchanged empty excerpt stays idle"));
        assert!(Rc::ptr_eq(&state.desired_surrounding, &empty));
        assert!(Rc::ptr_eq(&empty, &state.empty_surrounding));
    }

    #[test]
    fn acknowledged_hints_and_geometry_remain_idle_and_never_send_text() {
        let mut state = State::default();
        state.sync_cursor_area(Some(area(10.0)), |_| {
            panic!("disabled geometry is only retained")
        });
        let mut requests = Vec::new();

        let mut submit = |request| {
            requests.push(request);
            Ok(())
        };

        state.sync_allowed(true, ImeHint::SENSITIVE_DATA, &mut submit);
        state.sync_allowed(true, ImeHint::SENSITIVE_DATA, |_| {
            panic!("unchanged hints stay idle")
        });
        state.sync_cursor_area(Some(area(10.0)), |_| {
            panic!("enable already applied the bounds")
        });
        state.sync_allowed(true, ImeHint::NONE, &mut submit);
        state.sync_cursor_area(Some(area(30.0)), &mut submit);
        state.sync_cursor_area(Some(area(30.0)), |_| {
            panic!("unchanged geometry stays idle")
        });
        state.sync_allowed(false, ImeHint::NONE, &mut submit);
        assert_eq!(
            requests,
            [
                ImeRequest::Enable {
                    hint: ImeHint::SENSITIVE_DATA,
                    area: area(10.0),
                    surrounding: Rc::default(),
                },
                ImeRequest::Update {
                    hint: Some(ImeHint::NONE),
                    area: area(10.0),
                    surrounding: None,
                },
                ImeRequest::Update {
                    hint: None,
                    area: area(30.0),
                    surrounding: None,
                },
                ImeRequest::Disable,
            ]
        );
    }

    #[test]
    fn unsupported_requests_are_not_acknowledged_and_retry_after_focus_changes() {
        let mut state = State::default();
        state.sync_allowed(true, ImeHint::SENSITIVE_DATA, |_| {
            Err(ImeRequestError::NotSupported)
        });
        assert!(matches!(state.session, Session::Unknown));
        state.sync_allowed(true, ImeHint::SENSITIVE_DATA, |_| {
            panic!("rejected input does not poll")
        });
        state.sync_cursor_area(Some(area(40.0)), |_| {
            panic!("an unconfirmed session receives no geometry")
        });
        state.sync_allowed(false, ImeHint::NONE, |_| Ok(()));
        state.sync_allowed(true, ImeHint::SENSITIVE_DATA, |request| {
            assert_eq!(
                request,
                ImeRequest::Enable {
                    hint: ImeHint::SENSITIVE_DATA,
                    area: area(40.0),
                    surrounding: Rc::default(),
                },
                "focus must retry enabling with the retained bounds"
            );
            Ok(())
        });
        assert!(matches!(
            state.session,
            Session::Enabled(Some(ImeHint::SENSITIVE_DATA))
        ));
        assert_eq!(state.applied_area, Some(area(40.0)));
    }

    #[test]
    fn native_session_mismatches_have_one_bounded_retry() {
        for already_enabled in [false, true] {
            let mut state = State::default();

            if !already_enabled {
                state.sync_allowed(true, ImeHint::NONE, |_| Ok(()));
            }

            let mut requests = Vec::new();
            state.sync_allowed(true, ImeHint::SENSITIVE_DATA, |request| {
                requests.push(request);

                if requests.len() == 1 {
                    Err(if already_enabled {
                        ImeRequestError::AlreadyEnabled
                    } else {
                        ImeRequestError::NotEnabled
                    })
                } else {
                    Ok(())
                }
            });
            assert_eq!(requests.len(), 2);
            assert!(matches!(
                state.session,
                Session::Enabled(Some(ImeHint::SENSITIVE_DATA))
            ));
        }

        let mut state = State::default();
        let mut calls = 0;
        state.sync_allowed(true, ImeHint::NONE, |_| {
            calls += 1;
            Err(ImeRequestError::AlreadyEnabled)
        });
        assert_eq!(calls, 2);
        state.sync_allowed(true, ImeHint::NONE, |_| {
            panic!("a repeated mismatch cannot spin")
        });
    }

    #[test]
    fn failed_geometry_keeps_the_acknowledged_bounds_and_rearms_after_session_loss() {
        let mut state = State::default();
        state.sync_cursor_area(Some(area(10.0)), |_| unreachable!());
        state.sync_allowed(true, ImeHint::NONE, |_| Ok(()));
        state.sync_cursor_area(Some(area(20.0)), |_| Err(ImeRequestError::NotSupported));
        assert_eq!(state.applied_area, Some(area(10.0)));
        state.sync_cursor_area(Some(area(20.0)), |_| {
            panic!("unchanged rejected geometry does not poll")
        });
        state.sync_cursor_area(Some(area(30.0)), |_| Ok(()));
        assert_eq!(state.applied_area, Some(area(30.0)));
        state.sync_cursor_area(Some(area(40.0)), |_| Err(ImeRequestError::NotEnabled));
        state.sync_allowed(true, ImeHint::NONE, |request| {
            assert_matches!(request, ImeRequest::Enable { .. });
            Ok(())
        });
        assert_eq!(state.applied_area, Some(area(40.0)));
    }
}
