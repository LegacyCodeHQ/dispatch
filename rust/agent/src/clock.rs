//! The model's `Now`: whole minutes since the Unix epoch, and the local hour and minute, which
//! decide the sync slots. The local hour is counted from the epoch too, so two hours an hour
//! apart are always different hours, across days and time-zone changes alike.

use chrono::{DateTime, Local, Timelike};
use dispatch::{EpochMinutes, LocalHour, Minute, Now};

/// The model's `Now` at a local time.
pub fn now_at(time: DateTime<Local>) -> Now {
    let utc_seconds = time.timestamp();
    let local_seconds = utc_seconds + i64::from(time.offset().local_minus_utc());
    Now {
        instant: EpochMinutes(utc_seconds.div_euclid(60)),
        local_hour: LocalHour(local_seconds.div_euclid(3600)),
        local_minute: Minute(time.minute() as i32),
    }
}

/// The model's `Now` at this moment.
pub fn now() -> Now {
    now_at(Local::now())
}
