using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Threading;
using Notch.Core;

namespace Notch.App;

/// <summary>The task you are on, the queue behind it, and the line you type into.</summary>
internal sealed class TasksPage : Page
{
    private const int PageSize = 7;
    private readonly TaskEngine _engine;
    private readonly Sounds _sounds;
    private readonly Dictionary<Guid, TaskRow> _rows = [];
    private readonly Rectangle _divider = new() { Width = PageWidth - 16, Height = 1, Fill = Theme.Line };
    private readonly StackPanel _more = new() { Orientation = System.Windows.Controls.Orientation.Horizontal, Height = 22 };
    private readonly PixelLink _moreText = new("", Theme.Faint);
    private readonly PixelButton _back = new(Icons.Back, "Previous tasks", 22), _next = new(Icons.Next, "More tasks", 22);
    private readonly Grid _addRow = new() { Width = PageWidth, Height = 36, Background = Brushes.Transparent, Cursor = System.Windows.Input.Cursors.IBeam };
    private readonly System.Windows.Controls.TextBox _add = Ui.Box(13);
    private readonly TextBlock _hint = Ui.Text("", 13, Theme.Faint);
    private readonly Grid _footer = new() { Width = PageWidth, Height = 34 };
    private readonly Line _dashes = new() { X2 = PageWidth - 16, Stroke = Theme.Line, StrokeThickness = 1, StrokeDashArray = [3, 3] };
    private readonly DispatcherTimer _undo = new() { Interval = TimeSpan.FromSeconds(6) };
    private int _page;
    private List<TaskItem>? _dragOrder;

    public event Action? NeedsKeyboard;
    /// <summary>A finished task reached the counter in the notch.</summary>
    public event Action? Landed;

    public TasksPage(TaskEngine engine, Sounds sounds)
    {
        (_engine, _sounds) = (engine, sounds);
        Put(_divider, 8, 0);
        _more.Children.Add(_back); _more.Children.Add(_moreText); _more.Children.Add(_next);
        _back.Click += () => Turn(-1);
        _next.Click += () => Turn(1);
        _moreText.Click += () => Turn(1);
        Put(_more, 26, 0);

        var plus = new PixelButton(Icons.Plus, "Add a task", 28) { HorizontalAlignment = HorizontalAlignment.Left };
        plus.SetInk(Theme.Accent, Theme.Accent);
        plus.Click += FocusAdd;
        _add.Margin = _hint.Margin = new Thickness(32, 0, 12, 0);
        _hint.IsHitTestVisible = false;
        System.Windows.Automation.AutomationProperties.SetName(_add, "Add a task");
        _add.TextChanged += (_, _) => _hint.Visibility = _add.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        _add.PreviewKeyDown += OnAddKey;
        _add.PreviewMouseLeftButtonDown += (_, _) => { if (!_add.IsKeyboardFocused) FocusAdd(); };
        _addRow.MouseLeftButtonDown += (_, e) => { FocusAdd(); e.Handled = true; };
        foreach (var e in new UIElement[] { plus, _hint, _add }) _addRow.Children.Add(e);
        Put(_addRow, 0, 0);
        Put(_dashes, 8, 0);
        Put(_footer, 0, 0);

        MouseLeftButtonDown += (_, _) => FocusAdd();
        _undo.Tick += (_, _) => { _undo.Stop(); _engine.ForgetDeleted(); };
    }

    public bool IsBusy => _add.Text.Length > 0 || _rows.Values.Any(r => r.IsEditing);
    public bool IsDragging => _dragOrder is not null;
    internal System.Windows.Controls.TextBox AddBox => _add;
    internal IReadOnlyDictionary<Guid, TaskRow> Rows => _rows;

    public void FocusAdd()
    {
        NeedsKeyboard?.Invoke();
        _add.Focus();
        Keyboard.Focus(_add);
    }

    public void CommitEdits()
    {
        foreach (var r in _rows.Values.ToList()) r.EndEdit(true);
    }

    private void OnAddKey(object sender, System.Windows.Input.KeyEventArgs e)
    {
        if (e.Key != Key.Enter) return;
        e.Handled = true;
        if (Keyboard.Modifiers == ModifierKeys.Control)
        {
            if (_engine.Current is { } current && _rows.TryGetValue(current.Id, out var row)) FinishRow(row);
            return;
        }
        Submit();
    }

