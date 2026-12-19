// A profile contains launch choices and the picture settings also accessible through F10.
// It never changes folders, save data, input bindings, update policy or window state.
using System;
using System.Collections.Generic;
using System.IO;

namespace LarpSlop
{
    static class PlaySettings
    {
        public static readonly string[] Display = {
            "console", "resolution", "native_ultrawide", "frame_rate", "perf_panel", "fsr_version",
            "keep_game_taa", "skip_intro", "stretch", "no_tearing", "borderless"
        };
        public static readonly string[] Advanced = {
            "compatibility_mode", "rx_7900_xt_tuning", "speed_ups", "dred", "audio_lock", "dsp_convolve_off", "dsp_gain", "agility_system", "extra"
        };
        public static readonly string[] Caches = { "compile_threads", "skip_while_compiling", "dstorage_gb" };
        public static readonly string[] Game = { "minimize_on_play", "auto_backups" };
        static readonly string[][] Groups = { Display, Advanced, Caches };

        public static Store Safe(Store saved)
        {
            Store copy = saved.Copy();
            foreach (string k in Advanced) copy.Set(k, null);
            copy.Set("speed_ups", false);  // (on by default, so a cleared value would keep them)
            copy.Set("compile_threads", null);
            copy.Set("skip_while_compiling", null);
            return copy;
        }

        public static Dictionary<string, object> Capture(Store source, GameControls.Values current)
        {
            var profile = new Dictionary<string, object>();
            foreach (var keys in Groups)
                foreach (string k in keys) if (source.Raw(k) != null) profile[k] = source.Raw(k);
            foreach (var p in GameControls.Picture) profile[p.Key] = current.PictureValues[p.Key];
            profile[GameControls.MovingShadows] = current.MovingShadows ? "on" : "off";
            profile[GameControls.FirstPerson] = current.FirstPerson ? "on" : "off";
            return profile;
        }

        public static bool Unpack(Dictionary<string, object> profile, Dictionary<string, object> settings, Dictionary<string, string> picture)
        {
            if (profile == null) return false;
            foreach (var keys in Groups)
                foreach (string k in keys)
                {
                    object v;
                    if (profile.TryGetValue(k, out v) && !(v is string || v is bool)) return false;
                    settings[k] = v;
                }
            var names = new List<string> { GameControls.MovingShadows, GameControls.FirstPerson };
            foreach (var p in GameControls.Picture) names.Add(p.Key);
            // A picture key the profile lacks, or a value this launcher no longer takes (a profile saved by another
            // launcher), is left as the file has it. A profile with none of them is no profile.
            int found = 0;
            foreach (string k in names)
            {
                object v;
                if (!profile.TryGetValue(k, out v) || !(v is string) || GameControls.Checked(k, (string)v) == null) continue;
                picture[k] = (string)v;
                found++;
            }
            return found > 0;
        }

        public static readonly string[] Presets = { "Performance", "Balanced", "Quality" };
        public static bool Preset(string name, Dictionary<string, object> settings, Dictionary<string, string> picture)
        {
            int n = Array.IndexOf(Presets, name);
            if (n < 0) return false;
            settings["resolution"] = new[] { "1664x936", "1920x1080", "2560x1440" }[n];
            settings["native_ultrawide"] = null;
            settings["frame_rate"] = null; // the tested 30 fps cap
            picture["upscaler"] = "default";
            picture["upscaler_mode"] = new[] { "performance", "balanced", "quality" }[n];
            picture["texture_detail"] = new[] { "2 levels down", "1 level down", "full" }[n];
            picture["frame_generation"] = "off";
            picture[GameControls.MovingShadows] = "off";
            return true;
        }

