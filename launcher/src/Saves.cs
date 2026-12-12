// LARPSLOP launcher: saves brought in from elsewhere (Settings, Game, Saves, Import): another build's saves folder, a
// copy of one, or a .zip of it.
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
//
// larp keeps a save as a container folder in <data>\<title id>\saves\<user>\<configuration>
// (crates\larp-hle\src\modules\xgamesave.rs): the folder is the container's name made safe, "~" and a hash of the exact
// name, and each version of it is a v<N> folder with a manifest (the name, the display name, the blob names) and the
// blobs as the files 0, 1, ... larp reads the highest v<N>. Other builds of larp keep saves the same way.
//
// Here a save is any folder with a v<N> folder whose manifest reads and whose blobs are all there. Its newest such
// version is the one brought in, alone, into the folder larp makes of its name: a folder a download renamed
// ("SARC0001~f3a9b5e1a0576e49 (1)") still lands where larp looks, and a broken newer version is left behind.
// A save of the player's with the same name is moved to %LOCALAPPDATA%\larpslop\save-backups\<when> first, never
// deleted. All or nothing: a failure part-way puts back what was done.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Text;
using System.Text.RegularExpressions;

namespace LarpSlop
{
    // One save found to bring in.
    class SaveFound
    {
        public string Name = "", Display = "";      // its exact name and its display name (its manifest)
        public string Dir;                          // its folder where it was found
        public string Version;                      // its newest whole version there (a v<N> folder)
        public long Number;                         // that N
        public int Blobs;                           // its blob files: 0 .. Blobs-1
        public long Bytes;
        public DateTime When;                       // the newest write time of its files (UTC)
        public bool Encrypted;                      // a blob in the title's save format ("ASAV") marked encrypted
        public bool Replaces;                       // the player has a save of that name: it is moved to the backups
        public string Yours;                        // that save's display name ("" when it can't be read)
        public DateTime YoursWhen;                  // and its time (MinValue when it can't be read)
    }

    // What a look through a folder (or a .zip's files) found.
    class SaveScan
    {
        public string Id = Guid.NewGuid().ToString("N");
        public string From;                             // the folder looked through, or the .zip
        public bool Zip;
        public string Unzipped;                         // a .zip's files, unpacked for the import (deleted after)
        public List<SaveFound> Found = new List<SaveFound>();
        public List<string> Broken = new List<string>();     // "<folder>: <what is wrong>", folders like a save but not whole
        public int Older;                               // copies of a save found more than once, the older ones left out
        public int Looked;                              // folders looked through
        public bool Cut;                                // stopped at the limit
        public bool Own;                                // the folder is LARPSLOP's own saves, inside them, or holds no others
    }

    // A step of the import that failed: what it was doing, and whether what was done before it was put back.
    class SaveImportFailed : Exception
    {
        public readonly string Step;
        public readonly bool Undone;
        public SaveImportFailed(string step, bool undone, Exception inner) : base(inner.Message, inner) { Step = step; Undone = undone; }
    }

