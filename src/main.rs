use csv::{Reader, StringRecord, Writer};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs::File,
    io::{Read, Write},
    path::Path,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Feed = BTreeMap<String, Vec<u8>>;
const STOPS: &str = include_str!("../data/stops.csv");
const LEGS: &str = include_str!("../data/legs.csv");
const SAILINGS: &str = include_str!("../data/sailings.csv");
const CALENDAR: &str = include_str!("../data/calendar.csv");
const EXCEPTIONS: &str = include_str!("../data/calendar_dates.csv");

fn rows(data: &str) -> Result<Vec<StringRecord>> {
    Ok(Reader::from_reader(data.as_bytes())
        .records()
        .collect::<std::result::Result<_, _>>()?)
}

fn csv(header: &[&str], rows: impl IntoIterator<Item = Vec<String>>) -> Result<Vec<u8>> {
    let mut w = Writer::from_writer(Vec::new());
    w.write_record(header)?;
    for row in rows {
        w.write_record(row)?;
    }
    Ok(w.into_inner()?)
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| v.to_string()).collect()
}

fn read_entry<R: Read + std::io::Seek>(zip: &mut ZipArchive<R>, name: &str) -> Result<String> {
    let mut contents = String::new();
    zip.by_name(name)?.read_to_string(&mut contents)?;
    Ok(contents)
}

fn source_metadata(path: &Path) -> Result<String> {
    let mut zip = ZipArchive::new(File::open(path)?)?;
    let agency = rows(&read_entry(&mut zip, "agency.txt")?)?;
    if agency.len() != 1
        || agency[0].get(1) != Some("Catalina Express")
        || agency[0].get(3) != Some("America/Los_Angeles")
    {
        return Err("unexpected upstream agency".into());
    }
    let stops = rows(&read_entry(&mut zip, "stops.txt")?)?;
    let actual: BTreeSet<_> = stops.iter().filter_map(|r| r.get(0)).collect();
    let expected = BTreeSet::from(["10002", "10003", "10004", "10005", "10006", "10007"]);
    if actual != expected {
        return Err("upstream stop IDs changed; review the mapping before publishing".into());
    }
    Ok(agency[0][0].to_owned())
}

fn time_minutes(s: &str) -> Result<u32> {
    let (h, m) = s.split_once(':').ok_or("invalid time")?;
    let (h, m): (u32, u32) = (h.parse()?, m.parse()?);
    if h > 23 || m > 59 {
        return Err("invalid departure time".into());
    }
    Ok(h * 60 + m)
}

