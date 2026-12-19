// LARPSLOP launcher: Windows' folder picker, the desktop shortcut, the title bar's colours.
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace LarpSlop
{
    static class Shell
    {
        // ---- the folder picker (IFileOpenDialog with FOS_PICKFOLDERS: the Explorer-style one) ----

        [ComImport, Guid("DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7")] class FileOpenDialogObject { }

        [ComImport, Guid("42f85136-db7e-439c-85f1-e4075d135fc8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IFileDialog
        {
            [PreserveSig] int Show(IntPtr parent);
            void SetFileTypes(uint count, IntPtr specs);
            void SetFileTypeIndex(uint index);
            void GetFileTypeIndex(out uint index);
            void Advise(IntPtr sink, out uint cookie);
            void Unadvise(uint cookie);
            void SetOptions(uint options);
            void GetOptions(out uint options);
            void SetDefaultFolder(IShellItem item);
            void SetFolder(IShellItem item);
            void GetFolder(out IShellItem item);
            void GetCurrentSelection(out IShellItem item);
            void SetFileName([MarshalAs(UnmanagedType.LPWStr)] string name);
            void GetFileName([MarshalAs(UnmanagedType.LPWStr)] out string name);
            void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string title);
            void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
            void SetFileNameLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
            void GetResult(out IShellItem item);
        }

        [ComImport, Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IShellItem
        {
            void BindToHandler(IntPtr bindContext, ref Guid handler, ref Guid iid, out IntPtr result);
            void GetParent(out IShellItem parent);
            void GetDisplayName(uint form, [MarshalAs(UnmanagedType.LPWStr)] out string name);
        }

        [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
        static extern void SHCreateItemFromParsingName(string path, IntPtr bindContext, ref Guid iid, out IShellItem item);

        // A folder the player picks, or null.
        public static string PickFolder(IntPtr owner, string title, string ok, string start)
        {
            IFileDialog d = (IFileDialog)new FileOpenDialogObject();
            try
            {
                // the dialog's own defaults kept, and FOS_NOCHANGEDIR | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST
                // (no current directory left on the folder: a USB stick picked from stays removable)
                uint options;
                d.GetOptions(out options);
                d.SetOptions(options | 0x8 | 0x20 | 0x40 | 0x800);
                d.SetTitle(title);
                d.SetOkButtonLabel(ok);
                if (!string.IsNullOrEmpty(start) && Directory.Exists(start))
                {
                    try
                    {
                        Guid iid = typeof(IShellItem).GUID;
                        IShellItem at;
                        SHCreateItemFromParsingName(start, IntPtr.Zero, ref iid, out at);
                        d.SetFolder(at);
                    }
                    catch (Exception) { }
                }
                if (d.Show(owner) != 0) return null;    // cancelled
                IShellItem item;
                d.GetResult(out item);
                string path;
                item.GetDisplayName(0x80058000, out path);    // SIGDN_FILESYSPATH
                return path;
            }
            finally { Marshal.ReleaseComObject(d); }
        }

        // ---- the desktop shortcut ----

        [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class ShellLinkObject { }

        [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IShellLinkW
        {
            void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder file, int max, IntPtr data, uint flags);
            void GetIDList(out IntPtr list);
            void SetIDList(IntPtr list);
            void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder text, int max);
            void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string text);
            void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder dir, int max);
            void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string dir);
            void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder args, int max);
            void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string args);
            void GetHotkey(out short key);
            void SetHotkey(short key);
            void GetShowCmd(out int show);
            void SetShowCmd(int show);
            void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int max, out int index);
            void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int index);
            void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, uint reserved);
            void Resolve(IntPtr window, uint flags);
            void SetPath([MarshalAs(UnmanagedType.LPWStr)] string file);
        }

        public static string ShortcutPath
        {
            get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), Program.PrivateTest ? "LARPSLOP - Launcher test.lnk" : "LARPSLOP.lnk"); }
        }

        // Why the last MakeShortcut failed, in words for the page (null: it worked); launcher.log has the exception.
        public static string ShortcutError;

        public static bool MakeShortcut(string exe)
        {
            IShellLinkW link = null;
            try
            {
                link = (IShellLinkW)new ShellLinkObject();
                link.SetPath(exe);
                link.SetWorkingDirectory(Path.GetDirectoryName(exe));
                link.SetIconLocation(exe, 0);
                link.SetDescription("LARPSLOP: settings and start");
                ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Save(ShortcutPath, false);
                ShortcutError = null;
                return true;
            }
            catch (Exception e)
            {
                string code = "0x" + ((uint)Marshal.GetHRForException(e)).ToString("X8", CultureInfo.InvariantCulture);
                LauncherLog.Write("shortcut: not made at " + Places.Short(ShortcutPath) + ": " + e.GetType().Name + " " + code + " " + e.Message);
                ShortcutError = e is UnauthorizedAccessException || code == "0x80070005"
                    ? "Windows didn't let LARPSLOP save a shortcut on your Desktop. Controlled folder access in Windows Security can block this."
                    : "The shortcut couldn't be made (" + code + "). launcher.log has the details.";
                return false;
            }
            finally { if (link != null) Marshal.ReleaseComObject(link); }
        }

        // Whether the desktop shortcut is there and starts `exe` (one left by a copy in another folder starts that
        // copy). A shortcut that cannot be read counts when it is there.
        public static bool ShortcutStarts(string exe)
        {
            string at = ShortcutPath;
            if (!File.Exists(at)) return false;
            IShellLinkW link = null;
            try
            {
                link = (IShellLinkW)new ShellLinkObject();
                ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Load(at, 0 /* STGM_READ */);
                StringBuilder target = new StringBuilder(1024);
                link.GetPath(target, target.Capacity, IntPtr.Zero, 0);
                return string.Equals(Path.GetFullPath(target.ToString()), Path.GetFullPath(exe), StringComparison.OrdinalIgnoreCase);
            }
            catch (Exception) { return true; }
            finally { if (link != null) Marshal.ReleaseComObject(link); }
        }

        public static void RemoveShortcut()
        {
            try { File.Delete(ShortcutPath); }
            catch (Exception e) { LauncherLog.Write("shortcut: not removed: " + e.GetType().Name + " " + e.Message); }
        }

        // ---- the title bar in the page's colours (Windows 11; Windows 10 keeps its own) ----

        [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);

        public static void DarkTitleBar(IntPtr hwnd, Color caption, Color text)
        {
            int on = 1;
            // DWMWA_USE_IMMERSIVE_DARK_MODE: 20 from Windows 10 2004 on, 19 before it (1909, the oldest the game takes)
            if (DwmSetWindowAttribute(hwnd, 20, ref on, 4) != 0) DwmSetWindowAttribute(hwnd, 19, ref on, 4);
            int c = caption.R | caption.G << 8 | caption.B << 16;
            DwmSetWindowAttribute(hwnd, 35, ref c, 4);                           // DWMWA_CAPTION_COLOR
            int t = text.R | text.G << 8 | text.B << 16;
            DwmSetWindowAttribute(hwnd, 36, ref t, 4);                           // DWMWA_TEXT_COLOR
        }
    }
}
