use crate::audio_resampler::{AudioResamplerConfig, FixedFrameAudioResampler};
use base::mic_audio::{self, Block, Playout, RATE as HZ, SAMPLES};
mod wasapi;
use super::encoder;
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, SupportedStreamConfig,
};
use crossbeam_queue::ArrayQueue;
use hbb_common::{
    anyhow::{ensure, Context},
    bail, serde_json,
    sha2::{Digest, Sha256},
    ResultType,
};
use magnum_opus::{packet, Channels::Mono, Decoder};
#[cfg(test)]
use magnum_opus::{Application::LowDelay, Encoder};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, TrySendError},
        Arc, Weak,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Devices::FunctionDiscovery::{PKEY_DeviceInterface_FriendlyName, PKEY_Device_FriendlyName},
    Foundation::{ERROR_NOT_FOUND, PROPERTYKEY},
    Media::Audio::{
        eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
        EDataFlow, Handset, Headset, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
        IMMDeviceEnumerator, MMDeviceEnumerator, Microphone, PKEY_AudioEndpoint_FormFactor,
        DEVICE_STATE_ACTIVE,
    },
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
        StructuredStorage::{PropVariantClear, PropVariantToString, PropVariantToUInt32},
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STGM_READ,
    },
};

const VB: &str = "VB-Audio Virtual Cable";
const NATIVE: &str = "RustDesk Audio";
const MIC_FEED: &str = "RustDesk Mic Feed (RustDesk Audio)";
const MIX_FEED: &str = "RustDesk Mix Feed (RustDesk Audio)";
const NX: &str = "NoMachine Microphone Adapter";
const FAST: usize = SAMPLES / 2;

struct Com;
impl Com {
    fn init() -> ResultType<Self> {
        // The caller owns this thread. Balance even S_FALSE from an existing MTA.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn enumerator() -> ResultType<IMMDeviceEnumerator> {
    Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)? })
}

fn name(dev: &IMMDevice, key: &PROPERTYKEY) -> ResultType<String> {
    let mut value = unsafe { dev.OpenPropertyStore(STGM_READ)?.GetValue(key)? };
    let mut buf = [0u16; 512];
    let result = unsafe { PropVariantToString(&value, &mut buf) };
    unsafe { PropVariantClear(&mut value)? };
    result?;
    let end = buf
        .iter()
        .position(|&c| c == 0)
        .context("Invalid endpoint label")?;
    Ok(String::from_utf16(&buf[..end])?)
}

fn default_for_any_role(
    en: &IMMDeviceEnumerator,
    flow: EDataFlow,
    adapter: &str,
) -> ResultType<bool> {
    for role in [eConsole, eMultimedia, eCommunications] {
        match unsafe { en.GetDefaultAudioEndpoint(flow, role) } {
            Ok(dev) if name(&dev, &PKEY_DeviceInterface_FriendlyName)? == adapter => {
                return Ok(true)
            }
            Ok(_) => (),
            Err(err) if err.code() == ERROR_NOT_FOUND.to_hresult() => (),
            Err(err) => return Err(err.into()),
        }
    }
    Ok(false)
}

// CPAL exposes the friendly name, not the endpoint ID. Validate the adapter in
// MMDevice first and require an unambiguous match in the requested direction.
fn cpal_device(flow: EDataFlow, label: &str) -> ResultType<Device> {
    let mut found = None;
    // Filtering input_devices() first would probe every physical microphone.
    for device in cpal::default_host().devices()? {
        if device.name()? != label {
            continue;
        }
        let format = if flow == eRender {
            device.default_output_config()
        } else {
            device.default_input_config()
        };
        if matches!(
            format,
            Err(cpal::DefaultStreamConfigError::StreamTypeNotSupported)
        ) {
            continue;
        }
        format?;
        ensure!(found.is_none(), "Ambiguous audio endpoint");
        found = Some(device);
    }
    found.context("Audio endpoint unavailable")
}

fn cable(
    en: &IMMDeviceEnumerator,
    flow: EDataFlow,
    adapter: &str,
) -> ResultType<(IMMDevice, String)> {
    let label = if flow == eRender {
        "CABLE Input (VB-Audio Virtual Cable)"
    } else {
        super::CABLE_CAPTURE
    };
    endpoint(en, flow, adapter, label)
}

fn endpoint(
    en: &IMMDeviceEnumerator,
    flow: EDataFlow,
    adapter: &str,
    expected: &str,
) -> ResultType<(IMMDevice, String)> {
    let devices = unsafe { en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)? };
    let mut found = None;
    for i in 0..unsafe { devices.GetCount()? } {
        let dev = unsafe { devices.Item(i)? };
        if name(&dev, &PKEY_DeviceInterface_FriendlyName)? != adapter {
            continue;
        }
        let label = name(&dev, &PKEY_Device_FriendlyName)?;
        if label == expected {
            ensure!(found.is_none(), "Ambiguous virtual cable");
            found = Some((dev, label));
        }
    }
    found.context("Virtual microphone cable unavailable")
}

// Store only a local opaque key. A new device with the same label must
// never inherit the user's previous choice.
fn input_id(dev: &IMMDevice) -> ResultType<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(endpoint_id(dev)?.as_bytes())
    ))
}

fn endpoint_id(dev: &IMMDevice) -> ResultType<String> {
    let raw = unsafe { dev.GetId()? };
    let id = unsafe { raw.to_string() };
    unsafe { CoTaskMemFree(Some(raw.0.cast())) };
    Ok(id?)
}

struct Input {
    id: String,
    endpoint: String,
    name: String,
    is_default: bool,
}

fn physical_input(adapter: &str, label: &str, factor: u32) -> bool {
    let description = format!("{adapter} {label}").to_ascii_lowercase();
    !label.trim().is_empty()
        && [Microphone, Headset, Handset]
            .iter()
            .any(|v| v.0 as u32 == factor)
        && adapter != VB
        && adapter != NX
        && !description.contains("rustdesk")
        && ![
            "loopback",
            "stereo mix",
            "virtual",
            "cable",
            "voicemeeter",
            "nomachine",
        ]
        .iter()
        .any(|s| description.contains(s))
}

fn describe_input(dev: &IMMDevice, default: Option<&str>) -> ResultType<Input> {
    let label = name(dev, &PKEY_Device_FriendlyName)?;
    let adapter = name(dev, &PKEY_DeviceInterface_FriendlyName)?;
    let mut value = unsafe {
        dev.OpenPropertyStore(STGM_READ)?
            .GetValue(&PKEY_AudioEndpoint_FormFactor)?
    };
    let factor = unsafe { PropVariantToUInt32(&value) };
    unsafe { PropVariantClear(&mut value)? };
    ensure!(
        physical_input(&adapter, &label, factor?),
        "Unsupported input"
    );
    let endpoint = endpoint_id(dev)?;
    let id = format!("{:x}", Sha256::digest(endpoint.as_bytes()));
    Ok(Input {
        endpoint,
        is_default: default == Some(id.as_str()),
        id,
        name: label,
    })
}

// Only inspect MMDevice properties. Opening the picker never opens a
// microphone, probes its stream format, or changes the Windows default.
fn available_inputs(en: &IMMDeviceEnumerator) -> ResultType<Vec<Input>> {
    let default = unsafe { en.GetDefaultAudioEndpoint(eCapture, eConsole) }
        .ok()
        .and_then(|dev| input_id(&dev).ok());
    let devices = unsafe { en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)? };
    let mut inputs = Vec::new();
    for index in 0..unsafe { devices.GetCount()? } {
        let dev = unsafe { devices.Item(index)? };
        if let Ok(input) = describe_input(&dev, default.as_deref()) {
            inputs.push(input);
        }
    }
    // This CPAL version opens by friendly name. Do not offer an arbitrary
    // choice where two endpoints have the same name.
    Ok(unambiguous_inputs(inputs))
}

