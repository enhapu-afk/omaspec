//! Scrollbars and a corner overview (minimap) over a zoomed or panned
//! diagram. Hidden whenever the whole diagram already fits in the pane or a
//! film is being recorded.

use iced::mouse;
use iced::widget::canvas::{self, Action, Frame, Geometry, Path, Stroke};
use iced::widget::image;
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, Vector};
use omaspec_theme::Palette;

use super::raster::Raster;
use super::{Message, View};
use crate::ui;

const BAR_THICK: f32 = 6.0;
const BAR_MARGIN: f32 = 4.0;
const MIN_THUMB: f32 = 24.0;
const MAP_MAX: f32 = 156.0;
const MAP_PAD: f32 = 4.0;
const MAP_INSET: f32 = 14.0;

#[derive(Debug, Default)]
pub(super) struct DragState {
    dragging: Option<DragKind>,
}

#[derive(Debug, Clone, Copy)]
enum DragKind {
    Horizontal { last_x: f32 },
    Vertical { last_y: f32 },
    Minimap,
}

pub(super) struct ScrollLayer<'a> {
    pub diagram: Size,
    pub overview: &'a Raster,
    pub view: View,
    pub palette: Palette,
}

impl ScrollLayer<'_> {
    pub fn needed(diagram: Size, view: View, viewport: Size) -> bool {
        if diagram.width <= 1.0
            || diagram.height <= 1.0
            || viewport.width < 48.0
            || viewport.height < 48.0
        {
            return false;
        }
        let vis = view.visible(viewport);
        vis.x > 1.0
            || vis.y > 1.0
            || vis.x + vis.width < diagram.width - 1.0
            || vis.y + vis.height < diagram.height - 1.0
    }

    /// Returns `(card_rect, image_rect, scale)` for the corner minimap, where
    /// `image_rect` holds the rasterized overview inside `card_rect`.
    fn minimap_rect(&self, bounds: Size) -> Option<(Rectangle, Rectangle, f32)> {
        if bounds.width < 320.0 || bounds.height < 240.0 {
            return None;
        }
        let zoomed = self.diagram.width * self.view.zoom > bounds.width * 1.2
            || self.diagram.height * self.view.zoom > bounds.height * 1.2;
        if !zoomed {
            return None;
        }
        let inner_max = MAP_MAX - MAP_PAD * 2.0;
        let scale =
            (inner_max / self.diagram.width.max(1.0)).min(inner_max / self.diagram.height.max(1.0));
        let img_w = (self.diagram.width * scale).max(1.0);
        let img_h = (self.diagram.height * scale).max(1.0);
        let card_w = (img_w + MAP_PAD * 2.0).max(28.0);
        let card_h = (img_h + MAP_PAD * 2.0).max(24.0);
        let x = bounds.width - MAP_INSET - card_w;
        let y = bounds.height - MAP_INSET - card_h;
        let card = Rectangle::new(Point::new(x, y), Size::new(card_w, card_h));
        let img = Rectangle::new(
            Point::new(x + (card_w - img_w) * 0.5, y + (card_h - img_h) * 0.5),
            Size::new(img_w, img_h),
        );
        Some((card, img, scale))
    }

    fn hbar_thumb(&self, bounds: Size, reserve_right: f32) -> Option<(Rectangle, Rectangle, f32)> {
        let vis = self.view.visible(bounds);
        if vis.width >= self.diagram.width - 1.0 {
            return None;
        }
        let low = vis.x.min(0.0);
        let high = (vis.x + vis.width).max(self.diagram.width);
        let total = (high - low).max(1.0);
        let track_w = (bounds.width - BAR_MARGIN * 2.0 - reserve_right).max(MIN_THUMB);
        let thumb_w = ((vis.width / total) * track_w).clamp(MIN_THUMB, track_w);
        let ratio = ((vis.x - low) / (total - vis.width).max(1.0)).clamp(0.0, 1.0);
        let track_x = BAR_MARGIN;
        let track_y = bounds.height - BAR_MARGIN - BAR_THICK;
        let thumb_x = track_x + ratio * (track_w - thumb_w);
        Some((
            Rectangle::new(Point::new(track_x, track_y), Size::new(track_w, BAR_THICK)),
            Rectangle::new(Point::new(thumb_x, track_y), Size::new(thumb_w, BAR_THICK)),
            total / track_w.max(1.0),
        ))
    }

    fn vbar_thumb(&self, bounds: Size, reserve_bottom: f32) -> Option<(Rectangle, Rectangle, f32)> {
        let vis = self.view.visible(bounds);
        if vis.height >= self.diagram.height - 1.0 {
            return None;
        }
        let low = vis.y.min(0.0);
        let high = (vis.y + vis.height).max(self.diagram.height);
        let total = (high - low).max(1.0);
        let track_h = (bounds.height - BAR_MARGIN * 2.0 - reserve_bottom).max(MIN_THUMB);
        let thumb_h = ((vis.height / total) * track_h).clamp(MIN_THUMB, track_h);
        let ratio = ((vis.y - low) / (total - vis.height).max(1.0)).clamp(0.0, 1.0);
        let track_x = bounds.width - BAR_MARGIN - BAR_THICK;
        let track_y = BAR_MARGIN;
        let thumb_y = track_y + ratio * (track_h - thumb_h);
        Some((
            Rectangle::new(Point::new(track_x, track_y), Size::new(BAR_THICK, track_h)),
            Rectangle::new(Point::new(track_x, thumb_y), Size::new(BAR_THICK, thumb_h)),
            total / track_h.max(1.0),
        ))
    }

    fn pan_to_minimap(&self, rect: Rectangle, scale: f32, at: Point) -> Message {
        let dx = ((at.x - rect.x) / scale.max(1e-4)).clamp(0.0, self.diagram.width);
        let dy = ((at.y - rect.y) / scale.max(1e-4)).clamp(0.0, self.diagram.height);
        let target = Point::new(dx, dy);
        let delta = (self.view.center - target) * self.view.zoom;
        Message::Pan(delta)
    }
}

