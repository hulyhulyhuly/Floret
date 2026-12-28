//! Where windows are on the screens, and moving them. GPUI does neither in a way
//! that fits here: it moves no windows, and tells their place in logical pixels,
//! which are of different sizes on screens with different scales.
//!
//! Like the functions of [`crate::window_ext`], these must be called on the main
//! thread, and those that take a window not inside a GPUI update: a window that is
//! moved, or found under the pointer, is told so at once. Only [`placement`] can be
//! called anywhere, because nobody hears of it.

use std::time::Duration;

use raw_window_handle::RawWindowHandle;

#[cfg(target_os = "linux")]
use crate::PlatformError;
use crate::Result;

/// A rectangle on the screens, which are measured to the right and down. In physical
/// pixels on Windows and in points on macOS, so it only fits others from here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl ScreenRect {
    pub fn right(&self) -> f64 {
        self.left + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.top + self.height
    }

    /// Whether they have more in common than an edge.
    pub fn intersects(&self, other: &Self) -> bool {
        self.left < other.right()
            && other.left < self.right()
            && self.top < other.bottom()
            && other.top < self.bottom()
    }
}

/// A window, and the screen that most of it is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// What the user sees of the window: without the invisible borders that Windows
    /// adds for the mouse.
    pub window: ScreenRect,
    /// The screen without the taskbar, the Dock and the menu bar.
    pub screen: ScreenRect,
    /// How long a logical pixel of the window is here.
    pub logical_pixel: f64,
}

/// Where `window` is.
///
/// Fails with [`crate::PlatformError::Unsupported`] on Linux: Wayland tells no
/// program where its windows are.
///
/// # Safety
///
/// The handle must refer to a live window for the duration of the call; on macOS
/// its `ns_view` must point to a valid `NSView`.
pub unsafe fn placement(window: RawWindowHandle) -> Result<Placement> {
    cfg_select! {
        target_os = "windows" => win32::placement(window),
        // SAFETY: forwarded from this function's own contract.
        target_os = "macos" => unsafe { appkit::placement(window) },
        target_os = "linux" => {
            let _ = window;
            Err(PlatformError::unsupported("asking where a window is"))
        }
    }
}

/// Moves what the user sees of `window` to `left` and `top`. With `raise`, it also
/// comes to the front of its layer, without getting the focus. One that is maximized gets
/// the size back that it had before that.
///
/// Fails with [`crate::PlatformError::Unsupported`] on Linux.
///
/// # Safety
///
/// As for [`placement`].
pub unsafe fn move_window(
    window: RawWindowHandle,
    (left, top): (f64, f64),
    raise: bool,
) -> Result<()> {
    cfg_select! {
        target_os = "windows" => win32::move_window(window, (left, top), raise),
        // SAFETY: forwarded from this function's own contract.
        target_os = "macos" => unsafe { appkit::move_window(window, (left, top), raise) },
        target_os = "linux" => {
            let _ = (window, left, top, raise);
            Err(PlatformError::unsupported("moving a window"))
        }
    }
}

/// Whether a part of `area` is on a screen, also behind the taskbar, the Dock or the menu
/// bar.
///
/// Fails with [`crate::PlatformError::Unsupported`] on Linux.
pub fn is_on_screen(area: ScreenRect) -> Result<bool> {
    cfg_select! {
        target_os = "windows" => Ok(win32::is_on_screen(area)),
        target_os = "macos" => appkit::is_on_screen(area),
        target_os = "linux" => {
            let _ = area;
            Err(PlatformError::unsupported("asking where the screens are"))
        }
    }
}

/// How long after a drag [`placement`] may still tell an older place of the window.
/// macOS tells a program only about every 100 ms where the user has dragged its window.
pub const SETTLE_TIME: Duration =
    Duration::from_millis(if cfg!(target_os = "macos") { 150 } else { 0 });

