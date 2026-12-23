# Catalina Express GTFS

Rust generator for a corrected Catalina Express GTFS feed. The output is published to the rolling GitHub Actions release at [catalina_express.zip](https://github.com/catenarytransit/catalina-express-schedule/releases/download/latest/catalina_express.zip).

## Run locally

```sh
curl --fail --location --output original.zip https://media.metro.net/GTFS/catalina_express.zip
cargo test --locked
cargo run --locked --release -- original.zip catalina_express.zip
```

The Metro archive (2017) is used for agency identity and to verify the legacy stop mapping. Its outdated trip records, unrestricted calendar, duplicate Two Harbors stops and straight-line shapes are replaced, rather than copied.

## Timetable and IDs

The [operator's published schedule](https://catalinaexpress.com/schedule-fares/) and its October 20, 2026–March 31, 2027 winter PDF are the source of departure times. All dates are in America/Los_Angeles local time. The November 26 Thursday exception is encoded in calendar_dates.txt.

The four named routes follow the operator's website:

- Long Beach / Avalon (`long_beach_avalon`)
- Dana Point / Avalon (`dana_point_avalon`)
- San Pedro / Avalon (`san_pedro_avalon`)
- San Pedro / Two Harbors (`san_pedro_two_harbors`)

San Pedro sailings with two island calls are single three-stop trips assigned to the route between their first and last stops. This avoids duplicate vehicle trips and preserves through journeys. Headsigns name the actual destination, adding “via Avalon” or “via Two Harbors” where appropriate. Only advertised mainland–island journeys are permitted; independent island-to-island bookings are not assumed.

The published durations are approximate (60, 75 or 90 minutes, plus 75 minutes for via trips). Arrival times and unlisted intermediate stops are estimates, using those durations, and are marked with timepoint=0; no unadvertised extra departures, holiday changes, fares, or reservation availability are inferred. Intermediate arrival and departure use the same minute where dwell time is unknown.

| GTFS stop_id | Original Metro stop_id | OSM source |
| --- | --- | --- |
| long_beach | 10006 | [node 597416305](https://www.openstreetmap.org/node/597416305) |
| san_pedro | 10005 | [way 124250536](https://www.openstreetmap.org/way/124250536) (terminal building vertex mean) |
| dana_point | 10007 | [node 597843980](https://www.openstreetmap.org/node/597843980) |
| avalon | 10004 | [node 1723517642](https://www.openstreetmap.org/node/1723517642) |
| two_harbors | 10002 and 10003 | [node 1723517667](https://www.openstreetmap.org/node/1723517667) |

Trip IDs use named routes, ordered stop IDs and departure times; shape IDs use ordered stop IDs; no season-dependent numeric IDs are used.

## Geometry attribution

Stop locations and ferry route geometry are derived from © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), licensed under the [Open Database License 1.0](https://opendatacommons.org/licenses/odbl/1-0/). The OSM-derived CSV data and OSM-derived stops and shapes in the GTFS are available under that license. The four original terminal points/building are from the supplied Overpass snapshot (2026-12-23); Two Harbors and route geometry are from OSM API map extracts on the same date.

`data/legs.csv` retains OSM way IDs: 46737576, 46788688, 160300230, 160300231 and 160300222. They describe approximate sailing paths, not real-time navigation. Reverse directions reverse the coordinates and via journeys concatenate the relevant legs.

## Updating schedules

Edit `data/sailings.csv`, `data/calendar.csv`, and `data/calendar_dates.csv` when the operator publishes the next effective timetable; update the regression test accordingly. Do not extend winter service past March 31 without confirming the new timetable. The workflow builds on main pushes and manual dispatch, validates the archive, uploads an Actions artifact, and publishes the stable release asset only while the timetable is unexpired. It does not scrape booking-only sailings or forecast future seasons.
