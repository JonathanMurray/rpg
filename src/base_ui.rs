use macroquad::{
    color::{Color, BLACK, DARKGRAY, DARKGREEN, GRAY, LIGHTGRAY, MAGENTA, ORANGE, PURPLE, WHITE},
    input::{
        is_key_pressed, is_mouse_button_down, is_mouse_button_pressed, mouse_position, mouse_wheel,
        KeyCode, MouseButton,
    },
    math::Rect,
    prelude::TextDimensions,
    shapes::{draw_circle, draw_circle_lines, draw_line, draw_rectangle},
    text::{draw_text_ex, measure_text, Font, TextParams},
    texture::{draw_texture, draw_texture_ex, DrawTextureParams, Texture2D},
};
use serde::Deserialize;
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashMap,
    f32::consts::PI,
    rc::{Rc, Weak},
    sync::{LazyLock, OnceLock},
};

use crate::{
    core::Condition,
    drawing::draw_rounded_rectangle_lines,
    game_ui::draw_rectangle_lines2,
    game_ui_connection::DEBUG,
    resources::{draw_status_icon, IconId, StatusId, FONT_SYMBOL_TEXTURE},
    sounds::{SoundId, SoundPlayer},
    tooltip::{draw_tooltip, Keyword, Side, TooltipPositionPreference},
    util::{
        oscillate, oscillate_loop, COL_ALICE, COL_BOB, COL_BONUS, COL_BRIGHT, COL_CLARA, COL_ENEMY,
        COL_GOLD, COL_GREEN_3, COL_KEYWORD, COL_LIGHT_BLUE, COL_PENALTY, COL_TEXT_FADED,
    },
};

pub trait Drawable {
    fn draw(&self, x: f32, y: f32);
    fn size(&self) -> (f32, f32);

    fn draw_tooltips(&self, _x: f32, _y: f32) {}
}

pub enum Element {
    Empty(f32, f32),
    Texture {
        texture: Texture2D,
        dest_size: Option<(f32, f32)>,
        rotate_quarters: u32,
    },
    ResizableTexture(Texture2D, Rc<RefCell<(f32, f32)>>),
    Container(Container),
    Text(TextLine),
    Circle(Circle),
    Rect(Rectangle),
    TabLink(TabLink),
    Box(Box<dyn Drawable>),
    RcRefCell(Rc<RefCell<dyn Drawable>>),
    WeakRefCell(Weak<RefCell<dyn Drawable>>),
    Rc(Rc<dyn Drawable>),
}

impl Element {
    pub fn boxed(e: impl Drawable + 'static) -> Self {
        Self::Box(Box::new(e))
    }

    pub fn texture(texture: Texture2D) -> Self {
        Self::Texture {
            texture,
            dest_size: None,
            rotate_quarters: 0,
        }
    }

    pub fn size(&self) -> (f32, f32) {
        let size = match self {
            Element::Empty(w, h) => (*w, *h),
            Element::Texture {
                texture, dest_size, ..
            } => dest_size.unwrap_or(texture.size().into()),
            Element::ResizableTexture(_texture, dest_size) => *dest_size.borrow(),
            Element::Container(container) => container.size(),
            Element::Text(text) => text.size(),
            Element::Circle(circle) => circle.size(),
            Element::Rect(rect) => rect.size,
            Element::TabLink(link) => link.size,
            Element::Box(drawable) => drawable.size(),
            Element::RcRefCell(drawable) => drawable.borrow().size(),
            Element::Rc(drawable) => drawable.size(),
            Element::WeakRefCell(drawable) => drawable.upgrade().unwrap().borrow().size(),
        };

        assert!(size.0.is_finite() && size.1.is_finite());
        size
    }

    pub fn draw(&self, x: f32, y: f32) {
        match self {
            Element::Empty(..) => {}
            Element::Texture {
                texture,
                dest_size,
                rotate_quarters,
            } => {
                let dest_size = dest_size.map(|s| s.into());
                let params = DrawTextureParams {
                    dest_size,
                    rotation: 0.5 * PI * (*rotate_quarters as f32),
                    ..Default::default()
                };
                draw_texture_ex(texture, x, y, WHITE, params);
            }
            Element::ResizableTexture(texture, dest_size) => {
                let dest_size = *dest_size.borrow();
                let params = DrawTextureParams {
                    dest_size: Some(dest_size.into()),

                    ..Default::default()
                };
                draw_texture_ex(texture, x, y, WHITE, params);
            }
            Element::Container(container) => {
                container.draw(x, y);
            }
            Element::Text(text) => text.draw(x, y),
            Element::Circle(circle) => circle.draw(x, y),
            Element::Rect(rect) => rect.draw(x, y),
            Element::TabLink(link) => link.draw(x, y),
            Element::Box(drawable) => drawable.draw(x, y),
            Element::RcRefCell(drawable) => drawable.borrow().draw(x, y),
            Element::Rc(drawable) => drawable.draw(x, y),
            Element::WeakRefCell(drawable) => drawable.upgrade().unwrap().borrow().draw(x, y),
        }
    }

    pub fn draw_tooltips(&self, x: f32, y: f32) {
        match self {
            Element::Container(container) => container.draw_tooltips(x, y),
            Element::Text(text) => text.draw_tooltips(x, y),
            Element::Box(drawable) => drawable.draw_tooltips(x, y),
            Element::RcRefCell(drawable) => drawable.borrow().draw_tooltips(x, y),
            Element::Rc(drawable) => drawable.draw_tooltips(x, y),
            Element::WeakRefCell(drawable) => {
                drawable.upgrade().unwrap().borrow().draw_tooltips(x, y)
            }
            _ => {}
        }
    }

    fn unwrap_tab_link(&mut self) -> &mut TabLink {
        match self {
            Element::TabLink(tab_link) => tab_link,
            _ => panic!("Unexpected variant"),
        }
    }
}

pub struct Tabs {
    links: Container,
    tabs: Vec<Element>,
    active_i: usize,
}

