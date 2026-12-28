// What the photo studio's own settings do to the picture (src/draw.rs): moods, a second blur, what light does to a film, wheels that turn.
//
//   dxc -T vs_6_0 -E corner studio.hlsl
//   dxc -T ps_6_0 -E texel studio.hlsl
//   dxc -T ps_6_0 -E small studio.hlsl
//   dxc -T ps_6_0 -E soft studio.hlsl
//   dxc -T ps_6_0 -E near_streak studio.hlsl
//   dxc -T ps_6_0 -E streak studio.hlsl
//   dxc -T ps_6_0 -E nearness studio.hlsl
//   dxc -T ps_6_0 -E closed studio.hlsl
//   dxc -T ps_6_0 -E marked studio.hlsl
//   dxc -T ps_6_0 -E unmixed studio.hlsl
//   dxc -T ps_6_0 -E nearest studio.hlsl
//   dxc -T ps_6_0 -E comes_by studio.hlsl
//   dxc -T ps_6_0 -E passed studio.hlsl
cbuffer C : register(b0) {
    uint what;
    // On a screen in HDR (PQ, BT.2020): how bright white is (nits). Nought: the screen is none.
    float white;
    float2 size;
};
// What the player set (src/photo_menu.rs), and where the wheels are (src/turning.rs).
cbuffer L : register(b1) {
    uint wheels, mood, mono, tones;
    uint streak_colour, leak, bokeh, blur;
    float bars, tape, spin, mood_strength;
    float clarity, vibrance, fade, halo;
    float blur_strength, level, tones_strength, streaks;
    // (How much brighter the car is: one, as it is.)
    float leak_strength, brighter;
    float2 depth_size;
    // Of the camera: its projection, two for the sides and two for the depth.
    float4 view;
    // What is up for the car, as the camera has it. The last of this and of the last of `axes`: how far off its place the depth is, in its texels.
    float4 up;
    // Each wheel, as the camera has it: its middle and how far it reaches; its axle and how wide it is.
    struct { float4 middle, axle; } wheel[4];
    // The world that goes past the car: how far the car goes while the picture is taken; the middle of the room it takes; its right, its front and its
    // roof, one at its ends, and how much of that is the car without what may be on it; what is up from the road, and how high the car begins.
    float4 past, body, to_side, to_front, to_roof, road;
    // The world's three axes as the camera has them. The first's last: whether it is known what the car mirrors.
    float4 axes[3];
};
SamplerState stretch : register(s0);

// The scene; it smaller, that one blurred, its bright light, its lights drawn out a little and all the way; and how far away everything is.
Texture2D<float4> scene : register(t0);
Texture2D<float4> little : register(t1);
Texture2D<float4> lens : register(t2);
Texture2D<float4> glow : register(t3);
Texture2D<float4> little_drawn : register(t4);
Texture2D<float4> drawn : register(t5);
Texture2D<float> depths : register(t6);
// For the world that goes past: how near everything is; the nearest around; the nearest that comes by here; the scene as it then is, in light.
Texture2D<float> nears : register(t7);
Texture2D<float> tiles : register(t8);
Texture2D<float> coming : register(t9);
Texture2D<float4> gone_by : register(t10);
// How near everything is before it is marked: as the depth has it, and without small holes.
Texture2D<float> each_near : register(t11);
Texture2D<float> whole : register(t12);
// The car with what it mirrors drawn out (the first of `axes` says if it is there), where that is known.
Texture2D<float4> with_mirrors : register(t13);
// What Ray Reconstruction knows of the scene: which way it faces (in the world) and how rough it is; how much of the light it mirrors; the colour it
// has without; how far what it mirrors is from there (far: the sky; nought: not known).
Texture2D<float4> faces : register(t14);
Texture2D<float4> shine : register(t15);
Texture2D<float4> paint : register(t16);
Texture2D<float> mirrored : register(t17);
// The depth with the glass that is before the rest, if it is known (the second of `axes`).
Texture2D<float> glasses : register(t18);
// The scene as the depth has it, without the colour of the car, or of what is nearer, right beside each place (`unmixed`).
Texture2D<float4> by_itself : register(t19);

// The scene is read as light already (a view that decodes it); there are smaller pictures; the world goes past.
static const uint LINEAR = 1, LOOK_AROUND = 2, GOES_PAST = 4;
// The scene as it goes past is made in parts, each with other times in it, that are laid over each other (src/draw.rs); and the how manieth this is.
static const uint IN_PARTS = 8, PART = 8;

float4 corner(uint i : SV_VertexID) : SV_Position {
    return float4(float2(i & 1, i >> 1) * 4.0 - 1.0, 0.0, 1.0);
}

float3 srgb_to_linear(float3 v) {
    v = saturate(v);
    return lerp(v / 12.92, pow((v + 0.055) / 1.055, 2.4), step(0.04045, v));
}

float3 linear_to_srgb(float3 v) {
    v = saturate(v);
    return lerp(v * 12.92, 1.055 * pow(max(v, 1e-8), 1.0 / 2.4) - 0.055, step(0.0031308, v));
}

float3 pq_to_nits(float3 e) {
    float3 p = pow(saturate(e), 1.0 / 78.84375);
    return 10000.0 * pow(max(p - 0.8359375, 0.0) / max(18.8515625 - 18.6875 * p, 1e-6), 1.0 / 0.1593017578125);
}