        public static string Active(Store store, GameControls.Values current)
        {
            var settings = new Dictionary<string, object>();
            var picture = new Dictionary<string, string>();
            if (Switches.FrameRate(store) != "30" || store.Flag("native_ultrawide", false) || current.MovingShadows) return "Custom";
            foreach (var p in Switches.Further(store.Text("extra", ""), null, null, Switches.CompatibilityMode(store)))
                if (p.Key == "LARP_RESOLUTION" || p.Key == "LARP_FRAME_RATE" || p.Key == "LARP_UPSCALER" || p.Key == "LARP_UPSCALER_SCALE" ||
                    p.Key == "LARP_TEXTURE_DETAIL" || p.Key == "LARP_FRAME_GENERATION") return "Custom";
            foreach (string name in Presets)
            {
                Preset(name, settings, picture);
                if (store.Text("resolution", "") != (string)settings["resolution"]) continue;
                bool same = true;
                foreach (var kv in picture)
                    if (kv.Key != GameControls.MovingShadows && current.PictureValues[kv.Key] != kv.Value) same = false;
                if (same) return name;
            }
            return "Custom";
        }

        // Stage the INI edit with its original as a sibling backup. If the settings
        // file cannot commit, put the exact original bytes (including comments) back.
        public static string Apply(Store store, string path, Dictionary<string, object> settings, Dictionary<string, string> ini)
        {
            var changes = new List<KeyValuePair<string, string>>();
            foreach (var p in ini)
            {
                if (GameControls.Checked(p.Key, p.Value) == null) return "Unsupported setting in this profile.";
                changes.Add(p);
            }
            string backup = path + "." + Guid.NewGuid().ToString("N") + ".bak";
            if (changes.Count > 0)
            {
                string error = GameControls.Write(path, changes, settings.Count == 0 ? null : backup);
                if (error != null)
                {
                    // (the runtime's own words, in its language, go to the log only)
                    LauncherLog.Write("game settings write: " + error);
                    PutBack(backup, path);
                    return "Couldn’t write the game settings. Check that " + Places.Short(path) + " isn’t read-only or open in another program.";
                }
            }
            if (settings.Count == 0) return null;
            foreach (var p in settings) store.Set(p.Key, p.Value);
            if (!store.Save())
            {
                if (changes.Count > 0)
                {
                    try
                    {
                        if (File.Exists(backup)) File.Replace(backup, path, null);
                        else File.Delete(path);
                    }
                    catch (Exception e)
                    {
                        LauncherLog.Write("settings rollback: " + e.Message);
                        if (!PutBack(backup, path))
                            return store.LastError + " Couldn’t restore settings.ini. Check the game data folder for " + Path.GetFileName(backup) + ".";
                    }
                }
                return store.LastError;
            }
            try { if (File.Exists(backup)) File.Delete(backup); }
            catch (Exception e) { LauncherLog.Write("old settings backup: " + e.Message); }
            return null;
        }

        // The original settings.ini back under its name where a replace that failed half-way left it only under the
        // backup's (ReplaceFile's ERROR_UNABLE_TO_MOVE_REPLACEMENT and _2). Whether it was moved back.
        static bool PutBack(string backup, string path)
        {
            try
            {
                if (File.Exists(path) || !File.Exists(backup)) return false;
                File.Move(backup, path);
                LauncherLog.Write("settings.ini put back from " + Path.GetFileName(backup));
                return true;
            }
            catch (Exception e) { LauncherLog.Write("settings.ini put back: " + e.Message); return false; }
        }
    }

