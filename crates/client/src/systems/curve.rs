//! The world's curve: everything drawn drops below the level ground by
//! the square of its distance from the camera, so the land ends at a
//! horizon. The drop is the shaders' (`shaders/curve.wesl`), on the way to
//! the screen and nowhere else; the map, the physics and the light stay
//! flat. This is the same rule for what is culled before it is drawn: a
//! thing's bounds stand where the shader will put it.

use bevy::{camera::{primitives::Aabb, visibility::RenderLayers}, math::{Affine3A, Vec3A}, prelude::*};

use crate::{plugins::water::SEA_LEVEL_Y, systems::closeup::CloseupCamera};

/// The radius the ground curves at, in world units. The reach
/// (`common_bevy::summary::REACH_WU`) is sized from it: nothing past the
/// reach shows over the horizon, `√(2·radius)·(√eye + √peak)` for a
/// camera over the tallest ground looking at the tallest ground. The
/// same number as `RADIUS` in
/// `shaders/curve.wesl` and `CURVE_RADIUS` in `shaders/ink.wesl`.
pub const RADIUS: f32 = 25_000.0;

/// How far below the level ground a point stands, `distance` over the
/// ground from the camera.
pub fn drop(distance: f32) -> f32 {
    distance * distance / (2.0 * RADIUS)
}

/// How far the nearest and the furthest drop of what stands `wide` about a
/// place `away` over the ground from the camera.
fn drops(away: f32, wide: f32) -> (f32, f32) {
    (drop((away - wide).max(0.0)), drop(away + wide))
}

/// Whether what stands in `bounds`, moved to `at`, shows over the sea's
/// horizon from `eye`: past where the line from the eye along the sea meets
/// the line from its top, the sea is in the way, or land standing on it.
pub fn over_horizon(bounds: &Aabb, at: Vec3A, eye: Vec3) -> bool {
    let ([x, y, z], [w, h, d]) = ((bounds.center + at).to_array(), bounds.half_extents.to_array());
    let near = ((x - eye.x) * (x - eye.x) + (z - eye.z) * (z - eye.z)).sqrt() - w - d;
    // How far off the sea's horizon is from a height over it
    let off = |height: f32| (2.0 * RADIUS * (height - SEA_LEVEL_Y).max(0.0)).sqrt();
    near <= off(eye.y) + off(y + h)
}

/// [`lowered`] for bounds that are moved to `at` and never turned: where
/// they are drawn from `eye`, in the world.
pub fn lowered_at(bounds: &Aabb, at: Vec3A, eye: Vec3) -> Aabb {
    let ([x, y, z], [w, h, d]) = ((bounds.center + at).to_array(), bounds.half_extents.to_array());
    let (near, far) = drops(((x - eye.x) * (x - eye.x) + (z - eye.z) * (z - eye.z)).sqrt(), w + d);
    Aabb { center: Vec3A::new(x, y - 0.5 * (near + far), z), half_extents: Vec3A::new(w, h + 0.5 * (far - near), d) }
}

/// Bounds in `frame`, lowered to hold what they hold once it is drawn from
/// `eye`: stretched down the world's vertical, wherever the frame turns it
/// and whatever the frame's scale, by the least and the most its corners
/// drop. A frame of no size has no measure to stretch them in, and leaves them.
pub fn lowered(bounds: &Aabb, frame: &Affine3A, eye: Vec3) -> Aabb {
    let inverse = frame.matrix3.inverse();
    if !inverse.is_finite() {
        return *bounds;
    }
    let centre = frame.transform_point3a(bounds.center);
    let away = Vec2::new(centre.x - eye.x, centre.z - eye.z).length();
    // No corner lies further over the ground from the middle than its
    // three half-extents laid end to end.
    let flat = |axis: Vec3A| Vec2::new(axis.x, axis.z).length();
    let wide = flat(frame.matrix3.x_axis) * bounds.half_extents.x
        + flat(frame.matrix3.y_axis) * bounds.half_extents.y
        + flat(frame.matrix3.z_axis) * bounds.half_extents.z;
    let (near, far) = drops(away, wide);
    // The world's up, a unit of it, in the frame's own measure.
    let up = inverse * Vec3A::Y;
    Aabb {
        center: bounds.center - up * (0.5 * (near + far)),
        half_extents: bounds.half_extents + up.abs() * (0.5 * (far - near)),
    }
}

