//! Discord Rich Presence over Discord's local IPC pipe.

use clipify_native::foreground::{foreground_exe, known_game, is_running};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    io::{self, Read, Write},
    sync::Mutex,
    thread,
    time::Duration,
};

/// Application ID from https://discord.com/developers/applications
/// Rich Presence stays off while this is empty.
const CLIENT_ID: &str = "1588565960090980405";
const URL: &str = "https://github.com/muheyyy/Clipify";

const LOGO: &str = "https://raw.githubusercontent.com/muheyyy/Clipify/main/assets/clipify.png";

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

/// A game the user added.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct CustomGame {
    pub name: String,
    /// Lowercase file name, such as `game.exe`.
    pub exe: String,
    /// Optional https link to a picture.
    pub image: String,
}
impl CustomGame {
    /// Cleans up what was typed. Accepts a full path or a name without `.exe`.
    pub fn parse(name: &str, exe: &str, image: &str) -> Option<Self> {
        let exe = exe.trim().trim_matches('"');
        let exe = exe.rsplit(['\\', '/']).next()?.trim().to_lowercase();
        let stem = exe.strip_suffix(".exe").unwrap_or(&exe);
        let image = image.trim();
        // Discord accepts links of up to 256 characters.
        if stem.is_empty() || !(image.is_empty() || image.starts_with("https://") && image.len() <= 256) {
            return None;
        }
        let name = Some(name.trim()).filter(|n| !n.is_empty()).unwrap_or(stem);
        Some(Self {
            name: name.chars().take(80).collect(),
            exe: format!("{stem}.exe"),
            image: image.to_owned(),
        })
    }
}

/// What the user chose on the Discord settings page.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub button: bool,
    /// Rank above the game's own entry in Discord.
    pub on_top: bool,
    pub hidden: BTreeSet<String>,
    pub custom: Vec<CustomGame>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            button: true,
            on_top: true,
            hidden: BTreeSet::new(),
            custom: Vec::new(),
        }
    }
}
impl Settings {
    /// Name and picture of the game this program is. Only games from `GAMES`
    /// and ones the user added count.
    fn game(&self, exe: &str) -> Option<(String, Option<String>)> {
        if let Some(c) = self.custom.iter().find(|c| c.exe == exe) {
            let own = Some(c.image.clone()).filter(|i| !i.is_empty());
            return Some((c.name.clone(), own.or_else(|| game_image(&c.name))));
        }
        let name = known_game(exe)?;
        let image = game_image(&name)?;
        Some((name, Some(image)))
    }
    pub fn remove(&mut self, index: usize) {
        let game = self.custom.remove(index);
        if !GAMES.iter().any(|(name, ..)| *name == game.name)
            && !self.custom.iter().any(|c| c.name == game.name)
        {
            self.hidden.remove(&game.name);
        }
    }
}

static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);

pub fn apply(settings: &Settings) {
    if let Ok(mut current) = SETTINGS.lock() {
        *current = Some(settings.clone());
    }
}

pub fn spawn(settings: &Settings) {
    apply(settings);
    if CLIENT_ID.is_empty() {
        return;
    }
    thread::spawn(run);
}

/// Exe of the last game seen in the foreground, kept while it is running.
#[derive(Default)]
struct Playing(Option<String>);
impl Playing {
    fn update(
        &mut self,
        foreground: Option<String>,
        is_game: impl Fn(&str) -> bool,
        running: impl Fn(&str) -> bool,
    ) -> Option<&str> {
        if let Some(exe) = foreground.filter(|exe| is_game(exe)) {
            self.0 = Some(exe);
        }
        // Checked again because the user may have removed the game meanwhile.
        self.0.take_if(|exe| !is_game(exe) || !running(exe));
        self.0.as_deref()
    }
}

/// Discord sorts by type: "Competing" ranks above "Playing", so Clipify comes
/// before the game, including games that send a presence of their own.
/// (Reporting the game's process ID instead makes such games hide Clipify.)
fn activity_type(settings: &Settings, in_game: bool) -> u8 {
    const PLAYING: u8 = 0;
    const COMPETING: u8 = 5;
    if settings.on_top && in_game { COMPETING } else { PLAYING }
}

