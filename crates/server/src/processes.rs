//! The programs that run next to the server and end with it. See `veyvox-link` for
//! how they talk.

use std::{path::PathBuf, process::Stdio, time::Duration};

use serde::{Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncWriteExt as _, BufReader, BufWriter},
    process::{Child, ChildStdin, Command},
    sync::mpsc,
    time::{Instant, sleep},
};

/// Orders that wait to be written to a program.
const ORDERS: usize = 1024;
/// How long to wait before a program that ended is started again. Doubles each time.
const FIRST_WAIT: Duration = Duration::from_millis(500);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// A program that ran this long is not one that cannot start.
const RAN_WELL: Duration = Duration::from_mins(1);

/// A program and what it may know. It gets nothing else of the environment, above all
/// no secrets.
#[derive(Debug, Clone)]
pub struct Program {
    pub(crate) name: &'static str,
    path: PathBuf,
    variables: Vec<(String, String)>,
}

impl Program {
    /// Finds it: where the setting `location` says, or beside this program. Of the
    /// settings it learns only those in `variables`.
    pub(crate) fn find(
        name: &'static str,
        location: &str,
        variables: &[&str],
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

        Some(Self {
            name,
            path,
            variables: variables
                .iter()
                .filter_map(|name| Some(((*name).to_owned(), setting(name)?)))
                .collect(),
        })
    }
}

/// What a program says and what happens to it.
pub(crate) enum News<Order, Event> {
    /// It runs. Orders go here until it ends.
    Started(mpsc::Sender<Order>),
    Said(Event),
    Ended,
}

/// Keeps a program running, for as long as the server runs.
pub(crate) async fn keep_running<Order, Event>(
    program: Program,
    mut hear: impl FnMut(News<Order, Event>),
) where
    Order: Serialize + Send + Sync + 'static,
    Event: DeserializeOwned,
{
    let mut wait = FIRST_WAIT;
    loop {
        let started = Instant::now();
        match start(&program) {
            Ok(child) => run(program.name, child, &mut hear).await,
            Err(error) => {
                tracing::error!(program = program.name, path = %program.path.display(), %error, "cannot start");
            }
        }

        wait = if started.elapsed() >= RAN_WELL {
            FIRST_WAIT
        } else {
            (wait * 2).min(LONGEST_WAIT)
        };
        sleep(wait).await;
    }
}

fn start(program: &Program) -> std::io::Result<Child> {
    /// What programs need to work at all.
    const NEEDED: [&str; 4] = ["PATH", "SystemRoot", "TZ", "RUST_LOG"];

    let needed = NEEDED
        .into_iter()
        .filter_map(|name| Some((name, std::env::var_os(name)?)));
    Command::new(&program.path)
        .env_clear()
        .envs(needed)
        .envs(program.variables.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
}

async fn run<Order, Event>(
    name: &'static str,
    mut child: Child,
    hear: &mut impl FnMut(News<Order, Event>),
) where
    Order: Serialize + Send + Sync + 'static,
    Event: DeserializeOwned,
{
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return;
    };
    let (orders, waiting) = mpsc::channel(ORDERS);
    let writer = tokio::spawn(write_orders(input, waiting));
    hear(News::Started(orders));

    let mut events = BufReader::new(output);
    loop {
        match veyvox_link::read(&mut events).await {
            Ok(Some(event)) => hear(News::Said(event)),
            Ok(None) => break,
            Err(error) => {
                tracing::error!(program = name, %error, "it says something that makes no sense");
                break;
            }
        }
    }

    hear(News::Ended);
    writer.abort();
    drop(child.start_kill());
    let status = child.wait().await;
    tracing::error!(program = name, ?status, "it ended and is started again");
}

async fn write_orders<Order: Serialize + Send + Sync>(
    input: ChildStdin,
    mut orders: mpsc::Receiver<Order>,
) -> std::io::Result<()> {
    let mut sink = BufWriter::new(input);
    while let Some(order) = orders.recv().await {
        veyvox_link::write(&mut sink, &order).await?;
        while let Ok(order) = orders.try_recv() {
            veyvox_link::write(&mut sink, &order).await?;
        }
        sink.flush().await?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn program(path: &str) -> Program {
        Program {
            name: "a program",
            path: path.into(),
            variables: Vec::new(),
        }
    }

    /// `cat` says whatever it is told.
    #[tokio::test]
    async fn a_program_is_told_things_and_answers() {
        let (sender, mut heard) = mpsc::unbounded_channel();
        tokio::spawn(keep_running::<String, String>(
            program("/bin/cat"),
            move |news| drop(sender.send(news)),
        ));

        let Some(News::Started(orders)) = heard.recv().await else {
            panic!("it did not start")
        };
        orders.send("hello".to_owned()).await.unwrap();

        assert!(matches!(heard.recv().await, Some(News::Said(said)) if said == "hello"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_that_ends_is_started_again() {
        let (sender, mut heard) = mpsc::unbounded_channel();
        tokio::spawn(keep_running::<String, String>(
            program("/bin/true"),
            move |news| drop(sender.send(news)),
        ));

        for _ in 0..2 {
            assert!(matches!(heard.recv().await, Some(News::Started(_))));
            assert!(matches!(heard.recv().await, Some(News::Ended)));
        }
    }
}
