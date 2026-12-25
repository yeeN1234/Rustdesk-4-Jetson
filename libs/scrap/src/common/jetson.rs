// Tegra hardware VP8 / H.264 / H.265 encoding for Jetson boards running L4T:
// appsrc -> nvvidconv -> nvv4l2vp8enc | nvv4l2h264enc | nvv4l2h265enc -> appsink.
//
// VP8 replaces libvpx behind EncoderCfg::VPX; H.264 and H.265 come in through
// EncoderCfg::JETSON.
//
// A frame that is merely late is waited for (FRAME_TIMEOUT_MS). A frame that
// fails gets a new pipeline and is encoded again, so a single bad frame costs a
// keyframe and not the codec. Only when that fails too, or it keeps happening
// (MAX_RESTARTS in RESTART_WINDOW), does encode_to_message return
// ENCODE_NEED_SWITCH: the video service calls disable() and rebuilds its
// encoder, and the codec that failed is not used again in this process.
//
// Environment switches, read once: RUSTDESK_JETSON_VP8=0 keeps libvpx for VP8,
// RUSTDESK_JETSON_H26X=0 hides H.264 and H.265.
use crate::{
    codec::{base_bitrate, EncoderApi, EncoderCfg, ENCODE_NEED_SWITCH},
    vpxcodec::{VpxEncoder, VpxVideoCodecId},
    CodecFormat, EncodeInput, EncodeYuvFormat, Pixfmt,
};
use base::message_proto::{EncodedVideoFrame, EncodedVideoFrames, VideoFrame};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app::{AppSink, AppSrc};
use hbb_common::{anyhow::anyhow, bytes::Bytes, log, ResultType};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static VP8_FAILED: AtomicBool = AtomicBool::new(false);
static H26X_FAILED: AtomicBool = AtomicBool::new(false);

fn env_off(name: &str) -> bool {
    std::env::var(name).map_or(false, |v| v == "0")
}

lazy_static::lazy_static! {
    // (vp8, h264, h265) encoder elements present on this machine.
    static ref PRESENT: (bool, bool, bool) = {
        if gst::init().is_err() {
            (false, false, false)
        } else {
            let has = |name: &str| gst::ElementFactory::find(name).is_some();
            let h26x = !env_off("RUSTDESK_JETSON_H26X");
            (
                !env_off("RUSTDESK_JETSON_VP8") && has("nvv4l2vp8enc"),
                h26x && has("nvv4l2h264enc"),
                h26x && has("nvv4l2h265enc"),
            )
        }
    };
}

/// Hardware VP8 can be tried.
pub fn vp8_usable() -> bool {
    PRESENT.0 && !VP8_FAILED.load(Ordering::Relaxed)
}

/// (h264, h265) can be offered and negotiated right now.
pub fn available() -> (bool, bool) {
    if H26X_FAILED.load(Ordering::Relaxed) {
        (false, false)
    } else {
        (PRESENT.1, PRESENT.2)
    }
}

pub fn mark_h26x_failed() {
    H26X_FAILED.store(true, Ordering::Relaxed);
}

