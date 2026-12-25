import math
from pyroquad import *


# ---------------------------------------------------------------------------
# Continuous Liquid Water Pipeline (Screen-Space Fluid Rendering)
#
# Turns the 729 physics spheres into a single continuous, refractive,
# reflective water surface without using `_ScreenTexture` (which cannot read
# the multisampled canvas target on WASM). All intermediate buffers are
# single-sampled `render_target`s, so this runs identically on Native & WASM.
# ---------------------------------------------------------------------------

Z_RANGE = 12.0

# Pass 1a: Expand spheres in the vertex shader so neighboring particles overlap
# into a closed liquid volume, and write 24-bit packed view-space depth.
DEPTH_VERTEX_SHADER = """#version 100
precision highp float;

attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

uniform mat4 Model;
uniform mat4 Projection;
uniform float uRadius;
uniform float uExpand;
uniform float uTime;
uniform vec3 uCamPos;
uniform vec3 uCamForward;

varying highp float v_view_z;

void main() {
    vec3 N0 = normalize(normal.xyz);
    vec3 world_base = (Model * vec4(position, 1.0)).xyz;
    vec3 N_world = normalize((Model * vec4(N0, 0.0)).xyz);
    vec3 center = world_base - N_world * uRadius;

    float slosh = 0.04 * sin(dot(center, vec3(6.0, 8.0, 7.0)) + uTime * 3.0);
    vec3 world_pos = world_base + N_world * (uRadius * (uExpand - 1.0 + slosh));

    v_view_z = dot(world_pos - uCamPos, uCamForward);
    gl_Position = Projection * vec4(world_pos, 1.0);
}
"""

DEPTH_FRAGMENT_SHADER = """#version 100
precision highp float;

varying highp float v_view_z;
uniform float uZRange;

vec3 pack_depth24(float d) {
    float iv = floor(clamp(d, 0.0, 1.0) * 16777215.0 + 0.5);
    float r = floor(iv / 65536.0);
    float rem = iv - r * 65536.0;
    float g = floor(rem / 256.0);
    float b = rem - g * 256.0;
    return vec3(r, g, b) / 255.0;
}

void main() {
    float d = clamp(v_view_z / uZRange, 0.0, 1.0);
    gl_FragColor = vec4(pack_depth24(d), 1.0);
}
"""

# Pass 1b: Additive metaball thickness field (drives Beer-Lambert absorption
# and gives the liquid a smooth, continuous surface-tension silhouette).
THICKNESS_VERTEX_SHADER = """#version 100
precision highp float;

attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

uniform mat4 Model;
uniform mat4 Projection;
uniform float uRadius;
uniform float uExpand;
uniform vec3 uCamPos;

varying highp float v_facing;

void main() {
    vec3 N0 = normalize(normal.xyz);
    vec3 world_base = (Model * vec4(position, 1.0)).xyz;
    vec3 N_world = normalize((Model * vec4(N0, 0.0)).xyz);

    vec3 world_pos = world_base + N_world * (uRadius * (uExpand - 1.0));
    vec3 to_cam = uCamPos - world_pos;
    vec3 V = to_cam * inversesqrt(max(dot(to_cam, to_cam), 1e-8));
    v_facing = max(dot(N_world, V), 0.0);

    gl_Position = Projection * vec4(world_pos, 1.0);
}
"""

THICKNESS_FRAGMENT_SHADER = """#version 100
precision highp float;

varying highp float v_facing;

void main() {
    float f = v_facing;
    float t = f * f * f * 0.090;
    gl_FragColor = vec4(t, t, t, 1.0);
}
"""

# Shared fullscreen quad vertex shader (pixel-exact across render targets & screen)
FULLSCREEN_VERTEX_SHADER = """#version 100
precision highp float;

attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;

varying highp vec2 v_uv;

void main() {
    v_uv = texcoord;
    gl_Position = vec4(texcoord * 2.0 - 1.0, 0.0, 1.0);
}
"""

# Pass 2a: Separable edge-preserving bilateral filter that melts sphere bumps
# into a single mirror-smooth water surface while preserving sharp edges.
BILATERAL_FRAGMENT_SHADER = """#version 100
precision highp float;

varying highp vec2 v_uv;

uniform sampler2D Texture;
uniform vec2 uStep;
uniform float uZRange;
uniform float uDepthFalloff;

float unpack_depth24(vec3 rgb) {
    float r = floor(rgb.r * 255.0 + 0.5);
    float g = floor(rgb.g * 255.0 + 0.5);
    float b = floor(rgb.b * 255.0 + 0.5);
    return (r * 65536.0 + g * 256.0 + b) / 16777215.0;
}

vec3 pack_depth24(float d) {
    float iv = floor(clamp(d, 0.0, 1.0) * 16777215.0 + 0.5);
    float r = floor(iv / 65536.0);
    float rem = iv - r * 65536.0;
    float g = floor(rem / 256.0);
    float b = rem - g * 256.0;
    return vec3(r, g, b) / 255.0;
}

void main() {
    vec4 center_s = texture2D(Texture, v_uv);
    if (center_s.a < 0.5) {
        gl_FragColor = vec4(0.0);
        return;
    }

    float center_z = unpack_depth24(center_s.rgb) * uZRange;
    float inv_2sigma_s2 = 1.0 / (2.0 * 3.4 * 3.4);
    float inv_2sigma_r2 = 1.0 / (2.0 * uDepthFalloff * uDepthFalloff);

    float sum = center_z;
    float wsum = 1.0;

    for (int i = -5; i <= 5; i++) {
        if (i == 0) continue;
        float fi = float(i);
        vec2 suv = clamp(v_uv + uStep * fi, vec2(0.0005), vec2(0.9995));
        vec4 s = texture2D(Texture, suv);
        if (s.a < 0.5) continue;

        float sz = unpack_depth24(s.rgb) * uZRange;
        float dz = sz - center_z;

        float ws = exp(-(fi * fi) * inv_2sigma_s2);
        float wr = exp(-(dz * dz) * inv_2sigma_r2);
        float w = ws * wr;

        sum += sz * w;
        wsum += w;
    }

    float smooth_d = clamp((sum / wsum) / uZRange, 0.0, 1.0);
    gl_FragColor = vec4(pack_depth24(smooth_d), 1.0);
}
"""