fn unambiguous_inputs(inputs: Vec<Input>) -> Vec<Input> {
    let mut counts = std::collections::HashMap::new();
    for input in &inputs {
        *counts.entry(input.name.clone()).or_insert(0) += 1;
    }
    inputs
        .into_iter()
        .filter(|i| counts[&i.name] == 1)
        .collect()
}

pub(crate) fn inputs_json() -> ResultType<String> {
    let _com = Com::init()?;
    let list = available_inputs(&enumerator()?)?;
    let items: Vec<_> = list
        .into_iter()
        .map(|input| {
            serde_json::json!({
                "id": input.id, "name": input.name, "default": input.is_default
            })
        })
        .collect();
    Ok(serde_json::to_string(&items)?)
}

fn select_input<'a>(inputs: &'a [Input], selected: &str) -> ResultType<&'a Input> {
    inputs
        .iter()
        .find(|i| {
            if selected.is_empty() {
                i.is_default
            } else {
                i.id == selected
            }
        })
        .context("Selected microphone unavailable")
}

pub(crate) fn native_available() -> ResultType<()> {
    let _com = Com::init()?;
    let en = enumerator()?;
    for (flow, label) in [
        (eRender, MIC_FEED),
        (eRender, MIX_FEED),
        (eCapture, super::NATIVE_MIC),
        (eCapture, super::NATIVE_MIX),
    ] {
        endpoint(&en, flow, NATIVE, label)?;
    }
    Ok(())
}

fn microphone(selected: &str) -> ResultType<(Device, String, String)> {
    let en = enumerator()?;
    let inputs = available_inputs(&en)?;
    let input = select_input(&inputs, selected)?;
    let device = cpal_device(eCapture, &input.name)?;
    // Recheck after matching the CPAL handle in case of a hot swap.
    let current = available_inputs(&en)?;
    ensure!(
        select_input(&current, &input.id)?.name == input.name,
        "Microphone changed"
    );
    Ok((device, input.name.clone(), input.endpoint.clone()))
}

struct App {
    pid: u32,
    created: u64,
    name: String,
}

impl App {
    fn key(&self) -> String {
        let token = format!("{}:{}", self.pid, self.created);
        format!("app:{:x}", Sha256::digest(token.as_bytes()))
    }
}

// Restrict enumeration to processes with an active local render session.
// Do not return PIDs, executable paths, window titles or session identifiers.
fn applications() -> ResultType<Vec<App>> {
    use windows::core::Interface;
    // The virtual process endpoint first shipped in Windows build 20348.
    // The second microphone option is independent of this OS capability.
    // VerifyVersionInfoW reports Windows 8 for a host without the Flutter
    // compatibility manifest (including rustc's test harness). Check the
    // installed build in that case. The selected process must still pass
    // the actual WASAPI activation check before any audio is captured.
    if !base::platform::windows::is_windows_version_or_greater(10, 0, 20348, 0, 0) {
        use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
        let version = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")?;
        let build: String = version.get_value("CurrentBuildNumber")?;
        ensure!(
            build.parse::<u32>().is_ok_and(|number| number >= 20348),
            "Application audio is unavailable on this Windows release"
        );
    }
    let mut apps = std::collections::BTreeMap::new();
    unsafe {
        let devices = enumerator()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            let Ok(dev) = devices.Item(index) else {
                continue;
            };
            let Ok(adapter) = name(&dev, &PKEY_DeviceInterface_FriendlyName) else {
                continue;
            };
            if adapter == VB || adapter.to_ascii_lowercase().contains("rustdesk") {
                continue;
            }
            let Ok(manager) = dev.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None)
            else {
                continue;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                continue;
            };
            for j in 0..sessions.GetCount()? {
                let Ok(session) = sessions.GetSession(j) else {
                    continue;
                };
                if session.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let Ok(details) = session.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(pid) = details.GetProcessId() else {
                    continue;
                };
                if let Some((created, name)) = wasapi::application(pid) {
                    apps.insert(pid, App { pid, created, name });
                }
            }
        }
    }
    Ok(apps.into_values().collect())
}

pub(crate) fn applications_json() -> ResultType<String> {
    let _com = Com::init()?;
    let apps = applications()?;
    let entries: Vec<_> = apps
        .iter()
        .map(|a| serde_json::json!({"id":a.key(), "name":a.name}))
        .collect();
    Ok(serde_json::to_string(&entries)?)
}

fn config(format: &SupportedStreamConfig) -> ResultType<StreamConfig> {
    ensure!(
        matches!(format.sample_rate().0, 44_100 | 48_000) && matches!(format.channels(), 1 | 2),
        "Expected mono or stereo at 44.1 or 48 kHz"
    );
    Ok(format.config())
}

fn resampler(input_rate: u32, output_rate: u32) -> ResultType<Option<FixedFrameAudioResampler>> {
    if input_rate == output_rate {
        return Ok(None);
    }
    Ok(Some(FixedFrameAudioResampler::new(
        AudioResamplerConfig {
            input_rate,
            output_rate,
            channels: 1,
        },
        (output_rate / 100) as usize,
    )?))
}

fn convert(
    resampler: &mut Option<FixedFrameAudioResampler>,
    block: &[f32],
    mut send: impl FnMut(&[f32]),
) -> ResultType<()> {
    match resampler {
        Some(r) => r.process_with(block, send)?,
        None => send(block),
    }
    Ok(())
}

enum AudioStream {
    Shared { _stream: Stream },
    Native { _worker: wasapi::Worker },
}

struct Frame {
    at: std::time::Instant,
    sequence: u64,
    pcm: Block,
    count: usize,
}

struct Builder {
    frame: Block,
    filled: usize,
    sequence: u64,
    count: usize,
}

impl Builder {
    fn new(count: usize) -> Self {
        Self {
            frame: [0.; SAMPLES],
            filled: 0,
            sequence: 0,
            count,
        }
    }

    fn add<T: SizedSample>(&mut self, data: &[T], channels: usize, mut ready: impl FnMut(Frame))
    where
        f32: FromSample<T>,
    {
        for sample in data.chunks_exact(channels) {
            self.frame[self.filled] =
                sample.iter().map(|s| f32::from_sample_(*s)).sum::<f32>() / channels as f32;
            self.filled += 1;
            if self.filled == self.count {
                self.filled = 0;
                self.sequence = self.sequence.wrapping_add(1).max(1);
                ready(Frame {
                    at: std::time::Instant::now(),
                    sequence: self.sequence,
                    pcm: self.frame,
                    count: self.count,
                });
            }
        }
    }
}

pub(super) struct Capture {
    stream: Option<AudioStream>,
    secondary: Option<AudioStream>,
    failed: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<ResultType<()>>>,
    _com: Com,
}

impl Capture {
    pub(super) fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed) || self.worker.as_ref().is_some_and(|w| w.is_finished())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.failed.store(true, Ordering::Relaxed);
        drop(self.stream.take());
        drop(self.secondary.take());
        if let Some(worker) = self.worker.take() {
            match worker.join() {
                Ok(Ok(())) => (),
                Ok(Err(err)) => hbb_common::log::trace!("Microphone encoder stopped: {err}"),
                Err(_) => hbb_common::log::trace!("Microphone encoder panicked"),
            }
        }
    }
}

fn input<T: SizedSample>(
    device: &Device,
    cfg: &StreamConfig,
    mut emit: impl FnMut(Frame) + Send + 'static,
    failed: Arc<AtomicBool>,
) -> ResultType<Stream>
where
    f32: FromSample<T>,
{
    let channels = cfg.channels as usize;
    let mut frames = Builder::new(cfg.sample_rate.0 as usize / 100);
    Ok(device.build_input_stream(
        cfg,
        move |data: &[T], _| frames.add(data, channels, &mut emit),
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )?)
}

