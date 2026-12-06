// LARPSLOP launcher: the session logs. The list of past sessions (with each one's figures and cause from its end
// line), the tail of the one the LOG tab follows, the export (one .zip with the log, larp's crash log and stall
// reports, the launcher's settings and a summary of the PC), and the redaction that takes the player's name and
// folders out of it, with its self-tests.
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Management;
using System.Text;
using System.Text.RegularExpressions;
using Microsoft.Win32;

namespace LarpSlop
{
    // The game sessions' logs (larpslop-<yyyyMMdd-HHmmss>.log, the last 8 kept).
    static class Sessions
    {
        public const string Prefix = "larpslop-";
        // (group 5: the figures and the cause after <how>, Tail)
        static readonly Regex EndLine = new Regex(@"^# LARPSLOP: ended (\S+) after (\d+) s, code (\S+), (\w+)([^\r\n]*)", RegexOptions.Multiline);
        static readonly CultureInfo Inv = CultureInfo.InvariantCulture;

        // The line the launcher writes at the end of a session's log: when, how long, the exit code, how it ended.
        public static string Footer(double seconds, string code, string how)
        {
            return string.Format(CultureInfo.InvariantCulture, "# LARPSLOP: ended {0} after {1:0} s, code {2}, {3}",
                DateTime.UtcNow.ToString("o", CultureInfo.InvariantCulture), seconds, code, how);
        }

        // ...and after <how>, what the session's output said (SessionStats), so the list and Play read it without
        // the log: the figures
        //   "; play <s>; fps <n>; cap <fps>; at-cap <%>; median <ms>; p99 <ms>; longest <ms>; dropped <n>;
        //    dropped-pct <%>; frames <n>; card-mb <MB>; shared-mb <MB>; card <name>"     (a figure not known is left out)
        // or "; stats none" (under 30 s of play), then "; cause <id>[; reason <code>][; module <dll>][; line <line>]"
        // or "; cause none". The line comes last and runs to the end of the line.
        //   # LARPSLOP: ended 2026-12-05T10:30:00.0000000Z after 1800 s, code 0x887A0005, crashed; play 1760;
        //   fps 29.07; cap 30; at-cap 69.8; median 34; p99 49.5; longest 120.4; dropped 372; dropped-pct 12.5;
        //   frames 51153; card <name>; cause gpu-removed; reason 0x887A0006; line larp: host GPU failure: ...
        // (one line in the log). The launchers before the frame-rate cap was a setting wrote "at30 <%>" in place of
        // "cap <fps>; at-cap <%>": read as the 30 fps cap.
        public static string Footer(double seconds, string code, string how, SessionFigures figures, SessionCause cause)
        {
            return Footer(seconds, code, how) + Tail(figures, cause);
        }

        static string Tail(SessionFigures f, SessionCause c)
        {
            StringBuilder s = new StringBuilder();
            if (f == null) s.Append("; stats none");
            else
            {
                s.Append("; play ").Append(f.PlaySeconds.ToString(Inv));
                s.Append("; fps ").Append(f.FpsAvg.ToString("0.##", Inv));
                s.Append("; cap ").Append(f.Cap.ToString(Inv));
                s.Append("; at-cap ").Append(f.AtCapPct.ToString("0.#", Inv));
                if (f.Median.HasValue) s.Append("; median ").Append(f.Median.Value.ToString("0.#", Inv));
                if (f.P99.HasValue) s.Append("; p99 ").Append(f.P99.Value.ToString("0.#", Inv));
                if (f.Longest.HasValue) s.Append("; longest ").Append(f.Longest.Value.ToString("0.#", Inv));
                if (f.DroppedMax.HasValue) s.Append("; dropped ").Append(f.DroppedMax.Value.ToString(Inv));
                if (f.DroppedPct.HasValue) s.Append("; dropped-pct ").Append(f.DroppedPct.Value.ToString("0.#", Inv));
                s.Append("; frames ").Append(f.Frames.ToString(Inv));
                if (f.CardMbPeak.HasValue) s.Append("; card-mb ").Append(f.CardMbPeak.Value.ToString(Inv));
                if (f.SharedMbPeak.HasValue) s.Append("; shared-mb ").Append(f.SharedMbPeak.Value.ToString(Inv));
                if (!string.IsNullOrEmpty(f.Card)) s.Append("; card ").Append(Field(f.Card));
            }
            if (c == null) s.Append("; cause none");
            else
            {
                s.Append("; cause ").Append(Field(c.Id));
                if (c.Reason != null) s.Append("; reason ").Append(Field(c.Reason));
                if (c.Module != null) s.Append("; module ").Append(Field(c.Module));
                if (c.Line != null) s.Append("; line ").Append(OneLine(c.Line));
            }
            return s.ToString();
        }

