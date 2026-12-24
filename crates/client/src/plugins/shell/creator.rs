//! The creator: where a player chooses how its character looks, over the
//! character screen. A player whose character has no look is brought here
//! before the world, and any other may come back. The figure beside it is
//! the look being chosen, from every side, and every key changes it at
//! once; nothing is the character's until Enter is pressed and pressed
//! again. One that has no name is given one here too, for good: letters
//! typed are the name's, wherever the cursor is, and the server says
//! whether it is another's.
//!
//! It is worked on the numpad as it lies: 8 and 2 choose the row above and
//! below, 4 and 6 the thing before and after in it or move its slider, +
//! and - turn the pages, and 0 closes. What may be chosen is the assets' to
//! say (`common::look`), so a face, a hair or a people they add is in it
//! with nothing done here. A voice is heard as it is chosen ([`speak`]).

use std::collections::HashMap;

use bevy::{asset::LoadState, prelude::*};
use rand::seq::IteratorRandom;

use common::look::Part;
use common_bevy::{
    components::{
        equipment::Piece,
        look::{Look, People, Trait, STEPS},
        name::{self, Alphabet, CharacterName, LETTERS},
    },
    message::{Do, Event, Try},
};
use voice::Mood;

use crate::plugins::voices::Voiced;
use crate::systems::{
    closeup::{Frame, Said},
    equipment_panel::{CloseupView, CURSOR_ROW, UNWORN},
    gathering::KEYCODE_CLOSE,
    help::Reader,
    keycap::{keycap, Cap},
    typing::Stroke,
};

const FONT: &str = "fonts/IosevkaNerdFont-Regular.ttf";

// The font's signs, by the names it gives them.
const PEOPLE: &str = "\u{F0849}"; // md-account_group
const BODY: &str = "\u{F02E6}"; // md-human
const BUILD: &str = "\u{F115D}"; // md-weight_lifter
const SKIN: &str = "\u{F03D8}"; // md-palette
const FACE: &str = "\u{F0643}"; // md-face_man
const EYES: &str = "\u{F0208}"; // md-eye
const HAIR: &str = "\u{F10EF}"; // md-hair_dryer
const DYE: &str = "\u{F0266}"; // md-format_color_fill
const BEARD: &str = "\u{F15DE}"; // md-mustache
const TAIL: &str = "\u{F095B}"; // md-sine_wave
const MARKING: &str = "\u{F00E3}"; // md-brush
const INK: &str = "\u{F058C}"; // md-water
const SLIDER: &str = "\u{F084E}"; // md-arrow_expand_horizontal
const VOICE: &str = "\u{F05CB}"; // md-account_voice
const PITCH: &str = "\u{F0387}"; // md-music_note
const DEEP: &str = "\u{F0F6F}"; // md-music_clef_bass
const HIGH: &str = "\u{F0F70}"; // md-music_clef_treble
const BREATH: &str = "\u{F059D}"; // md-weather_windy
const PACE: &str = "\u{F04C5}"; // md-speedometer
const SLOW: &str = "\u{F0CD7}"; // md-turtle
const QUICK: &str = "\u{F0907}"; // md-rabbit
const LILT: &str = "\u{F147D}"; // md-waveform
const NONE: &str = "\u{F073A}"; // md-cancel
const LESS: &str = "\u{F0374}"; // md-minus
const MORE: &str = "\u{F0415}"; // md-plus
const DICE: &str = "\u{F076E}"; // md-dice_multiple
const YES: &str = "\u{F0E1E}"; // md-check_bold
const NO: &str = "\u{F1398}"; // md-close_thick
const NAME: &str = "\u{F0004}"; // md-account
const WAIT: &str = "\u{F051F}"; // md-timer_sand

/// How many things a row shows at once.
const COLUMNS: usize = 9;

/// What is said in a voice as it is chosen, one of them at random. Each is
/// short, since one is said at every step of a slider, and all are said in
/// one mood, or the mood would be heard for the step.
const SPOKEN: [&str; 12] = [
    "Well met, friend!",
    "Which way is the harbour?",
    "I know this road.",
    "Who goes there?",
    "The wolves are close.",
    "Have you any bread?",
    "It is a fine morning.",
    "Follow me!",
    "Where is your horse?",
    "We build here.",
    "The night is cold...",
    "Bring more wood!",
];
const CELL: f32 = 46.0;
const GAP: f32 = 4.0;
/// A row's sign, before its things.
const SIGN: f32 = 40.0;
/// The place of a key's cap at either end of a row.
const CAP: f32 = 44.0;
const STRIP: f32 = COLUMNS as f32 * (CELL + GAP) - GAP;
const PADDING: f32 = 16.0;
/// The most rows any page has room for before it grows.
const ROWS: usize = 10;
const ROW: f32 = CELL + 6.0;
/// The figure's size on screen: the closeup's texture, whole.
const FIGURE: Vec2 = Vec2::new(498.0, 640.0);

const BACKDROP: Color = Color::srgb(0.035, 0.035, 0.04);
const PANEL: Color = Color::srgba(0.08, 0.08, 0.08, 0.95);
const PLAIN: Color = Color::srgb(0.75, 0.75, 0.75);
const FAINT: Color = Color::srgb(0.4, 0.4, 0.4);
const PICKED: Color = Color::srgb(1.0, 0.9, 0.6);
const CHOSEN: Color = Color::srgb(0.85, 0.65, 0.13);
const REFUSED: Color = Color::srgb(0.9, 0.35, 0.3);
const CELL_FILL: Color = Color::srgba(0.15, 0.15, 0.15, 0.8);

