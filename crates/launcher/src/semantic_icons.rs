//! Small host-owned stroke drawings. Rasterize at 2x or better for the existing
//! Iced image renderer; cache tinted handles instead of redrawing on each view.
use crate::app::Message;
use iced::{Color, Element, widget::image};
use oml_plugin_sdk::presentation::Icon;
use std::{cell::RefCell, collections::VecDeque};

const SIDE: u32 = 48;
const CACHE_LIMIT: usize = 64;
type Segment = (f32, f32, f32, f32);
type Ring = (f32, f32, f32);
// UI-only drawings stay private to the launcher; they are not SDK icons.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drawing {
    Semantic(Icon),
    ChevronDown,
}

type Key = (Drawing, [u8; 4]);
type Cache = VecDeque<(Key, image::Handle)>;

thread_local! {
    static CACHE: RefCell<Cache> = const { RefCell::new(VecDeque::new()) };
}

// Original monochrome drawings in a 24-unit coordinate space. No external
// artwork, font glyphs, plugin-supplied paths or brand-specific assets.
fn geometry(icon: Icon) -> (&'static [Segment], &'static [Ring]) {
    match icon {
        Icon::Circle => (&[], &[(12., 12., 9.)]),
        Icon::CheckCircle => (&[(7.5, 12., 10.5, 15.), (10.5, 15., 16.5, 9.)], &[(12., 12., 9.)]),
        Icon::Clock => (&[(12., 6., 12., 12.), (12., 12., 16., 14.)], &[(12., 12., 9.)]),
        Icon::Calendar => (&[(4., 5., 20., 5.), (20., 5., 20., 21.), (20., 21., 4., 21.), (4., 21., 4., 5.), (4., 10., 20., 10.), (8., 3., 8., 7.), (16., 3., 16., 7.), (8., 14., 11., 14.), (14., 14., 16., 14.), (8., 17., 11., 17.)], &[]),
        Icon::People => (&[(3., 20., 3., 17.), (3., 17., 6., 14.), (6., 14., 12., 14.), (12., 14., 15., 17.), (15., 17., 15., 20.), (17., 14., 19., 14.), (19., 14., 21., 17.), (21., 17., 21., 20.)], &[(9., 8., 3.5), (18., 8., 2.5)]),
        Icon::Repeat => (&[(4., 10., 4., 7.), (4., 7., 7., 4.), (7., 4., 20., 4.), (16., 1.8, 20., 4.), (20., 4., 16., 7.), (20., 14., 20., 17.), (20., 17., 17., 20.), (17., 20., 4., 20.), (8., 17., 4., 20.), (4., 20., 8., 22.)], &[]),
        Icon::Video => (&[(3., 6., 15., 6.), (15., 6., 15., 18.), (15., 18., 3., 18.), (3., 18., 3., 6.), (15., 10., 21., 6.5), (21., 6.5, 21., 17.5), (21., 17.5, 15., 14.)], &[]),
        Icon::Link => (&[(10., 6., 14., 3.), (14., 3., 18., 3.), (18., 3., 21., 6.), (21., 6., 21., 10.), (21., 10., 17., 14.), (7., 10., 3., 14.), (3., 14., 3., 18.), (3., 18., 6., 21.), (6., 21., 10., 21.), (10., 21., 14., 17.), (8., 16., 16., 8.)], &[]),
        Icon::Copy => (&[(9., 9., 21., 9.), (21., 9., 21., 21.), (21., 21., 9., 21.), (9., 21., 9., 9.), (15., 6., 15., 3.), (15., 3., 3., 3.), (3., 3., 3., 15.), (3., 15., 6., 15.)], &[]),
        Icon::Info => (&[(12., 11., 12., 17.)], &[(12., 12., 9.), (12., 7., 0.)]),
        Icon::Warning => (&[(12., 3., 22., 20.), (22., 20., 2., 20.), (2., 20., 12., 3.), (12., 9., 12., 13.)], &[(12., 17., 0.)]),
    }
}

