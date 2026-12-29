// The brightest colour of a picture.
// What a screen says it can show is not what is on it.
Texture2D<uint4> source : register(t0);
RWByteAddressBuffer result : register(u0);
cbuffer Dimensions : register(b0) { uint2 size; uint2 padding; };
groupshared uint peak;

[numthreads(16, 16, 1)]
void main(uint3 position : SV_DispatchThreadID, uint index : SV_GroupIndex) {
  if (index == 0) { peak = 0; }
  GroupMemoryBarrierWithGroupSync();
  uint value = 0;
  if (all(position.xy < size)) {
    uint4 raw = source.Load(int3(position.xy, 0));
    // What is no number, or endless, is not a colour that somebody meant.
    if (all((raw & 0x7c00) != 0x7c00)) {
      float3 rgb = f16tof32(raw.rgb);
      float maximum = max(rgb.r, max(rgb.g, rgb.b));
      if (maximum > 0.0) { value = asuint(maximum); }
    }
  }
  InterlockedMax(peak, value);
  GroupMemoryBarrierWithGroupSync();
  if (index == 0) { result.InterlockedMax(0, peak); }
}
