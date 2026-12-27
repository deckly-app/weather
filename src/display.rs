//! Draws the keys: transparent, so that the wallpaper stays visible, and
//! with lettering as outlines, so that they look the same on every system.

use super::Image;
use ab_glyph::{Font, FontRef, OutlineCurve, Point};
use std::fmt::Write;

/// What a key says, before a layout decides how much of it fits.
#[derive(Default)]
pub struct Face {
    pub label: String,
    /// The key has a place of its own, so its first line names it.
    pub own_place: bool,
    /// The day of the values, or the time they cover.
    pub period: String,
    /// The first line says the period: it is not what the action always has.
    pub dated: bool,
    /// What the value measures, for keys whose icon is not the weather.
    pub kind: &'static str,
    pub value: String,
    /// The second of two equal values: the low under a high.
    pub second: String,
    /// The two values are clock times, too wide to stand side by side.
    pub stacked: bool,
    /// Small letters beside the value.
    pub unit: &'static str,
    /// Said in the title for the icon.
    pub meaning: &'static str,
    pub icon: &'static str,
    /// Only the Detailed layout has room for it.
    pub detail: String,
    pub error: bool,
    /// How old the readings are, when they may no longer be current.
    pub age: Option<String>,
}

#[derive(Clone, Copy)]
pub enum Background {
    Transparent,
    /// Top and bottom colour.
    Fill(Rgb, Rgb),
}

pub type Rgb = (u8, u8, u8);

pub fn hex(text: &str) -> Option<Rgb> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some((r, g, b))
}

fn font() -> Option<FontRef<'static>> {
    FontRef::try_from_slice(include_bytes!("font.ttf")).ok()
}

/// Whether a key can write this letter.
pub fn has_letter(c: char) -> bool {
    font().is_some_and(|font| font.glyph_id(c).0 != 0)
}

/// The height of capitals and digits, as a part of the font size.
const CAPITALS: f32 = 0.71;
/// The width a line may take of the 72 units of a key.
const ROOM: f32 = 65.;
/// Names shrink to this and are cut after it.
const SMALLEST: f32 = 8.5;

const LIGHT_EDGE: &str = "#ffffff";
const DARK_EDGE: &str = "#10131c";

/// Outlines of a line of bold letters, and their width, in font units.
/// Characters the font lacks are left out, except the arrows drawn here.
fn outlines(font: &FontRef, text: &str) -> (String, f32) {
    let mut path = String::new();
    let mut x = 0.0;
    for c in text.chars() {
        // Writing to a String cannot fail.
        if let '↑' | '↓' = c {
            let (tip, down) = if c == '↑' { (-700, 1) } else { (0, -1) };
            let (wing, shaft) = (270 * down, 430 * down);
            let _ = write!(
                path,
                "M{} {tip}l210 {wing}h-140v{shaft}h-140v{}h-140Z",
                x + 260.,
                -shaft
            );
            x += 560.;
            continue;
        }
        let id = font.glyph_id(c);
        if id.0 == 0 {
            continue;
        }
        let at = |p: Point| format!("{:.0} {:.0}", x + p.x, -p.y);
        let mut pen = None;
        for curve in font.outline(id).map(|o| o.curves).unwrap_or_default() {
            let (from, to, step) = match curve {
                OutlineCurve::Line(a, b) => (a, b, format!("L{}", at(b))),
                OutlineCurve::Quad(a, b, c) => (a, c, format!("Q{} {}", at(b), at(c))),
                OutlineCurve::Cubic(a, b, c, d) => {
                    (a, d, format!("C{} {} {}", at(b), at(c), at(d)))
                }
            };
            if pen != Some(from) {
                let _ = write!(path, "M{}", at(from));
            }
            path.push_str(&step);
            pen = Some(to);
        }
        x += font.h_advance_unscaled(id);
    }
    (path, x)
}

/// The width of a line at this size.
fn width(text: &str, size: f32) -> f32 {
    font().map_or(0., |font| {
        outlines(&font, text).1 * size / font.units_per_em().unwrap_or(1000.)
    })
}

