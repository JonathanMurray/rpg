use core::f32;
use std::{cell::Cell, collections::HashMap, fs, rc::Rc, sync::LazyLock};

use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

use crate::{
    bot::{BotAction, BotBehaviour, FighterBehaviour, MageBehaviour},
    core::{
        Ability, ArrowStack, Attributes, Bot, Character, CharacterId, CharacterKind, Condition,
        EquipmentEntry, EquipmentSlotRole::MainHand, HandType, Party, PassiveSkill, PlayerId,
        Position, Shield, Weapon,
    },
    data::{
        quick_attack, ADRENALIN_POTION, ARCANE_BOW, ARCANE_RING, ASSASSINS_VIAL, BAD_BOW,
        BAD_DAGGER, BAD_RAPIER, BAD_SMALL_SHIELD, BAD_SWORD, BAD_WAR_HAMMER, BATTLEMAGE_SIGIL,
        BOSS_AXE, BRACE, CHAIN_MAIL, CHANGE_STANCE, CHEAT_BOW, COLD_ARROW_CONSUMABLE, DASH,
        DASH_MOMENTUM, DRAUG_CLAW, DRAUG_HAUNT, DRAUG_NECKLACE, DRUID_COAT, ENEMY_BRACE,
        ENEMY_BURNING_ARROW, ENEMY_EARTHQUAKE, ENEMY_ESCAPE, ENEMY_FROST_BEAM, ENEMY_RALLY,
        ENEMY_TACKLE, ENERGY_POTION, ENSLAVED_RAPIER, ENSLAVED_SWORD, EXECUTE, EXECUTE_BLOODLUST,
        EXPLODING_ARROW_CONSUMABLE, FIRE_ARROW_CONSUMABLE, FIRE_BOLT, HULDRA_BLOOD_MAGIC,
        HULDRA_INFECT, HUNGERING_BLADE, HUNTERS_CHARM, ICE_BOLT, INSPIRE_BLOODLUST, KILL,
        KILL_SELF, LIGHTNING_BOLT, LIGHTNING_BOLT_REACH, LIQUID_FIRE, LUNGE_ATTACK, MANA_POTION,
        NATURES_BLESSING, NECROTIC_BAND, OLD_FIREBALL, PENETRATING_ARROWS, RAPIER, ROBE, RUBY,
        SAPHIRE, SHACKLED_MIND_EXPOSE, SHIV, SLASHING_RAPIER, SMALL_SHIELD, SPEAR, SPIDER_BITE,
        SPIKE_SHIELD, SPIKE_TRAP, STAFF, STAFF_OF_PRESERVATION, STANCE_BULWARK, STANCE_FURY,
        SWEEP_ATTACK_PUSH, TEST_CHANNEL_NO_TARGET, TEST_CHANNEL_WITH_TARGET, TOXIC_GRENADE,
        WAR_AXE, WAR_HAMMER, ZERO_BOW, ZERO_SWORD,
    },
    grid::{ControlPoint, GameGrid},
    pathfind::{Elevation, Occupation, PathfindGrid, Surface},
    resources::{CharacterSpriteId, GameResources, PortraitId, TerrainId},
    sounds::{SoundId, SoundPlayer},
};

use crate::data::{
    inspire, shield_bash, ARCANE_POTION, BOW, CRIPPLING_SHOT, DAGGER, FIREBALL_INFERNO,
    HEALTH_POTION, INFLICT_WOUNDS, INFLICT_WOUNDS_NECROTIC_INFLUENCE, LEATHER_ARMOR,
    MASSIVE_RADIUS, MEDIUM_SHIELD, NATURES_BLESSING_ENERGIZE, PIERCING_SHOT, REACH, SHACKLED_MIND,
    SHIELD_BASH_KNOCKBACK, SHIRT, SMITE, SWEEP_ATTACK, SWORD,
};

