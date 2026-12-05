use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::{cell::RefCell, sync::atomic::Ordering};

use macroquad::color::MAGENTA;
use macroquad::input::is_key_pressed;
use macroquad::text::draw_text;
use macroquad::time::{get_fps, get_time};
use macroquad::{
    color::BLACK,
    input::{get_keys_pressed, KeyCode},
    time::get_frame_time,
    window::{clear_background, next_frame},
};

use crate::core::{GameEvent, Position, PreparedAttackRoll};
use crate::game_ui::draw_rectangle_lines2;
use crate::shaders::SHADERS;

use super::bot::bot_choose_action;
use super::bot::{bot_choose_attack_reaction, bot_choose_hit_reaction};
use super::core::{Action, CharacterId, CoreGame, HandType, OnAttackedReaction, OnHitReaction};

use super::game_ui::{PlayerChose, UiState, UserInterface};

pub static DEBUG: AtomicBool = AtomicBool::new(false);

pub static QUIT_WITH_ESCAPE: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
enum UiOutcome {
    ChoseAction(Option<Box<Action>>),
    ChoseOnHitReaction(Option<OnHitReaction>),
    ChoseOnAttackedReaction(Option<OnAttackedReaction>),
    ChoseOpportunityAttack(bool),
    SwitchedTo(CharacterId),
    None,
}

#[derive(Debug)]
enum MessageFromGame {
    AwaitingChooseAction,

    AwaitingChooseOngoingAttackedReaction {
        attacker: CharacterId,
        defender: CharacterId,
        reactor: CharacterId,
        prepared_roll: PreparedAttackRoll,
    },
    AwaitingChooseOnHitReaction {
        attacker: CharacterId,
        reactor: CharacterId,
        damage: u32,
        is_within_melee: bool,
    },
    AwaitingChooseMovementOpportunityAttack {
        reactor: CharacterId,
        target: CharacterId,
        movement: Vec<Position>,
    },
    AwaitingChooseRangedOpportunityAttack {
        reactor: CharacterId,
        attacker: CharacterId,
        victim: CharacterId,
    },
    // Box since GameEvent was significantly larger than other variants, and we started getting a stackoverflow
    // when handling the event
    Event(Box<GameEvent>),
}

pub enum ActionOrSwitchTo {
    Action(Option<Box<Action>>),
    SwitchTo(CharacterId),
}

#[derive(Clone)]
pub struct GameUserInterfaceConnection {
    inner: Rc<RefCell<Option<_GameUserInterfaceConnection>>>,
}

#[derive(Debug)]
pub enum DebugEvent {
    Quit,
    Win,
}

impl GameUserInterfaceConnection {
    pub fn uninitialized() -> Self {
        Self {
            inner: Rc::new(RefCell::new(None)),
        }
    }

    pub fn init(&mut self, gfx_user_interface: UserInterface) {
        *self.inner.borrow_mut() = Some(_GameUserInterfaceConnection {
            user_interface: RefCell::new(gfx_user_interface),
        });
    }

    async fn run_ui(
        &self,
        game: &CoreGame,
        message: MessageFromGame,
    ) -> Result<UiOutcome, DebugEvent> {
        let inner_ref = self.inner.borrow_mut();
        inner_ref.as_ref().unwrap().run_ui(game, message).await
    }

    pub async fn select_action(&self, game: &CoreGame) -> Result<ActionOrSwitchTo, DebugEvent> {
        match self
            .run_ui(game, MessageFromGame::AwaitingChooseAction)
            .await?
        {
            UiOutcome::ChoseAction(action) => Ok(ActionOrSwitchTo::Action(action)),
            UiOutcome::SwitchedTo(character_id) => Ok(ActionOrSwitchTo::SwitchTo(character_id)),
            unexpected => panic!("Expected action (or char change) but got: {:?}", unexpected),
        }
    }

    pub async fn choose_ongoing_attack_reaction(
        &self,
        game: &CoreGame,
        attacker: CharacterId,
        defender: CharacterId,
        reactor: CharacterId,
        prepared_roll: PreparedAttackRoll,
    ) -> Result<Option<OnAttackedReaction>, DebugEvent> {
        match self
            .run_ui(
                game,
                MessageFromGame::AwaitingChooseOngoingAttackedReaction {
                    attacker,
                    defender,
                    reactor,
                    prepared_roll,
                },
            )
            .await?
        {
            UiOutcome::ChoseOnAttackedReaction(reaction) => Ok(reaction),
            _ => unreachable!(),
        }
    }

