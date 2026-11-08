use macroquad::{
    color::{Color, BLACK, GRAY, GREEN, LIGHTGRAY, MAGENTA},
    math::Rect,
    shapes::{draw_circle_lines, draw_line, draw_rectangle, draw_triangle},
    text::{draw_text, measure_text},
    time::get_time,
    window::{clear_background, next_frame, screen_height, screen_width},
};

use crate::{game_ui::draw_rectangle_lines2, util::COL_GREEN_0};

pub fn draw_arrow(
    (x, y): (f32, f32),
    width: f32,
    direction: (i32, i32),
    color: Color,
    thickness: f32,
) {
    let w = x;
    let n = y;
    let e = w + width;
    let s = n + width;
    let mid = (w + width * 0.5, n + width * 0.5);

    let space = width * 0.3;

    let direction = (direction.0.signum(), direction.1.signum());

    match direction {
        (1, 0) => {
            draw_line(w + space, n + space, mid.0, mid.1, thickness, color);
            draw_line(w + space, s - space, mid.0, mid.1, thickness, color);
        }
        (1, 1) => {
            draw_line(mid.0, n + space / 1.4, mid.0, mid.1, thickness, color);
            draw_line(w + space / 1.4, mid.1, mid.0, mid.1, thickness, color);
        }
        (0, 1) => {
            draw_line(w + space, n + space, mid.0, mid.1, thickness, color);
            draw_line(e - space, n + space, mid.0, mid.1, thickness, color);
        }
        (-1, 1) => {
            draw_line(mid.0, n + space / 1.4, mid.0, mid.1, thickness, color);
            draw_line(e - space / 1.4, mid.1, mid.0, mid.1, thickness, color);
        }
        (-1, 0) => {
            draw_line(e - space, n + space, mid.0, mid.1, thickness, color);
            draw_line(e - space, s - space, mid.0, mid.1, thickness, color);
        }
        (-1, -1) => {
            draw_line(mid.0, s - space / 1.4, mid.0, mid.1, thickness, color);
            draw_line(e - space / 1.4, mid.1, mid.0, mid.1, thickness, color);
        }
        (0, -1) => {
            draw_line(w + space, s - space, mid.0, mid.1, thickness, color);
            draw_line(e - space, s - space, mid.0, mid.1, thickness, color);
        }
        (1, -1) => {
            draw_line(mid.0, s - space / 1.4, mid.0, mid.1, thickness, color);
            draw_line(w + space / 1.4, mid.1, mid.0, mid.1, thickness, color);
        }
        unhandled => panic!("Unhandled: {:?}", unhandled),
    }
}

pub fn draw_dashed_line(
    from: (f32, f32),
    to: (f32, f32),
    thickness: f32,
    color: Color,
    segment_len: f32,
    depth: Option<(Color, f32)>,
    animated: bool,
) {
    draw_dashed_line_ex(from, to, thickness, color, segment_len, depth, animated);
}

pub fn draw_dashed_line_ex(
    from: (f32, f32),
    to: (f32, f32),
    thickness: f32,
    color: Color,
    segment_len: f32,
    depth: Option<(Color, f32)>,
    animated: bool,
) {
    if let Some((color, offset)) = depth {
        draw_dashed_line_ex(
            (from.0 + offset, from.1 + offset),
            (to.0 + offset, to.1 + offset),
            thickness,
            color,
            segment_len,
            None,
            animated,
        );
    }

    let mut start_offset = 0.0;

    if animated {
        let animation_speed = 1.5;
        let t = get_time() * animation_speed;
        start_offset = -segment_len + (t - t.floor()) as f32 * segment_len * 2.0;
    }

    let line_len = ((to.0 - from.0).powf(2.0) + (to.1 - from.1).powf(2.0)).sqrt();
    // "Segments" alternate between "drawn" and "skipped over" to create the dash effect
    let num_segments = (line_len / segment_len);
    let dx = (to.0 - from.0) / num_segments;
    let dy = (to.1 - from.1) / num_segments;

    let offset_x = (to.0 - from.0) * (start_offset / line_len);
    let offset_y = (to.1 - from.1) * (start_offset / line_len);

    let draw_dash = |(mut x0, mut y0): (f32, f32), (mut x1, mut y1): (f32, f32)| {
        // Don't show the part of the dash that goes outside of the (from, to) line
        if from.0 < to.0 {
            x0 = x0.min(to.0).max(from.0);
            x1 = x1.min(to.0).max(from.0);
        } else {
            x0 = x0.min(from.0).max(to.0);
            x1 = x1.min(from.0).max(to.0);
        }
        if from.1 < to.1 {
            y0 = y0.min(to.1).max(from.1);
            y1 = y1.min(to.1).max(from.1);
        } else {
            y0 = y0.min(from.1).max(to.1);
            y1 = y1.min(from.1).max(to.1);
        }

        draw_line(x0, y0, x1, y1, thickness, color);
    };

    let (mut prev_x, mut prev_y) = (from.0 + offset_x, from.1 + offset_y);
    for i in 1..=(num_segments as u32 + 1) {
        let x = prev_x + dx;
        let y = prev_y + dy;
        if i % 2 == 1 {
            draw_dash((prev_x, prev_y), (x, y));
        } else {
            // TODO
            //draw_line(prev_x    ,prev_y, x, y, 4.0, GREEN);
        }
        prev_x = x;
        prev_y = y;
    }

    /*
    if num_segments as u32 % 2 == 0 {
        draw_dash(
            (prev_x, prev_y),
            (to.0 + offset_x + dx, to.1 + offset_y + dy),
        );
    }
     */
}

