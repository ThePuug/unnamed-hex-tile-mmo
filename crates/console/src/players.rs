//! The Players page: each player, whether it is in the world or when it last
//! was, and what its character has come to, as the store last had it from a
//! server; and what an admin may change of it there, its level, where it
//! stands and whether it is an admin itself.
//!
//! An admin's mark is the store's own. The rest is asked for in the store
//! (`common::adjustment`) and made by a server, on the character in its world:
//! at once for a player that is in, and for any other as it next enters, until
//! when the page shows it asked for, and takes it back.

use std::time::Instant;

use common::{
    adjustment::Adjustment,
    level::{needed, written, CAP},
    CALENDAR_OFFSET_SECS,
};
use eframe::egui;
use sqlx::{postgres::PgPool, Row};

use crate::{
    control::{edged, flip_switch, ARMED_FOR, VALUE_SIZE},
    widgets::*,
};

/// How many players the page lists: those in the world first, then every
/// admin, then those who played last.
const LISTED: usize = 200;

/// The two attributes of each axis of a build, the one a negative axis commits
/// to and the one a positive does, in the order the page reads the axes in.
const AXES: [(&str, &str); 3] = [("Vitality", "Knowledge"), ("Power", "Technique"), ("Talent", "Resolve")];

/// What each column of text keeps, in characters: one longer is cut short, so
/// every row is laid alike.
const NAME: usize = 16;
const PLAYED: usize = 14;
const EXPERIENCE: usize = 20;
const BUILD: usize = 57;
const PIECES: usize = 13;
const PLACE: usize = 18;

const SET_SIZE: [f32; 2] = [40.0, VALUE_SIZE[1]];
const HAVEN_SIZE: [f32; 2] = [106.0, VALUE_SIZE[1]];

/// A change to one player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Whether it is an admin.
    Admin(bool),
    /// This is asked for, in place of any of its kind.
    Ask(Adjustment),
    /// Nothing of this kind is asked for any more.
    TakeBack(Adjustment),
}

/// A player as the page lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    account: i64,
    admin: bool,
    /// What its character is called, where it has a name.
    name: Option<String>,
    /// Whether it is in the world of a server that runs.
    playing: bool,
    /// How long since it was in the world, in milliseconds of the world's
    /// calendar; none where it never was.
    since: Option<i64>,
    /// What its character has come to; none where it has yet to make one.
    sheet: Option<Sheet>,
    /// The level asked for it and yet to be made, and whether the haven is.
    level_asked: Option<u32>,
    haven_asked: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Sheet {
    level: u32,
    experience: u32,
    /// The steps in the axis and the spectrum of each of [`AXES`].
    build: [[i32; 2]; 3],
    worn: i32,
    owned: i32,
    at: (i32, i32),
}

/// What takes a second click: one made an admin may undo what every player
/// did, and one sent off cannot be put back where it stood.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Armed {
    Admin,
    Haven,
}

/// The page as it is worked.
#[derive(Default)]
pub struct Players {
    /// What a click would do to the player of that account, once it is clicked
    /// again.
    armed: Option<(i64, Armed, Instant)>,
    /// The level typed for the player of that account, and not yet set.
    typed: Option<(i64, u32)>,
}

