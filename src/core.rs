use std::borrow::Cow;
use std::cell::{Cell, RefCell};

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt::{self, Display};
use std::mem::{self, discriminant};
use std::rc::{Rc, Weak};
use std::sync::mpsc::channel;
use std::sync::OnceLock;

use clap::builder::styling::Effects;
use const_format::marker_traits::FormatMarker;
use const_format::{formatc, formatcp, impl_fmt, ConstDebug, Formatter};
use indexmap::IndexMap;
use macroquad::color::{Color, BLACK};
use macroquad::texture::Texture2D;
use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::action_button::ButtonAction;
use crate::bot::BotBehaviour;
use crate::core::AppliedEffect::GainedActionPoints;
use crate::d20::{self, probability_of_d20_reaching, roll_d20_with_advantage, DiceRollBonus};

use crate::data::{quick_attack, FIRE_BOLT, UNDEFINED_ABILITY};
use crate::game_ui::UsabilityProblem;
use crate::game_ui_connection::{ActionOrSwitchTo, DebugEvent, GameUserInterfaceConnection};
use crate::grid::{ControlPoint, ParticleShape, PointTargetKind};
use crate::init_fight_map::GameInitState;
use crate::pathfind::{
    Collision, Elevation, Occupation, PathfindGrid, Surface, SurfaceBrushSize, TargetLine,
};
use crate::resources::IconId::Equip;
use crate::resources::{
    BeamFxId, CharacterSpriteId, EquipmentIconId, EquipmentSpriteId, FlipbookId, IconId,
    PortraitId, StatusId,
};
use crate::sounds::SoundId;
use crate::tooltip::Keyword;
use crate::util::{are_entities_within_melee, line_visitor, plus_minus, CustomShuffle};

pub type Position = (i32, i32);

pub const MAX_ACTION_POINTS: u32 = 5;
pub const ACTION_POINTS_PER_TURN: u32 = 4;

pub const MOVE_DISTANCE_PER_RESOURCE: u32 = 5;

pub const MOVE_COST_FACTOR_IN_LIQUID: f32 = 2.0;

pub const OPPORTUNITY_ATTACK_COST: Cost = Cost {
    ap: 1,
    stamina: 1,
    mana: 0,
};

#[derive(Debug)]
enum ActionOutcome {
    AttackHit { victim_id: CharacterId, damage: u32 },
    AbilityHitEnemies,
    Default,
}

pub struct CoreGame {
    pub characters: Characters,
    pub active_character_id: CharacterId,
    user_interface: GameUserInterfaceConnection,
    pub pathfind_grid: Rc<PathfindGrid>,
    round_index: u32,
    round_length: u32,
}

impl CoreGame {
    pub fn new(user_interface: GameUserInterfaceConnection, init_state: &GameInitState) -> Self {
        let characters = Characters::new(init_state.characters.clone());

        let round_length = characters.iter().count() as u32;
        Self {
            characters,
            active_character_id: init_state.active_character_id,
            user_interface,
            pathfind_grid: init_state.pathfind_grid.clone(),
            round_index: 0,
            round_length,
        }
    }

    pub async fn run(mut self) -> Result<(), DebugEvent> {
        for character in self.characters.iter() {
            character.on_battle_start();
            self.handle_character_standing_on_surface(character).await;
        }

        self.on_character_positions_changed();
        self.spawn_undeads_at_start_of_battle().await;
        for player_char in self.player_characters() {
            self.set_character_part_of_active_group(player_char).await;
        }
        self.ui_handle_event(GameEvent::NewRoundStarted(0)).await;

        loop {
            println!(
                "UI SELECT ACTION ... (active char = {})",
                self.active_character().name
            );

            // There can be deferred effects from round initialisation, e.g. ShieldBearer passive granting condition on start of round
            for ch in self.characters.iter() {
                for deferred in ch.deferred_effects.take() {
                    self.perform_apply_effect(deferred.effect, ch, deferred.label)
                        .await;
                }
            }

            //self.ui_handle_queued_events().await;

            let enemy_count = self
                .characters
                .iter()
                .filter(|character| !character.player_controlled())
                .count();

            if enemy_count == 0 {
                println!("No enemies remaining. Exiting game loop");
                self.ui_handle_event(GameEvent::GameOver(GameOverType::Victory))
                    .await;
                return Ok(());
            }
            if enemy_count == self.characters.0.len() {
                self.ui_handle_event(GameEvent::GameOver(GameOverType::Defeat))
                    .await;
                return Ok(());
            }

            self.handle_character_standing_on_surface(self.active_character())
                .await;

            let channeled_action = self
                .active_character()
                .take_ready_channeled()
                .map(|use_ability| Action::UseAbility(use_ability));

            let action_or_character_change = match channeled_action {
                Some(a) => ActionOrSwitchTo::Action(Some(Box::new(a))),
                None => self.user_interface.select_action(&self).await?,
            };

            let action = match action_or_character_change {
                ActionOrSwitchTo::Action(action) => action,
                ActionOrSwitchTo::SwitchTo(character_id) => {
                    assert!(self.active_character_id != character_id);
                    assert!(!self
                        .characters
                        .get(character_id)
                        .has_taken_a_turn_this_round
                        .get());
                    self.active_character_id = character_id;
                    self.notify_ui_of_new_active_char().await;
                    continue;
                }
            };

            let mut turn_ended = false;
            let did_attack_or_use_ability = matches!(
                action.as_deref(),
                Some(Action::Attack { .. } | Action::UseAbility { .. })
            );

            if let Some(action) = action {
                //let mut killed_by_action: HashMap<CharacterId, Position> = HashMap::new();
                let action_outcome = self.perform_action(*action).await?;

                if let ActionOutcome::AttackHit { victim_id, damage } = action_outcome {
                    let victim = self.characters.get(victim_id);

                    let character = self.active_character();
                    let is_within_melee =
                        within_melee(character.position.get(), victim.position.get());
                    let can_react = !victim.is_dead()
                        && !victim.usable_on_hit_reactions(is_within_melee).is_empty();
                    if can_react {
                        if let Some(reaction) = self
                            .user_interface
                            .choose_hit_reaction(
                                &self,
                                self.active_character_id,
                                victim_id,
                                damage,
                                is_within_melee,
                            )
                            .await?
                        {
                            self.perform_on_hit_reaction(victim_id, reaction).await;
                        }
                    }
                }

                let active_char = self.active_character();

                for stance in active_char.recently_exited_stances.take() {
                    if let Some(effect) = stance.on_exit_self_effect() {
                        self.perform_apply_effect(effect, active_char, stance.condition().name())
                            .await;
                    }
                }
            } else {
                // CHARACTER ENDED THEIR TURN
                //let name_tag = self.active_character().name_tag();
                //self.log(format!("|{}| ended their turn", name_tag)).await;

                self.perform_end_of_turn_active_character().await;
                self.active_character().is_part_of_active_group.set(false);
                //println!("active char ended their turn");
                self.active_character_id = self.characters.next_id();
                self.set_character_part_of_active_group(self.active_character())
                    .await;

                self.notify_ui_of_new_active_char().await;

                turn_ended = true;
            }

            for ch in self.characters.iter() {
                for dmg_type in ch.recently_received_damage_types.take() {
                    if dmg_type == DamageType::Fire {
                        let water_evaporated = self
                            .perform_character_lose_condition(ch, Condition::Wet, "Fire")
                            .await;

                        if water_evaporated {
                            self.ui_handle_event(GameEvent::CharacterWaterEvaporated {
                                character_id: ch.id(),
                            })
                            .await;
                        }

                        let frost_melted = self
                            .perform_character_lose_condition(ch, Condition::Frosty, "Fire")
                            .await;
                        if frost_melted {
                            self.perform_character_receive_condition(
                                ch,
                                ApplyCondition::rounds(Condition::Wet, 1),
                                "Melting frost",
                            )
                            .await;
                        }
                    }
                }
            }

            self.perform_pushed_characters().await?;

            for ch in self.characters.iter() {
                // Handle deferred effects, except those that should be deferred until after death animations have played
                let effects: Vec<DeferredEffect> = ch
                    .deferred_effects
                    .borrow_mut()
                    .extract_if(.., |deferred| !deferred.wait_until_after_death_animations)
                    .collect();
                for deferred in effects {
                    self.perform_apply_effect(deferred.effect, ch, deferred.label)
                        .await;
                }
            }

            // We must make sure to have a valid (alive, existing) active_character_id before handing over control
            // to the UI, as it may ask us about the active character.
            let active_character_died = self.active_character().is_dead();
            if active_character_died {
                println!("ACTIVE CHAR DIED");
                //dbg!(self.active_character_id);
                self.active_character()
                    .has_taken_a_turn_this_round
                    .set(true);
                self.active_character_id = self.characters.next_id();
            }

            let mut killed_by_action = vec![];

            for ch in self.characters.iter() {
                if ch.is_dead() {
                    println!(
                        "{} is dead. Marking pos {:?} as not occupied",
                        ch.name,
                        ch.pos()
                    );
                    self.pathfind_grid
                        .remove_occupied(ch.pos(), Occupation::Character(ch.id()));
                    if ch.is_swamp_dweller() {
                        self.handle_swamp_dweller_left_poison(ch).await;
                    }

                    killed_by_action.push((ch.id(), ch.pos()));
                }
            }

            if !killed_by_action.is_empty() {
                //let num_killed = killed_by_action.len() as u32;
                let active_char = self.active_character();
                if let Some((sta, ap)) = active_char.reaper_resource_gains() {
                    // Defer until after death animations
                    active_char.defer_effect_until_after_death_animations(
                        "Reaper",
                        ApplyEffect::GainStamina(sta),
                    );
                    active_char.defer_effect_until_after_death_animations(
                        "Reaper",
                        ApplyEffect::GainActionPoints(ap),
                    );
                }

                if let Some((amount, cause)) = active_char.healing_on_kill() {
                    active_char.defer_effect_until_after_death_animations(
                        cause,
                        ApplyEffect::GainHealth(amount),
                    );
                }

                for char in self.characters.iter() {
                    if char.has_condition(&Condition::StanceBerserk) {
                        for (_ch_id, death_pos) in &killed_by_action {
                            if are_entities_within_melee(char.pos(), *death_pos) {
                                char.defer_effect_until_after_death_animations(
                                    Condition::StanceBerserk.name(),
                                    ApplyEffect::GainActionPoints(STANCE_BERSERK_AP_AMOUNT),
                                );
                                char.defer_effect_until_after_death_animations(
                                    Condition::StanceBerserk.name(),
                                    ApplyEffect::GainMovement(STANCE_ACROBAT_MOVE_AMOUNT),
                                );
                            }
                        }
                    }
                }
            }

            let dead_character_ids = self.characters.remove_dead();

            if !dead_character_ids.is_empty() {
                for dead_id in &dead_character_ids {
                    for ch in self.characters.iter() {
                        ch.set_not_engaged_by(*dead_id);
                        ch.set_not_engaging(*dead_id);
                    }
                }

                let new_active = if active_character_died {
                    Some(self.active_character_id)
                } else {
                    None
                };
                self.ui_handle_event(GameEvent::CharactersDying {
                    characters: dead_character_ids.clone(),
                })
                .await;
                self.ui_handle_event(GameEvent::CharactersDied {
                    characters: dead_character_ids.clone(),
                    new_active,
                })
                .await;
            }

            // Important (for visual clarity) that death animations are performed before these deferred effects
            for ch in self.characters.iter() {
                for deferred in ch.deferred_effects.take() {
                    self.perform_apply_effect(deferred.effect, ch, deferred.label)
                        .await;
                }
            }

            // ... but at the same time, we don't want to lie to the UI and claim that the new turn started
            // before the character died.
            if active_character_died {
                println!("active char died");

                self.notify_ui_of_new_active_char().await;
                turn_ended = true;
            }

            if !self.active_character().player_controlled() && did_attack_or_use_ability {
                // Don't rush to the next thing, after a bot did something
                self.ui_handle_event(GameEvent::DelayUi { duration: 0.8 })
                    .await;
            }

            if turn_ended {
                let new_round = self
                    .characters
                    .iter()
                    .all(|ch| ch.has_taken_a_turn_this_round.get());

                if new_round {
                    //println!("NEW ROUND STARTED!");

                    for character in self.characters.iter() {
                        character.on_new_round();
                    }

                    if self.active_character().player_controlled() {
                        // Player chars can act "simultaneously"
                        for player_char in self.player_characters() {
                            self.set_character_part_of_active_group(player_char).await;
                        }
                    }

                    self.round_index += 1;

                    self.ui_handle_event(GameEvent::NewRoundStarted(self.round_index))
                        .await;
                }

                let game_time = self.current_time();
                //println!("UPDATING GAME TIME:");
                //dbg!(game_time);
                //println!("-----------------------------------");

                for character in self.characters.iter() {
                    let expired_conditions = character.set_current_game_time(game_time);

                    for condition in expired_conditions {
                        self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
                            character: character.id(),
                            applied_effect: AppliedEffect::LostCondition { condition },
                            source: "".into(),
                        })
                        .await;
                    }
                }
            }
        }
    }

    async fn spawn_undeads_at_start_of_battle(&self) {
        let mut spawners = vec![];
        for ch in self.characters.iter() {
            if let Some(cp) = self.pathfind_grid.control_points().get(&ch.pos()) {
                if cp == &ControlPoint::Spawn {
                    spawners.push(ch.id());
                }
            }
        }
        if !spawners.is_empty() {
            self.ui_handle_event(GameEvent::CharactersSpawning {
                characters: spawners,
            })
            .await;
        }
    }

    async fn set_character_part_of_active_group(&self, character: &Character) {
        let was_already = character.is_part_of_active_group.get();
        if !was_already {
            character.is_part_of_active_group.set(true);
            self.perform_start_of_turn_character(character).await;
        } else {
            println!("({} was already part of active group)", character.name);
        }
    }

    async fn perform_pushed_characters(&self) -> Result<(), DebugEvent> {
        // First collect everyone that is being pushed
        let mut pushed_chars: HashMap<CharacterId, PushVector> = Default::default();
        for ch in self.characters.iter() {
            if let Some(vector) = ch.push_vector.take() {
                pushed_chars.insert(ch.id(), vector);
            }
        }

        while !pushed_chars.is_empty() {
            let mut not_yet_handled: HashSet<CharacterId> = pushed_chars.keys().copied().collect();
            let mut handled: HashSet<CharacterId> = Default::default();
            let mut pending_moves = vec![];
            let mut pending_collisions = vec![];
            let mut movement_deadlock = false;
            while !not_yet_handled.is_empty() {
                let n = not_yet_handled.len();
                for (ch_id, vector) in pushed_chars.iter_mut() {
                    if handled.contains(ch_id) {
                        // Was already handled in a previous iteration - should not be moved further right now
                        continue;
                    }

                    let char = self.characters.get_rc(*ch_id);
                    let outcome = self
                        .perform_character_pushed_one_step(char, *vector)
                        .await?;

                    let mut defer_this_char = false;
                    // If all remaining characters have become deadlocked, they shouldn't defer any longer.
                    // It's probably a frontal collision.
                    if !movement_deadlock {
                        if let PushOutcome::Collision { others } = &outcome {
                            for other_id in others {
                                if not_yet_handled.contains(other_id) {
                                    // We are colliding into a character that hasn't yet performed its movement.
                                    // Let that character (potentially) move, and then retry in the next iteration
                                    defer_this_char = true;
                                }
                            }
                        }
                    }

                    if !defer_this_char {
                        match &outcome {
                            PushOutcome::Collision { others } => {
                                let collision_force = vector.distance();
                                let description = if others.is_empty() {
                                    "Collision into terrain"
                                } else {
                                    "Collision into others"
                                };

                                pending_collisions.push(CollisionEvent {
                                    character_id: *ch_id,
                                    damage: collision_force,
                                    // filled in later
                                    actual_health_lost: 0,
                                    description: description.to_string(),
                                    move_direction: vector.xy(),
                                });
                                let char_name = &self.characters.get(*ch_id).name;
                                for collider in others {
                                    pending_collisions.push(CollisionEvent {
                                        character_id: *collider,
                                        damage: collision_force,
                                        // filled in later
                                        actual_health_lost: 0,
                                        description: format!("Collision by {}", char_name),
                                        move_direction: (0, 0),
                                    });
                                }
                                // Collision => No longer being pushed.
                                *vector = PushVector::zero();
                            }
                            PushOutcome::BalanceOnLedge => {
                                self.ui_handle_event(GameEvent::CharacterBalancedOnEdge {
                                    character: *ch_id,
                                    direction: vector.xy(),
                                })
                                .await;
                                // Stopped at ledge => No longer being pushed
                                *vector = PushVector::zero();
                            }
                            PushOutcome::Move {
                                destination,
                                move_type,
                            } => {
                                let distance = ((destination.0 - char.pos().0).abs()
                                    + (destination.1 - char.pos().1).abs())
                                    as u32;
                                //dbg!(distance);

                                // We will animate the movement of all characters concurrently, later
                                pending_moves.push((
                                    *ch_id,
                                    char.pos(),
                                    *destination,
                                    move_type.movement_type(),
                                ));
                                // But we have to update the character's position here already, to free the position
                                // for any other character moving behind us, along the same path
                                self.change_character_position(char, *destination).await;

                                vector.decrement(distance);
                            }
                        }

                        handled.insert(*ch_id);
                        not_yet_handled.remove(ch_id);
                    }
                }
                // All characters were delayed in this iteration, i.e. they all wait for eachother to (possibly) move before committing to
                // a collision outcome. Now they'll be forbidden to defer.
                movement_deadlock = n == not_yet_handled.len();
            }

            pushed_chars.retain(|_, vector| !vector.is_zero());

            self.animate_pending_moves(&pending_moves).await?;

            // All the characters that are being pushed lose all their engagements (incoming and outgoing)
            // (You can't actively engage in melee combat with someone who's being pushed around)
            for (ch_id, ..) in pending_moves.iter().copied() {
                let char = self.characters.get(ch_id);
                for other in self.characters.iter() {
                    other.set_not_engaged_by(ch_id);
                    other.set_not_engaging(ch_id);
                    char.set_not_engaged_by(other.id());
                    char.set_not_engaging(other.id());
                }
            }

            self.on_character_positions_changed();

            self.perform_pending_collisions(pending_collisions).await;
        }

        println!("DONE");

        Ok(())
    }

    async fn perform_pending_collisions(&self, pending_collisions: Vec<CollisionEvent>) {
        let mut collisions = vec![];
        for mut collision in pending_collisions {
            let character = self.characters.get(collision.character_id);
            collision.damage = DamageCalculator::collision(character, &collision).run(Some(self));
            let health_lost =
                self.character_lose_health(character, collision.damage, DamageType::Regular);
            collision.actual_health_lost = health_lost;
            collisions.push(collision);
        }
        self.ui_handle_event(GameEvent::CharactersCollided { collisions })
            .await;
    }

    async fn perform_character_pushed_one_step(
        &self,
        character: &Character,
        vector: PushVector,
    ) -> Result<PushOutcome, DebugEvent> {
        let vector = vector.xy();

        let dx = vector.0.signum();
        let dy = vector.1.signum();
        let remaining_dist = vector.0.abs() + vector.1.abs();

        let mut falling = false;
        let mut next_pos = character.pos();

        const MAX_ITERATIONS: u32 = 10;

        for _ in 0..MAX_ITERATIONS {
            next_pos.0 += dx;
            next_pos.1 += dy;
            if let Some(collision) = self
                .pathfind_grid
                .check_collision(Some(Occupation::Character(character.id())), next_pos)
            {
                match collision {
                    Collision::Characters(chars) => {
                        if falling {
                            // Landing spot blocked by characters => just pretend we never fell of the ledge, to keep things simple
                            return Ok(PushOutcome::BalanceOnLedge);
                        } else {
                            // Colliding with other characters
                            let mut others = vec![];
                            for other_id in chars {
                                others.push(other_id);
                            }
                            return Ok(PushOutcome::Collision { others });
                        }
                    }
                    Collision::Elevation(elevation) => {
                        if !falling {
                            if let Some(char_elevation) =
                                self.pathfind_grid.elevation(character.pos())
                            {
                                if char_elevation == Elevation::High && elevation == Elevation::Wall
                                {
                                    // Colliding (from highground) into a wall
                                    return Ok(PushOutcome::Collision { others: vec![] });
                                } else if remaining_dist < 2 {
                                    // Too low speed to fall of the ledge; the character manages to keep their balance
                                    return Ok(PushOutcome::BalanceOnLedge);
                                } else {
                                    // Falling of a ledge
                                    falling = true;
                                    println!("Started falling.");
                                }
                            } else {
                                // Colliding into a wall/highground
                                return Ok(PushOutcome::Collision { others: vec![] });
                            }
                        }
                    }
                    Collision::Terrain => {
                        // Ignore terrain collision while falling, to not collide with a ledge that we're falling off
                        if !falling {
                            return Ok(PushOutcome::Collision { others: vec![] });
                        }
                    }
                }
            } else {
                // No collision => either we landed after falling, or we moved successfully along the ground
                let move_type = if falling {
                    PushMoveType::Air
                } else {
                    PushMoveType::Ground
                };

                return Ok(PushOutcome::Move {
                    destination: next_pos,
                    move_type,
                });
            }

            // We're simulating a fall; keep iterating and look for a landing spot
            assert_eq!(falling, true);
        }

        // No successful destination was found even after all iterations (can happen if the push vector leads out of the game grid)
        // Treat as "balancing on ledge"
        return Ok(PushOutcome::BalanceOnLedge);
    }

    async fn notify_ui_of_new_active_char(&self) {
        self.ui_handle_event(GameEvent::NewActiveCharacter {
            new_active: self.active_character_id,
        })
        .await;
    }

    pub fn active_character(&self) -> &Character {
        self.characters.get(self.active_character_id)
    }

    pub fn enemies(&self) -> impl Iterator<Item = &Rc<Character>> {
        self.characters.iter().filter(|ch| !ch.player_controlled())
    }

    pub fn player_characters(&self) -> impl Iterator<Item = &Rc<Character>> {
        self.characters.iter().filter(|ch| ch.player_controlled())
    }

    pub fn is_players_turn(&self) -> bool {
        self.active_character().player_controlled()
    }

    pub fn player_positions(&self) -> Vec<Position> {
        let mut positions = vec![];
        for character in self.characters.iter() {
            if character.player_controlled() {
                positions.push(character.pos());
            }
        }
        positions
    }

    async fn perform_action(&mut self, action: Action) -> Result<ActionOutcome, DebugEvent> {
        let actor = self.characters.get_rc(self.active_character_id);
        if !self
            .active_character()
            .can_use_base_action(action.base_action())
        {
            // Not ideal to warn. Can happen (correctly) for example by using an AP-discounted attack action, while not affording the base action
            println!("WARN: {:?} cannot use base action {:?}", actor, action)
        }

        match action {
            Action::Attack {
                hand,
                enhancements,
                target,
            } => {
                let defender = self.characters.get_rc(target);

                assert!(
                    actor
                        .reaches_with_attack(
                            hand,
                            defender.position.get(),
                            enhancements.iter().map(|e| e.effect)
                        )
                        .1
                        != ActionReach::No
                );

                let mut action_point_cost = actor.attack_action_point_cost(hand) as i32;

                for enhancement in &enhancements {
                    action_point_cost += enhancement.cost.ap as i32;
                    action_point_cost -= enhancement.effect.action_point_discount as i32;
                    actor.spend_stamina(enhancement.cost.stamina);
                    actor.spend_mana(enhancement.cost.mana);
                    actor.on_mana_changed();
                }

                self.perform_spend_ap(actor, action_point_cost as u32).await;

                let is_within_melee = within_melee(actor.pos(), defender.pos());

                // Opportunity attack vs ranged attacker
                if !is_within_melee {
                    for other_char in self.characters.iter() {
                        let unfriendly =
                            other_char.player_controlled() != actor.player_controlled();
                        if unfriendly
                            && within_melee(actor.pos(), other_char.pos())
                            && target != other_char.id()
                            && other_char.can_use_opportunity_attack(actor.id())
                        {
                            let reactor = other_char;
                            let chooses_to_use_opportunity_attack = self
                                .user_interface
                                .choose_opportunity_attack_against_other_attacker(
                                    self,
                                    reactor.id(),
                                    actor.id(),
                                    target,
                                )
                                .await?;

                            //dbg!(chooses_to_use_opportunity_attack);

                            if chooses_to_use_opportunity_attack {
                                // Opportunity attack vs ranged attacker
                                self.perform_opportunity_attack(reactor, actor).await;
                            }
                        }
                    }
                }

                if actor.is_dead() {
                    Ok(ActionOutcome::Default)
                } else {
                    let enhancements: Vec<NamedAttackEffect> =
                        enhancements.iter().map(|e| e.named_effect()).collect();

                    actor.set_facing_toward(defender.pos());

                    self.ui_handle_event(GameEvent::AttackWasInitiated {
                        actor: self.active_character_id,
                        target,
                    })
                    .await;

                    let prepared_roll = roll_for_attack(
                        actor,
                        defender,
                        &enhancements,
                        0,
                        &SimulationInput {
                            predetermined_roll: None,
                            pathfind_grid: &self.pathfind_grid,
                        },
                    );

                    let will_miss = predict_attack(
                        &self.characters,
                        actor,
                        hand,
                        &enhancements,
                        defender,
                        None,
                        false,
                        &SimulationInput {
                            predetermined_roll: Some(prepared_roll.result),
                            pathfind_grid: &self.pathfind_grid,
                        },
                    )
                    .highest_hit_type
                        == HitType::Miss;

                    let mut reaction = None;

                    // Don't ask player for reaction if the attack will miss anyway
                    if !will_miss {
                        // TODO: Should not be able to react when flanked?
                        let defender_can_react_to_attack = !defender
                            .usable_on_attacked_reactions(is_within_melee, true)
                            .is_empty();

                        if defender_can_react_to_attack {
                            let r = self
                                .user_interface
                                .choose_ongoing_attack_reaction(
                                    self,
                                    self.active_character_id,
                                    target,
                                    target,
                                    prepared_roll.clone(),
                                )
                                .await?;
                            if let Some(r) = r {
                                reaction = Some((target, r));
                            }
                        } else {
                            for ch in self.characters.iter() {
                                let is_ally =
                                    ch.player_controlled() == defender.player_controlled();
                                if is_ally
                                    && are_entities_within_melee(defender.pos(), ch.pos())
                                    && !ch
                                        .usable_on_attacked_reactions(is_within_melee, false)
                                        .is_empty()
                                {
                                    let r = self
                                        .user_interface
                                        .choose_ongoing_attack_reaction(
                                            self,
                                            self.active_character_id,
                                            target,
                                            ch.id(),
                                            prepared_roll.clone(),
                                        )
                                        .await?;
                                    if let Some(r) = r {
                                        reaction = Some((ch.id(), r));
                                        break;
                                    }
                                }
                            }
                        };

                        if let Some((reactor, reaction)) = reaction {
                            let reactor = self.characters.get(reactor);
                            reactor.set_facing_toward(actor.pos());
                            let with_shield = reaction.used_hand == Some(HandType::OffHand);
                            self.ui_handle_event(GameEvent::CharacterReactedToAttacked {
                                reactor: reactor.id(),
                                attacker_pos: actor.pos(),
                                with_shield,
                            })
                            .await;

                            let cost = reactor.on_attacked_reaction_cost(&reaction);
                            self.perform_spend_ap(reactor, cost.ap).await;
                            reactor.spend_stamina(cost.stamina);
                            reactor.on_used_on_attacked_reaction(reaction);
                        }
                    }

                    // Regular attack action
                    let event = Self::perform_attack(
                        actor,
                        hand,
                        &enhancements,
                        defender,
                        0,
                        reaction,
                        &prepared_roll,
                        ActionPerformanceMode::Real(self),
                        None,
                    )
                    .await;
                    self.handle_ui_on_non_ability_attack(event.clone()).await;

                    if event.outcome.hit_type == HitType::Miss
                        && actor.has_equipped_melee_weapon()
                        && defender.has_condition(&Condition::StanceWind)
                    {
                        let chooses_to_use_opportunity_attack = self
                            .user_interface
                            .choose_opportunity_attack_against_other_attacker(
                                self,
                                defender.id(),
                                actor.id(),
                                defender.id(),
                            )
                            .await?;

                        if chooses_to_use_opportunity_attack {
                            // Opportunity attack vs miss (Wind stance)
                            self.perform_opportunity_attack(defender, actor).await;
                        }
                    }

                    if actor.has_condition(&Condition::StanceAcrobat) {
                        self.perform_apply_effect(
                            ApplyEffect::GainMovement(STANCE_ACROBAT_MOVE_AMOUNT),
                            actor,
                            "Acrobat stance",
                        )
                        .await;
                    }

                    let outcome = ActionOutcome::AttackHit {
                        victim_id: event.target,
                        damage: event.outcome.damage,
                    };
                    Ok(outcome)
                }
            }

            Action::UseAbility(use_ability) => {
                let use_ability_now;

                if use_ability.ability.channel_one_turn_before_cast {
                    if actor.lose_condition(Condition::ChannelingAbility) {
                        // The character was already channeling, so they must have paid for the ability
                        // on a previous turn already.
                        use_ability_now = Some(use_ability);
                    } else {
                        self.perform_pay_for_ability(
                            actor,
                            use_ability.ability,
                            &use_ability.enhancements,
                        )
                        .await;

                        self.perform_apply_effect(
                            apply_condition(Condition::ChannelingAbility),
                            actor,
                            use_ability.ability.name,
                        )
                        .await;

                        *actor.channeled_ability.borrow_mut() = Some(ChanneledAbility {
                            use_ability,
                            countdown: 1,
                        });
                        // Will channel for one turn, and automatically cast at the start of next turn
                        use_ability_now = None;
                    }
                } else {
                    self.perform_pay_for_ability(
                        actor,
                        use_ability.ability,
                        &use_ability.enhancements,
                    )
                    .await;
                    use_ability_now = Some(use_ability);
                }

                let ability_resolved_events;
                match use_ability_now {
                    Some(use_ability) => {
                        let ability = use_ability.ability;

                        actor.maybe_set_ability_cooldown(ability);

                        ability_resolved_events = Self::perform_ability(
                            actor,
                            ability,
                            &use_ability.enhancements,
                            &use_ability.target,
                            ActionPerformanceMode::Real(self),
                        )
                        .await;

                        if ability.id == AbilityId::Dash {
                            self.perform_apply_effect(
                                lose_condition(Condition::OneQuickDash),
                                actor,
                                Condition::StanceAggressive.name(),
                            )
                            .await;
                        }

                        if let Some(idx) = use_ability.equipment_index_to_consume {
                            let consumable = actor.spend_consumable_in_inventory(idx);
                            self.ui_handle_event(GameEvent::ConsumableWasUsed {
                                user: actor.id(),
                                consumable: *consumable,
                            })
                            .await;
                        }
                    }
                    None => {
                        // TODO: should character automatically end their turn?
                        self.ui_handle_event(GameEvent::AbilityStartedChanneling {
                            actor: self.active_character_id,
                        })
                        .await;
                        ability_resolved_events = vec![];
                    }
                }

                let mut enemies_hit = vec![];
                for event in ability_resolved_events {
                    event.collect_enemies_hit(&mut enemies_hit);
                }

                for enemy_id in &enemies_hit {
                    let victim = self.characters.get(*enemy_id);
                    if !victim.player_controlled() {
                        self.perform_enemy_treasure_on_hit(victim).await;
                    }
                }

                let outcome = if enemies_hit.is_empty() {
                    ActionOutcome::Default
                } else {
                    ActionOutcome::AbilityHitEnemies
                };

                Ok(outcome)
            }

            Action::Move {
                extra_cost,
                positions,
                total_distance,
            } => {
                self.perform_spend_ap(actor, extra_cost).await;

                let paid_distance = extra_cost as f32 * actor.move_distance_per_resource();
                if total_distance > paid_distance {
                    actor.spend_movement(total_distance - paid_distance);
                } else if total_distance < paid_distance {
                    actor.gain_movement(paid_distance - total_distance);
                }

                self.ui_handle_event(GameEvent::MovementWasInitiated {
                    character: self.active_character_id,
                    positions: positions.clone(),
                })
                .await;

                self.perform_movement(self.active_character_id, positions, MovementType::Regular)
                    .await?;
                Ok(ActionOutcome::Default)
            }

            Action::ChangeEquipment { from, to } => {
                if actor.enabled_quick_actions.get() {
                    actor.spend_stamina(1);
                } else {
                    self.perform_spend_ap(actor, 1).await;
                }
                actor.swap_equipment_slots(from, to);
                self.ui_handle_event(GameEvent::CharacterChangedEquipment)
                    .await;
                Ok(ActionOutcome::Default)
            }
        }
    }

    async fn perform_apply_effect(
        &self,
        apply_effect: ApplyEffect,
        character: &Character,
        source: impl Into<Cow<'static, str>>,
    ) {
        let (applied, line) = self.do_apply_effect(apply_effect, Some(character), None, character);
        if let Some(applied) = applied {
            self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
                character: character.id(),
                applied_effect: applied,
                source: source.into(),
            })
            .await;
        }
    }

    async fn perform_spend_ap(&self, character: &Character, amount: u32) {
        character.spend_ap(amount);

        self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
            character: character.id(),
            applied_effect: AppliedEffect::LostActionPoints(amount),
            source: "".into(),
        })
        .await;
    }

    async fn ui_handle_event(&self, event: GameEvent) {
        self.user_interface.handle_event(self, event).await
    }

    async fn handle_ui_on_non_ability_attack(&self, event: AttackedEvent) {
        let target = event.target;

        self.ui_handle_event(GameEvent::Attacked(event)).await;

        // Treasure for ability-based attacks is handled by a different code-path.
        // What's important is that the treasure is rewarded (audio/gfx-wise) AFTER
        // the attack.
        let victim = self.characters.get(target);
        if !victim.player_controlled() {
            self.perform_enemy_treasure_on_hit(victim).await;
        }
    }

    async fn animate_pending_moves(
        &self,
        moves: &[(CharacterId, Position, Position, MovementType)],
    ) -> Result<(), DebugEvent> {
        let mut moved_events = vec![];
        for (ch_id, from, to, movement_type) in moves.iter().copied() {
            moved_events.push(MovedEvent {
                character: ch_id,
                from,
                to,
                movement_type,
                // TODO: is it a problem that we pretend zero step_idx here? no footstep sounds since knockback...
                step_idx: 0,
            })
        }

        self.ui_handle_event(GameEvent::ManyMoved(moved_events))
            .await;

        for (ch_id, _from, _to, movement_type) in moves.iter().copied() {
            if movement_type == MovementType::Falling {
                let char = self.characters.get(ch_id);
                self.perform_losing_health(char, 2, DamageSource::Falling, DamageType::Regular)
                    .await;
            }
        }

        Ok(())
    }

    async fn perform_movement(
        &self,
        character_id: CharacterId,
        mut positions: Vec<Position>,
        movement_type: MovementType,
    ) -> Result<(), DebugEvent> {
        let character = self.characters.get_rc(character_id);
        //dbg!(("perform movement: {:?}", &positions));
        let start_position = positions.remove(0);
        assert!(start_position == character.pos());
        assert!(
            !positions.is_empty(),
            "movement must consist of more than just the start position"
        );

        let immune_to_opportunity_attacks = character.is_immune_to_opportunity_attack();

        let mut step_idx = 0;

        while !positions.is_empty() {
            let new_position = positions[0];
            if new_position == character.pos() {
                panic!(
                    "Character {} tried to move 0 distance from {:?}",
                    character.id(),
                    character.pos()
                );
            }

            if !(0..self.pathfind_grid.dimensions().0 as i32).contains(&new_position.0)
                || !(0..self.pathfind_grid.dimensions().1 as i32).contains(&new_position.1)
            {
                panic!(
                    "Character {} tried to move out of the map, from {:?} to {:?}",
                    character.id(),
                    character.pos(),
                    new_position
                )
            }

            for other_char in self.characters.iter() {
                let can_opportunity_attack = other_char.can_use_opportunity_attack(character.id())
                    && !immune_to_opportunity_attacks;

                // TODO: should also work on enemies that get PUSHED into range (?)
                if is_moving_into_enemy_range(character, character.pos(), new_position, other_char)
                {
                    let has_special_opportunity_attack = other_char
                        .weapon(HandType::MainHand)
                        .map(|w| w.can_opportunity_attack_target_that_enters_range)
                        .unwrap_or_default();
                    if can_opportunity_attack && has_special_opportunity_attack {
                        let reactor = other_char;
                        let mut movement = vec![character.pos()];
                        movement.extend_from_slice(&positions);

                        if self
                            .ui_choose_movement_opportunity_attack(reactor, character, movement)
                            .await?
                        {
                            // MoveIntoRange opportunity attack
                            self.perform_opportunity_attack(reactor, character).await;
                        }
                    }
                }

                if is_moving_out_of_enemy_range(
                    character,
                    character.pos(),
                    new_position,
                    other_char,
                ) {
                    // Mover disengages before going out of range; otherwise if other char chooses to attack
                    // the mover will weirdly stop to face the attacker, due to engagers generally facing
                    // eachother
                    character.set_not_engaging(other_char.id());
                    other_char.set_not_engaged_by(character.id());

                    if can_opportunity_attack {
                        // Movement opportunity attack
                        if movement_type == MovementType::Regular {
                            let reactor = other_char;

                            let mut movement = vec![character.pos()];
                            movement.extend_from_slice(&positions);
                            if self
                                .ui_choose_movement_opportunity_attack(reactor, character, movement)
                                .await?
                            {
                                // Movement opportunity attack
                                self.perform_opportunity_attack(reactor, character).await;
                            }
                        }
                    }

                    // Need to remove any engagement that may have been caused by opportunity attack
                    character.set_not_engaging(other_char.id());
                    other_char.set_not_engaged_by(character.id());

                    // Both characters are now out of range, and neither is engaging
                    other_char.set_not_engaging(character.id());
                    character.set_not_engaged_by(other_char.id());
                }
            }

            if character.is_dead() {
                println!("Breaking out of movement loop as the mover died");
                break;
            }

            let id = character.id();

            if movement_type != MovementType::KnockedBack {
                character.set_facing_toward(new_position);
            }

            self.ui_handle_event(GameEvent::Moved(MovedEvent {
                character: id,
                from: character.pos(),
                to: new_position,
                movement_type,
                step_idx,
            }))
            .await;

            self.change_character_position(character, new_position)
                .await;

            positions.remove(0);
            step_idx += 1;
        }

        self.on_character_positions_changed();

        Ok(())
    }

    async fn ui_choose_movement_opportunity_attack(
        &self,
        reactor: &Character,
        target: &Character,
        movement: Vec<Position>,
    ) -> Result<bool, DebugEvent> {
        self.user_interface
            .choose_movement_opportunity_attack(self, reactor.id(), target.id(), movement)
            .await
    }

    async fn perform_opportunity_attack(&self, reactor: &Rc<Character>, target: &Rc<Character>) {
        reactor.set_facing_toward(target.pos());

        self.ui_handle_event(GameEvent::CharacterReactedWithOpportunityAttack {
            reactor: reactor.id(),
        })
        .await;

        self.perform_spend_ap(reactor, OPPORTUNITY_ATTACK_COST.ap)
            .await;
        if reactor.player_controlled() {
            reactor.spend_stamina(OPPORTUNITY_ATTACK_COST.stamina);
        }

        self.ui_handle_event(GameEvent::AttackWasInitiated {
            actor: reactor.id(),
            target: target.id(),
        })
        .await;

        let prepared_roll = roll_for_attack(
            reactor,
            target,
            &[],
            0,
            &SimulationInput {
                predetermined_roll: None,
                pathfind_grid: &self.pathfind_grid,
            },
        );

        // opportunity attack
        let event = Self::perform_attack(
            reactor,
            HandType::MainHand,
            &[],
            target,
            0,
            None,
            &prepared_roll,
            ActionPerformanceMode::Real(self),
            None,
        )
        .await;
        self.handle_ui_on_non_ability_attack(event).await;
        self.ui_handle_event(GameEvent::AfterOpportunityAttack)
            .await;
    }

    async fn on_enter_or_start_turn_in_surface(&self, character: &Character, surface: Surface) {
        match surface {
            Surface::Fire => {
                // TODO maybe take less immediate damage if character was wet, and emit visual steam effect
                self.perform_losing_health(
                    character,
                    2,
                    DamageSource::FireSurface,
                    DamageType::Fire,
                )
                .await;
                self.perform_character_receive_condition(
                    character,
                    ApplyCondition::stacks(Condition::Burning, 2),
                    "Fire surface",
                )
                .await;
            }
            Surface::Spikes => {
                self.perform_character_receive_condition(
                    character,
                    ApplyCondition::stacks(Condition::Bleeding, 1),
                    "Spikes surface",
                )
                .await;
            }
            _ => {}
        }
    }

    async fn perform_character_lose_condition(
        &self,
        ch: &Character,
        condition: Condition,
        reason: &'static str,
    ) -> bool {
        if ch.lose_condition(condition) {
            self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
                character: ch.id(),
                applied_effect: AppliedEffect::LostCondition { condition },
                source: reason.into(),
            })
            .await;
            true
        } else {
            false
        }
    }

    async fn perform_character_receive_condition(
        &self,
        character: &Character,
        apply_condition: ApplyCondition,
        source: &'static str,
    ) {
        let ends_at = apply_condition
            .duration_rounds
            .map(|rounds| self.current_time() + (rounds * self.round_length));
        let did_receive =
            character.receive_condition(apply_condition.condition, apply_condition.stacks, ends_at);
        if did_receive {
            self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
                character: character.id(),
                applied_effect: AppliedEffect::GainedCondition(apply_condition),
                source: source.into(),
            })
            .await;
        }
    }

    async fn handle_swamp_dweller_left_poison(&self, character: &Character) {
        let mut poison_area = vec![];
        self.pathfind_grid.traverse_surface_cells(
            character.pos(),
            Surface::Poison,
            None,
            |x, y| {
                poison_area.push((x, y));
            },
        );

        let still_poisonous = self.characters.iter().any(|other| {
            other.id() != character.id()
                && other.is_swamp_dweller()
                && poison_area.contains(&other.pos())
        });

        if !still_poisonous {
            self.perform_environment_effect(
                EnvironmentEffect::ConvertSurface(Surface::Poison, Surface::Water),
                character.pos(),
                &mut vec![],
            )
            .await;
        }
    }

    async fn handle_character_standing_on_surface(&self, character: &Character) {
        //println!("HANDLE CHAR LIQUID {} t={}", character.name, game_time);
        if let Some(surface) = self.pathfind_grid.surface(character.pos()) {
            if surface.is_liquid() && !character.has_condition(&Condition::Wet) {
                let source = "Water surface";
                self.perform_character_receive_condition(
                    character,
                    ApplyCondition::rounds(Condition::Wet, 1),
                    source,
                )
                .await;
                self.perform_character_lose_condition(character, Condition::Burning, source)
                    .await;
            }
            if surface == Surface::Poison {
                if !character.has_condition(&Condition::Poisoned) && !character.is_swamp_dweller() {
                    self.perform_character_receive_condition(
                        character,
                        ApplyCondition::rounds(Condition::Poisoned, 1),
                        "Poison surface",
                    )
                    .await;
                }
            }
        }
    }

    fn calculate_num_adjacent_enemies(&self, character: &Character) -> u32 {
        let mut positions = vec![];
        for char in self.characters.iter() {
            positions.push((char.pos(), char.player_controlled()));
        }

        let mut num_adjacent_enemies = 0;
        for (pos, player_controlled) in &positions {
            if *player_controlled != character.player_controlled()
                && are_entities_within_melee(*pos, character.pos())
            {
                num_adjacent_enemies += 1;
            }
        }

        num_adjacent_enemies
    }

    async fn change_character_position(&self, character: &Character, new_position: Position) {
        let prev_position = character.pos();
        let new_surface = self.pathfind_grid.surface(new_position);

        self.pathfind_grid
            .change_character_position(character.id(), prev_position, new_position);

        let prev_surface = self.pathfind_grid.surface(character.pos());
        if character.is_swamp_dweller() {
            if new_surface.is_none() && prev_surface == Some(Surface::Poison) {
                self.handle_swamp_dweller_left_poison(character).await;
            }
        }

        if new_surface == Some(Surface::Spikes) {
            self.perform_losing_health(
                character,
                1,
                DamageSource::SpikesSurface,
                DamageType::Regular,
            )
            .await;
        }

        if let Some(surface) = new_surface {
            if prev_surface != new_surface {
                self.on_enter_or_start_turn_in_surface(character, surface)
                    .await;
            }
        }

        character.set_position(new_position);

        if character.is_swamp_dweller() {
            let surface = self.pathfind_grid.surface(character.pos());
            if surface == Some(Surface::Water) {
                self.perform_environment_effect(
                    EnvironmentEffect::ConvertSurface(Surface::Water, Surface::Poison),
                    character.pos(),
                    &mut vec![],
                )
                .await;
            }
        }

        self.handle_character_standing_on_surface(character).await;
    }

    fn on_character_positions_changed(&self) {
        let mut positions = vec![];
        for character in self.characters.iter() {
            positions.push((character.pos(), character.player_controlled()));
        }

        for character in self.characters.iter() {
            if character.has_passive(PassiveSkill::ThrillOfBattle) {
                let mut num_adjacent_enemies = 0;
                for (pos, player_controlled) in &positions {
                    if *player_controlled != character.player_controlled()
                        && are_entities_within_melee(*pos, character.pos())
                    {
                        num_adjacent_enemies += 1;
                    }
                }
                //dbg!(num_adjacent_enemies);
                character
                    .conditions
                    .borrow_mut()
                    .add_or_remove(Condition::ThrillOfBattle, num_adjacent_enemies >= 2);
            }
        }

        for character in self.characters.iter() {
            if let Some(a) = character.channeled_ability.borrow_mut().as_mut() {
                if let ActionTarget::TargetLine { tl, .. } = &mut a.use_ability.target {
                    // A projectile's line is affected by obstructing characters, and therefore needs to be
                    // recalculated when characters move. This recalculation affects both how it's being displayed
                    // on the grid (as a preview), as well as the ability's eventual execution.
                    tl.invalidated = true;
                }
            }
        }
    }

    fn do_apply_effect_according_to_hit_type_and_target(
        &self,
        hit_type: HitType,
        mut effect: ApplyEffect,
        giver: Option<&Character>,
        area_center: Option<Position>,
        receiver: &Character,
        applied_effects: &mut Vec<AppliedEffect>,
        from_enhancement: bool,
    ) -> String {
        modify_effect_by_hit_type(&mut effect, hit_type);
        let (applied, log_line) = self.do_apply_effect(effect, giver, area_center, receiver);
        if let Some(applied) = applied {
            applied_effects.push(applied);
        } else {
            if matches!(effect, ApplyEffect::Pushed(..)) {
                applied_effects.push(AppliedEffect::Resisted { knockback: true });
            } else if !applied_effects.contains(&AppliedEffect::Resisted { knockback: false }) {
                applied_effects.push(AppliedEffect::Resisted { knockback: false });
            }
        }

        if from_enhancement {
            format!("{} (|<enhancement>| |<faded>enhancement|)", log_line)
        } else {
            log_line
        }
    }

    fn do_apply_effect(
        &self,
        effect: ApplyEffect,
        giver: Option<&Character>,
        area_center: Option<Position>,
        receiver: &Character,
    ) -> (Option<AppliedEffect>, String) {
        let mut actual_effect = None;

        let mut do_lose_health = |damage, source, damage_type| {
            let damage =
                DamageCalculator::generic(receiver, damage, source, damage_type).run(Some(self));
            let lost = self.character_lose_health(receiver, damage, damage_type);
            actual_effect = Some(AppliedEffect::LostHealth {
                damage,
                actual_lost: lost,
                source,
                damage_type,
            });
            dbg!(actual_effect);
            lost
        };

        let line = match effect {
            ApplyEffect::LoseActionPoints(n) => {
                if n > 0 {
                    let lost = receiver.action_points.lose(n);
                    actual_effect = Some(AppliedEffect::LostActionPoints(lost));
                }
                format!("  |{}| lost |<value>{}| |<ap>| AP", receiver.name_tag(), n)
            }
            ApplyEffect::GainActionPoints(n) => {
                if n > 0 {
                    let gained = receiver.action_points.gain(n);
                    actual_effect = Some(AppliedEffect::GainedActionPoints(gained));
                }
                format!(
                    "  |{}| gained |<value>{}| |<ap>| AP",
                    receiver.name_tag(),
                    n
                )
            }
            ApplyEffect::GainStamina(n) => {
                if n > 0 {
                    let gained = receiver.stamina.gain(n);
                    actual_effect = Some(AppliedEffect::GainedStamina(gained));
                    format!(
                        "  |{}| gained |<value>{}| |<stamina>| stamina",
                        receiver.name_tag(),
                        gained
                    )
                } else {
                    format!("  |{}| gained no stamina", receiver.name_tag())
                }
            }
            ApplyEffect::GainMana(n) => {
                if n > 0 {
                    let gained = receiver.gain_mana(n);
                    actual_effect = Some(AppliedEffect::GainedMana(gained));
                    format!(
                        "  |{}| gained |<value>{}| mana",
                        receiver.name_tag(),
                        gained
                    )
                } else {
                    format!("  |{}| gained no mana", receiver.name_tag())
                }
            }
            ApplyEffect::GainMovement(n) => {
                if n > 0 {
                    receiver.gain_movement(n as f32);
                    actual_effect = Some(AppliedEffect::GainedMovement(n));
                    format!("  |{}| gained |<value>{}| movement", receiver.name_tag(), n)
                } else {
                    format!("  |{}| gained no movement", receiver.name_tag())
                }
            }
            ApplyEffect::DealDamage(ability_dmg) => match ability_dmg {
                AbilityDamage::Fixed(damage, damage_type) => {
                    if damage > 0 {
                        let lost = do_lose_health(damage, DamageSource::Unknown, damage_type);
                        format!("  |{}| took |<value>{}| damage", receiver.name_tag(), lost)
                    } else {
                        format!("  |{}| took no damage", receiver.name_tag())
                    }
                }
                AbilityDamage::Dynamic(damage_range, damage_type) => {
                    let damage_factor = rand::rng().random();
                    let damage = damage_range.resolve(damage_factor);
                    let _lost = do_lose_health(damage, DamageSource::Unknown, damage_type);
                    format!(
                        "  |{}| took |<value>{}| damage |<faded>({}-{})|",
                        receiver.name_tag(),
                        damage,
                        damage_range.min,
                        damage_range.max()
                    )
                }
            },
            ApplyEffect::LoseHealth(damage, source, damage_type) => {
                if damage > 0 {
                    let lost = do_lose_health(damage, source, damage_type);
                    format!("  |{}| lost |<value>{}| health", receiver.name_tag(), lost)
                } else {
                    format!("  |{}| lost no health", receiver.name_tag())
                }
            }
            ApplyEffect::GainHealth(n) => {
                if n > 0 {
                    let gained = self.character_gain_health(receiver, n);
                    actual_effect = Some(AppliedEffect::GainedHealth(gained));
                    format!(
                        "  |{}| gained |<value>{}| health |<heart>|",
                        receiver.name_tag(),
                        gained
                    )
                } else {
                    format!("  |{}| gained no health", receiver.name_tag())
                }
            }
            ApplyEffect::Condition(apply_condition) => {
                match self.apply_condition_on_character(apply_condition, receiver) {
                    Ok(line) => {
                        actual_effect = Some(AppliedEffect::GainedCondition(apply_condition));
                        line
                    }
                    Err(line) => line,
                }
            }
            ApplyEffect::EnterStance(stance) => {
                let line = self.character_enter_stance(stance, receiver);
                actual_effect = Some(AppliedEffect::EnteredStance(stance));
                line
            }
            ApplyEffect::LoseCondition { condition } => {
                let prev_stacks = receiver.get_condition_stacks(condition);
                let did_clear = receiver.clear_condition(condition);
                let mut line = "".to_string();
                if did_clear {
                    line.push_str(&format!(
                        "  |{}| lost {}",
                        receiver.name_tag(),
                        condition.name_with_icon()
                    ));
                    if prev_stacks > 0 {
                        line.push_str(&format!(" ({})", prev_stacks));
                    }
                    actual_effect = Some(AppliedEffect::LostCondition { condition });
                }
                line
            }
            ApplyEffect::Pushed(base_push_amount) => {
                let giver = giver.unwrap();
                let mut source_pos = giver.pos();

                if let Some(center) = area_center {
                    // The knockback originates from the area center, unless the area was centered directly on this target
                    if center != receiver.pos() {
                        source_pos = center;
                    }
                }

                let push_amount = effective_push_amount(base_push_amount, giver, receiver);
                if push_amount > 0 {
                    let vector = pushed_vector(source_pos, receiver.pos(), push_amount);
                    receiver.push_vector.set(Some(vector));
                    actual_effect = Some(AppliedEffect::WasPushed(base_push_amount));
                    format!(
                        "  |{}| was |<status>{:?}| pushed ({})",
                        receiver.name_tag(),
                        StatusId::Pushed,
                        push_amount
                    )
                } else {
                    format!("  |{}| stood their ground", receiver.name_tag(),)
                }
            }
            ApplyEffect::Escape => {
                receiver.has_escaped_from_battle.set(true);
                // "Dead" is not quite true, but a simple hack to remove the character from the game
                receiver.receive_condition(Condition::Dead, None, None);
                format!("  |{}| escaped from battle.", receiver.name_tag())
            }
        };

        (actual_effect, line)
    }

    fn current_time(&self) -> u32 {
        //dbg!(self.active_character().name);
        let char = self.active_character();
        let t_in_round = if char.player_controlled() {
            // Treat player turns as simultaneous
            0
        } else {
            char.index_in_round.get().unwrap()
        };
        self.round_index * self.round_length + t_in_round
    }

    fn character_enter_stance(&self, stance: Stance, character: &Character) -> String {
        for s in Stance::all() {
            let exited = character.lose_condition(s.condition());
            if exited {
                // If we applied the effect from here, it would be difficult to propagate
                // that information upward (in order to show it in the UI), so instead we defer
                // it to after the action.
                character.recently_exited_stances.borrow_mut().push(*s);
            }
        }
        let did_receive = character.receive_condition(stance.condition(), None, None);
        assert!(did_receive);

        format!(
            "  |{}| entered {}",
            character.name_tag(),
            stance.condition().name_with_icon()
        )
    }

    fn apply_condition_on_character(
        &self,
        apply_condition: ApplyCondition,
        receiver: &Character,
    ) -> Result<String, String> {
        let cond_str = apply_condition.condition.name_with_icon();

        if apply_condition.stacks == Some(0) || apply_condition.duration_rounds == Some(0) {
            return Err(format!("  {} was not applied", cond_str));
        }

        let ends_at = apply_condition
            .duration_rounds
            .map(|rounds| self.current_time() + (rounds * self.round_length));
        let did_receive =
            receiver.receive_condition(apply_condition.condition, apply_condition.stacks, ends_at);

        if did_receive {
            let mut line = format!("  |{}| gained: {}", receiver.name_tag(), cond_str);
            if let Some(stacks) = apply_condition.stacks {
                line.push_str(&format!(" x {}", stacks));
            }
            if let Some(duration) = apply_condition.duration_rounds {
                line.push_str(&format!(" ({})", duration));
            }
            Ok(line)
        } else {
            Err(format!(
                "  |{}| is immune to {}",
                receiver.name_tag(),
                cond_str
            ))
        }
    }

    async fn perform_pay_for_ability(
        &self,
        actor: &Character,
        ability: &Ability,
        enhancements: &[&AbilityEnhancement],
    ) {
        let mut spent_mana_on_enhancements = false;

        let cost = actor.ability_cost(ability);
        let mut ap_cost = cost.ap;

        actor.spend_mana(ability.cost.mana);
        actor.spend_stamina(cost.stamina);
        for enhancement in enhancements {
            ap_cost += enhancement.cost.ap;
            if enhancement.cost.mana > 0 {
                actor.spend_mana(enhancement.cost.mana);
                spent_mana_on_enhancements = true;
            }
            actor.spend_stamina(enhancement.cost.stamina);
        }

        self.perform_spend_ap(actor, ap_cost).await;

        if actor.has_condition(&Condition::SpellFinesse) && spent_mana_on_enhancements {
            self.perform_apply_effect(
                ApplyEffect::GainMana(1),
                actor,
                Condition::SpellFinesse.name(),
            )
            .await;
            actor.lose_condition(Condition::SpellFinesse);
        }
    }

    async fn perform_ability(
        actor: &Rc<Character>,
        ability: &'static Ability,
        enhancements: &[&AbilityEnhancement],
        selected_target: &ActionTarget,
        mode: ActionPerformanceMode<'_>,
    ) -> Vec<AbilityResolvedEvent> {
        /*
        println!(
            "perform_ability {}, real={:?}",
            ability.name,
            matches!(mode, ActionPerformanceMode::Real(..))
        );
         */

        let actor_id = actor.id();

        let real_game: Option<&CoreGame> = mode.real_game();

        let mut ability_resolved_events = vec![];

        let mut cast_n_times = 1;
        for enhancement in enhancements {
            if let Some(e) = enhancement.spell_effect {
                if e.cast_twice {
                    cast_n_times = 2;
                }
            }
        }

        for i in 0..cast_n_times {
            let mut extra_logs = vec![];

            let mut target_outcome = None;
            let mut area_outcome = None;

            match &ability.target {
                AbilityTarget::Character {
                    effect,
                    circle_effect: impact_circle,
                    environment_effect,
                    ..
                } => {
                    let (target_id, movement) = selected_target.unwrap_character();

                    let target = mode.characters().get_rc(*target_id);

                    if let Some(game) = real_game {
                        if let Some(positions) = movement {
                            if let Err(e) = game
                                .perform_movement(
                                    actor.id(),
                                    positions.clone(),
                                    MovementType::AbilityEngage,
                                )
                                .await
                            {
                                dbg!(e);
                            }
                        }

                        assert!(actor.reaches_with_ability(
                            ability,
                            enhancements,
                            TargetPoint::Char(target)
                        ));
                        assert!(!game
                            .pathfind_grid
                            .obstructed_line_of_sight(actor.pos(), target.pos()));
                        actor.set_facing_toward(target.pos());
                        let destination = target.pos();
                        game.ui_handle_event(GameEvent::AbilityWasInitiated {
                            actor: actor_id,
                            ability,
                            destination: Some(destination),
                        })
                        .await;

                        if let Some(env_effect) = environment_effect {
                            game.perform_environment_effect(
                                env_effect.clone(),
                                target.pos(),
                                &mut extra_logs,
                            )
                            .await;
                        }
                    }

                    let mut target_outcome_lines = vec![];
                    let outcome = Self::perform_ability_target_effect(
                        actor,
                        EffectSource::Ability(ability.id),
                        ability.name,
                        ability.roll.as_ref(),
                        enhancements,
                        &effect,
                        target,
                        0,
                        &mut target_outcome_lines,
                        None,
                        mode,
                    )
                    .await;

                    target_outcome = Some(DecoratedTargetOutcome::new(
                        *target_id,
                        target_outcome_lines,
                        outcome,
                    ));

                    if let Some(c) = impact_circle {
                        let area_target_outcomes = Self::perform_ability_area_effect(
                            EffectSource::Ability(ability.id),
                            &format!("{} AoE", ability.name),
                            ability.roll.as_ref(),
                            enhancements,
                            actor,
                            AcquisitionArea::Circle(ConcreteCircle::new(target.pos(), c.radius)),
                            c.area_effect.clone(),
                            &mut extra_logs,
                            mode,
                        )
                        .await;

                        area_outcome = Some(area_target_outcomes);
                    }

                    //dbg!(before.elapsed().unwrap());
                }

                AbilityTarget::Projectile {
                    range,
                    impact_effect,
                    impact_circle,
                } => {
                    let target_line = selected_target.unwrap_target_line();

                    let target_pos = target_line.destination;

                    if let Some(game) = real_game {
                        assert!(actor.reaches_with_ability(
                            ability,
                            enhancements,
                            TargetPoint::Pos(target_pos)
                        ));
                        assert!(
                            !game
                                .pathfind_grid
                                .obstructed_line_of_sight(actor.pos(), target_pos),
                            "{:?} {:?}",
                            actor.pos(),
                            target_pos
                        );

                        actor.set_facing_toward(target_pos);
                        game.ui_handle_event(GameEvent::AbilityWasInitiated {
                            actor: actor_id,
                            ability,
                            destination: Some(target_pos),
                        })
                        .await;
                    }

                    if let Some(target_id) = target_line.obstructing_character {
                        let target = mode.characters().get_rc(target_id);
                        let mut target_outcome_lines = vec![];
                        let outcome = Self::perform_ability_target_effect(
                            actor,
                            EffectSource::Ability(ability.id),
                            ability.name,
                            ability.roll.as_ref(),
                            enhancements,
                            impact_effect,
                            target,
                            0,
                            &mut target_outcome_lines,
                            None,
                            mode,
                        )
                        .await;
                        target_outcome = Some(DecoratedTargetOutcome::new(
                            target_id,
                            target_outcome_lines,
                            outcome,
                        ));
                    }

                    if let Some(c) = impact_circle {
                        let outcomes = Self::perform_ability_area_effect(
                            EffectSource::Ability(ability.id),
                            ability.name,
                            ability.roll.as_ref(),
                            enhancements,
                            actor,
                            AcquisitionArea::Circle(ConcreteCircle::new(target_pos, c.radius)),
                            c.area_effect.clone(),
                            &mut extra_logs,
                            mode,
                        )
                        .await;

                        area_outcome = Some(outcomes);
                    }
                }

                AbilityTarget::Line {
                    range: _,
                    area_effect,
                } => {
                    let tl = selected_target.unwrap_target_line();

                    let target_pos = tl.destination;

                    if let Some(game) = real_game {
                        assert!(actor.reaches_with_ability(
                            ability,
                            enhancements,
                            TargetPoint::Pos(target_pos)
                        ));

                        actor.set_facing_toward(target_pos);
                        game.ui_handle_event(GameEvent::AbilityWasInitiated {
                            actor: actor_id,
                            ability,
                            destination: Some(target_pos),
                        })
                        .await;
                    }

                    let outcomes = Self::perform_ability_area_effect(
                        EffectSource::Ability(ability.id),
                        ability.name,
                        ability.roll.as_ref(),
                        enhancements,
                        actor,
                        AcquisitionArea::TargetLine(tl.clone()),
                        area_effect.clone(),
                        &mut extra_logs,
                        mode,
                    )
                    .await;

                    area_outcome = Some(outcomes);
                }

                AbilityTarget::PositionCircle {
                    range: _,
                    circle_effect,
                } => {
                    let target_pos = selected_target.unwrap_position();

                    if let Some(game) = real_game {
                        assert!(actor.reaches_with_ability(
                            ability,
                            enhancements,
                            TargetPoint::Pos(target_pos)
                        ));
                        assert!(
                            !game
                                .pathfind_grid
                                .obstructed_line_of_sight(actor.pos(), target_pos),
                            "{:?} {:?}",
                            actor.pos(),
                            target_pos
                        );

                        actor.set_facing_toward(target_pos);
                        game.ui_handle_event(GameEvent::AbilityWasInitiated {
                            actor: actor_id,
                            ability,
                            destination: Some(target_pos),
                        })
                        .await;
                    }

                    let outcomes = Self::perform_ability_area_effect(
                        EffectSource::Ability(ability.id),
                        ability.name,
                        ability.roll.as_ref(),
                        enhancements,
                        actor,
                        AcquisitionArea::Circle(ConcreteCircle::new(
                            target_pos,
                            circle_effect.radius,
                        )),
                        circle_effect.area_effect.clone(),
                        &mut extra_logs,
                        mode,
                    )
                    .await;

                    area_outcome = Some(outcomes);
                }

                AbilityTarget::Movement { .. } => {
                    let tl = selected_target.unwrap_target_line();

                    let improved_dash = enhancements.iter().filter_map(|e| e.improved_dash).next();

                    if let Some(game) = real_game {
                        //dbg!(selected_target);

                        let positions = vec![actor.pos(), tl.destination];

                        let mut jump = false;

                        let mut seen_elevation = game.pathfind_grid.elevation(tl.line[0]);
                        for pos in &tl.line {
                            let elevation = game.pathfind_grid.elevation(*pos);
                            let jumping_elevation = elevation != seen_elevation;

                            let occupation = game.pathfind_grid.occupation(pos);
                            let jumping_over_terrain =
                                matches!(occupation, Some(Occupation::Terrain(..)));

                            if jumping_elevation || jumping_over_terrain {
                                // Animate the dash as a jump
                                jump = true;
                                break;
                            }
                            seen_elevation = elevation;
                        }

                        if let Err(e) = game
                            .perform_movement(actor_id, positions, MovementType::Dash { jump })
                            .await
                        {
                            dbg!(e);
                        }
                    }

                    if let Some(dash) = improved_dash {
                        if !dash.apply_on_collision.is_empty() {
                            let acquired_targets = Self::acquire_targets(
                                mode,
                                actor,
                                &AcquisitionArea::TargetLine(tl.clone()),
                                TargetAcquisition::Enemies,
                            );

                            dbg!(&acquired_targets);

                            let outcomes = Self::perform_ability_area_effect(
                                EffectSource::Ability(ability.id),
                                "Dash collision",
                                None,
                                &[],
                                actor,
                                AcquisitionArea::TargetLine(tl.clone()),
                                AreaEffect {
                                    acquisition: TargetAcquisition::Enemies,
                                    target_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                                        defense_type: None,
                                        damage: None,
                                        on_hit: dash.apply_on_collision,
                                    }),
                                    create_surface: None,
                                },
                                &mut extra_logs,
                                mode,
                            )
                            .await;

                            area_outcome = Some(outcomes);
                        }
                    }
                }

                AbilityTarget::None {
                    self_circle,
                    self_effect,
                    environment_effect,
                } => {
                    if let Some(game) = real_game {
                        game.ui_handle_event(GameEvent::AbilityWasInitiated {
                            actor: actor_id,
                            ability,
                            destination: None,
                        })
                        .await;
                    }

                    if let Some(effect) = self_effect {
                        let mut target_outcome_lines = vec![];
                        let outcome = Self::perform_ability_target_effect(
                            actor,
                            EffectSource::Ability(ability.id),
                            ability.name,
                            ability.roll.as_ref(),
                            enhancements,
                            &effect,
                            actor,
                            0,
                            &mut target_outcome_lines,
                            Some(actor.pos()),
                            mode,
                        )
                        .await;
                        target_outcome = Some(DecoratedTargetOutcome::new(
                            actor_id,
                            target_outcome_lines,
                            outcome,
                        ));
                    }

                    if let Some(circle_effect) = self_circle {
                        let outcomes = Self::perform_ability_area_effect(
                            EffectSource::Ability(ability.id),
                            ability.name,
                            ability.roll.as_ref(),
                            enhancements,
                            actor,
                            AcquisitionArea::Circle(ConcreteCircle::new(
                                actor.pos(),
                                circle_effect.radius,
                            )),
                            circle_effect.area_effect.clone(),
                            &mut extra_logs,
                            mode,
                        )
                        .await;
                        area_outcome = Some(outcomes);
                    }

                    if let Some(env_effect) = environment_effect {
                        if let Some(game) = real_game {
                            game.perform_environment_effect(
                                env_effect.clone(),
                                actor.pos(),
                                &mut extra_logs,
                            )
                            .await;
                        }
                    }
                }
            };

            let mut self_applied = vec![];

            if let Some(game) = real_game {
                for enhancement in enhancements {
                    for apply_effect in enhancement.apply_on_self.iter() {
                        let (applied, line) =
                            game.do_apply_effect(*apply_effect, Some(actor), None, actor);

                        if let Some(applied) = applied {
                            //println!("TODO: log applied self effect?");
                            //dbg!(applied, line);
                            self_applied.push(applied);
                        }
                    }
                }
            }

            if i < cast_n_times - 1 {
                extra_logs.push(format!("|{}| cast again!", actor.name_tag()))
            }

            let resolve_event = AbilityResolvedEvent {
                actor: actor_id,
                target_outcome,
                area_outcome,
                self_applied,
                ability,
                extra_logs,
            };

            ability_resolved_events.push(resolve_event.clone());

            // TODO also communicate if the caster healed from hitting the target (e.g. necrotic influence)
            if let Some(game) = real_game {
                game.ui_handle_event(GameEvent::AbilityResolved(resolve_event))
                    .await;

                if matches!(
                    ability.roll,
                    Some(RollInstruction::RollWithAttribute(
                        ActorRollAttribute::Spell
                    ))
                ) {
                    game.perform_character_lose_condition(actor, Condition::ArcaneBlessing, "")
                        .await;
                }
            }
        }

        ability_resolved_events
    }

    async fn perform_environment_effect(
        &self,
        env_effect: EnvironmentEffect,
        position: Position,
        detail_lines: &mut Vec<String>,
    ) {
        match env_effect {
            EnvironmentEffect::ConvertSurface(from, to) => {
                let mut positions = vec![];
                self.pathfind_grid
                    .traverse_surface_cells(position, from, Some(to), |x, y| {
                        positions.push((x, y));
                    });
                if !positions.is_empty() {
                    detail_lines.push(format!("  {} was turned to {}", from.name(), to.name()));
                    self.ui_handle_event(GameEvent::SurfaceWasConverted {
                        positions,
                        from,
                        to,
                    })
                    .await;

                    self.handle_characters_standing_on_surface().await;
                }
            }
            EnvironmentEffect::CreateSurface(new_surface, area) => {
                let radius: f32 = match area {
                    AreaShape::Circle(range) => range,
                    AreaShape::Line => todo!(),
                }
                .into();

                let sq_radius = radius.powf(2.0);
                let r = radius.ceil() as i32;
                let mut positions = vec![];
                for x in position.0 - r..=position.0 + r {
                    for y in position.1 - r..=position.1 + r {
                        if sq_distance_between(position, (x, y)) > sq_radius {
                            continue;
                        }

                        let existing_surface = self.pathfind_grid.surface((x, y));
                        let occupation = self.pathfind_grid.occupation(&(x, y));
                        if existing_surface.is_none()
                            && !matches!(occupation, Some(Occupation::Terrain(..)))
                        {
                            self.pathfind_grid.set_surface(
                                (x, y),
                                Some(new_surface),
                                SurfaceBrushSize::SingleCell,
                            );
                            positions.push((x, y));
                        }
                    }
                }

                detail_lines.push(format!("  Created |<keyword>{}|", new_surface.name()));

                self.ui_handle_event(GameEvent::SurfaceWasCreated {
                    positions,
                    surface: new_surface,
                })
                .await;

                self.handle_characters_standing_on_surface().await;
            }
        }
    }

    async fn handle_characters_standing_on_surface(&self) {
        for char in self.characters.iter() {
            self.handle_character_standing_on_surface(char).await;
        }
    }

    async fn perform_ability_area_effect(
        effect_source: EffectSource,
        label: &str,
        roll_instruction: Option<&RollInstruction>,
        enhancements: &[&AbilityEnhancement],
        caster: &Rc<Character>,
        //area_pos: Position,
        //mut shaped_effect: ShapedEffect,
        mut acquisition_area: AcquisitionArea,
        area_effect: AreaEffect,
        detail_lines: &mut Vec<String>,
        mode: ActionPerformanceMode<'_>,
    ) -> AbilityAreaOutcome {
        let mut concrete_circle = None;

        if let AcquisitionArea::Circle(circle) = &mut acquisition_area {
            circle.radius = Self::modified_radius(circle.radius, enhancements);
            concrete_circle = Some(*circle);
        }

        let effect = &area_effect.target_effect;
        let acquisition = area_effect.acquisition;

        let mut target_outcomes = vec![];

        let targets = Self::acquire_targets(mode, caster, &acquisition_area, acquisition);

        let area_pos = match &acquisition_area {
            AcquisitionArea::TargetLine(tl) => tl.destination,
            AcquisitionArea::Circle(c) => c.center,
        };

        for (i, target_id) in targets.iter().enumerate() {
            let mut target_detail_lines = vec![];
            let target = mode.characters().get_rc(*target_id);
            let outcome = Self::perform_ability_target_effect(
                caster,
                effect_source,
                label,
                roll_instruction,
                enhancements,
                effect,
                target,
                i as u32,
                &mut target_detail_lines,
                Some(area_pos),
                mode,
            )
            .await;
            target_outcomes.push(DecoratedTargetOutcome::new(
                target.id(),
                target_detail_lines,
                outcome,
            ));
        }

        let num_targets_hit = target_outcomes.len() as u32;

        if let Some(game) = mode.real_game() {
            //dbg!(&enhancements);
            for enhancement in enhancements {
                for mut apply_effect in enhancement
                    .apply_on_self_per_area_target_hit
                    .iter()
                    .copied()
                {
                    if num_targets_hit > 0 {
                        apply_effect.multiply(num_targets_hit);

                        let (applied, _line) =
                            game.do_apply_effect(apply_effect, Some(caster), None, caster);

                        let mut applied_effects = vec![];
                        if let Some(applied) = applied {
                            applied_effects.push(applied);
                        }

                        target_outcomes.push(DecoratedTargetOutcome::new(
                            caster.id(),
                            vec!["todo: describe 'apply on self per area target hit'?".to_string()],
                            Box::new(AbilityTargetOutcome::HitTarget(HitTarget {
                                applied_effects,
                                hit_type: HitType::Regular,
                                crit_miss_chance: None,
                            })),
                        ));
                    }
                }

                if let Some(spell_enhancement_effect) = enhancement.spell_effect {
                    if let Some(surface) = spell_enhancement_effect.area_create_surface {
                        game.perform_environment_effect(
                            EnvironmentEffect::CreateSurface(surface, acquisition_area.shape()),
                            area_pos,
                            detail_lines,
                        )
                        .await;
                    }
                }
            }
        }

        if let Some(surface) = area_effect.create_surface {
            if let Some(game) = mode.real_game() {
                game.perform_environment_effect(
                    EnvironmentEffect::CreateSurface(surface, acquisition_area.shape()),
                    area_pos,
                    detail_lines,
                )
                .await;
            }
        }

        AbilityAreaOutcome {
            targets: target_outcomes,
            circle: concrete_circle,
        }
    }

    fn modified_radius(mut radius: Range, enhancements: &[&AbilityEnhancement]) -> Range {
        for enhancement in enhancements {
            if let Some(e) = enhancement.spell_effect {
                if e.increased_radius_tenths > 0 {
                    radius = radius.plus_tenths(e.increased_radius_tenths);
                }
            }
        }
        return radius;
    }

    async fn perform_ability_target_effect(
        caster: &Rc<Character>,
        effect_source: EffectSource,
        label: &str,
        roll_instruction: Option<&RollInstruction>,
        enhancements: &[&AbilityEnhancement],
        target_effect: &AbilityTargetEffect,
        target: &Rc<Character>,
        num_prior_targets: u32,
        detail_lines: &mut Vec<String>,
        area_center: Option<Position>,
        mode: ActionPerformanceMode<'_>,
    ) -> Box<AbilityTargetOutcome> {
        let outcome = match target_effect {
            AbilityTargetEffect::Spell(spell_target_effect) => {
                let hit_target = Self::perform_spell_target_effect(
                    caster,
                    effect_source,
                    label,
                    roll_instruction,
                    enhancements,
                    spell_target_effect,
                    target,
                    detail_lines,
                    area_center,
                    mode,
                )
                .await;
                AbilityTargetOutcome::HitTarget(hit_target)
            }
            AbilityTargetEffect::PerformAttack(ability_attack_effect) => {
                let attack_enhancements: Vec<NamedAttackEffect> = enhancements
                    .iter()
                    .filter_map(|e| e.named_attack_effect())
                    .collect();

                let advantage = roll_instruction
                    .unwrap()
                    .unwrap_roll_during_attack_advantage();
                //caster.set_facing_toward(target.pos());

                let prepared_roll = roll_for_attack(
                    caster,
                    target,
                    &attack_enhancements,
                    advantage,
                    &SimulationInput {
                        predetermined_roll: mode.simulated_d20_and_damage_factor(),
                        pathfind_grid: mode.pathfind_grid(),
                    },
                );

                // Ability attack
                let mut attacked = Self::perform_attack(
                    caster,
                    HandType::MainHand,
                    &attack_enhancements,
                    target,
                    num_prior_targets,
                    None,
                    &prepared_roll,
                    mode,
                    Some(ability_attack_effect),
                )
                .await;

                detail_lines.extend(attacked.detail_lines.drain(..));

                AbilityTargetOutcome::AttackedEnemy(attacked)
            }
        };

        Box::new(outcome)
    }

    async fn perform_spell_target_effect(
        caster: &Rc<Character>,
        effect_source: EffectSource,
        label: &str,
        roll_instruction: Option<&RollInstruction>,
        enhancements: &[&AbilityEnhancement],
        spell_target_effect: &SpellTargetEffect,
        target: &Rc<Character>,
        detail_lines: &mut Vec<String>,
        area_center: Option<Position>,
        mode: ActionPerformanceMode<'_>,
    ) -> HitTarget {
        let real_game = mode.real_game();

        let mut roll_result = None;
        let mut crit_miss_chance = None;
        let hit_type;

        match spell_target_effect.defense_type {
            Some(defense_type) => {
                let roll_instruction = roll_instruction.expect("defense requires roll");
                let actor_attribute = match roll_instruction {
                    RollInstruction::RollWithAttribute(actor_roll_attribute) => {
                        *actor_roll_attribute
                    }
                    RollInstruction::RollDuringAttack { .. } => panic!("Should roll during attack"),
                };
                let calc = calculate_action(
                    caster,
                    target,
                    actor_attribute,
                    Some(defense_type),
                    enhancements,
                    &[],
                    None,
                    None,
                    mode.pathfind_grid(),
                );
                let (calculation_line, diff) = calc.flat_amount();
                detail_lines.push(calculation_line);
                let (adv_reasons, adv) = calc.advantage();
                let result = mode
                    .simulated_d20_and_damage_factor()
                    .unwrap_or(RollResult::new(
                        roll_d20_with_advantage(adv),
                        rand::rng().random(),
                    ));

                roll_result = Some(result);

                let crit_miss = calculate_crit_miss_chance(&calc, Some(detail_lines));
                crit_miss_chance = Some(crit_miss);

                if real_game.is_some() {
                    if !adv_reasons.is_empty() {
                        detail_lines.push(roll_description(adv, &adv_reasons));
                    }
                    detail_lines.push(format!("Rolled: |<value>{}|", result.d20));
                }

                hit_type = if mode.force_regular_hit() {
                    HitType::Regular
                } else {
                    crit_miss.resolve_hit_type(result.d20, detail_lines)
                };
            }
            None => {
                hit_type = HitType::Regular;
            }
        };

        let mut applied_effects = vec![];

        if let Some(ability_damage) = spell_target_effect.damage {
            let mut dmg_calculation;
            let is_damage_affected_by_roll;
            let mut dmg_str = "  Damage: ".to_string();

            let overall_dmg_type;

            let miss;

            match ability_damage {
                AbilityDamage::Fixed(n, dmg_type) => {
                    dmg_calculation = n as i32;
                    is_damage_affected_by_roll = false;
                    dmg_str.push_str(&format!("{} |<faded>({})|", dmg_calculation, label));
                    overall_dmg_type = dmg_type;
                }
                AbilityDamage::Dynamic(dmg, dmg_type) => {
                    let (dmg, s) = roll_damage_amount(dmg, roll_result.unwrap().damage_factor);
                    dmg_calculation = dmg as i32;
                    is_damage_affected_by_roll = true;
                    dmg_str.push_str(&format!("{} |<faded>({})|", s, label));
                    overall_dmg_type = dmg_type;
                }
            };

            let with_attack_roll = matches!(
                roll_instruction,
                Some(RollInstruction::RollWithAttribute(
                    ActorRollAttribute::Attack
                ))
            );

            let damage_source = effect_source.dmg_source(hit_type, with_attack_roll);

            if is_damage_affected_by_roll && hit_type == HitType::Miss {
                miss = true;
            } else {
                miss = false;
                for enhancement in enhancements {
                    let e = enhancement.spell_effect.unwrap();
                    let bonus_dmg = if area_center.is_some() {
                        e.bonus_area_damage
                    } else {
                        e.bonus_target_damage
                    };
                    if bonus_dmg > 0 {
                        dmg_str
                            .push_str(&format!(" +{} |<faded>({})|", bonus_dmg, enhancement.name));
                        dmg_calculation += bonus_dmg as i32;
                    }
                }

                let hit_type = if is_damage_affected_by_roll {
                    Some(hit_type)
                } else {
                    None
                };

                let dmg_calc = DamageCalculator {
                    giver: Some(caster),
                    receiver: target,
                    damage_source,
                    hit_type,
                    damage_type: overall_dmg_type,
                    extra_damage_prevention: None,
                    dmg_str: Some(&mut dmg_str),
                    dmg_calculation,
                };
                dmg_calculation = dmg_calc.run(real_game) as i32;
            }

            if miss {
                if spell_target_effect.defense_type == Some(DefenseType::Evasion) {
                    applied_effects.push(AppliedEffect::Dodged);
                } else {
                    applied_effects.push(AppliedEffect::Resisted { knockback: false });
                }
            } else {
                let damage = dmg_calculation.max(0) as u32;

                let mut health_lost = damage; // Assume full damage, if not real game
                if let Some(game) = real_game {
                    health_lost = game.character_lose_health(target, damage, overall_dmg_type);
                    dmg_str.push_str(&format!(" = |<value>{damage}|"));
                    detail_lines.push(dmg_str);
                }

                applied_effects.push(AppliedEffect::LostHealth {
                    damage,
                    actual_lost: health_lost,
                    source: damage_source,
                    damage_type: overall_dmg_type,
                });
            }
        }

        for effect in spell_target_effect.on_hit.iter().copied() {
            match mode {
                ActionPerformanceMode::Real(core_game) => {
                    let log_line = core_game.do_apply_effect_according_to_hit_type_and_target(
                        hit_type,
                        effect,
                        Some(caster),
                        area_center,
                        target,
                        &mut applied_effects,
                        false,
                    );
                    if !log_line.is_empty() {
                        detail_lines.push(log_line);
                    }
                }
                ActionPerformanceMode::SimulatedRoll { simulated_roll, .. } => applied_effects
                    .push(AppliedEffect::predict(effect, simulated_roll.damage_factor)),
            }
        }

        for enhancement in enhancements {
            //dbg!(enhancement);
            let e = enhancement.spell_effect.unwrap();
            let effects = if area_center.is_some() {
                e.area_on_hit
            } else {
                e.target_on_hit
            };
            dbg!(effects);
            for effect in effects.iter().copied() {
                //dbg!(&effect);
                match mode {
                    ActionPerformanceMode::Real(core_game) => {
                        let log_line: String = core_game
                            .do_apply_effect_according_to_hit_type_and_target(
                                hit_type,
                                effect,
                                Some(caster),
                                area_center,
                                target,
                                &mut applied_effects,
                                true,
                            );
                        detail_lines.push(log_line);
                    }
                    ActionPerformanceMode::SimulatedRoll { simulated_roll, .. } => {
                        applied_effects
                            .push(AppliedEffect::predict(effect, simulated_roll.damage_factor));
                    }
                }
            }
        }

        if let Some(game) = real_game {
            if matches!(
                roll_instruction,
                Some(RollInstruction::RollWithAttribute(
                    ActorRollAttribute::Attack
                ))
            ) {
                if caster.has_equipped_melee_weapon()
                    && are_entities_within_melee(caster.pos(), target.pos())
                {
                    game.update_engagement(caster, target);
                }
            }
        }

        HitTarget {
            hit_type,
            applied_effects,
            crit_miss_chance,
        }
    }

    fn acquire_targets(
        mode: ActionPerformanceMode<'_>,
        actor: &Character,
        area: &AcquisitionArea,
        acquisition: TargetAcquisition,
    ) -> Vec<CharacterId> {
        let grid = mode.pathfind_grid();
        let characters = mode.characters();
        let mut targets = vec![];
        match area {
            AcquisitionArea::Circle(circle) => {
                // Important that we filter out dead characters. We may be borrowing a character list from the UI
                // and it keeps around dead characters, for UI purposes.
                for other_char in characters.iter_alive() {
                    if is_valid_area_target(actor, other_char, acquisition)
                        && target_char_within_range_squared(
                            (f32::from(circle.radius)).powf(2.0),
                            circle.center,
                            other_char.pos(),
                        )
                    {
                        targets.push(other_char.id());
                    }
                }
            }
            AcquisitionArea::TargetLine(tl) => {
                // Order the targets from closest to actor to furthest away
                for (x, y) in tl.line.iter().copied() {
                    if let Some(Occupation::Character(ch_id)) = grid.occupation(&(x, y)) {
                        let other_char = characters.get(ch_id);
                        //dbg!(&other_char.name, (x, y));
                        if targets.last() != Some(&ch_id)
                            && is_valid_area_target(actor, other_char, acquisition)
                            && ch_id != actor.id()
                        {
                            targets.push(ch_id);
                        }
                    }
                }
            }
        }
        targets
    }

    fn update_engagement(&self, actor: &Rc<Character>, target: &Rc<Character>) {
        if let Some(previously_engaged) = actor.engagement_target.take() {
            self.characters
                .get(previously_engaged)
                .set_not_engaged_by(actor.id());
        }
        target.set_engaged_by(Rc::clone(actor));
        actor.engagement_target.set(Some(target.id()));
        actor.set_facing_toward(target.pos());

        // Counter engagement happens automatically if the target was "idle"
        println!("--------------");
        dbg!(target.engagement_target.get());
        if target.engagement_target.get().is_none() {
            target.engagement_target.set(Some(actor.id()));
            target.set_facing_toward(actor.pos());
            actor.set_engaged_by(Rc::clone(target));
        }
        dbg!(target.engagement_target.get());
        println!("--------------");
    }

    async fn perform_enemy_treasure_on_hit(&self, enemy: &Character) {
        if enemy.has_condition(&Condition::Treasure) {
            if let Some(ch) = self.player_characters().next() {
                let amount = if enemy.is_dead() {
                    enemy.get_condition_stacks(Condition::Treasure)
                } else {
                    1
                };

                ch.kind.unwrap_party().gain_money(amount);
                self.ui_handle_event(GameEvent::PlayerGainedMoney {
                    amount,
                    source: "Treasure",
                })
                .await;
                enemy
                    .conditions
                    .borrow_mut()
                    .lose_stacks(&Condition::Treasure, amount);
            }
        }
    }

    fn character_lose_health(
        &self,
        character: &Character,
        amount: u32,
        damage_type: DamageType,
    ) -> u32 {
        let amount_lost = character.health.lose(amount);
        character.on_health_changed();
        character
            .recently_received_damage_types
            .borrow_mut()
            .insert(damage_type);
        amount_lost
    }

    fn character_gain_health(&self, character: &Character, amount: u32) -> u32 {
        let amount_gained = character.health.gain(amount);
        character.on_health_changed();
        amount_gained
    }

    async fn log(&self, line: impl Into<String>) {
        self.ui_handle_event(GameEvent::LogLine(line.into())).await;
    }

    async fn perform_attack(
        attacker: &Rc<Character>,
        hand_type: HandType,
        enhancements: &[NamedAttackEffect<'_>],
        defender: &Rc<Character>,
        attack_index: u32,
        maybe_reaction: Option<(CharacterId, OnAttackedReaction)>,
        prepared_roll: &PreparedAttackRoll,
        mode: ActionPerformanceMode<'_>,
        ability_attack_effect: Option<&AbilityAttackEffect>,
    ) -> AttackedEvent {
        let game = mode.real_game();

        // TODO instead of needing to keep track of only writing details when real game, this could be a field in
        // ActionPerformanceMode instead
        let mut detail_lines = vec![];

        let (roll_advantage_reasons, advantage) = prepared_roll.calc.advantage();

        let (flat_amount_explanation, _flat_amount) = prepared_roll.calc.flat_amount();

        let roll = mode
            .simulated_d20_and_damage_factor()
            .unwrap_or(prepared_roll.result);

        let mut armor_value = defender.protection_from_armor();
        let mut damage_prevention = None;

        let mut reaction_thorns = None;

        if let Some((reactor, reaction)) = maybe_reaction {
            if let Some(game) = game {
                let reactor = game.characters.get(reactor);
                detail_lines.push(format!(
                    "|<reaction>| |{}| reacted with {}",
                    reactor.name_tag(),
                    reaction.name
                ));
            }

            let bonus_armor = reaction.effect.bonus_armor;
            if bonus_armor > 0 {
                if game.is_some() {
                    detail_lines.push(format!(
                        "  |<shield>| Armor: {} +{} |<faded>({})| = {}",
                        armor_value,
                        bonus_armor,
                        reaction.name,
                        armor_value + bonus_armor
                    ));
                }
                armor_value += bonus_armor;
            }

            if reaction.effect.damage_prevention > 0 {
                damage_prevention = Some((reaction.name, reaction.effect.damage_prevention));
            }

            if reaction.effect.thorns > 0 {
                reaction_thorns = Some((reaction.name, reaction.effect.thorns));
            }
        }

        let attacker_weapon = attacker.weapon(hand_type).unwrap();

        if game.is_some() {
            detail_lines.push(flat_amount_explanation);
        }

        let crit_miss_chance =
            calculate_crit_miss_chance(&prepared_roll.calc, Some(&mut detail_lines));

        if let Some(_game) = game {
            if !roll_advantage_reasons.is_empty() {
                detail_lines.push(roll_description(advantage, &roll_advantage_reasons));
            }

            detail_lines.push(format!("Rolled: |<value>{}|", roll.d20));
        }

        let mut armor_penetrators = vec![];

        let mut used_arrow = None;

        for e in enhancements {
            let penetration = e.effect.armor_penetration;
            if penetration > 0 {
                armor_penetrators.push((penetration, e.name));
            }
            if e.effect.consume_equipped_arrow {
                assert!(used_arrow.is_none());
                assert!(!attacker_weapon.is_melee());
                let stack = attacker.arrows.get().unwrap();
                used_arrow = Some(stack.arrow);
                if game.is_some() {
                    attacker.spend_one_arrow();
                }
            }
        }

        if let Some(arrow) = used_arrow {
            let penetration = arrow.bonus_penetration;
            if penetration > 0 {
                armor_penetrators.push((penetration, arrow.name));
            }
        }

        let mut armor_str = armor_value.to_string();
        for (penetration, label) in &armor_penetrators {
            armor_value = armor_value.saturating_sub(*penetration);
            armor_str.push_str(&format!(" -{} |<faded>({})|", penetration, label));
        }

        let weapon = attacker.weapon(hand_type).unwrap();

        let mut outcome = {
            let mut dmg_weapon_override = None;
            let mut dmg_str = "  |<sword>| Damage: ".to_string();
            let mut dmg_calculation: i32;

            if let Some(e) = ability_attack_effect {
                dmg_weapon_override = e.override_weapon_damage;
            }

            if let Some(dmg) = dmg_weapon_override {
                dmg_calculation = dmg as i32;
                dmg_str.push_str(&dmg.to_string());
            } else {
                let (dmg, s) = roll_damage_amount(weapon.damage, roll.damage_factor);
                dmg_calculation = dmg as i32;
                dmg_str.push_str(&s);
                //dmg_str.push_str(&format!("{} |<faded>({})|", dmg_calculation, weapon.name));
            }

            if let Some(e) = ability_attack_effect {
                let dmg_delta = e.damage_delta;
                if dmg_delta != 0 {
                    // TODO use the ability's name instead of just "ability"
                    dmg_str.push_str(&format!(" {} |<faded>(ability)|", plus_minus(dmg_delta)));
                    dmg_calculation += dmg_delta as i32;
                }

                let penalty = e.damage_penalty_per_consecutive_target * attack_index;
                if penalty > 0 {
                    dmg_str.push_str(&format!(" -{} |<faded>(ability)|", penalty));
                    dmg_calculation -= penalty as i32;
                }
            }

            for e in enhancements {
                let bonus_dmg = e.effect.bonus_damage;
                if bonus_dmg > 0 {
                    dmg_str.push_str(&format!(" +{} |<faded>({})|", bonus_dmg, e.name));
                    dmg_calculation += bonus_dmg as i32;
                }
                if let Some((condition, amount)) = e.effect.bonus_damage_per_self_condition {
                    let bonus_dmg = attacker.get_condition_stacks(condition) * amount;
                    dmg_str.push_str(&format!(" +{} |<faded>({})|", bonus_dmg, condition.name()));
                    dmg_calculation += bonus_dmg as i32;

                    if game.is_some() {
                        attacker.lose_condition(condition);
                    }
                }
            }

            if attacker.has_passive(PassiveSkill::Honorless) {
                let bonus_dmg = 1;
                let flanking = is_target_flanked(attacker.pos(), defender);
                if flanking {
                    dmg_str.push_str(&format!(" +{} |<faded>(Honorless)|", bonus_dmg));
                    dmg_calculation += bonus_dmg;
                }
            }

            let dmg_bonuses = attacker.attack_dmg_bonuses();
            for (condition, bonus) in dmg_bonuses {
                dmg_str.push_str(&format!(" +{} (|<condition>{:?}|)", bonus, condition));
                dmg_calculation += bonus as i32;
            }

            let hit_type = if mode.force_regular_hit() {
                HitType::Regular
            } else {
                crit_miss_chance.resolve_hit_type(roll.d20, &mut detail_lines)
            };

            if matches!(hit_type, HitType::Critical)
                && attacker.has_passive(PassiveSkill::WeaponProficiency)
            {
                armor_penetrators.push((2, PassiveSkill::WeaponProficiency.name()));
            }

            if armor_value > 0 {
                dmg_str.push_str(&format!(" -{armor_value} |<faded>(|<shield>|<faded>)|"));
                dmg_calculation -= armor_value as i32;
            }

            if hit_type == HitType::Miss {
                AttackOutcome {
                    damage: 0,
                    actual_health_lost: 0,
                    hit_type,
                    applied_to_target: vec![AppliedEffect::Dodged],
                    applied_to_self: vec![],
                    visual_effect: None,
                }
            } else {
                let dmg_source = DamageSource::Attack {
                    attack_type: weapon.weapon_type(),
                    hit_type,
                    attacker_pos: attacker.pos(),
                };

                let dmg_calc = DamageCalculator {
                    giver: Some(attacker),
                    receiver: defender,
                    damage_source: dmg_source,
                    hit_type: Some(hit_type),
                    damage_type: DamageType::Regular,
                    extra_damage_prevention: damage_prevention,
                    dmg_str: Some(&mut dmg_str),
                    dmg_calculation,
                };
                let damage = dmg_calc.run(game).max(0) as u32;

                let mut actual_health_lost = 0;

                let mut applied_to_target: Vec<AppliedEffect> = vec![];
                let mut applied_to_self = vec![];
                let mut visual_effect = None;

                if let Some(game) = game {
                    if !armor_penetrators.is_empty() {
                        detail_lines.push(format!(
                            "  |<shield>| Armor: {} = |<value>{}|",
                            armor_str, armor_value
                        ));
                    }

                    dmg_str.push_str(&format!(" = |<value>{damage}|"));
                    detail_lines.push(dmg_str);

                    actual_health_lost =
                        game.character_lose_health(defender, damage, DamageType::Regular);

                    applied_to_target.push(AppliedEffect::LostHealth {
                        damage,
                        actual_lost: actual_health_lost,
                        source: dmg_source,
                        damage_type: DamageType::Regular,
                    });

                    if actual_health_lost > 0 {
                        if defender.has_condition(&Condition::StanceFury) {
                            game.on_fury_stance_lost_health_to_attack(
                                defender,
                                &mut detail_lines,
                                &mut applied_to_target,
                            )
                            .await;
                        }
                    }

                    if weapon.is_melee() {
                        let thorns_dmg_type = DamageType::Regular;
                        let thorns = defender.thorns();
                        if thorns > 0 {
                            let thorns_dmg = DamageCalculator::thorns(attacker, defender, thorns)
                                .run(Some(game));
                            // TODO: How is this shown to player?
                            let lost =
                                game.character_lose_health(attacker, thorns_dmg, thorns_dmg_type);
                            if lost > 0 {
                                detail_lines.push(format!(
                                    "|{}| lost {} health |<faded>(thorns)|",
                                    attacker.name_tag(),
                                    lost
                                ));

                                applied_to_self.push(AppliedEffect::LostHealth {
                                    damage: thorns,
                                    actual_lost: lost,
                                    source: DamageSource::Thorns,
                                    damage_type: thorns_dmg_type,
                                });
                            }
                        }
                        if let Some((reaction_name, thorns)) = reaction_thorns {
                            let thorns_dmg = DamageCalculator::thorns(attacker, defender, thorns)
                                .run(Some(game));
                            let lost =
                                game.character_lose_health(attacker, thorns_dmg, thorns_dmg_type);
                            if lost > 0 {
                                detail_lines.push(format!(
                                    "|{}| lost {} health |<faded>({})|",
                                    attacker.name_tag(),
                                    lost,
                                    reaction_name
                                ));

                                applied_to_self.push(AppliedEffect::LostHealth {
                                    damage: thorns_dmg,
                                    actual_lost: lost,
                                    source: DamageSource::Thorns,
                                    damage_type: thorns_dmg_type,
                                });
                            }
                        }
                    }

                    if defender.is_dead() {
                        // On-kill effects (gfx/sounds) are delayed until after the death animation
                        collect_attack_on_kill_effects(
                            enhancements,
                            ability_attack_effect,
                            weapon,
                            attacker,
                        );
                    }

                    if let Some(effect) = ability_attack_effect.and_then(|e| e.on_hit) {
                        let (applied, log_line) =
                            game.do_apply_effect(effect, Some(attacker), None, defender);
                        detail_lines.push(log_line);
                    }

                    if damage > 0 {
                        if let Some(effect) = weapon.on_damage {
                            match effect {
                                AttackHitEffect::ApplyTarget(effect) => {
                                    let (applied, log_line) = game.do_apply_effect(
                                        effect,
                                        Some(attacker),
                                        None,
                                        defender,
                                    );
                                    if let Some(applied) = applied {
                                        applied_to_target.push(applied);
                                    }
                                    detail_lines
                                        .push(format!("{} |<faded>({})|", log_line, weapon.name))
                                }
                                AttackHitEffect::ApplySelf(effect) => {
                                    let (applied, log_line) = game.do_apply_effect(
                                        effect,
                                        Some(attacker),
                                        None,
                                        attacker,
                                    );
                                    if let Some(applied) = applied {
                                        applied_to_self.push(applied);
                                    }
                                    detail_lines
                                        .push(format!("{} |<faded>({})|", log_line, weapon.name))
                                }
                            }
                        }

                        for e in enhancements {
                            if let Some(effect) = e.effect.on_damage_effect {
                                match effect {
                                    AttackEnhancementOnHitEffect::RegainActionPoint => {
                                        attacker.action_points.gain(1);
                                        detail_lines.push(format!(
                                            "|{}| regained 1 AP |<faded>({})|",
                                            attacker.name_tag(),
                                            e.name
                                        ));
                                    }
                                    AttackEnhancementOnHitEffect::SpellTarget(
                                        spell_target_effect,
                                    ) => {
                                        detail_lines.push("".to_string());
                                        detail_lines.push(format!("|<keyword>{}:|", e.name));
                                        let hit_target = Self::perform_spell_target_effect(
                                            attacker,
                                            EffectSource::Unknown,
                                            "todo",
                                            Some(&RollInstruction::attack_ability()),
                                            &[],
                                            &spell_target_effect,
                                            defender,
                                            &mut detail_lines,
                                            None,
                                            ActionPerformanceMode::Real(game),
                                        )
                                        .await;
                                        for applied in hit_target.applied_effects {
                                            applied_to_target.push(applied);
                                        }
                                    }
                                };
                            }

                            if let Some((x, condition)) = e.effect.inflict_x_condition_per_damage {
                                //*condition.stacks().unwrap() = damage;
                                let stacks = (damage * x.num) / x.den;
                                let line = game
                                    .apply_condition_on_character(
                                        ApplyCondition::stacks(condition, stacks),
                                        defender,
                                    )
                                    .map_or_else(std::convert::identity, std::convert::identity);
                                detail_lines.push(format!("{} |<faded>({})|", line, e.name))
                            }

                            if let Some(effect_id) = e.effect.visual_effect {
                                visual_effect = Some(effect_id);
                            }
                        }

                        if let Some(arrow) = used_arrow.as_ref() {
                            if let Some(apply_effect) = arrow.on_damage_apply {
                                let (applied, log_line) = game.do_apply_effect(
                                    apply_effect,
                                    Some(attacker),
                                    None,
                                    defender,
                                );
                                detail_lines
                                    .push(format!("{} |<faded>({})|", log_line, arrow.name));
                                if let Some(applied) = applied {
                                    applied_to_target.push(applied);
                                }
                            }
                        }

                        attacker.for_equip_effects(|name, equip| {
                            if let Some(apply_effect) = equip.on_attack_damage_apply_self {
                                let (applied, log_line) =
                                    game.do_apply_effect(apply_effect, None, None, attacker);
                                detail_lines.push(format!("{} |<faded>({})|", log_line, name));
                                if let Some(applied) = applied {
                                    applied_to_self.push(applied);
                                }
                            }
                            if let Some(apply_effect) = equip.on_attack_damage_apply {
                                let (applied, log_line) = game.do_apply_effect(
                                    apply_effect,
                                    Some(attacker),
                                    None,
                                    defender,
                                );
                                detail_lines.push(format!("{} |<faded>({})|", log_line, name));
                                if let Some(applied) = applied {
                                    applied_to_target.push(applied);
                                }
                            }
                        });
                    }

                    if attacker.lose_condition(Condition::EmpoweredAttack) {
                        detail_lines.push(format!(
                            "|{}| lost {}",
                            attacker.name_tag(),
                            Condition::EmpoweredAttack.name_with_icon()
                        ));
                    }
                }

                AttackOutcome {
                    damage,
                    actual_health_lost,
                    hit_type,
                    applied_to_target,
                    applied_to_self,
                    visual_effect,
                }
            }
        };

        let mut circle_outcome = None;
        if let Some(game) = game {
            if defender.lose_condition(Condition::Distracted) {
                detail_lines.push(format!("|{}| lost Distracted", defender.name_tag()));
            }

            for e in enhancements {
                if let Some(effect) = e.effect.on_target {
                    let (_applied, log_line) =
                        game.do_apply_effect(effect, Some(attacker), None, defender);
                    detail_lines.push(format!("{} ({})", log_line, e.name));
                }
            }

            if weapon.is_melee() {
                game.update_engagement(attacker, defender);
            }
        }

        let mut extra_sound = None;

        if let Some(arrow) = used_arrow.as_ref() {
            if let Some(circle_effect) = &arrow.circle_effect {
                // Need box pin to avoid
                // error[E0733]: recursion in an async fn requires boxing
                let area_target_outcomes = Box::pin(Self::perform_ability_area_effect(
                    EffectSource::Arrow,
                    arrow.name,
                    Some(&&RollInstruction::RollWithAttribute(
                        ActorRollAttribute::Attack,
                    )),
                    &[],
                    attacker,
                    AcquisitionArea::Circle(ConcreteCircle::new(
                        defender.pos(),
                        circle_effect.radius,
                    )),
                    circle_effect.area_effect.clone(),
                    &mut detail_lines,
                    mode,
                ))
                .await;

                let radius = area_target_outcomes.circle.unwrap().radius;
                circle_outcome = Some((arrow.name, radius, area_target_outcomes.targets));
            }
            extra_sound = arrow.resolve_sound;
            if let Some(flipbook_id) = arrow.resolve_animation {
                if let Some(existing) = outcome.visual_effect {
                    println!(
                        "WARN: Arrow overrides attack's visual effect: {:?}",
                        existing
                    );
                }
                outcome.visual_effect = Some(flipbook_id);
            }
        }

        for (condition_source, circle_effect) in attacker.attack_circle_effects_from_conditions() {
            //dbg!(&condition, &circle_effect);
            // Need box pin to avoid
            // error[E0733]: recursion in an async fn requires boxing
            let area_target_outcomes = Box::pin(Self::perform_ability_area_effect(
                EffectSource::Unknown,
                condition_source.name(),
                Some(&&RollInstruction::RollWithAttribute(
                    ActorRollAttribute::Attack,
                )),
                &[],
                attacker,
                AcquisitionArea::Circle(ConcreteCircle::new(defender.pos(), circle_effect.radius)),
                circle_effect.area_effect,
                &mut detail_lines,
                mode,
            ))
            .await;

            let radius = area_target_outcomes.circle.unwrap().radius;
            circle_outcome = Some((
                condition_source.name(),
                radius,
                area_target_outcomes.targets,
            ));

            if game.is_some() {
                attacker.lose_condition(condition_source);
            }
        }

        AttackedEvent {
            attacker: attacker.id(),
            target: defender.id(),
            outcome,
            detail_lines,
            circle_outcome,
            effective_armor_value: armor_value,
            crit_miss_chance,
            extra_sound,
        }
    }

    async fn on_fury_stance_lost_health_to_attack(
        &self,
        defender: &Character,
        detail_lines: &mut Vec<String>,
        applied_effects: &mut Vec<AppliedEffect>,
    ) {
        let gained = defender.stamina.gain(1);
        detail_lines.push(format!(
            "|{}| gained |<value>{}| |<stamina>| stamina |<faded>({})|",
            defender.name_tag(),
            gained,
            Condition::StanceFury.name()
        ));
        applied_effects.push(AppliedEffect::GainedStamina(gained));

        let (applied, line) = self.do_apply_effect(
            ApplyEffect::Condition(ApplyCondition {
                condition: Condition::EmpoweredAttack,
                stacks: Some(1),
                duration_rounds: Some(1),
            }),
            Some(defender),
            None,
            defender,
        );
        detail_lines.push(line);
        if let Some(applied) = applied {
            applied_effects.push(applied);
        }
    }

    async fn perform_on_hit_reaction(&mut self, reactor_id: CharacterId, reaction: OnHitReaction) {
        let reactor = self.characters.get(reactor_id);
        self.perform_spend_ap(reactor, reaction.cost.ap).await;
        reactor.spend_stamina(reaction.cost.stamina);
        let reactor_name_tag = reactor.name_tag();

        match reaction.effect {
            OnHitReactionEffect::Rage => {
                let raging = Condition::Raging;

                let apply_condition = ApplyCondition::of(raging);

                self.ui_handle_event(GameEvent::CharacterReactedToHit {
                    main_line: format!("{} reacted with Rage", reactor_name_tag),
                    detail_lines: vec![],
                    reactor: reactor_id,
                })
                .await;

                let reactor = self.characters.get(reactor_id);
                self.perform_character_receive_condition(reactor, apply_condition, "Reaction")
                    .await;
            }
            OnHitReactionEffect::ShieldBash => {
                let mut lines = vec![];

                let attacker = self.characters.get(self.active_character_id);
                let reactor = self.characters.get(reactor_id);
                let toughness = attacker.toughness() as i32;
                let roll = roll_d20_with_advantage(0) as i32;
                let attack_mod = reactor.attack_modifier(HandType::MainHand);
                let res = roll + attack_mod;
                lines.push(format!(
                    "Rolled: {} (+{} atk mod) = {}, vs toughness={}",
                    roll, attack_mod, res, toughness,
                ));
                if res >= toughness {
                    let degree_of_success = ((res - toughness) / 5) as u32;
                    let (label, bonus) = match degree_of_success {
                        0 => ("Hit".to_string(), 0),
                        1 => ("Critical hit".to_string(), 1),
                        n => (format!("Critical hit ({n})"), n),
                    };

                    let duration = 1 + bonus;
                    lines.push(label);

                    let apply_condition = ApplyCondition::rounds(Condition::Dazed, duration);

                    self.perform_character_receive_condition(
                        attacker,
                        apply_condition,
                        "Shield bash",
                    )
                    .await;
                } else {
                    self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
                        character: attacker.id(),
                        applied_effect: AppliedEffect::Dodged,
                        source: "Shield bash".into(),
                    })
                    .await;
                };

                self.ui_handle_event(GameEvent::CharacterReactedToHit {
                    main_line: format!("{} reacted with Shield bash", reactor_name_tag),
                    detail_lines: lines,
                    reactor: reactor_id,
                })
                .await;
            }
        }
    }

    async fn perform_losing_health(
        &self,
        character: &Character,
        amount: u32,
        source: DamageSource,
        damage_type: DamageType,
    ) {
        self.perform_apply_effect(
            ApplyEffect::LoseHealth(amount, source, damage_type),
            character,
            source.name(),
        )
        .await;
    }

    async fn perform_start_of_turn_character(&self, character: &Character) {
        //println!("START OF TURN: {}", character.name);

        character.abilities_on_cooldown.borrow_mut().clear();

        let surface = self.pathfind_grid.surface(character.pos());
        if let Some(surface) = surface {
            self.on_enter_or_start_turn_in_surface(character, surface)
                .await;
        }
        let mut apply_to_self = vec![];
        character.for_equip_effects(|name, equip| {
            //dbg!(equip.start_of_turn_apply_self);
            if let Some(apply_effect) = equip.start_of_turn_apply_self {
                apply_to_self.push((name, apply_effect));
            }
            if let Some((circumstance, apply_effect)) = equip.start_of_turn_maybe_apply_self {
                match circumstance {
                    Circumstance::AdjacentToMultipleEnemies => {
                        if self.calculate_num_adjacent_enemies(character) >= 2 {
                            apply_to_self.push((name, apply_effect));
                        }
                    }
                }
            }
        });

        for cond in character.conditions.borrow().map.keys() {
            if let Some(other_cond) = cond.grants_other_condition_at_start_of_turn() {
                apply_to_self.push((cond.name(), apply_condition(other_cond)));
            }
        }

        // Block is gained at end of turn and lost at start of turn
        character.lose_condition(Condition::OneFreeBlock);

        for (name, apply_effect) in apply_to_self {
            self.perform_apply_effect(apply_effect, character, name)
                .await;
        }
    }

    async fn perform_end_of_turn_active_character(&self) {
        let character = self.active_character();
        character.has_taken_a_turn_this_round.set(true);
        let name_tag = character.name_tag();
        let conditions = &character.conditions;

        if conditions.borrow().has(&Condition::Poisoned) {
            let amount = (character.health.current() as f32 / 10.0).ceil() as u32;
            self.perform_losing_health(
                character,
                amount,
                DamageSource::Condition(Condition::Poisoned),
                DamageType::Regular,
            )
            .await;
        }

        let bleed_stacks = conditions.borrow().get_stacks(&Condition::Bleeding);
        if bleed_stacks > 0 {
            self.perform_losing_health(
                character,
                bleed_stacks,
                DamageSource::Condition(Condition::Bleeding),
                DamageType::Regular,
            )
            .await;
            let decay = (bleed_stacks as f32 / 2.0).ceil() as u32;
            if conditions
                .borrow_mut()
                .lose_stacks(&Condition::Bleeding, decay)
            {
                self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
                    character: character.id(),
                    applied_effect: AppliedEffect::LostCondition {
                        condition: Condition::Bleeding,
                    },
                    source: "".into(),
                })
                .await;
            }
        }

        let burn_stacks = conditions.borrow().get_stacks(&Condition::Burning);
        if burn_stacks > 0 {
            self.perform_losing_health(
                character,
                burn_stacks,
                DamageSource::Condition(Condition::Burning),
                DamageType::Fire,
            )
            .await;
            conditions.borrow_mut().remove(&Condition::Burning);

            let mut adj_others: Vec<&Rc<Character>> = self
                .characters
                .iter()
                .filter(|other| {
                    other.id != character.id
                        && are_entities_within_melee(other.pos(), character.pos())
                })
                .collect();
            if !adj_others.is_empty() {
                let spread_amount = burn_stacks / 2;
                //dbg!(spread_amount);
                if spread_amount > 0 {
                    CustomShuffle::shuffle(&mut adj_others);
                    let per_receiver = spread_amount / adj_others.len() as u32;
                    let mut remainder = spread_amount % adj_others.len() as u32;
                    for other in &adj_others {
                        let stacks = if remainder > 0 {
                            // Some unlucky ones get burned more than others...
                            remainder -= 1;
                            per_receiver + 1
                        } else {
                            per_receiver
                        };
                        if stacks > 0 {
                            self.perform_character_receive_condition(
                                other,
                                ApplyCondition::stacks(Condition::Burning, stacks),
                                "Spreading fire",
                            )
                            .await;
                        }
                    }
                }
            }
        }

        if conditions.borrow().has(&Condition::HealthPotionRecovering) {
            let lost_condition = conditions
                .borrow_mut()
                .lose_stacks(&Condition::HealthPotionRecovering, 1);
            let gained = self.character_gain_health(character, 3);

            self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
                character: character.id(),
                applied_effect: AppliedEffect::GainedHealth(gained),
                source: "healing potion".into(),
            })
            .await;
            if lost_condition {
                self.ui_handle_event(GameEvent::CharacterEffectWasApplied {
                    character: character.id(),
                    applied_effect: AppliedEffect::LostCondition {
                        condition: Condition::HealthPotionRecovering,
                    },
                    source: "".into(),
                })
                .await;
            }
        }

        if conditions.borrow_mut().remove(&Condition::Raging) {
            self.log(format!("|{}| stopped Raging", name_tag)).await;
        }
        if conditions.borrow().has(&Condition::ArcaneSurge)
            && conditions
                .borrow_mut()
                .lose_stacks(&Condition::ArcaneSurge, 1)
        {
            self.log(format!("|{}| lost Arcane surge", name_tag)).await;
        }

        let mut apply_effects = vec![];

        if character.has_passive(PassiveSkill::RisingTemper) {
            apply_effects.push((
                PassiveSkill::RisingTemper.name(),
                apply_condition_stacks(Condition::Ferocity, 1),
            ));
        }

        conditions.borrow_mut().remove(&Condition::ReaperApCooldown);
        conditions.borrow_mut().remove(&Condition::OneQuickDash);

        for cond in character.conditions.borrow().map.keys() {
            if let Some(other_cond) = cond.grants_other_condition_at_end_of_turn() {
                apply_effects.push((cond.name(), apply_condition(other_cond)));
            }
        }

        for (label, apply_effect) in apply_effects {
            self.perform_apply_effect(apply_effect, character, label)
                .await;
        }

        let mut event = None;
        character.for_equip_effects(|label, e| {
            if let Some((apply_effect, flipbook_id, sound_id)) = e.end_of_turn_apply_adjacent_allies
            {
                for other in self.characters.iter() {
                    if other.id() != character.id()
                        && other.player_controlled() == character.player_controlled()
                        && are_entities_within_melee(character.pos(), other.pos())
                    {
                        let label = format!("{} - {}", character.name, label);
                        other.defer_effect(label, apply_effect);
                    }
                }
                event = Some(GameEvent::AudioVisual {
                    character_id: character.id(),
                    flipbook_id,
                    sound_id,
                });
            }
        });

        if let Some(event) = event {
            self.ui_handle_event(event).await;
        }

        let gained_ap = character.regain_ap_end_of_turn();
        character.regain_stamina_end_of_turn();
        character.regain_full_free_movement();

        if let Some(channeled) = character.channeled_ability.borrow_mut().as_mut() {
            assert!(channeled.countdown > 0);
            channeled.countdown -= 1;
        }

        self.ui_handle_event(GameEvent::CharacterEndedTheirTurn { gained_ap })
            .await;
    }
}

const BASE_CRIT_THRESHOLD: u32 = 18;
pub const fn base_crit_percentage() -> u32 {
    assert!(BASE_CRIT_THRESHOLD <= 21);
    (21 - BASE_CRIT_THRESHOLD) * 5
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ActorRollAttribute {
    Attack,
    Spell,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DynamicText {
    pub text: &'static str,
    pub symbol: Option<String>,
}

impl Display for DynamicText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(symbol) = &self.symbol {
            f.write_str(symbol)
        } else {
            f.write_str(self.text)
        }
    }
}

impl From<&'static str> for DynamicText {
    fn from(value: &'static str) -> Self {
        Self {
            text: value,
            symbol: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActionCalculation {
    actor: (ActorRollAttribute, u32),
    defender: Option<(DefenseType, i32)>,
    components: Vec<(DynamicText, ActionCalculationComponent)>,
}

impl ActionCalculation {
    fn flat_amount(&self) -> (String, i32) {
        let (actor_attr, actor_value) = self.actor;
        let mut result = actor_value as i32;

        let actor_symbol = match actor_attr {
            ActorRollAttribute::Attack => "(|<red_dice>| Attack)",
            ActorRollAttribute::Spell => "(|<blue_dice>| Spell)",
        };
        let mut explanation = format!("{} {}", actor_value, actor_symbol);

        for (label, component) in &self.components {
            if let ActionCalculationComponent::FlatBonus(n) = *component {
                result += n;
                explanation.push_str(&format!(" {} |<faded>({})|", plus_minus(n), label.text));
            }
        }

        if let Some((defense_type, def)) = self.defender {
            let (def_str, icon) = match defense_type {
                DefenseType::Will => ("Will", "<will>"),
                DefenseType::Evasion => ("Evasion", "<evasion>"),
                DefenseType::Toughness => ("Toughness", "<toughness>"),
            };
            explanation.push_str(&format!(" - {} (|{}| {})", def, icon, def_str));
            result -= def;
        }

        explanation.push_str(&format!(" = |<value>{}|", result));

        (explanation, result)
    }

    fn advantage(&self) -> (Vec<Cow<'static, str>>, i32) {
        let mut result = 0;
        let mut reasons: Vec<Cow<'static, str>> = vec![];
        for (label, component) in &self.components {
            if let ActionCalculationComponent::Advantage(n) = *component {
                reasons.push(label.text.into());
                result += n;
            }
        }

        (reasons, result)
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ActionCalculationComponent {
    FlatBonus(i32),
    Advantage(i32),
    Crit(i32),
    Miss(i32),
    DefenseBonus(i32),
    DamageSensitivity(DamageSensitivity),
    DamageMultiplierPercentage(u32),
}

impl ActionCalculationComponent {
    // Goodness is measured from the actor's perspective (e.g. the attacker, or spellcaster)
    fn goodness(&self) -> Goodness {
        let good = |n: i32| {
            if n > 0 {
                Goodness::Good
            } else if n < 0 {
                Goodness::Bad
            } else {
                Goodness::Neutral
            }
        };

        match self {
            ActionCalculationComponent::FlatBonus(n) => good(*n),
            ActionCalculationComponent::Advantage(n) => good(*n),
            ActionCalculationComponent::Crit(n) => good(*n),
            ActionCalculationComponent::Miss(n) => good(-*n),
            // From the actor's perspective, reduced defense is good
            ActionCalculationComponent::DefenseBonus(n) => good(-*n),
            ActionCalculationComponent::DamageSensitivity(s) => match s {
                DamageSensitivity::Vulnerable(_) => Goodness::Good,
                DamageSensitivity::Resistant(_) => Goodness::Bad,
            },
            ActionCalculationComponent::DamageMultiplierPercentage(_) => Goodness::Good,
        }
    }
}

fn calculate_action(
    actor: &Character,
    defender: &Character,
    actor_attribute: ActorRollAttribute,
    defense_type: Option<DefenseType>,
    ability_enhancements: &[&AbilityEnhancement],
    attack_enhancements: &[NamedAttackEffect],
    custom_advantage: Option<(&'static str, i32)>,
    main_damage_type: Option<DamageType>,
    pathfind_grid: &PathfindGrid,
) -> ActionCalculation {
    let components: RefCell<Vec<(DynamicText, ActionCalculationComponent)>> = RefCell::new(vec![]);
    let flat_comp = |label, n| {
        components
            .borrow_mut()
            .push((label, ActionCalculationComponent::FlatBonus(n)));
    };
    let adv_comp = |label, n| {
        components
            .borrow_mut()
            .push((label, ActionCalculationComponent::Advantage(n)));
    };
    let crit_comp = |label, n| {
        components
            .borrow_mut()
            .push((label, ActionCalculationComponent::Crit(n)));
    };
    let miss_comp = |label, n| {
        components
            .borrow_mut()
            .push((label, ActionCalculationComponent::Miss(n)));
    };
    let def_comp = |label, n| {
        components
            .borrow_mut()
            .push((label, ActionCalculationComponent::DefenseBonus(n)));
    };
    let sensitiv_comp = |label, sensitivity| {
        components.borrow_mut().push((
            label,
            ActionCalculationComponent::DamageSensitivity(sensitivity),
        ));
    };
    let dmg_mult_comp = |label, dmg_mult_perc| {
        components.borrow_mut().push((
            label,
            ActionCalculationComponent::DamageMultiplierPercentage(dmg_mult_perc),
        ));
    };

    let encumbrance_penalty = actor.get_condition_stacks(Condition::Encumbered) as i32;
    if encumbrance_penalty > 0 {
        flat_comp("Encumbered".into(), -encumbrance_penalty);
    }

    match actor_attribute {
        ActorRollAttribute::Attack => {
            let (_range, reach) = actor.reaches_with_attack(
                HandType::MainHand,
                defender.pos(),
                attack_enhancements.iter().map(|e| *e.effect),
            );

            if let ActionReach::YesButDisadvantage(reason) = reach {
                adv_comp(reason.into(), -1);
            }

            for e in attack_enhancements {
                if e.effect.roll_advantage != 0 {
                    adv_comp(e.name.into(), e.effect.roll_advantage);
                }
                if e.effect.roll_modifier != 0 {
                    flat_comp(e.name.into(), e.effect.roll_modifier);
                }
            }

            actor.attack_modifier_from_conditions(flat_comp);

            if actor.has_condition(&Condition::Raging) && actor.has_equipped_melee_weapon() {
                adv_comp(Condition::Raging.name().into(), 1);
            }
            if actor.has_condition(&Condition::BloodRage) {
                dmg_mult_comp(Condition::BloodRage.name().into(), 25);
            }
            if defender.has_condition(&Condition::Bleeding) {
                actor.for_equip_effects(|name, equip| {
                    if equip.attack_advantage_against_bleeding_target {
                        adv_comp(name.into(), 1);
                    }
                });
            }

            if actor.has_condition(&Condition::Bloodlust) {
                crit_comp(Condition::Bloodlust.name().into(), 4);
            }

            if let Some(DefenseType::Evasion) = defense_type {
                if actor.has_equipped_melee_weapon() {
                    defender.for_equip_effects(|label, effect| {
                        // TODO: Change it so that instead, bows give -evasion against melee attacks?
                        // It feels bad and looks confusing that you attack an enemy and suddenly they
                        // have higher evasion than their tooltip said. Or maybe the bow should give
                        // attacker advantage rather?
                        if effect.deflection > 0 {
                            flat_comp(label.into(), -(effect.deflection as i32));
                        }
                    });
                }
            }
        }
        ActorRollAttribute::Spell => {
            for enhancement in ability_enhancements {
                if let Some(e) = enhancement.spell_effect {
                    if e.bonus_advantage > 0 {
                        adv_comp(enhancement.name.into(), e.bonus_advantage as i32);
                    }
                    if e.roll_bonus > 0 {
                        flat_comp(enhancement.name.into(), e.roll_bonus as i32)
                    }
                }
            }

            if actor.has_condition(&Condition::ArcaneBlessing) {
                adv_comp("Arcane blessing".into(), 1);
            }

            actor.spell_modifier_from_conditions(flat_comp);
        }
    }

    if let Some(dmg_type) = main_damage_type {
        if let Some(dmg_sensitivity) = defender.damage_sensitivity(dmg_type) {
            let cond = dmg_sensitivity.cond();
            let symbol = format!("|<status>{:?}|", cond.status_id());
            let dynamic_text = DynamicText {
                text: cond.name(),
                symbol: Some(symbol),
            };
            sensitiv_comp(dynamic_text, dmg_sensitivity);
        }
    }

    if let Some(defense_type) = defense_type {
        defender.defense_from_conditions_f(defense_type, def_comp);

        if defense_type == DefenseType::Evasion {
            let from_high_ground = pathfind_grid.elevation(actor.pos()).is_some();
            let to_high_ground = pathfind_grid.elevation(defender.pos()).is_some();
            if from_high_ground && !to_high_ground {
                adv_comp("High-ground".into(), 1);
            } else if to_high_ground && !from_high_ground {
                adv_comp("High-ground".into(), -1);
            }

            if actor.has_condition(&Condition::Blinded) {
                miss_comp("Blinded".into(), 4);
            }

            if defender.has_condition(&Condition::StanceWind) {
                miss_comp(Condition::StanceWind.name().into(), 5);
            }

            if is_target_flanked(actor.pos(), defender) {
                crit_comp("Flanked".into(), 4);
            }
        }
    }

    if let Some((label, n)) = custom_advantage {
        adv_comp(label.into(), n);
    }

    let actor_value = actor.base_roll_attribute(actor_attribute);
    let mut defender_value = None;
    if let Some(def_type) = defense_type {
        let val = defender.defense(def_type) as i32;
        defender_value = Some((def_type, val));
    }

    ActionCalculation {
        actor: (actor_attribute, actor_value),
        defender: defender_value,
        components: components.take(),
    }
}

fn calculate_crit_miss_chance(
    calc: &ActionCalculation,
    mut detail_lines: Option<&mut Vec<String>>,
) -> CritMissChance {
    let (_, diff) = calc.flat_amount();

    let base_crit_threshold = (BASE_CRIT_THRESHOLD as i32 - diff).max(0).min(21);
    let base_miss_threshold = (0 - diff).max(0).min(20);

    let mut push = |line| {
        if let Some(lines) = detail_lines.as_mut() {
            lines.push(line);
        }
    };

    let mut crit_threshold = base_crit_threshold;
    let mut miss_threshold = base_miss_threshold;

    for (label, component) in &calc.components {
        //dbg!((label, component));
        match component {
            ActionCalculationComponent::Crit(n) => {
                crit_threshold -= n;
                push(format!(
                    "{}% crit chance |<faded>(|<keyword>{}|<faded>)|",
                    plus_minus(n * 5),
                    label
                ));
            }
            ActionCalculationComponent::Miss(n) => {
                miss_threshold += n;

                push(format!(
                    "{}% miss chance |<faded>(|<keyword>{}|<faded>)|",
                    plus_minus(n * 5),
                    label
                ));
            }
            _ => {}
        }
    }

    let crit_threshold = crit_threshold.max(0) as u32;
    let miss_threshold = miss_threshold.max(0) as u32;

    let (_, advantage) = calc.advantage();

    let bonus_with_adv = DiceRollBonus {
        advantage: advantage,
        // Don't use attack_bonus.flat_amount here. We care about the _unmodified_ dice roll
        flat_amount: 0,
    };
    let crit_perc =
        (probability_of_d20_reaching(crit_threshold, bonus_with_adv) * 100.0).round() as u32;
    let miss_perc = ((1.0 - probability_of_d20_reaching(miss_threshold + 1, bonus_with_adv))
        * 100.0)
        .round() as u32;

    push(format!("  Crit chance: |<value>{}%|", crit_perc as u32));
    push(format!("  Miss chance: |<value>{}%|", miss_perc as u32));

    CritMissChance {
        crit_threshold,
        miss_threshold,
        advantage,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CritMissChance {
    crit_threshold: u32,
    miss_threshold: u32,
    advantage: i32,
}

impl CritMissChance {
    pub fn crit_percentage(&self) -> u32 {
        (probability_of_d20_reaching(self.crit_threshold, self.bonus()) * 100.0).round() as u32
    }

    pub fn miss_percentage(&self) -> u32 {
        ((1.0 - probability_of_d20_reaching(self.miss_threshold + 1, self.bonus())) * 100.0).round()
            as u32
    }

    fn bonus(&self) -> DiceRollBonus {
        DiceRollBonus {
            advantage: self.advantage,
            // Don't use attack_bonus.flat_amount here. We care about the _unmodified_ dice roll
            flat_amount: 0,
        }
    }

    fn resolve_hit_type(&self, d20: u32, detail_lines: &mut Vec<String>) -> HitType {
        let miss = self.miss_threshold;
        let crit = self.crit_threshold;

        if d20 <= miss {
            detail_lines.push(format!("  Miss |<faded>(rolled {} or lower)|", miss));
            HitType::Miss
        } else if d20 >= crit {
            detail_lines.push(format!(
                "  Critical Hit |<critical_hit>| |<faded>(rolled {} or higher)",
                crit
            ));
            HitType::Critical
        } else {
            detail_lines.push(format!("  Hit |<faded>({}-{})|", miss + 1, crit - 1));
            HitType::Regular
        }
    }
}

fn collect_attack_on_kill_effects(
    enhancements: &[NamedAttackEffect],
    ability_attack_effect: Option<&AbilityAttackEffect>,
    weapon: Weapon,
    attacker: &Character,
) {
    if let Some(e) = ability_attack_effect {
        if let Some(e) = e.on_kill_apply_self {
            attacker.defer_effect_until_after_death_animations("ability on-kill", e);
        }
    }
    if let Some(e) = weapon.on_kill_apply_self {
        attacker.defer_effect_until_after_death_animations(format!("{} on-kill", weapon.name), e);
    }

    for e in enhancements {
        if let Some(effect) = e.effect.on_kill_apply_self {
            attacker.defer_effect_until_after_death_animations(e.name, effect);
        }
    }
}

fn modify_stacks_by_hit_type(stacks: &mut u32, hit_type: HitType) {
    match hit_type {
        HitType::Miss => *stacks = 0,
        HitType::Regular => {}
        HitType::Critical => {
            *stacks += (*stacks as f32 * CRIT_BONUS_PERCENTAGE as f32 / 100.0).ceil() as u32;
        }
    }
}

fn modify_effect_by_hit_type(effect: &mut ApplyEffect, hit_type: HitType) {
    let mut modify = |n| modify_stacks_by_hit_type(n, hit_type);
    match effect {
        ApplyEffect::LoseActionPoints(ref mut n) => modify(n),
        ApplyEffect::GainActionPoints(ref mut n) => modify(n),
        ApplyEffect::GainStamina(ref mut n) => modify(n),
        ApplyEffect::GainMana(ref mut n) => modify(n),
        ApplyEffect::DealDamage(ref mut ability_dmg) => match ability_dmg {
            AbilityDamage::Fixed(n, damage_type) => modify(n),
            AbilityDamage::Dynamic(damage_range, damage_type) => {
                modify(&mut damage_range.min);
                modify(&mut damage_range.delta);
            }
        },
        ApplyEffect::LoseHealth(ref mut n, ..) => modify(n),
        ApplyEffect::GainHealth(ref mut n) => modify(n),
        ApplyEffect::GainMovement(ref mut n) => modify(n),
        ApplyEffect::Condition(ref mut apply_condition) => {
            if let Some(stacks) = &mut apply_condition.stacks {
                modify(stacks);
            }
            if let Some(rounds) = &mut apply_condition.duration_rounds {
                modify(rounds);
            }
        }
        ApplyEffect::EnterStance(..) => {}
        ApplyEffect::LoseCondition { .. } => {}
        ApplyEffect::Pushed(amount) => {
            if hit_type == HitType::Miss {
                *amount = 0;
            }
            // Push distance is determined by attacker's attack modifier and target's toughness
        }
        ApplyEffect::Escape => {}
    }
}

pub fn effective_push_amount(base_amount: u32, pusher: &Character, target: &Character) -> u32 {
    let atk_mod = pusher.attack_modifier(HandType::MainHand);

    let factor = (atk_mod as f32 - target.toughness() as f32) / 10.0;
    let change = base_amount as f32 * factor;
    // Round away from 0
    let change = if change < 0.0 {
        change.floor() as i32
    } else {
        change.ceil() as i32
    };

    (base_amount as i32 + change).max(0) as u32
}

pub fn pushed_vector(source_pos: Position, receiver_pos: Position, amount: u32) -> PushVector {
    let dx = receiver_pos.0 - source_pos.0;
    let dy = receiver_pos.1 - source_pos.1;
    if dx.abs() >= dy.abs() {
        PushVector::X(amount as i32 * dx.signum())
    } else {
        PushVector::Y(amount as i32 * dy.signum())
    }
}

fn roll_description(advantage: i32, advantage_reasons: &[Cow<str>]) -> String {
    let mut description = match advantage.cmp(&0) {
        Ordering::Less => format!("Rolling {} dice with disadvantage...", advantage.abs() + 1),
        Ordering::Equal => " Rolling 1 die...".to_string(),
        Ordering::Greater => format!("Rolling {} dice with advantage...", advantage + 1),
    };
    description.push_str(&format!(" ({})", advantage_reasons.join(", ")));
    format!("|<faded>{}|", description)
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum MovementType {
    Regular,
    AbilityEngage,
    KnockedBack,
    Falling,
    Dash { jump: bool },
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RollResult {
    pub d20: u32,
    pub damage_factor: f32,
}

impl RollResult {
    fn new(d20: u32, damage_factor: f32) -> Self {
        Self { d20, damage_factor }
    }
}

#[derive(Copy, Clone)]
pub enum ActionPerformanceMode<'a> {
    Real(&'a CoreGame),
    SimulatedRoll {
        pathfind_grid: &'a PathfindGrid,
        characters: &'a Characters,
        force_regular_hit: bool,
        simulated_roll: RollResult,
    },
}

impl ActionPerformanceMode<'_> {
    fn pathfind_grid(&self) -> &PathfindGrid {
        match self {
            ActionPerformanceMode::Real(core_game) => &core_game.pathfind_grid,
            ActionPerformanceMode::SimulatedRoll { pathfind_grid, .. } => &pathfind_grid,
        }
    }

    fn characters(&self) -> &Characters {
        match self {
            ActionPerformanceMode::Real(core_game) => &core_game.characters,
            ActionPerformanceMode::SimulatedRoll { characters, .. } => characters,
        }
    }

    fn simulated_d20_and_damage_factor(&self) -> Option<RollResult> {
        match self {
            ActionPerformanceMode::Real(..) => None,
            ActionPerformanceMode::SimulatedRoll { simulated_roll, .. } => Some(*simulated_roll),
        }
    }

    fn real_game(&self) -> Option<&CoreGame> {
        match self {
            ActionPerformanceMode::Real(core_game) => Some(*core_game),
            ActionPerformanceMode::SimulatedRoll { .. } => None,
        }
    }

    fn force_regular_hit(&self) -> bool {
        match self {
            ActionPerformanceMode::Real(..) => false,
            ActionPerformanceMode::SimulatedRoll {
                force_regular_hit, ..
            } => *force_regular_hit,
        }
    }
}

fn roll_damage_amount(damage: DamageRange, damage_factor: f32) -> (u32, String) {
    let result = damage.resolve(damage_factor);
    let s = format!("|<value>{}| ({})", result, damage);
    (result, s)
}

#[derive(Debug, Clone)]
pub struct AttackPrediction {
    pub min_damage: u32,
    pub max_damage: u32,
    pub details: Vec<(DynamicText, Goodness)>,
    pub area_targets: Vec<(CharacterId, Option<DamageInterval>)>,
    pub effective_armor_value: u32,
    pub crit_miss_chance: CritMissChance,
    highest_hit_type: HitType,
}

#[derive(Debug)]
pub struct AbilityPrediction {
    pub targets: HashMap<CharacterId, TargetPrediction>,
}

#[derive(Debug, Clone)]
pub struct TargetPrediction {
    pub damage: Option<DamageInterval>,
    pub is_buff: bool,
    pub details: Vec<(DynamicText, Goodness)>,
    pub effective_armor_value: Option<u32>,
    pub crit_miss_chance: Option<CritMissChance>,
}

impl From<AttackPrediction> for TargetPrediction {
    fn from(value: AttackPrediction) -> Self {
        assert!(
            value.min_damage <= value.max_damage,
            "Invalid dmg interval: {value:?}"
        );
        Self {
            damage: Some(DamageInterval {
                dmg_type: DamageType::Regular,
                min: value.min_damage,
                max: value.max_damage,
            }),
            is_buff: false,
            details: value.details,
            effective_armor_value: Some(value.effective_armor_value),
            crit_miss_chance: Some(value.crit_miss_chance),
        }
    }
}

#[derive(Debug, Copy, Clone)]
pub struct DamageInterval {
    pub dmg_type: DamageType,
    pub min: u32,
    pub max: u32,
}

pub fn can_opportunity_attack_mover(
    mover: &Character,
    old_position: Position,
    new_position: Position,
    other_char: &Character,
) -> bool {
    !mover.is_immune_to_opportunity_attack()
        && is_moving_out_of_enemy_range(mover, old_position, new_position, other_char)
        && other_char.can_use_opportunity_attack(mover.id())
}

pub fn is_moving_out_of_enemy_range(
    mover: &Character,
    old_position: Position,
    new_position: Position,
    other_char: &Character,
) -> bool {
    let unfriendly = other_char.player_controlled() != mover.player_controlled();
    let leaving_melee = within_melee(old_position, other_char.pos())
        && !within_melee(new_position, other_char.pos());

    unfriendly && leaving_melee
}

pub fn is_moving_into_enemy_range(
    mover: &Character,
    old_position: Position,
    new_position: Position,
    other_char: &Character,
) -> bool {
    let unfriendly = other_char.player_controlled() != mover.player_controlled();
    let entering_melee = !within_melee(old_position, other_char.pos())
        && within_melee(new_position, other_char.pos());

    unfriendly && entering_melee
}

pub fn predict_ability(
    pathfind_grid: &PathfindGrid,
    characters: &Characters,
    caster: &Rc<Character>,
    ability: &'static Ability,
    enhancements: &[&AbilityEnhancement],
    selected_target: &ActionTarget,
) -> AbilityPrediction {
    let mut targets: HashMap<CharacterId, TargetPrediction> = Default::default();

    for simulated_roll in [RollResult::new(1, 0.0), RollResult::new(20, 1.0)] {
        let event = &pollster::FutureExt::block_on(CoreGame::perform_ability(
            caster,
            ability,
            enhancements,
            selected_target,
            ActionPerformanceMode::SimulatedRoll {
                pathfind_grid,
                characters,
                force_regular_hit: true,
                simulated_roll,
            },
        ))[0];

        for (target_id, result) in event.affected_targets() {
            if simulated_roll.d20 == 1 {
                let mut details: Vec<(DynamicText, Goodness)> = vec![];

                if let Some(roll_type) = ability.roll {
                    let defender = characters.get(target_id);

                    let actor_attribute = match roll_type {
                        RollInstruction::RollWithAttribute(actor_roll_attribute) => {
                            actor_roll_attribute
                        }
                        RollInstruction::RollDuringAttack { .. } => ActorRollAttribute::Attack,
                    };

                    let main_damage_type = result.damage.map(|(_, dmg_type)| dmg_type);

                    let calc = calculate_action(
                        caster,
                        defender,
                        actor_attribute,
                        ability.target_defense(),
                        enhancements,
                        &[],
                        None,
                        main_damage_type,
                        pathfind_grid,
                    );

                    for (label, component) in calc.components {
                        details.push((label, component.goodness()));
                    }
                }

                targets.insert(
                    target_id,
                    TargetPrediction {
                        damage: result.damage.map(|(dmg, dmg_type)| DamageInterval {
                            dmg_type,
                            min: dmg,
                            max: dmg,
                        }),
                        is_buff: result.is_buff,
                        details,
                        effective_armor_value: None,
                        crit_miss_chance: result.crit_miss_chance,
                    },
                );
            } else {
                if let Some((dmg_amount, dmg_type)) = result.damage {
                    let target_prediction = targets.get_mut(&target_id).unwrap();

                    if let Some(damage) = target_prediction.damage.as_mut() {
                        damage.max = dmg_amount;
                    } else {
                        target_prediction.damage = Some(DamageInterval {
                            dmg_type,
                            min: 0,
                            max: dmg_amount,
                        });
                    }
                }
            }
        }
    }

    // TODO
    //dbg!(&targets);

    AbilityPrediction { targets }
}

pub fn predict_attack(
    characters: &Characters,
    attacker: &Rc<Character>,
    hand_type: HandType,
    enhancements: &[NamedAttackEffect],
    defender: &Rc<Character>,
    reaction: Option<(CharacterId, OnAttackedReaction)>,
    force_regular_hit: bool,
    roll_input: &SimulationInput,
) -> AttackPrediction {
    let mut min_dmg = None;
    let mut max_dmg = 0;

    let mut prepared_roll = roll_for_attack(attacker, defender, enhancements, 0, roll_input);

    let mut details = vec![];
    for (label, component) in &prepared_roll.calc.components {
        details.push((label.clone(), component.goodness()));
    }

    let mut area_targets = vec![];

    let mut effective_armor_value = None;

    let mut highest_hit_type = HitType::Miss;
    let mut crit_miss_chance = None;

    let simulated_rolls = roll_input
        .predetermined_roll
        .map(|r| vec![r])
        .unwrap_or(vec![RollResult::new(2, 0.0), RollResult::new(19, 1.0)]);
    for simulated_roll in simulated_rolls.iter().copied() {
        prepared_roll.result = simulated_roll;
        let event = pollster::FutureExt::block_on(CoreGame::perform_attack(
            attacker,
            hand_type,
            enhancements,
            defender,
            0,
            reaction,
            &prepared_roll,
            // TODO: very messy design right now, where we're passing in both a SimulatedRoll but also a prepared_roll.
            // The prepared_roll was introduced into the design to allow us to know the roll before entering
            // perform_attack when asking player to pick an OnAttackedReaction.
            ActionPerformanceMode::SimulatedRoll {
                pathfind_grid: roll_input.pathfind_grid,
                characters,
                force_regular_hit,
                simulated_roll,
            },
            None,
        ));

        effective_armor_value = Some(event.effective_armor_value);
        crit_miss_chance = Some(event.crit_miss_chance);

        let AttackOutcome {
            damage, hit_type, ..
        } = event.outcome;

        highest_hit_type = hit_type;

        if area_targets.is_empty() {
            if let Some((_name, _shape, outcomes)) = &event.circle_outcome {
                for o in outcomes {
                    let damage = o
                        .outcome
                        .actual_damage()
                        .map(|(d, dmg_type)| DamageInterval {
                            min: d,
                            max: d,
                            dmg_type,
                        });
                    area_targets.push((o.target_id, damage));
                }
            }
        }

        if min_dmg.is_none() {
            min_dmg = Some(damage);
        }
        max_dmg = damage;
    }

    AttackPrediction {
        min_damage: min_dmg.unwrap(),
        max_damage: max_dmg,
        details,
        area_targets,
        effective_armor_value: effective_armor_value.unwrap(),
        crit_miss_chance: crit_miss_chance.unwrap(),
        highest_hit_type,
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum RollInstruction {
    RollWithAttribute(ActorRollAttribute),
    // TODO: this separation shouldn't even be necessary?
    // Just assume that if an ability triggers an attack, the attack will roll as usual with attack modifier?
    // as for advantage, just use AbilityAttackEffect::bonus_advantage?
    RollDuringAttack { advantage: i32 },
}

impl RollInstruction {
    fn unwrap_roll_during_attack_advantage(&self) -> i32 {
        match self {
            RollInstruction::RollDuringAttack { advantage } => *advantage,
            unhandled => panic!("{:?}", unhandled),
        }
    }

    pub const fn spell() -> Self {
        Self::RollWithAttribute(ActorRollAttribute::Spell)
    }

    pub const fn attack_ability() -> Self {
        Self::RollWithAttribute(ActorRollAttribute::Attack)
    }

    pub const fn during_attack(advantage: i32) -> Self {
        Self::RollDuringAttack { advantage }
    }
}

pub trait GameEventHandler {
    fn handle(&self, event: GameEvent);
}

#[derive(Debug, Clone)]
pub enum GameOverType {
    Victory,
    Defeat,
}

#[derive(Debug, Clone)]
pub struct MovedEvent {
    pub character: CharacterId,
    pub from: Position,
    pub to: Position,
    pub movement_type: MovementType,
    pub step_idx: u32,
}

#[derive(Debug, Clone)]
pub enum GameEvent {
    DelayUi {
        duration: f32,
    },
    AudioVisual {
        character_id: CharacterId,
        flipbook_id: FlipbookId,
        sound_id: SoundId,
    },
    NewRoundStarted(u32),
    LogLine(String),
    GameOver(GameOverType),
    PlayerGainedMoney {
        amount: u32,
        source: &'static str,
    },
    SurfaceWasConverted {
        positions: Vec<Position>,
        from: Surface,
        to: Surface,
    },
    SurfaceWasCreated {
        positions: Vec<Position>,
        surface: Surface,
    },
    MovementWasInitiated {
        character: CharacterId,
        positions: Vec<Position>,
    },
    ManyMoved(Vec<MovedEvent>),
    Moved(MovedEvent),
    CharacterWaterEvaporated {
        character_id: CharacterId,
    },
    CharacterReactedToAttacked {
        reactor: CharacterId,
        attacker_pos: Position,
        with_shield: bool,
    },
    CharacterReactedToHit {
        main_line: String,
        detail_lines: Vec<String>,
        reactor: CharacterId,
    },
    CharacterReactedWithOpportunityAttack {
        reactor: CharacterId,
    },
    AttackWasInitiated {
        actor: CharacterId,
        target: CharacterId,
    },
    Attacked(AttackedEvent),
    AfterOpportunityAttack,
    AbilityStartedChanneling {
        actor: CharacterId,
    },
    AbilityWasInitiated {
        actor: CharacterId,
        ability: &'static Ability,
        destination: Option<Position>,
    },
    AbilityResolved(AbilityResolvedEvent),
    ConsumableWasUsed {
        user: CharacterId,
        consumable: Consumable,
    },
    CharactersDying {
        characters: Vec<CharacterId>,
    },
    CharactersDied {
        characters: Vec<CharacterId>,
        new_active: Option<CharacterId>,
    },
    CharacterEndedTheirTurn {
        gained_ap: u32,
    },
    NewActiveCharacter {
        new_active: CharacterId,
    },
    CharactersSpawning {
        characters: Vec<CharacterId>,
    },
    CharacterEffectWasApplied {
        character: CharacterId,
        applied_effect: AppliedEffect,
        source: Cow<'static, str>,
    },
    CharactersCollided {
        collisions: Vec<CollisionEvent>,
    },
    CharacterChangedEquipment,
    CharacterBalancedOnEdge {
        character: CharacterId,
        direction: (i32, i32),
    },
}

#[derive(Debug, Clone)]
pub struct CollisionEvent {
    pub character_id: CharacterId,
    pub damage: u32,
    pub actual_health_lost: u32,
    pub description: String,
    pub move_direction: (i32, i32),
}

impl CollisionEvent {
    pub fn damage_source(&self) -> DamageSource {
        DamageSource::KnockbackCollision {
            move_direction: self.move_direction,
        }
    }
}

#[derive(Debug, Copy, Clone)]
enum EffectSource {
    Ability(AbilityId),
    Arrow,
    Unknown,
}

impl EffectSource {
    fn dmg_source(&self, hit_type: HitType, with_attack_roll: bool) -> DamageSource {
        match self {
            EffectSource::Ability(ability_id) => DamageSource::Ability {
                ability_id: *ability_id,
                hit_type,
                with_attack_roll,
            },
            EffectSource::Arrow => DamageSource::Arrow(hit_type),
            EffectSource::Unknown => DamageSource::Unknown,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DamageSource {
    Condition(Condition),
    KnockbackCollision {
        move_direction: (i32, i32),
    },
    Falling,
    SpikesSurface,
    FireSurface,
    Attack {
        attack_type: WeaponType,
        hit_type: HitType,
        attacker_pos: Position,
    },
    Arrow(HitType),
    Ability {
        ability_id: AbilityId,
        hit_type: HitType,
        with_attack_roll: bool,
    },
    Unknown,
    Thorns,
}

impl DamageSource {
    pub fn name(&self) -> &'static str {
        match self {
            DamageSource::Condition(condition) => condition.name(),
            DamageSource::KnockbackCollision { .. } => "Collision",
            DamageSource::Falling => "Falling",
            DamageSource::SpikesSurface => "Spikes",
            DamageSource::FireSurface => "Fire",
            DamageSource::Attack { .. } => "Attack",
            DamageSource::Ability { .. } => "Ability",
            DamageSource::Thorns => "Thorns",
            DamageSource::Arrow { .. } => "Arrow",
            // Should not be shown
            DamageSource::Unknown => "UNKNOWN_DAMAGE_SOURCE",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DecoratedTargetOutcome {
    pub target_id: CharacterId,
    pub detail_lines: Vec<String>,
    pub outcome: Box<AbilityTargetOutcome>,
}

impl DecoratedTargetOutcome {
    pub fn new(
        target_id: CharacterId,
        detail_lines: Vec<String>,
        outcome: Box<AbilityTargetOutcome>,
    ) -> Self {
        Self {
            target_id,
            detail_lines,
            outcome,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AbilityResolvedEvent {
    pub actor: CharacterId,
    pub target_outcome: Option<DecoratedTargetOutcome>,
    pub area_outcome: Option<AbilityAreaOutcome>,
    pub self_applied: Vec<AppliedEffect>,
    pub ability: &'static Ability,
    pub extra_logs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AbilityAreaOutcome {
    pub targets: Vec<DecoratedTargetOutcome>,
    pub circle: Option<ConcreteCircle>,
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub struct ConcreteCircle {
    pub center: Position,
    pub radius: Range,
}

impl ConcreteCircle {
    pub fn new(center: Position, radius: Range) -> Self {
        Self { center, radius }
    }
}

impl AbilityResolvedEvent {
    fn collect_enemies_hit(&self, result: &mut Vec<CharacterId>) {
        if let Some(o) = &self.target_outcome {
            if !o.outcome.is_entirely_positive() {
                result.push(o.target_id);
            }
        }
        if let Some(AbilityAreaOutcome { targets, .. }) = &self.area_outcome {
            for o in targets {
                if !o.outcome.is_entirely_positive() {
                    result.push(o.target_id);
                }
            }
        }
    }

    fn affected_targets(&self) -> HashMap<CharacterId, TargetResult> {
        let mut affected_targets = HashMap::default();
        if let Some(o) = &self.target_outcome {
            // TODO
            //dbg!(o);
            affected_targets.insert(
                o.target_id,
                TargetResult {
                    damage: o.outcome.actual_damage(),
                    is_buff: o.outcome.is_entirely_positive(),
                    crit_miss_chance: o.outcome.crit_miss_chance(),
                },
            );
        }
        if let Some(AbilityAreaOutcome { targets, .. }) = &self.area_outcome {
            for o in targets {
                let entry = affected_targets.entry(o.target_id).or_insert(TargetResult {
                    damage: None,
                    is_buff: false,
                    crit_miss_chance: None,
                });
                entry.damage = match (entry.damage, o.outcome.actual_damage()) {
                    (None, None) => None,
                    (Some(d), None) => Some(d),
                    (None, Some(d)) => Some(d),
                    (Some((d1, dmg_type)), Some((d2, _dmg_type2))) => Some((d1 + d2, dmg_type)),
                };
                if o.outcome.is_entirely_positive() {
                    entry.is_buff = true;
                }
                if let Some(crit_miss_prob_perc) = o.outcome.crit_miss_chance() {
                    entry.crit_miss_chance = Some(crit_miss_prob_perc);
                }
            }
        }
        affected_targets
    }
}

#[derive(Debug)]
struct TargetResult {
    damage: Option<(u32, DamageType)>,
    is_buff: bool,
    crit_miss_chance: Option<CritMissChance>,
}

#[derive(Debug, Clone)]
pub struct AttackedEvent {
    pub attacker: CharacterId,
    pub target: CharacterId,
    pub outcome: AttackOutcome,
    pub detail_lines: Vec<String>,
    pub circle_outcome: Option<(&'static str, Range, Vec<DecoratedTargetOutcome>)>,
    effective_armor_value: u32,
    crit_miss_chance: CritMissChance,
    pub extra_sound: Option<SoundId>,
}

pub enum IncludeCircleEffects {
    Yes,
    No,
}

impl AttackedEvent {
    pub fn collect_applied_effects(
        &self,
        attacker_id: CharacterId,
        target_id: CharacterId,
        result: &mut Vec<(CharacterId, AppliedEffect)>,
        include_circle_effects: IncludeCircleEffects,
    ) {
        for e in &self.outcome.applied_to_self {
            result.push((attacker_id, *e));
        }
        for e in &self.outcome.applied_to_target {
            result.push((target_id, *e));
        }
        if matches!(include_circle_effects, IncludeCircleEffects::Yes) {
            if let Some((_name, _range, outcomes)) = self.circle_outcome.as_ref() {
                for o in outcomes {
                    o.outcome
                        .collect_applied_effects(attacker_id, o.target_id, result);
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct AttackOutcome {
    // TODO: replace damage/actual health lost with just ApplyEffect?
    pub damage: u32,
    pub actual_health_lost: u32,
    pub hit_type: HitType,
    pub applied_to_target: Vec<AppliedEffect>,
    pub applied_to_self: Vec<AppliedEffect>,
    pub visual_effect: Option<FlipbookId>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum HitType {
    Miss,
    Regular,
    Critical,
}

impl HitType {
    pub fn font_symbol(&self) -> Option<&'static str> {
        match self {
            HitType::Miss => None,
            HitType::Regular => None,
            HitType::Critical => Some("<critical_hit>"),
        }
    }
}

#[derive(Debug, Copy, Clone)]
pub struct OffensiveHitReactionOutcome {
    pub inflicted_condition: Option<ApplyCondition>,
}

#[derive(Debug, Clone)]
pub enum AbilityTargetOutcome {
    HitTarget(HitTarget),
    AttackedEnemy(AttackedEvent),
}

#[derive(Debug, Clone)]
pub struct HitTarget {
    applied_effects: Vec<AppliedEffect>,
    hit_type: HitType,
    crit_miss_chance: Option<CritMissChance>,
}

impl AbilityTargetOutcome {
    fn actual_damage(&self) -> Option<(u32, DamageType)> {
        match self {
            AbilityTargetOutcome::HitTarget(hit_target) => {
                let mut dmg = 0;
                let mut dmg_type = DamageType::Regular;
                for e in &hit_target.applied_effects {
                    match e {
                        AppliedEffect::LostHealth {
                            damage,
                            actual_lost,
                            source,
                            damage_type,
                        } => {
                            dmg += damage;
                            // TODO what about actual_lost
                            dmg_type = *damage_type;
                        }
                        _ => {}
                    }
                }
                if dmg > 0 {
                    Some((dmg, dmg_type))
                } else {
                    // It's possible that damage was attempted but not inflicted, due to armor, etc
                    None
                }
            }
            AbilityTargetOutcome::AttackedEnemy(attacked_event) => {
                Some((attacked_event.outcome.damage, DamageType::Regular))
            }
        }
    }

    pub fn hit_type(&self) -> HitType {
        match self {
            AbilityTargetOutcome::HitTarget(hit_target) => hit_target.hit_type,
            AbilityTargetOutcome::AttackedEnemy(attacked_event) => attacked_event.outcome.hit_type,
        }
    }

    pub fn crit_miss_chance(&self) -> Option<CritMissChance> {
        match self {
            AbilityTargetOutcome::HitTarget(hit_target) => hit_target.crit_miss_chance,
            AbilityTargetOutcome::AttackedEnemy(attacked_event) => {
                Some(attacked_event.crit_miss_chance)
            }
        }
    }

    pub fn is_entirely_positive(&self) -> bool {
        match self {
            AbilityTargetOutcome::HitTarget(hit_target) => {
                for e in &hit_target.applied_effects {
                    if !e.is_positive() {
                        return false;
                    }
                }
                true
            }
            AbilityTargetOutcome::AttackedEnemy(..) => false,
        }
    }

    pub fn collect_applied_effects(
        &self,
        caster_id: CharacterId,
        target_id: CharacterId,
        result: &mut Vec<(CharacterId, AppliedEffect)>,
    ) {
        match self {
            AbilityTargetOutcome::HitTarget(hit_target) => {
                for e in &hit_target.applied_effects {
                    result.push((target_id, *e));
                }
            }
            AbilityTargetOutcome::AttackedEnemy(attacked_event) => {
                attacked_event.collect_applied_effects(
                    caster_id,
                    target_id,
                    result,
                    IncludeCircleEffects::Yes,
                );
            }
        }
    }
}

pub fn as_percentage(probability: f32) -> String {
    if !(0.01..=0.99).contains(&probability) {
        format!("{:.1}%", probability * 100f32)
    } else {
        format!("{:.0}%", probability * 100f32)
    }
}

fn elevation_roll_contributor(
    pathfind_grid: &PathfindGrid,
    actor: &Character,
    defender: &Character,
) -> Option<(&'static str, RollContributor)> {
    let attacker_high_ground = pathfind_grid.elevation(actor.pos()).is_some();
    let defender_high_ground = pathfind_grid.elevation(defender.pos()).is_some();
    if attacker_high_ground && !defender_high_ground {
        Some(("High-ground", RollContributor::Advantage(1)))
    } else if defender_high_ground && !attacker_high_ground {
        Some(("High-ground", RollContributor::Advantage(-1)))
    } else {
        None
    }
}

#[derive(Clone)]
pub struct Characters(Vec<Rc<Character>>);

impl Characters {
    pub fn new(mut characters: Vec<Rc<Character>>) -> Self {
        println!(
            "Creating Characters struct from {} entries",
            characters.len()
        );
        let round_length = characters.len() as u32;

        let unique_ch_ids: HashSet<CharacterId> = characters.iter().map(|ch| ch.id()).collect();
        assert_eq!(
            unique_ch_ids.len(),
            characters.len(),
            "Each character must have a unique ID"
        );

        // Player characters act first
        // TODO: it should be sorted by caller
        characters.sort_by(
            |a, b| match (a.player_controlled(), b.player_controlled()) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ => Ordering::Equal,
            },
        );
        Self(
            characters
                .into_iter()
                .enumerate()
                .map(|(i, ch)| {
                    ch.index_in_round.set(Some(i as u32));
                    ch.round_length.set(Some(round_length));
                    ch
                })
                .collect(),
        )
    }

    fn next_id(&self) -> CharacterId {
        for ch in self.iter() {
            if !ch.has_taken_a_turn_this_round.get() {
                return ch.id();
            }
        }
        self.0[0].id()
    }

    pub fn contains_alive(&self, character_id: CharacterId) -> bool {
        self.0
            .iter()
            .any(|ch| ch.id() == character_id && !ch.is_dead())
    }

    pub fn get(&self, character_id: CharacterId) -> &Character {
        self.get_rc(character_id)
    }

    pub fn safe_get(&self, character_id: CharacterId) -> Option<&Character> {
        let entry = self.0.iter().find(|ch| ch.id() == character_id);
        entry.map(|ch| &**ch)
    }

    pub fn get_rc(&self, character_id: CharacterId) -> &Rc<Character> {
        let entry = self.0.iter().find(|ch| ch.id() == character_id);

        match entry {
            Some(ch) => ch,
            None => panic!("No character with id: {character_id}"),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Rc<Character>> {
        self.0.iter()
    }

    pub fn iter_alive(&self) -> impl Iterator<Item = &Rc<Character>> {
        self.0.iter().filter(|ch| !ch.is_dead())
    }

    pub fn any_alive_player_chars(&self) -> bool {
        self.iter()
            .any(|ch| ch.player_controlled() && !ch.is_dead())
    }

    pub fn remove_dead(&mut self) -> Vec<CharacterId> {
        let mut removed = vec![];
        self.0.retain(|ch| {
            if ch.is_dead() {
                removed.push(ch.id());
                false
            } else {
                true
            }
        });
        removed
    }

    pub fn as_map(&self) -> HashMap<CharacterId, Rc<Character>> {
        self.0.iter().map(|ch| (ch.id(), Rc::clone(ch))).collect()
    }
}

#[derive(Debug)]
enum PushOutcome {
    Collision {
        others: Vec<CharacterId>,
    },
    BalanceOnLedge,
    Move {
        destination: Position,
        move_type: PushMoveType,
    },
}

#[derive(Debug)]
enum PushMoveType {
    Ground,
    Air,
}

impl PushMoveType {
    fn movement_type(&self) -> MovementType {
        match self {
            PushMoveType::Ground => MovementType::KnockedBack,
            PushMoveType::Air => MovementType::Falling,
        }
    }
}

pub fn is_valid_area_target(
    actor: &Character,
    other_char: &Character,
    acquisition: TargetAcquisition,
) -> bool {
    let is_ally = other_char.player_controlled() == actor.player_controlled();
    match acquisition {
        TargetAcquisition::Enemies => !is_ally,
        TargetAcquisition::Any => true,
        TargetAcquisition::Allies => is_ally,
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum AppliedEffect {
    LostActionPoints(u32),
    GainedActionPoints(u32),
    LostHealth {
        // How much damage was dealt to the character (after mitigation like armor)
        damage: u32,
        // How much health was actually lost. Will be lower than dmg, in case of "overkill"
        actual_lost: u32,
        source: DamageSource,
        damage_type: DamageType,
    },
    //LostHealth(u32, DamageSource, DamageType),
    GainedHealth(u32),
    GainedStamina(u32),
    GainedMana(u32),
    GainedMovement(u32),
    GainedCondition(ApplyCondition),
    EnteredStance(Stance),
    LostCondition {
        condition: Condition,
    },
    WasPushed(u32),
    Escaped,
    Dodged,
    Resisted {
        knockback: bool,
    },
}

impl AppliedEffect {
    fn is_positive(&self) -> bool {
        match self {
            AppliedEffect::LostActionPoints(_) => false,
            AppliedEffect::GainedActionPoints(_) => true,
            AppliedEffect::LostHealth { .. } => false,
            AppliedEffect::GainedHealth(_) => true,
            AppliedEffect::GainedStamina(_) => true,
            AppliedEffect::GainedMana(_) => true,
            AppliedEffect::GainedMovement(..) => true,
            AppliedEffect::GainedCondition(apply_condition) => {
                apply_condition.condition.is_positive()
            }
            AppliedEffect::EnteredStance(..) => true,
            AppliedEffect::LostCondition { condition } => !condition.is_positive(),
            AppliedEffect::WasPushed(_) => false,
            AppliedEffect::Escaped => true,
            AppliedEffect::Dodged => true,
            AppliedEffect::Resisted { .. } => true,
        }
    }

    fn predict(apply_effect: ApplyEffect, damage_factor: f32) -> Self {
        match apply_effect {
            ApplyEffect::LoseActionPoints(n) => Self::LostActionPoints(n),
            ApplyEffect::GainActionPoints(n) => Self::GainedActionPoints(n),
            ApplyEffect::LoseHealth(damage, source, dmg_type) => Self::LostHealth {
                damage,
                actual_lost: damage,
                source,
                damage_type: dmg_type,
            },
            ApplyEffect::DealDamage(ability_dmg) => {
                let damage = match ability_dmg {
                    AbilityDamage::Fixed(n, _damage_type) => n,
                    AbilityDamage::Dynamic(damage_range, _damage_type) => {
                        damage_range.resolve(damage_factor)
                    }
                };
                Self::LostHealth {
                    damage,
                    actual_lost: damage,
                    source: DamageSource::Unknown,
                    damage_type: ability_dmg.damage_type(),
                }
            }
            ApplyEffect::GainHealth(n) => Self::GainedHealth(n),
            ApplyEffect::GainStamina(n) => Self::GainedStamina(n),
            ApplyEffect::GainMana(n) => Self::GainedMana(n),
            ApplyEffect::GainMovement(n) => Self::GainedMovement(n),
            ApplyEffect::Condition(apply_condition) => Self::GainedCondition(apply_condition),
            ApplyEffect::LoseCondition { condition } => Self::LostCondition { condition },
            ApplyEffect::Pushed(n) => Self::WasPushed(n),
            ApplyEffect::Escape => Self::Escaped,
            ApplyEffect::EnterStance(stance) => Self::EnteredStance(stance),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum ApplyEffect {
    LoseActionPoints(u32),
    GainActionPoints(u32),
    DealDamage(AbilityDamage),
    LoseHealth(u32, DamageSource, DamageType),
    GainHealth(u32),
    GainStamina(u32),
    GainMana(u32),
    GainMovement(u32),
    Condition(ApplyCondition),
    EnterStance(Stance),
    LoseCondition { condition: Condition },
    Pushed(u32),
    Escape,
}

impl ApplyEffect {
    fn multiply(&mut self, factor: u32) {
        match self {
            ApplyEffect::LoseActionPoints(n) => *n *= factor,
            ApplyEffect::GainActionPoints(n) => *n *= factor,
            ApplyEffect::Condition(apply_condition) => {
                if let Some(rounds) = &mut apply_condition.duration_rounds {
                    *rounds *= factor;
                }
                if let Some(stacks) = &mut apply_condition.stacks {
                    *stacks *= factor;
                }
            }
            ApplyEffect::DealDamage(ability_dmg) => match ability_dmg {
                AbilityDamage::Fixed(n, damage_type) => *n *= factor,
                AbilityDamage::Dynamic(damage_range, damage_type) => {
                    damage_range.min *= factor;
                    damage_range.delta *= factor;
                }
            },
            ApplyEffect::LoseHealth(n, ..) => *n *= factor,
            ApplyEffect::GainHealth(n) => *n *= factor,
            ApplyEffect::GainStamina(n) => *n *= factor,
            ApplyEffect::GainMana(n) => *n *= factor,
            ApplyEffect::GainMovement(n) => *n *= factor,
            ApplyEffect::LoseCondition { .. } => todo!(),
            ApplyEffect::Pushed(n) => *n *= factor,
            ApplyEffect::Escape => {}
            ApplyEffect::EnterStance(..) => {}
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct OnAttackedReaction {
    pub id: OnAttackedReactionId,
    pub name: &'static str,
    pub granted_from: Option<&'static str>,
    pub description: &'static str,
    pub icon: IconId,
    pub cost: Cost,
    pub effect: OnAttackedReactionEffect,
    pub required_attack_type: Option<WeaponType>,
    pub used_hand: Option<HandType>,
    pub target: OnAttackedReactionTarget,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum OnAttackedReactionId {
    Parry,
    SideStep,
    Block,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct OnAttackedReactionEffect {
    pub bonus_armor: u32,
    pub damage_prevention: u32,
    pub thorns: u32,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum OnAttackedReactionTarget {
    OnlySelf,
    SelfOrAdjacentAlly,
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub struct OnHitReaction {
    pub name: &'static str,
    pub description: &'static str,
    pub icon: IconId,
    pub cost: Cost,
    pub effect: OnHitReactionEffect,
    pub required_attack_type: Option<WeaponType>,
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub enum OnHitReactionEffect {
    Rage,
    ShieldBash,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum AttackHitEffect {
    ApplyTarget(ApplyEffect),
    ApplySelf(ApplyEffect),
}

impl AttackHitEffect {
    pub fn apply_effect(&self) -> ApplyEffect {
        match self {
            AttackHitEffect::ApplyTarget(apply_effect) => *apply_effect,
            AttackHitEffect::ApplySelf(apply_effect) => *apply_effect,
        }
    }
}

#[derive(Debug, ConstDebug, Copy, Clone, PartialEq, Hash, Eq, Deserialize, Serialize)]
pub enum Condition {
    ChannelingAbility,
    NaturesBlessing,
    Protected,
    Dazed,
    Bleeding,
    Burning,
    Blinded,
    Raging,
    Distracted,
    Encumbered,
    NearDeath,
    Dead,
    Slowed,
    Hastened,
    Agony,
    Inspired,
    Rallied,
    Exposed,
    Hindered,
    ReaperApCooldown,
    OneQuickDash,
    OneFreeBlock,
    BloodRage,
    CriticalCharge,
    ThrillOfBattle,
    Adrenalin,
    ArcaneSurge,
    HealthPotionRecovering,
    Ferocity,
    EmpoweredAttack,
    Bloodlust,
    Wet,
    Poisoned,
    Treasure,
    HungeringBladeSouls,
    ArcaneBlessing,
    SpellFinesse,
    Frosty,
    Unstable,

    StanceFury,
    StanceBulwark,
    StanceAggressive,
    StanceContemplation,
    StanceBerserk,
    StanceWind,
    StanceAcrobat,
    PreparedBurningArrow,
}

impl Condition {
    pub fn name(&self) -> &'static str {
        use Condition::*;
        match self {
            NaturesBlessing => "Nature's blessing",
            Protected => "Protected",
            Dazed => "Dazed",
            Bleeding => "Bleeding",
            Burning => "Burning",
            Blinded => "Blinded",
            Raging => "Raging",
            Distracted => "Distracted",
            Encumbered => "Encumbered",
            NearDeath => "Near-death",
            Dead => "Dead",
            Slowed => "Slowed",
            Hastened => "Hastened",
            Agony => "Agony",
            Inspired => "Inspired",
            Rallied => "Rallied",
            Exposed => "Exposed",
            Hindered => "Hindered",
            ReaperApCooldown => "Reaper",
            OneQuickDash => "Quick Dash",
            OneFreeBlock => "Free Block",
            BloodRage => "Blood rage",
            CriticalCharge => "Critical charge",
            ThrillOfBattle => "Thrill of battle",
            Adrenalin => "Adrenalin",
            ArcaneSurge => "Arcane surge",
            HealthPotionRecovering => "Recovering",
            Ferocity => "Ferocity",
            EmpoweredAttack => "Empowered",
            Bloodlust => "Bloodlust",
            Wet => "Wet",
            Poisoned => "Poisoned",
            Treasure => "Treasure",
            HungeringBladeSouls => "Captured souls",
            ArcaneBlessing => "Arcane blessing",
            SpellFinesse => "Spell finesse",
            Frosty => "Frosty",
            Unstable => "Unstable",

            PreparedBurningArrow => "Burning arrow",

            ChannelingAbility => "Channeling",

            StanceFury => "Fury stance",
            StanceBulwark => "Bulwark stance",
            StanceAggressive => "Aggressive stance",
            StanceContemplation => "Contemplation stance",
            StanceBerserk => "Berserk stance",
            StanceWind => "Wind stance",
            StanceAcrobat => "Acrobatic stance",
        }
    }

    pub fn name_with_icon(&self) -> String {
        format!(
            "|<status>{:?}| |<keyword>{}|",
            self.status_id(),
            self.name(),
        )
    }

    pub const fn description(&self) -> &'static str {
        use Condition::*;
        match self {
            NaturesBlessing => formatc!(
                "You deal |<value>+{dmg_bonus}| |<sword>| attack damage.\nThe next time you would take damage, |<condition>{cond:?}| is consumed and the damage is negated.", 
                dmg_bonus=NATURES_BLESSING_ATK_DMG_BONUS,
                cond=Condition::NaturesBlessing
            ),
            Dazed => "|<value>-5| |<evasion>| Evasion.\n|<value>-5| |<mixed_dice>| modifier.",
            Blinded => "The miss chance of attacks and certain abilities is increased by |<value>25%|.\nAutomatically |<keyword>Flanked| when attacked.",
            Raging => "|<keyword>Advantage| on melee attacks (until end of turn).",
            Slowed => "|<value>-2| |<ap>| AP per turn.",
            Hastened => "|<value>+1| |<ap>| AP per turn.",
            Agony => formatc!("Whenever you lose health, lose |<value>{AGONY_DMG}| additional health."),
            Inspired => formatcp!(
                "|<value>+{INSPIRED_MOVE_BONUS}| |<boot>| move per turn.\n|<value>+{INSPIRED_STAMINA_BONUS}| |<stamina>| stamina per turn."
            ),
            Rallied => formatcp!(
                "|<value>+{RALLIED_ARMOR_BONUS}| |<shield>| armor.\n|<value>+{RALLIED_DMG_BONUS}| |<sword>| attack damage."
            ),
            Exposed => "|<value>-3| to all defenses (|<toughness>|<evasion>|<will>|).\n|<value>-50%| |<shield>| armor.",
            Hindered => "|<value>-50%| movement.",
            Protected => "Receives |<value>x| less |<sword>| damage from the next attack.",
            Bleeding => "|<trigger>End of turn:| lose |<value>x| health |<heart>|.\nHalved every turn.",
            Burning => "|<trigger>End of turn:| deals |<value>x| |<fire>|<keyword>fire damage|.\n|<value>50%| spreads to adjacent.",
            Distracted => "|<value>-6| |<evasion>| Evasion against the next attack.",
            Encumbered => "|<value>-x| |<evasion>| Evasion.\n|<value>-x| on |<mixed_dice>| |<stat>Attack/Spell|.",
            NearDeath => "|<value>-2| |<ap>| AP per turn.",
            Dead => "This character is dead.",
            ReaperApCooldown => "Can not gain more resources from |<keyword>Reaper| this turn.",
            OneQuickDash => "Your next |<keyword>Dash| costs |<value>0| |<ap>|, |<value>1| |<stamina>|.",
            OneFreeBlock => "Your next |<reaction>| |<keyword>Block| is free.",
            BloodRage => formatc!("|<value>+{BLOOD_RAGE_DMG_BONUS_PERC}%| damage (passive skill)."),
            CriticalCharge => "|<value>+3| |<blue_dice>| |<stat>Spell| (passive skill).",
            ThrillOfBattle => "|<value>+5| |<mixed_dice>| |<stat>Attack/Spell| (passive skill).",
            Adrenalin => "|<value>+1| |<ap>| AP per turn.",
            ArcaneSurge => "|<value>+x| |<blue_dice>| |<stat>Spell| per remaining turn.",
            HealthPotionRecovering => "|<trigger>End of turn:| heal |<value>3| |<heart>|.",
            Ferocity => "|<value>+x| attack damage.",
            EmpoweredAttack => "|<value>+x| attack damage on your next attack.",
            Bloodlust => "|<value>20%| more likely to score a |<keyword>critical hit| |<critical_hit>| when attacking.",
            Wet => formatc!(
                "Resistant: |<value>-{RESISTANT_DMG_PENALTY_PERC}%| |<fire>||<faded>fire dmg|.\n\
                |Vulnerable: |<value>+{VULNERABLE_DMG_BONUS_PERC}%| |<lightning>||<faded>lightning dmg|."
            ),
            Poisoned => "|<trigger>End of turn:| lose |<value>10%| of current health |<heart>|.",
            Treasure => "Holds |<value>x| gold coins. Drops |<value>1| when hit, or all remaining on death.",
            HungeringBladeSouls => "Can be |<enhancement>| unleashed to empower an attack.",
            ArcaneBlessing => "|<keyword>Advantage| on your next |<blue_dice>| |<stat>Spell| roll.",
            SpellFinesse => "After spending mana on a spell enhancement, regain |<value>1| |<mana>| mana.",
            Frosty =>  formatc!("|<value>-1| |<ap>| AP per turn.\nResistant: |<value>-{RESISTANT_DMG_PENALTY_PERC}%| |<fire>||<faded>fire dmg|."),
            Unstable => formatc!("Receives |<value>+{VULNERABLE_DMG_BONUS_PERC}%| damage from the next attack."),

            PreparedBurningArrow => formatc!("Your next attack will deal |<value>{PREPARED_BURNING_ARROW_DMG_AMOUNT}| |<fire>||<keyword>fire damage| in an area and set the ground on fire."),

            ChannelingAbility => "An ability will activate at the start of their next turn.",

            StanceFury => formatc!("When you take attack damage, gain |<value>1| |<stamina>| stamina and |<value>1| |<condition>{:?}|.", Condition::EmpoweredAttack),
            StanceBulwark => formatcp!("|<reaction>| |<keyword>Block| is free once per turn, and has unlimited uses.",),
            StanceAggressive => formatcp!(
                "|<enhancement>| |<keyword>Quick strike| is unlocked.\n|<keyword>Dash| costs less once per turn.", 
            ),
            StanceContemplation => formatcp!("Upon exiting this stance, gain |<value>{}| |<ap>| AP.", STANCE_CONTEMPLATION_AP_AMOUNT),
            StanceBerserk => formatc!(
                "When a character dies next to you, gain |<value>{STANCE_BERSERK_AP_AMOUNT}| |<ap>| AP \
                and |<value>{STANCE_BERSERK_MOVE_AMOUNT}| |<boot>| free movement", 
            ),
            StanceWind => "|<value>+25%| chance to dodge incoming attacks. When an adjacent enemy misses you, you may |<keyword>Opportunity attack|.",
            StanceAcrobat => formatcp!("After attacking, gain |<value>{}| |<boot>| free movement.\nYour movement no longer causes |<keyword>Opportunity attacks|.", STANCE_ACROBAT_MOVE_AMOUNT),
        }
    }

    pub const fn is_positive(&self) -> bool {
        use Condition::*;
        match self {
            NaturesBlessing => true,
            Protected => true,
            Dazed => false,
            Bleeding => false,
            Burning => false,
            Blinded => false,
            Raging => true,
            Distracted => false,
            Encumbered => false,
            NearDeath => false,
            Dead => false,
            Slowed => false,
            Hastened => true,
            Agony => false,
            Inspired => true,
            Rallied => true,
            Exposed => false,
            Hindered => false,
            ReaperApCooldown => false,
            OneQuickDash => true,
            OneFreeBlock => true,
            BloodRage => true,
            CriticalCharge => true,
            ThrillOfBattle => true,
            Adrenalin => true,
            ArcaneSurge => true,
            HealthPotionRecovering => true,
            Ferocity => true,
            EmpoweredAttack => true,
            Bloodlust => true,
            Wet => true,
            Poisoned => false,
            Treasure => true,
            HungeringBladeSouls => true,
            ArcaneBlessing => true,
            SpellFinesse => true,
            Frosty => false,
            Unstable => false,

            ChannelingAbility => true,

            PreparedBurningArrow => true,

            StanceFury | StanceBulwark | StanceAggressive | StanceContemplation | StanceBerserk
            | StanceWind | StanceAcrobat => true,
        }
    }

    const fn movement_speed_modifier(&self) -> Option<f32> {
        match self {
            Condition::Hindered => Some(-0.5),
            //Self::StanceBulwark => Some(-1.0),
            _ => None,
        }
    }

    const fn spell_modifier(&self, condition_state: &ConditionState) -> Option<i32> {
        match self {
            Self::Dazed => Some(-5),
            Self::CriticalCharge => Some(3),
            Self::ThrillOfBattle => Some(3),
            Self::ArcaneSurge => {
                let stacks = condition_state.stacks.unwrap() as i32;
                Some(stacks)
            }
            _ => None,
        }
    }

    const fn attack_modifier(&self) -> Option<i32> {
        match self {
            Self::Dazed => Some(-5),
            Self::ThrillOfBattle => Some(3),
            _ => None,
        }
    }

    const fn attack_dmg_bonus(&self, condition_state: &ConditionState) -> Option<u32> {
        match self {
            Self::EmpoweredAttack => Some(condition_state.stacks.unwrap()),
            Self::Ferocity => Some(condition_state.stacks.unwrap()),
            Self::NaturesBlessing => Some(NATURES_BLESSING_ATK_DMG_BONUS),
            Self::Rallied => Some(RALLIED_DMG_BONUS),
            _ => None,
        }
    }

    const fn attack_circle_effect(&self) -> Option<CircleEffect> {
        match self {
            Self::PreparedBurningArrow => Some(CircleEffect {
                radius: Range::Melee,
                area_effect: AreaEffect {
                    acquisition: TargetAcquisition::Any,
                    target_effect: AbilityTargetEffect::Spell(SpellTargetEffect {
                        damage: Some(AbilityDamage::Fixed(
                            PREPARED_BURNING_ARROW_DMG_AMOUNT,
                            DamageType::Fire,
                        )),
                        ..SpellTargetEffect::default()
                    }),
                    create_surface: Some(Surface::Fire),
                },
            }),
            _ => None,
        }
    }

    const fn defense_modifier(
        &self,
        defense_type: DefenseType,
        condition_state: &ConditionState,
    ) -> Option<i32> {
        match (self, defense_type) {
            (Self::Exposed, _) => Some(-(EXPOSED_DEFENSE_PENALTY as i32)),
            (Self::Distracted, DefenseType::Evasion) => Some(-(DISTRACTED_EVASION_PENALTY as i32)),
            (Self::Dazed, DefenseType::Evasion) => Some(-(DAZED_EVASION_PENALTY as i32)),
            (Self::Encumbered, DefenseType::Evasion) => {
                Some(-(condition_state.stacks.unwrap() as i32))
            }
            /*
            (Self::StanceBulwark, DefenseType::Toughness) => {
                Some(STANCE_BULWARK_TOUGHNESS_BONUS as i32)
            }
             */
            _ => None,
        }
    }

    const fn armor_modifier(&self) -> Option<ArmorModifier> {
        match self {
            Self::Exposed => Some(ArmorModifier::AddMult(-0.5)),
            Self::Rallied => Some(ArmorModifier::AddFlat(1)),
            _ => None,
        }
    }

    const fn ap_regen_modifier(&self) -> Option<i32> {
        match self {
            Self::Adrenalin => Some(1),
            Self::NearDeath => Some(-(NEAR_DEATH_AP_PENALTY as i32)),
            Self::Slowed => Some(-(SLOWED_AP_PENALTY as i32)),
            Self::Frosty => Some(-(FROSTY_AP_PENALTY as i32)),
            Self::Hastened => Some(HASTENED_AP_BONUS as i32),
            _ => None,
        }
    }

    const fn grants_other_condition_at_start_of_turn(&self) -> Option<Condition> {
        match self {
            Self::StanceAggressive => Some(Condition::OneQuickDash),
            _ => None,
        }
    }

    const fn grants_other_condition_at_end_of_turn(&self) -> Option<Condition> {
        match self {
            Self::StanceBulwark => Some(Condition::OneFreeBlock),
            _ => None,
        }
    }

    pub const fn has_cumulative_stacking(&self) -> bool {
        use Condition::*;
        matches!(
            self,
            Bleeding | Burning | ArcaneSurge | Ferocity | HungeringBladeSouls | EmpoweredAttack
        )
    }

    pub const fn status_id(&self) -> StatusId {
        use Condition::*;
        match self {
            NaturesBlessing => StatusId::NaturesBlessing,
            Protected => StatusId::Protected,
            Dazed => StatusId::Dazed,
            Bleeding => StatusId::Bleeding,
            Burning => StatusId::Burning,
            HealthPotionRecovering => StatusId::Healing,
            Hindered => StatusId::Hindered,
            Blinded => StatusId::Blinded,
            Exposed => StatusId::Exposed,
            Slowed => StatusId::Slowed,
            Hastened => StatusId::Hastened,
            Agony => StatusId::Agony,
            Inspired => StatusId::Inspired,
            // TODO unique icon?
            Rallied => StatusId::Inspired,
            NearDeath => StatusId::NearDeath,
            Dead => StatusId::Dead,
            CriticalCharge => StatusId::CriticalCharge,
            ReaperApCooldown => StatusId::ReaperApCooldown,
            BloodRage => StatusId::Rage,
            Raging => StatusId::Rage,
            Frosty => StatusId::Frost,
            Unstable => StatusId::Unstable,
            Ferocity => StatusId::Blade,
            EmpoweredAttack => StatusId::Blade,
            Bloodlust => StatusId::Bloodlust,
            Wet => StatusId::Wet,
            Poisoned => StatusId::Poisoned,
            Treasure => StatusId::Treasure,
            HungeringBladeSouls => StatusId::HungeringBladeSouls,
            ArcaneBlessing => StatusId::Advantage,
            SpellFinesse => StatusId::Mana,
            ArcaneSurge => StatusId::Advantage,
            OneQuickDash => StatusId::Boot,
            StanceFury => StatusId::Rage,
            StanceBulwark => StatusId::Protected,
            StanceAggressive => StatusId::Blade,
            StanceContemplation => StatusId::Mana,
            StanceBerserk => StatusId::Rage,
            StanceWind => StatusId::Frost,
            StanceAcrobat => StatusId::Hastened,

            PreparedBurningArrow => StatusId::Arrow,
            ChannelingAbility => StatusId::Cogwheel,

            _ => {
                if self.is_positive() {
                    StatusId::PlaceholderPositive
                } else {
                    StatusId::PlaceholderNegative
                }
            }
        }
    }

    pub fn foreach_related_keyword(&self, mut f: impl FnMut(Keyword)) {
        use Condition::*;
        match self {
            Blinded => f(Keyword::Flanked),
            ArcaneBlessing => f(Keyword::Advantage),
            Bloodlust => f(Keyword::Crit),

            StanceFury => f(Keyword::Cond(Condition::EmpoweredAttack, Some(1))),
            StanceAggressive => f(Keyword::AttackEnhancement(*quick_attack())),
            StanceWind => f(Keyword::OpportunityAttack { special: false }),
            StanceAcrobat => f(Keyword::OpportunityAttack { special: false }),

            _ => {}
        }
    }
}

enum ArmorModifier {
    AddFlat(u32),
    AddMult(f32),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Stance {
    Fury,
    Bulwark,
    Aggressive,
    Contemplation,
    Berserk,
    Wind,
    Acrobat,
}

impl Stance {
    pub const fn all() -> &'static [Stance] {
        use Stance::*;
        &[
            Fury,
            Bulwark,
            Aggressive,
            Contemplation,
            Berserk,
            Wind,
            Acrobat,
        ]
    }

    pub const fn condition(&self) -> Condition {
        use Stance::*;
        match self {
            Fury => Condition::StanceFury,
            Bulwark => Condition::StanceBulwark,
            Aggressive => Condition::StanceAggressive,
            Contemplation => Condition::StanceContemplation,
            Berserk => Condition::StanceBerserk,
            Wind => Condition::StanceWind,
            Acrobat => Condition::StanceAcrobat,
        }
    }

    pub const fn on_exit_self_effect(&self) -> Option<ApplyEffect> {
        match self {
            Stance::Contemplation => Some(ApplyEffect::GainActionPoints(
                STANCE_CONTEMPLATION_AP_AMOUNT,
            )),
            _ => None,
        }
    }
}

const STANCE_BERSERK_AP_AMOUNT: u32 = 2;
const STANCE_BERSERK_MOVE_AMOUNT: u32 = 3;
const STANCE_CONTEMPLATION_AP_AMOUNT: u32 = 2;
const STANCE_ACROBAT_MOVE_AMOUNT: u32 = 4;

const DISTRACTED_EVASION_PENALTY: u32 = 6;
const DAZED_EVASION_PENALTY: u32 = 5;
const EXPOSED_DEFENSE_PENALTY: u32 = 3;
const INSPIRED_STAMINA_BONUS: u32 = 1;
const INSPIRED_MOVE_BONUS: u32 = 3;
const RALLIED_DMG_BONUS: u32 = 1;
const RALLIED_ARMOR_BONUS: u32 = 1;
const SLOWED_AP_PENALTY: u32 = 2;
const NEAR_DEATH_AP_PENALTY: u32 = 2;
const FROSTY_AP_PENALTY: u32 = 1;
const HASTENED_AP_BONUS: u32 = 1;
const NATURES_BLESSING_ATK_DMG_BONUS: u32 = 2;
const AGONY_DMG: u32 = 2;
const BLOOD_RAGE_DMG_BONUS_PERC: u32 = 50;

const PREPARED_BURNING_ARROW_DMG_AMOUNT: u32 = 1;
const SHIELD_BEARER_BLOCK_AMOUNT: u32 = 2;

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub struct ConditionInfo {
    pub condition: Condition,
    pub name: &'static str,
    pub description: &'static str,
    pub is_positive: bool,
    pub stacks: Option<u32>,
    pub remaining_rounds: Option<u32>,
}

impl ConditionInfo {
    pub fn populated_description(&self) -> String {
        if let Some(stacks) = self.stacks {
            cond_description_with_populated_stacks(self.condition, stacks)
        } else {
            self.condition.description().to_string()
        }
    }
}

pub fn cond_description_with_populated_stacks(condition: Condition, stacks: u32) -> String {
    condition
        .description()
        .replace("|<value>-x|", &format!("|<value>-{stacks}|"))
        .replace("|<value>+x|", &format!("|<value>+{stacks}|"))
        .replace("|<value>x|", &format!("|<value>{stacks}|"))
}

#[derive(Debug, Clone, Default)]
struct ConditionState {
    stacks: Option<u32>,
    ends_at: Option<u32>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct ApplyCondition {
    pub condition: Condition,
    pub stacks: Option<u32>,
    pub duration_rounds: Option<u32>,
}

impl ApplyCondition {
    pub const fn of(condition: Condition) -> Self {
        Self {
            condition,
            stacks: None,
            duration_rounds: None,
        }
    }

    pub const fn stacks(condition: Condition, stacks: u32) -> Self {
        Self {
            condition,
            stacks: Some(stacks),
            duration_rounds: None,
        }
    }

    pub const fn rounds(condition: Condition, rounds: u32) -> Self {
        Self {
            condition,
            stacks: None,
            duration_rounds: Some(rounds),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Conditions {
    map: IndexMap<Condition, ConditionState>,
}

impl Conditions {
    pub fn remove(&mut self, condition: &Condition) -> bool {
        self.map.shift_remove(condition).is_some()
    }

    fn get(&self, condition: &Condition) -> Option<&ConditionState> {
        self.map.get(condition)
    }

    pub fn has(&self, condition: &Condition) -> bool {
        self.map.contains_key(condition)
    }

    pub fn add(&mut self, condition: Condition) {
        self.map.insert(
            condition,
            ConditionState {
                stacks: None,
                ends_at: None,
            },
        );
    }

    fn remove_expired(&mut self, game_time: u32) -> Vec<Condition> {
        let mut expired = vec![];
        self.map.retain(|condition, state| {
            let retain = state
                .ends_at
                .map(|ends_at| ends_at > game_time)
                .unwrap_or(true);

            if !retain {
                expired.push(*condition);
            }

            retain
        });

        expired
    }

    pub fn add_or_remove(&mut self, condition: Condition, add: bool) {
        if add {
            self.add(condition);
        } else {
            self.remove(&condition);
        }
    }

    pub fn get_stacks(&self, condition: &Condition) -> u32 {
        self.map
            .get(condition)
            .and_then(|state| state.stacks)
            .unwrap_or(0)
    }

    pub fn set_stacks(&mut self, condition: Condition, stacks: u32) {
        if stacks == 0 {
            self.map.shift_remove(&condition);
        } else if let Some(state) = self.map.get_mut(&condition) {
            *state.stacks.as_mut().unwrap() = stacks;
        } else {
            self.map.insert(
                condition,
                ConditionState {
                    stacks: Some(stacks),
                    ends_at: None,
                },
            );
        }
    }

    pub fn lose_stacks(&mut self, condition: &Condition, stacks: u32) -> bool {
        let current_stacks = self
            .map
            .get_mut(condition)
            .unwrap()
            .stacks
            .as_mut()
            .unwrap();
        *current_stacks = current_stacks.saturating_sub(stacks);
        if *current_stacks == 0 {
            self.map.shift_remove(condition);
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Attack {
        hand: HandType,
        enhancements: Vec<AttackEnhancement>,
        target: CharacterId,
    },
    UseAbility(UseAbility),
    Move {
        total_distance: f32,
        // Including start position, all the way to the destination
        positions: Vec<Position>,
        extra_cost: u32,
    },
    ChangeEquipment {
        from: EquipmentSlotRole,
        to: EquipmentSlotRole,
    },
}

impl Action {
    pub fn base_action(&self) -> BaseAction {
        match self {
            Action::Attack { hand, .. } => BaseAction::Attack(AttackAction {
                hand: *hand,
                action_point_cost: 0, //3,
            }),
            Action::UseAbility(use_ability) => BaseAction::UseAbility(use_ability.ability),
            Action::Move { .. } => BaseAction::Move,
            Action::ChangeEquipment { .. } => BaseAction::ChangeEquipment,
        }
    }

    pub fn character_target(&self) -> Option<CharacterId> {
        match self {
            Action::Attack { target, .. } => Some(*target),
            Action::UseAbility(UseAbility {
                target: ActionTarget::Character(ch_id, _pos),
                ..
            }) => Some(*ch_id),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub enum ActionTarget {
    Character(CharacterId, Option<Vec<Position>>),
    Position(Position),
    TargetLine {
        tl: TargetLine,
        kind: PointTargetKind,
    },
    None,
}

impl ActionTarget {
    pub fn unwrap_position(&self) -> Position {
        match self {
            Self::Position(pos) => *pos,
            _ => panic!(),
        }
    }

    pub fn character_target_id(&self) -> Option<CharacterId> {
        match self {
            Self::Character(target_id, ..) => Some(*target_id),
            _ => None,
        }
    }

    pub fn unwrap_character(&self) -> (&CharacterId, &Option<Vec<Position>>) {
        match self {
            Self::Character(ch_id, pos) => (ch_id, pos),
            unexpected => panic!("Not character target: {:?}", unexpected),
        }
    }

    pub fn unwrap_target_line(&self) -> &TargetLine {
        match self {
            Self::TargetLine { tl, .. } => tl,
            unexpected => panic!("Not projectile target: {:?}", unexpected),
        }
    }
}

#[derive(Copy, Clone, PartialEq)]

pub enum BaseAction {
    Attack(AttackAction),
    UseAbility(&'static Ability),
    Move,
    ChangeEquipment,
    UseConsumable,
}

impl fmt::Debug for BaseAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attack(_) => write!(f, "Attack"),
            Self::UseAbility(ability) => f.write_fmt(format_args!("UseAbility({:?})", ability.id)),
            Self::Move => write!(f, "Move"),
            Self::ChangeEquipment => write!(f, "ChangeEquipment"),
            Self::UseConsumable => write!(f, "UseConsumable"),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct AttackAction {
    pub hand: HandType,
    pub action_point_cost: u32,
}

impl AttackAction {
    pub fn cost(&self) -> Cost {
        Cost {
            ap: self.action_point_cost,
            stamina: 0,
            mana: 0,
        }
    }
}

impl BaseAction {
    pub fn cost(&self) -> Cost {
        match self {
            BaseAction::Attack(attack_action) => attack_action.cost(),
            BaseAction::UseAbility(ability) => ability.cost,
            BaseAction::Move => Cost::default(),
            BaseAction::ChangeEquipment => Cost {
                ap: 1,
                stamina: 0,
                mana: 0,
            },
            BaseAction::UseConsumable => Cost::default(),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum HandType {
    MainHand,
    OffHand,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum AbilityAnimation {
    MeleeAttack,
    ShieldAttack,
    RangedWeaponAttackLine,
    SpinAttack,
    CastSpell(SpellTravelAnimation),
    ConsumePotion,
    Dash,
    ThrowGrenade(Color),
    ThrowWeapon(Color),
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum SpellTravelAnimation {
    StraightProjectile {
        trailing_particles: Option<FlipbookId>,
    },
    GravitationalProjectile,

    Line {
        impact_time_ratio: f32,
    },
    Beam(BeamFxId),
    None,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct AbilityChargeFx {
    pub particle_shape: ParticleShape,
}

#[derive(Debug, PartialEq)]
pub struct AudioVisuals {
    pub animation_color: Color,
    pub charge_fx: Option<AbilityChargeFx>,
    pub animation: AbilityAnimation,
    pub speech: &'static str,
    pub initiate_sound: Option<SoundId>,
    pub resolve_sound: Option<SoundId>,
    pub character_target_effect: Option<FlipbookWithDuration>,
    pub circle_center_target_effect: Option<FlipbookWithDuration>,
    pub target_magic_sparks: Option<Color>,
    pub target_reaction: AbilityVisualReaction,
    pub wobble_circle: bool,
}

#[derive(Debug, PartialEq)]
pub struct FlipbookWithDuration {
    pub id: FlipbookId,
    pub duration: f32,
}

impl FlipbookWithDuration {
    pub const fn new(id: FlipbookId, duration: f32) -> Self {
        Self { id, duration }
    }
}

#[derive(Debug, PartialEq)]
pub enum AbilityVisualReaction {
    ReelBack,
    Dislike,
    Enjoy,
}

impl AudioVisuals {
    pub const fn default() -> Self {
        Self {
            animation_color: BLACK,
            animation: AbilityAnimation::CastSpell(SpellTravelAnimation::None),
            initiate_sound: None,
            resolve_sound: None,
            charge_fx: None,
            speech: "",
            character_target_effect: None,
            circle_center_target_effect: None,
            target_magic_sparks: None,
            target_reaction: AbilityVisualReaction::ReelBack,
            wobble_circle: false,
        }
    }
}

#[derive(Debug, Copy, Clone)]
pub struct Knockback {
    pub amount: u32,
    pub circle_pos: Option<Position>,
}

impl Knockback {
    pub fn with_no_pos(amount: u32) -> Self {
        Self {
            amount,
            circle_pos: None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Ability {
    pub id: AbilityId,
    pub name: &'static str,
    pub description: &'static str,
    pub icon: IconId,
    pub cost: Cost,
    pub once_per_turn: bool,
    pub requirement: Option<EquipmentRequirement>,
    pub forbidden_condition: Option<Condition>,
    pub channel_one_turn_before_cast: bool,

    pub roll: Option<RollInstruction>,
    pub target: AbilityTarget,
    pub possible_enhancements: &'static [&'static AbilityEnhancement],
    pub sub_abilities: &'static [&'static Ability],
    pub audio_visuals: AudioVisuals,
}

impl Ability {
    pub fn requires_melee_weapon(&self) -> bool {
        matches!(
            self.requirement,
            Some(EquipmentRequirement::Weapon(WeaponType::Melee))
        )
    }

    pub fn requires_ranged_weapon(&self) -> bool {
        matches!(
            self.requirement,
            Some(EquipmentRequirement::Weapon(WeaponType::Ranged))
        )
    }

    pub fn requires_shield(&self) -> bool {
        matches!(self.requirement, Some(EquipmentRequirement::Shield))
    }

    pub fn targets_single_enemy(&self) -> bool {
        matches!(self.target, AbilityTarget::Character { .. })
    }

    pub fn targets_single_character(&self) -> bool {
        matches!(self.target, AbilityTarget::Character { .. })
    }

    pub fn requires_target(&self) -> bool {
        // either a character target or a positional / directional target
        match self.target {
            AbilityTarget::Character { .. } => true,
            AbilityTarget::PositionCircle { .. } => true,
            AbilityTarget::Line { .. } => true,
            AbilityTarget::Movement { .. } => true,
            AbilityTarget::Projectile { .. } => true,
            AbilityTarget::None { .. } => false,
        }
    }

    pub fn knockback(&self, target: &ActionTarget) -> Option<Knockback> {
        match &self.target {
            AbilityTarget::Character { effect, .. } => effect
                .push_amount()
                .map(|amount| Knockback::with_no_pos(amount)),
            AbilityTarget::PositionCircle { circle_effect, .. } => {
                let circle_pos = match target {
                    ActionTarget::Position(pos) => Some(*pos),
                    _ => None,
                };
                circle_effect
                    .area_effect
                    .push_amount()
                    .map(|amount| Knockback { amount, circle_pos })
            }
            AbilityTarget::Projectile {
                impact_effect,
                impact_circle,
                ..
            } => {
                let circle_pos = match target {
                    ActionTarget::TargetLine { tl, .. } => Some(tl.destination),
                    _ => None,
                };
                if let Some(amount) = impact_effect.push_amount() {
                    Some(Knockback { amount, circle_pos })
                } else if let Some(circle) = impact_circle {
                    circle
                        .area_effect
                        .push_amount()
                        .map(|amount| Knockback { amount, circle_pos })
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn target_defense(&self) -> Option<DefenseType> {
        match &self.target {
            AbilityTarget::Character { effect, .. } => effect.defense_type(),
            AbilityTarget::PositionCircle { circle_effect, .. } => {
                circle_effect.area_effect.target_effect.defense_type()
            }
            AbilityTarget::Line { range, area_effect } => area_effect.target_effect.defense_type(),
            AbilityTarget::Movement { .. } => None,
            AbilityTarget::None {
                self_circle: self_area,
                ..
            } => self_area
                .as_ref()
                .and_then(|a| a.area_effect.target_effect.defense_type()),
            AbilityTarget::Projectile { impact_effect, .. } => impact_effect.defense_type(),
        }
    }

    pub fn main_damage_type(&self) -> Option<DamageType> {
        let effect: &AbilityTargetEffect = match &self.target {
            AbilityTarget::Character { effect, .. } => Some(effect),
            AbilityTarget::PositionCircle { circle_effect, .. } => {
                Some(&circle_effect.area_effect.target_effect)
            }
            AbilityTarget::Line { area_effect, .. } => Some(&area_effect.target_effect),
            AbilityTarget::Movement { .. } => None,
            AbilityTarget::None { self_circle, .. } => match self_circle {
                Some(circle_effect) => Some(&circle_effect.area_effect.target_effect),
                None => None,
            },
            AbilityTarget::Projectile { impact_effect, .. } => Some(impact_effect),
        }?;

        match effect {
            AbilityTargetEffect::Spell(spell_negative_effect) => {
                spell_negative_effect.damage.map(|d| d.damage_type())
            }
            AbilityTargetEffect::PerformAttack(..) => Some(DamageType::Regular),
        }
    }

    pub const fn default() -> Self {
        Self {
            id: AbilityId::Undefined,
            name: "",
            description: "",
            icon: IconId::Undefined,
            cost: Cost::default(),
            once_per_turn: false,
            requirement: None,
            forbidden_condition: None,
            channel_one_turn_before_cast: false,
            roll: None,
            target: AbilityTarget::None {
                self_effect: None,
                self_circle: None,
                environment_effect: None,
            },
            possible_enhancements: &[],
            sub_abilities: &[],
            audio_visuals: AudioVisuals::default(),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum EquipmentRequirement {
    Weapon(WeaponType),
    Shield,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum AbilityId {
    Undefined,
    Tackle,
    ShieldBash,
    ChangeStance,
    SweepAttack,
    LungeAttack,
    Brace,
    Scream,
    ShackledMind,
    MindBlast,
    InflictWounds,
    Dash,
    Spikes,
    PiercingShot,
    Bless,
    HealingNova,
    SelfHeal,
    HealingRain,
    Inspire,
    Haste,
    Fireball,
    FireBolt,
    IceBolt,
    LightningBolt,
    SearingLight,
    Execute,
    Earthquake,

    Arrow,
    Grenade,
    Shiv,
    ManaPotion,
    HealthPotion,
    AdrenalinPotion,
    EnergyPotion,
    ArcanePotion,

    Kill,
    KillSelf,
    ManaTest,
    SpikeTest,

    EnemyRally,
    EnemyBurningArrow,
    EnemySlashingAttack,
    EnemyEscape,
    HuldraHeal,
    HuldraInfect,
    HuldraInflictHorrors,
    DraugClaw,
    DraugHaunt,
    SpiderBite,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum WeaponType {
    Melee,
    Ranged,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct SpellTargetEffect {
    pub defense_type: Option<DefenseType>,
    // TODO remove and handle as on_hit ApplyEffect::DealDamage?
    pub damage: Option<AbilityDamage>,
    pub on_hit: &'static [ApplyEffect],
}

impl SpellTargetEffect {
    pub const fn default() -> Self {
        Self {
            defense_type: None,
            damage: None,
            on_hit: &[],
        }
    }

    pub const fn uncontested_on_hit(on_hit: &'static [ApplyEffect]) -> Self {
        Self {
            defense_type: None,
            damage: None,
            on_hit,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub enum AbilityTargetEffect {
    Spell(SpellTargetEffect),
    PerformAttack(AbilityAttackEffect),
}

impl AbilityTargetEffect {
    pub fn push_amount(&self) -> Option<u32> {
        if let AbilityTargetEffect::Spell(sne) = self {
            for effect in sne.on_hit.iter() {
                if let ApplyEffect::Pushed(amount) = effect {
                    return Some(*amount);
                }
            }
        }
        None
    }

    pub fn defense_type(&self) -> Option<DefenseType> {
        match self {
            AbilityTargetEffect::Spell(effect) => effect.defense_type,
            AbilityTargetEffect::PerformAttack(..) => Some(DefenseType::Evasion),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub struct AbilityAttackEffect {
    pub override_weapon_damage: Option<u32>,
    pub damage_delta: i32,
    pub bonus_advantage: u32,
    pub damage_penalty_per_consecutive_target: u32,
    pub on_hit: Option<ApplyEffect>,
    pub on_kill_apply_self: Option<ApplyEffect>,
}

impl AbilityAttackEffect {
    pub const fn default() -> Self {
        Self {
            override_weapon_damage: None,
            damage_delta: 0,
            bonus_advantage: 0,
            damage_penalty_per_consecutive_target: 0,
            on_hit: None,
            on_kill_apply_self: None,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DamageType {
    Regular,
    Fire,
    Lightning,
}

impl DamageType {
    pub fn font_icon(&self) -> &'static str {
        match self {
            DamageType::Regular => "<sword>",
            DamageType::Fire => "<fire>",
            DamageType::Lightning => "<lightning>",
        }
    }

    pub fn dmg_str(&self) -> &'static str {
        match self {
            DamageType::Regular => "|<sword>| damage",
            DamageType::Fire => "|<fire>|<keyword>fire damage|",
            DamageType::Lightning => "|<lightning>|<keyword>lightning| damage",
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum AbilityDamage {
    Fixed(u32, DamageType),
    Dynamic(DamageRange, DamageType),
}

impl AbilityDamage {
    pub fn damage_type(&self) -> DamageType {
        match self {
            AbilityDamage::Fixed(_, damage_type) => *damage_type,
            AbilityDamage::Dynamic(_, damage_type) => *damage_type,
        }
    }

    fn min(&self) -> u32 {
        match self {
            AbilityDamage::Fixed(n, _damage_type) => *n,
            AbilityDamage::Dynamic(damage_range, _damage_type) => damage_range.min,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AbilityTarget {
    Character {
        acquisition: TargetAcquisition,
        reach: AbilityReach,
        effect: AbilityTargetEffect,
        circle_effect: Option<CircleEffect>,
        environment_effect: Option<EnvironmentEffect>,
    },

    PositionCircle {
        range: Range,
        circle_effect: CircleEffect,
    },

    Projectile {
        range: Range,
        impact_effect: AbilityTargetEffect,
        impact_circle: Option<CircleEffect>,
    },

    Line {
        range: Range,
        area_effect: AreaEffect,
    },

    Movement {
        range: Range,
    },

    None {
        self_effect: Option<AbilityTargetEffect>,
        self_circle: Option<CircleEffect>,
        environment_effect: Option<EnvironmentEffect>,
    },
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub enum EnvironmentEffect {
    ConvertSurface(Surface, Surface),
    CreateSurface(Surface, AreaShape),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapedEffect {
    shape: AreaShape,
    area_effect: AreaEffect,
}

impl ShapedEffect {
    fn from_circle_effect(circle_effect: CircleEffect) -> Self {
        Self {
            shape: AreaShape::Circle(circle_effect.radius),
            area_effect: circle_effect.area_effect,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CircleEffect {
    pub radius: Range,
    pub area_effect: AreaEffect,
}

impl CircleEffect {
    pub const fn new(
        radius: Range,
        acquisition: TargetAcquisition,
        target_effect: AbilityTargetEffect,
        create_surface: Option<Surface>,
    ) -> Self {
        Self {
            radius,
            area_effect: AreaEffect {
                acquisition,
                target_effect,
                create_surface,
            },
        }
    }

    fn acquisition(&self) -> TargetAcquisition {
        self.area_effect.acquisition
    }

    pub fn defense_type(&self) -> Option<DefenseType> {
        self.area_effect.target_effect.defense_type()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AreaEffect {
    pub acquisition: TargetAcquisition,
    pub target_effect: AbilityTargetEffect,
    pub create_surface: Option<Surface>,
}

impl AreaEffect {
    pub fn push_amount(&self) -> Option<u32> {
        self.target_effect.push_amount()
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub enum AreaShape {
    Circle(Range),
    Line,
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub enum AcquisitionArea {
    TargetLine(TargetLine),
    Circle(ConcreteCircle),
}

impl AcquisitionArea {
    fn shape(&self) -> AreaShape {
        match self {
            AcquisitionArea::TargetLine(..) => AreaShape::Line,
            AcquisitionArea::Circle(concrete_circle) => AreaShape::Circle(concrete_circle.radius),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum TargetAcquisition {
    Enemies,
    Allies,
    Any,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum AbilityReach {
    Range(Range),
    MoveIntoMelee(Range),
}

impl AbilityTarget {
    pub fn single_target(&self) -> bool {
        matches!(self, AbilityTarget::Character { .. })
    }

    fn base_range(&self) -> Option<Range> {
        match self {
            AbilityTarget::Character { reach, .. } => match reach {
                AbilityReach::Range(range) => Some(*range),
                AbilityReach::MoveIntoMelee(range) => Some(*range),
            },
            AbilityTarget::PositionCircle { range, .. } => Some(*range),
            AbilityTarget::Line { range, .. } => Some(*range),
            AbilityTarget::Movement { range } => Some(*range),
            AbilityTarget::None { .. } => None,
            AbilityTarget::Projectile { range, .. } => Some(*range),
        }
    }

    fn base_radius(&self) -> Option<Range> {
        match self {
            AbilityTarget::None { self_circle, .. } => self_circle
                .as_ref()
                .and_then(|circle_effect| Some(circle_effect.radius)),
            _ => None,
        }
    }

    pub fn radius(&self, enhancements: &[&AbilityEnhancement]) -> Option<Range> {
        self.base_radius().map(|mut range| {
            for enhancement in enhancements {
                if let Some(e) = enhancement.spell_effect {
                    if e.increased_radius_tenths > 0 {
                        range = range.plus_tenths(e.increased_radius_tenths);
                    }
                }
            }
            range
        })
    }

    pub fn range(&self, enhancements: &[&AbilityEnhancement]) -> Option<Range> {
        self.base_range().map(|mut range| {
            for enhancement in enhancements {
                if let Some(e) = enhancement.spell_effect {
                    if e.increased_range_tenths > 0 {
                        range = range.plus_tenths(e.increased_range_tenths);
                    }
                }
            }
            range
        })
    }

    pub fn acquisition(&self) -> Option<TargetAcquisition> {
        match self {
            AbilityTarget::Character { acquisition, .. } => Some(*acquisition),
            AbilityTarget::PositionCircle { circle_effect, .. } => {
                Some(circle_effect.acquisition())
            }
            AbilityTarget::Line { area_effect, .. } => Some(area_effect.acquisition),
            AbilityTarget::Movement { .. } => None,
            AbilityTarget::None { self_circle, .. } => {
                self_circle.as_ref().map(|c| c.acquisition())
            }
            AbilityTarget::Projectile { impact_circle, .. } => {
                impact_circle.as_ref().map(|c| c.acquisition())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedAttackRoll {
    pub calc: ActionCalculation,
    pub result: RollResult,
}

pub struct SimulationInput<'a> {
    pub predetermined_roll: Option<RollResult>,
    pub pathfind_grid: &'a PathfindGrid,
}

fn roll_for_attack(
    attacker: &Character,
    defender: &Character,
    enhancements: &[NamedAttackEffect],
    ability_roll_advantage: i32,
    roll_input: &SimulationInput,
) -> PreparedAttackRoll {
    let custom_advantage = if ability_roll_advantage != 0 {
        Some(("Ability", ability_roll_advantage))
    } else {
        None
    };

    let calc = calculate_action(
        attacker,
        defender,
        ActorRollAttribute::Attack,
        Some(DefenseType::Evasion),
        &[],
        enhancements,
        custom_advantage,
        Some(DamageType::Regular),
        roll_input.pathfind_grid,
    );

    let (_reasons, advantage) = calc.advantage();

    let roll = roll_input.predetermined_roll.unwrap_or_else(|| {
        RollResult::new(roll_d20_with_advantage(advantage), rand::rng().random())
    });

    PreparedAttackRoll { calc, result: roll }
}

// TODO Merge SpellEnhancement and AttackEnhancement? (There may be AttackEnhancements that should also be
// usable for attack abilities (like Lunge attack / Sweeping attack))

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct AttackEnhancement {
    pub name: &'static str,
    pub description: &'static str,
    pub icon: IconId,
    pub cost: Cost,
    pub weapon_requirement: Option<WeaponType>,
    pub condition_requirement: Option<Condition>,
    pub effect: AttackEnhancementEffect,
}

impl AttackEnhancement {
    // the version from the Default trait is not const
    pub const fn default() -> Self {
        Self {
            name: "<placeholder>",
            description: "",
            icon: IconId::Equip,
            cost: Cost::default(),
            weapon_requirement: None,
            condition_requirement: None,
            effect: AttackEnhancementEffect::default(),
        }
    }

    pub fn named_effect(&self) -> NamedAttackEffect {
        NamedAttackEffect {
            name: self.name,
            effect: &self.effect,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub struct DashMoveThroughOthers {
    pub apply_on_collision: &'static [ApplyEffect],
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub struct AbilityEnhancement {
    pub name: &'static str,
    pub description: &'static str,
    pub icon: IconId,
    pub cost: Cost,

    pub spell_effect: Option<SpellEnhancementEffect>,
    pub attack_effect: Option<AttackEnhancementEffect>,

    pub apply_on_self: &'static [ApplyEffect],
    pub apply_on_self_per_area_target_hit: &'static [ApplyEffect],

    pub improved_dash: Option<DashMoveThroughOthers>,
}

impl AbilityEnhancement {
    pub fn named_attack_effect(&self) -> Option<NamedAttackEffect> {
        self.attack_effect
            .as_ref()
            .map(|attack_effect| NamedAttackEffect {
                name: self.name,
                effect: &attack_effect,
            })
    }

    pub const fn default() -> Self {
        Self {
            name: "<placeholder>",
            description: "",
            icon: IconId::Equip,
            cost: Cost::default(),
            spell_effect: None,
            attack_effect: None,
            apply_on_self: &[],
            apply_on_self_per_area_target_hit: &[],
            improved_dash: None,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct Fraction {
    pub num: u32,
    pub den: u32,
}

impl Fraction {
    pub const fn new(num: u32, den: u32) -> Self {
        Self { num, den }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct NamedAttackEffect<'a> {
    name: &'static str,
    effect: &'a AttackEnhancementEffect,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct AttackEnhancementEffect {
    pub roll_modifier: i32,
    pub roll_advantage: i32,
    pub bonus_damage: u32,
    pub bonus_damage_per_self_condition: Option<(Condition, u32)>,
    pub action_point_discount: u32,
    pub inflict_x_condition_per_damage: Option<(Fraction, Condition)>,
    pub armor_penetration: u32,
    pub range_bonus: u32,

    // TODO Actually handle this
    pub on_self: Option<ApplyEffect>,

    // Gets activated if the attack deals damage
    pub on_damage_effect: Option<AttackEnhancementOnHitEffect>,

    // Gets applied on the target regardless if the attack hits
    pub on_target: Option<ApplyEffect>,

    pub on_kill_apply_self: Option<ApplyEffect>,

    pub consume_equipped_arrow: bool,

    pub visual_effect: Option<FlipbookId>,
}

impl AttackEnhancementEffect {
    // the impl from #[derive(Default)] is not const
    pub const fn default() -> Self {
        Self {
            action_point_discount: 0,
            bonus_damage: 0,
            bonus_damage_per_self_condition: None,
            roll_advantage: 0,
            on_damage_effect: None,
            roll_modifier: 0,
            inflict_x_condition_per_damage: None,
            armor_penetration: 0,
            range_bonus: 0,
            on_self: None,
            on_target: None,
            on_kill_apply_self: None,
            consume_equipped_arrow: false,
            visual_effect: None,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub enum AbilityEnhancementEffect {
    Spell(SpellEnhancementEffect),
    Attack(AttackEnhancementEffect),
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub struct SpellEnhancementEffect {
    pub roll_bonus: u32,
    pub bonus_advantage: u32,
    pub bonus_target_damage: u32,
    pub bonus_area_damage: u32,
    pub cast_twice: bool,
    pub target_on_hit: &'static [ApplyEffect],
    pub area_on_hit: &'static [ApplyEffect],
    pub area_create_surface: Option<Surface>,
    pub increased_range_tenths: u32,
    pub increased_radius_tenths: u32,
}

impl SpellEnhancementEffect {
    // the impl from #[derive(Default)] is not const
    pub const fn default() -> Self {
        Self {
            roll_bonus: 0,
            bonus_advantage: 0,
            bonus_target_damage: 0,
            bonus_area_damage: 0,
            cast_twice: false,
            target_on_hit: &[],
            area_on_hit: &[],
            area_create_surface: None,
            increased_range_tenths: 0,
            increased_radius_tenths: 0,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum AttackEnhancementOnHitEffect {
    RegainActionPoint,
    //Target(Option<DefenseType>, ApplyEffect),
    SpellTarget(SpellTargetEffect),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DefenseType {
    Will,
    Evasion,
    Toughness,
}

impl DefenseType {
    pub fn text_with_icon(&self) -> &'static str {
        match self {
            DefenseType::Will => "|<will>| Will",
            DefenseType::Evasion => "|<evasion>| Evasion",
            DefenseType::Toughness => "|<toughness>|Toughness",
        }
    }
}

#[derive(Debug, Copy, Clone, Default, PartialEq)]
pub struct Hand {
    weapon: Option<Weapon>,
    shield: Option<Shield>,
}

impl Hand {
    fn is_empty(&self) -> bool {
        self.weapon.is_none() && self.shield.is_none()
    }

    fn with_weapon(weapon: Weapon) -> Self {
        Self {
            weapon: Some(weapon),
            shield: None,
        }
    }

    fn with_shield(shield: Shield) -> Self {
        Self {
            weapon: None,
            shield: Some(shield),
        }
    }
}

pub type CharacterId = u32;

#[derive(Debug, Clone)]
pub struct Attributes {
    pub strength: Cell<u32>,
    pub agility: Cell<u32>,
    pub intellect: Cell<u32>,
    pub spirit: Cell<u32>,
}

impl Attributes {
    pub fn new(str: u32, agi: u32, intel: u32, spi: u32) -> Self {
        Self {
            strength: Cell::new(str),
            agility: Cell::new(agi),
            intellect: Cell::new(intel),
            spirit: Cell::new(spi),
        }
    }

    fn move_speed(&self) -> f32 {
        self.agility.get() as f32 * 0.5
        //6.0 + self.agility.get() as f32 * 0.5
    }

    fn max_health(&self) -> u32 {
        17 + self.strength.get() * 2
    }

    fn max_mana(&self) -> u32 {
        (self.spirit.get() * 2).saturating_sub(3)
    }

    fn max_stamina(&self) -> u32 {
        (self.strength.get() + self.agility.get()).saturating_sub(1)
    }

    fn capacity(&self) -> u32 {
        self.strength.get() * 2
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum PlayerId {
    Bob,
    Alice,
    Clara,
}

#[derive(Debug, Clone)]
pub enum CharacterKind {
    Player(Rc<Party>, PlayerId),
    Bot(Box<Bot>),
}

#[derive(Debug, Clone)]
pub struct Bot {
    pub behaviour: BotBehaviour,
    pub base_movement: f32,
}

impl CharacterKind {
    pub fn unwrap_bot_behaviour(&self) -> &BotBehaviour {
        match self {
            CharacterKind::Player(..) => panic!(),
            CharacterKind::Bot(bot) => &bot.behaviour,
        }
    }

    pub fn unwrap_party(&self) -> &Party {
        match self {
            CharacterKind::Player(party, _player_id) => party,
            CharacterKind::Bot(..) => panic!(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Party {
    pub money: Cell<u32>,
    pub stash: [Cell<Option<EquipmentEntry>>; 6],
}

impl Party {
    pub fn spend_money(&self, amount: u32) {
        self.money
            .set(self.money.get().checked_sub(amount).unwrap());
    }

    pub fn gain_money(&self, amount: u32) {
        self.money.set(self.money.get() + amount);
    }
}

#[derive(Copy, Clone)]
pub enum TargetPoint<'a> {
    Char(&'a Character),
    Pos(Position),
}

impl<'a> TargetPoint<'a> {
    pub fn pos(&self) -> Position {
        match self {
            TargetPoint::Char(character) => character.pos(),
            TargetPoint::Pos(pos) => *pos,
        }
    }
}

#[derive(Copy, Debug, Clone)]
pub enum CharacterFacing {
    East,
    West,
}

impl CharacterFacing {
    pub fn of(char_pos: Position, facing_toward: Position) -> Self {
        if facing_toward.0 > char_pos.0 {
            Self::East
        } else {
            Self::West
        }
    }

    pub fn is_east(&self) -> bool {
        matches!(self, CharacterFacing::East)
    }
}

#[derive(Copy, Clone, Debug)]
pub enum PushVector {
    X(i32),
    Y(i32),
}

impl PushVector {
    pub fn xy(&self) -> (i32, i32) {
        match self {
            PushVector::X(x) => (*x, 0),
            PushVector::Y(y) => (0, *y),
        }
    }

    fn is_zero(&self) -> bool {
        self.xy() == (0, 0)
    }

    fn distance(&self) -> u32 {
        let (x, y) = self.xy();
        (x.abs() + y.abs()) as u32
    }

    fn zero() -> Self {
        Self::X(0)
    }

    pub fn decrement(&mut self, n: u32) {
        match self {
            PushVector::X(x) => {
                if *x < 0 {
                    *x = (*x + n as i32).min(0)
                } else if *x > 0 {
                    *x = (*x - n as i32).max(0)
                }
            }
            PushVector::Y(y) => {
                if *y < 0 {
                    *y = (*y + n as i32).min(0)
                } else if *y > 0 {
                    *y = (*y - n as i32).max(0)
                }
            }
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub enum SpriteVariant {
    Idle,
    PreparingSpell,
    ShootingSpell,
}

#[derive(Debug, Copy, Clone, Default, PartialEq)]
pub struct EquippedInHands {
    pub main_hand_weapon: Option<Weapon>,
    pub off_hand_shield: bool,
}

#[derive(Debug, Clone)]
pub struct ChanneledAbility {
    pub use_ability: UseAbility,
    pub countdown: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UseAbility {
    pub ability: &'static Ability,
    pub enhancements: Vec<&'static AbilityEnhancement>,
    pub target: ActionTarget,
    pub equipment_index_to_consume: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
struct DeferredEffect {
    label: Cow<'static, str>,
    wait_until_after_death_animations: bool,
    effect: ApplyEffect,
}

#[derive(Clone)]
pub struct Character {
    id: Cell<Option<CharacterId>>,
    index_in_round: Cell<Option<u32>>,
    current_game_time: Cell<u32>,
    round_length: Cell<Option<u32>>,
    pub is_part_of_active_group: Cell<bool>,
    pub has_taken_a_turn_this_round: Cell<bool>,
    pub has_used_main_hand_reaction_this_round: Cell<bool>,
    pub has_used_off_hand_reaction_this_round: Cell<bool>,

    pub name: String,
    pub portrait: PortraitId,

    pub hurt_sound: SoundId,
    pub sprite: CharacterSpriteId,
    pub kind: CharacterKind,
    pub position: Cell<Position>,
    pub base_attributes: Attributes,
    pub health: NumberedResource,
    pub mana: NumberedResource,
    pub enabled_quick_actions: Cell<bool>,

    // How many cells you can for free per turn
    pub base_free_movement: Cell<f32>,
    // How many more cells can you move free of cost, this turn
    pub remaining_movement: Cell<f32>,

    pub capacity: Cell<u32>,
    pub inventory: [Cell<Option<EquipmentEntry>>; 6],
    pub armor_piece: Cell<Option<ArmorPiece>>,
    main_hand: Cell<Hand>,
    off_hand: Cell<Hand>,
    pub arrows: Cell<Option<ArrowStack>>,
    pub trinket: Cell<Option<Trinket>>,
    pub conditions: RefCell<Conditions>,
    pub action_points: NumberedResource,
    pub stamina: NumberedResource,
    pub known_attack_enhancements: RefCell<Vec<AttackEnhancement>>,
    pub known_actions: RefCell<Vec<BaseAction>>,
    pub known_attacked_reactions: RefCell<Vec<OnAttackedReaction>>,
    pub known_on_hit_reactions: RefCell<Vec<OnHitReaction>>,
    known_ability_enhancements: RefCell<Vec<&'static AbilityEnhancement>>,
    pub known_passive_skills: RefCell<Vec<PassiveSkill>>,
    abilities_on_cooldown: RefCell<HashSet<AbilityId>>,

    // TODO: simplify - remove is_engaged_by and only rely on each character to track who it's engaging instead?
    // Too errorprone and cumbersome to track both directions. Most likely not worth the micro-optimization
    pub is_engaged_by: RefCell<HashMap<CharacterId, Rc<Character>>>,
    pub engagement_target: Cell<Option<CharacterId>>,

    changed_equipment_listeners: RefCell<Vec<Weak<ChangedEquipmentSignal>>>,
    changed_conditions_listeners: RefCell<Vec<Weak<Cell<bool>>>>,
    recently_received_damage_types: RefCell<HashSet<DamageType>>,
    recently_exited_stances: RefCell<Vec<Stance>>,
    deferred_effects: RefCell<Vec<DeferredEffect>>,

    pub channeled_ability: RefCell<Option<ChanneledAbility>>,

    pub facing: Cell<CharacterFacing>,
    push_vector: Cell<Option<PushVector>>,
    pub has_escaped_from_battle: Cell<bool>,

    pub cheat_ignore_costs: Cell<bool>,
}

impl fmt::Debug for Character {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_struct("Character")
            .field("name", &self.name)
            .field("ap", &self.action_points.current.get())
            .field("sta", &self.stamina.current.get())
            .field("mana", &self.mana.current.get())
            .field("channeling", &self.channeled_ability.borrow().is_some())
            .finish()
    }
}

impl Character {
    pub fn new(
        kind: CharacterKind,
        name: impl Into<String>,
        hurt_sound: SoundId,
        portrait: PortraitId,
        sprite: CharacterSpriteId,
        base_attributes: Attributes,
        position: Position,
    ) -> Self {
        let max_health = base_attributes.max_health();
        let max_mana = base_attributes.max_mana();

        let move_speed = if let CharacterKind::Bot(bot) = &kind {
            //bot.base_movement
            // TODO
            0.0
        } else {
            base_attributes.move_speed()
        };

        let max_stamina = base_attributes.max_stamina();
        let capacity = base_attributes.capacity();
        let action_points = NumberedResource::new("ap", MAX_ACTION_POINTS);
        Self {
            id: Cell::new(None),
            index_in_round: Cell::new(None),
            round_length: Cell::new(None),
            has_taken_a_turn_this_round: Cell::new(false),
            has_used_main_hand_reaction_this_round: Cell::new(false),
            has_used_off_hand_reaction_this_round: Cell::new(false),
            is_part_of_active_group: Cell::new(false),
            portrait,
            hurt_sound,
            sprite,
            kind,
            position: Cell::new(position),
            name: name.into(),
            base_attributes,
            health: NumberedResource::new("health", max_health),
            mana: NumberedResource::new("mana", max_mana),
            enabled_quick_actions: Cell::new(false),
            base_free_movement: Cell::new(move_speed),
            remaining_movement: Cell::new(0.0),
            capacity: Cell::new(capacity),
            inventory: Default::default(),
            armor_piece: Default::default(),
            main_hand: Default::default(),
            off_hand: Default::default(),
            arrows: Default::default(),
            trinket: Default::default(),
            conditions: Default::default(),
            current_game_time: Default::default(),
            action_points,
            stamina: NumberedResource::new("stamina", max_stamina),
            known_attack_enhancements: Default::default(),
            known_actions: RefCell::new(vec![
                BaseAction::Move,
                BaseAction::Attack(AttackAction {
                    hand: HandType::MainHand,
                    // the action point cost is populated (later) by the equipped weapon
                    action_point_cost: 0,
                }),
                BaseAction::ChangeEquipment,
                BaseAction::UseConsumable,
            ]),
            known_attacked_reactions: Default::default(),
            known_on_hit_reactions: Default::default(),
            known_ability_enhancements: Default::default(),
            known_passive_skills: Default::default(),
            abilities_on_cooldown: Default::default(),
            is_engaged_by: Default::default(),
            engagement_target: Default::default(),
            changed_equipment_listeners: Default::default(),
            changed_conditions_listeners: Default::default(),
            recently_received_damage_types: Default::default(),
            recently_exited_stances: Default::default(),
            deferred_effects: Default::default(),
            channeled_ability: Default::default(),
            facing: Cell::new(CharacterFacing::West),
            push_vector: Cell::new(None),
            has_escaped_from_battle: Cell::new(false),
            cheat_ignore_costs: Cell::new(false),
        }
    }

    fn maybe_set_ability_cooldown(&self, ability: &Ability) {
        let mut abilities_on_cd = self.abilities_on_cooldown.borrow_mut();
        assert!(!abilities_on_cd.contains(&ability.id));
        if ability.once_per_turn {
            //println!("Setting on cooldown: {:?}", ability.id);
            abilities_on_cd.insert(ability.id);
        }
    }

    pub fn is_channeling_ability(&self) -> bool {
        self.channeled_ability.borrow().is_some()
    }

    fn take_ready_channeled(&self) -> Option<UseAbility> {
        if let Some(channeled) = self.channeled_ability.take() {
            if channeled.countdown == 0 {
                return Some(channeled.use_ability);
            } else {
                // Not ready yet => put it back
                *self.channeled_ability.borrow_mut() = Some(channeled);
            }
        }
        None
    }

    pub fn equipped_in_hands(&self) -> EquippedInHands {
        let main_hand_weapon = self.weapon(HandType::MainHand);
        let off_hand_shield = self.shield().is_some();
        EquippedInHands {
            main_hand_weapon,
            off_hand_shield,
        }
    }

    fn defer_effect(&self, label: impl Into<Cow<'static, str>>, effect: ApplyEffect) {
        //dbg!(&self.name, effect);
        self.deferred_effects.borrow_mut().push(DeferredEffect {
            label: label.into(),
            wait_until_after_death_animations: false,
            effect,
        });
    }

    fn defer_effect_until_after_death_animations(
        &self,
        label: impl Into<Cow<'static, str>>,
        effect: ApplyEffect,
    ) {
        self.deferred_effects.borrow_mut().push(DeferredEffect {
            label: label.into(),
            wait_until_after_death_animations: true,
            effect,
        });
    }

    pub fn is_being_pushed(&self) -> bool {
        self.push_vector.get().is_some()
    }

    /// How far can the character move this turn, given its current resources
    pub fn movement_range(&self) -> f32 {
        self.remaining_movement.get()
            + (self.action_points.current() as f32 * self.move_distance_per_resource())
    }

    pub fn unwrap_arrow(&self) -> &Arrow {
        self.arrows.get().unwrap().arrow
    }

    fn thorns(&self) -> u32 {
        let mut amount = 0;
        self.for_equip_effects(|_name, equip| amount += equip.thorns);
        amount
    }

    pub fn toggle_quick_actions(&self) {
        let quick = self.enabled_quick_actions.get();
        self.enabled_quick_actions.set(!quick);
        //dbg!(self.enabled_quick_actions.get());
    }

    pub fn name_tag(&self) -> String {
        format!("<name>{}", self.name)
    }

    pub fn set_facing_toward(&self, position: Position) {
        let dx = position.0 - self.position.get().0;
        if dx > 0 {
            self.facing.set(CharacterFacing::East);
        } else if dx < 0 {
            self.facing.set(CharacterFacing::West);
        }
    }

    pub fn is_facing_east(&self) -> bool {
        self.facing.get().is_east()
    }

    fn set_position(&self, new_pos: Position) {
        self.position.set(new_pos);
    }

    pub fn learn_ability(&self, ability: &'static Ability) {
        self.known_actions
            .borrow_mut()
            .push(BaseAction::UseAbility(ability));
    }

    pub fn learn_attack_enhancement(&self, enhancement: AttackEnhancement) {
        self.known_attack_enhancements
            .borrow_mut()
            .push(enhancement);
    }

    pub fn learn_ability_enhancement(&self, enhancement: &'static AbilityEnhancement) {
        self.known_ability_enhancements
            .borrow_mut()
            .push(enhancement);
    }

    pub fn learn_attacked_reaction(&self, reaction: OnAttackedReaction) {
        self.known_attacked_reactions.borrow_mut().push(reaction);
    }

    pub fn learn_on_hit_reaction(&self, reaction: OnHitReaction) {
        self.known_on_hit_reactions.borrow_mut().push(reaction);
    }

    pub fn learn_passive(&self, passive: PassiveSkill) {
        self.known_passive_skills.borrow_mut().push(passive);
    }

    fn set_current_game_time(&self, game_time: u32) -> Vec<Condition> {
        self.current_game_time.set(game_time);
        self.conditions.borrow_mut().remove_expired(game_time)
    }

    pub fn party_money(&self) -> u32 {
        match &self.kind {
            CharacterKind::Player(party, ..) => party.money.get(),
            CharacterKind::Bot(..) => panic!(),
        }
    }

    pub fn player_id(&self) -> PlayerId {
        match &self.kind {
            CharacterKind::Player(party, player_id) => *player_id,
            CharacterKind::Bot(bot) => panic!(),
        }
    }

    pub fn party_stash(&self) -> &[Cell<Option<EquipmentEntry>>; 6] {
        match &self.kind {
            CharacterKind::Player(party, ..) => &party.stash,
            CharacterKind::Bot(..) => panic!(),
        }
    }

    fn on_health_changed(&self) {
        let health_ratio = self.health.ratio();
        let has_blood_rage_passive = self.has_passive(PassiveSkill::BloodRage);

        let gain_cond = |label: &'static str, cond| {
            if !self.has_condition(&cond) {
                self.defer_effect(label, apply_condition(cond));
            }
        };
        let lose_cond = |label: &'static str, cond| {
            if self.has_condition(&cond) {
                self.defer_effect(label, lose_condition(cond));
            }
        };

        if has_blood_rage_passive && health_ratio <= 0.5 {
            gain_cond("Low health", Condition::BloodRage);
        } else {
            lose_cond("No longer low health", Condition::BloodRage);
        }
        if !has_blood_rage_passive && health_ratio < 0.2 && self.health.current() > 0 {
            gain_cond("Low health", Condition::NearDeath);
        } else {
            lose_cond("No longer low health", Condition::NearDeath);
        }

        if self.health.current() == 0 {
            self.lose_condition(Condition::NearDeath);
            self.conditions.borrow_mut().add(Condition::Dead);
        }
    }

    fn spend_ap(&self, amount: u32) {
        if !self.cheat_ignore_costs.get() {
            self.action_points.spend(amount);
        }
    }

    fn spend_stamina(&self, amount: u32) {
        if !self.cheat_ignore_costs.get() {
            self.stamina.spend(amount);
        }
    }

    fn spend_mana(&self, amount: u32) {
        if !self.cheat_ignore_costs.get() {
            self.mana.spend(amount);
        }
        self.on_mana_changed();
    }

    fn gain_mana(&self, amount: u32) -> u32 {
        let gained = self.mana.gain(amount);
        self.on_mana_changed();
        gained
    }

    fn on_mana_changed(&self) {
        let add = self.has_passive(PassiveSkill::CriticalCharge) && self.mana.ratio() <= 0.5;
        self.conditions
            .borrow_mut()
            .add_or_remove(Condition::CriticalCharge, add);
    }

    pub fn end_of_turn_ap_gain(&self) -> u32 {
        let mut gain_ap = ACTION_POINTS_PER_TURN as i32;

        for (cond, _state) in &self.conditions.borrow().map {
            if let Some(modifier) = cond.ap_regen_modifier() {
                gain_ap += modifier;
            }
        }

        gain_ap.max(0) as u32
    }

    fn end_of_turn_stamina_gain(&self) -> u32 {
        let mut amount = (self.stamina.max() as f32 / 4.0).ceil() as u32;
        self.for_equip_effects(|_name, equip| amount += equip.bonus_stamina_regen);
        if self.has_condition(&Condition::Inspired) {
            amount += INSPIRED_STAMINA_BONUS;
        }
        amount
    }

    fn regain_ap_end_of_turn(&self) -> u32 {
        self.action_points.gain(self.end_of_turn_ap_gain())
    }

    fn regain_stamina_end_of_turn(&self) -> u32 {
        self.stamina.gain(self.end_of_turn_stamina_gain())
    }

    fn regain_full_free_movement(&self) {
        self.remaining_movement.set(self.free_movement_per_turn());
    }

    fn spend_movement(&self, distance: f32) {
        let remaining = self.remaining_movement.get();
        assert!(
            distance > 0.0 && distance <= remaining,
            "{} {}",
            distance,
            remaining
        );
        self.remaining_movement.set(remaining - distance);
    }

    fn gain_movement(&self, distance: f32) {
        let remaining = self.remaining_movement.get();
        assert!(
            distance > 0.0 && remaining >= 0.0,
            "{} {}",
            distance,
            remaining
        );
        self.remaining_movement.set(remaining + distance);
    }

    fn reaper_resource_gains(&self) -> Option<(u32, u32)> {
        if self.has_passive(PassiveSkill::Reaper) {
            let (sta, ap) = if self.has_condition(&Condition::ReaperApCooldown) {
                (0, 0)
            } else {
                (2, 2)
                //(self.stamina.gain(2), self.action_points.gain(2))
            };
            self.receive_condition(Condition::ReaperApCooldown, None, None);
            Some((sta, ap))
        } else {
            None
        }
    }

    fn set_engaged_by(&self, engager: Rc<Character>) {
        self.is_engaged_by
            .borrow_mut()
            .insert(engager.id(), engager);
    }

    fn set_not_engaged_by(&self, not_engager: CharacterId) {
        self.is_engaged_by.borrow_mut().remove(&not_engager);
    }

    fn set_not_engaging(&self, target: CharacterId) {
        if self.engagement_target.get() == Some(target) {
            self.engagement_target.set(None);
        }
    }

    pub fn move_speed_modifier(&self) -> f32 {
        let mut total_modifier = 1.0;
        for (condition, _state) in self.conditions.borrow().map.iter() {
            if let Some(modifier) = condition.movement_speed_modifier() {
                total_modifier += modifier;
            }
        }

        if self.has_passive(PassiveSkill::Undead) {
            total_modifier -= 0.35;
        }

        total_modifier
    }

    pub fn move_distance_per_resource(&self) -> f32 {
        MOVE_DISTANCE_PER_RESOURCE as f32 * self.move_speed_modifier()
    }

    pub fn free_movement_per_turn(&self) -> f32 {
        let mut bonus = if self.has_condition(&Condition::Inspired) {
            INSPIRED_MOVE_BONUS as f32
        } else {
            0.0
        };
        self.for_equip_effects(|_name, equip| bonus += equip.bonus_move_speed as f32);

        (self.base_free_movement.get() + bonus) * self.move_speed_modifier()
    }

    pub fn free_movement_per_turn_stat(&self) -> (String, Goodness) {
        let value = self.free_movement_per_turn();
        let goodness = Goodness::from_ordering(value.total_cmp(&self.base_free_movement.get()));
        (value.to_string(), goodness)
    }

    pub fn cost_to_move(&self, distance: f32) -> u32 {
        let remaining_free = self.remaining_movement.get();

        let additional_distance = distance - remaining_free;

        //dbg!(("movement_range.cost()", range, character_remaining_movement, extra_range, result));
        if additional_distance <= 0.0 {
            0
        } else {
            (additional_distance / self.move_distance_per_resource() as f32).ceil() as u32
        }
    }

    pub fn player_controlled(&self) -> bool {
        matches!(self.kind, CharacterKind::Player(..))
    }

    pub fn add_to_strength(&self, amount: i32) {
        let current = self.base_attributes.strength.get();
        let new = current as i32 + amount;
        assert!(new >= 0);
        self.base_attributes.strength.set(new as u32);

        self.on_attributes_changed();
    }

    pub fn add_to_agility(&self, amount: i32) {
        let current = self.base_attributes.agility.get();
        let new = current as i32 + amount;
        assert!(new >= 0);
        self.base_attributes.agility.set(new as u32);

        self.on_attributes_changed();
    }

    pub fn add_to_intellect(&self, amount: i32) {
        let current = self.base_attributes.intellect.get();
        let new = current as i32 + amount;
        assert!(new >= 0);
        self.base_attributes.intellect.set(new as u32);

        self.on_attributes_changed();
    }

    pub fn add_to_spirit(&self, amount: i32) {
        let current = self.base_attributes.spirit.get();
        let new = current as i32 + amount;
        assert!(new >= 0);
        self.base_attributes.spirit.set(new as u32);

        self.on_attributes_changed();
    }

    fn on_attributes_changed(&self) {
        let attr = &self.base_attributes;
        self.health.change_max_value_to(attr.max_health());
        self.on_health_changed();
        self.stamina.change_max_value_to(attr.max_stamina());
        self.mana.change_max_value_to(attr.max_mana());
        self.on_mana_changed();
        self.capacity.set(attr.capacity());
        self.base_free_movement.set(attr.move_speed());
    }

    pub fn is_dead(&self) -> bool {
        self.has_condition(&Condition::Dead)
    }

    pub fn listen_to_changed_equipment(&self) -> Rc<ChangedEquipmentSignal> {
        let signal = Rc::new(ChangedEquipmentSignal(Default::default()));
        let weak: Weak<ChangedEquipmentSignal> = Rc::downgrade(&signal);
        self.changed_equipment_listeners.borrow_mut().push(weak);
        signal
    }

    pub fn listen_to_changed_conditions(&self) -> Rc<Cell<bool>> {
        let signal = Rc::new(Cell::new(false));
        let weak = Rc::downgrade(&signal);
        self.changed_conditions_listeners.borrow_mut().push(weak);
        signal
    }

    pub fn can_equipment_fit(&self, equipment: EquipmentEntry, role: EquipmentSlotRole) -> bool {
        if matches!(
            role,
            EquipmentSlotRole::Inventory(..) | EquipmentSlotRole::PartyStash(..)
        ) {
            return true;
        }
        if equipment.slot_role() != Some(role) {
            return false;
        }
        match equipment {
            EquipmentEntry::Weapon(weapon) => {
                weapon.grip != WeaponGrip::TwoHanded || self.off_hand.get().is_empty()
            }
            EquipmentEntry::Shield(..) => {
                if let Some(weapon) = self.weapon(HandType::MainHand) {
                    weapon.grip != WeaponGrip::TwoHanded
                } else {
                    true
                }
            }
            EquipmentEntry::Armor(..)
            | EquipmentEntry::Arrows(..)
            | EquipmentEntry::Trinket(..) => true,
            EquipmentEntry::Consumable(..) => false,
        }
    }

    pub fn equipment_weight(&self) -> u32 {
        let mut sum = 0;
        if let Some(weapon) = self.weapon(HandType::MainHand) {
            sum += weapon.weight;
        }
        if let Some(weapon) = self.weapon(HandType::OffHand) {
            sum += weapon.weight;
        } else if let Some(shield) = self.shield() {
            sum += shield.weight;
        }
        if let Some(armor) = self.armor_piece.get() {
            sum += armor.weight;
        }
        for entry in &self.inventory {
            if let Some(entry) = entry.get() {
                sum += entry.weight()
            }
        }
        sum
    }

    pub fn condition_infos(&self) -> Vec<ConditionInfo> {
        let mut result = vec![];

        for (condition, state) in self.conditions.borrow().map.iter() {
            let remaining_rounds = state.ends_at.map(|ends_at| {
                assert!(
                    ends_at >= self.current_game_time.get(),
                    "{} < {}",
                    ends_at,
                    self.current_game_time.get()
                );
                let remaining = ends_at - self.current_game_time.get();
                (remaining as f32 / self.round_length.get().unwrap() as f32).ceil() as u32
            });
            let info = ConditionInfo {
                condition: *condition,
                name: condition.name(),
                description: condition.description(),
                is_positive: condition.is_positive(),
                stacks: state.stacks,
                remaining_rounds,
            };
            result.push(info);
        }

        result
    }

    pub fn pos(&self) -> Position {
        self.position.get()
    }

    pub fn pos_f32(&self) -> (f32, f32) {
        let p = self.pos();
        (p.0 as f32, p.1 as f32)
    }

    pub fn occupies_cell(&self, pos: Position) -> bool {
        self.pos() == pos
            || ((pos.0 - self.pos().0).abs() <= 1 && (pos.1 - self.pos().1).abs() <= 1)
    }

    pub fn id(&self) -> CharacterId {
        self.id.get().unwrap()
    }

    pub fn set_id(&self, id: CharacterId) {
        println!(
            "Setting {} ID = {}. Previous value = {:?}",
            self.name, id, self.id
        );
        self.id.set(Some(id));
    }

    fn hand(&self, hand_type: HandType) -> &Cell<Hand> {
        match hand_type {
            HandType::MainHand => &self.main_hand,
            HandType::OffHand => &self.off_hand,
        }
    }

    pub fn weapon(&self, hand: HandType) -> Option<Weapon> {
        self.hand(hand).get().weapon
    }

    pub fn weapon_damage_str(&self, hand: HandType) -> Option<String> {
        self.weapon(hand).map(|weapon| {
            let mut total_bonus = 0;
            for (_label, bonus) in self.attack_dmg_bonuses() {
                total_bonus += bonus;
            }
            if total_bonus > 0 {
                format!("{} |<bonus>+{}|", weapon.damage, total_bonus)
            } else {
                weapon.damage.to_string()
            }
        })
    }

    pub fn weapon_damage_stat(&self, hand: HandType) -> (String, Goodness) {
        let val = self.weapon_damage_str(hand).unwrap_or("-".to_string());

        // The bonus is colored instead
        (val, Goodness::Neutral)
    }

    pub fn attack_range(&self, hand: HandType, enhancements: &[AttackEnhancementEffect]) -> Range {
        let mut modifier = 0;
        for enhancement in enhancements {
            modifier += enhancement.range_bonus;
        }
        let weapon = self.weapon(hand).unwrap();
        if modifier > 0 {
            weapon.range.into_range().plus(modifier)
        } else {
            // Avoid adding the modifier unless necessary, as it could convert a melee range to a float range
            // which is less trustable for drawing ranges in the grid
            weapon.range.into_range()
        }
    }

    pub fn has_equipped_ranged_weapon(&self) -> bool {
        if let Some(weapon) = self.weapon(HandType::MainHand) {
            !weapon.is_melee()
        } else {
            false
        }
    }

    pub fn has_equipped_melee_weapon(&self) -> bool {
        if let Some(weapon) = self.weapon(HandType::MainHand) {
            weapon.is_melee()
        } else {
            false
        }
    }

    pub fn equipped_weapon_type(&self) -> Option<WeaponType> {
        self.weapon(HandType::MainHand).map(|w| {
            if w.is_melee() {
                WeaponType::Melee
            } else {
                WeaponType::Ranged
            }
        })
    }

    pub fn shield(&self) -> Option<Shield> {
        self.hand(HandType::OffHand).get().shield
    }

    pub fn equipment(&self, slot_role: EquipmentSlotRole) -> Option<EquipmentEntry> {
        match slot_role {
            EquipmentSlotRole::MainHand => {
                self.weapon(HandType::MainHand).map(EquipmentEntry::Weapon)
            }
            EquipmentSlotRole::OffHand => self.shield().map(EquipmentEntry::Shield),
            EquipmentSlotRole::Armor => self.armor_piece.get().map(EquipmentEntry::Armor),
            EquipmentSlotRole::Arrows => self.arrows.get().map(EquipmentEntry::Arrows),
            EquipmentSlotRole::Trinket => self.trinket.get().map(EquipmentEntry::Trinket),
            EquipmentSlotRole::Inventory(idx) => self.inventory[idx].get(),
            EquipmentSlotRole::PartyStash(idx) => self.party_stash()[idx].get(),
        }
    }

    fn on_battle_start(&self) {
        self.update_player_encumbrance();
        self.action_points.current.set(ACTION_POINTS_PER_TURN);
        self.regain_full_free_movement();
        self.abilities_on_cooldown.borrow_mut().clear();
        self.on_health_changed();
        self.on_mana_changed();
        self.on_new_round();
        self.set_current_game_time(0);
        self.engagement_target.set(None);
        self.is_engaged_by.borrow_mut().clear();
        self.push_vector.set(None);
    }

    fn on_new_round(&self) {
        self.has_taken_a_turn_this_round.set(false);
        self.has_used_main_hand_reaction_this_round.set(false);
        self.has_used_off_hand_reaction_this_round.set(false);

        if self.has_passive(PassiveSkill::ShieldBearer) {
            self.defer_effect(
                PassiveSkill::ShieldBearer.name(),
                apply_condition_stacks(Condition::Protected, SHIELD_BEARER_BLOCK_AMOUNT),
            );
        }
    }

    fn update_player_encumbrance(&self) {
        if self.player_controlled() {
            let encumbrance = self.equipment_weight().saturating_sub(self.capacity.get());
            self.conditions
                .borrow_mut()
                .set_stacks(Condition::Encumbered, encumbrance);
        }
    }

    fn has_any_consumable_in_inventory(&self) -> bool {
        self.inventory
            .iter()
            .any(|entry| matches!(entry.get(), Some(EquipmentEntry::Consumable(..))))
    }

    fn on_changed_equipment(&self, message: ChangedEquipmentMessage) {
        self.update_player_encumbrance();

        self.changed_equipment_listeners
            .borrow_mut()
            .retain(|weak| match weak.upgrade() {
                Some(signal) => {
                    signal.write(message);
                    true
                }
                // No one is listening on the other end => remove the listener reference
                None => false,
            });
    }

    pub fn set_weapon(&self, hand_type: HandType, weapon: Weapon) {
        assert!(self.can_equipment_fit(
            EquipmentEntry::Weapon(weapon),
            EquipmentSlotRole::from_hand_type(hand_type)
        ));
        self.hand(hand_type).set(Hand::with_weapon(weapon));

        for action in self.known_actions.borrow_mut().iter_mut() {
            if let BaseAction::Attack(attack) = action {
                attack.action_point_cost = weapon.action_point_cost;
            }
        }

        self.on_changed_equipment(ChangedEquipmentMessage::AffectedEquipped);
    }

    pub fn set_shield(&self, shield: Shield) {
        assert!(self.can_equipment_fit(EquipmentEntry::Shield(shield), EquipmentSlotRole::OffHand));
        self.off_hand.set(Hand::with_shield(shield));
        self.on_changed_equipment(ChangedEquipmentMessage::AffectedEquipped);
    }

    pub fn spend_consumable_in_inventory(&self, inventory_idx: usize) -> &Consumable {
        let entry = self.inventory[inventory_idx].get().unwrap();
        let EquipmentEntry::Consumable(mut stack) = entry else {
            panic!("Not consumable: {:?}", entry);
        };
        assert!(stack.quantity > 0);
        stack.quantity -= 1;
        if stack.quantity == 0 {
            self.inventory[inventory_idx].set(None);
        } else {
            self.inventory[inventory_idx].set(Some(EquipmentEntry::Consumable(stack)));
        }

        self.on_changed_equipment(ChangedEquipmentMessage::OnlyAffectedInventory);

        stack.consumable
    }

    pub fn set_equipment(&self, entry: Option<EquipmentEntry>, slot_role: EquipmentSlotRole) {
        match slot_role {
            EquipmentSlotRole::MainHand => match entry {
                Some(EquipmentEntry::Weapon(weapon)) => {
                    self.set_weapon(HandType::MainHand, weapon);
                }
                None => self.main_hand.set(Hand::default()),
                _ => panic!(),
            },
            EquipmentSlotRole::OffHand => match entry {
                Some(EquipmentEntry::Shield(shield)) => {
                    self.set_shield(shield);
                }
                None => self.off_hand.set(Hand::default()),
                _ => panic!(),
            },
            EquipmentSlotRole::Armor => match entry {
                Some(EquipmentEntry::Armor(armor)) => self.armor_piece.set(Some(armor)),
                None => self.armor_piece.set(None),
                _ => panic!(),
            },
            EquipmentSlotRole::Arrows => match entry {
                Some(EquipmentEntry::Arrows(stack)) => self.arrows.set(Some(stack)),
                None => self.arrows.set(None),
                _ => panic!(),
            },
            EquipmentSlotRole::Trinket => match entry {
                Some(EquipmentEntry::Trinket(trinket)) => self.trinket.set(Some(trinket)),
                None => self.trinket.set(None),
                _ => panic!(),
            },
            EquipmentSlotRole::Inventory(i) => self.inventory[i].set(entry),
            EquipmentSlotRole::PartyStash(i) => self.party_stash()[i].set(entry),
        }

        let msg = if matches!(
            slot_role,
            EquipmentSlotRole::Inventory(..) | EquipmentSlotRole::PartyStash(..)
        ) {
            ChangedEquipmentMessage::OnlyAffectedInventory
        } else {
            ChangedEquipmentMessage::AffectedEquipped
        };
        self.on_changed_equipment(msg);
    }

    pub fn swap_equipment_slots(&self, from: EquipmentSlotRole, to: EquipmentSlotRole) {
        let from_content = self.equipment(from);
        let to_content = self.equipment(to);

        if let (Some(EquipmentEntry::Arrows(from_arrow)), Some(EquipmentEntry::Arrows(to_arrow))) =
            (from_content, to_content)
        {
            if from_arrow.arrow == to_arrow.arrow {
                // Merge the stacks
                let quantity = from_arrow.quantity + to_arrow.quantity;
                self.set_equipment(
                    Some(EquipmentEntry::Arrows(ArrowStack::new(
                        to_arrow.arrow,
                        quantity,
                    ))),
                    to,
                );
                self.set_equipment(None, from);
                return;
            }
        }
        if let (
            Some(EquipmentEntry::Consumable(from_stack)),
            Some(EquipmentEntry::Consumable(to_stack)),
        ) = (from_content, to_content)
        {
            if from_stack.consumable == to_stack.consumable {
                // Merge the stacks
                let quantity = from_stack.quantity + to_stack.quantity;
                self.set_equipment(
                    Some(EquipmentEntry::Consumable(ConsumableStack::new(
                        to_stack.consumable,
                        quantity,
                    ))),
                    to,
                );
                self.set_equipment(None, from);
                return;
            }
        }
        self.set_equipment(from_content, to);
        self.set_equipment(to_content, from);
    }

    pub fn try_gain_equipment(&self, entry: EquipmentEntry) -> bool {
        for slot in &self.inventory {
            if slot.get().is_none() {
                slot.set(Some(entry));
                self.on_changed_equipment(ChangedEquipmentMessage::OnlyAffectedInventory);
                return true;
            }
        }

        false
    }

    pub fn has_space_in_inventory(&self) -> bool {
        self.inventory.iter().any(|slot| slot.get().is_none())
    }

    pub fn spend_one_arrow(&self) {
        let stack = self.arrows.get().unwrap();
        let quantity = stack.quantity;
        assert!(quantity > 0);
        if quantity == 1 {
            self.arrows.set(None);
        } else {
            self.arrows.set(Some(ArrowStack {
                arrow: stack.arrow,
                quantity: quantity - 1,
            }));
        }
        self.on_changed_equipment(ChangedEquipmentMessage::OnlyAffectedInventory);
    }

    pub fn attack_action_point_cost(&self, hand: HandType) -> u32 {
        self.hand(hand).get().weapon.unwrap().action_point_cost
    }

    pub fn reaches_with_attack(
        &self,
        hand: HandType,
        target_position: Position,
        enhancements: impl Iterator<Item = AttackEnhancementEffect>,
    ) -> (Range, ActionReach) {
        let weapon = self.weapon(hand).unwrap();
        let weapon_range = weapon.range;

        match weapon_range {
            WeaponRange::Melee => {
                if target_char_within_range_squared(
                    weapon_range.squared(),
                    self.pos(),
                    target_position,
                ) {
                    (weapon_range.into_range(), ActionReach::Yes)
                } else {
                    (weapon_range.into_range(), ActionReach::No)
                }
            }
            WeaponRange::Ranged(range) => {
                let mut modifier = 0;
                for enhancement in enhancements {
                    modifier += enhancement.range_bonus;
                }

                if target_char_within_range_squared(
                    (range + modifier as f32).powf(2.0),
                    self.position.get(),
                    target_position,
                ) {
                    if target_char_within_range_squared(
                        Range::Melee.squared(),
                        self.pos(),
                        target_position,
                    ) {
                        (Range::Melee, ActionReach::YesButDisadvantage("Melee"))
                    } else {
                        (weapon_range.into_range(), ActionReach::Yes)
                    }
                } else {
                    (weapon_range.into_range(), ActionReach::No)
                }
            }
        }
    }

    pub fn reaches_with_ability(
        &self,
        ability: &Ability,
        enhancements: &[&AbilityEnhancement],
        target: TargetPoint,
    ) -> bool {
        let range = ability.target.range(enhancements).unwrap();
        match target {
            TargetPoint::Char(character) => {
                target_char_within_range_squared(range.squared(), self.pos(), character.pos())
            }
            TargetPoint::Pos(point) => within_range_squared(range.squared(), self.pos(), point),
        }
    }

    pub fn known_actions(&self) -> Vec<BaseAction> {
        self.known_actions.borrow().to_vec()
    }

    pub fn usable_attack_action(&self) -> Option<AttackAction> {
        for action in self.known_actions.borrow().iter() {
            if self.can_use_base_action(*action) {
                if let BaseAction::Attack(attack_action) = action {
                    return Some(*attack_action);
                }
            }
        }
        None
    }

    pub fn attack_action(&self) -> Option<AttackAction> {
        for action in self.known_actions.borrow().iter() {
            if let BaseAction::Attack(attack_action) = action {
                if self.weapon(attack_action.hand).is_some() {
                    return Some(*attack_action);
                }
            }
        }
        None
    }

    pub fn attack_weapon_range(&self) -> Option<WeaponRange> {
        self.attack_action()
            .and_then(|attack| self.weapon(attack.hand).map(|wpn| wpn.range))
    }

    pub fn usable_actions(&self) -> Vec<BaseAction> {
        self.known_actions
            .borrow()
            .iter()
            .filter_map(|action| {
                if self.can_use_base_action(*action) {
                    Some(*action)
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn can_attack(
        &self,
        attack: AttackAction,
        enhancements: &[AttackEnhancement],
    ) -> Result<(), UsabilityProblem> {
        let weapon = match self.weapon(attack.hand) {
            Some(w) => w,
            None => return Err(UsabilityProblem::NoWeapon),
        };

        let mut cost = Cost {
            ap: weapon.action_point_cost,
            mana: 0,
            stamina: 0,
        };

        let mut ap_discount = 0;
        for enhancement in enhancements {
            cost.add(&enhancement.cost);
            ap_discount += enhancement.effect.action_point_discount;
        }
        cost.ap = cost.ap.saturating_sub(ap_discount);

        self.can_afford_cost(cost)
    }

    pub fn healing_on_kill(&self) -> Option<(u32, String)> {
        let mut amount = 0;
        let mut causes = vec![];
        self.for_equip_effects(|name, equip| {
            if equip.heal_on_kill > 0 {
                causes.push(name);
                amount += equip.heal_on_kill
            }
        });
        if amount > 0 {
            let cause = causes.join(", ");
            Some((amount, cause))
        } else {
            None
        }
    }

    pub fn can_use_base_action(&self, base_action: BaseAction) -> bool {
        if self.is_channeling_ability() {
            return false;
        }

        let ap = self.action_points.current() as i32;
        match base_action {
            BaseAction::Attack(attack) => {
                matches!(self.weapon(attack.hand), Some(weapon) if ap >= weapon.action_point_cost as i32)
            }
            BaseAction::UseAbility(ability) => self.can_use_ability(ability, &[]).is_ok(),
            BaseAction::Move => self.remaining_movement.get() > 1.0 || (ap > 0),
            BaseAction::ChangeEquipment => self.can_change_equipment(),
            BaseAction::UseConsumable => {
                self.has_any_consumable_in_inventory()
                    && self
                        .can_afford_cost(BaseAction::UseConsumable.cost())
                        .is_ok()
            }
        }
    }

    pub fn can_change_equipment(&self) -> bool {
        //let sta = self.stamina.current() as i32;
        self.can_afford_cost(BaseAction::ChangeEquipment.cost())
            .is_ok()
    }

    pub fn fullfils_consumable_requirement(&self, consumable: &Consumable) -> bool {
        if let Some(requirement) = consumable.ability.requirement {
            self.fulfills_equipment_requirement(requirement)
        } else {
            true
        }
    }

    pub fn fulfills_equipment_requirement(&self, requirement: EquipmentRequirement) -> bool {
        match requirement {
            EquipmentRequirement::Weapon(WeaponType::Melee) => self.has_equipped_melee_weapon(),
            EquipmentRequirement::Weapon(WeaponType::Ranged) => self.has_equipped_ranged_weapon(),
            EquipmentRequirement::Shield => self.shield().is_some(),
        }
    }

    pub fn can_use_ability(
        &self,
        ability: &Ability,
        enhancements: &[&AbilityEnhancement],
    ) -> Result<(), UsabilityProblem> {
        if self.is_channeling_ability() {
            return Err(UsabilityProblem::Unable);
        }

        if self.abilities_on_cooldown.borrow().contains(&ability.id) {
            return Err(UsabilityProblem::Unable);
        }

        if let Some(forbidden_condition) = ability.forbidden_condition {
            if self.has_condition(&forbidden_condition) {
                return Err(UsabilityProblem::Unable);
            }
        }

        if let Some(requirement) = ability.requirement {
            if !self.fulfills_equipment_requirement(requirement) {
                return Err(UsabilityProblem::Unable);
            }
        }

        // If a character is just about to use a previously channeled ability (they still have this
        // condition, but is no longer actively channeling) costs should be ignored, as they've
        // already paid for the ability. Otherwise we could incorrectly assert that the ability
        // cannot be used.
        if !self.has_condition(&Condition::ChannelingAbility) {
            let mut cost = self.ability_cost(ability);

            for enhancement in enhancements {
                cost.add(&enhancement.cost);
            }

            if self.action_points.current() < cost.ap {
                return Err(UsabilityProblem::NotEnoughAp);
            }

            if self.stamina.current() < cost.stamina {
                return Err(UsabilityProblem::NotEnoughStamina);
            }

            if self.mana.current() < cost.mana {
                return Err(UsabilityProblem::NotEnoughMana);
            }
        }

        Ok(())
    }

    pub fn has_enough_ap_for_action(&self, action: BaseAction) -> bool {
        let ap = self.action_points.current();
        match action {
            BaseAction::Attack(attack) => {
                matches!(self.weapon(attack.hand), Some(weapon) if ap >= weapon.action_point_cost)
            }
            BaseAction::UseAbility(ability) => ap >= self.ability_cost(ability).ap,
            BaseAction::Move => true,
            BaseAction::ChangeEquipment => ap >= BaseAction::ChangeEquipment.cost().ap,
            BaseAction::UseConsumable => ap >= BaseAction::UseConsumable.cost().ap,
        }
    }

    pub fn button_action_cost(&self, btn_action: &ButtonAction) -> Cost {
        match btn_action {
            ButtonAction::Action(BaseAction::UseAbility(ability)) => self.ability_cost(ability),
            ButtonAction::OnAttackedReaction(reaction) => self.on_attacked_reaction_cost(reaction),
            _ => btn_action.cost(),
        }
    }

    pub fn ability_cost(&self, ability: &Ability) -> Cost {
        if self.has_discounted_dash() && ability.id == AbilityId::Dash {
            Cost {
                ap: 0,
                stamina: 1,
                mana: 0,
            }
        } else {
            ability.cost
        }
    }

    fn has_discounted_dash(&self) -> bool {
        self.has_condition(&Condition::OneQuickDash)
    }

    fn can_block_for_free(&self) -> bool {
        self.has_condition(&Condition::OneFreeBlock)
    }

    pub fn usable_abilities(&self) -> Vec<&'static Ability> {
        return self
            .known_actions
            .borrow()
            .iter()
            .filter(|a| self.can_use_base_action(**a))
            .filter_map(|action| match action {
                BaseAction::UseAbility(ability) => Some(*ability),
                _ => None,
            })
            .collect();
    }

    pub fn usable_single_enemy_target_abilities(&self) -> Vec<&'static Ability> {
        return self
            .known_actions
            .borrow()
            .iter()
            .filter(|a| self.can_use_base_action(**a))
            .filter_map(|action| match action {
                BaseAction::UseAbility(ability) if ability.targets_single_enemy() => Some(*ability),
                _ => None,
            })
            .collect();
    }

    pub fn inherently_known_attack_enhancements(&self) -> Vec<(String, AttackEnhancement)> {
        let mut known = vec![];
        for enhancement in self.known_attack_enhancements.borrow().iter() {
            known.push(("".to_owned(), *enhancement))
        }
        known
    }

    pub fn known_attack_enhancements(
        &self,
        attack_hand: HandType,
    ) -> Vec<(String, AttackEnhancement)> {
        let mut known = vec![];
        if let Some(weapon) = self.weapon(attack_hand) {
            if let Some(enhancement) = weapon.attack_enhancement {
                known.push((weapon.name.to_string(), enhancement))
            }
            for enhancement in self.known_attack_enhancements.borrow().iter() {
                known.push(("".to_owned(), *enhancement))
            }

            if let Some(arrows) = self.arrows.get() {
                assert!(arrows.quantity > 0);
                known.push((
                    arrows.arrow.name.to_string(),
                    AttackEnhancement {
                        name: arrows.arrow.name,
                        description: arrows.arrow.description,
                        icon: IconId::RangedAttack,
                        weapon_requirement: Some(WeaponType::Ranged),
                        effect: AttackEnhancementEffect {
                            consume_equipped_arrow: true,
                            ..AttackEnhancementEffect::default()
                        },
                        ..AttackEnhancement::default()
                    },
                ));
            }
        }

        known
    }

    pub fn usable_attack_enhancements(&self, attack_hand: HandType) -> Vec<AttackEnhancement> {
        let usable: Vec<AttackEnhancement> = self
            .known_attack_enhancements(attack_hand)
            .iter()
            .filter_map(|(_, e)| {
                if self.can_use_attack_enhancement(attack_hand, e) {
                    Some(*e)
                } else {
                    None
                }
            })
            .collect();

        usable
    }

    pub fn can_use_opportunity_attack(&self, target: CharacterId) -> bool {
        if self.is_channeling_ability() {
            return false;
        }

        if !self.has_passive(PassiveSkill::Vigilant) {
            if let Some(engaged_target) = self.engagement_target.get() {
                if engaged_target != target {
                    // If you're engaging someone else, you're focused on that and miss the opportunity
                    return false;
                }
            }
        }

        if let Some(weapon) = self.weapon(HandType::MainHand) {
            let mut cost = OPPORTUNITY_ATTACK_COST;
            if !self.player_controlled() {
                cost.stamina = 0;
            }
            weapon.is_melee() && self.can_afford_cost(cost).is_ok()
        } else {
            false
        }
    }

    pub fn can_use_attack_enhancement(
        &self,
        attack_hand: HandType,
        enhancement: &AttackEnhancement,
    ) -> bool {
        let weapon = self.weapon(attack_hand).unwrap();

        if let Some(required_weapon_type) = enhancement.weapon_requirement {
            if required_weapon_type != weapon.weapon_type() {
                return false;
            }
        }

        if let Some(required_cond) = enhancement.condition_requirement {
            if !self.has_condition(&required_cond) {
                return false;
            }
        }

        let mut cost = Cost {
            ap: weapon.action_point_cost,
            stamina: 0,
            mana: 0,
        };
        cost.add(&enhancement.cost);
        cost.ap -= enhancement.effect.action_point_discount;
        self.can_afford_cost(cost).is_ok()
    }

    pub fn inherently_known_on_attacked_reactions(&self) -> Vec<OnAttackedReaction> {
        let mut known = vec![];
        for reaction in self.known_attacked_reactions.borrow().iter() {
            known.push(*reaction);
        }
        known
    }

    pub fn known_on_attacked_reactions(&self) -> Vec<OnAttackedReaction> {
        let mut known = vec![];
        for reaction in self.known_attacked_reactions.borrow().iter() {
            known.push(*reaction);
        }
        if let Some(weapon) = &self.weapon(HandType::MainHand) {
            if let Some(mut reaction) = weapon.on_attacked_reaction {
                reaction.granted_from = Some(weapon.name);
                known.push(reaction);
            }
        }
        if let Some(shield) = &self.shield() {
            if let Some(mut reaction) = shield.on_attacked_reaction {
                reaction.granted_from = Some(shield.name);
                known.push(reaction);
            }
        }
        known
    }

    pub fn usable_on_attacked_reactions(
        &self,
        is_within_melee: bool,
        self_defense: bool,
    ) -> Vec<OnAttackedReaction> {
        let mut usable = self.known_on_attacked_reactions();
        usable.retain(|reaction| {
            self.can_use_on_attacked_reaction(reaction, is_within_melee, self_defense)
        });
        usable
    }

    fn can_use_on_attacked_reaction(
        &self,
        reaction: &OnAttackedReaction,
        is_within_melee: bool,
        self_defense: bool,
    ) -> bool {
        if match reaction.required_attack_type {
            Some(WeaponType::Melee) => !is_within_melee,
            Some(WeaponType::Ranged) => is_within_melee,
            None => false,
        } {
            return false;
        }

        if let Some(hand) = reaction.used_hand {
            let on_cooldown = match hand {
                HandType::MainHand => self.has_used_main_hand_reaction_this_round.get(),
                HandType::OffHand => {
                    self.has_used_off_hand_reaction_this_round.get()
                        && !self.has_condition(&Condition::StanceBulwark)
                }
            };
            if on_cooldown {
                return false;
            }
        }

        if !self_defense && reaction.target == OnAttackedReactionTarget::OnlySelf {
            return false;
        }

        let cost = self.on_attacked_reaction_cost(reaction);
        self.action_points.current() >= cost.ap && self.stamina.current() >= cost.stamina
    }

    pub fn on_attacked_reaction_cost(&self, reaction: &OnAttackedReaction) -> Cost {
        if reaction.id == OnAttackedReactionId::Block && self.can_block_for_free() {
            Cost::default()
        } else {
            reaction.cost
        }
    }

    fn on_used_on_attacked_reaction(&self, reaction: OnAttackedReaction) {
        match reaction.used_hand {
            Some(HandType::MainHand) => self.has_used_main_hand_reaction_this_round.set(true),
            Some(HandType::OffHand) => self.has_used_off_hand_reaction_this_round.set(true),
            None => {}
        }

        if reaction.id == OnAttackedReactionId::Block {
            self.defer_effect("", lose_condition(Condition::OneFreeBlock));
        }
    }

    pub fn inherently_known_on_hit_reactions(&self) -> Vec<(String, OnHitReaction)> {
        let mut known = vec![];
        for reaction in self.known_on_hit_reactions.borrow().iter() {
            known.push(("".to_string(), *reaction));
        }
        known
    }

    pub fn known_on_hit_reactions(&self) -> Vec<(String, OnHitReaction)> {
        let mut known = vec![];
        for reaction in self.known_on_hit_reactions.borrow().iter() {
            known.push(("".to_string(), *reaction));
        }
        if let Some(shield) = self.shield() {
            if let Some(reaction) = shield.on_hit_reaction {
                known.push((shield.name.to_string(), reaction));
            }
        }
        known
    }

    pub fn usable_on_hit_reactions(&self, is_within_melee: bool) -> Vec<(String, OnHitReaction)> {
        let mut usable = self.known_on_hit_reactions();
        usable.retain(|r| self.can_use_on_hit_reaction(r.1, is_within_melee));
        usable
    }

    pub fn can_use_on_hit_reaction(&self, reaction: OnHitReaction, is_within_melee: bool) -> bool {
        if let OnHitReactionEffect::Rage = reaction.effect {
            if self.has_condition(&Condition::Raging) {
                // Can't use this reaction while already raging
                return false;
            }
        }
        let allowed = match reaction.required_attack_type {
            None => true,
            Some(WeaponType::Melee) => is_within_melee,
            Some(WeaponType::Ranged) => !is_within_melee,
        };
        allowed && self.can_afford_cost(reaction.cost).is_ok()
    }

    pub fn knows_ability(&self, id: AbilityId) -> bool {
        self.known_actions
            .borrow()
            .iter()
            .any(|action| match action {
                BaseAction::UseAbility(ability) => ability.id == id,
                _ => false,
            })
    }

    pub fn has_passive(&self, passive: PassiveSkill) -> bool {
        self.known_passive_skills.borrow().contains(&passive)
    }

    fn is_swamp_dweller(&self) -> bool {
        self.has_passive(PassiveSkill::SwampDweller)
    }

    pub fn known_abilities(&self) -> Vec<&'static Ability> {
        self.known_actions
            .borrow()
            .iter()
            .filter_map(|action| match action {
                BaseAction::UseAbility(ability) => Some(*ability),
                _ => None,
            })
            .collect()
    }

    pub fn knows_ability_enhancement(&self, enhancement: &AbilityEnhancement) -> bool {
        self.known_ability_enhancements
            .borrow()
            .contains(&enhancement)
    }

    pub fn can_use_ability_enhancement(
        &self,
        ability: &Ability,
        enhancement: &AbilityEnhancement,
    ) -> bool {
        let mut cost = self.ability_cost(ability);
        cost.add(&enhancement.cost);
        self.can_afford_cost(cost).is_ok()
    }

    fn can_afford_cost(&self, cost: Cost) -> Result<(), UsabilityProblem> {
        if self.action_points.current() < cost.ap {
            Err(UsabilityProblem::NotEnoughAp)
        } else if self.stamina.current() < cost.stamina {
            Err(UsabilityProblem::NotEnoughStamina)
        } else if self.mana.current() < cost.mana {
            // TODO
            Err(UsabilityProblem::NotEnoughStamina)
        } else {
            Ok(())
        }
    }

    fn strength(&self) -> u32 {
        (self.base_attributes.strength.get() as i32).max(1) as u32
    }

    fn agility(&self) -> u32 {
        (self.base_attributes.agility.get() as i32).max(1) as u32
    }

    fn intellect(&self) -> u32 {
        (self.base_attributes.intellect.get() as i32).max(1) as u32
    }

    fn spirit(&self) -> u32 {
        (self.base_attributes.spirit.get() as i32).max(1) as u32
    }

    fn for_equip_effects(&self, mut f: impl FnMut(&'static str, EquipEffect)) {
        if let Some(armor) = self.armor_piece.get() {
            f(armor.name, armor.equip);
        }
        if let Some(trinket) = self.trinket.get() {
            f(trinket.name, trinket.equip);
        }
        if let Some(weapon) = self.weapon(HandType::MainHand) {
            f(weapon.name, weapon.equip);
        }
    }

    pub fn spell_modifier(&self) -> i32 {
        let mut res = self.base_spell_modifier() as i32;
        res += self.spell_modifier_from_conditions(|_, _| {});
        res
    }

    pub fn spell_modifier_stat(&self) -> (String, Goodness) {
        let val = self.spell_modifier();
        let goodness = Goodness::from_ordering(val.cmp(&(self.base_spell_modifier() as i32)));
        (format!("+{}", val), goodness)
    }

    fn base_spell_modifier(&self) -> u32 {
        let mut res = self.intellect() + self.spirit();
        // TODO: should probably not be viewed as part of "base"
        self.for_equip_effects(|_name, equip| res += equip.bonus_spell_modifier);
        res
    }

    fn spell_modifier_from_conditions(&self, mut f: impl FnMut(DynamicText, i32)) -> i32 {
        let mut res = 0;
        for (condition, state) in &self.conditions.borrow().map {
            if let Some(modifier) = condition.spell_modifier(state) {
                f(condition.name().into(), modifier);
                res += modifier;
            }
        }
        res
    }

    pub fn base_evasion(&self) -> u32 {
        self.evasion_from_agility() + self.evasion_from_intellect()
    }

    pub fn evasion(&self) -> u32 {
        let mut res = self.base_evasion() as i32;
        res += self.shield().map(|shield| shield.evasion).unwrap_or(0) as i32;
        res += self.defense_from_conditions(DefenseType::Evasion);
        res.max(0) as u32
    }

    fn evasion_from_agility(&self) -> u32 {
        let mut bonus = self.agility();

        if let Some(armor) = self.armor_piece.get() {
            if let Some(limit) = armor.limit_evasion_from_agi {
                bonus = bonus.min(limit);
            }
        }
        bonus
    }

    fn evasion_from_intellect(&self) -> u32 {
        self.intellect() / 2
    }

    pub fn defense(&self, defense_type: DefenseType) -> u32 {
        match defense_type {
            DefenseType::Will => self.will(),
            DefenseType::Evasion => self.evasion(),
            DefenseType::Toughness => self.toughness(),
        }
    }

    pub fn will(&self) -> u32 {
        let mut res = self.intellect() as i32 * 2;
        res += self.defense_from_conditions(DefenseType::Will);
        res.max(0) as u32
    }

    pub fn toughness(&self) -> u32 {
        let mut res = self.strength() as i32 * 2;
        res += self.defense_from_conditions(DefenseType::Toughness);
        res.max(0) as u32
    }

    pub fn defense_from_conditions(&self, defense_type: DefenseType) -> i32 {
        self.defense_from_conditions_f(defense_type, |_, _| {})
    }

    pub fn defense_from_conditions_f(
        &self,
        defense_type: DefenseType,
        mut f: impl FnMut(DynamicText, i32),
    ) -> i32 {
        let mut res: i32 = 0;
        for (cond, state) in &self.conditions.borrow().map {
            if let Some(modifier) = cond.defense_modifier(defense_type, state) {
                f(cond.name().into(), modifier);
                res += modifier;
            }
        }
        res
    }

    pub fn base_armor(&self) -> u32 {
        let mut protection = 0;
        if let Some(armor) = self.armor_piece.get() {
            protection += armor.protection;
        }
        if let Some(shield) = self.shield() {
            protection += shield.armor;
        }

        if self.has_passive(PassiveSkill::HardenedSkin) {
            protection += 1;
        }
        protection
    }

    pub fn protection_from_armor(&self) -> u32 {
        let protection = self.base_armor();
        let from_conditions = self.armor_from_conditions(protection);
        ((protection as i32) + from_conditions).max(0) as u32
    }

    fn armor_from_conditions(&self, base_armor: u32) -> i32 {
        let mut res = 0;
        for (cond, _state) in &self.conditions.borrow().map {
            if let Some(modifier) = cond.armor_modifier() {
                match modifier {
                    ArmorModifier::AddFlat(n) => res += n as i32,
                    ArmorModifier::AddMult(x) => res += (x * base_armor as f32) as i32,
                }
            }
        }

        res
    }

    pub fn armor_str(&self) -> String {
        let protection = self.base_armor();
        let mut s = protection.to_string();
        let from_conditions = self.armor_from_conditions(protection);
        if from_conditions < 0 {
            s.push_str(&format!(" |<keyword>-{}|", from_conditions));
        } else if from_conditions > 0 {
            s.push_str(&format!(" |<keyword>+{}|", from_conditions));
        }
        s
    }

    pub fn armor_stat(&self) -> (String, Goodness) {
        // The bonus/penalty is colored instead
        (self.armor_str(), Goodness::Neutral)
    }

    pub fn base_attack_modifier(&self, hand: HandType) -> u32 {
        let str = self.strength();
        let agi = self.agility();

        let attack_attribute = self
            .weapon(hand)
            .map(|weapon| weapon.attack_attribute)
            .unwrap_or(AttackAttribute::Strength);
        let physical_attr = match attack_attribute {
            AttackAttribute::Strength => str,
            AttackAttribute::Agility => agi,
            AttackAttribute::Finesse => str.max(agi),
        };

        physical_attr + self.intellect()
    }

    pub fn attack_modifier_stat(&self, hand: HandType) -> (String, Goodness) {
        let val = self.attack_modifier(hand);
        let goodness = Goodness::from_ordering(val.cmp(&(self.base_attack_modifier(hand) as i32)));
        (plus_minus(val), goodness)
    }

    pub fn attack_modifier(&self, hand: HandType) -> i32 {
        let mut res = self.base_attack_modifier(hand) as i32;
        res += self.attack_modifier_from_conditions(|_, _| {});
        res
    }

    fn attack_modifier_from_conditions(&self, mut f: impl FnMut(DynamicText, i32)) -> i32 {
        let mut res = 0;
        for (cond, _state) in &self.conditions.borrow().map {
            if let Some(modifier) = cond.attack_modifier() {
                f(cond.name().into(), modifier);
                res += modifier;
            }
        }
        res
    }

    fn base_roll_attribute(&self, attribute: ActorRollAttribute) -> u32 {
        match attribute {
            ActorRollAttribute::Attack => self.base_attack_modifier(HandType::MainHand),
            ActorRollAttribute::Spell => self.base_spell_modifier(),
        }
    }

    pub fn get_condition_stacks(&self, condition: Condition) -> u32 {
        self.conditions.borrow().get_stacks(&condition)
    }

    pub fn attack_dmg_bonuses(&self) -> Vec<(Condition, u32)> {
        let mut res = vec![];
        for (cond, state) in &self.conditions.borrow().map {
            if let Some(bonus) = cond.attack_dmg_bonus(state) {
                res.push((*cond, bonus));
            }
        }
        res
    }

    pub fn attack_circle_effects_from_conditions(&self) -> Vec<(Condition, CircleEffect)> {
        let mut res = vec![];
        for (cond, _state) in &self.conditions.borrow().map {
            if let Some(circle_effect) = cond.attack_circle_effect() {
                res.push((*cond, circle_effect));
            }
        }
        res
    }

    fn damage_sensitivity(&self, damage_type: DamageType) -> Option<DamageSensitivity> {
        match damage_type {
            DamageType::Regular => {}
            DamageType::Fire => {
                if self.has_condition(&Condition::Wet) {
                    return Some(DamageSensitivity::Resistant(Condition::Wet));
                }
                if self.has_condition(&Condition::Frosty) {
                    return Some(DamageSensitivity::Resistant(Condition::Frosty));
                }
            }
            DamageType::Lightning => {
                if self.has_condition(&Condition::Wet) {
                    return Some(DamageSensitivity::Vulnerable(Condition::Wet));
                }
            }
        }
        None
    }

    pub fn is_bleeding(&self) -> bool {
        self.conditions.borrow().get(&Condition::Bleeding).is_some()
    }

    pub fn lose_condition(&self, condition: Condition) -> bool {
        if self.conditions.borrow_mut().remove(&condition) {
            self.on_changed_conditions();
            true
        } else {
            false
        }
    }

    pub fn receive_condition(
        &self,
        condition: Condition,
        stacks: Option<u32>,
        ends_at: Option<u32>,
    ) -> bool {
        if self.has_passive(PassiveSkill::Undead) && condition == Condition::Bleeding {
            return false;
        }

        let mut conditions = self.conditions.borrow_mut();

        if let Some(state) = conditions.map.get_mut(&condition) {
            if let Some(ends_at) = ends_at {
                state.ends_at = Some(state.ends_at.unwrap().max(ends_at));
            }
            if let Some(stacks) = stacks {
                let current = state.stacks.as_mut().unwrap();
                if condition.has_cumulative_stacking() {
                    *current += stacks;
                } else {
                    *current = (*current).max(stacks);
                }
            }
        } else {
            if let Some(speed_modifier) = condition.movement_speed_modifier() {
                self.remaining_movement.set(
                    self.remaining_movement.get() + self.base_free_movement.get() * speed_modifier,
                );
            }

            match condition {
                Condition::Slowed => {
                    self.action_points.lose(SLOWED_AP_PENALTY);
                }
                Condition::NearDeath => {
                    self.action_points.lose(NEAR_DEATH_AP_PENALTY);
                }
                Condition::Frosty => {
                    self.action_points.lose(FROSTY_AP_PENALTY);
                }
                Condition::Hastened => {
                    self.action_points.gain(HASTENED_AP_BONUS);
                }
                Condition::Inspired => {
                    self.remaining_movement
                        .set(self.remaining_movement.get() + INSPIRED_MOVE_BONUS as f32);
                }

                _ => {}
            }

            conditions
                .map
                .insert(condition, ConditionState { stacks, ends_at });
        }

        self.on_changed_conditions();

        true
    }

    fn clear_condition(&self, condition: Condition) -> bool {
        let mut conditions = self.conditions.borrow_mut();

        if conditions.remove(&condition) {
            self.on_changed_conditions();
            true
        } else {
            false
        }
    }

    fn on_changed_conditions(&self) {
        self.changed_conditions_listeners
            .borrow_mut()
            .retain(|weak| match weak.upgrade() {
                Some(signal) => {
                    signal.set(true);
                    true
                }
                // No one is listening on the other end => remove the listener reference
                None => false,
            });
    }

    pub fn has_condition(&self, condition: &Condition) -> bool {
        self.conditions.borrow().has(condition)
    }

    fn is_immune_to_opportunity_attack(&self) -> bool {
        self.has_condition(&Condition::StanceAcrobat)
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct Cost {
    pub ap: u32,
    pub stamina: u32,
    pub mana: u32,
}

impl Cost {
    pub const fn of_ap(ap: u32) -> Self {
        Self {
            ap,
            stamina: 0,
            mana: 0,
        }
    }

    pub const fn of_mana(mana: u32) -> Self {
        Self {
            ap: 0,
            stamina: 0,
            mana,
        }
    }

    pub const fn of_stamina(stamina: u32) -> Self {
        Self {
            ap: 0,
            stamina,
            mana: 0,
        }
    }

    pub const fn default() -> Self {
        Cost {
            ap: 0,
            stamina: 0,
            mana: 0,
        }
    }

    pub fn add(&mut self, other: &Cost) {
        self.ap += other.ap;
        self.stamina += other.stamina;
        self.mana += other.mana;
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum DamageSensitivity {
    Vulnerable(Condition),
    Resistant(Condition),
}

impl DamageSensitivity {
    fn cond(&self) -> Condition {
        match self {
            DamageSensitivity::Vulnerable(cond) => *cond,
            DamageSensitivity::Resistant(cond) => *cond,
        }
    }
}

pub const RESISTANT_DMG_PENALTY_PERC: u32 = 25;
pub const VULNERABLE_DMG_BONUS_PERC: u32 = 50;

struct DamageCalculator<'a> {
    giver: Option<&'a Character>,
    receiver: &'a Character,
    damage_source: DamageSource,
    hit_type: Option<HitType>,
    damage_type: DamageType,
    extra_damage_prevention: Option<(&'static str, u32)>,
    dmg_str: Option<&'a mut String>,
    dmg_calculation: i32,
}

impl<'a> DamageCalculator<'a> {
    fn collision(receiver: &'a Character, collision: &CollisionEvent) -> Self {
        Self::generic(
            receiver,
            collision.damage,
            collision.damage_source(),
            DamageType::Regular,
        )
    }

    fn thorns(attacker: &'a Character, defender: &'a Character, amount: u32) -> Self {
        Self {
            giver: Some(defender),
            receiver: attacker,
            damage_source: DamageSource::Thorns,
            hit_type: None,
            damage_type: DamageType::Regular,
            extra_damage_prevention: None,
            dmg_str: None,
            dmg_calculation: amount as i32,
        }
    }

    fn generic(
        receiver: &'a Character,
        damage: u32,
        source: DamageSource,
        damage_type: DamageType,
    ) -> Self {
        Self {
            giver: None,
            receiver,
            damage_source: source,
            hit_type: None,
            damage_type,
            extra_damage_prevention: None,
            dmg_str: None,
            dmg_calculation: damage as i32,
        }
    }

    fn run(self, real_game: Option<&CoreGame>) -> u32 {
        let DamageCalculator {
            giver,
            receiver,
            damage_source,
            hit_type,
            damage_type,
            extra_damage_prevention,
            mut dmg_str,
            mut dmg_calculation,
        } = self;

        let mut push = |s: Cow<'static, str>| {
            if let Some(dmg_str) = dmg_str.as_mut() {
                dmg_str.push_str(s.as_ref());
            }
        };

        // Multipliers (like Crit/Vuln) do not stack.
        let mut multiplicative_amount = 0;

        if let Some(hit_type) = hit_type {
            match hit_type {
                HitType::Miss => {
                    push(" -100% |<faded>(Miss)|".into());
                    return 0;
                }
                HitType::Regular => {}
                HitType::Critical => {
                    push(format!(" +{CRIT_BONUS_PERCENTAGE}% (|<critical_hit>|)").into());
                    multiplicative_amount += (dmg_calculation as f32 * CRIT_BONUS_PERCENTAGE as f32
                        / 100.0)
                        .ceil() as i32;
                }
            }
        }

        if let Some(sensitivity) = receiver.damage_sensitivity(damage_type) {
            match sensitivity {
                DamageSensitivity::Vulnerable(cond) => {
                    push(
                        format!(
                            " +{}% (|<status>{:?}|)",
                            VULNERABLE_DMG_BONUS_PERC,
                            cond.status_id()
                        )
                        .into(),
                    );
                    multiplicative_amount +=
                        (dmg_calculation as f32 * VULNERABLE_DMG_BONUS_PERC as f32 * 0.01).ceil()
                            as i32;
                }
                DamageSensitivity::Resistant(cond) => {
                    push(
                        format!(
                            " -{}% (|<status>{:?}|)",
                            RESISTANT_DMG_PENALTY_PERC,
                            cond.status_id()
                        )
                        .into(),
                    );
                    multiplicative_amount -=
                        (dmg_calculation as f32 * RESISTANT_DMG_PENALTY_PERC as f32 * 0.01).ceil()
                            as i32;
                }
            }
        }

        if let Some(giver) = giver {
            if giver.has_condition(&Condition::BloodRage) {
                push(format!(" +{BLOOD_RAGE_DMG_BONUS_PERC}% |<faded>(Blood rage)|").into());
                multiplicative_amount +=
                    (dmg_calculation as f32 * BLOOD_RAGE_DMG_BONUS_PERC as f32 * 0.01).ceil()
                        as i32;
            }
        }

        if matches!(damage_source, DamageSource::Attack { .. }) {
            if receiver.has_condition(&Condition::Unstable) {
                push(
                    format!(
                        " +{}% (|<status>{:?}|)",
                        VULNERABLE_DMG_BONUS_PERC,
                        Condition::Unstable.status_id()
                    )
                    .into(),
                );
                multiplicative_amount +=
                    (dmg_calculation as f32 * VULNERABLE_DMG_BONUS_PERC as f32 * 0.01).ceil()
                        as i32;

                if real_game.is_some() {
                    receiver.defer_effect(
                        "Increased attack damage",
                        ApplyEffect::LoseCondition {
                            condition: Condition::Unstable,
                        },
                    );
                }
            }
        }

        dmg_calculation += multiplicative_amount;

        if receiver.has_condition(&Condition::Agony)
            && damage_source != DamageSource::Condition(Condition::Agony)
        {
            if real_game.is_some() {
                receiver.defer_effect(
                    Condition::Agony.name(),
                    ApplyEffect::LoseHealth(
                        AGONY_DMG,
                        DamageSource::Condition(Condition::Agony),
                        DamageType::Regular,
                    ),
                );
            }
        }

        if matches!(damage_source, DamageSource::Attack { .. }) {
            let protected = receiver.get_condition_stacks(Condition::Protected);
            if protected > 0 {
                push(format!(" - {protected} |<faded>(Protected)|").into());
                dmg_calculation -= protected as i32;
                if real_game.is_some() {
                    receiver.defer_effect(
                        format!("Negated {} damage", protected),
                        lose_condition(Condition::Protected),
                    );
                }
            }
        }

        if let Some((label, prevention)) = extra_damage_prevention {
            push(format!(" -{prevention} |<faded>({label})|").into());
            dmg_calculation -= prevention as i32;
        }

        // Only account for Nature's blessing when we're in real execution mode, not prediction. Predicting its effect looks
        // confusing and makes it unnecessarily difficult to understand whether the buff will be consumed.
        if real_game.is_some() {
            if dmg_calculation > 0 && receiver.has_condition(&Condition::NaturesBlessing) {
                // Technically the condition can end up negating multiple sources of damage, since we defer its removal
                // but that's ok, since it benefits the player.
                push(format!(" -100% |<faded>({})|", Condition::NaturesBlessing.name()).into());
                receiver.defer_effect(
                    format!("Negated {} damage", dmg_calculation),
                    lose_condition(Condition::NaturesBlessing),
                );
                return 0;
            }
        }

        dmg_calculation.max(0) as u32
    }
}

pub const CRIT_BONUS_PERCENTAGE: u32 = 75;

fn is_target_flanked(attacker_pos: Position, target: &Character) -> bool {
    println!(
        "Check if target {} (pos={:?}) is flanked, from attacker pos {:?} ...",
        target.name,
        target.pos(),
        attacker_pos
    );

    let target_is_immune_to_flanking = target.has_passive(PassiveSkill::ThrillOfBattle);

    if target_is_immune_to_flanking {
        return false;
    }

    if target.conditions.borrow().has(&Condition::Blinded) {
        return true;
    }

    target
        .is_engaged_by
        .borrow()
        .values()
        .any(|engager| are_flanking_target(attacker_pos, engager.pos(), target.pos()))
}

fn are_flanking_target(attacker: Position, melee_engager: Position, target: Position) -> bool {
    let engaged_from = (melee_engager.0 - target.0, melee_engager.1 - target.1);
    let (dx, dy) = (attacker.0 - target.0, attacker.1 - target.1);
    // TODO: this panicked, when using Sweeping attack, after moving to a cell where an enemy had just died (?).
    if (dx, dy) == (0, 0) {
        panic!(
            "Invalid dx,dy: {:?}. Attacker={:?}, Engager={:?}, Target={:?}",
            (dx, dy),
            attacker,
            melee_engager,
            target
        );
    }

    match engaged_from {
        // from east
        (3, eng_y) if (-1..=1).contains(&eng_y) => dx < 0 && dy.abs() <= dx.abs(),
        // from west
        (-3, eng_y) if (-1..=1).contains(&eng_y) => dx > 0 && dy.abs() <= dx.abs(),
        // from north
        (eng_x, -3) if (-1..=1).contains(&eng_x) => dy > 0 && dx.abs() <= dy.abs(),
        // from south
        (eng_x, 3) if (-1..=1).contains(&eng_x) => dy < 0 && dx.abs() <= dy.abs(),
        // from some diagonal
        (eng_x, eng_y) => {
            // from northwest
            if eng_x < 0 && eng_y < 0 {
                dx >= 0 && dy >= 0
            }
            // from northeast
            else if eng_x > 0 && eng_y < 0 {
                dx <= 0 && dy >= 0
            }
            // from southwest
            else if eng_x < 0 && eng_y > 0 {
                dx >= 0 && dy <= 0
            }
            // from southeast
            else if eng_x > 0 && eng_y > 0 {
                dx <= 0 && dy <= 0
            }
            // invalid
            else {
                // TODO: Bug / crash:
                // Invalid engagement direction: (0, -2). Engager=(9, 18), target=(9, 20)
                // When using Sweeping attack while standing above 2 targets like so?
                //
                //   XXX
                //   XXX
                //   XXX
                // 000 111
                // 000 111
                // 000 111
                //
                println!("-------------------------");
                println!(
                    "ERROR: Invalid engagement direction: {:?}. Engager={:?}, target={:?}",
                    (eng_x, eng_y),
                    melee_engager,
                    target
                );
                println!("-------------------------");
                false
            }
        }
    }
}

pub struct ChangedEquipmentSignal(RefCell<Vec<ChangedEquipmentMessage>>);

impl ChangedEquipmentSignal {
    fn write(&self, msg: ChangedEquipmentMessage) {
        self.0.borrow_mut().push(msg);
    }

    pub fn read(&self) -> Option<ChangedEquipmentMessage> {
        let mut result = None;
        for msg in self.0.borrow_mut().drain(..) {
            match msg {
                ChangedEquipmentMessage::AffectedEquipped => result = Some(msg),
                ChangedEquipmentMessage::OnlyAffectedInventory => {
                    // Don't override another claim
                    if result.is_none() {
                        result = Some(msg);
                    }
                }
            }
        }
        result
    }
}

#[derive(Copy, Clone, Debug)]
pub enum ChangedEquipmentMessage {
    AffectedEquipped,
    OnlyAffectedInventory,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Goodness {
    Good,
    Neutral,
    Bad,
}

impl Goodness {
    pub fn from_ordering(ordering: Ordering) -> Self {
        match ordering {
            Ordering::Less => Self::Bad,
            Ordering::Equal => Self::Neutral,
            Ordering::Greater => Self::Good,
        }
    }

    pub fn tag_text<'a>(&self, value: &'a str) -> Cow<'a, str> {
        match self {
            Goodness::Good => format!("|<bonus>{}|", value).into(),
            Goodness::Neutral => value.into(),
            Goodness::Bad => format!("|<penalty>{}|", value).into(),
        }
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum ActionReach {
    Yes,
    YesButDisadvantage(&'static str),
    No,
}

pub fn is_target_within_shape(
    caster_pos: Position,
    area_pos: Position,
    shape: AreaShape,
    target: &Character,
) -> bool {
    match shape {
        AreaShape::Circle(radius) => {
            //let margin = 1.42; // Just large enough to encompass the corner cells occupied by the character
            target_char_within_range_squared((f32::from(radius)).powf(2.0), area_pos, target.pos())
        }
        AreaShape::Line => {
            if target.pos() == caster_pos {
                // A caster is never hit by a line that they cast, even though they're technically in it
                false
            } else {
                line_visitor(caster_pos, area_pos, |x, y| target.occupies_cell((x, y)))
            }
        }
    }
}

pub fn within_range_squared(range_squared: f32, source: Position, destination: Position) -> bool {
    sq_distance_between(source, destination) <= range_squared
}

pub fn target_char_within_range_squared(
    range_squared: f32,
    source: Position,
    target_char_pos: Position,
) -> bool {
    for x in target_char_pos.0 - 1..=target_char_pos.0 + 1 {
        for y in target_char_pos.1 - 1..=target_char_pos.1 + 1 {
            let distance_squared = (x - source.0).pow(2) + (y - source.1).pow(2);
            if distance_squared as f32 <= range_squared {
                return true;
            }
        }
    }
    false
}

/*
This is the max distance to be considered melee:

AAA
AAA
AAABBB
   BBB
   BBB

I.e. two sides must be touching. The distance from A center to B edge
is therefore sqrt(1^2 + 2^2)
*/
pub const TOUCHING_MELEE_RANGE_SQUARED: f32 = 5.0;
pub const CENTER_MELEE_RANGE_SQUARED: f32 = 13.0;

fn within_melee(source: Position, destination: Position) -> bool {
    within_range_squared(CENTER_MELEE_RANGE_SQUARED, source, destination)
}

pub fn sq_distance_between(source: Position, destination: Position) -> f32 {
    ((destination.0 - source.0).pow(2) + (destination.1 - source.1).pow(2)) as f32
}

pub fn distance_between(source: Position, destination: Position) -> f32 {
    sq_distance_between(source, destination).sqrt()
}

#[derive(Debug, Clone)]
pub struct NumberedResource {
    name: &'static str,
    current: Cell<u32>,
    max: Cell<u32>,
}

impl NumberedResource {
    fn new(name: &'static str, max: u32) -> Self {
        Self {
            name,
            current: Cell::new(max),
            max: Cell::new(max),
        }
    }

    pub fn is_at_max(&self) -> bool {
        self.current() == self.max()
    }

    pub fn current(&self) -> u32 {
        self.current.get()
    }

    pub fn ratio(&self) -> f32 {
        self.current() as f32 / self.max() as f32
    }

    pub fn max(&self) -> u32 {
        self.max.get()
    }

    pub fn lose(&self, amount: u32) -> u32 {
        let prev = self.current.get();
        let new = self.current.get().saturating_sub(amount);
        self.current.set(new);
        prev - new
    }

    fn spend(&self, amount: u32) {
        assert!(
            amount <= self.current.get(),
            "Tried to spend {} {}, but only have {}/{}",
            amount,
            self.name,
            self.current.get(),
            self.max.get()
        );
        // The caller must have checked that we have the required amount
        self.current.set(self.current.get() - amount);
    }

    pub fn gain(&self, amount: u32) -> u32 {
        let prev = self.current.get();
        let new = (prev + amount).min(self.max.get());
        self.current.set(new);
        new - prev
    }

    pub fn set_to_max(&self) {
        self.current.set(self.max.get());
    }

    pub fn change_max_value_to(&self, new_max: u32) {
        let diff = new_max as i32 - self.max() as i32;
        self.max.set(new_max);
        let new_value = self.current() as i32 + diff;
        assert!(
            new_value >= 0 && new_value <= new_max as i32,
            "{new_value}, {new_max}"
        );
        self.current.set(new_value as u32);
        if self.current.get() > new_max {
            self.current.set(new_max);
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ArmorPiece {
    pub name: &'static str,
    pub protection: u32,
    pub limit_evasion_from_agi: Option<u32>,
    pub icon: EquipmentIconId,
    pub weight: u32,
    pub equip: EquipEffect,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct EquipEffect {
    pub bonus_spell_modifier: u32,
    pub thorns: u32,
    // TODO: Handle as on_kill_apply_self instead of being specifically healing
    pub heal_on_kill: u32,
    pub bonus_move_speed: u32,
    pub bonus_stamina_regen: u32,
    pub deflection: u32,
    pub attack_advantage_against_bleeding_target: bool,
    pub on_attack_damage_apply_self: Option<ApplyEffect>,
    pub on_attack_damage_apply: Option<ApplyEffect>,
    pub start_of_turn_apply_self: Option<ApplyEffect>,
    pub start_of_turn_maybe_apply_self: Option<(Circumstance, ApplyEffect)>,
    pub end_of_turn_apply_adjacent_allies: Option<(ApplyEffect, FlipbookId, SoundId)>,
}

impl EquipEffect {
    pub const fn default() -> Self {
        Self {
            bonus_spell_modifier: 0,
            thorns: 0,
            heal_on_kill: 0,
            bonus_move_speed: 0,
            bonus_stamina_regen: 0,
            deflection: 0,
            attack_advantage_against_bleeding_target: false,
            on_attack_damage_apply_self: None,
            on_attack_damage_apply: None,
            start_of_turn_apply_self: None,
            start_of_turn_maybe_apply_self: None,
            end_of_turn_apply_adjacent_allies: None,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum Circumstance {
    AdjacentToMultipleEnemies,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Weapon {
    pub name: &'static str,
    pub sprite: Option<EquipmentSpriteId>,
    pub icon: EquipmentIconId,
    pub range: WeaponRange,
    pub action_point_cost: u32,
    pub damage: DamageRange,
    pub grip: WeaponGrip,
    pub attack_attribute: AttackAttribute,
    pub attack_enhancement: Option<AttackEnhancement>,
    pub on_attacked_reaction: Option<OnAttackedReaction>,
    pub can_opportunity_attack_target_that_enters_range: bool,

    pub equip: EquipEffect,
    // TODO: Move these into EquipEffect instead of defining them on Weapon (although EquipEffect maybe affects spells, and these shouldn't?)
    pub on_damage: Option<AttackHitEffect>,
    pub on_kill_apply_self: Option<ApplyEffect>,
    pub weight: u32,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct DamageRange {
    min: u32,
    delta: u32,
}

impl DamageRange {
    pub const fn new(min: u32, max: u32) -> Self {
        assert!(min <= max);
        Self {
            min,
            delta: max - min,
        }
    }

    pub fn plus(self, change: i32) -> Self {
        if (self.min as i32 + change) >= 0 {
            Self {
                min: (self.min as i32 + change) as u32,
                delta: self.delta,
            }
        } else {
            Self {
                min: self.min,
                delta: (self.delta as i32 + change).max(0) as u32,
            }
        }
    }

    fn max(&self) -> u32 {
        self.min + self.delta
    }

    fn resolve(&self, factor: f32) -> u32 {
        assert!(factor >= 0.0 && factor <= 1.0, "{:?}", factor);
        let dmg_bonus = (factor.min(0.999) * (self.delta + 1) as f32).floor() as u32;
        self.min + dmg_bonus
    }
}

impl_fmt! {
    impl DamageRange;
    pub const fn const_display_fmt(&self, f: &mut const_format::Formatter<'_>) -> Result<(), const_format::Error> {
        const_format::try_!(f.write_u32_display(self.min));
        const_format::try_!(f.write_str("-"));
        const_format::try_!(f.write_u32_display(self.min+self.delta));
        Ok(())
    }
}

impl Display for DamageRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_fmt(format_args!("{}-{}", self.min, self.min + self.delta))
    }
}

impl Weapon {
    pub fn is_melee(&self) -> bool {
        matches!(self.range, WeaponRange::Melee)
    }

    pub fn weapon_type(&self) -> WeaponType {
        match self.range {
            WeaponRange::Melee => WeaponType::Melee,
            WeaponRange::Ranged(_) => WeaponType::Ranged,
        }
    }

    pub const fn default() -> Self {
        Self {
            name: "",
            sprite: None,
            icon: EquipmentIconId::Undefined,
            range: WeaponRange::Melee,
            action_point_cost: 3,
            damage: DamageRange::new(1, 2),
            grip: WeaponGrip::MainHand,
            attack_attribute: AttackAttribute::Strength,
            attack_enhancement: None,
            on_attacked_reaction: None,
            can_opportunity_attack_target_that_enters_range: false,
            equip: EquipEffect::default(),
            on_damage: None,
            on_kill_apply_self: None,
            weight: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    pub name: &'static str,
    pub description: &'static str,
    pub icon: EquipmentIconId,
    pub bonus_penetration: u32,
    pub on_damage_apply: Option<ApplyEffect>,
    pub circle_effect: Option<CircleEffect>,
    pub resolve_sound: Option<SoundId>,
    pub resolve_animation: Option<FlipbookId>,
}

impl Arrow {
    pub const fn default() -> Self {
        Self {
            name: "",
            description: "",
            icon: EquipmentIconId::Undefined,
            bonus_penetration: 0,
            on_damage_apply: None,
            circle_effect: None,
            resolve_sound: None,
            resolve_animation: None,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Trinket {
    pub name: &'static str,
    pub description: &'static str,
    pub sprite: Option<EquipmentSpriteId>,
    pub icon: EquipmentIconId,
    pub equip: EquipEffect,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Shield {
    pub name: &'static str,
    pub sprite: Option<EquipmentSpriteId>,
    pub icon: EquipmentIconId,
    pub evasion: u32,
    pub armor: u32,
    pub on_hit_reaction: Option<OnHitReaction>,
    pub on_attacked_reaction: Option<OnAttackedReaction>,
    pub weight: u32,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum AttackAttribute {
    Strength,
    Agility,
    Finesse,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum WeaponGrip {
    Light,
    MainHand,
    Versatile,
    TwoHanded,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum WeaponRange {
    Melee,
    Ranged(f32),
}

impl Display for WeaponRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Melee => f.write_str("melee"),
            Self::Ranged(range) => f.write_fmt(format_args!("{}", range)),
        }
    }
}

impl WeaponRange {
    pub fn squared(&self) -> f32 {
        match self {
            Self::Melee => TOUCHING_MELEE_RANGE_SQUARED,
            Self::Ranged(range) => range.powf(2.0),
        }
    }

    pub fn center_to_center_squared(&self) -> f32 {
        match self {
            // 2^ + 3^2
            WeaponRange::Melee => CENTER_MELEE_RANGE_SQUARED,
            // Add sqrt(2.0) to reach one extra diagonal cell, i.e. to the center cell of the target (?)
            WeaponRange::Ranged(range) => (range + f32::sqrt(2.0)).powf(2.0),
        }
    }

    pub fn into_range(self) -> Range {
        match self {
            Self::Melee => Range::Melee,
            Self::Ranged(r) => Range::f32(r),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Hash)]
pub enum Range {
    Melee,
    Tenths(u32),
}

impl Display for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Range::Melee => f.write_str("melee"),
            Range::Tenths(range) => f.write_fmt(format_args!("{:.1}", (*range as f32 / 10.0))),
        }
    }
}

impl Range {
    pub const fn f32(f: f32) -> Self {
        Self::Tenths((f * 10.0).floor() as u32)
    }

    pub const fn of(u: u32) -> Self {
        Self::Tenths(u * 10)
    }

    pub fn squared(&self) -> f32 {
        match self {
            Range::Melee => TOUCHING_MELEE_RANGE_SQUARED,
            Range::Tenths(tenths) => (*tenths as f32 / 10.0).powf(2.0),
        }
    }

    pub fn center_to_center_squared(&self) -> f32 {
        let range = match self {
            Range::Melee => return CENTER_MELEE_RANGE_SQUARED,
            Range::Tenths(range) => *range as f32,
        };

        // Add sqrt(2.0) to reach one extra diagonal cell, i.e. to the center cell of the target (?)
        (range + f32::sqrt(2.0)).powf(2.0)
    }

    pub fn plus(&self, n: u32) -> Range {
        match self {
            Range::Melee => Range::f32(TOUCHING_MELEE_RANGE_SQUARED.sqrt() + n as f32),
            Range::Tenths(tenths) => Range::Tenths(tenths + n * 10),
        }
    }

    pub fn plus_tenths(&self, n: u32) -> Range {
        match self {
            Range::Melee => Range::f32(TOUCHING_MELEE_RANGE_SQUARED.sqrt() + n as f32 * 10.0),
            Range::Tenths(tenths) => Range::Tenths(tenths + n),
        }
    }

    pub fn range_with_icon(&self) -> String {
        match self {
            Range::Melee => "melee".to_string(),
            Range::Tenths(..) => format!("|<range>| {:.1}", f32::from(*self)),
        }
    }

    pub fn radius_with_icon(&self) -> String {
        match self {
            Range::Melee => "melee".to_string(),
            Range::Tenths(..) => format!("|<radius>| {:.1}", f32::from(*self)),
        }
    }
}

impl From<Range> for f32 {
    fn from(range: Range) -> Self {
        match range {
            Range::Melee => TOUCHING_MELEE_RANGE_SQUARED.sqrt(),
            Range::Tenths(tenths) => tenths as f32 / 10.0,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum RollContributor {
    Advantage(i32),
    FlatAmount(i32),
    OtherNegative,
    OtherPositive,
}

impl RollContributor {
    pub fn goodness(&self) -> Goodness {
        match self {
            RollContributor::Advantage(n) => {
                if *n > 0 {
                    Goodness::Good
                } else if *n < 0 {
                    Goodness::Bad
                } else {
                    unreachable!()
                }
            }
            RollContributor::FlatAmount(n) => {
                if *n > 0 {
                    Goodness::Good
                } else if *n < 0 {
                    Goodness::Bad
                } else {
                    unreachable!()
                }
            }
            RollContributor::OtherNegative => Goodness::Bad,
            RollContributor::OtherPositive => Goodness::Good,
        }
    }

    pub fn advantage(&self) -> i32 {
        match self {
            RollContributor::Advantage(n) => *n,
            _ => 0,
        }
    }

    pub fn flat_amount(&self) -> i32 {
        match self {
            RollContributor::FlatAmount(n) => *n,
            _ => 0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum EquipmentEntry {
    Weapon(Weapon),
    Shield(Shield),
    Armor(ArmorPiece),
    Arrows(ArrowStack),
    Trinket(Trinket),
    Consumable(ConsumableStack),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConsumableStack {
    pub consumable: &'static Consumable,
    pub quantity: u32,
}

impl ConsumableStack {
    pub fn single(consumable: &'static Consumable) -> Self {
        Self {
            consumable,
            quantity: 1,
        }
    }

    pub fn new(consumable: &'static Consumable, quantity: u32) -> Self {
        Self {
            consumable,
            quantity,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowStack {
    pub arrow: &'static Arrow,
    pub quantity: u32,
}

impl ArrowStack {
    pub fn new(arrow: &'static Arrow, quantity: u32) -> Self {
        Self { arrow, quantity }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Consumable {
    pub name: &'static str,
    pub icon: EquipmentIconId,
    pub weight: u32,
    pub ability: &'static Ability,
}

impl Consumable {
    pub const fn default() -> Self {
        Self {
            name: "NO_NAME",
            icon: EquipmentIconId::Undefined,
            weight: 0,
            ability: &UNDEFINED_ABILITY,
        }
    }
}

impl EquipmentEntry {
    pub fn name(&self) -> &'static str {
        match self {
            EquipmentEntry::Weapon(weapon) => weapon.name,
            EquipmentEntry::Shield(shield) => shield.name,
            EquipmentEntry::Armor(armor) => armor.name,
            EquipmentEntry::Arrows(stack) => stack.arrow.name,
            EquipmentEntry::Trinket(trinket) => trinket.name,
            EquipmentEntry::Consumable(stack) => stack.consumable.name,
        }
    }

    pub fn icon(&self) -> EquipmentIconId {
        match self {
            EquipmentEntry::Weapon(weapon) => weapon.icon,
            EquipmentEntry::Shield(shield) => shield.icon,
            EquipmentEntry::Armor(armor) => armor.icon,
            EquipmentEntry::Arrows(stack) => stack.arrow.icon,
            EquipmentEntry::Trinket(trinket) => trinket.icon,
            EquipmentEntry::Consumable(stack) => stack.consumable.icon,
        }
    }

    fn weight(&self) -> u32 {
        match self {
            EquipmentEntry::Weapon(weapon) => weapon.weight,
            EquipmentEntry::Shield(shield) => shield.weight,
            EquipmentEntry::Armor(armor) => armor.weight,
            EquipmentEntry::Arrows(..) => 0,
            EquipmentEntry::Trinket(..) => 0,
            EquipmentEntry::Consumable(stack) => stack.consumable.weight * stack.quantity,
        }
    }

    pub fn slot_role(&self) -> Option<EquipmentSlotRole> {
        match self {
            EquipmentEntry::Weapon(..) => Some(EquipmentSlotRole::MainHand),
            EquipmentEntry::Shield(..) => Some(EquipmentSlotRole::OffHand),
            EquipmentEntry::Armor(..) => Some(EquipmentSlotRole::Armor),
            EquipmentEntry::Arrows(..) => Some(EquipmentSlotRole::Arrows),
            EquipmentEntry::Trinket(..) => Some(EquipmentSlotRole::Trinket),
            EquipmentEntry::Consumable(..) => None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum EquipmentSlotRole {
    MainHand,
    OffHand,
    Armor,
    Arrows,
    Trinket,
    Inventory(usize),
    PartyStash(usize),
}

impl EquipmentSlotRole {
    fn from_hand_type(hand: HandType) -> Self {
        match hand {
            HandType::MainHand => Self::MainHand,
            HandType::OffHand => Self::OffHand,
        }
    }

    pub fn is_equipped(&self) -> bool {
        use EquipmentSlotRole::*;
        match self {
            MainHand | OffHand | Armor | Trinket => true,
            Inventory(..) | PartyStash(..) | Arrows => false,
        }
    }
}

pub const fn apply_condition(condition: Condition) -> ApplyEffect {
    ApplyEffect::Condition(ApplyCondition::of(condition))
}

pub const fn apply_condition_stacks(condition: Condition, stacks: u32) -> ApplyEffect {
    ApplyEffect::Condition(ApplyCondition::stacks(condition, stacks))
}

pub const fn apply_condition_rounds(condition: Condition, rounds: u32) -> ApplyEffect {
    ApplyEffect::Condition(ApplyCondition::rounds(condition, rounds))
}

pub const fn lose_condition(condition: Condition) -> ApplyEffect {
    ApplyEffect::LoseCondition { condition }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum PassiveSkill {
    HardenedSkin,
    WeaponProficiency,
    CriticalCharge,
    Reaper,
    BloodRage,
    ThrillOfBattle,
    Honorless,
    Vigilant,
    RisingTemper,
    SwampDweller,
    Slasher,
    ShieldBearer,
    Undead,
}

impl PassiveSkill {
    pub fn name(&self) -> &'static str {
        use PassiveSkill::*;
        match self {
            HardenedSkin => "Hardened skin",
            WeaponProficiency => "Weapon proficiency",
            CriticalCharge => "Critical charge",
            Reaper => "Reaper",
            BloodRage => "Blood rage",
            ThrillOfBattle => "Thrill of battle",
            Honorless => "Honorless",
            Vigilant => "Vigilant",
            RisingTemper => "Rising temper",
            SwampDweller => "Swamp dweller",
            Slasher => "Slasher",
            ShieldBearer => "Shield bearer",
            Undead => "Undead",
        }
    }

    pub fn icon(&self) -> IconId {
        use PassiveSkill::*;
        match self {
            HardenedSkin => IconId::HardenedSkin,
            WeaponProficiency => IconId::WeaponProficiency,
            CriticalCharge => IconId::CriticalCharge,
            Reaper => IconId::Reaper,
            // TODO: unique icon
            BloodRage => IconId::Rage,
            // TODO: unique icon
            ThrillOfBattle => IconId::MeleeAttack,
            // TODO: unique icon
            Honorless => IconId::RangedAttack,
            // TODO: unique icon
            Vigilant => IconId::MeleeAttack,
            // TODO: unique icon
            RisingTemper => IconId::Rage,
            SwampDweller => IconId::SwampDweller,

            Slasher => IconId::Slashing,
            ShieldBearer => IconId::ShieldBash,
            Undead => IconId::Undead,
        }
    }

    pub fn description(&self) -> Cow<'static, str> {
        use PassiveSkill::*;
        match self {
            HardenedSkin => "|<value>+1| |<shield>| armor".into(),
            WeaponProficiency => "|<critical_hit>| |<trigger>On critical hit:| Attacks penetrate |<value>2| |<shield>| armor.".into(),
            CriticalCharge => "|<value>+3| |<blue_dice>| |<stat>Spell|, while at/below |<value>50%| |<mana>| mana.".into(),
            Reaper => "|<trigger>On kill:| gain |<value>2| |<stamina>| stamina and |<value>2| |<ap>| AP |<faded>(once per turn)|.".into(),
            BloodRage => format!(
                "|<value>+{BLOOD_RAGE_DMG_BONUS_PERC}%| attack damage, \
                while at/below |<value>50%| |<heart>| health. Immune to |<keyword>Near-death|."
            ).into(),
            ThrillOfBattle => "|<value>+3| |<mixed_dice>||<stat>Attack/Spell|, while adjacent to more than one enemy. Immune to |<keyword>Flanked|.".into(),
            Honorless => "Attacks deal |<value>+1| damage against |<keyword>Flanked| targets.".into(),
            Vigilant => "Can |<reaction>| opportunity attack an enemy, even while engaging with another enemy.".into(),
            RisingTemper => format!("|<trigger>End of turn:| gain |<value>1| {}", Condition::Ferocity.name_with_icon()).into(),
            SwampDweller => format!("Immune to {}. While standing in water, the water is |<keyword>Poisonous|.", Condition::Poisoned.name_with_icon()).into(),
            Slasher => format!("Inflicts {} when dealing attack damage.", Condition::Bleeding.name_with_icon()).into(),
            ShieldBearer => format!("Blocks one attack per turn (|<value>-{}| damage).", SHIELD_BEARER_BLOCK_AMOUNT).into(),
            Undead => format!("Immune to {}. |<value>-35%| |<boot>| movement speed.", Condition::Bleeding.name_with_icon()).into(),
        }
    }

    pub fn keywords(&self) -> &'static [Keyword] {
        use PassiveSkill::*;
        match self {
            BloodRage => &[Keyword::Cond(Condition::NearDeath, None)],
            RisingTemper => &[Keyword::Cond(Condition::Ferocity, None)],
            SwampDweller => &[Keyword::Cond(Condition::Poisoned, None)],
            Slasher => &[Keyword::Cond(Condition::Bleeding, None)],
            ShieldBearer => &[Keyword::Cond(
                Condition::Protected,
                Some(SHIELD_BEARER_BLOCK_AMOUNT),
            )],
            Undead => &[Keyword::Cond(Condition::Bleeding, None)],
            WeaponProficiency => &[Keyword::Crit],
            _ => &[],
        }
    }
}