    static class SaveImport
    {
        // larp's one user (crates\larp-hle\src\modules\xuser.rs, XUID) and the title's service configuration: the folder
        // the title's saves are in, under the data folder's saves
        public const string User = "0009000000000001";
        public const string Configuration = "00000000-0000-0000-0000-00007952987a";
        public static string Root { get { return Path.Combine(Places.Saves, User + @"\" + Configuration); } }
        public static readonly string Backups = Path.Combine(Places.Home, "save-backups");
        public static readonly string Staging = Path.Combine(Places.Home, "save-import");
        const int MaxFolders = 20000, MaxDepth = 12;
        const long MaxManifest = 1 << 16;
        const long MaxZip = 1L << 30;           // a .zip that unpacks to more is refused (larp keeps 256 MB of saves at most)

        // The folder larp gives a save of this name (xgamesave.rs, container_dir): letters, digits, - and _ kept, every
        // other byte of its UTF-8 as %XX, cut at 100, then "~" and the 64-bit FNV-1a hash of the exact name.
        public static string FolderName(string name)
        {
            ulong h = 0xcbf29ce484222325UL;
            StringBuilder s = new StringBuilder();
            foreach (byte b in Encoding.UTF8.GetBytes(name))
            {
                h = unchecked((h ^ b) * 0x100000001b3UL);
                if ((b >= 'A' && b <= 'Z') || (b >= 'a' && b <= 'z') || (b >= '0' && b <= '9') || b == '-' || b == '_') s.Append((char)b);
                else s.Append('%').Append(b.ToString("X2", CultureInfo.InvariantCulture));
            }
            string readable = s.Length > 100 ? s.ToString(0, 100) : s.ToString();
            return readable + "~" + h.ToString("x16", CultureInfo.InvariantCulture);
        }

        // ---------------------------------------------------------------- finding saves

        // Every save in `folder` and the folders under it (12 levels, 20,000 folders at most; links not followed). A
        // save found twice (two copies of a saves folder) is the copy written last. Read only.
        public static SaveScan Find(string folder) { return Find(folder, Places.Saves); }

        // `ownSaves`, LARPSLOP's saves folder, is never looked in; a folder whose only saves are in there is LARPSLOP's own.
        static SaveScan Find(string folder, string ownSaves)
        {
            SaveScan scan = new SaveScan();
            scan.From = folder;
            string own = Full(ownSaves), start = Full(folder);
            if (Inside(start, own)) { scan.Own = true; return scan; }
            bool passedOwn = false;
            Dictionary<string, SaveFound> byName = new Dictionary<string, SaveFound>(StringComparer.Ordinal);
            Queue<KeyValuePair<DirectoryInfo, int>> todo = new Queue<KeyValuePair<DirectoryInfo, int>>();
            todo.Enqueue(new KeyValuePair<DirectoryInfo, int>(new DirectoryInfo(start), 0));
            while (todo.Count > 0)
            {
                if (scan.Looked >= MaxFolders) { scan.Cut = true; break; }
                KeyValuePair<DirectoryInfo, int> at = todo.Dequeue();
                scan.Looked++;
                List<DirectoryInfo> subs = new List<DirectoryInfo>();
                try { foreach (DirectoryInfo d in at.Key.EnumerateDirectories()) subs.Add(d); }
                catch (Exception) { continue; }        // (a folder Windows won't list: passed over)
                string why = null;
                SaveFound f = null;
                try { f = Read(at.Key.FullName, subs, out why); }
                catch (Exception e) { why = "it can’t be read (" + e.Message + ")"; }
                if (f != null)
                {
                    SaveFound had;
                    if (!byName.TryGetValue(f.Name, out had)) byName[f.Name] = f;
                    else { scan.Older++; if (f.When > had.When) byName[f.Name] = f; }
                    continue;
                }
                if (why != null) { scan.Broken.Add(at.Key.Name + ": " + why); continue; }
                if (at.Value >= MaxDepth) continue;
                foreach (DirectoryInfo d in subs)
                {
                    if ((d.Attributes & FileAttributes.ReparsePoint) != 0) continue;     // (junctions and links: never followed)
                    if (Inside(Full(d.FullName), own)) { passedOwn = true; continue; }  // (LARPSLOP's own saves: not brought in again)
                    todo.Enqueue(new KeyValuePair<DirectoryInfo, int>(d, at.Value + 1));
                }
            }
            if (passedOwn && byName.Count == 0 && scan.Broken.Count == 0) scan.Own = true;
            scan.Found.AddRange(byName.Values);
            scan.Found.Sort(delegate (SaveFound a, SaveFound b) { int c = b.When.CompareTo(a.When); return c != 0 ? c : string.CompareOrdinal(a.Name, b.Name); });
            return scan;
        }

        // The player's own saves of the same names, so the list can say what each one replaces.
        public static void Compare(SaveScan scan, string root)
        {
            foreach (SaveFound f in scan.Found)
            {
                string mine = Path.Combine(root, FolderName(f.Name));
                f.Replaces = Directory.Exists(mine);
                if (!f.Replaces) continue;
                f.Yours = "";
                f.YoursWhen = DateTime.MinValue;
                try
                {
                    List<DirectoryInfo> subs = new List<DirectoryInfo>(new DirectoryInfo(mine).EnumerateDirectories());
                    string why;
                    SaveFound y = Read(mine, subs, out why);
                    if (y != null) { f.Yours = y.Display.Length > 0 ? y.Display : y.Name; f.YoursWhen = y.When; }
                }
                catch (Exception) { }
            }
        }

        // The save in `dir` (`subs`: its folders): its newest version with a manifest that reads and every blob there.
        // Null when `dir` is no save: then `why` is null, or says what is wrong when it looks like one (a v<N> folder
        // with a manifest or a file 0 in it) but no version of it is whole.
        public static SaveFound Read(string dir, List<DirectoryInfo> subs, out string why)
        {
            why = null;
            List<KeyValuePair<long, DirectoryInfo>> versions = new List<KeyValuePair<long, DirectoryInfo>>();
            foreach (DirectoryInfo d in subs)
            {
                long n;
                string name = d.Name;
                if (name.Length > 1 && name.Length <= 20 && name[0] == 'v' && Digits(name, 1) &&
                    long.TryParse(name.Substring(1), NumberStyles.None, CultureInfo.InvariantCulture, out n))
                    versions.Add(new KeyValuePair<long, DirectoryInfo>(n, d));
            }
            if (versions.Count == 0) return null;
            versions.Sort(delegate (KeyValuePair<long, DirectoryInfo> a, KeyValuePair<long, DirectoryInfo> b) { return b.Key.CompareTo(a.Key); });
            bool looksLike = false;
            string first = null;
            foreach (KeyValuePair<long, DirectoryInfo> v in versions)
            {
                string path = v.Value.FullName, manifest = Path.Combine(path, "manifest");
                bool hasManifest = File.Exists(manifest);
                if (!hasManifest && !File.Exists(Path.Combine(path, "0"))) continue;
                looksLike = true;
                string wrong;
                SaveFound f = Whole(dir, path, v.Key, out wrong);
                if (f != null) return f;
                if (first == null) first = v.Value.Name + ": " + wrong;
            }
            if (looksLike) why = first;
            return null;
        }

        // A version that is whole, as a save; null and what is wrong otherwise.
        static SaveFound Whole(string dir, string version, long number, out string wrong)
        {
            wrong = null;
            string manifest = Path.Combine(version, "manifest");
            FileInfo mi = new FileInfo(manifest);
            if (!mi.Exists) { wrong = "its manifest file is missing"; return null; }
            if (mi.Length > MaxManifest) { wrong = "its manifest file is too big to be one"; return null; }
            List<string> names = Manifest(File.ReadAllBytes(manifest));
            if (names == null) { wrong = "its manifest file is damaged"; return null; }
            if (names[0].Length == 0 || names[0].Length > 256) { wrong = "its manifest names no save"; return null; }
            SaveFound f = new SaveFound();
            f.Name = names[0];
            f.Display = names[1];
            f.Dir = dir;
            f.Version = version;
            f.Number = number;
            f.Blobs = names.Count - 2;
            f.When = mi.LastWriteTimeUtc;
            for (int i = 0; i < f.Blobs; i++)
            {
                FileInfo b = new FileInfo(Path.Combine(version, i.ToString(CultureInfo.InvariantCulture)));
                if (!b.Exists) { wrong = "file " + i + " of it is missing"; return null; }
                f.Bytes += b.Length;
                if (b.LastWriteTimeUtc > f.When) f.When = b.LastWriteTimeUtc;
                if (!f.Encrypted && Encrypted(b.FullName)) f.Encrypted = true;
            }
            return f;
        }

        // The manifest: length-prefixed strings (u32 LE), the save's name, its display name, then its blob names.
        public static List<string> Manifest(byte[] bytes)
        {
            List<string> list = new List<string>();
            UTF8Encoding utf8 = new UTF8Encoding(false, true);
            int at = 0;
            while (at < bytes.Length)
            {
                if (bytes.Length - at < 4) return null;
                uint len = BitConverter.ToUInt32(bytes, at);
                at += 4;
                if (len > (uint)(bytes.Length - at)) return null;
                try { list.Add(utf8.GetString(bytes, at, (int)len)); }
                catch (ArgumentException) { return null; }
                at += (int)len;
            }
            return list.Count >= 2 ? list : null;
        }

        // A blob in the title's save format: an "ASAV" header whose flags (at 0x10) are 0 in a save written unencrypted
        // (LARP_PLAIN_SAVES, as LARPSLOP's are) and not 0 (0x180 seen) in one the title encrypted.
        static bool Encrypted(string file)
        {
            try
            {
                byte[] head = new byte[0x14];
                using (FileStream s = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    int got = 0, n;
                    while (got < head.Length && (n = s.Read(head, got, head.Length - got)) > 0) got += n;
                    if (got < head.Length) return false;
                }
                return head[0] == 'A' && head[1] == 'S' && head[2] == 'A' && head[3] == 'V' && BitConverter.ToUInt32(head, 0x10) != 0;
            }
            catch (Exception) { return false; }
        }

        // ---------------------------------------------------------------- a .zip

        // A .zip's files unpacked into `into` (made empty first), to be looked through like a folder. An entry whose
        // path leads out of `into` is left out; a .zip that unpacks to more than 1 GB is refused.
        public static void Unzip(string zip, string into)
        {
            Empty(into);
            string root = Full(into) + @"\";
            using (FileStream f = new FileStream(zip, FileMode.Open, FileAccess.Read, FileShare.Read))
            using (ZipArchive a = new ZipArchive(f, ZipArchiveMode.Read))
            {
                long all = 0;
                foreach (ZipArchiveEntry e in a.Entries) all += e.Length;
                if (all > MaxZip) throw new InvalidDataException("It unpacks to " + (all >> 20) + " MB; saves are far smaller (at most 256 MB).");
                foreach (ZipArchiveEntry e in a.Entries)
                {
                    string path;
                    try { path = Path.GetFullPath(Path.Combine(into, e.FullName.Replace('/', '\\'))); }
                    catch (Exception) { continue; }                   // (a name Windows can't have: left out)
                    if (!path.StartsWith(root, StringComparison.OrdinalIgnoreCase)) continue;
                    if (e.FullName.EndsWith("/", StringComparison.Ordinal) || e.FullName.EndsWith("\\", StringComparison.Ordinal)) { Directory.CreateDirectory(path); continue; }
                    Directory.CreateDirectory(Path.GetDirectoryName(path));
                    using (Stream s = e.Open())
                    using (FileStream o = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None)) s.CopyTo(o);
                    try { File.SetLastWriteTimeUtc(path, e.LastWriteTime.UtcDateTime); } catch (Exception) { }
                }
            }
        }

        // ---------------------------------------------------------------- bringing them in

        // `chosen` into `root`: each copied into `staging` first (and checked), then the player's save of the same name
        // moved to `backup`, then the copy moved in. A failure puts back what was done (SaveImportFailed says what
        // failed and whether all was put back). Returns the saves of the player's moved to `backup`.
        public static int Import(List<SaveFound> chosen, string root, string staging, string backup)
        {
            Empty(staging);
            List<string> staged = new List<string>();
            foreach (SaveFound f in chosen)
            {
                string step = "copying " + Said(f);
                try { staged.Add(Stage(f, staging)); }
                catch (Exception e)
                {
                    try { Directory.Delete(staging, true); } catch (Exception) { }
                    throw new SaveImportFailed(step, true, e);
                }
            }
            // each one: [target, its backup or null, its staged copy, moved in]
            List<object[]> done = new List<object[]>();
            int replaced = 0;
            string doing = null;
            try
            {
                doing = "making the saves folder";
                Directory.CreateDirectory(root);
                for (int i = 0; i < chosen.Count; i++)
                {
                    string target = Path.Combine(root, FolderName(chosen[i].Name));
                    object[] d = { target, null, staged[i], false };
                    done.Add(d);
                    if (Directory.Exists(target))
                    {
                        doing = "moving your " + Said(chosen[i]) + " to the backups";
                        Directory.CreateDirectory(backup);
                        string moved = Path.Combine(backup, Path.GetFileName(target));
                        Directory.Move(target, moved);
                        d[1] = moved;
                        replaced++;
                    }
                    doing = "putting " + Said(chosen[i]) + " in place";
                    Directory.Move(staged[i], target);
                    d[3] = true;
                }
            }
            catch (Exception e)
            {
                bool undone = true;
                for (int i = done.Count - 1; i >= 0; i--)
                {
                    object[] d = done[i];
                    string target = (string)d[0], moved = (string)d[1], copy = (string)d[2];
                    try
                    {
                        if ((bool)d[3]) Directory.Move(target, copy);
                        if (moved != null) Directory.Move(moved, target);
                    }
                    catch (Exception) { undone = false; }
                }
                if (undone)
                {
                    try { Directory.Delete(staging, true); } catch (Exception) { }
                    try { if (Directory.Exists(backup) && !Places.HasAny(backup)) Directory.Delete(backup); } catch (Exception) { }
                }
                throw new SaveImportFailed(doing, undone, e);
            }
            try { Directory.Delete(staging, true); } catch (Exception) { }
            return replaced;
        }

        // A save's version copied to staging\<its folder>\v<N> (its manifest and blobs only), each copy's size checked.
        static string Stage(SaveFound f, string staging)
        {
            string into = Path.Combine(staging, FolderName(f.Name));
            string version = Path.Combine(into, "v" + f.Number.ToString(CultureInfo.InvariantCulture));
            Directory.CreateDirectory(version);
            List<string> files = new List<string> { "manifest" };
            for (int i = 0; i < f.Blobs; i++) files.Add(i.ToString(CultureInfo.InvariantCulture));
            foreach (string n in files)
            {
                string from = Path.Combine(f.Version, n), to = Path.Combine(version, n);
                File.Copy(from, to, false);
                long a = new FileInfo(from).Length, b = new FileInfo(to).Length;
                if (a != b) throw new IOException("The copy of " + n + " has " + b + " bytes, the save's file " + a + ".");
                try { File.SetLastWriteTimeUtc(to, File.GetLastWriteTimeUtc(from)); } catch (Exception) { }
            }
            return into;
        }

        // A new folder in Backups for this import's replaced saves: its time, made unique.
        public static string NewBackup()
        {
            string stamp = DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture), at = Path.Combine(Backups, stamp);
            for (int i = 2; Directory.Exists(at) || File.Exists(at); i++) at = Path.Combine(Backups, stamp + "-" + i);
            return at;
        }

        // ---------------------------------------------------------------- the player's saves, and backups of them

        // The saves in `root` (each a folder right under it, as larp keeps them), newest first. A folder that is no whole
        // save is passed over; nothing is written.
        public static List<SaveFound> ListInstalled(string root, bool strict = false)
        {
            List<SaveFound> list = new List<SaveFound>();
            if (string.IsNullOrEmpty(root) || !Directory.Exists(root)) return list;
            foreach (DirectoryInfo d in new DirectoryInfo(root).EnumerateDirectories())
            {
                if ((d.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                try
                {
                    string why;
                    SaveFound f = Read(d.FullName, new List<DirectoryInfo>(d.EnumerateDirectories()), out why);
                    if (f != null) list.Add(f);
                    else if (strict && why != null) throw new IOException("A save has no complete version. " + why);
                }
                catch (Exception) { if (strict) throw; } // Listing may skip unreadable saves. Backups may not.
            }
            list.Sort(delegate (SaveFound a, SaveFound b) { int c = b.When.CompareTo(a.When); return c != 0 ? c : string.CompareOrdinal(a.Name, b.Name); });
            return list;
        }

        // Every save in `root` packed into `targetZip` as <its folder>\v<N>\manifest, 0, 1 … (its newest whole version):
        // the layout Import finds, so the .zip goes back in through Import. Written to a fresh file, then moved over the
        // target, so a failure leaves no half .zip. Returns how many saves went in.
        public static int BackupZip(string root, string targetZip, List<SaveFound> chosen = null)
        {
            List<SaveFound> saves = chosen ?? ListInstalled(root, true);
            if (saves.Count == 0) throw new InvalidOperationException("There are no saves to back up.");
            string tmp = Path.Combine(Path.GetDirectoryName(targetZip), Guid.NewGuid().ToString("N") + ".tmp");
            try
            {
                using (FileStream f = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                using (ZipArchive a = new ZipArchive(f, ZipArchiveMode.Create))
                {
                    foreach (SaveFound s in saves)
                    {
                        string at = FolderName(s.Name) + "/v" + s.Number.ToString(CultureInfo.InvariantCulture) + "/";
                        List<string> files = new List<string> { "manifest" };
                        for (int i = 0; i < s.Blobs; i++) files.Add(i.ToString(CultureInfo.InvariantCulture));
                        foreach (string n in files)
                        {
                            string from = Path.Combine(s.Version, n);
                            ZipArchiveEntry e = a.CreateEntry(at + n, CompressionLevel.Optimal);
                            try { e.LastWriteTime = new DateTimeOffset(File.GetLastWriteTime(from)); } catch (ArgumentOutOfRangeException) { }
                            using (FileStream i = new FileStream(from, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                            using (Stream o = e.Open()) i.CopyTo(o);
                        }
                    }
                }
                if (File.Exists(targetZip)) File.Replace(tmp, targetZip, null);
                else File.Move(tmp, targetZip);
            }
            catch (Exception)
            {
                try { File.Delete(tmp); } catch (Exception) { }
                throw;
            }
            return saves.Count;
        }

        // One folder of saves an import moved aside (Backups\<when>): its name (the id Restore asks for), its time, and
        // the saves in it.
        public class Backup
        {
            public string Id, Dir;
            public DateTime When;                   // local time, from the folder's name
            public List<SaveFound> Saves;
        }

        public const int BackupsShown = 20;
        static readonly Regex BackupName = new Regex(@"^\d{8}-\d{6}(-\d{1,4})?\z", RegexOptions.CultureInvariant);

        // A backup folder's name as NewBackup makes it (yyyyMMdd-HHmmss, and -N when two fall in one second); anything
        // else (a path, "..", another folder put there) is no backup's.
        public static bool IsBackupId(string id) { return id != null && BackupName.IsMatch(id); }

        // The backups in `dir` with saves in them, the 20 newest first.
        public static List<Backup> ListBackups(string dir)
        {
            List<Backup> list = new List<Backup>();
            if (string.IsNullOrEmpty(dir) || !Directory.Exists(dir)) return list;
            List<DirectoryInfo> all = new List<DirectoryInfo>();
            foreach (DirectoryInfo d in new DirectoryInfo(dir).EnumerateDirectories())
                if (IsBackupId(d.Name) && (d.Attributes & FileAttributes.ReparsePoint) == 0) all.Add(d);
            all.Sort(delegate (DirectoryInfo a, DirectoryInfo b) { return string.CompareOrdinal(b.Name, a.Name); });   // (the names sort by time)
            foreach (DirectoryInfo d in all)
            {
                if (list.Count >= BackupsShown) break;
                List<SaveFound> saves = ListInstalled(d.FullName);
                if (saves.Count == 0) continue;
                Backup b = new Backup();
                b.Id = d.Name;
                b.Dir = d.FullName;
                DateTime t;
                b.When = DateTime.TryParseExact(d.Name.Substring(0, 15), "yyyyMMdd-HHmmss", CultureInfo.InvariantCulture, DateTimeStyles.AssumeLocal, out t) ? t : d.CreationTime;
                b.Saves = saves;
                list.Add(b);
            }
            return list;
        }

        // The backup folder `id` names in `dir`, or null when `id` is no backup's name or the folder is gone.
        public static string BackupDir(string dir, string id)
        {
            if (!IsBackupId(id)) return null;
            string at = Path.Combine(dir, id);
            if (!Inside(Full(at), Full(dir)) || !Directory.Exists(at)) return null;
            return at;
        }

        // ---------------------------------------------------------------- words

        // A save as the import's steps name it: SARC0015 "(Autosave) Chapter 3"
        public static string Said(SaveFound f) { return f.Name + (f.Display.Length > 0 && f.Display != f.Name ? " \"" + f.Display + "\"" : ""); }

        // What went wrong, in words a player can act on (the details keep .NET's own text).
        public static string Words(Exception e)
        {
            Exception x = e is SaveImportFailed && e.InnerException != null ? e.InnerException : e;
            int code = x.HResult & 0xFFFF;
            if (x is UnauthorizedAccessException) return "Windows didn’t let LARPSLOP open a file or folder it needed. If the folder is in a protected place, copy it to your Desktop first.";
            if (x is PathTooLongException) return "A folder in there has a path too long for Windows. Copy the saves to a short folder, such as your Desktop, and try again.";
            if (x is InvalidDataException) return "This .zip can’t be read. It may be damaged or not really a .zip. Unpack it with another program, then choose the folder.";
            if (x is DirectoryNotFoundException || x is FileNotFoundException || code == 2 || code == 3)
                return "A file or folder went missing while LARPSLOP was using it. Was a drive or USB stick taken out, or the folder moved?";
            if (code == 0x20 || code == 0x21) return "A file is in use by another program. Close the game and any other larp, then try again.";
            if (code == 0x70 || code == 0x27) return "The drive is full. Free some space and try again.";
            return "Something unexpected went wrong.";
        }

        // Text with the player's folders and name taken out, for the details that may be pasted in a chat.
        public static string Hide(string text)
        {
            if (string.IsNullOrEmpty(text)) return text ?? "";
            string profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            string s = Swap(text, Places.LocalAppData, "%LOCALAPPDATA%");
            if (profile.Length > 3) s = Swap(s, profile, "%USERPROFILE%");
            // the user name left elsewhere (another drive's Users folder), as a whole word only
            string user = Environment.UserName;
            if (!string.IsNullOrEmpty(user) && user.Length >= 2)
                s = Regex.Replace(s, @"(?<![A-Za-z0-9_])" + Regex.Escape(user) + @"(?![A-Za-z0-9_])", "<user>", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
            return s;
        }

        static string Swap(string s, string what, string with)
        {
            if (string.IsNullOrEmpty(what)) return s;
            StringBuilder b = new StringBuilder();
            int at = 0, i;
            while ((i = s.IndexOf(what, at, StringComparison.OrdinalIgnoreCase)) >= 0) { b.Append(s, at, i - at).Append(with); at = i + what.Length; }
            return b.Append(s, at, s.Length - at).ToString();
        }

        // ---------------------------------------------------------------- small things

        static bool Digits(string s, int from) { for (int i = from; i < s.Length; i++) if (s[i] < '0' || s[i] > '9') return false; return s.Length > from; }

        static string Full(string path) { return Path.GetFullPath(path).TrimEnd('\\'); }

        static bool Inside(string path, string dir)
        {
            return path.Equals(dir, StringComparison.OrdinalIgnoreCase) || path.StartsWith(dir + @"\", StringComparison.OrdinalIgnoreCase);
        }

        // `dir` there and empty.
        public static void Empty(string dir)
        {
            if (Directory.Exists(dir)) Directory.Delete(dir, true);
            Directory.CreateDirectory(dir);
        }

        // ---------------------------------------------------------------- the tests (--selftest)

        // Made-up saves in the temp folder: the folder names larp gives (as found on disk), saves found through a renamed
        // folder, a broken newer version, a copy found twice, a folder like a save but not whole, an encrypted one, a
        // .zip with an entry that leads out of its folder, an import that replaces and backs up, and one that fails
        // part-way and puts everything back.
        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0, count = 0;
            Action<string, bool, string> check = delegate (string name, bool ok, string seen)
            {
                count++;
                if (ok) passed++; else failures.Add("saves " + name + (seen != null ? ": got " + seen : ""));
            };
            check("folder names", FolderName("SARC0001") == "SARC0001~f3a9b5e1a0576e49" && FolderName("Player") == "Player~333dc56ddffd8ea0" &&
                  FolderName("SettingsProfileSettings") == "SettingsProfileSettings~0b4e25fca06268d0" && FolderName("a/b.c").StartsWith("a%2Fb%2Ec~", StringComparison.Ordinal),
                  FolderName("SARC0001") + " " + FolderName("a/b.c"));
            string root = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
            try
            {
                string src = Path.Combine(root, "src"), mine = Path.Combine(root, @"mine\saves"), stage = Path.Combine(root, "stage");
                DateTime old = new DateTime(2026, 11, 27, 12, 0, 0, DateTimeKind.Utc), newer = new DateTime(2026, 12, 5, 20, 0, 0, DateTimeKind.Utc);
                // a download's renamed folder, plain
                Fake(Path.Combine(src, @"a\SARC0001~f3a9b5e1a0576e49 (1)\v1"), "SARC0001", "Imported save", 2, false, old);
                // another build's saves folder: an encrypted autosave whose newest version is broken (a blob missing)
                string auto = Path.Combine(src, @"b\saves\0009000000000001\00000000-0000-0000-0000-00007952987a\SARC0015~f3ad35e1a05a7da0");
                Fake(Path.Combine(auto, "v58"), "SARC0015", "(Autosave) Chapter 3", 2, true, newer);
                Fake(Path.Combine(auto, "v59"), "SARC0015", "(Autosave) Chapter 3", 2, true, newer.AddMinutes(5));
                File.Delete(Path.Combine(auto, @"v59\1"));
                // an older copy of the same autosave elsewhere
                Fake(Path.Combine(src, @"c\SARC0015~f3ad35e1a05a7da0\v3"), "SARC0015", "(Autosave) Older", 2, false, old);
                // like a save, not whole; and a folder that only happens to be called v2
                Directory.CreateDirectory(Path.Combine(src, @"d\Broken~0000000000000000\v1"));
                File.WriteAllBytes(Path.Combine(src, @"d\Broken~0000000000000000\v1\0"), new byte[] { 1 });
                Directory.CreateDirectory(Path.Combine(src, @"e\v2\docs"));

                SaveScan scan = Find(src);
                string names = string.Join(",", scan.Found.ConvertAll(delegate (SaveFound f) { return f.Name + "@v" + f.Number + (f.Encrypted ? "!" : ""); }).ToArray());
                check("found", names == "SARC0015@v58!,SARC0001@v1", names);
                check("found twice: the newer", scan.Older == 1 && scan.Found.Count == 2 && scan.Found[0].Display == "(Autosave) Chapter 3", scan.Older + " " + scan.Found.Count);
                check("not whole", scan.Broken.Count == 1 && scan.Broken[0] == "Broken~0000000000000000: v1: its manifest file is missing", string.Join(" | ", scan.Broken.ToArray()));

                // the player's own SARC0015 is replaced and kept in the backups
                Fake(Path.Combine(mine, @"SARC0015~f3ad35e1a05a7da0\v64"), "SARC0015", "(Autosave) Mine", 2, false, newer.AddHours(1));
                Compare(scan, mine);
                check("compared", scan.Found[0].Replaces && scan.Found[0].Yours == "(Autosave) Mine" && !scan.Found[1].Replaces, scan.Found[0].Yours);
                string backup = Path.Combine(root, @"backups\1");
                int replaced = Import(scan.Found, mine, stage, backup);
                check("imported", replaced == 1 && File.Exists(Path.Combine(mine, @"SARC0001~f3a9b5e1a0576e49\v1\manifest")) &&
                      File.Exists(Path.Combine(mine, @"SARC0015~f3ad35e1a05a7da0\v58\1")) && !Directory.Exists(Path.Combine(mine, @"SARC0015~f3ad35e1a05a7da0\v64")) &&
                      File.Exists(Path.Combine(backup, @"SARC0015~f3ad35e1a05a7da0\v64\manifest")) && !Directory.Exists(stage), replaced.ToString(CultureInfo.InvariantCulture));
                List<DirectoryInfo> subs = new List<DirectoryInfo>(new DirectoryInfo(Path.Combine(mine, "SARC0001~f3a9b5e1a0576e49")).EnumerateDirectories());
                string why;
                SaveFound back = Read(Path.Combine(mine, "SARC0001~f3a9b5e1a0576e49"), subs, out why);
                check("reads back", back != null && back.Name == "SARC0001" && back.Bytes == scan.Found[1].Bytes && back.When == scan.Found[1].When, why);
                check("own saves refused", Find(Places.Saves).Own && Find(Path.Combine(Places.Saves, "x")).Own, null);
                SaveScan above = Find(Path.Combine(root, "mine"), mine), wider = Find(root, mine);     // (`wider` holds src and the backup too)
                check("a folder with only own saves in it", above.Own && above.Found.Count == 0 && !wider.Own && wider.Found.Count > 0,
                      above.Own + " " + above.Found.Count + " " + wider.Own + " " + wider.Found.Count);

                // a failure part-way: the backups' place is a file, so the second save's backup can't be made; the first,
                // already moved in, is taken out again and the player's saves are as they were
                Fake(Path.Combine(src, @"f\New~0000\v1"), "NewSave", "New", 1, false, newer);
                SaveScan again = Find(src);
                again.Found.Sort(delegate (SaveFound a, SaveFound b) { return a.Name == b.Name ? 0 : a.Name == "NewSave" ? -1 : b.Name == "NewSave" ? 1 : string.CompareOrdinal(a.Name, b.Name); });
                string blocked = Path.Combine(root, "blocked");
                File.WriteAllText(blocked, "");
                bool threw = false, undone = false;
                try { Import(again.Found, mine, stage, Path.Combine(blocked, "x")); }
                catch (SaveImportFailed e) { threw = true; undone = e.Undone; }
                check("failure undone", threw && undone && !Directory.Exists(Path.Combine(mine, FolderName("NewSave"))) &&
                      File.Exists(Path.Combine(mine, @"SARC0001~f3a9b5e1a0576e49\v1\manifest")) && File.Exists(Path.Combine(mine, @"SARC0015~f3ad35e1a05a7da0\v58\manifest")),
                      threw + " " + undone);

                // a .zip: the save inside found, an entry leading out of its folder left out
                string zip = Path.Combine(root, "saves.zip"), un = Path.Combine(root, "unzipped");
                using (FileStream z = new FileStream(zip, FileMode.Create))
                using (ZipArchive a = new ZipArchive(z, ZipArchiveMode.Create))
                {
                    foreach (string n in new[] { "manifest", "0", "1" })
                    {
                        ZipArchiveEntry e = a.CreateEntry("my saves/SARC0001~f3a9b5e1a0576e49/v1/" + n);
                        using (Stream s = e.Open()) { byte[] b = File.ReadAllBytes(Path.Combine(src, @"a\SARC0001~f3a9b5e1a0576e49 (1)\v1\" + n)); s.Write(b, 0, b.Length); }
                    }
                    using (StreamWriter w = new StreamWriter(a.CreateEntry("../outside.txt").Open())) w.Write("no");
                }
                Unzip(zip, un);
                SaveScan z2 = Find(un);
                check("zip", z2.Found.Count == 1 && z2.Found[0].Name == "SARC0001" && !File.Exists(Path.Combine(root, "outside.txt")), z2.Found.Count.ToString(CultureInfo.InvariantCulture));
                bool bad = false;
                File.WriteAllText(Path.Combine(root, "not.zip"), "not a zip");
                try { Unzip(Path.Combine(root, "not.zip"), un); } catch (InvalidDataException) { bad = true; }
                check("not a zip", bad, null);
                // the player's saves listed, packed into a .zip that Import takes back whole
                List<SaveFound> here = ListInstalled(mine);
                string listed = string.Join(",", here.ConvertAll(delegate (SaveFound f) { return f.Name + "@v" + f.Number; }).ToArray());
                check("listed", listed == "SARC0015@v58,SARC0001@v1" && ListInstalled(Path.Combine(root, "none")).Count == 0, listed);
                string pack = Path.Combine(root, "backup.zip"), back2 = Path.Combine(root, "back2");
                File.WriteAllText(pack, "an older file in the way");
                int packed = BackupZip(mine, pack);
                Unzip(pack, back2);
                SaveScan round = Find(back2);
                string rounded = string.Join(",", round.Found.ConvertAll(delegate (SaveFound f) { return f.Name + "@v" + f.Number + ":" + f.Bytes; }).ToArray());
                check("backed up and found again", packed == 2 && !File.Exists(pack + ".tmp") && round.Broken.Count == 0 &&
                      rounded == "SARC0015@v58:" + here[0].Bytes + ",SARC0001@v1:" + here[1].Bytes &&
                      Directory.Exists(Path.Combine(back2, FolderName("SARC0015") + @"\v58")), packed + " " + rounded);
                bool none = false;
                try { BackupZip(Path.Combine(root, "none"), Path.Combine(root, "empty.zip")); } catch (InvalidOperationException) { none = true; }
                check("nothing to back up", none && !File.Exists(Path.Combine(root, "empty.zip")) && !File.Exists(Path.Combine(root, "empty.zip.tmp")), null);
                string autoFolder = Path.Combine(root, "automatic");
                Directory.CreateDirectory(autoFolder);
                string manual = Path.Combine(autoFolder, "personal.zip");
                File.WriteAllText(manual, "keep");
                AutoSaves.Capture(mine, autoFolder, 2);
                AutoSaves.Capture(mine, autoFolder, 2);
                check("duplicates don't push out old saves", AutoSaves.Files(autoFolder).Count == 1, null);
                for (int seq = 0; seq < 3; seq++)
                {
                    File.AppendAllText(Path.Combine(here[0].Version, "0"), "next");
                    AutoSaves.Capture(mine, autoFolder, 2);
                }
                List<string> kept = AutoSaves.Files(autoFolder);
                check("rotate only our own archives", kept.Count == 2 && File.ReadAllText(manual) == "keep", null);
                Unzip(kept[0], back2);
                check("restore automatic backup", Find(back2).Found.Count == 2, null);
                string damaged = Path.Combine(mine, @"damaged\v1");
                Directory.CreateDirectory(damaged);
                File.WriteAllText(Path.Combine(damaged, "manifest"), "incomplete");
                bool refusedPartial = false;
                try { AutoSaves.Capture(mine, autoFolder, 2); } catch (IOException) { refusedPartial = true; }
                check("partial backup never replaces a good one", refusedPartial && AutoSaves.Files(autoFolder)[0] == kept[0], null);
                File.Delete(Path.Combine(damaged, "manifest"));
                using (FileStream hold = File.OpenRead(pack))
                {
                    try { BackupZip(mine, pack); } catch (IOException) { } catch (UnauthorizedAccessException) { }
                    check("locked backup not lost", File.Exists(pack) && hold.Length > 0, null);
                }

                // the backups: by their names' times, newest first, empty ones and other folders left out; only a
                // backup's own name leads to one
                string bdir = Path.Combine(root, "bk");
                Fake(Path.Combine(bdir, @"20261201-101500\" + FolderName("SARC0001") + @"\v1"), "SARC0001", "One", 1, false, old);
                Fake(Path.Combine(bdir, @"20261205-090000-2\" + FolderName("SARC0002") + @"\v4"), "SARC0002", "Two", 1, false, newer);
                Directory.CreateDirectory(Path.Combine(bdir, "20261206-000000"));
                Fake(Path.Combine(bdir, @"not-a-backup\" + FolderName("SARC0003") + @"\v1"), "SARC0003", "Three", 1, false, newer);
                List<Backup> bl = ListBackups(bdir);
                string bs = string.Join(",", bl.ConvertAll(delegate (Backup b) { return b.Id + ":" + b.Saves.Count + ":" + b.When.ToString("MMdd-HHmm", CultureInfo.InvariantCulture); }).ToArray());
                check("backups listed", bs == "20261205-090000-2:1:1205-0900,20261201-101500:1:1201-1015" && ListBackups(Path.Combine(root, "none")).Count == 0, bs);
                check("backup names", BackupDir(bdir, "20261201-101500") != null && BackupDir(bdir, "20261209-101500") == null && BackupDir(bdir, "..") == null &&
                      BackupDir(bdir, @"..\bk\20261201-101500") == null && BackupDir(bdir, "not-a-backup") == null && BackupDir(bdir, "20261201-101500/..") == null &&
                      BackupDir(bdir, null) == null && IsBackupId(Path.GetFileName(NewBackup())), null);
                SaveScan fromBackup = Find(BackupDir(bdir, "20261205-090000-2"));
                check("a backup found to restore", fromBackup.Found.Count == 1 && fromBackup.Found[0].Name == "SARC0002" && !fromBackup.Own, fromBackup.Found.Count.ToString(CultureInfo.InvariantCulture));

                check("words", Words(new SaveImportFailed("x", true, new IOException("in use", unchecked((int)0x80070020)))).StartsWith("A file is in use", StringComparison.Ordinal) &&
                      Hide(Places.LocalAppData + @"\larpslop") == @"%LOCALAPPDATA%\larpslop", Hide(Places.LocalAppData + @"\larpslop"));
            }
            catch (Exception e) { check("saves", false, e.ToString()); }
            finally { try { Directory.Delete(root, true); } catch (Exception) { } }
            total = count;
            return passed;
        }

        // A made-up version of a save: its manifest and `blobs` files (the first in the title's format, encrypted or not).
        static void Fake(string version, string name, string display, int blobs, bool encrypted, DateTime when)
        {
            Directory.CreateDirectory(version);
            List<string> parts = new List<string> { name, display };
            for (int i = 0; i < blobs; i++) parts.Add(i == 0 ? "Save Game Data" : "Save Game Header");
            using (MemoryStream m = new MemoryStream())
            {
                foreach (string p in parts) { byte[] b = Encoding.UTF8.GetBytes(p); m.Write(BitConverter.GetBytes((uint)b.Length), 0, 4); m.Write(b, 0, b.Length); }
                File.WriteAllBytes(Path.Combine(version, "manifest"), m.ToArray());
            }
            for (int i = 0; i < blobs; i++)
            {
                byte[] data = new byte[i == 0 ? 0x200 : 296];
                if (i == 0) { data[0] = (byte)'A'; data[1] = (byte)'S'; data[2] = (byte)'A'; data[3] = (byte)'V'; if (encrypted) BitConverter.GetBytes(0x180u).CopyTo(data, 0x10); }
                File.WriteAllBytes(Path.Combine(version, i.ToString(CultureInfo.InvariantCulture)), data);
                File.SetLastWriteTimeUtc(Path.Combine(version, i.ToString(CultureInfo.InvariantCulture)), when);
            }
            File.SetLastWriteTimeUtc(Path.Combine(version, "manifest"), when);
        }
    }
}