    pub async fn choose_hit_reaction(
        &self,
        game: &CoreGame,
        attacker: CharacterId,
        reactor: CharacterId,
        damage: u32,
        within_melee: bool,
    ) -> Result<Option<OnHitReaction>, DebugEvent> {
        match self
            .run_ui(
                game,
                MessageFromGame::AwaitingChooseOnHitReaction {
                    attacker,
                    reactor,
                    damage,
                    is_within_melee: within_melee,
                },
            )
            .await?
        {
            UiOutcome::ChoseOnHitReaction(reaction) => Ok(reaction),
            _ => unreachable!(),
        }
    }

    pub async fn choose_movement_opportunity_attack(
        &self,
        game: &CoreGame,
        reactor: CharacterId,
        target: CharacterId,
        movement: Vec<Position>,
    ) -> Result<bool, DebugEvent> {
        match self
            .run_ui(
                game,
                MessageFromGame::AwaitingChooseMovementOpportunityAttack {
                    reactor,
                    target,
                    movement,
                },
            )
            .await?
        {
            UiOutcome::ChoseOpportunityAttack(choice) => Ok(choice),
            _ => unreachable!(),
        }
    }

    pub async fn choose_opportunity_attack_against_other_attacker(
        &self,
        game: &CoreGame,
        reactor: CharacterId,
        attacker: CharacterId,
        victim: CharacterId,
    ) -> Result<bool, DebugEvent> {
        match self
            .run_ui(
                game,
                MessageFromGame::AwaitingChooseRangedOpportunityAttack {
                    reactor,
                    attacker,
                    victim,
                },
            )
            .await?
        {
            UiOutcome::ChoseOpportunityAttack(choice) => Ok(choice),
            _ => unreachable!(),
        }
    }

    pub async fn handle_event(&self, game: &CoreGame, event: GameEvent) {
        //println!("ui handle_event({:?}", event);
        let msg = MessageFromGame::Event(Box::new(event));

        match self.run_ui(game, msg).await {
            Ok(UiOutcome::None) => {}
            Err(QuitEvent) => {
                println!("QUIT REQUESTED...");
            }
            unexpected => panic!("Unexpected UI outcome: {:?}", unexpected),
        }
    }
}

struct _GameUserInterfaceConnection {
    user_interface: RefCell<UserInterface>,
}

