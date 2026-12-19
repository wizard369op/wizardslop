// LARPSLOP launcher: the window's page, shown by the Microsoft Edge WebView2 runtime that Windows 11 ships
// (and Windows 10 gets with Edge). Neither Microsoft's WebView2 SDK nor its loader DLL is used or shipped: the
// runtime's own EmbeddedBrowserWebView.dll is found in the registry and asked for an environment directly, and the
// COM interfaces below are the SDK's, declared here by hand in their vtable order (each only up to the last
// method this launcher calls).
//
// Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
// The way to the runtime (the ClientState registry value "EBWebView", the export
// CreateWebViewEnvironmentWithOptionsInternal and its arguments) is as OpenWebView2Loader documents it
// (github.com/jchv/OpenWebView2Loader, ISC licence); none of its code is used. The interface GUIDs and method
// orders are the WebView2 SDK's (WebView2.h), as the webview2-com-sys bindings list them.
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32;

namespace LarpSlop
{
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }

    // ---- callbacks the runtime calls (implemented below) ----

    [ComImport, Guid("4e8a3389-c9d8-4bd2-b6b5-124fee6cc14d"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IEnvironmentCompleted { void Invoke(int result, [MarshalAs(UnmanagedType.Interface)] ICoreWebView2Environment environment); }

    [ComImport, Guid("6c4819f3-c9b7-4260-8127-c9f5bde7f68c"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IControllerCompleted { void Invoke(int result, [MarshalAs(UnmanagedType.Interface)] ICoreWebView2Controller controller); }

    [ComImport, Guid("57213f19-00e6-49fa-8e07-898ea01ecbd2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IWebMessageReceivedHandler { void Invoke([MarshalAs(UnmanagedType.Interface)] ICoreWebView2 sender, [MarshalAs(UnmanagedType.Interface)] IWebMessageReceivedArgs args); }

    [ComImport, Guid("9adbe429-f36d-432b-9ddc-f8881fbd76e3"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface INavigationStartingHandler { void Invoke([MarshalAs(UnmanagedType.Interface)] ICoreWebView2 sender, [MarshalAs(UnmanagedType.Interface)] INavigationStartingArgs args); }

    [ComImport, Guid("d4c185fe-c81c-4989-97af-2d3fa7ab5651"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface INewWindowRequestedHandler { void Invoke([MarshalAs(UnmanagedType.Interface)] ICoreWebView2 sender, [MarshalAs(UnmanagedType.Interface)] INewWindowRequestedArgs args); }

    [ComImport, Guid("79e0aea4-990b-42d9-aa1d-0fcc2e5bc7f1"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IProcessFailedHandler { void Invoke([MarshalAs(UnmanagedType.Interface)] ICoreWebView2 sender, [MarshalAs(UnmanagedType.Interface)] IProcessFailedArgs args); }

    // COREWEBVIEW2_PROCESS_FAILED_KIND: 0 the browser process (the controller is gone with it), 1 the page's process,
    // 2 the page stopped answering, 3 and up a frame's or a helper's process.
    [ComImport, Guid("8155a9a4-1474-4a86-8cae-151b0fa6b8ca"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IProcessFailedArgs { void get_ProcessFailedKind(out int kind); }

    [ComImport, Guid("49511172-cc67-4bca-9923-137112f4c4cc"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IExecuteScriptCompleted { void Invoke(int result, [MarshalAs(UnmanagedType.LPWStr)] string json); }

    // ---- the runtime's objects ----

    [ComImport, Guid("b96d755e-0319-4e92-a296-23436f46a1fc"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface ICoreWebView2Environment
    {
        void CreateCoreWebView2Controller(IntPtr parentWindow, [MarshalAs(UnmanagedType.Interface)] IControllerCompleted handler);
    }

    [ComImport, Guid("4d00c0d1-9434-4eb6-8078-8697a560334f"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface ICoreWebView2Controller
    {
        void get_IsVisible(out int visible);
        void put_IsVisible(int visible);
        void get_Bounds(out Rect bounds);
        void put_Bounds(Rect bounds);
        void get_ZoomFactor(out double zoom);
        void put_ZoomFactor(double zoom);
        void add_ZoomFactorChanged(IntPtr handler, out long token);
        void remove_ZoomFactorChanged(long token);
        void SetBoundsAndZoomFactor(Rect bounds, double zoom);
        void MoveFocus(int reason);
        void add_MoveFocusRequested(IntPtr handler, out long token);
        void remove_MoveFocusRequested(long token);
        void add_GotFocus(IntPtr handler, out long token);
        void remove_GotFocus(long token);
        void add_LostFocus(IntPtr handler, out long token);
        void remove_LostFocus(long token);
        void add_AcceleratorKeyPressed(IntPtr handler, out long token);
        void remove_AcceleratorKeyPressed(long token);
        void get_ParentWindow(out IntPtr parent);
        void put_ParentWindow(IntPtr parent);
        void NotifyParentWindowPositionChanged();
        void Close();
        void get_CoreWebView2([MarshalAs(UnmanagedType.Interface)] out ICoreWebView2 webview);
    }

    [ComImport, Guid("76eceacb-0462-4d94-ac83-423a6793775e"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface ICoreWebView2
    {
        void get_Settings([MarshalAs(UnmanagedType.Interface)] out ICoreWebView2Settings settings);
        void get_Source([MarshalAs(UnmanagedType.LPWStr)] out string uri);
        void Navigate([MarshalAs(UnmanagedType.LPWStr)] string uri);
        void NavigateToString([MarshalAs(UnmanagedType.LPWStr)] string html);
        void add_NavigationStarting([MarshalAs(UnmanagedType.Interface)] INavigationStartingHandler handler, out long token);
        void remove_NavigationStarting(long token);
        void add_ContentLoading(IntPtr handler, out long token);
        void remove_ContentLoading(long token);
        void add_SourceChanged(IntPtr handler, out long token);
        void remove_SourceChanged(long token);
        void add_HistoryChanged(IntPtr handler, out long token);
        void remove_HistoryChanged(long token);
        void add_NavigationCompleted(IntPtr handler, out long token);
        void remove_NavigationCompleted(long token);
        void add_FrameNavigationStarting(IntPtr handler, out long token);
        void remove_FrameNavigationStarting(long token);
        void add_FrameNavigationCompleted(IntPtr handler, out long token);
        void remove_FrameNavigationCompleted(long token);
        void add_ScriptDialogOpening(IntPtr handler, out long token);
        void remove_ScriptDialogOpening(long token);
        void add_PermissionRequested(IntPtr handler, out long token);
        void remove_PermissionRequested(long token);
        void add_ProcessFailed([MarshalAs(UnmanagedType.Interface)] IProcessFailedHandler handler, out long token);
        void remove_ProcessFailed(long token);
        void AddScriptToExecuteOnDocumentCreated([MarshalAs(UnmanagedType.LPWStr)] string script, IntPtr handler);
        void RemoveScriptToExecuteOnDocumentCreated([MarshalAs(UnmanagedType.LPWStr)] string id);
        void ExecuteScript([MarshalAs(UnmanagedType.LPWStr)] string script, [MarshalAs(UnmanagedType.Interface)] IExecuteScriptCompleted handler);
        void CapturePreview(int format, IntPtr stream, IntPtr handler);
        void Reload();
        void PostWebMessageAsJson([MarshalAs(UnmanagedType.LPWStr)] string json);
        void PostWebMessageAsString([MarshalAs(UnmanagedType.LPWStr)] string text);
        void add_WebMessageReceived([MarshalAs(UnmanagedType.Interface)] IWebMessageReceivedHandler handler, out long token);
        void remove_WebMessageReceived(long token);
        void CallDevToolsProtocolMethod([MarshalAs(UnmanagedType.LPWStr)] string method, [MarshalAs(UnmanagedType.LPWStr)] string parameters, IntPtr handler);
        void get_BrowserProcessId(out uint pid);
        void get_CanGoBack(out int can);
        void get_CanGoForward(out int can);
        void GoBack();
        void GoForward();
        void GetDevToolsProtocolEventReceiver([MarshalAs(UnmanagedType.LPWStr)] string name, out IntPtr receiver);
        void Stop();
        void add_NewWindowRequested([MarshalAs(UnmanagedType.Interface)] INewWindowRequestedHandler handler, out long token);
        void remove_NewWindowRequested(long token);
    }

    [ComImport, Guid("e562e4f0-d7fa-43ac-8d71-c05150499f00"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface ICoreWebView2Settings
    {
        void get_IsScriptEnabled(out int on);
        void put_IsScriptEnabled(int on);
        void get_IsWebMessageEnabled(out int on);
        void put_IsWebMessageEnabled(int on);
        void get_AreDefaultScriptDialogsEnabled(out int on);
        void put_AreDefaultScriptDialogsEnabled(int on);
        void get_IsStatusBarEnabled(out int on);
        void put_IsStatusBarEnabled(int on);
        void get_AreDevToolsEnabled(out int on);
        void put_AreDevToolsEnabled(int on);
        void get_AreDefaultContextMenusEnabled(out int on);
        void put_AreDefaultContextMenusEnabled(int on);
        void get_AreHostObjectsAllowed(out int on);
        void put_AreHostObjectsAllowed(int on);
        void get_IsZoomControlEnabled(out int on);
        void put_IsZoomControlEnabled(int on);
        void get_IsBuiltInErrorPageEnabled(out int on);
        void put_IsBuiltInErrorPageEnabled(int on);
    }

    // ICoreWebView2Settings3: the base's methods, then Settings2's user agent, then the browser's own keys.
    [ComImport, Guid("fdb5ab74-af33-4854-84f0-0a631deb5eba"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface ICoreWebView2Settings3
    {
        void get_IsScriptEnabled(out int on);
        void put_IsScriptEnabled(int on);
        void get_IsWebMessageEnabled(out int on);
        void put_IsWebMessageEnabled(int on);
        void get_AreDefaultScriptDialogsEnabled(out int on);
        void put_AreDefaultScriptDialogsEnabled(int on);
        void get_IsStatusBarEnabled(out int on);
        void put_IsStatusBarEnabled(int on);
        void get_AreDevToolsEnabled(out int on);
        void put_AreDevToolsEnabled(int on);
        void get_AreDefaultContextMenusEnabled(out int on);
        void put_AreDefaultContextMenusEnabled(int on);
        void get_AreHostObjectsAllowed(out int on);
        void put_AreHostObjectsAllowed(int on);
        void get_IsZoomControlEnabled(out int on);
        void put_IsZoomControlEnabled(int on);
        void get_IsBuiltInErrorPageEnabled(out int on);
        void put_IsBuiltInErrorPageEnabled(int on);
        void get_UserAgent([MarshalAs(UnmanagedType.LPWStr)] out string agent);
        void put_UserAgent([MarshalAs(UnmanagedType.LPWStr)] string agent);
        void get_AreBrowserAcceleratorKeysEnabled(out int on);
        void put_AreBrowserAcceleratorKeysEnabled(int on);
    }

    [ComImport, Guid("0f99a40c-e962-4207-9e92-e3d542eff849"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IWebMessageReceivedArgs
    {
        void get_Source([MarshalAs(UnmanagedType.LPWStr)] out string source);
        void get_WebMessageAsJson([MarshalAs(UnmanagedType.LPWStr)] out string json);
    }

    [ComImport, Guid("5b495469-e119-438a-9b18-7604f25f2e49"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface INavigationStartingArgs
    {
        void get_Uri([MarshalAs(UnmanagedType.LPWStr)] out string uri);
        void get_IsUserInitiated(out int user);
        void get_IsRedirected(out int redirected);
        void get_RequestHeaders(out IntPtr headers);
        void get_Cancel(out int cancel);
        void put_Cancel(int cancel);
    }

    [ComImport, Guid("34acb11c-fc37-4418-9132-f9c21d1eafb9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface INewWindowRequestedArgs
    {
        void get_Uri([MarshalAs(UnmanagedType.LPWStr)] out string uri);
        void put_NewWindow(IntPtr window);
        void get_NewWindow(out IntPtr window);
        void put_Handled(int handled);
    }

    // ---- the host: one page in one window ----

    public class WebView :
        IEnvironmentCompleted, IControllerCompleted, IWebMessageReceivedHandler, INavigationStartingHandler,
        INewWindowRequestedHandler, IProcessFailedHandler
    {
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int CreateEnvironment([MarshalAs(UnmanagedType.U1)] bool checkRunningInstance, int runtimeType,
            [MarshalAs(UnmanagedType.LPWStr)] string userDataFolder, IntPtr options,
            [MarshalAs(UnmanagedType.Interface)] IEnvironmentCompleted handler);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern IntPtr LoadLibraryExW(string path, IntPtr reserved, uint flags);
        [DllImport("kernel32.dll", CharSet = CharSet.Ansi, SetLastError = true)]
        static extern IntPtr GetProcAddress(IntPtr module, string name);

        const string RuntimeGuid = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";   // the WebView2 runtime's stable channel

        readonly IntPtr parent;
        readonly string html;
        ICoreWebView2Controller controller;
        ICoreWebView2 core;
        bool pageLoaded;
        bool shown = true;                            // what put_IsVisible was last told
        bool dead;
        readonly List<DateTime> reloaded = new List<DateTime>();     // the page loaded again after its process failed (UTC)

        public string RuntimeVersion = "";
        public bool RuntimeMissing;                   // Failed because the runtime is not there, cannot be loaded or is too old: installing it helps
        public event Action<string> Message;          // a message from the page, as JSON
        public event Action<string> Failed;           // the reason, in words (with a code; the exception itself goes to Note)
        public event Action Created;
        public event Action<string> Dead;             // the controller is gone (its browser process ended): make a new one
        public event Action<string> Note;             // a call that failed and was let go, for the launcher's log

        public WebView(IntPtr parent, string html) { this.parent = parent; this.html = html; }

        // The folder of the installed runtime (its version folder), or null.
        public static string RuntimeFolder()
        {
            string over = Environment.GetEnvironmentVariable("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER");
            try { if (!string.IsNullOrEmpty(over) && File.Exists(ClientDll(over))) return over; }
            catch (Exception) { }     // (not a path, a quoted one say: as if not set)
            foreach (RegistryHive hive in new RegistryHive[] { RegistryHive.LocalMachine, RegistryHive.CurrentUser })
            {
                try
                {
                    using (RegistryKey root = RegistryKey.OpenBaseKey(hive, RegistryView.Registry32))
                    {
                        using (RegistryKey k = root.OpenSubKey(@"SOFTWARE\Microsoft\EdgeUpdate\ClientState\" + RuntimeGuid))
                        {
                            string dir = k == null ? null : k.GetValue("EBWebView") as string;
                            if (!string.IsNullOrEmpty(dir) && File.Exists(ClientDll(dir))) return dir;
                        }
                        using (RegistryKey k = root.OpenSubKey(@"SOFTWARE\Microsoft\EdgeUpdate\Clients\" + RuntimeGuid))
                        {
                            string location = k == null ? null : k.GetValue("location") as string;
                            string version = k == null ? null : k.GetValue("pv") as string;
                            if (!string.IsNullOrEmpty(location) && !string.IsNullOrEmpty(version))
                            {
                                string dir = Path.Combine(location, version);
                                if (File.Exists(ClientDll(dir))) return dir;
                            }
                        }
                    }
                }
                catch (Exception) { }
            }
            return null;
        }

        static string ClientDll(string folder)
        {
            return Path.Combine(folder, Environment.Is64BitProcess ? @"EBWebView\x64\EmbeddedBrowserWebView.dll" : @"EBWebView\x86\EmbeddedBrowserWebView.dll");
        }

        // Never throws: whatever goes wrong is raised as Failed.
        public void Create(string userDataFolder)
        {
            string why;
            try { why = Start(userDataFolder); }
            catch (Exception e)
            {
                Tell("the runtime could not be started: " + Describe(e));
                why = "The WebView2 runtime could not be started (" + Code(e) + ").";
            }
            if (why != null) Fail(why);
        }

        // The environment asked for (null), or why not.
        string Start(string userDataFolder)
        {
            string folder = RuntimeFolder();
            RuntimeMissing = true;
            if (folder == null) return "The Microsoft Edge WebView2 Runtime was not found.";
            RuntimeVersion = Path.GetFileName(folder.TrimEnd('\\'));
            IntPtr dll = LoadLibraryExW(ClientDll(folder), IntPtr.Zero, 0x8 /* LOAD_WITH_ALTERED_SEARCH_PATH */);
            if (dll == IntPtr.Zero) return "The WebView2 runtime could not be loaded (error " + Marshal.GetLastWin32Error() + ").";
            IntPtr entry = GetProcAddress(dll, "CreateWebViewEnvironmentWithOptionsInternal");
            if (entry == IntPtr.Zero) return "This WebView2 runtime has no entry point the launcher knows.";
            RuntimeMissing = false;
            CreateEnvironment create = (CreateEnvironment)Marshal.GetDelegateForFunctionPointer(entry, typeof(CreateEnvironment));
            try { Directory.CreateDirectory(userDataFolder); }
            catch (Exception e)
            {
                Tell("the page's data folder could not be made: " + Describe(e));
                return "LARPSLOP could not make the folder " + Places.Short(userDataFolder) + " (" + Code(e) + ").";
            }
            int hr = create(true, 0 /* installed */, userDataFolder, IntPtr.Zero, this);
            return hr < 0 ? string.Format("The WebView2 runtime refused to start (0x{0:X8}).", hr) : null;
        }

        void Fail(string why) { if (Failed != null) Failed(why); }

        void IEnvironmentCompleted.Invoke(int result, ICoreWebView2Environment environment)
        {
            if (result < 0 || environment == null) { Fail(string.Format("The WebView2 environment was not made (0x{0:X8}).", result)); return; }
            try { environment.CreateCoreWebView2Controller(parent, this); }
            catch (Exception e) { Tell("CreateCoreWebView2Controller: " + Describe(e)); Fail("The WebView2 view was not made (" + Code(e) + ")."); }
        }

        void IControllerCompleted.Invoke(int result, ICoreWebView2Controller made)
        {
            if (result < 0 || made == null) { Fail(string.Format("The WebView2 view was not made (0x{0:X8}).", result)); return; }
            try
            {
                controller = made;
                controller.get_CoreWebView2(out core);
                ICoreWebView2Settings settings;
                core.get_Settings(out settings);
                settings.put_AreDevToolsEnabled(Environment.GetEnvironmentVariable("LARPSLOP_DEVTOOLS") == "1" ? 1 : 0);
                settings.put_AreDefaultContextMenusEnabled(0);
                settings.put_IsStatusBarEnabled(0);
                settings.put_IsZoomControlEnabled(0);
                settings.put_AreHostObjectsAllowed(0);
                settings.put_AreDefaultScriptDialogsEnabled(0);
                try { ((ICoreWebView2Settings3)settings).put_AreBrowserAcceleratorKeysEnabled(0); }   // F5, Ctrl+P, Ctrl+F: none
                catch (InvalidCastException) { }
                long token;
                core.add_WebMessageReceived(this, out token);
                core.add_NavigationStarting(this, out token);
                core.add_NewWindowRequested(this, out token);
                core.add_ProcessFailed(this, out token);
                core.NavigateToString(html);
                if (Created != null) Created();
            }
            catch (Exception e) { Tell("setting up the view: " + Describe(e)); Fail("The WebView2 view could not be set up (" + Code(e) + ")."); }
        }

        // Only the launcher's own page is ever shown: a link, a dropped file or a script cannot navigate away.
        void INavigationStartingHandler.Invoke(ICoreWebView2 sender, INavigationStartingArgs args)
        {
            if (!pageLoaded) { pageLoaded = true; return; }
            args.put_Cancel(1);
        }

        void INewWindowRequestedHandler.Invoke(ICoreWebView2 sender, INewWindowRequestedArgs args) { args.put_Handled(1); }

        // A process of the page ended. The browser's own (kind 0): the controller went with it, so the launcher makes a
        // new one. The page's (1, 2): the page is loaded again, at most 3 times in 2 minutes; past that the view counts as
        // gone and the launcher makes a new one (its own limit, then its dialog). (Kind 2 comes again every few seconds
        // while the page does not answer.) A frame's or a helper's: the page has neither, nothing to do.
        void IProcessFailedHandler.Invoke(ICoreWebView2 sender, IProcessFailedArgs args)
        {
            int kind = -1;
            try { if (args != null) args.get_ProcessFailedKind(out kind); } catch (Exception) { }
            if (kind == 0) { Gone("the browser process ended (ProcessFailed kind 0)"); return; }
            if (kind == 1 || kind == 2 || kind == -1)
            {
                DateTime now = DateTime.UtcNow;
                reloaded.RemoveAll(delegate (DateTime t) { return (now - t).TotalMinutes > 2; });
                if (reloaded.Count >= 3) { Gone("the page's process failed (kind " + kind + ") after 3 reloads in 2 minutes"); return; }
                reloaded.Add(now);
                Tell("the page's process failed (kind " + kind + "): loading the page again");
                try { pageLoaded = false; core.NavigateToString(html); }
                catch (Exception e) { if (IsGone(e)) Gone("reloading after kind " + kind + ": " + Describe(e)); }
            }
        }

        void IWebMessageReceivedHandler.Invoke(ICoreWebView2 sender, IWebMessageReceivedArgs args)
        {
            string json = null;
            try { args.get_WebMessageAsJson(out json); } catch (Exception e) { Tell("a message from the page could not be read: " + Describe(e)); return; }
            if (Message != null && json != null) Message(json);
        }

        public bool Ready { get { return core != null && !dead; } }
        public bool IsDead { get { return dead; } }

        // Every call into the runtime goes through here: whatever it throws (a COMException, or an ArgumentException
        // for E_INVALIDARG, as MoveFocus can throw) is noted and let go. HRESULTs that mean the browser process is
        // gone mark the view dead, once, and the launcher makes a new one.
        bool Call(string what, Action call)
        {
            if (dead || controller == null) return false;
            try { call(); return true; }
            catch (Exception e)
            {
                if (IsGone(e)) Gone(what + ": " + Describe(e));
                else Tell(what + " failed and was let go: " + Describe(e));
                return false;
            }
        }

        // RPC_E_DISCONNECTED, RPC_S_SERVER_UNAVAILABLE, RPC_S_CALL_FAILED, HRESULT_FROM_WIN32(ERROR_INVALID_STATE)
        // (what WebView2 returns once its controller was closed), CO_E_OBJNOTCONNECTED.
        static bool IsGone(Exception e)
        {
            uint hr = (uint)Marshal.GetHRForException(e);
            return hr == 0x80010108 || hr == 0x800706BA || hr == 0x800706BE || hr == 0x8007139F || hr == 0x800401FD || e is InvalidComObjectException;
        }

        static string Describe(Exception e)
        {
            return string.Format("{0} 0x{1:X8} {2}", e.GetType().Name, (uint)Marshal.GetHRForException(e), e.Message);
        }

        // The exception's HRESULT, for words a player reads: 0x80070005
        static string Code(Exception e) { return "0x" + ((uint)Marshal.GetHRForException(e)).ToString("X8", System.Globalization.CultureInfo.InvariantCulture); }

        void Gone(string why)
        {
            if (dead) return;
            dead = true;
            Tell("the view is gone: " + why);
            if (Dead != null) try { Dead(why); } catch (Exception) { }
        }

        void Tell(string text) { if (Note != null) try { Note(text); } catch (Exception) { } }

        public void Post(string json) { if (core != null) Call("PostWebMessageAsJson", delegate { core.PostWebMessageAsJson(json); }); }

        public void Resize(int width, int height)
        {
            Rect r = new Rect(); r.Right = width; r.Bottom = height;
            Call("put_Bounds", delegate { controller.put_Bounds(r); });
        }

        public void Visible(bool on) { shown = on; Call("put_IsVisible", delegate { controller.put_IsVisible(on ? 1 : 0); }); }

        public void Moved() { Call("NotifyParentWindowPositionChanged", delegate { controller.NotifyParentWindowPositionChanged(); }); }

        // Only to a view that is shown: a hidden one has nothing to take the focus.
        public void Focus() { if (shown) Call("MoveFocus", delegate { controller.MoveFocus(0 /* programmatic */); }); }

        public void Run(string script, Action<string> done)
        {
            if (core == null) { if (done != null) done(null); return; }
            if (!Call("ExecuteScript", delegate { core.ExecuteScript(script, new ScriptDone(done)); }) && done != null) done(null);
        }

        public void Close()
        {
            ICoreWebView2Controller c = controller;
            controller = null; core = null;
            if (c != null) try { c.Close(); } catch (Exception) { }
        }

        public class ScriptDone : IExecuteScriptCompleted
        {
            readonly Action<string> done;
            public ScriptDone(Action<string> done) { this.done = done; }
            public void Invoke(int result, string json) { if (done != null) try { done(result < 0 ? null : json); } catch (Exception) { } }
        }
    }
}
