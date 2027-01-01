//! Every number combat is balanced by, in one set: what every build
//! holds, the same at every level; what each attribute's three readings
//! give; and the kit's skills, each its endurance cost, its load, its
//! seconds of activation and of recharge, and what it does. Level counts
//! where two actors meet: a blow's damage (`level_gap`) and each contest
//! (`contest_level`).
//!
//! Each world holds one set as a resource, [`Tuning::DEFAULT`] on the live
//! client and server, so they agree on every number; the balance arena
//! gives each fight its own, to try values without a rebuild. Whatever
//! reads a number takes the set it plays by.

use bevy::{prelude::Resource, reflect::{GetPath, Reflect}};

use crate::message::AbilityType;

/// The numbers of one blow ([`Tuning::blow`]).
#[derive(Clone, Copy, Debug, Reflect)]
pub struct Blow {
    /// Seconds from its start until it lands, which is the warning its foe has
    pub activation: f32,
    /// Seconds its user rests behind it, from its landing until the next of
    /// its cycle begins (`Cycle::rested`): the opening it leaves its foe
    pub rest: f32,
    /// Share of base potency it strikes for
    pub damage: f32,
    /// Tiles it reaches, and degrees either side of its user's heading
    pub reach: f32,
    pub half: f32,
}

#[derive(Clone, Copy, Debug, Reflect, Resource)]
pub struct Tuning {
    // --- Absolute: potency, and what each attribute's reach gives
    // (`ActorAttributes`), each a base every build has and a depth ---
    /// Potency every actor has, the same at every level: what a skill's
    /// damage is a share of
    pub potency_base: f32,
    /// What a blow is multiplied by for each level its striker stands above
    /// its target, and divided by for each below (`damage::level_factor`)
    pub level_gap: f32,
    /// Health of a build with nothing of Vitality, the same at every level
    pub base_health: f32,
    /// Constitution: share more health a build whose whole reach is
    /// Vitality has
    pub health_depth: f32,
    /// The endurance pool of a build with nothing of Talent: the points
    /// every skill's price is counted in, the same at every level
    pub endurance_pool: f32,
    /// Reserve: share deeper the pool runs for a build whose whole reach
    /// is Talent
    pub endurance_depth: f32,
    /// Share of the base pool (`endurance_pool`) every actor regains each
    /// second, in combat or out, however deep its own pool runs
    pub endurance_regen: f32,
    /// The load of skills a bar holds with nothing of Knowledge
    /// (`Tuning::load`)
    pub repertoire_base: f32,
    /// Repertoire: load more a build whose whole reach is Knowledge holds
    pub repertoire_depth: f32,
    /// Force: share more every hit of a build whose whole reach is Power
    /// lands for
    pub force: f32,
    /// Grasp: share longer every effect a build whose whole reach is
    /// Technique lays on a foe lasts
    pub grasp: f32,
    /// Composure: share of every blow's damage a build whose whole reach
    /// is Resolve is spared with its pool full, evenly less as it empties
    pub composure: f32,

    // --- Contest: each weighs one attribute's share against a foe's
    // (`damage::contest`) ---
    /// Share of a build a level's edge is worth in every contest: a step's
    pub contest_level: f32,
    /// Impact against Focus: seconds a hit sets back the skill its target
    /// is activating with the whole contest its striker's
    pub impact_setback: f32,
    /// Intuition against Study: share of a skill's recharge the contest
    /// takes off with it wholly its user's, and adds wholly its target's
    pub recharge_band: f32,
    /// The same of the rest behind a blow (`damage::rests`)
    pub rest_band: f32,

    // --- Gear: what one piece of its wearer's own level gives of each stat
    // (`gear::Stat::line`), the same whatever its wearer builds ---
    /// Health
    pub gear_constitution: f32,
    /// Load
    pub gear_repertoire: f32,
    /// Share harder every hit lands
    pub gear_force: f32,
    /// Share longer the effects of a hit last
    pub gear_grasp: f32,
    /// Points of the pool
    pub gear_reserve: f32,
    /// Share longer its wearer lives with its pool full, evenly less as it
    /// empties
    pub gear_composure: f32,
    /// Share of a build it is worth in a contest
    pub gear_contest: f32,
    /// Share quicker blows, skills and the rest behind a blow are over
    pub gear_haste: f32,
    /// Chance of a critical hit
    pub gear_precision: f32,
    /// Share faster the pool refills
    pub gear_recovery: f32,
    /// What a critical hit's damage is multiplied by
    pub critical: f32,

    // --- Every blow ---
    /// Share of an attack's damage its roll lands either side of it; where
    /// in that range is Practice against Toughness
    pub damage_spread: f32,
    /// Tiles a second a drag slides its target, toward its source or away,
    /// held in place until it arrives
    pub drag_pace: f32,
    /// Seconds a blocking skill's block stands unless an attack spends it
    pub block_secs: f32,
    /// The deepest stacked slows hold an actor to, as a share of its speed
    pub slow_floor: f32,

