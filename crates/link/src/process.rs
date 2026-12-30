//! Programs that run next to the one that starts them, and end with it.

use std::{path::PathBuf, process::Stdio, time::Duration};

use serde::{Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncWriteExt as _, BufReader, BufWriter},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::mpsc,
    time::{Instant, sleep, timeout},
};

/// Orders that wait to be written to a program. Everybody in the calls of a program can be
/// told to it at once, so this is far more people than one carries. It takes no memory
/// before it is needed.
pub const ORDERS: usize = 16 * 1024;
/// A program that takes nothing for this long is stuck.
const STUCK: Duration = Duration::from_secs(5);
/// How long to wait before a program that ended is started again. Doubles each time.
const FIRST_WAIT: Duration = Duration::from_millis(500);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// How much shorter or longer a wait can be, so that programs that ended together do
/// not all start at the same moment.
const WAIT_SPREAD: f64 = 0.1;
/// A program that ran this long is not one that cannot start.
const RAN_WELL: Duration = Duration::from_mins(1);

/// A program and what it may know. It gets nothing else of the environment, above all
/// no secrets.
#[derive(Debug, Clone)]
pub struct Program {
    name: String,
    path: PathBuf,
    arguments: Vec<String>,
    variables: Vec<(String, String)>,
}

impl Program {
    /// The program at `path`. Logs call it `name`.
    pub fn new(name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
            arguments: Vec::new(),
            variables: Vec::new(),
        }
    }

    /// Finds the program `name`: where the setting `location` says, or beside this one.
    pub fn find(
        name: &str,
        location: &str,
        setting: impl Fn(&str) -> Option<String>,
    ) -> Option<Self> {
        let beside = || {
            let path = std::env::current_exe()
                .ok()?
                .with_file_name(name)
                .with_extension(std::env::consts::EXE_EXTENSION);
            path.exists().then_some(path)
        };
        let path = setting(location).map(PathBuf::from).or_else(beside)?;
        Some(Self::new(name, path))
    }

    /// Adds something to its command line.
    #[must_use]
    pub fn with_argument(mut self, argument: impl Into<String>) -> Self {
        self.arguments.push(argument.into());
        self
    }

    /// Lets it know a setting.
    #[must_use]
    pub fn with_variable(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.variables.push((name.into(), value.into()));
        self
    }

    /// Lets it know those of these settings that are set.
    #[must_use]
    pub fn with_settings(self, names: &[&str], setting: impl Fn(&str) -> Option<String>) -> Self {
        names
            .iter()
            .filter_map(|name| Some((*name, setting(name)?)))
            .fold(self, |program, (name, value)| {
                program.with_variable(name, value)
            })
    }
}

/// What a program says and what happens to it. What comes after [`Self::Ended`] is from
/// the next time it runs, never from the one before.
#[derive(Debug)]
pub enum News<Order, Event> {
    /// It runs. Orders go here until it ends. Whoever drops this gives the program up:
    /// it is stopped and started again. The same happens if it takes no orders any more.
    Started(mpsc::Sender<Order>),
    /// It said something.
    Said(Event),
    /// It ended, once for each time it started.
    Ended,
}

/// Keeps a program running until this is dropped, which also stops the program.
///
/// What happens goes to `news`, as `label` makes it, for whoever listens to several
/// programs. It waits while there is no room, so no news is ever lost.
pub async fn keep_running<Order, Event, Labelled>(
    program: Program,
    news: mpsc::Sender<Labelled>,
    label: impl Fn(News<Order, Event>) -> Labelled + Send + Sync,
) where
    Order: Serialize + Send + Sync,
    Event: DeserializeOwned + Send,
    Labelled: Send,
{
    let tell = Teller { news, label };
    let mut wait = FIRST_WAIT;
    loop {
        let started = Instant::now();
        match start(&program) {
            Ok(child) => run(&program.name, child, &tell).await,
            Err(error) => {
                tracing::error!(program = program.name, path = %program.path.display(), %error, "cannot start");
            }
        }

        wait = if started.elapsed() >= RAN_WELL {
            FIRST_WAIT
        } else {
            (wait * 2).min(LONGEST_WAIT)
        };
        sleep(wait.mul_f64(rand::random_range(1.0 - WAIT_SPREAD..=1.0 + WAIT_SPREAD))).await;
    }
}

