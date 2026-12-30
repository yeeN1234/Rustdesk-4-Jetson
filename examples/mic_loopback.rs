//! Test the RustDesk microphone wire format using synthetic tones only.
//! No account, discovery or sound hardware. This fixture emulates the peers,
//! including the selected format, not login or desktop permissions.
use base::{
    message_proto::{microphone::Action, Message, Microphone},
    mic_audio::{mix, Block, Playout, RATE, SAMPLES},
};
use hbb_common::{
    anyhow::{bail, ensure, Context},
    protobuf::Message as _,
    sodiumoxide::{self, crypto::secretbox, randombytes::randombytes_into},
    tcp::{FramedStream, KxTranscript},
    tokio::{
        self,
        io::{self, AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
    },
    ResultType, Stream,
};
use magnum_opus::{Application::LowDelay, Bitrate, Channels::Mono, Decoder, Encoder};
use std::{f64::consts::TAU, io::IsTerminal};

const TOTAL: usize = 8 * RATE as usize;
const TONES: [f64; 3] = [950., 1550., 2350.];

// The harness supplies fresh random test material to both processes through
// anonymous pipes. Reuse the application framing without a public listener.
fn configure(mut stream: Stream, sender: bool, fixture: &[u8; 96]) -> ResultType<Stream> {
    let key = secretbox::Key::from_slice(&fixture[..32]).context("test material")?;
    stream.set_negotiated_key(
        key,
        sender,
        &KxTranscript {
            initiator_pk: &fixture[32..64],
            responder_pk: &fixture[64..],
            advertised: 1,
            picked: 1,
        },
    )?;
    ensure!(stream.is_secured());
    Ok(stream)
}

async fn pair() -> ResultType<(Stream, Stream)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let (tx, rx) = tokio::try_join!(TcpStream::connect(addr), listener.accept())?;
    ensure!(rx.1 == tx.local_addr()? && rx.1.ip().is_loopback());
    tx.set_nodelay(true)?;
    rx.0.set_nodelay(true)?;
    let mut fixture = [0; 96];
    randombytes_into(&mut fixture);
    Ok((
        configure(Stream::Tcp(FramedStream::from(tx, addr)), true, &fixture)?,
        configure(Stream::Tcp(FramedStream::from(rx.0, rx.1)), false, &fixture)?,
    ))
}

async fn private_pipe(sender: bool) -> ResultType<Stream> {
    ensure!(
        !std::io::stdin().is_terminal() && !std::io::stdout().is_terminal(),
        "Expected two private pipes"
    );
    let mut input = io::stdin();
    let mut fixture = [0; 96];
    input.read_exact(&mut fixture).await?;
    let pipe = io::join(input, io::stdout());
    let framed = FramedStream::from(pipe, "127.0.0.1:0".parse()?);
    configure(Stream::Tcp(framed), sender, &fixture)
}

fn packet(action: Action) -> Microphone {
    Microphone {
        action: action.into(),
        stream_id: 1,
        ..Default::default()
    }
}

async fn send(stream: &mut Stream, mic: Microphone) -> ResultType<()> {
    let mut message = Message::new();
    message.set_microphone(mic);
    stream.send(&message).await
}

async fn receive(stream: &mut Stream, action: Action) -> ResultType<Microphone> {
    let raw = hbb_common::timeout(8000, stream.next())
        .await?
        .context("EOF")??;
    let got = Message::parse_from_bytes(&raw)?.take_microphone();
    ensure!(
        got.stream_id == 1 && got.action == action.into(),
        "Unexpected control message"
    );
    Ok(got)
}

fn tone(start: usize, hz: f64) -> Block {
    std::array::from_fn(|i| {
        let position = (start + i) % RATE as usize;
        (0.12 * (TAU * hz * position as f64 / RATE as f64).sin()) as f32
    })
}

async fn transmit(mut stream: Stream, mixed: bool, n: usize) -> ResultType<usize> {
    let mut open = packet(Action::OPEN);
    open.short_frames = !mixed;
    open.mixed = mixed;
    send(&mut stream, open).await?;
    let ready = receive(&mut stream, Action::READY).await?;
    ensure!(ready.short_frames != mixed);
    let mut encoder = Encoder::new(RATE, Mono, LowDelay)?;
    encoder.set_bitrate(Bitrate::Bits(96_000))?;
    encoder.set_vbr(true)?;
    encoder.set_vbr_constraint(true)?;
    let mut size = 0;
    for frame in 0..TOTAL / n {
        let mut pcm = tone(frame * n, TONES[mixed as usize]);
        if mixed {
            mix(&mut pcm[..n], &tone(frame * n, TONES[2])[..n], 50);
        }
        let mut data = packet(Action::AUDIO);
        data.sequence = (frame + 1) as u64;
        data.opus = encoder.encode_vec_float(&pcm[..n], 1275)?.into();
        size += data.opus.len();
        send(&mut stream, data).await?;
    }
    send(&mut stream, packet(Action::CLOSE)).await?;
    Ok(size)
}