    // --- The kit: each skill's endurance cost, its seconds of activation
    // and of recharge, and what it does, every value flat and the same in
    // every build ---
    pub frenzy_cost: f32,
    pub frenzy_activation: f32,
    pub frenzy_recharge: f32,
    /// Share of base potency a Frenzy strikes for
    pub frenzy_damage: f32,
    pub overpower_cost: f32,
    pub overpower_activation: f32,
    pub overpower_recharge: f32,
    /// Share of base potency an Overpower strikes for
    pub overpower_damage: f32,
    pub punish_cost: f32,
    pub punish_activation: f32,
    pub punish_recharge: f32,
    /// Share of base potency a Punish strikes for
    pub punish_base: f32,
    /// Share of base potency more a Punish strikes for on a target
    /// mid-activation
    pub punish_caught: f32,
    pub counter_cost: f32,
    pub counter_activation: f32,
    pub counter_recharge: f32,
    /// Share of the blow it blocked a Counter strikes its striker for
    pub counter_reflect: f32,
    pub leap_cost: f32,
    pub leap_activation: f32,
    pub leap_recharge: f32,
    /// Tiles a Leap carries its user, clear of its target or toward it
    pub leap_distance: usize,
    /// Share of base potency a Leap onto a target strikes for as it lands
    pub leap_strike: f32,
    pub stride_cost: f32,
    pub stride_activation: f32,
    pub stride_recharge: f32,
    /// Seconds a Perfect Stride lasts
    pub stride_secs: f32,
    /// Share faster a Perfect Stride runs its user
    pub stride_speed: f32,
    pub clash_cost: f32,
    pub clash_activation: f32,
    pub clash_recharge: f32,
    /// Seconds a Clash stuns the striker of the attack it blocks
    pub clash_stun: f32,
    pub sidestep_cost: f32,
    pub sidestep_activation: f32,
    pub sidestep_recharge: f32,
    /// Tiles round its target a Sidestep steps
    pub sidestep_steps: f32,
    pub backstab_cost: f32,
    pub backstab_activation: f32,
    pub backstab_recharge: f32,
    /// Share of base potency a Backstab strikes for
    pub backstab_damage: f32,
    pub pounce_cost: f32,
    pub pounce_activation: f32,
    pub pounce_recharge: f32,
    /// Tiles a Pounce lunges toward its target
    pub pounce_tiles: f32,
    pub kick_cost: f32,
    pub kick_activation: f32,
    pub kick_recharge: f32,
    /// Share of base potency a Kick strikes for
    pub kick_damage: f32,
    /// Tiles a Kick knocks its target back
    pub kick_tiles: f32,
    pub defy_cost: f32,
    pub defy_activation: f32,
    pub defy_recharge: f32,
    /// Share of base potency a Defy strikes for at full health
    pub defy_damage: f32,
    /// Share of base potency more a Defy strikes for with none of its
    /// user's health left, evenly less for less lost
    pub defy_low: f32,
    pub lunge_cost: f32,
    pub lunge_activation: f32,
    pub lunge_recharge: f32,
    /// Share of base potency a Lunge strikes for
    pub lunge_damage: f32,
    pub bloodlust_cost: f32,
    pub bloodlust_activation: f32,
    pub bloodlust_recharge: f32,
    /// Seconds a Bloodlust lasts
    pub bloodlust_secs: f32,
    /// Share of the damage its attacks land a Bloodlust returns as health
    pub bloodlust_share: f32,
    pub brace_cost: f32,
    pub brace_activation: f32,
    pub brace_recharge: f32,
    /// Seconds a Brace lasts
    pub brace_secs: f32,
    pub surge_cost: f32,
    pub surge_activation: f32,
    pub surge_recharge: f32,
    /// Seconds a Surge lasts unspent
    pub surge_secs: f32,
    /// Share more a Surge adds to its user's next skill strike for each
    /// tile it moved
    pub surge_per_tile: f32,
    pub vigil_cost: f32,
    pub vigil_activation: f32,
    pub vigil_recharge: f32,
    /// Seconds a Vigil lasts
    pub vigil_secs: f32,
    pub lurk_cost: f32,
    pub lurk_activation: f32,
    pub lurk_recharge: f32,
    /// Seconds a Lurk lasts unbroken
    pub lurk_secs: f32,
    /// Share harder a skill struck out of a Lurk lands
    pub lurk_ambush: f32,
    pub yank_cost: f32,
    pub yank_activation: f32,
    pub yank_recharge: f32,
    /// Tiles a Yank drags its target toward its user, and past its own
    /// reach how far off it takes one
    pub yank_tiles: f32,
    /// Share of its pace a Yank's target keeps once dragged, and for how
    /// many seconds, before Grasp lengthens them
    pub yank_slow: f32,
    pub yank_slow_secs: f32,
    pub drag_cost: f32,
    pub drag_activation: f32,
    pub drag_recharge: f32,
    /// Tiles ahead along its caster's heading a Drag rune is cut: from 4.2
    /// on, every step of a turn moves the tile, wherever in its hex the
    /// caster stands
    pub drag_distance: f32,
    /// Hexes from its tile a Drag rune reaches
    pub drag_reach: f32,
    /// Seconds a Drag rune stands unless struck down or lifted
    pub drag_secs: f32,
    /// Seconds from one of a control rune's pulses beginning to the next
    pub rune_pulse: f32,
    /// Seconds a control rune's pulse winds up, shown on every foe then in
    /// its reach, before it works on those still inside
    pub rune_windup: f32,
    pub rend_cost: f32,
    pub rend_activation: f32,
    pub rend_recharge: f32,
    /// Share of base potency a Rend's blow strikes for
    pub rend_damage: f32,
    /// Stacks of bleed a Rend leaves
    pub rend_bleeds: f32,
    /// Seconds a Rend's bleed runs, before Grasp lengthens it
    pub rend_bleed_secs: f32,
    pub shiv_cost: f32,
    pub shiv_activation: f32,
    pub shiv_recharge: f32,
    /// Share of base potency a Shiv's blow strikes for
    pub shiv_damage: f32,
    /// Stacks of bleed a Shiv leaves
    pub shiv_bleeds: f32,
    /// Seconds a Shiv's bleed runs, before Grasp lengthens it
    pub shiv_bleed_secs: f32,
    /// Stacks more a Shiv leaves from past its target's forward faces
    pub shiv_flank: f32,
    pub skewer_cost: f32,
    pub skewer_activation: f32,
    pub skewer_recharge: f32,
    /// Share of base potency a Skewer's blow strikes for
    pub skewer_damage: f32,
    /// Stacks of bleed a Skewer leaves
    pub skewer_bleeds: f32,
    /// Seconds a Skewer's bleed runs, before Grasp lengthens it
    pub skewer_bleed_secs: f32,
    /// Stacks more a Skewer leaves on a target mid-activation
    pub skewer_caught: f32,
    pub reprisal_cost: f32,
    pub reprisal_activation: f32,
    pub reprisal_recharge: f32,
    /// Share of base potency a Reprisal's blow strikes for
    pub reprisal_damage: f32,
    /// Stacks of bleed a Reprisal leaves
    pub reprisal_bleeds: f32,
    /// Seconds a Reprisal's bleed runs, before Grasp lengthens it
    pub reprisal_bleed_secs: f32,
    /// Stacks more a Reprisal leaves on the foe that last hurt its user,
    /// within `reprisal_secs`
    pub reprisal_answer: f32,
    pub maul_cost: f32,
    pub maul_activation: f32,
    pub maul_recharge: f32,
    /// Share of base potency a Maul's blow strikes for
    pub maul_damage: f32,
    /// Stacks of bleed a Maul leaves
    pub maul_bleeds: f32,
    /// Seconds a Maul's bleed runs, before Grasp lengthens it
    pub maul_bleed_secs: f32,
    /// Stacks more a Maul leaves on a foe held, rooted or slowed
    pub maul_bound: f32,
    pub graze_cost: f32,
    pub graze_activation: f32,
    pub graze_recharge: f32,
    /// Share of base potency a Graze's blow strikes for
    pub graze_damage: f32,
    /// Stacks of bleed a Graze leaves
    pub graze_bleeds: f32,
    /// Seconds a Graze's bleed runs, before Grasp lengthens it
    pub graze_bleed_secs: f32,
    /// Seconds a Reprisal still answers the foe that last hurt its user
    pub reprisal_secs: f32,
    /// Tiles a Graze carries its user clear of its target
    pub graze_tiles: f32,
    /// Share of base potency one stack of bleed deals each tick, a tick a
    /// second: the same whatever laid it, stronger only as the skill that
    /// laid it was
    pub bleed_tick: f32,
    /// Seconds a bleed runs where no skill of its own says, before its
    /// layer's Grasp lengthens it
    pub wound_secs: f32,
    pub empower_cost: f32,
    pub empower_activation: f32,
    pub empower_recharge: f32,
    /// Tiles ahead along its caster's heading an Empower rune is cut
    pub empower_distance: f32,
    /// Hexes from its tile an Empower rune reaches
    pub empower_reach: f32,
    /// Seconds an Empower rune stands unless struck down, lifted or spent
    pub empower_secs: f32,
    pub distract_cost: f32,
    pub distract_activation: f32,
    pub distract_recharge: f32,
    /// Tiles ahead along its caster's heading a Distract rune is cut
    pub distract_distance: f32,
    /// Hexes from its tile a Distract rune reaches
    pub distract_reach: f32,
    /// Seconds a Distract rune stands unless struck down, lifted or spent
    pub distract_secs: f32,
    pub push_cost: f32,
    pub push_activation: f32,
    pub push_recharge: f32,
    /// Tiles ahead along its caster's heading a Push rune is cut
    pub push_distance: f32,
    /// Hexes from its tile a Push rune reaches
    pub push_reach: f32,
    /// Seconds a Push rune stands unless struck down, lifted or spent
    pub push_secs: f32,
    pub blades_cost: f32,
    pub blades_activation: f32,
    pub blades_recharge: f32,
    /// Tiles ahead along its caster's heading a Sharpened Blades rune is cut
    pub blades_distance: f32,
    /// Hexes from its tile a Sharpened Blades rune reaches
    pub blades_reach: f32,
    /// Seconds a Sharpened Blades rune stands unless struck down, lifted or spent
    pub blades_secs: f32,
    pub ward_cost: f32,
    pub ward_activation: f32,
    pub ward_recharge: f32,
    /// Tiles ahead along its caster's heading a Ward rune is cut
    pub ward_distance: f32,
    /// Hexes from its tile a Ward rune reaches
    pub ward_reach: f32,
    /// Seconds a Ward rune stands unless struck down, lifted or spent
    pub ward_secs: f32,
    /// Share harder a blow struck from an Empower rune's reach lands
    pub empower_share: f32,
    /// Tiles a Push rune's pulse pushes each foe in its reach
    pub push_tiles: f32,
    /// Share of a hit struck from a Sharpened Blades rune's reach laid
    /// again as a wound
    pub blades_bleeds: f32,
    /// Share lighter the skill a Ward rune spends itself on lands
    pub ward_share: f32,

