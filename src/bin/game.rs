use std::collections::HashMap;
use std::rc::Rc;

use macroquad::miniquad::window::{self, screen_size, set_fullscreen};

use macroquad::texture::get_screen_data;
use macroquad::time::get_time;
use macroquad::window::{next_frame, request_new_screen_size};
use macroquad::{
    miniquad,
    rand::{self},
    window::Conf,
};

use rpg::action_button::ButtonAction;
use rpg::core::{
    ArrowStack, BaseAction, Character, ConsumableStack, EquipmentEntry, Party, PlayerId,
};

use rpg::data::{
    quick_attack, ARCANE_BOW, ARCANE_POTION, BATTLEMAGE_SIGIL, CHANGE_STANCE, CRIPPLING_SHOT,
    DRAUG_NECKLACE, EXPLODING_ARROW_CONSUMABLE, HUNGERING_BLADE, INSPIRE_BLOODLUST, LEATHER_ARMOR,
    LIGHTNING_BOLT, LIQUID_FIRE, MANA_POTION, MASSIVE_RADIUS, NATURES_BLESSING,
    NATURES_BLESSING_ENERGIZE, NECROTIC_BAND, PIERCING_SHOT, STAFF_OF_PRESERVATION, SWEEP_ATTACK,
    SWEEP_ATTACK_PUSH, TOXIC_GRENADE,
};
use rpg::drawing::{draw_loading_text, draw_loading_text_progress};
use rpg::game_over_scene::run_game_over_scene;
use rpg::init_fight_map::{init_fight_map, FightId};
use rpg::map_data::{make_medium_clara, make_starting_party, make_test_archer, make_test_fighter};
use rpg::resources::load_and_init_static_resources;
use rpg::resources::{init_core_game, GameResources};
use rpg::sounds::SoundPlayer;
use rpg::transition_scene::{run_transition_loop, CharacterGrowth};

use clap::Parser;

/// Game executable
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Disable sound
    #[arg(short, long)]
    mute: bool,

    /// Which fight to play
    #[arg(value_enum)]
    fight: Option<FightId>,

    /// Start with smaller window size
    #[arg(short, long)]
    small: bool,
}

#[macroquad::main(window_conf)]
async fn main() {
    let args = Args::parse();

    // Seed the random numbers
    rand::srand(miniquad::date::now() as u64);

    // Without this, the window seems to start on a random position on the screen, sometimes with the bottom obscured
    //set_window_position(100, 100);

    dbg!(get_time());
    dbg!(
        window::screen_size(),
        window::dpi_scale(),
        window::high_dpi(),
        get_screen_data()
    );

    set_fullscreen(true);
    // Give the backend enough time to enter fullscreen, so that we can determine monitor resolution
    for _ in 0..2 {
        next_frame().await;
    }
    let monitor_size = screen_size();
    set_fullscreen(false);

    let desired_screen_size = if args.small {
        (monitor_size.0 * 0.7, monitor_size.1 - 100.0)
    } else {
        (monitor_size.0 - 50.0, monitor_size.1 - 100.0)
    };
    request_new_screen_size(desired_screen_size.0, desired_screen_size.1);

    dbg!(
        window::screen_size(),
        window::dpi_scale(),
        window::high_dpi(),
        get_screen_data()
    );

    next_frame().await;

    draw_loading_text_progress("Loading resources", Some((0, 2))).await;
    let resources = GameResources::load().await;

    draw_loading_text_progress("Loading resources", Some((1, 2))).await;
    load_and_init_static_resources().await;

    let sounds_enabled = !args.mute;

    let sound_player = if sounds_enabled {
        SoundPlayer::load_with_progress(async |i, total| {
            draw_loading_text_progress("Loading sounds", Some((i, total))).await;
        })
        .await
    } else {
        SoundPlayer::noop()
    };

    draw_loading_text("Starting game").await;
    run_demo(&resources, sound_player, args.fight).await;
}

