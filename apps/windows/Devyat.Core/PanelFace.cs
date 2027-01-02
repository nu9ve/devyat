namespace Devyat.Core;

/// <summary>What the panel of the icon shows: one thing at a time. Windows asks for no permission before recording.</summary>
public enum PanelFace
{
    /// <summary>Choose what to record, and record.</summary>
    Ready,
    /// <summary>From the countdown until the session is written.</summary>
    Recording,
    /// <summary>The session just saved, until it is seen.</summary>
    Saved,
}
