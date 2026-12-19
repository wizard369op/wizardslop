// LARPSLOP launcher: where things are, what is remembered, and how larp.exe is started and followed.
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
//
// The game runs as `larp.exe run "<game dir>\game_scarlett_master.exe" --execute --console series-x` (series-s when the
// player picked the Series S: Switches.ConsoleOf), in larp.exe's folder. Switches.ForRun writes its environment: the
// launcher's settings as larp's LARP_ switches (larp lists every one in crates\larp-gpu\src\catalog.rs), then the Extra
// switches. Run reads both of larp's pipes to their end (a
// reader that stops would stall the title) and follows a larp.exe that starts itself again: the title can restart
// itself, and larp then starts a new larp.exe that inherits the pipes and ends the old one with code 0
// (crates\larp-hle\src\modules\lifecycle.rs, relaunch).
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using System.Xml;

namespace LarpSlop
{
    static class Places
    {
        public static readonly string LocalAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        static Places() { } // initialized only after --selftest has selected its temporary profile
        public static readonly string Home = Program.TestHome ?? (Program.PrivateTest ?
            Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "TestProfile") : Program.ProfileHome ?? Path.Combine(LocalAppData, "larpslop"));
        public static readonly string SettingsFile = Path.Combine(Home, "settings.json");
        public static readonly string Logs = Path.Combine(Home, "logs");
        public static readonly string WebViewData = Path.Combine(Home, "webview");                // the page's browser data
        public static readonly string Data = Path.Combine(Home, "data");                          // LARP_DATA_DIR
        // larp's own default for LARP_CACHE_DIR (crates\larp-core\src\config.rs, default_dir)
        public static readonly string DefaultCache = Program.PrivateTest || Program.TestHome != null ? Path.Combine(Home, "cache") : Path.Combine(LocalAppData, @"larp\cache");
        // the game's title id: larp keeps its saves in <data>\<title id>\saves and its crash log in <data>\<title id>
        public const string TitleId = "7952987A";
        public static readonly string Saves = Path.Combine(Data, TitleId + @"\saves");

        // A path as the window shows it: %LOCALAPPDATA% and %USERPROFILE% in place of the folders they name, so a
        // screenshot in a bug report carries no user name.
        public static string Short(string path)
        {
            if (string.IsNullOrEmpty(path)) return "";
            string profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            if (Under(path, LocalAppData)) return "%LOCALAPPDATA%" + path.Substring(LocalAppData.Length);
            if (Under(path, profile)) return "%USERPROFILE%" + path.Substring(profile.Length);
            return path;
        }

        // Whether `path` is `folder` or inside it, by whole folder names (C:\Users\Samantha is not under C:\Users\Sam).
        static bool Under(string path, string folder)
        {
            if (string.IsNullOrEmpty(folder) || !path.StartsWith(folder, StringComparison.OrdinalIgnoreCase)) return false;
            return path.Length == folder.Length || path[folder.Length] == '\\' || path[folder.Length] == '/' || folder.EndsWith("\\", StringComparison.Ordinal);
        }

        // A path's drive as "C:", or "" (a network path, or none).
        public static string DriveOf(string path)
        {
            try
            {
                string root = Path.GetPathRoot(Path.GetFullPath(path)) ?? "";
                return root.Length >= 2 && root[1] == ':' ? root.Substring(0, 2).ToUpperInvariant() : "";
            }
            catch (Exception) { return ""; }
        }

        public static long FreeBytes(string path)
        {
            try { return new DriveInfo(Path.GetPathRoot(Path.GetFullPath(path))).AvailableFreeSpace; }
            catch (Exception) { return -1; }
        }

        // larp refuses to write inside its own source tree: a folder with a `.larp-root` file in it or in any folder
        // above it (crates\larp-core\src\policy.rs). The folder with that file, or null.
        public static string LarpTree(string path)
        {
            try
            {
                string at = Path.GetFullPath(path);
                while (!string.IsNullOrEmpty(at))
                {
                    if (File.Exists(Path.Combine(at, ".larp-root"))) return at;
                    string up = Path.GetDirectoryName(at);
                    if (up == null || up == at) break;
                    at = up;
                }
            }
            catch (Exception) { }
            return null;
        }

