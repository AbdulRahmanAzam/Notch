using System.IO;
using System.Media;

namespace Notch.App;

/// <summary>Short, quiet 8-bit blips made in memory, so there are no audio files to ship.</summary>
internal sealed class Sounds
{
    public bool Enabled { get; set; } = true;
    private readonly SoundPlayer _add = Make((660, 45), (880, 60)), _done = Make((523, 60), (659, 60), (784, 60), (1047, 130)),
        _pause = Make((520, 60), (390, 90)), _resume = Make((390, 60), (520, 90)), _timeUp = Make((880, 110), (0, 60), (880, 110), (0, 60), (1175, 200));

    public void Add() => Play(_add);
    public void Done() => Play(_done);
    public void Pause() => Play(_pause);
    public void Resume() => Play(_resume);
    public void TimeUp() => Play(_timeUp);

    private void Play(SoundPlayer p)
    {
        if (!Enabled) return;
        try { p.Play(); }
        catch (InvalidOperationException) { /* no audio device: the notch still works, silently */ }
    }

    private static SoundPlayer Make(params (int Hz, int Ms)[] notes)
    {
        const int rate = 22050;
        var samples = new List<short>();
        foreach (var (hz, ms) in notes)
        {
            var n = rate * ms / 1000;
            for (var i = 0; i < n; i++)
            {
                // A soft square wave with a quick fade at both ends, so notes do not click.
                var phase = hz * (double)i / rate % 1;
                var fade = Math.Min(1, Math.Min(i, n - i) / 120d) * (1 - 0.5 * i / n);
                samples.Add(hz == 0 ? (short)0 : (short)((phase < 0.5 ? 1 : -1) * 1500 * fade));
            }
        }
        var ms2 = new MemoryStream();
        var w = new BinaryWriter(ms2);
        w.Write("RIFF"u8); w.Write(36 + samples.Count * 2); w.Write("WAVEfmt "u8);
        w.Write(16); w.Write((short)1); w.Write((short)1); w.Write(rate); w.Write(rate * 2); w.Write((short)2); w.Write((short)16);
        w.Write("data"u8); w.Write(samples.Count * 2);
        foreach (var s in samples) w.Write(s);
        ms2.Position = 0;
        var player = new SoundPlayer(ms2);
        player.Load();
        return player;
    }
}
