use std::{
    borrow::Cow,
    cell::{Cell, Ref, RefCell},
    collections::HashSet,
    rc::Rc,
};

use macroquad::{
    color::{
        Color, BLACK, DARKGRAY, GOLD, GRAY, GREEN, LIGHTGRAY, MAGENTA, ORANGE, RED, WHITE, YELLOW,
    },
    input::{
        is_key_down, is_mouse_button_pressed, mouse_position,
        KeyCode::{self, D},
        MouseButton,
    },
    math::Rect,
    shapes::{draw_circle, draw_circle_lines, draw_line, draw_rectangle},
    text::{measure_text, Font, TextParams},
    texture::draw_texture,
    time::get_time,
};

use crate::{
    base_ui::{
        draw_debug, draw_font_symbol, draw_text_crisp, draw_text_with_font_tags,
        measure_text_with_font_tags, validate_string, Align, Circle, Container, Drawable, Element,
        LayoutDirection, SimpleTooltip, Style, TextLine, FONT_SYMBOLS,
    },
    core::{
        Ability, AbilityDamage, AbilityEnhancement, AbilityReach, AbilityRollType, AbilityTarget,
        AbilityTargetEffect, ApplyEffect, AreaEffect, AreaShape, AttackEnhancement,
        AttackEnhancementEffect, AttackEnhancementOnHitEffect, AttackHitEffect, BaseAction,
        Character, CircleEffect, Condition, Cost, DamageType, DefenseType, EnvironmentEffect,
        EquipEffect, HandType, OnAttackedReaction, OnHitReaction, OnHitReactionEffect, Range,
        Shield, TargetAcquisition, Weapon, WeaponType, MOVE_DISTANCE_PER_RESOURCE,
        OPPORTUNITY_ATTACK_STAMINA_COST,
    },
    data::PassiveSkill,
    drawing::{draw_dashed_rectangle_lines, draw_rounded_rectangle_lines},
    game_ui::draw_rectangle_lines2,
    pathfind::Surface,
    resources::{
        draw_icon, IconId, SIMPLE_FONT, UI_ACTION_BUTTON_BG_TEXTURE,
        UI_ACTION_BUTTON_SMALL_BG_TEXTURE, UI_ACTION_BUTTON_SMALL_TEXTURE,
        UI_ACTION_BUTTON_TEXTURE,
    },
    tooltip::{draw_tooltip, Keyword, Side, TooltipPositionPreference},
    util::{
        oscillate, oscillate_loop, plus_minus, COL_GOLD, COL_GREEN_0, COL_GREEN_2, COL_GREEN_3,
        COL_RED,
    },
};

#[derive(Default, Debug)]
pub struct Tooltip {
    pub header: String,
    pub description: Option<Cow<'static, str>>,
    pub error: Option<Cow<'static, str>>,
    pub technical_description: Vec<String>,
    pub keywords: Vec<Keyword>,
    pub icon: Option<IconId>,
}

impl Tooltip {
    pub fn new(header: impl Into<String>) -> Self {
        Self {
            header: header.into(),
            description: None,
            error: None,
            technical_description: vec![],
            keywords: vec![],
            icon: None,
        }
    }

    pub fn validate_strings(&self) {
        // Detect early if any of the strings contain invalid tags, instead of crashing later when the tooltip is shown
        validate_string(&self.header);
        if let Some(s) = &self.description {
            validate_string(s);
        }
        for line in &self.technical_description {
            validate_string(line);
        }
        for keyword in &self.keywords {
            validate_string(&keyword.description());
        }
    }

    pub fn content_lines(&self, detailed: bool) -> Vec<String> {
        let mut lines = vec![];
        let mut has_description = false;
        let show_details = detailed || self.technical_description.len() < 2;
        if let Some(description) = &self.description {
            if !description.is_empty() {
                has_description = true;
                for desc_line in description.lines() {
                    lines.push(desc_line.to_string());
                }
                if show_details && !self.technical_description.is_empty() {
                    lines.push("".to_string());
                }
            }
        }
        if show_details {
            //TODO: hacky - should be rendered properly
            lines.push("|<faded>- - - - - - - - - - - - - - - - - - - - - -|".into());
            lines.extend_from_slice(&self.technical_description);
        } else if !self.technical_description.is_empty() {
            if has_description {
                lines.push("".to_string());
            }
            lines.push("|<alt_key>| |<faded>details|".to_string());
        }
        lines
    }

    pub fn to_simple_tooltip(self) -> SimpleTooltip {
        let lines = self.content_lines(true);
        let mut t = SimpleTooltip::new(self.header, lines, self.keywords);
        t.icon = self.icon;
        t
    }
}

pub fn button_action_tooltip(action: &ButtonAction, character: Option<&Character>) -> Tooltip {
    let mut tooltip = match action {
        ButtonAction::Action(base_action) => base_action_tooltip(base_action, character),
        ButtonAction::AttackEnhancement(enhancement) => attack_enhancement_tooltip(enhancement),
        ButtonAction::AbilityEnhancement(enhancement) => ability_enhancement_tooltip(enhancement),
        ButtonAction::SubAbility(ability) => ability_tooltip(ability, character),
        ButtonAction::OnAttackedReaction(reaction) => on_attacked_reaction_tooltip(reaction),
        ButtonAction::OnHitReaction(reaction) => on_hit_reaction_tooltip(reaction),
        ButtonAction::Proceed => Tooltip {
            header: "Proceed".to_string(),
            ..Default::default()
        },
        ButtonAction::OpportunityAttack => Tooltip {
            header: "THIS SHOULD NOT BE SHOWN".to_string(), // This is replaced on-the-fly if needed
            ..Default::default()
        },
        ButtonAction::Passive(skill) => passive_skill_tooltip(skill),
    };

    // If any of the tooltip's keywords mention other keywords, add them as well
    let mut additional_keywords = HashSet::new();
    for keyword in &tooltip.keywords {
        if let Keyword::Cond(condition, _amount) = keyword {
            condition.foreach_related_keyword(|k| {
                additional_keywords.insert(k);
            });
        }
    }
    tooltip.keywords.extend(additional_keywords);

    // Remove duplicate keywords, while preserving insertion order
    let mut keywords = HashSet::new();
    tooltip.keywords.retain(|k| {
        let duplicate = keywords.contains(k);
        keywords.insert(*k);
        !duplicate
    });

    tooltip
}

pub fn passive_skill_tooltip(skill: &PassiveSkill) -> Tooltip {
    Tooltip {
        header: skill.name().to_string(),
        description: Some(skill.description()),
        keywords: skill.keywords().to_vec(),
        icon: Some(skill.icon()),
        ..Default::default()
    }
}

fn on_attacked_reaction_tooltip(reaction: &OnAttackedReaction) -> Tooltip {
    let mut technical_description = vec![];

    if reaction.effect.bonus_armor > 0 {
        technical_description.push(format!(
            "|<value>+{}| |<shield>| armor",
            reaction.effect.bonus_armor
        ));
    }
    if reaction.effect.damage_prevention > 0 {
        technical_description.push(format!(
            "-|<value>{}| |<sword>|",
            reaction.effect.damage_prevention
        ));
    }
    if reaction.effect.thorns > 0 {
        technical_description.push(format!(
            "|<sword>| |<value>{}| damage to attacker",
            reaction.effect.thorns
        ));
    }

    let mut header = reaction.name.to_string();
    if let Some(granted_from) = reaction.granted_from {
        header.push_str(&format!(" ({})", granted_from));
    }

    Tooltip {
        header,
        description: Some(Cow::Borrowed(reaction.description)),
        technical_description,
        icon: Some(reaction.icon),
        ..Default::default()
    }
}

