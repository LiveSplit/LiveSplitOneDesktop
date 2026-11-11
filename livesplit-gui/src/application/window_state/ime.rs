//! IME request acknowledgement, retry policy and desired cursor geometry.
//!
//! Native windows and input content stay outside this module. Callers supply
//! sanitized logical geometry and submit requests on the owning UI thread. No
//! surrounding text is accepted or advertised, including for secret fields.

use crate::{diagnostics, input::ImeHint, platform::winit::input as winit_input};
use dpi::{LogicalPosition, LogicalSize, Position, Size};
use winit::window::{
    ImeCapabilities, ImeEnableRequest, ImePurpose, ImeRequest, ImeRequestData, ImeRequestError,
};

type Area = (LogicalPosition<f64>, LogicalSize<f64>);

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

            match submit(request) {
                Ok(()) => {
                    self.session = if allowed {
                        Session::Enabled(Some(hint))
                    } else {
                        Session::Disabled
                    };
                    self.applied_area = allowed.then_some(self.desired_area).flatten();
                    self.rejected_allowed = None;
                    self.rejected_area = None;
                    return;
                }
                Err(ImeRequestError::NotEnabled) if !allowed => {
                    self.session = Session::Disabled;
                    self.applied_area = None;
                    self.rejected_allowed = None;
                    return;
                }
                Err(ImeRequestError::NotEnabled) if !retry => {
                    self.session = Session::Disabled;
                    self.applied_area = None;
                }
                Err(ImeRequestError::AlreadyEnabled) if allowed && !retry => {
                    self.session = Session::Enabled(None);
                    self.applied_area = None;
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
        let (position, size) = self.desired_area.unwrap_or_default();
        // Send hints even when both fields allow IME. Updating an active session
        // preserves composition; re-enabling it would fail. In particular never
        // advertise surrounding-text support or send a credential to the IME.
        let capabilities = ImeCapabilities::new()
            .with_hint_and_purpose()
            .with_cursor_area();
        let data = ImeRequestData::default()
            .with_hint_and_purpose(winit_input::ime_hint(hint), ImePurpose::Normal)
            .with_cursor_area(Position::Logical(position), Size::Logical(size));

        if matches!(self.session, Session::Enabled(_)) {
            ImeRequest::Update(data)
        } else {
            ImeRequest::Enable(
                ImeEnableRequest::new(capabilities, data)
                    .expect("cursor area and hint/purpose satisfy the advertised IME capabilities"),
            )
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

        let Some((position, size)) = area else {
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

        let request = ImeRequest::Update(
            ImeRequestData::default()
                .with_cursor_area(Position::Logical(position), Size::Logical(size)),
        );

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
                self.rejected_allowed = None;
            }
            Err(error) => {
                self.rejected_area = area;
                report_failure("cursor-area update", error);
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

    fn area(x: f64) -> Area {
        (LogicalPosition::new(x, 20.0), LogicalSize::new(2.0, 18.0))
    }

    fn assert_private(request: &ImeRequest) {
        let data = match request {
            ImeRequest::Enable(enable) => {
                assert!(!enable.capabilities().surrounding_text());
                enable.request_data()
            }
            ImeRequest::Update(data) => data,
            ImeRequest::Disable => return,
            _ => panic!("unexpected request kind"),
        };

        assert!(data.surrounding_text.is_none());
    }

    #[test]
    fn acknowledged_hints_and_geometry_remain_idle_and_never_send_text() {
        let mut state = State::default();
        state.sync_cursor_area(Some(area(10.0)), |_| {
            panic!("disabled geometry is only retained")
        });
        let mut requests = Vec::new();

        let mut submit = |request| {
            assert_private(&request);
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
        assert!(matches!(
            &requests[..],
            [
                ImeRequest::Enable(_),
                ImeRequest::Update(_),
                ImeRequest::Update(_),
                ImeRequest::Disable
            ]
        ));
        let ImeRequest::Enable(enable) = &requests[0] else {
            unreachable!()
        };

        assert_eq!(
            enable.request_data().hint_and_purpose,
            Some((winit::window::ImeHint::SENSITIVE_DATA, ImePurpose::Normal))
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
            assert_private(&request);
            let ImeRequest::Enable(enable) = request else {
                panic!("focus must retry enabling")
            };
            assert!(enable.request_data().cursor_area.is_some());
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
                assert_private(&request);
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
            assert!(matches!(request, ImeRequest::Enable(_)));
            Ok(())
        });
        assert_eq!(state.applied_area, Some(area(40.0)));
    }
}
