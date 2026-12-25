use std::fmt;
use std::ops::{Add, Mul};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const METER_VAR: &str = "UNTWIST_WORK_METER";
const NOMINAL_INSTRUCTIONS_PER_SECOND: u128 = 3_000_000_000;
const RUNS_WITH_WARM_UP: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unit {
    Instructions,
    CpuNanos,
    WallNanos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Work {
    amount: u64,
    unit: Unit,
}

impl Work {
    pub fn new(amount: u64, unit: Unit) -> Self {
        Self { amount, unit }
    }

    pub fn amount(self) -> u64 {
        self.amount
    }

    pub fn unit(self) -> Unit {
        self.unit
    }

    pub fn ratio_to(self, base: Work) -> f64 {
        same_unit(self, base);
        self.amount as f64 / base.amount.max(1) as f64
    }

    pub fn at_least(self, floor: Duration) -> Work {
        self.max(allowance(floor))
    }

    pub fn parse(text: &str) -> Option<Work> {
        let (amount, unit) = text.trim().split_once(' ')?;
        let unit = match unit {
            "instructions" => Unit::Instructions,
            "cpu-ns" => Unit::CpuNanos,
            "wall-ns" => Unit::WallNanos,
            _ => return None,
        };
        Some(Work::new(amount.parse().ok()?, unit))
    }

    pub fn encode(self) -> String {
        format!("{} {}", self.amount, unit_word(self.unit))
    }
}

fn unit_word(unit: Unit) -> &'static str {
    match unit {
        Unit::Instructions => "instructions",
        Unit::CpuNanos => "cpu-ns",
        Unit::WallNanos => "wall-ns",
    }
}

fn same_unit(left: Work, right: Work) {
    assert_eq!(
        left.unit, right.unit,
        "work measured in two units: {left} against {right}"
    );
}

impl Add for Work {
    type Output = Work;

    fn add(self, other: Work) -> Work {
        same_unit(self, other);
        Work::new(self.amount.saturating_add(other.amount), self.unit)
    }
}

impl Mul<u64> for Work {
    type Output = Work;

    fn mul(self, factor: u64) -> Work {
        Work::new(self.amount.saturating_mul(factor), self.unit)
    }
}

impl fmt::Display for Work {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.unit {
            Unit::Instructions => write!(formatter, "{} instructions", self.amount),
            Unit::CpuNanos => write!(formatter, "{:?} cpu", Duration::from_nanos(self.amount)),
            Unit::WallNanos => write!(formatter, "{:?} wall", Duration::from_nanos(self.amount)),
        }
    }
}

pub fn unit() -> Unit {
    static CHOSEN: OnceLock<Unit> = OnceLock::new();
    *CHOSEN.get_or_init(choose_unit)
}

pub fn allowance(time: Duration) -> Work {
    let nanos = time.as_nanos();
    let amount = match unit() {
        Unit::Instructions => nanos * NOMINAL_INSTRUCTIONS_PER_SECOND / 1_000_000_000,
        Unit::CpuNanos | Unit::WallNanos => nanos,
    };
    Work::new(u64::try_from(amount).unwrap_or(u64::MAX), unit())
}

pub fn spent<T>(body: impl FnOnce() -> T) -> (T, Work) {
    let unit = unit();
    let before = reading(unit);
    let done = body();
    let after = reading(unit);
    (done, Work::new(after.saturating_sub(before), unit))
}

pub fn repeats(clocked: usize, counted: usize) -> usize {
    at_scale(clocked, counted).max(1)
}

pub fn at_scale(native: usize, in_valgrind: usize) -> usize {
    match unit() == Unit::Instructions && callgrind::is_running() {
        true => in_valgrind,
        false => native,
    }
}

pub fn fewest(runs: usize, mut body: impl FnMut()) -> Work {
    (0..repeats(runs, runs.min(RUNS_WITH_WARM_UP)))
        .map(|_| spent(&mut body).1)
        .min()
        .expect("at least one run")
}

fn choose_unit() -> Unit {
    match std::env::var(METER_VAR).as_deref() {
        Ok("instructions") => Unit::Instructions,
        Ok("cpu") => Unit::CpuNanos,
        Ok("wall") => Unit::WallNanos,
        Ok("none") => panic!(
            "this test measures work, so it belongs in the work profile of .config/nextest.toml"
        ),
        _ if instructions().is_some() => Unit::Instructions,
        _ if thread_cpu_nanos().is_some() => Unit::CpuNanos,
        _ => Unit::WallNanos,
    }
}

fn instructions() -> Option<u64> {
    callgrind::instructions().or_else(counter::instructions)
}

fn reading(unit: Unit) -> u64 {
    match unit {
        Unit::Instructions => instructions().unwrap_or_else(|| {
            panic!("the instruction counter does not open on this thread; set {METER_VAR}=cpu")
        }),
        Unit::CpuNanos => thread_cpu_nanos()
            .unwrap_or_else(|| panic!("no thread cpu clock here; set {METER_VAR}=wall")),
        Unit::WallNanos => wall_nanos(),
    }
}

fn wall_nanos() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = *START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(unix)]
fn thread_cpu_nanos() -> Option<u64> {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let status = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut now) };
    if status != 0 {
        return None;
    }
    let seconds = u64::try_from(now.tv_sec).ok()?;
    let nanos = u64::try_from(now.tv_nsec).ok()?;
    seconds.checked_mul(1_000_000_000)?.checked_add(nanos)
}

#[cfg(not(unix))]
fn thread_cpu_nanos() -> Option<u64> {
    None
}

