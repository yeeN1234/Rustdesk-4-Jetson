//! Jetson only: read the screen on a thread of its own, when X reports that it changed.
//!
//! Measured on a Jetson Nano at 1080p: reading the screen (about 10 ms), converting it and waiting
//! for the hardware encoder ran one after the other on one thread, about 31 ms a frame. Here a
//! second thread reads the screen, so the reading overlaps the converting and encoding.
//!
//! Three shared memory segments take turns: one holds the picture handed to the caller, which
//! stays untouched until its next call, one a newer picture that waits to be taken, and the third
//! is free for the next read, so the caller never has to wait for a read that is under way. A new
//! picture is compared with the newest one before it, which also replaces the copy the plain
//! capturer keeps for that comparison.
//!
//! When to read. The thread has an X connection of its own and asks the DAMAGE extension to report
//! changes of the root window. Under a compositor that is one report per presented frame, always
//! for the whole screen: about two a second on an idle desktop, and during a 60 Hz animation 49 a
//! second, of which 45 gave a new picture when read at once. So the screen is read when a report
//! comes in and no picture is waiting to be taken. If two consecutive reports yield duplicates,
//! group closely spaced reports for at most MIN_GAP, aiming to finish within the caller's frame
//! interval. A new picture ends the grouping. While a picture is waiting, refresh it using the
//! previous interval between takes.
//! An unchanged screen is not read at all, except for a check every CHECK_EVERY: should those
//! checks find changes that were not reported, UNREPORTED_LIMIT within UNREPORTED_WINDOW, or
//! should there be no DAMAGE extension, the reads are timed by the caller's interval alone, as
//! they were before reports were used.
//!
//! Some drivers report a change before the screen is finished. On a Jetson Orin NX (JetPack
//! 6.2.1, GNOME 42) a read at once after a report was still changing in 2 ms in most frames, and
//! up to 32 ms later under load, with no further report; the checks then found the rest and the
//! reports were given up within a minute. On a Jetson Nano that never happened. So once a check
//! finds such a change, the screen is read AFTER_REPORT after a report rather than at once, and
//! again AFTER_REPORT later should that read find nothing new; a picture that changed is read again
//! SETTLE after its read, unless a report comes first, and twice and four times as long after that
//! while it keeps changing. A 60 Hz animation, drawn 59 times a second, gave 33 new pictures a
//! second read at once and 59 read this way, at 62 reads a second. Re-reads after a change: 2 a
//! second at 16 ms, 26 at 8 ms, which kept X busy enough to cost frames. A large change (a window
//! opening or closing) can still be found by a check now and then. The process remembers this for
//! later captures.
//!
//! `RUSTDESK_X11_CAPTURE_AHEAD=0` turns all of this off.