/// What of the look a row chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    People,
    Build,
    Skin,
    Marking,
    Ink,
    Tail,
    Face,
    Iris,
    Hair,
    Dye,
    Beard,
    /// A slider of the people's, by its place among them.
    Slide(usize),
    /// A trait of the voice, by its place among them.
    Voice(usize),
}

/// A page of rows that belong together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Body,
    Face,
    Hair,
    Voice,
}

impl Page {
    const ALL: [Page; 4] = [Page::Body, Page::Face, Page::Hair, Page::Voice];

    fn sign(self) -> &'static str {
        match self {
            Page::Body => BODY,
            Page::Face => FACE,
            Page::Hair => HAIR,
            Page::Voice => VOICE,
        }
    }

    /// The page `by` places along, the last leading to the first.
    fn turned(self, by: usize) -> Page {
        let at = Page::ALL.iter().position(|&page| page == self).unwrap_or(0);
        Page::ALL[(at + by) % Page::ALL.len()]
    }

    /// The rows it has for a character of `people`: one for each thing the
    /// people has any choice of.
    fn rows(self, people: People) -> Vec<Row> {
        let of = people.declared();
        let slides = |part: Part| of.sliders.iter().enumerate().filter(move |(_, slider)| slider.part == part).map(|(at, _)| Row::Slide(at));
        let look = Look::plain(people);
        let offered = |row: &Row| row.count(&look) > 1;
        let rows: Vec<Row> = match self {
            Page::Body => [Row::People, Row::Build, Row::Skin, Row::Marking, Row::Ink, Row::Tail].into_iter().chain(slides(Part::Body)).collect(),
            Page::Face => [Row::Face, Row::Iris].into_iter().chain(slides(Part::Face)).collect(),
            Page::Hair => vec![Row::Hair, Row::Dye, Row::Beard],
            Page::Voice => (0..Trait::ALL.len()).map(Row::Voice).collect(),
        };
        rows.into_iter().filter(offered).collect()
    }

    /// What of the figure is seen while the page is worked.
    fn frame(self) -> Frame {
        match self {
            Page::Body => Frame::BODY,
            Page::Face | Page::Hair | Page::Voice => Frame::HEAD,
        }
    }
}

/// What a cell shows of the thing it is for.
enum Shown {
    /// The picture at a path, and what stands for it where there is none.
    Picture(String, String),
    Colour([f32; 3]),
    Sign(&'static str),
}

/// The picture the assets make of `morph` on `body`.
fn picture(body: &str, morph: &str) -> String {
    format!("icons/look-{body}-{morph}.png")
}

impl Row {
    fn sign(self) -> &'static str {
        match self {
            Row::People => PEOPLE,
            Row::Build => BUILD,
            Row::Skin => SKIN,
            Row::Marking => MARKING,
            Row::Ink => INK,
            Row::Tail => TAIL,
            Row::Face => FACE,
            Row::Iris => EYES,
            Row::Hair => HAIR,
            Row::Dye => DYE,
            Row::Beard => BEARD,
            Row::Slide(_) => SLIDER,
            Row::Voice(at) => match Trait::ALL[at] {
                Trait::Pitch => PITCH,
                Trait::Breath => BREATH,
                Trait::Pace => PACE,
                Trait::Lilt => LILT,
            },
        }
    }

    /// Whether it is a slider, which stops at its ends.
    fn slides(self) -> bool {
        matches!(self, Row::Slide(_) | Row::Voice(_))
    }

    /// What stands at either end of it, where it is a slider.
    fn ends(self, look: &Look) -> [Shown; 2] {
        let signs = |low, high| [Shown::Sign(low), Shown::Sign(high)];
        match self {
            Row::Slide(at) => {
                let of = look.people.declared();
                [("low", LESS), ("high", MORE)].map(|(end, instead)| Shown::Picture(picture(of.body, &format!("{}-{end}", of.sliders[at].morph)), instead.to_owned()))
            }
            Row::Voice(at) => match Trait::ALL[at] {
                Trait::Pitch => signs(DEEP, HIGH),
                Trait::Pace => signs(SLOW, QUICK),
                Trait::Breath | Trait::Lilt => signs(LESS, MORE),
            },
            _ => signs(LESS, MORE),
        }
    }

    /// What the keys back and on do on it, as help says it.
    fn does(self) -> [&'static str; 2] {
        match self {
            Row::People => ["Be of the people before", "Be of the next people"],
            Row::Build => ["Have the build before", "Have the next build"],
            Row::Skin => ["Have the skin before", "Have the next skin"],
            Row::Marking => ["Have the marking before", "Have the next marking"],
            Row::Ink => ["Have ink of the colour before", "Have ink of the next colour"],
            Row::Tail => ["Have the tail before", "Have the next tail"],
            Row::Face => ["Have the face before", "Have the next face"],
            Row::Iris => ["Have eyes of the colour before", "Have eyes of the next colour"],
            Row::Hair => ["Wear the hair before", "Wear the next hair"],
            Row::Dye => ["Have hair of the colour before", "Have hair of the next colour"],
            Row::Beard => ["Wear the beard before", "Wear the next beard"],
            Row::Slide(_) => ["Move the slider back", "Move the slider on"],
            Row::Voice(at) => match Trait::ALL[at] {
                Trait::Pitch => ["Have a deeper voice", "Have a higher voice"],
                Trait::Breath => ["Have a clearer voice", "Have an airier voice"],
                Trait::Pace => ["Speak slower", "Speak quicker"],
                Trait::Lilt => ["Speak flatter", "Speak livelier"],
            },
        }
    }