impl Players {
    /// Draws the players listed, `each` being what a level's experience goes by
    /// (`Setting::LevelExperience`). What is changed, and of whose account.
    pub fn draw(&mut self, ui: &mut egui::Ui, listed: Option<&[Player]>, each: u32) -> Option<(i64, Change)> {
        let Some(players) = listed else {
            ui.label(colored_mono("The server that last opened this store is older than this console. START one once and the players show here.", COLOR_WARN));
            return None;
        };
        if players.is_empty() {
            ui.label(colored_mono("No one has played yet.", COLOR_DIM));
            return None;
        }
        self.armed = self.armed.filter(|(_, _, at)| at.elapsed() < ARMED_FOR);
        let playing = players.iter().filter(|player| player.playing).count();
        ui.horizontal(|ui| {
            ui.label(colored_mono(&format!("{playing} IN THE WORLD"), if playing > 0 { COLOR_NORMAL } else { COLOR_DIM }));
            ui.label(colored_mono("A level or the haven holds at once for a player in the world, and for any other as it next enters. A level too low for a build clears it. An admin may do all the dev console asks.", COLOR_BORDER));
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let heads = |ui: &mut egui::Ui, text: &str, chars: usize| cell(ui, text, chars, COLOR_BORDER);
            heads(ui, "PLAYER", NAME);
            heads(ui, "PLAYED", PLAYED);
            slot(ui, VALUE_SIZE, "LEVEL");
            slot(ui, SET_SIZE, "");
            heads(ui, "EXPERIENCE", EXPERIENCE);
            heads(ui, "BUILD", BUILD);
            heads(ui, "PIECES", PIECES);
            heads(ui, "STANDS AT", PLACE);
            slot(ui, HAVEN_SIZE, "");
            slot(ui, VALUE_SIZE, "ADMIN");
        });
        let mut changed = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for player in players.iter().take(LISTED) {
                let change = ui.push_id(player.account, |ui| ui.horizontal(|ui| self.draw_player(ui, player, each)).inner).inner;
                changed = changed.or(change.map(|change| (player.account, change)));
            }
            if players.len() > LISTED {
                ui.label(colored_mono(&format!("There are more: the {LISTED} who played last are listed."), COLOR_BORDER));
            }
        });
        changed
    }

    /// One player's row, and what is changed of it.
    fn draw_player(&mut self, ui: &mut egui::Ui, player: &Player, each: u32) -> Option<Change> {
        let mut change = None;
        match &player.name {
            Some(name) => cell(ui, name, NAME, COLOR_NORMAL),
            None => cell(ui, &format!("account {}", player.account), NAME, COLOR_DIM),
        }
        match (player.playing, player.since) {
            (true, _) => cell(ui, "in the world", PLAYED, COLOR_NORMAL),
            (false, Some(since)) => cell(ui, &ago(since), PLAYED, COLOR_DIM),
            (false, None) => cell(ui, "never", PLAYED, COLOR_DIM),
        }
        match &player.sheet {
            Some(sheet) => {
                change = self.draw_level(ui, player, sheet);
                // What is asked for is made within a moment where its player is in
                let until = |now: &str| format!("{now} {}", if player.playing { "for now" } else { "till it enters" });
                match (player.level_asked, needed(sheet.level, each)) {
                    (Some(_), _) => cell(ui, &until(&sheet.level.to_string()), EXPERIENCE, COLOR_WARN),
                    (None, Some(needed)) => cell(ui, &format!("{} of {}", written(sheet.experience), written(needed)), EXPERIENCE, COLOR_DIM),
                    (None, None) => cell(ui, "the last level", EXPERIENCE, COLOR_DIM),
                }
                cell(ui, &build(&sheet.build), BUILD, COLOR_DIM);
                cell(ui, &format!("{} worn of {}", sheet.worn, sheet.owned), PIECES, COLOR_DIM);
                let (q, r) = sheet.at;
                cell(ui, &format!("{q}, {r}"), PLACE, if player.haven_asked { COLOR_WARN } else { COLOR_DIM });
                change = change.or(self.draw_haven(ui, player));
            }
            None => {
                slot(ui, VALUE_SIZE, "");
                slot(ui, SET_SIZE, "");
                cell(ui, "no character", EXPERIENCE, COLOR_DIM);
                for chars in [BUILD, PIECES, PLACE] {
                    cell(ui, "", chars, COLOR_DIM);
                }
                slot(ui, HAVEN_SIZE, "");
            }
        }
        if flip_switch(ui, player.admin) && (player.admin || self.clicked_again(player.account, Armed::Admin)) {
            change = Some(Change::Admin(!player.admin));
        }
        if self.is_armed(player.account, Armed::Admin) {
            ui.label(colored_mono("CLICK AGAIN: it can roll the world back", COLOR_CRITICAL));
        }
        change
    }

    /// The player's level, to type or drag, and the button that asks for it.
    /// Set to the level it is, what was asked for is taken back.
    fn draw_level(&mut self, ui: &mut egui::Ui, player: &Player, sheet: &Sheet) -> Option<Change> {
        let stands = player.level_asked.unwrap_or(sheet.level);
        let own = self.typed.filter(|(account, _)| *account == player.account);
        let mut level = own.map_or(stands, |(_, level)| level);
        ui.add_sized(VALUE_SIZE, egui::DragValue::new(&mut level).speed(0.1).range(1..=CAP)).on_hover_text(format!("1 to {CAP}"));
        if level != stands {
            self.typed = Some((player.account, level));
        } else if own.is_some() {
            self.typed = None;
        }
        if !ui.add_sized(SET_SIZE, edged("SET", COLOR_WARN, level != stands)).clicked() {
            return None;
        }
        self.typed = None;
        let asked = Adjustment::Level(level);
        Some(if level == sheet.level { Change::TakeBack(asked) } else { Change::Ask(asked) })
    }

    /// The button that sends the player to the haven, or takes that back.
    fn draw_haven(&mut self, ui: &mut egui::Ui, player: &Player) -> Option<Change> {
        let armed = self.is_armed(player.account, Armed::Haven);
        let (text, color) = match (player.haven_asked, armed) {
            (true, _) => ("ASKED: TAKE BACK", COLOR_WARN),
            (false, true) => ("CLICK AGAIN", COLOR_CRITICAL),
            (false, false) => ("TO THE HAVEN", COLOR_WARN),
        };
        if !ui.add_sized(HAVEN_SIZE, edged(text, color, true)).clicked() {
            return None;
        }
        if player.haven_asked {
            return Some(Change::TakeBack(Adjustment::Haven));
        }
        self.clicked_again(player.account, Armed::Haven).then_some(Change::Ask(Adjustment::Haven))
    }

    fn is_armed(&self, account: i64, what: Armed) -> bool {
        self.armed.is_some_and(|(armed, by, _)| (armed, by) == (account, what))
    }

    /// Takes a click on what needs two: whether it is the second.
    fn clicked_again(&mut self, account: i64, what: Armed) -> bool {
        let again = self.is_armed(account, what);
        self.armed = (!again).then(|| (account, what, Instant::now()));
        again
    }
}

