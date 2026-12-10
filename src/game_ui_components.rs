use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use macroquad::{
    color::{DARKBROWN, DARKPURPLE, MAGENTA, SKYBLUE, YELLOW},
    input::{is_key_pressed, KeyCode},
    math::Rect,
    shapes::{draw_triangle, draw_triangle_lines},
    text::{measure_text, TextParams},
    texture::{draw_texture, draw_texture_ex, DrawTextureParams},
};

use crate::{
    base_ui::{
        draw_text_crisp, Align, Border, Container, ContainerScroll, Drawable, Element,
        LayoutDirection, Rectangle, SimpleTooltip, Style, TextLine,
    },
    core::{
        Character, CharacterId, Characters, ConditionInfo, CoreGame, DefenseType, Goodness,
        MAX_ACTION_POINTS,
    },
    drawing::{draw_cross, draw_rounded_rectangle_lines},
    game_ui::draw_rectangle_lines2,
    resources::{
        draw_portrait, portrait_texture, PortraitId, BIG_FONT, PORTRAITS_TEXTURE,
        PORTRAIT_BG_TEXTURE, PORTRAIT_ENEMY_BG_TEXTURE, SIMPLE_FONT, UI_RESOURCE_BAR_TEXTURE,
    },
    sounds::{SoundId, SoundPlayer},
    tooltip::Side,
    util::{
        oscillate, oscillate_loop, oscillate_plateau, oscillate_square, COL_BONUS, COL_PENALTY,
        COL_RED, COL_RED_BRIGHT, COL_RED_BRIGHTER, COL_TEXT_FADED, COL_TEXT_REGULAR,
    },
};
use crate::{
    tooltip::{draw_tooltip, Keyword, TooltipPositionPreference},
    util::{COL_DARK, COL_GOLD},
};
use indexmap::IndexMap;
use macroquad::{
    color::{Color, BLACK, DARKGRAY, GOLD, GRAY, LIGHTGRAY, RED, WHITE},
    input::{is_mouse_button_pressed, mouse_position, MouseButton},
    shapes::{draw_circle, draw_circle_lines, draw_line, draw_rectangle},
    text::Font,
    texture::Texture2D,
};

pub struct TopCharacterPortraits {
    row: Container,
    active_id: CharacterId,
    selected_id: CharacterId,
    grid_hovered_id: Cell<Option<CharacterId>>,
    portraits: HashMap<CharacterId, Rc<RefCell<TopCharacterPortrait>>>,
}

impl TopCharacterPortraits {
    pub fn new(characters: &Characters, active_id: CharacterId, font: Font) -> Self {
        let mut portraits: HashMap<CharacterId, Rc<RefCell<TopCharacterPortrait>>> =
            Default::default();

        let mut elements = vec![];

        for character in characters.iter() {
            let portrait = Rc::new(RefCell::new(TopCharacterPortrait::new(
                character,
                font.clone(),
                character.portrait,
            )));
            let cloned = Rc::downgrade(&portrait);
            portraits.insert(character.id(), portrait);
            elements.push(Element::WeakRefCell(cloned));
        }

        let row = Container {
            layout_dir: LayoutDirection::Horizontal,
            children: elements,
            ..Default::default()
        };

        let mut this = Self {
            row,
            active_id,
            selected_id: active_id,
            grid_hovered_id: Cell::new(None),
            portraits,
        };

        this.set_active_character(active_id);
        this.set_selected_character(active_id);
        this
    }

    fn set_active_character(&mut self, id: CharacterId) {
        // The entry may have been removed if the active character died during its turn
        if let Some(portrait) = self.portraits.get(&self.active_id) {
            portrait.borrow_mut().strong_highlight = false;
        }
        self.active_id = id;
        //dbg!(id);
        //dbg!(self.portraits.keys());
        self.portraits[&self.active_id]
            .borrow_mut()
            .strong_highlight = true;
    }

    pub fn set_selected_character(&mut self, id: CharacterId) {
        if let Some(portrait) = self.portraits.get(&self.selected_id) {
            portrait.borrow_mut().strong_highlight = false;
        }
        self.selected_id = id;
        // A dead player character can be selected in the player portraits, but the corresponding top portrait
        // will have been removed.
        if let Some(portrait) = self.portraits.get(&self.selected_id) {
            portrait.borrow_mut().strong_highlight = true;
        }
    }

    pub fn set_grid_hovered_character_id(&self, id: Option<CharacterId>) {
        if let Some(previous_id) = self.grid_hovered_id.get() {
            if let Some(portrait) = self.portraits.get(&previous_id) {
                // The entry may have been removed if the character died recently
                portrait.borrow_mut().weak_highlight = false;
            }
        }
        self.grid_hovered_id.set(id);
        if let Some(id) = self.grid_hovered_id.get() {
            self.portraits[&id].borrow_mut().weak_highlight = true;
        }
    }

    pub fn update(&self, elapsed: f32) {
        for portrait in self.portraits.values() {
            portrait.borrow_mut().update(elapsed);
        }
    }

    pub fn size(&self) -> (f32, f32) {
        self.row.size()
    }

    pub fn draw(&self, x: f32, y: f32) -> Option<CharacterId> {
        self.row.draw(x, y);

        let mut hovered_character_id = None;

        for (ch_id, portrait) in &self.portraits {
            if portrait.borrow().is_hovered.get() {
                hovered_character_id = Some(*ch_id);
            }
        }

        hovered_character_id
    }

    pub fn set_dying(&mut self, char_ids: &[CharacterId], duration: f32) {
        for char_id in char_ids {
            let portrait: &Rc<RefCell<TopCharacterPortrait>> = self.portraits.get(char_id).unwrap();
            portrait.borrow_mut().dying_progress = Some((0.0, duration));
        }
    }

    pub fn remove_dead(&mut self) {
        self.portraits
            .retain(|_id, portrait| !portrait.borrow().character.is_dead());
        self.row.remove_dropped_children();
    }
}

struct TopCharacterPortrait {
    strong_highlight: bool,
    weak_highlight: bool,
    padding: f32,
    container: Container,
    character: Rc<Character>,
    texture_size: Rc<RefCell<(f32, f32)>>,
    is_hovered: Cell<bool>,
    font: Font,
    dying_progress: Option<(f32, f32)>,
    y_offset: Cell<f32>,
}

impl TopCharacterPortrait {
    fn new(character: &Rc<Character>, font: Font, portrait: PortraitId) -> Self {
        let texture_size = Rc::new(RefCell::new((64.0, 80.0)));

        let texture = portrait_texture(portrait);

        let container = Container {
            children: vec![Element::ResizableTexture(texture, texture_size.clone())],
            ..Default::default()
        };

        Self {
            strong_highlight: false,
            weak_highlight: false,
            padding: 0.0,
            container,
            character: character.clone(),
            texture_size,
            is_hovered: Cell::new(false),
            font,
            dying_progress: Default::default(),
            y_offset: Default::default(),
        }
    }