        // Whether a folder exists and holds anything.
        public static bool HasAny(string dir)
        {
            try
            {
                if (!Directory.Exists(dir)) return false;
                using (IEnumerator<string> e = Directory.EnumerateFileSystemEntries(dir).GetEnumerator()) return e.MoveNext();
            }
            catch (Exception) { return false; }
        }
    }

    // What an earlier launcher of the game left in %LOCALAPPDATA%\victory: the player's saves and the game's
    // executable. Read only: nothing there is moved or changed.
    static class Earlier
    {
        public static readonly string Home = Path.Combine(Places.LocalAppData, "victory");
        public static readonly string Saves = Path.Combine(Home, @"wizardalpha-data\" + Places.TitleId + @"\saves");
        static readonly string GameFile = Path.Combine(Home, "wizardalpha.json");

        // The game's executable that launcher ran ({"exe": ...}), when it still exists; else null.
        public static string GameExe()
        {
            try
            {
                if (!File.Exists(GameFile)) return null;
                object exe;
                string path = Json.Read(File.ReadAllText(GameFile, Encoding.UTF8)).TryGetValue("exe", out exe) ? exe as string : null;
                return !string.IsNullOrEmpty(path) && File.Exists(path) ? path : null;
            }
            catch (Exception) { return null; }
        }
    }

    static class Json
    {
        static readonly JavaScriptSerializer serializer = new JavaScriptSerializer { MaxJsonLength = int.MaxValue, RecursionLimit = 64 };
        public static string Write(object o) { return serializer.Serialize(o); }
        public static Dictionary<string, object> Read(string text)
        {
            try { return serializer.Deserialize<Dictionary<string, object>>(text) ?? new Dictionary<string, object>(); }
            catch (Exception) { return new Dictionary<string, object>(); }
        }
    }

    // The launcher's settings (settings.json), the game's executable among them.
    class Store
    {
        Dictionary<string, object> values = new Dictionary<string, object>();
        Dictionary<string, object> committed = new Dictionary<string, object>();
        public string LastError { get; private set; }
        bool unreadable;

        public static Store Load()
        {
            Store s = new Store();
            try
            {
                if (File.Exists(Places.SettingsFile))
                {
                    // (shared for writing and deleting, so a save on another thread is never refused because this read overlaps it)
                    string json;
                    using (FileStream f = new FileStream(Places.SettingsFile, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                    using (StreamReader r = new StreamReader(f, Encoding.UTF8, true))
                        json = r.ReadToEnd();
                    s.values = Json.Read(json);
                    if (s.values.Count == 0 && !Regex.IsMatch(json, @"^\s*\{\s*\}\s*$"))
                    {
                        if (!CutOff(json)) throw new IOException("The settings file could not be read.");
                        // What a write cut off by a power cut leaves: kept under another name, never deleted, and the
                        // launcher starts from its defaults (a file that fails to move leaves the launcher as below).
                        string aside = SetAside();
                        s.values = new Dictionary<string, object>();
                        LauncherLog.Write("settings read: settings.json was empty or cut off, kept as " + Path.GetFileName(aside) + "; the launcher starts from its defaults");
                    }
                }
            }
            catch (Exception e)
            {
                s.unreadable = true;
                s.LastError = "Can’t read settings.json in " + Places.Short(Places.Home) + ". Check the file, then open LARPSLOP again.";
                LauncherLog.Write("settings read: " + e.Message);
            }
            s.committed = new Dictionary<string, object>(s.values);
            return s;
        }

        // A settings file that is nothing, NULs, or the start of an object that never closes (its first "{" has no "}"
        // outside strings). A whole object that does not read, with anything after it or in it (a hand edit), is left
        // where it is.
        static bool CutOff(string text)
        {
            if (text.IndexOf('\0') >= 0) return true;
            string t = text.Trim();
            if (t.Length == 0) return true;
            if (t[0] != '{') return false;
            int depth = 0;
            bool quoted = false, escaped = false;
            foreach (char c in t)
            {
                if (quoted)
                {
                    if (escaped) escaped = false;
                    else if (c == '\\') escaped = true;
                    else if (c == '"') quoted = false;
                }
                else if (c == '"') quoted = true;
                else if (c == '{' || c == '[') depth++;
                else if ((c == '}' || c == ']') && --depth == 0) return false;
            }
            return true;
        }

        // settings.json renamed to settings.json.<UTC time>.bad (-2, -3 ... when that is taken); the new name.
        static string SetAside()
        {
            string stamp = DateTime.UtcNow.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture);
            string aside = Places.SettingsFile + "." + stamp + ".bad";
            for (int i = 2; File.Exists(aside); i++) aside = Places.SettingsFile + "." + stamp + "-" + i.ToString(CultureInfo.InvariantCulture) + ".bad";
            File.Move(Places.SettingsFile, aside);
            return aside;
        }

        public Store Copy()
        {
            Store s = new Store();
            s.values = new Dictionary<string, object>(values);
            s.committed = new Dictionary<string, object>(committed);
            s.unreadable = unreadable;
            s.LastError = LastError;
            return s;
        }

        // Only a successful replacement commits a setting. A later window resize must
        // never silently reapply a choice the player was told had failed.
        public bool Save()
        {
            string tmp = Places.SettingsFile + ".tmp";
            bool written = false;
            try
            {
                if (unreadable) { values = new Dictionary<string, object>(committed); return false; }
                Directory.CreateDirectory(Places.Home);
                // on the disk before it takes the old file's place, so a power cut leaves the old settings or the new
                byte[] bytes = new UTF8Encoding(false).GetBytes(Json.Write(values));
                using (FileStream f = new FileStream(tmp, FileMode.Create, FileAccess.Write, FileShare.None))
                {
                    f.Write(bytes, 0, bytes.Length);
                    f.Flush(true);
                }
                written = true;
                if (File.Exists(Places.SettingsFile)) File.Replace(tmp, Places.SettingsFile, null);
                else File.Move(tmp, Places.SettingsFile);
                LastError = null;
                committed = new Dictionary<string, object>(values);
                return true;
            }
            catch (Exception e)
            {
                // A replace that failed half-way can leave no settings.json and the new one, whole, under its temporary
                // name (ReplaceFile's ERROR_UNABLE_TO_MOVE_REPLACEMENT): it is put in place.
                if (written && !File.Exists(Places.SettingsFile) && File.Exists(tmp))
                {
                    try
                    {
                        File.Move(tmp, Places.SettingsFile);
                        LauncherLog.Write("settings write: " + e.Message + "; the new file was put in place");
                        LastError = null;
                        committed = new Dictionary<string, object>(values);
                        return true;
                    }
                    catch (Exception) { }
                }
                values = new Dictionary<string, object>(committed);
                LastError = "Couldn’t save the change. Check free space and write access to settings.json.";
                LauncherLog.Write("settings write: " + e.Message);
                try { File.Delete(tmp); } catch (Exception) { }
                return false;
            }
        }

        public object Raw(string key) { object v; return values.TryGetValue(key, out v) ? v : null; }
        public string Text(string key, string otherwise) { object v = Raw(key); return v == null ? otherwise : Convert.ToString(v, CultureInfo.InvariantCulture); }
        public bool Flag(string key, bool otherwise) { object v = Raw(key); return v is bool ? (bool)v : otherwise; }
        public double Number(string key, double otherwise)
        {
            object v = Raw(key);
            if (v == null) return otherwise;
            try { return Convert.ToDouble(v, CultureInfo.InvariantCulture); } catch (Exception) { return otherwise; }
        }
        public void Set(string key, object value) { if (value == null) values.Remove(key); else values[key] = value; }

        // The game's executable (the store's "exe"), or null.
        public string GameExe() { string exe = Text("exe", ""); return exe.Length > 0 ? exe : null; }
    }

    // The release's files: larpslop.exe beside larp.exe (a staged LARPSLOP folder), or in <target>\launcher beside
    // <target>\release\larp.exe (built from the source). A save shipped with the release is in `saves` beside the
    // launcher.
    class Release
    {
        public string Root, Larp, Saves;          // larp.exe's folder, larp.exe, the shipped save's folder

        public static Release Find(string here)
        {
            string[] tries = {
                Path.Combine(here, "larp.exe"),
                Path.GetFullPath(Path.Combine(here, @"..\release\larp.exe")),
            };
            foreach (string t in tries)
            {
                if (!File.Exists(t)) continue;
                Release r = new Release();
                r.Larp = t;
                r.Root = Path.GetDirectoryName(t);
                r.Saves = Path.Combine(here, "saves");
                return r;
            }
            return null;
        }

        // The Agility SDK runtime larp's device is made with: D3D12\D3D12Core.dll beside larp.exe
        // (apps\larp\src\agility.rs: D3D12SDKPath ".\D3D12\"). Without it larp makes no device.
        public string D3D12Core { get { return Path.Combine(Root, @"D3D12\D3D12Core.dll"); } }

        // larp's own search for the replacement shaders (crates\larp-gpu\src\shader_replace.rs, folder): the folder
        // LARP_SHADER_REPLACE names (the launcher passes its own on), else the first that exists of
        // <larp's folder>\shader-replace and <larp's folder>\..\..\shader-replace. Null when there is none.
        public string ShaderReplace()
        {
            string named = Environment.GetEnvironmentVariable("LARP_SHADER_REPLACE");
            if (!string.IsNullOrEmpty(named)) return Directory.Exists(named) ? named : null;
            string beside = Path.Combine(Root, "shader-replace");
            if (Directory.Exists(beside)) return beside;
            DirectoryInfo up = Directory.GetParent(Root);
            if (up != null && up.Parent != null)
            {
                string tree = Path.Combine(up.Parent.FullName, "shader-replace");
                if (Directory.Exists(tree)) return tree;
            }
            return null;
        }

        // What larp needs beside it that is not there: "D3D12\D3D12Core.dll", "shader-replace".
        public List<string> Missing()
        {
            List<string> missing = new List<string>();
            if (!File.Exists(D3D12Core)) missing.Add(@"D3D12\D3D12Core.dll");
            if (ShaderReplace() == null) missing.Add("shader-replace");
            return missing;
        }

        // The last Knows could not read larp.exe (an antivirus holding it, a read denied): its answer, every switch
        // unknown, is not this build's, so it is worth asking again.
        public volatile bool KnowsUnread;

        // Switches this build of larp.exe knows (an older build may lack one): their names are in the program.
        public Dictionary<string, bool> Knows(params string[] names)
        {
            Dictionary<string, bool> found = new Dictionary<string, bool>();
            foreach (string n in names) found[n] = false;
            KnowsUnread = false;
            try
            {
                byte[][] needles = new byte[names.Length][];
                for (int i = 0; i < names.Length; i++) needles[i] = Encoding.ASCII.GetBytes(names[i]);
                byte[] buf = new byte[4 << 20];
                int keep = 64, have = 0;
                using (FileStream f = File.OpenRead(Larp))
                {
                    while (true)
                    {
                        int got = f.Read(buf, have, buf.Length - have);
                        if (got <= 0) break;
                        int end = have + got;
                        for (int i = 0; i < names.Length; i++) if (!found[names[i]] && IndexOf(buf, end, needles[i]) >= 0) found[names[i]] = true;
                        have = Math.Min(keep, end);
                        Buffer.BlockCopy(buf, end - have, buf, 0, have);
                    }
                }
            }
            catch (Exception e)
            {
                // (called on a pool thread at the start, where an exception would end the launcher)
                KnowsUnread = true;
                LauncherLog.Write("larp.exe could not be read for the switches it knows: " + e.Message);
            }
            return found;
        }

        static int IndexOf(byte[] hay, int length, byte[] needle)
        {
            for (int i = 0; i + needle.Length <= length; i++)
            {
                if (hay[i] != needle[0]) continue;
                int j = 1;
                while (j < needle.Length && hay[i + j] == needle[j]) j++;
                if (j == needle.Length) return i;
            }
            return -1;
        }
    }

    // The player's copy: its folder, and its version from its own MicrosoftGame.Config. Nothing of it is shipped, and
    // the launcher reads no title, text or picture from it.
    class GameInfo
    {
        public string Exe, Dir, Version = "";

        public static string FindExe(string folder)
        {
            if (string.IsNullOrEmpty(folder) || !Directory.Exists(folder)) return null;
            string here = Path.Combine(folder, "game_scarlett_master.exe");
            if (File.Exists(here)) return here;
            string[] subs = Folders(folder);
            foreach (string sub in subs)
            {
                string one = Path.Combine(sub, "game_scarlett_master.exe");
                if (File.Exists(one)) return one;
            }
            foreach (string sub in subs)
                foreach (string sub2 in Folders(sub))
                {
                    string two = Path.Combine(sub2, "game_scarlett_master.exe");
                    if (File.Exists(two)) return two;
                }
            return null;
        }

        // The folders in `dir`; none when it cannot be listed (access denied, a path too long), so the search goes on
        // with the next.
        static string[] Folders(string dir)
        {
            try { return Directory.GetDirectories(dir); }
            catch (Exception) { return new string[0]; }
        }

        public static GameInfo Read(string exe)
        {
            if (string.IsNullOrEmpty(exe) || !File.Exists(exe)) return null;
            GameInfo g = new GameInfo();
            g.Exe = exe;
            g.Dir = Path.GetDirectoryName(exe);
            try
            {
                string config = Path.Combine(g.Dir, "MicrosoftGame.Config");
                if (File.Exists(config))
                {
                    XmlDocument doc = new XmlDocument();
                    doc.XmlResolver = null;
                    doc.Load(config);
                    foreach (XmlElement e in doc.GetElementsByTagName("*"))
                        if (e.LocalName == "Identity" && g.Version.Length == 0) g.Version = e.GetAttribute("Version");
                }
            }
            catch (Exception) { }
            // "1.0.2.0" style versions: the last part is the package's revision, shown as given.
            return g;
        }
    }

    static class Switches
    {
        // Kept from the launcher's own environment: where files larp loads are (catalog.rs: SHADER_REPLACE, SDL_PATH,
        // FSR_PATH, DLSS_PATH). Every other LARP_ switch the launcher was started with is left out of the run.
        public static readonly string[] Kept = { "LARP_SHADER_REPLACE", "LARP_SDL_PATH", "LARP_FSR_PATH", "LARP_DLSS_PATH", "LARP_XESS_PATH" };

        // The count of pipelines made said in the log once a second (make.rs, says_progress): what the launcher's
        // "Compiling pipelines" bar reads. Set only for a larp.exe that has the name in it.
        public const string Progress = "LARP_PIPELINE_PROGRESS";

        // The output sizes larp takes for LARP_RESOLUTION besides the title's own 3840x2160 (crates\larp-game\src\
        // settings.rs, the resolution setting); the launcher sets it only for one of these.
        public static readonly string[] Resolutions = { "2560x1440", "1920x1080", "1664x936", "1280x720" };

        // Settings, Display, Native ultrawide (opt-in, Series X only; store key "native_ultrawide"): the ultrawide sizes
        // larp takes for LARP_RESOLUTION with LARP_NATIVE_ULTRAWIDE=1 (crates\larp-gpu\src\ultrawide.rs, SIZES). The game
        // then draws at the screen's own shape, its interface kept 16:9 in the middle; larp fills the screen with it only
        // once DLSS, FSR or XeSS shows the picture is native, else it keeps its shape between bars. larp refuses it for
        // any other build than the retail one (the run keeps the game's own size). Off, or as a Series S: no switch, and a
        // stored ultrawide size is the game's own.
        public const string NativeUltrawide = "LARP_NATIVE_ULTRAWIDE";
        public static readonly string[] UltrawideResolutions = { "3440x1440", "5120x1440", "3840x1200" };
        public static bool NativeUltrawideOn(Store store)
        {
            return Catalog.Find(NativeUltrawide) != null && store.Flag("native_ultrawide", false) && ConsoleOf(store) == SeriesX;
        }

        // The console the title runs as (larp.exe run --console, apps\larp\src\main.rs): the Series X unless the player
        // picked the Series S (the store's "console"). The title gives a Series S its lighter settings (a 1920x1080
        // output, its own FidelityFX upscaler), and larp gives it 7.6 GB of title memory in place of 13.5
        // (crates\larp-gpu\src\console.rs). Not part of the shader cache's key.
        public const string SeriesX = "series-x", SeriesS = "series-s";
        public static string ConsoleOf(Store store) { return store.Text("console", "") == SeriesS ? SeriesS : SeriesX; }

        // Whether a Series S can draw here: null when it can, else why not (said on the page and in the log). The title
        // gives a Series S its own FidelityFX upscaler, which larp answers with the upscaler LARP_UPSCALER asks for, by
        // default DLSS where it is ready, else FSR (crates\larp-gpu\src\dlss.rs, upscaler). With neither the console's
        // own FidelityFX runs, whose compute shaders have no PC form: the world draws black. FSR: AMD's loader in the
        // folder LARP_FSR_PATH names, else in the first of fsr\ beside larp.exe (LARPSLOP ships it there), larp.exe's
        // folder and the game's (crates\larp-gpu\src\ffx.rs, loader_path). DLSS: the model beside larp.exe, or in the
        // folder LARP_DLSS_PATH names, else in dlss\ beside larp.exe or the game's folder (dlss.rs), and an NVIDIA RTX
        // card. The Extra switches' LARP_UPSCALER, LARP_FSR_PATH and LARP_DLSS_PATH count, then the launcher's own
        // folders (Kept; its other LARP_ switches are left out of the run). `larpDir`, `gameDir`: null when not known.
        public const string FsrLoader = "amd_fidelityfx_loader_dx12.dll", DlssModel = "nvngx_dlss.dll";
        public static string SeriesSBlocked(string extra, Func<string, string> environment, Func<string, bool> exists,
                                            string larpDir, string gameDir, bool rtx, string saved = "default")
        {
            bool fsr, dlss;
            string fsrAt;
            Dictionary<string, string> sw = Upscalers(extra, environment, exists, larpDir, gameDir, rtx, out fsr, out dlss, out fsrAt);
            string asked;
            if (!sw.TryGetValue("LARP_UPSCALER", out asked)) asked = "";
            asked = asked.Trim().ToLowerInvariant();
            if (asked == "0") asked = "off";
            if (asked == "1") asked = "dlss";
            if (asked == "2") asked = "fsr";
            if (asked == "3") asked = "xess";
            // (whole sentences: the page shows them as they are, after "Series S needs FSR, DLSS or XeSS.")
            string noFsr = fsrAt != null ? "The folder LARP_FSR_PATH names (" + fsrAt + ") has no " + FsrLoader + "."
                         : "The fsr folder that comes with LARPSLOP isn’t next to larp.exe. Download LARPSLOP again.";
            string noDlss = rtx ? "No DLSS model (" + DlssModel + ") was found." : "DLSS needs an NVIDIA RTX card.";
            string noXess = "The xess folder that comes with LARPSLOP isn’t next to larp.exe. Download LARPSLOP again.";
            if (asked == "off") return "The Extra switches turn the upscaler off (LARP_UPSCALER=off).";
            if (asked == "dlss") return dlss ? null : "The Extra switches ask for DLSS (LARP_UPSCALER=dlss). " + noDlss;
            if (asked == "fsr") return fsr ? null : "The Extra switches ask for FSR (LARP_UPSCALER=fsr). " + noFsr;
            if (asked == "xess") return Xess(extra, environment, exists, larpDir) ? null : "The Extra switches ask for XeSS (LARP_UPSCALER=xess). " + noXess;
            // An absent or invalid override leaves the saved picture setting in charge.
            if (saved == "off") return "The upscaler is set to Off in Display.";
            if (saved == "dlss") return dlss ? null : noDlss;
            if (saved == "fsr") return fsr ? null : noFsr;
            if (saved == "xess") return Xess(extra, environment, exists, larpDir) ? null : noXess;
            return fsr || dlss ? null : noFsr;
        }

        // Whether larp finds Intel's XeSS here (crates\larp-gpu\src\xess.rs, library_path): libxess.dll in the folder
        // LARP_XESS_PATH names, else in xess\ beside larp.exe (LARPSLOP ships it there) or larp.exe's own folder.
        // XeSS runs on any card that has shader model 6.4; larp uses it only when picked (Settings, Display, or
        // LARP_UPSCALER=xess).
        public const string XessLibrary = "libxess.dll";
        public static bool Xess(string extra, Func<string, string> environment, Func<string, bool> exists, string larpDir)
        {
            string at = null;
            foreach (KeyValuePair<string, string> p in Further(extra, null, null)) if (p.Key == "LARP_XESS_PATH") at = p.Value;
            if (at == null) at = environment("LARP_XESS_PATH");
            at = (at ?? "").Trim().TrimEnd('\\', '/');
            if (at.Length > 0) return In(exists, at, XessLibrary);
            return larpDir != null && (In(exists, Path.Combine(larpDir, "xess"), XessLibrary) || In(exists, larpDir, XessLibrary));
        }

        // Whether `file` is in the folder `dir` (null: none). A folder no path can name, as an Extra switch or the
        // environment may give one (a quote, <, > or |: Path.Combine throws for them), holds nothing.
        static bool In(Func<string, bool> exists, string dir, string file)
        {
            try { return dir != null && exists(Path.Combine(dir, file)); }
            catch (ArgumentException) { return false; }
        }

        // Whether larp finds Intel's XeSS frame generation here (crates\larp-gpu\src\xefg.rs, folder): libxess_fg.dll and
        // its latency library libxell.dll together, in the folder LARP_XESS_PATH names, else in xess\ beside larp.exe
        // (LARPSLOP ships them there) or larp.exe's own folder. Whether the card takes it (Intel's runtime checks the
        // device and driver; on cards other than Intel's it needs shader model 6.4) only the run says. It is a swap chain
        // of Intel's, made at the game's start: picked or left, it takes effect at the next start.
        public const string XessFgLibrary = "libxess_fg.dll", XellLibrary = "libxell.dll";
        public static bool XessFrameGeneration(string extra, Func<string, string> environment, Func<string, bool> exists, string larpDir)
        {
            string at = null;
            foreach (KeyValuePair<string, string> p in Further(extra, null, null)) if (p.Key == "LARP_XESS_PATH") at = p.Value;
            if (at == null) at = environment("LARP_XESS_PATH");
            at = (at ?? "").Trim().TrimEnd('\\', '/');
            Func<string, bool> both = delegate (string dir) { return In(exists, dir, XessFgLibrary) && In(exists, dir, XellLibrary); };
            if (at.Length > 0) return both(at);
            return larpDir != null && (both(Path.Combine(larpDir, "xess")) || both(larpDir));
        }

        // Settings, Display, FSR version: which of the FSR upscalers AMD's runtime offers larp asks for (crates\larp-gpu\
        // src\fsr.rs, pinned_version: a version's name, or its first numbers, as "3.1" for 3.1.6). With none picked the
        // runtime takes its newest. "4" requests the first 4.x provider AMD offers on this device, including RDNA 3.
        // No matching provider leaves the pick to the runtime. This affects upscaling only. Store key "fsr_version".
        public const string FsrVersion = "LARP_FSR_VERSION";
        public static readonly string[] FsrVersions = { "auto", "4", "3.1" };
        public static string FsrVersionOf(Store store)
        {
            string v = store.Text("fsr_version", "auto");
            return Array.IndexOf(FsrVersions, v) >= 0 ? v : "auto";
        }
        // The version the Extra switches ask for, which wins over Settings' (the last LARP_FSR_VERSION passed on), or null.
        public static string ExtraFsrVersion(string extra)
        {
            string v = null;
            foreach (KeyValuePair<string, string> p in Further(extra, null, null)) if (p.Key == FsrVersion) v = p.Value;
            return v;
        }

        // Whether larp finds FSR and DLSS here (as SeriesSBlocked says above); the Extra switches as passed on. `fsrAt`: the
        // folder LARP_FSR_PATH names, or null.
        public static Dictionary<string, string> Upscalers(string extra, Func<string, string> environment, Func<string, bool> exists,
                                                           string larpDir, string gameDir, bool rtx, out bool fsr, out bool dlss, out string fsrAt)
        {
            Dictionary<string, string> sw = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            foreach (KeyValuePair<string, string> p in Further(extra, null, null)) sw[p.Key] = p.Value;
            Func<string, string> named = delegate (string name)
            {
                string v;
                if (!sw.TryGetValue(name, out v)) v = environment(name);
                v = (v ?? "").Trim().TrimEnd('\\', '/');
                return v.Length > 0 ? v : null;
            };
            Func<string, string[], bool> holds = delegate (string file, string[] folders)
            {
                foreach (string f in folders) if (In(exists, f, file)) return true;
                return false;
            };
            fsrAt = named("LARP_FSR_PATH");
            string dlssAt = named("LARP_DLSS_PATH");
            fsr = fsrAt != null ? In(exists, fsrAt, FsrLoader)
                : holds(FsrLoader, new string[] { larpDir != null ? Path.Combine(larpDir, "fsr") : null, larpDir, gameDir });
            dlss = rtx && (holds(DlssModel, new string[] { larpDir }) || (dlssAt != null ? In(exists, dlssAt, DlssModel)
                 : holds(DlssModel, new string[] { larpDir != null ? Path.Combine(larpDir, "dlss") : null, gameDir })));
            return sw;
        }

        // Whether DLSS frame generation's model is here, on an RTX card (crates\larp-gpu\src\dlssfg.rs, available_dlss):
        // NGX looks for it in larp.exe's folder, then in the model folder crates\larp-gpu\src\dlss.rs gives it (the one
        // LARP_DLSS_PATH names, else the first of dlss\ beside larp.exe and the game's folder that holds the DLSS model).
        // Without it larp's default generator is FSR's, which makes one picture between frames (2x). Whether the card's
        // driver offers DLSS frame generation, and how many pictures (up to 4x), only NGX says in the run; a count above
        // its most runs at its most. The Extra switches' LARP_DLSS_PATH counts, then the environment's.
        public const string DlssFrameGenModel = "nvngx_dlssg.dll";
        public static bool DlssFrameGeneration(string extra, Func<string, string> environment, Func<string, bool> exists,
                                               string larpDir, string gameDir, bool rtx)
        {
            if (!rtx) return false;
            if (In(exists, larpDir, DlssFrameGenModel)) return true;
            string at = null;
            foreach (KeyValuePair<string, string> p in Further(extra, null, null)) if (p.Key == "LARP_DLSS_PATH") at = p.Value;
            if (at == null) at = environment("LARP_DLSS_PATH");
            at = (at ?? "").Trim().TrimEnd('\\', '/');
            if (at.Length == 0)
            {
                at = null;
                foreach (string f in new string[] { larpDir != null ? Path.Combine(larpDir, "dlss") : null, gameDir })
                    if (In(exists, f, DlssModel)) { at = f; break; }
            }
            return In(exists, at, DlssFrameGenModel);
        }

        // An NVIDIA RTX card (DLSS runs on RTX cards only): the PC check's first card, by its vendor and name.
        public static bool Rtx(uint vendor, string name) { return vendor == 0x10de && (name ?? "").IndexOf("RTX", StringComparison.OrdinalIgnoreCase) >= 0; }

        // The frame-rate caps the title itself offers (crates\larp-game\src\settings.rs, the frame_rate setting: the
        // frame interval the title asks for and the least step of its game clock). Settings, Display picks one; 30
        // when none is picked. The Extra switches may set LARP_FRAME_RATE to any whole number up to the highest.
        public static readonly string[] FrameRates = { "30", "40", "60" };
        public const string FrameRateDefault = "30";
        const int FrameRateMost = 60;

        // The cap picked in Settings (one of FrameRates).
        public static string FrameRate(Store store)
        {
            string rate = store.Text("frame_rate", FrameRateDefault);
            return Array.IndexOf(FrameRates, rate) >= 0 ? rate : FrameRateDefault;
        }

        // The cap the Extra switches set, which wins over Settings' (the last LARP_FRAME_RATE passed on), or null.
        public static string ExtraFrameRate(string extra)
        {
            string rate = null;
            foreach (KeyValuePair<string, string> p in Further(extra, null, null)) if (p.Key == "LARP_FRAME_RATE") rate = p.Value;
            return rate;
        }

        // The most larp's store of what the game streams keeps in <cache>\dstorage (crates\larp-hle\src\modules\dstorage\
        // store.rs: it stops taking entries there, 256 GB by default; it never shrinks, Clear does). Settings, Caches
        // picks one of these; 256 is passed as no switch.
        public const string DstorageGb = "LARP_DSTORAGE_CACHE_GB";
        public static readonly string[] DstorageCaps = { "32", "64", "128", "256" };
        public const string DstorageDefault = "256";
        public static string Dstorage(Store store)
        {
            string v = store.Text("dstorage_gb", DstorageDefault);
            return Array.IndexOf(DstorageCaps, v) >= 0 ? v : DstorageDefault;
        }
        // The limit the Extra switches set, which wins over Settings' (the last one passed on), or null.
        public static string ExtraDstorage(string extra)
        {
            string gb = null;
            foreach (KeyValuePair<string, string> p in Further(extra, null, null)) if (p.Key == DstorageGb) gb = p.Value;
            return gb;
        }

        // The threads larp makes pipelines on (crates\larp-gpu\src\pipeline\make.rs, worker_count). With no switch
        // larp takes three quarters of the processor threads, 2 to 24, whatever the PC's memory (as every LARPSLOP
        // up to 0.3.3; 0.3.4 capped them by the memory, which made a 16 GB PC three times as slow). Settings, Caches
        // may pick instead:
        //   max     LARP_PIPELINE_WORKERS = one for every processor thread, 2 to 24 (the most larp takes)
        //   memory  LARP_PIPELINE_MEMORY_CAP=1: no more than the memory lets compile at once (4 up to 16 GB, 6 up to
        //           24, 12 up to 32, 16 up to 64, 24 above), each driver compile holding about 0.5 GB while it runs
        // A LARP_PIPELINE_WORKERS line in the Extra switches wins over all three (larp reads the count first).
        public const string Workers = "LARP_PIPELINE_WORKERS", MemoryCap = "LARP_PIPELINE_MEMORY_CAP";
        public const string Dred = "LARP_D3D12_DRED";

        // The pipeline larp leaves out on an RX 7000 or RX 9000 card by default (catalog.rs, SKIP_PIPELINES).
        public const string CrashSkip = "06a8af4c912176a2";
        // The phone and TV sound effect's loudness Settings, Advanced offers besides larp's own 1 (catalog.rs, DSP_GAIN).
        public static readonly string[] DspGains = { "0.5", "0.75", "1.5" };

        // Settings, Advanced's "Add a switch": lines the Extra switches box is given, with what each does in a few words
        // (each a switch catalog.rs lists: Catalog.SelfTest checks).
        public static readonly string[][] Insertable = {
            new string[] { "LARP_PIPELINE_WORKERS=2", "Fewer threads compile the pipelines: slower, far less memory" },
            new string[] { "LARP_PIPELINE_LET_GO_S=60", "Stop holding the game for a pipeline the driver takes over a minute on" },
            new string[] { "LARP_UPSCALER_SCALE=0.75", "The upscaler draws at three quarters of the size" },
            new string[] { "LARP_SPLIT_UNREAD=1", "Force the 4K fix for smearing at the bottom of the screen" },
            new string[] { "LARP_SKIP_BINK=1", "The logos and intro movies are skipped" },
            new string[] { "LARP_BORDERLESS_EXACT=1", "The borderless window is the screen’s whole height" },
            new string[] { "LARP_REFLEX=boost", "NVIDIA Reflex with boost (NVIDIA cards)" },
            new string[] { "LARP_CARD_TIMES=1", "The log says the card’s time per frame, for a performance report" },
        };

        // An AMD card's generation by its PCI device id, as larp's table has it (crates\larp-gpu\src\amdgen.rs):
        // "rdna1" (RX 5000), "rdna2" (RX 6000), "rdna3" (RX 7000), "rdna4" (RX 9000), or null (not AMD, or not known).
        public static string AmdGen(uint vendor, uint device)
        {
            if (vendor != 0x1002) return null;
            if (device >= 0x7310 && device <= 0x737f) return "rdna1";
            if (device >= 0x73a0 && device <= 0x73ff || device >= 0x7420 && device <= 0x743f) return "rdna2";
            if (device >= 0x7440 && device <= 0x749f) return "rdna3";
            if (device >= 0x7500 && device <= 0x75ff) return "rdna4";
            return null;
        }
        public const string CompileAuto = "auto", CompileMax = "max", CompileMemory = "memory";

        // What Settings picked: CompileMax, CompileMemory, or CompileAuto (none picked, or anything else in the store).
        public static string Compile(Store store)
        {
            string pick = store.Text("compile_threads", CompileAuto);
            return pick == CompileMax || pick == CompileMemory ? pick : CompileAuto;
        }

        // larp's own count and the most, on a PC of `threads` processor threads.
        public static int OwnWorkers(int threads) { return Math.Min(Math.Max(threads * 3 / 4, 2), 24); }
        public static int MostWorkers(int threads) { return Math.Min(Math.Max(threads, 2), 24); }

        // The count the Extra switches set, which wins over Settings' (the last LARP_PIPELINE_WORKERS passed on), or null.
        public static string ExtraWorkers(string extra)
        {
            string count = null;
            foreach (KeyValuePair<string, string> p in Further(extra, null, null)) if (p.Key == Workers) count = p.Value;
            return count;
        }

        // Settings, Display's switches that are no line of the game's settings file: each is off unless the store says on,
        // and on is NAME=1 in the run (catalog.rs: SKIP_INTRO, STRETCH, KEEP_GAME_TAA). Store key, switch.
        //   skip_intro     the intro movie is put on its last frame before its first is shown (crates\larp-hle\src\
        //                  modules\bink.rs): the game starts at its menu
        //   stretch        the picture fills a window that is not 16:9; off, it keeps its shape between black bars
        //                  (crates\larp-gpu\src\planes.rs, aspect_viewport)
        //   keep_game_taa  the game's own TAA stays on while FSR or DLSS upscales; off, larp turns it off then, unless
        //                  the settings file sets taa itself (crates\larp-hle\src\settings.rs, effective_block_value)
        // A line for one of them in the Extra switches wins, as for every switch.
        public const string Borderless = "LARP_BORDERLESS";
        // Settings, Caches, Keep playing while compiling (on by default): in play, a draw whose graphics
        // pipeline is still being made is left out for at most this long instead of the frame waiting for it
        // (crates\larp-gpu\src\pipeline\make.rs, skips); never for compute, at the menu, or with more than 32 being made
        public const string PipelineSkip = "LARP_PIPELINE_SKIP_MS";
        public const string PipelineSkipMs = "1500";
        public static bool KeepPlayingWhileCompiling(Store store) { return store.Flag("skip_while_compiling", true); }
        public const string Compatibility = "LARP_COMPATIBILITY";
        public static bool CompatibilityMode(Store store) { return Catalog.Find(Compatibility) != null && store.Flag("compatibility_mode", false); }
        public const string XtTuning = "LARP_RX_7900_XT_TUNING";
        public static bool Rx7900XtTuning(Store store) { return Catalog.Find(XtTuning) != null && store.Flag("rx_7900_xt_tuning", false); }
        // Settings, Advanced, Performance, Speed-ups (on unless turned off): the six optimizations measured on an RX 7900 XTX
        // (catalog.rs). Four are AMD shader translations that change only their own programs' cache keys; PLAY_PRIORITY
        // raises the game's CPU priority while its window is in front. Paused by Compatibility mode and a safe launch;
        // an Extra line for one of them wins, as for every switch.
        public static readonly string[] SpeedUpSwitches = { "LARP_PROBE_GRID", "LARP_TILE_LOOPS", "LARP_PIXEL_ROUND",
                                                            "LARP_PLAY_PRIORITY", "LARP_LEGACY_NONZERO", "LARP_SCALAR_HOT" };
        public static bool HasSpeedUps() { foreach (string n in SpeedUpSwitches) if (Catalog.Find(n) == null) return false; return true; }
        public static bool SpeedUps(Store store) { return HasSpeedUps() && store.Flag("speed_ups", true); }

        public static readonly string[][] Toggles = {
            new string[] { "skip_intro", "LARP_SKIP_INTRO" },
            new string[] { "stretch", "LARP_STRETCH" },
            new string[] { "keep_game_taa", "LARP_KEEP_GAME_TAA" },
            // (a swap chain without tearing and a composed borderless window: for displays that lose the signal at Alt+Enter)
            new string[] { "no_tearing", "LARP_NO_TEARING" },
        };

        // The Extra switches that win over a picture setting of the game's settings file for their run (crates\larp-game\
        // src\settings.rs, each setting's env), as the file's key -> the switch's value (the last line of it passed on).
        public static readonly string[][] PictureSwitches = {
            new string[] { "upscaler", "LARP_UPSCALER" }, new string[] { "upscaler_mode", "LARP_UPSCALER_SCALE" },
            new string[] { "upscaler_sharpening", "LARP_SHARPENING" }, new string[] { "frame_generation", "LARP_FRAME_GENERATION" },
            new string[] { "frame_generator", "LARP_FRAME_GENERATOR" }, new string[] { "texture_detail", "LARP_TEXTURE_DETAIL" },
        };
        public static Dictionary<string, object> ExtraPicture(string extra)
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            foreach (KeyValuePair<string, string> p in Further(extra, null, null))
                foreach (string[] w in PictureSwitches) if (w[1] == p.Key) d[w[0]] = p.Key + "=" + p.Value;
            return d;
        }

        // Part of the shader translations (catalog.rs), so of the cache's key: a change makes the next start compile
        // every pipeline again.
        public static readonly string[] CacheKey = { "LARP_EARLY_DEPTH", "LARP_HEAP_FIRST_LANE", "LARP_HEAP_NONUNIFORM", "LARP_JOIN_EDGES",
                                                     "LARP_LOOP_EXIT", "LARP_LOOP_LIMIT_KEEP", "LARP_LOOP_REPORT", "LARP_MESH_EDGE_FLAGS",
                                                     "LARP_RDNA_FLOAT", "LARP_SCALAR_LOADS", "LARP_SHADER_LOOP_LIMIT", "LARP_SHADER_OPT",
                                                     "LARP_SIZE_HANDLE", "LARP_HOST_MAX_WAVE", "LARP_MESH_EXPORT_ONCE", "LARP_RAW_MAX", "LARP_TABLE_OFFSETS" };
        public const string CacheKeyNote = "changes the shader cache: the next start compiles every pipeline again (about 15 min)";

        // What the Extra switches box says under it: the lines not passed on, and the switches that change the shader
        // cache (CacheKeyNote's verb, "changes", is "change" after more than one).
        public static string Note(string extra) { return Note(extra, null); }

        // `gen`: the card's AMD generation (AmdGen), for the switches larp sets by the card. Besides the lines not
        // passed on and the cache's: the switches this larp.exe does not read (Catalog: no effect), those read as on
        // whenever set given an off value, values in quotes (passed on with them), and on an RX 7000 or RX 9000 a
        // LARP_SKIP_PIPELINES without the pipeline larp leaves out on those cards by default.
        public static string Note(string extra, string gen, bool compatibility = false)
        {
            List<string> refused = new List<string>(), warned = new List<string>();
            List<KeyValuePair<string, string>> passed = Further(extra, refused, warned, compatibility);
            List<string> say = new List<string>(), unknown = new List<string>(), setOff = new List<string>(), quoted = new List<string>();
            string skip = null;
            foreach (KeyValuePair<string, string> p in passed)
            {
                if (Catalog.Find(p.Key) == null) { if (!unknown.Contains(p.Key)) unknown.Add(p.Key); }
                else if (Catalog.SetOnly(p.Key) && Catalog.SaysOff(p.Value)) { if (!setOff.Contains(p.Key)) setOff.Add(p.Key); }
                string v = p.Value.Trim();
                if (v.Length >= 2 && (v[0] == '"' || v[0] == '\'') && v[v.Length - 1] == v[0] && !quoted.Contains(p.Key)) quoted.Add(p.Key);
                if (p.Key == "LARP_SKIP_PIPELINES") skip = v;
            }
            if (refused.Count > 0) say.Add("Not passed on: " + string.Join("; ", refused.ToArray()) + ".");
            if (unknown.Count > 0) say.Add("This larp.exe doesn’t read " + string.Join(", ", unknown.ToArray()) + ": no effect.");
            foreach (string n in setOff) say.Add(n + " is on whenever it is set, =0 too: take the line out to turn it off.");
            if (quoted.Count > 0) say.Add(string.Join(", ", quoted.ToArray()) + ": the quotes are passed on as part of the value; write it without them.");
            if (skip != null && (gen == "rdna3" || gen == "rdna4") && skip.IndexOf(CrashSkip, StringComparison.OrdinalIgnoreCase) < 0)
                say.Add("LARP_SKIP_PIPELINES replaces larp’s own list for this card, " + CrashSkip + ": the pipeline AMD’s driver hangs or crashes on in a zoom-in in " +
                        "story missions is drawn again. Add it to the list unless you are testing it.");
            if (warned.Count > 0)
                say.Add(string.Join(", ", warned.ToArray()) + " " + (warned.Count == 1 ? CacheKeyNote : "change" + CacheKeyNote.Substring("changes".Length)) + ".");
            return string.Join(" ", say.ToArray());
        }

        // The run's switches: the launcher's own, then the Extra switches. `refused`: Extra lines not passed on, and
        // why; `warned`: the switches passed on that change the shader cache (CacheKey).
        // `dred`: this one run with the crash data on (the stage's "Play with crash data"), as Settings' Crash data does for
        // every run: LARP_D3D12_DRED=1 (larp reads it as on whenever it is set, crates\larp-gpu\src\host.rs; it leaves
        // the shader cache as it is).
        public static Dictionary<string, string> ForRun(Store store, Dictionary<string, bool> knows, string cacheDir, List<string> refused, List<string> warned,
                                                        bool dred = false)
        {
            Dictionary<string, string> e = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            e["LARP_LOG"] = "info";
            bool known;
            if (knows != null && knows.TryGetValue(Progress, out known) && known) e[Progress] = "1";
            // plain saves in a data folder of their own (plain and encrypted saves do not read each other)
            e["LARP_DATA_DIR"] = Places.Data;
            e["LARP_PLAIN_SAVES"] = "1";
            e["LARP_FRAME_RATE"] = FrameRate(store);
            string compile = Compile(store);
            if (compile == CompileMax) e[Workers] = MostWorkers(Environment.ProcessorCount).ToString(CultureInfo.InvariantCulture);
            else if (compile == CompileMemory) e[MemoryCap] = "1";
            if (cacheDir != null) e["LARP_CACHE_DIR"] = cacheDir;
            if (store.Flag("perf_panel", false)) e["LARP_PERF_OVERLAY"] = "1";
            string size = store.Text("resolution", "");
            if (Array.IndexOf(Resolutions, size) >= 0) e["LARP_RESOLUTION"] = size;
            else if (Array.IndexOf(UltrawideResolutions, size) >= 0 && NativeUltrawideOn(store))
            {
                e["LARP_RESOLUTION"] = size;
                e[NativeUltrawide] = "1";
            }
            foreach (string[] t in Toggles) if (store.Flag(t[0], false)) e[t[1]] = "1";
            // Settings, Display, Borderless full screen (on unless turned off): the game's window starts borderless over
            // its monitor (crates\larp-gpu\src\host.rs); Alt+Enter still switches it
            if (store.Flag("borderless", true)) e[Borderless] = "1";
            if (KeepPlayingWhileCompiling(store)) e[PipelineSkip] = PipelineSkipMs;
            bool compatibility = CompatibilityMode(store);
            if (compatibility) e[Compatibility] = "1";
            else
            {
                if (Rx7900XtTuning(store)) e[XtTuning] = "1";
                if (SpeedUps(store)) foreach (string n in SpeedUpSwitches) e[n] = "1";
            }
            if (dred || store.Flag("dred", false)) e[Dred] = "1";
            string ds = Dstorage(store);
            if (ds != DstorageDefault) e[DstorageGb] = ds;
            string fv = FsrVersionOf(store);
            if (fv != "auto") e[FsrVersion] = fv;
            // Settings, Advanced, Troubleshooting (catalog.rs): the audio heap held in memory, the phone and TV sound
            // effect left silent or its loudness, Windows' own Direct3D 12 in place of the one beside larp.exe
            if (store.Flag("audio_lock", false)) e["LARP_AUDIO_LOCK"] = "1";
            if (store.Flag("dsp_convolve_off", false)) e["LARP_DSP_CONVOLVE"] = "0";
            string gain = store.Text("dsp_gain", "");
            if (Array.IndexOf(DspGains, gain) >= 0) e["LARP_DSP_GAIN"] = gain;
            if (store.Flag("agility_system", false)) e["LARP_AGILITY"] = "system";
            foreach (KeyValuePair<string, string> p in Further(store.Text("extra", ""), refused, warned, compatibility)) e[p.Key] = p.Value;
            return e;
        }

        // The Extra switches: NAME=value lines for LARP_ switches, # for a comment. Not passed on: the folders the
        // launcher sets; plain saves (the data folder holds plain saves only, and encrypted and plain saves do not read
        // each other); the log's level and the progress lines (the launcher reads larp's INFO lines: the pipeline count,
        // when the title gets its input, the frame lines); larp's own relaunch handle; and a frame rate that is not a
        // whole number from 1 to 60 (larp takes whole numbers only, crates\larp-game\src\settings.rs; 60 is the highest
        // cap the title offers). A frame rate passed on is written as a plain number ("060" is 60).
        public static List<KeyValuePair<string, string>> Further(string text, List<string> refused, List<string> warned, bool compatibility = false)
        {
            List<KeyValuePair<string, string>> list = new List<KeyValuePair<string, string>>();
            foreach (string raw in (text ?? "").Split('\n'))
            {
                string line = raw.Trim();
                if (line.Length == 0 || line.StartsWith("#")) continue;
                int eq = line.IndexOf('=');
                string name = eq > 0 ? line.Substring(0, eq).Trim().ToUpperInvariant() : line.ToUpperInvariant();
                string value = eq > 0 ? line.Substring(eq + 1).Trim() : "";
                // (PowerShell's form, as a bug report or a guide may give it: $env:LARP_X = '1')
                Match ps = Regex.Match(line, @"^\$env:(LARP_[A-Za-z0-9_]+)\s*=\s*(['""]?)(.*?)\2\s*;?$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
                if (ps.Success) { Add(refused, line + ": PowerShell’s form; write " + ps.Groups[1].Value.ToUpperInvariant() + "=" + ps.Groups[3].Value + " here"); continue; }
                if (eq <= 0 || !Regex.IsMatch(name, "^LARP_[A-Z0-9_]+$")) { Add(refused, line + ": not a NAME=value line for a LARP_ switch"); continue; }
                if (name == "LARP_DATA_DIR" || name == "LARP_CACHE_DIR" || name == "LARP_GAME_DIR" || name == "LARP_PLAIN_SAVES" ||
                    name == "LARP_LOG" || name == "LARP_PIPELINE_PROGRESS") { Add(refused, name + ": set by the launcher"); continue; }
                if (name == Compatibility) { Add(refused, name + " is controlled by the Compatibility mode switch"); continue; }
                if (name == XtTuning) { Add(refused, name + " is controlled by the RX 7900 XT optimizations switch"); continue; }
                if (compatibility && (Catalog.Tuned(name) || name == "LARP_SPLIT_READINESS"))
                { Add(refused, name + " is paused by Compatibility mode"); continue; }
                if (name == "LARP_RELAUNCHED_FROM") { Add(refused, name + ": larp's own"); continue; }
                if (name == "LARP_FRAME_RATE")
                {
                    int fps;
                    if (!int.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out fps) || fps < 1 || fps > FrameRateMost)
                    {
                        Add(refused, name + ": the frame rate is a whole number from 1 to " + FrameRateMost.ToString(CultureInfo.InvariantCulture));
                        continue;
                    }
                    value = fps.ToString(CultureInfo.InvariantCulture);
                }
                if (Array.IndexOf(CacheKey, name) >= 0 && (warned == null || !warned.Contains(name))) Add(warned, name);
                list.Add(new KeyValuePair<string, string>(name, value));
            }
            return list;
        }

        static void Add(List<string> to, string what) { if (to != null) to.Add(what); }

        // The tests (--selftest): the Extra switches' rules and the run's own switches.
        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0, count = 0;
            Action<string, bool, string> check = delegate (string name, bool ok, string seen)
            {
                count++;
                if (ok) passed++; else failures.Add("switches " + name + (seen != null ? ": got " + seen : ""));
            };
            List<string> refused = new List<string>(), warned = new List<string>();
            List<KeyValuePair<string, string>> got = Further(
                "# a comment\n" +
                "LARP_PIPELINE_WORKERS=1\n" +
                "  larp_perf_overlay = 1  \n" +
                "LARP_DATA_DIR=D:\\x\n" +
                "LARP_CACHE_DIR=D:\\y\n" +
                "LARP_GAME_DIR=D:\\z\n" +
                "LARP_RELAUNCHED_FROM=1234\n" +
                "LARP_PLAIN_SAVES=0\n" +
                "larp_log=warn\n" +
                "LARP_PIPELINE_PROGRESS=0\n" +
                "LARP_FRAME_RATE=61\n" +
                "LARP_FRAME_RATE=thirty\n" +
                "LARP_FRAME_RATE=29.5\n" +
                "LARP_FRAME_RATE=0\n" +
                "LARP_FRAME_RATE=30\n" +
                "LARP_EARLY_DEPTH=0\n" +
                "LARP_SHADER_OPT=3\n" +
                "RUST_LOG=info\n" +
                "LARP_LOG\n" +
                "LARP_A-B=1\n", refused, warned);
            string names = string.Join(",", got.ConvertAll(delegate (KeyValuePair<string, string> p) { return p.Key + "=" + p.Value; }).ToArray());
            check("passed on", names == "LARP_PIPELINE_WORKERS=1,LARP_PERF_OVERLAY=1,LARP_FRAME_RATE=30,LARP_EARLY_DEPTH=0,LARP_SHADER_OPT=3", names);
            check("refused", refused.Count == 14, string.Join(" | ", refused.ToArray()));
            check("refused: folders", refused.Contains("LARP_DATA_DIR: set by the launcher") && refused.Contains("LARP_CACHE_DIR: set by the launcher") &&
                  refused.Contains("LARP_GAME_DIR: set by the launcher"), null);
            check("refused: saves, log, progress", refused.Contains("LARP_PLAIN_SAVES: set by the launcher") && refused.Contains("LARP_LOG: set by the launcher") &&
                  refused.Contains("LARP_PIPELINE_PROGRESS: set by the launcher"), null);
            check("refused: relaunch", refused.Contains("LARP_RELAUNCHED_FROM: larp's own"), null);
            check("refused: frame rate", refused.FindAll(delegate (string r) { return r == "LARP_FRAME_RATE: the frame rate is a whole number from 1 to 60"; }).Count == 4, null);
            check("refused: not a switch", refused.Contains("RUST_LOG=info: not a NAME=value line for a LARP_ switch") &&
                  refused.Contains("LARP_LOG: not a NAME=value line for a LARP_ switch") && refused.Contains("LARP_A-B=1: not a NAME=value line for a LARP_ switch"), null);
            check("warned: cache key", warned.Count == 2 && warned[0] == "LARP_EARLY_DEPTH" && warned[1] == "LARP_SHADER_OPT", string.Join(" | ", warned.ToArray()));
            string note = Note("LARP_SHADER_OPT=3");
            check("note: one", note == "LARP_SHADER_OPT changes the shader cache: the next start compiles every pipeline again (about 15 min).", note);
            foreach (string name in new string[] { "LARP_JOIN_EDGES", "LARP_LOOP_EXIT", "LARP_SCALAR_LOADS", "LARP_MESH_EXPORT_ONCE", "LARP_RAW_MAX", "LARP_TABLE_OFFSETS" })
                check("note for " + name, Note(name + "=1") == name + " " + CacheKeyNote + ".", Note(name + "=1"));
            check("probe joins changes a single program", Note("LARP_PROBE_JOINS=1") == "", Note("LARP_PROBE_JOINS=1"));
            note = Note("LARP_DATA_DIR=D:\\x\nLARP_EARLY_DEPTH=0\nLARP_SHADER_OPT=3");
            check("note: refused and two", note == "Not passed on: LARP_DATA_DIR: set by the launcher. LARP_EARLY_DEPTH, LARP_SHADER_OPT change the shader cache: " +
                  "the next start compiles every pipeline again (about 15 min).", note);
            note = Note("LARP_PIPELINE_WORKERS=1\n# a comment");
            check("note: none", note == "", note);

            Store s = new Store();
            s.Set("perf_panel", true);
            s.Set("resolution", "1920x1080");
            s.Set("extra", "LARP_LOG=debug\nLARP_DATA_DIR=D:\\x");
            Dictionary<string, bool> knows = new Dictionary<string, bool>();
            knows[Progress] = true;
            Dictionary<string, string> run = ForRun(s, knows, null, new List<string>(), new List<string>());
            check("run", Get(run, "LARP_PIPELINE_PROGRESS") == "1" && Get(run, "LARP_DATA_DIR") == Places.Data && Get(run, "LARP_PLAIN_SAVES") == "1" &&
                  Get(run, "LARP_FRAME_RATE") == "30" && Get(run, "LARP_PERF_OVERLAY") == "1" && Get(run, "LARP_RESOLUTION") == "1920x1080" &&
                  Get(run, "LARP_LOG") == "info" && !run.ContainsKey("LARP_CACHE_DIR"), Json.Write(run));
            s.Set("perf_panel", false);
            s.Set("resolution", "3840x2160");
            knows[Progress] = false;
            run = ForRun(s, knows, @"D:\caches", null, null);
            check("run, defaults", !run.ContainsKey("LARP_PIPELINE_PROGRESS") && !run.ContainsKey("LARP_PERF_OVERLAY") && !run.ContainsKey("LARP_RESOLUTION") &&
                  Get(run, "LARP_CACHE_DIR") == @"D:\caches" && Get(run, "LARP_FRAME_RATE") == "30", Json.Write(run));
            check("native ultrawide: none by default", !run.ContainsKey(NativeUltrawide), Json.Write(run));

            // Native ultrawide: an ultrawide size only with the switch on, as a Series X; else the game's own size
            foreach (string uw in UltrawideResolutions)
            {
                s.Set("resolution", uw);
                run = ForRun(s, knows, null, null, null);
                check("native ultrawide " + uw + ": off, the game's own", !run.ContainsKey("LARP_RESOLUTION") && !run.ContainsKey(NativeUltrawide), Json.Write(run));
                s.Set("native_ultrawide", true);
                run = ForRun(s, knows, null, null, null);
                check("native ultrawide " + uw + ": only with engine support", Catalog.Find(NativeUltrawide) != null ?
                    Get(run, "LARP_RESOLUTION") == uw && Get(run, NativeUltrawide) == "1" : !run.ContainsKey("LARP_RESOLUTION"), Json.Write(run));
                s.Set("console", SeriesS);
                run = ForRun(s, knows, null, null, null);
                check("native ultrawide " + uw + ": not as a Series S", !run.ContainsKey("LARP_RESOLUTION") && !run.ContainsKey(NativeUltrawide), Json.Write(run));
                s.Set("console", null);
                s.Set("native_ultrawide", null);
            }
            s.Set("native_ultrawide", true);
            s.Set("resolution", "2560x1440");
            run = ForRun(s, knows, null, null, null);
            check("native ultrawide: a 16:9 size stays as it was", Get(run, "LARP_RESOLUTION") == "2560x1440" && !run.ContainsKey(NativeUltrawide), Json.Write(run));
            s.Set("native_ultrawide", null);
            s.Set("resolution", "3840x2160");
            run = ForRun(s, knows, @"D:\caches", null, null);

            // Settings, Display's switches: not in the run unless on, then NAME=1; the Extra switches' line over it
            check("toggles: off", !run.ContainsKey("LARP_SKIP_INTRO") && !run.ContainsKey("LARP_STRETCH") && !run.ContainsKey("LARP_KEEP_GAME_TAA"), Json.Write(run));
            s.Set("skip_intro", true);
            s.Set("stretch", true);
            s.Set("keep_game_taa", true);
            run = ForRun(s, knows, null, null, null);
            check("toggles: on", Get(run, "LARP_SKIP_INTRO") == "1" && Get(run, "LARP_STRETCH") == "1" && Get(run, "LARP_KEEP_GAME_TAA") == "1", Json.Write(run));
            s.Set("stretch", false);
            s.Set("extra", "LARP_SKIP_INTRO=0");
            run = ForRun(s, knows, null, null, null);
            check("toggles: one off, the Extra switches win", Get(run, "LARP_SKIP_INTRO") == "0" && !run.ContainsKey("LARP_STRETCH") &&
                  Get(run, "LARP_KEEP_GAME_TAA") == "1", Json.Write(run));
            s.Set("skip_intro", false);
            run = ForRun(s, knows, null, null, null);
            check("troubleshooting: none by default", !run.ContainsKey("LARP_AUDIO_LOCK") && !run.ContainsKey("LARP_DSP_CONVOLVE") && !run.ContainsKey("LARP_DSP_GAIN") &&
                  !run.ContainsKey("LARP_AGILITY"), Json.Write(run));
            s.Set("audio_lock", true); s.Set("dsp_convolve_off", true); s.Set("dsp_gain", "0.75"); s.Set("agility_system", true);
            run = ForRun(s, knows, null, null, null);
            check("troubleshooting: on", Get(run, "LARP_AUDIO_LOCK") == "1" && Get(run, "LARP_DSP_CONVOLVE") == "0" && Get(run, "LARP_DSP_GAIN") == "0.75" &&
                  Get(run, "LARP_AGILITY") == "system", Json.Write(run));
            s.Set("extra", "LARP_AUDIO_LOCK=0\nLARP_DSP_GAIN=2");
            run = ForRun(s, knows, null, null, null);
            check("troubleshooting: the Extra switches win", Get(run, "LARP_AUDIO_LOCK") == "0" && Get(run, "LARP_DSP_GAIN") == "2", Json.Write(run));
            s.Set("extra", null); s.Set("audio_lock", null); s.Set("dsp_convolve_off", null); s.Set("dsp_gain", "3"); s.Set("agility_system", null);
            check("troubleshooting: a loudness not offered", !ForRun(s, knows, null, null, null).ContainsKey("LARP_DSP_GAIN"), null);
            s.Set("dsp_gain", null);
            check("stream cache: none by default", !ForRun(s, knows, null, null, null).ContainsKey(DstorageGb), null);
            s.Set("dstorage_gb", "64");
            check("stream cache: picked", Get(ForRun(s, knows, null, null, null), DstorageGb) == "64", null);
            s.Set("dstorage_gb", "500");
            check("stream cache: not one of the choices", !ForRun(s, knows, null, null, null).ContainsKey(DstorageGb) && Dstorage(s) == "256", null);
            s.Set("dstorage_gb", null);
            check("stream cache: the Extra switches'", ExtraDstorage("LARP_DSTORAGE_CACHE_GB=16\nLARP_FRAME_RATE=30") == "16" && ExtraDstorage("") == null, null);
            check("crash data: off", !ForRun(s, knows, null, null, null).ContainsKey(Dred), null);
            // Borderless full screen: on unless turned off, and larp reads it (catalog.rs)
            check("borderless: on by default", Get(ForRun(s, knows, null, null, null), Borderless) == "1" && Catalog.Find(Borderless) != null, null);
            s.Set("borderless", false);
            check("borderless: off", !ForRun(s, knows, null, null, null).ContainsKey(Borderless), null);
            s.Set("borderless", null);
            check("keep playing while compiling by default", KeepPlayingWhileCompiling(s) &&
                  Get(ForRun(s, knows, null, null, null), PipelineSkip) == "1500" && Catalog.Find(PipelineSkip) != null, null);
            s.Set("skip_while_compiling", true);
            check("keep playing while compiling: on", Get(ForRun(s, knows, null, null, null), PipelineSkip) == PipelineSkipMs, null);
            s.Set("skip_while_compiling", false);
            check("keep playing while compiling: off", !KeepPlayingWhileCompiling(s) && !ForRun(s, knows, null, null, null).ContainsKey(PipelineSkip), null);
            s.Set("skip_while_compiling", null);

            Store profile = new Store();
            Dictionary<string, string> defaults = ForRun(profile, null, null, null, null);
            check("an upgrade with no saved choice keeps playing without saving a preference",
                  Get(defaults, PipelineSkip) == PipelineSkipMs && profile.Raw("skip_while_compiling") == null, null);
            profile.Set("compatibility_mode", true);
            check("compatibility keeps the default compile setting", Get(ForRun(profile, null, null, null, null), PipelineSkip) == PipelineSkipMs, null);
            profile.Set("skip_while_compiling", false);
            check("compatibility preserves a saved choice to wait", !ForRun(profile, null, null, null, null).ContainsKey(PipelineSkip), null);
            profile.Set("compatibility_mode", null);
            profile.Set("skip_while_compiling", null);
            profile.Set("extra", "LARP_PIPELINE_SKIP_MS=0");
            check("an explicit compile override takes priority over the default", Get(ForRun(profile, null, null, null, null), PipelineSkip) == "0", null);
            profile.Set("extra", null);
            check("clean installation needs no manual switches", profile.Text("extra", "") == "" && !defaults.ContainsKey(Compatibility) &&
                  !defaults.ContainsKey("LARP_FRAME_SAMPLES") && !defaults.ContainsKey("LARP_UPSCALER") && !defaults.ContainsKey("LARP_FRAME_GENERATION"), null);
            if (HasSpeedUps())
            {
                bool all = SpeedUps(profile) && profile.Raw("speed_ups") == null;
                foreach (string n in SpeedUpSwitches) all &= Get(defaults, n) == "1";
                check("speed-ups are on by default without saving a preference", all, null);
                profile.Set("extra", "LARP_SCALAR_HOT=0");
                check("an Extra line wins over one speed-up", Get(ForRun(profile, null, null, null, null), "LARP_SCALAR_HOT") == "0" &&
                      Get(ForRun(profile, null, null, null, null), "LARP_PROBE_GRID") == "1", null);
                profile.Set("extra", null);
                profile.Set("compatibility_mode", true);
                bool paused = true;
                foreach (string n in SpeedUpSwitches) paused &= !ForRun(profile, null, null, null, null).ContainsKey(n);
                check("compatibility pauses the speed-ups without losing the choice", paused && SpeedUps(profile), null);
                profile.Set("compatibility_mode", null);
                bool safe = true;
                foreach (string n in SpeedUpSwitches) safe &= !ForRun(PlaySettings.Safe(profile), null, null, null, null).ContainsKey(n);
                check("a safe launch leaves the speed-ups out", safe, null);
                profile.Set("speed_ups", false);
                bool none = !SpeedUps(profile);
                foreach (string n in SpeedUpSwitches) none &= !ForRun(profile, null, null, null, null).ContainsKey(n);
                check("speed-ups off sends none of them", none, null);
                profile.Set("speed_ups", null);
            }
            if (Catalog.Find(XtTuning) != null)
            {
                check("XT tuning requires a choice on new and existing installations", !Rx7900XtTuning(profile) &&
                      !defaults.ContainsKey(XtTuning) && profile.Raw("rx_7900_xt_tuning") == null && Catalog.Find(XtTuning).Default == "off", null);
                profile.Set("rx_7900_xt_tuning", true);
                Dictionary<string, string> xt = ForRun(profile, null, null, null, null);
                bool unchanged = xt.Count == defaults.Count + 1;
                foreach (KeyValuePair<string, string> pair in defaults) unchanged &= Get(xt, pair.Key) == pair.Value;
                check("XT tuning sends one request without changing other options", unchanged && Get(xt, XtTuning) == "1", null);
                profile.Set("extra", "LARP_RAW_MAX=0\nLARP_RX_7900_XT_TUNING=0");
                xt = ForRun(profile, null, null, null, null);
                check("the XT switch controls the request and respects individual overrides", Get(xt, XtTuning) == "1" &&
                      Get(xt, "LARP_RAW_MAX") == "0" && Note(profile.Text("extra", "")).Contains("RX 7900 XT optimizations"), null);
                profile.Set("compatibility_mode", true);
                xt = ForRun(profile, null, null, null, null);
                check("compatibility pauses the XT request and overrides without losing the choice", Rx7900XtTuning(profile) &&
                      !xt.ContainsKey(XtTuning) && !xt.ContainsKey("LARP_RAW_MAX") && Get(xt, Compatibility) == "1", null);
                profile.Set("compatibility_mode", false);
                check("leaving compatibility restores XT tuning", Get(ForRun(profile, null, null, null, null), XtTuning) == "1", null);
                profile.Set("rx_7900_xt_tuning", false);
                profile.Set("extra", "larp_rx_7900_xt_tuning=1");
                check("Extra cannot silently opt in to XT tuning", !ForRun(profile, null, null, null, null).ContainsKey(XtTuning), null);
                profile.Set("extra", null);
            }
            else
            {
                Store legacy = new Store();
                legacy.Set("rx_7900_xt_tuning", true);
                check("older engines ignore a saved XT choice", !Rx7900XtTuning(legacy) &&
                      !ForRun(legacy, null, null, null, null).ContainsKey(XtTuning), null);
            }
            if (Catalog.Find(Compatibility) != null)
            {
                bool native = true;
                List<string> old = new List<string>();
                foreach (Catalog.Entry entry in Catalog.All) if (entry.Tuned)
                {
                    native &= !defaults.ContainsKey(entry.Name);
                    old.Add(entry.Name + "=1");
                }
                check("automatic options live in the engine", native, null);
                string saved = "# personal choices\nLARP_UPSCALER=xess\nLARP_FRAME_GENERATION=off\nLARP_FRAME_RATE=50\nLARP_D3D12_DRED=1\n" +
                               string.Join("\n", old.ToArray());
                profile.Set("extra", saved);
                profile.Set("resolution", "2560x1440");
                profile.Set("keep_game_taa", true);
                profile.Set("skip_while_compiling", true);
                Dictionary<string, string> manual = ForRun(profile, null, null, null, null);
                profile.Set("compatibility_mode", true);
                List<string> paused = new List<string>(), changes = new List<string>();
                Dictionary<string, string> fallback = ForRun(profile, null, null, paused, changes);
                bool restore = true;
                foreach (Catalog.Entry entry in Catalog.All) if (entry.Tuned)
                    restore &= Get(manual, entry.Name) == "1" && !fallback.ContainsKey(entry.Name);
                check("compatibility ignores stale tuning settings", restore && paused.Count == old.Count && changes.Count == 0 &&
                      Get(fallback, Compatibility) == "1" && !manual.ContainsKey(Compatibility), string.Join(", ", paused.ToArray()));
                bool same = true;
                foreach (KeyValuePair<string, string> pair in manual)
                    if (!Catalog.Tuned(pair.Key) && Array.IndexOf(SpeedUpSwitches, pair.Key) < 0) same &= Get(fallback, pair.Key) == pair.Value;
                check("compatibility preserves graphics, diagnostics and player preferences", same && Get(fallback, "LARP_UPSCALER") == "xess" &&
                      Get(fallback, "LARP_FRAME_RATE") == "50" && Get(fallback, "LARP_RESOLUTION") == "2560x1440" && Get(fallback, PipelineSkip) == PipelineSkipMs, null);
                check("compatibility warns about paused values", Note("LARP_RAW_MAX=1", null, true).Contains("Compatibility mode") &&
                      !Note("LARP_RAW_MAX=1", null, true).Contains(CacheKeyNote), null);
                profile.Set("compatibility_mode", false);
                Dictionary<string, string> again = ForRun(profile, null, null, null, null);
                check("compatibility is reversible", !again.ContainsKey(Compatibility) && Get(again, "LARP_RAW_MAX") == "1" && profile.Text("extra", "") == saved, null);
                profile.Set("extra", "larp_compatibility=1");
                check("use the compatibility toggle", !ForRun(profile, null, null, null, null).ContainsKey(Compatibility), null);
                profile.Set("compatibility_mode", true);
                profile.Set("extra", "LARP_COMPATIBILITY=0");
                check("Extra cannot silently clear compatibility", Get(ForRun(profile, null, null, null, null), Compatibility) == "1", null);
                profile.Set("extra", "LARP_SPLIT_READINESS=1");
                check("compatibility keeps the stable texture path", !ForRun(profile, null, null, null, null).ContainsKey("LARP_SPLIT_READINESS") &&
                      Note("LARP_SPLIT_READINESS=1", null, true).Contains("Compatibility mode"), null);
                profile.Set("compatibility_mode", false);
                check("the manual texture experiment is preserved", Get(ForRun(profile, null, null, null, null), "LARP_SPLIT_READINESS") == "1", null);
            }

            // the Extra switches' notes (Catalog)
            note = Note("$env:LARP_HDR = '1'");
            check("note: PowerShell's form", note == "Not passed on: $env:LARP_HDR = '1': PowerShell’s form; write LARP_HDR=1 here.", note);
            note = Note("LARP_RELAY=2\nLARP_HDR=1");
            check("note: not read", note == "This larp.exe doesn’t read LARP_RELAY, LARP_HDR: no effect.", note);
            note = Note("LARP_D3D12_DRED=0");
            check("note: on whenever set", note == "LARP_D3D12_DRED is on whenever it is set, =0 too: take the line out to turn it off.", note);
            note = Note("LARP_FRAME_RATE=\"40\"");
            check("note: quoted", note.Contains("Not passed on: LARP_FRAME_RATE") || note.Contains("the quotes are passed on"), note);
            note = Note("LARP_SKIP_PIPELINES=none", "rdna4");
            check("note: the crash skip replaced, RX 9000", note.StartsWith("LARP_SKIP_PIPELINES replaces larp’s own list for this card, 06a8af4c912176a2", StringComparison.Ordinal), note);
            check("note: the crash skip kept, or another card", Note("LARP_SKIP_PIPELINES=06a8af4c912176a2,0123456789abcdef", "rdna3") == "" &&
                  Note("LARP_SKIP_PIPELINES=none", "rdna2") == "" && Note("LARP_SKIP_PIPELINES=none", null) == "", null);
            check("AMD generations", AmdGen(0x1002, 0x73ff) == "rdna2" && AmdGen(0x1002, 0x743f) == "rdna2" && AmdGen(0x1002, 0x731f) == "rdna1" &&
                  AmdGen(0x1002, 0x744c) == "rdna3" && AmdGen(0x1002, 0x7550) == "rdna4" && AmdGen(0x10de, 0x7550) == null && AmdGen(0x1002, 0x1638) == null, null);
            check("crash data: this run", Get(ForRun(s, knows, null, null, null, true), Dred) == "1", null);
            s.Set("dred", true);
            check("crash data: every run", Get(ForRun(s, knows, null, null, null), Dred) == "1", null);
            s.Set("dred", false);
            s.Set("keep_game_taa", false);

            // the frame-rate cap: Settings' pick (one of the title's), the Extra switches' over it
            s.Set("extra", "");
            s.Set("frame_rate", "60");
            check("frame rate: picked", Get(ForRun(s, knows, null, null, null), "LARP_FRAME_RATE") == "60" && FrameRate(s) == "60", FrameRate(s));
            s.Set("frame_rate", "45");
            check("frame rate: not one of the title's", Get(ForRun(s, knows, null, null, null), "LARP_FRAME_RATE") == "30" && FrameRate(s) == "30", FrameRate(s));
            s.Set("frame_rate", "40");
            s.Set("extra", "LARP_FRAME_RATE=050\nLARP_FRAME_RATE=61");
            check("frame rate: the Extra switches win", Get(ForRun(s, knows, null, null, null), "LARP_FRAME_RATE") == "50", Get(ForRun(s, knows, null, null, null), "LARP_FRAME_RATE"));
            check("frame rate: the Extra switches' one", ExtraFrameRate(s.Text("extra", "")) == "50" && ExtraFrameRate("LARP_PIPELINE_WORKERS=1") == null &&
                  ExtraFrameRate("LARP_FRAME_RATE=0") == null && ExtraFrameRate(null) == null, ExtraFrameRate(s.Text("extra", "")));

            // the compile threads: larp's own count unless Settings picked the most or the memory's, the Extra switches' over it
            s.Set("extra", "");
            run = ForRun(s, knows, null, null, null);
            check("compile threads: none picked", !run.ContainsKey(Workers) && !run.ContainsKey(MemoryCap) && Compile(s) == CompileAuto, Compile(s));
            s.Set("compile_threads", "max");
            string most = MostWorkers(Environment.ProcessorCount).ToString(CultureInfo.InvariantCulture);
            run = ForRun(s, knows, null, null, null);
            check("compile threads: the most", Get(run, Workers) == most && !run.ContainsKey(MemoryCap) && Compile(s) == CompileMax, Get(run, Workers));
            check("compile threads: 2 to 24", MostWorkers(1) == 2 && MostWorkers(2) == 2 && MostWorkers(16) == 16 && MostWorkers(24) == 24 && MostWorkers(32) == 24 &&
                  MostWorkers(0) == 2, MostWorkers(32).ToString(CultureInfo.InvariantCulture));
            check("compile threads: larp's own", OwnWorkers(1) == 2 && OwnWorkers(4) == 3 && OwnWorkers(12) == 9 && OwnWorkers(16) == 12 && OwnWorkers(32) == 24 &&
                  OwnWorkers(64) == 24, OwnWorkers(16).ToString(CultureInfo.InvariantCulture));
            s.Set("compile_threads", "memory");
            run = ForRun(s, knows, null, null, null);
            check("compile threads: by the memory", Get(run, MemoryCap) == "1" && !run.ContainsKey(Workers) && Compile(s) == CompileMemory, Json.Write(run));
            s.Set("compile_threads", "max");
            s.Set("extra", "LARP_PIPELINE_WORKERS=4\nlarp_pipeline_workers = 1");
            check("compile threads: the Extra switches win", Get(ForRun(s, knows, null, null, null), Workers) == "1" && ExtraWorkers(s.Text("extra", "")) == "1" &&
                  ExtraWorkers("LARP_FRAME_RATE=30") == null && ExtraWorkers(null) == null, Get(ForRun(s, knows, null, null, null), Workers));
            s.Set("extra", "");
            s.Set("compile_threads", "all");
            run = ForRun(s, knows, null, null, null);
            check("compile threads: not a choice", !run.ContainsKey(Workers) && !run.ContainsKey(MemoryCap) && Compile(s) == CompileAuto, Compile(s));
            s.Set("compile_threads", null);

            // the console: the Series X unless the store says the Series S
            Store c = new Store();
            check("console: none set", ConsoleOf(c) == "series-x", ConsoleOf(c));
            c.Set("console", "series-s");
            check("console: Series S", ConsoleOf(c) == "series-s", ConsoleOf(c));
            c.Set("console", "series-z");
            check("console: anything else", ConsoleOf(c) == "series-x", ConsoleOf(c));

            // a Series S only where FSR or DLSS answers its upscaler (made-up files and environment)
            List<string> files = new List<string>();
            Dictionary<string, string> envs = new Dictionary<string, string>();
            Func<string, string> envOf = delegate (string n) { string v; return envs.TryGetValue(n, out v) ? v : null; };
            Func<string, bool> has = delegate (string f) { return files.Contains(f.ToLowerInvariant()); };
            Func<string, bool, string> blocked = delegate (string extra, bool rtx)
            {
                return SeriesSBlocked(extra, envOf, has, @"C:\ls", @"D:\game", rtx);
            };
            string b = blocked("", false);
            check("series s: nothing found", b == "The fsr folder that comes with LARPSLOP isn’t next to larp.exe. Download LARPSLOP again.", b);
            files.Add(@"c:\ls\fsr\amd_fidelityfx_loader_dx12.dll");
            check("series s: fsr\\ beside larp.exe", blocked("", false) == null, blocked("", false));
            check("series s: saved off", SeriesSBlocked("", envOf, has, @"C:\ls", @"D:\game", false, "off") != null, null);
            check("series s: numeric overrides", blocked("LARP_UPSCALER=0", false) != null &&
                SeriesSBlocked("LARP_UPSCALER=2", envOf, has, @"C:\ls", @"D:\game", false, "off") == null, null);
            check("series s: selected unavailable upscaler", SeriesSBlocked("", envOf, has, @"C:\ls", @"D:\game", false, "dlss") != null, null);
            check("series s: upscaler off", blocked("LARP_UPSCALER=off", false) == "The Extra switches turn the upscaler off (LARP_UPSCALER=off).", blocked("LARP_UPSCALER=off", false));
            b = blocked("LARP_UPSCALER=dlss", false);
            check("series s: DLSS asked, no RTX", b == "The Extra switches ask for DLSS (LARP_UPSCALER=dlss). DLSS needs an NVIDIA RTX card.", b);
            check("series s: FSR asked", blocked("larp_upscaler = FSR", false) == null, blocked("larp_upscaler = FSR", false));
            b = blocked("LARP_FSR_PATH=E:\\ffx\\", false);
            check("series s: LARP_FSR_PATH elsewhere", b == @"The folder LARP_FSR_PATH names (E:\ffx) has no amd_fidelityfx_loader_dx12.dll.", b);
            envs["LARP_FSR_PATH"] = @"E:\ffx";
            check("series s: LARP_FSR_PATH from the environment", blocked("", false) != null, blocked("", false));
            files.Add(@"e:\ffx\amd_fidelityfx_loader_dx12.dll");
            check("series s: LARP_FSR_PATH holds it", blocked("", false) == null, blocked("", false));
            envs.Clear(); files.Clear();
            files.Add(@"d:\game\amd_fidelityfx_loader_dx12.dll");
            check("series s: FSR in the game's folder", blocked("", false) == null, blocked("", false));
            files.Clear();
            files.Add(@"c:\ls\dlss\nvngx_dlss.dll");
            b = blocked("", false);
            check("series s: DLSS model, not RTX", b != null, b);
            check("series s: DLSS model, RTX", blocked("", true) == null, blocked("", true));
            check("series s: DLSS asked, RTX", blocked("LARP_UPSCALER=dlss", true) == null, blocked("LARP_UPSCALER=dlss", true));
            b = blocked("LARP_UPSCALER=fsr", true);
            check("series s: FSR asked, only DLSS", b == "The Extra switches ask for FSR (LARP_UPSCALER=fsr). The fsr folder that comes with LARPSLOP isn’t next to larp.exe. Download LARPSLOP again.", b);
            files.Clear();
            b = blocked("LARP_UPSCALER=dlss", true);
            check("series s: DLSS asked, no model", b == "The Extra switches ask for DLSS (LARP_UPSCALER=dlss). No DLSS model (nvngx_dlss.dll) was found.", b);
            // (the page shows each reason as it is: a whole sentence, capital first, full stop last)
            string notWhole = "";
            foreach (string[] sCase in new[] { new[] { "", "off" }, new[] { "", "dlss" }, new[] { "", "xess" }, new[] { "LARP_UPSCALER=off", "default" },
                                               new[] { "LARP_UPSCALER=xess", "default" }, new[] { "LARP_FSR_PATH=E:\\ffx", "fsr" } })
            {
                string sWhy = SeriesSBlocked(sCase[0], envOf, has, @"C:\ls", @"D:\game", false, sCase[1]);
                if (sWhy == null || !char.IsUpper(sWhy[0]) || !sWhy.EndsWith(".", StringComparison.Ordinal)) notWhole += "[" + sCase[0] + "/" + sCase[1] + ": " + sWhy + "] ";
            }
            check("series s: every reason a whole sentence", notWhole.Length == 0, notWhole);
            files.Add(@"d:\game\nvngx_dlss.dll");
            check("series s: DLSS model in the game's folder", blocked("", true) == null, blocked("", true));
            check("series s: no larp folder", SeriesSBlocked("", envOf, has, null, null, true) != null, null);
            // XeSS: xess\ beside larp.exe, larp.exe's folder, or LARP_XESS_PATH (Extra first, then the environment)
            files.Clear();
            b = blocked("LARP_UPSCALER=xess", false);
            check("series s: XeSS asked, none", b == "The Extra switches ask for XeSS (LARP_UPSCALER=xess). The xess folder that comes with LARPSLOP isn’t next to larp.exe. Download LARPSLOP again.", b);
            files.Add(@"c:\ls\xess\libxess.dll");
            check("series s: XeSS asked, xess\\ beside larp.exe", blocked("LARP_UPSCALER=xess", false) == null && Xess("", envOf, has, @"C:\ls"), blocked("LARP_UPSCALER=xess", false));
            check("xess: LARP_XESS_PATH elsewhere", !Xess("LARP_XESS_PATH=E:\\x\\", envOf, has, @"C:\ls") && !Xess("", envOf, has, null), null);
            envs["LARP_XESS_PATH"] = @"E:\x";
            files.Add(@"e:\x\libxess.dll");
            check("xess: LARP_XESS_PATH from the environment", Xess("", envOf, has, null), null);
            envs.Clear(); files.Clear();
            files.Add(@"c:\ls\libxess.dll");
            check("xess: beside larp.exe", Xess("", envOf, has, @"C:\ls"), null);
            files.Clear();
            // XeSS frame generation: libxess_fg.dll and libxell.dll together, where libxess.dll is looked for
            files.Add(@"c:\ls\xess\libxess_fg.dll");
            check("xess fg: libxell.dll missing", !XessFrameGeneration("", envOf, has, @"C:\ls"), null);
            files.Add(@"c:\ls\xess\libxell.dll");
            check("xess fg: both in xess\\ beside larp.exe", XessFrameGeneration("", envOf, has, @"C:\ls") && !XessFrameGeneration("", envOf, has, null), null);
            check("xess fg: LARP_XESS_PATH elsewhere", !XessFrameGeneration("LARP_XESS_PATH=E:\\x\\", envOf, has, @"C:\ls"), null);
            files.Clear();
            envs["LARP_XESS_PATH"] = @"E:\x";
            files.Add(@"e:\x\libxess_fg.dll"); files.Add(@"e:\x\libxell.dll");
            check("xess fg: LARP_XESS_PATH from the environment", XessFrameGeneration("", envOf, has, null), null);
            envs.Clear(); files.Clear();
            files.Add(@"c:\ls\libxess_fg.dll"); files.Add(@"c:\ls\libxell.dll");
            check("xess fg: beside larp.exe", XessFrameGeneration("", envOf, has, @"C:\ls"), null);
            files.Clear();
            // DLSS frame generation's model: beside larp.exe, or in the DLSS model's folder (LARP_DLSS_PATH, else the first of
            // dlss\ and the game's folder that holds nvngx_dlss.dll); only on an RTX card. FSR Hybrid and XeSS negotiate their counts separately.
            Func<string, bool, bool> dlssFg = delegate (string extra, bool rtx) { return DlssFrameGeneration(extra, envOf, has, @"C:\ls", @"D:\game", rtx); };
            check("dlss fg: nothing found", !dlssFg("", true), null);
            files.Add(@"c:\ls\dlss\nvngx_dlss.dll");
            check("dlss fg: the upscaler's model alone", !dlssFg("", true), null);
            files.Add(@"c:\ls\dlss\nvngx_dlssg.dll");
            check("dlss fg: beside the model in dlss\\", dlssFg("", true), null);
            check("dlss fg: not RTX", !dlssFg("", false), null);
            files.Clear();
            files.Add(@"c:\ls\dlss\nvngx_dlssg.dll");
            check("dlss fg: without the model it is not the model folder", !dlssFg("", true), null);
            files.Add(@"d:\game\nvngx_dlss.dll");
            check("dlss fg: the model folder is the game's", !dlssFg("", true), null);
            files.Add(@"d:\game\nvngx_dlssg.dll");
            check("dlss fg: in the game's model folder", dlssFg("", true), null);
            files.Clear();
            files.Add(@"c:\ls\nvngx_dlssg.dll");
            check("dlss fg: beside larp.exe", dlssFg("", true) && !DlssFrameGeneration("", envOf, has, null, null, true), null);
            files.Clear();
            files.Add(@"c:\ls\dlss\nvngx_dlss.dll"); files.Add(@"c:\ls\dlss\nvngx_dlssg.dll");
            check("dlss fg: LARP_DLSS_PATH elsewhere wins", !dlssFg("LARP_DLSS_PATH=E:\\m\\", true), null);
            files.Add(@"e:\m\nvngx_dlssg.dll");
            check("dlss fg: LARP_DLSS_PATH holds it", dlssFg("LARP_DLSS_PATH=E:\\m\\", true), null);
            envs["LARP_DLSS_PATH"] = @"E:\n";
            check("dlss fg: LARP_DLSS_PATH from the environment", !dlssFg("", true) && dlssFg("LARP_DLSS_PATH=E:\\m", true), null);
            envs.Clear(); files.Clear();
            // a folder no path can name (a quote, <, >, |), from the Extra switches or the environment: found nowhere, and
            // nothing throws (each look runs for every state the page gets)
            files.Add(@"c:\ls\fsr\amd_fidelityfx_loader_dx12.dll"); files.Add(@"c:\ls\xess\libxess.dll");
            files.Add(@"c:\ls\dlss\nvngx_dlss.dll"); files.Add(@"c:\ls\dlss\nvngx_dlssg.dll");
            foreach (string bad in new string[] { "\"D:\\my fsr\"", "D:\\a<b>", "D:\\a|b" })
            {
                string seen = "";
                try
                {
                    bool fsr, dlss; string at;
                    Upscalers("LARP_FSR_PATH=" + bad + "\nLARP_DLSS_PATH=" + bad, envOf, has, @"C:\ls", @"D:\game", true, out fsr, out dlss, out at);
                    if (fsr) seen += "fsr ";
                    if (dlss) seen += "dlss ";
                    if (Xess("LARP_XESS_PATH=" + bad, envOf, has, @"C:\ls")) seen += "xess ";
                    if (XessFrameGeneration("LARP_XESS_PATH=" + bad, envOf, has, @"C:\ls")) seen += "xessFg ";
                    if (DlssFrameGeneration("LARP_DLSS_PATH=" + bad, envOf, has, @"C:\ls", @"D:\game", true)) seen += "dlssFg ";
                    if (SeriesSBlocked("LARP_FSR_PATH=" + bad, envOf, has, @"C:\ls", @"D:\game", false) == null) seen += "seriesS ";
                    envs["LARP_FSR_PATH"] = bad; envs["LARP_XESS_PATH"] = bad;
                    if (SeriesSBlocked("", envOf, has, @"C:\ls", @"D:\game", false) == null || Xess("", envOf, has, @"C:\ls")) seen += "environment ";
                }
                catch (Exception e) { seen = e.GetType().Name; }
                finally { envs.Clear(); }
                check("a folder no path can name is found nowhere: " + bad, seen == "", seen);
            }
            files.Clear();
            // the window's paths: %LOCALAPPDATA% and %USERPROFILE% only for whole folder names
            string profileDir = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            check("short paths: a whole folder", Places.Short(Places.LocalAppData + @"\larpslop") == @"%LOCALAPPDATA%\larpslop" &&
                  Places.Short(Places.LocalAppData) == "%LOCALAPPDATA%", Places.Short(Places.LocalAppData + @"\larpslop"));
            check("short paths: a longer folder's name is not the folder", !Places.Short(Places.LocalAppData + @"Low\x").StartsWith("%LOCALAPPDATA%L", StringComparison.Ordinal) &&
                  (profileDir.Length == 0 || !Places.Short(profileDir + @"antha\Games").StartsWith("%USERPROFILE%a", StringComparison.Ordinal)),
                  Places.Short(Places.LocalAppData + @"Low\x"));
            // FSR upscaler version. The override in Advanced has final say.
            Store fs = new Store();
            check("fsr version: none by default", !ForRun(fs, null, null, null, null).ContainsKey(FsrVersion) && FsrVersionOf(fs) == "auto", null);
            fs.Set("fsr_version", "3.1");
            check("fsr version: 3.1", Get(ForRun(fs, null, null, null, null), FsrVersion) == "3.1", null);
            fs.Set("fsr_version", "4");
            var pin4 = ForRun(fs, null, null, null, null);
            check("fsr version: request 4.x without changing frame generation", Get(pin4, FsrVersion) == "4" &&
                !pin4.ContainsKey("LARP_FRAME_GENERATION") && !pin4.ContainsKey("LARP_FRAME_GENERATOR"), null);
            fs.Set("extra", "LARP_FSR_VERSION=3.1");
            check("fsr version: Advanced wins over 4.x", Get(ForRun(fs, null, null, null, null), FsrVersion) == "3.1", null);
            fs.Set("extra", null);
            fs.Set("fsr_version", "2");
            check("fsr version: not one of the choices", !ForRun(fs, null, null, null, null).ContainsKey(FsrVersion), null);
            check("fsr version: the Extra switches'", ExtraFsrVersion("LARP_FSR_VERSION=4.1.2") == "4.1.2" && ExtraFsrVersion("") == null &&
                  Get(ForRun(fs, null, null, null, null), "LARP_FSR_VERSION") == null, null);
            check("rtx", Rtx(0x10de, "NVIDIA GeForce RTX 4060 Laptop GPU") && !Rtx(0x10de, "NVIDIA GeForce GTX 1660") && !Rtx(0x1002, "AMD Radeon RX 7900 XTX"), null);

            // what Run.Info keeps of the launcher's own environment
            ProcessStartInfo i = new ProcessStartInfo("x.exe");
            i.UseShellExecute = false;
            i.EnvironmentVariables["LARP_SHADER_REPLACE"] = @"D:\sr";
            i.EnvironmentVariables["LARP_SDL_PATH"] = @"D:\sdl";
            i.EnvironmentVariables["LARP_D3D12_DEBUG"] = "1";
            i.EnvironmentVariables["RUST_LOG"] = "trace";
            Run.Clean(i);
            check("environment", i.EnvironmentVariables["LARP_SHADER_REPLACE"] == @"D:\sr" && i.EnvironmentVariables["LARP_SDL_PATH"] == @"D:\sdl" &&
                  !i.EnvironmentVariables.ContainsKey("LARP_D3D12_DEBUG") && !i.EnvironmentVariables.ContainsKey("RUST_LOG") &&
                  i.EnvironmentVariables["NO_COLOR"] == "1", null);

            // larp's source tree is refused for a cache (a made-up tree in the temp folder)
            string root = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
            try
            {
                string tree = Path.Combine(root, "tree"), other = Path.Combine(root, "other");
                Directory.CreateDirectory(Path.Combine(tree, @"a\b"));
                Directory.CreateDirectory(other);
                File.WriteAllText(Path.Combine(tree, ".larp-root"), "");
                check(".larp-root refused", Places.LarpTree(Path.Combine(tree, @"a\b\cache")) == tree && Places.LarpTree(tree) == tree, Places.LarpTree(Path.Combine(tree, @"a\b\cache")));
                check(".larp-root elsewhere", Places.LarpTree(Path.Combine(other, "cache")) == null, Places.LarpTree(Path.Combine(other, "cache")));
            }
            catch (Exception e) { check(".larp-root", false, e.Message); }
            finally { try { Directory.Delete(root, true); } catch (Exception) { } }

            // where larp.exe and what it needs are looked for: a staged folder (scripts\stage-larpslop.ps1) and a
            // development one (<target>\launcher beside <target>\release), made up in the temp folder; the launcher's
            // own LARP_SHADER_REPLACE is set aside meanwhile
            root = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
            string shaders = Environment.GetEnvironmentVariable("LARP_SHADER_REPLACE");
            try
            {
                Environment.SetEnvironmentVariable("LARP_SHADER_REPLACE", null);
                string stage = Path.Combine(root, "LARPSLOP");
                Directory.CreateDirectory(Path.Combine(stage, "D3D12"));
                Directory.CreateDirectory(Path.Combine(stage, "shader-replace"));
                File.WriteAllText(Path.Combine(stage, "larp.exe"), "");
                Release r = Release.Find(stage);
                check("release: staged", r != null && r.Larp == Path.Combine(stage, "larp.exe") && r.Root == stage && r.Saves == Path.Combine(stage, "saves"),
                      r == null ? "none" : r.Larp);
                check("release: no D3D12Core.dll", r != null && string.Join(",", r.Missing().ToArray()) == @"D3D12\D3D12Core.dll",
                      r == null ? null : string.Join(",", r.Missing().ToArray()));
                File.WriteAllText(Path.Combine(stage, @"D3D12\D3D12Core.dll"), "");
                check("release: nothing missing", r != null && r.Missing().Count == 0, r == null ? null : string.Join(",", r.Missing().ToArray()));
                Directory.Delete(Path.Combine(stage, "shader-replace"));
                check("release: no shader-replace", r != null && string.Join(",", r.Missing().ToArray()) == "shader-replace",
                      r == null ? null : string.Join(",", r.Missing().ToArray()));
                string target = Path.Combine(root, "target"), launcher = Path.Combine(target, "launcher");
                Directory.CreateDirectory(launcher);
                Directory.CreateDirectory(Path.Combine(target, "release"));
                check("release: none", Release.Find(launcher) == null, null);
                File.WriteAllText(Path.Combine(target, @"release\larp.exe"), "");
                r = Release.Find(launcher);
                check("release: development", r != null && r.Larp == Path.Combine(target, @"release\larp.exe") && r.Saves == Path.Combine(launcher, "saves"),
                      r == null ? "none" : r.Larp);
                // a larp.exe that cannot be read (here a folder in its place, which opening refuses): every switch
                // unknown and said so, nothing thrown (the start-up's look runs on a pool thread)
                Release unread = new Release();
                unread.Larp = target;
                Dictionary<string, bool> k = null;
                try { k = unread.Knows(Progress); } catch (Exception) { }
                check("release: larp.exe unreadable", k != null && k.Count == 1 && !k[Progress] && unread.KnowsUnread, k == null ? "threw" : Json.Write(k));
            }
            catch (Exception e) { check("release", false, e.Message); }
            finally
            {
                Environment.SetEnvironmentVariable("LARP_SHADER_REPLACE", shaders);
                try { Directory.Delete(root, true); } catch (Exception) { }
            }

            // the game's search goes on past a folder it may not list (a made-up game two levels down, after one denied)
            root = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
            DirectoryInfo locked = null;
            System.Security.AccessControl.FileSystemAccessRule deny = null;
            try
            {
                locked = Directory.CreateDirectory(Path.Combine(root, "a"));
                Directory.CreateDirectory(Path.Combine(root, @"b\game"));
                File.WriteAllText(Path.Combine(root, @"b\game\game_scarlett_master.exe"), "");
                deny = new System.Security.AccessControl.FileSystemAccessRule(System.Security.Principal.WindowsIdentity.GetCurrent().User,
                    System.Security.AccessControl.FileSystemRights.ListDirectory, System.Security.AccessControl.AccessControlType.Deny);
                System.Security.AccessControl.DirectorySecurity acl = locked.GetAccessControl();
                acl.AddAccessRule(deny);
                locked.SetAccessControl(acl);
                bool denied;
                try { Directory.GetDirectories(locked.FullName); denied = false; } catch (UnauthorizedAccessException) { denied = true; }
                string exe = GameInfo.FindExe(root);
                check("game search: past a folder it may not list", !denied || exe == Path.Combine(root, @"b\game\game_scarlett_master.exe"), exe ?? "none");
            }
            catch (Exception e) { check("game search", false, e.Message); }
            finally
            {
                try
                {
                    if (deny != null)
                    {
                        System.Security.AccessControl.DirectorySecurity acl = locked.GetAccessControl();
                        acl.RemoveAccessRule(deny);
                        locked.SetAccessControl(acl);
                    }
                }
                catch (Exception) { }
                try { Directory.Delete(root, true); } catch (Exception) { }
            }

            total = count;
            return passed;
        }

        static string Get(Dictionary<string, string> d, string key) { string v; return d.TryGetValue(key, out v) ? v : null; }
    }

    // larp's lines the launcher acts on while the game runs: the count of pipelines made (crates\larp-gpu\src\pipeline\
    // make.rs, progress), the end of a batch, the title getting its input, and a relaunch (lifecycle.rs).
    static class EngineLines
    {
        public enum Kind { None, Count, BatchDone, Input, NotHeld, Relaunch, Slow, LetGo }

        // A pipeline the driver takes long to make (crates\larp-gpu\src\pipeline\make.rs, said once it has taken a
        // while), and one larp stops holding the title for (LARP_PIPELINE_LET_GO_S): its draws are dropped until it is made.
        const string SlowText = "pipeline: still being made", LetGoText = "pipeline: let go (LARP_PIPELINE_LET_GO_S)";

        // Pipelines a second for the bar's time left: over the last samples (`recentSpan` s, `recentMade` made), and from
        // 15 s into the batch 60 % of that and 40 % of the batch's own (`batchSpan` s, `batchMade`), so one slow shader
        // does not throw the time left about. Null under 5 s of samples.
        public static double? Rate(double recentSpan, long recentMade, double batchSpan, long batchMade)
        {
            if (recentSpan < 5) return null;
            double r = recentMade / recentSpan;
            if (batchSpan >= 15 && batchMade > 0) r = 0.6 * r + 0.4 * (batchMade / batchSpan);
            return Math.Round(Math.Max(0, r), 1);
        }

        // "pipelines: 41200 of 58003 made" (+ ", the title held at its menu" while it is); "pipelines: 58003 of 58003
        // made, the batch is done"
        static readonly Regex CountRx = new Regex(@"\bpipelines: (\d+) of (\d+) made(, the title held at its menu|, the batch is done)?\s*$", RegexOptions.CultureInvariant);
        // "pipelines: every queued one is made, the title gets its input made=58003"
        public const string InputText = "pipelines: every queued one is made, the title gets its input";
        // "pipelines: no thread for their progress, the title is not held at its menu error=..."
        const string NotHeldText = "pipelines: no thread for their progress, the title is not held at its menu";
        // "relaunch: started pid=1234 args=[...]"
        static readonly Regex RelaunchRx = new Regex(@"\brelaunch: started pid=(\d+)", RegexOptions.CultureInvariant);

        public static Kind Read(string line, out long made, out long of, out bool held)
        {
            made = of = -1;
            held = false;
            if (string.IsNullOrEmpty(line)) return Kind.None;
            string s = line.IndexOf('\x1B') >= 0 ? SessionStats.Plain(line) : line;
            if (s.IndexOf(SlowText, StringComparison.Ordinal) >= 0) return Kind.Slow;
            if (s.IndexOf(LetGoText, StringComparison.Ordinal) >= 0) return Kind.LetGo;
            int at = s.IndexOf("pipelines: ", StringComparison.Ordinal);
            if (at >= 0)
            {
                if (s.IndexOf(InputText, at, StringComparison.Ordinal) >= 0) return Kind.Input;
                if (s.IndexOf(NotHeldText, at, StringComparison.Ordinal) >= 0) return Kind.NotHeld;
                Match m = CountRx.Match(s);
                // (\d takes any script's digits, and a number may be too long for a long: such a line is none of these)
                if (!m.Success || !long.TryParse(m.Groups[1].Value, NumberStyles.None, CultureInfo.InvariantCulture, out made) ||
                    !long.TryParse(m.Groups[2].Value, NumberStyles.None, CultureInfo.InvariantCulture, out of)) { made = of = -1; return Kind.None; }
                if (m.Groups[3].Value == ", the batch is done") return Kind.BatchDone;
                held = m.Groups[3].Value.Length > 0;
                return Kind.Count;
            }
            Match r = s.IndexOf("relaunch: started", StringComparison.Ordinal) >= 0 ? RelaunchRx.Match(s) : Match.Empty;
            if (r.Success && long.TryParse(r.Groups[1].Value, NumberStyles.None, CultureInfo.InvariantCulture, out made)) return Kind.Relaunch;
            made = -1;
            return Kind.None;
        }

        // The process id a relaunch line names, or 0.
        public static int RelaunchPid(string line)
        {
            if (line == null || line.IndexOf("relaunch: started", StringComparison.Ordinal) < 0) return 0;
            long pid, of; bool held;
            return Read(line, out pid, out of, out held) == Kind.Relaunch && pid > 0 && pid <= int.MaxValue ? (int)pid : 0;
        }

        // The tests (--selftest): the lines as larp writes them (tracing's format, its target, the fields after the
        // message), and lines that only look like them.
        public static int SelfTest(List<string> failures, out int total)
        {
            object[][] cases = {
                // line, kind, made (or the pid), of, held
                new object[] { "2026-12-05T14:10:05.123456Z  INFO larp_gpu::pipeline::make: pipelines: 41200 of 58003 made, the title held at its menu", Kind.Count, 41200L, 58003L, true },
                new object[] { "2026-12-05T14:10:05.123456Z  INFO larp_gpu::pipeline::make: pipelines: 0 of 0 made, the title held at its menu", Kind.Count, 0L, 0L, true },
                new object[] { "2026-12-05T14:30:11.000001Z  INFO larp_gpu::pipeline::make: pipelines: 1200 of 23512 made", Kind.Count, 1200L, 23512L, false },
                new object[] { "2026-12-05T14:31:40.5Z  INFO larp_gpu::pipeline::make: pipelines: 23512 of 23512 made, the batch is done", Kind.BatchDone, 23512L, 23512L, false },
                new object[] { "2026-12-05T14:25:00.5Z  INFO larp_gpu::pipeline::make: pipelines: every queued one is made, the title gets its input made=58003", Kind.Input, -1L, -1L, false },
                new object[] { "2026-12-05T14:09:58.5Z  WARN larp_gpu::pipeline::make: pipelines: no thread for their progress, the title is not held at its menu error=out of memory", Kind.NotHeld, -1L, -1L, false },
                new object[] { "2026-12-05T15:00:00.5Z  INFO larp_hle::modules::lifecycle: relaunch: started pid=4242 args=[\"run\", \"D:\\\\g\\\\game.exe\", \"--execute\"]", Kind.Relaunch, 4242L, -1L, false },
                new object[] { "\x1B[2m2026-12-05T14:10:05.1Z\x1B[0m \x1B[32m INFO\x1B[0m \x1B[2mlarp_gpu::pipeline::make\x1B[0m\x1B[2m:\x1B[0m pipelines: 7 of 9 made", Kind.Count, 7L, 9L, false },
                new object[] { "2026-12-05T14:09:58.9Z  INFO larp_gpu::pipeline::make: pipelines: those of the title's creations in earlier runs are queued listed=81515 queued=81515 quad_mask_variants=6924 their_target_sets=2 without_a_stored_shader=0 ms=812", Kind.None, -1L, -1L, false },
                new object[] { "2026-12-05T14:31:40.6Z  INFO larp_gpu::pipeline::make: pipelines: the title's render phases are built, it was held until every queued pipeline was made queued_at_its_start=23512 ms=88000", Kind.None, -1L, -1L, false },
                new object[] { "2026-12-05T15:00:00.5Z  WARN larp_hle::modules::lifecycle: relaunch: failed, the title just ends e=access denied", Kind.None, -1L, -1L, false },
                new object[] { "pipelines: 5 of 9 made in a sentence of other words", Kind.None, -1L, -1L, false },
                new object[] { "2026-12-07T14:10:05.1Z  WARN larp_gpu::pipeline::make: pipeline: still being made (a driver's compile that may not end) s=62.0 compute=false key=0123abcd shaders=vs_1,ps_2 still_queued=3", Kind.Slow, -1L, -1L, false },
                new object[] { "2026-12-07T14:12:05.1Z  WARN larp_gpu::pipeline::make: pipeline: let go (LARP_PIPELINE_LET_GO_S): the title is not held for it, and its draws or dispatches are dropped while it is not made (LARP_SKIP_PIPELINES with one of its shaders' hashes leaves it out) s=180.0 compute=true key=0123abcd shaders=cs_9", Kind.LetGo, -1L, -1L, false },
                // numbers no long holds, and another script's digits: none of these (read on the pipe's thread, where a throw ends the launcher)
                new object[] { "2026-12-05T14:10:05.1Z  INFO larp_gpu::pipeline::make: pipelines: 99999999999999999999 of 58003 made", Kind.None, -1L, -1L, false },
                new object[] { "2026-12-05T15:00:00.5Z  INFO larp_hle::modules::lifecycle: relaunch: started pid=99999999999999999999 args=[]", Kind.None, -1L, -1L, false },
                new object[] { "2026-12-05T14:10:05.1Z  INFO larp_gpu::pipeline::make: pipelines: ١٢ of 58003 made", Kind.None, -1L, -1L, false },
            };
            int passed = 0;
            foreach (object[] c in cases)
            {
                long made, of; bool held;
                Kind k;
                try { k = Read((string)c[0], out made, out of, out held); }
                catch (Exception e) { failures.Add("engine line \"" + c[0] + "\" threw " + e.GetType().Name); continue; }
                bool ok = k == (Kind)c[1] && made == (long)c[2] && (k == Kind.Relaunch || of == (long)c[3]) && held == (bool)c[4];
                if (ok) passed++; else failures.Add("engine line \"" + c[0] + "\" gave " + k + " " + made + " " + of + " " + held);
            }
            int pid = RelaunchPid((string)cases[6][0]), none = RelaunchPid((string)cases[10][0]) + RelaunchPid((string)cases[0][0]) + RelaunchPid(null);
            if (pid == 4242 && none == 0) passed++; else failures.Add("relaunch pid: " + pid + ", from lines without one " + none);
            // the rate: none under 5 s; the last samples' alone at first; steadied by the batch's own after 15 s
            double? r0 = Rate(4, 100, 4, 100), r1 = Rate(10, 100, 10, 100), r2 = Rate(30, 30, 300, 6000);
            if (r0 == null && r1 == 10 && r2 == 8.6) passed++; else failures.Add("compile rate: " + r0 + ", " + r1 + ", " + r2);
            total = cases.Length + 2;
            return passed;
        }
    }

    // larp.exe as the game: its output to a log (and to `line`), stoppable, and followed through a relaunch.
    class Run
    {
        public Action Started;                   // (called on the waiting thread once the process is up)
        public Action<int> Followed;             // (a relaunched larp.exe is now the one followed: its process id)
        volatile bool stopped;
        public bool Stopped { get { return stopped; } }
        // A relaunch line named a larp.exe that ended before it could be followed: how the game ended is not known.
        public bool Lost { get { lock (gate) return named.Exists(delegate (int pid) { return !followed.Contains(pid); }); } }
        readonly object gate = new object();
        Process first;
        IntPtr current = IntPtr.Zero;            // the relaunched larp.exe followed now, or zero
        // under gate: the ids relaunch lines named, those processes opened as each line came (while the larp.exe that
        // started one still waits to end, so one that fails at once keeps its exit code), and the ids followed so far
        readonly List<int> named = new List<int>();
        readonly Queue<KeyValuePair<int, IntPtr>> opened = new Queue<KeyValuePair<int, IntPtr>>();
        readonly List<int> followed = new List<int>();
        int ends;                                // the pipes that reached their end (2: no larp.exe holds them now)
        readonly ManualResetEvent piped = new ManualResetEvent(false);

        public static ProcessStartInfo Info(string larp, string root, string arguments, Dictionary<string, string> env)
        {
            ProcessStartInfo i = new ProcessStartInfo(larp, arguments);
            i.UseShellExecute = false;
            i.CreateNoWindow = true;
            i.RedirectStandardOutput = true;
            i.RedirectStandardError = true;
            i.StandardOutputEncoding = Encoding.UTF8;
            i.StandardErrorEncoding = Encoding.UTF8;
            i.WorkingDirectory = root;
            Clean(i);
            foreach (KeyValuePair<string, string> p in env) i.EnvironmentVariables[p.Key] = p.Value;
            return i;
        }

        // The launcher's own environment, as the run gets it: no LARP_ switch but the folders Switches.Kept names, no
        // RUST_LOG (larp's filter falls back to it), and NO_COLOR, so tracing writes no colour codes into the pipe.
        public static void Clean(ProcessStartInfo i)
        {
            List<string> old = new List<string>();
            foreach (System.Collections.DictionaryEntry d in i.EnvironmentVariables)
            {
                string k = d.Key.ToString(), up = k.ToUpperInvariant();
                if ((up.StartsWith("LARP_", StringComparison.Ordinal) && Array.IndexOf(Switches.Kept, up) < 0) || up == "RUST_LOG") old.Add(k);
            }
            foreach (string k in old) i.EnvironmentVariables.Remove(k);
            i.EnvironmentVariables["NO_COLOR"] = "1";
        }

        // Runs to the end of the last larp.exe; its exit code (-1 when it could not start).
        public int Wait(ProcessStartInfo info, string logFile, bool append, Action<string> line)
        {
            object writing = new object();
            Directory.CreateDirectory(Path.GetDirectoryName(logFile));
            StreamWriter w = new StreamWriter(logFile, append, new UTF8Encoding(false));
            bool logging = true;                     // (under writing) the session's log still takes lines
            int lineFailed = 0;
            // A line to the session's log. One that cannot be written (the drive full) ends the log, never the game: the
            // pipes are still read to their end.
            Action<string> log = delegate (string text)
            {
                lock (writing)
                {
                    if (!logging) return;
                    try { w.WriteLine(text); }
                    catch (ObjectDisposedException) { logging = false; }
                    catch (IOException x) { logging = false; LauncherLog.Write("the session's log stopped, the game goes on: " + x.Message); }
                }
            };
            try
            {
                w.AutoFlush = true;
                log("> larp.exe " + info.Arguments + "   (" + DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture) + ")");
                // (Process calls this on a pool thread of its own: an exception out of it would end the launcher, and the
                // game at its next line to the broken pipe)
                DataReceivedEventHandler on = delegate (object sender, DataReceivedEventArgs e)
                {
                    if (e.Data == null) { if (Interlocked.Increment(ref ends) == 2) piped.Set(); return; }
                    log(e.Data);
                    try
                    {
                        int relaunched = EngineLines.RelaunchPid(e.Data);
                        if (relaunched > 0) Named(relaunched);
                        if (line != null) line(e.Data);
                    }
                    catch (Exception x)
                    {
                        if (Interlocked.Exchange(ref lineFailed, 1) == 0) LauncherLog.Write("a line of the game's could not be followed (later ones are not said): " + x);
                    }
                };
                try
                {
                    using (Process p = new Process())
                    {
                        p.StartInfo = info;
                        p.OutputDataReceived += on;
                        p.ErrorDataReceived += on;
                        p.Start();
                        lock (gate) first = p;
                        if (stopped) Kill(p);
                        p.BeginOutputReadLine();
                        p.BeginErrorReadLine();
                        try { if (Started != null) Started(); }
                        catch (Exception e) { LauncherLog.Write("the game's start could not be shown: " + e.Message); }
                        while (!p.WaitForExit(1000)) { }
                        int code = p.ExitCode;
                        // A relaunch: the new larp.exe (a child of the one that ended) is the game now.
                        int pid = p.Id;
                        DateTime born = Born(p.Handle);
                        while (true)
                        {
                            int childPid;
                            IntPtr child = Next(pid, born, out childPid);
                            // its relaunch line may still be on its way through the pipe: wait for it, or for the pipes
                            // to end (no larp.exe holds them, so none runs)
                            for (Stopwatch late = Stopwatch.StartNew(); child == IntPtr.Zero && late.ElapsedMilliseconds < 3000; )
                            {
                                bool ended = piped.WaitOne(50);
                                child = Next(pid, born, out childPid);
                                if (ended) break;
                            }
                            if (child == IntPtr.Zero) break;
                            lock (gate) { current = child; followed.Add(childPid); }
                            if (stopped) TerminateProcess(child, 1);
                            log("# LARPSLOP: larp.exe started itself again as process " + childPid + "; the session goes on with it");
                            if (Followed != null) Followed(childPid);
                            WaitForSingleObject(child, 0xFFFFFFFF);
                            uint c;
                            code = GetExitCodeProcess(child, out c) ? unchecked((int)c) : code;
                            born = Born(child);
                            lock (gate) current = IntPtr.Zero;
                            CloseHandle(child);
                            pid = childPid;
                        }
                        // both pipes read to their end (every larp.exe that held them has ended)
                        p.WaitForExit();
                        lock (gate) first = null;
                        return code;
                    }
                }
                catch (Exception e)
                {
                    log("The launcher could not start it: " + e.Message);
                    return -1;
                }
            }
            finally
            {
                lock (writing)
                {
                    logging = false;
                    // (a full drive: the last bytes the writer held are lost, not the session)
                    try { w.Dispose(); } catch (Exception) { }
                }
            }
        }

        // Ends it: the first larp.exe, or the one a relaunch started.
        public void Stop()
        {
            stopped = true;
            lock (gate)
            {
                Kill(first);
                if (current != IntPtr.Zero) TerminateProcess(current, 1);
                foreach (KeyValuePair<int, IntPtr> c in opened) TerminateProcess(c.Value, 1);
            }
        }

        // A relaunch line named this process: opened now, to be followed once the one that started it ends.
        void Named(int pid)
        {
            IntPtr h = OpenProcess(0x00100000 /* SYNCHRONIZE */ | 0x1000 /* QUERY_LIMITED_INFORMATION */ | 0x0001 /* TERMINATE */, false, (uint)pid);
            lock (gate)
            {
                if (named.Contains(pid)) { if (h != IntPtr.Zero) CloseHandle(h); return; }
                named.Add(pid);
                if (h == IntPtr.Zero) return;
                if (stopped) TerminateProcess(h, 1);
                opened.Enqueue(new KeyValuePair<int, IntPtr>(pid, h));
            }
        }

        // The larp.exe that `parent` (started at `born`) relaunched: the one its line named, else one found as its child.
        IntPtr Next(int parent, DateTime born, out int childPid)
        {
            lock (gate)
            {
                while (opened.Count > 0)
                {
                    KeyValuePair<int, IntPtr> c = opened.Dequeue();
                    if (followed.Contains(c.Key) || Born(c.Value) < born) { CloseHandle(c.Value); continue; }
                    childPid = c.Key;
                    return c.Value;
                }
            }
            IntPtr found = Child(parent, born, "larp.exe", out childPid);
            lock (gate) if (found != IntPtr.Zero && followed.Contains(childPid)) { CloseHandle(found); found = IntPtr.Zero; childPid = 0; }
            return found;
        }

        static void Kill(Process p)
        {
            if (p == null) return;
            try { if (!p.HasExited) p.Kill(); } catch (Exception) { }
        }

        // A process named `name` that `parent` started (after `born`, so not an older process that got the same id),
        // opened to wait for it, read its exit code and end it; zero when there is none.
        static IntPtr Child(int parent, DateTime born, string name, out int childPid)
        {
            childPid = 0;
            IntPtr snap = CreateToolhelp32Snapshot(2 /* TH32CS_SNAPPROCESS */, 0);
            if (snap == IntPtr.Zero || snap == new IntPtr(-1)) return IntPtr.Zero;
            try
            {
                ProcessEntry e = new ProcessEntry();
                e.Size = (uint)Marshal.SizeOf(typeof(ProcessEntry));
                for (bool more = Process32FirstW(snap, ref e); more; more = Process32NextW(snap, ref e))
                {
                    if (e.ParentId != (uint)parent || !string.Equals(e.ExeFile, name, StringComparison.OrdinalIgnoreCase)) continue;
                    IntPtr h = OpenProcess(0x00100000 /* SYNCHRONIZE */ | 0x1000 /* QUERY_LIMITED_INFORMATION */ | 0x0001 /* TERMINATE */, false, e.ProcessId);
                    if (h == IntPtr.Zero) continue;
                    if (Born(h) >= born) { childPid = (int)e.ProcessId; return h; }
                    CloseHandle(h);
                }
            }
            finally { CloseHandle(snap); }
            return IntPtr.Zero;
        }

        static DateTime Born(IntPtr process)
        {
            long created, exited, kernel, user;
            return GetProcessTimes(process, out created, out exited, out kernel, out user) ? DateTime.FromFileTimeUtc(created) : DateTime.MinValue;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct ProcessEntry
        {
            public uint Size, Usage, ProcessId;
            public IntPtr DefaultHeapId;
            public uint ModuleId, Threads, ParentId;
            public int PriorityBase;
            public uint Flags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string ExeFile;
        }

        [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint process);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool Process32FirstW(IntPtr snap, ref ProcessEntry e);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool Process32NextW(IntPtr snap, ref ProcessEntry e);
        [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenProcess(uint access, bool inherit, uint id);
        [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
        [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr h, out uint code);
        [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr h, uint code);
        [DllImport("kernel32.dll")] static extern bool GetProcessTimes(IntPtr h, out long created, out long exited, out long kernel, out long user);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);

        // The tests (--selftest, once the page is up): the search a relaunch is followed by finds the page's browser,
        // a child of this launcher started after it, and no larp.exe.
        public static int SelfTest(List<string> failures, out int total)
        {
            total = 3;
            int passed = 0;
            using (Process me = Process.GetCurrentProcess())
            {
                DateTime born = Born(me.Handle);
                int pid;
                IntPtr view = Child(me.Id, born, "msedgewebview2.exe", out pid);
                if (view != IntPtr.Zero && pid > 0) passed++; else failures.Add("run: the page's browser was not found as a child of the launcher");
                if (view != IntPtr.Zero) CloseHandle(view);
                IntPtr larp = Child(me.Id, born, "larp.exe", out pid);
                if (larp == IntPtr.Zero) passed++; else { CloseHandle(larp); failures.Add("run: a larp.exe child was found where there is none"); }
            }
            // lines the launcher fails to follow (every one throws here, and a relaunch line names a process id no long
            // holds) end neither the launcher nor the run, and the log keeps them: cmd.exe echoes two, in a hidden window
            string dir = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
            try
            {
                string logFile = Path.Combine(dir, "session.log");
                ProcessStartInfo echo = Info(Path.Combine(Environment.SystemDirectory, "cmd.exe"), dir,
                    "/c echo pipelines: 1 of 2 made& echo relaunch: started pid=99999999999999999999", new Dictionary<string, string>());
                int code = new Run().Wait(echo, logFile, false, delegate (string l) { throw new InvalidOperationException("self-test"); });
                List<string> lines = new List<string>(File.ReadAllLines(logFile)).ConvertAll(delegate (string l) { return l.Trim(); });
                if (code == 0 && lines.Contains("pipelines: 1 of 2 made") && lines.Contains("relaunch: started pid=99999999999999999999")) passed++;
                else failures.Add("run: lines it could not follow, code " + code + ": " + string.Join(" | ", lines.ToArray()));
            }
            catch (Exception e) { failures.Add("run: lines it could not follow: " + e.Message); }
            finally { try { Directory.Delete(dir, true); } catch (Exception) { } }
            return passed;
        }
    }
}
