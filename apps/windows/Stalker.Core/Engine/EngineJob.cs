using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Stalker.Core;

/// <summary>
/// The job of the engine and of what it starts. It does not kill when it closes: if the app dies, the engine sees its
/// parent gone, saves the recording and exits by itself. What it gives is that a crash ends the process at once, without
/// Windows' dialog holding it, and a whole stop for one that no longer answers.
/// </summary>
sealed partial class EngineJob : IDisposable
{
    const int ExtendedLimitInformation = 9;
    const uint DieOnUnhandledException = 0x400;

    nint handle;

    public EngineJob()
    {
        handle = CreateJobObjectW(0, 0);
        if (handle == 0) return;
        var limits = new ExtendedLimits { Basic = new BasicLimits { LimitFlags = DieOnUnhandledException } };
        SetInformationJobObject(handle, ExtendedLimitInformation, ref limits, (uint)Marshal.SizeOf<ExtendedLimits>());
    }

    /// <summary>False when Windows refuses it: the engine runs the same, without the job.</summary>
    public bool Add(Process process)
    {
        try { return handle != 0 && AssignProcessToJobObject(handle, process.Handle); }
        catch (InvalidOperationException) { return false; }
    }

    /// <summary>Ends everything in it now. Only for an engine with nothing to save.</summary>
    public bool Terminate() => handle != 0 && TerminateJobObject(handle, 1);

    public void Dispose()
    {
        var closing = Interlocked.Exchange(ref handle, 0);
        if (closing != 0) CloseHandle(closing);
    }

#pragma warning disable CS0649 // Windows reads them all; Stalker only writes the flags.
    [StructLayout(LayoutKind.Sequential)]
    struct BasicLimits
    {
        public long PerProcessUserTimeLimit;
        public long PerJobUserTimeLimit;
        public uint LimitFlags;
        public nuint MinimumWorkingSetSize;
        public nuint MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public nuint Affinity;
        public uint PriorityClass;
        public uint SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct IoCounters
    {
        public ulong ReadOperations;
        public ulong WriteOperations;
        public ulong OtherOperations;
        public ulong ReadBytes;
        public ulong WriteBytes;
        public ulong OtherBytes;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct ExtendedLimits
    {
        public BasicLimits Basic;
        public IoCounters Io;
        public nuint ProcessMemoryLimit;
        public nuint JobMemoryLimit;
        public nuint PeakProcessMemoryUsed;
        public nuint PeakJobMemoryUsed;
    }
#pragma warning restore CS0649

    [LibraryImport("kernel32.dll", SetLastError = true)]
    private static partial nint CreateJobObjectW(nint attributes, nint name);

    [LibraryImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetInformationJobObject(nint job, int kind, ref ExtendedLimits limits, uint size);

    [LibraryImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool AssignProcessToJobObject(nint job, nint process);

    [LibraryImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool TerminateJobObject(nint job, uint exitCode);

    [LibraryImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool CloseHandle(nint handle);
}
