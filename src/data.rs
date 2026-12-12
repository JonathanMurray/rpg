use std::{
    borrow::Cow,
    cell::OnceCell,
    sync::{LazyLock, OnceLock},
};

use const_format::{formatc, formatcp};
use macroquad::{
    color::{
        Color, BLACK, BLUE, BROWN, DARKGRAY, GRAY, GREEN, LIGHTGRAY, LIME, MAGENTA, PURPLE, RED,
        SKYBLUE, WHITE, YELLOW,
    },
    miniquad::conf::Icon,
};

use crate::{
    core::{
        apply_condition, apply_condition_rounds, apply_condition_stacks, Ability, AbilityAnimation,
        AbilityAttackEffect, AbilityChargeFx, AbilityDamage, AbilityEnhancement, AbilityId,
        AbilityReach, AbilityTarget, AbilityTargetEffect, AbilityVisualReaction,
        ActorRollAttribute, ApplyCondition, ApplyEffect, AreaEffect, AreaShape, ArmorPiece, Arrow,
        AttackAttribute, AttackEnhancement, AttackEnhancementEffect, AttackEnhancementOnHitEffect,
        AttackHitEffect, AudioVisuals, CircleEffect, Circumstance, Condition, Consumable, Cost,
        DamageRange, DamageSource, DamageType, DashMoveThroughOthers, DefenseType, EquipEffect,
        EquipmentRequirement, FlipbookWithDuration, Fraction, HandType, OnAttackedReaction,
        OnAttackedReactionEffect, OnAttackedReactionId, OnAttackedReactionTarget, OnHitReaction,
        OnHitReactionEffect, Range, RollInstruction, Shield, SpellEnhancementEffect,
        SpellTargetEffect, SpellTravelAnimation, Stance, TargetAcquisition, Trinket, Weapon,
        WeaponGrip, WeaponRange, WeaponType,
    },
    grid::ParticleShape::{self, Circle},
    pathfind::Surface,
    resources::{
        BeamFxId, CharacterSpriteId, EquipmentIconId, EquipmentSpriteId, FlipbookId, IconId,
        StatusId,
    },
    sounds::SoundId,
    tooltip::Keyword,
    util::{COL_BLUE, COL_GREEN_1, COL_GREEN_3, COL_RED},
};

pub const UNDEFINED_ABILITY: Ability = Ability::default();

pub const SHIRT: ArmorPiece = ArmorPiece {
    name: "Shirt",
    protection: 1,
    limit_evasion_from_agi: None,
    icon: EquipmentIconId::Shirt,
    weight: 1,
    equip: EquipEffect::default(),
};

pub const ROBE: ArmorPiece = ArmorPiece {
    name: "Robe",
    protection: 1,
    limit_evasion_from_agi: None,
    icon: EquipmentIconId::Robe,
    weight: 1,
    equip: EquipEffect {
        bonus_spell_modifier: 1,
        ..EquipEffect::default()
    },
};

pub const DRUID_COAT: ArmorPiece = ArmorPiece {
    name: "Druid coat",
    protection: 1,
    limit_evasion_from_agi: None,
    icon: EquipmentIconId::DruidCoat,
    weight: 1,
    equip: EquipEffect {
        thorns: 1,
        ..EquipEffect::default()
    },
};

pub const LEATHER_ARMOR: ArmorPiece = ArmorPiece {
    name: "Leather armor",
    protection: 2,
    limit_evasion_from_agi: None,
    icon: EquipmentIconId::LeatherArmor,
    weight: 2,
    equip: EquipEffect::default(),
};

pub const CHAIN_MAIL: ArmorPiece = ArmorPiece {
    name: "Chain mail",
    protection: 3,
    limit_evasion_from_agi: Some(4),
    icon: EquipmentIconId::ChainMail,
    weight: 3,
    equip: EquipEffect::default(),
};

pub const GOOD_CHAIN_MAIL: ArmorPiece = ArmorPiece {
    name: "Good chain mail",
    protection: 4,
    limit_evasion_from_agi: None,
    icon: EquipmentIconId::ChainMail,
    weight: 3,
    equip: EquipEffect::default(),
};

pub const LIGHT_CHAIN_MAIL: ArmorPiece = ArmorPiece {
    name: "Light chain mail",
    protection: 3,
    limit_evasion_from_agi: Some(4),
    icon: EquipmentIconId::ChainMail,
    weight: 2,
    equip: EquipEffect::default(),
};