impl Tabs {
    pub fn new(active_i: usize, links_and_tabs: Vec<(&'static str, Element)>, font: Font) -> Self {
        let mut links: Vec<TabLink> = links_and_tabs
            .iter()
            .map(|t| TabLink::new(t.0, font.clone()))
            .collect();

        links[active_i].active = true;
        let links_row = Container {
            layout_dir: LayoutDirection::Horizontal,
            children: links.into_iter().map(Element::TabLink).collect(),
            ..Default::default()
        };

        let tabs: Vec<Element> = links_and_tabs.into_iter().map(|t| t.1).collect();
        Self {
            links: links_row,
            tabs,
            active_i,
        }
    }

    pub fn draw(&mut self, x: f32, y: f32) {
        // If a link was clicked, update the state of all links
        let mut maybe_clicked_i = None;
        for (i, link) in self.links.children.iter_mut().enumerate() {
            if link.unwrap_tab_link().was_clicked.get() {
                maybe_clicked_i = Some(i);
                self.active_i = i;
                break;
            }
        }
        if let Some(clicked_i) = maybe_clicked_i {
            for (i, element) in self.links.children.iter_mut().enumerate() {
                let tab_link = element.unwrap_tab_link();
                tab_link.was_clicked.set(false);
                tab_link.active = i == clicked_i;
            }
        }

        self.links.draw(x, y);

        self.tabs[self.active_i].draw(x, y + 40.0);
    }
}

pub struct TabLink {
    text: TextLine,
    active: bool,
    padding: f32,
    size: (f32, f32),
    was_clicked: Cell<bool>,
}

impl TabLink {
    pub fn new(text: impl Into<String>, font: Font) -> Self {
        let text = TextLine::new(text, 20, WHITE, Some(font));
        let padding = 5.0;
        let text_size = text.size();
        Self {
            text,
            active: false,
            padding,
            size: (padding * 2.0 + text_size.0, padding * 2.0 + text_size.1),
            was_clicked: Cell::new(false),
        }
    }

    pub fn draw(&self, x: f32, y: f32) {
        if self.active {
            draw_rectangle(x, y, self.size.0, self.size.1, DARKGREEN);
        }

        if is_mouse_button_pressed(MouseButton::Left) {
            let (mouse_x, mouse_y) = mouse_position();
            if (x..=x + self.size.0).contains(&mouse_x) && (y..=y + self.size.1).contains(&mouse_y)
            {
                self.was_clicked.set(true);
            }
        }

        self.text.draw(x + self.padding, y + self.padding);
    }
}

pub struct TextLine {
    size: (f32, f32),
    string: String,
    forced_offset_y: Option<f32>,
    measured_offset_y: f32,
    font_size: u16,
    color: Color,
    pub hover_color: Option<Color>,
    pub bg_color: Option<Color>,
    pub hover_bg_color: Option<Color>,
    min_height: f32,
    max_height: f32,
    min_width: f32,
    max_width: f32,
    right_align: bool,
    hor_padding: f32,
    vert_padding: f32,
    font: Option<Font>,
    depth: Option<(Color, f32)>,

    pub has_been_hovered: Cell<Option<(f32, f32)>>,
    pub tooltip: Option<SimpleTooltip>,
}

impl TextLine {
    pub fn new(
        string: impl Into<String>,
        font_size: u16,
        color: Color,
        font: Option<Font>,
    ) -> Self {
        /*
        let color = if color == WHITE {
            // TODO don't override like this
            COL_BRIGHT
        } else {
            color
        };
         */
        let mut this = Self {
            size: (0.0, 0.0),
            string: string.into(),
            forced_offset_y: None,
            measured_offset_y: 0.0,
            font_size,
            color,
            bg_color: None,
            hover_bg_color: None,
            hover_color: None,
            min_height: 0.0,
            max_height: f32::MAX,
            min_width: 0.0,
            max_width: f32::MAX,
            right_align: false,
            hor_padding: 0.0,
            vert_padding: 0.0,
            font,
            depth: None,
            has_been_hovered: Cell::new(None),
            tooltip: None,
        };
        this.measure();
        this
    }

    pub fn set_min_height(&mut self, min_height: f32) {
        self.min_height = min_height;
        self.size.1 = self.size.1.max(min_height);
    }

    pub fn set_max_height(&mut self, max_height: f32) {
        self.max_height = max_height;
        self.size.1 = self.size.1.min(max_height);
    }

    pub fn set_forced_offset_y(&mut self, offset: f32) {
        self.forced_offset_y = Some(offset);
        self.measure();
    }

    pub fn set_min_width(&mut self, min_width: f32, right_align: bool) {
        self.min_width = min_width;
        self.right_align = right_align;
        self.size.0 = self.size.0.max(min_width);
    }

    pub fn set_max_width(&mut self, max_width: f32) {
        self.max_width = max_width;
        self.size.0 = self.size.0.min(max_width);
    }

    pub fn set_depth(&mut self, color: Color, offset: f32) {
        self.depth = Some((color, offset));
    }

    pub fn with_depth(mut self, color: Color, offset: f32) -> Self {
        self.set_depth(color, offset);
        self
    }

    pub fn set_padding(&mut self, hor: f32, vert: f32) {
        self.hor_padding = hor;
        self.vert_padding = vert;
        self.measure();
    }

    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    pub fn with_padding(mut self, hor: f32, vert: f32) -> Self {
        self.set_padding(hor, vert);
        self
    }

    pub fn with_hover_color(mut self, color: Color) -> Self {
        self.hover_color = Some(color);
        self
    }

    pub fn set_string(&mut self, string: impl Into<String>) {
        let mut string = string.into();
        if string.is_empty() {
            // Empty strings, when measured, result in bad float values
            string.push_str("~~~");
        }
        self.string = string;
        self.measure();
    }

    fn measure(&mut self) {
        let dim =
            measure_text_with_font_tags(&self.string, self.font.as_ref(), self.font_size, 1.0);
        self.measured_offset_y = dim.offset_y;

        self.size = (
            dim.width.max(0.0) + self.hor_padding * 2.0,
            self.offset_y().max(0.0) + self.vert_padding * 2.0,
        );
        self.size.1 = self.size.1.max(self.min_height).min(self.max_height);
        assert!(self.size.0.is_finite() && self.size.1.is_finite());
    }

