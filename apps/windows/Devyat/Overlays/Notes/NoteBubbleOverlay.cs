using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Nu9ve.Sound;
using Nu9ve.WinUI;
using Devyat.Core;
using Devyat.Platform;

namespace Devyat.Overlays;

/// <summary>
/// The bubble of a voice note, and the screen behind it. A click anywhere on them ends the note. It rises out of the wave
/// that softens the screen, says what it hears, and goes with another wave; each skin has its own way in. While the screen
/// is recorded it looks the same, and the bubble and the wave go into the video or stay out of it, each by itself.
/// </summary>
internal sealed class NoteBubbleOverlay : IDisposable
{
    /// <summary>With an open list of inputs, the last word waits for the choice.</summary>
    static readonly TimeSpan ChoiceStay = TimeSpan.FromSeconds(15);

    readonly AppServices services;
    readonly OverlayWindow window = new("Nota de voz");
    readonly NoteBackdropOverlay backdrop;
    /// <summary>It scales and fades; its content is drawn again when what it says changes.</summary>
    readonly NamedGrid bubble = new()
    {
        Width = OverlayPlacement.Bubble.Width, Height = OverlayPlacement.Bubble.Height,
        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
    };
    readonly BubbleFlourish flourish = new();
    readonly WaveBars bars = new(WaveBars.OfNote, VoiceBars.NoteTop);
    readonly DispatcherQueueTimer clock, settling;
    readonly OverlayDelay closing, goodbye, settled;

    OverlayDisplay? display;
    NoteWords? words;
    /// <summary>The microphone that beats while it listens.</summary>
    UIElement? live;
    IDisposable? levels;
    Waveform? wave;
    TextBlock? elapsed, transcript;
    IReadOnlyList<MicrophoneChoice>? inputs;
    string heard = "";
    double? startedMsAgo;
    TimeSpan started;
    /// <summary>A note has its bubble, though it may be on its way in or out.</summary>
    bool isOpen, hasArrived, isLeaving;
    int turn;

    public NoteBubbleOverlay(AppServices services)
    {
        this.services = services;
        backdrop = new(services);
        backdrop.Clicked += OnClick;
        backdrop.Covered += () => CoversScreen?.Invoke();
        flourish.HorizontalAlignment = HorizontalAlignment.Center;
        flourish.VerticalAlignment = VerticalAlignment.Center;
        window.Content = new Grid { Children = { flourish, bubble } };
        OverlayAnimation.ScaleFromCenter(bubble);
        bubble.Tapped += (_, args) =>
        {
            if (!OverlayUi.IsInButton(args.OriginalSource, bubble)) OnClick();
        };
        closing = new(services.Dispatcher);
        goodbye = new(services.Dispatcher);
        settled = new(services.Dispatcher);
        clock = Timer(0.25, ShowElapsed);
        // The bars settle into a line while the note is saved, and then it stops.
        settling = Timer(1.0 / 24, () =>
        {
            bars.Settle();
            wave?.Show(bars.Values);
            if (bars.AreAtRest) settling!.Stop();
        });

        DispatcherQueueTimer Timer(double seconds, Action tick)
        {
            var timer = services.Dispatcher.CreateTimer();
            timer.Interval = TimeSpan.FromSeconds(seconds);
            timer.Tick += (_, _) => tick();
            return timer;
        }
    }

    /// <summary>The screen behind the note is covered: what has to stay in view goes over it, and then the bubble.</summary>
    public event Action? CoversScreen;

    bool IsCapturing => OverlayCapture.IsCapturing(services.State.Phase);
    NoteInVideo InVideo => NoteInVideo.Of(services.State.Settings, IsCapturing);

    /// <summary>The state of the notes, the recording or the settings changed.</summary>
    public void Refresh()
    {
        var state = services.State;
        // Without an engine nobody knows how the note ended: nothing says that it was saved.
        if (!state.IsConnected || !state.Settings.NotesBubble)
        {
            CloseNow();
            return;
        }
        switch (state.Notes.Phase)
        {
            case NotePhase.Capturing when !isOpen || isLeaving || closing.IsWaiting:
                Present();
                break;
            case NotePhase.Idle when isOpen && !isLeaving:
                Update();
                if (!closing.IsWaiting) closing.Start(words!.Stay, Leave);
                break;
            default:
                if (isOpen && !isLeaving) Update();
                break;
        }
        if (!isOpen || isLeaving || !hasArrived) return;
        // A recording can start or end during a note.
        backdrop.Follow(IsCapturing, InVideo);
        Reveal();
    }