pub fn create_game_grid(
    map_data: &MapData,
    sound_player: SoundPlayer,
    resources: &GameResources,
    party: &Rc<Party>,
) -> GameGrid {
    let mut characters: IndexMap<CharacterId, Rc<Character>> = Default::default();

    let pathfind_grid = Rc::new(PathfindGrid::new(map_data.grid_dimensions));

    for (i, char_data) in map_data.characters.iter().enumerate() {
        let pos = char_data.pos;
        let char = create_character(pos, char_data, Some(party), i as CharacterId);
        pathfind_grid.set_occupied(pos, Occupation::Character(char.id()));
        characters.insert(char.id(), char);
    }

    for (pos, terrain_id) in map_data.terrain_objects.iter() {
        pathfind_grid.set_occupied(*pos, Occupation::Terrain(*terrain_id));
    }
    for (pos, terrain_id) in &map_data.surfaces {
        if let Some((surface, size)) = terrain_id.surface() {
            pathfind_grid.set_surface(*pos, Some(surface), size);
        }
    }
    for (pos, control_point) in &map_data.control_points {
        pathfind_grid
            .control_points
            .borrow_mut()
            .insert(*pos, *control_point);
    }
    for (pos, elevation) in &map_data.elevation {
        pathfind_grid.set_elevation_center(*pos, *elevation);
    }

    let characters_map: HashMap<CharacterId, Rc<Character>> = characters
        .iter()
        .map(|(_id, ch)| (ch.id(), Rc::clone(ch)))
        .collect();
    let mut game_grid = GameGrid::new(
        0,
        characters_map,
        resources.sprites.clone(),
        resources.terrain_atlas.clone(),
        pathfind_grid.clone(),
        map_data.background.clone(),
        map_data.terrain_objects.clone(),
        map_data.decorations.clone(),
        map_data.surfaces.clone(),
        map_data.control_points.clone(),
        sound_player,
    );

    game_grid.refresh_tiles_and_pathfind_grid();

    game_grid
}

#[derive(Debug)]
pub struct MapData {
    pub grid_dimensions: (u32, u32),
    pub elevation: IndexMap<Position, Elevation>,
    pub terrain_objects: IndexMap<Position, TerrainId>,
    pub decorations: IndexMap<Position, TerrainId>,
    pub surfaces: IndexMap<Position, TerrainId>,
    pub control_points: IndexMap<Position, ControlPoint>,
    pub background: IndexMap<Position, TerrainId>,
    pub characters: Vec<CharacterData>,
}

impl MapData {
    pub fn save_to_file(&self, filepath: &str) {
        let terrain_objects = keys_pos_to_str(&self.terrain_objects);
        let elevation = keys_pos_to_str(&self.elevation);
        let background = keys_pos_to_str(&self.background);
        let decorations = keys_pos_to_str(&self.decorations);
        let surfaces = keys_pos_to_str(&self.surfaces);
        let control_points = keys_pos_to_str(&self.control_points);
        let map_data = SerializableMapData {
            grid_dimensions: self.grid_dimensions,
            elevation,
            terrain_objects,
            background,
            decorations,
            surfaces,
            control_points,
            characters: self.characters.clone(),
        };
        let json_str = serde_json::to_string_pretty(&map_data).unwrap();
        fs::write(filepath, json_str).expect("Writing json to file");
    }

    pub fn load_from_file(filepath: &str) -> Self {
        let json = fs::read_to_string(filepath).unwrap();
        let mut map_data = match serde_json::from_str::<SerializableMapData>(&json) {
            Ok(map_data) => map_data,
            Err(e) => {
                println!("File contents: {}", json);
                panic!("Failed to read from file {}: {:?}", filepath, e);
            }
        };

        for (pos, terrain_id) in &map_data.terrain_objects {
            if terrain_id.is_new_water() {
                map_data.surfaces.insert(pos.clone(), *terrain_id);
            }
        }
        map_data.terrain_objects.retain(|_pos, t| !t.is_new_water());

        for ch in &mut map_data.characters {
            ch.pos = (ch.pos.0, ch.pos.1);
        }

        Self {
            grid_dimensions: map_data.grid_dimensions,
            elevation: keys_str_to_pos(&map_data.elevation),
            terrain_objects: keys_str_to_pos(&map_data.terrain_objects),
            background: keys_str_to_pos(&map_data.background),
            decorations: keys_str_to_pos(&map_data.decorations),
            surfaces: keys_str_to_pos(&map_data.surfaces),
            control_points: keys_str_to_pos(&map_data.control_points),
            characters: map_data.characters,
        }
    }
}

