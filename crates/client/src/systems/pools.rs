//! The viewed actor's pools, one hexagon in the midst of the action bar:
//! health fills it and endurance runs round its rim, each falling from the
//! top as it is spent. What a pool has just lost or gained stands pale until
//! the drawing has eased to it.

use bevy::{prelude::*, render::render_resource::{AsBindGroup, ShaderType}, shader::ShaderRef};

use common_bevy::components::resources::*;

use crate::{components::Viewed, systems::help::Describes};

/// A pool the hexagon shows, on the label that counts it.
#[derive(Clone, Component, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    Health,
    Endurance,
}

const POOLS: [Pool; 2] = [Pool::Health, Pool::Endurance];

const HEALTH: Color = Color::srgb(0.9, 0.1, 0.1);
/// What endurance is drawn in, the viewed actor's and a target's alike
pub const ENDURANCE: Color = Color::srgb(0.2, 0.65, 0.45);

/// The decay constant a pool's drawn share eases toward the pool by
const EASE: f32 = 5.0;
/// How near a drawn share is to its pool's when it is taken to be there, or
/// a hexagon at rest would be sent to the GPU every frame
const NEAR: f32 = 1e-3;

/// A flat-topped hexagon's width over its height
const ACROSS: f32 = 1.154_700_5;

impl Pool {
    /// What the pool holds now and at most
    fn of(self, (health, endurance): (&Health, &Endurance)) -> (f32, f32) {
        match self {
            Pool::Health => (health.state, health.max),
            Pool::Endurance => (endurance.state, endurance.max),
        }
    }

    /// Its share of its whole, a pool that holds nothing at most empty
    fn share(self, pools: (&Health, &Endurance)) -> f32 {
        let (now, max) = self.of(pools);
        if max > 0.0 { (now / max).clamp(0.0, 1.0) } else { 0.0 }
    }
}

/// `Pools` in `pools.wesl`, field for field.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct Levels {
    /// Each pool's share of its whole, in the order of [`POOLS`]: now, xy,
    /// and as eased toward that, zw
    shares: Vec4,
    health: Vec4,
    endurance: Vec4,
}

#[derive(AsBindGroup, Asset, Clone, Debug, TypePath)]
pub struct PoolsMaterial {
    #[uniform(0)]
    levels: Levels,
}

impl UiMaterial for PoolsMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/pools.wesl".into()
    }
}

/// Spawns the hexagon under `parent`, `height` tall, each pool's count on it.
pub fn hexagon(parent: &mut ChildSpawnerCommands, materials: &mut Assets<PoolsMaterial>, height: Val) {
    let levels = Levels { shares: Vec4::ONE, health: HEALTH.to_linear().to_vec4(), endurance: ENDURANCE.to_linear().to_vec4() };
    parent.spawn((
        MaterialNode(materials.add(PoolsMaterial { levels })),
        Node {
            height,
            aspect_ratio: Some(ACROSS),
            flex_shrink: 0.,
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        Describes::default(),
    ))
    .with_children(|hexagon| {
        for (pool, size, colour) in [(Pool::Health, 18.0, Color::WHITE), (Pool::Endurance, 12.0, ENDURANCE.mix(&Color::WHITE, 0.6))] {
            hexagon.spawn((
                pool,
                Text::default(),
                TextFont { font_size: FontSize::Px(size), ..default() },
                TextColor(colour),
                TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK },
            ));
        }
    });
}

/// `drawn` a frame of `dt` nearer `share`, and there once it is as near as
/// can be told
fn eased(drawn: f32, share: f32, dt: f32) -> f32 {
    let next = crate::systems::ease(drawn, share, EASE, dt);
    if (next - share).abs() < NEAR { share } else { next }
}

/// Draws the viewed actor's pools: their shares, and as they change their
/// counts, with what each holds at most in what the hexagon describes.
pub fn update(
    viewed: Query<(&Health, &Endurance), With<Viewed>>,
    hexagon: Single<(&MaterialNode<PoolsMaterial>, &mut Describes)>,
    mut materials: ResMut<Assets<PoolsMaterial>>,
    mut labels: Query<(&Pool, &mut Text)>,
    mut counted: Local<Option<[(i32, i32); 2]>>,
    time: Res<Time>,
) {
    let Ok(pools) = viewed.single() else { return };
    let (material, mut describes) = hexagon.into_inner();

    if let Some(levels) = materials.get(&material.0).map(|material| material.levels) {
        let [health, endurance] = POOLS.map(|pool| pool.share(pools));
        let dt = time.delta_secs();
        let shares = Vec4::new(health, endurance, eased(levels.shares.z, health, dt), eased(levels.shares.w, endurance, dt));
        if shares != levels.shares {
            if let Some(mut material) = materials.get_mut(&material.0) {
                material.levels.shares = shares;
            }
        }
    }

    let counts = POOLS.map(|pool| {
        let (now, max) = pool.of(pools);
        (now as i32, max as i32)
    });
    if *counted == Some(counts) {
        return;
    }
    *counted = Some(counts);
    let [(health, most_health), (endurance, most_endurance)] = counts;
    describes.0 = format!("Health {health} / {most_health}\nEndurance {endurance} / {most_endurance}");
    for (pool, mut text) in &mut labels {
        text.0 = match pool {
            Pool::Health => health,
            Pool::Endurance => endurance,
        }.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pool_that_holds_nothing_at_most_is_empty() {
        let pools = (&Health { state: 30.0, max: 120.0 }, &Endurance { state: 0.0, max: 0.0 });
        assert_eq!(POOLS.map(|pool| pool.share(pools)), [0.25, 0.0]);
    }

    /// The hexagon is sent to the GPU as its shares change, so a share that
    /// only ever came nearer would send it for good.
    #[test]
    fn a_drawn_share_comes_to_its_pools_and_stays() {
        let mut drawn = 1.0;
        for _ in 0..240 {
            drawn = eased(drawn, 0.3, 1.0 / 60.0);
        }
        assert_eq!(drawn, 0.3);
        assert_eq!(eased(drawn, 0.3, 1.0 / 60.0), 0.3);
    }
}
