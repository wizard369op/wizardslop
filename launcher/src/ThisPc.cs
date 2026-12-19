// LARPSLOP launcher: this PC in a few figures, for the log export's summary (Export.PcSummary): the graphics card
// larp makes its device on and its memory, the monitor and its refresh rate, memory, processor threads. The facts are
// the PC check's (Compat.Probe).
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
using System;

namespace LarpSlop
{
    class ThisPc
    {
        public string Gpu = "";
        public double Vram;
        public int Width, Height, Hz, Threads;
        public double Ram;

        // The card is the one larp makes its device on (Compat.Pick: the first by performance that can, else adapter 0),
        // not the one with the most memory of its own. None, or only the software adapter: no card.
        public static ThisPc FromFacts(Compat.Facts f)
        {
            ThisPc pc = new ThisPc();
            Compat.Card card = f.Gpu;
            if (card != null && !card.Software)
            {
                pc.Gpu = card.Name;
                pc.Vram = card.DedicatedMb > 0 ? Math.Round(card.DedicatedMb / 1024.0) : 0;
            }
            pc.Width = f.Width; pc.Height = f.Height; pc.Hz = f.Hz;
            pc.Ram = Math.Max(0, f.RamGb);
            pc.Threads = f.Threads > 0 ? f.Threads : Environment.ProcessorCount;
            return pc;
        }

        // The last check's facts, or a check now (off the window's thread: it makes D3D12 devices).
        public static ThisPc Look()
        {
            Compat.Facts f = Compat.Last ?? Compat.Probe(null, null);
            return FromFacts(f);
        }
    }
}
