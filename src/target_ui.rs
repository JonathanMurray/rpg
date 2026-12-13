use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    vec,
};

use macroquad::{
    color::{Color, BLACK, DARKGRAY, GRAY, LIGHTGRAY, SKYBLUE, WHITE},
    math::Rect,
    text::Font,
    texture::Texture2D,
};

use crate::{
    action_button::{
        draw_button_tooltip, passive_skill_tooltip, ActionButton, ButtonAction, ButtonContext,
        ButtonHovered, InternalUiEvent,
    },
    base_ui::{
        character_name_color, table, Align, Border, Container, Drawable, Element, LayoutDirection,
        SimpleTooltip, Style, TableCell, TableStyle, TextLine,
    },
    conditions_ui::ConditionsList,
    core::{
        ActorRollAttribute, BaseAction, Character, CharacterId, Goodness, HandType,
        NumberedResource, RollInstruction,
    },
    game_ui_components::{
        character_defense_section, gui_ap_row, portrait_element, ActionPointsRow, ResourceBar,
    },
    resources::{portrait_texture, PortraitId},
    util::{plus_minus, COL_TEXT_REGULAR},
};

const BG_COLOR: Color = Color::new(0.1, 0.1, 0.1, 0.95);

pub struct TargetUi {
    target: Option<Rc<Character>>,
    big_font: Font,
    simple_font: Font,

    container: Container,

    //action: Option<(String, Vec<(&'static str, Goodness)>, bool)>,
    button_events: Rc<RefCell<Vec<InternalUiEvent>>>,
    hovered_btn: RefCell<Option<(u32, (f32, f32))>>,
    buttons: HashMap<u32, Rc<RefCell<ActionButton>>>,
    pub last_drawn_rectangle: Cell<Rect>,
}

impl TargetUi {
    pub fn new(big_font: Font, simple_font: Font) -> Self {
        Self {
            target: Default::default(),
            big_font,
            simple_font,
            container: Container::default(),
            //action: None,
            button_events: Default::default(),
            hovered_btn: Default::default(),
            buttons: Default::default(),
            last_drawn_rectangle: Default::default(),
        }
    }

    pub fn hovered_action(&self) -> Option<ButtonAction> {
        let hovered_btn = *self.hovered_btn.borrow();
        hovered_btn.map(|(btn_id, _)| {
            let btn = self.buttons.get(&btn_id).unwrap();
            btn.borrow().action_tooltip.action
        })
    }

    pub fn rebuild_character_ui(&mut self) {
        if let Some(target) = self.target.take() {
            self.set_character(Some(&target));
        }
    }

    pub fn clear_character_if_dead(&mut self) {
        if let Some(character) = &self.target {
            if character.is_dead() {
                self.target = None;
                *self.hovered_btn.borrow_mut() = None;
            }
        }
    }

    pub fn get_character_id(&self) -> Option<CharacterId> {
        self.target.as_ref().map(|ch| ch.id())
    }

