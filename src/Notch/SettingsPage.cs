using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Notch.Core;

namespace Notch.App;

internal sealed class SettingsPage : Page
{
    private readonly Settings _s;
    private readonly PixelLink _shortcut;
    private readonly TextBlock _shortcutNote = Ui.Text("", 11, Theme.Over);
    private readonly List<(Toggle Toggle, Func<bool> Value)> _switches = [];
    private readonly UIElement _followRow;
    private readonly Action _mark;
    private double _y = 4;

    /// <summary>Something was changed: apply it and save.</summary>
    public event Action? Changed;
    public event Action? NeedsKeyboard, OpenFolder, Quit;
    /// <summary>Tries a new shortcut and says whether Windows accepted it.</summary>
    public Func<int, int, bool>? TryShortcut { get; set; }
    public bool Recording { get; private set; }

    public SettingsPage(Settings s)
    {
        _s = s;
        Focusable = true;
        FocusVisualStyle = null;
        Switch("Start with Windows", () => s.StartWithWindows, v => s.StartWithWindows = v);
        Switch("Sounds", () => s.Sounds, v => s.Sounds = v);
        Switch("Show on every screen", () => s.ShowOnAllScreens, v => s.ShowOnAllScreens = v);
        _followRow = Switch("On one screen, follow the window I'm in", () => s.FollowActiveWindow, v => s.FollowActiveWindow = v);
        Switch("Hide in full screen", () => s.HideInFullScreen, v => s.HideInFullScreen = v);
        Switch("Hide from screen sharing and screenshots", () => s.HideFromCapture, v => s.HideFromCapture = v);

        var colors = new StackPanel { Orientation = System.Windows.Controls.Orientation.Horizontal };
        foreach (var (name, color) in Theme.Accents)
        {
            var dot = new Border { Width = 18, Height = 18, Margin = new Thickness(8, 0, 0, 0), Background = new SolidColorBrush(color), BorderThickness = new Thickness(3), Cursor = System.Windows.Input.Cursors.Hand, Tag = name };
            System.Windows.Automation.AutomationProperties.SetName(dot, name);
            dot.MouseLeftButtonUp += (_, _) => { s.Accent = name; Mark(); Changed?.Invoke(); };
            colors.Children.Add(dot);
        }
        void Mark() { foreach (Border b in colors.Children) b.BorderBrush = (string)b.Tag == s.Accent ? Theme.Line : (Brush)b.Background; }
        _mark = Mark;
        Mark();
        Line("Color", colors);

        _shortcut = new PixelLink("", Theme.Accent);
        _shortcut.Click += () => { NeedsKeyboard?.Invoke(); Recording = true; Focus(); ShowShortcut(); };
        Line("Open from anywhere", _shortcut);
        Put(_shortcutNote, 10, _y - 6);
        LostKeyboardFocus += (_, _) => StopRecording();

        var folder = new PixelLink("DATA FOLDER", Theme.Faint);
        folder.Click += () => OpenFolder?.Invoke();
        var quit = new PixelLink("QUIT", Theme.Faint);
        quit.Click += () => Quit?.Invoke();
        Put(folder, 4, _y + 12);
        SetRight(quit, 4); SetTop(quit, _y + 12); Children.Add(quit);
        Put(new PixelText { Text = "NOTCH 1.0", Ink = Theme.Line }, 170, _y + 19);
        SetHeight(_y + 44);
    }

    public void SetShortcutNote(string note) { _shortcutNote.Text = note; }

    public override void Refresh()
    {
        // Another screen's notch, or the sound button, may have changed something since this page was drawn.
        foreach (var (toggle, value) in _switches) if (toggle.On != value()) toggle.Set(value());
        _followRow.Opacity = _s.ShowOnAllScreens ? 0.4 : 1;
        _followRow.IsHitTestVisible = !_s.ShowOnAllScreens;
        _mark();
        ShowShortcut();
    }

    private void ShowShortcut() => _shortcut.Text = Recording ? "PRESS KEYS" : KeyName(_s.HotkeyModifiers, _s.HotkeyKey);

    public static string KeyName(int mods, int vk)
    {
        var parts = new List<string>();
        if ((mods & 2) != 0) parts.Add("CTRL");
        if ((mods & 1) != 0) parts.Add("ALT");
        if ((mods & 4) != 0) parts.Add("SHIFT");
        if ((mods & 8) != 0) parts.Add("WIN");
        var key = KeyInterop.KeyFromVirtualKey(vk);
        parts.Add(key is >= Key.D0 and <= Key.D9 ? ((int)(key - Key.D0)).ToString() : key == Key.Return ? "ENTER" : key.ToString());
        return string.Join(" + ", parts);
    }

    private void StopRecording()
    {
        if (!Recording) return;
        Recording = false;
        ShowShortcut();
    }

    protected override void OnPreviewKeyDown(System.Windows.Input.KeyEventArgs e)
    {
        if (!Recording) return;
        e.Handled = true;
        var key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (key is Key.LeftAlt or Key.RightAlt or Key.LeftCtrl or Key.RightCtrl or Key.LeftShift or Key.RightShift or Key.LWin or Key.RWin) return;
        if (key == Key.Escape) { StopRecording(); return; }
        var m = Keyboard.Modifiers;
        var mods = (m.HasFlag(ModifierKeys.Alt) ? 1 : 0) | (m.HasFlag(ModifierKeys.Control) ? 2 : 0) | (m.HasFlag(ModifierKeys.Shift) ? 4 : 0) | (m.HasFlag(ModifierKeys.Windows) ? 8 : 0);
        if ((mods & ~4) == 0) { SetShortcutNote("Use Ctrl, Alt or Win together with another key."); return; }
        var vk = KeyInterop.VirtualKeyFromKey(key);
        if (TryShortcut?.Invoke(mods, vk) == true)
        {
            (_s.HotkeyModifiers, _s.HotkeyKey) = (mods, vk);
            SetShortcutNote("");
            Changed?.Invoke();
        }
        else SetShortcutNote($"{KeyName(mods, vk)} is used by another app. The old shortcut still works.");
        StopRecording();
    }

    private UIElement Switch(string label, Func<bool> value, Action<bool> set)
    {
        var t = new Toggle(value());
        System.Windows.Automation.AutomationProperties.SetName(t, label);
        t.Changed += v => { set(v); Changed?.Invoke(); };
        _switches.Add((t, value));
        return Line(label, t);
    }

    private UIElement Line(string label, FrameworkElement control)
    {
        var row = new Grid { Width = PageWidth - 20, Height = 32 };
        row.Children.Add(Ui.Text(label));
        control.HorizontalAlignment = System.Windows.HorizontalAlignment.Right;
        control.VerticalAlignment = VerticalAlignment.Center;
        row.Children.Add(control);
        Put(row, 10, _y);
        _y += 32;
        return row;
    }
}
