use super::{City, Image};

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
        'C' => "M4 .5Q0 -1 0 3T4 5.5",
        'D' => "M0 0H1Q4 0 4 3T1 6H0Z",
        'E' => "M4 0H0V6H4M0 3H3",
        'F' => "M4 0H0V6M0 3H3",
        'H' => "M0 0V6M0 3H4M4 0V6",
        'K' => "M0 0V6M4 0L0 3 4 6",
        'L' => "M0 0V6H4",
        'M' => "M0 6V0L2 3 4 0V6",
        'N' => "M0 6V0L4 6V0",
        'P' => "M0 6V0H2Q4 0 4 1.5T2 3H0",
        'S' => "M4 .5Q0 -1 0 1.5C0 3.5 4 2.5 4 4.5Q4 7 0 5.5",
        'T' => "M0 0H4M2 0V6",
        'Y' => "M0 0L2 3 4 0M2 3V6",
        '°' => "M0 1A1 1 0 1 0 2 1A1 1 0 1 0 0 1",
        _ => "",
    }
}

fn line(text: &str, y: f32, size: f32, color: &str) -> String {
    let width = text.chars().count() as f32 * 6.5 - 2.5;
    let scale = size.min(56. / width);
    let x = 36. - width * scale / 2.;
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

pub fn invalid_location() -> Image {
    let label = line("DEMO", 12., 1.5, "#a9eeff");
    let error = line("NO LOC", 34., 1.7, "#ffca73");
    Image::svg(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 72 72">
    <title>Check location</title><rect width="72" height="72" fill="#102238"/>{label}{error}</svg>"##).into_bytes())
}

pub fn render(city: &City, fahrenheit: bool, mph: bool, layout: &str) -> Image {
    let temperature = if fahrenheit {
        format!("{:.0}°F", f64::from(city.celsius) * 1.8 + 32.)
    } else {
        format!("{}°C", city.celsius)
    };
    let label = format!("DEMO {}", city.code);
    let header = line(
        &label,
        if layout == "minimal" { 15. } else { 6. },
        1.2,
        "#a9eeff",
    );
    let (y, size, scale) = match layout {
        "minimal" => (35., 3.2, 0.),
        "detailed" => (38., 2.1, 0.60),
        _ => (49., 2.7, 0.9),
    };
    let value = line(&temperature, y, size, "#ffffff");
    let x = 36. - 16. * scale;
    let icon = city.icon;
    let mut detail = String::new();
    let mut wind = String::new();
    if layout == "detailed" {
        detail = if mph {
            format!(" {:.0} MPH", f64::from(city.wind_kmh) / 1.609344)
        } else {
            format!(" {} KM/H", city.wind_kmh)
        };
        wind = line(detail.trim(), 57., 1.35, "#a9eeff");
    }
    let condition = city.condition;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 72 72">
    <title>{label} {temperature} {condition}{detail}</title>
    <rect x="1" y="1" width="70" height="70" rx="12" fill="#102238" fill-opacity=".92"/>
    {header}<g transform="translate({x} 15) scale({scale})">{icon}</g>{value}{wind}
    </svg>"##
    );
    Image::svg(svg.into_bytes())
}