    pub fn set_character(&mut self, character: Option<&Rc<Character>>) {
        if let Some(char) = character {
            self.target = Some(Rc::clone(char));
            let name_color = character_name_color(&char.name);
            let mut name_text_line =
                TextLine::new(&char.name, 24, name_color, Some(self.big_font.clone()));
            name_text_line.set_depth(GRAY, 1.0);
            name_text_line.set_min_height(20.0);

            let mut action_points_row = gui_ap_row(16.0);

            action_points_row.current_ap = char.action_points.current();

            let text_color = COL_TEXT_REGULAR;
            let font_size = 12;

            let health_text = TextLine::new(
                format!("|<heart>| {}/{}", char.health.current(), char.health.max()),
                font_size,
                text_color,
                Some(self.big_font.clone()),
            );
            let mut resource_texts = vec![Element::Text(health_text)];

            let extra_stats: &[(&'static str, &NumberedResource)] = if char.player_controlled() {
                &[("<stamina>", &char.stamina), ("<mana>", &char.mana)]
            } else {
                &[("<mana>", &char.mana)]
            };

            for (icon, stat) in extra_stats {
                if stat.max() > 0 {
                    let text = TextLine::new(
                        format!("|{}| {}/{}", icon, stat.current(), stat.max()),
                        font_size,
                        text_color,
                        Some(self.big_font.clone()),
                    );
                    resource_texts.push(Element::Text(text));
                }
            }

            if !char.player_controlled() {
                if char.protection_from_armor() > 0 {
                    let text = TextLine::new(
                        format!("|<shield>| {}", char.armor_str()),
                        font_size,
                        text_color,
                        Some(self.big_font.clone()),
                    );
                    resource_texts.push(Element::Text(text));
                }
            }

            let resource_row = Container {
                layout_dir: LayoutDirection::Horizontal,
                children: resource_texts,
                margin: 10.0,
                ..Default::default()
            };

            let portrait = portrait_element(&char, (96.0, 120.0));

            let mut action_rows = vec![];
            let mut passives_section = None;
            let mut bot_using_spells = false;

            self.buttons.clear();
            if !char.player_controlled() {
                let mut next_btn_id = 0;
                let mut new_btn = |action| {
                    let mut btn = ActionButton::new(
                        action,
                        Some(Rc::clone(&self.button_events)),
                        next_btn_id,
                        Some(Rc::clone(char)),
                    );
                    next_btn_id += 1;

                    btn.set_parent_bg_color(BG_COLOR);
                    btn.context = Some(ButtonContext::TargetUi);
                    btn
                };

                let mut buttons: Vec<Element> = vec![];
                let mut passive_children: Vec<Element> = vec![];

                let btn = new_btn(ButtonAction::Action(BaseAction::Move));
                let id = btn.id;
                let btn = Rc::new(RefCell::new(btn));
                buttons.push(Element::RcRefCell(btn.clone()));
                self.buttons.insert(id, btn);

                if let Some(attack) = char.attack_action() {
                    let btn = new_btn(ButtonAction::Action(BaseAction::Attack(attack)));
                    let id = btn.id;
                    let btn = Rc::new(RefCell::new(btn));
                    buttons.push(Element::RcRefCell(btn.clone()));
                    self.buttons.insert(id, btn);
                }
                for e in char.known_attack_enhancements.borrow().iter() {
                    let btn = new_btn(ButtonAction::AttackEnhancement(*e));
                    let id = btn.id;
                    let btn = Rc::new(RefCell::new(btn));
                    buttons.push(Element::RcRefCell(btn.clone()));
                    self.buttons.insert(id, btn);
                }
                for ability in char.known_abilities() {
                    if matches!(
                        ability.roll,
                        Some(RollInstruction::RollWithAttribute(
                            ActorRollAttribute::Spell
                        ))
                    ) {
                        bot_using_spells = true;
                    }
                    let btn = new_btn(ButtonAction::Action(BaseAction::UseAbility(ability)));

                    if let Some(channeled) = char.channeled_ability.borrow().as_ref() {
                        if channeled.use_ability.ability.id == ability.id {
                            btn.channeled.set(true);
                        }
                    }

                    let id = btn.id;
                    let btn = Rc::new(RefCell::new(btn));
                    buttons.push(Element::RcRefCell(btn.clone()));
                    self.buttons.insert(id, btn);
                }
                for skill in char.known_passive_skills.borrow().iter() {
                    let btn = new_btn(ButtonAction::Passive(*skill));
                    let id = btn.id;
                    let btn = Rc::new(RefCell::new(btn));
                    //passive_children.push(Element::RcRefCell(btn.clone()));

                    let mut text_line = TextLine::new(
                        skill.name(),
                        12,
                        COL_TEXT_REGULAR,
                        Some(self.big_font.clone()),
                    );
                    text_line.set_padding(3.0, 7.0);
                    let t = passive_skill_tooltip(skill);
                    text_line.tooltip = Some(t.to_simple_tooltip());
                    text_line.hover_bg_color = Some(WHITE.with_alpha(0.1));
                    passive_children.push(Element::Text(text_line));

                    self.buttons.insert(id, btn);
                }

                let btn_margin = 4.0;
                while buttons.len() > 3 {
                    action_rows.push(Element::Container(Container {
                        layout_dir: LayoutDirection::Horizontal,
                        margin: btn_margin,
                        children: buttons.drain(0..3).collect(),
                        ..Default::default()
                    }));
                }
                if !buttons.is_empty() {
                    action_rows.push(Element::Container(Container {
                        layout_dir: LayoutDirection::Horizontal,
                        margin: btn_margin,
                        children: buttons,
                        ..Default::default()
                    }));
                }

                if !passive_children.is_empty() {
                    passives_section = Some(Element::Container(Container {
                        layout_dir: LayoutDirection::Vertical,
                        margin: 3.0,
                        children: passive_children,
                        style: Style {
                            padding: 2.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    }));
                }
            }

            let mut centered_items = vec![
                Element::Empty(1.0, 4.0),
                Element::Text(name_text_line),
                Element::Empty(1.0, 8.0),
                portrait,
                Element::Empty(1.0, 8.0),
                Element::Container(resource_row),
                Element::Empty(1.0, 4.0),
                Element::Box(Box::new(action_points_row)),
                Element::Empty(1.0, 12.0),
                character_defense_section(char),
                Element::Empty(1.0, 4.0),
            ];

            if !char.player_controlled() {
                let mut stats_text = String::new();
                if let Some(s) = char.weapon_damage_str(HandType::MainHand) {
                    let (value, goodness) = char.attack_modifier_stat(HandType::MainHand);
                    let attack_mod = goodness.tag_text(&value);
                    stats_text.push_str(&format!("|<sword>| {}   |<red_dice>| {}", s, attack_mod));
                }

                if bot_using_spells {
                    let (value, goodness) = char.spell_modifier_stat();
                    let spell_mod = goodness.tag_text(&value);
                    stats_text.push_str(&format!("   |<blue_dice>| {}", spell_mod));
                }

                let stats_line = Element::Text(TextLine::new(
                    stats_text,
                    font_size,
                    text_color,
                    Some(self.big_font.clone()),
                ));
                centered_items.push(Element::Empty(1.0, 12.0));
                centered_items.push(stats_line);
                centered_items.push(Element::Empty(1.0, 12.0));
            }

            let centered_section = Container {
                layout_dir: LayoutDirection::Vertical,
                align: Align::Center,
                children: centered_items,
                margin: 3.0,

                ..Default::default()
            };

            let mut sections = vec![Element::Container(centered_section)];

            for row in action_rows {
                sections.push(row);
            }
            if let Some(section) = passives_section {
                sections.push(section);
            }

            if !char.condition_infos().is_empty() {
                let conditions_list = ConditionsList::new(char.condition_infos());

                sections.push(Element::Box(Box::new(conditions_list)));
            }

            self.container = Container {
                layout_dir: LayoutDirection::Vertical,
                align: Align::Start,
                children: sections,
                margin: 15.0,
                style: Style {
                    bg_color: Some(BG_COLOR),
                    border: Some(Border {
                        color: LIGHTGRAY,
                        inner_rounding: Some(6.0),
                        double: Some((DARKGRAY, 2.0)),
                        corner_ornamentation: Some((DARKGRAY, 4.0, 5.0)),
                        ..Default::default()
                    }),
                    padding: 10.0,
                    ..Default::default()
                },
                border_between_children: Some(GRAY.with_alpha(0.5)),

                ..Default::default()
            }
        } else {
            self.target = None;
            *self.hovered_btn.borrow_mut() = None;
        }
    }
}

impl TargetUi {
    pub fn draw(&self, x: f32, y: f32) {
        if self.target.is_some() {
            let (w, h) = self.container.draw(x, y);
            self.container.draw_tooltips(x, y);

            self.last_drawn_rectangle.set(Rect { x, y, w, h });
        } else {
            self.last_drawn_rectangle.set(Rect {
                x,
                y,
                w: 0.0,
                h: 0.0,
            });
        }

        for event in self.button_events.borrow_mut().drain(..) {
            match event {
                InternalUiEvent::ButtonHovered(ButtonHovered {
                    id,
                    action,
                    hovered_pos,
                    ..
                }) => {
                    if let Some(pos) = hovered_pos {
                        *self.hovered_btn.borrow_mut() = Some((id, pos));
                    } else {
                        let mut was_hovered = false;
                        if let Some(existing) = self.hovered_btn.borrow_mut().as_ref() {
                            if existing.0 == id {
                                was_hovered = true;
                            }
                        }

                        if was_hovered {
                            *self.hovered_btn.borrow_mut() = None;
                        }
                    }
                }
                InternalUiEvent::ButtonClicked { .. } => {}
                InternalUiEvent::ButtonInvalidClicked { .. } => {}
            }
        }

        if let Some((id, pos)) = self.hovered_btn.borrow().as_ref() {
            if let Some(btn) = self.buttons.get(id) {
                btn.borrow().draw_tooltip(*pos);
            } else {
                // used to be a panic. Panicked 6/12-2026, on mage map; unclear how
                println!(
                    "WARN: Missing button ID {}. Buttons: {:?}",
                    id,
                    &self.buttons.keys()
                )
            }
        }
    }

    pub fn size(&self) -> (f32, f32) {
        self.container.size()
    }
}