    // --- Load: what each skill takes of its holder's Repertoire, a
    // stronger skill a heavier one (`Tuning::load`) ---
    pub frenzy_load: f32,
    pub overpower_load: f32,
    pub punish_load: f32,
    pub counter_load: f32,
    pub leap_load: f32,
    pub stride_load: f32,
    pub clash_load: f32,
    pub sidestep_load: f32,
    pub yank_load: f32,
    pub backstab_load: f32,
    pub pounce_load: f32,
    pub kick_load: f32,
    pub defy_load: f32,
    pub lunge_load: f32,
    pub bloodlust_load: f32,
    pub brace_load: f32,
    pub surge_load: f32,
    pub vigil_load: f32,
    pub lurk_load: f32,
    pub drag_load: f32,
    pub rend_load: f32,
    pub shiv_load: f32,
    pub skewer_load: f32,
    pub reprisal_load: f32,
    pub maul_load: f32,
    pub graze_load: f32,
    pub empower_load: f32,
    pub distract_load: f32,
    pub push_load: f32,
    pub blades_load: f32,
    pub ward_load: f32,

    // --- Commitment: each rung of each ladder (`commitment::Rungs`) as it
    // is reached, and `_step` more for each tier that strengthens it ---
    /// Exertion's core: health a point of endurance costs past an empty pool
    pub exertion_price: f32,
    pub exertion_price_step: f32,
    /// Exertion's facet: share stronger a skill paid for wholly in health is
    pub exertion_strength: f32,
    pub exertion_strength_step: f32,
    /// Exertion's capstone: tiles off its target's hex a strike paid for in
    /// health drags foes from, onto it
    pub exertion_pull: f32,
    pub exertion_pull_step: f32,
    /// Seconds between the ticks of the wound Grit holds blows back in
    pub grit_tick: f32,
    /// Grit's core: share of a blow held back
    pub grit_part: f32,
    pub grit_part_step: f32,
    /// Grit's facet: share of its health no wound takes
    pub grit_floor: f32,
    pub grit_floor_step: f32,
    /// Grit's capstone: share of what its hits wear off laid on the foe struck
    pub grit_return: f32,
    pub grit_return_step: f32,
    /// Momentum's core: share stronger a skill is for each second it winds up
    pub momentum_wind: f32,
    pub momentum_wind_step: f32,
    /// Momentum's facet: times its length an activation may be held
    pub momentum_hold: f32,
    pub momentum_hold_step: f32,
    /// Momentum's capstone: share of what a hold earned an interrupted one
    /// keeps as it is released
    pub momentum_release: f32,
    pub momentum_release_step: f32,
    /// Orchestration's core: share stronger a skill is for each point of
    /// load its user's other skills have recharging
    pub orchestration_load: f32,
    pub orchestration_load_step: f32,
    /// Orchestration's facet: seconds a skill's load still counts after it
    /// comes ready
    pub orchestration_linger: f32,
    pub orchestration_linger_step: f32,
    /// Orchestration's capstone: share more of a guard its parry takes for
    /// each point of load counting
    pub orchestration_guard: f32,
    pub orchestration_guard_step: f32,
    /// The load a parry that stopped a blow counts as, and for how many
    /// seconds
    pub parry_load: f32,
    pub parry_load_secs: f32,
    /// Flow's core: share of its pace, a sprint's as well, that it keeps
    /// through its own blows and skills
    pub flow_kept: f32,
    pub flow_kept_step: f32,
    /// Flow's facet: share stronger what it lands at a sprint is
    pub flow_sprinting: f32,
    pub flow_sprinting_step: f32,
    /// Flow's capstone: share faster it moves while activating a skill
    pub flow_pace: f32,
    pub flow_pace_step: f32,
    /// Cadence's core: share shorter a queued skill's activation is
    pub cadence_haste: f32,
    /// Seconds before an activation ends within which any actor may queue
    /// a skill behind it, and within which one with Cadence may
    pub queue_window: f32,
    pub cadence_window: f32,
    pub cadence_haste_step: f32,
    /// Share stronger each skill further into an unbroken chain of queued
    /// skills is
    pub cadence_link: f32,
    /// Cadence's facet: the most a chain adds
    pub cadence_chain: f32,
    pub cadence_chain_step: f32,