fn keys_pos_to_str<V: Copy>(map: &IndexMap<Position, V>) -> IndexMap<String, V> {
    map.iter().map(|(k, v)| (serialise_pos(*k), *v)).collect()
}

fn keys_str_to_pos<V: Copy>(map: &IndexMap<String, V>) -> IndexMap<Position, V> {
    map.iter().map(|(k, v)| (deserialise_pos(k), *v)).collect()
}

fn serialise_pos(pos: Position) -> String {
    format!("{pos:?}")
}

fn deserialise_pos(s: &str) -> Position {
    let without_paren = &s[1..s.len() - 1];
    match &without_paren.split(", ").collect::<Vec<_>>()[..] {
        [x, y] => (x.parse::<i32>().unwrap(), y.parse::<i32>().unwrap()),
        _ => panic!(),
    }
}

#[derive(Serialize, Deserialize, Debug)]
struct SerializableMapData {
    pub grid_dimensions: (u32, u32),
    pub elevation: IndexMap<String, Elevation>,
    pub terrain_objects: IndexMap<String, TerrainId>,
    pub background: IndexMap<String, TerrainId>,
    pub decorations: IndexMap<String, TerrainId>,
    pub surfaces: IndexMap<String, TerrainId>,
    #[serde(default)]
    pub control_points: IndexMap<String, ControlPoint>,
    pub characters: Vec<CharacterData>,
}

#[derive(Serialize, Deserialize, Debug, Copy, Clone, PartialEq)]
pub enum CharacterType {
    Bob,
    Alice,
    Clara,
    Skeleton,
    SkeletonLeader,
    SkeletonBoss,
    Draug,
    Lootgoblin,
    Ogre,
    Huldra,
    Enslaved,
    Pyromaniac,
    GhoulMelee,
    BlueMage,
    BrownMage,
    Scoundrel,
    Bruiser,
    Spider,
}

