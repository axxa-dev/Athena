//! The one module of this crate that names the `jni` crate. Everything else asks it for a thing and gets a plain answer.
//!
//! Rust reaches Java for one thing: the system clipboard, through `MainActivity.copyText`. A thread that calls Java is
//! attached for the call and the references it makes are freed with its frame; a Java exception never outlives the call that
//! met it, and nothing of its text is made into a Rust value.
#![allow(unsafe_code)]

use athena_api::{Sentence, sentence};
use jni::{
    AttachConfig, EnvUnowned, JValue, JavaVM,
    errors::{Error, ThrowRuntimeExAndDefault},
    objects::{JByteArray, JClass, JIntArray, JObject, JObjectArray, JString},
    refs::Global,
    signature::RuntimeMethodSignature,
    strings::JNIString,
    sys::jint,
};
use std::os::{fd::FromRawFd, unix::net::UnixStream};

/// The local references one call may make.
const FRAME_CAPACITY: usize = 8;

/// The running activity, kept for the life of the process: a global reference, valid from any thread.
pub struct Activity {
    object: Global<JObject<'static>>,
}

impl Activity {
    /// Keep the activity `object` of the virtual machine `vm`, as `AndroidApp` gives them.
    ///
    /// # Safety
    /// `vm` must be the `JavaVM` pointer of this process and `object` a live Java object (a local or a global reference)
    /// that stays valid until this call returns.
    pub unsafe fn from_raw(
        vm: *mut std::ffi::c_void,
        object: *mut std::ffi::c_void,
    ) -> Result<Self, Sentence> {
        if vm.is_null() || object.is_null() {
            return Err(sentence!("no activity to keep"));
        }
        let raw = vm.cast();
        // SAFETY: the caller promises that `vm` is the JavaVM of this process; a process has only one, which the `jni`
        // crate keeps from now on.
        let machine = unsafe { JavaVM::from_raw(raw) };
        if machine.get_raw() != raw {
            return Err(sentence!("the activity belongs to another virtual machine"));
        }
        let object: jni::sys::jobject = object.cast();
        attach(|env| {
            // SAFETY: the caller promises that `object` is live until this call returns, and the borrow ends before it
            // does: the global reference made from it is what is kept.
            let borrowed = unsafe { env.as_cast_raw::<JObject>(&object) }?;
            env.new_global_ref(&*borrowed)
        })
        .map(|object| Self { object })
    }

    /// Put `text` on the system clipboard.
    pub fn copy(&self, text: &str) -> Result<(), Sentence> {
        attach(|env| {
            let text = JString::new(env, text)?;
            let text = JObject::from(text);
            let signature = RuntimeMethodSignature::from_str("(Ljava/lang/String;)V")?;
            env.call_method(
                &self.object,
                JNIString::new("copyText"),
                signature.method_signature(),
                &[JValue::Object(&text)],
            )?;
            Ok(())
        })
    }

    /// The language of the phone, as a tag.
    pub fn language(&self) -> Option<String> {
        attach(|env| {
            let own = RuntimeMethodSignature::from_str("()Ljava/util/Locale;")?;
            let class = env.find_class(JNIString::new("java/util/Locale"))?;
            let locale = env
                .call_static_method(
                    class,
                    JNIString::new("getDefault"),
                    own.method_signature(),
                    &[],
                )?
                .l()?;
            let text = RuntimeMethodSignature::from_str("()Ljava/lang/String;")?;
            let tag = env
                .call_method(
                    &locale,
                    JNIString::new("toLanguageTag"),
                    text.method_signature(),
                    &[],
                )?
                .l()?;
            env.cast_local::<JString>(tag)?.try_to_string(env)
        })
        .ok()
    }