thread_local! {
    // Set when Encoder::new on this thread replaced an H.264/H.265 encoder that failed to
    // start with VP8.
    static INIT_FALLBACK: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

pub(crate) fn note_init_fallback() {
    INIT_FALLBACK.with(|f| f.set(true));
}

/// Whether the last Encoder::new on this thread fell back from H.264/H.265 to VP8.
/// Reading it clears it.
pub fn take_init_fallback() -> bool {
    INIT_FALLBACK.with(|f| f.replace(false))
}

// Fault injection for testing the fallback paths, compiled only with the
// `jetson-fault-test` feature. RUSTDESK_JETSON_FAULT=<codec>:<when>, where codec is
// vp8, h264 or h265 and when is `init` (creating the encoder fails), a frame
// number (encoding fails from that frame on), `every<n>` (every n-th frame fails,
// the frame after it does not), `delay<ms>` (the first frame of each pipeline comes
// out <ms> late) or `slow<ms>@<n>` (frame n comes out <ms> late).
#[cfg(feature = "jetson-fault-test")]
fn injected_spec(codec: Codec) -> Option<String> {
    let spec = std::env::var("RUSTDESK_JETSON_FAULT").unwrap_or_default();
    let mut it = spec.splitn(2, ':');
    let (target, when) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
    let name = match codec {
        Codec::Vp8 => "vp8",
        Codec::H264 => "h264",
        Codec::H265 => "h265",
    };
    if target != name {
        return None;
    }
    Some(when.to_owned())
}

#[cfg(feature = "jetson-fault-test")]
fn injected_fault(codec: Codec, frame: Option<u64>) -> bool {
    let when = match injected_spec(codec) {
        Some(when) => when,
        None => return false,
    };
    match frame {
        None => when == "init",
        Some(n) => match when.strip_prefix("every") {
            Some(every) => every.parse::<u64>().map_or(false, |every| every > 0 && n % every == 0),
            None => when.parse::<u64>().map_or(false, |at| n >= at),
        },
    }
}

#[cfg(feature = "jetson-fault-test")]
fn injected_first_frame_delay_ms(codec: Codec) -> Option<u64> {
    let when = injected_spec(codec)?;
    when.strip_prefix("delay")?.parse().ok()
}

// (ms, frame number)
#[cfg(feature = "jetson-fault-test")]
fn injected_slow_frame(codec: Codec) -> Option<(u64, u64)> {
    let when = injected_spec(codec)?;
    let mut it = when.strip_prefix("slow")?.splitn(2, '@');
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

#[derive(Debug, Clone)]
pub struct JetsonEncoderConfig {
    pub h265: bool,
    pub width: usize,
    pub height: usize,
    pub quality: f32,
    pub keyframe_interval: Option<usize>,
}

// I420 has one chroma sample for every 2x2 pixels.
fn size_supported(w: usize, h: usize) -> bool {
    w > 0 && h > 0 && w % 2 == 0 && h % 2 == 0
}

// Strides of Y and of U and V in GStreamer's default I420 layout, which is what appsrc
// buffers without a GstVideoMeta are taken to have: rows are padded to a multiple of 4
// bytes. There is no padding when the width is a multiple of 8.
fn i420_strides(w: usize) -> (usize, usize) {
    let round_up_4 = |x: usize| (x + 3) / 4 * 4;
    (round_up_4(w), round_up_4(w / 2))
}

/// The config for a negotiated H.264/H.265 session, or None when that codec is
/// not available here or cannot take this size. A size is not a failure of the
/// encoder: the codec stays available for the next one.
pub fn encoder_config(
    format: CodecFormat,
    width: usize,
    height: usize,
    quality: f32,
    keyframe_interval: Option<usize>,
) -> Option<EncoderCfg> {
    if !size_supported(width, height) {
        log::warn!("no Jetson encoder for {}x{}, encoding in software", width, height);
        return None;
    }
    let (h264, h265) = available();
    let h265 = match format {
        CodecFormat::H264 if h264 => false,
        CodecFormat::H265 if h265 => true,
        _ => return None,
    };
    Some(EncoderCfg::JETSON(JetsonEncoderConfig {
        h265,
        width,
        height,
        quality,
        keyframe_interval,
    }))
}

/// True when the first VCL NAL unit of an Annex-B access unit is an IDR/IRAP picture.
pub fn is_key(h265: bool, data: &[u8]) -> bool {
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            let header = data[i + 3];
            if h265 {
                let t = (header >> 1) & 0x3f;
                if t < 32 {
                    return (16..=23).contains(&t);
                }
            } else {
                let t = header & 0x1f;
                if t == 5 {
                    return true;
                }
                if (1..=4).contains(&t) {
                    return false;
                }
            }
            i += 4;
        } else {
            i += 1;
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Codec {
    Vp8,
    H264,
    H265,
}

// Only the NVMM link changes. appsrc still receives the same padded I420.
// On Nano this saves about 3 ms at 1080p. Orin showed no consistent gain.
fn prefer_nv12(codec: Codec, w: usize, h: usize, model: &[u8]) -> bool {
    codec == Codec::H265
        && (w, h) == (1920, 1080)
        && model.split(|&c| c == 0).next().map_or(false, |name| {
            name == b"NVIDIA Jetson Nano" || name.starts_with(b"NVIDIA Jetson Nano ")
        })
}

// libyuv produces limited-range BT.601. On Orin, implicit caps kept those
// I420 samples but signalled BT.709 in the H.265 stream.
fn prefer_bt601(codec: Codec, w: usize, h: usize, compatible: &[u8]) -> bool {
    codec == Codec::H265
        && (w, h) == (1920, 1080)
        && compatible.split(|&c| c == 0).any(|s| s == b"nvidia,tegra234")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nv12_is_limited_to_the_validated_nano_path() {
        let nano = b"NVIDIA Jetson Nano Developer Kit\0";
        assert!(prefer_nv12(Codec::H265, 1920, 1080, nano));
        assert!(!prefer_nv12(Codec::H265, 1280, 720, nano));
        assert!(!prefer_nv12(Codec::H264, 1920, 1080, nano));
        assert!(!prefer_nv12(Codec::Vp8, 1920, 1080, nano));
        for model in [
            "",
            "NVIDIA Jetson Orin Nano",
            "NVIDIA Jetson Orin NX",
            "NVIDIA Jetson NanoX",
        ] {
            assert!(!prefer_nv12(Codec::H265, 1920, 1080, model.as_bytes()));
        }
    }

    #[test]
    fn bt601_is_limited_to_orin_1080p_hevc() {
        let orin = b"nvidia,p3767-0001\0nvidia,tegra234\0";
        assert!(prefer_bt601(Codec::H265, 1920, 1080, orin));
        assert!(!prefer_bt601(Codec::H264, 1920, 1080, orin));
        assert!(!prefer_bt601(Codec::H265, 1280, 720, orin));
        assert!(!prefer_bt601(Codec::H265, 1920, 1080, b"nvidia,tegra210\0"));
    }

    #[test]
    fn retained_frames_cannot_block_or_corrupt_the_next_input() {
        gst::init().unwrap();
        let pool = Pipeline::input_pool(16).unwrap();
        let one = Pipeline::input_buffer(Some(&pool), &[1; 16]).unwrap();
        let two = Pipeline::input_buffer(Some(&pool), &[2; 16]).unwrap();
        let three = Pipeline::input_buffer(Some(&pool), &[3; 16]).unwrap();
        pool.set_active(false).unwrap();
        for (buf, n) in [(one, 1), (two, 2), (three, 3)] {
            assert_eq!(buf.map_readable().unwrap().as_slice(), &[n; 16]);
        }
    }
}

impl Codec {
    fn name(self) -> &'static str {
        match self {
            Codec::Vp8 => "Jetson VP8",
            Codec::H264 => "Jetson H264",
            Codec::H265 => "Jetson H265",
        }
    }

    // kbit/s for a quality ratio. VP8 follows VpxEncoder; H.264 and H.265 follow
    // the factors HwRamEncoder::calc_bitrate applies on desktop platforms.
    fn kbps(self, w: usize, h: usize, ratio: f32) -> u32 {
        let base = base_bitrate(w as _, h as _) as f32 * ratio;
        let extra = match self {
            Codec::Vp8 => 0.0,
            Codec::H264 => 1.0,
            Codec::H265 => 0.5,
        };
        let factor = if base > 2000.0 {
            1.0 + extra / (1.0 + (base - 2000.0) * 0.001)
        } else {
            1.0 + extra
        };
        ((base * factor) as u32).max(1)
    }
}

// Per-frame wall time of the hardware path, reported every 5 seconds.
struct Stats {
    since: Instant,
    frames: u32,
    total_us: u64,
    max_us: u64,
    bytes: u64,
    slow: u32, // took longer than SLOW_FRAME_MS
}

impl Stats {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            frames: 0,
            total_us: 0,
            max_us: 0,
            bytes: 0,
            slow: 0,
        }
    }

    fn add(&mut self, name: &str, us: u64, bytes: usize) {
        self.frames += 1;
        self.total_us += us;
        self.max_us = self.max_us.max(us);
        self.bytes += bytes as u64;
        if us > SLOW_FRAME_MS * 1000 {
            self.slow += 1;
            // The first one right away, the rest as a count in the report below.
            if self.slow == 1 {
                log::warn!("{}: a frame took {} ms", name, us / 1000);
            }
        }
        let secs = self.since.elapsed().as_secs_f64();
        if secs >= 5.0 {
            log::info!(
                "{} hw: {} frames in {:.1}s ({:.1} fps), encode avg {:.1} ms, max {:.1} ms, {} over {} ms, {:.0} kbit/s",
                name,
                self.frames,
                secs,
                self.frames as f64 / secs,
                self.total_us as f64 / self.frames as f64 / 1000.0,
                self.max_us as f64 / 1000.0,
                self.slow,
                SLOW_FRAME_MS,
                self.bytes as f64 * 8.0 / secs / 1000.0
            );
            *self = Self::new();
        }
    }
}