pub fn draw_dashed_rectangle_lines(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    thickness: f32,
    color: Color,
    segment_len: f32,
) {
    let animated = true;

    // top
    draw_dashed_line(
        (x, y),
        (x + w, y),
        thickness,
        color,
        segment_len,
        None,
        animated,
    );

    // right
    draw_dashed_line(
        (x + w, y),
        (x + w, y + h),
        thickness,
        color,
        segment_len,
        None,
        animated,
    );

    // bottom
    draw_dashed_line(
        (x + w, y + h),
        (x, y + h),
        thickness,
        color,
        segment_len,
        None,
        animated,
    );

    // left
    draw_dashed_line(
        (x, y + h),
        (x, y),
        thickness,
        color,
        segment_len,
        None,
        animated,
    );
}

pub fn draw_cornered_rectangle_lines(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    thickness: f32,
    color: Color,
    corner_len: f32,
) {
    let left = (x).floor();
    let top = (y).floor();
    let right = (x + w).floor();
    let bot = (y + h).floor();

    let rounding = corner_len * 0.15;

    let draw = |x0, y0, x1, y1| {
        draw_line(x0, y0, x1, y1, thickness, color);
    };

    // top-left
    draw(left + rounding, top, left + corner_len, top);
    draw(left, top + rounding, left + rounding, top);
    draw(left, top + rounding, left, top + corner_len);

    // top-right
    draw(right - corner_len, top, right - rounding, top);
    draw(right - rounding, top, right, top + rounding);
    draw(right, top + rounding, right, top + corner_len);

    // bottom-right
    draw(right, bot - corner_len, right, bot - rounding);
    draw(right - rounding, bot, right, bot - rounding);
    draw(right - corner_len, bot, right - rounding, bot);

    // bottom-left
    draw(left, bot - rounding, left, bot - corner_len);
    draw(left, bot - rounding, left + rounding, bot);
    draw(left + rounding, bot, left + corner_len, bot);
}

pub fn draw_dashed_rectangle_sides(
    rect: Rect,
    thickness: f32,
    color: Color,
    segment_len: f32,
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
) {
    if left {
        draw_dashed_line(
            (rect.left(), rect.top()),
            (rect.left(), rect.bottom()),
            thickness,
            color,
            segment_len,
            None,
            false,
        );
    }
    if right {
        draw_dashed_line(
            (rect.right(), rect.top()),
            (rect.right(), rect.bottom()),
            thickness,
            color,
            segment_len,
            None,
            false,
        );
    }
    if top {
        draw_dashed_line(
            (rect.left(), rect.top()),
            (rect.right(), rect.top()),
            thickness,
            color,
            segment_len,
            None,
            false,
        );
    }
    if bottom {
        draw_dashed_line(
            (rect.left(), rect.bottom()),
            (rect.right(), rect.bottom()),
            thickness,
            color,
            segment_len,
            None,
            false,
        );
    }
}