fn on_hit_reaction_tooltip(reaction: &OnHitReaction) -> Tooltip {
    let mut technical_description = vec![];

    if reaction.effect == OnHitReactionEffect::ShieldBash {
        technical_description.push("|<red_dice>| Attack".to_string());
        technical_description.push("Targets the attacker".to_string());
        technical_description.push("  |<toughness>| Toughness".to_string());
        technical_description.push("  Dazed (2+)".to_string());
    }
    Tooltip {
        header: reaction.name.into(),
        description: Some(Cow::Borrowed(reaction.description)),
        technical_description,
        icon: Some(reaction.icon),
        ..Default::default()
    }
}

fn attack_enhancement_tooltip(enhancement: &AttackEnhancement) -> Tooltip {
    let mut t = Tooltip {
        header: enhancement.name.into(),
        description: Some(enhancement.description.into()),
        icon: Some(enhancement.icon),
        ..Default::default()
    };

    t.technical_description.push(ENHANCEMENT_LINE.into());

    describe_attack_enhancement_effect(&enhancement.effect, &mut t);

    t
}

fn describe_attack_on_damage_effect(effect: &AttackHitEffect, t: &mut Tooltip) {
    match effect {
        AttackHitEffect::ApplyTarget(apply_effect) => {
            t.technical_description
                .push("|<trigger>On damage:| |<single_target>| |<faded>(target)| ".to_string());
            describe_apply_effect(*apply_effect, t)
        }
        AttackHitEffect::ApplySelf(apply_effect) => {
            t.technical_description
                .push("|<trigger>On damage:| |<single_target>| |<faded>(self)| ".to_string());
            describe_apply_effect(*apply_effect, t)
        }
    }
}

fn describe_attack_enhancement_effect(effect: &AttackEnhancementEffect, t: &mut Tooltip) {
    if effect.roll_modifier != 0 {
        if effect.roll_modifier > 0 {
            t.technical_description
                .push(format!("+ {} to attack roll", effect.roll_modifier));
        } else {
            t.technical_description
                .push(format!("- {} to attack roll", -effect.roll_modifier));
        }
    }

    if effect.action_point_discount > 0 {
        t.technical_description.push(format!(
            "|<value>-{}| |<ap>| AP cost",
            effect.action_point_discount
        ));
    }
    if effect.bonus_damage > 0 {
        t.technical_description
            .push(format!("|<value>+{}| |<sword>|", effect.bonus_damage));
    }
    if let Some((condition, amount)) = effect.bonus_damage_per_self_condition {
        t.technical_description.push(format!(
            "|<value>+{}| |<sword>| per |<keyword>{}|",
            amount,
            condition.name()
        ));
    }
    if effect.range_bonus > 0 {
        t.technical_description
            .push(format!("+ {} range", effect.range_bonus));
    }

    if effect.roll_advantage > 0 {
        t.technical_description.push(format!(
            "|<value>+{}| |<keyword>Advantage| |<mixed_dice>|",
            effect.roll_advantage
        ));
        t.keywords.push(Keyword::Advantage);
    } else if effect.roll_advantage < 0 {
        t.technical_description.push(format!(
            "|<value>-{}| |<keyword>Advantage| |<mixed_dice>|",
            -effect.roll_advantage
        ));
        t.keywords.push(Keyword::Advantage);
    }

    if let Some((x, condition)) = effect.inflict_x_condition_per_damage {
        t.technical_description.push(format!(
            "Inflicts {} |<keyword>{}| per {}damage dealt",
            x.num,
            condition.name(),
            if x.den == 1 {
                "".to_string()
            } else {
                format!("{} ", x.den)
            }
        ));
        t.keywords.push(Keyword::Cond(condition, None));
    }

    if effect.armor_penetration > 0 {
        t.technical_description.push(format!(
            "|<value>{}| |<shield>| armor penetration",
            effect.armor_penetration
        ));
    }

    if let Some(effect) = effect.on_target {
        t.technical_description
            .push("|<single_target>|".to_string());
        describe_apply_effect(effect, t);
    }

    if let Some(effect) = effect.on_kill_apply_self {
        t.technical_description
            .push("|<trigger>On kill:| |<faded>(self)|".to_string());
        describe_apply_effect(effect, t);
    }

    if let Some(effect) = effect.on_damage_effect {
        t.technical_description
            .push("|<trigger>On damage:|".to_string());
        match effect {
            AttackEnhancementOnHitEffect::RegainActionPoint => {
                t.technical_description.push("Regain AP".to_string())
            }
            AttackEnhancementOnHitEffect::Target(defense_type, apply_effect) => {
                t.technical_description.push(format!(
                    "|<single_target>| |<faded>(target)| {}",
                    def_suffix(defense_type)
                ));
                describe_apply_effect(apply_effect, t);
            }
        }
    }
}

const ENHANCEMENT_LINE: &'static str = "|<enhancement>| |<keyword>Enhancement|";

fn ability_enhancement_tooltip(enhancement: &AbilityEnhancement) -> Tooltip {
    let header = enhancement.name.into();
    let mut t = Tooltip {
        header,
        description: Some(enhancement.description.into()),
        icon: Some(enhancement.icon),
        ..Default::default()
    };

    t.technical_description.push(ENHANCEMENT_LINE.into());

    if let Some(effect) = enhancement.spell_effect {
        if effect.roll_bonus > 0 {
            t.technical_description
                .push(format!("+ {} to dice roll", effect.roll_bonus));
        }

        if effect.bonus_advantage > 0 {
            t.technical_description
                .push(format!("+ {} advantage", effect.bonus_advantage));
        }

        if effect.bonus_target_damage > 0 {
            t.technical_description.push(format!(
                "|<value>+{}| |<sword>| (target)",
                effect.bonus_target_damage
            ));
        }

        if effect.bonus_area_damage > 0 {
            t.technical_description.push(format!(
                "|<value>+{}| |<sword>| (area)",
                effect.bonus_area_damage
            ));
        }

        for apply_effect in effect.target_on_hit.iter() {
            t.technical_description
                .push("|<single_target>|:".to_string());
            describe_apply_effect(*apply_effect, &mut t);
        }
        for apply_effect in effect.area_on_hit.iter() {
            t.technical_description
                .push("|<multi_target>| |<radius>|:".to_string());
            describe_apply_effect(*apply_effect, &mut t);
        }
        if let Some(surface) = effect.area_create_surface {
            describe_create_surface(surface, &mut t);
        }

        if effect.increased_range_tenths > 0 {
            t.technical_description.push(format!(
                "|<value>+{}| |<range>| range",
                effect.increased_range_tenths as f32 * 0.1
            ));
        }

        if effect.increased_radius_tenths > 0 {
            t.technical_description.push(format!(
                "|<value>+{}| |<radius>| radius",
                effect.increased_radius_tenths as f32 * 0.1
            ));
        }
    }

    if let Some(effect) = enhancement.attack_effect {
        describe_attack_enhancement_effect(&effect, &mut t);
    }

    if !enhancement.apply_on_self.is_empty() {
        t.technical_description
            .push("|<single_target>| self:".to_string());
        for apply_effect in enhancement.apply_on_self.iter() {
            describe_apply_effect(*apply_effect, &mut t);
        }
    }

    if !enhancement.apply_on_self_per_area_target_hit.is_empty() {
        t.technical_description
            .push("|<single_target>| self |<faded>(per target hit)|:".to_string());
        for apply_effect in enhancement.apply_on_self_per_area_target_hit.iter() {
            describe_apply_effect(*apply_effect, &mut t);
        }
    }

    t
}