    /// Has the person choose a file of at most `most` bytes; what they chose goes to `reply`, and nothing if they chose none.
    pub fn pick_file(
        &self,
        reply: athena_ui::FontReply,
        most: usize,
        title: &str,
    ) -> Result<(), Sentence> {
        {
            let mut slot = FILE_REPLY.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref().is_some_and(|sender| !sender.is_closed()) {
                return Err(sentence!("Another file is being chosen already."));
            }
            *slot = Some(reply);
        }
        let result = attach(|env| {
            let title = JObject::from(JString::new(env, title)?);
            let signature = RuntimeMethodSignature::from_str("(ILjava/lang/String;)V")?;
            env.call_method(
                &self.object,
                JNIString::new("pickFile"),
                signature.method_signature(),
                &[
                    JValue::Int(i32::try_from(most).unwrap_or(i32::MAX)),
                    JValue::Object(&title),
                ],
            )?;
            Ok(())
        });
        if result.is_err() {
            FILE_REPLY.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
        result
    }

    /// Has the person say where a file is saved, by this name or another. `otherwise` is given why it was not.
    pub fn save_file(
        &self,
        name: &str,
        bytes: &[u8],
        otherwise: athena_view::extensions::Unsaved,
    ) -> Result<(), Sentence> {
        *UNSAVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(otherwise);
        attach(|env| {
            let name = JObject::from(JString::new(env, name)?);
            let bytes = JObject::from(env.byte_array_from_slice(bytes)?);
            let signature = RuntimeMethodSignature::from_str("(Ljava/lang/String;[B)V")?;
            env.call_method(
                &self.object,
                JNIString::new("saveFile"),
                signature.method_signature(),
                &[JValue::Object(&name), JValue::Object(&bytes)],
            )?;
            Ok(())
        })
    }

    /// Starts the process of a page of an extension, and gives the way to speak with it.
    pub fn start_extension(&self, id: i64) -> Result<UnixStream, Sentence> {
        let line = attach(|env| {
            let signature = RuntimeMethodSignature::from_str("(J)I")?;
            env.call_method(
                &self.object,
                JNIString::new("startExtension"),
                signature.method_signature(),
                &[JValue::Long(id)],
            )?
            .i()
        })?;
        // SAFETY: Java detached this descriptor for us, and has no other hold on it.
        Ok(unsafe { UnixStream::from_raw_fd(line) })
    }

    /// Ends the process of a page of an extension, if it has not ended.
    pub fn end_extension(&self, id: i64) {
        let _ = attach(|env| {
            let signature = RuntimeMethodSignature::from_str("(J)V")?;
            env.call_method(
                &self.object,
                JNIString::new("endExtension"),
                signature.method_signature(),
                &[JValue::Long(id)],
            )?;
            Ok(())
        });
    }

    /// Ask the person for a picture with the system's chooser; what they choose arrives at `MainActivity.profilePicture`.
    pub fn pick_picture(&self) -> Result<(), Sentence> {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("()V")?;
            env.call_method(
                &self.object,
                JNIString::new("pickPicture"),
                signature.method_signature(),
                &[],
            )?;
            Ok(())
        })
    }

    /// Whether the system is in its dark mode, as the activity's resources say now; `None` when it cannot be asked.
    pub fn night(&self) -> Option<bool> {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("()Z")?;
            env.call_method(
                &self.object,
                JNIString::new("isNightMode"),
                signature.method_signature(),
                &[],
            )?
            .z()
        })
        .ok()
    }

    /// The name the launcher shows for the app `package` of this phone's owner, or `None` when the system will not say
    /// (an app this one is not allowed to see, or one that is not installed).
    pub fn app_label(&self, package: &str) -> Option<String> {
        attach(|env| {
            let package = JString::new(env, package)?;
            let package = JObject::from(package);
            let signature =
                RuntimeMethodSignature::from_str("(Ljava/lang/String;)Ljava/lang/String;")?;
            let answer = env
                .call_method(
                    &self.object,
                    JNIString::new("appLabel"),
                    signature.method_signature(),
                    &[JValue::Object(&package)],
                )?
                .l()?;
            if answer.is_null() {
                return Ok(None);
            }
            let answer = env.cast_local::<JString>(answer)?;
            answer.try_to_string(env).map(Some)
        })
        .ok()
        .flatten()
    }

    /// The launcher icon of the app `package`, as PNG bytes, or `None` when the system will not say.
    pub fn app_icon(&self, package: &str) -> Option<Vec<u8>> {
        attach(|env| {
            let package = JString::new(env, package)?;
            let package = JObject::from(package);
            let signature = RuntimeMethodSignature::from_str("(Ljava/lang/String;)[B")?;
            let answer = env
                .call_method(
                    &self.object,
                    JNIString::new("appIcon"),
                    signature.method_signature(),
                    &[JValue::Object(&package)],
                )?
                .l()?;
            if answer.is_null() {
                return Ok(None);
            }
            let answer = env.cast_local::<JByteArray>(answer)?;
            env.convert_byte_array(&answer).map(Some)
        })
        .ok()
        .flatten()
    }

    /// Declared compatibility APIs. Missing package metadata does not imply a native connection.
    pub fn app_apis(&self, package: &str) -> Vec<String> {
        let text = attach(|env| {
            let package = JString::new(env, package)?;
            let package = JObject::from(package);
            let signature =
                RuntimeMethodSignature::from_str("(Ljava/lang/String;)Ljava/lang/String;")?;
            let answer = env
                .call_method(
                    &self.object,
                    JNIString::new("appApis"),
                    signature.method_signature(),
                    &[JValue::Object(&package)],
                )?
                .l()?;
            if answer.is_null() {
                return Ok(String::new());
            }
            let answer = env.cast_local::<JString>(answer)?;
            answer.try_to_string(env)
        })
        .unwrap_or_default();
        text.split(',')
            .filter(|api| !api.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// What the privileged process says it is, one fact per line, or `None` when none is connected to this app.
    pub fn service_state(&self) -> Option<String> {
        self.text_of("serviceState")
    }

    /// The apps attached to the privileged process, one per line, or `None` when none is connected.
    pub fn service_clients(&self) -> Option<String> {
        self.text_of("serviceClients")
    }

    /// Start or restart the privileged process; returns at once. False when another start is running.
    pub fn start_service(&self, method: &str) -> Result<bool, Sentence> {
        attach(|env| {
            let method = JString::new(env, method)?;
            let method = JObject::from(method);
            let signature = RuntimeMethodSignature::from_str("(Ljava/lang/String;)Z")?;
            env.call_method(
                &self.object,
                JNIString::new("startService"),
                signature.method_signature(),
                &[JValue::Object(&method)],
            )?
            .z()
        })
    }

    /// Where the last start is, or `None` when none was tried.
    pub fn start_progress(&self) -> Option<String> {
        self.text_of("startProgress")
    }

    /// Whether `su` is on this phone.
    pub fn root_available(&self) -> bool {
        self.boolean_action("rootAvailable")
    }

    pub fn reduced_motion(&self) -> bool {
        self.boolean_action("reducedMotion")
    }

    pub fn service_starting(&self) -> bool {
        self.boolean_action("serviceStarting")
    }

    fn boolean_action(&self, name: &str) -> bool {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("()Z")?;
            env.call_method(
                &self.object,
                JNIString::new(name),
                signature.method_signature(),
                &[],
            )?
            .z()
        })
        .unwrap_or(false)
    }

    /// Whether Athena may draw an app's request over the screen.
    pub fn overlay_allowed(&self) -> bool {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("()Z")?;
            env.call_method(
                &self.object,
                JNIString::new("overlayAllowed"),
                signature.method_signature(),
                &[],
            )?
            .z()
        })
        .unwrap_or(false)
    }

    pub fn terminal_picker(&self, voice: bool) -> Option<String> {
        self.text_of(if voice {
            "terminalVoice"
        } else {
            "terminalFile"
        })
    }
    pub fn terminal_result(&self) -> Option<String> {
        self.text_of("takeTerminalResult")
    }

    pub fn wireless_restore(&self) -> Option<bool> {
        self.text_of("wirelessRestore")?.parse().ok()
    }

    pub fn configure_wireless_restore(&self) -> Result<(), Sentence> {
        self.action("configureWirelessRestore")
    }

    /// Open the system's page where the person lets Athena draw over other apps.
    pub fn open_overlay_settings(&self) -> Result<(), Sentence> {
        self.action("openOverlaySettings")
    }

    /// How the system treats Athena without its window, as `MainActivity.batteryUse` numbers Android's three choices;
    /// `None` when it cannot be asked.
    pub fn battery_use(&self) -> Option<i32> {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("()I")?;
            env.call_method(
                &self.object,
                JNIString::new("batteryUse"),
                signature.method_signature(),
                &[],
            )?
            .i()
        })
        .ok()
    }

    /// Open Athena's page in the system's settings, where the person chooses how it may use the battery.
    pub fn open_battery_settings(&self) -> Result<(), Sentence> {
        self.action("openBatterySettings")
    }

    /// Open the system's battery page, where a phone's own battery manager is.
    pub fn open_battery_manager(&self) -> Result<(), Sentence> {
        self.action("openBatteryManager")
    }

    fn action(&self, method: &str) -> Result<(), Sentence> {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("()V")?;
            env.call_method(
                &self.object,
                JNIString::new(method),
                signature.method_signature(),
                &[],
            )?;
            Ok(())
        })
    }

    /// Open the pairing flow: the pairing notification and the phone's Wireless debugging page.
    pub fn begin_pairing(&self) -> Result<(), Sentence> {
        self.action("beginPairing")
    }

    /// The person asked the privileged process to end.
    pub fn stop_service(&self) -> Result<(), Sentence> {
        self.action("stopService")
    }

    /// Other apps' privileged services running now, "pid package name" per line; `None` without Athena's process.
    pub fn service_rivals(&self) -> Option<String> {
        self.text_of("serviceRivals")
    }

    /// How Android says Athena ended, one time per line (`athena_app::failures::endings` reads them).
    pub fn endings(&self) -> Option<String> {
        self.text_of("endings")
    }

    /// The Shizuku/Stellar managers installed, by name.
    pub fn installed_managers(&self) -> Vec<String> {
        self.text_of("installedManagers")
            .map(|text| {
                text.split(',')
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Ends the other services; how many were told to end.
    pub fn stop_rivals(&self) -> Result<i32, Sentence> {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("()I")?;
            env.call_method(
                &self.object,
                JNIString::new("stopRivals"),
                signature.method_signature(),
                &[],
            )?
            .i()
        })
    }

    /// Opens the app `package`, the owner of a service running beside Athena's.
    pub fn open_manager(&self, package: &str) -> Result<(), Sentence> {
        attach(|env| {
            let package = JString::new(env, package)?;
            let package = JObject::from(package);
            let signature = RuntimeMethodSignature::from_str("(Ljava/lang/String;)V")?;
            env.call_method(
                &self.object,
                JNIString::new("openManager"),
                signature.method_signature(),
                &[JValue::Object(&package)],
            )?;
            Ok(())
        })
    }

    /// Gives Android the package at `file`, a newer Athena, which it asks its person about.
    pub fn install(&self, file: &std::path::Path) -> Result<(), Sentence> {
        let given = attach(|env| {
            let file = JString::new(env, file.to_string_lossy())?;
            let file = JObject::from(file);
            let signature = RuntimeMethodSignature::from_str("(Ljava/lang/String;)Z")?;
            env.call_method(
                &self.object,
                JNIString::new("installNewer"),
                signature.method_signature(),
                &[JValue::Object(&file)],
            )?
            .z()
        })?;
        let refused = || sentence!("Android does not take it from Athena.");
        given.then_some(()).ok_or_else(refused)
    }

    /// Opens `url` in the browser.
    pub fn open_url(&self, url: &str) -> Result<(), Sentence> {
        attach(|env| {
            let url = JString::new(env, url)?;
            let url = JObject::from(url);
            let signature = RuntimeMethodSignature::from_str("(Ljava/lang/String;)Z")?;
            env.call_method(
                &self.object,
                JNIString::new("openUrl"),
                signature.method_signature(),
                &[JValue::Object(&url)],
            )?
            .z()
        })
        .and_then(|opened| {
            if opened {
                Ok(())
            } else {
                Err(sentence!("no browser could open it"))
            }
        })
    }

    /// The text a no-argument method of the activity returns, or `None` for null or an error.
    fn text_of(&self, method: &str) -> Option<String> {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("()Ljava/lang/String;")?;
            let answer = env
                .call_method(
                    &self.object,
                    JNIString::new(method),
                    signature.method_signature(),
                    &[],
                )?
                .l()?;
            if answer.is_null() {
                return Ok(None);
            }
            let answer = env.cast_local::<JString>(answer)?;
            answer.try_to_string(env).map(Some)
        })
        .ok()
        .flatten()
    }

    /// Ask Android to hold the host in the foreground or stop holding it.
    pub fn host_service(&self, on: bool) -> Result<(), Sentence> {
        attach(|env| {
            let signature = RuntimeMethodSignature::from_str("(Z)V")?;
            env.call_method(
                &self.object,
                JNIString::new("hostService"),
                signature.method_signature(),
                &[JValue::Bool(on)],
            )?;
            Ok(())
        })
    }
}

