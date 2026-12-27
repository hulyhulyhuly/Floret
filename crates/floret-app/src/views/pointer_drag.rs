//! Following something that is dragged out of its window.
//!
//! GPUI's own drag and drop ends at the edge of the window. What it does tell is what the
//! pointer does outside of a window, as long as the button that was pressed in it is held.

use gpui_kit::{
    Context, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, Styled as _, Subscription,
    Window, canvas,
};

/// How far the pointer moves with the button held until that is a drag. Anything less is
/// a click.
pub(crate) const DRAG_DISTANCE: f64 = 4.;

/// Tells `V` whenever the pointer moves and the button that drags is released, wherever
/// that is. To be drawn with it.
pub(crate) fn pointer_listeners<V: 'static>(
    on_move: fn(&mut V, &MouseMoveEvent, &mut Window, &mut Context<V>),
    on_release: fn(&mut V, &MouseUpEvent, &mut Window, &mut Context<V>),
    cx: &Context<V>,
) -> impl IntoElement + use<V> {
    let this = cx.weak_entity();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            window.on_mouse_event({
                let this = this.clone();
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        this.update(cx, |this, cx| on_move(this, event, window, cx))
                            .ok();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left {
                    this.update(cx, |this, cx| on_release(this, event, window, cx))
                        .ok();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Lets Escape `cancel` a drag, for as long as the subscription is kept. Nothing else
/// hears of the key.
pub(crate) fn on_escape<V: 'static>(
    cancel: fn(&mut V, &mut Context<V>),
    cx: &mut Context<V>,
) -> Subscription {
    let this = cx.weak_entity();
    cx.intercept_keystrokes(move |event, _, cx| {
        if event.keystroke.key == "escape" {
            this.update(cx, cancel).ok();
            cx.stop_propagation();
        }
    })
}
