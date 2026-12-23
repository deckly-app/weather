# Weather · offline demo

Seven weather actions for [Deckly](https://github.com/deckly-app/Deckly). Every reading is synthetic and fixed at one made-up moment, Wednesday 14 January 2026, 23:30 UTC. `DEMO` stays on each key. There is no live provider, network access, location detection or refresh interval yet. This is not a weather report or a public release.

## Actions

Find them under **Utilities** and drag one onto a key.

| Action | Shows | Detailed adds |
| --- | --- | --- |
| Current Weather | Condition and temperature for the hour running now | Wind speed |
| Forecast | ↑ highest and ↓ lowest temperature of one local day, today to six days ahead when available | Highest hourly chance of rain or snow across the whole local day |
| Temperature | Temperature for the hour running now | Today's ↑ highest and ↓ lowest |
| Rain Probability | Highest hourly chance of rain or snow in the rest of today, or only in this hour (`1 HR`) | When that hour starts, or when this one ends |
| Wind | Speed for the hour running now | Where the wind blows from |
| Humidity | Relative humidity for the hour running now | Today's ↑ highest and ↓ lowest |
| Sunrise & Sunset | ↑ sunrise and ↓ sunset today | Time between them |

Days, dates and clock times are the city's own, whatever time zone the computer uses. For another day, Rain and Wind show the highest hour and Humidity the average. On the Rain Probability key, **Rest of today** counts only the hours left until midnight in the city.

`--` means there is no reading; it is never shown as zero. If a day is missing hourly records, daily weather summaries show `--` rather than use a partial day. `POLAR NIGHT` means the sun does not rise. `NO LOC` means check the city or coordinates.

## Settings

**Plugins → Weather → Settings** holds the defaults: location, temperature (°C or °F), wind speed (km/h or mph) and clock (24 or 12 hours). A new key uses London, England, Celsius, km/h and 24 hours unless you change them. A key can override each setting it uses, or choose **Weather default** to follow the defaults again.

- **City:** Type part of a city, region or country in **Find a city**. Click the refresh arrow beside **Fixture city** (or **Retry** after no matches), then pick a result. Filtering alone does not change the selection. Try `London` and then `ont can`.
- **Coordinates:** Enter signed decimal latitude and longitude separated by a comma, e.g. `-33.9, 151.2`. The nearest of the four fixtures is used, even thousands of kilometres away. The code identifies that fixture, not the entered point. Deckly stores these inputs as ordinary settings, not secrets.
- **Local day:** Forecast offers only the days available for the selected location. Refresh the list after changing location. If a saved day is unavailable, the key shows Today without changing the saved setting.
- **Layout:** **Minimal** is text only. **Standard** (default) adds an icon. **Detailed** adds the value in the table above.
- **Background:** **Transparent** (default, also for errors) leaves the wallpaper visible. **Follow the weather** changes with the condition shown. **Custom colour** switches to dark lettering on a light colour.
- **When pressed:** Current Weather previews tomorrow's forecast; the others refresh. Where it makes sense, a key can instead step through the available days, switch °C and °F, or do nothing. Another view returns to normal ten seconds after the last press. A second press also closes the preview and the other unit. Refresh redraws the same fixture and shows Deckly's success mark; nothing is downloaded.

## Fixtures

| Code | Synthetic example | Local time | Now |
| --- | --- | --- | --- |
| LON | London, England, United Kingdom · rain | Wed 23:30 | 12 °C, 18 km/h |
| ONT | London, Ontario, Canada · snow | Wed 18:30 | −5 °C, 24 km/h |
| SYD | Sydney, New South Wales, Australia · sun | Thu 10:30 | 30 °C, 11 km/h |
| LYR | Longyearbyen, Svalbard, Norway · snow | Thu 00:30 | −11 °C, no wind or humidity |

LYR has gaps, five days instead of seven and polar night.

## Offline review

`cargo test` drives the public Deckly SDK 0.0.2 harness without the app or a device. The preview regression tests use real ten-second timers, so the run takes about 21 seconds.

```sh
WEATHER_PREVIEW=target/preview.png cargo test compare_device_size_layouts
```

This saves a contact sheet of the SVG images the plugin really sent, rasterized with resvg at 72 × 72 pixels each. The first three panels put all seven actions (rows, in the order above) in Minimal, Standard and Detailed (columns) over illustrative wallpapers. The last panel shows backgrounds, missing readings, wrong locations, other days and 12-hour clocks. It does not verify readability on a physical key.

MIT · Weather 0.0.1 · `com.deckly.weather`
