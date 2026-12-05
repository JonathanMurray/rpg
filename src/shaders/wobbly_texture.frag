#version 130
precision lowp float;

uniform vec2 canvasSize;
uniform vec2 screenSize;
uniform vec2 canvasPos;
uniform vec4 sourceRect;

uniform vec4 _Time;
uniform sampler2D Texture;

out vec4 color;

void main() {
    float time = _Time.x;
    float x = (gl_FragCoord.x-canvasPos.x) / canvasSize.x; // [0, 1]
    float y = (screenSize.y - gl_FragCoord.y - canvasPos.y) / canvasSize.y; // [0, 1]

    x += sin((y + time) * 3.14 * 8) / 64.0;

    vec2 source_pos = sourceRect.xy;
    vec2 source_size = sourceRect.zw;
    vec2 tex_size = textureSize(Texture, 0);

    x = (source_pos.x / tex_size.x) + x * (source_size.x / tex_size.x);
    y = (source_pos.y / tex_size.y) + y * (source_size.y / tex_size.y);

    color = texture2D(Texture, vec2(x, y));
}