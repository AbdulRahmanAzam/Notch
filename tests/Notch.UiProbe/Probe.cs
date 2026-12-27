using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Notch.App;
using Notch.Core;

// Runs the real notch window against a throwaway folder, walks it through every state, checks each one and saves pictures.
internal static class Probe
{
    private static int _failed;

    [STAThread]
    private static int Main(string[] args)
    {
        var shots = Directory.CreateDirectory(args[0]).FullName;
        var data = Directory.CreateTempSubdirectory("notch-probe-").FullName;
        var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        app.DispatcherUnhandledException += (_, e) => { Console.WriteLine("EXCEPTION " + e.Exception); _failed++; e.Handled = true; };
        var store = new StateStore(data);
        var state = store.Load();
        state.Settings.Sounds = false;
        state.Settings.HotkeyModifiers = 7;   // Ctrl+Alt+Shift, so it cannot clash with a running copy
        state.Settings.HotkeyKey = 0x7B;
        var now = DateTimeOffset.Now;
        var engine = new TaskEngine(state, () => now);
        var host = new NotchHost(engine, store);
        host.Start();
        foreach (var x in host.Windows) x.IgnoreMouse = true;
        var w = host.Windows[0];
        app.Dispatcher.InvokeAsync(async () =>
        {
            try { await Run(host, w, engine, store, shots, s => { for (; s > 0; s--) { now += TimeSpan.FromSeconds(1); engine.Tick(); } }); }
            catch (Exception e) { Console.WriteLine("EXCEPTION " + e); _failed++; }
            host.Shutdown();
            app.Shutdown();
        });
        app.Run();
        Directory.Delete(data, true);
        Console.WriteLine(_failed == 0 ? "ALL OK" : $"{_failed} FAILED");
        return _failed;
    }

    private static void Check(string what, bool ok) { Console.WriteLine((ok ? "ok    " : "FAIL  ") + what); if (!ok) _failed++; }

    private static async Task Run(NotchHost host, NotchWindow w, TaskEngine e, StateStore store, string dir, Action<int> pass)
    {
        async Task Shot(string name, int wait = 600)
        {
            await Task.Delay(wait);
            w.UpdateLayout();
            const int scale = 2;
            var bmp = new RenderTargetBitmap((int)w.ActualWidth * scale, 520 * scale, 96 * scale, 96 * scale, PixelFormats.Pbgra32);
            var back = new DrawingVisual();
            using (var dc = back.RenderOpen()) dc.DrawRectangle(new LinearGradientBrush(Color.FromRgb(0x8F, 0xA9, 0xC4), Color.FromRgb(0xD8, 0xC9, 0xB8), 60), null, new Rect(0, 0, w.ActualWidth, 520));
            bmp.Render(back);
            bmp.Render((Visual)w.Content);
            var png = new PngBitmapEncoder();
            png.Frames.Add(BitmapFrame.Create(bmp));
            using var f = File.Create(Path.Combine(dir, name + ".png"));
            png.Save(f);
        }
        void Type(string text) { w.Tasks.AddBox.Text = text; w.Tasks.Submit(); }
        TaskRow Row(string title) => w.Tasks.Rows.Values.Single(r => r.Task.Title == title);

        await Shot("01-closed-empty");
        w.Open(keyboard: false);
        await Shot("02-open-empty");
        Check("opens", w.IsOpen);
        Type("Reply to client emails");
        Type("Fix login bug 25m");
        Type("Review PR https://github.com/org/repo/pull/12");
        pass(754);
        await Shot("03-open-three");
        Check("add box clears after adding", w.Tasks.AddBox.Text == "");
        Check("first task is current", e.Current!.Title == "Reply to client emails" && w.Tasks.Rows.Count == 3);
        w.Tasks.Turn(0);

        Row("Fix login bug").PlayButton.Press();
        pass(600);
        await Shot("04-timed-current");
        Check("play switches task", e.Current!.Title == "Fix login bug" && e.Queue.First().Title == "Reply to client emails");

        Row("Fix login bug").PauseButton.Press();
        await Shot("05-break-open");
        Check("pause stops the clock", !e.Running);
        Row("Fix login bug").PlayButton.Press();
        Check("play resumes", e.Running);

        var row = Row("Reply to client emails");
        row.BeginEdit();
        row.EditBox.Text = "Reply to Sara 10m";
        await Shot("06-editing", 250);
        row.EndEdit(true);
        Check("edit saves title and time", row.Task is { Title: "Reply to Sara", PlannedSeconds: 600 });

        foreach (var t in new[] { "Write weekly report 45m", "Book dentist", "Clean up desktop", "A very long task title that cannot possibly fit on one line of the notch so it has to slide", "Pay electricity bill", "Call Ahmed", "Plan the weekend", "کام مکمل کریں" }) Type(t);
        Check("jumps to the page of the new task", w.Tasks.Rows.Values.Any(r => r.Task.Title == "کام مکمل کریں"));
        await Shot("07-second-page");
        w.Tasks.Turn(1);
        await Shot("08-many");
        Check("eight rows on a full page", w.Tasks.Rows.Count == 8);

        Row("Fix login bug").Ring.Press();
        Row("Fix login bug").Ring.Press();
        await Shot("09-finishing", 230);
        await Shot("10-finished", 900);
        Check("finish moves on, once", e.State.Done.Count == 1 && e.Current!.Title == "Reply to Sara" && e.Running);
        Row("Book dentist").DeleteButton.Press();
        await Shot("11-deleted");
        Check("delete", e.State.Open.All(t => t.Title != "Book dentist"));
        e.UndoDelete();
        Check("undo", e.State.Open.Any(t => t.Title == "Book dentist"));

        pass(600);
        await Shot("12-over-time");
        Check("time over shows +", TimeText.ForTask(e.Current!).StartsWith('+'));
        Row("Reply to Sara").Ring.Press(); await Task.Delay(700);
        w.Go(w.StatsView);
        await Shot("13-stats");
        w.Go(w.SettingsView);
        await Shot("14-settings");
        w.Go(w.Tasks);
        w.Close(giveBack: true);
        await Shot("15-closed-active", 700);
        Check("closes", !w.IsOpen && w.Shape.ActualHeight <= 35);
        e.SetPaused(true);
        await Shot("16-closed-break");
        e.SetPaused(false); e.SetAway(true);
        Check("locking is a break", !e.Running);
        e.SetAway(false);
        Check("unlocking resumes", e.Running);
        host.Save();
        Check("one notch per screen", host.Windows.Count == Native.Monitors().Count && host.Windows.Select(x => x.Screen).Distinct().Count() == host.Windows.Count);
        if (host.Windows.Count > 1)
        {
            var other = host.Windows[1];
            Check("other screen shows the same tasks", other.Tasks.Rows.Values.Any(r => r.Task == e.Current));
            other.Open(keyboard: false);
            w.Open(keyboard: false);
            Check("only one is open at a time", w.IsOpen && !other.IsOpen);
            w.Close(giveBack: false);
        }
        host.Settings.ShowOnAllScreens = false; host.SettingsChanged(); await Task.Delay(300);
        Check("one screen only, when asked", host.Windows.Count == 1);
        host.Settings.ShowOnAllScreens = true; host.SettingsChanged(); await Task.Delay(300);
        Check("back on every screen", host.Windows.Count == Native.Monitors().Count);
        Check("saved to disk", new StateStore(store.Folder).Load() is { } s && s.Open.Count == e.Left && s.Done.Count == 2);
    }
}
