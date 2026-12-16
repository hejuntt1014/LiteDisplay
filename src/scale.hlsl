cbuffer Geometry : register(b0) {
    uint2 origin;
    uint2 sourceSize;
    uint2 destinationSize;
    uint2 reserved;
};
Texture2D<float4> sourceImage : register(t0);
RWTexture2D<float4> preview : register(u0);
[numthreads(8, 8, 1)]
void main(uint3 tid : SV_DispatchThreadID) {
    if (any(tid.xy >= destinationSize)) return;
    uint2 p = origin + (tid.xy * sourceSize) / destinationSize;
    preview[tid.xy] = sourceImage.Load(int3(p, 0));
}
