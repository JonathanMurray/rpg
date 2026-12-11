use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use macroquad::color::{Color, BLACK, LIGHTGRAY, MAGENTA, RED, WHITE, YELLOW};
use macroquad::input::{
    is_key_down, is_key_pressed, is_mouse_button_down, is_mouse_button_pressed, mouse_position,
    KeyCode, MouseButton,
};
use macroquad::math::{vec2, Rect};
use macroquad::miniquad::window::screen_size;
use macroquad::miniquad::{
    BlendFactor, BlendState, BlendValue, Equation, PipelineParams, ShaderSource, UniformDesc,
    UniformType,
};
use macroquad::shapes::draw_rectangle;
use macroquad::text::{draw_text, draw_text_ex, measure_text, Font, TextParams};
use macroquad::texture::{draw_texture_ex, render_target, DrawTextureParams, Texture2D};
use macroquad::window::{next_frame, request_new_screen_size, screen_height, set_fullscreen};
use macroquad::window::{screen_width, Conf};

use rpg::base_ui::{
    draw_text_crisp, Align, Checkbox, Container, Element, LayoutDirection, Style, TextLine,
};
use rpg::core::{Character, CharacterId, HandType, Party, SpriteVariant};

use rpg::drawing::{draw_loading_text, draw_loading_text_progress};
use rpg::game_ui::{draw_rectangle_lines2, UiState};
use rpg::game_ui_connection::{DebugEvent, QUIT_WITH_ESCAPE};
use rpg::grid::{ControlPoint, GameGrid};
use rpg::init_fight_map::GameInitState;
use rpg::map_data::{create_character, create_game_grid, CharacterData, CharacterType, MapData};
use rpg::pathfind::{Elevation, Occupation};
use rpg::resources::{
    draw_character_sprite, init_core_game, EquipmentSpriteId, GameResources, SpriteHighlight,
};
use rpg::resources::{
    load_and_init_static_resources, terrain_atlas_area, LiquidType, Sprite, TerrainId,
    WaterOrientation,
};
use rpg::shaders::{Shaders, SHADERS};
use rpg::sounds::SoundPlayer;

use clap::Parser;

const DEFAULT_FILENAME: &str = "test2.json";

/// Map editor
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Disable sound
    #[arg(short, long)]
    mute: bool,

    /// Which map/fight to edit
    map_file: Option<String>,

    /// Disable ability costs
    #[arg(short, long)]
    cheat: bool,

    /// Immediately start the fight
    #[arg(long)]
    start: bool,

    /// Start with smaller window size
    #[arg(long)]
    small: bool,
}

