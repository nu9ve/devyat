using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;

namespace Stalker.Settings.Parts;

/// <summary>An on/off setting, with «Sí» or «No» beside the switch.</summary>
public sealed class SwitchRow : SettingRow
{
    readonly ToggleSwitch toggle;
    bool value;

    public SwitchRow(string label, Action<bool> changed, string? help = null, string? info = null)
        : this(label, new ToggleSwitch { OnContent = "Sí", OffContent = "No", MinWidth = 0 }, changed, help, info) { }

    SwitchRow(string label, ToggleSwitch toggle, Action<bool> changed, string? help, string? info)
        : base(label, toggle, help, info, staysBeside: true)
    {
        this.toggle = toggle;
        toggle.FontFamily = ThemeService.Current.UiFont;
        toggle.Toggled += (_, _) =>
        {
            if (toggle.IsOn == value) return;
            value = toggle.IsOn;
            changed(value);
        };
    }

    public void Set(bool isOn)
    {
        value = isOn;
        toggle.IsOn = isOn;
    }
}