fn generate(agency_id: &str) -> Result<Feed> {
    let mut feed = Feed::new();
    let stops = rows(STOPS)?;
    let stop_map: BTreeMap<_, _> = stops.iter().map(|r| (&r[0], r)).collect();
    let stop_names = BTreeMap::from([
        ("LB", "Long Beach"),
        ("SP", "San Pedro"),
        ("DP", "Dana Point"),
        ("AV", "Avalon"),
        ("TH", "Two Harbors"),
    ]);
    let route_defs = [
        ("long_beach_avalon", "Long Beach / Avalon"),
        ("dana_point_avalon", "Dana Point / Avalon"),
        ("san_pedro_avalon", "San Pedro / Avalon"),
        ("san_pedro_two_harbors", "San Pedro / Two Harbors"),
    ];
    feed.insert(
        "agency.txt".into(),
        csv(
            &[
                "agency_id",
                "agency_name",
                "agency_url",
                "agency_timezone",
                "agency_lang",
            ],
            [strings(&[
                agency_id,
                "Catalina Express",
                "https://catalinaexpress.com/",
                "America/Los_Angeles",
                "en",
            ])],
        )?,
    );
    feed.insert(
        "stops.txt".into(),
        csv(
            &["stop_id", "stop_name", "stop_lat", "stop_lon"],
            stops.iter().map(|r| strings(&[&r[1], &r[2], &r[3], &r[4]])),
        )?,
    );
    feed.insert(
        "routes.txt".into(),
        csv(
            &[
                "route_id",
                "agency_id",
                "route_short_name",
                "route_long_name",
                "route_type",
                "route_url",
            ],
            route_defs.iter().map(|(id, name)| {
                strings(&[
                    id,
                    agency_id,
                    "",
                    name,
                    "4",
                    "https://catalinaexpress.com/schedule-fares/",
                ])
            }),
        )?,
    );
    feed.insert("calendar.txt".into(), CALENDAR.as_bytes().to_vec());
    feed.insert("calendar_dates.txt".into(), EXCEPTIONS.as_bytes().to_vec());
    let calendar = rows(CALENDAR)?;
    let services: BTreeSet<_> = calendar.iter().map(|r| &r[0]).collect();

    let mut legs: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
    for r in rows(LEGS)? {
        legs.entry((r[0].into(), r[1].into()))
            .or_default()
            .push((r[4].into(), r[5].into()));
    }
    let mut trips = Vec::new();
    let mut stop_times = Vec::new();
    let mut shapes = Vec::new();
    let mut seen_trips = BTreeSet::new();
    let mut seen_shapes = BTreeSet::new();

    for r in rows(SAILINGS)? {
        let (route, direction, service) = (&r[0], &r[1], &r[2]);
        let codes: Vec<_> = r[3].split('|').collect();
        let times: Vec<_> = r[4].split('|').collect();
        if codes.len() < 2
            || codes.len() != times.len()
            || !services.contains(service)
            || !route_defs.iter().any(|(id, _)| *id == route)
            || !["0", "1"].contains(&direction)
        {
            return Err(format!("invalid sailing: {r:?}").into());
        }
        let mins = times
            .iter()
            .map(|t| time_minutes(t))
            .collect::<Result<Vec<_>>>()?;
        if mins.windows(2).any(|p| p[0] >= p[1]) {
            return Err("non-increasing sailing times".into());
        }
        for code in &codes {
            if !stop_map.contains_key(code) {
                return Err(format!("unknown stop: {code}").into());
            }
        }
        let shape = codes
            .iter()
            .map(|code| &stop_map[code][1])
            .collect::<Vec<_>>()
            .join("-");
        let trip = format!("{route}-{shape}-{}", times[0].replace(':', ""));
        if !seen_trips.insert(trip.clone()) {
            return Err(format!("duplicate trip: {trip}").into());
        }
        let destination = stop_names[codes[codes.len() - 1]];
        let headsign = if codes.len() == 3 {
            format!("{destination} via {}", stop_names[codes[1]])
        } else {
            destination.to_owned()
        };
        trips.push(strings(&[
            route, service, &trip, &headsign, direction, &shape,
        ]));
        for (i, (code, t)) in codes.iter().zip(times.iter()).enumerate() {
            let last = i + 1 == codes.len();
            // Intermediate island calls: only mainland journeys are advertised.
            let pickup = if last || (i > 0 && direction == "0") {
                "1"
            } else {
                "0"
            };
            let dropoff = if i == 0 || (!last && direction == "1") {
                "1"
            } else {
                "0"
            };
            let time = format!("{t}:00");
            // Origin departures and listed intermediate departures are published;
            // other arrival/stop times are inferred from stated journey durations.
            let exact = if i == 0 || (direction == "1" && !last) {
                "1"
            } else {
                "0"
            };
            stop_times.push(strings(&[
                &trip,
                &time,
                &time,
                &stop_map[code][1],
                &(i + 1).to_string(),
                pickup,
                dropoff,
                exact,
                if i == 0 { &headsign } else { destination },
            ]));
        }
        if seen_shapes.insert(shape.clone()) {
            let mut points = Vec::new();
            for pair in codes.windows(2) {
                let key = (pair[0].to_owned(), pair[1].to_owned());
                let reverse = (key.1.clone(), key.0.clone());
                let segment = if let Some(p) = legs.get(&key) {
                    p.clone()
                } else {
                    legs.get(&reverse)
                        .ok_or_else(|| format!("missing OSM leg {}–{}", key.0, key.1))?
                        .iter()
                        .rev()
                        .cloned()
                        .collect()
                };
                points.extend(segment);
            }
            points.dedup();
            for (i, (lat, lon)) in points.iter().enumerate() {
                shapes.push(strings(&[&shape, lat, lon, &(i + 1).to_string()]));
            }
        }
    }
    feed.insert(
        "trips.txt".into(),
        csv(
            &[
                "route_id",
                "service_id",
                "trip_id",
                "trip_headsign",
                "direction_id",
                "shape_id",
            ],
            trips,
        )?,
    );
    feed.insert(
        "stop_times.txt".into(),
        csv(
            &[
                "trip_id",
                "arrival_time",
                "departure_time",
                "stop_id",
                "stop_sequence",
                "pickup_type",
                "drop_off_type",
                "timepoint",
                "stop_headsign",
            ],
            stop_times,
        )?,
    );
    feed.insert(
        "shapes.txt".into(),
        csv(
            &[
                "shape_id",
                "shape_pt_lat",
                "shape_pt_lon",
                "shape_pt_sequence",
            ],
            shapes,
        )?,
    );
    let start = calendar
        .iter()
        .map(|r| &r[8])
        .min()
        .ok_or("missing calendar")?;
    let end = calendar
        .iter()
        .map(|r| &r[9])
        .max()
        .ok_or("missing calendar")?;
    feed.insert(
        "feed_info.txt".into(),
        csv(
            &[
                "feed_publisher_name",
                "feed_publisher_url",
                "feed_lang",
                "feed_start_date",
                "feed_end_date",
                "feed_version",
            ],
            [strings(&[
                "Catenary Transit Initiatives",
                "https://catenarymaps.org/",
                "en",
                start,
                end,
                &format!("{start}-{end}"),
            ])],
        )?,
    );
    feed.insert(
        "attributions.txt".into(),
        csv(
            &[
                "attribution_id",
                "organization_name",
                "is_producer",
                "attribution_url",
            ],
            [
                strings(&[
                    "catenary",
                    "Catenary Transit Initiatives",
                    "1",
                    "https://catenarymaps.org/",
                ]),
                strings(&[
                    "osm",
                    "OpenStreetMap contributors (geometry; ODbL 1.0)",
                    "1",
                    "https://www.openstreetmap.org/copyright",
                ]),
            ],
        )?,
    );
    Ok(feed)
}