impl CharacterType {
    pub fn sprite_id(&self) -> CharacterSpriteId {
        match self {
            CharacterType::Bob => CharacterSpriteId::Bob,
            CharacterType::Alice => CharacterSpriteId::Alice,
            CharacterType::Clara => CharacterSpriteId::Clara,
            CharacterType::Skeleton => CharacterSpriteId::Skeleton,
            CharacterType::SkeletonLeader => CharacterSpriteId::Skeleton,
            CharacterType::SkeletonBoss => CharacterSpriteId::SkeletonBoss,
            CharacterType::Draug => CharacterSpriteId::Draug,
            CharacterType::Lootgoblin => CharacterSpriteId::Lootgoblin,
            CharacterType::Ogre => CharacterSpriteId::Ogre,
            CharacterType::Huldra => CharacterSpriteId::Huldra,
            CharacterType::Enslaved => CharacterSpriteId::Enslaved,
            CharacterType::Pyromaniac => CharacterSpriteId::Pyromaniac,
            CharacterType::GhoulMelee => CharacterSpriteId::Ghoul,
            CharacterType::BlueMage => CharacterSpriteId::BlueMage,
            CharacterType::BrownMage => CharacterSpriteId::BrownMage,
            CharacterType::Scoundrel => CharacterSpriteId::Scoundrel,
            CharacterType::Bruiser => CharacterSpriteId::Bruiser,
            CharacterType::Spider => CharacterSpriteId::Spider,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct CharacterData {
    pub type_: CharacterType,
    pub pos: Position,
    pub health: Option<u32>,
    pub main_hand: Option<WeaponId>,
    pub shield: Option<ShieldId>,
    pub name: Option<String>,
}

impl CharacterData {
    pub fn base(type_: CharacterType, pos: Position) -> Self {
        Self {
            type_,
            pos,
            health: None,
            main_hand: None,
            shield: None,
            name: None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Copy, Clone)]
pub enum WeaponId {
    Sword,
    BadSword,
    BadDagger,
    BadRapier,
    EnslavedRapier,
    BadBow,
    WarAxe,
}

#[derive(Serialize, Deserialize, Debug, Copy, Clone)]
pub enum ShieldId {
    BadSmallShield,
}

fn create_weapon(id: WeaponId) -> Weapon {
    match id {
        WeaponId::Sword => SWORD,
        WeaponId::BadSword => BAD_SWORD,
        WeaponId::BadDagger => BAD_DAGGER,
        WeaponId::BadRapier => BAD_RAPIER,
        WeaponId::EnslavedRapier => ENSLAVED_RAPIER,
        WeaponId::BadBow => BAD_BOW,
        WeaponId::WarAxe => WAR_AXE,
    }
}

fn create_shield(id: ShieldId) -> Shield {
    match id {
        ShieldId::BadSmallShield => BAD_SMALL_SHIELD,
    }
}

pub fn create_character(
    pos: Position,
    char_data: &CharacterData,
    party: Option<&Rc<Party>>,
    id: CharacterId,
) -> Rc<Character> {
    let mut char = match char_data.type_ {
        CharacterType::Bob => {
            let char = make_test_fighter(party.unwrap());
            char.position.set(pos);
            char
        }
        CharacterType::Alice => {
            let char = make_test_archer(party.unwrap());
            char.position.set(pos);
            char
        }
        CharacterType::Clara => {
            let char = make_test_mage(party.unwrap());
            char.position.set(pos);
            char
        }
        CharacterType::Skeleton => {
            let skeleton = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(true)), 14.0),
                "Guardian",
                SoundId::Damage,
                PortraitId::Skeleton,
                char_data.type_.sprite_id(),
                Attributes::new(4, 4, 4, 1),
                pos,
            );
            skeleton.health.change_max_value_to(28);
            skeleton.armor_piece.set(Some(SHIRT));
            skeleton.set_weapon(HandType::MainHand, RAPIER);
            skeleton.set_shield(SMALL_SHIELD);

            //skeleton.learn_ability(ENEMY_BRACE);
            //skeleton.learn_ability(ENEMY_SLASHING_ATTACK);
            //skeleton.learn_attack_enhancement(ENEMY_SLASHING);
            skeleton.learn_passive(PassiveSkill::Undead);

            skeleton
        }
        CharacterType::SkeletonLeader => {
            let skeleton = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(true)), 14.0),
                "Skeleton",
                SoundId::Damage,
                PortraitId::Skeleton,
                char_data.type_.sprite_id(),
                Attributes::new(4, 4, 4, 1),
                pos,
            );
            skeleton.health.change_max_value_to(35);
            skeleton.armor_piece.set(Some(LEATHER_ARMOR));
            skeleton.set_weapon(HandType::MainHand, BAD_RAPIER);
            skeleton.set_shield(SMALL_SHIELD);
            skeleton.learn_ability(&ENEMY_RALLY);
            skeleton.learn_passive(PassiveSkill::Undead);
            skeleton
        }
        CharacterType::SkeletonBoss => {
            let skeleton = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(true)), 14.0),
                "Skeleton boss",
                SoundId::Damage,
                PortraitId::Skeleton,
                char_data.type_.sprite_id(),
                Attributes::new(4, 4, 4, 1),
                pos,
            );
            skeleton.health.change_max_value_to(35);
            skeleton.armor_piece.set(Some(LEATHER_ARMOR));
            skeleton.set_weapon(HandType::MainHand, BOSS_AXE);
            skeleton.learn_passive(PassiveSkill::Undead);
            skeleton
        }
        CharacterType::Draug => {
            let draug = Character::new(
                bot(BotBehaviour::Draug(Default::default()), 10.0),
                "Draug",
                SoundId::DamageHuldra,
                PortraitId::Draug,
                char_data.type_.sprite_id(),
                Attributes::new(4, 4, 4, 1),
                pos,
            );
            draug.learn_ability(&DRAUG_CLAW);
            draug.learn_ability(&DRAUG_HAUNT);
            draug.health.change_max_value_to(20);
            draug.learn_passive(PassiveSkill::Undead);
            draug
        }
        CharacterType::Lootgoblin => {
            let goblin = Character::new(
                bot(BotBehaviour::LootGoblin(Default::default()), 10.0),
                "Loot goblin",
                SoundId::Damage,
                PortraitId::Lootgoblin,
                char_data.type_.sprite_id(),
                Attributes::new(4, 4, 4, 1),
                pos,
            );
            goblin.learn_ability(&ENEMY_ESCAPE);
            goblin.health.change_max_value_to(20);
            goblin.receive_condition(Condition::Treasure, Some(5), None);
            goblin
        }
        CharacterType::Pyromaniac => {
            // TODO these should have archer behaviour, i.e. run away from melee
            let ghoul = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(false)), 11.0),
                "Troublemaker",
                SoundId::Damage,
                PortraitId::Pyromaniac,
                char_data.type_.sprite_id(),
                Attributes::new(1, 3, 1, 1),
                pos,
            );
            ghoul.health.change_max_value_to(9);
            ghoul.set_weapon(HandType::MainHand, BAD_BOW);
            ghoul.learn_ability(&ENEMY_BURNING_ARROW);
            ghoul
        }
        CharacterType::GhoulMelee => {
            let ghoul = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(true)), 14.0),
                "Wretch",
                SoundId::Damage,
                PortraitId::Ghoul,
                char_data.type_.sprite_id(),
                Attributes::new(2, 1, 1, 1),
                pos,
            );
            ghoul.health.change_max_value_to(11);
            ghoul.set_weapon(HandType::MainHand, BAD_SWORD);
            ghoul
        }
        CharacterType::BlueMage => {
            let ability = &ENEMY_FROST_BEAM;
            let ghoul = Character::new(
                bot(
                    BotBehaviour::Mage(MageBehaviour::new(vec![
                        BotAction::Ability(ability),
                        BotAction::Attack,
                    ])),
                    14.0,
                ),
                "Cryomancer",
                SoundId::Damage,
                PortraitId::BlueMage,
                char_data.type_.sprite_id(),
                Attributes::new(1, 3, 3, 3),
                pos,
            );
            ghoul.health.change_max_value_to(30);
            ghoul.mana.change_max_value_to(4);
            ghoul.armor_piece.set(Some(SHIRT));
            ghoul.set_weapon(HandType::MainHand, STAFF);
            ghoul.learn_ability(ability);
            //ghoul.learn_ability(&ENEMY_INSPIRE);
            ghoul
        }
        CharacterType::BrownMage => {
            let ability = &ENEMY_EARTHQUAKE;
            let ghoul = Character::new(
                bot(
                    BotBehaviour::Mage(MageBehaviour::new(vec![
                        BotAction::Ability(ability),
                        BotAction::Attack,
                    ])),
                    14.0,
                ),
                "Rock flinger",
                SoundId::Damage,
                PortraitId::BrownMage,
                char_data.type_.sprite_id(),
                Attributes::new(3, 1, 3, 3),
                pos,
            );
            ghoul.health.change_max_value_to(35);
            ghoul.mana.change_max_value_to(4);
            ghoul.armor_piece.set(Some(LEATHER_ARMOR));
            ghoul.set_weapon(HandType::MainHand, STAFF);
            ghoul.learn_ability(ability);
            //ghoul.learn_ability(&ENEMY_INSPIRE);
            ghoul
        }
        CharacterType::Scoundrel => {
            let scoundrel = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(true)), 14.0),
                "Scoundrel",
                SoundId::Damage,
                PortraitId::Scoundrel,
                char_data.type_.sprite_id(),
                Attributes::new(2, 1, 1, 1),
                pos,
            );
            scoundrel.health.change_max_value_to(13);
            scoundrel.armor_piece.set(Some(SHIRT));
            scoundrel.set_weapon(HandType::MainHand, BAD_SWORD);
            scoundrel
        }
        CharacterType::Spider => {
            let bite_ability = &SPIDER_BITE;
            let spider = Character::new(
                bot(
                    BotBehaviour::Mage(MageBehaviour::new(vec![BotAction::Ability(bite_ability)])),
                    14.0,
                ),
                "Spider",
                SoundId::Damage,
                PortraitId::Spider,
                char_data.type_.sprite_id(),
                Attributes::new(1, 3, 1, 1),
                pos,
            );

            spider.learn_ability(bite_ability);
            spider.health.change_max_value_to(8);
            spider
        }
        CharacterType::Bruiser => {
            let bruiser = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(true)), 14.0),
                "Bruiser",
                SoundId::Damage,
                PortraitId::Bruiser,
                char_data.type_.sprite_id(),
                Attributes::new(4, 4, 4, 1),
                pos,
            );

            bruiser.health.change_max_value_to(24);
            bruiser.armor_piece.set(Some(SHIRT));
            bruiser.set_weapon(HandType::MainHand, RAPIER);
            bruiser.set_shield(SMALL_SHIELD);
            bruiser
        }
        CharacterType::Ogre => {
            let ogre = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(true)), 12.0),
                "Ogre",
                SoundId::DamageOgre,
                PortraitId::Ogre,
                CharacterSpriteId::Ogre,
                Attributes::new(9, 4, 3, 1),
                pos,
            );
            ogre.health.change_max_value_to(43);
            ogre.armor_piece.set(Some(CHAIN_MAIL));
            ogre.set_weapon(HandType::MainHand, BAD_WAR_HAMMER);
            ogre.learn_ability(&ENEMY_TACKLE);
            ogre.learn_passive(PassiveSkill::BloodRage);
            ogre
        }
        CharacterType::Huldra => {
            let huldra = Character::new(
                //bot(BotBehaviour::Magi(Default::default()), 9.0),
                bot(BotBehaviour::Huldra(Default::default()), 12.0),
                "Huldra",
                SoundId::DamageHuldra,
                PortraitId::Huldra,
                CharacterSpriteId::Huldra,
                Attributes::new(2, 5, 9, 3),
                pos,
            );
            huldra.learn_ability(&HULDRA_BLOOD_MAGIC);
            huldra.learn_ability(&HULDRA_INFECT);
            huldra.learn_passive(PassiveSkill::SwampDweller);
            huldra.armor_piece.set(Some(SHIRT));
            //huldra.set_weapon(HandType::MainHand, BAD_SWORD);
            huldra.health.change_max_value_to(40);
            huldra
        }
        CharacterType::Enslaved => {
            let enslaved = Character::new(
                bot(BotBehaviour::Fighter(FighterBehaviour::new(true)), 12.0),
                "Enslaved",
                SoundId::DamageOgre,
                PortraitId::Enslaved,
                CharacterSpriteId::Enslaved,
                Attributes::new(5, 5, 2, 1),
                pos,
            );
            enslaved.health.change_max_value_to(24);
            enslaved.armor_piece.set(Some(CHAIN_MAIL));
            enslaved.set_weapon(HandType::MainHand, ENSLAVED_SWORD);
            enslaved.learn_passive(PassiveSkill::RisingTemper);
            enslaved.learn_passive(PassiveSkill::SwampDweller);
            enslaved
        }
    };

    if let Some(health) = char_data.health {
        char.health.change_max_value_to(health);
    }
    if let Some(weapon_id) = char_data.main_hand {
        char.set_weapon(HandType::MainHand, create_weapon(weapon_id));
    }
    if let Some(shield_id) = char_data.shield {
        char.set_shield(create_shield(shield_id));
    }
    if let Some(name) = &char_data.name {
        char.name = name.clone();
    }

    if !char.player_controlled() {
        if char.shield().is_some() {
            char.learn_passive(PassiveSkill::ShieldBearer);
        }
        if let Some(mut weapon) = char.weapon(HandType::MainHand) {
            // Deflection on enemy is unfun. It's not clear that they will have
            // bonus evasion against melee attacks.
            // An alternative would be that we add a PassiveSkill for it, but
            // it might be too much unnecessary complexity for the player.
            weapon.equip.deflection = 0;
            char.set_weapon(HandType::MainHand, weapon);
        }
    }

    char.set_id(id);
    Rc::new(char)
}