    fn offset_y(&self) -> f32 {
        self.forced_offset_y.unwrap_or(self.measured_offset_y)
    }
}

impl Drawable for TextLine {
    fn draw(&self, x: f32, y: f32) {
        //draw_rectangle(x, y, self.size.0, self.size.1, MAGENTA);

        let offset_y = self.offset_y();

        let y0 = y + self.vert_padding + offset_y;

        let x0 = if self.right_align {
            let text_dimensions =
                measure_text_with_font_tags(&self.string, self.font.as_ref(), self.font_size, 1.0);
            x + self.size.0 - text_dimensions.width - self.hor_padding
        } else {
            x + self.hor_padding
        };

        let (mouse_x, mouse_y) = mouse_position();
        let hovered =
            (x..x + self.size.0).contains(&mouse_x) && (y..y + self.size.1).contains(&mouse_y);

        if let Some(bg_color) = self.bg_color {
            draw_rectangle(x, y, self.size.0, self.size.1, bg_color);
        }
        if let Some(hover_bg_color) = self.hover_bg_color {
            if hovered {
                draw_rectangle(x, y, self.size.0, self.size.1, hover_bg_color);
            }
        }

        if let Some((color, depth_offset)) = self.depth {
            let params = TextParams {
                font_size: self.font_size,
                color,
                font: self.font.as_ref(),
                ..Default::default()
            };
            draw_text_with_font_tags(
                &self.string,
                x0 + depth_offset,
                y0 + depth_offset,
                params,
                false,
            );
        }

        let mut color = self.color;
        if let Some(hover_color) = self.hover_color {
            if hovered {
                color = hover_color;
            }
        }

        let params = TextParams {
            font_size: self.font_size,
            color,
            font: self.font.as_ref(),
            ..Default::default()
        };
        draw_text_with_font_tags(&self.string, x0, y0, params, true);

        draw_debug(x, y, self.size.0, self.size.1);

        if hovered {
            self.has_been_hovered.set(Some((x, y)));
        }
    }

    fn draw_tooltips(&self, x: f32, y: f32) {
        if let Some(tooltip) = self.tooltip.as_ref() {
            //dbg!(&tooltip);
            let (w, h) = self.size();
            let rect = Rect::new(x, y, w, h);
            if rect.contains(mouse_position().into()) {
                draw_tooltip(
                    TooltipPositionPreference::RelativeToRect(rect, Side::BottomRight),
                    &tooltip.header,
                    None,
                    &tooltip.lines,
                    &tooltip.keywords,
                    None,
                    tooltip.icon,
                );
            }
        }
    }

    fn size(&self) -> (f32, f32) {
        self.size
    }
}

const FONT_SYMBOL_H: f32 = 16.0;
const FONT_SYMBOL_Y_OFFSET: f32 = 13.0;
const FONT_STATUS_W: f32 = 10.0;

pub struct FontSymbol {
    pub width: f32,
    pub atlas_index: (u32, u32),
    pub texture_color: Color,
}

impl FontSymbol {
    fn new(width: f32, atlas_index: (u32, u32), texture_color: Color) -> Self {
        Self {
            width,
            atlas_index,
            texture_color,
        }
    }
}

pub static FONT_SYMBOLS: LazyLock<HashMap<&'static str, FontSymbol>> = LazyLock::new(|| {
    let symbol_w = 16.0;
    HashMap::from([
        ("<unchecked>", FontSymbol::new(symbol_w, (4, 0), WHITE)),
        ("<checked>", FontSymbol::new(symbol_w, (5, 0), WHITE)),
        ("<blue_dice>", FontSymbol::new(symbol_w, (0, 0), WHITE)),
        ("<red_dice>", FontSymbol::new(symbol_w, (3, 2), WHITE)),
        ("<mixed_dice>", FontSymbol::new(symbol_w, (5, 2), WHITE)),
        ("<shield>", FontSymbol::new(symbol_w, (1, 0), WHITE)),
        ("<alt_key>", FontSymbol::new(symbol_w, (2, 0), WHITE)),
        ("<warning>", FontSymbol::new(symbol_w, (3, 0), WHITE)),
        ("<info>", FontSymbol::new(symbol_w, (4, 1), WHITE)),
        ("<ap>", FontSymbol::new(9.0, (5, 1), WHITE)),
        ("<lose_ap>", FontSymbol::new(9.0, (6, 1), WHITE)),
        ("<heart>", FontSymbol::new(symbol_w, (0, 1), WHITE)),
        ("<boot>", FontSymbol::new(symbol_w, (1, 2), WHITE)),
        ("<helmet>", FontSymbol::new(symbol_w, (2, 3), WHITE)),
        ("<toughness>", FontSymbol::new(symbol_w, (1, 4), WHITE)),
        ("<evasion>", FontSymbol::new(symbol_w, (2, 4), WHITE)),
        ("<will>", FontSymbol::new(symbol_w, (3, 4), WHITE)),
        ("<lightning>", FontSymbol::new(9.0, (4, 4), WHITE)),
        ("<fire>", FontSymbol::new(symbol_w, (5, 4), WHITE)),
        ("<weight>", FontSymbol::new(symbol_w, (3, 3), WHITE)),
        ("<single_target>", FontSymbol::new(symbol_w, (4, 3), WHITE)),
        ("<multi_target>", FontSymbol::new(symbol_w, (5, 3), WHITE)),
        ("<range>", FontSymbol::new(symbol_w, (6, 3), WHITE)),
        ("<radius>", FontSymbol::new(symbol_w, (6, 2), WHITE)),
        ("<confirm>", FontSymbol::new(symbol_w, (3, 1), WHITE)),
        ("<stamina>", FontSymbol::new(symbol_w, (1, 1), WHITE)),
        ("<stamina_small>", FontSymbol::new(9.0, (1, 3), WHITE)),
        (
            "<stamina_small_crossed>",
            FontSymbol::new(9.0, (0, 6), WHITE),
        ),
        ("<star>", FontSymbol::new(11.0, (1, 6), WHITE)),
        ("<mana>", FontSymbol::new(12.0, (2, 1), WHITE)),
        ("<mana_small>", FontSymbol::new(9.0, (0, 3), WHITE)),
        ("<sword>", FontSymbol::new(12.0, (0, 2), WHITE)),
        ("<target>", FontSymbol::new(symbol_w, (6, 4), WHITE)),
        ("<reaction>", FontSymbol::new(8.0, (0, 4), WHITE)),
        ("<enhancement>", FontSymbol::new(12.0, (0, 5), WHITE)),
        ("<right_click>", FontSymbol::new(12.0, (1, 5), WHITE)),
        ("<left_click>", FontSymbol::new(12.0, (2, 5), WHITE)),
        ("<weak_hit>", FontSymbol::new(12.0, (3, 5), WHITE)),
        ("<strong_hit>", FontSymbol::new(12.0, (4, 5), WHITE)),
        ("<critical_hit>", FontSymbol::new(12.0, (5, 5), WHITE)),
        ("<cooldown>", FontSymbol::new(14.0, (6, 5), WHITE)),
    ])
});

