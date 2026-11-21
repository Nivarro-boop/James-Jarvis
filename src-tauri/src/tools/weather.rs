//! Wetter über Open-Meteo (kostenlos, ohne Key). Geocoding + aktuelle Werte.

use super::{Outcome, Tool, ToolCtx};
use crate::network::ResponseExt;
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct GetWeather;

#[async_trait]
impl Tool for GetWeather {
    fn name(&self) -> &'static str {
        "get_weather"
    }
    fn description(&self) -> &'static str {
        "Aktuelles Wetter für eine Stadt. Ohne Angabe wird die Heimatstadt genutzt."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "city": { "type": "string", "description": "Stadt, leer = Heimatstadt" } }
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
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let mut city = args["city"].as_str().unwrap_or("").trim().to_string();
        if city.is_empty() {
            city = ctx.city.clone();
        }
        if city.is_empty() {
            anyhow::bail!("Keine Stadt angegeben und keine Heimatstadt gesetzt.");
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
            .ok_or_else(|| anyhow::anyhow!("Stadt nicht gefunden: {city}"))?;
        let lat = place["latitude"]
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("Breitengrad fehlt"))?;
        let lon = place["longitude"]
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("Längengrad fehlt"))?;
        let name = place["name"].as_str().unwrap_or(&city).to_string();
        let country = place["country"].as_str().unwrap_or("").to_string();

        // 2) Aktuelles Wetter
        let wx: Value = ctx
            .http
            .get("https://api.open-meteo.com/v1/forecast")
            .query(&[
                ("latitude", lat.to_string()),
                ("longitude", lon.to_string()),
                ("current", "temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m".to_string()),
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
            .ok_or_else(|| anyhow::anyhow!("Temperatur fehlt"))?;
        let feels = cur["apparent_temperature"]
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("Gefühlte Temperatur fehlt"))?;
        let wind = cur["wind_speed_10m"]
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("Windgeschwindigkeit fehlt"))?;
        let humidity = cur["relative_humidity_2m"]
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("Luftfeuchtigkeit fehlt"))?;
        let code = cur["weather_code"].as_i64().unwrap_or(-1);
        let desc = weather_text(code);

        let summary =
            format!("{name}: {temp:.0} °C, {desc}, gefühlt {feels:.0} °C, Wind {wind:.0} km/h.");
        Ok(Outcome::text(summary).with_panel(
            "weather",
            &format!("Wetter — {name}"),
            json!({
                "city": name, "country": country, "lat": lat, "lon": lon,
                "temp": temp, "feels": feels, "wind": wind, "humidity": humidity,
                "code": code, "desc": desc, "icon": weather_icon(code)
            }),
        ))
    }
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
        80 | 81 | 82 => "Regenschauer",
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

    #[test]
    fn codes_map_to_text_and_icon() {
        assert_eq!(weather_text(0), "klar");
        assert_eq!(weather_text(95), "Gewitter");
        assert_eq!(weather_icon(0), "☀️");
        assert_eq!(weather_icon(61), "🌧️");
    }
}