async fn run_demo(resources: &GameResources, sound_player: SoundPlayer, fight_id: Option<FightId>) {
    loop {
        let (party, player_characters) = make_starting_party();
        let mut player_characters: Vec<Rc<Character>> =
            player_characters.into_iter().map(Rc::new).collect();

        if let Some(fight_id) = &fight_id {
            // TODO: construct party of characters that match the data in the map file
            run_fight_loop(
                resources.clone(),
                &player_characters,
                *fight_id,
                sound_player.clone(),
            )
            .await;
            return;
        }

        /*
        player_characters = grow_players(
            player_characters,
            vec![(
                PlayerId::Bob,
                CharacterGrowth::of(
                    vec![
                        ButtonAction::Action(BaseAction::UseAbility(&PIERCING_SHOT)), //ButtonAction::Action(BaseAction::UseAbility(&HEAL)),
                    ],
                    vec![],
                ),
            )]
            .into_iter()
            .collect(),
            resources,
            &party,
            sound_player.clone(),
        )
        .await;
        */

        let mut demo_sequence = [
            (
                FightId::Easy,
                vec![
                    (
                        PlayerId::Bob,
                        CharacterGrowth::of(
                            vec![
                                ButtonAction::Action(BaseAction::UseAbility(*CHANGE_STANCE)),
                                ButtonAction::AttackEnhancement(*quick_attack()),
                            ],
                            vec![],
                        ),
                    ),
                    (
                        PlayerId::Alice,
                        CharacterGrowth::of(
                            vec![
                                ButtonAction::AttackEnhancement(CRIPPLING_SHOT),
                                ButtonAction::Action(BaseAction::UseAbility(&NATURES_BLESSING)),
                            ],
                            vec![EquipmentEntry::Consumable(ConsumableStack::single(
                                &EXPLODING_ARROW_CONSUMABLE,
                            ))],
                        ),
                    ),
                ],
            ),
            (
                FightId::Medium,
                vec![
                    (
                        PlayerId::Bob,
                        CharacterGrowth::of(
                            vec![ButtonAction::Action(BaseAction::UseAbility(&SWEEP_ATTACK))],
                            vec![],
                        ),
                    ),
                    (
                        PlayerId::Alice,
                        CharacterGrowth::of(
                            vec![ButtonAction::AbilityEnhancement(&INSPIRE_BLOODLUST)],
                            vec![EquipmentEntry::Weapon(ARCANE_BOW)],
                        ),
                    ),
                    (PlayerId::Clara, CharacterGrowth::new_joiner()),
                ],
            ),
            (
                FightId::Mage,
                vec![
                    (
                        PlayerId::Bob,
                        CharacterGrowth::of(
                            vec![],
                            vec![
                                EquipmentEntry::Armor(LEATHER_ARMOR),
                                EquipmentEntry::Trinket(NECROTIC_BAND),
                            ],
                        ),
                    ),
                    (
                        PlayerId::Alice,
                        CharacterGrowth::of(
                            vec![ButtonAction::Action(BaseAction::UseAbility(&PIERCING_SHOT))],
                            vec![],
                        ),
                    ),
                    (
                        PlayerId::Clara,
                        CharacterGrowth::of(
                            vec![ButtonAction::Action(BaseAction::UseAbility(
                                &LIGHTNING_BOLT,
                            ))],
                            vec![],
                        ),
                    ),
                ],
            ),
            (
                FightId::Huldra,
                vec![
                    (
                        PlayerId::Bob,
                        CharacterGrowth::of(
                            vec![ButtonAction::AbilityEnhancement(&SWEEP_ATTACK_PUSH)],
                            vec![
                                EquipmentEntry::Weapon(HUNGERING_BLADE),
                                EquipmentEntry::Consumable(ConsumableStack::single(&TOXIC_GRENADE)),
                            ],
                        ),
                    ),
                    (
                        PlayerId::Alice,
                        CharacterGrowth::of(
                            vec![ButtonAction::AbilityEnhancement(&NATURES_BLESSING_ENERGIZE)],
                            vec![],
                        ),
                    ),
                    (
                        PlayerId::Clara,
                        CharacterGrowth::of(
                            vec![ButtonAction::AbilityEnhancement(&MASSIVE_RADIUS)],
                            vec![EquipmentEntry::Consumable(ConsumableStack::single(
                                &ARCANE_POTION,
                            ))],
                        ),
                    ),
                ],
            ),
            (
                FightId::Draug,
                vec![
                    (
                        PlayerId::Alice,
                        CharacterGrowth::of(vec![], vec![EquipmentEntry::Trinket(DRAUG_NECKLACE)]),
                    ),
                    (
                        PlayerId::Clara,
                        CharacterGrowth::of(
                            vec![],
                            vec![
                                EquipmentEntry::Consumable(ConsumableStack::single(&MANA_POTION)),
                                EquipmentEntry::Trinket(BATTLEMAGE_SIGIL),
                                EquipmentEntry::Weapon(STAFF_OF_PRESERVATION),
                            ],
                        ),
                    ),
                    (
                        PlayerId::Bob,
                        CharacterGrowth::of(
                            vec![],
                            vec![EquipmentEntry::Consumable(ConsumableStack::single(
                                &LIQUID_FIRE,
                            ))],
                        ),
                    ),
                ],
            ),
            (FightId::Ogre, vec![]),
        ]
        .into_iter()
        .peekable();

        while let Some((fight, growths)) = demo_sequence.next() {
            run_fight_loop(
                resources.clone(),
                &player_characters,
                fight,
                sound_player.clone(),
            )
            .await;

            if player_characters.iter().all(|ch| ch.is_dead()) {
                run_game_over_scene(
                    resources,
                    "Your party has perished! Try again, or submit a balancing complaint!",
                )
                .await;
                break;
            } else if demo_sequence.peek().is_none() {
                run_game_over_scene(resources, "You have completed the demo!").await;
                break;
            }

            player_characters = grow_players(
                player_characters,
                growths.into_iter().collect(),
                resources,
                &party,
                sound_player.clone(),
            )
            .await;
        }
    }
}

