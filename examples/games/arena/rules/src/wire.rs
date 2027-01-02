//! What the page and the server say to each other, in as few bytes as is simple.

use crate::{
    body::{Body, Buttons, Look},
    world::{Player, SEATS},
};

/// Inputs in one message. Each repeats the ones before, so losing it costs nothing.
pub const REPEATED: usize = 12;
const INPUT: usize = 7;
const PLAYER: usize = 2 + Body::LENGTH + 4 + 2;

/// What a player does in one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Input {
    /// What they hold down.
    pub buttons: Buttons,
    /// Where they look.
    pub look: Look,
    /// How long ago was what they see of the others, in parts of a step ([`Input::PARTS`]).
    pub behind: u16,
}

impl Input {
    /// So many make a step.
    pub const PARTS: f32 = 16.0;
}

/// Inputs for the steps up to `last`, the oldest first.
#[must_use]
pub fn write_inputs(last: u32, inputs: &[Input]) -> Vec<u8> {
    let mut message = last.to_le_bytes().to_vec();
    for input in inputs {
        message.push(input.buttons.0);
        message.extend(input.look.yaw.to_le_bytes());
        message.extend(input.look.pitch.to_le_bytes());
        message.extend(input.behind.to_le_bytes());
    }
    message
}

/// Reads what [`write_inputs`] wrote, as inputs with their steps. Whatever else somebody sends
/// has none.
pub fn read_inputs(message: &[u8]) -> impl Iterator<Item = (u32, Input)> {
    let (last, inputs) = message.split_first_chunk().unwrap_or((&[0; 4], &[]));
    let (inputs, rest) = inputs.as_chunks::<INPUT>();
    let count = inputs.len();
    let inputs = if rest.is_empty() && count <= REPEATED {
        inputs
    } else {
        &[]
    };
    let last = u32::from_le_bytes(*last);
    inputs
        .iter()
        .zip((0..count).rev())
        .filter_map(move |(input, before)| {
            let step = last.checked_sub(u32::try_from(before).ok()?)?;
            let [buttons, yaw @ .., _, _, _, _] = *input;
            let [_, _, _, pitch_0, pitch_1, behind_0, behind_1] = *input;
            let input = Input {
                buttons: Buttons(buttons),
                look: Look {
                    yaw: u16::from_le_bytes(yaw),
                    pitch: i16::from_le_bytes([pitch_0, pitch_1]),
                },
                behind: u16::from_le_bytes([behind_0, behind_1]),
            };
            Some((step, input))
        })
}

/// How everybody is after a step.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Picture {
    /// Which one.
    pub step: u32,
    /// For how many steps the input of whoever gets this was not there in time. It starts
    /// over at 256.
    pub missed: u8,
    /// Everybody, by seat.
    pub players: [Option<Player>; SEATS],
}

impl Picture {
    /// As a message.
    #[must_use]
    pub fn write(&self) -> Vec<u8> {
        let mut message = self.step.to_le_bytes().to_vec();
        message.push(self.missed);
        for (seat, player) in (0_u8..).zip(&self.players) {
            let Some(player) = player else {
                continue;
            };
            message.extend([seat, player.health]);
            player.body.write(&mut message);
            message.extend(player.look.yaw.to_le_bytes());
            message.extend(player.look.pitch.to_le_bytes());
            message.extend([player.shots, player.score]);
        }
        message
    }

    /// Reads what [`Picture::write`] wrote.
    #[must_use]
    pub fn read(message: &[u8]) -> Option<Self> {
        let (step, rest) = message.split_first_chunk()?;
        let (missed, rest) = rest.split_first()?;
        let mut picture = Self {
            step: u32::from_le_bytes(*step),
            missed: *missed,
            ..Self::default()
        };
        let (players, rest) = rest.as_chunks::<PLAYER>();
        if !rest.is_empty() {
            return None;
        }
        for player in players {
            let (seat, player) = read_player(player)?;
            *picture.players.get_mut(usize::from(seat))? = Some(player);
        }
        Some(picture)
    }
}

fn read_player(from: &[u8; PLAYER]) -> Option<(u8, Player)> {
    let (&[seat, health], rest) = from.split_first_chunk()?;
    let (body, rest) = rest.split_first_chunk()?;
    let &[yaw_0, yaw_1, pitch_0, pitch_1, shots, score] = rest else {
        return None;
    };
    let player = Player {
        body: Body::read(body),
        look: Look {
            yaw: u16::from_le_bytes([yaw_0, yaw_1]),
            pitch: i16::from_le_bytes([pitch_0, pitch_1]),
        },
        health,
        shots,
        score,
    };
    Some((seat, player))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Point;

    #[test]
    fn inputs_arrive_with_their_steps() {
        let input = |yaw| Input {
            buttons: Buttons(Buttons::FIRE),
            look: Look { yaw, pitch: -300 },
            behind: 77,
        };

        let message = write_inputs(9, &[input(1), input(2)]);

        let read: Vec<_> = read_inputs(&message).collect();
        assert_eq!(read, [(8, input(1)), (9, input(2))]);
    }

    #[test]
    fn what_is_no_input_is_none() {
        let too_many = write_inputs(99, &[Input::default(); REPEATED + 1]);
        for message in [&[][..], &[1, 2, 3], &[0; 12], &too_many] {
            assert_eq!(read_inputs(message).count(), 0, "{message:?}");
        }
        // There is no step before the first one.
        assert_eq!(
            read_inputs(&write_inputs(0, &[Input::default(); 2])).count(),
            1
        );
    }

    #[test]
    fn a_picture_arrives_as_it_was() {
        let mut picture = Picture {
            step: 700,
            missed: 3,
            ..Picture::default()
        };
        picture.players[5] = Some(Player {
            body: Body::at(Point([1.0, 0.0, -7.0])),
            look: Look { yaw: 9, pitch: -9 },
            health: 30,
            shots: 200,
            score: 4,
        });

        assert_eq!(Picture::read(&picture.write()), Some(picture.clone()));
        assert_eq!(Picture::read(&picture.write()[1..]), None);
    }

    #[test]
    fn a_full_arena_fits_into_a_fast_message() {
        let everybody = Picture {
            players: [Some(Player::default()); SEATS],
            ..Picture::default()
        };

        assert!(everybody.write().len() <= 1100);
    }
}
