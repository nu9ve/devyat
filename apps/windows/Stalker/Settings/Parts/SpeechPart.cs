using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.Theme;
using Nu9ve.WinUI;
using Nu9ve.WinUI.Controls;
using Stalker.Core;

namespace Stalker.Settings.Parts;

/// <summary>
/// What turns the notes into text: the model that is there, the ones that can be installed, with what each downloads, or how
/// the download goes. Nothing is downloaded until its button is pressed.
/// </summary>
public sealed class SpeechPart : Part
{
    const string Why = "Para pasar tus notas a texto falta un modelo de voz. Corre en esta computadora: ni el audio ni el texto salen de ella. "
        + "Lo comparten las apps de la suite, y las notas que se quedaron sin texto lo reciben también.";

    readonly Action<string> install;
    readonly Action cancel;
    readonly ValueRow ready = new("Voz a texto");
    readonly TextBlock downloaded = Notes.Muted("");
    ProgressBar? bar;
    string? shown;

    public SpeechPart(Action<string> install, Action cancel)
    {
        (this.install, this.cancel) = (install, cancel);
        AutomationProperties.SetLiveSetting(downloaded, AutomationLiveSetting.Polite);
    }

    public void Show(SpeechState speech)
    {
        // The download moves inside the same picture; anything else is another.
        var key = string.Join('|', [speech.State, speech.Model ?? "", speech.Installing ?? "", speech.Problem ?? "",
            .. speech.Models.Select(model => $"{model.Id}:{model.DownloadBytes}")]);
        if (key != shown)
        {
            shown = key;
            Body = Build(speech);
        }
        if (speech.State != SpeechStates.Installing || bar is null) return;
        bar.IsIndeterminate = speech.Total is null;
        bar.Value = speech.Total is > 0 and { } all ? (double)speech.Done / all : 0;
        downloaded.Text = speech.Total is { } total ? $"{StalkerText.Megabytes(speech.Done)} de {StalkerText.Megabytes(total)}" : "Preparando la descarga…";
    }

    UIElement Build(SpeechState speech)
    {
        bar = null;
        switch (speech.State)
        {
            case SpeechStates.Ready:
                ready.Set($"{Title(speech, speech.Model)}, en esta computadora");
                return ready.Root;
            case SpeechStates.Installing:
                bar = UI.Meter(0, "Descarga del modelo de voz", "accent");
                (downloaded.Parent as Panel)?.Children.Remove(downloaded);
                return UI.Column(6, UI.Text($"Descargando {Title(speech, speech.Installing)}", TextRole.Body, 13), bar, downloaded,
                    UI.Button("Cancelar la descarga", cancel));
            case SpeechStates.Missing:
                var column = UI.Column(8, Notes.Banner(speech.Problem is null ? BannerRole.Info : BannerRole.Warning,
                    speech.Problem is { } problem ? $"No se pudo instalar el modelo de voz: {problem}" : Why));
                foreach (var model in speech.Models.OrderByDescending(model => model.Default))
                    column.Children.Add(UI.Button($"Instalar {model.Title} ({StalkerText.Megabytes(model.DownloadBytes)})", () => install(model.Id), prominent: model.Default));
                return column;
            default:
                return Notes.Banner(speech.Problem is null ? BannerRole.Info : BannerRole.Warning, speech.State switch
                {
                    SpeechStates.OldAgent => "Las notas se guardan con su audio. El agente de la suite que está corriendo todavía no pasa voz a texto: hace falta el 0.21.0.",
                    SpeechStates.Unsupported => "Las notas se guardan con su audio. La suite no tiene un modelo de voz que corra en esta computadora.",
                    SpeechStates.Failed => $"Las notas se guardan con su audio. El agente de la suite no contestó sobre la voz a texto: {speech.Problem}",
                    _ => "Las notas se guardan con su audio. Para pasarlas a texto hace falta el agente de la suite, que no está corriendo.",
                });
        }
    }

    static string Title(SpeechState speech, string? id) => speech.Models.FirstOrDefault(model => model.Id == id)?.Title ?? id ?? "";
}
