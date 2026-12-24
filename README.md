# Weather

Seven weather actions for [Deckly](https://github.com/deckly-app/Deckly), for any city or coordinates in the world. Forecasts and city search come from [Open-Meteo](https://open-meteo.com/). Weather needs no account. It is not published yet; see [Before a public release](#before-a-public-release).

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

`--` means there is no reading; it is never shown as zero. If a day is missing hourly records, daily weather summaries show `--` rather than use a partial day. `POLAR NIGHT` means the sun does not rise, `POLAR DAY` that it does not set.

Everything is a forecast by weather models, also the values marked `NOW`: they are for the hour running now, not measured at a station. Conditions are simplified to sun (a moon at night), cloud, rain and snow; fog shows as cloud, thunderstorms and freezing rain as rain.

## Settings

**Plugins → Weather → Settings** holds the defaults: location, temperature (°C or °F), wind speed (km/h or mph), clock (24 or 12 hours), access to Open-Meteo and the refresh interval. A new key uses London, England, Celsius, km/h and 24 hours unless you change them. A key can override each setting it uses, or choose **Weather default** to follow the defaults again.

- **City:** Type at least two letters in **Find a city**, or a name and its exact region or country after a comma: `London, Ontario`. Click the refresh arrow beside **City** (or **Retry** after no matches), then pick a result. Typing alone does not change the selection.
- **Coordinates:** Enter signed decimal latitude and longitude separated by a comma, e.g. `-33.9, 151.2`. They are rounded to two decimals, about a kilometre. Deckly stores these inputs as ordinary settings, not secrets.
- **Access:** Free, or your own Open-Meteo subscription with its API key. Deckly keeps the key in the system's secret store. It goes only to Open-Meteo's `customer-` servers.
- **Refresh every:** 15 minutes by default, 10 to 180. It applies to the whole plugin.
- **Local day:** Forecast offers only the days available for the selected location. Refresh the list after changing location. If a saved day is unavailable, the key shows Today without changing the saved setting.
- **Layout:** **Minimal** is text only. **Standard** (default) adds an icon. **Detailed** adds the value in the table above.
- **Background:** **Transparent** (default, also for errors) leaves the wallpaper visible. **Follow the weather** changes with the condition shown. **Custom colour** switches to dark lettering on a light colour.
- **When pressed:** Current Weather previews tomorrow's forecast; the others refresh. Where it makes sense, a key can instead step through the available days, switch °C and °F, or do nothing. Another view returns to normal ten seconds after the last press. A second press also closes the preview and the other unit. Refresh asks for new data and shows Deckly's success or failure mark. Within a minute of the last request it repeats that result without another one.

## Old data and failures

The last forecasts of up to 32 places are saved, so a start without a connection still has something to show. A key shows an age such as `3H OLD` when its forecast missed a refresh by 15 minutes, or was saved by an earlier run and not renewed yet. When a saved forecast runs out, after a week, the key shows `--`. The plugin keeps trying and recovers by itself.

A key without a forecast says why:

| Key | Meaning |
| --- | --- |
| `...` | The first answer is on its way |
| `OFFLINE` | No connection to Open-Meteo; next try within five minutes |
| `LIMIT` | Open-Meteo's request limit is reached; all requests wait as long as it asks |
| `API KEY` | The key is missing or refused. Shown even when there is an older forecast; the plugin never switches to free access by itself |
| `NO DATA` | Open-Meteo has a problem or gave no usable answer; next try within an hour |
| `NO LOC` | Check the city or coordinates |

## Requests and privacy

All keys of one place share one request per refresh interval. One place on a visible key all day costs 96 requests at 15 minutes, 144 at 10 and 8 at 180, plus manual refreshes and retries. Each counts as one call at Open-Meteo: eight variables over eight days. Places on no visible key cost nothing.

The plugin sends at most 20 requests a minute, two forecasts at a time, and one per place and minute by hand. An answer may take 10 seconds (4 for a search) and hold 64 KB (256 KB). Redirects are refused. After failures the wait doubles, with a random part.

Open-Meteo receives your IP address, the names you search for, the rounded coordinates of places on visible keys, and the plugin's name and version. The plugin never asks where you are. Its [terms](https://open-meteo.com/en/terms) describe what it logs.

Saved forecasts hold the places and Open-Meteo's answers, never the API key: `com.deckly.weather/forecasts.json` in `~/.cache` (or `$XDG_CACHE_HOME`) on Linux, `~/Library/Caches` on macOS and `%LOCALAPPDATA%` on Windows. Deleting the file is safe.

## Credits

- Weather data by [Open-Meteo.com](https://open-meteo.com/), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- Place names and coordinates by [GeoNames](https://www.geonames.org/), through Open-Meteo, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- Changes: values are rounded and converted, hours are grouped into the city's days, conditions are simplified, place names are shortened and written without accents on keys.

Every key that shows a forecast carries `OPEN-METEO`. The settings forms name the sources and licence with their addresses as text, because Deckly's forms have no links.

Deckly and this plugin are not made or endorsed by Open-Meteo or GeoNames.

## Before a public release

These questions are open. Nobody at Open-Meteo has approved this plugin.

- **Credit:** Open-Meteo asks for a link next to every display of its data. A key cannot hold a link. Whether the name on the key and addresses in the settings are enough, also on streams and recordings, is unanswered.
- **Free limits:** Free access is limited to fewer than 600 calls a minute, 5,000 an hour, 10,000 a day and 300,000 a month, by application and IP address. It is not stated whether all installations count together. If they do, about 100 places shown all day use it up.
- **Commercial use:** Free access is for non-commercial use. Whether a sponsored or monetized stream counts is not stated. The plugin cannot tell; the setting only says so.
- **Subscriptions:** Whether subscribers may use their key in a third-party program is not confirmed.

## Development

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

MIT · Weather 0.0.1 · `com.deckly.weather`