    public void Submit()
    {
        if (_engine.Add(_add.Text) is null) return;
        _add.Clear();
        _sounds.Add();
        // Show the page the new task landed on.
        var last = LastPage;
        if (_page != last) { _page = last; Refresh(); }
    }

    private int LastPage => Math.Max(0, (_engine.Left - 2) / PageSize);

    internal void Turn(int by)
    {
        // The label walks forward and wraps, so one spot is enough to flip through everything.
        _page = _page + by > LastPage ? 0 : Math.Max(0, _page + by);
        Refresh();
    }

    private void FinishRow(TaskRow row)
    {
        if (!row.PlayFinish()) return;
        _sounds.Done();
        Fly(row);
        After(Theme.Motion ? 520 : 0, () => _engine.Finish(row.Task.Id));
    }

    /// <summary>The ring breaks into pixels that fly up to the counter.</summary>
    private void Fly(TaskRow row)
    {
        if (!Theme.Motion || !IsVisible) { Landed?.Invoke(); return; }
        var from = new System.Windows.Point(18, GetTop(row) + row.Height / 2);
        for (var i = 0; i < 7; i++)
        {
            var angle = i * Math.Tau / 7;
            var bit = Put(new Rectangle { Width = 3, Height = 3, Fill = Theme.Accent, IsHitTestVisible = false }, from.X + 10 * Math.Cos(angle), from.Y + 10 * Math.Sin(angle));
            SetZIndex(bit, 20);
            var last = i == 6;
            After(60 + i * 28, () =>
            {
                bit.To(LeftProperty, 10, 330, new System.Windows.Media.Animation.SineEase());
                bit.To(TopProperty, -22, 330, new System.Windows.Media.Animation.CubicEase { EasingMode = System.Windows.Media.Animation.EasingMode.EaseIn }, () =>
                {
                    Children.Remove(bit);
                    if (last) Landed?.Invoke();
                });
            });
        }
    }