# Pass 2b: Separable Gaussian blur for the smooth metaball thickness field.
THICK_BLUR_FRAGMENT_SHADER = """#version 100
precision highp float;

varying highp vec2 v_uv;

uniform sampler2D Texture;
uniform vec2 uStep;

void main() {
    float sum = texture2D(Texture, v_uv).r * 0.227027;
    sum += texture2D(Texture, clamp(v_uv + uStep * 1.5, vec2(0.001), vec2(0.999))).r * 0.1945946;
    sum += texture2D(Texture, clamp(v_uv - uStep * 1.5, vec2(0.001), vec2(0.999))).r * 0.1945946;
    sum += texture2D(Texture, clamp(v_uv + uStep * 3.5, vec2(0.001), vec2(0.999))).r * 0.1216216;
    sum += texture2D(Texture, clamp(v_uv - uStep * 3.5, vec2(0.001), vec2(0.999))).r * 0.1216216;
    sum += texture2D(Texture, clamp(v_uv + uStep * 5.5, vec2(0.001), vec2(0.999))).r * 0.0702703;
    sum += texture2D(Texture, clamp(v_uv - uStep * 5.5, vec2(0.001), vec2(0.999))).r * 0.0702703;
    gl_FragColor = vec4(sum, sum, sum, 1.0);
}
"""

