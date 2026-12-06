#version 130
precision lowp float;

uniform vec2 screenSize;

uniform vec2 canvasSize;
uniform vec2 canvasPos;

uniform vec4 _Time;
uniform sampler2D _ScreenTexture;

out vec4 color;

void main() {
    float time = _Time.x;
    
    vec2 tex_size = textureSize(_ScreenTexture, 0);
    
    float x = (gl_FragCoord.x - canvasPos.x) / canvasSize.x; // [0, 1]
    float y = (tex_size.y - gl_FragCoord.y - canvasPos.y) / canvasSize.y; // [0, 1]

    float dist = distance(vec2(x, y), vec2(0.5, 0.5));

    if (dist > 0.5) discard;

    float intensity = 1 / 30.0;

    x += sin((y + time) * 3.14 * 8) * intensity;
    

    x = (canvasPos.x / tex_size.x) + x * (canvasSize.x / tex_size.x);
    y = (canvasPos.y / tex_size.y) + y * (canvasSize.y / tex_size.y);

    y = 1.0 - y;
    
    color = texture2D(_ScreenTexture, vec2(x, y));
}