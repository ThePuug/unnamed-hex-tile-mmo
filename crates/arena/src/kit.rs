//! `arena skills`: every skill a bar may hold as the game says it, as JSON
//! for the spec site's figure of them (`site/figures.js` in the specs'
//! repo, staged by `site.mjs`): its kind, the
//! Approach it is filed under, what it does in the sentence the skills tab
//! shows (`common_bevy::skill_text`), its price, activation, recharge and
//! load, and the archetypes that carry it.

use common_bevy::{
    archetype::EnemyArchetype,
    components::{loadout::Loadout, ActorAttributes},
    skill_text,
    tuning::Tuning,
};
use serde_json::{json, Value};

/// A number as the page shows it, free of f32's tail
fn n(value: f32) -> Value {
    json!((value as f64 * 1000.0).round() / 1000.0)
}

/// Prints every skill, by the game's own numbers (`Tuning::DEFAULT`) for a
/// build with nothing in any attribute.
pub fn print() {
    let tuning = Tuning::DEFAULT;
    let attrs = ActorAttributes::default();
    let skills: Vec<Value> = Loadout::pool().map(|ability| {
        let carried: Vec<String> = EnemyArchetype::ALL.into_iter()
            .filter(|archetype| archetype.bar().contains(&ability))
            .map(|archetype| format!("{archetype:?}"))
            .collect();
        json!({
            "skill": format!("{ability:?}"),
            "name": skill_text::name(ability),
            "kind": format!("{:?}", ability.kind()),
            "approach": ability.approach().map(|approach| format!("{approach:?}")),
            "does": skill_text::sentence(&skill_text::does(ability, &attrs, &tuning)),
            "cost": n(tuning.cost(ability)),
            "activation": n(tuning.activation(ability)),
            "recharge": n(tuning.recharge(ability)),
            "load": n(tuning.load(ability)),
            "carried": carried,
        })
    }).collect();
    let archetypes: Vec<Value> = EnemyArchetype::ALL.into_iter().map(|archetype| {
        let profile = archetype.profile();
        json!({
            "archetype": format!("{archetype:?}"),
            "approach": format!("{:?}", profile.approach),
            "build": format!("{:?}", profile.build),
            "bar": archetype.bar().into_iter().map(|ability| format!("{ability:?}")).collect::<Vec<_>>(),
        })
    }).collect();
    let all = json!({ "skills": skills, "archetypes": archetypes });
    println!("{}", serde_json::to_string_pretty(&all).expect("arena: skills to JSON"));
}