fn base_action_tooltip(base_action: &BaseAction, character: Option<&Character>) -> Tooltip {
    match base_action {
        BaseAction::Attack { .. } => Tooltip {
            header: "No weapon equipped".to_string(), // This is replaced on-the-fly if needed
            ..Default::default()
        },
        BaseAction::UseAbility(ability) => ability_tooltip(ability, character),
        BaseAction::Move => Tooltip {
            header: "Move".to_string(),
            description: Some(Cow::Borrowed(
                "Move a limited distance for free every turn. Spend |<ap>| AP to move further.",
            )),
            technical_description: vec![
                "Free: |<boot>||<stat>Bonus move| |<range>|".to_string(),
                format!(
                    "Additional: |<value>{}| |<range>| per |<ap>| AP",
                    MOVE_DISTANCE_PER_RESOURCE
                ),
            ],
            ..Default::default()
        },
        BaseAction::ChangeEquipment => Tooltip {
            header: "Equip/unequip".to_string(),
            description: Some(Cow::Borrowed(
                "Equip something from your inventory, or unequip something.",
            )),
            ..Default::default()
        },
        BaseAction::UseConsumable => Tooltip {
            header: "Use consumable".to_string(),
            description: Some(Cow::Borrowed(
                "Use something from your inventory (e.g. a potion).",
            )),
            ..Default::default()
        },
    }
}

pub fn describe_apply_effect(effect: ApplyEffect, t: &mut Tooltip) {
    match effect {
        ApplyEffect::LoseActionPoints(n) => t
            .technical_description
            .push(format!("  |<value>- {}| |<ap>|", n)),
        ApplyEffect::GainActionPoints(n) => t
            .technical_description
            .push(format!("  |<value>{}| |<ap>|", n)),
        ApplyEffect::GainStamina(n) => t
            .technical_description
            .push(format!("  |<value>{}| |<stamina>|", n)),
        ApplyEffect::GainMana(n) => t
            .technical_description
            .push(format!("  |<value>{}| |<mana>|", n)),
        ApplyEffect::LoseHealth(n, source, dmg_type) => t
            .technical_description
            .push(format!("  |<value>- {}| |<heart>|", n)),
        ApplyEffect::GainHealth(n) => t
            .technical_description
            .push(format!("  |<value>{}| |<heart>|", n)),
        ApplyEffect::GainMovement(n) => t
            .technical_description
            .push(format!("  |<value>{}| |<boot>|", n)),
        ApplyEffect::Condition(apply_condition) => {
            let mut line = format!("  {}", apply_condition.condition.name_with_icon());

            if let Some(stacks) = apply_condition.stacks {
                line.push_str(&format!(" |<value>x{}|", stacks));
            }
            if let Some(rounds) = apply_condition.duration_rounds {
                let suffix = if rounds > 1 { "s" } else { "" };
                line.push_str(&format!(" for |<value>{}| round{}", rounds, suffix));
            }
            t.technical_description.push(line);
            t.keywords.push(Keyword::Cond(
                apply_condition.condition,
                apply_condition.stacks,
            ));
            apply_condition.condition.foreach_related_keyword(|k| {
                t.keywords.push(k);
            });
        }
        ApplyEffect::EnterStance(stance) => {
            let condition = stance.condition();
            t.technical_description
                .push(format!("  {}", condition.name_with_icon()));
            t.keywords.push(Keyword::Cond(condition, None));
            condition.foreach_related_keyword(|k| {
                t.keywords.push(k);
            });
        }

        ApplyEffect::LoseCondition { condition } => {
            let line = format!(
                "  Lose |<status>{:?}| |<keyword>{}|",
                condition.status_id(),
                condition.name()
            );
            t.technical_description.push(line);
            t.keywords.push(Keyword::Cond(condition, None));
        }
        ApplyEffect::Pushed(amount) => {
            t.technical_description
                .push(format!("  |<keyword>Pushed| |<value>{}|", amount));
            t.keywords.push(Keyword::Pushed);
        }
        ApplyEffect::Escape => {
            t.technical_description
                .push("  Escapes through an exit".to_string());
        }
    }
}

pub fn ability_tooltip(ability: &Ability, character: Option<&Character>) -> Tooltip {
    let mut t = Tooltip::new(ability.name);
    t.description = Some(Cow::Borrowed(ability.description));
    t.icon = Some(ability.icon);

    if let Some(ability_roll) = ability.roll {
        let s = match ability_roll {
            AbilityRollType::Spell => "|<blue_dice>| |<stat>Spell|".to_string(),
            AbilityRollType::RollAbilityWithAttackModifier => {
                "|<red_dice>| |<stat>Attack|".to_string()
            }
            AbilityRollType::RollDuringAttack(bonus) => {
                if bonus < 0 {
                    format!(
                        "|<red_dice>| |<stat>Attack (|<value>-{}| |<keyword>Advantage|)|",
                        -bonus
                    )
                } else if bonus > 0 {
                    format!(
                        "|<red_dice>| |<stat>Attack (|<value>+{}| |<keyword>Advantage|)|",
                        bonus
                    )
                } else {
                    "|<red_dice>| |<stat>Attack|".to_string()
                }
            }
        };
        t.technical_description.push(s);
        t.technical_description.push("".to_string());

        if let Some(ch) = character {
            t.error = check_ability_requirement(ch, ability);
        }
    }

    if !ability.sub_abilities.is_empty() {
        t.technical_description
            .push("|<faded>Known stances:|".into());
        for a in ability.sub_abilities {
            t.technical_description
                .push(format!("  |<keyword>{}|", a.name));
        }
    }

    match &ability.target {
        AbilityTarget::Character {
            acquisition,
            effect,
            circle_effect: impact_circle,
            reach,
            environment_effect,
        } => {
            let def = def_suffix(effect.defense_type());
            let range = match reach {
                AbilityReach::Range(range) => range,
                AbilityReach::MoveIntoMelee(range) => range,
            };
            t.technical_description.push(format!(
                "|<single_target>| {}{}",
                range.range_with_icon(),
                def
            ));
            describe_ability_target_effect(&effect, &mut t);

            if let Some(c) = impact_circle {
                t.technical_description.push("".to_string());
                let def = def_suffix(c.defense_type());
                t.technical_description
                    .push(format!("|<multi_target>| |<radius>| {}{}", range, def));
                describe_ability_target_effect(&c.area_effect.target_effect, &mut t);
            }

            if let Some(env_effect) = environment_effect {
                describe_environment_effect(env_effect, &mut t);
            }
        }

        AbilityTarget::None {
            self_circle,
            self_effect,
            environment_effect,
        } => {
            if let Some(effect) = self_effect {
                t.technical_description
                    .push("|<single_target>| |<faded>(self):|".to_string());
                describe_ability_target_effect(&effect, &mut t);
            }

            if let Some(CircleEffect {
                radius,
                area_effect:
                    AreaEffect {
                        acquisition,
                        target_effect,
                        create_surface,
                    },
            }) = self_circle
            {
                // There's no use-case for this yet (?)
                assert!(acquisition != &TargetAcquisition::Any);

                let radius_str = radius.radius_with_icon();

                let def = def_suffix(target_effect.defense_type());
                t.technical_description
                    .push(format!("|<multi_target>| {radius_str}{def}"));
                describe_ability_target_effect(target_effect, &mut t);

                if let Some(surface) = create_surface {
                    describe_create_surface(*surface, &mut t);
                }
            }

            if let Some(env_effect) = environment_effect {
                describe_environment_effect(env_effect, &mut t);
            }
        }

        AbilityTarget::PositionCircle {
            range,
            circle_effect,
        } => describe_area_effect(
            Some(*range),
            AreaShape::Circle(circle_effect.radius),
            &circle_effect.area_effect,
            &mut t,
        ),

        AbilityTarget::Line { range, area_effect } => {
            describe_area_effect(Some(*range), AreaShape::Line, area_effect, &mut t)
        }

        AbilityTarget::Projectile {
            range,
            impact_effect,
            impact_circle,
        } => {
            let def = def_suffix(impact_effect.defense_type());

            t.technical_description.push(format!(
                "|<faded>Projectile| |<single_target>| {}{}",
                range.range_with_icon(),
                def
            ));
            describe_ability_target_effect(&*impact_effect, &mut t);

            if let Some(c) = impact_circle {
                t.technical_description.push("".to_string());
                let def = def_suffix(c.defense_type());
                t.technical_description
                    .push(format!("|<multi_target>| |<radius>| {}{}", range, def));
                describe_ability_target_effect(&c.area_effect.target_effect, &mut t);
            }
        }

        AbilityTarget::Movement { range } => {
            t.technical_description.push(format!("|<range>| {range}"));
        }
    };

    t
}

