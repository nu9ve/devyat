using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;

namespace Stalker.Settings.Parts;

/// <summary>A number on a slider, with its value written. It says each step of the drag: who hears it groups them.</summary>
public sealed class SliderRow : SettingRow
{
    readonly Slider slider;
    readonly TextBlock written;
    readonly Func<double, string> format;
    double value;
    bool isSetting;

    /// <param name="format">The value with its unit, as it is written.</param>
    public SliderRow(string label, double minimum, double maximum, double step, Func<double, string> format, Action<double> changed,
        string? help = null, string? info = null)
        : this(label, new Slider { Minimum = minimum, Maximum = maximum, StepFrequency = step, SmallChange = step, LargeChange = step * 5 },
            UI.Text("", TextRole.Muted, 13), format, changed, help, info) { }

    SliderRow(string label, Slider slider, TextBlock written, Func<double, string> format, Action<double> changed, string? help, string? info)
        : base(label, Together(slider, written), help, info)
    {
        this.slider = slider;
        this.written = written;
        this.format = format;
        AutomationProperties.SetName(slider, label);
        AutomationProperties.SetHelpText(slider, help ?? "");
        value = slider.Minimum;
        slider.Value = value;
        written.Text = format(value);
        slider.ValueChanged += (_, e) =>
        {
            // A value between two steps, from elsewhere, stays as it is until the person moves it.
            if (isSetting) return;
            var step = slider.StepFrequency;
            var next = Math.Clamp(Math.Round(e.NewValue / step, MidpointRounding.AwayFromZero) * step, slider.Minimum, slider.Maximum);
            if (Math.Abs(next - value) < step / 100) return;
            value = next;
            Write();
            changed(next);
        };
    }

    public void Set(double number)
    {
        number = double.IsFinite(number) ? Math.Clamp(number, slider.Minimum, slider.Maximum) : slider.Minimum;
        if (number.Equals(value)) return;
        value = number;
        isSetting = true;
        slider.Value = number;
        isSetting = false;
        Write();
    }

    void Write()
    {
        written.Text = format(value);
        AutomationProperties.SetItemStatus(slider, written.Text);
    }

    static StackPanel Together(Slider slider, TextBlock written)
    {
        slider.Width = 180;
        slider.IsThumbToolTipEnabled = false;
        slider.FontFamily = ThemeService.Current.UiFont;
        written.MinWidth = 72;
        written.TextAlignment = TextAlignment.Right;
        written.TextWrapping = TextWrapping.NoWrap;
        AutomationProperties.SetAccessibilityView(written, AccessibilityView.Raw);
        return UI.Row(8, slider, written);
    }
}
