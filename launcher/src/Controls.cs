// LARPSLOP launcher: the keyboard and the mouse. Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
//
// Their settings live in the game's own settings file, the one larp's F10 menu writes: <data>\<title id>\settings.ini
// (crates\larp-hle\src\settings\file.rs), in two sections of their own. [controls] holds the keyboard's layout, mouse
// look and its speed, steering and throttle ease, and the button prompts; [keys] one line per action, key_<id> = <keys>; and one line of
// the title's own graphics in its [untested] section, rt_dynamic_shadows, and larp's first_person in [picture] (both in
// Settings, Display). The launcher reads that file
// and changes it one line at a time the way larp does, so Settings, Controls and the F10 menu's Controls and Keys
// pages change the same values. Nothing here is ever passed to larp.exe in its environment: an environment variable
// would fix the option in the F10 menu. While the game runs the launcher writes nothing (larp would write over it at
// its next menu change); the file is read again once the game has closed.
//
// The two tables below are the contract between larp and LARPSLOP (kbm-contract.md, 6 Dec 2026): a larp-hle test reads
// them from this file to check both sides agree, so they keep their exact form, one row a string, no padding.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

namespace LarpSlop
{
    static class GameControls
    {
        // id|layout|mode|label|default keys. Modes: foot (on foot), vehicle (at any vehicle's controls), both, aiming (on
        // foot with the aim key held), driving (at the controls of a vehicle that does not fly), flying (at an aircraft's
        // controls), map (pause menu, any seat). Shared actions use both. The PC layout's keys follow the player's seat.
        public static readonly string[] Actions = {
            "forward|pc|foot|Move forward|W",
            "back|pc|foot|Move back|S",
            "left|pc|foot|Move left|A",
            "right|pc|foot|Move right|D",
            "sprint|pc|foot|Run, again to sprint|Shift",
            "jump|pc|foot|Jump, climb|Space",
            "crouch|pc|foot|Crouch|Ctrl, X",
            "shoot|pc|foot|Shoot|LMB",
            "aim|pc|foot|Aim|RMB",
            "interact|pc|foot|Interact|E",
            "cover|pc|foot|Cover|Q",
            "camera|pc|foot|Camera (hold)|V",
            "swap_weapon|pc|aiming|Swap weapon (while aiming)|WheelUp, WheelDown",
            "accelerate|pc|driving|Accelerate|W",
            "brake|pc|driving|Brake, reverse|S",
            "steer_left|pc|vehicle|Steer left|A",
            "steer_right|pc|vehicle|Steer right|D",
            "lean_forward|pc|driving|Lean forward|Shift",
            "lean_back|pc|driving|Lean back|Ctrl",
            "handbrake|pc|vehicle|Handbrake|Space",
            "vehicle_shoot|pc|vehicle|Shoot from the vehicle|LMB",
            "sidearm|pc|vehicle|Draw a sidearm|RMB",
            "horn|pc|vehicle|Horn, nitrous|E",
            "radio|pc|vehicle|Radio (hold)|Q",
            "headlights|pc|vehicle|Headlights|H",
            "duck|pc|vehicle|Duck|X",
            "vehicle_camera|pc|vehicle|Camera (hold)|V",
            "fly_nose_down|pc|flying|Aircraft: nose down|W",
            "fly_nose_up|pc|flying|Aircraft: nose up|S",
            "fly_throttle|pc|flying|Aircraft: throttle|Shift",
            "fly_brake|pc|flying|Aircraft: brake|Ctrl",
            "map_up|pc|map|Pan map up|W",
            "map_down|pc|map|Pan map down|S",
            "map_left|pc|map|Pan map left|A",
            "map_right|pc|map|Pan map right|D",
            "map_zoom_in|pc|map|Zoom map in|WheelUp, LMB",
            "map_zoom_out|pc|map|Zoom map out|WheelDown, RMB",
            "map_next_tab|pc|map|Next menu tab|Q",
            "map_recenter|pc|map|Recenter map|Shift",
            "enter_exit|pc|both|Get in, get out|F",
            "switch_mode|pc|both|Switch on-foot/vehicle keys|CapsLock",
            "reload|pc|both|Reload, melee|R",
            "zoom|pc|both|Zoom (while aiming)|MMB",
            "focus|pc|both|Focus mode (L3 + R3)|none",
            "look_behind|pc|both|Look behind (hold)|C",
            "loadout|pc|both|Loadout (hold), holster|Tab",
            "detonate|pc|both|Detonate|G",
            "partner_menu|pc|both|Partner menu (hold)|Alt",
            "hud|pc|both|HUD and objective|Z",
            "map|pc|both|Map|M, P",
            "pause|pc|both|Pause|Esc",
            "accept|pc|both|Menus: accept|Enter",
            "menu_back|pc|both|Menus: back|Backspace",
            "phone_up|pc|both|Phone, D-pad up|Up",
            "phone_down|pc|both|Phone, D-pad down|Down",
            "phone_left|pc|both|Phone, D-pad left|Left",
            "phone_right|pc|both|Phone, D-pad right|Right",
            "rs_up|pc|both|Right stick up|I",
            "rs_down|pc|both|Right stick down|K",
            "rs_left|pc|both|Right stick left|J",
            "rs_right|pc|both|Right stick right|L",
            "pad_a|pad|both|A|Enter",
            "pad_b|pad|both|B|Backspace",
            "pad_x|pad|both|X|X",
            "pad_y|pad|both|Y|Y",
            "pad_lb|pad|both|LB|Q",
            "pad_rb|pad|both|RB|E",
            "pad_lt|pad|both|LT|Z",
            "pad_rt|pad|both|RT|C",
            "pad_menu|pad|both|Menu|Esc",
            "pad_view|pad|both|View|Tab",
            "pad_up|pad|both|D-pad up|Up",
            "pad_down|pad|both|D-pad down|Down",
            "pad_left|pad|both|D-pad left|Left",
            "pad_right|pad|both|D-pad right|Right",
            "pad_ls_up|pad|both|Left stick up|W",
            "pad_ls_down|pad|both|Left stick down|S",
            "pad_ls_left|pad|both|Left stick left|A",
            "pad_ls_right|pad|both|Left stick right|D",
            "pad_rs_up|pad|both|Right stick up|I",
            "pad_rs_down|pad|both|Right stick down|K",
            "pad_rs_left|pad|both|Right stick left|J",
            "pad_rs_right|pad|both|Right stick right|L",
            "pad_focus|pad|both|Focus mode (L3 + R3)|none",
            "pad_l3|pad|both|Left stick click|F",
            "pad_r3|pad|both|Right stick click|H",
        };

        // name|vk hex|shown as. F9 and F10 are larp's own (the performance panel, the settings menu): never bound.
        public static readonly string[] Keys = {
            "A|41|A",
            "B|42|B",
            "C|43|C",
            "D|44|D",
            "E|45|E",
            "F|46|F",
            "G|47|G",
            "H|48|H",
            "I|49|I",
            "J|4A|J",
            "K|4B|K",
            "L|4C|L",
            "M|4D|M",
            "N|4E|N",
            "O|4F|O",
            "P|50|P",
            "Q|51|Q",
            "R|52|R",
            "S|53|S",
            "T|54|T",
            "U|55|U",
            "V|56|V",
            "W|57|W",
            "X|58|X",
            "Y|59|Y",
            "Z|5A|Z",
            "0|30|0",
            "1|31|1",
            "2|32|2",
            "3|33|3",
            "4|34|4",
            "5|35|5",
            "6|36|6",
            "7|37|7",
            "8|38|8",
            "9|39|9",
            "F1|70|F1",
            "F2|71|F2",
            "F3|72|F3",
            "F4|73|F4",
            "F5|74|F5",
            "F6|75|F6",
            "F7|76|F7",
            "F8|77|F8",
            "F11|7A|F11",
            "F12|7B|F12",
            "Enter|0D|Enter",
            "Esc|1B|Esc",
            "Tab|09|Tab",
            "Backspace|08|Backspace",
            "Space|20|Space",
            "Up|26|Up",
            "Down|28|Down",
            "Left|25|Left",
            "Right|27|Right",
            "Shift|A0|Shift",
            "RShift|A1|Right Shift",
            "Ctrl|A2|Ctrl",
            "RCtrl|A3|Right Ctrl",
            "Alt|A4|Alt",
            "RAlt|A5|Right Alt",
            "CapsLock|14|Caps Lock",
            "Insert|2D|Insert",
            "Delete|2E|Delete",
            "Home|24|Home",
            "End|23|End",
            "PageUp|21|Page Up",
            "PageDown|22|Page Down",
            "Num0|60|Num 0",
            "Num1|61|Num 1",
            "Num2|62|Num 2",
            "Num3|63|Num 3",
            "Num4|64|Num 4",
            "Num5|65|Num 5",
            "Num6|66|Num 6",
            "Num7|67|Num 7",
            "Num8|68|Num 8",
            "Num9|69|Num 9",
            "NumMultiply|6A|Num *",
            "NumAdd|6B|Num +",
            "NumSubtract|6D|Num -",
            "NumDecimal|6E|Num .",
            "NumDivide|6F|Num /",
            "Semicolon|BA|;",
            "Equals|BB|=",
            "Comma|BC|,",
            "Minus|BD|-",
            "Period|BE|.",
            "Slash|BF|/",
            "Backquote|C0|`",
            "LBracket|DB|[",
            "Backslash|DC|\\",
            "RBracket|DD|]",
            "Quote|DE|'",
            "IntlBackslash|E2|< >",
            "LMB|01|Left mouse",
            "RMB|02|Right mouse",
            "MMB|04|Middle mouse",
            "Mouse4|05|Mouse 4",
            "Mouse5|06|Mouse 5",
            "WheelUp|0E|Wheel up",
            "WheelDown|0F|Wheel down",
        };