use super::ffi::*;
use super::repaint::{
    damage_extension, send_extension_request, xcb_flush, xcb_get_file_descriptor,
    xcb_poll_for_event, DAMAGE_CREATE, DAMAGE_QUERY_VERSION, DAMAGE_REPORT_RAW_RECTANGLES,
};
use hbb_common::{libc, log};
use std::{
    collections::VecDeque,
    io, ptr, slice,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const ENV_SWITCH: &str = "RUSTDESK_X11_CAPTURE_AHEAD";
// A read is meant to end this long before the caller comes back.
const MARGIN: Duration = Duration::from_millis(2);
// The caller's interval is used to predict its next call only up to this.
const MAX_INTERVAL: Duration = Duration::from_millis(250);
// Reads start at least this far apart, however fast the reports come.
const MIN_GAP: Duration = Duration::from_millis(8);
// A single duplicate can be an early report of a real change.
const DUPLICATE_LIMIT: u8 = 2;
// Without a report, the screen is still read this often,
const CHECK_EVERY: Duration = Duration::from_millis(250);
// and after this many changes found that way within the window, reports are no longer relied on.
const UNREPORTED_LIMIT: usize = 3;
const UNREPORTED_WINDOW: Duration = Duration::from_secs(60);
// A change found that way still counts as reported if its report arrives within this.
const REPORT_GRACE: Duration = Duration::from_millis(50);
// Where reports come before the screen is finished: a changed picture is read again this long
// after its read, then twice and four times as long, until a report comes or it stays the same.
const SETTLE: Duration = Duration::from_millis(16);
const SETTLE_STEPS: u32 = 3;
// There also: how long after a report the screen is read, and read again if it had not changed.
const AFTER_REPORT: Duration = Duration::from_millis(4);
// Reports have come before the screen was finished in this process.
static EARLY_REPORTS: AtomicBool = AtomicBool::new(false);
// A waiting picture older than this is not handed out while a newer one is on its way.
const MAX_STALE: Duration = Duration::from_millis(25);
const SEGMENTS: usize = 3;
// The longest a call waits for a new picture.
const MAX_BLOCK: Duration = Duration::from_millis(100);
// Timed by the caller: the longest a read is put off,
const MAX_LEAD: Duration = Duration::from_millis(50);
// a picture older than this when it is taken is read again,
const MAX_AGE: Duration = Duration::from_millis(10);
// and how long the caller waits for X before it reports that nothing changed.
const WAIT: Duration = Duration::from_secs(1);
const REPORT: Duration = Duration::from_secs(5);

// At 1080p on Nano a synchronous read starting at the same time as the next
// draw can leave root DAMAGE arriving on alternate refreshes. Try moving the
// read past the draw, but stop quickly if this really is a 30 Hz source.
#[derive(Default)]
struct NanoCadence {
    slow: u8,
    shifted: u8,
    fast: u8,
}

impl NanoCadence {
    fn for_screen(w: u16, h: u16) -> Option<Self> {
        if (w, h) != (1920, 1080) {
            return None;
        }
        let model = match std::fs::read("/proc/device-tree/model") {
            Ok(model) => model,
            Err(e) => {
                log::trace!("X11: Jetson model unavailable: {}", e);
                return None;
            }
        };
        let name = model.strip_suffix(&[0]).unwrap_or(&model);
        (name == b"NVIDIA Jetson Nano" || name.starts_with(b"NVIDIA Jetson Nano "))
            .then(Self::default)
    }

    fn report(&mut self, since_read: Duration) {
        match since_read.as_millis() {
            27..=38 => {
                self.slow = self.slow.saturating_add(1);
                if self.slow == 2 {
                    self.shifted = 18;
                } else if self.slow >= 6 {
                    self.shifted = 0;
                    self.fast = 0;
                }
            }
            11..=22 => {
                // Occasional short gaps also occur on a real 30 Hz source.
                if self.slow >= 6 {
                    self.fast += 1;
                    if self.fast < 3 {
                        return;
                    }
                }
                self.slow = 0;
                self.shifted = self.shifted.saturating_sub(1);
            }
            _ => *self = Self::default(),
        }
    }

    fn delay(&self) -> Duration {
        Duration::from_millis(if self.shifted > 0 { 2 } else { 0 })
    }
}

// poll() takes whole milliseconds. Use the same rounding when comparing two read times.
fn poll_ms(now: Instant, at: Instant) -> libc::c_int {
    let delay = at.saturating_duration_since(now);
    if delay <= Duration::from_micros(200) {
        return 0;
    }
    ((delay.as_micros() + 999) / 1000).min(1000) as libc::c_int
}

struct Segment {
    shmid: i32,
    buffer: *const u8,
    removed: bool,
}

impl Segment {
    fn new(size: usize) -> io::Result<Segment> {
        unsafe {
            let shmid = libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o777);
            if shmid == -1 {
                return Err(io::Error::last_os_error());
            }
            let buffer = libc::shmat(shmid, ptr::null(), libc::SHM_RDONLY) as *const u8;
            if buffer as isize == -1 {
                let e = io::Error::last_os_error();
                libc::shmctl(shmid, libc::IPC_RMID, ptr::null_mut());
                return Err(e);
            }
            Ok(Segment {
                shmid,
                buffer,
                removed: false,
            })
        }
    }

    // Marked for removal, the segment goes away with its last user, also when this process is
    // killed. To be called once X has it attached.
    fn remove(&mut self) {
        if !self.removed {
            unsafe {
                libc::shmctl(self.shmid, libc::IPC_RMID, ptr::null_mut());
            }
            self.removed = true;
        }
    }
}

impl Drop for Segment {
    fn drop(&mut self) {
        self.remove();
        unsafe {
            libc::shmdt(self.buffer as *mut _);
        }
    }
}

struct Grab {
    segment: usize,
    changed: bool,
    reported: Instant, // when the change was reported, or the read began
    done: Instant,
    took: Duration,
}

