using System.Windows;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Input;
using System.Windows.Media;

namespace Notch.App;

/// <summary>Base for everything drawn as pixels: cells always land on whole screen pixels, so they stay sharp at any scaling.</summary>
internal abstract class PixelElement : FrameworkElement
{
    private Brush _ink = Theme.Text;
    public Brush Ink { get => _ink; set { if (ReferenceEquals(_ink, value)) return; _ink = value; InvalidateVisual(); } }

    protected PixelElement()
    {
        SnapsToDevicePixels = true;
        RenderOptions.SetEdgeMode(this, EdgeMode.Aliased);
    }

    protected double Cell(double nominal)
    {
        var scale = VisualTreeHelper.GetDpi(this).DpiScaleX;
        return Math.Max(1, Math.Floor(nominal * scale + 0.4)) / scale;
    }

    protected override void OnDpiChanged(DpiScale oldDpi, DpiScale newDpi) { InvalidateMeasure(); InvalidateVisual(); }

    protected static void Draw(DrawingContext dc, string[] rows, double x, double y, double c, Brush ink)
    {
        for (var r = 0; r < rows.Length; r++)
            for (var i = 0; i < rows[r].Length; i++)
                if (rows[r][i] == '#')
                {
                    var start = i;
                    while (i + 1 < rows[r].Length && rows[r][i + 1] == '#') i++;
                    dc.DrawRectangle(ink, null, new Rect(x + start * c, y + r * c, (i - start + 1) * c, c));
                }
    }
}

/// <summary>Capital letters and digits in our own five-pixel-high font.</summary>
internal sealed class PixelText : PixelElement
{
    private const string Art = """
        0 ###,#.#,#.#,#.#,###
        1 .#.,##.,.#.,.#.,###
        2 ###,..#,###,#..,###
        3 ###,..#,.##,..#,###
        4 #.#,#.#,###,..#,..#
        5 ###,#..,###,..#,###
        6 ###,#..,###,#.#,###
        7 ###,..#,..#,.#.,.#.
        8 ###,#.#,###,#.#,###
        9 ###,#.#,###,..#,###
        A .##.,#..#,####,#..#,#..#
        B ###.,#..#,###.,#..#,###.
        C .###,#...,#...,#...,.###
        D ###.,#..#,#..#,#..#,###.
        E ###,#..,##.,#..,###
        F ###,#..,##.,#..,#..
        G .###,#...,#.##,#..#,.###
        H #..#,#..#,####,#..#,#..#
        I #,#,#,#,#
        J ..#,..#,..#,#.#,.#.
        K #..#,#.#.,##..,#.#.,#..#
        L #..,#..,#..,#..,###
        M #...#,##.##,#.#.#,#...#,#...#
        N #..#,##.#,#.##,#..#,#..#
        O .##.,#..#,#..#,#..#,.##.
        P ###.,#..#,###.,#...,#...
        Q .##.,#..#,#..#,#.#.,.#.#
        R ###.,#..#,###.,#.#.,#..#
        S .###,#...,.##.,...#,###.
        T ###,.#.,.#.,.#.,.#.
        U #..#,#..#,#..#,#..#,.##.
        V #.#,#.#,#.#,#.#,.#.
        W #...#,#...#,#.#.#,##.##,#...#
        X #.#,#.#,.#.,#.#,#.#
        Y #.#,#.#,.#.,.#.,.#.
        Z ###,..#,.#.,#..,###
        : .,#,.,#,.
        + ...,.#.,###,.#.,...
        - ...,...,###,...,...
        . .,.,.,.,#
        , .,.,.,#,#
        / ..#,..#,.#.,#..,#..
        ' #,#,.,.,.
        """;

    private static readonly Dictionary<char, string[]> Glyphs = Art.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
        .ToDictionary(l => l[0], l => l[2..].Split(','));

    private string _text = "";
    public string Text
    {
        get => _text;
        set
        {
            value = value.ToUpperInvariant();
            if (_text == value) return;
            _text = value;
            InvalidateMeasure();
            InvalidateVisual();
        }
    }

    public PixelText() => VerticalAlignment = VerticalAlignment.Center;

    private static int Cells(char ch) => Glyphs.TryGetValue(ch, out var g) ? g[0].Length : 2;

    protected override Size MeasureOverride(Size available)
    {
        var c = Cell(1.6);
        return new Size(_text.Length == 0 ? 0 : (_text.Sum(Cells) + _text.Length - 1) * c, 5 * c);
    }