fn shared_input(
    device: &Device,
    format: &SupportedStreamConfig,
    failed: Arc<AtomicBool>,
    emit: impl FnMut(Frame) + Send + 'static,
) -> ResultType<AudioStream> {
    let cfg = config(format)?;
    let stream = match format.sample_format() {
        SampleFormat::F32 => input::<f32>(device, &cfg, emit, failed)?,
        SampleFormat::I16 => input::<i16>(device, &cfg, emit, failed)?,
        SampleFormat::I32 => input::<i32>(device, &cfg, emit, failed)?,
        _ => bail!("Unsupported microphone format"),
    };
    stream.play()?;
    Ok(AudioStream::Shared { _stream: stream })
}

struct Auxiliary {
    frames: Arc<ArrayQueue<Frame>>,
    converter: Option<FixedFrameAudioResampler>,
    percent: u8,
}

impl Auxiliary {
    fn start(
        mix: super::Mix,
        primary: &str,
        failed: Arc<AtomicBool>,
    ) -> ResultType<(Self, AudioStream, String)> {
        let frames = Arc::new(ArrayQueue::new(3));
        let queue = frames.clone();
        let mut emit = move |frame| {
            queue.force_push(frame);
        };
        let (stream, name, rate) = if mix.source.starts_with("app:") {
            let app = applications()?
                .into_iter()
                .find(|a| a.key() == mix.source)
                .context("Selected application no longer playing")?;
            let mut builder = Builder::new(SAMPLES);
            let source = wasapi::Source::Application(app.pid, app.created);
            let worker = wasapi::Worker::start(source, failed, move |samples, channels| {
                builder.add(samples, channels, &mut emit)
            })?;
            (AudioStream::Native { _worker: worker }, app.name, HZ)
        } else {
            let (device, name, id) = microphone(&mix.source)?;
            ensure!(id != primary, "Choose two different inputs");
            let format = device.default_input_config()?;
            let stream = shared_input(&device, &format, failed, emit)?;
            (stream, name, format.sample_rate().0)
        };
        let aux = Self {
            frames,
            converter: resampler(rate, HZ)?,
            percent: mix.percent,
        };
        Ok((aux, stream, name))
    }

    // The primary microphone is the clock. Never block its worker waiting for
    // a silent application or a second sound card with a different clock.
    fn combine(&mut self, voice: &mut Block) -> ResultType<()> {
        let Some(frame) = self.frames.pop() else {
            return Ok(());
        };
        if frame.at.elapsed() > std::time::Duration::from_millis(40) {
            return Ok(());
        }
        let gain = self.percent;
        convert(&mut self.converter, &frame.pcm[..frame.count], |pcm| {
            mic_audio::mix(voice, pcm, gain)
        })
    }
}

fn deliver(tx: &mpsc::SyncSender<Frame>, failed: &AtomicBool, frame: Frame) {
    // Never wait on a WASAPI callback. A gap in the sequence also identifies
    // a local overload, allowing the receiver to conceal a short loss.
    if let Err(TrySendError::Disconnected(_)) = tx.try_send(frame) {
        failed.store(true, Ordering::Relaxed);
    }
}

pub(super) fn capture(
    selected: &str,
    mix: Option<super::Mix>,
    fast: bool,
    mut on_packet: impl FnMut(super::Packet) + Send + 'static,
) -> ResultType<(Capture, String)> {
    let com = Com::init()?;
    let (device, mut name, endpoint) = microphone(selected)?;
    let format = device.default_input_config()?;
    let rate = config(&format)?.sample_rate.0;
    let mut converter = resampler(rate, HZ)?;
    let mut encoder = encoder()?;
    let failed = Arc::new(AtomicBool::new(false));
    let (mut aux, secondary) = if let Some(mix) = mix {
        let (mixer, tap, source) = Auxiliary::start(mix, &endpoint, failed.clone())?;
        name = format!("{name} + {source} ({}%)", mixer.percent);
        (Some(mixer), Some(tap))
    } else {
        (None, None)
    };
    let (tx, rx) = mpsc::sync_channel(4);
    let low = if fast && rate == HZ && aux.is_none() {
        let mut frames = Builder::new(FAST);
        let (out, error) = (tx.clone(), failed.clone());
        wasapi::Worker::start(
            wasapi::Source::Device(endpoint),
            failed.clone(),
            move |samples, channels| {
                frames.add(samples, channels, |frame| deliver(&out, &error, frame))
            },
        )
        .ok()
    } else {
        None
    };
    let stream = if let Some(worker) = low {
        drop(tx);
        AudioStream::Native { _worker: worker }
    } else {
        let error = failed.clone();
        shared_input(&device, &format, failed.clone(), move |frame| {
            deliver(&tx, &error, frame)
        })?
    };
    let stop = failed.clone();
    let worker = thread::Builder::new()
        .name("mic-encode".into())
        .spawn(move || {
            while let Ok(frame) = rx.recv() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if frame.at.elapsed() > super::MAX_AGE {
                    continue;
                }
                let mut result: ResultType<()> = Ok(());
                convert(&mut converter, &frame.pcm[..frame.count], |pcm| {
                    let mut combined = [0.; SAMPLES];
                    let source = if let Some(aux) = &mut aux {
                        combined[..pcm.len()].copy_from_slice(pcm);
                        if let Err(e) = aux.combine(&mut combined) {
                            result = Err(e);
                            return;
                        }
                        &combined[..pcm.len()]
                    } else {
                        pcm
                    };
                    result = encoder
                        .encode_vec_float(source, 1275)
                        .map_err(hbb_common::anyhow::Error::from)
                        .map(|opus| {
                            on_packet(super::Packet {
                                at: frame.at,
                                sequence: frame.sequence,
                                opus,
                            });
                        });
                })?;
                result?;
            }
            Ok(())
        })?;
    Ok((
        Capture {
            stream: Some(stream),
            secondary,
            failed,
            worker: Some(worker),
            _com: com,
        },
        name,
    ))
}

struct Receiver {
    decoder: Decoder,
    converter: Option<FixedFrameAudioResampler>,
    ready: Arc<ArrayQueue<Frame>>,
    last: u64,
    block: Option<usize>,
    fast: bool,
}

// An abrupt end can leave a tiny, slowly decaying DC offset after Opus
// decoding. Bound both the absolute peak (-80 dBFS) and peak-to-peak
// variation (the span of a -100 dBFS sinusoid). Never normalize the output.
fn nearly_silent(samples: &[f32]) -> bool {
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    for &sample in samples {
        if !sample.is_finite() || sample.abs() >= 1.0e-4 {
            return false;
        }
        low = low.min(sample);
        high = high.max(sample);
        if high - low >= 2.0e-5 {
            return false;
        }
    }
    !samples.is_empty()
}

impl Receiver {
    fn new(rate: u32) -> ResultType<Self> {
        Ok(Self {
            decoder: Decoder::new(HZ, Mono)?,
            converter: resampler(HZ, rate)?,
            ready: Arc::new(ArrayQueue::new(6)),
            last: 0,
            block: None,
            fast: false,
        })
    }

    #[cfg(test)]
    fn push(&mut self, data: &[u8]) -> ResultType<()> {
        self.receive(data, 0, std::time::Instant::now())
    }