pub fn validate_string(s: &str) {
    measure_text_with_font_tags(&s, None, 1, 1.0);
}

pub fn measure_text_with_font_tags(
    line: &str,
    font: Option<&Font>,
    font_size: u16,
    font_scale: f32,
) -> TextDimensions {
    let parts = line.split("|");
    let mut w = 0.0;
    let mut h: f32 = 0.0;
    let mut offset_y: Option<f32> = None;
    for mut part in parts {
        if let Some(symbol) = FONT_SYMBOLS.get(part) {
            w += symbol.width;
            h = h.max(FONT_SYMBOL_H);
            let symbol_offset = FONT_SYMBOL_Y_OFFSET; //13.0;
            if let Some(prev_offset_y) = offset_y {
                offset_y = Some(prev_offset_y.max(symbol_offset));
            } else {
                offset_y = Some(symbol_offset);
            }
        } else if consume_prefix_tag("<status>", &mut part) {
            w += FONT_STATUS_W;
            h = h.max(FONT_SYMBOL_H);
        } else if consume_prefix_tag("<condition>", &mut part) {
            let cond = parse_condition(line, part);
            w += FONT_STATUS_W;
            measure_text_part(
                font,
                font_size,
                font_scale,
                &mut w,
                &mut h,
                &mut offset_y,
                &format!("<keyword> {}", cond.name()),
            );
        } else {
            measure_text_part(
                font,
                font_size,
                font_scale,
                &mut w,
                &mut h,
                &mut offset_y,
                part,
            );
        }
    }

    TextDimensions {
        width: w,
        height: h,
        offset_y: offset_y.unwrap_or(0.0),
    }
}

fn measure_text_part(
    font: Option<&Font>,
    font_size: u16,
    font_scale: f32,
    w: &mut f32,
    h: &mut f32,
    offset_y: &mut Option<f32>,
    mut part: &str,
) {
    let font_size = font_size;
    let _ = consume_prefix_tag("<value>", &mut part)
        || consume_prefix_tag("<trigger>", &mut part)
        || consume_prefix_tag("<keyword>", &mut part)
        || consume_prefix_tag("<bonus>", &mut part)
        || consume_prefix_tag("<penalty>", &mut part)
        || consume_prefix_tag("<faded>", &mut part)
        || consume_prefix_tag("<stat>", &mut part)
        || consume_prefix_tag("<name>", &mut part)
        || consume_prefix_tag("<strikethrough>", &mut part);

    if !part.is_empty() {
        let dim = measure_text(part, font, font_size, font_scale);

        if let Some(prev_offset_y) = *offset_y {
            *offset_y = Some(dim.offset_y.max(prev_offset_y))
        } else {
            *offset_y = Some(dim.offset_y);
        }

        *w += dim.width;
        *h = h.max(dim.height);
    }
}

pub fn draw_font_symbol(
    screen_pos: (f32, f32),
    symbol_index: (u32, u32),
    confirm_symbol: bool,
    texture_color: Color,
) {
    let texture = FONT_SYMBOL_TEXTURE.get().unwrap();
    let src_size = 16.0;
    let (col, row) = symbol_index;
    let mut source_rect = Rect::new(
        col as f32 * src_size,
        row as f32 * src_size,
        src_size,
        src_size,
    );
    let params = if confirm_symbol {
        source_rect.y += 2.0;
        source_rect.w = 13.0;
        source_rect.h = 13.0;
        DrawTextureParams {
            rotation: oscillate_loop(1.0, 0.0, PI * 2.0),
            source: Some(source_rect),
            pivot: Some((screen_pos.0 + 6.5, screen_pos.1 + 6.5).into()),
            ..Default::default()
        }
    } else {
        DrawTextureParams {
            source: Some(source_rect),
            ..Default::default()
        }
    };
    draw_texture_ex(texture, screen_pos.0, screen_pos.1, texture_color, params);
}

pub fn draw_text_with_font_tags(
    line: &str,
    x: f32,
    y: f32,
    params: TextParams<'_>,
    render_tags: bool,
) -> (f32, f32) {
    let x = x.round();
    let y = y.round();

    let symbol_offset = FONT_SYMBOL_Y_OFFSET; //13.0;
    let mut x0 = x;
    let mut h: f32 = 0.0;
    let parts = line.split("|").filter(|p| !p.is_empty());

    let draw_status = |status_id: StatusId, x0: &mut f32| {
        draw_status_icon(
            status_id,
            *x0,
            y - FONT_STATUS_W,
            Some((FONT_STATUS_W, FONT_STATUS_W)),
        );
        *x0 += FONT_STATUS_W;
    };

    for mut part in parts {
        if let Some(symbol) = FONT_SYMBOLS.get(part) {
            if render_tags {
                draw_font_symbol(
                    (x0, y - symbol_offset),
                    symbol.atlas_index,
                    part == "<confirm>",
                    symbol.texture_color,
                );
            }
            x0 += symbol.width;
        } else if consume_prefix_tag("<status>", &mut part) {
            let status_id = parse_status_id(line, part);
            draw_status(status_id, &mut x0);
        } else if consume_prefix_tag("<condition>", &mut part) {
            let cond = parse_condition(line, part);
            let status_id = cond.status_id();
            draw_status(status_id, &mut x0);

            draw_text_part(
                &params,
                render_tags,
                &mut x0,
                y,
                &mut h,
                &format!("<keyword> {}", cond.name()),
            );
        } else {
            draw_text_part(&params, render_tags, &mut x0, y, &mut h, part);

            if part.is_empty() {
                eprintln!("WARN: Unexpected empty tag in line: {:?}", line);
            }
        }
    }
    let w = x0 - x;
    (w, h)
}