// A frame normally takes 10-60 ms. The first frame of a pipeline also allocates the
// encoder's buffers: about 50 ms at 1080p and 150 ms at 4K on an idle Nano, and over
// 300 ms while a desktop session is starting. A busy system can hold back a later
// frame the same way, so every frame gets the long wait; one that takes more than
// SLOW_FRAME_MS is logged and counted.
const FRAME_TIMEOUT_MS: u64 = 2000;
const SLOW_FRAME_MS: u64 = 300;
// A frame that fails gets a new pipeline, at most this many times in this long.
const MAX_RESTARTS: usize = 2;
const RESTART_WINDOW: Duration = Duration::from_secs(60);

struct Pipeline {
    pipe: gst::Pipeline,
    input: AppSrc,
    pool: Option<gst::BufferPool>,
    output: AppSink,
    encoder: gst::Element,
    frame_len: usize,
    warmed_up: bool, // has returned a frame
    #[cfg(feature = "jetson-fault-test")]
    fault_delay: Option<gst::Element>, // holds a frame back
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        let _ = self.pipe.set_state(gst::State::Null);
        if let Some(pool) = &self.pool {
            if let Err(e) = pool.set_active(false) {
                log::warn!("Jetson input pool shutdown failed: {}", e);
            }
        }
    }
}

