//! Wetter über Open-Meteo (kostenlos, ohne Key): Geocoding, aktuelle Werte und Vorhersage mit Tipps.

use super::{Outcome, Tool, ToolCtx};
use crate::network::ResponseExt;
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct GetWeather;

#[async_trait]
impl Tool for GetWeather {
    fn name(&self) -> &'static str {
        "get_weather"
    }
    fn description(&self) -> &'static str {
        "Wetter für eine Stadt: jetzt, heute (Höchst- und Tiefstwert, Regenrisiko) mit Tipps wie Schirm oder Jacke, \
         auf Wunsch die nächsten Tage (days, bis 7). Ohne Stadt gilt die Heimatstadt."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "city": { "type": "string", "description": "Stadt, leer = Heimatstadt" },
                "days": { "type": "integer", "description": "Vorhersage für so viele Tage ab heute, 1 bis 7 (Standard 1)" }
            }
        })
    }
    fn label(&self, args: &Value) -> String {
        let city = args["city"].as_str().unwrap_or("").trim();
        if city.is_empty() {
            "Wetter".into()
        } else {
            format!("Wetter: {city}")
        }
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let city = args["city"].as_str().unwrap_or("").trim().to_string();
        let days = args["days"].as_i64().unwrap_or(1).clamp(1, 7) as usize;
        let report = fetch(ctx, &city, days).await?;
        Ok(Outcome::text(report.summary).with_panel(
            "weather",
            &format!("Wetter — {}", report.city),
            report.panel,
        ))
    }
}

/// Wetterbericht: Text fürs Modell und Daten fürs Panel.
pub struct Report {
    pub city: String,
    pub summary: String,
    pub panel: Value,
}

/// Ein Tag der Vorhersage.
#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    pub date: String,
    pub code: i64,
    pub max: f64,
    pub min: f64,
    /// Höchste Regenwahrscheinlichkeit des Tages in Prozent.
    pub rain_chance: f64,
    /// Niederschlag in Millimetern.
    pub rain: f64,
    pub uv: f64,
    pub wind: f64,
}

/// Kurze Tipps für den Tag: Schirm, Jacke, Sonnencreme, Glätte, Wind.
pub fn advice(day: &Day) -> Vec<&'static str> {
    let mut tips = Vec::new();
    let snow = matches!(day.code, 71..=77 | 85 | 86);
    if snow {
        tips.push("Schnee möglich: warm anziehen, Zeit für den Weg einplanen");
    } else if day.rain_chance >= 50.0 || day.rain >= 1.0 {
        tips.push("Regenschirm mitnehmen");
    } else if day.rain_chance >= 30.0 {
        tips.push("Schirm einpacken schadet nicht");
    }
    if day.min <= 0.0 && !snow {
        tips.push("Frost: Achtung, glatt");
    }
    if day.max < 8.0 {
        tips.push("Warme Jacke");
    } else if day.max < 15.0 {
        tips.push("Jacke mitnehmen");
    }
    if day.max >= 30.0 {
        tips.push("Heiß: viel trinken");
    }
    if day.uv >= 6.0 {
        tips.push("Sonnencreme");
    }
    if day.wind >= 50.0 {
        tips.push("Starker Wind");
    }
    if matches!(day.code, 95..=99) {
        tips.push("Gewitter möglich");
    }
    tips
}

fn number(value: &Value, key: &str, index: usize) -> f64 {
    value[key][index].as_f64().unwrap_or(0.0)
}

/// Liest die Tagesvorhersage aus der Antwort von Open-Meteo.
pub fn days_from(daily: &Value) -> Vec<Day> {
    let dates = daily["time"].as_array().cloned().unwrap_or_default();
    dates
        .iter()
        .enumerate()
        .filter_map(|(i, date)| {
            Some(Day {
                date: date.as_str()?.to_string(),
                code: daily["weather_code"][i].as_i64().unwrap_or(-1),
                max: daily["temperature_2m_max"][i].as_f64()?,
                min: daily["temperature_2m_min"][i].as_f64()?,
                rain_chance: number(daily, "precipitation_probability_max", i),
                rain: number(daily, "precipitation_sum", i),
                uv: number(daily, "uv_index_max", i),
                wind: number(daily, "wind_speed_10m_max", i),
            })
        })
        .collect()
}