        // A value inside the tail: one line, no ';'.
        static string Field(string v) { return OneLine(v).Replace(";", ","); }

        static string OneLine(string v)
        {
            StringBuilder b = new StringBuilder(v.Length);
            foreach (char ch in v) b.Append(ch < ' ' ? ' ' : ch);
            return b.ToString().Trim();
        }

        // A session's end line, read.
        public class End
        {
            public string At, Code, How;
            public double Seconds;
            public bool Measured;                // this launcher's line: Figures and Cause are what it wrote
            public SessionFigures Figures;
            public SessionCause Cause;
        }

        // The end line in `text` (a log's last few KB), or null.
        public static End ReadEnd(string text)
        {
            Match m = EndLine.Match(text ?? "");
            if (!m.Success) return null;
            End e = new End();
            e.At = m.Groups[1].Value;
            e.Seconds = double.Parse(m.Groups[2].Value, Inv);
            e.Code = m.Groups[3].Value;
            e.How = m.Groups[4].Value;
            e.Measured = ReadTail(m.Groups[5].Value, out e.Figures, out e.Cause);
            return e;
        }

        // What Tail wrote, read back; false for an end line without it (no "; cause ").
        static bool ReadTail(string tail, out SessionFigures f, out SessionCause c)
        {
            f = null; c = null;
            tail = (tail ?? "").TrimEnd();
            int at = tail.IndexOf("; line ", StringComparison.Ordinal);
            string head = at >= 0 ? tail.Substring(0, at) : tail;
            Dictionary<string, string> v = new Dictionary<string, string>();
            foreach (string part in head.Split(new string[] { "; " }, StringSplitOptions.RemoveEmptyEntries))
            {
                int sp = part.IndexOf(' ');
                if (sp > 0) v[part.Substring(0, sp)] = part.Substring(sp + 1).Trim();
            }
            string cause;
            if (!v.TryGetValue("cause", out cause)) return false;
            if (cause != "none")
            {
                c = new SessionCause();
                c.Id = cause;
                c.Reason = Text(v, "reason");
                c.Module = Text(v, "module");
                c.Line = at >= 0 ? tail.Substring(at + 7) : null;
            }
            if (v.ContainsKey("play"))
            {
                f = new SessionFigures();
                f.PlaySeconds = Whole(v, "play") ?? 0;
                f.FpsAvg = Real(v, "fps") ?? 0;
                long? cap = Whole(v, "cap");
                f.Cap = cap.HasValue && cap.Value >= 1 && cap.Value <= 1000 ? (int)cap.Value : SessionStats.CapUnsaid;
                f.AtCapPct = Real(v, "at-cap") ?? Real(v, "at30") ?? 0;
                f.Median = Real(v, "median");
                f.P99 = Real(v, "p99");
                f.Longest = Real(v, "longest");
                f.DroppedMax = Whole(v, "dropped");
                f.DroppedPct = Real(v, "dropped-pct");
                f.Frames = Whole(v, "frames") ?? 0;
                f.CardMbPeak = Whole(v, "card-mb");
                f.SharedMbPeak = Whole(v, "shared-mb");
                f.Card = Text(v, "card");
            }
            return true;
        }