    // --- Blows, a player's swing and a creature's own, and what answers
    // them. Authored for the hand, never searched ---
    pub cut: Blow,
    pub backcut: Blow,
    pub cleave: Blow,
    pub bite: Blow,
    pub flurry: Blow,
    pub rush: Blow,
    pub snap: Blow,
    pub swipe: Blow,
    pub slash: Blow,
    pub riposte: Blow,
    pub slam: Blow,
    pub slip: Blow,
    pub nick: Blow,
    pub fade: Blow,
    pub smash: Blow,
    /// Seconds before a creature's blow lands from which it turns with its foe
    /// no more: what is left to be off the blow's ground in
    pub set_secs: f32,
    /// Seconds behind a blow of a player's swing within which the next follows
    /// it, and past which the swing starts over
    pub chain_secs: f32,
    /// Seconds a body longer than a tile seeks, by its foe, to bring a blow to
    /// bear on it, past which that blow's turn passes
    pub seek_secs: f32,
    /// Tiles a blow that springs its user clear carries it: a Flurry, a Nick,
    /// a Fade
    pub spring_clear: f32,
    /// Tiles round its foe a Slip carries its user
    pub slip_steps: f32,
    /// Seconds a Fade hides its user, where nothing it strikes ends that first
    pub fade_secs: f32,
    /// The pace a Slam leaves whom it lands on, and the seconds it does
    pub slam_slow: f32,
    pub slam_slow_secs: f32,
    /// The endurance a parry costs, whatever comes of it
    pub parry_cost: f32,
    /// Seconds from its press a parry stops what lands
    pub parry_secs: f32,
    /// Seconds past those its user is left open where it stopped nothing
    pub parry_open_secs: f32,
    /// Tiles round itself within which a parry stops a blow for its user's side
    pub parry_tiles: f32,
    /// Points a parry takes of the guard of the striker it stopped
    pub parry_guard: f32,
    /// The guard a creature holds whole
    pub guard_pool: f32,
    /// Share of its guard one gathers a second, once none has struck it for
    /// `guard_rest_secs`
    pub guard_regen: f32,
    pub guard_rest_secs: f32,
    /// Seconds one whose guard is broken stands open, and the share harder
    /// every blow lands on it then
    pub guard_open_secs: f32,
    pub guard_open_share: f32,
}

