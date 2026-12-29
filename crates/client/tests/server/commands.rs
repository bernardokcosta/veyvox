//! A bot with a command, whoever gives it, and an answer only for them.

use serde_json::json;
use veyvox_client::{
    Token,
    api::{Api, Failure, Kind},
    commands::{Around, Order},
    link::http_client,
    session::Session,
    world::World,
};
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::{ErrorCode, commands::Offered, spaces::CreateSpace};

use super::{Host, enter, follow, follow_from};

/// A space of Alice with a bot in it that has the command `/roll`.
struct Table {
    host: Host,
    alice: Api,
    token: Token,
    bot: Token,
    world: World,
    channel: ConversationId,
}

impl Table {
    async fn set() -> Self {
        let host = Host::start().await;
        let token = host.sign_up("alice").await;
        let alice = host.api.signed_in(token.clone());
        let space = CreateSpace {
            name: "Team".to_owned(),
            ..CreateSpace::default()
        };
        let space = alice.create_space(&space).await.unwrap();
        let made = alice.create_bot("dice").await.unwrap();
        alice.add_bot(made.bot.id, space.id, None).await.unwrap();

        let bot = Token::new(made.token);
        let commands = json!({ "commands": [{
            "name": "roll",
            "description": "Rolls dice",
            "options": [{ "name": "sides", "description": "How many", "type": "integer",
                "required": true, "minValue": 2 }],
        }] });
        let registered = http_client()
            .unwrap()
            .put(host.api.origin().at("/api/bots/@me/commands"))
            .bearer_auth(bot.reveal())
            .json(&commands)
            .send();
        assert_eq!(registered.await.unwrap().status(), 200);

        let world = enter(&mut host.connect(&token)).await;
        let sections = world.spaces().next().unwrap().sections();
        let mut channels = sections.iter().flat_map(|section| &section.channels);
        let channel = channels.next().unwrap().id;
        Self {
            host,
            alice,
            token,
            bot,
            world,
            channel,
        }
    }

    async fn commands(&self) -> Vec<Offered> {
        let place = (Kind::Channel, self.channel);
        self.alice.commands_in(place).await.unwrap()
    }

    fn order(&self, draft: &str, command: &Offered) -> Order {
        let place = (Kind::Channel, self.channel);
        let around = Around::of(&self.world, self.channel, None);
        Order::read(draft, &command.command, place, &around).unwrap()
    }
}

#[tokio::test]
async fn a_bot_answers_a_command_so_that_only_whoever_gave_it_sees_it() {
    let table = Table::set().await;
    let mut bot = table.host.connect(&table.bot);
    enter(&mut bot).await;
    let http = http_client().unwrap();
    let mut session = Session::start(http.clone(), &table.host.api, table.token.clone());
    let world = follow(&mut session, |_| true).await;

    let commands = table.commands().await;
    assert_eq!(commands[0].command.name, "roll");
    assert_eq!(commands[0].bot.username, "dice");
    let order = table.order("/roll sides: 6", &commands[0]);
    let given = table.alice.give_command(&order).await.unwrap();

    let answered = http
        .post(
            table
                .host
                .api
                .origin()
                .at(&format!("/api/interactions/{}/respond", given.id)),
        )
        .bearer_auth(table.bot.reveal())
        .json(&json!({ "content": "You rolled a 4", "ephemeral": true }))
        .send();
    assert_eq!(answered.await.unwrap().status(), 201);

    let is_told = |world: &World| world.whispers(table.channel).next().is_some();
    let world = follow_from(Some(world), &mut session, is_told).await;
    let whisper = world.whispers(table.channel).next().unwrap();
    assert_eq!(whisper.content, "You rolled a 4");
    assert_eq!(whisper.command, "roll");
}

#[tokio::test]
async fn the_server_says_which_value_of_a_command_is_wrong() {
    let table = Table::set().await;
    let mut bot = table.host.connect(&table.bot);
    enter(&mut bot).await;

    let commands = table.commands().await;
    let order = table.order("/roll sides: 1", &commands[0]);
    let refused = table.alice.give_command(&order).await.unwrap_err();
    assert_eq!(refused.code(), Some(ErrorCode::ValidationFailed));
    let Failure::Refused(refusal) = refused else {
        panic!("the server refused it");
    };
    assert_eq!(refusal.details["field"], "options.sides");
}

#[tokio::test]
async fn a_bot_that_is_away_gets_no_command() {
    let table = Table::set().await;
    let commands = table.commands().await;
    let order = table.order("/roll sides: 6", &commands[0]);
    let refused = table.alice.give_command(&order).await.unwrap_err();
    assert_eq!(refused.code(), Some(ErrorCode::BotUnavailable));
}
