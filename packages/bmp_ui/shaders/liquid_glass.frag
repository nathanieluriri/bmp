#version 460 core
precision highp float;

#include <flutter/runtime_effect.glsl>

uniform vec2 uSize;
uniform vec4 uPane;
uniform float uRadius;
uniform float uBevel;
uniform float uDepth;
uniform vec4 uTint;
uniform float uScale;
uniform float uFrost;
uniform sampler2D uBack;

out vec4 fragColor;

float pane(vec2 p, vec2 b, float r) {
  vec2 q = abs(p) - b + r;
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

vec3 back(vec2 p) {
  vec2 uv = clamp(p / uSize, vec2(0.0), vec2(1.0));
  // Newer engines no longer store the backdrop upside down on OpenGL.
#if defined(IMPELLER_TARGET_OPENGLES) && !defined(IMPELLER_OPENGLES_UNFLIPPED_DEPRECATED)
  uv.y = 1.0 - uv.y;
#endif
  return texture(uBack, uv).rgb;
}

void main() {
  vec2 at = FlutterFragCoord().xy;
  vec2 b = uPane.zw * 0.5;
  vec2 p = at - uPane.xy - b;
  float d = pane(p, b, uRadius);

  vec2 e = vec2(0.75, 0.0);
  vec2 slope = vec2(pane(p + e.xy, b, uRadius) - pane(p - e.xy, b, uRadius),
                    pane(p + e.yx, b, uRadius) - pane(p - e.yx, b, uRadius));
  slope = slope / max(length(slope), 0.0001);

  // A quarter circle at the edge, flat in the middle.
  float run = 1.0 - clamp(-d / uBevel, 0.0, 1.0);
  float side = run * run;
  float up = sqrt(max(1.0 - side * side, 0.0));
  vec3 n = normalize(vec3(slope * side, up + 0.02));

  // One refraction per colour: the spread is what makes the coloured fringe.
  vec3 eye = vec3(0.0, 0.0, -1.0);
  vec3 red = refract(eye, n, 1.0 / 1.42);
  vec3 green = refract(eye, n, 1.0 / 1.48);
  vec3 blue = refract(eye, n, 1.0 / 1.56);
  vec2 viaRed = at + red.xy / max(-red.z, 0.2) * uDepth;
  vec2 viaGreen = at + green.xy / max(-green.z, 0.2) * uDepth;
  vec2 viaBlue = at + blue.xy / max(-blue.z, 0.2) * uDepth;

  vec3 sharp = back(viaGreen);
  vec3 seen = sharp;
  if (uFrost > 0.0) {
    // Points on a sunflower spiral cover the disc evenly.
    for (int i = 0; i < 28; i++) {
      float angle = float(i) * 2.399963;
      float reach = sqrt((float(i) + 0.5) / 28.0) * uFrost;
      seen += back(viaGreen + vec2(cos(angle), sin(angle)) * reach);
    }
    seen /= 29.0;
  }
  // The edge stays clear, where the bending is.
  seen = mix(seen, sharp, side * 0.7);
  seen.r += (back(viaRed).r - sharp.r) * side;
  seen.b += (back(viaBlue).b - sharp.b) * side;

  float grey = dot(seen, vec3(0.299, 0.587, 0.114));
  seen = mix(vec3(grey), seen, 1.25);
  seen = mix(seen, uTint.rgb, uTint.a);

  // Light from the upper left, and its weaker exit on the opposite corner.
  vec2 light = normalize(vec2(-0.55, -0.83));
  float facing = dot(slope, light);
  float edge = 1.0 - smoothstep(0.0, 1.6 * uScale, -d);
  float rim = edge * (0.14 + 0.66 * pow(max(facing, 0.0), 1.6) +
                      0.38 * pow(max(-facing, 0.0), 2.2));
  float sheen = side * (0.16 * max(facing, 0.0) + 0.09 * max(-facing, 0.0));
  float fall = 0.035 * (1.0 - clamp((p.y + b.y) / (2.0 * b.y), 0.0, 1.0));

  fragColor = vec4(seen + rim + sheen + fall, 1.0);
}
