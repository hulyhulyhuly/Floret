//! Controls that are one stop for Tab, such as the buttons of a toolbar: it leads to the
//! one that had the focus last, and the arrow keys go on from there.

use gpui_kit::{App, FocusHandle, KeyDownEvent, Window};

#[derive(Default)]
pub(crate) struct RovingFocus {
    handles: Vec<FocusHandle>,
    /// The one that Tab leads to.
    stop: usize,
}

impl RovingFocus {
    /// A handle for each of `count` controls, in the order that the arrow keys go through
    /// them. A [`Button`] has to be told by itself whether its handle is a tab stop.
    ///
    /// [`Button`]: gpui_kit::component::button::Button
    pub fn handles(&mut self, count: usize, cx: &App) -> Vec<FocusHandle> {
        self.handles.resize_with(count, || cx.focus_handle());
        self.stop = self.stop.min(count.saturating_sub(1));
        let handles = self.handles.iter().cloned().enumerate();
        handles
            .map(|(index, handle)| handle.tab_stop(index == self.stop))
            .collect()
    }

    /// Goes where the key leads, if it is one that does. Returns the index of the control
    /// that has the focus then.
    pub fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        if event.keystroke.modifiers.modified() {
            return None;
        }
        let from = self
            .handles
            .iter()
            .position(|handle| handle.is_focused(window))?;
        let to = control_after(&event.keystroke.key, from, self.handles.len())?;
        self.stop = to;
        window.focus(&self.handles[to], cx);
        Some(to)
    }
}

/// Which of `count` controls a key leads to from the one at `from`.
fn control_after(key: &str, from: usize, count: usize) -> Option<usize> {
    let last = count - 1;
    Some(match key {
        "left" | "up" => from.checked_sub(1).unwrap_or(last),
        "right" | "down" if from == last => 0,
        "right" | "down" => from + 1,
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_keys_go_around() {
        assert_eq!(control_after("right", 0, 3), Some(1));
        assert_eq!(control_after("down", 2, 3), Some(0));
        assert_eq!(control_after("left", 0, 3), Some(2));
        assert_eq!(control_after("up", 2, 3), Some(1));
        assert_eq!(control_after("home", 2, 3), Some(0));
        assert_eq!(control_after("end", 0, 3), Some(2));
        assert_eq!(control_after("right", 0, 1), Some(0));
        assert_eq!(control_after("enter", 0, 3), None);
    }
}