    /// The hair, or whatever else is a piece, there is to choose, none the
    /// first of it.
    fn pieces(names: &[&str]) -> Vec<Option<Piece>> {
        std::iter::once(None).chain(names.iter().map(|name| Piece::called(name)).filter(Option::is_some)).collect()
    }

    /// How many things there are to choose from.
    fn count(self, look: &Look) -> usize {
        let of = look.people.declared();
        match self {
            Row::People => People::all().count(),
            Row::Build => of.builds.len(),
            Row::Skin => of.skins.len(),
            Row::Marking => Row::pieces(of.markings).len(),
            Row::Ink => of.inks.len(),
            Row::Tail => Row::pieces(of.tails).len(),
            Row::Face => of.faces.len(),
            Row::Iris => of.irises.len(),
            Row::Hair => Row::pieces(of.hair).len(),
            Row::Dye => of.dyes.len(),
            Row::Beard => Row::pieces(of.beards).len(),
            Row::Slide(_) | Row::Voice(_) => 2 * STEPS as usize + 1,
        }
    }

    /// Which of them `look` has.
    fn chosen(self, look: &Look) -> usize {
        let of = look.people.declared();
        let place = match self {
            Row::People => People::all().position(|people| people == look.people),
            Row::Build => of.builds.iter().position(|shape| shape.id == look.build),
            Row::Skin => of.skins.iter().position(|tint| tint.id == look.skin),
            Row::Marking => Row::pieces(of.markings).iter().position(|&piece| piece == look.marking),
            Row::Ink => of.inks.iter().position(|tint| tint.id == look.ink),
            Row::Tail => Row::pieces(of.tails).iter().position(|&piece| piece == look.tail),
            Row::Face => of.faces.iter().position(|shape| shape.id == look.face),
            Row::Iris => of.irises.iter().position(|tint| tint.id == look.iris),
            Row::Hair => Row::pieces(of.hair).iter().position(|&piece| piece == look.hair),
            Row::Dye => of.dyes.iter().position(|tint| tint.id == look.dye),
            Row::Beard => Row::pieces(of.beards).iter().position(|&piece| piece == look.beard),
            Row::Slide(at) => Some((look.slides[at] + STEPS) as usize),
            Row::Voice(at) => Some((look.voice[at] + STEPS) as usize),
        };
        place.unwrap_or(0)
    }

    /// `look` with the thing at `place` in its row, unchanged where there
    /// is none there.
    fn choose(self, look: Look, place: usize) -> Look {
        if place >= self.count(&look) {
            return look;
        }
        let of = look.people.declared();
        match self {
            Row::People => People::all().nth(place).map_or(look, |people| look.as_one_of(people)),
            Row::Build => Look { build: of.builds[place].id, ..look },
            Row::Skin => Look { skin: of.skins[place].id, ..look },
            Row::Marking => Look { marking: Row::pieces(of.markings)[place], ..look },
            Row::Ink => Look { ink: of.inks[place].id, ..look },
            Row::Tail => Look { tail: Row::pieces(of.tails)[place], ..look },
            Row::Face => Look { face: of.faces[place].id, ..look },
            Row::Iris => Look { iris: of.irises[place].id, ..look },
            Row::Hair => Look { hair: Row::pieces(of.hair)[place], ..look },
            Row::Dye => Look { dye: of.dyes[place].id, ..look },
            Row::Beard => Look { beard: Row::pieces(of.beards)[place], ..look },
            Row::Slide(at) => {
                let mut slides = look.slides;
                slides[at] = place as i8 - STEPS;
                Look { slides, ..look }
            }
            Row::Voice(at) => {
                let mut voice = look.voice;
                voice[at] = place as i8 - STEPS;
                Look { voice, ..look }
            }
        }
    }

    /// `look` with the thing `by` places on in its row: round from the last
    /// to the first, but a slider stops at its ends.
    fn moved(self, look: Look, by: isize) -> Look {
        let (at, count) = (self.chosen(&look) as isize + by, self.count(&look) as isize);
        let place = if self.slides() { at.clamp(0, count - 1) } else { at.rem_euclid(count) };
        self.choose(look, place as usize)
    }

    /// `look` as this frame's keys have it, with the row the cursor's.
    fn worked(self, look: Look, keys: &mut Reader) -> Look {
        let [back, on] = self.does();
        let by = keys.pressed(ON, on) as isize - keys.pressed(BACK, back) as isize;
        if by == 0 { look } else { self.moved(look, by) }
    }

