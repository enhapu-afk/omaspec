//! Actor figures shared by structure and sequence diagrams (`skinparam
//! actorStyle stickman|awesome|hollow`).

use crate::color::Paint;
use crate::svg::{Canvas, Layer, Stroke};

/// Which figure PlantUML draws for an `actor` (`skinparam actorStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActorStyle {
    #[default]
    Stickman,
    Awesome,
    Hollow,
}

impl ActorStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "default" | "stickman" => Some(Self::Stickman),
            "awesome" => Some(Self::Awesome),
            "hollow" => Some(Self::Hollow),
            _ => None,
        }
    }

    /// `(width, height)` of the figure in a structure diagram.
    pub fn structure_size(self) -> (f32, f32) {
        match self {
            Self::Stickman => (40.0, 50.0),
            Self::Awesome => (54.0, 60.0),
            Self::Hollow => (25.0, 32.0),
        }
    }

    /// `(width, height)` of the figure in a sequence diagram.
    pub fn sequence_size(self) -> (f32, f32) {
        match self {
            Self::Stickman => (26.0, 50.0),
            Self::Awesome => (54.0, 60.0),
            Self::Hollow => (25.0, 32.0),
        }
    }

    /// Width of the drawn figure's body/arms for focus and note tethering.
    pub fn figure_span(self) -> (f32, f32) {
        match self {
            Self::Stickman => (22.0, 46.0),
            Self::Awesome => (54.0, 60.0),
            Self::Hollow => (25.0, 32.0),
        }
    }

    /// Center and radius of the actor's head when its top-center is `(cx, top)`.
    pub fn head(self, cx: f32, top: f32) -> ((f32, f32), f32) {
        match self {
            Self::Stickman => ((cx, top + 8.0), 7.0),
            Self::Awesome => ((cx, top + 16.0), 16.0),
            Self::Hollow => ((cx, top + 4.5), 4.5),
        }
    }

    /// Paints the actor figure on `layer` with top-center `(cx, top)`.
    pub fn paint(
        self,
        canvas: &mut Canvas,
        layer: Layer,
        cx: f32,
        top: f32,
        fill: Paint,
        stroke: Stroke,
    ) {
        match self {
            Self::Stickman => {
                let ((hx, hy), r) = self.head(cx, top);
                canvas.ellipse(layer, (hx, hy), (r, r), fill, Some(stroke));
                let neck = hy + r;
                let hip = neck + 16.0;
                canvas.line(layer, (cx, neck), (cx, hip), stroke);
                canvas.line(
                    layer,
                    (cx - 11.0, neck + 6.0),
                    (cx + 11.0, neck + 6.0),
                    stroke,
                );
                canvas.line(layer, (cx, hip), (cx - 10.0, hip + 14.0), stroke);
                canvas.line(layer, (cx, hip), (cx + 10.0, hip + 14.0), stroke);
            }
            Self::Awesome => {
                canvas.ellipse(layer, (cx, top + 16.0), (16.0, 16.0), fill, Some(stroke));
                let pts = awesome_body(cx, top);
                canvas.polygon(layer, &pts, fill, Some(stroke));
            }
            Self::Hollow => {
                canvas.ellipse(layer, (cx, top + 4.5), (4.5, 4.5), fill, Some(stroke));
                let pts = [
                    (cx - 12.5, top + 11.0),
                    (cx - 12.5, top + 16.0),
                    (cx - 3.0, top + 16.0),
                    (cx - 3.0, top + 18.257),
                    (cx - 12.5, top + 27.757),
                    (cx - 8.257, top + 32.0),
                    (cx, top + 23.743),
                    (cx + 8.258, top + 32.0),
                    (cx + 12.5, top + 27.757),
                    (cx + 3.0, top + 18.257),
                    (cx + 3.0, top + 16.0),
                    (cx + 12.5, top + 16.0),
                    (cx + 12.5, top + 11.0),
                ];
                canvas.polygon(layer, &pts, fill, Some(stroke));
            }
        }
    }
}

fn cubic(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    steps: usize,
    out: &mut Vec<(f32, f32)>,
) {
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let x =
            u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0;
        let y =
            u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1;
        out.push((x, y));
    }
}

fn awesome_body(cx: f32, y0: f32) -> Vec<(f32, f32)> {
    let mut pts = Vec::with_capacity(44);
    pts.push((cx, y0 + 36.0));
    cubic(
        (cx, y0 + 36.0),
        (cx + 4.0, y0 + 36.0),
        (cx + 7.0, y0 + 36.0),
        (cx + 11.0, y0 + 32.0),
        6,
        &mut pts,
    );
    cubic(
        (cx + 11.0, y0 + 32.0),
        (cx + 19.0, y0 + 32.0),
        (cx + 27.0, y0 + 40.0),
        (cx + 27.0, y0 + 48.0),
        8,
        &mut pts,
    );
    pts.push((cx + 27.0, y0 + 52.0));
    cubic(
        (cx + 27.0, y0 + 52.0),
        (cx + 27.0, y0 + 56.0),
        (cx + 23.0, y0 + 60.0),
        (cx + 19.0, y0 + 60.0),
        6,
        &mut pts,
    );
    pts.push((cx - 19.0, y0 + 60.0));
    cubic(
        (cx - 19.0, y0 + 60.0),
        (cx - 23.0, y0 + 60.0),
        (cx - 27.0, y0 + 56.0),
        (cx - 27.0, y0 + 52.0),
        6,
        &mut pts,
    );
    pts.push((cx - 27.0, y0 + 48.0));
    cubic(
        (cx - 27.0, y0 + 48.0),
        (cx - 27.0, y0 + 40.0),
        (cx - 19.0, y0 + 32.0),
        (cx - 11.0, y0 + 32.0),
        8,
        &mut pts,
    );
    cubic(
        (cx - 11.0, y0 + 32.0),
        (cx - 7.0, y0 + 36.0),
        (cx - 4.0, y0 + 36.0),
        (cx, y0 + 36.0),
        6,
        &mut pts,
    );
    pts
}
