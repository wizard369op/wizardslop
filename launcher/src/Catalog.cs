// LARPSLOP launcher: larp's switches, as crates\larp-gpu\src\catalog.rs lists them (build-launcher.ps1 writes the
// table, obj\Catalog.cs, from it at every build), and what the Extra switches box says of a line.
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
using System;
using System.Collections.Generic;

namespace LarpSlop
{
    static partial class Catalog
    {
        // One LARP_ variable larp reads: its name, how it reads it (catalog.rs Reads: Asked, AskedOn, One, Zero,
        // NotZero, Set, Value), what is in force when it is not set, and a line about it.
        public sealed class Entry
        {
            public readonly string Name, Reads, Default, Text;
            public readonly bool Tuned;
            public Entry(string name, string reads, string def, string text, bool tuned = false)
            {
                Name = name; Reads = reads; Default = def; Text = text; Tuned = tuned;
            }
        }

        static Dictionary<string, Entry> byName;

        public static Entry Find(string name)
        {
            if (byName == null)
            {
                Dictionary<string, Entry> d = new Dictionary<string, Entry>(StringComparer.OrdinalIgnoreCase);
                foreach (Entry e in All) d[e.Name] = e;
                byName = d;
            }
            Entry got;
            return name != null && byName.TryGetValue(name, out got) ? got : null;
        }

        // Read as on whenever it is set, `0` too (Reads::Set): only taking the line out turns it off.
        public static bool SetOnly(string name) { Entry e = Find(name); return e != null && e.Reads == "Set"; }

        // An engine optimization that Compatibility mode puts aside, including any manual value.
        public static bool Tuned(string name) { Entry e = Find(name); return e != null && e.Tuned; }

        // A value that says off, for a switch read as on with 1, or as on whenever set.
        public static bool SaysOff(string value)
        {
            string v = (value ?? "").Trim().ToLowerInvariant();
            return v == "0" || v == "off" || v == "false" || v == "no";
        }

        // The tests (--selftest): the table was read whole, and a few of its switches as catalog.rs has them.
        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0, count = 0;
            Action<string, bool> check = delegate (string name, bool ok) { count++; if (ok) passed++; else failures.Add("catalog " + name); };
            check("read whole (over 100 switches)", All.Length > 100);
            int tuned = 0;
            foreach (Entry entry in All) if (entry.Tuned) tuned++;
            if (Find(Switches.Compatibility) != null) check("native performance options", tuned >= 18 && Tuned("LARP_TITLE_PRIORITY_CAP") && Tuned("larp_raw_max") &&
                  Tuned("LARP_HEAP_AHEAD_UPLOAD_HEAPS") && !Tuned("LARP_RESOLUTION") && !Tuned("LARP_FRAME_SAMPLES") && !Tuned(null));
            check("crash data is on whenever set", SetOnly("LARP_D3D12_DRED") && SetOnly("larp_d3d12_dred"));
            check("a value switch", Find("LARP_FRAME_RATE") != null && Find("LARP_FRAME_RATE").Reads == "Value" && !SetOnly("LARP_FRAME_RATE"));
            check("one read as 1", Find("LARP_SKIP_INTRO") != null && Find("LARP_SKIP_INTRO").Default == "off");
            check("the stream cache's default", Find("LARP_DSTORAGE_CACHE_GB") != null && Find("LARP_DSTORAGE_CACHE_GB").Default == "256");
            check("names no switch larp lacks", Find("LARP_HDR") == null && Find("LARP_RELAY") == null && Find(null) == null);
            bool listed = true;
            foreach (string[] i in Switches.Insertable) listed &= Find(i[0].Substring(0, i[0].IndexOf('='))) != null;
            check("Advanced's switches to add are larp's", listed);
            check("its texts read (no escapes left)", Find("LARP_D3D12_DRED").Text.Length > 20 && !Find("LARP_D3D12_DRED").Text.Contains("\\\""));
            total = count;
            return passed;
        }
    }
}