async fn consume(mut stream: Stream, mixed: bool, n: usize) -> ResultType<(usize, Vec<f32>)> {
    let request = receive(&mut stream, Action::OPEN).await?;
    ensure!(request.mixed == mixed && request.short_frames != mixed);
    let mut ready = packet(Action::READY);
    ready.short_frames = request.short_frames && !request.mixed;
    send(&mut stream, ready).await?;
    let mut decoder = Decoder::new(RATE, Mono)?;
    let mut playout = Playout::default();
    let mut pcm = Vec::with_capacity(TOTAL);
    let mut size = 0;
    for frame in 0..TOTAL / n {
        let data = receive(&mut stream, Action::AUDIO).await?;
        ensure!(data.sequence == (frame + 1) as u64 && (1..=1275).contains(&data.opus.len()));
        size += data.opus.len();
        let mut decoded = [0.; SAMPLES];
        ensure!(decoder.decode_float(&data.opus, &mut decoded[..n], false)? == n);
        let (rendered, length) = playout.render(Some(decoded), false, n, 1, 1);
        ensure!(length == n && rendered[..n].iter().all(|v| v.is_finite() && v.abs() <= 1.));
        pcm.extend_from_slice(&rendered[..n]);
    }
    receive(&mut stream, Action::CLOSE).await?;
    Ok((size, pcm))
}

// Ignore the first 40 ms of startup. All tones have an integer number of
// cycles in the remaining window, independent of the codec's phase delay.
fn verify(pcm: &[f32], mixed: bool) -> ResultType<[f64; 3]> {
    ensure!(pcm.len() == TOTAL);
    let stable = &pcm[RATE as usize / 25..];
    let levels = TONES.map(|hz| {
        let mut a = 0.;
        let mut b = 0.;
        for (i, &sample) in stable.iter().enumerate() {
            let phase = TAU * hz * (i % RATE as usize) as f64 / RATE as f64;
            let (sin, cos) = phase.sin_cos();
            a += sample as f64 * sin;
            b += sample as f64 * cos;
        }
        2. * a.hypot(b) / stable.len() as f64
    });
    let expected = if mixed {
        [0., 0.12, 0.06]
    } else {
        [0.12, 0., 0.]
    };
    for (value, target) in levels.into_iter().zip(expected) {
        ensure!(
            (value - target).abs() < (target * 0.1).max(0.002),
            "Level or isolation check failed"
        );
    }
    if mixed {
        ensure!(
            (0.47..0.53).contains(&(levels[2] / levels[1])),
            "Mixed level mismatch"
        );
    }
    Ok(levels)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ResultType<()> {
    ensure!(sodiumoxide::init().is_ok(), "Library initialization failed");
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mixed = match args.first().map(String::as_str) {
        Some("single") => false,
        Some("mix") => true,
        _ => bail!("Expected single or mix"),
    };
    ensure!(args.len() <= 2, "Unexpected argument");
    let n = if mixed { SAMPLES } else { SAMPLES / 2 };
    let frames = TOTAL / n;
    let mode = args.get(1).map(String::as_str);
    let pipe = mode == Some("--pipe-f32");
    #[cfg(target_os = "linux")]
    let sink = if mode == Some("--test-receiver-pcm") {
        // Only the private PipeWire fixture passes this anonymous descriptor.
        // Never write PCM to the bidirectional control pipe or to a disk path.
        let fd = std::env::var("RD_TEST_PCM_FD")?.parse::<i32>()?;
        ensure!(fd >= 3);
        let path = format!("/proc/self/fd/{fd}");
        ensure!(
            tokio::fs::read_link(&path).await?
                == std::path::Path::new("/memfd:rd-synthetic-receive (deleted)")
        );
        let f = tokio::fs::OpenOptions::new().write(true).open(path).await?;
        ensure!(f.metadata().await?.len() == 0);
        Some(f)
    } else {
        None
    };
    ensure!(
        !pipe || !std::io::stdout().is_terminal(),
        "Refusing PCM on a terminal"
    );
    let (size, pcm) = match mode {
        Some("--test-sender") => {
            let size = transmit(private_pipe(true).await?, mixed, n).await?;
            eprintln!(
                "SENT {} frames={frames} packet_ms={} opus_bytes={size}",
                args[0],
                n / 48
            );
            return Ok(());
        }
        Some("--test-receiver") => consume(private_pipe(false).await?, mixed, n).await?,
        #[cfg(target_os = "linux")]
        Some("--test-receiver-pcm") => consume(private_pipe(false).await?, mixed, n).await?,
        None | Some("--pipe-f32") => {
            let (a, b) = pair().await?;
            let (sent, result) = tokio::try_join!(transmit(a, mixed, n), consume(b, mixed, n))?;
            ensure!(sent == result.0, "Size mismatch");
            result
        }
        Some(_) => bail!("Unexpected mode"),
    };
    let [x, y, z] = verify(&pcm, mixed)?;
    let encode_pcm = || pcm.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    if pipe {
        let mut output = io::stdout();
        output.write_all(&encode_pcm()).await?;
        output.flush().await?;
    }
    #[cfg(target_os = "linux")]
    if let Some(mut output) = sink {
        output.write_all(&encode_pcm()).await?;
        output.flush().await?;
    }
    eprintln!(
        "PASS {} frames={frames} packet_ms={} opus_bytes={size} levels={x:.6},{y:.6},{z:.6}",
        args[0],
        n / 48
    );
    Ok(())
}