fn run() {
    let mut playing = Playing::default();
    let mut pipe = None;
    loop {
        let settings = SETTINGS.lock().ok().and_then(|s| s.clone()).unwrap_or_default();
        let playing = playing.update(foreground_exe(), |exe| settings.game(exe).is_some(), is_running);
        let kind = activity_type(&settings, playing.is_some());
        let game = playing
            .and_then(|exe| settings.game(exe))
            .filter(|(name, _)| !settings.hidden.contains(name));
        if !settings.enabled {
            // Closing the pipe makes Discord clear the presence.
            pipe = None;
        } else if pipe.is_none() {
            pipe = connect();
        }
        if let Some(p) = pipe.as_mut() {
            // Sent on every tick so a restarted Discord is noticed.
            if request(p, FRAME, &presence(kind, game.as_ref(), settings.button)).is_err() {
                pipe = None;
            }
        }
        // Discord rate limits presence updates; stay well below that.
        thread::sleep(Duration::from_secs(5));
    }
}

fn connect() -> Option<std::fs::File> {
    (0..10).find_map(|i| {
        let mut pipe = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{i}"))
            .ok()?;
        request(&mut pipe, HANDSHAKE, &json!({"v": 1, "client_id": CLIENT_ID})).ok()?;
        Some(pipe)
    })
}

fn details(game: Option<&str>) -> String {
    match game {
        Some(game) => format!("Clipping {game} with Clipify"),
        None => "Clipping with Clipify".into(),
    }
}

/// Detected games with their artwork in Discord's public game list:
/// (name, application ID, image hash). Roblox, Fortnite and Minecraft have no
/// icon there, so their cover is used.
pub const GAMES: &[(&str, &str, &str)] = &[
    ("VALORANT", "700136079562375258", "11f81959f4fdd76ca6c39c59eac256c1"),
    ("osu!", "1402418239342120960", "ea86f6c52576847a7cb81f1c1faa18a3"),
    ("Roblox", "363445589247131668", "82f092687242e81976b955927df9cd24"),
    ("Counter-Strike 2", "1158877933042143272", "558f5a26ecb3b17c3dea3d15c1df537a"),
    ("League of Legends", "1402418696126992445", "7c99428541032ac02ec6981d88b78fb7"),
    ("Fortnite", "1402418703554842694", "c1864b38910c209afd5bf6423b672022"),
    ("Rocket League", "356877880938070016", "a74899a5190c48a3e6ce9f8d2eaff348"),
    ("Detroit Become Human", "1124351832454615120", "36fc922dc5340d1ab5a8aca0c437d078"),
    ("Raft", "449806905901056012", "aa3b7a0ded0341cfbfd463d349e06add"),
    ("Rust", "1402418594532298837", "9ab7e18473429b016307b867e6c924a4"),
    ("Apex Legends", "542075586886107149", "91fac0600c5b6527c1aea95a93c6a8e0"),
    ("Grand Theft Auto V", "1402418714716143646", "b77111108195cd5e4dd2011dd39bf67d"),
    ("Minecraft", "1402418491272986635", "2975c144dc7e00ecf57018a4af98b1eb"),
    ("Overwatch", "356875221078245376", "a60bb76ba4d4acafbd4cb9aad6e61739"),
];

fn game_image(game: &str) -> Option<String> {
    let (_, id, hash) = GAMES.iter().find(|(name, ..)| *name == game)?;
    Some(format!("https://cdn.discordapp.com/app-icons/{id}/{hash}.png?size=512"))
}

/// Game artwork large with the Clipify logo in the corner, else just the logo.
fn images(game: Option<&(String, Option<String>)>) -> Value {
    match game {
        Some((name, Some(image))) => json!({
            "large_image": image,
            "large_text": name,
            "small_image": LOGO,
            "small_text": "Clipify",
        }),
        _ => json!({"large_image": LOGO, "large_text": "Clipify"}),
    }
}

fn presence(kind: u8, game: Option<&(String, Option<String>)>, button: bool) -> Value {
    let mut body = json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": std::process::id(),
            "activity": {
                "type": kind,
                // Discord allows at most 128 characters here.
                "details": details(game.map(|(name, _)| name.as_str())).chars().take(128).collect::<String>(),
                "assets": images(game),
            },
        },
        "nonce": "clipify",
    });
    if button {
        body["args"]["activity"]["buttons"] = json!([{"label": "Get Clipify", "url": URL}]);
    }
    body
}