fn parse_status_id(line: &str, part: &str) -> StatusId {
    // Serde needs a json string value (with quotes)
    let part = format!("\"{}\"", part);
    serde_json::from_str(&part)
        .unwrap_or_else(|e| panic!("Invalid status tag in '{}': {:?}", line, e))
}

fn parse_condition(line: &str, part: &str) -> Condition {
    // Serde needs a json string value (with quotes)
    let part = format!("\"{}\"", part);
    serde_json::from_str(&part)
        .unwrap_or_else(|e| panic!("Invalid condition tag in '{}': {:?}", line, e))
}

fn draw_text_part(
    params: &TextParams<'_>,
    render_tags: bool,
    x: &mut f32,
    y: f32,
    h: &mut f32,
    mut part: &str,
) {
    let mut params = params.clone();
    let mut strikethrough = false;
    let mut depth = false;
    if consume_prefix_tag("<value>", &mut part) {
        if render_tags {
            params.color = WHITE; // Color::new(0.9, 0.7, 1.0, 1.0);
            depth = true;
            //params.font_size = (params.font_size as f32 * 1.5).floor() as u16;
        }
    } else if consume_prefix_tag("<trigger>", &mut part) {
        if render_tags {
            params.color = WHITE;
        }
    } else if consume_prefix_tag("<keyword>", &mut part) {
        if render_tags {
            params.color = COL_KEYWORD;
        }
    } else if consume_prefix_tag("<bonus>", &mut part) {
        if render_tags {
            params.color = COL_BONUS;
        }
    } else if consume_prefix_tag("<penalty>", &mut part) {
        if render_tags {
            params.color = COL_PENALTY;
        }
    } else if consume_prefix_tag("<faded>", &mut part) {
        if render_tags {
            params.color = COL_TEXT_FADED;
        }
    } else if consume_prefix_tag("<stat>", &mut part) {
        if render_tags {
            params.color = COL_GREEN_3;
        }
    } else if consume_prefix_tag("<name>", &mut part) {
        if render_tags {
            params.color = character_name_color(part);
        }
    } else if consume_prefix_tag("<strikethrough>", &mut part) {
        strikethrough = true;
    }

    let part_dimensions = draw_text_crisp(part, *x, y, params.clone());

    *h = h.max(part_dimensions.height);

    if depth {
        draw_text_crisp(part, *x + 1.0, y, params);
    }

    if strikethrough && render_tags {
        let y0 = y - part_dimensions.offset_y + part_dimensions.height / 2.0;
        draw_line(*x, y0, *x + part_dimensions.width, y0, 2.0, WHITE);
    }

    *x += part_dimensions.width;
}

pub fn character_name_color(name: &str) -> Color {
    match name {
        "Bob" | "Gorm" | "Test fighter" => COL_BOB,
        "Alice" | "Ylva" | "Test archer" => COL_ALICE,
        "Clara" | "Idun" | "Test mage" => COL_CLARA,
        _ => COL_ENEMY,
    }
}

fn consume_prefix_tag(tag: &str, part: &mut &str) -> bool {
    if part.starts_with(tag) {
        *part = &part[tag.len()..];
        true
    } else {
        false
    }
}

pub fn draw_text_crisp(text: &str, x: f32, y: f32, params: TextParams) -> TextDimensions {
    // Drawing at non-integer coordinates cause blurry text
    draw_text_ex(text, x.floor(), y.floor(), params)
}

#[derive(Clone, Default)]
pub struct Rectangle {
    pub size: (f32, f32),
    pub style: Style,
    pub texture: Option<StatusId>,
    pub has_been_hovered: Cell<bool>,
}

impl Drawable for Rectangle {
    fn draw(&self, x: f32, y: f32) {
        self.style.draw(x, y, self.size);
        if let Some(texture) = &self.texture {
            draw_status_icon(*texture, x, y, Some(self.size));
        }
        if Rect::new(x, y, self.size.0, self.size.1).contains(mouse_position().into()) {
            self.has_been_hovered.set(true);
        }
    }

    fn size(&self) -> (f32, f32) {
        self.size
    }
}

// TODO
impl Rectangle {
    pub fn draw(&self, x: f32, y: f32) {
        self.style.draw(x, y, self.size);
    }
}

#[derive(Default, Copy, Clone, Debug)]
pub struct Style {
    pub bg_color: Option<Color>,
    pub fg_color: Option<Color>,
    pub border: Option<Border>,
    pub padding: f32,
}

#[derive(Copy, Clone, Debug)]
pub struct Border {
    pub color: Color,
    pub inner_rounding: Option<f32>,
    pub outer_rounding: Option<(Color, f32)>,
    pub thickness: f32,
    pub double: Option<(Color, f32)>,
    pub corner_ornamentation: Option<(Color, f32, f32)>,
}

impl Default for Border {
    fn default() -> Self {
        Self {
            color: Default::default(),
            inner_rounding: None,
            outer_rounding: None,
            thickness: 1.0,
            double: None,
            corner_ornamentation: None,
        }
    }
}

impl Border {
    pub fn with_color(color: Color) -> Self {
        Self {
            color,
            ..Default::default()
        }
    }
}

impl Style {
    pub fn draw(&self, x: f32, y: f32, size: (f32, f32)) {
        self.draw_background(x, y, size);
        self.draw_foreground(x, y, size);
    }

    pub fn draw_background(&self, x: f32, y: f32, size: (f32, f32)) {
        if let Some(color) = self.bg_color {
            draw_rectangle(x, y, size.0, size.1, color);
        }
    }

