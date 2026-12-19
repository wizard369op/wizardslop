// LARPSLOP launcher: what a game session's output says about how it went and why it ended.
//   SessionStats is fed every line of larp.exe's output while the game runs (Run.Wait's line callback), or a
//   finished session's log (OfLog: a session whose log has no end line, the launcher having been closed).
//   The figures come from the two lines larp prints every 5 s (crates\larp-gpu\src\host.rs: the frame rate and the
//   times between presents); the card's memory from two debug lines (only a diagnostics build of larp prints them).
//   The cause is the first fatal line, or an exit code, by the causes' table (Causes, CauseOf).
// The host sends these as numbers and ids; the page writes every word.
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Text.RegularExpressions;

namespace LarpSlop
{
    // How a session went (null when the world was on for less than SessionStats.ShortestPlay).
    class SessionFigures
    {
        public long PlaySeconds;                 // the time between the lines of play, from the first fps line with 1,000
                                                 // draws or more (a gap over SessionStats.Gap and a relaunch's loading left out)
        public long Frames;                      // frames counted (the frame-times lines after the first one)
        public double FpsAvg;                    // Frames over the seconds those lines cover
        public int Cap = 30;                     // the session's frame-rate cap (30 when its log does not say: the one
                                                 // cap of the launchers before Settings had a choice)
        public double AtCapPct;                  // % of the fps lines (one every 5 s) at the cap: half a frame under it or more
        public double? Median;                   // ms between presents: the median of the lines' medians
        public double? P99;                      // ms: the median of the lines' 99th percentiles (each line covers about
                                                 // 5 s: a typical window's 99th, not the whole session's pooled one)
        public double? Longest;                  // ms: the longest time between two presents
        // larp counts the draws dropped for a missing pipeline over one second and prints, every 5 s, that second's
        // average per frame, rounded (crates\larp-gpu\src\host.rs): one second sampled in five.
        public long? DroppedMax;                 // the most draws a frame dropped, as one fps line said it
        public double? DroppedPct;               // % of the fps lines that said 1 or more (draws dropped in the
                                                 // other four seconds, or under 0.5 a frame, are not seen)
        public long? CardMbPeak, SharedMbPeak;   // MB in use at the most: the card's own, the PC's shared with it
        public long? CardBudgetMb;               // MB: the system's budget of the card's memory for the game, the least
                                                 // larp's card-memory lines said (crates\larp-gpu\src\hostmem.rs short_line)
        // Over the budget, from lines that say the use and the budget at the same moment only (larp's card-memory line,
        // the debug "video memory as the system counts it" line): the samples, how many were over, and by how much at
        // most. Null: no such line (an older end line, or a log without them). The peak above and the least budget are
        // from different moments, so their difference says nothing about an overage.
        public long? CardSamples, CardOverSamples, CardOverMb;
        public string Card;                      // the card the PC check found (larp's log does not name it)