    /// What the cell of the thing at `place` shows.
    fn shown(self, look: &Look, place: usize) -> Shown {
        let of = look.people.declared();
        let numeral = (place + 1).to_string();
        let unmorphed = |kind: &str, id: u8| format!("{kind}-{id}");
        let piece = |piece: Option<Piece>| match piece {
            Some(piece) => Shown::Picture(format!("icons/{}-0.png", piece.name()), numeral.clone()),
            None => Shown::Sign(NONE),
        };
        // What is little or nothing off the body is pictured on it
        let on_body = |piece: Option<Piece>| match piece {
            Some(piece) => Shown::Picture(picture(of.body, piece.name()), numeral.clone()),
            None => Shown::Sign(NONE),
        };
        match self {
            Row::People => {
                let people = People::all().nth(place).unwrap_or(look.people);
                Shown::Picture(picture(people.body(), &unmorphed("face", people.declared().faces[0].id)), numeral)
            }
            Row::Build => Shown::Picture(picture(of.body, &of.builds[place].morph.map_or_else(|| unmorphed("build", of.builds[place].id), str::to_owned)), numeral),
            Row::Face => Shown::Picture(picture(of.body, &of.faces[place].morph.map_or_else(|| unmorphed("face", of.faces[place].id), str::to_owned)), numeral),
            Row::Skin => Shown::Colour(of.skins[place].colours[0].1),
            Row::Marking => on_body(Row::pieces(of.markings)[place]),
            Row::Ink => Shown::Colour(of.inks[place].colours[0].1),
            Row::Tail => on_body(Row::pieces(of.tails)[place]),
            Row::Iris => Shown::Colour(of.irises[place].colours[0].1),
            Row::Dye => Shown::Colour(of.dyes[place].colours[0].1),
            Row::Hair => piece(Row::pieces(of.hair)[place]),
            Row::Beard => piece(Row::pieces(of.beards)[place]),
            Row::Slide(_) | Row::Voice(_) => Shown::Sign(self.sign()),
        }
    }
}

/// A look being chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Draft {
    look: Look,
    page: Page,
    row: usize,
    /// Whether Enter was pressed on it once, and asks to be again.
    confirming: bool,
}

/// What the character being made is called.
#[derive(Clone, Debug, PartialEq)]
enum Called {
    /// It has its name, for good.
    Is(CharacterName),
    /// What has been typed of its first.
    Typed(String),
}

impl Default for Called {
    fn default() -> Self {
        Called::Typed(String::new())
    }
}

impl Called {
    /// `stroke` typed. What no name could have is passed over: a letter
    /// too many, or of another alphabet than the first.
    fn typed(&mut self, stroke: Stroke) {
        let Called::Typed(typed) = self else { return };
        match stroke {
            Stroke::Erase => {
                typed.pop();
            }
            Stroke::Letter(letter) => {
                let alphabet = Alphabet::of(letter);
                let fits = typed.chars().next().is_none_or(|first| Alphabet::of(first) == alphabet);
                if alphabet.is_some() && fits && typed.chars().count() < *LETTERS.end() {
                    typed.push(letter);
                }
            }
        }
        *typed = name::cased(typed);
    }

    /// The name, where it is one yet.
    fn name(&self) -> Option<CharacterName> {
        match self {
            Called::Is(name) => Some(*name),
            Called::Typed(typed) => CharacterName::new(typed).ok(),
        }
    }
}

/// The creator, open while there is a look being chosen.
#[derive(Default, Resource)]
pub struct Creator {
    draft: Option<Draft>,
    called: Called,
    /// The name the server said is another's.
    taken: Option<CharacterName>,
    /// Whether the server was asked for the name, and has yet to answer.
    asked: bool,
    /// The look left behind for each people turned from while it is open,
    /// which it has again when turned back to.
    left: Vec<Look>,
    /// Where the looks drawn at random come from; each is another.
    seed: u64,
}

