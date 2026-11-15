use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use macroquad::{
    color::{Color, BLACK, GRAY, LIGHTGRAY, ORANGE, WHITE, YELLOW},
    input::{is_mouse_button_pressed, mouse_position, MouseButton},
    math::Rect,
    shapes::{draw_rectangle, draw_rectangle_ex, DrawRectangleParams},
    text::{measure_text, Font, TextParams},
    texture::Texture2D,
    time::get_frame_time,
    window::{clear_background, next_frame},
};

use crate::{
    action_button::{
        draw_button_tooltip, ActionButton, ButtonAction, ButtonHovered, ButtonSelected,
        InternalUiEvent,
    },
    base_ui::{
        draw_text_crisp, Align, Container, Drawable, Element, LayoutDirection, Style, TextLine,
    },
    core::{
        Ability, AbilityEnhancement, AttackEnhancement, BaseAction, ChangedEquipmentSignal,
        Character, OnAttackedReaction, OnHitReaction, Party, WeaponType,
    },
    data::{
        natures_blessing, quick_attack, PassiveSkill, BRACE, CRIPPLING_SHOT, FIREBALL,
        HEALING_NOVA, LUNGE_ATTACK, MIND_BLAST, OVERWHELMING, RAGE, SCREAM, SHACKLED_MIND,
        SIDE_STEP, SMITE, SWEEP_ATTACK,
    },
    non_combat_ui::{NonCombatCharacterUi, PortraitRow},
    resources::{EquipmentIconId, PortraitId},
    sounds::SoundPlayer,
    util::{screen_size, select_n_random},
};

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum Learning {
    Ability(&'static Ability),
    OnAttackedReaction(OnAttackedReaction),
    OnHitReaction(OnHitReaction),
    AttackEnhancement(AttackEnhancement),
    AbilityEnhancement(&'static AbilityEnhancement),
    Passive(PassiveSkill),
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Reward {
    pub learning: Learning,
    pub money: u32,
}

struct RewardButton {
    action_button: ActionButton,
    context: Option<&'static str>,
}

#[derive(Debug, Copy, Clone, PartialEq)]
enum AttributeName {
    Str,
    Agi,
    Int,
    Spi,
}

struct RewardSelectionUi {
    bottom_panel: NonCombatCharacterUi,
    attribute_selection_card: Element,
    selected_attribute: Option<AttributeName>,
    str_element: Rc<RefCell<TextLine>>,
    agi_element: Rc<RefCell<TextLine>>,
    int_element: Rc<RefCell<TextLine>>,
    spi_element: Rc<RefCell<TextLine>>,
    character: Rc<Character>,
    reward_buttons: Vec<Rc<RewardButton>>,
    hovered_btn: Option<(u32, (f32, f32))>,
    selected_btn: Option<Rc<RewardButton>>,
    font: Font,
    event_queue: Rc<RefCell<Vec<InternalUiEvent>>>,
}

impl RewardSelectionUi {
    fn new(
        character: Rc<Character>,
        simple_font: Font,
        big_font: Font,
        equipment_icons: &HashMap<EquipmentIconId, Texture2D>,
        portrait_textures: &HashMap<PortraitId, Texture2D>,
        rewards: Vec<(ButtonAction, Option<&'static str>)>,
        next_button_id: &mut u32,
        sound_player: SoundPlayer,
    ) -> Self {
        let bottom_panel = NonCombatCharacterUi::new(
            character.clone(),
            &simple_font,
            &big_font,
            equipment_icons,
            portrait_textures,
            sound_player,
        );

        let event_queue = Rc::new(RefCell::new(vec![]));

        let reward_buttons: Vec<Rc<RewardButton>> = rewards
            .into_iter()
            .map(|(action, context)| {
                let id = *next_button_id;
                *next_button_id += 1;
                let btn = RewardButton {
                    action_button: ActionButton::new(
                        action,
                        Some(Rc::clone(&event_queue)),
                        id,
                        Some(Rc::clone(&character)),
                        &simple_font,
                    ),
                    context,
                };

                btn.action_button
                    .enabled
                    .set(can_learn(&character, action_to_reward_choice(action)));

                Rc::new(btn)
            })
            .collect();

        let card_w = 480.0;
        let card_color = Color::new(0.1, 0.1, 0.1, 1.00);

        let attr_font_size = 24;
        let str_element = Rc::new(RefCell::new(
            TextLine::new("Strength", attr_font_size, WHITE, Some(simple_font.clone()))
                .with_padding(15.0, 10.0)
                .with_hover_color(YELLOW),
        ));
        let agi_element = Rc::new(RefCell::new(
            TextLine::new("Agility", attr_font_size, WHITE, Some(simple_font.clone()))
                .with_padding(15.0, 10.0)
                .with_hover_color(YELLOW),
        ));
        let int_element = Rc::new(RefCell::new(
            TextLine::new(
                "Intellect",
                attr_font_size,
                WHITE,
                Some(simple_font.clone()),
            )
            .with_padding(15.0, 10.0)
            .with_hover_color(YELLOW),
        ));
        let spi_element = Rc::new(RefCell::new(
            TextLine::new("Spirit", attr_font_size, WHITE, Some(simple_font.clone()))
                .with_padding(15.0, 10.0)
                .with_hover_color(YELLOW),
        ));

        let attribute_selection_card = Element::Container(Container {
            layout_dir: LayoutDirection::Vertical,
            style: Style {
                bg_color: Some(card_color),
                padding: 20.0,
                ..Default::default()
            },
            min_width: Some(card_w),
            align: Align::Center,
            children: vec![
                //Element::Text(TextLine::new("1 stat increase", 32, header_color, None)),
                Element::Empty(0.0, 0.0),
                Element::RcRefCell(str_element.clone()),
                Element::RcRefCell(agi_element.clone()),
                Element::RcRefCell(int_element.clone()),
                Element::RcRefCell(spi_element.clone()),
            ],
            ..Default::default()
        });

        Self {
            bottom_panel,
            attribute_selection_card,
            selected_attribute: None,
            str_element,
            agi_element,
            int_element,
            spi_element,
            character,
            reward_buttons,
            hovered_btn: None,
            selected_btn: None,
            font: simple_font,
            event_queue,
        }
    }

    fn on_equipment_changed(&mut self) {
        self.bottom_panel.on_equipment_changed();
    }

    fn has_remaining_rewards(&self) -> bool {
        self.selected_btn.is_none() || self.selected_attribute.is_none()
    }

    fn draw(&mut self) {
        self.bottom_panel.draw_and_handle_input();

        let (screen_w, _screen_h) = screen_size();
        let x_mid = screen_w / 2.0;

        let mut y = 300.0;

        let card_w = 480.0;
        let card_color = Color::new(0.1, 0.1, 0.1, 1.00);

        self.attribute_selection_card.draw(x_mid - card_w / 2.0, y);

        let mut hovered_attribute = None;
        if self.str_element.borrow().has_been_hovered.take().is_some() {
            hovered_attribute = Some(AttributeName::Str);
        }
        if self.agi_element.borrow().has_been_hovered.take().is_some() {
            hovered_attribute = Some(AttributeName::Agi);
        }
        if self.int_element.borrow().has_been_hovered.take().is_some() {
            hovered_attribute = Some(AttributeName::Int);
        }
        if self.spi_element.borrow().has_been_hovered.take().is_some() {
            hovered_attribute = Some(AttributeName::Spi);
        }

        if is_mouse_button_pressed(MouseButton::Left) {
            if let Some(new_attribute) = hovered_attribute {
                let mut did_change = true;
                if let Some(old_attribute) = self.selected_attribute {
                    did_change = new_attribute != old_attribute;
                    if did_change {
                        match old_attribute {
                            AttributeName::Str => {
                                self.character.add_to_strength(-1);
                                self.str_element.borrow_mut().set_color(WHITE);
                            }
                            AttributeName::Agi => {
                                self.character.add_to_agility(-1);
                                self.agi_element.borrow_mut().set_color(WHITE);
                            }
                            AttributeName::Int => {
                                self.character.add_to_intellect(-1);
                                self.int_element.borrow_mut().set_color(WHITE);
                            }
                            AttributeName::Spi => {
                                self.character.add_to_spirit(-1);
                                self.spi_element.borrow_mut().set_color(WHITE);
                            }
                        }
                    }
                }

                if did_change {
                    match new_attribute {
                        AttributeName::Str => {
                            self.character.add_to_strength(1);
                            self.str_element.borrow_mut().set_color(ORANGE);
                        }
                        AttributeName::Agi => {
                            self.character.add_to_agility(1);
                            self.agi_element.borrow_mut().set_color(ORANGE);
                        }
                        AttributeName::Int => {
                            self.character.add_to_intellect(1);
                            self.int_element.borrow_mut().set_color(ORANGE);
                        }
                        AttributeName::Spi => {
                            self.character.add_to_spirit(1);
                            self.spi_element.borrow_mut().set_color(ORANGE);
                        }
                    }
                    self.bottom_panel.on_character_stats_changed();
                    //bottom_panel2.draw_and_handle_input();
                    self.selected_attribute = Some(new_attribute);
                }
            }
        }

        y += 240.0;

        draw_rectangle(x_mid - card_w / 2.0, y, card_w, 180.0, card_color);

        let button_margin = 60.0;

        let row_w: f32 = self
            .reward_buttons
            .iter()
            .map(|btn| btn.action_button.size.0)
            .sum::<f32>()
            + button_margin * (self.reward_buttons.len() - 1) as f32;

        let mut btn_x = x_mid - row_w / 2.0;
        let btn_y = y + 80.0;

        for btn in &self.reward_buttons {
            btn.action_button.draw(btn_x, btn_y);

            if let Some(context) = btn.context {
                let text = format!("({})", context);
                let font_size = 16;
                let text_dim = measure_text(&text, Some(&self.font), font_size, 1.0);
                draw_text_crisp(
                    &text,
                    btn_x + btn.action_button.size.0 / 2.0 - text_dim.width / 2.0,
                    btn_y - 30.0,
                    TextParams {
                        font: Some(&self.font),
                        font_size,
                        color: ORANGE,
                        ..Default::default()
                    },
                );
            }

            let text = btn.action_button.action_tooltip.action.name();
            let font_size = 18;
            let text_dim = measure_text(text, Some(&self.font), font_size, 1.0);
            draw_text_crisp(
                text,
                btn_x + btn.action_button.size.0 / 2.0 - text_dim.width / 2.0,
                btn_y - 10.0,
                TextParams {
                    font: Some(&self.font),
                    font_size,
                    color: WHITE,
                    ..Default::default()
                },
            );

            btn_x += btn.action_button.size.0 + button_margin;
        }

        for event in self.event_queue.borrow_mut().drain(..) {
            match event {
                InternalUiEvent::ButtonHovered(ButtonHovered {
                    id: btn_id,
                    hovered_pos: maybe_btn_pos,
                    ..
                }) => {
                    if let Some(btn_pos) = maybe_btn_pos {
                        self.hovered_btn = Some((btn_id, btn_pos));
                    } else {
                        self.hovered_btn = None;
                    }
                }
                InternalUiEvent::ButtonClicked { id: btn_id, .. } => {
                    let reward_btn = self
                        .reward_buttons
                        .iter()
                        .find(|btn| btn.action_button.id == btn_id);

                    if let Some(btn) = reward_btn {
                        if let Some(previously_selected) = &self.selected_btn {
                            previously_selected
                                .action_button
                                .selected
                                .set(ButtonSelected::No);
                        }

                        btn.action_button.selected.set(ButtonSelected::Yes);
                        self.selected_btn = Some(Rc::clone(btn));
                    }
                }
                InternalUiEvent::ButtonInvalidClicked { .. } => {}
            }
        }

        if let Some((btn_id, btn_pos)) = self.hovered_btn {
            let reward_btn = self
                .reward_buttons
                .iter()
                .find(|btn| btn.action_button.id == btn_id)
                .map(|reward_btn| &reward_btn.action_button)
                .unwrap();
            reward_btn.draw_tooltip(btn_pos);
        }

        self.bottom_panel.draw_tooltips();
    }
}

pub async fn run_victory_loop(
    player_characters: Vec<Rc<Character>>,
    simple_font: Font,
    big_font: Font,
    equipment_icons: &HashMap<EquipmentIconId, Texture2D>,
    portrait_textures: &HashMap<PortraitId, Texture2D>,
    party: &Party,
) -> Vec<Rc<Character>> {
    let characters: Vec<Rc<Character>> = player_characters;
    let mut selected_learnings: Vec<Option<Learning>> = vec![];
    let sound_player = SoundPlayer::load().await;
    {
        let mut portrait_row = PortraitRow::new(&characters, portrait_textures);

        let money_amount = 3;

        party.gain_money(money_amount);

        let (screen_w, screen_h) = screen_size();
        let x_mid = screen_w / 2.0;

        let transition_duration = 0.5;
        let mut transition_countdown = None;

        let mut candidate_rewards = vec![];
        for enhancement in vec![quick_attack(), &SMITE, &OVERWHELMING, &CRIPPLING_SHOT] {
            let label = match enhancement.weapon_requirement {
                Some(WeaponType::Melee) => "Melee attack",
                Some(WeaponType::Ranged) => "Ranged attack",
                None => "Attack",
            };
            candidate_rewards.push((ButtonAction::AttackEnhancement(*enhancement), Some(label)));
        }
        for ability in [
            &FIREBALL,
            &SWEEP_ATTACK,
            &LUNGE_ATTACK,
            &BRACE,
            &SCREAM,
            &SHACKLED_MIND,
            &MIND_BLAST,
            natures_blessing(),
            &HEALING_NOVA,
        ] {
            candidate_rewards.push((ButtonAction::Action(BaseAction::UseAbility(ability)), None));
        }
        for character in &characters {
            for ability in character.known_abilities() {
                for enhancement in ability.possible_enhancements {
                    candidate_rewards.push((
                        ButtonAction::AbilityEnhancement(enhancement),
                        Some(ability.name),
                    ));
                }
            }
        }
        {
            let reaction = SIDE_STEP;
            candidate_rewards.push((
                ButtonAction::OnAttackedReaction(reaction),
                Some("On attacked"),
            ));
        }
        {
            let reaction = RAGE;
            candidate_rewards.push((ButtonAction::OnHitReaction(reaction), Some("On hit")));
        }
        for passive in [
            PassiveSkill::HardenedSkin,
            PassiveSkill::WeaponProficiency,
            PassiveSkill::CriticalCharge,
            PassiveSkill::Reaper,
            PassiveSkill::BloodRage,
            PassiveSkill::ThrillOfBattle,
            PassiveSkill::Honorless,
            PassiveSkill::Vigilant,
        ] {
            candidate_rewards.push((ButtonAction::Passive(passive), Some("Passive")));
        }

        let mut rewards: Vec<(ButtonAction, Option<&'static str>)> = vec![];
        for character in &characters {
            let applicable = select_n_random(
                candidate_rewards
                    .iter()
                    .filter(|reward| {
                        !rewards.contains(reward)
                            && can_learn(character, action_to_reward_choice(reward.0))
                    })
                    .copied()
                    .collect(),
                2,
            );
            rewards.extend_from_slice(&applicable);
        }

        let mut next_button_id = 0;

        let equipment_changed: Vec<Rc<ChangedEquipmentSignal>> = characters
            .iter()
            .map(|ch| ch.listen_to_changed_equipment())
            .collect();

        let mut reward_selection_uis: Vec<RewardSelectionUi> = characters
            .iter()
            .map(|char| {
                RewardSelectionUi::new(
                    Rc::clone(char),
                    simple_font.clone(),
                    big_font.clone(),
                    equipment_icons,
                    portrait_textures,
                    rewards.clone(),
                    &mut next_button_id,
                    sound_player.clone(),
                )
            })
            .collect();

        loop {
            let elapsed = get_frame_time();

            let mut did_equipment_change = false;
            for queue in &equipment_changed {
                if queue.read().is_some() {
                    did_equipment_change = true;
                }
            }
            if did_equipment_change {
                for ui in &mut reward_selection_uis {
                    ui.on_equipment_changed();
                }
            }

            clear_background(BLACK);
            portrait_row.draw_and_handle_input();
            reward_selection_uis[portrait_row.selected_idx].draw();

            let text = "Rewards!";
            let font_size = 32;
            let text_dim = measure_text(text, Some(&simple_font), font_size, 1.0);
            draw_text_crisp(
                text,
                screen_w / 2.0 - text_dim.width / 2.0,
                50.0 + (text_dim.height) / 2.0,
                TextParams {
                    font: Some(&simple_font),
                    font_size,
                    color: WHITE,
                    ..Default::default()
                },
            );

            let card_color = Color::new(0.1, 0.1, 0.1, 1.00);
            let card_w = 480.0;

            let mut y = 125.0;
            draw_rectangle(x_mid - card_w / 2.0, y, card_w, 60.0, card_color);
            let text = &format!("{} gold coins", money_amount);
            let font_size = 28;
            let text_dim = measure_text(text, Some(&simple_font), font_size, 1.0);
            y += 25.0;
            draw_text_crisp(
                text,
                screen_w / 2.0 - text_dim.width / 2.0,
                y + (text_dim.height) / 2.0,
                TextParams {
                    font: Some(&simple_font),
                    font_size,
                    color: WHITE,
                    ..Default::default()
                },
            );

            let text = if reward_selection_uis
                .iter()
                .any(|ui| ui.has_remaining_rewards())
            {
                "Skip rewards"
            } else {
                "Proceed"
            };
            let font_size = 30;
            let margin = 25.0;
            let padding = 15.0;
            let text_dim = measure_text(text, Some(&simple_font), font_size, 1.0);
            let rect = Rect::new(
                screen_w - margin - text_dim.width - padding * 2.0,
                screen_h - 270.0 - margin - text_dim.height - padding * 2.0,
                text_dim.width + padding * 2.0,
                text_dim.height + padding * 2.0,
            );
            let rect_color = if rect.contains(mouse_position().into()) {
                LIGHTGRAY
            } else {
                GRAY
            };
            draw_rectangle(rect.x, rect.y, rect.w, rect.h, rect_color);
            draw_text_crisp(
                text,
                rect.x + padding,
                rect.y + padding + text_dim.offset_y,
                TextParams {
                    font: Some(&simple_font),
                    font_size,
                    color: YELLOW,
                    ..Default::default()
                },
            );
            if rect.contains(mouse_position().into()) && is_mouse_button_pressed(MouseButton::Left)
            {
                transition_countdown = Some(transition_duration);
            }

            // Transition to other scene
            if let Some(countdown) = &mut transition_countdown {
                let hypothenuse = (screen_w.powf(2.0) + screen_h.powf(2.0)).sqrt();
                let w = hypothenuse * (transition_duration - *countdown) / transition_duration;
                let color = Color::new(1.0, 0.5, 0.5, 0.3);
                let params = DrawRectangleParams {
                    offset: Default::default(),
                    rotation: 1.0,
                    color,
                };
                draw_rectangle_ex(screen_w, -screen_h, w, screen_h + screen_w, params);

                *countdown -= elapsed;
                if *countdown < 0.0 {
                    dbg!(selected_learnings.len());
                    dbg!(reward_selection_uis.len());
                    for ui in &reward_selection_uis {
                        let learning: Option<Learning> = ui.selected_btn.as_ref().map(|btn| {
                            action_to_reward_choice(btn.action_button.action_tooltip.action)
                        });
                        selected_learnings.push(learning);
                    }
                    dbg!(selected_learnings.len());
                    break;
                }
            }

            next_frame().await;
        }
    }

    assert_eq!(characters.len(), selected_learnings.len());

    for (i, character) in characters.iter().enumerate() {
        if let Some(learning) = selected_learnings[i] {
            apply_learning(learning, character);
        }
    }

    characters
}

fn can_learn(character: &Character, learning: Learning) -> bool {
    match learning {
        Learning::Ability(ability) => !character.known_abilities().contains(&ability),
        Learning::OnAttackedReaction(reaction) => !character
            .known_attacked_reactions
            .borrow()
            .contains(&reaction),
        Learning::OnHitReaction(reaction) => !character
            .known_on_hit_reactions
            .borrow()
            .contains(&reaction),
        Learning::AttackEnhancement(enhancement) => !character
            .known_attack_enhancements
            .borrow()
            .contains(&&enhancement),
        Learning::AbilityEnhancement(enhancement) => {
            character
                .known_abilities()
                .iter()
                .any(|a| a.possible_enhancements.contains(&enhancement))
                && !character.knows_ability_enhancement(enhancement)
        }
        Learning::Passive(passive_skill) => !character
            .known_passive_skills
            .borrow()
            .contains(&passive_skill),
    }
}

fn apply_learning(learning: Learning, character: &Character) {
    match learning {
        Learning::Ability(ability) => character
            .known_actions
            .borrow_mut()
            .push(BaseAction::UseAbility(ability)),
        Learning::OnAttackedReaction(reaction) => character.learn_attacked_reaction(reaction),
        Learning::OnHitReaction(reaction) => character.learn_on_hit_reaction(reaction),
        Learning::AttackEnhancement(enhancement) => character.learn_attack_enhancement(enhancement),
        Learning::AbilityEnhancement(enhancement) => {
            character.learn_ability_enhancement(enhancement)
        }
        Learning::Passive(passive_skill) => character.learn_passive(passive_skill),
    }
}

fn action_to_reward_choice(btn_action: ButtonAction) -> Learning {
    match btn_action {
        ButtonAction::Action(BaseAction::UseAbility(ability)) => Learning::Ability(ability),
        ButtonAction::OnAttackedReaction(reaction) => Learning::OnAttackedReaction(reaction),
        ButtonAction::OnHitReaction(reaction) => Learning::OnHitReaction(reaction),
        ButtonAction::AttackEnhancement(enhancement) => Learning::AttackEnhancement(enhancement),
        ButtonAction::AbilityEnhancement(enhancement) => Learning::AbilityEnhancement(enhancement),
        ButtonAction::Passive(skill) => Learning::Passive(skill),
        ButtonAction::Action(..) => unreachable!(),
        ButtonAction::SubAbility(ability) => unreachable!(),
        ButtonAction::OpportunityAttack | ButtonAction::Proceed => unreachable!(),
    }
}
