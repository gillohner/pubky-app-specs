//! Place links: the `parent` or `embed` a `maps` post is about.
//!
//! A place link is any reference, but two spellings carry a location this crate reads: a `geo:`
//! URI (RFC 5870) and an OpenStreetMap element URL. A `geo:` URI must be well formed, since a
//! reader takes its point and uncertainty from it; every other link only passes the reference
//! gate, as for any post.

use serde::Serialize;

/// The OpenStreetMap element URL prefix the reference writer uses.
const OSM_ELEMENT_PREFIX: &str = "https://www.openstreetmap.org/";

/// The default uncertainty, in metres, of a coarsened point.
pub const COARSE_UNCERTAINTY_METRES: u32 = 1000;

/// What a place link names, as far as this crate reads it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MapsPlaceLink {
    /// A `geo:` URI with WGS-84 coordinates. `uncertainty_m` is its `u` parameter: readers
    /// must treat the point as a circle of that radius, and as of unknown precision when it is
    /// absent.
    Geo {
        lat: f64,
        lon: f64,
        uncertainty_m: Option<f64>,
    },
    /// `https://www.openstreetmap.org/{node|way|relation}/{id}`.
    OsmElement { element: MapsOsmElement, id: u64 },
    /// Any other link: a pubky object, a web page, another map provider.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MapsOsmElement {
    Node,
    Way,
    Relation,
}

impl MapsPlaceLink {
    /// Classifies a stored link. Only a malformed `geo:` URI is an error; the reference gate
    /// has already checked the link's general form.
    pub fn parse(link: &str) -> Result<Self, String> {
        if let Some(path) = link.strip_prefix("geo:") {
            return parse_geo(path)
                .map_err(|why| format!("must be a geo URI as in RFC 5870 ({why}): {link}"));
        }
        if let Some(rest) = link.strip_prefix(OSM_ELEMENT_PREFIX) {
            if let Some(element) = parse_osm_element(rest) {
                return Ok(element);
            }
        }
        Ok(MapsPlaceLink::Other)
    }
}

/// The `geo:` URI of a point coarsened for publishing: rounded to two decimal places (about
/// 1 km) with `;u=1000`. Writers use it for `found` posts, since `/pub/` is world-readable.
/// Returns `None` for a point outside the WGS-84 ranges or not finite.
pub fn coarse_geo_uri(lat: f64, lon: f64) -> Option<String> {
    if !lat.is_finite() || !lon.is_finite() || lat.abs() > 90.0 || lon.abs() > 180.0 {
        return None;
    }
    let round = |v: f64| {
        let s = format!("{:.2}", (v * 100.0).round() / 100.0);
        // "-0.00" is a valid number but a second spelling of zero
        if s == "-0.00" {
            "0.00".to_string()
        } else {
            s
        }
    };
    Some(format!(
        "geo:{},{};u={COARSE_UNCERTAINTY_METRES}",
        round(lat),
        round(lon)
    ))
}

fn parse_osm_element(rest: &str) -> Option<MapsPlaceLink> {
    let (kind, id) = rest.split_once('/')?;
    let element = match kind {
        "node" => MapsOsmElement::Node,
        "way" => MapsOsmElement::Way,
        "relation" => MapsOsmElement::Relation,
        _ => return None,
    };
    // Decimal digits only, no leading zero: one spelling per element
    if id.is_empty() || id.starts_with('0') || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let id = id.parse().ok()?;
    Some(MapsPlaceLink::OsmElement { element, id })
}

