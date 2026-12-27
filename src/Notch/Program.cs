using System.IO;
using System.Windows;
using Microsoft.Win32;
using Notch.Core;
using Forms = System.Windows.Forms;

namespace Notch.App;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        // --data <folder> runs a separate copy with its own tasks, for trying things out. It never touches startup.
        var at = Array.IndexOf(args, "--data");
        var custom = at >= 0 && at + 1 < args.Length ? Path.GetFullPath(args[at + 1]) : null;
        var folder = custom ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Notch");

        var name = custom is null ? "Notch.App" : "Notch.App." + Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(custom.ToLowerInvariant())))[..16];
        using var single = new Mutex(true, @"Local\" + name, out var first);
        using var wake = new EventWaitHandle(false, EventResetMode.AutoReset, @"Local\" + name + ".Open");
        if (!first) { wake.Set(); return 0; }

        // Two small, mostly still windows do not need the graphics card, and leaving it alone saves a lot of memory.
        System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;

        var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        app.DispatcherUnhandledException += (_, e) => { Log(folder, e.Exception); e.Handled = true; };

        var store = new StateStore(folder);
        TaskEngine engine;
        try { engine = new TaskEngine(store.Load(), () => DateTimeOffset.Now); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            // Starting empty here could overwrite real tasks later, so stop and say why.
            MessageBox.Show($"Notch can't open its saved tasks:\n\n{e.Message}", "Notch", MessageBoxButton.OK, MessageBoxImage.Warning);
            return 1;
        }

        var host = new NotchHost(engine, store);
        using var tray = MakeTray(host);
        host.Notice += text => tray.ShowBalloonTip(6000, "Notch", text, Forms.ToolTipIcon.None);
        host.QuitAsked += () => { host.Shutdown(); app.Shutdown(); };
        if (custom is null)
        {
            Startup.Apply(engine.State.Settings.StartWithWindows);
            host.SettingsApplied += () => Startup.Apply(engine.State.Settings.StartWithWindows);
        }

        SystemEvents.SessionSwitch += (_, e) =>
        {
            if (e.Reason is SessionSwitchReason.SessionLock) app.Dispatcher.BeginInvoke(() => engine.SetAway(true));
            if (e.Reason is SessionSwitchReason.SessionUnlock) app.Dispatcher.BeginInvoke(() => engine.SetAway(false));
        };
        app.SessionEnding += (_, _) => host.Save();
        var listener = ThreadPool.RegisterWaitForSingleObject(wake, (_, _) => app.Dispatcher.BeginInvoke(() => host.Open()), null, -1, false);

        host.Start();
        app.Run();
        listener.Unregister(null);
        tray.Visible = false;
        return 0;
    }

    private static Forms.NotifyIcon MakeTray(NotchHost host)
    {
        var engine = host.Engine;
        var menu = new Forms.ContextMenuStrip();
        menu.Items.Add("Open", null, (_, _) => host.Open());
        var p = new Forms.ToolStripMenuItem("Take a break", null, (_, _) => engine.SetPaused(!engine.State.Paused));
        menu.Items.Add(p);
        menu.Items.Add("Settings", null, (_, _) => host.Open().OpenSettings());
        menu.Items.Add(new Forms.ToolStripSeparator());
        menu.Items.Add("Quit", null, (_, _) => { host.Shutdown(); Application.Current.Shutdown(); });
        menu.Opening += (_, _) => { p.Text = engine.State.Paused ? "Back to work" : "Take a break"; p.Enabled = engine.Current is not null; };
        using var stream = typeof(Program).Assembly.GetManifestResourceStream("notch.ico")!;
        var icon = new Forms.NotifyIcon { Icon = new System.Drawing.Icon(stream, Forms.SystemInformation.SmallIconSize), Text = "Notch", ContextMenuStrip = menu, Visible = true };
        icon.MouseClick += (_, e) => { if (e.Button == Forms.MouseButtons.Left) host.Open(); };
        return icon;
    }

    private static void Log(string folder, Exception e)
    {
        try { File.AppendAllText(Path.Combine(folder, "error.log"), $"{DateTime.Now:s} {e}\n\n"); }
        catch (IOException) { /* nowhere left to report to */ }
    }
}

/// <summary>Starts Notch when you sign in. Only the installed copy registers itself, never a development build.</summary>
internal static class Startup
{
    private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    public static readonly string InstallFolder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", "Notch");

    public static void Apply(bool on)
    {
        var exe = Environment.ProcessPath!;
        if (!string.Equals(Path.GetDirectoryName(exe), InstallFolder, StringComparison.OrdinalIgnoreCase)) return;
        using var key = Registry.CurrentUser.CreateSubKey(RunKey);
        if (on) key.SetValue("Notch", $"\"{exe}\"");
        else key.DeleteValue("Notch", throwOnMissingValue: false);
    }
}
