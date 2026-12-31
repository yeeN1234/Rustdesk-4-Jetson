//! Microphone redirection never uses the desktop playback or voice-call device.
#[cfg(windows)]
mod audio;
#[cfg(windows)]
pub(crate) use audio::{applications_json, inputs_json, native_available};

use crate::client::Data;
use base::message_proto::{microphone::Action, Message, Microphone};
#[cfg(windows)]
use hbb_common::tokio::{sync::oneshot, time::timeout};
use hbb_common::{
    log, rand,
    tokio::sync::{mpsc::UnboundedSender, OwnedSemaphorePermit, Semaphore},
};
#[cfg(windows)]
use std::sync::Mutex;
use std::{
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

const START_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_AGE: Duration = Duration::from_millis(60);
const PACKETS: usize = 6;
#[cfg(windows)]
pub(crate) const CABLE_CAPTURE: &str = "CABLE Output (VB-Audio Virtual Cable)";
#[cfg(windows)]
pub(crate) const NATIVE_MIC: &str = "RustDesk Microphone (RustDesk Audio)";
#[cfg(windows)]
pub(crate) const NATIVE_MIX: &str = "RustDesk Mix Input (RustDesk Audio)";

#[cfg(windows)]
#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mix {
    pub(crate) primary: String,
    source: String,
    percent: u8,
}

#[cfg(windows)]
impl Mix {
    pub(crate) fn parse(json: &str) -> Option<Self> {
        let mix: Self = serde_json::from_str(json).ok()?;
        let key = mix.source.strip_prefix("app:").unwrap_or(&mix.source);
        (mix.primary.len() == 64
            && mix.primary.bytes().all(|b| b.is_ascii_hexdigit())
            && mix.primary != mix.source
            && key.len() == 64
            && key.bytes().all(|b| b.is_ascii_hexdigit())
            && (1..=100).contains(&mix.percent))
        .then_some(mix)
    }
}

#[derive(Clone)]
pub struct Packet {
    at: Instant,
    sequence: u64,
    opus: Vec<u8>,
}

fn message(id: u64, action: Action, opus: Vec<u8>) -> Message {
    let mut msg = Message::new();
    msg.set_microphone(Microphone {
        action: action.into(),
        stream_id: id,
        opus: opus.into(),
        ..Default::default()
    });
    msg
}

fn control(id: u64, action: Action) -> Message {
    message(id, action, Vec::new())
}

#[derive(Clone)]
pub enum Event {
    #[cfg(windows)]
    Toggle(String),
    #[cfg(windows)]
    StartMix(Mix),
    #[cfg(target_os = "android")]
    SetEnabled(bool),
    Started(u64, String),
    InputUnavailable(u64),
    Failed(u64),
    // The shared UI channel is unbounded. Hold one slot until the IO loop takes this packet.
    Packet(u64, Packet, Arc<OwnedSemaphorePermit>),
}

impl Event {
    pub(crate) fn requests_capture(&self) -> bool {
        match self {
            #[cfg(windows)]
            Self::Toggle(_) | Self::StartMix(_) => true,
            #[cfg(target_os = "android")]
            Self::SetEnabled(true) => true,
            _ => false,
        }
    }
}

struct Uplink {
    id: u64,
    #[cfg(windows)]
    input: String,
    #[cfg(windows)]
    mix: Option<Mix>,
    requested: Instant,
    stop: Option<mpsc::Sender<()>>,
    active: bool,
}

#[derive(Default)]
pub(crate) struct Controller(Option<Uplink>);

#[derive(Default)]
pub(crate) struct Update {
    pub state: Option<&'static str>,
    pub input: String,
    pub send: Option<Message>,
}

impl Update {
    fn state(state: &'static str) -> Self {
        Self {
            state: Some(state),
            ..Self::default()
        }
    }
}

impl Controller {
    pub fn on(&self) -> bool {
        self.0.is_some()
    }

