use std::{
    borrow::Cow,
    cell::{self, Ref, RefCell},
    cmp::Ordering,
    collections::{HashMap, HashSet},
    f32::consts::PI,
    iter,
    process::exit,
    rc::Rc,
};

use indexmap::{map::Entry, IndexMap, IndexSet};
use macroquad::{
    color::{
        Color, BLACK, BROWN, DARKGRAY, GOLD, GRAY, LIGHTGRAY, MAGENTA, ORANGE, PINK, SKYBLUE,
        YELLOW,
    },
    input::mouse_wheel,
    math::{Rect, Vec2},
    miniquad::window::dpi_scale,
    shapes::{
        draw_line, draw_rectangle_ex, draw_rectangle_lines_ex, draw_triangle, DrawRectangleParams,
    },
    text::{measure_multiline_text, Font, TextParams},
    texture::draw_texture,
    time::get_time,
    window::{screen_height, screen_width},
};
use rand::{random, random_range, rngs::ThreadRng, Rng};
use serde::{Deserialize, Serialize};

use std::cell::Cell;

use macroquad::input::is_key_down;

use macroquad::miniquad::KeyCode;
use macroquad::texture::{draw_texture_ex, DrawTextureParams, Texture2D};
use macroquad::{
    color::{GREEN, RED, WHITE},
    input::{is_mouse_button_down, is_mouse_button_pressed, mouse_position, MouseButton},
    shapes::{draw_circle, draw_circle_lines, draw_rectangle},
    text::measure_text,
};

use crate::{
    base_ui::{
        draw_text_crisp, draw_text_with_font_tags, measure_text_with_font_tags, Drawable, Style,
    },
    core::{
        can_opportunity_attack_mover, distance_between, effective_push_amount,
        is_target_within_shape, is_valid_area_target, pushed_vector,
        target_char_within_range_squared, within_range_squared, Ability, AbilityAnimation,
        AbilityEnhancement, AbilityId, AbilityReach, AbilityTarget, AbilityVisualReaction,
        ActionReach, ActionTarget, AppliedEffect, ApplyCondition, ApplyEffect, AreaShape,
        AttackAction, AttackEnhancement, AttackEnhancementOnHitEffect, AudioVisuals, BaseAction,
        Character, CharacterFacing, CircleEffect, ConcreteCircle, Condition, FlipbookWithDuration,
        Goodness, HitType, Knockback, MovementType, PlayerId, Position, PushVector,
        SpellTravelAnimation, SpriteVariant, TargetAcquisition, TargetPoint, TargetPrediction,
        MOVE_DISTANCE_PER_RESOURCE,
    },
    drawing::{
        draw_cornered_rectangle_lines, draw_cross, draw_crosshair, draw_dashed_line_ex,
        draw_dashed_rectangle_sides, draw_rectangle_sides, draw_rounded_rectangle_lines,
    },
    game_ui::{draw_rectangle_lines2, ConfiguredAction, UiState, UsabilityProblem, UI_HEIGHT},
    game_ui_components::ActionPointsRow,
    game_ui_connection::DEBUG,
    grid::RangeIndicatorType::CannotReach,
    pathfind::{
        ChartNode, Elevation, Occupation, PathNode, PathfindGrid, Surface, TargetLine, TerrainType,
        TraversalType, CELLS_PER_ENTITY,
    },
    resources::{
        character_sprite_height, draw_beam_fx, draw_character_sprite, draw_icon, draw_status_icon,
        draw_terrain, draw_tiny_font, measure_tiny_font, BeamFxId, CharacterSpriteId,
        EquipmentSpriteId, FlipbookAnimation, FlipbookId,
        IconId::{self},
        LiquidType, Sprite, SpriteHighlight, StatusId, TerrainId, TinyFontColor, WallOrientation,
        WaterOrientation, BIG_FONT, SIMPLE_FONT,
    },
    shaders::SHADERS,
    sounds::{SoundId, SoundPlayer},
    util::{
        are_entities_within_melee, extend_to_range, line_visitor, oscillate, oscillate_loop,
        oscillate_plateau, oscillate_square, plus_minus, pos_add, pos_f32, rgb, COL_BLUE,
        COL_BRIGHT, COL_ERROR, COL_GOLD, COL_GREEN_0, COL_GREEN_1, COL_GREEN_2, COL_GREEN_3,
        COL_LIGHT_BLUE, COL_RED, COL_RED_BRIGHT, COL_RED_BRIGHTER, COL_TEXT_REGULAR,
    },
};
use crate::{
    core::{AbilityTargetEffect, CharacterId, HandType, Range},
    drawing::{draw_arrow, draw_dashed_line},
};

const BACKGROUND_COLOR: Color = rgb(6, 32, 30); // rgb(12, 64, 59);

const CELL_OCCUPIED_COLOR: Color = Color::new(0.9, 0.1, 0.2, 0.15);
const BORDER_OCCUPIED_COLOR: Color = Color::new(0.9, 0.7, 0.7, 0.8);

//const MOVEMENT_PREVIEW_GRID_OUTLINE_COLOR: Color = Color::new(0.9, 0.9, 0.9, 0.15);
const MOVEMENT_ARROW_COLOR: Color = Color::new(1.0, 0.63, 0.0, 1.0);
const HOVER_MOVEMENT_ARROW_COLOR: Color = Color::new(0.9, 0.9, 0.9, 0.8);
//const HOVER_VALID_MOVEMENT_COLOR: Color = YELLOW;
//const HOVER_INVALID_MOVEMENT_COLOR: Color = RED;

//const HOVER_INVALID_TARGET_COLOR: Color = ORANGE;
const HOVER_TERRAIN_NEED_CHAR_TARGET_COLOR: Color = LIGHTGRAY;

const ABILITY_MOVEMENT_DST_COLOR: Color = Color::new(0.8, 0.8, 0.8, 0.6);
const HOVER_NEUTRAL_COLOR: Color = Color::new(0.9, 0.9, 0.9, 0.8);
const HOVER_ENEMY_COLOR: Color = Color::new(0.8, 0.2, 0.2, 1.0);
//const TARGET_ENEMY_COLOR: Color = Color::new(1.0, 0.0, 0.3, 1.0);
const HOVER_ALLY_COLOR: Color = Color::new(0.2, 0.8, 0.2, 1.0);
//const INSPECTING_TARGET_COLOR: Color = LIGHTGRAY;

const ACTIVE_CHARACTER_COLOR: Color = Color::new(1.0, 0.8, 0.0, 0.25);
const CHARACTER_DAMAGE_PREVIEW_COLOR: Color = WHITE.with_alpha(0.7); // Color::new(0.9, 0.1, 0.1, 0.7);
                                                                     //const SELECTED_CHARACTER_COLOR: Color = Color::new(1.0, 1.0, 1.0, 0.8);
                                                                     //const SELECTED_CHARACTER_COLOR: Color = rgb(251, 184, 255);
const SELECTED_CHARACTER_COLOR: Color = rgb(117, 217, 242);
const MOVE_RANGE_COLOR: Color = Color::new(0.2, 0.8, 0.2, 0.8);
const MOVE_RANGE_EXTENDED_COLOR: Color = rgb(117, 217, 242); //Color::new(0.8, 0.2, 0.2, 0.8);

const ACTION_RANGE_INDICATOR_BACKGROUND: Color = Color::new(0.7, 0.7, 0.7, 0.1);
//const RANGE_INDICATOR_GOOD_COLOR: Color = GREEN;
const RANGE_INDICATOR_SEMI_BAD_COLOR: Color = ORANGE;
const RANGE_INDICATOR_BAD_COLOR: Color = RED;

const PLAYERS_TARGET_CROSSHAIR_COLOR: Color = Color::new(1.0, 1.0, 1.0, 0.8);
const HOVER_PLAYERS_TARGET_CROSSHAIR_COLOR: Color = Color::new(1.00, 0.80, 0.00, 0.8); // Color::new(0.7, 0.7, 0.7, 0.8);
const ENEMYS_TARGET_CROSSHAIR_COLOR: Color = RED;

#[derive(PartialEq)]
enum CursorTextColor {
    Info,
    Error,
    Move,
}

const CROSSHAIR_ARROW_THICK: f32 = 5.0;
const CROSSHAIR_ARROW_THIN: f32 = 4.0;

#[derive(Debug, Clone)]
pub struct TargetEffectPreview {
    character_id: CharacterId,
    prediction: TargetPrediction,
    initial_animation_countdown: f32,
}

const TARGET_EFFECT_PREVIEW_ANIMATION_DURATION: f32 = 0.6;

impl TargetEffectPreview {
    pub fn new(character_id: CharacterId, prediction: TargetPrediction) -> Self {
        Self {
            character_id,
            prediction,
            initial_animation_countdown: TARGET_EFFECT_PREVIEW_ANIMATION_DURATION,
        }
    }

    fn update(&mut self, elapsed: f32) {
        self.initial_animation_countdown = (self.initial_animation_countdown - elapsed).max(0.0);
    }

    fn initial_animation_t(&self) -> Option<f32> {
        if self.initial_animation_countdown > 0.0 {
            Some(
                (TARGET_EFFECT_PREVIEW_ANIMATION_DURATION - self.initial_animation_countdown)
                    / TARGET_EFFECT_PREVIEW_ANIMATION_DURATION,
            )
        } else {
            None
        }
    }
}

#[derive(Debug, Copy, Clone)]
struct CharacterActionAnticipation {
    kind: AnticipationKind,
    facing: Option<(Position, Position)>,
}

impl CharacterActionAnticipation {
    fn other(facing: Option<(Position, Position)>) -> Self {
        Self {
            facing,
            kind: AnticipationKind::Other,
        }
    }
}

#[derive(Debug, Copy, Clone)]
enum AnticipationKind {
    RangedAttack { aiming: bool },
    MeleeWeaponAttack,
    ShieldAttack,
    Throw { color: Color },
    CastSpell { color: Color },
    ConsumePotion { color: Color },
    Other,
    Move,
    Dash,
}

#[derive(Debug)]
struct CharacterAnimation {
    character_id: CharacterId,
    duration: f32,
    remaining_duration: f32,
    kind: CharacterAnimationKind,
}

impl CharacterAnimation {
    fn new(
        character_id: CharacterId,
        start_after_delay: f32,
        duration: f32,
        kind: CharacterAnimationKind,
    ) -> CharacterAnimation {
        Self {
            character_id,
            duration,
            remaining_duration: duration + start_after_delay,
            kind,
        }
    }

    fn update(&mut self, char_pos: Position, elapsed: f32) {
        self.remaining_duration -= elapsed;
    }

    fn remaining_duration_ratio(&self) -> f32 {
        // Report 1.0 until the animation starts, and then gradually lower until 0.0 when it ends
        (self.remaining_duration / self.duration).min(1.0)
    }

    fn has_started(&self) -> bool {
        self.remaining_duration <= self.duration
    }

    fn elapsed(&self) -> f32 {
        (self.duration - self.remaining_duration).max(0.0)
    }

    fn elapsed_ratio(&self) -> f32 {
        self.elapsed() / self.duration
    }

    fn is_text(&self) -> bool {
        matches!(self.kind, CharacterAnimationKind::Text { .. })
    }
}

#[derive(Debug)]
enum CharacterAnimationKind {
    Text(TextGraphics),
    Motion {
        from: Position,
        to: Position,
    },
    // TODO: replace with generic "particle emitter"?
    MagicSparks {
        particles: RefCell<Vec<(f32, f32)>>,
        color: Color,
    },
    MotionPreview {
        positions: Vec<Position>,
    },
    AttackCrosshairPreview {
        target_pos: Position,
    },
    GatheringMagicFromAir {
        color: Color,
    },

    HealthLost {
        previous: u32,
    },
    SpeechBubble {
        text: &'static str,
    },
    ApLost {
        amount: u32,
    },
    TransformSprite {
        timelines: Vec<(SpriteProperty, PropertyTimeline)>,
    },
    HideLabel,
    OverrideAnticipation(CharacterActionAnticipation),
}

impl CharacterAnimationKind {
    fn speech(text: &'static str) -> Self {
        Self::SpeechBubble { text }
    }
}

#[derive(Debug, Clone)]
struct PropertyTimeline(Vec<PropertyUpdate>);

impl PropertyTimeline {
    fn get_value(&self, elapsed_ratio: f32) -> f32 {
        let mut val = 0.0;
        let mut start = 0.0;
        for update in &self.0 {
            let end = update.end_time_ratio;
            if let Some(interp) = &update.interpolation {
                if elapsed_ratio >= end {
                    val = interp.target_value;
                } else if elapsed_ratio >= start {
                    let ratio = (elapsed_ratio - start) / (end - start);
                    let ratio = match interp.shape {
                        InterpolateShape::Linear => ratio,
                        InterpolateShape::Pow(exponent) => ratio.powf(exponent),
                    };
                    val += ratio * (interp.target_value - val);
                }
            }
            start = end;
        }

        val
    }
}

#[derive(Debug, Clone)]
struct PropertyInterpolation {
    target_value: f32,
    shape: InterpolateShape,
}

#[derive(Debug, Clone)]
struct PropertyUpdate {
    end_time_ratio: f32,
    interpolation: Option<PropertyInterpolation>,
}

impl PropertyUpdate {
    fn fixed(end: f32) -> Self {
        Self {
            end_time_ratio: end,
            interpolation: None,
        }
    }

    fn linear(end: f32, target_value: f32) -> Self {
        Self {
            end_time_ratio: end,
            interpolation: Some(PropertyInterpolation {
                target_value,
                shape: InterpolateShape::Linear,
            }),
        }
    }

    fn pow(end: f32, target_value: f32, exponent: f32) -> Self {
        Self {
            end_time_ratio: end,
            interpolation: Some(PropertyInterpolation {
                target_value,
                shape: InterpolateShape::Pow(exponent),
            }),
        }
    }
}

#[derive(Debug, Clone)]
enum InterpolateShape {
    Linear,
    Pow(f32),
}

#[derive(Debug, Clone)]
enum SpriteProperty {
    CharacterRotateForward,
    CharacterXOffsetCellW,
    CharacterYOffsetCellW { jump: bool },
    FlipX,
    WeaponRotation,
    WeaponXOffsetCellW,
    ShieldXOffsetCellW,
    ShieldYOffsetCellW,
    ReplaceHandHeldWith(HeldObjectSpec),
    HideHandHeld,
    Hide,
    SinkIntoGroundRatio,
    SpriteVariant(SpriteVariant),
}

#[derive(Debug, Copy, Clone)]
pub enum RangeIndicatorType {
    ActionTargetRange,
    TargetAreaEffect {
        has_locked_target: bool,
        channeled_ability: bool,
    },
    CanReachButDisadvantage,
    CannotReach,
    ObstructedLineOfSight,
}

const ZOOM_LEVELS: [u32; 3] = [64, 96, 128];

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
enum TextEffectStyle {
    PositiveEffect,
    NegativeEffect,
    RegularHit,
    CriticalHitLabel,
    MissOrResist,
    Heal,
    ReactionExclamation,
}

pub enum TextEffect {
    ApplyEffect(AppliedEffect),
    Effect {
        text: String,
        icon: Option<StatusId>,
        positive: bool,
    },
    ReactionExclamation,
    CriticalHit,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum ParticleShape {
    Circle,
    Rect,
}

#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub enum ControlPoint {
    Exit,
    Spawn,
}

struct Particle {
    grid_pos: (f32, f32),
    duration: f32,
    age: f32,
    velocity: (f32, f32),
    gravity: f32,
    kind: ParticleKind,
}

impl Particle {
    fn update(&mut self, elapsed: f32) {
        self.age += elapsed;
        self.velocity.1 += self.gravity * elapsed;
        self.grid_pos.0 += self.velocity.0 * elapsed;
        self.grid_pos.1 += self.velocity.1 * elapsed;
        match &mut self.kind {
            ParticleKind::Geometry {
                color,
                alpha_change,
                luma_change,
                radius,
                radius_change,
                ..
            } => {
                color.0 += *luma_change * elapsed;
                color.1 += *luma_change * elapsed;
                color.2 += *luma_change * elapsed;
                color.3 += *alpha_change * elapsed;
                *radius = (*radius + *radius_change * elapsed).max(0.0);
            }
            ParticleKind::FlipBook { .. } => {}
        }
    }

    fn draw(&self, screen_pos: (f32, f32), cell_w: f32) {
        match &self.kind {
            ParticleKind::Geometry {
                color,
                radius,
                shape,
                ..
            } => match shape {
                ParticleShape::Circle => {
                    let line_color = Color::new(0.8, 0.8, 0.8, 0.3 + color.3);
                    draw_circle(screen_pos.0, screen_pos.1, *radius, *color);
                    draw_circle_lines(screen_pos.0, screen_pos.1, *radius, 1.0, line_color);
                }
                ParticleShape::Rect => {
                    draw_rectangle(
                        screen_pos.0 - radius,
                        screen_pos.1 - radius,
                        radius * 2.0,
                        radius * 2.0,
                        *color,
                    );
                }
            },
            ParticleKind::FlipBook {
                frame_duration,
                animation,
                texture_alpha,
            } => {
                let frame_idx = (self.age as f32 / frame_duration).floor() as u32;
                animation.draw(screen_pos, frame_idx, cell_w, *texture_alpha);
            }
        }
    }
}

#[derive(Debug)]
enum ParticleKind {
    Geometry {
        color: Color,
        alpha_change: f32,
        luma_change: f32,
        radius: f32,
        radius_change: f32,
        shape: ParticleShape,
    },
    FlipBook {
        frame_duration: f32,
        texture_alpha: f32,
        animation: FlipbookAnimation,
    },
}

struct ActionTargetCrosshair {
    target: Position,
    character_target: bool,
    valid_target: bool,
}

#[derive(Copy, Clone, Debug)]
struct ActionAreaPreview {
    radius: Range,
    projectile_range: Option<Range>,
    snap_to_character: bool,
}

pub struct GameGrid {
    big_font: Font,
    pub rect_w: u32,
    terrain_atlas: Texture2D,
    pub background: IndexMap<Position, TerrainId>,
    pub terrain_objects: IndexMap<Position, TerrainId>,
    pub surfaces: IndexMap<Position, TerrainId>,
    pub decorations: IndexMap<Position, TerrainId>,
    pub control_points: IndexMap<Position, ControlPoint>,
    equipment_sprites: HashMap<EquipmentSpriteId, Sprite>,
    pub pathfind_grid: Rc<PathfindGrid>,
    pub characters: HashMap<CharacterId, Rc<Character>>,

    ability_cast_particle_emitter: Option<(AbilityId, ParticleEmitter)>,
    target_effect_previews: HashMap<CharacterId, TargetEffectPreview>,
    character_animations: Vec<CharacterAnimation>,
    effects: Vec<ConcreteEffect>,
    particles: RefCell<Vec<Particle>>,
    exclamation_pause_countdown: Option<f32>,

    pub grid_dimensions: (u32, u32),
    pub position_on_screen: (f32, f32),

    zoom_index: usize,
    camera_position: (Cell<f32>, Cell<f32>),
    dragging_camera_from: Option<(f32, f32)>,

    selected_player_character_id: Option<CharacterId>,
    active_character_id: CharacterId,
    action_usability_problem: Option<UsabilityProblem>,

    hovered_character: Option<CharacterId>,
    prev_hovered_character: Option<CharacterId>,
    hovered_character_portrait: Option<CharacterId>,
    prev_inspect_target: Option<CharacterId>,
    //enemys_target: Option<CharacterId>,
    sound_player: SoundPlayer,

    movement_path_time_before_draw: f64,
    rng: RefCell<ThreadRng>,
}

