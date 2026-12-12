use core::f32;
use std::{
    cell::{Cell, RefCell},
    fmt::Write,
    iter,
    ops::Deref,
    rc::Rc,
};

use macroquad::rand::ChooseRandom;
use rand::{random_bool, random_range, Rng};

use crate::{
    core::{
        distance_between, sq_distance_between, Ability, AbilityId, AbilityTarget, Action,
        ActionReach, ActionTarget, Character, CharacterId, Condition, CoreGame, HandType,
        OnAttackedReaction, OnAttackedReactionTarget, OnHitReaction, Position, Range,
        TargetAcquisition, TargetPoint, UseAbility, CENTER_MELEE_RANGE_SQUARED,
    },
    data::{DRAUG_CLAW, ENEMY_ESCAPE, HULDRA_BLOOD_MAGIC, HULDRA_INFECT},
    grid::{ControlPoint, PointTargetKind},
    pathfind::{Path, PathfindGrid, TraversalType},
    util::CustomShuffle,
};

#[derive(Debug, Clone)]
pub enum BotBehaviour {
    Huldra(HuldraBehaviour),
    Draug(DraugBehaviour),
    Fighter(FighterBehaviour),
    Mage(MageBehaviour),
    LootGoblin(LootgoblinBehaviour),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LootgoblinBehaviour {}

impl LootgoblinBehaviour {
    fn get_goal(&self, game: &CoreGame) -> BotGoal {
        let control_points = game.pathfind_grid.control_points();
        let exit_pos = control_points
            .iter()
            .filter(|(_pos, control_point)| **control_point == ControlPoint::Exit)
            .next()
            .map(|v| v.0);

        let bot = game.characters.get_rc(game.active_character_id);

        let action = if let Some(pos) = exit_pos {
            if bot.pos() == *pos {
                BotAction::Ability(&ENEMY_ESCAPE)
            } else {
                BotAction::MoveTo(*pos)
            }
        } else {
            BotAction::MoveTo(bot.pos())
        };

        BotGoal {
            actions: vec![(action, None)],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DraugBehaviour {
    target_selection: EnemyTargetSelection,
}

impl DraugBehaviour {
    fn get_goal(&self, game: &CoreGame) -> BotGoal {
        let bot = game.characters.get_rc(game.active_character_id);

        let range = DRAUG_CLAW.target.range(&[]).unwrap();

        let target = self.target_selection.run(game, range);

        let candidates = candidate_ability_actions(bot);

        let mut actions = vec![];
        for action in candidates {
            let action = match action {
                BotAction::Attack => (action, Some(target.clone())),
                BotAction::Ability(..) => (action, Some(target.clone())),
                BotAction::MoveTo(..) => (action, None),
            };
            actions.push(action);
        }

        BotGoal { actions }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MageBehaviour {
    target_selection: EnemyTargetSelection,
    preferred: Vec<BotAction>,
}

impl MageBehaviour {
    pub fn new(preferred: Vec<BotAction>) -> Self {
        Self {
            target_selection: Default::default(),
            preferred,
        }
    }

    fn get_goal(&self, game: &CoreGame) -> BotGoal {
        let bot = game.characters.get_rc(game.active_character_id);

        let mut actions = vec![];

        for action in &self.preferred {
            if let BotAction::Ability(ability) = *action {
                if !bot.can_use_ability(ability, &[]).is_ok() {
                    continue;
                }
            }

            let range = match action {
                BotAction::Attack => bot.attack_range(HandType::MainHand, &[]),
                BotAction::Ability(ability) => ability.target.range(&[]).unwrap_or(Range::Melee),
                BotAction::MoveTo(_) => Range::Melee,
            };

            let target = self.target_selection.run(game, range);

            let action = match action {
                BotAction::Attack => (*action, Some(target.clone())),
                BotAction::Ability(..) => (*action, Some(target.clone())),
                BotAction::MoveTo(..) => (*action, None),
            };
            actions.push(action);
        }

        BotGoal { actions }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HuldraBehaviour {
    saved_goal: Cell<Option<(BotAction, Option<CharacterId>)>>,
    last_action: Cell<Option<AbilityId>>,
}

impl HuldraBehaviour {
    fn run(&self, game: &CoreGame) -> Option<Action> {
        let action: (BotAction, Option<Rc<Character>>);

        let bot = game.active_character();

        let mut rng = rand::rng();

        let is_healing_warranted = game
            .enemies()
            .any(|char| char.health.current() < char.health.max() - 5);

        let heal = BotAction::Ability(&HULDRA_BLOOD_MAGIC);
        let inflict_wounds = BotAction::Ability(&HULDRA_INFECT);
        //let inflict_horrors = BotAction::SingleEnemyTarget(HULDRA_INFLICT_HORRORS);

        if let Some((saved_action, saved_target)) = self.saved_goal.get() {
            action = (
                saved_action,
                saved_target.map(|id| Rc::clone(game.characters.get_rc(id))),
            );
            self.saved_goal.set(None);
        } else if self.last_action.get() != Some(AbilityId::HuldraHeal)
            && is_healing_warranted
            && rng.random_bool(0.7)
        {
            let target: &Rc<Character> = game
                .enemies()
                .min_by(|a, b| a.health.ratio().total_cmp(&b.health.ratio()))
                .unwrap();

            action = (heal, Some(Rc::clone(target)));
            dbg!("NEW Huldra HEAL GOAL: {:?}", target.id());
        } else {
            let mut player_chars: Vec<&Rc<Character>> = game.player_characters().collect();

            player_chars.sort_by_key(|ch| {
                let range = HULDRA_INFECT.target.range(&[]).unwrap();
                let distance_to = find_path(game, bot, ch, range)
                    .map(|p| p.total_distance)
                    .unwrap_or(f32::MAX);

                let mut cost = (distance_to * 10.0) as u32;
                if ch.has_condition(&Condition::Poisoned) {
                    // down-prioritize if already poisoned
                    cost += 100;
                }
                cost
            });

            let target = player_chars[0];

            dbg!("NEW Huldra WOUND GOAL: {:?}", target.id());

            action = (inflict_wounds, Some(Rc::clone(target)));
        }

        let goal = BotGoal {
            actions: vec![action],
            //fallback_actions: vec![inflict_wounds, heal],
        };

        let chosen_action = pursue_goal(game, goal.clone());

        if let Some(action) = &chosen_action {
            match action {
                Action::UseAbility(use_ability) => {
                    self.last_action.set(Some(use_ability.ability.id));
                }
                Action::Move { .. } => {
                    // We probably chose movement to get into range, so we should stick to the same action
                    self.saved_goal.set(Some((
                        goal.actions[0].0,
                        goal.actions[0].1.as_ref().map(|ch| ch.id()),
                    )));
                }
                _ => {}
            }
        }

        chosen_action
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GenericBehaviour {
    current_goal: Cell<Option<(BotAction, Option<CharacterId>)>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FighterBehaviour {
    target_selection: EnemyTargetSelection,
    prefer_attacking: bool,
}

impl FighterBehaviour {
    pub fn new(prefer_attacking: bool) -> Self {
        Self {
            target_selection: Default::default(),
            prefer_attacking,
        }
    }

    fn get_goal(&self, game: &CoreGame) -> BotGoal {
        let bot = game.characters.get_rc(game.active_character_id);
        let attack = bot.attack_action().unwrap();
        let weapon_range = bot.weapon(attack.hand).unwrap().range.into_range();

        let target = self.target_selection.run(game, weapon_range);

        let mut candidates = candidate_ability_actions(bot);

        if self.prefer_attacking && rand::random_bool(0.7) {
            candidates.insert(0, BotAction::Attack);
        } else {
            candidates.push(BotAction::Attack);
            CustomShuffle::shuffle(&mut candidates);
        }

        let mut actions = vec![];
        for action in candidates {
            let action = match action {
                BotAction::Attack => (action, Some(target.clone())),
                BotAction::Ability(..) => (action, Some(target.clone())),
                BotAction::MoveTo(..) => (action, None),
            };
            actions.push(action);
        }

        BotGoal { actions }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
struct EnemyTargetSelection {
    current_target: RefCell<Option<CurrentTarget>>,
}

#[derive(Debug, Clone, PartialEq, Default)]
struct CurrentTarget {
    character_id: CharacterId,
    num_actions_landed: u32,
}

impl EnemyTargetSelection {
    fn increment_actions_landed(&self) {
        self.current_target
            .borrow_mut()
            .as_mut()
            .unwrap()
            .num_actions_landed += 1;
    }

    fn run<'a>(&self, game: &'a CoreGame, action_range: Range) -> Rc<Character> {
        let bot = game.active_character();

        // Player chars are grouped into buckets, depending on how far the bot would need to move
        // to reach them with an action
        // 0: ---
        // 1: ---
        // 2: 0
        // 3: <= 4
        // 4: <= 8
        // 5: <= 12
        // 6: <= 16
        // 7: <= 20
        // 8: <= 24
        // 9: > 24

        let mut player_buckets: [Vec<&Rc<Character>>; 10] = Default::default();

        for ch in game.player_characters() {
            let mut idx = player_buckets.len() - 1;
            if let Some(path) = find_path(game, bot, ch, action_range) {
                // The first two buckets are reserved for "selected target but haven't yet acted against it"
                idx = 2 + (path.total_distance / 4.0).ceil() as usize;
                if path.is_fallback {
                    idx = player_buckets.len() - 1;
                }
            }

            if let Some(target) = self.current_target.borrow().as_ref() {
                if target.character_id == ch.id() {
                    let idx_change = if target.num_actions_landed == 0 {
                        // Haven't acted against target yet => strongly encourage to stick to it
                        -2
                    } else {
                        // more actions have been landed => more likely to switch from it
                        target.num_actions_landed as i32 - 1
                    };
                    println!(
                        "current target ({}), actions landed: {}, idx change: {}",
                        ch.name, target.num_actions_landed, idx_change
                    );
                    idx = ((idx as i32) + idx_change).max(0) as usize;
                }
            }

            idx = idx.min(player_buckets.len() - 1);

            player_buckets[idx].push(ch);
        }

        println!("Player buckets:");
        for (i, bkt) in player_buckets.iter().enumerate() {
            if !bkt.is_empty() {
                println!("{}: ", i);
            }
            for ch in bkt {
                println!("  {}", ch.name);
            }
        }

        println!("Looking for target in buckets...");
        let mut target = None;
        for bucket in player_buckets {
            if !bucket.is_empty() {
                println!("bucket len: {}", bucket.len());
            }
            // Random chance to keep iterating and potentially find a (worse) target in a later bucket
            if target.is_some() && random_bool(0.5) {
                break;
            }
            if bucket.is_empty() {
                continue;
            }
            target = Some(bucket[random_range(0..bucket.len())]);
            println!("preliminary target: {}", target.unwrap().name);
        }
        let target = target.unwrap();

        println!("Target: {}", target.name);

        let sticking_to_current_target = self
            .current_target
            .borrow()
            .as_ref()
            .map(|current| current.character_id == target.id())
            .unwrap_or(false);

        if !sticking_to_current_target {
            println!(
                "Changed target(from {:?} to {})",
                self.current_target.borrow(),
                target.id()
            );
            *self.current_target.borrow_mut() = Some(CurrentTarget {
                character_id: target.id(),
                num_actions_landed: 0,
            });
        }

        Rc::clone(target)
    }
}

const EXPLORATION_RANGE: f32 = 60.0;

pub fn bot_choose_action(game: &CoreGame) -> Option<Action> {
    let character = game.active_character();
    assert!(!character.player_controlled());

    dbg!("BOT CHOOSING ACTION ...");

    if character.is_channeling_ability() {
        println!("Bot is channeling ability and cannot do more this turn.");
        return None;
    }

    let result = match character.kind.unwrap_bot_behaviour() {
        BotBehaviour::Huldra(huldra) => huldra.run(game),
        BotBehaviour::Fighter(fighter) => pursue_goal(game, fighter.get_goal(game)),
        BotBehaviour::Draug(draug) => pursue_goal(game, draug.get_goal(game)),
        BotBehaviour::LootGoblin(goblin) => pursue_goal(game, goblin.get_goal(game)),
        BotBehaviour::Mage(mage) => pursue_goal(game, mage.get_goal(game)),
    };
    println!("Bot chose: {:?}", result);

    if result
        .as_ref()
        .map(|a| a.character_target())
        .unwrap_or_default()
        .is_some()
    {
        match character.kind.unwrap_bot_behaviour() {
            BotBehaviour::Draug(behaviour) => {
                behaviour.target_selection.increment_actions_landed();
            }
            BotBehaviour::Fighter(behaviour) => {
                behaviour.target_selection.increment_actions_landed();
            }
            _ => {}
        }
    }

    result
}

#[derive(Clone)]
struct BotGoal {
    actions: Vec<(BotAction, Option<Rc<Character>>)>,
}

impl std::fmt::Debug for BotGoal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug_struct = f.debug_struct("BotGoal");
        let mut s = &mut debug_struct;
        for a in &self.actions {
            s = s.field(
                "action",
                &(a.0, a.1.as_ref().map(|ch| (ch.name.clone(), ch.id()))),
            );
        }

        s.finish()
    }
}

fn pursue_goal(game: &CoreGame, goal: BotGoal) -> Option<Action> {
    let bot = game.active_character();
    println!("--------------------");
    println!("Run fighter behaviour ({} #{})", bot.name, bot.id());
    println!("--------------------");
    assert!(!bot.player_controlled());

    println!("bot AP: {}", bot.action_points.current());

    dbg!(("bot goal: {:?}", &goal));

    for (action, goal_target) in &goal.actions {
        match action {
            BotAction::Attack => {
                let goal_target = goal_target.as_ref().unwrap();
                if bot.can_attack(bot.attack_action().unwrap(), &[]).is_ok()
                    && attack_reaches(bot, goal_target, &game.pathfind_grid)
                {
                    return Some(attack_action(bot, goal_target));
                }
                let weapon_range = bot.attack_weapon_range().unwrap().into_range();
                if let Some(path) = find_path(game, bot, &goal_target, weapon_range) {
                    return convert_path_to_move_action(bot, path);
                }
            }
            BotAction::Ability(ability) => match &ability.target {
                AbilityTarget::Character { .. } => {
                    if let Some(a) =
                        maybe_ability_action(bot, ability, goal_target.as_deref(), game)
                    {
                        return Some(a);
                    }
                    let range = ability.target.range(&[]).unwrap();
                    if let Some(path) = find_path(game, bot, goal_target.as_ref().unwrap(), range) {
                        return convert_path_to_move_action(bot, path);
                    }
                }
                AbilityTarget::None { .. } => {
                    if let Some(a) = maybe_ability_action(bot, ability, None, game) {
                        return Some(a);
                    }
                }
                AbilityTarget::Projectile { range, .. }
                | AbilityTarget::PositionCircle { range, .. }
                | AbilityTarget::Line { range, .. } => {
                    if let Some(a) =
                        maybe_ability_action(bot, ability, goal_target.as_deref(), game)
                    {
                        return Some(a);
                    }
                    let goal_target = goal_target.as_ref().unwrap();
                    if let Some(path) = find_path(game, bot, &goal_target, *range) {
                        return convert_path_to_move_action(bot, path);
                    }
                }

                unhandled => todo!("Bot ability target: {unhandled:?}"),
            },

            BotAction::MoveTo(pos) => {
                let path = game.pathfind_grid.find_shortest_path_to_proximity(
                    bot.id(),
                    bot.pos(),
                    *pos,
                    0.0,
                    EXPLORATION_RANGE,
                    true,
                    TraversalType::SlowedDownBySurface,
                );
                if let Some(path) = path {
                    return convert_path_to_move_action(bot, path);
                }
            }
        }
    }

    let mut player_chars: Vec<&Rc<Character>> = game.player_characters().collect();
    player_chars.shuffle();

    let mut bot_chars: Vec<&Rc<Character>> = game.enemies().collect();
    bot_chars.shuffle();

    for (action, _target) in &goal.actions {
        match action {
            BotAction::Attack => {
                if bot.can_attack(bot.attack_action().unwrap(), &[]).is_ok() {
                    for player_char in &player_chars {
                        if attack_reaches(bot, player_char, &game.pathfind_grid) {
                            println!("bot attacks someone before moving to target");
                            return Some(attack_action(bot, player_char));
                        }
                    }
                }
            }
            BotAction::Ability(ability) => match &ability.target {
                AbilityTarget::Character { acquisition, .. } => match acquisition {
                    TargetAcquisition::Allies => {
                        for bot_char in &bot_chars {
                            if let Some(a) =
                                maybe_ability_action(bot, ability, Some(bot_char), game)
                            {
                                return Some(a);
                            }
                        }
                    }
                    TargetAcquisition::Enemies | TargetAcquisition::Any => {
                        for player_char in &player_chars {
                            if let Some(a) =
                                maybe_ability_action(bot, ability, Some(player_char), game)
                            {
                                return Some(a);
                            }
                        }
                    }
                },
                AbilityTarget::Projectile { .. } | AbilityTarget::Line { .. } => {
                    for player_char in &player_chars {
                        if let Some(a) = maybe_ability_action(bot, ability, Some(player_char), game)
                        {
                            return Some(a);
                        }
                    }
                }
                AbilityTarget::None { .. } => {
                    if let Some(a) = maybe_ability_action(bot, ability, None, game) {
                        println!("bot uses nontargeted ability as fallback");
                        return Some(a);
                    }
                }
                unhandled => todo!("Bot target: {:?}", unhandled),
            },

            BotAction::MoveTo(..) => {
                panic!("MoveTo shouldn't be used as a fallback action");
            }
        }
    }

    println!("No bot action");

    // There are valid cases where a bot cannot take any action (such as not having enough AP, and not enough movement to get anywhere interesting)
    None
}

fn maybe_ability_action(
    bot: &Character,
    ability: &'static Ability,
    target: Option<&Character>,
    game: &CoreGame,
) -> Option<Action> {
    if bot.can_use_ability(ability, &[]).is_ok() && may_use(bot, ability, target) {
        if let Some(target) = target {
            match &ability.target {
                AbilityTarget::Projectile { range, .. } => {
                    let target_line = game.pathfind_grid.calculate_target_line(
                        *range,
                        bot,
                        target.pos(),
                        PointTargetKind::Projectile,
                    );
                    return Some(ability_action(
                        ability,
                        ActionTarget::TargetLine {
                            tl: target_line,
                            kind: PointTargetKind::Projectile,
                        },
                    ));
                }
                AbilityTarget::PositionCircle { .. } => {
                    if bot.reaches_with_ability(ability, &[], TargetPoint::Pos(target.pos())) {
                        return Some(ability_action(
                            ability,
                            ActionTarget::Position(target.pos()),
                        ));
                    }
                }
                AbilityTarget::Line { range, .. } => {
                    if ability_reaches(bot, target, ability, &game.pathfind_grid) {
                        let target_line = game.pathfind_grid.calculate_target_line(
                            *range,
                            bot,
                            target.pos(),
                            PointTargetKind::Line,
                        );
                        return Some(ability_action(
                            ability,
                            ActionTarget::TargetLine {
                                tl: target_line,
                                kind: PointTargetKind::Line,
                            },
                        ));
                    }
                }
                AbilityTarget::Character { .. } => {
                    if ability_reaches(bot, target, ability, &game.pathfind_grid) {
                        return Some(single_target_ability_action(ability, target));
                    }
                }
                unhandled => todo!("unhandled: {:?}", unhandled),
            }
        } else {
            return Some(ability_action(ability, ActionTarget::None));
        }
    }
    None
}

fn candidate_ability_actions(bot: &Character) -> Vec<BotAction> {
    let mut candidates = vec![];

    for a in bot.known_abilities() {
        candidates.push(BotAction::Ability(a));
    }

    CustomShuffle::shuffle(&mut candidates);
    candidates
}

fn find_path(
    game: &CoreGame,
    bot: &Character,
    target: &Character,
    action_range: Range,
) -> Option<Path> {
    let proximity_squared = match action_range {
        Range::Melee => CENTER_MELEE_RANGE_SQUARED,
        // Strictly speaking we may be requesting to get slightly closer to the target than necessary
        // since ability/weapon ranges are measured from the actor's center to any cell occupied by
        // the target (and the proximity value used by the pathfinder is measured from center to center),
        // but previously we converted from that range to a supposed 'center to center' range
        // in a way that was completely unsound and resulted in an overestimation of the action's range
        // in certain cases which meant: the bot moved to a location where it thought it would reach, but
        // then it didn't reach.
        Range::Tenths(tenths) => (tenths as f32 / 10.0).powf(2.0),
    };
    game.pathfind_grid.find_shortest_path_to_proximity(
        bot.id(),
        bot.pos(),
        target.pos(),
        proximity_squared,
        EXPLORATION_RANGE,
        true,
        TraversalType::SlowedDownBySurface,
    )
}

#[derive(Copy, Clone, PartialEq)]
pub enum BotAction {
    Attack,
    Ability(&'static Ability),
    MoveTo(Position),
}

impl std::fmt::Debug for BotAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Attack => write!(f, "Attack"),
            Self::Ability(ability) => f.debug_tuple("Ability").field(&ability.name).finish(),
            Self::MoveTo(pos) => f.write_fmt(format_args!("MoveTo({:?})", pos)),
        }
    }
}

fn attack_action(bot: &Character, target: &Character) -> Action {
    let mut enhancements = vec![];

    if random_bool(0.5) {
        if let Some(e) = bot.known_attack_enhancements.borrow().first() {
            enhancements.push(*e);
        }
    }

    Action::Attack {
        hand: HandType::MainHand,
        enhancements,
        target: target.id(),
    }
}

fn single_target_ability_action(ability: &'static Ability, target: &Character) -> Action {
    ability_action(ability, ActionTarget::Character(target.id(), None))
}

fn ability_action(ability: &'static Ability, target: ActionTarget) -> Action {
    Action::UseAbility(UseAbility {
        ability,
        enhancements: vec![],
        target,
        equipment_index_to_consume: None,
    })
}

fn attack_reaches(bot: &Character, target: &Character, pathfind_grid: &PathfindGrid) -> bool {
    println!("bot::attack_reaches()...");
    let action_reach = bot
        .reaches_with_attack(HandType::MainHand, target.pos(), iter::empty())
        .1;
    if action_reach == ActionReach::No {
        return false;
    }

    !pathfind_grid.obstructed_line_of_sight(bot.pos(), target.pos())
}

fn ability_reaches(
    bot: &Character,
    target: &Character,
    ability: &Ability,
    pathfind_grid: &PathfindGrid,
) -> bool {
    println!("bot::ability_reaches()...");
    bot.reaches_with_ability(ability, &[], TargetPoint::Char(target))
        && !pathfind_grid.obstructed_line_of_sight(bot.pos(), target.pos())
}

/*
fn run_normal_behaviour(game: &CoreGame) -> Option<Action> {
    let bot = game.active_character();
    assert!(!bot.player_controlled());

    let mut attack_range = None;

    let is_ranged_attacker = bot
        .weapon(HandType::MainHand)
        .map(|weapon| !weapon.is_melee())
        .unwrap_or(false);

    let mut player_chars: Vec<&Rc<Character>> = game.player_characters().collect();

    let bot_pos = bot.position.get();

    // Flee out of melee
    if is_ranged_attacker {
        if let Some(adj_player_char) = player_chars
            .iter()
            .find(|ch| are_entities_within_melee(bot_pos, ch.pos()))
        {
            let safe_adjacent_positions: Vec<Position> = adjacent_cells(bot_pos)
                .into_iter()
                .filter(|pos| {
                    game.pathfind_grid.is_free(Some(bot.id()), *pos)
                        && !player_chars
                            .iter()
                            .any(|ch| are_entities_within_melee(ch.pos(), *pos))
                })
                .collect();

            if let Some(safe_pos) = ChooseRandom::choose(&safe_adjacent_positions[..]) {
                if let Some(path) =
                    game.pathfind_grid
                        .find_shortest_path_to(bot.id(), bot_pos, *safe_pos)
                {
                    println!("Bot flees from {}: {:?}", adj_player_char.name, path);
                    return convert_path_to_move_action(bot, path);
                }
            }
        }
    }

    if let Some(attack) = bot.attack_action() {
        attack_range = Some(bot.weapon(attack.hand).unwrap().range);
        CustomShuffle::shuffle(&mut player_chars);
        for player_char in player_chars {
            if attack_reaches(bot, player_char, &game.pathfind_grid) {
                if bot.can_attack(attack) {
                    return Some(attack_action(bot, player_char));
                } else {
                    println!("bot reaches a player char but doesn't have enough AP to attack. Let it chill.");
                    return None;
                }
            }
        }
    }

    let mut shortest_path_to_some_player: Option<Path> = None;

    for player_pos in &game.player_positions() {
        let maybe_path = if let Some(range) = attack_range {
            game.pathfind_grid.find_shortest_path_to_proximity(
                bot.id(),
                bot_pos,
                *player_pos,
                range.center_to_center_squared(),
                EXPLORATION_RANGE,
            )
        } else {
            game.pathfind_grid.find_shortest_path_to_adjacent(
                bot.id(),
                bot_pos,
                *player_pos,
                EXPLORATION_RANGE,
            )
        };

        if let Some(path) = maybe_path {
            //dbg!(bot_pos, player_pos, &path);
            if let Some(shortest) = &shortest_path_to_some_player {
                if path.total_distance < shortest.total_distance {
                    shortest_path_to_some_player = Some(path);
                }
            } else {
                shortest_path_to_some_player = Some(path);
            }
        }
    }

    if let Some(path) = shortest_path_to_some_player {
        return convert_path_to_move_action(bot, path);
    }

    // If a character starts its turn with 0 AP, it can't take any actions, so None is a valid case here
    None
}
*/

pub fn convert_path_to_move_action(character: &Character, path: Path) -> Option<Action> {
    let remaining_free_movement = character.remaining_movement.get();
    dbg!(remaining_free_movement);
    //let max_sprint_usage = character.stamina.current();
    let mut positions = vec![];
    let mut total_distance = 0.0;
    let max_extra_cost = character.action_points.current();
    for node in path.nodes.iter() {
        if node.distance_from_start
        // instead ask character
            <= remaining_free_movement + (max_extra_cost as f32 * character.move_distance_per_resource())
        {
            positions.push(node.position);
            total_distance = node.distance_from_start;
        }
    }

    let extra_cost = ((total_distance - remaining_free_movement)
        / character.move_distance_per_resource())
    .max(0.0)
    .ceil() as u32;

    if total_distance > 0.0 {
        Some(Action::Move {
            total_distance,
            positions,
            extra_cost,
        })
    } else {
        println!("---");
        println!(
            "bot path resulting in no action: {:?}, from pos: {:?}",
            path,
            character.pos()
        );
        println!("---");
        None
    }
}

fn may_use(bot: &Character, ability: &Ability, target: Option<&Character>) -> bool {
    //TODO
    println!(
        "bot may use? {}, {} ({:?})",
        bot.name, ability.name, ability.id
    );
    match ability.id {
        AbilityId::Brace => !bot.conditions.borrow().has(&Condition::Protected),
        AbilityId::EnemyRally => !bot.conditions.borrow().has(&Condition::Rallied),
        AbilityId::HuldraInflictHorrors => {
            !target.unwrap().conditions.borrow().has(&Condition::Slowed)
        }
        AbilityId::HuldraHeal => !target.unwrap().health.is_at_max(),
        // TODO
        AbilityId::EnemyBurningArrow => !bot.has_condition(&Condition::PreparedBurningArrow),
        _ => true,
    }
}

pub fn bot_choose_attack_reaction(
    game: &CoreGame,
    reactor_id: CharacterId,
    is_within_melee: bool,
) -> Option<OnAttackedReaction> {
    // TODO: it needs to be more intuitive/clear for player how/when/why bot reacts
    None
}

pub fn bot_choose_hit_reaction(
    game: &CoreGame,
    reactor_id: CharacterId,
    is_within_melee: bool,
) -> Option<OnHitReaction> {
    // TODO: it needs to be more intuitive/clear for player how/when/why bot reacts
    return None;

    let reactions = game
        .characters
        .get(reactor_id)
        .usable_on_hit_reactions(is_within_melee);
    if let Some((_, reaction)) = reactions.first() {
        Some(*reaction)
    } else {
        None
    }
}
