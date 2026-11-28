//! A container for capturing mouse events.
use crate::core::layout;
use crate::core::mouse;
use crate::core::overlay;
use crate::core::renderer;
use crate::core::touch;
use crate::core::widget::{Meta, Operation, Tree, tree};
use crate::core::{Event, Layout, Length, Point, Rectangle, Shell, Size, Vector, Widget};
use crate::scroll_latch;

/// Emit messages on mouse events.
pub struct MouseArea<'a, Message, W = crate::Element<'a, Message>> {
    content: W,
    on_press: Option<Message>,
    on_release: Option<Message>,
    on_double_click: Option<Message>,
    on_right_press: Option<Message>,
    on_right_release: Option<Message>,
    on_middle_press: Option<Message>,
    on_middle_release: Option<Message>,
    on_scroll: Option<Box<dyn Fn(mouse::ScrollDelta) -> Message + 'a>>,
    capture_scroll: bool,
    on_enter: Option<Message>,
    on_move: Option<Box<dyn Fn(Point) -> Message + 'a>>,
    on_exit: Option<Message>,
    interaction: Option<mouse::Interaction>,
}

impl<'a, Message, W> MouseArea<'a, Message, W> {
    /// The message to emit on a left button press.
    #[must_use]
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// The message to emit on a left button release.
    ///
    /// Only a release that completes a press this area received counts,
    /// so a press that reshuffles the layout cannot turn its own release
    /// into a click on whatever slid under the cursor.
    #[must_use]
    pub fn on_release(mut self, message: Message) -> Self {
        self.on_release = Some(message);
        self
    }

    /// The message to emit on a double click.
    ///
    /// If you use this with [`on_press`]/[`on_release`], those
    /// event will be emit as normal.
    ///
    /// The events stream will be: on_press -> on_release -> on_press
    /// -> on_double_click -> on_release -> on_press ...
    ///
    /// [`on_press`]: Self::on_press
    /// [`on_release`]: Self::on_release
    #[must_use]
    pub fn on_double_click(mut self, message: Message) -> Self {
        self.on_double_click = Some(message);
        self
    }

    /// The message to emit on a right button press.
    #[must_use]
    pub fn on_right_press(mut self, message: Message) -> Self {
        self.on_right_press = Some(message);
        self
    }

    /// The message to emit on a right button release, subject to the same
    /// matching press requirement as [`on_release`].
    ///
    /// [`on_release`]: Self::on_release
    #[must_use]
    pub fn on_right_release(mut self, message: Message) -> Self {
        self.on_right_release = Some(message);
        self
    }

    /// The message to emit on a middle button press.
    #[must_use]
    pub fn on_middle_press(mut self, message: Message) -> Self {
        self.on_middle_press = Some(message);
        self
    }

    /// The message to emit on a middle button release, subject to the same
    /// matching press requirement as [`on_release`].
    ///
    /// [`on_release`]: Self::on_release
    #[must_use]
    pub fn on_middle_release(mut self, message: Message) -> Self {
        self.on_middle_release = Some(message);
        self
    }

    /// The message to emit when scroll wheel is used
    #[must_use]
    pub fn on_scroll(mut self, on_scroll: impl Fn(mouse::ScrollDelta) -> Message + 'a) -> Self {
        self.on_scroll = Some(Box::new(on_scroll));
        self
    }

    /// Swallows unowned scroll events without latching the gesture, so an
    /// overlay backdrop cannot starve a scrollable that declined one event.
    #[must_use]
    pub fn capture_scroll(mut self) -> Self {
        self.capture_scroll = true;
        self
    }

    /// The message to emit when the mouse enters the area.
    #[must_use]
    pub fn on_enter(mut self, message: Message) -> Self {
        self.on_enter = Some(message);
        self
    }

    /// The message to emit when the mouse moves in the area.
    #[must_use]
    pub fn on_move(mut self, on_move: impl Fn(Point) -> Message + 'a) -> Self {
        self.on_move = Some(Box::new(on_move));
        self
    }

    /// The message to emit when the mouse exits the area.
    #[must_use]
    pub fn on_exit(mut self, message: Message) -> Self {
        self.on_exit = Some(message);
        self
    }

    /// The [`mouse::Interaction`] to use when hovering the area.
    #[must_use]
    pub fn interaction(mut self, interaction: mouse::Interaction) -> Self {
        self.interaction = Some(interaction);
        self
    }
}

/// Local state of the [`MouseArea`].
#[derive(Default)]
struct State {
    is_hovered: bool,
    bounds: Rectangle,
    cursor_position: Option<Point>,
    previous_click: Option<mouse::Click>,
    pressed: Pressed,
    latch: scroll_latch::Id,
}

/// The buttons whose press this area received, so that a release can be
/// told apart from the tail of a press some other widget owns.
#[derive(Default)]
struct Pressed {
    left: bool,
    right: bool,
    middle: bool,
}

impl<'a, Message, W> MouseArea<'a, Message, W> {
    /// Creates a [`MouseArea`] with the given content.
    pub fn new(content: W) -> Self {
        MouseArea {
            content,
            on_press: None,
            on_release: None,
            on_double_click: None,
            on_right_press: None,
            on_right_release: None,
            on_middle_press: None,
            on_middle_release: None,
            on_scroll: None,
            capture_scroll: false,
            on_enter: None,
            on_move: None,
            on_exit: None,
            interaction: None,
        }
    }
}

impl<Message, W> Meta for MouseArea<'_, Message, W> {}

