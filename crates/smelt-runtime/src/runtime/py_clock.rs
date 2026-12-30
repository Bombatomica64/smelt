// @smelt:item SmeltPyClock when py_clock
struct SmeltPyClock;

#[allow(dead_code)]
impl SmeltPyClock {
    fn wall() -> f64 {
        ::std::time::SystemTime::now()
            .duration_since(::std::time::UNIX_EPOCH)
            .map_or_else(
                |before| -before.duration().as_secs_f64(),
                |since| since.as_secs_f64(),
            )
    }

    fn monotonic() -> f64 {
        // These clocks share an unspecified origin across threads.
        static START: ::std::sync::OnceLock<::std::time::Instant> = ::std::sync::OnceLock::new();
        START
            .get_or_init(::std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
    }
}
// @smelt:item-end
