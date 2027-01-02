//! The numbers an admin may change without a build. They are rows of the
//! store's `setting` table, each by its number, and are changed there by
//! the admin console (`crates/console`), with or without a server
//! running. The server, which the console starts and stops, reads them
//! as it starts and hears of each change.
//!
//! A setting is hot or cold ([`Setting::hot`]). A hot one is read from
//! `common_bevy::settings::Settings` each time it is used, so a change
//! holds within a frame of being made, on the server and on every
//! client. A cold one is read once, as the server starts: a change waits
//! for the next start. A setting may be hot only where nothing built
//! from it is kept around, or what was built and what is built next
//! disagree. A wait that may be long is kept as the moment it began, so a
//! change to its length holds for the one under way.
//!
//! Every setting is one row of the table below, and has one place on the
//! console: under its subject, and folded away there where it is
//! `advanced`, one an admin seldom has a reason to change.

use serde::{Deserialize, Serialize};

/// What a setting is about. The console lays a panel to each, in this
/// order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    /// How everything that moves gets about, on foot and off it
    Travel,
    /// What the islands are drawn by: a change is another world, under whatever was built
    /// on the last
    Islands,
    /// What a player's character carries and recovers, and what its levels take
    Characters,
    Gathering,
    /// What creatures leave, and how long it lies
    Loot,
    Dens,
    Hubs,
    /// Where every player's camera stands
    Camera,
    /// The server itself: what it takes on and how it keeps up
    Server,
}

impl Subject {
    pub const ALL: [Subject; 9] = [Subject::Travel, Subject::Islands, Subject::Characters, Subject::Gathering, Subject::Loot, Subject::Dens, Subject::Hubs, Subject::Camera, Subject::Server];

    pub fn name(self) -> &'static str {
        match self {
            Subject::Travel => "Travel",
            Subject::Islands => "Islands",
            Subject::Characters => "Characters",
            Subject::Gathering => "Gathering",
            Subject::Loot => "Loot",
            Subject::Dens => "Dens",
            Subject::Hubs => "Hubs",
            Subject::Camera => "Camera",
            Subject::Server => "Server",
        }
    }
}

/// What a setting's number counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// So many of what it names
    Of(&'static str),
    /// Hundredths of what the setting is measured against
    Percent,
    /// A length of time, each one `ms` milliseconds
    Time { name: &'static str, ms: u64 },
    /// Nothing: off at 0, on at 1
    Switch,
}

const MILLIS: Unit = Unit::Time { name: "ms", ms: 1 };
const SECONDS: Unit = Unit::Time { name: "seconds", ms: 1000 };
const MINUTES: Unit = Unit::Time { name: "minutes", ms: 60 * 1000 };

impl Unit {
    pub fn name(self) -> &'static str {
        match self {
            Unit::Of(name) | Unit::Time { name, .. } => name,
            Unit::Percent => "%",
            Unit::Switch => "",
        }
    }
}

/// What is declared of a setting.
struct Row {
    /// The number the store keeps it by: given once and never again, so a
    /// rename or a new order keeps it. 3, 7 and 31 are given, to rows a store
    /// may still hold: the haste in whole times, a level's length in hours
    /// and its breadth in tiles.
    id: i32,
    subject: Subject,
    /// Whether the console folds it away under its subject
    advanced: bool,
    /// Whether a change holds at once, for the server and every client.
    /// Otherwise it holds from the server's next start.
    hot: bool,
    name: &'static str,
    unit: Unit,
    /// What it is where no admin has changed it
    default: i32,
    /// The least and the most it may be
    range: (i32, i32),
    /// What it does, in a line
    says: &'static str,
}