    pub fn expired(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|s| !s.active && s.requested.elapsed() >= START_TIMEOUT)
    }

    pub fn stop(&mut self, state: &'static str) -> Update {
        Update {
            state: Some(state),
            send: self.0.take().map(|s| control(s.id, Action::CLOSE)),
            ..Update::default()
        }
    }

    pub fn event(&mut self, event: Event, allowed: bool, busy: bool) -> Update {
        // A second background/close notification must never toggle a stopped
        // Android microphone back on. Ignore duplicate start requests as well.
        #[cfg(target_os = "android")]
        if let Event::SetEnabled(enabled) = &event {
            if *enabled == self.on() {
                return Update::default();
            }
            if !enabled {
                return self.stop("off");
            }
        }
        if event.requests_capture() {
            #[cfg(windows)]
            let (input, mix) = match event {
                Event::Toggle(input) => (input, None),
                Event::StartMix(mix) if !self.on() => (mix.primary.clone(), Some(mix)),
                _ => return Update::default(),
            };
            if self.on() {
                return self.stop("off");
            }
            if !allowed || busy {
                return Update::state(if busy { "busy" } else { "unavailable" });
            }
            let id = rand::random::<u64>().max(1);
            #[cfg(windows)]
            let mixed = mix.is_some();
            #[cfg(target_os = "android")]
            let mixed = false;
            let mut open = control(id, Action::OPEN);
            open.mut_microphone().short_frames = !mixed;
            open.mut_microphone().mixed = mixed;
            self.0 = Some(Uplink {
                id,
                #[cfg(windows)]
                input,
                #[cfg(windows)]
                mix,
                requested: Instant::now(),
                stop: None,
                active: false,
            });
            return Update {
                state: Some("starting"),
                send: Some(open),
                ..Update::default()
            };
        }
        let Some(stream) = &mut self.0 else {
            return Update::default();
        };
        match event {
            Event::Started(id, input) if id == stream.id => {
                #[cfg(target_os = "android")]
                if stream.requested.elapsed() >= START_TIMEOUT {
                    return self.stop("failed");
                }
                stream.active = true;
                Update {
                    input,
                    ..Update::state("active")
                }
            }
            Event::InputUnavailable(id) if id == stream.id => self.stop("input_unavailable"),
            Event::Failed(id) if id == stream.id => self.stop("failed"),
            Event::Packet(id, packet, _permit)
                if id == stream.id && stream.active && packet.at.elapsed() <= MAX_AGE =>
            {
                let mut msg = message(id, Action::AUDIO, packet.opus);
                msg.mut_microphone().sequence = packet.sequence;
                Update {
                    send: Some(msg),
                    ..Update::default()
                }
            }
            _ => Update::default(),
        }
    }

    pub fn reply(&mut self, reply: Microphone, tx: &UnboundedSender<Data>) -> Update {
        let Some(stream) = &mut self.0 else {
            return Update::default();
        };
        let id = stream.id;
        if reply.stream_id != id || !reply.opus.is_empty() {
            return Update::default();
        }
        let state = match reply.action.enum_value_or_default() {
            Action::READY if stream.stop.is_none() => {
                // READY can arrive after the deadline but before the next
                // status tick. Do not open the phone microphone in that gap.
                #[cfg(target_os = "android")]
                if stream.requested.elapsed() >= START_TIMEOUT {
                    return self.stop("failed");
                }
                let (stop, rx) = mpsc::channel();
                let tx = tx.clone();
                #[cfg(windows)]
                let selected = std::mem::take(&mut stream.input);
                #[cfg(windows)]
                let mix = stream.mix.take();
                #[cfg(target_os = "android")]
                let fast = reply.short_frames;
                #[cfg(windows)]
                let fast = reply.short_frames && mix.is_none();
                let worker = thread::Builder::new()
                    .name("mic-input".into())
                    .spawn(move || {
                        if rx.try_recv() != Err(mpsc::TryRecvError::Empty) {
                            return;
                        }
                        let slots = Arc::new(Semaphore::new(PACKETS));
                        let out = tx.clone();
                        let send = move |packet| {
                            if let Ok(permit) = slots.clone().try_acquire_owned() {
                                let event = Event::Packet(id, packet, Arc::new(permit));
                                let _ = out.send(Data::Microphone(event));
                            }
                        };
                        #[cfg(target_os = "android")]
                        if let Err(err) = capture_android(id, &tx, &rx, fast, send) {
                            log::trace!("Android microphone unavailable: {err}");
                            let _ = tx.send(Data::Microphone(Event::InputUnavailable(id)));
                        }
                        #[cfg(windows)]
                        match audio::capture(&selected, mix, fast, send) {
                            Ok((input, name)) => {
                                if tx.send(Data::Microphone(Event::Started(id, name))).is_err() {
                                    return;
                                }
                                while !input.failed() {
                                    if !matches!(
                                        rx.recv_timeout(Duration::from_millis(100)),
                                        Err(mpsc::RecvTimeoutError::Timeout)
                                    ) {
                                        return;
                                    }
                                }
                            }
                            Err(err) => {
                                log::trace!("Microphone input unavailable: {err}");
                                let _ = tx.send(Data::Microphone(Event::InputUnavailable(id)));
                                return;
                            }
                        }
                        #[cfg(windows)]
                        let _ = tx.send(Data::Microphone(Event::Failed(id)));
                    });
                if let Err(err) = worker {
                    log::trace!("Microphone worker unavailable: {err}");
                    return self.stop("failed");
                }
                stream.stop = Some(stop);
                return Update::default();
            }
            Action::CLOSE => "off",
            Action::DENIED => "denied",
            Action::BUSY => "busy",
            Action::UNAVAILABLE => "unavailable",
            Action::FAILED => "failed",
            _ => return Update::default(),
        };
        self.0 = None;
        Update::state(state)
    }
}

