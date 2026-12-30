//! C++ owns the COM objects for a single device, all on this MTA thread.
//! A process tap is always an explicit opt-in. It must never fall back to
//! device loopback, even when the app exits between selection and starting.
use super::{thread, Arc, AtomicBool, Com, Ordering};
use hbb_common::{
    anyhow::{ensure, Context},
    ResultType,
};
use std::{ffi::c_void, ptr, sync::mpsc, time::Duration};

extern "C" {
    fn rd_mic_app_name(pid: u32, birth: *mut u64, name: *mut u16, cap: u32) -> i32;
    fn rd_mic_open(
        id: *const u16,
        render: i32,
        pid: u32,
        birth: u64,
        stream: *mut *mut c_void,
        channels: *mut u32,
    ) -> i32;
    fn rd_mic_close(stream: *mut c_void);
    fn rd_mic_wait(stream: *mut c_void, data: *mut f32, capacity: u32) -> i32;
    fn rd_mic_write(stream: *mut c_void, data: *const f32, frames: u32) -> i32;
}

pub(super) fn application(pid: u32) -> Option<(u64, String)> {
    let mut buf = [0u16; 260];
    let mut created = 0;
    if unsafe { rd_mic_app_name(pid, &mut created, buf.as_mut_ptr(), buf.len() as u32) } == 0 {
        return None;
    }
    let n = buf.iter().position(|v| *v == 0)?;
    Some((created, String::from_utf16(&buf[..n]).ok()?))
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { rd_mic_close(self.0) };
    }
}

pub(super) enum Source {
    Device(String),
    Application(u32, u64),
    Render(String),
}

pub(super) struct Worker {
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

impl Worker {
    pub(super) fn start(
        source: Source,
        failed: Arc<AtomicBool>,
        mut io: impl FnMut(&mut [f32], usize) + Send + 'static,
    ) -> ResultType<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let closing = stop.clone();
        let (tx, rx) = mpsc::channel();
        let render = matches!(source, Source::Render(_));
        let worker = thread::Builder::new()
            .name("mic-wasapi".into())
            .spawn(move || {
                let Ok(_com) = Com::init() else { return };
                let (id, pid, birth) = match source {
                    Source::Application(pid, birth) => (Vec::new(), pid, birth),
                    Source::Render(id) | Source::Device(id) => {
                        (id.encode_utf16().chain([0]).collect(), 0, 0)
                    }
                };
                let raw_id = if id.is_empty() {
                    ptr::null()
                } else {
                    id.as_ptr()
                };
                let mut raw = ptr::null_mut();
                let mut channels = 0u32;
                let mut buffer = vec![0f32; 8192 * 2];
                // SAFETY: the endpoint string stays alive, and open writes an
                // owned stream only on S_OK. It holds no Rust pointers.
                let hr = unsafe {
                    rd_mic_open(raw_id, render as i32, pid, birth, &mut raw, &mut channels)
                };
                if hr != 0 || raw.is_null() {
                    let _ = tx.send(hr);
                    return;
                }
                let stream = Handle(raw);
                if !(1..=2).contains(&channels) || tx.send(0).is_err() {
                    return;
                }
                while !closing.load(Ordering::Acquire) && !failed.load(Ordering::Relaxed) {
                    // The native side bounds reads to the supplied float count.
                    let frames =
                        unsafe { rd_mic_wait(stream.0, buffer.as_mut_ptr(), buffer.len() as u32) };
                    if frames < 0 || frames as usize > buffer.len() / channels as usize {
                        failed.store(true, Ordering::Relaxed);
                        break;
                    }
                    if frames == 0 || closing.load(Ordering::Acquire) {
                        continue;
                    }
                    let n = frames as usize * channels as usize;
                    io(&mut buffer[..n], channels as usize);
                    if render
                        && unsafe { rd_mic_write(stream.0, buffer.as_ptr(), frames as u32) } != 0
                    {
                        failed.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            })?;
        let controller = Self {
            stop,
            thread: Some(worker),
        };
        let status = rx
            .recv_timeout(Duration::from_secs(3))
            .context("WASAPI initialization failed")?;
        ensure!(status == 0, "WASAPI route unavailable ({status:#x})");
        Ok(controller)
    }
}
