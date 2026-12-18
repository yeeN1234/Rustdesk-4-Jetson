//! Jetson only: the clocks of the video encoder while the screen is shared.
//!
//! Measured on a Jetson Orin NX (JetPack 6.2.1, 1080p): the hardware encoder took 22 ms a frame,
//! because its clock and that of the video image compositor (VIC), which it works with, stayed
//! near their minimum of 115 MHz. Their governor raises them by load, and RustDesk hands over one
//! frame at a time. With the minimum of both set to their maximum (793.6 and 729.6 MHz) a frame
//! took 7 ms and a 60 Hz animation went from 36 to 55 frames a second; at idle the board drew no
//! more power than before.
//!
//! So while a `--server` started by this service has the encoder open, the minimum of both clocks
//! is set to their maximum, and put back 5 s after it has not. That needs root, which the service
//! has. Only where devfreq has the encoder (`/sys/class/devfreq/*.nvenc`, JetPack 5 and later);
//! a Jetson Nano (JetPack 4) has no such node and is left as it is. A minimum that someone else
//! has raised (jetson_clocks, by hand) is left as it is, and so is one set to another value while
//! it was raised. Reading a minimum gives at most the maximum, which a thermal limit may lower
//! meanwhile: that still counts as the value set here.
//!
//! What is to be put back is also written to /run: a service that was stopped (SIGTERM ends it
//! without unwinding) puts it back when it starts again, and a reboot does anyway.
//!
//! `RUSTDESK_JETSON_CLOCKS=0` in the service's environment turns this off.

use hbb_common::log;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const ENV_SWITCH: &str = "RUSTDESK_JETSON_CLOCKS";
const DEVFREQ: &str = "/sys/class/devfreq";
// Devices whose name ends like this: the encoder, and the image compositor it works with.
const ENCODER: &str = ".nvenc";
const COMPOSITOR: &str = ".vic";
// An open file of one of these is the encoder in use.
const ENCODER_DEVICES: &[&str] = &["/dev/v4l2-nvenc", "/dev/nvhost-msenc"];
// The clocks go back this long after the encoder was last seen open.
const RELEASE_AFTER: Duration = Duration::from_secs(5);
// The children of the processes given are looked up again this often.
const RESCAN: Duration = Duration::from_secs(5);
// What is to be put back: one line per clock, "<devfreq dir> <minimum before> <minimum set>".
const SAVED: &str = "/run/rustdesk-jetson-clocks";

struct Clock {
    dir: PathBuf,
    name: String,
    // The minimum before, and the one set, while raised.
    raised: Option<(u64, u64)>,
}

pub struct Clocks {
    clocks: Vec<Clock>,
    last_used: Option<Instant>,
    // The processes given last, those and their children, and when the children were looked up.
    given: Vec<u32>,
    watched: Vec<u32>,
    scanned: Option<Instant>,
}

fn read_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn write_u64(path: &Path, value: u64) -> std::io::Result<()> {
    fs::write(path, format!("{}\n", value))
}

fn mhz(hz: u64) -> String {
    format!("{:.1}", hz as f64 / 1e6)
}

// True: one of these processes has the encoder open.
fn encoder_open(pids: &[u32]) -> bool {
    pids.iter().any(|pid| {
        let Ok(entries) = fs::read_dir(format!("/proc/{}/fd", pid)) else {
            return false;
        };
        entries.flatten().any(|entry| {
            fs::read_link(entry.path())
                .map(|target| ENCODER_DEVICES.iter().any(|d| target == Path::new(d)))
                .unwrap_or(false)
        })
    })
}

// True: the minimum is still the one set here, `set`, or that clamped to a lower maximum.
fn still_set(dir: &Path, set: u64) -> bool {
    match read_u64(&dir.join("min_freq")) {
        Some(min) if min == set => true,
        Some(min) => min < set && read_u64(&dir.join("max_freq")) == Some(min),
        None => false,
    }
}

// The processes given and their children: the service starts `--server` through sudo, so the
// process it holds is sudo. Without CONFIG_PROC_CHILDREN (L4T) only /proc/*/stat tells.
fn with_children(pids: &[u32]) -> Vec<u32> {
    let mut all = pids.to_vec();
    if pids.is_empty() {
        return all;
    }
    let Ok(entries) = fs::read_dir("/proc") else {
        return all;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        // "pid (comm) state ppid ...", and comm may hold spaces and parentheses.
        let Ok(stat) = fs::read_to_string(format!("/proc/{}/stat", pid)) else {
            continue;
        };
        let ppid = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u32>().ok());
        if ppid.map(|p| pids.contains(&p)).unwrap_or(false) {
            all.push(pid);
        }
    }
    all
}

