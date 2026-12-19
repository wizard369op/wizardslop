// LARPSLOP launcher: the caches measured, and moved to another folder (another drive) safely.
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
//
// larp keeps four folders in its cache folder (LARP_CACHE_DIR): pipelines, shaders, dstorage (the stream cache) and
// images (the game's program, patched, one file per game build: larp-image-<hash>.dll, in images\plain-saves for the
// plain saves the launcher asks for). Only those are measured and moved, and of images only larp's own files;
// anything else in the cache folder (a player's own files, when the folder is one of theirs) is never read, copied or
// deleted.
//
// A move: Plan (the target is empty or not there yet, not inside or around the source, not inside larp's source tree,
// not in Windows, Program Files or around the user's own folder,
// no links in the source, room on the target's drive), then Run: every file copied to the target (flushed to the disk),
// the copy checked against the list of files taken before (and the source checked unchanged), then `commit` (the
// launcher's settings saved with the new folder), and only then the source's files deleted, by that list. A failure
// before the commit, or a commit that fails, deletes what was made in the target (only that) and leaves the source as
// it was. Links (junctions, symbolic links) are never followed: a source holding one is not moved. A target holding
// only what a move ended halfway left there (its Marker and the parts) is taken: that copy is deleted first.
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

namespace LarpSlop
{
    static class CacheMove
    {
        // the folders larp makes in its cache folder (crates\larp-core\src\config.rs, cache_subdir; apps\larp\src\run.rs:
        // images)
        public static readonly string[] Parts = { "pipelines", "shaders", "dstorage", "images" };
        // a file left in a target while a copy is on: a move ended halfway (the PC turned off) says so
        public const string Marker = "LARPSLOP-move-unfinished.txt";
        const string MarkerText = "LARPSLOP did not finish copying its caches here.";
        // room kept free on the target's drive beyond the copy
        public const long Headroom = 256L << 20;

        // larp's own in a cache folder (`rel` relative to it, a part first): all of pipelines, shaders and dstorage; of
        // images only the program images larp writes (larp-image-<hash>.dll, and its .tmp while it writes one), in images
        // or images\plain-saves. A folder of the player's own called images is never measured, moved or deleted.
        static bool Ours(string rel, bool dir)
        {
            string[] p = rel.Split('\\');
            if (!p[0].Equals("images", StringComparison.OrdinalIgnoreCase)) return true;
            if (p.Length == 1) return dir;
            bool plain = p[1].Equals("plain-saves", StringComparison.OrdinalIgnoreCase);
            if (dir) return p.Length == 2 && plain;
            return (p.Length == 2 || (p.Length == 3 && plain)) && p[p.Length - 1].StartsWith("larp-image-", StringComparison.OrdinalIgnoreCase);
        }

        // ---------------------------------------------------------------- measuring

        public class Usage
        {
            public Dictionary<string, long> Bytes = new Dictionary<string, long>();
            public long Total, Files;
            public int Links;              // links met and not followed
            public string Error;           // the first folder or file that could not be read (null: none)
        }

        // The size of each part of the cache folder `dir` (0 for one not there), without following links.
        public static Usage Measure(string dir) { return Measure(dir, null); }

        // The same, with the pipelines measured in `pipelines` when larp keeps them elsewhere (PipelinesAt).
        public static Usage Measure(string dir, string pipelines)
        {
            Usage u = new Usage();
            foreach (string part in Parts)
            {
                Walk w = new Walk();
                w.Run(part == "pipelines" && !string.IsNullOrEmpty(pipelines) ? pipelines : Path.Combine(dir, part), part);
                u.Bytes[part] = w.Bytes;
                u.Total += w.Bytes;
                u.Files += w.Files.Count;
                u.Links += w.Links.Count;
                if (u.Error == null) u.Error = w.Error;
            }
            return u;
        }

        // The folder larp keeps its compiled pipelines in (apps\larp\src\run.rs, pipelines_dir; crates\larp-core\src\
        // config.rs, pipelines_override): `env`, LARP_PIPELINE_CACHE_DIR from the Extra switches, when not empty; else
        // `setting`, pipeline_cache_dir in the game's settings.ini, trimmed and unquoted, unless empty or `default`;
        // else <cache>\pipelines. A relative folder is taken from `root`, larp.exe's working folder. (larp uses
        // <cache>\pipelines when the folder asked for can't be made; that is not foreseen here.)
        public static string PipelinesAt(string cache, string env, string setting, string root)
        {
            string own = Path.Combine(cache, "pipelines"), dir = null;
            if (!string.IsNullOrEmpty(env)) dir = env;
            else if (setting != null)
            {
                string s = setting.Trim().Trim('"').Trim();
                if (s.Length > 0 && !s.Equals("default", StringComparison.OrdinalIgnoreCase)) dir = s;
            }
            if (dir == null) return own;
            try { return Trim(Path.GetFullPath(string.IsNullOrEmpty(root) ? dir : Path.Combine(root, dir))); }
            catch (Exception) { return own; }
        }

        // A folder's files and folders, relative to it; links and unreadable entries noted, never followed; what is not
        // larp's (Ours) passed over.
        class Walk
        {
            public List<Entry> Files = new List<Entry>();
            public List<string> Dirs = new List<string>();
            public List<string> Links = new List<string>();
            public long Bytes;
            public int Others;             // entries passed over as not larp's
            public string Error;

            public void Run(string root, string prefix)
            {
                DirectoryInfo d = new DirectoryInfo(root);
                try
                {
                    if (!d.Exists) return;
                    if ((d.Attributes & FileAttributes.ReparsePoint) != 0) { Links.Add(prefix.Length > 0 ? prefix : root); return; }
                }
                catch (Exception e) { if (Error == null) Error = root + ": " + e.Message; return; }
                Dirs.Add(prefix);
                Into(d, prefix);
            }

            void Into(DirectoryInfo d, string rel)
            {
                FileSystemInfo[] all;
                try { all = d.GetFileSystemInfos(); }
                catch (Exception e) { if (Error == null) Error = d.FullName + ": " + e.Message; return; }
                foreach (FileSystemInfo f in all)
                {
                    string r = rel.Length > 0 ? rel + "\\" + f.Name : f.Name;
                    try
                    {
                        if (!Ours(r, (f.Attributes & FileAttributes.Directory) != 0)) { Others++; continue; }
                        if ((f.Attributes & FileAttributes.ReparsePoint) != 0) { Links.Add(r); continue; }
                        if ((f.Attributes & FileAttributes.Directory) != 0) { Dirs.Add(r); Into((DirectoryInfo)f, r); continue; }
                        FileInfo fi = (FileInfo)f;
                        Files.Add(new Entry { Rel = r, Length = fi.Length, Written = fi.LastWriteTimeUtc });
                        Bytes += fi.Length;
                    }
                    catch (Exception e) { if (Error == null) Error = f.FullName + ": " + e.Message; }
                }
            }
        }

        public class Entry
        {
            public string Rel;            // relative to the cache folder: pipelines\ab\cd.bin
            public long Length;
            public DateTime Written;
            public string Hash;
        }

        // ---------------------------------------------------------------- the drive

