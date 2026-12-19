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
    // The game sessions' logs (larpslop-<yyyyMMdd-HHmmss>.log, the last Kept of them kept).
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
        // or "; stats none" (under 30 s of play), then "; cause <id>[; reason <code>][; module <dll>][; where <place>]
        // [; generation <change>][; line <line>]" or "; cause none" (where: what the card was in when it stopped, the text after larp's "card was
        // in: "). The line comes last and runs to the end of the line.
        //   # LARPSLOP: ended 2026-12-05T10:30:00.0000000Z after 1800 s, code 0x887A0005, crashed; play 1760;
        //   fps 29.07; cap 30; at-cap 69.8; median 34; p99 49.5; longest 120.4; dropped 372; dropped-pct 12.5;
        //   frames 51153; card <name>; cause gpu-removed; reason 0x887A0006; line larp: host GPU failure: ...
        // (card-budget-mb <MB>, after shared-mb: the least budget of the card's memory larp's lines said; then
        // card-samples <n>; card-over-samples <n>; card-over-mb <MB>: the lines that said the use and the budget at the
        // same moment, how many of them were over it, and by how much at most; left out by the launchers before them)
        // (one line in the log). The launchers before the frame-rate cap was a setting wrote "at30 <%>" in place of
        // "cap <fps>; at-cap <%>": read as the 30 fps cap.
        public static string Footer(double seconds, string code, string how, SessionFigures figures, SessionCause cause, string fsr = null, string generator = null, string rates = null)
        {
            return Footer(seconds, code, how) + (fsr == null ? "" : "; fsr " + Field(fsr)) +
                (generator == null ? "" : "; generator " + Field(generator)) + (rates == null ? "" : "; rates " + Field(rates)) + Tail(figures, cause);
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
                if (f.CardBudgetMb.HasValue) s.Append("; card-budget-mb ").Append(f.CardBudgetMb.Value.ToString(Inv));
                if (f.CardSamples.HasValue) s.Append("; card-samples ").Append(f.CardSamples.Value.ToString(Inv));
                if (f.CardOverSamples.HasValue) s.Append("; card-over-samples ").Append(f.CardOverSamples.Value.ToString(Inv));
                if (f.CardOverMb.HasValue) s.Append("; card-over-mb ").Append(f.CardOverMb.Value.ToString(Inv));
                if (!string.IsNullOrEmpty(f.Card)) s.Append("; card ").Append(Field(f.Card));
            }
            if (c == null) s.Append("; cause none");
            else
            {
                s.Append("; cause ").Append(Field(c.Id));
                if (c.Reason != null) s.Append("; reason ").Append(Field(c.Reason));
                if (c.Module != null) s.Append("; module ").Append(Field(c.Module));
                if (c.Where != null) s.Append("; where ").Append(Field(c.Where));
                if (c.MeshRetry) s.Append("; mesh-retry 1");
                if (c.GenerationChange != null) s.Append("; generation ").Append(Field(c.GenerationChange));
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
            public string At, Code, How, Fsr, Generator, Rates;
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
            e.Measured = ReadTail(m.Groups[5].Value, out e.Figures, out e.Cause, out e.Fsr, out e.Generator, out e.Rates);
            return e;
        }

        // What Tail wrote, read back; false for an end line without it (no "; cause ").
        static bool ReadTail(string tail, out SessionFigures f, out SessionCause c, out string fsr, out string generator, out string rates)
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
            fsr = Text(v, "fsr");
            generator = Text(v, "generator");
            rates = Text(v, "rates");
            if (!v.TryGetValue("cause", out cause)) return false;
            if (cause != "none")
            {
                c = new SessionCause();
                c.Id = cause;
                c.Reason = Text(v, "reason");
                c.Module = Text(v, "module");
                c.Where = Text(v, "where");
                c.GenerationChange = Text(v, "generation");
                c.MeshRetry = cause == "gpu-removed" && Text(v, "mesh-retry") == "1";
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
                f.CardBudgetMb = Whole(v, "card-budget-mb");
                f.CardSamples = Whole(v, "card-samples");
                f.CardOverSamples = Whole(v, "card-over-samples");
                f.CardOverMb = Whole(v, "card-over-mb");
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
        // figures and cause from the log itself, read once per launcher run (a log that grows is read again; one that
        // could not be read to its end, another program holding it, is read again next time).
        static readonly Dictionary<string, object[]> measured = new Dictionary<string, object[]>();

        static void Measure(string path, FileInfo fi, int? code, string how, out SessionFigures f, out SessionCause c)
        {
            f = null; c = null;
            string key = path + "|" + fi.Length + "|" + fi.LastWriteTimeUtc.Ticks + "|" + how + "|" + code;
            object[] got;
            lock (measured) if (measured.TryGetValue(key, out got)) { f = (SessionFigures)got[0]; c = (SessionCause)got[1]; return; }
            bool whole = false;
            try
            {
                string exe = Store.Load().GameExe();
                SessionStats s = SessionStats.OfLog(path, Redact.Who.Here(exe != null ? Path.GetDirectoryName(exe) : null), out whole);
                f = s.Figures();
                c = s.CauseOf(code, how);
            }
            catch (Exception) { f = null; c = null; whole = false; }
            if (whole) lock (measured) measured[key] = new object[] { f, c };
        }

        // The figures and cause of a session whose end line has none (or that has no end line: `code` null, `how`
        // "unknown"), from its log, as the list shows them.
        public static void Measured(string path, int? code, string how, out SessionFigures f, out SessionCause c)
        {
            f = null; c = null;
            try
            {
                FileInfo fi = new FileInfo(path);
                if (fi.Exists) Measure(path, fi, code, how, out f, out c);
            }
            catch (Exception) { f = null; c = null; }
        }

        // A log the page may ask for: a session's, by its file name in the logs folder only.
        public static string PathOf(string id)
        {
            if (string.IsNullOrEmpty(id)) return null;
            if (Regex.IsMatch(id, @"^larpslop-\d{8}-\d{6}\.log$")) return Path.Combine(Places.Logs, id);
            if (id == LauncherLogId) return LauncherLog.PathOf;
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
                // (the run's switches may name folders: the page shows them as an export with the names hidden would)
                Redact.Who who = null;
                try { string exe = Store.Load().GameExe(); who = Redact.Who.Here(exe != null ? Path.GetDirectoryName(exe) : null); }
                catch (Exception) { who = Redact.Who.Here(null); }
                // (a switch is one value: a folder named in it runs to its end)
                Func<string, string> clean = delegate (string t) { return Redact.Value(t, who); };
                List<FileInfo> newest = Newest(Directory.GetFiles(Places.Logs, Prefix + "*.log"));
                for (int i = 0; i < newest.Count && list.Count < Kept; i++)
                {
                    FileInfo fi = newest[i];
                    string id = fi.Name, path = fi.FullName;
                    DateTime? start = StartOf(id);
                    if (start == null) continue;
                    Dictionary<string, object> d = new Dictionary<string, object>();
                    d["id"] = id;
                    d["kind"] = "game";
                    d["start"] = start.Value.ToUniversalTime().ToString("o", CultureInfo.InvariantCulture);
                    d["bytes"] = fi.Length;
                    // (the switches the run was given, not its header's refused Extra lines, which may name the same)
                    RunInfo run = ReadRun(path);
                    d["dred"] = run.Dred;
                    // stats: SessionFigures.ToJson() or null; cause: SessionCause.ToJson() or null
                    SessionFigures figures = null;
                    SessionCause cause = null;
                    if (id == running) { d["how"] = "running"; }
                    else
                    {
                        End end = ReadEnd(TailText(path, 4096));
                        if (end != null)
                        {
                            d["seconds"] = end.Seconds;
                            d["code"] = end.Code;
                            d["how"] = end.How;
                            d["fsr"] = end.Fsr;
                            d["generator"] = end.Generator;
                            d["rates"] = end.Rates;
                            if (end.Measured) { figures = end.Figures; cause = end.Cause; }
                            else Measure(path, fi, CodeOf(end.Code), end.How, out figures, out cause);
                        }
                        else
                        {
                            // no end line: the launcher was closed while the game ran (both times in UTC, so a change
                            // of the clocks in between does not count)
                            d["how"] = "unknown";
                            d["seconds"] = Math.Max(0, (fi.LastWriteTimeUtc - start.Value.ToUniversalTime()).TotalSeconds);
                            Measure(path, fi, null, "unknown", out figures, out cause);
                        }
                    }
                    // Older footers clipped the fault before the stopped list. Read a bounded
                    // tail for GPU failures only and never treat a footer as an engine line.
                    if (cause != null && cause.Id == "gpu-removed" && !cause.MeshRetry && run.Launcher != null &&
                        !run.Switches.Exists(delegate (string entry) { return entry.StartsWith("LARP_SKIP_MESH=", StringComparison.OrdinalIgnoreCase); }))
                    {
                        foreach (string raw in TailText(path, 128 * 1024).Split('\n'))
                        {
                            string line = SessionStats.Plain(raw).TrimEnd('\r');
                            if (!line.StartsWith("larp: host GPU failure:", StringComparison.Ordinal)) continue;
                            cause.MeshRetry = SessionStats.RetryCandidate(line);
                            break;
                        }
                    }
                    if (id != running) FillMemory(path, figures);
                    d["stats"] = figures != null ? figures.ToJson() : null;
                    d["cause"] = cause != null ? cause.ToJson() : null;
                    // what it ran with (RunInfo.ToJson: the game's version and settings null where not recorded)
                    try { d["run"] = run.ToJson(clean); } catch (Exception) { d["run"] = null; }
                    list.Add(d);
                }
            }
            catch (Exception) { }
            return list;
        }

        // The session logs, newest first by when each was last written (the name says the PC's clock at Play, which
        // may have been behind); by name where two were written at the same time.
        public static List<FileInfo> Newest(string[] files)
        {
            List<FileInfo> all = new List<FileInfo>();
            foreach (string f in files) all.Add(new FileInfo(f));
            all.Sort(delegate (FileInfo x, FileInfo y)
            {
                int by = y.LastWriteTimeUtc.CompareTo(x.LastWriteTimeUtc);
                return by != 0 ? by : string.CompareOrdinal(y.Name, x.Name);
            });
            return all;
        }

        // The sessions the list shows, and the logs the launcher keeps (StartGame deletes the older ones).
        public const int Kept = 16;
        // The launcher's own log, as the page asks for it.
        public const string LauncherLogId = "launcher.log";

        // ---------------------------------------------------------------- what a session ran with

        // The launcher's second line of a session's log, written by StartGame before larp.exe starts:
        //   # LARPSLOP run: {"v":1,"game":"1.0.2.0","ini":"read","picture":{"texture_detail":"1 level down"},
        //                    "controls":{"mouse_look":"off"},"keys":1}
        // game: the copy's version (null: not known); ini: read | missing (every setting at its default) | unreadable;
        // picture: the game's settings file's values that are not `default` in its [picture] and [untested] sections;
        // controls: the same in its other sections; keys: how many key_ lines are not `default` (counted, not listed).
        // Launchers before it wrote no such line: such a session's game version and game settings are not known, and
        // nothing of today's is put in their place.
        public const string RunPrefix = "# LARPSLOP run: ";
        const int RunMostValues = 80, RunLongestValue = 120;

        public static string RunLine(string gameVersion, string iniPath)
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["v"] = 1;
            d["game"] = string.IsNullOrEmpty(gameVersion) ? null : gameVersion;
            Dictionary<string, object> picture = new Dictionary<string, object>(StringComparer.Ordinal);
            Dictionary<string, object> controls = new Dictionary<string, object>(StringComparer.Ordinal);
            int keys = 0;
            string state = "missing";
            try
            {
                if (!string.IsNullOrEmpty(iniPath) && File.Exists(iniPath))
                {
                    state = "unreadable";
                    bool crlf;
                    // (larp takes a key's last line, in any section; the section said is the one of that line)
                    Dictionary<string, string> value = new Dictionary<string, string>(StringComparer.Ordinal), section = new Dictionary<string, string>(StringComparer.Ordinal);
                    List<string> order = new List<string>();
                    string here = "";
                    foreach (string l in GameControls.Lines(File.ReadAllText(iniPath, Encoding.UTF8), out crlf))
                    {
                        string t = l.Trim(), k, v;
                        if (t.StartsWith("[", StringComparison.Ordinal) && t.EndsWith("]", StringComparison.Ordinal)) { here = t.Substring(1, t.Length - 2).Trim().ToLowerInvariant(); continue; }
                        if (!GameControls.Entry(l, out k, out v)) continue;
                        if (!value.ContainsKey(k)) order.Add(k);
                        value[k] = v;
                        section[k] = here;
                    }
                    foreach (string k in order)
                    {
                        string v = value[k];
                        if (v.Equals("default", StringComparison.OrdinalIgnoreCase)) continue;
                        if (k.StartsWith("key_", StringComparison.Ordinal)) { keys++; continue; }
                        if (picture.Count + controls.Count >= RunMostValues) continue;
                        if (v.Length > RunLongestValue) v = v.Substring(0, RunLongestValue - 1) + "…";
                        string s = section[k];
                        bool pic = s == GameControls.PictureSection || s == GameControls.UntestedSection;
                        (pic ? picture : controls)[k] = v;
                    }
                    state = "read";
                }
            }
            catch (Exception) { picture.Clear(); controls.Clear(); keys = 0; }
            d["ini"] = state;
            d["picture"] = picture;
            d["controls"] = controls;
            d["keys"] = keys;
            return RunPrefix + Json.Write(d);
        }

        // What a session ran with, from its log's first lines: the launcher's header (version, console, switches) and
        // the run line (the game's version, its settings file). Recorded: the run line was there.
        public class RunInfo
        {
            public bool Recorded;
            public string Launcher, Console, Game, Ini;
            public readonly List<string> Switches = new List<string>();        // without the ones every run has
            public readonly SortedDictionary<string, string> Picture = new SortedDictionary<string, string>(StringComparer.Ordinal);
            public readonly SortedDictionary<string, string> Controls = new SortedDictionary<string, string>(StringComparer.Ordinal);
            public int Keys;

            // For the page: every text through `clean` (the switches may name folders); what was not recorded is null.
            public Dictionary<string, object> ToJson(Func<string, string> clean)
            {
                Dictionary<string, object> d = new Dictionary<string, object>();
                d["recorded"] = Recorded;
                d["launcher"] = Launcher;
                d["console"] = Console;
                List<string> sw = new List<string>();
                foreach (string s in Switches) sw.Add(clean(s));
                d["switches"] = sw;
                d["game"] = Recorded ? (Game == null ? null : clean(Game)) : null;
                d["ini"] = Recorded ? Ini : null;
                d["picture"] = Recorded ? Cleaned(Picture, clean) : null;
                d["controls"] = Recorded ? Cleaned(Controls, clean) : null;
                d["keys"] = Recorded ? (object)Keys : null;
                return d;
            }

            static Dictionary<string, object> Cleaned(SortedDictionary<string, string> v, Func<string, string> clean)
            {
                Dictionary<string, object> d = new Dictionary<string, object>();
                foreach (KeyValuePair<string, string> p in v) d[p.Key] = clean(p.Value);
                return d;
            }

            // The game's settings at the start, in one line ("" for none not at their default).
            public string IniText() { return string.Join("; ", IniParts().ToArray()); }

            // ...one item each ("texture_detail = 1 level down", then "2 keys changed").
            public List<string> IniParts()
            {
                List<string> said = new List<string>();
                foreach (KeyValuePair<string, string> p in Picture) said.Add(p.Key + " = " + p.Value);
                foreach (KeyValuePair<string, string> p in Controls) said.Add(p.Key + " = " + p.Value);
                if (Keys > 0) said.Add(Keys == 1 ? "1 key changed" : Keys + " keys changed");
                return said;
            }

            // The run had the card's crash data on: LARP_D3D12_DRED among the switches it was given (larp takes any
            // value as on). An Extra line refused at the start is not among them, though the header names it.
            public bool Dred
            {
                get { return Switches.Exists(delegate (string s) { return s.StartsWith("LARP_D3D12_DRED=", StringComparison.OrdinalIgnoreCase); }); }
            }
        }

        // The launcher's switches every run has: left out of the lists (the log's first line has them all).
        public static readonly string[] AlwaysSwitches = { "LARP_LOG=info", "LARP_PIPELINE_PROGRESS=1", "LARP_PLAIN_SAVES=1" };
        static readonly Regex RunVersion = new Regex(@"^# LARPSLOP launcher ([0-9]+(?:\.[0-9]+){1,3}(?:[-+][0-9A-Za-z.+-]+)?);", RegexOptions.CultureInvariant);
        static readonly Regex RunConsole = new Regex(@"; console (\S+?);", RegexOptions.CultureInvariant);
        static readonly Regex RunSwitches = new Regex(@"; switches: ([^;\r\n]*)", RegexOptions.CultureInvariant);

        // A log's first lines read (the header, the saves placed, the run line: within the first 8).
        public static RunInfo ReadRun(string path)
        {
            List<string> head = new List<string>();
            try
            {
                using (FileStream f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (StreamReader r = new StreamReader(f, Encoding.UTF8))
                {
                    string line;
                    while (head.Count < 8 && (line = r.ReadLine()) != null) head.Add(line.Length > 64 * 1024 ? line.Substring(0, 64 * 1024) : line);
                }
            }
            catch (Exception) { }
            return ParseRun(head);
        }

        public static RunInfo ParseRun(List<string> head)
        {
            RunInfo run = new RunInfo();
            foreach (string line in head)
            {
                if (line.StartsWith("# LARPSLOP launcher ", StringComparison.Ordinal) && run.Launcher == null && run.Console == null)
                {
                    Match v = RunVersion.Match(line), c = RunConsole.Match(line), s = RunSwitches.Match(line);
                    if (v.Success) run.Launcher = v.Groups[1].Value;
                    if (c.Success) run.Console = c.Groups[1].Value;
                    if (s.Success && s.Groups[1].Value.Length > 0)
                        foreach (string one in Regex.Split(s.Groups[1].Value.Trim(), @" +(?=LARP_[A-Z0-9_]+=)"))
                            if (Array.IndexOf(AlwaysSwitches, one) < 0) run.Switches.Add(one);
                }
                else if (line.StartsWith(RunPrefix, StringComparison.Ordinal) && !run.Recorded)
                {
                    Dictionary<string, object> d = Json.Read(line.Substring(RunPrefix.Length));
                    if (!d.ContainsKey("v")) continue;
                    run.Recorded = true;
                    object g, ini, keys;
                    run.Game = d.TryGetValue("game", out g) && g is string && ((string)g).Length > 0 ? (string)g : null;
                    run.Ini = d.TryGetValue("ini", out ini) && ini is string ? (string)ini : null;
                    Values(d, "picture", run.Picture);
                    Values(d, "controls", run.Controls);
                    if (d.TryGetValue("keys", out keys) && keys is int) run.Keys = (int)keys;
                }
            }
            return run;
        }

        static void Values(Dictionary<string, object> d, string key, SortedDictionary<string, string> into)
        {
            object o;
            Dictionary<string, object> v = d.TryGetValue(key, out o) ? o as Dictionary<string, object> : null;
            if (v == null) return;
            foreach (KeyValuePair<string, object> p in v)
                if (p.Value != null && !(p.Value is Dictionary<string, object>) && !(p.Value is object[]) && !(p.Value is System.Collections.ArrayList))
                    into[OneLine(p.Key)] = OneLine(Convert.ToString(p.Value, Inv));
        }

        // An older end line's figures have the card's memory peak and least budget but not the two at the same moments:
        // those from the log itself, once per launcher run (a log that grows is read again). Left unknown when the log
        // has no line that says both.
        static readonly Dictionary<string, long[]> memorySeen = new Dictionary<string, long[]>();

        public static void FillMemory(string path, SessionFigures f)
        {
            if (f == null || f.CardSamples.HasValue || !f.CardMbPeak.HasValue) return;
            long[] got = null;
            try
            {
                FileInfo fi = new FileInfo(path);
                if (!fi.Exists) return;
                string key = path + "|" + fi.Length + "|" + fi.LastWriteTimeUtc.Ticks;
                lock (memorySeen) memorySeen.TryGetValue(key, out got);
                if (got == null)
                {
                    long n, over, mb;
                    bool whole;
                    // (no cause is made, so no line is kept: the redaction's player does not matter here)
                    SessionStats s = SessionStats.OfLog(path, Redact.Who.Here(null), out whole);
                    got = s.MemorySamples(out n, out over, out mb) ? new long[] { n, over, mb } : new long[0];
                    if (whole) lock (memorySeen) memorySeen[key] = got;
                }
            }
            catch (Exception) { return; }
            if (got.Length == 3) { f.CardSamples = got[0]; f.CardOverSamples = got[1]; f.CardOverMb = got[2]; }
        }

        public static string TailText(string path, int bytes)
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

        // The end of a log, at most `bytes` of it, whole lines only: a line the cut falls in is left out (a path cut
        // there would have lost its drive, and the redaction would not know it).
        public static string TailLines(string path, int bytes)
        {
            try
            {
                using (FileStream f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    long from = Math.Max(0, f.Length - bytes);
                    bool cut = from > 0;
                    if (cut) from--;                        // (the byte before: a line break there cuts nothing)
                    f.Seek(from, SeekOrigin.Begin);
                    byte[] buf = new byte[f.Length - from];
                    int got = 0, n;
                    while (got < buf.Length && (n = f.Read(buf, got, buf.Length - got)) > 0) got += n;
                    int start = 0;
                    if (cut)
                    {
                        int nl = Array.IndexOf(buf, (byte)'\n', 0, got);
                        start = nl < 0 ? got : nl + 1;
                    }
                    return Encoding.UTF8.GetString(buf, start, got - start);
                }
            }
            catch (Exception) { return ""; }
        }

        // The launcher's own log for a report: its newest `bytes`, whole lines. It moves to launcher.old.log at 1 MB
        // (LauncherLog.Write); while it is shorter than `bytes`, the end of the old one comes first.
        public static string LauncherLogText(string path, string oldPath, int bytes)
        {
            string now = TailLines(path, bytes);
            long length = 0;
            try { FileInfo fi = new FileInfo(path); if (fi.Exists) length = fi.Length; } catch (Exception) { }
            if (length >= bytes || string.IsNullOrEmpty(oldPath)) return now;
            return TailLines(oldPath, (int)(bytes - length)) + now;
        }
    }

    // Reads what was added to a log since the last read, line by line (the file stays open for writing elsewhere).
    // One read at a time (the window's watch keeps it so); a read runs off the window's thread and returns after at most
    // `max` lines (a buffer's worth over) or MostBytes of the file, so a log of 300 000 lines comes in parts and a file
    // of one endless line never holds a read for long. A line longer than LongestLine is cut there and ends in "…".
    class Tail
    {
        public readonly string Id, File_;
        long offset;
        Decoder decoder = new UTF8Encoding(false).GetDecoder();
        readonly StringBuilder partial = new StringBuilder();
        public const int LongestLine = 2000;
        public const int MostBytes = 1 << 20;          // of the file per read
        // the file was made again (shorter than what was read): the read started over from its top; the reader's
        // lines so far are another file's (the caller clears it, then this)
        public bool Restarted;

        public Tail(string id, string path) { Id = id; File_ = path; }

        public long Offset { get { return offset; } }

        // Up to `max` whole lines; `more` when there is more to read now.
        public List<string> Read(int max, out bool more) { return Read(max, false, null, out more); }

        // `ended`: the log is finished (its session over), so a last line without its line break is a line too.
        // `stop`: asked between buffers; true ends the read there (the lines read so far come back, `more` set).
        public List<string> Read(int max, bool ended, Func<bool> stop, out bool more)
        {
            List<string> lines = new List<string>();
            more = false;
            try
            {
                using (FileStream f = new FileStream(File_, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    if (f.Length < offset)                                  // the file was made again
                    {
                        offset = 0;
                        partial.Length = 0;
                        decoder = new UTF8Encoding(false).GetDecoder();
                        Restarted = true;
                    }
                    f.Seek(offset, SeekOrigin.Begin);
                    byte[] buf = new byte[64 * 1024];
                    char[] chars = new char[buf.Length + 4];
                    long took = 0;
                    while (lines.Count < max && took < MostBytes)
                    {
                        if (stop != null && stop()) { more = true; return lines; }
                        int got = f.Read(buf, 0, buf.Length);
                        if (got <= 0) break;
                        // Stop on the exact line boundary. The next call seeks back to
                        // the first unread byte, even for a buffer full of blank lines.
                        int left = max - lines.Count;
                        if (got >= left)
                            for (int i = 0; i < got; i++)
                                if (buf[i] == '\n' && --left == 0) { got = i + 1; break; }
                        offset += got;
                        took += got;
                        int n = decoder.GetChars(buf, 0, got, chars, 0);
                        Take(chars, n, lines);
                    }
                    more = offset < f.Length;
                    if (!more && ended)
                    {
                        // what the decoder still holds (a character cut at the end), then the last line
                        int n = decoder.GetChars(buf, 0, 0, chars, 0, true);
                        Take(chars, n, lines);
                        if (partial.Length > 0)
                        {
                            if (partial[partial.Length - 1] == '\r') partial.Length--;
                            lines.Add(partial.ToString());
                            partial.Length = 0;
                        }
                    }
                }
            }
            catch (Exception) { }
            return lines;
        }

        void Take(char[] chars, int n, List<string> lines)
        {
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
                // (a line of LongestLine exactly is whole: its CRLF's \r is no cut)
                else if (partial.Length == LongestLine && c != '\r') partial.Append('\u2026');
            }
        }

        // The tail's own tests, on made-up logs in the temp folder: parts, line ends, long lines, a last line without
        // its break, a log added to and one made again, a character cut between buffers, a stop, one endless line.
        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0; total = 0;
            string dir = Path.Combine(Path.GetTempPath(), "larpslop-tailtest-" + Guid.NewGuid().ToString("N"));
            Action<string, bool> check = delegate (string name, bool ok) { if (ok) passed++; else failures.Add("tail: " + name); };
            try
            {
                Directory.CreateDirectory(dir);
                UTF8Encoding utf8 = new UTF8Encoding(false);
                bool more;

                // 12 000 lines, CRLF: parts of 5000 at most, all of them in order, the line break taken off
                string a = Path.Combine(dir, "a.log");
                StringBuilder sb = new StringBuilder();
                for (int i = 0; i < 12000; i++) sb.Append("line ").Append(i).Append("\r\n");
                File.WriteAllText(a, sb.ToString(), utf8);
                Tail t = new Tail("a", a);
                List<string> all = new List<string>();
                int parts = 0;
                do { List<string> got = t.Read(5000, true, null, out more); total++; check("a part of " + got.Count + " lines", got.Count <= 5000); all.AddRange(got); parts++; } while (more && parts < 20);
                total += 3;
                check("12 000 lines read in parts (" + all.Count + " in " + parts + ")", all.Count == 12000 && parts >= 3);
                check("lines in order", all.Count == 12000 && all[0] == "line 0" && all[11999] == "line 11999");
                check("no carriage return kept", all.Count > 0 && all[5000].IndexOf('\r') < 0);

                // added to while followed: a line without its break waits while the session runs, counts once it ended
                File.AppendAllText(a, "late one\nhalf", utf8);
                List<string> live = t.Read(5000, false, null, out more);
                total++; check("an added line followed, the half line kept back", live.Count == 1 && live[0] == "late one" && !more);
                File.AppendAllText(a, " done", utf8);
                List<string> last = t.Read(5000, true, null, out more);
                total++; check("the last line without a break, once ended", last.Count == 1 && last[0] == "half done");
                total++; check("nothing more after it", t.Read(5000, true, null, out more).Count == 0 && !more);

                // made again shorter: read from its top, Restarted said
                File.WriteAllText(a, "new 1\nnew 2\n", utf8);
                List<string> again = t.Read(5000, false, null, out more);
                total++; check("a log made again is read from its top", t.Restarted && again.Count == 2 && again[0] == "new 1");

                // a line of 5000 characters: cut at LongestLine with "…"
                string b = Path.Combine(dir, "b.log");
                File.WriteAllText(b, new string('x', 5000) + "\nshort\n", utf8);
                List<string> lb = new Tail("b", b).Read(5000, true, null, out more);
                total++; check("a long line cut", lb.Count == 2 && lb[0].Length == LongestLine + 1 && lb[0][LongestLine] == '\u2026' && lb[1] == "short");
                // a line of LongestLine exactly, CRLF (as the session logs end theirs): whole, no "\u2026"; one more: cut
                string b2 = Path.Combine(dir, "b2.log");
                File.WriteAllText(b2, new string('y', LongestLine) + "\r\n" + new string('z', LongestLine + 1) + "\r\nend\r\n", utf8);
                List<string> lb2 = new Tail("b2", b2).Read(5000, true, null, out more);
                total++; check("a line of the longest length exactly, not cut", lb2.Count == 3 && lb2[0] == new string('y', LongestLine) &&
                               lb2[1] == new string('z', LongestLine) + "\u2026" && lb2[2] == "end");

                // a character of 3 bytes across the 64 KiB buffers' edge (655 lines of 100 bytes, 34 more, then "€")
                string c = Path.Combine(dir, "c.log");
                StringBuilder sc = new StringBuilder();
                for (int i = 0; i < 655; i++) sc.Append('a', 99).Append('\n');
                sc.Append('b', 34).Append('\u20ac').Append("\nnext\n");
                File.WriteAllText(c, sc.ToString(), utf8);
                List<string> lc = new Tail("c", c).Read(5000, true, null, out more);
                total++; check("a character across two buffers", lc.Count == 657 && lc[655] == new string('b', 34) + "\u20ac" && lc[656] == "next");

                // stopped: back at once, more said, and the next read goes on where it stopped
                Tail ts = new Tail("a", a);
                File.WriteAllText(a, sb.ToString(), utf8);
                List<string> stopped = ts.Read(5000, true, delegate { return true; }, out more);
                total++; check("a stopped read", stopped.Count == 0 && more && ts.Offset == 0);

                // one endless line (3 MiB, no break): each read gives up after MostBytes, never the whole file
                string d = Path.Combine(dir, "d.log");
                File.WriteAllText(d, new string('w', 3 << 20), utf8);
                Tail td = new Tail("d", d);
                List<string> ld = td.Read(5000, false, null, out more);
                total++; check("an endless line read in parts", ld.Count == 0 && more && td.Offset < (3 << 20) && td.Offset >= MostBytes);
                int reads = 1;
                while (more && reads < 10) { ld = td.Read(5000, true, null, out more); reads++; }
                total++; check("its end reached (" + reads + " reads)", !more && ld.Count == 1 && ld[0].Length == LongestLine + 1);

                // a log gone: nothing, no error
                Tail gone = new Tail("x", Path.Combine(dir, "gone.log"));
                total++; check("a log gone", gone.Read(5000, true, null, out more).Count == 0 && !more);
            }
            catch (Exception e) { total++; failures.Add("tail: threw " + e.GetType().Name + ": " + e.Message); }
            finally { try { Directory.Delete(dir, true); } catch (Exception) { } }
            return passed;
        }
    }

    // Takes the player's name and folders out of a text, for a log that leaves the PC.
    //   the Windows user name and the computer name  ->  <user>, <pc>   (any case, not inside a longer word: next to
    //                                                    a digit or _ it goes too; a name that is also a word the
    //                                                    logs use, such as PC or Max, inside a path only)
    //   %LOCALAPPDATA%\larpslop\..., \larp\...        ->  kept below it (the launcher's folders, larp's cache), but
    //                                                    save-import\zip\<folder>: a save ZIP's own names go
    //   a path in the game's folder                   ->  kept (with %USERPROFILE% for the profile part), unless
    //                                                    that folder is a root, the profile or Desktop, Documents...
    //   a drive alone (D:\)                           ->  kept
    //   any other path, or one with a ..              ->  <folder> (its file name goes too)
    // A path may be written with \, / or \\ (JSON and Rust's {:?} double it), start with \\?\ (C:, UNC\, Volume{...}),
    // //server, \Device, a drive without its \ (C:x\y), or %USERPROFILE% or %LOCALAPPDATA% as the launcher writes
    // it, and hold any character Windows allows in a name.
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

        // A path's start: its root (\\?\ or \\.\ and C:, UNC\server or any other name such as Volume{...}; a drive;
        // \\server or \\\\server as JSON writes it; //server; \Device; or %NAME%) and its first separator (`sep`: \, /
        // or \\), or a drive without one (C:x\y, only with a \ after its first name); its folders (any character Windows
        // allows in a name, an apostrophe, a comma or a bracket too, but no line break, no space at the end and no
        // " %NAME%\" that starts the next path: "...\cache, then %TEMP%\x" is two), and the first word of its last part,
        // which ends at a space or at a character text puts after a path (, ; ( ) [ ] or a closing quote). How far the
        // last part runs past that space is OnePath's to say.
        static readonly Regex PathRx = new Regex(
            @"(?:(?:\\\\[?.]\\(?:UNC\\[^\\/\s""'<>|*?:]+|[A-Za-z]:|[^\\/\s""'<>|*?:]+)|(?<![A-Za-z0-9])[A-Za-z]:|(?<![\w.\-])\\\\(?:\\\\)?[^\\/\s""'<>|*?:]+|" +
            @"(?<![\w.\-:/])//[^\\/\s""'<>|*?:]+|(?<![\w.\-\\])\\Device|%[A-Za-z_][A-Za-z0-9_()]*%)(?<sep>\\\\|[\\/])|" +
            @"(?<![A-Za-z0-9])[A-Za-z]:(?=[^\\/\s""<>|*?:,;()\[\]']+\\))" +
            @"(?:(?:(?!(?<=\s)%[A-Za-z_][A-Za-z0-9_()]*%(?:\\\\|[\\/]))[^\\/\x00-\x1F""<>|*?:]|<(?:user|pc)>)+(?<!\s)(?:\\\\|[\\/]))*" +
            @"(?:[^\\/\s""<>|*?:,;()\[\]']|<(?:user|pc)>|'(?=[^\\/\s""<>|*?:,;()\[\]']))*",
            RegexOptions.CultureInvariant);

        public static string Text(string text, Who w)
        {
            if (string.IsNullOrEmpty(text)) return text;
            StringBuilder b = new StringBuilder(text.Length);
            int at = 0;
            for (Match m = PathRx.Match(text); m.Success; m = PathRx.Match(text, at))
            {
                int end;
                string one = OnePath(text, m, w, -1, out end);
                b.Append(Names(text.Substring(at, m.Index - at), w, false)).Append(one);
                at = end;
            }
            return b.Append(Names(text.Substring(at), w, false)).ToString();
        }

        // A value that is one thing (a setting, one switch, a line of Extra): where a line is a path, NAME=path or
        // $env:NAME = 'path', the path runs to the line's end, less a closing quote ("D:\my in sr" is one folder).
        // Any other line as Text.
        public static string Value(string value, Who w)
        {
            if (string.IsNullOrEmpty(value)) return value;
            string[] lines = value.Split('\n');
            for (int i = 0; i < lines.Length; i++)
            {
                string line = lines[i];
                Match m = PathRx.Match(line);
                if (!m.Success || !ValueHead.IsMatch(line.Substring(0, m.Index))) { lines[i] = Text(line, w); continue; }
                int to = line.Length, end;
                while (to > m.Index + m.Length && "\r\"' ;".IndexOf(line[to - 1]) >= 0) to--;
                string one = OnePath(line, m, w, to, out end);
                lines[i] = Names(line.Substring(0, m.Index), w, false) + one + Text(line.Substring(end), w);
            }
            return string.Join("\n", lines);
        }

        static readonly Regex ValueHead = new Regex(@"^\s*(?:set\s+|\$env:)?(?:[A-Za-z_][A-Za-z0-9_]*\s*=\s*)?[""']?$",
                                                    RegexOptions.CultureInvariant | RegexOptions.IgnoreCase);

        // The user's and the computer's names in a text. Outside a path, a name that is also a word the logs use is
        // left: "the PC's memory" stays readable (and CardLineRx still reads it), "max" stays "max".
        static string Names(string s, Who w, bool inPath)
        {
            if (string.IsNullOrEmpty(s)) return s;
            s = Word(s, w.User, "<user>", inPath);
            return Word(s, w.Machine, "<pc>", inPath);
        }

        // (Not inside a longer word, "averything"; next to a digit or _ it goes: "avery_copy", "DESKTOP-K7Q2_old".)
        static string Word(string s, string name, string placeholder, bool inPath)
        {
            if (string.IsNullOrEmpty(name) || name.Length < 2 || (!inPath && Common.Contains(name))) return s;
            return Regex.Replace(s, @"(?<![A-Za-z])" + Regex.Escape(name) + @"(?![A-Za-z])", placeholder, RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        }

        // Words larp's and the launcher's lines use (and the placeholders), any case: as a user or computer name,
        // replaced inside a path only.
        static readonly HashSet<string> Common = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
            "pc", "user", "users", "folder", "admin", "administrator", "owner", "player", "gamer", "guest", "test", "home", "default",
            "game", "games", "larp", "larpslop", "launcher", "max", "min", "data", "cache", "card", "host", "title", "device", "system",
            "windows", "local", "info", "warn", "error", "debug", "trace", "frame", "frames", "memory", "storage", "shader", "shaders",
            "pipeline", "pipelines",
        };

        // How far a path's last part may run past its first word (a name with spaces: "E:\Jan Novak", "notes for X.txt").
        // Words: each after one space (any space but a line break: a name may hold U+00A0 or U+3000), until two spaces,
        // the end of the line, a character a path stops at, another path, a NAME= (the next switch or field), an option
        // (-x; a "-" alone is a name's: "OneDrive - Contoso") or a hex number (0x7ff).
        static readonly Regex Assignment = new Regex(@"^[A-Za-z_][A-Za-z0-9_]*=", RegexOptions.CultureInvariant);
        static readonly Regex HexNumber = new Regex(@"^0[xX][0-9A-Fa-f]+", RegexOptions.CultureInvariant);
        static readonly Regex Option = new Regex(@"^--?[A-Za-z]", RegexOptions.CultureInvariant);
        static readonly Regex Number = new Regex(@"^[0-9]+(?:\.[0-9]+)?$", RegexOptions.CultureInvariant);
        // Words that join a folder to the rest of a sentence ("D:\my sr cannot be read", "C:\a to D:\b"), lower case only
        // (In, The in a name are none).
        static readonly HashSet<string> Joins = new HashSet<string>(StringComparer.Ordinal) {
            "a", "an", "the", "at", "to", "from", "into", "in", "on", "of", "for", "with", "by", "as", "via", "and", "or", "but",
            "not", "no", "is", "was", "are", "were", "be", "been", "has", "had", "have", "does", "did", "do", "can", "cannot", "can't",
            "could", "couldn't", "will", "won't", "would", "failed", "exists", "already", "because", "now", "then", "while", "when",
            "after", "before", "instead", "using",
        };
        // Other words larp's and the launcher's lines put after a path ("could not be read", "was stopped after 3
        // folders", "in 12 s", "is in use by another program", "x.zip copied").
        static readonly HashSet<string> Said = new HashSet<string>(StringComparer.Ordinal) {
            "read", "written", "checked", "copied", "moved", "deleted", "found", "made", "opened", "loaded", "load", "used", "use",
            "kept", "left", "stopped", "started", "run", "missing", "denied", "invalid", "free", "full", "empty", "ready", "here",
            "there", "place", "back", "put", "another", "program", "done", "ok", "s", "ms", "bytes", "files", "folders", "saves",
            "MB", "GB",
        };

        // A character of a path's last part (an apostrophe only inside a word: O'Brien, not a closing quote).
        static bool NameChar(string s, int i)
        {
            char c = s[i];
            if (c == '\'') return i + 1 < s.Length && s[i + 1] != '\'' && NameChar(s, i + 1);
            return c > ' ' && !char.IsWhiteSpace(c) && "\\/\"<>|*?:,;()[]".IndexOf(c) < 0;
        }

        // A space between a name's words: ' ', or any other but a tab or a line break (no name holds those).
        static bool Space(char c)
        {
            return c == ' ' || (c > '\x7f' && char.IsWhiteSpace(c) && c != '\u0085' && c != '\u2028' && c != '\u2029');
        }

        static List<int> Words(string s, int at)
        {
            List<int> ends = new List<int>();
            while (at + 1 < s.Length && Space(s[at]) && NameChar(s, at + 1))
            {
                int end = at + 1;
                while (end < s.Length && NameChar(s, end)) end++;
                string word = s.Substring(at + 1, end - at - 1);
                // (another path: a %NAME%\, \\server, a drive, C:x without its \)
                bool path = end < s.Length && (s[end] == '\\' || s[end] == '/' ||
                                                (s[end] == ':' && end + 1 < s.Length && (s[end + 1] == '\\' || s[end + 1] == '/' ||
                                                                                         (word.Length == 1 && NameChar(s, end + 1)))));
                if (path || Option.IsMatch(word) || Assignment.IsMatch(word) || HexNumber.IsMatch(word)) break;
                ends.Add(end);
                at = end;
            }
            return ends;
        }

        // Where a path not kept whole ends past its first word (`words`: Words' ends after `end`). After NAME=, at its
        // last word (the next switch starts the next). Else at the clause's end ("D:\Backup of Jan Novak (12 ms)",
        // "OneDrive - Contoso"), less the words at its end that are the log's own: a word of Joins or Said, then only
        // those and numbers ("D:\my sr cannot be read: ...", "C:\a to D:\b", "E:\x in 12 s"). A name may lose its own
        // last words of that kind to the text; nothing else of it shows.
        static int NameEnd(string s, int end, List<int> words, bool assigned)
        {
            if (words.Count == 0) return end;
            if (assigned) return words[words.Count - 1];
            for (int i = 0; i < words.Count; i++)
            {
                bool own = true;
                for (int j = i; j < words.Count && own; j++)
                {
                    string word = WordAt(s, end, words, j).TrimEnd('.');
                    own = Joins.Contains(word) || Said.Contains(word) || (j > i && Number.IsMatch(word));
                }
                if (own) return i == 0 ? end : words[i - 1];
            }
            return words[words.Count - 1];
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
        // The launcher's folder whose names below its first part are the player's (SaveImport.Staging).
        const string Import = @"\save-import\";

        // The path PathRx found at `m` in `s`: what takes its place, and where the text after it starts (`end`).
        // `upTo` past the match: the path runs to there (Value); -1: to its closing quote when it is in quotes on its
        // line ('D:\Jan, Novak'), else as far as NameEnd says.
        static string OnePath(string s, Match m, Who w, int upTo, out int end)
        {
            end = m.Index + m.Length;
            bool doubled = m.Groups["sep"].Length == 2;
            string prefix = m.Value.StartsWith(@"\\?\", StringComparison.Ordinal) ? @"\\?\" : "";
            string last = m.Value.Substring(Math.Max(m.Value.LastIndexOf('\\'), m.Value.LastIndexOf('/')) + 1);
            char before = m.Index > 0 ? s[m.Index - 1] : ' ';
            bool closed = false;
            if (upTo < 0 && (before == '"' || before == '\''))
            {
                // (the closing quote: an apostrophe only where no letter follows it, O'Brien's is a name's; in the last
                // part when PathRx took it with what follows, as in '...\v3'.)
                int line = s.IndexOfAny(new[] { '\r', '\n' }, end), to = line < 0 ? s.Length : line, close = -1;
                for (int i = end - last.Length; i < to && close < 0; i++)
                    if (s[i] == before && (before == '"' || i + 1 >= s.Length || !char.IsLetter(s[i + 1]))) close = i;
                if (close >= 0 && close < end) { end = close; closed = true; }
                else if (close > end) upTo = close;
            }
            List<int> words = upTo < 0 && !closed && last.Length > 0 ? Words(s, end) : new List<int>();
            int far = upTo > end ? upTo : NameEnd(s, end, words, before == '=');
            // kept as it is: the shortest of its possible ends that is in a kept folder (the game's "Copy One", then
            // " started" as text); kept up to a folder whose names are the player's: to where it ends as any other
            List<int> ends = new List<int>();
            if (upTo > end) ends.Add(upTo);
            ends.Add(end);
            ends.AddRange(words);
            foreach (int e in ends)
            {
                bool part;
                string kept = Kept(s.Substring(m.Index, e - m.Index), w, doubled, out part);
                if (kept != null) { end = part ? Math.Max(e, far) : e; return kept; }
            }
            end = far;
            // (No file names either: a name like "notes for X.txt" can say who they are.)
            return prefix + "<folder>";
        }

        static string WordAt(string s, int from, List<int> ends, int i)
        {
            int start = (i == 0 ? from : ends[i - 1]) + 1;
            return s.Substring(start, ends[i] - start);
        }

        // A path as kept (in the game's folder, in the launcher's or larp's folder in %LOCALAPPDATA%, or a drive alone),
        // with the separators it was written with; null for any other, and for one with a ".." (it may lead out).
        // `part`: kept up to a folder whose names are the player's, the rest of it <folder>.
        static string Kept(string raw, Who w, bool doubled, out bool part)
        {
            part = false;
            string prefix, p = Normal(raw, w, out prefix), rest, kept = null;
            if (Array.IndexOf(p.Split('\\'), "..") >= 0) return null;
            string local = Clean(w.LocalAppData), game = GameFolder(w);
            if (BareDrive.IsMatch(p)) kept = p;
            // (the game's folder as it is, or as it reads once its names are taken out: redacted again, the same)
            else if ((rest = Under(p, game)) != null || (rest = Under(p, Names(game, w, true))) != null)
            {
                string profile = Clean(w.Profile);
                string inProfile = profile.Length > 0 ? Under(game, profile) : null;
                kept = inProfile != null ? "%USERPROFILE%" + Names(inProfile + rest, w, true) : Names(game + rest, w, true);
            }
            else if (local.Length > 0)
                foreach (string own in Own)
                    if ((rest = Under(p, local + "\\" + own)) != null)
                    {
                        // (a save ZIP unpacks into save-import\zip with its own folder names: those go)
                        int cut = own == "larpslop" && rest.StartsWith(Import, StringComparison.OrdinalIgnoreCase) ? rest.IndexOf('\\', Import.Length) : -1;
                        part = cut > 0 && cut + 1 < rest.Length;
                        kept = @"%LOCALAPPDATA%\" + own + (part ? Names(rest.Substring(0, cut + 1), w, true) + "<folder>" : Names(rest, w, true));
                        break;
                    }
            if (kept == null) return null;
            kept = prefix + kept;
            return doubled ? kept.Replace(@"\", @"\\") : kept;
        }

        // The game's folder, when the paths in it can be kept: not a drive's or a share's root, not the profile, a
        // folder above it or %LOCALAPPDATA%, and not a folder that holds a player's everything (Desktop, Documents,
        // Downloads, OneDrive...). A game there keeps no path: the whole drive or profile would count as the game's.
        static string GameFolder(Who w)
        {
            string game = Clean(w.GameDir);
            if (game.Length == 0 || Root.IsMatch(game) || Array.IndexOf(game.Split('\\'), "..") >= 0) return "";
            string name = game.Substring(game.LastIndexOf('\\') + 1);
            if (Everything.Contains(name) || name.StartsWith("OneDrive", StringComparison.OrdinalIgnoreCase)) return "";
            foreach (string all in new[] { w.Profile, w.LocalAppData })
                if (Clean(all).Length > 0 && Under(Clean(all), game) != null) return "";
            return game;
        }

        static readonly Regex Root = new Regex(@"^(?:[A-Za-z]:|\\\\[^\\]+(?:\\[^\\]+)?)$", RegexOptions.CultureInvariant);
        static readonly HashSet<string> Everything = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
            "Desktop", "Documents", "My Documents", "Downloads", "Pictures", "Videos", "Music", "Saved Games", "Public", "AppData", "Temp",
        };

        static readonly Regex BareDrive = new Regex(@"^[A-Za-z]:\\?$", RegexOptions.CultureInvariant);
        static readonly Regex Backslashes = new Regex(@"\\{2,}", RegexOptions.CultureInvariant);
        static readonly Regex EnvRoot = new Regex(@"^%([A-Za-z_][A-Za-z0-9_()]*)%(?=\\|$)", RegexOptions.CultureInvariant);

        // A path as Windows writes it: \ for / and for \\ (a network path keeps its leading \\), without its \\?\
        // (`prefix`), %USERPROFILE% and %LOCALAPPDATA% said in full.
        static string Normal(string raw, Who w, out string prefix)
        {
            string p = raw.Replace('/', '\\');
            prefix = "";
            if (p.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase)) { prefix = @"\\?\"; p = @"\\" + p.Substring(8); }
            else if (p.StartsWith(@"\\?\", StringComparison.Ordinal)) { prefix = @"\\?\"; p = p.Substring(4); }
            bool unc = p.StartsWith(@"\\", StringComparison.Ordinal);
            p = Backslashes.Replace(p, @"\");
            if (unc) p = @"\" + p;
            Match v = EnvRoot.Match(p);
            if (v.Success)
            {
                string name = v.Groups[1].Value, dir = null;
                if (name.Equals("USERPROFILE", StringComparison.OrdinalIgnoreCase)) dir = w.Profile;
                else if (name.Equals("LOCALAPPDATA", StringComparison.OrdinalIgnoreCase)) dir = w.LocalAppData;
                if (!string.IsNullOrEmpty(dir)) p = Clean(dir) + p.Substring(v.Length);
            }
            return p;
        }

        // The self-tests (larpslop.exe --selftest runs them): a made-up player, never this PC's.
        public static int SelfTest(List<string> failures, out int total)
        {
            Who a = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"D:\Games\Copy One" };
            Who b = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"C:\Users\avery\Games\Copy" };
            Who o = new Who { User = "O'Brien", Machine = "OBRIEN-LAPTOP", Profile = @"C:\Users\O'Brien", LocalAppData = @"C:\Users\O'Brien\AppData\Local", GameDir = @"D:\Games\Copy One" };
            Who z = new Who { User = "Zoë Ñúñez", Machine = "ZOË-PC", Profile = @"C:\Users\Zoë Ñúñez", LocalAppData = @"C:\Users\Zoë Ñúñez\AppData\Local", GameDir = @"D:\Games\Copy One" };
            Who l = new Who { User = "larp", Machine = "PC", Profile = @"C:\Users\larp", LocalAppData = @"C:\Users\larp\AppData\Local", GameDir = @"D:\Games\Copy One" };
            Who mx = new Who { User = "Max", Machine = "PC", Profile = @"C:\Users\Max", LocalAppData = @"C:\Users\Max\AppData\Local", GameDir = @"D:\Max\Copy" };
            // (the game's folder at a drive's root, a share's, on the Desktop, the profile itself; joined to the user's name)
            Who er = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"E:\" };
            Who sr = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"\\nas\share" };
            Who dk = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"C:\Users\avery\Desktop" };
            Who pf = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"C:\Users\avery" };
            Who us = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"D:\Games\avery_copy" };
            Who dg = new Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"D:\Games\avery2" };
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
                // an apostrophe in a user or folder name (the profile's own folders, larp's storage line)
                new object[] { o, @"title          7952987A, storage C:\Users\O'Brien\AppData\Local\larpslop\data\7952987A\storage (2048 MB)",
                                  @"title          7952987A, storage %LOCALAPPDATA%\larpslop\data\7952987A\storage (2048 MB)" },
                new object[] { o, @"D:\Tom's SSD\cache\x", "<folder>" },
                new object[] { o, @"open 'C:\Users\O'Brien\Documents\a.txt' for O'Brien's PC", "open '<folder>' for <user>'s PC" },
                // paths the launcher wrote as %USERPROFILE%, %LOCALAPPDATA% or another %NAME%
                new object[] { a, @"larp.exe: %USERPROFILE%\OneDrive - Contoso\Desktop\LARPSLOP\larp.exe", "larp.exe: <folder>" },
                new object[] { a, @"caches: moving %USERPROFILE%\Documents\Jan Novak\cache, then %TEMP%\x y.txt", "caches: moving <folder>, then <folder>" },
                new object[] { a, @"copied C:\x and \\nas\Jan Novak\f.txt", "copied <folder> and <folder>" },
                new object[] { a, @"log %LOCALAPPDATA%\larpslop\logs\a.log", @"log %LOCALAPPDATA%\larpslop\logs\a.log" },
                new object[] { b, @"%userprofile%\Games\Copy\x.exe", @"%USERPROFILE%\Games\Copy\x.exe" },
                // a name with spaces as the path's last part
                new object[] { a, @"caches: not moved to E:\Jan Novak: no room", "caches: not moved to <folder>: no room" },
                new object[] { a, @"Error: the replacement shaders' folder D:\my sr cannot be read: Access is denied.",
                                  "Error: the replacement shaders' folder <folder> cannot be read: Access is denied." },
                new object[] { a, @"open C:\Users\avery\Documents\notes for X.txt now", "open <folder> now" },
                new object[] { a, @"caches: moving C:\a\cache to D:\Tax 2026, done", "caches: moving <folder> to <folder>, done" },
                new object[] { a, @"switches: LARP_SHADER_REPLACE=D:\my in sr LARP_FRAME_RATE=30", "switches: LARP_SHADER_REPLACE=<folder> LARP_FRAME_RATE=30" },
                new object[] { a, "opened \"E:\\Jan Novak\\in the end\" ok", "opened \"<folder>\" ok" },
                new object[] { a, @"D:\Games\Copy One started", @"D:\Games\Copy One started" },
                // JSON's and Rust's doubled backslashes: still JSON afterwards, the game's folder kept as it was written
                new object[] { a, "\"cache_dir\":\"D:\\\\Private\\\\Tax 2026\\\\cache\",\"exe\":\"D:\\\\Games\\\\Copy One\\\\game.exe\"",
                                  "\"cache_dir\":\"<folder>\",\"exe\":\"D:\\\\Games\\\\Copy One\\\\game.exe\"" },
                new object[] { a, "relaunch: started pid=4 args=[\"run\", \"C:\\\\Users\\\\avery\\\\Copy Two\\\\game.exe\"]", "relaunch: started pid=4 args=[\"run\", \"<folder>\"]" },
                // network paths: \\server, \\?\UNC\, as JSON writes them; a drive alone stays
                new object[] { a, @"\\NAS-01\backup\Tom's saves\x.zip copied", "<folder> copied" },
                new object[] { a, @"\\?\UNC\nas\share\dir\f.txt", @"\\?\<folder>" },
                new object[] { a, "\"\\\\\\\\nas\\\\share\\\\f\"", "\"<folder>\"" },
                new object[] { a, @"free space on D:\ is low", @"free space on D:\ is low" },
                // names in other scripts
                new object[] { z, @"C:\Users\Zoë Ñúñez", "<folder>" },
                new object[] { z, @"cache C:\Users\Zoë Ñúñez\AppData\Local\larp\cache", @"cache %LOCALAPPDATA%\larp\cache" },
                new object[] { z, "made by Zoë Ñúñez on ZOË-PC", "made by <user> on <pc>" },
                new object[] { z, @"C:\Users\张伟\Desktop\x.log", "<folder>" },
                // a name that is a word the logs use: left in the text, replaced inside a kept path
                new object[] { l, "2026-12-08T20:01:00.0Z  INFO larp_gpu::hostmem: card memory, MB: in use 9000 of a budget of 10000; the PC's memory shared with the card in use 900",
                                  "2026-12-08T20:01:00.0Z  INFO larp_gpu::hostmem: card memory, MB: in use 9000 of a budget of 10000; the PC's memory shared with the card in use 900" },
                new object[] { l, @"larp: cache C:\Users\larp\AppData\Local\larp\cache\x", @"larp: cache %LOCALAPPDATA%\larp\cache\x" },
                new object[] { mx, @"D:\Max\Copy\game.exe at max 30 fps, Max", @"D:\<user>\Copy\game.exe at max 30 fps, Max" },
                new object[] { a, @"D:\Games\avery\x.dll and D:\Games\Copy One\avery\y.dll", @"<folder> and D:\Games\Copy One\<user>\y.dll" },
                // what a bug report needs stays: versions, times, card names, codes
                new object[] { a, "LARPSLOP 0.7.2, AMD Radeon RX 7900 XTX, driver 32.0.21025.1, 0x887A0006 at 21:16:59 (2048 MB)",
                                  "LARPSLOP 0.7.2, AMD Radeon RX 7900 XTX, driver 32.0.21025.1, 0x887A0006 at 21:16:59 (2048 MB)" },
                // a last folder with a joining word, " - " or a word like a file's: to the clause's end, the log's own last
                // words left
                new object[] { a, @"pipeline_cache_dir = D:\Pipelines for Jan Novak", "pipeline_cache_dir = <folder>" },
                new object[] { a, @"- Game settings at the start: pipeline_cache_dir = D:\Pipelines for Jan Novak; texture_detail = 1 level down",
                                  "- Game settings at the start: pipeline_cache_dir = <folder>; texture_detail = 1 level down" },
                new object[] { a, @"2026-12-15 10:00:00 saves: looked through 3 folders in D:\Backup of Jan Novak (12 ms): 2 saves",
                                  "2026-12-15 10:00:00 saves: looked through 3 folders in <folder> (12 ms): 2 saves" },
                new object[] { a, @"2026-12-15 10:00:00 old caches: 1000 bytes left in E:\Cache from Jan Novak; offered to delete them",
                                  "2026-12-15 10:00:00 old caches: 1000 bytes left in <folder>; offered to delete them" },
                new object[] { a, @"2026-12-15 10:00:00 caches: moving E:\Cache for Jan to F:\LARP, 5 bytes in 1 files",
                                  "2026-12-15 10:00:00 caches: moving <folder> to <folder>, 5 bytes in 1 files" },
                new object[] { a, @"2026-12-15 10:00:00 saves: looked through 3 folders in %USERPROFILE%\OneDrive - Contoso (12 ms): none",
                                  "2026-12-15 10:00:00 saves: looked through 3 folders in <folder> (12 ms): none" },
                new object[] { a, @"saves: imported 2 from D:\Tax 2026 - Jan Novak", "saves: imported 2 from <folder>" },
                new object[] { a, @"[ERROR] failed to open D:\Backup of Jan Novak: Access is denied. (os error 5)", "[ERROR] failed to open <folder>: Access is denied. (os error 5)" },
                new object[] { a, @"Access to the path 'D:\Backup of Jan Novak' is denied.", "Access to the path '<folder>' is denied." },
                new object[] { a, @"Access to the path 'D:\Novak, Jan (2)' is denied.", "Access to the path '<folder>' is denied." },
                new object[] { a, @"saves: looked through 3 folders in D:\Jan Novak (12 ms)", "saves: looked through 3 folders in <folder> (12 ms)" },
                new object[] { a, @"saves: imported 2 from D:\Tax.2026 Jan Novak (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { a, @"switches: LARP_LOG=info LARP_SHADER_REPLACE=E:\Mods - Jan Novak LARP_D3D12_DRED=1",
                                  "switches: LARP_LOG=info LARP_SHADER_REPLACE=<folder> LARP_D3D12_DRED=1" },
                new object[] { a, @"saves: the look in D:\Jan Novak was stopped after 3 folders (12 ms)", "saves: the look in <folder> was stopped after 3 folders (12 ms)" },
                new object[] { a, @"caches: moved to E:\Jan Novak in 12 s", "caches: moved to <folder> in 12 s" },
                new object[] { a, @"> larp.exe run D:\Jan Novak --console series-x", "> larp.exe run <folder> --console series-x" },
                // a space other than ' ' in the last folder
                new object[] { a, "saves: imported 2 from D:\\Jan\u00A0Novak (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { a, "saves: imported 2 from D:\\\u5C71\u7530\u3000\u592A\u90CE (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { a, "saves: imported 2 from D:\\Jan\u202FNovak", "saves: imported 2 from <folder>" },
                new object[] { a, "D:\\Jan\u00A0Novak\\saves.zip", "<folder>" },
                // the game's folder at a root, on the Desktop or the profile itself: no path kept as the game's
                new object[] { er, @"saves: imported 2 from E:\Private\Tax 2026\Jan Novak (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { sr, @"saves: imported 2 from \\nas\share\Private\Jan Novak (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { dk, @"saves: imported 2 from C:\Users\avery\Desktop\Private\Jan Novak CV (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { pf, @"saves: imported 2 from C:\Users\avery\Documents\Private\Tax 2026 (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { a, @"saves: imported 2 from E:\Private\Tax 2026\Jan Novak (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                // a save ZIP's own folder names in the launcher's save-import
                new object[] { a, @"2026-12-15 10:00:00.000  saves: looking in %USERPROFILE%\Documents\Saves of Jan Novak.zip failed: Could not find a part of the path 'C:\Users\avery\AppData\Local\larpslop\save-import\zip\Saves of Jan Novak\SARC0020\v3'.",
                                  @"2026-12-15 10:00:00.000  saves: looking in <folder> failed: Could not find a part of the path '%LOCALAPPDATA%\larpslop\save-import\zip\<folder>'." },
                new object[] { a, @"saves: importing SARC0020 failed copying: Could not find file '%LOCALAPPDATA%\larpslop\save-import\zip\Backup Jan Novak\SARC0020\v3\1'.",
                                  @"saves: importing SARC0020 failed copying: Could not find file '%LOCALAPPDATA%\larpslop\save-import\zip\<folder>'." },
                new object[] { a, @"%LOCALAPPDATA%\larpslop\save-import\zip\Jan Novak failed", @"%LOCALAPPDATA%\larpslop\save-import\zip\<folder> failed" },
                // a .. out of a kept folder
                new object[] { a, @"opened %LOCALAPPDATA%\larpslop\..\..\..\Documents\Private\Tax 2026.pdf", "opened <folder>" },
                new object[] { a, @"opened D:\Games\Copy One\..\..\Private\Tax-2026.pdf", "opened <folder>" },
                // other ways to write a path
                new object[] { a, @"saves: imported 2 from //nas/share/Jan/Private (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { a, @"saves: imported 2 from C:Private\Jan\Tax (12 ms)", "saves: imported 2 from <folder> (12 ms)" },
                new object[] { a, @"saves: imported 2 from \\?\Volume{0a1b2c3d-0000-0000-0000-000000000000}\Private\Jan (12 ms)", @"saves: imported 2 from \\?\<folder> (12 ms)" },
                new object[] { a, @"error at \Device\HarddiskVolume3\Private\Jan\Tax (os error 5)", "error at <folder> (os error 5)" },
                new object[] { a, @"navigated to file:///D:/Private/Jan/Tax.html", "navigated to file:///<folder>" },
                new object[] { a, @"saves: imported 2 from \\?\UNC\nas\share\Jan\Private (12 ms)", @"saves: imported 2 from \\?\<folder> (12 ms)" },
                new object[] { a, "see https://example.com/a/b and x // y", "see https://example.com/a/b and x // y" },
                // the user's or the computer's name next to _ or a digit
                new object[] { us, @"larp.exe: D:\Games\avery_copy\larp.exe", @"larp.exe: D:\Games\<user>_copy\larp.exe" },
                new object[] { dg, @"larp.exe: D:\Games\avery2\larp.exe", @"larp.exe: D:\Games\<user>2\larp.exe" },
                new object[] { a, "pc DESKTOP-K7Q2_backup", "pc <pc>_backup" },
            };
            int passed = 0;
            foreach (object[] c in cases)
            {
                string got = Text((string)c[1], (Who)c[0]);
                if (got == (string)c[2]) passed++;
                else failures.Add("redact \"" + c[1] + "\" gave \"" + got + "\", wanted \"" + c[2] + "\"");
            }
            total = cases.Length;
            // redacted twice: the same (the summary redacts its cause line, already redacted, again)
            string moved = null;
            foreach (object[] c in cases)
            {
                string again = Text((string)c[2], (Who)c[0]);
                if (again != (string)c[2] && moved == null) moved = "\"" + c[2] + "\" to \"" + again + "\"";
            }
            total++;
            if (moved == null) passed++; else failures.Add("redact twice changed " + moved);

            // a value that is one path (a setting, a switch, a line of Extra): to its end, joining words and all
            object[][] values = {
                new object[] { a, @"D:\my in sr", "<folder>" },
                new object[] { a, @"LARP_SHADER_REPLACE=D:\Tax (2026), old", "LARP_SHADER_REPLACE=<folder>" },
                new object[] { a, "LARP_CACHE_DIR=E:\\Jan in Novak\nLARP_LOG=info\r\n$env:LARP_SHADER_REPLACE = 'F:\\my sr';",
                                  "LARP_CACHE_DIR=<folder>\nLARP_LOG=info\r\n$env:LARP_SHADER_REPLACE = '<folder>';" },
                new object[] { a, @"D:\Games\Copy One\game.exe", @"D:\Games\Copy One\game.exe" },
                new object[] { o, @"C:\Users\O'Brien\AppData\Local\larp\cache", @"%LOCALAPPDATA%\larp\cache" },
                new object[] { a, "1 level down", "1 level down" },
                new object[] { a, @"pipeline_cache_dir = D:\my sr cannot be read", "pipeline_cache_dir = <folder>" },
                new object[] { a, "LARP_SHADER_REPLACE=E:\\Mods - Jan Novak\nLARP_LOG=info", "LARP_SHADER_REPLACE=<folder>\nLARP_LOG=info" },
                new object[] { er, @"E:\Private\Tax 2026\Jan Novak", "<folder>" },
                new object[] { a, @"LARP_SHADER_REPLACE=D:\Games\Copy One\..\..\Private\Tax-2026", "LARP_SHADER_REPLACE=<folder>" },
            };
            foreach (object[] c in values)
            {
                string got = Value((string)c[1], (Who)c[0]);
                total++;
                if (got == (string)c[2]) passed++;
                else failures.Add("redact value \"" + c[1] + "\" gave \"" + got + "\", wanted \"" + c[2] + "\"");
            }
            return passed;
        }
    }

    // One .zip for a bug report: the session's log, larp's crash log for the game and its stall reports (when there
    // are), the launcher's settings, the game's settings file, the launcher's own log, the PC check, a summary of the
    // PC, and summary.md (Summary: the few lines a bug report or the chat needs first).
    static class Export
    {
        // The most of the launcher's own log put in the .zip (its newest part).
        const int LauncherLogBytes = 256 * 1024;

        // The name a report's .zip is offered under: after the session it is of (its start, to the second), so that
        // reports of several sessions made one after another do not take each other's name; the launcher's own log,
        // which spans sessions, under a name of its own and the time of the export. A name already in `folder` gets
        // "-2", "-3", ... (the dialog still asks before it writes over a file the player picks).
        public static string SuggestedName(string folder, string id, DateTime now)
        {
            DateTime? start = Sessions.StartOf(id);
            string stem = (start.HasValue ? "larpslop-log-" : "larpslop-launcher-") +
                          (start ?? now).ToString("yyyyMMdd-HHmmss", Inv);
            string name = stem + ".zip";
            for (int n = 2; Taken(folder, name); n++)
                name = stem + "-" + n.ToString(Inv) + ".zip";
            return name;
        }

        static bool Taken(string folder, string name)
        {
            if (string.IsNullOrEmpty(folder)) return false;
            try
            {
                string p = Path.Combine(folder, name);
                return File.Exists(p) || Directory.Exists(p);
            }
            catch (Exception) { return false; }
        }

        public static void Zip(string target, string logPath, string logName, GameInfo game, bool hide, Dictionary<string, object> pcCheck)
        {
            Redact.Who who = Redact.Who.Here(game != null ? game.Dir : null);
            Func<string, string> clean = delegate (string t) { return hide ? Redact.Text(t, who) : t; };
            // (a setting's value is one thing: a folder named in it runs to its end)
            Func<string, string> value = delegate (string t) { return hide ? Redact.Value(t, who) : t; };
            Write(target, delegate (ZipArchive zip)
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
                // (a session that ended before larp said the title's id: the one LARPSLOP runs)
                bool crashes = CopyLines(zip, "crashes.log", Path.Combine(Places.Data, titleId ?? Places.TitleId, "crashes.log"), clean);
                bool stalls = CopyLines(zip, "stalls.log", Path.Combine(Places.Data, "stalls.log"), clean);
                // (the JSON files: their values redacted before they are written, so they stay JSON)
                Text(zip, "settings.json", Settings(value));
                // (a line of it is key = value: a folder in it runs to the line's end)
                bool ini = CopyLines(zip, "settings.ini", GameControls.FilePath, value);
                // (the launcher's log exported: it is the log above, whole)
                bool session = logName != "launcher.log";
                string launcherLog = session ? Sessions.LauncherLogText(LauncherLog.PathOf, Path.Combine(Path.GetDirectoryName(LauncherLog.PathOf), "launcher.old.log"), LauncherLogBytes) : "";
                if (launcherLog.Length > 0) Text(zip, "launcher.log", clean(launcherLog));
                if (pcCheck != null) Text(zip, "pc-check.json", PcCheckText(pcCheck, clean));
                string pc = PcSummary(game);
                string madeAt = DateTime.Now.ToString("yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture);
                Text(zip, "pc.txt", clean("This PC and the versions installed at the export (" + madeAt + "), not necessarily as they were in the session.\r\n" + pc));
                if (session) Text(zip, "summary.md", Summary(logPath, game != null ? game.Version : "", pc, GameControls.FilePath, clean));
                // (what the session itself ran with: its log's first lines, when its launcher recorded them)
                bool recorded = session && Sessions.ReadRun(logPath).Recorded;
                Text(zip, "README.txt",
                    "Made by LARPSLOP " + Build.Version + " on " + madeAt + ".\r\n" +
                    (session ? "summary.md: the session in a few lines (the same text the launcher's \"Copy summary\" gives), to read first.\r\n" : "") +
                    (session ? (recorded ? "The session's own launcher version, switches, game version and game settings are the log's first lines (\"# LARPSLOP launcher\" and \"# LARPSLOP run\").\r\n"
                                         : "The session's launcher version and switches are the log's first line; the launcher that ran it did not record the game's version or settings.\r\n") : "") +
                    (crashes ? "crashes.log is larp's own crash log for this game: the crash reports of every session, oldest first.\r\n" : "") +
                    (stalls ? "stalls.log is larp's report of each time the game made no frame for 20 s: what its threads waited for, oldest first.\r\n" : "") +
                    "settings.json is LARPSLOP's settings as they are at the export, not necessarily the session's.\r\n" +
                    (ini ? "settings.ini is the game's settings file as it is at the export (the F10 menu's and Settings' Controls and Display), not necessarily the session's.\r\n" : "") +
                    "pc.txt is this PC at the export.\r\n" +
                    (launcherLog.Length > 0 ? "launcher.log is LARPSLOP's own log (its newest part): updates, the PC check, every Play.\r\n" : "") +
                    (pcCheck != null ? "pc-check.json contains local system information and startup checks.\r\n" : "") +
                    (hide ? "The Windows user name, the computer name and folders outside the game's folder are replaced with <user>, <pc> and <folder>.\r\n"
                          : "Nothing was hidden: user name, computer name and folders are as they were.\r\n"));
            });
        }

        // A .zip made whole beside `target` (<target>.tmp), then put in its place in one step, so the file that was
        // there stays until the new one is complete. When anything fails, the .tmp is deleted and the error passed on.
        static void Write(string target, Action<ZipArchive> fill)
        {
            string tmp = target + ".tmp";
            try
            {
                using (FileStream f = new FileStream(tmp, FileMode.Create, FileAccess.Write))
                using (ZipArchive zip = new ZipArchive(f, ZipArchiveMode.Create)) fill(zip);
                if (!File.Exists(target)) File.Move(tmp, target);
                else
                {
                    try { File.Replace(tmp, target, null); }
                    catch (IOException)
                    {
                        // (a drive whose file system cannot replace in one step: as before, delete then move; a file
                        // another program holds stops this at the delete, and the old one stays)
                        if (!File.Exists(tmp)) throw;
                        File.Delete(target);
                        File.Move(tmp, target);
                    }
                }
            }
            catch (Exception)
            {
                try { File.Delete(tmp); } catch (Exception) { }
                throw;
            }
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

        static string Settings(Func<string, string> value)
        {
            try { return PublicSettings(File.ReadAllText(Places.SettingsFile, Encoding.UTF8), value); }
            catch (Exception) { return "null\n"; }
        }

        // The launcher's settings for a report, every string value through `value` (the redaction, when it is on)
        // before it is written: redacting the written JSON would meet its doubled backslashes and leave folder names,
        // and could leave it no longer JSON.
        static string PublicSettings(string json, Func<string, string> value)
        {
            // Profile names and the overrides of unrelated runs aren't part of a report.
            var values = Json.Read(json);
            values.Remove("profiles");
            values.Remove("last_working");
            values.Remove("last_working_at");
            return Readable(Json.Write(Cleaned(values, value))) + "\n";
        }

        // The PC check for a report, its strings through `clean` before it is written (the check itself is left as it
        // is: the window still shows it).
        static string PcCheckText(Dictionary<string, object> pcCheck, Func<string, string> clean)
        {
            return Compat.Indent(Readable(Json.Write(Cleaned(pcCheck, clean)))) + "\n";
        }

        // A copy of a tree of dictionaries, lists and values, each string through `clean`.
        static object Cleaned(object v, Func<string, string> clean)
        {
            if (v == null) return null;
            string s = v as string;
            if (s != null) return clean(s);
            System.Collections.IDictionary map = v as System.Collections.IDictionary;
            if (map != null)
            {
                Dictionary<string, object> d = new Dictionary<string, object>();
                foreach (System.Collections.DictionaryEntry e in map) d[Convert.ToString(e.Key, Inv)] = Cleaned(e.Value, clean);
                return d;
            }
            System.Collections.IEnumerable list = v as System.Collections.IEnumerable;
            if (list != null)
            {
                List<object> l = new List<object>();
                foreach (object o in list) l.Add(Cleaned(o, clean));
                return l;
            }
            if (v is ValueType) return v;                                   // numbers, true and false
            return Cleaned(Json.Read(Json.Write(v)), clean);                // any other object, as the serializer writes it
        }

        // JavaScriptSerializer writes < > & ' as < > & ': put back as they are (still JSON), so
        // <folder> and O'Brien read as they do in the other files.
        static string Readable(string json)
        {
            StringBuilder b = new StringBuilder(json.Length);
            for (int i = 0; i < json.Length; i++)
            {
                char c = json[i];
                if (c != '\\' || i + 1 >= json.Length) { b.Append(c); continue; }
                if (json[i + 1] == 'u' && i + 5 < json.Length)
                {
                    string hex = json.Substring(i + 2, 4).ToLowerInvariant();
                    string put = hex == "003c" ? "<" : hex == "003e" ? ">" : hex == "0026" ? "&" : hex == "0027" ? "'" : null;
                    if (put != null) { b.Append(put); i += 5; continue; }
                }
                b.Append(c).Append(json[i + 1]);                            // any other escape, as it was
                i++;
            }
            return b.ToString();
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

        // ---------------------------------------------------------------- the summary

        // The most a summary takes: one message in the chat (2000 characters), with room to spare.
        public const int SummaryMost = 1900;
        // The tail of the log looked through for its telling lines.
        const int SummaryTailBytes = 192 * 1024;

        // How a session ended, the cause in a few words (app.js CAUSE_SHORT says the same on the page).
        static readonly Dictionary<string, string> CauseWords = new Dictionary<string, string> {
            { "cpu", "processor lacks instructions" }, { "vcrt", "Visual C++ runtime missing" }, { "os", "Windows too old" },
            { "gpu-removed", "graphics card stopped" }, { "commit", "Windows ran out of memory" }, { "version", "a different game version" },
            { "files", "shader files missing or unreadable" }, { "driver", "graphics driver crashed" }, { "title", "the game's code crashed" },
            { "self", "a bug in larp.exe" }, { "panic", "a bug in larp.exe" }, { "abort", "an internal error" }, { "error", "stopped on an error" },
            { "oldgpu", "card lacks a DirectX 12 feature" }, { "nodevice", "DirectX 12 didn't start" }, { "nomesh", "card lacks mesh shaders" },
        };
        static readonly Regex Stamp = new Regex(@"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.\d+)?Z\s+", RegexOptions.CultureInvariant);
        static readonly Regex Telling = new Regex(@"\b(WARN|ERROR|FATAL)\b|panicked at|\blarp: (?:unhandled exception|host GPU failure|Windows commit limit)|^\s*Error: |device removed|0x887A00",
                                                  RegexOptions.CultureInvariant);

        // The session in a few lines of Markdown, for a bug report or the chat: LARPSLOP's and the game's versions, how
        // the session ended and why, its figures, the PC (`pc`: PcSummary's lines), the switches it ran with, what the
        // game's settings file (`iniPath`) sets, then the log's last telling lines (warnings, errors, the end) in a code
        // block, as many as fit in SummaryMost. Every part goes through `clean` (the redaction, when it is on).
        // `gameVersion` and `iniPath`: the copy's version and the game's settings file now, said as now's only where the
        // session's own were not recorded (a log of a launcher before the run line, Sessions.RunLine).
        public static string Summary(string logPath, string gameVersion, string pc, string iniPath, Func<string, string> clean)
        {
            string id = Path.GetFileName(logPath);
            Sessions.End end = Sessions.ReadEnd(Sessions.TailText(logPath, 4096));
            Sessions.RunInfo run = Sessions.ReadRun(logPath);
            List<string> switches = run.Switches;
            bool dred = run.Dred;
            // the figures and the cause: the end line's; else (no end line, or an older launcher's) from the log, as the
            // list shows them
            SessionFigures f = null;
            SessionCause c = null;
            if (end != null && end.Measured) { f = end.Figures; c = end.Cause; }
            else Sessions.Measured(logPath, end != null ? Sessions.CodeOf(end.Code) : null, end != null ? end.How : "unknown", out f, out c);

            StringBuilder b = new StringBuilder();
            // The session's own version, not this launcher's: it may have updated between the crash and the export.
            b.Append("**LARPSLOP ").Append(run.Launcher ?? "(version unknown)").Append("**");
            // the game's version the session ran: recorded at its start; else not known (now's said as now's)
            if (run.Recorded) b.Append(", game ").Append(run.Game ?? "(version unknown)");
            else
            {
                b.Append(", game version not recorded");
                if (!string.IsNullOrEmpty(gameVersion)) b.Append(" (").Append(gameVersion).Append(" installed now)");
            }
            if (run.Console != null) b.Append(", as ").Append(run.Console == "series-s" ? "Series S" : "Series X");
            b.Append('\n');
            DateTime? start = Sessions.StartOf(id);
            string when = start.HasValue ? start.Value.ToString("d MMM HH:mm", CultureInfo.InvariantCulture) : id;
            b.Append("- Session: ").Append(when);
            if (end == null) b.Append(", running or its end not recorded");
            else
            {
                b.Append(", ").Append(Minutes(end.Seconds)).Append(", ").Append(end.How);
                if (end.How != "closed" && end.How != "stopped") b.Append(" (code ").Append(end.Code).Append(')');
            }
            if (c != null)
            {
                string w;
                b.Append(": ").Append(CauseWords.TryGetValue(c.Id, out w) ? w : c.Id);
                if (c.Reason != null) b.Append(", ").Append(c.Reason);
                if (c.Module != null && c.Id != "title") b.Append(", in ").Append(c.Module);
            }
            b.Append('\n');
            if (c != null && c.Where != null) b.Append("- Card was in: ").Append(c.Where).Append('\n');
            if (c != null && c.GenerationChange != null) b.Append("- Last frame generation change: ").Append(c.GenerationChange).Append('\n');
            if (f != null)
            {
                Sessions.FillMemory(logPath, f);
                b.Append("- Figures: ").Append(f.FpsAvg.ToString("0.#", Inv)).Append(" fps average, ").Append(f.AtCapPct.ToString("0", Inv))
                 .Append("% at the ").Append(f.Cap.ToString(Inv)).Append(" fps cap");
                // (larp measures the frame times in 5 s windows: these are the windows' typical values, not the
                // session's pooled percentiles; the longest is the session's)
                if (f.Median.HasValue || f.P99.HasValue)
                {
                    b.Append(", frame times (median of the 5 s windows)");
                    if (f.Median.HasValue) b.Append(" median ").Append(f.Median.Value.ToString("0.#", Inv)).Append(" ms");
                    if (f.P99.HasValue) b.Append(f.Median.HasValue ? "," : "").Append(" p99 ").Append(f.P99.Value.ToString("0.#", Inv)).Append(" ms");
                }
                if (f.Longest.HasValue) b.Append(", longest ").Append(f.Longest.Value.ToString("0", Inv)).Append(" ms");
                string mem = MemoryWords(f);
                if (mem.Length > 0) b.Append(", ").Append(mem);
                b.Append('\n');
                if (!string.IsNullOrEmpty(f.Card) && (pc ?? "").IndexOf(f.Card, StringComparison.OrdinalIgnoreCase) < 0)
                    b.Append("- Card in the session: ").Append(f.Card).Append('\n');
            }
            // (the PC as the summary finds it now: not necessarily as it was in the session)
            bool pcHead = false;
            foreach (string line in (pc ?? "").Split('\n'))
            {
                string t = line.Trim();
                int colon = t.IndexOf(':');
                if (colon < 0 || t.StartsWith("Launcher:", StringComparison.Ordinal) || t.StartsWith("Game:", StringComparison.Ordinal)) continue;
                if (!pcHead) { b.Append("- This PC now:\n"); pcHead = true; }
                b.Append("  - ").Append(t.Substring(0, colon + 1)).Append(' ').Append(t.Substring(colon + 1).Trim()).Append('\n');
            }
            b.Append("- Crash data (DRED): ").Append(dred ? "on" : "off").Append('\n');
            if (end != null && end.Generator != null) b.Append("- Frame generator: ").Append(end.Generator).Append('\n');
            if (end != null && end.Rates != null) b.Append("- Last frame sample: ").Append(end.Rates).Append('\n');
            if (end != null && end.Fsr != null) b.Append("- FSR upscaler: ").Append(end.Fsr).Append('\n');
            // (the switches and the game's settings: as many as fit in SummaryListMost each, so the log's lines keep
            // their room)
            if (switches.Count > 0) b.Append("- Switches: ").Append(Fit(switches, " ", SummaryListMost)).Append('\n');
            // the game's settings the session started with (the run line); a session before it: not known, and the file
            // as it is now said as now's
            if (run.Recorded)
            {
                List<string> at = run.IniParts();
                b.Append("- Game settings at the start: ")
                 .Append(run.Ini == "unreadable" ? "the settings file could not be read" : at.Count > 0 ? Fit(at, "; ", SummaryListMost) : run.Ini == "missing" ? "no settings file (all at their defaults)" : "all at their defaults")
                 .Append('\n');
            }
            else
            {
                List<string> ini = IniChangeParts(iniPath);
                b.Append("- Game settings: not recorded for this session");
                if (ini.Count > 0) b.Append(" (settings.ini now: ").Append(Fit(ini, "; ", SummaryListMost)).Append(')');
                b.Append('\n');
            }
            string top = clean(b.ToString());

            // the log's telling lines, newest kept first, each once (a run of the same line counted); whole lines only
            string tail = Sessions.TailLines(logPath, SummaryTailBytes);
            List<string> all = new List<string>(tail.Split('\n'));
            List<string> picked = new List<string>();
            int last = all.Count;
            for (int i = all.Count - 1; i >= 0; i--)
            {
                string t = all[i].TrimEnd('\r');
                if (t.Length == 0 || t.StartsWith("# LARPSLOP: ended", StringComparison.Ordinal) || t.StartsWith(Sessions.RunPrefix, StringComparison.Ordinal)) continue;
                bool recent = last - i <= 6;
                if (!recent && !Telling.IsMatch(t)) continue;
                picked.Add(Short(t));
            }
            List<string> lines = new List<string>();
            string code = "Last lines of the log:\n```text\n", close = "```\n";
            int room = SummaryMost - top.Length - code.Length - close.Length;
            string prev = null;
            int same = 0;
            foreach (string raw in picked)
            {
                string t = clean(raw), key = TimeOfDay.Replace(t, "");     // (the same line at another time: the same)
                if (key == prev) { same++; continue; }
                if (same > 0 && lines.Count > 0) lines[lines.Count - 1] += " (x" + (same + 1) + ")";
                same = 0;
                prev = key;
                if (t.Length + 1 + 8 > room) break;      // (8: room for its " (x999)")
                room -= t.Length + 1 + 8;
                lines.Add(t);
            }
            if (same > 0 && lines.Count > 0) lines[lines.Count - 1] += " (x" + (same + 1) + ")";
            if (lines.Count == 0) return top;
            lines.Reverse();
            return top + code + string.Join("\n", lines.ToArray()) + "\n" + close;
        }

        static readonly Regex TimeOfDay = new Regex(@"^\d\d:\d\d:\d\d ", RegexOptions.CultureInvariant);

        // The most characters of the summary's switches and of its game settings, each (a longer list ends in "(and N
        // more)"): with the cause, the figures and the PC they leave room for the log's last lines.
        const int SummaryListMost = 300;

        // Items joined with `sep`, as many as fit in `most` characters (the first cut to fit), then "(and N more)".
        static string Fit(List<string> items, string sep, int most)
        {
            StringBuilder b = new StringBuilder();
            int i = 0;
            for (; i < items.Count; i++)
            {
                string one = items[i];
                if (i == 0 && one.Length > most) one = one.Substring(0, most - 1) + "\u2026";
                if (i > 0 && b.Length + sep.Length + one.Length > most) break;
                if (i > 0) b.Append(sep);
                b.Append(one);
            }
            if (i < items.Count) b.Append(" (and ").Append((items.Count - i).ToString(Inv)).Append(" more)");
            return b.ToString();
        }

        // The card's memory in a few words: its peak, and the budget only as the lines said it at the same moment as
        // the use (the peak and the least budget come from different moments: their difference is no overage).
        public static string MemoryWords(SessionFigures f)
        {
            if (f == null || !f.CardMbPeak.HasValue) return "";
            StringBuilder b = new StringBuilder("card memory up to ").Append(f.CardMbPeak.Value.ToString(Inv)).Append(" MB");
            if (f.CardSamples.HasValue && f.CardSamples.Value > 0)
            {
                long n = f.CardSamples.Value, over = f.CardOverSamples ?? 0;
                // (the overage is the largest of any sample's, not the peak's: the peak may have been within its budget)
                if (over > 0)
                    b.Append(" (over its budget in ").Append(over.ToString(Inv)).Append(" of ").Append(n.ToString(Inv)).Append(n == 1 ? " sample" : " samples")
                     .Append(", by up to ").Append((f.CardOverMb ?? 0).ToString(Inv)).Append(" MB)");
                else b.Append(n == 1 ? " (within its budget in the 1 sample)" : " (within its budget in all " + n.ToString(Inv) + " samples)");
            }
            else if (f.CardBudgetMb.HasValue) b.Append(" (lowest budget said ").Append(f.CardBudgetMb.Value.ToString(Inv)).Append(" MB; whether it went over was not recorded)");
            return b.ToString();
        }

        // A log line made short: the time of day only (larp's UTC as this PC's time, as the session's start is said), one
        // space for a run of them, at most 200 characters.
        static string Short(string line)
        {
            string t = SessionStats.Plain(line);
            Match m = Stamp.Match(t);
            DateTime at;
            if (m.Success && DateTime.TryParseExact(m.Groups[1].Value, "yyyy-MM-dd'T'HH:mm:ss", Inv, DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal, out at))
                t = at.ToLocalTime().ToString("HH:mm:ss", Inv) + " " + t.Substring(m.Length);
            t = Regex.Replace(t, @"\s{2,}", " ").Trim();
            return t.Length > 200 ? t.Substring(0, 199) + "…" : t;
        }

        static string Minutes(double s)
        {
            if (s < 60) return Math.Round(s).ToString(Inv) + " s";
            double m = Math.Round(s / 60);
            return m < 60 ? m.ToString(Inv) + " min" : Math.Floor(m / 60).ToString(Inv) + " h " + (m % 60).ToString(Inv) + " min";
        }

        // What the game's settings file sets, in one line: its values that are not `default` (the keys counted, not
        // listed); "" when it sets nothing or is not there.
        public static string IniChanges(string path) { return string.Join("; ", IniChangeParts(path).ToArray()); }

        // ...one item each.
        static List<string> IniChangeParts(string path)
        {
            try
            {
                if (path == null || !File.Exists(path)) return new List<string>();
                bool crlf;
                Dictionary<string, string> set = new Dictionary<string, string>(StringComparer.Ordinal);
                List<string> order = new List<string>();
                foreach (string l in GameControls.Lines(File.ReadAllText(path, Encoding.UTF8), out crlf))
                {
                    string k, v;
                    if (!GameControls.Entry(l, out k, out v)) continue;
                    if (!set.ContainsKey(k)) order.Add(k);
                    set[k] = v;
                }
                List<string> said = new List<string>();
                int keys = 0;
                foreach (string k in order)
                {
                    string v = set[k];
                    if (v.Equals("default", StringComparison.OrdinalIgnoreCase)) continue;
                    if (k.StartsWith("key_", StringComparison.Ordinal)) { keys++; continue; }
                    said.Add(k + " = " + v);
                }
                if (keys > 0) said.Add(keys == 1 ? "1 key changed" : keys + " keys changed");
                return said;
            }
            catch (Exception) { return new List<string>(); }
        }

        static readonly CultureInfo Inv = CultureInfo.InvariantCulture;

        // The tests (--selftest): a made-up session's summary (a made-up player's folders in it, redacted).
        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0, count = 0;
            Action<string, bool, string> check = delegate (string name, bool ok, string seen)
            {
                count++;
                if (ok) passed++; else failures.Add("summary " + name + (seen != null ? ": got " + seen : ""));
            };
            string root = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
            try
            {
                Directory.CreateDirectory(root);
                string log = Path.Combine(root, "larpslop-20261207-210400.log"), ini = Path.Combine(root, "settings.ini");
                DateTime now = new DateTime(2026, 12, 10, 16, 20, 1);
                string first = SuggestedName(root, Path.GetFileName(log), now);
                string second = SuggestedName(root, "larpslop-20261207-210415.log", now);
                check("two sessions exported together", first == "larpslop-log-20261207-210400.zip" &&
                      second == "larpslop-log-20261207-210415.zip", first + " " + second);
                File.WriteAllText(Path.Combine(root, first), "keep");
                File.WriteAllText(Path.Combine(root, "larpslop-log-20261207-210400-2.zip"), "keep");
                string again = SuggestedName(root, Path.GetFileName(log), now);
                check("repeat export avoids existing files", again == "larpslop-log-20261207-210400-3.zip", again);
                string own = SuggestedName(root, Sessions.LauncherLogId, now);
                check("launcher log has its own name", own == "larpslop-launcher-20261210-162001.zip", own);
                check("no folder, no clash looked for", SuggestedName(null, Path.GetFileName(log), now) == "larpslop-log-20261207-210400.zip", null);
                check("a missing session version stays unknown", Sessions.ParseRun(new List<string> { "# LARPSLOP launcher invalid; console series-x;" }).Launcher == null, null);
                string pub = PublicSettings("{\"profiles\":{\"p:Private\":{}},\"last_working\":{\"extra\":\"previous\"},\"frame_rate\":\"60\"}", delegate (string t) { return t; });
                check("export omits other profiles", !pub.Contains("Private") && !pub.Contains("previous") && pub.Contains("frame_rate"), pub);
                var spaced = Sessions.ParseRun(new List<string> { "# LARPSLOP launcher " + Build.Version + "; console series-x; switches: LARP_TEXTURE_DETAIL=1 level down LARP_FRAME_RATE=40" });
                check("switches with spaces stay together", spaced.Switches.Count == 2 && spaced.Switches[0] == "LARP_TEXTURE_DETAIL=1 level down", null);
                StringBuilder l = new StringBuilder();
                l.Append("# LARPSLOP launcher 0.3.9; console series-x; switches: LARP_D3D12_DRED=1 LARP_FRAME_RATE=30 LARP_LOG=info LARP_PLAIN_SAVES=1\n");
                l.Append("> larp.exe run \"D:\\Games\\Copy One\\game.exe\" --execute --console series-x   (2026-12-07 21:04:00)\n");
                for (int i = 0; i < 3000; i++) l.Append("2026-12-07T21:05:00.123456Z  INFO larp_gpu::host: 30.0 fps, 33.3 ms/frame, 4000 draws/frame\n");
                l.Append("2026-12-07T21:16:58.5Z  WARN larp_gpu::host: card memory over budget, C:\\Users\\avery\\AppData\\Local\\Temp\\x.txt\n");
                l.Append("2026-12-07T21:16:59.5Z  WARN larp_gpu::host: card memory over budget, C:\\Users\\avery\\AppData\\Local\\Temp\\x.txt\n");
                l.Append("larp: host GPU failure: device removed 0x887A0006 on DESKTOP-K7Q2\n");
                l.Append("# LARPSLOP: ended 2026-12-07T21:17:00.0000000Z after 780 s, code 0x887A0006, crashed; play 700; fps 29.5; cap 30; at-cap 71.2; " +
                         "median 33.3; p99 49.5; longest 120.4; frames 21000; card-mb 8836; shared-mb 5300; card-budget-mb 7096; cause gpu-removed; reason 0x887A0006; " +
                         "generation FSR 2x about 41 s into play; " +
                         "where phase 12: the world > layer: the present's copy (graphics queue, command 5 of 9: CopyTextureRegion, last done Barrier); line larp: host GPU failure\n");
                File.WriteAllText(log, l.ToString(), new UTF8Encoding(false));
                File.WriteAllText(ini, "[picture]\ntexture_detail = 1 level down\nupscaler = default\n[keys]\nkey_jump = X\nkey_crouch = default\n", new UTF8Encoding(false));
                Redact.Who who = new Redact.Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"D:\Games\Copy One" };
                string s = Summary(log, "1.0.2.0", "Launcher:  LARPSLOP 0.3.9\r\nGame:      version 1.0.2.0\r\nCard:      AMD Radeon RX 6600, 8 GB\r\nMemory:    32 GB\r\n",
                                   ini, delegate (string t) { return Redact.Text(t, who); });
                check("fits one chat message", s.Length <= SummaryMost, s.Length.ToString(Inv));
                // (a log before the run line: the game's version not known; the one installed now said as now's)
                check("version from the session header", s.StartsWith("**LARPSLOP 0.3.9**, game version not recorded (1.0.2.0 installed now), as Series X\n", StringComparison.Ordinal), s.Substring(0, Math.Min(100, s.Length)));
                check("the end and its cause", s.Contains("- Session: 7 Dec 21:04, 13 min, crashed (code 0x887A0006): graphics card stopped, 0x887A0006\n"), s);
                check("where the card was", s.Contains("- Card was in: phase 12: the world > layer: the present's copy (graphics queue, command 5 of 9: CopyTextureRegion, last done Barrier)\n"), s);
                check("last generation change", s.Contains("- Last frame generation change: FSR 2x about 41 s into play\n"), s);
                // (the 5 s windows' p99 said as such; the peak and the least budget, from different moments, no overage)
                check("the figures", s.Contains("- Figures: 29.5 fps average, 71% at the 30 fps cap, frame times (median of the 5 s windows) median 33.3 ms, p99 49.5 ms, longest 120 ms, " +
                                                "card memory up to 8836 MB (lowest budget said 7096 MB; whether it went over was not recorded)\n") && !s.Contains("over it by"), s);
                check("the PC, now, not the versions again", s.Contains("- This PC now:\n  - Card: AMD Radeon RX 6600, 8 GB\n") && !s.Contains("- Launcher:") && !s.Contains("- Game:"), s);
                check("crash data and the switches, not the launcher's own", s.Contains("- Crash data (DRED): on\n") &&
                      s.Contains("- Switches: LARP_D3D12_DRED=1 LARP_FRAME_RATE=30\n"), s);
                check("the game settings not recorded, now's said as now's", s.Contains("- Game settings: not recorded for this session (settings.ini now: texture_detail = 1 level down; 1 key changed)\n") &&
                      !s.Contains("at the start"), s);
                // (larp's UTC times said in this PC's time, as the session's start is)
                string at1659 = new DateTime(2026, 12, 7, 21, 16, 59, DateTimeKind.Utc).ToLocalTime().ToString("HH:mm:ss", Inv);
                check("the telling lines, a run counted, the fps lines left out", s.Contains("```text\n") && s.Contains(at1659 + " WARN larp_gpu::host: card memory over budget, <folder> (x2)\n") &&
                      s.Contains("larp: host GPU failure: device removed 0x887A0006 on <pc>\n") && s.EndsWith("```\n", StringComparison.Ordinal), s);
                check("no name or folder of the player's", !s.Contains("avery") && !s.Contains("DESKTOP-K7Q2"), s);
                check("settings.ini changes, none", IniChanges(Path.Combine(root, "none.ini")) == "", null);

                // a session of a launcher that records the run: its own game version and settings, not now's; the
                // switches' folders hidden; the overage from the same moments (the end line's, then the log's own)
                string runIni = Path.Combine(root, "run.ini");
                File.WriteAllText(runIni, "; the game's own\n[picture]\ntexture_detail = 2 levels down\nupscaler = FSR\nresolution = default\n[untested]\nrt_dynamic_shadows = off\n" +
                                          "[controls]\nmouse_look = off\n[keys]\nkey_jump = X\nkey_map = M\nkey_crouch = default\n", new UTF8Encoding(false));
                string runLine = Sessions.RunLine("1.0.1.0", runIni);
                Sessions.RunInfo parsed = Sessions.ParseRun(new List<string> { "# LARPSLOP launcher 0.6.1; console series-s; switches: LARP_FRAME_RATE=60 LARP_LOG=info " +
                                                                                 "LARP_SHADER_REPLACE=C:\\Users\\avery\\sr; not passed on: x", "# LARPSLOP: placed 2 saves", runLine });
                check("run line read back", parsed.Recorded && parsed.Launcher == "0.6.1" && parsed.Console == "series-s" && parsed.Game == "1.0.1.0" && parsed.Ini == "read" &&
                      parsed.Picture.Count == 3 && parsed.Picture["texture_detail"] == "2 levels down" && parsed.Picture["rt_dynamic_shadows"] == "off" &&
                      parsed.Controls.Count == 1 && parsed.Controls["mouse_look"] == "off" && parsed.Keys == 2 &&
                      string.Join(" ", parsed.Switches.ToArray()) == "LARP_FRAME_RATE=60 LARP_SHADER_REPLACE=C:\\Users\\avery\\sr", runLine);
                Dictionary<string, object> pj = parsed.ToJson(delegate (string t) { return Redact.Text(t, who); });
                string shownSwitches = string.Join(" ", ((List<string>)pj["switches"]).ToArray());
                check("run shown with folders hidden", !Json.Write(pj).Contains("avery") && shownSwitches == "LARP_FRAME_RATE=60 LARP_SHADER_REPLACE=<folder>", shownSwitches);
                Sessions.RunInfo none = Sessions.ParseRun(new List<string> { "# LARPSLOP launcher 0.5.1; console series-x; switches: LARP_LOG=info" });
                Dictionary<string, object> nj = none.ToJson(delegate (string t) { return t; });
                check("no run line: not recorded, nothing of now's", !none.Recorded && none.Launcher == "0.5.1" && nj["game"] == null && nj["picture"] == null && nj["keys"] == null &&
                      none.Switches.Count == 0, Json.Write(nj));
                Sessions.RunInfo missing = Sessions.ParseRun(new List<string> { Sessions.RunLine(null, Path.Combine(root, "gone.ini")) });
                check("run line, no settings file", missing.Recorded && missing.Game == null && missing.Ini == "missing" && missing.Picture.Count == 0 && missing.Keys == 0, null);
                check("run line is one line", runLine.IndexOf('\n') < 0 && runLine.StartsWith(Sessions.RunPrefix, StringComparison.Ordinal), runLine);

                string log2 = Path.Combine(root, "larpslop-20261208-200000.log");
                StringBuilder l2 = new StringBuilder();
                l2.Append("# LARPSLOP launcher 0.6.1; console series-x; switches: LARP_FRAME_RATE=60 LARP_LOG=info\n").Append(runLine).Append('\n');
                l2.Append("2026-12-08T20:01:00.0Z  INFO larp_gpu::hostmem: card memory, MB: in use 9000 of a budget of 10000; the PC's memory shared with the card in use 900; x\n");
                l2.Append("2026-12-08T20:01:30.0Z  INFO larp_gpu::hostmem: card memory, MB: in use 7400 of a budget of 7120; the PC's memory shared with the card in use 900; x\n");
                l2.Append("# LARPSLOP: ended 2026-12-08T20:30:00.0000000Z after 1800 s, code 0, closed; play 1700; fps 58; cap 60; at-cap 80; median 16.7; p99 25; " +
                          "frames 99000; card-mb 9000; card-budget-mb 7120; cause none\n");
                File.WriteAllText(log2, l2.ToString(), new UTF8Encoding(false));
                string s2 = Summary(log2, "1.0.9.9", "Card:      AMD Radeon RX 6600, 8 GB\r\n", ini, delegate (string t) { return Redact.Text(t, who); });
                check("the session's own game version", s2.StartsWith("**LARPSLOP 0.6.1**, game 1.0.1.0, as Series X\n", StringComparison.Ordinal) && !s2.Contains("1.0.9.9"), s2);
                check("the session's own game settings", s2.Contains("- Game settings at the start: resolution") == false &&
                      s2.Contains("- Game settings at the start: rt_dynamic_shadows = off; texture_detail = 2 levels down; upscaler = FSR; mouse_look = off; 2 keys changed\n") &&
                      !s2.Contains("1 level down"), s2);
                // (an older end line over a log with the card-memory lines: the overage from those, at the same moments)
                // (the peak, 9000 of 10000, was within; a later sample was 280 over: not "at that moment")
                check("the overage from the log's same-moment lines", s2.Contains("card memory up to 9000 MB (over its budget in 1 of 2 samples, by up to 280 MB)"), s2);
                SessionFigures within = new SessionFigures { CardMbPeak = 9000, CardBudgetMb = 7000, CardSamples = 4, CardOverSamples = 0, CardOverMb = 0 };
                check("memory within its budget", MemoryWords(within) == "card memory up to 9000 MB (within its budget in all 4 samples)", MemoryWords(within));

                // the export's JSON files: values redacted before they are written, so each stays JSON and keeps no
                // name or folder of a made-up player with an apostrophe in his name
                Redact.Who obrien = new Redact.Who { User = "O'Brien", Machine = "OBRIEN-LAPTOP", Profile = @"C:\Users\O'Brien", LocalAppData = @"C:\Users\O'Brien\AppData\Local", GameDir = @"D:\Games\Copy One" };
                Dictionary<string, object> stored = new Dictionary<string, object> {
                    { "exe", @"D:\Games\Copy One\game.exe" }, { "cache_dir", @"D:\Private\Tax 2026\cache" },
                    { "export_dir", @"C:\Users\O'Brien\OneDrive - Contoso\Desktop" }, { "import_dir", @"\\NAS-01\backup\Tom's saves" },
                    { "save_zip_dir", @"%USERPROFILE%\Documents\Jan Novak" }, { "extra", "LARP_SHADER_REPLACE=E:\\my in sr\nLARP_LOG=info" },
                    { "pipelines_partial", @"C:\Users\O'Brien\AppData\Local\larp\cache" }, { "frame_rate", "60" }, { "window", "10,20,1280,800,0" },
                    { "auto_update", true }, { "profiles", new Dictionary<string, object> { { "p:Jan's", new Dictionary<string, object>() } } },
                };
                string sj = PublicSettings(Json.Write(stored), delegate (string t) { return Redact.Value(t, obrien); });
                Dictionary<string, object> sb = Json.Read(sj);
                Func<string, object> sv = delegate (string k) { object o; return sb.TryGetValue(k, out o) ? o : null; };
                check("settings.json redacted and still JSON", sb.Count == 10 && (string)sv("exe") == @"D:\Games\Copy One\game.exe" && (string)sv("cache_dir") == "<folder>" &&
                      (string)sv("export_dir") == "<folder>" && (string)sv("import_dir") == "<folder>" && (string)sv("save_zip_dir") == "<folder>" &&
                      (string)sv("extra") == "LARP_SHADER_REPLACE=<folder>\nLARP_LOG=info" && (string)sv("pipelines_partial") == @"%LOCALAPPDATA%\larp\cache" &&
                      (string)sv("window") == "10,20,1280,800,0" && true.Equals(sv("auto_update")) && sj.Contains("\"<folder>\""), sj);
                check("settings.json keeps no name or folder", !Regex.IsMatch(sj, "Brien|Contoso|Private|Tax|Novak|NAS-01|Tom|my in sr|Jan"), sj);
                Dictionary<string, object> row = new Dictionary<string, object> {
                    { "id", "disk" }, { "status", "warn" }, { "reason", @"The cache folder D:\Private\Tax 2026\cache has 3 GB free." },
                    { "reasons", new List<string> { @"moved from C:\Users\O'Brien\AppData\Local\larp\cache" } }, { "freeGb", 3.5 },
                };
                Dictionary<string, object> pcIn = new Dictionary<string, object> {
                    { "verdict", "ok" }, { "untested", new List<string> { "gpu" } }, { "rows", new List<object> { row } },
                    { "facts", new Dictionary<string, object> { { "gpu", new Dictionary<string, object> { { "error", @"\\?\UNC\nas\share\x.dll missing" } } }, { "ram", 32 } } },
                };
                string pj2 = PcCheckText(pcIn, delegate (string t) { return Redact.Text(t, obrien); });
                Dictionary<string, object> pb = Json.Read(pj2);
                object rowsBack, factsBack;
                System.Collections.IList rl = pb.TryGetValue("rows", out rowsBack) ? rowsBack as System.Collections.IList : null;
                Dictionary<string, object> r0 = rl != null && rl.Count == 1 ? rl[0] as Dictionary<string, object> : null;
                Dictionary<string, object> fb = pb.TryGetValue("facts", out factsBack) ? factsBack as Dictionary<string, object> : null;
                check("pc-check.json redacted and still JSON", r0 != null && fb != null && (string)r0["reason"] == "The cache folder <folder> has 3 GB free." &&
                      (string)((System.Collections.IList)r0["reasons"])[0] == @"moved from %LOCALAPPDATA%\larp\cache" && Convert.ToDouble(r0["freeGb"], Inv) == 3.5 &&
                      (string)((Dictionary<string, object>)fb["gpu"])["error"] == @"\\?\<folder> missing" && Convert.ToInt32(fb["ram"], Inv) == 32 &&
                      !pj2.Contains("Brien") && !pj2.Contains("Tax"), pj2);
                check("the PC check itself left as it was", (string)row["reason"] == @"The cache folder D:\Private\Tax 2026\cache has 3 GB free.", null);

                // a failed export: the old file stays, no .tmp is left; a good one replaces the old file
                string zipAt = Path.Combine(root, "report.zip");
                File.WriteAllText(zipAt, "old");
                bool threw = false;
                try { Write(zipAt, delegate (ZipArchive z) { Text(z, "a.txt", "x"); throw new IOException("the disk is full"); }); }
                catch (IOException) { threw = true; }
                check("a failed export leaves the old file and no .tmp", threw && File.ReadAllText(zipAt) == "old" && !File.Exists(zipAt + ".tmp"), null);
                Write(zipAt, delegate (ZipArchive z) { Text(z, "a.txt", "new"); });
                string inside = null;
                using (FileStream zs = File.OpenRead(zipAt))
                using (ZipArchive za = new ZipArchive(zs, ZipArchiveMode.Read))
                using (StreamReader zr = new StreamReader(za.GetEntry("a.txt").Open())) inside = zr.ReadToEnd();
                check("an export over an old file replaces it", inside == "new" && !File.Exists(zipAt + ".tmp"), inside);

                // the launcher's log: whole lines; just after it moved to launcher.old.log, the old one's end first
                UTF8Encoding utf8 = new UTF8Encoding(false);
                string nowLog = Path.Combine(root, "launcher.log"), oldLog = Path.Combine(root, "launcher.old.log"), three = Path.Combine(root, "three.log");
                StringBuilder ol = new StringBuilder();
                for (int i = 0; i < 100; i++) ol.Append("2026-12-09 10:00:00.000  old line ").Append(i.ToString(Inv)).Append("\r\n");
                File.WriteAllText(oldLog, ol.ToString(), utf8);
                File.WriteAllText(nowLog, "2026-12-09 11:00:00.000  new line 1\r\n2026-12-09 11:00:01.000  new line 2\r\n", utf8);
                string ll = Sessions.LauncherLogText(nowLog, oldLog, 1000);
                check("the launcher log after a move: the old one's end first, whole lines", ll.StartsWith("2026-12-09 10:00:00.000  old line ", StringComparison.Ordinal) &&
                      ll.Contains("old line 99\r\n2026-12-09 11:00:00.000  new line 1\r\n") && ll.EndsWith("new line 2\r\n", StringComparison.Ordinal) && utf8.GetByteCount(ll) <= 1000,
                      ll.Substring(0, Math.Min(60, ll.Length)));
                File.WriteAllText(three, "aaa\nbbb\nccc\n", utf8);
                check("a log's end cut at a line", Sessions.TailLines(three, 8) == "bbb\nccc\n" && Sessions.TailLines(three, 7) == "ccc\n" && Sessions.TailLines(three, 99) == "aaa\nbbb\nccc\n", null);

                // the summary's lists capped, so the log's lines keep their room
                StringBuilder manySw = new StringBuilder("# LARPSLOP launcher 0.7.2; console series-x; switches:");
                for (int i = 0; i < 40; i++) manySw.Append(" LARP_TEST_SWITCH_").Append(i.ToString("00", Inv)).Append("=a long value for a test");
                StringBuilder manyIni = new StringBuilder("[picture]\n");
                for (int i = 0; i < 40; i++) manyIni.Append("setting_").Append(i.ToString("00", Inv)).Append(" = a fairly long value for this setting\n");
                string manyIniPath = Path.Combine(root, "many.ini");
                File.WriteAllText(manyIniPath, manyIni.ToString(), utf8);
                string log3 = Path.Combine(root, "larpslop-20261209-120000.log");
                File.WriteAllText(log3, manySw + "\n" + Sessions.RunLine("1.0.2.0", manyIniPath) + "\n" +
                                        "larp: unhandled exception 0xc0000005 at larp-image-0123456789abcdef.dll+0x23cf683 (write 0x0)\n" +
                                        "# LARPSLOP: ended 2026-12-09T12:10:00.0000000Z after 600 s, code 0xC0000005, crashed; stats none; cause title; reason 0xc0000005; line x\n", utf8);
                string s3 = Summary(log3, "1.0.2.0", "Card:      AMD Radeon RX 6600, 8 GB\r\n", ini, delegate (string t) { return Redact.Text(t, who); });
                check("a long list of switches and settings: capped, the log's lines kept", s3.Length <= SummaryMost && s3.Contains("- Switches: LARP_TEST_SWITCH_00=") &&
                      Regex.IsMatch(s3, @"- Switches: [^\n]{1,300} \(and \d+ more\)\n") && Regex.IsMatch(s3, @"- Game settings at the start: [^\n]{1,300} \(and \d+ more\)\n") &&
                      s3.Contains("```text\n") && s3.Contains("larp: unhandled exception 0xc0000005"), s3.Length + " " + s3);

                // a session without its end line (the PC froze): its figures and cause from the log, as the list has them
                string log4 = Path.Combine(root, "larpslop-20261209-130000.log");
                StringBuilder l4 = new StringBuilder("# LARPSLOP launcher 0.7.2; console series-x; switches: LARP_FRAME_RATE=30 LARP_LOG=info\n");
                for (int i = 0; i <= 12; i++)
                {
                    string at = new DateTime(2026, 12, 9, 12, 1, 0, DateTimeKind.Utc).AddSeconds(5 * i).ToString("yyyy-MM-dd'T'HH:mm:ss", Inv);
                    l4.Append(at).Append(".0Z  INFO larp_gpu::host: 30.0 fps, 33.3 ms/frame, 4000 draws/frame\n");
                    l4.Append(at).Append(".1Z  INFO larp_gpu::host: times between presents over 150 frames: shortest 30.1 ms, median 33.0, 95th percentile 40.2, 99th 45.0, longest 50.0\n");
                }
                l4.Append("larp: unhandled exception 0xc0000005 at larp-image-0123456789abcdef.dll+0x23cf683 (write 0x0)\n");
                File.WriteAllText(log4, l4.ToString(), utf8);
                string s4 = Summary(log4, "1.0.2.0", "Card:      AMD Radeon RX 6600, 8 GB\r\n", ini, delegate (string t) { return Redact.Text(t, who); });
                check("no end line: the figures and the cause from the log", s4.Contains("- Session: 9 Dec 13:00, running or its end not recorded: the game's code crashed, 0xc0000005\n") &&
                      s4.Contains("- Figures: 30 fps average, 100% at the 30 fps cap"), s4);

                // folders named with a joining word or " - " in the switches, the game's settings and the last lines:
                // none of their names in the summary
                string log5 = Path.Combine(root, "larpslop-20261215-100000.log");
                File.WriteAllText(log5, "# LARPSLOP launcher 0.7.2; console series-x; switches: LARP_LOG=info LARP_SHADER_REPLACE=E:\\Mods - Jan Novak LARP_D3D12_DRED=1\n" +
                                        Sessions.RunPrefix + "{\"v\":1,\"game\":\"1.0.2.0\",\"ini\":\"read\",\"picture\":{\"texture_detail\":\"1 level down\"}," +
                                        "\"controls\":{\"pipeline_cache_dir\":\"D:\\\\Pipelines for Jan Novak\"},\"keys\":0}\n" +
                                        "2026-12-15T10:00:01Z  INFO larp: started\n" +
                                        "2026-12-15T10:00:02Z ERROR larp: failed to open D:\\Backup of Jan Novak: Access is denied. (os error 5)\n", utf8);
                string s5 = Summary(log5, "1.0.2.0", "Card:      AMD Radeon RX 6600, 8 GB\r\n", ini, delegate (string t) { return Redact.Text(t, who); });
                check("folders with joining words and dashes hidden in the summary", !Regex.IsMatch(s5, "Jan|Novak|Mods|Pipelines|Backup") &&
                      s5.Contains("- Switches: LARP_SHADER_REPLACE=<folder> LARP_D3D12_DRED=1\n") && s5.Contains("pipeline_cache_dir = <folder>") &&
                      s5.Contains("failed to open <folder>: Access is denied. (os error 5)"), s5);

                // crash data: the switches given, not a refused Extra line in the header that names it
                check("crash data from the switches given", !Sessions.ParseRun(new List<string> { "# LARPSLOP launcher 0.7.2; console series-x; switches: LARP_LOG=info; not passed on: " +
                      "$env:LARP_D3D12_DRED = '1': PowerShell's form; write LARP_D3D12_DRED=1 here" }).Dred &&
                      Sessions.ParseRun(new List<string> { "# LARPSLOP launcher 0.7.2; console series-x; switches: LARP_D3D12_DRED=1 LARP_LOG=info" }).Dred, null);

                // the list's order: when each log was last written, not the clock its name says
                string[] named = { Path.Combine(root, "larpslop-20261201-100000.log"), Path.Combine(root, "larpslop-20261205-100000.log"), Path.Combine(root, "larpslop-20261203-100000.log") };
                foreach (string n in named) File.WriteAllText(n, "x", utf8);
                File.SetLastWriteTimeUtc(named[0], new DateTime(2026, 12, 9, 10, 0, 0, DateTimeKind.Utc));     // (its clock was behind at Play)
                File.SetLastWriteTimeUtc(named[1], new DateTime(2026, 12, 5, 11, 0, 0, DateTimeKind.Utc));
                File.SetLastWriteTimeUtc(named[2], new DateTime(2026, 12, 5, 11, 0, 0, DateTimeKind.Utc));
                List<FileInfo> order = Sessions.Newest(named);
                check("sessions newest first by their last write", order.Count == 3 && order[0].Name == "larpslop-20261201-100000.log" &&
                      order[1].Name == "larpslop-20261205-100000.log" && order[2].Name == "larpslop-20261203-100000.log",
                      string.Join(" ", order.ConvertAll<string>(delegate (FileInfo one) { return one.Name; }).ToArray()));
            }
            catch (Exception e) { check("made", false, e.Message); }
            finally { try { Directory.Delete(root, true); } catch (Exception) { } }
            total = count;
            return passed;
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
