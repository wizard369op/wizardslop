// Motion points from the current scene back to the previous one. The FSR
// midpoint is an independent estimate, never the fallback for both quarters.
Texture2D<float4> previousImage : register(t0);
Texture2D<float4> middleImage   : register(t1);
Texture2D<float4> currentImage  : register(t2);
Texture2D<float2> motionImage   : register(t3);
Texture2D<float4> sceneImage    : register(t4);
RWTexture2D<float4> firstQuarter : register(u0);
RWTexture2D<float4> midpoint     : register(u1);
RWTexture2D<float4> lastQuarter  : register(u2);
SamplerState linearEdge : register(s0);
cbuffer Frame : register(b0) {
    float2 invSize;
    float2 motionToUV;
    uint2 fieldSize;
    float2 cancelJitter;
    uint2 size;
    uint separateScene;
};

float2 velocity(float2 uv) {
    // Never filter a foreground vector with a fast-moving background, or
    // fetch padding beyond the active motion subrectangle.
    uint2 p = min(uint2(saturate(uv) * fieldSize), fieldSize - 1);
    float2 v = motionImage.Load(int3(p, 0)).xy * motionToUV + cancelJitter;
    return all(abs(v) < 0.5) ? v : float2(0, 0);
}

float difference(float3 a, float3 b) {
    float3 delta = abs(a - b) / (1 + abs(a) + abs(b));
    return max(max(delta.r, delta.g), delta.b);
}

bool visible(float2 uv) {
    // Leave a small tolerance for rounding at the first and last texel.
    float2 margin = 0.499 * invSize;
    return all(uv >= margin) && all(uv <= 1 - margin);
}

float pixels(float2 delta) {
    float2 p = abs(delta * size);
    return max(p.x, p.y);
}

// A projected position can cross a silhouette and pick up a vector from
// another surface. Allow small subpixel errors and perspective gradients.
bool crossesEdge(float2 v, float2 sampled) {
    return pixels(sampled - v) > 1.5 + 0.08 * pixels(v);
}

float4 reconstruct(float2 uv, float2 seed, float t, float4 nativeMid, float4 here) {
    // If the background's trajectory lands on a foreground object, taking
    // that object's motion would project a second copy of it into the scene.
    float2 candidate = velocity(uv - (1 - t) * seed);
    bool coveredNow = crossesEdge(seed, candidate);
    float2 v = coveredNow ? seed : candidate;
    float2 before = uv + t * v;
    float2 after = uv - (1 - t) * v;

    // The motion field is current-to-previous. Probe it at the earlier
    // position as a silhouette check for disocclusions, not as forward flow.
    bool oldOK = visible(before) && !crossesEdge(v, velocity(before));
    bool newOK = visible(after) && !coveredNow;
    if (!oldOK && !newOK) return here;
    float4 a = previousImage.SampleLevel(linearEdge, before, 0);
    float4 b = sceneImage.SampleLevel(linearEdge, after, 0);
    // Reject a hidden endpoint for *all* phases, including when the native
    // midpoint matches that same hidden surface.
    if (!oldOK) return b;
    if (!newOK) return a;

    float mismatch = difference(a.rgb, b.rgb);
    float reject = smoothstep(0.035, 0.12, mismatch);
    // Only the current endpoint has a measured backward path. During
    // motion, an inconsistent old lookup may contain a prior silhouette.
    // A stationary or missing vector instead uses the closer real frame.
    float4 nearest = (t < 0.5 && pixels(v) < 1.0) ? a : b;
    float4 scene = lerp(lerp(a, b, t), nearest, reject);
    if (t == 0.5) {
        // Agreement with just the old pixel can accept a second outline.
        float error = max(difference(nativeMid.rgb, a.rgb), difference(nativeMid.rgb, b.rgb));
        return lerp(nativeMid, scene, smoothstep(0.025, 0.085, error));
    }
    return scene;
}

[numthreads(8, 8, 1)]
void main(uint3 threadId : SV_DispatchThreadID) {
    uint2 pixel = threadId.xy;
    if (any(pixel >= size)) return;
    float2 uv = (pixel + 0.5) * invSize;
    float4 current = currentImage.Load(int3(pixel, 0));
    // Keep the embedded HUD at its current position in all three images.
    // The history and the warped scene samples exclude it when possible.
    float4 here = sceneImage.Load(int3(pixel, 0));
    if (separateScene && difference(current.rgb, here.rgb) > 0.015) {
        firstQuarter[pixel] = current;
        midpoint[pixel] = current;
        lastQuarter[pixel] = current;
        return;
    }
    float4 mid = middleImage.Load(int3(pixel, 0));
    float2 v = velocity(uv);
    firstQuarter[pixel] = reconstruct(uv, v, 0.25, mid, here);
    midpoint[pixel] = reconstruct(uv, v, 0.5, mid, here);
    lastQuarter[pixel] = reconstruct(uv, v, 0.75, mid, here);
}
