using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nu9ve.WinUI.Controls;
using Devyat.Core;
using Devyat.Platform;
using Devyat.Settings;
using System.ComponentModel;

namespace Devyat.IconPanel;

/// <summary>
/// What the panel shows, one thing at a time as the Mac's (<c>Panel.swift</c>): what to record, the recording, and the session
/// just saved (<see cref="DevyatState.Face"/>). It reads <see cref="DevyatState"/> while it is on screen and holds nothing of
/// its own but what somebody is typing.
/// </summary>
sealed class PanelView
{
    /// <summary>The names of the projects come from nüün, which takes its time.</summary>
    static readonly TimeSpan ProjectsAge = TimeSpan.FromMinutes(5);
    static TimeSpan? projectsAskedAt;

    readonly AppServices services;
    readonly RecentNotes notes;
    readonly PresetEditor editor;
    readonly SourcesList sources;
    readonly ProblemPart readyProblem, savedProblem;
    readonly ProjectFields project;
    readonly NotesSection notesSection;
    readonly ReadyFace ready;
    readonly RecordingFace recording;
    readonly SavedFace saved;
    PanelFace? face;
    bool isOnScreen, isQueued;

    public PanelView(AppServices services, RecentNotes notes, ITrayActions actions, Action askRetitle)
    {
        this.services = services;
        this.notes = notes;
        editor = PresetEditor.Of(services);
        sources = SourcesList.Of(services);
        project = new ProjectFields(services);
        notesSection = new NotesSection(services, notes, actions);
        readyProblem = new(services);
        savedProblem = new(services);
        ready = new(services, readyProblem);
        recording = new(services);
        saved = new(services, savedProblem, askRetitle);
        Root = new StackPanel { Padding = new Thickness(20), Children = { ready.Root, recording.Root, saved.Root } };
        Update(isOpening: true);
    }

    public StackPanel Root { get; }

    // On screen

    public void Shown()
    {
        if (isOnScreen) return;
        isOnScreen = true;
        services.State.PropertyChanged += OnState;
        editor.Changed += Queue;
        sources.Changed += Queue;
        notes.Changed += notesSection.Fill;
        Update(isOpening: true);
        notesSection.Fill();
        // What may have changed outside while it was closed.
        if (!services.State.IsConnected) return;
        sources.Refresh();
        services.Run(client => client.RecoveryRefreshAsync());
        AskProjects(services);
    }

    /// <summary>Without nüün there are no suggestions, and nobody asked for them: it says nothing.</summary>
    public static async void AskProjects(AppServices services)
    {
        if (projectsAskedAt is { } at && GlobalHotKeys.Now - at < ProjectsAge) return;
        projectsAskedAt = GlobalHotKeys.Now;
        try { await services.Client.ProjectsRefreshAsync(); }
        catch (OperationCanceledException) { }
        catch (Nu9ve.Engine.EngineException) { }
    }

    public void Hidden()
    {
        if (!isOnScreen) return;
        isOnScreen = false;
        services.State.PropertyChanged -= OnState;
        editor.Changed -= Queue;
        sources.Changed -= Queue;
        notes.Changed -= notesSection.Fill;
        recording.Rest();
    }

    public Task FlushAsync() => project.FlushAsync();

    /// <summary>The main button of the face.</summary>
    Control Main => face switch { PanelFace.Recording => recording.Main, PanelFace.Saved => saved.Main, _ => ready.Main };

    public void Focus(FocusState how) => Main.Focus(how);

    /// <summary>Enter, where no control takes it.</summary>
    public void Press()
    {
        if (face == PanelFace.Saved) services.Shell.Reveal(services.State.LastSession?.Path ?? "");
        else services.Shell.TogglePrimary(ActionSources.Panel);
    }

    void OnState(object? sender, PropertyChangedEventArgs change) => Queue();

    /// <summary>One change of the engine notifies many times, and one drawing is enough.</summary>
    void Queue()
    {
        if (isQueued) return;
        isQueued = services.Dispatcher.TryEnqueue(() =>
        {
            isQueued = false;
            if (isOnScreen) Update(isOpening: false);
        });
    }

    void Update(bool isOpening)
    {
        var state = services.State;
        var isAnother = face != state.Face;
        if (isAnother) Turn(state.Face);
        ready.Update(state, isOpening || face != PanelFace.Ready);
        recording.Update(state, isOnScreen && face == PanelFace.Recording, isOpening);
        saved.Update(state, isOpening || face != PanelFace.Saved);
        readyProblem.Update(isOpening || face != PanelFace.Ready);
        savedProblem.Update(isOpening || face != PanelFace.Saved);
        project.Update(isOpening);
        notesSection.Update();
        // What had the keyboard is not there any more.
        if (isAnother && isOnScreen && !isOpening) Focus(FocusState.Programmatic);
    }

    void Turn(PanelFace next)
    {
        face = next;
        PanelUI.Show(ready.Root, next == PanelFace.Ready);
        PanelUI.Show(recording.Root, next == PanelFace.Recording);
        PanelUI.Show(saved.Root, next == PanelFace.Saved);
        if (next == PanelFace.Saved) return;
        // The project and the notes are the same in both: what is being typed goes along.
        var (from, to) = next == PanelFace.Recording ? (ready.Places, recording.Places) : (recording.Places, ready.Places);
        from.Project.Child = from.Note.Child = null;
        (to.Project.Child, to.Note.Child) = (project.Root, notesSection.Root);
    }
}
