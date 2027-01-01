//! What a call shows: a tile for everybody, one for every shared screen and one for every game
//! that is played, and where they are.

use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use veyvox_call::engine::View;
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

use super::{OwnView, Participant};

/// Between two tiles, and between them and the edge.
const GAP: f64 = 8.0;
const EDGE: f64 = 12.0;
const SHAPE: f64 = 16.0 / 9.0;

/// Which tile. Only good within one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct TileKey {
    pub(crate) user: UserId,
    pub(crate) is_screen: bool,
}

impl TileKey {
    /// The other tile that the same person can have.
    const fn counterpart(self) -> Self {
        Self {
            user: self.user,
            is_screen: !self.is_screen,
        }
    }
}

/// Somebody, or the screen they share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tile {
    pub(crate) person: Participant,
    pub(crate) is_screen: bool,
    /// Whether it also shows how the person does: they have no other tile.
    pub(crate) stands_for_person: bool,
}

impl Tile {
    pub(crate) const fn key(&self) -> TileKey {
        TileKey {
            user: self.person.id,
            is_screen: self.is_screen,
        }
    }

    /// What is to be seen in it.
    pub(crate) fn view(&self) -> View {
        View {
            user_id: (!self.person.is_own).then_some(self.person.id),
            source: if self.is_screen {
                Source::Screen
            } else {
                Source::Camera
            },
        }
    }
}

/// The tiles of a call. Who shares a screen without a camera has one tile for both.
pub(crate) fn tiles(people: &[Participant], own: OwnView) -> Vec<Tile> {
    let mut tiles = Vec::new();
    for person in people {
        let shows_person = !(person.is_own && own.hides_tile);
        let shows_screen = person.shares_screen && !(person.is_own && own.hides_screen);
        let screen_stands = shows_person && shows_screen && !person.has_camera;
        if shows_person && !screen_stands {
            tiles.push(Tile {
                person: *person,
                is_screen: false,
                stands_for_person: true,
            });
        }
        if shows_screen {
            tiles.push(Tile {
                person: *person,
                is_screen: true,
                stands_for_person: screen_stands,
            });
        }
    }
    tiles
}

/// The tile that `key` means: also the shared screen that stands for a person now.
pub(crate) fn find(tiles: &[Tile], key: TileKey) -> Option<&Tile> {
    let itself = tiles.iter().find(|tile| tile.key() == key);
    itself.or_else(|| {
        tiles.iter().find(|tile| {
            tile.is_screen && tile.stands_for_person && tile.key().counterpart() == key
        })
    })
}

/// A room of a game, by a number that stands for its ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RoomKey(u64);

impl RoomKey {
    pub(crate) fn of(game: &str, room: &str) -> Self {
        // The same number for the same room, unlike with a random beginning.
        Self(BuildHasherDefault::<DefaultHasher>::default().hash_one((game, room)))
    }
}

/// Something that has a place among the others in a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    Tile(Tile),
    /// A game that is played there.
    Game(RoomKey),
}

/// Which one. Only good within one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SlotKey {
    Tile(TileKey),
    Game(RoomKey),
}

impl Slot {
    pub(crate) const fn key(&self) -> SlotKey {
        match self {
            Self::Tile(tile) => SlotKey::Tile(tile.key()),
            Self::Game(key) => SlotKey::Game(*key),
        }
    }

    /// Somebody, or their screen.
    pub(crate) const fn tile(&self) -> Option<&Tile> {
        match self {
            Self::Tile(tile) => Some(tile),
            Self::Game(_) => None,
        }
    }

    /// The lowest one is large before somebody chose any. Others come before oneself, and the
    /// own share is last: it would show this screen inside of itself.
    const fn rank(&self) -> u8 {
        let Self::Tile(Tile {
            person, is_screen, ..
        }) = self
        else {
            return 2;
        };
        match (person.is_own, *is_screen, person.has_camera) {
            (false, true, _) => 0,
            (false, false, true) => 1,
            (false, false, false) => 2,
            (true, false, true) => 3,
            (true, false, false) => 4,
            (true, true, _) => 5,
        }
    }
}