/// Colours that read on what is behind the key.
struct Pen {
    ink: &'static str,
    /// The low under a high, and small letters.
    soft: &'static str,
    warn: &'static str,
    edge: &'static str,
}

impl Pen {
    /// Lettering centred on `x`, shrunk when it would be wider than `room`.
    fn line(&self, text: &str, (x, y): (f32, f32), size: f32, room: f32, color: &str) -> String {
        let Some(font) = font() else {
            return String::new();
        };
        let units = font.units_per_em().unwrap_or(1000.);
        let (path, width) = outlines(&font, text);
        if width <= 0. {
            return String::new();
        }
        let scale = (size / units).min(room / width);
        let left = x - width * scale / 2.;
        // A shrunk line stays in the middle of the height it would have had.
        let y = y - (size - scale * units) * CAPITALS / 2.;
        let edge = if size > 18. { 2.8 } else { 2.3 } / scale;
        format!(
            r##"<path transform="translate({left:.2} {y:.2}) scale({scale:.5})" d="{path}" fill="{color}" stroke="{}" stroke-opacity=".8" stroke-width="{edge:.0}" stroke-linejoin="round" paint-order="stroke"/>"##,
            self.edge
        )
    }

    /// A value and its small unit, together in the middle.
    fn value(&self, face: &Face, (x, y): (f32, f32), size: f32, room: f32) -> String {
        let color = if face.error { self.warn } else { self.ink };
        let value = bare(&face.value);
        if face.unit.is_empty() {
            return self.line(value, (x, y), size, room, color);
        }
        let small = size * 0.45;
        let (wide, narrow) = (width(value, size), width(face.unit, small) + 2.);
        let fit = (room / (wide + narrow)).min(1.);
        let left = x - (wide + narrow) * fit / 2.;
        let middle = |start: f32, width: f32| (left + (start + width / 2.) * fit, y);
        self.line(value, middle(0., wide), size * fit, room, color)
            + &self.line(
                face.unit,
                middle(wide + 2., narrow - 2.),
                small * fit,
                room,
                self.ink,
            )
    }
}

/// `12°` for `12°C`: a large degree says enough, the letter only shrinks it.
fn bare(value: &str) -> &str {
    value
        .strip_suffix("°C")
        .or_else(|| value.strip_suffix("°F"))
        .and_then(|digits| value.get(..digits.len() + '°'.len_utf8()))
        .unwrap_or(value)
}

/// The first line: the place, the day, or what is measured. The icon says the
/// rest.
fn caption(face: &Face, layout: &str) -> String {
    let period = if face.dated { face.period.as_str() } else { "" };
    let place = face.own_place || layout == "detailed" || (face.kind.is_empty() && !face.dated);
    if !place {
        return if face.dated { period } else { face.kind }.to_owned();
    }
    let with_period = |label: &str| match period {
        "" => label.to_owned(),
        _ => format!("{label} · {period}"),
    };
    let whole = with_period(&face.label);
    if width(&whole, SMALLEST) <= ROOM {
        return whole;
    }
    let mut label = face.label.clone();
    while label.pop().is_some() {
        let cut = with_period(&format!(
            "{}…",
            label.trim_end_matches([' ', '-', '.', '\''])
        ));
        if width(&cut, SMALLEST) <= ROOM {
            return cut;
        }
    }
    period.to_owned()
}

