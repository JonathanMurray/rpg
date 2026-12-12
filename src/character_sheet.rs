use std::cell::{Cell, RefCell};
use std::process::id;
use std::rc::Rc;

use macroquad::color::{DARKBLUE, DARKGRAY, GRAY, SKYBLUE};

use macroquad::input::{
    is_mouse_button_down, is_mouse_button_pressed, mouse_position, MouseButton,
};
use macroquad::math::Rect;
use macroquad::shapes::draw_rectangle;
use macroquad::text::{measure_text, TextParams};
use macroquad::texture::Texture2D;
use macroquad::ui::widgets::Texture;
use macroquad::window::{screen_height, screen_width};
use macroquad::{
    color::{Color, BLACK, LIGHTGRAY, WHITE},
    text::Font,
};

use crate::base_ui::{draw_text_crisp, Border, Drawable};
use crate::conditions_ui::ConditionsList;
use crate::core::{
    ActionTarget, ChangedEquipmentMessage, ChangedEquipmentSignal, EquipmentEntry,
    EquipmentSlotRole,
};
use crate::drawing::draw_cross;
use crate::equipment_ui::{EquipmentConsumption, EquipmentDrag, EquipmentSection};
use crate::game_ui::{draw_rectangle_lines2, ConfiguredAction, UiState};
use crate::game_ui_components::portrait_element;
use crate::resources::{
    portrait_texture, BIG_FONT, PORTRAITS_TEXTURE, SIMPLE_FONT, UI_ARROW_TEXTURE,
    UI_SPELLBOOK_TEXTURE,
};
use crate::sounds::{SoundId, SoundPlayer};
use crate::stats_ui::{build_character_stats_table, CharacterStatsTable};
use crate::util::COL_TEXT_REGULAR;
use crate::{
    action_button::ActionButton,
    base_ui::{Align, Container, ContainerScroll, Element, LayoutDirection, Style, TextLine},
    core::Character,
};

pub struct CharacterSheet {
    pub screen_position: Rc<RefCell<(f32, f32)>>,
    sheet_dragged_offset: Cell<Option<(f32, f32)>>,

    equipment_changed: Rc<ChangedEquipmentSignal>,
    conditions_changed: Rc<Cell<bool>>,
    equipment_section: Rc<RefCell<EquipmentSection>>,
    stats_table: Rc<RefCell<CharacterStatsTable>>,

    container: Container,
    top_bar_h: f32,

    pub drag: Rc<RefCell<Option<EquipmentDrag>>>,
    pub conditions_list: Rc<RefCell<ConditionsList>>,
    sound_player: SoundPlayer,
}

pub const CHARACTER_SHEET_BG_COLOR: Color = Color::new(0.00, 0.3, 0.4, 1.00);

impl CharacterSheet {
    pub fn rect(&self) -> Rect {
        let pos = self.screen_position.borrow();
        let size = self.container_size();
        Rect::new(pos.0, pos.1, size.0, size.1)
    }