fn encoder() -> hbb_common::ResultType<magnum_opus::Encoder> {
    use magnum_opus::{Application::LowDelay, Bitrate, Channels::Mono, Encoder};

    let mut encoder = Encoder::new(base::mic_audio::RATE, Mono, LowDelay)?;
    encoder.set_bitrate(Bitrate::Bits(96_000))?;
    encoder.set_vbr(true)?;
    encoder.set_vbr_constraint(true)?;
    Ok(encoder)
}

#[cfg(target_os = "android")]
fn capture_android(
    id: u64,
    tx: &UnboundedSender<Data>,
    rx: &mpsc::Receiver<()>,
    fast: bool,
    send: impl Fn(Packet),
) -> hbb_common::ResultType<()> {
    use hbb_common::anyhow::{ensure, Context};

    let mut encoder = encoder()?;
    let (vm, app) = scrap::android::ffi::application_context().context("No Android context")?;
    let mut seq = 0;
    base::mic_audio::android::capture(
        &vm,
        app.as_obj(),
        fast,
        || rx.try_recv() != Err(mpsc::TryRecvError::Empty),
        |samples| {
            let at = Instant::now();
            let opus = encoder.encode_vec(samples, 1275)?;
            if seq == 0 {
                let started = Event::Started(id, "Android".into());
                ensure!(tx.send(Data::Microphone(started)).is_ok(), "Session closed");
            }
            seq += 1;
            send(Packet {
                at,
                sequence: seq,
                opus,
            });
            Ok(())
        },
    )
}

#[cfg(windows)]
struct Downlink {
    id: u64,
    // Invalidate the render callback before waking the worker on disconnect.
    _live: Arc<()>,
    send: mpsc::SyncSender<Packet>,
    worker: thread::JoinHandle<()>,
}

#[cfg(windows)]
#[derive(Default)]
pub(crate) struct Target(Option<Downlink>);

#[cfg(windows)]
impl Target {
    pub fn on(&self) -> bool {
        self.0.is_some()
    }

    pub fn check(&mut self, allowed: bool) -> Option<Message> {
        let stream = self.0.as_ref()?;
        if allowed && !stream.worker.is_finished() {
            return None;
        }
        let action = if allowed {
            Action::FAILED
        } else {
            Action::DENIED
        };
        self.0.take().map(|s| control(s.id, action))
    }

    pub async fn receive(&mut self, msg: Microphone, allowed: bool, busy: bool) -> Option<Message> {
        let id = msg.stream_id;
        if id == 0 {
            return None;
        }
        let action = msg.action.enum_value_or_default();
        if action == Action::OPEN && msg.opus.is_empty() {
            let (response, fast) = if !allowed {
                (Action::DENIED, false)
            } else if busy || self.on() {
                (Action::BUSY, false)
            } else {
                self.open(id, msg.short_frames && !msg.mixed, msg.mixed)
                    .await
            };
            let mut response = control(id, response);
            response.mut_microphone().short_frames = fast;
            return Some(response);
        }
        if self.0.as_ref()?.id != id {
            return None;
        }
        if action == Action::CLOSE {
            self.0 = None;
            return None;
        }
        if let Some(stop) = self.check(allowed) {
            return Some(stop);
        }
        if action != Action::AUDIO || !(1..=1275).contains(&msg.opus.len()) {
            return None;
        }
        let stream = self.0.as_ref()?;
        if let Err(mpsc::TrySendError::Disconnected(_)) = stream.send.try_send(Packet {
            at: Instant::now(),
            sequence: msg.sequence,
            opus: msg.opus.to_vec(),
        }) {
            self.0 = None;
            return Some(control(id, Action::FAILED));
        }
        None
    }

