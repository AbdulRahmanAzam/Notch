using System.Globalization;
using System.Text.RegularExpressions;

namespace Notch.Core;

/// <summary>What a typed line means: a title, an optional time budget and an optional link.</summary>
public readonly record struct ParsedTask(string Title, int? PlannedSeconds, string? Link);

public static partial class TaskParser
{
    private const int MaxSeconds = 24 * 3600;

    [GeneratedRegex(@"(?<![^\s(<])(?:https?://|www\.)[^\s<>]+", RegexOptions.IgnoreCase)]
    private static partial Regex UrlPattern();

    // The time must be its own word(s) at the very end: "20m", "1h", "1h30m", "1h 30m", "1.5h", "20 min".
    [GeneratedRegex(@"(?:^|\s)(?:(?<h>\d{1,2}(?:\.\d{1,2})?)\s?(?:h|hr|hrs|hour|hours)(?:\s?(?<hm>\d{1,2})\s?(?:m|min|mins|minutes?)?)?|(?<m>\d{1,4})\s?(?:m|min|mins|minute|minutes))$", RegexOptions.IgnoreCase)]
    private static partial Regex TimePattern();

    [GeneratedRegex(@"\s+")]
    private static partial Regex Spaces();

    /// <summary>Returns null when there is nothing to add.</summary>
    public static ParsedTask? Parse(string? input)
    {
        var text = Tidy(input);
        if (text.Length == 0) return null;

        string? link = null;
        var url = UrlPattern().Match(text);
        if (url.Success)
        {
            var raw = url.Value.TrimEnd('.', ',', ';', '!', '?', ')', '"', '\'');
            link = NormalizeLink(raw);
            if (link is not null) text = Tidy(text.Remove(url.Index, raw.Length));
        }

        int? planned = null;
        var time = TimePattern().Match(text);
        if (time.Success && ReadSeconds(time) is { } seconds)
        {
            var rest = Tidy(text[..time.Index]);
            // "20m" on its own is a title, unless a link supplies one.
            if (rest.Length > 0 || link is not null)
            {
                planned = seconds;
                text = rest;
            }
        }

        if (text.Length == 0) text = link is null ? "" : LinkTitle(link);
        return text.Length == 0 ? null : new ParsedTask(text, planned, link);
    }

    /// <summary>The line a person would type to get this task back, used when editing.</summary>
    public static string ToEditText(TaskItem task)
    {
        var parts = new List<string> { task.Title };
        if (task.Link is not null) parts.Add(task.Link);
        if (task.PlannedSeconds is { } s) parts.Add(TimeText.Planned(s).ToLowerInvariant());
        return string.Join(' ', parts);
    }

    /// <summary>Only web links are ever kept, so opening a task can never start a program.</summary>
    public static string? NormalizeLink(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return null;
        if (raw.StartsWith("www.", StringComparison.OrdinalIgnoreCase)) raw = "https://" + raw;
        return Uri.TryCreate(raw, UriKind.Absolute, out var uri)
               && (uri.Scheme == Uri.UriSchemeHttp || uri.Scheme == Uri.UriSchemeHttps)
               && uri.Host.Length > 0
            ? uri.AbsoluteUri
            : null;
    }

    public static string SiteName(string link)
    {
        var host = new Uri(link).Host;
        return host.StartsWith("www.", StringComparison.OrdinalIgnoreCase) ? host[4..] : host;
    }

    private static string LinkTitle(string link)
    {
        var path = new Uri(link).AbsolutePath.TrimEnd('/');
        return SiteName(link) + path;
    }

    private static int? ReadSeconds(Match m)
    {
        double seconds;
        if (m.Groups["h"].Success)
        {
            seconds = double.Parse(m.Groups["h"].Value, CultureInfo.InvariantCulture) * 3600;
            if (m.Groups["hm"].Success) seconds += int.Parse(m.Groups["hm"].Value, CultureInfo.InvariantCulture) * 60;
        }
        else
        {
            seconds = int.Parse(m.Groups["m"].Value, CultureInfo.InvariantCulture) * 60d;
        }
        return seconds is > 0 and <= MaxSeconds ? (int)Math.Round(seconds) : null;
    }

    private static string Tidy(string? s) => s is null ? "" : Spaces().Replace(s, " ").Trim();
}
