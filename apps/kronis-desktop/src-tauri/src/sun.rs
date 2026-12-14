use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use chrono::{Datelike, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use reqwest::Client;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SunHoursDto {
    pub sunrise_ms: i64,
    pub sunset_ms: i64,
    pub sunrise_label: String,
    pub sunset_label: String,
    pub source: String,
}

#[derive(Debug, Deserialize)]
struct IpApiResponse {
    #[serde(alias = "latitude")]
    lat: Option<f64>,
    #[serde(alias = "longitude")]
    lon: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct SunApiResponse {
    results: SunApiResults,
    status: String,
}

#[derive(Debug, Deserialize)]
struct SunApiResults {
    sunrise: String,
    sunset: String,
}

fn fallback_sun_hours() -> SunHoursDto {
    let today = Local::now().date_naive();
    let rise_naive = NaiveDateTime::new(
        today,
        NaiveTime::from_hms_opt(6, 15, 0).unwrap_or(NaiveTime::MIN),
    );
    let set_naive = NaiveDateTime::new(
        today,
        NaiveTime::from_hms_opt(17, 45, 0).unwrap_or(NaiveTime::MIN),
    );

    let ist = FixedOffset::east_opt(5 * 3600 + 30 * 60);
    let sunrise_ms = Local
        .from_local_datetime(&rise_naive)
        .single()
        .map(|dt| dt.timestamp_millis())
        .or_else(|| ist.and_then(|tz| tz.from_local_datetime(&rise_naive).single()).map(|dt| dt.timestamp_millis()))
        .unwrap_or_else(|| rise_naive.and_utc().timestamp_millis());
    let sunset_ms = Local
        .from_local_datetime(&set_naive)
        .single()
        .map(|dt| dt.timestamp_millis())
        .or_else(|| ist.and_then(|tz| tz.from_local_datetime(&set_naive).single()).map(|dt| dt.timestamp_millis()))
        .unwrap_or_else(|| set_naive.and_utc().timestamp_millis());

    SunHoursDto {
        sunrise_ms,
        sunset_ms,
        sunrise_label: "06:15".to_string(),
        sunset_label: "17:45".to_string(),
        source: "offline_fallback".to_string(),
    }
}

fn parse_sun_time(today: NaiveDate, raw: &str) -> Option<i64> {
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
        return Some(dt.timestamp_millis());
    }
    let combined = format!("{today} {raw}");
    for fmt in ["%Y-%m-%d %I:%M:%S %p", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %I:%M %p"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(&combined, fmt) {
            if let Some(local_dt) = Local.from_local_datetime(&naive).single() {
                return Some(local_dt.timestamp_millis());
            }
            return Some(naive.and_utc().timestamp_millis());
        }
    }
    None
}

async fn fetch_sun_hours_online() -> Result<SunHoursDto, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(2))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;

    let loc: IpApiResponse = client
        .get("https://ipwho.is/")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let lat = loc.lat.ok_or_else(|| "missing lat".to_string())?;
    let lon = loc.lon.ok_or_else(|| "missing lon".to_string())?;

    let url = format!(
        "https://api.sunrisesunset.io/json?lat={lat}&lng={lon}&formatted=0&timezone=Asia/Kolkata"
    );
    let resp: SunApiResponse = client
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    if resp.status != "OK" {
        return Err("sun API returned non-OK status".to_string());
    }

    let today = Local::now().date_naive();
    let date = NaiveDate::from_ymd_opt(today.year(), today.month(), today.day())
        .ok_or_else(|| "invalid date".to_string())?;

    let sunrise_ms =
        parse_sun_time(date, &resp.results.sunrise).ok_or_else(|| "invalid sunrise".to_string())?;
    let sunset_ms =
        parse_sun_time(date, &resp.results.sunset).ok_or_else(|| "invalid sunset".to_string())?;

    let sunrise_label = chrono::DateTime::from_timestamp_millis(sunrise_ms)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_else(|| "06:15".to_string());
    let sunset_label = chrono::DateTime::from_timestamp_millis(sunset_ms)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_else(|| "17:45".to_string());

    Ok(SunHoursDto {
        sunrise_ms,
        sunset_ms,
        sunrise_label,
        sunset_label,
        source: "online".to_string(),
    })
}

static SUN_CACHE: OnceLock<Mutex<(String, SunHoursDto)>> = OnceLock::new();

pub fn cached_sun_hours_or_fallback() -> SunHoursDto {
    let today_key = Local::now().date_naive().format("%Y-%m-%d").to_string();
    if let Some(lock) = SUN_CACHE.get()
        && let Ok(guard) = lock.lock()
        && guard.0 == today_key
    {
        return guard.1.clone();
    }
    fallback_sun_hours()
}

pub async fn refresh_sun_cache() -> SunHoursDto {
    let today_key = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let dto = match fetch_sun_hours_online().await {
        Ok(dto) => dto,
        Err(_) => fallback_sun_hours(),
    };
    let lock = SUN_CACHE.get_or_init(|| Mutex::new((today_key.clone(), dto.clone())));
    if let Ok(mut guard) = lock.lock() {
        *guard = (today_key, dto.clone());
    }
    dto
}

#[tauri::command]
pub async fn get_sun_hours(state: tauri::State<'_, crate::commands::AppState>) -> Result<SunHoursDto, String> {
    crate::security::require_unlocked(&state).await?;
    Ok(refresh_sun_cache().await)
}