#[derive(Default)]
struct State {
    stop: bool,
    dead: bool,   // the reading thread has lost its X connection
    events: bool, // reads follow damage reports; otherwise the caller's interval
    reading: bool,
    grab: Option<Grab>,
    latest: Option<usize>, // segment with the last picture handed out
    last_take: Option<Instant>,
    interval: Option<Duration>, // between the caller's last two takes
    took: Duration,             // the last read
    // Following reports:
    dirty: bool,                  // damage reported since the last read began,
    dirty_since: Option<Instant>, // the first of it then
    waiting: bool,                // the caller is waiting for a picture
    deadline: Option<Instant>,    // end of this frame interval, even without a take
    duplicates: u8,               // consecutive unchanged reads prompted by reports
    deferring: bool,              // stays set until this read finishes, even across log intervals
    // Timed by the caller:
    not_before: Option<Instant>, // a read is wanted, from then on
    // Since the last report in the log:
    reads: u32,
    new: u32,
    rereads: u32,
    unreported: u32,
    read_us: u64,
    deferred: u32,
    deferred_new: u32,
}

impl State {
    // The picture that waits to be taken, if it is a new one.
    fn stock(&self) -> Option<usize> {
        self.grab.as_ref().filter(|g| g.changed).map(|g| g.segment)
    }

    // With sparse changes, the time between takes can span many calls to frame().
    // Bound the delay from the first report, including at low requested frame rates.
    fn after_duplicates(&self, now: Instant, last_end: Instant) -> Instant {
        if self.duplicates < DUPLICATE_LIMIT {
            return now;
        }
        let (Some(first), Some(deadline)) = (self.dirty_since, self.deadline) else {
            return now;
        };
        if first > last_end + MIN_GAP {
            return now; // an isolated repaint
        }
        deadline
            .checked_sub(self.took + MARGIN)
            .unwrap_or(now)
            .min(first + MIN_GAP)
            .max(now)
    }

    // Only count a read once, even if several reports or pipe wakeups interrupt the wait.
    fn read_timeout(&mut self, now: Instant, regular: Instant, at: Instant) -> libc::c_int {
        let ms = poll_ms(now, at);
        if at > regular && ms > poll_ms(now, regular) {
            self.deferring = true;
        }
        ms
    }

    fn record_read(&mut self, result: Option<bool>, check: bool, reread: bool) {
        let changed = result == Some(true);
        let reported = self.events && !check && !reread;
        self.duplicates = if reported && result == Some(false) {
            self.duplicates.saturating_add(1)
        } else {
            0
        };
        self.reads += 1;
        self.new += changed as u32;
        self.rereads += reread as u32;
        if self.deferring && reported {
            self.deferred += 1;
            self.deferred_new += changed as u32;
        }
        self.deferring = false;
    }

    // When a newer picture is read while one still waits to be taken.
    fn refresh_at(&self, now: Instant) -> Instant {
        match (self.last_take, self.interval) {
            (Some(taken), Some(interval)) => {
                taken + interval.saturating_sub(self.took + MARGIN)
            }
            _ => now,
        }
    }
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar, // for the caller; the thread is woken through its pipe
}

// What the reading thread works with. The segments outlive it: Ahead joins the thread before it
// lets go of them.
struct Reader {
    c: *mut xcb_connection_t,
    damage_event: Option<u8>,
    root: xcb_window_t,
    rect: (i16, i16, u16, u16),
    xcbid: [u32; SEGMENTS],
    buffer: [*const u8; SEGMENTS],
    size: usize,
    pipe: libc::c_int,
    shared: Arc<Shared>,
}

unsafe impl Send for Reader {}

impl Reader {
    // Takes what X has sent. True: a damage report was among it.
    unsafe fn damaged(&self) -> bool {
        let mut damaged = false;
        loop {
            let event = xcb_poll_for_event(self.c);
            if event.is_null() {
                break;
            }
            if Some(*(event as *const u8) & 0x7f) == self.damage_event {
                damaged = true;
            }
            libc::free(event);
        }
        damaged
    }