impl Tuning {
    /// The numbers the game plays by.
    pub const DEFAULT: Tuning = Tuning {
        potency_base: 40.0,
        level_gap: 1.2,
        base_health: 1000.0,
        health_depth: 1.0,
        endurance_pool: 100.0,
        endurance_depth: 1.0,
        endurance_regen: 0.03,
        repertoire_base: 15.0,
        repertoire_depth: 9.0,
        force: 0.5,
        grasp: 1.0,
        composure: 0.2,
        contest_level: 0.04,
        impact_setback: 0.6,
        recharge_band: 0.3,
        rest_band: 0.5,
        gear_constitution: 70.0,
        gear_repertoire: 1.25,
        gear_force: 0.07,
        gear_grasp: 0.125,
        gear_reserve: 12.5,
        gear_composure: 0.08,
        gear_contest: 0.19,
        gear_haste: 0.07,
        gear_precision: 0.07,
        gear_recovery: 0.125,
        critical: 2.0,
        damage_spread: 0.2,
        drag_pace: 8.0,
        block_secs: 2.0,
        slow_floor: 0.25,
        frenzy_cost: 5.0,
        frenzy_activation: 0.5,
        frenzy_recharge: 3.0,
        frenzy_damage: 1.3,
        overpower_cost: 10.0,
        overpower_activation: 1.5,
        overpower_recharge: 8.0,
        overpower_damage: 4.5,
        punish_cost: 5.0,
        punish_activation: 0.25,
        punish_recharge: 5.0,
        punish_base: 2.0,
        punish_caught: 3.0,
        counter_cost: 10.0,
        counter_activation: 0.0,
        counter_recharge: 10.0,
        counter_reflect: 0.714,
        leap_cost: 10.0,
        leap_activation: 0.0,
        leap_recharge: 12.0,
        leap_distance: 12,
        leap_strike: 1.8,
        stride_cost: 10.0,
        stride_activation: 0.0,
        stride_recharge: 20.0,
        stride_secs: 5.849,
        stride_speed: 0.401,
        clash_cost: 10.0,
        clash_activation: 0.0,
        clash_recharge: 12.0,
        clash_stun: 0.75,
        sidestep_cost: 10.0,
        sidestep_activation: 0.0,
        sidestep_recharge: 10.0,
        sidestep_steps: 2.0,
        backstab_cost: 10.0,
        backstab_activation: 0.25,
        backstab_recharge: 6.0,
        backstab_damage: 5.0,
        pounce_cost: 5.0,
        pounce_activation: 0.0,
        pounce_recharge: 10.0,
        pounce_tiles: 3.0,
        kick_cost: 5.0,
        kick_activation: 0.5,
        kick_recharge: 8.0,
        kick_damage: 1.1,
        kick_tiles: 3.0,
        defy_cost: 5.0,
        defy_activation: 0.75,
        defy_recharge: 6.0,
        defy_damage: 1.5,
        defy_low: 2.5,
        lunge_cost: 10.0,
        lunge_activation: 0.5,
        lunge_recharge: 20.0,
        lunge_damage: 3.5,
        bloodlust_cost: 10.0,
        bloodlust_activation: 0.0,
        bloodlust_recharge: 20.0,
        bloodlust_secs: 6.0,
        bloodlust_share: 0.12,
        brace_cost: 10.0,
        brace_activation: 0.0,
        brace_recharge: 20.0,
        brace_secs: 3.0,
        surge_cost: 5.0,
        surge_activation: 0.0,
        surge_recharge: 15.0,
        surge_secs: 3.0,
        surge_per_tile: 0.15,
        vigil_cost: 10.0,
        vigil_activation: 0.0,
        vigil_recharge: 20.0,
        vigil_secs: 4.0,
        lurk_cost: 10.0,
        lurk_activation: 0.0,
        lurk_recharge: 20.0,
        lurk_secs: 6.0,
        lurk_ambush: 1.0,
        yank_cost: 10.0,
        yank_activation: 0.5,
        yank_recharge: 8.0,
        yank_tiles: 3.0,
        yank_slow: 0.7,
        yank_slow_secs: 2.0,
        drag_cost: 10.0,
        drag_activation: 0.5,
        drag_recharge: 15.0,
        drag_distance: 5.0,
        drag_reach: 7.0,
        drag_secs: 12.0,
        rune_pulse: 2.0,
        rune_windup: 1.0,
        rend_cost: 5.0,
        rend_activation: 0.5,
        rend_recharge: 8.0,
        rend_damage: 0.6,
        rend_bleeds: 3.0,
        rend_bleed_secs: 6.0,
        shiv_cost: 5.0,
        shiv_activation: 0.25,
        shiv_recharge: 8.0,
        shiv_damage: 0.5,
        shiv_bleeds: 2.0,
        shiv_bleed_secs: 6.0,
        shiv_flank: 3.0,
        skewer_cost: 5.0,
        skewer_activation: 0.25,
        skewer_recharge: 8.0,
        skewer_damage: 0.5,
        skewer_bleeds: 2.0,
        skewer_bleed_secs: 6.0,
        skewer_caught: 3.0,
        reprisal_cost: 5.0,
        reprisal_activation: 0.5,
        reprisal_recharge: 8.0,
        reprisal_damage: 0.5,
        reprisal_bleeds: 2.0,
        reprisal_bleed_secs: 6.0,
        reprisal_answer: 3.0,
        maul_cost: 5.0,
        maul_activation: 0.75,
        maul_recharge: 8.0,
        maul_damage: 0.8,
        maul_bleeds: 2.0,
        maul_bleed_secs: 6.0,
        maul_bound: 2.0,
        graze_cost: 5.0,
        graze_activation: 0.25,
        graze_recharge: 8.0,
        graze_damage: 0.7,
        graze_bleeds: 2.0,
        graze_bleed_secs: 6.0,
        reprisal_secs: 4.0,
        graze_tiles: 3.0,
        bleed_tick: 0.1,
        wound_secs: 6.0,
        empower_cost: 10.0,
        empower_activation: 0.5,
        empower_recharge: 15.0,
        empower_distance: 1.0,
        empower_reach: 2.0,
        empower_secs: 12.0,
        distract_cost: 10.0,
        distract_activation: 0.5,
        distract_recharge: 15.0,
        distract_distance: 5.0,
        distract_reach: 4.0,
        distract_secs: 12.0,
        push_cost: 10.0,
        push_activation: 0.5,
        push_recharge: 15.0,
        push_distance: 3.0,
        push_reach: 3.0,
        push_secs: 8.0,
        blades_cost: 10.0,
        blades_activation: 0.5,
        blades_recharge: 15.0,
        blades_distance: 1.0,
        blades_reach: 2.0,
        blades_secs: 12.0,
        ward_cost: 10.0,
        ward_activation: 0.5,
        ward_recharge: 15.0,
        ward_distance: 1.0,
        ward_reach: 2.0,
        ward_secs: 12.0,
        empower_share: 0.25,
        push_tiles: 4.0,
        blades_bleeds: 1.0,
        ward_share: 0.5,
        frenzy_load: 3.0,
        overpower_load: 4.0,
        punish_load: 3.0,
        counter_load: 3.0,
        leap_load: 4.0,
        stride_load: 3.0,
        clash_load: 3.0,
        sidestep_load: 2.0,
        yank_load: 3.0,
        backstab_load: 4.0,
        pounce_load: 2.0,
        kick_load: 3.0,
        defy_load: 3.0,
        lunge_load: 4.0,
        bloodlust_load: 4.0,
        brace_load: 3.0,
        surge_load: 2.0,
        vigil_load: 3.0,
        lurk_load: 3.0,
        drag_load: 4.0,
        rend_load: 3.0,
        shiv_load: 3.0,
        skewer_load: 3.0,
        reprisal_load: 3.0,
        maul_load: 3.0,
        graze_load: 3.0,
        empower_load: 4.0,
        distract_load: 4.0,
        push_load: 4.0,
        blades_load: 4.0,
        ward_load: 4.0,
        exertion_price: 5.0,
        exertion_price_step: -1.0,
        exertion_strength: 0.2,
        exertion_strength_step: 0.1,
        exertion_pull: 1.0,
        exertion_pull_step: 1.0,
        grit_tick: 2.0,
        grit_part: 0.3,
        grit_part_step: 0.1,
        grit_floor: 0.1,
        grit_floor_step: 0.05,
        grit_return: 0.5,
        grit_return_step: 0.5,
        momentum_wind: 0.12,
        momentum_wind_step: 0.04,
        momentum_hold: 1.34,
        momentum_hold_step: 0.33,
        momentum_release: 0.5,
        momentum_release_step: 0.5,
        orchestration_load: 0.02,
        orchestration_load_step: 0.01,
        orchestration_linger: 2.0,
        orchestration_linger_step: 2.0,
        orchestration_guard: 0.05,
        orchestration_guard_step: 0.025,
        parry_load: 5.0,
        parry_load_secs: 6.0,
        flow_kept: 0.4,
        flow_kept_step: 0.2,
        flow_sprinting: 0.15,
        flow_sprinting_step: 0.075,
        flow_pace: 0.2,
        flow_pace_step: 0.15,
        cadence_haste: 0.15,
        queue_window: 0.3,
        cadence_window: 0.5,
        cadence_haste_step: 0.05,
        cadence_link: 0.1,
        cadence_chain: 0.2,
        cadence_chain_step: 0.1,
        cut: Blow { activation: 0.35, rest: 0.2, damage: 1.3, reach: 2.0, half: 60.0 },
        backcut: Blow { activation: 0.35, rest: 0.2, damage: 1.3, reach: 2.0, half: 60.0 },
        cleave: Blow { activation: 0.7, rest: 0.7, damage: 3.0, reach: 2.0, half: 90.0 },
        bite: Blow { activation: 0.9, rest: 0.6, damage: 2.5, reach: 2.0, half: 60.0 },
        flurry: Blow { activation: 1.3, rest: 1.0, damage: 3.5, reach: 2.0, half: 100.0 },
        rush: Blow { activation: 1.2, rest: 2.5, damage: 4.5, reach: 4.0, half: 15.0 },
        snap: Blow { activation: 1.0, rest: 1.0, damage: 4.0, reach: 1.0, half: 45.0 },
        swipe: Blow { activation: 1.6, rest: 2.0, damage: 5.0, reach: 1.9, half: 95.0 },
        slash: Blow { activation: 0.9, rest: 0.6, damage: 2.5, reach: 2.0, half: 60.0 },
        riposte: Blow { activation: 1.4, rest: 2.2, damage: 4.5, reach: 2.0, half: 60.0 },
        slam: Blow { activation: 1.5, rest: 0.8, damage: 4.0, reach: 2.0, half: 60.0 },
        slip: Blow { activation: 0.9, rest: 0.5, damage: 2.0, reach: 2.0, half: 60.0 },
        nick: Blow { activation: 0.8, rest: 0.8, damage: 2.0, reach: 2.0, half: 60.0 },
        fade: Blow { activation: 1.0, rest: 1.5, damage: 2.5, reach: 2.0, half: 60.0 },
        smash: Blow { activation: 1.3, rest: 2.4, damage: 5.0, reach: 2.0, half: 60.0 },
        set_secs: 0.5,
        chain_secs: 0.7,
        seek_secs: 4.0,
        spring_clear: 3.0,
        slip_steps: 2.0,
        fade_secs: 6.0,
        slam_slow: 0.5,
        slam_slow_secs: 2.5,
        parry_cost: 10.0,
        parry_secs: 0.4,
        parry_open_secs: 0.4,
        parry_tiles: 1.0,
        parry_guard: 40.0,
        guard_pool: 100.0,
        guard_regen: 0.1,
        guard_rest_secs: 4.0,
        guard_open_secs: 3.0,
        guard_open_share: 0.5,
    };