// Puts back what a service before this one left raised.
fn put_back_saved() {
    let Ok(saved) = fs::read_to_string(SAVED) else {
        return;
    };
    for line in saved.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dir), Some(before), Some(set)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(before), Ok(set)) = (before.parse::<u64>(), set.parse::<u64>()) else {
            continue;
        };
        let dir = Path::new(dir);
        if !dir.starts_with(DEVFREQ) {
            continue;
        }
        let min = dir.join("min_freq");
        if still_set(dir, set) {
            match write_u64(&min, before) {
                Ok(()) => log::info!(
                    "Jetson clocks: put back the minimum a stopped service left raised: {} {} MHz",
                    dir.file_name().unwrap_or_default().to_string_lossy(),
                    mhz(before)
                ),
                Err(e) => log::warn!("Jetson clocks: cannot put back {}: {}", min.display(), e),
            }
        }
    }
    fs::remove_file(SAVED).ok();
}

impl Clocks {
    pub fn new() -> Option<Clocks> {
        if std::env::var(ENV_SWITCH).map(|v| v == "0").unwrap_or(false) {
            return None;
        }
        put_back_saved();
        let mut clocks: Vec<Clock> = fs::read_dir(DEVFREQ)
            .ok()?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                (name.ends_with(ENCODER) || name.ends_with(COMPOSITOR)).then(|| Clock {
                    dir: entry.path(),
                    name,
                    raised: None,
                })
            })
            .collect();
        if !clocks.iter().any(|c| c.name.ends_with(ENCODER)) {
            return None;
        }
        clocks.sort_by(|a, b| a.name.cmp(&b.name));
        log::info!(
            "Jetson clocks: the minimum of {} is raised while the screen is shared",
            clocks
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(" and ")
        );
        Some(Clocks {
            clocks,
            last_used: None,
            given: Vec::new(),
            watched: Vec::new(),
            scanned: None,
        })
    }

    /// To be called every few hundred ms with the `--server` processes this service started; their
    /// children are looked at too.
    pub fn update(&mut self, pids: &[u32]) {
        let now = Instant::now();
        if pids != self.given.as_slice()
            || self.scanned.map(|t| now.duration_since(t) >= RESCAN).unwrap_or(true)
        {
            self.given = pids.to_vec();
            self.watched = with_children(pids);
            self.scanned = Some(now);
        }
        if encoder_open(&self.watched) {
            self.last_used = Some(now);
            if self.clocks.iter().all(|c| c.raised.is_none()) {
                self.raise();
            }
        } else if self
            .last_used
            .map(|t| now.duration_since(t) >= RELEASE_AFTER)
            .unwrap_or(false)
        {
            self.last_used = None;
            self.put_back();
        }
    }

    fn raise(&mut self) {
        let mut done = Vec::new();
        for clock in self.clocks.iter_mut() {
            let min_path = clock.dir.join("min_freq");
            let (Some(min), Some(max)) = (read_u64(&min_path), read_u64(&clock.dir.join("max_freq")))
            else {
                continue;
            };
            // Only from the lowest: a minimum raised by someone else stays theirs.
            let lowest = fs::read_to_string(clock.dir.join("available_frequencies"))
                .ok()
                .and_then(|s| s.split_whitespace().filter_map(|f| f.parse::<u64>().ok()).min());
            if min >= max || lowest.map(|l| min > l).unwrap_or(false) {
                continue;
            }
            match write_u64(&min_path, max) {
                Ok(()) => {
                    let set = read_u64(&min_path).unwrap_or(max);
                    clock.raised = Some((min, set));
                    done.push(format!("{} {} -> {} MHz", clock.name, mhz(min), mhz(set)));
                }
                Err(e) => log::warn!("Jetson clocks: cannot raise {}: {}", min_path.display(), e),
            }
        }
        if done.is_empty() {
            return;
        }
        let saved: String = self
            .clocks
            .iter()
            .filter_map(|c| {
                c.raised
                    .map(|(before, set)| format!("{} {} {}\n", c.dir.display(), before, set))
            })
            .collect();
        if let Err(e) = fs::write(SAVED, saved) {
            log::warn!("Jetson clocks: cannot write {}: {}", SAVED, e);
        }
        log::info!(
            "Jetson clocks: the encoder is in use, minimum raised: {}",
            done.join(", ")
        );
    }

    /// Puts the minimums back, unless someone else has changed them since.
    pub fn put_back(&mut self) {
        let mut done = Vec::new();
        for clock in self.clocks.iter_mut() {
            let Some((before, set)) = clock.raised.take() else {
                continue;
            };
            let min_path = clock.dir.join("min_freq");
            if !still_set(&clock.dir, set) {
                done.push(format!("{} left as it is (changed meanwhile)", clock.name));
                continue;
            }
            match write_u64(&min_path, before) {
                Ok(()) => done.push(format!("{} {} MHz", clock.name, mhz(before))),
                Err(e) => log::warn!("Jetson clocks: cannot put back {}: {}", min_path.display(), e),
            }
        }
        fs::remove_file(SAVED).ok();
        if !done.is_empty() {
            log::info!("Jetson clocks: the encoder is not in use, minimum put back: {}", done.join(", "));
        }
    }
}

impl Drop for Clocks {
    fn drop(&mut self) {
        self.put_back();
    }
}