        public Dictionary<string, object> ToJson()
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["playSeconds"] = PlaySeconds;
            d["fpsAvg"] = FpsAvg;
            d["cap"] = Cap;
            d["atCapPct"] = AtCapPct;
            d["median"] = Median.HasValue ? (object)Median.Value : null;
            d["p99"] = P99.HasValue ? (object)P99.Value : null;
            d["longest"] = Longest.HasValue ? (object)Longest.Value : null;
            d["droppedMax"] = DroppedMax.HasValue ? (object)DroppedMax.Value : null;
            d["droppedPct"] = DroppedPct.HasValue ? (object)DroppedPct.Value : null;
            d["frames"] = Frames;
            d["cardMbPeak"] = CardMbPeak.HasValue ? (object)CardMbPeak.Value : null;
            d["sharedMbPeak"] = SharedMbPeak.HasValue ? (object)SharedMbPeak.Value : null;
            d["cardBudgetMb"] = CardBudgetMb.HasValue ? (object)CardBudgetMb.Value : null;
            d["cardSamples"] = CardSamples.HasValue ? (object)CardSamples.Value : null;
            d["cardOverSamples"] = CardOverSamples.HasValue ? (object)CardOverSamples.Value : null;
            d["cardOverMb"] = CardOverMb.HasValue ? (object)CardOverMb.Value : null;
            d["card"] = Card;
            return d;
        }
    }

    // Why a session ended: an id of the causes' table (cpu, vcrt, os, gpu-removed, commit, version, files, driver,
    // title, self, panic, abort, error, oldgpu, nodevice, nomesh), the line that said so (redacted, at most 300
    // characters; null when the exit code alone said it), the code in that line (the card's removal reason, an
    // exception's code), the module a crash was in, and where in the frame the card was when it stopped (larp's
    // "card was in: ..." line after a removal with the card's crash data on, crates\larp-gpu\src\markers.rs; at
    // most 200 characters).
    class SessionCause
    {
        // GenerationChange: for a removed card only, the last frame generation change larp's renderer reported before
        // it ("FSR 2x about 41 s into play", "off ..."); what was running, not a finding that it was the cause.
        public string Id, Line, Reason, Module, Where, GenerationChange;
        public bool MeshRetry;

        public Dictionary<string, object> ToJson()
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["id"] = Id;
            d["line"] = Line;
            d["reason"] = Reason;
            d["module"] = Module;
            d["where"] = Where;
            d["meshRetry"] = MeshRetry;
            return d;
        }
    }

    class SessionStats
    {
        public const int PlayDraws = 1000;       // playing starts at the first fps line with this many draws
        public const double CapSlack = 0.5;      // an fps line this far under the cap or less is counted as at it (29.5 for 30)
        public const int CapUnsaid = 30;         // the cap of a session whose log does not say one
        public const double ShortestPlay = 30;   // seconds of play under which there are no figures
        public const int LongestLine = 300;      // a cause's line is cut to this (after the redaction)
        public const int LongestWhere = 200;     // a cause's "card was in" to this
        const int KeptLine = 2000;               // a candidate line is kept this long until then
        // Lines of play further apart than this (larp prints them every 5 s), or out of order: the PC slept or its clock
        // was set, and the time between is no play. Longer than any freeze a player sits through (larp's stall report
        // comes at 20 s), so such a freeze still counts, and is the longest frame.
        public const long Gap = 120 * TimeSpan.TicksPerSecond;

        static readonly CultureInfo Inv = CultureInfo.InvariantCulture;
        // ESC [ parameters, intermediates, a final letter (tracing's colours: ESC[2m, ESC[0m, ESC[32m ...)
        static readonly Regex Ansi = new Regex(@"\x1B\[[0-?]*[ -/]*[@-~]", RegexOptions.CultureInvariant);
        // Only the provider of a successfully created upscaler is evidence of the version in use.
        // The loader's list, header version and pin describe three different things.
        static readonly Regex FsrRuns = new Regex(@"\bruns=""?([0-9]+(?:\.[0-9]+){1,3})""?(?:\s|$)", RegexOptions.CultureInvariant);
        bool fsrFallback;
        public string FsrResult { get; private set; }
        public string GeneratorResult { get; private set; }
        public string RateResult { get; private set; }
        static readonly Regex FgVersion = new Regex(@"\bversion=""?([0-9]{1,4}(?:\.[0-9]{1,4}){1,3})""?(?:\s|$)", RegexOptions.CultureInvariant);
        static readonly Regex FgRates = new Regex(@"frame generation rates: game ([0-9]{1,6}\.[0-9]) fps, present calls ([0-9]{1,6}\.[0-9])/s(?:\s|$)", RegexOptions.CultureInvariant);
        bool meshOverride, meshRetry;
        internal const string RetryMesh = "4cc64e0e379e2541";
        static readonly Regex StoppedMesh = new Regex(@"; a list stopped at command ([0-9]{1,8}) of [0-9]{1,8} \(op 42\), commands [0-9]{1,8}\.\.[0-9]{1,8} between its barriers:", RegexOptions.CultureInvariant);

        // Only the exact command on this stopped list counts. A nearby draw, even
        // with the same hash on another queued list, does not identify the fault.
        internal static bool RetryCandidate(string s)
        {
            if (!s.Contains("; page fault at 0x")) return false;
            Match stopped = StoppedMesh.Match(s);
            if (!stopped.Success) return false;
            string target = "; command " + stopped.Groups[1].Value + " (op 42): mesh [mesh " + RetryMesh + ", pixel 35dff73759428365]";
            int at = stopped.Index + stopped.Length;
            while (at >= 0 && string.CompareOrdinal(s, at, "; command ", 0, 10) == 0)
            {
                int next = s.IndexOf(';', at + 1);
                if ((next < 0 ? s.Length : next) - at == target.Length && string.CompareOrdinal(s, at, target, 0, target.Length) == 0) return true;
                at = next;
            }
            return false;
        }
        // tracing's time at the start of a line: 2026-12-05T14:10:05.123456Z
        static readonly Regex StampRx = new Regex(@"^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?(?:Z|[+-]\d{2}:?\d{2})", RegexOptions.CultureInvariant);
        // the frame rate, the draws and the draws dropped (host.rs, every 5 s)
        static readonly Regex FpsRx = new Regex(@"(?:^|\s)(\d+(?:\.\d+)?) fps, (\d+(?:\.\d+)?) ms/frame\b.*?\b(\d+) draws/frame", RegexOptions.CultureInvariant);
        static readonly Regex DroppedRx = new Regex(@"\bdropped per frame: (\d+) without a host pipeline", RegexOptions.CultureInvariant);
        // the times between presents since the last such line (host.rs, every 5 s)
        static readonly Regex FrameTimesRx = new Regex(@"times between presents over (\d+) frames: shortest (\d+(?:\.\d+)?) ms, median (\d+(?:\.\d+)?), " +
                                                       @"95th percentile (\d+(?:\.\d+)?), 99th (\d+(?:\.\d+)?), longest (\d+(?:\.\d+)?)", RegexOptions.CultureInvariant);
        // the card's memory in use (host.rs, debug lines)
        static readonly Regex BudgetRx = new Regex(@"at the last look (\d+) MB of the card's and (\d+) MB of the PC's shared memory were in use", RegexOptions.CultureInvariant);
        // larp's card-memory line (info, every 30 s: crates\larp-gpu\src\hostmem.rs short_line): the card's own memory in
        // use, its budget, and the PC's memory shared with the card in use
        static readonly Regex CardLineRx = new Regex(@"card memory, MB: in use (\d+) of a budget of (\d+)\b.*?the PC's memory shared with the card in use (\d+)", RegexOptions.CultureInvariant);
        // (the card's own budget and use, then the shared memory's use: one moment's figures)
        static readonly Regex VideoMemoryRx = new Regex(@"the card's own: budget (\d+) MB, in use (\d+) MB.*?the PC's shared with the card: budget \d+ MB, in use (\d+) MB", RegexOptions.CultureInvariant);
        // an import of the title's images nothing could bind, under its "bound" line (apps\larp\src\run.rs, on stdout)
        static readonly Regex MissingRx = new Regex(@"^\s+missing\s+([^!\s]+)!", RegexOptions.CultureInvariant);
        // an exception nothing handled (crates\larp-loader\src\crash.rs): its code and the module it was in
        static readonly Regex UnhandledRx = new Regex(@"larp: unhandled exception (0x[0-9A-Fa-f]+) at ([^\s+]+)\+", RegexOptions.CultureInvariant);
        // a host GPU failure's removal reason (crates\larp-gpu\src\host.rs, fail)
        static readonly Regex RemovedRx = new Regex(@"device removed:[^;]*?\((0x[0-9A-Fa-f]{8})\)", RegexOptions.CultureInvariant);
        static readonly Regex AnyDxgiRx = new Regex(@"\((0x887[Aa][0-9A-Fa-f]{4})\)", RegexOptions.CultureInvariant);
        // where the card was when it stopped: the events open on a queue's stopped list (crates\larp-gpu\src\markers.rs,
        // card_was_in; the graphics queue's first), on a line of its own and in the failure's line, up to the next ';'
        static readonly Regex WasInRx = new Regex(@"card was in: ([^;\r\n]+)", RegexOptions.CultureInvariant);
        // a frame generation change, as the renderer takes it at a present (crates\larp-gpu\src\dlssfg.rs, switch):
        // "<FSR|DLSS> frame generation: on, <n> generated to each frame of the title (<n+1>x)", and its "off" line
        static readonly Regex GenerationRx = new Regex(@"\b(FSR|DLSS) frame generation: on, [1-3] generated to each frame of the title \(([234]x)\)", RegexOptions.CultureInvariant);
        const string GenerationOff = "frame generation: off; the title's frames are presented as they are";
        // a Rust panic, as the standard hook prints it: thread '<name>' panicked at <file>:<line>:<column>:
        static readonly Regex PanicRx = new Regex(@"^thread '[^']*' panicked at ", RegexOptions.CultureInvariant);
        // the title's storage (apps\larp\src\run.rs, on stdout)
        static readonly Regex TitleRx = new Regex(@"^title\s+([0-9A-Fa-f]{8})\b", RegexOptions.CultureInvariant);
        // the frame-rate cap: the switch in the launcher's first line of the log ("# LARPSLOP launcher <version>;
        // switches: ... LARP_FRAME_RATE=60 ..."), and larp's settings line, which says what it took ("...; fixed by the
        // environment: frame_rate=60 (LARP_FRAME_RATE)", crates\larp-hle\src\settings.rs, on stdout)
        const string Header = "# LARPSLOP launcher ";
        static readonly Regex HeaderCapRx = new Regex(@"; switches: (?:\S+ )*?LARP_FRAME_RATE=(\d{1,4})(?:[ ;]|$)", RegexOptions.CultureInvariant);
        static readonly Regex LarpCapRx = new Regex(@"\bframe_rate=(\d{1,4}) \(LARP_FRAME_RATE\)", RegexOptions.CultureInvariant);

        readonly object gate = new object();
        readonly Redact.Who who;

        // the clock: tracing's lines carry the time; println's do not, and take the last one seen
        bool stamped;
        long lastStamp;
        // the figures: in play now, ever; the play time added up line by line (Played); the frame-times lines' clock
        bool playing, played, anchored;
        long playFrom, lastPlay, playTicks, lastTimes, spanTicks;
        long fpsLines, droppedLines, droppedMax = -1;
        readonly List<double> rates = new List<double>();      // each fps line's (at the cap or not, once the cap is known)
        int capSaid, capTaken;                                  // the cap: the launcher's first line's, larp's (0: not said)
        long frames, counted;
        double longest = -1;
        readonly List<double> medians = new List<double>(), p99s = new List<double>();
        long cardPeak = -1, sharedPeak = -1, cardBudget = -1;
        long memSamples, memOver, memOverMax;                   // the use against the budget at one moment (Sample)
        // the causes, raw (cut to KeptLine; redacted when the cause is made)
        string fatalId, fatalLine, fatalReason, fatalModule;
        string illegalLine, illegalModule;                      // the first unhandled 0xc000001d (an instruction the
                                                                // processor lacks), in any module
        string panicLine, abortLine, errorLine, oldGpuLine, noDeviceLine, noMeshLine;
        string wasIn;                                           // the first "card was in" (null: none said)
        string generationChange;                                // the last frame generation change said (null: none)

        // `who`: the player to take out of a cause's line (Redact.Who.Here(<the game's folder>)).
        public SessionStats(Redact.Who who) { this.who = who ?? Redact.Who.Here(null); }

        // One line of the game's output (called from the output's and the errors' reader threads).
        public void Line(string raw)
        {
            if (raw == null) return;
            string s = raw.IndexOf('\x1B') >= 0 ? Plain(raw) : raw;
            lock (gate)
            {
                try { Take(s); }
                catch (Exception) { }               // a line that does not read as expected changes nothing
            }
        }

        // A finished session's log, read while it may still be open for writing. `whole`: read to its end (false: it
        // could not be opened or read through, another program holding it, so what it says may be short).
        public static SessionStats OfLog(string path, Redact.Who who, out bool whole)
        {
            SessionStats s = new SessionStats(who);
            whole = false;
            try
            {
                using (FileStream f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (StreamReader r = new StreamReader(f, Encoding.UTF8))
                {
                    string line;
                    while ((line = r.ReadLine()) != null) s.Line(line);
                }
                whole = true;
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            return s;
        }

        // A line without its colour codes.
        public static string Plain(string line)
        {
            return string.IsNullOrEmpty(line) || line.IndexOf('\x1B') < 0 ? line : Ansi.Replace(line, "");
        }

        // The title id of a session's "title          7952987A, storage ..." line, or null.
        public static string TitleId(string line)
        {
            if (line == null || !line.StartsWith("title", StringComparison.Ordinal)) return null;
            Match m = TitleRx.Match(Plain(line));
            return m.Success ? m.Groups[1].Value.ToUpperInvariant() : null;
        }

        void Take(string s)
        {
            // (the launcher's own line: the run's switches, and the Extra lines not passed on, which are nobody's cause)
            if (s.StartsWith(Header, StringComparison.Ordinal))
            {
                if (capSaid == 0) capSaid = Cap(HeaderCapRx.Match(s));
                meshOverride |= s.Contains("LARP_SKIP_MESH=");
                return;
            }
            // (the launcher's other lines: the run's settings, the saves placed, the end line: nobody's cause or figure)
            if (s.StartsWith("# LARPSLOP", StringComparison.Ordinal)) return;
            if (s.IndexOf("FSR: ", StringComparison.Ordinal) >= 0)
            {
                if (s.Contains("FSR: LARP_FSR_VERSION names no version the runtime offers"))
                {
                    fsrFallback = true;
                    FsrResult = "Requested FSR version unavailable";
                }
                else if (s.Contains("FSR: the title's upscaler context made"))
                {
                    Match active = FsrRuns.Match(s);
                    FsrResult = (active.Success ? "FSR " + active.Groups[1].Value : "FSR version unknown") +
                                (fsrFallback ? " (automatic fallback)" : "");
                }
                else if (s.Contains("FSR: the title's upscaler context was not made")) FsrResult = "FSR could not start";
            }
            if (capTaken == 0 && s.IndexOf("(LARP_FRAME_RATE)", StringComparison.Ordinal) > 0) capTaken = Cap(LarpCapRx.Match(s));
            long at;
            if (Stamp(s, out at)) { lastStamp = at; stamped = true; }
            else at = lastStamp;
            // (larp started itself again: the new process loads first, and play goes on from its first fps line of play)
            if (s.IndexOf("relaunch: started", StringComparison.Ordinal) >= 0) { playing = false; anchored = false; }
            // (an instruction the processor lacks: what exit 0xC000001D says, with where)
            if (illegalLine == null && s.IndexOf("larp: unhandled exception 0xc000001d", StringComparison.OrdinalIgnoreCase) >= 0)
            {
                Match u = UnhandledRx.Match(s);
                illegalLine = Keep(s);
                illegalModule = u.Success ? u.Groups[2].Value : null;
            }
            if (s.IndexOf(" ms/frame", StringComparison.Ordinal) > 0) { if (stamped) FpsLine(s, at); }
            else if (s.IndexOf("times between presents over ", StringComparison.Ordinal) >= 0) { if (stamped) FrameTimes(s, at); }
            else if (s.IndexOf(" MB of the card's and ", StringComparison.Ordinal) > 0) Memory(BudgetRx.Match(s));
            else if (s.IndexOf("video memory as the system counts it", StringComparison.Ordinal) >= 0) VideoMemory(VideoMemoryRx.Match(s));
            else if (s.IndexOf("card memory, MB: in use ", StringComparison.Ordinal) >= 0) CardLine(CardLineRx.Match(s));
            if (s.IndexOf("frame generation: ", StringComparison.Ordinal) >= 0) Generation(s, at);
            else if (s.Contains("frame generation rates: game "))
            {
                Match sample = FgRates.Match(s);
                if (sample.Success) RateResult = sample.Groups[1].Value + " game fps, " + sample.Groups[2].Value + " present calls/s";
            }
            if (wasIn == null && s.IndexOf("card was in: ", StringComparison.Ordinal) >= 0)
            {
                Match w = WasInRx.Match(s);
                if (w.Success) wasIn = Keep(w.Groups[1].Value.Trim());
            }
            if (fatalId == null) Causes(s);
        }

        // The renderer's line for a frame generation change taken at a present: kept as the last change, with how far into
        // play it came where play has started (a change before play has no time: picked in the settings at the start).
        void Generation(string s, long at)
        {
            string state = null;
            if (s.Contains("FSR frame generation: hybrid unavailable"))
            {
                GeneratorResult = "FSR Hybrid unavailable (2x fallback)";
                RateResult = null;
                return;
            }
            bool hybrid = s.Contains("FSR frame generation: submitted hybrid 4x");
            bool submitted = s.Contains("FSR frame generation: submitted 2x");
            if (hybrid || submitted || s.Contains("FSR frame generation: context made"))
            {
                if (!hybrid && !submitted && GeneratorResult == "FSR Hybrid 4x requested") return;
                Match loaded = FgVersion.Match(s);
                string version = loaded.Success ? " " + loaded.Groups[1].Value : "";
                GeneratorResult = hybrid ? "FSR Hybrid 4x (FSR" + (loaded.Success ? version : " midpoint") + ")" :
                    loaded.Success ? "FSR" + version + " (2x)" : "FSR 2x";
                return;
            }
            if (s.Contains("DLSS frame generation: feature made"))
            {
                if (GeneratorResult != null && GeneratorResult.StartsWith("DLSS ", StringComparison.Ordinal))
                    GeneratorResult = GeneratorResult.Replace(" requested", "");
                return;
            }
            if (s.Contains("XeSS frame generation: generating") && !s.Contains("generating failed")) state = "XeSS";
            else if (s.Contains(GenerationOff) || s.Contains("XeSS frame generation: off (none asked)")) state = "off";
            else
            {
                Match change = GenerationRx.Match(s);
                if (change.Success) state = change.Groups[1].Value + " " + change.Groups[2].Value;
            }
            if (state == null) return;
            if (state == "FSR 4x") state = "FSR Hybrid 4x";
            GeneratorResult = state == "off" || state == "XeSS" ? state : state + " requested";
            RateResult = null;
            if (played && stamped && at >= playFrom)
                state += " about " + ((at - playFrom) / TimeSpan.TicksPerSecond).ToString(Inv) + " s into play";
            generationChange = state;
        }

        void FpsLine(string s, long at)
        {
            Match m = FpsRx.Match(s);
            if (!m.Success) return;
            double fps = double.Parse(m.Groups[1].Value, Inv);
            long draws = long.Parse(m.Groups[3].Value, Inv);
            if (!playing)
            {
                if (draws < PlayDraws) return;
                playing = true;
                if (!played) { played = true; playFrom = at; }
                lastPlay = at;                      // (play counts from here: the loading before it is none)
            }
            fpsLines++;
            rates.Add(fps);
            Match d = DroppedRx.Match(s);
            if (d.Success)
            {
                long dropped = long.Parse(d.Groups[1].Value, Inv);
                if (dropped > droppedMax) droppedMax = dropped;
                if (dropped > 0) droppedLines++;
            }
            Played(at);
        }

        // The play time, line by line: what passed since the last line of play, unless that was backwards or longer
        // than Gap (the clock then goes on from this line).
        void Played(long at)
        {
            long since = at - lastPlay;
            if (since > 0 && since <= Gap) playTicks += since;
            lastPlay = at;
        }

        // Each frame-times line counts the frames since the one before. The first after playing starts counts
        // frames from before it, so it only starts the clock; the frames of the ones after it are the session's, and
        // the seconds since the one before. A line after a gap (Gap, or the clock set back) only starts the clock
        // again: its window holds the gap, and its longest frame would be the sleep.
        void FrameTimes(string s, long at)
        {
            if (!playing) return;
            Match m = FrameTimesRx.Match(s);
            if (!m.Success) return;
            Played(at);
            long since = at - lastTimes;
            bool first = !anchored;
            anchored = true;
            lastTimes = at;
            if (first || since <= 0 || since > Gap) return;
            long n = long.Parse(m.Groups[1].Value, Inv);
            frames += n;
            spanTicks += since;
            if (n > 0)
            {
                medians.Add(double.Parse(m.Groups[3].Value, Inv));
                p99s.Add(double.Parse(m.Groups[5].Value, Inv));
                longest = Math.Max(longest, double.Parse(m.Groups[6].Value, Inv));
            }
            counted++;
        }

        // A cap said in a line: a whole number from 1 to 1000 (what larp takes), else 0.
        static int Cap(Match m)
        {
            int n;
            return m.Success && int.TryParse(m.Groups[1].Value, NumberStyles.None, Inv, out n) && n >= 1 && n <= 1000 ? n : 0;
        }

        // larp's card-memory line: the use (as Memory), and the budget, the least said
        void CardLine(Match m)
        {
            if (!m.Success) return;
            long budget = long.Parse(m.Groups[2].Value, Inv);
            if (cardBudget < 0 || budget < cardBudget) cardBudget = budget;
            long cardMb = long.Parse(m.Groups[1].Value, Inv), sharedMb = long.Parse(m.Groups[3].Value, Inv);
            if (cardMb > cardPeak) cardPeak = cardMb;
            if (sharedMb > sharedPeak) sharedPeak = sharedMb;
            Sample(cardMb, budget);
        }

        // the debug line of the system's video memory figures: the use (as Memory) and one sample against the budget
        // said with it (the budget itself is not taken as larp's: the card-memory line's is the one shown)
        void VideoMemory(Match m)
        {
            if (!m.Success) return;
            long budget = long.Parse(m.Groups[1].Value, Inv), cardMb = long.Parse(m.Groups[2].Value, Inv), sharedMb = long.Parse(m.Groups[3].Value, Inv);
            if (cardMb > cardPeak) cardPeak = cardMb;
            if (sharedMb > sharedPeak) sharedPeak = sharedMb;
            Sample(cardMb, budget);
        }

        // the card's memory in use against the budget said in the same line (a budget of 0: the system said none)
        void Sample(long cardMb, long budget)
        {
            if (budget <= 0) return;
            memSamples++;
            if (cardMb > budget)
            {
                memOver++;
                if (cardMb - budget > memOverMax) memOverMax = cardMb - budget;
            }
        }

        // The use against the budget at the same moments, for a log whose end line has no such figures (an older
        // launcher's): false when the log has no line saying both.
        public bool MemorySamples(out long samples, out long over, out long overMb)
        {
            lock (gate)
            {
                samples = memSamples; over = memOver; overMb = memOverMax;
                return memSamples > 0;
            }
        }

        void Memory(Match m)
        {
            if (!m.Success) return;
            long cardMb = long.Parse(m.Groups[1].Value, Inv), sharedMb = long.Parse(m.Groups[2].Value, Inv);
            if (cardMb > cardPeak) cardPeak = cardMb;
            if (sharedMb > sharedPeak) sharedPeak = sharedMb;
        }

        // The causes' table, the rows a line decides: the first that appears is the cause.
        void Causes(string s)
        {
            Match m;
            // the title's imports of the Visual C++ runtime go to the PC's (crates\larp-hle\src\host.rs): one missing,
            // it is not installed (another import missing ends nothing by itself: the 'unimplemented import' row)
            if (s.StartsWith("  missing", StringComparison.Ordinal) && (m = MissingRx.Match(s)).Success && VcRuntime(m.Groups[1].Value)) { Fatal("vcrt", s, null, null); return; }
            if (s.IndexOf("larp: host GPU failure:", StringComparison.Ordinal) >= 0)
            {
                meshRetry = !meshOverride && RetryCandidate(s);
                Match r = RemovedRx.Match(s);
                if (!r.Success) r = AnyDxgiRx.Match(s);
                Fatal("gpu-removed", s, r.Success ? "0x" + r.Groups[1].Value.Substring(2).ToUpperInvariant() : null, null);
                return;
            }
            if (s.IndexOf("larp: Windows commit limit reached", StringComparison.Ordinal) >= 0) { Fatal("commit", s, null, null); return; }
            // larp runs one build of the game: in another, the code it patches or binds is not where it looks
            if (s.IndexOf("LARP_PLAIN_SAVES: unexpected code at title+", StringComparison.Ordinal) >= 0 ||
                s.IndexOf("LARP_PLAIN_SAVES: the save-encryption function is not in the file", StringComparison.Ordinal) >= 0 ||
                s.IndexOf("LARP_PLAIN_SAVES: the save-encryption function runs past the file", StringComparison.Ordinal) >= 0 ||
                s.IndexOf("no table of the pieces' functions for this build", StringComparison.Ordinal) >= 0) { Fatal("version", s, null, null); return; }
            // a folder of the release missing beside larp.exe
            if (s.IndexOf("no replacement shaders: ", StringComparison.Ordinal) >= 0 ||
                (s.IndexOf("the replacement shaders' folder ", StringComparison.Ordinal) >= 0 && s.IndexOf(" cannot be read: ", StringComparison.Ordinal) > 0)) { Fatal("files", s, null, null); return; }
            if (s.IndexOf("larp: unhandled exception", StringComparison.Ordinal) >= 0 && (m = UnhandledRx.Match(s)).Success)
            {
                string module = m.Groups[2].Value, id = CrashIn(module);
                if (id != null) { Fatal(id, s, m.Groups[1].Value.ToLowerInvariant(), module); return; }
            }
            // the rows that need an exit code too, and the ones that do not end a run by themselves
            if (panicLine == null && PanicRx.IsMatch(s)) panicLine = Keep(s);
            // (the trapping forms of an unimplemented import only: under the Zero policy larp also warns "called,
            // returning 0", and that call ends nothing; crates\larp-loader\src\thunks.rs)
            bool trapped = s.IndexOf("unimplemented import", StringComparison.Ordinal) >= 0 && s.IndexOf("returning", StringComparison.Ordinal) < 0;
            if (trapped || s.IndexOf("memory allocation of", StringComparison.Ordinal) >= 0 ||
                s.StartsWith("host abort (the process exits with code 3)", StringComparison.Ordinal)) abortLine = Keep(s);
            if (s.StartsWith("Error: ", StringComparison.Ordinal)) errorLine = Keep(s);
            if (s.IndexOf("host device: no D3D12 device; command lists will not run", StringComparison.Ordinal) >= 0)
            {
                // (the card, or the D3D12 its device was made with, lacks what larp requires: the error names it)
                if (s.IndexOf("which the layer requires", StringComparison.Ordinal) >= 0) { if (oldGpuLine == null) oldGpuLine = Keep(s); }
                else if (noDeviceLine == null) noDeviceLine = Keep(s);
            }
            if (noMeshLine == null && s.IndexOf("host device: mesh shaders", StringComparison.Ordinal) >= 0 && s.IndexOf("supported=false", StringComparison.Ordinal) > 0) noMeshLine = Keep(s);
        }

        static bool VcRuntime(string dll)
        {
            string d = dll.ToLowerInvariant();
            return d.StartsWith("vcruntime140", StringComparison.Ordinal) || d.StartsWith("msvcp140", StringComparison.Ordinal);
        }

        // The module an unhandled exception was in: the graphics driver's (AMD, NVIDIA, Intel D3D12 user-mode
        // drivers), the game's code (the images larp maps, larp-image-<hash>.dll: crates\larp-loader\src\prepare.rs),
        // larp's own; else no row.
        static string CrashIn(string module)
        {
            string m = module.ToLowerInvariant();
            if (m.StartsWith("amdxc64", StringComparison.Ordinal) || m.StartsWith("nvwgf2um", StringComparison.Ordinal) || m.StartsWith("igd12um", StringComparison.Ordinal)) return "driver";
            if (m.StartsWith("larp-image-", StringComparison.Ordinal)) return "title";
            if (m == "larp.exe") return "self";
            return null;
        }

        void Fatal(string id, string line, string reason, string module)
        {
            fatalId = id;
            fatalLine = Keep(line);
            fatalReason = reason;
            fatalModule = module;
        }

        static string Keep(string s) { return s.Length > KeptLine ? s.Substring(0, KeptLine) : s; }

        // Why the session ended, from its exit code (null: not known, the launcher was gone) and how it ended
        // (closed, stopped, crashed, failed, unknown). Exit 0 and a stop by the player have no cause.
        //   1. Exit codes the Windows loader or the first instruction gives (0xC000001D, 0xC0000135, 0xC0000139):
        //      the process may never have run (the table's first three rows). 0xC000001D can also come later, in a
        //      running game (an instruction larp's crash handler cannot stand in for): larp's line for it then, with
        //      its module.
        //   2. The first fatal line (an import of the VC++ runtime missing, a host GPU failure, the commit limit, another
        //      version, a release folder missing, an unhandled exception in the driver, the game's code or larp's).
        //   3. Exit 0x887A0005 (larp ended itself after a host GPU failure); a panic (its line, or exit 101); exit
        //      0xC0000409 after an 'unimplemented import' or 'memory allocation of' line; exit 3 (the C runtime's
        //      abort, whose handler prints the 'host abort' line: crates\larp-hle\src\modules\kernel.rs); exit 1 after
        //      an 'Error: ' line.
        //   4. A card larp cannot use, no device, no mesh shaders: they do not end a run, but explain a crash nothing
        //      else explains.
        public SessionCause CauseOf(int? exit, string how)
        {
            lock (gate)
            {
                if (how == "stopped" || how == "closed" || how == "running" || how == "failed") return null;
                if (exit.HasValue && exit.Value == 0) return null;
                bool known = exit.HasValue;
                uint code = known ? unchecked((uint)exit.Value) : 0;
                if (known && code == 0xC000001D) return Make("cpu", illegalLine, illegalLine != null ? "0xc000001d" : null, illegalModule);
                if (known && code == 0xC0000135) return Make("vcrt", fatalId == "vcrt" ? fatalLine : null, null, null);
                if (known && code == 0xC0000139) return Make("os", null, null, null);
                if (fatalId != null) return Make(fatalId, fatalLine, fatalReason, fatalModule);
                if (!known) return null;
                if (code == 0x887A0005) return Make("gpu-removed", null, null, null);
                if (panicLine != null || code == 101) return Make("panic", panicLine, null, null);
                bool hostAbort = abortLine != null && abortLine.StartsWith("host abort", StringComparison.Ordinal);
                if (code == 0xC0000409 && abortLine != null && !hostAbort) return Make("abort", abortLine, null, null);
                if (code == 3) return Make("abort", hostAbort ? abortLine : null, null, null);
                if (code == 1 && errorLine != null) return Make("error", errorLine, null, null);
                if (oldGpuLine != null) return Make("oldgpu", oldGpuLine, null, null);
                if (noDeviceLine != null) return Make("nodevice", noDeviceLine, null, null);
                if (noMeshLine != null) return Make("nomesh", noMeshLine, null, null);
                return null;
            }
        }

        SessionCause Make(string id, string line, string reason, string module)
        {
            SessionCause c = new SessionCause();
            c.Id = id;
            c.Line = line == null ? null : Clip(OneLine(Redact.Text(line, who)), LongestLine);
            c.Reason = reason;
            c.Module = module;
            c.Where = wasIn == null ? null : Clip(OneLine(Redact.Text(wasIn, who)), LongestWhere);
            if (id == "gpu-removed") { c.GenerationChange = generationChange; c.MeshRetry = meshRetry; }
            return c;
        }

        // No control characters (the line goes into the log's end line).
        static string OneLine(string s)
        {
            StringBuilder b = new StringBuilder(s.Length);
            foreach (char c in s) b.Append(c < ' ' ? ' ' : c);
            return b.ToString().Trim();
        }

        static string Clip(string s, int most) { return s.Length <= most ? s : s.Substring(0, most - 1) + "\u2026"; }

        // The figures, or null when the world was on for less than ShortestPlay seconds. Rounded as the end line
        // writes them, so the figures read back from it are the same numbers.
        public SessionFigures Figures()
        {
            lock (gate)
            {
                if (!played || counted == 0 || frames <= 0) return null;
                double play = playTicks / (double)TimeSpan.TicksPerSecond;
                double span = spanTicks / (double)TimeSpan.TicksPerSecond;
                if (play < ShortestPlay || span <= 0) return null;
                SessionFigures f = new SessionFigures();
                f.PlaySeconds = (long)Math.Round(play);
                f.Frames = frames;
                f.FpsAvg = Fix(frames / span, "0.##");
                // (larp's word on the cap it took over the launcher's on the one it passed)
                f.Cap = capTaken > 0 ? capTaken : capSaid > 0 ? capSaid : CapUnsaid;
                int atCap = rates.FindAll(delegate (double r) { return r >= f.Cap - CapSlack; }).Count;
                f.AtCapPct = rates.Count > 0 ? Fix(100.0 * atCap / rates.Count, "0.#") : 0;
                if (medians.Count > 0) f.Median = Fix(Median(medians), "0.#");
                if (p99s.Count > 0) f.P99 = Fix(Median(p99s), "0.#");
                if (longest >= 0) f.Longest = Fix(longest, "0.#");
                if (droppedMax >= 0) { f.DroppedMax = droppedMax; f.DroppedPct = fpsLines > 0 ? Fix(100.0 * droppedLines / fpsLines, "0.#") : 0; }
                if (cardPeak >= 0) f.CardMbPeak = cardPeak;
                if (sharedPeak >= 0) f.SharedMbPeak = sharedPeak;
                if (cardBudget >= 0) f.CardBudgetMb = cardBudget;
                if (memSamples > 0) { f.CardSamples = memSamples; f.CardOverSamples = memOver; f.CardOverMb = memOverMax; }
                return f;
            }
        }

        // A number as the end line writes it ("0.##": 29.07), read back.
        public static double Fix(double v, string format)
        {
            if (double.IsNaN(v) || double.IsInfinity(v)) return 0;
            return double.Parse(v.ToString(format, Inv), Inv);
        }

        static double Median(List<double> values)
        {
            List<double> v = new List<double>(values);
            v.Sort();
            int n = v.Count;
            return n % 2 == 1 ? v[n / 2] : (v[n / 2 - 1] + v[n / 2]) / 2;
        }

        // tracing's time at the start of a line, in ticks (only the differences are used).
        static bool Stamp(string s, out long ticks)
        {
            ticks = 0;
            if (s.Length < 20 || s[4] != '-' || s[10] != 'T' || !char.IsDigit(s[0])) return false;
            Match m = StampRx.Match(s);
            if (!m.Success) return false;
            try
            {
                DateTime t = new DateTime(int.Parse(m.Groups[1].Value, Inv), int.Parse(m.Groups[2].Value, Inv), int.Parse(m.Groups[3].Value, Inv),
                                          int.Parse(m.Groups[4].Value, Inv), int.Parse(m.Groups[5].Value, Inv), int.Parse(m.Groups[6].Value, Inv), DateTimeKind.Utc);
                string frac = m.Groups[7].Value;
                long part = frac.Length == 0 ? 0 : long.Parse((frac + "0000000").Substring(0, 7), Inv);
                ticks = t.Ticks + part;
                return true;
            }
            catch (ArgumentException) { return false; }
        }

        // ---------------------------------------------------------------- the self-tests (--selftest)

        // Made-up sessions in the formats larp.exe prints (some with tracing's colour codes around them), every row
        // of the causes' table, the end line written and read back, the title id of the export.
        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0, count = 0;
            Redact.Who avery = new Redact.Who { User = "avery", Machine = "DESKTOP-K7Q2", Profile = @"C:\Users\avery", LocalAppData = @"C:\Users\avery\AppData\Local", GameDir = @"D:\Games\Copy One" };
            Action<string, bool, string> check = delegate (string name, bool ok, string seen)
            {
                count++;
                if (ok) passed++; else failures.Add("session " + name + (seen != null ? ": got " + seen : ""));
            };

            var observed = new SessionStats(avery);
            observed.Line("frame generation rates: game 30.0 fps, present calls 30.0/s");
            check("direct sample without a generator", observed.RateResult == "30.0 game fps, 30.0 present calls/s" && observed.GeneratorResult == null, observed.RateResult);
            observed.Line("FSR: FidelityFX loader; upscaler versions 4.1.2; frame generation versions 3.1.6");
            check("offered frame generator ignored", observed.GeneratorResult == null, observed.GeneratorResult);
            observed.Line("FSR frame generation: on, 1 generated to each frame of the title (2x)");
            check("waiting for context", observed.GeneratorResult == "FSR 2x requested", observed.GeneratorResult);
            observed.Line("FSR frame generation: context made flags=0x2 version=3.1.6 card_memory_mb=100");
            observed.Line("frame generation rates: game 30.0 fps, present calls 58.9/s");
            var saved = Sessions.ReadEnd(Sessions.Footer(7, "0", "closed", null, null, "FSR 4.1.2", observed.GeneratorResult, observed.RateResult));
            check("frame generation separate from upscaler", saved.Generator == "FSR 3.1.6 (2x)" && saved.Fsr == "FSR 4.1.2", saved.Generator);
            check("measured rates in a short run", saved.Rates == "30.0 game fps, 58.9 present calls/s", saved.Rates);
            observed.Line("FSR frame generation: context made version=?");
            check("unknown generator version", observed.GeneratorResult == "FSR 2x", observed.GeneratorResult);
            observed.Line("FSR frame generation: on, 3 generated to each frame of the title (4x)");
            observed.Line("FSR frame generation: context made version=3.1.6");
            check("hybrid waits for both quarter frames", observed.GeneratorResult == "FSR Hybrid 4x requested", observed.GeneratorResult);
            observed.Line("FSR frame generation: submitted hybrid 4x version=3.1.6");
            check("hybrid submission", observed.GeneratorResult == "FSR Hybrid 4x (FSR 3.1.6)", observed.GeneratorResult);
            observed.Line("FSR frame generation: hybrid unavailable, returning to 2x");
            check("hybrid failure", observed.GeneratorResult.Contains("unavailable"), observed.GeneratorResult);
            observed.Line("FSR frame generation: submitted 2x version=3.1.6");
            check("native submission after fallback", observed.GeneratorResult == "FSR 3.1.6 (2x)", observed.GeneratorResult);
            observed.Line("DLSS frame generation: on, 3 generated to each frame of the title (4x)");
            check("change clears rates", observed.GeneratorResult == "DLSS 4x requested" && observed.RateResult == null, observed.GeneratorResult);
            observed.Line("DLSS frame generation: feature made");
            check("loaded DLSS", observed.GeneratorResult == "DLSS 4x", observed.GeneratorResult);
            observed.Line(GenerationOff);
            check("off clears generator", observed.GeneratorResult == "off", observed.GeneratorResult);
            observed.Line("XeSS frame generation: generating failed");
            check("no false XeSS", observed.GeneratorResult == "off", observed.GeneratorResult);

            var fsr = new SessionStats(avery);
            fsr.Line("FSR: FidelityFX loader; upscaler versions 4.1.2, 3.1.6; frame generation versions 3.1.6");
            check("an offered FSR is not a loaded FSR", fsr.FsrResult == null, fsr.FsrResult);
            fsr.Line("INFO larp_gpu::fsr: FSR: the title's upscaler context made headers=\"4.1.1\" runs=\"4.1.2\" pinned=\"no, the runtime picks\"");
            check("FSR 4 runtime provider", fsr.FsrResult == "FSR 4.1.2", fsr.FsrResult);
            fsr.Line("WARN FSR: LARP_FSR_VERSION names no version the runtime offers; the runtime picks (said once) asked=\"4\"");
            fsr.Line("INFO FSR: the title's upscaler context made headers=\"4.1.1\" runs=\"3.1.6\" pinned=\"no, the runtime picks\"");
            string shortRun = Sessions.Footer(9, "0", "closed", null, null, fsr.FsrResult);
            check("FSR automatic fallback in a short session", Sessions.ReadEnd(shortRun).Fsr == "FSR 3.1.6 (automatic fallback)", shortRun);
            fsr.Line("WARN FSR: the title's upscaler context was not made: the runtime refused it");
            check("an FSR error supersedes the earlier provider", fsr.FsrResult == "FSR could not start", fsr.FsrResult);

            // colours stripped
            check("ansi", Plain("\x1B[2mabc\x1B[0m def\x1B[31m") == "abc def", Plain("\x1B[2mabc\x1B[0m def\x1B[31m"));

            // (1) a session with 60 s of play
            SessionStats s = new SessionStats(avery);
            foreach (string line in MadeUpSession(13)) s.Line(line);
            SessionFigures f = s.Figures();
            check("figures there", f != null, null);
            if (f != null)
            {
                check("play seconds", f.PlaySeconds == 60, f.PlaySeconds.ToString(Inv));
                check("frames", f.Frames == 1750, f.Frames.ToString(Inv));
                check("fps", f.FpsAvg == 29.17, f.FpsAvg.ToString(Inv));
                check("at the cap", f.Cap == 30 && f.AtCapPct == 69.2, f.Cap + " " + f.AtCapPct.ToString(Inv));
                check("median", f.Median == 34, Convert.ToString(f.Median, Inv));
                check("99th", f.P99 == 49.5, Convert.ToString(f.P99, Inv));
                check("longest", f.Longest == 120.4, Convert.ToString(f.Longest, Inv));
                check("dropped", f.DroppedMax == 372 && f.DroppedPct == 15.4, f.DroppedMax + " " + f.DroppedPct);
                check("card memory", f.CardMbPeak == 15973 && f.SharedMbPeak == 4906, f.CardMbPeak + " " + f.SharedMbPeak);
                check("card", f.Card == null, f.Card);
            }
            check("closed: no cause", s.CauseOf(0, "closed") == null, null);
            check("no card budget said", f != null && f.CardBudgetMb == null, f == null ? null : Convert.ToString(f.CardBudgetMb, Inv));

            // larp's card-memory lines (info, every 30 s): the most in use, the least budget, the shared memory's most
            SessionStats mem = new SessionStats(avery);
            foreach (string line in MadeUpSession(13)) mem.Line(line);
            mem.Line("2026-12-05T10:01:10.000000Z  INFO larp_gpu::hostmem: card memory, MB: in use 7400 of a budget of 7120; the PC's memory shared with the card in use 1200; " +
                     "larp's pools on the card 5000: streamed textures 1500; free in larp's heaps there 700; named by no pool 1700 (the driver's); pipelines made 10 and loaded 4000");
            mem.Line("\x1B[2m2026-12-05T10:01:40.000000Z\x1B[0m \x1B[32m INFO\x1B[0m larp_gpu::hostmem: card memory, MB: in use 8836 of a budget of 7096, over it by 1740: the system moves " +
                     "that to the PC's memory, which the card reads slowly; the PC's memory shared with the card in use 5300; larp's pools on the card 6100: geometry pieces 836");
            mem.Line("2026-12-05T10:01:45.000000Z  INFO larp_gpu::hostmem: card memory, MB: the system reports no figures; larp's pools on the card 10: ; free in larp's heaps there 0");
            SessionFigures mf = mem.Figures();
            check("card memory lines", mf != null && mf.CardMbPeak == 15973 && mf.CardBudgetMb == 7096 && mf.SharedMbPeak == 5300,
                  mf == null ? "none" : mf.CardMbPeak + " " + mf.CardBudgetMb + " " + mf.SharedMbPeak);
            // over the budget from the same moments only: 280 and 1740 over (2 of the 3 samples with a budget: the debug
            // line's 2231 of 15000 was not), never the peak (15973, a debug line without a budget) less the least budget
            check("card memory over, at the same moments", mf != null && mf.CardSamples == 3 && mf.CardOverSamples == 2 && mf.CardOverMb == 1740,
                  mf == null ? "none" : mf.CardSamples + " " + mf.CardOverSamples + " " + mf.CardOverMb);
            check("card memory over, none in a session without lines", f != null && f.CardSamples == 1 && f.CardOverSamples == 0 && f.CardOverMb == 0,
                  f == null ? "none" : f.CardSamples + " " + f.CardOverSamples + " " + f.CardOverMb);
            // the peak at a large budget and the least budget at a small use: under it all the time, no overage
            SessionStats shifting = new SessionStats(avery);
            foreach (string line in MadeUpSession(13)) if (line.IndexOf("video memory as", StringComparison.Ordinal) < 0 && line.IndexOf("MB of the card's and ", StringComparison.Ordinal) < 0) shifting.Line(line);
            shifting.Line("2026-12-05T10:00:40.000000Z  INFO larp_gpu::hostmem: card memory, MB: in use 9000 of a budget of 10000; the PC's memory shared with the card in use 900; x");
            shifting.Line("2026-12-05T10:01:10.000000Z  INFO larp_gpu::hostmem: card memory, MB: in use 6500 of a budget of 7000; the PC's memory shared with the card in use 1900; x");
            SessionFigures sf = shifting.Figures();
            check("no false overage from the peak and the least budget", sf != null && sf.CardMbPeak == 9000 && sf.CardBudgetMb == 7000 &&
                  sf.CardSamples == 2 && sf.CardOverSamples == 0 && sf.CardOverMb == 0,
                  sf == null ? "none" : sf.CardMbPeak + " " + sf.CardBudgetMb + " " + sf.CardSamples + " " + sf.CardOverSamples + " " + sf.CardOverMb);
            if (sf != null)
            {
                Sessions.End se = Sessions.ReadEnd(Sessions.Footer(600, "0", "closed", sf, null));
                check("end line memory samples read back", se != null && se.Figures != null && SameJson(se.Figures.ToJson(), sf.ToJson()),
                      se == null || se.Figures == null ? "none" : Json.Write(se.Figures.ToJson()));
            }
            long ms, mo2, mmb;
            check("memory samples of a log", mem.MemorySamples(out ms, out mo2, out mmb) && ms == 3 && mo2 == 2 && mmb == 1740, ms + " " + mo2 + " " + mmb);
            Sessions.End oldMem = Sessions.ReadEnd("# LARPSLOP: ended 2026-12-05T19:21:08.5Z after 600 s, code 0, closed; play 560; fps 29; cap 30; at-cap 70; " +
                                                   "frames 16000; card-mb 15973; card-budget-mb 7096; cause none\n");
            check("an older end line: the overage not known", oldMem != null && oldMem.Figures != null && oldMem.Figures.CardMbPeak == 15973 &&
                  oldMem.Figures.CardSamples == null && oldMem.Figures.CardOverMb == null, oldMem == null || oldMem.Figures == null ? "none" : Json.Write(oldMem.Figures.ToJson()));
            // the launcher's own lines (the run's settings, the saves placed) are no cause
            SessionStats own = new SessionStats(avery);
            own.Line("# LARPSLOP run: {\"v\":1,\"picture\":{\"note\":\"larp: unhandled exception 0xc0000005 at amdxc64.dll+0x1 (read 0x0)\"}}");
            own.Line("# LARPSLOP: placed 2 saves; Error: not one");
            check("the launcher's lines: no cause", own.CauseOf(1, "crashed") == null, null);
            SessionStats memOnly = new SessionStats(avery);
            foreach (string line in MadeUpSession(13)) if (line.IndexOf("MB of the card's and ", StringComparison.Ordinal) < 0 && line.IndexOf("video memory as", StringComparison.Ordinal) < 0) memOnly.Line(line);
            memOnly.Line("2026-12-05T10:01:40.000000Z  INFO larp_gpu::hostmem: card memory, MB: in use 8836 of a budget of 7096, over it by 1740: x; the PC's memory shared with the card in use 5300; y");
            SessionFigures mo = memOnly.Figures();
            check("card memory from the info line alone", mo != null && mo.CardMbPeak == 8836 && mo.CardBudgetMb == 7096 && mo.SharedMbPeak == 5300,
                  mo == null ? "none" : mo.CardMbPeak + " " + mo.CardBudgetMb + " " + mo.SharedMbPeak);
            if (mo != null)
            {
                Sessions.End me = Sessions.ReadEnd(Sessions.Footer(600, "0x887A0005", "crashed", mo, null));
                check("end line card budget", me != null && me.Figures != null && me.Figures.CardBudgetMb == 7096 && SameJson(me.Figures.ToJson(), mo.ToJson()),
                      me == null || me.Figures == null ? "none" : Json.Write(me.Figures.ToJson()));
            }

            // the frame-rate cap: a session at 60 (each fps line twice the 30 one's: 7 of 13 at 59.5 or more = 53.8 %);
            // larp's settings line over the launcher's switch; neither said: 30
            Func<int, int, string, SessionFigures> capped = delegate (int said, int taken, string extra)
            {
                SessionStats c = new SessionStats(avery);
                foreach (string line in MadeUpSession(13, said, taken)) c.Line(line);
                if (extra != null) c.Line(extra);
                return c.Figures();
            };
            SessionFigures at60 = capped(60, 60, null);
            check("cap 60", at60 != null && at60.Cap == 60 && at60.AtCapPct == 53.8 && at60.FpsAvg == 29.17,
                  at60 == null ? "none" : at60.Cap + " " + at60.AtCapPct.ToString(Inv));
            SessionFigures taken40 = capped(60, 40, null);
            check("cap: larp's word", taken40 != null && taken40.Cap == 40, taken40 == null ? "none" : taken40.Cap.ToString(Inv));
            SessionFigures said60 = capped(60, 0, null);
            check("cap: the launcher's switch", said60 != null && said60.Cap == 60 && said60.AtCapPct == 53.8, said60 == null ? "none" : said60.Cap.ToString(Inv));
            SessionFigures unsaid = capped(0, 0, null);
            check("cap: not said", unsaid != null && unsaid.Cap == CapUnsaid, unsaid == null ? "none" : unsaid.Cap.ToString(Inv));
            // (the launcher's line again, its Extra lines not passed on looking like a cause, is no cause, nor a cap)
            SessionStats header = new SessionStats(avery);
            header.Line("# LARPSLOP launcher 0.2.6; console series-s; switches: LARP_FRAME_RATE=40 LARP_LOG=info; not passed on: " +
                        "larp: unhandled exception 0xc0000005 at amdxc64.dll+0x10 LARP_FRAME_RATE=50 x: not a NAME=value line for a LARP_ switch");
            check("header: no cause", header.CauseOf(unchecked((int)0xC0000005), "crashed") == null, null);
            check("header: its cap", header.capSaid == 40, header.capSaid.ToString(Inv));

            // (2) 20 s of play: no figures
            SessionStats shortOne = new SessionStats(avery);
            foreach (string line in MadeUpSession(5)) shortOne.Line(line);
            check("short session", shortOne.Figures() == null, null);
            // nothing ever drawn: no figures
            SessionStats none = new SessionStats(avery);
            none.Line("2026-12-05T10:00:05.000000Z  INFO larp_gpu::host: " + FpsText(7.4, 135.0, 707, 0));
            check("no play", none.Figures() == null, null);

            // (3) the causes' table, row by row
            const string unhandledTitle = "larp: unhandled exception 0xc0000005 at larp-image-0123456789abcdef.dll+0x23cf683 (write 0x0: nothing mapped there)";
            const string commitLine = "larp: Windows commit limit reached while committing 65536 bytes of physical pages: The paging file is too small for this operation to complete. (os error 1455).";
            const string gpuWhat = "a command allocator did not reset (The GPU device instance has been suspended. Use GetDeviceRemovedReason to determine the appropriate action. (0x887A0005)); " +
                                   "device removed: The GPU will not respond to more commands, most likely because of an invalid command passed by the calling application. (0x887A0006); " +
                                   "no debug layer messages (LARP_D3D12_DEBUG=1, where the D3D12 has the layer; vkd3d-proton has none, and reports a fault in its own log with VKD3D_CONFIG=fault and VKD3D_DEBUG=err)";
            const string gpuFailure = "larp: host GPU failure: " + gpuWhat;
            const string noDevice = "2026-12-05T10:00:00.5Z ERROR larp_gpu::host: host device: no D3D12 device; command lists will not run error=No such interface supported (0x80004002)";
            const string oldGpu = "2026-12-05T10:00:00.5Z ERROR larp_gpu::host: host device: no D3D12 device; command lists will not run " +
                                  "error=the host device has no D3D12 enhanced barriers (D3D12_OPTIONS12.EnhancedBarriersSupported), which the layer requires";
            const string noMesh = "2026-12-05T10:00:00.5Z  INFO larp_gpu::host: host device: mesh shaders supported=false";
            object[][] rows = {
                // lines, exit code (null: not known), how, the id wanted (null: none), the reason wanted
                new object[] { new string[0], unchecked((int)0xC000001D), "crashed", "cpu", null },
                new object[] { new[] { "larp: unhandled exception 0xc000001d at larp-image-0123456789abcdef.dll+0x23cf683 (code 62 f1 7d 48 58)" }, unchecked((int)0xC000001D), "crashed", "cpu", "0xc000001d" },
                new object[] { new string[0], unchecked((int)0xC0000135), "crashed", "vcrt", null },
                new object[] { new[] { "bound          game.exe: 1200 hle, 340 host, 12 title, 2 missing", "  missing      msvcp140.dll!f" }, unchecked((int)0xC0000409), "crashed", "vcrt", null },
                new object[] { new[] { "bound          game.exe: 1200 hle, 340 host, 12 title, 0 missing" }, unchecked((int)0xC0000005), "crashed", null, null },
                new object[] { new[] { "bound          game.exe: 1200 hle, 340 host, 12 title, 1 missing", "  missing      xgameruntime.dll!f" }, unchecked((int)0xC0000005), "crashed", null, null },
                new object[] { new[] { "  missing      VCRUNTIME140_1.dll!__CxxFrameHandler4" }, unchecked((int)0xC0000005), "crashed", "vcrt", null },
                new object[] { new string[0], unchecked((int)0xC0000139), "crashed", "os", null },
                new object[] { new string[0], unchecked((int)0x887A0005), "crashed", "gpu-removed", null },
                new object[] { new[] { "2026-12-05T10:00:00.1Z ERROR larp_gpu::host: " + gpuWhat, gpuFailure, "  [title] the last line it said" }, unchecked((int)0x887A0005), "crashed", "gpu-removed", "0x887A0006" },
                new object[] { new[] { commitLine, "System commit: 120000 MiB of 120100 MiB in use.", unhandledTitle }, unchecked((int)0xC0000005), "crashed", "commit", null },
                new object[] { new[] { "Error: LARP_PLAIN_SAVES: unexpected code at title+0x28d0d60 ([00, 01, 02]); not patching" }, 1, "crashed", "version", null },
                new object[] { new[] { "Error: LARP_PLAIN_SAVES: the save-encryption function is not in the file" }, 1, "crashed", "version", null },
                new object[] { new[] { "Error: LARP_PLAIN_SAVES: the save-encryption function runs past the file" }, 1, "crashed", "version", null },
                new object[] { new[] { "Error: no table of the pieces' functions for this build (pieces): streamed buffers cannot be bound" }, 1, "crashed", "version", null },
                new object[] { new[] { "Error: no replacement shaders: none of these folders exists: C:\\Users\\avery\\LARPSLOP\\shader-replace, C:\\Users\\shader-replace (LARP_SHADER_REPLACE=<folder> names another)" }, 1, "crashed", "files", null },
                new object[] { new[] { "Error: the replacement shaders' folder D:\\sr cannot be read: Access is denied. (os error 5)" }, 1, "crashed", "files", null },
                new object[] { new[] { "larp: first-chance exception 0xc0000005 at amdxc64.dll+0x10 (read 0x0: nothing mapped there)",
                                       "larp: unhandled exception 0xc0000005 at amdxc64.dll+0x1a2b3c (read 0x10: nothing mapped there)" }, unchecked((int)0xC0000005), "crashed", "driver", "0xc0000005" },
                new object[] { new[] { "\x1B[31mlarp: unhandled exception 0xc0000005 at nvwgf2umx.dll+0x99 (read 0x0: nothing mapped there)\x1B[0m" }, unchecked((int)0xC0000005), "crashed", "driver", "0xc0000005" },
                new object[] { new[] { "larp: unhandled exception 0xc0000005 at igd12umd64.dll+0x99 (read 0x0: nothing mapped there)" }, unchecked((int)0xC0000005), "crashed", "driver", "0xc0000005" },
                new object[] { new[] { unhandledTitle }, unchecked((int)0xC0000005), "crashed", "title", "0xc0000005" },
                new object[] { new[] { "larp: unhandled exception 0xc0000094 at larp.exe+0x1234 (code f7 f9)" }, unchecked((int)0xC0000094), "crashed", "self", "0xc0000094" },
                new object[] { new[] { "larp: unhandled exception 0xc0000005 at ntdll.dll+0x1234 (read 0x0: nothing mapped there)" }, unchecked((int)0xC0000005), "crashed", null, null },
                new object[] { new[] { "thread 'larp-pipelines-progress' panicked at crates\\larp-gpu\\src\\pipeline\\make.rs:10:5:", "index out of bounds" }, unchecked((int)0xC0000005), "crashed", "panic", null },
                new object[] { new string[0], 101, "crashed", "panic", null },
                new object[] { new[] { "2026-12-05T10:00:00.1Z ERROR larp_loader::thunks: unimplemented import: called dll=abc.dll symbol=f", "larp: unimplemented import abc.dll!f called" }, unchecked((int)0xC0000409), "crashed", "abort", null },
                new object[] { new[] { "2026-12-05T10:00:00.1Z  WARN larp_loader::thunks: unimplemented import: called, returning 0 dll=abc.dll symbol=f" }, unchecked((int)0xC0000409), "crashed", null, null },
                new object[] { new[] { "memory allocation of 1048576 bytes failed" }, unchecked((int)0xC0000409), "crashed", "abort", null },
                new object[] { new[] { "host abort (the process exits with code 3) on thread ThreadId(12) (larp-title-3): larp.exe+0x1234 < larp.exe+0x5678" }, 3, "crashed", "abort", null },
                new object[] { new[] { "host abort (the process exits with code 3) on thread ThreadId(12) (larp-title-3): larp.exe+0x1234" }, unchecked((int)0xC0000409), "crashed", null, null },
                new object[] { new string[0], 3, "crashed", "abort", null },
                new object[] { new[] { "Error: reading C:\\Users\\avery\\x.dll" }, 1, "crashed", "error", null },
                new object[] { new[] { "Error: something else" }, 2, "crashed", null, null },
                new object[] { new[] { oldGpu }, unchecked((int)0xC0000005), "crashed", "oldgpu", null },
                new object[] { new[] { "\x1B[2m2026-12-05T10:00:00.5Z\x1B[0m \x1B[31mERROR\x1B[0m larp_gpu::host: host device: no D3D12 device; command lists will not run \x1B[3merror\x1B[0m=No such interface supported (0x80004002)" },
                               unchecked((int)0xC0000005), "crashed", "nodevice", null },
                new object[] { new[] { noDevice, oldGpu }, unchecked((int)0xC0000005), "crashed", "oldgpu", null },
                new object[] { new[] { "2026-12-05T10:00:00.5Z  INFO larp_gpu::host: host device: mesh shaders \x1B[3msupported\x1B[0m\x1B[2m=\x1B[0mfalse" }, unchecked((int)0xC0000005), "crashed", "nomesh", null },
                new object[] { new[] { noMesh, unhandledTitle }, unchecked((int)0xC0000005), "crashed", "title", "0xc0000005" },
                new object[] { new[] { "2026-12-05T10:00:00.5Z  INFO larp_gpu::host: host device: mesh shaders supported=true" }, unchecked((int)0xC0000005), "crashed", null, null },
                new object[] { new[] { commitLine }, 0, "closed", null, null },
                new object[] { new[] { commitLine }, 1, "stopped", null, null },
                new object[] { new string[0], -1, "failed", null, null },
                new object[] { new[] { unhandledTitle }, null, "unknown", "title", "0xc0000005" },
                new object[] { new[] { noMesh }, null, "unknown", null, null },
            };
            for (int i = 0; i < rows.Length; i++)
            {
                object[] r = rows[i];
                SessionStats one = new SessionStats(avery);
                foreach (string line in (string[])r[0]) one.Line(line);
                SessionCause c = one.CauseOf(r[1] == null ? (int?)null : (int)r[1], (string)r[2]);
                string want = (string)r[3], wantReason = (string)r[4];
                bool ok = want == null ? c == null : c != null && c.Id == want && c.Reason == wantReason;
                check("cause row " + i + " (" + (want ?? "none") + ")", ok, c == null ? "none" : c.Id + " " + c.Reason);
            }
            // the line kept: the one that matched, redacted, cut
            SessionStats red = new SessionStats(avery);
            red.Line("Error: creating C:\\Users\\avery\\x: Access is denied.");
            SessionCause rc = red.CauseOf(1, "crashed");
            check("cause line redacted", rc != null && rc.Line == "Error: creating <folder>: Access is denied.", rc == null ? null : rc.Line);
            SessionStats gpu = new SessionStats(avery);
            gpu.Line(gpuFailure);
            SessionCause gc = gpu.CauseOf(unchecked((int)0x887A0005), "crashed");
            check("cause line kept", gc != null && gc.Line != null && gc.Line.StartsWith("larp: host GPU failure:") && gc.Reason == "0x887A0006", gc == null ? null : gc.Line);
            SessionStats module = new SessionStats(avery);
            module.Line("larp: unhandled exception 0xc0000005 at amdxc64.dll+0x1a2b3c (read 0x10: nothing mapped there)");
            SessionCause mc = module.CauseOf(unchecked((int)0xC0000005), "crashed");
            check("cause module", mc != null && mc.Module == "amdxc64.dll", mc == null ? null : mc.Module);
            // an instruction the processor lacks, an hour into play: the line and the module that said so
            SessionStats illegal = new SessionStats(avery);
            illegal.Line("2026-12-05T11:00:00.0Z  INFO larp_gpu::host: " + FpsText(30, 33.3, 4000, 0));
            illegal.Line("larp: unhandled exception 0xc000001d at ntdll.dll+0x1234 (code 62 f1 7d 48 58)");
            SessionCause ill = illegal.CauseOf(unchecked((int)0xC000001D), "crashed");
            check("cpu cause with its line", ill != null && ill.Id == "cpu" && ill.Module == "ntdll.dll" && ill.Line != null && ill.Line.StartsWith("larp: unhandled exception 0xc000001d", StringComparison.Ordinal),
                  ill == null ? null : ill.Id + " " + ill.Module + " " + ill.Line);
            SessionStats longOne = new SessionStats(avery);
            longOne.Line(commitLine + new string('x', 600));
            SessionCause lc = longOne.CauseOf(unchecked((int)0xC0000005), "crashed");
            check("cause line cut", lc != null && lc.Line.Length == LongestLine, lc == null ? null : lc.Line.Length.ToString(Inv));
            // where the card was (markers on): the graphics queue's line, the first; not in a session without it
            const string wasGraphics = "phase 12: the world > layer: upscaler (FSR) (graphics queue, command 41 of 90: DrawIndexedInstanced, last done Barrier)";
            const string wasCompute = "phase 12: the world (compute queue, command 3 of 7: Dispatch, last done Dispatch)";
            string page = gpuFailure + "; page fault at 0x100; a list stopped at command 49 of 54 (op 42), commands 8..52 between its barriers:";
            const string draw = "; command 49 (op 42): mesh [mesh 4cc64e0e379e2541, pixel 35dff73759428365]";
            string sample = page + draw.Replace("49 ", "47 ") + draw + "; command 51 (op 5): indirect";
            var mesh = new SessionStats(avery);
            mesh.Line(sample);
            SessionCause retry = mesh.CauseOf(unchecked((int)0x887A0005), "crashed");
            check("mesh test survives log footer", retry.MeshRetry && Sessions.ReadEnd(Sessions.Footer(1, "1", "crashed", null, retry)).Cause.MeshRetry, null);
            check("adjacent and queued mesh ignored", !RetryCandidate(page + draw.Replace("49 ", "47 ") + "; list with no recorded progress" + draw), null);
            check("other pixel shader ignored", !RetryCandidate(sample.Replace("35dff73759428365", "0000000000000000")), null);
            check("page fault required", !RetryCandidate(sample.Replace("page fault", "timeout")), null);
            mesh = new SessionStats(avery);
            mesh.Line(Header + "test; switches: LARP_SKIP_MESH=" + RetryMesh);
            mesh.Line(sample);
            check("no retry loop", !mesh.CauseOf(unchecked((int)0x887A0005), "crashed").MeshRetry, null);
            SessionStats where = new SessionStats(avery);
            where.Line("2026-12-05T10:00:00.1Z ERROR larp_gpu::host: device removal: card was in: " + wasGraphics);
            where.Line("\x1B[31m2026-12-05T10:00:00.1Z ERROR larp_gpu::host: device removal: card was in: " + wasCompute + "\x1B[0m");
            where.Line(gpuFailure + "; page fault at 0x1234; card was in: " + wasGraphics + "; card was in: " + wasCompute + "; breadcrumbs (done/count, list) []");
            SessionCause wc = where.CauseOf(unchecked((int)0x887A0005), "crashed");
            check("card was in", wc != null && wc.Id == "gpu-removed" && wc.Where == wasGraphics, wc == null ? null : wc.Where);
            SessionStats inLine = new SessionStats(avery);
            inLine.Line(gpuFailure + "; card was in: " + wasCompute + "; breadcrumbs (done/count, list) []");
            SessionCause ic = inLine.CauseOf(unchecked((int)0x887A0005), "crashed");
            check("card was in, from the failure's line", ic != null && ic.Where == wasCompute, ic == null ? null : ic.Where);
            check("card was in, not said", gc != null && gc.Where == null, gc == null ? null : gc.Where);
            SessionStats longWhere = new SessionStats(avery);
            longWhere.Line("device removal: card was in: " + new string('y', 600));
            longWhere.Line(gpuFailure);
            SessionCause lw = longWhere.CauseOf(unchecked((int)0x887A0005), "crashed");
            check("card was in, cut", lw != null && lw.Where != null && lw.Where.Length == LongestWhere, lw == null || lw.Where == null ? null : lw.Where.Length.ToString(Inv));
            // the last frame generation change before a removed card: picked before play, switched off and on during it
            SessionStats fg = new SessionStats(avery);
            int removed = unchecked((int)0x887A0005);
            const string fgOn = "FSR frame generation: on, 1 generated to each frame of the title (2x)";
            fg.Line("2026-12-05T10:00:01.0Z INFO larp_gpu::dlssfg: " + fgOn + " generated_each=1");
            SessionCause fgStart = fg.CauseOf(removed, "crashed");
            check("generation before play", fgStart != null && fgStart.GenerationChange == "FSR 2x", fgStart == null ? null : fgStart.GenerationChange);
            fg.Line("2026-12-05T10:01:00.0Z INFO larp_gpu::host: " + FpsText(30, 33.3, 4000, 0));
            fg.Line("2026-12-05T10:01:15.0Z INFO larp_gpu::dlssfg: frame generation: off; the title's frames are presented as they are");
            SessionCause fgOff = fg.CauseOf(removed, "crashed");
            check("generation switched off", fgOff != null && fgOff.GenerationChange == "off about 15 s into play", fgOff == null ? null : fgOff.GenerationChange);
            fg.Line("2026-12-05T10:01:41.0Z INFO larp_gpu::dlssfg: \x1B[32m" + fgOn + "\x1B[0m");
            fg.Line("2026-12-05T10:01:42.0Z INFO larp_gpu::dlssfg: FSR frame generation: context made");
            SessionCause fgCause = fg.CauseOf(removed, "crashed");
            Sessions.End reloaded = Sessions.ReadEnd(Sessions.Footer(180, "0x887A0005", "crashed", null, fgCause));
            check("generation switched on again, written and read back", reloaded != null && reloaded.Cause != null &&
                  reloaded.Cause.GenerationChange == "FSR 2x about 41 s into play", reloaded == null || reloaded.Cause == null ? null : reloaded.Cause.GenerationChange);
            fg.Line("2026-12-05T10:01:44.0Z INFO larp_gpu::dlssfg: DLSS frame generation: on, 3 generated to each frame of the title (4x)");
            SessionCause fgDlss = fg.CauseOf(removed, "crashed");
            check("generation by DLSS", fgDlss != null && fgDlss.GenerationChange == "DLSS 4x about 44 s into play", fgDlss == null ? null : fgDlss.GenerationChange);
            SessionCause fgOther = fg.CauseOf(unchecked((int)0xC0000005), "crashed");
            check("generation said only for a removed card", fgOther == null || fgOther.GenerationChange == null, null);
            check("no generation where none was said", gc != null && gc.GenerationChange == null, null);

            // (4) the end line: written, read back; one without figures; one without the figures' tail
            SessionCause cause = new SessionCause { Id = "gpu-removed", Reason = "0x887A0006", Line = "larp: host GPU failure: a command allocator did not reset; device removed: hung. (0x887A0006); a; b",
                                                    Where = "phase 12: the world > layer: upscaler (FSR) (graphics queue, command 41 of 90: DrawIndexedInstanced, last done Barrier)" };
            if (f != null) f.Card = "Test Card X1";
            string end = Sessions.Footer(1800, "0x887A0005", "crashed", f, cause);
            Sessions.End e = Sessions.ReadEnd(end);
            check("end line read", e != null && e.Seconds == 1800 && e.Code == "0x887A0005" && e.How == "crashed" && e.Measured, end);
            if (e != null && f != null)
            {
                check("end line figures", e.Figures != null && SameJson(e.Figures.ToJson(), f.ToJson()), e.Figures == null ? "none" : Json.Write(e.Figures.ToJson()));
                check("end line cause", e.Cause != null && SameJson(e.Cause.ToJson(), cause.ToJson()), e.Cause == null ? "none" : Json.Write(e.Cause.ToJson()));
            }
            if (at60 != null)
            {
                Sessions.End e60 = Sessions.ReadEnd(Sessions.Footer(600, "0", "closed", at60, null));
                check("end line at the 60 cap", e60 != null && e60.Figures != null && SameJson(e60.Figures.ToJson(), at60.ToJson()),
                      e60 == null || e60.Figures == null ? "none" : Json.Write(e60.Figures.ToJson()));
            }
            Sessions.End older = Sessions.ReadEnd("x\n# LARPSLOP: ended 2026-12-05T19:21:08.5118157Z after 1800 s, code 0, closed; play 1760; fps 29.07; at30 69.8; " +
                                                  "median 34; frames 51153; cause none\n");
            check("end line of an earlier launcher", older != null && older.Figures != null && older.Figures.Cap == 30 && older.Figures.AtCapPct == 69.8,
                  older == null || older.Figures == null ? "none" : Json.Write(older.Figures.ToJson()));
            Sessions.End bare = Sessions.ReadEnd(Sessions.Footer(12, "0", "closed", null, null));
            check("end line, no figures", bare != null && bare.Measured && bare.Figures == null && bare.Cause == null && bare.How == "closed", null);
            Sessions.End plain = Sessions.ReadEnd("x\n# LARPSLOP: ended 2026-12-05T19:21:08.5118157Z after 169 s, code 0, closed\n");
            check("end line without a tail", plain != null && !plain.Measured && plain.Seconds == 169 && plain.Code == "0" && plain.How == "closed", null);
            check("code read", Sessions.CodeOf("0x887A0005") == unchecked((int)0x887A0005) && Sessions.CodeOf("1") == 1 && Sessions.CodeOf("x") == null, null);

            // (5) the title id the export looks for
            check("title id", TitleId("title          7952987A, storage C:\\Users\\avery\\AppData\\Local\\larpslop\\data\\7952987A\\storage (2048 MB)") == "7952987A", null);
            check("not a title id", TitleId("title dll      abc.dll at 0x7ffcb9bf0000") == null && TitleId("title exited with 0") == null, null);

            // (6) the 60 s of (1), then 30 s more after the PC slept 8 h, after the clock was set back 1 h, after larp
            // started itself again (its loading no play): 85 s of play, 1750 + 5 x 150 frames over 85 s = 29.41 fps,
            // and the longest frame still (1)'s, not the sleep
            DateTime t0 = new DateTime(2026, 12, 5, 10, 0, 0, DateTimeKind.Utc);
            Func<DateTime, long, long, double, string[]> window = delegate (DateTime t, long draws, long n, double longestMs)
            {
                return new[] { t.ToString("yyyy-MM-dd'T'HH:mm:ss.ffffff'Z'", Inv) + "  INFO larp_gpu::host: " + FpsText(30, 33.3, draws, 0),
                               t.AddTicks(1000).ToString("yyyy-MM-dd'T'HH:mm:ss.ffffff'Z'", Inv) + "  INFO larp_gpu::host: " +
                               string.Format(Inv, "times between presents over {0} frames: shortest 30.1 ms, median 33.0, 95th percentile 40.2, 99th 45.0, longest {1:0.0}", n, longestMs) };
            };
            // (the first window after the jump holds it: its longest frame the whole sleep)
            Func<DateTime, string, bool, SessionFigures> after = delegate (DateTime resume, string between, bool loading)
            {
                SessionStats g = new SessionStats(avery);
                foreach (string line in MadeUpSession(13)) g.Line(line);
                if (between != null) g.Line(between);
                if (loading) for (int i = 0; i < 2; i++) foreach (string line in window(resume.AddSeconds(-10 + 5 * i), 707, 37, 201.2)) g.Line(line);
                for (int i = 0; i < 6; i++)
                    foreach (string line in window(resume.AddSeconds(5 * i), 4000, 150, i == 0 ? Math.Max(40, (resume - t0).TotalMilliseconds - 75000) : 40)) g.Line(line);
                return g.Figures();
            };
            Func<SessionFigures, bool> right = delegate (SessionFigures g) { return g != null && g.PlaySeconds == 85 && g.Frames == 2500 && g.FpsAvg == 29.41 && g.Longest == 120.4; };
            Func<SessionFigures, string> shown = delegate (SessionFigures g) { return g == null ? "none" : g.PlaySeconds + " s, " + g.Frames + " frames, " + g.FpsAvg.ToString(Inv) + " fps, longest " + Convert.ToString(g.Longest, Inv); };
            SessionFigures slept = after(t0.AddSeconds(75).AddHours(8), null, false);
            check("a sleep is no play", right(slept), shown(slept));
            SessionFigures setBack = after(t0.AddSeconds(80).AddHours(-1), null, false);
            check("the clock set back", right(setBack), shown(setBack));
            SessionFigures relaunched = after(t0.AddSeconds(90), t0.AddSeconds(76).ToString("yyyy-MM-dd'T'HH:mm:ss.ffffff'Z'", Inv) +
                                              "  INFO larp_hle::modules::lifecycle: relaunch: started pid=4120 args=[\"run\"]", true);
            check("a relaunch's loading is no play", right(relaunched), shown(relaunched));

            // (7) a log another program holds without sharing: not read to its end, so not taken as the session's whole
            string dir = Path.Combine(Path.GetTempPath(), "larpslop-statstest-" + Guid.NewGuid().ToString("N"));
            try
            {
                Directory.CreateDirectory(dir);
                string held = Path.Combine(dir, "larpslop-20261205-100000.log");
                File.WriteAllLines(held, MadeUpSession(13).ToArray(), new UTF8Encoding(false));
                bool whole;
                using (new FileStream(held, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) OfLog(held, avery, out whole);
                bool wholeAfter;
                SessionFigures freed = OfLog(held, avery, out wholeAfter).Figures();
                check("a held log is not read whole", !whole && wholeAfter && freed != null && freed.Frames == 1750, whole + " " + wholeAfter);
            }
            catch (Exception ex) { check("a held log", false, ex.Message); }
            finally { try { Directory.Delete(dir, true); } catch (Exception) { } }

            total = count;
            return passed;
        }

        static bool SameJson(Dictionary<string, object> a, Dictionary<string, object> b) { return Json.Write(a) == Json.Write(b); }

        // An fps line as host.rs writes it.
        static string FpsText(double fps, double ms, long draws, long dropped)
        {
            return string.Format(Inv, "{0:0.0} fps, {1:0.0} ms/frame (17.8 ms preparing: copies 9.8 ms 25.9 MB; 0.2 ms on the GPU; 3.3 ms copying back 0.3 MB), " +
                "{2} draws/frame; dropped per frame: {3} without a host pipeline (0 being made), 0 indirect executions", fps, ms, draws, dropped);
        }

        // A made-up session: the start, 2 fps lines while loading, then `playing` fps lines 5 s apart from 10:00:15,
        // each with its frame-times line, and the end. Figures over 13 lines (60 s): frames 1750 in 60 s (the first
        // frame-times line only starts the clock) = 29.17 fps; 9 of 13 fps lines at 29.5 or more = 69.2 %; median of
        // the medians 34 ms, of the 99th percentiles 49.5 ms; longest 120.4 ms; dropped 372 at most, in 2 of 13 lines =
        // 15.4 %; card memory 15973 MB at most, shared 4906 MB (debug lines). At the 30 fps cap, said by the launcher's
        // switch and larp's settings line.
        static List<string> MadeUpSession(int playing) { return MadeUpSession(playing, 30, 30); }

        // The same at another cap: `said` in the launcher's switches, `taken` in larp's settings line (0: that line
        // does not say one), each fps line's rate times said / 30 (the frame-times lines as they are).
        static List<string> MadeUpSession(int playing, int said, int taken)
        {
            double[] fps = { 30.0, 30.1, 29.4, 30.0, 29.9, 25.2, 29.5, 28.0, 29.6, 30.0, 30.0, 29.0, 30.0 };
            double scale = said > 0 ? said / 30.0 : 1;
            long[] dropped = { 0, 0, 12, 0, 0, 372, 0, 0, 0, 0, 0, 0, 0 };
            long[] n = { 120, 150, 150, 150, 150, 150, 150, 140, 140, 140, 140, 145, 145 };
            double[] median = { 40, 33, 33, 34, 33, 34, 35, 36, 36, 34, 33, 33, 34 };
            double[] p99 = { 62, 48, 45, 60, 47, 90, 70, 52, 50, 61, 44, 46, 49 };
            double[] longest = { 201.0, 55.1, 49.0, 66.7, 50.2, 120.4, 88.0, 60.0, 58.3, 70.1, 47.9, 52.0, 51.5 };
            List<string> lines = new List<string>();
            DateTime t0 = new DateTime(2026, 12, 5, 10, 0, 0, DateTimeKind.Utc);
            Func<double, string, string, string> at = delegate (double sec, string level, string text)
            {
                string stamp = t0.AddSeconds(sec).ToString("yyyy-MM-dd'T'HH:mm:ss.ffffff'Z'", Inv);
                // tracing's colours on every other line
                return ((int)sec) % 2 == 0
                    ? "\x1B[2m" + stamp + "\x1B[0m \x1B[32m" + level + "\x1B[0m \x1B[2mlarp_gpu::host\x1B[0m\x1B[2m:\x1B[0m " + text
                    : stamp + " " + level + " larp_gpu::host: " + text;
            };
            Func<long, double, double, double, string> times = delegate (long frames, double med, double p, double max)
            {
                return string.Format(Inv, "times between presents over {0} frames: shortest 30.1 ms, median {1:0.0}, 95th percentile 40.2, 99th {2:0.0}, longest {3:0.0}; " +
                    "change from one to the next: median 0.4 ms, 95th percentile 6.1, largest 30.2", frames, med, p, max);
            };
            lines.Add("# LARPSLOP launcher 0.1; switches: " + (said > 0 ? "LARP_FRAME_RATE=" + said.ToString(Inv) + " " : "") +
                      "LARP_LOG=info LARP_PIPELINE_PROGRESS=1 LARP_PLAIN_SAVES=1");
            lines.Add("> larp.exe run \"D:\\Games\\Copy One\\game.exe\" --execute --console series-x   (2026-12-05 11:00:00)");
            lines.Add("title          7952987A, storage C:\\Users\\avery\\AppData\\Local\\larpslop\\data\\7952987A\\storage (2048 MB)");
            lines.Add("settings       C:\\Users\\avery\\AppData\\Local\\larpslop\\data\\settings.txt: every option at default (the title's own values)" +
                      (taken > 0 ? "; fixed by the environment: frame_rate=" + taken.ToString(Inv) + " (LARP_FRAME_RATE)" : ""));
            lines.Add("bound          game.exe: 1200 hle, 340 host, 12 title, 0 missing");
            lines.Add(at(1, " INFO", "host device: D3D12 device made"));
            lines.Add(at(1.5, " INFO", "host device: mesh shaders supported=true"));
            lines.Add(at(2, "DEBUG", "video memory as the system counts it, at the swap chain: the card's own: budget 15000 MB, in use 2231 MB, 12002 MB could still be reserved, " +
                                     "0 MB reserved; the PC's shared with the card: budget 15123 MB, in use 4906 MB, 7689 MB could still be reserved, 0 MB reserved"));
            // loading: few draws, a slow frame rate, many dropped (none of it counts)
            for (int i = 0; i < 2; i++)
            {
                double sec = 5 + 5 * i;
                lines.Add(at(sec, " INFO", times(37, 135, 200, 201.2)));
                lines.Add(at(sec + 0.0001, " INFO", FpsText(7.4, 135.0, 707, 5000)));
            }
            for (int i = 0; i < playing && i < fps.Length; i++)
            {
                double sec = 15 + 5 * i;
                lines.Add(at(sec, " INFO", FpsText(fps[i] * scale, 1000.0 / (fps[i] * scale), 2110 + 300 * i, dropped[i])));
                lines.Add(at(sec + 0.0001, " INFO", times(n[i], median[i], p99[i], longest[i])));
                if (i == 5)
                    lines.Add(at(sec + 0.2, "DEBUG", "card memory: the system changed its budget from 23748 MB to 21356 MB (frame 2925); at the last look 15973 MB of the card's and " +
                                                     "2515 MB of the PC's shared memory were in use"));
            }
            lines.Add("title exited with 0");
            return lines;
        }
    }
}
