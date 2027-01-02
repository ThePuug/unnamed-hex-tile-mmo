use bevy::prelude::*;
use crate::plugins::shell::Stays;
use crate::systems::{action_bar, aim, bag_panel, character_panel, character_panel_respec, closeup, skills_panel, combat_ui, compass, drop_panel, equipment_panel, levels, nameplate, pools, shortcuts, status_marks, target_frame, target_indicator, text_box, ui};

/// The game's UI: the panels, the HUD, the target rings and the combat
/// feedback drawn over the world.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(UiMaterialPlugin::<pools::PoolsMaterial>::default());
        app.init_resource::<character_panel::CharacterPanelState>();
        app.init_resource::<closeup::Turn>();
        app.init_resource::<closeup::Said>();
        app.add_systems(OnEnter(crate::plugins::shell::Stage::Connecting), closeup::clear);
        app.add_observer(character_panel::part);
        app.of_the_character(bag_panel::BagCursor::default);
        app.of_the_character(drop_panel::DropChoice::default);
        app.of_the_world(text_box::TextBox::default);

        app.add_systems(
            Startup,
            (
                ui::setup.after(crate::systems::camera::setup),
                closeup::setup,
                character_panel::setup,
                action_bar::setup.after(crate::systems::camera::setup),
                compass::setup.after(crate::systems::camera::setup),
                target_frame::setup.after(crate::systems::camera::setup),
                combat_ui::setup_health_bars.after(crate::systems::camera::setup),
                text_box::setup.after(crate::systems::camera::setup),
                shortcuts::setup.after(crate::systems::camera::setup),
                aim::setup_offer,
            ),
        );

        app.add_systems(Update, ui::update);
        app.add_systems(Update, (compass::sync_dens, compass::sync_wagons, compass::update));
        app.add_systems(Update, ui::scale_to_window);
        app.add_systems(Update, shortcuts::update);
        app.add_systems(Update, pools::update);
        app.add_systems(Startup, levels::setup);
        app.add_systems(Update, ((levels::do_experience, levels::update).chain(), levels::rise));
        app.add_systems(PostUpdate, levels::shine.in_set(crate::systems::camera::Follows));
        app.add_systems(Update, (action_bar::do_queued, action_bar::sync_loadout, action_bar::update).chain());
        app.add_systems(Update, target_frame::update);
        app.add_systems(Update, (status_marks::mark, status_marks::update_rows).chain());
        app.insert_gizmo_config(target_indicator::TargetGizmos, target_indicator::config());
        app.add_systems(Update, (target_indicator::update, crate::systems::telegraph::update));

        // Over where the actors are drawn this frame, seen from where the
        // camera stands in it
        app.add_systems(PostUpdate, (combat_ui::update_floating_text, combat_ui::update_world_bars, combat_ui::update_guard, combat_ui::update_activation_bars, nameplate::update, aim::offer).before(bevy::ui::UiSystems::Prepare));

        // Character panel systems
        app.add_systems(
            Update,
            (
                character_panel::toggle_panel,
                character_panel::update_tabs,
                equipment_panel::handle_numpad,
                equipment_panel::rebuild_bag,
                bag_panel::update,
                equipment_panel::update_bag,
                equipment_panel::update_slots,
                closeup::show,
                (closeup::hear, closeup::stand).chain(),
                closeup::activate,
                (closeup::turn, closeup::frame),
                character_panel::update_attributes,
                character_panel::update_pair_cursor,
                character_panel::update_apply_label,
                character_panel_respec::handle_numpad,
                character_panel_respec::handle_respec_confirmed,
                character_panel_respec::toggle_apply_label,
            ),
        );
        app.add_systems(Update, (skills_panel::handle_numpad, skills_panel::place, skills_panel::handle_loadout_taken, skills_panel::sync_bar, skills_panel::update, skills_panel::update_card).chain());

        app.add_systems(Update, (crate::systems::mounts_panel::do_mounts, crate::systems::mounts_panel::list, crate::systems::mounts_panel::handle_numpad, crate::systems::mounts_panel::update, crate::systems::mounts_panel::update_beside).chain());

        // Dropping from the bag
        app.add_systems(Update, (bag_panel::handle_numpad, (drop_panel::handle_keys, drop_panel::update).chain()));

        app.add_systems(Update, (text_box::hear, text_box::fade, text_box::draw, text_box::scroll).chain());
    }
}