/// A mesh's bounds as its mesh gave them, and as they were last lowered:
/// bounds found to be neither are its mesh's anew.
#[derive(Component)]
pub struct Curved {
    flat: Aabb,
    lowered: Aabb,
}

/// Lowers the bounds of every mesh on the world camera's layers to where
/// that camera sees it, before the view is culled by them. The closeup's
/// figure is on none of them: its own camera stands too near for a drop,
/// and lowered from the world's it would be culled from the closeup.
pub fn bound(
    mut commands: Commands,
    camera: Query<(&GlobalTransform, Option<&RenderLayers>), (With<Camera3d>, Without<CloseupCamera>)>,
    mut meshes: Query<(Entity, &mut Aabb, &GlobalTransform, Option<&mut Curved>, Option<&RenderLayers>), With<Mesh3d>>,
) {
    let Ok((eye, sees)) = camera.single().map(|(at, sees)| (at.translation(), sees.unwrap_or_default())) else { return };
    for (entity, mut bounds, frame, curved, layers) in &mut meshes {
        if !sees.intersects(layers.unwrap_or_default()) {
            continue;
        }
        let flat = match &curved {
            Some(curved) if curved.lowered == *bounds => curved.flat,
            _ => *bounds,
        };
        let lowered = lowered(&flat, &frame.affine(), eye);
        if *bounds != lowered {
            *bounds = lowered;
        }
        match curved {
            Some(mut curved) => *curved = Curved { flat, lowered },
            None => {
                commands.entity(entity).try_insert(Curved { flat, lowered });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// Every corner of bounds, dropped as the shader drops it, lies in the
    /// lowered bounds: in an upright frame and in one turned and scaled,
    /// as a disc in the sky is.
    #[test]
    fn lowered_bounds_hold_what_is_drawn() {
        let bounds = Aabb { center: Vec3A::new(1.0, 2.0, -3.0), half_extents: Vec3A::new(40.0, 5.0, 12.0) };
        let eye = Vec3::new(10.0, 300.0, -20.0);
        let frames = [
            Affine3A::from_translation(Vec3::new(30_000.0, 100.0, -9_000.0)),
            Affine3A::from_scale_rotation_translation(
                Vec3::splat(0.3),
                Quat::from_rotation_arc(Vec3::Z, Vec3::new(0.2, -0.6, 0.77).normalize()),
                Vec3::new(-8_000.0, 26_000.0, 34_000.0),
            ),
        ];
        for frame in frames {
            let lowered = lowered(&bounds, &frame, eye);
            let inverse = frame.inverse();
            for corner in 0..8 {
                let sign = Vec3A::new(
                    if corner & 1 == 0 { -1.0 } else { 1.0 },
                    if corner & 2 == 0 { -1.0 } else { 1.0 },
                    if corner & 4 == 0 { -1.0 } else { 1.0 },
                );
                let flat = frame.transform_point3a(bounds.center + bounds.half_extents * sign);
                let away = Vec2::new(flat.x - eye.x, flat.z - eye.z).length();
                let drawn = inverse.transform_point3a(flat - Vec3A::Y * drop(away));
                let off = (drawn - lowered.center).abs();
                let slack = lowered.half_extents * 1e-3 + Vec3A::splat(1e-2);
                assert!(off.cmple(lowered.half_extents + slack).all(), "corner {corner} at {drawn} outside {lowered:?}");
            }
        }
    }

    /// What is under the horizon is under the sea along the whole line to
    /// it, dropped as the shader drops both; what is over it is not.
    #[test]
    fn the_horizon_is_where_the_sea_comes_between() {
        let at = Vec3A::new(20_000.0, 0.0, 0.0);
        for (eye, top) in [(12.0, 20.0), (150.0, 20.0), (12.0, 160.0), (60.0, 60.0)] {
            let eye = Vec3::new(20_000.0, SEA_LEVEL_Y + eye, 0.0);
            let shows = |away: f32| over_horizon(&Aabb { center: Vec3A::new(away, SEA_LEVEL_Y + top - 1.0, 0.0), half_extents: Vec3A::new(0.0, 1.0, 0.0) }, at, eye);
            let clear = |away: f32| {
                let to = SEA_LEVEL_Y + top - drop(away);
                (1..1000).all(|k| {
                    let s = k as f32 / 1000.0;
                    eye.y + (to - eye.y) * s >= SEA_LEVEL_Y - drop(away * s)
                })
            };
            let ends = (1..500).map(|k| k as f32 * 10.0).find(|&away| !shows(away)).expect("nothing shows for ever");
            assert!(clear(ends - 20.0), "eye {eye}, top {top}: hidden at {ends} and in sight there");
            assert!(!clear(ends + 20.0), "eye {eye}, top {top}: in sight at {ends} and under the sea there");
        }
    }

    /// An upright frame of unit scale lowers its bounds straight down.
    #[test]
    fn an_upright_frame_lowers_straight_down() {
        let bounds = Aabb { center: Vec3A::ZERO, half_extents: Vec3A::new(10.0, 4.0, 10.0) };
        let lowered = lowered(&bounds, &Affine3A::from_translation(Vec3::new(20_000.0, 0.0, 0.0)), Vec3::ZERO);
        assert!(lowered.center.y < 0.0 && lowered.center.x == 0.0 && lowered.center.z == 0.0);
        assert!(lowered.half_extents.y > 4.0 && lowered.half_extents.x == 10.0 && lowered.half_extents.z == 10.0);
        // And told in the world, they are the same bounds
        let at = lowered_at(&bounds, Vec3A::new(20_000.0, 0.0, 0.0), Vec3::ZERO);
        assert!(at.center.abs_diff_eq(lowered.center + Vec3A::new(20_000.0, 0.0, 0.0), 1e-2) && at.half_extents.abs_diff_eq(lowered.half_extents, 1e-2));
    }

    /// What is drawn at no size for a while, a glint gone out, has no measure to be
    /// lowered in, and is seen again once it has one.
    #[test]
    fn what_has_no_size_keeps_its_bounds() {
        let flat = Aabb { center: Vec3A::new(0.0, 1.0, 0.0), half_extents: Vec3A::ONE };
        let eye = Vec3::new(500.0, 0.0, 0.0);
        let sized = |scale: f32| lowered(&flat, &Affine3A::from_scale(Vec3::splat(scale)), eye);
        assert_eq!(sized(0.0), flat);
        assert!(sized(0.1).center.is_finite() && sized(0.1).center.y < flat.center.y);
    }

    /// The closeup's figure keeps its bounds wherever the world's camera
    /// stands, which sees the world's meshes and not it.
    #[test]
    fn what_the_camera_does_not_see_keeps_its_bounds() {
        let flat = Aabb { center: Vec3A::new(0.0, 1.0, 0.0), half_extents: Vec3A::ONE };
        let mut world = World::new();
        world.spawn((Camera3d::default(), GlobalTransform::from_xyz(500.0, 0.0, 0.0)));
        let mesh = (Mesh3d::default(), flat, GlobalTransform::IDENTITY);
        let [seen, staged] = [world.spawn(mesh.clone()).id(), world.spawn((mesh, RenderLayers::layer(1))).id()];
        world.run_system_once(bound).unwrap();
        assert!(world.get::<Aabb>(seen).unwrap().center.y < flat.center.y);
        assert_eq!(*world.get::<Aabb>(staged).unwrap(), flat);
    }
}
