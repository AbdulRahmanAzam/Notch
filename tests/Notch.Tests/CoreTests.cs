using Notch.Core;

namespace Notch.Tests;

public class ParserTests
{
    [Theory]
    [InlineData("Fix login bug 20m", "Fix login bug", 1200)]
    [InlineData("Write report 1h", "Write report", 3600)]
    [InlineData("Write report 1h30m", "Write report", 5400)]
    [InlineData("Write report 1h 30m", "Write report", 5400)]
    [InlineData("Write report 1.5h", "Write report", 5400)]
    [InlineData("Call bank 15 min", "Call bank", 900)]
    [InlineData("  Call   bank  5M ", "Call bank", 300)]
    [InlineData("Buy milk", "Buy milk", null)]
    [InlineData("20m", "20m", null)]
    [InlineData("Run 20m sprint", "Run 20m sprint", null)]
    [InlineData("Read iphone16m", "Read iphone16m", null)]
    [InlineData("Nap 0m", "Nap 0m", null)]
    [InlineData("Wait 99h", "Wait 99h", null)]
    public void Reads_title_and_time(string input, string title, int? seconds)
    {
        var p = TaskParser.Parse(input)!.Value;
        Assert.Equal(title, p.Title);
        Assert.Equal(seconds, p.PlannedSeconds);
        Assert.Null(p.Link);
    }

    [Theory]
    [InlineData("Review PR https://github.com/org/repo/pull/12 25m", "Review PR", "https://github.com/org/repo/pull/12", 1500)]
    [InlineData("Review PR 25m https://github.com/org/repo", "Review PR", "https://github.com/org/repo", 1500)]
    [InlineData("Read www.example.com/a.", "Read .", "https://www.example.com/a", null)]
    [InlineData("https://example.com/doc/", "example.com/doc", "https://example.com/doc/", null)]
    public void Reads_links(string input, string title, string link, int? seconds)
    {
        var p = TaskParser.Parse(input)!.Value;
        Assert.Equal((title, link, seconds), (p.Title, p.Link, p.PlannedSeconds));
    }

    [Theory]
    [InlineData("file:///C:/Windows/System32/calc.exe")]
    [InlineData("javascript:alert(1)")]
    [InlineData("C:\\Windows\\System32\\calc.exe")]
    [InlineData("ms-settings:display")]
    public void Never_treats_programs_as_links(string raw)
    {
        Assert.Null(TaskParser.NormalizeLink(raw));
        Assert.Null(TaskParser.Parse("Open " + raw)!.Value.Link);
    }

    [Theory]
    [InlineData("")]
    [InlineData("   ")]
    [InlineData(null)]
    public void Nothing_typed_is_nothing(string? s) => Assert.Null(TaskParser.Parse(s));

    [Theory]
    [InlineData("Fix login bug 20m")]
    [InlineData("Plan 1h30m")]
    [InlineData("Review https://github.com/a/b 25m")]
    public void Edit_text_reads_back_the_same(string input)
    {
        var p = TaskParser.Parse(input)!.Value;
        var item = new TaskItem { Title = p.Title, Link = p.Link, PlannedSeconds = p.PlannedSeconds };
        Assert.Equal(p, TaskParser.Parse(TaskParser.ToEditText(item))!.Value);
    }
}

public class EngineTests
{
    private DateTimeOffset _now = new(new DateTime(2026, 12, 23, 10, 0, 0, DateTimeKind.Local));
    private readonly TaskEngine _e;
    public EngineTests() => _e = new TaskEngine(new AppState(), () => _now);

    private void Run(double seconds)
    {
        for (; seconds > 0; seconds -= 1) { _now += TimeSpan.FromSeconds(Math.Min(1, seconds)); _e.Tick(); }
    }
    private string Order => string.Join(",", _e.State.Open.Select(t => t.Title));

    [Fact]
    public void First_task_starts_and_the_rest_wait()
    {
        _e.Add("A"); _e.Add("B"); Run(5);
        Assert.Equal("A", _e.Current!.Title);
        Assert.Equal(5, _e.Current.ElapsedSeconds, 3);
        Assert.Equal(0, _e.Queue.Single().ElapsedSeconds);
    }

    [Fact]
    public void Finishing_starts_the_next_and_counts()
    {
        var a = _e.Add("A")!; _e.Add("B"); Run(60);
        Assert.True(_e.Finish(a.Id)); Run(3);
        Assert.Equal("B", _e.Current!.Title);
        Assert.Equal(3, _e.Current.ElapsedSeconds, 3);
        var s = _e.GetStats();
        Assert.Equal((1, 1, 1), (s.DoneToday, s.Streak, s.TotalDone));
        Assert.Equal(63, s.FocusToday, 3);
        Assert.False(_e.Finish(a.Id));
    }

    [Fact]
    public void Switching_keeps_time_and_ends_a_break()
    {
        _e.Add("A"); _e.Add("B"); var c = _e.Add("C")!; Run(10);
        _e.SetPaused(true); _e.Start(c.Id);
        Assert.Equal("C,A,B", Order);
        Assert.True(_e.Running);
        Assert.Equal(10, _e.Queue.First().ElapsedSeconds, 3);
    }

