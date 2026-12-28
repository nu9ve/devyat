import Foundation
import Nu9veJSON
import Nu9veTheme

/// Stalker's identity in the suite theme (nu9ve-theme-v1 §7): «Девять», «nueve» in Russian
/// (*dévyat'*), which also nods to Tarkovsky's *Stalker*. Only the visual identity: the app is
/// still called Stalker. Direction: constructivism (red, black and cream, diagonals, condensed
/// grotesque) and the film's «zone» (green and sepia). No political symbols, by the same rule
/// that keeps the Swiss cross out of nüün.
///
/// `Nu9veTheme` has no colors of its own: each app declares its presets, so adopting the package
/// never changes another app's look.
public enum StalkerTheme {
    /// The identity's name, shown in Appearance and About.
    public static let identityName = "Девять"
    public static let identityTranscription = "dévyat'"

    /// Constructivist red, the default seed.
    public static let defaultPreset = presets[0]

    /// Cyrillic names carry a translated accessibility label (§7).
    public static let presets = [
        ThemePreset(id: "krasny", hex: "#C8102E"),
        ThemePreset(id: "zona", hex: "#5E7A4A"),
        ThemePreset(id: "sepia", hex: "#A0784A"),
        ThemePreset(id: "beton", hex: "#8C8C88"),
    ]

    /// Name shown on the chip, in the identity's script.
    public static func name(_ preset: ThemePreset) -> String {
        switch preset.id {
        case "zona": "Зона"
        case "sepia": "Сепия"
        case "beton": "Бетон"
        default: "Красный"
        }
    }

    /// What VoiceOver reads and the tooltip says.
    public static func label(_ preset: ThemePreset) -> String {
        switch preset.id {
        case "zona": "Zona (verde)"
        case "sepia": "Sepia"
        case "beton": "Hormigón (gris)"
        default: "Rojo constructivista"
        }
    }
}

/// The stored theme (nu9ve-theme-v1 §4): one `AppearanceRecord` of the core, read field by field (an unknown value
/// takes that field's default and never resets the rest) and written as canonical JSON under one defaults key.
/// Until build 23 Stalker kept five loose keys; `load` moves them into the record once and removes them.
public enum StalkerAppearanceRecord {
    /// The key of the record in the app's defaults (the QA domain in QA mode).
    public static let key = "theme.appearance"
    /// The loose keys of build 23 and before, in this order: mode, skin, base, era, icon.
    public static let legacyKeys = ["theme.mode", "theme.skin", "theme.base", "theme.era", "theme.icon"]

    /// Stalker's identity (§7): Cristal with the constructivist red; everything else as §4 sets it («Con tu color»).
    public static let defaults = AppearanceRecord(skin: ThemeSkin.glass.rawValue, base: StalkerTheme.defaultPreset.color)
    /// Every catalog skin is offered.
    public static let reading = AppearanceRecord.Reading(defaults: defaults, skins: ThemeSkin.allCases)

    /// The record in these bytes; nil or anything unreadable gives the defaults.
    public static func read(_ data: Data?) -> AppearanceRecord { AppearanceRecord(data: data, reading: reading) }

    /// The record the loose keys described, with the record's own field-by-field rules.
    public static func fromLegacy(mode: String?, skin: String?, base: String?, era: String?, icon: String?) -> AppearanceRecord {
        var fields = JSONObject()
        for (name, value) in [("mode", mode), ("skin", skin), ("base", base), ("era", era), ("icon", icon)] {
            if let value { fields[name] = .string(value) }
        }
        return AppearanceRecord(json: .object(fields), reading: reading)
    }

    /// The saved record. The first time, with no record yet and any loose key saved, it writes the record from
    /// them and then removes them, so the person's choice survives and is read from one place from then on.
    @discardableResult
    public static func load(from store: UserDefaults) -> AppearanceRecord {
        if let data = store.data(forKey: key) { return read(data) }
        let legacy = legacyKeys.map { store.string(forKey: $0) }
        guard legacy.contains(where: { $0 != nil }) else { return defaults }
        let record = fromLegacy(mode: legacy[0], skin: legacy[1], base: legacy[2], era: legacy[3], icon: legacy[4])
        store.set(record.data, forKey: key)
        if store.data(forKey: key) == record.data { legacyKeys.forEach(store.removeObject(forKey:)) }
        return record
    }
}

extension AppearanceRecord {
    /// The catalog skin Stalker draws: its own skins are none, so anything else is Cristal.
    public var themeSkin: ThemeSkin { catalogSkin ?? .glass }
}
