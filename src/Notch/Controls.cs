using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;

namespace Notch.App;

/// <summary>A page inside the open notch. Height is set by the page itself and the notch grows to fit.</summary>
internal abstract class Page : Canvas
{
    public const double PageWidth = 392;
    public event Action? HeightChanged;
    public double ContentHeight { get; private set; }

    protected Page()
    {
        Width = PageWidth;
        HorizontalAlignment = HorizontalAlignment.Left;
        VerticalAlignment = VerticalAlignment.Top;
        Background = Brushes.Transparent;
    }

    protected void SetHeight(double h)
    {
        if (ContentHeight == h) return;
        Height = ContentHeight = h;
        HeightChanged?.Invoke();
    }

    protected T Put<T>(T e, double x, double y) where T : UIElement
    {
        SetLeft(e, x); SetTop(e, y); Children.Add(e);
        return e;
    }

    public abstract void Refresh();
}

/// <summary>Pixel letters you can press.</summary>
internal sealed class PixelLink : Border
{
    private readonly PixelText _text;
    public event Action? Click;

    public PixelLink(string text, Brush ink)
    {
        _text = new PixelText { Text = text, Ink = ink };
        Child = _text;
        Background = Brushes.Transparent;
        Padding = new Thickness(6, 7, 6, 7);
        Cursor = System.Windows.Input.Cursors.Hand;
        VerticalAlignment = VerticalAlignment.Center;
        MouseEnter += (_, _) => _text.Ink = Theme.Text;
        MouseLeave += (_, _) => _text.Ink = ink;
    }

    public string Text { get => _text.Text; set => _text.Text = value; }
    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e) { CaptureMouse(); e.Handled = true; }
    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        if (!IsMouseCaptured) return;
        ReleaseMouseCapture();
        e.Handled = true;
        if (new Rect(RenderSize).Contains(e.GetPosition(this))) Press();
    }
    public void Press() => Click?.Invoke();
}

/// <summary>One line of text that ends in … and slides along to show the rest while hovered.</summary>
internal sealed class SlidingText : Canvas
{
    private readonly TextBlock _text = new() { FontFamily = Theme.Font, TextTrimming = TextTrimming.CharacterEllipsis };
    private readonly TranslateTransform _shift = new();
    private readonly Rectangle _strike = new() { Height = 2, Width = 0, Fill = Theme.Accent };
    private bool _sliding;

    public SlidingText()
    {
        ClipToBounds = true;
        _text.RenderTransform = _shift;
        Children.Add(_text);
        Children.Add(_strike);
        SizeChanged += (_, _) => Fit();
    }

    public string Text { get => _text.Text; set { if (_text.Text == value) return; _text.Text = value; InvalidateMeasure(); Fit(); } }
    public Brush Ink { get => _text.Foreground; set => _text.Foreground = value; }
    public void SetFont(double size, FontWeight weight) { (_text.FontSize, _text.FontWeight) = (size, weight); InvalidateMeasure(); Fit(); }

    private double Natural()
    {
        var f = new FormattedText(_text.Text, System.Globalization.CultureInfo.CurrentUICulture, FlowDirection.LeftToRight,
            new Typeface(_text.FontFamily, FontStyles.Normal, _text.FontWeight, FontStretches.Normal), _text.FontSize, Brushes.White, VisualTreeHelper.GetDpi(this).PixelsPerDip);
        return Math.Ceiling(f.WidthIncludingTrailingWhitespace) + 1;
    }

    protected override Size MeasureOverride(Size available)
    {
        base.MeasureOverride(available);
        var w = Natural();
        return new Size(double.IsInfinity(available.Width) ? w : Math.Min(w, available.Width), Math.Ceiling(_text.FontSize * 1.4));
    }

    private void Fit()
    {
        if (!_sliding) _text.Width = Math.Max(0, ActualWidth);
        SetTop(_strike, Math.Round(_text.FontSize * 0.74));
    }

    public void Slide(bool on)
    {
        var over = Natural() - ActualWidth;
        if (on && over > 1 && Theme.Motion)
        {
            _sliding = true;
            _text.Width = double.NaN;
            _shift.To(TranslateTransform.XProperty, -over, (int)(600 + over * 18), null);
        }
        else if (_sliding)
        {
            _shift.To(TranslateTransform.XProperty, 0, 250, null, () => { _sliding = false; Fit(); });
        }
    }

    public void Strike(bool animate)
    {
        var w = Math.Min(Natural(), ActualWidth > 0 ? ActualWidth : double.MaxValue);
        _strike.To(WidthProperty, w, animate ? 240 : 0);
    }
}

internal sealed class Toggle : Border
{
    private readonly Border _knob = new() { Width = 10, Height = 10, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center };
    private bool _on;
    public event Action<bool>? Changed;

    public Toggle(bool on)
    {
        (Width, Height) = (32, 16);
        BorderThickness = new Thickness(2);
        Child = _knob;
        Background = Brushes.Transparent;
        Cursor = System.Windows.Input.Cursors.Hand;
        _on = on;
        Paint(0);
        MouseLeftButtonUp += (_, e) => { e.Handled = true; Flip(); };
    }

    public bool On => _on;
    public void Set(bool on) { _on = on; Paint(0); }
    public void Flip() { _on = !_on; Paint(120); Changed?.Invoke(_on); }

    private readonly TranslateTransform _x = new();
    private void Paint(int ms)
    {
        _knob.RenderTransform = _x;
        BorderBrush = _on ? Theme.Accent : Theme.Faint;
        _knob.Background = _on ? Theme.Accent : Theme.Dim;
        _x.To(TranslateTransform.XProperty, _on ? 17 : 1, ms);
    }
}

internal static class Ui
{
    public static TextBlock Text(string s, double size = 13, Brush? ink = null) =>
        new() { Text = s, FontFamily = Theme.Font, FontSize = size, Foreground = ink ?? Theme.Text, VerticalAlignment = VerticalAlignment.Center };

    public static System.Windows.Controls.TextBox Box(double size) => new()
    {
        FontFamily = Theme.Font, FontSize = size, Foreground = Theme.Text, CaretBrush = Theme.Accent, SelectionBrush = Theme.Accent,
        Background = Brushes.Transparent, BorderThickness = new Thickness(0), Padding = new Thickness(0), MaxLength = 1000,
        VerticalContentAlignment = VerticalAlignment.Center, FocusVisualStyle = null,
        // The stock template draws its own hover and focus frame; this one is only the text.
        Template = (ControlTemplate)System.Windows.Markup.XamlReader.Parse(
            """
            <ControlTemplate TargetType="TextBox" xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
              <ScrollViewer x:Name="PART_ContentHost" Focusable="False" Margin="-2,0,0,0" VerticalAlignment="Center"
                            HorizontalScrollBarVisibility="Hidden" VerticalScrollBarVisibility="Hidden" />
            </ControlTemplate>
            """),
    };
}