impl SlotKey {
    const fn counterpart(self) -> Self {
        match self {
            Self::Tile(key) => Self::Tile(key.counterpart()),
            Self::Game(_) => self,
        }
    }

    const fn is_screen(self) -> bool {
        matches!(self, Self::Tile(key) if key.is_screen)
    }
}

/// Where somebody put the tiles of this call.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Arrangement {
    /// Empty until one was moved.
    order: Vec<SlotKey>,
    /// The large ones, `None` until some were chosen.
    staged: Option<Vec<SlotKey>>,
}

/// Where a tile can be put on the layouts with large ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Zone {
    Stage,
    Strip,
}

impl Arrangement {
    /// The tiles in the order of somebody. A screen that was just shared stays with whoever
    /// shares it, and everything else that is new comes last.
    pub(crate) fn sort(&self, tiles: &mut [Slot]) {
        let place = |key: SlotKey| self.order.iter().position(|it| *it == key);
        tiles.sort_by_key(|tile| {
            let key = tile.key();
            // Two for each place, so that something fits between them.
            place(key).map_or_else(
                || match (place(key.counterpart()), key.is_screen()) {
                    (Some(beside), true) => beside * 4 + 3,
                    (Some(beside), false) => beside * 4 + 1,
                    (None, _) => usize::MAX,
                },
                |own| own * 4 + 2,
            )
        });
    }

    /// The tiles that are large, of those in the order of somebody. Until they chose, or when
    /// everything they chose is gone, that is one: a shared screen, else a camera, else
    /// anybody.
    pub(crate) fn staged(&self, tiles: &[Slot]) -> Vec<SlotKey> {
        if let Some(chosen) = &self.staged {
            let is_there = |key| tiles.iter().any(|tile| tile.key() == key);
            let staged: Vec<_> = tiles
                .iter()
                .map(Slot::key)
                .filter(|key| {
                    let other = key.counterpart();
                    // It takes the place of the other one that is gone.
                    chosen.contains(key) || (chosen.contains(&other) && !is_there(other))
                })
                .collect();
            if !staged.is_empty() || chosen.is_empty() {
                return staged;
            }
        }
        let first = tiles.iter().min_by_key(|tile| tile.rank());
        first.map(Slot::key).into_iter().collect()
    }

    /// Two tiles take each other's place, and on the stage also their size.
    pub(crate) fn swap(&mut self, tiles: &[Slot], one: SlotKey, other: SlotKey, has_stage: bool) {
        let trade = |key: SlotKey| match key {
            key if key == one => other,
            key if key == other => one,
            key => key,
        };
        if has_stage {
            let staged = self.staged(tiles);
            let is_across = staged.contains(&one) != staged.contains(&other);
            self.staged = Some(if is_across {
                staged.into_iter().map(trade).collect()
            } else {
                staged
            });
        }
        self.order = tiles.iter().map(|tile| trade(tile.key())).collect();
    }

    /// Puts a tile behind the others there.
    pub(crate) fn put(&mut self, tiles: &[Slot], key: SlotKey, zone: Zone) {
        let mut staged = self.staged(tiles);
        staged.retain(|it| *it != key);
        if zone == Zone::Stage {
            staged.push(key);
        }
        self.staged = Some(staged);
        let others = tiles.iter().map(Slot::key).filter(|it| *it != key);
        self.order = others.chain([key]).collect();
    }
}

/// How tiles of one size fill a room.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Raster {
    pub(crate) columns: usize,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

