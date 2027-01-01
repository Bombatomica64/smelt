//! Which functions a program runs: one breakpoint on each, gone at the first hit.
//!
//! The binary is the one the test ran, not one built to be measured, so what is
//! recorded is what the test saw. A function the compiler made no symbol for cannot be
//! seen; `edit` counts those as run by whoever names them.

use std::{collections::HashSet, fs, io, path::Path, process::Command, time::Duration};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use nix::{
    errno::Errno,
    sys::{
        ptrace,
        signal::{Signal, kill},
        wait::{WaitPidFlag, WaitStatus, waitpid},
    },
    unistd::Pid,
};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use std::{
    collections::{HashMap, hash_map::Entry},
    os::unix::fs::FileExt as _,
    process::Stdio,
    sync::mpsc,
};

use object::{Object as _, ObjectSymbol as _};

/// What a test sets for a run of its program.
pub type Configure<'a> = dyn Fn(&mut Command) + 'a;

/// A function in a binary.
#[derive(Debug)]
#[non_exhaustive]
pub struct Symbol {
    /// Where it starts.
    pub address: u64,
    /// Its mangled name.
    pub name: String,
}

/// The functions in `binary`.
///
/// # Errors
/// When it cannot be read or its symbols are not mangled the way [`names`] reads.
pub fn symbols(binary: &Path) -> io::Result<Vec<Symbol>> {
    let data = fs::read(binary)?;
    let file = object::File::parse(&*data).map_err(io::Error::other)?;
    let symbols: Vec<Symbol> = file
        .symbols()
        .filter(|symbol| symbol.kind() == object::SymbolKind::Text && symbol.address() != 0)
        .filter_map(|symbol| {
            let name = symbol
                .name()
                .ok()
                .filter(|name| name.starts_with("_R"))?
                .to_owned();
            Some(Symbol {
                address: symbol.address(),
                name,
            })
        })
        .collect();
    if symbols.is_empty() {
        return Err(io::Error::other(format!(
            "{} has no v0 symbols",
            binary.display()
        )));
    }
    Ok(symbols)
}

/// The names in a v0 symbol, each written once as its length and its text.
///
/// The digits before a name may begin with those of a number, so each of them is tried
/// as the start of the length: there may be more names here than in the symbol, never
/// fewer.
#[must_use]
pub fn names(symbol: &str) -> Vec<&str> {
    let bytes = symbol.as_bytes();
    let mut found = Vec::new();
    // Every number that ends here, by the digit it starts with.
    let mut lengths: Vec<usize> = Vec::new();
    for (at, byte) in bytes.iter().enumerate() {
        if byte.is_ascii_digit() {
            lengths.push(0);
            for length in &mut lengths {
                *length = length
                    .saturating_mul(10)
                    .saturating_add(usize::from(byte & 15));
            }
        } else if !lengths.is_empty() {
            // Stands between the length and a name that starts with a digit or `_`.
            let start = at.saturating_add(usize::from(*byte == b'_'));
            for length in std::mem::take(&mut lengths)
                .into_iter()
                .filter(|length| *length > 0)
            {
                found.extend(symbol.get(start..start.saturating_add(length)));
            }
        }
    }
    found
}

/// Runs `binary` with `configure` applied, for at most `limit`, and returns which of
/// the functions at `places` it entered.
///
/// # Errors
/// When the program cannot be traced here, or does not end well.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn reached(
    binary: &Path,
    places: &[u64],
    configure: &Configure<'_>,
    limit: Duration,
) -> io::Result<HashSet<u64>> {
    // It stops itself before it becomes the program, to be seized there.
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "kill -STOP $$; exec \"$0\" \"$@\""])
        .arg(binary);
    configure(&mut command);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let pid = Pid::from_raw(i32::try_from(child.id()).map_err(io::Error::other)?);
    let (done, waits) = mpsc::channel::<()>();
    let watch = std::thread::spawn(move || {
        if waits.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
            let _gone = kill(pid, Signal::SIGKILL);
        }
    });
    let result = waitpid(pid, Some(WaitPidFlag::WUNTRACED))
        .and_then(|_| {
            ptrace::seize(
                pid,
                ptrace::Options::PTRACE_O_TRACEEXEC
                    | ptrace::Options::PTRACE_O_TRACECLONE
                    | ptrace::Options::PTRACE_O_EXITKILL,
            )
        })
        .and_then(|()| kill(pid, Signal::SIGCONT))
        .map_err(io::Error::from)
        .and_then(|()| follow(pid, binary, places));
    drop(done);
    drop(watch.join());
    if result.is_err() {
        drop(child.kill());
        drop(child.wait());
    }
    result
}

/// The number of the event of a thread that becomes another program.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const EXEC: i32 = 4;

