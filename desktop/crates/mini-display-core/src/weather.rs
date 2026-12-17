//! Typed city lookups use Open-Meteo. Only the chosen name is sent to geocoding.
use std::time::Duration;
/// A coarse location with a human-readable name and coordinates in hundredths of a degree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// City and region shown for confirmation.
    pub label: String,
    /// Latitude and longitude.
    pub point: (i32, i32),
}
fn places(body: &str) -> Vec<Place> {
    let Ok(data) = serde_json::from_str::<serde_json::Value>(body) else { return vec![] };
    data["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let (lat, lon) = (p["latitude"].as_f64()?, p["longitude"].as_f64()?);
            if lat.abs() > 90. || lon.abs() > 180. {
                return None;
            }
            let name = p["name"].as_str()?;
            let label = [Some(name), p["admin1"].as_str(), p["country_code"].as_str()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
            if label.contains(['#', '\r', '\n']) {
                return None;
            }
            Some(Place { label, point: ((lat * 100.).round() as i32, (lon * 100.).round() as i32) })
        })
        .take(4)
        .collect()
}
/// Resolve at most four candidates off the UI thread. Never select a city automatically.
pub fn lookup(city: &str) -> Result<Vec<Place>, String> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).max_redirects(0).build().into();
    let text = agent
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query("name", city)
        .query("count", "4")
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(65536).read_to_string())
        .map_err(|_| "Couldn’t look up that city. Check your connection.".to_owned())?;
    let results = places(&text);
    if results.is_empty() {
        Err("No city found. Try a nearby town.".into())
    } else {
        Ok(results)
    }
}
#[test]
fn validate_before_rounding() {
    let p = places(
        r#"{"results":[{"name":"Clifton","latitude":40.8584,"longitude":-74.1638},{"name":"bad","latitude":91,"longitude":0},{"latitude":10}]}"#,
    );
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].point, (4086, -7416));
}