/// The arrangement in which `count` tiles are largest.
#[expect(clippy::cast_precision_loss, reason = "nobody has so many tiles")]
pub(crate) fn raster(count: usize, width: f64, height: f64) -> Raster {
    let (width, height) = (width - 2.0 * EDGE, height - 2.0 * EDGE);
    if width <= 0.0 || height <= 0.0 {
        return Raster::default();
    }
    let candidates = (1..=count).map(|columns| {
        let rows = count.div_ceil(columns);
        let most_width = (width - GAP * (columns - 1) as f64) / columns as f64;
        let most_height = (height - GAP * (rows - 1) as f64) / rows as f64;
        let width = most_width.min(most_height * SHAPE);
        Raster {
            columns,
            width: width.floor(),
            height: (width / SHAPE).floor(),
        }
    });
    candidates.fold(Raster::default(), |best, it| {
        if it.width > best.width { it } else { best }
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const fn person(id: u64) -> Participant {
        Participant {
            id: UserId::new(id),
            is_own: id == 1,
            is_muted: false,
            is_deafened: false,
            has_camera: false,
            shares_screen: false,
        }
    }

    const fn sharing(id: u64) -> Participant {
        Participant {
            shares_screen: true,
            ..person(id)
        }
    }

    const fn filmed(id: u64) -> Participant {
        Participant {
            has_camera: true,
            ..person(id)
        }
    }

    const fn both(id: u64) -> Participant {
        Participant {
            has_camera: true,
            ..sharing(id)
        }
    }

    const fn key(id: u64) -> TileKey {
        TileKey {
            user: UserId::new(id),
            is_screen: false,
        }
    }

    const fn screen(id: u64) -> TileKey {
        TileKey {
            user: UserId::new(id),
            is_screen: true,
        }
    }

    fn keys(tiles: &[Tile]) -> Vec<TileKey> {
        tiles.iter().map(Tile::key).collect()
    }

    /// The tiles of these people, and what is played.
    fn slots(people: &[Participant], games: &[RoomKey]) -> Vec<Slot> {
        let people = tiles(people, ALL).into_iter().map(Slot::Tile);
        people
            .chain(games.iter().copied().map(Slot::Game))
            .collect()
    }

    fn slot_keys(slots: &[Slot]) -> Vec<SlotKey> {
        slots.iter().map(Slot::key).collect()
    }

    const fn slot(id: u64) -> SlotKey {
        SlotKey::Tile(key(id))
    }

    const fn screen_slot(id: u64) -> SlotKey {
        SlotKey::Tile(screen(id))
    }

    const ALL: OwnView = OwnView {
        hides_tile: false,
        hides_screen: false,
    };

    #[test]
    fn a_shared_screen_stands_for_who_shows_no_camera() {
        let both = both(3);

        let tiles = tiles(&[person(1), sharing(2), both], ALL);

        assert_eq!(keys(&tiles), [key(1), screen(2), key(3), screen(3)]);
        assert!(tiles[1].stands_for_person);
        assert!(!tiles[3].stands_for_person);
        assert_eq!(find(&tiles, key(2)).map(Tile::key), Some(screen(2)));
        assert_eq!(find(&tiles, key(4)), None);
    }

    #[test]
    fn the_own_tiles_are_hidden_one_by_one() {
        let without_tile = OwnView {
            hides_tile: true,
            ..ALL
        };
        let without_screen = OwnView {
            hides_screen: true,
            ..ALL
        };

        assert_eq!(keys(&tiles(&[sharing(1)], without_tile)), [screen(1)]);
        assert!(!tiles(&[sharing(1)], without_tile)[0].stands_for_person);
        assert_eq!(keys(&tiles(&[sharing(1)], without_screen)), [key(1)]);
        assert_eq!(keys(&tiles(&[sharing(2)], without_tile)), [screen(2)]);
    }

    #[test]
    fn tiles_keep_the_order_that_somebody_gave_them() {
        let before = slots(&[person(1), person(2), person(3)], &[]);
        let mut arrangement = Arrangement::default();
        arrangement.swap(&before, slot(1), slot(3), false);

        // The second begins to share with a camera, and a fourth comes.
        let both = both(2);
        let mut after = slots(&[person(1), both, person(3), person(4)], &[]);
        arrangement.sort(&mut after);

        assert_eq!(
            slot_keys(&after),
            [slot(3), slot(2), screen_slot(2), slot(1), slot(4)]
        );
    }

    #[rstest]
    #[case::a_share(&[person(1), person(2), filmed(3), sharing(4)], screen_slot(4))]
    #[case::a_camera(&[filmed(1), person(2), filmed(3)], slot(3))]
    #[case::somebody_else(&[filmed(1), person(2)], slot(2))]
    #[case::not_the_own_share(&[both(1), person(2)], slot(2))]
    #[case::alone(&[both(1)], slot(1))]
    fn one_is_large_before_somebody_chooses(
        #[case] people: &[Participant],
        #[case] expected: SlotKey,
    ) {
        let staged = Arrangement::default().staged(&slots(people, &[]));

        assert_eq!(staged, [expected]);
    }

    #[test]
    fn a_call_of_two_with_a_share_has_somebody_in_the_strip() {
        let tiles = slots(&[person(1), both(2)], &[]);

        let staged = Arrangement::default().staged(&tiles);

        let others = tiles.iter().filter(|it| !staged.contains(&it.key()));
        assert_eq!(others.count(), 2);
    }

    #[test]
    fn several_are_large_once_somebody_puts_them_there() {
        let tiles = slots(&[person(1), person(2), person(3)], &[]);
        let mut arrangement = Arrangement::default();

        arrangement.put(&tiles, slot(3), Zone::Stage);

        assert_eq!(arrangement.staged(&tiles), [slot(2), slot(3)]);
    }

    #[test]
    fn whoever_stops_sharing_stays_on_the_stage() {
        let before = slots(&[person(1), sharing(2)], &[]);
        let mut arrangement = Arrangement::default();
        arrangement.put(&before, slot(1), Zone::Strip);
        assert_eq!(arrangement.staged(&before), [screen_slot(2)]);

        let after = slots(&[person(1), person(2)], &[]);

        assert_eq!(arrangement.staged(&after), [slot(2)]);
    }

    #[test]
    fn a_stage_that_somebody_emptied_stays_empty() {
        let tiles = slots(&[person(1)], &[]);
        let mut arrangement = Arrangement::default();

        arrangement.put(&tiles, slot(1), Zone::Strip);

        assert_eq!(arrangement.staged(&tiles), []);
    }

    #[test]
    fn tiles_that_trade_places_trade_sizes_too() {
        let tiles = slots(&[person(1), person(2), person(3), person(4)], &[]);
        let mut arrangement = Arrangement::default();

        arrangement.swap(&tiles, slot(2), slot(4), true);

        let mut sorted = tiles.clone();
        arrangement.sort(&mut sorted);
        assert_eq!(slot_keys(&sorted), [slot(1), slot(4), slot(3), slot(2)]);
        assert_eq!(arrangement.staged(&sorted), [slot(4)]);
    }

    #[test]
    fn a_game_has_its_place_like_everybody() {
        let game = RoomKey::of("chess", "1");
        assert_ne!(game, RoomKey::of("chess", "2"));
        assert_eq!(game, RoomKey::of("chess", "1"));
        let before = slots(&[person(1), person(2)], &[game]);
        let mut arrangement = Arrangement::default();
        arrangement.put(&before, SlotKey::Game(game), Zone::Stage);
        assert_eq!(arrangement.staged(&before), [slot(2), SlotKey::Game(game)]);
        arrangement.swap(&before, slot(2), SlotKey::Game(game), true);

        let mut after = before.clone();
        arrangement.sort(&mut after);
        assert_eq!(slot_keys(&after), [slot(1), SlotKey::Game(game), slot(2)]);
        assert_eq!(arrangement.staged(&after), [SlotKey::Game(game), slot(2)]);
    }

    #[rstest]
    #[case::alone(1, 1624.0, 924.0, 1, 1600.0)]
    #[case::beside_each_other(2, 1624.0, 474.0, 2, 796.0)]
    #[case::below_each_other(2, 424.0, 924.0, 1, 400.0)]
    #[case::two_rows(4, 1624.0, 924.0, 2, 792.0)]
    #[case::no_room(3, 20.0, 900.0, 0, 0.0)]
    fn tiles_are_as_large_as_the_room_allows(
        #[case] count: usize,
        #[case] width: f64,
        #[case] height: f64,
        #[case] columns: usize,
        #[case] expected: f64,
    ) {
        let raster = raster(count, width, height);

        assert_eq!(raster.columns, columns);
        assert!((raster.width - expected).abs() < 2.0, "{raster:?}");
    }
}