    fn update(&mut self, elapsed: f32) {
        if let Some((dying_progress, _duration)) = self.dying_progress.as_mut() {
            *dying_progress += elapsed;
        }
    }
}

impl Drawable for TopCharacterPortrait {
    fn draw(&self, x: f32, mut y: f32) {
        y += self.y_offset.get();
        let (w, h) = self.size();
        let (portrait_w, portrait_h) = self.container.children[0].size();
        let bg_texture = if self.character.player_controlled() {
            &PORTRAIT_BG_TEXTURE
        } else {
            &PORTRAIT_ENEMY_BG_TEXTURE
        };
        draw_texture_ex(
            bg_texture.get().unwrap(),
            x,
            y,
            WHITE,
            DrawTextureParams {
                dest_size: Some((w, h).into()),
                ..Default::default()
            },
        );
        self.container.draw(x + self.padding, y + self.padding);

        let shown_as_dying = self
            .dying_progress
            .map(|(progress, _duration)| progress > 0.1)
            .unwrap_or(false);

        if shown_as_dying {
            draw_rectangle(x, y, w, h, Color::new(1.0, 1.0, 1.0, 0.3));
        } else if !self.character.health.is_at_max() {
            let margin = 1.0;
            let damage_w = w - margin * 2.0;
            let damage_h = (h - margin * 2.0) * (1.0 - self.character.health.ratio());
            let x0 = x + margin;
            let y0 = y + margin;
            draw_rectangle(x0, y0, damage_w, damage_h, Color::new(0.3, 0.0, 0.0, 0.5));
            draw_line(
                x0,
                y0 + damage_h,
                x0 + damage_w,
                y0 + damage_h,
                3.0,
                Color::new(0.6, 0.0, 0.0, 0.6),
            );
        }

        if self.character.has_taken_a_turn_this_round.get() {
            draw_rectangle(x, y, w, h, Color::new(0.0, 0.0, 0.0, 0.3));
        }

        let margin = 1.0;
        draw_rectangle_lines2(
            x + margin,
            y + margin,
            w - margin * 2.0,
            h - margin * 2.0,
            2.0,
            LIGHTGRAY,
        );
        draw_rectangle_lines2(x, y, w, h, 2.0, GRAY);

        let x0 = x + (w - portrait_w) / 2.0;

        let (mouse_x, mouse_y) = mouse_position();
        let hovered = (x..x + w).contains(&mouse_x) && (y..y + h).contains(&mouse_y);

        if self.strong_highlight {
            let margin = 1.0;

            draw_rounded_rectangle_lines(
                x0 - margin,
                y - margin,
                portrait_w + 2.0 * margin,
                portrait_h + 2.0 * margin,
                5.0,
                WHITE,
                10.0,
                None,
            );
        }
        if self.weak_highlight || hovered {
            draw_rectangle_lines2(
                x0 + 1.0,
                y + 1.0,
                portrait_w - 2.0,
                portrait_h - 2.0,
                4.0,
                YELLOW,
            );
        }

        if self.character.is_part_of_active_group.get() && !self.character.player_controlled() {
            let font_size = 12;
            let font_scale = 1.3;
            let dim = measure_text(
                &self.character.name,
                Some(&self.font),
                font_size,
                font_scale,
            );
            let params = TextParams {
                font: Some(&self.font),
                font_size,
                font_scale,
                ..Default::default()
            };
            draw_text_crisp(
                &self.character.name,
                x + w / 2.0 - dim.width / 2.0,
                y + h + 24.0,
                params,
            );
        }

        self.is_hovered.set(hovered);
    }

    fn size(&self) -> (f32, f32) {
        *self.texture_size.borrow_mut() = if let Some((progress, duration)) = self.dying_progress {
            let up_start = 0.3 * duration;
            let up_duration = 0.5 * duration;
            let shrink_start = up_start + up_duration;
            let shrink_duration = duration - shrink_start;

            let mut hor_progress = 0.0;
            let mut vert_progress = 0.0;

            if progress < up_start {
                // ...
            } else if progress < up_start + up_duration {
                let up_progress = (progress - up_start) / up_duration;
                // Start slowly, then accelerate
                vert_progress = up_progress.powf(2.0);
            } else {
                vert_progress = 1.0;
                let shrink_progress = (progress - shrink_start) / shrink_duration;
                // Start slowly, then accelerate
                hor_progress = shrink_progress.powf(2.0);
            }

            let (w, h) = (56.0, 70.0);
            self.y_offset.set(-h * vert_progress * 1.5);

            (w * (1.0 - hor_progress), h)
        } else if self.character.is_part_of_active_group.get() {
            (64.0, 80.0)
        } else {
            (56.0, 70.0)
        };

        let (w, h) = self.container.size();
        (w + self.padding * 2.0, h + self.padding * 2.0)
    }
}

pub struct CharacterSheetToggle {
    pub shown: Cell<bool>,
    pub text_line: TextLine,
    pub padding: f32,
    pub sound_player: SoundPlayer,
    is_hovered: Cell<bool>,
}

impl CharacterSheetToggle {
    pub fn new(font: Font, font_size: u16, sound_player: SoundPlayer) -> Self {
        CharacterSheetToggle {
            shown: Cell::new(false),
            text_line: TextLine::new("Character (A)", font_size, COL_TEXT_REGULAR, Some(font)),
            padding: 7.0,
            sound_player,
            is_hovered: Cell::new(false),
        }
    }

    pub fn set_shown(&self, shown: bool) {
        if self.shown.get() != shown {
            self.shown.set(shown);
            if shown {
                self.sound_player.play(SoundId::SheetOpen);
            } else {
                self.sound_player.play(SoundId::SheetClose);
            }
        }
    }

    pub fn toggle_shown(&self) {
        self.set_shown(!self.shown.get());
    }

    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }
}

impl Drawable for CharacterSheetToggle {
    fn draw(&self, x: f32, y: f32) {
        self.text_line.draw(x + self.padding, y + self.padding);

        let size = self.size();

        let (mouse_x, mouse_y) = mouse_position();
        let hovered = (x..x + size.0).contains(&mouse_x) && (y..y + size.1).contains(&mouse_y);

        if hovered && !self.is_hovered.get() {
            self.sound_player.play(SoundId::HoverButton);
        }
        self.is_hovered.set(hovered);

        if hovered && is_mouse_button_pressed(MouseButton::Left) {
            self.toggle_shown();
        }

        if self.shown.get() {
            draw_rectangle_lines2(x, y, size.0, size.1, 2.0, COL_GOLD);
        } else {
            draw_rectangle_lines2(x, y, size.0, size.1, 2.0, LIGHTGRAY);
        }

        if hovered {
            draw_rectangle_lines2(x + 2.0, y + 2.0, size.0 - 4.0, size.1 - 4.0, 2.0, WHITE);
        }
    }

