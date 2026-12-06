//! The flip-model swap chain DirectComposition shows in a window, as both GPU
//! presenters create, resize, attach and detach it.
//!
//! This module owns the swap chain's description, so creation and every
//! resize agree on its format, buffer count and flags, and the composition
//! target and visual that show it in the window. It does not own the device
//! that renders into the buffers or the wrappers around them. Direct3D 11 and
//! Direct3D 12 release their references to the buffers differently, so each
//! presenter does that itself before it calls `resize`.
//!
//! Everything here runs on the window's UI thread, as the presenters do.

use crate::{
    GuiResult, diagnostics,
    graphics::buffers::size::validate_size,
    host::wake::WakeHandle,
    platform::{
        backend::NativeWindow,
        os::windows::{
            self,
            present::{BUFFER_COUNT, workers::frame_wait::FrameWaiter},
        },
        windowing::NativeWindowOps,
    },
};
use ::windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            DirectComposition::{IDCompositionDevice, IDCompositionTarget, IDCompositionVisual},
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED,
                    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                },
                DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIFactory2,
                IDXGISwapChain2,
            },
        },
    },
    core::{IUnknown, Interface, Param},
};
use std::io;

/// The native window handle a composition target is created for.
pub(crate) fn hwnd(window: &NativeWindow) -> GuiResult<HWND> {
    Ok(HWND(
        windows::present::window_hwnd(window)
            .ok_or_else(|| io::Error::other("window has no HWND"))?,
    ))
}

/// The size to create `window`'s swap chain at. DXGI cannot create zero-sized
/// composition buffers. A minimized window uses a placeholder until its first
/// nonzero resize; it is never drawn.
pub(crate) fn initial_size(window: &NativeWindow) -> GuiResult<(u32, u32)> {
    let size = window.surface_size();
    let size = (size.width.max(1), size.height.max(1));
    validate_size(size.0, size.1)?;
    Ok(size)
}

/// Create a composition swap chain of `size` for `device`, the Direct3D 11
/// device or Direct3D 12 command queue that renders into it. Its buffers are
/// premultiplied for `transparent` windows; otherwise DWM ignores their
/// alpha. At most one frame may be queued for presentation.
pub(crate) fn create(
    factory: &IDXGIFactory2,
    device: impl Param<IUnknown>,
    size: (u32, u32),
    transparent: bool,
) -> GuiResult<IDXGISwapChain2> {
    // SAFETY: The factory and device are live COM references, and the
    // description is a local that outlives the call. The swap chain is an
    // owned COM reference.
    let chain: IDXGISwapChain2 = unsafe {
        factory.CreateSwapChainForComposition(
            device,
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
    unsafe { chain.SetMaximumFrameLatency(1)? };
    Ok(chain)
}

/// A worker that waits for `chain` to accept another frame and then wakes
/// `wake`.
pub(crate) fn frame_waiter(chain: &IDXGISwapChain2, wake: WakeHandle) -> GuiResult<FrameWaiter> {
    FrameWaiter::new(
        // SAFETY: This UI-thread-owned swap chain stays live for the call.
        // FrameWaiter takes ownership of the returned waitable handle.
        unsafe { chain.GetFrameLatencyWaitableObject() },
        wake,
    )
}

/// Show `chain` in the window `hwnd` through a new composition target and
/// visual, and commit that.
///
/// # Safety
///
/// `hwnd` must be a live window owned by this UI thread, and the caller must
/// release the returned target before that window is destroyed, so the target
/// never outlives the window it composes into.
pub(crate) unsafe fn attach(
    composition: &IDCompositionDevice,
    hwnd: HWND,
    chain: &IDXGISwapChain2,
) -> GuiResult<(IDCompositionTarget, IDCompositionVisual)> {
    // SAFETY: The caller keeps `hwnd` alive for as long as the target and runs
    // this on its UI thread.
    let target = unsafe { composition.CreateTargetForHwnd(hwnd, true)? };
    // SAFETY: The composition device is live; the visual is owned.
    let visual = unsafe { composition.CreateVisual()? };
    // SAFETY: The visual and target were created above from the live
    // composition device, and `chain` is a live swap chain, which SetContent
    // accepts as a visual's content. All three are owned here for the
    // duration of the calls.
    unsafe {
        visual.SetContent(chain)?;
        target.SetRoot(&visual)?;
        composition.Commit()?;
    }

    Ok((target, visual))
}

/// Take the swap chain out of the window's composition before its buffers are
/// released. Failures are reported rather than returned: teardown must still
/// release the buffers afterwards.
pub(crate) fn detach(composition: &IDCompositionDevice, target: &IDCompositionTarget) {
    // SAFETY: The target and composition device are live COM references owned
    // on this UI thread.
    unsafe {
        if let Err(error) = target.SetRoot(None::<&IDCompositionVisual>) {
            diagnostics::report(format_args!(
                "[rendering] Cannot detach composition target: {error}"
            ));
        }

        if let Err(error) = composition.Commit() {
            diagnostics::report(format_args!(
                "[rendering] Cannot commit composition teardown: {error}"
            ));
        }
    }
}

/// Resize `chain`'s buffers to `width` by `height`.
///
/// # Safety
///
/// No reference to the old buffers may remain, whether held directly, as a
/// device context's target or through a wrapped surface. Work the GPU may
/// still run on them must be synchronized: Direct3D 11 does that for a swap
/// chain's buffers itself, but with Direct3D 12 the caller must first wait for
/// its queue to finish every submission that uses them.
pub(crate) unsafe fn resize(chain: &IDXGISwapChain2, width: u32, height: u32) -> GuiResult<()> {
    // SAFETY: The caller released every reference to the old buffers and
    // synchronized the GPU's use of them, as ResizeBuffers requires. A resize cannot add or remove the frame latency
    // waitable flag, so it repeats the creation flags.
    unsafe {
        chain.ResizeBuffers(
            BUFFER_COUNT,
            width,
            height,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
        )?;
    }

    Ok(())
}
