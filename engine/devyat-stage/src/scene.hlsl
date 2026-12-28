// The shader of SceneCompositor.swift: a rectangle with round corners and a soft edge, or a shadow. It writes
// premultiplied colors. Every picture counts as opaque, since a camera leaves its alpha empty.

cbuffer Quad : register(b0)
{
    float4 dest;
    float4 crop;
    float4 color;
    float2 target;
    float radius;
    float opacity;
    float mirror;
    float mode; // 0 a color, 1 a picture, 2 a shadow
    float feather;
    float blur;
};

Texture2D<float4> picture : register(t0);
SamplerState smooth : register(s0);

struct Corner
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
    float2 local : TEXCOORD1;
};

Corner vertex_main(uint id : SV_VertexID)
{
    float2 corner = float2(id & 1, id >> 1);
    float2 pixel = dest.xy + corner * dest.zw;
    float u = mirror > 0.5 ? 1.0 - corner.x : corner.x;
    Corner result;
    result.position = float4(pixel.x / target.x * 2.0 - 1.0, 1.0 - pixel.y / target.y * 2.0, 0.0, 1.0);
    result.uv = crop.xy + float2(u, corner.y) * crop.zw;
    result.local = corner * dest.zw;
    return result;
}

float rounded_box(float2 p, float2 half_size, float r)
{
    float2 d = abs(p) - (half_size - r);
    return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r;
}

float4 pixel_main(Corner input) : SV_Target
{
    float2 half_size = dest.zw * 0.5;
    float2 p = input.local - half_size;
    float4 sampled = picture.Sample(smooth, input.uv);
    if (mode > 1.5)
    {
        float2 inner = max(half_size - blur, 1.0);
        float r = radius * 2.0 * min(inner.x, inner.y);
        float alpha = (1.0 - smoothstep(-blur, blur, rounded_box(p, inner, r))) * opacity;
        return float4(color.rgb * alpha, alpha);
    }
    float3 rgb = mode > 0.5 ? sampled.rgb : color.rgb;
    float alpha = mode > 0.5 ? 1.0 : color.a;
    float r = radius * min(dest.z, dest.w);
    if (r > 0.0 || feather > 0.0)
    {
        float edge = rounded_box(p, half_size, r);
        alpha *= feather > 0.0 ? smoothstep(0.0, 1.0, saturate(-edge / max(feather, 0.0001))) : saturate(0.5 - edge);
    }
    alpha *= opacity;
    return float4(rgb * alpha, alpha);
}
