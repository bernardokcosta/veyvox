//! X11 with windows of its own, and the graphics card as others see it. Nothing of what is on
//! a screen is kept or printed.
//!
//! `xvfb-run --server-args='-noreset' cargo test -p veyvox-video --test linux -- --ignored --nocapture`

#![cfg(target_os = "linux")]
#![expect(clippy::unwrap_used, clippy::panic, reason = "tests")]

use std::{
    fs,
    process::Command,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

use parking_lot::{Mutex, MutexGuard};
use rstest::rstest;
use veyvox_video::{
    Encoded, EncoderOutput, EncoderSetup, Image, MemoryPicture, Part, Picker, Picture, Plan,
    Problem, Profile, Screen, ScreenSetup, Size, Source, SourceKind, Stamp, codecs, picks_source,
    sources,
};
use x11rb::{
    connection::Connection as _,
    protocol::xproto::{
        AtomEnum, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, PropMode, Window,
        WindowClass,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

const LONG: Duration = Duration::from_secs(5);

const RED: u32 = 0x00ff_0000;
const GREEN: u32 = 0x0000_ff00;
const BLUE: u32 = 0x0000_00ff;

/// There is one server, with one pointer.
static SERVER: Mutex<()> = Mutex::new(());

/// A window of one colour.
struct Painted {
    connection: RustConnection,
    root: Window,
    window: Window,
    _alone: Option<MutexGuard<'static, ()>>,
}

impl Painted {
    fn new(name: &str, colour: u32) -> Self {
        let alone = SERVER.lock();
        Self {
            _alone: Some(alone),
            ..Self::another(name, colour)
        }
    }

    /// One more, for who has one.
    fn another(name: &str, colour: u32) -> Self {
        let (connection, screen) = x11rb::connect(None).unwrap();
        let root = connection.setup().roots[screen].root;
        let window = connection.generate_id().unwrap();
        let about = CreateWindowAux::new().background_pixel(colour);
        let class = WindowClass::INPUT_OUTPUT;
        connection
            .create_window(0, window, root, 20, 10, 200, 100, 0, class, 0, &about)
            .unwrap();
        let (property, text) = (AtomEnum::WM_NAME, AtomEnum::STRING);
        connection
            .change_property8(PropMode::REPLACE, window, property, text, name.as_bytes())
            .unwrap();
        connection.map_window(window).unwrap();
        connection.sync().unwrap();
        Self {
            connection,
            root,
            window,
            _alone: None,
        }
    }

    fn paint(&self, colour: u32) {
        let about = x11rb::protocol::xproto::ChangeWindowAttributesAux::new();
        let about = about.background_pixel(colour);
        self.connection
            .change_window_attributes(self.window, &about)
            .unwrap();
        self.connection
            .clear_area(false, self.window, 0, 0, 0, 0)
            .unwrap();
        self.connection.sync().unwrap();
    }

    fn resize(&self, width: u32, height: u32) {
        let about = ConfigureWindowAux::new().width(width).height(height);
        self.connection
            .configure_window(self.window, &about)
            .unwrap();
        self.connection.sync().unwrap();
    }

    fn point_at(&self, x: i16, y: i16) {
        self.connection
            .warp_pointer(x11rb::NONE, self.root, 0, 0, 0, 0, x, y)
            .unwrap();
        self.connection.sync().unwrap();
    }

    /// As the app finds it.
    fn source(&self) -> Source {
        let id = format!("window:{}", self.window);
        let mut all = sources().unwrap();
        let place = all.iter().position(|one| one.id == id).unwrap();
        all.swap_remove(place)
    }

    fn close(&self) {
        self.connection.destroy_window(self.window).unwrap();
        self.connection.sync().unwrap();
    }
}

fn plan(most: Option<Size>) -> Plan {
    Plan { most, rate: 30 }
}

type Pictures = Receiver<Arc<dyn Picture>>;

fn capture(source: String, most: Option<Size>) -> (Screen, Pictures, Receiver<Problem>) {
    let (tell, pictures) = channel();
    let (end, ended) = channel();
    let setup = ScreenSetup {
        source: Some(source),
        plan: plan(most),
        is_sdr: false,
    };
    let screen = Screen::open(
        setup,
        move |picture, _| {
            let _ = tell.send(picture);
        },
        move |problem| {
            let _ = end.send(problem);
        },
    );
    (screen.unwrap(), pictures, ended)
}

/// Brightness and colour of a pixel, as they are sent.
fn pixel(picture: &dyn Picture, x: u32, y: u32) -> [u8; 3] {
    let copy = MemoryPicture::copy_of(picture).unwrap();
    let planes = copy.planes().unwrap();
    let light = planes.y[y as usize * planes.y_stride + x as usize];
    let place = y as usize / 2 * planes.uv_stride + x as usize / 2;
    [light, planes.u[place], planes.v[place]]
}

fn is_like(seen: [u8; 3], colour: u32) -> bool {
    let meant = match colour {
        RED => [81, 90, 240],
        GREEN => [145, 54, 34],
        BLUE => [41, 240, 110],
        _ => panic!("another colour"),
    };
    seen.into_iter()
        .zip(meant)
        .all(|(seen, meant)| u8::abs_diff(seen, meant) <= 2)
}

/// Waits for a picture that is as it should be.
fn wait_for(pictures: &Pictures, is_right: impl Fn(&dyn Picture) -> bool) {
    let until = Instant::now() + LONG;
    while !is_right(&*pictures.recv_timeout(LONG).unwrap()) {
        assert!(Instant::now() < until, "no picture is as it should be");
    }
}

fn is_all(image: &Image, colour: [u8; 4]) -> bool {
    image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|one| *one == colour)
}

#[test]
#[ignore = "needs an X server"]
fn a_window_is_found_with_what_is_in_it() {
    let painted = Painted::new("Painted", RED);
    let connection = &painted.connection;
    let icon = connection.intern_atom(false, b"_NET_WM_ICON").unwrap();
    let icon = icon.reply().unwrap().atom;
    let pixels = [2, 2, 0xff00_00ff, 0xff00_00ff, 0xff00_00ff, 0xff00_00ff];
    connection
        .change_property32(
            PropMode::REPLACE,
            painted.window,
            icon,
            AtomEnum::CARDINAL,
            &pixels,
        )
        .unwrap();
    connection.sync().unwrap();

    assert_eq!(picks_source(), Picker::App);
    let first = sources().unwrap().swap_remove(0);
    assert_eq!(first.kind, SourceKind::Screen);
    let screen = first.thumbnail.unwrap().size;
    assert!(screen.width == 320 || screen.height == 180);

    let found = painted.source();
    assert_eq!((found.kind, &*found.name), (SourceKind::Window, "Painted"));
    let thumbnail = found.thumbnail.unwrap();
    assert_eq!(thumbnail.size, Size::new(200, 100));
    assert!(is_all(&thumbnail, [255, 0, 0, 255]));
    let icon = found.icon.unwrap();
    assert!(icon.size == Size::new(32, 32) && is_all(&icon, [0, 0, 255, 255]));
}

#[test]
#[ignore = "needs an X server"]
fn a_window_is_seen_behind_another_one_until_it_goes() {
    let painted = Painted::new("Painted", RED);
    painted.point_at(0, 0);
    let (_screen, pictures, ended) = capture(painted.source().id, None);
    let first = pictures.recv_timeout(LONG).unwrap();
    assert_eq!(first.size(), Size::new(200, 100));
    assert!(is_like(pixel(&*first, 100, 50), RED));

    let _other = Painted::another("In front", GREEN);
    painted.paint(BLUE);
    wait_for(&pictures, |one| is_like(pixel(one, 100, 50), BLUE));

    painted.resize(320, 240);
    wait_for(&pictures, |one| {
        one.size() == Size::new(320, 240) && is_like(pixel(one, 300, 220), BLUE)
    });

    painted.close();
    assert_eq!(ended.recv_timeout(LONG), Ok(Problem::Missing));
}

#[test]
#[ignore = "needs an X server"]
fn a_screen_is_seen_with_the_pointer_in_the_size_of_the_plan() {
    let painted = Painted::new("Painted", RED);
    painted.point_at(400, 300);
    let screen = sources().unwrap().swap_remove(0);
    let (screen, pictures, _ended) = capture(screen.id, None);
    let size = pictures.recv_timeout(LONG).unwrap().size();
    wait_for(&pictures, |one| is_like(pixel(one, 120, 60), RED));

    // Somewhere around it is something else than the window.
    painted.point_at(120, 60);
    wait_for(&pictures, |one| {
        let mut around = (112..128).flat_map(|x| (52..68).map(move |y| (x, y)));
        around.any(|(x, y)| !is_like(pixel(one, x, y), RED))
    });

    let half = Size::new(size.width / 2, size.height / 2);
    screen.set(plan(Some(half)));
    wait_for(&pictures, |one| one.size() == half);
}

#[test]
#[ignore = "needs an X server"]
fn little_is_sent_while_nothing_changes() {
    let painted = Painted::new("Painted", RED);
    painted.point_at(0, 0);
    let (_screen, pictures, _ended) = capture(painted.source().id, None);
    pictures.recv_timeout(LONG).unwrap();
    std::thread::sleep(Duration::from_secs(1));

    let mut all: Vec<_> = pictures.try_iter().collect();
    let count = all.len();
    all.dedup_by(|one, other| Arc::ptr_eq(one, other));
    println!("{count} pictures, of which {} are different", all.len());
    assert!(all.len() <= 2);
}

/// Puts what an encoder makes one after the other.
#[derive(Default)]
struct Film(Mutex<(Vec<u8>, usize)>);

impl EncoderOutput for Film {
    fn encoded(&self, picture: Encoded<'_>) {
        let mut film = self.0.lock();
        film.0.extend_from_slice(picture.bytes);
        film.1 += 1;
    }

    fn dropped(&self, _: Stamp) {
        panic!("a picture is left out");
    }
}

/// Bars with some colour, which move with the number.
fn bars(size: Size, number: u32) -> Arc<dyn Picture> {
    let mut picture = MemoryPicture::new(size);
    let planes = picture.planes_mut();
    for line in planes.y.chunks_mut(planes.y_stride) {
        for (pixel, x) in line.iter_mut().zip(0..) {
            *pixel = u8::try_from(60 + ((x + number * 4) / 16 * 8) % 120).unwrap();
        }
    }
    planes.u.fill(100);
    planes.v.fill(160);
    Arc::new(picture)
}

#[rstest]
#[case::usual(Size::new(1280, 720), Profile::High)]
#[case::for_everybody(Size::new(1280, 720), Profile::ConstrainedBaseline)]
#[case::cropped(Size::new(962, 542), Profile::High)]
#[ignore = "needs a graphics card with a driver that encodes, and ffmpeg"]
fn others_can_read_what_the_card_encodes(#[case] size: Size, #[case] profile: Profile) {
    const COUNT: u32 = 40;
    let mut encoder = codecs().encoder(profile).unwrap();
    let film = Arc::new(Film::default());
    let setup = EncoderSetup {
        size,
        rate: 30,
        bitrate: 6_000_000,
        is_screen: true,
        profile,
    };
    encoder.start(&setup, Arc::clone(&film) as _).unwrap();
    for number in 0..COUNT {
        let is_key = number == 25;
        encoder
            .encode(bars(size, number), Stamp::default(), is_key)
            .unwrap();
        let until = Instant::now() + LONG;
        while film.0.lock().1 <= number as usize {
            assert!(Instant::now() < until, "a picture does not come");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    encoder.stop();

    let folder = tempfile::tempdir().unwrap();
    let (encoded, decoded) = (folder.path().join("a.h264"), folder.path().join("a.yuv"));
    fs::write(&encoded, &film.0.lock().0).unwrap();
    let about = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries"])
        .arg("stream=profile,has_b_frames,color_range,color_space,color_primaries")
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(&encoded)
        .output()
        .unwrap();
    let about = String::from_utf8(about.stdout).unwrap();
    println!("{about}");
    for line in [
        "has_b_frames=0",
        "color_range=tv",
        "color_space=bt709",
        "color_primaries=bt709",
    ] {
        assert!(about.contains(line), "not {line}");
    }

    // The colours are read as the stream says, and made to be as they were.
    let done = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(&encoded)
        .args([
            "-vf",
            "scale=out_color_matrix=bt601:out_range=tv,format=yuv420p",
        ])
        .args(["-vsync", "passthrough", "-f", "rawvideo"])
        .arg(&decoded)
        .output()
        .unwrap();
    assert!(done.status.success() && done.stderr.is_empty(), "{done:?}");
    let all = fs::read(&decoded).unwrap();
    let length = (size.width * size.height * 3 / 2) as usize;
    assert_eq!(all.len(), length * COUNT as usize);
    for (seen, number) in all.chunks(length).zip(0..) {
        let whole = Part::all(size);
        let meant = MemoryPicture::copy_of(&*bars(size, number).part(whole, size)).unwrap();
        let meant = meant.planes().unwrap();
        let meant = [meant.y, meant.u, meant.v].concat();
        let away: u32 = seen
            .iter()
            .zip(&meant)
            .map(|(seen, meant)| u32::from(seen.abs_diff(*meant)))
            .sum();
        let away = f64::from(away) / f64::from(u32::try_from(length).unwrap());
        assert!(away < 3.0, "picture {number} is {away} away");
    }
}