impl Creator {
    /// Opens on the look and the name the character has, or on a look
    /// drawn for a character with none and a name yet to be typed.
    pub fn open(&mut self, look: Option<Look>, name: Option<CharacterName>) {
        let look = look.unwrap_or_else(|| Look::drawn(self.draws()));
        self.left.clear();
        self.called = name.map_or_else(Called::default, Called::Is);
        (self.taken, self.asked) = (None, false);
        self.draft = Some(Draft { look, page: Page::default(), row: 0, confirming: false });
    }

    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }

    /// Whether letters typed are a name's.
    pub fn is_typing(&self) -> bool {
        self.is_open() && matches!(self.called, Called::Typed(_))
    }

    /// The name the character may be given: one, and none the server said
    /// is another's.
    fn name(&self) -> Option<CharacterName> {
        self.called.name().filter(|&name| self.taken != Some(name))
    }

    /// The look being chosen.
    pub fn draft(&self) -> Option<Look> {
        self.draft.map(|draft| draft.look)
    }

    /// What of the figure is to be seen: all of it while Enter asks
    /// again, as while nothing is being chosen.
    pub fn frame(&self) -> Frame {
        self.draft.filter(|draft| !draft.confirming).map_or(Frame::BODY, |draft| draft.page.frame())
    }

    /// The look for the people `to` is of, turned to from the look `from`,
    /// which is left behind for its own: the one left there before, or
    /// `to` where none was.
    fn turned(&mut self, from: Look, to: Look) -> Look {
        self.left.retain(|left| left.people != from.people);
        self.left.push(from);
        self.left.iter().copied().find(|left| left.people == to.people).unwrap_or(to)
    }

    /// A seed no look was drawn from before.
    fn draws(&mut self) -> u64 {
        if self.seed == 0 {
            self.seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |since| since.as_nanos() as u64);
        }
        self.seed = self.seed.wrapping_add(1);
        self.seed
    }

    /// Works it for a frame, written only as a key changes it: it is drawn
    /// anew each time it is written. Confirmed, the look is asked of the
    /// server, and is `said` to be the character's until the server
    /// answers, which fits a look by the rule this one was made by. A
    /// name asked for with it may be another's, so it stays open until
    /// the server answers ([`answer`]). Whether one was confirmed.
    pub fn work(creator: &mut ResMut<Creator>, keys: &mut Reader, strokes: &[Stroke], said: &mut ResMut<Said>, writer: &mut MessageWriter<Try>) -> bool {
        let Some(mut draft) = creator.draft else { return false };
        if creator.asked {
            if keys.pressed(KEYCODE_CLOSE, "Wait no longer to hear whether the name is another's") {
                creator.draft = None;
            }
            return false;
        }
        if !draft.confirming && creator.is_typing() && !strokes.is_empty() {
            let mut called = creator.called.clone();
            strokes.iter().for_each(|&stroke| called.typed(stroke));
            if called != creator.called {
                creator.called = called;
            }
        }
        let enter = |keys: &mut Reader, does: &'static str| keys.pressed(KeyCode::Enter, does) | keys.pressed(KeyCode::NumpadEnter, does);
        if draft.confirming {
            if keys.pressed(KEYCODE_CLOSE, "Go on choosing") {
                creator.draft = Some(Draft { confirming: false, ..draft });
                return false;
            }
            if !enter(keys, "Look like this") {
                return false;
            }
            let look = draft.look.fitted();
            if let Called::Typed(_) = creator.called {
                writer.write(Try { event: Event::SetLook { look, name: creator.name() } });
                creator.asked = true;
                return false;
            }
            writer.write(Try { event: Event::SetLook { look, name: None } });
            if let Some((_, looks, _)) = &mut said.0 {
                *looks = Some(look);
            }
            creator.draft = None;
            return true;
        }
        if keys.pressed(KEYCODE_CLOSE, "Leave the look as it was") {
            creator.draft = None;
            return false;
        }
        let was = draft;
        if enter(keys, "Take this look and name, once it is asked again") {
            draft.confirming = creator.name().is_some();
        }
        if keys.pressed(KeyCode::NumpadAdd, "Show the next page") {
            (draft.page, draft.row) = (draft.page.turned(1), 0);
        }
        if keys.pressed(KeyCode::NumpadSubtract, "Show the page before") {
            (draft.page, draft.row) = (draft.page.turned(Page::ALL.len() - 1), 0);
        }
        if keys.pressed(KeyCode::NumpadMultiply, "Draw a look at random") {
            draft.look = Look::drawn_as(draft.look.people, creator.draws());
        }
        let rows = draft.page.rows(draft.look.people);
        if let Some(&row) = rows.get(draft.row) {
            if keys.pressed(BELOW, "Choose the row below") {
                draft.row = (draft.row + 1) % rows.len();
            }
            if keys.pressed(ABOVE, "Choose the row above") {
                draft.row = (draft.row + rows.len() - 1) % rows.len();
            }
            draft.look = row.worked(draft.look, keys);
        }
        if draft.look.people != was.look.people {
            draft.look = creator.turned(was.look, draft.look);
        }
        // A people of fewer rows leaves the cursor on its last
        draft.row = draft.row.min(draft.page.rows(draft.look.people).len().saturating_sub(1));
        if draft != was {
            creator.draft = Some(draft);
        }
        false
    }
}

/// The keys that move about it, on the numpad as it lies.
const ABOVE: KeyCode = KeyCode::Numpad8;
const BELOW: KeyCode = KeyCode::Numpad2;
const BACK: KeyCode = KeyCode::Numpad4;
const ON: KeyCode = KeyCode::Numpad6;

/// The cap before row `at` of `rows`, with the cursor on `cursor`: the key
/// that leads to it, or on the cursor's own row the one that goes back in it.
fn leading(at: usize, cursor: usize, rows: usize) -> Option<Cap> {
    let (above, below) = ((cursor + rows - 1) % rows, (cursor + 1) % rows);
    if at == cursor {
        Some(crate::cap!(BACK))
    } else if at == below && (at > cursor || above != below) {
        Some(crate::cap!(BELOW))
    } else if at == above {
        Some(crate::cap!(ABOVE))
    } else {
        None
    }
}

/// Opens the creator, on the character screen, for a player the server
/// says has yet to choose a look or a name, once each time it says so.
pub fn ask(said: Res<Said>, stage: Res<State<super::Stage>>, mut creator: ResMut<Creator>) {
    if *stage.get() != super::Stage::CharacterSelect {
        if creator.is_open() {
            creator.draft = None;
        }
        return;
    }
    let Some((_, look, name)) = said.0.filter(|_| said.is_changed() && !creator.is_open()) else { return };
    if look.is_none() || name.is_none() {
        creator.open(look, name);
    }
}

/// Says a line in the voice being chosen, as its page is turned to and each
/// time it changes, never the one said last, and falls silent as the page
/// is left.
pub fn speak(creator: Res<Creator>, mut heard: Local<Option<(People, [i8; Trait::ALL.len()])>>, mut last: Local<Option<&'static str>>, mut voices: MessageWriter<Voiced>) {
    let look = creator.draft.filter(|draft| draft.page == Page::Voice).map(|draft| draft.look);
    let voice = look.map(|look| (look.people, look.voice));
    if voice == *heard {
        return;
    }
    *heard = voice;
    let Some(look) = look else {
        voices.write(Voiced::Hush { at: None });
        return;
    };
    let line = SPOKEN.into_iter().filter(|&line| Some(line) != *last).choose(&mut rand::rng()).expect("there are others to say");
    *last = Some(line);
    voices.write(Voiced::Say { at: None, look, line: line.to_owned(), mood: Mood::Plain });
}

/// Takes the server's answer to a name asked for: the character has it,
/// and the creator closes, or it is another's, and another is to be typed.
pub fn answer(mut reader: MessageReader<Do>, mut creator: ResMut<Creator>) {
    for Do { event } in reader.read() {
        match event {
            Event::Wearing { name: Some(_), .. } if creator.asked => {
                (creator.asked, creator.draft) = (false, None);
            }
            Event::NameTaken { name } if creator.asked => {
                (creator.asked, creator.taken) = (false, Some(*name));
                if let Some(draft) = &mut creator.draft {
                    draft.confirming = false;
                }
            }
            _ => {}
        }
    }
}