fn def_suffix(defense_type: Option<DefenseType>) -> String {
    defense_type
        .map(|d| format!("  |<faded>[|{}|<faded>]|", d.text_with_icon()))
        .unwrap_or(String::new())
}

fn describe_environment_effect(env_effect: &EnvironmentEffect, t: &mut Tooltip) {
    match env_effect {
        EnvironmentEffect::ConvertSurface(from, to) => {
            t.technical_description.push(format!(
                "  Surrounding {} becomes {}",
                from.name(),
                to.name()
            ));
            if [from, to].contains(&&Surface::Water) {
                t.keywords.push(Keyword::Cond(Condition::Wet, None));
            }
            if [from, to].contains(&&Surface::Poison) {
                t.keywords.push(Keyword::Cond(Condition::Poisoned, None));
            }
        }
        EnvironmentEffect::CreateSurface(surface, _shape) => {
            describe_create_surface(*surface, t);
        }
    }
}

fn describe_create_surface(surface: Surface, t: &mut Tooltip) {
    t.technical_description
        .push(format!("  Surface: |<keyword>{}|", surface.name()));
    match surface {
        Surface::Water => t.keywords.push(Keyword::Cond(Condition::Wet, None)),
        Surface::Poison => t.keywords.push(Keyword::Cond(Condition::Poisoned, None)),
        Surface::Spikes => t.keywords.push(Keyword::SpikesSurface),
        Surface::Fire => t.keywords.push(Keyword::Cond(Condition::Burning, None)),
    }
}

pub fn describe_area_effect(
    range: Option<Range>,
    shape: AreaShape,
    area_effect: &AreaEffect,
    t: &mut Tooltip,
) {
    let effect = area_effect.target_effect;
    let def = def_suffix(effect.defense_type());
    let targets_str = match area_effect.acquisition {
        TargetAcquisition::Enemies => "|<multi_target>|",
        TargetAcquisition::Any => "|<multi_target>| EVERYONE",
        TargetAcquisition::Allies => unreachable!(),
    };
    let mut line = if let Some(range) = range {
        match shape {
            AreaShape::Circle(radius) => {
                format!(
                    "{} {} {}",
                    targets_str,
                    range.range_with_icon(),
                    radius.radius_with_icon()
                )
            }
            AreaShape::Line => format!("{} {}", targets_str, range.range_with_icon()),
        }
    } else {
        match shape {
            AreaShape::Circle(radius) => {
                format!("{} {}", targets_str, radius.radius_with_icon())
            }
            AreaShape::Line => format!("{}", targets_str),
        }
    };
    line.push_str(&def);
    t.technical_description.push(line);
    describe_ability_target_effect(&effect, t);

    if let Some(surface) = area_effect.create_surface {
        describe_create_surface(surface, t);
    }
}