pub fn draw_rectangle_sides(
    rect: Rect,
    thickness: f32,
    color: Color,
    draw_left: bool,
    draw_right: bool,
    draw_top: bool,
    draw_bottom: bool,
) {
    let mut corner_nw = false;
    let mut corner_ne = false;
    let mut corner_se = false;
    let mut corner_sw = false;

    let left = rect.left();
    let right = rect.right();
    let top = rect.top();
    let bot = rect.bottom();

    let margin = rect.w * 0.2;
    if draw_left && draw_top {
        draw_line(left, top + margin, left + margin, top, thickness, color);
        corner_nw = true;
    }
    if draw_right && draw_top {
        draw_line(right - margin, top, right, top + margin, thickness, color);
        corner_ne = true;
    }
    if draw_right && draw_bottom {
        draw_line(right - margin, bot, right, bot - margin, thickness, color);
        corner_se = true;
    }
    if draw_left && draw_bottom {
        draw_line(left, bot - margin, left + margin, bot, thickness, color);
        corner_sw = true;
    }

    if draw_left {
        draw_line(
            left,
            if corner_nw { top + margin } else { top },
            left,
            if corner_sw { bot - margin } else { bot },
            thickness,
            color,
        );
    }
    if draw_right {
        draw_line(
            right,
            if corner_ne { top + margin } else { top },
            right,
            if corner_se { bot - margin } else { bot },
            thickness,
            color,
        );
    }
    if draw_top {
        draw_line(
            if corner_nw { left + margin } else { left },
            top,
            if corner_ne { right - margin } else { right },
            top,
            thickness,
            color,
        );
    }
    if draw_bottom {
        draw_line(
            if corner_sw { left + margin } else { left },
            bot,
            if corner_se { right - margin } else { right },
            bot,
            thickness,
            color,
        );
    }
}

pub fn draw_rounded_rectangle_lines(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    thickness: f32,
    color: Color,
    inner_rounding: f32,
    outer: Option<(Color, f32)>,
) {
    draw_rectangle_lines2(x, y, w, h, thickness, color);

    let mut passes = vec![(color, inner_rounding)];
    if let Some((outer_color, outer_rounding)) = outer {
        passes.push((outer_color, outer_rounding));
    }

    for (color, rounding) in passes {
        draw_triangle(
            (x, y).into(),
            (x + rounding, y).into(),
            (x, y + rounding).into(),
            color,
        );
        draw_triangle(
            (x + w, y).into(),
            (x + w - rounding, y).into(),
            (x + w, y + rounding).into(),
            color,
        );
        draw_triangle(
            (x, y + h).into(),
            (x, y + h - rounding).into(),
            (x + rounding, y + h).into(),
            color,
        );
        draw_triangle(
            (x + w, y + h).into(),
            (x + w - rounding, y + h).into(),
            (x + w, y + h - rounding).into(),
            color,
        );
    }
}

pub fn draw_crosshair((x, y): (f32, f32), r: f32, color: Color) {
    let x = x.floor();
    let y = y.floor();
    draw_circle_lines(x, y, r, 4.0, color);
    let len = r * 1.7;
    let space = 4.0;
    let thickness = 3.0;
    draw_line(x - len, y, x - space, y, thickness, color);
    draw_line(x + space, y, x + len, y, thickness, color);
    draw_line(x, y - len, x, y - space, thickness, color);
    draw_line(x, y + space, x, y + len, thickness, color);

    draw_rectangle(x - 1.0, y - 1.0, 3.0, 3.0, color);
}

pub fn draw_cross(x: f32, y: f32, w: f32, h: f32, color: Color, thickness: f32, margin: f32) {
    let left = x + margin;
    let right = x + w - margin;
    let top = y + margin;
    let bot = y + h - margin;

    draw_line(left, top, right, bot, thickness, color);
    draw_line(left, bot, right, top, thickness, color);
}

pub async fn draw_loading_text(description: &str) {
    draw_loading_text_progress(description, None).await
}

pub async fn draw_loading_text_progress(description: &str, progress: Option<(usize, usize)>) {
    let text = format!("{description} ...");
    let font_size = 32;
    let dim = measure_text(&text, None, font_size, 1.0);
    clear_background(BLACK);
    let xmid = screen_width() / 2.0;
    let ymid = screen_height() / 2.0;
    draw_text(
        &text,
        xmid - dim.width / 2.0,
        ymid,
        font_size as f32,
        LIGHTGRAY,
    );

    if let Some((i, total)) = progress {
        let bar_w = 500.0;
        let bar_h = 15.0;
        draw_rectangle(
            xmid - bar_w / 2.0,
            ymid + 50.0,
            bar_w * (i as f32 / total as f32),
            bar_h,
            COL_GREEN_0,
        );
        draw_rectangle_lines2(
            xmid - bar_w / 2.0,
            ymid + 50.0,
            bar_w,
            bar_h,
            3.0,
            LIGHTGRAY,
        );
    }

    next_frame().await;
}
