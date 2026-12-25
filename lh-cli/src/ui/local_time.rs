use jiff::{Timestamp, ZonedDateTime};

pub fn local_time(timestamp_ms: i64) -> String {
    let now = ZonedDateTime::now();
    Timestamp::from_millisecond(timestamp_ms).map_or_default(|timestamp| {
        let local = timestamp.to_zoned_datetime(now.time_zone().clone());
        let format = if local.date() == now.date() {
            "%H:%M"
        } else {
            "%Y-%m-%d %H:%M"
        };
        local.strftime(format).to_string()
    })
}
