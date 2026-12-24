use super::Image;

/// What a key says, before a layout decides how much of it fits.
#[derive(Default)]
pub struct Face {
    /// The place, on every face.
    pub label: String,
    /// The time a value covers and what it measures; both empty on the plain
    /// Current Weather face.
    pub period: String,
    pub kind: &'static str,
    pub value: String,
    /// The second of two equal values: the low under a high.
    pub second: String,
    /// Said in the title for the icon.
    pub meaning: &'static str,
    pub icon: &'static str,
    /// Only the Detailed layout has room for it.
    pub detail: String,
    pub error: bool,
    /// How old the readings are, when they may no longer be current.
    pub age: Option<String>,
    /// Names the provider; on every face with its readings.
    pub credit: bool,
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

// Single-stroke lettering on a 4 × 6 grid: no system fonts or SVG text support needed.
fn glyph(c: char) -> &'static str {
    match c {
        '-' => "M0 3H4",
        '/' => "M0 6L4 0",
        '0' | 'O' => "M0 2Q0 0 2 0T4 2V4Q4 6 2 6T0 4Z",
        '1' => "M0 2L2 0V6M0 6H4",
        '2' => "M0 1Q1 0 2 0Q4 0 4 2L0 6H4",
        '3' => "M0 0H4L2 2.5Q4 2.5 4 4Q4 7 0 5.5",
        '4' => "M3 6V0L0 4H4",
        '5' => "M4 0H0V3Q4 2 4 4.5Q4 7 0 5.5",
        '6' => "M4 .5Q0 -1 0 4Q0 6 2 6T4 4Q4 2 0 3",
        '7' => "M0 0H4L1 6",
        '8' => "M2 3Q0 3 0 1.5T2 0T4 1.5T2 3Q0 3 0 4.5T2 6T4 4.5T2 3",
        '9' => "M0 5.5Q4 7 4 2Q4 0 2 0T0 2Q0 4 4 3",
        ':' => "M2 1.4V1.6M2 4.4V4.6",
        '%' => "M4 0L0 6M0 1A1 1 0 1 0 2 1A1 1 0 1 0 0 1M2 5A1 1 0 1 0 4 5A1 1 0 1 0 2 5",
        '↑' => "M2 6V0M0 2.2L2 0 4 2.2",
        '↓' => "M2 0V6M0 3.8L2 6 4 3.8",
        'A' => "M0 6L2 0 4 6M.8 4H3.2",
        'B' => "M0 0V6H2Q4 6 4 4.5T2 3H0M0 0H2Q3.6 0 3.6 1.5T2 3",
        'C' => "M4 .5Q0 -1 0 3T4 5.5",
        'D' => "M0 0H1Q4 0 4 3T1 6H0Z",
        'E' => "M4 0H0V6H4M0 3H3",
        'F' => "M4 0H0V6M0 3H3",
        'G' => "M4 .5Q0 -1 0 3T4 5.5V3H2.4",
        'H' => "M0 0V6M0 3H4M4 0V6",
        'I' => "M2 0V6M1 0H3M1 6H3",
        'K' => "M0 0V6M4 0L0 3 4 6",
        'L' => "M0 0V6H4",
        'M' => "M0 6V0L2 3 4 0V6",
        'N' => "M0 6V0L4 6V0",
        'J' => "M4 0V4Q4 6 2 6T0 4",
        'P' => "M0 6V0H2Q4 0 4 1.5T2 3H0",
        'Q' => "M0 2Q0 0 2 0T4 2V4Q4 6 2 6T0 4ZM2.6 4.4L4 6",
        'R' => "M0 6V0H2Q4 0 4 1.5T2 3H0M2 3L4 6",
        'S' => "M4 .5Q0 -1 0 1.5C0 3.5 4 2.5 4 4.5Q4 7 0 5.5",
        'T' => "M0 0H4M2 0V6",
        'U' => "M0 0V4Q0 6 2 6T4 4V0",
        'V' => "M0 0L2 6 4 0",
        'W' => "M0 0L1 6 2 2 3 6 4 0",
        'X' => "M0 0L4 6M4 0L0 6",
        'Y' => "M0 0L2 3 4 0M2 3V6",
        'Z' => "M0 0H4L0 6H4",
        '.' => "M2 5.9V6",
        '\'' => "M2 0V1.4",
        '°' => "M0 1A1 1 0 1 0 2 1A1 1 0 1 0 0 1",
        _ => "",
    }
}

/// Lettering centred on `x`, shrunk when it would be wider than `room`.
fn line(text: &str, (x, y): (f32, f32), size: f32, room: f32, color: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let width = text.chars().count() as f32 * 6.5 - 2.5;
    let scale = size.min(room / width);
    let x = x - width * scale / 2.;
    let mut paths = String::new();
    for (i, c) in text.chars().enumerate() {
        if c == ' ' {
            continue;
        }
        let offset = i as f32 * 6.5;
        let d = glyph(c);
        paths.push_str(&format!(
            r#"<path transform="translate({offset})" d="{d}"/>"#
        ));
    }
    format!(
        r#"<g transform="translate({x} {y}) scale({scale})" fill="none" stroke="{color}" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round">{paths}</g>"#
    )
}

