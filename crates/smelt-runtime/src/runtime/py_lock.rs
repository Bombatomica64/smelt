// @smelt:item SmeltPyLock when py_lock
/// A Python primitive lock has no owner. Any thread can release it, so
/// the Rust guard protects only the transition of the shared locked bit.
#[derive(Clone, Debug, Default)]
struct SmeltPyLock(::std::sync::Arc<(::std::sync::Mutex<bool>, ::std::sync::Condvar)>);

#[allow(dead_code)]
impl SmeltPyLock {
    fn state(&self) -> ::std::sync::MutexGuard<'_, bool> {
        self.0.0.lock().unwrap_or_else(::std::sync::PoisonError::into_inner)
    }

    fn locked(&self) -> bool { *self.state() }

    fn enter(&self) -> bool {
        let mut held = self.0.1.wait_while(self.state(), |held| *held)
            .unwrap_or_else(::std::sync::PoisonError::into_inner);
        *held = true;
        true
    }

    #[allow(clippy::float_cmp, clippy::trivially_copy_pass_by_ref, reason = "Python uses exactly -1 as the sentinel and the library passes numeric operands by reference")]
    fn acquire(&self, blocking: bool, timeout: &f64) -> Result<bool, Box<dyn ::std::error::Error>> {
        if timeout.is_nan() {
            return Err(smelt_py_value_error("Invalid value NaN (not a number)"));
        }
        // Python measures timeouts in signed 64-bit nanoseconds.
        if timeout.abs() >= ::std::time::Duration::from_nanos(i64::MAX.unsigned_abs()).as_secs_f64() {
            return Err(smelt_py_error(&["OverflowError", "ArithmeticError", "Exception", "BaseException"], "timestamp out of range for platform time_t"));
        }
        if *timeout != -1.0 && !blocking {
            return Err(smelt_py_value_error("can't specify a timeout for a non-blocking call"));
        }
        if blocking && *timeout == -1.0 { return Ok(self.enter()); }
        let mut held = if blocking {
            if *timeout < 0.0 { return Err(smelt_py_value_error("timeout value must be positive")); }
            let duration = ::std::time::Duration::from_secs_f64(*timeout);
            self.0.1.wait_timeout_while(self.state(), duration, |held| *held)
                .unwrap_or_else(::std::sync::PoisonError::into_inner).0
        } else {
            self.state()
        };
        if *held { return Ok(false); }
        *held = true;
        drop(held);
        Ok(true)
    }

    fn release(&self) -> Result<(), Box<dyn ::std::error::Error>> {
        let mut held = self.state();
        if !*held {
            return Err(smelt_py_error(&["RuntimeError", "Exception", "BaseException"], "release unlocked lock"));
        }
        *held = false;
        drop(held);
        self.0.1.notify_one();
        Ok(())
    }
}
impl PartialEq for SmeltPyLock {
    fn eq(&self, other: &Self) -> bool { ::std::sync::Arc::ptr_eq(&self.0, &other.0) }
}
impl Eq for SmeltPyLock {}
impl ::std::hash::Hash for SmeltPyLock {
    fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
        ::std::hash::Hash::hash(&::std::sync::Arc::as_ptr(&self.0), state);
    }
}
impl ::std::fmt::Display for SmeltPyLock {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        let state = if self.locked() { "locked" } else { "unlocked" };
        write!(f, "<{state} _thread.lock object at {:p}>", ::std::sync::Arc::as_ptr(&self.0))
    }
}
impl SmeltPyRepr for SmeltPyLock {
    fn py_str(&self) -> String { self.to_string() }
    fn py_repr(&self) -> String { self.to_string() }
}
// @smelt:item-end