/// Everything except the background, inside the 72 × 72 key.
fn content(face: &Face, layout: &str, pen: &Pen) -> String {
    let icon = |x: f32, y: f32, scale: f32| {
        format!(
            r#"<g transform="translate({x} {y}) scale({scale})" filter="url(#edge)">{}</g>"#,
            face.icon
        )
    };
    let middle = |scale: f32| 36. - 16. * scale;
    let caption = caption(face, layout);
    let caption = |y: f32, size: f32| pen.line(&caption, (36., y), size, ROOM, pen.ink);
    // High and low say which is which by order and colour.
    let plain = |text: &str| bare(text).trim_start_matches(['↑', '↓']).to_owned();
    let words = |text: &str| {
        if face.stacked {
            text.to_owned()
        } else {
            plain(text)
        }
    };
    let pair = |x: f32, (first, second): (f32, f32), size: f32, room: f32| {
        pen.line(&words(&face.value), (x, first), size, room, pen.ink)
            + &pen.line(&words(&face.second), (x, second), size, room, pen.soft)
    };
    match (layout, face.second.is_empty()) {
        ("minimal", true) => caption(17., 11.5) + &pen.value(face, (36., 53.), 32., ROOM),
        ("minimal", false) => caption(14., 11.) + &pair(36., (38., 62.), 22., ROOM),
        ("detailed", _) => {
            let values = if face.second.is_empty() {
                pen.value(face, (48., 40.), 20., 42.)
            } else {
                pair(49., (29., 45.), 14.5, 42.)
            };
            let detail = pen.line(&face.detail, (36., 63.), 11., ROOM, pen.soft);
            caption(12., 10.) + &icon(3., 20., 0.7) + &values + &detail
        }
        (_, true) => {
            caption(13., 10.5)
                + &icon(middle(0.86), 17., 0.86)
                + &pen.value(face, (36., 64.), 23., ROOM)
        }
        (_, false) if face.stacked => {
            caption(12., 10.5) + &icon(middle(0.6), 15., 0.6) + &pair(36., (49., 65.), 14.5, ROOM)
        }
        (_, false) => {
            caption(13., 10.5)
                + &icon(middle(0.8), 17., 0.8)
                + &pen.line(&plain(&face.value), (20., 62.), 18., 31., pen.ink)
                + &pen.line(&plain(&face.second), (53., 62.), 18., 31., pen.soft)
        }
    }
}

pub fn render(face: &Face, layout: &str, background: Background) -> Image {
    // Light lettering with a dark edge reads on any wallpaper; a light
    // custom colour needs the opposite.
    let mut light = false;
    let mut fill = String::new();
    if let Background::Fill(top, bottom) = background {
        let brightness = |(r, g, b): Rgb| (u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b)) / 10;
        light = brightness(top) + brightness(bottom) > 300;
        let css = |(r, g, b): Rgb| format!("#{r:02x}{g:02x}{b:02x}");
        let (top, bottom) = (css(top), css(bottom));
        fill = format!(
            r##"<linearGradient id="sky" x2="0" y2="1"><stop stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient><rect width="72" height="72" fill="url(#sky)"/>"##
        );
    }
    let pen = if light {
        Pen {
            ink: "#102238",
            soft: "#1d5a8c",
            warn: "#8a3b00",
            edge: LIGHT_EDGE,
        }
    } else {
        Pen {
            ink: "#ffffff",
            soft: "#9fd4ff",
            warn: "#ffca73",
            edge: DARK_EDGE,
        }
    };
    let detail = if layout == "detailed" {
        face.detail.as_str()
    } else {
        ""
    };
    let words = [
        &face.label,
        &face.period,
        face.kind,
        &face.value,
        face.unit,
        &face.second,
        face.meaning,
        detail,
        face.age.as_deref().unwrap_or_default(),
    ];
    let title: Vec<&str> = words.into_iter().filter(|w| !w.is_empty()).collect();
    let title = title.join(" ").replace('&', "&amp;").replace('<', "&lt;");
    let mut content = content(face, layout, &pen);
    // The age takes a row of its own and the rest shrinks to make room:
    // nothing is left out for it.
    if let Some(age) = &face.age {
        content = format!(r#"<g transform="translate(5.4 0) scale(.85)">{content}</g>"#)
            + &pen.line(age, (36., 68.), 9.5, ROOM, pen.warn);
    }
    // The icons are pale, so their edge is dark on every background.
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 72 72">
    <title>{title}</title>{fill}<filter id="edge" x="-.2" y="-.2" width="1.4" height="1.4" color-interpolation-filters="sRGB">
    <feMorphology in="SourceAlpha" operator="dilate" radius=".9"/><feGaussianBlur stdDeviation=".5" result="shape"/>
    <feFlood flood-color="{DARK_EDGE}" flood-opacity=".8"/><feComposite in2="shape" operator="in"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
    {content}</svg>"##
    );
    Image::svg(svg.into_bytes())
}