    partial class MainForm
    {
        // Only called by --selftest, in its own disposable home.
        void ProfileTests(Action<string, Action> must)
        {
            must("safe launch uses a copy", delegate
            {
                Store normal = new Store();
                normal.Set("resolution", "1920x1080");
                normal.Set("extra", "LARP_FRAME_RATE=43");
                normal.Set("agility_system", true);
                normal.Set("compile_threads", "max");
                normal.Set("dred", true);
                var env = Switches.ForRun(PlaySettings.Safe(normal), null, null, null, null);
                if (env["LARP_FRAME_RATE"] != "30" || env.ContainsKey(Switches.Dred) || env.ContainsKey("LARP_AGILITY") ||
                    env.ContainsKey(Switches.Workers) || env["LARP_RESOLUTION"] != "1920x1080" || !normal.Flag("dred", false) ||
                    normal.Text("extra", "") != "LARP_FRAME_RATE=43") throw new Exception("override or mutation");
            });
            if (Catalog.Find(Switches.XtTuning) != null)
            {
                must("Safe launch skips XT tuning once and keeps the FSR 4 request", delegate
                {
                    var normal = new Store();
                    normal.Set("rx_7900_xt_tuning", true);
                    normal.Set("fsr_version", "4");
                    var safe = Switches.ForRun(PlaySettings.Safe(normal), null, null, null, null);
                    var next = Switches.ForRun(normal, null, null, null, null);
                    if (safe.ContainsKey(Switches.XtTuning) || next[Switches.XtTuning] != "1" ||
                        safe[Switches.FsrVersion] != "4" || next[Switches.FsrVersion] != "4")
                        throw new Exception("XT or FSR choice lost");
                });
                must("Advanced reset and profiles preserve separate XT and FSR choices", delegate
                {
                    if (Program.TestHome == null || Places.Home != Program.TestHome) throw new Exception("self-test not isolated");
                    if (!String.IsNullOrEmpty(Set("rx7900XtTuning", true)) || !String.IsNullOrEmpty(Set("fsrVersion", "4")) ||
                        ProfileAction("save", "XT") != null) throw new Exception("capture failed");
                    if (ProfileAction("reset", "advanced") != null || Switches.Rx7900XtTuning(store) ||
                        Switches.FsrVersionOf(store) != "4") throw new Exception("reset changed the wrong choices");
                    if (!String.IsNullOrEmpty(Set("fsrVersion", "auto")) || ProfileAction("load", "XT") != null ||
                        !Switches.Rx7900XtTuning(store) || Switches.FsrVersionOf(store) != "4")
                        throw new Exception("profile choices lost");
                    if (ProfileAction("delete", "XT") != null || ProfileAction("reset", "advanced") != null ||
                        !String.IsNullOrEmpty(Set("fsrVersion", "auto"))) throw new Exception("cleanup failed");
                });
            }
            must("profile storage and preset round trip", delegate
            {
                if (Program.TestHome == null || Places.Home != Program.TestHome) throw new Exception("self-test not isolated");
                store.Set("cache_dir", "original");
                store.Set("auto_backups", "5");
                store.Set("extra", "LARP_FRAME_RATE=43");
                if (ProfileAction("save", "Desk") != null) throw new Exception("capture failed");
                if (ProfileAction("save", "Desk") == null) throw new Exception("silent overwrite");
                if (!(Store.Load().Raw("profiles") is Dictionary<string, object>)) throw new Exception("not persisted");
                if (ProfileAction("reset", "advanced") != null) throw new Exception("reset failed");
                store.Set("cache_dir", null);
                foreach (string label in PlaySettings.Presets)
                    if (ProfileAction("preset", label) != null || PlaySettings.Active(store, controls) != label)
                        throw new Exception(label + " ineffective");
                if (ProfileAction("load", "Desk") != null || store.Text("extra", "") != "LARP_FRAME_RATE=43" ||
                    store.Raw("cache_dir") != null || AutoSaves.Keep(store) != 5) throw new Exception("restored the wrong choices");
                if (ProfileAction("delete", "Desk") != null || Profiles().Count > 0) throw new Exception("not removed");
            });
            must("locked settings roll back the picture and the pending changes", delegate
            {
                if (Program.TestHome == null || Places.Home != Program.TestHome) throw new Exception("self-test not isolated");
                string path = GameControls.FilePath;
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                File.WriteAllText(path, "# preserve this comment\r\n[controls]\r\nmouse_look=off\r\n");
                string before = File.ReadAllText(path);
                Store saved = Store.Load();
                saved.Set("resolution", "1280x720");
                if (!saved.Save()) throw new Exception(saved.LastError);
                using (FileStream held = File.Open(Places.SettingsFile, FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                    var settings = new Dictionary<string, object> { { "resolution", "1920x1080" } };
                    var picture = new Dictionary<string, string> { { "gamma", "20" } };
                    if (PlaySettings.Apply(saved, path, settings, picture) == null) throw new Exception("false success");
                }
                if (saved.Text("resolution", "") != "1280x720" || File.ReadAllText(path) != before ||
                    !saved.Save() || Store.Load().Text("resolution", "") != "1280x720") throw new Exception("rollback failed");
            });
            must("a profile saved by another launcher's picture keys still loads", delegate
            {
                var profile = new Dictionary<string, object>();
                profile[GameControls.MovingShadows] = "off";
                profile[GameControls.FirstPerson] = "default";
                foreach (var p in GameControls.Picture) profile[p.Key] = "default";
                profile.Remove("gamma");                 // (a key this launcher has and the profile lacks)
                profile["upscaler"] = "warp";            // (a value this launcher no longer takes)
                var settings = new Dictionary<string, object>();
                var picture = new Dictionary<string, string>();
                if (!PlaySettings.Unpack(profile, settings, picture) || picture.ContainsKey("gamma") || picture.ContainsKey("upscaler") ||
                    picture["upscaler_mode"] != "default" || picture[GameControls.MovingShadows] != "off") throw new Exception("refused or changed: " + Json.Write(picture));
                if (PlaySettings.Unpack(new Dictionary<string, object>(), settings, new Dictionary<string, string>())) throw new Exception("an empty profile was taken");
            });
            must("a settings.ini that can't be written is named, without the runtime's words", delegate
            {
                if (Program.TestHome == null || Places.Home != Program.TestHome) throw new Exception("self-test not isolated");
                string path = GameControls.FilePath;
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                string original = File.Exists(path) ? File.ReadAllText(path) : null;
                try
                {
                    File.WriteAllText(path, "[picture]\r\ngamma = 15\r\n");
                    string before = File.ReadAllText(path), said;
                    using (FileStream held = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Read))
                        said = PlaySettings.Apply(new Store(), path, new Dictionary<string, object>(), new Dictionary<string, string> { { "gamma", "20" } });
                    if (said != "Couldn’t write the game settings. Check that " + Places.Short(path) + " isn’t read-only or open in another program." ||
                        File.ReadAllText(path) != before) throw new Exception(said ?? "false success");
                }
                finally
                {
                    if (original != null) File.WriteAllText(path, original); else File.Delete(path);
                }
            });
            must("automatic backups: a folder that is no save is nothing to back up, a damaged save is named", delegate
            {
                string root = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
                try
                {
                    string saves = Path.Combine(root, "saves"), auto = Path.Combine(root, "auto");
                    // what a game stopped during its first save leaves (larp removes it at its next start)
                    Directory.CreateDirectory(Path.Combine(saves, @"SARC0001~0000000000000001\v1.new"));
                    File.WriteAllText(Path.Combine(saves, @"SARC0001~0000000000000001\v1.new\0"), "half");
                    if (AutoSaves.Before(saves, auto, 3) != null || AutoSaves.Failure != null || AutoSaves.Files(auto).Count != 0)
                        throw new Exception("a leftover folder refused: " + AutoSaves.Failure);
                    string damaged = Path.Combine(saves, @"SARC0002~0000000000000002\v1");
                    Directory.CreateDirectory(damaged);
                    File.WriteAllText(Path.Combine(damaged, "manifest"), "cut");
                    string said = AutoSaves.Before(saves, auto, 3);
                    if (said == null || AutoSaves.Failure != said || said.IndexOf("SARC0002~0000000000000002", StringComparison.Ordinal) < 0 ||
                        said.IndexOf("Something unexpected", StringComparison.Ordinal) >= 0) throw new Exception("not named: " + said);
                    if (AutoSaves.Before(saves, auto, 0) != null || AutoSaves.Failure != null) throw new Exception("kept with backups off");
                }
                finally { try { Directory.Delete(root, true); } catch (Exception) { } }
            });
            must("automatic backups stay in order after the clock went back", delegate
            {
                string root = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
                try
                {
                    string saves = Path.Combine(root, "saves"), auto = Path.Combine(root, "auto");
                    string v1 = Path.Combine(saves, @"SARC0003~0000000000000003\v1");
                    Directory.CreateDirectory(v1);
                    using (MemoryStream m = new MemoryStream())
                    {
                        foreach (string part in new[] { "SARC0003", "Three", "Save Game Data" })
                        {
                            byte[] b = System.Text.Encoding.UTF8.GetBytes(part);
                            m.Write(BitConverter.GetBytes((uint)b.Length), 0, 4);
                            m.Write(b, 0, b.Length);
                        }
                        File.WriteAllBytes(Path.Combine(v1, "manifest"), m.ToArray());
                    }
                    File.WriteAllBytes(Path.Combine(v1, "0"), new byte[64]);
                    Directory.CreateDirectory(auto);
                    string ahead = Path.Combine(auto, "auto-29991231-2359590000000-0badc0de.zip");   // (named while the clock ran ahead)
                    File.WriteAllText(ahead, "not these saves");
                    AutoSaves.Capture(saves, auto, 3);
                    AutoSaves.Capture(saves, auto, 3);       // (the same saves: compared with the newest, so no second copy)
                    List<string> kept = AutoSaves.Files(auto);
                    if (kept.Count != 2 || kept[1] != ahead || string.CompareOrdinal(Path.GetFileName(kept[0]), Path.GetFileName(ahead)) <= 0)
                        throw new Exception(string.Join(", ", kept.ConvertAll(delegate (string f) { return Path.GetFileName(f); }).ToArray()));
                }
                finally { try { Directory.Delete(root, true); } catch (Exception) { } }
            });
            must("a cut-off settings file is set aside and the launcher starts from its defaults", delegate
            {
                if (Program.TestHome == null || Places.Home != Program.TestHome) throw new Exception("self-test not isolated");
                string kept = File.Exists(Places.SettingsFile) ? File.ReadAllText(Places.SettingsFile) : null;
                try
                {
                    foreach (string cut in new[] { "", " \r\n", "\0\0\0\0\0\0\0\0", "{\"exe\":\"D:\\\\ga", "{\"a\":{\"b\":[1]},\"c\":\"}\\\"}", "{\"profiles\":{\"p:Desk\":{\"x\":1}}" })
                    {
                        foreach (string old in Directory.GetFiles(Places.Home, "settings.json.*.bad")) File.Delete(old);
                        File.WriteAllText(Places.SettingsFile, cut);
                        Store s = Store.Load();
                        string[] aside = Directory.GetFiles(Places.Home, "settings.json.*.bad");
                        if (s.LastError != null || File.Exists(Places.SettingsFile) || aside.Length != 1 || File.ReadAllText(aside[0]) != cut)
                            throw new Exception("not set aside: " + Json.Write(cut) + " " + s.LastError);
                        s.Set("window", "new");
                        if (!s.Save() || Store.Load().Text("window", "") != "new") throw new Exception("no fresh start after " + Json.Write(cut));
                    }
                }
                finally
                {
                    foreach (string old in Directory.GetFiles(Places.Home, "settings.json.*.bad")) File.Delete(old);
                    if (kept != null) File.WriteAllText(Places.SettingsFile, kept); else File.Delete(Places.SettingsFile);
                }
            });
            must("unreadable settings are preserved", delegate
            {
                if (Program.TestHome == null || Places.Home != Program.TestHome) throw new Exception("self-test not isolated");
                // (a whole object that does not read, as a hand edit leaves: not set aside)
                File.WriteAllText(Places.SettingsFile, "{broken}");
                Store bad = Store.Load();
                bad.Set("window", "new");
                if (bad.LastError == null || bad.LastError.IndexOf(Places.Short(Places.Home), StringComparison.OrdinalIgnoreCase) < 0 || bad.Save() ||
                    File.ReadAllText(Places.SettingsFile) != "{broken}") throw new Exception("original lost");
            });
            must("a hand edit after or inside a whole settings object is left in place, never set aside", delegate
            {
                if (Program.TestHome == null || Places.Home != Program.TestHome) throw new Exception("self-test not isolated");
                string kept = File.Exists(Places.SettingsFile) ? File.ReadAllText(Places.SettingsFile) : null;
                try
                {
                    foreach (string edit in new[] { "{\"cache_dir\":\"D:\\\\caches\"}\r\n// my note", "{\"cache_dir\":\"D:\\\\caches\"}x", "{\"a\":1,}", "{\"a\":{\"b\":1}}}" })
                    {
                        foreach (string old in Directory.GetFiles(Places.Home, "settings.json.*.bad")) File.Delete(old);
                        File.WriteAllText(Places.SettingsFile, edit);
                        Store s = Store.Load();
                        // (read as it is, or refused with its words and kept for the player to fix: never defaults in silence)
                        if (Directory.GetFiles(Places.Home, "settings.json.*.bad").Length != 0 || !File.Exists(Places.SettingsFile) || File.ReadAllText(Places.SettingsFile) != edit ||
                            (s.LastError == null && Json.Read(edit).Count == 0)) throw new Exception("set aside or lost: " + Json.Write(edit));
                    }
                }
                finally
                {
                    foreach (string old in Directory.GetFiles(Places.Home, "settings.json.*.bad")) File.Delete(old);
                    if (kept != null) File.WriteAllText(Places.SettingsFile, kept); else File.Delete(Places.SettingsFile);
                }
            });
        }

