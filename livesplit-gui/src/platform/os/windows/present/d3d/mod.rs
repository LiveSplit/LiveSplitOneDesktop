//! Skia Ganesh renders straight into DXGI buffers owned by DirectComposition.
//!
//! One device/context/queue is shared by all windows on the event-loop thread.
//! This shares Skia's glyph/texture caches and avoids creating a D3D device for
//! each short-lived popup. There is no GPU readback in the presentation path.

mod buffer_history;
mod fence_event;
mod fence_wait;

use crate::{
    GuiResult, diagnostics,
    graphics::{Canvas, buffers::size::validate_size, from_skia_canvas},
    host::wake::WakeHandle,
    platform::{
        backend::NativeWindow,
        os::windows::{
            self,
            present::{
                BUFFER_COUNT,
                d3d::{buffer_history::BufferHistory, fence_event::FenceEvents, fence_wait::Wake},
                frame_admission, styles,
                workers::frame_wait::FrameWaiter,
            },
        },
        windowing::NativeWindowOps,
    },
    presentation::contracts::SurfaceOptions,
};
use ::windows::{
    Win32::{
        Foundation::{HWND, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Graphics::{
            Direct3D::D3D_FEATURE_LEVEL_11_0,
            Direct3D12::{
                D3D12_FENCE_FLAG_NONE, D3D12_RESOURCE_STATE_PRESENT, D3D12CreateDevice,
                ID3D12Device, ID3D12Fence,
            },
            DirectComposition::{
                DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget,
                IDCompositionVisual,
            },
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED,
                    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                },
                CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND, DXGI_PRESENT,
                DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
                IDXGIFactory4, IDXGISwapChain3,
            },
        },
        System::Threading::WaitForSingleObject,
    },
    core::Interface,
};
use skia_safe::{
    ColorType, Surface,
    gpu::{
        self, BackendRenderTarget, DirectContext, FlushInfo, Protected, SurfaceOrigin, SyncCpu,
        d3d::{BackendContext, TextureResourceInfo},
    },
    surfaces::BackendSurfaceAccess,
};
use std::{cell::RefCell, io, rc::Rc};

/// How long one resize or teardown waits for the GPU to finish its work, in
/// milliseconds, the unit of Win32 waits, so a removed or hung adapter cannot
/// freeze the UI for good. A wait that runs out before the GPU finished is an
/// error: a resizing window then presents without the GPU, and a closing one
/// abandons Skia's shared context.
const FENCE_TIMEOUT_MILLIS: u32 = 5_000;

pub(crate) struct Device {
    // Declaration order is intentional: Skia releases cached GPU objects while
    // its native device and queue are still alive.
    context: DirectContext,
    backend: BackendContext,
    factory: IDXGIFactory4,
    composition: IDCompositionDevice,
    fence: ID3D12Fence,
    fence_value: u64,
    fence_events: FenceEvents,
}