/// What the user is doing right now, wherever the pointer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UserInput {
    /// The mouse button that windows are dragged with is held.
    pub button: bool,
    /// The key is held with which a window stays where it is let go: Alt on Windows,
    /// and Shift on macOS, which has a use of its own for Option during a drag.
    pub place_freely: bool,
    /// The system is moving or resizing one of our windows for the user. On Windows,
    /// that goes on for a moment after the button is up, and only then is the window
    /// in its last place. Never on macOS, which does not tell.
    pub in_move_loop: bool,
}

impl UserInput {
    /// Whether the user may be moving or resizing one of our windows. On macOS, they may as
    /// long as the button is held, whatever it was pressed on.
    pub fn may_move_window(self) -> bool {
        self.in_move_loop || (cfg!(target_os = "macos") && self.button)
    }
}

/// What the user is doing. Nothing on Linux, where no program is told.
pub fn user_input() -> UserInput {
    cfg_select! {
        target_os = "windows" => win32::user_input(),
        target_os = "macos" => appkit::user_input(),
        target_os = "linux" => UserInput::default(),
    }
}

/// Where the pointer is, to the right and down in the units of [`ScreenRect`].
///
/// Fails with [`crate::PlatformError::Unsupported`] on Linux.
pub fn pointer() -> Result<(f64, f64)> {
    cfg_select! {
        target_os = "windows" => win32::pointer(),
        target_os = "macos" => appkit::pointer(),
        target_os = "linux" => Err(PlatformError::unsupported("asking where the pointer is")),
    }
}

/// Which of `windows` is at `point`, if `dragged` were not there: the user holds that one
/// by the pointer, so it hides what they mean. `None` if anything else is in front there.
///
/// Fails with [`crate::PlatformError::Unsupported`] on Linux.
///
/// # Safety
///
/// As for [`placement`], for all of the windows.
pub unsafe fn window_behind(
    dragged: RawWindowHandle,
    point: (f64, f64),
    windows: &[RawWindowHandle],
) -> Result<Option<usize>> {
    cfg_select! {
        target_os = "windows" => win32::window_behind(dragged, point, windows),
        // SAFETY: forwarded from this function's own contract.
        target_os = "macos" => unsafe { appkit::window_behind(dragged, point, windows) },
        target_os = "linux" => {
            let _ = (dragged, point, windows);
            Err(PlatformError::unsupported(
                "looking up the window behind another one",
            ))
        }
    }
}

/// Where to put `window`, which was let go close to something, so that it lines up:
/// with the edges of the `screen`, and with those of the `others` that are its
/// neighbors, to which it keeps the `gap`. `None` if it can stay.
///
/// `reach` is how far it may move for that, in each direction.
pub fn snapped(
    window: ScreenRect,
    others: &[ScreenRect],
    screen: ScreenRect,
    reach: f64,
    gap: f64,
) -> Option<(f64, f64)> {
    let mut lefts = vec![screen.left, screen.right() - window.width];
    let mut tops = vec![screen.top, screen.bottom() - window.height];
    for other in others {
        // How far they are apart; how much they overlap if negative.
        let across = (other.left - window.right()).max(window.left - other.right());
        let down = (other.top - window.bottom()).max(window.top - other.bottom());
        if !(-reach..=gap + reach).contains(&across.max(down)) {
            // Too far away, or one lies on the other, which is not about edges.
            continue;
        }
        let beside_x = [other.right() + gap, other.left - gap - window.width];
        let beside_y = [other.bottom() + gap, other.top - gap - window.height];
        let level_x = [other.left, other.right() - window.width];
        let level_y = [other.top, other.bottom() - window.height];
        if across >= down {
            lefts.extend(beside_x);
            tops.extend(level_y);
        } else {
            lefts.extend(level_x);
            tops.extend(beside_y);
        }
    }
    let left = nearest(window.left, &lefts, reach);
    let top = nearest(window.top, &tops, reach);
    (left != window.left || top != window.top).then_some((left, top))
}

