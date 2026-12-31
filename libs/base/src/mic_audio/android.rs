//! Foreground Android controller capture. This never opens the playback-capture
//! service or changes the input/output route used by ordinary voice calls.
use super::{RATE, SAMPLES};
use anyhow::{ensure, Result};
use jni::{
    objects::{JObject, JValue},
    JNIEnv, JavaVM,
};
use std::{
    thread,
    time::{Duration, Instant},
};

const AUDIO_RECORD: &str = "android/media/AudioRecord";
const PROCESS_INFO: &str = "android/app/ActivityManager$RunningAppProcessInfo";
const MIC: i32 = 1;
const MONO: i32 = 16;
const PCM_16BIT: i32 = 2;
const READ_NON_BLOCKING: i32 = 1;
const INITIALIZED: i32 = 1;
const RECORDING: i32 = 3;
const IMPORTANCE_FOREGROUND: i32 = 100;

fn check_foreground(env: &mut JNIEnv, info: &JObject) -> Result<()> {
    env.call_static_method(
        "android/app/ActivityManager",
        "getMyMemoryState",
        "(Landroid/app/ActivityManager$RunningAppProcessInfo;)V",
        &[JValue::Object(info)],
    )?;
    let importance = env.get_field(info, "importance", "I")?.i()?;
    ensure!(importance == IMPORTANCE_FOREGROUND, "App not in foreground");
    Ok(())
}

/// Call on the session's dedicated microphone thread, only after the peer
/// accepts OPEN. A stop while permission or READY is pending must not record.
pub fn capture(
    vm: &JavaVM,
    app: &JObject,
    fast: bool,
    cancelled: impl Fn() -> bool,
    mut emit: impl FnMut(&[i16]) -> Result<()>,
) -> Result<()> {
    let mut env = vm.attach_current_thread()?;
    let result = env.with_local_frame(16, |env| -> Result<()> {
        let sdk = env
            .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
            .i()?;
        ensure!(sdk >= 23, "AudioRecord nonblocking reads require Android 6");
        let permission = env.new_string("android.permission.RECORD_AUDIO")?;
        let granted = env
            .call_method(
                app,
                "checkSelfPermission",
                "(Ljava/lang/String;)I",
                &[JValue::Object(&permission)],
            )?
            .i()?;
        ensure!(granted == 0, "Microphone permission denied");
        let info = env.new_object(PROCESS_INFO, "()V", &[])?;
        check_foreground(env, &info)?;
        let rate = JValue::Int(RATE as i32);
        let channels = JValue::Int(MONO);
        let encoding = JValue::Int(PCM_16BIT);
        let minimum = env
            .call_static_method(
                AUDIO_RECORD,
                "getMinBufferSize",
                "(III)I",
                &[rate, channels, encoding],
            )?
            .i()?;
        ensure!(minimum > 0, "48 kHz mono input unavailable");
        let count = if fast { SAMPLES / 2 } else { SAMPLES };
        let buffer = env.new_short_array(count as i32)?;
        if cancelled() {
            return Ok(());
        }
        let recorder = env.new_object(
            AUDIO_RECORD,
            "(IIIII)V",
            &[
                JValue::Int(MIC),
                rate,
                channels,
                encoding,
                JValue::Int(minimum.max((SAMPLES * 2 * 2) as i32)),
            ],
        )?;
        // Always release on this thread, including after a failed start or JNI exception.
        let run = (|| -> Result<()> {
            let state = env.call_method(&recorder, "getState", "()I", &[])?.i()?;
            ensure!(state == INITIALIZED, "AudioRecord not initialized");
            if cancelled() {
                return Ok(());
            }
            env.call_method(&recorder, "startRecording", "()V", &[])?;
            let state = env
                .call_method(&recorder, "getRecordingState", "()I", &[])?
                .i()?;
            ensure!(state == RECORDING, "AudioRecord did not start");
            let mut samples = [0i16; SAMPLES];
            let mut filled = 0usize;
            let mut last_frame = Instant::now();
            let mut checked = last_frame;
            while !cancelled() {
                // Flutter also sends an explicit stop on pause. Check here too so
                // a blocked socket or a suspended UI cannot keep capturing.
                if checked.elapsed() >= Duration::from_millis(250) {
                    check_foreground(env, &info)?;
                    checked = Instant::now();
                }
                ensure!(
                    last_frame.elapsed() < Duration::from_secs(2),
                    "AudioRecord stalled"
                );
                let remaining = (count - filled) as i32;
                let read = env
                    .call_method(
                        &recorder,
                        "read",
                        "([SIII)I",
                        &[
                            JValue::Object(&buffer),
                            JValue::Int(filled as i32),
                            JValue::Int(remaining),
                            JValue::Int(READ_NON_BLOCKING),
                        ],
                    )?
                    .i()?;
                ensure!((0..=remaining).contains(&read), "AudioRecord read failed");
                if read == 0 {
                    thread::sleep(Duration::from_millis(2));
                    continue;
                }
                filled += read as usize;
                if filled == count {
                    env.get_short_array_region(&buffer, 0, &mut samples[..count])?;
                    if cancelled() {
                        break;
                    }
                    emit(&samples[..count])?;
                    filled = 0;
                    last_frame = Instant::now();
                }
            }
            Ok(())
        })();
        if env.exception_check()? {
            env.exception_clear()?;
        }
        // AudioRecord.release() stops an active recording, too.
        env.call_method(&recorder, "release", "()V", &[])?;
        run
    });
    if env.exception_check()? {
        env.exception_clear()?;
    }
    result
}