        static string Text(Dictionary<string, string> v, string key) { string s; return v.TryGetValue(key, out s) && s.Length > 0 ? s : null; }
        static long? Whole(Dictionary<string, string> v, string key)
        {
            string s; long n;
            return v.TryGetValue(key, out s) && long.TryParse(s, NumberStyles.Integer, Inv, out n) ? (long?)n : null;
        }
        static double? Real(Dictionary<string, string> v, string key)
        {
            string s; double n;
            return v.TryGetValue(key, out s) && double.TryParse(s, NumberStyles.Float, Inv, out n) ? (double?)n : null;
        }

        // An end line's code ("0", "1", "0x887A0005") as the exit code, or null.
        public static int? CodeOf(string code)
        {
            if (string.IsNullOrEmpty(code)) return null;
            uint u; int i;
            if (code.StartsWith("0x", StringComparison.OrdinalIgnoreCase))
                return uint.TryParse(code.Substring(2), NumberStyles.HexNumber, Inv, out u) ? (int?)unchecked((int)u) : null;
            return int.TryParse(code, NumberStyles.Integer, Inv, out i) ? (int?)i : null;
        }

        // A session whose end line is missing (the launcher was closed while the game ran) or has no figures: its
        // figures and cause from the log itself, read once per launcher run (a log that grows is read again).
        static readonly Dictionary<string, object[]> measured = new Dictionary<string, object[]>();

        static void Measure(string path, FileInfo fi, int? code, string how, out SessionFigures f, out SessionCause c)
        {
            f = null; c = null;
            string key = path + "|" + fi.Length + "|" + fi.LastWriteTimeUtc.Ticks + "|" + how + "|" + code;
            object[] got;
            lock (measured) if (measured.TryGetValue(key, out got)) { f = (SessionFigures)got[0]; c = (SessionCause)got[1]; return; }
            try
            {
                string exe = Store.Load().GameExe();
                SessionStats s = SessionStats.OfLog(path, Redact.Who.Here(exe != null ? Path.GetDirectoryName(exe) : null));
                f = s.Figures();
                c = s.CauseOf(code, how);
            }
            catch (Exception) { f = null; c = null; }
            lock (measured) measured[key] = new object[] { f, c };
        }

        // A log the page may ask for: a session's, by its file name in the logs folder only.
        public static string PathOf(string id)
        {
            if (string.IsNullOrEmpty(id)) return null;
            if (Regex.IsMatch(id, @"^larpslop-\d{8}-\d{6}\.log$")) return Path.Combine(Places.Logs, id);
            return null;
        }

        public static DateTime? StartOf(string id)
        {
            Match m = Regex.Match(id ?? "", @"^larpslop-(\d{8}-\d{6})\.log$");
            DateTime t;
            if (m.Success && DateTime.TryParseExact(m.Groups[1].Value, "yyyyMMdd-HHmmss", CultureInfo.InvariantCulture, DateTimeStyles.AssumeLocal, out t)) return t;
            return null;
        }

        // Newest first. `running`: the id of the session that is on now.
        public static List<object> List(string running)
        {
            List<object> list = new List<object>();
            try
            {
                if (!Directory.Exists(Places.Logs)) return list;
                string[] files = Directory.GetFiles(Places.Logs, Prefix + "*.log");
                Array.Sort(files, StringComparer.Ordinal);
                Array.Reverse(files);
                for (int i = 0; i < files.Length && list.Count < 8; i++)
                {
                    string id = Path.GetFileName(files[i]);
                    DateTime? start = StartOf(id);
                    if (start == null) continue;
                    Dictionary<string, object> d = new Dictionary<string, object>();
                    d["id"] = id;
                    d["kind"] = "game";
                    d["start"] = start.Value.ToUniversalTime().ToString("o", CultureInfo.InvariantCulture);
                    FileInfo fi = new FileInfo(files[i]);
                    d["bytes"] = fi.Length;
                    // stats: SessionFigures.ToJson() or null; cause: SessionCause.ToJson() or null
                    SessionFigures figures = null;
                    SessionCause cause = null;
                    if (id == running) { d["how"] = "running"; }
                    else
                    {
                        End end = ReadEnd(TailText(files[i], 4096));
                        if (end != null)
                        {
                            d["seconds"] = end.Seconds;
                            d["code"] = end.Code;
                            d["how"] = end.How;
                            if (end.Measured) { figures = end.Figures; cause = end.Cause; }
                            else Measure(files[i], fi, CodeOf(end.Code), end.How, out figures, out cause);
                        }
                        else
                        {
                            // no end line: the launcher was closed while the game ran
                            d["how"] = "unknown";
                            d["seconds"] = Math.Max(0, (fi.LastWriteTime - start.Value).TotalSeconds);
                            Measure(files[i], fi, null, "unknown", out figures, out cause);
                        }
                    }
                    d["stats"] = figures != null ? figures.ToJson() : null;
                    d["cause"] = cause != null ? cause.ToJson() : null;
                    list.Add(d);
                }
            }
            catch (Exception) { }
            return list;
        }