/// The one of `places` that is closest to `from`, or `from` itself if none is
/// within `reach`.
fn nearest(from: f64, places: &[f64], reach: f64) -> f64 {
    places
        .iter()
        .copied()
        .filter(|place| (place - from).abs() <= reach)
        .min_by(|a, b| (a - from).abs().total_cmp(&(b - from).abs()))
        .unwrap_or(from)
}

/// Places for windows of the given `sizes` next to `anchor`: in a column from its
/// top edge down, and in further columns if the `screen` is not high enough. On the
/// right of it, unless there is only room on the left.
///
/// Nothing leaves the screen. If it is too full, windows overlap instead.
pub fn beside(
    anchor: ScreenRect,
    sizes: &[(f64, f64)],
    screen: ScreenRect,
    gap: f64,
) -> Vec<(f64, f64)> {
    let widest = sizes.iter().map(|(width, _)| *width).fold(0., f64::max);
    let room_right = screen.right() - anchor.right();
    let room_left = anchor.left - screen.left;
    let is_right = room_right >= widest + gap || room_right >= room_left;

    // The edge of the current column that is closer to the anchor.
    let mut edge = if is_right {
        anchor.right() + gap
    } else {
        anchor.left - gap
    };
    let mut column_width = 0_f64;
    let mut next_top = anchor.top;
    let mut places = Vec::with_capacity(sizes.len());
    for &(width, height) in sizes {
        let is_first = column_width == 0.;
        if !is_first && next_top + height > screen.bottom() {
            let step = column_width + gap;
            edge += if is_right { step } else { -step };
            column_width = 0.;
            next_top = anchor.top;
        }
        let left = if is_right { edge } else { edge - width };
        let left = left.min(screen.right() - width).max(screen.left);
        let top = next_top.min(screen.bottom() - height).max(screen.top);
        places.push((left, top));
        column_width = column_width.max(width);
        next_top = top + height + gap;
    }
    places
}

