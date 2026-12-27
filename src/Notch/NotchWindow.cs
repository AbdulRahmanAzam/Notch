using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Threading;
using Notch.Core;

namespace Notch.App;

/// <summary>
/// The notch. The window itself never resizes: it is a clear sheet at the top of the screen, and only the black shape
/// inside it grows. Clear pixels let the mouse through to whatever is below.
/// </summary>
internal sealed class NotchWindow : Window
{
    private const double SheetWidth = 480, SheetHeight = 640, BarHeight = 34, OpenWidth = 416, Ear = 10;

    private readonly TaskEngine _engine;
    private readonly NotchHost _host;

    private readonly StackPanel _shape = new() { Orientation = System.Windows.Controls.Orientation.Horizontal, HorizontalAlignment = System.Windows.HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top };
    private readonly Border _body = new() { Background = Theme.Black, Height = BarHeight, ClipToBounds = true };
    private readonly TranslateTransform _slide = new();
    private readonly PixelText _count = new() { Ink = Theme.Accent, Margin = new Thickness(14, 0, 0, 0), HorizontalAlignment = System.Windows.HorizontalAlignment.Left };
    private readonly ScaleTransform _pop = new(1, 1);
    private readonly PixelText _tip = new() { Ink = Theme.Dim, HorizontalAlignment = System.Windows.HorizontalAlignment.Right, Margin = new Thickness(0, 0, 100, 0) };
    private readonly StackPanel _closed = new() { Orientation = System.Windows.Controls.Orientation.Horizontal, HorizontalAlignment = System.Windows.HorizontalAlignment.Right, Margin = new Thickness(0, 0, 14, 0) };
    private readonly TextBlock _title = Ui.Text("", 12.5);
    private readonly PixelText _time = new() { Margin = new Thickness(9, 0, 0, 0) };
    private readonly StackPanel _header = new() { Orientation = System.Windows.Controls.Orientation.Horizontal, HorizontalAlignment = System.Windows.HorizontalAlignment.Right, Margin = new Thickness(0, 0, 10, 0), Opacity = 0, IsHitTestVisible = false };
    private readonly PixelButton _statsButton = new(Icons.Stats, "Stats"), _soundButton = new(Icons.SoundOn, "Sounds"), _gearButton = new(Icons.Gear, "Settings");
    private readonly Grid _stage = new() { Width = Page.PageWidth, Margin = new Thickness(12, BarHeight + 4, 0, 0), HorizontalAlignment = System.Windows.HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Opacity = 0, Visibility = Visibility.Collapsed };

    private readonly TasksPage _tasks;
    private readonly StatsPage _stats;
    private readonly SettingsPage _settings;
    private Page _page;

    private readonly DispatcherTimer _watch = new(DispatcherPriority.Normal) { Interval = TimeSpan.FromMilliseconds(80) };
    private readonly DispatcherTimer _hoverDelay = new(DispatcherPriority.Normal) { Interval = TimeSpan.FromMilliseconds(110) };
    private nint _hwnd, _before;
    private bool _open, _keyboardOpen, _away, _moving;
    private DateTime _outsideSince = DateTime.MaxValue;

    public nint Handle => _hwnd;
    /// <summary>The monitor this notch sits on.</summary>
    public nint Screen { get; private set; }

    public static readonly DependencyProperty RadiusProperty = DependencyProperty.Register(nameof(Radius), typeof(double), typeof(NotchWindow),
        new PropertyMetadata(10d, (o, e) => ((NotchWindow)o)._body.CornerRadius = new CornerRadius(0, 0, (double)e.NewValue, (double)e.NewValue)));
    public double Radius { get => (double)GetValue(RadiusProperty); set => SetValue(RadiusProperty, value); }

    public NotchWindow(NotchHost host, nint screen)
    {
        (_host, _engine, Screen) = (host, host.Engine, screen);
        Title = "Notch";
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ResizeMode = ResizeMode.NoResize;
        ShowInTaskbar = ShowActivated = false;
        Topmost = true;
        WindowStartupLocation = WindowStartupLocation.Manual;
        (Width, Height, Left, Top) = (SheetWidth, SheetHeight, 0, 0);
        UseLayoutRounding = true;
        TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);

        _tasks = new TasksPage(_engine, host.Sounds);
        _stats = new StatsPage(_engine);
        _settings = new SettingsPage(host.Settings);
        _page = _tasks;
        Build();