    // Sleeps until X sends something, the caller writes to the pipe, or the time is up.
    unsafe fn sleep(&self, fd: libc::c_int, ms: libc::c_int) {
        let mut fds = [
            libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.pipe,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        libc::poll(fds.as_mut_ptr(), 2, ms);
        if fds[1].revents != 0 {
            let mut bytes = [0u8; 64];
            while libc::read(self.pipe, bytes.as_mut_ptr() as *mut _, bytes.len()) > 0 {}
        }
    }

    // A missing reply is not evidence of a duplicate.
    unsafe fn read(&self, target: usize, reference: Option<usize>) -> Option<bool> {
        let cookie = xcb_shm_get_image_unchecked(
            self.c,
            self.root,
            self.rect.0,
            self.rect.1,
            self.rect.2,
            self.rect.3,
            !0,
            XCB_IMAGE_FORMAT_Z_PIXMAP,
            self.xcbid[target],
            0,
        );
        let reply = xcb_shm_get_image_reply(self.c, cookie, ptr::null_mut());
        if reply.is_null() {
            return None;
        }
        libc::free(reply as *mut _);
        Some(match reference {
            Some(reference) => {
                slice::from_raw_parts(self.buffer[target], self.size)
                    != slice::from_raw_parts(self.buffer[reference], self.size)
            }
            None => true,
        })
    }

    unsafe fn run(self) {
        let fd = xcb_get_file_descriptor(self.c);
        let mut cadence = NanoCadence::for_screen(self.rect.2, self.rect.3);
        let mut last_start: Option<Instant> = None;
        let mut last_end = Instant::now();
        // When the checks found changes without a report, within UNREPORTED_WINDOW.
        let mut unreported: VecDeque<Instant> = VecDeque::new();
        // A change found without a report, and when; its report may still be on its way.
        let mut suspect: Option<Instant> = None;
        // Where reports come early (see SETTLE): the next read again, whether it follows a change
        // and how many came before it since, and whether the read about to start is one of those.
        let mut settle = EARLY_REPORTS.load(Ordering::Relaxed);
        let mut reread: Option<Instant> = None;
        let mut after_change = false;
        let mut step = 0u32;
        let mut rereading = false;
        loop {
            // First what xcb already holds: a reply read from the socket brings events with it,
            // which the socket then no longer announces.
            let damaged = self.damaged();
            let gone = xcb_connection_has_error(self.c) != 0;
            let now = Instant::now();
            let mut state = self.shared.state.lock().unwrap();
            if state.stop {
                break;
            }
            if gone {
                log::info!("X11 capture: the X connection is gone");
                state.dead = true;
                self.shared.wake.notify_all();
                break;
            }
            if damaged {
                if !state.dirty && !settle {
                    if let (Some(cadence), Some(last)) = (&mut cadence, last_start) {
                        cadence.report(now.saturating_duration_since(last));
                    }
                }
                state.dirty = true;
                state.dirty_since.get_or_insert(now);
                suspect = None;
                reread = None;
                rereading = false;
            }
            if suspect.map(|t| now >= t + REPORT_GRACE).unwrap_or(false) {
                suspect = None;
                state.unreported += 1;
                if !settle && state.events {
                    settle = true;
                    EARLY_REPORTS.store(true, Ordering::Relaxed);
                    log::info!(
                        "X11 capture: the screen changed after its report, a changed picture is read again shortly after from now on"
                    );
                } else if state.events {
                    unreported.push_back(now);
                    while unreported
                        .front()
                        .map(|t| now.duration_since(*t) > UNREPORTED_WINDOW)
                        .unwrap_or(false)
                    {
                        unreported.pop_front();
                    }
                    if unreported.len() >= UNREPORTED_LIMIT {
                        state.events = false;
                        reread = None;
                        log::warn!(
                            "X11 capture: {} changes of the screen were not reported within {}s, reads are timed by the capture loop from now on",
                            unreported.len(),
                            UNREPORTED_WINDOW.as_secs()
                        );
                    }
                }
            }
            if let Some(t) = reread {
                if now + Duration::from_micros(200) >= t {
                    reread = None;
                    if state.events && !state.dirty {
                        state.dirty = true;
                        state.dirty_since.get_or_insert(t);
                        rereading = true;
                    }
                }
            }
            // When to read, and whether that read is the check without a report.
            let (at, check) = if state.events {
                if state.dirty {
                    let at = if state.grab.is_none() || state.waiting {
                        now
                    } else {
                        state.refresh_at(now)
                    };
                    (last_start.map(|t| at.max(t + MIN_GAP)).unwrap_or(at), false)
                } else if state.grab.is_none() {
                    (last_end + CHECK_EVERY, true)
                } else {
                    (now + CHECK_EVERY, false)
                }
            } else {
                (state.not_before.unwrap_or(now + WAIT), false)
            };
            // Where reports come early, not at once after one.
            let at = match state.dirty_since {
                Some(t) if settle && state.events && state.dirty && !rereading => {
                    at.max(t + AFTER_REPORT)
                }
                Some(t) if state.events && !settle && !rereading => {
                    match &cadence {
                        Some(cadence) => at.max(t + cadence.delay()),
                        None => at,
                    }
                }
                _ => at,
            };
            // Compare with the ordinary schedule, including MIN_GAP and AFTER_REPORT.
            let regular = at;
            let at = if state.events && state.dirty && !rereading && state.grab.is_none() {
                at.max(state.after_duplicates(now, last_end))
            } else {
                at
            };
            let at = suspect.map(|t| at.min(t + REPORT_GRACE)).unwrap_or(at);
            // A re-read still to come is waited for; one that is due made the screen dirty above.
            let (at, check) = match reread {
                Some(t) if t < at => (t, false),
                _ => (at, check),
            };
            let ms = state.read_timeout(now, regular, at);
            if ms > 0 {
                drop(state);
                self.sleep(fd, ms);
                continue;
            }
            if !state.events {
                // Timed by the caller, a picture it has not taken is one it threw away.
                state.grab = None;
            }
            // The newest picture so far, and a segment that holds neither that nor the one the
            // caller is looking at. The caller may take the waiting picture during the read;
            // both stay untouched.
            let stock = state.stock();
            let reference = stock.or(state.latest);
            let target = (0..SEGMENTS)
                .find(|i| Some(*i) != stock && Some(*i) != state.latest)
                .unwrap_or(0);
            let reported = state.dirty_since.take().unwrap_or(now);
            state.dirty = false;
            state.not_before = None;
            state.reading = true;
            let was_reread = std::mem::replace(&mut rereading, false);
            drop(state);

            let started = Instant::now();
            let result = self.read(target, reference);
            let changed = result == Some(true);
            let done = Instant::now();
            last_start = Some(started);
            last_end = done;
            // A change the check found: was its report just late?
            let late = check && changed && self.damaged();
            if check && changed && !late {
                suspect = Some(done);
            }
            if settle && !check {
                if changed {
                    step = if was_reread && after_change { step + 1 } else { 0 };
                    after_change = true;
                    reread = (step < SETTLE_STEPS).then(|| done + SETTLE * (1 << step));
                } else if !was_reread {
                    // The change reported is not on the screen yet.
                    after_change = false;
                    reread = Some(done + AFTER_REPORT);
                } else {
                    reread = None;
                }
            }

            let mut state = self.shared.state.lock().unwrap();
            state.reading = false;
            state.took = done - started;
            state.record_read(result, check, was_reread);
            state.read_us += state.took.as_micros() as u64;
            if late {
                state.dirty = true;
                state.dirty_since.get_or_insert(done);
            }
            // Following reports, only a new picture is worth handing out, and it replaces one
            // that still waits; timed by the caller, it also has to learn that nothing changed.
            if changed || !state.events {
                state.grab = Some(Grab {
                    segment: target,
                    changed,
                    reported,
                    done,
                    took: done - started,
                });
            }
            self.shared.wake.notify_all();
        }
        xcb_disconnect(self.c);
        libc::close(self.pipe);
    }
}

pub struct Ahead {
    shared: Arc<Shared>,
    thread: Option<thread::JoinHandle<()>>,
    pipe: libc::c_int, // wakes the thread
    buffer: [*const u8; SEGMENTS],
    size: usize,
    wait: Duration, // how long a call may wait for a new picture
    taken: u32,
    again: u32,
    waited_us: u64,
    age_us: u64,
    since: Instant,
    quiet_periods: u8,
    // Dropped after the thread is joined, see Drop.
    _segments: Vec<Segment>,
}

impl Ahead {
    pub fn new(root: xcb_window_t, rect: (i16, i16, u16, u16), size: usize) -> Option<Ahead> {
        if std::env::var(ENV_SWITCH).map(|v| v == "0").unwrap_or(false) {
            return None;
        }
        unsafe {
            let mut segments = Vec::new();
            for _ in 0..SEGMENTS {
                match Segment::new(size) {
                    Ok(segment) => segments.push(segment),
                    Err(e) => {
                        log::warn!(
                            "X11: the screen is not read on its own thread, shared memory: {}",
                            e
                        );
                        return None;
                    }
                }
            }
            // A connection of its own: the reports arrive on it, and nothing else waits on it.
            let c = xcb_connect(ptr::null(), ptr::null_mut());
            if c.is_null() {
                return None;
            }
            if xcb_connection_has_error(c) != 0 {
                xcb_disconnect(c);
                return None;
            }
            let mut xcbid = [0u32; SEGMENTS];
            let mut buffer = [ptr::null::<u8>(); SEGMENTS];
            for i in 0..SEGMENTS {
                xcbid[i] = xcb_generate_id(c);
                buffer[i] = segments[i].buffer;
                xcb_shm_attach(c, xcbid[i], segments[i].shmid as u32, 0);
            }
            // A round trip, after which X has attached them.
            let reply = xcb_shm_query_version_reply(c, xcb_shm_query_version(c), ptr::null_mut());
            if reply.is_null() {
                log::warn!("X11: the screen is not read on its own thread, no MIT-SHM");
                xcb_disconnect(c);
                return None;
            }
            libc::free(reply as *mut _);
            for segment in segments.iter_mut() {
                segment.remove();
            }

            let damage_event = damage_extension(c).map(|(major, first_event)| {
                // The server accepts nothing else from the extension before the version is negotiated.
                send_extension_request(c, major, DAMAGE_QUERY_VERSION, &[1, 1], true);
                let damage = xcb_generate_id(c);
                send_extension_request(
                    c,
                    major,
                    DAMAGE_CREATE,
                    &[damage, root, DAMAGE_REPORT_RAW_RECTANGLES],
                    false,
                );
                first_event
            });
            xcb_flush(c);

            let mut pipe = [0 as libc::c_int; 2];
            if libc::pipe2(pipe.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) != 0 {
                log::warn!(
                    "X11: the screen is not read on its own thread, pipe: {}",
                    io::Error::last_os_error()
                );
                xcb_disconnect(c);
                return None;
            }
            let shared = Arc::new(Shared {
                state: Mutex::new(State {
                    events: damage_event.is_some(),
                    // The first picture is read without waiting for a report.
                    dirty: true,
                    ..Default::default()
                }),
                wake: Condvar::new(),
            });
            let reader = Reader {
                c,
                damage_event,
                root,
                rect,
                xcbid,
                buffer,
                size,
                pipe: pipe[0],
                shared: shared.clone(),
            };
            let thread = match thread::Builder::new()
                .name("x11-capture".to_owned())
                .spawn(move || reader.run())
            {
                Ok(t) => t,
                Err(e) => {
                    log::warn!("X11: the screen is not read on its own thread: {}", e);
                    xcb_disconnect(c);
                    libc::close(pipe[0]);
                    libc::close(pipe[1]);
                    return None;
                }
            };
            log::info!(
                "X11: the screen is read on its own thread, {}",
                if damage_event.is_some() {
                    "when X reports a change"
                } else {
                    "timed by the capture loop (no DAMAGE extension)"
                }
            );
            Some(Ahead {
                shared,
                thread: Some(thread),
                pipe: pipe[1],
                buffer,
                size,
                wait: Duration::from_millis(0),
                taken: 0,
                again: 0,
                waited_us: 0,
                age_us: 0,
                since: Instant::now(),
                quiet_periods: 0,
                _segments: segments,
            })
        }
    }