float3 pq(float3 nits) {
    float3 p = pow(saturate(nits / 10000.0), 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}

// ---- The photo studio: moods, a second blur, and what light does to a film ----

// Light, white at one; brighter things are above it on a screen in HDR.
float3 light_of(float3 c) {
    if (white > 0.0)
        return pq_to_nits(c) / white;
    return (what & LINEAR) ? max(c, 0.0) : srgb_to_linear(c);
}

// The scene's light, as the world goes past if it does.
float3 scene_at(float2 uv) {
    if (what & GOES_PAST)
        return gone_by.SampleLevel(stretch, uv, 0.0).rgb;
    return light_of(scene.SampleLevel(stretch, uv, 0.0).rgb);
}

float3 shown_as(float3 l) {
    if (white > 0.0)
        return pq(l * white);
    return linear_to_srgb(l);
}

float brightness(float3 c) {
    return dot(c, white > 0.0 ? float3(0.2627, 0.6780, 0.0593) : float3(0.2126, 0.7152, 0.0722));
}

// As the eye has it: about even steps from black to white.
float3 seen(float3 l) {
    return pow(max(l, 0.0), 1.0 / 2.2);
}

// The i-th of `many` places that fill a disc of radius one evenly.
float2 spread(uint i, uint many) {
    float2 turn;
    sincos(2.39996323 * i, turn.y, turn.x);
    return sqrt((i + 0.5) / many) * turn;
}

// How far a point spreads at `uv`, in texels of the window.
float out_of_focus(float2 uv) {
    float most = 0.03 * size.y * blur_strength;
    if (blur == 1)
        return most * smoothstep(0.07, 0.40, abs(uv.y - level));
    if (blur == 2)
        return most * smoothstep(0.35, 0.95, length(uv - 0.5) * 1.41421356);
    return 0.0;
}

float2 little_size() {
    return ceil(size / 4.0);
}

// The scene a quarter as wide and as high, in light.
float4 small(float4 at : SV_Position) : SV_Target {
    float2 uv = at.xy / little_size();
    float3 sum = 0.0;
    for (uint i = 0; i < 4; i++)
        sum += scene_at(uv + (float2(i & 1, i >> 1) * 2.0 - 1.0) / size);
    return float4(min(sum / 4.0, 40.0), 1.0);
}

// How far the opening of a lens reaches at `turn`, one at most: round, of six or eight blades, a star. (A light is seen on the other side of where
// it is looked for: what is said here is upside down.)
float opening(float2 turn) {
    if (bokeh == 0 || bokeh == 4)
        return 1.0;
    float angle = atan2(turn.y, turn.x) + 3.14159265;
    if (bokeh <= 2) {
        float blade = 6.2831853 / (bokeh == 1 ? 6.0 : 8.0);
        return cos(0.5 * blade) / cos(fmod(angle, blade) - 0.5 * blade);
    }
    // (A star's first point is up.)
    float part = abs(fmod(angle + 0.5 * 3.14159265, 1.25663706) / 1.25663706 - 0.5) * 2.0;
    return lerp(0.42, 1.0, part * part);
}

// Whether the opening is there at all: a heart's shape.
float open_at(float2 to) {
    if (bokeh != 4)
        return 1.0;
    float2 p = to * 1.25 + float2(0.0, 0.23);
    float up = 1.25 * p.y - sqrt(abs(p.x));
    return p.x * p.x + up * up < 1.0 ? 1.0 : 0.0;
}

struct Soft {
    // The second blur.
    float4 lens : SV_Target0;
    // Bright light around where it is; and how bright it is here and near here, as the eye has it.
    float4 glow : SV_Target1;
};

Soft soft(float4 at : SV_Position) {
    float2 uv = at.xy / little_size();
    float2 blurs = out_of_focus(uv) / size;
    float2 wide = 0.03 * size.y / size;
    float4 disc = 0.0, light = 0.0;
    float2 around = 0.0;
    // (A shape takes more of them than a disc to be seen, and lights that stand out.)
    uint many = bokeh ? 192 : 64, i;
    float stands_out = bokeh ? 24.0 : 0.0;
    if (any(blurs > 0.0)) {
        for (i = 0; i < many; i++) {
            float2 to = spread(i, many);
            float reach = opening(normalize(to));
            // (Bright points show the opening, as behind a lens.)
            float3 c = little.SampleLevel(stretch, uv + to * reach * blurs, 0.0).rgb;
            float bright = brightness(c), high = smoothstep(0.55, 1.0, bright);
            disc += float4(c, 1.0) * (1.0 + 0.5 * min(bright, 4.0) + stands_out * high * high) * reach * reach * open_at(to);
        }
    } else {
        disc = float4(little.SampleLevel(stretch, uv, 0.0).rgb, 1.0);
    }
    for (i = 0; i < 64; i++) {
        float2 to = spread(i, 64);
        float3 c = little.SampleLevel(stretch, uv + to * wide, 0.0).rgb;
        float out2 = dot(to, to);
        light += float4(min(c, 8.0) * smoothstep(0.55, 1.2, brightness(c)), 1.0) * exp(-3.0 * out2);
        around += float2(brightness(seen(c)), 1.0) * exp(-6.0 * out2);
    }
    Soft s;
    s.lens = float4(disc.rgb / disc.a, 1.0);
    s.glow = float4(light.rgb / light.a, around.x / around.y);
    return s;
}

// ---- A light drawn out to both sides, as wide lenses for films do ----

static const int NEAR = 16;

float3 shines(float2 uv) {
    float3 c = min(little.SampleLevel(stretch, uv, 0.0).rgb, 6.0);
    return c * smoothstep(0.60, 1.05, brightness(c));
}

// Lights that are not high: a sky draws nothing out. Those of the next few places to the side together.
float4 near_streak(float4 at : SV_Position) : SV_Target {
    float2 step = 1.0 / little_size();
    float3 sum = 0.0;
    for (int i = 0; i < NEAR; i++) {
        float2 uv = (at.xy + float2(i - NEAR / 2 + 0.5, 0.0)) * step;
        float3 beside = max(shines(uv + float2(0.0, 0.045)), shines(uv - float2(0.0, 0.045)));
        sum += max(shines(uv) - 1.2 * beside, 0.0);
    }
    return float4(sum / NEAR, 1.0);
}

float4 streak(float4 at : SV_Position) : SV_Target {
    float2 step = 1.0 / little_size();
    float3 sum = 0.0;
    // (To a third of the picture's width on either side.)
    int most = int(0.33 / (NEAR * step.x)) + 1;
    for (int i = -most; i <= most; i++) {
        float x = at.x + i * NEAR;
        if (x > 0.0 && x * step.x < 1.0)
            sum += little_drawn.SampleLevel(stretch, float2(x, at.y) * step, 0.0).rgb * exp(-4.5 * abs(i) / most);
    }
    // (As much for a window of any size.)
    return float4(sum * 1.5 * 480.0 / little_size().x, 1.0);
}

struct Mood {
    // What is added in the dark and in the light; what all is multiplied by.
    float3 shadows, lights, gain;
    float saturation, contrast, lift;
};

// In the order of the menu's names.
static const Mood MOODS[8] = {
    { { 0.0, 0.0, 0.0 }, { 0.0, 0.0, 0.0 }, { 1.0, 1.0, 1.0 }, 1.0, 0.0, 0.0 },
    // Teal and orange.
    { { -0.035, 0.012, 0.040 }, { 0.050, 0.012, -0.045 }, { 1.0, 1.0, 1.0 }, 1.10, 0.25, 0.0 },
    // Evening gold.
    { { 0.014, 0.0, -0.014 }, { 0.055, 0.020, -0.060 }, { 1.05, 1.0, 0.88 }, 1.08, 0.12, 0.010 },
    // Blue night.
    { { -0.010, 0.0, 0.032 }, { -0.020, 0.0, 0.030 }, { 0.60, 0.75, 1.0 }, 0.65, 0.18, 0.0 },
    // Neon.
    { { 0.030, -0.030, 0.065 }, { 0.030, -0.015, 0.045 }, { 1.0, 0.98, 1.03 }, 1.30, 0.30, 0.0 },
    // Cold film.
    { { -0.010, 0.008, 0.022 }, { -0.018, 0.004, 0.012 }, { 0.97, 1.0, 1.03 }, 0.85, 0.10, 0.030 },
    // Warm film.
    { { 0.018, 0.006, -0.008 }, { 0.030, 0.012, -0.032 }, { 1.03, 1.0, 0.95 }, 0.92, 0.12, 0.030 },
    // Black and white, with weight.
    { { 0.0, 0.0, 0.0 }, { 0.0, 0.0, 0.0 }, { 1.0, 1.0, 1.0 }, 0.0, 0.45, 0.0 },
};

float3 lifted(float3 v, float by) {
    float3 dark = 1.0 - saturate(v);
    return v + by * dark * dark;
}

float3 in_mood(float3 v) {
    Mood m = MOODS[min(mood, 7)];
    v *= m.gain;
    v = max(lerp(brightness(v).xxx, v, m.saturation), 0.0);
    // (What is brighter than white keeps its light.)
    float3 s = saturate(v);
    v += (s * s * (3.0 - 2.0 * s) - s) * m.contrast;
    float y = saturate(brightness(v));
    v += m.shadows * (1.0 - y) * (1.0 - y) * smoothstep(0.0, 0.08, y);
    v += m.lights * y * y * (1.0 - 0.6 * smoothstep(0.85, 1.0, y));
    return lifted(max(v, 0.0), m.lift);
}

// How much of each colour black and white is made of: plain, and behind a red, orange, yellow, green or blue glass.
static const float3 GLASSES[7] = {
    { 0.30, 0.59, 0.11 }, { 0.30, 0.59, 0.11 }, { 0.78, 0.18, 0.04 }, { 0.58, 0.36, 0.06 }, { 0.42, 0.50, 0.08 }, { 0.14, 0.76, 0.10 }, { 0.10, 0.20, 0.70 },
};

// What is added in the dark, and in the light: blue and gold, green and rose, violet and orange, sepia, cyan and red.
static const float3 TONES[6][2] = {
    { { 0.0, 0.0, 0.0 }, { 0.0, 0.0, 0.0 } },
    { { -0.040, 0.000, 0.085 }, { 0.070, 0.030, -0.080 } },
    { { -0.035, 0.050, 0.005 }, { 0.075, -0.030, 0.030 } },
    { { 0.040, -0.030, 0.085 }, { 0.090, 0.015, -0.085 } },
    { { 0.055, 0.015, -0.030 }, { 0.060, 0.015, -0.075 } },
    { { -0.055, 0.035, 0.050 }, { 0.095, -0.030, -0.045 } },
};

float3 toned(float3 v) {
    float y = saturate(brightness(v));
    v += tones_strength * TONES[min(tones, 5)][0] * (1.0 - y) * smoothstep(0.0, 0.12, y);
    v += tones_strength * TONES[min(tones, 5)][1] * y * (1.0 - 0.7 * smoothstep(0.85, 1.0, y));
    return max(v, 0.0);
}

float chance(float2 p) {
    return frac(sin(dot(p, float2(12.9898, 78.233))) * 43758.5453);
}

// Light that came to the film past the lens: from the left, the right, above, or two corners.
float3 leaked(float2 uv) {
    float2 p = uv;
    if (leak == 2)
        p.x = 1.0 - p.x;
    if (leak == 3)
        p = float2(uv.y * 0.8, uv.x);
    float in_from = p.x;
    if (leak == 4)
        in_from = min(length(uv * float2(1.0, 0.8)), length((1.0 - uv) * float2(1.0, 0.8))) * 0.75;
    // Its edge goes in and out.
    float wave = 0.06 * sin(5.0 * p.y + 0.8) + 0.035 * sin(11.0 * p.y + 2.1) + 0.02 * sin(23.0 * p.y);
    float x = in_from / (0.42 + wave);
    float3 light = float3(1.0, 0.16, 0.05) * exp(-3.2 * x * x) + float3(1.0, 0.52, 0.10) * exp(-9.0 * x * x) + float3(0.7, 0.62, 0.38) * exp(-40.0 * x * x);
    return light * (0.75 + 0.25 * sin(3.0 * p.y + 1.0));
}

// ---- Wheels that turn ----

// Where what is seen at `uv` lies, as the camera has it: to the right, up, and behind it. `texel`: the one of the depth's to go by.
float3 placed(float2 uv, float2 texel) {
    float d = depths.Load(int3(clamp(texel, 0.0, depth_size - 1.0), 0));
    float away = view.w / max(view.z + d, 1e-9);
    return float3((2.0 * uv.x - 1.0) * away / view.x, (1.0 - 2.0 * uv.y) * away / view.y, -away);
}

// Which texel of the depth has what the picture shows at `uv`. (An upscaler wants each of them a little off its place, and otherwise each frame.)
float2 in_texels(float2 uv) {
    return uv * depth_size + float2(up.w, axes[2].w);
}

float2 shown_at(float3 p) {
    float2 to = p.xy * view.xy / max(-p.z, 1e-3);
    return float2(0.5 + 0.5 * to.x, 0.5 - 0.5 * to.y);
}

// Past its reach a tyre has its blocks. (Above its middle a wing can be as near as that, which the whole car rests on.)
static const float BLOCKS = 1.08, TREAD = 1.005, TREAD_WITH_BLOCKS = 1.03;

// A wheel as it is seen: its axle comes towards the camera.
struct Wheel {
    float3 middle, axle;
    // The road: how far down it is, and how much lower its drum may still be seen.
    float reach, half_wide, road, below;
    // How far out from its axle something above its middle may be and still be it. And below it, where its blocks are.
    float high, blocks;
};

Wheel wheel_of(uint i) {
    Wheel w = { wheel[i].middle.xyz, wheel[i].axle.xyz, wheel[i].middle.w, 0.5 * wheel[i].axle.w / wheel[i].middle.w, 0.96, 0.0, TREAD, BLOCKS };
    if (dot(w.axle, w.middle) > 0.0)
        w.axle = -w.axle;
    return w;
}

// Where `p` is in a wheel, in its reaches: how far along the axle, how far out from it, how far down.
float3 in_wheel(float3 p, Wheel w) {
    float3 to = (p - w.middle) / w.reach;
    float along = dot(to, w.axle);
    return float3(along, length(to - along * w.axle), -dot(to, up.xyz));
}

// `at`: from `in_wheel`. `face`: how far along the axle the wheel goes at the most. What is farther along stands before it.
bool is_wheel(float3 at, Wheel w, float face) {
    return at.x <= face && at.x > -(w.half_wide + 0.1) && at.y < lerp(lerp(TREAD_WITH_BLOCKS, w.high, smoothstep(-0.15, -0.02, at.x - w.half_wide)), w.blocks, saturate(3.0 * at.z)) && at.z < w.road;
}

static const uint WHEEL = 0, BEFORE = 1, BEHIND = 2, HIDDEN = 3;

// What this texel of the depth has at `uv`, for the place `q` of the wheel that would be seen there: the wheel; something before it, a wing however
// near; something behind it. Or, for a place on the tread, another part of the wheel.
uint kind_at(float2 uv, float2 texel, Wheel w, float face, float3 q, bool tread) {
    float3 p = placed(uv, texel);
    float3 at = in_wheel(p, w);
    if (is_wheel(at, w, face))
        return tread && (at.y < 0.80 || abs(at.x - in_wheel(q, w).x) > 0.25) ? HIDDEN : WHEEL;
    return at.x > face || q.z < p.z - 0.02 * w.reach ? BEFORE : BEHIND;
}

// How much of what is at `uv` stands before the wheel, by the four texels of the depth around it (that is a smaller picture).
float before_wheel(float2 uv, Wheel w, float face, float3 q, bool tread) {
    float2 at = in_texels(uv) - 0.5;
    float2 part = frac(at);
    float all = 0.0;
    for (uint i = 0; i < 4; i++) {
        float2 which = float2(i & 1, i >> 1);
        float2 much = lerp(1.0 - part, part, which);
        all += much.x * much.y * (kind_at(uv, floor(at) + which, w, face, q, tread) == BEFORE);
    }
    return all;
}

// The same for a place whose colour is to be taken along, and how much of it: next to nothing where something before the wheel is near it, for the
// depth's edges are not the picture's; and then from the middle of its texel.
uint taken_along(inout float2 uv, Wheel w, float face, float3 q, bool tread, out float much) {
    float2 at = floor(in_texels(uv));
    much = 1.0;
    for (uint i = 0; i < 4; i++)
        if (kind_at(uv, at + float2(i & 1, i >> 1) * 2.0 - 1.0, w, face, q, tread) == BEFORE)
            much = 0.01;
    uint is = kind_at(uv, at, w, face, q, tread);
    if (much < 1.0)
        uv += (at + 0.5 - in_texels(uv)) / depth_size;
    return is;
}

float dither(float2 at) {
    return frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715))));
}