        Dictionary<string, object> Profiles()
        {
            var saved = store.Raw("profiles") as Dictionary<string, object>;
            return saved == null ? new Dictionary<string, object>() : new Dictionary<string, object>(saved);
        }

        object ProfileState()
        {
            var names = new List<string>();
            foreach (string key in Profiles().Keys) if (key.StartsWith("p:", StringComparison.Ordinal)) names.Add(key.Substring(2));
            names.Sort(StringComparer.CurrentCultureIgnoreCase);
            return new { names = names, last = store.Text("last_working_at", ""), preset = PlaySettings.Active(store, controls) };
        }

        string ProfileAction(string action, string name)
        {
            if (busy != null || gameRun != null || updater.Applying || importing || backingUp) return "Wait until the current job has finished.";
            name = (name ?? "").Trim();
            var profiles = Profiles();
            string key = "p:" + name;
            if (action == "delete" || action == "save" || action == "replace")
            {
                if (name.Length == 0 || name.Length > 40 || name.IndexOfAny(new[] { '\n', '\r', '\0' }) >= 0) return "Use a name between 1 and 40 characters.";
                if (action == "save" && profiles.ContainsKey(key)) return "A profile with that name already exists.";
                if (action != "save" && !profiles.ContainsKey(key)) return "Profile no longer available.";
                if (action == "delete") profiles.Remove(key);
                else
                {
                    ReadControls();
                    if (controlsError != null) return "Couldn’t read the game’s settings.";
                    profiles[key] = PlaySettings.Capture(store, controls);
                }
                store.Set("profiles", profiles);
                return store.Save() ? null : store.LastError;
            }
            var settings = new Dictionary<string, object>();
            var ini = new Dictionary<string, string>();
            if (action == "reset")
            {
                string[] keys;
                switch (name)
                {
                    case "game": keys = PlaySettings.Game; break;
                    case "caches": keys = PlaySettings.Caches; break;
                    case "advanced": keys = PlaySettings.Advanced; break;
                    case "display":
                        keys = PlaySettings.Display;
                        foreach (var p in GameControls.Picture) ini[p.Key] = "default";
                        ini[GameControls.MovingShadows] = "off";
                        ini[GameControls.FirstPerson] = "default";
                        break;
                    case "controls":
                        keys = new string[0];
                        ReadControls();
                        if (controlsError != null) return "Couldn’t read the game’s settings.";
                        foreach (string layout in new[] { "pc", "pad" })
                            foreach (var p in GameControls.Defaults(controls, layout)) ini[p.Key] = p.Value;
                        foreach (string k in new[] { GameControls.Layout, GameControls.MouseLook, GameControls.RawMouse,
                            GameControls.Sensitivity, GameControls.Invert, GameControls.Ease, GameControls.ThrottleEase,
                            GameControls.Prompts, GameControls.VehicleCamera }) ini[k] = "default";
                        break;
                    default: return "Unknown settings category.";
                }
                foreach (string k in keys) settings[k] = null;
            }
            else if (action == "preset")
            {
                if (!PlaySettings.Preset(name, settings, ini)) return "Unknown preset.";
            }
            else if (action == "load" || action == "restore")
            {
                object data;
                if (action == "restore") data = store.Raw("last_working");
                else profiles.TryGetValue(key, out data);
                if (!PlaySettings.Unpack(data as Dictionary<string, object>, settings, ini)) return "This profile is missing or can’t be read.";
            }
            else return "Unknown profile action.";
            string error = PlaySettings.Apply(store, GameControls.FilePath, settings, ini);
            if (ini.Count > 0) ReadControls();
            return error;
        }
    }
}