    pub fn new(
        character: Rc<Character>,
        attack_button: Option<Rc<ActionButton>>,
        reaction_buttons: Vec<Rc<ActionButton>>,
        attack_enhancement_buttons: Vec<Rc<ActionButton>>,
        ability_buttons: Vec<(Rc<ActionButton>, Vec<Rc<ActionButton>>)>,
        passive_skill_buttons: Vec<Rc<ActionButton>>,
        conditions_list: ConditionsList,
        screen_position: Rc<RefCell<(f32, f32)>>,
        sound_player: SoundPlayer,
    ) -> Self {
        let simple_font = SIMPLE_FONT.get().unwrap();
        let big_font = BIG_FONT.get().unwrap();

        let spell_book = build_spell_book(
            attack_button,
            reaction_buttons,
            attack_enhancement_buttons,
            ability_buttons,
            passive_skill_buttons,
            450.0,
        );

        let col_header = |text: &str, texture: Option<Texture2D>| {
            let mut children = vec![Element::Text(
                TextLine::new(text, 12, WHITE, Some(big_font.clone())).with_depth(BLACK, 1.0),
            )];
            if let Some(texture) = texture {
                children.push(Element::texture(texture));
            }
            Element::Container(Container {
                children,
                margin: 10.0,
                align: Align::Center,
                min_height: Some(32.0),
                ..Default::default()
            })
        };

        let skills_column = Element::Container(Container {
            layout_dir: LayoutDirection::Vertical,
            margin: 5.0,
            align: Align::Center,
            style: Style {
                padding: 10.0,
                ..Default::default()
            },
            children: vec![
                col_header("Skills", Some(UI_SPELLBOOK_TEXTURE.get().unwrap().clone())),
                Element::Container(spell_book),
            ],
            ..Default::default()
        });

        let conditions_list = Rc::new(RefCell::new(conditions_list));

        let stats_table = Rc::new(RefCell::new(build_character_stats_table(Rc::clone(
            &character,
        ))));

        let stats_column = Element::Container(Container {
            layout_dir: LayoutDirection::Vertical,
            margin: 5.0,
            align: Align::Center,
            style: Style {
                padding: 10.0,
                ..Default::default()
            },
            children: vec![
                col_header("Stats", None),
                Element::RcRefCell(stats_table.clone()),
                Element::Empty(0.0, 10.0),
                Element::RcRefCell(conditions_list.clone()),
            ],
            ..Default::default()
        });

        let equipment_section = Rc::new(RefCell::new(EquipmentSection::new(
            simple_font,
            &character,
            false,
            sound_player.clone(),
        )));

        let equipment_column = Element::Container(Container {
            layout_dir: LayoutDirection::Vertical,
            margin: 2.0,
            align: Align::Center,
            style: Style {
                padding: 10.0,
                ..Default::default()
            },
            children: vec![
                portrait_element(&character, (64.0, 80.0)),
                col_header("Equipment", None),
                Element::RcRefCell(equipment_section.clone()),
            ],
            ..Default::default()
        });

        let contents = Element::Container(Container {
            layout_dir: LayoutDirection::Horizontal,
            margin: 15.0,
            style: Style {
                bg_color: Some(CHARACTER_SHEET_BG_COLOR),
                padding: 10.0,
                border: Some(Border {
                    color: BLACK,
                    inner_rounding: Some(5.0),
                    ..Default::default()
                }),
                ..Default::default()
            },
            children: vec![skills_column, stats_column, equipment_column],
            ..Default::default()
        });

        let container = Container {
            layout_dir: LayoutDirection::Vertical,
            align: Align::Center,
            border_between_children: Some(LIGHTGRAY),
            margin: 8.0,
            style: Style {
                padding: 3.0,
                bg_color: Some(BLACK),
                ..Default::default()
            },
            children: vec![
                Element::Text(
                    TextLine::new(&character.name, 24, SKYBLUE, Some(big_font.clone()))
                        .with_depth(GRAY, 1.0)
                        .with_padding(10.0, 10.0),
                ),
                contents,
            ],
            ..Default::default()
        };

        let top_bar_h = container.children[0].size().1;

        let equipment_changed = character.listen_to_changed_equipment();
        let conditions_changed = character.listen_to_changed_conditions();

        *screen_position.borrow_mut() = (screen_width() / 2.0 - container.size().0 / 2.0, 300.0);

        Self {
            container,
            top_bar_h,
            screen_position,
            sheet_dragged_offset: Cell::new(None),
            equipment_changed,
            conditions_changed,

            equipment_section,
            stats_table,

            drag: Default::default(),
            conditions_list,
            sound_player,
        }
    }

