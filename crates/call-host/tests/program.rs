//! The program as the app starts it.

#![expect(clippy::unwrap_used, reason = "a test that cannot go on has failed")]

use std::{process::Stdio, time::Duration};

use tokio::{
    io::BufReader,
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};
use veyvox_call::engine::{Clip, EngineNews, EngineOrder, Playing, Question};

const LONG: Duration = Duration::from_secs(60);

fn start() -> (Child, ChildStdin, BufReader<ChildStdout>) {
    let mut program = Command::new(env!("CARGO_BIN_EXE_veyvox-call"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let orders = program.stdin.take().unwrap();
    let news = BufReader::new(program.stdout.take().unwrap());
    (program, orders, news)
}

#[tokio::test]
async fn it_answers_and_ends_with_the_app() {
    let (mut program, mut orders, mut news) = start();

    let question = EngineOrder::Question(Question::Devices);
    veyvox_link::write(&mut orders, &question).await.unwrap();
    let answer = timeout(LONG, veyvox_link::read::<EngineNews>(&mut news)).await;
    assert!(matches!(
        answer.unwrap().unwrap(),
        Some(EngineNews::Devices(_))
    ));

    drop(orders);
    let status = timeout(LONG, program.wait()).await.unwrap().unwrap();
    assert!(status.success());
}

#[tokio::test]
async fn a_sound_that_is_missing_is_said_not_to_be_heard() {
    let (_program, mut orders, mut news) = start();
    let order = EngineOrder::Play(Playing {
        id: 4,
        clip: Clip::File("missing.wav".to_owned()),
        volume: 100,
        repeats: false,
        device: None,
    });
    veyvox_link::write(&mut orders, &order).await.unwrap();

    let answer = timeout(LONG, veyvox_link::read::<EngineNews>(&mut news)).await;
    let was_heard = false;
    assert_eq!(
        answer.unwrap().unwrap(),
        Some(EngineNews::Played { id: 4, was_heard })
    );
}
