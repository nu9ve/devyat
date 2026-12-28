using System.Runtime.InteropServices;
using Microsoft.Graphics.Canvas;
using Microsoft.UI.Dispatching;
using Stalker.Core;
using Windows.Foundation.Metadata;
using Windows.Graphics.Capture;
using Windows.Graphics.DirectX;

namespace Stalker.Overlays;

/// <summary>
/// What a display shows, for what goes behind a note: a picture, or one after another while it changes, at most 30 a
/// second. What is left out of captures (every overlay of Stalker) is not in it. It gives them on the interface's thread;
/// each one is only good during the call.
/// </summary>
internal sealed partial class DisplayCapture : IDisposable
{
    const double Rate = 30;
    const string SessionType = "Windows.Graphics.Capture.GraphicsCaptureSession";

    static Task? borderless;

    readonly Lock gate = new();
    readonly DispatcherQueue queue;
    readonly Action<CanvasBitmap> show;
    readonly CanvasDevice device;
    readonly Direct3D11CaptureFramePool pool;
    readonly GraphicsCaptureSession session;
    readonly FramePace pace = new(Rate);
    readonly OverlayDelay late;
    Direct3D11CaptureFrame? waiting;
    bool isQueued, isClosed;

    DisplayCapture(GraphicsCaptureItem item, CanvasDevice device, DispatcherQueue queue, Action<CanvasBitmap> show)
    {
        (this.device, this.queue, this.show) = (device, queue, show);
        late = new(queue);
        pool = Direct3D11CaptureFramePool.CreateFreeThreaded(device, DirectXPixelFormat.B8G8R8A8UIntNormalized, 2, item.Size);
        session = pool.CreateCaptureSession(item);
        if (Has("IsCursorCaptureEnabled")) session.IsCursorCaptureEnabled = false;
        if (Has("IsBorderRequired")) session.IsBorderRequired = false;
        pool.FrameArrived += OnArrived;
    }

    static bool Has(string setting) => ApiInformation.IsPropertyPresent(SessionType, setting);

    /// <summary>Starts it; null when Windows does not let it. On the interface's thread.</summary>
    public static async Task<DisplayCapture?> StartAsync(OverlayDisplay display, CanvasDevice device, DispatcherQueue queue, Action<CanvasBitmap> show)
    {
        DisplayCapture? capture = null;
        try
        {
            if (!GraphicsCaptureSession.IsSupported()) return null;
            // Without it, a yellow border flashes around the screen. Asked once.
            await (borderless ??= AskBorderlessAsync());
            var pointer = OverlayNative.CaptureItem(display.Handle);
            if (pointer == 0) return null;
            GraphicsCaptureItem item;
            try { item = GraphicsCaptureItem.FromAbi(pointer); }
            finally { _ = Marshal.Release(pointer); }
            capture = new(item, device, queue, show);
            capture.session.StartCapture();
            return capture;
        }
        catch (Exception error) when (IsRefusal(error))
        {
            capture?.Dispose();
            return null;
        }
    }

    static async Task AskBorderlessAsync()
    {
        try
        {
            if (Has("IsBorderRequired")) _ = await GraphicsCaptureAccess.RequestAccessAsync(GraphicsCaptureAccessKind.Borderless);
        }
        catch (Exception error) when (IsRefusal(error)) { /* the border is seen */ }
    }

    static bool IsRefusal(Exception error) => error is COMException or UnauthorizedAccessException or InvalidOperationException or ArgumentException or ObjectDisposedException;

    /// <summary>On a thread of the capture: keeps the newest, and asks the interface to take it.</summary>
    void OnArrived(Direct3D11CaptureFramePool sender, object args)
    {
        Direct3D11CaptureFrame? old;
        lock (gate)
        {
            if (isClosed) return;
            Direct3D11CaptureFrame? next;
            try { next = sender.TryGetNextFrame(); }
            catch (Exception error) when (IsRefusal(error)) { return; }
            if (next is null) return;
            (old, waiting) = (waiting, next);
            if (!isQueued) isQueued = queue.TryEnqueue(DispatcherQueuePriority.Low, Deliver);
        }
        old?.Dispose();
    }

    void Deliver()
    {
        Direct3D11CaptureFrame? frame;
        lock (gate)
        {
            if (isClosed) return;
            if (!pace.Take(GlobalHotKeys.Now.TotalSeconds))
            {
                // Too soon: the newest one in a moment, so the last change of the screen is never lost.
                late.Start(TimeSpan.FromSeconds(1 / Rate), Deliver);
                return;
            }
            isQueued = false;
            (frame, waiting) = (waiting, null);
        }
        if (frame is null) return;
        using (frame)
        {
            // The device can be lost, and a frame of a display that changed is not drawn.
            try
            {
                using var picture = CanvasBitmap.CreateFromDirect3D11Surface(device, frame.Surface, 96, CanvasAlphaMode.Ignore);
                show(picture);
            }
            catch (Exception error) when (IsRefusal(error)) { /* the picture before stays */ }
        }
    }

    public void Dispose()
    {
        Direct3D11CaptureFrame? last;
        lock (gate)
        {
            if (isClosed) return;
            isClosed = true;
            (last, waiting) = (waiting, null);
        }
        late.Stop();
        last?.Dispose();
        pool.FrameArrived -= OnArrived;
        session.Dispose();
        pool.Dispose();
    }
}