# Pass 3: Reconstruct smooth 3D normals from smoothed depth, refract the live
# background scene, reflect the 360 coastal HDRI, apply Beer-Lambert absorption,
# underwater caustics, backlit subsurface scatter, and crisp GGX sun glints.
WATER_COMPOSITE_FRAGMENT_SHADER = """#version 100
precision highp float;

varying highp vec2 v_uv;

uniform sampler2D Texture;      // Smoothed 24-bit view-space depth + mask (Nearest)
uniform sampler2D uThickness;   // Smoothed metaball volumetric thickness (Linear)
uniform sampler2D uBackground;  // Background scene (skybox + grid + cube wires)
uniform sampler2D uEnv;         // 360 equirectangular HDRI skybox for reflections

uniform vec2 uDepthSize;
uniform vec2 uTexelSize;
uniform float uZRange;
uniform float uTime;
uniform vec3 uCamPos;
uniform vec3 uCamForward;
uniform vec3 uCamRight;
uniform vec3 uCamUp;
uniform float uTanHalfFovy;
uniform float uAspect;

// Exact sun direction measured from sundowner_overlook_hdr.png
const vec3 SUN_DIR = vec3(0.7201, 0.4533, 0.5253);
const vec3 SUN_COLOR = vec3(1.0, 0.97, 0.91);

float unpack_depth24(vec3 rgb) {
    float r = floor(rgb.r * 255.0 + 0.5);
    float g = floor(rgb.g * 255.0 + 0.5);
    float b = floor(rgb.b * 255.0 + 0.5);
    return (r * 65536.0 + g * 256.0 + b) / 16777215.0;
}

// Bilinear interpolation performed after unpacking 24-bit depth so normals stay
// sub-pixel smooth at any window resolution.
vec2 sample_depth_bilinear(vec2 uv) {
    vec2 fcoord = uv * uDepthSize - 0.5;
    vec2 base = floor(fcoord);
    vec2 frac = fcoord - base;

    vec2 uv00 = clamp((base + vec2(0.5, 0.5)) * uTexelSize, vec2(0.0005), vec2(0.9995));
    vec2 uv10 = clamp((base + vec2(1.5, 0.5)) * uTexelSize, vec2(0.0005), vec2(0.9995));
    vec2 uv01 = clamp((base + vec2(0.5, 1.5)) * uTexelSize, vec2(0.0005), vec2(0.9995));
    vec2 uv11 = clamp((base + vec2(1.5, 1.5)) * uTexelSize, vec2(0.0005), vec2(0.9995));

    vec4 s00 = texture2D(Texture, uv00);
    vec4 s10 = texture2D(Texture, uv10);
    vec4 s01 = texture2D(Texture, uv01);
    vec4 s11 = texture2D(Texture, uv11);

    float w00 = (1.0 - frac.x) * (1.0 - frac.y) * step(0.5, s00.a);
    float w10 = frac.x         * (1.0 - frac.y) * step(0.5, s10.a);
    float w01 = (1.0 - frac.x) * frac.y         * step(0.5, s01.a);
    float w11 = frac.x         * frac.y         * step(0.5, s11.a);

    float wsum = w00 + w10 + w01 + w11;
    if (wsum < 0.001) {
        return vec2(0.0, 0.0);
    }

    float z = (unpack_depth24(s00.rgb) * w00
             + unpack_depth24(s10.rgb) * w10
             + unpack_depth24(s01.rgb) * w01
             + unpack_depth24(s11.rgb) * w11) * (uZRange / wsum);
    return vec2(z, 1.0);
}

vec3 world_pos_from_uv(vec2 uv, float view_z) {
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 ray_plane = uCamForward
                   + uCamRight * (ndc.x * uAspect * uTanHalfFovy)
                   + uCamUp * (ndc.y * uTanHalfFovy);
    return uCamPos + ray_plane * view_z;
}

vec2 dir_to_uv(vec3 d) {
    vec3 nd = normalize(d);
    float ax = (abs(nd.x) + abs(nd.z) < 1e-6) ? 1.0 : nd.x;
    float u = atan(nd.z, ax) * 0.15915494 + 0.5;
    float v = asin(clamp(nd.y, -1.0, 1.0)) * 0.31830988 + 0.5;
    return vec2(fract(u), clamp(v, 0.002, 0.998));
}

vec3 decode_env(vec3 srgb) {
    vec3 lin = pow(max(srgb, vec3(1e-5)), vec3(2.25));
    float lum = dot(lin, vec3(0.2126, 0.7152, 0.0722));
    lin *= 1.0 + 2.6 * smoothstep(0.56, 1.0, lum);
    return lin;
}

vec3 sample_env(vec3 dir) {
    vec2 uv = dir_to_uv(dir);
    vec2 o = vec2(0.0014, 0.0026);
    vec3 c = texture2D(uEnv, uv).rgb * 0.54;
    c += texture2D(uEnv, vec2(fract(uv.x + o.x), clamp(uv.y + o.y, 0.002, 0.998))).rgb * 0.23;
    c += texture2D(uEnv, vec2(fract(uv.x - o.x), clamp(uv.y - o.y, 0.002, 0.998))).rgb * 0.23;
    return decode_env(c);
}

vec3 ripple_normal(vec3 N, vec3 p, float t) {
    vec3 k1 = vec3(12.0, 8.0, -10.0);
    vec3 k2 = vec3(-10.0, 14.0, 11.0);
    vec3 k3 = vec3(21.0, -16.0, 19.0);

    vec3 g = k1 * cos(dot(p, k1) + t * 2.3) * 0.0014
           + k2 * cos(dot(p, k2) - t * 2.8) * 0.0011
           + k3 * cos(dot(p, k3) + t * 3.4) * 0.00055;

    vec3 g_tan = g - dot(g, N) * N;
    return normalize(N + g_tan);
}

float caustic_filaments(vec3 p, float t) {
    float w1 = sin(dot(p, vec3(27.0, 13.0, 21.0)) + t * 2.3);
    float w2 = sin(dot(p, vec3(-21.0, 25.0, 29.0)) - t * 1.9);
    float w3 = sin(dot(p, vec3(18.0, -27.0, -23.0)) + t * 1.6);
    float c = abs(w1 + w2 + w3) * 0.3333;
    float q = clamp(1.0 - c, 0.0, 1.0);
    float q2 = q * q;
    return q2 * q2 * q2 * q;
}

float schlick_water(float cos_theta) {
    float f = clamp(1.0 - cos_theta, 0.0, 1.0);
    float f2 = f * f;
    return 0.024 + 0.976 * (f2 * f2 * f);
}

float ggx_d(float NdotH, float alpha) {
    float a2 = alpha * alpha;
    float denom = NdotH * NdotH * (a2 - 1.0) + 1.0;
    return a2 / (3.14159265 * denom * denom + 1e-6);
}

vec3 aces_tonemap(vec3 x) {
    const float a = 2.51;
    const float b = 0.03;
    const float c = 2.43;
    const float d = 0.59;
    const float e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

void main() {
    float thick = texture2D(uThickness, v_uv).r;
    float edge_alpha = smoothstep(0.050, 0.066, thick);
    if (edge_alpha < 0.005) {
        discard;
    }

    vec2 zs = sample_depth_bilinear(v_uv);
    if (zs.y < 0.5) {
        discard;
    }

    float z = zs.x;
    vec3 P = world_pos_from_uv(v_uv, z);

    // --- 1. Sub-Pixel Smooth Surface Normal Reconstruction ---
    vec2 dx_uv = vec2(uTexelSize.x * 1.25, 0.0);
    vec2 dy_uv = vec2(0.0, uTexelSize.y * 1.25);

    vec2 sR = sample_depth_bilinear(v_uv + dx_uv);
    vec2 sL = sample_depth_bilinear(v_uv - dx_uv);
    vec2 sU = sample_depth_bilinear(v_uv + dy_uv);
    vec2 sD = sample_depth_bilinear(v_uv - dy_uv);

    vec3 ddx = uCamRight * 0.01;
    if (sR.y > 0.5 && sL.y > 0.5) {
        float dR = abs(sR.x - z);
        float dL = abs(z - sL.x);
        if (dR < 0.15 && dL < 0.15) {
            ddx = 0.5 * (world_pos_from_uv(v_uv + dx_uv, sR.x) - world_pos_from_uv(v_uv - dx_uv, sL.x));
        } else if (dR < dL) {
            ddx = world_pos_from_uv(v_uv + dx_uv, sR.x) - P;
        } else {
            ddx = P - world_pos_from_uv(v_uv - dx_uv, sL.x);
        }
    } else if (sR.y > 0.5) {
        ddx = world_pos_from_uv(v_uv + dx_uv, sR.x) - P;
    } else if (sL.y > 0.5) {
        ddx = P - world_pos_from_uv(v_uv - dx_uv, sL.x);
    }

    vec3 ddy = uCamUp * 0.01;
    if (sU.y > 0.5 && sD.y > 0.5) {
        float dU = abs(sU.x - z);
        float dD = abs(z - sD.x);
        if (dU < 0.15 && dD < 0.15) {
            ddy = 0.5 * (world_pos_from_uv(v_uv + dy_uv, sU.x) - world_pos_from_uv(v_uv - dy_uv, sD.x));
        } else if (dU < dD) {
            ddy = world_pos_from_uv(v_uv + dy_uv, sU.x) - P;
        } else {
            ddy = P - world_pos_from_uv(v_uv - dy_uv, sD.x);
        }
    } else if (sU.y > 0.5) {
        ddy = world_pos_from_uv(v_uv + dy_uv, sU.x) - P;
    } else if (sD.y > 0.5) {
        ddy = P - world_pos_from_uv(v_uv - dy_uv, sD.x);
    }

    vec3 to_cam = uCamPos - P;
    vec3 V = to_cam * inversesqrt(max(dot(to_cam, to_cam), 1e-8));
    vec3 I = -V;

    vec3 cr = cross(ddx, ddy);
    vec3 N_smooth = (dot(cr, cr) > 1e-12) ? normalize(cr) : V;
    if (dot(N_smooth, V) < 0.0) {
        N_smooth = -N_smooth;
    }

    // Surface-tension meniscus curvature near the organic metaball boundary
    vec2 t_dx = vec2(uTexelSize.x * 2.0, 0.0);
    vec2 t_dy = vec2(0.0, uTexelSize.y * 2.0);
    float gx = texture2D(uThickness, clamp(v_uv + t_dx, vec2(0.001), vec2(0.999))).r
             - texture2D(uThickness, clamp(v_uv - t_dx, vec2(0.001), vec2(0.999))).r;
    float gy = texture2D(uThickness, clamp(v_uv + t_dy, vec2(0.001), vec2(0.999))).r
             - texture2D(uThickness, clamp(v_uv - t_dy, vec2(0.001), vec2(0.999))).r;
    float rim_zone = 1.0 - smoothstep(0.05, 0.19, thick);
    vec3 meniscus_tilt = -(uCamRight * gx + uCamUp * gy) * 5.2 * rim_zone;
    N_smooth = normalize(N_smooth + meniscus_tilt);

    vec3 N = ripple_normal(N_smooth, P, uTime);
    float NdotV = max(dot(N, V), 0.001);
    float fresnel = schlick_water(NdotV);

    // --- 2. Screen-Space Background Refraction + Chromatic Dispersion ---
    vec2 view_n = vec2(dot(N, uCamRight), dot(N, uCamUp));
    float refract_weight = smoothstep(0.045, 0.16, thick);
    float refract_amp = (0.016 + 0.055 * clamp(thick * 1.4, 0.0, 1.0)) * refract_weight / max(z * 0.45, 0.50);
    refract_amp = clamp(refract_amp, 0.0, 0.090);

    vec2 uv_r = clamp(v_uv - view_n * (refract_amp * 0.94), vec2(0.002), vec2(0.998));
    vec2 uv_g = clamp(v_uv - view_n * refract_amp,          vec2(0.002), vec2(0.998));
    vec2 uv_b = clamp(v_uv - view_n * (refract_amp * 1.07), vec2(0.002), vec2(0.998));

    vec3 bg_srgb = vec3(
        texture2D(uBackground, uv_r).r,
        texture2D(uBackground, uv_g).g,
        texture2D(uBackground, uv_b).b
    );
    vec3 bg_refract = pow(max(bg_srgb, vec3(1e-5)), vec3(2.2));

    vec3 T_env = refract(I, N, 1.0 / 1.333);
    vec3 env_refract = (dot(T_env, T_env) > 0.0001) ? sample_env(T_env) : sample_env(reflect(I, N));
    vec3 refracted = mix(bg_refract, env_refract, clamp(0.12 + 0.30 * (1.0 - NdotV) * refract_weight, 0.0, 0.46));

    // --- 3. Beer-Lambert Volumetric Water Absorption & Subsurface Scatter ---
    float opt_depth = max(thick - 0.04, 0.0) * 3.2;
    vec3 sigma_a = vec3(1.18, 0.54, 0.105);
    vec3 transmittance = exp(-sigma_a * opt_depth);

    float sun_facing = clamp(dot(N, SUN_DIR) * 0.5 + 0.5, 0.0, 1.0);
    float caust = caustic_filaments(P + T_env * 0.22, uTime);
    vec3 underwater_caustics = vec3(0.12, 0.42, 0.66) * caust * clamp(thick * 1.8, 0.0, 1.0) * sun_facing * 0.16;

    float fwd = clamp(dot(I, SUN_DIR) * 0.5 + 0.5, 0.0, 1.0);
    float fwd2 = fwd * fwd;
    float sss_factor = fwd2 * fwd2 * clamp(1.0 - thick * 0.55, 0.18, 1.0) * smoothstep(0.06, 0.22, thick);
    vec3 sss = vec3(0.012, 0.18, 0.32) * SUN_COLOR * sss_factor * 0.62;

    vec3 deep_scatter = vec3(0.005, 0.052, 0.120) * (0.30 + 0.70 * sun_facing) * (1.0 - transmittance);
    float rim_contrast = 1.0 - 0.22 * rim_zone * (1.0 - fresnel);

    vec3 body_light = (refracted * transmittance + deep_scatter + underwater_caustics + sss) * rim_contrast;

    // --- 4. Mirror Skybox Reflection & Razor-Sharp Solar Specular Glints ---
    vec3 R = reflect(I, N);
    vec3 reflected = sample_env(R) * (1.06 + 0.30 * clamp(R.y, 0.0, 1.0));

    vec3 hv = V + SUN_DIR;
    vec3 H = hv * inversesqrt(max(dot(hv, hv), 1e-6));
    float NdotH = max(dot(N, H), 0.0);
    float NdotL = max(dot(N, SUN_DIR), 0.0);
    float VdotH = max(dot(V, H), 0.0);
    float F_sun = schlick_water(VdotH);

    float spec_core   = ggx_d(NdotH, 0.015) * 0.45;
    float spec_corona = ggx_d(NdotH, 0.045) * 0.075;
    vec3 specular = SUN_COLOR * (spec_core + spec_corona) * (0.25 + 0.75 * F_sun) * smoothstep(-0.02, 0.10, NdotL);

    vec3 linear_col = mix(body_light, reflected, fresnel) + specular;
    vec3 mapped = aces_tonemap(linear_col * 1.10);
    vec3 srgb = pow(max(mapped, vec3(1e-5)), vec3(1.0 / 2.2));

    gl_FragColor = vec4(srgb, edge_alpha);
}
"""