/// The table of settings: each one's name in code, and its row.
macro_rules! settings {
    ($($(#[$doc:meta])* $setting:ident = $row:expr,)*) => {
        /// One number an admin may change.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum Setting { $($(#[$doc])* $setting,)* }

        impl Setting {
            /// Every setting, in the order a `Settings` holds them and the
            /// admin console lists them.
            pub const ALL: [Setting; [$(Setting::$setting),*].len()] = [$(Setting::$setting),*];

            fn row(self) -> Row {
                match self { $(Setting::$setting => $row,)* }
            }
        }
    };
}

settings! {
    /// The share of its own speed a glide carries an actor ahead at,
    /// whatever its keys and whatever slows it on the ground. The least this
    /// is and the most [`Setting::GlideSink`] is together sink no steeper than
    /// what land that is only glided to is to be laid by (`world::island::FLIGHT`).
    GlidePace = Row {
        id: 10, subject: Subject::Travel, advanced: false, hot: true, name: "Glide Speed", unit: Unit::Percent, default: 150, range: (140, 500),
        says: "How fast a glider flies, against its bearer's run",
    },
    /// How fast a glide sinks, in hundredths of a level a second: one
    /// rate, so a glide sliced any way sinks the same. Never none, or a
    /// glider would hover, nor more than keeps to that slope at the
    /// least [`Setting::GlidePace`].
    GlideSink = Row {
        id: 11, subject: Subject::Travel, advanced: false, hot: true, name: "Glide Sink", unit: Unit::Percent, default: 175, range: (10, 180),
        says: "How much of a level a glider sinks each second",
    },
    /// The share of its turn a glider keeps: under whole, it steers a
    /// wider circle than its bearer walks.
    GlideTurn = Row {
        id: 12, subject: Subject::Travel, advanced: true, hot: true, name: "Glide Turn", unit: Unit::Percent, default: 35, range: (10, 300),
        says: "How fast a glider turns, against its bearer on foot",
    },
    /// The share of its speed a mounted actor moves at, its horse's run
    /// against its own.
    MountedPace = Row {
        id: 13, subject: Subject::Travel, advanced: false, hot: true, name: "Horse Speed", unit: Unit::Percent, default: 200, range: (50, 500),
        says: "How fast a horse runs, against its rider on foot",
    },
    /// The share of its turn a mounted actor keeps: under whole, it rides
    /// a wider circle than it walks.
    MountedTurn = Row {
        id: 14, subject: Subject::Travel, advanced: true, hot: true, name: "Horse Turn", unit: Unit::Percent, default: 60, range: (10, 300),
        says: "How fast a horse turns, against its rider on foot",
    },
    /// The speed a skier gains in a second down the steepest ground that is
    /// walked, a share of its run; a gentler slope gives its part of it.
    SkiPull = Row {
        id: 64, subject: Subject::Travel, advanced: false, hot: true, name: "Ski Pull", unit: Unit::Percent, default: 120, range: (10, 500),
        says: "How much of a run a skier gains each second down the steepest slope",
    },
    /// The speed snow takes of a skier in a second, a share of its run.
    SkiDrag = Row {
        id: 65, subject: Subject::Travel, advanced: true, hot: true, name: "Ski Drag", unit: Unit::Percent, default: 18, range: (0, 200),
        says: "How much of a run a skier loses each second to the snow",
    },
    /// The speed the air holds a skier to on the steepest slope.
    SkiTop = Row {
        id: 66, subject: Subject::Travel, advanced: false, hot: true, name: "Ski Top Speed", unit: Unit::Percent, default: 330, range: (50, 500),
        says: "How fast a skier goes at the most, against its run on foot",
    },
    /// The speed a skier skates up to on the flat.
    SkiPush = Row {
        id: 67, subject: Subject::Travel, advanced: true, hot: true, name: "Skating Speed", unit: Unit::Percent, default: 80, range: (10, 300),
        says: "How fast a skier pushes itself along the flat, against its run on foot",
    },
    /// The share of its turn a skier keeps.
    SkiTurn = Row {
        id: 69, subject: Subject::Travel, advanced: true, hot: true, name: "Ski Turn", unit: Unit::Percent, default: 100, range: (10, 300),
        says: "How fast a skier turns, against itself on foot",
    },
    /// The share of its speed a skier loses for each bearing it turns.
    SkiCarve = Row {
        id: 68, subject: Subject::Travel, advanced: true, hot: true, name: "Ski Carve", unit: Unit::Percent, default: 3, range: (0, 50),
        says: "How much of its speed a skier loses for each step of a turn",
    },
    /// The share of its blow on the ground that a landing takes of a skier's
    /// speed, over what the slope makes of the fall.
    SkiJar = Row {
        id: 70, subject: Subject::Travel, advanced: true, hot: true, name: "Ski Landing", unit: Unit::Percent, default: 20, range: (0, 100),
        says: "How much of the blow a skier lands with is taken off its speed",
    },
    /// The most a ramp adds to how high a skier jumps off it. Never so much that
    /// the jump would come against a roof (`grid::HEADROOM`), which it knows
    /// nothing of.
    SkiRamp = Row {
        id: 71, subject: Subject::Travel, advanced: true, hot: true, name: "Ski Ramp", unit: Unit::Percent, default: 55, range: (0, 75),
        says: "How much higher a skier jumps off a ramp at the most",
    },
    /// How long after the ground is gone from under a skier unasked a jump is
    /// still in time.
    SkiLate = Row {
        id: 72, subject: Subject::Travel, advanced: true, hot: true, name: "Ski Late Jump", unit: MILLIS, default: 200, range: (0, 250),
        says: "How long after flying off an edge a skier may still jump",
    },
    /// The levels a player falls unhurt: over what a jump, a throw's wall or a
    /// skier's flight down a slope comes to.
    SafeFall = Row {
        id: 73, subject: Subject::Travel, advanced: false, hot: true, name: "Safe Fall", unit: Unit::Of("levels"), default: 8, range: (0, 200),
        says: "How far a player falls without being hurt",
    },
    /// The levels of a fall that takes the whole of a player's health. One
    /// halfway to it from [`Setting::SafeFall`] takes half, and lasts as long
    /// as a hit keeps a player off its second mount
    /// (`movement::shakes`).
    DeadlyFall = Row {
        id: 74, subject: Subject::Travel, advanced: false, hot: true, name: "Deadly Fall", unit: Unit::Of("levels"), default: 40, range: (1, 500),
        says: "How far a fall kills; one that takes half times a hit's remount wait",
    },
    /// A swimmer's pace, as a share of its pace on land: water deep enough
    /// to float it is a crossing, never a road.
    SwimPace = Row {
        id: 15, subject: Subject::Travel, advanced: true, hot: true, name: "Swim Speed", unit: Unit::Percent, default: 40, range: (5, 200),
        says: "How fast a swimmer goes, against its run",
    },
    /// The share of its speed an actor held to a walk keeps, overburdened
    /// or strolling. As built it is slow enough that its gait plays the
    /// walk, which the actors' walk stride sets.
    BurdenedPace = Row {
        id: 16, subject: Subject::Travel, advanced: true, hot: true, name: "Walking Speed", unit: Unit::Percent, default: 20, range: (5, 100),
        says: "How fast the overburdened and a creature strolling go",
    },
    /// How long a body on two legs crouches before a jump leaves the
    /// ground.
    JumpCrouch = Row {
        id: 45, subject: Subject::Travel, advanced: true, hot: true, name: "Jump Crouch", unit: MILLIS, default: 100, range: (0, 500),
        says: "How long a jump on two legs winds up on the ground",
    },
    /// How long a body on four legs, a horse with its rider among them,
    /// gathers before a jump leaves the ground.
    JumpGather = Row {
        id: 46, subject: Subject::Travel, advanced: true, hot: true, name: "Horse Jump Crouch", unit: MILLIS, default: 200, range: (0, 500),
        says: "How long a horse's jump, or a beast's, winds up on the ground",
    },
    /// The share of its pace a body on two legs keeps through
    /// [`Setting::JumpCrouch`]: a foot planted to push off passes under it
    /// no faster than a leg is long.
    JumpCrouchPace = Row {
        id: 47, subject: Subject::Travel, advanced: true, hot: true, name: "Jump Crouch Speed", unit: Unit::Percent, default: 40, range: (0, 100),
        says: "How fast one on two legs goes as its jump winds up, against its run",
    },
    /// The share of its pace a body on four legs keeps through
    /// [`Setting::JumpGather`]: its forefeet are planted while its hind
    /// come under it.
    JumpGatherPace = Row {
        id: 48, subject: Subject::Travel, advanced: true, hot: true, name: "Horse Crouch Speed", unit: Unit::Percent, default: 40, range: (0, 100),
        says: "How fast a horse or a beast goes as its jump winds up, against its run",
    },
    /// How fast a player steps to a side of what it faces, against its run.
    SidePace = Row {
        id: 49, subject: Subject::Travel, advanced: true, hot: true, name: "Sidestep Speed", unit: Unit::Percent, default: 60, range: (10, 100),
        says: "How fast a player goes sideways, facing ahead, against its run",
    },
    /// How fast one that backs away turns, as a share of the turn it has
    /// otherwise: a hairpin is made backing out of it.
    BackTurn = Row {
        id: 55, subject: Subject::Travel, advanced: true, hot: true, name: "Backing Turn", unit: Unit::Percent, default: 200, range: (100, 500),
        says: "How fast one backing away turns, against its own turn",
    },
    /// How long a dash carries a player.
    DashTime = Row {
        id: 50, subject: Subject::Travel, advanced: true, hot: true, name: "Dash Time", unit: MILLIS, default: 250, range: (50, 1000),
        says: "How long a dash lasts",
    },
    /// How fast a dash carries a player, whichever way it goes, as a share
    /// of its run. The most is what a walk may cross in one sub-step
    /// (`movement::PHYSICS_TIMESTEP_MS`).
    DashPace = Row {
        id: 51, subject: Subject::Travel, advanced: false, hot: true, name: "Dash Speed", unit: Unit::Percent, default: 300, range: (100, 500),
        says: "How fast a dash goes, against its player's run",
    },
    /// The endurance a dash spends.
    DashCost = Row {
        id: 52, subject: Subject::Travel, advanced: false, hot: true, name: "Dash Cost", unit: Unit::Of("points"), default: 40, range: (0, 100),
        says: "The endurance a dash spends",
    },
    /// How fast the sprint a dash runs on into carries a player, whichever
    /// way it goes, as a share of its pace that way.
    SprintPace = Row {
        id: 56, subject: Subject::Travel, advanced: false, hot: true, name: "Sprint Speed", unit: Unit::Percent, default: 125, range: (100, 300),
        says: "How fast a player goes on from a dash, against its run",
    },
    /// How far the top of a wall is to walk to from its foot, at the least,
    /// for a bouncer to stand there: the less, the more of them. A part of
    /// what an island is solved from (`crate::throw::Bounds`), which a client
    /// is sent with its cloud, and the world is drawn as the server starts.
    BouncerWalk = Row {
        id: 57, subject: Subject::Travel, advanced: false, hot: false, name: "Bouncer Walk", unit: Unit::Of("tiles"), default: crate::throw::Bounds::BUILT.far as i32, range: (100, 5000),
        says: "How far the walk round a wall is for a bouncer up it",
    },
    /// The most levels a bouncer throws a player up, sent and drawn as
    /// [`Setting::BouncerWalk`] is. It says which ways give way to one, and so
    /// what the ground is.
    BouncerHeight = Row {
        id: 58, subject: Subject::Travel, advanced: false, hot: false, name: "Bouncer Height", unit: Unit::Of("levels"), default: crate::throw::Bounds::BUILT.high as i32, range: (5, crate::throw::MOST as i32),
        says: "How high a bouncer throws at the most",
    },
    /// A walker's pace through a tile one slot short of full, as a share
    /// of its own: the slowest it goes before the last refuses it.
    ThicketPace = Row {
        id: 17, subject: Subject::Travel, advanced: true, hot: true, name: "Thicket Speed", unit: Unit::Percent, default: 50, range: (5, 100),
        says: "How fast the fullest tile that can be entered is crossed",
    },
    /// How many landings an island is given, against what its character has. With the
    /// rest of its subject it is what the clouds are drawn and parted by
    /// (`crate::shaping::Shaping`), which a client is sent with each.
    IslandLandings = Row {
        id: 59, subject: Subject::Islands, advanced: false, hot: false, name: "Landings", unit: Unit::Percent, default: crate::shaping::Shaping::BUILT.landings as i32, range: (50, 400),
        says: "How many landings are drawn",
    },
    /// How many of an ordinary island's landings are drawn beside another, in the plan
    /// alone: how high each stands is its own.
    IslandCrowding = Row {
        id: 60, subject: Subject::Islands, advanced: false, hot: false, name: "Crowding", unit: Unit::Percent, default: crate::shaping::Shaping::BUILT.crowding as i32, range: (0, 95),
        says: "How many landings are drawn in clusters",
    },
    /// How high everything on an island stands, over what its character and its biome
    /// have it at.
    IslandHeight = Row {
        id: 61, subject: Subject::Islands, advanced: false, hot: false, name: "Height", unit: Unit::Percent, default: crate::shaping::Shaping::BUILT.height as i32, range: (25, 300),
        says: "How tall islands stand, by their biome",
    },
    /// How far under the ground over it a landing lies to be a room in the rock. The
    /// least is a headroom, the rock over that and a little of a vault.
    CavernRock = Row {
        id: 62, subject: Subject::Islands, advanced: false, hot: false, name: "Rock over a Cavern", unit: Unit::Of("levels"), default: crate::shaping::Shaping::BUILT.rock as i32, range: (12, 60),
        says: "How deep a landing lies to be a cavern",
    },
    /// Health an actor out of combat regains each second.
    RestingHealth = Row {
        id: 18, subject: Subject::Characters, advanced: false, hot: true, name: "Rest", unit: Unit::Of("health"), default: 5, range: (0, 1000),
        says: "How much health is regained each second out of combat",
    },
    /// The experience the level after a player's own takes, for each time its level
    /// is in its level's square (`common_bevy::components::Experience`): what sets
    /// how long every level is.
    LevelExperience = Row {
        id: 81, subject: Subject::Characters, advanced: false, hot: true, name: "Experience a Level", unit: Unit::Of("points"), default: 250, range: (1, 100_000),
        says: "How much experience the next level takes, times the level squared",
    },
    /// How many levels under a player's own a creature may be and its death still
    /// pay that player experience. At the least that the largest herd of a
    /// player's own country stands under it, or hunting there would pay nothing.
    ExperienceBelow = Row {
        id: 85, subject: Subject::Characters, advanced: false, hot: true, name: "Experience Below", unit: Unit::Of("levels"), default: 8, range: (0, 255),
        says: "How far under a player's level a creature still gives experience",
    },
    /// How many levels over a player's own a creature may be and its death still
    /// pay that player experience, so no one is carried up by another's fights.
    ExperienceAbove = Row {
        id: 86, subject: Subject::Characters, advanced: false, hot: true, name: "Experience Above", unit: Unit::Of("levels"), default: 5, range: (0, 255),
        says: "How far over a player's level a creature still gives experience",
    },
    /// The level a player's character is made at.
    FirstLevel = Row {
        id: 82, subject: Subject::Characters, advanced: false, hot: true, name: "First Level", unit: Unit::Of("level"), default: 1, range: (1, crate::level::CAP as i32),
        says: "The level a new character begins at",
    },
    /// How long a player lies dead before it stands again.
    RespawnWait = Row {
        id: 19, subject: Subject::Characters, advanced: false, hot: true, name: "Respawn", unit: SECONDS, default: 5, range: (0, 600),
        says: "How long a player lies dead before it stands again",
    },
    /// Past this weight a player is overburdened and slows to a walk.
    BurdenLimit = Row {
        id: 20, subject: Subject::Characters, advanced: true, hot: true, name: "Burden Limit", unit: Unit::Of("weight"), default: 60, range: (1, 10_000),
        says: "How much a player carries before it slows to a walk",
    },
    /// Past this weight a player picks up nothing more.
    CarryLimit = Row {
        id: 21, subject: Subject::Characters, advanced: true, hot: true, name: "Carry Limit", unit: Unit::Of("weight"), default: 100, range: (1, 10_000),
        says: "How much a player can carry at all",
    },
    /// How long the work of a gather takes, and of a build by hand.
    WorkTime = Row {
        id: 22, subject: Subject::Gathering, advanced: false, hot: true, name: "Work Time", unit: MILLIS, default: 7500, range: (250, 120_000),
        says: "How long one gather takes, and one build by hand",
    },
    /// How much one felled tree gives.
    TreeYield = Row {
        id: 23, subject: Subject::Gathering, advanced: true, hot: true, name: "Tree", unit: Unit::Of("wood"), default: 4, range: (1, 100),
        says: "How much felling a tree gives",
    },
    /// How much one stump gives, the second gather of its tree.
    StumpYield = Row {
        id: 24, subject: Subject::Gathering, advanced: true, hot: true, name: "Stump", unit: Unit::Of("wood"), default: 2, range: (1, 100),
        says: "How much taking up the stump it leaves gives",
    },
    /// How much one mined boulder gives.
    BoulderYield = Row {
        id: 25, subject: Subject::Gathering, advanced: true, hot: true, name: "Boulder", unit: Unit::Of("stone"), default: 3, range: (1, 100),
        says: "How much mining a boulder gives",
    },
    /// How much one stand of reeds gives.
    ReedYield = Row {
        id: 26, subject: Subject::Gathering, advanced: true, hot: true, name: "Reeds", unit: Unit::Of("fibre"), default: 2, range: (1, 100),
        says: "How much cutting a stand of reeds gives",
    },
    /// The chance a creature that a player fought leaves a piece of equipment.
    LootChance = Row {
        id: 75, subject: Subject::Loot, advanced: false, hot: true, name: "Equipment", unit: Unit::Percent, default: 5, range: (0, 100),
        says: "How often a creature leaves a piece of equipment",
    },
    /// How many pieces a nest leaves, shared among those who broke it.
    NestLoot = Row {
        id: 76, subject: Subject::Loot, advanced: false, hot: true, name: "Nest Equipment", unit: Unit::Of("pieces"), default: 1, range: (0, 20),
        says: "How many pieces of equipment a broken nest leaves",
    },
    /// The chance that a piece gives a stat, and one more than it does, asked again
    /// for each it comes to give.
    LootFine = Row {
        id: 77, subject: Subject::Loot, advanced: false, hot: true, name: "Another Stat", unit: Unit::Percent, default: 30, range: (0, 100),
        says: "How often a piece has a stat, and then one more, and so on",
    },
    /// The chance a piece is in the cut its island has for its own, and not in
    /// the common one.
    LootCut = Row {
        id: 80, subject: Subject::Loot, advanced: false, hot: true, name: "The Island's Cut", unit: Unit::Percent, default: 25, range: (0, 100),
        says: "How often a piece is in its island's own cut, not the common one",
    },
    /// How long what a creature left is kept for the player it fell to.
    LootKept = Row {
        id: 78, subject: Subject::Loot, advanced: true, hot: true, name: "Kept for its Player", unit: SECONDS, default: 60, range: (0, 3600),
        says: "How long only the player it fell to may take it",
    },
    /// How long anything lies on the ground, on the calendar, before it is gone.
    PileLasts = Row {
        id: 79, subject: Subject::Loot, advanced: false, hot: true, name: "Left Lying", unit: MINUTES, default: 720, range: (1, 30 * 24 * 60),
        says: "How long anything left on the ground lies there",
    },
    /// The components a piece's next level takes, against the level it comes to:
    /// whole, as many as a common piece of that level gives.
    UpgradeLevel = Row {
        id: 87, subject: Subject::Loot, advanced: true, hot: true, name: "Raise a Level", unit: Unit::Percent, default: 100, range: (1, 10_000),
        says: "The components a piece's next level takes, against that level",
    },
    /// The components a piece's second stat takes, to each level of the piece. Each
    /// stat after it takes more, or the best is as soon had as the good.
    UpgradeSecond = Row {
        id: 88, subject: Subject::Loot, advanced: true, hot: true, name: "Second Stat", unit: Unit::Of("a level"), default: 20, range: (1, 10_000),
        says: "The components a piece's second stat takes, to each of its levels",
    },
    /// As [`Setting::UpgradeSecond`], of the third.
    UpgradeThird = Row {
        id: 89, subject: Subject::Loot, advanced: true, hot: true, name: "Third Stat", unit: Unit::Of("a level"), default: 60, range: (1, 10_000),
        says: "The components a piece's third stat takes, to each of its levels",
    },
    /// As [`Setting::UpgradeSecond`], of the fourth and last.
    UpgradeFourth = Row {
        id: 90, subject: Subject::Loot, advanced: true, hot: true, name: "Fourth Stat", unit: Unit::Of("a level"), default: 200, range: (1, 10_000),
        says: "The components a piece's fourth stat takes, to each of its levels",
    },
    /// How far off a den is pinned on the compass, in tiles. A client is
    /// told of none past the far ground's reach, some 2,500.
    DenSight = Row {
        id: 2, subject: Subject::Dens, advanced: false, hot: true, name: "Den Sight", unit: Unit::Of("tiles"), default: 1080, range: (0, 2500),
        says: "How far away the compass pins a den",
    },
    /// How many dens stand on the compass at once: the nearest of those
    /// the server has told of.
    DensShown = Row {
        id: 1, subject: Subject::Dens, advanced: false, hot: true, name: "Dens on the Compass", unit: Unit::Of("dens"), default: 10, range: (0, 50),
        says: "How many dens the compass pins, nearest first",
    },
    /// How long a standing nest takes to bring back one of its pack's
    /// dead.
    PackReturn = Row {
        id: 27, subject: Subject::Dens, advanced: false, hot: true, name: "Creature Return", unit: SECONDS, default: 20, range: (1, 3600),
        says: "How long a nest takes to bring back one of its dead",
    },
    /// How long a broken nest lies before creatures of its kind come to raise
    /// it, on the calendar.
    NestReturn = Row {
        id: 28, subject: Subject::Dens, advanced: false, hot: true, name: "Nest Return", unit: MINUTES, default: 60, range: (1, 7 * 24 * 60),
        says: "How long a broken nest lies before its kind comes to raise it",
    },
    /// How long a herd grazes at a landing, in the day, before it moves on,
    /// and how long the ground its ways are found on may go unread.
    HerdStretch = Row {
        id: 43, subject: Subject::Dens, advanced: true, hot: true, name: "Herd Stretch", unit: MINUTES, default: 30, range: (5, 160),
        says: "How long a herd grazes at a landing before it moves on",
    },
    /// How long after a herd is killed those it draws set out, for the ground
    /// it fell on among other.
    HerdReturn = Row {
        id: 63, subject: Subject::Dens, advanced: false, hot: true, name: "Herd Return", unit: SECONDS, default: 120, range: (0, 3600),
        says: "How long ground lies empty before the herds a kill draws set out",
    },
    /// How long an engagement stands with no client watching it.
    PackUnwatched = Row {
        id: 30, subject: Subject::Dens, advanced: true, hot: true, name: "Unwatched Pack", unit: SECONDS, default: 30, range: (5, 3600),
        says: "How long a pack stays out with no player near",
    },
    /// Whether materials are provided, 1, or gathered, 0: a build by hand
    /// is given exactly what it takes as it is asked for, and a camp what
    /// its hub's plans still lack as it is hailed or given a plan.
    FreeMaterials = Row {
        id: 6, subject: Subject::Hubs, advanced: false, hot: true, name: "Free Materials", unit: Unit::Switch, default: 0, range: (0, 1),
        says: "Disable material requirements for hubs",
    },
    /// How many tenths as fast settlers come and work: 10 is as fast as
    /// the game is made, 5 half as fast, 1000 a hundred times.
    SettlerHaste = Row {
        id: 9, subject: Subject::Hubs, advanced: false, hot: true, name: "Settler Haste", unit: Unit::Of("tenths"), default: 10, range: (1, 1000),
        says: "How fast settlers arrive and work",
    },
    /// How many players every hearth counts as at home besides those
    /// who are.
    HearthPlayers = Row {
        id: 4, subject: Subject::Hubs, advanced: false, hot: true, name: "Players per Hearth", unit: Unit::Of("players"), default: 0, range: (0, 1000),
        says: "Extra players counted as at home at every hearth",
    },
    /// How many minutes of the calendar the country takes to give way a
    /// level to a hub.
    LevelMinutes = Row {
        id: 8, subject: Subject::Hubs, advanced: false, hot: true, name: "Minutes a Level", unit: MINUTES, default: 24 * 60, range: (1, 7 * 24 * 60),
        says: "How long the country takes to give way a level to a hub",
    },
    /// The level of the country where the haven's continent ends
    /// (`common_bevy::hubs::HOME`), where no hub pushes it back.
    HomeLevels = Row {
        id: 83, subject: Subject::Hubs, advanced: false, hot: true, name: "Home Levels", unit: Unit::Of("levels"), default: 7, range: (1, 100),
        says: "The country's level where the haven's continent ends",
    },
    /// The power of the distance from the haven the country's level grows by, in
    /// hundredths: at 100 each level lies as far out as the last, and the lower it
    /// is the more of them lie near the haven and the fewer on each continent
    /// further out.
    LevelBend = Row {
        id: 84, subject: Subject::Hubs, advanced: true, hot: true, name: "Level Bend", unit: Unit::Percent, default: 60, range: (10, 100),
        says: "How evenly levels lie: 100 is even, less puts more near the haven",
    },
    /// The players at home in a hub whose influence is whole over its
    /// ground. No hub is planned for more (`common_bevy::plan::MOST`).
    InfluencePlayers = Row {
        id: 32, subject: Subject::Hubs, advanced: true, hot: true, name: "Whole Influence", unit: Unit::Of("players"), default: 1000, range: (1, 1000),
        says: "How many players at home make a hub's influence whole",
    },
    /// How far past its quiet ground a hub's influence carries, in
    /// hundredths of its wall's length.
    InfluenceReach = Row {
        id: 33, subject: Subject::Hubs, advanced: true, hot: true, name: "Influence Reach", unit: Unit::Percent, default: 150, range: (0, 1000),
        says: "How far a hub's influence carries, against its wall's length",
    },
    /// The boom of the near pose, where the camera stands unless the land
    /// asks for more, in hundredths of the height of the body it frames: a
    /// rider and its horse fill the frame as one on foot does.
    CameraNear = Row {
        id: 36, subject: Subject::Camera, advanced: false, hot: true, name: "Near Distance", unit: Unit::Percent, default: 600, range: (200, 1500),
        says: "How far off the camera stands, against the body's height",
    },
    /// The elevation of the near pose's boom, high enough to see over a
    /// ledge to the ground beyond.
    CameraNearAngle = Row {
        id: 37, subject: Subject::Camera, advanced: true, hot: true, name: "Near Angle", unit: Unit::Of("degrees"), default: 22, range: (5, 55),
        says: "How steeply the camera looks down from near",
    },
    /// The boom of the far shot, in world units: the most is the whole of
    /// it (`common::camera::CAMERA_DISTANCE`), which the far ground and
    /// the shadows are drawn for.
    CameraFar = Row {
        id: 38, subject: Subject::Camera, advanced: false, hot: true, name: "Far Distance", unit: Unit::Of("units"), default: 40, range: (10, crate::camera::CAMERA_DISTANCE as i32),
        says: "How far off the camera backs at a cliff's edge or in a glide",
    },
    /// The elevation of the far shot's boom.
    CameraFarAngle = Row {
        id: 39, subject: Subject::Camera, advanced: true, hot: true, name: "Far Angle", unit: Unit::Of("degrees"), default: 18, range: (5, 55),
        says: "How steeply the camera looks down from far off",
    },
    /// How far below level the view flies free, over half the bearings
    /// about a player, where the camera has backed off whole: at ten, a
    /// brink over a drop of some ten units.
    CameraFall = Row {
        id: 40, subject: Subject::Camera, advanced: true, hot: true, name: "Cliff for Far", unit: Unit::Of("degrees"), default: 10, range: (3, 30),
        says: "How steeply the land must fall away for the far shot: less is sooner",
    },
    /// How long the boom is while its player is locked on a foe, in its body's
    /// own heights: far enough back to have both in the frame.
    CameraFight = Row {
        id: 53, subject: Subject::Camera, advanced: false, hot: true, name: "Fight Distance", unit: Unit::Percent, default: 1000, range: (200, 2000),
        says: "How far off it stands while locked on a foe, against the body's height",
    },
    /// How steeply it looks down then: over the player's head, at the foe
    /// before it.
    CameraFightAngle = Row {
        id: 54, subject: Subject::Camera, advanced: true, hot: true, name: "Fight Angle", unit: Unit::Of("degrees"), default: 38, range: (5, 70),
        says: "How steeply it looks down while locked on a foe",
    },
    /// How far ahead the ground a glider looks down to lies, in world
    /// units, so the camera looks lower the higher it is.
    CameraGlide = Row {
        id: 41, subject: Subject::Camera, advanced: true, hot: true, name: "Glide Look Ahead", unit: Unit::Of("units"), default: 120, range: (20, 1000),
        says: "How far ahead a glide looks at the ground: less looks down sooner",
    },
    /// How long the boom's length trails what the land asks of it.
    CameraLag = Row {
        id: 42, subject: Subject::Camera, advanced: true, hot: true, name: "Distance Lag", unit: MILLIS, default: 1300, range: (50, 10_000),
        says: "How slowly the camera backs off and comes in",
    },
    /// How many clients the server takes at once. The transport takes no
    /// more than the most of its range.
    PlayerSlots = Row {
        id: 5, subject: Subject::Server, advanced: false, hot: false, name: "Player Slots", unit: Unit::Of("clients"), default: 64, range: (1, 1024),
        says: "How many clients may be connected at once",
    },
    /// How many chunks are generated at once. A spawn queues over a
    /// thousand: taken all together they fill the compute pool in no
    /// order, the edge of what is streamed before the ground stood on.
    ChunkTasks = Row {
        id: 34, subject: Subject::Server, advanced: true, hot: true, name: "Chunk Tasks", unit: Unit::Of("chunks"), default: 16, range: (1, 128),
        says: "How many chunks are generated at once",
    },
    /// The longest a change to the world waits to be written, where no
    /// item moved, which is written at once.
    SaveInterval = Row {
        id: 35, subject: Subject::Server, advanced: true, hot: true, name: "Save Interval", unit: SECONDS, default: 5, range: (1, 600),
        says: "How long a change to the world may wait to be kept",
    },
}

impl Setting {
    /// The number the store keeps it by.
    pub fn id(self) -> i32 {
        self.row().id
    }

    /// The setting the store keeps by `id`, where this build has it.
    pub fn of(id: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|setting| setting.id() == id)
    }

    pub fn subject(self) -> Subject {
        self.row().subject
    }

    /// Whether the console folds it away under its subject.
    pub fn advanced(self) -> bool {
        self.row().advanced
    }

    pub fn name(self) -> &'static str {
        self.row().name
    }

    /// What it does, in a line.
    pub fn says(self) -> &'static str {
        self.row().says
    }

    /// What its number counts.
    pub fn unit(self) -> Unit {
        self.row().unit
    }

    /// Whether a change holds at once, for the server and every client.
    /// Otherwise it holds from the server's next start.
    pub fn hot(self) -> bool {
        self.row().hot
    }

    /// What it is where no admin has changed it.
    pub fn default(self) -> i32 {
        self.row().default
    }

    /// The least and the most it may be.
    pub fn range(self) -> (i32, i32) {
        self.row().range
    }

    /// `value` held within its range.
    pub fn held(self, value: i32) -> i32 {
        let (least, most) = self.range();
        value.clamp(least, most)
    }
}

