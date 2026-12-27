using System.Globalization;

namespace Notch.Core;

public sealed record DayCount(DateOnly Day, int Done);

public sealed record Stats(int DoneToday, double FocusToday, int TotalDone, double TotalFocus, int Streak, IReadOnlyList<DayCount> Week);

/// <summary>One task at a time, a queue behind it, and the clock. No UI and no threads: call it from one thread.</summary>
public sealed class TaskEngine(AppState state, Func<DateTimeOffset> now)
{
    /// <summary>A longer silence between ticks means the PC slept or hung, and that is not work.</summary>
    public static readonly TimeSpan MaxTick = TimeSpan.FromSeconds(10);

    private DateTimeOffset _lastTick = now();
    private bool _away;
    private (TaskItem Task, int Index)? _deleted;

    public AppState State { get; } = state;

    /// <summary>Tasks, their order or the pause state changed. Plain clock ticks do not raise it.</summary>
    public event Action? Changed;
    public event Action<TaskItem>? TimeUp;

    public TaskItem? Current => State.Open.Count > 0 ? State.Open[0] : null;
    public IEnumerable<TaskItem> Queue => State.Open.Skip(1);
    public int Left => State.Open.Count;
    public bool OnBreak => State.Paused || _away;
    public bool Running => Current is not null && !OnBreak;
    public TaskItem? LastDeleted => _deleted?.Task;

    public TaskItem? Add(string? text)
    {
        if (TaskParser.Parse(text) is not { } p) return null;
        Tick();
        var task = new TaskItem { Title = p.Title, Link = p.Link, PlannedSeconds = p.PlannedSeconds, CreatedAt = now() };
        // The first task of an empty list starts right away, even if the last one ended on a break.
        if (State.Open.Count == 0) State.Paused = false;
        State.Open.Add(task);
        Raise();
        return task;
    }

    public bool Finish(Guid id)
    {
        Tick();
        var index = IndexOf(id);
        if (index < 0) return false;
        var task = State.Open[index];
        State.Open.RemoveAt(index);
        task.DoneAt = now();
        State.Done.Insert(0, task);
        Raise();
        return true;
    }

    /// <summary>Puts a finished task back at the front of the queue without interrupting the current one.</summary>
    public bool Restore(Guid id)
    {
        Tick();
        var task = State.Done.Find(t => t.Id == id);
        if (task is null) return false;
        State.Done.Remove(task);
        task.DoneAt = null;
        State.Open.Insert(Math.Min(1, State.Open.Count), task);
        Raise();
        return true;
    }

    /// <summary>Makes a queued task the current one. The old one waits at the front of the queue with its time kept.</summary>
    public bool Start(Guid id)
    {
        Tick();
        var index = IndexOf(id);
        if (index < 0) return false;
        var task = State.Open[index];
        State.Open.RemoveAt(index);
        State.Open.Insert(0, task);
        State.Paused = false;
        Raise();
        return true;
    }

    /// <summary>Re-reads the whole line, so the time and link can be changed too. An empty line deletes the task.</summary>
    public void Edit(Guid id, string? text)
    {
        var index = IndexOf(id);
        if (index < 0) return;
        if (TaskParser.Parse(text) is not { } p) { Delete(id); return; }
        Tick();
        var task = State.Open[index];
        if (task.PlannedSeconds != p.PlannedSeconds) task.TimeUpAnnounced = false;
        (task.Title, task.Link, task.PlannedSeconds) = (p.Title, p.Link, p.PlannedSeconds);
        Raise();
    }

    public void Delete(Guid id)
    {
        Tick();
        var index = IndexOf(id);
        if (index < 0) return;
        _deleted = (State.Open[index], index);
        State.Open.RemoveAt(index);
        Raise();
    }

    public void UndoDelete()
    {
        if (_deleted is not { } d) return;
        Tick();
        _deleted = null;
        State.Open.Insert(Math.Min(d.Index, State.Open.Count), d.Task);
        Raise();
    }

    public void ForgetDeleted()
    {
        if (_deleted is null) return;
        _deleted = null;
        Raise();
    }

    /// <summary>Moves a queued task. Positions count from the first queued task, not the current one.</summary>
    public void MoveInQueue(Guid id, int position)
    {
        var from = IndexOf(id);
        if (from < 1) return;
        var to = Math.Clamp(position + 1, 1, State.Open.Count - 1);
        if (from == to) return;
        var task = State.Open[from];
        State.Open.RemoveAt(from);
        State.Open.Insert(to, task);
        Raise();
    }

    public void SetPaused(bool paused)
    {
        if (State.Paused == paused) return;
        Tick();
        State.Paused = paused;
        Raise();
    }

    /// <summary>The PC was locked or put to sleep (true), or the person is back (false). A pause made by hand stays.</summary>
    public void SetAway(bool away)
    {
        if (_away == away) return;
        Tick();
        _away = away;
        Raise();
    }

    public void Tick()
    {
        var t = now();
        var delta = t - _lastTick;
        _lastTick = t;
        if (!Running || delta <= TimeSpan.Zero || delta > MaxTick) return;

        var task = Current!;
        task.ElapsedSeconds += delta.TotalSeconds;
        var key = DayKey(DateOnly.FromDateTime(t.LocalDateTime));
        State.FocusByDay[key] = State.FocusByDay.GetValueOrDefault(key) + delta.TotalSeconds;

        if (task.PlannedSeconds is { } planned && task.ElapsedSeconds >= planned && !task.TimeUpAnnounced)
        {
            task.TimeUpAnnounced = true;
            TimeUp?.Invoke(task);
        }
    }

    public IEnumerable<TaskItem> DoneOn(DateOnly day) => State.Done.Where(t => DoneDay(t) == day);

    public DateOnly Today => DateOnly.FromDateTime(now().LocalDateTime);

    public Stats GetStats()
    {
        var today = Today;
        var perDay = State.Done.GroupBy(DoneDay).ToDictionary(g => g.Key, g => g.Count());
        var week = Enumerable.Range(0, 7).Select(i => today.AddDays(i - 6))
            .Select(d => new DayCount(d, perDay.GetValueOrDefault(d))).ToList();

        // Today does not break a streak until it is over.
        var day = perDay.ContainsKey(today) ? today : today.AddDays(-1);
        var streak = 0;
        for (; perDay.ContainsKey(day); day = day.AddDays(-1)) streak++;

        return new Stats(perDay.GetValueOrDefault(today), State.FocusByDay.GetValueOrDefault(DayKey(today)),
            State.Done.Count, State.FocusByDay.Values.Sum(), streak, week);
    }

    private static DateOnly DoneDay(TaskItem t) => DateOnly.FromDateTime((t.DoneAt ?? t.CreatedAt).LocalDateTime);
    private static string DayKey(DateOnly d) => d.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
    private int IndexOf(Guid id) => State.Open.FindIndex(t => t.Id == id);
    private void Raise() => Changed?.Invoke();
}