// The same, another for each part.
float dither_part(float2 at, float by) {
    return frac(dither(at) + by * (what >> PART));
}

// How far down the road is, by what is seen of it right before the tyre. (It gives way under the car's weight, and the road is not even.)
void find_road(inout Wheel w, float3 down, float3 aside) {
    float least = 9.0;
    for (int i = -2; i <= 2; i++) {
        float2 there = shown_at(w.middle + w.reach * ((w.half_wide + 0.3) * w.axle + down + 0.35 * i * aside));
        if (any(there != saturate(there)))
            continue;
        float3 at = in_wheel(placed(there, in_texels(there)), w);
        // (Blocks stand out farther than the tyre is wide.)
        if (at.x > w.half_wide + 0.2 && at.z > 0.85 && at.z < 1.1)
            least = min(least, at.z);
    }
    // (Blocks stand before the drum: one sees them a little below the road's height on it. The road before them is no part of it by its place.)
    bool known = least < 2.0;
    w.road = known ? least - 0.01 : 0.96;
    w.below = known ? 0.04 : 0.0;
}

// Where the ray of the camera meets a wheel that is one full drum: on its face, else on its tread, else where it comes nearest. (Not by the depth:
// a block of the tyre and the gap beside it, a spoke and the hole beside it have to go the same way, or one still sees which is which.) `deep`: how
// far from the axle the ray stays, in the wheel's reaches.
float3 on_drum(float3 ray, Wheel w, out bool tread, out float deep) {
    float toward = dot(ray, w.axle);
    toward = abs(toward) < 1e-4 ? -1e-4 : toward;
    float3 out_by = ray - dot(ray, w.axle) * w.axle;
    float3 middle = w.middle - dot(w.middle, w.axle) * w.axle;
    // (The camera itself may be beside the tread, between the two faces.)
    float2 ends = (dot(w.middle, w.axle) + w.reach * float2(w.half_wide + 0.08, -w.half_wide)) / toward;
    ends = max(float2(min(ends.x, ends.y), max(ends.x, ends.y)), 0.01);
    float a = max(dot(out_by, out_by), 1e-9), b = dot(out_by, middle);
    float beyond = dot(middle, middle) - w.reach * w.reach;
    float at = ends.x;
    tread = false;
    deep = length(clamp(b / a, ends.x, ends.y) * out_by - middle) / w.reach;
    if (length(at * out_by - middle) > w.reach) {
        float root = b * b - a * beyond;
        at = clamp(root > 0.0 ? (b - sqrt(root)) / a : b / a, ends.x, ends.y);
        tread = at > ends.x;
    }
    return at * ray;
}

// How far along the ray it meets the wheel's plane `along`.
float met(float3 ray, Wheel w, float along) {
    return (dot(w.middle, w.axle) + along * w.reach) / min(dot(ray, w.axle), -1e-4);
}

// What is seen where the wheel would be at this place of it, `turn` (of one) from its highest: as `in_wheel` has it.
float3 seen_around(Wheel w, float along, float out_by, float turn, float3 down, float3 aside) {
    float2 to;
    sincos((turn - 0.5) * 6.2831853, to.y, to.x);
    float2 there = shown_at(w.middle + w.reach * (along * w.axle + out_by * (down * to.x + aside * to.y)));
    return all(there == saturate(there)) ? in_wheel(placed(there, in_texels(there)), w) : 9.0;
}

// How wide the wheel is with its blocks, which can stand out much farther than the engine says it is wide: by what is seen of its lowest part, for a
// wing comes down beside a wheel as far as its middle, and lower. A third of the places have to say so: a block is wider than that.
void find_blocks(inout Wheel w, float3 down, float3 aside) {
    float out_to[16];
    uint k;
    for (k = 0; k < 16; k++) {
        out_to[k] = -9.0;
        float turn = 0.5 + (k < 8 ? -1.0 : 1.0) * (0.035 + 0.014 * (k % 8));
        for (uint i = 0; i < 3; i++) {
            float3 q = seen_around(w, w.half_wide + 0.12 * i, 0.95, turn, down, aside);
            if (is_wheel(q, w, w.half_wide + 0.35) && q.y > 0.82 && q.y < 1.03)
                out_to[k] = max(out_to[k], q.x);
        }
    }
    float most = -9.0;
    for (k = 0; k < 16; k++) {
        uint as_far = 0;
        for (uint i = 0; i < 16; i++)
            as_far += out_to[i] >= out_to[k] - 0.02;
        if (as_far >= 5)
            most = max(most, out_to[k]);
    }
    // How far they stand out from the tread too, where neither the road is nor a wing comes.
    w.high = TREAD;
    float blocks = 0.0;
    for (uint n = 0; n < 12; n++) {
        // (First whether one sees it there at all. If not, it may have any.)
        float far = n ? TREAD + 0.007 * (n - 1.0) : 0.95;
        uint out_there = 0;
        for (k = 0; k < 16; k++) {
            float3 q = seen_around(w, max(most, 0.8 * w.half_wide), far, 0.5 + (k < 8 ? -1.0 : 1.0) * (0.09 + 0.01 * (k % 8)), down, aside);
            out_there += q.y > far - 0.005 && is_wheel(q, w, w.half_wide + 0.3);
        }
        if (out_there >= 4 && n && n < 5)
            w.high = n > 1 ? min(far + 0.01, TREAD_WITH_BLOCKS) : TREAD;
        if (out_there >= (n ? 3 : 4))
            blocks = max(far, TREAD) + 0.01;
        if (!n && blocks == 0.0)
            blocks = BLOCKS;
    }
    // (And a tyre without any ends where it ends: what is beside it there is a wing, and does not turn with it.)
    if (blocks > 0.0)
        w.blocks = min(blocks, BLOCKS);
    // (The drum goes that much farther than the wheel is wide.)
    w.half_wide = max(w.half_wide, most - 0.08);
}

static const float FARTHER_IN = 5.0;

// The car's light, brighter or darker as the player wants it. Brighter, what is white already stays so, and all keeps its colour.
float3 lit(float3 l) {
    float most = max(l.r, max(l.g, l.b)), top = white > 0.0 ? 4.0 : 1.0;
    return brighter <= 1.0 ? l * brighter : most < top ? l * brighter / (1.0 + (brighter - 1.0) * most / top) : l;
}

// The wheel itself: not what goes past before it, which would turn with it.
float3 wheel_at(float2 uv) {
    float3 l = light_of(scene.SampleLevel(stretch, uv, 0.0).rgb);
    return (what & GOES_PAST) ? lit(l) : l;
}

// What is seen at `uv` with this wheel turning, and how much of that to take.
float4 turned(float2 at, float2 uv, float3 ray, Wheel w, uint most) {
    // (Nowhere near it.)
    if (length(w.middle - dot(w.middle, ray) * ray) > 1.4 * w.reach)
        return 0.0;
    float3 down = normalize(-up.xyz + dot(up.xyz, w.axle) * w.axle);
    float3 aside = cross(w.axle, down);
    find_road(w, down, aside);
    find_blocks(w, down, aside);
    bool tread;
    float deep;
    float3 p = on_drum(ray, w, tread, deep);
    float3 own = in_wheel(p, w);
    if (own.y >= w.blocks + 0.02 || own.z >= w.road + w.below)
        return 0.0;

    float most_along = w.half_wide + 0.12, along = own.x, out_by = own.y;
    if (!tread) {
        // Where the ray meets what is there of the wheel all around, a face or enough spokes: that lies deeper than the drum, and seen from the
        // side it is then farther in or out on it.
        for (uint deeper = 0; deeper < 18; deeper++) {
            float face = own.x - 0.04 * deeper;
            float radius = in_wheel(ray * met(ray, w, face), w).y;
            uint met_it = 0;
            for (uint k = 0; k < 16; k++) {
                float3 q = seen_around(w, face, radius, (k + 0.5) / 16.0, down, aside);
                met_it += is_wheel(q, w, w.half_wide + 0.3) && abs(q.y - radius) < 0.05 && abs(q.x - face) < 0.04;
            }
            if (met_it >= 2) {
                along = face;
                out_by = radius;
                break;
            }
        }
        // The wheel all around there. A tyre bulges, and blocks and spokes stand out: how far, says its lower half, before which no wing is.
        // (Lowest is the road.)
        float held[32];
        float first = -9.0, second = -9.0;
        for (uint k = 0; k < 32; k++) {
            float turn = (k + 0.5) / 32.0;
            float3 q = seen_around(w, along, out_by, turn, down, aside);
            held[k] = is_wheel(q, w, w.half_wide + 0.3) && abs(q.y - out_by) < 0.2 ? q.x : -9.0;
            if (abs(turn - 0.5) > 0.056 && abs(turn - 0.5) < 0.3) {
                second = max(second, min(first, held[k]));
                first = max(first, held[k]);
            }
        }
        if (second > -9.0)
            most_along = max(second + 0.04, w.half_wide);
        // The face that spokes and what is between them turn on: that of what is before, not of the brake behind. The tread turns where it is.
        float2 mean = 0.0;
        for (uint n = 0; n < 32; n++)
            mean += abs(held[n] - along) < 0.12 ? float2(held[n], 1.0) : 0.0;
        if (mean.y > 0.0)
            along = mean.x / mean.y;
        along = lerp(along, own.x, smoothstep(0.85, 0.95, own.y));
    }

    // On that face, and from there around its axle. What stands before the wheel is none of it.
    float3 face = w.middle + along * w.reach * w.axle;
    float3 from = tread ? p - face : ray * met(ray, w, along) - face;
    float3 side = cross(w.axle, from);
    float texels = spin * length(from) * view.y * 0.5 * size.y / max(-w.middle.z, 0.1);
    uint many = uint(clamp(0.5 * texels, tread ? 36.0 : 12.0, float(most)));
    float begins = dither(at) - 0.5;
    // What is behind it shows between the blocks, and does not turn with them: only what lies right beside this place. Farther in, between the
    // spokes, it is as dark all around, and one has to take all of it or a spoke's place could be told.
    float beside = smoothstep(0.78, 0.84, own.y);
    // (On its rim the picture has something of the road and the sky in the tyre: its colour is that of a little farther in, by two texels of the depth.)
    float farther_in = 1.0 - smoothstep(0.90, 0.97, own.y) * FARTHER_IN * max(-p.z, 0.1) / (view.y * depth_size.y * max(length(from), 1e-3));
    float4 wheels_own = 0.0, behind = 0.0;
    float gaps = 0.0, shown = 0.0, blocks = 0.0;
    for (uint i = 0; i < many; i++) {
        float angle = spin * ((i + 0.5 + begins) / many - 0.5);
        float2 turn;
        sincos(angle, turn.y, turn.x);
        float3 to = from * turn.x + side * turn.y;
        float3 q = face + to;
        float2 there = shown_at(q);
        float low = -dot(q - w.middle, up.xyz) / w.reach;
        if (any(there != saturate(there)) || low > w.road)
            continue;
        // (The tread's other side.)
        if (tread && deep < 1.0 && dot(to, q) > 0.0)
            continue;
        shown += 1.0;
        float much;
        uint is = taken_along(there, w, most_along, q, tread, much);
        if (is == BEFORE || is == HIDDEN)
            continue;
        float3 l = is == WHEEL ? wheel_at(much == 1.0 ? shown_at(face + farther_in * to) : there) : scene_at(there);
        if (is == WHEEL) {
            // (Where it stands on the road, the road is before its lowest part, or as good as: what it looks like is said by the rest of it.)
            wheels_own += float4(l, 1.0) * much * lerp(1.0, 0.01, smoothstep(w.road - 0.10, w.road - 0.03, low));
            blocks += much;
        } else {
            float near = lerp(1.0, exp(-angle * angle / 0.01) + 1e-5, beside);
            behind += float4(l, 1.0) * near * much;
            gaps += much;
        }
    }
    if (wheels_own.a == 0.0)
        return 0.0;
    // How much of the time a block is here, or a spoke. (Through the middle of a tread nobody sees.)
    float covers = blocks / (blocks + gaps);
    if (tread)
        covers = lerp(1.0, covers, smoothstep(0.93, 0.97, deep));
    float3 is_seen = wheels_own.rgb / wheels_own.a;
    if (gaps > 0.0) {
        float3 back = behind.rgb / behind.a;
        if (beside > 0.0 && !tread) {
            // Where no gap is near, that is from elsewhere around the tyre, as a road in the sun beside it: here is what lies right outside of it.
            for (uint n = 1; n <= 4; n++) {
                float3 q = face + (1.0 + 0.04 * n) / max(own.y, 0.5) * from;
                float2 there = shown_at(q);
                float much;
                uint is = taken_along(there, w, most_along, q, tread, much);
                if (all(there == saturate(there)) && is != WHEEL && is != BEFORE && is != HIDDEN) {
                    back = lerp(back, scene_at(there), beside * smoothstep(0.5, 0.05, behind.a));
                    break;
                }
            }
            // (Few gaps are none: the depth has steps on the edge of what is round.)
            covers = lerp(covers, max(covers, smoothstep(0.5, 0.8, covers)), beside);
        }
        is_seen = lerp(back, is_seen, covers);
    }
    float take = 1.0 - before_wheel(uv, w, most_along, p, tread);
    // The wing's edge is before the tyre: what is farther out than that is no tyre, however near it comes. (Lower down no wing is, bit by bit.)
    if (own.y > 0.93 && own.z < 0.8) {
        float3 radial = p - w.middle - own.x * w.reach * w.axle;
        // (A tyre bulges a little farther in: as far as its lower half does.)
        float bulge = most_along;
        for (uint k = 0; k < 16; k++) {
            float3 q = seen_around(w, w.half_wide, k & 1 ? 0.82 : 0.9, 0.5 + (k < 8 ? -1.0 : 1.0) * (0.08 + 0.012 * (k % 8)), down, aside);
            if (is_wheel(q, w, w.half_wide + 0.3))
                bulge = max(bulge, q.x + 0.04);
        }
        for (uint n = 1; n <= 6; n++) {
            float3 q = p - 0.02 * n * radial;
            float2 there = shown_at(q);
            if (any(there != saturate(there)))
                continue;
            float3 is_at = in_wheel(placed(there, in_texels(there)), w);
            if (is_at.x > bulge && is_at.x < bulge + 0.6 && is_at.y > 0.8) {
                take *= smoothstep(0.55, 0.8, own.z);
                break;
            }
        }
    }
    take *= 1.0 - smoothstep(w.blocks - 0.02, w.blocks + 0.02, own.y);
    take *= 1.0 - smoothstep(w.road + w.below - 0.03, w.road + w.below, own.z);
    // (Where next to nothing around it could be taken, that is chance, not the wheel: dots along the edge of its side.)
    take *= smoothstep(0.02, 0.10, (blocks + gaps) / max(shown, 1.0));
    // (Nor where all of it is what stands on the road.)
    take *= smoothstep(0.02, 0.25, wheels_own.a / max(blocks, 1e-6));
    return float4(is_seen, take * smoothstep(0.0, 0.12, covers));
}