/// Writes one message and waits for Discord's reply.
fn request(pipe: &mut (impl Read + Write), op: u32, body: &Value) -> io::Result<()> {
    write_frame(pipe, op, body.to_string().as_bytes())?;
    loop {
        let mut header = [0; 8];
        pipe.read_exact(&mut header)?;
        let op = u32::from_le_bytes(header[..4].try_into().unwrap());
        let len = u32::from_le_bytes(header[4..].try_into().unwrap());
        if len > 64 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut reply = vec![0; len as usize];
        pipe.read_exact(&mut reply)?;
        match op {
            PING => write_frame(pipe, PONG, &reply)?,
            CLOSE => return Err(io::ErrorKind::ConnectionAborted.into()),
            _ => return Ok(()),
        }
    }
}

fn write_frame(pipe: &mut impl Write, op: u32, body: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body);
    pipe.write_all(&frame)?;
    pipe.flush()
}

#[test]
fn presence_text_and_link() {
    assert_eq!(details(Some("VALORANT")), "Clipping VALORANT with Clipify");
    assert_eq!(details(None), "Clipping with Clipify");
    let p = presence(0, None, true);
    assert_eq!(p["args"]["activity"]["buttons"][0]["url"], URL);
    let p = presence(0, None, false);
    assert!(p["args"]["activity"].get("buttons").is_none());
}

#[test]
fn game_art_large_logo_small() {
    let settings = Settings::default();
    let a = images(settings.game("valorant-win64-shipping.exe").as_ref());
    assert!(a["large_image"].as_str().unwrap().contains("700136079562375258"));
    assert_eq!(a["small_image"], LOGO);
    for other in [None, Some(("Example".to_owned(), None))] {
        let a = images(other.as_ref());
        assert_eq!(a["large_image"], LOGO);
        assert!(a.get("small_image").is_none());
    }
}

#[test]
fn only_listed_and_added_games() {
    let mut s = Settings::default();
    assert!(s.game("example.exe").is_none());
    // Labelled by Clipify for clips, but not a listed game.
    assert!(s.game("example-win64-shipping.exe").is_none());
    s.custom.push(CustomGame::parse("My Game", r#""C:\Games\Example.EXE""#, "").unwrap());
    assert_eq!(s.game("example.exe"), Some(("My Game".into(), None)));
    s.custom.push(CustomGame::parse("Minecraft", "javaw", "").unwrap());
    assert!(s.game("javaw.exe").unwrap().1.is_some());
    assert_eq!(CustomGame::parse("", "foo.exe", "https://x.y/z.png").unwrap().name, "foo");
    assert!(CustomGame::parse("a", " ", "").is_none());
    assert!(CustomGame::parse("a", ".exe", "").is_none());
    assert!(CustomGame::parse("a", "b.exe", "http://x.y").is_none());
    s.hidden.extend(["My Game".to_owned(), "Minecraft".to_owned()]);
    s.remove(1);
    s.remove(0);
    assert!(s.hidden.contains("Minecraft") && !s.hidden.contains("My Game"));
}

#[test]
fn game_stays_until_closed_or_replaced() {
    let fg = |n: &str| Some(n.to_owned());
    let game = |e: &str| e.starts_with("game");
    let mut p = Playing::default();
    assert_eq!(p.update(fg("browser"), game, |_| true), None);
    assert_eq!(p.update(fg("game1"), game, |_| true), Some("game1"));
    assert_eq!(p.update(fg("browser"), game, |_| true), Some("game1"));
    assert_eq!(p.update(fg("game2"), game, |_| true), Some("game2"));
    assert_eq!(p.update(None, |_| false, |_| true), None);
    assert_eq!(p.update(fg("game1"), game, |_| true), Some("game1"));
    assert_eq!(p.update(None, game, |_| false), None);
}

#[test]
fn ranks_above_the_game_only_in_game() {
    let mut s = Settings::default();
    assert_eq!(activity_type(&s, true), 5);
    assert_eq!(activity_type(&s, false), 0);
    s.on_top = false;
    assert_eq!(activity_type(&s, true), 0);
    let p = presence(5, None, true);
    assert_eq!(p["args"]["activity"]["type"], 5);
    assert_eq!(p["args"]["pid"], std::process::id());
}