    pub fn draw(
        &mut self,
        ui_state: &mut UiState,
        is_active_character: bool,
    ) -> CharacterSheetOutcome {
        if let Some(msg) = self.equipment_changed.read() {
            //dbg!(msg);
            println!("CHAR EQUIPMENT CHANGED. UPDATING CHARACTER SHEET...");

            if matches!(msg, ChangedEquipmentMessage::AffectedEquipped) {
                self.sound_player.play(SoundId::MetalEquipment);
            }

            self.equipment_section
                .borrow_mut()
                .repopulate_character_equipment();

            self.stats_table.borrow_mut().rebuild();
        }
        if self.conditions_changed.take() {
            println!("CHAR CONDITIONS CHANGED; UPDATING STATS TABLE");

            self.stats_table.borrow_mut().rebuild();
        }

        let (x, y) = *self.screen_position.borrow();
        let (w, h) = self.container.draw(x, y);
        let clicked_close = self.draw_close_button(x, y);

        let (mouse_x, mouse_y) = mouse_position();

        if let Some((x_offset, y_offset)) = self.sheet_dragged_offset.get() {
            if is_mouse_button_down(MouseButton::Left) {
                let new_x = (mouse_x - x_offset).max(0.0).min(screen_width() - w);
                let new_y = (mouse_y - y_offset).max(0.0).min(screen_height() - h);
                *self.screen_position.borrow_mut() = (new_x, new_y);
            } else {
                self.sheet_dragged_offset.set(None);
            }
        }
        if is_mouse_button_pressed(MouseButton::Left)
            && (x..x + w).contains(&mouse_x)
            && (y..y + self.top_bar_h).contains(&mouse_y)
        {
            self.sheet_dragged_offset
                .set(Some((mouse_x - x, mouse_y - y)));
        }

        if clicked_close {
            self.sheet_dragged_offset.set(None);
        }

        let is_allowed_to_change_equipment = is_active_character
            && matches!(
                ui_state,
                UiState::ConfiguringAction(..) | UiState::ChoosingAction
            );
        let is_allowed_to_use_consumable = matches!(
            ui_state,
            UiState::ConfiguringAction(..) | UiState::ChoosingAction
        );

        let mut requested_consume_equipment = None;

        if let UiState::ConfiguringAction(ConfiguredAction::UseAbility {
            equipment_idx_to_consume: Some(idx),
            ..
        }) = ui_state
        {
            requested_consume_equipment = Some(EquipmentConsumption {
                equipment_idx: *idx,
            });
        };

        let outcome = self
            .equipment_section
            .borrow_mut()
            .handle_equipment_drag_and_consumption(
                *self.drag.borrow(),
                requested_consume_equipment,
                is_allowed_to_change_equipment,
            );

        let mut changed_state_or_drag = false;

        if outcome.equipment_drag != *self.drag.borrow() {
            *self.drag.borrow_mut() = outcome.equipment_drag;

            if let Some(EquipmentDrag {
                to_idx: Some(..), ..
            }) = outcome.equipment_drag
            {
                assert!(is_allowed_to_change_equipment);
                *ui_state = UiState::ConfiguringAction(ConfiguredAction::ChangeEquipment {
                    drag: Rc::clone(&self.drag),
                });
            }
            // We may have changed the drag that's shared (through Rc) with the UiState,
            // or we may have enabled/disabled arrows which requires a refresh of an open activity popup
            changed_state_or_drag = true;
        }
        if outcome.requested_consumption != requested_consume_equipment {
            dbg!(outcome.requested_consumption, requested_consume_equipment);
            *self.drag.borrow_mut() = None;
            if outcome.requested_consumption.is_some() && is_allowed_to_use_consumable
                || outcome.requested_consumption.is_none()
            {
                if let Some(consumption) = outcome.requested_consumption {
                    println!(
                        "Character sheet changed the UI state to 'use ability from equipment'"
                    );
                    let idx = consumption.equipment_idx;
                    let equipment_entry = self.equipment_section.borrow().equipment_slots[idx]
                        .borrow()
                        .content
                        .as_ref()
                        .unwrap()
                        .equipment;
                    let ability = match equipment_entry {
                        EquipmentEntry::Consumable(stack) => stack.consumable.ability,
                        unexpected => panic!("Unexpected: {:?}", unexpected),
                    };

                    *ui_state = UiState::ConfiguringAction(ConfiguredAction::UseAbility {
                        ability,
                        selected_enhancements: vec![],
                        selected_sub_ability: None,
                        target: ActionTarget::None,
                        equipment_idx_to_consume: Some(idx),
                    });
                } else {
                    *ui_state =
                        UiState::ConfiguringAction(ConfiguredAction::SelectConsumableFromInventory);
                }

                changed_state_or_drag = true;
            }
        }

        self.container.draw_tooltips(x, y);

        CharacterSheetOutcome {
            clicked_close,
            changed_state_or_drag,
        }
    }

    pub fn container_size(&self) -> (f32, f32) {
        self.container.size()
    }

    fn draw_close_button(&self, x: f32, y: f32) -> bool {
        let container_size = self.container.size();

        let button_size = (20.0, 20.0);
        let button_margin = 5.0;

        let btn_x = x + container_size.0 - button_margin - button_size.0;
        let btn_y = y + button_margin;
        let btn_w = button_size.0;
        let btn_h = button_size.1;

        let (mouse_x, mouse_y) = mouse_position();

        let hover =
            (btn_x..btn_x + btn_w).contains(&mouse_x) && (btn_y..btn_y + btn_h).contains(&mouse_y);

        let bg_color = DARKGRAY;
        draw_rectangle(btn_x, btn_y, btn_w, btn_h, bg_color);

        let cross_color = LIGHTGRAY;
        draw_cross(btn_x, btn_y, btn_w, btn_h, cross_color, 1.0, 2.0);
        if hover {
            draw_rectangle_lines2(btn_x, btn_y, btn_w, btn_h, 2.0, WHITE);
        } else {
            draw_rectangle_lines2(btn_x, btn_y, btn_w, btn_h, 1.0, cross_color);
        }

        hover && is_mouse_button_pressed(MouseButton::Left)
    }

    pub fn resolve_drag_to_slots(
        &self,
        drag: EquipmentDrag,
    ) -> (EquipmentSlotRole, EquipmentSlotRole) {
        self.equipment_section.borrow().resolve_drag_to_slots(drag)
    }

    pub fn describe_requested_equipment_change(&self, drag: EquipmentDrag) -> String {
        self.equipment_section
            .borrow()
            .describe_requested_equipment_change(drag)
    }
}