// ---- The world that goes past the car ----
//
// The camera goes with the car, which stays as it is. All else is seen from one place after the other while the picture is taken: what is near is drawn
// out far, what is far away hardly. How near something is, is one through how far behind the camera's plane it lies: over a road or a wall that goes
// evenly in the picture, and what is seen at a place of it was as far from there as it is near.
//
// All places here are the depth's, which is a little off its place: the picture has what is there beside it.

float2 of_depth(float2 at) {
    return clamp(in_texels(at / size) / depth_size, 1e-4, 1.0 - 1e-4);
}

float2 of_picture(float2 uv) {
    return uv - float2(up.w, axes[2].w) / depth_size;
}

float3 pictured(float2 uv) {
    return light_of(scene.SampleLevel(stretch, of_picture(uv), 0.0).rgb);
}

// So many texels of the depth, wide and high, have one of the nearest thing (src/rush.rs).
static const int TILE = 16;
// Added to how near something is right beside the car, whose colour may be in it. The car itself is less than nought.
static const float BESIDE = 64.0;

// How much of a colour that was taken right beside something nearer: its edges are softer in the picture than in the depth.
static const float HARDLY = 0.002;
// And of one that is known without that, though from beside it.
static const float NOT_AS_SURE = 0.3;

float unmarked(float near) {
    return near < 0.0 ? 0.0 : near > 0.5 * BESIDE ? near - BESIDE : near;
}

bool in_body(float3 p) {
    float3 to = p - body.xyz;
    return abs(dot(to, to_side.xyz)) < 1.0 && abs(dot(to, to_front.xyz)) < 1.0 && dot(to, to_roof.xyz) < 1.0;
}

bool is_car(float3 p) {
    if (dot(p, road.xyz) > road.w && in_body(p))
        return true;
    // Its tyres go down to the road, and some stand out from the car.
    for (uint i = 0; i < min(wheels, 4); i++) {
        Wheel w = wheel_of(i);
        float3 at = in_wheel(p, w);
        if (dot(p, road.xyz) < road.w - 0.05 || !is_wheel(at, w, w.half_wide + 0.3))
            continue;
        // (The road right beside a tyre that gives way is as near its axle as the tyre is.)
        if (at.z > 0.8) {
            float3 down = normalize(-up.xyz + dot(up.xyz, w.axle) * w.axle);
            find_road(w, down, cross(w.axle, down));
        }
        if (at.z < w.road - 0.02)
            return true;
    }
    return false;
}

float3 placed_as(float2 uv, float near) {
    float away = 1.0 / max(near, 1e-6);
    return float3((2.0 * uv.x - 1.0) * away / view.x, (1.0 - 2.0 * uv.y) * away / view.y, -away);
}

// How much what is seen at `uv` is the road right below the car: it is as dark there as the car makes it, wherever that goes. Its shadow has no edge,
// and what lies on the road is as dark as that.
float below_car(float2 uv, float near) {
    float3 p = placed_as(uv, near);
    float high = dot(p, road.xyz) - road.w;
    if (high >= 0.0 || high < -0.5)
        return 0.0;
    float3 to = p * (road.w - 0.07) / min(dot(p, road.xyz), -1e-3) - body.xyz;
    float2 far = abs(float2(dot(to, to_side.xyz), dot(to, to_front.xyz))) / float2(to_side.w, to_front.w);
    float2 within = smoothstep(1.25, 0.75, far);
    return within.x * within.y;
}

bool car_at(int2 texel) {
    texel = clamp(texel, 0, int2(depth_size) - 1);
    return is_car(placed((texel + 0.5) / depth_size, texel));
}

// How far off its place something as near as one is at `uv` at the end of the time, in parts of the picture; at its beginning on the other side.
float2 goes_by(float2 uv) {
    float2 a = float2((2.0 * uv.x - 1.0) / view.x, (1.0 - 2.0 * uv.y) / view.y);
    return 0.5 * (past.xy + a * past.z) * view.xy * float2(0.5, -0.5);
}

// How near what is seen here is; less than nought for the car.
float nearness(float4 at : SV_Position) : SV_Target {
    int2 texel = int2(at.xy);
    float near = max((view.z + depths.Load(int3(texel, 0))) / view.w, 0.0);
    return car_at(texel) ? -max(near, 1e-6) : near;
}

float near_there(Texture2D<float> of, int2 texel) {
    return of.Load(int3(clamp(texel, 0, int2(depth_size) - 1), 0));
}

// Without holes that are smaller than this to both sides: a wire that the depth has here and there, a fence, what is between the leaves of a tree. All
// that goes past as one, and each of its colours with it.
static const int HOLE = 2, ACROSS = 2 * HOLE + 1, SEEN = 4 * HOLE + 1;

float closed(float4 at : SV_Position) : SV_Target {
    int2 texel = int2(at.xy);
    float own = each_near.Load(int3(texel, 0));
    if (own < 0.0)
        return own;
    // The nearest in each window there is around this texel, first to the sides; and the farthest of those. (A window that has the car in it says
    // nothing: it would be a hole, or make the car grow. But where the car stands on what is here, that goes on under it, and is no nearer.)
    static const float NOTHING = 1e8;
    float rows[SEEN * ACROSS];
    int x, y, i;
    for (y = 0; y < SEEN; y++) {
        float row[SEEN];
        for (x = 0; x < SEEN; x++) {
            float is = near_there(each_near, texel + int2(x, y) - 2 * HOLE);
            row[x] = is >= 0.0 ? is : -is < 1.25 * own ? own : NOTHING;
        }
        for (x = 0; x < ACROSS; x++) {
            float most = 0.0;
            for (i = 0; i < ACROSS; i++)
                most = max(most, row[x + i]);
            rows[y * ACROSS + x] = most;
        }
    }
    float least = NOTHING;
    for (y = 0; y < ACROSS; y++)
        for (x = 0; x < ACROSS; x++) {
            float most = 0.0;
            for (i = 0; i < ACROSS; i++)
                most = max(most, rows[(y + i) * ACROSS + x]);
            least = min(least, most);
        }
    float is = least < NOTHING ? max(least, own) : own;
    // Wider ones too, where something nearer is all around: a fence whose wires are a few texels apart. (In all directions but one, for some of its wires
    // are missing in the depth. How far that may be is another for each part, or it would be seen where it ends.)
    static const float2 AROUND[8] = { { 1, 0 }, { 0.92, 0.38 }, { 0.38, 0.92 }, { -0.38, 0.92 }, { -1, 0 }, { -0.92, -0.38 }, { -0.38, -0.92 }, { 0.38, -0.92 } };
    uint reach = 6 + (what >> PART) % 4, known = 0;
    float first = NOTHING, second = NOTHING;
    for (uint k = 0; k < 8; k++) {
        float most = 0.0;
        for (uint far = 1; far <= reach && most < NOTHING; far++) {
            float there = near_there(each_near, int2(floor(at.xy + far * AROUND[k])));
            most = max(most, there >= 0.0 ? there : -there < 1.25 * own ? own : most > 1.1 * own ? 0.0 : NOTHING);
        }
        known += most < NOTHING;
        second = min(second, max(first, most));
        first = min(first, most);
    }
    float around = known >= 7 ? second : first;
    return around < NOTHING ? max(around, is) : is;
}

