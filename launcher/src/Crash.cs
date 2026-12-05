// LARPSLOP launcher: its own log (launcher.log beside the session logs) and what happens when its code fails.
// An error on the window's thread is written to the log and shown in LARPSLOP's own dialog, and the window goes
// on; .NET's "unhandled exception" dialog is never shown (a WebView2 call on activation can raise one).
//
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace LarpSlop
{
    // %LOCALAPPDATA%\larpslop\logs\launcher.log: one line per event, the launcher's own (not a session's). Kept under
    // 1 MB: the older half moves to launcher.old.log.
    static class LauncherLog
    {
        static readonly object gate = new object();
        public static string PathOf { get { return Path.Combine(Places.Logs, "launcher.log"); } }

        public static void Write(string text)
        {
            lock (gate)
            {
                try
                {
                    Directory.CreateDirectory(Places.Logs);
                    string path = PathOf;
                    FileInfo f = new FileInfo(path);
                    if (f.Exists && f.Length > (1 << 20))
                    {
                        string old = Path.Combine(Places.Logs, "launcher.old.log");
                        if (File.Exists(old)) File.Delete(old);
                        File.Move(path, old);
                    }
                    File.AppendAllText(path, DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss.fff", CultureInfo.InvariantCulture) + "  " + text + Environment.NewLine, new UTF8Encoding(false));
                }
                catch (Exception) { }
            }
        }
    }

    static class Crash
    {
        public static bool Quiet;                  // the self-test: logged, never shown
        static DateTime lastShown;
        static string lastText;
        static int showing;

        public static void Install()
        {
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
            Application.ThreadException += delegate (object sender, ThreadExceptionEventArgs e) { OnError(e.Exception, false); };
            AppDomain.CurrentDomain.UnhandledException += delegate (object sender, UnhandledExceptionEventArgs e)
            {
                OnError(e.ExceptionObject as Exception, e.IsTerminating);
            };
        }

        // `ending`: the runtime ends the process after this (an error off the window's thread).
        public static void OnError(Exception e, bool ending)
        {
            string text = e == null ? "an error with no details" : e.ToString();
            LauncherLog.Write((ending ? "ERROR (the launcher has to close): " : "ERROR (the window goes on): ") + text);
            if (Quiet) return;
            // the same error again within 5 s (a loop of window messages): logged, not shown again
            if (!ending && text == lastText && (DateTime.Now - lastShown).TotalSeconds < 5) return;
            if (Interlocked.Exchange(ref showing, 1) == 1) return;
            try
            {
                lastText = text; lastShown = DateTime.Now;
                using (ErrorBox box = new ErrorBox(e, ending)) box.ShowDialog();
            }
            catch (Exception) { }
            finally { Interlocked.Exchange(ref showing, 0); lastShown = DateTime.Now; }
        }
    }

    // LARPSLOP's own dialog: what happened in a sentence, where the details are, and the way on.
    class ErrorBox : Form
    {
        static readonly Color Ground = Color.FromArgb(0x08, 0x09, 0x18), Ink = Color.FromArgb(0xf4, 0xf1, 0xec),
                              Muted = Color.FromArgb(0xc5, 0xc3, 0xc2), Field = Color.FromArgb(0x19, 0x1a, 0x28);

        public ErrorBox(Exception e, bool ending)
        {
            Text = "LARPSLOP";
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = MinimizeBox = false;
            ShowInTaskbar = ending;
            StartPosition = FormStartPosition.CenterScreen;
            BackColor = Ground;
            ForeColor = Ink;
            Font = new Font("Segoe UI", 10f);
            AutoScaleMode = AutoScaleMode.Dpi;
            ClientSize = new Size(520, 300);
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch (Exception) { }

            Label head = new Label { AutoSize = false, Location = new Point(24, 20), Size = new Size(472, 28), Font = new Font("Segoe UI Semibold", 13f), ForeColor = Ink };
            head.Text = ending ? "LARPSLOP has to close" : "Something in LARPSLOP's window went wrong";
            Label lead = new Label { AutoSize = false, Location = new Point(24, 54), Size = new Size(472, 60), ForeColor = Muted };
            lead.Text = ending
                ? "An error it cannot go on from. A running game is not affected. The details are in launcher.log in the logs folder."
                : "The window goes on, and a running game is not affected. The details are in launcher.log in the logs folder.";
            TextBox details = new TextBox
            {
                Multiline = true, ReadOnly = true, ScrollBars = ScrollBars.Vertical, BorderStyle = BorderStyle.None,
                Location = new Point(24, 120), Size = new Size(472, 110), BackColor = Field, ForeColor = Muted,
                Font = new Font("Consolas", 8.5f), Text = e == null ? "(no details)" : e.GetType().Name + ": " + e.Message + "\r\n" + e.StackTrace
            };
            Button open = Btn("Open the logs folder", new Point(24, 248), 170);
            open.Click += delegate
            {
                try { Process.Start("explorer.exe", File.Exists(LauncherLog.PathOf) ? "/select,\"" + LauncherLog.PathOf + "\"" : "\"" + Places.Logs + "\""); } catch (Exception) { }
            };
            Button go = Btn(ending ? "Close" : "Keep going", new Point(376, 248), 120);
            go.DialogResult = DialogResult.OK;
            AcceptButton = go; CancelButton = go;
            Controls.AddRange(new Control[] { head, lead, details, open, go });
            Shown += delegate { go.Focus(); };
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            try { Shell.DarkTitleBar(Handle, Ground, Ink); } catch (Exception) { }
        }

        Button Btn(string text, Point at, int width)
        {
            Button b = new Button { Text = text, Location = at, Size = new Size(width, 34), FlatStyle = FlatStyle.Flat, BackColor = Field, ForeColor = Ink, UseVisualStyleBackColor = false };
            b.FlatAppearance.BorderColor = Color.FromArgb(0x3a, 0x52, 0x57);
            return b;
        }
    }
}