    pub fn draw_foreground(&self, x: f32, y: f32, size: (f32, f32)) {
        if let Some(color) = self.fg_color {
            draw_rectangle(x, y, size.0, size.1, color);
        }
        if let Some(border) = self.border {
            if let Some(rounding) = border.inner_rounding {
                draw_rounded_rectangle_lines(
                    x,
                    y,
                    size.0,
                    size.1,
                    border.thickness,
                    border.color,
                    rounding,
                    border.outer_rounding,
                );
            } else {
                draw_rectangle_lines2(x, y, size.0, size.1, border.thickness, border.color);
            }

            if let Some((color, margin)) = border.double {
                draw_rectangle_lines2(
                    x + margin,
                    y + margin,
                    size.0 - 2.0 * margin,
                    size.1 - 2.0 * margin,
                    border.thickness,
                    color,
                );
            }
            if let Some((color, margin, w)) = border.corner_ornamentation {
                let thickness = 2.0;
                draw_rectangle_lines2(x + margin, y + margin, w, w, thickness, color);
                draw_rectangle_lines2(x + size.0 - margin - w, y + margin, w, w, thickness, color);
                draw_rectangle_lines2(x + margin, y + size.1 - margin - w, w, w, thickness, color);
                draw_rectangle_lines2(
                    x + size.0 - margin - w,
                    y + size.1 - margin - w,
                    w,
                    w,
                    thickness,
                    color,
                );
            }
        }
    }
}

pub struct Circle {
    pub r: f32,
    pub color: Rc<Cell<Color>>,
}

impl Circle {
    pub fn draw(&self, x: f32, y: f32) {
        draw_circle(x + self.r, y + self.r, self.r, self.color.get());
        draw_circle_lines(x + self.r, y + self.r, self.r, 1.0, DARKGRAY);
    }

    pub fn size(&self) -> (f32, f32) {
        (self.r * 2.0, self.r * 2.0)
    }
}

pub enum LayoutDirection {
    Horizontal,
    Vertical,
}

impl Default for LayoutDirection {
    fn default() -> Self {
        Self::Horizontal
    }
}

#[derive(Copy, Clone, Debug)]
pub enum Align {
    Start,
    Center,
    End,
}

impl Default for Align {
    fn default() -> Self {
        Self::Start
    }
}

pub struct ContainerScroll {
    offset: Cell<f32>,
    pub scroll_speed: f32,
    is_dragging: Cell<bool>,
}

impl ContainerScroll {
    pub fn new(scroll_speed: f32) -> Self {
        Self {
            scroll_speed,
            ..Default::default()
        }
    }
}

impl Default for ContainerScroll {
    fn default() -> Self {
        Self {
            offset: Default::default(),
            scroll_speed: 15.0,
            is_dragging: Cell::new(false),
        }
    }
}

#[derive(Default)]
pub struct Container {
    pub layout_dir: LayoutDirection,
    //pub reverse_vertical: bool,
    pub align: Align,
    pub margin: f32,
    pub style: Style,
    pub min_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    pub children: Vec<Element>,
    pub border_between_children: Option<Color>,
    pub scroll: Option<ContainerScroll>,
    pub tooltip: Option<SimpleTooltip>,
    pub last_drawn_rectangle: Cell<Rect>,
    pub bg_texture: Option<(Texture2D, (f32, f32))>,
}

impl Container {
    pub fn size(&self) -> (f32, f32) {
        let (mut w, mut h) = self.content_size();

        if let Some(min_w) = self.min_width {
            w = w.max(min_w);
        }
        if let Some(min_h) = self.min_height {
            h = h.max(min_h);
        }
        if let Some(max_h) = self.max_height {
            h = h.min(max_h);
        }

        (w, h)
    }

    fn content_size_larger_than_container(&self) -> bool {
        let (w, h) = self.content_size();

        if let Some(max_h) = self.max_height {
            if h > max_h {
                return true;
            }
        }

        false
    }

    pub fn push_child(&mut self, element: Element) {
        let mut was_scrolled_to_end = false;
        if let Some(scroll) = &self.scroll {
            let content_size = self.content_size();
            let size = self.size();
            if scroll.offset.get() == content_size.1 - size.1 || content_size.1 < size.1 {
                was_scrolled_to_end = true;
            }
        }

        self.children.push(element);

        if let Some(scroll) = &self.scroll {
            if was_scrolled_to_end {
                scroll.offset.set(self.content_size().1 - self.size().1);
            }
        }
    }

    pub fn content_size(&self) -> (f32, f32) {
        let mut w = 0.0;
        let mut h = 0.0;
        for element in &self.children {
            let size = element.size();

            match self.layout_dir {
                LayoutDirection::Horizontal => {
                    w += size.0;
                    if size.1 > h {
                        h = size.1;
                    }
                }
                LayoutDirection::Vertical => {
                    h += size.1;
                    if size.0 > w {
                        w = size.0;
                    }
                }
            }
        }

        w += self.style.padding * 2.0;
        h += self.style.padding * 2.0;

        if !self.children.is_empty() {
            let total_margin = (self.children.len() - 1) as f32 * self.margin;
            match self.layout_dir {
                LayoutDirection::Horizontal => w += total_margin,
                LayoutDirection::Vertical => h += total_margin,
            }
        }

        (w, h)
    }

    pub fn remove_dropped_children(&mut self) {
        self.children.retain(|child| match child {
            Element::WeakRefCell(weak) => weak.upgrade().is_some(),
            _ => true,
        })
    }

    pub fn draw(&self, x: f32, y: f32) -> (f32, f32) {
        self._draw(x, y, false)
    }

    pub fn draw_tooltips(&self, x: f32, y: f32) {
        self._draw(x, y, true);

        if let Some(tooltip) = self.tooltip.as_ref() {
            let (w, h) = self.size();
            let rect = Rect::new(x, y, w, h);
            if rect.contains(mouse_position().into()) {
                draw_tooltip(
                    TooltipPositionPreference::RelativeToRect(rect, Side::BottomRight),
                    &tooltip.header,
                    None,
                    &tooltip.lines,
                    &tooltip.keywords,
                    None,
                    None,
                );
            }
        }
    }