/// `BrokerService.decide` (see `BrokerService.java`): 1 when the app may call, 0 otherwise. `files` is the app's private
/// folder, where the permissions are kept: the process may have been started by the knock alone, with no window, and the
/// owner is then opened here (once for the whole process, shared with the window if it comes later). Anything that goes
/// wrong, a string that cannot be read or a panic, is the default of the policy below: 0, a refusal.
// The system finds this function by its exact name in the shared library, so the name must not be mangled; Rust makes
// that attribute `unsafe` because a duplicate of the same name in another library would be resolved by the linker without
// any check. SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_BrokerService_decide<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    files: JString<'local>,
) -> jint {
    let outcome = env.with_env(|env| -> Result<jint, Error> {
        let package = package.try_to_string(env)?;
        let certificate = certificate.try_to_string(env)?;
        let files = files.try_to_string(env)?;
        let Ok(user) = u32::try_from(user) else {
            return Ok(0);
        };
        Ok(jint::from(crate::admit_app(
            std::path::Path::new(&files),
            user,
            &package,
            &certificate,
        )))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `HostService.stopHost` (see `HostService.java`): the person pressed Turn off in the notification, which is the
/// emergency switch: the host stays off until turned on again.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_HostService_stopHost<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let files = files.try_to_string(env)?;
        crate::stop_host(std::path::Path::new(&files));
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// `HostService.releaseHost` (see `HostService.java`): the system refused the service that would hold the host, so it is
/// stopped; it is not turned off.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_HostService_releaseHost<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let files = files.try_to_string(env)?;
        crate::release_host(std::path::Path::new(&files));
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// The class of the service that holds the host, kept for the life of the process: it says things in the notifications of
/// the phone.
pub struct HostService(Global<JClass<'static>>);

impl HostService {
    /// Says this title and text there, or takes back what was said.
    pub fn tell(&self, said: Option<[&str; 2]>) {
        let told = attach(|env| {
            let mut java = |at: usize| java_text(env, said.map(|said| said[at].to_owned()));
            let (title, text) = (java(0)?, java(1)?);
            let signature =
                RuntimeMethodSignature::from_str("(Ljava/lang/String;Ljava/lang/String;)V")?;
            env.call_static_method(
                &self.0,
                JNIString::new("tell"),
                signature.method_signature(),
                &[JValue::Object(&title), JValue::Object(&text)],
            )?;
            Ok(())
        });
        if let Err(why) = told {
            log::error!("notifications: {why}");
        }
    }
}

/// `HostService.follow` (see `HostService.java`): the host runs without a window, and says who asks to pair.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_HostService_follow<'local>(
    mut env: EnvUnowned<'local>,
    class: JClass<'local>,
    files: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let files = files.try_to_string(env)?;
        let host = HostService(env.new_global_ref(class)?);
        crate::announce::follow(std::path::Path::new(&files), host);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// `HostService.inFront` (see `HostService.java`): the window came before the person, or went.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_HostService_inFront<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    front: bool,
) {
    crate::announce::in_front(front);
}

/// `HostService.pressed` (see `HostService.java`): the person came by the notification of who asks to pair.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_HostService_pressed<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let files = files.try_to_string(env)?;
        crate::announce::pressed(std::path::Path::new(&files));
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// Whether the host resumed after a process restart or application update.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_HostService_resume<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::resume_host(std::path::Path::new(&files)))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `HostService.asleepChanged` (see `HostService.java`): the screen went off (the phone sleeps) or on. Says whether
/// discovery may rest meanwhile.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_HostService_asleepChanged<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
    asleep: bool,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::asleep_changed(std::path::Path::new(&files), asleep))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `Words.say` (see `Words.java`): a sentence of Java's in the language everything is written in, with its places filled.
/// `device` is the language of the phone.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_Words_say<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
    device: JString<'local>,
    sentence: JString<'local>,
    with: JObjectArray<'local, JString<'local>>,
) -> JString<'local> {
    let outcome = env.with_env(|env| -> Result<JString<'local>, Error> {
        let files = files.try_to_string(env)?;
        let device = device.try_to_string(env)?;
        let sentence = sentence.try_to_string(env)?;
        let mut places = Vec::new();
        for at in 0..with.len(env)? {
            places.push(with.get_element(env, at)?.try_to_string(env)?);
        }
        let words = crate::words(std::path::Path::new(&files), Some(&device));
        let text = words.find(&sentence).unwrap_or(&sentence);
        let places: Vec<(&str, &dyn std::fmt::Display)> = places
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[place, part]| (place.as_str(), part as &dyn std::fmt::Display))
            .collect();
        let said = athena_api::languages::fill(text, &places);
        JString::new(env, said)
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// A Java string for `text`, or null.
fn java_text<'local>(
    env: &mut jni::Env<'local>,
    text: Option<String>,
) -> Result<JString<'local>, Error> {
    match text {
        Some(text) => JString::new(env, text),
        None => Ok(JString::null()),
    }
}