    /// The numbers of the blow `ability` is, None for what is none
    pub fn blow(&self, ability: AbilityType) -> Option<&Blow> {
        Some(match ability {
            AbilityType::Cut => &self.cut,
            AbilityType::Backcut => &self.backcut,
            AbilityType::Cleave => &self.cleave,
            AbilityType::Bite => &self.bite,
            AbilityType::Flurry => &self.flurry,
            AbilityType::Rush => &self.rush,
            AbilityType::Snap => &self.snap,
            AbilityType::Swipe => &self.swipe,
            AbilityType::Slash => &self.slash,
            AbilityType::Riposte => &self.riposte,
            AbilityType::Slam => &self.slam,
            AbilityType::Slip => &self.slip,
            AbilityType::Nick => &self.nick,
            AbilityType::Fade => &self.fade,
            AbilityType::Smash => &self.smash,
            _ => return None,
        })
    }

    /// The endurance `ability` costs, in points of the pool
    /// (`endurance_pool`) and level; a blow is
    /// free. Authored, never searched: a balance search raises prices until
    /// skills stop mattering.
    pub fn cost(&self, ability: AbilityType) -> f32 {
        match ability {
            AbilityType::Frenzy => self.frenzy_cost,
            AbilityType::Overpower => self.overpower_cost,
            AbilityType::Punish => self.punish_cost,
            AbilityType::Counter => self.counter_cost,
            AbilityType::Leap => self.leap_cost,
            AbilityType::PerfectStride => self.stride_cost,
            AbilityType::Clash => self.clash_cost,
            AbilityType::Sidestep => self.sidestep_cost,
            AbilityType::Yank => self.yank_cost,
            AbilityType::Backstab => self.backstab_cost,
            AbilityType::Pounce => self.pounce_cost,
            AbilityType::Kick => self.kick_cost,
            AbilityType::Defy => self.defy_cost,
            AbilityType::Lunge => self.lunge_cost,
            AbilityType::Bloodlust => self.bloodlust_cost,
            AbilityType::Brace => self.brace_cost,
            AbilityType::Surge => self.surge_cost,
            AbilityType::Vigil => self.vigil_cost,
            AbilityType::Lurk => self.lurk_cost,
            AbilityType::Drag => self.drag_cost,
            AbilityType::Rend => self.rend_cost,
            AbilityType::Shiv => self.shiv_cost,
            AbilityType::Skewer => self.skewer_cost,
            AbilityType::Reprisal => self.reprisal_cost,
            AbilityType::Maul => self.maul_cost,
            AbilityType::Graze => self.graze_cost,
            AbilityType::Empower => self.empower_cost,
            AbilityType::Distract => self.distract_cost,
            AbilityType::Push => self.push_cost,
            AbilityType::SharpenedBlades => self.blades_cost,
            AbilityType::Ward => self.ward_cost,
            AbilityType::Parry => self.parry_cost,
            AbilityType::Cut | AbilityType::Backcut | AbilityType::Cleave | AbilityType::Bite | AbilityType::Flurry
            | AbilityType::Rush | AbilityType::Snap | AbilityType::Swipe | AbilityType::Slash | AbilityType::Riposte
            | AbilityType::Slam | AbilityType::Slip | AbilityType::Nick | AbilityType::Fade | AbilityType::Smash => 0.0,
        }
    }

