using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Notch.Core;

namespace Notch.App;

/// <summary>One open task: ring, title, and the buttons that appear on hover.</summary>
internal sealed class TaskRow : Grid
{
    private readonly RingButton _ring = new() { Margin = new Thickness(0, 0, 4, 0) };
    private readonly SlidingText _title = new();
    private readonly TextBlock _site = Ui.Text("", 10.5, Theme.Faint);
    private readonly StackPanel _words = new() { VerticalAlignment = VerticalAlignment.Center, Background = Brushes.Transparent, Cursor = System.Windows.Input.Cursors.IBeam };
    private readonly System.Windows.Controls.TextBox _box = Ui.Box(13);
    private readonly PixelLink _open = new("OPEN", Theme.Accent);
    private readonly PixelText _time = new() { Margin = new Thickness(6, 0, 6, 0) };
    private readonly PixelButton _delete = new(Icons.Close, "Delete task"), _play = new(Icons.Play, "Start this task"), _pause = new(Icons.Pause, "Take a break");
    private System.Windows.Point? _pressed;
    private bool _dragging, _finishing, _current, _onBreak;

    public TaskItem Task { get; }
    public bool IsEditing { get; private set; }
    public bool IsDragging => _dragging;

    public event Action<TaskRow>? Finish, Delete, Play, Pause, Dropped, EditClosed;
    public event Action<TaskRow, double>? Dragged;
    public event Action<TaskRow, string>? Edited;
    public event Action? NeedsKeyboard;

    public TaskRow(TaskItem task)
    {
        Task = task;
        Width = Page.PageWidth;
        Background = Brushes.Transparent;
        foreach (var w in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto }) ColumnDefinitions.Add(new ColumnDefinition { Width = w });

        var hover = new Border { CornerRadius = new CornerRadius(8), Background = Theme.Hover, Opacity = 0, IsHitTestVisible = false };
        SetColumnSpan(hover, 3);
        Children.Add(hover);

        _words.Children.Add(_title);
        _words.Children.Add(_site);
        SetColumn(_words, 1);
        SetColumn(_box, 1);
        _box.Visibility = Visibility.Collapsed;
        System.Windows.Automation.AutomationProperties.SetName(_box, "Edit task");

        var right = new StackPanel { Orientation = System.Windows.Controls.Orientation.Horizontal, Margin = new Thickness(6, 0, 4, 0) };
        foreach (var e in new UIElement[] { _open, _delete, _time, _play, _pause }) right.Children.Add(e);
        SetColumn(right, 2);
        foreach (var e in new UIElement[] { _ring, _words, _box, right }) Children.Add(e);

        _ring.Click += () => Finish?.Invoke(this);
        _delete.Click += () => Delete?.Invoke(this);
        _play.Click += () => Play?.Invoke(this);
        _pause.Click += () => Pause?.Invoke(this);
        _open.Click += OpenLink;

        MouseEnter += (_, _) => { hover.To(OpacityProperty, _current ? 0 : 1, 90); _title.Slide(true); Buttons(); };
        MouseLeave += (_, _) => { if (_dragging) return; hover.To(OpacityProperty, 0, 160); _title.Slide(false); Buttons(); };