impl Pipeline {
    fn new(codec: Codec, w: usize, h: usize, kbps: u32, keyint: Option<usize>) -> ResultType<Self> {
        Self::with_nvmm(codec, w, h, kbps, keyint, "I420", "")
    }

    fn initial(
        codec: Codec,
        w: usize,
        h: usize,
        kbps: u32,
        keyint: Option<usize>,
    ) -> ResultType<Self> {
        if codec == Codec::H265 && (w, h) == (1920, 1080) {
            let model = std::fs::read("/proc/device-tree/model").unwrap_or_else(|e| {
                log::debug!("Jetson model unavailable, keeping I420: {}", e);
                Vec::new()
            });
            if prefer_nv12(codec, w, h, &model) {
                match Self::with_nvmm(codec, w, h, kbps, keyint, "NV12", "") {
                    Ok(pipe) => {
                        log::info!("Jetson H265: using NV12 in NVMM");
                        return Ok(pipe);
                    }
                    Err(e) => log::warn!("Jetson NV12 init failed, retrying I420: {}", e),
                }
            } else {
                let compatible = std::fs::read("/proc/device-tree/compatible").unwrap_or_else(|e| {
                    log::debug!("Jetson SoC unavailable, keeping default colorimetry: {}", e);
                    Vec::new()
                });
                if prefer_bt601(codec, w, h, &compatible) {
                    match Self::with_nvmm(codec, w, h, kbps, keyint, "I420", ",colorimetry=bt601") {
                        Ok(pipe) => {
                            log::info!("Jetson H265: using BT.601 I420 in NVMM");
                            return Ok(pipe);
                        }
                        Err(e) => log::warn!("Jetson BT.601 init failed, retrying defaults: {}", e),
                    }
                }
            }
        }
        Self::new(codec, w, h, kbps, keyint)
    }