/// `geo-path = coordinates p` of RFC 5870, section 3.3, with the coordinate reference system
/// limited to WGS-84 (the default), so the ranges can be checked.
fn parse_geo(path: &str) -> Result<MapsPlaceLink, &'static str> {
    let mut parts = path.split(';');
    let coordinates = parts.next().unwrap_or_default();
    let coords: Vec<&str> = coordinates.split(',').collect();
    if !(2..=3).contains(&coords.len()) {
        return Err("two or three coordinates");
    }
    let mut values = [0.0f64; 3];
    for (slot, c) in values.iter_mut().zip(&coords) {
        *slot = parse_num(c).ok_or("coordinates are decimal numbers")?;
    }
    let (lat, lon) = (values[0], values[1]);
    // On the decimal text, so a value that rounds to the bound in f64 is still refused
    if !within(coords[0], 90) {
        return Err("latitude between -90 and 90");
    }
    if !within(coords[1], 180) {
        return Err("longitude between -180 and 180");
    }

    let mut uncertainty_m = None;
    // `crs` may only come first, `u` only before any other parameter
    let mut seen_other = false;
    for (index, param) in parts.enumerate() {
        let (name, value) = match param.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (param, None),
        };
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err("parameter names are letters, digits and -");
        }
        if name.eq_ignore_ascii_case("crs") {
            if index != 0 {
                return Err("crs comes first");
            }
            match value {
                Some(v) if v.eq_ignore_ascii_case("wgs84") => {}
                _ => return Err("crs is wgs84"),
            }
        } else if name.eq_ignore_ascii_case("u") {
            if seen_other || uncertainty_m.is_some() {
                return Err("u comes once, before other parameters");
            }
            let u = value
                .filter(|v| !v.starts_with('-'))
                .and_then(parse_num)
                .ok_or("u is a non-negative number of metres")?;
            uncertainty_m = Some(u);
        } else {
            seen_other = true;
            match value {
                None => {}
                Some(v) if !v.is_empty() && is_param_value(v) => {}
                Some(_) => return Err("parameter values are not empty and URI-safe"),
            }
        }
    }
    Ok(MapsPlaceLink::Geo {
        lat,
        lon,
        uncertainty_m,
    })
}

/// Whether the decimal `num` is within `-bound..=bound`, read on its text.
fn within(num: &str, bound: u32) -> bool {
    let unsigned = num.strip_prefix('-').unwrap_or(num);
    let (int, frac) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let int = int.trim_start_matches('0');
    // More digits than the bound has is out of range whatever they are
    if int.len() > bound.to_string().len() {
        return false;
    }
    match int.parse::<u32>().unwrap_or(0).cmp(&bound) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Equal => frac.bytes().all(|b| b == b'0'),
        std::cmp::Ordering::Greater => false,
    }
}

/// `num = [ "-" ] 1*DIGIT [ "." 1*DIGIT ]`, finite as an f64.
fn parse_num(s: &str) -> Option<f64> {
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match unsigned.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (unsigned, None),
    };
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if !digits(int) || frac.is_some_and(|f| !digits(f)) {
        return None;
    }
    s.parse().ok().filter(|v: &f64| v.is_finite())
}