// And what is right beside the car, or beside something nearer that goes elsewhere: that leaves its edge there.
float marked(float4 at : SV_Position) : SV_Target {
    int2 texel = int2(at.xy);
    float near = whole.Load(int3(texel, 0));
    if (near < 0.0)
        return near;
    float leaves = max(near + 1.0 / max(length(goes_by(at.xy / depth_size) * size), 1e-3), 1.1 * near);
    for (int y = -1; y <= 1; y++)
        for (int x = -1; x <= 1; x++) {
            float other = near_there(whole, texel + int2(x, y));
            if (other < 0.0 || other > leaves)
                return near + BESIDE;
        }
    return near;
}

// The nearest of a tile and of half of those around it.
float nearest(float4 at : SV_Position) : SV_Target {
    int2 first = int2(at.xy) * TILE - TILE / 2;
    float most = 0.0;
    for (int y = 0; y < 2 * TILE; y++)
        for (int x = 0; x < 2 * TILE; x++)
            most = max(most, unmarked(nears.Load(int3(clamp(first + int2(x, y), 0, int2(depth_size) - 1), 0))));
    return most;
}

// The nearest thing that is seen here at some time.
float comes_by(float4 at : SV_Position) : SV_Target {
    float most = tiles.Load(int3(at.xy, 0));
    float2 many = ceil(depth_size / TILE);
    float2 way = goes_by(at.xy * TILE / depth_size) * depth_size / TILE;
    float far = length(way);
    if (far < 1e-4)
        return most;
    for (int i = 1; i <= 200 && i - 1.5 < 20.0 * far; i++)
        for (int side = -1; side <= 1; side += 2) {
            float2 there = at.xy + side * i * way / far;
            float near = all(there >= 0.0) && all(there < many) ? tiles.Load(int3(there, 0)) : 0.0;
            if (near * far > i - 1.5)
                most = max(most, near);
        }
    return most;
}

// How near what is there is; less than nought for the car, and nothing beside the picture.
float near_at(float2 uv) {
    if (any(uv != saturate(uv)))
        return -1.0;
    float near = nears.Load(int3(uv * depth_size, 0));
    return near > 0.5 * BESIDE ? near - BESIDE : near;
}

// Between two guesses at how near it is, and what is there instead: where the two would be the same, if all goes evenly.
float between(float a, float is_a, float b, float is_b) {
    float2 off = float2(is_a - a, is_b - b);
    return abs(off.y - off.x) < 1e-7 ? b : max(b - off.y * (b - a) / (off.y - off.x), 0.0);
}

static const float UNKNOWN = -1.0, THE_CAR = -2.0;
// What is seen at another time: what is here; what comes before it; what was behind it.
static const uint THIS = 0, PASSES = 1, UNCOVERED = 2;

// The last place of the picture on the way from `uv`, inside of it, to `there`.
float2 within(float2 uv, float2 there) {
    float2 off = there - uv, edge = 0.5 / depth_size;
    float much = 1.0;
    for (uint i = 0; i < 2; i++)
        if (there[i] != saturate(there[i]))
            much = min(much, saturate(((off[i] > 0.0 ? 1.0 - edge[i] : edge[i]) - uv[i]) / off[i]));
    return uv + much * off;
}

// How near what is seen at `uv` is at another time, when all that is as near as one is `to` from its place. `car`: here is the car, unless something
// comes before it. `kind`: what it is.
float seen_then(float2 uv, float2 to, float own, float top, float begins, bool car, out uint kind) {
    kind = PASSES;
    if (top > 1.05 * own) {
        // Something may be before it. The first one that is met, from the nearest.
        uint many = uint(clamp(length(to * size) * (top - own) / 5.0, 2.0, 14.0));
        float each = (top - own) / many;
        for (uint i = 0; i <= many; i++) {
            float w = i == 0 ? top : top - (i - 1 + begins) * each;
            float is = near_at(uv + to * w);
            if (is < 0.985 * w || is > w + 1.5 * each + 0.05 * w)
                continue;
            // It is as near as that: is it here then?
            float then = near_at(uv + to * is);
            if (abs(then - is) > 0.25 * is)
                continue;
            float better = between(w, is, is, then);
            is = abs(near_at(uv + to * better) - better) < 0.1 * better ? better : is;
            // (The last of these steps can meet what is here itself.)
            kind = is > 1.1 * own ? PASSES : THIS;
            return is;
        }
    }
    kind = THIS;
    if (car)
        return THE_CAR;
    float first = near_at(uv + to * own);
    if (first == -1.0 && any(uv + to * own != saturate(uv + to * own))) {
        // Beside the picture. If this ends before that, what is behind it is seen then, and that is as at the picture's edge.
        first = near_at(within(uv, uv + to * own));
        if (first < 0.0 || first > own / 1.3)
            return UNKNOWN;
        kind = UNCOVERED;
        return own;
    }
    // (Behind the car, or behind something else.)
    if (first < 0.0 || first > 1.3 * own + 1e-3)
        return UNKNOWN;
    float second = near_at(uv + to * first);
    float better = between(own, first, first, second);
    if (second >= 0.0 && abs(near_at(uv + to * better) - better) < 0.05 * better + 1e-4)
        return better;
    // What was behind an edge nobody has seen: what is beside it.
    kind = first < own / 1.3 ? UNCOVERED : THIS;
    return own;
}

bool in_a_rim(float3 p) {
    for (uint i = 0; i < min(wheels, 4); i++) {
        Wheel w = wheel_of(i);
        float3 at = in_wheel(p, w);
        if (at.y < 0.8 && is_wheel(at, w, w.half_wide + 0.3))
            return true;
    }
    return false;
}

// The car where something hides it that goes past: as it is beside that, on both sides of its way, and how near it is there. Nought: there is none.
float4 hidden_car(float2 uv, float2 to, float own) {
    float4 found = 0.0;
    float sum = 0.0;
    for (int side = -1; side <= 1; side += 2) {
        float last = own, not_yet = 0.0;
        for (uint i = 1; i <= 20; i++) {
            float far = i * i / 400.0;
            float2 there = uv + side * far * to;
            if (any(there != saturate(there)))
                break;
            float is = nears.Load(int3(there * depth_size, 0));
            if (is < 0.0) {
                // (Where a road comes to the car there is no step between the two.)
                if (-is > 0.96 * last)
                    break;
                // Where it begins.
                for (uint k = 0; k < 6; k++) {
                    float half_way = 0.5 * (not_yet + far);
                    if (nears.Load(int3((uv + side * half_way * to) * depth_size, 0)) < 0.0)
                        far = half_way;
                    else
                        not_yet = half_way;
                }
                there = uv + side * far * to;
                // (Nor right before it: a road that comes towards the camera is much nearer a few steps from there.)
                last = unmarked(nears.Load(int3((uv + side * not_yet * to) * depth_size, 0)));
                is = nears.Load(int3(there * depth_size, 0));
                if (is >= 0.0 || -is > 0.96 * last)
                    break;
                // (A little farther in: the edge itself has something of both.)
                float2 in_car = there + side * 3.0 * normalize(to * size) / size;
                // (Spokes are not what is beside a wheel.)
                if (in_a_rim(placed_as(in_car, -is)))
                    break;
                found += float4(pictured(in_car), -is) / far;
                sum += 1.0 / far;
                break;
            }
            is = unmarked(is);
            if (abs(is - last) > 0.1 * last)
                break;
            last = is;
            not_yet = far;
        }
    }
    return sum > 0.0 ? found / sum : 0.0;
}

// The same for the outer side of a wheel, which turns: all that is seen of it as far from its middle. (Beside it there is another part of its spokes.)
float4 hidden_wheel(float2 uv, float own) {
    float3 ray = float3((2.0 * uv.x - 1.0) / view.x, (1.0 - 2.0 * uv.y) / view.y, -1.0);
    for (uint i = 0; i < min(wheels, 4); i++) {
        Wheel w = wheel_of(i);
        float3 middle = w.middle + w.reach * w.half_wide * w.axle;
        float far = dot(middle, w.axle) / dot(ray, w.axle);
        float3 from = ray * far - middle;
        if (!(far > 0.0) || length(from) > w.reach || own < 1.05 / far)
            continue;
        float3 side = cross(w.axle, from);
        float4 sum = 0.0;
        for (uint k = 0; k < 48; k++) {
            float2 turn;
            sincos(6.2831853 * k / 48.0, turn.y, turn.x);
            float3 p = middle + from * turn.x + side * turn.y;
            float2 there = in_texels(shown_at(p)) / depth_size;
            float is = nears.Load(int3(there * depth_size, 0));
            if (all(there == saturate(there)) && is < 0.0 && is_wheel(in_wheel(placed_as(there, -is), w), w, w.half_wide + 0.3))
                sum += float4(pictured(there), 1.0);
        }
        if (sum.a > 4.0)
            return float4(sum.rgb / sum.a, 1.0 / far);
    }
    return 0.0;
}

bool glass_at(float2 uv);

// What is seen here without the edge of what is right beside it: as what is as near is a little farther away. Nought: there is no such place, or here
// is the car.
float4 unmixed(float4 at : SV_Position) : SV_Target {
    float2 uv = at.xy / depth_size;
    float near = nears.Load(int3(at.xy, 0));
    if (near < 0.0)
        return 0.0;
    if (near < 0.5 * BESIDE)
        return float4(pictured(uv), 1.0);
    near -= BESIDE;
    // (Glass has a colour of its own, and mirrors: what is seen through it is not as it is beside that.)
    bool through = glass_at(uv);
    float off = 0.1 * near + 0.5 / max(length(goes_by(uv) * size), 1e-3);
    float4 sum = 0.0;
    for (float far = 2.0; far < 20.0; far *= 1.4)
        for (uint k = 0; k < 12; k++) {
            float2 to;
            sincos(0.52359878 * k, to.y, to.x);
            float2 there = uv + far * to / depth_size;
            float is = nears.Load(int3(there * depth_size, 0));
            if (all(there == saturate(there)) && is >= 0.0 && is < 0.5 * BESIDE && abs(is - near) < off && glass_at(there) == through)
                sum += float4(pictured(there), 1.0) / (far * far * far);
        }
    return sum.a > 0.0 ? float4(sum.rgb / sum.a, 1.0) : 0.0;
}

// ---- What the car mirrors ----
//
// The car stays as it is, but not what is seen in its paint: that goes past with the world. For each time one looks for the place of the car where the
// thing that is mirrored here is mirrored then. All around there the paint is the same, so the scene as it is there has the light that comes here then.

struct Mirror { float3 at, to; float rough; bool glass; };