    fn with_nvmm(
        codec: Codec,
        w: usize,
        h: usize,
        kbps: u32,
        keyint: Option<usize>,
        format: &str,
        color: &str,
    ) -> ResultType<Self> {
        if !size_supported(w, h) {
            return Err(anyhow!("unsupported Jetson I420 geometry {}x{}", w, h));
        }
        gst::init()?;
        let bps = kbps
            .checked_mul(1000)
            .ok_or_else(|| anyhow!("bitrate overflow"))?;
        // No periodic keyframes unless recording asks for them, as with libvpx.
        let keyint = keyint.unwrap_or(3600);
        // poc-type=2 and the VUI tell decoders there is no frame reordering, so they
        // can output each picture immediately.
        let element = match codec {
            Codec::Vp8 => format!(
                "nvv4l2vp8enc name=encoder bitrate={} iframeinterval={} maxperf-enable=true",
                bps, keyint
            ),
            Codec::H264 => format!(
                "nvv4l2h264enc name=encoder profile=4 poc-type=2 bitrate={} control-rate=1 iframeinterval={} idrinterval={} maxperf-enable=true insert-sps-pps=true insert-vui=true",
                bps, keyint, keyint
            ),
            Codec::H265 => format!(
                "nvv4l2h265enc name=encoder bitrate={} control-rate=1 iframeinterval={} idrinterval={} maxperf-enable=true insert-sps-pps=true insert-vui=true",
                bps, keyint, keyint
            ),
        };
        // Test builds can hold a frame back, see injected_first_frame_delay_ms and
        // injected_slow_frame.
        #[cfg(feature = "jetson-fault-test")]
        let element = match (injected_first_frame_delay_ms(codec), injected_slow_frame(codec)) {
            (Some(ms), _) => {
                log::warn!("fault test: {} first frame held back {} ms", codec.name(), ms);
                format!("{} ! identity name=faultdelay sleep-time={}", element, ms * 1000)
            }
            (None, Some(_)) => format!("{} ! identity name=faultdelay sleep-time=0", element),
            (None, None) => element,
        };
        let description = format!(
            "appsrc name=input is-live=true format=time ! video/x-raw,format=I420,width={},height={},framerate=30/1{} ! nvvidconv ! video/x-raw(memory:NVMM),format={}{} ! {} ! appsink name=output sync=false async=false max-buffers=1",
            w, h, color, format, color, element
        );
        let pipe = gst::parse_launch(&description)?
            .downcast::<gst::Pipeline>()
            .map_err(|_| anyhow!("expected pipeline"))?;
        let input = pipe
            .get_by_name("input")
            .and_then(|e| e.downcast::<AppSrc>().ok())
            .ok_or_else(|| anyhow!("missing appsrc"))?;
        let output = pipe
            .get_by_name("output")
            .and_then(|e| e.downcast::<AppSink>().ok())
            .ok_or_else(|| anyhow!("missing appsink"))?;
        let encoder = pipe
            .get_by_name("encoder")
            .ok_or_else(|| anyhow!("missing encoder"))?;
        #[cfg(feature = "jetson-fault-test")]
        let fault_delay = pipe.get_by_name("faultdelay");
        let (y_stride, uv_stride) = i420_strides(w);
        let frame_len = (y_stride + uv_stride) * h;
        let pool = if format == "NV12" || !color.is_empty() {
            match Self::input_pool(frame_len) {
                Ok(pool) => Some(pool),
                Err(e) => {
                    log::warn!("Jetson input pool unavailable, using owned frames: {}", e);
                    None
                }
            }
        } else {
            None
        };
        let this = Self {
            pipe,
            input,
            pool,
            output,
            encoder,
            frame_len,
            warmed_up: false,
            #[cfg(feature = "jetson-fault-test")]
            fault_delay,
        };
        this.pipe.set_state(gst::State::Playing)?;
        Ok(this)
    }