/// `Starter.pair` (see `Starter.java`): pair with the phone's pairing dialog. Null when paired, otherwise what to tell the person.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_Starter_pair<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
    host: JString<'local>,
    port: jint,
    code: JString<'local>,
) -> JString<'local> {
    let outcome = env.with_env(|env| -> Result<JString<'local>, Error> {
        let files = files.try_to_string(env)?;
        let host = host.try_to_string(env)?;
        let code = code.try_to_string(env)?;
        let files = std::path::Path::new(&files);
        let answer = crate::adb_pair(files, &host, port, &code).err();
        let answer = answer.map(|why| why.said_in(crate::words(files, None)).into_owned());
        java_text(env, answer)
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `Starter.run`: run a command over the phone's own ADB. "ok:" and what it printed, or "error:" and what went wrong.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_Starter_run<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
    host: JString<'local>,
    port: jint,
    command: JString<'local>,
) -> JString<'local> {
    let outcome = env.with_env(|env| -> Result<JString<'local>, Error> {
        let files = files.try_to_string(env)?;
        let host = host.try_to_string(env)?;
        let command = command.try_to_string(env)?;
        let files = std::path::Path::new(&files);
        let answer = match crate::adb_run(files, &host, port, &command) {
            Ok(output) => format!("ok:{output}"),
            Err(error) => format!("error:{}", error.said_in(crate::words(files, None))),
        };
        java_text(env, Some(answer))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `Starter.paired`: whether this app has paired with the phone's own ADB.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_Starter_paired<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::adb_paired(std::path::Path::new(&files)))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `Starter.markPaired`: the privileged service started over wireless debugging attached (see `start::mark_paired`).
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_Starter_markPaired<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::adb_mark_paired(std::path::Path::new(&files)))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `Starter.localPort`: this phone's wireless-debugging port, asked of the phone itself (see `start::local_port`); 0 when none.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_Starter_localPort<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
) -> jint {
    crate::start::local_port().map_or(0, jint::from)
}

