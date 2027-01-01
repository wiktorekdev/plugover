//! The way to and from the Kotlin half, `Native` in android/kotlin/Native.kt: one call each way, both
//! JSON, and one for the open file of a USB device.

use anyhow::{Context, Result, anyhow, bail};
use jni::{
    EnvUnowned, JValue, JavaVM,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JString},
    refs::Global,
    sys::{jboolean, jint},
};
use std::{
    os::fd::{FromRawFd, OwnedFd},
    sync::OnceLock,
};

/// Threads Android did not start cannot look the app's classes up, so the first call keeps it.
static NATIVE: OnceLock<Global<JClass<'static>>> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_wiktorekdev_plugover_Native_hear<'a>(mut env: EnvUnowned<'a>, native: JClass<'a>, event: JString<'a>) -> JString<'a> {
    env.with_env(|env| -> jni::errors::Result<_> {
        if NATIVE.get().is_none() {
            let _ = NATIVE.set(env.new_global_ref(&native)?);
        }
        let event = event.try_to_string(env)?;
        let answer = super::hear(&event).unwrap_or_else(|e| {
            eprintln!("{e:#}");
            String::new()
        });
        env.new_string(answer)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// Whether a receiver gets the key, so that Android does not.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_wiktorekdev_plugover_Native_key<'a>(_: EnvUnowned<'a>, _: JClass<'a>, keyboard: jint, code: jint, down: jboolean) -> jboolean {
    super::keys::pressed(keyboard, code, down)
}

fn native() -> Result<&'static Global<JClass<'static>>> {
    NATIVE.get().context("Android has not started the app yet")
}

/// What Kotlin answers starts with `+`, or with `-` when it is why it did not work.
pub fn ask(what: &str) -> Result<String> {
    let native = native()?;
    let answer = JavaVM::singleton()?.attach_current_thread(|env| -> jni::errors::Result<String> {
        let what = env.new_string(what)?;
        let answer = env.call_static_method(native, jni_str!("ask"), jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"), &[JValue::Object(&what)])?.l()?;
        env.cast_local::<JString>(answer)?.try_to_string(env)
    })?;
    match answer.split_at_checked(1) {
        Some(("+", said)) => Ok(said.into()),
        Some((_, why)) => bail!("{why}"),
        None => bail!("Android did not say what went wrong"),
    }
}

/// Opens a USB device the user allowed.
pub fn open(device: &str) -> Result<OwnedFd> {
    let native = native()?;
    let fd = JavaVM::singleton()?.attach_current_thread(|env| -> jni::errors::Result<i32> {
        let device = env.new_string(device)?;
        env.call_static_method(native, jni_str!("open"), jni_sig!("(Ljava/lang/String;)I"), &[JValue::Object(&device)])?.i()
    })?;
    if fd < 0 {
        return Err(anyhow!("it is not allowed in Plugover there, or it was unplugged"));
    }
    // SAFETY: Kotlin made this copy for us and let go of it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}