pub fn build_spell_book(
    attack_button: Option<Rc<ActionButton>>,
    reaction_buttons: Vec<Rc<ActionButton>>,
    attack_enhancement_buttons: Vec<Rc<ActionButton>>,
    ability_buttons: Vec<(Rc<ActionButton>, Vec<Rc<ActionButton>>)>,
    passive_skill_buttons: Vec<Rc<ActionButton>>,
    max_height: f32,
) -> Container {
    let simple_font = SIMPLE_FONT.get().unwrap();
    let mut spell_book = Container {
        layout_dir: LayoutDirection::Vertical,
        margin: 8.0,
        children: vec![],
        scroll: Some(ContainerScroll::new(40.0)),
        max_height: Some(max_height),
        style: Style {
            padding: 10.0,
            border: Some(Border {
                color: GRAY,
                double: Some((GRAY.with_alpha(0.5), 3.0)),
                ..Default::default()
            }),
            bg_color: Some(BLACK.with_alpha(0.2)),
            ..Default::default()
        },
        // To maintain alignment when switching between different characters' character sheet, and their spellbook contents differ in width
        min_width: Some(360.0),
        ..Default::default()
    };

    let arrow_texture = UI_ARROW_TEXTURE.get().unwrap();

    let arrow_element = || Element::Texture {
        texture: arrow_texture.clone(),
        dest_size: None,
        rotate_quarters: 3,
    };

    let btn_header_col = COL_TEXT_REGULAR;

    if !reaction_buttons.is_empty() {
        let row = buttons_row(
            reaction_buttons
                .into_iter()
                .map(|btn| Element::Rc(btn))
                .collect(),
        );

        spell_book.children.push(Element::Text(TextLine::new(
            "Reactions",
            16,
            btn_header_col,
            Some(simple_font.clone()),
        )));
        spell_book.children.push(row);
    }

    if let Some(attack_button) = attack_button {
        spell_book.children.push(Element::Text(TextLine::new(
            "Attack",
            16,
            btn_header_col,
            Some(simple_font.clone()),
        )));

        let mut row_elements = vec![Element::Rc(attack_button)];
        if !attack_enhancement_buttons.is_empty() {
            row_elements.push(arrow_element());
        }
        for btn in attack_enhancement_buttons {
            row_elements.push(Element::Rc(btn));
        }
        let row = buttons_row(row_elements);

        spell_book.children.push(row);
    }

    for (ability_btn, enhancement_buttons) in ability_buttons.into_iter() {
        let ability = ability_btn.action_tooltip.action.unwrap_ability();
        spell_book.children.push(Element::Text(TextLine::new(
            ability.name,
            16,
            btn_header_col,
            Some(simple_font.clone()),
        )));

        let mut row_elements = vec![Element::Rc(ability_btn.clone())];
        if !enhancement_buttons.is_empty() {
            row_elements.push(arrow_element());
        }
        for enhancement_btn in enhancement_buttons {
            row_elements.push(Element::Rc(enhancement_btn.clone()));
        }
        let ability_row = buttons_row(row_elements);
        spell_book.children.push(ability_row);
    }

    if !passive_skill_buttons.is_empty() {
        let row = buttons_row(
            passive_skill_buttons
                .into_iter()
                .map(|btn| Element::Rc(btn))
                .collect(),
        );

        spell_book.children.push(Element::Text(TextLine::new(
            "Passives",
            16,
            btn_header_col,
            Some(simple_font.clone()),
        )));
        spell_book.children.push(row);
    }

    spell_book
}

pub struct MoneyText {
    pub character: Rc<Character>,
    pub font: Font,
}

impl MoneyText {
    fn text(&self) -> String {
        format!("Party gold: {}", self.character.party_money())
    }
}

const MONEY_FONT_SIZE: u16 = 16;

impl Drawable for MoneyText {
    fn draw(&self, x: f32, y: f32) {
        let text_dim = measure_text(&self.text(), Some(&self.font), MONEY_FONT_SIZE, 1.0);
        draw_text_crisp(
            &self.text(),
            x,
            y + text_dim.offset_y,
            TextParams {
                font: Some(&self.font),
                font_size: MONEY_FONT_SIZE,
                color: LIGHTGRAY,
                ..Default::default()
            },
        );
    }

    fn size(&self) -> (f32, f32) {
        let text_dim = measure_text(&self.text(), Some(&self.font), MONEY_FONT_SIZE, 1.0);
        (text_dim.width, text_dim.height)
    }
}

#[derive(Debug)]
pub struct CharacterSheetOutcome {
    pub clicked_close: bool,
    pub changed_state_or_drag: bool,
}

fn buttons_row(buttons: Vec<Element>) -> Element {
    Element::Container(Container {
        layout_dir: LayoutDirection::Horizontal,
        margin: 5.0,
        children: buttons,
        align: Align::Center,
        ..Default::default()
    })
}