        // The page's capture (app.js VK and SIDE): a key by its Windows virtual key, KeyboardEvent.keyCode in WebView2,
        // which follows the keyboard layout as larp's GetAsyncKeyState does (Z on a German keyboard is Z, A on a French
        // one A); rows "41|A", the virtual key in two hex digits. The left and right Shift, Ctrl and Alt share one key code
        // each, so those go by KeyboardEvent.code: rows "ShiftLeft|Shift". Esc cancels a capture and F7 switches the game's
        // first-person view, so neither is taken; a key with no name here goes as 0xNN (the page's own refusals: F9, F10,
        // the Windows keys, the menu key, media keys). The build's self-check compares the page's own table with this one.
        // (SideCodes and MouseButtons come first: BuildBrowserCodes reads them as the class starts.)
        public static readonly string[] SideCodes = {
            "ShiftLeft|Shift", "ShiftRight|RShift", "ControlLeft|Ctrl", "ControlRight|RCtrl", "AltLeft|Alt", "AltRight|RAlt",
        };
        // MouseEvent.button 0 to 4 -> key name (the wheel: deltaY < 0 WheelUp, > 0 WheelDown). With the buttons swapped in
        // Windows the page exchanges 0 and 2: MouseEvent.button is the logical button, larp reads the physical one.
        public static readonly string[] MouseButtons = { "LMB", "MMB", "RMB", "Mouse4", "Mouse5" };
        public static readonly string[] BrowserCodes = BuildBrowserCodes();

        static string[] BuildBrowserCodes()
        {
            List<string> c = new List<string>();
            foreach (string row in Keys)
            {
                string[] p = row.Split('|');
                if (p.Length != 3 || Array.IndexOf(MouseButtons, p[0]) >= 0 || p[0] == "WheelUp" || p[0] == "WheelDown" || p[0] == "Esc" || p[0] == "F7") continue;
                bool side = false;
                foreach (string s in SideCodes) if (s.EndsWith("|" + p[0], StringComparison.Ordinal)) side = true;
                if (!side) c.Add(p[1] + "|" + p[0]);
            }
            c.AddRange(SideCodes);
            return c.ToArray();
        }

        // The two as one line, the way the page's LarpSlop.keyCodes() writes its own: code=name sorted by the code (the
        // virtual keys' hex and the side codes, ordinal), joined by commas, then a |, then the mouse buttons' names in order.
        public static string PageCodes()
        {
            List<string> rows = new List<string>(BrowserCodes);
            rows.Sort(delegate (string a, string b) { return string.CompareOrdinal(a.Split('|')[0], b.Split('|')[0]); });
            return string.Join(",", rows.ConvertAll(delegate (string r) { return r.Replace('|', '='); }).ToArray()) + "|" + string.Join(",", MouseButtons);
        }

        // ---------------------------------------------------------------- the tables, read

        public class Act
        {
            public string Id, Layout, Mode, Label;
            public string[] Default;
            public string Line { get { return "key_" + Id; } }
        }
        public class Key { public string Name, Shown; public int Vk; }

        public static readonly List<Act> All = new List<Act>();
        static readonly Dictionary<string, Act> byId = new Dictionary<string, Act>(StringComparer.Ordinal);
        static readonly Dictionary<string, Key> byName = new Dictionary<string, Key>(StringComparer.OrdinalIgnoreCase);
        static readonly Dictionary<int, Key> byVk = new Dictionary<int, Key>();
        // names larp also reads (in any case)
        static readonly Dictionary<string, string> aliases = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) {
            { "Back", "Backspace" }, { "Caps", "CapsLock" }, { "X1", "Mouse4" }, { "X2", "Mouse5" },
        };
        // F9, F10: larp's own (as a hex VK too)
        const int F9 = 0x78, F10 = 0x79;

        static GameControls()
        {
            foreach (string row in Keys)
            {
                string[] p = row.Split('|');
                if (p.Length != 3) continue;
                int vk;
                if (!int.TryParse(p[1], NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out vk)) continue;
                Key k = new Key { Name = p[0], Vk = vk, Shown = p[2] };
                if (!byName.ContainsKey(k.Name)) byName[k.Name] = k;
                if (!byVk.ContainsKey(vk)) byVk[vk] = k;
            }
            foreach (string row in Actions)
            {
                string[] p = row.Split('|');
                if (p.Length != 5) continue;
                Act a = new Act { Id = p[0], Layout = p[1], Mode = p[2], Label = p[3], Default = ParseKeys(p[4]) ?? new string[0] };
                All.Add(a);
                if (!byId.ContainsKey(a.Id)) byId[a.Id] = a;
            }
        }

        public static Act Find(string id) { Act a; return id != null && byId.TryGetValue(id, out a) ? a : null; }

        // name -> shown as, for the page: the table's, except the punctuation keys (virtual keys 0xBA to 0xF5), which carry
        // what they type on the keyboard layout in use (Ö for Backquote on a German keyboard, ! for 0xDF on a French one).
        // On a US layout every key shows as the table has it.
        public static Dictionary<string, object> Shown()
        {
            IntPtr hkl = IntPtr.Zero;
            try { hkl = GetKeyboardLayout(0); } catch (Exception) { }
            return Shown(delegate (int vk)
            {
                if (hkl == IntPtr.Zero) return null;
                try
                {
                    uint typed = MapVirtualKeyExW((uint)vk, MapVkToChar, hkl);
                    char c = (char)(typed & 0xFFFF), up = char.ToUpperInvariant(c);
                    // (a capital where Shift on the same key types it: Ö on a German keyboard, ù stays on a French one)
                    short shifted = up != c ? VkKeyScanExW(up, hkl) : (short)-1;
                    return CapText(c, shifted != -1 && (shifted & 0xFF) == vk && ((shifted >> 8) & 0xFF) == 1);
                }
                catch (Exception) { return null; }
            });
        }