/// A program with breakpoints.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
struct Traced {
    /// Its memory.
    memory: fs::File,
    /// The byte under each breakpoint, by its address there.
    bytes: HashMap<u64, [u8; 1]>,
    /// What to add to an address in the binary.
    base: u64,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl Traced {
    /// Sets a breakpoint at each of `places` in the program that `pid` became.
    fn new(pid: Pid, binary: &Path, places: &[u64]) -> io::Result<Self> {
        let path = format!("/proc/{pid}/mem");
        let memory = fs::File::options().read(true).write(true).open(path)?;
        let base = load_address(pid, binary)?;
        let mut bytes = HashMap::new();
        for place in places {
            let address = base.wrapping_add(*place);
            // Two symbols can have one address.
            if let Entry::Vacant(new) = bytes.entry(address) {
                let mut byte = [0];
                memory.read_exact_at(&mut byte, address)?;
                memory.write_all_at(&[0xcc], address)?;
                new.insert(byte);
            }
        }
        Ok(Self {
            memory,
            bytes,
            base,
        })
    }

    /// Takes away the breakpoint `thread` stopped at and returns its place in the
    /// binary, if it is one.
    fn pass(&self, thread: Pid) -> io::Result<Option<u64>> {
        let mut registers = ptrace::getregs(thread)?;
        let address = registers.rip.wrapping_sub(1);
        let Some(byte) = self.bytes.get(&address) else {
            return Ok(None);
        };
        self.memory.write_all_at(byte, address)?;
        registers.rip = address;
        ptrace::setregs(thread, registers)?;
        Ok(Some(address.wrapping_sub(self.base)))
    }
}

/// Serves the stops of the seized program `pid` until it is gone.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn follow(pid: Pid, binary: &Path, places: &[u64]) -> io::Result<HashSet<u64>> {
    let mut traced = None;
    let mut hit = HashSet::new();
    loop {
        // Only children of this thread: other tests of this process have their own.
        let any = WaitPidFlag::__WALL | WaitPidFlag::__WNOTHREAD;
        let status = match waitpid(None, Some(any)) {
            Err(Errno::EINTR) => continue,
            other => other?,
        };
        let (thread, signal) = match status {
            WaitStatus::Exited(who, 0) if who == pid => return Ok(hit),
            WaitStatus::Exited(who, _) | WaitStatus::Signaled(who, _, _) if who == pid => {
                return Err(io::Error::other(format!(
                    "the traced program ended: {status:?}"
                )));
            }
            WaitStatus::PtraceEvent(who, _, event) => {
                if event == EXEC {
                    traced = Some(Traced::new(pid, binary, places)?);
                }
                (who, None)
            }
            WaitStatus::Stopped(who, signal) => {
                let trapped = traced.as_ref().filter(|_| signal == Signal::SIGTRAP);
                let place = trapped.map_or(Ok(None), |program: &Traced| program.pass(who))?;
                hit.extend(place);
                (who, place.is_none().then_some(signal))
            }
            // A thread that ended, or nothing.
            WaitStatus::Exited(..)
            | WaitStatus::Signaled(..)
            | WaitStatus::PtraceSyscall(_)
            | WaitStatus::Continued(_)
            | WaitStatus::StillAlive => continue,
        };
        // A thread may die between its stop and this.
        match ptrace::cont(thread, signal) {
            Err(Errno::ESRCH) | Ok(()) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

/// What to add to an address in `binary` to find it in the memory of `pid`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn load_address(pid: Pid, binary: &Path) -> io::Result<u64> {
    let data = fs::read(binary)?;
    if object::File::parse(&*data)
        .map_err(io::Error::other)?
        .kind()
        != object::ObjectKind::Dynamic
    {
        return Ok(0);
    }
    let path = fs::canonicalize(binary)?;
    fs::read_to_string(format!("/proc/{pid}/maps"))?
        .lines()
        .find(|line| line.split_whitespace().nth(5).map(Path::new) == Some(&path))
        .and_then(|line| u64::from_str_radix(line.split('-').next()?, 16).ok())
        .ok_or_else(|| io::Error::other(format!("{} is not mapped", path.display())))
}

/// See the other one: here every program counts as running all it contains.
///
/// # Errors
/// Always.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn reached(
    _binary: &Path,
    _places: &[u64],
    _configure: &Configure<'_>,
    _limit: Duration,
) -> io::Result<HashSet<u64>> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

#[cfg(test)]
mod tests {
    use super::names;

    /// The compiler may write a number right before the length of a name.
    #[test]
    fn every_name_of_a_symbol_is_found() {
        let symbol = "_RNvMs3_Cs1a2b_7programNtB5_9SmeltList4push";
        for name in ["program", "SmeltList", "push"] {
            assert!(names(symbol).contains(&name), "{name}: {:?}", names(symbol));
        }
        assert!(names("_RNvC1a12_smelt_hidden_4_2nd").contains(&"smelt_hidden"));
        assert!(names("_RNvC1a5__held").contains(&"_held"));
        assert!(names("_RNvC1a315SmeltPyArgument").contains(&"SmeltPyArgument"));
    }
}