fn build_player_growths(
    player_characters: Vec<Rc<Character>>,
    mut growths: HashMap<PlayerId, CharacterGrowth>,
    party: &Rc<Party>,
) -> Vec<(Rc<Character>, CharacterGrowth)> {
    // Grow existing chars
    let mut result: Vec<(Rc<Character>, CharacterGrowth)> = player_characters
        .into_iter()
        .map(|ch| {
            let growth = growths
                .remove(&ch.player_id())
                .unwrap_or(CharacterGrowth::unchanged());
            (ch, growth)
        })
        .collect();

    // Add new chars
    for (player_id, growth) in growths {
        assert!(growth.is_new_joiner);
        let new_char = match player_id {
            PlayerId::Bob => make_test_fighter(party),
            PlayerId::Alice => make_test_archer(party),
            PlayerId::Clara => make_medium_clara(party),
        };
        result.push((Rc::new(new_char), growth));
    }

    result
}

async fn grow_players(
    player_characters: Vec<Rc<Character>>,
    growths: HashMap<PlayerId, CharacterGrowth>,
    resources: &GameResources,
    party: &Rc<Party>,
    sound_player: SoundPlayer,
) -> Vec<Rc<Character>> {
    let player_growths = build_player_growths(player_characters, growths, party);
    run_transition_loop(player_growths, resources, sound_player).await
}

async fn run_fight_loop(
    resources: GameResources,
    player_characters: &[Rc<Character>],
    fight_id: FightId,
    sound_player: SoundPlayer,
) {
    let player_characters: Vec<Rc<Character>> = player_characters
        .iter()
        .filter(|ch| !ch.is_dead())
        .map(Rc::clone)
        .collect();
    let init_state = init_fight_map(player_characters, fight_id);
    dbg!(&init_state.active_character_id);
    let core_game = init_core_game(resources, sound_player, init_state);
    // Run one quick frame, so that the core game doesn't think that much time has elapsed on the very first frame
    next_frame().await;
    next_frame().await;
    dbg!(get_time());
    let result = core_game.run().await;

    match result {
        Ok(()) => {
            println!("player won, fair n' square")
        }
        Err(debug_event) => {
            println!("player exited manually: {:?}", debug_event)
        }
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "RPG".to_owned(),
        window_width: 1600,
        //window_height: 960,
        window_height: 1200,
        high_dpi: false,

        //fullscreen: true,
        window_resizable: true,
        ..Default::default()
    }
}