/// A column's text, filled out or cut short to `chars`.
fn cell(ui: &mut egui::Ui, text: &str, chars: usize, color: egui::Color32) {
    ui.label(colored_mono(&format!("{text:<chars$.chars$}"), color));
}

/// What stands in a control's place where a row has none.
fn slot(ui: &mut egui::Ui, size: [f32; 2], text: &str) {
    ui.add_sized(size, egui::Label::new(colored_mono(text, COLOR_BORDER)));
}

/// A build as the page tells it: the steps each attribute has, the two of an
/// axis together where it is committed to neither.
fn build(pairs: &[[i32; 2]; 3]) -> String {
    let told: Vec<String> = AXES
        .iter()
        .zip(pairs)
        .filter_map(|(&(left, right), &[axis, spectrum])| {
            let steps = axis.abs() + spectrum;
            let of = match axis.signum() {
                -1 => left.to_owned(),
                1 => right.to_owned(),
                _ => format!("{left}+{right}"),
            };
            (steps > 0).then(|| format!("{of} {steps}"))
        })
        .collect();
    if told.is_empty() { "nothing placed".to_owned() } else { told.join(", ") }
}

/// How long ago something `since` milliseconds past was, in the largest
/// measure it is one of.
fn ago(since: i64) -> String {
    const MINUTE: i64 = 60 * 1000;
    let (count, measure) = match since / MINUTE {
        minutes if minutes < 1 => return "just now".to_owned(),
        minutes if minutes < 60 => (minutes, "minute"),
        minutes if minutes < 24 * 60 => (minutes / 60, "hour"),
        minutes => (minutes / (24 * 60), "day"),
    };
    format!("{count} {measure}{} ago", if count == 1 { "" } else { "s" })
}