impl _GameUserInterfaceConnection {
    async fn run_ui(
        &self,
        game: &CoreGame,
        msg_from_game: MessageFromGame,
    ) -> Result<UiOutcome, DebugEvent> {
        let mut user_interface = self.user_interface.borrow_mut();

        let players_turn = game.is_players_turn();

        let mut waiting_for_ui_animation_potentially = false;

        match msg_from_game {
            MessageFromGame::AwaitingChooseAction => {
                if players_turn {
                    user_interface.set_state(UiState::ChoosingAction);
                } else {
                    let action = bot_choose_action(game);
                    return Ok(UiOutcome::ChoseAction(action.map(Box::new)));
                }
            }

            MessageFromGame::AwaitingChooseOngoingAttackedReaction {
                attacker,
                defender,
                reactor,
                prepared_roll,
            } => {
                if players_turn {
                    // TODO
                    let is_within_melee = false;
                    let reaction = bot_choose_attack_reaction(game, reactor, is_within_melee);
                    return Ok(UiOutcome::ChoseOnAttackedReaction(reaction));
                } else {
                    println!("awaiting ongoing player attack reaction");
                    user_interface.set_state(UiState::ReactingToOngoingAttack {
                        attacker,
                        defender,
                        reactor,
                        prepared_roll,
                        selected: None,
                    });
                }
            }

            MessageFromGame::AwaitingChooseOnHitReaction {
                reactor,
                is_within_melee,
                attacker,
                damage,
            } => {
                if players_turn {
                    let reaction = bot_choose_hit_reaction(game, reactor, is_within_melee);
                    return Ok(UiOutcome::ChoseOnHitReaction(reaction));
                } else {
                    println!("awaiting player hit reaction");
                    user_interface.set_state(UiState::ReactingToHit {
                        attacker,
                        victim: reactor,
                        damage,
                        is_within_melee,
                        selected: None,
                    });
                }
            }

            MessageFromGame::AwaitingChooseMovementOpportunityAttack {
                reactor,
                target,
                movement,
            } => {
                if players_turn {
                    // TODO
                    return Ok(UiOutcome::ChoseOpportunityAttack(true));
                } else {
                    user_interface.set_state(UiState::ReactingToMovementAttackOpportunity {
                        reactor,
                        target,
                        movement,
                        selected: false,
                    });
                }
            }

            MessageFromGame::AwaitingChooseRangedOpportunityAttack {
                reactor,
                attacker,
                victim,
            } => {
                if players_turn {
                    // TODO
                    return Ok(UiOutcome::ChoseOpportunityAttack(true));
                } else {
                    user_interface.set_state(UiState::ReactingToRangedAttackOpportunity {
                        reactor,
                        attacker,
                        victim,
                        selected: false,
                    });
                }
            }

            MessageFromGame::Event(event) => {
                waiting_for_ui_animation_potentially = true;
                //println!("calling ui.handle_game_event() ...");
                user_interface.handle_game_event(event);
            }
        }

        loop {
            let mut elapsed = get_frame_time();

            const MAX_FRAME_TIME: f32 = 0.05;
            if elapsed > MAX_FRAME_TIME {
                println!("-----");
                dbg!(get_time());
                println!("Frame took {elapsed}");
                println!("-----");
                elapsed = MAX_FRAME_TIME;
            }

            if is_key_pressed(KeyCode::Escape) && QUIT_WITH_ESCAPE.load(Ordering::SeqCst) {
                return Err(DebugEvent::Quit);
            }
            if get_keys_pressed().contains(&KeyCode::Enter) {
                // TODO
                return Err(DebugEvent::Win);
            }

            let mut player_choice = user_interface.update(game, elapsed);

            clear_background(BLACK);

            if let Some(choice) = user_interface.draw() {
                assert!(
                    player_choice.is_none(),
                    "Conflicting player choices: {:?} and {:?}",
                    player_choice,
                    choice
                );
                player_choice = Some(choice);
            }

            // TODO
            let pos = (600.0, 500.0);
            let (w, h) = (300.0, 350.0);
            SHADERS.draw_global_wobble(pos, (w, h));
            draw_rectangle_lines2(pos.0, pos.1, w, h, 5.0, MAGENTA);

            if get_keys_pressed().contains(&KeyCode::D) {
                DEBUG.fetch_not(Ordering::SeqCst);
                //dbg!(DEBUG.load(Ordering::SeqCst));
            }

            if DEBUG.load(Ordering::Relaxed) {
                let fps = get_fps();
                draw_text(&format!("FPS: {}", fps), 10.0, 200.0, 30.0, MAGENTA);
            }

            if let Some(player_choice) = player_choice {
                user_interface.set_state(UiState::Idle {
                    recently_committed_action: Some(player_choice.clone()),
                });
                drop(user_interface);
                // Need to call next_frame here, to make sure UI events aren't lingering when
                // PlayerChose::SwitchTo leads us back into selecting the action for the newly
                // selected character (?)
                next_frame().await;
                let ui_outcome = match player_choice {
                    PlayerChose::AttackedReaction(reaction) => {
                        UiOutcome::ChoseOnAttackedReaction(reaction)
                    }
                    PlayerChose::HitReaction(reaction) => UiOutcome::ChoseOnHitReaction(reaction),
                    PlayerChose::OpportunityAttack(choice) => {
                        UiOutcome::ChoseOpportunityAttack(choice)
                    }
                    PlayerChose::Action(action) => UiOutcome::ChoseAction(action),
                    PlayerChose::SwitchTo(character_id) => UiOutcome::SwitchedTo(character_id),
                };
                return Ok(ui_outcome);
            }

            if waiting_for_ui_animation_potentially && !user_interface.has_ongoing_animation() {
                return Ok(UiOutcome::None);
            }

            next_frame().await
        }
    }
}