    /// How long `frame` may wait for a new picture; the capture loop's frame interval.
    pub fn set_wait(&mut self, wait: Duration) {
        self.wait = wait.min(MAX_BLOCK);
    }

    fn wake_thread(&self) {
        unsafe {
            libc::write(self.pipe, [1u8].as_ptr() as *const _, 1);
        }
    }

    fn report(&mut self, state: &mut State) {
        let secs = self.since.elapsed();
        if secs < REPORT {
            return;
        }
        // Always close the five-second window. Otherwise the first active
        // report after a long pause would mix motion with idle samples.
        if report_due(&mut self.quiet_periods, state.new != 0 || self.taken != 0) {
            self.log_report(state, secs);
        }
        state.reads = 0;
        state.new = 0;
        state.rereads = 0;
        state.unreported = 0;
        state.read_us = 0;
        state.deferred = 0;
        state.deferred_new = 0;
        self.taken = 0;
        self.again = 0;
        self.waited_us = 0;
        self.age_us = 0;
        self.since = Instant::now();
    }

    fn log_report(&self, state: &State, secs: Duration) {
        log::info!(
            "X11 capture ({}): {} reads ({} new, {} again after a change, {} unreported) and {} handed out in {:.1}s, read avg {:.1} ms, waited avg {:.1} ms, age avg {:.1} ms, {} waited for a newer one, {} deferred ({} new)",
            if state.events { "on reports" } else { "timed" },
            state.reads,
            state.new,
            state.rereads,
            state.unreported,
            self.taken,
            secs.as_secs_f64(),
            state.read_us as f64 / state.reads.max(1) as f64 / 1000.0,
            self.waited_us as f64 / self.taken.max(1) as f64 / 1000.0,
            self.age_us as f64 / self.taken.max(1) as f64 / 1000.0,
            self.again,
            state.deferred,
            state.deferred_new
        );
    }

