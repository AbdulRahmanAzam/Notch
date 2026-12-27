using System.IO;
using System.Windows.Interop;
using System.Windows.Threading;
using Notch.Core;

namespace Notch.App;

/// <summary>Everything there is one of, however many screens there are: the clock, saving, the shortcut, sounds, and the list of notches.</summary>
internal sealed class NotchHost
{
    private readonly StateStore _store;
    private readonly DispatcherTimer _clock = new(DispatcherPriority.Normal) { Interval = TimeSpan.FromMilliseconds(250) };
    private readonly Native.WinEventProc _onForeground;
    private readonly List<NotchWindow> _windows = [];
    private readonly HashSet<nint> _fullScreen = [];
    private HwndSource? _ear;
    private nint _hook;
    private (int Mods, int Key)? _hotkey;
    private int _slot = 1;
    private DateTime _savedAt = DateTime.UtcNow;
    private bool _saveFailed, _quitting;

    public TaskEngine Engine { get; }
    public Settings Settings => Engine.State.Settings;
    public Sounds Sounds { get; } = new();
    public string ShortcutNote { get; private set; } = "";
    public IReadOnlyList<NotchWindow> Windows => _windows;

    /// <summary>Something the person should hear about even with the notch closed.</summary>
    public event Action<string>? Notice;
    public event Action? QuitAsked, SettingsApplied;

    public NotchHost(TaskEngine engine, StateStore store)
    {
        (Engine, _store) = (engine, store);
        _onForeground = (_, _, _, _, _, _, _) => System.Windows.Application.Current?.Dispatcher.BeginInvoke(Follow);
        engine.Changed += () => { foreach (var w in _windows) w.Refresh(); Save(); };
        engine.TimeUp += _ => { Sounds.TimeUp(); foreach (var w in _windows) { w.Pop(); w.Refresh(); } };
        _clock.Tick += (_, _) => OnClock();
    }

    public void Start()
    {
        ApplySettings();
        // A hidden window of our own hears the shortcut and screens coming and going, whichever notches exist.
        _ear = new HwndSource(new HwndSourceParameters("NotchHost") { WindowStyle = unchecked((int)0x80000000), ExtendedWindowStyle = Native.WS_EX_TOOLWINDOW, Width = 0, Height = 0 });
        _ear.AddHook(Messages);
        if (!SetHotkey(Settings.HotkeyModifiers, Settings.HotkeyKey))
        {
            var name = SettingsPage.KeyName(Settings.HotkeyModifiers, Settings.HotkeyKey);
            ShortcutNote = $"{name} is used by another app. Click it to pick another.";
            Notice?.Invoke($"{name} is already used by another app. Pick another shortcut in Settings.");
        }
        SyncScreens();
        _hook = Native.SetWinEventHook(Native.EVENT_SYSTEM_FOREGROUND, Native.EVENT_SYSTEM_FOREGROUND, 0, _onForeground, 0, 0, 0);
        _clock.Start();
    }

    private nint Messages(nint hwnd, int msg, nint w, nint l, ref bool handled)
    {
        if (msg == Native.WM_HOTKEY)
        {
            handled = true;
            if (_windows.Find(x => x.IsOpen && x.IsActive) is { } open) open.Close(giveBack: true);
            else Open();
        }
        else if (msg == Native.WM_DISPLAYCHANGE) System.Windows.Application.Current.Dispatcher.BeginInvoke(SyncScreens);
        return 0;
    }

    // ---- screens ----------------------------------------------------------------------------------------------------

    private bool IsOurs(nint hwnd) => _windows.Exists(w => w.Handle == hwnd);

    /// <summary>The screen being worked on, or 0 when that is unclear, such as with the desktop in front.</summary>
    private nint ActiveScreen()
    {
        var active = Native.GetForegroundWindow();
        return active != 0 && !IsOurs(active) && !Native.IsDesktop(active) ? Native.MonitorFromWindow(active, 1) : 0;
    }

    /// <summary>Makes the notches match the screens that are plugged in and the choice in settings.</summary>
    private void SyncScreens()
    {
        if (_quitting) return;
        var all = Native.Monitors();
        if (all.Count == 0) return;   // happens for a moment while screens are switching; another message follows
        List<nint> wanted;
        if (Settings.ShowOnAllScreens) wanted = all;
        else
        {
            var active = Settings.FollowActiveWindow ? ActiveScreen() : 0;
            wanted = [active != 0 ? active : Native.PrimaryMonitor];
        }

        foreach (var extra in _windows.Skip(wanted.Count).ToList()) { _windows.Remove(extra); extra.Shutdown(); }
        for (var i = 0; i < wanted.Count; i++)
        {
            if (i < _windows.Count) _windows[i].MoveTo(wanted[i], animate: false);
            else
            {
                var w = new NotchWindow(this, wanted[i]);
                _windows.Add(w);
                w.Show();
            }
        }
        Follow();
    }

