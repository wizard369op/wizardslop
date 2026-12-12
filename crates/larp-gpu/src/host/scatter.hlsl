// One group owns each exact four-byte-aligned region of a disjoint copy run.
// Pack complete vectors first. Leave every byte between regions alone.
ByteAddressBuffer source : register(t0);
StructuredBuffer<uint4> ranges : register(t1);
RWByteAddressBuffer result : register(u0);

[numthreads(32, 1, 1)]
void scatter(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint3 region = ranges[group.x].xyz;
    for (uint p = lane * 16; p + 16 <= region.z; p += 512) {
        result.Store4(region.y + p, source.Load4(region.x + p));
    }
    if (lane * 4 < (region.z & 15)) {
        uint k = (region.z & ~15u) + lane * 4;
        result.Store(region.y + k, source.Load(region.x + k));
    }
}