    fn size(&self) -> (f32, f32) {
        let (w, h) = self.text_line.size();
        (w + self.padding * 2.0, h + self.padding * 2.0)
    }
}

pub struct PlayerPortraits {
    row: Container,
    selected_id: Cell<CharacterId>,
    active_id: Cell<CharacterId>,
    reacting_id: Cell<Option<CharacterId>>,
    portraits: IndexMap<CharacterId, Rc<RefCell<PlayerCharacterPortrait>>>,
    sound_player: SoundPlayer,
    tooltip_font: Font,
    pub is_hovering_end_turn: Cell<bool>,
}

pub struct PlayerPortraitOutcome {
    pub changed_character: bool,
    pub clicked_end_turn: bool,
}

impl PlayerPortraits {
    pub fn new(
        characters: &Characters,
        selected_id: CharacterId,
        active_id: CharacterId,
        simple_font: Font,
        big_font: Font,
        sound_player: SoundPlayer,
    ) -> Self {
        let mut portraits: IndexMap<CharacterId, Rc<RefCell<PlayerCharacterPortrait>>> =
            Default::default();

        for character in characters.iter() {
            if character.player_controlled() {
                portraits.insert(
                    character.id(),
                    Rc::new(RefCell::new(PlayerCharacterPortrait::new(
                        character,
                        big_font.clone(),
                        character.portrait,
                        sound_player.clone(),
                    ))),
                );
            }
        }

        let mut portrait_elements = vec![];
        for portrait in portraits.values() {
            portrait_elements.push(Element::RcRefCell(portrait.clone()));
        }

        let row = Container {
            layout_dir: LayoutDirection::Horizontal,
            margin: 10.0,
            children: portrait_elements,
            ..Default::default()
        };

        let this = Self {
            row,
            selected_id: Cell::new(selected_id),
            active_id: Cell::new(active_id),
            reacting_id: Cell::new(None),
            portraits,
            sound_player,
            tooltip_font: simple_font,
            is_hovering_end_turn: Cell::new(false),
        };

        this.set_selected_id(selected_id);
        this
    }

    pub fn set_selected_id(&self, character_id: CharacterId) {
        self.portraits[&self.selected_id.get()]
            .borrow()
            .is_character_shown
            .set(false);
        self.selected_id.set(character_id);
        self.portraits[&self.selected_id.get()]
            .borrow()
            .is_character_shown
            .set(true);
    }

    pub fn selected_id(&self) -> CharacterId {
        self.selected_id.get()
    }

    pub fn set_reacting_character(&self, reactor: Option<CharacterId>) {
        if let Some(i) = self.reacting_id.get() {
            if let Some(portrait) = self.portraits.get(&i) {
                portrait.borrow().is_character_reacting.set(false);
            }
        }
        self.reacting_id.set(reactor);
        if let Some(i) = self.reacting_id.get() {
            if let Some(portrait) = self.portraits.get(&i) {
                portrait.borrow().is_character_reacting.set(true);
            }
        }
    }

    pub fn set_active_character(&self, character_id: CharacterId) {
        if let Some(portrait) = self.portraits.get(&self.active_id.get()) {
            portrait.borrow().is_character_active.set(false);
        }
        self.active_id.set(character_id);
        if let Some(portrait) = self.portraits.get(&character_id) {
            portrait.borrow().is_character_active.set(true);
        }
    }

    pub fn update(&self, game: &CoreGame) {
        self.set_active_character(game.active_character_id);
    }

    pub fn draw(&self, x: f32, y: f32, may_show_end_turn_button: bool) -> PlayerPortraitOutcome {
        for (_, portrait) in &self.portraits {
            let mut portrait = portrait.borrow_mut();
            portrait
                .may_show_end_turn_button
                .set(may_show_end_turn_button);
            let text_color = if may_show_end_turn_button {
                COL_TEXT_REGULAR
            } else {
                DARKGRAY
            };
            portrait.end_turn_text.set_color(text_color);
        }

        self.row.draw(x, y);

        for (_, portrait) in &self.portraits {
            if let Some((_i, condition_info)) = portrait.borrow().hovered_status_rect.get() {
                let mut rect = portrait.borrow().last_drawn_rect.get();
                let name = if let Some(stacks) = condition_info.stacks {
                    format!("{} ({})", condition_info.condition.name(), stacks)
                } else {
                    condition_info.condition.name().to_string()
                };
                let populated_description = condition_info.populated_description();
                let content_lines: Vec<&str> = populated_description.split("\n").collect();

                rect.w += STATUS_ICON_W + 5.0;

                draw_tooltip(
                    TooltipPositionPreference::RelativeToRect(rect, Side::Right),
                    &name,
                    None,
                    &content_lines,
                    &[],
                    Some(Keyword::Cond(condition_info.condition, None)),
                    None,
                );
            }
        }

        let prev_selected = self.selected_id.get();

        let mut change_attempt = false;
        let mut clicked_end_turn = false;
        self.is_hovering_end_turn.set(false);

        for (i, portrait) in &self.portraits {
            if portrait.borrow().has_been_clicked.take() {
                self.sound_player.play(SoundId::ClickButton);
                println!("Portrait has been clicked {i}");
                self.set_selected_id(*i);
                change_attempt = true;
                break;
            }
            if portrait.borrow().has_clicked_end_turn.take() {
                clicked_end_turn = true;
            }
            if portrait.borrow().is_end_turn_hovered.get() {
                self.is_hovering_end_turn.set(true);
            }
        }

        if is_key_pressed(KeyCode::Tab) {
            self.toggle_active_id();
            self.sound_player.play(SoundId::ClickButton);
            change_attempt = true;
        }

        let changed_character = change_attempt && self.selected_id.get() != prev_selected;

        PlayerPortraitOutcome {
            changed_character,
            clicked_end_turn,
        }
    }

    fn toggle_active_id(&self) {
        let idx = self
            .portraits
            .get_index_of(&self.selected_id.get())
            .unwrap();
        let new_idx = (idx + 1) % self.portraits.len();
        let (new_character_id, _) = self.portraits.get_index(new_idx).unwrap();
        self.set_selected_id(*new_character_id);
    }

    pub fn set_statuses(&mut self, character_id: CharacterId, statuses: &[ConditionInfo]) {
        if let Some(portrait) = self.portraits.get_mut(&character_id) {
            portrait.borrow_mut().set_statuses(statuses);
        }
    }
}