// As `placed`, evenly from texel to texel. (What the depth has goes evenly over a plane.)
float3 placed_evenly(float2 uv) {
    float2 at = uv * depth_size - 0.5, part = frac(at);
    float d = 0.0;
    for (uint i = 0; i < 4; i++) {
        float2 which = float2(i & 1, i >> 1), much = lerp(1.0 - part, part, which);
        int3 texel = int3(clamp(floor(at) + which, 0.0, depth_size - 1.0), 0);
        d += much.x * much.y * (axes[1].w > 0.0 ? glasses.Load(texel) : depths.Load(texel));
    }
    float away = view.w / max(view.z + d, 1e-9);
    return float3((2.0 * uv.x - 1.0) * away / view.x, (1.0 - 2.0 * uv.y) * away / view.y, -away);
}

Mirror mirror_at(float2 uv) {
    // (Smoothly from texel to texel, and only what faces about the same way: the piece beside it is another mirror.)
    float2 in_faces = uv * depth_size - 0.5, part = frac(in_faces);
    float4 is = faces.Load(int3(uv * depth_size, 0)), sum = 1e-4 * is;
    float all = 1e-4;
    for (int y = -1; y <= 2; y++)
        for (int x = -1; x <= 2; x++) {
            float2 far = abs(float2(x, y) - part);
            float4 other = faces.Load(int3(clamp(floor(in_faces) + float2(x, y), 0.0, depth_size - 1.0), 0));
            float much = saturate(1.0 - 0.5 * far.x) * saturate(1.0 - 0.5 * far.y) * smoothstep(0.85, 0.97, dot(is.xyz, other.xyz));
            sum += much * other;
            all += much;
        }
    Mirror m;
    m.at = placed_evenly(uv);
    float3 n = sum.x * axes[0].xyz + sum.y * axes[1].xyz + sum.z * axes[2].xyz;
    m.to = reflect(normalize(m.at), n / max(length(n), 1e-6));
    m.rough = sum.w / all;
    m.glass = glass_at(uv);
    return m;
}

// How far away what is mirrored around `uv` is: the middle one of those that are known, for single rays miss it.
float mirrors_at(float2 uv) {
    float all[9];
    uint many = 0, i;
    for (i = 0; i < 9; i++) {
        float is = mirrored.Load(int3(clamp(uv * depth_size + 1.5 * (float2(i % 3, i / 3) - 1.0), 0.0, depth_size - 1.0), 0));
        if (is > 0.0)
            all[many++] = is;
    }
    if (many < 3)
        return 0.0;
    for (i = 1; i < many; i++)
        for (uint k = i; k > 0 && all[k - 1] > all[k]; k--) {
            float other = all[k];
            all[k] = all[k - 1];
            all[k - 1] = other;
        }
    return all[many / 2];
}

// How far off the way to `thing` is from what is mirrored at `uv`, across it.
float2 misses(float2 uv, float3 thing, float3 a, float3 b) {
    Mirror m = mirror_at(uv);
    float3 off = normalize(thing - m.at) - m.to;
    return float2(dot(off, a), dot(off, b));
}

bool glass_at(float2 uv) {
    int3 texel = int3(uv * depth_size, 0);
    return axes[1].w > 0.0 && glasses.Load(texel) > 1.002 * depths.Load(texel);
}

// Whether the same piece of the car is there: near this one, and facing much the same way. (Glass is another than what is behind it.)
bool same_piece(float2 uv, Mirror here, float3 faces_to) {
    if (any(uv != saturate(uv)) || nears.Load(int3(uv * depth_size, 0)) >= 0.0 || glass_at(uv) != here.glass)
        return false;
    float4 is = faces.Load(int3(uv * depth_size, 0));
    return dot(is.xyz, faces_to) > 0.8 * length(is.xyz) && abs(is.w - here.rough) < 0.1;
}

// How what is missed changes along `by`: over both sides, or over the one that is the same piece.
bool changes(float2 uv, float2 by, float2 own, float3 thing, float3 a, float3 b, Mirror here, float3 faces_to, out float2 is) {
    bool after = same_piece(uv + by, here, faces_to), before = same_piece(uv - by, here, faces_to);
    float2 last = after ? misses(uv + by, thing, a, b) : own, first = before ? misses(uv - by, thing, a, b) : own;
    is = (last - first) / ((after && before ? 2.0 : 1.0) * (by.x + by.y));
    return after || before;
}

// How much of the light that two places of the car differ by stays where it is, though what they mirror goes past: the sun on the one and a shadow on
// the other. `by`: how much more it is than this paint can mirror of something white. What the sun does is as much as the paint's own colour throws
// back, and never by much more than that; a lamp that is mirrored is far brighter than all around it. (Behind glass anything may be.)
float stays_there(float3 own, float3 more, float3 colour, float by, bool glass) {
    float lights = 1.0, tinted = 0.0;
    if (!glass) {
        float times = dot(more, colour) / max(dot(colour, colour), 1e-6);
        float else_by = length(more - times * colour) / length(more);
        float one = brightness(own), other = brightness(max(own + more, 0.0)), apart = max(one, other) / max(min(one, other), 1e-4);
        lights = smoothstep(0.55, 0.35, else_by) * smoothstep(5.0, 3.0, abs(times)) * smoothstep(30.0, 15.0, apart);
        // (Paint of a strong colour says so sooner: what it mirrors is hardly ever of that very one.)
        float has = 1.0 - min(colour.r, min(colour.g, colour.b)) / max(max(colour.r, max(colour.g, colour.b)), 1e-4);
        tinted = smoothstep(0.35, 0.2, else_by) * smoothstep(0.5, 0.75, has) * smoothstep(0.15, 0.4, by);
    }
    return lights * max(tinted, smoothstep(1.0, 1.7, by));
}

static const uint MIRRORS = 24;

// What is said of the car beside its light: that it mirrors nothing, or that what it mirrors stayed as it was.
static const float DULL = 0.25, AS_IT_WAS = 0.5;

float4 car_mirrors(float2 at, float2 uv, float3 own) {
    Mirror here = mirror_at(uv);
    float throws = dot(shine.SampleLevel(stretch, uv, 0.0).rgb, 1.0 / 3.0);
    float shines = saturate(throws / 0.03) * smoothstep(0.5, 0.3, here.rough);
    float far = mirrors_at(uv);
    if (shines <= 0.0)
        return float4(own, DULL);
    if (far <= 0.0 || far > 2000.0)
        return float4(own, AS_IT_WAS);
    // (What is mirrored of the car itself stays too.)
    float3 thing = here.at + far * here.to;
    if (in_body(thing))
        return float4(own, AS_IT_WAS);
    float3 a = normalize(cross(here.to, abs(here.to.y) < 0.9 ? float3(0.0, 1.0, 0.0) : float3(1.0, 0.0, 0.0)));
    float3 b = cross(here.to, a);
    // How it changes from place to place: over a few texels, for the paint is not as even as it looks.
    float2 over = 4.0 / depth_size, by_x, by_y, none = misses(uv, thing, a, b);
    float3 faces_to = normalize(faces.Load(int3(uv * depth_size, 0)).xyz + 1e-6);
    bool known = false;
    for (uint less = 1; less <= 4 && !known; less *= 2)
        known = changes(uv, float2(over.x / less, 0.0), none, thing, a, b, here, faces_to, by_x) && changes(uv, float2(0.0, over.y / less), none, thing, a, b, here, faces_to, by_y);
    if (!known)
        return float4(own, AS_IT_WAS);
    float det = by_x.x * by_y.y - by_y.x * by_x.y;
    if (abs(det) < 1e-4)
        return float4(own, AS_IT_WAS);
    float3 colour = paint.SampleLevel(stretch, uv, 0.0).rgb;
    float can_be = 0.01 + 1.2 * throws;
    float begins = dither_part(at, 0.618034);
    float4 sum = float4(own, 1.0);
    for (int side = -1; side <= 1; side += 2) {
        float2 there = uv;
        for (uint i = 0; i < MIRRORS; i++) {
            float3 then = thing + side * ((i + begins) / MIRRORS) * 0.5 * past.xyz;
            // Twice nearer to it, from where it was a little before.
            bool lost = false;
            float2 off = 0.0;
            for (uint k = 0; k < 2; k++) {
                off = misses(there, then, a, b);
                float2 go = -float2(by_y.y * off.x - by_y.x * off.y, by_x.x * off.y - by_x.y * off.x) / det;
                float texels = length(go * depth_size);
                there += go * min(1.0, 40.0 / max(texels, 1e-3));
                lost = lost || any(there != saturate(there));
            }
            if (lost)
                break;
            // Only the same paint of the car says what comes here; and there has to be the same thing in it.
            Mirror m = mirror_at(there);
            float3 other = paint.SampleLevel(stretch, there, 0.0).rgb - colour;
            float much = exp(-dot(other, other) / 0.003) * exp(-dot(off, off) / 0.0006) * same_piece(there, here, faces_to) * saturate(1.0 - 6.0 * abs(m.rough - here.rough));
            much *= !in_a_rim(m.at);
            float expects = length(then - m.at), sees = mirrors_at(there);
            much *= sees > 0.0 && abs(sees - expects) < 0.35 * expects ? 1.0 : 0.25;
            float3 more = pictured(there) - own;
            float by = max(abs(more.r), max(abs(more.g), abs(more.b))) / can_be;
            sum += float4(own + more, 1.0) * much * (1.0 - stays_there(own, more, colour, by, here.glass));
        }
    }
    // (One or two others alone say little, and next to them there is none.)
    float said = saturate(0.5 * (sum.a - 1.0));
    return float4(lerp(own, sum.rgb / sum.a, shines * said), lerp(AS_IT_WAS, 1.0, said));
}

// The car with what it mirrors drawn out, and how sure that is: one where it is, nought where it is not the car.
float4 as_it_mirrors(float4 at : SV_Position) : SV_Target {
    float2 uv = of_depth(at.xy), in_depth = floor(uv * depth_size - 0.5);
    bool car = false;
    for (uint i = 0; i < 4; i++)
        car = car || nears.Load(int3(clamp(in_depth + float2(i & 1, i >> 1), 0.0, depth_size - 1.0), 0)) < 0.0;
    if (!car)
        return 0.0;
    return car_mirrors(at.xy, uv, light_of(scene.Load(int3(at.xy, 0)).rgb));
}

// The car at `at` as it is seen meanwhile. A speck of which nothing is known is as what is around it, if that is known.
float3 with_holes_closed(float2 at, float2 uv, float3 own) {
    float4 seen = with_mirrors.Load(int3(at, 0));
    if (seen.a == 0.0)
        return own;
    if (seen.a < 0.4 || seen.a > 0.8)
        return seen.rgb;
    float3 colour = paint.SampleLevel(stretch, uv, 0.0).rgb, to = faces.Load(int3(uv * depth_size, 0)).xyz;
    bool glass = glass_at(uv);
    float4 sum = 0.0;
    float all = 0.0;
    for (int y = -2; y <= 2; y++)
        for (int x = -2; x <= 2; x++) {
            float2 there = uv + float2(x, y) / depth_size;
            float4 is = with_mirrors.Load(int3(of_picture(there) * size, 0));
            float3 other = paint.SampleLevel(stretch, there, 0.0).rgb - colour;
            if (is.a == 0.0 || dot(other, other) > 0.003 || glass_at(there) != glass || dot(faces.Load(int3(there * depth_size, 0)).xyz, to) < 0.9 * dot(to, to))
                continue;
            all += 1.0;
            sum += float4(is.rgb, 1.0) * (is.a > 0.8);
        }
    return sum.a > 0.0 ? lerp(seen.rgb, sum.rgb / sum.a, smoothstep(0.75, 0.9, sum.a / all)) : seen.rgb;
}