# Depth-only prepass so front cube wires render in front of the water while
# back wires are occluded (and seen refracted through the water).
DEPTH_ONLY_FRAGMENT_SHADER = """#version 100
precision lowp float;
void main() {
    gl_FragColor = vec4(0.0);
}
"""

# Sunlit ceramic pool-tile floor placed below the cube so refraction, lens
# bending, chromatic dispersion, and projected water caustics are clearly visible.
FLOOR_VERTEX_SHADER = """#version 100
precision highp float;

attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;

uniform mat4 Model;
uniform mat4 Projection;

varying highp vec3 v_world_pos;
varying highp vec2 v_uv;

void main() {
    vec4 wp = Model * vec4(position, 1.0);
    v_world_pos = wp.xyz;
    v_uv = texcoord;
    gl_Position = Projection * wp;
}
"""

FLOOR_FRAGMENT_SHADER = """#version 100
precision highp float;

varying highp vec3 v_world_pos;
varying highp vec2 v_uv;

uniform float uTime;
uniform float uWaterOn;

const vec3 SUN_DIR = vec3(0.7201, 0.4533, 0.5253);

// Animated solar caustic web projected through the water onto the tiles
float floor_caustic(vec2 p, float t) {
    float a = sin(p.x * 13.0 + p.y * 7.0 + t * 2.4)
            + sin(p.x * 9.0 - p.y * 15.0 - t * 2.1);
    float b = sin(p.x * 17.0 - p.y * 11.0 + t * 1.8)
            + sin(-p.x * 8.0 - p.y * 16.0 - t * 2.7);
    float ridge1 = 1.0 - clamp(abs(a) * 0.5, 0.0, 1.0);
    float ridge2 = 1.0 - clamp(abs(b) * 0.5, 0.0, 1.0);
    float r = ridge1 * ridge2;
    return r * r;
}

void main() {
    vec2 xz = v_world_pos.xz;
    float edge_dist = max(abs(xz.x), abs(xz.y));

    // 5 tiles per world unit (~0.20 units per tile) for crisp, unmistakable refraction cues
    vec2 tile_coord = xz * 5.0;
    vec2 tile_id = floor(tile_coord);
    vec2 tile_f = fract(tile_coord);

    // Subtle grout lines (slightly softened to prevent harsh moire at distance)
    vec2 d_edge = min(tile_f, 1.0 - tile_f);
    float grout = 1.0 - smoothstep(0.025, 0.065, min(d_edge.x, d_edge.y));

    // Checkerboard of sunlit warm-ivory ceramic & coastal cerulean-slate pool tiles
    float checker = mod(tile_id.x + tile_id.y, 2.0);
    float subtle_var = fract(sin(dot(tile_id, vec2(12.9898, 78.233))) * 43758.5453) * 0.05;

    vec3 light_tile = vec3(0.89, 0.87, 0.82) - vec3(subtle_var);
    vec3 dark_tile  = vec3(0.24, 0.42, 0.54) + vec3(subtle_var * 0.6);
    vec3 grout_col  = vec3(0.18, 0.22, 0.26);

    vec3 col = mix(light_tile, dark_tile, checker);
    col = mix(col, grout_col, grout * 0.85);

    // Architectural stone coping rim around the outer edge of the 4x4 floor platform
    float border = smoothstep(1.86, 1.90, edge_dist);
    vec3 stone_rim = vec3(0.76, 0.74, 0.69);
    col = mix(col, stone_rim, border);

    // Soft ambient shadow directly below the rotating cube
    float under_dist = length(xz);
    float under_ao = 1.0 - 0.18 * (1.0 - smoothstep(0.35, 1.05, under_dist));

    // Sun-projected water shadow & focused dancing caustics on the tiles
    // Project water center (0, -0.18, 0) along -SUN_DIR onto floor y = -0.92
    vec2 proj_center = -SUN_DIR.xz * (0.74 / SUN_DIR.y);
    vec2 rel_proj = (xz - proj_center) / vec2(0.72, 0.66);
    float proj_mask = 1.0 - smoothstep(0.45, 1.05, length(rel_proj));

    if (uWaterOn > 0.5) {
        // Translucent aquatic shadow tinted cool cyan + bright focused solar caustics
        vec3 water_tint = mix(vec3(1.0), vec3(0.74, 0.89, 0.96), proj_mask * 0.75);
        float c = floor_caustic(xz, uTime);
        col *= water_tint;
        col += vec3(0.42, 0.68, 0.78) * c * proj_mask * 0.95;
    } else {
        // Opaque marble cluster shadow when water shader is toggled OFF
        col *= 1.0 - 0.42 * proj_mask;
    }

    // Subtle sunlit directional warmth across the tile platform
    float sun_grad = 0.92 + 0.10 * clamp(dot(normalize(xz + vec2(1e-4)), SUN_DIR.xz), -1.0, 1.0);
    col *= under_ao * sun_grad;

    gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
"""


