// LARPSLOP launcher: the PC check. Probe() gathers facts about this PC (the processor and its x86-64-v3 bits, the
// graphics card larp makes its device on and what a D3D12 device on it answers, memory and the page file, Windows,
// the Visual C++ runtime, free space, Smart App Control, the monitor, the player's copy). Judge() turns facts, and
// what larp.exe needs beside it, into rows (a status and reason ids with numbers) and a verdict, by fixed rules with
// no probing. The host sends facts, statuses and reason ids; the page writes every word.
//
//   larpslop.exe --pc <file.json>     Probe and Judge, the result written as indented JSON; no window, no WebView2
//
// Every rule comes from larp's source or a run on the tested PC (RX 7900 XTX, Ryzen 7 7800X3D, 32 GB, Windows 11);
// where a threshold has neither behind it, its comment says so. Statuses: tested (the same as the tested PC), ok,
// warn, fail, unknown (the probe failed; never blocks). Verdict: cant (a row fails), tested (no fail or warn, and the
// card and processor are the tested ones), should. Play never waits on the verdict.
//
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows.Forms;
using Microsoft.Win32;

namespace LarpSlop
{
    static class Compat
    {
        // ================================================================ the facts

        // One graphics adapter as DXGI lists it, and what a D3D12 device on it answers. -1: not known (the call
        // failed or was not made).
        public class Card
        {
            public int Index = -1;                 // its EnumAdapters1 index (0: the default adapter)
            public int Preference = -1;            // its place in the high-performance order (IDXGIFactory6); -1 not known
            public string Name = "";
            public uint Vendor, Device;
            public long DedicatedMb = -1, BudgetMb = -1, Luid;
            public string Driver = "";             // the user-mode driver's version a.b.c.d ("" not known)
            public bool Software;                  // the software adapter (Flags & 2) or the Basic Render Driver (0x1414/0x8c)
            public bool Fl12;                      // a feature level 12_0 device was made on it
            public int FeatureLevel = -1;          // the highest D3D_FEATURE_LEVEL (0xc200 = 12_2); 0: no D3D12 device at all
            public int ShaderModel = -1;           // the highest D3D_SHADER_MODEL (0x66 = 6.6); -1: every call failed
            public bool SmCapped;                  // this Windows' runtime does not know 6.6: ShaderModel is its ceiling, not the card's
            public int BindingTier = -1, MeshTier = -1, WaveOps = -1, LanesMin = -1, LanesMax = -1, UploadHeap = -1;
            public int Barriers = -1;              // D3D12 enhanced barriers: 1, 0, -1 (this Windows' runtime does not know the query)
            public int RtTier = -1;                // the ray tracing tier (11 = 1.1); -1 not known
            // The translator's own test (crates\larp-shader\src\emit\host.rs): hardware, a 12_0 device, SM 6.6 or higher.
            public bool Passed { get { return !Software && Fl12 && ShaderModel >= 0x66; } }
        }

        public class Facts
        {
            public DateTime At;
            // the processor
            public string CpuName = "", CpuVendor = "";
            public string CpuHow = "none";         // how the bits were learnt: "cpuid" (the stub), "pf" (Windows' AVX2 flag), "none"
            public int Family = -1, Model = -1, Stepping = -1, Cores = -1, Threads = -1;
            public List<string> V3Present = new List<string>(), V3Missing = new List<string>();
            public int OsAvx = -1;                 // Windows keeps AVX state (GetEnabledXStateFeatures() & 4): 1, 0, -1
            // the graphics card
            public bool GpuProbed;                 // DXGI answered (false: every card fact is unknown)
            public Card Gpu;                       // the one larp makes its device on (Pick; null: none)
            public List<Card> Adapters = new List<Card>();   // the hardware adapters, in Windows' order
            public string GpuError = "";
            // memory
            public double RamGb = -1, CommitGb = -1;
            public int PageFileManaged = -1;       // 1 Windows manages a page file's size, 0 set sizes or none, -1 not known
            // Windows
            public string Product = "", DisplayVersion = "";
            public int Build = -1, Ubr = -1, MediaPack = -1;
            public bool Is64 = true;
            public List<string> VcrtMissing;       // null: not known
            // free space: the cache folder's drive (larp's pipelines, shaders and stream store), and %LOCALAPPDATA%'s
            public double CacheFreeGb = -1, LocalFreeGb = -1;
            public int SameDrive = -1;
            public int CacheKept = -1;             // the cache folder holds pipelines (the first start is behind): 1, 0, -1
            public int Sac = -1;                   // Smart App Control: 0 off, 1 on, 2 evaluation, -1 not known
            public int Width, Height, Hz, GpuScheduling = -1;
            // the player's copy
            public bool GameSet;
            public int GameFound = -1;
            public string GameCode = "unknown";    // the 12 bytes the plain-saves patch checks: "match", "differs", "unknown"
        }

        static volatile Facts last;
        // The last probe's facts (null before the first).
        public static Facts Last { get { return last; } }

        // Windows can pick a different GPU for the game and the launcher.
        // Offer the switch if an XT is present. The engine checks the
        // actual rendering adapter and its features in tuning.rs.
        static bool IsRx7900Xt(Card card)
        {
            return card != null && !card.Software && card.Vendor == 0x1002 && card.Device == 0x744c &&
                   card.DedicatedMb >= 20 * 1024 - 512 && card.DedicatedMb <= 20 * 1024 + 512;
        }

        public static bool HasRx7900Xt(Facts facts)
        {
            return facts != null && (IsRx7900Xt(facts.Gpu) || facts.Adapters.Exists(IsRx7900Xt));
        }

        // ---------------------------------------------------------------- Probe: facts only, no rules

        // `cacheDir`: larp's cache folder (null: larp's default); `gameExe`: the player's copy (null: none set). Never
        // throws: a part that fails stays unknown.
        public static Facts Probe(string cacheDir, string gameExe)
        {
            Facts f = new Facts();
            Try(delegate { ProbeWindows(f); });
            Try(delegate { ProbeCpu(f); });
            Try(delegate { ProbeGpu(f); });
            Try(delegate { ProbeMemory(f); });
            Try(delegate { ProbeDisk(f, cacheDir); });
            Try(delegate { ProbeMonitor(f); });
            Try(delegate { ProbeGame(f, gameExe); });
            f.At = DateTime.UtcNow;
            last = f;
            return f;
        }

        static void Try(Action a) { try { a(); } catch (Exception) { } }

        // ---- Windows, its runtime DLLs, Smart App Control, GPU scheduling

        [DllImport("ntdll.dll")] static extern int RtlGetVersion(IntPtr info);

        // larp.exe imports vcruntime140.dll and msvcp140.dll; the title's imports of any of them go to System32's
        // (crates\larp-hle\src\host.rs).
        static readonly string[] Vcrt = { "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll", "msvcp140_2.dll",
                                          "msvcp140_atomic_wait.dll", "msvcp140_codecvt_ids.dll" };

