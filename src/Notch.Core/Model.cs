namespace Notch.Core;

public sealed class TaskItem
{
    public Guid Id { get; set; } = Guid.NewGuid();
    public string Title { get; set; } = "";
    public string? Link { get; set; }
    public int? PlannedSeconds { get; set; }
    public double ElapsedSeconds { get; set; }
    public DateTimeOffset CreatedAt { get; set; }
    public DateTimeOffset? DoneAt { get; set; }
    /// <summary>Set once the time ran out, so it is announced only once.</summary>
    public bool TimeUpAnnounced { get; set; }
}

public sealed class Settings
{
    public string Accent { get; set; } = "mint";
    public bool Sounds { get; set; } = true;
    public bool HideInFullScreen { get; set; } = true;
    public bool HideFromCapture { get; set; } = true;
    public bool ShowOnAllScreens { get; set; } = true;
    /// <summary>With one notch only: move it to the screen being worked on. Otherwise it stays on the main screen.</summary>
    public bool FollowActiveWindow { get; set; } = true;
    public bool StartWithWindows { get; set; } = true;
    /// <summary>Win32 MOD_ flags: 1 Alt, 2 Ctrl, 4 Shift, 8 Win.</summary>
    public int HotkeyModifiers { get; set; } = 1;
    /// <summary>Win32 virtual key; 0x20 is Space.</summary>
    public int HotkeyKey { get; set; } = 0x20;
}

public sealed class AppState
{
    public int Version { get; set; } = 1;
    /// <summary>Open tasks. The first is the one being worked on, the rest are the queue.</summary>
    public List<TaskItem> Open { get; set; } = [];
    /// <summary>Finished tasks, newest first.</summary>
    public List<TaskItem> Done { get; set; } = [];
    /// <summary>Seconds of focus per local day, keyed yyyy-MM-dd.</summary>
    public Dictionary<string, double> FocusByDay { get; set; } = [];
    public bool Paused { get; set; }
    public Settings Settings { get; set; } = new();
}
