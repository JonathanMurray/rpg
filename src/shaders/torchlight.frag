#version 130
precision lowp float;
uniform vec2 canvasSize;
uniform vec2 screenSize;
uniform vec2 canvasPos;
uniform vec4 _Time;
uniform sampler2D Texture;

out vec4 color;

void main() {
    float time = _Time.x;
    float pi = 3.14159;

    float x = (gl_FragCoord.x-canvasPos.x) / canvasSize.x;
    float y = (screenSize.y - gl_FragCoord.y - canvasPos.y) / canvasSize.y;
    x = 2.0 * (x - 0.5);
    y = 2.0 * (y - 0.5);
    vec2 pos = vec2(x, y);
    vec2 center = vec2(0.0, 0.0);
    float sin_time = sin(time * pi * 1.0); // [-1, 1]
    float t = (sin_time + 9.0) / 8.0; // [1, 1.25]
    color = vec4(1.0, 0.7, 0.5, 0.7 - (distance(pos, center) * t));
}