    fn _draw(&self, x: f32, y: f32, only_tooltips: bool) -> (f32, f32) {
        let size = self.size();
        self.last_drawn_rectangle
            .set(Rect::new(x, y, size.0, size.1));
        if !only_tooltips {
            self.style.draw_background(x, y, size);

            if let Some((texture, size)) = self.bg_texture.as_ref() {
                draw_texture_ex(
                    &texture,
                    x,
                    y,
                    WHITE,
                    DrawTextureParams {
                        dest_size: Some((*size).into()),
                        ..Default::default()
                    },
                );
            }
        }

        let mut x0 = x + self.style.padding;
        let mut y0 = y + self.style.padding;

        let scroll_offset = self
            .scroll
            .as_ref()
            .map(|scroll| -scroll.offset.get())
            .unwrap_or(0.0);

        for (i, element) in self.children.iter().enumerate() {
            let (element_w, element_h) = element.size();
            let offset = match (&self.align, &self.layout_dir) {
                (Align::Start, LayoutDirection::Horizontal) => (0.0, 0.0),
                (Align::Start, LayoutDirection::Vertical) => (0.0, scroll_offset),
                (Align::Center, LayoutDirection::Horizontal) => {
                    // Place it in the middle, i.e. empty space above and below
                    (0.0, (size.1 - 2.0 * self.style.padding - element_h) / 2.0)
                }
                (Align::Center, LayoutDirection::Vertical) => {
                    // Place it in the middle, i.e. empty space to the left and right
                    (
                        (size.0 - 2.0 * self.style.padding - element_w) / 2.0,
                        scroll_offset,
                    )
                }
                (Align::End, LayoutDirection::Horizontal) => {
                    // Push it down so that it touches the bottom
                    (0.0, size.1 - 2.0 * self.style.padding - element_h)
                }
                (Align::End, LayoutDirection::Vertical) => {
                    // Push it to the right, so that it touches the right side
                    (size.0 - 2.0 * self.style.padding - element_w, scroll_offset)
                }
            };

            let y_element = y0 + offset.1;

            /*
            if self.reverse_vertical {
                y_element -= element_h;
            }
             */

            if (y_element >= y) && (y_element + element.size().1 <= y + size.1 + 5.0) {
                if only_tooltips {
                    element.draw_tooltips(x0 + offset.0, y_element);
                } else {
                    element.draw(x0 + offset.0, y_element);
                }
            }

            match self.layout_dir {
                LayoutDirection::Horizontal => x0 += element_w + self.margin,
                LayoutDirection::Vertical => {
                    /*
                    if self.reverse_vertical {
                        y0 -= element_h + self.margin;
                    } else {
                        y0 += element_h + self.margin
                    }
                     */

                    y0 += element_h + self.margin
                }
            }

            if !(only_tooltips) && i < self.children.len() - 1 {
                if let Some(border_color) = self.border_between_children {
                    let thickness = 1.0;
                    match self.layout_dir {
                        LayoutDirection::Horizontal => draw_line(
                            x0 - self.margin * 0.5,
                            y0,
                            x0 - self.margin * 0.5,
                            y0 + size.1 - self.style.padding * 2.0,
                            thickness,
                            border_color,
                        ),
                        // TODO reverse?
                        LayoutDirection::Vertical => draw_line(
                            x0,
                            y0 - self.margin * 0.5,
                            x0 + size.0 - self.style.padding * 2.0,
                            y0 - self.margin * 0.5,
                            thickness,
                            border_color,
                        ),
                    }
                }
            }
        }

        draw_debug(x, y, size.0, size.1);

        if !only_tooltips {
            if let Some(scroll) = &self.scroll {
                // Only draw scrollbar if the content actually fills the container
                if self.content_size_larger_than_container() {
                    let content_size = self.content_size();

                    let bar_y = y + scroll.offset.get() / content_size.1 * size.1;
                    let bar_h = (size.1.powf(2.0) / content_size.1).min(size.1);
                    let bar_w = 7.0;

                    let area = Rect::new(x + size.0, y, bar_w, size.1);
                    draw_rectangle(area.x, area.y, area.w, area.h, DARKGRAY);
                    draw_rectangle_lines2(
                        area.x,
                        area.y,
                        area.w,
                        area.h,
                        1.0,
                        Color::new(0.25, 0.25, 0.25, 1.00),
                    );
                    let bar = Rect::new(x + size.0 + 1.0, bar_y, bar_w - 2.0, bar_h);
                    draw_rectangle(bar.x, bar.y, bar.w, bar.h, Color::new(0.6, 0.6, 0.6, 1.00));
                    draw_rectangle_lines2(
                        bar.x,
                        bar.y,
                        bar.w,
                        bar.h,
                        1.0,
                        Color::new(0.45, 0.45, 0.45, 1.00),
                    );

                    let (mouse_x, mouse_y) = mouse_position();
                    let mut new_scroll_offset = None;
                    // Scrolling with mousewheel
                    if (x..x + size.0).contains(&mouse_x) && (y..y + size.1).contains(&mouse_y) {
                        let (_dx, dy) = mouse_wheel();
                        if dy != 0.0 && content_size.1 > size.1 {
                            new_scroll_offset =
                                Some(scroll.offset.get() - dy.signum() * scroll.scroll_speed)
                        }
                    }

                    if !is_mouse_button_down(MouseButton::Left) {
                        scroll.is_dragging.set(false);
                    }

                    // Scrolling by dragging with mouse
                    if (x + size.0..x + size.0 + bar_w).contains(&mouse_x)
                        && (y..y + size.1).contains(&mouse_y)
                        && is_mouse_button_pressed(MouseButton::Left)
                    {
                        scroll.is_dragging.set(true);
                    }

                    if scroll.is_dragging.get() {
                        let offset = (mouse_y - bar_h / 2.0 - y) / size.1 * content_size.1;
                        new_scroll_offset = Some(offset);
                    }

                    if let Some(mut new_offset) = new_scroll_offset {
                        /*
                        if self.reverse_vertical {
                            new_offset = new_offset.min(0.0).max(size.1 - content_size.1)
                        } else {
                          */
                        new_offset = new_offset.min(content_size.1 - size.1).max(0.0);
                        //};
                        scroll.offset.set(new_offset);
                    }
                }
            }
        }

        if !only_tooltips {
            self.style.draw_foreground(x, y, size);
        }

        size
    }
}

impl Drawable for Container {
    fn draw(&self, x: f32, y: f32) {
        self.draw(x, y);
    }

    fn size(&self) -> (f32, f32) {
        self.size()
    }