        static string TailText(string path, int bytes)
        {
            try
            {
                using (FileStream f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    long from = Math.Max(0, f.Length - bytes);
                    f.Seek(from, SeekOrigin.Begin);
                    byte[] buf = new byte[f.Length - from];
                    int got = f.Read(buf, 0, buf.Length);
                    return Encoding.UTF8.GetString(buf, 0, got);
                }
            }
            catch (Exception) { return ""; }
        }
    }

    // Reads what was added to a log since the last read, line by line (the file stays open for writing elsewhere).
    class Tail
    {
        public readonly string Id, File_;
        long offset;
        readonly Decoder decoder = new UTF8Encoding(false).GetDecoder();
        readonly StringBuilder partial = new StringBuilder();
        public const int LongestLine = 2000;

        public Tail(string id, string path) { Id = id; File_ = path; }

        // Up to `max` whole lines; `more` when there is more to read now.
        public List<string> Read(int max, out bool more)
        {
            List<string> lines = new List<string>();
            more = false;
            try
            {
                using (FileStream f = new FileStream(File_, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    if (f.Length < offset) { offset = 0; partial.Length = 0; }    // the file was made again
                    f.Seek(offset, SeekOrigin.Begin);
                    byte[] buf = new byte[64 * 1024];
                    char[] chars = new char[buf.Length + 4];
                    while (lines.Count < max)
                    {
                        int got = f.Read(buf, 0, buf.Length);
                        if (got <= 0) break;
                        offset += got;
                        int n = decoder.GetChars(buf, 0, got, chars, 0);
                        for (int i = 0; i < n; i++)
                        {
                            char c = chars[i];
                            if (c == '\n')
                            {
                                if (partial.Length > 0 && partial[partial.Length - 1] == '\r') partial.Length--;
                                lines.Add(partial.ToString());
                                partial.Length = 0;
                            }
                            else if (partial.Length < LongestLine) partial.Append(c);
                            else if (partial.Length == LongestLine) partial.Append('…');
                        }
                    }
                    more = offset < f.Length;
                }
            }
            catch (Exception) { }
            return lines;
        }
    }

    // Takes the player's name and folders out of a text, for a log that leaves the PC.
    //   the Windows user name and the computer name  ->  <user>, <pc>   (whole words, any case)
    //   %LOCALAPPDATA%\larpslop\..., \larp\...        ->  kept below it (the launcher's folders, larp's cache)
    //   a path in the game's folder                   ->  kept (with %USERPROFILE% for the profile part)
    //   any other drive or network path               ->  <folder> (its file name goes too)
    static class Redact
    {
        public class Who
        {
            public string User, Machine, Profile, LocalAppData, GameDir;

            public static Who Here(string gameDir)
            {
                Who w = new Who();
                w.User = Environment.UserName;
                w.Machine = Environment.MachineName;
                w.Profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
                w.LocalAppData = Places.LocalAppData;
                w.GameDir = gameDir;
                return w;
            }
        }

        // A drive path (C:\ or C:/), or a network path (\\server\share); folder names may hold spaces, the last part not.
        static readonly Regex PathRx = new Regex(
            @"(?:(?<![A-Za-z0-9])[A-Za-z]:|\\\\[^\\/\s""'<>|*?:]+)[\\/](?:[^\\/\r\n""'<>|*?:]+[\\/])*[^\\/\s""'<>|*?:,;()\[\]]*",
            RegexOptions.CultureInvariant);

