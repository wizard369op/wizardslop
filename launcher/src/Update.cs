// LARPSLOP launcher: the updater. Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
//
// At each start (unless Settings, About, "Automatic updates" is off) the launcher asks GitHub's API for the releases of
// the repository it comes from, takes the newest "larpslop-X.Y.Z" that is newer than itself, downloads its
// LARPSLOP-X.Y.Z.zip and LARPSLOP-X.Y.Z.zip.sig, and keeps the zip only when the signature is good: RSA (PKCS#1 v1.5,
// SHA-256) over the text "LARPSLOP X.Y.Z <the zip's SHA-256 in lowercase hex>", made with the private key only the
// release's maker holds (scripts\sign-release.ps1) and checked with the public key below. A release without a good
// signature is never installed, whoever can publish on the releases page; the version in the text keeps an older
// signed zip from being offered as a newer one, and the launcher in the zip must say it is that version.
//
// The zip is unpacked into <the launcher's folder>\.larpslop-update (the same drive, so putting it in place is renames
// only) and put in place while no game runs: at the launcher's next start, or at once from "Restart and update". Each
// thing at the top of the zip's LARPSLOP folder (larpslop.exe, larp.exe, D3D12\, shader-replace\, LICENSE, README.md)
// takes the place of the one of the same name, whose old self goes to .larpslop-old (the new launcher deletes it once
// it has started). All or nothing: a step that fails puts back what was moved, and a launcher ended while files move is
// undone at its next start (a journal of the moves). A saves\ folder already there is never replaced. Nothing else in
// the folder is touched, nor anything outside it: the saves, settings, logs and caches are in %LOCALAPPDATA%.
//
// A newer release whose signature is bad (checked against the zip GitHub lists before downloading, when it lists one) is
// remembered and passed over for the next older one: a bad upload never blocks a good release. One whose signature is
// good but that could not be made ready on this PC (the disk full, an antivirus holding or taking a file) is tried
// again by "Check now", or by the checks that come by themselves a day later: it is not downloaded at every start.
//
// Not updated in place: a launcher built from the source (larp.exe not beside it, or in larp's source tree; git
// updates that), and a folder Windows does not let it write in (Program Files). There a newer version is only said,
// with its page.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Net;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

namespace LarpSlop
{
    // A newer release, as the releases page lists it.
    class Offer
    {
        public string Version, Tag, Page, Zip, Sig;
        public string Digest;      // "sha256:<hex>" as GitHub lists the zip, or ""
        public long Size;          // the zip's bytes as GitHub lists them (0: not said)
    }

    // A release the updater would not take (its signature, its zip's contents); said as it is.
    class Refused : Exception { public Refused(string why) : base(why) { } }

    // A newer release not unpacked because the update already ready could not be set aside (a file of it held): that
    // one stays ready, and the newer one is not counted as failed on this PC. Said as it is.
    class EarlierHeld : Exception { public EarlierHeld(string why, Exception inner) : base(why, inner) { } }

    static class Updates
    {
#if UPDATETEST
        // A test build only (build-launcher.ps1 -UpdateTest, never a release's): the releases from a local folder served
        // over http (LARPSLOP_TEST_FEED, ending in /), signed with a test key (LARPSLOP_TEST_KEY: its modulus, base64).
        static readonly string Feed = Environment.GetEnvironmentVariable("LARPSLOP_TEST_FEED") ?? "http://127.0.0.1:9/";
        static readonly string Api = Feed + "releases.json";
        static readonly string Pages = Feed + "releases/";
        static readonly string Downloads = Pages + "download/";
        static readonly string[][] Keys = { new string[] { Environment.GetEnvironmentVariable("LARPSLOP_TEST_KEY") ?? "", "AQAB" } };
#else
        const string Repo = "wizard369op/wizardslop";
        // (GitHub's API without a sign-in: about 60 asks an hour from one address. A 403 or 429 is said, and the next
        // check asks again; there is no second route)
        const string Api = "https://api.github.com/repos/" + Repo + "/releases?per_page=30";
        const string Pages = "https://github.com/" + Repo + "/releases/";
        const string Downloads = Pages + "download/";
        // The keys a release may be signed with (RSA: modulus, exponent; base64). The private key is the release
        // maker's alone and in no repository. A second entry here lets a new key take over from an old one.
        static readonly string[][] Keys = {
            new string[] {
                "vXrrS41VQEOLL3p+rcjLYmhMQ/esV+lHq+87z3yyHxO4NGjXqas2URo7d8MtJlGEGObbWFucc40TuvOpEdU5uMCLvs226oDPJbDFvY6PmRgnSspoJ39P" +
                "3X9U4aOccvfacFNFHoUHdwuSxNxZCb9sbK4CPnvPPovZIwD9WO9/sIb+b1KpjLwfby6jMddFuZZlW78O5kPuExwe0RW2wEQpZz1qGdyDvCP6tRm0qn11" +
                "zN5PFzobmElbDDu/hiyRta5cw/LYUqw1QG4h4U7PfWUiWiKSaUOfSt7NLUmeHr3O5/DSksZlq/ymaFRKidu2E5pJ0M3UbG99IU1f11UxnBitfrdIS8UX" +
                "Y2ps3etHuyHYiKW+xydCFbHeR870d/6MjUB3lxjouoRDONc617vWHiuwp1zqcA/bBTzhrdlOzJfWIz1jL8/IuDtMjsczn0M6VHmquAsXPVWk0MiyCU9f" +
                "vAnBuoytu8fe9cvDE4bDg/OkNMFwD5HqRD7ezJHa2ys6QxnR",
                "AQAB" },
        };
#endif
        const string TagPrefix = "larpslop-";
        public const string Staging = ".larpslop-update", Backup = ".larpslop-old";
        // where an update's zip is downloaded to (and deleted from once it is unpacked)
        // Resolve only after the single launcher has selected the profile.
        public static string Folder { get { return Path.Combine(Places.Home, "updates"); } }
        const long MaxZip = 512L << 20, MaxUnpacked = 2L << 30;
        const int MaxList = 4 << 20, MaxSig = 4096;

        // the release page of a version (its notes): made here, never taken from the network
        public static string PageOf(string version) { return Pages + "tag/" + TagPrefix + version; }

        // the folder larpslop.exe is in
        public static string Install() { return Path.GetDirectoryName(Application.ExecutablePath); }

        // ---------------------------------------------------------------- versions

        // "1.2" or "1.2.3" as three numbers, or null ([0-9]: .NET's \d takes any script's digits, which int.Parse does not)
        public static int[] Parse(string v)
        {
            Match m = Regex.Match(v ?? "", @"^([0-9]{1,6})\.([0-9]{1,6})(?:\.([0-9]{1,6}))?$");
            if (!m.Success) return null;
            return new int[] { Num(m.Groups[1].Value), Num(m.Groups[2].Value), m.Groups[3].Success ? Num(m.Groups[3].Value) : 0 };
        }
        static int Num(string s) { return int.Parse(s, NumberStyles.None, CultureInfo.InvariantCulture); }

        // the same version ("1.0" and "1.0.0" are)
        public static bool Same(string a, string b) { return Parse(a) != null && Parse(b) != null && !Newer(a, b) && !Newer(b, a); }

        // `a` is newer than `b` (what is not a version is never newer, and older than any that is)
        public static bool Newer(string a, string b)
        {
            int[] x = Parse(a), y = Parse(b);
            if (x == null) return false;
            if (y == null) return true;
            for (int i = 0; i < 3; i++) if (x[i] != y[i]) return x[i] > y[i];
            return false;
        }

        // ---------------------------------------------------------------- the releases page

        // From the API's list: the releases newer than `current` that can be installed (no draft, no pre-release, its
        // zip and its .sig both uploaded at the repository's own download addresses), the newest first; a newer one
        // whose signature turns out bad is passed over for the next. `unsigned`: a still newer one that lacks its .sig
        // (said in Settings, never installed), or null.
        public static List<Offer> Offers(string json, string current, out string unsigned)
        {
            unsigned = null;
            object[] list;
            try { list = Arr(new JavaScriptSerializer { MaxJsonLength = MaxList, RecursionLimit = 16 }.DeserializeObject(json)); }
            catch (ArgumentException) { list = null; }
            catch (InvalidOperationException) { list = null; }
            if (list == null) throw new InvalidDataException("GitHub's answer is not a list of releases");
            List<Offer> offers = new List<Offer>();
            foreach (object item in list)
            {
                Dictionary<string, object> r = item as Dictionary<string, object>;
                if (r == null || Flag(r, "draft") || Flag(r, "prerelease")) continue;
                string tag = Text(r, "tag_name");
                if (!tag.StartsWith(TagPrefix, StringComparison.Ordinal)) continue;
                string v = tag.Substring(TagPrefix.Length);
                if (Parse(v) == null || !Newer(v, current) || offers.Exists(delegate (Offer x) { return !Newer(v, x.Version) && !Newer(x.Version, v); })) continue;
                string name = "LARPSLOP-" + v + ".zip", at = Downloads + tag + "/";
                Dictionary<string, object> zip = Asset(r, name), sig = Asset(r, name + ".sig");
                if (zip == null || sig == null || Text(zip, "browser_download_url") != at + name || Text(sig, "browser_download_url") != at + name + ".sig")
                {
                    if (unsigned == null || Newer(v, unsigned)) unsigned = v;
                    continue;
                }
                Offer o = new Offer();
                o.Version = v;
                o.Tag = tag;
                o.Page = PageOf(v);
                o.Zip = at + name;
                o.Sig = at + name + ".sig";
                o.Digest = Text(zip, "digest");
                o.Size = Long(zip, "size");
                offers.Add(o);
            }
            offers.Sort(delegate (Offer a, Offer b) { return Newer(a.Version, b.Version) ? -1 : Newer(b.Version, a.Version) ? 1 : 0; });
            if (unsigned != null && offers.Count > 0 && !Newer(unsigned, offers[0].Version)) unsigned = null;
            return offers;
        }

        // the newest of Offers, or null
        public static Offer Pick(string json, string current, out string unsigned)
        {
            List<Offer> l = Offers(json, current, out unsigned);
            return l.Count > 0 ? l[0] : null;
        }

        // The zip's SHA-256 as GitHub lists it ("sha256:<hex>"), or null when it lists none: with it, a signature is
        // checked before the zip is downloaded.
        public static string ListedSha(Offer o)
        {
            string d = o.Digest ?? "";
            if (!d.StartsWith("sha256:", StringComparison.Ordinal)) return null;
            string hex = d.Substring(7).ToLowerInvariant();
            return Regex.IsMatch(hex, "^[0-9a-f]{64}$") ? hex : null;
        }

        static Dictionary<string, object> Asset(Dictionary<string, object> release, string name)
        {
            object[] assets = release.ContainsKey("assets") ? Arr(release["assets"]) : null;
            if (assets == null) return null;
            foreach (object a in assets)
            {
                Dictionary<string, object> d = a as Dictionary<string, object>;
                // ("uploaded": an asset still on its way up is "open")
                if (d != null && Text(d, "name") == name && (!d.ContainsKey("state") || Text(d, "state") == "uploaded")) return d;
            }
            return null;
        }
        // a JSON list as the serializer gives it (an object[], or an ArrayList), or null
        static object[] Arr(object o)
        {
            object[] a = o as object[];
            if (a != null) return a;
            System.Collections.ArrayList l = o as System.Collections.ArrayList;
            return l != null ? l.ToArray() : null;
        }
        static bool Flag(Dictionary<string, object> d, string k) { object v; return d.TryGetValue(k, out v) && v is bool && (bool)v; }
        static string Text(Dictionary<string, object> d, string k) { object v; return d.TryGetValue(k, out v) && v is string ? (string)v : ""; }
        static long Long(Dictionary<string, object> d, string k)
        {
            object v;
            if (!d.TryGetValue(k, out v) || v == null) return 0;
            try { return Math.Max(0, Convert.ToInt64(v, CultureInfo.InvariantCulture)); } catch (Exception) { return 0; }
        }

