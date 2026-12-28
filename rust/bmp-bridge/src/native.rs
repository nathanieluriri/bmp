//! The audio side doors: PCM goes between Rust and the platform's own audio
//! threads without passing through Dart.
//!
//! Every captured block used to travel capture thread, Android main thread,
//! platform channel, Dart isolate, Rust. Any frame the UI was busy drawing held
//! the audio up, which is most of what the jitter buffer then had to absorb.

use bmp_audio_engine::HostPull;
use bmp_common::MediaCommand;
use bmp_networking::Uplink;
use std::sync::Mutex;

static UPLINK: Mutex<Option<Uplink>> = Mutex::new(None);
static PULL: Mutex<Option<HostPull>> = Mutex::new(None);

fn get<T: Clone>(slot: &Mutex<Option<T>>) -> Option<T> {
    slot.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub(crate) fn set_uplink(u: Option<Uplink>) {
    *UPLINK.lock().unwrap_or_else(|p| p.into_inner()) = u;
}

pub(crate) fn uplink() -> Option<Uplink> {
    get(&UPLINK)
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn set_pull(p: Option<HostPull>) {
    *PULL.lock().unwrap_or_else(|p| p.into_inner()) = p;
}

/// Hand over captured 48 kHz stereo. Returns the media key the hub wants pressed
/// on this device, 0 for none, or -1 when nothing is sending.
pub fn push_captured(samples: &[i16]) -> i32 {
    let Some(up) = uplink().filter(|u| !u.stopped()) else {
        return -1;
    };
    let mut pcm = [0.0f32; 1920];
    for chunk in samples.chunks(pcm.len()) {
        for (o, s) in pcm.iter_mut().zip(chunk) {
            *o = *s as f32 / 32_768.0;
        }
        up.push(&pcm[..chunk.len()]);
    }
    up.take_media().map_or(0, |c| c as i32)
}

/// Fill `out` with the hub's mix. `false` when no hub is running.
pub fn render(out: &mut [f32]) -> bool {
    match get(&PULL) {
        Some(p) => p.render(out),
        None => {
            out.fill(0.0);
            false
        }
    }
}

/// Press a media key on this computer.
pub(crate) fn press_media_key(command: MediaCommand, playing: bool) {
    // The keyboard only has one play/pause toggle, so it must not be pressed when
    // the player is already in the wanted state.
    let vk: u8 = match command {
        MediaCommand::Pause if playing => 0xB3,
        MediaCommand::Play if !playing => 0xB3,
        MediaCommand::Pause | MediaCommand::Play => return,
        MediaCommand::Next => 0xB0,
        MediaCommand::Previous => 0xB1,
    };
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
        }
        // SAFETY: synthesises one key press and release; no pointers involved.
        unsafe {
            keybd_event(vk, 0, 0, 0);
            keybd_event(vk, 0, 2, 0);
        }
    }
    #[cfg(not(windows))]
    log::debug!("bmp: media key {vk:#x} has nowhere to go on this platform");
}

/// The Windows runner calls this when the session ends: nothing of BMP gets to clean
/// up after that.
#[cfg(windows)]
#[no_mangle]
pub extern "C" fn bmp_session_ends() {
    bmp_audio_engine::quiet::give_back_now();
}

/// Entry points for `local.bmp.bmp_mobile.Native`.
#[cfg(target_os = "android")]
mod jni {
    use jni_sys::{jboolean, jclass, jint, jobject, JNIEnv};

    /// Address of a direct buffer, when it really holds `bytes` bytes.
    unsafe fn direct(env: *mut JNIEnv, buf: jobject, bytes: usize) -> Option<*mut u8> {
        let address = (**env).GetDirectBufferAddress?;
        let capacity = (**env).GetDirectBufferCapacity?;
        let p = address(env, buf) as *mut u8;
        (!p.is_null() && p as usize % 4 == 0 && capacity(env, buf) as usize >= bytes).then_some(p)
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_local_bmp_bmp_1mobile_Native_push(
        env: *mut JNIEnv,
        _: jclass,
        buf: jobject,
        samples: jint,
    ) -> jint {
        let n = samples.max(0) as usize;
        match direct(env, buf, n * 2) {
            Some(p) => super::push_captured(std::slice::from_raw_parts(p as *const i16, n)),
            None => -1,
        }
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_local_bmp_bmp_1mobile_Native_render(
        env: *mut JNIEnv,
        _: jclass,
        buf: jobject,
        samples: jint,
    ) -> jboolean {
        let n = samples.max(0) as usize;
        match direct(env, buf, n * 4) {
            Some(p) => super::render(std::slice::from_raw_parts_mut(p as *mut f32, n)) as jboolean,
            None => 0,
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_local_bmp_bmp_1mobile_Native_raisePriority(
        _: *mut JNIEnv,
        _: jclass,
    ) {
        bmp_audio_engine::thread::raise_priority();
    }

    #[no_mangle]
    pub extern "system" fn Java_local_bmp_bmp_1mobile_Native_mediaPlaying(
        _: *mut JNIEnv,
        _: jclass,
        playing: jboolean,
    ) {
        if let Some(u) = super::uplink() {
            u.media_playing(playing != 0);
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_local_bmp_bmp_1mobile_Native_pauseSource(
        _: *mut JNIEnv,
        _: jclass,
        on: jboolean,
    ) {
        crate::api::pause_source(on != 0);
    }

    #[no_mangle]
    pub extern "system" fn Java_local_bmp_bmp_1mobile_Native_endSource(_: *mut JNIEnv, _: jclass) {
        if let Some(u) = super::uplink() {
            u.stop();
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_local_bmp_bmp_1mobile_Native_holdAll(
        _: *mut JNIEnv,
        _: jclass,
        on: jboolean,
    ) {
        let _ = crate::api::hold_all(on != 0);
    }

    #[no_mangle]
    pub extern "system" fn Java_local_bmp_bmp_1mobile_Native_endHub(_: *mut JNIEnv, _: jclass) {
        crate::api::end_hub();
    }
}
