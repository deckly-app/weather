# Development

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The tests drive the public Deckly SDK 0.0.2 harness without the app, a device or the internet: answers are synthetic, from memory or a local web server, and the clock is controlled. The run takes about five seconds.

```sh
WEATHER_PREVIEW=target/preview.png cargo test compare_device_size_layouts
```

This saves a contact sheet of the SVG images the plugin really sent, rasterized with resvg at 72 × 72 pixels each. The first three panels put all seven actions (rows, in the order above) in Minimal, Standard and Detailed (columns) over illustrative wallpapers. The fourth shows backgrounds, missing readings, wrong locations, other days and 12-hour clocks, the last old readings, a clear night and failures. It does not verify readability on a physical key.

HTTP goes through [ureq](https://crates.io/crates/ureq) with rustls and bundled root certificates: blocking calls suit a few short threads, without an async runtime, and TLS is the same on all three systems without a library on the user's computer. Its cryptography (`aws-lc-rs`) is C and assembly, so building needs a C compiler. `.cargo/config.toml` has it built into the program, never linked from the computer that builds it.

The lettering of the keys is outlines of Noto Sans Bold (`src/font.ttf`, a
part of the font, [OFL 1.1](../assets/FONT-LICENSE.txt)), so that keys look
the same on every system.

## Pictures

```sh
deckly-cli screenshot
```

Makes the pictures in `marketplace/media/` from `marketplace/pictures.json`,
with the plugin running and real forecasts.