        _box.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter) { e.Handled = true; EndEdit(true); }
            else if (e.Key == Key.Escape) { e.Handled = true; EndEdit(false); }
        };
        _box.LostKeyboardFocus += (_, _) => EndEdit(true);
    }

    public double RowHeight => (_current ? 42 : 32) + (Task.Link is null ? 0 : 10);

    public void Show(bool current, bool onBreak, double fade)
    {
        (_current, _onBreak) = (current, onBreak);
        Height = RowHeight;
        _title.Text = Task.Title;
        _title.SetFont(current ? 15 : 13, current ? FontWeights.SemiBold : FontWeights.Normal);
        _title.Ink = current && !onBreak ? Theme.Text : Theme.Dim;
        _site.Text = Task.Link is null ? "" : TaskParser.SiteName(Task.Link);
        _site.Visibility = Task.Link is null ? Visibility.Collapsed : Visibility.Visible;
        _words.Opacity = current ? 1 : fade;
        _ring.Track = current && !onBreak ? Theme.Dim : Theme.Faint;
        _box.FontSize = current ? 15 : 13;
        _play.SetInk(current ? Theme.Accent : Theme.Dim, Theme.Accent);
        _play.SetLabel(current ? "Back to work" : "Start this task");
        Clock();
        Buttons();
    }

    public void Clock()
    {
        var started = Task.ElapsedSeconds >= 1;
        _time.Text = _current || started ? TimeText.ForTask(Task) : Task.PlannedSeconds is { } s ? TimeText.Planned(s) : "";
        var over = Task.PlannedSeconds is { } p && Task.ElapsedSeconds >= p;
        _time.Ink = over ? Theme.Over : _current && !_onBreak ? Theme.Accent : Theme.Faint;
        _ring.Progress = Task.PlannedSeconds is { } plan and > 0 ? Task.ElapsedSeconds / plan : 0;
    }

    private void Buttons()
    {
        var hot = IsMouseOver && !IsEditing && !_finishing;
        static Visibility If(bool b) => b ? Visibility.Visible : Visibility.Collapsed;
        _open.Visibility = If(Task.Link is not null && !IsEditing);
        _delete.Visibility = If(hot);
        _time.Visibility = If(!IsEditing && (_current || (!hot && _time.Text.Length > 0)));
        _play.Visibility = If(_current ? _onBreak && !IsEditing : hot);
        _pause.Visibility = If(_current && !_onBreak && !IsEditing);
    }

    private void OpenLink()
    {
        if (TaskParser.NormalizeLink(Task.Link) is not { } link) return;
        try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(link) { UseShellExecute = true })?.Dispose(); }
        catch (System.ComponentModel.Win32Exception) { /* no browser is set, or the person said no */ }
    }

    /// <summary>Fills the ring and crosses the title out. Returns false if that already started.</summary>
    public bool PlayFinish()
    {
        if (_finishing) return false;
        _finishing = true;
        EndEdit(true);
        _ring.Done = true;
        _title.Slide(false);
        _title.Ink = Theme.Dim;
        _title.Strike(true);
        Buttons();
        return true;
    }

    public void BeginEdit()
    {
        if (IsEditing || _finishing) return;
        NeedsKeyboard?.Invoke();
        IsEditing = true;
        _box.Text = TaskParser.ToEditText(Task);
        _words.Visibility = Visibility.Collapsed;
        _box.Visibility = Visibility.Visible;
        Buttons();
        UpdateLayout();
        _box.Focus();
        _box.CaretIndex = Task.Title.Length;
    }

    public void EndEdit(bool save)
    {
        if (!IsEditing) return;
        IsEditing = false;
        _box.Visibility = Visibility.Collapsed;
        _words.Visibility = Visibility.Visible;
        Buttons();
        if (save && _box.Text != TaskParser.ToEditText(Task)) Edited?.Invoke(this, _box.Text);
        EditClosed?.Invoke(this);
    }

    internal System.Windows.Controls.TextBox EditBox => _box;
    internal RingButton Ring => _ring;
    internal PixelButton PlayButton => _play;
    internal PixelButton PauseButton => _pause;
    internal PixelButton DeleteButton => _delete;

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        if (IsEditing || _finishing) return;
        _pressed = e.GetPosition(this);
        CaptureMouse();
        e.Handled = true;
    }

    protected override void OnMouseMove(System.Windows.Input.MouseEventArgs e)
    {
        if (_pressed is not { } from || !IsMouseCaptured) return;
        if (!_dragging && (_current || Math.Abs(e.GetPosition(this).Y - from.Y) < 5)) return;
        if (!_dragging) { _dragging = true; System.Windows.Controls.Panel.SetZIndex(this, 10); Cursor = System.Windows.Input.Cursors.SizeNS; }
        Dragged?.Invoke(this, e.GetPosition((IInputElement)Parent).Y - from.Y);
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        var (from, dragged) = (_pressed, _dragging);
        _pressed = null;
        ReleaseMouseCapture();
        if (from is null) return;
        e.Handled = true;
        if (!dragged && _words.IsVisible && new Rect(_words.RenderSize).Contains(e.GetPosition(_words))) BeginEdit();
    }

    protected override void OnLostMouseCapture(System.Windows.Input.MouseEventArgs e)
    {
        if (!_dragging) return;
        _dragging = false;
        _pressed = null;
        Cursor = null;
        System.Windows.Controls.Panel.SetZIndex(this, 0);
        Dropped?.Invoke(this);
    }
}