        // ---------------------------------------------------------------- the network

        static bool tls;
        static HttpWebRequest Ask(string url, string accept)
        {
            if (!tls)
            {
                // TLS 1.2, and 1.3 on Windows 11 (build 22000 and up), whatever .NET's default for a program built as
                // this one is (SSL 3 and TLS 1.0); left as it is when .NET already leaves the choice to Windows
                if (ServicePointManager.SecurityProtocol != 0)
                    ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12 | (Environment.OSVersion.Version.Build >= 22000 ? (SecurityProtocolType)12288 : 0);
                tls = true;
            }
            HttpWebRequest q = (HttpWebRequest)WebRequest.Create(url);
            q.UserAgent = "LARPSLOP/" + Build.Version;
            q.Accept = accept;
            q.Timeout = 30000;
            q.ReadWriteTimeout = 60000;
            q.AllowAutoRedirect = true;              // (a download goes on to GitHub's file host)
            q.MaximumAutomaticRedirections = 5;
            q.AutomaticDecompression = DecompressionMethods.GZip | DecompressionMethods.Deflate;
            return q;
        }

        // A small answer as text, at most `max` bytes.
        static string Fetch(string url, string accept, int max)
        {
            HttpWebRequest q = Ask(url, accept);
            if (url == Api) q.Headers["X-GitHub-Api-Version"] = "2022-11-28";
            using (HttpWebResponse r = (HttpWebResponse)q.GetResponse())
            using (Stream s = r.GetResponseStream())
            using (MemoryStream m = new MemoryStream())
            {
                byte[] buf = new byte[16384];
                int n;
                while ((n = Receive(s, buf)) > 0)
                {
                    if (m.Length + n > max) throw new InvalidDataException("GitHub's answer is larger than LARPSLOP takes");
                    m.Write(buf, 0, n);
                }
                return Encoding.UTF8.GetString(m.ToArray());
            }
        }

        public static string Releases() { return Fetch(Api, "application/vnd.github+json", MaxList); }

        // A read from the network. A connection lost while the answer comes in is the network's fault and said so (Say
        // reads any other IOException as the disk's).
        static int Receive(Stream s, byte[] buf)
        {
            try { return s.Read(buf, 0, buf.Length); }
            catch (IOException e) { throw new WebException(e.Message, e, WebExceptionStatus.ConnectionClosed, null); }
        }

        // ---------------------------------------------------------------- the releases' notes

        // The most of a release's notes kept and shown (its body on the releases page; Markdown).
        public const int NotesMost = 16384;
        const int NotesKept = 24;

        // Every listed release's notes by version (drafts left out): its body, at most NotesMost characters, "\n" lines.
        // Text only: the page shows it through its own small Markdown reader, which makes no links and no HTML. Not
        // signed (the signature covers the zip): whoever can edit the releases page can change what it says.
        public static Dictionary<string, string> NotesOf(string json)
        {
            Dictionary<string, string> d = new Dictionary<string, string>();
            object[] list;
            try { list = Arr(new JavaScriptSerializer { MaxJsonLength = MaxList, RecursionLimit = 16 }.DeserializeObject(json)); }
            catch (ArgumentException) { return d; }
            catch (InvalidOperationException) { return d; }
            if (list == null) return d;
            foreach (object item in list)
            {
                Dictionary<string, object> r = item as Dictionary<string, object>;
                if (r == null || Flag(r, "draft")) continue;
                string tag = Text(r, "tag_name");
                if (!tag.StartsWith(TagPrefix, StringComparison.Ordinal)) continue;
                string v = tag.Substring(TagPrefix.Length), body = Text(r, "body").Replace("\r\n", "\n").Trim();
                if (Parse(v) == null || body.Length == 0) continue;
                if (body.Length > NotesMost) body = body.Substring(0, NotesMost).TrimEnd() + "\n\n…";
                d[v] = body;
            }
            return d;
        }

        // The notes kept from the last look at the releases (Places.Home\release-notes.json, outside the updates folder
        // so a tidy keeps them): the newest NotesKept versions'.
        static Dictionary<string, string> notes;
        static readonly object notesGate = new object();
        static string NotesFile { get { return Path.Combine(Places.Home, "release-notes.json"); } }

        public static void KeepNotes(Dictionary<string, string> found)
        {
            if (found == null || found.Count == 0) return;
            lock (notesGate)
            {
                Dictionary<string, string> all = new Dictionary<string, string>(LoadNotes());
                foreach (KeyValuePair<string, string> p in found) all[p.Key] = p.Value;
                List<string> versions = new List<string>(all.Keys);
                versions.Sort(delegate (string a, string b) { return Newer(a, b) ? -1 : Newer(b, a) ? 1 : 0; });
                Dictionary<string, string> kept = new Dictionary<string, string>();
                Dictionary<string, object> json = new Dictionary<string, object>();
                for (int i = 0; i < versions.Count && i < NotesKept; i++) { kept[versions[i]] = all[versions[i]]; json[versions[i]] = all[versions[i]]; }
                notes = kept;
                try { Directory.CreateDirectory(Places.Home); WriteFlushed(NotesFile, Json.Write(json)); }
                catch (Exception e) { LauncherLog.Write("update: the releases' notes could not be kept: " + e.Message); }
            }
        }

        // A version's notes as kept, or null.
        public static string NotesFor(string version)
        {
            if (version == null) return null;
            lock (notesGate)
            {
                foreach (KeyValuePair<string, string> p in LoadNotes()) if (Same(p.Key, version)) return p.Value;
                return null;
            }
        }

        static Dictionary<string, string> LoadNotes()
        {
            if (notes != null) return notes;
            Dictionary<string, string> d = new Dictionary<string, string>();
            try
            {
                if (File.Exists(NotesFile))
                    foreach (KeyValuePair<string, object> p in Json.Read(File.ReadAllText(NotesFile, Encoding.UTF8)))
                    {
                        string s = p.Value as string;
                        if (Parse(p.Key) != null && s != null) d[p.Key] = s.Length > NotesMost + 4 ? s.Substring(0, NotesMost) : s;
                    }
            }
            catch (Exception) { }
            notes = d;
            return d;
        }

        // The zip to `file` (its .part first, then renamed), and its SHA-256 in lowercase hex; progress(got, of) four
        // times a second at most.
        public static string Download(Offer o, string file, Action<long, long> progress)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            string part = file + ".part", hex;
            HttpWebRequest q = Ask(o.Zip, "application/octet-stream");
            using (HttpWebResponse r = (HttpWebResponse)q.GetResponse())
            {
                long length = r.ContentLength;
                if (o.Size > 0 && length > 0 && length != o.Size) throw new Refused("the download is not the size the releases page gives");
                long of = length > 0 ? length : o.Size;
                if (of > MaxZip) throw new Refused("the download is larger than LARPSLOP takes");
                using (Stream s = r.GetResponseStream())
                using (FileStream f = new FileStream(part, FileMode.Create, FileAccess.Write, FileShare.None))
                using (SHA256 h = SHA256.Create())
                {
                    byte[] buf = new byte[81920];
                    long got = 0;
                    DateTime said = DateTime.MinValue;
                    int n;
                    while ((n = Receive(s, buf)) > 0)
                    {
                        got += n;
                        if (got > MaxZip || (of > 0 && got > of)) throw new Refused("the download is larger than the releases page gives");
                        f.Write(buf, 0, n);
                        h.TransformBlock(buf, 0, n, null, 0);
                        if ((DateTime.UtcNow - said).TotalMilliseconds >= 250) { said = DateTime.UtcNow; progress(got, of); }
                    }
                    h.TransformFinalBlock(buf, 0, 0);
                    if (of > 0 && got != of) throw new WebException("the download ended early", WebExceptionStatus.ConnectionClosed);
                    progress(got, of);
                    hex = Hex(h.Hash);
                }
            }
            if (File.Exists(file)) File.Delete(file);
            File.Move(part, file);
            return hex;
        }

        public static string SigOf(Offer o) { return Fetch(o.Sig, "application/octet-stream", MaxSig); }

        // What a refused release is remembered by: its version, the zip GitHub lists (else its size) and its .sig, so
        // a new upload of either is checked again.
        public static string RefusalKey(Offer o, string sigText)
        {
            using (SHA256 h = SHA256.Create())
                return o.Version + " " + (ListedSha(o) ?? "size" + o.Size.ToString(CultureInfo.InvariantCulture)) + " " +
                       Hex(h.ComputeHash(Encoding.UTF8.GetBytes((sigText ?? "").Trim()))).Substring(0, 16);
        }

        static string Hex(byte[] b)
        {
            StringBuilder s = new StringBuilder(b.Length * 2);
            foreach (byte x in b) s.Append(x.ToString("x2", CultureInfo.InvariantCulture));
            return s.ToString();
        }

        // ---------------------------------------------------------------- the signature

        // what the release's maker signs (scripts\sign-release.ps1 makes the same text)
        public static string Message(string version, string sha256) { return "LARPSLOP " + version + " " + sha256.ToLowerInvariant(); }

        // `sigText` (the .sig file: the signature in base64) is a key's of ours over Message(version, sha256)
        public static bool Signed(string version, string sha256, string sigText) { return Signed(version, sha256, sigText, Keys); }

        static bool Signed(string version, string sha256, string sigText, string[][] keys)
        {
            byte[] sig;
            try { sig = Convert.FromBase64String((sigText ?? "").Trim()); }
            catch (FormatException) { return false; }
            if (sig.Length == 0) return false;
            byte[] text = Encoding.ASCII.GetBytes(Message(version, sha256));
            foreach (string[] k in keys)
            {
                try
                {
                    using (RSACng rsa = new RSACng())
                    {
                        RSAParameters p = new RSAParameters();
                        p.Modulus = Convert.FromBase64String(k[0]);
                        p.Exponent = Convert.FromBase64String(k[1]);
                        if (p.Modulus.Length < 256) continue;      // (2048 bits at the least)
                        rsa.ImportParameters(p);
                        if (rsa.VerifyData(text, sig, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1)) return true;
                    }
                }
                catch (CryptographicException) { }
                catch (FormatException) { }
            }
            return false;
        }

        // ---------------------------------------------------------------- the zip, staged

