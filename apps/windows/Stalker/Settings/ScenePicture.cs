using System.Diagnostics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Engine;
using Nu9ve.Theme;
using Nu9ve.WinUI.Controls;
using Stalker.Core;
using Stalker.Settings.Parts;

namespace Stalker.Settings;

/// <summary>
/// The scene as it comes out, live between <see cref="Start"/> and <see cref="Stop"/>. Asking for it keeps the camera on, so
/// only a page in view does. Each picture is asked for after the last one came.
/// </summary>
sealed class ScenePicture : Part
{
    /// <summary>Between two pictures, under the 15 a second the engine gives; and after one that failed.</summary>
    static readonly TimeSpan Period = TimeSpan.FromMilliseconds(80), Retry = TimeSpan.FromSeconds(2);

    readonly AppServices services;
    readonly FramedPicture picture = new("La escena, como sale") { IsVisible = false };
    readonly TextBlock words = Notes.Muted("Abriendo la cámara…");
    int turn;

    public ScenePicture(AppServices services)
    {
        this.services = services;
        Body = UI.Column(6, picture.Root, words);
    }

    public void Start() => _ = RunAsync(++turn);

    /// <summary>The engine lets the camera go a little after the last one.</summary>
    public void Stop() => turn++;

    /// <summary>Until it is stopped, nothing gets out of here: what goes wrong is said in the page.</summary>
    async Task RunAsync(int mine)
    {
        while (mine == turn)
        {
            var asked = Stopwatch.GetTimestamp();
            var problem = await ShowNextAsync(mine);
            if (mine != turn) return;
            picture.IsVisible = problem is null;
            if (problem is not null && words.Text != problem) words.Text = problem;
            words.Visibility = problem is null ? Visibility.Collapsed : Visibility.Visible;
            var left = (problem is null ? Period : Retry) - Stopwatch.GetElapsedTime(asked);
            await Task.Delay(left > TimeSpan.Zero ? left : TimeSpan.FromMilliseconds(1));
        }
    }

    /// <summary>What went wrong, in words; null with the picture in place.</summary>
    async Task<string?> ShowNextAsync(int mine)
    {
        if (!services.State.IsConnected) return "Sin motor no hay vista previa.";
        try
        {
            var next = await services.Client.ScenePreviewAsync();
            if (mine != turn) return null;
            return await picture.ShowAsync(next.Jpeg, next.Width, next.Height, null) ? null : "La vista previa no se pudo mostrar.";
        }
        catch (OperationCanceledException) { return "La vista previa se interrumpió."; }
        catch (EngineException error) { return StalkerErrors.Text(error); }
    }
}

/// <summary>What the scene lacks, in the page, with the way to Windows' own switch of the camera.</summary>
sealed class SceneProblems : Part
{
    const string Blocked = "Windows no deja a Stalker usar la cámara. Actívala en Privacidad y seguridad › Cámara, también para las apps de escritorio.";

    readonly StackPanel banners = new() { Spacing = 6 };
    IReadOnlyList<string> shown = [];
    bool wasBlocked;

    public SceneProblems()
    {
        Body = banners;
        IsVisible = false;
    }

    public void Set(IReadOnlyList<string> problems, bool isBlocked)
    {
        if (isBlocked == wasBlocked && problems.SequenceEqual(shown)) return;
        (shown, wasBlocked) = (problems, isBlocked);
        banners.Children.Clear();
        if (isBlocked)
            banners.Children.Add(Notes.Banner(BannerRole.Warning, Blocked, "Abrir Configuración de Windows",
                () => _ = Windows.System.Launcher.LaunchUriAsync(DeviceAccess.CameraSettings)));
        foreach (var problem in problems) banners.Children.Add(Notes.Banner(BannerRole.Danger, problem));
        IsVisible = banners.Children.Count > 0;
    }
}