/// Runs a program once, until it ends, and gives what it says to `hear`. Whether it did what it
/// was started for. Dropping this stops it.
///
/// # Errors
///
/// If it cannot be started, or says something that makes no sense.
pub async fn run_once<Event: DeserializeOwned>(
    program: &Program,
    mut hear: impl FnMut(Event),
) -> std::io::Result<bool> {
    let mut child = start(program)?;
    if let Some(output) = child.stdout.take() {
        let mut events = BufReader::new(output);
        while let Some(event) = crate::read(&mut events).await? {
            hear(event);
        }
    }
    Ok(child.wait().await?.success())
}

struct Teller<Labelled, Label> {
    news: mpsc::Sender<Labelled>,
    label: Label,
}

impl<Labelled, Label> Teller<Labelled, Label> {
    async fn tell<Order, Event>(&self, news: News<Order, Event>)
    where
        Label: Fn(News<Order, Event>) -> Labelled,
    {
        // Nobody listens any more: this is about to be dropped.
        drop(self.news.send((self.label)(news)).await);
    }
}

fn start(program: &Program) -> std::io::Result<Child> {
    /// What programs need to work at all.
    const NEEDED: [&str; 4] = ["PATH", "SystemRoot", "TZ", "RUST_LOG"];

    let needed = NEEDED
        .into_iter()
        .filter_map(|name| Some((name, std::env::var_os(name)?)));
    Command::new(&program.path)
        .args(&program.arguments)
        .env_clear()
        .envs(needed)
        .envs(program.variables.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
}

async fn run<Order, Event, Labelled>(
    name: &str,
    mut child: Child,
    teller: &Teller<Labelled, impl Fn(News<Order, Event>) -> Labelled>,
) where
    Order: Serialize + Send + Sync,
    Event: DeserializeOwned,
{
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return;
    };
    let (orders, waiting) = mpsc::channel(ORDERS);
    teller.tell(News::Started(orders)).await;

    // Nothing of this outlives the program: there is no task to be left behind.
    tokio::select! {
        () = tell_events(name, output, teller) => {}
        written = write_orders(input, waiting) => match written {
            Ok(()) => tracing::error!(program = name, "it is given up"),
            Err(error) => tracing::error!(program = name, %error, "it takes no orders"),
        },
    }

    teller.tell(News::Ended).await;
    drop(child.start_kill());
    let status = child.wait().await;
    tracing::error!(program = name, ?status, "it ended and is started again");
}

/// Hands on what it says until it says nothing more.
async fn tell_events<Order, Event: DeserializeOwned, Labelled>(
    name: &str,
    output: ChildStdout,
    teller: &Teller<Labelled, impl Fn(News<Order, Event>) -> Labelled>,
) {
    let mut events = BufReader::new(output);
    loop {
        match crate::read(&mut events).await {
            Ok(Some(event)) => teller.tell(News::Said(event)).await,
            Ok(None) => return,
            Err(error) => {
                tracing::error!(program = name, %error, "it says something that makes no sense");
                return;
            }
        }
    }
}