pub struct PlayerCharacterPortrait {
    character: Rc<Character>,
    is_character_shown: Cell<bool>,
    is_character_active: Cell<bool>,
    is_character_reacting: Cell<bool>,
    has_been_clicked: Cell<bool>,
    portrait: PortraitId,
    status_column: Element,
    status_rects: Vec<Rc<RefCell<Rectangle>>>,
    done_text: TextLine,
    end_turn_text: TextLine,
    pub has_clicked_end_turn: Cell<bool>,
    may_show_end_turn_button: Cell<bool>,
    hovered_status_rect: Cell<Option<(usize, ConditionInfo)>>,
    is_end_turn_hovered: Cell<bool>,
    is_portrait_hovered: Cell<bool>,
    font: Font,
    last_drawn_rect: Cell<Rect>,
    sound_player: SoundPlayer,
}

impl PlayerCharacterPortrait {
    pub fn new(
        character: &Rc<Character>,
        font: Font,
        portrait: PortraitId,
        sound_player: SoundPlayer,
    ) -> Self {
        let mut status_rects = vec![];
        let mut status_elements = vec![];
        for _ in 0..6 {
            let rect = Rc::new(RefCell::new(Rectangle {
                size: (STATUS_ICON_W, STATUS_ICON_W),
                style: Style {
                    bg_color: Some(BLACK),
                    ..Default::default()
                },
                ..Default::default()
            }));
            status_rects.push(rect.clone());
            status_elements.push(Element::RcRefCell(rect));
        }

        let status_column = Element::Container(Container {
            layout_dir: LayoutDirection::Vertical,
            margin: 1.0,
            style: Style {
                bg_color: Some(Color::new(0.2, 0.2, 0.2, 1.0)),
                padding: 2.0,
                ..Default::default()
            },
            children: status_elements,
            ..Default::default()
        });

        let font_size = 12;
        let done_text = TextLine::new("Done", font_size, COL_TEXT_REGULAR, Some(font.clone()));
        let end_turn_text =
            TextLine::new("End turn", font_size, COL_TEXT_REGULAR, Some(font.clone()));

        let mut self_ = Self {
            character: Rc::clone(character),
            is_character_shown: Cell::new(false),
            is_character_active: Cell::new(false),
            is_character_reacting: Cell::new(false),
            has_been_clicked: Cell::new(false),
            portrait,
            status_column,
            status_rects,
            done_text,
            end_turn_text,
            has_clicked_end_turn: Cell::new(false),
            may_show_end_turn_button: Cell::new(false),
            hovered_status_rect: Cell::new(None),
            is_end_turn_hovered: Cell::new(false),
            is_portrait_hovered: Cell::new(false),
            font,
            last_drawn_rect: Cell::new(Rect::default()),
            sound_player,
        };

        self_.set_statuses(&character.condition_infos());

        self_
    }

    fn set_statuses(&mut self, statuses: &[ConditionInfo]) {
        self.hovered_status_rect.set(None);
        for (i, status_rect) in self.status_rects.iter().enumerate() {
            match statuses.get(i) {
                Some(info) => {
                    status_rect.borrow_mut().style.bg_color = Some(BLACK);
                    status_rect.borrow_mut().texture = Some(info.condition.status_id());
                    if status_rect.borrow().has_been_hovered.take() {
                        self.hovered_status_rect.set(Some((i, *info)));
                    }
                }
                None => {
                    status_rect.borrow_mut().style.bg_color = Some(BLACK);
                    status_rect.borrow_mut().texture = None;
                }
            };
        }
    }
}

const STATUS_ICON_W: f32 = 10.0;
impl Drawable for PlayerCharacterPortrait {
    fn draw(&self, x: f32, y: f32) {
        let (w, h) = (64.0, 80.0);
        draw_rectangle(x, y, w, h, DARKGRAY);
        draw_texture(PORTRAIT_BG_TEXTURE.get().unwrap(), x, y, WHITE);
        self.last_drawn_rect.set(Rect::new(x, y, w, h));

        draw_portrait((x, y), self.portrait, Some((w, h)));

        if self.character.is_dead() {
            draw_rectangle(x, y, w, h, Color::new(0.6, 0.0, 0.0, 0.5));
            draw_cross(x, y, w, h, RED, 2.0, 5.0);
        } else if !self.character.health.is_at_max() {
            let margin = 1.0;
            let w = 64.0 - margin * 2.0;
            let damage_h = (80.0 - margin * 2.0) * (1.0 - self.character.health.ratio());
            let x0 = x + margin;
            let y0 = y + margin;
            draw_rectangle(x0, y0, w, damage_h, Color::new(0.3, 0.0, 0.0, 0.8));
            draw_line(
                x0,
                y0 + damage_h,
                x0 + w,
                y0 + damage_h,
                3.0,
                Color::new(0.6, 0.0, 0.0, 0.6),
            );
        }

        if self.is_character_shown.get() {
            draw_rounded_rectangle_lines(x, y, w, h, 3.0, WHITE, 8.0, Some((BLACK, 3.0)));
        } else {
            draw_rounded_rectangle_lines(x, y, w, h, 1.0, GRAY, 4.0, Some((BLACK, 3.0)));
        }

        //self.text.draw(self.padding + x, self.padding + y);

        let button_h = 30.0;
        let button_text_vert_pad = 10.0;

        let button_y = y + h + 5.0;
        let has_taken_a_turn = self.character.has_taken_a_turn_this_round.get();
        let mut btn_rect = Rect::new(x, button_y, w, button_h);
        if has_taken_a_turn {
            draw_rectangle_lines2(btn_rect.x, btn_rect.y, btn_rect.w, btn_rect.h, 1.0, GRAY);
            self.done_text.draw(
                x + w / 2.0 - self.done_text.size().0 / 2.0,
                button_y + button_text_vert_pad,
            );
        }

        if self.is_character_active.get() {
            let x_mid = x + w / 2.0;
            let arrow_w = 14.0;
            let arrow_h = 7.0;
            let margin = 7.0;
            let v1 = (x_mid - arrow_w / 2.0, y - margin - arrow_h).into();
            let v2 = (x_mid + arrow_w / 2.0, y - margin - arrow_h).into();
            let v3 = (x_mid, y - margin).into();
            draw_triangle(v1, v2, v3, COL_GOLD);
            draw_triangle_lines(v1, v2, v3, 1.0, LIGHTGRAY);

            let mut highlight_btn = false;

            // Just after the char has ended their turn, and AP/stamina is being animated, the character is "active"
            // even though we've already pressed "End turn".
            if !has_taken_a_turn {
                let end_turn_x = x + w / 2.0 - self.end_turn_text.size().0 / 2.0;
                let end_turn_y = button_y + button_text_vert_pad;
                self.end_turn_text.draw(end_turn_x, end_turn_y);

                let can_end_turn_without_waste = self.character.action_points.current()
                    + self.character.end_of_turn_ap_gain()
                    <= self.character.action_points.max();
                highlight_btn = self.may_show_end_turn_button.get() && can_end_turn_without_waste;

                let btn_w = 80.0;
                btn_rect = Rect::new(x + w / 2.0 - btn_w / 2.0, button_y, btn_w, button_h);
            }

            if highlight_btn {
                let hor_pad = 6.0;
                let vert_pad = 3.0;
                btn_rect = Rect::new(
                    btn_rect.x - hor_pad,
                    btn_rect.y - vert_pad,
                    btn_rect.w + hor_pad * 2.0,
                    btn_rect.h + vert_pad * 2.0,
                );
                let mut color = COL_GOLD;
                color.3 = oscillate(1.3, 0.2, 0.9);
                draw_rectangle_lines2(btn_rect.x, btn_rect.y, btn_rect.w, btn_rect.h, 3.0, color);
            } else {
                draw_rectangle_lines2(
                    btn_rect.x, btn_rect.y, btn_rect.w, btn_rect.h, 1.0, LIGHTGRAY,
                );
            }

            if self.may_show_end_turn_button.get() && btn_rect.contains(mouse_position().into()) {
                if !self.is_end_turn_hovered.get() {
                    self.sound_player.play(SoundId::HoverButton);
                }
                self.is_end_turn_hovered.set(true);
                let margin = 2.0;
                draw_rectangle_lines2(
                    btn_rect.x + margin,
                    btn_rect.y + margin,
                    btn_rect.w - margin * 2.0,
                    btn_rect.h - margin * 2.0,
                    1.0,
                    WHITE,
                );
                if is_mouse_button_pressed(MouseButton::Left) {
                    self.has_clicked_end_turn.set(true);
                }
            } else {
                self.is_end_turn_hovered.set(false);
            }
        }

        if self.is_character_reacting.get() {
            let text = "?";
            let font_size = 24;
            let text_dim = measure_text(text, Some(&self.font), font_size, 1.0);
            draw_text_crisp(
                text,
                x + w / 2.0 - text_dim.width / 2.0,
                y - 7.0,
                TextParams {
                    font: Some(&self.font),
                    font_size,
                    color: COL_GOLD,
                    ..Default::default()
                },
            );
        }

        let (mouse_x, mouse_y) = mouse_position();
        let portrait_hovered = (x..x + w).contains(&mouse_x) && (y..y + h).contains(&mouse_y);

        if portrait_hovered && !self.is_portrait_hovered.get() {
            self.sound_player.play(SoundId::HoverButton);
        }
        self.is_portrait_hovered.set(portrait_hovered);

        if portrait_hovered && !self.is_character_shown.get() {
            let m = 1.0;
            // Highlight the portrait

            draw_rectangle_lines2(x + m, y + m, w - m * 2.0, h - m * 2.0, 1.0, COL_GOLD);
            if is_mouse_button_pressed(MouseButton::Left) {
                self.has_been_clicked.set(true);
            }
        }

        self.status_column.draw(x + w + 1.0, y + 1.0);
    }

