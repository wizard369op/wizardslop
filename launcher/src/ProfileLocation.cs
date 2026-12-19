// A regular install can select a data directory on another drive. The default
// profile remains an independent backup. Test launches never consult the selector.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace LarpSlop
{
    static class ProfileLocation
    {
        const string Selector = "larpslop-profile.txt";
        const string Identity = ".larpslop-profile-id";
        const string Folder = "LARPSLOP Profile";
        static readonly StringComparer Same = StringComparer.OrdinalIgnoreCase;

        static void Plain(string path)
        {
            if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
                throw new IOException("The profile or destination contains a link. Choose a local folder without links.");
        }

        static string LocalFolder(string path)
        {
            if (string.IsNullOrEmpty(path) || path.Length < 3 || path[1] != ':' || path[2] != '\\' ||
                !Same.Equals(Path.GetFullPath(path), path) || path.IndexOf(':', 2) >= 0)
                throw new IOException("Choose a local drive and an ordinary folder.");
            DriveType drive = new DriveInfo(Path.GetPathRoot(path)).DriveType;
            if (drive != DriveType.Fixed && drive != DriveType.Removable)
                throw new IOException("Connect the drive and choose a local folder.");
            for (DirectoryInfo d = new DirectoryInfo(path); d != null; d = d.Parent) Plain(d.FullName);
            return CacheMove.Real(path);
        }

        static string ReadSmall(string file)
        {
            Plain(file);
            using (FileStream input = File.OpenRead(file))
            {
                if (input.Length > 4096) throw new IOException("The profile selection is damaged.");
                using (StreamReader r = new StreamReader(input, Encoding.UTF8)) return r.ReadToEnd();
            }
        }

        // Only a missing selector means first use. A missing drive or a different
        // volume at the same letter must never silently start a second save history.
        internal static string Resolve(string local)
        {
            string selector = Path.Combine(local, Selector), marker;
            try { marker = ReadSmall(selector); }
            catch (FileNotFoundException) { return Path.Combine(local, "larpslop"); }
            string[] parts = marker.Split('\n');
            Guid id;
            if (parts.Length != 2 || !Guid.TryParseExact(parts[0], "N", out id) || !Same.Equals(Path.GetFileName(parts[1]), Folder))
                throw new IOException("The profile selection is damaged. Restore " + selector + " from backup.");
            string path = parts[1];
            LocalFolder(path);
            Plain(Path.Combine(path, "settings.json"));
            if (ReadSmall(Path.Combine(path, Identity)) != parts[0])
                throw new IOException("The expected profile was not found in " + path + ".");
            return path;
        }

        static bool Overlap(string a, string b) { return CacheMove.Within(a, b) || CacheMove.Within(b, a); }

        internal static string Destination(string home, string parent, string cache, string install, string game)
        {
            string source = LocalFolder(home), root = LocalFolder(parent);
            string dest = Path.Combine(root, Folder);
            if (Overlap(dest, source) || Places.LarpTree(dest) != null || CacheMove.Within(CacheMove.Real(install), source))
                throw new IOException("Choose a folder outside the current profile and source tree.");
            string binaries = CacheMove.Real(install);
            if (CacheMove.Within(binaries, dest) ||
                (CacheMove.Within(dest, binaries) && !Same.Equals(root, binaries)))
                throw new IOException("Choose the launcher folder itself or a folder outside it.");
            if (!string.IsNullOrEmpty(game) && Overlap(dest, CacheMove.Real(game)))
                throw new IOException("Choose a location outside the game files.");
            string storage = CacheMove.Real(cache);
            if (Overlap(dest, storage) || Overlap(source, storage))
                throw new IOException("Keep the shader and pipeline caches separate. Move them first in Settings → Advanced → Caches.");
            if (Directory.Exists(dest) || File.Exists(dest))
                throw new IOException("A folder or file named " + Folder + " is already there. Choose another location.");
            return dest;
        }

        static void WriteNew(string path, string value)
        {
            byte[] data = Encoding.UTF8.GetBytes(value);
            using (FileStream f = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                f.Write(data, 0, data.Length);
                f.Flush(true);
            }
        }

        static void CopyTree(string from, string to, bool top)
        {
            Plain(from);
            Plain(to);
            foreach (FileSystemInfo item in new DirectoryInfo(from).GetFileSystemInfos())
            {
                // WebView2 recreates its browser data. Update downloads and an old
                // selector identity are specific to the previous location.
                if (top && (Same.Equals(item.Name, "webview") || Same.Equals(item.Name, "updates") ||
                    Same.Equals(item.Name, Identity) || Same.Equals(item.Name, "settings.json.tmp"))) continue;
                Plain(item.FullName);
                string next = Path.Combine(to, item.Name);
                if (item is DirectoryInfo)
                {
                    Directory.CreateDirectory(next);
                    CopyTree(item.FullName, next, false);
                }
                else
                {
                    using (FileStream input = File.OpenRead(item.FullName))
                    using (SHA256 hash = SHA256.Create())
                    {
                        using (FileStream output = new FileStream(next, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                        {
                            input.CopyTo(output);
                            output.Flush(true);
                        }
                        input.Position = 0;
                        using (FileStream check = File.OpenRead(next))
                            if (input.Length != check.Length || !hash.ComputeHash(input).SequenceEqual(hash.ComputeHash(check)))
                                throw new IOException("A copied file did not match the original.");
                    }
                    File.SetLastWriteTimeUtc(next, item.LastWriteTimeUtc);
                }
            }
        }

        // Called after the window has saved settings and closed, with the launcher
        // mutex still held. Never remove or replace anything in the old profile.
        internal static void Copy(string local, string home, string parent, string cache, string install, string game)
        {
            if (!Same.Equals(Resolve(local), home) || !File.Exists(Path.Combine(home, "settings.json")))
                throw new IOException("Check the original profile and settings before copying again.");
            string to = Destination(home, parent, cache, install, game);
            string id = Guid.NewGuid().ToString("N");
            string staging = to + ".copy-" + id;
            Directory.CreateDirectory(staging);
            try
            {
                CopyTree(home, staging, true);
                WriteNew(Path.Combine(staging, Identity), id);
                Directory.Move(staging, to);
                string selector = Path.Combine(local, Selector), temp = selector + "." + id;
                WriteNew(temp, id + "\n" + to);
                if (Same.Equals(home, Path.Combine(local, "larpslop"))) File.Move(temp, selector);
                else File.Replace(temp, selector, null);
            }
            catch (Exception e)
            {
                // A partial folder may hold player data. Never recursively delete
                // a destination tree or a folder supplied by the picker.
                throw new IOException(e.Message + "\nCheck the unused copy in " + (Directory.Exists(staging) ? staging : to) + ".", e);
            }
        }

        public static int SelfTest(List<string> failures, out int total)
        {
            int n = 0, passed = 0;
            Action<string, bool> check = delegate(string name, bool ok) { n++; if (ok) passed++; else failures.Add("profile " + name); };
            Action<string, Action> rejects = delegate(string name, Action test)
            {
                try { test(); check(name, false); } catch (IOException) { check(name, true); }
            };
            try
            {
                if (Program.TestHome == null) throw new Exception("Temporary profile required");
                string local = Path.Combine(Program.TestHome, "profile-tests");
                Directory.CreateDirectory(local);
                string old = Resolve(local), install = Path.Combine(local, "app"), cache = Path.Combine(local, "cache");
                check("default", old == Path.Combine(local, "larpslop"));
                Directory.CreateDirectory(install);
                Directory.CreateDirectory(cache);
                string[] files = { "settings.json", @"data\title\saves\slot", @"data\title\settings.ini", @"logs\session.log",
                                   @"save-backups\slot.zip", @"automatic-backups\slot.zip", @"webview\temp", @"updates\temp" };
                foreach (string name in files)
                {
                    string path = Path.Combine(old, name);
                    Directory.CreateDirectory(Path.GetDirectoryName(path));
                    WriteNew(path, name);
                }
                rejects("inside profile", delegate { Destination(old, old, cache, install, null); });
                rejects("inside cache", delegate { Destination(old, cache, cache, install, null); });
                rejects("inside game", delegate { Destination(old, install, cache, install, install); });
                string nested = Directory.CreateDirectory(Path.Combine(install, "bin")).FullName;
                rejects("inside program subfolder", delegate { Destination(old, nested, cache, install, null); });
                string locked = Directory.CreateDirectory(Path.Combine(local, "locked")).FullName;
                using (File.Open(Path.Combine(old, files[1]), FileMode.Open, FileAccess.Read, FileShare.None))
                    rejects("locked save", delegate { Copy(local, old, locked, cache, install, null); });
                check("failed copy never selected", Resolve(local) == old && !Directory.Exists(Path.Combine(locked, Folder)));
                Copy(local, old, install, cache, install, null);
                string moved = Resolve(local);
                check("beside launcher", moved == Path.Combine(install, Folder));
                foreach (string file in files.Take(6))
                    check(file, File.ReadAllText(Path.Combine(moved, file)) == file && File.ReadAllText(Path.Combine(old, file)) == file);
                check("fresh browser and update data", !Directory.Exists(Path.Combine(moved, "webview")) && !Directory.Exists(Path.Combine(moved, "updates")));
                string other = Directory.CreateDirectory(Path.Combine(local, "second")).FullName;
                string reserved = Directory.CreateDirectory(Path.Combine(other, Folder)).FullName;
                rejects("existing destination", delegate { Copy(local, moved, other, cache, install, null); });
                check("failure keeps selection", Resolve(local) == moved);
                Directory.Delete(reserved);
                Copy(local, moved, other, cache, install, null);
                check("second selection", Resolve(local) == reserved);
                string aside = reserved + ".offline";
                Directory.Move(reserved, aside);
                rejects("missing drive", delegate { Resolve(local); });
                Directory.CreateDirectory(reserved);
                WriteNew(Path.Combine(reserved, Identity), Guid.NewGuid().ToString("N"));
                WriteNew(Path.Combine(reserved, "settings.json"), "{}");
                rejects("wrong profile", delegate { Resolve(local); });
            }
            catch (Exception e) { check(e.ToString(), false); }
            total = n;
            return passed;
        }
    }
}