fn describe_ability_target_effect(effect: &AbilityTargetEffect, t: &mut Tooltip) {
    match effect {
        AbilityTargetEffect::Spell(effect) => {
            if let Some(ability_dmg) = effect.damage {
                let (value, dmg_type) = match ability_dmg {
                    AbilityDamage::Fixed(n, dmg_type) => (n.to_string(), dmg_type),
                    AbilityDamage::Dynamic(n, dmg_type) => (n.to_string(), dmg_type),
                };
                let line = format!("  |<value>{}| |{}|", value, dmg_type.font_icon());
                t.technical_description.push(line);
            }

            for apply_effect in effect.on_hit.iter() {
                describe_apply_effect(*apply_effect, t);
            }
            if let Some(environment_effect) = effect.environment_effect {
                describe_environment_effect(&environment_effect, t);
            }
        }

        AbilityTargetEffect::PerformAttack(ability_attack_effect) => {
            let dmg_str = match ability_attack_effect.override_weapon_damage {
                Some(override_dmg) => override_dmg.to_string(),
                None => {
                    if ability_attack_effect.damage_delta != 0 {
                        format!(
                            "|<faded>weapon damage| |<value>{}|",
                            plus_minus(ability_attack_effect.damage_delta)
                        )
                    } else {
                        "|<faded>weapon damage|".to_string()
                    }
                }
            };
            t.technical_description
                .push(format!("  |<sword>| {dmg_str}"));

            if ability_attack_effect.damage_penalty_per_consecutive_target > 0 {
                let penalty_str = format!(
                    "  |<value>-{}| |<faded>damage / consecutive target|",
                    ability_attack_effect.damage_penalty_per_consecutive_target
                );
                t.technical_description.push(penalty_str);
            }

            if let Some(apply_effect) = ability_attack_effect.on_hit {
                describe_apply_effect(apply_effect, t);
            }
            if let Some(apply_effect) = ability_attack_effect.on_kill_apply_self {
                t.technical_description
                    .push("|<trigger>On kill:| |<faded>(self)|".to_string());
                describe_apply_effect(apply_effect, t);
            }
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ButtonSelected {
    No,
    Partially,
    Yes,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ButtonContext {
    // Used to give a hint (in ui events) where the button is
    CharacterSheet,
}

#[derive(Debug)]
pub struct ActionTooltip {
    tooltip: RefCell<Tooltip>,
    pub action: ButtonAction,
    character: Option<Rc<Character>>,
    tooltip_is_based_on_equipped_weapon: Cell<Option<Weapon>>,
    tooltip_is_based_on_equipped_shield: Cell<Option<Shield>>,
}

impl ActionTooltip {
    pub fn new(action: ButtonAction, character: Option<Rc<Character>>) -> Self {
        ActionTooltip {
            action,
            tooltip: RefCell::new(button_action_tooltip(&action, character.as_deref())),
            character,
            tooltip_is_based_on_equipped_weapon: Default::default(),
            tooltip_is_based_on_equipped_shield: Default::default(),
        }
    }

    pub fn set_error_on_tooltip(&self, error: impl Into<Cow<'static, str>>) {
        self.tooltip.borrow_mut().error = Some(error.into())
    }

    pub fn tooltip(&self) -> Ref<'_, Tooltip> {
        if let ButtonAction::Action(BaseAction::UseAbility(ability)) = self.action {
            if ability.requires_melee_weapon() {
                let equipped_weapon = match &self.character {
                    Some(ch) => ch.weapon(HandType::MainHand),
                    None => None,
                };

                if self.tooltip_is_based_on_equipped_weapon.get() != equipped_weapon {
                    if self.character.as_ref().unwrap().has_equipped_melee_weapon() {
                        self.tooltip.borrow_mut().error = None;
                    } else {
                        self.tooltip.borrow_mut().error = Some("Requires melee weapon!".into());
                    }

                    self.tooltip_is_based_on_equipped_weapon
                        .set(equipped_weapon);
                }
            } else if ability.requires_ranged_weapon() {
                let equipped_weapon = match &self.character {
                    Some(ch) => ch.weapon(HandType::MainHand),
                    None => None,
                };

                if self.tooltip_is_based_on_equipped_weapon.get() != equipped_weapon {
                    if self
                        .character
                        .as_ref()
                        .unwrap()
                        .has_equipped_ranged_weapon()
                    {
                        self.tooltip.borrow_mut().error = None;
                    } else {
                        self.tooltip.borrow_mut().error = Some("Requires ranged weapon!".into());
                    }

                    self.tooltip_is_based_on_equipped_weapon
                        .set(equipped_weapon);
                }
            } else if ability.requires_shield() {
                let equipped_shield = self.character.as_ref().map(|ch| ch.shield()).flatten();

                if self.tooltip_is_based_on_equipped_shield.get() != equipped_shield {
                    //dbg!(&self.tooltip_is_based_on_equipped_shield);
                    if equipped_shield.is_some() {
                        self.tooltip.borrow_mut().error = None;
                    } else {
                        self.tooltip.borrow_mut().error = Some("Requires shield".into());
                    }

                    self.tooltip_is_based_on_equipped_shield
                        .set(equipped_shield);
                }
            }
        }

        if let ButtonAction::Action(BaseAction::Attack(attack)) = self.action {
            let equipped_weapon = self.character.as_ref().unwrap().weapon(attack.hand);

            if self.tooltip_is_based_on_equipped_weapon.get() != equipped_weapon {
                *self.tooltip.borrow_mut() = if let Some(weapon) = equipped_weapon {
                    let attack_type;
                    let description;
                    match weapon.weapon_type() {
                        WeaponType::Melee => {
                            attack_type = "Melee";
                            description = format!(
                                "Attack a single target within melee range, for |<value>{}| damage.",
                                weapon.damage
                            );
                        }
                        WeaponType::Ranged => {
                            attack_type = "Ranged";
                            description = format!(
                                "Attack a single target, for |<value>{}| damage.",
                                weapon.damage
                            );
                        }
                    }
                    let mut technical_description = vec!["|<red_dice>| |<stat>Attack|".to_string()];
                    let range = weapon.range.into_range().range_with_icon();

                    technical_description.push("".to_string());
                    technical_description.push(format!(
                        "|<single_target>| {}{}",
                        range,
                        def_suffix(Some(DefenseType::Evasion))
                    ));
                    technical_description.push(format!("  |<value>{}| |<sword>|", weapon.damage));

                    let mut t = Tooltip {
                        header: format!("{} attack", attack_type /*weapon.action_point_cost*/,),
                        description: Some(Cow::Owned(description)),
                        technical_description,
                        ..Default::default()
                    };

                    if let Some(effect) = weapon.on_damage {
                        describe_attack_on_damage_effect(&effect, &mut t);
                    }
                    if let Some(effect) = weapon.on_kill_apply_self {
                        t.technical_description
                            .push("|<trigger>On kill:| |<faded>(self)| ".to_string());
                        describe_apply_effect(effect, &mut t);
                    }

                    t
                } else {
                    Tooltip {
                        header: "No weapon equipped".to_string(),
                        ..Default::default()
                    }
                };
                self.tooltip_is_based_on_equipped_weapon
                    .set(equipped_weapon);
            }
        }

        if let ButtonAction::OpportunityAttack = self.action {
            let equipped_weapon = self.character.as_ref().unwrap().weapon(HandType::MainHand);
            if self.tooltip_is_based_on_equipped_weapon.get() != equipped_weapon {
                *self.tooltip.borrow_mut() = Tooltip {
                    header: "Opportunity attack (1 AP)".to_string(),
                    technical_description: vec![
                        format!("{} |<sword>|", equipped_weapon.unwrap().damage),
                        "vs Evasion".to_string(),
                    ],
                    ..Default::default()
                };
                self.tooltip_is_based_on_equipped_weapon
                    .set(equipped_weapon);
            }
        }

        if let ButtonAction::AttackEnhancement(enhancement) = self.action {
            if let Some(required_cond) = enhancement.condition_requirement {
                if let Some(ch) = self.character.as_ref() {
                    if ch.has_condition(&required_cond) {
                        self.tooltip.borrow_mut().error = None;
                    } else {
                        self.tooltip.borrow_mut().error =
                            Some(format!("|<warning>| Requires {}", required_cond.name()).into());
                    }
                }
            }
        }

        self.tooltip.borrow()
    }
}

pub struct ActionButton {
    pub id: u32,

    original_size: (f32, f32),
    pub size: (f32, f32),
    original_texture_draw_size: (f32, f32),
    pub texture_draw_size: (f32, f32),
    style: Style,
    pub hover_border_color: Color,
    hovered: Cell<bool>,

    // Enabled = can be used
    pub enabled: Cell<bool>,

    // Selected = the player has the button selected; the action is being configured
    pub selected: Cell<ButtonSelected>,

    // Activated = the button represents a state that can be toggled on and off
    pub activated: Cell<Option<bool>>,

    pub event_sender: Option<EventSender>,
    clicked_effect_until: Cell<Option<f64>>,
    icon: IconId,

    pub action_tooltip: Rc<ActionTooltip>,

    pub hotkey: RefCell<Option<(KeyCode, Font)>>,
    pub context: Option<ButtonContext>,
    parent_bg_color: Option<Color>,
    resource_row: Option<ResourceRow>,
}

pub const REGULAR_ACTION_BUTTON_SIZE: (f32, f32) = (64.0, 64.0);
pub const PASSIVE_ACTION_BUTTON_SIZE: (f32, f32) = (64.0, 52.0);
pub const ACTION_BUTTON_BG_COLOR: Color = Color::new(0.4, 0.32, 0.21, 0.5);
pub const ACTION_BUTTON_BG_COLOR_SELECTED: Color = Color::new(0.6, 0.5, 0.4, 1.0);

impl ActionButton {
    pub fn new(
        action: ButtonAction,
        event_queue: Option<Rc<RefCell<Vec<InternalUiEvent>>>>,
        id: u32,
        character: Option<Rc<Character>>,
    ) -> Self {
        let mana = action.mana_cost();
        let stamina = action.stamina_cost();
        let once_per_turn = action.once_per_turn();
        let ap = action.action_point_cost() as u32;
        let icon: IconId = action.icon(character.as_deref());

        let size = match action {
            ButtonAction::Proceed | ButtonAction::Passive(..) => PASSIVE_ACTION_BUTTON_SIZE,
            _ => REGULAR_ACTION_BUTTON_SIZE,
        };
        let texture_draw_size = (60.0, 48.0);

        let style = Style {
            ..Default::default()
        };

        let hover_border_color = YELLOW;
        let resource_row = ResourceRow::new(ap, mana, stamina, once_per_turn);
        let activated = None;

        Self {
            id,
            original_size: size,
            size,
            original_texture_draw_size: texture_draw_size,
            texture_draw_size,
            style,
            hover_border_color,
            resource_row,
            hovered: Cell::new(false),
            enabled: Cell::new(true),
            selected: Cell::new(ButtonSelected::No),
            activated: Cell::new(activated),
            event_sender: event_queue.map(|queue| EventSender { queue }),
            clicked_effect_until: Default::default(),
            icon,

            action_tooltip: Rc::new(ActionTooltip::new(action, character)),
            hotkey: RefCell::new(None),
            context: None,
            parent_bg_color: None,
        }
    }

    pub fn set_parent_bg_color(&mut self, color: Color) {
        self.parent_bg_color = Some(color);
        if let Some(border) = &mut self.style.border {
            if let Some((c, _width)) = &mut border.outer_rounding {
                *c = color;
            }
        }
    }

    pub fn set_has_enough_ap(&self, has_enough_ap: bool) {
        if let Some(row) = &self.resource_row {
            row.has_enough_ap.set(has_enough_ap);
        }
    }

    pub fn set_override_cost(&self, cost: Option<Cost>) {
        if let Some(row) = &self.resource_row {
            row.override_cost.set(cost);
        }
    }

    pub fn change_scale(&mut self, scale_factor: f32) {
        self.texture_draw_size = (
            self.original_texture_draw_size.0 * scale_factor,
            self.original_texture_draw_size.1 * scale_factor,
        );
        self.size = (
            self.original_size.0 * scale_factor,
            self.original_size.1 * scale_factor,
        );
    }

    pub fn tooltip(&self) -> Ref<'_, Tooltip> {
        self.action_tooltip.tooltip()
    }

    pub fn draw_tooltip(&self, pos: (f32, f32)) {
        draw_button_tooltip(pos, &self.tooltip());
    }

    pub fn toggle_selected(&self) {
        match self.selected.get() {
            ButtonSelected::Yes => self.selected.set(ButtonSelected::No),
            ButtonSelected::No => self.selected.set(ButtonSelected::Yes),
            ButtonSelected::Partially => {}
        }
    }

    pub fn deselect(&self) {
        self.selected.set(ButtonSelected::No);
    }

    pub fn on_clicked(&self) {
        self.clicked_effect_until.set(Some(get_time() + 0.1));
        if let Some(activated) = self.activated.get() {
            self.activated.set(Some(!activated));
        }
    }

    pub fn notify_hidden(&self) {
        if self.hovered.get() {
            if let Some(event_sender) = &self.event_sender {
                // Since this button has become hidden, it's no longer hovered
                event_sender.send(InternalUiEvent::ButtonHovered(ButtonHovered {
                    id: self.id,
                    action: self.action_tooltip.action,
                    hovered_pos: None,
                    context: self.context,
                }));
            }
        }
    }
}

struct ResourceRow {
    ap: u32,
    mana: u32,
    stamina: u32,
    once_per_turn: bool,
    size: (f32, f32),
    has_enough_ap: Cell<bool>,
    override_cost: Cell<Option<Cost>>,
}

impl ResourceRow {
    fn new(ap: u32, mana: u32, stamina: u32, once_per_turn: bool) -> Option<Self> {
        if ap == 0 && mana == 0 && stamina == 0 && !once_per_turn {
            return None;
        }

        Some(Self {
            ap,
            mana,
            stamina,
            once_per_turn,
            size: (REGULAR_ACTION_BUTTON_SIZE.0, 13.0),
            has_enough_ap: Cell::new(true),
            override_cost: Cell::new(None),
        })
    }
}

impl Drawable for ResourceRow {
    fn draw(&self, x: f32, y: f32) {
        draw_rectangle(
            x,
            y,
            self.size.0,
            self.size.1,
            Color::new(0.1, 0.1, 0.1, 0.6),
        );

        let left_pad = 4.0;
        let ap_r = 2.5;
        let ap_margin = 4.0;
        let ap_color = if self.has_enough_ap.get() {
            COL_GOLD
        } else {
            COL_RED
        };
        let y0 = y + self.size.1 / 2.0;
        let override_cost = self.override_cost.get();
        for i in 0..self.ap {
            let x0 = x + left_pad + ap_r + i as f32 * (2.0 * ap_r + ap_margin);

            let show = !override_cost.map(|cost| i >= cost.ap).unwrap_or(false);

            if show {
                draw_circle(x0, y0, ap_r, ap_color);
                draw_circle_lines(x0, y0, ap_r, 1.0, DARKGRAY);
            } else {
                draw_circle(x0, y0, ap_r, BLACK);
                draw_circle_lines(x0, y0, ap_r, 1.0, GRAY);
            }
        }

        let mut text = "".to_string();

        if self.mana > 0 {
            text.push_str(&"|<mana_small>|".repeat(self.mana as usize));
        }

        match override_cost {
            Some(cost) if cost.stamina != self.stamina => {
                text.push_str(&"|<stamina_small>|".repeat(cost.stamina as usize));
                text.push_str(
                    &"|<stamina_small_crossed>|".repeat((self.stamina - cost.stamina) as usize),
                );
            }
            _ => {
                text.push_str(&"|<stamina_small>|".repeat(self.stamina as usize));
            }
        }

        if self.once_per_turn {
            text.push_str("|<cooldown>|");
        }

        let font = SIMPLE_FONT.get().unwrap();
        let font_size = 16;
        let dim = measure_text_with_font_tags(&text, Some(font), font_size, 1.0);
        let right_pad = 3.0;
        draw_text_with_font_tags(
            &text,
            x + self.size.0 - dim.width - right_pad,
            y + 12.0,
            TextParams {
                font: Some(font),
                font_size,
                ..Default::default()
            },
            true,
        );
    }

    fn size(&self) -> (f32, f32) {
        self.size
    }
}

fn check_ability_requirement(
    character: &Character,
    ability: &Ability,
) -> Option<Cow<'static, str>> {
    if ability.requires_melee_weapon() {
        if character.has_equipped_melee_weapon() {
            None
        } else {
            Some("Requires melee weapon!".into())
        }
    } else if ability.requires_ranged_weapon() {
        if character.has_equipped_ranged_weapon() {
            None
        } else {
            Some("Requires ranged weapon!".into())
        }
    } else if ability.requires_shield() {
        if character.shield().is_some() {
            None
        } else {
            Some("Requires shield".into())
        }
    } else {
        None
    }
}

impl Drawable for ActionButton {
    fn draw(&self, mut x: f32, mut y: f32) {
        x = x.floor();
        y = y.floor();

        let (w, h) = self.size;

        //let ap_row_size = self.ap_row.size();

        let (mouse_x, mouse_y) = mouse_position();

        let hovered = (x..=x + w).contains(&mouse_x) && (y..=y + h).contains(&mouse_y);
        if hovered != self.hovered.get() {
            self.hovered.set(hovered);
            if let Some(event_sender) = &self.event_sender {
                event_sender.send(InternalUiEvent::ButtonHovered(ButtonHovered {
                    id: self.id,
                    action: self.action_tooltip.action,
                    hovered_pos: if hovered { Some((x, y)) } else { None },
                    context: self.context,
                }));
            }
        }

        let is_passive_skill = matches!(self.action_tooltip.action, ButtonAction::Passive { .. });

        let bg_texture = if is_passive_skill {
            &UI_ACTION_BUTTON_SMALL_BG_TEXTURE
        } else {
            &UI_ACTION_BUTTON_BG_TEXTURE
        };

        draw_texture(bg_texture.get().unwrap(), x - 1.0, y - 1.0, WHITE);
        if matches!(self.selected.get(), ButtonSelected::Yes) {
            draw_rectangle(x, y, w, h, ACTION_BUTTON_BG_COLOR_SELECTED);
        } else if self.activated.get().unwrap_or(false) {
            draw_rectangle(x, y, w, h, ACTION_BUTTON_BG_COLOR_SELECTED);
        }

        if !matches!(self.selected.get(), ButtonSelected::Yes) && self.activated.get() != Some(true)
        {
            draw_rectangle(x, y, w, h, ACTION_BUTTON_BG_COLOR);
        }

        if !self.enabled.get() {
            draw_rectangle(x, y, w, h, Color::new(0.2, 0.0, 0.0, 0.5));
        }

        let icon: IconId = if matches!(
            self.action_tooltip.action,
            ButtonAction::Action(BaseAction::Attack(..))
        ) {
            if self
                .action_tooltip
                .character
                .as_ref()
                .unwrap()
                .has_equipped_ranged_weapon()
            {
                IconId::RangedAttack
            } else {
                IconId::MeleeAttack
            }
        } else {
            self.icon
        };

        let faded_icon = !self.enabled.get();

        let has_bottom_row = self.resource_row.is_some(); //ap_row_size.1 > 0.0 || self.bottom_resource_text.is_some();

        let mut icon_y = y;
        // For actions that have no explicit cost, the cost bar is not drawn at the bottom,
        // so we offset the y to make the icon more centered
        if !has_bottom_row && !is_passive_skill {
            icon_y += 6.0;
        }

        if let Some(effect_expiration) = self.clicked_effect_until.get() {
            draw_icon(
                icon,
                x + 3.3,
                icon_y + 3.3,
                Some((
                    self.texture_draw_size.0 - 2.0,
                    self.texture_draw_size.1 - 2.0,
                )),
                faded_icon,
            );
            if get_time() > effect_expiration {
                self.clicked_effect_until.set(None);
            }
        } else {
            draw_icon(
                icon,
                x + 2.0,
                icon_y + 2.0,
                Some(self.texture_draw_size),
                faded_icon,
            );
        }

        // When viewed in the skill tree (editor), we can be so zoomed out that the bottom row doesn't fit well. In that case, don't show it.
        if self.size.0 > 45.0 {
            if let Some(row) = &self.resource_row {
                row.draw(x + 2.0, y + h - 2.0 - row.size.1);
            }
        }

        if self.action_tooltip.action.is_reaction() {
            let symbol = FONT_SYMBOLS.get("<reaction>").unwrap();
            draw_font_symbol((x + 2.0, y + 2.0), symbol.atlas_index, false, WHITE);
        } else if self.action_tooltip.action.is_enhancement() {
            let symbol = FONT_SYMBOLS.get("<enhancement>").unwrap();
            draw_font_symbol((x + 2.0, y + 2.0), symbol.atlas_index, false, WHITE);
        }

        self.style.draw_foreground(x, y, self.size);

        if self.activated.get().unwrap_or(false) {
            draw_dashed_rectangle_lines(x, y, w, h, 4.0, ORANGE, 6.4);
        }

        if hovered {
            if is_mouse_button_pressed(MouseButton::Left) {
                if let Some(event_sender) = &self.event_sender {
                    if self.enabled.get() {
                        event_sender.send(InternalUiEvent::ButtonClicked {
                            id: self.id,
                            action: self.action_tooltip.action,
                            context: self.context,
                        });
                    } else {
                        event_sender.send(InternalUiEvent::ButtonInvalidClicked {
                            context: self.context,
                        });
                    }
                    self.on_clicked();
                }
            }
            if self.enabled.get() {
                let margin = -2.0;
                let mut outer = None;
                let mut inner = 5.0;
                if let Some(color) = self.parent_bg_color {
                    if let Some(border) = self.style.border {
                        if let Some((_, rounding)) = border.outer_rounding {
                            outer = Some((color, rounding - 1.0));
                            inner = rounding + 1.0;
                        }
                    }
                }
                draw_rounded_rectangle_lines(
                    x - margin,
                    y - margin,
                    w + margin * 2.0,
                    h + margin * 2.0,
                    2.0,
                    self.hover_border_color,
                    inner,
                    outer,
                );
            }
        }

        let border_texture = if is_passive_skill {
            &UI_ACTION_BUTTON_SMALL_TEXTURE
        } else {
            &UI_ACTION_BUTTON_TEXTURE
        };

        draw_texture(border_texture.get().unwrap(), x - 1.0, y - 1.0, WHITE);

        match self.selected.get() {
            ButtonSelected::Yes => {
                let duration = 0.8;
                let thickness = oscillate_loop(duration, 4.0, 6.0);
                let margin = oscillate_loop(duration, 0.0, 2.0);
                let alpha = oscillate_loop(duration, 1.0, 0.6);
                draw_rectangle_lines2(
                    x - margin,
                    y - margin,
                    w + margin * 2.0,
                    h + margin * 2.0,
                    thickness,
                    COL_GREEN_3.with_alpha(alpha),
                );
            }
            ButtonSelected::Partially => {
                let margin = 0.0;
                draw_dashed_rectangle_lines(
                    x - margin,
                    y - margin,
                    w + margin * 2.0,
                    h + margin * 2.0,
                    2.0,
                    COL_GREEN_3,
                    6.4,
                );
            }
            ButtonSelected::No => {}
        }

        if let Some((keycode, font)) = self.hotkey.borrow().as_ref() {
            let text = hotkey_string(keycode);
            let font_size = 12;
            let text_dim = measure_text(text, Some(font), font_size, 1.0);
            let rect_w = 16.0;
            let rect_h = 16.0;
            let x0 = x + w / 2.0 - rect_w / 2.0;
            let y0 = y - rect_h * 0.7;
            draw_rectangle(x0, y0, rect_w, rect_h, BLACK);
            draw_rectangle_lines2(x0, y0, rect_w, rect_h, 1.0, LIGHTGRAY);
            draw_text_crisp(
                text,
                x0 + rect_w / 2.0 - text_dim.width / 2.0,
                y0 + rect_h - text_dim.height + text_dim.offset_y - 2.0,
                TextParams {
                    font: Some(font),
                    font_size,
                    color: WHITE,
                    ..Default::default()
                },
            );
        }

        draw_debug(x, y, w, h);
    }

    fn size(&self) -> (f32, f32) {
        self.size
    }
}

fn hotkey_string(keycode: &KeyCode) -> &str {
    (match *keycode {
        KeyCode::Key1 => "1",
        KeyCode::Key2 => "2",
        KeyCode::Key3 => "3",
        KeyCode::Key4 => "4",
        KeyCode::Key5 => "5",
        KeyCode::Q => "Q",
        KeyCode::W => "W",
        KeyCode::E => "E",
        KeyCode::R => "R",
        KeyCode::T => "T",
        _ => "?",
    }) as _
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum ButtonAction {
    Action(BaseAction),
    OnAttackedReaction(OnAttackedReaction),
    OnHitReaction(OnHitReaction),
    AttackEnhancement(AttackEnhancement),
    AbilityEnhancement(&'static AbilityEnhancement),
    SubAbility(&'static Ability),
    OpportunityAttack,
    Proceed,
    Passive(PassiveSkill),
}

impl ButtonAction {
    pub fn name(&self) -> &'static str {
        match self {
            ButtonAction::Action(base_action) => match base_action {
                BaseAction::Attack(..) => "Attack",
                BaseAction::UseAbility(ability) => ability.name,
                BaseAction::Move => "Move",
                BaseAction::ChangeEquipment => "Change equipment",
                BaseAction::UseConsumable => "Use consumable",
            },
            ButtonAction::OnAttackedReaction(reaction) => reaction.name,
            ButtonAction::OnHitReaction(reaction) => reaction.name,
            ButtonAction::AttackEnhancement(enhancement) => enhancement.name,
            ButtonAction::AbilityEnhancement(enhancement) => enhancement.name,
            ButtonAction::SubAbility(ability) => ability.name,
            ButtonAction::OpportunityAttack => "Opportunity attack",
            ButtonAction::Proceed => "Proceed",
            ButtonAction::Passive(skill) => skill.name(),
        }
    }

    pub fn icon(&self, character: Option<&Character>) -> IconId {
        match self {
            ButtonAction::Action(base_action) => match base_action {
                BaseAction::Attack(..) => {
                    if character.unwrap().has_equipped_ranged_weapon() {
                        IconId::RangedAttack
                    } else {
                        IconId::MeleeAttack
                    }
                }
                BaseAction::UseAbility(ability) => ability.icon,
                BaseAction::Move => IconId::Move,
                BaseAction::ChangeEquipment => IconId::Equip,
                BaseAction::UseConsumable => IconId::UseConsumable,
            },
            ButtonAction::AttackEnhancement(enhancement) => enhancement.icon,
            ButtonAction::AbilityEnhancement(enhancement) => enhancement.icon,
            ButtonAction::SubAbility(ability) => ability.icon,
            ButtonAction::OnAttackedReaction(reaction) => reaction.icon,
            ButtonAction::OnHitReaction(reaction) => reaction.icon,
            ButtonAction::Proceed => IconId::Go,
            ButtonAction::OpportunityAttack => IconId::MeleeAttack,
            ButtonAction::Passive(skill) => skill.icon(),
        }
    }

    pub fn cost(&self) -> Cost {
        Cost {
            ap: self.action_point_cost(),
            stamina: self.stamina_cost(),
        }
    }

    pub fn action_point_cost(&self) -> u32 {
        match self {
            ButtonAction::Action(base_action) => base_action.action_point_cost(),
            ButtonAction::OnAttackedReaction(reaction) => reaction.action_point_cost,
            ButtonAction::OnHitReaction(reaction) => reaction.action_point_cost,
            ButtonAction::AttackEnhancement(enhancement) => enhancement.action_point_cost,
            ButtonAction::AbilityEnhancement(enhancement) => enhancement.action_point_cost,
            // The sub ability cost shouldn't show up on buttons in the UI. The main ability presents the cost instead.
            ButtonAction::SubAbility(..) => 0,
            ButtonAction::Proceed => 0,
            ButtonAction::OpportunityAttack => 1,
            ButtonAction::Passive(..) => 0,
        }
    }

    pub fn once_per_turn(&self) -> bool {
        match self {
            ButtonAction::Action(BaseAction::UseAbility(a)) => a.once_per_turn,
            ButtonAction::SubAbility(a) => a.once_per_turn,
            _ => false,
        }
    }

    pub fn costs_arrow(&self) -> bool {
        match self {
            ButtonAction::AttackEnhancement(enhancement) => {
                enhancement.effect.consume_equipped_arrow
            }
            _ => false,
        }
    }

    pub fn action_point_discount(&self) -> u32 {
        match self {
            ButtonAction::AttackEnhancement(enhancement) => {
                enhancement.effect.action_point_discount
            }
            _ => 0,
        }
    }

    pub fn mana_cost(&self) -> u32 {
        match self {
            ButtonAction::Action(base_action) => base_action.mana_cost(),
            ButtonAction::OnAttackedReaction(..) => 0,
            ButtonAction::OnHitReaction(..) => 0,
            ButtonAction::AttackEnhancement(enhancement) => enhancement.mana_cost,
            ButtonAction::AbilityEnhancement(enhancement) => enhancement.mana_cost,
            // The sub ability cost shouldn't show up on buttons in the UI. The main ability presents the cost instead.
            ButtonAction::SubAbility(..) => 0,
            ButtonAction::Proceed => 0,
            ButtonAction::OpportunityAttack => 0,
            ButtonAction::Passive(..) => 0,
        }
    }

    pub fn stamina_cost(&self) -> u32 {
        match self {
            ButtonAction::Action(base_action) => base_action.stamina_cost(),
            ButtonAction::OnAttackedReaction(reaction) => reaction.stamina_cost,
            ButtonAction::OnHitReaction(reaction) => reaction.stamina_cost,
            ButtonAction::AttackEnhancement(enhancement) => enhancement.stamina_cost,
            ButtonAction::AbilityEnhancement(enhancement) => enhancement.stamina_cost,
            // The sub ability cost shouldn't show up on buttons in the UI. The main ability presents the cost instead.
            ButtonAction::SubAbility(..) => 0,
            ButtonAction::Proceed => 0,
            ButtonAction::OpportunityAttack => OPPORTUNITY_ATTACK_STAMINA_COST,
            ButtonAction::Passive(..) => 0,
        }
    }

    pub fn unwrap_ability(&self) -> &Ability {
        match self {
            ButtonAction::Action(BaseAction::UseAbility(ability)) => ability,
            unexpected => panic!("{:?}", unexpected),
        }
    }

    pub fn unwrap_ability_enhancement(&self) -> &'static AbilityEnhancement {
        match self {
            ButtonAction::AbilityEnhancement(enhancement) => enhancement,
            unexpected => panic!("{:?}", unexpected),
        }
    }

    pub fn unwrap_sub_ability(&self) -> &'static Ability {
        match self {
            ButtonAction::SubAbility(ability) => ability,
            unexpected => panic!("{:?}", unexpected),
        }
    }

    pub fn unwrap_attack_enhancement(&self) -> AttackEnhancement {
        match self {
            ButtonAction::AttackEnhancement(enhancement) => *enhancement,
            unexpected => panic!("{:?}", unexpected),
        }
    }

    pub fn unwrap_on_attacked_reaction(&self) -> OnAttackedReaction {
        match self {
            ButtonAction::OnAttackedReaction(reaction) => *reaction,
            unexpected => panic!("{:?}", unexpected),
        }
    }

    pub fn unwrap_on_hit_reaction(&self) -> OnHitReaction {
        match self {
            ButtonAction::OnHitReaction(reaction) => *reaction,
            other => panic!("Expected on hit reaction, but got: {:?}", other),
        }
    }

    pub fn is_reaction(&self) -> bool {
        matches!(
            self,
            ButtonAction::OnAttackedReaction(..)
                | ButtonAction::OnHitReaction(..)
                | ButtonAction::OpportunityAttack
        )
    }

    pub fn is_enhancement(&self) -> bool {
        matches!(
            self,
            ButtonAction::AttackEnhancement(..) | ButtonAction::AbilityEnhancement(..)
        )
    }
}

pub struct EventSender {
    pub queue: Rc<RefCell<Vec<InternalUiEvent>>>,
}

impl EventSender {
    pub fn send(&self, value: InternalUiEvent) {
        self.queue.borrow_mut().push(value);
    }
}

#[derive(Debug)]
pub enum InternalUiEvent {
    ButtonHovered(ButtonHovered),
    ButtonClicked {
        id: u32,
        action: ButtonAction,
        context: Option<ButtonContext>,
    },
    ButtonInvalidClicked {
        context: Option<ButtonContext>,
    },
}

#[derive(Debug)]
pub struct ButtonHovered {
    pub id: u32,
    pub action: ButtonAction,
    pub hovered_pos: Option<(f32, f32)>,
    pub context: Option<ButtonContext>,
}

pub fn draw_button_tooltip(button_position: (f32, f32), tooltip: &Tooltip) {
    let detailed = is_key_down(KeyCode::LeftAlt);

    let button_size = (64.0, 64.0);

    draw_tooltip(
        TooltipPositionPreference::RelativeToRect(
            Rect::new(
                button_position.0,
                // Add extra margin upward, to not cover hotkey text
                button_position.1 - 10.0,
                button_size.0,
                button_size.1,
            ),
            Side::Top,
        ),
        &tooltip.header,
        tooltip.error.as_ref(),
        &tooltip.content_lines(detailed),
        &tooltip.keywords,
        None,
        tooltip.icon,
    );
}
