namespace Stalker.Overlays;

/// <summary>
/// The wave (<c>GlassSweep.swift</c>'s kernel, in HLSL): behind the crest <c>Inner</c>, ahead of it <c>Outer</c>. Near the
/// crest the screen is pushed along the way it travels, as by a lens; a pale line runs at the front, the crest's color
/// just behind it, and a wake that deepens and thins towards where it came from. It also leans the screen in towards the
/// point before the wave leaves, which on the Mac is a filter of its own.
/// </summary>
internal static class SweepShader
{
    static Task<byte[]?>? compiled;

    /// <summary>Compiled once, off the interface's thread; null when this PC cannot.</summary>
    public static Task<byte[]?> CodeAsync() => compiled ??= Task.Run(() => OverlayNative.CompilePixelShader(Source));

    // As a full shader of Direct2D wants it: its inputs in this order, and constants that Win2D finds by name.
    const string Source = """
        Texture2D Inner : register(t0);
        Texture2D Outer : register(t1);
        SamplerState InnerSampler : register(s0);
        SamplerState OuterSampler : register(s1);

        cbuffer Constants : register(b0)
        {
            float2 extent; float2 origin;
            float2 dir; float radius; float width;
            float3 front; float strength;
            float3 crest; float wakeAmount;
            float3 wakeColor; float lineAmount;
            float bendAmount; float hard; float wobble; float time;
            float bloom; float prism; float lean; float leanRadius;
        };

        // How far to move to read at q, without leaving the screen.
        float2 Within(float2 p, float2 q) { return clamp(q, float2(0.5, 0.5), extent - 0.5) - p; }

        // The point of the screen seen at q once it leans in.
        float2 Leaned(float2 q)
        {
            float2 v = q - origin;
            float pull = saturate(1.0 - length(v) / leanRadius);
            return origin + v * (1.0 + lean * pull * pull);
        }

        float3 InnerAt(float2 offset, float4 uv) { return Inner.Sample(InnerSampler, uv.xy + offset * uv.zw).rgb; }
        float3 OuterAt(float2 offset, float4 uv) { return Outer.Sample(OuterSampler, uv.xy + offset * uv.zw).rgb; }

        float4 main(float4 position : SV_POSITION, float4 scene : SCENE_POSITION, float4 uv0 : TEXCOORD0, float4 uv1 : TEXCOORD1) : SV_Target
        {
            float2 p = scene.xy;
            float2 v = p - origin;
            bool ring = dot(dir, dir) < 0.5;
            float len = length(v);
            float d = ring ? len : dot(v, dir);
            float2 n = ring ? (len > 0.001 ? v / max(len, 0.001) : float2(0, 0)) : dir;
            // A crystal, not a circle: the front swells and gives along the way round, and the shape drifts as it grows.
            float a = ring ? (len > 0.001 ? atan2(v.y, v.x) : 0) : dot(v, float2(-dir.y, dir.x)) / (width * 6.0);
            float lobes = sin(3.0 * a + time * 1.7) * 0.5 + sin(5.0 * a - time * 2.3 + 1.3) * 0.3 + sin(8.0 * a + time * 3.1 + 2.1) * 0.2;
            float x = clamp((d - radius * (1.0 + wobble * lobes) - wobble * width * 1.5 * lobes) / width, -60.0, 60.0);
            float bend = strength * bendAmount * width * exp(-x * x * 1.2) * (x < 0 ? -1.0 : 1.0);
            // Refraction splits the colors at the crest, as a prism does.
            float2 qr = p - n * bend * (1.0 + prism);
            float2 qg = p - n * bend;
            float2 qb = p - n * bend * (1.0 - prism);
            float3 inside = float3(InnerAt(Within(p, qr), uv0).r, InnerAt(Within(p, qg), uv0).g, InnerAt(Within(p, qb), uv0).b);
            float3 outside = float3(OuterAt(Within(p, Leaned(qr)), uv1).r, OuterAt(Within(p, Leaned(qg)), uv1).g, OuterAt(Within(p, Leaned(qb)), uv1).b);
            float edge = lerp(0.6, 0.01, hard);
            float behind = smoothstep(0.0, 1.0, (edge - x) / (2.0 * edge));
            float3 page = lerp(outside, inside, behind);
            bool flat = hard > 0.5;
            float c = (x + 0.5) / 0.55;
            float core = flat ? (x >= -0.9 && x <= 0.0 ? 1.0 : 0.0) : exp(-c * c);
            float f = (x - 0.05) / 0.12;
            float bright = flat ? (x >= 0.0 && x <= 0.12 ? 1.0 : 0.0) : exp(-f * f);
            float wake = x < 0.0 ? exp(x / 1.3) * (1.0 - core) : 0.0;
            float haze = x > 0.0 && !flat ? exp(-x / 0.8) * 0.12 : 0.0;
            float t = saturate(-x * 0.5);
            float3 tone = lerp(front, crest, smoothstep(0.0, 0.25, t));
            tone = lerp(tone, wakeColor, smoothstep(0.25, 1.0, t));
            float s = flat ? 1.0 : strength;
            float alpha = saturate(core * lerp(0.7, 1.0, hard) + wake * wakeAmount) * s;
            float3 color = page * (1.0 - haze * strength);
            color = lerp(color, tone, alpha * lerp(0.7, 1.0, hard));
            color = lerp(color, front, saturate(bright * lineAmount * s));
            // Bloom: light spills from the crest both ways, added as light is, never covering the screen.
            float g = (x + 0.3) / 1.6;
            float glow = exp(-g * g) * bloom * s;
            color = color + (crest * 0.6 + front * 0.4) * glow * (1.0 - color * 0.6);
            return float4(saturate(color), 1.0);
        }
        """;
}
