using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

namespace Stalker.Core;

/// <summary>
/// How the engine's JSON is read and written (docs/windows-engine-api.md §5): <c>snake_case</c>, except a preset, which
/// carries the keys of <c>presets.json</c>. A missing key keeps the model's default, one nobody knows is ignored (or kept,
/// where the model has <c>Extra</c>), and a null in something that cannot be null is the default too.
/// </summary>
public static class Wire
{
    public static JsonSerializerOptions Options { get; } = Create();

    static JsonSerializerOptions Create()
    {
        var options = new JsonSerializerOptions
        {
            PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
            DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
            NumberHandling = JsonNumberHandling.Strict,
            TypeInfoResolver = new DefaultJsonTypeInfoResolver { Modifiers = { KeepDefaultsOverNull } },
        };
        options.MakeReadOnly();
        return options;
    }

    /// <summary>The model, or its default when the node is not an object.</summary>
    /// <exception cref="JsonException">A field has another type than the contract's.</exception>
    public static T Read<T>(JsonNode? node) where T : class, new() =>
        node is JsonObject ? node.Deserialize<T>(Options) ?? new T() : new T();

    /// <summary>The list, without its nulls; empty when the node is not a list.</summary>
    public static IReadOnlyList<T> ReadList<T>(JsonNode? node) where T : class =>
        node is JsonArray array ? array.OfType<JsonNode>().Select(item => item.Deserialize<T>(Options)).OfType<T>().ToArray() : [];

    public static JsonObject Write<T>(T value) where T : class => JsonSerializer.SerializeToNode(value, Options)!.AsObject();

    static void KeepDefaultsOverNull(JsonTypeInfo type)
    {
        if (type.Kind != JsonTypeInfoKind.Object) return;
        var nullability = new NullabilityInfoContext();
        object? blank = null;
        foreach (var property in type.Properties)
        {
            if (property.PropertyType.IsValueType)
            {
                if (property is { Set: not null, CustomConverter: null, Get: { } get } && type.CreateObject is { } create)
                    property.CustomConverter = NullIs(property.PropertyType, () => get(blank ??= create()));
                continue;
            }
            if (property.Set is not { } set
                || property.AttributeProvider is not PropertyInfo info
                || nullability.Create(info).WriteState != NullabilityState.NotNull)
                continue;
            property.Set = (target, value) => { if (value is not null) set(target, value); };
        }
    }

    /// <summary>Null for a type that has its own converter, as the enums, or that already admits a null.</summary>
    static JsonConverter? NullIs(Type type, Func<object?> missing)
    {
        if (type == typeof(bool))
            return new DefaultOverNullConverter<bool>((bool)missing()!, (ref Utf8JsonReader reader) => reader.GetBoolean(), (writer, value) => writer.WriteBooleanValue(value));
        if (type == typeof(int))
            return new DefaultOverNullConverter<int>((int)missing()!, (ref Utf8JsonReader reader) => reader.GetInt32(), (writer, value) => writer.WriteNumberValue(value));
        if (type == typeof(long))
            return new DefaultOverNullConverter<long>((long)missing()!, (ref Utf8JsonReader reader) => reader.GetInt64(), (writer, value) => writer.WriteNumberValue(value));
        if (type == typeof(double))
            return new DefaultOverNullConverter<double>((double)missing()!, (ref Utf8JsonReader reader) => reader.GetDouble(), (writer, value) => writer.WriteNumberValue(value));
        return null;
    }
}

/// <summary>A number or a switch whose null is the default of its field.</summary>
sealed class DefaultOverNullConverter<T>(T missing, DefaultOverNullConverter<T>.Reader read, Action<Utf8JsonWriter, T> write) : JsonConverter<T>
    where T : struct
{
    public delegate T Reader(ref Utf8JsonReader reader);

    public override bool HandleNull => true;

    public override T Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) =>
        reader.TokenType == JsonTokenType.Null ? missing : read(ref reader);

    public override void Write(Utf8JsonWriter writer, T value, JsonSerializerOptions options) => write(writer, value);
}

/// <summary>The value an enum takes for a name nobody knows; without it, its first one.</summary>
[AttributeUsage(AttributeTargets.Field)]
public sealed class UnknownNameAttribute : Attribute;

/// <summary>The names an enum has in files and in the engine (<see cref="JsonStringEnumMemberNameAttribute"/>), in order.</summary>
public static class WireNames<T> where T : struct, Enum
{
    static readonly (T Value, string Name)[] Entries = typeof(T).GetFields(BindingFlags.Public | BindingFlags.Static)
        .Select(field => ((T)field.GetValue(null)!, field.GetCustomAttribute<JsonStringEnumMemberNameAttribute>()?.Name ?? field.Name))
        .ToArray();

    /// <summary>What an unknown name reads as.</summary>
    public static T Unknown { get; } = typeof(T).GetFields(BindingFlags.Public | BindingFlags.Static)
        .Where(field => field.IsDefined(typeof(UnknownNameAttribute)))
        .Select(field => (T)field.GetValue(null)!)
        .FirstOrDefault();

    /// <summary>Every value, in the order the interface shows them.</summary>
    public static IReadOnlyList<T> All { get; } = Entries.Select(entry => entry.Value).ToArray();

    public static string Name(T value) =>
        Entries.FirstOrDefault(entry => EqualityComparer<T>.Default.Equals(entry.Value, value)).Name
        ?? throw new ArgumentOutOfRangeException(nameof(value));

    public static T? Parse(string? name)
    {
        foreach (var (value, known) in Entries)
            if (known == name) return value;
        return null;
    }
}

/// <summary>An enum by its <see cref="WireNames{T}"/>. A name it does not know, or anything that is not text, is the default.</summary>
public sealed class WireEnumConverter<T> : JsonConverter<T> where T : struct, Enum
{
    public override bool HandleNull => true;

    public override T Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options)
    {
        if (reader.TokenType == JsonTokenType.String) return WireNames<T>.Parse(reader.GetString()) ?? WireNames<T>.Unknown;
        reader.Skip();
        return WireNames<T>.Unknown;
    }

    public override void Write(Utf8JsonWriter writer, T value, JsonSerializerOptions options) =>
        writer.WriteStringValue(WireNames<T>.Name(value));
}
