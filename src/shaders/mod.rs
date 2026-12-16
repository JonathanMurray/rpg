use std::sync::LazyLock;

use macroquad::{
    color::WHITE,
    material::{gl_use_default_material, gl_use_material, load_material, Material, MaterialParams},
    miniquad::{
        BlendFactor, BlendState, BlendValue, Equation, PipelineParams, ShaderSource, UniformDesc,
        UniformType,
    },
    texture::{draw_texture_ex, render_target, DrawTextureParams, Texture2D},
    window::{screen_height, screen_width},
};

pub struct Shaders(Option<_Shaders>);

pub struct _Shaders {
    blank_texture: Texture2D,
    torchlight_material: Material,
    wobbly_material: Material,
    global_wobble_material: Material,
}

const TORCHLIGHT_FRAGMENT: &'static str = include_str!("torchlight.frag");
const WOBBLY_FRAGMENT: &'static str = include_str!("wobbly_texture.frag");
const GLOBAL_WOBBLE_FRAGMENT: &'static str = include_str!("global_wobble.frag");

const DEFAULT_VERTEX: &'static str = include_str!("default.vert");

impl _Shaders {
    fn new() -> Result<Self, macroquad::Error> {
        let blank_texture = render_target(500, 500).texture;

        let uniforms = vec![
            UniformDesc::new("screenSize", UniformType::Float2),
            UniformDesc::new("canvasSize", UniformType::Float2),
            UniformDesc::new("canvasPos", UniformType::Float2),
            UniformDesc::new("sourceRect", UniformType::Float4),
        ];
        let pipeline_params = PipelineParams {
            color_blend: Some(BlendState::new(
                Equation::Add,
                BlendFactor::Value(BlendValue::SourceAlpha),
                BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
            )),
            ..Default::default()
        };
        let torchlight_material = load_material(
            ShaderSource::Glsl {
                vertex: DEFAULT_VERTEX,
                fragment: TORCHLIGHT_FRAGMENT,
            },
            MaterialParams {
                uniforms: uniforms.clone(),
                pipeline_params,
                ..Default::default()
            },
        )?;

        let wobbly_material = load_material(
            ShaderSource::Glsl {
                vertex: DEFAULT_VERTEX,
                fragment: WOBBLY_FRAGMENT,
            },
            MaterialParams {
                uniforms: uniforms.clone(),
                pipeline_params,
                ..Default::default()
            },
        )?;

        let global_wobble_material = load_material(
            ShaderSource::Glsl {
                vertex: DEFAULT_VERTEX,
                fragment: GLOBAL_WOBBLE_FRAGMENT,
            },
            MaterialParams {
                uniforms,
                pipeline_params,
                ..Default::default()
            },
        )?;

        Ok(Self {
            torchlight_material,
            wobbly_material,
            global_wobble_material,
            blank_texture,
        })
    }

    fn draw_material(&self, center_pos: (f32, f32), canvas_size: (f32, f32), material: &Material) {
        gl_use_material(material);
        material.set_uniform("screenSize", (screen_width(), screen_height()));
        material.set_uniform("canvasSize", canvas_size);
        let pos = (
            center_pos.0 - canvas_size.0 / 2.0,
            center_pos.1 - canvas_size.1 / 2.0,
        );
        material.set_uniform("canvasPos", pos);
        draw_texture_ex(
            &self.blank_texture,
            pos.0,
            pos.1,
            WHITE,
            DrawTextureParams {
                dest_size: Some(canvas_size.into()),
                ..Default::default()
            },
        );
        gl_use_default_material();
    }
}

impl Shaders {
    pub fn new() -> Self {
        match _Shaders::new() {
            Ok(shaders) => Self(Some(shaders)),
            Err(e) => {
                println!("WARN: Couldn't load shaders: {:?}", e);
                Self(None)
            }
        }
    }

    pub fn draw_torchlight(&self, center_pos: (f32, f32), canvas_size: f32) {
        if let Some(shaders) = &self.0 {
            shaders.draw_material(
                center_pos,
                (canvas_size, canvas_size),
                &shaders.torchlight_material,
            );
        }
    }

    pub fn draw_earthquake(&self, center_pos: (f32, f32), canvas_size: f32) {
        if let Some(shaders) = &self.0 {
            shaders.draw_material(
                center_pos,
                (canvas_size, canvas_size),
                &shaders.wobbly_material,
            );
        }
    }

    pub fn draw_wobbling_texture(
        &self,
        texture: &Texture2D,
        pos: (f32, f32),
        params: DrawTextureParams,
    ) {
        if let Some(shaders) = &self.0 {
            let material = &shaders.wobbly_material;
            let canvas_size: (f32, f32) = params.dest_size.unwrap().into();
            let source_rect = params.source.unwrap();
            let source_rect = (source_rect.x, source_rect.y, source_rect.w, source_rect.h);
            gl_use_material(material);

            material.set_uniform("screenSize", (screen_width(), screen_height()));
            material.set_uniform("sourceRect", source_rect);
            material.set_uniform("canvasSize", canvas_size);
            material.set_uniform("canvasPos", pos);

            draw_texture_ex(texture, pos.0, pos.1, WHITE, params);
            gl_use_default_material();
        }
    }

    pub fn wobble_circle(&self, pos: (f32, f32), radius: f32) {
        if let Some(shaders) = &self.0 {
            shaders.draw_material(
                pos,
                (radius * 2.0, radius * 2.0),
                &shaders.global_wobble_material,
            );
        }
    }
}

pub static SHADERS: LazyLock<Shaders> = LazyLock::new(|| Shaders::new());
