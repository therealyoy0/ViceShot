// Between the picture DLSS leaves (light, before the game's own tones) and the one ViceShot draws on (encoded, from nought to one).
#define ROOT "RootConstants(num32BitConstants=4, b0), DescriptorTable(SRV(t0, numDescriptors=5, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), UAV(u0, numDescriptors=4, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE))"

cbuffer C : register(b0) { uint2 size; uint anew; uint own_roughness; }
Texture2D<float4> A : register(t0);
Texture2D<float4> B : register(t1);
Texture2D<float4> D : register(t2);
Texture2D<float4> E : register(t3);
Texture2D<float4> F : register(t4);
RWTexture2D<float4> U : register(u0);
RWTexture2D<float4> V : register(u1);
RWTexture2D<float4> W : register(u2);
RWTexture2D<float> X : register(u3);
RWTexture2D<float> DepthOut : register(u0);
RWTexture2D<float> Level : register(u1);

// How bright the picture is on the whole. The game has its light about right for the eye already; where it has not, so much that the middle of the
// picture would lie outside of what ViceShot's settings were made for, this many times as bright is what they get. (It is taken out again.)
static const float2 USUAL = float2(0.03, 0.35);

// (In whole numbers: a 256th of a doubling.)
groupshared int sum;
groupshared int many;

[RootSignature(ROOT)] [numthreads(32, 18, 1)] void level(uint2 p : SV_GroupThreadID, uint i : SV_GroupIndex)
{
    if (i == 0)
    {
        sum = 0;
        many = 0;
    }
    GroupMemoryBarrierWithGroupSync();
    for (uint n = 0; n < 4; n++)
    {
        float3 c = U[((p * 2 + uint2(n & 1, n >> 1)) * 2 + 1) * size / uint2(128, 72)].rgb;
        float y = dot(c, float3(0.2126, 0.7152, 0.0722));
        if (y >= 0 && y < 65504)
        {
            InterlockedAdd(sum, int(round(log2(max(y, 1e-6)) * 256)));
            InterlockedAdd(many, 1);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    if (i != 0) return;
    float bright = exp2(many > 0 ? sum / (256.0 * many) : log2(0.18));
    float now = bright < USUAL.x ? USUAL.x / bright : bright > USUAL.y ? USUAL.y / bright : 1;
    float was = Level[uint2(0, 0)];
    if (!anew && was > 0)
    {
        // (Not for every little thing: a picture is put together out of several.)
        float by = log2(now / was);
        now = abs(by) < 0.2 ? was : was * exp2(by * 0.15);
    }
    Level[uint2(0, 0)] = now;
    Level[uint2(1, 0)] = bright;
}

float3 encoded(float3 c, float exposure)
{
    c = max(c * exposure, 0);
    c = c / (1 + c);
    return select(c <= 0.0031308, c * 12.92, 1.055 * pow(max(c, 1e-6), 1 / 2.4) - 0.055);
}

float3 light(float3 e, float exposure)
{
    e = clamp(e, 0, 0.99985);
    float3 c = select(e <= 0.04045, e / 12.92, pow((e + 0.055) / 1.055, 2.4));
    return c / (1 - c) / exposure;
}

[RootSignature(ROOT)] [numthreads(8, 8, 1)] void take(uint2 p : SV_DispatchThreadID)
{
    if (any(p >= size)) return;
    float4 c = U[p];
    V[p] = float4(encoded(c.rgb, A[uint2(0, 0)].r), c.a);
}

[RootSignature(ROOT)] [numthreads(8, 8, 1)] void take_depth(uint2 p : SV_DispatchThreadID)
{
    if (all(p < size)) DepthOut[p] = A[p].r;
}

// Which way everything faces and how rough it is; what it mirrors, its paint, and how far what it mirrors is.
[RootSignature(ROOT)] [numthreads(8, 8, 1)] void take_guides(uint2 p : SV_DispatchThreadID)
{
    if (any(p >= size)) return;
    float4 n = A[p];
    U[p] = float4(n.xyz, own_roughness ? B[p].r : n.w);
    V[p] = D[p];
    W[p] = E[p];
    X[p] = F[p].r;
}

// Only where ViceShot changed something: every other texel stays DLSS's own, to the bit.
[RootSignature(ROOT)] [numthreads(8, 8, 1)] void give(uint2 p : SV_DispatchThreadID)
{
    if (any(p >= size)) return;
    float4 was = A[p];
    float3 now = B[p].rgb;
    if (any(abs(now - was.rgb) > 1.0 / 2048)) U[p] = float4(light(now, D[uint2(0, 0)].r), was.a);
}

// The picture as DLSS left it, smaller: to compare it with a photo.
[RootSignature(ROOT)] [numthreads(8, 8, 1)] void smaller(uint2 p : SV_DispatchThreadID)
{
    uint2 whole;
    U.GetDimensions(whole.x, whole.y);
    if (any(p >= size)) return;
    uint2 by = max(whole / size, 1);
    float4 sum = 0;
    for (uint y = 0; y < 4; y++)
        for (uint x = 0; x < 4; x++)
            sum += U[p * by + uint2(x, y) * by / 4];
    V[p] = sum / 16;
}