    fn draw_tooltips(&self, x: f32, y: f32) {
        self.draw_tooltips(x, y);
    }
}

#[derive(Debug)]
pub struct SimpleTooltip {
    pub header: String,
    pub lines: Vec<String>,
    pub keywords: Vec<Keyword>,
    pub icon: Option<IconId>,
}

impl SimpleTooltip {
    pub fn new(header: impl Into<String>, lines: Vec<String>, keywords: Vec<Keyword>) -> Self {
        Self {
            header: header.into(),
            lines: lines,
            keywords,
            icon: None,
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub struct TableStyle {
    pub outer_border_color: Option<Color>,
    pub inner_border_color: Option<Color>,
    pub background_color: Option<Color>,
    pub all_columns_same_width: bool,
    pub row_font_sizes: &'static [u16],
    pub cell_padding: (f32, f32),
    pub default_text_color: Color,
    pub min_width: Option<f32>,
}

impl Default for TableStyle {
    fn default() -> Self {
        Self {
            outer_border_color: Some(GRAY),
            inner_border_color: Some(GRAY),
            background_color: None,
            all_columns_same_width: false,
            row_font_sizes: &[],
            cell_padding: (8.0, 8.0),
            default_text_color: WHITE,
            min_width: None,
        }
    }
}

pub struct TableCell {
    text: String,
    color_override: Option<Color>,
    depth: Option<Color>,
    tooltip: Option<SimpleTooltip>,
}

impl TableCell {
    pub fn new(text: impl Into<String>, color: Option<Color>, depth: Option<Color>) -> Self {
        Self {
            text: text.into(),
            color_override: color,
            depth,
            tooltip: None,
        }
    }
}

impl<T> From<T> for TableCell
where
    T: Into<String>,
{
    fn from(text: T) -> Self {
        TableCell {
            text: text.into(),
            color_override: None,
            depth: None,
            tooltip: None,
        }
    }
}

pub fn table(
    cells: Vec<TableCell>,
    column_alignments: Vec<Align>,
    font: Font,
    style: TableStyle,
) -> Container {
    let num_cols = column_alignments.len();
    let mut columns: Vec<Vec<TextLine>> = vec![];
    for _ in 0..num_cols {
        columns.push(vec![]);
    }

    let mut font_size = 16;

    let mut col_i = 0;
    let mut row_i = 0;
    let mut max_height_in_row: f32 = 0.0;
    for cell in cells {
        if let Some(row_font_size) = style.row_font_sizes.get(row_i) {
            font_size = *row_font_size;
        }

        let mut text = TextLine::new(
            cell.text,
            font_size,
            cell.color_override.unwrap_or(style.default_text_color),
            Some(font.clone()),
        );

        if let Some(t) = cell.tooltip {
            text.tooltip = Some(t);
        }

        if let Some(depth) = cell.depth {
            text = text.with_depth(depth, 1.0);
        }
        text.set_padding(style.cell_padding.0, style.cell_padding.1);
        max_height_in_row = max_height_in_row.max(text.size().1);
        columns[col_i].push(text);
        col_i = (col_i + 1) % num_cols;
        if col_i == 0 {
            for col in columns.iter_mut() {
                // align cells vertically
                col[row_i].set_min_height(max_height_in_row);
            }
            row_i += 1;
            max_height_in_row = 0.0;
        }
    }

    let mut max_col_w: f32 = 0.0;

    let columns: Vec<Container> = columns
        .into_iter()
        .enumerate()
        .map(|(i, col)| Container {
            layout_dir: LayoutDirection::Vertical,
            border_between_children: style.inner_border_color,
            align: column_alignments[i],
            children: col.into_iter().map(Element::Text).collect(),
            ..Default::default()
        })
        .inspect(|col| max_col_w = max_col_w.max(col.size().0))
        .collect();

    let columns = columns
        .into_iter()
        .map(|mut col| {
            if style.all_columns_same_width {
                col.min_width = Some(max_col_w);
            }
            Element::Container(col)
        })
        .collect();

    Container {
        layout_dir: LayoutDirection::Horizontal,
        style: Style {
            border: style.outer_border_color.map(Border::with_color),
            bg_color: style.background_color,
            ..Default::default()
        },
        border_between_children: style.inner_border_color,
        children: columns,
        min_width: style.min_width,
        ..Default::default()
    }
}

pub fn draw_debug(x: f32, y: f32, w: f32, h: f32) {
    if DEBUG.load(std::sync::atomic::Ordering::Relaxed) {
        draw_rectangle_lines2(x, y, w, h, 1.0, MAGENTA);
    }
}

pub struct Checkbox {
    size: (f32, f32),
    sound_player: SoundPlayer,
    pub checked: Rc<Cell<bool>>,
    hotkey: Option<KeyCode>,
}

impl Checkbox {
    pub fn new(
        size: (f32, f32),
        sound_player: SoundPlayer,
        checked: Rc<Cell<bool>>,
        hotkey: Option<KeyCode>,
    ) -> Self {
        Self {
            size,
            checked,
            sound_player,
            hotkey,
        }
    }
}

impl Drawable for Checkbox {
    fn draw(&self, x: f32, y: f32) {
        let (w, h) = self.size;
        let hovered = Rect::new(x, y, w, h).contains(mouse_position().into());

        let mut clicked = false;
        if let Some(hotkey) = self.hotkey {
            if is_key_pressed(hotkey) {
                clicked = true;
            }
        }
        if is_mouse_button_pressed(MouseButton::Left) && hovered {
            clicked = true;
        }
        if clicked {
            self.checked.set(!self.checked.get());
            self.sound_player.play(SoundId::ClickButton);
        }

        draw_rectangle(x, y, w, h, WHITE);
        draw_rectangle(
            x + 1.0,
            y + 1.0,
            w - 2.0,
            h - 2.0,
            if hovered { GRAY } else { DARKGRAY },
        );
        if self.checked.get() {
            draw_line(x + 1.0, y + 1.0, x + w - 2.0, y + h - 2.0, 1.0, WHITE);
            draw_line(x + 1.0, y + h - 2.0, x + w - 2.0, y + 1.0, 1.0, WHITE);
        }
    }

    fn size(&self) -> (f32, f32) {
        self.size
    }
}