impl<Message, W, Theme, Renderer> Widget<Message, Theme, Renderer> for MouseArea<'_, Message, W>
where
    Message: Clone,
    W: Widget<Message, Theme, Renderer>,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) {
        self.content.layout(&mut tree.children[0], renderer, limits);

        tree.size = tree.children[0].size;
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout,
        viewport: &Rectangle,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .operate(&mut tree.children[0], layout, viewport, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );

        if shell.is_event_captured() {
            return;
        }

        update(self, tree, event, layout, cursor, shell);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let content_interaction =
            self.content
                .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer);

        match (self.interaction, content_interaction) {
            (Some(interaction), mouse::Interaction::None) if cursor.is_over(layout.bounds()) => {
                interaction
            }
            _ => content_interaction,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        renderer_style: &renderer::Style,
        layout: Layout,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.draw(
            &tree.children[0],
            renderer,
            theme,
            renderer_style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
        window: Size,
    ) -> Vec<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
    }
}

/// The button an [`Event`] ends the press of, if any. Touch shares the
/// left button's bookkeeping, as its press does.
fn released_button(event: &Event) -> Option<mouse::Button> {
    match event {
        Event::Mouse(mouse::Event::ButtonReleased(button)) => Some(*button),
        Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }) => {
            Some(mouse::Button::Left)
        }
        _ => None,
    }
}

/// Processes the given [`Event`] and updates the [`State`] of an [`MouseArea`]
/// accordingly.
fn update<Message: Clone, W>(
    widget: &mut MouseArea<'_, Message, W>,
    tree: &mut Tree,
    event: &Event,
    layout: Layout,
    cursor: mouse::Cursor,
    shell: &mut Shell<'_, Message>,
) {
    let state: &mut State = tree.state.downcast_mut();

    let cursor_position = cursor.position();
    let bounds = layout.bounds();

    if state.cursor_position != cursor_position || state.bounds != bounds {
        let was_hovered = state.is_hovered;

        state.is_hovered = cursor.is_over(layout.bounds());
        state.cursor_position = cursor_position;
        state.bounds = bounds;

        match (
            widget.on_enter.as_ref(),
            widget.on_move.as_ref(),
            widget.on_exit.as_ref(),
        ) {
            (Some(on_enter), _, _) if state.is_hovered && !was_hovered => {
                shell.publish(on_enter.clone());
            }
            (_, Some(on_move), _) if state.is_hovered => {
                if let Some(position) = cursor.position_in(layout.bounds()) {
                    shell.publish(on_move(position));
                }
            }
            (_, _, Some(on_exit)) if !state.is_hovered && was_hovered => {
                shell.publish(on_exit.clone());
            }
            _ => {}
        }
    }

    // Releases are handled wherever the cursor is, so that a press ending
    // outside the area is forgotten instead of lingering and making some
    // later, unrelated release look like the end of a click.
    if let Some(button) = released_button(event) {
        let (was_pressed, on_release) = match button {
            mouse::Button::Left => (
                std::mem::take(&mut state.pressed.left),
                widget.on_release.as_ref(),
            ),
            mouse::Button::Right => (
                std::mem::take(&mut state.pressed.right),
                widget.on_right_release.as_ref(),
            ),
            mouse::Button::Middle => (
                std::mem::take(&mut state.pressed.middle),
                widget.on_middle_release.as_ref(),
            ),
            _ => return,
        };

        // A lost finger cancels the touch rather than completing it.
        let completed = !matches!(event, Event::Touch(touch::Event::FingerLost { .. }));

        if was_pressed
            && completed
            && cursor.is_over(layout.bounds())
            && let Some(message) = on_release
        {
            shell.publish(message.clone());
        }

        return;
    }

    // Scroll ownership outranks hovering, so this precedes the cursor check.
    if let Event::Mouse(mouse::Event::WheelScrolled { delta }) = event {
        if let Some(on_scroll) = widget.on_scroll.as_ref() {
            if scroll_latch::may_act(state.latch, cursor.is_over(bounds)) {
                scroll_latch::claim(state.latch);
                shell.publish(on_scroll(*delta));
                shell.capture_event();
            }

            return;
        }

        // A backdrop only walls off unowned events; the latch stays free so
        // the scrollable that declined this event keeps the gesture's rest.
        if widget.capture_scroll {
            // The state's never-claimed latch makes may_act read as
            // "no live owner and hovered".
            if scroll_latch::may_act(state.latch, cursor.is_over(bounds)) {
                shell.capture_event();
            }

            return;
        }
    }

    if !cursor.is_over(layout.bounds()) {
        return;
    }

    match event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        | Event::Touch(touch::Event::FingerPressed { .. }) => {
            state.pressed.left = true;

            if let Some(message) = widget.on_press.as_ref() {
                shell.publish(message.clone());
                shell.capture_event();
            }

            if let Some(position) = cursor_position
                && let Some(message) = widget.on_double_click.as_ref()
            {
                let new_click =
                    mouse::Click::new(position, mouse::Button::Left, state.previous_click);

                if new_click.kind() == mouse::click::Kind::Double {
                    shell.publish(message.clone());
                }

                state.previous_click = Some(new_click);

                // Even if this is not a double click, but the press is nevertheless
                // processed by us and should not be popup to parent widgets.
                shell.capture_event();
            }
        }
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
            state.pressed.right = true;

            if let Some(message) = widget.on_right_press.as_ref() {
                shell.publish(message.clone());
                shell.capture_event();
            }
        }
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Middle)) => {
            state.pressed.middle = true;

            if let Some(message) = widget.on_middle_press.as_ref() {
                shell.publish(message.clone());
                shell.capture_event();
            }
        }
        _ => {}
    }
}