    protected override void OnRender(DrawingContext dc)
    {
        var (c, x) = (Cell(1.6), 0d);
        foreach (var ch in _text)
        {
            if (Glyphs.TryGetValue(ch, out var g)) Draw(dc, g, x, 0, c, Ink);
            x += (Cells(ch) + 1) * c;
        }
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new Peer(this);
    private sealed class Peer(PixelText owner) : FrameworkElementAutomationPeer(owner)
    {
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Text;
        protected override string GetNameCore() => ((PixelText)Owner).Text;
    }
}

internal static class Icons
{
    private static string[] Of(string art) => art.Split(',');
    public static readonly string[]
        Play = Of("##.....,####...,######.,#######,######.,####...,##....."),
        Pause = Of("##..##,##..##,##..##,##..##,##..##,##..##,##..##"),
        Plus = Of("...#...,...#...,...#...,#######,...#...,...#...,...#..."),
        Close = Of("#.....#,.#...#.,..#.#..,...#...,..#.#..,.#...#.,#.....#"),
        Next = Of("#..,.#.,..#,.#.,#.."),
        Back = Of("..#,.#.,#..,.#.,..#"),
        Stats = Of("......##.,......##.,...##.##.,...##.##.,##.##.##.,##.##.##.,##.##.##."),
        SoundOn = Of("...#...#.,..##....#,####..#.#,####..#.#,####..#.#,..##....#,...#...#."),
        SoundOff = Of("...#.....,..##.#.#.,####.#.#.,####..#..,####.#.#.,..##.#.#.,...#....."),
        Gear = Of("...##...,.#.##.#.,..####..,###..###,###..###,..####..,.#.##.#.,...##..."),
        Tasks = Of("#.#######,.........,.........,#.#######,.........,.........,#.#######");
}

/// <summary>A pixel icon you can press.</summary>
internal class PixelButton : PixelElement
{
    private string[] _icon;
    private readonly double _size;
    private Brush _normal = Theme.Dim, _hot = Theme.Text;
    public event Action? Click;

    public string[] Icon { get => _icon; set { _icon = value; InvalidateVisual(); } }
    public string Label { get; private set; } = "";

    public PixelButton(string[] icon, string label, double size = 26)
    {
        (_icon, _size) = (icon, size);
        Width = Height = size;
        Cursor = System.Windows.Input.Cursors.Hand;
        VerticalAlignment = VerticalAlignment.Center;
        SetLabel(label);
        Ink = _normal;
        MouseEnter += (_, _) => Ink = _hot;
        MouseLeave += (_, _) => Ink = _normal;
    }

    public void SetLabel(string label) { Label = label; System.Windows.Automation.AutomationProperties.SetName(this, label); }
    public void SetInk(Brush normal, Brush hot) { (_normal, _hot) = (normal, hot); Ink = IsMouseOver ? hot : normal; }

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e) { CaptureMouse(); e.Handled = true; }
    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        if (!IsMouseCaptured) return;
        ReleaseMouseCapture();
        e.Handled = true;
        if (new Rect(RenderSize).Contains(e.GetPosition(this))) Press();
    }
    public void Press() => Click?.Invoke();

    protected override void OnRender(DrawingContext dc)
    {
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
        var c = Cell(1.6);
        Draw(dc, _icon, Snap((_size - _icon[0].Length * c) / 2), Snap((_size - _icon.Length * c) / 2), c, Ink);
    }

    protected double Snap(double v)
    {
        var s = VisualTreeHelper.GetDpi(this).DpiScaleX;
        return Math.Round(v * s) / s;
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new Peer(this);
    private sealed class Peer(PixelButton owner) : FrameworkElementAutomationPeer(owner), IInvokeProvider
    {
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Button;
        public override object? GetPattern(PatternInterface p) => p == PatternInterface.Invoke ? this : base.GetPattern(p);
        public void Invoke() => Owner.Dispatcher.BeginInvoke(((PixelButton)Owner).Press);
    }
}

/// <summary>The ring that finishes a task. It fills pixel by pixel as a timed task runs, and all at once when it is done.</summary>
internal sealed class RingButton : PixelButton
{
    // The 20 cells of a 9x9 circle, clockwise from the top.
    private static readonly (int X, int Y)[] Cells =
    [
        (4, 0), (5, 0), (6, 1), (7, 2), (8, 3), (8, 4), (8, 5), (7, 6), (6, 7), (5, 8), (4, 8), (3, 8),
        (2, 7), (1, 6), (0, 5), (0, 4), (0, 3), (1, 2), (2, 1), (3, 0),
    ];
    private static readonly string[] Tick = ["......#", ".....#.", "#...#..", ".#.#...", "..#...."];

    private double _progress;
    private bool _done;
    private Brush _track = Theme.Faint;

    public RingButton() : base([""], "Finish task", 28) { }

    public double Progress { get => _progress; set { if (Math.Abs(_progress - value) < 0.001) return; _progress = value; InvalidateVisual(); } }
    public bool Done { get => _done; set { if (_done == value) return; _done = value; InvalidateVisual(); } }
    public Brush Track { get => _track; set { if (ReferenceEquals(_track, value)) return; _track = value; InvalidateVisual(); } }

    protected override void OnRender(DrawingContext dc)
    {
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
        var c = Cell(1.6);
        var o = Snap((RenderSize.Width - 9 * c) / 2);
        var lit = _done || IsMouseOver ? Cells.Length : (int)Math.Round(Math.Clamp(_progress, 0, 1) * Cells.Length);
        for (var i = 0; i < Cells.Length; i++)
            dc.DrawRectangle(i < lit ? Theme.Accent : _track, null, new Rect(o + Cells[i].X * c, o + Cells[i].Y * c, c, c));
        if (_done) Draw(dc, Tick, o + c, o + 2 * c, c, Theme.Accent);
    }
}