    /// <summary>On screen, if it may; and only then it listens to the levels.</summary>
    bool Reveal()
    {
        if (!window.TryShow(IsCapturing, InVideo.Bubble))
        {
            levels?.Dispose();
            levels = null;
            return false;
        }
        if (words?.Stage == NoteStage.Listening) levels ??= services.Levels.Subscribe(OnLevels);
        return true;
    }

    /// <summary>Another skin, or other colors.</summary>
    public void Restyle()
    {
        if (isOpen && !isLeaving) Build();
    }

    /// <summary>The displays or their scale changed.</summary>
    public void Relocate(IReadOnlyList<OverlayDisplay> displays)
    {
        if (!isOpen || display is not { } old) return;
        display = displays.FirstOrDefault(one => one.Id == old.Id) ?? DisplayChoice.Primary(displays);
        if (display is null) return;
        Locate();
        if (hasArrived && !isLeaving) Settle();
    }

    async void Present()
    {
        CloseNow();
        var mine = turn;
        if (DisplayChoice.At(EngineDisplays.Now(), OverlayNative.Pointer) is not { } on) return;
        (isOpen, display) = (true, on);
        heard = "";
        startedMsAgo = null;
        started = GlobalHotKeys.Now;
        inputs = null;
        words = null;
        bars.Clear();
        Locate();
        OverlayAnimation.SetOpacity(bubble, 0);
        Update();
        clock.Start();

        var look = OverlayUi.Look;
        var plan = NoteBackdropPlan.For(services.State.Settings, InVideo, HasEffects);
        var frame = window.Frame;
        try { await backdrop.ShowAsync(on, Middle(on, frame), plan, IsCapturing, InVideo); }
        // The glass is a decoration: the note does not wait for it.
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or InvalidOperationException) { backdrop.HideNow(); }
        if (mine != turn || !isOpen || isLeaving) return;
        Arrive(BubbleMotion.For(look.Entrance, OverlayAnimation.Moves));
    }

    /// <summary>Whether Windows leaves room for the glass: its transparency, its animations and its battery.</summary>
    static bool HasEffects => OverlayUi.Theme is { TransparencyEnabled: true, AnimationsEnabled: true, HighContrast: false } && !OverlayNative.IsSavingEnergy;

    static PointD Middle(OverlayDisplay on, RectD frame) => new(frame.MidX - on.Frame.Pixels.X, frame.MidY - on.Frame.Pixels.Y);

    void Arrive(BubbleMotion motion)
    {
        hasArrived = true;
        // Whatever changed while the backdrop got ready.
        backdrop.Follow(IsCapturing, InVideo);
        window.SetClickThrough(false);
        window.SetShape(null);
        OverlayAnimation.SetScale(bubble, motion.From);
        if (!Reveal())
        {
            // Ready for when Windows lets it out of the video.
            OverlayAnimation.SetScale(bubble, Stretch.None);
            OverlayAnimation.SetOpacity(bubble, 1);
            Settle();
            return;
        }
        Sounds.Play(new SoundCue(SoundCueKind.PopupOpen));
        if (motion.HasOutlines) flourish.Zoom(isOpening: true);
        if (motion.IsSpring) OverlayAnimation.SpringScale(bubble, Stretch.None, BubbleMotion.SpringResponse, BubbleMotion.SpringDamping);
        else OverlayAnimation.Scale(bubble, Stretch.None, motion.Seconds);
        OverlayAnimation.Fade(bubble, 1, motion.Seconds, motion.Delay);
        settled.Start(TimeSpan.FromSeconds(0.7), Settle);
        if (words is { } now) OverlayUi.Say(bubble, now.Title);
    }

    /// <summary>At rest, only the bubble takes the pointer: around it, what is under does.</summary>
    void Settle()
    {
        flourish.Clear();
        if (display is not { } on) return;
        var scale = on.Frame.Scale;
        var bounds = window.Frame;
        double width = bubble.Width * scale, height = bubble.Height * scale;
        window.SetShape((new RectD((bounds.Width - width) / 2, (bounds.Height - height) / 2, width, height).Inset(-2 * scale),
            OverlayUi.Look.BubbleRadius * scale));
    }

    void Locate()
    {
        var scale = OverlayUi.TextScale;
        // It grows with the text of Windows, as long as it fits.
        (bubble.Width, bubble.Height) = (OverlayPlacement.Bubble.Width * scale, OverlayPlacement.Bubble.Height * scale);
        flourish.Fit(bubble.Width, bubble.Height);
        window.Place(OverlayPlacement.BubbleFrame(display!.Frame, scale));
    }

    /// <summary>What is wrong with the microphone was seen, or the note was kept: it goes, and the screen comes back.</summary>
    void Leave()
    {
        if (!isOpen || isLeaving) return;
        closing.Stop();
        isLeaving = true;
        var hadProblem = words?.Problem is not null;
        StopMeters();
        settled.Stop();
        window.SetShape(null);
        window.SetClickThrough(true);
        var motion = BubbleMotion.For(OverlayUi.Look.Entrance, OverlayAnimation.Moves);
        if (hasArrived && window.IsShown) Sounds.Play(new SoundCue(SoundCueKind.PopupClose));
        if (motion.HasRing) flourish.Burst(OverlayUi.Look.BubbleRadius);
        if (motion.HasOutlines) flourish.Zoom(isOpening: false);
        OverlayAnimation.Scale(bubble, motion.Gone, motion.GoneSeconds, easesIn: !motion.HasRing);
        OverlayAnimation.Fade(bubble, 0, motion.GoneSeconds, easesIn: !motion.HasRing);
        if (display is { } on) backdrop.Hide(Middle(on, window.Frame));
        goodbye.Start(TimeSpan.FromSeconds(motion.LeaveSeconds + 0.05), Rest);
        if (hadProblem) services.Run(client => client.NoteDismissProblemAsync());
    }

    /// <summary>At once, whatever it was doing.</summary>
    void CloseNow()
    {
        turn++;
        if (!isOpen) return;
        backdrop.HideNow();
        Rest();
    }

    void Rest()
    {
        (isOpen, hasArrived, isLeaving) = (false, false, false);
        closing.Stop();
        goodbye.Stop();
        settled.Stop();
        StopMeters();
        window.HideNow();
        flourish.Clear();
        StopBeat();
        bubble.Children.Clear();
        (wave, elapsed, transcript, words, inputs) = (null, null, null, null, null);
    }

    /// <summary>Taking it off the bubble does not stop it: Composition would go on with it, unseen.</summary>
    void StopBeat()
    {
        if (live is { } beating) OverlayAnimation.SetOpacity(beating, 1);
        live = null;
    }

    void StopMeters()
    {
        clock.Stop();
        settling.Stop();
        levels?.Dispose();
        levels = null;
    }

    void OnClick()
    {
        if (!isOpen || isLeaving) return;
        switch (words?.Stage)
        {
            case NoteStage.Listening: services.Run(client => client.NoteStopAsync()); break;
            // Its last word on screen: a click puts it away.
            case NoteStage.Done: Leave(); break;
        }
    }

    // What it says

    void Update()
    {
        var notes = services.State.Notes;
        if (notes.LiveText.Length > 0) heard = notes.LiveText;
        if (notes.StartedMsAgo is { } ago && ago != startedMsAgo)
        {
            // From the note's own start: a note begun again with another input counts from zero.
            startedMsAgo = ago;
            started = GlobalHotKeys.Now - TimeSpan.FromMilliseconds(ago);
        }
        var chord = DevyatShortcuts.Note.Chord;
        var next = NoteWords.From(notes, heard, IsCapturing, services.HotKeys.Active.Contains(chord) ? DevyatShortcuts.Note.Text : null);
        var old = words;
        if (next == old) return;
        words = next;
        if (next.Stage != NoteStage.Listening && clock.IsRunning)
        {
            ShowElapsed();
            StopMeters();
            if (OverlayAnimation.Moves) settling.Start();
            else bars.Clear();
        }
        if (old is not null && transcript is not null && next == old with { Transcript = next.Transcript, HasText = next.HasText })
        {
            // Only another word was heard.
            ShowTranscript(transcript, next);
            return;
        }
        Build();
        if (hasArrived && old is not null && (next.Stage != old.Stage || next.Problem != old.Problem))
            OverlayUi.Say(bubble, next.Problem?.Text ?? next.Title);
    }

    void OnLevels(EngineLevels now)
    {
        if (words?.Stage != NoteStage.Listening) return;
        // In a session, the note is a part of the recording's voice.
        bars.Push(now.NoteDb ?? (IsCapturing ? now.MicrophoneDb : null));
        wave?.Show(bars.Values);
    }

    void ShowElapsed()
    {
        if (elapsed is not null) elapsed.Text = DevyatText.ShortClock(Math.Max(0, (GlobalHotKeys.Now - started).TotalSeconds));
    }

    static void ShowTranscript(TextBlock block, NoteWords now)
    {
        block.Text = now.Transcript;
        block.Foreground = OverlayUi.Role(now.HasText ? "ink" : "muted");
    }

    void Build()
    {
        if (words is not { } now) return;
        var look = OverlayUi.Look;
        bubble.RequestedTheme = OverlayUi.Theme.ElementTheme;
        AutomationProperties.SetName(bubble, now.Title);
        AutomationProperties.SetHelpText(bubble, now.Problem?.Text ?? now.Footer);

        elapsed = OverlayUi.Text(elapsed?.Text ?? DevyatText.ShortClock(0), 17, role: "muted");
        wave = new Waveform();
        wave.Paint(now.Stage == NoteStage.Listening);
        wave.Show(bars.Values);
        transcript = OverlayUi.Text("", 19);
        transcript.TextWrapping = TextWrapping.Wrap;
        transcript.MaxLines = now.Problem is null ? 3 : 2;
        transcript.VerticalAlignment = VerticalAlignment.Top;
        ShowTranscript(transcript, now);

        var rows = new Grid { RowSpacing = 14 };
        rows.RowDefinitions.Add(new() { Height = GridLength.Auto });
        rows.RowDefinitions.Add(new() { Height = GridLength.Auto });
        rows.RowDefinitions.Add(new());
        rows.RowDefinitions.Add(new() { Height = GridLength.Auto });
        FrameworkElement[] pieces =
        [
            Header(look, now), wave, inputs is null || now.Problem is null ? transcript : Inputs(inputs),
            now.Problem is { } problem ? ProblemRow(problem, now) : OverlayUi.Text(now.Footer, 12, role: "muted"),
        ];
        for (var row = 0; row < pieces.Length; row++)
        {
            Grid.SetRow(pieces[row], row);
            rows.Children.Add(pieces[row]);
        }
        StopBeat();
        bubble.Children.Clear();
        bubble.Children.Add(OverlayUi.Surface(look.BubbleRadius, rows, new Thickness(24, 20, 24, 20)));
    }

    Grid Header(OverlayLook look, NoteWords now)
    {
        var title = OverlayUi.Text(now.Title, 17, isStrong: true);
        title.FontFamily = new FontFamily(look.TitleFamily);
        var row = Columns([Icon(now), title], stretchesLast: true);
        if (now.Input is { Length: > 0 } input)
        {
            var name = OverlayUi.Text(input, 12, role: "muted");
            name.MaxWidth = 150;
            var from = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, Children = { OverlayUi.Icon(OverlayUi.Microphone, 11, "muted"), name } };
            AutomationProperties.SetName(name, $"La nota graba con esta entrada: {input}");
            Append(row, from);
        }
        Append(row, elapsed!);
        return row;
    }

    /// <summary>The state in a drawing; while it listens, also the button that ends the note, for whoever does not point.</summary>
    FrameworkElement Icon(NoteWords now)
    {
        const double side = 30;
        FrameworkElement Badge(string glyph, string role)
        {
            var mark = OverlayUi.Icon(glyph, 15, "onAccent");
            (mark.HorizontalAlignment, mark.VerticalAlignment) = (HorizontalAlignment.Center, VerticalAlignment.Center);
            // On a red or a green, the canvas is what is read in every skin.
            mark.Foreground = OverlayUi.Role("canvas");
            return new Grid { Width = side, Height = side, Children = { new Ellipse { Fill = OverlayUi.Role(role) }, mark } };
        }
        switch (now.Stage)
        {
            case NoteStage.Listening:
                var badge = Badge(OverlayUi.Microphone, "danger");
                OverlayAnimation.Pulse(badge, 0.6, 1.6, true);
                live = badge;
                return OverlayUi.Bare(badge, "Terminar la nota", () => services.Run(client => client.NoteStopAsync()));
            case NoteStage.Saving:
                return OverlayUi.Silent(new ProgressRing { Width = 20, Height = 20, Margin = new Thickness(5), IsActive = true, Foreground = OverlayUi.Role("ink") });
            default:
                return now.Problem?.Blocks == true ? Badge(OverlayUi.MicrophoneOff, "danger")
                    : now.IsUnsaved ? Badge(OverlayUi.Minus, "muted") : Badge(OverlayUi.Check, "success");
        }
    }

    /// <summary>What is wrong with the microphone and, there, how to fix it.</summary>
    Grid ProblemRow(NoteProblem problem, NoteWords now)
    {
        var text = OverlayUi.Text(problem.Text, 12);
        (text.TextWrapping, text.MaxLines) = (TextWrapping.Wrap, 2);
        var mark = problem.Blocks ? OverlayUi.Icon(OverlayUi.MicrophoneOff, 14, "danger") : OverlayUi.Icon(OverlayUi.Warning, 14, "warning");
        var row = Columns([mark, text], stretchesLast: true);
        row.MinHeight = 34;
        if (now.CanChooseInput)
            Append(row, OverlayUi.Command(inputs is not null ? "Cerrar" : now.Stage == NoteStage.Done ? "Grabar con otra" : "Otra entrada", ToggleInputs));
        Append(row, OverlayUi.Command("Configuración", () =>
        {
            services.Shell.OpenSettings("audio");
            if (words?.Stage == NoteStage.Done) Leave();
        }));
        return row;
    }

    /// <summary>
    /// The other inputs, in the bubble itself: a menu would be a window of its own, seen in what is recorded.
    /// </summary>
    static ScrollViewer List(IReadOnlyList<UIElement> choices)
    {
        var list = new StackPanel { Spacing = 4 };
        foreach (var choice in choices) list.Children.Add(choice);
        return new() { Content = list, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
    }

    ScrollViewer Inputs(IReadOnlyList<MicrophoneChoice> found)
    {
        if (found.Count == 0) return List([OverlayUi.Text("No hay otras entradas", 13, role: "muted")]);
        return List(found.Select(input =>
        {
            var choice = OverlayUi.Command(input.Name, () =>
            {
                inputs = null;
                closing.Stop();
                Build();
                services.Run(client => client.NoteUseInputAsync(input.Id));
                // The engine starts another note with it; if it does not, the bubble goes as it was going to.
                if (words is { Stage: NoteStage.Done } now) closing.Start(now.Stay, Leave);
            });
            choice.HorizontalAlignment = HorizontalAlignment.Stretch;
            return (UIElement)choice;
        }).ToArray());
    }

    void ToggleInputs()
    {
        if (inputs is not null)
        {
            inputs = null;
            Build();
            return;
        }
        var mine = turn;
        if (closing.IsWaiting) closing.Start(ChoiceStay, Leave);
        services.Run(async client =>
        {
            var found = await client.SourcesAsync(CaptureMode.Display);
            if (mine != turn || !isOpen || isLeaving) return;
            var current = services.State.Notes.InputName;
            inputs = found.Microphones.Where(input => input.Name != current).ToArray();
            Build();
        });
    }

    static Grid Columns(IReadOnlyList<FrameworkElement> pieces, bool stretchesLast)
    {
        var row = new Grid { ColumnSpacing = 10 };
        for (var index = 0; index < pieces.Count; index++)
            Append(row, pieces[index], stretchesLast && index == pieces.Count - 1);
        return row;
    }

    static void Append(Grid row, FrameworkElement piece, bool stretches = false)
    {
        Grid.SetColumn(piece, row.ColumnDefinitions.Count);
        row.ColumnDefinitions.Add(new() { Width = stretches ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
        row.Children.Add(piece);
    }

    public void Dispose()
    {
        CloseNow();
        backdrop.Dispose();
        window.Close();
    }
}