fn write_zip(feed: Feed, output: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(output)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in feed {
        zip.start_file(name, options)?;
        zip.write_all(&data)?;
    }
    zip.finish()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: catalina-express-schedule ORIGINAL.zip OUTPUT.zip".into());
    }
    let agency_id = source_metadata(Path::new(&args[0]))?;
    let feed = generate(&agency_id)?;
    write_zip(feed, Path::new(&args[1]))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winter_feed() -> Result<()> {
        let feed = generate("67")?;
        let read =
            |name: &str| -> Result<Vec<StringRecord>> { rows(std::str::from_utf8(&feed[name])?) };
        assert_eq!(read("stops.txt")?.len(), 5);
        assert_eq!(read("routes.txt")?.len(), 4);
        let trips = read("trips.txt")?;
        assert_eq!(trips.len(), 18);
        let times = read("stop_times.txt")?;
        assert_eq!(times.len(), 40);
        let stop_ids: BTreeSet<_> = read("stops.txt")?.iter().map(|r| r[0].to_owned()).collect();
        assert_eq!(
            stop_ids,
            [
                "long_beach",
                "san_pedro",
                "dana_point",
                "avalon",
                "two_harbors"
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        );
        assert!(times.iter().all(|r| stop_ids.contains(&r[3])));
        let routes: BTreeSet<_> = read("routes.txt")?
            .iter()
            .map(|r| r[0].to_owned())
            .collect();
        assert!(trips.iter().all(|r| routes.contains(&r[0])));
        assert_eq!(times.iter().filter(|r| &r[3] == "two_harbors").count(), 4);
        assert_eq!(
            read("calendar_dates.txt")?[0],
            StringRecord::from(vec!["except_tue_thu", "20261126", "1"])
        );
        let sp = times
            .iter()
            .filter(|r| &r[0] == "san_pedro_two_harbors-san_pedro-avalon-two_harbors-0845")
            .collect::<Vec<_>>();
        assert_eq!(sp.len(), 3);
        assert_eq!(&sp[1][1], "10:00:00");
        assert_eq!(&sp[1][5], "1");
        let sp_return = times
            .iter()
            .filter(|r| &r[0] == "san_pedro_two_harbors-two_harbors-avalon-san_pedro-1645")
            .collect::<Vec<_>>();
        assert_eq!(&sp_return[1][1], "18:00:00");
        assert_eq!(&sp_return[1][6], "1");
        let shapes: BTreeSet<_> = read("shapes.txt")?
            .iter()
            .map(|r| r[0].to_string())
            .collect();
        assert!(trips.iter().all(|r| shapes.contains(&r[5])));
        Ok(())
    }
}
