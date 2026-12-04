//! Custom widgets and canvas programs for the editor view (tab wheel, split grips, detached keys).

use iced::widget::{column, container, pane_grid};
use iced::{Element, Length, Theme};

#[cfg(test)]
use super::shortened;
use super::{Command, Message, Mode, Pane, shortcut};

/// The plain wheel over the tab bar scrolls it sideways. The bar itself
/// only moves for a sideways gesture, or for the wheel while Shift is held.
pub(super) mod tab_wheel {
    use iced::advanced::widget::{Operation, Tree, Widget};
    use iced::advanced::{Clipboard, Layout, Shell, layout, mouse, overlay, renderer};
    use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

    use super::Message;

    pub struct TabWheel<'a> {
        content: Element<'a, Message>,
    }

    impl<'a> TabWheel<'a> {
        pub fn new(content: impl Into<Element<'a, Message>>) -> Self {
            Self {
                content: content.into(),
            }
        }
    }

    impl Widget<Message, Theme, Renderer> for TabWheel<'_> {
        fn children(&self) -> Vec<Tree> {
            vec![Tree::new(&self.content)]
        }

        fn diff(&self, tree: &mut Tree) {
            tree.diff_children(std::slice::from_ref(&self.content));
        }

        fn size(&self) -> Size<Length> {
            self.content.as_widget().size()
        }

        fn layout(
            &mut self,
            tree: &mut Tree,
            renderer: &Renderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, limits)
        }

        fn operate(
            &mut self,
            tree: &mut Tree,
            layout: Layout<'_>,
            renderer: &Renderer,
            operation: &mut dyn Operation,
        ) {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        }

        fn update(
            &mut self,
            tree: &mut Tree,
            event: &Event,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            renderer: &Renderer,
            clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, Message>,
            viewport: &Rectangle,
        ) {
            // Taken before the bar sees the event. A horizontal bar treats a
            // vertical wheel as its own and then keeps it, so the notch would
            // never move the tabs. A notch downward brings the right-hand
            // tabs in. A sideways gesture is left to the bar.
            let along = match event {
                Event::Mouse(mouse::Event::WheelScrolled { delta })
                    if cursor.position_over(layout.bounds()).is_some() =>
                {
                    match *delta {
                        mouse::ScrollDelta::Lines { x, y } if x == 0.0 && y != 0.0 => {
                            Some(-y * 60.0)
                        }
                        mouse::ScrollDelta::Pixels { x, y } if x == 0.0 && y != 0.0 => Some(-y),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(x) = along {
                shell.publish(Message::ScrollTabs(x));
                shell.capture_event();
                return;
            }
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }

        fn mouse_interaction(
            &self,
            tree: &Tree,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
            renderer: &Renderer,
        ) -> mouse::Interaction {
            self.content.as_widget().mouse_interaction(
                &tree.children[0],
                layout,
                cursor,
                viewport,
                renderer,
            )
        }

        fn draw(
            &self,
            tree: &Tree,
            renderer: &mut Renderer,
            theme: &Theme,
            style: &renderer::Style,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            )
        }

        fn overlay<'b>(
            &'b mut self,
            tree: &'b mut Tree,
            layout: Layout<'b>,
            renderer: &Renderer,
            viewport: &Rectangle,
            translation: Vector,
        ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
            self.content.as_widget_mut().overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            )
        }
    }

    impl<'a> From<TabWheel<'a>> for Element<'a, Message> {
        fn from(wheel: TabWheel<'a>) -> Self {
            Element::new(wheel)
        }
    }
}

/// One half of A|B: its title bar above its body. The halves share the
/// pane's height when `stacked`, its width otherwise.
pub(super) fn side<'a>(
    bar: Element<'a, Message>,
    body: Element<'a, Message>,
    stacked: bool,
) -> Element<'a, Message> {
    let half = column![container(bar).padding([3, 8]).width(Length::Fill), body];
    if stacked {
        half.height(Length::FillPortion(1)).into()
    } else {
        half.width(Length::FillPortion(1)).into()
    }
}

/// Keys of the diagram, where it has the keyboard: Ctrl+F finds a label
/// in it, as in the text it finds words.
pub(super) fn diagram_key(
    key: &iced::keyboard::Key,
    mods: iced::keyboard::Modifiers,
) -> Option<Command> {
    let ctrl = mods.control() && !mods.alt() && !mods.shift();
    match key.as_ref() {
        iced::keyboard::Key::Character(c) if ctrl && c.eq_ignore_ascii_case("f") => {
            Some(Command::FindInDiagram)
        }
        _ => None,
    }
}

/// Keys in the diagram's own window: those of the preview window, and the
/// editor window's shortcuts. While a list or a question is open, its keys
/// win, so Escape closes the list instead of bringing the diagram back.
pub(super) fn detached_key(
    key: &iced::keyboard::Key,
    mods: iced::keyboard::Modifiers,
    mode: Mode,
) -> Option<Command> {
    if mode != Mode::Editing {
        return shortcut(key, mods, mode);
    }
    if let Some(command) = diagram_key(key, mods) {
        return Some(command);
    }
    use iced::keyboard::{Key, key::Named};
    let plain = !mods.control() && !mods.alt() && !mods.logo();
    match key.as_ref() {
        Key::Character("+" | "=") if plain => Some(Command::ZoomIn),
        Key::Character("-") if plain => Some(Command::ZoomOut),
        Key::Character("0") if plain => Some(Command::ActualSize),
        Key::Character("f") if plain => Some(Command::Fit),
        Key::Named(Named::Escape) => Some(Command::Detach),
        _ => shortcut(key, mods, Mode::Editing),
    }
}