        // The same, `cap` giving what a virtual key types on the layout (null: nothing, or not known).
        public static Dictionary<string, object> Shown(Func<int, string> cap)
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            foreach (Key k in byName.Values) d[k.Name] = k.Shown;
            for (int vk = 0xBA; vk <= 0xF5; vk++)
            {
                if (vk == 0xE5 || vk == 0xE7) continue;     // (the input method's and the typed character's own codes)
                string t = cap(vk);
                if (t == null) continue;
                Key k;
                if (!byVk.TryGetValue(vk, out k)) d[HexName(vk)] = t;
                // (a US layout's < > key types \: it keeps the table's caps)
                else if (!(vk == 0xE2 && t == "\\")) d[k.Name] = t;
            }
            return d;
        }

        // A key's cap from the character it types without Shift (a dead key: its accent), in capitals where Shift types
        // the capital on that key; null for none, a control character, a space or a combining accent.
        public static string CapText(char c, bool capital)
        {
            if (c <= ' ' || char.IsControl(c) || char.IsWhiteSpace(c) || char.IsSurrogate(c)) return null;
            UnicodeCategory u = CharUnicodeInfo.GetUnicodeCategory(c);
            if (u == UnicodeCategory.NonSpacingMark || u == UnicodeCategory.SpacingCombiningMark || u == UnicodeCategory.EnclosingMark) return null;
            return (capital ? char.ToUpperInvariant(c) : c).ToString();
        }

        const uint MapVkToChar = 2;      // MAPVK_VK_TO_CHAR: the character in the low word, the top bit for a dead key
        [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
        [DllImport("user32.dll")] static extern uint MapVirtualKeyExW(uint code, uint mapType, IntPtr hkl);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern short VkKeyScanExW(char c, IntPtr hkl);

        // Windows' "switch primary and secondary buttons": the page's mouse buttons are the logical ones, larp's the
        // physical ones (GetAsyncKeyState), so the page exchanges left and right when this is on.
        public static bool MouseSwapped()
        {
            try { return System.Windows.Forms.SystemInformation.MouseButtonsSwapped; } catch (Exception) { return false; }
        }

        // A virtual key's name in the file: the table's, else 0xNN; null for none (0, 0xFF, F9, F10).
        public static string NameOfVk(int vk)
        {
            if (vk < 0x01 || vk > 0xFE || vk == F9 || vk == F10) return null;
            Key k;
            return byVk.TryGetValue(vk, out k) ? k.Name : HexName(vk);
        }

        // A key name's virtual key (any case, an earlier name, or 0xNN); -1 for none.
        public static int VkOf(string name)
        {
            string n = name != null ? NameOf(name.Trim()) : null;
            Key k;
            if (n == null) return -1;
            if (byName.TryGetValue(n, out k)) return k.Vk;
            return int.Parse(n.Substring(2), NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture);
        }

        static string HexName(int vk) { return "0x" + vk.ToString("X2", CultureInfo.InvariantCulture); }

        // ---------------------------------------------------------------- the file

        public static string FilePath { get { return Path.Combine(Places.Data, Places.TitleId + @"\settings.ini"); } }

        public const string Section = "controls", KeysSection = "keys";
        public const string Layout = "keyboard_layout", MouseLook = "mouse_look", RawMouse = "raw_mouse", Sensitivity = "mouse_sensitivity",
                            Invert = "mouse_invert", Ease = "steering_ease", ThrottleEase = "throttle_ease", Prompts = "button_prompts", VehicleCamera = "vehicle_auto_center";
        // One of the title's own graphics switches, on the F10 menu's Untested page (crates\larp-game\src\settings.rs): its
        // ray-traced shadows of moving objects (Settings, Display). On is the console's own; off takes its hitches away on
        // our card (6 Dec 2026: the longest frame 1.3 s -> 0.29 s, every 5 s in the world at the 30 cap).
        public const string MovingShadows = "rt_dynamic_shadows", UntestedSection = "untested";
        // The title's first-person view, which no control of its own reaches: larp's switch on the F10 menu's Picture page
        // (crates\larp-game\src\settings.rs, first_person; crates\larp-hle\src\firstperson.rs), F7 in the game. Off
        // unless the file says on.
        public const string FirstPerson = "first_person", PictureSection = "picture";
        // larp's picture settings Settings, Display writes (crates\larp-game\src\settings.rs, Page::Picture, the file's
        // [picture] section): each key with its choices as the file writes them and the number larp also takes for one
        // (crates\larp-hle\src\settings.rs, parse: a choice's text in any case, or its number). `default` is larp's own
        // (Target::layer_default: DLSS where the card has it, else FSR; XeSS only when picked; quality; sharpening off; frame generation off;
        // full texture detail) or the title's (motion blur, gamma 15). An Extra switch (LARP_UPSCALER ...) wins over the
        // file for its run; these are never passed as switches, so the F10 menu keeps them.
        public sealed class Pic
        {
            public readonly string Key;
            public readonly string[] Texts;
            public readonly double[] Nums;
            public Pic(string key, string[] texts, double[] nums) { Key = key; Texts = texts; Nums = nums; }
            public string Of(string raw) { return Choice(raw, Texts, Nums); }
        }

        // A choice as larp takes it from the file (crates\larp-hle\src\settings.rs, parse): its text in any case, or its
        // number (`nums`, in the order of `texts`); null for anything else. The other names larp knows for some choices
        // (button prompts: ps, kb ...) come from the environment only, never from the file.
        static string Choice(string raw, string[] texts, double[] nums)
        {
            string t = (raw ?? "").Trim().ToLowerInvariant();
            int i = Array.IndexOf(texts, t);
            if (i >= 0) return texts[i];
            double n;
            if (!double.TryParse(t, NumberStyles.AllowLeadingSign | NumberStyles.AllowDecimalPoint | NumberStyles.AllowExponent, CultureInfo.InvariantCulture, out n)) return null;
            for (i = 0; i < nums.Length; i++) if (Math.Abs(nums[i] - n) < 1e-4) return texts[i];
            return null;
        }
        static Pic P(string key, string[] texts, double[] nums) { return new Pic(key, texts, nums); }
        static string[] Steps(int least, int most, double by, out double[] nums)
        {
            List<string> t = new List<string>();
            List<double> n = new List<double>();
            for (int i = least; i <= most; i++) { n.Add(i * by); t.Add((i * by).ToString("0.#", CultureInfo.InvariantCulture)); }
            nums = n.ToArray();
            return t.ToArray();
        }
        public static readonly Pic[] Picture = MakePicture();
        static Pic[] MakePicture()
        {
            double[] sharpNums, gammaNums;
            string[] sharp = Steps(0, 10, 0.1, out sharpNums), gamma = Steps(0, 30, 1, out gammaNums);
            sharp[0] = "off";
            return new Pic[] {
                P("upscaler", new[] { "off", "dlss", "fsr", "xess" }, new[] { 0.0, 1, 2, 3 }),
                P("upscaler_mode", new[] { "quality", "balanced", "performance", "ultra performance" }, new[] { 2.0 / 3, 0.58, 0.5, 1.0 / 3 }),
                P("upscaler_sharpening", sharp, sharpNums),
                P("frame_generation", new[] { "off", "2x", "3x", "4x" }, new[] { 0.0, 1, 2, 3 }),
                P("frame_generator", new[] { "dlss", "fsr", "xess", "fsr hybrid" }, new[] { 1.0, 2, 3, 4 }),
                P("texture_detail", new[] { "full", "1 level down", "2 levels down" }, new[] { 0.0, 1, 2 }),
                P("motion_blur", new[] { "off", "on" }, new[] { 0.0, 1 }),
                P("gamma", gamma, gammaNums),
            };
        }
        public static Pic PictureOf(string key) { foreach (Pic p in Picture) if (p.Key == key) return p; return null; }
        public static readonly string[] Eases = { "off", "100", "150", "200", "250", "300" };
        // The keyboard's throttle eased in a vehicle (crates\larp-game\src\settings.rs, throttle_ease): the milliseconds
        // from none to full and back, so tapping the key holds it part-way; off unless the file says otherwise.
        public static readonly string[] ThrottleEases = { "off", "200", "300", "400", "600", "800" };
        // The button pictures the game shows (crates\larp-game\src\prompts.rs, Choice), read once as the game starts: auto
        // (PlayStation symbols with a PlayStation pad connected, the keys' caps with no pad, else Xbox), xbox, playstation, keys.
        public static readonly string[] PromptChoices = { "auto", "xbox", "playstation", "keys" };
        // When the game turns the camera back behind a vehicle (crates\larp-game\src\settings.rs, vehicle_auto_center):
        // auto, once the mouse has been still for 1.5 s; off, never; on, the game's own.
        public static readonly string[] VehicleCameraChoices = { "auto", "off", "on" };
        public const double SensitivityLeast = 0.25, SensitivityMost = 3, SensitivityStep = 0.05;
        // Each choice's number, which larp also takes from the file (crates\larp-game\src\settings.rs: SWITCH, the
        // layouts, the eases in milliseconds, the prompts, the vehicle camera).
        static readonly string[] Switch = { "off", "on" }, Layouts = { "pc", "pad" };
        static readonly double[] SwitchNums = { 0, 1 }, LayoutNums = { 0, 1 }, EaseNums = { 0, 100, 150, 200, 250, 300 },
                                 ThrottleEaseNums = { 0, 200, 300, 400, 600, 800 }, PromptNums = { 0, 1, 2, 3 }, VehicleCameraNums = { 0, 1, 2 };
        // Where larp keeps its compiled pipelines when not in the cache folder (apps\larp\src\run.rs, pipelines_dir): a
        // line of the file in any section, read as it is (CacheMove.PipelinesAt).
        public const string PipelineCacheDir = "pipeline_cache_dir";

        // What the file says, each value as larp takes it: its default where the file has no line for it, says
        // `default`, or has a value larp does not take (larp warns of that one in its log and uses the default too).
        public class Values
        {
            public string Layout = "pc";
            public bool MouseLook = true, RawMouse = true, Invert;
            public double Sensitivity = 1;
            public string Ease = "200";
            public string ThrottleEase = "off";
            public string Prompts = "auto";
            public bool MovingShadows = true;           // (`default`: the title's own, on)
            public bool FirstPerson;                    // (`default`: off)
            public string VehicleCamera = "auto";
            // the picture settings (Picture): each key's value as the file writes it, or "default"
            public readonly Dictionary<string, string> PictureValues = new Dictionary<string, string>(StringComparer.Ordinal);
            public readonly Dictionary<string, string[]> KeysOf = new Dictionary<string, string[]>(StringComparer.Ordinal);
            public readonly Dictionary<string, string> Raw = new Dictionary<string, string>(StringComparer.Ordinal);   // the key's last line's value
            public readonly List<string> NotTaken = new List<string>();                                                 // "key = value", for the log

            public string[] KeysFor(Act a) { string[] k; return KeysOf.TryGetValue(a.Id, out k) ? k : a.Default; }
            // the action's keys differ from its default (in any order)
            public bool Changed(Act a) { return !Same(KeysFor(a), a.Default); }
        }

        // The file read (a missing file: every default, no error). `error`: why it could not be read (the defaults then).
        public static Values Read(string path, out string error)
        {
            error = null;
            try
            {
                if (!File.Exists(path)) return FromLines(new List<string>());
                bool crlf;
                return FromLines(Lines(File.ReadAllText(path, Encoding.UTF8), out crlf));
            }
            catch (Exception e)
            {
                error = e.Message;
                return FromLines(new List<string>());
            }
        }

        public static Values FromLines(List<string> lines)
        {
            Values v = new Values();
            // (larp reads keys in any section; the last line of a key is the one that counts)
            foreach (string l in lines)
            {
                string key, value;
                if (Entry(l, out key, out value)) v.Raw[key] = value;
            }
            string raw;
            if (v.Raw.TryGetValue(Layout, out raw)) v.Layout = Take(v, Layout, raw, Choice(raw, Layouts, LayoutNums), "pc");
            if (v.Raw.TryGetValue(MouseLook, out raw)) v.MouseLook = Take(v, MouseLook, raw, Choice(raw, Switch, SwitchNums), "on") == "on";
            if (v.Raw.TryGetValue(RawMouse, out raw)) v.RawMouse = Take(v, RawMouse, raw, Choice(raw, Switch, SwitchNums), "on") == "on";
            if (v.Raw.TryGetValue(Invert, out raw)) v.Invert = Take(v, Invert, raw, Choice(raw, Switch, SwitchNums), "off") == "on";
            if (v.Raw.TryGetValue(Ease, out raw)) v.Ease = Take(v, Ease, raw, Choice(raw, Eases, EaseNums), "200");
            if (v.Raw.TryGetValue(ThrottleEase, out raw)) v.ThrottleEase = Take(v, ThrottleEase, raw, Choice(raw, ThrottleEases, ThrottleEaseNums), "off");
            if (v.Raw.TryGetValue(Prompts, out raw)) v.Prompts = Take(v, Prompts, raw, Choice(raw, PromptChoices, PromptNums), "auto");
            if (v.Raw.TryGetValue(MovingShadows, out raw)) v.MovingShadows = Take(v, MovingShadows, raw, Choice(raw, Switch, SwitchNums), "on") == "on";
            if (v.Raw.TryGetValue(FirstPerson, out raw)) v.FirstPerson = Take(v, FirstPerson, raw, Choice(raw, Switch, SwitchNums), "off") == "on";
            if (v.Raw.TryGetValue(VehicleCamera, out raw)) v.VehicleCamera = Take(v, VehicleCamera, raw, Choice(raw, VehicleCameraChoices, VehicleCameraNums), "auto");
            foreach (Pic p in Picture)
                v.PictureValues[p.Key] = v.Raw.TryGetValue(p.Key, out raw) ? Take(v, p.Key, raw, p.Of(raw), "default") : "default";
            if (v.Raw.TryGetValue(Sensitivity, out raw))
            {
                double s = SensitivityOf(raw);
                if (double.IsNaN(s) && !IsDefault(raw)) v.NotTaken.Add(Sensitivity + " = " + raw);
                v.Sensitivity = double.IsNaN(s) ? 1 : s;
            }
            foreach (Act a in All)
            {
                if (!v.Raw.TryGetValue(a.Line, out raw)) continue;
                string[] keys = ParseKeys(raw);
                if (keys == null && !IsDefault(raw)) v.NotTaken.Add(a.Line + " = " + raw);
                if (keys != null) v.KeysOf[a.Id] = keys;
            }
            return v;
        }

        static bool IsDefault(string raw) { return raw.Trim().Equals("default", StringComparison.OrdinalIgnoreCase); }

        // raw's value when it is one of `choices` (in any case), else null
        static string OneOf(string raw, params string[] choices)
        {
            string t = raw.Trim().ToLowerInvariant();
            return Array.IndexOf(choices, t) >= 0 ? t : null;
        }

        static string Take(Values v, string key, string raw, string got, string otherwise)
        {
            if (got != null) return got;
            if (!IsDefault(raw)) v.NotTaken.Add(key + " = " + raw);
            return otherwise;
        }

        // A sensitivity larp takes from the file: one of its choices, 0.25 to 3 in steps of 0.05, by its text or its
        // number (written with a point), as that step; NaN for anything else (1.33, and `default`).
        public static double SensitivityOf(string raw)
        {
            double s;
            if (!double.TryParse(raw.Trim(), NumberStyles.AllowLeadingSign | NumberStyles.AllowDecimalPoint | NumberStyles.AllowExponent, CultureInfo.InvariantCulture, out s)) return double.NaN;
            double stepped = Math.Round(Math.Round(s / SensitivityStep) * SensitivityStep, 2);
            return Math.Abs(stepped - s) < 1e-4 && stepped >= SensitivityLeast - 1e-9 && stepped <= SensitivityMost + 1e-9 ? stepped : double.NaN;
        }

        // A sensitivity as the file has it: on the slider's step of 0.05, two decimals at most (1, 1.35, 0.5).
        public static string SensitivityText(double s)
        {
            double stepped = Math.Round(Math.Round(s / SensitivityStep) * SensitivityStep, 2);
            return stepped.ToString("0.##", CultureInfo.InvariantCulture);
        }

        // ---------------------------------------------------------------- key lists

        // A [keys] value as larp reads it: key names (any case; `0x01` to `0xFE` for any key; Back, Caps, X1 and X2 too)
        // split at commas or spaces, each name once, in the order given; `none`: no key (an empty list). Null for
        // `default`, and for anything larp does not take (one name it does not know, F9 or F10, nothing at all).
        static readonly char[] Splits = { ',', ' ', '\t' };
        public static string[] ParseKeys(string value)
        {
            string t = (value ?? "").Trim();
            if (t.Length == 0 || t.Equals("default", StringComparison.OrdinalIgnoreCase)) return null;
            if (t.Equals("none", StringComparison.OrdinalIgnoreCase)) return new string[0];
            List<string> names = new List<string>();
            foreach (string part in t.Split(Splits, StringSplitOptions.RemoveEmptyEntries))
            {
                string name = NameOf(part);
                if (name == null) return null;
                if (!names.Contains(name)) names.Add(name);
            }
            return names.Count > 0 ? names.ToArray() : null;
        }

        // One key's name as the file writes it (Ctrl, Space, 0x91 for a key that has no name here), or null.
        public static string NameOf(string part)
        {
            string alias;
            if (aliases.TryGetValue(part, out alias)) part = alias;
            Key k;
            if (byName.TryGetValue(part, out k)) return k.Name;
            Match m = Regex.Match(part, "^0[xX]([0-9a-fA-F]{1,2})$");
            if (!m.Success) return null;
            int vk = int.Parse(m.Groups[1].Value, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture);
            if (vk < 0x01 || vk > 0xFE || vk == F9 || vk == F10) return null;
            return byVk.TryGetValue(vk, out k) ? k.Name : "0x" + vk.ToString("X2", CultureInfo.InvariantCulture);
        }

        // A key list as the file writes it: "Ctrl, X"; "none" for no key.
        public static string KeysText(string[] keys) { return keys == null || keys.Length == 0 ? "none" : string.Join(", ", keys); }

        static bool Same(string[] a, string[] b)
        {
            if (a.Length != b.Length) return false;
            foreach (string x in a) if (Array.IndexOf(b, x) < 0) return false;
            return true;
        }

        // ---------------------------------------------------------------- what the page may set

        // The line's value for a setting the page asks for (`name` the file's key, `value` the page's), or null when it
        // is not one the launcher writes: a [controls] value larp takes, `default`, or one key's name for a key_ line.
        public static string Checked(string name, string value)
        {
            value = (value ?? "").Trim();
            if (value.Equals("default", StringComparison.OrdinalIgnoreCase))
                return name == Layout || name == MouseLook || name == RawMouse || name == Invert || name == Ease || name == ThrottleEase || name == Sensitivity || name == Prompts ||
                       name == MovingShadows || name == FirstPerson || name == VehicleCamera || PictureOf(name) != null || IsKeyLine(name) ? "default" : null;
            Pic pic = PictureOf(name);
            if (pic != null) return pic.Of(value);
            switch (name)
            {
                case Layout: return OneOf(value, "pc", "pad");
                case MouseLook: case RawMouse: case Invert: case MovingShadows: case FirstPerson: return OneOf(value, "on", "off");
                case Ease: return OneOf(value, Eases);
                case ThrottleEase: return OneOf(value, ThrottleEases);
                case Prompts: return OneOf(value, PromptChoices);
                case VehicleCamera: return OneOf(value, VehicleCameraChoices);
                case Sensitivity:
                    // (the page's slider: any number from 0.25 to 3, written on its step)
                    double s;
                    if (!double.TryParse(value, NumberStyles.AllowLeadingSign | NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out s)) return null;
                    return s >= SensitivityLeast - 1e-9 && s <= SensitivityMost + 1e-9 ? SensitivityText(s) : null;
            }
            if (!IsKeyLine(name)) return null;
            // (one to KeysMost keys, as the file writes them, or none: Settings, Controls' list of an action's keys; never
            // F7, larp's first-person switch, which flips the view whatever else it is bound to: gameinput.rs. larp still
            // reads F7 from the file.)
            string[] keys = ParseKeys(value);
            return keys != null && keys.Length <= KeysMost && Array.IndexOf(keys, "F7") < 0 ? KeysText(keys) : null;
        }

        // The most keys Settings, Controls gives one action (larp takes any number; three fit its box).
        public const int KeysMost = 3;

        static bool IsKeyLine(string name) { return name != null && name.StartsWith("key_", StringComparison.Ordinal) && Find(name.Substring(4)) != null; }

        // The line written once for the moving shadows (Launcher.MovingShadowsOffOnce): `off` where the file has no value
        // of the player's for them (no line, `default`, or one larp does not take); null where it has on or off.
        public static string MovingShadowsOnce(Values v)
        {
            string raw;
            return v.Raw.TryGetValue(MovingShadows, out raw) && Choice(raw, Switch, SwitchNums) != null ? null : "off";
        }

        public static string SectionOf(string name)
        {
            return name.StartsWith("key_", StringComparison.Ordinal) ? KeysSection : name == MovingShadows ? UntestedSection
                 : name == FirstPerson || PictureOf(name) != null ? PictureSection : Section;
        }

        // "Reset all keys": `default` for each of the layout's actions whose line says anything else.
        public static List<KeyValuePair<string, string>> Defaults(Values v, string layout)
        {
            List<KeyValuePair<string, string>> changes = new List<KeyValuePair<string, string>>();
            foreach (Act a in All)
            {
                string raw;
                if (a.Layout == layout && v.Raw.TryGetValue(a.Line, out raw) && !IsDefault(raw)) changes.Add(new KeyValuePair<string, string>(a.Line, "default"));
            }
            return changes;
        }

        // ---------------------------------------------------------------- the file's lines, edited as larp edits them

        // A file's text as its lines (larp's str::lines: "\n" or "\r\n" ends a line; no last empty line for the last
        // newline). `crlf`: its lines end in "\r\n", so they are written back so.
        public static List<string> Lines(string text, out bool crlf)
        {
            crlf = text.Contains("\r\n");
            List<string> lines = new List<string>(text.Split('\n'));
            if (lines.Count > 0 && lines[lines.Count - 1].Length == 0) lines.RemoveAt(lines.Count - 1);
            for (int i = 0; i < lines.Count; i++) if (lines[i].EndsWith("\r", StringComparison.Ordinal)) lines[i] = lines[i].Substring(0, lines[i].Length - 1);
            return lines;
        }

        public static string Text(List<string> lines, bool crlf)
        {
            string nl = crlf ? "\r\n" : "\n";
            return string.Join(nl, lines.ToArray()) + nl;
        }

        // A `key = value` line, as larp reads one (file.rs, entry): not blank, not a comment (; or #), not a [section];
        // the key before the first =, the value after it up to a ; or #, both trimmed.
        public static bool Entry(string line, out string key, out string value)
        {
            key = value = null;
            string t = line.Trim();
            if (t.Length == 0 || t[0] == ';' || t[0] == '#' || t[0] == '[') return false;
            int eq = t.IndexOf('=');
            if (eq < 0) return false;
            key = t.Substring(0, eq).Trim();
            string v = t.Substring(eq + 1);
            int c = v.IndexOfAny(new char[] { ';', '#' });
            value = (c >= 0 ? v.Substring(0, c) : v).Trim();
            return true;
        }

        // `key = value` as larp's File::set writes it: in place of the key's last line (in any section); a key the file
        // does not have goes after the last entry of its section (or right under its header); a section the file does
        // not have is added at its end, after a blank line (none in an empty file). Every other line stays as it is.
        public static void Set(List<string> lines, string key, string value, string section)
        {
            string line = key + " = " + value;
            for (int i = lines.Count - 1; i >= 0; i--)
            {
                string k, v;
                if (Entry(lines[i], out k, out v) && k == key) { lines[i] = line; return; }
            }
            string header = "[" + section + "]";
            int start = lines.FindIndex(delegate (string l) { return l.Trim() == header; });
            if (start >= 0)
            {
                int end = start + 1;
                while (end < lines.Count && !lines[end].Trim().StartsWith("[", StringComparison.Ordinal)) end++;
                int after = start;
                for (int i = end - 1; i > start; i--)
                {
                    string k, v;
                    if (Entry(lines[i], out k, out v)) { after = i; break; }
                }
                lines.Insert(after + 1, line);
                return;
            }
            if (lines.Count > 0) lines.Add("");
            lines.Add(header);
            lines.Add(line);
        }

        // The changes (the file's key -> its value) made to the file at `path` as larp makes them, then the file put in
        // its place: written to settings.ini.new, then that moved over it (a file that is not there yet: one holding
        // only these lines). Null when done, else why not.
        public static string Write(string path, List<KeyValuePair<string, string>> changes, string backup = null)
        {
            return Write(path, changes, backup, File.Replace);
        }

        // (`replace`: File.Replace; the self-test's own stands in for ReplaceFile's failures)
        static string Write(string path, List<KeyValuePair<string, string>> changes, string backup, Action<string, string, string> replace)
        {
            string tmp = path + ".new";
            bool written = false;
            try
            {
                bool crlf = false;
                List<string> lines = File.Exists(path) ? Lines(File.ReadAllText(path, Encoding.UTF8), out crlf) : new List<string>();
                foreach (KeyValuePair<string, string> c in changes) Set(lines, c.Key, c.Value, SectionOf(c.Key));
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                File.WriteAllText(tmp, Text(lines, crlf), new UTF8Encoding(false));
                written = true;
                if (File.Exists(path)) replace(tmp, path, backup);
                else File.Move(tmp, path);
                return null;
            }
            catch (Exception e)
            {
                // ReplaceFile can fail half way with settings.ini gone: error 1176 without a backup name (the old file
                // deleted, the new one still settings.ini.new), 1177 with one (the old file under the backup name). The new
                // file is then moved into its place, or kept as settings.ini.new if even that fails. Otherwise it goes.
                if (written && !File.Exists(path) && File.Exists(tmp))
                {
                    try { File.Move(tmp, path); return null; } catch (Exception) { return e.Message; }
                }
                try { if (File.Exists(tmp)) File.Delete(tmp); } catch (Exception) { }
                return e.Message;
            }
        }

        // ---------------------------------------------------------------- the tests (--selftest)

        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0, count = 0;
            Action<string, bool, string> check = delegate (string name, bool ok, string seen)
            {
                count++;
                if (ok) passed++; else failures.Add("controls " + name + (seen != null ? ": got " + seen : ""));
            };
            Func<string[], string> show = delegate (string[] k) { return k == null ? "(null)" : "[" + string.Join("|", k) + "]"; };

            // the tables: every row well formed, as the contract has them
            Regex id = new Regex("^[a-z0-9_]+$");
            List<string> bad = new List<string>(), ids = new List<string>();
            foreach (string row in Actions)
            {
                string[] p = row.Split('|');
                bool ok = p.Length == 5 && id.IsMatch(p[0]) && !ids.Contains(p[0]) && (p[1] == "pc" || p[1] == "pad") &&
                          Array.IndexOf(new string[] { "foot", "vehicle", "both", "aiming", "driving", "flying", "map" }, p[2]) >= 0 && (p[1] == "pc" || p[2] == "both") &&
                          p[3].Length > 0 && p[3] == p[3].Trim() && p[4] == p[4].Trim() && ParseKeys(p[4]) != null &&
                          (p[4] == "none") == (p[0] == "focus" || p[0] == "pad_focus") &&
                          KeysText(ParseKeys(p[4])) == p[4];
                if (!ok) bad.Add(row);
                if (p.Length > 0) ids.Add(p[0]);
            }
            check("actions: every row well formed", bad.Count == 0, string.Join(" ; ", bad.ToArray()));
            check("actions: 61 PC and 25 pad ones", All.FindAll(delegate (Act a) { return a.Layout == "pc"; }).Count == 61 &&
                  All.FindAll(delegate (Act a) { return a.Layout == "pad"; }).Count == 25 && All.Count == Actions.Length, All.Count.ToString(CultureInfo.InvariantCulture));
            List<string> longer = All.FindAll(delegate (Act a) { return a.Label.Length > 30; }).ConvertAll(delegate (Act a) { return a.Label; });
            check("actions: no label over 30 characters (the F10 menu's column)", longer.Count == 0, string.Join(", ", longer.ToArray()));
            bad.Clear();
            List<string> names = new List<string>(), vks = new List<string>();
            foreach (string row in Keys)
            {
                string[] p = row.Split('|');
                int vk;
                bool ok = p.Length == 3 && Regex.IsMatch(p[0], "^[A-Za-z0-9]+$") && !names.Contains(p[0].ToLowerInvariant()) && Regex.IsMatch(p[1], "^[0-9A-F]{2}$") &&
                          int.TryParse(p[1], NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out vk) && vk >= 1 && vk <= 0xFE && vk != F9 && vk != F10 &&
                          !vks.Contains(p[1]) && p[2].Length > 0 && p[2] == p[2].Trim();
                if (!ok) bad.Add(row);
                if (p.Length == 3) { names.Add(p[0].ToLowerInvariant()); vks.Add(p[1]); }
            }
            check("keys: every row well formed", bad.Count == 0, string.Join(" ; ", bad.ToArray()));
            check("keys: 102 of them", Keys.Length == 102 && byName.Count == 102 && byVk.Count == 102, Keys.Length.ToString(CultureInfo.InvariantCulture));
            check("keys: F9 and F10 are larp's", NameOf("F9") == null && NameOf("F10") == null && NameOf("0x78") == null && NameOf("0x79") == null, null);
            bad.Clear();
            foreach (Act a in All) foreach (string k in a.Default) if (!byName.ContainsKey(k)) bad.Add(a.Id + ": " + k);
            check("actions: every default key a known name", bad.Count == 0, string.Join(", ", bad.ToArray()));
            // no default key pressed by two actions at once (one layout; on foot and aiming meet, vehicle meets driving and
            // flying, which never meet each other, and both meets every mode)
            bad.Clear();
            foreach (Act a in All)
                foreach (Act b in All)
                    if (string.CompareOrdinal(a.Id, b.Id) < 0 && Meet(a, b))
                        foreach (string k in a.Default) if (Array.IndexOf(b.Default, k) >= 0) bad.Add(a.Id + "/" + b.Id + ": " + k);
            check("actions: no default key bound twice in one mode", bad.Count == 0, string.Join(", ", bad.ToArray()));

            // the page's capture: every virtual key the contract lists to the name of that key, every side code to a known
            // name; every key name but Esc (which cancels a capture) and F7 (the first-person switch) reachable from a key,
            // a mouse button or the wheel
            bad.Clear();
            List<string> codes = new List<string>(), reached = new List<string>();
            foreach (string row in BrowserCodes)
            {
                string[] p = row.Split('|');
                bool vkRow = p.Length == 2 && Regex.IsMatch(p[0], "^[0-9A-F]{2}$");
                if (p.Length != 2 || codes.Contains(p[0]) || !byName.ContainsKey(p[1]) || byName[p[1]].Name != p[1] ||
                    (vkRow ? byName[p[1]].Vk != int.Parse(p[0], NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture) : Array.IndexOf(SideCodes, row) < 0)) bad.Add(row);
                if (p.Length == 2) { codes.Add(p[0]); reached.Add(p[1]); }
            }
            check("browser codes: each to its key's name", bad.Count == 0, string.Join(" ; ", bad.ToArray()));
            check("browser codes: 87 virtual keys and the 6 side codes", BrowserCodes.Length == 93 && codes.Contains("5A") && codes.Contains("59") && codes.Contains("0D") &&
                  codes.Contains("E2") && codes.Contains("ShiftRight") && codes.Contains("AltRight") && !codes.Contains("1B") && !codes.Contains("76") && !codes.Contains("78") &&
                  !codes.Contains("79") && !codes.Contains("10") && !codes.Contains("11") && !codes.Contains("12") && !codes.Contains("A0") && !codes.Contains("A5") &&
                  !codes.Contains("01") && !codes.Contains("0E") && !codes.Contains("5B") && !codes.Contains("5D"),
                  BrowserCodes.Length.ToString(CultureInfo.InvariantCulture));
            reached.AddRange(MouseButtons);
            reached.Add("WheelUp"); reached.Add("WheelDown");
            List<string> unreached = new List<string>();
            foreach (Key k in byName.Values) if (!reached.Contains(k.Name)) unreached.Add(k.Name);
            unreached.Sort(string.CompareOrdinal);
            check("browser codes: every key but Esc and F7 can be pressed on the page", string.Join(",", unreached.ToArray()) == "Esc,F7", string.Join(", ", unreached.ToArray()));
            check("page codes: one line, sorted", PageCodes().StartsWith("08=Backspace,09=Tab,0D=Enter,", StringComparison.Ordinal) &&
                  PageCodes().Contains(",59=Y,5A=Z,") && PageCodes().EndsWith(",ShiftRight=RShift|LMB,MMB,RMB,Mouse4,Mouse5", StringComparison.Ordinal), PageCodes());

            // virtual keys and names, both ways (the page writes 0xNN for a key with no name)
            bad.Clear();
            foreach (Key k in byName.Values) if (NameOfVk(k.Vk) != k.Name || VkOf(k.Name) != k.Vk || VkOf(k.Name.ToLowerInvariant()) != k.Vk) bad.Add(k.Name);
            check("virtual keys: every name both ways", bad.Count == 0, string.Join(", ", bad.ToArray()));
            check("virtual keys: no name, 0xNN both ways", NameOfVk(0xDF) == "0xDF" && VkOf("0xdf") == 0xDF && NameOfVk(0x0C) == "0x0C" && VkOf("0x0C") == 0x0C &&
                  NameOfVk(0x91) == "0x91" && VkOf("0X91") == 0x91 && VkOf("0x5a") == 0x5A && NameOfVk(0x76) == "F7" && VkOf("Back") == 0x08 && VkOf("x2") == 0x06, null);
            check("virtual keys: none for F9, F10 and out of range", NameOfVk(0x78) == null && NameOfVk(0x79) == null && NameOfVk(0) == null && NameOfVk(0xFF) == null &&
                  NameOfVk(-1) == null && NameOfVk(0x100) == null && VkOf("F10") == -1 && VkOf("0x79") == -1 && VkOf("Foo") == -1 && VkOf(null) == -1, null);
            // the key a German (QWERTZ) and a French (AZERTY) keyboard gives the page, as Windows' virtual key, by the
            // contract's table (else 0xNN): the key labelled Z binds Z, the one labelled A binds A, Ö binds what larp reads for it
            Func<int, string> byPage = delegate (int vk)
            {
                string hex = vk.ToString("X2", CultureInfo.InvariantCulture);
                foreach (string row in BrowserCodes) if (row.StartsWith(hex + "|", StringComparison.Ordinal)) return row.Substring(3);
                return NameOfVk(vk);
            };
            check("browser codes: QWERTZ Z, Y, Ö, #, <", byPage(0x5A) == "Z" && byPage(0x59) == "Y" && byPage(0xC0) == "Backquote" && byPage(0xBF) == "Slash" &&
                  byPage(0xE2) == "IntlBackslash", byPage(0x5A) + " " + byPage(0xC0));
            check("browser codes: AZERTY A, Q, W, M, !, Num 5 with Num Lock off", byPage(0x41) == "A" && byPage(0x51) == "Q" && byPage(0x57) == "W" && byPage(0x4D) == "M" &&
                  byPage(0xDF) == "0xDF" && byPage(0x0C) == "0x0C" && ParseKeys(byPage(0xDF))[0] == "0xDF", byPage(0xDF));

            // each key as the player's keyboard labels it: the punctuation keys by what they type on the layout in use
            Func<Dictionary<int, string>, Func<int, string>> layout = delegate (Dictionary<int, string> caps)
            {
                return delegate (int vk) { string t; return caps.TryGetValue(vk, out t) ? t : null; };
            };
            Dictionary<string, object> plain = Shown(layout(new Dictionary<int, string>()));
            Dictionary<string, object> us = Shown(layout(new Dictionary<int, string> {
                { 0xBA, ";" }, { 0xBB, "=" }, { 0xBC, "," }, { 0xBD, "-" }, { 0xBE, "." }, { 0xBF, "/" }, { 0xC0, "`" }, { 0xDB, "[" }, { 0xDC, "\\" }, { 0xDD, "]" },
                { 0xDE, "'" }, { 0xE2, "\\" } }));
            bad.Clear();
            foreach (Key k in byName.Values) if (!(plain[k.Name] as string == k.Shown) || !(us[k.Name] as string == k.Shown)) bad.Add(k.Name);
            check("shown: the table's on a US layout", bad.Count == 0 && plain.Count == Keys.Length && us.Count == Keys.Length, string.Join(", ", bad.ToArray()));
            Dictionary<string, object> de = Shown(layout(new Dictionary<int, string> {
                { 0xBA, "Ü" }, { 0xBB, "+" }, { 0xBC, "," }, { 0xBD, "-" }, { 0xBE, "." }, { 0xBF, "#" }, { 0xC0, "Ö" }, { 0xDB, "ß" }, { 0xDC, "^" }, { 0xDD, "´" },
                { 0xDE, "Ä" }, { 0xE2, "<" } }));
            check("shown: a German keyboard's caps", de["Backquote"] as string == "Ö" && de["Semicolon"] as string == "Ü" && de["Quote"] as string == "Ä" &&
                  de["Backslash"] as string == "^" && de["Slash"] as string == "#" && de["IntlBackslash"] as string == "<" && de["Equals"] as string == "+" &&
                  de["Z"] as string == "Z" && de["Num0"] as string == "Num 0" && de.Count == Keys.Length, de["Backquote"] as string);
            Dictionary<string, object> fr = Shown(layout(new Dictionary<int, string> {
                { 0xBA, "$" }, { 0xBB, "=" }, { 0xBC, "," }, { 0xBE, ";" }, { 0xBF, ":" }, { 0xC0, "ù" }, { 0xDB, ")" }, { 0xDC, "*" }, { 0xDD, "^" }, { 0xDE, "²" },
                { 0xDF, "!" }, { 0xE2, "<" } }));
            check("shown: a French keyboard's caps, and the key with no name", fr["0xDF"] as string == "!" && fr["Backquote"] as string == "ù" && fr["Period"] as string == ";" &&
                  fr["Slash"] as string == ":" && fr["Quote"] as string == "²" && fr["A"] as string == "A" && fr.Count == Keys.Length + 1, fr.ContainsKey("0xDF") ? fr["0xDF"] as string : "(none)");
            check("shown: a cap from what the key types", CapText('ö', true) == "Ö" && CapText('ù', false) == "ù" && CapText('^', false) == "^" && CapText('ß', true) == "ß" &&
                  CapText('\r', false) == null && CapText(' ', false) == null && CapText('́', false) == null && CapText('\0', false) == null, null);
            Dictionary<string, object> here = Shown();
            check("shown: this PC's layout gives a cap for every key", here.Count >= Keys.Length && here["W"] as string == "W" && here["Num1"] as string == "Num 1", here.Count.ToString(CultureInfo.InvariantCulture));

            // key lists
            object[][] parses = {
                new object[] { "W", "[W]" }, new object[] { "ctrl, x", "[Ctrl|X]" }, new object[] { "Ctrl,X", "[Ctrl|X]" }, new object[] { "Ctrl X", "[Ctrl|X]" },
                new object[] { "  space  ", "[Space]" }, new object[] { "0x20", "[Space]" }, new object[] { "0X0e", "[WheelUp]" }, new object[] { "0x91", "[0x91]" },
                new object[] { "0x5", "[Mouse4]" }, new object[] { "Back", "[Backspace]" }, new object[] { "caps", "[CapsLock]" }, new object[] { "x1, X2", "[Mouse4|Mouse5]" },
                new object[] { "none", "[]" }, new object[] { "NONE", "[]" }, new object[] { "default", "(null)" }, new object[] { "Default", "(null)" },
                new object[] { "", "(null)" }, new object[] { " , ", "(null)" }, new object[] { "F9", "(null)" }, new object[] { "0x78", "(null)" },
                new object[] { "Foo", "(null)" }, new object[] { "W, Foo", "(null)" }, new object[] { "0x00", "(null)" }, new object[] { "0xFF", "(null)" },
                new object[] { "0x1G", "(null)" }, new object[] { "0x123", "(null)" }, new object[] { "W, w,W", "[W]" }, new object[] { "m p", "[M|P]" },
                new object[] { "rshift ralt", "[RShift|RAlt]" }, new object[] { "LMB,rmb", "[LMB|RMB]" }, new object[] { "Num0 numdecimal", "[Num0|NumDecimal]" },
                new object[] { "none, W", "(null)" },
            };
            foreach (object[] c in parses)
            {
                string got = show(ParseKeys((string)c[0]));
                check("keys \"" + c[0] + "\"", got == (string)c[1], got);
            }
            check("keys written", KeysText(new string[0]) == "none" && KeysText(new string[] { "Ctrl", "X" }) == "Ctrl, X" && KeysText(new string[] { "Space" }) == "Space", null);

            // [controls] values, as larp takes them
            Values cv = FromLines(new List<string> { "keyboard_layout = PAD", "mouse_look = Off", "mouse_invert = on", "mouse_sensitivity = 1.35", "steering_ease = 150",
                                                     "button_prompts = PlayStation", "raw_mouse = OFF", "vehicle_auto_center = Off", "throttle_ease = 400" });
            check("controls: read", cv.Layout == "pad" && !cv.MouseLook && cv.Invert && cv.Sensitivity == 1.35 && cv.Ease == "150" && cv.Prompts == "playstation" &&
                  cv.ThrottleEase == "400" &&
                  !cv.RawMouse && cv.VehicleCamera == "off" && cv.NotTaken.Count == 0,
                  cv.Layout + " " + cv.MouseLook + " " + cv.Invert + " " + cv.Sensitivity + " " + cv.Ease + " " + cv.Prompts + " " + cv.RawMouse + " " + cv.VehicleCamera);
            // the title's ray-traced moving shadows: on unless the file says off (`default`, no line, or a value larp does not take: the title's own)
            check("moving shadows: read", !FromLines(new List<string> { "rt_dynamic_shadows = OFF" }).MovingShadows && FromLines(new List<string>()).MovingShadows &&
                  FromLines(new List<string> { "rt_dynamic_shadows = default" }).MovingShadows && FromLines(new List<string> { "rt_dynamic_shadows = on" }).MovingShadows &&
                  FromLines(new List<string> { "rt_dynamic_shadows = maybe" }).NotTaken.Count == 1, null);
            check("moving shadows: written", Checked(MovingShadows, "off") == "off" && Checked(MovingShadows, "On") == "on" && Checked(MovingShadows, "default") == "default" &&
                  Checked(MovingShadows, "low") == null && Checked("rt_local_shadows", "low") == null && SectionOf(MovingShadows) == "untested", null);
            check("moving shadows: off once", MovingShadowsOnce(FromLines(new List<string>())) == "off" &&
                  MovingShadowsOnce(FromLines(new List<string> { "rt_dynamic_shadows = default" })) == "off" &&
                  MovingShadowsOnce(FromLines(new List<string> { "rt_dynamic_shadows = maybe" })) == "off" &&
                  MovingShadowsOnce(FromLines(new List<string> { "rt_dynamic_shadows = On" })) == null &&
                  MovingShadowsOnce(FromLines(new List<string> { "rt_dynamic_shadows = off" })) == null, null);
            List<string> shadowLines = new List<string> { "[untested]", "rt_lod_light_shadows = default", "rt_dynamic_shadows = default", "", "[controls]", "mouse_look = on" };
            Set(shadowLines, MovingShadows, "off", SectionOf(MovingShadows));
            check("moving shadows: in place", string.Join("|", shadowLines.ToArray()) == "[untested]|rt_lod_light_shadows = default|rt_dynamic_shadows = off||[controls]|mouse_look = on",
                  string.Join("|", shadowLines.ToArray()));
            // the first-person view: off unless the file says on
            check("first person: read", FromLines(new List<string> { "first_person = ON" }).FirstPerson && !FromLines(new List<string>()).FirstPerson &&
                  !FromLines(new List<string> { "first_person = default" }).FirstPerson && !FromLines(new List<string> { "first_person = off" }).FirstPerson &&
                  FromLines(new List<string> { "first_person = maybe" }).NotTaken.Count == 1 && !FromLines(new List<string> { "first_person = maybe" }).FirstPerson, null);
            check("first person: written", Checked(FirstPerson, "on") == "on" && Checked(FirstPerson, "Off") == "off" && Checked(FirstPerson, "default") == "default" &&
                  Checked(FirstPerson, "2") == null && SectionOf(FirstPerson) == "picture", null);
            List<string> viewLines = new List<string> { "[picture]", "resolution = default", "", "[controls]", "mouse_look = on" };
            Set(viewLines, FirstPerson, "on", SectionOf(FirstPerson));
            check("first person: in its section", string.Join("|", viewLines.ToArray()) == "[picture]|resolution = default|first_person = on||[controls]|mouse_look = on",
                  string.Join("|", viewLines.ToArray()));
            cv = FromLines(new List<string> { "keyboard_layout = keyboard", "mouse_look = yes", "mouse_invert = default", "mouse_sensitivity = 3.5", "steering_ease = 175",
                                              "button_prompts = switch", "raw_mouse = maybe", "vehicle_auto_center = sometimes", "throttle_ease = 350" });
            check("controls: values larp does not take are the defaults", cv.Layout == "pc" && cv.MouseLook && !cv.Invert && cv.Sensitivity == 1 && cv.Ease == "200" &&
                  cv.Prompts == "auto" && cv.RawMouse && cv.VehicleCamera == "auto" && cv.ThrottleEase == "off" && cv.NotTaken.Count == 8, string.Join(", ", cv.NotTaken.ToArray()));
            check("controls: no file, every default", FromLines(new List<string>()).Layout == "pc" && FromLines(new List<string>()).MouseLook &&
                  FromLines(new List<string>()).RawMouse && FromLines(new List<string>()).VehicleCamera == "auto" &&
                  FromLines(new List<string>()).Sensitivity == 1 && FromLines(new List<string>()).Ease == "200" && !FromLines(new List<string>()).Invert &&
                  FromLines(new List<string>()).Prompts == "auto" && FromLines(new List<string>()).ThrottleEase == "off", null);
            // (larp's other names for the prompts, ps, kb ..., are read from the environment only: in the file larp ignores them)
            check("controls: button prompts by the file's own names or numbers", FromLines(new List<string> { "button_prompts = ps" }).Prompts == "auto" &&
                  FromLines(new List<string> { "button_prompts = Keyboard" }).Prompts == "auto" && FromLines(new List<string> { "button_prompts = ps" }).NotTaken.Count == 1 &&
                  FromLines(new List<string> { "button_prompts = 2" }).Prompts == "playstation" && FromLines(new List<string> { "button_prompts = default" }).Prompts == "auto" &&
                  FromLines(new List<string> { "button_prompts = xbox" }).Prompts == "xbox", null);
            // a hand-edited file: each choice by its number as larp takes it; a sensitivity off the 0.05 steps is not taken
            Values hand = FromLines(new List<string> { "mouse_look = 0", "keyboard_layout = 1", "steering_ease = 100.0", "vehicle_auto_center = 2", "throttle_ease = 0",
                                                       "raw_mouse = 0", "first_person = 1", "mouse_invert = 1", "mouse_sensitivity = 1.33" });
            check("controls: a choice's number, as larp takes it from the file", !hand.MouseLook && hand.Layout == "pad" && hand.Ease == "100" && hand.VehicleCamera == "on" &&
                  hand.ThrottleEase == "off" && !hand.RawMouse && hand.FirstPerson && hand.Invert && hand.Sensitivity == 1 &&
                  hand.NotTaken.Count == 1 && hand.NotTaken[0] == "mouse_sensitivity = 1.33",
                  hand.Layout + " " + hand.MouseLook + " " + hand.Ease + " " + hand.VehicleCamera + " " + string.Join(", ", hand.NotTaken.ToArray()));
            check("sensitivity read on larp's steps", SensitivityOf("1.30") == 1.3 && SensitivityOf("1.35") == 1.35 && double.IsNaN(SensitivityOf("1.33")) &&
                  double.IsNaN(SensitivityOf("3.05")) && SensitivityOf("2.95") == 2.95, null);
            check("moving shadows: a number is the player's own value", MovingShadowsOnce(FromLines(new List<string> { "rt_dynamic_shadows = 1" })) == null &&
                  !FromLines(new List<string> { "rt_dynamic_shadows = 0" }).MovingShadows, null);
            check("sensitivity read", SensitivityOf("0.25") == 0.25 && SensitivityOf("3") == 3 && double.IsNaN(SensitivityOf("0.2")) && double.IsNaN(SensitivityOf("1,5")) &&
                  double.IsNaN(SensitivityOf("abc")) && double.IsNaN(SensitivityOf("default")) && SensitivityOf(" 1.5 ") == 1.5, null);
            check("sensitivity written", SensitivityText(1) == "1" && SensitivityText(1.35) == "1.35" && SensitivityText(0.5) == "0.5" && SensitivityText(0.25) == "0.25" &&
                  SensitivityText(3) == "3" && SensitivityText(1.3333) == "1.35" && SensitivityText(0.7000000001) == "0.7",
                  SensitivityText(1.3333) + " " + SensitivityText(0.7000000001));
            // the keys of a file: the last line counts, in any section; values larp does not take are the defaults
            cv = FromLines(new List<string> { "[keys]", "key_jump = C", "key_forward = Bogus", "[picture]", "key_jump = Space, G", "key_pad_a = none", "key_crouch = x, ctrl" });
            Act jump = Find("jump"), forward = Find("forward"), padA = Find("pad_a"), crouch = Find("crouch");
            check("keys: read from a file", show(cv.KeysFor(jump)) == "[Space|G]" && show(cv.KeysFor(forward)) == "[W]" && show(cv.KeysFor(padA)) == "[]" &&
                  cv.NotTaken.Count == 1 && cv.NotTaken[0] == "key_forward = Bogus", show(cv.KeysFor(jump)) + " " + string.Join(", ", cv.NotTaken.ToArray()));
            check("keys: changed or not", cv.Changed(jump) && !cv.Changed(forward) && cv.Changed(padA) && !cv.Changed(crouch), null);
            Values focusKeys = FromLines(new List<string> { "[keys]", "key_focus = U" });
            check("focus is optional and independent", show(focusKeys.KeysFor(Find("focus"))) == "[U]" &&
                  focusKeys.KeysFor(Find("pad_focus")).Length == 0 && Find("focus").Default.Length == 0, null);
            Values mapKeys = FromLines(new List<string> { "[keys]", "key_map_up = T", "key_map_down = none" });
            check("map keys are independent of movement", show(mapKeys.KeysFor(Find("map_up"))) == "[T]" &&
                  show(mapKeys.KeysFor(Find("map_down"))) == "[]" && show(mapKeys.KeysFor(forward)) == "[W]" &&
                  show(mapKeys.KeysFor(Find("accelerate"))) == "[W]" && Checked("key_map_zoom_in", "wheelup, lmb") == "WheelUp, LMB", null);
            check("map keys conflict only with map and shared controls", Meet(Find("map_up"), Find("map_left")) &&
                  Meet(Find("map_up"), Find("accept")) && !Meet(Find("map_up"), Find("steer_left")) &&
                  !Meet(Find("map_up"), Find("fly_nose_up")) && !Meet(Find("map_up"), forward), null);
            List<KeyValuePair<string, string>> reset = Defaults(cv, "pc");
            check("keys: reset all, the layout's own lines", reset.Count == 3 && reset.TrueForAll(delegate (KeyValuePair<string, string> p) { return p.Value == "default" && p.Key != "key_pad_a"; }),
                  string.Join(", ", reset.ConvertAll(delegate (KeyValuePair<string, string> p) { return p.Key; }).ToArray()));

            // what the page may set
            check("set: controls", Checked(Layout, "pad") == "pad" && Checked(Layout, "x") == null && Checked(MouseLook, "OFF") == "off" && Checked(Invert, "on") == "on" &&
                  Checked(RawMouse, "off") == "off" && Checked(RawMouse, "maybe") == null && Checked(RawMouse, "default") == "default" &&
                  Checked(VehicleCamera, "OFF") == "off" && Checked(VehicleCamera, "1") == null && Checked(VehicleCamera, "default") == "default" &&
                  Checked(Ease, "250") == "250" && Checked(Ease, "120") == null &&
                  Checked(ThrottleEase, "600") == "600" && Checked(ThrottleEase, "OFF") == "off" && Checked(ThrottleEase, "500") == null && Checked(ThrottleEase, "default") == "default" && Checked(Sensitivity, "1.3333") == "1.35" && Checked(Sensitivity, "0.1") == null &&
                  Checked(Sensitivity, "1") == "1" && Checked(Layout, "default") == "default" && Checked("frame_rate", "60") == null &&
                  Checked(Prompts, "keys") == "keys" && Checked(Prompts, "AUTO") == "auto" && Checked(Prompts, "ps") == null && Checked(Prompts, "default") == "default", null);
            check("set: keys", Checked("key_jump", "space") == "Space" && Checked("key_jump", "F10") == null && Checked("key_jump", "Ctrl, X") == "Ctrl, X" &&
                  Checked("key_jump", "x  ctrl x") == "X, Ctrl" && Checked("key_jump", "A, B, C, D") == null && Checked("key_jump", "Space, F9") == null &&
                  Checked("key_jump", "default") == "default" && Checked("key_nope", "W") == null && Checked("key_shoot", "LMB") == "LMB" &&
                  Checked("key_jump", "none") == "none" && Checked("key_jump", "NONE") == "none" && Checked("reflex", "default") == null, null);
            // F7 flips the first-person view in the game: never set from the page, still read as larp reads it
            check("set: keys, never F7", Checked("key_jump", "F7") == null && Checked("key_jump", "f7") == null && Checked("key_jump", "0x76") == null &&
                  Checked("key_jump", "X, F7") == null && Checked("key_jump", "F8") == "F8" && Checked("key_jump", "0xdf") == "0xDF" &&
                  show(FromLines(new List<string> { "key_jump = F7, X" }).KeysFor(jump)) == "[F7|X]", null);

            // the picture settings: a choice's text in any case, or its number; `default`; nothing else; in [picture]
            check("picture: set", Checked("upscaler", "FSR") == "fsr" && Checked("upscaler", "2") == "fsr" && Checked("upscaler", "default") == "default" &&
                  Checked("upscaler", "XeSS") == "xess" && Checked("upscaler", "3") == "xess" && Checked("upscaler", "4") == null &&Checked("upscaler_mode", "Ultra Performance") == "ultra performance" && Checked("upscaler_mode", "0.5") == "performance" &&
                  Checked("upscaler_sharpening", "0.30") == "0.3" && Checked("upscaler_sharpening", "0") == "off" && Checked("upscaler_sharpening", "1.5") == null &&
                  Checked("frame_generation", "3X") == "3x" && Checked("frame_generator", "dlss") == "dlss" && Checked("frame_generator", "0") == null &&
                  Checked("frame_generator", "XeSS") == "xess" && Checked("frame_generator", "3") == "xess" && Checked("frame_generator", "4") == "fsr hybrid" &&
                  Checked("frame_generator", "FSR Hybrid") == "fsr hybrid" && Checked("frame_generator", "5") == null &&
                  Checked("texture_detail", "1") == "1 level down" && Checked("texture_detail", "3") == null && Checked("motion_blur", "on") == "on" &&
                  Checked("gamma", "15") == "15" && Checked("gamma", "31") == null && Checked("gamma", "7.5") == null &&
                  SectionOf("upscaler") == PictureSection && SectionOf("gamma") == PictureSection, null);
            Values pv = FromLines(new List<string> { "[picture]", "upscaler = FSR", "texture_detail = 2", "gamma = 40", "upscaler_mode = default" });
            check("picture: read", pv.PictureValues["upscaler"] == "fsr" && pv.PictureValues["texture_detail"] == "2 levels down" && pv.PictureValues["gamma"] == "default" &&
                  pv.PictureValues["upscaler_mode"] == "default" && pv.PictureValues["motion_blur"] == "default" && pv.NotTaken.Count == 1 && pv.NotTaken[0] == "gamma = 40",
                  string.Join(" | ", pv.NotTaken.ToArray()));
            List<string> picLines = new List<string> { "[picture]", "resolution = default", "", "[controls]", "mouse_look = on" };
            Set(picLines, "texture_detail", "1 level down", SectionOf("texture_detail"));
            check("picture: in its section", string.Join("|", picLines.ToArray()) == "[picture]|resolution = default|texture_detail = 1 level down||[controls]|mouse_look = on",
                  string.Join("|", picLines.ToArray()));

            // larp's lines
            string ek, ev;
            check("entry", Entry("  key = value # c", out ek, out ev) && ek == "key" && ev == "value" && Entry("a=b;c", out ek, out ev) && ek == "a" && ev == "b" &&
                  !Entry("[keys]", out ek, out ev) && !Entry("; a = b", out ek, out ev) && !Entry("# a = b", out ek, out ev) && !Entry("garbage", out ek, out ev) &&
                  !Entry("   ", out ek, out ev), null);

            // the edit, as larp's File::set
            Func<string, string, string, string, string> edit = delegate (string text, string key, string value, string section)
            {
                bool crlf;
                List<string> lines = Lines(text, out crlf);
                Set(lines, key, value, section);
                return Text(lines, crlf);
            };
            string got2 = edit("[keys]\nkey_jump = Space\n; c\nkey_jump = X ; old\n", "key_jump", "C", "keys");
            check("edit: the key's last line replaced", got2 == "[keys]\nkey_jump = Space\n; c\nkey_jump = C\n", got2);
            got2 = edit("[picture]\nupscaler = default\nkey_jump = X\n[keys]\nkey_map = M\n", "key_jump", "C", "keys");
            check("edit: a key in another section replaced there", got2 == "[picture]\nupscaler = default\nkey_jump = C\n[keys]\nkey_map = M\n", got2);
            got2 = edit("; top\n[controls]\nmouse_look = on\n; about the next\n\n[keys]\nkey_jump = Space\n", "mouse_invert", "on", "controls");
            check("edit: after the section's last entry", got2 == "; top\n[controls]\nmouse_look = on\nmouse_invert = on\n; about the next\n\n[keys]\nkey_jump = Space\n", got2);
            got2 = edit("[keys]\n; none yet\n\n[picture]\nx = 1\n", "key_jump", "C", "keys");
            check("edit: under the header of a section with no entry", got2 == "[keys]\nkey_jump = C\n; none yet\n\n[picture]\nx = 1\n", got2);
            got2 = edit("; c\n[picture]\nx = 1\n", "key_jump", "C", "keys");
            check("edit: a new section at the end", got2 == "; c\n[picture]\nx = 1\n\n[keys]\nkey_jump = C\n", got2);
            got2 = edit("", "mouse_look", "off", "controls");
            check("edit: an empty file", got2 == "[controls]\nmouse_look = off\n", got2);
            got2 = edit("garbage line\n[keys]\nfoo = bar\n# x = y\nkey_jump = Space", "key_map", "P", "keys");
            check("edit: comments and unknown lines kept", got2 == "garbage line\n[keys]\nfoo = bar\n# x = y\nkey_jump = Space\nkey_map = P\n", got2);
            got2 = edit("; c\r\n[keys]\r\nkey_jump = Space\r\n", "key_jump", "G", "keys");
            check("edit: CRLF kept", got2 == "; c\r\n[keys]\r\nkey_jump = G\r\n", got2.Replace("\r", "\\r").Replace("\n", "\\n"));
            got2 = edit("; c\n[keys]\nkey_jump = Space", "key_jump", "G", "keys");
            check("edit: LF kept, a last newline added", got2 == "; c\n[keys]\nkey_jump = G\n", got2);

            // a real file: written, read back, the .new gone; a folder made for a file not there yet
            string root = Path.Combine(Path.GetTempPath(), "larpslop-selftest-" + Guid.NewGuid().ToString("N"));
            try
            {
                string path = Path.Combine(root, @"7952987A\settings.ini");
                string err = Write(path, new List<KeyValuePair<string, string>> { new KeyValuePair<string, string>(MouseLook, "off"), new KeyValuePair<string, string>("key_jump", "C") });
                string text = File.Exists(path) ? File.ReadAllText(path) : "(none)";
                check("file: made", err == null && text == "[controls]\nmouse_look = off\n\n[keys]\nkey_jump = C\n" && !File.Exists(path + ".new"), err ?? text);
                File.WriteAllText(path, "; the game's own\r\n[picture]\r\nupscaler = default\r\n");
                err = Write(path, new List<KeyValuePair<string, string>> { new KeyValuePair<string, string>(Sensitivity, "1.35") });
                text = File.ReadAllText(path);
                check("file: edited", err == null && text == "; the game's own\r\n[picture]\r\nupscaler = default\r\n\r\n[controls]\r\nmouse_sensitivity = 1.35\r\n" &&
                      !File.Exists(path + ".new"), err ?? text);
                string rerr;
                Values back = Read(path, out rerr);
                check("file: read back", rerr == null && back.Sensitivity == 1.35 && back.Layout == "pc", rerr);
                back = Read(Path.Combine(root, "none.ini"), out rerr);
                check("file: not there, the defaults", rerr == null && back.Sensitivity == 1 && back.MouseLook, rerr);

                // ReplaceFile's half-done failures, as it leaves the files: the new settings.ini is never lost
                List<KeyValuePair<string, string>> invert = new List<KeyValuePair<string, string>> { new KeyValuePair<string, string>(Invert, "on") };
                string old = "[controls]\nmouse_look = off\n", made = "[controls]\nmouse_look = off\nmouse_invert = on\n";
                File.WriteAllText(path, old);
                // 1176 with no backup name: the old file deleted, the new one still under the temp name
                err = Write(path, invert, null, delegate (string from, string to, string bak)
                {
                    File.Delete(to);
                    throw new IOException("Unable to move the replacement file to the file to be replaced.", unchecked((int)0x80070498));
                });
                text = File.Exists(path) ? File.ReadAllText(path) : "(none)";
                check("file: ReplaceFile 1176, the new file put in place", err == null && text == made && !File.Exists(path + ".new"), err ?? text);
                // 1177 with a backup name: the old file under the backup name
                string bakPath = path + ".bak";
                File.WriteAllText(path, old);
                err = Write(path, invert, bakPath, delegate (string from, string to, string bak)
                {
                    File.Move(to, bak);
                    throw new IOException("Unable to move the replacement file.", unchecked((int)0x80070499));
                });
                text = File.Exists(path) ? File.ReadAllText(path) : "(none)";
                check("file: ReplaceFile 1177, the new file put in place, the old one kept as the backup", err == null && text == made && !File.Exists(path + ".new") &&
                      File.Exists(bakPath) && File.ReadAllText(bakPath) == old, err ?? text);
                File.Delete(bakPath);
                // 1175, nothing moved: the old file as it was, the temp file gone, the error said
                File.WriteAllText(path, old);
                err = Write(path, invert, null, delegate (string from, string to, string bak)
                {
                    throw new IOException("Unable to remove the file to be replaced.", unchecked((int)0x80070497));
                });
                check("file: ReplaceFile 1175, the old file kept", err != null && File.ReadAllText(path) == old && !File.Exists(path + ".new"), err);
                // 1176, and the new file can't take the name either (a folder holds it): kept as settings.ini.new
                err = Write(path, invert, null, delegate (string from, string to, string bak)
                {
                    File.Delete(to);
                    Directory.CreateDirectory(to);
                    throw new IOException("Unable to move the replacement file to the file to be replaced.", unchecked((int)0x80070498));
                });
                check("file: ReplaceFile 1176 and no way in, the new file kept beside", err != null && File.Exists(path + ".new") && File.ReadAllText(path + ".new") == made, err);
            }
            catch (Exception e) { check("file", false, e.Message); }
            finally { try { Directory.Delete(root, true); } catch (Exception) { } }

            // the controls never go into the run's environment (an environment variable fixes an option in the F10 menu)
            Store s = new Store();
            s.Set("perf_panel", true);
            s.Set("resolution", "1920x1080");
            s.Set("frame_rate", "60");
            Dictionary<string, bool> knows = new Dictionary<string, bool>();
            knows[Switches.Progress] = true;
            Dictionary<string, string> run = Switches.ForRun(s, knows, @"D:\caches", null, null);
            List<string> odd = new List<string>();
            foreach (string k in run.Keys)
                if (Array.IndexOf(new string[] { "LARP_LOG", "LARP_PIPELINE_PROGRESS", "LARP_DATA_DIR", "LARP_PLAIN_SAVES", "LARP_FRAME_RATE", "LARP_CACHE_DIR",
                                                  "LARP_PERF_OVERLAY", "LARP_RESOLUTION", "LARP_BORDERLESS", "LARP_PIPELINE_SKIP_MS" }, k.ToUpperInvariant()) < 0 &&
                    Array.IndexOf(Switches.SpeedUpSwitches, k.ToUpperInvariant()) < 0 ||
                    Regex.IsMatch(k, "MOUSE|KEY|LAYOUT|STEER|SENS|INVERT|CONTROL", RegexOptions.IgnoreCase)) odd.Add(k);
            check("no control in the run's environment", odd.Count == 0, string.Join(", ", odd.ToArray()));

            total = count;
            return passed;
        }

        // Two actions pressed by one key at the same time: one layout, and modes that meet (both meets every mode; on
        // foot and aiming meet, as aiming is on foot; vehicle, at any vehicle's controls, meets driving and flying, which
        // never meet each other: one vehicle is one or the other).
        public static bool Meet(Act a, Act b)
        {
            if (a.Layout != b.Layout) return false;
            if (a.Mode == "both" || b.Mode == "both" || a.Mode == b.Mode) return true;
            if (a.Mode == "map" || b.Mode == "map") return false;
            bool af = a.Mode == "foot" || a.Mode == "aiming", bf = b.Mode == "foot" || b.Mode == "aiming";
            if (af || bf) return af && bf;
            return a.Mode == "vehicle" || b.Mode == "vehicle";
        }
    }
}
