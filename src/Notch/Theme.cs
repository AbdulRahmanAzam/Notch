using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace Notch.App;

internal static class Theme
{
    public static readonly (string Name, Color Color)[] Accents =
    [
        ("mint", Color.FromRgb(0x3E, 0xDC, 0xBE)), ("amber", Color.FromRgb(0xFF, 0xB4, 0x3C)), ("pink", Color.FromRgb(0xFF, 0x7E, 0xB0)),
        ("blue", Color.FromRgb(0x5C, 0xB2, 0xFF)), ("lime", Color.FromRgb(0xB4, 0xE6, 0x4B)), ("white", Color.FromRgb(0xF1, 0xEE, 0xE8)),
    ];

    public static readonly Brush Text = Frozen(0xF1, 0xEE, 0xE8), Dim = Frozen(0x9A, 0x96, 0x8E), Faint = Frozen(0x6E, 0x6B, 0x65),
        Line = Frozen(0x24, 0x23, 0x21), Hover = Frozen(0x17, 0x16, 0x15), Over = Frozen(0xFF, 0x8A, 0x5C), Black = Frozen(0, 0, 0);
    /// <summary>One shared brush, so a new accent recolors everything at once.</summary>
    public static readonly SolidColorBrush Accent = new(Accents[0].Color);
    public static readonly FontFamily Font = new("Segoe UI");

    public static void SetAccent(string name) =>
        Accent.Color = Accents.FirstOrDefault(a => a.Name == name, Accents[0]).Color;

    public static bool Motion => SystemParameters.ClientAreaAnimation;

    public static readonly IEasingFunction Out = Freeze(new QuinticEase { EasingMode = EasingMode.EaseOut });
    public static readonly IEasingFunction Spring = Freeze(new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.22 });

    /// <summary>Animates to a value and leaves the property holding it, with no animation clock kept alive.</summary>
    public static void To(this UIElement e, DependencyProperty p, double to, int ms, IEasingFunction? ease = null, Action? done = null)
        => Run(e, e, p, to, ms, ease, done);

    public static void To(this Animatable a, DependencyProperty p, double to, int ms, IEasingFunction? ease = null, Action? done = null)
        => Run(a, a, p, to, ms, ease, done);

    private static readonly DependencyProperty TokenProperty = DependencyProperty.RegisterAttached("Token", typeof(Dictionary<DependencyProperty, object>), typeof(Theme));

    private static void Run(DependencyObject o, IAnimatable target, DependencyProperty p, double to, int ms, IEasingFunction? ease, Action? done)
    {
        if (o.GetValue(TokenProperty) is not Dictionary<DependencyProperty, object> tokens) o.SetValue(TokenProperty, tokens = []);
        var token = tokens[p] = new object();
        if (!Motion || ms <= 0)
        {
            target.BeginAnimation(p, null);
            o.SetValue(p, to);
            done?.Invoke();
            return;
        }
        var from = (double)o.GetValue(p);
        if (double.IsNaN(from)) from = to;
        var a = new DoubleAnimation(from, to, TimeSpan.FromMilliseconds(ms)) { EasingFunction = ease ?? Out };
        a.Completed += (_, _) =>
        {
            // A newer animation of the same property took over; its end is the one that counts.
            if (!ReferenceEquals(tokens[p], token)) return;
            o.SetValue(p, to);
            target.BeginAnimation(p, null);
            done?.Invoke();
        };
        target.BeginAnimation(p, a);
    }

    private static T Freeze<T>(T f) where T : Freezable { f.Freeze(); return f; }
    private static Brush Frozen(byte r, byte g, byte b) => Freeze(new SolidColorBrush(Color.FromRgb(r, g, b)));
}