/// Writes orders until nobody can give any more, or the program does not take them. What it
/// does not read fills the pipe, and writing would wait forever.
async fn write_orders<Order: Serialize + Send + Sync>(
    input: ChildStdin,
    mut orders: mpsc::Receiver<Order>,
) -> std::io::Result<()> {
    let mut sink = BufWriter::new(input);
    while let Some(order) = orders.recv().await {
        timeout(STUCK, crate::write(&mut sink, &order)).await??;
        while let Ok(order) = orders.try_recv() {
            timeout(STUCK, crate::write(&mut sink, &order)).await??;
        }
        timeout(STUCK, sink.flush()).await??;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use tokio::task::JoinHandle;

    use super::*;

    type Heard = mpsc::Receiver<(Instant, News<String, String>)>;

    /// Keeps a program running and says what is heard of it, and when.
    fn keep(program: Program) -> (JoinHandle<()>, Heard) {
        let (sender, heard) = mpsc::channel(16);
        let keeper = tokio::spawn(keep_running(program, sender, |news| (Instant::now(), news)));
        (keeper, heard)
    }

    fn shell(script: &str) -> Program {
        Program::new("a script", "/bin/sh")
            .with_argument("-c")
            .with_argument(script)
    }

    /// `cat` says whatever it is told.
    #[tokio::test]
    async fn a_program_is_told_things_and_answers() {
        let (_keeper, mut heard) = keep(Program::new("cat", "/bin/cat"));

        let Some((_, News::Started(orders))) = heard.recv().await else {
            panic!("it did not start")
        };
        orders.send("hello".to_owned()).await.unwrap();

        assert!(matches!(heard.recv().await, Some((_, News::Said(said))) if said == "hello"));
    }

    #[tokio::test]
    async fn a_program_learns_its_settings_and_nothing_else() {
        // Four bytes of length and a string of JSON, as `write` makes them.
        let script = r#"printf '\005\000\000\000"%s%s"' "$KNOWN" "${HOME:-no}"; cat >/dev/null"#;
        let program = shell(script).with_settings(&["KNOWN", "UNSET"], |name| {
            (name == "KNOWN").then(|| "a".to_owned())
        });

        let (_keeper, mut heard) = keep(program);
        let started = heard.recv().await;
        let said = heard.recv().await;

        assert!(matches!(started, Some((_, News::Started(_)))));
        assert!(matches!(said, Some((_, News::Said(said))) if said == "ano"));
    }

    #[tokio::test]
    async fn a_program_that_runs_once_says_whether_it_did_it() {
        for (code, is_done) in [(0, true), (1, false)] {
            let mut heard = Vec::new();
            let script = format!(r"printf '\001\000\000\0007\001\000\000\0008'; exit {code}");
            let done = run_once(&shell(&script), |said: u8| heard.push(said)).await;
            assert_eq!(done.unwrap(), is_done);
            assert_eq!(heard, [7, 8]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_that_keeps_ending_is_started_ever_more_slowly() {
        let (_keeper, mut heard) = keep(Program::new("true", "/bin/true"));

        let mut started = Vec::new();
        for _ in 0..8 {
            let (at, news) = heard.recv().await.unwrap();
            assert!(matches!(news, News::Started(_)));
            started.push(at);
            assert!(matches!(heard.recv().await, Some((_, News::Ended))));
        }

        let waits: Vec<_> = started
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).as_secs_f64())
            .collect();
        for (wait, expected) in waits.iter().zip([1.0, 2.0, 4.0, 8.0, 16.0, 30.0, 30.0]) {
            assert!(
                (wait / expected - 1.0).abs() <= WAIT_SPREAD + 0.01,
                "{waits:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_program_nobody_gives_orders_to_any_more_is_stopped_and_started_again() {
        let (_keeper, mut heard) = keep(shell("exec sleep 1000"));

        let Some((_, News::Started(orders))) = heard.recv().await else {
            panic!("it did not start")
        };
        drop(orders);

        assert!(matches!(heard.recv().await, Some((_, News::Ended))));
        assert!(matches!(heard.recv().await, Some((_, News::Started(_)))));
    }

    #[tokio::test]
    async fn a_program_that_takes_no_orders_is_stopped_and_started_again() {
        let (_keeper, mut heard) = keep(shell("exec sleep 1000"));

        let Some((_, News::Started(orders))) = heard.recv().await else {
            panic!("it did not start")
        };
        // More than fits into a pipe.
        for _ in 0..100 {
            orders.send("x".repeat(10_000)).await.unwrap();
        }

        let ended = timeout(STUCK * 2, heard.recv()).await;
        assert!(matches!(ended, Ok(Some((_, News::Ended)))), "{ended:?}");
        assert!(matches!(heard.recv().await, Some((_, News::Started(_)))));
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_is_started_any_more_once_nobody_keeps_it_running() {
        let (keeper, mut heard) = keep(Program::new("true", "/bin/true"));
        while !matches!(heard.recv().await, Some((_, News::Ended))) {}

        keeper.abort();

        // It would have been started long ago.
        assert!(
            tokio::time::timeout(LONGEST_WAIT * 2, async {
                while heard.recv().await.is_some() {}
            })
            .await
            .is_ok()
        );
    }
}