/// The store a server keeps to where `DATABASE_URL` names none: a role
/// and a database of its own on the machine's PostgreSQL, made once by
/// `CREATE ROLE mmo LOGIN PASSWORD 'mmo' CREATEDB` and
/// `CREATE DATABASE mmo OWNER mmo`.
pub const LOCAL_STORE: &str = "postgres://mmo:mmo@localhost:5432/mmo";

/// Where the store is: for the server, and for the admin console that
/// changes its settings there.
pub fn store_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| LOCAL_STORE.to_owned())
}

/// The store's channel a server listens on: a setting changed, which
/// accounts are admins', or what is asked be changed of a player
/// (`crate::adjustment`).
pub const SETTING_CHANNEL: &str = "setting";

/// Set in the environment of a server the admin console started. A
/// server finds it or does not run: the console is the one thing that
/// starts a server, holds it as its child and stops it.
pub const CONSOLE_ENV: &str = "MMO_ADMIN_CONSOLE";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_held_in_its_place_and_kept_by_a_number_of_its_own() {
        for (place, setting) in Setting::ALL.into_iter().enumerate() {
            assert_eq!(setting as usize, place, "{setting:?} stands where a Settings holds it");
            assert_eq!(Setting::of(setting.id()), Some(setting));
        }
        for given in [3, 7, 31] {
            assert_eq!(Setting::of(given), None, "{given} was another setting's, and a store may still hold it");
        }
    }

    #[test]
    fn a_setting_starts_within_its_range() {
        for setting in Setting::ALL {
            let (least, most) = setting.range();
            assert!((least..=most).contains(&setting.default()), "{setting:?} starts within its range");
            assert_eq!(setting.held(i32::MAX), most);
            assert_eq!(setting.held(i32::MIN), least);
        }
    }

    /// Folded, a panel with nothing left on it would show its name alone.
    #[test]
    fn every_subject_has_a_setting_that_is_never_folded_away() {
        for subject in Subject::ALL {
            assert!(Setting::ALL.into_iter().any(|setting| setting.subject() == subject && !setting.advanced()), "{subject:?}");
        }
    }
}