/// `ManagerLink.touch`: the privileged process came or went; an open window reads its state again.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ManagerLink_touch<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let files = files.try_to_string(env)?;
        crate::touch(std::path::Path::new(&files));
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// `DebugNative.testGrant` (see `DebugReceiver.java`, which exists only in the debug build): allow an app for a few seconds.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_DebugNative_testGrant<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    files: JString<'local>,
    seconds: jni::sys::jlong,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let package = package.try_to_string(env)?;
        let certificate = certificate.try_to_string(env)?;
        let files = files.try_to_string(env)?;
        let (Ok(user), Ok(seconds)) = (u32::try_from(user), u64::try_from(seconds)) else {
            return Ok(false);
        };
        Ok(crate::test_grant(
            std::path::Path::new(&files),
            user,
            &package,
            &certificate,
            seconds,
        ))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// The common body of `ManagerLink.decide` and `ManagerLink.peek`: where the app stands, in the number `app_answer` explains.
/// Anything that goes wrong is -1, a refusal.
fn app_answer_of<'local>(
    env: &mut jni::Env<'local>,
    user: jint,
    package: &JString<'local>,
    certificate: &JString<'local>,
    files: &JString<'local>,
    ask: bool,
) -> Result<jni::sys::jlong, Error> {
    let package = package.try_to_string(env)?;
    let certificate = certificate.try_to_string(env)?;
    let files = files.try_to_string(env)?;
    let Ok(user) = u32::try_from(user) else {
        return Ok(-1);
    };
    Ok(crate::app_answer(
        std::path::Path::new(&files),
        user,
        &package,
        &certificate,
        ask,
    ))
}