/// The players as the page lists them, one past [`LISTED`] where there are
/// more. None where the store was last opened by a server older than what
/// is asked: the next to start brings it up to date.
///
/// An account says a player is in the world of the server that holds it, and
/// one that died never said otherwise, so that server must still be connected
/// to the store, where its connections carry its name.
pub async fn listed(pool: &PgPool) -> Result<Option<Vec<Player>>, sqlx::Error> {
    let rows = sqlx::query(
        "WITH clock AS (
             SELECT COALESCE((SELECT held FROM calendar), (EXTRACT(EPOCH FROM now()) * 1000)::BIGINT + $4 + COALESCE((SELECT shift FROM calendar), 0)) AS now
         ), player AS (
             SELECT a.id, a.admin, c.name, c.state, clock.now - NULLIF(c.seen, 0) AS since,
                    a.playing AND EXISTS (SELECT FROM pg_stat_activity s WHERE s.datname = current_database() AND s.application_name = a.holder) AS playing
             FROM account a CROSS JOIN clock
             LEFT JOIN LATERAL (SELECT name, seen, state FROM player_character WHERE account = a.id ORDER BY id LIMIT 1) c ON TRUE
         )
         SELECT id, admin, name, since, playing,
                (state #>> '{attrs,level}')::BIGINT AS level,
                (state ->> 'experience')::BIGINT AS experience,
                ARRAY[
                    (state #>> '{attrs,vitality_knowledge,axis}')::INT, (state #>> '{attrs,vitality_knowledge,spectrum}')::INT,
                    (state #>> '{attrs,power_technique,axis}')::INT, (state #>> '{attrs,power_technique,spectrum}')::INT,
                    (state #>> '{attrs,talent_resolve,axis}')::INT, (state #>> '{attrs,talent_resolve,spectrum}')::INT
                ] AS build,
                jsonb_array_length(state -> 'worn') AS worn,
                jsonb_array_length(state -> 'owned') AS owned,
                (state #>> '{at,q}')::INT AS q,
                (state #>> '{at,r}')::INT AS r,
                (SELECT value FROM adjustment WHERE account = player.id AND what = $2) AS level_asked,
                EXISTS (SELECT FROM adjustment WHERE account = player.id AND what = $3) AS haven_asked
         FROM player
         ORDER BY playing DESC, admin DESC, CASE WHEN playing THEN NULL ELSE since END NULLS LAST, name, id
         LIMIT $1",
    )
    .bind(LISTED as i64 + 1)
    .bind(Adjustment::Level(1).id())
    .bind(Adjustment::Haven.id())
    .bind(CALENDAR_OFFSET_SECS as i64 * 1000)
    .fetch_all(pool)
    .await;
    /// PostgreSQL's words for a table and a column there is none of.
    const NONE_SUCH: [&str; 2] = ["42P01", "42703"];
    match rows {
        Err(sqlx::Error::Database(e)) if e.code().is_some_and(|code| NONE_SUCH.contains(&&*code)) => Ok(None),
        rows => rows?.iter().map(player).collect::<Result<_, _>>().map(Some),
    }
}

fn player(row: &sqlx::postgres::PgRow) -> Result<Player, sqlx::Error> {
    let number = |name: &str| row.try_get::<Option<i32>, _>(name).map(Option::unwrap_or_default);
    let points = |name: &str| Ok::<_, sqlx::Error>(row.try_get::<Option<i64>, _>(name)?.and_then(|points| u32::try_from(points).ok()));
    let sheet = match points("level")? {
        None => None,
        Some(level) => {
            let steps: Vec<Option<i32>> = row.try_get("build")?;
            let step = |at: usize| steps.get(at).copied().flatten().unwrap_or(0);
            Some(Sheet {
                level,
                experience: points("experience")?.unwrap_or(0),
                build: [0, 2, 4].map(|at| [step(at), step(at + 1)]),
                worn: number("worn")?,
                owned: number("owned")?,
                at: (number("q")?, number("r")?),
            })
        }
    };
    Ok(Player {
        account: row.try_get("id")?,
        admin: row.try_get("admin")?,
        name: row.try_get("name")?,
        playing: row.try_get("playing")?,
        since: row.try_get("since")?,
        sheet,
        level_asked: row.try_get::<Option<i32>, _>("level_asked")?.and_then(|level| u32::try_from(level).ok()),
        haven_asked: row.try_get("haven_asked")?,
    })
}

/// Makes `change` in the store, of the player whose account that is.
pub async fn change(pool: &PgPool, account: i64, change: Change) -> Result<(), sqlx::Error> {
    match change {
        Change::Admin(admin) => sqlx::query("UPDATE account SET admin = $2 WHERE id = $1").bind(account).bind(admin).execute(pool).await?,
        // Under a new number: a server makes each number once, and may have
        // made the one this takes the place of
        Change::Ask(asked) => {
            sqlx::query("INSERT INTO adjustment (account, what, value) VALUES ($1, $2, $3) ON CONFLICT (account, what) DO UPDATE SET id = DEFAULT, value = EXCLUDED.value")
                .bind(account)
                .bind(asked.id())
                .bind(asked.value())
                .execute(pool)
                .await?
        }
        Change::TakeBack(asked) => sqlx::query("DELETE FROM adjustment WHERE account = $1 AND what = $2").bind(account).bind(asked.id()).execute(pool).await?,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reed() -> Player {
        let sheet = Sheet { level: 25, experience: 70, build: [[0, 0], [-15, 4], [6, 0]], worn: 8, owned: 14, at: (626, -635) };
        Player { account: 5, admin: false, name: Some("Reed".to_owned()), playing: true, since: Some(0), sheet: Some(sheet), level_asked: None, haven_asked: false }
    }

    /// The page drawn by itself, and worked by where its words stand.
    struct Drawn {
        ctx: egui::Context,
        page: Players,
        players: Vec<Player>,
        changes: Vec<(i64, Change)>,
        reached: egui::Pos2,
    }

    impl Drawn {
        fn new(players: Vec<Player>) -> Self {
            let ctx = egui::Context::default();
            load_fonts(&ctx);
            let mut drawn = Self { ctx, page: Players::default(), players, changes: Vec::new(), reached: egui::Pos2::ZERO };
            // Fonts load as the first frame ends, and are laid with from the next
            drawn.frame(Vec::new());
            drawn.frame(Vec::new());
            drawn
        }

        /// A frame with `events` in it: each text it drew, and its middle.
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, crate::WINDOW.into())), events, ..Default::default() };
            let output = self.ctx.clone().run(input, |ctx| {
                egui::CentralPanel::default().frame(crate::frame()).show(ctx, |ui| {
                    // The strip of pages stands over it
                    ui.label(colored_mono("PLAYERS", COLOR_CONTROL));
                    ui.add_space(4.0);
                    self.changes.extend(self.page.draw(ui, Some(&self.players), 250));
                    self.reached = ui.min_rect().max;
                });
            });
            let text = |shape: &egui::epaint::ClippedShape| match &shape.shape {
                egui::Shape::Text(text) => Some((text.galley.text().trim().to_owned(), text.visual_bounding_rect().center())),
                _ => None,
            };
            output.shapes.iter().filter_map(text).collect()
        }

        fn says(&mut self, text: &str) -> Option<egui::Pos2> {
            self.frame(Vec::new()).into_iter().find(|(said, _)| said == text).map(|(_, at)| at)
        }

        /// Clicks on `text`, and what that changed.
        fn click(&mut self, text: &str) -> Vec<(i64, Change)> {
            let at = self.says(text).unwrap_or_else(|| panic!("{text:?} is on the page"));
            self.frame(vec![egui::Event::PointerMoved(at)]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
            }
            self.frame(Vec::new());
            std::mem::take(&mut self.changes)
        }
    }

    /// The window does not grow, so the page, full and every column with it,
    /// keeps to it.
    #[test]
    fn the_page_keeps_to_the_window_with_all_it_may_hold() {
        let sheet = Sheet { level: 29, experience: 210_249, build: [[0, 8], [0, 8], [0, 9]], worn: 10, owned: 40, at: (-123_456, -123_456) };
        let players = (0..=LISTED as i64)
            .map(|account| Player {
                account,
                admin: account % 3 == 0,
                name: (account % 5 > 0).then(|| "Щ".repeat(NAME)),
                playing: account < 9,
                since: Some(account * 9_000_000),
                sheet: (account % 4 > 0).then(|| sheet.clone()),
                level_asked: (account % 7 == 0).then_some(CAP),
                haven_asked: account % 2 == 0,
            })
            .collect();
        let mut drawn = Drawn::new(players);
        drawn.page.armed = Some((7, Armed::Admin, Instant::now()));
        assert!(drawn.says("CLICK AGAIN: it can roll the world back").is_some());
        let window = crate::WINDOW;
        assert!(drawn.reached.x <= window[0] && drawn.reached.y <= window[1], "the page reaches {:?} of {window:?}", drawn.reached);
        for cut in ["Vitality+Knowledge 8, Power+Technique 8, Talent+Resolve 9", "210,249 of 210,250", "10 worn of 40", "-123456, -123456"] {
            assert!(drawn.says(cut).is_some(), "{cut:?} is cut short");
        }
    }

    /// A click arms the switch and a second makes the player an admin; one
    /// click unmakes one.
    #[test]
    fn a_player_is_made_an_admin_by_a_second_click_and_unmade_by_the_first() {
        let mut drawn = Drawn::new(vec![reed()]);
        assert_eq!(drawn.click("OFF"), [], "armed, and nothing asked");
        assert_eq!(drawn.click("OFF"), [(5, Change::Admin(true))]);
        drawn.players[0].admin = true;
        // The switch slides over as it turns on
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(drawn.click("ON"), [(5, Change::Admin(false))]);
    }

    /// A level is asked for as it is set and not as it is typed, and set back
    /// to the one the character has, nothing is asked any more.
    #[test]
    fn a_level_is_typed_and_then_set() {
        let mut drawn = Drawn::new(vec![reed()]);
        assert!(drawn.says("70 of 156,250").is_some());
        assert_eq!(drawn.click("SET"), [], "nothing is typed");
        let type_in = |drawn: &mut Drawn, over: &str, level: &str| {
            assert_eq!(drawn.click(over), []);
            drawn.frame(vec![egui::Event::Text(level.to_owned())]);
            assert_eq!(drawn.changes, [], "typed, and not set");
        };
        type_in(&mut drawn, "25", "12");
        assert_eq!(drawn.click("SET"), [(5, Change::Ask(Adjustment::Level(12)))]);
        (drawn.players[0].level_asked, drawn.players[0].playing) = (Some(12), false);
        assert!(drawn.says("25 till it enters").is_some());
        type_in(&mut drawn, "12", "25");
        assert_eq!(drawn.click("SET"), [(5, Change::TakeBack(Adjustment::Level(25)))]);
    }

    #[test]
    fn a_player_is_sent_to_the_haven_by_a_second_click_and_that_is_taken_back_by_one() {
        let mut drawn = Drawn::new(vec![reed()]);
        assert_eq!(drawn.click("TO THE HAVEN"), []);
        assert_eq!(drawn.click("CLICK AGAIN"), [(5, Change::Ask(Adjustment::Haven))]);
        drawn.players[0].haven_asked = true;
        assert_eq!(drawn.click("ASKED: TAKE BACK"), [(5, Change::TakeBack(Adjustment::Haven))]);
    }

    /// The queries are checked as they run: on the store `DATABASE_URL` names,
    /// in which this changes nothing, every player reads.
    #[test]
    #[ignore = "needs the store, as a server of this build last left it"]
    fn the_players_a_server_left_are_read() {
        let players = futures_lite::future::block_on(async {
            let pool = PgPool::connect(&common::settings::store_url()).await.unwrap();
            listed(&pool).await.unwrap().expect("a server of this build opened the store")
        });
        assert!(players.iter().all(|player| player.sheet.as_ref().is_none_or(|sheet| sheet.level > 0)), "{players:?}");
    }

    #[test]
    fn a_build_is_told_by_the_attributes_it_commits_to() {
        assert_eq!(build(&[[0, 0], [-15, 4], [6, 0]]), "Power 19, Resolve 6");
        assert_eq!(build(&[[0, 3], [0, 0], [0, 0]]), "Vitality+Knowledge 3");
        assert_eq!(build(&[[0, 0]; 3]), "nothing placed");
    }

    #[test]
    fn how_long_ago_is_said_in_its_largest_measure() {
        const MINUTE: i64 = 60_000;
        for (since, says) in [(-5, "just now"), (59_999, "just now"), (MINUTE, "1 minute ago"), (59 * MINUTE, "59 minutes ago"), (60 * MINUTE, "1 hour ago"), (47 * 60 * MINUTE, "1 day ago"), (30 * 24 * 60 * MINUTE, "30 days ago")] {
            assert_eq!(ago(since), says);
        }
    }
}
