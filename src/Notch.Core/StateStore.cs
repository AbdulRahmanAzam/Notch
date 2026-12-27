using System.Text.Json;

namespace Notch.Core;

/// <summary>Keeps everything in one JSON file. Saves are atomic, and an unreadable file is set aside, never overwritten.</summary>
public sealed class StateStore(string folder)
{
    private static readonly JsonSerializerOptions Json = new() { WriteIndented = true };

    public string Folder { get; } = folder;
    public string FilePath => Path.Combine(Folder, "state.json");
    private string BackupPath => FilePath + ".bak";

    public AppState Load()
    {
        Directory.CreateDirectory(Folder);
        if (!File.Exists(FilePath)) return TryRead(BackupPath) ?? new AppState();
        if (TryRead(FilePath) is { } state) return state;

        File.Move(FilePath, Path.Combine(Folder, $"state.unreadable-{DateTime.Now:yyyyMMdd-HHmmss-fff}.json"));
        return TryRead(BackupPath) ?? new AppState();
    }

    public void Save(AppState state)
    {
        Directory.CreateDirectory(Folder);
        var temp = FilePath + ".tmp";
        using (var stream = new FileStream(temp, FileMode.Create, FileAccess.Write))
        {
            JsonSerializer.Serialize(stream, state, Json);
            stream.Flush(flushToDisk: true);
        }
        if (File.Exists(FilePath)) File.Replace(temp, FilePath, BackupPath, ignoreMetadataErrors: true);
        else File.Move(temp, FilePath);
    }

    private static AppState? TryRead(string path)
    {
        // Only bad content counts as unreadable. A locked or denied file must fail loudly, or we would start empty.
        if (!File.Exists(path)) return null;
        try
        {
            var state = JsonSerializer.Deserialize<AppState>(File.ReadAllText(path));
            if (state is null) return null;
            state.Open ??= [];
            state.Done ??= [];
            state.FocusByDay ??= [];
            state.Settings ??= new Settings();
            foreach (var t in state.Open.Concat(state.Done))
            {
                t.Title ??= "";
                t.Link = TaskParser.NormalizeLink(t.Link);
            }
            return state;
        }
        catch (JsonException)
        {
            return null;
        }
    }
}