    fn size(&self) -> (f32, f32) {
        //let text_size = self.text.size();
        //(text_size.0 + self.padding * 2.0, 15.0 + self.padding * 2.0)

        (64.0 + 3.0 + STATUS_ICON_W, 80.0)
    }
}

pub struct Log {
    container: Container,
    text_lines: Vec<Rc<TextLine>>,
    line_details: Vec<Option<Container>>,
    simple_font: Font,
    big_font: Font,
}

#[derive(PartialEq)]
pub enum LogStyle {
    Regular,
    RoundStart,
}

impl Log {
    pub fn last_drawn_rect(&self) -> Rect {
        self.container.last_drawn_rectangle.get()
    }

    pub fn new(simple_font: Font, big_font: Font) -> Self {
        let h = 300.0;
        Self {
            container: Container {
                layout_dir: LayoutDirection::Vertical,
                //reverse_vertical: false,
                children: vec![],
                margin: 4.0,
                align: Align::Start,
                scroll: Some(ContainerScroll::default()),
                //min_width: Some(450.0),
                min_width: Some(430.0),
                min_height: Some(h),
                max_height: Some(h),
                style: Style {
                    border: Some(Border {
                        color: GRAY,
                        thickness: 2.0,
                        double: Some((DARKGRAY, 2.0)),
                        corner_ornamentation: Some((COL_GOLD.with_alpha(0.5), 4.0, 4.0)),
                        ..Default::default()
                    }),
                    bg_color: Some(Color::new(0.0, 0.0, 0.0, 0.85)),
                    padding: 12.0,
                    ..Default::default()
                },
                ..Default::default()
            },
            text_lines: vec![],
            line_details: vec![],
            simple_font,
            big_font,
        }
    }

    pub fn width(&self) -> f32 {
        self.container.size().0
    }

    pub fn add(&mut self, text: impl Into<String>, style: LogStyle) {
        self.add_with_details(text, &[], style);
    }

    pub fn add_with_details(
        &mut self,
        text: impl Into<String>,
        details: &[String],
        style: LogStyle,
    ) {
        const MAX_LINES: usize = 50;
        let text = text.into();
        if self.container.children.len() == MAX_LINES {
            self.container.children.remove(0);
            self.text_lines.remove(0);
            self.line_details.remove(0);
        }
        let font_size = 16;
        //let font_size = 12;
        // TODO Support setting max width for TextLine, and having it line-wrap to fit inside the given width
        let mut text_line = match style {
            LogStyle::Regular => TextLine::new(
                text,
                font_size,
                COL_TEXT_REGULAR,
                Some(self.simple_font.clone()),
            )
            .with_padding(3.0, 3.0),
            LogStyle::RoundStart => {
                let mut line = TextLine::new(text, 12, WHITE, Some(self.big_font.clone()))
                    .with_depth(BLACK, 1.0)
                    .with_padding(3.0, 3.0);
                line.bg_color = Some(DARKBROWN.with_alpha(0.8));
                line
            }
        };

        text_line.set_max_width(self.container.min_width.unwrap());
        text_line.set_forced_offset_y(11.0);
        if !details.is_empty() {
            text_line.hover_bg_color = Some(WHITE.with_alpha(0.2));
        }
        let text_line = Rc::new(text_line);

        self.text_lines.push(text_line.clone());
        self.container.push_child(Element::Rc(text_line));

        if !details.is_empty() {
            let details_container = Container {
                layout_dir: LayoutDirection::Vertical,
                margin: 3.0,
                style: Style {
                    bg_color: Some(BLACK),
                    padding: 5.0,
                    border: Some(Border::with_color(COL_GOLD)),
                    ..Default::default()
                },
                children: details
                    .iter()
                    .map(|s| {
                        let mut text = TextLine::new(
                            s,
                            font_size,
                            COL_TEXT_REGULAR,
                            Some(self.simple_font.clone()),
                        );
                        text.set_padding(3.0, 3.0);
                        text.set_forced_offset_y(11.0);
                        //text.set_min_height(20.0);
                        //text.set_max_height(20.0);
                        Element::Text(text)
                    })
                    .collect(),
                ..Default::default()
            };
            self.line_details.push(Some(details_container));
        } else {
            self.line_details.push(None);
        }
    }