        static void ProbeWindows(Facts f)
        {
            f.Is64 = Environment.Is64BitOperatingSystem;
            try
            {
                // OSVERSIONINFOEXW, 284 bytes: dwOSVersionInfoSize at 0, dwMajorVersion 4, dwMinorVersion 8, dwBuildNumber 12
                // (RtlGetVersion is not lied to by compatibility shims, as GetVersionEx is)
                IntPtr info = Marshal.AllocHGlobal(284);
                try
                {
                    Zero(info, 284);
                    Marshal.WriteInt32(info, 0, 284);
                    if (RtlGetVersion(info) == 0) f.Build = Marshal.ReadInt32(info, 12);
                }
                finally { Marshal.FreeHGlobal(info); }
            }
            catch (Exception) { }
            try
            {
                using (RegistryKey k = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion"))
                    if (k != null)
                    {
                        f.Product = Convert.ToString(k.GetValue("ProductName", ""), CultureInfo.InvariantCulture).Trim();
                        f.DisplayVersion = Convert.ToString(k.GetValue("DisplayVersion", ""), CultureInfo.InvariantCulture).Trim();
                        if (f.DisplayVersion.Length == 0) f.DisplayVersion = Convert.ToString(k.GetValue("ReleaseId", ""), CultureInfo.InvariantCulture).Trim();
                        object ubr = k.GetValue("UBR");
                        if (ubr is int) f.Ubr = (int)ubr;
                        int b;
                        if (f.Build < 0 && int.TryParse(Convert.ToString(k.GetValue("CurrentBuildNumber", ""), CultureInfo.InvariantCulture), out b)) f.Build = b;
                    }
            }
            catch (Exception) { }
            // (Windows 11 keeps "Windows 10" in ProductName; the build tells them apart.)
            if (f.Build >= 22000 && f.Product.StartsWith("Windows 10", StringComparison.Ordinal)) f.Product = "Windows 11" + f.Product.Substring(10);
            string system = Environment.SystemDirectory;     // (this process is 64-bit: the real System32)
            f.MediaPack = File.Exists(Path.Combine(system, "mfplat.dll")) ? 1 : 0;     // missing on an N edition without the Media Feature Pack
            List<string> missing = new List<string>();
            foreach (string dll in Vcrt) if (!File.Exists(Path.Combine(system, dll))) missing.Add(dll);
            f.VcrtMissing = missing;
            try
            {
                using (RegistryKey k = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Control\CI\Policy"))
                {
                    object v = k == null ? null : k.GetValue("VerifiedAndReputablePolicyState");
                    if (v is int) f.Sac = (int)v;
                }
            }
            catch (Exception) { }
            try
            {
                using (RegistryKey k = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Control\GraphicsDrivers"))
                {
                    object v = k == null ? null : k.GetValue("HwSchMode");
                    if (v != null) f.GpuScheduling = Convert.ToInt32(v, CultureInfo.InvariantCulture) == 2 ? 1 : 0;
                }
            }
            catch (Exception) { }
        }

        // ---- the processor: CPUID through a small stub of machine code

        [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr VirtualAlloc(IntPtr address, UIntPtr size, uint type, uint protect);
        [DllImport("kernel32.dll", SetLastError = true)] static extern bool VirtualProtect(IntPtr address, UIntPtr size, uint protect, out uint old);
        [DllImport("kernel32.dll", SetLastError = true)] static extern bool VirtualFree(IntPtr address, UIntPtr size, uint type);
        [DllImport("kernel32.dll")] static extern bool FlushInstructionCache(IntPtr process, IntPtr address, UIntPtr size);
        [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
        [DllImport("kernel32.dll")] static extern ulong GetEnabledXStateFeatures();
        [DllImport("kernel32.dll")] static extern bool IsProcessorFeaturePresent(int feature);
        [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetLogicalProcessorInformationEx(int relationship, IntPtr buffer, ref uint length);

        [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate void CpuidFn(uint leaf, uint subleaf, IntPtr regs);

        // cpuid(leaf, subleaf) into regs[0..3] = eax, ebx, ecx, edx. The Windows x64 convention passes the leaf in ecx,
        // the subleaf in edx and the pointer in r8. cpuid overwrites rbx, which the caller keeps (non-volatile), so it
        // is kept in r9 (volatile, unused here) rather than on the stack: the stub never moves rsp, a leaf function
        // that needs no unwind data. 28 bytes:
        //   49 89 D9      mov r9, rbx        REX.W+B, 89 /r (mov r/m64, r64), ModRM 11 011(rbx) 001(r9)
        //   89 C8         mov eax, ecx       89 /r, ModRM 11 001(ecx) 000(eax)
        //   89 D1         mov ecx, edx       89 /r, ModRM 11 010(edx) 001(ecx)
        //   0F A2         cpuid
        //   41 89 00      mov [r8], eax      REX.B, 89 /r, ModRM 00 000(eax) 000(r8), no displacement
        //   41 89 58 04   mov [r8+4], ebx    REX.B, 89 /r, ModRM 01 011(ebx) 000(r8), disp8 4
        //   41 89 48 08   mov [r8+8], ecx    REX.B, 89 /r, ModRM 01 001(ecx) 000(r8), disp8 8
        //   41 89 50 0C   mov [r8+12], edx   REX.B, 89 /r, ModRM 01 010(edx) 000(r8), disp8 12
        //   4C 89 CB      mov rbx, r9        REX.W+R, 89 /r, ModRM 11 001(r9) 011(rbx)
        //   C3            ret
        internal static readonly byte[] CpuidCode = {
            0x49, 0x89, 0xD9,
            0x89, 0xC8,
            0x89, 0xD1,
            0x0F, 0xA2,
            0x41, 0x89, 0x00,
            0x41, 0x89, 0x58, 0x04,
            0x41, 0x89, 0x48, 0x08,
            0x41, 0x89, 0x50, 0x0C,
            0x4C, 0x89, 0xCB,
            0xC3,
        };

        // The x86-64-v3 bits. larp.exe is built for plain x86-64; the title was compiled for the console's processor
        // (Zen 2), which has them all (crates\larp-loader\src\console_insn.rs). Where: 0 leaf 1 ECX, 1 leaf 7.0 EBX,
        // 2 leaf 0x80000001 ECX.
        static readonly string[] V3Names = { "AVX", "AVX2", "BMI1", "BMI2", "FMA", "F16C", "LZCNT", "MOVBE", "OSXSAVE", "SSE4.1", "SSE4.2", "POPCNT", "CMPXCHG16B" };
        static readonly int[] V3Where = { 0, 1, 1, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0 };
        static readonly int[] V3Bit = { 28, 5, 3, 8, 12, 29, 5, 22, 27, 19, 20, 23, 13 };

        public static void DecodeV3(uint leaf1Ecx, uint leaf7Ebx, uint ext1Ecx, List<string> present, List<string> missing)
        {
            uint[] regs = { leaf1Ecx, leaf7Ebx, ext1Ecx };
            for (int i = 0; i < V3Names.Length; i++)
                ((regs[V3Where[i]] >> V3Bit[i] & 1) != 0 ? present : missing).Add(V3Names[i]);
        }

        // Leaf 0: the vendor's 12 letters in EBX, EDX, ECX.
        public static string Vendor(uint ebx, uint edx, uint ecx)
        {
            StringBuilder s = new StringBuilder();
            foreach (uint r in new uint[] { ebx, edx, ecx })
                for (int i = 0; i < 4; i++) { char c = (char)(r >> (8 * i) & 0xff); if (c != 0) s.Append(c); }
            return s.ToString().Trim();
        }

        // Leaf 1 EAX: family and model, with the extended fields as the vendors define them.
        public static void Signature(uint eax, out int family, out int model, out int stepping)
        {
            int baseFamily = (int)(eax >> 8 & 0xf), baseModel = (int)(eax >> 4 & 0xf);
            stepping = (int)(eax & 0xf);
            family = baseFamily == 0xf ? baseFamily + (int)(eax >> 20 & 0xff) : baseFamily;
            model = baseFamily == 0xf || baseFamily == 6 ? (int)(eax >> 16 & 0xf) << 4 | baseModel : baseModel;
        }

        static void ProbeCpu(Facts f)
        {
            f.Threads = Environment.ProcessorCount;
            try
            {
                using (RegistryKey k = Registry.LocalMachine.OpenSubKey(@"HARDWARE\DESCRIPTION\System\CentralProcessor\0"))
                    if (k != null)
                    {
                        f.CpuName = Regex.Replace(Convert.ToString(k.GetValue("ProcessorNameString", ""), CultureInfo.InvariantCulture), @"\s+", " ").Trim();
                        f.CpuVendor = Convert.ToString(k.GetValue("VendorIdentifier", ""), CultureInfo.InvariantCulture).Trim();
                        // "AMD64 Family 25 Model 97 Stepping 2": what the stub would read, for when it cannot
                        Match m = Regex.Match(Convert.ToString(k.GetValue("Identifier", ""), CultureInfo.InvariantCulture), @"Family (\d+) Model (\d+) Stepping (\d+)");
                        if (m.Success)
                        {
                            f.Family = int.Parse(m.Groups[1].Value, CultureInfo.InvariantCulture);
                            f.Model = int.Parse(m.Groups[2].Value, CultureInfo.InvariantCulture);
                            f.Stepping = int.Parse(m.Groups[3].Value, CultureInfo.InvariantCulture);
                        }
                    }
            }
            catch (Exception) { }
            try { f.Cores = PhysicalCores(); } catch (Exception) { }
            try { f.OsAvx = (GetEnabledXStateFeatures() & 4) != 0 ? 1 : 0; } catch (Exception) { f.OsAvx = -1; }   // XSTATE_MASK_AVX
            try
            {
                uint[] r0, r1 = null, r7 = null, e1 = null;
                string brand = "";
                IntPtr code = IntPtr.Zero, regs = IntPtr.Zero;
                try
                {
                    code = VirtualAlloc(IntPtr.Zero, (UIntPtr)4096u, 0x3000 /* MEM_COMMIT | MEM_RESERVE */, 0x04 /* PAGE_READWRITE */);
                    if (code == IntPtr.Zero) throw new InvalidOperationException("VirtualAlloc: error " + Marshal.GetLastWin32Error());
                    Marshal.Copy(CpuidCode, 0, code, CpuidCode.Length);
                    uint old;
                    if (!VirtualProtect(code, (UIntPtr)4096u, 0x20 /* PAGE_EXECUTE_READ */, out old))
                        throw new InvalidOperationException("VirtualProtect: error " + Marshal.GetLastWin32Error());
                    FlushInstructionCache(GetCurrentProcess(), code, (UIntPtr)(uint)CpuidCode.Length);
                    regs = Marshal.AllocHGlobal(16);
                    CpuidFn cpuid = (CpuidFn)Marshal.GetDelegateForFunctionPointer(code, typeof(CpuidFn));
                    Func<uint, uint, uint[]> run = delegate (uint leaf, uint sub)
                    {
                        Zero(regs, 16);
                        cpuid(leaf, sub, regs);
                        return new uint[] { (uint)Marshal.ReadInt32(regs, 0), (uint)Marshal.ReadInt32(regs, 4), (uint)Marshal.ReadInt32(regs, 8), (uint)Marshal.ReadInt32(regs, 12) };
                    };
                    r0 = run(0, 0);
                    if (r0[0] >= 1) r1 = run(1, 0);
                    if (r0[0] >= 7) r7 = run(7, 0);
                    uint extMax = run(0x80000000u, 0)[0];
                    if (extMax >= 0x80000001u) e1 = run(0x80000001u, 0);
                    if (extMax >= 0x80000004u)
                    {
                        StringBuilder b = new StringBuilder();
                        for (uint leaf = 0x80000002u; leaf <= 0x80000004u; leaf++)
                            foreach (uint r in run(leaf, 0))
                                for (int i = 0; i < 4; i++) { char c = (char)(r >> (8 * i) & 0xff); if (c != 0) b.Append(c); }
                        brand = Regex.Replace(b.ToString(), @"\s+", " ").Trim();
                    }
                }
                finally
                {
                    if (regs != IntPtr.Zero) Marshal.FreeHGlobal(regs);
                    if (code != IntPtr.Zero) VirtualFree(code, UIntPtr.Zero, 0x8000 /* MEM_RELEASE */);
                }
                string vendor = Vendor(r0[1], r0[3], r0[2]);
                if (vendor.Length > 0) f.CpuVendor = vendor;
                if (f.CpuName.Length == 0) f.CpuName = brand;
                if (r1 != null) { int fam, mod, step; Signature(r1[0], out fam, out mod, out step); f.Family = fam; f.Model = mod; f.Stepping = step; }
                f.V3Present.Clear(); f.V3Missing.Clear();
                DecodeV3(r1 != null ? r1[2] : 0, r7 != null ? r7[1] : 0, e1 != null ? e1[2] : 0, f.V3Present, f.V3Missing);
                f.CpuHow = "cpuid";
            }
            catch (Exception)
            {
                // Windows' own flag for AVX2 (PF_AVX2_INSTRUCTIONS_AVAILABLE, trusted from Windows 10 2004, build 19041):
                // only AVX2 is learnt; before that build nothing is.
                f.V3Present.Clear(); f.V3Missing.Clear();
                f.CpuHow = "none";
                try
                {
                    if (f.Build >= 19041)
                    {
                        (IsProcessorFeaturePresent(40) ? f.V3Present : f.V3Missing).Add("AVX2");
                        f.CpuHow = "pf";
                    }
                }
                catch (Exception) { }
            }
        }

        // GetLogicalProcessorInformationEx(RelationProcessorCore = 0): one record per physical core, each starting with
        // Relationship (int) and Size (int, the record's bytes).
        static int PhysicalCores()
        {
            uint length = 0;
            GetLogicalProcessorInformationEx(0, IntPtr.Zero, ref length);      // (the size it needs)
            if (length == 0 || length > 1 << 24) return -1;
            IntPtr buffer = Marshal.AllocHGlobal((int)length);
            try
            {
                if (!GetLogicalProcessorInformationEx(0, buffer, ref length)) return -1;
                int cores = 0;
                for (long at = 0; at + 8 <= length; )
                {
                    int relation = Marshal.ReadInt32(buffer, (int)at), size = Marshal.ReadInt32(buffer, (int)at + 4);
                    if (size <= 0) break;
                    if (relation == 0) cores++;
                    at += size;
                }
                return cores;
            }
            finally { Marshal.FreeHGlobal(buffer); }
        }

        // ---- the graphics card larp makes its device on
        //
        // Vtable slots (pointers; IntPtr.Size bytes each), from the Dxgi and Direct3D12 bindings of windows-rs 0.62:
        //   IUnknown       0 QueryInterface, 1 AddRef, 2 Release
        //   IDXGIObject    3 SetPrivateData, 4 SetPrivateDataInterface, 5 GetPrivateData, 6 GetParent
        //   IDXGIFactory   7 EnumAdapters, 8 MakeWindowAssociation, 9 GetWindowAssociation, 10 CreateSwapChain,
        //                  11 CreateSoftwareAdapter
        //   IDXGIFactory1  12 EnumAdapters1, 13 IsCurrent
        //   IDXGIFactory2  14 IsWindowedStereoEnabled, 15 CreateSwapChainForHwnd, 16 CreateSwapChainForCoreWindow,
        //                  17 GetSharedResourceAdapterLuid, 18 RegisterStereoStatusWindow, 19 RegisterStereoStatusEvent,
        //                  20 UnregisterStereoStatus, 21 RegisterOcclusionStatusWindow, 22 RegisterOcclusionStatusEvent,
        //                  23 UnregisterOcclusionStatus, 24 CreateSwapChainForComposition   (12 + 2 = 14 .. 14 + 11 - 1 = 24)
        //   IDXGIFactory3  25 GetCreationFlags;  IDXGIFactory4  26 EnumAdapterByLuid, 27 EnumWarpAdapter
        //   IDXGIFactory5  28 CheckFeatureSupport;  IDXGIFactory6  29 EnumAdapterByGpuPreference
        //   IDXGIAdapter   7 EnumOutputs, 8 GetDesc, 9 CheckInterfaceSupport
        //   IDXGIAdapter1  10 GetDesc1;  IDXGIAdapter2  11 GetDesc2
        //   IDXGIAdapter3  12 RegisterHardwareContentProtectionTeardownStatusEvent, 13 UnregisterHardwareContentProtection-
        //                  TeardownStatus, 14 QueryVideoMemoryInfo                          (11 + 3 = 14)
        //   ID3D12Object   3 GetPrivateData, 4 SetPrivateData, 5 SetPrivateDataInterface, 6 SetName
        //   ID3D12Device   7 GetNodeCount, 8 CreateCommandQueue, 9 CreateCommandAllocator, 10 CreateGraphicsPipelineState,
        //                  11 CreateComputePipelineState, 12 CreateCommandList, 13 CheckFeatureSupport   (6 + 7 = 13)

        static readonly Guid IidFactory1 = new Guid("770aae78-f26f-4dba-a829-253c83d1b387");
        static readonly Guid IidFactory6 = new Guid("c1b6694f-ff09-44a9-b03c-77900a0a1d17");
        static readonly Guid IidAdapter1 = new Guid("29038f61-3839-4626-91fd-086879011a05");
        static readonly Guid IidAdapter3 = new Guid("645967a4-1392-4310-a798-8053ce3e93fd");
        static readonly Guid IidDxgiDevice = new Guid("54ec77fa-1377-44e6-8c32-88fd5f44c84c");
        static readonly Guid IidD3D12Device = new Guid("189819f1-1db6-4b57-be54-1821339b85f7");

        [DllImport("dxgi.dll")] static extern int CreateDXGIFactory1(ref Guid riid, out IntPtr factory);
        [DllImport("d3d12.dll")] static extern int D3D12CreateDevice(IntPtr adapter, int minimumFeatureLevel, ref Guid riid, out IntPtr device);

        [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int EnumAdapters1Fn(IntPtr self, uint index, out IntPtr adapter);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int EnumAdapterByGpuPreferenceFn(IntPtr self, uint index, int preference, ref Guid riid, out IntPtr adapter);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int GetDesc1Fn(IntPtr self, IntPtr desc);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int CheckInterfaceSupportFn(IntPtr self, ref Guid iid, out long umdVersion);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int QueryVideoMemoryInfoFn(IntPtr self, uint node, int group, IntPtr info);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int CheckFeatureSupportFn(IntPtr self, int feature, IntPtr data, int size);

        static T Slot<T>(IntPtr self, int slot) where T : class
        {
            IntPtr vtable = Marshal.ReadIntPtr(self);
            return (T)(object)Marshal.GetDelegateForFunctionPointer(Marshal.ReadIntPtr(vtable, slot * IntPtr.Size), typeof(T));
        }

        // As larp picks it (Pick, after crates\larp-gpu\src\host.rs, create_host_device): the adapters in IDXGIFactory6's
        // high-performance order, else the default adapter. (Windows' Graphics settings can choose another for larp.exe
        // alone; this process sees its own order.) Every adapter is probed once, so the facts list them all with whether
        // each would pass.
        static void ProbeGpu(Facts f)
        {
            IntPtr factory = IntPtr.Zero;
            try
            {
                Guid iid = IidFactory1;
                int hr = CreateDXGIFactory1(ref iid, out factory);
                if (hr < 0 || factory == IntPtr.Zero) { factory = IntPtr.Zero; f.GpuError = "CreateDXGIFactory1 " + Hex(hr); return; }
                List<Card> all = new List<Card>();
                EnumAdapters1Fn enumAdapters1 = Slot<EnumAdapters1Fn>(factory, 12);
                for (uint i = 0; i < 64; i++)
                {
                    IntPtr a;
                    if (enumAdapters1(factory, i, out a) < 0 || a == IntPtr.Zero) break;     // DXGI_ERROR_NOT_FOUND past the last
                    try { Card c = ProbeAdapter(a, (int)i); if (c != null) all.Add(c); }
                    finally { Marshal.Release(a); }
                }
                try { Prefer(factory, all); } catch (Exception) { }     // (no order: Pick takes the default adapter)
                f.GpuProbed = true;
                foreach (Card c in all) if (!c.Software) f.Adapters.Add(c);
                f.Gpu = Pick(all);
            }
            catch (Exception e) { f.GpuError = e.GetType().Name + ": " + e.Message; }
            finally { if (factory != IntPtr.Zero) Marshal.Release(factory); }
        }

        // Each card's place in the high-performance order: IDXGIFactory6::EnumAdapterByGpuPreference(i,
        // DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE = 2), matched to the probed cards by LUID. Windows 10 before 1803 has no
        // IDXGIFactory6: every Preference stays -1.
        static void Prefer(IntPtr factory, List<Card> all)
        {
            Guid iid = IidFactory6;
            IntPtr factory6;
            if (Marshal.QueryInterface(factory, ref iid, out factory6) < 0 || factory6 == IntPtr.Zero) return;
            try
            {
                EnumAdapterByGpuPreferenceFn byPreference = Slot<EnumAdapterByGpuPreferenceFn>(factory6, 29);
                Guid adapter1 = IidAdapter1;
                for (uint i = 0; i < 64; i++)
                {
                    IntPtr a;
                    if (byPreference(factory6, i, 2, ref adapter1, out a) < 0 || a == IntPtr.Zero) break;
                    try
                    {
                        Card seen = new Card();
                        if (!ReadDesc(a, seen)) continue;
                        foreach (Card c in all) if (c.Luid == seen.Luid && c.Preference < 0) { c.Preference = (int)i; break; }
                    }
                    finally { Marshal.Release(a); }
                }
            }
            finally { Marshal.Release(factory6); }
        }

        // The card larp makes its device on (crates\larp-gpu\src\host.rs, create_host_device): in the high-performance
        // order, the first that is not the software adapter (a remote one is tried like any other), makes a 12_0 device
        // and has D3D12 enhanced barriers. Barriers Windows' own D3D12 cannot answer for (-1) count as there: larp's newer
        // runtime decides. None of them, or no order: larp makes its device on the default adapter, the first
        // EnumAdapters1 lists (the rules then say what it lacks). null: no adapter.
        public static Card Pick(List<Card> all)
        {
            Card best = null;
            foreach (Card c in all)
                if (c.Preference >= 0 && !c.Software && c.Fl12 && c.Barriers != 0 && (best == null || c.Preference < best.Preference)) best = c;
            if (best != null) return best;
            foreach (Card c in all) if (c.Index == 0) return c;
            return null;
        }

        // One adapter: its description; for a hardware one its driver, its budget and what a device on it answers.
        static Card ProbeAdapter(IntPtr adapter, int index)
        {
            Card c = new Card();
            c.Index = index;
            if (!ReadDesc(adapter, c)) return null;
            if (c.Software) return c;
            try { c.Driver = DriverVersion(adapter); } catch (Exception) { }
            try { c.BudgetMb = BudgetMb(adapter); } catch (Exception) { }
            IntPtr device = IntPtr.Zero;
            try
            {
                Guid iid = IidD3D12Device;
                if (D3D12CreateDevice(adapter, 0xc000 /* D3D_FEATURE_LEVEL_12_0 */, ref iid, out device) >= 0 && device != IntPtr.Zero)
                {
                    c.Fl12 = true;
                    Features(device, c);
                }
                else
                {
                    // No 12_0 device: the level it has, for the facts (11_0 is the lowest D3D12 makes).
                    device = IntPtr.Zero;
                    c.FeatureLevel = 0;
                    if (D3D12CreateDevice(adapter, 0xb000 /* D3D_FEATURE_LEVEL_11_0 */, ref iid, out device) >= 0 && device != IntPtr.Zero)
                    {
                        int level = MaxLevel(device, Slot<CheckFeatureSupportFn>(device, 13));
                        c.FeatureLevel = level > 0 ? level : 0xb000;
                    }
                    else device = IntPtr.Zero;
                }
            }
            catch (Exception) { }
            finally { if (device != IntPtr.Zero) Marshal.Release(device); }
            return c;
        }

        // DXGI_ADAPTER_DESC1, 312 bytes on x64: Description (128 WCHAR) at 0, VendorId 256, DeviceId 260, SubSysId 264,
        // Revision 268, DedicatedVideoMemory (SIZE_T) 272, DedicatedSystemMemory 280, SharedSystemMemory 288,
        // AdapterLuid (LowPart 296, HighPart 300), Flags 304, then 4 bytes of padding.
        static bool ReadDesc(IntPtr adapter, Card c)
        {
            IntPtr desc = Marshal.AllocHGlobal(312);
            try
            {
                Zero(desc, 312);
                if (Slot<GetDesc1Fn>(adapter, 10)(adapter, desc) < 0) return false;
                c.Name = Marshal.PtrToStringUni(desc, 128).Split('\0')[0].Trim();
                c.Vendor = (uint)Marshal.ReadInt32(desc, 256);
                c.Device = (uint)Marshal.ReadInt32(desc, 260);
                c.DedicatedMb = Marshal.ReadInt64(desc, 272) >> 20;
                c.Luid = (long)Marshal.ReadInt32(desc, 300) << 32 | (uint)Marshal.ReadInt32(desc, 296);
                uint flags = (uint)Marshal.ReadInt32(desc, 304);
                c.Software = (flags & 2) != 0 || (c.Vendor == 0x1414 && c.Device == 0x8c);   // DXGI_ADAPTER_FLAG_SOFTWARE; Basic Render
                return true;
            }
            finally { Marshal.FreeHGlobal(desc); }
        }

        // IDXGIAdapter::CheckInterfaceSupport(IDXGIDevice): the user-mode driver's version, four 16-bit parts high to
        // low.
        static string DriverVersion(IntPtr adapter)
        {
            Guid iid = IidDxgiDevice;
            long v;
            if (Slot<CheckInterfaceSupportFn>(adapter, 9)(adapter, ref iid, out v) < 0) return "";
            return string.Format(CultureInfo.InvariantCulture, "{0}.{1}.{2}.{3}", v >> 48 & 0xffff, v >> 32 & 0xffff, v >> 16 & 0xffff, v & 0xffff);
        }

        // IDXGIAdapter3::QueryVideoMemoryInfo(node 0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL = 0): DXGI_QUERY_VIDEO_MEMORY_INFO,
        // 32 bytes: Budget (u64) at 0, CurrentUsage 8, AvailableForReservation 16, CurrentReservation 24.
        static long BudgetMb(IntPtr adapter)
        {
            Guid iid = IidAdapter3;
            IntPtr a3;
            if (Marshal.QueryInterface(adapter, ref iid, out a3) < 0 || a3 == IntPtr.Zero) return -1;
            IntPtr info = Marshal.AllocHGlobal(32);
            try
            {
                Zero(info, 32);
                if (Slot<QueryVideoMemoryInfoFn>(a3, 14)(a3, 0, 0, info) < 0) return -1;
                return Marshal.ReadInt64(info, 0) >> 20;
            }
            finally { Marshal.FreeHGlobal(info); Marshal.Release(a3); }
        }

        // SHADER_MODEL presets, the highest first: a runtime that does not know a preset fails the call, and one that
        // knows it answers min(preset, the driver's highest). This is Windows' own D3D12 runtime: larp brings a newer one,
        // D3D12\D3D12Core.dll, which the launcher does not load. Windows 10's own knows 6.5 at most (6.6 came with
        // Windows 11 and the Agility SDK), so there the first preset that answers is 0x65 whatever the card: that answer
        // is the runtime's ceiling (SmCapped), not a "no". Only an answer under 0x66 to a preset of 0x66 or more is one,
        // and on Windows 11 only: Windows 10's may take that preset and still answer 6.5 (the verdict, ---- gpu).
        static readonly int[] ShaderModels = { 0x69, 0x68, 0x67, 0x66, 0x65, 0x64, 0x63, 0x62, 0x61, 0x60, 0x51 };

        static void Features(IntPtr device, Card c)
        {
            CheckFeatureSupportFn check = Slot<CheckFeatureSupportFn>(device, 13);
            c.FeatureLevel = MaxLevel(device, check);
            IntPtr data = Marshal.AllocHGlobal(64);
            try
            {
                // D3D12_FEATURE_SHADER_MODEL (7), 4 bytes: HighestShaderModel, in and out
                foreach (int preset in ShaderModels)
                {
                    Zero(data, 64);
                    Marshal.WriteInt32(data, 0, preset);
                    if (check(device, 7, data, 4) >= 0) { c.ShaderModel = Marshal.ReadInt32(data, 0); c.SmCapped = preset < 0x66; break; }
                }
                // D3D12_FEATURE_D3D12_OPTIONS (0), 60 bytes: ResourceBindingTier (int) at 16
                Zero(data, 64);
                if (check(device, 0, data, 60) >= 0) c.BindingTier = Marshal.ReadInt32(data, 16);
                // D3D12_FEATURE_D3D12_OPTIONS1 (8), 24 bytes: WaveOps (BOOL) at 0, WaveLaneCountMin 4, WaveLaneCountMax 8
                Zero(data, 64);
                if (check(device, 8, data, 24) >= 0)
                {
                    c.WaveOps = Marshal.ReadInt32(data, 0) != 0 ? 1 : 0;
                    c.LanesMin = Marshal.ReadInt32(data, 4);
                    c.LanesMax = Marshal.ReadInt32(data, 8);
                }
                // D3D12_FEATURE_D3D12_OPTIONS5 (27), 12 bytes: RaytracingTier (int) at 8: 0 none, 10 tier 1.0, 11 tier 1.1
                Zero(data, 64);
                if (check(device, 27, data, 12) >= 0) c.RtTier = Marshal.ReadInt32(data, 8);
                // D3D12_FEATURE_D3D12_OPTIONS7 (32), 8 bytes: MeshShaderTier (int) at 0: 0 none, 10 tier 1
                Zero(data, 64);
                if (check(device, 32, data, 8) >= 0) c.MeshTier = Marshal.ReadInt32(data, 0);
                // D3D12_FEATURE_D3D12_OPTIONS12 (41), 12 bytes: EnhancedBarriersSupported (BOOL) at 4. A runtime older than
                // the query fails it: not known here, as larp's own runtime knows it
                Zero(data, 64);
                if (check(device, 41, data, 12) >= 0) c.Barriers = Marshal.ReadInt32(data, 4) != 0 ? 1 : 0;
                // D3D12_FEATURE_D3D12_OPTIONS16 (45), 8 bytes: GPUUploadHeapSupported (BOOL) at 4; a failed call (an older
                // runtime) counts as no, as larp counts it (for the facts only)
                Zero(data, 64);
                c.UploadHeap = check(device, 45, data, 8) >= 0 && Marshal.ReadInt32(data, 4) != 0 ? 1 : 0;
            }
            finally { Marshal.FreeHGlobal(data); }
        }

        // D3D12_FEATURE_FEATURE_LEVELS (2), 24 bytes on x64: NumFeatureLevels (uint) at 0, pFeatureLevelsRequested
        // (pointer) at 8, MaxSupportedFeatureLevel at 16. A runtime that does not know 12_2 refuses the list: then
        // without it. -1: not known.
        static int MaxLevel(IntPtr device, CheckFeatureSupportFn check)
        {
            int[][] lists = { new int[] { 0xc200, 0xc100, 0xc000, 0xb100, 0xb000 }, new int[] { 0xc100, 0xc000, 0xb100, 0xb000 } };
            IntPtr data = Marshal.AllocHGlobal(24), levels = Marshal.AllocHGlobal(4 * 5);
            try
            {
                foreach (int[] list in lists)
                {
                    Zero(data, 24);
                    Marshal.Copy(list, 0, levels, list.Length);
                    Marshal.WriteInt32(data, 0, list.Length);
                    Marshal.WriteIntPtr(data, 8, levels);
                    if (check(device, 2, data, 24) >= 0) return Marshal.ReadInt32(data, 16);
                }
                return -1;
            }
            finally { Marshal.FreeHGlobal(levels); Marshal.FreeHGlobal(data); }
        }

        // ---- memory and the page file

        [StructLayout(LayoutKind.Sequential)]
        class MemoryStatus { public uint Length = 64, Load; public ulong TotalPhys, AvailPhys, TotalPageFile, AvailPageFile, TotalVirtual, AvailVirtual, AvailExtended; }
        [DllImport("kernel32.dll")] static extern bool GlobalMemoryStatusEx([In, Out] MemoryStatus s);
        [DllImport("kernel32.dll")] static extern bool GetPhysicallyInstalledSystemMemory(out ulong kilobytes);

        static void ProbeMemory(Facts f)
        {
            MemoryStatus m = new MemoryStatus();
            if (GlobalMemoryStatusEx(m))
            {
                f.RamGb = Math.Ceiling(m.TotalPhys / 1073741824.0);                 // (Windows reports a little under what is fitted)
                f.CommitGb = Math.Round(m.TotalPageFile / 1073741824.0, 1);         // the commit limit: memory plus the page files
            }
            // What is fitted, from the firmware's table: a processor's own graphics can take gigabytes of it before
            // Windows counts (32 GB fitted, 30 seen), which read as "a little under the tested PC's 32 GB"
            ulong kb;
            try { if (GetPhysicallyInstalledSystemMemory(out kb) && kb > 0) f.RamGb = InstalledGb(kb, f.RamGb); }
            catch (EntryPointNotFoundException) { }
            ProbePageFile(f);
        }

        // The fitted memory in GB from the firmware's kilobytes; Windows' own count when the firmware's is not larger
        // (some firmware tables say less than Windows sees) or is no whole GB near it.
        public static double InstalledGb(ulong kb, double seen)
        {
            double gb = Math.Round(kb / 1048576.0);
            return seen < 0 || (gb > seen && gb - seen <= 8) ? gb : seen;
        }

        static void ProbePageFile(Facts f)
        {
            try
            {
                using (RegistryKey k = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management"))
                {
                    string[] files = k == null ? null : k.GetValue("PagingFiles") as string[];
                    if (files != null) f.PageFileManaged = PageFileManaged(files) ? 1 : 0;
                }
            }
            catch (Exception) { }
        }

        // PagingFiles: "?:\pagefile.sys" (Windows manages every drive's) or "<drive>:\pagefile.sys 0 0" (Windows sizes
        // that one); "<drive>:\pagefile.sys <min> <max>" is a set size.
        public static bool PageFileManaged(string[] entries)
        {
            foreach (string e in entries)
            {
                string t = (e ?? "").Trim();
                if (t.StartsWith("?:\\", StringComparison.Ordinal) || Regex.IsMatch(t, @"\s0\s+0$")) return true;
            }
            return false;
        }

        // ---- free space

        static void ProbeDisk(Facts f, string cacheDir)
        {
            if (string.IsNullOrEmpty(cacheDir)) cacheDir = Places.DefaultCache;
            // the volume that holds the folder (a junction or a mounted folder counts as its target's), as Storage measures it
            long cache, local, size;
            CacheMove.Space(cacheDir, out cache, out size);
            CacheMove.Space(Places.LocalAppData, out local, out size);
            if (cache >= 0) f.CacheFreeGb = Math.Round(cache / 1073741824.0, 1);
            if (local >= 0) f.LocalFreeGb = Math.Round(local / 1073741824.0, 1);
            try { f.CacheKept = Places.HasAny(Path.Combine(cacheDir, "pipelines")) ? 1 : 0; } catch (Exception) { }
            try
            {
                string a = Path.GetPathRoot(Path.GetFullPath(cacheDir)), b = Path.GetPathRoot(Path.GetFullPath(Places.LocalAppData));
                f.SameDrive = string.Equals(a, b, StringComparison.OrdinalIgnoreCase) ? 1 : 0;
            }
            catch (Exception) { }
        }

        // ---- the primary monitor's present mode

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct DevMode
        {
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
            public short SpecVersion, DriverVersion, Size, DriverExtra;
            public int Fields, PositionX, PositionY, Orientation, FixedOutput;
            public short Color, Duplex, YResolution, TTOption, Collate;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FormName;
            public short LogPixels;
            public int BitsPerPel, PelsWidth, PelsHeight, DisplayFlags, DisplayFrequency;
            public int IcmMethod, IcmIntent, MediaType, DitherType, Reserved1, Reserved2, PanningWidth, PanningHeight;
        }
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string device, int mode, ref DevMode dm);

        static void ProbeMonitor(Facts f)
        {
            DevMode dm = new DevMode();
            dm.Size = (short)Marshal.SizeOf(typeof(DevMode));
            if (EnumDisplaySettingsW(null, -1 /* ENUM_CURRENT_SETTINGS */, ref dm)) { f.Width = dm.PelsWidth; f.Height = dm.PelsHeight; f.Hz = dm.DisplayFrequency; }
        }

        // ---- the player's copy: only its headers and 12 bytes are read; it is never loaded or run

        // The function the plain-saves patch changes, and its bytes in the build larp runs: LARP_PLAIN_SAVES=1 (always
        // set by the launcher) refuses any other build, and the run stops at once with exit 1 (apps\larp\src\plain_saves.rs).
        const uint SaveCheckRva = 0x028d0d60;
        static readonly byte[] SaveCheckCode = { 0xff, 0xc9, 0xf7, 0xc1, 0xf7, 0xff, 0xff, 0xff, 0x0f, 0x94, 0xc0, 0xc3 };

        static void ProbeGame(Facts f, string exe)
        {
            f.GameSet = !string.IsNullOrEmpty(exe);
            if (!f.GameSet) return;
            f.GameFound = File.Exists(exe) ? 1 : 0;
            if (f.GameFound == 0) return;
            using (FileStream s = new FileStream(exe, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            {
                // IMAGE_DOS_HEADER.e_lfanew at 0x3c; "PE\0\0", then IMAGE_FILE_HEADER: NumberOfSections at +6,
                // SizeOfOptionalHeader at +20; the section headers (40 bytes each) after the optional header:
                // VirtualSize at 8, VirtualAddress 12, SizeOfRawData 16, PointerToRawData 20.
                byte[] dos = ReadAt(s, 0, 64);
                if (dos.Length < 64 || dos[0] != 'M' || dos[1] != 'Z') return;                 // not a PE file: unknown
                int pe = BitConverter.ToInt32(dos, 0x3c);
                if (pe < 64 || pe > 1 << 20) return;
                byte[] head = ReadAt(s, pe, 24);
                if (head.Length < 24 || head[0] != 'P' || head[1] != 'E' || head[2] != 0 || head[3] != 0) return;
                int count = BitConverter.ToUInt16(head, 6), optional = BitConverter.ToUInt16(head, 20);
                byte[] table = ReadAt(s, pe + 24 + optional, count * 40);
                if (count == 0 || table.Length < count * 40) return;
                uint[][] sections = new uint[count][];
                for (int i = 0; i < count; i++)
                    sections[i] = new uint[] { BitConverter.ToUInt32(table, i * 40 + 12), BitConverter.ToUInt32(table, i * 40 + 8),
                                               BitConverter.ToUInt32(table, i * 40 + 20), BitConverter.ToUInt32(table, i * 40 + 16) };
                long at = RvaToOffset(sections, SaveCheckRva);
                // not in the file, or running past it: larp refuses that copy as it refuses other bytes
                byte[] code = at < 0 ? new byte[0] : ReadAt(s, at, SaveCheckCode.Length);
                bool same = code.Length == SaveCheckCode.Length;
                for (int i = 0; same && i < code.Length; i++) same = code[i] == SaveCheckCode[i];
                f.GameCode = same ? "match" : "differs";
            }
        }

        // The file offset of an RVA as larp's PE reader maps it: the first section that holds it, where raw data
        // padded past the virtual size is not part of the section. sections[i] = {VirtualAddress, VirtualSize,
        // PointerToRawData, SizeOfRawData}. -1: no section holds it (or the offset would pass 4 GiB).
        public static long RvaToOffset(uint[][] sections, uint rva)
        {
            foreach (uint[] s in sections)
            {
                if (rva < s[0]) continue;
                uint delta = rva - s[0];
                uint backed = s[1] == 0 ? s[3] : Math.Min(s[1], s[3]);
                if (delta >= backed) continue;
                ulong offset = (ulong)s[2] + delta;
                return offset > uint.MaxValue ? -1 : (long)offset;
            }
            return -1;
        }

        static byte[] ReadAt(FileStream s, long at, int count)
        {
            if (at < 0 || count <= 0 || at >= s.Length) return new byte[0];
            s.Seek(at, SeekOrigin.Begin);
            byte[] b = new byte[count];
            int have = 0, got;
            while (have < count && (got = s.Read(b, have, count - have)) > 0) have += got;
            if (have == count) return b;
            byte[] part = new byte[have];
            Buffer.BlockCopy(b, 0, part, 0, have);
            return part;
        }

        static void Zero(IntPtr p, int bytes) { for (int i = 0; i + 4 <= bytes; i += 4) Marshal.WriteInt32(p, i, 0); }

        static string Hex(int hr) { return "0x" + ((uint)hr).ToString("X8", CultureInfo.InvariantCulture); }

        // ================================================================ Judge: rules only, no probing

        public class Row
        {
            public readonly string Id;
            public string Status, Reason;          // Status null until a finding; Reason: the first of the worst status
            readonly List<KeyValuePair<int, string>> reasons = new List<KeyValuePair<int, string>>();
            public readonly Dictionary<string, object> Numbers = new Dictionary<string, object>();

            public Row(string id) { Id = id; }

            // A finding: the row takes the worst status seen.
            public Row Add(string status, string reason)
            {
                int rank = Rank(status);
                if (reason != null && !Reasons.Contains(reason)) reasons.Add(new KeyValuePair<int, string>(rank, reason));
                if (Status == null || rank > Rank(Status)) { Status = status; Reason = reason; }
                else if (rank == Rank(Status) && Reason == null) Reason = reason;
                return this;
            }

            public Row Put(string key, object value) { Numbers[key] = value; return this; }

            // A note that changes neither the status nor the first reason (listed after the others).
            public Row Note(string reason)
            {
                if (!Reasons.Contains(reason)) reasons.Add(new KeyValuePair<int, string>(0, reason));
                return this;
            }

            // every reason, the worst first (in the order found within a status)
            public List<string> Reasons
            {
                get
                {
                    List<string> list = new List<string>();
                    for (int rank = 4; rank >= 0; rank--)
                        foreach (KeyValuePair<int, string> r in reasons) if (r.Key == rank) list.Add(r.Value);
                    return list;
                }
            }

            public Dictionary<string, object> ToJson()
            {
                Dictionary<string, object> d = new Dictionary<string, object>();
                d["id"] = Id;
                d["status"] = Status ?? "unknown";
                d["reason"] = Reason;
                d["reasons"] = Reasons;
                foreach (KeyValuePair<string, object> p in Numbers) d[p.Key] = p.Value;
                return d;
            }
        }

        static int Rank(string status)
        {
            switch (status)
            {
                case "fail": return 4;
                case "warn": return 3;
                case "unknown": return 2;
                case "ok": return 1;
                default: return 0;      // tested
            }
        }

        public class Result
        {
            public string Verdict = "should";
            public List<string> Untested = new List<string>();
            public List<Row> Rows = new List<Row>();
            public Row Find(string id) { foreach (Row r in Rows) if (r.Id == id) return r; return null; }
        }

        // Rows in this order: gpu, cpu, vram, ram, os, vcrt, disk, files; then commit, sac and the player's copy when
        // they apply. `release`: larp.exe is beside the launcher (Release.Find); `missing`: what larp.exe needs beside it
        // and lacks (Release.Missing).
        public static Result Judge(Facts f, bool release, List<string> missing)
        {
            Result result = new Result();
            Card g = f.Gpu;
            bool device = f.GpuProbed && g != null && !g.Software && g.Fl12;

            // ---- gpu. larp makes its device on the card Pick names, at feature level 12_0: without one nothing is drawn.
            // The next five fail too: the translated shaders are SM 6.6 DXIL that index the descriptor heaps (binding
            // tier 3; crates\larp-shader\src\emit\host.rs), pipelines with mesh shaders are refused without them
            // (crates\larp-gpu\src\pipeline\host.rs), wave programs need wave ops, and a device without D3D12 enhanced
            // barriers is no host device (crates\larp-gpu\src\host.rs, enhanced_barriers). A failed call counts as no,
            // but three queries Windows' runtime may be too old to know: the shader model past 6.5 (every Windows 10), the
            // mesh tier (before 2004, build 19041) and the barriers. Those are not known here, a note each (larp's own
            // runtime decides at the start). And a "no" to the barriers
            // is a warning, not a fail: it is Windows' own D3D12 that answers here, and larp makes its device with
            // the newer one it brings, which may say yes on the same card and driver; larp's own check decides. Below ray
            // tracing tier 1.1 larp turns ray tracing off (crates\larp-gpu\src\rt.rs): a warning. Two problems are
            // reported and not solved: a GPU hang about 13 s into the world on RX 6800 XT cards (RX 6000, 0x73xx), a
            // driver crash before the menu on RX 9000 cards (0x75xx; LARP_PIPELINE_WORKERS=1 may avoid it).
            Row gpu = new Row("gpu");
            // Windows 10's own runtime never reads past 6.5, whatever the preset it takes: an answer under 6.6 there is its
            // ceiling too, not the card's. (0.2.2 took only a failed 6.6 preset for that; a Windows 10 22H2 PC with an RX
            // 6600 XT still read "card too old" with it: wizardslop #5.)
            bool smCapped = g != null && (g.SmCapped || (f.Build >= 0 && f.Build < 22000 && g.ShaderModel >= 0 && g.ShaderModel < 0x66));
            if (!f.GpuProbed) gpu.Add("unknown", null);
            else if (!device) gpu.Add("fail", "no-card");
            else
            {
                if (g.ShaderModel < 0x66 && !smCapped) gpu.Add("fail", "no-sm66");
                if (g.BindingTier < 3) gpu.Add("fail", "no-tier3");
                if (g.MeshTier == 0) gpu.Add("fail", "no-mesh");
                if (g.WaveOps != 1) gpu.Add("fail", "no-waveops");
                if (g.Barriers == 0) gpu.Add("warn", "no-barriers");
                if (gpu.Status != "fail")
                {
                    // (0x744c is every Navi 31 card: the 7900 XT with 20 GB and the 7900 GRE with 16 GB too; of them only
                    // the XTX has 24 GB)
                    if (g.Vendor == 0x1002 && g.Device == 0x744c && Math.Round(g.DedicatedMb / 1024.0) == 24) gpu.Add("tested", null);
                    else if (g.LanesMin == 32 && g.LanesMax == 64) gpu.Add("ok", "rdna-untested");
                    else if (g.LanesMax == 32) gpu.Add("ok", "wave32");          // wave64 programs that cross 32-lane halves get no pipeline
                    else gpu.Add("warn", "wave-other");                          // no code path for this wave width
                    // (larp's own table of the generations, Switches.AmdGen: the RX 6400 and 6500 XT are RX 6000 cards, the RX 5000 not)
                    if (Switches.AmdGen(g.Vendor, g.Device) == "rdna2") gpu.Add("warn", "rdna2-hang");
                    if (Switches.AmdGen(g.Vendor, g.Device) == "rdna4") gpu.Add("warn", "rdna4-crash");
                    if (g.RtTier >= 0 && g.RtTier < 11) gpu.Add("warn", "no-rt11");
                    if (smCapped) gpu.Note("sm-unknown");
                    if (g.MeshTier < 0) gpu.Note("mesh-unknown");
                    if (g.Barriers < 0) gpu.Note("barriers-unknown");
                }
            }
            // (Windows' own D3D12 answers here; under 19041 it does not know mesh shaders either: mesh-unknown)
            gpu.Put("oldWindows", f.Build >= 0 && f.Build < 19041);
            if (g != null)
            {
                gpu.Put("name", g.Name).Put("vendorId", Hex4(g.Vendor)).Put("deviceId", Hex4(g.Device)).Put("driver", g.Driver)
                   .Put("shaderModel", ShaderModelText(g.ShaderModel)).Put("shaderModelCapped", smCapped).Put("featureLevel", LevelText(g.FeatureLevel))
                   .Put("lanesMin", N(g.LanesMin)).Put("lanesMax", N(g.LanesMax)).Put("software", g.Software)
                   .Put("barriers", Bool(g.Barriers)).Put("rtTier", N(g.RtTier));
            }
            // more than one card: larp takes the one Pick names; Windows' Graphics settings can choose another for larp.exe
            if (f.Adapters.Count > 1)
            {
                List<string> others = new List<string>();
                foreach (Card c in f.Adapters) if (c != g) others.Add(c.Name);
                gpu.Note("two-cards").Put("others", others);
            }
            result.Rows.Add(gpu);

            // ---- cpu. larp.exe is built for plain x86-64 (no target-cpu in .cargo\config.toml). The title was compiled
            // for the console's processor (Zen 2), and larp does in software only the few of its instructions other
            // processors lack that crates\larp-loader\src\console_insn.rs lists (clzero, rdpru, monitorx, mwaitx, extrq,
            // insertq, rdpid, clwb). The title's code uses AVX and AVX2 throughout (its code section holds hundreds of
            // 256-bit integer forms, vpbroadcastd and vpermq among them, and tens of thousands of AVX ones), so a
            // processor without them, or a Windows that keeps no AVX state, fails (the first such instruction ends the
            // run with 0xC000001D). Another x86-64-v3 bit missing alone is a warning: whether the title uses it is not
            // known. The AMD-only ones take that slower path on Intel. The title's threads are made for 14 processors
            // (crates\larp-hle\src\modules\placement.rs); under 12 warns (a threshold no run has measured).
            Row cpu = new Row("cpu");
            List<string> lacks = new List<string>(f.V3Missing);
            if (f.OsAvx == 0) lacks.Add("OS-AVX");
            if (f.CpuName.IndexOf("7800X3D", StringComparison.OrdinalIgnoreCase) >= 0) cpu.Add("tested", null);
            else if (f.CpuVendor == "AuthenticAMD") cpu.Add("ok", null);
            else if (f.CpuVendor == "GenuineIntel") cpu.Add("ok", "intel-emulated");
            else if (f.CpuVendor.Length > 0) cpu.Add("ok", "vendor-other");
            else cpu.Add("unknown", null);
            if (lacks.Contains("AVX") || lacks.Contains("AVX2") || lacks.Contains("OS-AVX")) cpu.Add("fail", "no-avx2");
            else if (lacks.Count > 0) cpu.Add("warn", "no-v3");
            if (f.Threads > 0 && f.Threads < 12) cpu.Add("warn", "few-threads");
            cpu.Put("name", f.CpuName).Put("vendor", f.CpuVendor).Put("threads", N(f.Threads)).Put("cores", N(f.Cores))
               .Put("missing", lacks).Put("how", f.CpuHow);
            result.Rows.Add(cpu);

            // ---- vram. The tested card has 24 GB; how much larp needs is not measured, so never a fail. (Rounded: a 20 GB
            // card reports a little under 20 * 1024 MB.)
            Row vram = new Row("vram");
            if (!device) vram.Add("unknown", null);
            else
            {
                long gb = (long)Math.Round(g.DedicatedMb / 1024.0);
                if (gb >= 20) vram.Add(gb == 24 ? "tested" : "ok", null);
                else if (gb >= 12) vram.Add("warn", "vram-mid");
                else vram.Add("warn", "vram-low");
                vram.Put("gb", gb).Put("mb", g.DedicatedMb).Put("budgetMb", N(g.BudgetMb));
            }
            result.Rows.Add(vram);

            // ---- ram. The tested PC has 32 GB. The title is given 13.5 GB, as on the console, and the process commits
            // more than that (the layer's own memory too; not measured as a need): under 12 GB fails, under 32 warns.
            Row ram = new Row("ram");
            if (f.RamGb < 0) ram.Add("unknown", null);
            else if (f.RamGb >= 32) ram.Add(f.RamGb == 32 ? "tested" : "ok", null);
            else if (f.RamGb >= 24) ram.Add("warn", "ram-mid");
            else if (f.RamGb >= 12) ram.Add("warn", "ram-low");
            else ram.Add("fail", "ram-tiny");
            ram.Put("gb", f.RamGb < 0 ? null : (object)f.RamGb);
            result.Rows.Add(ram);

            // ---- os. larp.exe imports VirtualAlloc2 and MapViewOfFile3 (build 17134), and makes its device with the D3D12
            // runtime it brings (1.620, D3D12\D3D12Core.dll), which Windows 10 1909 (build 18363) and later load. Tested
            // on Windows 11 only. The game's videos need Media Foundation (missing on an N edition), which larp passes
            // through to the PC's (crates\larp-hle\src\modules\media.rs).
            Row os = new Row("os");
            if (!f.Is64) os.Add("fail", "os-32bit");
            if (f.Build < 0) os.Add("unknown", null);
            else if (f.Build < 18363) os.Add("fail", "os-old");
            else if (f.Build >= 22000) os.Add("tested", null);
            else os.Add("ok", "win10-untested");
            if (f.MediaPack == 0) os.Add("warn", "no-media");
            os.Put("build", N(f.Build)).Put("ubr", N(f.Ubr)).Put("product", f.Product).Put("displayVersion", f.DisplayVersion)
              .Put("win11", f.Build >= 22000).Put("is64", f.Is64);
            result.Rows.Add(os);

            // ---- vcrt. Without them larp.exe stops at once with 0xC0000135.
            Row vcrt = new Row("vcrt");
            if (f.VcrtMissing == null) vcrt.Add("unknown", null);
            else if (f.VcrtMissing.Count > 0) vcrt.Add("fail", "vcrt-missing");
            else vcrt.Add("ok", null);
            vcrt.Put("missing", f.VcrtMissing ?? new List<string>());
            result.Rows.Add(vcrt);

            // ---- disk: the cache folder's drive. On the tested PC a cold first start left 12 GB in the cache (pipelines
            // 6.9 GB, shaders 3.9 GB); larp's stream store there grows with play up to 256 GB
            // (crates\larp-hle\src\modules\dstorage\store.rs, LARP_DSTORAGE_CACHE_GB). Under 12 GB before the first start
            // fails; under 40 GB warns (a threshold no run has measured).
            Row disk = new Row("disk");
            if (f.CacheFreeGb < 0) disk.Add("unknown", null);
            else
            {
                if (f.CacheKept != 1 && f.CacheFreeGb < 12) disk.Add("fail", "disk-full");
                else if (f.CacheFreeGb < 40) disk.Add("warn", "disk-low");
                else disk.Add("ok", null);
                disk.Put("freeGb", f.CacheFreeGb);
            }
            disk.Put("cacheFreeGb", f.CacheFreeGb < 0 ? null : (object)f.CacheFreeGb).Put("kept", Bool(f.CacheKept));
            result.Rows.Add(disk);

            // ---- files: larp.exe beside the launcher, and what it needs beside it (D3D12\D3D12Core.dll: no device
            // without it; shader-replace\: no run without it). Play refuses to start without them.
            Row files = new Row("files");
            if (!release) files.Add("fail", "larp-missing");
            else if (missing != null && missing.Count > 0) files.Add("fail", "files-missing");
            else files.Add("ok", null);
            files.Put("missing", missing ?? new List<string>());
            result.Rows.Add(files);

            // ---- commit, shown when it warns. The process commits more than the title's 13.5 GB;
            // larp ends the run when the commit limit (memory plus page files) is reached. A page file Windows sizes grows
            // with the need. (48 GB: a threshold no run has measured.)
            if (f.CommitGb >= 0 && f.CommitGb < 48 && f.PageFileManaged == 0)
                result.Rows.Add(new Row("commit").Add("warn", "pagefile-small").Put("commitGb", f.CommitGb).Put("managed", false));

            // ---- sac, shown when on: larp.exe is not signed and loads the title's images as DLLs it writes
            // (crates\larp-loader\src\prepare.rs; untested).
            if (f.Sac == 1) result.Rows.Add(new Row("sac").Add("warn", "sac-on").Put("state", f.Sac));

            // ---- the player's copy, when one is set. Whether the title's own DLLs are beside it needs the title's
            // imports: not checked here (dlls "unknown").
            if (f.GameSet)
            {
                Row copy = new Row("game");
                if (f.GameFound == 0) copy.Add("fail", "game-missing");
                else if (f.GameCode == "differs") copy.Add("fail", "game-version");
                else if (f.GameCode == "match") copy.Add("ok", null);
                else copy.Add("unknown", null);
                copy.Put("found", f.GameFound < 0 ? null : (object)(f.GameFound == 1)).Put("code", f.GameCode).Put("dlls", "unknown");
                result.Rows.Add(copy);
            }

            bool anyFail = false, anyWarn = false;
            foreach (Row r in result.Rows)
            {
                if (r.Status == null) r.Add("unknown", null);
                if (r.Status == "fail") anyFail = true;
                if (r.Status == "warn") anyWarn = true;
            }
            result.Verdict = anyFail ? "cant" : !anyWarn && gpu.Status == "tested" && cpu.Status == "tested" ? "tested" : "should";
            // the parts that work by the rules but are not the tested ones
            foreach (Row r in result.Rows)
                if (r.Status == "ok" && (r.Id == "gpu" || r.Id == "cpu" || r.Id == "vram" || r.Id == "ram" || r.Id == "os")) result.Untested.Add(r.Id);
            return result;
        }

        // ================================================================ JSON for the page

        // {at, verdict, untested[], rows[], facts{}} (the launcher adds state and reference).
        public static Dictionary<string, object> ToJson(Facts f, Result r)
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["at"] = f.At == default(DateTime) ? null : f.At.ToString("o", CultureInfo.InvariantCulture);
            d["verdict"] = r.Verdict;
            d["untested"] = r.Untested;
            List<object> rows = new List<object>();
            foreach (Row x in r.Rows) rows.Add(x.ToJson());
            d["rows"] = rows;
            d["facts"] = FactsJson(f);
            return d;
        }

        // The tested PC and what larp measured on it: a cold first start compiled the game's pipelines in 15 min; a
        // 2-minute drive at the 30 fps cap averaged 30 fps at up to 9,700 draws a frame, with a few frames over 50 ms; a
        // camera spin at a 60 fps cap averaged 24.4 ms a frame (41 fps). Nothing else is shown as measured.
        public static Dictionary<string, object> Reference()
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["card"] = "AMD Radeon RX 7900 XTX";
            d["cpu"] = "AMD Ryzen 7 7800X3D";
            d["ram"] = 32;
            d["firstStartMin"] = 15;
            d["driveMin"] = 2;
            d["driveFps"] = 30;
            d["driveDrawsMax"] = 9700;
            d["spinCap"] = 60;
            d["spinMs"] = 24.4;
            d["spinFps"] = 41;
            return d;
        }

        static Dictionary<string, object> FactsJson(Facts f)
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            Dictionary<string, object> cpu = new Dictionary<string, object>();
            cpu["name"] = f.CpuName; cpu["vendor"] = f.CpuVendor; cpu["family"] = N(f.Family); cpu["model"] = N(f.Model); cpu["stepping"] = N(f.Stepping);
            cpu["cores"] = N(f.Cores); cpu["threads"] = N(f.Threads); cpu["how"] = f.CpuHow;
            cpu["v3Present"] = f.V3Present; cpu["v3Missing"] = f.V3Missing; cpu["osAvx"] = Bool(f.OsAvx);
            d["cpu"] = cpu;

            Dictionary<string, object> gpu = new Dictionary<string, object>();
            gpu["probed"] = f.GpuProbed;
            gpu["picked"] = f.Gpu == null ? null : CardJson(f.Gpu, true);
            List<object> adapters = new List<object>();
            foreach (Card c in f.Adapters)
            {
                Dictionary<string, object> one = CardJson(c, false);
                one["picked"] = c == f.Gpu;
                adapters.Add(one);
            }
            gpu["adapters"] = adapters;
            gpu["error"] = f.GpuError.Length > 0 ? f.GpuError : null;
            d["gpu"] = gpu;

            Dictionary<string, object> ram = new Dictionary<string, object>();
            ram["gb"] = f.RamGb < 0 ? null : (object)f.RamGb;
            ram["commitGb"] = f.CommitGb < 0 ? null : (object)f.CommitGb;
            ram["pageFileManaged"] = f.PageFileManaged < 0 ? "unknown" : f.PageFileManaged == 1 ? "yes" : "no";
            d["ram"] = ram;

            Dictionary<string, object> os = new Dictionary<string, object>();
            os["product"] = f.Product; os["displayVersion"] = f.DisplayVersion; os["build"] = N(f.Build); os["ubr"] = N(f.Ubr);
            os["is64"] = f.Is64; os["win11"] = f.Build >= 22000; os["mfplat"] = Bool(f.MediaPack);
            d["os"] = os;

            Dictionary<string, object> vcrt = new Dictionary<string, object>();
            vcrt["missing"] = f.VcrtMissing;
            d["vcrt"] = vcrt;

            Dictionary<string, object> disk = new Dictionary<string, object>();
            disk["cacheFreeGb"] = f.CacheFreeGb < 0 ? null : (object)f.CacheFreeGb;
            disk["localFreeGb"] = f.LocalFreeGb < 0 ? null : (object)f.LocalFreeGb;
            disk["sameDrive"] = Bool(f.SameDrive);
            disk["kept"] = Bool(f.CacheKept);
            d["disk"] = disk;

            d["sac"] = f.Sac < 0 ? (object)"unknown" : f.Sac;

            Dictionary<string, object> monitor = new Dictionary<string, object>();
            monitor["width"] = f.Width; monitor["height"] = f.Height; monitor["hz"] = f.Hz;
            d["monitor"] = monitor;
            d["gpuScheduling"] = f.GpuScheduling;     // 1 on, 0 off, -1 not known

            Dictionary<string, object> game = new Dictionary<string, object>();
            game["set"] = f.GameSet;
            game["found"] = Bool(f.GameFound);
            game["code"] = f.GameCode;
            game["dlls"] = "unknown";
            d["game"] = game;
            return d;
        }

        static Dictionary<string, object> CardJson(Card c, bool full)
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["index"] = c.Index;
            d["preference"] = N(c.Preference);
            d["name"] = c.Name;
            d["vendorId"] = Hex4(c.Vendor);
            d["deviceId"] = Hex4(c.Device);
            d["dedicatedMb"] = N(c.DedicatedMb);
            d["software"] = c.Software;
            d["fl12"] = c.Fl12;
            d["featureLevel"] = LevelText(c.FeatureLevel);
            d["shaderModel"] = ShaderModelText(c.ShaderModel);
            d["shaderModelCapped"] = c.SmCapped;
            d["passed"] = c.Passed;
            if (!full) return d;
            d["driver"] = c.Driver.Length > 0 ? c.Driver : null;
            d["budgetMb"] = N(c.BudgetMb);
            d["bindingTier"] = N(c.BindingTier);
            d["meshTier"] = N(c.MeshTier);
            d["waveOps"] = Bool(c.WaveOps);
            d["lanesMin"] = N(c.LanesMin);
            d["lanesMax"] = N(c.LanesMax);
            d["uploadHeap"] = Bool(c.UploadHeap);
            d["barriers"] = Bool(c.Barriers);
            d["rtTier"] = N(c.RtTier);
            return d;
        }

        static object N(long v) { return v < 0 ? null : (object)v; }
        static object Bool(int v) { return v < 0 ? null : (object)(v != 0); }
        static string Hex4(uint v) { return "0x" + v.ToString("x4", CultureInfo.InvariantCulture); }
        // 0xc200 -> "12_2"; 0 -> "none"; -1 -> null
        static string LevelText(int level) { return level < 0 ? null : level == 0 ? "none" : (level >> 12 & 0xf) + "_" + (level >> 8 & 0xf); }
        // 0x66 -> "6.6"
        static string ShaderModelText(int sm) { return sm < 0 ? null : (sm >> 4 & 0xf) + "." + (sm & 0xf); }

        // Compact JSON (JavaScriptSerializer's) with line breaks and two-space indents; strings are left as they are.
        public static string Indent(string json)
        {
            StringBuilder s = new StringBuilder();
            int depth = 0;
            bool inString = false, escaped = false;
            for (int i = 0; i < json.Length; i++)
            {
                char c = json[i];
                if (inString)
                {
                    s.Append(c);
                    if (escaped) escaped = false;
                    else if (c == '\\') escaped = true;
                    else if (c == '"') inString = false;
                    continue;
                }
                switch (c)
                {
                    case '"': inString = true; s.Append(c); break;
                    case '{':
                    case '[':
                        if (i + 1 < json.Length && json[i + 1] == (c == '{' ? '}' : ']')) { s.Append(c).Append(json[i + 1]); i++; break; }
                        s.Append(c);
                        depth++;
                        s.Append('\n').Append(' ', 2 * depth);
                        break;
                    case '}':
                    case ']':
                        depth = Math.Max(0, depth - 1);
                        s.Append('\n').Append(' ', 2 * depth).Append(c);
                        break;
                    case ',': s.Append(c).Append('\n').Append(' ', 2 * depth); break;
                    case ':': s.Append(": "); break;
                    default: if (!char.IsWhiteSpace(c)) s.Append(c); break;
                }
            }
            return s.ToString();
        }

        // ================================================================ larpslop.exe --pc <file.json>

        // Probe and Judge with the launcher's own settings (cache folder, the player's copy, the larp.exe beside it),
        // written as indented JSON. No window and no WebView2. 0 written, 1 not.
        public static int Cli(string path)
        {
            try
            {
                Store store = Store.Load();
                string cache = store.Text("cache_dir", "");
                if (cache.Length == 0) cache = Places.DefaultCache;
                Release release = null;
                List<string> missing = null;
                try
                {
                    release = Release.Find(Path.GetDirectoryName(Application.ExecutablePath));
                    if (release != null) missing = release.Missing();
                }
                catch (Exception) { }
                Facts f = Probe(cache, store.GameExe());
                Dictionary<string, object> d = new Dictionary<string, object>();
                d["state"] = "done";
                foreach (KeyValuePair<string, object> p in ToJson(f, Judge(f, release != null, missing))) d[p.Key] = p.Value;
                d["reference"] = Reference();
                d["release"] = release != null;
                File.WriteAllText(path, Indent(Json.Write(d)) + "\n", new UTF8Encoding(false));
                return 0;
            }
            catch (Exception e)
            {
                try { File.WriteAllText(path, "{\"error\": " + Json.Write(e.GetType().Name + ": " + e.Message) + "}\n", new UTF8Encoding(false)); } catch (Exception) { }
                return 1;
            }
        }

        // ================================================================ the tests (--selftest)

        // Made-up PCs: the tested one, and others changed from it.
        static Facts TestedPc()
        {
            Facts f = new Facts();
            f.CpuName = "AMD Ryzen 7 7800X3D 8-Core Processor"; f.CpuVendor = "AuthenticAMD"; f.CpuHow = "cpuid";
            f.Family = 25; f.Model = 97; f.Stepping = 2; f.Cores = 8; f.Threads = 16; f.OsAvx = 1;
            DecodeV3(ZenLeaf1Ecx, ZenLeaf7Ebx, ZenExt1Ecx, f.V3Present, f.V3Missing);
            f.GpuProbed = true;
            f.Gpu = TestCard("AMD Radeon RX 7900 XTX", 0x1002, 0x744c, 24560, 32, 64);
            f.Adapters.Add(f.Gpu);
            f.RamGb = 32; f.CommitGb = 120.4; f.PageFileManaged = 1;
            f.Product = "Windows 11 Home"; f.DisplayVersion = "25H2"; f.Build = 26200; f.Ubr = 7000; f.MediaPack = 1;
            f.VcrtMissing = new List<string>();
            f.CacheFreeGb = 400; f.LocalFreeGb = 400; f.SameDrive = 1; f.CacheKept = 1; f.Sac = 0;
            f.Width = 2560; f.Height = 1440; f.Hz = 144; f.GpuScheduling = 0;
            f.At = new DateTime(2026, 12, 5, 12, 0, 0, DateTimeKind.Utc);
            return f;
        }

        static Card TestCard(string name, uint vendor, uint device, long mb, int lanesMin, int lanesMax)
        {
            Card c = new Card();
            c.Index = 0; c.Name = name; c.Vendor = vendor; c.Device = device; c.DedicatedMb = mb; c.BudgetMb = mb - 1000;
            c.Driver = "31.0.24033.1003"; c.Fl12 = true; c.FeatureLevel = 0xc200; c.ShaderModel = 0x68;
            c.BindingTier = 3; c.MeshTier = 10; c.WaveOps = 1; c.LanesMin = lanesMin; c.LanesMax = lanesMax; c.UploadHeap = 1;
            c.Barriers = 1; c.RtTier = 11;
            return c;
        }

        static Facts IntelPc(string name, int threads)
        {
            Facts f = TestedPc();
            f.CpuName = name; f.CpuVendor = "GenuineIntel"; f.Family = 6; f.Threads = threads; f.Cores = threads / 2;
            return f;
        }

        static Result JudgeAll(Facts f) { return Judge(f, true, new List<string>()); }

        // CPUID values of a Zen processor (leaf 1 ECX, leaf 7.0 EBX, leaf 0x80000001 ECX), and leaf 1 EAX of family 25
        // model 0x61 stepping 2
        const uint ZenLeaf1Ecx = 0x7ED8320B, ZenLeaf7Ebx = 0x219C91A9, ZenExt1Ecx = 0x75C237FF, ZenLeaf1Eax = 0x00A60F12;

        static string Said(Result r)
        {
            List<string> parts = new List<string>();
            foreach (Row x in r.Rows) parts.Add(x.Id + ":" + x.Status + (x.Reasons.Count > 0 ? "(" + string.Join(",", x.Reasons.ToArray()) + ")" : ""));
            return r.Verdict + " [" + string.Join(" ", parts.ToArray()) + "]";
        }

        static string Ids(Result r)
        {
            List<string> ids = new List<string>();
            foreach (Row x in r.Rows) ids.Add(x.Id);
            return string.Join(" ", ids.ToArray());
        }

        static bool Has(Result r, string id, string status, string reason)
        {
            Row x = r.Find(id);
            return x != null && x.Status == status && (reason == null ? x.Reason == null : x.Reasons.Contains(reason));
        }

        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0, count = 0;
            // each test gives null when it passes, else what it got
            Action<string, Func<string>> test = delegate (string name, Func<string> check)
            {
                count++;
                string got;
                try { got = check(); }
                catch (Exception e) { got = "threw " + e.GetType().Name + ": " + e.Message; }
                if (got == null) passed++; else failures.Add("compat: " + name + ": " + got);
            };

            test("the tested PC is tested", delegate
            {
                Result r = JudgeAll(TestedPc());
                return r.Verdict == "tested" && Ids(r) == "gpu cpu vram ram os vcrt disk files" && r.Untested.Count == 0 &&
                       Has(r, "gpu", "tested", null) && Has(r, "cpu", "tested", null) && Has(r, "vram", "tested", null) ? null : Said(r);
            });
            test("RTX 4070, i5-13600K, 32 GB, Windows 11: should (wave32, intel-emulated)", delegate
            {
                Facts f = IntelPc("13th Gen Intel(R) Core(TM) i5-13600K", 20);
                f.Gpu = TestCard("NVIDIA GeForce RTX 4070", 0x10de, 0x2786, 12282, 32, 32);
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                Result r = JudgeAll(f);
                return r.Verdict == "should" && Has(r, "gpu", "ok", "wave32") && Has(r, "cpu", "ok", "intel-emulated") &&
                       Has(r, "vram", "warn", "vram-mid") && r.Untested.Contains("gpu") && r.Untested.Contains("cpu") ? null : Said(r);
            });
            test("Pentium Gold G5400, GTX 760 (11_0), 8 GB, Windows 10: cant (no-card, no-avx2, ram-tiny)", delegate
            {
                Facts f = IntelPc("Intel(R) Pentium(R) Gold G5400 CPU @ 3.70GHz", 4);
                f.V3Present.Clear(); f.V3Missing.Clear();
                DecodeV3(ZenLeaf1Ecx & ~(1u << 12 | 1u << 28 | 1u << 29), ZenLeaf7Ebx & ~(1u << 3 | 1u << 5 | 1u << 8), ZenExt1Ecx, f.V3Present, f.V3Missing);
                Card kepler = new Card();
                kepler.Index = 0; kepler.Name = "NVIDIA GeForce GTX 760"; kepler.Vendor = 0x10de; kepler.Device = 0x1187; kepler.DedicatedMb = 2007;
                kepler.FeatureLevel = 0xb000;
                f.Gpu = kepler;
                f.Adapters.Clear(); f.Adapters.Add(kepler);
                f.RamGb = 8; f.Build = 19045; f.Product = "Windows 10 Pro"; f.DisplayVersion = "22H2";
                Result r = JudgeAll(f);
                Row cpu = r.Find("cpu");
                return r.Verdict == "cant" && Has(r, "cpu", "fail", "no-avx2") && cpu.Reasons.Contains("few-threads") &&
                       Has(r, "gpu", "fail", "no-card") && Has(r, "ram", "fail", "ram-tiny") && Has(r, "os", "ok", "win10-untested") &&
                       string.Join(",", ((List<string>)cpu.Numbers["missing"]).ToArray()) == "AVX,AVX2,BMI1,BMI2,FMA,F16C" ? null : Said(r);
            });
            test("AVX state off in Windows: a fail (the game's code uses AVX)", delegate
            {
                Facts f = TestedPc();
                f.OsAvx = 0;
                Result r = JudgeAll(f);
                return r.Verdict == "cant" && Has(r, "cpu", "fail", "no-avx2") &&
                       string.Join(",", ((List<string>)r.Find("cpu").Numbers["missing"]).ToArray()) == "OS-AVX" ? null : Said(r);
            });
            test("only MOVBE missing: a warning (not known to be used)", delegate
            {
                Facts f = TestedPc();
                f.V3Missing.Add("MOVBE");
                Result r = JudgeAll(f);
                return r.Verdict != "cant" && Has(r, "cpu", "warn", "no-v3") ? null : Said(r);
            });
            test("RX 9070 16 GB, 24 GB: should (vram-mid, ram-mid; the reported RX 9000 crash)", delegate
            {
                Facts f = TestedPc();
                f.Gpu = TestCard("AMD Radeon RX 9070", 0x1002, 0x7550, 16304, 32, 64);
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                f.RamGb = 24;
                Result r = JudgeAll(f);
                return r.Verdict == "should" && Has(r, "vram", "warn", "vram-mid") && Has(r, "ram", "warn", "ram-mid") &&
                       Has(r, "gpu", "warn", "rdna4-crash") && r.Find("gpu").Reasons.Contains("rdna-untested") ? null : Said(r);
            });
            test("64 GB: memory ok, not tested (the tested PC has 32 GB); the verdict stays tested", delegate
            {
                Facts f = TestedPc();
                f.RamGb = 64;
                Result r = JudgeAll(f);
                return r.Verdict == "tested" && Has(r, "ram", "ok", null) ? null : Said(r);
            });
            test("RX 6800 XT: should, the reported hang", delegate
            {
                Facts f = TestedPc();
                f.Gpu = TestCard("AMD Radeon RX 6800 XT", 0x1002, 0x73bf, 16368, 32, 64);
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                Result r = JudgeAll(f);
                return r.Verdict == "should" && Has(r, "gpu", "warn", "rdna2-hang") && r.Find("gpu").Reason == "rdna2-hang" ? null : Said(r);
            });
            test("RX 7900 XT 20 GB (the XTX's device id): should, not tested (rdna-untested)", delegate
            {
                Facts f = TestedPc();
                f.Gpu = TestCard("AMD Radeon RX 7900 XT", 0x1002, 0x744c, 20464, 32, 64);
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                Result r = JudgeAll(f);
                return HasRx7900Xt(f) && r.Verdict == "should" && Has(r, "gpu", "ok", "rdna-untested") && Has(r, "vram", "ok", null) &&
                       r.Untested.Contains("gpu") ? null : Said(r);
            });
            test("offer the XT switch for a second GPU and distinguish cards with the same device ID", delegate
            {
                Facts f = TestedPc();
                if (HasRx7900Xt(null) || HasRx7900Xt(f)) return "offered before the check or on the XTX";
                Card c = TestCard("Radeon", 0x1002, 0x744c, 20464, 32, 64);
                f.Adapters.Add(c);
                foreach (long mb in new long[] { 19968, 20464, 20480, 20992 })
                {
                    c.DedicatedMb = mb;
                    if (!HasRx7900Xt(f)) return "missed the second card";
                }
                foreach (long mb in new long[] { -1, 0, 16384, 19967, 20993, 24516 })
                {
                    c.DedicatedMb = mb;
                    if (HasRx7900Xt(f)) return "matched a different memory size";
                }
                c.DedicatedMb = 20480;
                c.Software = true;
                if (HasRx7900Xt(f)) return "matched a software adapter";
                c.Software = false; c.Vendor = 0x10de;
                if (HasRx7900Xt(f)) return "matched a different vendor";
                c.Vendor = 0x1002; c.Device = 0x7550;
                return HasRx7900Xt(f) ? "matched a different device" : null;
            });
            test("vcruntime140_1.dll missing: cant (vcrt-missing)", delegate
            {
                Facts f = TestedPc();
                f.VcrtMissing = new List<string> { "vcruntime140_1.dll" };
                Result r = JudgeAll(f);
                return r.Verdict == "cant" && Has(r, "vcrt", "fail", "vcrt-missing") ? null : Said(r);
            });
            test("ray tracing tier 1.0: should (no-rt11)", delegate
            {
                Facts f = TestedPc();
                f.Gpu.RtTier = 10;
                Result r = JudgeAll(f);
                return r.Verdict == "should" && Has(r, "gpu", "warn", "no-rt11") ? null : Said(r);
            });
            test("enhanced barriers: Windows' D3D12 saying none warns (larp's newer one decides); one that cannot say leaves a note, still tested", delegate
            {
                Facts f = TestedPc(), g = TestedPc();
                f.Gpu.Barriers = 0;
                g.Gpu.Barriers = -1;
                Result a = JudgeAll(f), b = JudgeAll(g);
                Row gb = b.Find("gpu");
                return a.Verdict == "should" && Has(a, "gpu", "warn", "no-barriers") &&
                       b.Verdict == "tested" && gb.Status == "tested" && gb.Reason == null && gb.Reasons.Contains("barriers-unknown") ? null : Said(a) + " / " + Said(b);
            });
            test("two cards: a note naming the other, the status as it was", delegate
            {
                Facts f = TestedPc();
                Card other = TestCard("AMD Radeon(TM) Graphics", 0x1002, 0x164e, 512, 32, 64);
                other.Index = 1;
                f.Adapters.Add(other);
                Result r = JudgeAll(f);
                Row gpu = r.Find("gpu");
                return r.Verdict == "tested" && gpu.Status == "tested" && gpu.Reasons.Contains("two-cards") &&
                       string.Join(",", ((List<string>)gpu.Numbers["others"]).ToArray()) == "AMD Radeon(TM) Graphics" ? null : Said(r);
            });
            test("Intel + NVIDIA laptop, the Intel chip adapter 0 and the RTX first by performance: the RTX is judged, as larp takes it", delegate
            {
                Facts f = IntelPc("13th Gen Intel(R) Core(TM) i7-13700H", 20);
                Card intel = TestCard("Intel(R) Iris(R) Xe Graphics", 0x8086, 0xa7a0, 128, 8, 16);
                intel.Index = 0; intel.Preference = 1; intel.MeshTier = 0;
                Card rtx = TestCard("NVIDIA GeForce RTX 4060 Laptop GPU", 0x10de, 0x28a0, 8188, 32, 32);
                rtx.Index = 1; rtx.Preference = 0;
                List<Card> all = new List<Card> { intel, rtx };
                f.Adapters.Clear(); f.Adapters.AddRange(all);
                f.Gpu = Pick(all);
                Result r = JudgeAll(f);
                Row gpu = r.Find("gpu");
                ThisPc pc = ThisPc.FromFacts(f);
                return f.Gpu == rtx && r.Verdict == "should" && Has(r, "gpu", "ok", "wave32") && !gpu.Reasons.Contains("no-mesh") &&
                       Equals(gpu.Numbers["name"], rtx.Name) && string.Join(",", ((List<string>)gpu.Numbers["others"]).ToArray()) == intel.Name &&
                       Has(r, "vram", "warn", "vram-low") && pc.Gpu == rtx.Name && pc.Vram == 8 &&
                       Equals(CardJson(rtx, false)["preference"], 0L) ? null : (f.Gpu != null ? f.Gpu.Name : "none") + ": " + Said(r);
            });
            test("no high-performance order (no IDXGIFactory6): the default adapter, adapter 0, as larp falls back to it", delegate
            {
                Facts f = IntelPc("13th Gen Intel(R) Core(TM) i7-13700H", 20);
                Card intel = TestCard("Intel(R) Iris(R) Xe Graphics", 0x8086, 0xa7a0, 128, 8, 16);
                intel.Index = 0; intel.MeshTier = 0;
                Card rtx = TestCard("NVIDIA GeForce RTX 4060 Laptop GPU", 0x10de, 0x28a0, 8188, 32, 32);
                rtx.Index = 1;
                List<Card> all = new List<Card> { intel, rtx };
                f.Adapters.Clear(); f.Adapters.AddRange(all);
                f.Gpu = Pick(all);
                Result r = JudgeAll(f);
                return f.Gpu == intel && r.Verdict == "cant" && Has(r, "gpu", "fail", "no-mesh") && CardJson(rtx, false)["preference"] == null
                    ? null : (f.Gpu != null ? f.Gpu.Name : "none") + ": " + Said(r);
            });
            test("the software adapter is passed over even first in the order; alone it is the default adapter and fails no-card", delegate
            {
                Card basic = new Card();
                basic.Index = 1; basic.Preference = 0; basic.Name = "Microsoft Basic Render Driver"; basic.Vendor = 0x1414; basic.Device = 0x8c;
                basic.Software = true; basic.Fl12 = true; basic.Barriers = 1;
                Card amd = TestCard("AMD Radeon RX 7900 XTX", 0x1002, 0x744c, 24560, 32, 64);
                amd.Index = 0; amd.Preference = 1;
                Card first = Pick(new List<Card> { amd, basic });
                basic.Index = 0;
                Facts f = TestedPc();
                f.Adapters.Clear();
                f.Gpu = Pick(new List<Card> { basic });
                Result r = JudgeAll(f);
                return first == amd && f.Gpu == basic && Has(r, "gpu", "fail", "no-card") && Pick(new List<Card>()) == null
                    ? null : (first != null ? first.Name : "none") + " / " + Said(r);
            });
            test("the fast card without enhanced barriers or a 12_0 device is passed over as larp passes it; barriers Windows cannot answer for count", delegate
            {
                Card igpu = TestCard("AMD Radeon(TM) 780M", 0x1002, 0x15bf, 512, 32, 64), dgpu = TestCard("AMD Radeon RX 7700S", 0x1002, 0x7480, 8176, 32, 64);
                igpu.Index = 0; igpu.Preference = 1; dgpu.Index = 1; dgpu.Preference = 0;
                List<Card> all = new List<Card> { igpu, dgpu };
                List<string> got = new List<string>();
                dgpu.Barriers = 0; got.Add(Pick(all) == igpu ? "ok" : "no barriers: took " + Pick(all).Name);
                dgpu.Barriers = -1; got.Add(Pick(all) == dgpu ? "ok" : "barriers unknown: took " + Pick(all).Name);
                dgpu.Barriers = 1; dgpu.Fl12 = false; got.Add(Pick(all) == igpu ? "ok" : "no 12_0: took " + Pick(all).Name);
                dgpu.Fl12 = true; dgpu.Barriers = 0; igpu.Barriers = 0; got.Add(Pick(all) == igpu ? "ok" : "none can: took " + Pick(all).Name);
                igpu.Barriers = 1; dgpu.Barriers = 1; got.Add(Pick(all) == dgpu ? "ok" : "both can: took " + Pick(all).Name);
                got.RemoveAll(delegate (string s) { return s == "ok"; });
                return got.Count == 0 ? null : string.Join("; ", got.ToArray());
            });
            test("Windows 10 1909 (18363), RTX 3060: its own D3D12 knows no mesh tier: should, mesh-unknown, not no-mesh", delegate
            {
                Facts f = TestedPc();
                f.Product = "Windows 10 Pro"; f.DisplayVersion = "1909"; f.Build = 18363;
                f.Gpu = TestCard("NVIDIA GeForce RTX 3060", 0x10de, 0x2504, 12288, 32, 32);
                f.Gpu.FeatureLevel = 0xc100; f.Gpu.ShaderModel = 0x64; f.Gpu.SmCapped = true; f.Gpu.MeshTier = -1; f.Gpu.Barriers = -1;
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                Result r = JudgeAll(f);
                Row gpu = r.Find("gpu");
                return r.Verdict == "should" && Has(r, "gpu", "ok", "wave32") && !gpu.Reasons.Contains("no-mesh") && gpu.Reasons.Contains("mesh-unknown") &&
                       gpu.Reasons.Contains("sm-unknown") && gpu.Reasons.Contains("barriers-unknown") && (bool)gpu.Numbers["oldWindows"] &&
                       Has(r, "os", "ok", "win10-untested") ? null : Said(r);
            });
            test("Windows 10 1903 (18362): os-old; 1909 (18363): win10-untested", delegate
            {
                Facts f = TestedPc(), g = TestedPc();
                f.Build = 18362; f.Product = "Windows 10 Pro"; f.DisplayVersion = "1903";
                g.Build = 18363; g.Product = "Windows 10 Pro"; g.DisplayVersion = "1909";
                Result a = JudgeAll(f), b = JudgeAll(g);
                return a.Verdict == "cant" && Has(a, "os", "fail", "os-old") && Has(b, "os", "ok", "win10-untested") ? null : Said(a) + " / " + Said(b);
            });
            test("Windows 10 22H2, RX 9070 XT: its own D3D12 stops at SM 6.5 (capped): should, sm-unknown, not no-sm66", delegate
            {
                Facts f = TestedPc();
                f.Product = "Windows 10 Pro"; f.DisplayVersion = "22H2"; f.Build = 19045;
                f.Gpu = TestCard("AMD Radeon RX 9070 XT", 0x1002, 0x7550, 16304, 32, 64);
                f.Gpu.ShaderModel = 0x65; f.Gpu.SmCapped = true; f.Gpu.Barriers = -1;
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                Result r = JudgeAll(f);
                Row gpu = r.Find("gpu");
                return r.Verdict == "should" && gpu.Status == "warn" && !gpu.Reasons.Contains("no-sm66") && gpu.Reasons.Contains("sm-unknown") &&
                       gpu.Reasons.Contains("barriers-unknown") && (bool)gpu.Numbers["shaderModelCapped"] ? null : Said(r);
            });
            test("Windows 10 22H2, RX 6600 XT: its own D3D12 takes the 6.6 preset and answers 6.5: should, sm-unknown, not no-sm66 (wizardslop #5)", delegate
            {
                Facts f = TestedPc();
                f.Product = "Windows 10 Pro"; f.DisplayVersion = "22H2"; f.Build = 19045;
                f.Gpu = TestCard("AMD Radeon RX 6600 XT", 0x1002, 0x73ff, 8176, 32, 64);
                f.Gpu.ShaderModel = 0x65; f.Gpu.SmCapped = false; f.Gpu.Barriers = -1;
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                Result r = JudgeAll(f);
                Row gpu = r.Find("gpu");
                return r.Verdict != "cant" && gpu.Status == "warn" && !gpu.Reasons.Contains("no-sm66") && gpu.Reasons.Contains("sm-unknown") &&
                       gpu.Reasons.Contains("rdna2-hang") && (bool)gpu.Numbers["shaderModelCapped"] ? null : Said(r);
            });
            test("Windows 11: an answer of 6.5 to the 6.6 preset is still a card without SM 6.6", delegate
            {
                Facts f = TestedPc();
                f.Gpu.ShaderModel = 0x65; f.Gpu.SmCapped = false;
                Result r = JudgeAll(f);
                return r.Verdict == "cant" && r.Find("gpu").Reason == "no-sm66" ? null : Said(r);
            });
            test("Windows 10, a card without mesh shaders: capped SM 6.5 still fails on the mesh tier, no sm-unknown note", delegate
            {
                Facts f = TestedPc();
                f.Product = "Windows 10 Pro"; f.DisplayVersion = "22H2"; f.Build = 19045;
                f.Gpu = TestCard("NVIDIA GeForce GTX 1080", 0x10de, 0x1b80, 8192, 32, 32);
                f.Gpu.ShaderModel = 0x65; f.Gpu.SmCapped = true; f.Gpu.MeshTier = 0; f.Gpu.Barriers = -1;
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                Result r = JudgeAll(f);
                Row gpu = r.Find("gpu");
                return r.Verdict == "cant" && gpu.Reason == "no-mesh" && !gpu.Reasons.Contains("no-sm66") && !gpu.Reasons.Contains("sm-unknown") ? null : Said(r);
            });
            test("card fails: no SM 6.6, tier 2, no mesh, no wave ops, no barriers; on old Windows marked, its SM not read", delegate
            {
                Facts f = TestedPc();
                f.Gpu = TestCard("Old card", 0x10de, 0x1b80, 8192, 32, 32);
                f.Gpu.ShaderModel = 0x65; f.Gpu.BindingTier = 2; f.Gpu.MeshTier = 0; f.Gpu.WaveOps = 0; f.Gpu.Barriers = 0;
                f.Adapters.Clear(); f.Adapters.Add(f.Gpu);
                Result r = JudgeAll(f);
                Row gpu = r.Find("gpu");
                bool eleven = r.Verdict == "cant" && gpu.Reason == "no-sm66" &&
                              string.Join(",", gpu.Reasons.ToArray()) == "no-sm66,no-tier3,no-mesh,no-waveops,no-barriers" && !(bool)gpu.Numbers["oldWindows"];
                // (Windows 10 1909: its own D3D12 can't read past 6.5, so the shader model is no reason there; the rest are)
                f.Build = 18363;
                Result o = JudgeAll(f);
                Row old = o.Find("gpu");
                bool ten = o.Verdict == "cant" && old.Reason == "no-tier3" &&
                           string.Join(",", old.Reasons.ToArray()) == "no-tier3,no-mesh,no-waveops,no-barriers" && (bool)old.Numbers["oldWindows"];
                return eleven && ten ? null : Said(r) + " / " + Said(o);
            });
            test("software adapter only: no-card, card memory unknown", delegate
            {
                Facts f = TestedPc();
                Card basic = new Card();
                basic.Index = 0; basic.Name = "Microsoft Basic Render Driver"; basic.Vendor = 0x1414; basic.Device = 0x8c; basic.Software = true;
                f.Gpu = basic; f.Adapters.Clear();
                Result a = JudgeAll(f);
                return Has(a, "gpu", "fail", "no-card") && a.Find("vram").Status == "unknown" ? null : Said(a);
            });
            test("a small fixed page file, Smart App Control on, a copy of another build", delegate
            {
                Facts f = TestedPc();
                f.CommitGb = 40; f.PageFileManaged = 0; f.Sac = 1;
                f.GameSet = true; f.GameFound = 1; f.GameCode = "differs";
                Result r = JudgeAll(f);
                return Ids(r) == "gpu cpu vram ram os vcrt disk files commit sac game" && Has(r, "commit", "warn", "pagefile-small") &&
                       Has(r, "sac", "warn", "sac-on") && Has(r, "game", "fail", "game-version") && r.Verdict == "cant" ? null : Said(r);
            });
            test("free space: under 12 GB before the first start fails, after it warns; under 40 GB warns", delegate
            {
                Facts f = TestedPc(), g = TestedPc(), h = TestedPc();
                f.CacheKept = 0; f.CacheFreeGb = 10;
                g.CacheKept = 1; g.CacheFreeGb = 10;
                h.CacheKept = 0; h.CacheFreeGb = 35;
                Result a = JudgeAll(f), b = JudgeAll(g), c = JudgeAll(h);
                return Has(a, "disk", "fail", "disk-full") && Has(b, "disk", "warn", "disk-low") && Has(c, "disk", "warn", "disk-low") &&
                       Equals(c.Find("disk").Numbers["freeGb"], 35.0) ? null : Said(a) + " / " + Said(b) + " / " + Said(c);
            });
            test("larp.exe missing, or files beside it: cant (larp-missing, files-missing)", delegate
            {
                Result a = Judge(TestedPc(), false, null), b = Judge(TestedPc(), true, new List<string> { @"D3D12\D3D12Core.dll" });
                return a.Verdict == "cant" && Has(a, "files", "fail", "larp-missing") && b.Verdict == "cant" && Has(b, "files", "fail", "files-missing") &&
                       ((List<string>)b.Find("files").Numbers["missing"]).Count == 1 ? null : Said(a) + " / " + Said(b);
            });
            test("the CPUID stub is 28 bytes, mov r9, rbx to ret", delegate
            {
                return CpuidCode.Length == 28 && CpuidCode[0] == 0x49 && CpuidCode[7] == 0x0F && CpuidCode[8] == 0xA2 && CpuidCode[27] == 0xC3
                    ? null : CpuidCode.Length + " bytes";
            });
            test("CPUID values decode into names", delegate
            {
                List<string> present = new List<string>(), missing = new List<string>();
                DecodeV3(ZenLeaf1Ecx, ZenLeaf7Ebx, ZenExt1Ecx, present, missing);
                List<string> p2 = new List<string>(), m2 = new List<string>();
                DecodeV3(ZenLeaf1Ecx & ~(1u << 22), 0, 0, p2, m2);     // no MOVBE, nothing of leaf 7 or 0x80000001
                int family, model, stepping;
                Signature(ZenLeaf1Eax, out family, out model, out stepping);
                string vendor = Vendor(0x68747541, 0x69746E65, 0x444D4163);   // "Auth" "enti" "cAMD"
                return present.Count == 13 && missing.Count == 0 && string.Join(",", m2.ToArray()) == "AVX2,BMI1,BMI2,LZCNT,MOVBE" &&
                       family == 25 && model == 0x61 && stepping == 2 && vendor == "AuthenticAMD"
                    ? null : string.Join(",", missing.ToArray()) + " / " + string.Join(",", m2.ToArray()) + " / " + family + " " + model + " " + stepping + " " + vendor;
            });
            test("page file entries: system-managed or set", delegate
            {
                return PageFileManaged(new string[] { @"D:\pagefile.sys 0 0", @"C:\pagefile.sys 49152 49152" }) &&
                       PageFileManaged(new string[] { @"?:\pagefile.sys" }) && !PageFileManaged(new string[] { @"C:\pagefile.sys 16384 16384" }) &&
                       !PageFileManaged(new string[0]) ? null : "an entry read wrong";
            });
            test("memory: the fitted amount over what Windows sees", delegate
            {
                // 32 GB fitted, 2 GB of it the processor's graphics (Windows: 30); 16 fitted, 16 seen; a firmware table
                // that says less, or far more, than Windows sees; no count from Windows
                double a = InstalledGb(32UL * 1048576, 30), b = InstalledGb(16UL * 1048576, 16), c = InstalledGb(8UL * 1048576, 16),
                       d = InstalledGb(64UL * 1048576, 16), e = InstalledGb(24UL * 1048576, -1);
                return a == 32 && b == 16 && c == 16 && d == 16 && e == 24 ? null : a + " " + b + " " + c + " " + d + " " + e;
            });
            test("an RVA maps to the file as larp maps it", delegate
            {
                uint[][] sections = { new uint[] { 0x1000, 0x2000, 0x400, 0x1800 }, new uint[] { 0x3000, 0, 0x1c00, 0x200 } };
                long a = RvaToOffset(sections, 0x1010), b = RvaToOffset(sections, 0x2900), c = RvaToOffset(sections, 0x3100), d = RvaToOffset(sections, 0x500);
                return a == 0x410 && b == -1 && c == 0x1d00 && d == -1 ? null : a + " " + b + " " + c + " " + d;
            });
            test("the JSON for the page, indented, reads back", delegate
            {
                Facts f = TestedPc();
                Dictionary<string, object> d = ToJson(f, JudgeAll(f));
                string text = Indent(Json.Write(d));
                Dictionary<string, object> back = Json.Read(text);
                object rows;
                return back.Count == d.Count && Equals(back["verdict"], "tested") && back.TryGetValue("rows", out rows) && ((System.Collections.ICollection)rows).Count == 8 &&
                       text.Contains("\n  \"verdict\": \"tested\"") ? null : text.Substring(0, Math.Min(200, text.Length));
            });

            total = count;
            return passed;
        }
    }
}
