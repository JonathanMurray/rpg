use macroquad::{
    color::{Color, LIGHTGRAY, ORANGE},
    rand::gen_range,
    time::get_time,
    window::{screen_height, screen_width},
};
use rand::Rng;

use crate::core::{sq_distance_between, Character, Position, Range, CENTER_MELEE_RANGE_SQUARED};

pub fn are_entities_within_melee(a: Position, b: Position) -> bool {
    sq_distance_between(a, b) <= CENTER_MELEE_RANGE_SQUARED
}

pub fn are_allies(a: &Character, b: &Character) -> bool {
    a.player_controlled() == b.player_controlled()
}

pub fn screen_size() -> (f32, f32) {
    // Avoid calling macroquad::miniquad::window::screen_size as it behaves differently w.r.t. DPI
    (screen_width(), screen_height())
}

// TODO: Change Position into a struct, and add helper functions for it?
pub fn pos_add(a: Position, b: Position) -> Position {
    (a.0 + b.0, a.1 + b.1)
}

pub fn adjacent_cells((x, y): Position) -> Vec<Position> {
    vec![
        (x, y - 1),
        (x + 1, y - 1),
        (x + 1, y),
        (x + 1, y + 1),
        (x, y + 1),
        (x - 1, y + 1),
        (x - 1, y),
        (x - 1, y - 1),
    ]
}

pub fn plus_minus(value: i32) -> String {
    if value < 0 {
        format!("-{}", -value)
    } else {
        format!("+{}", value)
    }
}

pub fn select_n_random<T: Copy>(mut from: Vec<T>, n: usize) -> Vec<T> {
    let mut selected = vec![];
    let mut rng = rand::rng();
    for _ in 0..n {
        let i = rng.random_range(..from.len());
        selected.push(from.remove(i));
    }
    selected
}

pub trait CustomShuffle<T> {
    // Custom shuffle implementation. See https://github.com/not-fl3/quad-rand/issues/6
    fn shuffle(&mut self);
}

impl<T> CustomShuffle<T> for Vec<T> {
    fn shuffle(&mut self) {
        for i in (1..self.len()).rev() {
            let j = gen_range(0, i + 1);
            self.swap(i, j);
        }
    }
}

pub fn extend_to_range(from: Position, to: &mut Position, range: f32) {
    let mut dx = to.0 - from.0;
    let mut dy = to.1 - from.1;
    let dist = ((dx.pow(2) + dy.pow(2)) as f32).sqrt();
    let multiplier: f32 = range / dist;

    if multiplier > 1.0 {
        // Round to maintain accuracy
        dx = (dx as f32 * multiplier).round() as i32;
        dy = (dy as f32 * multiplier).round() as i32;

        *to = (from.0 + dx, from.1 + dy);
    }
}

pub fn line_visitor(
    from: (i32, i32),
    to: (i32, i32),
    mut visitor: impl FnMut(i32, i32) -> bool,
) -> bool {
    // Bresenham's line algorithm
    let dx = (to.0 - from.0).abs();
    let dy = (to.1 - from.1).abs();
    let sx = (to.0 - from.0).signum();
    let sy = (to.1 - from.1).signum();
    let mut err = dx - dy;
    let (mut x, mut y) = from;
    loop {
        let done = visitor(x, y);
        if done {
            return true;
        }
        if x == to.0 && y == to.1 {
            return false;
        }
        let e2 = 2 * err;
        if e2 > -dy {
            err -= dy;
            x += sx;
        }
        if e2 < dx {
            err += dx;
            y += sy;
        }
    }
}

pub fn oscillate(cycle_duration: f32, from: f32, to: f32) -> f32 {
    let game_time = get_time();
    let t = ((game_time as f32) / cycle_duration).fract();

    if t < 0.5 {
        from + (to - from) * t / 0.5
    } else {
        to - (to - from) * (t - 0.5) / 0.5
    }
}

//// [from ~ plataeu] --slope-- [to ~ plateau] --slope--
pub fn oscillate_plateau(
    slope_duration: f32,
    from_plateaeu_duration: f32,
    to_plateaeu_duration: f32,
    from: f32,
    to: f32,
) -> f32 {
    let game_time = get_time();
    let cycle_duration = slope_duration * 2.0 + from_plateaeu_duration + to_plateaeu_duration;

    // from 0 to cycle duration
    let t = ((game_time as f32) / cycle_duration).fract() * cycle_duration;

    if t < from_plateaeu_duration {
        from
    } else if t < from_plateaeu_duration + slope_duration {
        from + (to - from) * (t - from_plateaeu_duration) / slope_duration
    } else if t < from_plateaeu_duration + slope_duration + to_plateaeu_duration {
        to
    } else {
        to - (to - from) * (t - from_plateaeu_duration - slope_duration - to_plateaeu_duration)
            / slope_duration
    }
}

pub fn oscillate_loop(cycle_duration: f32, from: f32, to: f32) -> f32 {
    let game_time = get_time();
    let t = ((game_time as f32) / cycle_duration).fract();

    from + (to - from) * t
}

pub fn oscillate_square(cycle_duration: f32, from: f32, to: f32) -> f32 {
    let game_time = get_time();
    let t = ((game_time as f32) / cycle_duration).fract();

    if t < 0.5 {
        from
    } else {
        to
    }
}

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::new(r as f32 / 256.0, g as f32 / 256.0, b as f32 / 256.0, 1.0)
}

pub const COL_ERROR: Color = Color::new(1.0, 0.8, 0.8, 1.0);
pub const COL_RED: Color = rgb(223, 53, 81);
pub const COL_RED_BRIGHT: Color = rgb(238, 89, 89);
pub const COL_RED_BRIGHTER: Color = rgb(236, 153, 153);
pub const COL_GREEN_0: Color = rgb(15, 106, 46);
pub const COL_GREEN_1: Color = rgb(93, 146, 38);
pub const COL_GREEN_2: Color = rgb(144, 181, 58);
pub const COL_GREEN_3: Color = rgb(201, 226, 118);
pub const COL_BLUE: Color = rgb(58, 139, 194);
pub const COL_LIGHT_BLUE: Color = rgb(117, 217, 242);

//pub const COL_BLACK_BLUE: Color = rgb(34, 39, 52);

//pub const COL_GRAY: Color = rgb(96, 120, 132);

pub const COL_BOB: Color = rgb(85, 167, 212);
pub const COL_ALICE: Color = rgb(144, 181, 58);
pub const COL_CLARA: Color = rgb(199, 131, 233);
pub const COL_ENEMY: Color = COL_RED_BRIGHT;

pub const COL_DARK: Color = rgb(34, 39, 52);
pub const COL_BRIGHT: Color = rgb(230, 234, 234);
//pub const COL_GOLD: Color = rgb(219, 157, 40);
//pub const COL_GOLD: Color = rgb(228, 139, 71);
pub const COL_GOLD: Color = rgb(245, 207, 138);

//pub const COL_YELLOW_TEXT: Color = rgb(219, 157, 40);
pub const COL_TEXT_HEADER: Color = rgb(207, 163, 95);
pub const COL_TEXT_REGULAR: Color = rgb(220, 220, 220);
pub const COL_TEXT_FADED: Color = Color::new(0.7, 0.7, 0.7, 1.0);
pub const COL_KEYWORD: Color = ORANGE;
pub const COL_BONUS: Color = COL_GREEN_3;
pub const COL_PENALTY: Color = COL_RED;

pub const fn pos_f32(pos: Position) -> (f32, f32) {
    (pos.0 as f32, pos.1 as f32)
}