    pub fn draw(&self, x: f32, y: f32) {
        self.container.draw(x, y);
    }

    pub fn draw_tooltips(&self, x: f32, y: f32) {
        let size = self.size();
        for (i, text_line) in self.text_lines.iter().enumerate() {
            if let Some(line_pos) = text_line.has_been_hovered.take() {
                if let Some(details) = &self.line_details[i] {
                    let popup_size = details.size();
                    let details_x = x + size.0 - details.size().0 - 10.0;
                    let mut details_y = line_pos.1 + text_line.size().1 + 5.0;

                    if details_y + popup_size.1 > y + size.1 {
                        details_y = line_pos.1 - popup_size.1 - 5.0;
                    }

                    details.draw(details_x, details_y);
                }
            }
        }
    }

    fn size(&self) -> (f32, f32) {
        let container_size = self.container.size();
        (container_size.0, container_size.1)
    }
}

struct ApLostAnimation {
    ap: u32,
    age: f32,
    max_age: f32,
}

struct ApGainAnimation {
    total_gain: u32,
    gained_so_far: u32,
    duration_per_ap: f32,
    age: f32,
}

#[derive(Default)]
pub struct ActionPointsRow {
    pub is_characters_turn: bool,
    pub current_ap: u32,
    pub reserved_and_hovered_ap: (i32, i32),
    max_ap: u32,
    cell_size: (f32, f32),
    pub padding: f32,
    style: Style,
    radius_factor: f32,
    pub hovered: Cell<bool>,
    gain_animation: Option<ApGainAnimation>,
    recently_lost_animation: Option<ApLostAnimation>,
}

