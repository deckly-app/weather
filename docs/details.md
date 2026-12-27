# Weather in detail

The short version is the [README](../README.md).

## Actions

| Action | Shows | Detailed adds |
| --- | --- | --- |
| Current Weather | Condition and temperature for the hour running now | Wind speed |
| Forecast | ↑ highest and ↓ lowest temperature of one local day, today to six days ahead when available | Highest hourly chance of rain or snow across the whole local day |
| Temperature | Temperature for the hour running now | Today's ↑ highest and ↓ lowest |
| Rain Probability | Highest hourly chance of rain or snow in the rest of today, or only in this hour (**This hour**) | When that hour starts, or when this one ends |
| Wind | Speed for the hour running now | Where the wind blows from |
| Humidity | Relative humidity for the hour running now | Today's ↑ highest and ↓ lowest |
| Sunrise & Sunset | ↑ sunrise and ↓ sunset today | Time between them |

Days, dates and clock times are the city's own, whatever time zone the computer uses. For another day, Rain and Wind show the highest hour and Humidity the average. On the Rain Probability key, **Rest of today** counts only the hours left until midnight in the city.

`–` means there is no reading; it is never shown as zero. If a day is missing hourly records, daily weather summaries show `–` rather than use a partial day. `Polar night` means the sun does not rise, `Polar day` that it does not set.

Everything is a forecast by weather models, also the values for now: they are for the hour running now, not measured at a station. Conditions are simplified to sun (a moon at night), cloud, rain and snow; fog shows as cloud, thunderstorms and freezing rain as rain.

## Settings

**Plugins → Weather → Settings** holds the defaults: city, temperature (°C or °F), wind speed (km/h or mph), clock (24 or 12 hours), access to Open-Meteo and the refresh interval. Set the city first: until then the keys show `No city`. The rest starts with Celsius, km/h and 24 hours. A key follows them, or has its own place under **Place** and its own units under **Units**. The first line of a key says its city when it has its own, or always in the **Detailed** layout.

- **City:** Type a name, with its region or country if you like: `London Ontario`. Pick a result with the mouse, or with the arrow keys and Enter. Leaving the field without picking keeps the city.
- **Advanced → Place → Coordinates:** Enter signed decimal latitude and longitude separated by a comma, e.g. `-33.9, 151.2`. They are rounded to two decimals, about a kilometre. Deckly stores these inputs as ordinary settings, not secrets.
- **Advanced → Open-Meteo access:** Free, or your own Open-Meteo subscription with its API key. Deckly keeps the key in the system's secret store. It goes only to Open-Meteo's `customer-` servers.
- **Advanced → Refresh every:** 15 minutes by default, 10 to 180. It applies to the whole plugin.
- **Day:** Forecast offers only the days available for the selected place. If a saved day is unavailable, the key shows Today without changing the saved setting.
- **Layout:** **Minimal** is text only. **Standard** (default) adds an icon. **Detailed** adds the value in the table above.
- **Background:** **Transparent** (default, also for errors) leaves the wallpaper visible. **Follow the weather** changes with the condition shown. **Custom colour** switches to dark lettering on a light colour.
- **When pressed:** Current Weather previews tomorrow's forecast; the others refresh. Where it makes sense, a key can instead step through the available days, switch °C and °F, or do nothing. Another view returns to normal ten seconds after the last press. A second press also closes the preview and the other unit. Refresh asks for new data and shows Deckly's success or failure mark. Within a minute of the last request it repeats that result without another one.

## Old data and failures

The last forecasts of up to 32 places are saved, so a start without a connection still has something to show. A key shows an age such as `3 h old` when its forecast missed a refresh by 15 minutes. When a saved forecast runs out, after a week, the key shows `–`. The plugin keeps trying and recovers by itself.

A key without a forecast says why:

| Key | Meaning |
| --- | --- |
| `…` | The first answer is on its way |
| `Offline` | No connection to Open-Meteo; next try within five minutes |
| `Limit` | Open-Meteo's request limit is reached; all requests wait as long as it asks |
| `API key` | The key is missing or refused. Shown even when there is an older forecast; the plugin never switches to free access by itself |
| `No data` | Open-Meteo has a problem or gave no usable answer; next try within an hour |
| `No city` | Set your city in the plugin's settings, or check the coordinates |

## Requests and privacy

All keys of one place share one request per refresh interval. One place on a visible key all day costs 96 requests at 15 minutes, 144 at 10 and 8 at 180, plus manual refreshes and retries. Each counts as one call at Open-Meteo: eight variables over eight days. Places on no visible key cost nothing.

The plugin sends at most 20 forecast requests a minute, or 60 while you search for a city, two forecasts at a time, and one per place and minute by hand. An answer may take 10 seconds (4 for a search) and hold 64 KB (256 KB). Redirects are refused. After failures the wait doubles, with a random part.

Open-Meteo receives your IP address, the names you search for, the rounded coordinates of places on visible keys, and the plugin's name and version. The plugin never asks where you are. Its [terms](https://open-meteo.com/en/terms) describe what it logs.

Saved forecasts hold the places and Open-Meteo's answers, never the API key: `com.deckly.weather/forecasts.json` in `~/.cache` (or `$XDG_CACHE_HOME`) on Linux, `~/Library/Caches` on macOS and `%LOCALAPPDATA%` on Windows. Deleting the file is safe.

## Credits

- Weather data by [Open-Meteo.com](https://open-meteo.com/), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- Place names and coordinates by [GeoNames](https://www.geonames.org/), through Open-Meteo, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- Changes: values are rounded and converted, hours are grouped into the city's days, conditions are simplified, long place names are shortened on keys.

The README, the Marketplace page and **Credits** in the settings name the sources and the licence with their addresses. Keys do not: there is no room for a link on them.

Deckly and this plugin are not made or endorsed by Open-Meteo or GeoNames.

## Open-Meteo's terms

- **Free access** needs no account and is for non-commercial use, with fewer than 600 calls a minute, 5,000 an hour, 10,000 a day and 300,000 a month. Its terms count by application and IP address and do not say whether all installations count together. When the limit is reached, keys show `Limit` and keep the last forecast.
- **Commercial use**, such as a sponsored or monetized stream, needs your own subscription: choose it under **Access** and enter its key.
- **Credit:** Open-Meteo asks for a link next to its data. A key cannot hold one, so the settings, the README and the Marketplace page carry the addresses.