        public static string Text(string text, Who w)
        {
            if (string.IsNullOrEmpty(text)) return text;
            string s = PathRx.Replace(text, delegate (Match m) { return OnePath(m.Value, w); });
            s = Word(s, w.User, "<user>");
            s = Word(s, w.Machine, "<pc>");
            return s;
        }

        static string Word(string s, string name, string placeholder)
        {
            if (string.IsNullOrEmpty(name) || name.Length < 2) return s;
            return Regex.Replace(s, @"(?<![A-Za-z0-9_])" + Regex.Escape(name) + @"(?![A-Za-z0-9_])", placeholder, RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        }

        static string Clean(string p) { return (p ?? "").Replace('/', '\\').TrimEnd('\\'); }

        // `path` under `dir` (a whole folder name, any case): the rest, starting with \ (or ""); else null.
        static string Under(string path, string dir)
        {
            dir = Clean(dir);
            if (dir.Length == 0) return null;
            if (!path.StartsWith(dir, StringComparison.OrdinalIgnoreCase)) return null;
            if (path.Length == dir.Length) return "";
            return path[dir.Length] == '\\' ? path.Substring(dir.Length) : null;
        }

        // The folders in %LOCALAPPDATA% whose paths are kept: the launcher's (Places.Home) and larp's default cache.
        static readonly string[] Own = { "larpslop", "larp" };

        static string OnePath(string raw, Who w)
        {
            string p = raw.Replace('/', '\\');
            string prefix = "";
            if (p.StartsWith(@"\\?\")) { prefix = @"\\?\"; p = p.Substring(4); }
            string rest;
            if ((rest = Under(p, w.GameDir)) != null)
            {
                string game = Clean(w.GameDir), profile = Clean(w.Profile);
                string inProfile = profile.Length > 0 ? Under(game, profile) : null;
                return prefix + (inProfile != null ? "%USERPROFILE%" + inProfile : game) + rest;
            }
            foreach (string own in Own)
                if ((rest = Under(p, Path.Combine(Clean(w.LocalAppData), own))) != null) return prefix + @"%LOCALAPPDATA%\" + own + rest;
            // (No file names either: a name like "notes for X.txt" can say who they are.)
            return prefix + "<folder>";
        }

        // The self-tests (larpslop.exe --selftest runs them): a made-up player, never this PC's.
        public static int SelfTest(List<string> failures, out int total)
        {
            Who a = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"D:\Games\Copy One" };
            Who b = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"C:\Users\avery\Games\Copy" };
            object[][] cases = {
                new object[] { a, @"log at C:\Users\avery\AppData\Local\larpslop\logs\a.log", @"log at %LOCALAPPDATA%\larpslop\logs\a.log" },
                new object[] { a, @"cache C:\Users\avery\AppData\Local\larp\cache\pipelines", @"cache %LOCALAPPDATA%\larp\cache\pipelines" },
                new object[] { a, @"C:\Users\avery\AppData\Local\larpish\a.txt", @"<folder>" },
                new object[] { a, @"open C:\Users\avery\Documents\notes.txt now", @"open <folder> now" },
                new object[] { a, @"c:/users/AVERY/Desktop/x", @"<folder>" },
                new object[] { a, @"D:\Games\Copy One\game.exe started", @"D:\Games\Copy One\game.exe started" },
                new object[] { a, @"D:\Games\Other\a.bin", @"<folder>" },
                new object[] { a, @"D:\Games\Copy One Extra\a.bin", @"<folder>" },
                new object[] { a, "hello avery, and Avery. averything stays", "hello <user>, and <user>. averything stays" },
                new object[] { a, "on DESKTOP-K7Q2 at 10:00", "on <pc> at 10:00" },
                new object[] { a, @"\\nas\share\dir\f.txt", @"<folder>" },
                new object[] { a, "\"C:\\Users\\avery\\x y\\z.dll\" loaded", "\"<folder>\" loaded" },
                new object[] { a, @"E:\work\build\target\release\larp.exe run", @"<folder> run" },
                new object[] { a, "pipeline 12 ab: compile took over 60 s", "pipeline 12 ab: compile took over 60 s" },
                new object[] { a, @"C:\Users\avery\AppData\Local\Temp\q.txt", @"<folder>" },
                new object[] { a, @"\\?\C:\Users\avery\a.txt", @"\\?\<folder>" },
                new object[] { b, @"C:\Users\avery\Games\Copy\x.exe", @"%USERPROFILE%\Games\Copy\x.exe" },
                new object[] { a, "file:///C:/Users/avery/page.html#x", "file:///<folder>" },
                new object[] { a, @"loaded C:\Windows\System32\amdxc64.dll at 0x7ff", @"loaded <folder> at 0x7ff" },
                new object[] { a, "LARP_CACHE_DIR=F:\\caches\\one LARP_LOG=info", "LARP_CACHE_DIR=<folder> LARP_LOG=info" },
                new object[] { a, "at 12:30:01 the 0x1c: ok", "at 12:30:01 the 0x1c: ok" },
            };
            int passed = 0;
            foreach (object[] c in cases)
            {
                string got = Text((string)c[1], (Who)c[0]);
                if (got == (string)c[2]) passed++;
                else failures.Add("redact \"" + c[1] + "\" gave \"" + got + "\", wanted \"" + c[2] + "\"");
            }
            total = cases.Length;
            return passed;
        }
    }