        // Free bytes for this user and the size of the volume that holds `path` (or its nearest folder that exists);
        // -1 when it cannot be told. (A folder mounted from another volume counts as that volume.)
        public static void Space(string path, out long free, out long size)
        {
            free = size = -1;
            try
            {
                string at = Existing(path);
                if (at == null) return;
                ulong avail, total, all;
                if (!GetDiskFreeSpaceEx(at.EndsWith("\\") ? at : at + "\\", out avail, out total, out all)) return;
                free = (long)avail;
                size = (long)total;
            }
            catch (Exception) { }
        }

        // The same, and the volume's cluster: the least room a file takes there (4 KB on most NTFS drives, 128 KB on a
        // large exFAT one); -1 when it cannot be told.
        public static void Space(string path, out long free, out long size, out long cluster)
        {
            Space(path, out free, out size);
            cluster = -1;
            if (free < 0) return;
            try
            {
                string at = Existing(path);
                if (at == null) return;
                StringBuilder volume = new StringBuilder(1024);
                if (!GetVolumePathName(at.EndsWith("\\") ? at : at + "\\", volume, (uint)volume.Capacity)) return;
                string root = volume.ToString();
                uint perCluster, perSector, freeClusters, clusters;
                if (!GetDiskFreeSpace(root.EndsWith("\\") ? root : root + "\\", out perCluster, out perSector, out freeClusters, out clusters)) return;
                cluster = (long)perCluster * perSector;
            }
            catch (Exception) { }
        }

        static string Existing(string path)
        {
            string at = Path.GetFullPath(path);
            while (!string.IsNullOrEmpty(at) && !Directory.Exists(at))
            {
                string up = Path.GetDirectoryName(at);
                if (up == null || up == at) return null;
                at = up;
            }
            return string.IsNullOrEmpty(at) ? null : at;
        }

        // A path with every link above it resolved (the final path of its nearest folder that exists, the rest
        // appended), so nesting is judged on where the files really are. Falls back to the full path.
        public static string Real(string path)
        {
            string full = Trim(Path.GetFullPath(path));
            string at = Existing(full);
            if (at == null) return full;
            string real = Final(at);
            if (real == null) return full;
            string rest = full.Length > at.TrimEnd('\\').Length ? full.Substring(at.TrimEnd('\\').Length) : "";
            return Trim(real.TrimEnd('\\') + rest);
        }