    [Fact]
    public void Breaks_stop_the_clock()
    {
        _e.Add("A"); Run(5); _e.SetPaused(true); Run(100); _e.SetPaused(false); Run(5);
        Assert.Equal(10, _e.Current!.ElapsedSeconds, 3);
    }

    [Fact]
    public void Locking_is_a_break_and_a_manual_pause_survives_it()
    {
        _e.Add("A"); _e.SetAway(true); Run(50); _e.SetAway(false);
        Assert.True(_e.Running);
        Assert.Equal(0, _e.Current!.ElapsedSeconds, 3);
        _e.SetPaused(true); _e.SetAway(true); _e.SetAway(false);
        Assert.False(_e.Running);
    }

    [Fact]
    public void Sleep_without_warning_and_clock_changes_are_not_work()
    {
        _e.Add("A"); Run(2);
        _now += TimeSpan.FromHours(8); _e.Tick();
        _now -= TimeSpan.FromHours(3); _e.Tick();
        Run(1);
        Assert.Equal(3, _e.Current!.ElapsedSeconds, 3);
    }

    [Fact]
    public void Time_up_is_announced_once_then_counts_over()
    {
        var hits = 0; _e.TimeUp += _ => hits++;
        var a = _e.Add("A 1m")!;
        Run(30); Assert.Equal("0:30", TimeText.ForTask(a));
        Run(30); Assert.Equal((1, "0:00"), (hits, TimeText.ForTask(a)));
        Run(65); Assert.Equal((1, "+1:05"), (hits, TimeText.ForTask(a)));
        _e.Edit(a.Id, "A 5m"); Run(240); Assert.Equal(2, hits);
    }

    [Fact]
    public void Reorders_only_the_queue()
    {
        _e.Add("A"); _e.Add("B"); _e.Add("C"); var d = _e.Add("D")!;
        _e.MoveInQueue(d.Id, 0); Assert.Equal("A,D,B,C", Order);
        _e.MoveInQueue(d.Id, 99); Assert.Equal("A,B,C,D", Order);
        _e.MoveInQueue(_e.Current!.Id, 2); Assert.Equal("A,B,C,D", Order);
    }

    [Fact]
    public void Edit_delete_undo_and_restore()
    {
        var a = _e.Add("A")!; var b = _e.Add("B")!; _e.Add("C");
        _e.Edit(b.Id, "B2 https://x.com 10m");
        Assert.Equal(("B2", "https://x.com/", 600), (b.Title, b.Link, b.PlannedSeconds));
        _e.Edit(b.Id, " "); Assert.Equal("A,C", Order);
        _e.UndoDelete(); Assert.Equal("A,B2,C", Order);
        _e.UndoDelete(); Assert.Equal("A,B2,C", Order);
        _e.Finish(b.Id); _e.Restore(b.Id);
        Assert.Equal("A,B2,C", Order);
        Assert.Empty(_e.State.Done); Assert.Null(b.DoneAt);
        Assert.Same(a, _e.Current);
    }

    [Fact]
    public void Streak_counts_back_from_yesterday_until_today_is_over()
    {
        for (var i = 0; i < 3; i++) { _e.Finish(_e.Add("x")!.Id); _now = _now.AddDays(1); }
        Assert.Equal(3, _e.GetStats().Streak);
        _now = _now.AddDays(1);
        Assert.Equal(0, _e.GetStats().Streak);
        Assert.Equal(3, _e.GetStats().Week.Sum(d => d.Done));
    }
}

public sealed class StoreTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "notch-test-" + Guid.NewGuid().ToString("N"));
    public void Dispose() { if (Directory.Exists(_dir)) Directory.Delete(_dir, true); }

    [Fact]
    public void Saves_and_loads()
    {
        var s = new StateStore(_dir); var st = s.Load();
        st.Open.Add(new TaskItem { Title = "کام مکمل کریں", Link = "https://x.com/", PlannedSeconds = 60, ElapsedSeconds = 12.5 });
        st.Settings.Accent = "amber"; s.Save(st); s.Save(st);
        var back = new StateStore(_dir).Load();
        Assert.Equal(("کام مکمل کریں", 12.5, "amber"), (back.Open[0].Title, back.Open[0].ElapsedSeconds, back.Settings.Accent));
    }

    [Fact]
    public void Damaged_file_falls_back_to_backup_and_is_kept()
    {
        var s = new StateStore(_dir); var st = s.Load();
        st.Open.Add(new TaskItem { Title = "A" }); s.Save(st); s.Save(st);
        File.WriteAllText(s.FilePath, "{ broken");
        Assert.Equal("A", s.Load().Open.Single().Title);
        Assert.Single(Directory.GetFiles(_dir, "state.unreadable-*"));
    }

    [Fact]
    public void Unsafe_links_in_the_file_are_dropped()
    {
        Directory.CreateDirectory(_dir);
        File.WriteAllText(Path.Combine(_dir, "state.json"), """{"Open":[{"Title":"A","Link":"file:///C:/x.exe"}],"Settings":null}""");
        var st = new StateStore(_dir).Load();
        Assert.Null(st.Open[0].Link); Assert.NotNull(st.Settings);
    }
}
