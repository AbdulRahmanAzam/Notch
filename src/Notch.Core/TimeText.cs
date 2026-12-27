namespace Notch.Core;

public static class TimeText
{
    /// <summary>0:34, 12:05, 1:02:15.</summary>
    public static string Clock(double seconds)
    {
        var s = (long)Math.Max(0, Math.Floor(seconds));
        return s >= 3600 ? $"{s / 3600}:{s / 60 % 60:00}:{s % 60:00}" : $"{s / 60}:{s % 60:00}";
    }

    /// <summary>What the clock beside a task reads: time spent, or time left, or +time over.</summary>
    public static string ForTask(TaskItem t)
    {
        if (t.PlannedSeconds is not { } planned) return Clock(t.ElapsedSeconds);
        var left = planned - Math.Floor(t.ElapsedSeconds);
        return left >= 0 ? Clock(left) : "+" + Clock(-left);
    }

    /// <summary>25M, 1H, 1H30M.</summary>
    public static string Planned(int seconds)
    {
        var minutes = Math.Max(1, (int)Math.Round(seconds / 60d));
        var (h, m) = (minutes / 60, minutes % 60);
        return h == 0 ? $"{m}M" : m == 0 ? $"{h}H" : $"{h}H{m}M";
    }

    /// <summary>A total such as 45M or 3H 20M.</summary>
    public static string Total(double seconds)
    {
        var minutes = (long)(seconds / 60);
        return minutes < 60 ? $"{minutes}M" : $"{minutes / 60}H {minutes % 60}M";
    }
}