    fn input_pool(frame_len: usize) -> ResultType<gst::BufferPool> {
        use std::convert::TryFrom;
        let pool = gst::BufferPool::new();
        let mut config = pool.get_config();
        config.set_params(None, u32::try_from(frame_len)?, 0, 2);
        pool.set_config(config)?;
        pool.set_active(true)?;
        Ok(pool)
    }

    fn input_buffer(pool: Option<&gst::BufferPool>, pixels: &[u8]) -> ResultType<gst::Buffer> {
        if let Some(pool) = pool {
            // Plugins may retain an input after producing the output. Never
            // wait for it or reuse its memory until the last reference drops.
            let params = gst::BufferPoolAcquireParams::with_flags(gst::BufferPoolAcquireFlags::DONTWAIT);
            match pool.acquire_buffer(Some(&params)) {
                Ok(mut buf) if buf.get_size() == pixels.len() => {
                    buf.make_mut().copy_from_slice(0, pixels)
                        .map_err(|n| anyhow!("short I420 copy: {} of {}", n, pixels.len()))?;
                    return Ok(buf);
                }
                Ok(_) => return Err(anyhow!("unexpected I420 buffer size")),
                Err(gst::FlowError::Eos) => log::trace!("Jetson input pool busy"),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(gst::Buffer::from_mut_slice(pixels.to_vec()))
    }

    // One frame in, one encoded access unit out.
    fn encode(&mut self, yuv: &[u8], ms: i64) -> ResultType<Bytes> {
        if ms < 0 {
            return Err(anyhow!("negative PTS"));
        }
        let pixels = yuv
            .get(..self.frame_len)
            .ok_or_else(|| anyhow!("short I420 frame"))?;
        let pts = gst::ClockTime::from_mseconds(ms as u64);
        let mut raw = Self::input_buffer(self.pool.as_ref(), pixels)?;
        raw.make_mut().set_pts(pts);
        self.input.push_buffer(raw)?;
        let sample = self
            .output
            .try_pull_sample(gst::ClockTime::from_mseconds(FRAME_TIMEOUT_MS))
            .ok_or_else(|| anyhow!("output timed out after {} ms", FRAME_TIMEOUT_MS))?;
        let packet = sample.get_buffer().ok_or_else(|| anyhow!("empty sample"))?;
        if packet.get_pts() != pts {
            return Err(anyhow!("PTS mismatch"));
        }
        let data = packet.map_readable()?;
        self.warmed_up = true;
        #[cfg(feature = "jetson-fault-test")]
        self.hold_back(0);
        Ok(Bytes::copy_from_slice(data.as_slice()))
    }

    // The next frame comes out this late.
    #[cfg(feature = "jetson-fault-test")]
    fn hold_back(&self, ms: u64) {
        if let Some(delay) = self.fault_delay.as_ref() {
            delay.set_property("sleep-time", &((ms * 1000) as u32)).ok();
        }
    }
}

pub struct JetsonEncoder {
    codec: Codec,
    pipeline: Pipeline,
    width: usize,
    height: usize,
    kbps: u32, // currently set on the encoder
    keyint: Option<usize>,
    stats: Stats,
    restarts: Vec<Instant>, // inside RESTART_WINDOW
    #[cfg(feature = "jetson-fault-test")]
    frames: u64,
}

impl JetsonEncoder {
    fn encode(&mut self, yuv: &[u8], ms: i64) -> ResultType<VideoFrame> {
        #[cfg(feature = "jetson-fault-test")]
        {
            self.frames += 1;
            if injected_fault(self.codec, Some(self.frames)) {
                return Err(anyhow!("injected encode fault at frame {}", self.frames));
            }
            if let Some((ms, at)) = injected_slow_frame(self.codec) {
                if self.frames == at {
                    log::warn!("fault test: {} frame {} held back {} ms", self.codec.name(), at, ms);
                    self.pipeline.hold_back(ms);
                }
            }
        }
        let first = !self.pipeline.warmed_up;
        let started = Instant::now();
        let data = self.pipeline.encode(yuv, ms)?;
        if first {
            log::info!(
                "{} {}x{}: first frame took {} ms",
                self.codec.name(),
                self.width,
                self.height,
                started.elapsed().as_millis()
            );
        }
        let key = match self.codec {
            Codec::Vp8 => {
                if data.len() < 3 {
                    return Err(anyhow!("short VP8 header"));
                }
                let key = data[0] & 1 == 0;
                if key && (data.len() < 10 || data[3..6] != [0x9d, 1, 0x2a]) {
                    return Err(anyhow!("invalid VP8 keyframe"));
                }
                key
            }
            Codec::H264 | Codec::H265 => {
                if data.len() < 5 {
                    return Err(anyhow!("short access unit"));
                }
                is_key(self.codec == Codec::H265, &data)
            }
        };
        let frame = EncodedVideoFrame {
            data,
            key,
            pts: ms,
            ..Default::default()
        };
        if self.codec == Codec::Vp8 {
            return Ok(VpxEncoder::create_video_frame(
                VpxVideoCodecId::VP8,
                vec![frame],
            ));
        }
        let frames = EncodedVideoFrames {
            frames: vec![frame].into(),
            ..Default::default()
        };
        let mut vf = VideoFrame::new();
        if self.codec == Codec::H265 {
            vf.set_h265s(frames);
        } else {
            vf.set_h264s(frames);
        }
        Ok(vf)
    }

    // Replaces the pipeline after `why`; the next frame out of it is a keyframe.
    fn restart(&mut self, why: &hbb_common::anyhow::Error) -> ResultType<()> {
        let now = Instant::now();
        self.restarts
            .retain(|t| now.duration_since(*t) < RESTART_WINDOW);
        if self.restarts.len() >= MAX_RESTARTS {
            return Err(anyhow!(
                "{} (restarted {} times in the last {} s already)",
                why,
                self.restarts.len(),
                RESTART_WINDOW.as_secs()
            ));
        }
        self.restarts.push(now);
        log::warn!("{} failed, restarting it: {}", self.codec.name(), why);
        // A runtime failure (including first-frame negotiation) retries the
        // same frame on the original I420 path for the rest of this encoder.
        self.pipeline = Pipeline::new(self.codec, self.width, self.height, self.kbps, self.keyint)?;
        Ok(())
    }
}

impl EncoderApi for JetsonEncoder {
    fn new(cfg: EncoderCfg, i444: bool) -> ResultType<Self>
    where
        Self: Sized,
    {
        if i444 {
            return Err(anyhow!("the Jetson encoders take I420 only"));
        }
        let (codec, width, height, quality, keyint) = match cfg {
            EncoderCfg::VPX(c) if c.codec == VpxVideoCodecId::VP8 => {
                if !vp8_usable() {
                    return Err(anyhow!("Jetson VP8 is not available"));
                }
                (
                    Codec::Vp8,
                    c.width as usize,
                    c.height as usize,
                    c.quality,
                    c.keyframe_interval,
                )
            }
            EncoderCfg::JETSON(c) => {
                let (h264, h265) = available();
                if !(if c.h265 { h265 } else { h264 }) {
                    return Err(anyhow!("Jetson H.264/H.265 is not available"));
                }
                let codec = if c.h265 { Codec::H265 } else { Codec::H264 };
                (codec, c.width, c.height, c.quality, c.keyframe_interval)
            }
            _ => return Err(anyhow!("encoder type mismatch")),
        };
        #[cfg(feature = "jetson-fault-test")]
        if injected_fault(codec, None) {
            return Err(anyhow!("injected {} init fault", codec.name()));
        }
        let kbps = codec.kbps(width, height, quality);
        Ok(Self {
            codec,
            pipeline: Pipeline::initial(codec, width, height, kbps, keyint)?,
            width,
            height,
            kbps,
            keyint,
            stats: Stats::new(),
            restarts: Vec::new(),
            #[cfg(feature = "jetson-fault-test")]
            frames: 0,
        })
    }

    fn encode_to_message(&mut self, input: EncodeInput, ms: i64) -> ResultType<VideoFrame> {
        let started = Instant::now();
        let yuv = input.yuv()?;
        let encoded = match self.encode(yuv, ms) {
            Ok(vf) => Ok(vf),
            // The same frame again through a new pipeline.
            Err(e) => self.restart(&e).and_then(|_| {
                let vf = self.encode(yuv, ms)?;
                log::info!("{} restarted, still in use", self.codec.name());
                Ok(vf)
            }),
        };
        match encoded {
            Ok(vf) => {
                let bytes = match &vf.union {
                    Some(base::message_proto::video_frame::Union::Vp8s(f))
                    | Some(base::message_proto::video_frame::Union::H264s(f))
                    | Some(base::message_proto::video_frame::Union::H265s(f)) => {
                        f.frames.iter().map(|x| x.data.len()).sum()
                    }
                    _ => 0,
                };
                self.stats
                    .add(self.codec.name(), started.elapsed().as_micros() as u64, bytes);
                Ok(vf)
            }
            Err(e) => {
                // A broken hardware path must not stall the session.
                log::warn!("{} failed, switching encoder: {}", self.codec.name(), e);
                Err(anyhow!(ENCODE_NEED_SWITCH))
            }
        }
    }

    // The capture is converted straight into the layout the pipeline takes.
    fn yuvfmt(&self) -> EncodeYuvFormat {
        let (w, h) = (self.width, self.height);
        let (y_stride, uv_stride) = i420_strides(w);
        EncodeYuvFormat {
            pixfmt: Pixfmt::I420,
            w,
            h,
            stride: vec![y_stride, uv_stride, uv_stride, 0],
            u: y_stride * h,
            v: y_stride * h + uv_stride * (h / 2),
        }
    }

    #[cfg(feature = "vram")]
    fn input_texture(&self) -> bool {
        false
    }

    fn set_quality(&mut self, ratio: f32) -> ResultType<()> {
        let kbps = self.codec.kbps(self.width, self.height, ratio);
        if kbps == self.kbps {
            return Ok(());
        }
        if self.codec == Codec::Vp8 {
            // nvv4l2vp8enc only takes a bitrate before PLAYING, so a change costs a new
            // pipeline and a keyframe. Ignore changes below 20%.
            let (old, new) = (self.kbps as u64, kbps as u64);
            if (old.max(new) - old.min(new)) * 5 < old {
                return Ok(());
            }
            match Pipeline::new(self.codec, self.width, self.height, kbps, self.keyint) {
                Ok(pipeline) => self.pipeline = pipeline,
                Err(e) => {
                    log::warn!("Jetson VP8 reconfiguration failed, keeping {} kbit/s: {}", self.kbps, e);
                    return Ok(());
                }
            }
        } else {
            // Applied by the V4L2 encoder while PLAYING; no new pipeline, no keyframe.
            let bps = kbps
                .checked_mul(1000)
                .ok_or_else(|| anyhow!("bitrate overflow"))?;
            self.pipeline.encoder.set_property("bitrate", &bps)?;
        }
        self.kbps = kbps;
        Ok(())
    }

    fn bitrate(&self) -> u32 {
        self.kbps
    }

    fn support_changing_quality(&self) -> bool {
        true
    }

    fn latency_free(&self) -> bool {
        true
    }

    fn is_hardware(&self) -> bool {
        true
    }

    fn disable(&self) {
        match self.codec {
            Codec::Vp8 => VP8_FAILED.store(true, Ordering::Relaxed),
            Codec::H264 | Codec::H265 => {
                mark_h26x_failed();
                crate::codec::jetson_fallback_to_vp8();
            }
        }
    }
}
