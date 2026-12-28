using System.Runtime.InteropServices;

namespace Stalker.Setup;

/// <summary>Un proceso: su padre y el archivo de su programa.</summary>
sealed record RunningProcess(uint Id, uint Parent, string Path);

/// <summary>Lo que el Setup le pregunta a Windows sobre los programas abiertos.</summary>
static unsafe partial class SetupNative
{
    public const uint WM_QUERYENDSESSION = 0x0011, WM_ENDSESSION = 0x0016;
    /// <summary>No se apaga el equipo: un instalador necesita los archivos de la app.</summary>
    public const nint ENDSESSION_CLOSEAPP = 1;

    const uint SnapProcess = 0x2, QueryLimitedInformation = 0x1000, AbortIfHung = 0x2;

    [StructLayout(LayoutKind.Sequential)]
    struct ProcessEntry
    {
        public uint Size, Usage, Id;
        public nuint Heap;
        public uint Module, Threads, Parent;
        public int Priority;
        public uint Flags;
        public fixed char Executable[260];
    }

    [LibraryImport("kernel32.dll")]
    private static partial nint CreateToolhelp32Snapshot(uint flags, uint process);

    [LibraryImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool Process32FirstW(nint snapshot, ProcessEntry* entry);

    [LibraryImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool Process32NextW(nint snapshot, ProcessEntry* entry);

    [LibraryImport("kernel32.dll")]
    private static partial nint OpenProcess(uint access, [MarshalAs(UnmanagedType.Bool)] bool inherit, uint process);

    [LibraryImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool CloseHandle(nint handle);

    [LibraryImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool QueryFullProcessImageNameW(nint process, uint flags, char* path, ref uint length);

    [LibraryImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetProcessTimes(nint process, out long creation, out long exit, out long kernel, out long user);

    [LibraryImport("user32.dll", StringMarshalling = StringMarshalling.Utf16)]
    private static partial nint FindWindowExW(nint parent, nint after, string? className, string? title);

    [LibraryImport("user32.dll")]
    private static partial uint GetWindowThreadProcessId(nint window, out uint process);

    [LibraryImport("user32.dll")]
    private static partial nint SendMessageTimeoutW(nint window, uint message, nint wParam, nint lParam, uint flags, uint milliseconds, out nint answer);

    /// <summary>Los procesos abiertos cuyo programa cumple <paramref name="wanted"/>. Los de otra persona no se ven.</summary>
    public static List<RunningProcess> Processes(Func<string, bool> wanted)
    {
        var found = new List<RunningProcess>();
        var snapshot = CreateToolhelp32Snapshot(SnapProcess, 0);
        if (snapshot is 0 or -1) return found;
        try
        {
            var entry = new ProcessEntry { Size = (uint)sizeof(ProcessEntry) };
            for (var more = Process32FirstW(snapshot, &entry); more; more = Process32NextW(snapshot, &entry))
                if (ImagePath(entry.Id) is { } path && wanted(path)) found.Add(new(entry.Id, entry.Parent, path));
        }
        finally { CloseHandle(snapshot); }
        return found;
    }

    static string? ImagePath(uint id)
    {
        var process = id == 0 ? 0 : OpenProcess(QueryLimitedInformation, false, id);
        if (process == 0) return null;
        try
        {
            const int Longest = 1024;
            var path = stackalloc char[Longest];
            uint length = Longest;
            return QueryFullProcessImageNameW(process, 0, path, ref length) ? new string(path, 0, (int)length) : null;
        }
        finally { CloseHandle(process); }
    }

    /// <summary>Cuándo empezó un proceso, como FILETIME; null si ya no está.</summary>
    public static long? StartTime(uint id)
    {
        var process = id == 0 ? 0 : OpenProcess(QueryLimitedInformation, false, id);
        if (process == 0) return null;
        try { return GetProcessTimes(process, out var creation, out _, out _, out _) ? creation : null; }
        finally { CloseHandle(process); }
    }

    /// <summary>La ventana de esa clase que es de ese proceso, visible o no; 0 si no hay.</summary>
    public static nint FindWindow(string className, uint process)
    {
        for (var window = FindWindowExW(0, 0, className, null); window != 0; window = FindWindowExW(0, window, className, null))
        {
            _ = GetWindowThreadProcessId(window, out var owner);
            if (owner == process) return window;
        }
        return 0;
    }

    /// <summary>Lo que contesta la ventana, o null si no contestó a tiempo.</summary>
    public static nint? Send(nint window, uint message, nint wParam, nint lParam, TimeSpan limit) =>
        SendMessageTimeoutW(window, message, wParam, lParam, AbortIfHung, (uint)limit.TotalMilliseconds, out var answer) != 0 ? answer : null;
}