/// Wochentag eines Datums „JJJJ-MM-TT“, z. B. „Mi.“.
fn weekday(date: &str) -> String {
    use chrono::Datelike;
    const DAYS: [&str; 7] = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| DAYS[d.weekday().num_days_from_monday() as usize].to_string())
        .unwrap_or_default()
}

/// Wetter jetzt und für `days` Tage ab heute. `city` leer = Heimatstadt.
pub async fn fetch(ctx: &ToolCtx, city: &str, days: usize) -> Result<Report> {
    let city = if city.trim().is_empty() {
        ctx.city.clone()
    } else {
        city.trim().to_string()
    };
    if city.is_empty() {
        bail!("Keine Stadt angegeben und keine Heimatstadt gesetzt.");
    }

    // 1) Stadt -> Koordinaten
    let geo: Value = ctx
        .http
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[("name", city.as_str()), ("count", "1"), ("language", "de")])
        .send()
        .await?
        .error_for_status()?
        .bounded_json()
        .await?;
    let place = geo["results"]
        .get(0)
        .ok_or_else(|| anyhow!("Stadt nicht gefunden: {city}"))?;
    let lat = place["latitude"]
        .as_f64()
        .ok_or_else(|| anyhow!("Breitengrad fehlt"))?;
    let lon = place["longitude"]
        .as_f64()
        .ok_or_else(|| anyhow!("Längengrad fehlt"))?;
    let name = place["name"].as_str().unwrap_or(&city).to_string();
    let country = place["country"].as_str().unwrap_or("").to_string();

    // 2) Jetzt und die nächsten Tage
    let wx: Value = ctx
        .http
        .get("https://api.open-meteo.com/v1/forecast")
        .query(&[
            ("latitude", lat.to_string()),
            ("longitude", lon.to_string()),
            ("current", "temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m".to_string()),
            ("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,precipitation_sum,uv_index_max,wind_speed_10m_max".to_string()),
            ("forecast_days", days.max(1).to_string()),
            ("timezone", "auto".to_string()),
        ])
        .send()
        .await?
        .error_for_status()?
        .bounded_json()
        .await?;

    let cur = &wx["current"];
    let temp = cur["temperature_2m"]
        .as_f64()
        .ok_or_else(|| anyhow!("Temperatur fehlt"))?;
    let feels = cur["apparent_temperature"].as_f64().unwrap_or(temp);
    let wind = cur["wind_speed_10m"].as_f64().unwrap_or(0.0);
    let humidity = cur["relative_humidity_2m"].as_f64().unwrap_or(0.0);
    let code = cur["weather_code"].as_i64().unwrap_or(-1);
    let desc = weather_text(code);

    let forecast = days_from(&wx["daily"]);
    let mut summary =
        format!("{name}: jetzt {temp:.0} °C, {desc}, gefühlt {feels:.0} °C, Wind {wind:.0} km/h.");
    let mut tips: Vec<&str> = Vec::new();
    if let Some(today) = forecast.first() {
        tips = advice(today);
        summary.push_str(&format!(
            " Heute {:.0} bis {:.0} °C, Regenrisiko {:.0} %.",
            today.min, today.max, today.rain_chance
        ));
        if !tips.is_empty() {
            summary.push_str(&format!(" Tipp: {}.", tips.join(", ")));
        }
    }
    for day in forecast.iter().skip(1) {
        summary.push_str(&format!(
            "\n{} {}: {}, {:.0} bis {:.0} °C, Regenrisiko {:.0} %.",
            weekday(&day.date),
            day.date,
            weather_text(day.code),
            day.min,
            day.max,
            day.rain_chance
        ));
    }
    let panel = json!({
        "city": name, "country": country, "lat": lat, "lon": lon,
        "temp": temp, "feels": feels, "wind": wind, "humidity": humidity,
        "code": code, "desc": desc, "icon": weather_icon(code),
        "tips": tips,
        "days": forecast.iter().map(|d| json!({
            "date": d.date, "weekday": weekday(&d.date), "icon": weather_icon(d.code),
            "max": d.max, "min": d.min, "rain_chance": d.rain_chance
        })).collect::<Vec<_>>(),
    });
    Ok(Report {
        city: name,
        summary,
        panel,
    })
}