#[macroquad::main(window_conf)]
async fn main() {
    let args = Args::parse();

    let filepath = format!(
        "maps/{}",
        args.map_file.unwrap_or(DEFAULT_FILENAME.to_string())
    );

    set_fullscreen(true);
    // Give the backend enough time to enter fullscreen, so that we can determine monitor resolution
    for _ in 0..2 {
        next_frame().await;
    }
    let monitor_size = screen_size();
    set_fullscreen(false);
    let desired_screen_size = if args.small {
        (monitor_size.0 * 0.7, monitor_size.1 - 100.0)
    } else {
        (monitor_size.0 - 50.0, monitor_size.1 - 100.0)
    };
    request_new_screen_size(desired_screen_size.0, desired_screen_size.1);

    draw_loading_text_progress("Loading resources", Some((0, 2))).await;
    let resources = GameResources::load().await;

    draw_loading_text_progress("Loading resources", Some((1, 2))).await;
    load_and_init_static_resources().await;

    draw_loading_text("Loading map").await;
    let mut map_data = MapData::load_from_file(&filepath);

    let sounds_enabled = !args.mute;

    let sound_player = if sounds_enabled {
        SoundPlayer::load_with_progress(async |i, total| {
            draw_loading_text_progress("Loading sounds", Some((i, total))).await;
        })
        .await
    } else {
        SoundPlayer::noop()
    };

    let party = Rc::new(Party {
        money: Cell::new(8),
        stash: Default::default(),
    });

    let mut game_grid = create_game_grid(&map_data, sound_player.clone(), &resources, &party);

    let mut sidebar = Sidebar::new(resources.terrain_atlas.clone(), resources.sprites.clone());
    let show_grid = Rc::new(Cell::new(false));
    let snap_to_grid = Rc::new(Cell::new(true));
    let settings = build_settings(
        &resources.big_font,
        &resources.simple_font,
        sound_player.clone(),
        Rc::clone(&show_grid),
        Rc::clone(&snap_to_grid),
    );

    let mut has_unsaved_changes = false;

    let mut inspect_target = None;

    let mut character_editor: Option<Container> = None;

    if args.start {
        run_fight(
            &mut game_grid,
            args.cheat,
            resources.clone(),
            sound_player.clone(),
            &map_data,
            &party,
        )
        .await;
    }

    loop {
        next_frame().await;
        let draw_control_points = true;
        let grid_outcome = game_grid.draw(
            true,
            &mut UiState::Idle {
                recently_committed_action: None,
            },
            true,
            None,
            (0, 0),
            draw_control_points,
        );
        if show_grid.get() {
            game_grid.draw_debug_cells();
        }

        if let Some(new_inspect_target) = grid_outcome.switched_inspect_target {
            inspect_target = new_inspect_target;
            if let Some(id) = inspect_target {
                let char = game_grid.characters.get(&id).unwrap();
                character_editor = Some(build_character_editor(
                    &resources.big_font,
                    &resources.simple_font,
                    char,
                ));
            } else {
                character_editor = None;
            }
        }

        sidebar.draw();
        settings.draw(0.0, screen_height() - settings.size().1);

        {
            let mut file_text = filepath.clone();
            if has_unsaved_changes {
                file_text.push_str(" (*)");
            }
            draw_debug_text(&file_text, &resources.simple_font, 0.0, 32);
        }

        let mut mouse_grid_pos = game_grid.mouse_grid_pos();

        {
            let mut text = format!("{:?}", mouse_grid_pos);
            if let Some(collision) = game_grid
                .pathfind_grid
                .check_collision(None, mouse_grid_pos)
            {
                text.push_str(&format!("  {:?}", collision));
            } else {
                text.push_str("  -");
            }
            if let Some(elevation) = game_grid.pathfind_grid.elevation(mouse_grid_pos) {
                text.push_str(&format!("  {:?}", elevation));
            } else {
                text.push_str("  -");
            }
            if let Some(cp) = game_grid
                .pathfind_grid
                .control_points()
                .get(&mouse_grid_pos)
            {
                text.push_str(&format!("  [{:?}]", cp));
            }
            draw_debug_text(&text, &resources.simple_font, screen_height() - 40.0, 16);
        }

        if snap_to_grid.get() {
            // Snap to 'large grid' (3x3 squares)
            mouse_grid_pos = (
                (mouse_grid_pos.0 / 3) * 3 + 1,
                (mouse_grid_pos.1 / 3) * 3 + 1,
            );
        }

        let snapped_mouse_screen_pos = game_grid.grid_pos_to_screen(mouse_grid_pos);

        let settings_hovered = settings
            .last_drawn_rectangle
            .get()
            .contains(mouse_position().into());
        let char_editor_hovered = character_editor
            .as_ref()
            .map(|container| {
                container
                    .last_drawn_rectangle
                    .get()
                    .contains(mouse_position().into())
            })
            .unwrap_or(false);

        let cell_w = game_grid.cell_w();

        if !sidebar.hovered && !settings_hovered && !char_editor_hovered {
            if let Some(action) = sidebar.action() {
                let entity_size = game_grid.default_entity_draw_size();

                let rect = Rect::new(
                    snapped_mouse_screen_pos.0 - cell_w,
                    snapped_mouse_screen_pos.1 - cell_w,
                    entity_size.0,
                    entity_size.1,
                );

                match action {
                    EditorAction::PlaceBackground(terrain_id) => {
                        draw_rectangle(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            Color::new(0.0, 0.0, 0.0, 0.3),
                        );
                        game_grid.draw_terrain(*terrain_id, snapped_mouse_screen_pos);
                    }
                    EditorAction::PlaceElevation(elevation) => {
                        draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, 3.0, RED);
                        let text = format!("{:?}", elevation);
                        draw_text(
                            text,
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            16.0,
                            WHITE,
                        );
                    }
                    EditorAction::PlaceTerrain(terrain_id) => {
                        draw_rectangle(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            Color::new(0.0, 0.0, 0.0, 0.3),
                        );
                        game_grid.draw_terrain(*terrain_id, snapped_mouse_screen_pos);

                        let (mut xs, mut ys) = terrain_id.occupied_cells().unwrap();
                        let left =
                            snapped_mouse_screen_pos.0 + xs.clone().next().unwrap() as f32 * cell_w;
                        let right = snapped_mouse_screen_pos.0
                            + (xs.next_back().unwrap() + 1) as f32 * cell_w;
                        let top =
                            snapped_mouse_screen_pos.1 + ys.clone().next().unwrap() as f32 * cell_w;
                        let bot = snapped_mouse_screen_pos.1
                            + (ys.next_back().unwrap() + 1) as f32 * cell_w;
                        draw_rectangle_lines2(left, top, right - left, bot - top, 4.0, RED);
                    }

                    EditorAction::PlaceDecoration(terrain_id) => {
                        draw_rectangle(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            Color::new(0.0, 0.0, 0.0, 0.3),
                        );
                        game_grid.draw_terrain(*terrain_id, snapped_mouse_screen_pos);
                    }

                    EditorAction::PlaceSurface(terrain_id) => {
                        draw_rectangle(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            Color::new(0.0, 0.0, 0.0, 0.3),
                        );
                        game_grid.draw_terrain(*terrain_id, snapped_mouse_screen_pos);
                    }

                    EditorAction::PlaceCharacter(id) => {
                        draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, 3.0, YELLOW);
                        draw_text(
                            format!("{:?}", id),
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            16.0,
                            WHITE,
                        );
                    }
                    EditorAction::PlaceControlPoint(control_point) => {
                        draw_rectangle_lines2(
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            cell_w,
                            cell_w,
                            3.0,
                            YELLOW,
                        );
                        draw_text(
                            format!("{:?}", control_point),
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            16.0,
                            WHITE,
                        );
                    }

                    EditorAction::EraseTerrain
                    | EditorAction::EraseElevation
                    | EditorAction::EraseBackground
                    | EditorAction::EraseDecoration
                    | EditorAction::EraseSurface => {
                        draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, 3.0, RED);
                        draw_text(
                            "Erase",
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            16.0,
                            WHITE,
                        );
                    }

                    EditorAction::EraseControlPoint => {
                        draw_rectangle_lines2(
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            cell_w,
                            cell_w,
                            3.0,
                            YELLOW,
                        );
                        draw_text(
                            "Erase",
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            16.0,
                            WHITE,
                        );
                    }
                    EditorAction::EditCharacter => {
                        draw_text(
                            "Edit",
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            16.0,
                            WHITE,
                        );
                    }
                    EditorAction::MoveCharacter(maybe_id) => match maybe_id.get() {
                        Some(_) => {
                            draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, 3.0, YELLOW);
                            draw_text(
                                "Move",
                                snapped_mouse_screen_pos.0,
                                snapped_mouse_screen_pos.1,
                                16.0,
                                WHITE,
                            );
                        }
                        None => {
                            draw_text(
                                "Select",
                                snapped_mouse_screen_pos.0,
                                snapped_mouse_screen_pos.1,
                                16.0,
                                WHITE,
                            );
                        }
                    },
                    EditorAction::RemoveCharacter => {
                        draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, 3.0, RED);
                        draw_text(
                            "Remove",
                            snapped_mouse_screen_pos.0,
                            snapped_mouse_screen_pos.1,
                            16.0,
                            WHITE,
                        );
                    }
                }

                if is_mouse_button_down(MouseButton::Left) {
                    let pos = mouse_grid_pos;
                    match action {
                        EditorAction::PlaceBackground(terrain_id) => {
                            game_grid.background.insert(pos, *terrain_id);
                            map_data.background.insert(pos, *terrain_id);
                            has_unsaved_changes = true;
                        }
                        EditorAction::PlaceElevation(elevation) => {
                            if game_grid.editor_add_elevation(pos, *elevation) {
                                assert_eq!(map_data.elevation.get(&pos), None);
                                map_data.elevation.insert(pos, *elevation);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::PlaceTerrain(terrain_id) => {
                            if game_grid.editor_add_terrain(pos, *terrain_id) {
                                assert_eq!(map_data.terrain_objects.get(&pos), None);
                                map_data.terrain_objects.insert(pos, *terrain_id);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::PlaceDecoration(terrain_id) => {
                            if game_grid.editor_add_decoration(pos, *terrain_id) {
                                map_data.decorations.insert(pos, *terrain_id);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::PlaceSurface(terrain_id) => {
                            if game_grid.editor_add_surface(pos, *terrain_id) {
                                map_data.surfaces.insert(pos, *terrain_id);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::PlaceCharacter(char_type) => {
                            if game_grid
                                .pathfind_grid
                                .is_free(Occupation::Character(u32::MAX), pos)
                            {
                                let max_id =
                                    game_grid.characters.keys().copied().max().unwrap_or(0);
                                let char_data = CharacterData::base(*char_type, pos);
                                let char =
                                    create_character(pos, &char_data, Some(&party), max_id + 1);
                                game_grid
                                    .pathfind_grid
                                    .set_occupied(pos, Occupation::Character(char.id()));
                                game_grid.editor_add_character(char.id(), Rc::clone(&char));
                                map_data.characters.push(char_data.clone());
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::PlaceControlPoint(control_point) => {
                            if game_grid.editor_add_control_point(pos, *control_point) {
                                map_data.control_points.insert(pos, *control_point);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::EraseBackground => {
                            if game_grid.background.contains_key(&pos) {
                                game_grid.background.swap_remove(&pos);
                                map_data.background.swap_remove(&pos);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::EraseElevation => {
                            if game_grid.editor_remove_elevation(pos) {
                                map_data.elevation.swap_remove(&pos);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::EraseTerrain => {
                            if let Some(t) = game_grid.terrain_objects.get(&pos) {
                                game_grid
                                    .pathfind_grid
                                    .remove_occupied(pos, Occupation::Terrain(*t));
                                game_grid.terrain_objects.swap_remove(&pos);
                                game_grid.refresh_tiles_and_pathfind_grid();

                                map_data.terrain_objects.swap_remove(&pos);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::EraseDecoration => {
                            if game_grid.editor_remove_decoration(pos) {
                                map_data.decorations.swap_remove(&pos);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::EraseSurface => {
                            if game_grid.editor_remove_surface(pos) {
                                map_data.surfaces.swap_remove(&pos);
                                has_unsaved_changes = true;
                            }
                        }
                        EditorAction::EraseControlPoint => {
                            // TODO
                            game_grid.control_points.swap_remove(&pos);
                            map_data.control_points.swap_remove(&pos);
                            game_grid
                                .pathfind_grid
                                .control_points
                                .borrow_mut()
                                .remove(&pos);
                            has_unsaved_changes = true;
                        }
                        EditorAction::EditCharacter => {
                            // It's taken care of by tracking the game grid's inspect target
                        }
                        EditorAction::MoveCharacter(maybe_id) => {
                            if let Some(char_id) = maybe_id.get() {
                                let char = game_grid.characters.get(&char_id).unwrap();
                                if game_grid
                                    .pathfind_grid
                                    .is_free(Occupation::Character(char.id()), pos)
                                {
                                    game_grid.pathfind_grid.remove_occupied(
                                        char.pos(),
                                        Occupation::Character(char.id()),
                                    );

                                    let char_data = map_data
                                        .characters
                                        .iter_mut()
                                        .find(|ch| ch.pos == char.pos())
                                        .unwrap();
                                    char_data.pos = pos;

                                    char.position.set(pos);
                                    game_grid
                                        .pathfind_grid
                                        .set_occupied(pos, Occupation::Character(char.id()));
                                    has_unsaved_changes = true;
                                }
                            }

                            maybe_id.set(inspect_target);
                        }
                        EditorAction::RemoveCharacter => {
                            // Game must have at least 1 character at all times
                            if game_grid.characters.len() > 1 {
                                let char_id = game_grid
                                    .characters
                                    .values()
                                    .find(|ch| ch.pos() == pos)
                                    .map(|ch| ch.id());
                                if let Some(id) = char_id {
                                    game_grid.editor_remove_character(id);

                                    map_data.characters.retain(|ch| ch.pos != pos);
                                    has_unsaved_changes = true;
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(character_editor) = &character_editor {
            if sidebar.action() == Some(&EditorAction::EditCharacter) {
                character_editor.draw(
                    screen_width() / 2.0,
                    screen_height() - character_editor.size().1 - 10.0,
                );
            }
        }

        if is_key_pressed(KeyCode::Space) {
            run_fight(
                &mut game_grid,
                args.cheat,
                resources.clone(),
                sound_player.clone(),
                &map_data,
                &party,
            )
            .await;
        }

        if is_key_down(KeyCode::LeftControl) && is_key_pressed(KeyCode::S) {
            map_data.save_to_file(&filepath);
            has_unsaved_changes = false;
        }
    }
}

async fn run_fight(
    game_grid: &mut GameGrid,
    cheat: bool,
    resources: GameResources,
    sound_player: SoundPlayer,
    map_data: &MapData,
    party: &Rc<Party>,
) {
    println!("Running game ...");
    QUIT_WITH_ESCAPE.store(true, Ordering::SeqCst);

    let active_character_id = game_grid
        .characters
        .values()
        .find(|ch| ch.player_controlled())
        .unwrap()
        .id();

    if cheat {
        for ch in game_grid.characters.values() {
            if ch.player_controlled() {
                ch.cheat_ignore_costs.set(true);
            }
        }
    }

    let init_state = GameInitState {
        characters: game_grid.characters.values().cloned().collect(),
        active_character_id,
        pathfind_grid: game_grid.pathfind_grid.clone(),
        background: game_grid.background.clone(),
        terrain_objects: game_grid.terrain_objects.clone(),
        decorations: game_grid.decorations.clone(),
        surfaces: game_grid.surfaces.clone(),
        control_points: game_grid.control_points.clone(),
    };

    let core_game = init_core_game(resources.clone(), sound_player.clone(), init_state);

    match core_game.run().await {
        Ok(_chars) => println!("Game ended naturally"),
        Err(_) => println!("User quit from game"),
    }

    // Restore the original map state, so that we can keep editing
    *game_grid = create_game_grid(map_data, sound_player, &resources, party);
}

fn draw_debug_text(file_text: &str, font: &Font, y: f32, font_size: u16) {
    let dim = measure_text(file_text, Some(font), font_size, 1.0);
    draw_rectangle(
        screen_width() / 2.0 - dim.width / 2.0,
        y,
        dim.width,
        25.0,
        BLACK,
    );
    draw_text_ex(
        file_text,
        screen_width() / 2.0 - dim.width / 2.0,
        y + 20.0,
        TextParams {
            font: Some(font),
            font_size,
            color: WHITE,
            ..Default::default()
        },
    );
}

struct Sidebar {
    terrain_atlas: Texture2D,
    sprites: HashMap<EquipmentSpriteId, Sprite>,
    selected_section_idx: usize,
    selected_action_idx: Option<usize>,
    hovered: bool,
    sections: Vec<(&'static str, Vec<EditorAction>)>,
}

#[derive(Clone, PartialEq)]
enum EditorAction {
    PlaceBackground(TerrainId),
    PlaceElevation(Elevation),
    PlaceTerrain(TerrainId),
    PlaceDecoration(TerrainId),
    PlaceSurface(TerrainId),
    PlaceCharacter(CharacterType),
    PlaceControlPoint(ControlPoint),
    EraseBackground,
    EraseElevation,
    EraseTerrain,
    EraseDecoration,
    EraseSurface,
    EraseControlPoint,
    EditCharacter,
    MoveCharacter(Cell<Option<CharacterId>>),
    RemoveCharacter,
}

const ICON_W: f32 = 64.0;

impl Sidebar {
    fn new(terrain_atlas: Texture2D, sprites: HashMap<EquipmentSpriteId, Sprite>) -> Self {
        let backgrounds = [
            TerrainId::Floor,
            TerrainId::Floor2,
            TerrainId::Floor3,
            TerrainId::Floor4,
            TerrainId::Floor5,
            TerrainId::Floor6,
            TerrainId::Floor7,
            TerrainId::Floor8,
            TerrainId::Floor9,
            TerrainId::Floor10,
            TerrainId::Grass,
            TerrainId::Grass2,
            TerrainId::Grass3,
            TerrainId::Grass4,
            TerrainId::Dirt,
        ];

        let mut background_actions: Vec<EditorAction> = backgrounds
            .iter()
            .map(|t| EditorAction::PlaceBackground(*t))
            .collect();
        background_actions.push(EditorAction::EraseBackground);
        let background_section = ("Background", background_actions);

        let elevation_actions = vec![
            EditorAction::PlaceElevation(Elevation::High),
            EditorAction::PlaceElevation(Elevation::Wall),
            EditorAction::EraseElevation,
        ];
        let elevation_section = ("Elevation", elevation_actions);

        let terrain_objects = [
            TerrainId::Bush,
            TerrainId::DeadBush,
            TerrainId::Boulder2,
            TerrainId::TreeStump,
            TerrainId::Table,
            TerrainId::Cauldron,
            TerrainId::Cauldron2,
            TerrainId::Chest,
            TerrainId::FenceHor,
            TerrainId::TombStone,
            TerrainId::SmallObstacle,
            TerrainId::BarrelsObstacle,
            TerrainId::BarrelsObstacle2,
            TerrainId::BarrelsObstacle3,
            TerrainId::BarrelsObstacle4,
            TerrainId::SackObstacle,
            TerrainId::BoxesObstacle,
        ];
        let mut terrain_actions: Vec<EditorAction> = terrain_objects
            .iter()
            .map(|t| EditorAction::PlaceTerrain(*t))
            .collect();
        terrain_actions.push(EditorAction::EraseTerrain);
        let terrain_section = ("Terrain", terrain_actions);

        let decorations = [
            TerrainId::DirtMound,
            TerrainId::GroundBorderEast,
            TerrainId::GroundBorderNorth,
            TerrainId::BookShelf,
            TerrainId::WineShelf,
            TerrainId::Barrel,
            TerrainId::HangingWeapons,
            TerrainId::HangingWeapons2,
            TerrainId::WallPainting,
            TerrainId::WallPainting2,
            TerrainId::WallFlag,
            TerrainId::WallWindow,
            TerrainId::WallWindow2,
            TerrainId::WallWindow2Left,
            TerrainId::WallWindow2Right,
            TerrainId::Torch,
            TerrainId::Lantern,
            TerrainId::WallPlant,
            TerrainId::SmallStone,
            TerrainId::FloorDrain,
            TerrainId::WallOpeningNorth,
            TerrainId::WallOpeningEast,
            TerrainId::WallOpeningWest,
            TerrainId::Mat,
            TerrainId::SuitOfArmor,
            TerrainId::AnimalHead,
            TerrainId::FoodPlate,
            TerrainId::FoodPlate2,
            TerrainId::Staircase,
            TerrainId::StaircaseLeft,
            TerrainId::StaircaseTall,
        ];
        let mut decoration_actions: Vec<EditorAction> = decorations
            .iter()
            .map(|t| EditorAction::PlaceDecoration(*t))
            .collect();
        decoration_actions.push(EditorAction::EraseDecoration);
        let decoration_section = ("Decorations", decoration_actions);

        let surfaces = [
            TerrainId::SpikesSingleCell,
            TerrainId::FireSurfaceSingleCell,
            TerrainId::NewWater(WaterOrientation::NorthEast, LiquidType::Water),
        ];
        let mut surface_actions: Vec<EditorAction> = surfaces
            .iter()
            .map(|t| EditorAction::PlaceSurface(*t))
            .collect();
        surface_actions.push(EditorAction::EraseSurface);
        let surface_section = ("Surface", surface_actions);

        let character_actions = vec![
            EditorAction::PlaceCharacter(CharacterType::Bob),
            EditorAction::PlaceCharacter(CharacterType::Alice),
            EditorAction::PlaceCharacter(CharacterType::Clara),
            EditorAction::PlaceCharacter(CharacterType::SkeletonLeader),
            EditorAction::PlaceCharacter(CharacterType::Skeleton),
            EditorAction::PlaceCharacter(CharacterType::SkeletonBoss),
            EditorAction::PlaceCharacter(CharacterType::Draug),
            EditorAction::PlaceCharacter(CharacterType::Lootgoblin),
            EditorAction::PlaceCharacter(CharacterType::Pyromaniac),
            EditorAction::PlaceCharacter(CharacterType::GhoulMelee),
            EditorAction::PlaceCharacter(CharacterType::Scoundrel),
            EditorAction::PlaceCharacter(CharacterType::Bruiser),
            EditorAction::PlaceCharacter(CharacterType::Spider),
            EditorAction::PlaceCharacter(CharacterType::BlueMage),
            EditorAction::PlaceCharacter(CharacterType::BrownMage),
            EditorAction::PlaceCharacter(CharacterType::Ogre),
            EditorAction::PlaceCharacter(CharacterType::Huldra),
            EditorAction::PlaceCharacter(CharacterType::Enslaved),
            EditorAction::EditCharacter,
            EditorAction::MoveCharacter(Cell::new(None)),
            EditorAction::RemoveCharacter,
        ];
        let character_section = ("Characters", character_actions);

        let control_actions = vec![
            EditorAction::PlaceControlPoint(ControlPoint::Exit),
            EditorAction::PlaceControlPoint(ControlPoint::Spawn),
            EditorAction::EraseControlPoint,
        ];
        let control_section = ("Control points", control_actions);

        let sections = vec![
            background_section,
            elevation_section,
            terrain_section,
            decoration_section,
            surface_section,
            character_section,
            control_section,
        ];

        Self {
            terrain_atlas,
            sprites,
            sections,
            selected_section_idx: 0,
            selected_action_idx: None,
            hovered: false,
        }
    }

    fn draw(&mut self) {
        self.hovered = false;
        let mut section_y = 20.0;
        for (section_i, (section_label, actions)) in self.sections.iter().enumerate() {
            if let Some(i) = self.selected_action_idx {
                if is_key_pressed(KeyCode::Left) {
                    self.selected_action_idx =
                        Some(((i as i32 - 1).rem_euclid(actions.len() as i32)) as usize);
                } else if is_key_pressed(KeyCode::Right) {
                    self.selected_action_idx =
                        Some(((i as i32 + 1).rem_euclid(actions.len() as i32)) as usize);
                }
            }

            let cols = 8;
            let rows = (actions.len() as f32 / cols as f32).ceil() as u32;
            let margin = 4.0;
            let pad = 10.0;

            let section_w = pad * 2.0 + cols as f32 * ICON_W + (cols - 1) as f32 * margin;
            let section_h = pad * 2.0 + rows as f32 * ICON_W + (rows - 1) as f32 * margin;

            let mouse_pos = mouse_position();
            let section_hovered =
                Rect::new(0.0, section_y, section_w, section_h).contains(mouse_pos.into());
            self.hovered |= section_hovered;

            draw_text_ex(
                section_label,
                0.0,
                section_y,
                TextParams {
                    color: WHITE,
                    font_size: 16,
                    ..Default::default()
                },
            );

            draw_rectangle(
                0.0,
                section_y,
                section_w,
                section_h,
                Color::new(0.0, 0.0, 0.0, 0.5),
            );

            for (action_i, action) in actions.iter().enumerate() {
                let col = action_i % cols;
                let x = pad + col as f32 * (ICON_W + margin);
                let row = action_i / cols;
                let y = section_y + pad + row as f32 * (ICON_W + margin);
                if is_mouse_button_pressed(MouseButton::Left)
                    && Rect::new(x, y, ICON_W, ICON_W).contains(mouse_pos.into())
                {
                    self.selected_section_idx = section_i;
                    self.selected_action_idx = Some(action_i);
                }
                let bg = if self.selected_section_idx == section_i
                    && self.selected_action_idx == Some(action_i)
                {
                    YELLOW
                } else {
                    WHITE
                };
                draw_rectangle(x, y, ICON_W, ICON_W, bg);
                match action {
                    EditorAction::PlaceElevation(elevation) => {
                        self.draw_icon_text(&format!("{:?}", elevation), (x, y));
                    }
                    EditorAction::PlaceBackground(terrain_id) => {
                        self.draw_terrain_icon(x, y, terrain_id);
                    }
                    EditorAction::PlaceTerrain(terrain_id) => {
                        self.draw_terrain_icon(x, y, terrain_id);
                    }
                    EditorAction::PlaceDecoration(terrain_id) => {
                        self.draw_terrain_icon(x, y, terrain_id);
                    }
                    EditorAction::PlaceSurface(terrain_id) => {
                        self.draw_terrain_icon(x, y, terrain_id);
                    }
                    EditorAction::PlaceCharacter(char_type) => {
                        draw_character_sprite(
                            (x, y),
                            char_type.sprite_id(),
                            SpriteVariant::Idle,
                            SpriteHighlight::Regular,
                            DrawTextureParams {
                                dest_size: Some((ICON_W, ICON_W).into()),
                                ..Default::default()
                            },
                            WHITE,
                        );
                        /*
                        draw_texture_ex(
                            &self.sprites[&char_type.sprite_id()].regular,
                            x,
                            y,
                            WHITE,
                            DrawTextureParams {
                                dest_size: Some((ICON_W, ICON_W).into()),
                                ..Default::default()
                            },
                        );
                         */
                        let text = format!("{:?}", char_type);
                        let font_size = 16;
                        let text_dim = measure_text(&text, None, font_size, 1.0);
                        draw_rectangle(
                            x + ICON_W / 2.0 - text_dim.width / 2.0,
                            y + ICON_W / 2.0 - text_dim.offset_y,
                            text_dim.width,
                            text_dim.height,
                            WHITE,
                        );
                        draw_text(
                            &text,
                            x + ICON_W / 2.0 - text_dim.width / 2.0,
                            y + ICON_W / 2.0,
                            font_size as f32,
                            BLACK,
                        );
                    }
                    EditorAction::PlaceControlPoint(control_point) => {
                        let text = format!("{:?}", control_point);
                        let font_size = 16;
                        let text_dim = measure_text(&text, None, font_size, 1.0);
                        draw_rectangle(
                            x + ICON_W / 2.0 - text_dim.width / 2.0,
                            y + ICON_W / 2.0 - text_dim.offset_y,
                            text_dim.width,
                            text_dim.height,
                            WHITE,
                        );
                        draw_text(
                            &text,
                            x + ICON_W / 2.0 - text_dim.width / 2.0,
                            y + ICON_W / 2.0,
                            font_size as f32,
                            BLACK,
                        );
                    }
                    EditorAction::EraseBackground
                    | EditorAction::EraseElevation
                    | EditorAction::EraseTerrain
                    | EditorAction::EraseDecoration
                    | EditorAction::EraseSurface
                    | EditorAction::EraseControlPoint => {
                        self.draw_icon_text("ERASE", (x, y));
                    }

                    EditorAction::EditCharacter => {
                        self.draw_icon_text("EDIT", (x, y));
                    }
                    EditorAction::MoveCharacter { .. } => {
                        self.draw_icon_text("MOVE", (x, y));
                    }
                    EditorAction::RemoveCharacter => {
                        self.draw_icon_text("REMOVE", (x, y));
                    }
                }

                if self.selected_section_idx == section_i
                    && self.selected_action_idx == Some(action_i)
                {
                    draw_rectangle_lines2(x + 1.0, y + 1.0, ICON_W - 2.0, ICON_W - 2.0, 3.0, BLACK);
                }
            }

            section_y += section_h + 10.0;
        }
    }

    fn draw_icon_text(&self, text: &str, icon_pos: (f32, f32)) {
        let font_size = 16;
        let text_dim = measure_text(text, None, font_size, 1.0);
        draw_text_crisp(
            text,
            icon_pos.0 + ICON_W / 2.0 - text_dim.width / 2.0,
            icon_pos.1 + ICON_W / 2.0 + 4.0,
            TextParams {
                font_size,
                color: BLACK,
                ..Default::default()
            },
        );
    }

    fn draw_terrain_icon(&self, x: f32, y: f32, terrain_id: &TerrainId) {
        let (rotation, rect) = terrain_atlas_area(*terrain_id, (x, y));
        draw_texture_ex(
            &self.terrain_atlas,
            x,
            y,
            WHITE,
            DrawTextureParams {
                dest_size: Some((ICON_W, ICON_W).into()),
                source: Some(rect),
                rotation,
                ..Default::default()
            },
        );
    }

    fn action(&self) -> Option<&EditorAction> {
        let (_label, actions) = &self.sections[self.selected_section_idx];
        self.selected_action_idx.map(|i| &actions[i])
    }
}

fn build_character_editor(big_font: &Font, simple_font: &Font, char: &Character) -> Container {
    let weapon = char.weapon(HandType::MainHand);
    let main_hand_element = if let Some(weapon) = weapon {
        Element::Text(TextLine::new(
            weapon.name,
            16,
            WHITE,
            Some(simple_font.clone()),
        ))
    } else {
        Element::Empty(0.0, 0.0)
    };
    let shield = char.shield();
    let off_hand_element = if let Some(shield) = shield {
        Element::Text(TextLine::new(
            shield.name,
            16,
            WHITE,
            Some(simple_font.clone()),
        ))
    } else {
        Element::Empty(0.0, 0.0)
    };
    Container {
        layout_dir: LayoutDirection::Vertical,
        align: Align::Center,
        border_between_children: Some(LIGHTGRAY),
        margin: 40.0,
        style: Style {
            bg_color: Some(Color::new(0.0, 0.0, 0.0, 0.7)),
            padding: 15.0,
            ..Default::default()
        },
        children: vec![
            Element::Text(TextLine::new(
                "Edit character",
                12,
                WHITE,
                Some(big_font.clone()),
            )),
            Element::Container(Container {
                layout_dir: LayoutDirection::Vertical,
                align: Align::End,
                margin: 5.0,
                children: vec![
                    Element::Container(Container {
                        layout_dir: LayoutDirection::Horizontal,
                        align: Align::Center,
                        margin: 5.0,
                        children: vec![
                            Element::Text(TextLine::new(
                                "Name:",
                                16,
                                WHITE,
                                Some(simple_font.clone()),
                            )),
                            Element::Text(TextLine::new(
                                &char.name,
                                16,
                                WHITE,
                                Some(simple_font.clone()),
                            )),
                        ],
                        ..Default::default()
                    }),
                    Element::Container(Container {
                        layout_dir: LayoutDirection::Horizontal,
                        align: Align::Center,
                        margin: 5.0,
                        children: vec![
                            Element::Text(TextLine::new(
                                "Health:",
                                16,
                                WHITE,
                                Some(simple_font.clone()),
                            )),
                            Element::Text(TextLine::new(
                                format!("{}", char.health.max()),
                                16,
                                WHITE,
                                Some(simple_font.clone()),
                            )),
                        ],
                        ..Default::default()
                    }),
                    Element::Container(Container {
                        layout_dir: LayoutDirection::Horizontal,
                        align: Align::Center,
                        margin: 5.0,
                        children: vec![
                            Element::Text(TextLine::new(
                                "Main-hand:",
                                16,
                                WHITE,
                                Some(simple_font.clone()),
                            )),
                            main_hand_element,
                        ],
                        ..Default::default()
                    }),
                    Element::Container(Container {
                        layout_dir: LayoutDirection::Horizontal,
                        align: Align::Center,
                        margin: 5.0,
                        children: vec![
                            Element::Text(TextLine::new(
                                "Off-hand:",
                                16,
                                WHITE,
                                Some(simple_font.clone()),
                            )),
                            off_hand_element,
                        ],
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            }),
        ],

        ..Default::default()
    }
}

fn build_settings(
    big_font: &Font,
    simple_font: &Font,
    sound_player: SoundPlayer,
    show_grid: Rc<Cell<bool>>,
    snap_to_grid: Rc<Cell<bool>>,
) -> Container {
    let checkbox_size = (32.0, 32.0);
    Container {
        layout_dir: LayoutDirection::Vertical,
        align: Align::Center,
        border_between_children: Some(LIGHTGRAY),
        margin: 40.0,
        style: Style {
            bg_color: Some(Color::new(0.0, 0.0, 0.0, 0.7)),
            padding: 15.0,
            ..Default::default()
        },
        children: vec![
            Element::Container(Container {
                layout_dir: LayoutDirection::Vertical,
                align: Align::End,
                margin: 5.0,
                children: vec![
                    Element::Container(Container {
                        layout_dir: LayoutDirection::Horizontal,
                        align: Align::Center,
                        margin: 5.0,
                        children: vec![
                            Element::Text(TextLine::new(
                                "Snap to grid |<faded>[D]|",
                                16,
                                WHITE,
                                Some(simple_font.clone()),
                            )),
                            Element::Empty(0.0, 0.0),
                            Element::Box(Box::new(Checkbox::new(
                                checkbox_size,
                                sound_player.clone(),
                                snap_to_grid,
                                Some(KeyCode::D),
                            ))),
                        ],
                        ..Default::default()
                    }),
                    Element::Container(Container {
                        layout_dir: LayoutDirection::Horizontal,
                        align: Align::Center,
                        margin: 5.0,
                        children: vec![
                            Element::Text(TextLine::new(
                                "Show grid |<faded>[G]|",
                                16,
                                WHITE,
                                Some(simple_font.clone()),
                            )),
                            Element::Empty(0.0, 0.0),
                            Element::Box(Box::new(Checkbox::new(
                                checkbox_size,
                                sound_player.clone(),
                                show_grid,
                                Some(KeyCode::G),
                            ))),
                        ],
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            }),
            Element::Text(TextLine::new("Settings", 12, WHITE, Some(big_font.clone()))),
        ],

        ..Default::default()
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Map Editor".to_owned(),
        window_width: 1600,
        //window_height: 960,
        window_height: 1200,
        high_dpi: false,

        window_resizable: true,
        ..Default::default()
    }
}
