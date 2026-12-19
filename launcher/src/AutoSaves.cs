// Automatic save archives are kept apart from both manual ZIPs and the backups made during imports.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text.RegularExpressions;

namespace LarpSlop
{
    static class AutoSaves
    {
        public static readonly string Folder = Path.Combine(Places.Home, "automatic-backups");
        static readonly Regex Name = new Regex(@"^auto-\d{8}-\d{13}-[a-f0-9]{8}\.zip\z", RegexOptions.CultureInvariant);
        const string Stamp = "yyyyMMdd-HHmmssfffffff";

        // What the last automatic backup that failed said (Before's text, for the page beside Play's refusal); null once
        // one is made, or with backups off.
        static volatile string failure;
        public static string Failure { get { return failure; } }

        // A backup refused for a reason the player can act on: its text is said as it is.
        sealed class Refused : IOException
        {
            public Refused(string text, Exception inner) : base(text, inner) { }
        }

        public static int Keep(Store store)
        {
            int n;
            return int.TryParse(store.Text("auto_backups", "0"), out n) && (n == 3 || n == 5 || n == 10) ? n : 0;
        }

        public static List<string> Files(string folder)
        {
            List<string> files = new List<string>();
            if (Directory.Exists(folder))
                foreach (string file in Directory.GetFiles(folder, "auto-*.zip"))
                    if (Name.IsMatch(Path.GetFileName(file))) files.Add(file);
            // FAT timestamps alone can tie for several successive backups.
            files.Sort(delegate(string a, string b) { return string.CompareOrdinal(b, a); });
            return files;
        }

        public static string Before(int keep) { return Before(SaveImport.Root, Folder, keep); }

        public static string Before(string root, string folder, int keep)
        {
            if (keep == 0) { failure = null; return null; }
            try { Capture(root, folder, keep); failure = null; return null; }
            catch (Exception e)
            {
                LauncherLog.Write("automatic backup: " + e.Message);
                string said = "Automatic backup failed. " + (e is Refused ? e.Message : SaveImport.Words(e)) + " Check Settings → Game → Automatic backups before retrying.";
                failure = said;
                return said;
            }
        }

        public static void Capture(string root, string folder, int keep)
        {
            if (keep <= 0 || !Directory.Exists(root)) return;
            List<SaveFound> saves;
            try { saves = SaveImport.ListInstalled(root, true); }
            catch (IOException e)
            {
                string damaged = Damaged(root);
                if (damaged == null) throw;
                throw new Refused(damaged, e);
            }
            // No whole save, nothing to back up: a folder that is no save (the v1.new a game stopped during its first save
            // leaves, which larp removes at its next start) is not one. A save with no whole version is refused above.
            if (saves.Count == 0) return;
            Directory.CreateDirectory(folder);
            List<string> previous = Files(folder);
            // Names sort by time. After the clock went back, one tick past the newest backup's time keeps the new one first.
            DateTime now = DateTime.UtcNow, newest;
            if (previous.Count > 0 && DateTime.TryParseExact(Path.GetFileName(previous[0]).Substring(5, Stamp.Length), Stamp, CultureInfo.InvariantCulture,
                    DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal, out newest) && now <= newest && newest < DateTime.MaxValue)
                now = newest.AddTicks(1);
            string name = "auto-" + now.ToString(Stamp, CultureInfo.InvariantCulture) + "-" +
                          Guid.NewGuid().ToString("N").Substring(0, 8) + ".zip";
            string file = Path.Combine(folder, name);
            SaveImport.BackupZip(root, file, saves);
            // The ZIP preserves the original file times, so repeated launches of unchanged
            // saves do not use up the entire rotation. Only prune after the new ZIP commits.
            bool duplicate = previous.Count > 0 && Same(previous[0], file);
            if (duplicate) File.Delete(file);
            for (int i = duplicate ? keep : keep - 1; i < previous.Count; i++)
                try { File.Delete(previous[i]); } catch (Exception e) { LauncherLog.Write("backup retention: " + e.Message); }
        }

        // The first save in `root` with no whole version, as the player is told of it; null when there is none (the
        // listing failed for another reason).
        static string Damaged(string root)
        {
            try
            {
                foreach (DirectoryInfo d in new DirectoryInfo(root).EnumerateDirectories())
                {
                    if ((d.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                    string why;
                    if (SaveImport.Read(d.FullName, new List<DirectoryInfo>(d.EnumerateDirectories()), out why) == null && why != null)
                        return "The save in " + Places.Short(d.FullName) + " has no complete version (" + why + ").";
                }
            }
            catch (Exception) { }
            return null;
        }

        static bool Same(string a, string b)
        {
            using (FileStream left = File.OpenRead(a))
            using (FileStream right = File.OpenRead(b))
            {
                if (left.Length != right.Length) return false;
                byte[] x = new byte[65536], y = new byte[65536];
                int n;
                while ((n = left.Read(x, 0, x.Length)) > 0)
                {
                    if (right.Read(y, 0, n) != n) return false;
                    for (int i = 0; i < n; i++) if (x[i] != y[i]) return false;
                }
                return true;
            }
        }
    }
}