// That without single specks: nowhere does it become so much brighter or darker than all around it.
static const uint ALONE = 8;

float3 as_seen(float2 at, float2 uv, float3 own) {
    // (The fewest of all around that it may be alone with, among those that are the least and the most.)
    float3 low[ALONE], high[ALONE];
    uint many = 0, i;
    for (i = 0; i < ALONE; i++) {
        low[i] = 1e9;
        high[i] = -1e9;
    }
    for (int y = -2; y <= 2; y++)
        for (int x = -2; x <= 2; x++) {
            int3 there = int3(at + 1.5 * float2(x, y), 0);
            float4 is = with_mirrors.Load(there);
            if (is.a == 0.0 || (x == 0 && y == 0))
                continue;
            float3 more = is.rgb - light_of(scene.Load(there).rgb);
            float3 less = more;
            for (i = 0; i < ALONE; i++) {
                float3 one = min(low[i], less), other = max(high[i], more);
                less = max(low[i], less);
                more = min(high[i], more);
                low[i] = one;
                high[i] = other;
            }
            many++;
        }
    float3 seen = with_holes_closed(at, uv, own);
    uint last = min(many / 3, ALONE) - 1;
    return many < 5 ? seen : max(own + clamp(seen - own, low[last], high[last]), 0.0);
}

// By eye rather than by light: what is halfway between two colours on an edge.
float3 to_eye(float3 l) {
    return sqrt(max(l, 0.0));
}

// The car's edge at `uv`, finer than the depth has it: how much of the picture's texel is the car, by its colour between that of the car right inside
// and that of what is right beside it. `inside`: the car's colour, and `in_by` how far farther in that is from; `other`: the colour beside it; `near`:
// how near that is, and `cars` how near the car. `car`: how much it is by the depth.
float on_edge(float2 uv, float3 own, float car, inout float3 inside, inout float2 in_by, inout float3 other, inout float near, inout float cars) {
    int2 texel = int2(uv * depth_size);
    float2 in_texel = uv * depth_size - texel - 0.5, inward = 0.0, evenly = 0.0;
    float all = 0.0, closest = 9.0;
    for (int y = -2; y <= 2; y++)
        for (int x = -2; x <= 2; x++) {
            float2 off = float2(x, y) - in_texel;
            float is = near_there(nears, texel + int2(x, y)), much = exp(-0.6 * dot(off, off));
            evenly += much * float2(is < 0.0, 1.0);
            if (is < 0.0) {
                inward += float2(x, y);
                all += 0.04;
                closest = min(closest, length(off));
            }
        }
    if (all == 0.0 || all > 0.99 || dot(inward, inward) < 1.0)
        return car;
    inward = normalize(inward) / depth_size;
    float2 beside = uv - 3.0 * inward;
    float is = near_there(nears, int2(beside * depth_size));
    if (is < 0.0 || any(beside != saturate(beside)))
        return car;
    if (car > 0.99)
        near = unmarked(is);
    other = pictured(beside);
    float3 found = own;
    // What the car looks like right inside: farther in it has less of the other in it, but light from behind makes a rim that is no wider than this.
    float least = 9.0, part = 0.0, sure = 0.0, unlike = 0.0;
    for (uint i = 0; i < 3; i++) {
        float2 in_car = uv + (2.5 - 0.8 * i) * inward;
        float at = near_there(nears, int2(in_car * depth_size));
        if (at >= 0.0)
            continue;
        cars = max(cars, -at);
        // (Light by light, as the two are put together again. But how far off that is, and whether they can be told apart, is by eye; and by how far
        // apart they are, for a sky that is much brighter than white is never as even as that.)
        float3 colour = pictured(in_car), apart = colour - other;
        float is_part = saturate(dot(own - other, apart) / max(dot(apart, apart), 1e-9)), by_eye = length(to_eye(colour) - to_eye(other));
        float off = length(to_eye(own) - to_eye(other + is_part * apart)) / max(by_eye, 1.0);
        float told = smoothstep(0.08, 0.25, by_eye);
        float bad = max(off, 0.04) + 0.01 * i + 0.3 * (1.0 - told);
        if (bad < least) {
            least = bad;
            found = colour;
            in_by = in_car - uv;
            part = is_part;
            // (Only where the two can be told apart, and not where it is a third colour, for a car has more than one.)
            sure = told * smoothstep(0.09, 0.03, off);
            unlike = told * smoothstep(0.4, 0.7, length(to_eye(own) - to_eye(other)) / max(by_eye, 0.1));
        }
    }
    if (least == 9.0)
        return car;
    // (What is beside it may be of two colours, one of them much like the car's: a wire or a leaf that ends at a dark wing is no tooth of it.)
    float2 along = float2(-inward.y, inward.x);
    float alike = 0.0;
    for (uint k = 0; k < 12; k++) {
        float2 there = uv - (2.6 + 0.9 * (k % 3)) * inward + (0.9 * k - 4.95) * along;
        float beyond = near_there(nears, int2(there * depth_size));
        if (any(there != saturate(there)) || beyond < 0.0 || beyond > 0.5 * BESIDE)
            continue;
        float3 apart = to_eye(found) - to_eye(other);
        alike = max(alike, dot(to_eye(pictured(there)) - to_eye(other), apart) / max(dot(apart, apart), 1e-6));
    }
    float only_car = smoothstep(0.65, 0.3, alike);
    in_by *= sure > 0.3;
    // (Only where the depth has the edge too: a thin wing has it as well, though little of the car is around it. And where the colours do not say it,
    // that one, without its steps.)
    part = clamp(part, min(car, saturate((all - 0.55) / 0.3)), max(car, max(saturate((all - 0.15) / 0.3), smoothstep(1.4, 0.9, closest))));
    // (All that along a straight one. A corner has fewer of the car around it, and stays: there the colours may only say that it is more of the car.)
    float straight = smoothstep(0.135, 0.105, abs(all - 0.5));
    float more = smoothstep(0.0, 0.1, part - car);
    sure *= max(lerp(1.0 - car, 1.0, straight), more);
    // (Then it is hardly more than the depth has it.)
    part = min(part, lerp(max(car, smoothstep(0.32, 0.68, evenly.x / evenly.y)) + 0.1, 1.0, only_car));
    more *= only_car;
    // (Right beside the car, and nothing like what is farther out: that is its rim, whatever colour it has.)
    sure = max(sure, unlike * more * smoothstep(1.4, 0.9, closest));
    part = lerp(lerp(car, smoothstep(0.32, 0.68, evenly.x / evenly.y), straight), part, sure);
    // (What the car has here is such that the two together are what the picture has: its rim is often brighter than right inside.)
    float3 rest = clamp((own - (1.0 - part) * other) / max(part, 0.05), min(own, found), max(own, found));
    inside = lerp(own, lerp(found, rest, smoothstep(0.15, 0.5, part)), sure);
    return part;
}

// What is seen at `uv` while the picture is taken: its light, and how far it is drawn out (in texels), or how much of the time something is before the car. `near`: how near what is here is, and `top` the
// nearest that comes by. `car`: here is the car, which looks like `stands`, unless something comes before it. `beside`: right beside the car.
float4 goes_on(float2 at, float2 uv, float3 own, float near, float top, bool car, float3 stands, bool beside) {
    float2 way = goes_by(uv);
    float wide = length(way * size), texels = 2.0 * max(top, near) * wide;
    // (More of them beside the car, where a few of the better ones are all there is.)
    uint many = uint(clamp(texels / (beside ? 1.5 : 3.0), 12.0, 160.0));
    if (what & IN_PARTS)
        many = max(many / (beside ? 2 : 6), 8);
    float begins = dither_part(at, 0.618034), other = dither_part(at + 37.0, 0.754878), third = dither_part(at + 71.0, 0.569840);
    float below = below_car(uv, near), went = 0.0;
    // What is where is asked a little to the sides of the way too: the depth is a smaller picture, and its texels would be steps in this one.
    float2 across = float2(-way.y * size.y, way.x * size.x) / (max(wide, 1e-6) * depth_size);
    // What is here and what passes before it, each for as long as it is seen. (Which of its places are the better ones says nothing of that.)
    float4 sums[3] = { (float4)0.0, (float4)0.0, (float4)0.0 };
    float3 times = 0.0;
    for (uint i = 0; i < many; i++) {
        float2 to = way * (2.0 * (i + begins) / many - 1.0), side = (frac(third + 0.754878 * i) - 0.5) * across;
        uint kind;
        float is = seen_then(uv + side, to, near, max(top, near), frac(other + 0.618034 * i), car, kind);
        if (is == THE_CAR) {
            sums[0] += float4(stands, 1.0);
            times.x += 1.0;
        }
        if (is < 0.0)
            continue;
        float2 there = kind == UNCOVERED ? within(uv, uv + to * is) : uv + to * is;
        if (any(there != saturate(there)))
            continue;
        // (Evenly from texel to texel: how much of what is there is not the car, and how much of that is right beside it.)
        float4 marks = nears.GatherRed(stretch, there);
        float2 part = frac(there * depth_size - 0.5);
        float4 parts = float4((1.0 - part.x) * part.y, part.x * part.y, part.x * (1.0 - part.y), (1.0 - part.x) * (1.0 - part.y));
        float clear = dot(parts, marks >= 0.0), marked = dot(parts, marks > 0.5 * BESIDE) / max(clear, 1e-6);
        if (clear < 0.05)
            continue;
        // (What is below the car stays there, and the rest does not come there.)
        float much = 1.0 - abs(below_car(there, is) - below);
        much = max(much * much, 0.001) * clear * clear;
        float3 l = pictured(there);
        if (marked > 0.0) {
            float4 without = by_itself.SampleLevel(stretch, there, 0.0);
            bool known = without.a > 0.05;
            if (known)
                l = lerp(l, without.rgb / without.a, marked);
            much *= lerp(1.0, known ? NOT_AS_SURE : HARDLY, marked);
        }
        sums[kind] += float4(l, 1.0) * much;
        times[kind] += 1.0;
        went += is;
    }
    // (Nor is it known what passes if all that is seen of it is the edge of something: that would be a speck of the car's own colour beside it.)
    if (times.x + times.z > 0.0)
        times.y *= smoothstep(0.0, 0.1, sums[1].a / max(times.y, 1.0));
    float all = times.x + times.y + times.z;
    if (all == 0.0)
        return float4(car ? stands : own, 0.0);
    float3 l = 0.0;
    for (uint k = 0; k < 3; k++)
        l += times[k] * sums[k].rgb / max(sums[k].a, 1e-9);
    return float4(l / all, car ? times.y / all : 2.0 * went / all * wide);
}

