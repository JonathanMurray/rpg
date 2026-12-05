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

pub struct Shaders {
    texture: Texture2D,
    torchlight_material: Material,
}

impl Shaders {
    pub fn new() -> Self {
        const TORCHLIGHT_FRAGMENT_SHADER: &'static str = include_str!("torchlight.frag");
        const VERTEX_SHADER: &'static str = include_str!("vertex.vert");

        let texture = render_target(500, 500).texture;
        let torchlight_material = load_material(
            ShaderSource::Glsl {
                vertex: VERTEX_SHADER,
                fragment: TORCHLIGHT_FRAGMENT_SHADER,
            },
            MaterialParams {
                uniforms: vec![
                    UniformDesc::new("screenSize", UniformType::Float2),
                    UniformDesc::new("canvasSize", UniformType::Float2),
                    UniformDesc::new("canvasPos", UniformType::Float2),
                ],
                pipeline_params: PipelineParams {
                    color_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Value(BlendValue::SourceAlpha),
                        BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                    )),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();

        Self {
            torchlight_material,
            texture,
        }
    }

    pub fn draw_torchlight(&self, center_pos: (f32, f32), canvas_size: f32) {
        let material = &self.torchlight_material;
        gl_use_material(material);
        let canvas_size = (canvas_size, canvas_size);
        material.set_uniform("screenSize", (screen_width(), screen_height()));
        material.set_uniform("canvasSize", canvas_size);
        let pos = (
            center_pos.0 - canvas_size.0 / 2.0,
            center_pos.1 - canvas_size.1 / 2.0,
        );
        material.set_uniform("canvasPos", pos);
        draw_texture_ex(
            &self.texture,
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

pub static SHADERS: LazyLock<Shaders> = LazyLock::new(|| Shaders::new());