impl Device {
    pub(crate) fn new() -> GuiResult<Self> {
        // SAFETY: Creating a DXGI factory has no preconditions; the returned
        // COM reference owns itself.
        let factory: IDXGIFactory4 = unsafe { CreateDXGIFactory1()? };
        let mut selected = None;

        for index in 0.. {
            // SAFETY: `factory` is a live COM reference; an index past the
            // last adapter is reported as DXGI_ERROR_NOT_FOUND, not UB.
            let adapter = match unsafe { factory.EnumAdapters1(index) } {
                Ok(adapter) => adapter,
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => {
                    break;
                }
                Err(error) => return Err(error.into()),
            };

            // SAFETY: `adapter` is a live COM reference; the description is
            // returned by value.
            let description = unsafe { adapter.GetDesc1()? };

            if description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }

            let mut device: Option<ID3D12Device> = None;

            // SAFETY: `adapter` is live and `device` is a writable out slot
            // that receives an owned COM reference on success.
            if unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device) }.is_ok() {
                let name = String::from_utf16_lossy(&description.Description);
                diagnostics::report(format_args!(
                    "[rendering] D3D12 adapter: {}",
                    name.trim_end_matches('\0')
                ));
                selected = Some((adapter, device.unwrap()));
                break;
            }
        }

        let (adapter, device) =
            selected.ok_or_else(|| io::Error::other("no D3D12 hardware adapter"))?;
        // SAFETY: `device` is live, and the default description (a direct
        // queue with normal priority) outlives the call.
        let queue = unsafe { device.CreateCommandQueue(&Default::default())? };

        let backend = BackendContext {
            adapter,
            device,
            queue,
            memory_allocator: None,
            protected_context: Protected::No,
        };

        // SAFETY: the COM references in backend are retained for the whole Skia
        // context lifetime; all context access remains on this event-loop thread.
        let context = unsafe { gpu::direct_contexts::make_d3d(&backend, None) }
            .ok_or_else(|| io::Error::other("Skia could not create a D3D12 context"))?;
        // A null DXGI device is supported when composition only consumes swap
        // chains. D3D12 has no IDXGIDevice and no D2D surface is needed here.
        //
        // SAFETY: Creating a composition device without a DXGI device has no
        // other preconditions.
        let composition = unsafe { DCompositionCreateDevice(None::<&IDXGIDevice>)? };
        // SAFETY: The D3D12 device is live; the fence is an owned reference.
        let fence = unsafe { backend.device.CreateFence(0, D3D12_FENCE_FLAG_NONE)? };
        Ok(Self {
            context,
            backend,
            factory,
            composition,
            fence,
            fence_value: 0,
            fence_events: FenceEvents::new()?,
        })
    }

    fn wait_idle(&mut self) -> GuiResult<()> {
        // Only resize/destruction wait for the CPU. A queue fence also covers
        // work submitted by DXGI Present, unlike waiting solely for Skia's most
        // recent draw submission. ResizeBuffers requires *all* uses to finish.
        // A failed flush is the owner's to handle like a lost device, so the
        // fence below never waits on work Skia could not submit.
        self.context.flush_and_submit()?;

        // SAFETY: The device is live for `self`; this only queries whether the
        // adapter was removed.
        unsafe {
            self.backend.device.GetDeviceRemovedReason()?;
        }

        self.fence_value += 1;

        // SAFETY: The queue and fence are live for `self` and used on this
        // thread only.
        let completed = unsafe {
            self.backend.queue.Signal(&self.fence, self.fence_value)?;
            self.fence.GetCompletedValue() >= self.fence_value
        };

        if !completed {
            self.wait_for_fence()?;
        }

        // Retire Skia's completed command lists before callers release wrapped
        // swap-chain resources. Keep the shared glyph/image cache alive during
        // interactive resizing instead of purging every window's GPU resources.
        self.context.check_async_work_completion();
        Ok(())
    }

    /// Block until the fence reaches `fence_value`, for at most
    /// `FENCE_TIMEOUT_MILLIS`.
    fn wait_for_fence(&mut self) -> GuiResult<()> {
        // A wait that gives up leaves its notification registered. On an
        // event shared by all waits, that late signal would wake a later
        // wait, possibly another window's, before its own work finished, so
        // each wait gets an event no notification refers to.
        let event = self.fence_events.take()?;

        // SAFETY: The fence and event are live and used on this thread. The
        // event has to stay open until the notification signals it, which
        // `FenceEvents` ensures.
        let registered = unsafe {
            self.fence
                .SetEventOnCompletion(self.fence_value, event.handle())
        };

        if let Err(error) = registered {
            let fate = fence_wait::rejected_registration(error.code());
            self.fence_events.give_back(event, fate);
            return Err(error.into());
        }

        // SAFETY: The event is live and waited on this thread.
        let wake = match unsafe { WaitForSingleObject(event.handle(), FENCE_TIMEOUT_MILLIS) } {
            WAIT_OBJECT_0 => Wake::Signaled,
            WAIT_TIMEOUT => Wake::TimedOut,
            // An event is never abandoned, so this is WAIT_FAILED, whose cause
            // the thread's last error holds until the next OS call.
            _ => Wake::Failed(io::Error::last_os_error()),
        };

        // SAFETY: The fence is live and queried on this thread.
        let completed = unsafe { self.fence.GetCompletedValue() } >= self.fence_value;
        let (result, fate) = fence_wait::settle(wake, completed);
        self.fence_events.give_back(event, fate);

        // A removed or hung adapter must not freeze the UI forever. Errors are
        // surfaced to the caller (see `FENCE_TIMEOUT_MILLIS`).
        Ok(result?)
    }

    #[cfg(test)]
    #[track_caller]
    pub(crate) fn abandon_for_test(&mut self) {
        // Exercise real submission failure and backend recovery without
        // disrupting the user's display driver or removing a physical device.
        self.wait_idle()
            .expect("the test's GPU finishes its work before being abandoned");
        self.context.abandon();
    }
}

