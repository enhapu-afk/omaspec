//! Painting text rows, class sections, spots, and headers inside shapes.

use super::super::{Dash, Shape};
use super::paint::{
    header_width, lollipop_name, lollipop_split, lollipop_words, rule_span, tab_width, words_area,
};
use super::{DEPTH, NOTE_PAD, PAD_X, PAD_Y, Placed, RULE, Row, port_name, shapes, spot};
use crate::graph::Rect;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::Block;

pub(super) enum Place {
    Top,
    Center,
}

pub(super) fn paint_rows(canvas: &mut Canvas, node: &Placed) {
    if matches!(node.item.shape, Shape::Package | Shape::Folder) && !node.item.composite {
        paint_tabbed(canvas, node);
        return;
    }
    // A circle's words over it and under it.
    if node.item.shape == Shape::Lollipop {
        let (over, under) = lollipop_words(node);
        let (top, bottom) = node.item.rows.split_at(lollipop_split(node));
        for (area, rows) in [(over, top), (under, bottom)] {
            let mut y = area.y;
            for row in rows {
                paint_row(canvas, area, 0.0, y, row, node.item.shape);
                y += row.height();
            }
        }
        return;
    }
    let (area, place) = text_area(node);
    let pad_y = if node.item.shape == Shape::Note {
        NOTE_PAD
    } else {
        PAD_Y
    };
    let pad_x = if node.item.shape == Shape::Note {
        NOTE_PAD
    } else {
        PAD_X
    };
    let extra = if node.item.body < node.item.rows.len() {
        RULE
    } else {
        0.0
    };
    let content = node.item.rows.iter().map(Row::height).sum::<f32>() + extra;
    let mut y = match place {
        Place::Top => area.y + pad_y,
        Place::Center => area.y + (area.h - content) / 2.0,
    };
    let header = node.item.body.min(node.item.rows.len());
    let top = y;
    // The rules of words in brackets reach the box's edges.
    let edges = node
        .item
        .across
        .then(|| canvas.across(Some(rule_span(node.item.shape, area))));
    for row in &node.item.rows[..header] {
        paint_row(canvas, area, pad_x, y, row, node.item.shape);
        y += row.height();
    }
    if let Some(before) = edges {
        canvas.across(before);
    }
    if let Some(spot) = &node.item.spot {
        spot::paint(
            canvas,
            (spot, &node.item.name),
            &node.item.rows[..header],
            area,
            pad_x,
            (top, y),
        );
    }
    if extra > 0.0 {
        let line_y = y + extra / 2.0;
        canvas.line(
            Layer::Frames,
            (area.x, line_y),
            (area.x + area.w, line_y),
            Stroke::new(node.item.border.color, node.item.border.width.max(0.5)),
        );
        y += extra;
    }
    for row in &node.item.rows[header..] {
        match row {
            Row::Rule(dash) => {
                let line_y = y + RULE / 2.0;
                let mut stroke =
                    Stroke::new(node.item.border.color, node.item.border.width.max(0.5));
                if *dash != Dash::Solid {
                    stroke.dash = Some(if *dash == Dash::Dotted {
                        (1.5, 3.0)
                    } else {
                        (5.0, 4.0)
                    });
                }
                canvas.line(
                    Layer::Frames,
                    (area.x, line_y),
                    (area.x + area.w, line_y),
                    stroke,
                );
                y += RULE;
            }
            // A rule among the words (`-- section --`, `== Title ==`)
            // reaches the box's edges, as the rules between members do.
            other => {
                let before = canvas.across(Some(rule_span(node.item.shape, area)));
                paint_row(canvas, area, pad_x, y, other, node.item.shape);
                canvas.across(before);
                y += other.height();
            }
        }
    }
}

/// A package holding nothing: its name in the middle of the tab, the rest
/// (its stereotypes, what a fold says it holds) in the middle of the body.
pub(super) fn paint_tabbed(canvas: &mut Canvas, node: &Placed) {
    let (tab, _) = text_area(node);
    let rect = node.rect;
    let header = node.item.body.min(node.item.rows.len());
    let (name, rest) = node.item.rows.split_at(header);
    let body = Rect {
        x: rect.x,
        y: tab.y + tab.h,
        w: rect.w,
        h: (rect.y + rect.h - tab.y - tab.h).max(1.0),
    };
    for (area, rows) in [(tab, name), (body, rest)] {
        let content = rows.iter().map(Row::height).sum::<f32>();
        let mut y = area.y + (area.h - content) / 2.0;
        // The rules of words in brackets reach the body's edges.
        let edges = node
            .item
            .across
            .then(|| canvas.across(Some(rule_span(node.item.shape, area))));
        for row in rows {
            paint_row(canvas, area, PAD_X, y, row, node.item.shape);
            y += row.height();
        }
        if let Some(before) = edges {
            canvas.across(before);
        }
    }
}