        static string Final(string dir)
        {
            using (SafeFileHandle h = CreateFile(dir, 0, 7, IntPtr.Zero, 3, 0x02000000, IntPtr.Zero))
            {
                if (h.IsInvalid) return null;
                StringBuilder b = new StringBuilder(1024);
                uint n = GetFinalPathNameByHandle(h, b, (uint)b.Capacity, 0);
                if (n == 0 || n >= b.Capacity) return null;
                string p = b.ToString();
                if (p.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase)) return @"\\" + p.Substring(8);
                if (p.StartsWith(@"\\?\", StringComparison.Ordinal)) return p.Substring(4);
                return p;
            }
        }

        // A full path without its trailing separator, except a drive's root (C:\).
        static string Trim(string full)
        {
            string t = full.TrimEnd('\\');
            return t.Length == 2 && t[1] == ':' ? t + "\\" : t;
        }

        // `inner` is `outer` or inside it (both full paths, no trailing separator).
        public static bool Within(string inner, string outer)
        {
            inner = inner.TrimEnd('\\'); outer = outer.TrimEnd('\\');
            return string.Equals(inner, outer, StringComparison.OrdinalIgnoreCase) ||
                   inner.StartsWith(outer + "\\", StringComparison.OrdinalIgnoreCase);
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern bool GetDiskFreeSpaceEx(string dir, out ulong freeForUser, out ulong total, out ulong totalFree);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern bool GetDiskFreeSpace(string root, out uint sectorsPerCluster, out uint bytesPerSector, out uint freeClusters, out uint clusters);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern bool GetVolumePathName(string path, StringBuilder volume, uint length);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern SafeFileHandle CreateFile(string name, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern uint GetFinalPathNameByHandle(SafeFileHandle h, StringBuilder path, uint length, uint flags);

        // ---------------------------------------------------------------- the plan

        public class Plan
        {
            public string From, To;                    // full paths as the player knows them
            public List<Entry> Files = new List<Entry>();
            public List<string> Dirs = new List<string>();   // relative, parents first (the parts themselves among them)
            public long Bytes, Need, Free, DriveSize;
            public long Cluster;                       // the target drive's cluster each file was rounded up to
            public bool ToExisted;                     // the target folder was there (empty) before
            public bool Unfinished;                    // it held only what a move ended halfway left (deleted first)
            public long UnfinishedBytes;               // that copy's size, room given back when it goes
            public string Refused;                     // why not, in the player's words (null: it can go)
        }

        // What a move from `from` to `to` copies, or why it cannot. `avoid`: folders the target may not be in (the
        // launcher's profile, the game's folder). `space`: the free bytes, size and cluster for a path (Space; the
        // tests give their own). Reads only.
        public static Plan Make(string from, string to, string[] avoid, SpaceOf space)
        {
            Plan p = new Plan();
            try
            {
                p.From = Trim(Path.GetFullPath(from));
                p.To = Trim(Path.GetFullPath(to));
            }
            catch (Exception) { p.Refused = "That folder can’t be used."; return p; }
            if (p.To.Length <= 3 || string.Equals(p.To, Trim(Path.GetPathRoot(p.To)), StringComparison.OrdinalIgnoreCase)) { p.Refused = "Choose a folder, not the whole drive. Make a new folder for the caches."; return p; }
            string rf = Real(p.From), rt = Real(p.To);
            if (SystemFolder(rt)) { p.Refused = "That is a Windows or Program Files folder, or your user folder. Make a new folder for the caches."; return p; }
            if (Within(rt, rf)) { p.Refused = "The new folder is the cache folder or inside it. Choose a folder outside it."; return p; }
            if (Within(rf, rt)) { p.Refused = "The cache folder is inside the new folder. Choose an empty folder elsewhere."; return p; }
            if (avoid != null)
                foreach (string a in avoid)
                {
                    if (string.IsNullOrEmpty(a)) continue;
                    string ra;
                    try { ra = Real(a); } catch (Exception) { continue; }
                    if (Within(rt, ra) || Within(ra, rt)) { p.Refused = "That folder is LARPSLOP’s or the game’s own. Choose another."; return p; }
                }
            string tree = Places.LarpTree(p.To);
            if (tree != null) { p.Refused = "Caches can’t go inside a LARPSLOP source folder (" + Places.Short(tree) + "). Choose a folder outside it."; return p; }
            try
            {
                if (File.Exists(p.To)) { p.Refused = "That is a file, not a folder."; return p; }
                p.ToExisted = Directory.Exists(p.To);
                if (p.ToExisted)
                {
                    if ((new DirectoryInfo(p.To).Attributes & FileAttributes.ReparsePoint) != 0) { p.Refused = "That folder is a link to another one. Choose a real folder."; return p; }
                    if (!Readable(p.To)) { p.Refused = "That folder isn’t empty. Choose an empty folder, or make a new one."; return p; }
                    if (Places.HasAny(p.To))
                    {
                        long left;
                        if (!Leftover(p.To, out left)) { p.Refused = "That folder isn’t empty. Choose an empty folder, or make a new one."; return p; }
                        p.Unfinished = true;
                        p.UnfinishedBytes = left;
                    }
                }
            }
            catch (Exception e) { p.Refused = "That folder can’t be read: " + e.Message; return p; }
            foreach (string part in Parts)
            {
                Walk w = new Walk();
                w.Run(Path.Combine(p.From, part), part);
                if (w.Error != null) { p.Refused = "Part of the caches can’t be read, so they weren’t moved (" + Places.Short(w.Error) + ")."; return p; }
                if (w.Links.Count > 0) { p.Refused = "The caches hold a link to another folder (" + w.Links[0] + "), so they weren’t moved. Use Change folder instead."; return p; }
                p.Dirs.AddRange(w.Dirs);
                p.Files.AddRange(w.Files);
                p.Bytes += w.Bytes;
            }
            if (p.Files.Count == 0) { p.Refused = "The caches are empty: there is nothing to move. Use Change folder instead."; return p; }
            long free, size, cluster;
            space(p.To, out free, out size, out cluster);
            p.Free = free; p.DriveSize = size;
            // (each file takes whole clusters on the target: a large exFAT drive's 128 KB make many small pipelines far
            // bigger there; 4 KB, NTFS's usual, when the drive doesn't say)
            p.Cluster = cluster >= 512 && cluster <= (64L << 20) ? cluster : 4096;
            foreach (Entry f in p.Files) p.Need += (f.Length + p.Cluster - 1) / p.Cluster * p.Cluster;
            p.Need += Headroom;
            if (free < 0) { p.Refused = "The free space on that drive can’t be read. Choose a folder on a local drive."; return p; }
            if (free + p.UnfinishedBytes < p.Need) { p.Refused = "Not enough free space there: the caches need " + Gb(p.Need) + ", the drive has " + Gb(free) + " free."; return p; }
            return p;
        }

        public delegate void SpaceOf(string path, out long free, out long size, out long cluster);

        // `real` (a path as its links lead, Real) is in Windows or Program Files, or is the user's own folder or one that
        // holds it (C:\Users): no place for the caches. Change folder refuses the same (Launcher.cs CacheFolderProblem).
        public static bool SystemFolder(string real)
        {
            foreach (string s in new string[] { Environment.GetFolderPath(Environment.SpecialFolder.Windows), Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                                                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), Environment.GetEnvironmentVariable("ProgramW6432") })
            {
                if (string.IsNullOrEmpty(s)) continue;
                try { if (Within(real, Real(s))) return true; } catch (Exception) { }
            }
            string profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            try { return !string.IsNullOrEmpty(profile) && Within(Real(profile), real); } catch (Exception) { return false; }
        }

        // `dir` holds only what a move ended halfway left: the Marker (its own words) and parts of a copy, all larp's,
        // no link. `bytes`: that copy's size. Reads only.
        static bool Leftover(string dir, out long bytes)
        {
            bytes = 0;
            try
            {
                FileInfo m = new FileInfo(Path.Combine(dir, Marker));
                if (!m.Exists || (m.Attributes & FileAttributes.ReparsePoint) != 0 || m.Length > 4096) return false;
                if (!File.ReadAllText(m.FullName, Encoding.UTF8).StartsWith(MarkerText, StringComparison.Ordinal)) return false;
                foreach (FileSystemInfo f in new DirectoryInfo(dir).GetFileSystemInfos())
                {
                    if (f.Name.Equals(Marker, StringComparison.OrdinalIgnoreCase)) continue;
                    if ((f.Attributes & FileAttributes.Directory) == 0 || Array.FindIndex(Parts, delegate (string part) { return part.Equals(f.Name, StringComparison.OrdinalIgnoreCase); }) < 0)
                        return false;
                    Walk w = new Walk();
                    w.Run(f.FullName, f.Name);
                    if (w.Error != null || w.Links.Count > 0 || w.Others > 0) return false;
                    bytes += w.Bytes;
                }
                return true;
            }
            catch (Exception) { return false; }
        }

        // What Leftover found deleted: the parts' files, then their folders (deepest first), the Marker last, so a stop
        // part-way still leaves it marked. True when all of it went.
        static bool DropLeftover(string dir)
        {
            long bytes;
            if (!Leftover(dir, out bytes)) return false;
            bool all = true;
            foreach (string part in Parts)
            {
                Walk w = new Walk();
                w.Run(Path.Combine(dir, part), part);
                foreach (Entry f in w.Files) all &= Gone(Path.Combine(dir, f.Rel));
                List<string> deep = new List<string>(w.Dirs);
                deep.Sort(delegate (string a, string b) { return b.Length.CompareTo(a.Length); });
                foreach (string d in deep) all &= Emptied(Path.Combine(dir, d));
            }
            return all && Gone(Path.Combine(dir, Marker));
        }

        // larp's caches in the folder `dir` deleted (the old cache folder after Change folder or Use default): only what
        // Ours names, never through a link, never a file of the player's own. True when all of larp's went (a link or
        // an unreadable folder in a part: false, and left as it is).
        public static bool DropCaches(string dir)
        {
            bool all = true;
            foreach (string part in Parts)
            {
                Walk w = new Walk();
                w.Run(Path.Combine(dir, part), part);
                if (w.Error != null || w.Links.Count > 0) all = false;
                foreach (Entry f in w.Files) all &= Gone(Path.Combine(dir, f.Rel));
                List<string> deep = new List<string>(w.Dirs);
                deep.Sort(delegate (string a, string b) { return b.Length.CompareTo(a.Length); });
                foreach (string d in deep) all &= Emptied(Path.Combine(dir, d)) || NoneOurs(dir, d);
            }
            return all;
        }

        // An empty folder can be listed (a folder that can't be listed is not taken as empty).
        static bool Readable(string dir)
        {
            try { Directory.EnumerateFileSystemEntries(dir).GetEnumerator().Dispose(); return true; } catch (Exception) { return false; }
        }

        static string Gb(long b) { return (b / 1073741824.0).ToString("0.0", System.Globalization.CultureInfo.InvariantCulture) + " GB"; }

        // ---------------------------------------------------------------- the move

        // Run's Error when `stop` ended it (a Cancel): the launcher tells it apart from a failure by these words.
        public const string StoppedWords = "The move was stopped. Nothing was moved; the caches are where they were.";

        public class Outcome
        {
            public bool Ok;
            public string Error;           // what failed, in the player's words (Ok false)
            public string Detail;          // the exception's text, for the log
            public string Left;            // Ok: the old copy could not all be deleted (its folder)
            public bool Undone = true;     // not Ok: what was made in the target was all deleted again
        }

        // progress(done bytes, of bytes, step): step is "copying", "checking", "saving" or "removing".
        // commit: makes the target the cache folder (the launcher's settings saved); null when done, else why not.
        public static Outcome Run(Plan p, Action<long, long, string> progress, Func<string> commit) { return Run(p, progress, commit, null); }

        // The same, stopped (and undone) when `stop` says so while the copy and its check are on: a Cancel. Once the
        // commit is asked for, the move goes on to its end.
        public static Outcome Run(Plan p, Action<long, long, string> progress, Func<string> commit, Func<bool> stop)
        {
            Outcome o = new Outcome();
            List<string> made = new List<string>();        // folders this move made in the target (relative), parents first
            List<string> copied = new List<string>();      // files this move wrote there (relative)
            List<string> above = new List<string>();      // the target and the folders above it this move made (deepest first)
            bool marker = false;
            const string stopped = StoppedWords;
            try
            {
                progress(0, p.Bytes, "copying");
                if (!Directory.Exists(p.To))
                {
                    for (string at = p.To; at != null && !Directory.Exists(at); at = Path.GetDirectoryName(at)) above.Add(at);
                    Directory.CreateDirectory(p.To);
                }
                else
                {
                    // (an earlier move's unfinished copy, found by the plan: deleted first, and only that)
                    if (p.Unfinished && Places.HasAny(p.To) && !DropLeftover(p.To))
                        throw new MoveFailed("Part of an unfinished copy in the new folder could not be deleted. Nothing was moved.", null);
                    if (Places.HasAny(p.To)) throw new MoveFailed("The new folder isn’t empty any more. Nothing was moved.", null);
                }
                using (var file = new FileStream(Path.Combine(p.To, Marker), FileMode.CreateNew, FileAccess.Write, FileShare.None))
                using (var writer = new StreamWriter(file, new UTF8Encoding(false)))
                {
                    marker = true;
                    writer.WriteLine(MarkerText + " The original folder is still in use.");
                }
                foreach (string d in p.Dirs)
                {
                    string at = Path.Combine(p.To, d);
                    if (Directory.Exists(at)) throw new MoveFailed("The new folder changed while the caches were copied. Nothing was moved.", null);
                    Directory.CreateDirectory(at);
                    made.Add(d);
                }
                long done = 0, told = 0;
                byte[] buffer = new byte[1 << 20];
                foreach (Entry f in p.Files)
                {
                    if (stop != null && stop()) throw new MoveFailed(stopped, null);
                    string src = Path.Combine(p.From, f.Rel), dst = Path.Combine(p.To, f.Rel);
                    long n = 0;
                    using (FileStream i = new FileStream(src, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 16, FileOptions.SequentialScan))
                    using (FileStream w = new FileStream(dst, FileMode.CreateNew, FileAccess.Write, FileShare.None, 1 << 16))
                    using (SHA256 hash = SHA256.Create())
                    {
                        copied.Add(f.Rel);         // (made by this move: CreateNew never opens a file that was there)
                        int got;
                        while ((got = i.Read(buffer, 0, buffer.Length)) > 0)
                        {
                            if (stop != null && stop()) throw new MoveFailed(stopped, null);
                            w.Write(buffer, 0, got);
                            hash.TransformBlock(buffer, 0, got, null, 0);
                            n += got;
                            if (done + n - told >= (64L << 20)) { told = done + n; progress(told, p.Bytes, "copying"); }
                        }
                        hash.TransformFinalBlock(buffer, 0, 0);
                        f.Hash = Convert.ToBase64String(hash.Hash);
                        w.Flush(true);             // (on the disk before the old copy can go)
                    }
                    File.SetLastWriteTimeUtc(dst, f.Written);
                    if (n != f.Length) throw new MoveFailed("A cache file changed while it was copied (" + f.Rel + "). Is the game running? Nothing was moved.", null);
                    done += n;
                }
                progress(p.Bytes, p.Bytes, "checking");
                string wrong = Check(p.To, p.Files, false) ?? Check(p.From, p.Files, true);
                if (wrong != null) throw new MoveFailed(wrong, null);
                if (stop != null && stop()) throw new MoveFailed(stopped, null);
                File.Delete(Path.Combine(p.To, Marker));
                marker = false;
                progress(p.Bytes, p.Bytes, "saving");
                string no;
                try { no = commit(); }
                catch (Exception e) { no = "The new cache folder couldn’t be saved in the settings: " + e.Message; }
                if (no != null) throw new MoveFailed(no, null);
            }
            catch (Exception e)
            {
                MoveFailed mf = e as MoveFailed;
                o.Error = mf != null ? mf.Message : Words(e);
                o.Detail = e.ToString();
                o.Undone = Undo(p.To, copied, made, marker, above);
                return o;
            }
            o.Ok = true;
            progress(p.Bytes, p.Bytes, "removing");
            o.Left = DropFiles(p.From, p.Files, p.Dirs) ? null : p.From;
            return o;
        }

        class MoveFailed : Exception { public MoveFailed(string m, Exception inner) : base(m, inner) { } }

        static string Words(Exception e)
        {
            int hr = Marshal.GetHRForException(e) & 0xFFFF;
            if (hr == 112 || hr == 39) return "The new drive ran out of space. Nothing was moved; the caches are where they were.";
            if (e is UnauthorizedAccessException) return "LARPSLOP isn’t allowed to write there. Nothing was moved; the caches are where they were.";
            if (hr == 32 || hr == 33) return "A cache file is in use. Is the game running? Nothing was moved.";
            return "The caches couldn’t be copied: " + e.Message + " Nothing was moved; the caches are where they were.";
        }

        // Every file of the list is in `root` with its length (and, for the source, its time: unchanged since the
        // list was taken), and nothing else is in the parts there. Null when so, else what differs.
        static string Check(string root, List<Entry> files, bool source)
        {
            Dictionary<string, Entry> want = new Dictionary<string, Entry>(StringComparer.OrdinalIgnoreCase);
            foreach (Entry f in files) want[f.Rel] = f;
            int seen = 0;
            foreach (string part in Parts)
            {
                Walk w = new Walk();
                w.Run(Path.Combine(root, part), part);
                if (w.Error != null) return "The " + (source ? "caches" : "copy") + " couldn’t be read back to check it. Nothing was moved.";
                if (w.Links.Count > 0) return "A link appeared in the " + (source ? "caches" : "copy") + ". Nothing was moved.";
                foreach (Entry f in w.Files)
                {
                    Entry e;
                    if (!want.TryGetValue(f.Rel, out e))
                        return source ? "The caches changed while they were copied. Is the game running? Nothing was moved."
                                      : "The copy holds a file it shouldn’t (" + f.Rel + "). Nothing was moved.";
                    if (e.Length != f.Length || (source && e.Written != f.Written))
                        return source ? "The caches changed while they were copied. Is the game running? Nothing was moved."
                                      : "A copied file has the wrong size (" + f.Rel + "). Nothing was moved.";
                    if (!source)
                    {
                        using (SHA256 hash = SHA256.Create())
                        using (FileStream copy = File.OpenRead(Path.Combine(root, f.Rel)))
                            if (Convert.ToBase64String(hash.ComputeHash(copy)) != e.Hash)
                                return "A copied file didn’t match the original (" + f.Rel + "). Nothing was moved.";
                    }
                    seen++;
                }
            }
            if (seen != files.Count) return source ? "The caches changed while they were copied. Is the game running? Nothing was moved."
                                                   : "Files are missing from the copy. Nothing was moved.";
            return null;
        }

        // What this move made in the target deleted again: its files, its folders (only when empty), the marker, the
        // target folder and those above it when this move made them and they are empty. True when all of it went.
        static bool Undo(string to, List<string> copied, List<string> made, bool marker, List<string> above)
        {
            bool all = true;
            foreach (string f in copied) all &= Gone(Path.Combine(to, f));
            for (int i = made.Count - 1; i >= 0; i--) all &= Emptied(Path.Combine(to, made[i]));
            if (marker) all &= Gone(Path.Combine(to, Marker));
            foreach (string d in above) all &= Emptied(d);
            return all;
        }

        // The listed files deleted from `root` when they are still as listed, then the listed folders that are empty
        // (deepest first). Anything not on the list stays. True when all of it went (a folder kept for files not
        // larp's, a player's own in a folder called images, counts as gone).
        static bool DropFiles(string root, List<Entry> files, List<string> dirs)
        {
            bool all = true;
            foreach (Entry f in files)
            {
                string at = Path.Combine(root, f.Rel);
                try
                {
                    FileInfo fi = new FileInfo(at);
                    if (!fi.Exists) continue;
                    if (fi.Length != f.Length || fi.LastWriteTimeUtc != f.Written || (fi.Attributes & FileAttributes.ReparsePoint) != 0) { all = false; continue; }
                    if ((fi.Attributes & FileAttributes.ReadOnly) != 0) fi.Attributes &= ~FileAttributes.ReadOnly;
                    fi.Delete();
                }
                catch (Exception) { all = false; }
            }
            List<string> deep = new List<string>(dirs);
            deep.Sort(delegate (string a, string b) { return b.Length.CompareTo(a.Length); });
            foreach (string d in deep) all &= Emptied(Path.Combine(root, d)) || NoneOurs(root, d);
            return all;
        }

        // The folder `rel` of `root` holds files that are not larp's (Ours), and nothing of larp's.
        static bool NoneOurs(string root, string rel)
        {
            Walk w = new Walk();
            w.Run(Path.Combine(root, rel), rel);
            return w.Others > 0 && w.Error == null && w.Files.Count == 0 && w.Links.Count == 0 && w.Dirs.Count <= 1;
        }

        static bool Gone(string file)
        {
            try
            {
                if (!File.Exists(file)) return true;
                FileInfo fi = new FileInfo(file);
                if ((fi.Attributes & FileAttributes.ReadOnly) != 0) fi.Attributes &= ~FileAttributes.ReadOnly;
                fi.Delete();
                return true;
            }
            catch (Exception) { return false; }
        }

        // A folder deleted when it is there, no link, and empty (true also when it was not there).
        static bool Emptied(string dir)
        {
            try
            {
                DirectoryInfo d = new DirectoryInfo(dir);
                if (!d.Exists) return true;
                if ((d.Attributes & FileAttributes.ReparsePoint) != 0 || Places.HasAny(dir)) return false;
                d.Delete(false);
                return true;
            }
            catch (Exception) { return false; }
        }

        // ---------------------------------------------------------------- the tests (fresh folders under %TEMP% only)

        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0; total = 0;
            string root = Path.Combine(Path.GetTempPath(), "larpslop-cachemove-test-" + Guid.NewGuid().ToString("N"));
            int count = 0;
            Action<string, Func<string>> must = delegate (string name, Func<string> test)
            {
                count++;
                string why;
                try { why = test(); } catch (Exception e) { why = "threw " + e.GetType().Name + ": " + e.Message; }
                if (why == null) passed++; else failures.Add("cache move: " + name + ": " + why);
            };
            SpaceOf plenty = delegate (string at, out long free, out long size, out long cluster) { free = 1L << 40; size = 2L << 40; cluster = 4096; };
            SpaceOf little = delegate (string at, out long free, out long size, out long cluster) { free = 1L << 20; size = 2L << 40; cluster = 4096; };
            Action<long, long, string> quiet = delegate (long a, long b, string c) { };
            try
            {
                Directory.CreateDirectory(root);
                // a cache folder: pipelines (two files, one in a folder of its own), shaders (one), no dstorage, and
                // the player's own file and folder beside them
                Func<string, string> cache = delegate (string name)
                {
                    string c = Path.Combine(root, name);
                    Put(Path.Combine(c, @"pipelines\a.bin"), 3000);
                    Put(Path.Combine(c, @"pipelines\sub\b.bin"), 5000);
                    Put(Path.Combine(c, @"shaders\s.dxil"), 1234);
                    Directory.CreateDirectory(Path.Combine(c, @"pipelines\empty"));
                    Put(Path.Combine(c, "mine.txt"), 10);
                    Put(Path.Combine(c, @"other\keep.bin"), 20);
                    return c;
                };

                must("measured: each part, 0 for one not there, nothing else counted", delegate
                {
                    string c = cache("m");
                    Usage u = Measure(c);
                    if (u.Bytes["pipelines"] != 8000 || u.Bytes["shaders"] != 1234 || u.Bytes["dstorage"] != 0) return "sizes " + u.Bytes["pipelines"] + "/" + u.Bytes["shaders"] + "/" + u.Bytes["dstorage"];
                    if (u.Total != 9234 || u.Files != 3 || u.Error != null) return "total " + u.Total + ", files " + u.Files + ", error " + u.Error;
                    return null;
                });
                must("measured: a folder not there is 0 bytes, no error", delegate
                {
                    Usage u = Measure(Path.Combine(root, "none"));
                    return u.Total == 0 && u.Error == null ? null : "total " + u.Total + ", error " + u.Error;
                });
                must("old caches deleted: larp's parts and program images gone, the player's own files kept", delegate
                {
                    string c = cache("drop");
                    Put(Path.Combine(c, @"images\larp-image-ab12.dll"), 700);
                    Put(Path.Combine(c, @"images\own.txt"), 5);
                    Put(Path.Combine(c, @"dstorage\d.bin"), 40);
                    if (!DropCaches(c)) return "said not all went";
                    if (Directory.Exists(Path.Combine(c, "pipelines")) || Directory.Exists(Path.Combine(c, "shaders")) || Directory.Exists(Path.Combine(c, "dstorage")))
                        return "a part is still there";
                    if (File.Exists(Path.Combine(c, @"images\larp-image-ab12.dll"))) return "the program image is still there";
                    if (!File.Exists(Path.Combine(c, @"images\own.txt")) || !File.Exists(Path.Combine(c, "mine.txt")) || !File.Exists(Path.Combine(c, @"other\keep.bin")))
                        return "the player's own files were touched";
                    return Measure(c).Total == 0 ? null : "measured " + Measure(c).Total + " after";
                });
                must("old caches deleted: a folder not there is nothing to do", delegate
                {
                    return DropCaches(Path.Combine(root, "none-drop")) && !Directory.Exists(Path.Combine(root, "none-drop")) ? null : "failed or made the folder";
                });

                must("moved: copied, checked, committed, the old files gone and the player's own kept", delegate
                {
                    string c = cache("a"), to = Path.Combine(root, @"new\a-cache");
                    Plan p = Make(c, to, null, plenty);
                    if (p.Refused != null) return "refused: " + p.Refused;
                    if (p.Bytes != 9234 || p.Files.Count != 3) return "planned " + p.Bytes + " bytes in " + p.Files.Count + " files";
                    string seenStep = "";
                    bool committed = false;
                    Outcome o = Run(p, delegate (long a, long b, string s) { if (!seenStep.EndsWith(s)) seenStep += "," + s; }, delegate
                    {
                        // at the commit the source is still all there and the copy is whole
                        if (!File.Exists(Path.Combine(c, @"pipelines\sub\b.bin"))) return "the source went before the commit";
                        if (File.Exists(Path.Combine(to, Marker))) return "the marker is still there";
                        committed = true;
                        return null;
                    });
                    if (!o.Ok) return "failed: " + o.Error;
                    if (!committed) return "not committed";
                    if (seenStep != ",copying,checking,saving,removing") return "steps " + seenStep;
                    if (o.Left != null) return "left the old copy";
                    if (new FileInfo(Path.Combine(to, @"pipelines\sub\b.bin")).Length != 5000 || !Directory.Exists(Path.Combine(to, @"pipelines\empty"))) return "copy incomplete";
                    if (!Content(Path.Combine(to, @"shaders\s.dxil"), 1234)) return "copy differs";
                    if (Directory.Exists(Path.Combine(c, "pipelines")) || Directory.Exists(Path.Combine(c, "shaders"))) return "old parts still there";
                    if (!File.Exists(Path.Combine(c, "mine.txt")) || !File.Exists(Path.Combine(c, @"other\keep.bin"))) return "the player's own files were touched";
                    if (File.Exists(Path.Combine(to, "mine.txt")) || Directory.Exists(Path.Combine(to, "other"))) return "the player's own files were copied";
                    return null;
                });

                must("commit refused (settings not saved): the copy deleted, the source as it was", delegate
                {
                    string c = cache("b"), parent = Path.Combine(root, "b-parent"), to = Path.Combine(parent, "cache");
                    Directory.CreateDirectory(parent);
                    Plan p = Make(c, to, null, plenty);
                    if (p.Refused != null) return "refused: " + p.Refused;
                    Outcome o = Run(p, quiet, delegate { return "Couldn’t save the change."; });
                    if (o.Ok || o.Error != "Couldn’t save the change." || !o.Undone) return "outcome " + o.Ok + "/" + o.Error + "/" + o.Undone;
                    if (Directory.Exists(to)) return "the target folder it made is still there";
                    if (!Directory.Exists(parent)) return "the target's parent (not made by the move) went";
                    return Content(Path.Combine(c, @"pipelines\sub\b.bin"), 5000) && Content(Path.Combine(c, @"shaders\s.dxil"), 1234) ? null : "the source changed";
                });

                must("commit throws: undone the same way", delegate
                {
                    string c = cache("b2"), to = Path.Combine(root, "b2-to");
                    Plan p = Make(c, to, null, plenty);
                    Outcome o = Run(p, quiet, delegate { throw new IOException("disk gone"); });
                    if (o.Ok || !o.Undone || Directory.Exists(to)) return "not undone";
                    return File.Exists(Path.Combine(c, @"pipelines\a.bin")) ? null : "the source changed";
                });

                must("an empty target folder that was there stays, emptied, after a failure", delegate
                {
                    string c = cache("c"), to = Path.Combine(root, "c-empty");
                    Directory.CreateDirectory(to);
                    Plan p = Make(c, to, null, plenty);
                    if (p.Refused != null) return "refused: " + p.Refused;
                    Outcome o = Run(p, quiet, delegate { return "no"; });
                    if (o.Ok || !Directory.Exists(to) || Places.HasAny(to)) return "target " + (Directory.Exists(to) ? "not empty" : "deleted");
                    return null;
                });

                must("a source file in use: the copy fails, the target cleaned, the source as it was", delegate
                {
                    string c = cache("d"), to = Path.Combine(root, "d-to");
                    Plan p = Make(c, to, null, plenty);
                    if (p.Refused != null) return "refused: " + p.Refused;
                    Outcome o;
                    using (new FileStream(Path.Combine(c, @"shaders\s.dxil"), FileMode.Open, FileAccess.ReadWrite, FileShare.None))
                        o = Run(p, quiet, delegate { return "committed despite the failure"; });
                    if (o.Ok || !o.Undone) return "outcome " + o.Ok + "/" + o.Error;
                    if (Directory.Exists(to)) return "the target is still there";
                    return File.Exists(Path.Combine(c, @"shaders\s.dxil")) && File.Exists(Path.Combine(c, @"pipelines\a.bin")) ? null : "the source changed";
                });

                must("the source changed while copying: refused at the check, undone", delegate
                {
                    string c = cache("e"), to = Path.Combine(root, "e-to");
                    Plan p = Make(c, to, null, plenty);
                    Put(Path.Combine(c, @"pipelines\late.bin"), 77);       // (a larp.exe writing meanwhile)
                    Outcome o = Run(p, quiet, delegate { return "committed despite the change"; });
                    if (o.Ok || !o.Undone || Directory.Exists(to)) return "outcome " + o.Ok + "/" + o.Error;
                    return File.Exists(Path.Combine(c, @"pipelines\late.bin")) && File.Exists(Path.Combine(c, @"pipelines\a.bin")) ? null : "the source changed";
                });

                must("same-size corruption in the copy prevents the move", delegate
                {
                    string c = cache("bad-copy"), to = Path.Combine(root, "bad-copy-to");
                    bool committed = false;
                    Outcome o = Run(Make(c, to, null, plenty), delegate(long done, long size, string stage)
                    {
                        if (stage != "checking") return;
                        string path = Path.Combine(to, @"pipelines\a.bin");
                        byte[] bytes = File.ReadAllBytes(path);
                        bytes[0] ^= 1;
                        File.WriteAllBytes(path, bytes);
                    }, delegate { committed = true; return null; });
                    return !committed && !o.Ok && o.Undone && File.Exists(Path.Combine(c, @"pipelines\a.bin")) && !Directory.Exists(to)
                        ? null : "copy accepted or originals removed";
                });

                must("a file changed after the copy is left at the old place", delegate
                {
                    string c = cache("f"), to = Path.Combine(root, "f-to");
                    Plan p = Make(c, to, null, plenty);
                    Outcome o = Run(p, quiet, delegate { Put(Path.Combine(c, @"pipelines\a.bin"), 3001); return null; });
                    if (!o.Ok) return "failed: " + o.Error;
                    if (o.Left == null) return "said all of the old copy went";
                    return File.Exists(Path.Combine(c, @"pipelines\a.bin")) && !File.Exists(Path.Combine(c, @"shaders\s.dxil")) ? null : "deleted the wrong files";
                });

                must("refused: a target that isn't empty, nothing touched", delegate
                {
                    string c = cache("g"), to = Path.Combine(root, "g-full");
                    Put(Path.Combine(to, "x.txt"), 5);
                    Plan p = Make(c, to, null, plenty);
                    return p.Refused != null && File.Exists(Path.Combine(to, "x.txt")) ? null : "taken";
                });
                must("refused: the target inside the cache folder, or the same folder", delegate
                {
                    string c = cache("h");
                    if (Make(c, Path.Combine(c, @"newcache"), null, plenty).Refused == null) return "inside taken";
                    if (Make(c, Path.Combine(c, @"pipelines\x"), null, plenty).Refused == null) return "inside a part taken";
                    if (Make(c, c + "\\", null, plenty).Refused == null) return "the same folder taken";
                    return null;
                });
                must("refused: the cache folder inside the target", delegate
                {
                    string outer = Path.Combine(root, "i-outer"), c = Path.Combine(outer, "cache");
                    Put(Path.Combine(c, @"shaders\s.dxil"), 10);
                    return Make(c, outer, null, plenty).Refused != null ? null : "taken";
                });
                must("refused: a drive's root", delegate
                {
                    string c = cache("j");
                    return Make(c, Path.GetPathRoot(root), null, plenty).Refused != null ? null : "taken";
                });
                must("refused: inside a folder to avoid (the profile), or around it", delegate
                {
                    string c = cache("k"), home = Path.Combine(root, "k-home");
                    Directory.CreateDirectory(home);
                    if (Make(c, Path.Combine(home, "cache"), new[] { home }, plenty).Refused == null) return "inside taken";
                    if (Make(c, Path.Combine(root, "k-none"), new[] { Path.Combine(root, @"k-none\profile") }, plenty).Refused == null) return "around taken";
                    return null;
                });
                must("refused: Windows, Program Files, the user folder and the folder above it (nothing made there)", delegate
                {
                    string c = cache("sys"), tag = "larpslop-move-test-" + Guid.NewGuid().ToString("N");
                    string profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
                    const string want = "That is a Windows or Program Files folder, or your user folder. Make a new folder for the caches.";
                    foreach (string to in new[] { Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), tag),
                                                  Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), tag),
                                                  profile, Path.GetDirectoryName(profile) })
                    {
                        Plan p = Make(c, to, null, plenty);
                        if (p.Refused != want) return to + ": " + (p.Refused ?? "taken");
                        if (to.EndsWith(tag, StringComparison.Ordinal) && Directory.Exists(to)) return "a refused plan made " + to;
                    }
                    // (a folder in the user's own, as larp's default cache is, stays allowed)
                    return Make(c, Path.Combine(root, "sys-to"), null, plenty).Refused == null ? null : "a folder in the user's own refused";
                });
                must("refused: inside larp's source tree", delegate
                {
                    string c = cache("l"), tree = Path.Combine(root, "l-tree");
                    Put(Path.Combine(tree, ".larp-root"), 0);
                    return Make(c, Path.Combine(tree, @"target\cache"), null, plenty).Refused != null ? null : "taken";
                });
                must("refused: not enough room, and nothing to move", delegate
                {
                    string c = cache("m2");
                    if (Make(c, Path.Combine(root, "m2-to"), null, little).Refused == null) return "too little room taken";
                    string empty = Path.Combine(root, "m2-empty");
                    Directory.CreateDirectory(Path.Combine(empty, "pipelines"));
                    if (Make(empty, Path.Combine(root, "m2-to2"), null, plenty).Refused == null) return "empty caches taken";
                    if (Directory.Exists(Path.Combine(root, "m2-to")) || Directory.Exists(Path.Combine(root, "m2-to2"))) return "a refused plan made its folder";
                    return null;
                });
                must("refused: a link in the caches (a junction is never followed)", delegate
                {
                    string c = cache("n"), elsewhere = Path.Combine(root, "n-elsewhere");
                    Put(Path.Combine(elsewhere, "big.bin"), 4000);
                    if (!Junction(Path.Combine(c, @"pipelines\link"), elsewhere)) return null;     // (no junction could be made here: nothing to test)
                    Usage u = Measure(c);
                    if (u.Bytes["pipelines"] != 8000 || u.Links != 1) return "measured through the link: " + u.Bytes["pipelines"];
                    Plan p = Make(c, Path.Combine(root, "n-to"), null, plenty);
                    if (p.Refused == null) return "taken";
                    return File.Exists(Path.Combine(elsewhere, "big.bin")) ? null : "the link's target was touched";
                });