fn segment_distance(x: f32, y: f32, (ax, ay, bx, by): Segment) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
    (x - ax - t * dx).hypot(y - ay - t * dy)
}

fn raster(drawing: Drawing, rgba: [u8; 4]) -> Vec<u8> {
    let (segments, rings) = match drawing {
        Drawing::Semantic(icon) => geometry(icon),
        Drawing::ChevronDown => {
            let segments: &[Segment] = &[(5., 8.5, 12., 15.5), (12., 15.5, 19., 8.5)];
            (segments, &[][..])
        }
    };
    let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (x, y) = ((x as f32 + 0.5) * 24. / SIDE as f32, (y as f32 + 0.5) * 24. / SIDE as f32);
            let distance = segments.iter().map(|&line| segment_distance(x, y, line))
                .chain(rings.iter().map(|&(cx, cy, r)| ((x - cx).hypot(y - cy) - r).abs()))
                .fold(f32::INFINITY, f32::min);
            // Rounded strokes with a one-pixel antialias transition.
            let coverage = ((1.05 - distance) * 2.).clamp(0., 1.);
            pixels.extend_from_slice(&[rgba[0], rgba[1], rgba[2], (coverage * f32::from(rgba[3])).round() as u8]);
        }
    }
    pixels
}

fn handle(drawing: Drawing, color: Color) -> image::Handle {
    let rgba = [color.r, color.g, color.b, color.a].map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
    let key = (drawing, rgba);
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(index) = cache.iter().position(|(existing, _)| *existing == key)
            && let Some(entry) = cache.remove(index) {
            let handle = entry.1.clone();
            cache.push_back(entry);
            return handle;
        }
        let handle = image::Handle::from_rgba(SIDE, SIDE, raster(drawing, rgba));
        cache.push_back((key, handle.clone()));
        if cache.len() > CACHE_LIMIT { let _ = cache.pop_front(); }
        handle
    })
}

pub fn semantic_icon<'a>(icon: Icon, color: Color, size: u32) -> Element<'a, Message> {
    image(handle(Drawing::Semantic(icon), color)).width(size).height(size).into()
}

/// A down chevron with centred stroke bounds, independent of font baselines.
pub fn chevron_down<'a>(color: Color, size: u32) -> Element<'a, Message> {
    image(handle(Drawing::ChevronDown, color)).width(size).height(size).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_drawings_have_transparent_margins_and_tinted_strokes() {
        for icon in [Icon::Circle, Icon::CheckCircle, Icon::Clock, Icon::Calendar, Icon::People,
            Icon::Repeat, Icon::Video, Icon::Link, Icon::Copy, Icon::Info, Icon::Warning] {
            let pixels = raster(Drawing::Semantic(icon), [12, 34, 56, 180]);
            assert_eq!(pixels.len(), (SIDE * SIDE * 4) as usize);
            assert_eq!(pixels[3], 0);
            assert!(pixels.chunks_exact(4).any(|p| p[3] == 180));
            assert!(pixels.chunks_exact(4).all(|p| p[..3] == [12, 34, 56] && p[3] <= 180));
        }
    }

    #[test]
    fn chevron_stroke_bounds_are_centred() {
        let pixels = raster(Drawing::ChevronDown, [12, 34, 56, 255]);
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (SIDE, SIDE, 0, 0);
        for (index, pixel) in pixels.chunks_exact(4).enumerate() {
            if pixel[3] != 0 {
                let (x, y) = (index as u32 % SIDE, index as u32 / SIDE);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
        assert!(min_x > 0 && min_y > 0 && max_x < SIDE - 1 && max_y < SIDE - 1);
        assert_eq!(min_x + max_x, SIDE - 1);
        assert_eq!(min_y + max_y, SIDE - 1);
    }

    #[test]
    fn tint_cache_is_bounded_even_with_many_calendar_colours() {
        for red in 0..100 { let _ = handle(Drawing::Semantic(Icon::Circle), Color::from_rgb8(red, 70, 90)); }
        CACHE.with(|cache| assert!(cache.borrow().len() <= CACHE_LIMIT));
    }
}
