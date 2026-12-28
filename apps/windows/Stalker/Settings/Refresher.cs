namespace Stalker.Settings;

/// <summary>
/// Reads a list of the engine again each time it may be another: one request at a time, and however many changes come
/// meanwhile make only one more. In the interface's thread.
/// </summary>
/// <param name="read">Says by itself what goes wrong, and does nothing when its page is not in view.</param>
/// <param name="pause">Between two of them, for what changes often.</param>
sealed class Refresher(Func<Task> read, TimeSpan pause = default)
{
    bool isReading, isStale;

    public async void Ask()
    {
        if (isReading) { isStale = true; return; }
        isReading = true;
        try
        {
            do
            {
                isStale = false;
                await read();
                if (pause > TimeSpan.Zero) await Task.Delay(pause);
            }
            while (isStale);
        }
        finally { isReading = false; }
    }
}