/// `ManagerLink.decide` (see `ManagerLink.java`): the privileged process asks for an app that wants to use it now.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ManagerLink_decide<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    files: JString<'local>,
) -> jni::sys::jlong {
    let outcome =
        env.with_env(|env| app_answer_of(env, user, &package, &certificate, &files, true));
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ManagerLink.record`: the privileged process told what a client did or met; kept among the events (see `record_event`).
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ManagerLink_record<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    who: JString<'local>,
    files: JString<'local>,
    what: JString<'local>,
    detail: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let who = who.try_to_string(env)?;
        let files = files.try_to_string(env)?;
        let what = what.try_to_string(env)?;
        let detail = detail.try_to_string(env)?;
        crate::record_event(std::path::Path::new(&files), &who, &what, &detail);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ManagerLink.peek`: the same question, asked without leaving a request behind.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ManagerLink_peek<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    files: JString<'local>,
) -> jni::sys::jlong {
    let outcome =
        env.with_env(|env| app_answer_of(env, user, &package, &certificate, &files, false));
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ManagerLink.waitChange`: blocks the calling Java thread until the permissions change; no timer, no polling.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ManagerLink_waitChange<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
    seen: jni::sys::jlong,
) -> jni::sys::jlong {
    let outcome = env.with_env(|env| -> Result<jni::sys::jlong, Error> {
        let files = files.try_to_string(env)?;
        let seen = u64::try_from(seen).unwrap_or(0);
        let generation = crate::wait_change(std::path::Path::new(&files), seen);
        Ok(i64::try_from(generation).unwrap_or(i64::MAX))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// Whether the host started at boot.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_BootReceiver_boot<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::boot(std::path::Path::new(&files)))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// The local Android build refreshes the tunnel when Wi-Fi comes back.
// SAFETY: this is the only export with this JNI name and matches WirelessRestore.refreshPort.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_WirelessRestore_refreshPort<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
    reported_port: jint,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::refresh_wireless_port(
            std::path::Path::new(&files),
            reported_port,
        ))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `BootReceiver.serviceOnBoot`: whether the privileged service is to be started now that the phone has started.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_BootReceiver_serviceOnBoot<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::service_on_boot(std::path::Path::new(&files)))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `PermissionPanel.standing`: where the app stands, asked without leaving a request behind (see `app_answer`).
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_PermissionPanel_standing<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    files: JString<'local>,
) -> jni::sys::jlong {
    let outcome =
        env.with_env(|env| app_answer_of(env, user, &package, &certificate, &files, false));
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `PermissionPanel.answer`: the person answered in the panel; see `answer_app`.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_PermissionPanel_answer<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    files: JString<'local>,
    how: jint,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let package = package.try_to_string(env)?;
        let certificate = certificate.try_to_string(env)?;
        let files = files.try_to_string(env)?;
        let Ok(user) = u32::try_from(user) else {
            return Ok(false);
        };
        Ok(crate::answer_app(
            std::path::Path::new(&files),
            user,
            &package,
            &certificate,
            how,
        ))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `PermissionPanel.colours`: the window's colours now, for the panel drawn outside it; see `colours`.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_PermissionPanel_colours<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
    dark: bool,
) -> JIntArray<'local> {
    let outcome = env.with_env(|env| -> Result<JIntArray<'local>, Error> {
        let files = files.try_to_string(env)?;
        let colours = crate::colours(std::path::Path::new(&files), dark);
        let array = env.new_int_array(colours.len())?;
        array.set_region(env, 0, &colours)?;
        Ok(array)
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// Attach this thread if it is not yet, and run `body` in a local frame of its own. What `body` leaves pending in Java is
/// cleared inside the frame, so that the `jni` crate never has to make a value of its text.
fn attach<T>(body: impl FnOnce(&mut jni::Env<'_>) -> Result<T, Error>) -> Result<T, Sentence> {
    let vm = JavaVM::singleton().map_err(|_| sentence!("the Java machine is not available"))?;
    vm.attach_current_thread_with_config(AttachConfig::default, Some(FRAME_CAPACITY), |env| {
        let result = body(&mut *env);
        env.exception_clear();
        result
    })
    .map_err(|_| sentence!("the call into Android failed"))
}

/// Told why the file that is being saved was not.
static UNSAVED: std::sync::Mutex<Option<athena_view::extensions::Unsaved>> =
    std::sync::Mutex::new(None);

// SAFETY: this is the only export corresponding to NewerAthena.refused.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_NewerAthena_refused<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    problem: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let why = match problem.is_null() {
            true => None,
            false => Some(match problem.try_to_string(env)?.trim() {
                "" => sentence!("Android did not install it."),
                why => sentence!("Android did not install it: {reason}", reason = why),
            }),
        };
        crate::updates::refused(why);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

// SAFETY: this is the only export corresponding to MainActivity.fileUnsaved.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_MainActivity_fileUnsaved<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    problem: JString<'local>,
) {
    let told = UNSAVED.lock().unwrap_or_else(|e| e.into_inner()).take();
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let why = match problem.try_to_string(env)?.as_str() {
            "nobody" => sentence!("No app here can choose where a file is saved."),
            _ => sentence!("The file could not be written there."),
        };
        if let Some(told) = told {
            told(why);
        }
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ExtensionService.serve`: runs an extension over `line` until its other side is closed. This is the process Android
/// isolates: nothing else of Athena runs in it.
// SAFETY: this is the only export corresponding to ExtensionService.serve.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ExtensionService_serve<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    line: jint,
) {
    // SAFETY: Java detached this descriptor for us, and has no other hold on it.
    let line = unsafe { UnixStream::from_raw_fd(line) };
    if let Ok(back) = line.try_clone() {
        // Why it ended was told over the line, or there is nobody left to tell.
        let _ = athena_plugin_runtime::serve(std::io::BufReader::new(line), back);
    }
}