                must("images: larp's program images measured and moved, the player's own files in images kept", delegate
                {
                    string c = cache("img"), to = Path.Combine(root, "img-to");
                    Put(Path.Combine(c, @"images\larp-image-0123456789abcdef.dll"), 4000);
                    Put(Path.Combine(c, @"images\plain-saves\larp-image-fedcba9876543210.dll"), 6000);
                    Put(Path.Combine(c, @"images\photo.jpg"), 700);
                    Put(Path.Combine(c, @"images\holiday\beach.jpg"), 800);
                    Usage u = Measure(c);
                    if (u.Bytes["images"] != 10000 || u.Total != 19234 || u.Files != 5) return "measured " + u.Bytes["images"] + ", total " + u.Total + ", files " + u.Files;
                    Plan p = Make(c, to, null, plenty);
                    if (p.Refused != null) return "refused: " + p.Refused;
                    Outcome o = Run(p, quiet, delegate { return null; });
                    if (!o.Ok) return "failed: " + o.Error;
                    if (o.Left != null) return "said the old copy wasn't all deleted";
                    if (!Content(Path.Combine(to, @"images\plain-saves\larp-image-fedcba9876543210.dll"), 6000) || !Content(Path.Combine(to, @"images\larp-image-0123456789abcdef.dll"), 4000))
                        return "images not moved";
                    if (File.Exists(Path.Combine(to, @"images\photo.jpg")) || Directory.Exists(Path.Combine(to, @"images\holiday"))) return "the player's own files were copied";
                    if (!Content(Path.Combine(c, @"images\photo.jpg"), 700) || !Content(Path.Combine(c, @"images\holiday\beach.jpg"), 800)) return "the player's own files were touched";
                    return File.Exists(Path.Combine(c, @"images\larp-image-0123456789abcdef.dll")) || Directory.Exists(Path.Combine(c, @"images\plain-saves")) ? "old images left" : null;
                });

