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

        public static string Before(int keep)
        {
            if (keep == 0) return null;
            try { Capture(SaveImport.Root, Folder, keep); return null; }
            catch (Exception e)
            {
                LauncherLog.Write("automatic backup: " + e.Message);
                return "Automatic backup failed. " + SaveImport.Words(e) + " Check Settings → Game → Automatic backups before retrying.";
            }
        }

        public static void Capture(string root, string folder, int keep)
        {
            if (keep <= 0 || !Directory.Exists(root)) return;
            List<SaveFound> saves = SaveImport.ListInstalled(root, true);
            if (saves.Count == 0)
            {
                if (Directory.GetDirectories(root).Length > 0) throw new IOException("No complete save was readable.");
                return;
            }
            Directory.CreateDirectory(folder);
            List<string> previous = Files(folder);
            string name = "auto-" + DateTime.UtcNow.ToString("yyyyMMdd-HHmmssfffffff", CultureInfo.InvariantCulture) + "-" +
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
