// LARPSLOP launcher: the window. One page (ui\index.html, built into the program) shows everything; this file
// answers it: first start, Play (larp.exe with the game), the caches, the settings, "Check this PC", the logs.
//
//   larpslop.exe                      the window
//   larpslop.exe --selftest <file>    the tests, then the page made in a window that is never shown and checked; the
//                                      result written. No game, no larp.exe (for the build's own check)
//   larpslop.exe --pc <file.json>     the PC check (Compat) written as JSON; no window, no WebView2
//   larpslop.exe --after <pid> --updated-from <version>
//                                      as the launcher that has just put this one in place starts it (Update.cs): it
//                                      waits until that one has ended, then opens the window
//
// Copyright (C) 2026 the LARPSLOP contributors.
// This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public
// License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any
// later version. It is distributed WITHOUT ANY WARRANTY; see the LICENSE file of the repository.
//
// Modelled on the foxhound launcher (github.com/readmet3xt-lab/foxhound, launcher\Launcher.cs, GPL-3.0): the first
// start that asks for the game folder once and puts a shortcut on the desktop, and the optional cache folder. The code
// is this project's own.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

[assembly: AssemblyTitle("LARPSLOP")]
[assembly: AssemblyProduct("LARPSLOP")]
[assembly: AssemblyDescription("LARPSLOP: settings and start")]
[assembly: AssemblyCompany("The LARPSLOP contributors")]
[assembly: AssemblyCopyright("GPL-3.0-or-later")]
[assembly: ComVisible(false)]

namespace LarpSlop
{
    static class Program
    {
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessageW(string name);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, int msg, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] static extern bool AllowSetForegroundWindow(int processId);
#if PRIVATETEST
        public static readonly bool PrivateTest = true;
#else
        public static readonly bool PrivateTest = false;
#endif
        static readonly string Instance = PrivateTest ? "LarpSlop.PrivateLauncher" : "LarpSlop.Launcher";
        public static readonly int ShowMe = RegisterWindowMessageW(Instance + ".Show");
        public static string TestHome, ProfileHome;
        public static Action CopyAfterClose;