                must("room counted in the target drive's clusters (128 KB on a large exFAT drive)", delegate
                {
                    string c = cache("cl");
                    SpaceOf coarse = delegate (string at, out long free, out long size, out long cluster) { free = Headroom + 20000; size = 2L << 40; cluster = 128 << 10; };
                    SpaceOf fine = delegate (string at, out long free, out long size, out long cluster) { free = Headroom + 20000; size = 2L << 40; cluster = 4096; };
                    SpaceOf unknown = delegate (string at, out long free, out long size, out long cluster) { free = Headroom + 20000; size = 2L << 40; cluster = -1; };
                    Plan big = Make(c, Path.Combine(root, "cl-to"), null, coarse), small = Make(c, Path.Combine(root, "cl-to"), null, fine), told = Make(c, Path.Combine(root, "cl-to"), null, unknown);
                    if (big.Refused == null || big.Need != 3 * (128 << 10) + Headroom) return "128 KB clusters: need " + big.Need + ", refused " + big.Refused;
                    if (small.Refused != null || small.Need != 16384 + Headroom) return "4 KB clusters: need " + small.Need + ", refused " + small.Refused;
                    if (told.Refused != null || told.Cluster != 4096) return "an unknown cluster: " + told.Cluster;
                    long driveFree, driveSize, driveCluster;
                    Space(root, out driveFree, out driveSize, out driveCluster);
                    return driveFree > 0 && driveCluster >= 512 && (driveCluster & (driveCluster - 1)) == 0 ? null : "this drive's cluster read as " + driveCluster;
                });