    fn receive(&mut self, data: &[u8], sequence: u64, at: std::time::Instant) -> ResultType<()> {
        ensure!(
            (1..=1275).contains(&data.len()) && packet::get_nb_channels(data)? == Mono,
            "Invalid microphone packet"
        );
        let count = packet::get_nb_samples(data, HZ)?;
        ensure!(
            (count == SAMPLES || (count == FAST && self.fast))
                && self.block.unwrap_or(count) == count,
            "Unexpected Opus duration"
        );
        if self.last != 0 {
            // The existing encrypted stream is ordered. Do not replay expired
            // data or perform peer-controlled, unbounded concealment loops.
            if sequence <= self.last {
                return Ok(());
            }
            let missing = sequence - self.last - 1;
            if missing > 2 {
                self.decoder.reset_state()?;
            } else {
                for i in 0..missing {
                    // If playback already ran dry it has concealed the interval.
                    // Advance the decoder but don't insert a second copy.
                    let queue = !self.ready.is_empty();
                    self.decode(&[], count, self.last + i + 1, at, queue)?;
                }
            }
        }
        self.block = Some(count);
        self.last = sequence;
        self.decode(data, count, sequence, at, true)
    }

    fn decode(
        &mut self,
        data: &[u8],
        count: usize,
        sequence: u64,
        at: std::time::Instant,
        queue: bool,
    ) -> ResultType<()> {
        let mut pcm = [0.; SAMPLES];
        ensure!(
            self.decoder.decode_float(data, &mut pcm[..count], false)? == count,
            "Invalid Opus frame"
        );
        let ready = &self.ready;
        convert(&mut self.converter, &pcm[..count], |samples| {
            if !queue {
                return;
            }
            // Ordered packets can arrive together after a stall. With at
            // least 50 ms queued, a trailing near-silent packet can displace
            // a queued syllable. Count in 48 kHz source samples for both
            // packet sizes. Decode first to preserve Opus and resampler
            // state. Keep legacy (unsequenced) delivery unchanged.
            if sequence != 0 && ready.len() * count >= 5 * SAMPLES && nearly_silent(samples) {
                return;
            }
            let mut block = [0.; SAMPLES];
            block[..samples.len()].copy_from_slice(samples);
            if count == SAMPLES && ready.len() >= 6 && ready.capacity() > 6 {
                ready.pop();
            }
            let _ = ready.force_push(Frame {
                at,
                sequence,
                pcm: block,
                count: samples.len(),
            });
        })
    }
}

pub(super) struct Playback {
    _stream: AudioStream,
    receiver: Receiver,
    failed: Arc<AtomicBool>,
    cable_stop: Option<Arc<CableStop>>,
    _com: Com,
}

// VB-CABLE can replay fragments of the last submitted PCM seconds after
// Stop, even with IAudioClient::Reset. Overwrite the tail with silence on
// the *same* stream. The hardware microphone is never held open here.
struct CableStop {
    live: Weak<()>,
    stopping: AtomicBool,
    silent_frames: AtomicUsize,
    target: usize,
}

impl CableStop {
    fn new(live: Weak<()>, rate: u32) -> Self {
        Self {
            live,
            stopping: AtomicBool::new(false),
            silent_frames: AtomicUsize::new(0),
            target: rate as usize / 5, // 200 ms at either supported sample rate
        }
    }

    fn muted(&self) -> bool {
        self.stopping.load(Ordering::Acquire) || self.live.strong_count() == 0
    }
}

impl Playback {
    pub(super) fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
    pub(super) fn fast(&self) -> bool {
        self.receiver.fast
    }
    pub(super) fn push(&mut self, packet: &super::Packet) -> ResultType<()> {
        self.receiver
            .receive(&packet.opus, packet.sequence, packet.at)
    }