fn bot(behaviour: BotBehaviour, move_speed: f32) -> CharacterKind {
    CharacterKind::Bot(Box::new(Bot {
        behaviour,
        base_movement: move_speed,
    }))
}

pub fn make_starting_party() -> (Rc<Party>, Vec<Character>) {
    let party = Rc::new(Party {
        money: Cell::new(8),
        stash: Default::default(),
    });

    let alice = Character::new(
        CharacterKind::Player(Rc::clone(&party), PlayerId::Alice),
        "Ylva",
        SoundId::DamageFemale,
        PortraitId::Alice,
        CharacterSpriteId::Alice,
        Attributes::new(3, 5, 3, 3),
        (1, 10),
    );
    alice.set_weapon(HandType::MainHand, BOW);
    alice.try_gain_equipment(EquipmentEntry::Weapon(DAGGER));

    alice.try_gain_equipment(EquipmentEntry::Consumable(FIRE_ARROW_CONSUMABLE));

    alice.armor_piece.set(Some(SHIRT));
    alice.learn_ability(&DASH);
    alice.learn_ability(inspire());

    let bob = Character::new(
        CharacterKind::Player(Rc::clone(&party), PlayerId::Bob),
        "Gorm",
        SoundId::DamageBob,
        PortraitId::Bob,
        CharacterSpriteId::Bob,
        Attributes::new(5, 3, 3, 1),
        (2, 10),
    );
    bob.set_weapon(HandType::MainHand, SWORD);
    bob.set_shield(SMALL_SHIELD);
    bob.armor_piece.set(Some(SHIRT));
    bob.learn_ability(&DASH);
    bob.learn_ability(shield_bash());
    bob.learn_ability_enhancement(&SHIELD_BASH_KNOCKBACK);
    //bob.learn_ability_enhancement(&DASH_MOMENTUM);
    bob.try_gain_equipment(EquipmentEntry::Consumable(HEALTH_POTION));

    //bob.learn_ability(&CHANGE_STANCE);
    //bob.learn_attack_enhancement(*quick_attack());

    let player_characters = vec![alice, bob];

    (party, player_characters)
}