                must("a move ended halfway: its copy, and only that, deleted before the next", delegate
                {
                    string c = cache("u"), to = Path.Combine(root, "u-to");
                    Put(Path.Combine(to, @"pipelines\a.bin"), 100);
                    Put(Path.Combine(to, @"shaders\old.dxil"), 50);
                    File.WriteAllText(Path.Combine(to, Marker), MarkerText + " The original folder is still in use.\r\n");
                    Plan p = Make(c, to, null, plenty);
                    if (p.Refused != null) return "refused: " + p.Refused;
                    if (!p.Unfinished || p.UnfinishedBytes != 150) return "unfinished " + p.Unfinished + ", " + p.UnfinishedBytes + " bytes";
                    Outcome o = Run(p, quiet, delegate { return null; });
                    if (!o.Ok) return "failed: " + o.Error;
                    if (!Content(Path.Combine(to, @"pipelines\a.bin"), 3000) || File.Exists(Path.Combine(to, @"shaders\old.dxil")) || File.Exists(Path.Combine(to, Marker)))
                        return "the old copy is still in the target";
                    return Directory.Exists(Path.Combine(c, "pipelines")) ? "the source's parts are still there" : null;
                });
                must("refused: a marked folder holding anything else, a folder with parts but no marker, another file of that name", delegate
                {
                    string c = cache("v"), mixed = Path.Combine(root, "v-mixed"), bare = Path.Combine(root, "v-bare"), other = Path.Combine(root, "v-other");
                    Put(Path.Combine(mixed, @"pipelines\a.bin"), 10);
                    Put(Path.Combine(mixed, "notes.txt"), 10);
                    File.WriteAllText(Path.Combine(mixed, Marker), MarkerText);
                    Put(Path.Combine(bare, @"shaders\s.dxil"), 10);
                    Put(Path.Combine(other, @"pipelines\a.bin"), 10);
                    File.WriteAllText(Path.Combine(other, Marker), "my own notes");
                    if (Make(c, mixed, null, plenty).Refused == null) return "a marked folder with a file of the player's taken";
                    if (Make(c, bare, null, plenty).Refused == null) return "parts with no marker taken";
                    if (Make(c, other, null, plenty).Refused == null) return "another file called " + Marker + " taken";
                    return File.Exists(Path.Combine(mixed, "notes.txt")) && File.Exists(Path.Combine(mixed, @"pipelines\a.bin")) && File.Exists(Path.Combine(bare, @"shaders\s.dxil")) ? null : "touched";
                });