#[cfg(target_os = "windows")]
mod win32 {
    use std::{io, ptr};

    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
        MonitorFromRect, MonitorFromWindow,
    };
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VIRTUAL_KEY, VK_LBUTTON, VK_MENU, VK_RBUTTON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GUI_INMOVESIZE, GUITHREADINFO, GW_HWNDNEXT, GetAncestor, GetCursorPos,
        GetGUIThreadInfo, GetSystemMetrics, GetWindow, GetWindowRect, HWND_TOP, IsIconic,
        IsWindowVisible, IsZoomed, SM_SWAPBUTTON, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowPos, ShowWindow, WS_EX_TRANSPARENT, WindowFromPoint,
    };

    use super::{Placement, ScreenRect, UserInput};
    use crate::Result;
    use crate::window_ext::win32::{hwnd, read_ex_style};

    /// The windows can change places while we go from one to the next, and then that need
    /// not come to an end. A desktop has a few hundred of them, most of them hidden.
    const MOST_WINDOWS: usize = 5000;

    /// `USER_DEFAULT_SCREEN_DPI`.
    const DPI_AT_FULL_SCALE: f64 = 96.;
    const EMPTY: RECT = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    impl From<RECT> for ScreenRect {
        fn from(rect: RECT) -> Self {
            Self {
                left: f64::from(rect.left),
                top: f64::from(rect.top),
                width: f64::from(rect.right - rect.left),
                height: f64::from(rect.bottom - rect.top),
            }
        }
    }

    pub(super) fn is_on_screen(area: ScreenRect) -> bool {
        let rect = RECT {
            left: area.left.round() as i32,
            top: area.top.round() as i32,
            right: area.right().round() as i32,
            bottom: area.bottom().round() as i32,
        };
        // SAFETY: read-only query; `rect` outlives it.
        !unsafe { MonitorFromRect(&raw const rect, MONITOR_DEFAULTTONULL) }.is_null()
    }

    /// The window with its invisible borders, which is what `SetWindowPos` moves.
    fn outer_rect(hwnd: HWND) -> Result<RECT> {
        let mut rect = EMPTY;
        // SAFETY: plain call on a window handle; `rect` outlives it.
        if unsafe { GetWindowRect(hwnd, &raw mut rect) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(rect)
    }

    fn visible_rect(hwnd: HWND) -> Result<RECT> {
        let outer = outer_rect(hwnd)?;
        let mut rect = EMPTY;
        // SAFETY: the attribute is a RECT, and `rect` outlives the call.
        let result = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                ptr::from_mut(&mut rect).cast(),
                size_of::<RECT>() as u32,
            )
        };
        // Not known for a window that has never been shown.
        let is_known = result >= 0 && rect.right > rect.left && rect.bottom > rect.top;
        Ok(if is_known { rect } else { outer })
    }

    pub(super) fn user_input() -> UserInput {
        // The highest bit, which makes the number negative, says that it is down.
        // SAFETY: plain call.
        let is_down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
        // That function takes no notice of swapped buttons.
        // SAFETY: plain call.
        let is_swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        UserInput {
            button: is_down(if is_swapped { VK_RBUTTON } else { VK_LBUTTON }),
            place_freely: is_down(VK_MENU),
            in_move_loop: in_move_loop(),
        }
    }

    /// Whether the system moves or resizes a window of this thread for the user.
    fn in_move_loop() -> bool {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            flags: 0,
            hwndActive: ptr::null_mut(),
            hwndFocus: ptr::null_mut(),
            hwndCapture: ptr::null_mut(),
            hwndMenuOwner: ptr::null_mut(),
            hwndMoveSize: ptr::null_mut(),
            hwndCaret: ptr::null_mut(),
            rcCaret: EMPTY,
        };
        // SAFETY: read-only query; `info` outlives it. If it fails, no flag is set.
        unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &raw mut info) };
        info.flags & GUI_INMOVESIZE != 0
    }

    pub(super) fn pointer() -> Result<(f64, f64)> {
        let mut point = POINT { x: 0, y: 0 };
        // SAFETY: plain call; `point` outlives it.
        if unsafe { GetCursorPos(&raw mut point) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok((f64::from(point.x), f64::from(point.y)))
    }

    pub(super) fn window_behind(
        dragged: RawWindowHandle,
        (x, y): (f64, f64),
        windows: &[RawWindowHandle],
    ) -> Result<Option<usize>> {
        let dragged = hwnd(dragged)?;
        let windows = windows
            .iter()
            .map(|window| hwnd(*window))
            .collect::<Result<Vec<_>>>()?;
        let point = POINT {
            x: x.round() as i32,
            y: y.round() as i32,
        };
        // SAFETY: read-only queries; both return null if there is no window.
        let in_front = unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) };
        let hit = if in_front == dragged {
            next_behind(dragged, point)
        } else {
            in_front
        };
        Ok(windows.iter().position(|window| *window == hit))
    }

    /// The window at `point` that `window` hides there, or null.
    pub(super) fn next_behind(window: HWND, point: POINT) -> HWND {
        let mut current = window;
        for _ in 0..MOST_WINDOWS {
            // SAFETY: read-only query; it returns null after the last window.
            current = unsafe { GetWindow(current, GW_HWNDNEXT) };
            if current.is_null() || can_be_hit(current, point) {
                return current;
            }
        }
        ptr::null_mut()
    }

    /// Whether the user sees `window` at `point`, and a click there would reach it.
    fn can_be_hit(window: HWND, point: POINT) -> bool {
        // SAFETY: read-only queries; a window that is gone is neither.
        let is_shown = unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 };
        let is_there = visible_rect(window).is_ok_and(|rect| {
            (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
        });
        // Overlays of other programs can cover the whole screen and let everything through.
        is_shown
            && is_there
            && !is_cloaked(window)
            && read_ex_style(window).is_ok_and(|style| style & WS_EX_TRANSPARENT == 0)
    }

    /// Whether Windows keeps `window` from being seen, because it is on another virtual
    /// desktop, for example.
    fn is_cloaked(window: HWND) -> bool {
        let mut reason = 0_u32;
        // SAFETY: the attribute is a DWORD, and `reason` outlives the call.
        let result = unsafe {
            DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                ptr::from_mut(&mut reason).cast(),
                size_of::<u32>() as u32,
            )
        };
        result >= 0 && reason != 0
    }

    pub(super) fn placement(handle: RawWindowHandle) -> Result<Placement> {
        let hwnd = hwnd(handle)?;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            rcMonitor: EMPTY,
            rcWork: EMPTY,
            dwFlags: 0,
        };
        // SAFETY: plain calls; the flag makes sure that there is a monitor, and
        // `monitor` outlives them.
        let found = unsafe {
            GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &raw mut monitor,
            )
        };
        if found == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(Placement {
            window: visible_rect(hwnd)?.into(),
            screen: monitor.rcWork.into(),
            // SAFETY: plain call on a window handle, which has just been used.
            logical_pixel: f64::from(unsafe { GetDpiForWindow(hwnd) }) / DPI_AT_FULL_SCALE,
        })
    }

    pub(super) fn move_window(
        handle: RawWindowHandle,
        (left, top): (f64, f64),
        raise: bool,
    ) -> Result<()> {
        let hwnd = hwnd(handle)?;
        // Wherever it goes, Windows would take it for maximized.
        // SAFETY: plain calls on a window handle; what it was before does not matter.
        unsafe {
            if IsZoomed(hwnd) != 0 {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        let (outer, visible) = (outer_rect(hwnd)?, visible_rect(hwnd)?);
        let x = left.round() as i32 + outer.left - visible.left;
        let y = top.round() as i32 + outer.top - visible.top;
        let mut flags = SWP_NOSIZE | SWP_NOACTIVATE;
        if !raise {
            flags |= SWP_NOZORDER;
        }
        // SAFETY: plain call on a window handle.
        if unsafe { SetWindowPos(hwnd, HWND_TOP, x, y, 0, 0, flags) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod appkit {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSScreen, NSWindow};
    use objc2_foundation::{NSPoint, NSRect};
    use raw_window_handle::RawWindowHandle;

    use super::{Placement, ScreenRect, UserInput};
    use crate::window_ext::appkit::{main_thread, window_of};
    use crate::{PlatformError, Result};

    pub(super) fn user_input() -> UserInput {
        UserInput {
            button: NSEvent::pressedMouseButtons() & 1 != 0,
            place_freely: NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Shift),
            in_move_loop: false,
        }
    }

    /// AppKit measures from the bottom of the first screen up. The height of that one
    /// turns this around.
    fn first_screen_height(main_thread: MainThreadMarker) -> Result<f64> {
        NSScreen::screens(main_thread)
            .firstObject()
            .map(|screen| screen.frame().size.height)
            .ok_or_else(no_screen)
    }

    fn no_screen() -> PlatformError {
        PlatformError::InvalidWindowHandle("the window is on no screen")
    }

    pub(super) fn is_on_screen(area: ScreenRect) -> Result<bool> {
        let main_thread = main_thread()?;
        let height = first_screen_height(main_thread)?;
        let screens = NSScreen::screens(main_thread).to_vec();
        let mut screens = screens.iter();
        Ok(screens.any(|screen| from_top(screen.frame(), height).intersects(&area)))
    }

    pub(super) fn pointer() -> Result<(f64, f64)> {
        let height = first_screen_height(main_thread()?)?;
        let pointer = NSEvent::mouseLocation();
        Ok((pointer.x, height - pointer.y))
    }

    /// # Safety
    ///
    /// For AppKit handles, `ns_view` must point to a live `NSView`.
    pub(super) unsafe fn window_behind(
        dragged: RawWindowHandle,
        (x, y): (f64, f64),
        windows: &[RawWindowHandle],
    ) -> Result<Option<usize>> {
        let main_thread = main_thread()?;
        // SAFETY: forwarded from this function's own contract.
        let dragged = unsafe { window_of(dragged, main_thread) }?.windowNumber();
        let point = NSPoint::new(x, first_screen_height(main_thread)? - y);
        // The window in front there, or the one in front of all below the given one.
        let hit_below = |above| {
            NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(point, above, main_thread)
        };
        let in_front = hit_below(0);
        let hit = if in_front == dragged {
            hit_below(dragged)
        } else {
            in_front
        };
        for (index, window) in windows.iter().enumerate() {
            // SAFETY: as above.
            if unsafe { window_of(*window, main_thread) }?.windowNumber() == hit {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }

    fn from_top(rect: NSRect, first_screen_height: f64) -> ScreenRect {
        ScreenRect {
            left: rect.origin.x,
            top: first_screen_height - (rect.origin.y + rect.size.height),
            width: rect.size.width,
            height: rect.size.height,
        }
    }

    /// # Safety
    ///
    /// For an AppKit handle, `ns_view` must point to a live `NSView`.
    pub(super) unsafe fn placement(handle: RawWindowHandle) -> Result<Placement> {
        let main_thread = main_thread()?;
        // SAFETY: forwarded from this function's own contract.
        let window = unsafe { window_of(handle, main_thread) }?;
        let height = first_screen_height(main_thread)?;
        let screen = window
            .screen()
            .or_else(|| NSScreen::mainScreen(main_thread))
            .ok_or_else(no_screen)?;
        Ok(Placement {
            window: from_top(window.frame(), height),
            screen: from_top(screen.visibleFrame(), height),
            // Points are logical pixels.
            logical_pixel: 1.,
        })
    }

    /// # Safety
    ///
    /// For an AppKit handle, `ns_view` must point to a live `NSView`.
    pub(super) unsafe fn move_window(
        handle: RawWindowHandle,
        (left, top): (f64, f64),
        raise: bool,
    ) -> Result<()> {
        let main_thread = main_thread()?;
        // SAFETY: forwarded from this function's own contract.
        let window = unsafe { window_of(handle, main_thread) }?;
        let height = first_screen_height(main_thread)?;
        window.setFrameTopLeftPoint(NSPoint::new(left, height - top));
        if raise {
            window.orderFrontRegardless();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: ScreenRect = ScreenRect {
        left: 0.,
        top: 0.,
        width: 1000.,
        height: 600.,
    };

    fn rect(left: f64, top: f64, width: f64, height: f64) -> ScreenRect {
        ScreenRect {
            left,
            top,
            width,
            height,
        }
    }

    const REACH: f64 = 10.;
    const GAP: f64 = 8.;

    fn snapped_to(window: ScreenRect, others: &[ScreenRect]) -> Option<(f64, f64)> {
        snapped(window, others, SCREEN, REACH, GAP)
    }

    #[test]
    fn a_window_let_go_next_to_another_keeps_the_gap_and_is_level_with_it() {
        let other = rect(400., 200., 200., 150.);
        for (dropped, snapped) in [
            // Right, left, below and above; too close or too far away.
            ((611., 205.), (608., 200.)),
            ((602., 195.), (608., 200.)),
            ((297., 206.), (292., 200.)),
            ((393., 361.), (400., 358.)),
            ((406., 85.), (400., 92.)),
            // Level at the lower or right edge, if that one is closer.
            ((610., 247.), (608., 250.)),
            ((497., 360.), (500., 358.)),
        ] {
            let window = rect(dropped.0, dropped.1, 100., 100.);
            assert_eq!(snapped_to(window, &[other]), Some(snapped), "{dropped:?}");
            let window = rect(snapped.0, snapped.1, 100., 100.);
            assert_eq!(snapped_to(window, &[other]), None, "it can stay there");
        }
    }

    #[test]
    fn the_edges_of_the_screen_count_without_a_gap() {
        let (window, others) = (|left, top| rect(left, top, 200., 100.), &[]);
        assert_eq!(snapped_to(window(7., 300.), others), Some((0., 300.)));
        assert_eq!(snapped_to(window(-6., 4.), others), Some((0., 0.)));
        assert_eq!(snapped_to(window(795., 507.), others), Some((800., 500.)));
        // Pushed out on purpose.
        assert_eq!(snapped_to(window(-60., 300.), others), None);
    }

    #[test]
    fn what_is_not_a_neighbor_does_not_matter() {
        let other = rect(400., 200., 200., 150.);
        for (left, top) in [
            // Free on all sides.
            (640., 260.),
            // At the height of the other one, but far away.
            (750., 203.),
            // One lies on the other.
            (404., 203.),
            (450., 230.),
        ] {
            let window = rect(left, top, 100., 100.);
            assert_eq!(snapped_to(window, &[other]), None, "{left}, {top}");
        }
    }

    #[test]
    fn the_closest_edge_wins() {
        // Between two others, 4 away from the place next to one and 2 from the other.
        let others = [rect(100., 200., 200., 150.), rect(416., 200., 200., 150.)];
        let window = rect(306., 200., 100., 100.);
        assert_eq!(snapped_to(window, &others), Some((308., 200.)));
    }

    #[test]
    fn windows_go_below_each_other_on_the_right() {
        let places = beside(
            rect(100., 50., 200., 150.),
            &[(200., 100.), (300., 100.)],
            SCREEN,
            10.,
        );
        assert_eq!(places, [(310., 50.), (310., 160.)]);
    }

    #[test]
    fn they_go_to_the_left_if_only_there_is_room() {
        let places = beside(
            rect(750., 50., 200., 150.),
            &[(200., 100.), (300., 100.)],
            SCREEN,
            10.,
        );
        // Side by side with the anchor, whatever their width is.
        assert_eq!(places, [(540., 50.), (440., 160.)]);
    }

    #[test]
    fn what_does_not_fit_below_starts_another_column() {
        let sizes = [(100., 250.), (150., 250.), (100., 250.)];
        let places = beside(rect(100., 50., 200., 150.), &sizes, SCREEN, 10.);
        assert_eq!(places, [(310., 50.), (310., 310.), (470., 50.)]);

        let places = beside(rect(700., 50., 200., 150.), &sizes, SCREEN, 10.);
        assert_eq!(places, [(590., 50.), (540., 310.), (430., 50.)]);
    }

    #[test]
    fn nothing_leaves_the_screen() {
        // Another screen, to the left of the first one and higher.
        let screen = rect(-800., -200., 800., 500.);
        for anchor in [
            rect(-790., 200., 300., 90.),
            rect(-300., -190., 290., 400.),
            rect(-795., -195., 790., 490.),
        ] {
            let sizes = [(300., 200.), (400., 450.), (250., 90.), (350., 300.)];
            for (place, size) in beside(anchor, &sizes, screen, 8.).iter().zip(sizes) {
                let window = rect(place.0, place.1, size.0, size.1);
                assert!(
                    window.left >= screen.left
                        && window.top >= screen.top
                        && window.right() <= screen.right()
                        && window.bottom() <= screen.bottom(),
                    "{window:?} next to {anchor:?}"
                );
            }
        }
        // Not even one that is larger than the screen, as far as that is possible.
        let places = beside(rect(-500., 0., 90., 90.), &[(900., 600.)], screen, 8.);
        assert_eq!(places, [(-800., -200.)]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_offers_nothing_of_this() {
        use std::assert_matches;

        let handle = RawWindowHandle::Xlib(raw_window_handle::XlibWindowHandle::new(1));
        // SAFETY: the Linux path never uses the handle.
        let (place, moved, behind) = unsafe {
            (
                placement(handle),
                move_window(handle, (0., 0.), false),
                window_behind(handle, (0., 0.), &[handle]),
            )
        };
        assert_matches!(place, Err(PlatformError::Unsupported { .. }));
        assert_matches!(moved, Err(PlatformError::Unsupported { .. }));
        assert_matches!(behind, Err(PlatformError::Unsupported { .. }));
        assert_matches!(pointer(), Err(PlatformError::Unsupported { .. }));
        let area = rect(0., 0., 10., 10.);
        assert_matches!(is_on_screen(area), Err(PlatformError::Unsupported { .. }));
    }

    #[test]
    fn rectangles_that_only_touch_have_nothing_in_common() {
        let window = rect(100., 100., 200., 50.);
        for (other, expected) in [
            (window, true),
            (rect(150., 110., 10., 10.), true),
            (rect(0., 0., 101., 101.), true),
            (rect(0., 0., 100., 200.), false),
            (rect(300., 100., 10., 10.), false),
            (rect(100., 150., 10., 10.), false),
        ] {
            assert_eq!(window.intersects(&other), expected, "{other:?}");
            assert_eq!(other.intersects(&window), expected, "{other:?}");
        }
    }

    /// A window of a system class that belongs to this thread, and is hidden at first.
    #[cfg(target_os = "windows")]
    struct TestWindow(windows_sys::Win32::Foundation::HWND);

    #[cfg(target_os = "windows")]
    impl TestWindow {
        fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
            use std::ptr;

            use windows_sys::Win32::UI::HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, WS_EX_TOOLWINDOW, WS_POPUP,
            };

            // Like the app. Otherwise Windows converts some coordinates and not others.
            // SAFETY: only changes what this thread is told, which ends with the test.
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            let class = crate::win32::to_wide("STATIC");
            // SAFETY: plain call; the string outlives it. Dropping `self` destroys the window.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    class.as_ptr(),
                    ptr::null(),
                    WS_POPUP,
                    left,
                    top,
                    width,
                    height,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                )
            };
            assert!(!hwnd.is_null(), "a window");
            Self(hwnd)
        }

        fn show(&self, is_shown: bool) {
            use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNA, ShowWindow};

            // SAFETY: plain call on a live window; what it was before does not matter.
            unsafe { ShowWindow(self.0, if is_shown { SW_SHOWNA } else { SW_HIDE }) };
        }

        fn handle(&self) -> RawWindowHandle {
            let hwnd = std::num::NonZeroIsize::new(self.0 as isize).expect("a window");
            RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(hwnd))
        }
    }

    #[cfg(target_os = "windows")]
    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: created by `new` on this thread, and not used any more.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.0) };
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn what_a_window_hides_is_the_next_one_that_is_shown() {
        use windows_sys::Win32::Foundation::POINT;

        // Far off every screen, so that nobody sees them. The last one is in front.
        const LEFT: i32 = -30_000;
        let [back, middle, front] = [(0, 300), (0, 100), (50, 300)].map(|(left, width)| {
            let window = TestWindow::new(LEFT + left, 40, width, 200);
            window.show(true);
            window
        });
        let behind_front = |x: i32, y: i32| win32::next_behind(front.0, POINT { x: LEFT + x, y });
        assert_eq!(behind_front(60, 50), middle.0);
        assert_eq!(
            behind_front(150, 50),
            back.0,
            "beside the one in the middle"
        );
        assert!(behind_front(60, 5000).is_null());
        middle.show(false);
        assert_eq!(behind_front(60, 50), back.0);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_window_is_where_it_was_moved_to() {
        let window = TestWindow::new(10, 20, 300, 200);
        let handle = window.handle();
        // SAFETY: the window lives until the end of the test.
        let (before, moved, after) = unsafe {
            (
                placement(handle),
                move_window(handle, (70., 80.), false),
                placement(handle),
            )
        };
        let (before, after) = (before.expect("place"), after.expect("place"));
        moved.expect("moved");
        assert_eq!(before.window, rect(10., 20., 300., 200.));
        assert_eq!(after.window, rect(70., 80., 300., 200.));
        assert!(after.screen.width > 0. && after.screen.height > 0.);
        assert!(is_on_screen(after.screen).expect("known"));
        let nowhere = rect(-30_000., 80., 300., 200.);
        assert!(!is_on_screen(nowhere).expect("known"));
    }
}