        // The zip's LARPSLOP folder into <install>\.larpslop-update\files, checked as it goes: the zip the one whose
        // SHA-256 is `sha256`, every entry inside that folder (no "..", no drive, no name Windows would change),
        // larpslop.exe and larp.exe in it, and the launcher the version the release says; then ready.json beside it,
        // last (with how many files and bytes were unpacked, for Apply). It is unpacked into .larpslop-update.new
        // first and takes the place of an earlier staging only once it is whole: one that fails is deleted and an
        // update already ready stays as it was.
        public static void Unpack(string zip, string install, string version, string sha256)
        {
            string stage = Path.Combine(install, Staging), next = stage + Next, files = Path.Combine(next, "files");
            Wipe(next);
            try
            {
                Directory.CreateDirectory(files);
                Hide(next);
                string root = Path.GetFullPath(files).TrimEnd('\\') + "\\";
                long total = 0, count = 0;
                // (opened once, so nothing can write to it until it is unpacked, and hashed again through that handle:
                // the bytes unpacked are the bytes whose signature was checked)
                using (FileStream f = new FileStream(zip, FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                    using (SHA256 h = SHA256.Create())
                        if (!string.Equals(Hex(h.ComputeHash(f)), sha256, StringComparison.OrdinalIgnoreCase))
                            throw new Refused("the downloaded zip changed on the disk before it was unpacked");
                    f.Position = 0;
                    using (ZipArchive a = new ZipArchive(f, ZipArchiveMode.Read))
                    {
                        foreach (ZipArchiveEntry e in a.Entries)
                        {
                            string rel = Inside(e.FullName);
                            if (rel == null) continue;                    // (the LARPSLOP folder itself)
                            string to = Path.GetFullPath(Path.Combine(files, rel.TrimEnd('/').Replace('/', '\\')));
                            if (!to.StartsWith(root, StringComparison.OrdinalIgnoreCase)) throw new Refused("the zip names a file outside its LARPSLOP folder");
                            if (rel.EndsWith("/", StringComparison.Ordinal)) { Directory.CreateDirectory(to); continue; }
                            Directory.CreateDirectory(Path.GetDirectoryName(to));
                            using (Stream s = e.Open())
                            using (FileStream o = new FileStream(to, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                            {
                                byte[] buf = new byte[81920];
                                int n;
                                while ((n = s.Read(buf, 0, buf.Length)) > 0)
                                {
                                    total += n;
                                    if (total > MaxUnpacked) throw new Refused("the zip unpacks to more than LARPSLOP takes");
                                    o.Write(buf, 0, n);
                                }
                                o.Flush(true);           // (on the disk before ready.json says it is: a power cut keeps no half files)
                            }
                            count++;
                        }
                    }
                }
                string launcher = Path.Combine(files, "larpslop.exe");
                if (!File.Exists(launcher) || !File.Exists(Path.Combine(files, "larp.exe"))) throw new Refused("the zip has no larpslop.exe or no larp.exe in its LARPSLOP folder");
                // (a launcher that says another version would find this release newer again at every start)
                string says = FileVersionInfo.GetVersionInfo(launcher).ProductVersion;
                if (says != version) throw new Refused("the release " + version + " holds a launcher that says it is " + (string.IsNullOrEmpty(says) ? "no version" : says));
                Dictionary<string, object> ready = new Dictionary<string, object>();
                ready["version"] = version;
                ready["sha256"] = sha256;
                ready["at"] = DateTime.UtcNow.ToString("o", CultureInfo.InvariantCulture);
                ready["files"] = count;
                ready["bytes"] = total;
                WriteFlushed(Path.Combine(next, "ready.json"), Json.Write(ready));
                // the earlier staging renamed aside whole, this one moved into its place, and only then the earlier one
                // deleted: a file of it held (a scanner) leaves it ready as it was, never half deleted (EarlierHeld)
                string earlier = stage + Earlier;
                if (Directory.Exists(stage))
                {
                    try { Wipe(earlier); Move(stage, earlier); }
                    catch (Exception e)
                    {
                        Log("update: the update ready before could not be set aside (" + e.Message + "), so it stays and " + version + " is not unpacked");
                        throw new EarlierHeld(version + " wasn’t unpacked because a file of the update downloaded before is in use, perhaps by a virus scanner", e);
                    }
                }
                try { Move(next, stage, 25); }    // (a scanner may still be reading the new files: a few seconds)
                catch (Exception)
                {
                    if (Directory.Exists(earlier) && !Directory.Exists(stage)) try { Move(earlier, stage); } catch (Exception) { }     // (else Tidy)
                    throw;
                }
                try { Wipe(earlier); } catch (Exception) { }      // (else Tidy, at the next start)
            }
            catch (Exception)
            {
                try { Wipe(next); } catch (Exception) { }      // (else Tidy, at the next start)
                throw;
            }
        }
        const string Next = ".new", Earlier = ".old";

        static void WriteFlushed(string path, string text)
        {
            byte[] b = new UTF8Encoding(false).GetBytes(text);
            using (FileStream f = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None))
            {
                f.Write(b, 0, b.Length);
                f.Flush(true);
            }
        }

        // "LARPSLOP/<rel>": rel; "LARPSLOP/": null; anything else throws (outside the folder, a part that is empty,
        // "." or "..", one with a drive's colon or a character Windows refuses, one Windows would change (a space or a
        // dot at its end), or one of the updater's own folders at the top)
        static string Inside(string name)
        {
            string n = (name ?? "").Replace('\\', '/');
            if (!n.StartsWith("LARPSLOP/", StringComparison.Ordinal)) throw new Refused("the zip holds something outside its LARPSLOP folder");
            string rel = n.Substring("LARPSLOP/".Length);
            if (rel.Length == 0) return null;
            string[] parts = (rel.EndsWith("/", StringComparison.Ordinal) ? rel.Substring(0, rel.Length - 1) : rel).Split('/');
            foreach (string p in parts)
                if (p.Length == 0 || p == "." || p == ".." || p.IndexOfAny(Bad) >= 0 || p.EndsWith(" ", StringComparison.Ordinal) || p.EndsWith(".", StringComparison.Ordinal))
                    throw new Refused("the zip holds a name LARPSLOP does not take: " + name);
            if (parts[0].StartsWith(".larpslop", StringComparison.OrdinalIgnoreCase)) throw new Refused("the zip holds a name LARPSLOP does not take: " + name);
            return rel;
        }
        static readonly char[] Bad = { ':', '*', '?', '"', '<', '>', '|', '\0' };

        // A staged update dropped (it does not go in). While an Apply stopped halfway is not undone (its journal there),
        // only ready.json goes: the staging holds new files Recover still has to move out of the way.
        public static void Unstage(string install)
        {
            string stage = Path.Combine(install, Staging);
            try
            {
                if (File.Exists(Path.Combine(stage, Journal))) File.Delete(Path.Combine(stage, "ready.json"));
                else Wipe(stage);
            }
            catch (Exception) { }
        }

        // The version staged in this folder and ready (ready.json is written last), or null.
        public static string Staged(string install)
        {
            try
            {
                string ready = Path.Combine(install, Staging, "ready.json");
                if (!File.Exists(ready) || !Directory.Exists(Path.Combine(install, Staging, "files"))) return null;
                object v;
                string version = Json.Read(File.ReadAllText(ready, Encoding.UTF8)).TryGetValue("version", out v) ? v as string : null;
                return Parse(version) != null ? version : null;
            }
            catch (Exception) { return null; }
        }

        // ---------------------------------------------------------------- putting it in place

        // The staged update put in place, all or nothing: null when it is, else why not (and the folder is as it was).
        // `version`: the staged one. While files move, a journal is on the disk (.larpslop-update\applying: the folder
        // the old files go to, then the names to move), so a launcher ended halfway (a power cut, Task Manager) is
        // undone at the next start (Recover). The player's saves\ is never replaced (only put there when missing).
        public static string Apply(string install, out string version)
        {
            version = Staged(install);
            if (version == null) return "no update is downloaded";
            string files = Path.Combine(install, Staging, "files"), journal = Path.Combine(install, Staging, Journal);
            if (File.Exists(journal)) return "an update was stopped halfway and could not all be undone: extract the LARPSLOP ZIP again";
            string missing;
            try { missing = Missing(install, version); }
            catch (Exception e) { return "LARPSLOP could not read the downloaded update (" + e.Message + ")"; }
            if (missing != null)
            {
                Log("update: the staged " + version + " is no longer whole (" + missing + "), dropped");
                Unstage(install);
                return "the downloaded update changed since it was checked (" + missing + "), so it was dropped";
            }
            string busy = InUse(install);
            if (busy != null) return busy;
            // (larpslop.exe last: a folder that will not move stops it before the launcher is touched)
            List<string> entries = new List<string>(Directory.GetFileSystemEntries(files));
            entries.RemoveAll(delegate (string e) { return Path.GetFileName(e).Equals("saves", StringComparison.OrdinalIgnoreCase) && Directory.Exists(Path.Combine(install, "saves")); });
            entries.Sort(delegate (string a, string b)
            {
                bool la = Path.GetFileName(a).Equals("larpslop.exe", StringComparison.OrdinalIgnoreCase), lb = Path.GetFileName(b).Equals("larpslop.exe", StringComparison.OrdinalIgnoreCase);
                return la != lb ? (la ? 1 : -1) : StringComparer.OrdinalIgnoreCase.Compare(a, b);
            });
            string old;
            try
            {
                old = FreshBackup(install);
                List<string> plan = new List<string>();
                plan.Add(Path.GetFileName(old));
                foreach (string e in entries) plan.Add(Path.GetFileName(e));
                // (written beside it and renamed once on the disk: the journal is whole or not there, never empty)
                WriteFlushed(journal + Next, string.Join("\n", plan.ToArray()));
                File.Move(journal + Next, journal);
            }
            catch (Exception e)
            {
                try { File.Delete(journal + Next); } catch (Exception) { }
                return "LARPSLOP could not write in its folder (" + e.Message + ")";
            }
            List<KeyValuePair<string, string>> moved = new List<KeyValuePair<string, string>>();
            try
            {
                foreach (string from in entries)
                {
                    string name = Path.GetFileName(from), to = Path.Combine(install, name), aside = Path.Combine(old, name);
                    if (File.Exists(to) || Directory.Exists(to)) { Move(to, aside); moved.Add(new KeyValuePair<string, string>(to, aside)); }
                    Move(from, to);
                    moved.Add(new KeyValuePair<string, string>(from, to));
                }
            }
            catch (Exception e)
            {
                // everything back where it was, the last move first
                List<string> stuck = new List<string>();
                for (int i = moved.Count - 1; i >= 0; i--)
                {
                    try { Move(moved[i].Value, moved[i].Key); }
                    catch (Exception) { stuck.Add(Path.GetFileName(moved[i].Key)); }
                }
                Log("update: putting " + version + " in place failed: " + e.Message + (stuck.Count > 0 ? "; not put back: " + string.Join(", ", stuck.ToArray()) : "; all put back"));
                if (stuck.Count > 0)
                    return "it could not be put in place, and not all the old files could be put back (" + string.Join(", ", stuck.ToArray()) + "): LARPSLOP tries again at its next start";
                try { File.Delete(journal); } catch (Exception) { }      // (else Recover, at the next start, finds nothing to do)
                return "its files could not be put in place (" + e.Message + "), LARPSLOP is as it was";
            }
            // done: the journal says so before it goes (one that stays is not undone), then the staging goes
            try { WriteFlushed(journal, Done); File.Delete(journal); } catch (Exception) { }
            try { Wipe(Path.Combine(install, Staging)); } catch (Exception) { }     // (else Tidy, at the next start)
            return null;
        }
        const string Journal = "applying", Done = "done";

        // What the staged update lacks to be the release it was checked as, or null: larpslop.exe and larp.exe, the
        // launcher the version staged, and as many files and bytes as Unpack wrote (an antivirus may take a file days
        // after it was checked). A ready.json from a launcher before this one gives no count: the first checks only.
        static string Missing(string install, string version)
        {
            string stage = Path.Combine(install, Staging), files = Path.Combine(stage, "files"), launcher = Path.Combine(files, "larpslop.exe");
            if (!File.Exists(launcher)) return "larpslop.exe is missing";
            if (!File.Exists(Path.Combine(files, "larp.exe"))) return "larp.exe is missing";
            if (FileVersionInfo.GetVersionInfo(launcher).ProductVersion != version) return "its larpslop.exe is not " + version;
            Dictionary<string, object> ready = Json.Read(File.ReadAllText(Path.Combine(stage, "ready.json"), Encoding.UTF8));
            long count = Long(ready, "files"), bytes = Long(ready, "bytes");
            if (count <= 0) return null;
            long n = 0, b = 0;
            foreach (string f in Directory.GetFiles(files, "*", SearchOption.AllDirectories)) { n++; b += new FileInfo(f).Length; }
            if (n < count) return count - n == 1 ? "one of its files is missing" : (count - n).ToString(CultureInfo.InvariantCulture) + " of its files are missing";
            return n != count || b != bytes ? "its files changed" : null;
        }

        // the launcher's log, but not from the self-test's own folder (its failures are made on purpose)
        static bool testing;
        static void Log(string text) { if (!testing) LauncherLog.Write(text); }

        // At a start, before anything else: an Apply ended halfway (its journal still there) undone, so the folder is
        // the old version whole again and the update still staged (it goes in as any staged update). Null when there
        // was nothing to undo, or it is undone; else what is still not back.
        public static string Recover(string install)
        {
            string stage = Path.Combine(install, Staging), journal = Path.Combine(stage, Journal), files = Path.Combine(stage, "files");
            if (!File.Exists(journal)) return null;
            string text;
            try { text = File.ReadAllText(journal, Encoding.UTF8); }
            catch (Exception e) { return "its journal could not be read (" + e.Message + ")"; }
            // (nothing written in it: a power cut as it was made, before the first move, or as "done" took the plan's
            // place, after the last; nothing to undo either way)
            if (text.Trim('\0', ' ', '\t', '\r', '\n').Length == 0)
            {
                try { File.Delete(journal); } catch (Exception) { }
                Log("update: an empty journal was let go");
                return null;
            }
            string[] plan = text.Split(new char[] { '\n' }, StringSplitOptions.RemoveEmptyEntries);
            if (plan.Length == 1 && plan[0].Trim() == Done) { try { File.Delete(journal); } catch (Exception) { } return null; }
            Func<string, bool> plain = delegate (string n) { return n.Length > 0 && n.IndexOfAny(new char[] { '\\', '/', ':' }) < 0 && n != "." && n != ".."; };
            if (plan.Length == 0 || !plain(plan[0]) || !plan[0].StartsWith(Backup, StringComparison.OrdinalIgnoreCase))
                return "its journal is not one LARPSLOP wrote";
            string old = Path.Combine(install, plan[0]);
            List<string> stuck = new List<string>();
            try { Directory.CreateDirectory(files); } catch (Exception e) { return "the staging could not be made again (" + e.Message + ")"; }
            // the last move first: a new file that went in goes back to the staging, then the old one comes back
            for (int i = plan.Length - 1; i >= 1; i--)
            {
                string n = plan[i].Trim();
                if (!plain(n)) continue;
                string inst = Path.Combine(install, n), stg = Path.Combine(files, n), bak = Path.Combine(old, n);
                try
                {
                    bool atInst = File.Exists(inst) || Directory.Exists(inst);
                    if (atInst && !File.Exists(stg) && !Directory.Exists(stg)) { Move(inst, stg); atInst = false; }
                    if (File.Exists(bak) || Directory.Exists(bak))
                    {
                        if (atInst) throw new IOException(n + " is both in place and aside");
                        Move(bak, inst);
                    }
                }
                catch (Exception) { stuck.Add(n); }
            }
            if (stuck.Count > 0)
            {
                Log("update: an update stopped halfway, not all undone: " + string.Join(", ", stuck.ToArray()));
                return "not all of an update stopped halfway could be undone (" + string.Join(", ", stuck.ToArray()) + ")";
            }
            try { File.Delete(journal); } catch (Exception) { }
            Log("update: an update stopped halfway was undone; it goes in again from the staging");
            return null;
        }

        // larp.exe, or the D3D12 runtime it loads, running from this folder: Windows keeps a running program's files
        // from being opened for writing (nothing is written; a few tries, for a scanner that holds a file a moment).
        // A file marked read-only (some unzip tools keep the mark) loses the mark: the update only renames it, and the
        // mark would keep its old copy from being deleted later.
        static string InUse(string install)
        {
            foreach (string c in new string[] { "larp.exe", @"D3D12\D3D12Core.dll", @"D3D12\d3d12SDKLayers.dll" })
            {
                string p = Path.Combine(install, c);
                if (!File.Exists(p)) continue;
                for (int i = 0; ; i++)
                {
                    try { using (new FileStream(p, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { } break; }
                    catch (UnauthorizedAccessException)
                    {
                        if (Unmark(p)) continue;
                        return "Windows does not let LARPSLOP change " + c;
                    }
                    catch (IOException e)
                    {
                        if (!File.Exists(p)) break;
                        // (only a file another program has open is "in use"; anything else is said as it is)
                        if (!Held(e)) return "Windows does not let LARPSLOP change " + c + " (" + e.Message + ")";
                        if (i >= 5) return "larp.exe is running from LARPSLOP's folder (" + c + " is in use)";
                    }
                    Thread.Sleep(300);
                }
            }
            return null;
        }
        // (ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION)
        static bool Held(IOException e) { uint hr = (uint)e.HResult; return hr == 0x80070020u || hr == 0x80070021u; }

        // A file's read-only mark taken off: true when it had one and it went. Never a link's.
        static bool Unmark(string path)
        {
            try
            {
                FileAttributes a = File.GetAttributes(path);
                if ((a & FileAttributes.ReadOnly) == 0 || (a & FileAttributes.ReparsePoint) != 0) return false;
                File.SetAttributes(path, a & ~FileAttributes.ReadOnly);
                return true;
            }
            catch (Exception) { return false; }
        }

        static string FreshBackup(string install)
        {
            string old = Path.Combine(install, Backup);
            if (Directory.Exists(old))
            {
                try { DropBackup(install, old); }
                catch (Exception) { old += "-" + DateTime.UtcNow.Ticks.ToString(CultureInfo.InvariantCulture); }
            }
            Directory.CreateDirectory(old);
            Hide(old);
            return old;
        }

        // A folder of old files (.larpslop-old*) deleted. What in it LARPSLOP's folder no longer has goes back first (an
        // undo that did not finish, its journal since gone with its staging): only old files with a new one in their
        // place are deleted. One that cannot go back keeps the whole folder (this throws).
        static void DropBackup(string install, string dir)
        {
            foreach (string e in Directory.GetFileSystemEntries(dir))
            {
                string name = Path.GetFileName(e), to = Path.Combine(install, name);
                if (File.Exists(to) || Directory.Exists(to)) continue;
                Move(e, to);
                Log("update: " + name + " was missing and is put back from " + Path.GetFileName(dir));
            }
            try { Directory.Delete(dir, true); }
            catch (Exception)
            {
                // (a file marked read-only, kept from the player's unzip: the marks go, then once more)
                Writable(dir);
                Directory.Delete(dir, true);
            }
        }

        // every read-only mark in a folder taken off (links are not followed: what they point at is not ours)
        static void Writable(string dir)
        {
            Unmark(dir);
            foreach (string f in Directory.GetFiles(dir)) Unmark(f);
            foreach (string d in Directory.GetDirectories(dir))
                if ((File.GetAttributes(d) & FileAttributes.ReparsePoint) == 0) Writable(d);
        }

        // a file or a folder renamed (a few tries: a scanner may hold a new file a moment)
        static void Move(string from, string to, int tries = 6)
        {
            for (int i = 1; ; i++)
            {
                try
                {
                    if (Directory.Exists(from)) Directory.Move(from, to); else File.Move(from, to);
                    return;
                }
                catch (IOException) { if (i >= tries) throw; }
                catch (UnauthorizedAccessException) { if (i >= tries) throw; }
                Thread.Sleep(200);
            }
        }

        static void Wipe(string dir)
        {
            if (!Directory.Exists(dir)) return;
            try { Directory.Delete(dir, true); }
            catch (Exception)
            {
                // (a file in it held a moment: once more)
                Thread.Sleep(300);
                Directory.Delete(dir, true);
            }
        }

        static void Hide(string dir)
        {
            try { File.SetAttributes(dir, File.GetAttributes(dir) | FileAttributes.Hidden); } catch (Exception) { }
        }

        // The new launcher started, told to wait until this one has ended. `asStarted` (at a start): its window shown
        // the way this one's was asked to be (a shortcut set to "Minimized" asks for minimized and not in front, and the
        // new window does the same), else as a window of its own. A window that is not minimized gets this one's right
        // to come to the front (the player just started it, or clicked): else Windows may open it behind the others.
        public static void Restart(string install, string from, bool asStarted)
        {
            string exe = Path.Combine(install, "larpslop.exe");
            string args = "--after " + Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture) + " --updated-from " + from;
            int show = asStarted ? StartShow() : -1;
            if (show >= 0)
            {
                StartupInfo si = new StartupInfo();
                si.cb = Marshal.SizeOf(typeof(StartupInfo));
                si.dwFlags = UseShowWindow;
                si.wShowWindow = (short)show;
                ProcessInformation pi;
                if (!CreateProcessW(exe, new StringBuilder("\"" + exe + "\" " + args), IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, install, ref si, out pi))
                    throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
                if (!Minimized(show)) AllowSetForegroundWindow(pi.dwProcessId);
                CloseHandle(pi.hThread);
                CloseHandle(pi.hProcess);
                return;
            }
            ProcessStartInfo i = new ProcessStartInfo(exe, args);
            i.UseShellExecute = false;
            i.WorkingDirectory = install;
            using (Process p = Process.Start(i)) { if (p != null) AllowSetForegroundWindow(p.Id); }
        }
        [DllImport("user32.dll")] static extern bool AllowSetForegroundWindow(int processId);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern bool CreateProcessW(string application, StringBuilder commandLine, IntPtr processAttributes, IntPtr threadAttributes,
                                          bool inheritHandles, uint flags, IntPtr environment, string directory, ref StartupInfo si, out ProcessInformation pi);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
        [StructLayout(LayoutKind.Sequential)]
        struct ProcessInformation { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }
        const int UseShowWindow = 1;       // STARTF_USESHOWWINDOW

        // How this launcher's starter asked for its window to be shown (STARTUPINFO's wShowWindow), or -1 when it did
        // not say.
        static int StartShow()
        {
            try
            {
                StartupInfo si = new StartupInfo();
                si.cb = Marshal.SizeOf(typeof(StartupInfo));
                GetStartupInfoW(ref si);
                return (si.dwFlags & UseShowWindow) != 0 ? si.wShowWindow : -1;
            }
            catch (Exception) { return -1; }
        }
        // (SW_SHOWMINIMIZED, SW_MINIMIZE, SW_SHOWMINNOACTIVE, SW_FORCEMINIMIZE)
        static bool Minimized(int show) { return show == 2 || show == 6 || show == 7 || show == 11; }

        // This launcher was started minimized (a shortcut set to "Minimized", or a script).
        public static bool StartedMinimized() { return Minimized(StartShow()); }
        [DllImport("kernel32.dll")] static extern void GetStartupInfoW(ref StartupInfo si);
        [StructLayout(LayoutKind.Sequential)]
        struct StartupInfo
        {
            public int cb;
            public IntPtr lpReserved, lpDesktop, lpTitle;
            public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
            public short wShowWindow, cbReserved2;
            public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
        }

        // What updates leave behind, after a start: the old files (.larpslop-old*, what the folder lacks put back from
        // them first), a staged update that is not newer than this launcher, an unpack cut short (an earlier staging it
        // set aside put back), and the downloads.
        public static void Tidy(string install, string downloads)
        {
            try { Wipe(Path.Combine(install, Staging + Next)); } catch (Exception) { }
            // (an Unpack ended between its two renames: the update ready before goes back, unless the new one is in place)
            string earlier = Path.Combine(install, Staging + Earlier);
            try
            {
                if (Directory.Exists(earlier) && !Directory.Exists(Path.Combine(install, Staging))) Move(earlier, Path.Combine(install, Staging));
                else Wipe(earlier);
            }
            catch (Exception) { }
            // (an update stopped halfway and not undone: its old files are kept, and its staging)
            if (!File.Exists(Path.Combine(install, Staging, Journal)))
            {
                try
                {
                    // (the newest first: .larpslop-old-<ticks> is made when .larpslop-old could not be deleted)
                    List<string> olds = new List<string>(Directory.GetDirectories(install, Backup + "*"));
                    olds.Sort(delegate (string a, string b) { return string.CompareOrdinal(b, a); });
                    foreach (string d in olds) try { DropBackup(install, d); } catch (Exception) { }
                }
                catch (Exception) { }
                string staged = Staged(install);
                if (Directory.Exists(Path.Combine(install, Staging)) && (staged == null || !Newer(staged, Build.Version)))
                    try { Wipe(Path.Combine(install, Staging)); } catch (Exception) { }
            }
            try { if (Directory.Exists(downloads)) foreach (string f in Directory.GetFiles(downloads)) try { File.Delete(f); } catch (Exception) { } }
            catch (Exception) { }
        }

        // Why this launcher is not updated in place, or null: "source" (built from the source: larp.exe is not beside
        // it, or the folder is inside larp's source tree), "renamed" (its file is not larpslop.exe, the one an update
        // replaces: it would download the same update at every start), "readonly" (Windows does not let it write in
        // its folder).
        public static string Cant(string install)
        {
            if (!File.Exists(Path.Combine(install, "larp.exe")) || Places.LarpTree(install) != null) return "source";
            if (!Path.GetFileName(Application.ExecutablePath).Equals("larpslop.exe", StringComparison.OrdinalIgnoreCase)) return "renamed";
            string probe = Path.Combine(install, ".larpslop-write-" + Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture));
            try { File.WriteAllBytes(probe, new byte[0]); File.Delete(probe); return null; }
            catch (Exception) { return "readonly"; }
        }

        // What went wrong, in a few plain words (the launcher's log has the rest).
        public static string Say(Exception e)
        {
            WebException w = e as WebException;
            if (w != null)
            {
                HttpWebResponse r = w.Response as HttpWebResponse;
                if (r != null)
                {
                    int code = (int)r.StatusCode;
                    if (code == 403 || code == 429) return "GitHub takes no more checks from your address for now";
                    return "GitHub answered " + code.ToString(CultureInfo.InvariantCulture);
                }
                switch (w.Status)
                {
                    case WebExceptionStatus.Timeout: return "GitHub did not answer in time";
                    case WebExceptionStatus.NameResolutionFailure:
                    case WebExceptionStatus.ProxyNameResolutionFailure:
                    case WebExceptionStatus.ConnectFailure: return "no connection to GitHub";
                    case WebExceptionStatus.TrustFailure:
                    case WebExceptionStatus.SecureChannelFailure: return "the connection to GitHub could not be made secure";
                    case WebExceptionStatus.ConnectionClosed: return "the connection to GitHub was cut off";
                    default: return "the connection to GitHub failed";
                }
            }
            if (e is Refused || e is InvalidDataException) return e.Message;
            if (e is IOException || e is UnauthorizedAccessException) return "the files could not be written (" + e.Message + ")";
            return e.Message;
        }

        // ---------------------------------------------------------------- a failure on this PC

        // A release that could not be downloaded or made ready because of this PC (the disk full, an antivirus holding
        // or taking a file, a path too long), or whose signed zip Unpack refused, is remembered with when and why
        // (settings: "update_failed"). The checks that come by themselves pass it over for a day and say why; "Check now"
        // tries it at once. The network's faults are not remembered: the next check tries again.
        public const string FailedKey = "update_failed";

        public static string FailedNote(string version, string why, DateTime utc)
        {
            return version + "\n" + utc.ToString("o", CultureInfo.InvariantCulture) + "\n" + why;
        }

        // Why `version` failed here less than a day before `utc`, as FailedNote kept it, or null. (A clock set back
        // since: tried again.)
        public static string FailedRecently(string note, string version, DateTime utc)
        {
            string[] p = (note ?? "").Split(new char[] { '\n' }, 3);
            DateTime at;
            if (p.Length < 3 || p[2].Length == 0 || !Same(p[0], version) ||
                !DateTime.TryParseExact(p[1], "o", CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out at)) return null;
            TimeSpan ago = utc - at.ToUniversalTime();
            return ago >= TimeSpan.Zero && ago < TimeSpan.FromDays(1) ? p[2] : null;
        }

        // `version`'s failure here kept in the settings, or with `version` null the one kept forgotten.
        public static void KeepFailure(Store store, string version, string why)
        {
            if (version == null && store.Raw(FailedKey) == null) return;
            store.Set(FailedKey, version == null ? null : FailedNote(version, why ?? "", DateTime.UtcNow));
            store.Save();
        }

        // ---------------------------------------------------------------- at a start

        // Set by AtStart when an update could not be put in place before the window (the window says it).
        public static string StartError;

        // Before the window: an update stopped halfway undone (Recover), then an update downloaded at an earlier start,
        // when updates are automatic, put in place and the new launcher started. True when this launcher is to end at
        // once.
        public static bool AtStart(Store store)
        {
            string install = Install();
            string undone = Recover(install);
            if (undone != null) StartError = undone;
            string v = Staged(install);
            if (v == null || !Newer(v, Build.Version) || !store.Flag("auto_update", true) || Cant(install) != null) return false;
            string backupError = AutoSaves.Before(AutoSaves.Keep(store));
            if (backupError != null) { StartError = backupError; return false; }
            string error = Apply(install, out v);
            if (error != null)
            {
                StartError = error;
                LauncherLog.Write("update: " + v + " not put in place at the start: " + error);
                // (dropped as no longer whole: not downloaded again by the check that follows, but said by it)
                if (v != null && Staged(install) == null) KeepFailure(store, v, error);
                return false;
            }
            bool minimized = StartedMinimized();
            LauncherLog.Write("update: " + v + " put in place at the start, starting it" + (minimized ? " (minimized, as this one was)" : ""));
            try { Restart(install, Build.Version, true); return true; }
            catch (Exception e)
            {
                // (the files are the new version's: the next start is the new launcher)
                LauncherLog.Write("update: the new launcher could not be started: " + e.Message);
                return false;
            }
        }

        // ---------------------------------------------------------------- the self-test

        public static int SelfTest(List<string> failures, out int total)
        {
            int passed = 0, count = 0;
            Action<string, bool> check = delegate (string name, bool ok) { count++; if (ok) passed++; else failures.Add("update: " + name); };

            check("0.2.1 is newer than 0.2.0", Newer("0.2.1", "0.2.0") && !Newer("0.2.0", "0.2.1"));
            check("0.10 is newer than 0.9.9", Newer("0.10", "0.9.9"));
            check("1.0 and 1.0.0 are the same", !Newer("1.0", "1.0.0") && !Newer("1.0.0", "1.0"));
            check("what is not a version is never newer", !Newer("0.3.0-rc1", "0.2.0") && !Newer("", "0.1") && !Newer("1.2.3.4", "0.1") && Newer("0.1", "x"));
            check("only ASCII digits make a version", Parse("٣.0") == null && Parse("1٠.0") == null && Same("1.0", "1.0.0") && !Same("1.0", "x"));
            check("this launcher's version is one", Parse(Build.Version) != null);

            // the releases page
            Func<string, bool, bool, bool, bool, Dictionary<string, object>> rel = delegate (string v, bool draft, bool pre, bool zip, bool sig)
            {
                Dictionary<string, object> r = new Dictionary<string, object>();
                r["tag_name"] = v.Contains("-") ? v : TagPrefix + v;
                r["draft"] = draft;
                r["prerelease"] = pre;
                r["html_url"] = Pages + "tag/" + r["tag_name"];
                List<object> assets = new List<object>();
                string name = "LARPSLOP-" + v + ".zip", at = Downloads + r["tag_name"] + "/";
                if (zip) { Dictionary<string, object> a = new Dictionary<string, object>(); a["name"] = name; a["state"] = "uploaded"; a["size"] = 15263259; a["browser_download_url"] = at + name; a["digest"] = "sha256:00"; assets.Add(a); }
                if (sig) { Dictionary<string, object> a = new Dictionary<string, object>(); a["name"] = name + ".sig"; a["state"] = "uploaded"; a["size"] = 513; a["browser_download_url"] = at + name + ".sig"; assets.Add(a); }
                r["assets"] = assets;
                return r;
            };
            List<object> page = new List<object>();
            page.Add(rel("0.3.0", true, false, true, true));     // a draft
            page.Add(rel("0.2.5", false, true, true, true));     // a pre-release
            page.Add(rel("0.2.2", false, false, true, false));   // no .sig
            page.Add(rel("0.2.1", false, false, true, true));
            page.Add(rel("0.2.0", false, false, true, true));
            page.Add(rel("0.1.1", false, false, true, false));
            page.Add(rel("other-9.9.9", false, false, true, true));
            string unsigned;
            Offer o = Pick(Json.Write(page), "0.2.0", out unsigned);
            check("the newest signed release", o != null && o.Version == "0.2.1" && o.Zip == Downloads + "larpslop-0.2.1/LARPSLOP-0.2.1.zip" && o.Size == 15263259 && o.Page == PageOf("0.2.1"));
            check("a newer one without its .sig is said", unsigned == "0.2.2");
            check("none newer than 0.2.2", Pick(Json.Write(page), "0.2.2", out unsigned) == null && unsigned == null);
            // the releases' notes: every listed one's body but a draft's, cut at NotesMost, and none from what is no list
            ((Dictionary<string, object>)page[0])["body"] = "a draft's";
            ((Dictionary<string, object>)page[2])["body"] = "## Fixed\r\n- **one** thing\r\n";
            ((Dictionary<string, object>)page[1])["body"] = new string('x', NotesMost + 50);
            Dictionary<string, string> found = NotesOf(Json.Write(page));
            check("the releases' notes", !found.ContainsKey("0.3.0") && found["0.2.2"] == "## Fixed\n- **one** thing" &&
                  found["0.2.5"].Length == NotesMost + 3 && found["0.2.5"].EndsWith("\n\n…", StringComparison.Ordinal) && NotesOf("<html>").Count == 0);
            Dictionary<string, object> moved = rel("0.2.3", false, false, true, true);
            ((Dictionary<string, object>)((List<object>)moved["assets"])[0])["browser_download_url"] = "https://example.com/LARPSLOP-0.2.3.zip";
            Dictionary<string, object> half = rel("0.2.4", false, false, true, true);
            ((Dictionary<string, object>)((List<object>)half["assets"])[0])["state"] = "open";
            page.Insert(0, moved);
            page.Insert(0, half);
            o = Pick(Json.Write(page), "0.2.0", out unsigned);
            check("a zip elsewhere, or one still uploading, is not taken", o != null && o.Version == "0.2.1" && unsigned == "0.2.4");
            List<Offer> all = Offers(Json.Write(page), "0.1.0", out unsigned);
            check("every signed release newer, the newest first (a bad one passed over for the next)", all.Count == 2 && all[0].Version == "0.2.1" && all[1].Version == "0.2.0");
            Offer listed = new Offer(); listed.Version = "0.2.1"; listed.Digest = "sha256:" + new string('A', 64);
            check("a digest GitHub lists is taken only whole", ListedSha(o) == null && ListedSha(listed) == new string('a', 64));
            check("a refused release is known by its zip and its .sig", RefusalKey(listed, "sig\n") == RefusalKey(listed, "sig") && RefusalKey(listed, "sig") != RefusalKey(listed, "other") &&
                  RefusalKey(listed, "sig") != RefusalKey(o, "sig"));
            bool threw = false;
            try { Pick("{\"message\":\"API rate limit exceeded\"}", "0.2.0", out unsigned); } catch (InvalidDataException) { threw = true; }
            check("an answer that is no list is said", threw);
            threw = false;
            try { Pick("<html>", "0.2.0", out unsigned); } catch (InvalidDataException) { threw = true; }
            check("an answer that is no JSON is said", threw);

            // the signature, with a key made for the test
            using (RSACng k = new RSACng(2048))
            {
                RSAParameters pub = k.ExportParameters(false);
                string[][] keys = { new string[] { Convert.ToBase64String(pub.Modulus), Convert.ToBase64String(pub.Exponent) } };
                string sha = new string('a', 64);
                string sig = Convert.ToBase64String(k.SignData(Encoding.ASCII.GetBytes(Message("0.2.1", sha)), HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1));
                check("a good signature", Signed("0.2.1", sha, sig + "\r\n", keys) && Signed("0.2.1", sha.ToUpperInvariant(), sig, keys));
                check("not for another version", !Signed("0.2.2", sha, sig, keys));
                check("not for another zip", !Signed("0.2.1", new string('b', 64), sig, keys));
                check("not what is no signature", !Signed("0.2.1", sha, "not a signature!", keys) && !Signed("0.2.1", sha, "", keys) && !Signed("0.2.1", sha, null, keys));
                check("not another key's", !Signed("0.2.1", sha, sig));
            }
#if !UPDATETEST
            bool loads = true;
            foreach (string[] key in Keys)
            {
                try { using (RSACng rsa = new RSACng()) { RSAParameters p = new RSAParameters(); p.Modulus = Convert.FromBase64String(key[0]); p.Exponent = Convert.FromBase64String(key[1]); rsa.ImportParameters(p); loads &= rsa.KeySize >= 3072; } }
                catch (Exception) { loads = false; }
            }
            check("the release keys load", loads);
#endif

            // names in a zip
            Func<string, bool> refused = delegate (string name) { try { Inside(name); return false; } catch (Refused) { return true; } };
            check("names inside the folder", Inside("LARPSLOP/larp.exe") == "larp.exe" && Inside("LARPSLOP\\D3D12\\D3D12Core.dll") == "D3D12/D3D12Core.dll" && Inside("LARPSLOP/") == null);
            check("names outside it", refused("larp.exe") && refused("other/larp.exe") && refused("LARPSLOP/../evil.exe") && refused("LARPSLOP/a/../../evil.exe") &&
                                       refused("LARPSLOP/C:/evil.exe") && refused("LARPSLOP//evil.exe") && refused("LARPSLOP/./x") && refused("LARPSLOP/x./y") &&
                                       refused("LARPSLOP/x /y") && refused("LARPSLOP/.larpslop-old/x") && refused("/LARPSLOP/x"));

            // a connection cut while an answer comes in is the network's fault and said so; the disk's stay the disk's
            string said = null;
            try { Receive(new CutOff(), new byte[16]); } catch (WebException w) { said = Say(w); }
            check("a download cut off is said as one", said == "the connection to GitHub was cut off" &&
                  Say(new WebException("the download ended early", WebExceptionStatus.ConnectionClosed)) == said &&
                  Say(new IOException("There is not enough space on the disk.")).StartsWith("the files could not be written", StringComparison.Ordinal));

            // a failure on this PC: that version left for a day (a clock set back: tried again)
            DateTime failedAt = new DateTime(2026, 12, 15, 10, 0, 0, DateTimeKind.Utc);
            string note = FailedNote("0.2.1", "the files could not be written (full)", failedAt);
            check("a failure here is left for a day, that version only", FailedRecently(note, "0.2.1", failedAt.AddHours(23)) == "the files could not be written (full)" &&
                  FailedRecently(note, "0.2.1", failedAt.AddHours(25)) == null && FailedRecently(note, "0.2.2", failedAt.AddHours(1)) == null &&
                  FailedRecently(note, "0.2.1", failedAt.AddHours(-1)) == null && FailedRecently(null, "0.2.1", failedAt) == null && FailedRecently("0.2.1", "0.2.1", failedAt) == null);

            // a folder of LARPSLOP updated, in the temporary folder
            string root = Path.Combine(Path.GetTempPath(), "larpslop-update-test-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            testing = true;
            Func<string, string> shaOf = delegate (string file) { using (SHA256 h = SHA256.Create()) using (FileStream f = File.OpenRead(file)) return Hex(h.ComputeHash(f)); };
            try
            {
                string install = Path.Combine(root, "LARPSLOP");
                Put(install, "larpslop.exe", "old launcher"); Put(install, "larp.exe", "old larp"); Put(install, @"D3D12\D3D12Core.dll", "old core");
                Put(install, @"shader-replace\a.bin", "old a"); Put(install, @"shader-replace\gone.bin", "old only");
                Put(install, @"saves\mine.sav", "mine"); Put(install, "notes.txt", "mine");
                // the new release: this launcher (its version is this one's), and larp's files
                string zip = Path.Combine(root, "new.zip");
                MakeZip(zip, "LARPSLOP/larpslop.exe", null, "LARPSLOP/larp.exe", "new larp", "LARPSLOP/D3D12/D3D12Core.dll", "new core",
                        "LARPSLOP/shader-replace/a.bin", "new a", "LARPSLOP/README.md", "new readme", "LARPSLOP/saves/seed.sav", "seed");
                Unpack(zip, install, Build.Version, shaOf(zip));
                check("unpacked and ready", Staged(install) == Build.Version);
                string why, v;
                using (new FileStream(Path.Combine(install, "larp.exe"), FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
                    why = Apply(install, out v);
                check("not while larp.exe runs", why != null && why.Contains("running") && Get(install, "larp.exe") == "old larp" && Staged(install) == Build.Version);
                // (a file held open without delete sharing: its folder cannot be renamed)
                using (new FileStream(Path.Combine(install, @"shader-replace\a.bin"), FileMode.Open, FileAccess.Read, FileShare.Read))
                    why = Apply(install, out v);
                check("a step that fails puts everything back", why != null && why.Contains("as it was") && Get(install, "larp.exe") == "old larp" &&
                      Get(install, "larpslop.exe") == "old launcher" && Get(install, @"D3D12\D3D12Core.dll") == "old core" && !File.Exists(Path.Combine(install, "README.md")) &&
                      Staged(install) == Build.Version);
                why = Apply(install, out v);
                check("put in place", why == null && v == Build.Version);
                check("the new files there", Get(install, "larp.exe") == "new larp" && Get(install, @"shader-replace\a.bin") == "new a" &&
                      !File.Exists(Path.Combine(install, @"shader-replace\gone.bin")) && Get(install, "README.md") == "new readme" &&
                      FileVersionInfo.GetVersionInfo(Path.Combine(install, "larpslop.exe")).ProductVersion == Build.Version);
                check("the player's own files kept, their saves folder whole", Get(install, @"saves\mine.sav") == "mine" && Get(install, "notes.txt") == "mine" &&
                      !File.Exists(Path.Combine(install, @"saves\seed.sav")));
                check("the old ones kept aside", Get(Path.Combine(install, Backup), "larp.exe") == "old larp" && Get(Path.Combine(install, Backup), "larpslop.exe") == "old launcher");
                check("nothing staged after", Staged(install) == null && !Directory.Exists(Path.Combine(install, Staging)));
                string downloads = Path.Combine(root, "downloads");
                Put(downloads, "LARPSLOP-9.9.9.zip.part", "x");
                Tidy(install, downloads);
                check("tidied", Directory.GetDirectories(install, Backup + "*").Length == 0 && Directory.GetFiles(downloads).Length == 0 && File.Exists(Path.Combine(install, "larp.exe")));

                // an Apply ended halfway (the launcher killed while files moved): kept as it is until the next start,
                // undone then, and put in place again
                string next = Path.Combine(root, "next.zip");
                MakeZip(next, "LARPSLOP/larpslop.exe", null, "LARPSLOP/larp.exe", "next larp", "LARPSLOP/D3D12/D3D12Core.dll", "next core", "LARPSLOP/extra.txt", "next extra");
                Unpack(next, install, Build.Version, shaOf(next));
                string stg = Path.Combine(install, Staging), sf = Path.Combine(stg, "files"), aside = Path.Combine(install, Backup);
                Directory.CreateDirectory(aside);
                File.WriteAllText(Path.Combine(stg, Journal), Backup + "\nD3D12\nextra.txt\nlarp.exe\nlarpslop.exe");
                Directory.Move(Path.Combine(install, "D3D12"), Path.Combine(aside, "D3D12"));
                Directory.Move(Path.Combine(sf, "D3D12"), Path.Combine(install, "D3D12"));
                File.Move(Path.Combine(sf, "extra.txt"), Path.Combine(install, "extra.txt"));
                File.Move(Path.Combine(install, "larp.exe"), Path.Combine(aside, "larp.exe"));         // (ended here: no larp.exe)
                Tidy(install, downloads);
                check("an update stopped halfway is not tidied away", Get(aside, "larp.exe") == "new larp" && File.Exists(Path.Combine(stg, Journal)) && Staged(install) == Build.Version);
                why = Apply(install, out v);
                check("nor put in place over", why != null && why.Contains("halfway") && Get(aside, "larp.exe") == "new larp" && !File.Exists(Path.Combine(install, "larp.exe")));
                check("undone at the next start", Recover(install) == null && Get(install, "larp.exe") == "new larp" && Get(install, @"D3D12\D3D12Core.dll") == "new core" &&
                      !File.Exists(Path.Combine(install, "extra.txt")) && Get(sf, "extra.txt") == "next extra" && Get(sf, "larp.exe") == "next larp" &&
                      Get(sf, @"D3D12\D3D12Core.dll") == "next core" && !File.Exists(Path.Combine(stg, Journal)) && Staged(install) == Build.Version);
                why = Apply(install, out v);
                check("and put in place after", why == null && Get(install, "larp.exe") == "next larp" && Get(install, "extra.txt") == "next extra" &&
                      Get(install, @"D3D12\D3D12Core.dll") == "next core" && !File.Exists(Path.Combine(stg, Journal)));
                Directory.CreateDirectory(stg);
                File.WriteAllText(Path.Combine(stg, Journal), Done);
                check("a journal that says done is let go", Recover(install) == null && !File.Exists(Path.Combine(stg, Journal)) && Get(install, "larp.exe") == "next larp");
                Tidy(install, downloads);
                // zips that are refused, with nothing written outside the staging, and nothing left beside it
                string nx = Path.Combine(install, Staging + Next), bad = Path.Combine(root, "bad.zip");
                Func<string, bool> refusesZip = delegate (string entries)
                {
                    File.Delete(bad);
                    string[] e = entries.Split('|');
                    MakeZip(bad, e);
                    try { Unpack(bad, install, Build.Version, shaOf(bad)); return false; }
                    catch (Refused) { return Staged(install) == null && !Directory.Exists(nx); }
                };
                check("a zip that reaches outside", refusesZip("LARPSLOP/larpslop.exe|*|LARPSLOP/larp.exe|x|LARPSLOP/../evil.txt|x") && !File.Exists(Path.Combine(install, "evil.txt")));
                check("a zip with no larp.exe", refusesZip("LARPSLOP/larpslop.exe|*"));
                check("a zip whose launcher is another version", refusesZip("LARPSLOP/larpslop.exe|old|LARPSLOP/larp.exe|x"));
                check("the folder as it was after them", Get(install, "larp.exe") == "next larp" && !File.Exists(Path.Combine(root, "evil.txt")));

                // the zip unpacked is the one whose signature was checked (hashed again through the handle it is read from)
                threw = false;
                try { Unpack(next, install, Build.Version, new string('0', 64)); } catch (Refused) { threw = true; }
                check("a zip other than the one checked is not unpacked", threw && Staged(install) == null && !Directory.Exists(nx));

                // an update that fails to unpack leaves the one already ready as it was, and nothing half unpacked
                Unpack(next, install, Build.Version, shaOf(next));
                File.Delete(bad);
                MakeZip(bad, "LARPSLOP/larpslop.exe", "*");
                threw = false;
                try { Unpack(bad, install, Build.Version, shaOf(bad)); } catch (Refused) { threw = true; }
                check("an update that fails to unpack leaves the one ready", threw && Staged(install) == Build.Version && Get(sf, "larp.exe") == "next larp" && !Directory.Exists(nx));
                Put(nx, @"files\larp.exe", "half");
                Tidy(install, downloads);
                check("an unpack cut short is tidied", !Directory.Exists(nx));

                // a staging that is no longer whole when it goes in (an antivirus took a file): dropped, the folder as it was
                string third = Path.Combine(root, "third.zip");
                MakeZip(third, "LARPSLOP/larpslop.exe", null, "LARPSLOP/larp.exe", "third larp", "LARPSLOP/D3D12/D3D12Core.dll", "third core", "LARPSLOP/README.md", "third readme");

                // a file of the update ready held (a scanner) while a newer one unpacks: the one ready stays whole, the
                // newer one is said as not unpacked (not failed here), and nothing is left beside them
                Unpack(next, install, Build.Version, shaOf(next));
                threw = false;
                using (new FileStream(Path.Combine(sf, "larp.exe"), FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                    try { Unpack(third, install, Build.Version, shaOf(third)); } catch (EarlierHeld) { threw = true; }
                }
                check("a held file of the update ready keeps it ready", threw && Staged(install) == Build.Version && Get(sf, "larp.exe") == "next larp" &&
                      !Directory.Exists(nx) && !Directory.Exists(stg + Earlier));
                // an Unpack ended between its two renames: the tidy puts the update set aside back (one said newer than
                // this launcher here, so the tidy keeps it)
                File.WriteAllText(Path.Combine(stg, "ready.json"), "{\"version\":\"99.0.0\"}");
                Directory.Move(stg, stg + Earlier);
                Tidy(install, downloads);
                check("an update set aside by an unpack cut short is put back", Staged(install) == "99.0.0" && Get(sf, "larp.exe") == "next larp" && !Directory.Exists(stg + Earlier));
                Unstage(install);
                Func<Action, string> applyAfter = delegate (Action spoil) { Unpack(third, install, Build.Version, shaOf(third)); spoil(); return Apply(install, out v); };
                why = applyAfter(delegate { File.Delete(Path.Combine(sf, "larp.exe")); });
                check("a staging that lost larp.exe is dropped", why != null && why.Contains("larp.exe is missing") && Staged(install) == null && Get(install, "larp.exe") == "next larp");
                why = applyAfter(delegate { File.WriteAllText(Path.Combine(sf, "larpslop.exe"), "x"); });
                check("a staging whose launcher changed is dropped", why != null && why.Contains("larpslop.exe is not") && Staged(install) == null &&
                      Get(install, @"D3D12\D3D12Core.dll") == "next core");
                why = applyAfter(delegate { File.Delete(Path.Combine(sf, @"D3D12\D3D12Core.dll")); });
                check("a staging that lost another file is dropped", why != null && why.Contains("one of its files is missing") && Staged(install) == null &&
                      Get(install, @"D3D12\D3D12Core.dll") == "next core");
                why = applyAfter(delegate { File.WriteAllText(Path.Combine(sf, @"D3D12\D3D12Core.dll"), "changed core"); });
                check("a staging whose file changed is dropped", why != null && why.Contains("files changed") && Staged(install) == null);
                // (a ready.json written by a launcher before this one gives no count: its two files are checked, and it goes in)
                why = applyAfter(delegate
                {
                    Dictionary<string, object> before = new Dictionary<string, object>();
                    before["version"] = Build.Version; before["sha256"] = shaOf(third); before["at"] = "2026-12-14T18:00:00.0000000Z";
                    File.WriteAllText(Path.Combine(stg, "ready.json"), Json.Write(before));
                });
                check("a staging from an older launcher goes in", why == null && Get(install, "larp.exe") == "third larp" && Get(install, "README.md") == "third readme");

                // a journal with nothing in it (a power cut as it was written, or as "done" replaced it): nothing to
                // undo, and it does not stop the next update
                Unpack(next, install, Build.Version, shaOf(next));
                File.WriteAllText(Path.Combine(stg, Journal), "");
                bool emptyLetGo = Recover(install) == null && !File.Exists(Path.Combine(stg, Journal));
                File.WriteAllBytes(Path.Combine(stg, Journal), new byte[16]);
                emptyLetGo &= Recover(install) == null && !File.Exists(Path.Combine(stg, Journal));
                why = Apply(install, out v);
                check("an empty journal is let go", emptyLetGo && why == null && Get(install, "larp.exe") == "next larp" &&
                      !File.Exists(Path.Combine(stg, Journal)) && !File.Exists(Path.Combine(stg, Journal + Next)));

                // an update stopped halfway, then withdrawn: only its ready.json goes, so the undo still finds the new
                // files' place and puts the old ones back
                Tidy(install, downloads);
                Unpack(third, install, Build.Version, shaOf(third));
                Directory.CreateDirectory(aside);
                File.WriteAllText(Path.Combine(stg, Journal), Backup + "\nD3D12");
                Directory.Move(Path.Combine(install, "D3D12"), Path.Combine(aside, "D3D12"));
                Directory.Move(Path.Combine(sf, "D3D12"), Path.Combine(install, "D3D12"));
                Unstage(install);
                check("a withdrawn update stopped halfway keeps its journal", Staged(install) == null && File.Exists(Path.Combine(stg, Journal)) &&
                      Get(install, @"D3D12\D3D12Core.dll") == "third core");
                check("and is undone after", Recover(install) == null && Get(install, @"D3D12\D3D12Core.dll") == "next core" && !File.Exists(Path.Combine(stg, Journal)));
                Tidy(install, downloads);

                // old files the folder no longer has (an undo whose journal went with its staging) are put back before
                // their folder is deleted, by the tidy and by the next update
                Directory.CreateDirectory(aside);
                Directory.Move(Path.Combine(install, "D3D12"), Path.Combine(aside, "D3D12"));
                Put(aside, "larp.exe", "older larp");
                Tidy(install, downloads);
                check("the tidy puts back what the folder lacks", Get(install, @"D3D12\D3D12Core.dll") == "next core" && Get(install, "larp.exe") == "next larp" &&
                      Directory.GetDirectories(install, Backup + "*").Length == 0);
                Directory.CreateDirectory(aside);
                Directory.Move(Path.Combine(install, "D3D12"), Path.Combine(aside, "D3D12"));
                string fresh = FreshBackup(install);
                check("so does the next update", fresh == aside && Directory.GetFileSystemEntries(fresh).Length == 0 && Get(install, @"D3D12\D3D12Core.dll") == "next core");
                Directory.Delete(fresh);

                // files marked read-only (as some unzip tools leave them): renamed all the same, and their old copies deleted
                File.SetAttributes(Path.Combine(install, "larp.exe"), FileAttributes.ReadOnly);
                File.SetAttributes(Path.Combine(install, "README.md"), FileAttributes.ReadOnly);
                Unpack(third, install, Build.Version, shaOf(third));
                why = Apply(install, out v);
                check("a read-only larp.exe does not stop an update", why == null && Get(install, "larp.exe") == "third larp" && Get(install, "README.md") == "third readme");
                Tidy(install, downloads);
                check("nor its old copy the tidy", Directory.GetDirectories(install, Backup + "*").Length == 0);
            }
            catch (Exception e) { count++; failures.Add("update: the folder test threw " + e.GetType().Name + ": " + e.Message); }
            finally
            {
                testing = false;
                try { if (Directory.Exists(root)) Directory.Delete(root, true); }
                catch (Exception) { try { Writable(root); Directory.Delete(root, true); } catch (Exception) { } }
            }

            total = count;
            return passed;
        }

        static void Put(string dir, string rel, string text)
        {
            string p = Path.Combine(dir, rel);
            Directory.CreateDirectory(Path.GetDirectoryName(p));
            File.WriteAllText(p, text);
        }
        static string Get(string dir, string rel) { string p = Path.Combine(dir, rel); return File.Exists(p) ? File.ReadAllText(p) : null; }

        // an answer whose connection is lost at the first read
        sealed class CutOff : MemoryStream
        {
            public override int Read(byte[] buffer, int offset, int count) { throw new IOException("An existing connection was forcibly closed by the remote host."); }
        }

        // a zip of (name, text) pairs; a null or "*" text is this launcher's own bytes
        static void MakeZip(string file, params string[] pairs)
        {
            using (FileStream f = new FileStream(file, FileMode.CreateNew))
            using (ZipArchive a = new ZipArchive(f, ZipArchiveMode.Create))
            {
                a.CreateEntry("LARPSLOP/");
                for (int i = 0; i + 1 < pairs.Length; i += 2)
                {
                    byte[] data = pairs[i + 1] == null || pairs[i + 1] == "*" ? File.ReadAllBytes(Application.ExecutablePath) : Encoding.UTF8.GetBytes(pairs[i + 1]);
                    using (Stream s = a.CreateEntry(pairs[i]).Open()) s.Write(data, 0, data.Length);
                }
            }
        }
    }

    // The updater as the window shows it: on the window's thread only (its work on a thread of its own hands back
    // through `ui`).
    class Updater
    {
        readonly Store store;
        readonly Action<MethodInvoker> ui;
        readonly Action changed;
        public readonly string Install, Cant;                 // Cant: "source" | "renamed" | "readonly" | "selftest" | null
        // idle (not checked yet) | checking | newest | downloading | ready | available (newer, not installed here) | error
        string stage = "idle";
        string version, error, unsigned, updatedFrom;
        string startError;              // why the staged update was not put in place at this start (said while it is ready)
        long got, of;
        DateTime checkedAt;
        bool working, applying;
        MethodInvoker applyAfter;       // "Restart and update" asked while a check ran: done when the check ends
        System.Windows.Forms.Timer every;
        const string RefusedKey = "update_refused";

        public Updater(Store store, Action<MethodInvoker> ui, Action changed, string updatedFrom, bool selftest)
        {
            this.store = store;
            this.ui = ui;
            this.changed = changed;
            this.updatedFrom = updatedFrom;
            Install = Updates.Install();
            Cant = selftest ? "selftest" : Program.PrivateTest ? "private" : Updates.Cant(Install);
            startError = Updates.StartError;
            string staged = Cant == null ? Updates.Staged(Install) : null;
            if (staged != null && Updates.Newer(staged, Build.Version)) { stage = "ready"; version = staged; }
        }

        public bool Auto { get { return !Program.PrivateTest && store.Flag("auto_update", true); } }

        // After the window is up: what an update left tidied, then the first check when updates are automatic; then
        // every 6 hours while the launcher is open. Never in the self-test, nor for a launcher built from the source.
        public void Start()
        {
            if (Cant == "selftest" || Cant == "private") return;
            string install = Install;
            ThreadPool.QueueUserWorkItem(delegate
            {
                if (Cant == null) Updates.Tidy(install, Updates.Folder);
                ui(delegate { if (Auto && Cant != "source") Check(false); });
            });
            every = new System.Windows.Forms.Timer { Interval = 6 * 3600 * 1000 };
            every.Tick += delegate { if (Auto && Cant != "source" && stage != "ready") Check(false); };
            every.Start();
        }

        // Automatic updates turned on: a check, when none has been made.
        public void AutoChanged()
        {
            if (Auto && Cant != "source" && Cant != "selftest" && stage == "idle") Check(false);
        }

        // Ask the releases page; the newest signed release newer than this launcher is downloaded, checked and staged
        // (here; elsewhere only said). Its signature is checked against the zip GitHub lists before the download, and
        // again against the zip downloaded. One that is refused is remembered (settings: "update_refused") and passed
        // over for the next older one, so a bad upload never stands in the way of a good release, nor is downloaded
        // at every start.
        public void Check(bool asked)
        {
            if (working || applying || Cant == "selftest" || Cant == "private") return;
            working = true;
            error = null;
            if (stage != "ready") stage = "checking";
            changed();
            string install = Install, cant = Cant;
            List<string> refusedBefore = new List<string>(store.Text(RefusedKey, "").Split(new char[] { '\n' }, StringSplitOptions.RemoveEmptyEntries));
            string failedBefore = asked ? null : store.Text(Updates.FailedKey, null);     // ("Check now" tries again at once)
            LauncherLog.Write("update: checking the releases" + (asked ? " (asked)" : ""));
            ThreadPool.QueueUserWorkItem(delegate
            {
                Offer o = null;
                string unsignedV = null, fault = null, zip = null, refusal = null, refusedV = null;
                string failedHere = null, held = null;      // (a version that failed on this PC now; why one is left for now)
                List<string> refusedNow = new List<string>();
                try
                {
                    string releases = Updates.Releases();
                    // (the releases' notes kept for Settings' "What's new" and the update's dialog; a failure there is no fault)
                    try { Updates.KeepNotes(Updates.NotesOf(releases)); } catch (Exception e) { LauncherLog.Write("update: the releases' notes not read: " + e.Message); }
                    List<Offer> offers = Updates.Offers(releases, Build.Version, out unsignedV);
                    if (cant != null) o = offers.Count > 0 ? offers[0] : null;       // (only said here, so not checked)
                    else
                    {
                        string staged = Updates.Staged(install);
                        if (staged != null && !offers.Exists(delegate (Offer x) { return Updates.Same(x.Version, staged); }))
                        {
                            // (taken off the releases page since it was downloaded, by its maker: it does not go in)
                            LauncherLog.Write("update: " + staged + " is no longer on the releases page, so it is not put in place");
                            Updates.Unstage(install);
                            staged = null;
                        }
                        int tried = 0;
                        foreach (Offer c in offers)
                        {
                            // (staged already. The staged zip is not compared with the listed one again: a version is
                            // never uploaded twice, and a release is withdrawn by a newer one)
                            if (staged != null && !Updates.Newer(c.Version, staged)) { o = c; break; }
                            // (failed on this PC less than a day ago: left, and said, until then or "Check now")
                            held = Updates.FailedRecently(failedBefore, c.Version, DateTime.UtcNow);
                            if (held != null) { LauncherLog.Write("update: " + c.Version + " failed here at the last try (" + held + "); tried again after a day or from Check now"); break; }
                            if (tried++ == 3) break;
                            string sig = Updates.SigOf(c), key = Updates.RefusalKey(c, sig), listed = Updates.ListedSha(c);
                            if (refusedBefore.Contains(key)) { if (refusedV == null) refusedV = c.Version; continue; }
                            string bad = "LARPSLOP " + c.Version + " on the releases page is not signed with LARPSLOP's key, so it was not installed";
                            if (listed != null && !Updates.Signed(c.Version, listed, sig))
                            {
                                LauncherLog.Write("update: " + bad + " (checked against the zip GitHub lists, nothing downloaded)");
                                refusedNow.Add(key); if (refusal == null) refusal = bad; if (refusedV == null) refusedV = c.Version;
                                continue;
                            }
                            Offer seen = c;
                            ui(delegate { stage = "downloading"; version = seen.Version; got = 0; of = seen.Size; changed(); });
                            zip = Path.Combine(Updates.Folder, "LARPSLOP-" + c.Version + ".zip");
                            string sha;
                            // (the network's faults are WebExceptions, tried again at the next check; the disk's are this PC's)
                            try { sha = Updates.Download(c, zip, delegate (long g, long all) { ui(delegate { got = g; of = all; changed(); }); }); }
                            catch (IOException) { failedHere = c.Version; throw; }
                            catch (UnauthorizedAccessException) { failedHere = c.Version; throw; }
                            // (another file than GitHub lists: the download went wrong, not the release; said, tried again
                            // at the next check)
                            if (listed != null && sha != listed) throw new Refused("the download is not the file the releases page lists");
                            if (!Updates.Signed(c.Version, sha, sig))
                            {
                                LauncherLog.Write("update: " + bad + " (zip " + sha + ")");
                                refusedNow.Add(key); if (refusal == null) refusal = bad; if (refusedV == null) refusedV = c.Version;
                                try { File.Delete(zip); } catch (Exception) { }
                                continue;
                            }
                            failedHere = c.Version;      // (from here a failure is this PC's, or the signed zip's)
                            // (the update ready before held: it stays ready, and this one is not left for a day)
                            try { Updates.Unpack(zip, install, c.Version, sha); }
                            catch (EarlierHeld) { failedHere = null; throw; }
                            failedHere = null;
                            LauncherLog.Write("update: " + c.Version + " downloaded, its signature good (zip " + sha + "), staged");
                            o = c;
                            break;
                        }
                        if (o == null && refusal != null) throw new Refused(refusal);
                    }
                }
                catch (Exception e)
                {
                    fault = Updates.Say(e);
                    LauncherLog.Write("update: " + fault + (e is Refused || e is EarlierHeld ? "" : " (" + e.GetType().Name + ": " + e.Message + ")"));
                }
                if (fault == null && o == null && held != null) fault = held;
                if (zip != null) try { File.Delete(zip); File.Delete(zip + ".part"); } catch (Exception) { }
                ui(delegate
                {
                    working = false;
                    checkedAt = DateTime.UtcNow;
                    unsigned = unsignedV;
                    if (failedHere != null && fault != null) Updates.KeepFailure(store, failedHere, fault);
                    else if (o != null && cant == null && fault == null) Updates.KeepFailure(store, null, null);
                    // (a newer one refused for its signature, now or at an earlier check: said as one not installed)
                    if (fault == null && refusedV != null && (unsigned == null || Updates.Newer(refusedV, unsigned))) unsigned = refusedV;
                    if (refusedNow.Count > 0)
                    {
                        refusedBefore.AddRange(refusedNow);
                        if (refusedBefore.Count > 8) refusedBefore.RemoveRange(0, refusedBefore.Count - 8);
                        store.Set(RefusedKey, string.Join("\n", refusedBefore.ToArray()));
                        store.Save();
                    }
                    string staged = Updates.Staged(install);
                    bool ready = staged != null && Updates.Newer(staged, Build.Version);
                    if (fault != null) { stage = ready ? "ready" : "error"; error = fault; }
                    else if (o == null) stage = ready ? "ready" : "newest";
                    else if (cant != null) { stage = "available"; version = o.Version; }
                    else { stage = "ready"; error = null; }
                    if (stage == "ready") version = staged ?? version;
                    if (stage != "ready") startError = null;
                    if (fault == null) LauncherLog.Write("update: " + (o == null ? "none newer than " + Build.Version : o.Version + " " + stage) + (unsignedV != null ? "; " + unsignedV + " is there without its signature" : ""));
                    MethodInvoker after = applyAfter;
                    applyAfter = null;
                    if (after != null && stage == "ready") Apply(after);
                    else changed();
                });
            });
        }

        // "Restart and update": the staged update put in place now, and the new launcher started; `quit` ends this
        // one. The caller has made sure no game runs. Asked while a check runs: done once it has ended.
        public void Apply(MethodInvoker quit)
        {
            if (stage != "ready" || applying || applyAfter != null) return;
            if (working) { applyAfter = quit; LauncherLog.Write("update: Restart and update asked during a check: after it"); changed(); return; }
            applying = true;
            int keep = AutoSaves.Keep(store);
            error = null;
            startError = null;
            changed();
            string install = Install;
            ThreadPool.QueueUserWorkItem(delegate
            {
                string v = null, fault = AutoSaves.Before(keep), restart = null;
                if (fault == null) fault = Updates.Apply(install, out v);
                if (fault == null)
                {
                    LauncherLog.Write("update: " + v + " put in place, starting it");
                    try { Updates.Restart(install, Build.Version, false); }      // (from the window's own button)
                    catch (Exception e) { restart = e.Message; LauncherLog.Write("update: the new launcher could not be started: " + e.Message); }
                }
                else LauncherLog.Write("update: " + v + " not put in place: " + fault);
                ui(delegate
                {
                    applying = false;
                    if (fault != null)
                    {
                        error = fault;
                        // (the staging dropped as no longer whole: nothing is ready now, and it is not downloaded again
                        // by the checks that come by themselves for a day)
                        if (Updates.Staged(install) == null)
                        {
                            stage = "error";
                            if (v != null) Updates.KeepFailure(store, v, fault);
                        }
                        changed();
                        return;
                    }
                    if (restart != null)
                        MessageBox.Show("LARPSLOP is updated to " + v + ", but its new launcher did not start (" + restart + "). Open LARPSLOP again.", "LARPSLOP",
                                        MessageBoxButtons.OK, MessageBoxIcon.Information);
                    quit();
                });
            });
        }

        public bool Applying { get { return applying || applyAfter != null; } }
        public bool Moving { get { return applying; } }           // (files being moved now: the window does not close)

        // state.update for the page
        public Dictionary<string, object> ToJson()
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["auto"] = Auto;
            d["cant"] = Cant;
            d["stage"] = stage;
            d["checking"] = working && stage != "downloading";
            d["applying"] = applying || applyAfter != null;
            d["version"] = version;
            d["got"] = got;
            d["of"] = of;
            d["checked"] = checkedAt == DateTime.MinValue ? null : checkedAt.ToString("o", CultureInfo.InvariantCulture);
            d["error"] = error ?? (stage == "ready" ? startError : null) ?? "";
            d["unsigned"] = unsigned;
            d["updatedFrom"] = updatedFrom;
            d["notes"] = Updates.NotesFor(version);              // (the version found's, as the releases page has them)
            d["currentNotes"] = Updates.NotesFor(Build.Version); // (this one's: Settings, About, "What's new")
            return d;
        }

        // the page of the version found (its notes), or of this one (just updated); null when there is none
        public string PageToOpen(string what)
        {
            if (what == "release" && version != null) return Updates.PageOf(version);
            if (what == "notes") return Updates.PageOf(Build.Version);
            return null;
        }
    }
}
