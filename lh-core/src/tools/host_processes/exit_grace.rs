use std::{
    thread,
    time::{Duration, Instant},
};

const EXIT_GRACE: Duration = Duration::from_secs(2);
const EXIT_POLL_INTERVAL: Duration = Duration::from_millis(25);

pub(super) fn happens_within_exit_grace(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + EXIT_GRACE;
    loop {
        if condition() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(EXIT_POLL_INTERVAL);
    }
}