pub fn make_medium_clara(party: &Rc<Party>) -> Character {
    let clara = Character::new(
        CharacterKind::Player(Rc::clone(party), PlayerId::Clara),
        "Idun",
        SoundId::DamageFemale,
        PortraitId::Clara,
        CharacterSpriteId::Clara,
        Attributes::new(2, 2, 3, 7),
        (3, 10),
    );
    clara.set_weapon(HandType::MainHand, STAFF);
    clara.armor_piece.set(Some(SHIRT));
    clara.learn_ability(&DASH);
    clara.learn_ability(&FIRE_BOLT);
    clara.learn_ability_enhancement(&REACH);
    clara.learn_ability(&SHACKLED_MIND);

    clara
}

pub fn make_test_fighter(party: &Rc<Party>) -> Character {
    let test_fighter = Character::new(
        CharacterKind::Player(Rc::clone(party), PlayerId::Bob),
        "Test fighter",
        SoundId::DamageBob,
        PortraitId::Bob,
        CharacterSpriteId::Bob,
        Attributes::new(5, 3, 1, 1),
        (2, 10),
    );
    test_fighter.set_weapon(HandType::MainHand, SWORD);
    test_fighter.set_shield(SMALL_SHIELD);
    test_fighter.armor_piece.set(Some(LEATHER_ARMOR));

    test_fighter.stamina.lose(4);

    // TODO: lunge attack, not working properly? Weird targetting and resulted in a
    // stackoverflow when trying to commit it
    test_fighter.learn_ability(shield_bash());
    test_fighter.learn_ability_enhancement(&SHIELD_BASH_KNOCKBACK);
    test_fighter.learn_ability(&CHANGE_STANCE);
    test_fighter.learn_ability(&DASH);
    test_fighter.learn_ability_enhancement(&DASH_MOMENTUM);
    test_fighter.learn_attack_enhancement(*quick_attack());
    test_fighter.learn_ability(&SWEEP_ATTACK);
    test_fighter.health.lose(10);
    test_fighter.try_gain_equipment(EquipmentEntry::Weapon(BOW));
    test_fighter.try_gain_equipment(EquipmentEntry::Consumable(SHIV));
    test_fighter.try_gain_equipment(EquipmentEntry::Consumable(SHIV));
    test_fighter.try_gain_equipment(EquipmentEntry::Consumable(SHIV));
    test_fighter
}