    // One .zip for a bug report: the session's log, larp's crash log for the game and its stall reports (when there
    // are), the launcher's settings, a summary of the PC.
    static class Export
    {
        public static void Zip(string target, string logPath, string logName, GameInfo game, bool hide)
        {
            Redact.Who who = Redact.Who.Here(game != null ? game.Dir : null);
            Func<string, string> clean = delegate (string t) { return hide ? Redact.Text(t, who) : t; };
            string tmp = target + ".tmp";
            using (FileStream f = new FileStream(tmp, FileMode.Create, FileAccess.Write))
            using (ZipArchive zip = new ZipArchive(f, ZipArchiveMode.Create))
            {
                // the log, line by line (it may be large); the game's title id from its "title  <id>, storage" line
                string titleId = null;
                ZipArchiveEntry log = zip.CreateEntry(logName, CompressionLevel.Optimal);
                using (StreamWriter w = new StreamWriter(log.Open(), new UTF8Encoding(false)))
                using (FileStream src = new FileStream(logPath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (StreamReader r = new StreamReader(src, Encoding.UTF8))
                {
                    string line;
                    while ((line = r.ReadLine()) != null)
                    {
                        if (titleId == null) titleId = SessionStats.TitleId(line);
                        w.WriteLine(clean(line));
                    }
                }
                // larp appends every crash report, panic and host GPU failure to <data dir>\<title id>\crashes.log
                // (apps\larp\src\run.rs), and what its threads wait for when the title makes no frame for 20 s to
                // <data dir>\stalls.log (crates\larp-gpu\src\stall.rs); the data dir is the one Switches.ForRun passes as
                // LARP_DATA_DIR
                bool crashes = titleId != null && CopyLines(zip, "crashes.log", Path.Combine(Places.Data, titleId, "crashes.log"), clean);
                bool stalls = CopyLines(zip, "stalls.log", Path.Combine(Places.Data, "stalls.log"), clean);
                Text(zip, "settings.json", clean(Settings()));
                Text(zip, "pc.txt", clean(PcSummary(game)));
                Text(zip, "README.txt",
                    "Made by LARPSLOP " + Build.Version + " on " + DateTime.Now.ToString("yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture) + ".\r\n" +
                    (crashes ? "crashes.log is larp's own crash log for this game: the crash reports of every session, oldest first.\r\n" : "") +
                    (stalls ? "stalls.log is larp's report of each time the game made no frame for 20 s: what its threads waited for, oldest first.\r\n" : "") +
                    (hide ? "The Windows user name, the computer name and folders outside the game's folder are replaced with <user>, <pc> and <folder>.\r\n"
                          : "Nothing was hidden: user name, computer name and folders are as they were.\r\n"));
            }
            if (File.Exists(target)) File.Delete(target);
            File.Move(tmp, target);
        }

        // A file that may still be open for writing, line by line into the zip; false when it is not there.
        static bool CopyLines(ZipArchive zip, string name, string path, Func<string, string> clean)
        {
            bool made = false;
            try
            {
                if (!File.Exists(path)) return false;
                using (FileStream src = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (StreamReader r = new StreamReader(src, Encoding.UTF8))
                {
                    ZipArchiveEntry e = zip.CreateEntry(name, CompressionLevel.Optimal);
                    made = true;
                    using (StreamWriter w = new StreamWriter(e.Open(), new UTF8Encoding(false)))
                    {
                        string line;
                        while ((line = r.ReadLine()) != null) w.WriteLine(clean(line));
                    }
                }
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            return made;
        }

        static void Text(ZipArchive zip, string name, string text)
        {
            using (StreamWriter w = new StreamWriter(zip.CreateEntry(name, CompressionLevel.Optimal).Open(), new UTF8Encoding(false))) w.Write(text);
        }

        static string Settings()
        {
            try { return File.Exists(Places.SettingsFile) ? File.ReadAllText(Places.SettingsFile, Encoding.UTF8).Trim() + "\n" : "null\n"; }
            catch (Exception) { return "null\n"; }
        }

        // Card, driver, memory, Windows build, the game's and the launcher's versions.
        public static string PcSummary(GameInfo game)
        {
            StringBuilder s = new StringBuilder();
            ThisPc pc = null;
            try { pc = ThisPc.Look(); } catch (Exception) { }
            string card = pc != null && pc.Gpu.Length > 0 ? pc.Gpu + string.Format(CultureInfo.InvariantCulture, ", {0:0} GB", pc.Vram) : "not found";
            s.AppendLine("Launcher:  LARPSLOP " + Build.Version);
            s.AppendLine("Game:      version " + (game != null && game.Version.Length > 0 ? game.Version : "unknown"));
            s.AppendLine("Card:      " + card);
            s.AppendLine("Driver:    " + Driver(pc != null ? pc.Gpu : ""));
            s.AppendLine("Memory:    " + (pc != null && pc.Ram > 0 ? string.Format(CultureInfo.InvariantCulture, "{0:0} GB", pc.Ram) : "unknown"));
            s.AppendLine("Processor: " + (pc != null ? pc.Threads + " threads" : "unknown"));
            s.AppendLine("Monitor:   " + (pc != null && pc.Width > 0 ? pc.Width + " x " + pc.Height + (pc.Hz > 1 ? ", " + pc.Hz + " Hz" : "") : "unknown"));
            s.AppendLine("Windows:   " + WindowsBuild());
            return s.ToString();
        }

        static string Driver(string gpu)
        {
            try
            {
                using (ManagementObjectSearcher q = new ManagementObjectSearcher("SELECT Name, DriverVersion FROM Win32_VideoController"))
                {
                    string any = null;
                    foreach (ManagementBaseObject o in q.Get())
                    {
                        string name = Convert.ToString(o["Name"]), ver = Convert.ToString(o["DriverVersion"]);
                        if (string.IsNullOrEmpty(ver)) continue;
                        if (gpu.Length > 0 && string.Equals(name, gpu, StringComparison.OrdinalIgnoreCase)) return ver;
                        if (any == null) any = ver + " (" + name + ")";
                    }
                    return any ?? "unknown";
                }
            }
            catch (Exception) { return "unknown"; }
        }

        static string WindowsBuild()
        {
            try
            {
                using (RegistryKey k = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion"))
                {
                    if (k == null) return "unknown";
                    string build = Convert.ToString(k.GetValue("CurrentBuild"));
                    object ubr = k.GetValue("UBR");
                    string display = Convert.ToString(k.GetValue("DisplayVersion"));
                    int b;
                    string name = int.TryParse(build, out b) && b >= 22000 ? "Windows 11" : "Windows 10";
                    return name + (display.Length > 0 ? " " + display : "") + ", build " + build + (ubr != null ? "." + ubr : "");
                }
            }
            catch (Exception) { return "unknown"; }
        }
    }
}
