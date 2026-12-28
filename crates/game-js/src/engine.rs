//! The JavaScript engine, and what it lets a script reach.

use std::cell::{Cell, RefCell};

use boa_engine::{
    Context, JsNativeError, JsResult, JsString, JsValue, Module, NativeFunction, Source,
    builtins::promise::PromiseState, js_string, object::builtins::JsFunction,
};

use crate::{Broken, MAX_FRAME, frames::Channel};

const PRELUDE: &str = include_str!("prelude.js");
/// What a script exports.
const FACTORY: &str = "createGamePlugin";
/// Calls within calls. Beyond it a call fails, which a script cannot catch, well before the
/// stack of the module is used up.
const MAX_DEPTH: usize = 400;

/// What the functions of the prelude work with.
struct Wires {
    channel: RefCell<Channel>,
    answer: RefCell<Option<String>>,
    /// The other side is gone, so nothing makes sense any more.
    is_cut: Cell<bool>,
}

pub(crate) struct Engine {
    context: Context,
    dispatch: JsFunction,
}

impl Engine {
    pub(crate) fn new(channel: Channel) -> Result<Self, Broken> {
        let mut context = Context::default();
        context.runtime_limits_mut().set_recursion_limit(MAX_DEPTH);
        context.insert_data(Wires {
            channel: RefCell::new(channel),
            answer: RefCell::default(),
            is_cut: Cell::new(false),
        });

        let dispatch = install_prelude(&mut context).map_err(broken)?;
        Ok(Self { context, dispatch })
    }

    pub(crate) fn run(mut self, script: &str) -> Result<(), Broken> {
        let factory = self.load(script);

        loop {
            let message = self.wires()?.channel.borrow_mut().read()?;
            let Some(message) = message else {
                return Ok(());
            };
            let answer = match &factory {
                Ok(factory) => self.answer(factory, &message)?,
                Err(error) => refusal("Error", error),
            };
            self.wires()?.channel.borrow_mut().write(&answer)?;
        }
    }

    /// Runs the script and returns what it exports.
    fn load(&mut self, script: &str) -> Result<JsValue, String> {
        let context = &mut self.context;
        let module = Module::parse(Source::from_bytes(script), None, context)
            .map_err(|error| error.to_string())?;
        let evaluated = module.load_link_evaluate(context);
        context.run_jobs().map_err(|error| error.to_string())?;

        match evaluated.state() {
            PromiseState::Fulfilled(_) => module
                .namespace(context)
                .get(js_string!(FACTORY), context)
                .map_err(|error| error.to_string()),
            PromiseState::Rejected(error) => Err(error.display().to_string()),
            PromiseState::Pending => Err("the server entry never finishes loading".to_owned()),
        }
    }

    fn answer(&mut self, factory: &JsValue, message: &str) -> Result<String, Broken> {
        let context = &mut self.context;
        let answer = NativeFunction::from_fn_ptr(answer).to_js_function(context.realm());
        let arguments = [
            factory.clone(),
            JsString::from(message).into(),
            answer.into(),
        ];

        let done = self
            .dispatch
            .call(&JsValue::undefined(), &arguments, context)
            .and_then(|_| context.run_jobs());
        // A game that catches everything cannot go on without a server either.
        if self.wires()?.is_cut.get() {
            return Err(Broken::Engine("the server is gone".to_owned()));
        }

        let answer = self.wires()?.answer.take();
        Ok(match (answer, done) {
            (Some(answer), _) if answer.len() <= MAX_FRAME => answer,
            (Some(_), _) => refusal("RangeError", "the answer is too long"),
            (None, Err(error)) => refusal("Error", &error.to_string()),
            (None, Ok(())) => refusal("Error", "the answer never comes"),
        })
    }

    fn wires(&self) -> Result<&Wires, Broken> {
        self.context
            .get_data()
            .ok_or_else(|| Broken::Engine("the channel is gone".to_owned()))
    }
}

fn install_prelude(context: &mut Context) -> JsResult<JsFunction> {
    let realm = context.realm().clone();
    let natives = [ask as fn(&_, &_, &mut _) -> _, random, print].map(|native| {
        NativeFunction::from_fn_ptr(native)
            .to_js_function(&realm)
            .into()
    });

    let dispatch = context
        .eval(Source::from_bytes(PRELUDE))?
        .as_function()
        .ok_or_else(|| JsNativeError::typ().with_message("the prelude is no function"))?
        .call(&JsValue::undefined(), &natives, context)?;
    dispatch
        .as_object()
        .and_then(JsFunction::from_object)
        .ok_or_else(|| {
            JsNativeError::typ()
                .with_message("the prelude returns no function")
                .into()
        })
}

/// Sends a message to the server and waits for its answer.
fn ask(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let question = text(arguments, context)?;
    if question.len() > MAX_FRAME {
        return Err(JsNativeError::range()
            .with_message("the message is too long")
            .into());
    }

    let wires = wires(context)?;
    let mut channel = wires.channel.borrow_mut();
    if let Ok(Some(answer)) = channel.write(&question).and_then(|()| channel.read()) {
        return Ok(JsString::from(answer.as_str()).into());
    }
    wires.is_cut.set(true);
    Err(JsNativeError::error()
        .with_message("the server is gone")
        .into())
}

fn random(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    getrandom::u32().map(JsValue::from).map_err(|error| {
        JsNativeError::error()
            .with_message(error.to_string())
            .into()
    })
}

fn print(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    eprintln!("{}", text(arguments, context)?);
    Ok(JsValue::undefined())
}

fn answer(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let answer = text(arguments, context)?;
    wires(context)?.answer.replace(Some(answer));
    Ok(JsValue::undefined())
}

fn wires(context: &Context) -> JsResult<&Wires> {
    context.get_data().ok_or_else(|| {
        JsNativeError::error()
            .with_message("the channel is gone")
            .into()
    })
}

fn text(arguments: &[JsValue], context: &mut Context) -> JsResult<String> {
    let value = arguments.first().cloned().unwrap_or_default();
    Ok(value.to_string(context)?.to_std_string_lossy())
}

/// An answer that says what went wrong, without the engine.
fn refusal(name: &str, message: &str) -> String {
    format!(
        r#"{{"type":"throw","name":{name:?},"message":"{}"}}"#,
        escape(message)
    )
}

fn escape(text: &str) -> String {
    text.chars()
        .flat_map(|character| match character {
            '"' | '\\' => vec!['\\', character],
            character if character.is_control() => vec![' '],
            character => vec![character],
        })
        .collect()
}

#[expect(clippy::needless_pass_by_value, reason = "for map_err")]
fn broken(error: boa_engine::JsError) -> Broken {
    Broken::Engine(error.to_string())
}