    pub fn frame(&mut self) -> io::Result<&[u8]> {
        let called = Instant::now();
        let shared = self.shared.clone();
        let mut state = shared.state.lock().unwrap();
        if state.dead {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        if state.events {
            // Never move a pending read to a later interval, even if this call races it.
            if !state.dirty {
                state.deadline = Some(called + self.wait);
            }
            // The picture that waits, if any, and whether it is worth waiting for a newer one.
            let had = state.grab.as_ref().map(|g| g.done);
            let stale = had
                .map(|done| called.saturating_duration_since(done) > MAX_STALE)
                .unwrap_or(true);
            if stale && (had.is_none() || state.dirty || state.reading) {
                if had.is_some() {
                    self.again += 1;
                }
                state.waiting = true;
                if state.dirty && !state.reading {
                    self.wake_thread();
                }
                let deadline = called + self.wait;
                while state.events && !state.dead {
                    if state.grab.as_ref().map(|g| g.done) != had {
                        break; // a newer picture
                    }
                    if had.is_some() && !state.dirty && !state.reading {
                        break; // the read found nothing new
                    }
                    let left = match deadline.checked_duration_since(Instant::now()) {
                        Some(left) if left > Duration::from_micros(100) => left,
                        _ => break,
                    };
                    state = shared.wake.wait_timeout(state, left).unwrap().0;
                }
                state.waiting = false;
            }
        } else {
            // A picture that has been lying around is not the screen any more.
            if let Some(g) = state.grab.as_ref() {
                if called.saturating_duration_since(g.done) > MAX_AGE {
                    state.grab = None;
                    self.again += 1;
                }
            }
            if state.grab.is_none() {
                if !state.reading {
                    // Not read yet (first call, put off for later, or just thrown away): now.
                    state.not_before = Some(called);
                    self.wake_thread();
                }
                while state.grab.is_none() && !state.dead {
                    let left = match WAIT.checked_sub(called.elapsed()) {
                        Some(left) => left,
                        // X is not answering. The read stays under way and is picked up later.
                        None => break,
                    };
                    state = shared.wake.wait_timeout(state, left).unwrap().0;
                }
            }
        }
        let grab = match state.grab.take() {
            Some(grab) => grab,
            None => {
                self.report(&mut state);
                return Err(io::ErrorKind::WouldBlock.into());
            }
        };
        let taken = Instant::now();
        if grab.changed {
            state.latest = Some(grab.segment);
        }
        let interval = state
            .last_take
            .and_then(|t| taken.checked_duration_since(t));
        state.last_take = Some(taken);
        state.interval = interval.filter(|i| *i <= MAX_INTERVAL);
        if !state.events {
            // Have the next read end shortly before the next call, going by the last interval.
            let lead = interval
                .and_then(|i| i.checked_sub(grab.took + MARGIN))
                .unwrap_or_default()
                .min(MAX_LEAD);
            state.not_before = Some(taken + lead);
            self.wake_thread();
        }
        self.taken += 1;
        self.waited_us += (taken - called).as_micros() as u64;
        self.age_us += taken.saturating_duration_since(grab.reported).as_micros() as u64;
        self.report(&mut state);
        drop(state);

        if !grab.changed {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        Ok(unsafe { slice::from_raw_parts(self.buffer[grab.segment], self.size) })
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().stop = true;
        self.wake_thread();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        unsafe {
            libc::close(self.pipe);
        }
    }
}

// Keep the first idle interval, then one sample per minute until motion resumes.
fn report_due(quiet_periods: &mut u8, active: bool) -> bool {
    if active {
        *quiet_periods = 0;
        return true;
    }
    let due = *quiet_periods == 0;
    *quiet_periods = (*quiet_periods + 1) % 12;
    due
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nano_moves_reads_only_for_a_burst_of_alternate_refreshes() {
        let mut timing = NanoCadence::default();
        let mut delay = |ms| {
            timing.report(Duration::from_millis(ms));
            timing.delay().as_millis()
        };
        assert_eq!([16, 33, 16, 33, 33, 16, 16, 80].map(&mut delay), [0, 0, 0, 0, 2, 2, 2, 0]);
        assert_eq!([33; 6].map(&mut delay), [0, 2, 2, 2, 2, 0]);
        assert_eq!([16, 16, 33, 33].map(&mut delay), [0; 4]);
        assert_eq!([16, 16, 16, 33, 33].map(&mut delay), [0, 0, 0, 0, 2]);
    }

    #[test]
    fn idle_logging_keeps_the_first_sample_and_resumes_immediately() {
        let mut quiet = 0;
        assert!(report_due(&mut quiet, false));
        for _ in 0..11 {
            assert!(!report_due(&mut quiet, false));
        }
        assert!(report_due(&mut quiet, false));
        assert!(report_due(&mut quiet, true));
        assert!(report_due(&mut quiet, true));
        assert!(report_due(&mut quiet, false));
        assert!(!report_due(&mut quiet, false));
    }

    #[test]
    fn a_burst_after_duplicates_keeps_the_first_read_deadline() {
        let ms = Duration::from_millis;
        let first = Instant::now();
        let mut state = State {
            dirty_since: Some(first),
            deadline: Some(first + ms(13)),
            took: ms(5),
            duplicates: DUPLICATE_LIMIT,
            ..Default::default()
        };
        let due = first + ms(6);
        assert_eq!(state.after_duplicates(first, first), due);
        assert_eq!(state.after_duplicates(first + ms(3), first), due);
        state.deadline = Some(first + ms(100));
        assert_eq!(state.after_duplicates(first, first), first + MIN_GAP);
    }

    #[test]
    fn isolated_or_already_due_reports_are_not_delayed() {
        let last = Instant::now();
        let now = last + Duration::from_millis(50);
        let mut state = State {
            dirty_since: Some(now),
            deadline: Some(now + Duration::from_millis(16)),
            duplicates: DUPLICATE_LIMIT,
            ..Default::default()
        };
        assert_eq!(state.after_duplicates(now, last), now);
        state.deadline = Some(now + MARGIN);
        assert_eq!(state.after_duplicates(now, now), now);
    }

    #[test]
    fn only_consecutive_duplicates_enable_grouping_and_a_change_ends_it() {
        let now = Instant::now();
        let mut state = State {
            events: true,
            dirty_since: Some(now),
            deadline: Some(now + Duration::from_millis(16)),
            ..Default::default()
        };
        state.record_read(Some(false), false, false);
        assert_eq!(state.after_duplicates(now, now), now);
        state.record_read(Some(false), false, false);
        assert_eq!(state.after_duplicates(now, now), now + MIN_GAP);
        for _ in 0..300 {
            state.record_read(Some(false), false, false);
        }
        assert_eq!(state.after_duplicates(now, now), now + MIN_GAP);
        state.record_read(Some(true), false, false);
        assert_eq!(state.after_duplicates(now, now), now);
    }

    #[test]
    fn checks_rereads_and_missing_replies_break_the_run() {
        let mut state = State {
            events: true,
            ..Default::default()
        };
        for (result, check, reread) in [
            (Some(false), true, false),
            (Some(false), false, true),
            (Some(true), false, true),
            (None, false, false),
        ] {
            state.record_read(Some(false), false, false);
            state.record_read(result, check, reread);
            assert_eq!(state.duplicates, 0);
        }
        state.events = false;
        state.record_read(Some(false), false, false);
        assert_eq!(state.duplicates, 0);
    }

    #[test]
    fn ordinary_waits_and_rounding_are_not_counted_as_deferrals() {
        let now = Instant::now();
        let mut state = State {
            events: true,
            ..Default::default()
        };
        let usual = now + AFTER_REPORT;
        assert_eq!(state.read_timeout(now, usual, usual), 4);
        assert_eq!(state.read_timeout(now, now + MIN_GAP, now + MIN_GAP), 8);
        let same_ms = usual - Duration::from_micros(400);
        assert_eq!(state.read_timeout(now, same_ms, usual), 4);
        assert_eq!(
            state.read_timeout(now, now, now + Duration::from_micros(200)),
            0
        );
        state.record_read(Some(true), false, false);
        assert_eq!((state.deferred, state.deferred_new), (0, 0));
    }

    #[test]
    fn count_each_deferred_read_once_when_it_finishes() {
        let now = Instant::now();
        let mut state = State {
            events: true,
            ..Default::default()
        };
        let due = now + MIN_GAP;
        assert_eq!(state.read_timeout(now, now + AFTER_REPORT, due), 8);
        assert_eq!(
            state.read_timeout(now + AFTER_REPORT, now + AFTER_REPORT, due),
            4
        );
        assert_eq!(state.read_timeout(due, due, due), 0);
        assert_eq!(state.deferred, 0);
        state.record_read(Some(true), false, false);
        state.record_read(Some(true), false, false);
        assert_eq!((state.deferred, state.deferred_new), (1, 1));
        state.read_timeout(now, now, due);
        state.record_read(Some(false), false, false);
        assert_eq!((state.deferred, state.deferred_new), (2, 1));
        assert_eq!((state.reads, state.new), (3, 2));
    }
}