    /// Seconds from `ability`'s use until it lands; none for one that takes
    /// hold at once
    pub fn activation(&self, ability: AbilityType) -> f32 {
        match ability {
            AbilityType::Frenzy => self.frenzy_activation,
            AbilityType::Overpower => self.overpower_activation,
            AbilityType::Punish => self.punish_activation,
            AbilityType::Counter => self.counter_activation,
            AbilityType::Leap => self.leap_activation,
            AbilityType::PerfectStride => self.stride_activation,
            AbilityType::Clash => self.clash_activation,
            AbilityType::Sidestep => self.sidestep_activation,
            AbilityType::Yank => self.yank_activation,
            AbilityType::Backstab => self.backstab_activation,
            AbilityType::Pounce => self.pounce_activation,
            AbilityType::Kick => self.kick_activation,
            AbilityType::Defy => self.defy_activation,
            AbilityType::Lunge => self.lunge_activation,
            AbilityType::Bloodlust => self.bloodlust_activation,
            AbilityType::Brace => self.brace_activation,
            AbilityType::Surge => self.surge_activation,
            AbilityType::Vigil => self.vigil_activation,
            AbilityType::Lurk => self.lurk_activation,
            AbilityType::Drag => self.drag_activation,
            AbilityType::Rend => self.rend_activation,
            AbilityType::Shiv => self.shiv_activation,
            AbilityType::Skewer => self.skewer_activation,
            AbilityType::Reprisal => self.reprisal_activation,
            AbilityType::Maul => self.maul_activation,
            AbilityType::Graze => self.graze_activation,
            AbilityType::Empower => self.empower_activation,
            AbilityType::Distract => self.distract_activation,
            AbilityType::Push => self.push_activation,
            AbilityType::SharpenedBlades => self.blades_activation,
            AbilityType::Ward => self.ward_activation,
            AbilityType::Parry => self.parry_secs + self.parry_open_secs,
            AbilityType::Cut | AbilityType::Backcut | AbilityType::Cleave | AbilityType::Bite | AbilityType::Flurry
            | AbilityType::Rush | AbilityType::Snap | AbilityType::Swipe | AbilityType::Slash | AbilityType::Riposte
            | AbilityType::Slam | AbilityType::Slip | AbilityType::Nick | AbilityType::Fade | AbilityType::Smash => self.blow(ability).map_or(0.0, |blow| blow.activation),
        }
    }

    /// Seconds `ability` recharges for from the end of its activation,
    /// however that ended
    pub fn recharge(&self, ability: AbilityType) -> f32 {
        match ability {
            AbilityType::Frenzy => self.frenzy_recharge,
            AbilityType::Overpower => self.overpower_recharge,
            AbilityType::Punish => self.punish_recharge,
            AbilityType::Counter => self.counter_recharge,
            AbilityType::Leap => self.leap_recharge,
            AbilityType::PerfectStride => self.stride_recharge,
            AbilityType::Clash => self.clash_recharge,
            AbilityType::Sidestep => self.sidestep_recharge,
            AbilityType::Yank => self.yank_recharge,
            AbilityType::Backstab => self.backstab_recharge,
            AbilityType::Pounce => self.pounce_recharge,
            AbilityType::Kick => self.kick_recharge,
            AbilityType::Defy => self.defy_recharge,
            AbilityType::Lunge => self.lunge_recharge,
            AbilityType::Bloodlust => self.bloodlust_recharge,
            AbilityType::Brace => self.brace_recharge,
            AbilityType::Surge => self.surge_recharge,
            AbilityType::Vigil => self.vigil_recharge,
            AbilityType::Lurk => self.lurk_recharge,
            AbilityType::Drag => self.drag_recharge,
            AbilityType::Rend => self.rend_recharge,
            AbilityType::Shiv => self.shiv_recharge,
            AbilityType::Skewer => self.skewer_recharge,
            AbilityType::Reprisal => self.reprisal_recharge,
            AbilityType::Maul => self.maul_recharge,
            AbilityType::Graze => self.graze_recharge,
            AbilityType::Empower => self.empower_recharge,
            AbilityType::Distract => self.distract_recharge,
            AbilityType::Push => self.push_recharge,
            AbilityType::SharpenedBlades => self.blades_recharge,
            AbilityType::Ward => self.ward_recharge,
            AbilityType::Parry => 0.0,
            AbilityType::Cut | AbilityType::Backcut | AbilityType::Cleave | AbilityType::Bite | AbilityType::Flurry
            | AbilityType::Rush | AbilityType::Snap | AbilityType::Swipe | AbilityType::Slash | AbilityType::Riposte
            | AbilityType::Slam | AbilityType::Slip | AbilityType::Nick | AbilityType::Fade | AbilityType::Smash => 0.0,
        }
    }

    /// The share of base potency `ability`'s blow strikes for before anything
    /// of its own is added: none for one that strikes nothing of its own
    pub fn damage(&self, ability: AbilityType) -> f32 {
        match ability {
            AbilityType::Frenzy => self.frenzy_damage,
            AbilityType::Overpower => self.overpower_damage,
            AbilityType::Punish => self.punish_base,
            AbilityType::Leap => self.leap_strike,
            AbilityType::Backstab => self.backstab_damage,
            AbilityType::Kick => self.kick_damage,
            AbilityType::Defy => self.defy_damage,
            AbilityType::Lunge => self.lunge_damage,
            AbilityType::Rend => self.rend_damage,
            AbilityType::Shiv => self.shiv_damage,
            AbilityType::Skewer => self.skewer_damage,
            AbilityType::Reprisal => self.reprisal_damage,
            AbilityType::Maul => self.maul_damage,
            AbilityType::Graze => self.graze_damage,
            AbilityType::Counter | AbilityType::PerfectStride
            | AbilityType::Clash | AbilityType::Sidestep | AbilityType::Yank | AbilityType::Pounce
            | AbilityType::Bloodlust | AbilityType::Brace | AbilityType::Surge | AbilityType::Vigil | AbilityType::Lurk
            | AbilityType::Drag | AbilityType::Empower | AbilityType::Distract | AbilityType::Push
            | AbilityType::SharpenedBlades | AbilityType::Ward | AbilityType::Parry => 0.0,
            AbilityType::Cut | AbilityType::Backcut | AbilityType::Cleave | AbilityType::Bite | AbilityType::Flurry
            | AbilityType::Rush | AbilityType::Snap | AbilityType::Swipe | AbilityType::Slash | AbilityType::Riposte
            | AbilityType::Slam | AbilityType::Slip | AbilityType::Nick | AbilityType::Fade | AbilityType::Smash => self.blow(ability).map_or(0.0, |blow| blow.damage),
        }
    }