impl canvas::Program<Message> for ScrollLayer<'_> {
    type State = DragState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let size = bounds.size();
        let mini = self.minimap_rect(size);
        let reserve_r = mini.map_or(BAR_THICK + BAR_MARGIN, |(r, _, _)| size.width - r.x + 6.0);
        let reserve_b = mini.map_or(BAR_THICK + BAR_MARGIN, |(r, _, _)| size.height - r.y + 6.0);
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let pos = cursor.position_in(bounds)?;
                if let Some((card, img, scale)) = mini
                    && card.contains(pos)
                {
                    state.dragging = Some(DragKind::Minimap);
                    return Some(
                        Action::publish(self.pan_to_minimap(img, scale, pos)).and_capture(),
                    );
                }
                if let Some((track, thumb, units_per_px)) = self.vbar_thumb(size, reserve_b)
                    && track.contains(pos)
                {
                    if thumb.contains(pos) {
                        state.dragging = Some(DragKind::Vertical { last_y: pos.y });
                        return Some(Action::capture());
                    }
                    let dy_diag = (pos.y - thumb.center_y()) * units_per_px;
                    return Some(
                        Action::publish(Message::Pan(Vector::new(0.0, -dy_diag * self.view.zoom)))
                            .and_capture(),
                    );
                }
                if let Some((track, thumb, units_per_px)) = self.hbar_thumb(size, reserve_r)
                    && track.contains(pos)
                {
                    if thumb.contains(pos) {
                        state.dragging = Some(DragKind::Horizontal { last_x: pos.x });
                        return Some(Action::capture());
                    }
                    let dx_diag = (pos.x - thumb.center_x()) * units_per_px;
                    return Some(
                        Action::publish(Message::Pan(Vector::new(-dx_diag * self.view.zoom, 0.0)))
                            .and_capture(),
                    );
                }
                None
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let kind = state.dragging?;
                let pos = cursor
                    .position()
                    .map(|p| Point::new(p.x - bounds.x, p.y - bounds.y))?;
                match kind {
                    DragKind::Minimap => {
                        let (_, img, scale) = mini?;
                        Some(Action::publish(self.pan_to_minimap(img, scale, pos)).and_capture())
                    }
                    DragKind::Vertical { last_y } => {
                        let (_, _, units_per_px) = self.vbar_thumb(size, reserve_b)?;
                        let dy = pos.y - last_y;
                        state.dragging = Some(DragKind::Vertical { last_y: pos.y });
                        Some(
                            Action::publish(Message::Pan(Vector::new(
                                0.0,
                                -dy * units_per_px * self.view.zoom,
                            )))
                            .and_capture(),
                        )
                    }
                    DragKind::Horizontal { last_x } => {
                        let (_, _, units_per_px) = self.hbar_thumb(size, reserve_r)?;
                        let dx = pos.x - last_x;
                        state.dragging = Some(DragKind::Horizontal { last_x: pos.x });
                        Some(
                            Action::publish(Message::Pan(Vector::new(
                                -dx * units_per_px * self.view.zoom,
                                0.0,
                            )))
                            .and_capture(),
                        )
                    }
                }
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.dragging.take().is_some() {
                    Some(Action::capture())
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        let p = &self.palette;
        let pos = cursor.position_in(bounds);
        let mini = self.minimap_rect(size);
        let reserve_r = mini.map_or(BAR_THICK + BAR_MARGIN, |(r, _, _)| size.width - r.x + 6.0);
        let reserve_b = mini.map_or(BAR_THICK + BAR_MARGIN, |(r, _, _)| size.height - r.y + 6.0);

        if let Some((_, thumb, _)) = self.vbar_thumb(size, reserve_b) {
            let hot = matches!(state.dragging, Some(DragKind::Vertical { .. }))
                || pos.is_some_and(|pt| thumb.contains(pt));
            let fill = ui::alpha(p.foreground, if hot { 0.52 } else { 0.26 });
            frame.fill(
                &Path::rounded_rectangle(thumb.position(), thumb.size(), 3.0.into()),
                fill,
            );
        }
        if let Some((_, thumb, _)) = self.hbar_thumb(size, reserve_r) {
            let hot = matches!(state.dragging, Some(DragKind::Horizontal { .. }))
                || pos.is_some_and(|pt| thumb.contains(pt));
            let fill = ui::alpha(p.foreground, if hot { 0.52 } else { 0.26 });
            frame.fill(
                &Path::rounded_rectangle(thumb.position(), thumb.size(), 3.0.into()),
                fill,
            );
        }
        if let Some((card_rect, img_rect, scale)) = mini {
            let bg = ui::alpha(p.dark_background, 0.92);
            let border = ui::alpha(p.foreground, 0.28);
            let card = Path::rounded_rectangle(card_rect.position(), card_rect.size(), 6.0.into());
            frame.fill(&card, bg);
            frame.stroke(&card, Stroke::default().with_color(border).with_width(1.0));

            let paper = Path::rounded_rectangle(img_rect.position(), img_rect.size(), 3.0.into());
            frame.fill(&paper, self.overview.paper);
            frame.draw_image(
                img_rect,
                canvas::Image {
                    border_radius: 3.0.into(),
                    ..canvas::Image::new(self.overview.handle.clone())
                        .filter_method(image::FilterMethod::Linear)
                },
            );

            let vis = self.view.visible(size);
            let vx = (img_rect.x + vis.x * scale).clamp(img_rect.x, img_rect.x + img_rect.width);
            let vy = (img_rect.y + vis.y * scale).clamp(img_rect.y, img_rect.y + img_rect.height);
            let vr =
                (img_rect.x + (vis.x + vis.width) * scale).clamp(vx, img_rect.x + img_rect.width);
            let vb =
                (img_rect.y + (vis.y + vis.height) * scale).clamp(vy, img_rect.y + img_rect.height);
            let vrect = Path::rounded_rectangle(
                Point::new(vx, vy),
                Size::new((vr - vx).max(4.0), (vb - vy).max(4.0)),
                2.0.into(),
            );
            frame.fill(
                &vrect,
                Color {
                    a: 0.18,
                    ..ui::color(p.accent)
                },
            );
            frame.stroke(
                &vrect,
                Stroke::default()
                    .with_color(ui::alpha(p.accent, 0.95))
                    .with_width(1.5),
            );
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.dragging.is_some() {
            return mouse::Interaction::Grabbing;
        }
        let Some(pos) = cursor.position_in(bounds) else {
            return mouse::Interaction::None;
        };
        let size = bounds.size();
        let mini = self.minimap_rect(size);
        if let Some((card, _, _)) = mini
            && card.contains(pos)
        {
            return mouse::Interaction::Pointer;
        }
        let reserve_r = mini.map_or(BAR_THICK + BAR_MARGIN, |(r, _, _)| size.width - r.x + 6.0);
        let reserve_b = mini.map_or(BAR_THICK + BAR_MARGIN, |(r, _, _)| size.height - r.y + 6.0);
        if self
            .vbar_thumb(size, reserve_b)
            .is_some_and(|(track, _, _)| track.contains(pos))
            || self
                .hbar_thumb(size, reserve_r)
                .is_some_and(|(track, _, _)| track.contains(pos))
        {
            return mouse::Interaction::Pointer;
        }
        mouse::Interaction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_overlay_hides_when_fitted_and_shows_when_zoomed() {
        let diagram = Size::new(400.0, 300.0);
        let viewport = Size::new(800.0, 600.0);
        let fitted = View::fitted(diagram, viewport);
        assert!(!ScrollLayer::needed(diagram, fitted, viewport));
        let zoomed = View {
            zoom: 3.0,
            center: Point::new(200.0, 150.0),
            fit: false,
        };
        assert!(ScrollLayer::needed(diagram, zoomed, viewport));
    }
}
