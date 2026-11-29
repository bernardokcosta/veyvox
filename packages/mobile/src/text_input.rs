use egui::{Id, Response, TextEdit, Ui};

#[derive(Clone, Copy)]
pub(crate) enum InputRole {
    Text,
    Server,
    Username,
    Password { masked: bool },
}

impl InputRole {
    fn configure(self, editor: TextEdit<'_>) -> TextEdit<'_> {
        match self {
            Self::Password { masked } => editor.password(masked),
            _ => editor,
        }
    }
}

#[derive(Default)]
pub(crate) struct TextInput {
    #[cfg(target_os = "android")]
    android: Option<AndroidInput>,
}

impl TextInput {
    #[cfg(target_os = "android")]
    pub(crate) fn for_android(app: winit::platform::android::activity::AndroidApp) -> Self {
        Self {
            android: Some(AndroidInput {
                app,
                active: None,
                completed: None,
            }),
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn begin_frame(&mut self, ctx: &egui::Context) {
        if let Some(android) = &mut self.android {
            android.completed = None;
            if let Some(result) = android.poll(ctx) {
                if let (Some(id), Some(value)) = (android.active.take(), result.strip_prefix('1')) {
                    android.completed = Some((id, value.to_owned()));
                }
            }
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        id: Id,
        value: &mut String,
        label: &str,
        role: InputRole,
        editor: impl for<'a> FnOnce(&'a mut String) -> TextEdit<'a>,
    ) -> Response {
        #[cfg(target_os = "android")]
        if let Some(android) = &mut self.android {
            if android
                .completed
                .as_ref()
                .is_some_and(|(target, _)| *target == id)
            {
                if let Some((_, text)) = android.completed.take() {
                    *value = text;
                }
            }
            let display = ui.add(
                role.configure(editor(&mut *value))
                    .id(id)
                    .interactive(false),
            );
            let response = ui.interact(display.rect, id.with("native-text"), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, response.enabled(), label)
            });
            if response.clicked() && android.active.is_none() {
                if android.open(label, value, role).is_ok() {
                    android.active = Some(id);
                    ui.ctx().request_repaint();
                } else {
                    log::warn!("Could not open the Android text editor");
                }
            }
            return response;
        }
        #[cfg(not(target_os = "android"))]
        let _ = label;
        ui.add(role.configure(editor(value)).id(id))
    }
}

#[cfg(target_os = "android")]
struct AndroidInput {
    app: winit::platform::android::activity::AndroidApp,
    active: Option<Id>,
    completed: Option<(Id, String)>,
}

#[cfg(target_os = "android")]
impl AndroidInput {
    fn open(&self, label: &str, value: &str, role: InputRole) -> jni::errors::Result<()> {
        use jni::{jni_sig, jni_str, objects::JObject, refs::Global, JValue, JavaVM};

        let (role, masked) = match role {
            InputRole::Text => (0, false),
            InputRole::Server => (1, false),
            InputRole::Username => (2, false),
            InputRole::Password { masked } => (3, masked),
        };
        JavaVM::singleton()?.attach_current_thread_for_scope(|env| {
            let activity = self.app.activity_as_ptr() as jni::sys::jobject;
            // AndroidApp owns this global JNI reference for the entire call.
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity)? };
            let title = env.new_string(label)?;
            let value = env.new_string(value)?;
            env.call_method(
                activity,
                jni_str!("showTextEditor"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;IZ)V"),
                &[
                    JValue::Object(&title),
                    JValue::Object(&value),
                    JValue::Int(role),
                    JValue::Bool(masked),
                ],
            )?;
            Ok(())
        })
    }

    fn poll(&self, ctx: &egui::Context) -> Option<String> {
        use jni::{
            jni_sig, jni_str,
            objects::{JObject, JString},
            refs::Global,
            JavaVM,
        };

        self.active?;
        let read = || -> jni::errors::Result<Option<String>> {
            JavaVM::singleton()?.attach_current_thread_for_scope(|env| {
                let activity = self.app.activity_as_ptr() as jni::sys::jobject;
                // AndroidApp owns this global JNI reference for the entire call.
                let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity)? };
                let result = env
                    .call_method(
                        activity,
                        jni_str!("takeTextEditResult"),
                        jni_sig!("()Ljava/lang/String;"),
                        &[],
                    )?
                    .l()?;
                if result.is_null() {
                    return Ok(None);
                }
                let result = env.cast_local::<JString>(result)?;
                Ok(Some(result.try_to_string(env)?))
            })
        };
        match read() {
            Ok(None) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
                None
            }
            Ok(Some(value)) => Some(value),
            Err(_) => {
                log::warn!("Could not read the Android text editor");
                Some("0".to_owned())
            }
        }
    }
}