static FILE_REPLY: std::sync::Mutex<Option<athena_ui::FontReply>> = std::sync::Mutex::new(None);

/// A null array means cancellation. Only bytes from the chosen document cross JNI.
// SAFETY: this is the only export corresponding to MainActivity.filePicked.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_MainActivity_filePicked<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    data: JByteArray<'local>,
    problem: JString<'local>,
) {
    let Some(reply) = FILE_REPLY.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let result = if !problem.is_null() {
            Err(match problem.try_to_string(env)?.as_str() {
                "nobody" => sentence!("No app here can choose a file."),
                "large" => sentence!("The file is too large."),
                _ => sentence!("That file could not be read."),
            })
        } else if data.is_null() {
            Ok(None)
        } else {
            Ok(Some(env.convert_byte_array(&data)?))
        };
        let _ = reply.send(result);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `MainActivity.profilePicture`: the picture the person chose for this phone's profile, already made square by the system;
/// the words of what went wrong, or null.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_MainActivity_profilePicture<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
    rgba: JByteArray<'local>,
) -> JString<'local> {
    let outcome = env.with_env(|env| -> Result<JString<'local>, Error> {
        let files = files.try_to_string(env)?;
        let files = std::path::Path::new(&files);
        let rgba = env.convert_byte_array(&rgba)?;
        let problem = crate::profile_picture(files, &rgba).err();
        let problem = problem.map(|why| why.said_in(crate::words(files, None)).into_owned());
        java_text(env, problem)
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// The app a caller is, as `Callers.java` was told by the system.
fn app(
    env: &mut jni::Env<'_>,
    user: jint,
    package: &JString<'_>,
    certificate: &JString<'_>,
) -> Result<Option<athena_core::Principal>, Error> {
    let (package, certificate) = (package.try_to_string(env)?, certificate.try_to_string(env)?);
    Ok(athena_core::Principal::from_app_id(&format!("{user}:{package}:{certificate}")).ok())
}

/// `ConnectionsService`, kept for the life of the process: it hands streams to the apps that offer something.
pub struct ConnectionsService(Global<JClass<'static>>);

impl ConnectionsService {
    /// Gives the descriptor `stream` to the app; `false` when it does not offer that now.
    pub fn hand(&self, app: &str, service: &str, stream: std::os::fd::RawFd) -> bool {
        let handed = attach(|env| {
            let (app, service) = (JString::new(env, app)?, JString::new(env, service)?);
            let signature =
                RuntimeMethodSignature::from_str("(Ljava/lang/String;Ljava/lang/String;I)Z")?;
            env.call_static_method(
                &self.0,
                JNIString::new("hand"),
                signature.method_signature(),
                &[
                    JValue::Object(&app),
                    JValue::Object(&service),
                    JValue::Int(stream),
                ],
            )?
            .z()
        });
        handed.unwrap_or_else(|why| {
            log::error!("connections: {why}");
            false
        })
    }
}

/// `ConnectionsService.follow`: from here on the devices that call for what an app offers are handed to it.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ConnectionsService_follow<'local>(
    mut env: EnvUnowned<'local>,
    class: JClass<'local>,
    files: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let files = files.try_to_string(env)?;
        let apps = ConnectionsService(env.new_global_ref(class)?);
        crate::connections::follow(std::path::Path::new(&files), apps);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// `ConnectionsService.reachable`: whether paired devices can reach this phone now.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ConnectionsService_reachable<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::connections::reachable(std::path::Path::new(&files)))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ConnectionsService.everywhere`: whether the app has every paired device for the service.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ConnectionsService_everywhere<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    service: JString<'local>,
    files: JString<'local>,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let (service, files) = (service.try_to_string(env)?, files.try_to_string(env)?);
        let files = std::path::Path::new(&files);
        Ok(app(env, user, &package, &certificate)?
            .is_some_and(|app| crate::connections::is_everywhere(files, &app, &service)))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ConnectionsService.anyCaller`: whether a device is paired that could be let to what an app offers.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ConnectionsService_anyCaller<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files: JString<'local>,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        Ok(crate::connections::any_caller(std::path::Path::new(&files)))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ConnectionsService.devices`: what the app may open, or with `offered` who may reach what it offers, as JSON.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ConnectionsService_devices<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    files: JString<'local>,
    offered: bool,
) -> JString<'local> {
    let outcome = env.with_env(|env| -> Result<JString<'local>, Error> {
        let files = files.try_to_string(env)?;
        let rows = match app(env, user, &package, &certificate)? {
            Some(app) => {
                let files = std::path::Path::new(&files);
                match offered {
                    true => crate::connections::let_in_by(files, &app),
                    false => crate::connections::of(files, &app),
                }
            }
            None => Ok("[]".to_owned()),
        };
        let rows = rows.unwrap_or_else(|error| {
            log::error!("connections: {error}");
            "[]".to_owned()
        });
        JString::new(env, rows)
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ConnectionsService.open`: carries a service over `local`. Empty when it does, else the reason's number and its words.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ConnectionsService_open<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    device: JString<'local>,
    service: JString<'local>,
    files: JString<'local>,
    local: jint,
) -> JString<'local> {
    // SAFETY: Java detached this descriptor for us, and has no other hold on it.
    let local = unsafe { UnixStream::from_raw_fd(local) };
    let outcome = env.with_env(|env| -> Result<JString<'local>, Error> {
        let files = files.try_to_string(env)?;
        let (device, service) = (device.try_to_string(env)?, service.try_to_string(env)?);
        let opened = match app(env, user, &package, &certificate)? {
            Some(app) => {
                let files = std::path::Path::new(&files);
                crate::connections::open(files, app, &device, &service, local)
            }
            None => Err((0, String::new())),
        };
        JString::new(
            env,
            match opened {
                Ok(()) => String::new(),
                Err((why, words)) => format!("{why} {words}"),
            },
        )
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ChooseDeviceActivity.choices`: the paired devices as JSON, with `offered` those that may be let to what the app offers;
/// empty when `service` is no name it can have.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ChooseDeviceActivity_choices<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    service: JString<'local>,
    files: JString<'local>,
    offered: bool,
) -> JString<'local> {
    let outcome = env.with_env(|env| -> Result<JString<'local>, Error> {
        let (service, files) = (service.try_to_string(env)?, files.try_to_string(env)?);
        let files = std::path::Path::new(&files);
        let rows = match app(env, user, &package, &certificate)? {
            Some(app) if offered => crate::connections::callers(files, &app, &service),
            Some(app) => crate::connections::choices(files, &app, &service),
            None => return JString::new(env, ""),
        };
        JString::new(env, rows.unwrap_or_default())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ChooseDeviceActivity.askOffers`: which devices offer the service now, as JSON. Waits for them.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ChooseDeviceActivity_askOffers<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    service: JString<'local>,
    files: JString<'local>,
) -> JString<'local> {
    let outcome = env.with_env(|env| -> Result<JString<'local>, Error> {
        let (service, files) = (service.try_to_string(env)?, files.try_to_string(env)?);
        let rows = crate::connections::ask_offers(std::path::Path::new(&files), &service);
        JString::new(env, rows.unwrap_or_else(|_| "[]".to_owned()))
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}

/// `ChooseDeviceActivity.allow`: the person chose that device for the app. Whether it was kept.
// SAFETY: as for `Java_ro_athena_BrokerService_decide`, this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_ChooseDeviceActivity_allow<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    user: jint,
    package: JString<'local>,
    certificate: JString<'local>,
    device: JString<'local>,
    service: JString<'local>,
    files: JString<'local>,
    offered: bool,
) -> bool {
    let outcome = env.with_env(|env| -> Result<bool, Error> {
        let files = files.try_to_string(env)?;
        let (device, service) = (device.try_to_string(env)?, service.try_to_string(env)?);
        let Some(app) = app(env, user, &package, &certificate)? else {
            return Ok(false);
        };
        let files = std::path::Path::new(&files);
        let allowed = match offered {
            true => crate::connections::let_in(files, app, &device, &service),
            false => crate::connections::allow(files, app, &device, &service),
        };
        if let Err(error) = &allowed {
            log::error!("connections: {error}");
        }
        Ok(allowed.is_ok())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>()
}