    /// The stacks of bleed `ability` leaves, before anything of its own
    /// adds to them, and the seconds they run: none for a skill that
    /// leaves no bleed
    pub fn bleeds(&self, ability: AbilityType) -> (f32, f32) {
        match ability {
            AbilityType::Rend => (self.rend_bleeds, self.rend_bleed_secs),
            AbilityType::Shiv => (self.shiv_bleeds, self.shiv_bleed_secs),
            AbilityType::Skewer => (self.skewer_bleeds, self.skewer_bleed_secs),
            AbilityType::Reprisal => (self.reprisal_bleeds, self.reprisal_bleed_secs),
            AbilityType::Maul => (self.maul_bleeds, self.maul_bleed_secs),
            AbilityType::Graze => (self.graze_bleeds, self.graze_bleed_secs),
            _ => (0.0, 0.0),
        }
    }

    /// The share of base potency the bleed `ability` leaves deals over its
    /// length, before anything of its own adds to it
    pub fn wound(&self, ability: AbilityType) -> f32 {
        let (stacks, secs) = self.bleeds(ability);
        stacks * self.bleed_tick * secs
    }

    /// The load `ability` takes of its holder's Repertoire
    /// (`ActorAttributes::repertoire`)
    pub fn load(&self, ability: AbilityType) -> f32 {
        match ability {
            AbilityType::Frenzy => self.frenzy_load,
            AbilityType::Overpower => self.overpower_load,
            AbilityType::Punish => self.punish_load,
            AbilityType::Counter => self.counter_load,
            AbilityType::Leap => self.leap_load,
            AbilityType::PerfectStride => self.stride_load,
            AbilityType::Clash => self.clash_load,
            AbilityType::Sidestep => self.sidestep_load,
            AbilityType::Yank => self.yank_load,
            AbilityType::Backstab => self.backstab_load,
            AbilityType::Pounce => self.pounce_load,
            AbilityType::Kick => self.kick_load,
            AbilityType::Defy => self.defy_load,
            AbilityType::Lunge => self.lunge_load,
            AbilityType::Bloodlust => self.bloodlust_load,
            AbilityType::Brace => self.brace_load,
            AbilityType::Surge => self.surge_load,
            AbilityType::Vigil => self.vigil_load,
            AbilityType::Lurk => self.lurk_load,
            AbilityType::Drag => self.drag_load,
            AbilityType::Rend => self.rend_load,
            AbilityType::Shiv => self.shiv_load,
            AbilityType::Skewer => self.skewer_load,
            AbilityType::Reprisal => self.reprisal_load,
            AbilityType::Maul => self.maul_load,
            AbilityType::Graze => self.graze_load,
            AbilityType::Empower => self.empower_load,
            AbilityType::Distract => self.distract_load,
            AbilityType::Push => self.push_load,
            AbilityType::SharpenedBlades => self.blades_load,
            AbilityType::Ward => self.ward_load,
            AbilityType::Parry => 0.0,
            AbilityType::Cut | AbilityType::Backcut | AbilityType::Cleave | AbilityType::Bite | AbilityType::Flurry
            | AbilityType::Rush | AbilityType::Snap | AbilityType::Swipe | AbilityType::Slash | AbilityType::Riposte
            | AbilityType::Slam | AbilityType::Slip | AbilityType::Nick | AbilityType::Fade | AbilityType::Smash => 0.0,
        }
    }

    /// Sets the knob `name` from text, as the arena's command line gives it:
    /// any field by its own name; a count is rounded to at least one. Errs
    /// on an unknown knob or a value that does not parse.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let number = value.parse::<f32>().map_err(|_| format!("{name} takes a number, not {value}"))?;
        if let Ok(knob) = self.path_mut::<f32>(name) {
            *knob = number;
        } else if let Ok(count) = self.path_mut::<usize>(name) {
            *count = number.round().max(1.0) as usize;
        } else {
            return Err(format!("no tuning knob {name}"));
        }
        Ok(())
    }

    /// The knob `name`'s value, as `set` names it. Errs on an unknown knob.
    pub fn get(&self, name: &str) -> Result<f32, String> {
        if let Ok(knob) = self.path::<f32>(name) {
            Ok(*knob)
        } else if let Ok(count) = self.path::<usize>(name) {
            Ok(*count as f32)
        } else {
            Err(format!("no tuning knob {name}"))
        }
    }
}

impl Default for Tuning {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_reads_numbers_and_refuses_the_unknown() {
        let mut tuning = Tuning::default();
        tuning.set("frenzy_damage", "0.25").unwrap();
        tuning.set("leap_distance", "2").unwrap();
        assert_eq!(tuning.frenzy_damage, 0.25);
        assert_eq!(tuning.leap_distance, 2);
        assert_eq!(tuning.get("frenzy_damage"), Ok(0.25));
        assert_eq!(tuning.get("leap_distance"), Ok(2.0));
        assert!(tuning.get("no_such_knob").is_err());
        assert!(tuning.set("frenzy_damage", "much").is_err());
        assert!(tuning.set("no_such_knob", "1").is_err());
        tuning.set("leap_distance", "0.2").unwrap();
        assert_eq!(tuning.leap_distance, 1, "a count is at least one");
    }

    #[test]
    fn every_skill_recharges_and_costs() {
        let tuning = Tuning::DEFAULT;
        for ability in AbilityType::ALL.into_iter().filter(|ability| ability.pooled()) {
            assert!(tuning.recharge(ability) > 0.0, "{ability:?} recharges");
            assert!(tuning.cost(ability) > 0.0, "{ability:?} costs endurance");
            assert!(tuning.activation(ability) >= 0.0);
        }
    }

    #[test]
    fn the_harder_a_creatures_blow_the_longer_it_warns() {
        let tuning = Tuning::DEFAULT;
        use AbilityType::*;
        for ability in AbilityType::ALL.into_iter().filter(|ability| ability.kind() == crate::message::SkillKind::Blow) {
            assert!(tuning.activation(ability) > 0.0 && tuning.damage(ability) > 0.0 && tuning.cost(ability) == 0.0, "{ability:?}");
        }
        // The least a creature's blow may warn: what a quick eye takes to see
        // it, and what a parry must be pressed within
        for ability in [Bite, Flurry, Rush, Snap, Swipe, Slash, Riposte, Slam, Slip, Nick, Fade, Smash] {
            assert!(tuning.activation(ability) > 0.25 + tuning.parry_secs, "{ability:?}");
        }
    }

    #[test]
    fn a_stance_takes_hold_at_once() {
        let tuning = Tuning::DEFAULT;
        for ability in AbilityType::ALL.into_iter().filter(|ability| ability.kind() == crate::message::SkillKind::Stance) {
            assert_eq!(tuning.activation(ability), 0.0, "{ability:?}");
        }
    }
}