/// WMO-Wettercode -> deutscher Text.
pub fn weather_text(code: i64) -> &'static str {
    match code {
        0 => "klar",
        1 => "überwiegend klar",
        2 => "teils bewölkt",
        3 => "bedeckt",
        45 | 48 => "Nebel",
        51 | 53 | 55 => "Nieselregen",
        56 | 57 => "gefrierender Niesel",
        61 | 63 | 65 => "Regen",
        66 | 67 => "gefrierender Regen",
        71 | 73 | 75 => "Schneefall",
        77 => "Schneegriesel",
        80..=82 => "Regenschauer",
        85 | 86 => "Schneeschauer",
        95 => "Gewitter",
        96 | 99 => "Gewitter mit Hagel",
        _ => "unbekannt",
    }
}

/// Grobes Emoji-Symbol für das Panel.
pub fn weather_icon(code: i64) -> &'static str {
    match code {
        0 | 1 => "☀️",
        2 => "⛅",
        3 => "☁️",
        45 | 48 => "🌫️",
        51..=57 | 61..=67 | 80..=82 => "🌧️",
        71..=77 | 85 | 86 => "🌨️",
        95..=99 => "⛈️",
        _ => "🌡️",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(max: f64, min: f64, rain_chance: f64, uv: f64, code: i64) -> Day {
        Day {
            date: "2026-12-14".into(),
            code,
            max,
            min,
            rain_chance,
            rain: 0.0,
            uv,
            wind: 10.0,
        }
    }

    #[test]
    fn tips_fit_the_day() {
        assert_eq!(
            advice(&day(5.0, -2.0, 70.0, 1.0, 61)),
            [
                "Regenschirm mitnehmen",
                "Frost: Achtung, glatt",
                "Warme Jacke"
            ]
        );
        assert_eq!(
            advice(&day(31.0, 18.0, 0.0, 8.0, 0)),
            ["Heiß: viel trinken", "Sonnencreme"]
        );
        assert_eq!(advice(&day(20.0, 10.0, 10.0, 3.0, 2)), Vec::<&str>::new());
        assert_eq!(
            advice(&day(0.0, -5.0, 90.0, 1.0, 73))[0],
            "Schnee möglich: warm anziehen, Zeit für den Weg einplanen"
        );
    }

    #[test]
    fn forecast_is_read_and_skips_broken_days() {
        let daily = json!({
            "time": ["2026-12-14", "2026-12-15"],
            "weather_code": [61, 0],
            "temperature_2m_max": [6.5, null],
            "temperature_2m_min": [1.0, 0.0],
            "precipitation_probability_max": [80, 0],
            "precipitation_sum": [3.2, 0.0],
            "uv_index_max": [1.1, 2.0],
            "wind_speed_10m_max": [20.0, 5.0]
        });
        let days = days_from(&daily);
        assert_eq!(days.len(), 1);
        assert_eq!((days[0].max, days[0].rain_chance), (6.5, 80.0));
        assert_eq!(weekday("2026-12-14"), "Mo.");
    }

    #[test]
    fn codes_map_to_text_and_icon() {
        assert_eq!(weather_text(0), "klar");
        assert_eq!(weather_text(95), "Gewitter");
        assert_eq!(weather_icon(0), "☀️");
        assert_eq!(weather_icon(61), "🌧️");
    }
}