                must("stopped during the copy: undone, nothing committed, the source as it was", delegate
                {
                    string c = cache("w"), to = Path.Combine(root, "w-to");
                    Plan p = Make(c, to, null, plenty);
                    if (p.Refused != null) return "refused: " + p.Refused;
                    int asked = 0;
                    bool committed = false;
                    Outcome o = Run(p, quiet, delegate { committed = true; return null; }, delegate { return ++asked > 1; });
                    if (o.Ok || committed || !o.Undone) return "outcome " + o.Ok + "/" + committed + "/" + o.Undone + "/" + o.Error;
                    if (Directory.Exists(to)) return "the target is still there";
                    return Content(Path.Combine(c, @"pipelines\sub\b.bin"), 5000) && Content(Path.Combine(c, @"shaders\s.dxil"), 1234) ? null : "the source changed";
                });

                must("the pipelines folder as larp finds it: the Extra switch, then settings.ini, then the cache's own", delegate
                {
                    string c = Path.Combine(root, "x-cache"), own = Path.Combine(c, "pipelines"), larp = Path.Combine(root, "x-larp");
                    string[][] cases = {
                        new[] { null, null, own }, new[] { @"D:\pso", null, @"D:\pso" }, new[] { null, @"E:\larp\pipelines", @"E:\larp\pipelines" },
                        new[] { @"D:\pso", @"E:\larp\pipelines", @"D:\pso" }, new[] { "", @"E:\larp\pipelines", @"E:\larp\pipelines" },
                        new[] { null, "", own }, new[] { null, "   ", own }, new[] { null, "Default", own }, new[] { null, "\"\"", own },
                        new[] { @"D:\pso", "default", @"D:\pso" }, new[] { null, "  \"E:\\my cache\\pipelines\" ", @"E:\my cache\pipelines" },
                        new[] { null, "pso", Path.Combine(larp, "pso") }, new[] { @"D:\pso\", null, @"D:\pso" },
                    };
                    foreach (string[] k in cases)
                    {
                        string got = PipelinesAt(c, k[0], k[1], larp);
                        if (got != k[2]) return "env " + (k[0] ?? "(none)") + ", setting " + (k[1] ?? "(none)") + ": " + got;
                    }
                    string elsewhere = Path.Combine(root, "x-pso");
                    Put(Path.Combine(elsewhere, "p.bin"), 2500);
                    Put(Path.Combine(own, "stale.bin"), 10);
                    Usage u = Measure(c, elsewhere), here = Measure(c);
                    return u.Bytes["pipelines"] == 2500 && here.Bytes["pipelines"] == 10 ? null : "measured " + u.Bytes["pipelines"] + " / " + here.Bytes["pipelines"];
                });
            }
            catch (Exception e) { failures.Add("cache move: the fixtures: " + e.Message); count++; }
            finally
            {
                // (only the folder these tests made; its links removed first so nothing outside it is followed)
                try { Scrub(root); } catch (Exception) { }
            }
            total = count;
            return passed;
        }

        static void Put(string file, int bytes)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            byte[] b = new byte[bytes];
            for (int i = 0; i < bytes; i++) b[i] = (byte)(i * 31 + bytes);
            File.WriteAllBytes(file, b);
        }

        static bool Content(string file, int bytes)
        {
            if (!File.Exists(file)) return false;
            byte[] b = File.ReadAllBytes(file);
            if (b.Length != bytes) return false;
            for (int i = 0; i < bytes; i++) if (b[i] != (byte)(i * 31 + bytes)) return false;
            return true;
        }

        static bool Junction(string link, string target)
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(link));
                System.Diagnostics.ProcessStartInfo i = new System.Diagnostics.ProcessStartInfo(
                    Path.Combine(Environment.SystemDirectory, "cmd.exe"), "/c mklink /J \"" + link + "\" \"" + target + "\"");
                i.UseShellExecute = false; i.CreateNoWindow = true; i.RedirectStandardOutput = true; i.RedirectStandardError = true;
                using (System.Diagnostics.Process p = System.Diagnostics.Process.Start(i))
                {
                    p.StandardOutput.ReadToEnd(); p.StandardError.ReadToEnd();
                    if (!p.WaitForExit(10000)) return false;
                }
                return Directory.Exists(link) && (new DirectoryInfo(link).Attributes & FileAttributes.ReparsePoint) != 0;
            }
            catch (Exception) { return false; }
        }

        // The tests' folder deleted: links inside it removed as links (never followed), then the rest.
        static void Scrub(string dir)
        {
            DirectoryInfo d = new DirectoryInfo(dir);
            if (!d.Exists) return;
            foreach (FileSystemInfo f in d.GetFileSystemInfos())
            {
                if ((f.Attributes & FileAttributes.ReparsePoint) != 0 && (f.Attributes & FileAttributes.Directory) != 0) { Directory.Delete(f.FullName, false); continue; }
                if ((f.Attributes & FileAttributes.Directory) != 0) { Scrub(f.FullName); continue; }
                f.Attributes = FileAttributes.Normal;
                f.Delete();
            }
            d.Delete(false);
        }
    }
}