/// Centered grip pills drawn in the 4 px divider gaps between panes without
/// capturing mouse input, so resizing and clicking pass straight through to
/// the `PaneGrid` underneath.
pub(super) struct SplitGrips<'a> {
    pub(super) panes: &'a pane_grid::State<Pane>,
    pub(super) color: iced::Color,
}

impl iced::widget::canvas::Program<Message> for SplitGrips<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path};
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        let regions: Vec<iced::Rectangle> = self
            .panes
            .layout()
            .pane_regions(4.0, 0.0, size)
            .into_values()
            .collect();
        for (i, a) in regions.iter().enumerate() {
            for b in &regions[i + 1..] {
                // Vertical divider between left/right panes separated by the 4 px gap.
                let gap_ab = b.x - (a.x + a.width);
                let gap_ba = a.x - (b.x + b.width);
                if (gap_ab - 4.0).abs() < 1.5 || (gap_ba - 4.0).abs() < 1.5 {
                    let mid_x = if (gap_ab - 4.0).abs() < 1.5 {
                        a.x + a.width + 2.0
                    } else {
                        b.x + b.width + 2.0
                    };
                    let top = a.y.max(b.y);
                    let bot = (a.y + a.height).min(b.y + b.height);
                    if bot - top > 32.0 {
                        let mid_y = (top + bot) * 0.5;
                        frame.fill(
                            &Path::rounded_rectangle(
                                iced::Point::new(mid_x - 1.0, mid_y - 11.0),
                                iced::Size::new(2.0, 22.0),
                                1.0.into(),
                            ),
                            self.color,
                        );
                    }
                }
                // Horizontal divider between top/bottom panes separated by the 4 px gap.
                let vgap_ab = b.y - (a.y + a.height);
                let vgap_ba = a.y - (b.y + b.height);
                if (vgap_ab - 4.0).abs() < 1.5 || (vgap_ba - 4.0).abs() < 1.5 {
                    let mid_y = if (vgap_ab - 4.0).abs() < 1.5 {
                        a.y + a.height + 2.0
                    } else {
                        b.y + b.height + 2.0
                    };
                    let left = a.x.max(b.x);
                    let right = (a.x + a.width).min(b.x + b.width);
                    if right - left > 32.0 {
                        let mid_x = (left + right) * 0.5;
                        frame.fill(
                            &Path::rounded_rectangle(
                                iced::Point::new(mid_x - 11.0, mid_y - 1.0),
                                iced::Size::new(22.0, 2.0),
                                1.0.into(),
                            ),
                            self.color,
                        );
                    }
                }
            }
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use iced::keyboard::{Key, Modifiers, key::Named};

    use super::*;

    #[test]
    fn a_name_too_long_ends_in_an_ellipsis() {
        // 63 units hold ten characters of 6.3.
        assert_eq!(shortened("OMASPEC", 63.0, 10.5), "OMASPEC");
        assert_eq!(shortened("TEN LETTER", 63.0, 10.5), "TEN LETTER");
        assert_eq!(shortened("SPECIFICATIONS", 63.0, 10.5), "SPECIFICA…");
        // No blank before the ellipsis, and nothing where nothing fits.
        assert_eq!(shortened("MY PROJECT FOLDER", 63.0, 10.5), "MY PROJEC…");
        assert_eq!(shortened("A VERY LONG NAME", 25.2, 10.5), "A V…");
        assert_eq!(shortened("NAME", 0.0, 10.5), "…");
    }

    #[test]
    fn the_diagram_window_has_the_preview_keys() {
        let c = |s: &str| Key::Character(s.into());
        let editing = Mode::Editing;
        assert_eq!(
            detached_key(&c("+"), Modifiers::empty(), editing),
            Some(Command::ZoomIn)
        );
        assert_eq!(
            detached_key(&c("f"), Modifiers::empty(), editing),
            Some(Command::Fit)
        );
        assert_eq!(
            detached_key(&Key::Named(Named::Escape), Modifiers::empty(), editing),
            Some(Command::Detach)
        );
        assert_eq!(
            detached_key(&c("s"), Modifiers::CTRL, editing),
            Some(Command::Save)
        );
        assert_eq!(detached_key(&c("x"), Modifiers::empty(), editing), None);
        // Ctrl+F finds a label in the diagram, there and where the diagram
        // has the keyboard in the editor's window.
        assert_eq!(
            detached_key(&c("f"), Modifiers::CTRL, editing),
            Some(Command::FindInDiagram)
        );
        assert_eq!(
            diagram_key(&c("F"), Modifiers::CTRL),
            Some(Command::FindInDiagram)
        );
        assert_eq!(
            diagram_key(&c("f"), Modifiers::CTRL | Modifiers::SHIFT),
            None
        );

        // The command list is open: typing and its keys stay with it.
        let picker = Mode::Picker;
        assert_eq!(
            detached_key(&Key::Named(Named::Escape), Modifiers::empty(), picker),
            Some(Command::Cancel)
        );
        assert_eq!(
            detached_key(&Key::Named(Named::ArrowDown), Modifiers::empty(), picker),
            Some(Command::Down)
        );
        assert_eq!(detached_key(&c("f"), Modifiers::empty(), picker), None);
        assert_eq!(detached_key(&c("+"), Modifiers::empty(), picker), None);
    }
}