    async fn open(&mut self, id: u64, short: bool, mixed: bool) -> (Action, bool) {
        static OWNER: Mutex<()> = Mutex::new(());
        let (ready, result) = oneshot::channel();
        let (send, rx) = mpsc::sync_channel::<Packet>(PACKETS);
        let live = Arc::new(());
        let current = Arc::downgrade(&live);
        let worker = thread::Builder::new()
            .name("mic-output".into())
            .spawn(move || {
                let Ok(_owner) = OWNER.try_lock() else {
                    let _ = ready.send((Action::BUSY, false));
                    return;
                };
                let mut output = match audio::playback_for(short, mixed, current.clone()) {
                    Ok(Some(output)) => output,
                    Ok(None) => {
                        let _ = ready.send((Action::BUSY, false));
                        return;
                    }
                    Err(e) => {
                        log::trace!("Virtual microphone unavailable: {e}");
                        let _ = ready.send((Action::UNAVAILABLE, false));
                        return;
                    }
                };
                if ready.send((Action::READY, output.fast())).is_err() {
                    return;
                }
                while let Ok(packet) = rx.recv_timeout(START_TIMEOUT) {
                    if current.strong_count() == 0 || output.failed() {
                        break;
                    }
                    if packet.at.elapsed() <= MAX_AGE {
                        if let Err(e) = output.push(&packet) {
                            log::trace!("Virtual microphone frame rejected: {e}");
                            break;
                        }
                    }
                }
                // Only this dedicated worker may wait for the virtual cable.
                output.finish();
            });
        let worker = match worker {
            Ok(worker) => worker,
            Err(e) => {
                log::trace!("Virtual microphone worker unavailable: {e}");
                return (Action::FAILED, false);
            }
        };
        match timeout(START_TIMEOUT, result).await {
            Ok(Ok((Action::READY, fast))) => {
                self.0 = Some(Downlink {
                    id,
                    send,
                    _live: live,
                    worker,
                });
                (Action::READY, fast)
            }
            Ok(Ok(action)) => action,
            _ => (Action::FAILED, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use hbb_common::tokio;

    #[cfg(windows)]
    #[test]
    fn mix_requires_two_explicit_sources_and_never_sends_their_identity() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let request = |primary: &str, source: &str, gain: u8| {
            Mix::parse(&format!(
                r#"{{"primary":"{primary}","source":"{source}","percent":{gain}}}"#
            ))
        };
        assert!(request("", &b, 50).is_none());
        assert!(request(&a, &a, 50).is_none());
        assert!(request(&a, "app:desktop", 50).is_none());
        assert!(request(&a, &b, 101).is_none());
        assert!(request(&a, &b, 0).is_none());
        assert!(request(&a, &b, 100).is_some());
        let mix = request(&a, &format!("app:{b}"), 35).unwrap();
        let mut controller = Controller::default();
        assert!(controller
            .event(Event::StartMix(mix.clone()), false, false)
            .send
            .is_none());
        assert!(!controller.on());
        let reply = controller.event(Event::StartMix(mix.clone()), true, false);
        let mut open = reply.send.unwrap();
        let request = open.take_microphone();
        assert_eq!(
            request,
            Microphone {
                stream_id: request.stream_id,
                action: Action::OPEN.into(),
                mixed: true,
                ..Default::default()
            }
        );
        assert!(controller
            .event(Event::StartMix(mix), true, false)
            .send
            .is_none());
        assert!(controller.on());
        controller.stop("off");
        let voice = controller
            .event(Event::Toggle(a), true, false)
            .send
            .unwrap();
        assert!(!voice.microphone().mixed);
    }

    #[cfg(target_os = "android")]
    #[test]
    fn phone_capture_requires_consent_and_ignores_late_ready_after_background() {
        let mut ctl = Controller::default();
        let mut start = |allowed, busy| ctl.event(Event::SetEnabled(true), allowed, busy);
        assert_eq!(start(false, false).state, Some("unavailable"));
        assert_eq!(start(true, true).state, Some("busy"));
        let request = start(true, false).send.unwrap().take_microphone();
        assert!(request.short_frames && !request.mixed);
        assert!(start(true, false).send.is_none());
        let stop = ctl.event(Event::SetEnabled(false), false, true);
        assert_eq!(stop.send, Some(control(request.stream_id, Action::CLOSE)));
        assert!(ctl
            .event(Event::SetEnabled(false), true, false)
            .send
            .is_none());
        let (tx, mut rx) = hbb_common::tokio::sync::mpsc::unbounded_channel();
        let late = control(request.stream_id, Action::READY).take_microphone();
        assert!(ctl.reply(late, &tx).send.is_none());
        assert!(!ctl.on());
        assert!(rx.try_recv().is_err());
    }

    #[cfg(target_os = "android")]
    #[test]
    fn phone_capture_rejects_expired_ready_or_start_before_the_next_status_tick() {
        let (tx, mut rx) = hbb_common::tokio::sync::mpsc::unbounded_channel();
        for ready in [true, false] {
            let mut ctl = Controller::default();
            let open = ctl
                .event(Event::SetEnabled(true), true, false)
                .send
                .unwrap();
            let id = open.microphone().stream_id;
            ctl.0.as_mut().unwrap().requested = Instant::now() - START_TIMEOUT;
            let update = if ready {
                ctl.reply(control(id, Action::READY).take_microphone(), &tx)
            } else {
                ctl.event(Event::Started(id, "Android".into()), true, false)
            };
            assert_eq!(update.state, Some("failed"));
            assert_eq!(update.send, Some(control(id, Action::CLOSE)));
            assert!(!ctl.on());
            assert!(rx.try_recv().is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn missing_input_closes_stream_and_late_events_do_not_reopen_it() {
        let mut ctl = Controller::default();
        let open = ctl
            .event(Event::Toggle("usb".into()), true, false)
            .send
            .unwrap();
        let id = open.microphone().stream_id;
        assert_eq!(ctl.0.as_ref().unwrap().input, "usb");
        assert!(open.microphone().short_frames);
        assert!(!open.microphone().mixed);
        assert!(open.microphone().opus.is_empty());
        let result = ctl.event(Event::InputUnavailable(id), true, false);
        assert_eq!(result.state, Some("input_unavailable"));
        assert_eq!(result.send, Some(control(id, Action::CLOSE)));
        assert!(!ctl.on());
        assert!(ctl
            .event(Event::Started(id, "USB".into()), true, false)
            .state
            .is_none());
        assert!(!ctl.on());
    }

    #[test]
    fn only_current_live_packets_are_sent_and_slots_are_released() {
        let mut controller = Controller::default();
        #[cfg(windows)]
        let start = Event::Toggle("chosen".into());
        #[cfg(target_os = "android")]
        let start = Event::SetEnabled(true);
        let open = controller.event(start, true, false).send.unwrap();
        let id = open.microphone().stream_id;
        let slots = Arc::new(Semaphore::new(1));
        let frame = |id, at| {
            let slot = slots.clone().try_acquire_owned().unwrap();
            Event::Packet(
                id,
                Packet {
                    at,
                    sequence: 8,
                    opus: vec![1],
                },
                Arc::new(slot),
            )
        };
        let mut event = |e| controller.event(e, true, false);
        assert!(event(frame(id, Instant::now())).send.is_none());
        let active = event(Event::Started(id, "USB mic".into()));
        assert_eq!(active.state, Some("active"));
        assert_eq!(active.input, "USB mic");
        assert!(event(frame(id ^ 1, Instant::now())).send.is_none());
        assert!(event(frame(id, Instant::now() - MAX_AGE * 2))
            .send
            .is_none());
        let msg = event(frame(id, Instant::now())).send.unwrap();
        assert_eq!(msg.microphone().action.enum_value(), Ok(Action::AUDIO));
        assert_eq!(msg.microphone().stream_id, id);
        assert_eq!(msg.microphone().sequence, 8);
        #[cfg(windows)]
        let stop = Event::Toggle(String::new());
        #[cfg(target_os = "android")]
        let stop = Event::SetEnabled(false);
        assert_eq!(event(stop).state, Some("off"));
        assert!(event(frame(id, Instant::now())).send.is_none());
        assert_eq!(slots.available_permits(), 1);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn revoke_drops_the_sink_and_rejects_further_packets() {
        let (send, rx) = mpsc::sync_channel(1);
        let (finish, wait) = mpsc::channel::<()>();
        let mut target = Target(Some(Downlink {
            id: 1,
            send,
            _live: Arc::new(()),
            worker: thread::spawn(move || {
                let _ = wait.recv();
            }),
        }));
        let frame = |id, len| message(id, Action::AUDIO, vec![1; len]).take_microphone();
        for invalid in [frame(2, 10), frame(1, 0), frame(1, 1276)] {
            assert!(target.receive(invalid, true, false).await.is_none());
            assert!(rx.try_recv().is_err());
        }
        assert!(target.receive(frame(1, 10), true, false).await.is_none());
        assert_eq!(rx.try_recv().unwrap().opus, vec![1; 10]);
        let reply = target.receive(frame(1, 10), false, false).await.unwrap();
        assert_eq!(reply.microphone().action.enum_value(), Ok(Action::DENIED));
        assert!(!target.on());
        assert!(target.receive(frame(1, 10), true, false).await.is_none());
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
        drop(finish);
    }
}