    private void After(int ms, Action act)
    {
        if (ms <= 0) { act(); return; }
        var t = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(ms) };
        t.Tick += (_, _) => { t.Stop(); act(); };
        t.Start();
    }

    private TaskRow RowFor(TaskItem task)
    {
        if (_rows.TryGetValue(task.Id, out var row)) return row;
        row = _rows[task.Id] = Put(new TaskRow(task), 0, double.NaN);
        row.Finish += FinishRow;
        row.Delete += r => { _engine.Delete(r.Task.Id); _undo.Stop(); _undo.Start(); };
        row.Play += r => { _sounds.Resume(); if (ReferenceEquals(r.Task, _engine.Current)) _engine.SetPaused(false); else _engine.Start(r.Task.Id); };
        row.Pause += _ => { _sounds.Pause(); _engine.SetPaused(true); };
        row.Edited += (r, text) => { _engine.Edit(r.Task.Id, text); if (_engine.LastDeleted is not null) { _undo.Stop(); _undo.Start(); } };
        row.NeedsKeyboard += () => NeedsKeyboard?.Invoke();
        row.Dragged += OnDragged;
        row.Dropped += OnDropped;
        return row;
    }

    private void OnDragged(TaskRow row, double top)
    {
        _dragOrder ??= OnPage().ToList();
        var first = _dragOrder.Sum(t => _rows[t.Id].RowHeight);
        var start = QueueTop;
        top = Math.Clamp(top, start - 4, start + first - row.Height + 4);
        row.BeginAnimation(TopProperty, null);
        SetTop(row, top);

        var middle = top + row.Height / 2;
        _dragOrder.Remove(row.Task);
        var (y, index) = (start, 0);
        foreach (var t in _dragOrder)
        {
            var h = _rows[t.Id].RowHeight;
            if (middle < y + h / 2) break;
            y += h; index++;
        }
        _dragOrder.Insert(index, row.Task);
        PlaceQueue(_dragOrder, except: row);
    }

    private void OnDropped(TaskRow row)
    {
        if (_dragOrder is not { } order) return;
        _dragOrder = null;
        _engine.MoveInQueue(row.Task.Id, _page * PageSize + order.IndexOf(row.Task));
        Refresh();
    }

    private IEnumerable<TaskItem> OnPage() => _engine.Queue.Skip(_page * PageSize).Take(PageSize);
    private double QueueTop => _engine.Current is { } c ? _rows[c.Id].RowHeight + 9 : 0;

    private double PlaceQueue(IReadOnlyList<TaskItem> tasks, TaskRow? except = null)
    {
        var y = QueueTop;
        foreach (var t in tasks)
        {
            var row = RowFor(t);
            if (row != except) MoveTo(row, y);
            y += row.RowHeight;
        }
        return y;
    }

    private void MoveTo(TaskRow row, double y)
    {
        if (double.IsNaN(GetTop(row)))
        {
            SetTop(row, y);
            row.Opacity = 0;
            row.To(OpacityProperty, 1, 200);
        }
        else row.To(TopProperty, y, IsVisible ? 260 : 0);
    }

    public override void Refresh()
    {
        if (_dragOrder is not null) return;
        _page = Math.Clamp(_page, 0, LastPage);
        var onPage = OnPage().ToList();
        var shown = onPage.Select(t => t.Id).ToHashSet();
        if (_engine.Current is { } now) shown.Add(now.Id);
        foreach (var (id, row) in _rows.Where(r => !shown.Contains(r.Key)).ToList())
        {
            _rows.Remove(id);
            row.IsHitTestVisible = false;
            row.To(OpacityProperty, 0, 140, null, () => Children.Remove(row));
        }

        double y = 0;
        if (_engine.Current is { } current)
        {
            var row = RowFor(current);
            row.Show(true, _engine.OnBreak, 1);
            MoveTo(row, 0);
            y = row.RowHeight;
        }
        for (var i = 0; i < onPage.Count; i++) RowFor(onPage[i]).Show(false, false, Math.Max(0.62, 1 - i * 0.06));
        if (onPage.Count > 0) y = PlaceQueue(onPage);
        _divider.Visibility = onPage.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        SetTop(_divider, QueueTop - 5);

        var rest = _engine.Left - 1 - _page * PageSize - onPage.Count;
        _more.Visibility = LastPage > 0 ? Visibility.Visible : Visibility.Collapsed;
        _moreText.Text = rest > 0 ? $"+{rest} MORE" : "BACK TO TOP";
        _back.Visibility = _page > 0 ? Visibility.Visible : Visibility.Collapsed;
        _next.Visibility = rest > 0 ? Visibility.Visible : Visibility.Collapsed;
        SetTop(_more, y);
        if (LastPage > 0) y += 22;

        _hint.Text = _engine.Left == 0 ? "Nothing on. Add the next thing." : "Add a task · end with 20m to time it";
        SetTop(_addRow, y);
        y += 36;
        y = Footer(y);
        SetHeight(y + 6);
    }

    private double Footer(double y)
    {
        _footer.Children.Clear();
        var deleted = _engine.LastDeleted;
        var done = _engine.DoneOn(_engine.Today).FirstOrDefault();
        _dashes.Visibility = _footer.Visibility = deleted is null && done is null ? Visibility.Collapsed : Visibility.Visible;
        if (_footer.Visibility != Visibility.Visible) return y;

        var title = new SlidingText { Margin = new Thickness(32, 0, 90, 0), VerticalAlignment = VerticalAlignment.Center, Ink = Theme.Faint };
        title.SetFont(13, FontWeights.Normal);
        _footer.Children.Add(title);
        if (deleted is not null)
        {
            title.Text = $"Deleted “{deleted.Title}”";
            var undo = new PixelLink("UNDO", Theme.Accent) { HorizontalAlignment = System.Windows.HorizontalAlignment.Right };
            undo.Click += () => { _undo.Stop(); _engine.UndoDelete(); };
            _footer.Children.Add(undo);
        }
        else
        {
            title.Text = done!.Title;
            title.Loaded += (_, _) => title.Strike(false);
            var ring = new RingButton { Done = true, HorizontalAlignment = System.Windows.HorizontalAlignment.Left };
            ring.SetLabel("Not done after all");
            ring.Click += () => _engine.Restore(done.Id);
            _footer.Children.Add(ring);
            _footer.Children.Add(new PixelText { Text = TimeText.Clock(done.ElapsedSeconds), Ink = Theme.Faint, HorizontalAlignment = System.Windows.HorizontalAlignment.Right, Margin = new Thickness(0, 0, 10, 0) });
        }
        SetTop(_dashes, y + 3);
        SetTop(_footer, y + 6);
        return y + 40;
    }

    public void Clock()
    {
        if (_engine.Current is { } c && _rows.TryGetValue(c.Id, out var row)) row.Clock();
    }
}