FLOOR_CENTER = Vec3(0.0, -0.92, 0.0)
FLOOR_SIZE = Vec2(2.0, 2.0)  # macroquad draw_plane takes half-extents -> 4x4 world units


def create_floor_material() -> Material:
    return Material(
        FLOOR_VERTEX_SHADER,
        FLOOR_FRAGMENT_SHADER,
        "refraction_floor",
        uniform_descriptions=[
            UniformDesc.Float1("uTime"),
            UniformDesc.Float1("uWaterOn"),
        ],
        pipeline_params=PipelineParams(
            depth_test=Comparison.LessOrEqual,
            depth_write=True,
        ),
    )


def draw_floor(floor_mat: Material, elapsed: float, water_on: bool):
    floor_mat.set_uniform("uTime", UniformType.Float1([elapsed]))
    floor_mat.set_uniform("uWaterOn", UniformType.Float1([1.0 if water_on else 0.0]))
    floor_mat.start_using()
    draw_plane(FLOOR_CENTER, FLOOR_SIZE, Color.WHITE)
    use_default_material()


class WaterRenderer:
    def __init__(self, hdr: Texture2D, sphere_radius: float, floor_mat: Material, expand: float = 1.95):
        self.hdr = hdr
        self.radius = sphere_radius
        self.floor_mat = floor_mat
        self.expand = expand
        self._size = (0, 0)

        self.mat_depth = Material(
            DEPTH_VERTEX_SHADER, DEPTH_FRAGMENT_SHADER, "water_depth",
            uniform_descriptions=[
                UniformDesc.Float1("uRadius"),
                UniformDesc.Float1("uExpand"),
                UniformDesc.Float1("uTime"),
                UniformDesc.Float3("uCamPos"),
                UniformDesc.Float3("uCamForward"),
                UniformDesc.Float1("uZRange"),
            ],
            # SphereMesh triangles are wound clockwise when viewed from outside.
            pipeline_params=PipelineParams(
                depth_test=Comparison.LessOrEqual,
                depth_write=True,
                cull_face=CullFace.Back,
                front_face_order=FrontFaceOrder.Clockwise,
            ),
        )
        self.mat_depth.set_uniform("uRadius", UniformType.Float1([sphere_radius]))
        self.mat_depth.set_uniform("uExpand", UniformType.Float1([expand]))
        self.mat_depth.set_uniform("uZRange", UniformType.Float1([Z_RANGE]))

        self.mat_thick = Material(
            THICKNESS_VERTEX_SHADER, THICKNESS_FRAGMENT_SHADER, "water_thickness",
            uniform_descriptions=[
                UniformDesc.Float1("uRadius"),
                UniformDesc.Float1("uExpand"),
                UniformDesc.Float3("uCamPos"),
            ],
            pipeline_params=PipelineParams(
                depth_test=Comparison.Always,
                depth_write=False,
                cull_face=CullFace.Back,
                front_face_order=FrontFaceOrder.Clockwise,
                color_blend=BlendState(Equation.Add, BlendFactor.One(), BlendFactor.One()),
            ),
        )
        self.mat_thick.set_uniform("uRadius", UniformType.Float1([sphere_radius]))
        self.mat_thick.set_uniform("uExpand", UniformType.Float1([expand * 1.05]))

        self.mat_blur = Material(
            FULLSCREEN_VERTEX_SHADER, BILATERAL_FRAGMENT_SHADER, "water_bilateral",
            uniform_descriptions=[
                UniformDesc.Float2("uStep"),
                UniformDesc.Float1("uZRange"),
                UniformDesc.Float1("uDepthFalloff"),
            ],
            pipeline_params=PipelineParams(),
        )
        self.mat_blur.set_uniform("uZRange", UniformType.Float1([Z_RANGE]))
        self.mat_blur.set_uniform("uDepthFalloff", UniformType.Float1([0.28]))

        self.mat_thick_blur = Material(
            FULLSCREEN_VERTEX_SHADER, THICK_BLUR_FRAGMENT_SHADER, "water_thick_blur",
            uniform_descriptions=[UniformDesc.Float2("uStep")],
            pipeline_params=PipelineParams(),
        )

        alpha_blend = BlendState(
            Equation.Add,
            BlendFactor.Value(BlendValue.SourceAlpha),
            BlendFactor.OneMinusValue(BlendValue.SourceAlpha),
        )
        self.mat_composite = Material(
            FULLSCREEN_VERTEX_SHADER, WATER_COMPOSITE_FRAGMENT_SHADER, "water_composite",
            uniform_descriptions=[
                UniformDesc.Float2("uDepthSize"),
                UniformDesc.Float2("uTexelSize"),
                UniformDesc.Float1("uZRange"),
                UniformDesc.Float1("uTime"),
                UniformDesc.Float3("uCamPos"),
                UniformDesc.Float3("uCamForward"),
                UniformDesc.Float3("uCamRight"),
                UniformDesc.Float3("uCamUp"),
                UniformDesc.Float1("uTanHalfFovy"),
                UniformDesc.Float1("uAspect"),
            ],
            textures=["uThickness", "uBackground", "uEnv"],
            pipeline_params=PipelineParams(color_blend=alpha_blend),
        )
        self.mat_composite.set_uniform("uZRange", UniformType.Float1([Z_RANGE]))
        self.mat_composite.set_texture("uEnv", hdr)

        self.mat_depth_only = Material(
            DEPTH_VERTEX_SHADER, DEPTH_ONLY_FRAGMENT_SHADER, "water_depth_only",
            uniform_descriptions=[
                UniformDesc.Float1("uRadius"),
                UniformDesc.Float1("uExpand"),
                UniformDesc.Float1("uTime"),
                UniformDesc.Float3("uCamPos"),
                UniformDesc.Float3("uCamForward"),
            ],
            pipeline_params=PipelineParams(
                depth_test=Comparison.LessOrEqual,
                depth_write=True,
                color_write=(False, False, False, False),
                cull_face=CullFace.Back,
                front_face_order=FrontFaceOrder.Clockwise,
            ),
        )
        self.mat_depth_only.set_uniform("uRadius", UniformType.Float1([sphere_radius]))
        self.mat_depth_only.set_uniform("uExpand", UniformType.Float1([expand * 0.72]))

    def _ensure_targets(self, w: int, h: int):
        w = max(64, int(w))
        h = max(64, int(h))
        if (w, h) == self._size:
            return
        self._size = (w, h)

        bg_scale = min(1.0, 960.0 / w)
        bw = max(64, int(round(w * bg_scale)))
        bh = max(64, int(round(h * bg_scale)))

        depth_scale = min(1.0, 768.0 / w)
        rw = max(64, int(round(w * depth_scale)))
        rh = max(64, int(round(h * depth_scale)))

        tw = max(32, rw // 2)
        th = max(32, rh // 2)

        self.rw, self.rh = rw, rh
        self.tw, self.th = tw, th

        self.rt_bg = render_target(bw, bh, RenderTargetParams(sample_count=1, depth=True))
        self.rt_depth = render_target(rw, rh, RenderTargetParams(sample_count=1, depth=True))
        self.rt_blur_a = render_target(rw, rh, RenderTargetParams(sample_count=1, depth=False))
        self.rt_blur_b = render_target(rw, rh, RenderTargetParams(sample_count=1, depth=False))
        self.rt_thick = render_target(tw, th, RenderTargetParams(sample_count=1, depth=False))
        self.rt_thick_a = render_target(tw, th, RenderTargetParams(sample_count=1, depth=False))
        self.rt_thick_b = render_target(tw, th, RenderTargetParams(sample_count=1, depth=False))

        # Nearest filtering keeps packed 24-bit depth values exact during unpack
        self.rt_depth_tex = self.rt_depth.texture
        self.rt_depth_tex.set_filter(FilterMode.Nearest)
        self.rt_blur_a_tex = self.rt_blur_a.texture
        self.rt_blur_a_tex.set_filter(FilterMode.Nearest)
        self.rt_blur_b_tex = self.rt_blur_b.texture
        self.rt_blur_b_tex.set_filter(FilterMode.Nearest)

        self.rt_bg_tex = self.rt_bg.texture
        self.rt_bg_tex.set_filter(FilterMode.Linear)
        self.rt_thick_tex = self.rt_thick.texture
        self.rt_thick_tex.set_filter(FilterMode.Linear)
        self.rt_thick_a_tex = self.rt_thick_a.texture
        self.rt_thick_a_tex.set_filter(FilterMode.Linear)
        self.rt_thick_b_tex = self.rt_thick_b.texture
        self.rt_thick_b_tex.set_filter(FilterMode.Linear)

        self.cam2d_blur_a = Camera2D(render_target=self.rt_blur_a)
        self.cam2d_blur_b = Camera2D(render_target=self.rt_blur_b)
        self.cam2d_thick_a = Camera2D(render_target=self.rt_thick_a)
        self.cam2d_thick_b = Camera2D(render_target=self.rt_thick_b)

        self.mat_composite.set_uniform("uDepthSize", UniformType.Float2([float(rw), float(rh)]))
        self.mat_composite.set_uniform("uTexelSize", UniformType.Float2([1.0 / rw, 1.0 / rh]))
        self.mat_composite.set_texture("uThickness", self.rt_thick_b_tex)
        self.mat_composite.set_texture("uBackground", self.rt_bg_tex)

    def render(self, cam3d: Camera3D, angle: float, elapsed: float):
        sw = screen_width()
        sh = screen_height()
        self._ensure_targets(int(sw), int(sh))

        pos = cam3d.position
        tgt = cam3d.target
        up = cam3d.up
        fovy = cam3d.fovy
        aspect = cam3d.aspect if cam3d.aspect is not None else (sw / max(sh, 1.0))

        fwd = (tgt - pos).normalize()
        right = fwd.cross(up).normalize()
        true_up = right.cross(fwd).normalize()

        cam_bg = Camera3D(position=pos, target=tgt, aspect=aspect, up=up, fovy=fovy,
                          z_near=cam3d.z_near, z_far=cam3d.z_far, render_target=self.rt_bg)
        cam_depth = Camera3D(position=pos, target=tgt, aspect=aspect, up=up, fovy=fovy,
                             z_near=cam3d.z_near, z_far=cam3d.z_far, render_target=self.rt_depth)
        cam_thick = Camera3D(position=pos, target=tgt, aspect=aspect, up=up, fovy=fovy,
                             z_near=cam3d.z_near, z_far=cam3d.z_far, render_target=self.rt_thick)

        # Pass 0: Render background scene (skybox + grid + tiled floor + cube wires) for refraction
        Camera3D.set_camera(cam_bg)
        clear_background(Color.BLACK)
        draw_skybox(self.hdr)
        draw_grid(100, 1, Color.BLUE_VIOLET, Color.YELLOW_GREEN, Vec3(0, -1, 0))
        draw_floor(self.floor_mat, elapsed, True)
        draw_cube_wires(rotation=Vec3(angle, 0, 0))

        # Pass 1a: Fluid view-space depth (vertex-expanded overlapping spheres)
        Camera3D.set_camera(cam_depth)
        clear_background(Color(0, 0, 0, 0))
        self.mat_depth.set_uniform("uTime", UniformType.Float1([elapsed]))
        self.mat_depth.set_uniform("uCamPos", UniformType.Float3([pos.x, pos.y, pos.z]))
        self.mat_depth.set_uniform("uCamForward", UniformType.Float3([fwd.x, fwd.y, fwd.z]))
        self.mat_depth.start_using()
        draw_all_objects()
        use_default_material()

        # Pass 1b: Additive volumetric metaball thickness field
        Camera3D.set_camera(cam_thick)
        clear_background(Color(0, 0, 0, 0))
        self.mat_thick.set_uniform("uCamPos", UniformType.Float3([pos.x, pos.y, pos.z]))
        self.mat_thick.start_using()
        draw_all_objects()
        use_default_material()

        # Pass 2a: Smooth the thickness metaball field (H + V)
        Camera2D.set_camera(self.cam2d_thick_a)
        clear_background(Color(0, 0, 0, 0))
        self.mat_thick_blur.set_uniform("uStep", UniformType.Float2([1.0 / self.tw, 0.0]))
        self.mat_thick_blur.start_using()
        draw_texture(self.rt_thick_tex, 0, 0, Color.WHITE)
        use_default_material()

        Camera2D.set_camera(self.cam2d_thick_b)
        clear_background(Color(0, 0, 0, 0))
        self.mat_thick_blur.set_uniform("uStep", UniformType.Float2([0.0, 1.0 / self.th]))
        self.mat_thick_blur.start_using()
        draw_texture(self.rt_thick_a_tex, 0, 0, Color.WHITE)
        use_default_material()

        # Pass 2b: Multi-scale separable bilateral depth smoothing (strides 4 -> 2 -> 1)
        for idx, stride in enumerate((4.0, 2.0, 1.0)):
            src_x = self.rt_depth_tex if idx == 0 else self.rt_blur_b_tex
            Camera2D.set_camera(self.cam2d_blur_a)
            clear_background(Color(0, 0, 0, 0))
            self.mat_blur.set_uniform("uStep", UniformType.Float2([stride / self.rw, 0.0]))
            self.mat_blur.start_using()
            draw_texture(src_x, 0, 0, Color.WHITE)
            use_default_material()

            Camera2D.set_camera(self.cam2d_blur_b)
            clear_background(Color(0, 0, 0, 0))
            self.mat_blur.set_uniform("uStep", UniformType.Float2([0.0, stride / self.rh]))
            self.mat_blur.start_using()
            draw_texture(self.rt_blur_a_tex, 0, 0, Color.WHITE)
            use_default_material()

        # Pass 3: Main screen — draw skybox + grid + floor, depth-mask fluid, composite water, then front wires
        Camera3D.set_camera(cam3d)
        draw_skybox(self.hdr)
        draw_grid(100, 1, Color.BLUE_VIOLET, Color.YELLOW_GREEN, Vec3(0, -1, 0))
        draw_floor(self.floor_mat, elapsed, True)

        self.mat_depth_only.set_uniform("uTime", UniformType.Float1([elapsed]))
        self.mat_depth_only.set_uniform("uCamPos", UniformType.Float3([pos.x, pos.y, pos.z]))
        self.mat_depth_only.set_uniform("uCamForward", UniformType.Float3([fwd.x, fwd.y, fwd.z]))
        self.mat_depth_only.start_using()
        draw_all_objects()
        use_default_material()

        set_default_camera()
        self.mat_composite.set_uniform("uTime", UniformType.Float1([elapsed]))
        self.mat_composite.set_uniform("uCamPos", UniformType.Float3([pos.x, pos.y, pos.z]))
        self.mat_composite.set_uniform("uCamForward", UniformType.Float3([fwd.x, fwd.y, fwd.z]))
        self.mat_composite.set_uniform("uCamRight", UniformType.Float3([right.x, right.y, right.z]))
        self.mat_composite.set_uniform("uCamUp", UniformType.Float3([true_up.x, true_up.y, true_up.z]))
        self.mat_composite.set_uniform("uTanHalfFovy", UniformType.Float1([math.tan(fovy * 0.5)]))
        self.mat_composite.set_uniform("uAspect", UniformType.Float1([aspect]))
        self.mat_composite.start_using()
        draw_texture(self.rt_blur_b_tex, 0, 0, Color.WHITE)
        use_default_material()

        Camera3D.set_camera(cam3d)
        draw_cube_wires(rotation=Vec3(angle, 0, 0))


def launch():
    import random

    activate_engine(Config("marbles", window_width=800*2, window_height=600*2, swap_interval=0))

    hdr_raw: Image = examples.loading_screen_future(
        lambda a: download_file_future(a),
        ["https://raw.githubusercontent.com/Ludwig-000/pyroquad/main/tests/sundowner_overlook_hdr.png"],
        "Grabbing HDR",
        show_rotating_square=True
    )[0].to_Image()
    hdr_raw.flip_vertical()
    hdr = hdr_raw.to_texture()

    cam = examples.PlayerCamera(position=Vec3.splat(3), target=Vec3.ZERO)
    WALL = 0.2
    OUTER = 1.0 + 2 * WALL
    I = 1.0 / 2  # inner half extent
    O = OUTER / 2   # outer half extent

    wall_layout = [
        (-O, -O, -O,  O, -I,  O),  # bottom
        (-O,  I, -O,  O,  O,  O),  # top
        (-O, -O, -O, -I,  O,  O),  # left
        ( I, -O, -O,  O,  O,  O),  # right
        (-O, -O, -O,  O,  O, -I),  # back
        (-O, -O,  I,  O,  O,  O),  # front
    ]
    walls = [Cube.from_xyz(*corners, collider_type=Collider.FIXED())
            for corners in wall_layout]

    for wall in walls:
        wall.set_draw_each_frame(False)

    SPHERE_SIZE = 0.07
    SPHERE_COUNT = 729
    SPACING = 0.11
    grid = [(i, j, k) for i in range(9) for j in range(9) for k in range(9)]
    spheres = []
    for cell in grid[:SPHERE_COUNT]:
        p = Vec3(*((n - 4) * SPACING + random.uniform(-0.004, 0.004) for n in cell))
        spheres.append(Sphere(p, scale=Vec3.splat(SPHERE_SIZE), color=Color.BLUE,
                            collider_type=Collider.DYNAMIC()))

    floor_mat = create_floor_material()
    water = WaterRenderer(hdr, SPHERE_SIZE * 0.5, floor_mat)
    use_water_shader = True

    angle = 0.0
    elapsed = 0.0
    while True:
        keys_pressed = get_keys_pressed()
        if KeyCode.Escape in keys_pressed:
            break
        if KeyCode.Space in keys_pressed:
            use_water_shader = not use_water_shader

        cam.update()

        dt = get_delta_time()
        angle += dt
        elapsed += dt
        for wall in walls:
            wall.rotate_around(Vec3.ZERO, Vec3(dt, 0, 0))

        if use_water_shader:
            water.render(cam.cam, angle, elapsed)
        else:
            draw_skybox(hdr)
            draw_cube_wires(rotation=Vec3(angle, 0, 0))
            draw_grid(100, 1, Color.BLUE_VIOLET, Color.YELLOW_GREEN, Vec3(0, -1, 0))
            draw_floor(floor_mat, elapsed, False)
            draw_all_objects()

        set_default_camera()
        fps_text = f"FPS: {get_fps()}"
        draw_text(fps_text, 20, 38, Color.BLACK, 34)
        draw_text(fps_text, 18, 36, Color.WHITE, 34)

        shader_state = "ON" if use_water_shader else "OFF"
        hud = f"Water shader: {shader_state} (SPACE to toggle)\nWASD to move\nMouse to look around\nESC to quit"
        draw_multiline_text(hud, 20, 74, 24, Color.BLACK)
        draw_multiline_text(hud, 18, 72, 24, Color.WHITE)
        next_frame(dt)


if __name__ == "__main__":
    launch()