pub fn make_test_archer(party: &Rc<Party>) -> Character {
    let test_archer = Character::new(
        CharacterKind::Player(Rc::clone(party), PlayerId::Alice),
        "Test archer",
        SoundId::DamageFemale,
        PortraitId::Alice,
        CharacterSpriteId::Alice,
        Attributes::new(3, 5, 3, 3),
        (1, 10),
    );
    test_archer.set_weapon(HandType::MainHand, BOW);
    test_archer.armor_piece.set(Some(SHIRT));

    test_archer.try_gain_equipment(EquipmentEntry::Consumable(EXPLODING_ARROW_CONSUMABLE));
    test_archer.try_gain_equipment(EquipmentEntry::Consumable(COLD_ARROW_CONSUMABLE));
    test_archer.health.lose(10);

    test_archer.trinket.set(Some(NECROTIC_BAND));
    test_archer.learn_ability(&NATURES_BLESSING);
    test_archer.learn_ability_enhancement(&NATURES_BLESSING_ENERGIZE);
    test_archer.learn_attack_enhancement(CRIPPLING_SHOT);
    test_archer.learn_ability(&PIERCING_SHOT);
    test_archer.learn_ability(inspire());
    test_archer.learn_ability_enhancement(&INSPIRE_BLOODLUST);
    test_archer.learn_ability(&DASH);
    test_archer.learn_passive(PassiveSkill::Reaper);

    test_archer
}

