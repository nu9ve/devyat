using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Windows.Storage.Streams;
using Rectangle = Microsoft.UI.Xaml.Shapes.Rectangle;

namespace Stalker.Settings.Parts;

/// <summary>A picture as wide as its place, with frames over it in 0…1: one in the accent and the rest dashed with their name.</summary>
public sealed class FramedPicture : Part
{
    readonly Image image = new() { Stretch = Stretch.Fill };
    readonly Canvas frames = new() { IsHitTestVisible = false };
    readonly Grid area = new();
    double ratio;
    RectD? marked;
    IReadOnlyList<(string Name, RectD Place)> named = [];

    public FramedPicture(string name)
    {
        AutomationProperties.SetName(image, name);
        area.Children.Add(image);
        area.Children.Add(frames);
        area.CornerRadius = new CornerRadius(Math.Min(6, ThemeService.Current.Roles.Skin.PanelRadius()));
        area.SizeChanged += (_, e) => { if (e.NewSize.Width != e.PreviousSize.Width) Draw(); };
        Body = area;
    }

    public bool HasPicture => ratio > 0;

    /// <summary>Another picture; false when it cannot be read.</summary>
    public async Task<bool> ShowAsync(byte[] jpeg, int width, int height, RectD? highlight)
    {
        if (jpeg.Length == 0 || width <= 0 || height <= 0) return false;
        var picture = new BitmapImage();
        try
        {
            using var stream = new InMemoryRandomAccessStream();
            using (var writer = new DataWriter(stream.GetOutputStreamAt(0)))
            {
                writer.WriteBytes(jpeg);
                await writer.StoreAsync();
            }
            await picture.SetSourceAsync(stream);
        }
        catch (System.Runtime.InteropServices.COMException) { return false; }
        image.Source = picture;
        ratio = (double)height / width;
        marked = highlight;
        Draw();
        return true;
    }

    public void Frames(IReadOnlyList<(string Name, RectD Place)> places)
    {
        named = places;
        Draw();
    }

    /// <summary>Draws the frames again, also after a change of color.</summary>
    public void Draw()
    {
        frames.Children.Clear();
        var width = area.ActualWidth;
        if (ratio <= 0 || width <= 0) return;
        var height = width * ratio;
        image.Height = frames.Height = height;
        var theme = ThemeService.Current;
        if (marked is { } place)
        {
            Put(new Rectangle { Stroke = theme.Brush("accent"), StrokeThickness = 2, Fill = new SolidColorBrush(theme.Brush("accent").Color) { Opacity = 0.12 } }, place);
        }
        foreach (var (name, view) in named)
        {
            Put(new Rectangle { Stroke = theme.Brush("info"), StrokeThickness = 1.5, StrokeDashArray = new DoubleCollection { 4, 2 } }, view);
            var label = new Border
            {
                Background = theme.Brush("surface"), Padding = new Thickness(4, 0, 4, 1), MaxWidth = Math.Max(24, view.Width * width),
                Child = UI.Text(name, TextRole.Label),
            };
            ((TextBlock)label.Child).TextWrapping = TextWrapping.NoWrap;
            ((TextBlock)label.Child).TextTrimming = TextTrimming.CharacterEllipsis;
            Canvas.SetLeft(label, view.X * width);
            Canvas.SetTop(label, view.Y * height);
            frames.Children.Add(Notes.Silent(label));
        }

        void Put(Rectangle frame, RectD where)
        {
            frame.Width = Math.Max(2, where.Width * width);
            frame.Height = Math.Max(2, where.Height * height);
            Canvas.SetLeft(frame, where.X * width);
            Canvas.SetTop(frame, where.Y * height);
            frames.Children.Add(Notes.Silent(frame));
        }
    }
}