// The scene as it is taken: its light, and how far what is seen here is drawn out (in texels, nought for the car).
float4 passed_at(float4 at) {
    float2 uv = of_depth(at.xy);
    float3 own = light_of(scene.Load(int3(at.xy, 0)).rgb);
    // How much of this is the car, by the four texels of the depth around it; and how near the rest is.
    float2 in_depth = uv * depth_size - 0.5, part = frac(in_depth);
    float car = 0.0, cars = 0.0, near = 0.0, most = -1.0;
    bool beside = false;
    for (uint i = 0; i < 4; i++) {
        float2 which = float2(i & 1, i >> 1), much = lerp(1.0 - part, part, which);
        float is = nears.Load(int3(clamp(floor(in_depth) + which, 0.0, depth_size - 1.0), 0));
        if (is < 0.0) {
            car += much.x * much.y;
            cars = max(cars, -is);
        } else if (much.x * much.y > most) {
            most = much.x * much.y;
            near = unmarked(is);
        }
        beside = beside || is > 0.5 * BESIDE;
    }
    float wide = length(goes_by(uv) * size), top = coming.Load(int3(uv * depth_size / TILE, 0));
    float3 inside = own, other = own;
    float2 in_by = 0.0;
    if (car > 0.0 || beside)
        car = on_edge(uv, own, car, inside, in_by, other, near, cars);
    float3 as_car = 0.0, was_car = 0.0;
    float before = 0.0;
    if (car > 0.0) {
        // (It is seen as it is meanwhile, where something passes before it too.)
        was_car = inside;
        as_car = was_car;
        if (axes[0].w > 0.0) {
            // (On its edge as a little farther in: what is different there of a texel that is half the sky is not what the car mirrors.)
            float2 there = any(in_by != 0.0) ? floor(at.xy + in_by * size) + 0.5 : at.xy;
            float3 was = light_of(scene.Load(int3(there, 0)).rgb);
            as_car = max(was_car + as_seen(there, uv + in_by, was) - was, 0.0);
        }
        as_car = lit(as_car);
        // Something may come before it.
        if (top > 1.05 * cars && 2.0 * top * wide >= 0.6)
        {
            float4 with = goes_on(at.xy, uv, own, cars, top, true, as_car, beside || car < 0.99);
            as_car = with.rgb;
            before = with.a;
        }
        // (Less than nought: how much of the time that is.)
        if (car > 0.99)
            return float4(as_car, -before);
    }
    if (2.0 * max(top, near) * wide < 0.6)
        return float4(max(own + car * (as_car - was_car), 0.0), 0.0);
    // And the car may be seen here at other times.
    float4 hidden = 0.0;
    if (near * wide > 1.0) {
        hidden = hidden_wheel(uv, near);
        if (hidden.a == 0.0)
            hidden = hidden_car(uv, goes_by(uv) * near, near);
    }
    // (Where no place says it, as what is beside the car: its own colour here has something of the car in it.)
    float4 world = goes_on(at.xy, uv, car > 0.0 ? other : own, hidden.a > 0.0 ? hidden.a : near, top, hidden.a > 0.0, lit(hidden.rgb), beside || car > 0.0);
    return float4(lerp(world.rgb, as_car, car), car > 0.0 || hidden.a > 0.0 ? 0.0 : world.a);
}

// (It is laid over the parts before it: what is no number would stay there.)
float4 passed(float4 at : SV_Position) : SV_Target {
    float4 is = passed_at(at);
    return float4(clamp(is.rgb, 0.0, 60000.0), clamp(is.a, -1.0, 60000.0));
}

// That without what is left of single places: a few beside each other on their way.
float3 smooth_past(float2 uv) {
    float4 is = gone_by.SampleLevel(stretch, uv, 0.0);
    if (is.a < 8.0)
        return is.rgb;
    float2 way = normalize(goes_by(uv) * size) / size;
    float4 sum = float4(is.rgb, 1.0);
    for (int i = -3; i <= 3; i++) {
        float4 beside = gone_by.SampleLevel(stretch, uv + i * way, 0.0);
        sum += float4(beside.rgb, 1.0) * (i != 0 && beside.a > 0.7 * is.a && beside.a < 1.4 * is.a);
    }
    return sum.rgb / sum.a;
}

// The scene's light at a place of the window, with its wheels drawn out along their way.
float3 scene_light(float2 at, uint most) {
    float2 uv = at / size;
    float3 l = (what & GOES_PAST) ? smooth_past(uv) : scene_at(uv);
    if (wheels == 0 || spin <= 0.0)
        return l;
    float3 ray = normalize(float3((2.0 * uv.x - 1.0) / view.x, (1.0 - 2.0 * uv.y) / view.y, -1.0));
    for (uint i = 0; i < min(wheels, 4); i++) {
        float4 is = turned(at, uv, ray, wheel_of(i), most);
        if (is.a > 0.0) {
            // (What goes past before the wheel stays before it.)
            float share = (what & GOES_PAST) ? -gone_by.SampleLevel(stretch, uv, 0.0).a : 0.0, before = max(share, 0.0);
            float3 own = wheel_at(uv);
            if (what & GOES_PAST) {
                // (Right beside what is before it now the picture has something of both, and the wheel is as it is all around. And what is before it now, if only in some of the parts, has none of the wheel.)
                Wheel w = wheel_of(i);
                int2 texel = int2(in_texels(uv));
                float here = near_there(nears, texel);
                // (Not the road it stands on, which is hardly nearer than it.)
                float nearer = 1.0 / max(-w.middle.z - 1.3 * w.reach, 0.1);
                bool edge = false;
                for (int k = 0; k < 9; k++) {
                    float is_near = near_there(nears, texel + int2(k % 3, k / 3) - 1);
                    edge = edge || (is_near >= 0.0 && unmarked(is_near) > nearer);
                }
                own = edge ? min(own, is.rgb) : own;
                before = edge && (here >= 0.0 || share <= 0.0) ? 1.0 : before;
            }
            float3 passes = max(l - (1.0 - before) * own, 0.0) * smoothstep(0.0, 0.02, before);
            return lerp(l, (1.0 - before) * is.rgb + passes, is.a);
        }
    }
    return l;
}

// ---- A video tape ----

static const float LINES = 480.0;

float3 from_tape(float2 at) {
    float row = floor(at.y / size.y * LINES);
    float wide = size.y / LINES;
    float moved = 0.5 * sin(0.05 * row) + 0.4 * sin(0.013 * row + 1.7) + 0.9 * (chance(float2(row, 7.0)) - 0.5);
    // (The last lines tear.)
    moved += smoothstep(0.968, 1.0, at.y / size.y) * (6.0 + 22.0 * chance(float2(row, 3.0)));
    at.x += tape * moved * wide;
    float3 sharp = 0.0, colours = 0.0;
    int i;
    for (i = -2; i <= 2; i++)
        sharp += seen(scene_light(at + float2(0.55 * i * wide * tape, 0.0), 24)) / 5.0;
    for (i = -3; i <= 3; i++)
        colours += seen(scene_light(at + float2((1.7 * i + 1.6) * wide * tape, 0.0), 12)) / 7.0;
    float3 v = brightness(sharp) + (colours - brightness(colours)) * (1.0 + 0.12 * tape);
    return pow(max(v, 0.0), 2.2);
}

float3 on_the_tube(float3 v, float2 at) {
    float wide = size.y / LINES;
    v = lifted(v * (1.0 - 0.10 * tape), 0.045 * tape);
    v *= 1.0 - 0.13 * tape * (0.5 + 0.5 * cos(6.2831853 * at.y / wide));
    float2 grain = floor(at / float2(1.6 * wide, wide));
    v += 0.075 * tape * (chance(grain) - 0.5) + 0.03 * tape * (float3(chance(grain + 11.0), chance(grain + 23.0), chance(grain + 37.0)) - 0.5);
    return max(v, 0.0);
}

float3 looked(float2 at) {
    float2 uv = at / size;
    if (bars > 0.0 && abs(uv.y - 0.5) * size.y > 0.5 * size.x / bars)
        return shown_as(0.0);
    float3 l = tape > 0.0 ? from_tape(at) : scene_light(at, 176);
    float around = 0.0;
    if (what & LOOK_AROUND) {
        float blurs = out_of_focus(uv);
        if (blurs > 1.0) {
            // (A few more places between those the smaller picture was made from.)
            float3 sum = 0.0;
            float beside = bokeh ? 0.07 : 0.16;
            for (uint i = 0; i < 12; i++)
                sum += lens.SampleLevel(stretch, uv + spread(i, 12) * beside * blurs / size, 0.0).rgb;
            l = lerp(l, sum / 12.0, smoothstep(1.0, 5.0, blurs));
        }
        float4 g = glow.SampleLevel(stretch, uv, 0.0);
        around = g.a;
        l += halo * g.rgb * float3(1.0, 0.30, 0.10) * (1.0 - saturate(brightness(l)));
        if (streaks > 0.0) {
            static const float3 COLOURS[3] = { { 0.16, 0.42, 1.0 }, { 1.0, 0.62, 0.20 }, { 1.0, 1.0, 1.0 } };
            float3 s = drawn.SampleLevel(stretch, uv, 0.0).rgb;
            s = lerp(brightness(s).xxx, s, streak_colour == 2 ? 1.0 : 0.25) * COLOURS[min(streak_colour, 2)];
            l += 1.1 * streaks * (1.0 - exp(-2.2 * s));
        }
    }
    if (leak > 0)
        l += leak_strength * leaked(uv) * (1.0 - 0.6 * saturate(brightness(l)));
    float3 v = seen(l);
    if (clarity > 0.0 && (what & LOOK_AROUND)) {
        // Small differences grow, but not next to black or white, and never by much: no bright edges around things.
        float y = brightness(v);
        float more = clamp(0.9 * clarity * (y - around), -0.12, 0.12) * saturate(4.0 * y * (1.0 - y));
        v *= max(y + more, 0.0) / max(y, 1e-3);
    }
    if (vibrance > 0.0) {
        float most = max(v.r, max(v.g, v.b)), least = min(v.r, min(v.g, v.b));
        float has = (most - least) / max(most, 1e-3);
        v = max(lerp(brightness(v).xxx, v, 1.0 + 0.9 * vibrance * (1.0 - has)), 0.0);
    }
    if (mood > 0)
        v = lerp(v, in_mood(v), mood_strength);
    if (mono > 0)
        v = dot(v, GLASSES[min(mono, 6)]);
    if (tones > 0)
        v = toned(v);
    v = lifted(v, 0.12 * fade);
    if (tape > 0.0)
        v = on_the_tube(v, at);
    float3 c = shown_as(pow(max(v, 0.0), 2.2));
    // Soft gradients in steps of a screen's: half a step to either side hides them.
    return saturate(c + (dither(at) - 0.5) / (white > 0.0 ? 1023.0 : 255.0));
}

float4 texel(float4 at : SV_Position) : SV_Target {
    return float4(looked(at.xy), 1.0);
}