    pub(super) fn finish(&self) {
        let Some(stop) = &self.cable_stop else { return };
        stop.stopping.store(true, Ordering::Release);
        if self.receiver.block.is_none() {
            return;
        }
        // Count rendered frames, not just wall time. Wait for the next callback
        // so the final silent buffer has been handed back to the audio engine.
        // Never wait indefinitely on an unplugged or stalled endpoint.
        let deadline = Instant::now() + Duration::from_millis(350);
        while stop.silent_frames.load(Ordering::Acquire) <= stop.target
            && !self.failed()
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

struct Output {
    ready: Arc<ArrayQueue<Frame>>,
    playout: Playout,
    current: Block,
    index: usize,
    len: usize,
    count: usize,
    last: u64,
    cable_stop: Option<Arc<CableStop>>,
}

impl Output {
    fn new(ready: Arc<ArrayQueue<Frame>>, count: usize) -> Self {
        Self {
            ready,
            playout: Playout::default(),
            current: [0.; SAMPLES],
            index: 0,
            len: 0,
            count,
            last: 0,
            cable_stop: None,
        }
    }

    fn advance(&mut self, required: usize) {
        let mut skipped = false;
        let mut next = None;
        let now = std::time::Instant::now();
        for _ in 0..self.ready.capacity() {
            let Some(frame) = self.ready.pop() else { break };
            if now.saturating_duration_since(frame.at) > super::MAX_AGE {
                skipped = true;
                continue;
            }
            self.count = frame.count;
            skipped |= self.last != 0 && frame.sequence != self.last.wrapping_add(1);
            self.last = frame.sequence;
            next = Some(frame.pcm);
            break;
        }
        let available = self.ready.len() + usize::from(next.is_some());
        (self.current, self.len) = self.playout.render(
            next,
            skipped,
            self.count,
            available,
            required.div_ceil(self.count),
        );
        self.index = 0;
    }

    fn fill<T: SizedSample + FromSample<f32>>(&mut self, dst: &mut [T], channels: usize) {
        let total = dst.len() / channels;
        if let Some(stop) = &self.cable_stop {
            if stop.muted() {
                dst.fill(T::from_sample_(0.));
                stop.silent_frames.fetch_add(total, Ordering::Release);
                return;
            }
        }
        for (i, frame) in dst.chunks_exact_mut(channels).enumerate() {
            if self.index == self.len {
                self.advance(total - i);
            }
            frame.fill(T::from_sample_(self.current[self.index].clamp(-1., 1.)));
            self.index += 1;
        }
        // CLOSE or revocation can overlap a callback already filling a buffer.
        if self.cable_stop.as_ref().is_some_and(|stop| stop.muted()) {
            dst.fill(T::from_sample_(0.));
        }
    }
}

fn output<T: SizedSample + FromSample<f32>>(
    device: &Device,
    cfg: &StreamConfig,
    mut player: Output,
    failed: Arc<AtomicBool>,
) -> ResultType<AudioStream> {
    let channels = cfg.channels as usize;
    let stream = device.build_output_stream(
        cfg,
        move |dst: &mut [T], _| player.fill(dst, channels),
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )?;
    stream.play()?;
    Ok(AudioStream::Shared { _stream: stream })
}

fn open_output(
    com: Com,
    device: Device,
    fast_id: Option<String>,
    short: bool,
    cable_owner: Option<Weak<()>>,
) -> ResultType<Playback> {
    let format = device.default_output_config()?;
    let cfg = config(&format)?;
    let mut receiver = Receiver::new(cfg.sample_rate.0)?;
    let cable_stop = cable_owner.map(|live| Arc::new(CableStop::new(live, cfg.sample_rate.0)));
    let failed = Arc::new(AtomicBool::new(false));
    if let Some(id) = fast_id.filter(|_| cfg.sample_rate.0 == HZ) {
        let count = if short { FAST } else { SAMPLES };
        let queue = Arc::new(ArrayQueue::new(6 * SAMPLES / count));
        let mut player = Output::new(queue.clone(), count);
        player.cable_stop = cable_stop.clone();
        if let Ok(worker) = wasapi::Worker::start(
            wasapi::Source::Render(id),
            failed.clone(),
            move |dst, channels| player.fill(dst, channels),
        ) {
            receiver.fast = short;
            receiver.ready = queue;
            return Ok(Playback {
                _stream: AudioStream::Native { _worker: worker },
                cable_stop,
                receiver,
                failed,
                _com: com,
            });
        }
    }
    let mut player = Output::new(receiver.ready.clone(), cfg.sample_rate.0 as usize / 100);
    player.cable_stop = cable_stop.clone();
    let stream = match format.sample_format() {
        SampleFormat::F32 => output::<f32>(&device, &cfg, player, failed.clone())?,
        SampleFormat::I16 => output::<i16>(&device, &cfg, player, failed.clone())?,
        SampleFormat::I32 => output::<i32>(&device, &cfg, player, failed.clone())?,
        _ => bail!("Unsupported virtual cable format"),
    };
    Ok(Playback {
        _stream: stream,
        cable_stop,
        receiver,
        failed,
        _com: com,
    })
}

#[cfg(test)]
fn cable_in_use(en: &IMMDeviceEnumerator, flow: EDataFlow) -> ResultType<bool> {
    adapter_in_use(en, flow, VB)
}

// An existing desktop loopback can keep the old render endpoint open even
// after Windows restores the default speakers. Check all render pins.
// Applications reading CABLE Output use the separate capture endpoint.
fn adapter_in_use(en: &IMMDeviceEnumerator, flow: EDataFlow, adapter: &str) -> ResultType<bool> {
    unsafe {
        let devices = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            let dev = devices.Item(index)?;
            if name(&dev, &PKEY_DeviceInterface_FriendlyName)? != adapter {
                continue;
            }
            let manager: IAudioSessionManager2 = dev.Activate(CLSCTX_INPROC_SERVER, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for i in 0..sessions.GetCount()? {
                if sessions.GetSession(i)?.GetState()? == AudioSessionStateActive {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

// None means the virtual cable is already in use, even outside this process.
pub(super) fn playback_for(
    short: bool,
    mixed: bool,
    owner: Weak<()>,
) -> ResultType<Option<Playback>> {
    let native =
        hbb_common::config::Config::get_option(base::config::keys::OPTION_NATIVE_MICROPHONE) == "Y";
    playback(short, mixed, native, Some(owner))
}

fn playback(
    short: bool,
    mixed: bool,
    native: bool,
    owner: Option<Weak<()>>,
) -> ResultType<Option<Playback>> {
    let com = Com::init()?;
    let en = enumerator()?;
    // No fallback to a different or default endpoint when the selected
    // driver is absent, renamed, occupied or ambiguous.
    let (adapter, (_, mic), (dev, sink)) = if native {
        let (source, destination) = if mixed {
            (super::NATIVE_MIX, MIX_FEED)
        } else {
            (super::NATIVE_MIC, MIC_FEED)
        };
        (
            NATIVE,
            endpoint(&en, eCapture, NATIVE, source)?,
            endpoint(&en, eRender, NATIVE, destination)?,
        )
    } else {
        (VB, cable(&en, eCapture, VB)?, cable(&en, eRender, VB)?)
    };
    ensure!(
        !default_for_any_role(&en, eRender, adapter)?,
        "Virtual cable is the default output"
    );
    if adapter_in_use(&en, eRender, adapter)? {
        return Ok(None);
    }
    cpal_device(eCapture, &mic)?;
    let output = cpal_device(eRender, &sink)?;
    drop(en);
    open_output(
        com,
        output,
        // A 10 ms mixed packet can still feed two low-latency render periods.
        // Only advertise short packets for a stream that requested them.
        if short || mixed {
            Some(endpoint_id(&dev)?)
        } else {
            None
        },
        short,
        if native { None } else { owner },
    )
    .map(Some)
}

#[cfg(test)]
fn test_cable(mut send: impl FnMut(super::Action, Vec<u8>) -> ResultType<()>) -> ResultType<()> {
    use super::Action;
    use std::time::{Duration, Instant};
    use windows::Win32::Media::Audio::eAll;

    let _com = Com::init()?;
    let en = enumerator()?;
    let (_, source) = cable(&en, eCapture, VB)?;
    ensure!(
        !default_for_any_role(&en, eCapture, VB)?,
        "Refusing the default microphone"
    );
    let input_device = cpal_device(eCapture, &source)?;
    let format = input_device.default_input_config()?;
    let cfg = config(&format)?;
    ensure!(
        format.sample_format() == SampleFormat::F32,
        "Expected float virtual input"
    );
    ensure!(!cable_in_use(&en, eAll)?, "Test device busy");
    let (tx, rx) = mpsc::sync_channel(160);
    let failed = Arc::new(AtomicBool::new(false));
    let dropped = failed.clone();
    let stream = input::<f32>(
        &input_device,
        &cfg,
        move |frame| {
            if tx.try_send(frame.pcm).is_err() {
                dropped.store(true, Ordering::Relaxed);
            }
        },
        failed.clone(),
    )?;
    stream.play()?;
    send(Action::OPEN, vec![])?;
    let mut encoder = Encoder::new(HZ, Mono, LowDelay)?;
    let start = Instant::now();
    for tick in 0..70 {
        let hz = if tick < 35 { 950. } else { 1550. };
        send(
            Action::AUDIO,
            encoder.encode_vec_float(&tests::tone(tick, hz, HZ), 1275)?,
        )?;
        thread::sleep(
            (start + Duration::from_millis((tick + 1) as u64 * 10))
                .saturating_duration_since(Instant::now()),
        );
    }
    // Stop during an active tone. Letting the queue run dry first can hide
    // the stale samples that sometimes return seconds after CLOSE.
    send(Action::CLOSE, vec![])?;
    thread::sleep(Duration::from_millis(300));
    let samples = (cfg.sample_rate.0 / 100) as usize;
    let recording: Vec<_> = rx.try_iter().collect();
    // Observe the rest of a ten-second stop window without retaining audio.
    for i in 0..970 {
        let block = rx.recv_timeout(Duration::from_millis(500))?;
        ensure!(
            block[..samples].iter().all(|v| v.abs() < 0.000001),
            "Unexpected VB-CABLE signal in post-stop block {i}"
        );
    }
    drop(stream);
    ensure!(
        !failed.load(Ordering::Relaxed),
        "Test stream failed or lost samples"
    );
    let mut hits = [0usize; 2];
    let mut quiet = 0;
    for chunk in recording.chunks_exact(2) {
        let block: Vec<_> = chunk.iter().flat_map(|v| &v[..samples]).copied().collect();
        if tests::matches(&block, cfg.sample_rate.0, 950.) && hits[1] == 0 {
            hits[0] += 1;
        } else if tests::matches(&block, cfg.sample_rate.0, 1550.) && hits[0] >= 4 {
            hits[1] += 1;
        }
        if hits[1] >= 4 && block.iter().all(|v| v.abs() < 0.0001) {
            quiet += 1;
        }
    }
    ensure!(
        hits[1] >= 4 && quiet >= 3,
        "Test signal missing or out of order: {hits:?}, quiet={quiet}"
    );
    println!("20 ms windows at 950 Hz / 1550 Hz: {hits:?}, quiet: {quiet}");
    Ok(())
}

#[cfg(test)]
mod probe;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::microphone::{message, Action};
    use base::message_proto::Message;
    use hbb_common::{protobuf::Message as _, sodiumoxide::crypto::secretbox, tokio, Stream};
    use std::f32::consts::TAU;

    #[test]
    fn negotiated_frames_cannot_change_duration_or_replay() -> ResultType<()> {
        let mut encoder = encoder()?;
        let signal = tone(0, 1000., HZ);
        let short = encoder.encode_vec_float(&signal[..FAST], 1275)?;
        let regular = encoder.encode_vec_float(&signal, 1275)?;
        let mut legacy = Receiver::new(HZ)?;
        assert!(legacy.push(&short).is_err());
        legacy.push(&regular)?;
        legacy.push(&regular)?;
        assert_eq!(legacy.ready.len(), 2);

        let mut receiver = Receiver::new(HZ)?;
        receiver.fast = true;
        let now = std::time::Instant::now();
        receiver.receive(&short, 1, now)?;
        assert!(receiver.receive(&regular, 2, now).is_err());
        receiver.receive(&short, 4, now)?;
        receiver.receive(&short, 4, now)?;
        receiver.receive(&short, 2, now)?;
        assert_eq!(receiver.ready.len(), 4);
        for seq in 1..=4 {
            let block = receiver.ready.pop().unwrap();
            assert_eq!((block.sequence, block.count), (seq, FAST));
            assert!(block.pcm[..FAST].iter().all(|s| s.is_finite()));
        }
        // A gap while the renderer already concealed it adds no second delay.
        receiver.receive(&short, 6, now)?;
        assert_eq!(receiver.ready.len(), 1);
        receiver.receive(&short, u64::MAX, now)?;
        assert_eq!(receiver.ready.len(), 2);
        Ok(())
    }

    #[test]
    fn silence_test_bounds_both_decaying_offset_and_signal_variation() {
        assert!(nearly_silent(&[0.0; SAMPLES]));
        assert!(nearly_silent(&[0.000040, 0.000038, 0.000036]));
        assert!(!nearly_silent(&[0.0001; SAMPLES]));
        assert!(!nearly_silent(&[0.000016, -0.000016]));
        assert!(!nearly_silent(&[f32::NAN]));
        assert!(!nearly_silent(&[]));
    }

    #[test]
    fn late_silence_cannot_displace_a_short_sound_after_a_burst() -> ResultType<()> {
        for legacy in [false, true] {
            let mut codec = encoder()?;
            let mut receiver = Receiver::new(HZ)?;
            let now = std::time::Instant::now();
            for i in 1..=10 {
                let signal = if i == 2 {
                    tone(0, 1000., HZ)
                } else {
                    [0.; SAMPLES]
                };
                let data = codec.encode_vec_float(&signal, 1275)?;
                receiver.receive(&data, if legacy { 0 } else { i }, now)?;
            }
            assert_eq!(receiver.ready.len(), if legacy { 6 } else { 5 });
            assert_eq!(receiver.last, if legacy { 0 } else { 10 });
            let mut voiced = false;
            while let Some(frame) = receiver.ready.pop() {
                voiced |= frame.pcm.iter().any(|v| v.abs() > 0.01);
            }
            assert_eq!(voiced, !legacy);
            let data = codec.encode_vec_float(&tone(1, 1000., HZ), 1275)?;
            receiver.receive(&data, if legacy { 0 } else { 11 }, now)?;
            // No synthetic PLC for silence already consumed by the decoder.
            assert_eq!(receiver.ready.len(), 1);
        }
        Ok(())
    }

    #[test]
    fn burst_keeps_short_packets_with_an_audible_onset() -> ResultType<()> {
        let mut codec = encoder()?;
        let mut receiver = Receiver::new(HZ)?;
        receiver.fast = true;
        receiver.ready = Arc::new(ArrayQueue::new(12));
        let now = std::time::Instant::now();
        for i in 1..=16 {
            let signal = if i == 3 || i == 4 {
                tone(0, 1000., HZ)
            } else {
                [0.; SAMPLES]
            };
            let data = codec.encode_vec_float(&signal[..FAST], 1275)?;
            receiver.receive(&data, i, now)?;
        }
        assert_eq!(receiver.last, 16);
        assert_eq!(receiver.ready.len(), 10);
        let mut voiced = false;
        while let Some(frame) = receiver.ready.pop() {
            voiced |= frame.pcm.iter().any(|v| v.abs() > 0.01);
        }
        assert!(voiced);
        Ok(())
    }

    #[test]
    fn quiet_sounds_are_kept_above_the_silence_threshold() -> ResultType<()> {
        for n in [SAMPLES, FAST] {
            let mut codec = encoder()?;
            let mut receiver = Receiver::new(HZ)?;
            receiver.fast = n == FAST;
            let frames = 5 * SAMPLES / n;
            receiver.ready = Arc::new(ArrayQueue::new(6 * SAMPLES / n));
            let now = std::time::Instant::now();
            let mut quiet = [0.; SAMPLES];
            for (j, value) in quiet.iter_mut().enumerate() {
                *value = (std::f32::consts::TAU * j as f32 / 48.).sin() * 0.00025;
            }
            for i in 1..=frames + 1 {
                let data = codec.encode_vec_float(&[0.; SAMPLES][..n], 1275)?;
                receiver.receive(&data, i as u64, now)?;
            }
            assert_eq!(receiver.ready.len(), frames);
            let data = codec.encode_vec_float(&quiet[..n], 1275)?;
            receiver.receive(&data, (frames + 2) as u64, now)?;
            assert_eq!(receiver.ready.len(), frames + 1);
            let mut last = receiver.ready.pop().unwrap();
            while let Some(frame) = receiver.ready.pop() {
                last = frame;
            }
            assert_eq!(last.sequence, (frames + 2) as u64);
            assert!(last.pcm.iter().any(|v| v.abs() > 0.0001));
        }
        Ok(())
    }

    #[test]
    fn output_drops_expired_audio_and_honors_callback_boundaries() {
        let queue = Arc::new(ArrayQueue::new(12));
        let mut output = Output::new(queue.clone(), FAST);
        for (sequence, age, value) in [(1, 1000, 0.5), (2, 0, 0.125), (3, 0, -0.125)] {
            queue.force_push(Frame {
                at: std::time::Instant::now() - std::time::Duration::from_millis(age),
                sequence,
                pcm: [value; SAMPLES],
                count: FAST,
            });
        }
        let mut first = [0.; 360];
        let mut rest = [0.; 600];
        output.fill::<f32>(&mut first, 2);
        output.fill::<f32>(&mut rest, 2);
        assert_eq!(first, [0.125; 360]);
        assert_eq!(rest[..120], [0.125; 120]);
        assert_eq!(rest[120..], [-0.125; 480]);
        assert!(queue.is_empty());
    }

    #[test]
    fn cable_close_mutes_partial_and_queued_audio_before_worker_wakes() {
        let owner = Arc::new(());
        let stop = Arc::new(CableStop::new(Arc::downgrade(&owner), HZ));
        let queue = Arc::new(ArrayQueue::new(6));
        let mut output = Output::new(queue.clone(), FAST);
        output.cable_stop = Some(stop.clone());
        for sequence in 1..=2 {
            queue.force_push(Frame {
                at: Instant::now(),
                sequence,
                pcm: [0.125; SAMPLES],
                count: FAST,
            });
        }
        let mut buffer = [0_f32; FAST];
        output.fill(&mut buffer, 2);
        assert_eq!(buffer, [0.125; FAST]);
        assert_eq!(stop.silent_frames.load(Ordering::Acquire), 0);
        drop(owner);
        output.fill(&mut buffer, 2);
        assert_eq!(buffer, [0.; FAST]);
        let mut stereo = [1_i16; 2 * FAST];
        output.fill(&mut stereo, 2);
        assert_eq!(stereo, [0; 2 * FAST]);
        assert_eq!(queue.len(), 1);
        assert_eq!(stop.silent_frames.load(Ordering::Acquire), FAST / 2 + FAST);
        assert_eq!(stop.target, 9600);
    }

    #[test]
    fn cable_worker_stop_mutes_even_while_connection_is_alive() {
        let owner = Arc::new(());
        let stop = Arc::new(CableStop::new(Arc::downgrade(&owner), 44100));
        let mut output = Output::new(Arc::new(ArrayQueue::new(6)), 441);
        output.cable_stop = Some(stop.clone());
        assert!(!stop.muted());
        stop.stopping.store(true, Ordering::Release);
        let mut mono = [1_i32; 441];
        output.fill(&mut mono, 1);
        assert_eq!(mono, [0; 441]);
        assert_eq!(stop.silent_frames.load(Ordering::Acquire), 441);
        assert_eq!(stop.target, 8820);
    }

    #[tokio::test]
    async fn encrypted_short_and_mixed_audio_reach_the_playout() -> ResultType<()> {
        let (mut peer, mut far) = loopback().await?;
        for count in [FAST, SAMPLES] {
            let mut encoder = encoder()?;
            let mut receiver = Receiver::new(HZ)?;
            receiver.fast = count == FAST;
            let mut output = Output::new(receiver.ready.clone(), count);
            let mut audio = vec![];
            let mut aux = Auxiliary {
                frames: Arc::new(ArrayQueue::new(3)),
                converter: None,
                percent: 50,
            };
            for tick in 0..20 {
                let mut signal = tone(tick, 1000., HZ);
                if count == SAMPLES {
                    aux.frames.force_push(Frame {
                        at: std::time::Instant::now(),
                        sequence: tick as u64 + 1,
                        pcm: tone(tick, 2200., HZ),
                        count,
                    });
                    aux.combine(&mut signal)?;
                }
                let mut data = message(
                    1,
                    Action::AUDIO,
                    encoder.encode_vec_float(&signal[..count], 1275)?,
                );
                data.mut_microphone().sequence = tick as u64 + 1;
                let wire = transmit(&mut peer, &mut far, data).await?;
                assert_eq!(wire.sequence, tick as u64 + 1);
                receiver.receive(&wire.opus, wire.sequence, std::time::Instant::now())?;
                let mut playback = [0.; SAMPLES];
                output.fill::<f32>(&mut playback[..count], 1);
                audio.extend_from_slice(&playback[..count]);
            }
            let energy = |hz: f32| {
                let signal = &audio[2 * count..];
                let (mut x, mut y) = (0., 0.);
                for (i, v) in signal.iter().enumerate() {
                    let (s, c) = (TAU * hz * i as f32 / HZ as f32).sin_cos();
                    x += c * v;
                    y += s * v;
                }
                2. * f32::hypot(x, y) / signal.len() as f32
            };
            assert!((0.09..0.15).contains(&energy(1000.)));
            if count == SAMPLES {
                assert!((0.035..0.085).contains(&energy(2200.)));
            } else {
                assert!(energy(2200.) < 0.005);
            }
            assert!(energy(4500.) < 0.005);
        }
        Ok(())
    }

    fn source(id: &str, name: &str, is_default: bool) -> Input {
        Input {
            id: id.into(),
            endpoint: String::new(),
            name: name.into(),
            is_default,
        }
    }

    #[test]
    fn selected_input_follows_device_only_and_never_falls_back() {
        let mut devices = vec![
            source("built-in", "Laptop", true),
            source("usb", "USB", false),
        ];
        assert_eq!(select_input(&devices, "").unwrap().name, "Laptop");
        assert_eq!(select_input(&devices, "usb").unwrap().name, "USB");
        devices[0].is_default = false;
        devices[1].is_default = true;
        devices[1].name = "Headset".into();
        devices.reverse();
        assert_eq!(select_input(&devices, "").unwrap().name, "Headset");
        assert_eq!(select_input(&devices, "usb").unwrap().name, "Headset");
        assert_eq!(select_input(&devices, "built-in").unwrap().name, "Laptop");
        devices[0] = source("replacement", "Headset", true);
        assert!(select_input(&devices, "usb").is_err());
        assert!(select_input(&devices, "Headset").is_err());
        devices.remove(0);
        assert!(select_input(&devices, "").is_err());
        assert_eq!(select_input(&devices, "built-in").unwrap().name, "Laptop");
    }

    #[test]
    fn input_picker_rejects_virtual_and_ambiguous_endpoints() {
        let mic = Microphone.0 as u32;
        assert!(physical_input("Realtek", "Laptop", mic));
        assert!(physical_input("USB", "Headset", Headset.0 as u32));
        assert!(!physical_input("USB", "Line In", u32::MAX));
        for adapter in [
            VB,
            NX,
            "Stereo Mix",
            "VIRTUAL mic",
            "VoiceMeeter",
            "Loopback",
        ] {
            assert!(!physical_input(adapter, "Mic", mic));
        }
        let devices = unambiguous_inputs(vec![
            source("1", "USB", true),
            source("2", "USB", false),
            source("3", "Laptop", false),
        ]);
        assert_eq!(devices.len(), 1);
        assert!(select_input(&devices, "").is_err());
        assert!(select_input(&devices, "2").is_err());
        assert_eq!(select_input(&devices, "3").unwrap().name, "Laptop");
    }

    #[test]
    #[ignore = "Inspect Windows endpoint metadata only. No streams or recording."]
    fn windows_microphone_picker_metadata() -> ResultType<()> {
        let reported: Vec<serde_json::Value> = serde_json::from_str(&inputs_json()?)?;
        let _com = Com::init()?;
        let devices = available_inputs(&enumerator()?)?;
        assert_eq!(devices.len(), reported.len());
        assert!(devices.iter().filter(|d| d.is_default).count() <= 1);
        assert!(select_input(&devices, "removed").is_err());
        for entry in &reported {
            let id = entry["id"].as_str().unwrap();
            assert_eq!(id.len(), 64);
            let found = select_input(&devices, id)?;
            ensure!(
                found.name == entry["name"] && found.is_default == entry["default"],
                "Invalid selection"
            );
            ensure!(
                found.name != super::super::CABLE_CAPTURE,
                "Virtual input offered"
            );
        }
        println!(
            "eligible={} default_available={}",
            devices.len(),
            select_input(&devices, "").is_ok()
        );
        Ok(())
    }

    pub(super) fn tone(tick: usize, hz: f32, rate: u32) -> Block {
        let start = tick * (rate as usize / 100);
        std::array::from_fn(|i| (TAU * hz * (start + i) as f32 / rate as f32).sin() * 0.12)
    }

    pub(super) fn matches(block: &[f32], rate: u32, hz: f32) -> bool {
        let (mut x, mut y, mut power) = (0., 0., 0.);
        for (i, v) in block.iter().enumerate() {
            let (s, c) = (TAU * hz * i as f32 / rate as f32).sin_cos();
            x += c * v;
            y += s * v;
            power += v * v;
        }
        power > 1e-8 && 2. * (x * x + y * y) > 0.65 * block.len() as f32 * power
    }

    pub(super) async fn loopback() -> ResultType<(Stream, Stream)> {
        let listener = hbb_common::tcp::new_listener("127.0.0.1:0", false).await?;
        let addr = listener.local_addr()?;
        let (outbound, inbound) = tokio::join!(
            hbb_common::socket_client::connect_tcp(addr.to_string(), 3000),
            listener.accept()
        );
        let mut peer = outbound?;
        let (socket, addr) = inbound?;
        let mut far = Stream::Tcp(hbb_common::tcp::FramedStream::from(socket, addr));
        let key = secretbox::gen_key();
        peer.set_key(key.clone());
        far.set_key(key);
        Ok((peer, far))
    }

    pub(super) async fn transmit(
        peer: &mut Stream,
        far: &mut Stream,
        msg: Message,
    ) -> ResultType<base::message_proto::Microphone> {
        peer.send(&msg).await?;
        let bytes = hbb_common::timeout(1000, far.next())
            .await?
            .context("EOF")??;
        Ok(Message::parse_from_bytes(&bytes)?.take_microphone())
    }

    #[tokio::test]
    async fn opus_packets_reach_both_cable_rates() -> ResultType<()> {
        let (mut peer, mut far) = loopback().await?;
        for rate in [44_100, HZ] {
            let mut input = resampler(rate, HZ)?;
            let mut receiver = Receiver::new(rate)?;
            let mut encoder = Encoder::new(HZ, Mono, LowDelay)?;
            let mut samples = vec![];
            for tick in 0..12 {
                let frame = tone(tick, 950., rate);
                let mut packets = vec![];
                convert(&mut input, &frame[..rate as usize / 100], |pcm| {
                    packets.push(encoder.encode_vec_float(pcm, 1275));
                })?;
                for packet in packets {
                    let frame =
                        transmit(&mut peer, &mut far, message(1, Action::AUDIO, packet?)).await?;
                    assert_eq!(frame.action.enum_value(), Ok(Action::AUDIO));
                    receiver.push(&frame.opus)?;
                }
                while let Some(block) = receiver.ready.pop() {
                    samples.extend_from_slice(&block.pcm[..rate as usize / 100]);
                }
            }
            assert!(matches(&samples[rate as usize / 50..], rate, 950.));
            assert!(!matches(&samples, rate, 1550.));
            assert!(receiver.push(&[]).is_err());
            assert!(receiver
                .push(&encoder.encode_vec_float(&[0.; 960], 1275)?)
                .is_err());
        }
        Ok(())
    }

    async fn forward_live_mic(mut peer: Stream, mut far: Stream) -> ResultType<(usize, f32)> {
        use crate::{
            client::Data,
            microphone::{Controller, Event, Target},
        };
        use std::time::Duration;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut sender = Controller::default();
        let mut receiver = Target::default();
        let open = sender
            .event(Event::Toggle(String::new()), true, false)
            .send
            .context("missing OPEN")?;
        let req = transmit(&mut peer, &mut far, open).await?;
        let resp = receiver
            .receive(req, true, false)
            .await
            .context("missing response")?;
        let ready = transmit(&mut far, &mut peer, resp).await?;
        ensure!(
            ready.action.enum_value() == Ok(Action::READY),
            "Receiver unavailable"
        );
        let mut decoder = Decoder::new(HZ, Mono)?;
        let mut packets = 0;
        let mut input_peak = 0.0f32;
        sender.reply(ready, &tx);
        let end = tokio::time::Instant::now() + Duration::from_secs(3);
        while let Ok(Some(Data::Microphone(event))) = tokio::time::timeout_at(end, rx.recv()).await
        {
            let update = sender.event(event, true, false);
            ensure!(sender.on(), "Microphone capture stopped");
            if let Some(msg) = update.send {
                let data = transmit(&mut peer, &mut far, msg).await?;
                let mut pcm = [0.0; SAMPLES];
                decoder.decode_float(&data.opus, &mut pcm, false)?;
                input_peak = pcm.iter().fold(input_peak, |peak, x| peak.max(x.abs()));
                ensure!(
                    receiver.receive(data, true, false).await.is_none(),
                    "Sink stopped"
                );
                packets += 1;
            }
        }
        let close = sender
            .event(Event::Toggle(String::new()), true, false)
            .send
            .context("missing CLOSE")?;
        let end = transmit(&mut peer, &mut far, close).await?;
        receiver.receive(end, true, false).await;
        ensure!(!sender.on() && !receiver.on(), "Stream still open");
        Ok((packets, input_peak))
    }

    #[tokio::test]
    #[ignore = "Requires local consent, a physical microphone and an idle VB-CABLE pair"]
    async fn live_microphone_to_cable() -> ResultType<()> {
        use std::time::Duration;
        use windows::Win32::Media::Audio::eAll;
        // Never start a live microphone in a bulk run of ignored tests.
        ensure!(
            std::env::var("RUSTDESK_TEST_LIVE_MIC").as_deref() == Ok("1"),
            "Live microphone test is opt-in"
        );
        let (peer, far) = loopback().await?;
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || -> ResultType<()> {
            let _com = Com::init()?;
            let en = enumerator()?;
            let (_, source) = cable(&en, eCapture, VB)?;
            ensure!(
                !default_for_any_role(&en, eCapture, VB)? && !cable_in_use(&en, eAll)?,
                "VB-CABLE must be nondefault and idle"
            );
            let dev = cpal_device(eCapture, &source)?;
            let fmt = dev.default_input_config()?;
            ensure!(
                fmt.sample_format() == SampleFormat::F32,
                "Expected float virtual input"
            );
            // Retain only peak levels. No recording is written to disk.
            let (level, levels) = mpsc::sync_channel(1000);
            let failed = Arc::new(AtomicBool::new(false));
            let err = failed.clone();
            let monitor = dev.build_input_stream(
                &config(&fmt)?,
                move |samples: &[f32], _| {
                    let peak = samples.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
                    let _ = level.try_send(peak);
                },
                move |_| err.store(true, Ordering::Relaxed),
                None,
            )?;
            monitor.play()?;
            let (packets, input_peak) = runtime.block_on(forward_live_mic(peer, far))?;
            thread::sleep(Duration::from_millis(300));
            let cable_peak = levels.try_iter().fold(0.0f32, f32::max);
            thread::sleep(Duration::from_millis(150));
            let tail = levels.try_iter().collect::<Vec<_>>();
            drop(monitor);
            println!(
                "packets={packets} input={input_peak:.6} cable={cable_peak:.6} tail={}",
                tail.len()
            );
            ensure!(
                !failed.load(Ordering::Relaxed) && packets >= 200,
                "Too few microphone frames"
            );
            ensure!(
                input_peak > 0.0001 && cable_peak > 0.0001,
                "No measurable microphone signal"
            );
            ensure!(
                !tail.is_empty() && tail.iter().all(|v| *v < 0.0001),
                "Expected silence after close"
            );
            Ok(())
        })
        .await?
    }

    #[tokio::test]
    #[ignore = "Requires a nondefault VB-CABLE pair. Sends no audio."]
    async fn vb_cable_refuses_an_existing_renderer() -> ResultType<()> {
        use crate::microphone::Target;
        // If the cable is idle, hold a silent render stream for this test.
        // Otherwise the existing render session already exercises this case.
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _renderer = playback(false, false, false, None)?;
            let _com = Com::init()?;
            let en = enumerator()?;
            // CPAL starts its WASAPI session asynchronously. Only assert the
            // busy behavior once the fixture really owns a render stream.
            for _ in 0..50 {
                if cable_in_use(&en, eRender)? {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(20));
            }
            ensure!(cable_in_use(&en, eRender)?, "No active renderer");
            runtime.block_on(async {
                let mut target = Target::default();
                let open = message(1, Action::OPEN, vec![]).take_microphone();
                let reply = target
                    .receive(open, true, false)
                    .await
                    .context("missing response")?;
                assert_eq!(reply.microphone().action.enum_value(), Ok(Action::BUSY));
                assert!(!target.on());
                Ok(())
            })
        })
        .await?
    }

    #[tokio::test]
    #[ignore = "Requires an idle, nondefault VB-CABLE pair"]
    async fn vb_cable_tone_loopback() -> ResultType<()> {
        use crate::microphone::Target;
        let (mut peer, mut far) = loopback().await?;
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut target = Target::default();
            test_cable(|action, data| {
                runtime.block_on(async {
                    let msg = transmit(&mut peer, &mut far, message(1, action, data)).await?;
                    let response = target.receive(msg, true, false).await;
                    if action == Action::OPEN {
                        let ready =
                            transmit(&mut far, &mut peer, response.context("missing response")?)
                                .await?;
                        assert_eq!(ready.action.enum_value(), Ok(Action::READY));
                        let mut second = Target::default();
                        let other = message(2, Action::OPEN, vec![]).take_microphone();
                        let busy = second
                            .receive(other, true, false)
                            .await
                            .context("missing busy")?;
                        assert_eq!(busy.microphone().action.enum_value(), Ok(Action::BUSY));
                    } else {
                        assert!(response.is_none());
                    }
                    assert_eq!(target.on(), action != Action::CLOSE);
                    Ok(())
                })
            })
        })
        .await?
    }
}