        _watch.Tick += (_, _) => WatchMouse();
        _hoverDelay.Tick += (_, _) => { _hoverDelay.Stop(); if (_body.IsMouseOver) Open(keyboard: false); };
        Deactivated += (_, _) => { _keyboardOpen = false; _tasks.CommitEdits(); };
        PreviewKeyDown += OnKey;
        ApplySettings();
        Radius = 10;
        _body.CornerRadius = new CornerRadius(0, 0, 10, 10);
    }

    internal TasksPage Tasks => _tasks;
    internal SettingsPage SettingsView => _settings;
    internal StatsPage StatsView => _stats;
    public bool IsOpen => _open;
    /// <summary>For the UI probe: ignore where the real mouse is.</summary>
    internal bool IgnoreMouse { get; set; }
    internal FrameworkElement Shape => _shape;

    private void Build()
    {
        static System.Windows.Shapes.Path MakeEar(string data) => new() { Data = Geometry.Parse(data), Fill = Theme.Black, Width = Ear, Height = Ear, VerticalAlignment = VerticalAlignment.Top };
        var bar = new Grid { Height = BarHeight, VerticalAlignment = VerticalAlignment.Top };
        _count.RenderTransform = _pop;
        _count.RenderTransformOrigin = new System.Windows.Point(0.5, 0.5);
        _title.MaxWidth = 230;
        _title.TextTrimming = TextTrimming.CharacterEllipsis;
        _title.Margin = new Thickness(0, 0, 0, 1);
        _closed.Children.Add(_title);
        _closed.Children.Add(_time);
        foreach (var b in new[] { _statsButton, _soundButton, _gearButton })
        {
            _header.Children.Add(b);
            b.MouseEnter += (_, _) => _tip.Text = b.Label;
            b.MouseLeave += (_, _) => _tip.Text = "";
        }
        _statsButton.Click += () => Go(_page == _stats ? _tasks : _stats);
        _gearButton.Click += () => Go(_page == _settings ? _tasks : _settings);
        _soundButton.Click += () => { _host.Settings.Sounds = !_host.Settings.Sounds; _host.SettingsChanged(); _host.Sounds.Add(); };
        foreach (var e in new UIElement[] { _count, _closed, _tip, _header }) bar.Children.Add(e);

        var inside = new Grid();
        inside.Children.Add(_stage);
        inside.Children.Add(bar);
        _body.Child = inside;
        foreach (var p in new Page[] { _tasks, _stats, _settings }) Attach(p);
        _tasks.NeedsKeyboard += TakeKeyboard;
        _tasks.Landed += Pop;
        WireSettings();

        // Ears overlap the body by a hair, so no line of background shows between them.
        var (left, right) = (MakeEar("M0,0 L10,0 L10,10 A10,10 0 0 0 0,0 Z"), MakeEar("M10,0 L0,0 L0,10 A10,10 0 0 1 10,0 Z"));
        left.Margin = new Thickness(0, 0, -0.5, 0);
        right.Margin = new Thickness(-0.5, 0, 0, 0);
        foreach (var e in new UIElement[] { left, _body, right }) _shape.Children.Add(e);
        _shape.RenderTransform = _slide;
        Content = new Grid { Children = { _shape } };
        _body.MouseEnter += (_, _) => { if (!_open) { _hoverDelay.Stop(); _hoverDelay.Start(); } };
        _body.MouseLeftButtonUp += (_, _) => { if (!_open) Open(keyboard: false); };
    }

    private void Attach(Page p)
    {
        p.Visibility = p == _page ? Visibility.Visible : Visibility.Collapsed;
        p.HeightChanged += () => { if (_open && p == _page) Grow(); };
        _stage.Children.Add(p);
    }

    private void WireSettings()
    {
        _settings.Changed += _host.SettingsChanged;
        _settings.NeedsKeyboard += TakeKeyboard;
        _settings.OpenFolder += _host.OpenFolder;
        _settings.Quit += _host.AskToQuit;
        _settings.TryShortcut = _host.SetHotkey;
    }

    // ---- window and screen ------------------------------------------------------------------------------------------

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        _hwnd = new WindowInteropHelper(this).Handle;
        HwndSource.FromHwnd(_hwnd)!.AddHook(Messages);
        Native.SetWindowLongPtr(_hwnd, Native.GWL_EXSTYLE, Native.GetWindowLongPtr(_hwnd, Native.GWL_EXSTYLE) | Native.WS_EX_TOOLWINDOW);
        ApplyCapture();
        Place();
        Refresh();
    }

    private nint Messages(nint hwnd, int msg, nint w, nint l, ref bool handled)
    {
        switch (msg)
        {
            // Clicking the notch must not take the keyboard away from the app you are in. Text boxes ask for it themselves.
            case Native.WM_MOUSEACTIVATE:
                handled = true;
                return Native.MA_NOACTIVATE;
            case Native.WM_DPICHANGED:
                Dispatcher.BeginInvoke(Place);
                break;
        }
        return 0;
    }

    private void Place()
    {
        if (_hwnd == 0) return;
        var m = Native.MonitorInfo(Screen).Monitor;
        var scale = Native.GetDpiForMonitor(Screen, 0, out var dpi, out _) == 0 ? dpi / 96d : 1;
        var (w, h) = ((int)Math.Round(SheetWidth * scale), (int)Math.Round(SheetHeight * scale));
        // Twice: crossing to a screen with another scale makes Windows resize the window during the first call.
        for (var i = 0; i < 2; i++)
            Native.SetWindowPos(_hwnd, Native.HWND_TOPMOST, m.Left + (m.Width - w) / 2, m.Top, w, h, Native.SWP_NOACTIVATE);
    }

    public void MoveTo(nint screen, bool animate)
    {
        if (_moving) return;
        if (screen == Screen || !animate || _away)
        {
            Screen = screen;
            Place();
            return;
        }
        // Slip off the top of one screen and come down on the other.
        _moving = true;
        _slide.To(TranslateTransform.YProperty, -BarHeight - 4, 130, null, () =>
        {
            _moving = false;
            Screen = screen;
            Place();
            _slide.To(TranslateTransform.YProperty, 0, 260);
        });
    }

    /// <summary>Slides out of the way of a full-screen app, and back.</summary>
    public void Tuck(bool away)
    {
        // The shortcut works over full screen too: the notch stays while you type, then hides again.
        if (away && _open && IsActive) away = false;
        if (_away == away || _moving) return;
        _away = away;
        if (away)
        {
            Close(giveBack: false);
            _slide.To(TranslateTransform.YProperty, -BarHeight - 4, 160, null, () => { if (_away) Hide(); });
            return;
        }
        if (!IsVisible) Show();
        Place();
        _slide.To(TranslateTransform.YProperty, 0, 260);
    }

    private void ApplyCapture()
    {
        if (_hwnd != 0) Native.SetWindowDisplayAffinity(_hwnd, _engine.State.Settings.HideFromCapture ? Native.WDA_EXCLUDEFROMCAPTURE : Native.WDA_NONE);
    }

    // ---- opening and closing ----------------------------------------------------------------------------------------

    public void Open(bool keyboard)
    {
        if (keyboard) _keyboardOpen = true;
        if (!_open)
        {
            _open = true;
            Tuck(false);
            _host.Opened(this);
            _outsideSince = DateTime.MaxValue;
            Show(_tasks);
            _stage.Visibility = Visibility.Visible;
            _header.IsHitTestVisible = true;
            _closed.To(OpacityProperty, 0, 90);
            _header.To(OpacityProperty, 1, 200);
            _stage.To(OpacityProperty, 1, 260);
            Refresh();
            Grow();
            _watch.Start();
        }
        if (!keyboard) return;
        Go(_tasks);
        _tasks.FocusAdd();
    }

    public void OpenSettings() { Open(keyboard: true); Go(_settings); }

    public void Close(bool giveBack)
    {
        if (!_open) return;
        _tasks.CommitEdits();
        _open = _keyboardOpen = false;
        _body.Tag = null;
        _watch.Stop();
        _tip.Text = "";
        _header.IsHitTestVisible = false;
        _header.To(OpacityProperty, 0, 90);
        _stage.To(OpacityProperty, 0, 120, null, () => { if (!_open) _stage.Visibility = Visibility.Collapsed; });
        _closed.To(OpacityProperty, 1, 240);
        this.To(RadiusProperty, 10, 220);
        _body.To(HeightProperty, BarHeight, 280);
        Refresh();
        if (giveBack && IsActive && Native.IsWindow(_before)) Native.SetForegroundWindow(_before);
        Keyboard.ClearFocus();
    }

    private void Grow()
    {
        _body.To(WidthProperty, OpenWidth, 340, Theme.Spring);
        _body.To(HeightProperty, BarHeight + 4 + _page.ContentHeight + 4, 340, Theme.Spring);
        this.To(RadiusProperty, 20, 200);
    }

    /// <summary>Moving the mouse away closes the notch, unless you are in the middle of something.</summary>
    private void WatchMouse()
    {
        if (!_open || IgnoreMouse || !Native.GetCursorPos(out var p)) return;
        var at = _body.PointToScreen(default);
        var scale = VisualTreeHelper.GetDpi(this).DpiScaleX;
        var area = new Rect(at.X, at.Y, _body.ActualWidth * scale, _body.ActualHeight * scale);
        area.Inflate(14 * scale, 14 * scale);
        if (area.Contains(p.X, p.Y))
        {
            _outsideSince = DateTime.MaxValue;
            _keyboardOpen = false;
            return;
        }
        var busy = _tasks.IsDragging || (IsActive && (_keyboardOpen || _tasks.IsBusy || _settings.Recording));
        if (busy) { _outsideSince = DateTime.MaxValue; return; }
        if (_outsideSince == DateTime.MaxValue) _outsideSince = DateTime.UtcNow;
        else if (DateTime.UtcNow - _outsideSince > TimeSpan.FromMilliseconds(320)) Close(giveBack: true);
    }

    private void TakeKeyboard()
    {
        if (IsActive) return;
        _before = Native.GetForegroundWindow();
        Activate();
    }

    private void OnKey(object sender, System.Windows.Input.KeyEventArgs e)
    {
        if (e.Key != Key.Escape || _settings.Recording || _tasks.Rows.Values.Any(r => r.IsEditing)) return;
        e.Handled = true;
        if (_page != _tasks) Go(_tasks);
        else Close(giveBack: true);
    }

    internal void Go(Page page)
    {
        if (page == _page) return;
        Show(page);
        _stage.Opacity = 0;
        _stage.To(OpacityProperty, 1, 200);
        Grow();
    }

    private void Show(Page page)
    {
        _tasks.CommitEdits();
        _page = page;
        foreach (Page p in _stage.Children) p.Visibility = p == page ? Visibility.Visible : Visibility.Collapsed;
        _statsButton.Icon = page == _stats ? Icons.Tasks : Icons.Stats;
        _statsButton.SetLabel(page == _stats ? "Tasks" : "Stats");
        _gearButton.Icon = page == _settings ? Icons.Tasks : Icons.Gear;
        _gearButton.SetLabel(page == _settings ? "Tasks" : "Settings");
        _tip.Text = "";
        _settings.SetShortcutNote(_host.ShortcutNote);
        page.Refresh();
    }

    // ---- what it shows ----------------------------------------------------------------------------------------------

    public void Refresh()
    {
        _count.Text = _open ? $"{_engine.Left} LEFT" : _engine.Left.ToString();
        _count.Ink = _engine.Left == 0 ? Theme.Faint : Theme.Accent;
        var current = _engine.Current;
        _title.Text = current?.Title ?? "Add a task";
        _title.Foreground = _engine.Running ? Theme.Text : Theme.Dim;
        _time.Visibility = current is null ? Visibility.Collapsed : Visibility.Visible;
        // The tasks page moves its rows even while closed, so it is right the moment it opens.
        _tasks.Refresh();
        if (_open && _page != _tasks) _page.Refresh();
        _time.Text = "";
        RefreshClock();
        FitClosed();
    }

    public void RefreshClock()
    {
        // Called four times a second; most of the time nothing has changed and there is nothing to do.
        var text = _engine.Current is not { } t ? "" : _engine.OnBreak ? "BREAK" : TimeText.ForTask(t);
        if (_time.Text == text) return;
        _time.Text = text;
        if (_engine.Current is { } now)
            _time.Ink = _engine.OnBreak ? Theme.Faint : now.PlannedSeconds is { } p && now.ElapsedSeconds >= p ? Theme.Over : Theme.Accent;
        if (_open) _tasks.Clock();
        FitClosed();
    }

    /// <summary>Closed, the notch is only as wide as what it says.</summary>
    private void FitClosed()
    {
        if (_open) return;
        _closed.Measure(new System.Windows.Size(double.PositiveInfinity, double.PositiveInfinity));
        _count.Measure(new System.Windows.Size(double.PositiveInfinity, double.PositiveInfinity));
        var width = Math.Ceiling(Math.Max(170, _count.DesiredSize.Width + _closed.DesiredSize.Width + 34));
        if (_body.Tag is double was && was == width) return;
        _body.Tag = width;
        _body.To(WidthProperty, width, double.IsNaN(_body.Width) ? 0 : 300);
    }

    public void Pop()
    {
        if (!Theme.Motion) return;
        foreach (var p in new[] { ScaleTransform.ScaleXProperty, ScaleTransform.ScaleYProperty })
        {
            _pop.BeginAnimation(p, null);
            _pop.SetValue(p, 1.5);
            _pop.To(p, 1, 380);
        }
    }

    public void ApplySettings()
    {
        _soundButton.Icon = _host.Settings.Sounds ? Icons.SoundOn : Icons.SoundOff;
        _soundButton.SetLabel(_host.Settings.Sounds ? "Sounds on" : "Sounds off");
        if (_page == _settings) _settings.Refresh();
        ApplyCapture();
    }

    public void Shutdown()
    {
        _watch.Stop();
        _hoverDelay.Stop();
        base.Close();
    }
}
