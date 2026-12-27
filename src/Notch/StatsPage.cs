using System.Windows;
using System.Windows.Media;
using System.Windows.Shapes;
using Notch.Core;

namespace Notch.App;

internal sealed class StatsPage(TaskEngine engine) : Page
{
    private const int MaxDone = 6;

    public override void Refresh()
    {
        Children.Clear();
        var s = engine.GetStats();
        Number(0, "DONE TODAY", s.DoneToday.ToString());
        Number(1, "FOCUS TODAY", TimeText.Total(s.FocusToday));
        Number(2, "DAY STREAK", s.Streak.ToString());

        // Seven days as stacks of blocks. A very good day is scaled down to fit.
        const double top = 66, blocks = 8;
        var max = Math.Max(blocks, s.Week.Max(d => d.Done));
        for (var i = 0; i < s.Week.Count; i++)
        {
            var (day, x) = (s.Week[i], 10 + i * 54d);
            var today = i == s.Week.Count - 1;
            var filled = (int)Math.Ceiling(day.Done / max * blocks);
            for (var b = 0; b < blocks; b++)
                Put(new Rectangle { Width = 40, Height = 5, Fill = b < filled ? today ? Theme.Accent : Theme.Dim : Theme.Line, SnapsToDevicePixels = true }, x, top + (blocks - 1 - b) * 7);
            Put(new PixelText { Text = day.Day.DayOfWeek.ToString()[..2], Ink = today ? Theme.Accent : Theme.Faint }, x, top + blocks * 7 + 6);
        }

        var y = top + blocks * 7 + 28;
        var done = engine.DoneOn(engine.Today).ToList();
        foreach (var t in done.Take(MaxDone))
        {
            var ring = new RingButton { Done = true };
            ring.SetLabel("Not done after all");
            ring.Click += () => engine.Restore(t.Id);
            Put(ring, 0, y);
            var title = new SlidingText { Text = t.Title, Ink = Theme.Dim, Width = 260 };
            title.SetFont(13, FontWeights.Normal);
            title.MouseEnter += (_, _) => title.Slide(true);
            title.MouseLeave += (_, _) => title.Slide(false);
            Put(title, 32, y + 5);
            var time = new PixelText { Text = TimeText.Clock(t.ElapsedSeconds), Ink = Theme.Faint };
            SetRight(time, 10); SetTop(time, y + 9); Children.Add(time);
            y += 28;
        }
        if (done.Count > MaxDone) { Put(new PixelText { Text = $"+{done.Count - MaxDone} MORE", Ink = Theme.Faint }, 32, y + 4); y += 20; }
        Put(new PixelText { Text = $"ALL TIME: {s.TotalDone} DONE, {TimeText.Total(s.TotalFocus)}", Ink = Theme.Faint }, 10, y + 6);
        SetHeight(y + 28);
    }

    private void Number(int column, string label, string value)
    {
        var x = 10 + column * 130;
        Put(new PixelText { Text = label, Ink = Theme.Faint }, x, 6);
        Put(new PixelText { Text = value, Ink = Theme.Accent, LayoutTransform = new ScaleTransform(2, 2) }, x, 24);
    }
}