impl GameGrid {
    pub fn new(
        selected_character_id: CharacterId,
        characters: HashMap<CharacterId, Rc<Character>>,
        sprites: HashMap<EquipmentSpriteId, Sprite>,
        terrain_atlas: Texture2D,
        pathfind_grid: Rc<PathfindGrid>,
        // TODO take init state instead of all these separately
        background: IndexMap<Position, TerrainId>,
        terrain_objects: IndexMap<Position, TerrainId>,
        decorations: IndexMap<Position, TerrainId>,
        surfaces: IndexMap<Position, TerrainId>,
        control_points: IndexMap<Position, ControlPoint>,
        sound_player: SoundPlayer,
    ) -> Self {
        let big_font = BIG_FONT.get().unwrap();

        let zoom_index = 1;
        let rect_w = ZOOM_LEVELS[zoom_index];

        let grid_dimensions = pathfind_grid.dimensions();
        let grid_size_on_screen = (
            (grid_dimensions.0 / 3 * rect_w) as f32,
            (grid_dimensions.1 / 3 * rect_w) as f32,
        );

        let camera_x = grid_size_on_screen.0 / 2.0 - screen_width() / 2.0;
        let camera_y = grid_size_on_screen.1 / 2.0 - (screen_height() - UI_HEIGHT) / 2.0;

        let self_ = Self {
            equipment_sprites: sprites,
            pathfind_grid,
            //routes: Default::default(),
            dragging_camera_from: None,
            camera_position: (Cell::new(camera_x), Cell::new(camera_y)),
            characters,
            effects: vec![],
            particles: Default::default(),
            exclamation_pause_countdown: Default::default(),
            selected_player_character_id: Some(selected_character_id),
            active_character_id: 0,
            hovered_character: None,
            prev_hovered_character: None,
            hovered_character_portrait: None,
            prev_inspect_target: None,
            //enemys_target: None,
            action_usability_problem: None,
            zoom_index,
            rect_w,
            grid_dimensions,
            position_on_screen: (0.0, 0.0),
            ability_cast_particle_emitter: Default::default(),
            target_effect_previews: Default::default(),
            character_animations: Default::default(),
            big_font: big_font.clone(),
            terrain_atlas,
            background,
            terrain_objects,
            decorations,
            surfaces,
            control_points,
            sound_player,
            movement_path_time_before_draw: 0.0,
            rng: RefCell::new(rand::rng()),
        };

        // Adjust the camera position, based on the map dimensions
        self_.pan_camera(0.0, 0.0);

        self_
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_add_terrain(&mut self, pos: Position, terrain_id: TerrainId) -> bool {
        if self
            .pathfind_grid
            .is_free(Occupation::Terrain(terrain_id), pos)
            && !self.terrain_objects.contains_key(&pos)
        {
            println!("{:?} was free, for {:?}", pos, terrain_id);
            self.terrain_objects.insert(pos, terrain_id);
            self.pathfind_grid
                .set_occupied(pos, Occupation::Terrain(terrain_id));
            self.refresh_tiles_and_pathfind_grid();
            true
        } else {
            false
        }
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_add_elevation(&mut self, pos: Position, elevation: Elevation) -> bool {
        if self.pathfind_grid.set_elevation_center(pos, elevation) {
            self.refresh_tiles_and_pathfind_grid();
            true
        } else {
            false
        }
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_remove_elevation(&mut self, pos: Position) -> bool {
        if self.pathfind_grid.remove_elevation_center(pos) {
            self.refresh_tiles_and_pathfind_grid();
            true
        } else {
            false
        }
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_add_decoration(&mut self, pos: Position, terrain_id: TerrainId) -> bool {
        if !self.decorations.contains_key(&pos) {
            self.decorations.insert(pos, terrain_id);
            self.refresh_tiles_and_pathfind_grid();
            true
        } else {
            false
        }
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_remove_decoration(&mut self, pos: Position) -> bool {
        if let Some(terrain_id) = self.decorations.get(&pos).copied() {
            self.decorations.swap_remove(&pos);
            self.refresh_tiles_and_pathfind_grid();

            if terrain_id.is_staircase() {
                self.pathfind_grid.set_staircase(pos, false);
            }

            true
        } else {
            false
        }
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_add_surface(&mut self, pos: Position, terrain_id: TerrainId) -> bool {
        if !self.surfaces.contains_key(&pos) {
            self.surfaces.insert(pos, terrain_id);
            if let Some((surface, size)) = terrain_id.surface() {
                self.pathfind_grid.set_surface(pos, Some(surface), size);
            }
            self.refresh_tiles_and_pathfind_grid();
            true
        } else {
            false
        }
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_add_control_point(&mut self, pos: Position, control_point: ControlPoint) -> bool {
        if !self.control_points.contains_key(&pos) {
            self.control_points.insert(pos, control_point);

            self.pathfind_grid
                .control_points
                .borrow_mut()
                .insert(pos, control_point);
            true
        } else {
            false
        }
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_remove_surface(&mut self, pos: Position) -> bool {
        if let Some(terrain_id) = self.surfaces.get(&pos) {
            if let Some((_surface, size)) = terrain_id.surface() {
                self.pathfind_grid.set_surface(pos, None, size);
            }
            self.surfaces.swap_remove(&pos);
            self.refresh_tiles_and_pathfind_grid();
            true
        } else {
            false
        }
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_add_character(&mut self, character_id: CharacterId, character: Rc<Character>) {
        self.characters.insert(character_id, character);
    }

    /// Should only be called from editor; not from in-game!
    pub fn editor_remove_character(&mut self, character_id: CharacterId) {
        let ch = self.characters.remove(&character_id).unwrap();
        self.pathfind_grid
            .remove_occupied(ch.pos(), Occupation::Character(character_id));
        self.on_removed_character(character_id);
        if self.active_character_id == character_id {
            println!(
                "editor_remove_character(). Removed {:?}, so setting new active character id...",
                character_id
            );
            self.active_character_id = *self.characters.keys().next().unwrap();
        }
    }

    pub fn convert_surface(
        &mut self,
        positions: Vec<Position>,
        from_surface: Surface,
        to_surface: Surface,
    ) {
        for pos in positions {
            match self.surfaces.entry(pos) {
                Entry::Occupied(mut e) => {
                    let existing_terrain_id = e.get();
                    match (existing_terrain_id, from_surface) {
                        (TerrainId::NewWater(orientation, LiquidType::Water), Surface::Water) => {
                            e.insert(TerrainId::NewWater(
                                *orientation,
                                LiquidType::from_surface(to_surface).unwrap(),
                            ));
                        }
                        (TerrainId::NewWater(orientation, LiquidType::Poison), Surface::Poison) => {
                            e.insert(TerrainId::NewWater(
                                *orientation,
                                LiquidType::from_surface(to_surface).unwrap(),
                            ));
                        }
                        _ => {
                            println!("WARN: is not {:?}, pos: {:?}", from_surface, pos);
                        }
                    }
                }
                Entry::Vacant(..) => {
                    //println!("Can't convert nothing to {:?}, pos: {:?}", to_surface, pos);
                }
            }
        }
    }

    pub fn set_surface(&mut self, position: Position, surface: Surface) {
        assert_eq!(self.surfaces.get(&position), None);
        let terrain_id = match surface {
            // TODO set correct liquid orientation somehow
            Surface::Water => TerrainId::NewWater(WaterOrientation::Center, LiquidType::Water),
            Surface::Poison => TerrainId::NewWater(WaterOrientation::Center, LiquidType::Poison),
            Surface::Spikes => TerrainId::SpikesSingleCell,
            Surface::Fire => TerrainId::FireSurfaceSingleCell,
        };
        self.surfaces.insert(position, terrain_id);
    }

    pub fn refresh_tiles_and_pathfind_grid(&mut self) {
        for (pos, terrain_id) in &self.decorations {
            if terrain_id.is_staircase() {
                println!("Set staircase: {:?}, {:?}", pos, terrain_id);
                self.pathfind_grid.set_staircase(*pos, true);
            }
        }

        self.auto_tile_surfaces();
        self.pathfind_grid.auto_tile_elevation_borders();
    }

    fn is_water(&self, pos: Position) -> bool {
        self.surfaces
            .get(&pos)
            .map(|n| n.is_new_water())
            .unwrap_or(false)
    }

    fn is_wall(&self, pos: Position) -> bool {
        self.terrain_objects
            .get(&pos)
            .map(|t| t.is_wall())
            .unwrap_or(false)
    }

    fn is_water_or_wall(&self, pos: Position) -> bool {
        self.is_water(pos) || self.is_wall(pos)
    }

    pub fn auto_tile_surfaces(&mut self) {
        let mut new_map: IndexMap<Position, TerrainId> = Default::default();
        for (pos, terrain_id) in self.surfaces.iter() {
            let mut terrain_id = *terrain_id;
            if terrain_id.is_new_water() {
                let mut neighbors = vec![];
                let neighbor_positions = &[
                    // west
                    (pos.0 - 3, pos.1),
                    // east
                    (pos.0 + 3, pos.1),
                    // north
                    (pos.0, pos.1 - 3),
                    // south
                    (pos.0, pos.1 + 3),
                ];
                for neighbor_pos in neighbor_positions {
                    neighbors.push(self.is_water_or_wall(*neighbor_pos));
                }
                let orientation = match (neighbors[0], neighbors[1], neighbors[2], neighbors[3]) {
                    (true, true, true, true) => {
                        let nw = self.is_water_or_wall((pos.0 - 3, pos.1 - 3));
                        let ne = self.is_water_or_wall((pos.0 + 3, pos.1 - 3));
                        let sw = self.is_water_or_wall((pos.0 - 3, pos.1 + 3));
                        let se = self.is_water_or_wall((pos.0 + 3, pos.1 + 3));
                        match (nw, ne, sw, se) {
                            (false, true, true, true) => WaterOrientation::NorthWestInverted,
                            (true, false, true, true) => WaterOrientation::NorthEastInverted,
                            (true, true, false, true) => WaterOrientation::SouthWestInverted,
                            (true, true, true, false) => WaterOrientation::SouthEastInverted,
                            _ => WaterOrientation::Center,
                        }
                    }
                    (false, true, true, true) => WaterOrientation::West,
                    (false, true, false, true) => WaterOrientation::NorthWest,
                    (true, true, false, true) => WaterOrientation::North,
                    (true, false, false, true) => WaterOrientation::NorthEast,
                    (true, false, true, true) => WaterOrientation::East,
                    (true, false, true, false) => WaterOrientation::SouthEast,
                    (true, true, true, false) => WaterOrientation::South,
                    (false, true, true, false) => WaterOrientation::SouthWest,
                    (false, true, false, false) => WaterOrientation::ThinWest,
                    (true, false, false, false) => WaterOrientation::ThinEast,
                    (false, false, true, false) => WaterOrientation::ThinSouth,
                    (false, false, false, true) => WaterOrientation::ThinNorth,
                    (true, true, false, false) => WaterOrientation::ThinHor,
                    (false, false, true, true) => WaterOrientation::ThinVert,

                    neighbors => {
                        println!("WARN: No water tile fits neighbors: {:?}", neighbors);
                        WaterOrientation::South
                    }
                };

                terrain_id = TerrainId::NewWater(orientation, LiquidType::Water);
            }
            new_map.insert(*pos, terrain_id);
        }
        self.surfaces = new_map;
    }

    pub fn set_target_effect_preview(&mut self, preview: TargetEffectPreview) {
        assert!(
            self.characters.contains_key(&preview.character_id),
            "{:?} not in {:?}",
            preview,
            self.characters
        );
        self.target_effect_previews
            .insert(preview.character_id, preview);
    }

    pub fn clear_target_effect_previews(&mut self) {
        self.target_effect_previews.clear();
    }

    pub fn set_character_motion_preview(
        &mut self,
        character_id: CharacterId,
        positions: Vec<Position>,
        duration: f32,
    ) {
        println!("MOVEMENT WAS INITIATED: {}, {:?}", character_id, positions);
        self.character_animations.push(CharacterAnimation::new(
            character_id,
            0.0,
            duration,
            CharacterAnimationKind::MotionPreview { positions },
        ));
    }

    pub fn set_character_motion(
        &mut self,
        character_id: CharacterId,
        from: Position,
        to: Position,
        duration: f32,
        movement_type: MovementType,
        step_idx: u32,
        surface: Option<Surface>,
    ) {
        self.character_animations.push(CharacterAnimation::new(
            character_id,
            0.0,
            duration,
            CharacterAnimationKind::Motion { from, to },
        ));

        match movement_type {
            MovementType::KnockedBack => {
                let pushed_from_west = from.0 < to.0;
                let facing_east = self.characters.get(&character_id).unwrap().is_facing_east();
                let rotation_factor = if pushed_from_west == facing_east {
                    1.0
                } else {
                    -1.0
                };
                self.character_animations.push(CharacterAnimation::new(
                    character_id,
                    0.0,
                    duration,
                    CharacterAnimationKind::TransformSprite {
                        timelines: vec![(
                            SpriteProperty::CharacterRotateForward,
                            PropertyTimeline(vec![PropertyUpdate::linear(
                                0.0,
                                PI * 0.1 * rotation_factor,
                            )]),
                        )],
                    },
                ));
            }
            MovementType::Dash => {
                let jump_height = 1.5;
                self.character_animations.push(CharacterAnimation::new(
                    character_id,
                    0.0,
                    duration,
                    CharacterAnimationKind::TransformSprite {
                        timelines: vec![
                            (
                                SpriteProperty::CharacterRotateForward,
                                PropertyTimeline(vec![PropertyUpdate::linear(0.0, PI * 0.05)]),
                            ),
                            (
                                SpriteProperty::CharacterYOffsetCellW { jump: true },
                                PropertyTimeline(vec![
                                    // Leave ground quickly
                                    PropertyUpdate::pow(0.5, -jump_height, 0.5),
                                    // Start falling back down slowly
                                    PropertyUpdate::pow(1.0, 0.0, 2.0),
                                ]),
                            ),
                        ],
                    },
                ));
            }
            MovementType::Falling => {
                let pushed_from_west = from.0 < to.0;
                let facing_east = self.characters.get(&character_id).unwrap().is_facing_east();
                let rotation_factor = if pushed_from_west == facing_east {
                    1.0
                } else {
                    -1.0
                };
                let jump_height = 3.2;
                self.character_animations.push(CharacterAnimation::new(
                    character_id,
                    0.0,
                    duration,
                    CharacterAnimationKind::TransformSprite {
                        timelines: vec![
                            (
                                SpriteProperty::CharacterRotateForward,
                                PropertyTimeline(vec![PropertyUpdate::linear(
                                    0.7,
                                    0.7 * PI * rotation_factor,
                                )]),
                            ),
                            (
                                SpriteProperty::CharacterYOffsetCellW { jump: true },
                                PropertyTimeline(vec![
                                    // Leave ground quickly
                                    PropertyUpdate::pow(0.5, -jump_height, 0.5),
                                    // Start falling back down slowly
                                    PropertyUpdate::pow(1.0, 0.0, 2.0),
                                ]),
                            ),
                        ],
                    },
                ));
                self.character_animations.push(CharacterAnimation::new(
                    character_id,
                    0.0,
                    duration,
                    CharacterAnimationKind::HideLabel,
                ));
            }
            MovementType::AbilityEngage | MovementType::Regular => {
                if step_idx % 2 == 0 {
                    let rotation = if step_idx % 4 == 0 { 0.1 } else { -0.04 };
                    let mut timelines = vec![(
                        SpriteProperty::CharacterRotateForward,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.5, rotation),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    )];
                    let walking_through_liquid = surface.map(|s| s.is_liquid()).unwrap_or_default();
                    if !walking_through_liquid {
                        let jump_height = 0.2;
                        timelines.push((
                            SpriteProperty::CharacterYOffsetCellW { jump: true },
                            PropertyTimeline(vec![
                                // Leave ground quickly
                                PropertyUpdate::pow(0.5, -jump_height, 0.5),
                                // Start falling back down slowly
                                PropertyUpdate::pow(1.0, 0.0, 2.0),
                            ]),
                        ));
                    }
                    self.character_animations.push(CharacterAnimation::new(
                        character_id,
                        0.0,
                        duration * 2.0,
                        CharacterAnimationKind::TransformSprite { timelines },
                    ));
                }
            }
        }
    }

    pub fn set_hovered_portrait(&mut self, character_id: Option<CharacterId>) {
        self.hovered_character_portrait = character_id;
    }

    pub fn animate_death(&mut self, character_id: CharacterId, start_time: f32) {
        let character = self.characters.get(&character_id).unwrap();

        let standing_on_surface = self.pathfind_grid.surface(character.pos());
        let is_in_liquid = standing_on_surface.map(|s| s.is_liquid()).unwrap_or(false);

        self.add_effect(EffectData {
            start_time,
            end_time: 6.0,
            kind: EffectKind::Graphics(
                EffectPosition::At(character.pos_f32()),
                EffectGraphics::Corpse {
                    sprite: character.sprite,
                    weapon: character.weapon(HandType::MainHand).and_then(|w| w.sprite),
                    shield: character.shield().and_then(|s| s.sprite),
                    is_in_liquid,
                },
            ),
        });
    }

    pub fn animate_magic_sparks(&mut self, char: CharacterId, color: Color) {
        self.character_animations.push(CharacterAnimation::new(
            char,
            0.0,
            0.5,
            CharacterAnimationKind::MagicSparks {
                particles: Default::default(),
                color,
            },
        ));
    }

    pub fn animate_started_configuring_ability(
        &mut self,
        actor_id: CharacterId,
        ability: &Ability,
    ) {
        println!("ANIMATE ABILITY: {:?} - {}", actor_id, ability.name);

        match ability.audio_visuals.animation {
            AbilityAnimation::CastSpell { .. } => {
                let duration = 0.25;
                let animation = CharacterAnimation::new(
                    actor_id,
                    0.0,
                    duration,
                    CharacterAnimationKind::TransformSprite {
                        timelines: vec![(
                            SpriteProperty::HideHandHeld {},
                            PropertyTimeline(vec![PropertyUpdate::linear(1.0, 0.5)]),
                        )],
                    },
                );
                self.character_animations.push(animation);

                self.animate_flipbook_at_char(actor_id, duration + 0.1, FlipbookId::MagicSpinUp);
            }
            _ => {}
        }
    }

    pub fn animate_initiating_ability(
        &mut self,
        actor_id: CharacterId,
        ability: &Ability,
        destination: Option<Position>,
    ) -> (f32, f32) {
        let actor = self.characters.get(&actor_id).unwrap();

        let mut delay = 0.0;

        let actor_pos = actor.pos();

        // Don't show preview for player ability; they issued it and it should feel snappy.
        if !actor.player_controlled() {
            delay = 0.7;
            self.character_animations.push(CharacterAnimation::new(
                actor.id(),
                0.0,
                delay,
                CharacterAnimationKind::OverrideAnticipation(CharacterActionAnticipation {
                    kind: ability_anticipation(ability, true),
                    facing: destination.map(|dst| (actor_pos, dst)),
                }),
            ));

            if let Some(target_pos) = destination {
                self.character_animations.push(CharacterAnimation::new(
                    actor.id(),
                    0.0,
                    0.5,
                    CharacterAnimationKind::AttackCrosshairPreview { target_pos },
                ));
            }
            let text = if ability.audio_visuals.speech != "" {
                ability.audio_visuals.speech
            } else {
                ability.name
            };
            self.character_animations.push(CharacterAnimation::new(
                actor_id,
                0.0,
                1.0,
                CharacterAnimationKind::speech(text),
            ));
        } else if ability.audio_visuals.speech != "" {
            self.character_animations.push(CharacterAnimation::new(
                actor.id(),
                0.0,
                1.0,
                CharacterAnimationKind::speech(ability.audio_visuals.speech),
            ));
        }

        let mut aim_duration = 0.0;

        let duration = match ability.audio_visuals.animation {
            AbilityAnimation::Dash => {
                panic!("animate_initiating_ability shouldn't be called for Dash");
            }
            AbilityAnimation::MeleeAttack => {
                self.animate_melee_attack(actor.id(), delay, destination.unwrap(), false);
                // The ability should resolve in the middle of the character's animation, before they retract from the target
                0.1
            }
            AbilityAnimation::ThrowWeapon(color) => {
                let target_pos = destination.unwrap();
                self.animate_melee_attack(actor.id(), delay, target_pos, false);

                let projectile_duration =
                    (0.02 * distance_between(actor_pos, target_pos)).max(0.15);
                let aim_duration = 0.0;
                self.add_effect(EffectData {
                    start_time: delay + aim_duration,
                    end_time: delay + aim_duration + projectile_duration,
                    kind: EffectKind::Graphics(
                        EffectPosition::StraightProjectile {
                            from: pos_f32(actor_pos),
                            to: pos_f32(target_pos),
                        },
                        EffectGraphics::Circle {
                            radius: 3.0,
                            end_radius: None,
                            fill: Some(color),
                            stroke: Some((BLACK, 3.0)),
                            fade: false,
                        },
                    ),
                });

                aim_duration + projectile_duration
            }
            AbilityAnimation::ShieldAttack => {
                self.animate_melee_attack(actor.id(), delay, destination.unwrap(), true);
                // The ability should resolve in the middle of the character's animation, before they retract from the target
                0.1
            }
            AbilityAnimation::RangedWeaponAttackLine => {
                aim_duration = self.animate_initiating_ranged_weapon_attack(
                    actor.id(),
                    delay,
                    destination.unwrap(),
                );
                let effect_duration = self.animate_ability_initiation_line(
                    actor_pos,
                    destination.unwrap(),
                    ability.audio_visuals.animation_color,
                    delay + aim_duration,
                );

                aim_duration + effect_duration / 2.0
            }
            AbilityAnimation::ThrowGrenade(color) => {
                let target_pos = destination.unwrap();

                let attacker_pos = self.active_char().pos();
                aim_duration = self.animate_throw_projectile(actor.id(), target_pos, delay, color);

                let projectile_duration = self.animate_gravitational_projectile(
                    delay + aim_duration,
                    color,
                    target_pos,
                    attacker_pos,
                );

                self.add_effect(EffectData {
                    start_time: delay + aim_duration + projectile_duration,
                    end_time: delay + aim_duration + projectile_duration + 0.2,
                    kind: EffectKind::Graphics(
                        EffectPosition::At(pos_f32(target_pos)),
                        EffectGraphics::Circle {
                            radius: 25.0,
                            end_radius: Some(5.0),
                            fill: None,
                            stroke: Some((RED, 2.0)),
                            fade: true,
                        },
                    ),
                });

                aim_duration + projectile_duration
            }
            AbilityAnimation::SpinAttack => {
                let duration = 0.4;
                let angle = PI * 0.05;

                self.character_animations.push(CharacterAnimation::new(
                    actor.id(),
                    delay,
                    duration,
                    CharacterAnimationKind::TransformSprite {
                        timelines: vec![
                            (
                                SpriteProperty::WeaponXOffsetCellW,
                                PropertyTimeline(vec![
                                    PropertyUpdate::linear(0.2, -1.0),
                                    PropertyUpdate::fixed(0.8),
                                    PropertyUpdate::linear(1.0, 0.0),
                                ]),
                            ),
                            (
                                SpriteProperty::CharacterRotateForward,
                                PropertyTimeline(vec![
                                    PropertyUpdate::linear(0.25, -angle),
                                    PropertyUpdate::linear(0.5, 0.0),
                                    PropertyUpdate::linear(0.75, angle),
                                    PropertyUpdate::linear(1.0, 0.0),
                                ]),
                            ),
                            (
                                SpriteProperty::FlipX,
                                PropertyTimeline(vec![
                                    PropertyUpdate::pow(0.25, 0.5, 3.0),
                                    PropertyUpdate::pow(0.5, 1.0, 0.3),
                                    PropertyUpdate::pow(0.75, 0.5, 3.0),
                                    PropertyUpdate::pow(1.0, 0.0, 0.3),
                                ]),
                            ),
                        ],
                    },
                ));

                // The ability should resolve in the middle of the character's animation
                duration / 2.0
            }

            AbilityAnimation::ConsumePotion => {
                self.animate_character_consuming_potion(actor_id, ability, delay)
            }

            AbilityAnimation::CastSpell(kind) => {
                let casting_duration =
                    self.animate_character_casting_spell(actor_id, ability, delay);

                let duration_until_impact = match kind {
                    SpellTravelAnimation::StraightProjectile { trailing_particles } => {
                        let duration = 0.03 * distance_between(actor_pos, destination.unwrap());
                        self.animate_circle_projectile(
                            delay + casting_duration,
                            duration,
                            ability.audio_visuals.animation_color,
                            actor_pos,
                            destination.unwrap(),
                            trailing_particles,
                        );
                        duration
                    }
                    SpellTravelAnimation::GravitationalProjectile => self
                        .animate_gravitational_projectile(
                            delay + casting_duration,
                            ability.audio_visuals.animation_color,
                            destination.unwrap(),
                            actor_pos,
                        ),
                    SpellTravelAnimation::Line { impact_time_ratio } => {
                        let visual_duration = self.animate_ability_initiation_line(
                            actor_pos,
                            destination.unwrap(),
                            ability.audio_visuals.animation_color,
                            delay + casting_duration,
                        );

                        visual_duration * impact_time_ratio
                    }
                    SpellTravelAnimation::Beam(id) => {
                        let visual_duration =
                            0.03 * distance_between(actor_pos, destination.unwrap());
                        self.add_effect(EffectData {
                            start_time: delay + casting_duration,
                            end_time: delay + casting_duration + visual_duration,
                            kind: EffectKind::BeamFx {
                                id,
                                from: pos_f32(actor_pos),
                                to: pos_f32(destination.unwrap()),
                            },
                        });

                        if ability.targets_single_character() {
                            visual_duration
                        } else {
                            // Targets should be affected before the line has travelled from start to end
                            visual_duration / 2.0
                        }
                    }
                    SpellTravelAnimation::None => 0.0,
                };

                casting_duration + duration_until_impact
            }
        };

        (delay + aim_duration, delay + duration)
    }

    fn animate_gravitational_projectile(
        &mut self,
        delay: f32,
        color: Color,
        target_pos: Position,
        source_pos: Position,
    ) -> f32 {
        let projectile_duration = 0.8;
        self.add_effect(EffectData {
            start_time: delay,
            end_time: delay + projectile_duration,
            kind: EffectKind::Graphics(
                EffectPosition::GravitationalProjectile {
                    upward_speed: 20.0,
                    from: pos_f32(source_pos),
                    to: pos_f32(target_pos),
                },
                EffectGraphics::Circle {
                    radius: 6.0,
                    end_radius: None,
                    fill: Some(color),
                    stroke: Some((BLACK, 3.0)),
                    fade: false,
                },
            ),
        });
        projectile_duration
    }

    fn animate_character_consuming_potion(
        &mut self,
        actor_id: CharacterId,
        ability: &Ability,
        delay: f32,
    ) -> f32 {
        let actor = self.characters.get(&actor_id).unwrap();
        let consumption_duration = 0.5;
        let animation_color = ability.audio_visuals.animation_color;

        // Wiggle back and forth
        let mut x_offsets = vec![];
        for i in 0..10 {
            let d = 0.05;
            let val = if i % 2 == 0 { -d } else { d };
            x_offsets.push(PropertyUpdate::linear(i as f32 / 10.0, val));
        }

        self.character_animations.push(CharacterAnimation::new(
            actor.id(),
            delay,
            consumption_duration,
            CharacterAnimationKind::TransformSprite {
                timelines: vec![
                    (
                        SpriteProperty::ReplaceHandHeldWith(self.potion_object(animation_color)),
                        PropertyTimeline(vec![PropertyUpdate::linear(0.0, 1.0)]),
                    ),
                    (
                        SpriteProperty::SpriteVariant(SpriteVariant::PreparingSpell),
                        PropertyTimeline(vec![PropertyUpdate::linear(0.0, 1.0)]),
                    ),
                    (
                        SpriteProperty::CharacterYOffsetCellW { jump: true },
                        PropertyTimeline(vec![PropertyUpdate::linear(1.0, -0.2)]),
                    ),
                    (
                        SpriteProperty::CharacterXOffsetCellW,
                        PropertyTimeline(x_offsets),
                    ),
                    (
                        SpriteProperty::CharacterRotateForward,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.2, -0.03 * PI),
                            PropertyUpdate::linear(0.5, 0.1 * PI),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                ],
            },
        ));

        // the result of the cast should start before we're done with all the recovery frames
        consumption_duration - 0.2
    }

    fn animate_character_casting_spell(
        &mut self,
        actor_id: CharacterId,
        ability: &Ability,
        delay: f32,
    ) -> f32 {
        let actor = self.characters.get(&actor_id).unwrap();
        let gathering_duration = 0.5;
        let casting_duration = 0.6;
        let animation_color = ability.audio_visuals.animation_color;

        self.character_animations.push(CharacterAnimation::new(
            actor_id,
            delay,
            gathering_duration,
            CharacterAnimationKind::GatheringMagicFromAir {
                color: animation_color,
            },
        ));

        // Wiggle back and forth
        let mut x_offsets = vec![];
        for i in 0..10 {
            let d = 0.05;
            let val = if i % 2 == 0 { -d } else { d };
            x_offsets.push(PropertyUpdate::linear(i as f32 / 10.0, val));
        }

        /*
        let weapon_rotation = if actor.has_equipped_melee_weapon() {
            PI * 0.3
        } else {
            -PI * 0.3
        };
         */

        self.character_animations.push(CharacterAnimation::new(
            actor.id(),
            delay,
            casting_duration,
            CharacterAnimationKind::TransformSprite {
                timelines: vec![
                    /*
                    (
                        SpriteProperty::WeaponRotation,
                        PropertyTimeline(vec![
                            PropertyUpdate::fixed(0.2),
                            PropertyUpdate::linear(0.7, weapon_rotation),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                     */
                    (
                        SpriteProperty::HideHandHeld,
                        PropertyTimeline(vec![PropertyUpdate::linear(0.0, 1.0)]),
                    ),
                    (
                        SpriteProperty::SpriteVariant(SpriteVariant::PreparingSpell),
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.0, 1.0),
                            PropertyUpdate::linear(0.4, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::SpriteVariant(SpriteVariant::ShootingSpell),
                        PropertyTimeline(vec![
                            PropertyUpdate::fixed(0.4),
                            PropertyUpdate::linear(0.4, 1.0),
                        ]),
                    ),
                    (
                        SpriteProperty::CharacterYOffsetCellW { jump: true },
                        PropertyTimeline(vec![PropertyUpdate::linear(1.0, -0.2)]),
                    ),
                    (
                        SpriteProperty::CharacterXOffsetCellW,
                        PropertyTimeline(x_offsets),
                    ),
                    (
                        SpriteProperty::CharacterRotateForward,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.2, -0.03 * PI),
                            PropertyUpdate::linear(0.5, 0.1 * PI),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                ],
            },
        ));

        // the result of the cast should start before we're done with all the recovery frames
        casting_duration - 0.2
    }

    fn animate_ability_initiation_line(
        &mut self,
        caster_pos: Position,
        area_pos: Position,
        color: Color,
        delay: f32,
    ) -> f32 {
        let distance = distance_between(caster_pos, area_pos);
        let duration = 0.03 * distance;
        self.add_effect(EffectData {
            start_time: delay,
            end_time: delay + duration,
            kind: EffectKind::Line {
                color,
                thickness: 10.0,
                end_thickness: Some(20.0),
                extend_gradually: false,
                from: pos_f32(caster_pos),
                to: pos_f32(area_pos),
            },
        });
        duration
    }

    fn animate_circle_projectile(
        &mut self,
        start_time: f32,
        duration: f32,
        animation_color: Color,
        caster_pos: Position,
        target_pos: Position,
        trailing_particles: Option<FlipbookId>,
    ) {
        // Chest height - not feet
        let source = (caster_pos.0, caster_pos.1 - 1);
        let destination = (target_pos.0, target_pos.1 - 1);

        for i in 0..4 {
            self.add_effect(EffectData {
                start_time: start_time + i as f32 * 0.025,
                end_time: start_time + duration + i as f32 * 0.025,
                kind: EffectKind::Graphics(
                    EffectPosition::StraightProjectile {
                        from: pos_f32(source),
                        to: pos_f32(destination),
                    },
                    EffectGraphics::Circle {
                        radius: 12.0 - i as f32 * 2.0,
                        end_radius: None,
                        fill: Some(animation_color),
                        stroke: Some((Color::new(0.9, 0.9, 0.9, 0.5), 2.0)),
                        fade: true,
                    },
                ),
            });
        }

        if let Some(flipbook_id) = trailing_particles {
            self.add_effect(EffectData {
                start_time: start_time + 0.05,
                end_time: start_time + duration + 0.05,
                kind: EffectKind::Graphics(
                    EffectPosition::StraightProjectile {
                        from: pos_f32(source),
                        to: pos_f32(destination),
                    },
                    EffectGraphics::ParticleEmitter(ParticleEmitter::new(
                        0.02..=0.02,
                        ParticleEmitterKind::Flipbook {
                            texture_alpha: 0.5,
                            id: flipbook_id,
                        },
                    )),
                ),
            });
        }
    }

    pub fn animate_attack_reaction(
        &mut self,
        reactor_id: CharacterId,
        delay: f32,
        duration: f32,
        attacker_pos: Position,
        with_shield: bool,
    ) {
        let reactor_pos = self.character_screen_pos(self.characters.get(&reactor_id).unwrap());
        let attacker_pos = self.grid_pos_to_screen(attacker_pos);

        let direction = Vec2::from(reactor_pos) - Vec2::from(attacker_pos);
        let displacement = Vec2::ZERO.move_towards(direction, 0.1);
        let weapon_rotation = PI * 0.3;

        let mut timelines = vec![
            (
                SpriteProperty::CharacterXOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, displacement.x, 2.0),
                    PropertyUpdate::fixed(0.8),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
            (
                SpriteProperty::CharacterYOffsetCellW { jump: false },
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, displacement.y, 2.0),
                    PropertyUpdate::fixed(0.8),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
            (
                // Lean slightly backwards
                SpriteProperty::CharacterRotateForward,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.1, -PI * 0.05, 2.0),
                    PropertyUpdate::fixed(0.9),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
        ];

        if with_shield {
            timelines.push((
                SpriteProperty::ShieldXOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, 0.2, 2.0),
                    PropertyUpdate::fixed(0.9),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ));

            timelines.push((
                SpriteProperty::ShieldYOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, -0.4, 2.0),
                    PropertyUpdate::fixed(0.9),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ));
        } else {
            timelines.push((
                SpriteProperty::WeaponRotation,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.3, weapon_rotation, 2.0),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ));
        }

        self.character_animations.push(CharacterAnimation::new(
            reactor_id,
            delay,
            duration,
            CharacterAnimationKind::TransformSprite { timelines },
        ));
    }

    pub fn animate_character_attacking(
        &mut self,
        attacker: CharacterId,
        target: CharacterId,
        ranged: bool,
    ) -> (f32, f32) {
        let attacker = &self.characters[&attacker];
        let target = &self.characters[&target];
        let target_pos = target.pos();

        let mut delay = 0.0;

        // Don't show preview for player attack; they issued it and it should feel snappy.
        if !attacker.player_controlled() {
            delay = 0.7;
            self.character_animations.push(CharacterAnimation::new(
                attacker.id(),
                0.0,
                0.5,
                CharacterAnimationKind::AttackCrosshairPreview { target_pos },
            ));
        }

        let attacker_pos = attacker.pos();

        let mut aim_duration = 0.0;

        let duration = if ranged {
            let projectile_duration = (0.02 * distance_between(attacker_pos, target_pos)).max(0.15);

            aim_duration =
                self.animate_initiating_ranged_weapon_attack(attacker.id(), delay, target_pos);

            self.add_effect(EffectData {
                start_time: delay + aim_duration,
                end_time: delay + aim_duration + projectile_duration,
                kind: EffectKind::Graphics(
                    EffectPosition::GravitationalProjectile {
                        upward_speed: 9.0,
                        from: pos_f32(attacker_pos),
                        to: pos_f32(target_pos),
                    },
                    EffectGraphics::Circle {
                        radius: 3.0,
                        end_radius: None,
                        fill: Some(RED),
                        stroke: Some((BLACK, 3.0)),
                        fade: false,
                    },
                ),
            });

            self.add_effect(EffectData {
                start_time: delay + aim_duration + projectile_duration,
                end_time: delay + aim_duration + projectile_duration + 0.2,
                kind: EffectKind::Graphics(
                    EffectPosition::At(pos_f32(target_pos)),
                    EffectGraphics::Circle {
                        radius: 25.0,
                        end_radius: Some(5.0),
                        fill: None,
                        stroke: Some((RED, 2.0)),
                        fade: true,
                    },
                ),
            });
            (projectile_duration - 0.1).max(0.0)
        } else {
            self.animate_melee_attack(attacker.id(), delay, target_pos, false);
            0.1
        };

        (delay + aim_duration, delay + aim_duration + duration)
    }

    fn animate_throw_projectile(
        &mut self,
        thrower_id: CharacterId,
        target_pos: Position,
        delay: f32,
        projectile_color: Color,
    ) -> f32 {
        let duration = 0.8;

        let thrower_pos = self.character_screen_pos(&self.characters.get(&thrower_id).unwrap());
        let target_pos = Vec2::new(
            self.grid_x_to_screen(target_pos.0),
            self.grid_y_to_screen(target_pos.1),
        );

        let direction = target_pos - Vec2::from(thrower_pos);
        let displacement = -Vec2::ZERO.move_towards(direction, 0.7);

        self.character_animations.push(CharacterAnimation::new(
            thrower_id,
            delay,
            duration,
            CharacterAnimationKind::TransformSprite {
                timelines: vec![
                    (
                        SpriteProperty::CharacterXOffsetCellW,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.5, displacement.x),
                            PropertyUpdate::linear(0.6, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::CharacterYOffsetCellW { jump: false },
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.5, displacement.y),
                            PropertyUpdate::linear(0.6, 0.0),
                        ]),
                    ),
                    (
                        // Lean backward, and then snap forward to "throw"
                        SpriteProperty::CharacterRotateForward,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.5, -PI * 0.25),
                            PropertyUpdate::linear(0.6, PI * 0.01),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::ReplaceHandHeldWith(
                            self.throwable_object(projectile_color),
                        ),
                        /*
                         {
                            color: projectile_color,
                            radius_cell_w: 0.25,
                            outline: true,
                        },
                         */
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.0, 1.0),
                            // Hold it until it's been thrown
                            PropertyUpdate::fixed(0.55),
                            PropertyUpdate::linear(0.6, 0.0),
                        ]),
                    ),
                ],
            },
        ));

        duration * 0.55
    }

    fn animate_initiating_ranged_weapon_attack(
        &mut self,
        attacker_id: CharacterId,
        delay: f32,
        target_pos: Position,
    ) -> f32 {
        let duration = 0.8;

        let attacker_pos = self.character_screen_pos(&self.characters.get(&attacker_id).unwrap());
        let target_pos = Vec2::new(
            self.grid_x_to_screen(target_pos.0),
            self.grid_y_to_screen(target_pos.1),
        );

        let direction = target_pos - Vec2::from(attacker_pos);
        let displacement = -Vec2::ZERO.move_towards(direction, 0.5);

        let weapon_rotation = -PI * 0.3;

        self.character_animations.push(CharacterAnimation::new(
            attacker_id,
            delay,
            duration,
            CharacterAnimationKind::TransformSprite {
                timelines: vec![
                    (
                        SpriteProperty::CharacterXOffsetCellW,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.2, displacement.x),
                            PropertyUpdate::fixed(0.8),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::CharacterYOffsetCellW { jump: false },
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.2, displacement.y),
                            PropertyUpdate::fixed(0.8),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                    (
                        // Lean backward
                        SpriteProperty::CharacterRotateForward,
                        PropertyTimeline(vec![
                            PropertyUpdate::fixed(0.2),
                            PropertyUpdate::linear(0.4, -PI * 0.05),
                            PropertyUpdate::fixed(0.8),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::WeaponRotation,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.05, weapon_rotation),
                            PropertyUpdate::fixed(0.9),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                ],
            },
        ));

        duration * 0.5
    }

    fn animate_melee_attack(
        &mut self,
        attacker_id: CharacterId,
        delay: f32,
        target_pos: Position,
        with_shield: bool,
    ) {
        let duration = 0.4;
        let attacker = self.characters.get(&attacker_id).unwrap();
        let attacker_pos = self.character_screen_pos(&attacker);
        let target_pos = Vec2::new(
            self.grid_x_to_screen(target_pos.0),
            self.grid_y_to_screen(target_pos.1),
        );

        let direction = target_pos - Vec2::from(attacker_pos);
        let displacement = Vec2::ZERO.move_towards(direction, 0.8);
        let jump_amount = 0.3;

        let mut timelines = vec![
            (
                SpriteProperty::CharacterXOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, displacement.x, 2.0),
                    PropertyUpdate::fixed(0.8),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
            (
                SpriteProperty::CharacterYOffsetCellW { jump: false },
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, displacement.y - jump_amount, 2.0),
                    PropertyUpdate::pow(0.3, displacement.y, 2.0),
                    PropertyUpdate::fixed(0.8),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
            (
                // Squish the sprite horizontally very slightly, to hint at rotation in the z axis
                SpriteProperty::FlipX,
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.2, 0.1),
                    PropertyUpdate::fixed(0.8),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
            (
                // Lean forward
                SpriteProperty::CharacterRotateForward,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, PI * 0.08, 2.0),
                    PropertyUpdate::fixed(0.8),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
        ];

        if with_shield {
            timelines.push((
                SpriteProperty::ShieldXOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, 0.2, 2.0),
                    PropertyUpdate::fixed(0.9),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ));

            timelines.push((
                SpriteProperty::ShieldYOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::pow(0.2, -0.4, 2.0),
                    PropertyUpdate::fixed(0.9),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ));
        } else {
            let weapon_sprite = attacker
                .weapon(HandType::MainHand)
                .map(|w| w.sprite)
                .flatten();
            // TODO: Generalize this into a weapon animation concept (instead of hard-coding here): thrust / overhead / ...
            if weapon_sprite == Some(EquipmentSpriteId::Spear) {
                // thrust forward
                timelines.push((
                    SpriteProperty::WeaponXOffsetCellW,
                    PropertyTimeline(vec![
                        PropertyUpdate::pow(0.3, 1.0, 2.0),
                        PropertyUpdate::linear(1.0, 0.0),
                    ]),
                ));
                // rotate upward, to counteract character leaning forward
                timelines.push((
                    SpriteProperty::WeaponRotation,
                    PropertyTimeline(vec![
                        PropertyUpdate::pow(0.3, -PI * 0.2, 2.0),
                        PropertyUpdate::linear(1.0, 0.0),
                    ]),
                ));
            } else {
                // overhead swing
                timelines.push((
                    SpriteProperty::WeaponRotation,
                    PropertyTimeline(vec![
                        PropertyUpdate::pow(0.3, PI * 0.3, 2.0),
                        PropertyUpdate::linear(1.0, 0.0),
                    ]),
                ));
            }
        }

        self.character_animations.push(CharacterAnimation::new(
            attacker_id,
            delay,
            duration,
            CharacterAnimationKind::TransformSprite { timelines },
        ));
    }

    pub fn animate_character_health_change(
        &mut self,
        character_id: CharacterId,
        previous_health: u32,
        duration: f32,
    ) {
        self.character_animations.push(CharacterAnimation::new(
            character_id,
            0.0,
            duration,
            CharacterAnimationKind::HealthLost {
                previous: previous_health,
            },
        ));
    }

    pub fn animate_character_shaking(
        &mut self,
        character_id: CharacterId,
        start: f32,
        amount: f32,
    ) {
        let duration = 0.4;
        self.character_animations.push(CharacterAnimation::new(
            character_id,
            start,
            duration,
            CharacterAnimationKind::TransformSprite {
                timelines: vec![(
                    SpriteProperty::CharacterXOffsetCellW,
                    PropertyTimeline(vec![
                        PropertyUpdate::linear(0.125, amount),
                        PropertyUpdate::linear(0.375, -amount),
                        PropertyUpdate::linear(0.625, amount * 0.5),
                        PropertyUpdate::linear(0.875, -amount * 0.5),
                        PropertyUpdate::linear(1.0, 0.0),
                    ]),
                )],
            },
        ));
    }

    pub fn animate_character_reeling_back_from_hit(
        &mut self,
        attacker_pos: Position,
        character_id: CharacterId,
        start: f32,
    ) {
        let duration = 0.4;
        let char = self.characters.get(&character_id).unwrap();

        let mut rotation = PI * 0.2;
        let dx = char.pos().0 - attacker_pos.0;
        let dy = char.pos().1 - attacker_pos.1;
        let attacked_from_west = dx > 0;
        if attacked_from_west != char.is_facing_east() {
            rotation *= -1.0;
        }
        let offset_cell_w = 0.2;
        let timelines = vec![
            (
                SpriteProperty::CharacterRotateForward,
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.2, rotation),
                    PropertyUpdate::linear(0.7, 0.0),
                ]),
            ),
            (
                SpriteProperty::FlipX,
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.2, 0.15),
                    PropertyUpdate::fixed(0.8),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
            (
                SpriteProperty::SinkIntoGroundRatio,
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.1, 0.1),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
            (
                SpriteProperty::CharacterXOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.3, offset_cell_w * dx.signum() as f32),
                    PropertyUpdate::fixed(0.6),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
            (
                SpriteProperty::CharacterYOffsetCellW { jump: false },
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.3, offset_cell_w * dy.signum() as f32),
                    PropertyUpdate::fixed(0.6),
                    PropertyUpdate::linear(1.0, 0.0),
                ]),
            ),
        ];

        self.character_animations.push(CharacterAnimation::new(
            character_id,
            start,
            duration,
            CharacterAnimationKind::TransformSprite { timelines },
        ));
    }

    pub fn animate_character_spawn_from_ground(&mut self, character_id: CharacterId) -> f32 {
        let duration = 1.5;

        let char_pos = self.characters.get(&character_id).unwrap().pos_f32();

        self.add_effect(EffectData {
            start_time: 0.5,
            end_time: duration,
            kind: EffectKind::Graphics(
                EffectPosition::At(char_pos),
                EffectGraphics::ParticleEmitter(ParticleEmitter::new(
                    0.1..=0.1,
                    ParticleEmitterKind::SpawnFromGround,
                )),
            ),
        });

        let x_offset = 0.1;
        self.character_animations.push(CharacterAnimation::new(
            character_id,
            0.0,
            duration,
            CharacterAnimationKind::TransformSprite {
                timelines: vec![
                    (
                        SpriteProperty::Hide,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.0, 1.0),
                            PropertyUpdate::fixed(0.5),
                            PropertyUpdate::linear(0.5, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::SinkIntoGroundRatio,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.5, 1.0),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::CharacterXOffsetCellW,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.5, x_offset),
                            PropertyUpdate::linear(0.6, -x_offset),
                            PropertyUpdate::linear(0.7, x_offset),
                            PropertyUpdate::linear(0.8, -x_offset),
                            PropertyUpdate::linear(0.9, x_offset),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::CharacterRotateForward,
                        PropertyTimeline(vec![
                            PropertyUpdate::linear(0.5, PI * 0.1),
                            PropertyUpdate::linear(0.7, -PI * 0.1),
                            PropertyUpdate::linear(0.9, PI * 0.05),
                            PropertyUpdate::linear(1.0, 0.0),
                        ]),
                    ),
                    (
                        SpriteProperty::HideHandHeld,
                        PropertyTimeline(vec![PropertyUpdate::linear(0.0, 1.0)]),
                    ),
                ],
            },
        ));

        self.character_animations.push(CharacterAnimation::new(
            character_id,
            0.0,
            duration,
            CharacterAnimationKind::HideLabel,
        ));

        duration
    }

    pub fn animate_circle_area_impact(
        &mut self,
        ability: Option<&Ability>,
        circle: ConcreteCircle,
        start_time: f32,
        color: Color,
    ) {
        if matches!(
            ability.map(|a| a.id),
            Some(AbilityId::Inspire) | Some(AbilityId::Kill)
        ) {
            return;
        }

        if let Some(ability) = ability {
            if let Some(FlipbookWithDuration { id, duration }) =
                ability.audio_visuals.circle_center_target_effect
            {
                self.animate_flipbook_at_pos(
                    // Chest height
                    (circle.center.0 as f32 + 0.5, circle.center.1 as f32 - 0.5),
                    duration,
                    id,
                );
            }

            if ability.audio_visuals.wobble_circle {
                let duration = 1.0;
                self.add_effect(EffectData {
                    start_time,
                    end_time: start_time + duration,
                    kind: EffectKind::Graphics(
                        EffectPosition::At(pos_f32(circle.center)),
                        EffectGraphics::Wobble {
                            radius_cell_w: circle.radius.into(),
                        },
                    ),
                });
            }
        }

        let area_duration = 1.5;
        let cell_w = self.cell_w();
        self.add_effect(EffectData {
            start_time,
            end_time: start_time + area_duration,
            kind: EffectKind::Graphics(
                EffectPosition::At(pos_f32(circle.center)),
                EffectGraphics::Circle {
                    radius: f32::from(circle.radius) * cell_w * 0.1,
                    end_radius: Some(f32::from(circle.radius) * cell_w),
                    //fill: Some(Color::new(1.0, 1.0, 1.0, 0.3)),
                    fill: Some(color.with_alpha(0.5)),
                    //fill: Some(fill_color),
                    stroke: None,
                    fade: true,
                },
            ),
        });
    }

    pub fn animate_ability_target_hit(
        &mut self,
        source_pos: Position,
        target_id: CharacterId,
        audio_visuals: &AudioVisuals,
        start_time: f32,
    ) {
        if let Some(FlipbookWithDuration { id, duration }) = audio_visuals.character_target_effect {
            self.animate_flipbook_at_char(target_id, duration, id);
        }

        if let Some(color) = audio_visuals.target_magic_sparks {
            self.animate_magic_sparks(target_id, color);
        }

        if self.characters.get(&target_id).unwrap().is_being_pushed() {
            self.animate_flipbook_at_char(target_id, 0.5, FlipbookId::Poof);
        } else {
            match audio_visuals.target_reaction {
                AbilityVisualReaction::ReelBack => {
                    self.animate_character_reeling_back_from_hit(source_pos, target_id, start_time);
                }
                AbilityVisualReaction::Dislike => {
                    self.animate_character_shaking(target_id, start_time, 0.3);
                }
                AbilityVisualReaction::Enjoy => {
                    self.animate_character_shaking(target_id, start_time, 0.15);
                }
            }
        }
    }

    pub fn animate_flipbook_at_char(
        &mut self,
        character_id: CharacterId,
        duration: f32,
        id: FlipbookId,
    ) {
        let pos = self.characters.get(&character_id).unwrap().pos();
        let pos = (pos.0 as f32 + 0.5, pos.1 as f32);
        self.animate_flipbook_at_pos(pos, duration, id);
    }

    fn animate_flipbook_at_pos(&mut self, grid_pos: (f32, f32), duration: f32, id: FlipbookId) {
        self.add_effect(EffectData {
            start_time: 0.0,
            end_time: duration,
            kind: EffectKind::Graphics(
                EffectPosition::At(grid_pos),
                EffectGraphics::FlipBook {
                    animation: FlipbookAnimation::of(id),
                },
            ),
        });
    }

    pub fn animate_character_lost_ap(&mut self, character_id: CharacterId, amount: u32) {
        //println!("animate char lost ap: {}, {}", character_id, amount);
        self.character_animations.push(CharacterAnimation::new(
            character_id,
            0.0,
            0.8,
            CharacterAnimationKind::ApLost { amount },
        ));
    }

    pub fn animate_character_bumping_into_something(
        &mut self,
        character_id: CharacterId,
        start_time: f32,
        direction: (i32, i32),
    ) -> f32 {
        assert!(
            direction != (0, 0) && (direction.0 == 0 || direction.1 == 0),
            "Invalid direction: {:?}",
            direction
        );

        let char = &self.characters[&character_id];

        let moving_west = direction.0 < 0;
        let mut rotation = PI * 0.25;
        if char.is_facing_east() == moving_west {
            rotation *= -1.0;
        }

        let mut timelines = vec![(
            SpriteProperty::CharacterRotateForward,
            PropertyTimeline(vec![
                PropertyUpdate::linear(0.0, rotation),
                PropertyUpdate::linear(0.75, rotation * 0.7),
                PropertyUpdate::linear(0.85, 0.0),
                PropertyUpdate::linear(0.95, -rotation * 0.3),
                PropertyUpdate::linear(1.0, 0.0),
            ]),
        )];

        let collision_point;
        let dist = 0.7;
        if direction.0 != 0 {
            let dx = dist * direction.0.signum() as f32;
            collision_point = (char.pos().0 as f32 + dx, char.pos().1 as f32);
            timelines.push((
                SpriteProperty::CharacterXOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.2, dx),
                    PropertyUpdate::fixed(0.75),
                    PropertyUpdate::linear(0.9, 0.0),
                ]),
            ));
        } else {
            let dy = dist * direction.1.signum() as f32;
            collision_point = (char.pos().0 as f32, char.pos().1 as f32 + dy);
            timelines.push((
                SpriteProperty::CharacterYOffsetCellW { jump: false },
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.2, dy),
                    PropertyUpdate::fixed(0.75),
                    PropertyUpdate::linear(0.9, 0.0),
                ]),
            ));
        }

        self.animate_flipbook_at_pos(collision_point, 0.5, FlipbookId::Bonk);

        self.character_animations.push(CharacterAnimation::new(
            character_id,
            start_time,
            0.5,
            CharacterAnimationKind::TransformSprite { timelines },
        ));

        1.3
    }

    pub fn animate_character_balancing_on_edge(
        &mut self,
        character_id: CharacterId,
        direction: (i32, i32),
    ) -> f32 {
        assert!(
            direction != (0, 0) && (direction.0 == 0 || direction.1 == 0),
            "Invalid direction: {:?}",
            direction
        );

        self.animate_character_speaking(character_id, 0.7, 1.0, "Phew");

        let falling_west = direction.0 < 0;
        let mut rotation = PI * 0.15;
        if self.characters[&character_id].is_facing_east() == falling_west {
            rotation *= -1.0;
        }

        let mut timelines = vec![(
            SpriteProperty::CharacterRotateForward,
            PropertyTimeline(vec![
                PropertyUpdate::linear(0.25, rotation),
                PropertyUpdate::linear(0.5, rotation * 0.7),
                PropertyUpdate::linear(0.75, rotation * 0.85),
                PropertyUpdate::linear(0.9, 0.0),
                PropertyUpdate::linear(0.95, -rotation * 0.3),
                PropertyUpdate::linear(1.0, 0.0),
            ]),
        )];

        let dist = 1.0;
        if direction.0 != 0 {
            timelines.push((
                SpriteProperty::CharacterXOffsetCellW,
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.2, dist * direction.0.signum() as f32),
                    PropertyUpdate::fixed(0.75),
                    PropertyUpdate::linear(0.9, 0.0),
                ]),
            ));
        } else {
            timelines.push((
                SpriteProperty::CharacterYOffsetCellW { jump: false },
                PropertyTimeline(vec![
                    PropertyUpdate::linear(0.2, dist * direction.1.signum() as f32),
                    PropertyUpdate::fixed(0.75),
                    PropertyUpdate::linear(0.9, 0.0),
                ]),
            ));
        }

        self.character_animations.push(CharacterAnimation::new(
            character_id,
            0.0,
            0.8,
            CharacterAnimationKind::TransformSprite { timelines },
        ));

        1.3
    }

    pub fn animate_character_speaking(
        &mut self,
        character_id: CharacterId,
        delay: f32,
        duration: f32,
        text: &'static str,
    ) {
        self.character_animations.push(CharacterAnimation::new(
            character_id,
            delay,
            duration,
            CharacterAnimationKind::speech(text),
        ));
    }

    pub fn remove_dead(&mut self) {
        let mut removed = vec![];
        self.characters.retain(|_id, ch| {
            if ch.is_dead() {
                removed.push(ch.id());
                false
            } else {
                true
            }
        });
        for id in removed {
            self.on_removed_character(id);
        }
    }

    fn on_removed_character(&mut self, id: CharacterId) {
        if self.hovered_character == Some(id) {
            self.hovered_character = None;
        }

        if self.selected_player_character_id == Some(id) {
            // TODO what about when all PC:s have died?
            self.selected_player_character_id = self
                .characters
                .values()
                .find(|ch| ch.player_controlled())
                .map(|ch| ch.id());
        }

        self.character_animations.retain(|a| a.character_id != id);
    }

    fn routes(&self, character_id: CharacterId) -> Ref<'_, IndexMap<(i32, i32), ChartNode>> {
        let character = &self.characters[&character_id];
        let pos: (i32, i32) = character.pos();
        let routes = self.pathfind_grid.explore_outward(
            character_id,
            pos,
            character.movement_range(),
            None,
            TraversalType::SlowedDownBySurface,
        );

        //dbg!(routes.len());

        routes
    }

    pub fn update(
        &mut self,
        active_character_id: CharacterId,
        selected_player_character_id: Option<CharacterId>,
        action_usability_problem: Option<UsabilityProblem>,
        mut elapsed: f32,
        pause_animations: bool,
    ) {
        let actual_elapsed = elapsed;
        if let Some(countdown) = self.exclamation_pause_countdown.as_mut() {
            *countdown -= elapsed;
            elapsed = 0.0;
            if *countdown < 0.0 {
                self.exclamation_pause_countdown = None;
            }
        } else if pause_animations {
            elapsed = 0.0;
        }

        self.active_character_id = active_character_id;
        self.action_usability_problem = action_usability_problem;
        self.selected_player_character_id = selected_player_character_id;

        for preview in self.target_effect_previews.values_mut() {
            preview.update(elapsed);
        }

        for effect in &mut self.effects {
            if effect.is_text() {
                effect.age += actual_elapsed;
            } else {
                effect.age += elapsed;
            }
        }
        self.effects.retain(|e| e.age <= e.data.end_time);
        for effect in &self.effects {
            if let EffectKind::Graphics(pos, EffectGraphics::ParticleEmitter(particle_emitter)) =
                &effect.data.kind
            {
                let t = effect.elapsed_duration_ratio();
                if t >= 0.0 {
                    self.update_particle_emitter(pos, elapsed, t, particle_emitter);
                }
            }
        }

        self.update_particles(elapsed);

        for a in self.character_animations.iter_mut() {
            let char_pos = &self.characters[&a.character_id].pos();
            if a.is_text() {
                // Only text (such as the reaction exclamation mark) should be animated during an exclamation pause
                a.update(*char_pos, actual_elapsed);
            } else {
                a.update(*char_pos, elapsed);
            }
        }
        self.character_animations
            .retain(|a| a.remaining_duration > 0.0);

        if let Some((_ability_id, emitter)) = &self.ability_cast_particle_emitter {
            let char_pos = self.active_char().pos_f32();
            self.update_particle_emitter(&EffectPosition::At(char_pos), elapsed, 0.0, emitter);
            //emitter.update(*char_pos, elapsed);
        }

        let camera_speed = 5.0;
        if is_key_down(KeyCode::Left) {
            self.pan_camera(-camera_speed, 0.0);
        }
        if is_key_down(KeyCode::Right) {
            self.pan_camera(camera_speed, 0.0);
        }
        if is_key_down(KeyCode::Up) {
            self.pan_camera(0.0, -camera_speed);
        }
        if is_key_down(KeyCode::Down) {
            self.pan_camera(0.0, camera_speed);
        }
    }

    fn zoom(&mut self, i: isize) {
        self.zoom_index = ((self.zoom_index as isize) + i)
            .max(0)
            .min(ZOOM_LEVELS.len() as isize - 1) as usize;

        let w = screen_width();
        let h = screen_height();

        let camera_center = (
            self.camera_position.0.get() + w / 2.0,
            self.camera_position.1.get() + h / 2.0,
        );

        let new_rect_w = ZOOM_LEVELS[self.zoom_index];
        let factor = new_rect_w as f32 / self.rect_w as f32;
        self.rect_w = new_rect_w;
        let new_camera_center = (camera_center.0 * factor, camera_center.1 * factor);
        self.camera_position.0.set(new_camera_center.0 - w / 2.0);
        self.camera_position.1.set(new_camera_center.1 - h / 2.0);
    }

    pub fn exclamation_pause(&mut self, duration: f32) {
        self.exclamation_pause_countdown = Some(duration);
    }

    pub fn add_debug_text(
        &mut self,
        character: CharacterId,
        text: impl Into<String>,
        duration: f32,
    ) {
        let char = &self.characters[&character];
        self.add_effect(EffectData {
            start_time: 0.0,
            end_time: duration,
            kind: EffectKind::Graphics(
                EffectPosition::At(char.pos_f32()),
                EffectGraphics::Text(TextGraphics {
                    status_texture: None,
                    text: text.into(),
                    font: SIMPLE_FONT.get().unwrap().clone(),
                    font_size: 32,
                    color: MAGENTA,
                    start_offset: (0.0, 0.0),
                    movement: None,
                    background: true,
                }),
            ),
        });
    }

    pub fn add_text_effect(
        &mut self,
        character_id: CharacterId,
        start_time: f32,
        text_effect: TextEffect,
    ) -> bool {
        match text_effect {
            TextEffect::ApplyEffect(applied_effect) => {
                let mut f = String::new();
                let mut texture = None;

                let style = match applied_effect {
                    AppliedEffect::WasPushed(_) => return false,
                    AppliedEffect::LostActionPoints(n) => {
                        if self.active_character_id == character_id {
                            // When active character "loses" AP, they're most likely just spending it.
                            // That shouldn't show up as a text effect on the grid
                            return false;
                        }

                        for _ in 0..n {
                            f.push_str("|<lose_ap>|");
                        }

                        TextEffectStyle::NegativeEffect
                    }
                    AppliedEffect::GainedActionPoints(n) => {
                        f.push_str(&format!("{n} |<ap>|"));
                        TextEffectStyle::PositiveEffect
                    }
                    AppliedEffect::GainedCondition(ApplyCondition { condition, .. }) => {
                        f.push_str(condition.name());
                        texture = Some(condition.status_id());
                        if condition.is_positive() {
                            TextEffectStyle::PositiveEffect
                        } else {
                            TextEffectStyle::NegativeEffect
                        }
                    }
                    AppliedEffect::EnteredStance(stance) => {
                        f.push_str(stance.condition().name());
                        texture = Some(stance.condition().status_id());
                        TextEffectStyle::PositiveEffect
                    }
                    AppliedEffect::LostHealth { damage: dmg, .. } => {
                        f.push_str(&format!("{}", dmg));
                        TextEffectStyle::RegularHit
                    }
                    AppliedEffect::GainedHealth(n) => {
                        f.push_str(&format!("{}", n));
                        TextEffectStyle::Heal
                    }
                    AppliedEffect::GainedStamina(n) => {
                        f.push_str(&format!("{n} |<stamina>|"));
                        TextEffectStyle::PositiveEffect
                    }
                    AppliedEffect::GainedMana(n) => {
                        f.push_str(&format!("{n} |<mana>|"));
                        TextEffectStyle::PositiveEffect
                    }
                    AppliedEffect::GainedMovement(n) => {
                        f.push_str(&format!("{n} |<boot>|"));
                        TextEffectStyle::PositiveEffect
                    }
                    AppliedEffect::LostCondition { condition, .. } => {
                        f.push_str(&format!("|<strikethrough>{}|", condition.name()));
                        texture = Some(condition.status_id());
                        TextEffectStyle::PositiveEffect
                    }
                    AppliedEffect::Escaped => {
                        f.push_str("Escaped");
                        TextEffectStyle::PositiveEffect
                    }
                    AppliedEffect::Dodged => {
                        f.push_str("Miss!");
                        TextEffectStyle::MissOrResist
                    }
                    AppliedEffect::Resisted { .. } => {
                        f.push_str("Resist!");
                        TextEffectStyle::MissOrResist
                    }
                };

                self._add_text_effect(character_id, start_time, 2.0, texture, f.trim(), style);
            }
            TextEffect::Effect {
                text,
                icon,
                positive,
            } => {
                let style = if positive {
                    TextEffectStyle::PositiveEffect
                } else {
                    TextEffectStyle::NegativeEffect
                };
                self._add_text_effect(character_id, start_time, 2.0, icon, text, style);
            }

            TextEffect::CriticalHit => {
                self._add_text_effect(
                    character_id,
                    start_time,
                    1.5,
                    None,
                    "Critical Hit!",
                    TextEffectStyle::CriticalHitLabel,
                );
            }
            TextEffect::ReactionExclamation => {
                self._add_text_effect(
                    character_id,
                    start_time,
                    1.0,
                    None,
                    "!".to_string(),
                    TextEffectStyle::ReactionExclamation,
                );
            }
        }

        true
    }

    fn _add_text_effect(
        &mut self,
        character_id: CharacterId,
        start_time: f32,
        duration: f32,
        status_texture: Option<StatusId>,
        text: impl Into<String>,
        style: TextEffectStyle,
    ) {
        let text = text.into();

        let mut rng = rand::rng();

        let mut font = &self.big_font;
        let mut font_size = 28;
        let mut rise_indefinitely = true;
        let mut background = false;
        let color = match style {
            TextEffectStyle::PositiveEffect => {
                font = &self.big_font;
                font_size = 12;
                rise_indefinitely = false;
                background = true;
                WHITE
                //Color::new(0.8, 1.0, 0.8, 1.0)
            }
            TextEffectStyle::NegativeEffect => {
                font = &self.big_font;
                font_size = 12;
                rise_indefinitely = false;
                background = true;
                WHITE
                //Color::new(1.0, 0.8, 0.8, 1.0)
            }
            TextEffectStyle::Heal => GREEN,
            TextEffectStyle::MissOrResist => {
                font_size = 24;
                rise_indefinitely = false;
                WHITE
            }
            TextEffectStyle::CriticalHitLabel => {
                font_size = 24;
                rise_indefinitely = false;
                RED
            }
            TextEffectStyle::ReactionExclamation => {
                rise_indefinitely = false;
                background = true;
                ORANGE
            }
            TextEffectStyle::RegularHit => rgb(201, 226, 118),
        };

        let mut text_graphics = TextGraphics {
            status_texture,
            text,
            font: font.clone(),
            font_size,
            color,
            start_offset: (0.0, 0.0),
            movement: None,
            background,
        };

        if rise_indefinitely {
            text_graphics.movement = Some((
                rng.random_range(-1.0..1.0) * 30.0,
                rng.random_range(0.2..1.0) * 40.0,
            ));
            text_graphics.start_offset =
                (rng.random_range(-0.3..=0.3), rng.random_range(-0.3..=0.3));

            let character = self.characters.get(&character_id).unwrap();

            self.add_effect(EffectData {
                start_time,
                end_time: start_time + duration,
                kind: EffectKind::Graphics(
                    EffectPosition::At(character.pos_f32()),
                    EffectGraphics::Text(text_graphics),
                ),
            });
        } else {
            let animation = CharacterAnimation::new(
                character_id,
                start_time,
                duration,
                CharacterAnimationKind::Text(text_graphics),
            );
            self.character_animations.push(animation);
        }
    }

    fn add_effect(&mut self, data: EffectData) {
        self.effects.push(ConcreteEffect { age: 0.0, data });
    }

    pub fn cell_w(&self) -> f32 {
        self.rect_w as f32 / 3.0
    }

    fn grid_x_to_screen(&self, grid_x: i32) -> f32 {
        let x = self.position_on_screen.0 + grid_x as f32 * self.cell_w()
            - self.camera_position.0.get();

        x.round()
    }

    fn grid_x_f32_to_screen(&self, grid_x: f32) -> f32 {
        let x = self.position_on_screen.0 + grid_x * self.cell_w() - self.camera_position.0.get();

        x.round()
    }

    fn grid_y_to_screen(&self, grid_y: i32) -> f32 {
        let y = self.position_on_screen.1 + grid_y as f32 * self.cell_w()
            - self.camera_position.1.get();
        y.round()
    }

    fn grid_y_f32_to_screen(&self, grid_y: f32) -> f32 {
        let y = self.position_on_screen.1 + grid_y * self.cell_w() - self.camera_position.1.get();
        y.round()
    }

    pub fn grid_pos_to_screen(&self, pos: Position) -> (f32, f32) {
        (self.grid_x_to_screen(pos.0), self.grid_y_to_screen(pos.1))
    }

    pub fn grid_pos_f32_to_screen(&self, pos: (f32, f32)) -> (f32, f32) {
        (
            self.grid_x_f32_to_screen(pos.0),
            self.grid_y_f32_to_screen(pos.1),
        )
    }

    fn character_screen_pos(&self, character: &Character) -> (f32, f32) {
        for animation in &self.character_animations {
            if let CharacterAnimationKind::Motion { from, to, .. } = animation.kind {
                if animation.character_id == character.id() {
                    let from = self.grid_pos_to_screen(from);
                    let to = self.grid_pos_to_screen(to);
                    let remaining = animation.remaining_duration_ratio();
                    return (
                        to.0 - (to.0 - from.0) * remaining,
                        to.1 - (to.1 - from.1) * remaining,
                    );
                }
            }
        }
        self.grid_pos_to_screen(character.pos())
    }

    fn draw_cell_outline(
        &self,
        (grid_x, grid_y): Position,
        color: Color,
        margin: f32,
        thickness: f32,
    ) {
        draw_rectangle_lines2(
            self.grid_x_to_screen(grid_x) + margin,
            self.grid_y_to_screen(grid_y) + margin,
            self.cell_w().round() - margin * 2.0,
            self.cell_w().round() - margin * 2.0,
            thickness,
            color,
        )
    }

    fn fill_cell(&self, (grid_x, grid_y): Position, color: Color, margin: f32) {
        //println!("{:?} : y={}, h={}", (grid_x, grid_y),self.grid_y_to_screen(grid_y) + margin,  self.cell_w().ceil() - margin * 2.0);

        let x = self.grid_x_to_screen(grid_x) + margin;
        let y = self.grid_y_to_screen(grid_y) + margin;

        // We sadly cannot simply use cell_w, since that may result in consecutive cells that overlap or don't touch
        // due to rounding errors. Cell_w is not guaranteed to be a nice number; we've prioritized for rect_w to be
        // that, and one entity rect is made up of 3x3 cells.
        let next_x = self.grid_x_to_screen(grid_x + 1) + margin;
        let next_y = self.grid_y_to_screen(grid_y + 1) + margin;
        let w = next_x - x;
        let h = next_y - y;

        draw_rectangle(x, y, w - margin * 2.0, h - margin * 2.0, color)
    }

    fn draw_control_points(&self) {
        let cell_w = self.cell_w().round();
        for col in 0..self.grid_dimensions.0 as i32 + 1 {
            let x0 = self.grid_x_to_screen(col);

            for row in 0..self.grid_dimensions.1 as i32 + 1 {
                let y0 = self.grid_y_to_screen(row);

                if col < self.grid_dimensions.0 as i32 && row < self.grid_dimensions.1 as i32 {
                    if let Some(control_point) = self.control_points.get(&(col, row)) {
                        let color = match control_point {
                            ControlPoint::Exit => Color::new(1.0, 1.0, 1.0, 0.5),
                            ControlPoint::Spawn => Color::new(1.0, 0.5, 1.0, 0.5),
                        };
                        draw_rectangle(x0, y0, cell_w, cell_w, color);
                        //self.fill_cell((col, row), Color::new(1.0, 1.0, 1.0, 0.5)  , 1.0);
                    }
                }
            }
        }
    }

    fn foreach_cell(&self, f: impl Fn(Position, (f32, f32))) {
        let max_col = self.grid_dimensions.0 as i32;
        let max_row = self.grid_dimensions.1 as i32;
        for col in 0..max_col + 1 {
            let x0 = self.grid_x_to_screen(col);

            for row in 0..max_row + 1 {
                let y0 = self.grid_y_to_screen(row);

                if col < self.grid_dimensions.0 as i32 && row < self.grid_dimensions.1 as i32 {
                    f((col, row), (x0, y0));
                }
            }
        }
    }

    fn draw_background(&mut self) {
        self.foreach_cell(|grid_pos, screen_pos| {
            if let Some(terrain_id) = self.background.get(&grid_pos) {
                self.draw_terrain(*terrain_id, screen_pos);
            }
        });

        self.foreach_cell(|grid_pos, screen_pos| {
            let elevation_border = self.pathfind_grid.elevation_border(grid_pos);
            if let Some((elevation, orientation)) = elevation_border {
                let terrain_id = match elevation {
                    Elevation::High => TerrainId::HighgroundBorder(orientation),
                    Elevation::Wall => TerrainId::StoneWall(orientation),
                };
                self.draw_terrain(terrain_id, screen_pos);
            }
        });

        self.foreach_cell(|grid_pos, screen_pos| {
            if let Some(terrain_id) = self.terrain_objects.get(&grid_pos) {
                self.draw_terrain(*terrain_id, screen_pos);
            }
        });

        self.foreach_cell(|grid_pos, screen_pos| {
            if let Some(terrain_id) = self.decorations.get(&grid_pos) {
                self.draw_terrain(*terrain_id, screen_pos);
            }
            if let Some(terrain_id) = self.surfaces.get(&grid_pos) {
                self.draw_terrain(*terrain_id, screen_pos);
            }
        });

        for pos in self.pathfind_grid.occupied_positions().iter() {
            // TODO
            if false {
                self.draw_cell_outline(*pos, MAGENTA, 0.0, 5.0);
            }
        }
    }

    pub fn draw_terrain(&self, terrain_id: TerrainId, screen_pos: (f32, f32)) {
        draw_terrain(&self.terrain_atlas, terrain_id, self.rect_w, screen_pos);
    }

    pub fn draw_debug_cells(&self) {
        let weak_color = Color::new(0.5, 1.0, 0.5, 0.2);
        let mut strong_color = weak_color;
        strong_color.3 = 0.7;
        for col in 0..self.grid_dimensions.0 as i32 + 1 {
            let x = self.grid_x_to_screen(col);
            let y1 = self.grid_y_to_screen(0);
            let y2 = self.grid_y_to_screen(self.grid_dimensions.1 as i32);
            let color = if col % 3 == 0 {
                strong_color
            } else {
                weak_color
            };
            draw_line(x, y1, x, y2, 1.0, color);
        }
        for row in 0..self.grid_dimensions.1 as i32 + 1 {
            let y = self.grid_y_to_screen(row);
            let x1 = self.grid_x_to_screen(0);
            let x2 = self.grid_x_to_screen(self.grid_dimensions.0 as i32);
            let color = if row % 3 == 0 {
                strong_color
            } else {
                weak_color
            };
            draw_line(x1, y, x2, y, 1.0, color);
        }
    }

    pub fn default_entity_draw_size(&self) -> (f32, f32) {
        (self.rect_w as f32, self.rect_w as f32)
    }

    fn character_sprite_offset(&self) -> (f32, f32) {
        let cell_w = self.cell_w();
        (-cell_w, -cell_w * 2.2)
    }

    fn draw_character(
        &self,
        character: &Character,
        mut anticipation: Option<CharacterActionAnticipation>,
    ) {
        let size = self.default_entity_draw_size();
        let mut params = DrawTextureParams {
            dest_size: Some(size.into()),
            flip_x: character.is_facing_east(),
            ..Default::default()
        };

        let (mut x, mut y) = self.character_screen_pos(character);
        let sprite_offset = self.character_sprite_offset();
        x += sprite_offset.0;
        y += sprite_offset.1;

        let cell_w = self.cell_w();
        let (mut shadow_x, mut shadow_y) = (x, y);

        let mut held_object = None;
        let mut sprite_variant = SpriteVariant::Idle;
        let mut show_regular_hand_held = true;

        let mut weapon_rotation_modifier = 0.0;
        let mut weapon_highlight = SpriteHighlight::Regular;
        let mut shield_offset = (0.0, 0.0);
        let mut shield_highlight = SpriteHighlight::Regular;
        let mut weapon_offset = (0.0, 0.0);
        let mut character_offset = (0.0, 0.0);
        let mut stretch_w = None;
        let mut stretch_h = None;

        let mut character_crop_factor = (1.0, 1.0);

        let mut show_sprite = true;
        let mut show_shadow = true;
        let mut is_in_motion = false;

        let mut is_transforming_sprite = false;

        for animation in self
            .character_animations
            .iter()
            .filter(|a| a.character_id == character.id() && a.has_started())
        {
            //println!("{}: {:?}", character.name, animation.kind);

            let remaining = animation.remaining_duration;
            match &animation.kind {
                CharacterAnimationKind::OverrideAnticipation(a) => {
                    anticipation = Some(*a);
                }
                CharacterAnimationKind::Text(_text_graphics) => {}
                CharacterAnimationKind::MotionPreview { positions } => {
                    let dst = positions.last().unwrap();
                    let color = Color::new(1.0, 1.0, 1.0, 0.5);
                    self.draw_cornered_outline(
                        self.grid_pos_to_screen(*dst),
                        color,
                        1.0,
                        0.1,
                        false,
                    );
                    let path: Vec<MovementPathNode> = positions
                        .iter()
                        .map(|pos| MovementPathNode::new(*pos))
                        .collect();
                    self.draw_movement_path_with_arrow(path.into_iter(), color);
                }

                CharacterAnimationKind::MagicSparks { .. } => {
                    // This is drawn separately
                }
                CharacterAnimationKind::AttackCrosshairPreview { .. } => {
                    // This is drawn separately, after all the characters
                }
                CharacterAnimationKind::GatheringMagicFromAir { .. } => {
                    // This is drawn separately, after all the characters
                }
                CharacterAnimationKind::Motion { .. } => {
                    is_in_motion = true;
                }
                CharacterAnimationKind::HideLabel => {}

                CharacterAnimationKind::TransformSprite {
                    timelines: interpolations,
                } => {
                    is_transforming_sprite = true;
                    //let elapsed = animation.elapsed();
                    let elapsed_ratio = animation.elapsed_ratio();
                    for (property, timeline) in interpolations {
                        let value = timeline.get_value(elapsed_ratio);
                        match property {
                            SpriteProperty::Hide => {
                                if value == 1.0 {
                                    show_sprite = false;
                                    show_shadow = false;
                                }
                            }
                            SpriteProperty::SinkIntoGroundRatio => {
                                character_crop_factor = (1.0, 1.0 - value);
                                character_offset = (0.0, value * self.rect_w as f32);
                            }
                            SpriteProperty::SpriteVariant(variant) => {
                                if value > 0.0 {
                                    sprite_variant = *variant;
                                }
                            }
                            SpriteProperty::ReplaceHandHeldWith(spec) => {
                                if value > 0.0 {
                                    let mut obj = HeldObject::new(*spec, (0.0, 0.0), cell_w);
                                    obj.color = obj.color.with_alpha(value);
                                    held_object = Some(obj);
                                }
                            }
                            SpriteProperty::HideHandHeld => {
                                show_regular_hand_held = false;
                            }
                            SpriteProperty::CharacterRotateForward => {
                                params.rotation = if character.is_facing_east() {
                                    value
                                } else {
                                    -value
                                };
                            }
                            SpriteProperty::WeaponRotation => {
                                weapon_rotation_modifier = value;
                            }
                            SpriteProperty::WeaponXOffsetCellW => {
                                weapon_offset.0 += cell_w * value;
                            }
                            SpriteProperty::CharacterXOffsetCellW => {
                                x += cell_w * value;
                                shadow_x += cell_w * value;
                            }
                            SpriteProperty::CharacterYOffsetCellW { jump } => {
                                y += cell_w * value;
                                if !jump {
                                    shadow_y += cell_w * value;
                                }
                            }
                            SpriteProperty::ShieldXOffsetCellW => {
                                shield_offset.0 += cell_w * value;
                            }
                            SpriteProperty::ShieldYOffsetCellW => {
                                shield_offset.1 += cell_w * value;
                            }
                            SpriteProperty::FlipX => {
                                stretch_w = Some((value - 0.5).abs() / 0.5);
                                if value > 0.5 {
                                    params.flip_x = !params.flip_x;
                                }
                            }
                        }
                    }
                }

                CharacterAnimationKind::HealthLost { .. } => {
                    // Blink in and out of existence as a damage effect
                    show_sprite = (remaining / 0.08).floor() as i32 % 4 != 0;
                }
                CharacterAnimationKind::SpeechBubble { .. } => {
                    // This is drawn separately, after all the characters
                }
                CharacterAnimationKind::ApLost { .. } => {}
            }
        }

        if !is_transforming_sprite {
            // Don't let anticipation override an ongoing sprite transformation.
            // For example, a player-controlled character can end up with an anticipation
            // even before their melee attack animation has finished, which might then
            // override the character sprite rotation controlled by the attack animation,
            // which looks janky.

            if let Some(anticipation) = anticipation {
                let dx;

                let mut facing_rotation = None;

                if let Some((from, to)) = anticipation.facing {
                    params.flip_x = CharacterFacing::of(from, to).is_east();
                    facing_rotation =
                        Some(((to.1 - from.1) as f32).atan2((to.0 - from.0).abs() as f32));
                }
                match anticipation.kind {
                    AnticipationKind::RangedAttack { aiming } => {
                        if oscillate(1.4, 0.0, 1.0) > 0.4 {
                            weapon_highlight = SpriteHighlight::Bright;
                        }
                        weapon_rotation_modifier = -PI * 0.15;
                        if aiming {
                            if let Some(rot) = facing_rotation {
                                //dbg!(rot);
                                // First callibrate so that the bow aims straight horizontally
                                weapon_rotation_modifier -= PI * 0.1;
                                // Limit rotation of ranged weapon to keep it from looking too silly
                                weapon_rotation_modifier += rot.max(-0.3).min(0.7);
                            }
                        }
                        let rotation = PI * 0.01;
                        params.rotation = oscillate(2.5, -rotation, rotation);
                        stretch_w = Some(oscillate(0.8, 0.95, 1.0));
                        dx = 0.0;
                    }
                    AnticipationKind::MeleeWeaponAttack => {
                        if oscillate(1.4, 0.0, 1.0) > 0.4 {
                            weapon_highlight = SpriteHighlight::Bright;
                        }
                        let rotation = PI * 0.02;
                        weapon_rotation_modifier = oscillate(0.4, -rotation, rotation);

                        y -= oscillate(0.3, 0.0, 1.0);
                        dx = oscillate(0.6, -1.0, 1.0);
                    }
                    AnticipationKind::ShieldAttack => {
                        if oscillate(1.4, 0.0, 1.0) > 0.4 {
                            shield_highlight = SpriteHighlight::Bright;
                        }

                        shield_offset = (0.0, oscillate(0.4, -1.0, 1.0));
                        y -= oscillate(0.3, 0.0, 1.0);
                        dx = oscillate(0.6, -1.0, 1.0);
                    }
                    AnticipationKind::ConsumePotion { color } => {
                        let rotation = PI * 0.01;
                        params.rotation = oscillate(2.5, -rotation, rotation);
                        stretch_h = Some(oscillate(0.5, 0.97, 1.0));
                        dx = oscillate(0.5, -1.0, 1.0);

                        sprite_variant = SpriteVariant::PreparingSpell;

                        // Don't override if already controlleed from elsewhere
                        if held_object.is_none() && show_regular_hand_held {
                            let potion_y_offset = -0.3 * cell_w + oscillate(0.5, 0.0, -2.0);
                            let spec = self.potion_object(color);
                            held_object =
                                Some(HeldObject::new(spec, (0.0, potion_y_offset), cell_w));
                        }
                    }
                    AnticipationKind::CastSpell { color } => {
                        let rotation = PI * 0.01;
                        params.rotation = oscillate(2.5, -rotation, rotation);
                        stretch_h = Some(oscillate(0.5, 0.97, 1.0));
                        dx = oscillate(0.5, -1.0, 1.0);

                        sprite_variant = SpriteVariant::PreparingSpell;

                        // Don't override if already controlleed from elsewhere
                        if held_object.is_none() && show_regular_hand_held {
                            let angle = oscillate_loop(0.7, 0.0, PI * 2.0);
                            let (sin, cos) = angle.sin_cos();
                            let dist = cell_w * 0.3;
                            let mut sphere = self.spell_sphere(color);
                            sphere.offset = (cos * dist, sin * dist * 0.5);
                            held_object = Some(sphere);
                        }
                    }
                    AnticipationKind::Throw { color } => {
                        let rotation = PI * 0.01;
                        params.rotation = oscillate(2.5, -rotation, rotation);
                        stretch_w = Some(oscillate(0.8, 0.95, 1.0));
                        dx = 0.0;
                        let spec = self.throwable_object(color);
                        held_object = Some(HeldObject::new(spec, (0.0, 0.0), cell_w));
                    }
                    AnticipationKind::Other => {
                        let rotation = PI * 0.005;
                        params.rotation = oscillate(2.5, -rotation, rotation);
                        //stretch_w = Some(oscillate(0.8, 0.95, 1.0));
                        stretch_h = Some(oscillate(0.9, 0.97, 1.0));

                        dx = 0.0;
                    }
                    AnticipationKind::Move => {
                        y -= oscillate(0.25, 0.0, 2.0);
                        dx = oscillate(0.5, -1.0, 1.0);
                    }
                    AnticipationKind::Dash => {
                        y -= oscillate(0.25, 0.0, 2.0);
                        dx = oscillate(0.5, -1.0, 1.0);

                        let rotation = PI * 0.03;
                        params.rotation = if params.flip_x { rotation } else { -rotation };
                    }
                }

                x += dx;
                shadow_x += dx;
            }
        }

        let standing_on_surface = self.pathfind_grid.surface(character.pos());

        let standing_in_liquid = standing_on_surface.map(|s| s.is_liquid()).unwrap_or(false);

        params.pivot = Some((x + cell_w * 1.5, y + cell_w * 2.0).into());

        if standing_in_liquid {
            let water_depth_factor = 0.125;

            /*
            if dying {
                // corpse is rotated 90 degrees clockwise
                x += cell_w * 0.5;
            } else {
              */
            character_crop_factor = (1.0, 1.0 - water_depth_factor);
            //}
            y += water_depth_factor * self.rect_w as f32;
            shadow_y += water_depth_factor * cell_w * 1.0;
        }

        if standing_on_surface == Some(Surface::Fire) {
            // Hide feet in the fire
            //if !dying {
            character_crop_factor = (1.0, 0.8);
            //}
        }

        x = x.floor();
        y = y.floor();
        shadow_x = shadow_x.floor();
        shadow_y = shadow_y.floor();

        if show_shadow {
            draw_texture_ex(
                &self.equipment_sprites[&EquipmentSpriteId::CharacterShadow].regular,
                shadow_x,
                shadow_y,
                WHITE,
                DrawTextureParams {
                    dest_size: Some((self.rect_w as f32, self.rect_w as f32).into()),
                    flip_x: character.is_facing_east(),
                    ..Default::default()
                },
            );
        }

        if is_in_motion {
            // Even if character is losing health, we skip blinking sprite effect if they're in motion as
            // it looks too unclear / messy
            show_sprite = true;
        }

        if show_sprite {
            let highlight = if self.target_effect_previews.contains_key(&character.id()) {
                if character.player_controlled() {
                    SpriteHighlight::WhiteOutline
                } else {
                    SpriteHighlight::WhiteOutline
                }
            } else if self.hovered_character.or(self.hovered_character_portrait)
                == Some(character.id())
            {
                // TODO: Use the bright version for something significant - like when hovering a valid target
                // for a currently configured ability
                //&sprite.white_highlight
                SpriteHighlight::Bright
            } else {
                SpriteHighlight::Regular
            };

            if let Some(stretch_w) = stretch_w {
                params.dest_size.as_mut().unwrap().x *= stretch_w;
                x += self.rect_w as f32 * 0.5 * (1.0 - stretch_w);
                weapon_offset.0 *= stretch_w;
            }

            let mut character_params = params.clone();

            if let Some(stretch_h) = stretch_h {
                // Note: Only character params: equipment should never be stretched vertically
                // Vertical stretch represents character bending their knees, whereas horizontal
                // stretch represents rotation in the z axis (which affects equipment)
                character_params.dest_size.as_mut().unwrap().y *= stretch_h;
                character_offset.1 += self.rect_w as f32 * (1.0 - stretch_h);
                weapon_offset.1 += 0.5 * self.rect_w as f32 * (1.0 - stretch_h);
                shield_offset.1 += 0.5 * self.rect_w as f32 * (1.0 - stretch_h);
            }

            character_params.source = Some(Rect::new(
                0.0,
                0.0,
                32.0 * character_crop_factor.0,
                32.0 * character_crop_factor.1,
            ));
            character_params.dest_size.as_mut().unwrap().x *= character_crop_factor.0;
            character_params.dest_size.as_mut().unwrap().y *= character_crop_factor.1;

            draw_character_sprite(
                (x + character_offset.0, y + character_offset.1),
                character.sprite,
                sprite_variant,
                highlight,
                character_params,
                WHITE,
            );

            if let Some(sphere) = held_object {
                self.draw_held_object((x, y), sphere);
            } else if show_regular_hand_held {
                if !params.flip_x {
                    weapon_rotation_modifier *= -1.0;
                    weapon_offset.0 *= -1.0;
                }

                if let Some(weapon) = character.weapon(HandType::MainHand) {
                    if let Some(sprite_id) = weapon.sprite {
                        let rotation = params.rotation + weapon_rotation_modifier;
                        let sprite = &self.equipment_sprites[&sprite_id];
                        draw_texture_ex(
                            &sprite.texture(weapon_highlight),
                            x + weapon_offset.0,
                            y + weapon_offset.1 + 0.0,
                            WHITE,
                            DrawTextureParams { rotation, ..params },
                        );
                    }
                }

                if let Some(shield) = character.shield() {
                    if let Some(sprite_id) = shield.sprite {
                        let sprite = &self.equipment_sprites[&sprite_id];
                        draw_texture_ex(
                            sprite.texture(shield_highlight),
                            x + shield_offset.0,
                            y + shield_offset.1,
                            WHITE,
                            params,
                        );
                    }
                }
            }
        }
    }

    fn spell_sphere(&self, spell_animation_color: Color) -> HeldObject {
        let cell_w = self.cell_w();
        HeldObject {
            color: spell_animation_color.with_alpha(0.7),
            outline: Some((BLACK.with_alpha(0.3), 2.0)),
            offset: (0.0, 0.0),
            kind: HeldObjectKind::Circle {
                radius: cell_w / 3.0,
            },
        }
    }

    fn throwable_object(&self, color: Color) -> HeldObjectSpec {
        HeldObjectSpec {
            color,
            outline: Some((BLACK, 3.0)),
            kind: HeldObjectKind::Circle { radius: 0.25 },
        }
    }

    fn potion_object(&self, color: Color) -> HeldObjectSpec {
        HeldObjectSpec {
            color,
            outline: Some((BLACK.with_alpha(0.7), 2.0)),
            kind: HeldObjectKind::Rectangle { size: (0.25, 0.5) },
        }
    }

    fn draw_held_object(&self, pos: (f32, f32), obj: HeldObject) {
        let cell_w = self.cell_w();
        let (x, y) = pos;
        let x0 = x + cell_w * 1.5 + obj.offset.0;
        let y0 = y + 2.0 * cell_w + obj.offset.1;
        match obj.kind {
            HeldObjectKind::Circle { radius } => {
                draw_circle(x0, y0, radius, obj.color);
                if let Some((color, thickness)) = obj.outline {
                    draw_circle_lines(x0, y0, radius, thickness, color);
                }
            }
            HeldObjectKind::Rectangle { size: (w, h) } => {
                let rect = Rect::new(x0 - w / 2.0, y0 - h / 2.0, w, h);
                draw_rectangle(rect.x, rect.y, rect.w, rect.h, obj.color);
                if let Some((color, thickness)) = obj.outline {
                    draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, thickness, color);
                }
            }
        }
    }

    pub fn mouse_grid_pos(&self) -> (i32, i32) {
        let (x, y) = self.position_on_screen;
        let cell_w = self.cell_w();
        let mouse_relative_to_grid = |(x, y): (f32, f32)| {
            (
                ((self.camera_position.0.get() + x) / cell_w).floor() as i32,
                ((self.camera_position.1.get() + y) / cell_w).floor() as i32,
            )
        };
        let (mouse_x, mouse_y) = mouse_position();
        let mouse_relative = (mouse_x - x, mouse_y - y);
        mouse_relative_to_grid(mouse_relative)
    }

    pub fn draw(
        &mut self,
        receptive_to_dragging: bool,
        ui_state: &mut UiState,
        receptive_to_input: bool,
        mut hovered_action: Option<(CharacterId, BaseAction)>,
        player_selected_char_reserved_and_hovered_ap: (i32, i32),
        draw_control_points: bool,
    ) -> GridOutcome {
        let mut outcome = GridOutcome::default();

        let mut action_target_crosshairs: HashMap<CharacterId, ActionTargetCrosshair> =
            Default::default();
        let mut player_action_area_previews: HashMap<CharacterId, ActionAreaPreview> =
            Default::default();

        let had_non_empty_movement_path = has_non_empty_movement_path(ui_state);

        let (x, y) = self.position_on_screen;

        let (mouse_x, mouse_y) = mouse_position();
        let mouse_relative = (mouse_x - x, mouse_y - y);
        let mouse_grid_pos = self.mouse_grid_pos();

        let cell_w = self.cell_w();

        let is_mouse_within_grid = self.is_within_grid(mouse_grid_pos);
        let mut reactor_id = None;

        if let UiState::ConfiguringAction(action) = ui_state {
            if
            //is_mouse_within_grid
            receptive_to_input && is_mouse_button_pressed(MouseButton::Right) {
                match action {
                    ConfiguredAction::Attack {
                        target: t @ Some(..),
                        ..
                    } => {
                        outcome.switched_players_action_target = true;
                        *t = None
                    }

                    ConfiguredAction::UseAbility {
                        target:
                            t @ (ActionTarget::Character(..)
                            | ActionTarget::Position(..)
                            | ActionTarget::Projectile { .. }
                            | ActionTarget::Line(..)),
                        ..
                    } => {
                        outcome.switched_players_action_target = true;
                        *t = ActionTarget::None
                    }

                    ConfiguredAction::Move {
                        selected_movement_path: p,
                        ..
                    } if !p.is_empty() => p.clear(),

                    _ => {
                        *ui_state = UiState::ChoosingAction;
                        outcome.switched_state = Some(NewState::ChoosingAction);
                    }
                }
            }
        }

        if receptive_to_dragging {
            if let Some(dragging_from) = self.dragging_camera_from {
                if is_mouse_button_down(MouseButton::Middle) {
                    let (dx, dy) = (
                        mouse_relative.0 - dragging_from.0,
                        mouse_relative.1 - dragging_from.1,
                    );
                    self.pan_camera(-dx, -dy);
                    self.dragging_camera_from = Some(mouse_relative);
                } else {
                    self.dragging_camera_from = None;
                }
            }

            if is_mouse_button_pressed(MouseButton::Middle) {
                self.dragging_camera_from = Some(mouse_relative);
            }

            let (_dx, dy) = mouse_wheel();
            if dy < 0.0 {
                self.zoom(-1);
            } else if dy > 0.0 {
                self.zoom(1);
            }
        }

        draw_rectangle(x, y, screen_width(), screen_height(), BACKGROUND_COLOR);

        self.draw_background();

        if draw_control_points {
            self.draw_control_points();
        }

        let active_char_pos = self.characters[&self.active_character_id].pos();

        if is_mouse_within_grid && receptive_to_input {
            // Only clear hovered_character if mouse is over grid; This is to avoid a flickering that could occur if you hover
            // a character which then brings up a target UI on top of the mouse which causes the character to no longer be hovered, thereby
            // removing the target UI, etc.
            self.hovered_character = None;
            for character in self.characters.values() {
                if character.occupies_cell(mouse_grid_pos) {
                    let id = character.id();
                    outcome.hovered_character_id = Some(id);
                    self.hovered_character = Some(id);

                    // This lets you quickly hover enemies and see their movement range
                    if is_mouse_button_down(MouseButton::Right)
                        && hovered_action.is_none()
                        && matches!(ui_state, UiState::ChoosingAction)
                    {
                        hovered_action = Some((id, BaseAction::Move));
                    }
                    break;
                }
            }
        }

        let range_indicator =
            self.determine_range_indicator(ui_state, hovered_action, mouse_grid_pos);

        let mut should_highlight_character_occupations = false;
        if let Some((char_id, BaseAction::Move)) = hovered_action {
            self.draw_movement_path_background(char_id);
        } else if let UiState::ConfiguringAction(ConfiguredAction::Move { .. }) = ui_state {
            self.draw_movement_path_background(self.active_character_id);
            should_highlight_character_occupations = true;
        } else {
            self.movement_path_time_before_draw = get_time();
        }

        let mut pushed_targets = vec![];
        let mut opportunity_attackers = vec![];

        if let UiState::ConfiguringAction(ConfiguredAction::Attack {
            selected_enhancements,
            target,
            ..
        }) = ui_state
        {
            if let Some(target_id) = target {
                self.acquire_pushed_targets_from_attack(
                    *target_id,
                    selected_enhancements,
                    &mut pushed_targets,
                );

                let attacker = &self.characters[&self.active_character_id];
                if !attacker.weapon(HandType::MainHand).unwrap().is_melee() {
                    self.acquire_opportunity_attackers_against_ranged_attack(
                        attacker,
                        *target_id,
                        &mut opportunity_attackers,
                    );
                }
            }
        }

        let mut casting_ability_fx: Option<&mut &'static Ability> = None;
        if let UiState::ConfiguringAction(ConfiguredAction::UseAbility {
            ability,
            selected_enhancements,
            target,
            ..
        }) = ui_state
        {
            self.acquire_pushed_targets_from_ability(
                ability,
                target,
                selected_enhancements,
                &mut pushed_targets,
            );

            if ability.audio_visuals.charge_fx.is_some() {
                casting_ability_fx = Some(ability);
            }
        }

        if let Some(ability) = casting_ability_fx {
            if self
                .ability_cast_particle_emitter
                .as_ref()
                .map(|(ability_id, _emitter)| *ability_id != ability.id)
                .unwrap_or(true)
            {
                self.ability_cast_particle_emitter = Some((
                    ability.id,
                    ParticleEmitter::new(
                        0.5..=1.0,
                        ParticleEmitterKind::CastingAbility {
                            color: ability.audio_visuals.animation_color,
                            shape: ability.audio_visuals.charge_fx.unwrap().particle_shape,
                        },
                    ),
                ));
            }
        } else {
            self.ability_cast_particle_emitter = None;
        }

        let mouse_state = match ui_state {
            UiState::ChoosingAction => MouseState::None,

            UiState::ConfiguringAction(base_action) => match base_action {
                ConfiguredAction::Attack {
                    selected_enhancements,
                    target,
                    ..
                } => {
                    // ARROW AOE
                    for e in selected_enhancements {
                        if e.effect.consume_equipped_arrow {
                            let arrow = self.characters[&self.active_character_id].unwrap_arrow();
                            if let Some(CircleEffect { radius, .. }) = arrow.circle_effect {
                                player_action_area_previews.insert(
                                    self.active_character_id,
                                    ActionAreaPreview {
                                        radius,
                                        projectile_range: None,
                                        snap_to_character: true,
                                    },
                                );
                            }
                        }
                    }

                    if target.is_none() {
                        should_highlight_character_occupations = true;
                    }

                    MouseState::RequiresEnemyTarget {
                        move_into_melee: None,
                    }
                }

                ConfiguredAction::UseAbility {
                    ability,
                    selected_enhancements,
                    target,
                    ..
                } => {
                    let mut increased_radius_tenths = 0;
                    let mut increased_range_tenths = 0;

                    for effect in selected_enhancements.iter().filter_map(|e| e.spell_effect) {
                        if effect.increased_radius_tenths > 0 {
                            increased_radius_tenths =
                                increased_radius_tenths + effect.increased_radius_tenths;
                        }

                        if effect.increased_range_tenths > 0 {
                            increased_range_tenths =
                                increased_range_tenths + effect.increased_range_tenths;
                        }
                    }

                    match &ability.target {
                        AbilityTarget::Character {
                            acquisition,
                            circle_effect: impact_circle,
                            reach,
                            ..
                        } => {
                            if let Some(c) = impact_circle {
                                let radius = c.radius.plus_tenths(increased_radius_tenths);
                                player_action_area_previews.insert(
                                    self.active_character_id,
                                    ActionAreaPreview {
                                        radius,
                                        projectile_range: None,
                                        snap_to_character: true,
                                    },
                                );
                            }
                            if *target == ActionTarget::None {
                                should_highlight_character_occupations = true;
                            }
                            let mut move_into_melee = None;
                            if let AbilityReach::MoveIntoMelee(range) = reach {
                                move_into_melee = Some(range.plus_tenths(increased_range_tenths));
                            }

                            match acquisition {
                                TargetAcquisition::Enemies => {
                                    MouseState::RequiresEnemyTarget { move_into_melee }
                                }
                                TargetAcquisition::Allies => {
                                    assert_eq!(
                                        move_into_melee, None,
                                        "single ally target with movement"
                                    );
                                    MouseState::RequiresAllyTarget
                                }
                                TargetAcquisition::Any => {
                                    todo!("single target that can hit both ally and enemy")
                                }
                            }
                        }
                        AbilityTarget::PositionCircle {
                            circle_effect,
                            range,
                        } => {
                            if *target == ActionTarget::None {
                                should_highlight_character_occupations = true;
                            }

                            player_action_area_previews.insert(
                                self.active_character_id,
                                ActionAreaPreview {
                                    radius: circle_effect.radius,
                                    projectile_range: None,
                                    snap_to_character: false,
                                },
                            );

                            MouseState::RequiresPointTarget {
                                //kind: PointTargetKind::PositionCircle(circle_effect.radius),
                                kind: PointTargetKind::PositionCircle,
                                range: range.plus_tenths(increased_range_tenths),
                            }
                        }
                        AbilityTarget::Line { range, .. } => {
                            if *target == ActionTarget::None {
                                should_highlight_character_occupations = true;
                            }
                            MouseState::RequiresPointTarget {
                                kind: PointTargetKind::Line,
                                range: range.plus_tenths(increased_range_tenths),
                            }
                        }
                        AbilityTarget::Projectile {
                            range,
                            impact_circle,
                            ..
                        } => {
                            if *target == ActionTarget::None {
                                should_highlight_character_occupations = true;
                            }
                            let circle_radius = impact_circle
                                .as_ref()
                                .map(|c| c.radius.plus_tenths(increased_radius_tenths));

                            if let Some(radius) = circle_radius {
                                player_action_area_previews.insert(
                                    self.active_character_id,
                                    ActionAreaPreview {
                                        radius,
                                        projectile_range: Some(
                                            range.plus_tenths(increased_range_tenths),
                                        ),
                                        snap_to_character: false,
                                    },
                                );
                            }

                            MouseState::RequiresPointTarget {
                                kind: PointTargetKind::Projectile,
                                range: range.plus_tenths(increased_range_tenths),
                            }
                        }
                        AbilityTarget::Movement { range } => {
                            if *target == ActionTarget::None {
                                should_highlight_character_occupations = true;
                            }
                            MouseState::RequiresPointTarget {
                                kind: PointTargetKind::Movement,
                                range: *range,
                            }
                        }
                        AbilityTarget::None {
                            self_circle: self_area,
                            ..
                        } => MouseState::ImplicitTarget,
                    }
                }

                ConfiguredAction::Move { .. } => MouseState::Movement,

                ConfiguredAction::ChangeEquipment { .. } => MouseState::ImplicitTarget,
                ConfiguredAction::SelectConsumableFromInventory { .. } => {
                    MouseState::ImplicitTarget
                }
            },
            _ => MouseState::None,
        };

        for character in self.characters.values() {
            for engager in character.is_engaged_by.borrow().values() {
                let mut engager_pos = self.character_screen_pos(engager);
                let mut target_pos = self.character_screen_pos(character);

                let offset_dir =
                    match (
                        target_pos.0.total_cmp(&engager_pos.0),
                        target_pos.1.total_cmp(&engager_pos.1),
                    ) {
                        (Ordering::Less, Ordering::Less)
                        | (Ordering::Greater, Ordering::Greater) => (1, -1),
                        (Ordering::Less, Ordering::Equal)
                        | (Ordering::Greater, Ordering::Equal) => (0, 1),
                        (Ordering::Less, Ordering::Greater)
                        | (Ordering::Greater, Ordering::Less) => (1, 1),
                        (Ordering::Equal, Ordering::Less)
                        | (Ordering::Equal, Ordering::Greater) => (1, 0),
                        (Ordering::Equal, Ordering::Equal) => unreachable!(),
                    };
                // Offset the engagement lines by a deterministic amount. This reduces visual clutter
                // by avoiding overlapping lines
                let factor = if engager.id() < character.id() {
                    7.0
                } else {
                    -7.0
                };
                let offset = (offset_dir.0 as f32 * factor, offset_dir.1 as f32 * factor);
                engager_pos = (engager_pos.0 + offset.0, engager_pos.1 + offset.1);
                target_pos = (target_pos.0 + offset.0, target_pos.1 + offset.1);

                let is_player_engaging = engager.player_controlled();

                self.draw_engagement_line(engager_pos, target_pos, is_player_engaging);
            }
        }

        let mut detail_labelled_char_ids: HashSet<CharacterId> = Default::default();

        if !pushed_targets.is_empty() {
            self.draw_occupation(OccupationFilter::Terrain);
            should_highlight_character_occupations = true;
        }

        // First draw character background layer
        for character in self.characters.values() {
            if character.id() == self.active_character_id {
                self.draw_active_character_highlight(character);
            } else if should_highlight_character_occupations {
                self.draw_character_occupation_highlight(character);
            }
            if let Some(preview) = self.target_effect_previews.get(&character.id()) {
                self.draw_circular_character_highlight(
                    character.id(),
                    CHARACTER_DAMAGE_PREVIEW_COLOR,
                    preview.initial_animation_t(),
                );
            }
        }

        if let Some((char_id, range, indicator, acquisition)) = range_indicator {
            let char_pos = self.characters[&char_id].pos();
            self.draw_range_indicator(char_pos, range, indicator);

            for character in self.characters.values() {
                if target_char_within_range_squared(range.squared(), char_pos, character.pos()) {
                    // If the range indicator belongs to an ability with target acquisition, exclude invalid targets
                    if let Some(a) = acquisition {
                        if !is_valid_area_target(&self.characters[&char_id], character, a) {
                            continue;
                        }
                    }
                    detail_labelled_char_ids.insert(character.id());
                }
            }
        }

        if let UiState::ConfiguringAction(ConfiguredAction::Move { .. }) = ui_state {
            // If we're hovering an actual movement path, this cost will be updated further down in the code
            outcome.hovered_move_path_cost = Some(0);
        }

        /*
        if !(matches!(ui_state, UiState::ReactingToOngoingAttack { .. })) {
            self.enemys_target = None;
        }
         */

        let pressed_left_mouse = is_mouse_button_pressed(MouseButton::Left);

        let mut shown_target_line: Option<TargetLine> = None;
        let mut mouse_pos_target_problem = None;

        match mouse_state {
            MouseState::RequiresPointTarget { kind, range } => {
                let can_use_mouse_pos = receptive_to_input;

                let actor = &self.characters[&self.active_character_id];

                match kind {
                    PointTargetKind::PositionCircle => {}
                    PointTargetKind::Line => {
                        if let ActionTarget::Line(mut tl) = ui_state.players_action_target() {
                            if tl.based_on_range != range {
                                println!(
                                    "Recalculating target line; range changed from {:?} to {:?}",
                                    tl.based_on_range, range
                                );

                                tl = self.pathfind_grid.calculate_target_line(
                                    range,
                                    actor,
                                    pos_add(actor.pos(), tl.based_on_relative_target_pos),
                                    kind,
                                );
                                ui_state.set_target(ActionTarget::Line(tl.clone()));
                                outcome.switched_players_action_target = true;
                            }

                            self.draw_target_line(&tl, true);
                            shown_target_line = Some(tl);
                        } else if can_use_mouse_pos {
                            let tl = self.pathfind_grid.calculate_target_line(
                                range,
                                actor,
                                mouse_grid_pos,
                                kind,
                            );

                            self.draw_target_line(&tl, false);
                            shown_target_line = Some(tl);
                        }
                    }
                    PointTargetKind::Projectile => {
                        if let ActionTarget::Projectile(mut tl) = ui_state.players_action_target() {
                            if tl.based_on_range != range {
                                println!(
                                    "Recalculating target line; range changed from {:?} to {:?}",
                                    tl.based_on_range, range
                                );
                                tl = self.pathfind_grid.calculate_target_line(
                                    range,
                                    actor,
                                    pos_add(actor.pos(), tl.based_on_relative_target_pos),
                                    PointTargetKind::Projectile,
                                );
                                ui_state.set_target(ActionTarget::Projectile(tl.clone()));
                                outcome.switched_players_action_target = true;
                            }

                            self.draw_target_line(&tl, true);
                            shown_target_line = Some(tl);
                        } else if can_use_mouse_pos {
                            let tl = self.pathfind_grid.calculate_target_line(
                                range,
                                actor,
                                mouse_grid_pos,
                                PointTargetKind::Projectile,
                            );
                            self.draw_target_line(&tl, false);
                            shown_target_line = Some(tl);
                        }
                    }
                    PointTargetKind::Movement => {
                        // Show clearly the terrain boundaries, when using Dash
                        self.draw_occupation(OccupationFilter::Terrain);
                        let mut has_locked_target = false;
                        let mut target_pos = if can_use_mouse_pos {
                            Some(mouse_grid_pos)
                        } else {
                            None
                        };
                        if let ActionTarget::Position(to) = ui_state.players_action_target() {
                            target_pos = Some(to);
                            has_locked_target = true;
                        }
                        if let Some(to) = target_pos {
                            let tl = self.pathfind_grid.calculate_target_line(
                                range,
                                &self.characters[&self.active_character_id],
                                to,
                                PointTargetKind::Movement,
                            );
                            self.draw_target_line(&tl, has_locked_target);
                            let destination = tl.destination;
                            shown_target_line = Some(tl);
                            if self.pathfind_grid.is_free(
                                Occupation::Character(self.active_character_id),
                                destination,
                            ) {
                                // Highlight the position where you'll end up after the movement
                                self.draw_cornered_outline(
                                    self.grid_pos_to_screen(destination),
                                    ABILITY_MOVEMENT_DST_COLOR,
                                    5.0,
                                    0.1,
                                    false,
                                );
                            } else {
                                mouse_pos_target_problem = Some("Blocked");
                                //println!("blocked!");
                            }
                        }
                    }
                };
            }

            _ => {}
        }

        let mut reaction_choice = None;
        let mut character_with_overhead_question_mark = None;

        match ui_state {
            UiState::ReactingToMovementAttackOpportunity {
                reactor,
                target,
                movement,
                selected,
            } => {
                reactor_id = Some(*reactor);
                let target = &self.characters[target];
                let reactor = &self.characters[reactor];

                let path = movement.into_iter().map(|pos| MovementPathNode::new(*pos));

                self.draw_movement_path_with_arrow(path, RED);
                self.draw_reactor_cornered_outline(reactor);

                if *selected {
                    action_target_crosshairs.insert(
                        reactor.id(),
                        ActionTargetCrosshair {
                            target: target.pos(),
                            character_target: true,
                            valid_target: true,
                        },
                    );
                    reaction_choice = Some(("Attack", Some(target.name.clone())));
                } else {
                    reaction_choice = Some(("No reaction", None));
                }

                detail_labelled_char_ids.insert(target.id());
                detail_labelled_char_ids.insert(reactor.id());

                character_with_overhead_question_mark = reactor_id;

                // The mover should be drawn with label
                detail_labelled_char_ids.insert(self.active_character_id);
            }

            UiState::ReactingToRangedAttackOpportunity {
                reactor,
                attacker,
                victim,
                selected,
            } => {
                reactor_id = Some(*reactor);
                let reactor = &self.characters[reactor];
                let attacker = &self.characters[attacker];
                let victim = &self.characters[victim];

                self.draw_reactor_cornered_outline(reactor);

                action_target_crosshairs.insert(
                    attacker.id(),
                    ActionTargetCrosshair {
                        target: victim.pos(),
                        character_target: true,
                        valid_target: true,
                    },
                );

                if *selected {
                    action_target_crosshairs.insert(
                        reactor.id(),
                        ActionTargetCrosshair {
                            target: attacker.pos(),
                            character_target: true,
                            valid_target: true,
                        },
                    );
                    reaction_choice = Some(("Attack", Some(attacker.name.clone())));
                } else {
                    reaction_choice = Some(("No reaction", None));
                }

                detail_labelled_char_ids.insert(attacker.id());
                detail_labelled_char_ids.insert(reactor.id());

                character_with_overhead_question_mark = reactor_id;
            }

            UiState::ReactingToOngoingAttack {
                attacker,
                defender,
                reactor,
                selected,
                ..
            } => {
                reactor_id = Some(*reactor);
                let attacker = &self.characters[attacker];
                let defender = &self.characters[defender];
                let reactor = &self.characters[reactor];

                self.draw_reactor_cornered_outline(reactor);
                action_target_crosshairs.insert(
                    attacker.id(),
                    ActionTargetCrosshair {
                        target: defender.pos(),
                        character_target: true,
                        valid_target: true,
                    },
                );

                detail_labelled_char_ids.insert(attacker.id());
                detail_labelled_char_ids.insert(defender.id());
                detail_labelled_char_ids.insert(reactor.id());

                character_with_overhead_question_mark = reactor_id;

                reaction_choice = selected
                    .map(|reaction| (reaction.name, None))
                    .or(Some(("No reaction", None)));
            }

            UiState::ReactingToHit {
                victim, selected, ..
            } => {
                reactor_id = Some(*victim);
                let reactor = &self.characters[victim];
                self.draw_reactor_cornered_outline(reactor);

                detail_labelled_char_ids.insert(*victim);
                character_with_overhead_question_mark = reactor_id;
                reaction_choice = selected
                    .map(|reaction| (reaction.name, None))
                    .or(Some(("No reaction", None)));
            }

            _ => {}
        }

        let mut front_cursor_text: Option<CursorText> = None;

        if receptive_to_input {
            let player_action_char_target = match ui_state.players_action_target() {
                ActionTarget::Character(char_id, _) => Some(char_id),
                _ => None,
            };
            let committable_action: Option<CommittableAction> = match ui_state {
                UiState::ConfiguringAction(configured_action) => match configured_action {
                    // TODO what about ranged attack icon
                    ConfiguredAction::Attack { .. } => {
                        Some(CommittableAction::new("Attack", IconId::MeleeAttack))
                    }
                    ConfiguredAction::UseAbility { ability, .. } => {
                        let num_targets = self.target_effect_previews.len();
                        if matches!(ability.target, AbilityTarget::Movement { .. }) {
                            Some(CommittableAction::new(ability.name, ability.icon))
                        } else {
                            let target_str = if num_targets == 1 {
                                let char_id = self.target_effect_previews.keys().next().unwrap();
                                self.characters[char_id].name.clone()
                            } else {
                                format!("{} targets", num_targets)
                            };
                            Some(CommittableAction::new(
                                //format!("{}\n|<target>|{}", ability.name, target_str),
                                format!("|<target>|{}", target_str),
                                ability.icon,
                            ))
                        }
                    }
                    ConfiguredAction::ChangeEquipment { .. } => {
                        Some(CommittableAction::new("Change equipment", IconId::Equip))
                    }
                    ConfiguredAction::SelectConsumableFromInventory { .. } => Some(
                        CommittableAction::new("Use consumable", IconId::UseConsumable),
                    ),
                    _ => None,
                },
                _ => None,
            };

            //dbg!(&committable_action_str);

            if let Some(surface) = self.pathfind_grid.surface(mouse_grid_pos) {
                //if mouse_state == MouseState::None && self.hovered_character.is_none() {
                if self.hovered_character.is_none() {
                    self.draw_cell_outline(mouse_grid_pos, WHITE, 0.0, 1.0);
                    let text = match surface {
                        Surface::Water => "|<info>| water",
                        Surface::Poison => "|<warning>| poison",
                        Surface::Spikes => "|<warning>| spikes",
                        Surface::Fire => "|<warning>| fire",
                    };
                    front_cursor_text = Some(CursorText::at_mouse(text, CursorTextColor::Info));
                }
            }

            let mut hovered_move_route = None;

            let mut may_commit_action_with_left_click = false;

            match mouse_state {
                MouseState::RequiresEnemyTarget { .. } | MouseState::RequiresAllyTarget => {
                    if player_action_char_target.is_none() && self.hovered_character.is_none() {
                        let mut is_mouse_pos_out_of_range = false;
                        if let Some((_char_id, _range, indicator, _acquisition)) = range_indicator {
                            // TODO: is it always correct to use active_char_pos here? Can char_id not be some other character?
                            is_mouse_pos_out_of_range =
                                matches!(indicator, RangeIndicatorType::CannotReach);
                        }

                        if is_mouse_pos_out_of_range {
                            front_cursor_text = Some(CursorText::new(
                                "Out of reach",
                                self.snapped_cursor_text_pos(mouse_grid_pos),
                                CursorTextColor::Error,
                            ));
                        } else if matches!(mouse_state, MouseState::RequiresEnemyTarget { .. }) {
                            front_cursor_text = Some(CursorText::new(
                                "Select enemy",
                                self.snapped_cursor_text_pos(mouse_grid_pos),
                                CursorTextColor::Info,
                            ));
                        } else {
                            front_cursor_text = Some(CursorText::new(
                                "Select ally",
                                self.snapped_cursor_text_pos(mouse_grid_pos),
                                CursorTextColor::Info,
                            ));
                        }

                        if is_mouse_pos_out_of_range {
                            self.draw_invalid_target_marker(mouse_grid_pos);
                        } else {
                            self.draw_cornered_outline(
                                self.grid_pos_to_screen(mouse_grid_pos),
                                HOVER_TERRAIN_NEED_CHAR_TARGET_COLOR,
                                5.0,
                                0.1,
                                true,
                            );
                        }
                    } else if let Some(target) = player_action_char_target {
                        let hovers_other = self
                            .hovered_character
                            .map(|hovered| hovered != target)
                            .unwrap_or(false);
                        if !hovers_other && is_mouse_within_grid {
                            may_commit_action_with_left_click = true;
                        }
                    }
                }
                MouseState::RequiresPointTarget { kind, .. } => {
                    let already_has_point_target = matches!(
                        ui_state.players_action_target(),
                        ActionTarget::Position { .. }
                            | ActionTarget::Projectile { .. }
                            | ActionTarget::Line(..)
                    );
                    if already_has_point_target
                    /*&& is_mouse_within_grid */
                    {
                        may_commit_action_with_left_click = true;
                    } else {
                        let mut is_mouse_pos_out_of_range = false;
                        //println!("requires point target...");
                        //dbg!(&range_indicator);
                        if let Some((_char_id, range, _indicator, _acquisition)) = range_indicator {
                            is_mouse_pos_out_of_range = (((mouse_grid_pos.0 - active_char_pos.0)
                                .pow(2)
                                + (mouse_grid_pos.1 - active_char_pos.1).pow(2))
                                as f32)
                                > range.squared();
                        }

                        if (is_mouse_pos_out_of_range || !is_mouse_within_grid)
                            && shown_target_line.is_none()
                        {
                            self.draw_invalid_target_marker(mouse_grid_pos);
                        } else {
                            let position_target = shown_target_line
                                .as_ref()
                                .map(|tl| tl.destination)
                                .unwrap_or(mouse_grid_pos);

                            action_target_crosshairs.insert(
                                self.active_character_id,
                                ActionTargetCrosshair {
                                    target: position_target,
                                    character_target: false,
                                    valid_target: true,
                                },
                            );
                        }

                        match kind {
                            PointTargetKind::PositionCircle => {
                                if is_mouse_pos_out_of_range {
                                    front_cursor_text = Some(CursorText::new(
                                        "Out of reach",
                                        self.snapped_cursor_text_pos(mouse_grid_pos),
                                        CursorTextColor::Error,
                                    ));
                                } else {
                                    //println!("Shape circle");
                                    front_cursor_text = Some(CursorText::new(
                                        "Confirm area",
                                        self.snapped_cursor_text_pos(mouse_grid_pos),
                                        CursorTextColor::Info,
                                    ));
                                }
                            }
                            PointTargetKind::Line => {
                                front_cursor_text = Some(CursorText::at_mouse(
                                    "Confirm aim",
                                    CursorTextColor::Info,
                                ));
                            }
                            PointTargetKind::Projectile { .. } => {
                                front_cursor_text = Some(CursorText::at_mouse(
                                    "Confirm aim",
                                    CursorTextColor::Info,
                                ));
                            }
                            PointTargetKind::Movement => {
                                if let Some(text) = mouse_pos_target_problem {
                                    front_cursor_text = Some(CursorText::new(
                                        text,
                                        self.snapped_cursor_text_pos(mouse_grid_pos),
                                        CursorTextColor::Error,
                                    ));
                                }
                            }
                        };
                    }
                }
                MouseState::Movement => {
                    hovered_move_route = self.determine_hovered_route_position(mouse_grid_pos);

                    if hovered_move_route.is_none() {
                        self.draw_invalid_target_marker(mouse_grid_pos);
                        front_cursor_text = Some(CursorText::new(
                            "Out of reach",
                            self.snapped_cursor_text_pos(mouse_grid_pos),
                            CursorTextColor::Error,
                        ));
                    }
                }
                MouseState::ImplicitTarget => {
                    if is_mouse_within_grid {
                        may_commit_action_with_left_click = true;
                    }
                }
                _ => {}
            }

            if may_commit_action_with_left_click {
                if let Some(problem) = self.action_usability_problem {
                    if problem == UsabilityProblem::NoLineOfSight {
                        self.draw_occupation(OccupationFilter::TallTerrain);
                    }
                    let problem = format!("|<warning>| {}", problem.message());
                    front_cursor_text = Some(CursorText::at_mouse(problem, CursorTextColor::Error));
                } else {
                    let committable_action = committable_action.unwrap();
                    //let text = format!("|<confirm>|{}", committable_action.label);
                    let text = committable_action.label;
                    front_cursor_text = Some(
                        CursorText::at_mouse(text, CursorTextColor::Info)
                            .with_icon(committable_action.icon),
                    );

                    if pressed_left_mouse {
                        println!("Committed action with left click");
                        outcome.committed_action = true;
                    }
                }
            }

            if let Some((reaction_choice, target_str)) = reaction_choice {
                let mut text = format!("|<confirm>|{}", reaction_choice);
                if let Some(target_str) = target_str {
                    text.push_str(&format!("\n|<target>|{}", target_str));
                }
                front_cursor_text = Some(CursorText::at_mouse(text, CursorTextColor::Info));
                if pressed_left_mouse {
                    outcome.committed_action = true;
                }
            }

            if pressed_left_mouse && !outcome.committed_action {
                match mouse_state {
                    MouseState::RequiresAllyTarget
                    | MouseState::RequiresEnemyTarget { .. }
                    | MouseState::ImplicitTarget => {
                        if self.hovered_character.is_none() {
                            // Clicked ground => clear action
                            *ui_state = UiState::ChoosingAction;
                            outcome.switched_state = Some(NewState::ChoosingAction);
                            outcome.switched_players_action_target = true;
                        }
                    }
                    MouseState::RequiresPointTarget { kind, .. } => {
                        dbg!(ui_state.players_action_target());
                        if ui_state.players_action_target() == ActionTarget::None {
                            // Had no target => set target
                            if mouse_pos_target_problem.is_none() {
                                println!("Set target");
                                let target = match kind {
                                    PointTargetKind::Projectile { .. } => {
                                        let target_line = shown_target_line.as_ref().unwrap();
                                        //dbg!(target_line);
                                        ActionTarget::Projectile(target_line.clone())
                                    }
                                    PointTargetKind::Line => {
                                        let target_line = shown_target_line.as_ref().unwrap();
                                        //dbg!(target_line);
                                        ActionTarget::Line(target_line.clone())
                                    }
                                    _ => {
                                        let target_pos = shown_target_line
                                            .map(|t| t.destination)
                                            .unwrap_or(mouse_grid_pos);
                                        println!(
                                            "Set target to line destination: {:?}",
                                            target_pos
                                        );
                                        ActionTarget::Position(target_pos)
                                    }
                                };
                                ui_state.set_target(target);
                                outcome.switched_players_action_target = true;
                            }
                        } else {
                            // Had target => clear action
                            println!("Cleared action");
                            *ui_state = UiState::ChoosingAction;
                            outcome.switched_state = Some(NewState::ChoosingAction);
                        }
                    }
                    _ => {}
                }
            }

            if let Some((hovered_route_dst, hovered_route_node)) = &hovered_move_route {
                if self.dragging_camera_from.is_none() && player_action_char_target.is_none() {
                    //                    dbg!((mouse_grid_pos, hovered_route_dst, hovered_route_node));
                    let path = self.pathfind_grid.build_path_from_chart(
                        &self.routes(self.active_character_id),
                        active_char_pos,
                        *hovered_route_dst,
                    );
                    let (move_text, dest) =
                        self.draw_player_movement_path(&path.nodes, &mut opportunity_attackers);
                    front_cursor_text = Some(CursorText::new(
                        move_text,
                        self.snapped_cursor_text_pos(dest),
                        CursorTextColor::Move,
                    ));

                    self.characters[&self.active_character_id]
                        .set_facing_toward(*hovered_route_dst);

                    let move_cost = self.characters[&self.active_character_id]
                        .cost_to_move(hovered_route_node.distance_from_start);

                    if pressed_left_mouse && !outcome.committed_action {
                        let UiState::ConfiguringAction(ConfiguredAction::Move {
                            selected_movement_path,
                            cost,
                        }) = ui_state
                        else {
                            unreachable!()
                        };
                        *selected_movement_path = path.nodes;
                        *cost = move_cost;
                        outcome.switched_state = Some(NewState::Move);
                    } else {
                        outcome.hovered_move_path_cost = Some(move_cost);
                    }
                }
            } else if let Some(hovered_id) =
                self.hovered_character.or(self.hovered_character_portrait)
            {
                let hovered_char = &self.characters[&hovered_id];
                let hovered_char_pos = hovered_char.pos();
                if hovered_char.player_controlled() {
                    if matches!(mouse_state, MouseState::RequiresAllyTarget) {
                        if self.prev_hovered_character != Some(hovered_id) {
                            self.sound_player.play(SoundId::HoverTarget);
                        }
                        self.draw_cornered_outline(
                            self.grid_pos_to_screen(hovered_char.pos()),
                            HOVER_ALLY_COLOR,
                            5.0,
                            0.1,
                            true,
                        );
                        let can_reach = !matches!(
                            range_indicator,
                            Some((_, _, RangeIndicatorType::CannotReach, _))
                        );
                        let actor_pos = self.characters[&self.active_character_id].pos();
                        self.draw_crosshair_for_valid_player_target(
                            actor_pos,
                            hovered_char,
                            can_reach,
                        );
                    } else if matches!(mouse_state, MouseState::RequiresEnemyTarget { .. }) {
                        self.draw_invalid_target_marker(mouse_grid_pos);
                    } else {
                        self.draw_hovered_neutral_outline(hovered_char);
                    }

                    if pressed_left_mouse && !outcome.committed_action {
                        if self.active_character_id == hovered_id {
                            if matches!(
                                mouse_state,
                                MouseState::RequiresPointTarget {
                                    kind: PointTargetKind::PositionCircle,
                                    ..
                                }
                            ) {
                                // TODO: If clicking active char while configuring line/projectile-targetting ability,
                                // it should be treated as a regular aim
                                println!("Clicked active char - treating as clicking ground, for point target");
                                ui_state.set_target(ActionTarget::Position(mouse_grid_pos));
                                outcome.switched_players_action_target = true;
                            } else if mouse_state == MouseState::RequiresAllyTarget {
                                ui_state.set_target(ActionTarget::Character(hovered_id, None));
                                outcome.switched_players_action_target = true;
                            } else {
                                // Click self => abort the action
                                *ui_state = UiState::ChoosingAction;
                                outcome.switched_state = Some(NewState::ChoosingAction);
                                outcome.switched_players_action_target = true;
                            }
                        } else if mouse_state == MouseState::RequiresAllyTarget {
                            ui_state.set_target(ActionTarget::Character(hovered_id, None));
                            outcome.switched_players_action_target = true;
                        } else {
                            outcome.tried_switching_selected_player_char = Some(hovered_id);
                        }
                    }
                } else {
                    if let MouseState::RequiresEnemyTarget {
                        move_into_melee: maybe_move_to_target,
                        ..
                    } = mouse_state
                    {
                        if self.prev_hovered_character != Some(hovered_id) {
                            self.sound_player.play(SoundId::HoverTarget);
                        }
                        self.draw_cornered_outline(
                            self.grid_pos_to_screen(hovered_char_pos),
                            HOVER_ENEMY_COLOR,
                            5.0,
                            0.1,
                            true,
                        );
                        if let Some(move_range) = maybe_move_to_target {
                            //dbg!(move_range);

                            let positions = if within_range_squared(
                                move_range.squared(),
                                active_char_pos,
                                hovered_char_pos,
                            ) {
                                self.try_find_path_to_action_target(
                                    hovered_char_pos,
                                    active_char_pos,
                                    move_range,
                                )
                            } else {
                                vec![]
                            };

                            /*
                            println!(
                                "Hovering enemy target with movement-based action; positions={:?}",
                                positions
                            );
                             */

                            self.draw_movement_to_target(
                                active_char_pos,
                                hovered_char_pos,
                                positions,
                            );
                        } else {
                            let can_reach = !matches!(
                                range_indicator,
                                Some((_, _, RangeIndicatorType::CannotReach, _))
                            );
                            self.draw_crosshair_for_valid_player_target(
                                active_char_pos,
                                hovered_char,
                                can_reach,
                            );
                        }
                    } else if matches!(mouse_state, MouseState::RequiresAllyTarget) {
                        self.draw_invalid_target_marker(mouse_grid_pos);
                    } else {
                        self.draw_hovered_neutral_outline(hovered_char);
                    }

                    if pressed_left_mouse && !outcome.committed_action {
                        let mut may_acquire_attack_target = matches!(
                            ui_state,
                            UiState::ChoosingAction
                                | UiState::ConfiguringAction(
                                    ConfiguredAction::Move { .. } | ConfiguredAction::Attack { .. }
                                )
                        );

                        if player_action_char_target.is_some()
                            && matches!(mouse_state, MouseState::RequiresAllyTarget)
                        {
                            may_acquire_attack_target = true; // i.e. change action to attack
                        }

                        if self.characters[&self.active_character_id]
                            .weapon(HandType::MainHand)
                            .is_none()
                        {
                            may_acquire_attack_target = false;
                        }

                        if may_acquire_attack_target {
                            if let UiState::ConfiguringAction(ConfiguredAction::Attack {
                                ref mut target,
                                ..
                            }) = ui_state
                            {
                                *target = Some(hovered_id);
                            } else {
                                outcome.switched_state = Some(NewState::Attack);

                                let hand = HandType::MainHand;
                                let action_point_cost = self.characters[&self.active_character_id]
                                    .attack_action_point_cost(hand);
                                *ui_state = UiState::ConfiguringAction(ConfiguredAction::Attack {
                                    attack: AttackAction {
                                        hand,
                                        action_point_cost,
                                    },
                                    selected_enhancements: vec![],
                                    target: Some(hovered_id),
                                });
                            }

                            outcome.switched_players_action_target = true;
                        } else if let MouseState::RequiresEnemyTarget {
                            move_into_melee, ..
                        } = mouse_state
                        {
                            let movement = move_into_melee.map(|move_range| {
                                let mut path = self.try_find_path_to_action_target(
                                    hovered_char_pos,
                                    active_char_pos,
                                    move_range,
                                );
                                if path.len() == 1 {
                                    // A path consisting of just the start position is not a valid movement to the target
                                    path = vec![];
                                }
                                path
                            });

                            ui_state.set_target(ActionTarget::Character(hovered_id, movement));
                            outcome.switched_players_action_target = true;
                            println!("Target was set to enemy");
                        } else if !matches!(mouse_state, MouseState::RequiresAllyTarget) {
                        }
                    }
                }
            } else if had_non_empty_movement_path && self.dragging_camera_from.is_none() {
                self.fill_cell(mouse_grid_pos, Color::new(1.0, 0.0, 0.0, 0.2), 4.0);
            }
        }

        // Then draw character foreground layer
        for character in self.characters.values() {
            let anticipation = self.determine_character_anticipation(
                ui_state,
                character,
                &opportunity_attackers,
                mouse_grid_pos,
            );

            self.draw_character(character, anticipation);
            if is_key_down(KeyCode::LeftAlt) {
                detail_labelled_char_ids.insert(character.id());
            }
        }

        if let Some(id) = self.selected_player_character_id {
            if !matches!(ui_state, UiState::Idle { .. }) {
                let char_pos = self.character_screen_pos(&self.characters[&id]);
                let animated = self.active_character_id == id && mouse_state == MouseState::None;
                self.draw_cornered_outline(char_pos, SELECTED_CHARACTER_COLOR, -1.0, 0.1, animated);
            }
        }

        if let Some(id) = self.hovered_character.or(self.hovered_character_portrait) {
            //if id != self.active_character_id {
            let char = &self.characters[&id];
            detail_labelled_char_ids.insert(char.id());
            //}
        }

        if let Some(ch) = character_with_overhead_question_mark {
            self.draw_overhead_question_mark(self.characters.get(&ch).unwrap());
        }

        for char in self.characters.values() {
            if char.id() == self.active_character_id
                || matches!(ui_state.players_action_target(), ActionTarget::Character(id, _) if id == char.id())
            {
                // Active character, or active target => draw their label later, on top of action arrow and crosshair
                continue;
            }
            let draw_name = detail_labelled_char_ids.contains(&char.id());
            self._draw_character_label(
                char,
                draw_name,
                player_selected_char_reserved_and_hovered_ap,
                reactor_id,
            );
        }

        match ui_state.players_action_target() {
            ActionTarget::Character(target, movement) => {
                let target = &self.characters[&target];
                let target_pos = target.pos();
                if let Some(positions) = movement {
                    self.draw_movement_to_target(active_char_pos, target_pos, positions);
                } else {
                    let valid = range_indicator
                        .map(|indicator| {
                            !matches!(
                                indicator.2,
                                RangeIndicatorType::CannotReach
                                    | RangeIndicatorType::ObstructedLineOfSight
                            )
                        })
                        .unwrap_or(true);

                    action_target_crosshairs.insert(
                        self.active_character_id,
                        ActionTargetCrosshair {
                            target: target.pos(),
                            character_target: true,
                            valid_target: valid,
                        },
                    );
                }

                detail_labelled_char_ids.insert(target.id());
            }
            ActionTarget::Position(target_pos) => {
                let cannot_reach = matches!(
                    range_indicator,
                    Some((_, _, RangeIndicatorType::CannotReach, _))
                );
                action_target_crosshairs.insert(
                    self.active_character_id,
                    ActionTargetCrosshair {
                        target: target_pos,
                        character_target: false,
                        valid_target: !cannot_reach,
                    },
                );
            }
            ActionTarget::Projectile(tl) => {
                let cannot_reach = matches!(
                    range_indicator,
                    Some((_, _, RangeIndicatorType::CannotReach, _))
                );
                let target_pos = tl.destination;
                action_target_crosshairs.insert(
                    self.active_character_id,
                    ActionTargetCrosshair {
                        target: target_pos,
                        character_target: false,
                        valid_target: !cannot_reach,
                    },
                );
            }
            ActionTarget::Line(tl) => {
                let cannot_reach = matches!(
                    range_indicator,
                    Some((_, _, RangeIndicatorType::CannotReach, _))
                );
                let target_pos = tl.destination;
                action_target_crosshairs.insert(
                    self.active_character_id,
                    ActionTargetCrosshair {
                        target: target_pos,
                        character_target: false,
                        valid_target: !cannot_reach,
                    },
                );
            }
            ActionTarget::None => {}
        }

        self.draw_crosshairs_and_area_previews(
            ui_state,
            action_target_crosshairs,
            player_action_area_previews,
            mouse_grid_pos,
            is_mouse_within_grid,
            receptive_to_input,
        );

        for char in self.characters.values() {
            if char.id() == self.active_character_id
                || matches!(ui_state.players_action_target(), ActionTarget::Character(id, _) if id == char.id())
            {
                // Active character, or active target => Not drawn yet, time to draw them now
                let draw_name = detail_labelled_char_ids.contains(&char.id());
                self._draw_character_label(
                    char,
                    draw_name,
                    player_selected_char_reserved_and_hovered_ap,
                    reactor_id,
                );
            }
        }

        self.draw_character_animations();

        for character_id in opportunity_attackers {
            self.draw_opportunity_attack_warning(character_id);
        }

        self.draw_pushed_targets(&pushed_targets);

        self.draw_effects();

        self.draw_particles();

        if let Some(cursor_text) = front_cursor_text {
            self.draw_cursor_text(cursor_text);
        }

        let inspect_target = match ui_state.players_action_target() {
            ActionTarget::Character(char_id, _) => Some(char_id),
            _ => self.hovered_character.or(self.hovered_character_portrait),
        };

        if inspect_target.is_some() && inspect_target != self.prev_inspect_target {
            outcome.switched_inspect_target = Some(inspect_target);
            self.prev_inspect_target = inspect_target;
        }

        self.prev_hovered_character = self.hovered_character.or(self.hovered_character_portrait);

        self.debug_draw_high_ground();

        outcome
    }

    fn draw_crosshairs_and_area_previews(
        &mut self,
        ui_state: &mut UiState,
        mut action_target_crosshairs: HashMap<u32, ActionTargetCrosshair>,
        mut player_action_area_previews: HashMap<u32, ActionAreaPreview>,
        mouse_grid_pos: (i32, i32),
        is_mouse_within_grid: bool,
        receptive_to_input: bool,
    ) {
        for char in self.characters.values() {
            let mut crosshair = action_target_crosshairs.remove(&char.id());

            let mut area_preview = player_action_area_previews
                .remove(&char.id())
                .map(|preview| (preview, ui_state.players_action_target()));

            let mut channeled_ability = false;

            if let Some(channeled) = char.channeled_ability.borrow_mut().as_mut() {
                channeled_ability = true;
                let dst = match &mut channeled.use_ability.target {
                    ActionTarget::Character(target_ch, _movement) => self
                        .characters
                        .get(&target_ch)
                        .map(|target_ch| target_ch.pos()),
                    ActionTarget::Position(pos) => Some(*pos),
                    ActionTarget::Line(target_line) => Some(target_line.destination),
                    ActionTarget::Projectile(target_line) => {
                        if target_line.invalidated {
                            *target_line = self.pathfind_grid.calculate_target_line(
                                target_line.based_on_range,
                                char,
                                pos_add(char.pos(), target_line.based_on_relative_target_pos),
                                PointTargetKind::Projectile,
                            );
                        }

                        Some(target_line.destination)
                    }
                    ActionTarget::None => None,
                };

                if let Some(dst) = dst {
                    // TODO may be character target
                    crosshair = Some(ActionTargetCrosshair {
                        target: dst,
                        character_target: false,
                        valid_target: true,
                    })
                }

                let preview = match &channeled.use_ability.ability.target {
                    AbilityTarget::Character {
                        circle_effect: Some(circle_effect),
                        ..
                    } => Some(ActionAreaPreview {
                        radius: circle_effect.radius,
                        projectile_range: None,
                        snap_to_character: true,
                    }),
                    AbilityTarget::PositionCircle { circle_effect, .. } => {
                        Some(ActionAreaPreview {
                            radius: circle_effect.radius,
                            projectile_range: None,
                            snap_to_character: false,
                        })
                    }
                    AbilityTarget::Projectile {
                        impact_circle: Some(circle_effect),
                        range,
                        ..
                    } => Some(ActionAreaPreview {
                        radius: circle_effect.radius,
                        projectile_range: Some(*range),
                        snap_to_character: false,
                    }),
                    _ => None,
                };
                if let Some(preview) = preview {
                    area_preview = Some((preview, channeled.use_ability.target.clone()));
                }
            }

            if let Some(crosshair) = crosshair {
                let mut color = if char.player_controlled() {
                    // TODO
                    PLAYERS_TARGET_CROSSHAIR_COLOR
                    //MAGENTA
                } else {
                    ENEMYS_TARGET_CROSSHAIR_COLOR
                };
                if channeled_ability {
                    color.3 = 0.3;
                }
                self.draw_target_crosshair(
                    char.pos(),
                    crosshair.target,
                    crosshair.character_target,
                    color,
                    CROSSHAIR_ARROW_THICK,
                    crosshair.valid_target,
                );
            }

            if let Some((preview, target)) = area_preview {
                match target {
                    ActionTarget::Character(target_id, _movement) => {
                        // TODO draw movement?
                        {
                            let this = &self;
                            let origin = self.characters[&target_id].pos();
                            let radius = preview.radius;
                            this.draw_range_indicator(
                                origin,
                                radius,
                                RangeIndicatorType::TargetAreaEffect {
                                    has_locked_target: true,
                                    channeled_ability,
                                },
                            );
                        };
                    }
                    ActionTarget::Position(pos) => {
                        {
                            let this = &self;
                            let radius = preview.radius;
                            this.draw_range_indicator(
                                pos,
                                radius,
                                RangeIndicatorType::TargetAreaEffect {
                                    has_locked_target: true,
                                    channeled_ability,
                                },
                            );
                        };
                    }
                    ActionTarget::Line(..) => panic!("line with AoE"),
                    ActionTarget::Projectile(tl) => {
                        assert!(
                            !tl.invalidated,
                            "target line should have been recalculated if invalidated"
                        );
                        {
                            let this = &self;
                            let origin = tl.destination;
                            let radius = preview.radius;
                            this.draw_range_indicator(
                                origin,
                                radius,
                                RangeIndicatorType::TargetAreaEffect {
                                    has_locked_target: true,
                                    channeled_ability,
                                },
                            );
                        };
                    }
                    ActionTarget::None => {
                        if is_mouse_within_grid && receptive_to_input {
                            if let Some(projectile_range) = preview.projectile_range {
                                let tl = self.pathfind_grid.calculate_target_line(
                                    projectile_range,
                                    &self.characters[&self.active_character_id],
                                    mouse_grid_pos,
                                    PointTargetKind::Projectile,
                                );
                                {
                                    let this = &self;
                                    let origin = tl.destination;
                                    let radius = preview.radius;
                                    this.draw_range_indicator(
                                        origin,
                                        radius,
                                        RangeIndicatorType::TargetAreaEffect {
                                            has_locked_target: false,
                                            channeled_ability,
                                        },
                                    );
                                };
                            } else {
                                match self.hovered_character {
                                    Some(hovered_id) if preview.snap_to_character => {
                                        let origin = self.characters[&hovered_id].pos();
                                        self.draw_range_indicator(
                                            origin,
                                            preview.radius,
                                            RangeIndicatorType::TargetAreaEffect {
                                                has_locked_target: false,
                                                channeled_ability,
                                            },
                                        );
                                    }
                                    _ => {
                                        self.draw_range_indicator(
                                            mouse_grid_pos,
                                            preview.radius,
                                            RangeIndicatorType::TargetAreaEffect {
                                                has_locked_target: false,
                                                channeled_ability,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn draw_reactor_cornered_outline(&self, character: &Rc<Character>) {
        self.draw_cornered_outline(self.character_screen_pos(character), WHITE, 5.0, 0.1, true);
    }

    fn action_target_destination(&self, action_target: &ActionTarget) -> Option<Position> {
        match action_target {
            ActionTarget::Character(target_ch, _movement) => self
                .characters
                .get(&target_ch)
                .map(|target_ch| target_ch.pos()),
            ActionTarget::Position(pos) => Some(*pos),
            ActionTarget::Line(target_line) => Some(target_line.destination),
            ActionTarget::Projectile(target_line) => Some(target_line.destination),
            ActionTarget::None => None,
        }
    }

    fn determine_character_anticipation(
        &self,
        ui_state: &UiState,
        character: &Character,
        opportunity_attackers: &[CharacterId],
        mouse_grid_pos: Position,
    ) -> Option<CharacterActionAnticipation> {
        let ch_id = character.id();

        if let Some(channeled) = character.channeled_ability.borrow().as_ref() {
            let dst = self.action_target_destination(&channeled.use_ability.target);
            return Some(CharacterActionAnticipation {
                kind: ability_anticipation(channeled.use_ability.ability, true),
                facing: dst.map(|dst| (character.pos(), dst)),
            });
        }

        let attack_anticipation =
            |character: &Character, facing: Option<(Position, Position)>, aiming: bool| {
                let kind = if character.has_equipped_ranged_weapon() {
                    AnticipationKind::RangedAttack { aiming }
                } else {
                    AnticipationKind::MeleeWeaponAttack
                };
                CharacterActionAnticipation { facing, kind }
            };

        let maybe_attack_anticipation =
            |character: &Character, will_attack: bool, target: CharacterId| {
                let facing = (character.pos(), self.characters.get(&target).unwrap().pos());
                if will_attack {
                    attack_anticipation(character, Some(facing), true)
                } else {
                    CharacterActionAnticipation::other(Some(facing))
                }
            };

        if opportunity_attackers.contains(&ch_id) {
            return Some(attack_anticipation(character, None, true));
        }

        match ui_state {
            UiState::ConfiguringAction(a) if ch_id == self.active_character_id => match a {
                ConfiguredAction::Attack { target, .. } => {
                    let dst = match target {
                        Some(ch_id) => self.characters.get(ch_id).unwrap().pos(),
                        None => mouse_grid_pos,
                    };
                    let facing = Some((character.pos(), dst));
                    let aiming = target.is_some();
                    return Some(attack_anticipation(character, facing, aiming));
                }
                ConfiguredAction::Move { .. } => {
                    return Some(CharacterActionAnticipation {
                        kind: AnticipationKind::Move,
                        facing: None,
                    })
                }
                ConfiguredAction::UseAbility {
                    ability, target, ..
                } => {
                    let mut facing = None;
                    let mut aiming = true;
                    if ability.requires_target() {
                        let dst: Position = match target {
                            ActionTarget::Character(ch_id, _movement) => {
                                self.characters.get(ch_id).unwrap().pos()
                            }
                            ActionTarget::Position(pos) => *pos,
                            ActionTarget::Line(target_line) => target_line.destination,
                            ActionTarget::Projectile(target_line) => target_line.destination,
                            ActionTarget::None => mouse_grid_pos,
                        };
                        if ability.targets_single_character()
                            && matches!(target, ActionTarget::None)
                        {
                            aiming = false;
                        }
                        facing = Some((character.pos(), dst));
                    }

                    let kind = ability_anticipation(ability, aiming);
                    return Some(CharacterActionAnticipation { kind, facing });
                }
                _ => return Some(CharacterActionAnticipation::other(None)),
            },
            UiState::ReactingToOngoingAttack {
                attacker, reactor, ..
            } => {
                if ch_id == *attacker {
                    return Some(attack_anticipation(character, None, true));
                } else if ch_id == *reactor {
                    return Some(CharacterActionAnticipation::other(None));
                }
            }
            UiState::ReactingToMovementAttackOpportunity {
                reactor,
                target,
                selected,
                ..
            } => {
                if ch_id == *reactor {
                    return Some(maybe_attack_anticipation(character, *selected, *target));
                } else if ch_id == *target {
                    return Some(CharacterActionAnticipation {
                        kind: AnticipationKind::Move,
                        facing: None,
                    });
                }
            }
            UiState::ReactingToRangedAttackOpportunity {
                reactor,
                attacker,
                selected,
                ..
            } => {
                if ch_id == *attacker {
                    return Some(attack_anticipation(character, None, true));
                } else if ch_id == *reactor {
                    return Some(maybe_attack_anticipation(character, *selected, *attacker));
                }
            }
            UiState::Idle { .. } => {
                if character.player_controlled() {
                    // Something is actively happening in the game world; we're not waiting for user input and
                    // there's no anticipation
                    return None;
                }
            }
            UiState::ChoosingAction
            | UiState::ConfiguringAction(..)
            | UiState::ReactingToHit { .. } => {}
        }

        //if ch_id == self.active_character_id {
        return Some(CharacterActionAnticipation::other(None));
        //}

        None
    }

    fn draw_character_animations(&self) {
        let cell_w = self.cell_w();

        // Static text effects on the same character should rise up and allow space for newer ones
        // so we need to track how many there currently are per character
        let mut static_text_counts: HashMap<CharacterId, u32> = Default::default();
        for animation in &self.character_animations {
            if animation.has_started() {
                if let CharacterAnimationKind::Text(TextGraphics { movement: None, .. }) =
                    animation.kind
                {
                    *static_text_counts
                        .entry(animation.character_id)
                        .or_insert(0) += 1;
                }
            }
        }

        for animation in &self.character_animations {
            if !animation.has_started() {
                continue;
            }
            match &animation.kind {
                CharacterAnimationKind::SpeechBubble { text } => {
                    let text_filled_ratio = (animation.elapsed_ratio() * 4.0).min(1.0);
                    self.draw_speech_bubble(text, animation.character_id, 0.0, text_filled_ratio);
                }
                CharacterAnimationKind::AttackCrosshairPreview { target_pos } => {
                    self.draw_target_crosshair(
                        self.characters[&animation.character_id].pos(),
                        *target_pos,
                        true,
                        ENEMYS_TARGET_CROSSHAIR_COLOR,
                        CROSSHAIR_ARROW_THICK,
                        false,
                    );
                }
                CharacterAnimationKind::MagicSparks { particles, color } => {
                    let pos = self.character_screen_pos(&self.characters[&animation.character_id]);
                    let pos = (pos.0 + cell_w / 2.0, pos.1 - cell_w);
                    let remaining_ratio = animation.remaining_duration_ratio();
                    let num_particles = ((1.0 - remaining_ratio.max(0.5)) * 20.0) as usize;
                    let mut particles = particles.borrow_mut();
                    for i in particles.len()..=num_particles {
                        particles.push((
                            rand::random_range(-1.0..1.0),
                            -0.25 * (i as f32) + rand::random_range(-0.35..0.35),
                        ));
                    }
                    for (i, p) in particles.iter().enumerate() {
                        let w = cell_w * 0.3;
                        let h = cell_w * 0.3;
                        let mut color = *color;
                        color.3 = 1.2 - 2.0 * (1.0 - remaining_ratio) + 0.02 * i as f32;
                        draw_rectangle(
                            pos.0 + p.0 * cell_w - w / 2.0,
                            pos.1 + p.1 * cell_w - h / 2.0,
                            w,
                            h,
                            color,
                        );
                    }
                }
                CharacterAnimationKind::GatheringMagicFromAir { color } => {
                    let pos = self.character_screen_pos(&self.characters[&animation.character_id]);
                    let pos = (pos.0 + cell_w / 2.0, pos.1 - cell_w);
                    let t = 1.0 - animation.remaining_duration_ratio();
                    let max_r = self.rect_w as f32;
                    let expand = 0.7;
                    let implode = 0.1;
                    if t < expand {
                        let r = max_r * (t / expand).powf(1.5);
                        draw_circle_lines(pos.0, pos.1, r, 3.0, *color);
                    } else {
                        let r = (max_r - max_r * (t - expand) / (implode)).max(0.0);
                        draw_circle_lines(pos.0, pos.1, r, 5.0, *color);
                        draw_circle_lines(pos.0, pos.1, r * 1.2, 4.0, *color);
                        draw_circle_lines(pos.0, pos.1, r * 1.4, 3.0, *color);
                        draw_circle(pos.0, pos.1, r * 1.4, color.with_alpha(0.6));
                    };
                }
                CharacterAnimationKind::Text(text_graphics) => {
                    let mut pos =
                        self.character_screen_pos(&self.characters[&animation.character_id]);

                    // Let older static texts rise up and allow space for newer ones appearing from below
                    if text_graphics.movement.is_none() {
                        let remaining =
                            static_text_counts.get_mut(&animation.character_id).unwrap();
                        *remaining -= 1;
                        let y_offset = 20.0 * (*remaining as f32);
                        pos = (pos.0, pos.1 - y_offset);
                    }

                    draw_text_graphics(
                        pos,
                        text_graphics,
                        cell_w,
                        animation.duration,
                        animation.remaining_duration,
                    );
                }
                _ => {}
            }
        }
    }

    fn acquire_opportunity_attackers_against_ranged_attack(
        &self,
        attacker: &Character,
        target_id: CharacterId,
        opportunity_attackers: &mut Vec<CharacterId>,
    ) {
        for other_char in self.characters.values() {
            if other_char.id() != target_id
                && attacker.player_controlled() != other_char.player_controlled()
                && are_entities_within_melee(attacker.pos(), other_char.pos())
                && other_char.can_use_opportunity_attack(attacker.id())
            {
                opportunity_attackers.push(other_char.id());
            }
        }
    }

    fn acquire_pushed_targets_from_ability(
        &self,
        ability: &Ability,
        target: &ActionTarget,
        selected_enhancements: &[&AbilityEnhancement],
        pushed_targets: &mut Vec<(CharacterId, PushVector)>,
    ) {
        let active_char_pos = self.characters[&self.active_character_id].pos();

        let mut ability_knockback = ability.knockback(target);

        for enhancement in selected_enhancements {
            //dbg!(enhancement);
            if let Some(e) = enhancement.spell_effect {
                for apply_effect in e.target_on_hit.iter() {
                    if let ApplyEffect::Pushed(amount) = *apply_effect {
                        ability_knockback = Some(Knockback::with_no_pos(amount));
                    }
                }
            }
            if let Some(e) = enhancement.attack_effect {
                if let Some(ApplyEffect::Pushed(amount)) = e.on_target {
                    ability_knockback = Some(Knockback::with_no_pos(amount));
                }
                if let Some(AttackEnhancementOnHitEffect::SpellTarget(e)) = e.on_damage_effect {
                    for e in e.on_hit {
                        if let ApplyEffect::Pushed(amount) = e {
                            ability_knockback = Some(Knockback::with_no_pos(*amount));
                        }
                    }
                }
            }
        }

        if let Some(knockback) = ability_knockback {
            //self.draw_occupation(OccupationFilter::Terrain);

            // We assume that any character with a target effect preview is affected by the ability push
            for target_id in self.target_effect_previews.keys() {
                let target = &self.characters[target_id];
                let push_amount = effective_push_amount(
                    knockback.amount,
                    &self.characters[&self.active_character_id],
                    target,
                );
                let source_pos = knockback.circle_pos.unwrap_or(active_char_pos);
                let pushed_vec = pushed_vector(source_pos, target.pos(), push_amount);
                pushed_targets.push((*target_id, pushed_vec));
            }
        }
    }

    fn acquire_pushed_targets_from_attack(
        &self,
        target_id: CharacterId,
        selected_enhancements: &[AttackEnhancement],
        pushed_targets: &mut Vec<(CharacterId, PushVector)>,
    ) {
        for enhancement in selected_enhancements {
            // PREVIEW ARROW EFFECTS
            if enhancement.effect.consume_equipped_arrow {
                let attacker = &self.characters[&self.active_character_id];
                let arrow = attacker.unwrap_arrow();
                if let Some(circle_effect) = &arrow.circle_effect {
                    let target_char = &self.characters[&target_id];

                    for other_char in self.characters.values() {
                        if !is_valid_area_target(
                            attacker,
                            other_char,
                            circle_effect.area_effect.acquisition,
                        ) {
                            continue;
                        }

                        if is_target_within_shape(
                            attacker.pos(),
                            target_char.pos(),
                            AreaShape::Circle(circle_effect.radius),
                            other_char,
                        ) {
                            let effect = circle_effect.area_effect.target_effect;

                            if let Some(base_push_amount) = effect.push_amount() {
                                //self.draw_filled_occupied_cells();

                                let push_amount =
                                    effective_push_amount(base_push_amount, &attacker, other_char);

                                let source_pos = if target_char.id() == other_char.id() {
                                    attacker.pos()
                                } else {
                                    target_char.pos()
                                };

                                let pushed_vec =
                                    pushed_vector(source_pos, other_char.pos(), push_amount);

                                pushed_targets.push((other_char.id(), pushed_vec));
                            }
                        }
                    }
                }
            }
        }
    }

    fn draw_pushed_targets(&self, pushed_targets: &[(CharacterId, PushVector)]) {
        for (pushed_target_id, pushed_vec) in pushed_targets {
            let mut target_screen_pos =
                self.character_screen_pos(&self.characters[&pushed_target_id]);
            target_screen_pos = (
                target_screen_pos.0 + self.cell_w() / 2.0,
                target_screen_pos.1 + self.cell_w() / 2.0,
            );

            let vector = pushed_vec.xy();

            draw_dashed_line_ex(
                target_screen_pos,
                (
                    target_screen_pos.0 + self.cell_w() * vector.0 as f32,
                    target_screen_pos.1 + self.cell_w() * vector.1 as f32,
                ),
                8.0,
                WHITE,
                5.0,
                Some((Color::new(0.0, 0.0, 0.0, 0.7), 2.0)),
                true,
            );
        }
    }

    fn draw_target_line(&self, tl: &TargetLine, locked_target: bool) {
        for (i, p) in tl.line.iter().enumerate() {
            let color = if i == tl.line.len() - 1 {
                if tl.reached_full_range && tl.obstructing_character.is_none() {
                    // Only draw the last cell if it contained a real obstruction
                    return;
                }
                Color::new(1.0, 0.4, 0.4, 0.55)
            } else if locked_target {
                Color::new(1.0, 1.0, 1.0, 0.5)
            } else {
                Color::new(1.0, 1.0, 1.0, 0.35)
            };
            self.fill_cell(*p, color, 0.0);
        }
    }

    fn snapped_cursor_text_pos(&self, pos: Position) -> (f32, f32) {
        let snapped_mouse_pos = self.grid_pos_to_screen(pos);
        (
            snapped_mouse_pos.0 + self.cell_w() / 2.0,
            snapped_mouse_pos.1 - 10.0,
        )
    }

    fn draw_cursor_text(&self, cursor_text: CursorText) {
        let font_scale = 1.0; //oscillate(1.0, 0.9, 1.1);

        let font_size = 12;
        let font = Some(&self.big_font);

        let text = &cursor_text.label;
        let (x, y) = cursor_text.pos;
        let color = &cursor_text.color;

        let lines: Vec<&str> = text.as_ref().split("\n").collect();
        let mut line_dims = vec![];

        let pad = 2.0;
        let mut rect_size: (f32, f32) = (0.0, 0.0);
        let line_margin = 6.0;

        for line in &lines {
            let dim = measure_text_with_font_tags(line.as_ref(), font, font_size, font_scale);
            rect_size.0 = rect_size.0.max(dim.width);
            rect_size.1 += dim.height;
            line_dims.push(dim);
        }

        rect_size.1 += (lines.len() - 1) as f32 * line_margin;

        let icon_margin = 3.0;
        let icon_size = if cursor_text.icon.is_some() {
            (30.0, 24.0)
        } else {
            (0.0, 0.0)
        };

        rect_size.0 += pad * 2.0;
        rect_size.1 += pad * 2.0;
        rect_size.1 = rect_size.1.max(icon_size.1);

        let rect = Rect::new(
            x - (rect_size.0 + icon_size.0) / 2.0,
            y - rect_size.1 / 2.0,
            rect_size.0,
            rect_size.1,
        );

        let bg_color = Color::new(0.0, 0.0, 0.0, 0.7);

        draw_rectangle(rect.x, rect.y, rect.w, rect.h, bg_color);

        let mut y0 = rect.y + pad;

        for (line, dim) in lines.iter().zip(line_dims) {
            let color = match color {
                CursorTextColor::Info => WHITE,
                CursorTextColor::Move => WHITE,
                CursorTextColor::Error => COL_ERROR,
            };
            draw_text_with_font_tags(
                line,
                rect.center().x - dim.width / 2.0,
                y0 + dim.offset_y,
                TextParams {
                    font,
                    font_size,
                    font_scale,
                    color,
                    ..Default::default()
                },
                true,
            );
            y0 += dim.height + line_margin;
        }

        if let Some(icon) = cursor_text.icon {
            let icon_x = (rect.right() + icon_margin).floor();
            let icon_y = y - icon_size.1 / 2.0;
            // Color similar to action button background (althbough that's a gradient)
            let bg_color = rgb(114, 83, 72).with_alpha(0.8);
            draw_rectangle(icon_x, icon_y, icon_size.0, icon_size.1, bg_color);
            draw_icon(icon, icon_x, icon_y, None, false);
            let duration = 0.8;
            let thickness = oscillate_loop(duration, 4.0, 6.0);
            let margin = oscillate_loop(duration, 0.0, 2.0);
            let alpha = oscillate_loop(duration, 1.0, 0.6);
            draw_rectangle_lines2(
                icon_x - margin,
                icon_y - margin,
                icon_size.0 + margin * 2.0,
                icon_size.1 + margin * 2.0,
                thickness,
                BLACK.with_alpha(alpha),
            );
        }
    }

    fn determine_hovered_route_position(
        &self,
        mouse_grid_pos: (i32, i32),
    ) -> Option<((i32, i32), ChartNode)> {
        match self.routes(self.active_character_id).get(&mouse_grid_pos) {
            // distance_from_start == 0, means we're hovering the character's current position
            Some(node)
                if node.distance_from_start > 0.0
                    && node.distance_from_start <= self.active_char().movement_range() =>
            {
                return Some((mouse_grid_pos, *node));
            }
            _ => {}
        }

        // When hovering a cell adjacent to an occupied cell, the hovered cell is not
        // considered free for a character, since a character takes up multiple cells.
        // However, if there's a free cell somewhere else adjacent to the hovered cell,
        // the user's intention is probably to hover that one.
        let (mx, my) = mouse_grid_pos;
        let adjacency_lists = [
            // first straight
            [(mx - 1, my), (mx + 1, my), (mx, my - 1), (mx, my + 1)],
            // then diagonal
            [
                (mx - 1, my - 1),
                (mx + 1, my - 1),
                (mx + 1, my + 1),
                (mx - 1, my + 1),
            ],
        ];
        let movement_range = self.active_char().movement_range();
        for adjacent_cells in adjacency_lists {
            let mut result: Option<(Position, ChartNode)> = None;
            for adj in adjacent_cells {
                if let Some(node) = self.routes(self.active_character_id).get(&adj) {
                    if node.distance_from_start > 0.0 && node.distance_from_start <= movement_range
                    {
                        //dbg!((mouse_grid_pos, adj, node));

                        // When weighing between two cells that are both either straight or diagonal,
                        // prefer the one closest to the mover
                        let should_use = result
                            .map(|existing| {
                                node.distance_from_start < existing.1.distance_from_start
                            })
                            .unwrap_or(true);

                        if should_use {
                            result = Some((adj, *node));
                        }
                    }
                }
            }

            if result.is_some() {
                return result;
            }
        }

        None
    }

    fn active_char(&self) -> &Rc<Character> {
        &self.characters[&self.active_character_id]
    }

    fn draw_opportunity_attack_warning(&self, opportunity_attacker: CharacterId) {
        self.draw_speech_bubble("|<warning>|", opportunity_attacker, -3.0, 1.0);
    }

    fn draw_speech_bubble(
        &self,
        text: &str,
        character_id: CharacterId,
        text_y_offset: f32,
        text_filled_ratio: f32,
    ) {
        let font_size = 24;
        let text_dim = measure_text_with_font_tags(text, Some(&self.big_font), font_size, 1.0);
        let padding = 5.0;
        let bubble_h = text_dim.height + padding * 2.0;
        let bubble_w = text_dim.width + padding * 2.0; //.max(self.cell_w * 1.5);
        let (x, y) = self.character_screen_pos(&self.characters[&character_id]);
        let x0 = (x + self.cell_w() * 2.0).round();
        let y0 = (y - self.cell_w()).round();
        let triangle_h = 10.0;
        let v1 = (x0 + 5.0, y0 - 5.0);
        let v2 = (x0 + 10.0, y0 - 5.0 - triangle_h);
        let v3 = (x0 + 15.0, y0 - 5.0 - triangle_h);
        let bg_color = Color::new(0.8, 0.8, 0.9, 1.0);
        draw_triangle(v1.into(), v2.into(), v3.into(), bg_color);
        let bubble_x = x0.max(v2.0 + (v3.0 - v2.0) / 2.0 - (bubble_w / 2.0).round());
        let rect = Rect::new(bubble_x, v2.1 - bubble_h, bubble_w, bubble_h);
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, bg_color);
        draw_rounded_rectangle_lines(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            3.0,
            BLACK.with_alpha(0.7),
            3.0,
            None,
        );
        draw_text_with_font_tags(
            &text[0..(text.len() as f32 * text_filled_ratio) as usize],
            (bubble_x + bubble_w / 2.0 - text_dim.width / 2.0).round(),
            v2.1 - padding + text_y_offset,
            TextParams {
                font: Some(&self.big_font),
                font_size,
                color: BLACK,
                ..Default::default()
            },
            true,
        );
    }

    fn draw_movement_to_target(
        &self,
        actor_pos: (i32, i32),
        target_pos: (i32, i32),
        movement_to_target: Vec<(i32, i32)>,
    ) {
        //dbg!(&movement_to_target);
        if movement_to_target.len() < 2 {
            let invalid_path = [actor_pos, target_pos];
            self.draw_movement_path_with_arrow(
                invalid_path
                    .into_iter()
                    .map(|pos| MovementPathNode::new(pos)),
                RED,
            );
        } else {
            // Highlight the position where you'll end up after the movement
            self.draw_cornered_outline(
                self.grid_pos_to_screen(movement_to_target[movement_to_target.len() - 1]),
                ABILITY_MOVEMENT_DST_COLOR,
                5.0,
                0.1,
                false,
            );

            self.draw_target_crosshair(
                *movement_to_target.last().unwrap(),
                target_pos,
                true,
                PLAYERS_TARGET_CROSSHAIR_COLOR,
                CROSSHAIR_ARROW_THICK,
                true,
            );
            self.draw_movement_path_with_arrow(
                movement_to_target
                    .into_iter()
                    .map(|pos| MovementPathNode::new(pos)),
                MOVEMENT_ARROW_COLOR,
            );
        }
    }

    fn try_find_path_to_action_target(
        &mut self,
        target_pos: (i32, i32),
        actor_pos: (i32, i32),
        move_range: Range,
    ) -> Vec<Position> {
        let actor_id = self.active_character_id;
        let maybe_path = self.pathfind_grid.find_shortest_path_to_adjacent(
            actor_id,
            actor_pos,
            target_pos,
            f32::from(move_range),
            false,
            // Actions that move toward a target ignore slow movement speed on special surfaces.
            // If they didn't, we couldn't assume that the ability's range covered a circle
            // around the caster. Let's not deal with that right now.
            TraversalType::NotSlowedDownBySurface,
        );

        /*
        println!(
            "Tried to find path from {:?} to {:?} (range={:?})",
            actor_pos, target_pos, move_range
        );
        dbg!(&maybe_path);
         */

        if let Some(path) = maybe_path {
            path.nodes.iter().map(|node| node.position).collect()
        } else {
            vec![]
        }
    }

    fn determine_range_indicator(
        &self,
        ui_state: &mut UiState,
        hovered_base_action: Option<(CharacterId, BaseAction)>,
        mouse_grid_pos: (i32, i32),
    ) -> Option<(
        CharacterId,
        Range,
        RangeIndicatorType,
        Option<TargetAcquisition>,
    )> {
        let mut indicator = None;

        if let Some((char_id, base_action)) = hovered_base_action {
            if let Some(character) = self.characters.get(&char_id) {
                match base_action {
                    BaseAction::Attack(attack) => {
                        if character.weapon(attack.hand).is_some() {
                            let range = character.attack_range(attack.hand, &[]);
                            indicator = Some((
                                char_id,
                                range,
                                RangeIndicatorType::ActionTargetRange,
                                Some(TargetAcquisition::Enemies),
                            ))
                        }
                    }
                    BaseAction::UseAbility(ability) => {
                        let radius = ability.target.radius(&[]);
                        let range = ability.target.range(&[]);
                        indicator = radius.or(range).map(|range| {
                            (
                                char_id,
                                range,
                                RangeIndicatorType::ActionTargetRange,
                                ability.target.acquisition(),
                            )
                        })
                    }
                    _ => {}
                }
            }
        }

        if indicator.is_some() {
            return indicator;
        }

        if let UiState::ConfiguringAction(configured_action) = ui_state {
            match configured_action {
                ConfiguredAction::Attack {
                    attack,
                    target,
                    selected_enhancements,
                    ..
                } => {
                    let active_char = &self.characters[&self.active_character_id];

                    let mut obstructed_line_of_sight = false;

                    let (range, reach) = match target.or(self.hovered_character) {
                        Some(target) => {
                            let target_pos = self.characters[&target].position.get();

                            let (range, reach) = active_char.reaches_with_attack(
                                attack.hand,
                                target_pos,
                                selected_enhancements.iter().map(|e| e.effect),
                            );

                            obstructed_line_of_sight = self
                                .pathfind_grid
                                .obstructed_line_of_sight(active_char.pos(), target_pos);

                            (range, reach)
                        }
                        None => {
                            let range = active_char.weapon(attack.hand).unwrap().range.into_range();

                            let hovered_pos = mouse_grid_pos;

                            let reach = if within_range_squared(
                                range.squared(),
                                active_char.pos(),
                                hovered_pos,
                            ) {
                                ActionReach::Yes
                            } else {
                                ActionReach::No
                            };
                            (range, reach)
                        }
                    };

                    let indicator = match (reach, obstructed_line_of_sight) {
                        (ActionReach::No, _) => RangeIndicatorType::CannotReach,
                        (_, true) => RangeIndicatorType::ObstructedLineOfSight,
                        (ActionReach::Yes, _) => RangeIndicatorType::ActionTargetRange,
                        (ActionReach::YesButDisadvantage(..), _) => {
                            RangeIndicatorType::CanReachButDisadvantage
                        }
                    };

                    Some((
                        self.active_character_id,
                        range,
                        indicator,
                        Some(TargetAcquisition::Enemies),
                    ))
                }
                ConfiguredAction::UseAbility {
                    ability,
                    selected_enhancements,
                    target,
                    ..
                } => {
                    let target_point: Option<TargetPoint> = match target {
                        ActionTarget::Character(target_char_id, _movement) => {
                            Some(TargetPoint::Char(&self.characters[target_char_id]))
                        }
                        ActionTarget::Position(pos) => Some(TargetPoint::Pos(*pos)),
                        ActionTarget::Projectile(tl) => Some(TargetPoint::Pos(tl.destination)),
                        ActionTarget::Line(tl) => Some(TargetPoint::Pos(tl.destination)),
                        ActionTarget::None => {
                            let mut pos = None;
                            if let Some(hovered_id) = self.hovered_character {
                                if ability.targets_single_character() {
                                    pos = Some(TargetPoint::Char(&self.characters[&hovered_id]))
                                }
                            }
                            pos
                        }
                    };

                    let active_char = &self.characters[&self.active_character_id];

                    if let Some(point) = target_point {
                        let indicator = if active_char.reaches_with_ability(
                            ability,
                            selected_enhancements,
                            point,
                        ) {
                            RangeIndicatorType::ActionTargetRange
                        } else {
                            RangeIndicatorType::CannotReach
                        };
                        Some((
                            self.active_character_id,
                            ability.target.range(selected_enhancements).unwrap(),
                            indicator,
                            ability.target.acquisition(),
                        ))
                    } else {
                        let is_line_or_projectile = matches!(
                            ability.target,
                            AbilityTarget::Line { .. } | AbilityTarget::Projectile { .. }
                        );

                        if is_line_or_projectile {
                            // When aiming a line, there's no concept of "selecting a destination that is out of range", since the line clamps to the max range
                            Some((
                                self.active_character_id,
                                ability.target.range(selected_enhancements).unwrap(),
                                RangeIndicatorType::ActionTargetRange,
                                ability.target.acquisition(),
                            ))
                        } else if ability.requires_target() {
                            let range = ability.target.range(selected_enhancements).unwrap();
                            let indicator = if within_range_squared(
                                range.squared(),
                                active_char.pos(),
                                mouse_grid_pos,
                            ) {
                                RangeIndicatorType::ActionTargetRange
                            } else {
                                RangeIndicatorType::CannotReach
                            };
                            Some((
                                self.active_character_id,
                                ability.target.range(selected_enhancements).unwrap(),
                                indicator,
                                ability.target.acquisition(),
                            ))
                        } else {
                            let radius = ability.target.radius(selected_enhancements);
                            let range = ability.target.range(selected_enhancements);
                            radius.or(range).map(|range| {
                                (
                                    self.active_character_id,
                                    range,
                                    RangeIndicatorType::ActionTargetRange,
                                    ability.target.acquisition(),
                                )
                            })
                        }
                    }
                }
                _ => None,
            }
        } else {
            // Not configuring action
            None
        }
    }

    fn draw_invalid_target_marker(&self, grid_pos: Position) {
        self.fill_cell(grid_pos, Color::new(1.0, 0.0, 0.0, 0.3), 4.0);
        let (x, y) = self.grid_pos_to_screen(grid_pos);
        draw_cross(
            x,
            y,
            self.cell_w(),
            self.cell_w(),
            RED,
            2.0,
            self.cell_w() * 0.15,
        );
    }

    fn _draw_character_label(
        &self,
        character: &Character,
        detailed: bool,
        player_selected_char_reserved_and_hovered_ap: (i32, i32),
        reactor_id: Option<CharacterId>,
    ) {
        let mut ap_lost_animation = None;
        for animation in &self.character_animations {
            if animation.character_id == character.id() {
                match animation.kind {
                    CharacterAnimationKind::ApLost { amount } => {
                        ap_lost_animation = Some((animation, amount))
                    }
                    CharacterAnimationKind::HideLabel => return,
                    _ => {}
                }
            }
        }

        let discrete_healthbar = !detailed;
        let draw_action_points = (character.player_controlled()
            && !character.has_taken_a_turn_this_round.get())
            || self.active_character_id == character.id()
            || reactor_id == Some(character.id())
            || self.hovered_character.or(self.hovered_character_portrait) == Some(character.id())
            || ap_lost_animation.is_some();

        let (x, y) = self.character_screen_pos(character);
        let sprite_h = character_sprite_height(character.sprite);
        let texture_h = 32.0;

        let y = y - self.cell_w() * 2.5;
        let y = (y + (texture_h - sprite_h as f32) / texture_h * self.rect_w as f32).round();

        let margin = 2.0;
        let health_w = (self.cell_w() * CELLS_PER_ENTITY as f32 - 10.0).min(90.0);
        let mut health_h = 10.0;
        let health_x = x + ((self.cell_w() - health_w) * 0.5).round();
        let mut health_y = y - health_h;

        if discrete_healthbar {
            health_h -= 6.0;
            health_y += 6.0;
        }

        let font_size = 12;
        let header = &character.name;
        let text_dimensions = measure_text(&header, Some(&self.big_font), font_size, 1.0);
        let text_pad = 2.0;
        let box_w = text_dimensions.width + text_pad * 2.0;
        let status_w = 20.0; // 10.0
        let box_h = text_dimensions.height + text_pad * 2.0;

        let condition_infos = character.condition_infos();

        let box_x = x - (box_w - self.cell_w()) / 2.0;
        let mut box_y = y - health_h - margin - box_h;

        if draw_action_points {
            let ap_row_y = box_y + 6.0;
            box_y -= 10.0;
            let mut action_points_row = ActionPointsRow::new(
                (10.0, 10.0),
                0.2,
                Style {
                    bg_color: Some(Color::new(0.0, 0.0, 0.0, 0.7)),
                    ..Default::default()
                },
            );

            if character.id() == reactor_id.unwrap_or(self.active_character_id) {
                action_points_row.reserved_and_hovered_ap =
                    player_selected_char_reserved_and_hovered_ap;
            }

            if let Some((animation, amount)) = ap_lost_animation {
                action_points_row.animate_lost(
                    amount,
                    animation.duration - animation.remaining_duration,
                    animation.duration,
                );
            }
            action_points_row.padding = 1.0;
            action_points_row.current_ap = character.action_points.current();
            action_points_row.draw(
                x - (action_points_row.size().0 - self.cell_w()) / 2.0,
                ap_row_y,
            );
        }

        let mut status_y;

        if self.active_character_id == character.id()
        /*detailed*/
        {
            draw_rectangle(box_x, box_y, box_w, box_h, Color::new(0.0, 0.0, 0.0, 0.7));

            draw_text_crisp(
                &header,
                box_x + text_pad,
                box_y + text_pad + text_dimensions.offset_y,
                TextParams {
                    font: Some(&self.big_font),
                    font_size,
                    color: COL_BRIGHT,
                    ..Default::default()
                },
            );

            status_y = box_y - -1.0 - status_w;
        } else {
            status_y = health_y - 1.0 - status_w;

            if draw_action_points {
                status_y -= 10.0;
            }
        }

        if !condition_infos.is_empty() {
            let mut status_x =
                box_x + box_w / 2.0 - (condition_infos.len() as f32 * status_w) / 2.0;
            for info in condition_infos {
                let texture = info.condition.status_id();
                //let status_bg = BLACK;
                let status_bg = Color::new(0.0, 0.0, 0.0, 0.6);
                draw_rectangle(status_x, status_y, status_w, status_w, status_bg);
                draw_status_icon(texture, status_x, status_y, Some((status_w, status_w)));
                draw_rectangle_lines2(status_x, status_y, status_w, status_w, 1.0, GRAY);
                /*
                if let Some(stacks) = info.stacks {
                    draw_text_rounded(
                        &stacks.to_string(),
                        status_x + 1.0,
                        status_y + status_w - 1.0,
                        TextParams {
                            font: Some(&self.simple_font),
                            font_size: 12,
                            color: WHITE,
                            ..Default::default()
                        },
                    );
                }
                 */
                status_x += status_w;
            }
        }

        let mut healthbar_bg = BLACK;
        healthbar_bg.3 = 0.5;

        draw_rectangle(health_x, health_y, health_w, health_h, healthbar_bg);

        let current_health_w = health_w * character.health.ratio();
        draw_rectangle(health_x, health_y, current_health_w, health_h, COL_RED);
        if !discrete_healthbar {
            // Just some very subtle highlight
            draw_rectangle(
                health_x + 2.0,
                health_y + 2.0,
                current_health_w - 4.0,
                health_h * 0.2,
                COL_RED_BRIGHT,
            );
        }

        let uses_mana = character.mana.max() > 0;
        let uses_stamina = character.stamina.max() > 0 && character.player_controlled();
        if !discrete_healthbar && (uses_mana || uses_stamina) {
            let bar_h = 3.0;
            let total_h = if uses_mana && uses_stamina {
                bar_h * 2.0 + 3.0
            } else {
                bar_h + 2.0
            };
            let mut bar_y = health_y + health_h;
            draw_rectangle(health_x, bar_y, health_w, total_h, healthbar_bg);
            bar_y += 1.0;
            if uses_stamina {
                let current_stamina_w = (health_w - 2.0) * character.stamina.ratio();
                draw_rectangle(health_x + 1.0, bar_y, current_stamina_w, bar_h, COL_GREEN_2);
                bar_y += bar_h + 1.0;
            }
            if uses_mana {
                let current_mana_w = (health_w - 2.0) * character.mana.ratio();
                draw_rectangle(health_x + 1.0, bar_y, current_mana_w, bar_h, COL_BLUE);
            }
        }

        if let Some(preview) = self.target_effect_previews.get(&character.id()) {
            let damage = preview.prediction.damage;
            if let Some(damage) = damage {
                assert!(damage.min <= damage.max, "Invalid interval: {:?}", damage);
            }
            let effective_min = damage
                .map(|dmg| dmg.min.min(character.health.current()))
                .unwrap_or(0);
            let effective_max = damage
                .map(|dmg| dmg.max.min(character.health.current()))
                .unwrap_or(0);
            let guaranteed_damage_w =
                (health_w) * (effective_min as f32 / character.health.max() as f32);
            let extra_h = 2.0;
            draw_rectangle(
                health_x + current_health_w - guaranteed_damage_w,
                health_y - extra_h / 2.0,
                guaranteed_damage_w,
                health_h + extra_h,
                GRAY,
            );
            let potential_damage_w =
                (health_w) * (effective_max - effective_min) as f32 / character.health.max() as f32;
            let mut potential_color = ORANGE;
            potential_color.3 = oscillate(1.3, 0.5, 1.0);
            draw_rectangle(
                health_x + current_health_w - guaranteed_damage_w - potential_damage_w,
                health_y - extra_h / 2.0,
                potential_damage_w,
                health_h + extra_h,
                potential_color,
            );
            draw_rectangle_lines2(
                health_x + current_health_w - guaranteed_damage_w - potential_damage_w,
                health_y - extra_h / 2.0,
                potential_damage_w + guaranteed_damage_w,
                health_h + extra_h,
                1.0,
                WHITE,
            );

            let header = if let Some(damage) = damage {
                let icon = damage.dmg_type.font_icon();
                if damage.max > damage.min {
                    format!("|{}|{}-{}", icon, damage.min, damage.max)
                } else {
                    format!("|{}|{}", icon, damage.min)
                }
            } else if preview.prediction.is_buff {
                "|<heart>|".to_string()
            } else {
                // This is an optimistic guess. If not damage and not buff, it is (probably?) a debuff.
                "|<sword>|".to_string()
            };

            let mut headers = vec![header];

            let x0 = health_x + health_w / 2.0;
            let y0 = health_y + health_h + 2.0;

            if let Some(crit_miss_chance) = preview.prediction.crit_miss_chance {
                let crit_perc = crit_miss_chance.crit_percentage();
                if crit_perc > 0 {
                    headers.push(format!("{}% |<faded>crit|", crit_perc));
                }

                let miss_perc = crit_miss_chance.miss_percentage();
                if miss_perc > 0 {
                    headers.push(format!("{}% |<faded>miss|", miss_perc));
                }
            }

            draw_prediction((x0, y0), &headers, &preview.prediction.details);
        }

        for animation in &self.character_animations {
            if let CharacterAnimationKind::HealthLost { previous } = animation.kind {
                if animation.character_id == character.id() {
                    let mut lost_health_w = (health_w)
                        * ((previous as f32 - character.health.current() as f32)
                            / character.health.max() as f32);

                    let ratio = animation.remaining_duration_ratio();
                    let animated_ratio = 0.3;
                    if ratio < animated_ratio {
                        lost_health_w *= ratio / animated_ratio;
                    }
                    let extra_h = 2.0;
                    let rect = Rect::new(
                        health_x + current_health_w,
                        health_y - extra_h / 2.0,
                        lost_health_w,
                        health_h + extra_h,
                    );
                    draw_rectangle(rect.x, rect.y, rect.w, rect.h, ORANGE);
                    draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, 1.0, WHITE);
                }
            }
        }

        if !discrete_healthbar {
            draw_rectangle_lines2(health_x, health_y, health_w, health_h, 1.0, LIGHTGRAY);

            //let health_text = format!("{}/{}", character.health.current(), character.health.max());
            let health_text = format!("{}", character.health.current());
            let health_text_font_size = 12;
            let health_text_font = Some(&self.big_font);
            let text_dim = measure_text(&health_text, health_text_font, health_text_font_size, 1.0);
            let text_x = health_x + health_w / 2.0 - text_dim.width / 2.0;
            let text_y = health_y + health_h / 2.0 - text_dim.height / 2.0 + text_dim.offset_y;
            draw_text_crisp(
                &health_text,
                text_x + 1.0,
                text_y + 1.0,
                TextParams {
                    font: health_text_font,
                    font_size: health_text_font_size,
                    color: BLACK,
                    ..Default::default()
                },
            );
            draw_text_crisp(
                &health_text,
                text_x,
                text_y,
                TextParams {
                    font: health_text_font,
                    font_size: health_text_font_size,
                    color: WHITE,
                    ..Default::default()
                },
            );

            let mut armor = character.protection_from_armor();
            if armor > 0 {
                let mut armor_color = TinyFontColor::Black;
                if let Some(preview) = self.target_effect_previews.get(&character.id()) {
                    if let Some(effective_armor) = preview.prediction.effective_armor_value {
                        if effective_armor < armor {
                            armor_color = TinyFontColor::Red;
                        }
                        armor = effective_armor;
                    }
                }

                let armor_str = format!("{}", armor);
                let pad = 2.0;
                let armor_x = health_x + health_w + 2.0 + pad;
                let tiny_font_size = (5.0, 7.0);

                let shield_text = "|<shield>|";
                let dim = measure_text_with_font_tags(
                    shield_text,
                    health_text_font,
                    health_text_font_size,
                    1.0,
                );
                draw_text_with_font_tags(
                    shield_text,
                    armor_x + tiny_font_size.0 / 2.0 - dim.width / 2.0,
                    text_y + 1.0,
                    TextParams {
                        font: health_text_font,
                        font_size: health_text_font_size,
                        ..Default::default()
                    },
                    true,
                );
                draw_tiny_font(&armor_str, armor_x, text_y, armor_color);
            }
        }
    }

    fn draw_active_character_highlight(&self, character: &Character) {
        let (x, y) = self.character_screen_pos(character);
        let margin = 3.0;
        let cell_w = self.cell_w();
        let rect = Rect::new(
            x - cell_w + margin,
            y - cell_w + margin,
            self.rect_w as f32 - margin * 2.0,
            self.rect_w as f32 - margin * 2.0,
        );
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, ACTIVE_CHARACTER_COLOR);
        let thickness = (cell_w * 0.07).ceil();
        self.draw_rounded_rect_highlight(rect, thickness, WHITE.with_alpha(0.6));
    }

    fn draw_character_occupation_highlight(&self, character: &Character) {
        let (x, y) = self.character_screen_pos(character);
        let bg_color;
        let border_color;
        let margin;

        if character.player_controlled() {
            bg_color = COL_GREEN_0.with_alpha(0.2);
            border_color = COL_GREEN_2.with_alpha(0.8);
        } else {
            bg_color = CELL_OCCUPIED_COLOR;
            border_color = BORDER_OCCUPIED_COLOR;
        }
        margin = self.cell_w() * 0.1;

        let rect = Rect::new(
            x - self.cell_w() + margin,
            y - self.cell_w() + margin,
            self.rect_w as f32 - margin * 2.0,
            self.rect_w as f32 - margin * 2.0,
        );
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, bg_color);

        // Draw diagonals
        let margin = margin + self.cell_w() * 0.06;
        let x0 = x - self.cell_w() + margin;
        let y0 = y - self.cell_w() + margin;
        let n = 4;
        let w = (self.rect_w as f32) - margin * 2.0;
        let thickness = self.cell_w() / 7.0;
        let draw_diagonal = |from: (i32, i32), to: (i32, i32)| {
            draw_line(
                (x0 + w * (from.0 as f32 / n as f32)).round(),
                (y0 + w * (from.1 as f32 / n as f32)).round(),
                (x0 + w * (to.0 as f32 / n as f32)).round(),
                (y0 + w * (to.1 as f32 / n as f32)).round(),
                thickness,
                Color::new(1.0, 1.0, 1.0, 0.3),
            );
        };
        for i in 0..n {
            let from = (i, 0);
            let to = (0, i);
            draw_diagonal(from, to);
        }
        for i in 0..n {
            let from = (n, i);
            let to = (i, n);
            draw_diagonal(from, to);
        }
        let thickness = (self.cell_w() * 0.07).ceil();
        self.draw_rounded_rect_highlight(rect, thickness, border_color);
    }

    fn draw_rounded_rect_highlight(&self, rect: Rect, thickness: f32, color: Color) {
        let corner = self.cell_w() * 0.15;
        let draw = |x0, y0, x1, y1| {
            draw_line(x0, y0, x1, y1, thickness, color);
        };
        let left = rect.left();
        let right = rect.right();
        let top = rect.top();
        let bot = rect.bottom();

        draw(left + corner, top, right - corner, top);
        draw(right - corner, top, right, top + corner);
        draw(right, top + corner, right, bot - corner);
        draw(right - corner, bot, right, bot - corner);
        draw(left + corner, bot, right - corner, bot);
        draw(left, bot - corner, left + corner, bot);
        draw(left, top + corner, left, bot - corner);
        draw(left, top + corner, left + corner, top);
    }

    fn draw_circular_character_highlight(
        &self,
        character_id: CharacterId,
        mut color: Color,
        initial_animation_t: Option<f32>,
    ) {
        let (x, y) = self.character_screen_pos(&self.characters[&character_id]);
        let x = x + self.cell_w() / 2.0;
        let y = y + self.cell_w() / 2.0;

        let thickness = self.cell_w() * 0.2;

        let mut draw_regular = 1.0;

        let expand_duration = 0.3;
        let end_duration = 1.0 - expand_duration;

        if let Some(animation_t) = initial_animation_t {
            let mut r = self.cell_w() as f32 * 0.6;
            let mut initial_color = color;
            if animation_t < expand_duration {
                r *= animation_t / expand_duration;
                draw_regular = 0.0;
            } else {
                let alpha_factor = 1.0 - (animation_t - expand_duration) / end_duration;
                initial_color.3 *= alpha_factor;
                draw_regular = (animation_t - expand_duration) / end_duration;
            }

            draw_circle_lines(x, y, r, thickness * 1.8, initial_color);
        }

        if draw_regular > 0.0 {
            let r = self.cell_w() * oscillate_plateau(0.2, 0.0, 0.1, 0.5, 0.6);
            let alpha_factor = draw_regular * oscillate(1.0, 0.5, 1.0);
            color.3 *= alpha_factor;

            draw_circle_lines(x, y, r, thickness, color);
        }
    }

    fn draw_hovered_neutral_outline(&self, hovered_char: &Character) {
        self.draw_cornered_outline(
            self.grid_pos_to_screen(hovered_char.pos()),
            HOVER_NEUTRAL_COLOR,
            2.0,
            0.1,
            false,
        );
    }

    fn draw_cornered_outline(
        &self,
        screen_pos: (f32, f32),
        color: Color,
        mut margin: f32,
        thickness_cell_w: f32,
        animated: bool,
    ) {
        let cell_w = self.cell_w();
        let len = cell_w * 0.7;

        let game_time = get_time();

        if animated && game_time - game_time.floor() < 0.5 {
            margin -= 2.0
        };

        let thickness = cell_w * thickness_cell_w;

        draw_cornered_rectangle_lines(
            screen_pos.0 - cell_w + margin,
            screen_pos.1 - cell_w + margin,
            self.rect_w as f32 - margin * 2.0,
            self.rect_w as f32 - margin * 2.0,
            thickness,
            color,
            len,
        );
    }

    fn update_particle_emitter(
        &self,
        pos: &EffectPosition,
        game_elapsed: f32,
        emitter_elapsed_ratio: f32,
        particle_emitter: &ParticleEmitter,
    ) {
        let grid_pos = pos.resolve(emitter_elapsed_ratio);

        let velocity: (f32, f32) = match pos {
            EffectPosition::StraightProjectile { from, to } => {
                let speed = 1.5;
                //dbg!((from, to));
                (Vec2::from(*to) - Vec2::from(*from)).clamp_length(speed, speed)
            }
            EffectPosition::At(..) => Vec2::ZERO,
            unhandled => todo!("particle emitter velocity, unhandled: {:?}", unhandled),
        }
        .into();

        let mut t_emission = particle_emitter.time_until_next_emission.get();
        t_emission -= game_elapsed;

        while t_emission <= 0.0 {
            self.spawn_particle(grid_pos, velocity, &particle_emitter);
            t_emission += self
                .rng
                .borrow_mut()
                .random_range(particle_emitter.emission_interval.clone());
        }
        particle_emitter.time_until_next_emission.set(t_emission);
    }

    fn spawn_particle(
        &self,
        mut grid_pos: (f32, f32),
        mut velocity: (f32, f32),
        particle_emitter: &ParticleEmitter,
    ) {
        let mut rng = self.rng.borrow_mut();

        let mut duration = rng.random_range(0.6..1.3);

        let mut gravity = 0.0;

        let particle_kind = match particle_emitter.kind {
            ParticleEmitterKind::CircleTest => ParticleKind::Geometry {
                color: DARKGRAY, //COL_RED_BRIGHTER.with_alpha(rng.random_range(0.4..0.7)),
                alpha_change: rng.random_range(-1.6..-0.7),
                luma_change: -0.8,
                radius: rng.random_range(8.0..11.0),
                radius_change: -rng.random_range(20.0..35.0),
                shape: ParticleShape::Circle,
            },
            ParticleEmitterKind::SpawnFromGround => {
                grid_pos.0 += rng.random_range(-0.4..0.4);
                velocity.0 += rng.random_range(-10.0..10.0);
                velocity.1 -= rng.random_range(5.0..10.0);
                gravity = 50.0;

                ParticleKind::Geometry {
                    color: BLACK,
                    alpha_change: -rng.random_range(2.0..3.0),
                    luma_change: 0.0,
                    radius: rng.random_range(4.0..5.0),
                    radius_change: 0.0,
                    shape: ParticleShape::Circle,
                }
            }
            ParticleEmitterKind::CastingAbility { color, shape } => {
                velocity.1 -= rng.random_range(1.5..2.0);
                duration = rng.random_range(1.0..1.5);
                grid_pos.0 += rng.random_range(-1.3..1.3);
                grid_pos.1 -= rng.random_range(0.5..1.2);
                ParticleKind::Geometry {
                    color: color.with_alpha(rng.random_range(0.8..1.0)),
                    alpha_change: -rng.random_range(0.7..0.9),
                    luma_change: 0.0,
                    radius: rng.random_range(2.0..6.0),
                    radius_change: 0.0,
                    shape,
                }
            }
            ParticleEmitterKind::Flipbook {
                id, texture_alpha, ..
            } => {
                grid_pos.0 += rng.random_range(-0.3..0.3);
                grid_pos.1 += rng.random_range(-0.5..0.3);

                ParticleKind::FlipBook {
                    animation: FlipbookAnimation::of(id),
                    frame_duration: 0.1,
                    texture_alpha,
                }
            }
        };

        self.particles.borrow_mut().push(Particle {
            grid_pos,
            age: 0.0,
            duration,
            velocity,
            kind: particle_kind,
            gravity,
        });
    }

    fn update_particles(&self, elapsed: f32) {
        let mut particles = self.particles.borrow_mut();
        for p in particles.iter_mut() {
            p.update(elapsed);
        }
        particles.retain(|p| p.age <= p.duration);
    }

    fn draw_particles(&self) {
        let particles = self.particles.borrow();
        for p in particles.iter() {
            // In the cell centers
            let pos = (p.grid_pos.0 + 0.5, p.grid_pos.1 + 0.5);
            let screen_pos = self.grid_pos_f32_to_screen(pos);
            p.draw(screen_pos, self.cell_w());
        }
    }

    fn draw_effects(&self) {
        for effect in &self.effects {
            let t = effect.elapsed_duration_ratio();
            if t < 0.0 {
                continue;
            }

            match &effect.data.kind {
                EffectKind::Graphics(position, graphics) => {
                    let (x, y): (f32, f32) = position.resolve(t);
                    let x = self.grid_x_f32_to_screen(x);
                    let y = self.grid_y_f32_to_screen(y);

                    self.draw_effect_graphics(effect, graphics, x, y);
                }
                EffectKind::Line {
                    from,
                    to,
                    thickness,
                    end_thickness,
                    color,
                    extend_gradually,
                } => {
                    let from = (
                        self.grid_x_f32_to_screen(from.0 + 0.5),
                        self.grid_y_f32_to_screen(from.1 - 0.5),
                    );
                    let mut to = (
                        self.grid_x_f32_to_screen(to.0 + 0.5),
                        self.grid_y_f32_to_screen(to.1 - 0.5),
                    );

                    if *extend_gradually {
                        to = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                    }

                    let thickness = match end_thickness {
                        Some(end_thickness) => thickness + (end_thickness - thickness) * t,
                        None => *thickness,
                    };
                    draw_dashed_line(from, to, thickness, *color, 5.0, None, true);
                }
                EffectKind::BeamFx { id, from, to } => {
                    let from = (
                        self.grid_x_f32_to_screen(from.0 + 0.5),
                        self.grid_y_f32_to_screen(from.1 - 0.5),
                    );
                    let final_to = (
                        self.grid_x_f32_to_screen(to.0 + 0.5),
                        self.grid_y_f32_to_screen(to.1 - 0.5),
                    );
                    let texture_draw_size = self.default_entity_draw_size();

                    let to = (
                        from.0 + (final_to.0 - from.0) * t,
                        from.1 + (final_to.1 - from.1) * t,
                    );

                    draw_beam_fx(from, to, *id, texture_draw_size);
                }
            }
        }
    }

    fn draw_corpse(
        &self,
        t: f32,
        pos: (f32, f32),
        sprite: &CharacterSpriteId,
        weapon: &Option<EquipmentSpriteId>,
        shield: &Option<EquipmentSpriteId>,
        is_in_liquid: bool,
    ) {
        let cell_w = self.cell_w();
        let mut x = pos.0 - cell_w;
        let mut y = pos.1 - cell_w * 2.2;
        let remaining_ratio = 1.0 - t;
        let max_rotation = PI * 0.5;
        let mut params = DrawTextureParams {
            dest_size: Some(self.default_entity_draw_size().into()),
            ..Default::default()
        };
        let mut character_crop_factor = (1.0, 1.0);
        let mut character_offset = (0.0, 0.0);

        let fall = 0.05;
        if remaining_ratio > 1.0 - fall {
            x += random_range(-6.0..6.0);
            y += random_range(-7.0..3.0);

            // from 0 to 1
            let rotation_progress = (1.0 - remaining_ratio) / fall;
            params.rotation = max_rotation * rotation_progress;
        } else {
            params.rotation = max_rotation;

            let factor = remaining_ratio.min(0.6);
            // Corpse sinking down into the ground/water
            character_crop_factor = (factor, 1.0);
            character_offset = ((0.8 - factor) * self.rect_w as f32, 0.0);
        };

        if is_in_liquid {
            // corpse is rotated 90 degrees clockwise
            x += cell_w * 0.5;

            let water_depth_factor = 0.125;
            y += water_depth_factor * self.rect_w as f32;
        }

        params.pivot = Some((x + cell_w * 1.5, y + cell_w * 2.0).into());

        let mut character_params = params.clone();

        character_params.source = Some(Rect::new(
            0.0,
            0.0,
            32.0 * character_crop_factor.0,
            32.0 * character_crop_factor.1,
        ));
        character_params.dest_size.as_mut().unwrap().x *= character_crop_factor.0;
        character_params.dest_size.as_mut().unwrap().y *= character_crop_factor.1;

        draw_character_sprite(
            (x + character_offset.0, y + character_offset.1),
            *sprite,
            SpriteVariant::Idle,
            SpriteHighlight::Regular,
            character_params,
            WHITE,
        );

        /*
        draw_texture_ex(
            &self.equipment_sprites[&sprite].regular,
            x + character_offset.0,
            y + character_offset.1,
            WHITE,
            character_params,
        );
         */

        if let Some(sprite) = weapon {
            draw_texture_ex(
                &self.equipment_sprites[&sprite].regular,
                x,
                y + cell_w,
                WHITE,
                DrawTextureParams {
                    rotation: 0.2 * PI,
                    ..params
                },
            );
        }

        if let Some(sprite) = shield {
            draw_texture_ex(
                &self.equipment_sprites[&sprite].regular,
                x,
                y + cell_w,
                WHITE,
                params,
            );
        }
    }

    fn draw_overhead_question_mark(&self, reactor: &Character) {
        self.draw_speech_bubble("?", reactor.id(), 0.0, 1.0);
    }

    fn draw_engagement_line(
        &self,
        engager: (f32, f32),
        target: (f32, f32),
        is_player_engaging: bool,
    ) {
        let color = if is_player_engaging {
            Color::new(0.1, 0.6, 0.1, 0.4)
        } else {
            Color::new(0.9, 0.1, 0.2, 0.4)
        };
        //let depth = None;
        let depth = Some((Color::new(0.0, 0.0, 0.0, 0.5), 2.0));

        let segment_len = 5.0;
        draw_dashed_line(
            (
                engager.0 + self.cell_w() / 2.0,
                engager.1 + self.cell_w() / 2.0,
            ),
            (
                target.0 + self.cell_w() / 2.0,
                target.1 + self.cell_w() / 2.0,
            ),
            7.0,
            color,
            segment_len,
            depth,
            true,
        );
    }

    fn draw_crosshair_for_valid_player_target(
        &self,
        actor_pos: Position,
        hovered_char: &Character,
        can_reach: bool,
    ) {
        self.draw_target_crosshair(
            actor_pos,
            hovered_char.pos(),
            true,
            HOVER_PLAYERS_TARGET_CROSSHAIR_COLOR,
            CROSSHAIR_ARROW_THIN,
            can_reach,
        );
    }

    fn draw_target_crosshair(
        &self,
        actor_pos: Position,
        target_pos: Position,
        is_targetting_character: bool,
        crosshair_color: Color,
        thickness: f32,
        animated: bool,
    ) {
        let actor_x = self.grid_x_to_screen(actor_pos.0) + self.cell_w() / 2.0;
        let actor_y = self.grid_y_to_screen(actor_pos.1) - self.cell_w() / 2.0;
        let target_x = self.grid_x_to_screen(target_pos.0) + self.cell_w() / 2.0;

        let target_y = if is_targetting_character {
            // show the crosshair closer to the target's chest rather than at their feet
            self.grid_y_to_screen(target_pos.1) - self.cell_w() / 2.0
        } else {
            self.grid_y_to_screen(target_pos.1) + self.cell_w() / 2.0
        };

        let depth = 2.0;

        let actor_vec = Vec2::new(actor_x, actor_y);
        let target_vec = Vec2::new(target_x, target_y);

        draw_dashed_line_ex(
            actor_vec
                .move_towards(target_vec, self.cell_w() / 2.0)
                .into(),
            target_vec
                .move_towards(actor_vec, self.cell_w() / 2.0)
                .into(),
            thickness,
            crosshair_color,
            10.0,
            Some((Color::new(0.0, 0.0, 0.0, 0.5), depth)),
            animated,
        );

        let crosshair_rotation = if animated {
            oscillate_loop(1.0, 0.0, PI * 2.0)
        } else {
            0.0
        };
        draw_rectangle_lines_ex(
            target_x,
            target_y,
            self.cell_w() / 2.0,
            self.cell_w() / 2.0,
            4.0,
            DrawRectangleParams {
                color: crosshair_color,
                rotation: crosshair_rotation,
                offset: (0.5, 0.5).into(),
                ..Default::default()
            },
        );
    }

    fn draw_movement_path_background(&self, character_id: CharacterId) {
        let character = &self.characters[&character_id];
        let animated_limit = (get_time() - self.movement_path_time_before_draw) as f32 * 300.0;

        let range = character.remaining_movement.get().min(animated_limit);
        let extended_range = character.movement_range().min(animated_limit);

        let range_ceil = extended_range.ceil() as i32;
        let origin = character.pos();

        let routes = self.routes(character.id());

        let mut inner: HashSet<Position> = Default::default();
        let mut outer: HashSet<Position> = Default::default();

        let x_range = (origin.0 - range_ceil).max(0)
            ..=(origin.0 + range_ceil).min(self.grid_dimensions.0 as i32 - 1);
        let y_range = (origin.1 - range_ceil).max(0)
            ..=(origin.1 + range_ceil).min(self.grid_dimensions.1 as i32 - 1);

        let before = get_time();
        for x in x_range.clone() {
            for y in y_range.clone() {
                if let Some(route) = routes.get(&(x, y)) {
                    if route.distance_from_start < extended_range {
                        for x0 in x - 1..=x + 1 {
                            for y0 in y - 1..=y + 1 {
                                outer.insert((x0, y0));
                            }
                        }
                    }
                    if route.distance_from_start < range {
                        for x0 in x - 1..=x + 1 {
                            for y0 in y - 1..=y + 1 {
                                inner.insert((x0, y0));
                            }
                        }
                    }
                }
            }
        }
        //dbg!(get_time() - before, range_ceil);

        for x in x_range.clone() {
            for y in y_range.clone() {
                let is_within_inner = inner.contains(&(x, y));

                if outer.contains(&(x, y)) {
                    if !is_within_inner {
                        self.fill_cell((x, y), Color::new(0.6, 0.6, 0.9, 0.1), 0.0);
                    }
                    // Hack: since high-ground can have low-ground as a direct north neighbor,
                    // if both positions are reachable (via completely different routes), clarify with
                    // a border that they are not adjacement, movement-wise.
                    let lower_ground_to_north = self.pathfind_grid.elevation((x, y)).is_some()
                        && self.pathfind_grid.elevation((x, y - 1)).is_none();

                    let left = !outer.contains(&(x - 1, y));
                    let right = !outer.contains(&(x + 1, y));
                    let top = !outer.contains(&(x, y - 1)) || lower_ground_to_north;
                    let bot = !outer.contains(&(x, y + 1));
                    self.draw_borders(
                        (x, y),
                        left,
                        right,
                        top,
                        bot,
                        0.06,
                        MOVE_RANGE_EXTENDED_COLOR,
                        DrawBorder::Line,
                        0.0,
                    );

                    self.draw_borders(
                        (x, y),
                        left,
                        right,
                        top,
                        bot,
                        0.12,
                        MOVE_RANGE_EXTENDED_COLOR.with_alpha(0.3),
                        DrawBorder::Line,
                        0.0,
                    );
                }

                if is_within_inner {
                    self.fill_cell((x, y), Color::new(0.2, 0.7, 0.3, 0.3), 0.0);

                    self.draw_borders(
                        (x, y),
                        !inner.contains(&(x - 1, y)),
                        !inner.contains(&(x + 1, y)),
                        !inner.contains(&(x, y - 1)),
                        !inner.contains(&(x, y + 1)),
                        0.06,
                        MOVE_RANGE_COLOR,
                        DrawBorder::Line,
                        3.0,
                    );
                }
            }
        }
    }

    fn debug_draw_high_ground(&self) {
        if false {
            let (w, h) = self.pathfind_grid.dimensions();
            for y in 0..(h - 1) as i32 {
                for x in 0..(w - 1) as i32 {
                    if self.pathfind_grid.elevation((x, y)).is_some() {
                        self.fill_cell((x, y), MAGENTA.with_alpha(0.3), 1.0);
                    }
                    if self.pathfind_grid.is_staircase((x, y)) {
                        self.fill_cell((x, y), SKYBLUE.with_alpha(0.3), 1.0);
                    }
                }
            }
        }
    }

    fn draw_occupation(&self, filter: OccupationFilter) {
        let matching = |x, y| {
            let occupation = self.pathfind_grid.occupation(&(x, y));
            let elevation = self.pathfind_grid.elevation((x, y));
            if elevation.is_some() {
                // TODO
                return true;
            }
            match filter {
                OccupationFilter::TallTerrain => {
                    matches!(
                        occupation,
                        Some(Occupation::Terrain(TerrainId::StoneWall(..)))
                    )
                }
                OccupationFilter::Terrain => matches!(occupation, Some(Occupation::Terrain(..))),
                /*
                OccupationFilter::CharactersExcept(ch_id) => {
                    matches!(occupation, Some(Occupation::Character(other_id)) if ch_id != other_id)
                }
                OccupationFilter::Any => occupation.is_some(),
                 */
            }
        };

        let (w, h) = self.pathfind_grid.dimensions();
        for y in 0..(h - 1) as i32 {
            for x in 0..(w - 1) as i32 {
                if matching(x, y) {
                    self.draw_borders(
                        (x, y),
                        !matching(x - 1, y),
                        !matching(x + 1, y),
                        !matching(x, y - 1),
                        !matching(x, y + 1),
                        0.05,
                        BORDER_OCCUPIED_COLOR,
                        DrawBorder::Line,
                        0.0,
                    );
                }
                /*
                self.draw_borders(
                    (x, y),
                    false,
                    matching(x, y) != matching(x + 1, y),
                    false,
                    matching(x, y) != matching(x, y + 1),
                    0.05,
                    BORDER_OCCUPIED_COLOR,
                    DrawBorder::Line,
                    0.0,
                );
                 */
            }
        }
    }

    fn is_within_grid(&self, pos: Position) -> bool {
        (0..self.grid_dimensions.0 as i32).contains(&pos.0)
            && (0..self.grid_dimensions.1 as i32).contains(&pos.1)
    }

    fn draw_player_movement_path(
        &self,
        path: &[PathNode],
        opportunity_attackers: &mut Vec<CharacterId>,
    ) -> (String, (i32, i32)) {
        let mover = self.characters.get(&self.active_character_id).unwrap();
        let mut ap_cost = 0;
        if mover.remaining_movement.get() < path[0].distance_from_start {
            ap_cost += 1;
        }
        let mut movement_path = vec![];

        for w in path.windows(2) {
            let mut threatened_cell = false;
            for other_char in self.characters.values() {
                if can_opportunity_attack_mover(mover, w[0].position, w[1].position, other_char) {
                    opportunity_attackers.push(other_char.id());
                    threatened_cell = true;
                }
            }

            let mut ap_breakpoint = None;
            if mover.cost_to_move(w[1].distance_from_start) > ap_cost {
                // The "breakpoint" is on the very last cell of the previous AP cost.
                // It shows the player "This is how far you can move for this AP cost"
                ap_breakpoint = Some(ap_cost);
                ap_cost += 1;
            }

            movement_path.push((&w[0], threatened_cell, ap_breakpoint));
        }

        movement_path.push((path.last().unwrap(), false, None));

        self.draw_movement_path_with_arrow(
            movement_path
                .iter()
                .map(
                    |(node, threatened_cell, ap_cost_breakpoint)| MovementPathNode {
                        pos: node.position,
                        difficult_terrain: node.surface.is_some(),
                        dangerous: *threatened_cell || node.surface == Some(Surface::Spikes),
                        ap_cost_breakpoint: *ap_cost_breakpoint,
                    },
                ),
            HOVER_MOVEMENT_ARROW_COLOR,
        );

        //let distance = path.last().unwrap().distance_from_start;
        let destination = path.last().unwrap().position;
        let (x, y) = (
            self.grid_x_to_screen(destination.0),
            self.grid_y_to_screen(destination.1),
        );

        self.draw_cornered_outline((x, y), Color::new(0.9, 0.9, 0.9, 0.9), 2.0, 0.1, true);

        let penultimate = path[path.len() - 2].position;
        let will_be_facing_east = if destination.0 == penultimate.0 {
            mover.is_facing_east()
        } else {
            destination.0 > penultimate.0
        };

        let sprite_offset = self.character_sprite_offset();
        draw_character_sprite(
            (x + sprite_offset.0, y + sprite_offset.1),
            mover.sprite,
            SpriteVariant::Idle,
            SpriteHighlight::Bright,
            DrawTextureParams {
                dest_size: Some(self.default_entity_draw_size().into()),
                flip_x: will_be_facing_east,
                ..Default::default()
            },
            WHITE.with_alpha(oscillate(2.0, 0.3, 0.6)),
        );

        let mut text = "|<confirm>| Move".to_string();

        if ap_cost > 0 {
            text.push_str(&format!("\n{} |<ap>| AP", ap_cost));
        }

        (text, destination)
    }

    fn draw_movement_path_with_arrow(
        &self,
        mut path: impl ExactSizeIterator<Item = MovementPathNode>,
        arrow_color: Color,
    ) {
        let mut a = path.next().expect("First cell in path");
        let mut b = path.next().expect("Second cell in path");
        let cell_w = self.cell_w();

        loop {
            let mut r = (self.cell_w() / 9.0).ceil();
            let mut circle_color = Color::new(1.0, 1.0, 1.0, 0.5);
            if a.dangerous {
                r = oscillate(0.5, r, r * 2.0);
            }
            if a.difficult_terrain {
                circle_color = Color::new(1.0, 0.4, 0.4, 0.8);
            }
            let snapped_pos = self.grid_pos_to_screen(a.pos);

            let x = snapped_pos.0 + cell_w / 2.0;
            let y = snapped_pos.1 + cell_w / 2.0;

            if let Some(ap) = a.ap_cost_breakpoint {
                circle_color = COL_GOLD;
                self.draw_cursor_text(CursorText::new(
                    format!("{}|<ap>|", ap),
                    (x, y),
                    //(snapped_pos.0 + cell_w / 2.0, snapped_pos.1),
                    CursorTextColor::Info,
                ));
            } else {
                draw_circle(x, y, r, circle_color);

                let outline_color = BLACK.with_alpha(0.6);
                draw_circle_lines(x, y, r, 1.0, outline_color);
            }

            if let Some(next) = path.next() {
                a = b;
                b = next;
            } else {
                break;
            }
        }

        let last_direction = (b.pos.0 - a.pos.0, b.pos.1 - a.pos.1);
        assert!(last_direction != (0, 0));

        let end = b;
        draw_arrow(
            (
                self.grid_x_to_screen(end.pos.0) + 2.0,
                self.grid_y_to_screen(end.pos.1) + 2.0,
            ),
            self.cell_w(),
            last_direction,
            Color::new(0.0, 0.0, 0.0, 0.5),
            4.0,
        );
        draw_arrow(
            (
                self.grid_x_to_screen(end.pos.0),
                self.grid_y_to_screen(end.pos.1),
            ),
            self.cell_w(),
            last_direction,
            arrow_color,
            4.0,
        );
    }

    fn draw_range_indicator(&self, origin: Position, range: Range, indicator: RangeIndicatorType) {
        let range_ceil = (f32::from(range)).ceil() as i32;
        let range_squared = range.squared() as i32;
        let draw_background = matches!(indicator, RangeIndicatorType::ActionTargetRange);
        let mut color = match indicator {
            RangeIndicatorType::ActionTargetRange => LIGHTGRAY,
            RangeIndicatorType::TargetAreaEffect { .. } => ORANGE,
            RangeIndicatorType::CanReachButDisadvantage => RANGE_INDICATOR_SEMI_BAD_COLOR,
            RangeIndicatorType::CannotReach => RANGE_INDICATOR_BAD_COLOR,
            RangeIndicatorType::ObstructedLineOfSight => RANGE_INDICATOR_BAD_COLOR,
        };
        let is_cell_within =
            |x: i32, y: i32| (x - origin.0).pow(2) + (y - origin.1).pow(2) <= range_squared;
        for x in (origin.0 - range_ceil).max(0)
            ..=(origin.0 + range_ceil).min(self.grid_dimensions.0 as i32 - 1)
        {
            for y in (origin.1 - range_ceil).max(0)
                ..=(origin.1 + range_ceil).min(self.grid_dimensions.1 as i32 - 1)
            {
                if is_cell_within(x, y) {
                    let mut thickness_cell_w = 0.06;
                    if draw_background {
                        self.fill_cell((x, y), ACTION_RANGE_INDICATOR_BACKGROUND, 0.0);
                        thickness_cell_w = 0.05;
                    } else if let RangeIndicatorType::TargetAreaEffect {
                        has_locked_target,
                        channeled_ability,
                    } = indicator
                    {
                        if has_locked_target {
                            thickness_cell_w = 0.07;
                        }
                        if channeled_ability {
                            let alpha = oscillate(2.0, 0.3, 0.7);
                            color.3 = alpha;
                        }
                    }

                    let margin = self.cell_w() * 0.1;

                    self.draw_borders(
                        (x, y),
                        !is_cell_within(x - 1, y),
                        !is_cell_within(x + 1, y),
                        !is_cell_within(x, y - 1),
                        !is_cell_within(x, y + 1),
                        thickness_cell_w,
                        color,
                        DrawBorder::Line,
                        margin,
                    );
                }
            }
        }
    }

    fn draw_borders(
        &self,
        pos: Position,
        left: bool,
        right: bool,
        top: bool,
        bottom: bool,
        thickness_cell_w: f32,
        color: Color,
        border_type: DrawBorder,
        margin: f32,
    ) {
        let cell_w = self.cell_w();
        let thickness = (cell_w * thickness_cell_w).ceil();
        let (mut x, mut y) = self.grid_pos_to_screen(pos);
        x += margin;
        y += margin;
        let w = cell_w - margin * 2.0;
        let h = w;
        let rect = Rect::new(x, y, w, h);

        match border_type {
            DrawBorder::Dashed => {
                let segment_len = 12.0;
                draw_dashed_rectangle_sides(
                    rect,
                    thickness,
                    color,
                    segment_len,
                    left,
                    right,
                    top,
                    bottom,
                );
            }
            DrawBorder::Line => {
                draw_rectangle_sides(rect, thickness, color, left, right, top, bottom);
            }
        }
    }

    fn pan_camera(&self, dx: f32, dy: f32) {
        let grid_w = self.grid_dimensions.0 as f32 * self.cell_w();
        let grid_h = self.grid_dimensions.1 as f32 * self.cell_w();

        let new_x = self.camera_position.0.get() + dx;
        let new_y = self.camera_position.1.get() + dy;

        // at least this much of the grid must be visible
        let min_visible = 200.0;

        self.camera_position.0.set(
            new_x
                .max(-screen_width() + min_visible)
                .min(grid_w - min_visible)
                .round(),
        );
        self.camera_position.1.set(
            new_y
                .max(-screen_height() + min_visible)
                .min(grid_h - min_visible)
                .round(),
        );
    }

    fn draw_effect_graphics(
        &self,
        effect: &ConcreteEffect,
        effect_graphics: &EffectGraphics,
        x: f32,
        y: f32,
    ) {
        let cell_w = self.cell_w();
        if effect.age < effect.data.start_time {
            return;
        }

        let duration = effect.data.end_time - effect.data.start_time;
        let t = (effect.age - effect.data.start_time) / (duration);

        match &effect_graphics {
            EffectGraphics::Circle {
                radius,
                end_radius,
                fill,
                stroke,
                fade,
            } => {
                let x = x + cell_w / 2.0;
                let y = y + cell_w / 2.0;

                let expand = 0.1;

                let r = match end_radius {
                    None => *radius,
                    Some(end_radius) => {
                        if t < expand {
                            *radius + (end_radius - radius) * (t / expand).sqrt()
                        } else {
                            *end_radius
                        }
                    }
                };

                if let Some(mut color) = fill {
                    if t > expand && *fade {
                        color.3 *= 1.0 - (t - expand) / (1.0 - expand);
                    }
                    draw_circle(x, y, r, color);
                }
                if let Some((color, thickness)) = stroke {
                    draw_circle_lines(x, y, r, *thickness, *color);
                }
            }
            EffectGraphics::Rectangle {
                width,
                end_width,
                start_rotation,
                rotation_per_s,
                fill,
                stroke,
            } => {
                let x = x + cell_w / 2.0;
                let y = y + cell_w / 2.0;
                let rotation = *start_rotation + *rotation_per_s * effect.age;

                let width = match end_width {
                    None => *width,
                    Some(end_width) => *width + (end_width - width) * t,
                };

                if let Some(color) = fill {
                    draw_rectangle_ex(
                        x,
                        y,
                        width,
                        width,
                        DrawRectangleParams {
                            offset: Vec2::splat(0.5),
                            rotation,
                            color: *color,
                        },
                    );
                }
                if let Some((color, thickness)) = stroke {
                    draw_rectangle_lines_ex(
                        x,
                        y,
                        width,
                        width,
                        *thickness,
                        DrawRectangleParams {
                            offset: Vec2::splat(0.5),
                            rotation,
                            color: *color,
                        },
                    );
                }
            }
            EffectGraphics::FlipBook { animation } => {
                let num_frames = animation.num_frames as f32;
                let i = (t * num_frames).floor().min(num_frames - 1.0) as u32;
                animation.draw((x, y), i, cell_w, 1.0);
            }
            EffectGraphics::Corpse {
                sprite,
                weapon,
                shield,
                is_in_liquid,
            } => {
                self.draw_corpse(t, (x, y), sprite, weapon, shield, *is_in_liquid);
            }
            EffectGraphics::Text(t) => {
                draw_text_graphics((x, y), t, cell_w, duration, duration - effect.age);
            }
            EffectGraphics::ParticleEmitter { .. } => {
                // The particle emitter itself is not drawn.
                // Rather, it emites particles in the game update() phase, and the particles are drawn.
            }
            EffectGraphics::Wobble { radius_cell_w } => {
                SHADERS.wobble_circle((x, y), *radius_cell_w * cell_w);
            }
        }
    }
}

fn ability_anticipation(ability: &Ability, aiming: bool) -> AnticipationKind {
    let kind = match ability.audio_visuals.animation {
        AbilityAnimation::ThrowWeapon(color) => AnticipationKind::MeleeWeaponAttack,
        AbilityAnimation::ThrowGrenade(color) => AnticipationKind::Throw { color },
        AbilityAnimation::SpinAttack => AnticipationKind::MeleeWeaponAttack,
        AbilityAnimation::RangedWeaponAttackLine => AnticipationKind::RangedAttack { aiming },
        AbilityAnimation::MeleeAttack => AnticipationKind::MeleeWeaponAttack,
        AbilityAnimation::ShieldAttack => AnticipationKind::ShieldAttack,
        AbilityAnimation::CastSpell { .. } => AnticipationKind::CastSpell {
            color: ability.audio_visuals.animation_color,
        },
        AbilityAnimation::ConsumePotion => AnticipationKind::ConsumePotion {
            color: ability.audio_visuals.animation_color,
        },
        AbilityAnimation::Dash => AnticipationKind::Dash,
    };
    kind
}

struct MovementPathNode {
    pos: Position,
    difficult_terrain: bool,
    dangerous: bool,
    ap_cost_breakpoint: Option<u32>,
}

impl MovementPathNode {
    fn new(pos: Position) -> Self {
        Self {
            pos,
            difficult_terrain: false,
            dangerous: false,
            ap_cost_breakpoint: None,
        }
    }
}

enum OccupationFilter {
    TallTerrain,
    //Any,
    Terrain,
    //CharactersExcept(CharacterId),
}

enum DrawBorder {
    Dashed,
    Line,
}

struct CommittableAction {
    label: String,
    icon: IconId,
}

impl CommittableAction {
    fn new(t: impl Into<String>, icon: IconId) -> Self {
        Self {
            label: t.into(),
            icon,
        }
    }
}

struct CursorText {
    label: Cow<'static, str>,
    pos: (f32, f32),
    color: CursorTextColor,
    icon: Option<IconId>,
}

impl CursorText {
    fn new(t: impl Into<Cow<'static, str>>, pos: (f32, f32), color: CursorTextColor) -> Self {
        Self {
            label: t.into(),
            pos,
            color,
            icon: None,
        }
    }

    fn at_mouse(t: impl Into<Cow<'static, str>>, color: CursorTextColor) -> Self {
        let mouse_pos = mouse_position();
        Self::new(t, (mouse_pos.0, mouse_pos.1 - 2.0), color)
    }

    fn with_icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }
}

#[derive(Debug, Default)]
pub struct GridOutcome {
    pub committed_action: bool,
    pub switched_state: Option<NewState>,
    pub hovered_character_id: Option<CharacterId>,
    pub switched_inspect_target: Option<Option<CharacterId>>,
    pub switched_players_action_target: bool,

    pub tried_switching_selected_player_char: Option<CharacterId>,

    pub hovered_move_path_cost: Option<u32>,
}

#[derive(Debug, Copy, Clone)]
pub enum NewState {
    Move,
    Attack,
    ChoosingAction,
}

#[derive(Debug, Copy, Clone)]
struct HeldObjectSpec {
    color: Color,
    outline: Option<(Color, f32)>,
    kind: HeldObjectKind,
}

#[derive(Debug, Clone)]
struct HeldObject {
    color: Color,
    outline: Option<(Color, f32)>,
    offset: (f32, f32),
    kind: HeldObjectKind,
}

impl HeldObject {
    fn new(spec: HeldObjectSpec, offset: (f32, f32), cell_w: f32) -> Self {
        let kind = match spec.kind {
            HeldObjectKind::Circle { radius } => HeldObjectKind::Circle {
                radius: radius * cell_w,
            },
            HeldObjectKind::Rectangle { size } => HeldObjectKind::Rectangle {
                size: (size.0 * cell_w, size.1 * cell_w),
            },
        };
        Self {
            color: spec.color,
            outline: spec.outline,
            offset,
            kind,
        }
    }
}

#[derive(Debug, Copy, Clone)]
enum HeldObjectKind {
    Circle { radius: f32 },
    Rectangle { size: (f32, f32) },
}

#[derive(Debug)]
struct ConcreteEffect {
    age: f32,
    data: EffectData,
}

impl ConcreteEffect {
    fn elapsed_duration_ratio(&self) -> f32 {
        (self.age - self.data.start_time) / (self.data.end_time - self.data.start_time)
    }

    fn is_text(&self) -> bool {
        matches!(
            self.data.kind,
            EffectKind::Graphics(_, EffectGraphics::Text { .. })
        )
    }
}

#[derive(Debug)]
pub struct EffectData {
    pub start_time: f32,
    pub end_time: f32,
    pub kind: EffectKind,
}

#[derive(Debug)]
pub enum EffectKind {
    Graphics(EffectPosition, EffectGraphics),
    Line {
        from: (f32, f32),
        to: (f32, f32),
        color: Color,
        thickness: f32,
        end_thickness: Option<f32>,
        extend_gradually: bool,
    },
    BeamFx {
        from: (f32, f32),
        to: (f32, f32),
        id: BeamFxId,
    },
}
#[derive(Debug)]
pub enum EffectPosition {
    At((f32, f32)),
    StraightProjectile {
        from: (f32, f32),
        to: (f32, f32),
    },
    GravitationalProjectile {
        upward_speed: f32,
        from: (f32, f32),
        to: (f32, f32),
    },
}

impl EffectPosition {
    fn resolve(&self, t: f32) -> (f32, f32) {
        match self {
            EffectPosition::At(at) => *at,
            EffectPosition::StraightProjectile { from, to } => {
                let x = from.0 + (to.0 - from.0) * t;
                let y = from.1 + (to.1 - from.1) * t;
                (x, y)
            }
            EffectPosition::GravitationalProjectile {
                upward_speed: gravity,
                from,
                to,
            } => {
                let dy = -gravity * t + gravity * t.powf(2.0);
                let x = from.0 + (to.0 - from.0) * t;
                let y = from.1 + (to.1 - from.1) * t + dy;
                // Center of entity
                (x, y - 1.0)
            }
        }
    }
}

#[derive(Debug)]
pub enum EffectGraphics {
    Circle {
        radius: f32,
        end_radius: Option<f32>,
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
        fade: bool,
    },
    Rectangle {
        width: f32,
        end_width: Option<f32>,
        start_rotation: f32,
        rotation_per_s: f32,
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
    },
    FlipBook {
        animation: FlipbookAnimation,
    },
    Corpse {
        sprite: CharacterSpriteId,
        weapon: Option<EquipmentSpriteId>,
        shield: Option<EquipmentSpriteId>,
        is_in_liquid: bool,
    },
    Text(TextGraphics),
    ParticleEmitter(ParticleEmitter),
    Wobble {
        radius_cell_w: f32,
    },
}

#[derive(Debug)]
pub struct ParticleEmitter {
    emission_interval: std::ops::RangeInclusive<f32>,
    time_until_next_emission: Cell<f32>,
    kind: ParticleEmitterKind,
}

impl ParticleEmitter {
    fn new(emission_interval: std::ops::RangeInclusive<f32>, kind: ParticleEmitterKind) -> Self {
        Self {
            emission_interval,
            time_until_next_emission: Default::default(),
            kind,
        }
    }
}

#[derive(Debug)]
pub enum ParticleEmitterKind {
    CircleTest,
    CastingAbility { color: Color, shape: ParticleShape },
    SpawnFromGround,
    Flipbook { texture_alpha: f32, id: FlipbookId },
}

#[derive(Debug, Clone)]
pub struct TextGraphics {
    status_texture: Option<StatusId>,
    text: String,
    font: Font,
    font_size: u16,
    color: Color,
    start_offset: (f32, f32),
    movement: Option<(f32, f32)>,
    background: bool,
}

fn draw_text_graphics(
    pos: (f32, f32),
    text_graphics: &TextGraphics,
    cell_w: f32,
    duration: f32,
    remaining_duration: f32,
) {
    if remaining_duration > duration {
        // Shouldn't be shown yet
        return;
    }

    let TextGraphics {
        status_texture,
        text,
        font,
        font_size,
        color,
        start_offset,
        movement,
        background,
    } = text_graphics;

    let x = pos.0 + start_offset.0;
    let y = pos.1 + start_offset.1;

    //let font_size = 20;
    //let text_dimensions = measure_text(text, Some(font), font_size, 1.0);

    let quick_rise_duration = 0.15;
    let grow_duration = 0.1;

    let t = (1.0 - (remaining_duration / duration)).max(0.0);
    let alive_age = (duration - remaining_duration).max(0.0);
    let font_scale = if alive_age < grow_duration {
        0.5 + 0.5 * alive_age / grow_duration
    } else {
        1.0
    };

    let text_dim = measure_text_with_font_tags(text, Some(font), *font_size, font_scale);

    let mut x0 = x + cell_w / 2.0 - text_dim.width * font_scale / 2.0;

    let slow_move_duration = 0.7;
    let movement_factor = if t < slow_move_duration {
        (t / slow_move_duration).powf(0.3)
    } else {
        1.0
    };

    if let Some(movement) = movement {
        x0 += movement_factor * movement.0;
    }

    let y_offset = if let Some(movement) = movement {
        movement_factor * movement.1
    } else if t < quick_rise_duration {
        cell_w + (t / quick_rise_duration).sqrt() * cell_w
    } else {
        cell_w * 2.0
    };

    let y0 = y - cell_w - y_offset;

    //let remaining = effect.end_time - effect.age;
    let remaining = remaining_duration;
    let fade_duration = 0.3;
    let alpha = if remaining < fade_duration {
        remaining / fade_duration
    } else {
        1.0
    };

    let status_w = 20.0;
    if let Some(texture) = status_texture {
        let status_x = x0 - status_w - 3.0;
        let status_y = y0 - text_dim.offset_y / 2.0 - status_w / 2.0;
        draw_rectangle(status_x, status_y, status_w, status_w, BLACK);
        draw_status_icon(*texture, status_x, status_y, Some((status_w, status_w)));
        draw_rectangle_lines2(status_x, status_y, status_w, status_w, 1.0, GRAY);
    }

    if *background {
        let margin = 3.0;
        //dbg!(text);
        draw_rectangle(
            x0 - margin,
            y0 - text_dim.offset_y - margin,
            text_dim.width + margin * 2.0,
            text_dim.height + margin * 2.0,
            Color::new(0.0, 0.0, 0.0, alpha.min(0.7)),
        );
    }

    // First draw shadow
    let mut text_params = TextParams {
        font: Some(font),
        font_size: *font_size,
        font_scale,
        color: Color::new(0.0, 0.0, 0.0, alpha),
        ..Default::default()
    };
    draw_text_with_font_tags(text, x0 + 2.0, y0 + 2.0, text_params.clone(), false);

    // Then the regular text
    text_params.color = *color;

    let flash_duration = 0.3;
    if alive_age < flash_duration {
        let flash_amount = (flash_duration - alive_age) / flash_duration;
        text_params.color.0 += flash_amount;
        text_params.color.1 += flash_amount;
        text_params.color.2 += flash_amount;
    }

    text_params.color.3 = alpha;
    draw_text_with_font_tags(text, x0, y0, text_params, true);
}

#[derive(PartialEq, Debug)]
enum MouseState {
    RequiresEnemyTarget { move_into_melee: Option<Range> },
    RequiresAllyTarget,
    RequiresPointTarget { kind: PointTargetKind, range: Range },
    ImplicitTarget,
    Movement,
    None,
}

#[derive(PartialEq, Copy, Clone, Debug)]
pub enum PointTargetKind {
    PositionCircle,
    Line,
    Projectile,
    Movement,
}

fn has_non_empty_movement_path(ui_state: &UiState) -> bool {
    match ui_state {
        UiState::ConfiguringAction(configured_action) => match configured_action {
            ConfiguredAction::Move {
                selected_movement_path,
                ..
            } => !selected_movement_path.is_empty(),
            _ => false,
        },
        _ => false,
    }
}

pub fn draw_prediction(
    mid_pos: (f32, f32),
    headers: &[String],
    details: &[(Cow<'static, str>, Goodness)],
) {
    let header_font = BIG_FONT.get().unwrap();
    let details_font = BIG_FONT.get().unwrap();

    let (xmid, y) = mid_pos;

    let header_font_size = 12;
    let detail_font_size = 12;
    let header_params = TextParams {
        font: Some(header_font),
        font_size: header_font_size,
        color: COL_TEXT_REGULAR,
        ..Default::default()
    };

    let vert_margin = 2.0;
    let detail_hor_margin = 2.0;
    let header_pad = 2.0; //2.0;
    let detail_pad = 2.0;

    let header_line_h = 18.0;

    let mut header_w: f32 = 0.0;
    let mut measured_headers = vec![];
    for header in headers {
        let dim = measure_text_with_font_tags(header, Some(header_font), header_font_size, 1.0);
        measured_headers.push((header, dim.width));
        header_w = header_w.max(dim.width);
    }
    //header_w += header_pad * 2.0;
    let header_h = headers.len() as f32 * header_line_h + header_pad * 2.0;

    let mut details_w = 0.0;
    let mut details_max_offset = 0.0;
    if !details.is_empty() {
        let mut details_relative_y_interval = [f32::MAX, f32::MIN];

        for (line, _goodness) in details.iter() {
            let dim = measure_text(line, Some(details_font), detail_font_size, 1.0);
            details_w += dim.width + detail_pad * 2.0;
            if dim.height.is_finite() {
                if dim.offset_y > details_max_offset {
                    details_max_offset = dim.offset_y;
                }
                let top = -dim.offset_y;
                let bot = -dim.offset_y + dim.height;
                if top < details_relative_y_interval[0] {
                    details_relative_y_interval[0] = top;
                }
                if bot > details_relative_y_interval[1] {
                    details_relative_y_interval[1] = bot;
                }
            }
        }
        details_w += (details.len() - 1) as f32 * detail_hor_margin;
    }

    let mut x0 = xmid - (header_w) / 2.0;
    let mut y0 = y; // - h;

    let total_w = header_w + header_pad * 2.0;
    draw_rectangle(x0, y0, total_w, header_h, Color::new(0.0, 0.0, 0.0, 0.8));

    y0 += header_pad - 3.0;

    for (header, w) in measured_headers {
        let params = header_params.clone();

        draw_text_with_font_tags(header, xmid - w / 2.0, y0 + header_line_h, params, true);
        y0 += header_line_h;
    }

    y0 += header_pad + vert_margin;

    x0 = xmid - details_w / 2.0;

    for (line, goodness) in details {
        let mut params = header_params.clone();
        params.font = Some(details_font);
        params.font_size = detail_font_size;

        let dim = measure_text(line, Some(details_font), params.font_size, 1.0);

        let bg_color = match goodness {
            Goodness::Good => Color::new(0.0, 0.4, 0.0, 1.0),
            Goodness::Neutral => BLACK,
            Goodness::Bad => Color::new(0.5, 0.0, 0.0, 1.0),
        };
        let rect_size = (dim.width + 2.0 * detail_pad, dim.height + 2.0 * detail_pad);
        draw_rectangle(x0, y0, rect_size.0, rect_size.1, bg_color);
        draw_rectangle_lines2(x0, y0, rect_size.0, rect_size.1, 1.0, BLACK);

        let (text_x, text_y) = (x0 + detail_pad, y0 + detail_pad + details_max_offset);
        params.color = BLACK;
        draw_text_crisp(line, text_x + 1.0, text_y + 1.0, params.clone());
        params.color = Color::new(0.9, 0.9, 0.9, 1.0);
        draw_text_crisp(line, text_x, text_y, params);

        x0 += dim.width + detail_pad * 2.0 + detail_hor_margin;
    }
}