#[derive(Component)]
pub struct Screen;

#[derive(Component)]
pub struct Choices;

/// A picture in a cell, over the sign that stands in where it has none.
#[derive(Component)]
pub struct Pictured(Handle<Image>);

pub fn setup(mut commands: Commands) {
    commands
        .spawn((
            Screen,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: Val::Px(24.0),
                display: Display::None,
                ..default()
            },
            BackgroundColor(BACKDROP),
            GlobalZIndex(1800),
        ))
        .with_children(|screen| {
            screen.spawn((CloseupView, Node { width: Val::Px(FIGURE.x), height: Val::Px(FIGURE.y), flex_shrink: 0.0, ..default() }));
            screen.spawn((
                Choices,
                Node {
                    width: Val::Px(SIGN + 2.0 * CAP + STRIP + 2.0 * PADDING),
                    padding: UiRect::all(Val::Px(PADDING)),
                    flex_direction: FlexDirection::Column,
                    flex_shrink: 0.0,
                    row_gap: Val::Px(10.0),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(PANEL),
            ));
        });
}

/// Draws the creator as it changes, and takes it off the screen as it
/// closes.
pub fn draw(
    mut commands: Commands,
    creator: Res<Creator>,
    asset_server: Res<AssetServer>,
    mut screen: Query<&mut Node, With<Screen>>,
    choices: Query<Entity, With<Choices>>,
    // Held while it is open: one that is not there is asked for once
    mut pictures: Local<HashMap<String, Handle<Image>>>,
) {
    if !creator.is_changed() {
        return;
    }
    let (Ok(mut screen), Ok(choices)) = (screen.single_mut(), choices.single()) else { return };
    screen.display = if creator.is_open() { Display::Flex } else { Display::None };
    commands.entity(choices).despawn_related::<Children>();
    let Some(draft) = creator.draft else {
        pictures.clear();
        return;
    };
    let font: Handle<Font> = asset_server.load(FONT);
    let sign = |text: &str, size: f32, colour: Color| (Text::new(text), TextFont { font: font.clone().into(), font_size: FontSize::Px(size), ..default() }, TextColor(colour));
    let mut load = |path: String| pictures.entry(path.clone()).or_insert_with(|| asset_server.load(path)).clone();
    let rows = draft.page.rows(draft.look.people);
    let line = || Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), ..default() };
    commands.entity(choices).with_children(|panel| {
        // The name, and whether it may be the character's
        let typing = matches!(creator.called, Called::Typed(_)) && !draft.confirming;
        let (mark, colour) = match (creator.asked, creator.name(), creator.taken) {
            (true, ..) => (WAIT, PLAIN),
            (_, Some(_), _) => (YES, CHOSEN),
            (_, None, Some(taken)) if creator.called.name() == Some(taken) => (NO, REFUSED),
            _ => ("", FAINT),
        };
        panel
            .spawn((
                Node { height: Val::Px(ROW), padding: UiRect::horizontal(Val::Px(10.0)), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(4.0)), ..line() },
                BorderColor::all(if typing { CHOSEN } else { Color::NONE }),
                BackgroundColor(if typing { CELL_FILL } else { Color::NONE }),
            ))
            .with_children(|called| {
                called.spawn(sign(NAME, 20.0, PLAIN));
                let text = match &creator.called {
                    Called::Is(name) => name.to_string(),
                    Called::Typed(typed) if typing => format!("{typed}_"),
                    Called::Typed(typed) => typed.clone(),
                };
                called.spawn((Node { flex_grow: 1.0, ..default() }, sign(&text, 24.0, PICKED)));
                called.spawn(sign(mark, 22.0, colour));
            });
        // The pages, between the keys that turn them
        panel.spawn(Node { justify_content: JustifyContent::Center, height: Val::Px(34.0), ..line() }).with_children(|pages| {
            keycap(pages, crate::cap!(KeyCode::NumpadSubtract));
            for page in Page::ALL {
                let shown = page == draft.page;
                pages
                    .spawn((
                        Node { width: Val::Px(64.0), height: Val::Px(32.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border: UiRect::bottom(Val::Px(2.0)), ..default() },
                        BorderColor::all(if shown { CHOSEN } else { Color::NONE }),
                    ))
                    .with_children(|tab| {
                        tab.spawn(sign(page.sign(), 22.0, if shown { PICKED } else { FAINT }));
                    });
            }
            keycap(pages, crate::cap!(KeyCode::NumpadAdd));
        });
        panel.spawn(Node { flex_direction: FlexDirection::Column, min_height: Val::Px(ROWS as f32 * ROW), ..default() }).with_children(|list| {
            for (at, &row) in rows.iter().enumerate() {
                let cursor = at == draft.row && !draft.confirming;
                list.spawn((
                    Node { height: Val::Px(ROW), align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Px(4.0)), ..default() },
                    BackgroundColor(if cursor { CURSOR_ROW } else { Color::NONE }),
                ))
                .with_children(|line| {
                    line.spawn(Node { width: Val::Px(SIGN), justify_content: JustifyContent::Center, ..default() }).with_children(|label| {
                        label.spawn(sign(row.sign(), 20.0, if cursor { PICKED } else { PLAIN }));
                    });
                    let key = |line: &mut ChildSpawnerCommands, cap: Option<Cap>| {
                        line.spawn(Node { width: Val::Px(CAP), justify_content: JustifyContent::Center, ..default() }).with_children(|place| {
                            if let Some(cap) = cap.filter(|_| !draft.confirming) {
                                keycap(place, cap);
                            }
                        });
                    };
                    key(line, leading(at, draft.row, rows.len()));
                    match row {
                        row if row.slides() => slide(line, draft.look, row, &sign, &mut load),
                        _ => {
                            let (count, chosen) = (row.count(&draft.look), row.chosen(&draft.look));
                            // The things past the ninth are shown nine further on
                            let first = chosen / COLUMNS * COLUMNS;
                            line.spawn(Node { width: Val::Px(STRIP), column_gap: Val::Px(GAP), ..default() }).with_children(|strip| {
                                for place in first..count.min(first + COLUMNS) {
                                    cell(strip, row.shown(&draft.look, place), place == chosen, &sign, &mut load);
                                }
                            });
                        }
                    }
                    key(line, cursor.then_some(crate::cap!(ON)));
                });
            }
        });
        // What Enter and 0 do, and the look drawn at random
        panel.spawn(Node { justify_content: JustifyContent::SpaceBetween, height: Val::Px(36.0), ..line() }).with_children(|foot| {
            let mut key = |cap, text: &str, colour: Color| {
                foot.spawn((
                    Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(4.0)), ..line() },
                    BorderColor::all(if draft.confirming && text != DICE { colour } else { Color::NONE }),
                ))
                .with_children(|hint| {
                    keycap(hint, cap);
                    hint.spawn(sign(text, 22.0, colour));
                });
            };
            key(crate::cap!(KEYCODE_CLOSE), NO, if draft.confirming { PLAIN } else { FAINT });
            key(crate::cap!(KeyCode::NumpadMultiply), DICE, if draft.confirming { FAINT } else { PLAIN });
            key(crate::cap!(KeyCode::NumpadEnter), YES, if draft.confirming { PICKED } else { PLAIN });
        });
    });
}

