# Weather · offline demo

**Current Weather** is the only action in this local Deckly plugin. Every reading is synthetic and fixed. `DEMO` stays on each key. There is no live provider, network access, location detection or refresh on press. This is not a weather report or a public release.

## Configure a key

In **Plugins → Weather → Settings**, choose the default location, temperature (°C or °F) and wind speed (km/h or mph). A new key uses London, England, Celsius and km/h unless you change those defaults.

- **City:** Type part of a city, region or country in **Find a city**. Click the refresh arrow beside **Fixture city** (or **Retry** after no matches), then pick a result. Filtering alone does not change the selection. Try `London` and then `ont can`.
- **Coordinates:** Enter signed decimal latitude and longitude separated by a comma, e.g. `-33.9, 151.2`. The nearest of the three fixtures is used, even thousands of kilometres away. The code identifies that fixture, not the entered point. `NO LOC` means check the city or coordinates (±90°, ±180°). Deckly stores these inputs as ordinary settings, not secrets.

Assign **Utilities → Current Weather** to a key. Independently override its location, temperature or wind speed, or choose **Weather default** to follow global changes again. **Minimal** shows the fixture code and temperature. **Standard** (default) adds a condition icon. **Detailed** also shows wind speed. Values round to the nearest whole unit.

| Code | Synthetic example | Temperature | Wind |
| --- | --- | ---: | ---: |
| LON | London, England, United Kingdom · rain | 12 °C | 18 km/h |
| ONT | London, Ontario, Canada · snow | −5 °C | 24 km/h |
| SYD | Sydney, New South Wales, Australia · sun | 30 °C | 11 km/h |

## Offline review

`cargo test` drives the public Deckly SDK 0.0.2 harness without the app or a device. To save a PNG, set `WEATHER_PREVIEW` to an output path and run `cargo test compare_device_size_layouts`. The test rasterizes the actual SVG image messages with resvg at 72 × 72 pixels each. Columns are Minimal, Standard and Detailed; rows follow the table above. This does not verify physical key readability.

MIT · Weather 0.0.1 · `com.deckly.weather.current`