pub fn make_high_level_party() -> (Rc<Party>, Vec<Character>) {
    let party = Rc::new(Party {
        money: Cell::new(8),
        stash: Default::default(),
    });

    let alice = make_test_archer(&party);
    let bob = make_test_fighter(&party);
    let clara = make_test_mage(&party);

    let player_characters = vec![clara, alice, bob];

    (party, player_characters)
}

fn make_test_mage(party: &Rc<Party>) -> Character {
    let clara = Character::new(
        CharacterKind::Player(Rc::clone(party), PlayerId::Clara),
        "Test mage",
        SoundId::DamageFemale,
        PortraitId::Clara,
        CharacterSpriteId::Clara,
        Attributes::new(2, 2, 3, 7),
        (3, 10),
    );
    clara.set_weapon(HandType::MainHand, STAFF_OF_PRESERVATION);
    // TODO:
    clara.armor_piece.set(Some(ROBE));
    clara.learn_passive(PassiveSkill::CriticalCharge);
    clara.learn_ability(&FIRE_BOLT);
    clara.learn_ability(&LIGHTNING_BOLT);
    clara.learn_ability(&SHACKLED_MIND);
    clara.learn_ability_enhancement(&REACH);
    clara.learn_ability_enhancement(&MASSIVE_RADIUS);
    clara.mana.lose(9);
    clara.trinket.set(Some(BATTLEMAGE_SIGIL));
    //clara.learn_ability(MIND_BLAST);

    // TODO

    clara.try_gain_equipment(EquipmentEntry::Consumable(MANA_POTION));
    clara.try_gain_equipment(EquipmentEntry::Consumable(ARCANE_POTION));
    clara.try_gain_equipment(EquipmentEntry::Consumable(LIQUID_FIRE));
    clara.try_gain_equipment(EquipmentEntry::Consumable(TOXIC_GRENADE));
    clara
}