        [STAThread]
        static int Main(string[] args)
        {
            // --pc <file.json>: the PC check written to a file, before any window or WebView2 (Compat.Cli)
            for (int i = 0; i + 1 < args.Length; i++) if (args[i] == "--pc") return Compat.Cli(args[i + 1]);
            string selftest = null, updatedFrom = null;
            int after = 0;
            for (int i = 0; i + 1 < args.Length; i++)
            {
                if (args[i] == "--selftest") selftest = args[++i];
                else if (args[i] == "--after") int.TryParse(args[++i], NumberStyles.None, CultureInfo.InvariantCulture, out after);
                else if (args[i] == "--updated-from") updatedFrom = args[++i];
            }
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Crash.Quiet = selftest != null;
            Crash.Install();      // our log and our dialog for an error, never .NET's
            if (selftest != null)
            {
                TestHome = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
                try
                {
                    using (MainForm hidden = new MainForm(selftest, null))
                    {
                        hidden.StartHidden();
                        Application.Run();
                        return hidden.ExitCode;
                    }
                }
                finally
                {
                    // WebView can keep a file open briefly after the last controller closes.
                    for (int attempt = 0; attempt < 12 && Directory.Exists(TestHome); attempt++)
                        try { Directory.Delete(TestHome, true); } catch (IOException) { Thread.Sleep(100); } catch (UnauthorizedAccessException) { Thread.Sleep(100); }
                }
            }
            // started by the launcher that put this one in place: until it has ended (at most 20 s), so the one window
            // is this one's
            if (after > 0)
            {
                try { using (Process p = Process.GetProcessById(after)) if (p.ProcessName.Equals("larpslop", StringComparison.OrdinalIgnoreCase)) p.WaitForExit(20000); }
                catch (ArgumentException) { }            // (it has ended already)
                catch (InvalidOperationException) { }
            }
            bool first;
            using (Mutex one = new Mutex(true, Instance, out first))
            {
                if (!first && after > 0)
                {
                    try { first = one.WaitOne(20000); }
                    catch (AbandonedMutexException) { first = true; }       // (ended without letting it go: ours now)
                }
                if (!first)
                {
                    // (this start has the foreground: the running window may take it, so it comes to the front)
                    try { AllowSetForegroundWindow(-1 /* ASFW_ANY */); } catch (Exception) { }
                    PostMessageW((IntPtr)0xffff /* HWND_BROADCAST */, ShowMe, IntPtr.Zero, IntPtr.Zero);
                    return 0;
                }
                if (!PrivateTest)
                {
                    try { ProfileHome = ProfileLocation.Resolve(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)); }
                    catch (Exception error)
                    {
                        MessageBox.Show("The selected profile is unavailable. Reconnect its drive or restore the selected folder, then reopen the launcher.\n\n" +
                            error.Message, "LARPSLOP", MessageBoxButtons.OK, MessageBoxIcon.Error);
                        return 1;
                    }
                }
                if (Updates.Parse(updatedFrom) == null) updatedFrom = null;
                LauncherLog.Write("LARPSLOP launcher " + Build.Version + " started" + (updatedFrom != null ? ", updated from " + updatedFrom : ""));
                // an update downloaded at an earlier start, put in place before the window when updates are automatic,
                // and the new launcher started in this one's place
                if (!PrivateTest && updatedFrom == null && Updates.AtStart(Store.Load())) { LauncherLog.Write("LARPSLOP launcher closed for its update"); return 0; }
                Application.Run(new MainForm(null, updatedFrom));
                LauncherLog.Write("LARPSLOP launcher closed");
                if (CopyAfterClose != null)
                {
                    try { CopyAfterClose(); }
                    catch (Exception error)
                    {
                        MessageBox.Show("The original profile is still selected. The copy could not finish.\n\n" + error.Message,
                            "LARPSLOP", MessageBoxButtons.OK, MessageBoxIcon.Error);
                        return 1;
                    }
                    MessageBox.Show("Profile copied and verified. Reopen LARPSLOP to use it. Keep the original until you have checked your saves.", "LARPSLOP");
                }
            }
            return 0;
        }
    }

    partial class MainForm : Form
    {
        // the page's ground (app.css --ground), painted before the page draws
        static readonly Color Ground = Color.FromArgb(0x08, 0x09, 0x18), Ink = Color.FromArgb(0xf4, 0xf1, 0xec);
        // Microsoft's page for the Visual C++ Redistributable: "Get from Microsoft" opens this, never a URL from the page
        const string VcRedistUrl = "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist";
        // The launcher's Star on GitHub button opens this fixed address.
        const string ProjectUrl = "https://github.com/wizard369op/wizardslop";

        readonly string selftest;
        public int ExitCode = 3;
        readonly Store store = Store.Load();
        readonly Release release = Release.Find(Path.GetDirectoryName(Application.ExecutablePath));
        GameInfo game;
        bool offered;                            // `game` is the one an earlier launcher ran: offered at the first start, kept once accepted
        Dictionary<string, bool> knows = new Dictionary<string, bool>();   // what this larp.exe has in it (Release.Knows)
        List<string> missing = new List<string>();                         // what larp.exe needs beside it and lacks (Release.Missing)
        bool bundledSave, earlierSaves;          // a save shipped beside the launcher; saves an earlier launcher kept
        bool savesHere;                          // the data folder holds saves (so none is placed at the next Play)
        SaveScan importScan;                     // the last look for saves to import: what the page may ask for, by name
        bool importing;                          // a look for saves or an import is on (Play waits)
        int saveCount = -1, backupCount;         // the player's saves (-1: not counted yet) and the backups with saves in them
        DateTime saveLatest;                     // the newest save's time (UTC; MinValue: none)
        bool backingUp;                          // a backup .zip is being written
        // the window's own time in ms, for the spacing of pushes, remade views and log parts (a clock change or a time
        // sync does not move it)
        readonly Stopwatch clock = Stopwatch.StartNew();
        List<long> remade = new List<long>();    // when the page's view was made again (a dead controller), on `clock`
        WebView web;
        FormWindowState shownState = FormWindowState.Normal;     // the state before a minimize: what the window comes back to

        // what is going on
        Run gameRun;
        bool quitAfterGame;                      // the window was closed while the game ran: hidden, quits when it ends
        NotifyIcon tray;                         // while the window is hidden so: a click brings it back (made the first time)
        Dictionary<string, object> busy;
        Dictionary<string, object> lastSession;
        string lastLog;
        string setupError, cacheError;
        Dictionary<string, object> sizes;        // the caches' sizes, measured when Settings opens (null before)
        bool measuring, pipelinesKept;
        // the caches measured (CacheMove.Measure): asked again while a measure ran (it runs once more after), what it
        // could not read, when; a move of the caches: planning, waiting on its confirm (the page has its token), copying
        bool measureAgain;
        string measureError, measuredAt;
        long measuredLinks;
        bool movePlanning, cacheMoving;
        CacheMove.Plan movePlan;
        string moveToken, moveNote;
        volatile bool moveStop;                  // the move's Cancel (CacheMove.Run's stop: honoured until the new folder is saved)
        // the cache folder Change folder or Use default left, while the page offers to delete what larp left in it (its
        // token names the offer)
        string oldCache, oldToken;
        // the look for saves: on (`importing` too), and its Cancel or the window closing (SaveImport.Find's stop)
        bool looking;
        volatile bool lookStop;
        bool? shortcutOn;                        // the desktop shortcut starts this launcher (Shell.ShortcutStarts; null: read it again)
        long lastPush = -1000;                   // on `clock`
        bool pushQueued;
        bool badCacheLogged;                     // a cache_dir in settings.json that can't be a path: said once in the log
        // the logs
        List<object> sessions = new List<object>();
        string runningLog;                       // the session that is on now (its file name)
        Tail tail;                               // the log the LOG tab follows (null: none, the drawer closed)
        System.Windows.Forms.Timer tailTimer;    // a look for new lines, 4 times a second while a log is followed
        volatile int tailGen;                    // one more at every watch begun or ended: an older read is dropped
        bool tailReading;                        // a read of `tail` is on its way (one at a time)
        bool tailFresh;                          // its next part clears the page's lines first
        bool tailLoaded;                         // the page was told it has the whole log (live lines come after)
        int tailSeq, tailSent, tailAcked;        // the parts' numbers: the last given out, posted, drawn by the page
        long tailPosted;                         // when the last part was posted, on `clock`
        Tail tailParked;                         // the drawer closed: where its log was, for the same log opened again
        string lastExport;
        // the PC check (Compat): the last facts and what the page is told of them; a probe on its way; the first one
        // started; a setting the check reads changed while it ran (check again)
        Compat.Facts pcFacts;
        Dictionary<string, object> pcCheck;
        bool pcProbing, pcStarted, pcAgain;
        // the updater (Update.cs): its checks start once the window has a handle
        readonly Updater updater;
        bool updaterStarted;
        // the keyboard and the mouse (Controls.cs): what the game's settings file said when last read, why it could not
        // be read or written ({kind: "read" | "write", detail}), and the count of reads (the page's own changes wait on it)
        GameControls.Values controls;
        Dictionary<string, object> controlsError;
        int controlsRead;
        string controlsNotTaken = "";

        public MainForm(string selftest, string updatedFrom)
        {
            this.selftest = selftest;
            updater = new Updater(store, Ui, Push, updatedFrom, selftest != null);
            if (selftest == null) HandleCreated += delegate { if (!updaterStarted) { updaterStarted = true; updater.Start(); } };
            Text = Program.PrivateTest ? "LARPSLOP " + Build.Version + " · Private test" : "LARPSLOP";
            BackColor = Ground;
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch (Exception) { }
            // Where it was closed when its title bar is on a screen still there, else centred on the main screen; sized
            // for that screen's scale and fitted inside its work area (no edge behind the taskbar or off the screen).
            Rectangle saved;
            bool maximized;
            Screen at = SavedBounds(store.Text("window", ""), out saved, out maximized) ? Landing(saved) : null;
            Rectangle area = (at ?? Screen.PrimaryScreen).WorkingArea;
            float scale = ScaleAt((at ?? Screen.PrimaryScreen).Bounds);
            MinimumSize = MinFor(scale, area);
            StartPosition = FormStartPosition.Manual;
            Bounds = at != null ? Fit(saved, MinimumSize, area) : FirstBounds(scale, area);
            if (at != null && maximized) { WindowState = FormWindowState.Maximized; shownState = FormWindowState.Maximized; }
            game = GameInfo.Read(store.GameExe());
            if (store.GameExe() == null && selftest == null)
            {
                // No game chosen yet: the one an earlier launcher ran, offered (the first start keeps it once accepted).
                game = GameInfo.Read(Earlier.GameExe());
                offered = game != null;
            }
            ReadControls();
            if (selftest == null) MovingShadowsOffOnce();
            // The PC check, off the window's thread, as soon as the window has a handle to hand its answer to (not in
            // the self-test: it makes D3D12 devices).
            if (selftest == null) HandleCreated += delegate { if (!pcStarted) { pcStarted = true; PcProbe(); } };
            // A ZIP's saves left unpacked by a look the window closed on (DropZipLeft), off the window's thread.
            ThreadPool.QueueUserWorkItem(delegate { DropZipLeft(); });
            // What this larp.exe has in it and lacks beside it, and the saves there are to place, off the window's thread.
            // (on a pool thread: what throws here is logged, never the end of the launcher)
            string cacheAt = CacheDir(), partial = Partial(), pipes = PipelinesDir();
            ThreadPool.QueueUserWorkItem(delegate
            {
                try
                {
                    bool bundled = release != null && Places.HasAny(release.Saves), earlier = !Program.PrivateTest && Places.HasAny(Earlier.Saves), here = Places.HasAny(Places.Saves);
                    bool kept = Kept(pipes, cacheAt, partial);
                    if (release != null)
                    {
                        try
                        {
                            Dictionary<string, bool> k = release.Knows(Switches.Progress, EngineLines.InputText);
                            List<string> lack = release.Missing();
                            if (selftest == null)
                                LauncherLog.Write("larp.exe: " + Places.Short(release.Larp) + (k[Switches.Progress] ? "" : "; it has no " + Switches.Progress) +
                                                  (k[EngineLines.InputText] ? "" : "; it does not say when the title gets its input") +
                                                  (lack.Count > 0 ? "; not beside it: " + string.Join(", ", lack.ToArray()) : ""));
                            Ui(delegate { knows = k; missing = lack; PcJudge(); Push(); });
                        }
                        catch (Exception e) { LauncherLog.Write("larp.exe: could not be looked at: " + e); }
                    }
                    else if (selftest == null) LauncherLog.Write("larp.exe: not beside the launcher, nor in ..\\release");
                    List<object> list = Sessions.List(null);
                    Ui(delegate { sessions = list; bundledSave = bundled; earlierSaves = earlier; savesHere = here; pipelinesKept = kept; Push(); CountSaves(); });
                }
                catch (Exception e) { LauncherLog.Write("the start-up look failed: " + e); }
            });
        }

        // ---------------------------------------------------------------- the window

        public void StartHidden()
        {
            IntPtr h = Handle;    // made, never shown
            StartPage();
            System.Windows.Forms.Timer limit = new System.Windows.Forms.Timer { Interval = 30000 };
            limit.Tick += delegate { limit.Stop(); Result(2, "timeout: the page did not answer in 30 s"); };
            limit.Start();
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            Shell.DarkTitleBar(Handle, Ground, Ink);
            // a second start's ShowMe also reaches a launcher run as administrator (Windows filters it otherwise)
            try { ChangeWindowMessageFilterEx(Handle, Program.ShowMe, 1 /* MSGFLT_ALLOW */, IntPtr.Zero); } catch (Exception) { }
        }

        [DllImport("user32.dll")] static extern bool ChangeWindowMessageFilterEx(IntPtr hwnd, int msg, int action, IntPtr status);
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, int flags);
        [DllImport("user32.dll")] static extern IntPtr MonitorFromRect(ref Rect r, int flags);
        [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint dpiX, out uint dpiY);

        protected override void OnShown(EventArgs e)
        {
            base.OnShown(e);
            StartPage();
        }

        void StartPage()
        {
            string html;
            using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream("LarpSlop.page.html"))
            using (StreamReader r = new StreamReader(s, Encoding.UTF8)) html = r.ReadToEnd();
            // the Text size on the page before its first frame, so its words never jump from one size to the other
            html = WithTextSize(html, TextSizeOf(store));
            // the page's ground from the first frame, so no white flash
            Environment.SetEnvironmentVariable("WEBVIEW2_DEFAULT_BACKGROUND_COLOR", string.Format("FF{0:X2}{1:X2}{2:X2}", Ground.R, Ground.G, Ground.B));
            WebView v = new WebView(Handle, html);
            web = v;
            v.Message += OnMessage;
            v.Failed += delegate (string why) { NoRuntime(v, why); };
            v.Note += delegate (string text) { LauncherLog.Write("webview: " + text); };
            v.Dead += delegate (string why) { Ui(delegate { Remake(v, why); }); };
            v.Created += delegate
            {
                v.Resize(ClientSize.Width, ClientSize.Height);
                v.Visible(WindowState != FormWindowState.Minimized);
                if (WindowState != FormWindowState.Minimized && ActiveForm == this) v.Focus();
            };
            v.Create(Places.WebViewData);
        }

        // The page's view is gone (its browser process ended, while the game ran or after): a new one, with the page
        // made again from the state. At most 3 times in 2 minutes; then a dialog says the window is empty, and its Retry
        // makes the view once more.
        void Remake(WebView old, string why)
        {
            if (old != web || IsDisposed) return;
            long now = clock.ElapsedMilliseconds;
            remade.RemoveAll(delegate (long t) { return now - t > 120000; });
            StopWatch(false);         // (the new page asks for its log again)
            web = null;
            old.Close();
            if (remade.Count >= 3)
            {
                LauncherLog.Write("webview: gone again (" + why + "); not made a 4th time in 2 minutes");
                if (selftest != null) { Result(1, "fail: the page stopped 4 times in 2 minutes (" + why + ")"); return; }
                string text = "LARPSLOP's window stopped working 4 times in 2 minutes, so it is empty now." +
                              (gameRun != null ? " The game is not affected." : "") +
                              "\n\nChoose Retry to load it again. If it keeps stopping, close LARPSLOP and open it again. launcher.log in the logs folder has the details.";
                if (MessageBox.Show(this, text, "LARPSLOP", MessageBoxButtons.RetryCancel, MessageBoxIcon.Warning) == DialogResult.Retry && web == null && !IsDisposed)
                {
                    remade.Clear();
                    LauncherLog.Write("webview: making the view again, as asked");
                    StartPage();
                }
                return;
            }
            remade.Add(now);
            LauncherLog.Write("webview: making the view again (" + why + ")");
            StartPage();
        }

        // The page could not be made. The WebView2 Runtime not there, not loadable or too old (RuntimeMissing): install
        // it. Any other failure (its browser process blocked, out of memory, its data folder unusable): installing changes
        // nothing, so the reason and the log are named.
        void NoRuntime(WebView v, string why)
        {
            if (selftest != null) { Result(1, "fail: " + why); return; }
            LauncherLog.Write("webview: the page could not be made: " + why);
            if (v != null && v.RuntimeMissing)
            {
                string text = "LARPSLOP's window needs the Microsoft Edge WebView2 Runtime, which is part of Windows 11 and comes with Edge on Windows 10.\n\n" +
                              why + "\n\nInstall it from Microsoft's page, then open LARPSLOP again.\n\nOpen Microsoft's page now?";
                if (MessageBox.Show(this, text, "LARPSLOP", MessageBoxButtons.YesNo, MessageBoxIcon.Warning) == DialogResult.Yes)
                    try { Process.Start("https://developer.microsoft.com/microsoft-edge/webview2/"); } catch (Exception) { }
            }
            else MessageBox.Show(this, "LARPSLOP's window couldn't start.\n\n" + why + "\n\nOpen LARPSLOP again. launcher.log in the logs folder has the details.",
                                 "LARPSLOP", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            Close();
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (WindowState != FormWindowState.Minimized) shownState = WindowState;
            if (web == null) return;
            // Minimized (while the game runs): the page is hidden and draws nothing.
            web.Visible(WindowState != FormWindowState.Minimized);
            if (WindowState != FormWindowState.Minimized) web.Resize(ClientSize.Width, ClientSize.Height);
        }

        protected override void OnMove(EventArgs e) { base.OnMove(e); if (web != null) web.Moved(); }

        // The page takes the keyboard when the window does. (MoveFocus can throw an ArgumentException here; WebView.Focus
        // lets every error go, and a minimized window is not asked.)
        protected override void OnActivated(EventArgs e)
        {
            base.OnActivated(e);
            if (web != null && WindowState != FormWindowState.Minimized) web.Focus();
            // (the desktop shortcut may have been deleted or made meanwhile: read again)
            shortcutOn = null;
            Push();
        }

        protected override void WndProc(ref Message m)
        {
            try
            {
                if (m.Msg == 0x02E0)   // WM_DPICHANGED: the new monitor's scale, and the size Windows suggests there
                {
                    Rect r = (Rect)Marshal.PtrToStructure(m.LParam, typeof(Rect));
                    Rectangle to = new Rectangle(r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top);
                    if (WindowState == FormWindowState.Minimized) return;      // (nothing on show to fit)
                    // the least size for that monitor (lowered first, so the suggested size is not grown to the old one)
                    Size min = MinFor((int)((long)m.WParam & 0xFFFF) / 96f, Screen.FromRectangle(to).WorkingArea);
                    MinimumSize = new Size(Math.Min(MinimumSize.Width, min.Width), Math.Min(MinimumSize.Height, min.Height));
                    // (maximized: moved as it is, so the size it goes back to stays its own)
                    if (WindowState == FormWindowState.Normal) Bounds = to;
                    else SetWindowPos(Handle, IntPtr.Zero, to.X, to.Y, to.Width, to.Height, 0x0014 /* SWP_NOZORDER | SWP_NOACTIVATE */);
                    MinimumSize = min;
                    return;
                }
                if (m.Msg == Program.ShowMe && selftest == null)
                {
                    ComeBack();
                    return;
                }
            }
            catch (Exception e) { LauncherLog.Write("window message 0x" + m.Msg.ToString("X4") + " failed and was let go: " + e); return; }
            base.WndProc(ref m);      // (what the base's handlers throw goes to Crash, through Application.ThreadException)
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            // the caches being moved: the window stays until the move has finished or been undone (Windows shutting
            // down still ends it: the source is only deleted after the new folder is saved, so nothing is lost)
            if (cacheMoving && e.CloseReason == CloseReason.UserClosing)
            {
                e.Cancel = true;
                System.Media.SystemSounds.Beep.Play();
                LauncherLog.Write("the window stays open: the caches are being moved");
                return;
            }
            // (a look for saves only reads, or unpacks a ZIP into the launcher's own save-import\zip: it is stopped and the
            // window closes, and what it unpacked goes then or at the next start; an import or a backup writes, so it waits)
            if (((importing && !looking) || backingUp) && e.CloseReason == CloseReason.UserClosing)
            {
                e.Cancel = true;
                System.Media.SystemSounds.Beep.Play();
                return;
            }
            // Restart and update moving the files (a few seconds): the window stays until they have moved (a launcher
            // ended halfway is undone at its next start, but one not ended halfway needs nothing undone)
            if (selftest == null && updater.Moving && e.CloseReason != CloseReason.WindowsShutDown && e.CloseReason != CloseReason.TaskManagerClosing)
            {
                e.Cancel = true;
                LauncherLog.Write("the window stays open: the update is being put in place");
                return;
            }
            if (selftest == null && Visible)
            {
                Rectangle b = WindowState == FormWindowState.Normal ? Bounds : RestoreBounds;
                // (minimized: saved as it was before, maximized or not)
                bool max = (WindowState == FormWindowState.Minimized ? shownState : WindowState) == FormWindowState.Maximized;
                store.Set("window", string.Format(CultureInfo.InvariantCulture, "{0},{1},{2},{3},{4}", b.X, b.Y, b.Width, b.Height, max ? 1 : 0));
                store.Save();
            }
            // A running game goes on, and so must the reading of its output: the launcher holds larp.exe's pipes, and
            // larp writes some lines (the settings menu's changes, its crash notes) with Rust's print, which ends the
            // process when the pipe is gone. So closing the window while larp.exe runs hides it; the launcher quits when
            // the game ends (StartGame), or shows the window again when it is started once more (ShowMe).
            if (selftest == null && gameRun != null && e.CloseReason == CloseReason.UserClosing)
            {
                e.Cancel = true;
                quitAfterGame = true;
                Hide();
                TrayShow();
                LauncherLog.Write("the window was closed while the game runs: hidden until the game ends (an icon in the notification area brings it back)");
                return;
            }
            if (looking) lookStop = true;
            TrayGone();
            StopWatch(false);
            if (tailTimer != null) { tailTimer.Dispose(); tailTimer = null; }
            if (web != null) web.Close();
            base.OnFormClosing(e);
        }

        // ---------------------------------------------------------------- the notification area's icon

        public const string TrayText = "LARPSLOP: the game is running (click to show)";     // (Windows takes 63 characters at most)

        // The window closed while the game runs: an icon in the notification area, its click (or Show) brings the window
        // back, its Stop the game asks first, in the window, as the page's Stop does.
        void TrayShow()
        {
            if (tray == null)
            {
                tray = new NotifyIcon();
                tray.Icon = Icon ?? SystemIcons.Application;
                tray.Text = TrayText;
                ContextMenuStrip menu = new ContextMenuStrip();
                menu.Items.Add("Show LARPSLOP", null, delegate { ComeBack(); });
                menu.Items.Add("Stop the game…", null, delegate { ComeBack(); PostPage("ask", "what", "stopGame"); });
                tray.ContextMenuStrip = menu;
                tray.MouseClick += delegate (object o, MouseEventArgs a) { if (a.Button == MouseButtons.Left) ComeBack(); };
            }
            tray.Visible = true;
        }

        // The icon taken away for good (the launcher quits).
        void TrayGone()
        {
            if (tray == null) return;
            tray.Visible = false;
            if (tray.ContextMenuStrip != null) tray.ContextMenuStrip.Dispose();
            tray.Dispose();
            tray = null;
        }

        // The window back: from the icon, or from a second start of the launcher (ShowMe).
        void ComeBack()
        {
            if (tray != null) tray.Visible = false;
            if (!Visible) { quitAfterGame = false; Show(); LauncherLog.Write("the window is back (it was closed while the game ran)"); }
            if (WindowState == FormWindowState.Minimized) WindowState = shownState;
            Activate();
        }

        // ---------------------------------------------------------------- the window's size and place (pure, tested)

        // The bounds saved at the last close ("x,y,width,height,maximized", written with InvariantCulture), or false.
        static bool SavedBounds(string text, out Rectangle r, out bool maximized)
        {
            r = Rectangle.Empty;
            maximized = false;
            string[] p = (text ?? "").Split(',');
            int x, y, w, h;
            if (p.Length < 5 || !Int(p[0], out x) || !Int(p[1], out y) || !Int(p[2], out w) || !Int(p[3], out h) || w <= 0 || h <= 0) return false;
            r = new Rectangle(x, y, w, h);
            maximized = p[4] == "1";
            return true;
        }

        static bool Int(string s, out int n) { return int.TryParse(s, NumberStyles.Integer, CultureInfo.InvariantCulture, out n); }

        // The screen a window at `r` opens on: the first whose work area holds part of its title bar, or null.
        static Screen Landing(Rectangle r)
        {
            Rectangle title = new Rectangle(r.X + 40, r.Y + 10, 200, 40);
            foreach (Screen s in Screen.AllScreens) if (s.WorkingArea.IntersectsWith(title)) return s;
            return null;
        }

        // The scale (1 = 100 %) of the monitor that holds most of `r`; the system's where Windows can't say.
        static float ScaleAt(Rectangle r)
        {
            try
            {
                Rect at = new Rect { Left = r.Left, Top = r.Top, Right = r.Right, Bottom = r.Bottom };
                uint x, y;
                if (GetDpiForMonitor(MonitorFromRect(ref at, 2 /* MONITOR_DEFAULTTONEAREST */), 0 /* MDT_EFFECTIVE_DPI */, out x, out y) == 0 && x > 0) return x / 96f;
            }
            catch (Exception) { }
            using (Graphics g = Graphics.FromHwnd(IntPtr.Zero)) return g.DpiX / 96f;
        }

        // 1024 x 700 at the least, but never more than the work area (200 % on a 1080p screen).
        static Size MinFor(float scale, Rectangle area)
        {
            return new Size(Math.Min((int)(1024 * scale), area.Width), Math.Min((int)(700 * scale), area.Height));
        }

        // The first window: 1280 x 800, at most 90 % of the work area, at least MinFor; centred in it.
        static Rectangle FirstBounds(float scale, Rectangle area)
        {
            Size min = MinFor(scale, area);
            int w = Math.Max(Math.Min((int)(1280 * scale), area.Width * 9 / 10), min.Width);
            int h = Math.Max(Math.Min((int)(800 * scale), area.Height * 9 / 10), min.Height);
            return Fit(new Rectangle(area.Left + (area.Width - w) / 2, area.Top + (area.Height - h) / 2, w, h), min, area);
        }

        // `r` inside `area`: its size between `min` and the area's, moved in so no edge is outside it.
        static Rectangle Fit(Rectangle r, Size min, Rectangle area)
        {
            int w = Math.Min(Math.Max(r.Width, min.Width), area.Width), h = Math.Min(Math.Max(r.Height, min.Height), area.Height);
            int x = Math.Max(area.Left, Math.Min(r.X, area.Right - w)), y = Math.Max(area.Top, Math.Min(r.Y, area.Bottom - h));
            return new Rectangle(x, y, w, h);
        }

        void Ui(MethodInvoker a)
        {
            try { if (IsHandleCreated && !IsDisposed) BeginInvoke(a); } catch (InvalidOperationException) { }
        }

        void Result(int code, string text)
        {
            if (selftest == null) return;
            try { File.WriteAllText(selftest, text + Environment.NewLine, new UTF8Encoding(false)); } catch (Exception) { }
            ExitCode = code;
            if (web != null) web.Close();
            Application.ExitThread();
        }

        // ---------------------------------------------------------------- what the page is told

        // The cache folder larp.exe gets: the one picked in Settings, else larp's own default (an LARP_CACHE_DIR the
        // launcher was started with is not passed on).
        string CacheDir()
        {
            string own = store.Text("cache_dir", ""), dir = CacheDirOf(own);
            if (dir != own && own.Length > 0 && !badCacheLogged)
            {
                badCacheLogged = true;
                LauncherLog.Write("cache folder: \"" + Places.Short(own) + "\" in settings.json is not a folder's path; larp's default is used");
            }
            return dir;
        }

        // Settings, Game, Text size: the words of Settings, the Log and the dialogs at 100, 115 or 130 % (the page's
        // app.css; the home screen keeps its size). Kept as text_size, none for 100; anything else reads as 100.
        internal static readonly string[] TextSizes = { "100", "115", "130" };
        internal static string TextSizeOf(Store s)
        {
            string t = s.Text("text_size", "100");
            return Array.IndexOf(TextSizes, t) >= 0 ? t : "100";
        }
        internal static void SetTextSize(Store s, object value)
        {
            string t = Convert.ToString(value, CultureInfo.InvariantCulture);
            s.Set("text_size", t == "115" || t == "130" ? t : null);
        }
        // The page with the Text size on its <html> (app.css reads data-text-size); 100 leaves it as it is.
        internal static string WithTextSize(string html, string size)
        {
            const string tag = "<html lang=\"en\">";
            int at = html.IndexOf(tag, StringComparison.Ordinal);
            if (at < 0 || size == "100" || Array.IndexOf(TextSizes, size) < 0) return html;
            return html.Substring(0, at) + "<html lang=\"en\" data-text-size=\"" + size + "\">" + html.Substring(at + tag.Length);
        }

        // The picked cache folder, when it is a full path Windows takes ("D:\temp" written by hand in settings.json
        // reads as a tab, and throws wherever it is used); else larp's default.
        static string CacheDirOf(string own)
        {
            if (string.IsNullOrEmpty(own)) return Places.DefaultCache;
            try { if (own.IndexOfAny(Path.GetInvalidPathChars()) < 0 && Path.IsPathRooted(own) && Path.GetFullPath(own).Length > 0) return own; }
            catch (Exception) { }
            return Places.DefaultCache;
        }

        // Pipelines kept for the cache folder `dir` (in `pipelines`, PipelinesDir: <dir>\pipelines unless larp is told
        // another folder), and all made: a session that ended while the game's menu still waited on them leaves that
        // folder named in settings.json ("pipelines_partial"), so the next start is a first start still.
        static bool Kept(string pipelines, string dir, string partial)
        {
            return Places.HasAny(pipelines) && !SameDir(partial, dir);
        }

        // The folder larp keeps its compiled pipelines in, as larp finds it (CacheMove.PipelinesAt): LARP_PIPELINE_CACHE_DIR
        // in the Extra switches (of `source`: a Safe launch has none), else pipeline_cache_dir in the game's settings
        // file, else <cache>\pipelines. Only read here: what larp.exe gets stays as it was.
        string PipelinesDir(Store source = null)
        {
            Store s = source ?? store;
            string env = null, setting;
            foreach (KeyValuePair<string, string> p in Switches.Further(s.Text("extra", ""), null, null, Switches.CompatibilityMode(s)))
                if (p.Key == "LARP_PIPELINE_CACHE_DIR") env = p.Value;
            if (controls == null || !controls.Raw.TryGetValue(GameControls.PipelineCacheDir, out setting)) setting = null;
            return CacheMove.PipelinesAt(CacheDir(), env, setting, release != null ? release.Root : null);
        }

        // Whether `pipelines` is a folder other than <cache>\pipelines (one the player named: Clear leaves it alone).
        static bool PipelinesElsewhere(string pipelines, string cache)
        {
            try { return !SameDir(Path.GetFullPath(pipelines), Path.GetFullPath(Path.Combine(cache, "pipelines"))); }
            catch (Exception) { return false; }
        }

        // Clear pipeline cache's refusal when larp keeps its pipelines in a folder the player named (PipelinesElsewhere),
        // or null: Clear deletes <cache>\pipelines only, never a folder named in the Extra switches or settings.ini.
        static string PipelinesKeptElsewhere(string pipelines, string cache)
        {
            if (!PipelinesElsewhere(pipelines, cache)) return null;
            return "Nothing was deleted: the pipeline cache is kept in " + Places.Short(pipelines) +
                   ", a folder named in Extra switches or in the game’s settings.ini. Delete the files there yourself.";
        }

        static bool SameDir(string a, string b) { return string.Equals(a.TrimEnd('\\'), b.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase); }

        string Partial() { return store.Text("pipelines_partial", ""); }

        bool FirstStart { get { return game == null || !store.Flag("setup_done", false); } }

        // Whether Windows' own short time has 12 hours (its pattern's h, not H; a quoted part such as fr-CA's 'h' is
        // words, not the hour). The page's own locale follows Windows' language, not its region's format.
        static bool Hour12(CultureInfo culture)
        {
            string p = culture.DateTimeFormat.ShortTimePattern ?? "";
            StringBuilder b = new StringBuilder();
            char quote = '\0';
            for (int i = 0; i < p.Length; i++)
            {
                char c = p[i];
                if (quote != '\0') { if (c == quote) quote = '\0'; continue; }
                if (c == '\'' || c == '"') { quote = c; continue; }
                if (c == '\\') { i++; continue; }
                b.Append(c);
            }
            return b.ToString().IndexOf('h') >= 0;
        }

        Dictionary<string, object> State()
        {
            Dictionary<string, object> s = new Dictionary<string, object>();
            s["version"] = Build.Version;
            s["privateTest"] = Program.PrivateTest;
            s["firstStart"] = FirstStart;
            s["hour12"] = Hour12(CultureInfo.CurrentCulture);         // (the page writes times as Windows' own format does)
            Dictionary<string, object> g = new Dictionary<string, object>();
            g["set"] = game != null;
            if (game != null) { g["version"] = game.Version; g["dir"] = Places.Short(game.Dir); }
            g["offered"] = offered;
            s["game"] = g;
            Dictionary<string, object> paths = new Dictionary<string, object>();
            paths["profile"] = Places.Short(Places.Home);
            paths["cache"] = Places.Short(CacheDir());
            long free = Places.FreeBytes(CacheDir());
            paths["cacheFree"] = free < 0 ? null : (object)free;
            paths["cacheCustom"] = store.Text("cache_dir", "").Length > 0;
            paths["cacheDrive"] = Places.DriveOf(CacheDir());          // ("C:": the shown path may start %LOCALAPPDATA%)
            s["paths"] = paths;
            // the caches: sizes once measured (Settings), whether pipelines are kept from an earlier start
            Dictionary<string, object> c = new Dictionary<string, object>();
            c["pipelines"] = sizes != null ? sizes["pipelines"] : null;
            c["shaders"] = sizes != null ? sizes["shaders"] : null;
            c["dstorage"] = sizes != null ? sizes["dstorage"] : null;
            c["images"] = sizes != null ? sizes["images"] : null;           // (larp's patched copies of the game's program)
            c["total"] = sizes != null ? sizes["total"] : null;
            // the pipelines' folder when larp is told another than <cache>\pipelines (Extra switches or the game's settings
            // file): shown, measured there, never cleared; "" when they are in the cache folder
            string pipes = PipelinesDir();
            c["pipelinesDir"] = PipelinesElsewhere(pipes, CacheDir()) ? Places.Short(pipes) : "";
            c["measuredAt"] = sizes != null ? measuredAt : null;
            c["measureError"] = measureError ?? "";       // (a part that could not all be read: its size is less than shown)
            c["links"] = measuredLinks;                   // (links in the caches, not followed: a move refuses them)
            long driveFree, driveSize;
            CacheMove.Space(CacheDir(), out driveFree, out driveSize);
            c["driveFree"] = driveFree < 0 ? null : (object)driveFree;
            c["driveSize"] = driveSize < 0 ? null : (object)driveSize;
            c["drive"] = Places.DriveOf(CacheDir());
            c["planning"] = movePlanning;
            c["moving"] = cacheMoving;
            c["note"] = moveNote ?? "";
            c["measuring"] = measuring;
            c["kept"] = pipelinesKept;
            c["error"] = cacheError ?? "";
            s["caches"] = c;
            Dictionary<string, object> save = new Dictionary<string, object>();
            save["bundled"] = bundledSave;
            save["earlier"] = earlierSaves;
            save["here"] = savesHere;
            save["dir"] = Places.Short(Places.Saves);
            save["importing"] = importing;
            save["count"] = saveCount;
            save["latest"] = saveLatest != DateTime.MinValue ? Utc(saveLatest) : null;
            save["backups"] = backupCount;
            save["backingUp"] = backingUp;
            save["autoBackups"] = AutoSaves.Keep(store);
            // what the last automatic backup that failed said ("" with backups off, or once one is made)
            save["autoBackupError"] = AutoSaves.Keep(store) > 0 ? (AutoSaves.Failure ?? "") : "";
            s["save"] = save;
            s["lastSession"] = lastSession;
            s["busy"] = busy;
            Dictionary<string, object> set = new Dictionary<string, object>();
            set["perfPanel"] = store.Flag("perf_panel", false);
            set["resolution"] = store.Text("resolution", "");
            foreach (var sw in Switches.Further(store.Text("extra", ""), null, null, Switches.CompatibilityMode(store)))
                if (sw.Key == "LARP_RESOLUTION") set["resolutionExtra"] = sw.Value;
            set["hasUltrawide"] = Catalog.Find(Switches.NativeUltrawide) != null;
            set["hasCompatibility"] = Catalog.Find(Switches.Compatibility) != null;
            set["nativeUltrawide"] = store.Flag("native_ultrawide", false);
            string seriesSBlocked = SeriesSBlocked();
            set["console"] = Switches.ConsoleOf(store) == Switches.SeriesS && seriesSBlocked == null ? Switches.SeriesS : Switches.SeriesX;
            set["seriesSBlocked"] = seriesSBlocked;
            set["frameRate"] = Switches.FrameRate(store);
            set["frameRateExtra"] = Switches.ExtraFrameRate(store.Text("extra", "")) ?? "";      // (it wins over frameRate)
            set["compileThreads"] = Switches.Compile(store);
            set["compileThreadsOwn"] = Switches.OwnWorkers(Environment.ProcessorCount);             // (what "auto" and "max"
            set["compileThreadsMost"] = Switches.MostWorkers(Environment.ProcessorCount);           //  are on this PC)
            set["compileThreadsExtra"] = Switches.ExtraWorkers(store.Text("extra", "")) ?? "";     // (it wins over compileThreads)
            set["skipIntro"] = store.Flag("skip_intro", false);
            set["stretch"] = store.Flag("stretch", false);
            set["keepGameTaa"] = store.Flag("keep_game_taa", false);
            set["dred"] = store.Flag("dred", false);
            set["noTearing"] = store.Flag("no_tearing", false);
            set["borderless"] = store.Flag("borderless", true);
            set["skipWhileCompiling"] = Switches.KeepPlayingWhileCompiling(store);
            set["compatibilityMode"] = Switches.CompatibilityMode(store);
            set["hasRx7900Xt"] = Catalog.Find(Switches.XtTuning) != null && Compat.HasRx7900Xt(pcFacts);
            set["rx7900XtTuning"] = Switches.Rx7900XtTuning(store);
            set["hasSpeedUps"] = Switches.HasSpeedUps();
            set["speedUps"] = Switches.SpeedUps(store);
            set["minimizeOnPlay"] = store.Flag("minimize_on_play", true);
            set["textSize"] = TextSizeOf(store);
            set["audioLock"] = store.Flag("audio_lock", false);
            set["dspConvolveOff"] = store.Flag("dsp_convolve_off", false);
            set["dspGain"] = store.Text("dsp_gain", "1");
            set["agilitySystem"] = store.Flag("agility_system", false);
            List<object> ins = new List<object>();
            foreach (string[] i in Switches.Insertable) ins.Add(new Dictionary<string, object> { { "line", i[0] }, { "say", i[1] } });
            set["insertable"] = ins;
            set["dstorageGb"] = Switches.Dstorage(store);
            set["dstorageGbExtra"] = Switches.ExtraDstorage(store.Text("extra", "")) ?? "";        // (it wins over dstorageGb)
            set["upscalers"] = UpscalersFound();                                                       // ({fsr, dlss, xess, dlssFg})
            set["fsrVersion"] = Switches.FsrVersionOf(store);
            set["fsrVersionExtra"] = Switches.ExtraFsrVersion(store.Text("extra", "")) ?? "";      // (it wins over fsrVersion)
            set["pictureExtra"] = Switches.ExtraPicture(store.Text("extra", ""));                     // (they win over the file's)
            set["extra"] = store.Text("extra", "");
            set["lastTab"] = store.Text("last_tab", "play");
            s["settings"] = set;
            s["profiles"] = ProfileState();
            Dictionary<string, object> sc = new Dictionary<string, object>();
            // (on when the link is there and starts this launcher; a link a copy in another folder left counts as off)
            if (!shortcutOn.HasValue) shortcutOn = Shell.ShortcutStarts(Application.ExecutablePath);
            sc["exists"] = shortcutOn.Value;
            s["shortcut"] = sc;
            s["compat"] = PcState();
            s["controls"] = ControlsState();
            s["extraNote"] = Switches.Note(store.Text("extra", ""), CardGen(), Switches.CompatibilityMode(store));
            s["setupError"] = setupError ?? "";
            s["settingsError"] = store.LastError;
            s["release"] = release != null;
            s["missing"] = missing;
            s["sessions"] = sessions;
            s["runningLog"] = runningLog;
            s["update"] = updater.ToJson();
            return s;
        }

        // The state to the page; at most eight times a second while the game's count of pipelines moves.
        void Push()
        {
            if (web == null || !web.Ready) return;
            if (clock.ElapsedMilliseconds - lastPush < 120)
            {
                if (pushQueued) return;
                pushQueued = true;
                System.Windows.Forms.Timer t = new System.Windows.Forms.Timer { Interval = 130 };
                t.Tick += delegate { t.Stop(); t.Dispose(); pushQueued = false; Push(); };
                t.Start();
                return;
            }
            lastPush = clock.ElapsedMilliseconds;
            Dictionary<string, object> m = new Dictionary<string, object>();
            m["type"] = "state";
            m["state"] = State();
            web.Post(Json.Write(m));
        }

        // ---------------------------------------------------------------- what the page asks

        static string Str(Dictionary<string, object> m, string key) { object v; return m.TryGetValue(key, out v) && v != null ? Convert.ToString(v, CultureInfo.InvariantCulture) : ""; }

        void OnMessage(string json)
        {
            string cmd = "";
            try
            {
                Dictionary<string, object> m = Json.Read(json);
                cmd = Str(m, "cmd");
                switch (cmd)
                {
                    case "ready":
                        Push();
                        if (selftest != null) SelfCheck();
                        break;
                    case "pickGame": PickGame(); break;
                    case "pickProfile": PickProfile(); break;
                    case "pickCache": PickCache(); break;
                    case "defaultCache": UseCache(null); break;
                    case "finishSetup":
                        // (the game an earlier launcher ran, accepted)
                        if (game == null) break;
                        if (offered) store.Set("exe", game.Exe);
                        store.Set("setup_done", true);
                        if (!store.Save()) { setupError = store.LastError; PostPage("setupFailed"); Push(); break; }
                        if (Str(m, "shortcut") == "True" && !Shell.MakeShortcut(Application.ExecutablePath)) ShortcutFailed(true);
                        shortcutOn = null;
                        offered = false;
                        setupError = null;
                        Push();
                        break;
                    // (Check again: what larp.exe needs beside it read again too, so files put back are seen without a
                    // restart; larp.exe itself is looked for at the start only)
                    case "checkPc": if (release != null) missing = release.Missing(); PcProbe(); break;
                    case "play": Play(false); break;
                    case "playSafe": Play(false, true); break;
                    case "playMesh": Play(true, false, true); break;
                    case "profile":
                        string problem = ProfileAction(Str(m, "action"), Str(m, "name"));
                        PostPage("settingResult", "key", "profile", "error", problem);
                        Push();
                        break;
                    // (the stage after a crash: the same run once more with the crash data on)
                    case "playDred": Play(true); break;
                    case "stopGame": if (gameRun != null) gameRun.Stop(); break;
                    case "sizes": MeasureCaches(); break;
                    // Settings, Controls shown: the game's settings file read again (it may have been changed by hand)
                    case "controlsRead": ReadControls(); Push(); break;
                    case "catalog":
                        var entries = new List<object>();
                        foreach (Catalog.Entry e in Catalog.All)
                        {
                            // Keep picker eligibility in sync with manual override validation.
                            if (Switches.Further(e.Name + "=1", null, null).Count == 0) continue;
                            entries.Add(new { name = e.Name, reads = e.Reads, def = e.Default, text = e.Text,
                                tuned = e.Tuned || e.Name == "LARP_SPLIT_READINESS", rebuild = Array.IndexOf(Switches.CacheKey, e.Name) >= 0 });
                        }
                        PostPage("catalog", "entries", entries);
                        break;
                    // A cache is cleared only from its confirm in Settings (the page sends confirmed: true from the
                    // dialog's yes and from nowhere else).
                    case "clearPipelines": ClearCache("pipelines", Str(m, "confirmed") == "True"); break;
                    case "clearShaders": ClearCache("shaders", Str(m, "confirmed") == "True"); break;
                    case "clearDstorage": ClearCache("dstorage", Str(m, "confirmed") == "True"); break;
                    // Move the caches: the new folder picked and checked (a plan with a token), then its confirm's yes
                    // with that token, or its cancel
                    case "moveCaches": MovePick(); break;
                    case "moveCachesGo": MoveGo(Str(m, "token")); break;
                    case "moveCachesCancel": if (Str(m, "token") == moveToken) { moveToken = null; movePlan = null; } break;
                    // (the move's Cancel while it checks or copies: CacheMove.Run stops at its next file)
                    case "moveCachesStop": if (cacheMoving) moveStop = true; break;
                    // the old caches left behind by Change folder or Use default, deleted from their offer's yes
                    case "oldCachesDelete": OldCachesDelete(Str(m, "token")); break;
                    case "set":
                        string key = Str(m, "key");
                        string error = Set(key, m.ContainsKey("value") ? m["value"] : null);
                        if (key != "lastTab") PostPage("settingResult", "key", key, "error", error);
                        break;
                    case "open": Open(Str(m, "what")); break;
                    case "shortcut":
                        if (Str(m, "make") == "True") { if (!Shell.MakeShortcut(Application.ExecutablePath)) ShortcutFailed(true); }
                        else { Shell.RemoveShortcut(); if (File.Exists(Shell.ShortcutPath)) ShortcutFailed(false); }
                        shortcutOn = null;
                        Push();
                        break;
                    case "sessions": RefreshSessions(); break;
                    case "logWatch": Watch(Str(m, "id"), Str(m, "resume") == "True"); break;
                    // (the page drew a part: the next may come; the drawer closed: the reading ends, its place kept)
                    case "logAck": TailAck(Str(m, "id"), Str(m, "seq")); break;
                    case "logClose": StopWatch(true); break;
                    case "copy":
                        // (answered: the page says "Copied" only when the clipboard took it)
                        string text = Str(m, "text");
                        if (text.Length == 0) break;
                        try { Clipboard.SetDataObject(text, true, 5, 100); PostPage("copied", "ok", true); }
                        catch (System.Runtime.InteropServices.ExternalException ce)
                        {
                            LauncherLog.Write("copy: the clipboard refused: " + ce.Message);
                            PostPage("copied", "ok", false, "error", "Another program is using the clipboard. Try again.");
                        }
                        break;
                    case "export": ExportLog(Str(m, "id"), Str(m, "hide") != "False"); break;
                    // (the waits' Cancel: export, the save manager's read of the saves, a backup)
                    case "exportStop": ExportStop(); break;
                    case "savesReadStop": SavesReadStop(); break;
                    case "backupStop": if (backingUp) backupStop = true; break;
                    case "copySummary": CopySummary(Str(m, "id")); break;
                    case "updateCheck": updater.Check(true); break;
                    // (from its dialog's yes)
                    case "updateApply": UpdateNow(); break;
                    // importing saves: the folder or .zip, then the saves the player kept on (by name, from that look)
                    case "importSaves": ImportPick(Str(m, "from")); break;
                    case "importSavesGo": ImportGo(Str(m, "token"), Names(m.ContainsKey("names") ? m["names"] : null)); break;
                    case "importCancel": ImportDrop(); break;
                    // (the look for saves stopped from its wait's Cancel)
                    case "importStop": if (looking) lookStop = true; break;
                    // the save manager: the player's saves and the backups, a .zip of the saves, a backup brought back in
                    case "savesList": SavesList(); break;
                    case "backupSaves": BackupSaves(); break;
                    case "restoreBackup": RestoreBackup(Str(m, "id")); break;
                }
            }
            catch (Exception e)
            {
                // (the setup's own commands answer under the game folder; any other answers as itself, with the
                // command's name, and the page says what failed)
                LauncherLog.Write("the page's \"" + cmd + "\" failed: " + e);
                string words = Plain(e);
                if (cmd == "pickGame" || cmd == "finishSetup") setupError = "The game folder couldn’t be set: " + words;
                else PostPage("error", "cmd", cmd, "words", char.ToUpperInvariant(words[0]) + words.Substring(1));
                Push();
            }
        }

        // The desktop shortcut not made or not removed (Shell lets the error go): the log and the page say so, as
        // settingResult for "shortcut".
        void ShortcutFailed(bool make)
        {
            LauncherLog.Write("desktop shortcut: not " + (make ? "made" : "removed") + ": " + Places.Short(Shell.ShortcutPath));
            // (making says why when Shell knows: Shell.ShortcutError is already the player's words)
            string why = make && !string.IsNullOrEmpty(Shell.ShortcutError) ? Shell.ShortcutError
                       : make ? "LARPSLOP couldn’t put a shortcut on the desktop." : "LARPSLOP couldn’t remove its shortcut from the desktop.";
            PostPage("settingResult", "key", "shortcut", "error", why);
        }

        // Exercise the embedded page with synthetic probe results. Never invoke Play or change a preference.
        const string CheckLauncherPage = @"(() => {
          const ui = window.LarpSlop, original = ui.state(), $ = selector => document.querySelector(selector);
          const show = (rows, state = 'done') => ui.receive({type: 'state', state: {
            ...original, release: true, firstStart: false, game: {set: true}, caches: {kept: true}, compat: {state, rows}
          }});
          try {
            // (under Play only the status line: the version, and what the check is doing or how many notes it has)
            const version = String(original.version || '');
            for (const status of ['checking', 'unknown', 'ok', 'warn', 'tested']) {
              show(status === 'checking' ? [] : [{id: 'gpu', status}], status === 'checking' ? 'checking' : 'done');
              const line = $('#s-below .status-line'), said = status === 'checking' ? 'Checking this PC' : status === 'warn' ? '1 note' : '';
              if (!$('#s-actions [data-act=play]') || $('#s-figure').textContent || !line || $('#s-below').children.length !== 1 ||
                  !line.textContent.includes(version) || (said ? !line.textContent.includes(said) : /note|Checking/.test(line.textContent)) ||
                  $('.tools [data-drawer=pc]') || $('#s-verdict')) return 'unexpected home content during ' + status;
            }
            // (the one thing that stops the game has its fix here: the fix takes Play's place, Check again beside it)
            show([{id: 'vcrt', status: 'fail', reason: 'vcrt-missing'}]);
            if (!$('#s-actions .play[data-act=vcredist]') || !$('#s-actions [data-act=recheck]') || !$('#s-figure .blockers')) return 'missing runtime fix';
            const laptop = [{id: 'gpu', status: 'ok'}, {id: 'vram', status: 'warn', gb: 8}];
            show(laptop);
            ui.openDrawer('settings', {cat: 'display'});
            ui.receive({type: 'state', state: {...ui.state(), lastSession: {
              how: 'closed', fsr: 'FSR 4.1.2', generator: 'FSR 3.1.6 (2x)', rates: '30.0 game fps, 58.9 present calls/s'
            }}});
            const display = $('#d-settings').textContent;
            if (!display.includes('FSR 4.1.2') || !display.includes('FSR 3.1.6 (2x)') ||
                !display.includes('58.9 present calls/s')) return 'separate graphics results';
            const restoreDisplay = ui.state();
            const probeGenerator = (gen) => ui.receive({type: 'state', state: {...restoreDisplay,
              settings: {...restoreDisplay.settings, upscalers: {fsr: true, dlss: false}, pictureExtra: {}},
              controls: {...restoreDisplay.controls, picture: {upscaler: 'fsr', frame_generation: '2x', frame_generator: gen}}
            }});
            const choices = () => {
              const pick = $('#d-settings [data-seg=pic-frame_generation] select');
              return pick && !pick.disabled && Array.from(pick.options).filter(o => !o.disabled).map(o => o.value).join(',');
            };
            probeGenerator('fsr');
            if (choices() !== 'off,2x') return 'ordinary FSR choices ' + choices();
            probeGenerator('fsr hybrid');
            if (choices() !== 'off,2x,4x') return 'hybrid choices ' + choices();
            ui.receive({type: 'state', state: restoreDisplay});
            const resolution = $('#d-settings [data-set=resolution] select');
            if (!resolution || !resolution.options.length || resolution.disabled) return 'resolution choices';
            const was = resolution.value, down = new KeyboardEvent('keydown', {key: 'ArrowDown', bubbles: true, cancelable: true});
            resolution.dispatchEvent(down);
            if (!down.defaultPrevented || resolution.value !== was) return 'picker arrow keys';
            $('#d-settings [data-cat=display]').dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowLeft', bubbles: true}));
            if (!$('#d-settings [data-cat=game][aria-selected=true]')) return 'settings navigation';
            if (!!$('#d-settings [data-act=pickProfile]') === !!original.privateTest) return 'profile picker isolation';
            $('#d-settings [data-cat=display]').click();
            if ($('#advanced-graphics').open || !$('#advanced-graphics [data-set=console]')) return 'advanced graphics';
            $('[data-act=choosePreset]').click();
            if ($('[name=preset]:checked').value !== 'Performance') return 'preset suggestion';
            ui.closeDialog(false);
            ui.receive({type: 'state', state: {...ui.state(), profiles: {preset: 'Balanced'}}});
            $('[data-act=choosePreset]').click();
            if ($('[name=preset]:checked').value !== 'Balanced') return 'saved preset replaced';
            ui.closeDialog(false);
            const search = $('[data-in=settingsSearch]');
            search.value = 'compile threads';
            search.dispatchEvent(new Event('input', {bubbles: true}));
            $('.setting-hit').click();
            if (!$('#cache-options').open || !$('#cache-options [data-set=compileThreads] select') ||
                !$('#d-settings [data-act=playSafe]')) return 'advanced search';
            ui.receive({type: 'state', state: {...ui.state(), caches: {measuring: true}}});
            if (!$('#cache-options').open) return 'collapsed during refresh';
            return 'ok';
          } catch (e) { return String(e); }
          finally { ui.closeDialog(false); ui.closeDrawer(); ui.receive({type: 'state', state: original}); }
        })()";

        // The build's own check: every part's tests pass, and the page answered and shows what it was told.
        void SelfCheck()
        {
            List<string> failures = new List<string>();
            int passed = 0, total = 0;
            Func<int, int, bool> add = delegate (int got, int of) { passed += got; total += of; return true; };
            int t1, p1 = Redact.SelfTest(failures, out t1); add(p1, t1);
            int t2, p2 = Switches.SelfTest(failures, out t2); add(p2, t2);
            int t3, p3 = EngineLines.SelfTest(failures, out t3); add(p3, t3);
            int t4, p4 = Run.SelfTest(failures, out t4); add(p4, t4);
            int t5, p5 = HostSelfTest(failures, out t5); add(p5, t5);
            int t6, p6 = SessionStats.SelfTest(failures, out t6); add(p6, t6);
            int t7, p7 = Compat.SelfTest(failures, out t7); add(p7, t7);      // the PC check's rules on made-up PCs
            int t8, p8 = Updates.SelfTest(failures, out t8); add(p8, t8);      // versions, the releases page, signatures, a folder updated
            int t9, p9 = SaveImport.SelfTest(failures, out t9); add(p9, t9);   // saves found, brought in, a failure put back
            int t10, p10 = GameControls.SelfTest(failures, out t10); add(p10, t10); // the keys' tables, larp's ini edit, key lists
            int t11, p11 = Export.SelfTest(failures, out t11); add(p11, t11);  // a made-up session's summary
            int t12, p12 = Catalog.SelfTest(failures, out t12); add(p12, t12); // larp's switches, read from catalog.rs
            int tLocation, pLocation = ProfileLocation.SelfTest(failures, out tLocation); add(pLocation, tLocation);
            int tMove, pMove = CacheMove.SelfTest(failures, out tMove); add(pMove, tMove); // the caches measured and moved, in fresh %TEMP% folders
            ProfileTests(delegate (string name, Action test)
            {
                total++;
                try { test(); passed++; } catch (Exception e) { failures.Add(name + ": " + e.Message); }
            });
            int tTail, pTail = Tail.SelfTest(failures, out tTail); add(pTail, tTail); // the Log's reading: parts, long lines, a log added to
            System.Windows.Forms.Timer t = new System.Windows.Forms.Timer { Interval = 600 };
            t.Tick += delegate
            {
                t.Stop();
                // the page's capture of a key (app.js) names keys as GameControls.BrowserCodes and MouseButtons do
                web.Run("window.LarpSlop && LarpSlop.keyCodes ? LarpSlop.keyCodes() : ''", delegate (string codes)
                {
                    object v;
                    string got = codes != null && Json.Read("{\"v\":" + codes + "}").TryGetValue("v", out v) ? v as string : null, want = GameControls.PageCodes();
                    total++;
                    if (got == want) passed++; else failures.Add("controls: the page's key codes differ from GameControls.BrowserCodes: " + (got ?? "(no answer)"));
                    web.Run(CheckLauncherPage, delegate (string flow)
                    {
                        total++;
                        if (flow == "\"ok\"") passed++; else failures.Add("launcher page: " + (flow ?? "(no answer)"));
                        string tests = "tests " + passed + "/" + total + (failures.Count > 0 ? " (" + string.Join("; ", failures.ToArray()) + ")" : "");
                        web.Run("[document.querySelector('#app').dataset.screen, document.querySelector('#wordmark').textContent, " +
                                "getComputedStyle(document.body).backgroundColor, document.querySelectorAll('.drawer > .dh').length, " +
                                "document.querySelectorAll('#s-actions button, #s-actions .play').length].join('|')",
                            delegate (string result)
                            {
                                string ground = string.Format("rgb({0}, {1}, {2})", Ground.R, Ground.G, Ground.B);
                                // (the answer is JSON: the string read out of its quotes, so the last count is the
                                // number of buttons on show)
                                object pv;
                                string page = null;
                                try { page = result != null && Json.Read("{\"v\":" + result + "}").TryGetValue("v", out pv) ? pv as string : null; }
                                catch (Exception) { }
                                bool ok = page != null && page.Contains(ground + "|3|") && !page.EndsWith("|0", StringComparison.Ordinal) && passed == total;
                                Result(ok ? 0 : 1, tests + " | page " + (result ?? "(no answer)") + " | runtime " + web.RuntimeVersion);
                            });
                    });
                });
            };
            t.Start();
        }

        // The host's own tests: a view with no controller takes every call (Focus first: an uncaught error there
        // crashes the window), and our error dialog can be made.
        static int HostSelfTest(List<string> failures, out int total)
        {
            int passed = 0; total = 0;
            Action<string, Action> must = delegate (string name, Action act)
            {
                try { act(); passed++; } catch (Exception e) { failures.Add(name + " threw " + e.GetType().Name + ": " + e.Message); }
            };
            WebView none = new WebView(IntPtr.Zero, "");
            total += 7;
            must("Focus() with no controller", delegate { none.Focus(); });
            must("Resize() with no controller", delegate { none.Resize(10, 10); });
            must("Visible() with no controller", delegate { none.Visible(false); none.Visible(true); });
            must("Moved() with no controller", delegate { none.Moved(); });
            must("Post() with no controller", delegate { none.Post("{}"); });
            must("Run() with no controller", delegate { string got = "x"; none.Run("1", delegate (string r) { got = r; }); if (got != null) throw new Exception("done not told"); });
            must("Close() twice", delegate { none.Close(); none.Close(); });
            total += 1;
            must("our error dialog", delegate { using (ErrorBox b = new ErrorBox(new InvalidOperationException("self-test"), false)) { } });
            // the notification area's icon made and let go (never shown here), its text within Windows' 63 characters
            total += 1;
            must("the notification area's icon", delegate
            {
                if (TrayText.Length > 63) throw new Exception("its text has " + TrayText.Length + " characters");
                using (NotifyIcon t = new NotifyIcon())
                {
                    t.Icon = SystemIcons.Application;
                    t.Text = TrayText;
                    t.ContextMenuStrip = new ContextMenuStrip();
                    t.ContextMenuStrip.Items.Add("Show LARPSLOP");
                    t.ContextMenuStrip.Dispose();
                }
            });

            // the page's clock: 12 hours where Windows' short time has them, a quoted h in the pattern no hour
            total += 1;
            must("12-hour times from the culture's short time", delegate
            {
                CultureInfo us = new CultureInfo("en-US", false), gb = new CultureInfo("en-GB", false), ca = new CultureInfo("fr-CA", false);
                ca.DateTimeFormat.ShortTimePattern = "HH 'h' mm";
                if (!Hour12(us) || Hour12(gb) || Hour12(ca)) throw new Exception(Hour12(us) + " " + Hour12(gb) + " " + Hour12(ca));
            });

            // the window's size and place, on made-up screens
            total += 4;
            must("the first window inside the work area (1080p at 150 % and 200 %, 1366x768, 4K, a screen left of the main one)", delegate
            {
                Rectangle[] areas = { new Rectangle(0, 0, 1920, 1008), new Rectangle(0, 0, 1920, 1032), new Rectangle(0, 0, 1366, 728),
                                      new Rectangle(0, 0, 3840, 2088), new Rectangle(-1920, 0, 1920, 1040) };
                float[] scales = { 1.5f, 2f, 1f, 2f, 1f };
                for (int i = 0; i < areas.Length; i++)
                {
                    Rectangle b = FirstBounds(scales[i], areas[i]);
                    Size min = MinFor(scales[i], areas[i]);
                    if (!areas[i].Contains(b) || b.Width < min.Width || b.Height < min.Height)
                        throw new Exception(b + " at " + scales[i].ToString(CultureInfo.InvariantCulture) + " on " + areas[i] + ", least " + min);
                }
            });
            must("saved bounds fitted to the screen they land on", delegate
            {
                Size min = new Size(1024, 700);
                Rectangle area = new Rectangle(0, 0, 1920, 1040), left = new Rectangle(-1920, 0, 1920, 1080);
                Rectangle[][] cases = {
                    new[] { new Rectangle(100, 60, 2300, 1300), area, new Rectangle(0, 0, 1920, 1040) },     // (from a larger monitor)
                    new[] { new Rectangle(-7, 0, 1200, 900), area, new Rectangle(0, 0, 1200, 900) },          // (snapped to the left)
                    new[] { new Rectangle(1500, 500, 1100, 800), area, new Rectangle(820, 240, 1100, 800) },
                    new[] { new Rectangle(10, 10, 800, 500), area, new Rectangle(10, 10, 1024, 700) },
                    new[] { new Rectangle(-1900, 900, 1280, 800), left, new Rectangle(-1900, 280, 1280, 800) } };
                foreach (Rectangle[] c in cases)
                {
                    Rectangle got = Fit(c[0], min, c[1]);
                    if (got != c[2]) throw new Exception(c[0] + " on " + c[1] + " gave " + got);
                }
            });
            must("saved bounds read the same in every culture (a minus sign that is not '-')", delegate
            {
                CultureInfo was = Thread.CurrentThread.CurrentCulture;
                try
                {
                    CultureInfo odd = (CultureInfo)CultureInfo.InvariantCulture.Clone();
                    odd.NumberFormat.NegativeSign = "\u2212";
                    Thread.CurrentThread.CurrentCulture = odd;
                    Rectangle r;
                    bool max;
                    if (!SavedBounds("-7,-1080,1500,900,1", out r, out max) || r != new Rectangle(-7, -1080, 1500, 900) || !max) throw new Exception("read as " + r + ", maximized " + max);
                    if (SavedBounds("1,2,0,5,0", out r, out max) || SavedBounds("x", out r, out max) || SavedBounds(null, out r, out max)) throw new Exception("nonsense taken");
                }
                finally { Thread.CurrentThread.CurrentCulture = was; }
            });
            must("the least size follows the monitor's scale", delegate
            {
                if (MinFor(1f, new Rectangle(0, 0, 1920, 1032)) != new Size(1024, 700) || MinFor(2f, new Rectangle(0, 0, 1920, 1032)) != new Size(1920, 1032) ||
                    MinFor(1.5f, new Rectangle(0, 0, 2560, 1400)) != new Size(1536, 1050)) throw new Exception("sizes");
            });

            // the end of a game while the window is closed; a cache_dir written by hand
            total += 2;
            must("after a crash, a failed start or an end not known, the window comes back", delegate
            {
                if (!QuitsAfter("closed") || !QuitsAfter("stopped") || QuitsAfter("crashed") || QuitsAfter("failed") || QuitsAfter("unknown")) throw new Exception("wrong end");
            });
            must("a cache_dir that is not a folder's path gives larp's default", delegate
            {
                if (CacheDirOf("D:\temp") != Places.DefaultCache || CacheDirOf("cache") != Places.DefaultCache || CacheDirOf("") != Places.DefaultCache ||
                    CacheDirOf("D:\\a\"b") != Places.DefaultCache || CacheDirOf(@"D:\games\cache") != @"D:\games\cache") throw new Exception("not the default");
            });
            total += 2;
            must("an exception in plain words, never .NET's (which may be in another language)", delegate
            {
                if (Plain(new UnauthorizedAccessException("Zugriff verweigert")).Contains("Zugriff") || Plain(new IOException("voll", unchecked((int)0x80070070))) != "the drive is full.")
                    throw new Exception("words");
            });
            must("Play's failure in plain words, without .NET's text or the player's folders", delegate
            {
                string said = PlayFailed(new UnauthorizedAccessException(@"Access to the path 'C:\Users\jnovak\AppData\Local\larpslop\logs\x.log' is denied."));
                if (said != "the game could not be started: Windows didn’t allow it." || said.Contains("jnovak")) throw new Exception(said);
            });
            // Settings, Game, Text size: kept, read back and on the page before its first frame (a store in memory,
            // never saved)
            total += 1;
            must("Text size: kept, read back and put on the page before its first frame", delegate
            {
                Store st = new Store();
                if (TextSizeOf(st) != "100") throw new Exception("default " + TextSizeOf(st));
                SetTextSize(st, "130");
                if (TextSizeOf(st) != "130" || st.Text("text_size", "") != "130") throw new Exception("130 not kept");
                SetTextSize(st, 115);
                if (TextSizeOf(st) != "115") throw new Exception("115 (a number) not kept");
                SetTextSize(st, "100");
                if (st.Raw("text_size") != null || TextSizeOf(st) != "100") throw new Exception("100 kept as a value");
                SetTextSize(st, "130");
                SetTextSize(st, "200");
                if (st.Raw("text_size") != null) throw new Exception("200 kept");
                SetTextSize(st, null);
                if (st.Raw("text_size") != null) throw new Exception("null kept");
                st.Set("text_size", "abc");                    // (written by hand)
                if (TextSizeOf(st) != "100") throw new Exception("abc read as " + TextSizeOf(st));
                const string page = "<!doctype html>\n<html lang=\"en\">\n<head>";
                if (WithTextSize(page, "130") != "<!doctype html>\n<html lang=\"en\" data-text-size=\"130\">\n<head>") throw new Exception("not on <html>");
                if (WithTextSize(page, "100") != page || WithTextSize(page, "abc") != page || WithTextSize("<html>", "130") != "<html>") throw new Exception("page changed");
            });

            // old logs, a folder for the caches and Clear, in a fresh %TEMP% folder (links in it removed as links)
            string root = Path.Combine(Path.GetTempPath(), "larpslop-host-test-" + Guid.NewGuid().ToString("N"));
            Action<string, int> put = delegate (string file, int bytes) { Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file, new byte[bytes]); };
            try
            {
                total += 8;
                must("an old log that can't be deleted (read-only) doesn't stop Play", delegate
                {
                    string logs = Path.Combine(root, "logs");
                    for (int i = 0; i <= Sessions.Kept; i++) put(Path.Combine(logs, Sessions.Prefix + "20260101-0000" + i.ToString("00", CultureInfo.InvariantCulture) + ".log"), 10);
                    string oldest = Path.Combine(logs, Sessions.Prefix + "20260101-000000.log"), next = Path.Combine(logs, Sessions.Prefix + "20260101-000001.log");
                    File.SetAttributes(oldest, FileAttributes.ReadOnly);
                    DropOldLogs(logs);
                    int left = Directory.GetFiles(logs).Length;
                    if (!File.Exists(oldest) || File.Exists(next) || left != Sessions.Kept) throw new Exception(left + " left");
                });
                must("Change folder refuses a drive, Windows, the user folder, LARPSLOP's and the game's folders, and other files", delegate
                {
                    string game = Path.Combine(root, "game");
                    Directory.CreateDirectory(game);
                    put(Path.Combine(root, @"full\notes.txt"), 5);
                    put(Path.Combine(root, @"fake\shaders"), 5);                      // (a file named as a part)
                    Directory.CreateDirectory(Path.Combine(root, @"another\Other"));
                    string[][] cases = {
                        new[] { Path.GetPathRoot(root), "root" }, new[] { Environment.GetFolderPath(Environment.SpecialFolder.Windows), "system" },
                        new[] { Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "cache"), "system" },
                        new[] { Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), "system" },
                        new[] { Path.Combine(game, "cache"), "own" }, new[] { root, "own" },
                        new[] { Path.Combine(root, "full"), "other" }, new[] { Path.Combine(root, "fake"), "other" }, new[] { Path.Combine(root, "another"), "other" } };
                    foreach (string[] c in cases)
                    {
                        string got = CacheFolderProblem(c[0], new[] { game });
                        if (got != c[1]) throw new Exception(c[0] + ": " + (got ?? "taken"));
                    }
                });
                must("Change folder takes an empty folder, one not made yet, and larp's own caches", delegate
                {
                    string empty = Path.Combine(root, "empty"), larp = Path.Combine(root, "larp");
                    Directory.CreateDirectory(empty);
                    put(Path.Combine(larp, @"Shaders\s.bin"), 5);
                    put(Path.Combine(larp, @"pipelines\p.bin"), 5);
                    put(Path.Combine(larp, @"images\i.dll"), 5);
                    put(Path.Combine(larp, "desktop.ini"), 5);
                    foreach (string f in new[] { empty, Path.Combine(root, @"new\cache"), larp })
                    {
                        string got = CacheFolderProblem(f, new[] { Path.Combine(root, "game") });
                        if (got != null) throw new Exception(f + ": " + got);
                    }
                });
                must("Clear deletes its part and nothing else", delegate
                {
                    string c = Path.Combine(root, "clear");
                    put(Path.Combine(c, @"shaders\a\s.bin"), 5);
                    put(Path.Combine(c, @"pipelines\p.bin"), 5);
                    string detail, error = ClearPart(c, "shaders", false, null, out detail);
                    if (error != null) throw new Exception(error + " (" + detail + ")");
                    if (Directory.Exists(Path.Combine(c, "shaders")) || !File.Exists(Path.Combine(c, @"pipelines\p.bin"))) throw new Exception("the wrong files");
                    if (ClearPart(c, "dstorage", false, null, out detail) != null) throw new Exception("a part not there");
                });
                must("Clear leaves a folder with other files; the default folder is cleared", delegate
                {
                    string c = Path.Combine(root, "mixed");
                    put(Path.Combine(c, @"shaders\s.bin"), 5);
                    put(Path.Combine(c, "mine.txt"), 5);
                    string detail;
                    if (ClearPart(c, "shaders", false, null, out detail) == null || !File.Exists(Path.Combine(c, @"shaders\s.bin"))) throw new Exception("cleared");
                    if (ClearPart(c, "shaders", true, null, out detail) != null || Directory.Exists(Path.Combine(c, "shaders")) || !File.Exists(Path.Combine(c, "mine.txt")))
                        throw new Exception("the default not cleared as asked");
                });
                must("Clear leaves a part that is a link, and where it leads", delegate
                {
                    string c = Path.Combine(root, "linked"), elsewhere = Path.Combine(root, "elsewhere");
                    put(Path.Combine(elsewhere, "big.bin"), 5);
                    put(Path.Combine(c, @"pipelines\p.bin"), 5);
                    if (!TestJunction(Path.Combine(c, "shaders"), elsewhere)) return;      // (no junction could be made here: nothing to test)
                    string detail;
                    if (ClearPart(c, "shaders", false, null, out detail) == null) throw new Exception("cleared through the link");
                    if (!Directory.Exists(Path.Combine(c, "shaders")) || !File.Exists(Path.Combine(elsewhere, "big.bin"))) throw new Exception("the link or its files went");
                });
                must("Clear deletes in a cache folder inside LARPSLOP's or the game's folder (0.7.2 took one), never in one that is or holds them", delegate
                {
                    string game = Path.Combine(root, "game-clear"), c = Path.Combine(game, "cache"), holder = Path.Combine(root, "holder");
                    put(Path.Combine(game, "game.exe"), 5);
                    put(Path.Combine(c, @"shaders\s.bin"), 5);
                    put(Path.Combine(c, @"pipelines\p.bin"), 5);
                    string[] avoid = { game };
                    string detail, error = ClearPart(c, "shaders", false, avoid, out detail);
                    if (error != null) throw new Exception(error + " (" + detail + ")");
                    if (Directory.Exists(Path.Combine(c, "shaders")) || !File.Exists(Path.Combine(c, @"pipelines\p.bin")) || !File.Exists(Path.Combine(game, "game.exe")))
                        throw new Exception("the wrong files");
                    if (CacheFolderProblem(c, avoid) != "own") throw new Exception("Change folder takes it for a new folder");
                    put(Path.Combine(game, @"shaders\g.bin"), 5);
                    if (ClearPart(game, "shaders", false, avoid, out detail) == null || detail != "own" || !File.Exists(Path.Combine(game, @"shaders\g.bin")))
                        throw new Exception("the game's folder cleared");
                    put(Path.Combine(holder, @"shaders\h.bin"), 5);
                    Directory.CreateDirectory(Path.Combine(holder, "game"));
                    if (ClearPart(holder, "shaders", false, new[] { Path.Combine(holder, "game") }, out detail) == null || detail != "own" ||
                        !File.Exists(Path.Combine(holder, @"shaders\h.bin"))) throw new Exception("a folder that holds the game's cleared");
                });
                must("an export stopped keeps the file that was there and leaves nothing beside it; one that ends takes its place", delegate
                {
                    string dir = Path.Combine(root, "export"), target = Path.Combine(dir, "report.zip");
                    Directory.CreateDirectory(dir);
                    File.WriteAllText(target, "old");
                    Func<string> files = delegate
                    {
                        string[] names = Array.ConvertAll<string, string>(Directory.GetFiles(dir), Path.GetFileName);
                        Array.Sort(names, StringComparer.Ordinal);
                        return string.Join(",", names);
                    };
                    // (stopped while it writes: its file is deleted once written)
                    Stoppable mid = new Stoppable();
                    Exception e = ExportTo(mid, target, delegate (string part) { File.WriteAllText(part, "new"); if (!mid.Stop()) throw new Exception("not stoppable"); });
                    if (e != null || File.ReadAllText(target) != "old" || files() != "report.zip") throw new Exception("stopped: " + (e != null ? e.Message : files()));
                    Stoppable on = new Stoppable();
                    e = ExportTo(on, target, delegate (string part) { File.WriteAllText(part, "new"); });
                    if (e != null || File.ReadAllText(target) != "new" || files() != "report.zip") throw new Exception("ended: " + (e != null ? e.Message : files()));
                    if (on.Stop()) throw new Exception("an export that ended was stopped");
                    // (a failed one, with a file of the player's in the way of its name: both kept)
                    File.WriteAllText(target + ".part", "mine");
                    e = ExportTo(new Stoppable(), target, delegate (string part) { File.WriteAllText(part, "half"); throw new IOException("the disk is full"); });
                    if (e == null || File.ReadAllText(target) != "new" || File.ReadAllText(target + ".part") != "mine" || files() != "report.zip,report.zip.part")
                        throw new Exception("failed: " + files());
                });

                total += 6;
                must("old logs go by when they were written, as the list orders them, not by name", delegate
                {
                    string logs = Path.Combine(root, "logs-order");
                    for (int i = 0; i < Sessions.Kept; i++) put(Path.Combine(logs, Sessions.Prefix + "20260301-0000" + i.ToString("00", CultureInfo.InvariantCulture) + ".log"), 10);
                    string odd = Path.Combine(logs, Sessions.Prefix + "20991231-235959.log");       // (named newest, written long ago)
                    put(odd, 10);
                    File.SetLastWriteTimeUtc(odd, new DateTime(2020, 1, 1, 0, 0, 0, DateTimeKind.Utc));
                    DropOldLogs(logs);
                    int left = Directory.GetFiles(logs).Length;
                    if (File.Exists(odd) || left != Sessions.Kept - 1) throw new Exception(left + " left, the oldest written " + (File.Exists(odd) ? "kept" : "gone"));
                });
                must("pipelines kept: in the folder larp uses, not while half made; Clear refuses a folder kept elsewhere", delegate
                {
                    string c = Path.Combine(root, "kept"), own = Path.Combine(c, "pipelines"), other = Path.Combine(root, "kept-elsewhere");
                    put(Path.Combine(other, "p.bin"), 5);
                    if (Kept(own, c, "") || !Kept(other, c, "") || Kept(other, c, c)) throw new Exception("kept read wrong");
                    if (PipelinesKeptElsewhere(own, c) != null || PipelinesKeptElsewhere(own + "\\", c) != null) throw new Exception("its own folder refused");
                    string words = PipelinesKeptElsewhere(other, c);
                    if (words == null || !words.Contains(Places.Short(other)) || !words.StartsWith("Nothing was deleted")) throw new Exception("words: " + words);
                });
                must("old caches offered for deleting only where Clear may delete, never when one folder holds the other", delegate
                {
                    string old = Path.Combine(root, "old-cache"), now = Path.Combine(root, "new-cache"), mixed = Path.Combine(root, "old-mixed");
                    put(Path.Combine(old, @"shaders\s.bin"), 5);
                    put(Path.Combine(mixed, @"shaders\s.bin"), 5);
                    put(Path.Combine(mixed, "notes.txt"), 5);
                    string[] avoid = { Path.Combine(root, "game") };
                    string pipes = Path.Combine(now, "pipelines");
                    if (!OldCachesDeletable(old, now, pipes, false, avoid)) throw new Exception("a folder of larp's caches not offered");
                    if (OldCachesDeletable(old, Path.Combine(old, "inner"), Path.Combine(old, @"inner\pipelines"), false, avoid)) throw new Exception("the new folder is inside the old");
                    if (OldCachesDeletable(Path.Combine(now, "inner"), now, pipes, false, avoid)) throw new Exception("the old folder is inside the new");
                    if (OldCachesDeletable(old, now, Path.Combine(old, "pipelines"), false, avoid)) throw new Exception("larp's pipelines are kept in the old folder");
                    if (OldCachesDeletable(mixed, now, pipes, false, avoid)) throw new Exception("a folder with other files");
                    if (!OldCachesDeletable(mixed, now, pipes, true, avoid)) throw new Exception("larp's default folder");
                    if (OldCachesDeletable(Path.Combine(root, "game"), now, pipes, false, avoid)) throw new Exception("the game's folder");
                    // (a cache folder inside the game's folder, as 0.7.2's Change folder took one: only larp's caches in it)
                    put(Path.Combine(root, @"game\cache\shaders\s.bin"), 5);
                    if (!OldCachesDeletable(Path.Combine(root, @"game\cache"), now, pipes, false, avoid)) throw new Exception("a cache folder inside the game's folder not offered");
                });
                must("one name for each cache, the same everywhere, never a folder's name", delegate
                {
                    foreach (string part in CacheMove.Parts)
                    {
                        string name = CacheName(part);
                        if (name == "caches" || name.Contains(part) || !name.EndsWith(" cache")) throw new Exception(part + ": " + name);
                    }
                    if (CacheName("dstorage") != "stream cache" || CacheName("images") != "program cache" || CacheName("old") != "old caches") throw new Exception("names");
                });
                must("Clear's words name the cache, never its folder", delegate
                {
                    // (a read-only file the delete can't take: the refusal names the part)
                    string c = Path.Combine(root, "named"), file = Path.Combine(c, @"dstorage\d.bin");
                    put(file, 5);
                    File.SetAttributes(file, FileAttributes.ReadOnly);
                    string detail;
                    string got = ClearPart(c, "dstorage", true, null, out detail);
                    if (got == null || got.Contains("dstorage") || !got.Contains("stream cache")) throw new Exception("words: " + got);
                });
                must("a ZIP's saves left unpacked by a look the window closed on go at the next start; an import's copy stays", delegate
                {
                    if (Program.TestHome == null || Places.Home != Program.TestHome) throw new Exception("self-test not isolated");
                    string left = Path.Combine(SaveImport.Staging, @"zip\SARC0001~0000000000000001\v1\0"), copy = Path.Combine(SaveImport.Staging, @"copy\SARC0002~0000000000000002\v1\0");
                    put(left, 5);
                    put(copy, 5);
                    lock (ZipLeftGate) zipLeftDone = false;
                    DropZipLeft();
                    bool gone = !Directory.Exists(Path.Combine(SaveImport.Staging, "zip")), kept = File.Exists(copy);
                    Delete(SaveImport.Staging);
                    if (!gone || !kept) throw new Exception("left " + (gone ? "gone" : "kept") + ", copy " + (kept ? "kept" : "gone"));
                });
            }
            finally { try { TestScrub(root); } catch (Exception) { } }
            return passed;
        }

        // A junction for the tests (cmd's mklink /J); false when none could be made.
        static bool TestJunction(string link, string target)
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(link));
                ProcessStartInfo i = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "cmd.exe"), "/c mklink /J \"" + link + "\" \"" + target + "\"");
                i.UseShellExecute = false; i.CreateNoWindow = true; i.RedirectStandardOutput = true; i.RedirectStandardError = true;
                using (Process p = Process.Start(i))
                {
                    p.StandardOutput.ReadToEnd(); p.StandardError.ReadToEnd();
                    if (!p.WaitForExit(10000)) return false;
                }
                return Directory.Exists(link) && (new DirectoryInfo(link).Attributes & FileAttributes.ReparsePoint) != 0;
            }
            catch (Exception) { return false; }
        }

        // The tests' folder deleted: links in it removed as links (never followed), read-only files too.
        static void TestScrub(string dir)
        {
            DirectoryInfo d = new DirectoryInfo(dir);
            if (!d.Exists) return;
            foreach (FileSystemInfo f in d.GetFileSystemInfos())
            {
                if ((f.Attributes & FileAttributes.ReparsePoint) != 0 && (f.Attributes & FileAttributes.Directory) != 0) { Directory.Delete(f.FullName, false); continue; }
                if ((f.Attributes & FileAttributes.Directory) != 0) { TestScrub(f.FullName); continue; }
                f.Attributes = FileAttributes.Normal;
                f.Delete();
            }
            d.Delete(false);
        }

        string Set(string key, object value)
        {
            switch (key)
            {
                case "perfPanel": store.Set("perf_panel", value is bool && (bool)value); break;
                case "autoBackups":
                    string retention = Convert.ToString(value, CultureInfo.InvariantCulture);
                    if (retention != "0" && retention != "3" && retention != "5" && retention != "10") return "Invalid backup count.";
                    store.Set("auto_backups", retention);
                    break;
                // (Switches.Toggles: NAME=1 in the run while on)
                case "skipIntro": store.Set("skip_intro", value is bool && (bool)value); break;
                case "stretch": store.Set("stretch", value is bool && (bool)value); break;
                case "keepGameTaa": store.Set("keep_game_taa", value is bool && (bool)value); break;
                case "dred": store.Set("dred", value is bool && (bool)value); break;
                case "noTearing": store.Set("no_tearing", value is bool && (bool)value); break;
                case "borderless": store.Set("borderless", value is bool && (bool)value); break;
                case "skipWhileCompiling": store.Set("skip_while_compiling", value is bool && (bool)value); break;
                case "minimizeOnPlay": store.Set("minimize_on_play", value is bool && (bool)value); break;
                case "textSize": SetTextSize(store, value); break;
                // Settings, Advanced, Troubleshooting (Switches.ForRun)
                case "compatibilityMode": store.Set("compatibility_mode", value is bool && (bool)value); break;
                case "rx7900XtTuning":
                    if (Catalog.Find(Switches.XtTuning) == null) return "This larp.exe doesn’t have RX 7900 XT optimizations.";
                    store.Set("rx_7900_xt_tuning", value is bool && (bool)value);
                    break;
                case "speedUps":
                    if (!Switches.HasSpeedUps()) return "This larp.exe doesn’t have Speed-ups.";
                    store.Set("speed_ups", value is bool && (bool)value);
                    break;
                case "audioLock": store.Set("audio_lock", value is bool && (bool)value); break;
                case "dspConvolveOff": store.Set("dsp_convolve_off", value is bool && (bool)value); break;
                case "agilitySystem": store.Set("agility_system", value is bool && (bool)value); break;
                case "dspGain":
                    string g = Convert.ToString(value, CultureInfo.InvariantCulture);
                    store.Set("dsp_gain", Array.IndexOf(Switches.DspGains, g) >= 0 ? g : null);
                    break;
                case "fsrVersion":
                    // (one of the versions; Automatic, or anything else, is kept as none picked)
                    string fv = Convert.ToString(value, CultureInfo.InvariantCulture);
                    store.Set("fsr_version", Array.IndexOf(Switches.FsrVersions, fv) >= 0 && fv != "auto" ? fv : null);
                    break;
                case "dstorageGb":
                    // (one of the limits; the default one, or anything else, is kept as none picked)
                    string gb = Convert.ToString(value, CultureInfo.InvariantCulture);
                    store.Set("dstorage_gb", Array.IndexOf(Switches.DstorageCaps, gb) >= 0 && gb != Switches.DstorageDefault ? gb : null);
                    break;
                case "resolution":
                    // (one of the sizes larp takes, an ultrawide one only while Native ultrawide is on; anything else is
                    // the title's own)
                    string size = Convert.ToString(value, CultureInfo.InvariantCulture);
                    bool takes = Array.IndexOf(Switches.Resolutions, size) >= 0 ||
                                 (Array.IndexOf(Switches.UltrawideResolutions, size) >= 0 && store.Flag("native_ultrawide", false));
                    store.Set("resolution", takes ? size : null);
                    break;
                case "nativeUltrawide":
                    // (Switches.NativeUltrawide; turned off, an ultrawide size picked goes back to the title's own)
                    bool uw = value is bool && (bool)value;
                    store.Set("native_ultrawide", uw);
                    if (!uw && Array.IndexOf(Switches.UltrawideResolutions, store.Text("resolution", "")) >= 0) store.Set("resolution", null);
                    break;
                case "console":
                    // (the Series S, or nothing: the Series X)
                    if (Convert.ToString(value, CultureInfo.InvariantCulture) == Switches.SeriesS && SeriesSBlocked() != null)
                    { Push(); return "Choose a supported upscaler before switching to Series S."; }
                    store.Set("console", Convert.ToString(value, CultureInfo.InvariantCulture) == Switches.SeriesS ? Switches.SeriesS : null);
                    break;
                case "frameRate":
                    // (one of the title's caps; the default one, or anything else, is kept as none picked)
                    string rate = Convert.ToString(value, CultureInfo.InvariantCulture);
                    store.Set("frame_rate", Array.IndexOf(Switches.FrameRates, rate) >= 0 && rate != Switches.FrameRateDefault ? rate : null);
                    break;
                case "compileThreads":
                    // (the most, the memory's, or nothing: larp's own count)
                    string pick = Convert.ToString(value, CultureInfo.InvariantCulture);
                    store.Set("compile_threads", pick == Switches.CompileMax || pick == Switches.CompileMemory ? pick : null);
                    break;
                case "extra": store.Set("extra", (Convert.ToString(value) ?? "").Replace("\r", "")); break;
                case "autoUpdate":
                    store.Set("auto_update", value is bool && (bool)value);
                    store.Save();
                    Push();
                    if (store.LastError == null) updater.AutoChanged();
                    return store.LastError;
                case "lastTab":
                    // (remembered for the next start of the launcher; the page needs no new state for it)
                    string t = Convert.ToString(value);
                    if (t == "play" || t == "settings" || t == "log") { store.Set("last_tab", t); store.Save(); }
                    return store.LastError;
                // the keyboard and the mouse: kept in the game's settings file, not the launcher's store
                case "control":
                    Dictionary<string, object> c = value as Dictionary<string, object>;
                    if (c == null || GameControls.Checked(Str(c, "name"), Str(c, "value")) == null) return "Unsupported setting.";
                    if (gameRun != null) { Push(); return "Close the game first."; }
                    SetControl(Str(c, "name"), Str(c, "value"));
                    return controlsError == null ? null : "Couldn’t save the change. " + Str(controlsError, "detail");
                case "keysDefault":
                    // (the layout's keys, those that say anything but `default`)
                    string layout = Convert.ToString(value, CultureInfo.InvariantCulture);
                    if (gameRun != null || (layout != "pc" && layout != "pad")) return "The keys couldn’t be reset.";
                    ResetKeys(layout);
                    return controlsError == null ? null : "Couldn’t reset the keys. " + Str(controlsError, "detail");
                default: return "Unsupported setting.";
            }
            store.Save();
            Push();
            return store.LastError;
        }

        void PickGame()
        {
            string folder = Shell.PickFolder(Handle, "Choose the folder of your copy of the game", "Choose this folder", game != null ? game.Dir : null);
            if (folder == null) return;
            string exe = GameInfo.FindExe(folder);
            if (exe == null) { setupError = "The game's executable is not in that folder or the two levels under it."; Push(); return; }
            setupError = null;
            store.Set("exe", exe);
            if (!store.Save()) { setupError = store.LastError; Push(); return; }
            game = GameInfo.Read(exe);
            offered = false;
            Push();
            PcRecheck();      // (the "game" row is this copy's)
        }

        void PickProfile()
        {
            if (Program.PrivateTest || selftest != null || Program.CopyAfterClose != null) return;
            try
            {
                string blocked = CacheChangeBlocked(true);
                if (blocked != null) { MessageBox.Show(this, blocked, "LARPSLOP"); return; }
                string install = AppDomain.CurrentDomain.BaseDirectory;
                string parent = Shell.PickFolder(Handle, "Choose where to create LARPSLOP Profile", "Choose this folder", install);
                if (parent == null) return;
                string cache = CacheDir(), folder = game == null ? null : game.Dir;
                string to = ProfileLocation.Destination(Places.Home, parent, cache, install, folder);
                string note = "Close the launcher and copy your settings, saves, backups and logs to\n\n" + to +
                    "\n\nWebView will create fresh browser data there. Your shader and pipeline caches stay where they are." +
                    "\n\nWait for verification before reopening. The original stays at " + Places.Home +
                    " as a backup and still takes space. Check your saves before removing that backup. Continue?";
                if (MessageBox.Show(this, note, "LARPSLOP", MessageBoxButtons.YesNo, MessageBoxIcon.Question,
                    MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
                blocked = CacheChangeBlocked(true);
                if (blocked != null) { MessageBox.Show(this, blocked, "LARPSLOP"); return; }
                if (!store.Save()) { MessageBox.Show(this, store.LastError, "LARPSLOP"); return; }
                Program.CopyAfterClose = delegate
                {
                    if (store.LastError != null) throw new IOException(store.LastError);
                    if (!SameDir(cache, CacheDir())) throw new IOException("The cache location changed. Select the destination again.");
                    ProfileLocation.Copy(Places.LocalAppData, Places.Home, parent, cache, install, folder);
                };
                Close();
                if (!IsDisposed) Program.CopyAfterClose = null;
            }
            catch (Exception error)
            {
                Program.CopyAfterClose = null;
                MessageBox.Show(this, error.Message, "LARPSLOP", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            }
        }

        void PickCache()
        {
            string blocked = CacheChangeBlocked();
            if (blocked != null) { cacheError = blocked; LauncherLog.Write("cache folder: not changed, " + blocked); Push(); return; }
            string folder = Shell.PickFolder(Handle, "Choose an empty folder for the caches", "Use this folder", CacheDir());
            if (folder == null) return;
            blocked = CacheChangeBlocked();          // (the game may have started while the picker was open)
            if (blocked != null) { cacheError = blocked; Push(); return; }
            // larp writes nothing inside its own source tree (Places.LarpTree)
            string tree = Places.LarpTree(folder);
            if (tree != null)
            {
                cacheError = "Caches can’t go inside a LARPSLOP source folder (" + Places.Short(tree) + "). Choose a folder outside it.";
                Push();
                return;
            }
            bool isDefault = string.Equals(Path.GetFullPath(folder).TrimEnd('\\'), Places.DefaultCache.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase);
            // Clear deletes <folder>\shaders and the like by name: only a folder of their own (empty, or larp's caches
            // already) is taken, never a drive, a system folder or LARPSLOP's and the game's own
            string problem = isDefault ? null : CacheFolderProblem(folder, MoveAvoid(folder));
            if (problem != null)
            {
                cacheError = PickWords(problem);
                LauncherLog.Write("cache folder: not changed to " + Places.Short(folder) + ", " + problem);
                Push();
                return;
            }
            UseCache(isDefault ? null : folder);
        }

        // ---------------------------------------------------------------- a folder for the caches (tested)

        // What larp makes in its cache folder (apps\larp\src\run.rs, cache_subdir: CacheMove.Parts and the title's
        // images), and the files Explorer may leave in any folder.
        static readonly string[] LarpCacheDirs = { "pipelines", "shaders", "dstorage", "images" };
        static readonly string[] ExplorerFiles = { "desktop.ini", "Thumbs.db" };

        // Why `folder` can't hold the caches, or null. "root": a whole drive. "system": Windows or Program Files, or the
        // user's own folder or one that holds it. "own": in or around one of `avoid` (MoveAvoid: LARPSLOP's and the
        // game's folders). "other": it holds anything but larp's caches. "unreadable". Reads only; links are judged
        // where they lead (CacheMove.Real).
        static string CacheFolderProblem(string folder, string[] avoid) { return CacheFolderProblem(folder, avoid, true); }

        // `inside` false: a folder inside one of `avoid` is not "own", only one that is or holds one. Clear and the old
        // caches' offer judge so a folder already in use (0.7.2's Change folder took D:\LARPSLOP\cache): they delete
        // only larp's parts by name, and "other" still refuses a folder that holds anything else.
        static string CacheFolderProblem(string folder, string[] avoid, bool inside)
        {
            string full, real;
            try
            {
                full = Path.GetFullPath(folder);
                string root = Path.GetPathRoot(full) ?? "";
                if (string.Equals(full.TrimEnd('\\'), root.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase)) return "root";
                full = full.TrimEnd('\\');
                real = CacheMove.Real(full);
            }
            catch (Exception) { return "unreadable"; }
            foreach (string s in new string[] { Environment.GetFolderPath(Environment.SpecialFolder.Windows), Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                                                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), Environment.GetEnvironmentVariable("ProgramW6432") })
                if (!string.IsNullOrEmpty(s) && Near(real, s, false)) return "system";
            string profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            if (!string.IsNullOrEmpty(profile) && Near(profile, real, false)) return "system";      // (the profile, or C:\Users)
            if (avoid != null) foreach (string a in avoid) if (!string.IsNullOrEmpty(a) && (inside ? Near(real, a, true) : Near(a, real, false))) return "own";
            try
            {
                DirectoryInfo d = new DirectoryInfo(full);
                if (!d.Exists) return null;
                foreach (FileSystemInfo f in d.EnumerateFileSystemInfos())
                {
                    bool dir = (f.Attributes & FileAttributes.Directory) != 0;
                    if (!Named(f.Name, dir ? LarpCacheDirs : ExplorerFiles)) return "other";
                }
            }
            catch (Exception) { return "unreadable"; }
            return null;
        }

        // `inner` is `outer` or inside it (both as their links lead); `around`: or the other way round.
        static bool Near(string inner, string outer, bool around)
        {
            string ri, ro;
            try { ri = CacheMove.Real(inner); ro = CacheMove.Real(outer); } catch (Exception) { return false; }
            return CacheMove.Within(ri, ro) || (around && CacheMove.Within(ro, ri));
        }

        static bool Named(string name, string[] names)
        {
            foreach (string n in names) if (string.Equals(name, n, StringComparison.OrdinalIgnoreCase)) return true;
            return false;
        }

        // CacheFolderProblem in the words of Change folder's refusal.
        static string PickWords(string problem)
        {
            switch (problem)
            {
                case "root": return "Choose a folder, not the whole drive. Make a new folder for the caches.";
                case "system": return "That is a Windows or Program Files folder, or your user folder. Make a new folder for the caches.";
                case "own": return "That folder is LARPSLOP’s or the game’s own. Choose another.";
                case "other": return "That folder already holds other files. Choose an empty folder, or make a new one.";
                default: return "That folder can’t be read. Choose another.";
            }
        }

        // CacheFolderProblem (`inside` false) in the words of Clear's refusal (a cache folder picked before Change folder
        // checked it).
        static string ClearWords(string problem, string cacheAt)
        {
            string at = Places.Short(cacheAt);
            string why = problem == "root" ? "is a whole drive" : problem == "system" ? "is a Windows or Program Files folder, or your user folder" :
                         problem == "own" ? "is LARPSLOP’s or the game’s folder, or holds one of them" : problem == "other" ? "holds other files too" : null;
            if (why == null) return "Nothing was deleted: the cache folder (" + at + ") can’t be read.";
            return "Nothing was deleted: the cache folder (" + at + ") " + why + ". Give the caches a folder of their own with Move or Change folder.";
        }

        // Clear's work, off the window's thread: <cache>\<what> deleted when the cache folder is larp's (the default one,
        // or one CacheFolderProblem passes with `inside` false) and that part is a real folder. A part that is a link (a
        // junction to another drive) is left as it is, and so is where it leads: Clear never deletes through a link.
        // Null when done (or nothing there), else what to tell the player; `detail`: .NET's error, for the log.
        static string ClearPart(string cacheAt, string what, bool isDefault, string[] avoid, out string detail)
        {
            detail = null;
            string dir = Path.Combine(cacheAt, what), name = CacheName(what);
            try
            {
                DirectoryInfo d = new DirectoryInfo(dir);
                if (!d.Exists) return null;
                if (!isDefault)
                {
                    string problem = CacheFolderProblem(cacheAt, avoid, false);
                    if (problem != null) { detail = problem; return ClearWords(problem, cacheAt); }
                }
                if ((d.Attributes & FileAttributes.ReparsePoint) != 0)
                {
                    detail = "a link";
                    return "Nothing was deleted: the " + name + " folder is a link to " + Places.Short(CacheMove.Real(dir)) +
                           ", and LARPSLOP doesn’t delete through links. Delete the files there yourself.";
                }
                // (links inside it go as links: .NET doesn't follow them)
                Directory.Delete(dir, true);
                return null;
            }
            catch (Exception e)
            {
                detail = e.Message;
                return "Not all the " + name + " could be deleted. Is the game still running?";
            }
        }

        // The player's name for a part of the cache folder (CacheMove.Parts), the same on every row, confirm and status.
        static string CacheName(string what)
        {
            switch (what)
            {
                case "pipelines": return "pipeline cache";
                case "shaders": return "shader cache";
                case "dstorage": return "stream cache";
                case "images": return "program cache";
                case "old": return "old caches";
                default: return "caches";
            }
        }

        // A cache folder of the player's (null: larp's default): its sizes and the "disk" row are that folder's.
        void UseCache(string folder)
        {
            string blocked = CacheChangeBlocked();
            if (blocked != null) { cacheError = blocked; LauncherLog.Write("cache folder: not changed, " + blocked); Push(); return; }
            string old = CacheDir();
            store.Set("cache_dir", folder);
            // (a failed save leaves the setting as it was: Store.Save puts it back)
            if (!store.Save()) { cacheError = store.LastError; Push(); return; }
            cacheError = null;
            sizes = null;
            pipelinesKept = Kept(PipelinesDir(), CacheDir(), Partial());
            Push();
            PcRecheck();      // (the "disk" row is this folder's drive)
            MeasureCaches();
            OfferOldCaches(old);
        }

        // The caches left in the folder the player just left: measured off the window's thread, then named with their
        // size in an offer (oldCaches "offer"). They are deleted only from its yes (oldCachesDelete with the token),
        // and only where Clear may delete (OldCachesDeletable); else the offer just names the folder.
        void OfferOldCaches(string old)
        {
            string now = CacheDir(), pipes = PipelinesDir();
            oldCache = null;
            oldToken = null;
            if (SameDir(old, now)) return;
            bool isDefault = IsDefaultCache(old);
            string[] avoid = MoveAvoid(old);
            ThreadPool.QueueUserWorkItem(delegate
            {
                long bytes;
                bool canDelete;
                try { bytes = CacheMove.Measure(old).Total; canDelete = OldCachesDeletable(old, now, pipes, isDefault, avoid); }
                catch (Exception e) { LauncherLog.Write("old caches: not measured in " + Places.Short(old) + ": " + e.Message); return; }
                if (bytes <= 0) return;
                Ui(delegate
                {
                    if (!SameDir(now, CacheDir()) || cacheMoving) return;     // (changed again meanwhile)
                    oldCache = old;
                    oldToken = canDelete ? Guid.NewGuid().ToString("N") : null;
                    LauncherLog.Write("old caches: " + bytes + " bytes left in " + Places.Short(old) + (canDelete ? "; offered to delete them" : "; named only"));
                    PostPage("oldCaches", "state", "offer", "dir", Places.Short(old), "bytes", bytes, "token", oldToken ?? "", "canDelete", canDelete);
                });
            });
        }

        // The old cache folder's caches may be deleted: the folder is larp's default or one Clear may delete in
        // (CacheFolderProblem, `inside` false), neither folder is in the other, and larp's pipelines are not kept inside it.
        static bool OldCachesDeletable(string old, string now, string pipelines, bool isDefault, string[] avoid)
        {
            string ro, rn, rp;
            try { ro = CacheMove.Real(old); rn = CacheMove.Real(now); rp = CacheMove.Real(pipelines); } catch (Exception) { return false; }
            if (CacheMove.Within(ro, rn) || CacheMove.Within(rn, ro) || CacheMove.Within(rp, ro)) return false;
            return isDefault || CacheFolderProblem(old, avoid, false) == null;
        }

        // The offer's yes: larp's caches in the old folder deleted (CacheMove.DropCaches), off the window's thread.
        void OldCachesDelete(string token)
        {
            string old = oldCache;
            if (string.IsNullOrEmpty(token) || token != oldToken || old == null) { LauncherLog.Write("old caches: a delete was asked for an offer that is gone; nothing deleted"); return; }
            oldCache = null;
            oldToken = null;
            string blocked = CacheChangeBlocked();
            if (blocked != null)
            {
                PostPage("oldCaches", "state", "failed", "dir", Places.Short(old), "words", "Nothing was deleted. " + blocked + " The old caches are still in " + Places.Short(old) + ".");
                return;
            }
            string now = CacheDir(), pipes = PipelinesDir();
            bool isDefault = IsDefaultCache(old);
            string[] avoid = MoveAvoid(old);
            busy = Busy("clearing");
            busy["what"] = "old";
            Push();
            ThreadPool.QueueUserWorkItem(delegate
            {
                string error = null;
                try
                {
                    if (!OldCachesDeletable(old, now, pipes, isDefault, avoid)) error = "Nothing was deleted: that folder holds more than the caches now.";
                    else if (!CacheMove.DropCaches(old)) error = "Not all the old caches could be deleted. What is left in " + Places.Short(old) + " can be deleted by hand.";
                }
                catch (Exception e) { error = "The old caches couldn’t be deleted: " + Plain(e); LauncherLog.Write("old caches: " + e); }
                LauncherLog.Write(error == null ? "old caches: deleted in " + Places.Short(old) : "old caches: " + error);
                Ui(delegate
                {
                    busy = null;
                    if (error == null && SameDir(Partial(), old)) { store.Set("pipelines_partial", null); store.Save(); }
                    PostPage("oldCaches", "state", error == null ? "done" : "failed", "dir", Places.Short(old), "words", error ?? "");
                    Push();
                });
            });
        }

        void Open(string what)
        {
            if (what == "vcredist") { try { Process.Start(VcRedistUrl); } catch (Exception) { } return; }
            if (what == "github") { try { Process.Start(ProjectUrl); } catch (Exception) { } return; }
            // a release's page on GitHub (its notes): the address made by the updater, never one from the page
            if (what == "release" || what == "notes")
            {
                string page = updater.PageToOpen(what);
                if (page == null) return;
                LauncherLog.Write("update: opening " + page + " in the browser");
                try { Process.Start(page); } catch (Exception) { }
                return;
            }
            // the saves: the deepest of their folders there is (none made here: a saves folder that holds anything, even an
            // empty folder, keeps the first Play from placing the earlier launcher's saves)
            if (what == "saves") { OpenFolder(Deepest(SaveImport.Root, Places.Saves, Places.Data, Places.Home)); return; }
            if (what == "backups") { OpenFolder(Deepest(lastBackup, SaveImport.Backups, Places.Home)); return; }
            // (the old cache folder an offer named: opened only while it is there, never made)
            if (what == "oldCache") { if (oldCache != null && Directory.Exists(oldCache)) OpenFolder(oldCache); return; }
            string path = what == "cache" ? CacheDir() : what == "logs" ? Places.Logs : what == "export" ? lastExport : what == "saveZip" ? lastSaveZip : lastLog;
            if (string.IsNullOrEmpty(path)) return;
            try
            {
                if (File.Exists(path)) Process.Start("explorer.exe", "/select,\"" + path + "\"");
                else { Directory.CreateDirectory(path); Process.Start("explorer.exe", "\"" + path + "\""); }
            }
            catch (Exception) { }
        }

        // ---------------------------------------------------------------- "Check this PC"

        // The PC check off the window's thread (it makes a D3D12 device; the launcher's log says how long it took),
        // "checking" while it runs; "checkPc" (Check again or Refresh) asks for it. One at a time: asked again
        // meanwhile, the running one answers.
        void PcProbe()
        {
            if (pcProbing) return;
            pcProbing = true;
            Push();
            string cache = CacheDir(), exe = game != null ? game.Exe : null;
            ThreadPool.QueueUserWorkItem(delegate
            {
                Compat.Facts f = null;
                Stopwatch took = Stopwatch.StartNew();
                try { f = Compat.Probe(cache, exe); }
                catch (Exception e)
                {
                    // (Probe catches each part's failure; should it throw anyway, every row is unknown rather than
                    // the page waiting on "checking")
                    LauncherLog.Write("the PC check failed: " + e);
                    f = new Compat.Facts();
                    f.At = DateTime.UtcNow;
                }
                long ms = took.ElapsedMilliseconds;
                Ui(delegate
                {
                    pcProbing = false;
                    if (f != null)
                    {
                        pcFacts = f;
                        PcJudge();
                        LauncherLog.Write("system information: card " +
                                          (f.Gpu != null ? "\"" + f.Gpu.Name + "\"" : "none") + " of " + f.Adapters.Count + ", cpu " + f.CpuHow + ", " + ms + " ms");
                    }
                    Push();
                    // a setting it reads changed while it ran: again with the new one
                    if (pcAgain) { pcAgain = false; PcProbe(); }
                });
            });
        }

        // The game's copy or the cache folder changed: the PC check again (after the one that runs, if one does), so
        // its rows are not the old settings'. Not before the first check starts (it reads the settings then), and
        // never in the self-test (it makes D3D12 devices).
        void PcRecheck()
        {
            if (selftest != null || !pcStarted) return;
            if (pcProbing) { pcAgain = true; return; }
            PcProbe();
        }

        // The facts judged again (facts new, or what larp.exe lacks beside it learnt).
        void PcJudge()
        {
            if (pcFacts == null) return;
            pcCheck = Compat.ToJson(pcFacts, Compat.Judge(pcFacts, release != null, missing));
        }

        // Why a Series S cannot draw here (Switches.SeriesSBlocked), or null: the Extra switches, larp.exe's and the
        // game's folders, and the card the PC check found (an NVIDIA RTX card for DLSS; not known while the first check runs).
        string SeriesSBlocked(Store source = null)
        {
            Compat.Facts f = pcFacts;
            bool rtx = f != null && f.Gpu != null && Switches.Rtx(f.Gpu.Vendor, f.Gpu.Name);
            string saved;
            if (!controls.PictureValues.TryGetValue("upscaler", out saved)) saved = "default";
            return Switches.SeriesSBlocked((source ?? store).Text("extra", ""), Environment.GetEnvironmentVariable, File.Exists,
                                           release != null ? release.Root : null, game != null ? game.Dir : null, rtx, saved);
        }

        // The PC check's card's AMD generation (Switches.AmdGen), or null.
        string CardGen()
        {
            Compat.Facts f = pcFacts;
            return f != null && f.Gpu != null ? Switches.AmdGen(f.Gpu.Vendor, f.Gpu.Device) : null;
        }

        // Which upscalers larp finds here (Switches.Upscalers, Switches.Xess): {fsr, dlss, xess}; DLSS needs the PC check's RTX card.
        // dlssFg: DLSS frame generation's model too (Switches.DlssFrameGeneration); xessFg: Intel's XeSS frame generation
        // runtime, libxess_fg.dll with libxell.dll (Switches.XessFrameGeneration).
        Dictionary<string, object> UpscalersFound()
        {
            Compat.Facts f = pcFacts;
            bool rtx = f != null && f.Gpu != null && Switches.Rtx(f.Gpu.Vendor, f.Gpu.Name), fsr, dlss;
            string fsrAt;
            Switches.Upscalers(store.Text("extra", ""), Environment.GetEnvironmentVariable, File.Exists,
                               release != null ? release.Root : null, game != null ? game.Dir : null, rtx, out fsr, out dlss, out fsrAt);
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["fsr"] = fsr;
            d["dlss"] = dlss;
            d["xess"] = Switches.Xess(store.Text("extra", ""), Environment.GetEnvironmentVariable, File.Exists, release != null ? release.Root : null);
            d["xessFg"] = Switches.XessFrameGeneration(store.Text("extra", ""), Environment.GetEnvironmentVariable, File.Exists,
                                                       release != null ? release.Root : null);
            // DLSS frame generation's model. Hybrid FSR has its own opt-in 4x path.
            d["dlssFg"] = Switches.DlssFrameGeneration(store.Text("extra", ""), Environment.GetEnvironmentVariable, File.Exists,
                                                       release != null ? release.Root : null, game != null ? game.Dir : null, rtx);
            return d;
        }

        // Keep the full report for explicit log exports. The page only needs the current rows.
        object PcState()
        {
            return new {
                state = pcProbing || pcCheck == null ? "checking" : "done",
                rows = pcCheck != null ? pcCheck["rows"] : new List<object>()
            };
        }

        // ---------------------------------------------------------------- the keyboard and the mouse (Controls.cs)

        // The game's settings file read again: at the start, when Settings shows Controls, after each change, and once the
        // game has closed (its F10 menu changes the same lines). Lines larp does not take are logged once each time they
        // change.
        void ReadControls()
        {
            string error;
            controls = GameControls.Read(GameControls.FilePath, out error);
            controlsRead++;
            controlsError = error != null ? ControlsError("read", error) : null;
            if (error != null) LauncherLog.Write("controls: " + Places.Short(GameControls.FilePath) + " could not be read, the defaults are shown: " + error);
            string notTaken = string.Join("; ", controls.NotTaken.ToArray());
            if (notTaken != controlsNotTaken && notTaken.Length > 0)
                LauncherLog.Write("controls: lines in " + Places.Short(GameControls.FilePath) + " larp does not take, shown as their defaults: " + notTaken);
            controlsNotTaken = notTaken;
        }

        // Since 0.3.2 the title's ray-traced moving shadows start off (6 Dec 2026: off took the hitches away, the longest
        // frame 1.3 s -> 0.29 s): written once, where the file has no value of the player's for them. A value set here or in
        // the F10 menu is left as it is, and so is every later change. Not while a larp.exe runs (it would write over it);
        // a file that could not be read is not written: both are tried again at the next start.
        void MovingShadowsOffOnce()
        {
            if (store.Flag("moving_shadows_once", false) || controlsError != null) return;
            Process[] running = Process.GetProcessesByName("larp");
            foreach (Process p in running) p.Dispose();
            if (running.Length > 0) return;
            string line = GameControls.MovingShadowsOnce(controls);
            if (line != null)
                WriteControls(new List<KeyValuePair<string, string>> { new KeyValuePair<string, string>(GameControls.MovingShadows, line) },
                              GameControls.MovingShadows + " = " + line + ", once (ray-traced moving shadows start off since 0.3.2)");
            if (controlsError == null) { store.Set("moving_shadows_once", true); store.Save(); }
        }

        static Dictionary<string, object> ControlsError(string kind, string detail)
        {
            Dictionary<string, object> e = new Dictionary<string, object>();
            e["kind"] = kind;
            e["detail"] = SaveImport.Hide(detail);      // (no folder or name of the player's on the page)
            return e;
        }

        // state.controls: the values as larp takes them; every action with its keys and its default ones (both layouts,
        // in the contract's order); each key name as shown; whether the game runs (the page is read-only then: larp
        // would write over a change at its next menu change); what went wrong; the count of reads.
        Dictionary<string, object> ControlsState()
        {
            GameControls.Values v = controls;
            Dictionary<string, object> c = new Dictionary<string, object>();
            c["layout"] = v.Layout;
            c["mouseLook"] = v.MouseLook;
            c["rawMouse"] = v.RawMouse;
            c["sensitivity"] = v.Sensitivity;
            c["invert"] = v.Invert;
            c["steeringEase"] = v.Ease;
            c["throttleEase"] = v.ThrottleEase;
            c["prompts"] = v.Prompts;
            c["movingShadows"] = v.MovingShadows;       // (shown in Settings, Display)
            c["firstPerson"] = v.FirstPerson;           // (shown in Settings, Display)
            c["vehicleCamera"] = v.VehicleCamera;
            Dictionary<string, object> pic = new Dictionary<string, object>();
            foreach (KeyValuePair<string, string> p in v.PictureValues) pic[p.Key] = p.Value;
            c["picture"] = pic;                         // (Settings, Display: each key's value, or "default")
            List<object> actions = new List<object>();
            foreach (GameControls.Act a in GameControls.All)
            {
                Dictionary<string, object> d = new Dictionary<string, object>();
                d["id"] = a.Id;
                d["layout"] = a.Layout;
                d["mode"] = a.Mode;
                d["label"] = a.Label;
                d["keys"] = v.KeysFor(a);
                d["def"] = a.Default;
                actions.Add(d);
            }
            c["actions"] = actions;
            c["shown"] = GameControls.Shown();          // (the punctuation keys as the keyboard layout in use types them)
            c["mouseSwapped"] = GameControls.MouseSwapped();   // (the page names the physical button, as larp reads it)
            c["running"] = gameRun != null;
            c["error"] = controlsError;
            c["read"] = controlsRead;
            return c;
        }

        // One setting from the page (the file's key and the page's value), written when it is one the launcher writes.
        void SetControl(string name, string value)
        {
            string line = GameControls.Checked(name, value);
            if (line == null) { LauncherLog.Write("controls: " + name + " = " + value + " is not one the launcher writes; nothing written"); return; }
            WriteControls(new List<KeyValuePair<string, string>> { new KeyValuePair<string, string>(name, line) }, name + " = " + line);
        }

        // "Reset all keys": the layout's keys, those whose line says anything but `default`, in one write.
        void ResetKeys(string layout)
        {
            string error;
            GameControls.Values now = GameControls.Read(GameControls.FilePath, out error);
            List<KeyValuePair<string, string>> changes = GameControls.Defaults(now, layout);
            if (error != null || changes.Count == 0) { ReadControls(); Push(); return; }
            WriteControls(changes, "every " + layout + " key to its default (" + changes.Count + " lines)");
        }

        // The changes written, then the file read again. Not while the game runs: larp would write over them at its next
        // menu change (the page is read-only then and says so).
        void WriteControls(List<KeyValuePair<string, string>> changes, string what)
        {
            if (gameRun != null) { LauncherLog.Write("controls: " + what + " not written, the game runs"); Push(); return; }
            string error = GameControls.Write(GameControls.FilePath, changes);
            if (error == null) LauncherLog.Write("controls: " + what);
            else LauncherLog.Write("controls: " + what + " could not be written to " + Places.Short(GameControls.FilePath) + ": " + error);
            ReadControls();
            if (error != null) controlsError = ControlsError("write", error);
            Push();
        }

        // ---------------------------------------------------------------- the game

        void SetBusy(Dictionary<string, object> b) { Ui(delegate { busy = b; Push(); }); }

        static Dictionary<string, object> Busy(string stage)
        {
            Dictionary<string, object> b = new Dictionary<string, object>();
            b["stage"] = stage;
            b["since"] = Now();
            return b;
        }

        static string Now() { return DateTime.UtcNow.ToString("o", CultureInfo.InvariantCulture); }

        // Play refused before anything starts: what is missing, said where the end of a session is said.
        void Refuse(string how, string text, List<string> what)
        {
            LauncherLog.Write("Play: refused, " + text);
            lastSession = new Dictionary<string, object>();
            lastSession["ok"] = false;
            lastSession["how"] = how;
            lastSession["text"] = text;
            lastSession["missing"] = what;
            lastSession["at"] = Now();
            lastSession["stats"] = null; lastSession["cause"] = null;      // (as a game session's: none here)
            Push();
        }

        // Play: larp.exe with the game, straight away. Its first start compiles the game's pipelines at the game's menu;
        // the launcher shows that count until the title gets its input, and then steps aside.
        // `dred`: this run with the crash data on (Switches.ForRun).
        void Play(bool dred, bool safe = false, bool meshRetry = false)
        {
            if (busy != null) { LauncherLog.Write("Play: refused, " + Str(busy, "stage") + " is on"); return; }
            if (updater.Applying) { LauncherLog.Write("Play: refused, the update is being put in place"); return; }
            if (importing || backingUp) { LauncherLog.Write("Play: a save operation is in progress"); return; }
            lastSession = null;
            ReadControls(); // an F10 or manual change since opening the launcher also affects the Series S check
            if (release == null) { Refuse("norelease", "larp.exe is not beside this launcher", null); return; }
            missing = release.Missing();
            if (missing.Count > 0) { Refuse("nofiles", "not beside larp.exe: " + string.Join(", ", missing.ToArray()), missing); return; }
            if (game == null) { PickGame(); if (game == null) return; }
            // (before the start-up's look answered, or when that look couldn't read larp.exe: asked again)
            if (knows.Count == 0 || release.KnowsUnread) knows = release.Knows(Switches.Progress, EngineLines.InputText);
            string cache = CacheDir();
            string tree = Places.LarpTree(cache) ?? Places.LarpTree(Places.Data);
            if (tree != null) { Refuse("larptree", "the cache or data folder is inside larp's source folder " + Places.Short(tree), null); return; }
            // the saves an earlier launcher kept are looked for until a Play has found them all placed (PlaceSaves)
            bool lookEarlier = !Program.PrivateTest && !store.Flag("saves_looked", false);
            List<string> refused = new List<string>(), warned = new List<string>();
            Store launch = safe ? PlaySettings.Safe(store) : store;
            Dictionary<string, string> env = Switches.ForRun(launch, knows, cache, refused, warned, dred);
            if (meshRetry)
            {
                if (env.ContainsKey("LARP_SKIP_MESH"))
                {
                    MessageBox.Show(this, "Extra switches already specify a mesh override. Remove it before using this test.", "LARPSLOP");
                    return;
                }
                // Fixed build-time choice only. No value from a log or the page reaches the environment.
                env["LARP_SKIP_MESH"] = SessionStats.RetryMesh;
            }
            string console = Switches.ConsoleOf(launch), seriesSBlocked = SeriesSBlocked(launch);
            if (console == Switches.SeriesS && seriesSBlocked != null)
            {
                LauncherLog.Write("Play: the Series S is picked but cannot draw here. " + seriesSBlocked + " The game runs as a Series X.");
                console = Switches.SeriesX;
            }
            bool first = !Kept(PipelinesDir(launch), cache, Partial());
            bool saysInput;
            if (!knows.TryGetValue(EngineLines.InputText, out saysInput)) saysInput = false;
            GameInfo g = game;
            busy = Busy("starting");
            busy["safe"] = safe;
            var profile = safe || dred || controlsError != null ? null : PlaySettings.Capture(launch, controls);
            if (profile != null) profile["console"] = console;
            busy["first"] = first;
            Dictionary<string, object> starting = busy;
            gameRun = new Run();
            Run run = gameRun;
            int keep = AutoSaves.Keep(store);
            LauncherLog.Write("Play: larp.exe with the game, --console " + console + (first ? ", no pipelines kept yet (the first start compiles them)" : "") +
                              (saysInput ? "" : "; this larp.exe does not say when the title gets its input, the window steps aside after 2.5 s"));
            Push();
            Thread worker = new Thread(delegate ()
            {
                try
                {
                    // (the automatic backup failed: Play refuses as "backup", in AutoSaves' own words, and the page
                    // points at Settings, Game; a Safe launch would run the same backup)
                    string backupError = AutoSaves.Before(keep);
                    if (backupError != null)
                    {
                        Ui(delegate
                        {
                            busy = null;
                            gameRun = null;
                            runningLog = null;
                            if (quitAfterGame) ComeBack();
                            Refuse("backup", backupError, null);
                        });
                        return;
                    }
                    StartGame(run, g, console, env, refused, warned, lookEarlier, saysInput, starting, profile);
                }
                catch (Exception e)
                {
                    LauncherLog.Write("Play failed: " + e);
                    Ui(delegate
                    {
                        busy = null;
                        gameRun = null;
                        runningLog = null;
                        if (quitAfterGame) ComeBack();
                        Refuse("failed", PlayFailed(e), null);
                        RefreshSessions();
                    });
                }
            });
            worker.IsBackground = true;
            worker.Start();
        }

        // Play failed before larp.exe started, in the player's words: the page shows this, launcher.log has .NET's.
        static string PlayFailed(Exception e) { return "the game could not be started: " + Plain(e); }

        // "Restart and update": the downloaded update put in place and the new launcher started, this one closed. Not
        // while the game runs or a job is on (larp.exe's files cannot be replaced while it runs).
        void UpdateNow()
        {
            if (importing || backingUp) return;
            if (busy != null || gameRun != null) { LauncherLog.Write("update: not put in place now, " + (busy != null ? Str(busy, "stage") : "the game") + " is on"); return; }
            updater.Apply(delegate { LauncherLog.Write("the launcher closes for its update"); Close(); });
        }

        // The oldest session logs deleted, so the new one makes Sessions.Kept. Oldest as the list orders them
        // (Sessions.Newest: by when they were written, not by name, so a clock change or a log copied in keeps the
        // ones the list shows). Best effort: a log that can't be deleted (read-only, in use, not allowed) stays, and
        // the game starts all the same.
        static void DropOldLogs(string dir)
        {
            try
            {
                List<FileInfo> old = Sessions.Newest(Directory.GetFiles(dir, Sessions.Prefix + "*.log"));
                for (int i = Sessions.Kept - 1; i < old.Count; i++) try { old[i].Delete(); } catch (Exception) { }
            }
            catch (Exception) { }
        }

        // Whether a launcher whose window was closed during the game quits when it ends this way (StartGame's `how`):
        // only after a clean end. A crash, a failed start or an end not known brings the window back.
        static bool QuitsAfter(string how) { return how == "closed" || how == "stopped"; }

        // On Play's thread: the saves placed, the session's log begun, larp.exe started and followed to its end, and
        // the window brought back.
        void StartGame(Run run, GameInfo g, string console, Dictionary<string, string> env, List<string> refused, List<string> warned, bool lookEarlier,
                       bool saysInput, Dictionary<string, object> starting, Dictionary<string, object> profile)
        {
            string placed = PlaceSaves(lookEarlier);
            Directory.CreateDirectory(Places.Logs);
            DropOldLogs(Places.Logs);
            string id =Sessions.Prefix + DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture) + ".log";
            string log = Path.Combine(Places.Logs, id);
            List<string> parts = new List<string>();
            foreach (KeyValuePair<string, string> p in env) if (p.Key != "LARP_DATA_DIR" && p.Key != "LARP_CACHE_DIR") parts.Add(p.Key + "=" + p.Value);
            parts.Sort(StringComparer.Ordinal);
            string header = "# LARPSLOP launcher " + Build.Version + "; console " + console + "; switches: " + string.Join(" ", parts.ToArray()) +
                (refused.Count > 0 ? "; not passed on: " + string.Join("; ", refused.ToArray()) : "") +
                (warned.Count > 0 ? "; changing the shader cache: " + string.Join(", ", warned.ToArray()) : "");
            // what the session starts with besides the switches: the copy's version and the game's settings file as larp
            // reads it now (Sessions.RunLine), so its log's list, summary and export say the session's own and not
            // whatever they are by the time they are read
            string runLine;
            try { runLine = Sessions.RunLine(g.Version, GameControls.FilePath); }
            catch (Exception) { runLine = null; }
            File.WriteAllText(log, header + Environment.NewLine + (runLine != null ? runLine + Environment.NewLine : "") +
                (placed != null ? "# LARPSLOP: " + placed + Environment.NewLine : ""), new UTF8Encoding(false));
            Ui(delegate { lastLog = log; runningLog = id; RefreshSessions(); });
            starting = new Dictionary<string, object>(starting);
            starting["log"] = id;
            SetBusy(starting);
            Stopwatch played = Stopwatch.StartNew();
            Progress progress = new Progress(this, starting, saysInput);
            run.Started = progress.Started;
            run.Followed = delegate (int pid) { LauncherLog.Write("larp.exe started itself again: process " + pid + " is the game now"); };
            // every line of the game's output also goes to SessionStats (the figures and the first fatal cause) and to
            // Progress (the stage on show); both pipes call this, so one line at a time
            // (the log's first line too, as a log read later gives it: the frame-rate cap the figures are measured against)
            SessionStats stats = new SessionStats(Redact.Who.Here(g.Dir));
            stats.Line(header);
            object one = new object();
            bool lineFailed = false;
            // (on the pipes' threads: a line that can't be read is let go, logged once; a throw here would end the
            // launcher, and larp.exe with its pipes)
            int code = run.Wait(Run.Info(release.Larp, release.Root, "run \"" + g.Exe + "\" --execute --console " + console, env), log, true,
                delegate (string line)
                {
                    lock (one)
                    {
                        try
                        {
                            string before = stats.FsrResult, generator = stats.GeneratorResult, rates = stats.RateResult;
                            stats.Line(line);
                            if (stats.FsrResult != before || generator != stats.GeneratorResult || rates != stats.RateResult)
                                progress.Graphics(stats.FsrResult, stats.GeneratorResult, stats.RateResult);
                            progress.Line(line);
                        }
                        catch (Exception e)
                        {
                            if (!lineFailed) { lineFailed = true; LauncherLog.Write("a line of the game's output could not be read and was let go: " + e); }
                        }
                    }
                });
            progress.End();
            bool stopped = run.Stopped;
            // (lost: larp.exe started itself again and the new one ended before it could be followed, so its code is not known)
            bool lost = !stopped && run.Lost;
            string codeText = lost ? "?" : code >= 0 && code < 0x10000 ? code.ToString(CultureInfo.InvariantCulture) : "0x" + ((uint)code).ToString("X8");
            string how = stopped ? "stopped" : lost ? "unknown" : code == 0 ? "closed" : code == -1 ? "failed" : "crashed";
            if (lost) LauncherLog.Write("larp.exe started itself again, and the new one ended before it could be followed");
            double seconds = played.Elapsed.TotalSeconds;
            SessionFigures figures = null;
            SessionCause cause = null;
            try { figures = stats.Figures(); cause = stats.CauseOf(lost ? (int?)null : code, how); }
            catch (Exception e) { LauncherLog.Write("the session's figures could not be made: " + e.Message); }
            // larp's log does not name the card: the one the PC check found (the first card Windows lists, larp's)
            Compat.Facts facts = pcFacts;
            if (figures != null && facts != null && facts.Gpu != null && facts.Gpu.Name.Length > 0) figures.Card = facts.Gpu.Name;
            try { File.AppendAllText(log, Sessions.Footer(seconds, codeText, how, figures, cause, stats.FsrResult, stats.GeneratorResult, stats.RateResult) + Environment.NewLine, new UTF8Encoding(false)); } catch (Exception) { }
            bool? menuMade = progress.MenuMade;
            Ui(delegate
            {
                busy = null;
                gameRun = null;
                runningLog = null;
                // the controls as the game's F10 menu may have left them
                ReadControls();
                if (profile != null && how == "closed" && figures != null && figures.PlaySeconds >= 30)
                {
                    store.Set("last_working", profile);
                    store.Set("last_working_at", Now());
                    store.Save();
                }
                // the pipelines the game's menu waited on: left unfinished, this cache folder's next start is a first
                // start still; all made, it is not
                string dir = CacheDir();
                if (menuMade == false) { store.Set("pipelines_partial", dir); store.Save(); }
                else if (menuMade == true && SameDir(Partial(), dir)) { store.Set("pipelines_partial", null); store.Save(); }
                if (menuMade.HasValue) LauncherLog.Write("the pipelines the game's menu waited on: " + (menuMade.Value ? "all made" : "not all made, the next start compiles the rest"));
                pipelinesKept = Kept(PipelinesDir(), dir, Partial());
                savesHere = Places.HasAny(Places.Saves);
                CountSaves();
                sizes = null;
                lastSession = new Dictionary<string, object>();
                lastSession["ok"] = how == "closed" || how == "stopped";
                lastSession["how"] = how;
                lastSession["code"] = codeText;
                lastSession["seconds"] = seconds;
                lastSession["log"] = id;
                lastSession["dred"] = env.ContainsKey(Switches.Dred);
                lastSession["fsr"] = stats.FsrResult;
                lastSession["generator"] = stats.GeneratorResult;
                lastSession["rates"] = stats.RateResult;
                lastSession["at"] = Now();
                lastSession["stats"] = figures != null ? figures.ToJson() : null;      // SessionFigures: null under 30 s of play
                lastSession["cause"] = cause != null ? cause.ToJson() : null;          // SessionCause: {id, line, reason, module}
                LauncherLog.Write("the game " + how + " after " + Math.Round(seconds) + " s, code " + codeText +
                                  (figures != null ? string.Format(CultureInfo.InvariantCulture, ", {0:0.##} fps over {1} s", figures.FpsAvg, figures.PlaySeconds) : "") +
                                  (cause != null ? ", cause " + cause.Id : "") + "; back to ready, nothing started");
                // closed during the game: the launcher quits after a clean end; after a crash or a failed start the
                // window comes back and says so
                if (quitAfterGame && QuitsAfter(how)) { LauncherLog.Write("the window was closed during the game: the launcher quits"); TrayGone(); Close(); return; }
                if (quitAfterGame) { LauncherLog.Write("the window was closed during the game, and the game " + how + ": the window comes back"); ComeBack(); }
                TrayGone();
                if (WindowState == FormWindowState.Minimized) WindowState = shownState;
                Activate();
                Push();
                RefreshSessions();
                // Refresh the startup requirements after a related failure.
                if (cause != null && (cause.Id == "vcrt" || cause.Id == "os" || cause.Id == "cpu")) PcRecheck();
            });
        }

        // The window out of the way once the title has its input (a player who brings it back keeps it), unless Settings,
        // Game says to leave it (minimize_on_play off).
        void StepAside(bool longCompile)
        {
            Ui(delegate
            {
                if (longCompile && gameRun != null && (!Visible || WindowState == FormWindowState.Minimized || !ContainsFocus))
                {
                    try
                    {
                        TrayShow();
                        tray.ShowBalloonTip(6000, "LARPSLOP", "The graphics are prepared. The game is ready to play.", ToolTipIcon.Info);
                    }
                    catch (Exception e) { LauncherLog.Write("ready notification: " + e.Message); }
                }
                if (!store.Flag("minimize_on_play", true)) return;
                if (busy != null && Str(busy, "stage") == "running" && WindowState != FormWindowState.Minimized) WindowState = FormWindowState.Minimized;
            });
        }

        // The stage on show while larp.exe runs, from its lines (EngineLines): "starting" until the first count of
        // pipelines made, "compiling" while the title is held at its menu, "running" from when it gets its input (the
        // window steps aside then, once). A count after that (the second batch of a first start, or a batch made in
        // play) shows in the running view as `compile`, and goes when its batch is done. A larp.exe that never says
        // when the title gets its input is "running" 2.5 s after its start.
        class Progress
        {
            readonly MainForm form;
            readonly bool saysInput;
            readonly object gate = new object();
            Dictionary<string, object> d;
            bool done, input;
            // the batch the game's menu waits on (the counts before the title gets its input): one was counted, and it
            // was left unfinished
            bool menuCounted, menuUnfinished;
            long lastMade = -1, firstMade;
            int slow, letGo;                         // pipelines the driver takes long over, and those let go (EngineLines)
            DateTime began, start = DateTime.UtcNow, firstCompile;
            readonly List<KeyValuePair<DateTime, long>> recent = new List<KeyValuePair<DateTime, long>>();
            System.Threading.Timer fallback;

            public Progress(MainForm form, Dictionary<string, object> first, bool saysInput) { this.form = form; d = first; this.saysInput = saysInput; }

            // (on the waiting thread, larp.exe started)
            public void Started()
            {
                lock (gate)
                {
                    start = DateTime.UtcNow;
                    if (!saysInput) fallback = new System.Threading.Timer(delegate { lock (gate) Input(); }, null, 2500, Timeout.Infinite);
                }
            }

            public void Graphics(string fsr, string generator, string rates)
            {
                lock (gate) { if (!done) Put("fsr", fsr, "generator", generator, "rates", rates); }
            }

            public void Line(string line)
            {
                long made, of;
                bool held;
                EngineLines.Kind k = EngineLines.Read(line, out made, out of, out held);
                if (k == EngineLines.Kind.None) return;
                lock (gate)
                {
                    if (done) return;
                    switch (k)
                    {
                        case EngineLines.Kind.Count:
                            if (!input) { menuCounted = true; menuUnfinished = made < of; }
                            Count(made, of, held);
                            break;
                        case EngineLines.Kind.BatchDone:
                            if (!input) { menuCounted = true; menuUnfinished = false; }
                            recent.Clear();
                            lastMade = -1;
                            if (d.ContainsKey("compile")) Put("compile", null);
                            break;
                        case EngineLines.Kind.Input: menuCounted = true; menuUnfinished = false; Input(); break;
                        case EngineLines.Kind.NotHeld: Input(); break;
                        case EngineLines.Kind.Relaunch: LauncherLog.Write("larp.exe said it started itself again (process " + made + ")"); break;
                        case EngineLines.Kind.Slow: case EngineLines.Kind.LetGo:
                            if (k == EngineLines.Kind.Slow) slow++; else letGo++;
                            if (d.ContainsKey("compile"))
                            {
                                Dictionary<string, object> c = new Dictionary<string, object>((Dictionary<string, object>)d["compile"]);
                                c["slow"] = slow;
                                c["letGo"] = letGo;
                                Put("compile", c);
                            }
                            break;
                    }
                }
            }

            // A count: the batch's own (a smaller count than the last is a new batch), and its rate (EngineLines.Rate: the
            // last 30 s, steadied by the batch's own).
            void Count(long made, long of, bool held)
            {
                DateTime now = DateTime.UtcNow;
                if (!input && firstCompile == DateTime.MinValue) firstCompile = now;
                if (lastMade < 0 || made < lastMade) { recent.Clear(); began = now; firstMade = made; }
                lastMade = made;
                recent.Add(new KeyValuePair<DateTime, long>(now, made));
                while (recent.Count > 2 && (now - recent[0].Key).TotalSeconds > 30) recent.RemoveAt(0);
                double span = (now - recent[0].Key).TotalSeconds;
                Dictionary<string, object> c = new Dictionary<string, object>();
                c["made"] = made;
                c["of"] = of;
                c["held"] = held;
                c["began"] = Iso(began);
                c["at"] = Iso(now);
                // pipelines a second, once the samples span 5 s
                double? rate = EngineLines.Rate(span, made - recent[0].Value, (now - began).TotalSeconds, made - firstMade);
                c["rate"] = rate.HasValue ? (object)rate.Value : null;
                c["slow"] = slow;
                c["letGo"] = letGo;
                if (input) Put("compile", c);
                else Put("stage", "compiling", "compile", c);
            }

            void Input()
            {
                if (done || input) return;
                input = true;
                recent.Clear();
                lastMade = -1;
                LauncherLog.Write("the title got its input " + Math.Round((DateTime.UtcNow - start).TotalSeconds) + " s after larp.exe started" +
                                  (d.ContainsKey("compile") ? ", " + Convert.ToString(((Dictionary<string, object>)d["compile"])["of"], CultureInfo.InvariantCulture) + " pipelines compiled at its menu" : ""));
                Put("stage", "running", "since", Iso(DateTime.UtcNow), "compile", null);
                form.StepAside(firstCompile != DateTime.MinValue && (DateTime.UtcNow - firstCompile).TotalSeconds >= 60);
            }

            // larp.exe has ended: nothing more is shown from here.
            public void End()
            {
                lock (gate)
                {
                    done = true;
                    if (fallback != null) fallback.Dispose();
                }
            }

            // Whether the pipelines the game's menu waited on were all made: true, false (the session ended first), or
            // null (no count said either way).
            public bool? MenuMade { get { lock (gate) return menuCounted ? (bool?)!menuUnfinished : null; } }

            void Put(params object[] pairs)
            {
                Dictionary<string, object> n = new Dictionary<string, object>(d);
                for (int i = 0; i + 1 < pairs.Length; i += 2)
                {
                    if (pairs[i + 1] == null) n.Remove((string)pairs[i]);
                    else n[(string)pairs[i]] = pairs[i + 1];
                }
                d = n;
                form.SetBusy(n);
            }

            static string Iso(DateTime t) { return t.ToString("o", CultureInfo.InvariantCulture); }
        }

        // ---------------------------------------------------------------- the logs

        int sessionRequest;
        void RefreshSessions()
        {
            string running = runningLog;
            int request = ++sessionRequest;
            ThreadPool.QueueUserWorkItem(delegate
            {
                List<object> list = Sessions.List(running);
                Ui(delegate { if (request == sessionRequest && running == runningLog) { sessions = list; Push(); } });
            });
        }

        // The LOG tab follows one log: all of it first, then what is added, four times a second. The file is read off
        // the window's thread, one part at a time (Tail: 5000 lines or 1 MiB of the file at most), and a part is posted
        // only once the page has drawn the one before ("logAck"; no word in 3 s, a page made again: on anyway), so a
        // log of 300 000 lines neither holds the window nor floods the page. A newer watch, the drawer closed or the
        // window closing ends it (tailGen: a read on its way stops at its next buffer and is dropped). `resume`: the
        // page still has this log's lines (the drawer opened again on it): the reading goes on where it was, else the
        // page is sent all of it again.
        void Watch(string id, bool resume)
        {
            if (resume && tail != null && tail.Id == id)
            {
                // already followed (a second ask): it goes on as it is
                if (tailTimer != null) tailTimer.Start();
                TailPump();
                return;
            }
            string path = Sessions.PathOf(id);
            if (!File.Exists(path)) path = null;
            Tail t;
            bool fresh = true;
            if (resume && tailParked != null && tailParked.Id == id && path != null && tailParked.File_ == path) { t = tailParked; fresh = false; }
            else t = path == null ? null : new Tail(id, path);
            tailParked = null;
            tailGen++;
            tailReading = false;
            tail = t;
            tailFresh = fresh;
            if (fresh) tailLoaded = false;
            tailSent = tailAcked = tailSeq;
            if (t == null)
            {
                // the log is gone from the logs folder: the page says so, not "Reading the log…" for ever
                Dictionary<string, object> m = new Dictionary<string, object>();
                m["type"] = "log"; m["id"] = id; m["reset"] = true; m["end"] = true; m["gone"] = true; m["lines"] = new List<string>();
                if (web != null && web.Ready) web.Post(Json.Write(m));
                if (tailTimer != null) tailTimer.Stop();
                return;
            }
            if (tailTimer == null)
            {
                tailTimer = new System.Windows.Forms.Timer { Interval = 250 };
                tailTimer.Tick += delegate { TailPump(); };
            }
            tailTimer.Start();
            TailPump();
        }

        // The reading ended (the drawer closed, the page made again, the window closing). `park`: the log's place is kept
        // for the same log opened again, unless a read was on its way (its lines would be missing from the page).
        void StopWatch(bool park)
        {
            tailParked = park && tail != null && !tailReading ? tail : null;
            tailGen++;
            tail = null;
            tailReading = false;
            if (tailTimer != null) tailTimer.Stop();
        }

        void TailAck(string id, string seq)
        {
            int n;
            if (tail == null || tail.Id != id || !int.TryParse(seq, NumberStyles.Integer, CultureInfo.InvariantCulture, out n)) return;
            if (n > tailAcked && n <= tailSent) tailAcked = n;
            TailPump();
        }

        // One part read off the window's thread, made into its message there too, posted here.
        void TailPump()
        {
            Tail t = tail;
            if (t == null || tailReading || web == null || !web.Ready) return;
            if (tailSent > tailAcked && clock.ElapsedMilliseconds - tailPosted < 3000) return;
            tailReading = true;
            int gen = tailGen;
            int seq = ++tailSeq;
            bool fresh = tailFresh, loaded = tailLoaded;
            // (a session over: a last line without its break is a line; never the launcher's own log, written still)
            bool ended = t.Id != runningLog && t.Id != Sessions.LauncherLogId;
            ThreadPool.QueueUserWorkItem(delegate
            {
                string json = null;
                bool more = false, post = false;
                try
                {
                    List<string> lines = t.Read(5000, ended, delegate { return tailGen != gen; }, out more);
                    bool reset = fresh || t.Restarted;
                    t.Restarted = false;
                    if (tailGen == gen && (lines.Count > 0 || reset || (!more && !loaded)))
                    {
                        Dictionary<string, object> m = new Dictionary<string, object>();
                        m["type"] = "log";
                        m["id"] = t.Id;
                        m["seq"] = seq;
                        m["reset"] = reset;
                        m["end"] = !more;
                        m["lines"] = lines;
                        json = Json.Write(m);
                        post = true;
                    }
                }
                catch (Exception e) { LauncherLog.Write("the log's reading failed: " + e.Message); }
                Ui(delegate
                {
                    if (gen != tailGen || t != tail) return;          // a newer watch, or none (its own tailReading)
                    tailReading = false;
                    if (post)
                    {
                        if (web == null || !web.Ready) { StopWatch(false); return; }
                        tailFresh = false;
                        if (!more) tailLoaded = true;
                        tailSent = seq;
                        tailPosted = clock.ElapsedMilliseconds;
                        web.Post(json);
                    }
                    if (more) TailPump();                             // (straight on once the page has drawn it)
                });
            });
        }

        // "Copy summary": a session's few lines for a report or the chat (Export.Summary), always with the player's names
        // and folders taken out, made off the window's thread and put on the clipboard on it.
        void CopySummary(string id)
        {
            string path = Sessions.PathOf(id);
            Dictionary<string, object> m = new Dictionary<string, object>();
            m["type"] = "summaryCopied";
            if (path == null || id == Sessions.LauncherLogId || !File.Exists(path)) { m["ok"] = false; m["gone"] = true; m["error"] = "That log is gone from the logs folder."; if (web != null) web.Post(Json.Write(m)); return; }
            GameInfo g = game;
            ThreadPool.QueueUserWorkItem(delegate
            {
                string text = null, error = null, details = null;
                try
                {
                    Redact.Who who = Redact.Who.Here(g != null ? g.Dir : null);
                    text = Export.Summary(path, g != null ? g.Version : "", Export.PcSummary(g), GameControls.FilePath, delegate (string t) { return Redact.Text(t, who); });
                }
                catch (Exception e) { error = Plain(e); details = SaveImport.Hide(e.Message); LauncherLog.Write("summary: not made: " + SaveImport.Hide(e.ToString())); }
                Ui(delegate
                {
                    if (text != null)
                    {
                        try { Clipboard.SetDataObject(text, true, 5, 100); }
                        catch (Exception e)
                        {
                            error = "another program is using the clipboard. Try again.";
                            details = SaveImport.Hide(e.Message);
                            text = null;
                            LauncherLog.Write("summary: not put on the clipboard: " + e.Message);
                        }
                    }
                    m["ok"] = text != null;
                    if (text != null) m["chars"] = text.Length; else { m["error"] = error; m["details"] = details; }
                    if (web != null) web.Post(Json.Write(m));          // (the page made again, or the window closing, meanwhile)
                });
            });
        }

        // Export: the player picks where (the Desktop at first), the .zip is written off the window's thread.
        void ExportLog(string id, bool hide)
        {
            string path = Sessions.PathOf(id);
            Dictionary<string, object> m = new Dictionary<string, object>();
            m["type"] = "exported";
            if (path == null || !File.Exists(path)) { m["ok"] = false; m["gone"] = true; m["error"] = "That log is gone from the logs folder."; web.Post(Json.Write(m)); return; }
            string name;
            using (SaveFileDialog d = new SaveFileDialog())
            {
                d.Title = "Export the log";
                d.Filter = "ZIP file (*.zip)|*.zip";
                d.DefaultExt = "zip";
                d.AddExtension = true;
                d.OverwritePrompt = true;
                string dir = store.Text("export_dir", "");
                d.InitialDirectory = dir.Length > 0 && Directory.Exists(dir) ? dir : Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
                d.FileName = Export.SuggestedName(d.InitialDirectory, id, DateTime.Now);
                if (d.ShowDialog(this) != DialogResult.OK) { m["cancelled"] = true; web.Post(Json.Write(m)); return; }
                name = d.FileName;
            }
            store.Set("export_dir", Path.GetDirectoryName(name));
            store.Save();
            Dictionary<string, object> started = new Dictionary<string, object>();
            started["type"] = "exporting";
            web.Post(Json.Write(started));
            GameInfo g = game;
            Dictionary<string, object> pc = pcCheck;
            string logName = id == Sessions.LauncherLogId ? "launcher.log" : "session.log";
            Stoppable job = new Stoppable();
            exportJob = job;
            ThreadPool.QueueUserWorkItem(delegate
            {
                string error = null;
                bool denied = false, gone = false;
                Exception e = ExportTo(job, name, delegate (string part) { Export.Zip(part, path, logName, g, hide, pc); });
                if (e != null)
                {
                    // (.NET's words go to the details; `denied` says "Windows didn't allow it" in any language, `gone`
                    // that the log left the logs folder meanwhile)
                    error = SaveImport.Hide(e.Message);
                    denied = e is UnauthorizedAccessException;
                    gone = !File.Exists(path);
                    LauncherLog.Write("export: " + SaveImport.Hide(name) + " not written: " + SaveImport.Hide(e.ToString()));
                }
                Ui(delegate
                {
                    if (exportJob == job) exportJob = null;
                    if (job.Stopped) return;                         // (answered by ExportStop)
                    if (error == null)
                    {
                        lastExport = name;
                        m["ok"] = true;
                        m["name"] = Path.GetFileName(name);
                        m["folder"] = Places.Short(Path.GetDirectoryName(name));
                        try { m["bytes"] = new FileInfo(name).Length; } catch (Exception) { }
                        m["hidden"] = hide;
                    }
                    else { m["ok"] = false; m["error"] = error; m["denied"] = denied; m["gone"] = gone; }
                    if (web != null) web.Post(Json.Write(m));          // (the page made again meanwhile)
                });
            });
        }

        // A job off the window's thread that the page may stop. Stop and the job's last step (its file put in place) take
        // the lock in turn: the page hears "stopped" only for a job whose file never went in.
        sealed class Stoppable
        {
            volatile bool stopped;
            bool done;
            public bool Stopped { get { return stopped; } }
            // the page's stop: true when the job was still on (it is stopped now); false when it had finished
            public bool Stop() { lock (this) { if (done) return false; stopped = true; return true; } }
            // the job's last step, unless it was stopped first: true when it ran (or threw)
            public bool Finish(Action last) { lock (this) { if (stopped) return false; try { last(); } finally { done = true; } return true; } }
        }
        Stoppable exportJob;                     // the export on now (exportStop)

        // An export's work: `make` writes the .zip beside `target` (<target>.part), which then takes the target's place in
        // one step, unless `job` was stopped first: then it is deleted and a file that was there stays. Export.Zip has no
        // stop of its own, so a stopped export reads on to its end before its file goes. The error, or null.
        static Exception ExportTo(Stoppable job, string target, Action<string> make)
        {
            string part = PartName(target);
            try
            {
                make(part);
                if (!job.Finish(delegate { PutInPlace(part, target); })) File.Delete(part);
                return null;
            }
            catch (Exception e)
            {
                try { File.Delete(part); } catch (Exception) { }
                return job.Stopped ? null : e;
            }
        }

        // The export's Cancel: answered at once as a failed export, `stopped` (its file goes when its work ends).
        void ExportStop()
        {
            Stoppable job = exportJob;
            if (job == null || !job.Stop()) return;      // (none on, or finished: its answer is on its way)
            exportJob = null;
            LauncherLog.Write("export: stopped; a file of that name that was there is kept");
            PostPage("exported", "ok", false, "stopped", true);
        }

        // <target>.part, or .part2, .part3 ... when that is taken (with Export's own .tmp beside it)
        static string PartName(string target)
        {
            string part = target + ".part";
            for (int i = 2; File.Exists(part) || File.Exists(part + ".tmp"); i++) part = target + ".part" + i.ToString(CultureInfo.InvariantCulture);
            return part;
        }

        // `part` in `target`'s place, in one step where the drive allows (as Export's own Write does)
        static void PutInPlace(string part, string target)
        {
            if (!File.Exists(target)) { File.Move(part, target); return; }
            try { File.Replace(part, target, null); }
            catch (IOException)
            {
                // (a drive whose file system cannot replace in one step: delete then move; a file another program holds
                // stops this at the delete, and the old one stays)
                if (!File.Exists(part)) throw;
                File.Delete(target);
                File.Move(part, target);
            }
        }

        // An exception in the player's words, by its kind (never .NET's text, which is in the system's language): the
        // tail of a sentence such as "The caches couldn't be measured: ...".
        static string Plain(Exception e)
        {
            int code = e.HResult & 0xFFFF;
            if (e is UnauthorizedAccessException) return "Windows didn’t allow it.";
            if (e is PathTooLongException) return "a folder’s path is too long for Windows.";
            if (e is DirectoryNotFoundException || e is FileNotFoundException || e is DriveNotFoundException || code == 2 || code == 3)
                return "a file or folder went missing. Was a drive taken out?";
            if (code == 0x20 || code == 0x21) return "a file is in use by another program. Is the game running?";
            if (code == 0x70 || code == 0x27) return "the drive is full.";
            return "something unexpected went wrong. launcher.log in the logs folder has the details.";
        }

        // The player's saves, before the game starts. larp keeps them in <data>\<title id>\saves; while that holds none,
        // the saves an earlier launcher kept are copied in (until a Play has placed them; their folder is left as it is),
        // else a save shipped beside the launcher. What was placed, for the session's log, or null.
        string PlaceSaves(bool lookEarlier)
        {
            // (the earlier launcher's saves are not looked for again once the data folder holds saves: copied whole, or
            // the player's own)
            if (Places.HasAny(Places.Saves)) { if (lookEarlier) Looked(); return null; }
            string from = null, what = null;
            if (lookEarlier && Places.HasAny(Earlier.Saves)) { from = Earlier.Saves; what = "the saves of the earlier launcher"; }
            else if (release != null && Places.HasAny(release.Saves)) { from = release.Saves; what = "the save shipped with LARPSLOP"; }
            if (from == null) { if (lookEarlier) Looked(); return null; }
            // copied beside the saves folder, then put in its place: a copy that fails part-way leaves nothing placed,
            // and the next Play tries again
            string placing = Places.Saves.TrimEnd('\\') + ".placing";
            try
            {
                if (Directory.Exists(placing)) Directory.Delete(placing, true);
                int files = Copy(from, placing);
                if (Directory.Exists(Places.Saves)) Directory.Delete(Places.Saves, false);      // (empty: HasAny said so)
                Directory.Move(placing, Places.Saves);
                if (lookEarlier) Looked();
                LauncherLog.Write("saves: " + what + " copied into the data folder (" + files + " files)");
                return what + " copied into the data folder (" + files + " files)";
            }
            catch (Exception e)
            {
                try { if (Directory.Exists(placing)) Directory.Delete(placing, true); } catch (Exception) { }
                LauncherLog.Write("saves: " + what + " could not be copied, the next Play tries again: " + e.Message);
                return what + " could not be copied (the next Play tries again): " + e.Message;
            }
        }

        // (on Play's thread) the earlier launcher's saves need no more looking for
        void Looked() { Ui(delegate { store.Set("saves_looked", true); store.Save(); }); }

        static int Copy(string from, string to)
        {
            int files = 0;
            Directory.CreateDirectory(to);
            foreach (string f in Directory.GetFiles(from)) { File.Copy(f, Path.Combine(to, Path.GetFileName(f)), false); files++; }
            foreach (string d in Directory.GetDirectories(from)) files += Copy(d, Path.Combine(to, Path.GetFileName(d)));
            return files;
        }

        // ---------------------------------------------------------------- importing saves (Saves.cs)

        string lastBackup;                       // the backups folder of the last import that moved saves of the player's

        // "Import" in Settings, Game, Saves: the player picks a folder or a .zip, it is looked through off the window's
        // thread, and the page is told what was found (saveScan). The page lists the saves; the player turns off the ones
        // they don't want, and the yes sends the names of the rest (importSavesGo). Not while the game runs or a job is on.
        void ImportPick(string from)
        {
            if (importing || backingUp || updater.Applying) return;
            if (gameRun != null || busy != null) { PostPage("saveScan", "ok", false, "kind", "busy"); return; }
            bool zip = from == "zip";
            string start = store.Text("import_dir", "");
            if (start.Length == 0 || !Directory.Exists(start)) start = Downloads();
            string picked = null;
            if (zip)
            {
                using (OpenFileDialog d = new OpenFileDialog())
                {
                    d.Title = "Choose the ZIP with the saves";
                    d.Filter = "ZIP file (*.zip)|*.zip";
                    d.CheckFileExists = true;
                    d.RestoreDirectory = true;
                    if (start != null) d.InitialDirectory = start;
                    if (d.ShowDialog(this) == DialogResult.OK) picked = d.FileName;
                }
            }
            else picked = Shell.PickFolder(Handle, "Choose the folder with the saves", "Look for saves here", start);
            if (picked == null) { PostPage("saveScan", "cancelled", true); return; }
            store.Set("import_dir", zip ? Path.GetDirectoryName(picked) : picked);
            store.Save();
            ScanPicked(picked, zip);
        }

        void ScanPicked(string picked, bool zip)
        {
            ImportDrop();
            importing = true;
            // (the look only reads: its wait's Cancel stops it (importStop), and the window may close meanwhile)
            looking = true;
            lookStop = false;
            Push();
            PostPage("saveScan", "state", "looking", "zip", zip);
            Func<bool> stop = delegate { return lookStop; };
            ThreadPool.QueueUserWorkItem(delegate
            {
                SaveScan scan = null;
                Exception error = null;
                string unzipped = Path.Combine(SaveImport.Staging, "zip");
                Stopwatch took = Stopwatch.StartNew();
                try
                {
                    if (zip)
                    {
                        lock (ZipLeftGate)      // (after the start's delete of a leftover, never during it, nor of this one)
                        {
                            zipLeftDone = true;
                            scan = SaveImport.Unzip(picked, unzipped, stop) ? SaveImport.Find(unzipped, stop) : new SaveScan { Stopped = true };
                            scan.Zip = true;
                            scan.From = picked;
                            // (stopped: deleted here, as the window may be closing and nothing after this would run; a
                            // launcher ended meanwhile leaves it to the next start, DropZipLeft)
                            if (scan.Stopped) Delete(unzipped); else scan.Unzipped = unzipped;
                        }
                    }
                    else scan = SaveImport.Find(picked, stop);
                    if (!scan.Stopped) SaveImport.Compare(scan, SaveImport.Root);
                }
                catch (Exception e)
                {
                    error = e;
                    if (zip) Delete(unzipped);
                }
                long ms = took.ElapsedMilliseconds;
                Ui(delegate { importing = false; looking = false; Push(); Scanned(picked, zip, scan, error, ms); });
            });
        }

        // What the look found, to the page: the saves (each with the player's save it replaces), or why there are none,
        // or what went wrong.
        void Scanned(string picked, bool zip, SaveScan scan, Exception error, long ms)
        {
            string from = Places.Short(picked);
            if (error != null)
            {
                LauncherLog.Write("saves: looking in " + SaveImport.Hide(picked) + " failed: " + error.Message);
                PostPage("saveScan", "ok", false, "kind", "error", "zip", zip, "from", from, "words", SaveImport.Words(error),
                         "details", ImportDetails(zip ? "opening the ZIP" : "searching the folder", picked, error, "nothing was changed"));
                return;
            }
            // (stopped from its Cancel: what it found so far is dropped, and the page is told as for a picker closed)
            if (scan.Stopped)
            {
                LauncherLog.Write("saves: the look in " + SaveImport.Hide(picked) + " was stopped after " + scan.Looked + " folders (" + ms + " ms)");
                if (scan.Unzipped != null) Delete(scan.Unzipped);
                PostPage("saveScan", "cancelled", true, "stopped", true);
                return;
            }
            LauncherLog.Write("saves: looked through " + scan.Looked + " folders in " + SaveImport.Hide(picked) + " (" + ms + " ms" + (scan.Cut ? ", stopped at the limit" : "") + "): " +
                              (scan.Own ? "LARPSLOP's own saves, not imported" : scan.Found.Count + " found" + (scan.Broken.Count > 0 ? ", " + scan.Broken.Count + " not whole" : "") +
                               (scan.Older > 0 ? ", " + scan.Older + " older copies left out" : "")));
            List<object> saves = new List<object>();
            foreach (SaveFound f in scan.Found)
            {
                Dictionary<string, object> s = new Dictionary<string, object>();
                s["name"] = f.Name;
                s["display"] = f.Display;
                s["when"] = Utc(f.When);
                s["bytes"] = f.Bytes;
                s["encrypted"] = f.Encrypted;
                s["replaces"] = f.Replaces;
                s["yours"] = f.Yours;
                s["yoursWhen"] = f.Replaces && f.YoursWhen != DateTime.MinValue ? Utc(f.YoursWhen) : null;
                saves.Add(s);
            }
            if (scan.Found.Count > 0) importScan = scan;
            else if (scan.Unzipped != null) Delete(scan.Unzipped);
            List<string> broken = scan.Broken.ConvertAll<string>(SaveImport.Hide);
            PostPage("saveScan", "ok", scan.Found.Count > 0, "kind", scan.Own ? "own" : scan.Found.Count > 0 ? "found" : "none", "token", scan.Id, "zip", zip,
                     "from", from, "saves", saves, "broken", broken, "older", scan.Older, "looked", scan.Looked, "cut", scan.Cut);
        }

        // The saves the player kept on (their names, from the look `token` names), brought in off the window's thread.
        void ImportGo(string token, List<string> names)
        {
            SaveScan scan = importScan;
            if (importing || backingUp || updater.Applying || scan == null || scan.Id != token) { LauncherLog.Write("saves: an import was asked for a look that is gone; nothing done"); return; }
            if (gameRun != null || busy != null) { PostPage("saveImport", "ok", false, "kind", "busy"); return; }
            List<SaveFound> chosen = scan.Found.FindAll(delegate (SaveFound f) { return names.Contains(f.Name); });
            if (chosen.Count == 0) { ImportDrop(); return; }
            importing = true;
            Push();
            PostPage("saveImport", "state", "importing", "count", chosen.Count);
            string backup = SaveImport.NewBackup(), staging = Path.Combine(SaveImport.Staging, "copy");
            ThreadPool.QueueUserWorkItem(delegate
            {
                int replaced = 0;
                Exception error = null;
                try { replaced = SaveImport.Import(chosen, SaveImport.Root, staging, backup); }
                catch (Exception e) { error = e; }
                Ui(delegate
                {
                    importing = false;
                    importScan = null;
                    if (scan.Unzipped != null) Delete(scan.Unzipped);
                    savesHere = Places.HasAny(Places.Saves);
                    Push();
                    CountSaves();
                    Imported(scan, chosen, replaced, backup, staging, error);
                });
            });
        }

        // What came of the import, to the page and the launcher's log.
        void Imported(SaveScan scan, List<SaveFound> chosen, int replaced, string backup, string staging, Exception error)
        {
            string said = string.Join(", ", chosen.ConvertAll<string>(SaveImport.Said).ToArray());
            if (error == null)
            {
                if (replaced > 0) lastBackup = backup;
                LauncherLog.Write("saves: imported " + said + " from " + SaveImport.Hide(scan.From) +
                                  (replaced > 0 ? "; " + replaced + " of the player's moved to " + SaveImport.Hide(backup) : ""));
                PostPage("saveImport", "ok", true, "count", chosen.Count, "replaced", replaced, "backup", replaced > 0 ? Places.Short(backup) : null,
                         "encrypted", chosen.Exists(delegate (SaveFound f) { return f.Encrypted; }));
                return;
            }
            SaveImportFailed failed = error as SaveImportFailed;
            bool undone = failed == null || failed.Undone;
            if (!undone) lastBackup = backup;
            string result = undone ? "nothing was changed, your saves are as they were"
                                   : "not everything could be put back: your saves that were being replaced are in " + Places.Short(backup) +
                                     ", the copies being imported in " + Places.Short(staging);
            LauncherLog.Write("saves: importing " + said + " failed" + (failed != null ? " " + failed.Step : "") + ": " + SaveImport.Hide(error.Message) + "; " + result);
            PostPage("saveImport", "ok", false, "kind", "error", "undone", undone, "backup", Places.Short(backup), "words", SaveImport.Words(error),
                     "details", ImportDetails(failed != null ? failed.Step : "importing", scan.From, error, result));
        }

        // A failed step's details as one block to copy (for a bug report or the chat): what was asked, the step, .NET's
        // error, what came of it; the player's folders and name taken out.
        static string ImportDetails(string step, string from, Exception error, string result, string doing = "importing saves")
        {
            Exception x = error is SaveImportFailed && error.InnerException != null ? error.InnerException : error;
            StringBuilder b = new StringBuilder();
            b.Append("LARPSLOP ").Append(Build.Version).Append(", ").Append(doing).Append('\n');
            b.Append("From: ").Append(from).Append('\n');
            b.Append("Step: ").Append(step).Append('\n');
            b.Append("Error: ").Append(x.GetType().Name).Append(" 0x").Append(x.HResult.ToString("X8", CultureInfo.InvariantCulture)).Append(": ").Append(x.Message).Append('\n');
            b.Append("Result: ").Append(result);
            return SaveImport.Hide(b.ToString());
        }

        // ---------------------------------------------------------------- the save manager

        string lastSaveZip;                      // the last backup .zip written (Show in folder)

        // The player's saves and the backups counted, off the window's thread (at the start, after a game, an import).
        void CountSaves()
        {
            ThreadPool.QueueUserWorkItem(delegate
            {
                int count = 0, backups = 0;
                DateTime latest = DateTime.MinValue;
                try
                {
                    List<SaveFound> mine = SaveImport.ListInstalled(SaveImport.Root);
                    count = mine.Count;
                    if (count > 0) latest = mine[0].When;
                    backups = SaveImport.ListBackups(SaveImport.Backups).Count + AutoSaves.Files(AutoSaves.Folder).Count;
                }
                catch (Exception e) { LauncherLog.Write("saves: counting them failed: " + SaveImport.Hide(e.Message)); }
                Ui(delegate { saveCount = count; saveLatest = latest; backupCount = backups; Push(); });
            });
        }

        // A save as the page shows it.
        static Dictionary<string, object> SaveOut(SaveFound f)
        {
            Dictionary<string, object> s = new Dictionary<string, object>();
            s["name"] = f.Name;
            s["display"] = f.Display;
            s["when"] = Utc(f.When);
            s["bytes"] = f.Bytes;
            s["encrypted"] = f.Encrypted;
            s["version"] = f.Number;
            return s;
        }

        // "Manage" in Settings, Game, Saves: the player's saves and the backups (savesList), read off the window's thread.
        void SavesList()
        {
            PostPage("savesList", "state", "reading");
            Stoppable job = new Stoppable();
            savesRead = job;
            Func<bool> stop = delegate { return job.Stopped; };
            ThreadPool.QueueUserWorkItem(delegate
            {
                List<object> saves = new List<object>(), backups = new List<object>();
                string error = null;
                int count = 0;
                DateTime latest = DateTime.MinValue;
                try
                {
                    List<SaveFound> mine = SaveImport.ListInstalled(SaveImport.Root, false, stop);
                    count = mine.Count;
                    if (count > 0) latest = mine[0].When;
                    foreach (SaveFound f in mine) saves.Add(SaveOut(f));
                    if (!job.Stopped)
                        foreach (string zip in AutoSaves.Files(AutoSaves.Folder))
                            backups.Add(new { id = Path.GetFileName(zip), when = Utc(File.GetLastWriteTimeUtc(zip)), automatic = true, bytes = new FileInfo(zip).Length });
                    foreach (SaveImport.Backup b in SaveImport.ListBackups(SaveImport.Backups, stop))
                    {
                        Dictionary<string, object> d = new Dictionary<string, object>();
                        d["id"] = b.Id;
                        d["when"] = Utc(b.When.ToUniversalTime());
                        d["saves"] = b.Saves.ConvertAll<object>(delegate (SaveFound f) { return SaveOut(f); });
                        backups.Add(d);
                    }
                }
                catch (Exception e) { error = SaveImport.Words(e); LauncherLog.Write("saves: listing them failed: " + SaveImport.Hide(e.Message)); }
                Ui(delegate
                {
                    if (savesRead == job) savesRead = null;
                    if (job.Stopped) return;                         // (answered by SavesReadStop; what was read is dropped)
                    if (error == null) { saveCount = count; saveLatest = latest; backupCount = backups.Count; Push(); }
                    PostPage("savesList", "ok", error == null, "saves", saves, "backups", backups, "words", error);
                });
            });
        }

        Stoppable savesRead;                     // the save manager's read of the saves on now (savesReadStop)

        // Its Cancel: the read only reads, so it ends where it is, and the page is answered at once as a failed read,
        // `stopped`.
        void SavesReadStop()
        {
            Stoppable job = savesRead;
            if (job == null || !job.Stop()) return;      // (none on, or answered already)
            savesRead = null;
            PostPage("savesList", "ok", false, "stopped", true);
        }

        volatile bool backupStop;                // the backup's Cancel (SaveImport.BackupZip's stop: honoured until the ZIP is in place)

        // "Back up": the player picks where (Documents at first), the saves are packed off the window's thread (saveBackup).
        // Not while the game runs (it writes them) or saves are being imported. Its Cancel (backupStop) is answered when
        // the packing stops, between two files: saveBackup ok false, `stopped`; or ok true when it had finished.
        void BackupSaves()
        {
            if (backingUp || importing || updater.Applying) return;
            // (the refusal's own kind: "moving" while the caches move, "busy" while the game runs)
            if (gameRun != null || cacheMoving) { PostPage("saveBackup", "ok", false, "kind", gameRun != null ? "busy" : "moving"); return; }
            string name;
            using (SaveFileDialog d = new SaveFileDialog())
            {
                d.Title = "Back up your saves";
                d.Filter = "ZIP file (*.zip)|*.zip";
                d.DefaultExt = "zip";
                d.AddExtension = true;
                d.OverwritePrompt = true;
                string dir = store.Text("save_zip_dir", "");
                d.InitialDirectory = dir.Length > 0 && Directory.Exists(dir) ? dir : Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments);
                d.FileName = "larpslop-saves-" + DateTime.Now.ToString("yyyyMMdd-HHmm", CultureInfo.InvariantCulture) + ".zip";
                if (d.ShowDialog(this) != DialogResult.OK) { PostPage("saveBackup", "cancelled", true); return; }
                name = d.FileName;
            }
            store.Set("save_zip_dir", Path.GetDirectoryName(name));
            store.Save();
            backingUp = true;
            backupStop = false;
            Push();
            PostPage("saveBackup", "state", "saving");
            ThreadPool.QueueUserWorkItem(delegate
            {
                int count = 0;
                Exception error = null;
                try { count = SaveImport.BackupZip(SaveImport.Root, name, null, delegate { return backupStop; }); }
                catch (Exception e) { error = e; }
                Ui(delegate
                {
                    backingUp = false;
                    backupStop = false;
                    Push();
                    // (its Cancel, before the ZIP took the old one's place: the fresh file is deleted, the old one kept)
                    if (error is OperationCanceledException)
                    {
                        LauncherLog.Write("saves: the backup to " + SaveImport.Hide(name) + " was stopped; nothing written there");
                        PostPage("saveBackup", "ok", false, "stopped", true);
                        return;
                    }
                    if (error == null)
                    {
                        lastSaveZip = name;
                        long bytes = 0;
                        try { bytes = new FileInfo(name).Length; } catch (Exception) { }
                        LauncherLog.Write("saves: " + count + " backed up to " + SaveImport.Hide(name));
                        PostPage("saveBackup", "ok", true, "count", count, "name", Path.GetFileName(name), "folder", Places.Short(Path.GetDirectoryName(name)), "bytes", bytes);
                        return;
                    }
                    LauncherLog.Write("saves: backing them up to " + SaveImport.Hide(name) + " failed: " + SaveImport.Hide(error.Message));
                    bool none = error is InvalidOperationException;
                    PostPage("saveBackup", "ok", false, "kind", none ? "none" : "error", "words", none ? "" : SaveImport.Words(error),
                             "details", none ? "" : ImportDetails("writing the ZIP", name, error, "no ZIP was left behind; your saves are as they were", "backing up saves"));
                });
            });
        }

        // "Restore" on a backup in the save manager: that backup folder (named strictly, Backups\<yyyyMMdd-HHmmss[-N]>) is
        // looked through like a folder picked for Import, and the page gets saveScan: the same list, the same yes, the
        // same import (which moves the saves it replaces to a new backup first).
        void RestoreBackup(string id)
        {
            if (importing || backingUp || updater.Applying) return;
            if (gameRun != null || busy != null) { PostPage("saveScan", "ok", false, "kind", "busy"); return; }
            if (id.StartsWith("auto-", StringComparison.Ordinal))
            {
                try
                {
                    foreach (string zip in AutoSaves.Files(AutoSaves.Folder))
                        if (Path.GetFileName(zip) == id) { ScanPicked(zip, true); return; }
                }
                catch (Exception e) { LauncherLog.Write("automatic backup restore: " + SaveImport.Hide(e.Message)); }
                PostPage("saveScan", "ok", false, "kind", "gone");
                return;
            }
            string dir = SaveImport.BackupDir(SaveImport.Backups, id);
            if (dir == null) { LauncherLog.Write("saves: a restore was asked for a backup that is not there; nothing done"); PostPage("saveScan", "ok", false, "kind", "gone"); return; }
            ImportDrop();
            importing = true;
            looking = true;          // (as ScanPicked's: Cancel stops it, the window may close)
            lookStop = false;
            Push();
            PostPage("saveScan", "state", "looking", "zip", false);
            ThreadPool.QueueUserWorkItem(delegate
            {
                SaveScan scan = null;
                Exception error = null;
                Stopwatch took = Stopwatch.StartNew();
                try
                {
                    scan = SaveImport.Find(dir, delegate { return lookStop; });
                    if (!scan.Stopped) SaveImport.Compare(scan, SaveImport.Root);
                }
                catch (Exception e) { error = e; }
                long ms = took.ElapsedMilliseconds;
                Ui(delegate { importing = false; looking = false; Push(); Scanned(dir, false, scan, error, ms); });
            });
        }

        // At a start, off the window's thread: a ZIP's saves left unpacked in save-import\zip (up to 1 GB) by a launcher
        // that closed or ended during its look, deleted. save-import\copy stays: an import that could not put everything
        // back names it to the player.
        static readonly object ZipLeftGate = new object();
        static bool zipLeftDone;                 // (under ZipLeftGate) deleted, or a ZIP look came first: its unzip empties the folder
        static void DropZipLeft()
        {
            lock (ZipLeftGate)
            {
                if (!zipLeftDone) Delete(Path.Combine(SaveImport.Staging, "zip"));
                zipLeftDone = true;
            }
        }

        // The last look's unpacked .zip deleted (Cancel, or a new look); not while an import is on.
        void ImportDrop()
        {
            if (importing) return;
            if (importScan != null && importScan.Unzipped != null) Delete(importScan.Unzipped);
            importScan = null;
        }

        void PostPage(string type, params object[] pairs)
        {
            Dictionary<string, object> m = new Dictionary<string, object>();
            m["type"] = type;
            for (int i = 0; i + 1 < pairs.Length; i += 2) m[(string)pairs[i]] = pairs[i + 1];
            if (web != null && web.Ready) web.Post(Json.Write(m));
        }

        // The names in a JSON array from the page (an ArrayList once read); none for anything else.
        static List<string> Names(object v)
        {
            List<string> list = new List<string>();
            System.Collections.IEnumerable e = v as System.Collections.IEnumerable;
            if (e == null || v is string) return list;
            foreach (object o in e) if (o != null) list.Add(Convert.ToString(o, CultureInfo.InvariantCulture));
            return list;
        }

        static string Utc(DateTime t) { return DateTime.SpecifyKind(t, DateTimeKind.Utc).ToString("o", CultureInfo.InvariantCulture); }

        static string Downloads()
        {
            string d = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), "Downloads");
            return Directory.Exists(d) ? d : null;
        }

        // The first of these folders that exists, or null.
        static string Deepest(params string[] dirs)
        {
            foreach (string d in dirs) if (!string.IsNullOrEmpty(d) && Directory.Exists(d)) return d;
            return null;
        }

        static void OpenFolder(string dir)
        {
            if (dir == null) return;
            try { Process.Start("explorer.exe", "\"" + dir + "\""); } catch (Exception) { }
        }

        static void Delete(string dir) { try { if (Directory.Exists(dir)) Directory.Delete(dir, true); } catch (Exception) { } }

        // ---------------------------------------------------------------- the caches

        // The sizes of <cache>\pipelines, \shaders and \dstorage (CacheMove.Measure: links not followed), off the
        // window's thread (Settings asks when it opens, its Refresh, and after a clear, a move, a game). Asked again
        // while one runs (a clear or a move meanwhile): that one's sizes may be old, so it runs once more after.
        void MeasureCaches()
        {
            if (selftest != null) return;
            if (measuring || cacheMoving) { measureAgain = true; return; }
            measuring = true;
            measureAgain = false;
            Push();
            string dir = CacheDir();
            string partial = Partial();
            // (the pipelines where larp keeps them: a folder named in the Extra switches or the game's settings.ini)
            string pipes = PipelinesDir();
            ThreadPool.QueueUserWorkItem(delegate
            {
                CacheMove.Usage u = null;
                string failed = null;
                bool? kept = null;
                try { u = CacheMove.Measure(dir, pipes); }
                catch (Exception e) { failed = Plain(e); LauncherLog.Write("caches: not measured: " + e.Message); }
                try { kept = Kept(pipes, dir, partial); }
                catch (Exception e) { LauncherLog.Write("caches: kept pipelines not looked at: " + e.Message); }
                Ui(delegate
                {
                    measuring = false;
                    if (!SameDir(dir, CacheDir())) sizes = null;          // (another folder now: these are not its sizes)
                    if (measureAgain || !SameDir(dir, CacheDir()) || cacheMoving)
                    {
                        if (!cacheMoving) MeasureCaches(); else Push();   // (a move measures again when it ends)
                        return;
                    }
                    if (u == null)
                    {
                        sizes = null;
                        measureError = "The caches couldn’t be measured: " + failed;
                    }
                    else
                    {
                        sizes = new Dictionary<string, object>();
                        sizes["pipelines"] = u.Bytes["pipelines"];
                        sizes["shaders"] = u.Bytes["shaders"];
                        sizes["dstorage"] = u.Bytes["dstorage"];
                        sizes["images"] = u.Bytes["images"];
                        sizes["total"] = u.Total;
                        measuredLinks = u.Links;
                        measureError = u.Error != null ? "Part of the caches couldn’t be read, so they may be larger than shown." : null;
                        if (u.Error != null) LauncherLog.Write("caches: measured, not all of them read: " + Places.Short(u.Error));
                        measuredAt = Now();
                    }
                    if (kept.HasValue) pipelinesKept = kept.Value;
                    Push();
                });
            });
        }

        // Why the cache folder can't be changed or moved now, or null. `move`: also not while saves are imported or
        // backed up, nor while any larp.exe runs (one started without the launcher may write the caches).
        string CacheChangeBlocked(bool move = false)
        {
            if (cacheMoving) return "Wait until the caches have moved.";
            if (movePlanning) return "Wait until the new folder has been checked.";
            if (gameRun != null) return "Close the game first.";
            if (busy != null) return "Wait until the current job has finished.";
            if (updater.Applying || updater.Moving) return "Wait until LARPSLOP has updated.";
            if (!move) return null;
            if (importing || backingUp) return "Wait until the saves are imported or backed up.";
            Process[] larps = null;
            try { larps = Process.GetProcessesByName("larp"); return larps.Length > 0 ? "larp.exe is running. Close it before moving player data." : null; }
            catch (Exception) { return null; }
            finally { if (larps != null) foreach (Process p in larps) p.Dispose(); }
        }

        // Folders the caches never move into (nor around): the launcher's data, logs and browser data, its own folder
        // and larp.exe's, the game's.
        string[] MoveAvoid(string destination)
        {
            // The portable build's own default cache is intentionally inside the install.
            bool home = Program.PrivateTest && IsDefaultCache(destination) &&
                        SameDir(CacheMove.Real(destination), Path.Combine(CacheMove.Real(AppDomain.CurrentDomain.BaseDirectory), "TestProfile", "cache"));
            return new string[] { Places.Data, Places.Logs, Places.WebViewData, AutoSaves.Folder,
                                  home ? null : AppDomain.CurrentDomain.BaseDirectory,
                                  !home && release != null ? release.Root : null, game != null ? game.Dir : null };
        }

        // Settings, Move: the new folder picked, then checked off the window's thread (CacheMove.Make); the page shows
        // the plan in its confirm (a token names it), or why not.
        void MovePick()
        {
            string blocked = CacheChangeBlocked(true);
            if (blocked != null) { PostPage("cacheMove", "state", "refused", "words", blocked); return; }
            string from = CacheDir();
            string folder = Shell.PickFolder(Handle, "Choose an empty folder to move the caches to", "Move here", null);
            if (folder == null) return;
            blocked = CacheChangeBlocked(true);
            if (blocked == null && !SameDir(from, CacheDir())) blocked = "The cache folder changed meanwhile. Try again.";
            if (blocked != null) { PostPage("cacheMove", "state", "refused", "words", blocked); return; }
            movePlanning = true;
            movePlan = null;
            moveToken = null;
            moveNote = null;
            Push();
            string[] avoid = MoveAvoid(folder);
            ThreadPool.QueueUserWorkItem(delegate
            {
                CacheMove.Plan p;
                try { p = CacheMove.Make(from, folder, avoid, CacheMove.Space); }
                catch (Exception e)
                {
                    LauncherLog.Write("caches: " + Places.Short(folder) + " could not be checked: " + e);
                    p = new CacheMove.Plan();
                    p.Refused = "That folder couldn’t be checked: " + Plain(e);
                }
                Ui(delegate
                {
                    movePlanning = false;
                    string why = p.Refused ?? CacheChangeBlocked(true);
                    if (why == null && !SameDir(from, CacheDir())) why = "The cache folder changed meanwhile. Try again.";
                    if (why != null)
                    {
                        LauncherLog.Write("caches: not moved to " + Places.Short(folder) + ": " + why);
                        PostPage("cacheMove", "state", "refused", "words", why);
                        Push();
                        return;
                    }
                    movePlan = p;
                    moveToken = Guid.NewGuid().ToString("N");
                    PostPage("cacheMove", "state", "confirm", "token", moveToken, "from", Places.Short(p.From), "to", Places.Short(p.To),
                             "bytes", p.Bytes, "files", p.Files.Count, "need", p.Need, "free", p.Free, "after", p.Free - p.Need + CacheMove.Headroom,
                             "drive", Places.DriveOf(p.To), "fromDrive", Places.DriveOf(p.From), "toDefault", IsDefaultCache(p.To),
                             "unfinished", p.Unfinished);
                    Push();
                });
            });
        }

        static bool IsDefaultCache(string dir)
        {
            try { return SameDir(Path.GetFullPath(dir), Path.GetFullPath(Places.DefaultCache)); } catch (Exception) { return false; }
        }

        // The confirm's yes: the plan checked again as the folders are now, then copied, checked, the settings saved,
        // the old copy deleted (CacheMove.Run). Play, Clear, Change, an update and closing the window wait meanwhile
        // (busy "moving").
        void MoveGo(string token)
        {
            CacheMove.Plan asked = movePlan;
            if (string.IsNullOrEmpty(token) || token != moveToken || asked == null) { LauncherLog.Write("caches: a move was asked for a plan that is gone; nothing done"); return; }
            movePlan = null;
            moveToken = null;
            string blocked = CacheChangeBlocked(true);
            if (blocked == null && !SameDir(asked.From, Path.GetFullPath(CacheDir()))) blocked = "The cache folder changed meanwhile. Try again.";
            if (blocked != null) { PostPage("cacheMove", "state", "refused", "words", blocked); return; }
            string from = asked.From, to = asked.To;
            bool toDefault = IsDefaultCache(to);
            string[] avoid = MoveAvoid(to);
            cacheMoving = true;
            moveStop = false;
            cacheError = null;
            moveNote = null;
            busy = Busy("moving");
            busy["what"] = "caches";
            busy["step"] = "checking";
            busy["done"] = 0L;
            busy["of"] = asked.Bytes;
            busy["to"] = Places.Short(to);
            Push();
            LauncherLog.Write("caches: moving " + Places.Short(from) + " to " + Places.Short(to) + ", " + asked.Bytes + " bytes in " + asked.Files.Count + " files");
            Stopwatch took = Stopwatch.StartNew();
            Action<long, long, string> progress = delegate (long done, long of, string step)
            {
                Ui(delegate
                {
                    if (!cacheMoving || busy == null || Str(busy, "stage") != "moving") return;
                    Dictionary<string, object> b = new Dictionary<string, object>(busy);
                    b["step"] = step; b["done"] = done; b["of"] = of;
                    busy = b;
                    Push();
                });
            };
            // (on the move's thread: the settings are the window's, so the save is made there, and waited for)
            Func<string> commit = delegate
            {
                string answer = "The window closed before the new folder was saved. Nothing was moved.";
                try { Invoke((MethodInvoker)delegate { answer = CommitMove(from, to, toDefault); }); }
                catch (Exception e) { LauncherLog.Write("caches: the new folder not saved: " + e); answer = "The new cache folder couldn’t be saved: " + Plain(e); }
                return answer;
            };
            Thread worker = new Thread(delegate ()
            {
                CacheMove.Outcome o;
                try
                {
                    CacheMove.Plan p = CacheMove.Make(from, to, avoid, CacheMove.Space);      // (again: the folders as they are now)
                    if (p.Refused != null) { o = new CacheMove.Outcome(); o.Error = p.Refused; }
                    else o = CacheMove.Run(p, progress, commit, delegate { return moveStop; });
                }
                catch (Exception e)
                {
                    o = new CacheMove.Outcome();
                    o.Error = "The caches couldn’t be moved: " + Plain(e);
                    o.Detail = e.ToString();
                }
                LauncherLog.Write("caches: " + (o.Ok ? "moved to " + Places.Short(to) + " in " + took.ElapsedMilliseconds / 1000 + " s" +
                                                (o.Left != null ? "; the old copy is not all deleted: " + Places.Short(o.Left) : "")
                                              : "not moved: " + o.Error + (o.Undone ? "" : "; part of the copy is left in " + Places.Short(to)) +
                                                (o.Detail != null ? " (" + o.Detail + ")" : "")));
                Ui(delegate
                {
                    cacheMoving = false;
                    if (busy != null && Str(busy, "stage") == "moving") busy = null;
                    sizes = null;
                    string words;
                    if (o.Ok)
                    {
                        cacheError = null;
                        moveNote = o.Left != null ? "The caches moved. Some of the old copy couldn’t be deleted; what is left in " + Places.Short(o.Left) +
                                                    " can be deleted by hand." : null;
                        words = "The caches are in " + Places.Short(to) + " now.";
                        pipelinesKept = Kept(PipelinesDir(), CacheDir(), Partial());
                        PcRecheck();      // (the "disk" row is the new folder's drive)
                    }
                    else
                    {
                        // (a Cancel is no failure: said once, not kept under the caches; a copy left over still is)
                        bool stopped = o.Error == CacheMove.StoppedWords && o.Undone;
                        cacheError = stopped ? null : o.Error + (o.Undone ? "" : " Part of the copy is left in " + Places.Short(to) + "; it can be deleted.");
                        words = stopped ? o.Error : cacheError;
                    }
                    bool wasStopped = !o.Ok && cacheError == null;
                    moveStop = false;
                    PostPage("cacheMove", "state", o.Ok ? "done" : wasStopped ? "stopped" : "failed", "words", words, "note", moveNote ?? "");
                    Push();
                    MeasureCaches();
                });
            });
            worker.IsBackground = true;
            worker.Start();
        }

        // On the window's thread, with the copy whole: the new folder (none: larp's default) saved in the settings,
        // and the pipelines' half-made mark (pipelines_partial) carried over with them. Null when saved; a failed
        // save leaves the settings as they were (Store.Save puts them back).
        string CommitMove(string from, string to, bool toDefault)
        {
            try
            {
                if (!SameDir(from, Path.GetFullPath(CacheDir()))) return "The cache folder changed meanwhile. Nothing was moved.";
                bool partialHere = Partial().Length > 0 && SameDir(Path.GetFullPath(Partial()), from);
                store.Set("cache_dir", toDefault ? null : to);
                if (partialHere) store.Set("pipelines_partial", toDefault ? Places.DefaultCache : to);
                if (!store.Save()) return (store.LastError ?? "The settings couldn’t be saved.") + " Nothing was moved.";
                return null;
            }
            catch (Exception e) { LauncherLog.Write("caches: the new folder not saved: " + e); return "The new cache folder couldn’t be saved: " + Plain(e); }
        }

        // "Clear pipelines" (<cache>\pipelines) or "Clear shaders" (<cache>\shaders), after its confirm, while nothing
        // runs; the next start compiles them again.
        void ClearCache(string what, bool confirmed)
        {
            if (!confirmed) { LauncherLog.Write("clearing the " + what + " was asked without its confirm; nothing deleted"); return; }
            if (busy != null) { LauncherLog.Write("clearing the " + what + ": refused, " + Str(busy, "stage") + " is on"); return; }
            string elsewhere = what == "pipelines" ? PipelinesKeptElsewhere(PipelinesDir(), CacheDir()) : null;
            if (elsewhere != null) { cacheError = elsewhere; LauncherLog.Write("clearing the pipelines: refused, " + elsewhere); Push(); return; }
            busy = Busy("clearing");
            busy["what"] = what;
            cacheError = null;
            Push();
            string cacheAt = CacheDir(), dir = Path.Combine(cacheAt, what);
            bool isDefault = IsDefaultCache(cacheAt);
            string[] avoid = MoveAvoid(cacheAt);
            ThreadPool.QueueUserWorkItem(delegate
            {
                string detail, error = ClearPart(cacheAt, what, isDefault, avoid, out detail);
                LauncherLog.Write(error == null ? "cleared the " + what + ": " + Places.Short(dir)
                                                : "clearing the " + what + " in " + Places.Short(cacheAt) + ": " + error + (detail != null ? " (" + detail + ")" : ""));
                Ui(delegate
                {
                    busy = null;
                    cacheError = error;
                    sizes = null;
                    // (no pipelines left there: none half made either)
                    if (what == "pipelines" && error == null && SameDir(Partial(), cacheAt)) { store.Set("pipelines_partial", null); store.Save(); }
                    Push();
                    MeasureCaches();
                });
            });
        }
    }
}