pub(super) fn paint_row(
    canvas: &mut Canvas,
    area: Rect,
    pad_x: f32,
    y: f32,
    row: &Row,
    shape: Shape,
) {
    let Some(block) = row.block() else {
        return;
    };
    if shape == Shape::Note {
        canvas.text(Layer::Front, block, (area.x + pad_x, y), Align::Left);
        return;
    }
    match row {
        Row::Left(_) => canvas.text(Layer::Front, block, (area.x + pad_x, y), Align::Left),
        Row::Center(_) => {
            canvas.text(
                Layer::Front,
                block,
                (area.x + area.w / 2.0, y),
                Align::Center,
            );
        }
        Row::Spotted {
            left, room, mark, ..
        } => {
            let (x, align) = spot::words_at(area, pad_x, *left, *room);
            match mark {
                None => canvas.text(Layer::Front, block, (x, y), align),
                // The mark and the name, side by side where the name alone
                // would stand.
                Some(mark) => {
                    let ahead = mark.before_name();
                    let start = match align {
                        Align::Center => x - (ahead + block.width) / 2.0,
                        _ => x,
                    };
                    let cy = mark.middle(y, ascent(block));
                    mark.paint(canvas, (start + (ahead + 1.0) / 2.0 - 2.0, cy));
                    canvas.text(Layer::Front, block, (start + ahead, y), Align::Left);
                }
            }
        }
        Row::Marked { mark, room, .. } => {
            let x = area.x + pad_x;
            if let Some(mark) = mark {
                let cy = mark.middle(y, ascent(block));
                mark.paint(canvas, (x + mark.room() / 2.0 - 2.0, cy));
            }
            canvas.text(Layer::Front, block, (x + room, y), Align::Left);
        }
        Row::Rule(_) | Row::Space(_) => {}
    }
}

/// How far below its top `block`'s first line has its baseline.
pub(super) fn ascent(block: &Block) -> f32 {
    block
        .lines
        .first()
        .map_or(block.height * 0.8, |line| line.ascent)
}

pub(super) fn text_area(node: &Placed) -> (Rect, Place) {
    let rect = node.rect;
    let place = if node.item.composite {
        Place::Top
    } else {
        match node.item.shape {
            Shape::UseCase
            | Shape::Cloud
            | Shape::Hexagon
            | Shape::Database
            | Shape::Storage
            | Shape::Note
            | Shape::Person
            | Shape::Queue
            | Shape::Actor
            | Shape::Robust(_)
            | Shape::Port
            | Shape::PortIn
            | Shape::PortOut
            | Shape::Lollipop => Place::Center,
            _ => Place::Top,
        }
    };
    let area = match node.item.shape {
        Shape::Node => Rect {
            x: rect.x,
            y: rect.y + DEPTH,
            w: (rect.w - DEPTH).max(1.0),
            h: (rect.h - DEPTH).max(1.0),
        },
        Shape::Stack => shapes::stack_body(rect),
        Shape::Frame if !node.item.composite => Rect {
            y: rect.y + shapes::CORNER,
            h: (rect.h - shapes::CORNER).max(1.0),
            ..rect
        },
        Shape::Lollipop => lollipop_name(node),
        Shape::Port | Shape::PortIn | Shape::PortOut => port_name(node),
        Shape::Person => shapes::body_of(rect),
        Shape::Queue => shapes::queue_area(rect),
        Shape::Action | Shape::Process => {
            shapes::arrow_area(rect, node.item.shape == Shape::Process)
        }
        Shape::Collections => shapes::front_of(rect),
        // A cylinder's words stand under its cap, between the two.
        Shape::Database => words_area(node.item.shape, rect),
        // The name is the tab, not the middle of the whole box.
        Shape::Package | Shape::Folder => {
            let h = if node.item.banner > 1.0 {
                node.item.banner.min(rect.h).max(1.0)
            } else {
                rect.h
            };
            return (
                Rect {
                    x: rect.x,
                    y: rect.y,
                    w: tab_width(rect.w, header_width(node)),
                    h,
                },
                Place::Center,
            );
        }
        _ => rect,
    };
    // A container's name beside the lines of its ports.
    let area = Rect {
        x: area.x + node.item.name_dx,
        ..area
    };
    (area, place)
}