    private void Follow()
    {
        if (_quitting || _windows.Count == 0) return;
        var active = Native.GetForegroundWindow();
        _fullScreen.RemoveWhere(h => !Native.IsWindow(h) || !Native.IsFullScreen(h));
        if (!IsOurs(active) && Native.IsFullScreen(active)) _fullScreen.Add(active);

        if (!Settings.ShowOnAllScreens && Settings.FollowActiveWindow && !_windows[0].IsOpen && ActiveScreen() is var screen and not 0)
            _windows[0].MoveTo(screen, animate: true);

        foreach (var w in _windows)
            w.Tuck(Settings.HideInFullScreen && _fullScreen.Any(h => Native.MonitorFromWindow(h, 2) == w.Screen));
    }

    /// <summary>Opens the notch on the screen being worked on, ready to type.</summary>
    public NotchWindow Open()
    {
        var screen = ActiveScreen();
        if (screen == 0 && Native.GetCursorPos(out var p)) screen = Native.MonitorFromPoint(p, 2);
        var w = _windows.Find(x => x.IsOpen) ?? _windows.Find(x => x.Screen == screen) ?? _windows[0];
        w.Open(keyboard: true);
        return w;
    }

    /// <summary>Only one notch is open at a time.</summary>
    public void Opened(NotchWindow window)
    {
        foreach (var w in _windows) if (w != window) w.Close(giveBack: false);
    }

    // ---- shortcut ---------------------------------------------------------------------------------------------------

    public bool SetHotkey(int mods, int key)
    {
        if (_hotkey == (mods, key)) return true;
        // Take the new one before letting go of the old one, so a refusal costs nothing.
        var slot = _slot == 1 ? 2 : 1;
        if (!Native.RegisterHotKey(_ear!.Handle, slot, (uint)mods | Native.MOD_NOREPEAT, (uint)key)) return false;
        if (_hotkey is not null) Native.UnregisterHotKey(_ear.Handle, _slot);
        (_hotkey, _slot, ShortcutNote) = ((mods, key), slot, "");
        return true;
    }

    // ---- the clock, saving and settings -----------------------------------------------------------------------------

    private void OnClock()
    {
        Engine.Tick();
        foreach (var w in _windows) w.RefreshClock();
        Follow();
        // Time spent is saved now and then, so a crash or power cut loses seconds, not hours.
        var since = DateTime.UtcNow - _savedAt;
        if ((Engine.Running && since > TimeSpan.FromSeconds(15)) || (_saveFailed && since > TimeSpan.FromSeconds(5))) Save();
    }

    public void Save()
    {
        _savedAt = DateTime.UtcNow;
        try
        {
            _store.Save(Engine.State);
            _saveFailed = false;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            if (!_saveFailed) Notice?.Invoke("Your tasks could not be saved. Notch will keep trying. " + e.Message);
            _saveFailed = true;
        }
    }

    public void SettingsChanged()
    {
        ApplySettings();
        foreach (var w in _windows) w.ApplySettings();
        Save();
        SettingsApplied?.Invoke();
        // Later, because it may close the very notch this was clicked in.
        System.Windows.Application.Current.Dispatcher.BeginInvoke(SyncScreens);
    }

    private void ApplySettings()
    {
        Theme.SetAccent(Settings.Accent);
        Sounds.Enabled = Settings.Sounds;
    }

    public void OpenFolder() => System.Diagnostics.Process.Start("explorer.exe", $"\"{Path.GetFullPath(_store.Folder)}\"")?.Dispose();

    public void AskToQuit() => QuitAsked?.Invoke();

    public void Shutdown()
    {
        if (_quitting) return;
        foreach (var w in _windows) w.Tasks.CommitEdits();
        _quitting = true;
        _clock.Stop();
        Engine.Tick();
        Save();
        if (_hook != 0) Native.UnhookWinEvent(_hook);
        foreach (var w in _windows) w.Shutdown();
        if (_hotkey is not null) Native.UnregisterHotKey(_ear!.Handle, _slot);
        _ear?.Dispose();
    }
}