/// `pvalue = 1*paramchar`: unreserved, `[ ] : & + $`, or a percent-encoded octet.
fn is_param_value(v: &str) -> bool {
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                if i + 2 >= b.len()
                    || !(b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit())
                {
                    return false;
                }
                i += 3;
            }
            c if c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    b'-' | b'.' | b'_' | b'~' | b'[' | b']' | b':' | b'&' | b'+' | b'$'
                ) =>
            {
                i += 1
            }
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo(lat: f64, lon: f64, u: Option<f64>) -> MapsPlaceLink {
        MapsPlaceLink::Geo {
            lat,
            lon,
            uncertainty_m: u,
        }
    }

    #[test]
    fn geo_uris_of_rfc_5870_parse() {
        for (link, want) in [
            ("geo:47.37,8.54", geo(47.37, 8.54, None)),
            ("geo:47.37,8.54;u=1000", geo(47.37, 8.54, Some(1000.0))),
            ("geo:-33.9,18.4,12", geo(-33.9, 18.4, None)),
            ("geo:47,8;crs=wgs84;u=35.5", geo(47.0, 8.0, Some(35.5))),
            ("geo:47,8;CRS=WGS84;U=10", geo(47.0, 8.0, Some(10.0))),
            ("geo:90,180;u=0;name=a%20b", geo(90.0, 180.0, Some(0.0))),
            ("geo:0,0;flag", geo(0.0, 0.0, None)),
            ("geo:-90.000,-180.0", geo(-90.0, -180.0, None)),
            ("geo:0090,0", geo(90.0, 0.0, None)),
        ] {
            assert_eq!(MapsPlaceLink::parse(link).unwrap(), want, "{link}");
        }
    }

    #[test]
    fn malformed_geo_uris_are_refused() {
        for link in [
            "geo:",
            "geo:47.37",
            "geo:1,2,3,4",
            "geo:91,0",
            "geo:0,180.5",
            "geo:+1,2",
            "geo:1.,2",
            "geo:.5,2",
            "geo:1e3,2",
            "geo:0,0?q=cafe",
            "geo:0,0;u=-1",
            "geo:0,0;u=",
            "geo:0,0;u",
            "geo:0,0;u=1;u=2",
            "geo:0,0;a=b;u=1",
            "geo:0,0;u=1;crs=wgs84",
            "geo:0,0;crs=utm",
            "geo:0,0;=x",
            "geo:0,0;a=",
            "geo:0,0;a=%2",
            "geo:0,0;a=%zz",
            "geo:0,0;a=b c",
            "geo:0,0;a_b=1",
            "geo:nan,0",
            "geo:90.0000000000000000001,0",
            "geo:-90.1,0",
            "geo:0,180.00000000000000001",
            "geo:0,0180.5",
            "geo:0001,0;u=1e2",
        ] {
            let e = MapsPlaceLink::parse(link).unwrap_err();
            assert!(e.contains("RFC 5870"), "{link}: {e}");
        }
    }

    #[test]
    fn numbers_beyond_f64_are_refused() {
        let nines = "9".repeat(400);
        for link in [format!("geo:0,0;u={nines}"), format!("geo:0,0,{nines}")] {
            let e = MapsPlaceLink::parse(&link).unwrap_err();
            assert!(e.contains("RFC 5870"), "{e}");
        }
    }

    #[test]
    fn osm_element_links_are_recognized_and_others_are_other() {
        assert_eq!(
            MapsPlaceLink::parse("https://www.openstreetmap.org/relation/123").unwrap(),
            MapsPlaceLink::OsmElement {
                element: MapsOsmElement::Relation,
                id: 123
            }
        );
        assert_eq!(
            MapsPlaceLink::parse("https://www.openstreetmap.org/node/1").unwrap(),
            MapsPlaceLink::OsmElement {
                element: MapsOsmElement::Node,
                id: 1
            }
        );
        for other in [
            "https://www.openstreetmap.org/way/0123",
            "https://www.openstreetmap.org/way/12#map=1/2/3",
            "https://www.openstreetmap.org/changeset/12",
            "https://openstreetmap.org/node/12",
            "https://maps.example/place/1",
            "pubky://operrr8wsbpr3ue9d4qj41ge1kcc6r7fdiy6o3ugjrrhi4y77rdo/pub/social/v1/posts/0032SSN7Q4EVG",
            "geohash:u0qj",
        ] {
            assert_eq!(MapsPlaceLink::parse(other).unwrap(), MapsPlaceLink::Other, "{other}");
        }
    }

    #[test]
    fn coarse_points_round_to_about_a_kilometre() {
        assert_eq!(
            coarse_geo_uri(47.376_887, 8.541_694).as_deref(),
            Some("geo:47.38,8.54;u=1000")
        );
        assert_eq!(
            coarse_geo_uri(-0.001, -179.999).as_deref(),
            Some("geo:0.00,-180.00;u=1000")
        );
        assert_eq!(coarse_geo_uri(91.0, 0.0), None);
        assert_eq!(coarse_geo_uri(f64::NAN, 0.0), None);
        let link = coarse_geo_uri(12.3456, 65.4321).unwrap();
        assert_eq!(
            MapsPlaceLink::parse(&link).unwrap(),
            geo(12.35, 65.43, Some(1000.0))
        );
    }
}