/// A thing's cell under `strip`, marked where it is the one chosen.
fn cell<S: Bundle>(strip: &mut ChildSpawnerCommands, shown: Shown, chosen: bool, sign: &impl Fn(&str, f32, Color) -> S, load: &mut impl FnMut(String) -> Handle<Image>) {
    let fill = match shown {
        Shown::Colour([r, g, b]) => Color::linear_rgb(r, g, b),
        _ => CELL_FILL,
    };
    strip
        .spawn((
            Node {
                width: Val::Px(CELL),
                height: Val::Px(CELL),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(if chosen { 3.0 } else { 1.0 })),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(if chosen { CHOSEN } else { UNWORN }),
        ))
        .with_children(|cell| match shown {
            Shown::Picture(path, instead) => pictured(cell, load(path), sign(&instead, 18.0, PLAIN)),
            Shown::Sign(text) => {
                cell.spawn(sign(text, 20.0, FAINT));
            }
            Shown::Colour(_) => {}
        });
}

/// `picture` under `cell`, and `instead` where there turns out to be none
/// ([`fall_back`]).
fn pictured(cell: &mut ChildSpawnerCommands, picture: Handle<Image>, instead: impl Bundle) {
    cell.spawn((
        Pictured(picture.clone()),
        ImageNode::new(picture),
        Node { width: Val::Px(CELL - 6.0), height: Val::Px(CELL - 6.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
    ))
    .with_children(|cell| {
        cell.spawn((instead, Visibility::Hidden));
    });
}

/// The slider `row` is, under `line`: its two ends, and between them a mark
/// to each step, the one it stands at lit.
fn slide<S: Bundle>(line: &mut ChildSpawnerCommands, look: Look, row: Row, sign: &impl Fn(&str, f32, Color) -> S, load: &mut impl FnMut(String) -> Handle<Image>) {
    let [low, high] = row.ends(&look);
    line.spawn(Node { width: Val::Px(STRIP), align_items: AlignItems::Center, justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|line| {
        cell(line, low, false, sign, load);
        line.spawn(Node { flex_grow: 1.0, margin: UiRect::horizontal(Val::Px(8.0)), align_items: AlignItems::Center, justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|marks| {
            crate::systems::slider::marks(marks, row.count(&look), row.chosen(&look), Some(STEPS as usize));
        });
        cell(line, high, false, sign, load);
    });
}

/// Shows the sign under each picture the assets turn out not to have.
pub fn fall_back(asset_server: Res<AssetServer>, pictures: Query<(&Pictured, &Children)>, mut signs: Query<&mut Visibility>) {
    for (picture, signs_under) in &pictures {
        let missing = matches!(asset_server.get_load_state(&picture.0), Some(LoadState::Failed(_)));
        for &under in signs_under {
            if let Ok(mut visibility) = signs.get_mut(under) {
                visibility.set_if_neq(if missing { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is typed is a name as soon as it can be one, and never what no
    /// name could be.
    #[test]
    fn what_is_typed_becomes_a_name() {
        let typed = |text: &str| {
            let mut called = Called::default();
            text.chars().for_each(|letter| called.typed(if letter == '<' { Stroke::Erase } else { Stroke::Letter(letter) }));
            called
        };
        assert_eq!(typed("r").name(), None);
        assert_eq!(typed("rEEd"), Called::Typed("Reed".into()));
        assert_eq!(typed("re3 e-dж"), Called::Typed("Reed".into()), "what is no letter of its alphabet is not typed");
        assert_eq!(typed("re<<ж"), Called::Typed("Ж".into()), "emptied, it may be of another");
        assert_eq!(typed("<<"), Called::default());
        for text in ["reed", "abcdefghijklmnopqrstuvwxyz", "щщ"] {
            assert!(typed(text).name().is_some(), "{text}");
        }
    }

    /// Everything on offer can be chosen, is then what the look has, and
    /// makes a look the people may have.
    #[test]
    fn whatever_is_offered_can_be_chosen() {
        for people in People::all() {
            for page in Page::ALL {
                for row in page.rows(people) {
                    let look = Look::plain(people);
                    for place in 0..row.count(&look) {
                        let chose = row.choose(look, place);
                        assert_eq!(row.chosen(&chose), place, "{row:?}");
                        assert_eq!(chose, chose.fitted(), "{row:?}");
                        row.shown(&look, place);
                    }
                    assert_eq!(row.choose(look, row.count(&look)), look, "past the last is nothing");
                }
            }
        }
    }

    /// Going on along a row comes to everything in it and round to where it
    /// began, and going back undoes it; a slider stops at its ends.
    #[test]
    fn a_row_goes_round_and_a_slider_stops() {
        for people in People::all() {
            for row in Page::ALL.into_iter().flat_map(|page| page.rows(people)).filter(|&row| row != Row::People) {
                let look = Look::plain(people);
                let count = row.count(&look);
                if row.slides() {
                    let last = (0..count).fold(look, |look, _| row.moved(look, 1));
                    assert_eq!(row.chosen(&last), count - 1, "{row:?}");
                    assert_eq!(row.chosen(&(0..count).fold(last, |look, _| row.moved(look, -1))), 0, "{row:?}");
                    continue;
                }
                let mut met = vec![look];
                for _ in 1..count {
                    let next = row.moved(met[met.len() - 1], 1);
                    assert_eq!(row.moved(next, -1), met[met.len() - 1], "{row:?}");
                    assert!(!met.contains(&next), "{row:?}");
                    met.push(next);
                }
                assert_eq!(row.moved(met[count - 1], 1), look, "{row:?}");
            }
        }
    }

    /// Each row's cap is the key that does lead to it.
    #[test]
    fn a_row_is_led_to_by_the_key_before_it() {
        for rows in 1..5 {
            for cursor in 0..rows {
                for at in 0..rows {
                    let key = leading(at, cursor, rows).map(Cap::key);
                    let led = match key {
                        Some(ABOVE) => (cursor + rows - 1) % rows,
                        Some(BELOW) => (cursor + 1) % rows,
                        Some(_) => cursor,
                        None => continue,
                    };
                    assert_eq!(led, at, "{key:?} from {cursor} of {rows}");
                }
                assert!(rows < 2 || (0..rows).any(|at| at != cursor && leading(at, cursor, rows).is_some()));
            }
        }
    }

    /// Turned to every other people and changed there, a look comes back as
    /// it was left, with nothing of theirs.
    #[test]
    fn a_people_turned_back_to_is_as_it_was_left() {
        let mut creator = Creator::default();
        for (seed, own) in People::all().enumerate() {
            let left = Look::drawn_as(own, seed as u64);
            creator.open(Some(left), None);
            let mut look = left;
            for other in People::all().filter(|&other| other != own) {
                creator.turned(look, look.as_one_of(other));
                look = Look::drawn_as(other, 40);
            }
            assert_eq!(creator.turned(look, look.as_one_of(own)), left);
        }
    }

    /// Between its pages the creator offers everything a look is.
    #[test]
    fn every_slider_is_on_a_page() {
        for people in People::all() {
            let rows: Vec<Row> = Page::ALL.into_iter().flat_map(|page| page.rows(people)).collect();
            for at in 0..people.declared().sliders.len() {
                assert_eq!(rows.iter().filter(|&&row| row == Row::Slide(at)).count(), 1);
            }
            for at in 0..Trait::ALL.len() {
                assert_eq!(rows.iter().filter(|&&row| row == Row::Voice(at)).count(), 1);
            }
        }
    }

    /// A voice is heard as its page comes and as it changes, and not over
    /// and over between, nor once the page is left.
    #[test]
    fn a_voice_is_heard_as_it_is_chosen() {
        let mut app = App::new();
        app.init_resource::<Creator>().add_message::<Voiced>().add_systems(Update, speak);
        let mut work = |to: &dyn Fn(&mut Draft)| {
            to(app.world_mut().resource_mut::<Creator>().draft.get_or_insert(Draft { look: Look::default(), page: Page::Body, row: 0, confirming: false }));
            app.update();
            app.world_mut().resource_mut::<Messages<Voiced>>().drain().collect::<Vec<_>>()
        };
        assert!(work(&|_| {}).is_empty());
        assert!(matches!(&work(&|draft| draft.page = Page::Voice)[..], [Voiced::Say { at: None, .. }]));
        assert!(work(&|_| {}).is_empty());
        let mut last = String::new();
        for step in (-STEPS..=STEPS).filter(|&step| step != 0) {
            let said = work(&|draft| draft.look.voice[0] = step);
            let [Voiced::Say { look, line, .. }] = &said[..] else { panic!("{said:?}") };
            assert!(look.voice[0] == step && *line != last, "{line}");
            last.clone_from(line);
        }
        assert_eq!(work(&|draft| draft.page = Page::Body), [Voiced::Hush { at: None }]);
    }

    #[test]
    fn the_pages_go_round() {
        let mut page = Page::default();
        for _ in Page::ALL {
            assert_eq!(page.turned(1).turned(Page::ALL.len() - 1), page);
            page = page.turned(1);
        }
        assert_eq!(page, Page::default());
    }
}