/// Everything except the background, inside the 72 × 72 key.
fn content(face: &Face, layout: &str, ink: &str, accent: &str, light: bool) -> String {
    let row = |text: &str, y, size, color| line(text, (36., y), size, 60., color);
    let icon = |x: f32, y: f32, scale: f32| {
        let icon = face.icon;
        let icon = format!(r#"<g transform="translate({x} {y}) scale({scale})">{icon}</g>"#);
        // Pale icons need their dark edge on a light background too.
        if light {
            format!(r#"<g filter="url(#dark)">{icon}</g>"#)
        } else {
            icon
        }
    };
    let plain = face.period.is_empty();
    let two = !face.second.is_empty();
    let caption = format!("{} {}", face.period, face.kind);
    let caption = caption.trim();
    // An icon at the left with the period and what is measured beside it.
    let legend = |y: f32, scale: f32| {
        let mut parts = icon(7., y, scale);
        let middle = y + 16. * scale;
        let beside = |text, y| line(text, (49., y), 1.1, 32., accent);
        if face.kind.is_empty() {
            parts += &beside(&face.period, middle - 3.5);
        } else {
            parts += &beside(&face.period, middle - 7.8);
            parts += &beside(face.kind, middle + 1.6);
        }
        parts
    };
    let header = |y| row(&face.label, y, 1.2, accent);
    let (value, second, detail) = (&face.value, &face.second, &face.detail);
    match (layout, plain, two) {
        ("minimal", true, _) => header(15.) + &row(value, 35., 3.2, ink),
        ("minimal", _, false) => {
            header(5.)
                + &row(value, 21., 3.2, ink)
                + &row(&face.period, 47., 1.2, accent)
                + &row(face.kind, 58., 1.2, accent)
        }
        ("minimal", _, true) => {
            header(5.)
                + &row(caption, 17., 1.2, accent)
                + &row(value, 30., 2.2, ink)
                + &row(second, 50., 2.2, accent)
        }
        ("detailed", true, _) => {
            header(6.)
                + &icon(26.4, 15., 0.6)
                + &row(value, 38., 2.1, ink)
                + &row(detail, 57., 1.35, accent)
        }
        ("detailed", _, false) => {
            header(4.)
                + &legend(15., 0.55)
                + &row(value, 37., 2.3, ink)
                + &row(detail, 57., 1.3, accent)
        }
        ("detailed", _, true) => {
            header(4.)
                + &legend(12.5, 0.46)
                + &row(value, 29.5, 1.5, ink)
                + &row(second, 43., 1.5, accent)
                + &row(detail, 57., 1.15, accent)
        }
        (_, true, _) => header(6.) + &icon(21.6, 15., 0.9) + &row(value, 49., 2.7, ink),
        (_, _, false) => {
            header(5.)
                + &icon(26., 14., 0.62)
                + &row(value, 37., 2.5, ink)
                + &row(caption, 58., 1.2, accent)
        }
        (_, _, true) => {
            header(4.)
                + &legend(12.5, 0.52)
                + &row(value, 33., 2., ink)
                + &row(second, 51., 2., accent)
        }
    }
}

/// As large as a permanent line on a 72 × 72 key gets.
const CREDIT: &str = "OPEN-METEO";
const DARK: &str = "#0b1826";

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
    let (ink, accent, edge) = match (light, face.error) {
        (false, false) => ("#ffffff", "#a9eeff", DARK),
        (false, true) => ("#ffca73", "#a9eeff", DARK),
        (true, false) => ("#102238", "#1d4663", "#ffffff"),
        (true, true) => ("#8a3b00", "#1d4663", "#ffffff"),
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
        &face.second,
        face.meaning,
        detail,
    ];
    let title: Vec<&str> = words.into_iter().filter(|w| !w.is_empty()).collect();
    let mut title = title.join(" ");
    let mut content = content(face, layout, ink, accent, light);
    // The credit, and the age above it, take rows of their own at the bottom
    // and the rest shrinks to make room: nothing is left out for them.
    if face.credit {
        let scale = if face.age.is_some() { 0.77 } else { 0.9 };
        let left = 36. * (1. - scale);
        content = format!(r#"<g transform="translate({left} 0) scale({scale})">{content}</g>"#);
        if let Some(age) = &face.age {
            content += &line(
                age,
                (36., 54.),
                1.,
                62.,
                if light { "#8a3b00" } else { "#ffca73" },
            );
            title += &format!(" {age}");
        }
        content += &line(CREDIT, (36., 63.), 0.85, 64., accent);
        title += " Open-Meteo";
    }
    let filter = |id: &str, color: &str| {
        format!(
            r##"<filter id="{id}" filterUnits="userSpaceOnUse" x="0" y="0" width="72" height="72" color-interpolation-filters="sRGB">
    <feMorphology in="SourceAlpha" operator="dilate" radius="1"/><feGaussianBlur stdDeviation=".35" result="shape"/>
    <feFlood flood-color="{color}"/><feComposite in2="shape" operator="in"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>"##
        )
    };
    let filters = filter("edge", edge) + &filter("dark", DARK);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 72 72">
    <title>{title}</title>{fill}{filters}
    <g filter="url(#edge)">{content}</g></svg>"##
    );
    Image::svg(svg.into_bytes())
}