pub const STABBING: AttackEnhancement = AttackEnhancement {
    name: "Stabbing",
    icon: IconId::Stabbing,
    effect: AttackEnhancementEffect {
        roll_modifier: -3,
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

pub const BAD_DAGGER: Weapon = Weapon {
    name: "Dagger",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(2, 4),
    grip: WeaponGrip::Light,
    attack_attribute: AttackAttribute::Finesse,
    sprite: Some(EquipmentSpriteId::Dagger),
    icon: EquipmentIconId::Dagger,
    weight: 1,
    ..Weapon::default()
};

pub const DAGGER: Weapon = Weapon {
    name: "Dagger",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(4, 6),
    grip: WeaponGrip::Light,
    attack_attribute: AttackAttribute::Finesse,
    sprite: Some(EquipmentSpriteId::Dagger),
    icon: EquipmentIconId::Dagger,
    weight: 1,
    ..Weapon::default()
};

pub const SLASHING: AttackEnhancement = AttackEnhancement {
    name: "Slashing",
    description: formatc!(
        "Inflict |<value>4| |<condition>{cond:?}|.",
        cond = Condition::Bleeding
    ),
    icon: IconId::Slashing,
    cost: Cost {
        ap: 0,
        stamina: 2,
        mana: 0,
    },
    effect: AttackEnhancementEffect {
        on_damage_effect: Some(AttackEnhancementOnHitEffect::SpellTarget(
            SpellTargetEffect {
                defense_type: None,
                damage: None,
                on_hit: &[apply_condition_stacks(Condition::Bleeding, 4)],
            },
        )),
        //inflict_x_condition_per_damage: Some((Fraction::new(1, 2), Condition::Bleeding)),
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

pub const ENEMY_SLASHING: AttackEnhancement = AttackEnhancement {
    name: "Slashing",
    icon: IconId::Slashing,
    effect: AttackEnhancementEffect {
        on_damage_effect: Some(AttackEnhancementOnHitEffect::SpellTarget(
            SpellTargetEffect::uncontested_on_hit(&[apply_condition_stacks(
                Condition::Bleeding,
                2,
            )]),
        )),
        roll_modifier: -5,
        //inflict_x_condition_per_damage: Some((Fraction::new(1, 2), Condition::Bleeding)),
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

pub static BAD_SWORD: Weapon = Weapon {
    name: "Sword",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(2, 4),
    grip: WeaponGrip::Versatile,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(SLASHING),
    sprite: Some(EquipmentSpriteId::Sword),
    icon: EquipmentIconId::Sword,
    weight: 2,
    ..Weapon::default()
};

pub static ENSLAVED_SWORD: Weapon = Weapon {
    name: "Enslaved Sword",
    range: WeaponRange::Melee,
    action_point_cost: 4,
    damage: DamageRange::new(3, 4),
    grip: WeaponGrip::Versatile,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(SLASHING),
    sprite: Some(EquipmentSpriteId::Sword),
    icon: EquipmentIconId::Sword,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub static ENSLAVED_RAPIER: Weapon = Weapon {
    name: "Enslaved Rapier",
    range: WeaponRange::Melee,
    action_point_cost: 4,
    damage: DamageRange::new(2, 5),
    grip: WeaponGrip::Versatile,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(SLASHING),
    sprite: Some(EquipmentSpriteId::Rapier),
    icon: EquipmentIconId::Rapier,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub static SPEAR: Weapon = Weapon {
    name: "Spear",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(4, 7),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Finesse,
    can_opportunity_attack_target_that_enters_range: true,
    sprite: Some(EquipmentSpriteId::Spear),
    icon: EquipmentIconId::Spear,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub static SWORD: Weapon = Weapon {
    name: "Sword",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(4, 7),
    grip: WeaponGrip::Versatile,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(SLASHING),
    sprite: Some(EquipmentSpriteId::Sword),
    icon: EquipmentIconId::Sword,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub const MAGIC_SWORD: Weapon = Weapon {
    name: "Magic sword",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(5, 7),
    grip: WeaponGrip::Versatile,
    attack_attribute: AttackAttribute::Finesse,
    on_damage: Some(AttackHitEffect::ApplySelf(ApplyEffect::GainMana(1))),
    sprite: Some(EquipmentSpriteId::MagicSword),
    icon: EquipmentIconId::MagicSword,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub const HUNGERING_BLADE: Weapon = Weapon {
    name: "Hungering blade",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(5, 7),
    grip: WeaponGrip::Versatile,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(AttackEnhancement {
        name: "Unleash souls",
        description:
            "Spend your |<keyword>Captured souls| for |<value>2| additional damage per stack",
        icon: IconId::Banshee,
        cost: Cost {
            ap: 0,
            stamina: 1,
            mana: 0,
        },
        weapon_requirement: Some(WeaponType::Melee),
        effect: AttackEnhancementEffect {
            bonus_damage_per_self_condition: Some((Condition::HungeringBladeSouls, 2)),
            ..AttackEnhancementEffect::default()
        },
        ..AttackEnhancement::default()
    }),
    on_damage: Some(AttackHitEffect::ApplySelf(ApplyEffect::Condition(
        ApplyCondition {
            condition: Condition::HungeringBladeSouls,
            stacks: Some(1),
            duration_rounds: None,
        },
    ))),
    sprite: Some(EquipmentSpriteId::HungeringBlade),
    icon: EquipmentIconId::HungeringBlade,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub static ZERO_SWORD: Weapon = Weapon {
    name: "Useless sword",
    range: WeaponRange::Melee,
    action_point_cost: 0,
    damage: DamageRange::new(1, 2),
    grip: WeaponGrip::Versatile,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(SLASHING),
    sprite: Some(EquipmentSpriteId::Sword),
    icon: EquipmentIconId::Sword,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub const ZERO_BOW: Weapon = Weapon {
    name: "Useless bow",
    range: WeaponRange::Ranged(15.5),
    action_point_cost: 0,
    damage: DamageRange::new(1, 2),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Agility,
    attack_enhancement: Some(CAREFUL_AIM),
    sprite: Some(EquipmentSpriteId::Bow),
    icon: EquipmentIconId::Bow,
    weight: 2,

    ..Weapon::default()
};

const FEINT: AttackEnhancement = AttackEnhancement {
    name: "Feint",
    description: "Reduce the target's defense by 6 against the next attack.",
    icon: IconId::Feint,
    effect: AttackEnhancementEffect {
        roll_modifier: -3,
        on_target: Some(apply_condition_rounds(Condition::Distracted, 1)),
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

pub const BAD_RAPIER: Weapon = Weapon {
    name: "Rapier",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(4, 6),
    grip: WeaponGrip::MainHand,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(FEINT),
    sprite: Some(EquipmentSpriteId::Rapier),
    icon: EquipmentIconId::Rapier,
    weight: 2,
    ..Weapon::default()
};

pub const SLASHING_RAPIER: Weapon = Weapon {
    name: "Slashing rapier",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(4, 6),
    grip: WeaponGrip::MainHand,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(FEINT),
    on_damage: Some(AttackHitEffect::ApplyTarget(ApplyEffect::Condition(
        ApplyCondition {
            condition: Condition::Bleeding,
            stacks: Some(2),
            duration_rounds: None,
        },
    ))),
    sprite: Some(EquipmentSpriteId::Rapier),
    icon: EquipmentIconId::Rapier,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub const RAPIER: Weapon = Weapon {
    name: "Rapier",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(5, 7),
    grip: WeaponGrip::MainHand,
    attack_attribute: AttackAttribute::Finesse,
    attack_enhancement: Some(FEINT),
    sprite: Some(EquipmentSpriteId::Rapier),
    icon: EquipmentIconId::Rapier,
    weight: 2,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

const BONK: AttackEnhancement = AttackEnhancement {
    name: "Bonk",
    description: "Target loses |<value>1| |<ap>| AP.",
    icon: IconId::Bonk,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    effect: AttackEnhancementEffect {
        on_damage_effect: Some(AttackEnhancementOnHitEffect::SpellTarget(
            SpellTargetEffect::uncontested_on_hit(&[ApplyEffect::LoseActionPoints(1)]),
        )),
        visual_effect: Some(FlipbookId::Bonk),
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

pub const OGRE_WAR_HAMMER: Weapon = Weapon {
    name: "War hammer",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(7, 8),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Strength,
    attack_enhancement: Some(BONK),
    sprite: Some(EquipmentSpriteId::Warhammer),
    icon: EquipmentIconId::Warhammer,
    weight: 5,
    ..Weapon::default()
};

pub const BOSS_AXE: Weapon = Weapon {
    name: "Boss axe",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(5, 8),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Strength,
    sprite: Some(EquipmentSpriteId::Bossaxe),
    icon: EquipmentIconId::Undefined,
    weight: 5,
    ..Weapon::default()
};

pub const WAR_AXE: Weapon = Weapon {
    name: "War axe",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(5, 7),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Strength,
    on_kill_apply_self: None,
    sprite: Some(EquipmentSpriteId::Waraxe),
    icon: EquipmentIconId::Waraxe,
    weight: 5,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub const WAR_HAMMER: Weapon = Weapon {
    name: "War hammer",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(5, 9),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Strength,
    attack_enhancement: Some(BONK),
    sprite: Some(EquipmentSpriteId::Warhammer),
    icon: EquipmentIconId::Warhammer,
    weight: 5,
    equip: EquipEffect {
        deflection: 3,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub const STAFF: Weapon = Weapon {
    name: "Staff",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(3, 4),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Finesse,
    sprite: Some(EquipmentSpriteId::Staff),
    icon: EquipmentIconId::Staff,
    weight: 2,
    equip: EquipEffect {
        deflection: 2,
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub const STAFF_OF_PRESERVATION: Weapon = Weapon {
    name: "Staff of Preservation",
    range: WeaponRange::Melee,
    action_point_cost: 3,
    damage: DamageRange::new(3, 5),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Agility,
    sprite: Some(EquipmentSpriteId::Staff),
    icon: EquipmentIconId::StaffOfPreservation,
    weight: 2,
    equip: EquipEffect {
        deflection: 2,
        start_of_turn_apply_self: Some(apply_condition_stacks(Condition::SpellFinesse, 1)),
        ..EquipEffect::default()
    },
    ..Weapon::default()
};

pub const BAD_BOW: Weapon = Weapon {
    name: "Bow",
    range: WeaponRange::Ranged(15.5),
    action_point_cost: 3,
    damage: DamageRange::new(2, 4),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Agility,
    attack_enhancement: Some(CAREFUL_AIM),
    sprite: Some(EquipmentSpriteId::Bow),
    icon: EquipmentIconId::Bow,
    weight: 2,

    ..Weapon::default()
};

pub const CHEAT_BOW: Weapon = Weapon {
    name: "Bow",
    range: WeaponRange::Ranged(50.0),
    action_point_cost: 0,
    damage: DamageRange::new(30, 40),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Agility,
    attack_enhancement: Some(CAREFUL_AIM),
    on_kill_apply_self: Some(ApplyEffect::GainMana(1)),
    sprite: Some(EquipmentSpriteId::Bow),
    icon: EquipmentIconId::Bow,
    weight: 2,
    ..Weapon::default()
};

pub const BOW: Weapon = Weapon {
    name: "Bow",
    range: WeaponRange::Ranged(15.5),
    action_point_cost: 3,
    damage: DamageRange::new(4, 7),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Agility,
    attack_enhancement: Some(CAREFUL_AIM),
    sprite: Some(EquipmentSpriteId::Bow),
    icon: EquipmentIconId::Bow,
    weight: 2,
    ..Weapon::default()
};

pub const ARCANE_BOW: Weapon = Weapon {
    name: "Arcane bow",
    range: WeaponRange::Ranged(15.5),
    action_point_cost: 3,
    damage: DamageRange::new(5, 7),
    grip: WeaponGrip::TwoHanded,
    attack_attribute: AttackAttribute::Agility,
    attack_enhancement: Some(CAREFUL_AIM),
    on_kill_apply_self: Some(ApplyEffect::GainMana(1)),
    sprite: Some(EquipmentSpriteId::Bow),
    icon: EquipmentIconId::ArcaneBow,
    weight: 2,
    ..Weapon::default()
};

// TODO replace with consumable
pub const PENETRATING_ARROWS: Arrow = Arrow {
    name: "Penetrating arrows",
    description: "Bypasses |<value>3| of the target's |<shield>| armor.",
    icon: EquipmentIconId::PenetratingArrow,
    bonus_penetration: 3,
    ..Arrow::default()
};

pub const COLD_ARROW_CONSUMABLE: Consumable = Consumable {
    name: "Cold arrow",
    icon: EquipmentIconId::ColdArrow,
    ability: &COLD_ARROW_ABILITY,
    ..Consumable::default()
};
const COLD_ARROW_ABILITY: Ability = arrow_ability(
    AbilityId::Arrow,
    "Cold arrow",
    formatc!(
        "Attack the target and inflict |<condition>{:?}|.",
        Condition::Frosty
    ),
    RollInstruction::RollDuringAttack { advantage: 0 },
    AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::Tenths(135)),
        effect: AbilityTargetEffect::PerformAttack(AbilityAttackEffect {
            on_hit: Some(apply_condition_rounds(Condition::Frosty, 1)),
            ..AbilityAttackEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    COL_RED,
);

pub const FIRE_ARROW_CONSUMABLE: Consumable = Consumable {
    name: "Fire arrow",
    icon: EquipmentIconId::FireArrow,
    ability: &FIRE_ARROW_ABILITY,
    ..Consumable::default()
};
const FIRE_ARROW_DMG: u32 = 2;
const FIRE_ARROW_ABILITY: Ability = arrow_ability(
    AbilityId::Arrow,
    "Fire arrow",
    formatc!(
        "Attack an unobstructed target. Deals |<value>{FIRE_ARROW_DMG}| \
    |<fire>|<keyword>fire damage| in the impact area and sets the ground on fire."
    ),
    RollInstruction::RollDuringAttack { advantage: 0 },
    AbilityTarget::Projectile {
        range: Range::Tenths(135),
        impact_effect: AbilityTargetEffect::PerformAttack(AbilityAttackEffect::default()),
        impact_circle: Some(CircleEffect {
            radius: Range::Tenths(25),
            area_effect: AreaEffect {
                acquisition: TargetAcquisition::Any,
                target_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                    damage: Some(AbilityDamage::Fixed(FIRE_ARROW_DMG, DamageType::Fire)),
                    ..SpellTargetEffect::default()
                }),
                create_surface: Some(Surface::Fire),
            },
        }),
    },
    COL_RED,
);

pub const EXPLODING_ARROW_CONSUMABLE: Consumable = Consumable {
    name: "Exploding arrow",
    icon: EquipmentIconId::ExplodingArrow,
    ability: &EXPLODING_ARROW_ABILITY,
    ..Consumable::default()
};
const EXPLODING_ARROW_DMG: u32 = 3;
const EXPLODING_ARROW_ABILITY: Ability = arrow_ability(
    AbilityId::Arrow,
    "Exploding arrow",
    formatc!(
        "Attack an unobstructed target. Deals |<value>{EXPLODING_ARROW_DMG}| \
    |<fire>|<keyword>fire damage| in the impact area and |<status>{status:?}| |<keyword>Pushes| targets back.",
    status = StatusId::Pushed
    ),
    RollInstruction::RollDuringAttack { advantage: 0 },
    AbilityTarget::Projectile {
        range: Range::Tenths(135),
        impact_effect: AbilityTargetEffect::PerformAttack(AbilityAttackEffect::default()),
        impact_circle: Some(CircleEffect {
            radius: Range::Tenths(35),
            area_effect: AreaEffect {
                acquisition: TargetAcquisition::Any,
                target_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                    damage: Some(AbilityDamage::Fixed(EXPLODING_ARROW_DMG, DamageType::Fire)),
                    defense_type: None,
                    on_hit: &[ApplyEffect::Pushed(2)],
                    ..SpellTargetEffect::default()
                }),
                create_surface: None,
            },
        }),
    },
    COL_RED,
);

const fn arrow_ability(
    id: AbilityId,
    name: &'static str,
    description: &'static str,
    roll: RollInstruction,
    target: AbilityTarget,
    color: Color,
) -> Ability {
    Ability {
        id,
        name,
        description,
        icon: IconId::RangedAttack,
        cost: Cost {
            ap: 3,
            stamina: 0,
            mana: 0,
        },
        requirement: Some(EquipmentRequirement::Weapon(WeaponType::Ranged)),
        roll: Some(roll),
        target: target,
        audio_visuals: AudioVisuals {
            animation_color: color,
            animation: AbilityAnimation::RangedWeaponAttackLine,
            initiate_sound: Some(SoundId::ShootArrow),
            resolve_sound: Some(SoundId::HitArrow),
            // TODO should depend on which arrow
            character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::FireBomb, 0.5)),
            charge_fx: Some(AbilityChargeFx {
                particle_shape: ParticleShape::Rect,
            }),
            ..AudioVisuals::default()
        },
        ..Ability::default()
    }
}

pub const ARCANE_RING: Trinket = Trinket {
    name: "Arcane ring",
    description: "Gain |<value>+3| spell modifier",
    sprite: None,
    equip: EquipEffect {
        bonus_spell_modifier: 3,
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::ArcaneRing,
};

pub const NECROTIC_BAND: Trinket = Trinket {
    name: "Necrotic band",
    sprite: None,
    description: "Heal for |<value>2| after you kill a target.",
    equip: EquipEffect {
        heal_on_kill: 2,
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::NecroticBand,
};

pub const HUNTERS_CHARM: Trinket = Trinket {
    name: "Hunter's charm",
    description:
        "Gain |<value>2| bonus movement per round, and |<value>1| |<stamina>| stamina regeneration.",
    sprite: None,
    equip: EquipEffect {
        bonus_move_speed: 2,
        bonus_stamina_regen: 1,
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::HuntersCharm,
};

pub const DRAUG_NECKLACE: Trinket = Trinket {
    name: "Draug necklace",
    description: "Attack with advantage against |<keyword>Bleeding| targets.",
    sprite: None,
    equip: EquipEffect {
        // TODO: upon killing or critting a bleeding target, gain some health
        attack_advantage_against_bleeding_target: true,
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::DraugNecklace,
};

const FLUTE_STAMINA_AMOUNT: u32 = 2;
pub const FLUTE: Trinket = Trinket {
    name: "Flute of restoration",
    description: formatc!(
        "When you end your turn, adjacent allies restore \
    |<value>{FLUTE_STAMINA_AMOUNT}| |<stamina>|stamina."
    ),
    sprite: None,
    equip: EquipEffect {
        end_of_turn_apply_adjacent_allies: Some((
            ApplyEffect::GainStamina(FLUTE_STAMINA_AMOUNT),
            FlipbookId::Music,
            SoundId::Flute,
        )),
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::Flute,
};

pub const BATTLEMAGE_SIGIL: Trinket = Trinket {
    name: "Battle mage sigil",
    description: "Attacking a target empowers your next spell.",
    sprite: None,
    equip: EquipEffect {
        on_attack_damage_apply_self: Some(apply_condition(Condition::ArcaneBlessing)),
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::BattleMageSigil,
};

pub const ASSASSINS_VIAL: Trinket = Trinket {
    name: "Assassin's vial",
    description: "Your attacks inflict |<keyword>Poisoned|.",
    sprite: None,
    equip: EquipEffect {
        on_attack_damage_apply: Some(apply_condition_rounds(Condition::Poisoned, 3)),
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::AssassinsVial,
};

pub const SAPHIRE: Trinket = Trinket {
    name: "Saphire",
    description: "After spending mana on spell enhancements, you regain |<value>1| mana. Can trigger once per turn.",
    sprite: None,
    equip: EquipEffect {
        start_of_turn_apply_self: Some(apply_condition_stacks(Condition::SpellFinesse, 1)),
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::Saphire,
};

pub const RUBY: Trinket = Trinket {
    name: "Ruby",
    description:
        "If you start your turn adjacent to multiple enemies, you gain |<keyword>Bloodlust|.",
    sprite: None,
    equip: EquipEffect {
        start_of_turn_maybe_apply_self: Some((
            Circumstance::AdjacentToMultipleEnemies,
            apply_condition_stacks(Condition::Bloodlust, 1),
        )),
        ..EquipEffect::default()
    },
    icon: EquipmentIconId::Ruby,
};

pub const LIQUID_FIRE: Consumable = Consumable {
    name: "Liquid fire",
    icon: EquipmentIconId::LiquidFire,
    ability: &LIQUID_FIRE_ABILITY,
    ..Consumable::default()
};

const LIQUID_FIRE_ABILITY: Ability = grenade_ability(
    AbilityId::Grenade,
    "Liquid fire",
    "Deal |<value>2| |<fire>|<keyword>fire damage| in a small area, and set the ground on fire.",
    AbilityTarget::PositionCircle {
        range: Range::Tenths(135),
        circle_effect: CircleEffect::new(
            Range::Melee,
            TargetAcquisition::Any,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                defense_type: None,
                damage: Some(AbilityDamage::Fixed(2, DamageType::Fire)),
                on_hit: &[],
            }),
            Some(Surface::Fire),
        ),
    },
    COL_RED,
);

pub const TOXIC_GRENADE: Consumable = Consumable {
    name: "Toxic grenade",
    icon: EquipmentIconId::ToxicGrenade,
    ability: &TOXIC_GRENADE_ABILITY,
    ..Consumable::default()
};

const TOXIC_GRENADE_ABILITY: Ability = grenade_ability(
    AbilityId::Grenade,
    "Toxic grenade",
    "Deal |<value>3| damage and inflict |<keyword>Poisoned| in a small area.",
    AbilityTarget::PositionCircle {
        range: Range::Tenths(135),
        circle_effect: CircleEffect {
            radius: Range::Melee,
            area_effect: AreaEffect {
                acquisition: TargetAcquisition::Any,
                target_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                    defense_type: Some(DefenseType::Evasion),
                    damage: Some(AbilityDamage::Fixed(3, DamageType::Regular)),
                    on_hit: &[apply_condition_rounds(Condition::Poisoned, 3)],
                    ..SpellTargetEffect::default()
                }),
                create_surface: None,
            },
        },
    },
    COL_GREEN_3,
);

const fn grenade_ability(
    id: AbilityId,
    name: &'static str,
    description: &'static str,
    target: AbilityTarget,
    color: Color,
) -> Ability {
    Ability {
        id,
        name,
        description,
        icon: IconId::UseConsumable,
        // Extremely low AP cost to incentivize usage
        // The real gameplay cost is the consumable itself
        cost: Cost {
            ap: 1,
            stamina: 0,
            mana: 0,
        },
        roll: Some(RollInstruction::spell()),
        target: target,
        audio_visuals: AudioVisuals {
            speech: "Hey, catch!",
            animation_color: color,
            animation: AbilityAnimation::ThrowGrenade(color),
            initiate_sound: Some(SoundId::ThrowGrenade),
            resolve_sound: Some(SoundId::BottleSplash),
            // TODO should depend on which grenade
            character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::FireBomb, 0.5)),
            charge_fx: Some(AbilityChargeFx {
                particle_shape: ParticleShape::Circle,
            }),
            ..AudioVisuals::default()
        },
        ..Ability::default()
    }
}

pub const SHIV: Consumable = Consumable {
    name: "Shiv",
    icon: EquipmentIconId::Shiv,
    ability: &SHIV_ABILITY,
    ..Consumable::default()
};

pub const SHIV_DMG: DamageRange = DamageRange::new(2, 3);

const SHIV_ABILITY: Ability = throwing_weapon_ability(
    AbilityId::Shiv,
    "Shiv",
    formatc!("Deal |<value>{SHIV_DMG}| damage."),
    AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::f32(7.5)),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Evasion),
            damage: Some(AbilityDamage::Dynamic(SHIV_DMG, DamageType::Regular)),
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    WHITE,
);

const fn throwing_weapon_ability(
    id: AbilityId,
    name: &'static str,
    description: &'static str,
    target: AbilityTarget,
    color: Color,
) -> Ability {
    Ability {
        id,
        name,
        description,
        icon: IconId::MeleeAttack,
        // Extremely low AP cost to incentivize usage
        // The real gameplay cost is the consumable itself
        cost: Cost {
            ap: 1,
            stamina: 0,
            mana: 0,
        },
        // TODO: Should be ranged attack modifier, even if melee weapon is equipped (?)
        roll: Some(RollInstruction::attack_ability()),
        target: target,
        audio_visuals: AudioVisuals {
            animation_color: color,
            animation: AbilityAnimation::ThrowWeapon(WHITE),
            initiate_sound: Some(SoundId::ShootArrow),
            resolve_sound: Some(SoundId::HitArrow),
            character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Blood, 0.5)),
            charge_fx: Some(AbilityChargeFx {
                particle_shape: ParticleShape::Rect,
            }),
            ..AudioVisuals::default()
        },
        ..Ability::default()
    }
}

pub const BAD_SMALL_SHIELD: Shield = Shield {
    name: "Small shield",
    sprite: Some(EquipmentSpriteId::Shield),
    icon: EquipmentIconId::SmallShield,
    evasion: 2,
    armor: 0,
    on_hit_reaction: None,
    on_attacked_reaction: None,
    weight: 2,
};

pub static CHANGE_STANCE: LazyLock<&'static Ability> = LazyLock::new(|| {
    leak(Ability {
        id: AbilityId::ChangeStance,
        name: "Stances",
        description: "Enter a new stance. Can be performed once per turn.",
        icon: IconId::Stances,
        once_per_turn: true,
        cost: Cost {
            ap: 1,
            stamina: 0,
            mana: 0,
        },
        sub_abilities: &[
            //&STANCE_FURY,
            &STANCE_BULWARK,
            &STANCE_AGGRESSIVE,
            //&STANCE_CONTEMPLATION,
            &STANCE_BERSERK,
            //&STANCE_WIND,
            //&STANCE_ACROBAT,
        ],
        target: AbilityTarget::None {
            self_effect: None,
            self_circle: None,
            environment_effect: None,
        },
        audio_visuals: AudioVisuals {
            animation_color: GRAY,
            animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
            initiate_sound: None,
            resolve_sound: Some(SoundId::Heal),
            ..AudioVisuals::default()
        },
        ..Ability::default()
    })
});

pub const STANCE_FURY: Ability = stance_ability(
    "Fury",
    formatc!(
        "|<keyword>Daze| surrounding enemies, and enter |<condition>{:?}|.",
        Condition::StanceFury
    ),
    IconId::Rage,
    &[ApplyEffect::EnterStance(Stance::Fury)],
    Stance::Fury,
    Some(CircleEffect::new(
        Range::Melee,
        TargetAcquisition::Enemies,
        uncontested_spell_effect(&[apply_condition_rounds(Condition::Dazed, 1)]),
        None,
    )),
);

pub const STANCE_BULWARK: Ability = stance_ability(
    "Bulwark",
    formatc!("Enter |<condition>{:?}|.", Condition::StanceBulwark),
    IconId::Block,
    &[ApplyEffect::EnterStance(Stance::Bulwark)],
    Stance::Bulwark,
    None,
);

pub const STANCE_AGGRESSIVE: Ability = stance_ability(
    "Aggressive",
    formatc!(
        "Enter |<condition>{cond:?}|.",
        cond = Condition::StanceAggressive
    ),
    IconId::MeleeAttack,
    &[
        ApplyEffect::EnterStance(Stance::Aggressive),
        apply_condition(Condition::OneQuickDash),
    ],
    Stance::Aggressive,
    None,
);

pub const STANCE_CONTEMPLATION: Ability = stance_ability(
    "Contemplation",
    formatc!(
        "Enter |<condition>{cond:?}|.",
        cond = Condition::StanceContemplation
    ),
    IconId::Focus,
    &[ApplyEffect::EnterStance(Stance::Contemplation)],
    Stance::Contemplation,
    None,
);

const BERSERK_EMPOWERED_STACKS: u32 = 2;
pub const STANCE_BERSERK: Ability = stance_ability(
    "Berserk",
    formatc!(
        "Gain |<value>{stacks}| |<condition>{bleeding:?}|, and enter |<condition>{cond:?}|.",
        stacks = BERSERK_EMPOWERED_STACKS,
        bleeding = Condition::EmpoweredAttack,
        cond = Condition::StanceBerserk
    ),
    IconId::Execute,
    &[
        apply_condition_stacks(Condition::EmpoweredAttack, BERSERK_EMPOWERED_STACKS),
        ApplyEffect::EnterStance(Stance::Berserk),
    ],
    Stance::Berserk,
    None,
);

pub const STANCE_WIND: Ability = stance_ability(
    "Wind",
    formatc!("Enter |<condition>{cond:?}|.", cond = Condition::StanceWind),
    IconId::Sidestep,
    &[ApplyEffect::EnterStance(Stance::Wind)],
    Stance::Wind,
    None,
);

pub const STANCE_ACROBAT: Ability = stance_ability(
    "Acrobat",
    formatc!(
        "Enter |<condition>{cond:?}|.",
        cond = Condition::StanceAcrobat
    ),
    IconId::Move,
    &[ApplyEffect::EnterStance(Stance::Acrobat)],
    Stance::Acrobat,
    None,
);

const fn stance_ability(
    name: &'static str,
    description: &'static str,
    icon: IconId,
    self_effects: &'static [ApplyEffect],
    stance: Stance,
    self_circle: Option<CircleEffect>,
) -> Ability {
    Ability {
        id: AbilityId::ChangeStance,
        name,
        description,
        icon,
        once_per_turn: true,
        cost: Cost::of_ap(1),
        // Cannot enter stance that you're already in
        forbidden_condition: Some(stance.condition()),
        target: self_buff_target(self_effects, self_circle),
        // TODO
        audio_visuals: AudioVisuals {
            target_reaction: AbilityVisualReaction::Enjoy,
            target_magic_sparks: Some(WHITE),
            animation: AbilityAnimation::SpinAttack,
            resolve_sound: Some(SoundId::BuffBrace),
            ..AudioVisuals::default()
        },
        ..Ability::default()
    }
}

const fn self_buff_target(
    self_effects: &'static [ApplyEffect],
    self_circle: Option<CircleEffect>,
) -> AbilityTarget {
    AbilityTarget::None {
        self_effect: Some(AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: None,
            damage: None,
            on_hit: self_effects,
        })),
        self_circle,
        environment_effect: None,
    }
}

fn leak<T>(a: T) -> &'static T {
    Box::leak(Box::new(a))
}

pub const SHIELD_BASH_KNOCKBACK: AbilityEnhancement = AbilityEnhancement {
    name: "Knockback",
    description: formatc!(
        "Attempt to |<status>{:?}| |<keyword>Push| the target.",
        StatusId::Pushed
    ),
    icon: IconId::Knockback,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    spell_effect: Some(SpellEnhancementEffect {
        target_on_hit: &[ApplyEffect::Pushed(3)],
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

static SHIELD_BASH: OnceLock<Ability> = OnceLock::new();
pub fn shield_bash() -> &'static Ability {
    let damage = DamageRange::new(3, 4);
    let condition = Condition::Dazed;

    SHIELD_BASH.get_or_init(|| Ability {
        id: AbilityId::ShieldBash,
        name: "Shield bash",
        description: format!(
            "Deal |<value>{}| damage and inflict {} for |<value>1| round.",
            damage,
            condition.name_with_icon()
        )
        .leak(),
        icon: IconId::ShieldBash,
        cost: Cost {
            ap: 2,
            stamina: 1,
            mana: 0,
        },
        requirement: Some(EquipmentRequirement::Shield),
        possible_enhancements: &[&SHIELD_BASH_KNOCKBACK],
        roll: Some(RollInstruction::attack_ability()),
        target: AbilityTarget::Character {
            acquisition: TargetAcquisition::Enemies,
            reach: AbilityReach::Range(Range::Melee),
            effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                defense_type: Some(DefenseType::Toughness),
                damage: Some(AbilityDamage::Dynamic(damage, DamageType::Regular)),
                on_hit: vec![apply_condition_rounds(condition, 1)].leak(),
                ..SpellTargetEffect::default()
            }),
            circle_effect: None,
            environment_effect: None,
        },
        audio_visuals: AudioVisuals {
            animation_color: GRAY,
            animation: AbilityAnimation::ShieldAttack,
            initiate_sound: None,
            resolve_sound: Some(SoundId::ShieldBash),
            ..AudioVisuals::default()
        },
        ..Ability::default()
    })
}

pub const ENEMY_TACKLE: Ability = Ability {
    id: AbilityId::Tackle,
    name: "Tackle",
    icon: IconId::Tackle,
    cost: Cost::of_ap(3),
    roll: Some(RollInstruction::attack_ability()),
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::Melee),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Toughness),
            damage: Some(AbilityDamage::Dynamic(
                DamageRange::new(2, 4),
                DamageType::Regular,
            )),
            on_hit: &[
                apply_condition_rounds(Condition::Dazed, 1),
                // Better keep this somewhat low. Critting while knocking into an obstacle can lead to crazy numbers.
                ApplyEffect::Pushed(2),
            ],
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: GRAY,
        animation: AbilityAnimation::MeleeAttack,
        initiate_sound: None,
        resolve_sound: Some(SoundId::Explosion),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const ENEMY_SLASHING_ATTACK: Ability = Ability {
    id: AbilityId::EnemySlashingAttack,
    name: "Slashing attack",
    icon: IconId::Slashing,
    cost: Cost::of_ap(3),
    requirement: Some(EquipmentRequirement::Weapon(WeaponType::Melee)),
    roll: Some(RollInstruction::RollDuringAttack { advantage: 0 }),
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::Melee),
        effect: AbilityTargetEffect::PerformAttack(AbilityAttackEffect {
            override_weapon_damage: Some(2),
            on_hit: Some(apply_condition_stacks(Condition::Bleeding, 2)),
            ..AbilityAttackEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: GRAY,
        animation: AbilityAnimation::MeleeAttack,
        initiate_sound: None,
        resolve_sound: Some(SoundId::Explosion),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const SMALL_SHIELD: Shield = Shield {
    name: "Small shield",
    sprite: Some(EquipmentSpriteId::Shield),
    icon: EquipmentIconId::SmallShield,
    evasion: 3,
    armor: 0,
    on_hit_reaction: None,
    on_attacked_reaction: Some(BLOCK),
    weight: 2,
};

pub const SPIKE_SHIELD: Shield = Shield {
    name: "Spike shield",
    sprite: Some(EquipmentSpriteId::SpikeShield),
    icon: EquipmentIconId::SpikeShield,
    evasion: 3,
    armor: 0,
    on_hit_reaction: None,
    on_attacked_reaction: Some(BLOCK_2_WITH_THORNS),
    weight: 2,
};

pub const MEDIUM_SHIELD: Shield = Shield {
    name: "Medium shield",
    sprite: Some(EquipmentSpriteId::Shield),
    icon: EquipmentIconId::MediumShield,
    evasion: 3,
    armor: 1,
    on_hit_reaction: None,
    on_attacked_reaction: Some(BLOCK),
    weight: 3,
};

static QUICK: OnceLock<AttackEnhancement> = OnceLock::new();
pub fn quick_attack() -> &'static AttackEnhancement {
    let required_cond = Condition::StanceAggressive;
    let ap_discount = 1;

    QUICK.get_or_init(|| AttackEnhancement {
        name: "Quick strike",
        description: format!(
            "While in {}, attack for |<value>{}| less |<ap>| AP.",
            required_cond.name_with_icon(),
            ap_discount
        )
        .leak(),
        icon: IconId::QuickStrike,
        cost: Cost {
            ap: 0,
            stamina: 1,
            mana: 0,
        },
        weapon_requirement: Some(WeaponType::Melee),
        condition_requirement: Some(required_cond),
        effect: AttackEnhancementEffect {
            action_point_discount: ap_discount,
            ..AttackEnhancementEffect::default()
        },
        ..AttackEnhancement::default()
    })
}

pub const SMITE: AttackEnhancement = AttackEnhancement {
    name: "Smite",
    description: "", //"Enhance your strike with magic",
    icon: IconId::Smite,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    effect: AttackEnhancementEffect {
        bonus_damage: 3,
        armor_penetration: 1,
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

/*
pub const OVERWHELMING: AttackEnhancement = AttackEnhancement {
    name: "Overwhelm",
    description: "", //"Overwhelm the target",
    icon: IconId::CrushingStrike,
    cost: Cost {
        ap: 0,
        stamina: 2,
        mana: 0,
    },
    weapon_requirement: Some(WeaponType::Melee),
    effect: AttackEnhancementEffect {
        on_damage_effect: Some(AttackEnhancementOnHitEffect::Target(
            Some(DefenseType::Toughness),
            ApplyEffect::LoseActionPoints(2),
        )),
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};
 */

pub const CAREFUL_AIM: AttackEnhancement = AttackEnhancement {
    name: "Careful aim",
    description: "Roll with |<keyword>Advantage| and bypass |<value>3| enemy |<shield>| armor.",
    icon: IconId::CarefulAim,
    cost: Cost {
        ap: 1,
        stamina: 1,
        mana: 0,
    },
    effect: AttackEnhancementEffect {
        roll_advantage: 1,
        armor_penetration: 3,
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

pub const LONGER_REACH: AttackEnhancement = AttackEnhancement {
    name: "Longer reach",
    description: "",
    icon: IconId::Extend,
    weapon_requirement: Some(WeaponType::Ranged),
    effect: AttackEnhancementEffect {
        roll_advantage: -1,
        range_bonus: 6,
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

pub const EMPOWER: AttackEnhancement = AttackEnhancement {
    name: "Empower",
    icon: IconId::TrueStrike,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    effect: AttackEnhancementEffect {
        bonus_damage: 1,
        //armor_penetration: 2,
        ..AttackEnhancementEffect::default()
    },
    ..AttackEnhancement::default()
};

pub const CRIPPLING_SHOT: AttackEnhancement = AttackEnhancement {
    name: "Crippling shot",
    description: "Attempt to |<keyword>Hinder| the target for |<value>1| round.",
    icon: IconId::CripplingShot,
    cost: Cost {
        ap: 0,
        stamina: 2,
        mana: 0,
    },
    effect: AttackEnhancementEffect {
        on_damage_effect: Some(AttackEnhancementOnHitEffect::SpellTarget(
            SpellTargetEffect {
                defense_type: Some(DefenseType::Toughness),
                damage: None,
                on_hit: &[apply_condition_rounds(Condition::Hindered, 1)],
            },
        )),
        ..AttackEnhancementEffect::default()
    },

    weapon_requirement: Some(WeaponType::Ranged),
    ..AttackEnhancement::default()
};

pub const PARRY_2: OnAttackedReaction = OnAttackedReaction {
    id: OnAttackedReactionId::Parry,
    name: "Parry 2",
    granted_from: None,
    description: "Protect yourself |<faded>(1 melee attack per round)|.",
    icon: IconId::Parry,
    cost: Cost {
        ap: 0,
        stamina: 2,
        mana: 0,
    },
    effect: OnAttackedReactionEffect {
        bonus_armor: 0,
        damage_prevention: 2,
        thorns: 0,
    },
    required_attack_type: Some(WeaponType::Melee),
    used_hand: Some(HandType::MainHand),
    target: OnAttackedReactionTarget::OnlySelf,
};

pub const BLOCK: OnAttackedReaction = OnAttackedReaction {
    id: OnAttackedReactionId::Block,
    name: "Block",
    granted_from: None,
    description: "Protect yourself or adjacent ally, preventing |<value>2| attack damage |<faded>(once per round)|.",
    icon: IconId::Block,
    cost: Cost { ap: 0, stamina: 2, mana: 0 },
    effect: OnAttackedReactionEffect {
        bonus_armor: 0,
        damage_prevention: 2,
        thorns: 0,
    },
    required_attack_type: None,
    used_hand: Some(HandType::OffHand),
    target: OnAttackedReactionTarget::SelfOrAdjacentAlly,
};

pub const BLOCK_2_WITH_THORNS: OnAttackedReaction = OnAttackedReaction {
    id: OnAttackedReactionId::Block,
    name: "Spike block",
    granted_from: None,
    description: "Protect yourself, preventing |<value>2| damage and dealing |<value>3| damage back to the attacker |<faded>(once per round)|.",
    icon: IconId::Block,
    cost: Cost { ap: 0, stamina: 2, mana: 0 },
    effect: OnAttackedReactionEffect {
        bonus_armor: 0,
        damage_prevention: 2,
        thorns: 3,
    },
    required_attack_type: None,
    used_hand: Some(HandType::OffHand),
    target: OnAttackedReactionTarget::OnlySelf,
};

pub const SWEEP_ATTACK_PRECISE: AbilityEnhancement = AbilityEnhancement {
    name: "Precise",
    description: "Increase your precision",
    icon: IconId::Precision,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    attack_effect: Some(AttackEnhancementEffect {
        roll_modifier: 3,
        ..AttackEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};
pub const SWEEP_ATTACK_PUSH: AbilityEnhancement = AbilityEnhancement {
    name: "Push",
    description: formatc!(
        "|<status>{:?}| |<keyword>Push| targets away from you.",
        StatusId::Pushed
    ),
    icon: IconId::Knockback,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    attack_effect: Some(AttackEnhancementEffect {
        on_damage_effect: Some(AttackEnhancementOnHitEffect::SpellTarget(
            SpellTargetEffect {
                defense_type: None,
                damage: None,
                on_hit: &[ApplyEffect::Pushed(2)],
            },
        )),
        ..AttackEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

pub const SWEEP_ATTACK: Ability = Ability {
    id: AbilityId::SweepAttack,
    name: "Sweeping attack",

    description: "Attack all surrounding enemies. Deals your |<sword>| weapon damage |<value>-1|.",
    icon: IconId::SweepAttack,
    cost: Cost {
        ap: 3,
        stamina: 2,
        mana: 0,
    },
    requirement: Some(EquipmentRequirement::Weapon(WeaponType::Melee)),

    roll: Some(RollInstruction::RollDuringAttack { advantage: 0 }),
    possible_enhancements: &[&SWEEP_ATTACK_PRECISE, &SWEEP_ATTACK_PUSH],
    target: AbilityTarget::None {
        self_circle: Some(CircleEffect::new(
            Range::Melee,
            TargetAcquisition::Enemies,
            AbilityTargetEffect::PerformAttack(AbilityAttackEffect {
                damage_delta: -1,
                ..AbilityAttackEffect::default()
            }),
            None,
        )),
        self_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: BLACK,
        animation: AbilityAnimation::SpinAttack,
        initiate_sound: Some(SoundId::SweepAttack),
        resolve_sound: None,
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const LUNGE_ATTACK_HEAVY_IMPACT: AbilityEnhancement = AbilityEnhancement {
    name: "Heavy impact",
    description: "",
    icon: IconId::CrushingStrike,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    attack_effect: Some(AttackEnhancementEffect {
        on_damage_effect: Some(AttackEnhancementOnHitEffect::SpellTarget(
            SpellTargetEffect {
                defense_type: Some(DefenseType::Toughness),
                damage: None,
                on_hit: &[ApplyEffect::LoseActionPoints(1)],
            },
        )),
        ..AttackEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};
pub const LUNGE_ATTACK_REACH: AbilityEnhancement = AbilityEnhancement {
    name: "Reach",
    description: "",
    icon: IconId::Extend,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    // TODO surely we don't need to increase the range both with SpellEnhancementEffect and AttackEnhancementEffect
    // One of them should be the correct way.
    spell_effect: Some(SpellEnhancementEffect {
        increased_range_tenths: 10,
        ..SpellEnhancementEffect::default()
    }),
    attack_effect: Some(AttackEnhancementEffect {
        range_bonus: 1,
        ..AttackEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};
pub const LUNGE_ATTACK: Ability = Ability {
    id: AbilityId::LungeAttack,
    name: "Lunge attack",

    description: "Move to target in an unobstructed path, before attacking.",
    icon: IconId::LungeAttack,
    cost: Cost {
        ap: 3,
        stamina: 1,
        mana: 0,
    },
    requirement: Some(EquipmentRequirement::Weapon(WeaponType::Melee)),

    roll: Some(RollInstruction::RollDuringAttack { advantage: 0 }),
    possible_enhancements: &[&LUNGE_ATTACK_HEAVY_IMPACT, &LUNGE_ATTACK_REACH],
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::MoveIntoMelee(Range::f32(10.0)),
        effect: AbilityTargetEffect::PerformAttack(AbilityAttackEffect::default()),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: GRAY,
        animation: AbilityAnimation::MeleeAttack,
        initiate_sound: None,
        resolve_sound: Some(SoundId::Explosion),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const EXECUTE_BLOODLUST: AbilityEnhancement = AbilityEnhancement {
    name: "Bloodlust",
    description: "Also gain |<keyword>Ferocity| if it kills.",
    icon: IconId::Rage,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    attack_effect: Some(AttackEnhancementEffect {
        on_kill_apply_self: Some(apply_condition_stacks(Condition::Ferocity, 1)),
        ..AttackEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

pub const EXECUTE: Ability = Ability {
    id: AbilityId::Execute,
    name: "Execute",

    description: "Attack with advantage, and regain |<value>2| AP if it kills.",
    icon: IconId::Execute,
    cost: Cost {
        ap: 3,
        stamina: 2,
        mana: 0,
    },
    requirement: Some(EquipmentRequirement::Weapon(WeaponType::Melee)),
    roll: Some(RollInstruction::RollDuringAttack { advantage: 1 }),
    possible_enhancements: &[&EXECUTE_BLOODLUST],
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::Melee),
        effect: AbilityTargetEffect::PerformAttack(AbilityAttackEffect {
            on_kill_apply_self: Some(ApplyEffect::GainActionPoints(2)),
            ..AbilityAttackEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: GRAY,
        animation: AbilityAnimation::MeleeAttack,
        initiate_sound: Some(SoundId::Execute),
        resolve_sound: None,
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const ENEMY_BRACE: Ability = Ability {
    id: AbilityId::Brace,
    name: "Brace",

    description: "Take reduced damage from one attack.",
    icon: IconId::Block,
    cost: Cost::of_ap(2),

    requirement: Some(EquipmentRequirement::Shield),
    roll: None,
    possible_enhancements: &[],
    target: AbilityTarget::None {
        self_circle: None,

        self_effect: Some(AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: None,
            damage: None,
            on_hit: &[ApplyEffect::Condition(ApplyCondition {
                condition: Condition::Protected,
                stacks: Some(2),
                duration_rounds: Some(1),
            })],
        })),

        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: GRAY,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: None,
        resolve_sound: Some(SoundId::BuffBrace),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const BRACE: Ability = Ability {
    id: AbilityId::Brace,
    name: "Brace",

    description: "",
    icon: IconId::Brace,
    cost: Cost::default(),
    requirement: Some(EquipmentRequirement::Shield),
    roll: None,
    possible_enhancements: &[],
    target: AbilityTarget::None {
        self_circle: None,
        self_effect: Some(uncontested_spell_effect(&[ApplyEffect::Condition(
            ApplyCondition {
                condition: Condition::Protected,
                stacks: Some(2),
                duration_rounds: Some(1),
            },
        )])),
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: GRAY,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: None,
        resolve_sound: Some(SoundId::BuffBrace),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        // TODO
        character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Bonk, 0.3)),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const SCREAM_SHRIEK: AbilityEnhancement = AbilityEnhancement {
    name: "Shriek",
    description: "Increased range",
    icon: IconId::Banshee,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect {
        increased_radius_tenths: 45,
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};
pub const SCREAM: Ability = Ability {
    id: AbilityId::Scream,
    name: "Scream",

    description: "Daze nearby enemies.",
    icon: IconId::Scream,
    cost: Cost {
        ap: 2,
        stamina: 0,
        mana: 1,
    },

    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::None {
        self_circle: Some(CircleEffect::new(
            Range::of(7),
            TargetAcquisition::Enemies,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                defense_type: Some(DefenseType::Will),
                on_hit: &[apply_condition_rounds(Condition::Dazed, 1)],
                ..SpellTargetEffect::default()
            }),
            None,
        )),
        self_effect: None,
        environment_effect: None,
    },
    possible_enhancements: &[&SCREAM_SHRIEK],

    audio_visuals: AudioVisuals {
        animation_color: BLUE,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: None,
        resolve_sound: Some(SoundId::Explosion),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const SHACKLED_MIND: Ability = Ability {
    id: AbilityId::ShackledMind,
    name: "Shackle",

    description: formatc!(
        "Inflict |<condition>{cond1:?}| and |<condition>{cond2:?}| on an enemy.",
        cond1 = Condition::Slowed,
        cond2 = Condition::Agony
    ),
    icon: IconId::ShackledMind,
    cost: Cost {
        ap: 2,
        stamina: 0,
        mana: 2,
    },
    requirement: None,

    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::f32(12.5)),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Will),
            on_hit: &[
                apply_condition_rounds(Condition::Slowed, 2),
                apply_condition_rounds(Condition::Agony, 2),
            ],
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    possible_enhancements: &[&SHACKLED_MIND_EXPOSE],
    /*
        Some(AbilityEnhancement {
            name: "Reach",
            description: "",
            icon: IconId::Extend,
            mana_cost: 1,
            attack_effect: None,
            spell_effect: Some(SpellEnhancementEffect {
                increased_range_tenths: 30,
                ..SpellEnhancementEffect::default()
            }),
            ..AbilityEnhancement::default()
        }),
        Some(AbilityEnhancement {
            name: "Focus",
            description: "",
            icon: IconId::SpellAdvantage,
            mana_cost: 1,
            attack_effect: None,
            spell_effect: Some(SpellEnhancementEffect {
                bonus_advantage: 1,
                ..SpellEnhancementEffect::default()
            }),
            ..AbilityEnhancement::default()
        }),
        None,
    ],
     */
    audio_visuals: AudioVisuals {
        animation_color: Color::new(0.2, 0.1, 0.5, 1.00),
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::Beam(BeamFxId::Chains)),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Debuff),
        character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::PurpleMagic, 0.25)),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Rect,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const SHACKLED_MIND_EXPOSE: AbilityEnhancement = AbilityEnhancement {
    name: "Expose",
    description: "Also |<keyword>Expose| the target.",
    icon: IconId::ShackledMindExposed,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    attack_effect: None,
    spell_effect: Some(SpellEnhancementEffect {
        target_on_hit: &[apply_condition_rounds(Condition::Exposed, 2)],
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

pub const MIND_BLAST: Ability = Ability {
    id: AbilityId::MindBlast,
    name: "Mind blast",

    description: "Damage an enemy and make them lose AP.",
    icon: IconId::Mindblast,
    cost: Cost {
        ap: 3,
        stamina: 0,
        mana: 1,
    },
    requirement: None,

    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[],
    /*
        Some(AbilityEnhancement {
            name: "Dualcast",
            description: "Spell is cast twice",
            icon: IconId::Dualcast,
            action_point_cost: 1,
            mana_cost: 1,
            spell_effect: Some(SpellEnhancementEffect {
                cast_twice: true,
                ..SpellEnhancementEffect::default()
            }),
            ..AbilityEnhancement::default()
        }),
        None,
        None,
    ],
     */
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::f32(13.5)),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Will),
            damage: Some(AbilityDamage::Fixed(4, DamageType::Regular)),
            on_hit: &[ApplyEffect::LoseActionPoints(1)],
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: PURPLE,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Debuff),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const INFLICT_WOUNDS_NECROTIC_INFLUENCE: AbilityEnhancement = AbilityEnhancement {
    name: "Necrotic influence",
    description: "Heal and grow stronger for each affected target.",
    icon: IconId::NecroticInfluence,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect::default()),
    apply_on_self_per_area_target_hit: &[
        ApplyEffect::GainHealth(1),
        apply_condition_stacks(Condition::ArcaneSurge, 1),
    ],
    ..AbilityEnhancement::default()
};
pub const INFLICT_WOUNDS: Ability = Ability {
    id: AbilityId::InflictWounds,
    name: "Inflict wounds",

    description: "Deal damage and cause |<keyword>Bleeding| in an area.",
    icon: IconId::NecroticInfluence,
    cost: Cost::of_ap(3),
    requirement: None,

    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[&INFLICT_WOUNDS_NECROTIC_INFLUENCE],
    target: AbilityTarget::PositionCircle {
        range: Range::f32(7.5),
        circle_effect: CircleEffect::new(
            Range::f32(2.5),
            TargetAcquisition::Enemies,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                defense_type: Some(DefenseType::Toughness),
                damage: Some(AbilityDamage::Dynamic(
                    DamageRange::new(3, 5),
                    DamageType::Regular,
                )),
                on_hit: &[apply_condition_stacks(Condition::Bleeding, 1)],
                ..SpellTargetEffect::default()
            }),
            None,
        ),
    },
    audio_visuals: AudioVisuals {
        animation_color: BROWN,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Debuff),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

const HAUNT_DMG: DamageRange = DamageRange::new(2, 4);
pub const DRAUG_HAUNT: Ability = Ability {
    id: AbilityId::DraugHaunt,
    name: "Haunt",

    description: formatc!("Deal |<value>{HAUNT_DMG}| damage in a small area."),
    icon: IconId::DraugHaunt,
    cost: Cost::of_ap(3),
    requirement: None,

    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[],

    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::Melee),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            ..SpellTargetEffect::default()
        }),
        circle_effect: Some(CircleEffect::new(
            Range::of(4),
            TargetAcquisition::Enemies,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                defense_type: Some(DefenseType::Will),
                damage: Some(AbilityDamage::Dynamic(HAUNT_DMG, DamageType::Regular)),
                ..SpellTargetEffect::default()
            }),
            None,
        )),
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: PURPLE,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Debuff),
        target_reaction: AbilityVisualReaction::Dislike,
        character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::PurpleMagic, 0.5)),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

const CLAW_DMG: DamageRange = DamageRange::new(3, 4);
pub const DRAUG_CLAW: Ability = Ability {
    id: AbilityId::DraugClaw,
    name: "Claw",
    description: formatc!(
        "Deal |<value>{CLAW_DMG}| damage and inflict |<condition>{cond:?}|.",
        cond = Condition::Blinded
    ),
    icon: IconId::DraugClaw,
    cost: Cost::of_ap(3),

    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[],
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::Melee),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Evasion),
            damage: Some(AbilityDamage::Dynamic(CLAW_DMG, DamageType::Regular)),
            on_hit: &[apply_condition_rounds(Condition::Blinded, 1)],
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: PURPLE,
        animation: AbilityAnimation::MeleeAttack,
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Debuff),
        character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Claws, 0.5)),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

const BITE_DMG: DamageRange = DamageRange::new(1, 3);
pub const SPIDER_BITE: Ability = Ability {
    id: AbilityId::SpiderBite,
    name: "Bite",
    description: formatc!(
        "Deal |<value>{BITE_DMG}| damage and inflict |<condition>{cond:?}|.",
        cond = Condition::Poisoned
    ),
    icon: IconId::SpiderBite,
    cost: Cost::of_ap(3),

    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[],
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::Melee),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Evasion),
            damage: Some(AbilityDamage::Dynamic(BITE_DMG, DamageType::Regular)),
            on_hit: &[apply_condition_rounds(Condition::Poisoned, 1)],
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: PURPLE,
        animation: AbilityAnimation::MeleeAttack,
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Debuff),
        character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Claws, 0.5)),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const ENEMY_ESCAPE: Ability = Ability {
    id: AbilityId::EnemyEscape,
    name: "Escape",

    description: "",
    icon: IconId::Escape,
    cost: Cost::of_ap(4),
    possible_enhancements: &[],
    target: AbilityTarget::None {
        self_circle: None,
        self_effect: Some(AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: None,
            damage: None,
            on_hit: &[ApplyEffect::Escape],
        })),
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        speech: "Don't mind me!",
        animation_color: BROWN,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: None,
        resolve_sound: Some(SoundId::Laugh),

        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const HULDRA_INFECT: Ability = Ability {
    id: AbilityId::HuldraInfect,
    name: "Infect",

    description: "",
    icon: IconId::NecroticInfluence,
    cost: Cost::of_ap(3),
    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[],
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Toughness),
            damage: Some(AbilityDamage::Dynamic(
                DamageRange::new(2, 4),
                DamageType::Regular,
            )),
            on_hit: &[apply_condition_rounds(Condition::Poisoned, 1)],
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
        reach: AbilityReach::Range(Range::f32(15.5)),
    },
    audio_visuals: AudioVisuals {
        animation_color: BROWN,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::Line {
            impact_time_ratio: 1.0,
        }),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Infect),

        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const HULDRA_INFLICT_HORRORS: Ability = Ability {
    id: AbilityId::HuldraInflictHorrors,
    name: "Curse",

    description: "",
    icon: IconId::Mindblast,
    cost: Cost::of_ap(2),
    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[],
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::of(22)),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Will),

            on_hit: &[apply_condition_rounds(Condition::Slowed, 1)],
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: PURPLE,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Debuff),

        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub static HULDRA_BLOOD_MAGIC: Ability = Ability {
    id: AbilityId::HuldraHeal,
    name: "Blood magic",

    description: "",
    icon: IconId::BloodMagic,
    cost: Cost::of_ap(3),

    roll: Some(RollInstruction::spell()),
    target: ally_spell_target(
        Range::f32(15.5),
        &[
            ApplyEffect::GainHealth(8),
            ApplyEffect::Condition(ApplyCondition {
                condition: Condition::Protected,
                stacks: Some(6),
                duration_rounds: Some(1),
            }),
        ],
    ),
    possible_enhancements: &[],
    audio_visuals: AudioVisuals {
        animation_color: LIME,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Powerup),

        target_magic_sparks: Some(WHITE),
        target_reaction: AbilityVisualReaction::Enjoy,
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

const fn ally_spell_target(range: Range, apply: &'static [ApplyEffect]) -> AbilityTarget {
    AbilityTarget::Character {
        acquisition: TargetAcquisition::Allies,
        reach: AbilityReach::Range(range),
        effect: uncontested_spell_effect(apply),
        circle_effect: None,
        environment_effect: None,
    }
}

pub const NATURES_BLESSING_ENERGIZE: AbilityEnhancement = AbilityEnhancement {
    name: "Energize",
    description: "Also restore |<value>4| |<stamina>| stamina.",
    icon: IconId::Energize,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect {
        target_on_hit: &[ApplyEffect::GainStamina(4)],
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

pub const NATURES_BLESSING: Ability = Ability {
    id: AbilityId::Bless,
    name: "Nature's blessing",
    description: formatc!(
        "Grant an ally |<condition>{:?}|.",
        Condition::NaturesBlessing,
    ),
    icon: IconId::NaturesBlessing,
    cost: Cost {
        ap: 1,
        stamina: 0,
        mana: 1,
    },
    roll: Some(RollInstruction::spell()),
    target: ally_spell_target(
        Range::f32(9.5),
        &[ApplyEffect::Condition(ApplyCondition {
            condition: Condition::NaturesBlessing,
            stacks: None,
            duration_rounds: None,
        })],
    ),
    // TODO add enhancement that heals over time (1 per round for 3 turns?)
    possible_enhancements: &[&BLESS_REACH, &NATURES_BLESSING_ENERGIZE],

    audio_visuals: AudioVisuals {
        animation_color: DARKGRAY,
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        initiate_sound: Some(SoundId::ShootSpell),
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::StraightProjectile {
            trailing_particles: Some(FlipbookId::ShrinkingBlackCloud),
        }),
        target_magic_sparks: Some(WHITE),
        character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Raven, 0.5)),
        resolve_sound: Some(SoundId::Heal),
        target_reaction: AbilityVisualReaction::Enjoy,
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const BLESS_REACH: AbilityEnhancement = AbilityEnhancement {
    name: "Reach",
    description: "",
    icon: IconId::Extend,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect {
        increased_range_tenths: 60,
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

pub const HASTE: Ability = Ability {
    id: AbilityId::Haste,
    name: "Haste",

    description: "Grant an ally bonus AP and movement.",
    icon: IconId::Haste,
    cost: Cost {
        ap: 2,
        stamina: 0,
        mana: 2,
    },
    roll: Some(RollInstruction::spell()),
    target: ally_spell_target(
        Range::f32(9.5),
        &[apply_condition_rounds(Condition::Hastened, 4)],
    ),
    possible_enhancements: &[],
    audio_visuals: AudioVisuals {
        animation_color: GREEN,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Powerup),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        target_magic_sparks: Some(WHITE),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const INSPIRE_BLOODLUST: AbilityEnhancement = AbilityEnhancement {
    name: "Bloodlust",
    description: "Also increase targets' |<keyword>Critical hit| chance |<critical_hit>|, for |<value>2| rounds.",
    icon: IconId::Bloodlust,
    cost: Cost { ap: 0, stamina: 0, mana: 1 },
    spell_effect: Some(SpellEnhancementEffect {
        area_on_hit: &[apply_condition_rounds(Condition::Bloodlust, 2)],
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

static INSPIRE: OnceLock<Ability> = OnceLock::new();

pub fn inspire() -> &'static Ability {
    let condition = Condition::Inspired;
    let duration = 3;

    INSPIRE.get_or_init(|| Ability {
        id: AbilityId::Inspire,
        name: "Inspire",

        description: format!(
            "Grant nearby allies {} for |<value>{}| rounds.",
            condition.name_with_icon(),
            duration
        )
        .leak(),
        icon: IconId::Inspire,
        cost: Cost {
            ap: 2,
            stamina: 0,
            mana: 2,
        },
        roll: Some(RollInstruction::spell()),
        possible_enhancements: &[&INSPIRE_BLOODLUST],
        target: AbilityTarget::None {
            self_circle: Some(CircleEffect::new(
                Range::f32(12.5),
                TargetAcquisition::Allies,
                uncontested_spell_effect(vec![apply_condition_rounds(condition, duration)].leak()),
                None,
            )),
            self_effect: None,
            environment_effect: None,
        },
        audio_visuals: AudioVisuals {
            animation_color: GREEN,
            animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
            initiate_sound: None,
            resolve_sound: Some(SoundId::Powerup),
            charge_fx: Some(AbilityChargeFx {
                particle_shape: ParticleShape::Circle,
            }),
            target_magic_sparks: Some(WHITE),
            target_reaction: AbilityVisualReaction::Enjoy,
            ..AudioVisuals::default()
        },
        ..Ability::default()
    })
}

const fn uncontested_spell_effect(apply: &'static [ApplyEffect]) -> AbilityTargetEffect {
    AbilityTargetEffect::Spell(SpellTargetEffect {
        defense_type: None,
        damage: None,
        on_hit: apply,
    })
}

pub const ENEMY_RALLY: Ability = Ability {
    id: AbilityId::EnemyRally,
    name: "Rally",

    description: "|<keyword>Rally| nearby allies for |<value>2| rounds.",
    // TODO unique icon?
    icon: IconId::Inspire,
    cost: Cost::of_ap(2),
    possible_enhancements: &[],
    target: AbilityTarget::None {
        self_circle: Some(CircleEffect::new(
            Range::f32(12.5),
            TargetAcquisition::Allies,
            uncontested_spell_effect(&[apply_condition_rounds(Condition::Rallied, 2)]),
            None,
        )),
        self_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: GREEN,
        initiate_sound: None,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        resolve_sound: Some(SoundId::Powerup),
        target_magic_sparks: Some(WHITE),
        target_reaction: AbilityVisualReaction::Enjoy,
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const TEST_CHANNEL_NO_TARGET: Ability = Ability {
    id: AbilityId::Inspire,
    name: "Slow channel",
    description: "testing",
    icon: IconId::Inspire,
    cost: Cost::of_ap(3),
    channel_one_turn_before_cast: true,
    target: AbilityTarget::None {
        self_circle: Some(CircleEffect::new(
            Range::f32(12.5),
            TargetAcquisition::Allies,
            uncontested_spell_effect(&[apply_condition_rounds(Condition::Inspired, 2)]),
            None,
        )),
        self_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: GREEN,
        initiate_sound: None,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        resolve_sound: Some(SoundId::Powerup),
        target_magic_sparks: Some(WHITE),
        target_reaction: AbilityVisualReaction::Enjoy,
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const TEST_CHANNEL_WITH_TARGET: Ability = Ability {
    id: AbilityId::FireBolt,
    name: "Fire bolt channel",
    description: formatc!("testing."),
    icon: IconId::Fireball,
    cost: Cost::of_ap(3),
    channel_one_turn_before_cast: true,
    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::Projectile {
        range: Range::f32(12.5),
        impact_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Toughness),
            damage: Some(AbilityDamage::Dynamic(
                DamageRange::new(2, 4),
                DamageType::Fire,
            )),
            ..SpellTargetEffect::default()
        }),
        impact_circle: Some(CircleEffect::new(
            Range::f32(1.5),
            TargetAcquisition::Any,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                damage: Some(AbilityDamage::Fixed(4, DamageType::Fire)),
                ..SpellTargetEffect::default()
            }),
            None,
        )),
    },
    possible_enhancements: &[&REACH, &MASSIVE_RADIUS, &FIREBALL_INFERNO],

    audio_visuals: AudioVisuals {
        animation_color: RED,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::StraightProjectile {
            trailing_particles: Some(FlipbookId::ShrinkingBlackCloud),
        }),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::FireballHit),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        circle_center_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Poof, 0.5)),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

const EARTHQUAKE_DMG: DamageRange = DamageRange::new(3, 4);

pub const ENEMY_EARTHQUAKE: Ability = Ability {
    id: AbilityId::Earthquake,
    name: "Earthquake",
    description: formatc!(
        "|<keyword>Channel| for one turn. Then deal |<value>{}| damage \
        and inflict |<condition>{cond:?}| to all targets in an area.",
        EARTHQUAKE_DMG,
        cond = Condition::Dazed
    ),
    icon: IconId::Earthquake,
    cost: Cost {
        ap: 3,
        stamina: 0,
        mana: 1,
    },
    roll: Some(RollInstruction::spell()),
    channel_one_turn_before_cast: true,
    target: AbilityTarget::PositionCircle {
        range: Range::f32(20.5),
        circle_effect: CircleEffect {
            radius: Range::f32(7.5),
            area_effect: AreaEffect {
                acquisition: TargetAcquisition::Any,
                target_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                    defense_type: Some(DefenseType::Toughness),
                    damage: Some(AbilityDamage::Dynamic(EARTHQUAKE_DMG, DamageType::Regular)),
                    on_hit: &[apply_condition_rounds(Condition::Dazed, 1)],
                }),
                create_surface: None,
            },
        },
    },

    audio_visuals: AudioVisuals {
        animation_color: BROWN,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::Line {
            impact_time_ratio: 1.0,
        }),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::FireballHit),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        target_reaction: AbilityVisualReaction::Dislike,
        circle_center_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Poof, 0.5)),
        wobble_circle: true,
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const SPIKE_TRAP: Ability = Ability {
    id: AbilityId::Spikes,
    name: "Spike trap",
    description: "Throw sharp |<keyword>spikes| on the ground, \
    slowing and damaging anyone that steps over them.",
    icon: IconId::SpikeTrap,
    cost: Cost {
        ap: 2,
        stamina: 2,
        mana: 0,
    },
    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::PositionCircle {
        range: Range::f32(6.5),
        circle_effect: CircleEffect::new(
            Range::f32(3.5),
            TargetAcquisition::Any,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                damage: Some(AbilityDamage::Fixed(1, DamageType::Regular)),
                ..SpellTargetEffect::default()
            }),
            Some(Surface::Spikes),
        ),
    },
    audio_visuals: AudioVisuals {
        animation_color: GRAY,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::StraightProjectile {
            trailing_particles: Some(FlipbookId::ShrinkingBlackCloud),
        }),
        //TODO
        initiate_sound: Some(SoundId::AttackMiss),
        //TODO
        resolve_sound: Some(SoundId::Crit),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const DASH: Ability = Ability {
    id: AbilityId::Dash,
    name: "Dash",
    description:
        "Move swiftly in a straight line.\nDoes not trigger |<reaction>| opportunity attacks, and can cross some terrain.",
    icon: IconId::Dash,
    cost: Cost {
        ap: 1,
        stamina: 2,
        mana: 0,
    },
    possible_enhancements: &[&DASH_MOMENTUM, &DASH_RAM],
    target: AbilityTarget::Movement {
        range: Range::f32(7.5),
    },
    audio_visuals: AudioVisuals {
        animation_color: RED,
        animation: AbilityAnimation::Dash,
        initiate_sound: None,
        resolve_sound: None,
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

const DASH_COLLISION_DMG: DamageRange = DamageRange::new(3, 4);

pub const DASH_RAM: AbilityEnhancement = AbilityEnhancement {
    name: "Ram",
    description: formatc!(
        "Pass through other characters. Enemies standing in your path \
        take |<value>{DASH_COLLISION_DMG}| damage and become |<condition>{cond:?}|.",
        cond = Condition::Dazed
    ),
    icon: IconId::LungeAttack,
    cost: Cost::of_stamina(1),
    improved_dash: Some(DashMoveThroughOthers {
        apply_on_collision: &[
            ApplyEffect::DealDamage(AbilityDamage::Dynamic(
                DASH_COLLISION_DMG,
                DamageType::Regular,
            )),
            apply_condition_rounds(Condition::Dazed, 1),
        ],
    }),
    ..AbilityEnhancement::default()
};

pub const DASH_MOMENTUM: AbilityEnhancement = AbilityEnhancement {
    name: "Momentum",
    description: "Your next attack this round deals increased damage.",
    icon: IconId::LungeAttack,
    cost: Cost {
        ap: 0,
        stamina: 1,
        mana: 0,
    },
    apply_on_self: &[ApplyEffect::Condition(ApplyCondition {
        condition: Condition::EmpoweredAttack,
        stacks: Some(2),
        duration_rounds: Some(1),
    })],
    ..AbilityEnhancement::default()
};

pub const PIERCING_SHOT: Ability = Ability {
    id: AbilityId::PiercingShot,
    name: "Piercing shot",

    description:
        "Attack all enemies in a line. Deals |<value>1| less damage for each consecutive target.",
    icon: IconId::PiercingShot,
    cost: Cost {
        ap: 3,
        stamina: 2,
        mana: 0,
    },
    requirement: Some(EquipmentRequirement::Weapon(WeaponType::Ranged)),

    roll: Some(RollInstruction::RollDuringAttack { advantage: 0 }),
    possible_enhancements: &[],

    target: AbilityTarget::Line {
        range: Range::f32(15.5),
        area_effect: AreaEffect {
            acquisition: TargetAcquisition::Enemies,
            target_effect: AbilityTargetEffect::PerformAttack(AbilityAttackEffect {
                damage_penalty_per_consecutive_target: 1,
                ..AbilityAttackEffect::default()
            }),
            create_surface: None,
        },
    },

    audio_visuals: AudioVisuals {
        animation_color: YELLOW,
        animation: AbilityAnimation::RangedWeaponAttackLine,
        initiate_sound: Some(SoundId::ShootArrow),
        resolve_sound: None, //Some(SoundId::HitArrow),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const REACH: AbilityEnhancement = AbilityEnhancement {
    name: "Reach",
    description: "",
    icon: IconId::Extend,
    // TODO: no ap
    cost: Cost {
        ap: 1,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect {
        increased_range_tenths: 120,
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

pub const MASSIVE_RADIUS: AbilityEnhancement = AbilityEnhancement {
    name: "Massive",
    description: "",
    icon: IconId::Radius,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect {
        increased_radius_tenths: 40,
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};
pub const FIREBALL_INFERNO: AbilityEnhancement = AbilityEnhancement {
    name: "Inferno",
    description: "",
    icon: IconId::Inferno,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect {
        area_create_surface: Some(Surface::Fire),
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};
pub const OLD_FIREBALL: Ability = Ability {
    id: AbilityId::Fireball,
    name: "Fireball",

    description:
        "Deal |<value>3| |<fire>|<keyword>fire damage| to an enemy and |<value>4| to its surroundings",
    icon: IconId::Fireball,
    cost: Cost {
        ap: 3,
        stamina: 0,
        mana: 1,
    },

    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::f32(12.5)),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Evasion),
            damage: Some(AbilityDamage::Dynamic(
                DamageRange::new(2, 4),
                DamageType::Fire,
            )),
            ..SpellTargetEffect::default()
        }),
        circle_effect: Some(CircleEffect::new(
            Range::f32(3.5),
            TargetAcquisition::Any,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                damage: Some(AbilityDamage::Fixed(4, DamageType::Fire)),
                ..SpellTargetEffect::default()
            }),
            None,
        )),
        environment_effect: None,
    },
    possible_enhancements: &[&REACH, &MASSIVE_RADIUS, &FIREBALL_INFERNO],

    audio_visuals: AudioVisuals {
        animation_color: RED,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::StraightProjectile {
            trailing_particles: Some(FlipbookId::ShrinkingBlackCloud),
        }),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::FireballHit),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

const FIRE_BOLT_TARGET_DMG: DamageRange = DamageRange::new(2, 4);
pub const FIRE_BOLT: Ability = Ability {
    id: AbilityId::FireBolt,
    name: "Fire bolt",
    description: formatc!(
        "Shoot a projectile that deals |<value>{FIRE_BOLT_TARGET_DMG}| |<fire>|<keyword>fire damage| \
    to one target, and |<value>4| |<fire>|<keyword>fire damage| in a small area."
    ),
    icon: IconId::Fireball,
    cost: Cost {
        ap: 3,
        stamina: 0,
        mana: 1,
    },
    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::Projectile {
        range: Range::f32(12.5),
        impact_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Toughness),
            damage: Some(AbilityDamage::Dynamic(
                DamageRange::new(2, 4),
                DamageType::Fire,
            )),
            ..SpellTargetEffect::default()
        }),
        impact_circle: Some(CircleEffect::new(
            Range::f32(1.5),
            TargetAcquisition::Any,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                damage: Some(AbilityDamage::Fixed(4, DamageType::Fire)),
                ..SpellTargetEffect::default()
            }),
            None,
        )),
    },
    possible_enhancements: &[&REACH, &MASSIVE_RADIUS, &FIREBALL_INFERNO],

    audio_visuals: AudioVisuals {
        animation_color: RED,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::StraightProjectile {
            trailing_particles: Some(FlipbookId::ShrinkingBlackCloud),
        }),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::FireballHit),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        circle_center_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Poof, 0.5)),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

const FROST_BEAM_DMG: DamageRange = DamageRange::new(4, 5);

pub const ENEMY_FROST_BEAM: Ability = Ability {
    id: AbilityId::IceBolt,
    name: "Frost beam",
    description: formatc!(
        "Deal |<value>{}| damage and inflict |<condition>{cond:?}| to all targets in a line.",
        FROST_BEAM_DMG,
        cond = Condition::Frosty
    ),
    icon: IconId::Icebolt,
    cost: Cost {
        ap: 3,
        stamina: 0,
        mana: 1,
    },
    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::Line {
        range: Range::f32(20.5),
        area_effect: AreaEffect {
            acquisition: TargetAcquisition::Any,
            target_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                defense_type: Some(DefenseType::Evasion),
                damage: Some(AbilityDamage::Dynamic(
                    FROST_BEAM_DMG,
                    // TODO frost damage type
                    DamageType::Regular,
                )),
                on_hit: &[apply_condition_rounds(Condition::Frosty, 1)],
            }),
            create_surface: None,
        },
    },
    audio_visuals: AudioVisuals {
        animation_color: SKYBLUE,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::StraightProjectile {
            trailing_particles: Some(FlipbookId::IceGlitter),
        }),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::NoisyCrash),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const ICE_BOLT: Ability = Ability {
    id: AbilityId::IceBolt,
    name: "Ice bolt",

    description: "todo",
    icon: IconId::Icebolt,
    cost: Cost {
        ap: 3,
        stamina: 0,
        mana: 1,
    },
    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::Projectile {
        range: Range::f32(12.5),
        impact_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Toughness),
            // TODO ice damage
            damage: Some(AbilityDamage::Dynamic(
                DamageRange::new(2, 4),
                DamageType::Regular,
            )),
            on_hit: &[apply_condition_rounds(Condition::Frosty, 1)],
            ..SpellTargetEffect::default()
        }),
        impact_circle: None,
    },
    possible_enhancements: &[&REACH],

    audio_visuals: AudioVisuals {
        animation_color: SKYBLUE,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::StraightProjectile {
            trailing_particles: Some(FlipbookId::IceGlitter),
        }),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::NoisyCrash),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const ENEMY_BURNING_ARROW: Ability = Ability {
    id: AbilityId::EnemyBurningArrow,
    name: "Nock burning arrow",
    description: "Prepare a |<keyword>Burning arrow|.",
    icon: IconId::Fireball,
    cost: Cost::of_ap(2),
    target: AbilityTarget::None {
        self_effect: Some(AbilityTargetEffect::Spell(SpellTargetEffect {
            on_hit: &[apply_condition(Condition::PreparedBurningArrow)],
            ..SpellTargetEffect::default()
        })),
        self_circle: None,
        environment_effect: None,
    },

    audio_visuals: AudioVisuals {
        animation_color: RED,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::BuffBrace),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const LIGHTNING_BOLT_REACH: AbilityEnhancement = AbilityEnhancement {
    name: "Reach",
    description: "",
    icon: IconId::Extend,
    cost: Cost {
        ap: 1,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect {
        increased_range_tenths: 80,
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

pub const LIGHTNING_BOLT_UNSTABLE: AbilityEnhancement = AbilityEnhancement {
    name: "Unstable",
    description: formatc!("Inflict |<condition>{:?}|.", Condition::Unstable),
    icon: IconId::Unstable,
    cost: Cost::of_mana(1),
    spell_effect: Some(SpellEnhancementEffect {
        area_on_hit: &[apply_condition(Condition::Unstable)],
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};

const LIGHTNING_BOLT_DMG: DamageRange = DamageRange::new(5, 9);
pub const LIGHTNING_BOLT: Ability = Ability {
    id: AbilityId::LightningBolt,
    name: "Lightning bolt",

    description: formatc!("Deal |<value>{LIGHTNING_BOLT_DMG}| |<lightning>|<keyword>lightning damage| to all targets in a line."),
    icon: IconId::LightningBolt,
    cost: Cost { ap: 3, stamina: 0, mana: 2 },
    roll: Some(RollInstruction::spell()),
    target: AbilityTarget::Line {
        range: Range::f32(12.5),
        area_effect: AreaEffect {
            acquisition: TargetAcquisition::Any,
            target_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                defense_type: Some(DefenseType::Evasion),
                damage: Some(AbilityDamage::Dynamic(
                    LIGHTNING_BOLT_DMG,
                    DamageType::Lightning,
                )),
                ..SpellTargetEffect::default()
            }),
            create_surface: None,
        },
    },
    possible_enhancements: &[&LIGHTNING_BOLT_REACH, &LIGHTNING_BOLT_UNSTABLE],
    audio_visuals: AudioVisuals {
        animation_color: YELLOW,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::Beam(BeamFxId::Lightning)),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::LightningHit),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        character_target_effect: Some(FlipbookWithDuration::new(FlipbookId::Zap, 0.5)),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const KILL: Ability = Ability {
    id: AbilityId::Kill,
    name: "Kill",

    description: "Kill all enemies.",
    icon: IconId::CarefulAim,
    cost: Cost::default(),

    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[],
    target: AbilityTarget::None {
        self_circle: Some(CircleEffect::new(
            Range::of(50),
            TargetAcquisition::Enemies,
            AbilityTargetEffect::Spell(SpellTargetEffect {
                damage: Some(AbilityDamage::Fixed(99, DamageType::Regular)),
                ..SpellTargetEffect::default()
            }),
            None,
        )),
        self_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: BLACK,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Explosion),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const KILL_SELF: Ability = Ability {
    id: AbilityId::KillSelf,
    name: "Kill self",

    description: "Kill self.",
    icon: IconId::Fireball,
    cost: Cost::default(),
    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[],
    target: AbilityTarget::None {
        self_circle: None,
        self_effect: Some(uncontested_spell_effect(&[ApplyEffect::LoseHealth(
            99,
            DamageSource::Unknown,
            DamageType::Regular,
        )])),
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: BLACK,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Explosion),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const SEARING_LIGHT_BURN: AbilityEnhancement = AbilityEnhancement {
    name: "Burn",
    description: "",
    icon: IconId::Inferno,
    cost: Cost {
        ap: 0,
        stamina: 0,
        mana: 1,
    },
    spell_effect: Some(SpellEnhancementEffect {
        target_on_hit: &[apply_condition_stacks(Condition::Burning, 2)],
        ..SpellEnhancementEffect::default()
    }),
    ..AbilityEnhancement::default()
};
pub const SEARING_LIGHT: Ability = Ability {
    id: AbilityId::SearingLight,
    name: "Searing light",

    description: "Envelops the target in blinding light.",
    icon: IconId::SearingLight,
    cost: Cost {
        ap: 3,
        stamina: 0,
        mana: 1,
    },
    roll: Some(RollInstruction::spell()),
    possible_enhancements: &[&SEARING_LIGHT_BURN],
    target: AbilityTarget::Character {
        acquisition: TargetAcquisition::Enemies,
        reach: AbilityReach::Range(Range::of(9)),
        effect: AbilityTargetEffect::Spell(SpellTargetEffect {
            defense_type: Some(DefenseType::Toughness),
            damage: Some(AbilityDamage::Dynamic(
                DamageRange::new(2, 4),
                DamageType::Regular,
            )),
            on_hit: &[apply_condition_rounds(Condition::Blinded, 1)],
            ..SpellTargetEffect::default()
        }),
        circle_effect: None,
        environment_effect: None,
    },
    audio_visuals: AudioVisuals {
        animation_color: YELLOW,
        animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
        initiate_sound: Some(SoundId::ShootSpell),
        resolve_sound: Some(SoundId::Explosion),
        charge_fx: Some(AbilityChargeFx {
            particle_shape: ParticleShape::Circle,
        }),
        ..AudioVisuals::default()
    },
    ..Ability::default()
};

pub const HEALTH_POTION: Consumable = Consumable {
    name: "Health potion",
    icon: EquipmentIconId::HealthPotion,
    ability: &potion_ability(
        AbilityId::HealthPotion,
        "Health potion",
        "Heal |<value>9| health |<heart>| over |<value>3| rounds.",
        &[apply_condition_stacks(Condition::HealthPotionRecovering, 3)],
        COL_RED,
    ),
    ..Consumable::default()
};

pub const MANA_POTION: Consumable = Consumable {
    name: "Mana potion",
    icon: EquipmentIconId::ManaPotion,
    ability: &potion_ability(
        AbilityId::ManaPotion,
        "Mana potion",
        "Restore |<value>5| |<mana>| mana",
        &[ApplyEffect::GainMana(5)],
        COL_BLUE,
    ),
    ..Consumable::default()
};

const fn potion_ability(
    id: AbilityId,
    name: &'static str,
    description: &'static str,
    apply: &'static [ApplyEffect],
    color: Color,
) -> Ability {
    Ability {
        id,
        name,

        description,
        icon: IconId::UseConsumable,
        cost: Cost {
            ap: 1,
            stamina: 0,
            mana: 0,
        },
        possible_enhancements: &[],
        target: AbilityTarget::None {
            self_circle: None,
            self_effect: Some(AbilityTargetEffect::Spell(SpellTargetEffect {
                defense_type: None,
                damage: None,
                on_hit: apply,
            })),
            environment_effect: None,
        },

        audio_visuals: AudioVisuals {
            speech: "Ahh...",
            initiate_sound: Some(SoundId::Gulp),
            animation_color: color,
            animation: AbilityAnimation::ConsumePotion,
            resolve_sound: Some(SoundId::Powerup),
            target_magic_sparks: Some(WHITE),
            target_reaction: AbilityVisualReaction::Enjoy,
            ..AudioVisuals::default()
        },
        ..Ability::default()
    }
}

pub const ADRENALIN_POTION: Consumable = Consumable {
    name: "Adrenaline potion",
    icon: EquipmentIconId::AdrenalinPotion,
    ability: &potion_ability(
        AbilityId::AdrenalinPotion,
        "Adrenaline potion",
        "Gain |<keyword>Adrenalin| for |<value>3| rounds.",
        &[apply_condition_rounds(Condition::Adrenalin, 3)],
        YELLOW,
    ),
    ..Consumable::default()
};

pub const ENERGY_POTION: Consumable = Consumable {
    name: "Energy potion",
    icon: EquipmentIconId::EnergyPotion,
    ability: &potion_ability(
        AbilityId::EnergyPotion,
        "Energy potion",
        "Restore |<value>10| |<stamina>| stamina",
        &[ApplyEffect::GainStamina(10)],
        COL_GREEN_1,
    ),
    ..Consumable::default()
};

pub const ARCANE_POTION: Consumable = Consumable {
    name: "Arcane potion",
    icon: EquipmentIconId::ArcanePotion,
    ability: &potion_ability(
        AbilityId::ArcanePotion,
        "Arcane potion",
        "Gain |<keyword>Arcane Surge|.",
        &[apply_condition_stacks(Condition::ArcaneSurge, 5)],
        PURPLE,
    ),
    ..Consumable::default()
};