pub(crate) struct Presenter {
    frame_waiter: FrameWaiter,
    frame_acquired: bool,
    history: BufferHistory,
    // Release wrapped surfaces before their swap chain, shared context and HWND.
    surfaces: Vec<(Surface, BackendRenderTarget)>,
    target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain3,
    device: Rc<RefCell<Device>>,
    window: NativeWindow,
    size: (u32, u32),
}

impl Presenter {
    pub(crate) fn new(
        device: Rc<RefCell<Device>>,
        window: NativeWindow,
        options: SurfaceOptions,
        wake: WakeHandle,
    ) -> GuiResult<Self> {
        // Skia draws grayscale text, so the text preference has no effect.
        let _ = options.text_antialiasing;
        let transparent = options.transparent;
        let shared = device.borrow();

        // SAFETY: The shared device is live; this only queries whether the
        // adapter was removed.
        unsafe {
            shared.backend.device.GetDeviceRemovedReason()?;
        }

        let hwnd = HWND(
            windows::present::window_hwnd(&window)
                .ok_or_else(|| io::Error::other("window has no HWND"))?,
        );

        let size = window.surface_size();
        // DXGI cannot create zero-sized composition buffers. A minimized window
        // uses a placeholder until its first nonzero resize; it is never drawn.
        let size = (size.width.max(1), size.height.max(1));
        validate_size(size.0, size.1)?;

        // SAFETY: The factory and queue are live, and the description is a
        // local that outlives the call. The size was validated above, and the
        // swap chain is an owned COM reference.
        let swap_chain: IDXGISwapChain3 = unsafe {
            shared.factory.CreateSwapChainForComposition(
                &shared.backend.queue,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.0,
                    Height: size.1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: BUFFER_COUNT,
                    Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: if transparent {
                        DXGI_ALPHA_MODE_PREMULTIPLIED
                    } else {
                        DXGI_ALPHA_MODE_IGNORE
                    },
                    ..Default::default()
                },
                None,
            )?
        }
        .cast()?;

        // SAFETY: The swap chain was created above with the frame latency
        // waitable flag, which this setting requires.
        unsafe {
            swap_chain.SetMaximumFrameLatency(1)?;
        }

        let frame_waiter = FrameWaiter::new(
            // SAFETY: This UI-thread-owned swap chain stays live for the call.
            // FrameWaiter takes ownership of the returned waitable handle.
            unsafe { swap_chain.GetFrameLatencyWaitableObject() },
            wake,
        )?;

        // SAFETY: `window` keeps `hwnd` alive, and this runs on its UI thread.
        // The presenter declares, and so drops, its `target` before `window`,
        // so the target never outlives the HWND it composes into.
        let target = unsafe { shared.composition.CreateTargetForHwnd(hwnd, true)? };
        // SAFETY: The composition device is live; the visual is owned.
        let visual = unsafe { shared.composition.CreateVisual()? };
        // SAFETY: The visual and target were created above from the live
        // composition device, and `swap_chain` is a live IDXGISwapChain1,
        // which SetContent accepts as a visual's content. All three are owned
        // here for the duration of the calls.
        unsafe {
            visual.SetContent(&swap_chain)?;
            target.SetRoot(&visual)?;
            shared.composition.Commit()?;
        }