pub fn gui_ap_row(cell_size: f32) -> ActionPointsRow {
    ActionPointsRow::new(
        (cell_size, cell_size),
        0.25,
        Style {
            bg_color: Some(BLACK),
            border: Some(Border {
                color: DARKGRAY,
                inner_rounding: Some(3.0),
                outer_rounding: Some((BLACK, 2.0)),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
}

impl ActionPointsRow {
    pub fn new(cell_size: (f32, f32), radius_factor: f32, style: Style) -> Self {
        Self {
            is_characters_turn: false,
            current_ap: 0,
            reserved_and_hovered_ap: (0, 0),
            max_ap: MAX_ACTION_POINTS,
            cell_size,
            radius_factor,
            padding: 3.0,
            style,
            hovered: Cell::new(false),
            gain_animation: None,
            recently_lost_animation: None,
        }
    }

    pub fn animate_gain(&mut self, total_gain: u32, duration: f32) {
        self.gain_animation = Some(ApGainAnimation {
            total_gain,
            gained_so_far: 0,
            duration_per_ap: duration / total_gain as f32,
            age: 0.0,
        });
    }

    pub fn animate_lost(&mut self, lost: u32, age: f32, max_age: f32) {
        self.recently_lost_animation = Some(ApLostAnimation {
            ap: lost,
            age,
            max_age,
        });
    }

    pub fn update(&mut self, elapsed: f32, sound_player: &SoundPlayer) {
        if let Some(animation) = &mut self.gain_animation {
            let prev = animation.gained_so_far;
            animation.age += elapsed;
            animation.gained_so_far =
                1 + (animation.age / animation.duration_per_ap).floor() as u32;
            if prev < animation.total_gain && animation.gained_so_far > prev {
                //dbg!(animation.gained_so_far);
                let sound = match animation.gained_so_far + (5 - animation.total_gain) {
                    1 => SoundId::Scale1,
                    2 => SoundId::Scale2,
                    3 => SoundId::Scale3,
                    4 => SoundId::Scale4,
                    _ => SoundId::Scale5,
                };
                sound_player.play(sound);
            }

            if animation.age > animation.duration_per_ap * animation.total_gain as f32 {
                self.gain_animation = None;
            }
        }

        if let Some(animation) = &mut self.recently_lost_animation {
            animation.age += elapsed;
            if animation.age > animation.max_age {
                self.recently_lost_animation = None;
            }
        }
    }
}

impl Drawable for ActionPointsRow {
    fn draw(&self, x: f32, y: f32) {
        assert!(self.current_ap <= self.max_ap);

        let size = self.size();
        //draw_rectangle(x, y, size.0, size.1, BLACK);
        self.style.draw_background(x, y, size);

        self.hovered
            .set(Rect::new(x, y, size.0, size.1).contains(mouse_position().into()));

        let mut x0 = (x + self.padding).floor();
        let y0 = (y + self.padding).floor();
        let r = (self.cell_size.1 * self.radius_factor).round();

        let (reserved_ap, hovered_ap) = self.reserved_and_hovered_ap;

        let num_recently_lost = self
            .recently_lost_animation
            .as_ref()
            .map(|a| a.ap)
            .unwrap_or(0);

        for i in 0..self.max_ap as i32 {
            let is_point_hovered = if hovered_ap >= 0 {
                ((self.current_ap as i32).saturating_sub(hovered_ap)..(self.current_ap as i32))
                    .contains(&i)
            } else {
                ((self.current_ap as i32)..((self.current_ap as i32) - hovered_ap)).contains(&i)
            };

            let mut overcomitted = false;
            let mut reserved = false;
            let mut available = false;
            let mut missing = false;
            let mut recently_lost = false;

            let mut currently_animated = None;
            if let Some(animation) = &self.gain_animation {
                currently_animated =
                    Some(self.current_ap - animation.total_gain + animation.gained_so_far - 1);
            }

            if reserved_ap >= 0 {
                if i < self.current_ap as i32 - reserved_ap {
                    available = true;
                } else if i < self.current_ap as i32 {
                    reserved = true;
                } else if i < (reserved_ap).max(hovered_ap) {
                    overcomitted = true;
                } else {
                    missing = true;

                    if (i as u32) < self.current_ap + num_recently_lost {
                        recently_lost = true;
                    }
                }
            } else {
                // A negative reserved_ap means that the player is about to make an action that will grant AP (such as
                // ending their turn)
                if i < self.current_ap as i32 {
                    available = true;
                } else if i < self.current_ap as i32 - reserved_ap {
                    reserved = true;
                } else {
                    missing = true;
                }
            }

            if available {
                let mut show = true;
                if let Some(currently_animated) = currently_animated {
                    show = (i as u32) <= currently_animated;
                }
                if show {
                    draw_circle(
                        x0 + self.cell_size.0 / 2.0,
                        y0 + self.cell_size.1 / 2.0,
                        r,
                        COL_GOLD,
                    );
                }
            } else if reserved {
                draw_circle(
                    x0 + self.cell_size.0 / 2.0,
                    y0 + self.cell_size.1 / 2.0,
                    r,
                    GRAY,
                );

                let alpha = oscillate_plateau(0.1, 0.2, 0.5, 0.0, 1.0);

                draw_circle(
                    x0 + self.cell_size.0 / 2.0,
                    y0 + self.cell_size.1 / 2.0,
                    r,
                    WHITE.with_alpha(alpha),
                );

                draw_circle_lines(
                    x0 + self.cell_size.0 / 2.0,
                    y0 + self.cell_size.1 / 2.0,
                    r * 0.8,
                    1.0,
                    Color::new(1.0, 1.0, 1.0, 1.0),
                );
            } else if missing {
                draw_circle(
                    x0 + self.cell_size.0 / 2.0,
                    y0 + self.cell_size.1 / 2.0,
                    r,
                    GRAY,
                );

                if recently_lost {
                    let recently_lost = self.recently_lost_animation.as_ref().unwrap();
                    let ratio = recently_lost.age / recently_lost.max_age;
                    draw_circle(
                        x0 + self.cell_size.0 / 2.0,
                        y0 + self.cell_size.1 / 2.0,
                        (1.5 - ratio) * r,
                        RED,
                    );
                }
            }

            if overcomitted {
                draw_circle(
                    x0 + self.cell_size.0 / 2.0,
                    y0 + self.cell_size.1 / 2.0,
                    r,
                    GRAY,
                );
                draw_circle_lines(
                    x0 + self.cell_size.0 / 2.0,
                    y0 + self.cell_size.1 / 2.0,
                    r,
                    2.0,
                    RED,
                );
            } else if is_point_hovered && !reserved {
                draw_circle_lines(
                    x0 + self.cell_size.0 / 2.0,
                    y0 + self.cell_size.1 / 2.0,
                    r,
                    3.0,
                    SKYBLUE,
                );
            }

            if currently_animated == Some(i as u32) {
                draw_circle_lines(
                    x0 + self.cell_size.0 / 2.0,
                    y0 + self.cell_size.1 / 2.0,
                    r,
                    4.0,
                    WHITE,
                );
            }

            x0 += self.cell_size.0;
        }

        self.style.draw_foreground(x, y, self.size());

        if reserved_ap > self.max_ap as i32 {
            let (w, h) = self.size();
            draw_rectangle_lines2(x, y, w, h, 2.0, RED);
        }
    }

    fn size(&self) -> (f32, f32) {
        (
            self.max_ap as f32 * self.cell_size.0 + self.padding * 2.0,
            self.cell_size.1 + self.padding * 2.0,
        )
    }
}

pub struct ResourceBar {
    pub current: u32,
    pub reserved_amount: u32,
    pub hovered_amount: u32,
    pub max: u32,
    pub color: Color,
    pub cell_size: (f32, f32),
    pub layout: LayoutDirection,
    pub hovered: Cell<bool>,
    gain_animation: Option<f32>,
}

impl ResourceBar {
    pub fn horizontal(max: u32, color: Color, size: (f32, f32)) -> Self {
        Self {
            current: max,
            reserved_amount: 0,
            hovered_amount: 0,
            max,
            color,
            cell_size: (size.0 / max as f32, size.1),
            layout: LayoutDirection::Horizontal,
            hovered: Cell::new(false),
            gain_animation: None,
        }
    }

    pub fn update(&mut self, elapsed: f32) {
        if let Some(animation) = &mut self.gain_animation {
            *animation -= elapsed;
            if *animation <= 0.0 {
                self.gain_animation = None;
            }
        }
    }
}

impl Drawable for ResourceBar {
    fn draw(&self, x: f32, y: f32) {
        assert!(self.current <= self.max);

        let cell_size = self.cell_size;
        let mut x0 = x;
        let mut y0 = y;

        let rect = match self.layout {
            LayoutDirection::Horizontal => {
                for i in 0..self.max {
                    if i < self.current {
                        draw_rectangle(x0, y0, cell_size.0, cell_size.1, self.color);
                        if i >= self.current.saturating_sub(self.reserved_amount) {
                            draw_rectangle(x0, y0, cell_size.0, cell_size.1, DARKGRAY);
                            let alpha = oscillate_plateau(0.1, 0.2, 0.5, 0.3, 0.8);
                            draw_rectangle(
                                x0,
                                y0,
                                cell_size.0,
                                cell_size.1,
                                Color::new(1.0, 1.0, 1.0, alpha),
                            );
                        } else if i >= self.current.saturating_sub(self.hovered_amount) {
                            draw_rectangle(
                                x0,
                                y0,
                                cell_size.0,
                                cell_size.1,
                                Color::new(1.0, 1.0, 1.0, 0.5),
                            );
                        }
                    } else {
                        if i < self.reserved_amount {
                            // Over-reserved!
                            draw_rectangle(x0, y0, cell_size.0, cell_size.1, COL_RED);
                        }
                    }

                    x0 += cell_size.0;
                }

                Rect::new(x, y, self.max as f32 * cell_size.0, cell_size.1)
            }
            LayoutDirection::Vertical => {
                for i in 0..self.max {
                    if i >= self.max - self.current {
                        draw_rectangle(x0, y0, cell_size.0, cell_size.1, self.color);
                        if i < self.max - self.current + self.reserved_amount {
                            draw_rectangle(
                                x0,
                                y0,
                                cell_size.0,
                                cell_size.1,
                                Color::new(1.0, 1.0, 1.0, 0.5),
                            );
                        }
                    }

                    if i > 0 {
                        let thick = if self.max < 8 {
                            true
                        } else {
                            (self.max - i) % 5 == 0
                        };

                        let (thickness, color, space) = if thick {
                            (2.0, BLACK, self.cell_size.0 * 0.14)
                        } else {
                            (1.0, DARKGRAY, self.cell_size.0 * 0.3)
                        };

                        draw_line(
                            x0 + space,
                            y0,
                            x0 + cell_size.0 - space,
                            y0,
                            thickness,
                            color,
                        );
                    }
                    y0 += cell_size.1;
                }

                Rect::new(x, y, cell_size.0, self.max as f32 * cell_size.1)
            }
        };

        //draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, 1.0, LIGHTGRAY);

        let texture = UI_RESOURCE_BAR_TEXTURE.get().unwrap();
        draw_texture(texture, rect.x - 3.0, rect.y, WHITE);

        if self.gain_animation.is_some() {
            draw_rectangle_lines2(rect.x, rect.y, rect.w, rect.h, 3.0, WHITE);
        }

        self.hovered.set(rect.contains(mouse_position().into()));
    }

    fn size(&self) -> (f32, f32) {
        match self.layout {
            LayoutDirection::Horizontal => (self.cell_size.0 * self.max as f32, self.cell_size.1),
            LayoutDirection::Vertical => (self.cell_size.0, self.cell_size.1 * self.max as f32),
        }
    }
}

pub struct LabelledResourceBar {
    list: Container,
    pub bar: Rc<RefCell<ResourceBar>>,
    value_text: Rc<RefCell<TextLine>>,
    max_value: u32,
    pub hovered: Cell<bool>,
}

impl LabelledResourceBar {
    pub fn new(current: u32, max: u32, color: Color, symbol: &'static str) -> Self {
        assert!(current <= max);

        let font = BIG_FONT.get().unwrap().clone();

        let cell_h = 10.0;
        let max_w = 70.0;
        let bar = Rc::new(RefCell::new(ResourceBar::horizontal(
            max,
            color,
            (max_w, cell_h),
        )));
        let cloned_bar = Rc::clone(&bar);

        let value_text = Rc::new(RefCell::new(TextLine::new(
            "".to_string(),
            12,
            COL_TEXT_REGULAR,
            Some(font.clone()),
        )));
        let cloned_value_text = Rc::clone(&value_text);

        let symbol_text_line = TextLine::new(
            format!(" |{}|", symbol),
            12,
            COL_TEXT_REGULAR,
            Some(font.clone()),
        );

        let list = Container {
            layout_dir: LayoutDirection::Horizontal,
            align: Align::End,
            margin: 5.0,
            children: vec![
                Element::RcRefCell(cloned_bar),
                Element::Text(symbol_text_line),
                Element::RcRefCell(cloned_value_text),
                //Element::Text(label_text),
            ],
            min_width: Some(40.0),
            ..Default::default()
        };

        let mut self_ = Self {
            list,
            bar,
            value_text,
            max_value: max,
            hovered: Cell::new(false),
        };

        self_.set_current(current);

        self_
    }

    pub fn update(&mut self, elapsed: f32) {
        self.bar.borrow_mut().update(elapsed);
    }

    pub fn animate_gain(&mut self, duration: f32) {
        self.bar.borrow_mut().gain_animation = Some(duration);
    }

    pub fn set_current(&mut self, value: u32) {
        assert!(value <= self.bar.borrow().max);
        self.bar.borrow_mut().current = value;
        self.value_text
            .borrow_mut()
            .set_string(format!("{}/{}", value, self.max_value,));
    }

    pub fn reset_hovered_and_reserved_amounts(&mut self) {
        let mut bar = self.bar.borrow_mut();
        bar.hovered_amount = 0;
        bar.reserved_amount = 0;
    }

    pub fn set_hovered_amount(&mut self, value: u32) {
        self.bar.borrow_mut().hovered_amount = value;
    }

    pub fn set_reserved_amount(&mut self, value: u32) {
        self.bar.borrow_mut().reserved_amount = value;
    }
}

impl Drawable for LabelledResourceBar {
    fn draw(&self, x: f32, y: f32) {
        if self.max_value > 0 {
            self.list.draw(x, y);
        }
        self.hovered.set(
            self.list
                .last_drawn_rectangle
                .get()
                .contains(mouse_position().into()),
        );
    }

    fn size(&self) -> (f32, f32) {
        if self.max_value > 0 {
            self.list.size()
        } else {
            (0.0, 0.0)
        }
    }
}

pub fn portrait_element(character: &Character, size: (f32, f32)) -> Element {
    let bg_texture = if character.player_controlled() {
        &PORTRAIT_BG_TEXTURE
    } else {
        &PORTRAIT_ENEMY_BG_TEXTURE
    };
    Element::Container(Container {
        children: vec![Element::Texture {
            texture: portrait_texture(character.portrait),
            dest_size: Some(size),
            rotate_quarters: 0,
        }],
        style: Style {
            bg_color: Some(DARKGRAY),
            border: Some(Border {
                color: Color::new(0.7, 0.7, 0.7, 1.0),
                double: Some((GRAY.with_alpha(0.5), 2.0)),
                ..Default::default()
            }),
            ..Default::default()
        },
        bg_texture: Some((bg_texture.get().unwrap().clone(), size)),
        ..Default::default()
    })
}

pub fn character_defense_section(character: &Character) -> Element {
    let simple_font = SIMPLE_FONT.get().unwrap();
    let big_font = BIG_FONT.get().unwrap();

    let defense_header: Element = Element::Text(TextLine::new(
        "Defenses",
        16,
        COL_TEXT_FADED,
        Some(simple_font.clone()),
    ));

    let defense_header_row = Element::Container(Container {
        layout_dir: LayoutDirection::Vertical,
        align: Align::Center,
        style: Style {
            bg_color: Some(Color::new(1.0, 1.0, 1.0, 0.1)),
            padding: 2.0,
            ..Default::default()
        },
        min_width: Some(150.0),
        children: vec![defense_header],
        ..Default::default()
    });

    let mut defense_cells = vec![];
    for (label, value, contribution_from_conditions, icon, tooltip_lines) in [
        (
            "Toughness",
            character.toughness(),
            character.defense_from_conditions(DefenseType::Toughness),
            "<toughness>",
            &["Protection against physical harm that can't be dodged."][..],
        ),
        (
            "Evasion",
            character.evasion(),
            character.defense_from_conditions(DefenseType::Evasion),
            "<evasion>",
            &["Protection against melee attacks and projectiles."][..],
        ),
        (
            "Will",
            character.will(),
            character.defense_from_conditions(DefenseType::Will),
            "<will>",
            &["Protection against non-physical harm."][..],
        ),
    ] {
        let label_line =
            TextLine::new(label, 16, LIGHTGRAY, Some(simple_font.clone())).with_depth(BLACK, 1.0);
        let color = if contribution_from_conditions < 0 {
            COL_PENALTY
        } else if contribution_from_conditions > 0 {
            COL_BONUS
        } else {
            WHITE
        };
        let value_line = TextLine::new(
            format!("|{}| {}", icon, value),
            12,
            color,
            Some(big_font.clone()),
        )
        .with_depth(BLACK, 2.0);
        let cell = Element::Container(Container {
            layout_dir: LayoutDirection::Vertical,
            align: Align::Center,
            margin: 13.0,
            children: vec![Element::Text(label_line), Element::Text(value_line)],
            tooltip: Some(SimpleTooltip::new(
                format!("{} |{}|", label, icon),
                tooltip_lines.iter().map(|s| s.to_string()).collect(),
                vec![],
            )),
            ..Default::default()
        });
        defense_cells.push(cell);
    }

    let defense_row = Element::Container(Container {
        layout_dir: LayoutDirection::Horizontal,
        margin: 20.0,
        children: defense_cells,
        ..Default::default()
    });

    Element::Container(Container {
        layout_dir: LayoutDirection::Vertical,
        children: vec![defense_header_row, Element::Empty(0.0, 11.0), defense_row],
        align: Align::Center,
        ..Default::default()
    })
}