pub mod callgrind {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    const DUMPS_VAR: &str = "UNTWIST_CALLGRIND_DUMPS";

    #[derive(Default)]
    struct Dumped {
        parts: u32,
        total: u64,
    }

    static DUMPED: Mutex<Dumped> = Mutex::new(Dumped { parts: 0, total: 0 });

    pub fn is_running() -> bool {
        std::env::var_os(DUMPS_VAR).is_some() && request::runs_on_valgrind()
    }

    pub fn instructions() -> Option<u64> {
        if !is_running() {
            return None;
        }
        let dir = PathBuf::from(std::env::var_os(DUMPS_VAR)?);
        let mut dumped = DUMPED.lock().unwrap_or_else(|held| held.into_inner());
        request::dump();
        let part = dumped.parts + 1;
        let amount = total_in(&dump_path(&dir, part));
        *dumped = Dumped {
            parts: part,
            total: dumped.total + amount,
        };
        let total = dumped.total;
        request::zero();
        Some(total)
    }

    fn dump_path(dir: &Path, part: u32) -> PathBuf {
        dir.join(format!("work.{}.{part}", std::process::id()))
    }

    fn total_in(path: &Path) -> u64 {
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("no callgrind dump at {}: {error}", path.display()));
        let total = total_of(&text)
            .unwrap_or_else(|| panic!("no instruction total in the dump {}", path.display()));
        std::fs::remove_file(path).expect("remove the read dump");
        total
    }

    pub fn total_of(dump: &str) -> Option<u64> {
        dump.lines()
            .find_map(|line| line.strip_prefix("totals:"))
            .and_then(|total| total.trim().parse().ok())
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    mod request {
        const RUNNING_ON_VALGRIND: u64 = 0x1001;
        const DUMP_STATS: u64 = 0x4354_0000;
        const ZERO_STATS: u64 = 0x4354_0001;

        fn send(request: u64) -> u64 {
            let words = [request, 0, 0, 0, 0, 0];
            let mut answer = 0u64;
            unsafe {
                std::arch::asm!(
                    "rol rdi, 3",
                    "rol rdi, 13",
                    "rol rdi, 61",
                    "rol rdi, 51",
                    "xchg rbx, rbx",
                    in("rax") words.as_ptr(),
                    inout("rdx") answer,
                    options(nostack),
                );
            }
            answer
        }

        pub fn runs_on_valgrind() -> bool {
            send(RUNNING_ON_VALGRIND) > 0
        }

        pub fn dump() {
            send(DUMP_STATS);
        }

        pub fn zero() {
            send(ZERO_STATS);
        }
    }

    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    mod request {
        pub fn runs_on_valgrind() -> bool {
            false
        }

        pub fn dump() {}

        pub fn zero() {}
    }
}

#[cfg(target_os = "linux")]
mod counter {
    use std::cell::RefCell;
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::FromRawFd;

    thread_local! {
        static COUNTER: RefCell<Option<Option<File>>> = const { RefCell::new(None) };
    }

    const PERF_TYPE_HARDWARE: u32 = 0;
    const PERF_COUNT_HW_INSTRUCTIONS: u64 = 1;
    const EXCLUDE_KERNEL: u64 = 1 << 5;
    const EXCLUDE_HV: u64 = 1 << 6;
    const TOTAL_TIME_ENABLED: u64 = 1;
    const TOTAL_TIME_RUNNING: u64 = 2;
    const FD_CLOEXEC: libc::c_ulong = 8;

    #[repr(C)]
    struct Attr {
        kind: u32,
        size: u32,
        config: u64,
        sample_period: u64,
        sample_type: u64,
        read_format: u64,
        flags: u64,
        wakeup_events: u32,
        bp_type: u32,
        config1: u64,
    }

    fn open() -> Option<File> {
        let attr = Attr {
            kind: PERF_TYPE_HARDWARE,
            size: std::mem::size_of::<Attr>() as u32,
            config: PERF_COUNT_HW_INSTRUCTIONS,
            sample_period: 0,
            sample_type: 0,
            read_format: TOTAL_TIME_ENABLED | TOTAL_TIME_RUNNING,
            flags: EXCLUDE_KERNEL | EXCLUDE_HV,
            wakeup_events: 0,
            bp_type: 0,
            config1: 0,
        };
        let fd = unsafe {
            libc::syscall(
                libc::SYS_perf_event_open,
                &attr as *const Attr,
                0 as libc::pid_t,
                -1 as libc::c_int,
                -1 as libc::c_int,
                FD_CLOEXEC,
            )
        };
        let fd = i32::try_from(fd).ok().filter(|&fd| fd >= 0)?;
        let mut file = unsafe { File::from_raw_fd(fd) };
        read(&mut file).filter(|&count| count > 0)?;
        Some(file)
    }

    fn read(file: &mut File) -> Option<u64> {
        let mut bytes = [0u8; 24];
        file.read_exact(&mut bytes).ok()?;
        let word = |at: usize| u64::from_ne_bytes(bytes[at..at + 8].try_into().expect("8 bytes"));
        let (value, enabled, running) = (word(0), word(8), word(16));
        if running == 0 {
            return None;
        }
        let scaled = u128::from(value) * u128::from(enabled) / u128::from(running);
        u64::try_from(scaled).ok()
    }

    pub fn instructions() -> Option<u64> {
        COUNTER.with(|slot| {
            let mut slot = slot.borrow_mut();
            let file = slot.get_or_insert_with(open).as_mut()?;
            read(file)
        })
    }
}

#[cfg(not(target_os = "linux"))]
mod counter {
    pub fn instructions() -> Option<u64> {
        None
    }
}