        drop(shared);

        let mut presenter = Self {
            frame_waiter,
            frame_acquired: false,
            history: BufferHistory::default(),
            surfaces: Vec::new(),
            target,
            _visual: visual,
            swap_chain,
            device,
            window,
            size,
        };

        presenter.wrap_buffers()?;
        styles::set_gpu_composition_style(&presenter.window)?;
        Ok(presenter)
    }

    fn wrap_buffers(&mut self) -> GuiResult<()> {
        let mut device = self.device.borrow_mut();

        for index in 0..BUFFER_COUNT {
            // SAFETY: The swap chain is live and has `BUFFER_COUNT` buffers;
            // the resource is an owned COM reference.
            let resource = unsafe { self.swap_chain.GetBuffer(index)? };

            let target = gpu::backend_render_targets::make_d3d(
                (self.size.0 as i32, self.size.1 as i32),
                &TextureResourceInfo {
                    resource,
                    alloc: None,
                    resource_state: D3D12_RESOURCE_STATE_PRESENT,
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    sample_count: 1,
                    level_count: 1,
                    sample_quality_pattern: 0,
                    protected: Protected::No,
                },
            );

            // D3D texture coordinates originate at the top left. A bottom-left
            // origin here silently flips content and breaks correspondence with
            // the backend's top-left pointer coordinates. Skia's analytic AA handles our 2D UI
            // without a multisampled offscreen surface and extra resolve pass.
            let surface = gpu::surfaces::wrap_backend_render_target(
                &mut device.context,
                &target,
                SurfaceOrigin::TopLeft,
                ColorType::BGRA8888,
                None,
                None,
            )
            .ok_or_else(|| io::Error::other("Skia could not wrap a DXGI back buffer"))?;
            self.surfaces.push((surface, target));
        }

        Ok(())
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) -> GuiResult<()> {
        if width == 0 || height == 0 || self.size == (width, height) {
            return Ok(());
        }

        self.device.borrow_mut().wait_idle()?;
        self.surfaces.clear();

        // SAFETY: On a healthy device `wait_idle` returns once the queue has
        // finished all submitted work. After device removal the fence reports
        // UINT64_MAX as completed and the wait is skipped, but a removed
        // device executes no further work. `surfaces` no longer holds a
        // wrapped buffer, so no reference to the old buffers remains, as
        // ResizeBuffers requires. The flags match those of creation.
        unsafe {
            self.swap_chain.ResizeBuffers(
                BUFFER_COUNT,
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
            )?;
        }

        self.size = (width, height);
        self.history = BufferHistory::default();
        self.wrap_buffers()
    }

    pub(crate) fn frame_ready(&mut self) -> GuiResult<bool> {
        let Self {
            frame_acquired,
            device,
            frame_waiter,
            ..
        } = self;
        frame_admission::acquire(
            frame_acquired,
            || {
                // SAFETY: The presenter retains the live D3D12 COM device on
                // the UI thread; this call only queries its removal status.
                unsafe {
                    device.borrow().backend.device.GetDeviceRemovedReason()?;
                }

                Ok(())
            },
            || frame_waiter.try_acquire(),
        )
    }

    pub(crate) fn draw<T>(
        &mut self,
        draw: impl FnOnce(&Canvas, u8) -> GuiResult<T>,
    ) -> GuiResult<T> {
        debug_assert!(
            self.frame_acquired,
            "every GPU frame must wait for DXGI admission"
        );

        // SAFETY: The swap chain is live; this only reads its buffer index.
        let index = unsafe { self.swap_chain.GetCurrentBackBufferIndex() } as usize;
        // Drawing code only sees the graphics canvas; the Skia surface stays
        // this presenter's.
        self.history.draw(index, |age| {
            draw(from_skia_canvas(self.surfaces[index].0.canvas()), age)
        })
    }

    /// Queue the drawn frame for composition. `sync_interval` 1 waits for
    /// the next refresh; 0 hands the frame to DWM at once, which then shows
    /// the newest frame at its next composition. Callers pass 0 only while
    /// the compositor clock already limits them to one frame per refresh.
    pub(crate) fn present(&mut self, sync_interval: u32) -> GuiResult<()> {
        // Disjoint borrows keep the native body in this backend while the
        // admission helper clears its permit before any native work can fail.
        let Self {
            frame_acquired,
            window,
            swap_chain,
            device,
            surfaces,
            ..
        } = self;
        frame_admission::present(frame_acquired, || {
            styles::set_gpu_composition_style(window)?;
            // SAFETY: The presenter owns this live swap-chain COM reference;
            // buffer wrapping and resizing use the same UI thread.
            let index = unsafe { swap_chain.GetCurrentBackBufferIndex() } as usize;
            let mut device = device.borrow_mut();

            // Explicitly request PRESENT state. Merely flushing draw commands is not
            // a guarantee of the D3D resource-state transition required by DXGI.
            // Skia says a failed flush's results must be discarded, so this frame
            // is not presented; the error reaches the owner like a failed submit.
            device.context.flush_surface_with_access(
                &mut surfaces[index].0,
                BackendSurfaceAccess::Present,
                &FlushInfo::default(),
            )?;

            if !device.context.submit(SyncCpu::No) {
                return Err(io::Error::other("Skia GPU submission failed").into());
            }

            window.pre_present_notify();
            // DWM composes this flip-model chain; CPU and GPU work remain
            // asynchronous, with no per-frame CPU fence or pixel readback.
            // SAFETY: The owned swap chain and wrapped buffers remain alive;
            // the state transition and submission above prepare presentation.
            unsafe {
                swap_chain.Present(sync_interval, DXGI_PRESENT(0)).ok()?;
            }

            Ok(())
        })
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        // Stop the frame waiter first, so it no longer waits on this swap
        // chain's latency handle or wakes the loop while the window's
        // presentation is torn down.
        self.frame_waiter.stop();
        let mut device = self.device.borrow_mut();
        // SAFETY: The target and composition device remain owned on this UI
        // thread. Detach before draining/releasing their swap-chain resources;
        // even a failed detach must still reach the existing GPU cleanup below.
        unsafe {
            if let Err(error) = self.target.SetRoot(None::<&IDCompositionVisual>) {
                diagnostics::report(format_args!(
                    "[rendering] Cannot detach composition target: {error}"
                ));
            }

            if let Err(error) = device.composition.Commit() {
                diagnostics::report(format_args!(
                    "[rendering] Cannot commit composition teardown: {error}"
                ));
            }
        }

        if let Err(error) = device.wait_idle() {
            diagnostics::report(format_args!("[rendering] GPU teardown: {error}"));
            // Once the device is unusable, prevent Skia from sending more work
            // while destroying wrappers. Other windows will fall back on present.
            device.context.abandon();
        }

        self.surfaces.clear();
    }
}

/// Run a windowless pixel test on an isolated hardware canvas. Tests using
/// this fixture require a hardware adapter and must be explicitly enabled.
#[cfg(any(test, feature = "test-support"))]
#[track_caller]
pub fn with_test_gpu_canvas(size: (i32, i32), draw: impl FnOnce(&Canvas)) {
    let mut device = Device::new().unwrap();
    let info = skia_safe::ImageInfo::new_n32_premul(size, None);
    let mut surface = gpu::surfaces::render_target(
        &mut device.context,
        gpu::Budgeted::No,
        &info,
        None,
        SurfaceOrigin::TopLeft,
        None,
        false,
        false,
    )
    .unwrap();
    draw(from_skia_canvas(surface.canvas()));
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires a Direct3D 12 hardware adapter, no window"]
    fn cached_device_rows_replace_old_ink() {
        use crate::graphics::canvas::tests::{LAYER_SIZE, verify_cached_region};
        super::with_test_gpu_canvas(LAYER_SIZE, verify_cached_region);
    }
}
