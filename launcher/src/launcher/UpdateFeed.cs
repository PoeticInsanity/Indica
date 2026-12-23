// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace Coroq {
internal sealed class UpdatePlace {
    internal Uri Url;
    internal UpdateSource Of;
    internal bool Mirror, Page;
    internal string Name { get { return Page ? "the release's page" : Url.Host; } }
    internal int Hops { get { return Page ? 2 : UpdateHttp.Hops; } }
    internal bool Holds(Uri url) { return Page ? Of.Sends(url) : Mirror ? Of.Serves(url) : Of.SameOrigin(url); }
}

internal sealed class UpdateSource {
    internal const string Default = ProductNames.Repository;
    internal const string Variable = "COROQ_UPDATE_SOURCE", MirrorVariable = "COROQ_UPDATE_MIRROR", AttachedVariable = "COROQ_UPDATE_ATTACHED";
    internal const string SmallPage = "updates";
    static readonly Regex Part = new Regex(@"\A[A-Za-z0-9][A-Za-z0-9._-]{0,99}\z");
    internal readonly Uri Root;
    internal readonly string Owner, Repo, Text;
    internal readonly bool Overridden;
    internal UpdateSource Mirror;
    internal bool Attachments;
    UpdateSource(Uri root,string owner,string repo,bool overridden) {
        Root = root; Owner = owner; Repo = repo; Overridden = overridden;
        Text = root.GetLeftPart(UriPartial.Authority) + "/" + owner + "/" + repo;
    }

    internal static bool TestRun;
    internal static bool ForTests { get { return TestRun || Product.TestHeadless; } }

    internal static UpdateSource Parse(string text,bool overridden) {
        if (String.IsNullOrWhiteSpace(text) || text.Length > 300) return null;
        Uri url;
        if (!Uri.TryCreate(text.Trim(),UriKind.Absolute,out url)) return null;
        bool secure = url.Scheme == Uri.UriSchemeHttps, local = url.Scheme == Uri.UriSchemeHttp && url.IsLoopback;
        if (!(secure || local) || url.UserInfo.Length > 0 || url.Query.Length > 0 || url.Fragment.Length > 0) return null;
        if (url.HostNameType != UriHostNameType.Dns && url.HostNameType != UriHostNameType.IPv4 && url.HostNameType != UriHostNameType.IPv6) return null;
        var parts = url.AbsolutePath.Trim('/').Split('/');
        if (parts.Length != 2 || !parts.All(p => Part.IsMatch(p))) return null;
        return new UpdateSource(new Uri(url.GetLeftPart(UriPartial.Authority) + "/"),parts[0],parts[1],overridden);
    }

    internal static UpdateSource Current {
        get {
            string asked = Environment.GetEnvironmentVariable(Variable);
            bool own = !String.IsNullOrWhiteSpace(asked);
            var source = Reached(own ? Parse(asked,true) : Parse(Default,false));
            if (source == null) return null;
            source.Mirror = MirrorOf(Environment.GetEnvironmentVariable(MirrorVariable),own);
            string attached = Environment.GetEnvironmentVariable(AttachedVariable);
            source.Attachments = own ? attached == "1" : attached != "0";
            return source;
        }
    }
    static UpdateSource Reached(UpdateSource source) { return source == null || (ForTests && !source.Root.IsLoopback) ? null : source; }
    internal static UpdateSource MirrorOf(string asked,bool own) {
        if (String.IsNullOrWhiteSpace(asked)) return own ? null : Reached(Parse(ProductNames.Mirror,false));
        return Reached(Parse(asked,true));
    }

    internal Uri Releases(bool latest) {
        return new Uri(Root,"api/v1/repos/" + Owner + "/" + Repo + (latest ? "/releases/latest" : "/releases?draft=false&limit=20"));
    }
    internal bool SameOrigin(Uri url) {
        return url != null && url.IsAbsoluteUri && url.Scheme == Root.Scheme && String.Equals(url.Host,Root.Host,StringComparison.OrdinalIgnoreCase) &&
            url.Port == Root.Port && url.UserInfo.Length == 0 && url.Fragment.Length == 0;
    }
    internal bool Api(Uri url) {
        return SameOrigin(url) && url.AbsolutePath.StartsWith("/api/v1/repos/" + Owner + "/" + Repo + "/releases",StringComparison.OrdinalIgnoreCase);
    }
    internal const string Branch = "downloads";
    internal Uri Download(string tag,string file) {
        if (Release.Number(tag) == null || !Part.IsMatch(file)) throw new ArgumentException("Unexpected download name");
        return new Uri(Root,Owner + "/" + Repo + "/raw/branch/" + Branch + "/" + tag + "/" + file);
    }
    Uri OnPage(string page,string file) { return new Uri(Root,Owner + "/" + Repo + "/releases/download/" + page + "/" + file); }
    internal static string AttachedName(string tag,string file) {
        string start = UpdateFeed.SmallName(tag.Substring(1),"");
        start = start.Substring(0,start.Length - 4);
        return file.StartsWith(start,StringComparison.Ordinal) ? "launcher-update-" + file.Substring(start.Length,file.Length - start.Length - 4) + "-to-" + tag.Substring(1) + ".zip" : ProductNames.Portable;
    }
    internal UpdatePlace[] Packages(string tag,string file,bool small = false,string[] wrong = null) {
        var places = new List<UpdatePlace> { new UpdatePlace { Of = this, Url = Download(tag,file) }, new UpdatePlace { Of = this, Url = OnPage(tag,file) } };
        if (Mirror != null) places.Insert(0,new UpdatePlace { Of = Mirror, Url = Mirror.OnPage(small ? SmallPage : tag,file), Mirror = true });
        if (Attachments) places.Insert(0,new UpdatePlace { Of = this, Url = OnPage(tag,AttachedName(tag,file)), Mirror = true, Page = true });
        return places.Where(p => !p.Mirror || wrong == null || !wrong.Contains(p.Name)).ToArray();
    }
    internal bool Redirect(Uri url) { return SameOrigin(url); }
    internal bool Serves(Uri url) {
        return SameOrigin(url) || (Root.Host == "github.com" && url != null && url.IsAbsoluteUri && url.Scheme == Uri.UriSchemeHttps && url.IsDefaultPort &&
            url.UserInfo.Length == 0 && url.Fragment.Length == 0 && url.Host.EndsWith(".githubusercontent.com",StringComparison.OrdinalIgnoreCase));
    }
    internal bool Sends(Uri url) {
        return SameOrigin(url) || (url != null && url.IsAbsoluteUri && url.Scheme == Root.Scheme && url.UserInfo.Length == 0 &&
            (Root.IsLoopback ? url.IsLoopback : !url.IsLoopback && url.HostNameType == UriHostNameType.Dns));
    }
}

internal static class UpdateHttp {
    internal const int Hops = 5;
    internal static readonly TimeSpan LongestPause = TimeSpan.FromHours(12);
    internal sealed class Failure : Exception {
        internal readonly string Kind;
        internal readonly int Status;
        internal readonly DateTime Until;
        internal Failure(string kind,int status,string detail,DateTime until = default(DateTime)) : base(detail) { Kind = kind; Status = status; Until = until; }
    }
    sealed class Pause {
        internal string Place;
        internal int Status;
        internal DateTime Since, Until;
    }
    static readonly List<Pause> pauses = new List<Pause>();
    internal sealed class Trip {
        internal bool Resumed;
        internal string From, Aside, Failed;
        internal TimeSpan Wait = BackAfter;
        string other;
        bool again;
        internal string Said {
            get {
                string aside = String.Join(And,new[]{ other,Aside ?? Failed }.Where(x => x != null));
                return aside.Length == 0 ? "" : "; " + aside + (aside.Contains(And) ? " were" : " was") + " left aside";
            }
        }
        internal bool Again(string file) {
            if (From != null && (again || !Resumed)) { File.AppendAllText(file + WrongMark,From + "\n"); other = (other == null ? "" : other + And) + From + " (another file)"; }
            else if (Resumed && !again) again = true;
            else return false;
            File.Delete(file);
            return true;
        }
    }
    internal sealed class Reply {
        internal int Status;
        internal byte[] Body;
        internal string Tag, Modified;
    }

    static HttpWebRequest Open(Uri url,int timeout,int stall) {
        if (url.Scheme != Uri.UriSchemeHttps && !(url.Scheme == Uri.UriSchemeHttp && url.IsLoopback)) throw new Failure("place",0,url.Scheme);
        var now = DateTime.UtcNow;
        Pause asked;
        lock (pauses) asked = pauses.FirstOrDefault(p => p.Place == url.Authority && p.Since <= now && now < p.Until);
        if (asked != null) throw Refusal(asked.Status,asked.Until);
        var request = WebRequest.Create(url) as HttpWebRequest;
        if (request == null) throw new Failure("network",0,"not an HTTP request");
        request.Method = "GET";
        request.AllowAutoRedirect = false;
        request.Timeout = timeout;
        request.ReadWriteTimeout = stall;
        request.UserAgent = ProductNames.Product + "/" + Product.Version;
        request.Credentials = null;
        request.UseDefaultCredentials = false;
        request.PreAuthenticate = false;
        request.CookieContainer = null;
        request.AutomaticDecompression = DecompressionMethods.None;
        request.CachePolicy = new System.Net.Cache.RequestCachePolicy(System.Net.Cache.RequestCacheLevel.NoCacheNoStore);
        return request;
    }
    static Failure Refusal(int code,DateTime until) {
        return new Failure("status",code,"HTTP " + code.ToString(CultureInfo.InvariantCulture) + (until == default(DateTime) ? "" : ", not to be asked before " + until.ToString("u",CultureInfo.InvariantCulture)),until);
    }
    static Failure Refusal(HttpWebResponse response) {
        int code = (int)response.StatusCode;
        var now = DateTime.UtcNow;
        var asked = code == 429 || code >= 500 ? PauseOf(response.Headers[HttpResponseHeader.RetryAfter],response.Headers[HttpResponseHeader.Date]) : TimeSpan.Zero;
        if (asked <= TimeSpan.Zero) return Refusal(code,default(DateTime));
        string place = response.ResponseUri.Authority;
        lock (pauses) {
            pauses.RemoveAll(p => p.Place == place || p.Until <= now);
            pauses.Add(new Pause { Place = place, Status = code, Since = now, Until = now + asked });
        }
        return Refusal(code,now + asked);
    }
    static bool Dated(string text,out DateTime at) {
        return DateTime.TryParseExact(text,"r",CultureInfo.InvariantCulture,DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out at);
    }
    internal static TimeSpan PauseOf(string retryAfter,string date) {
        long seconds;
        if (!Int64.TryParse(retryAfter,NumberStyles.None,CultureInfo.InvariantCulture,out seconds)) {
            DateTime until, now;
            if (!Dated(retryAfter,out until)) return TimeSpan.Zero;
            seconds = (long)(until - (Dated(date,out now) ? now : DateTime.UtcNow)).TotalSeconds;
        }
        return TimeSpan.FromSeconds(Math.Max(0,Math.Min(seconds,(long)LongestPause.TotalSeconds)));
    }
    static HttpWebResponse Send(HttpWebRequest request) {
        try { return (HttpWebResponse)request.GetResponse(); }
        catch (WebException e) {
            var response = e.Response as HttpWebResponse;
            if (response != null) return response;
            throw new Failure(e.Status == WebExceptionStatus.Timeout ? "timeout" : "network",0,e.Status.ToString());
        }
        catch (InvalidOperationException e) { throw new Failure("network",0,e.GetType().Name); }
        catch (NotSupportedException e) { throw new Failure("network",0,e.GetType().Name); }
        catch (IOException e) { throw new Failure("network",0,e.GetType().Name); }
    }
    static HttpWebResponse Follow(UpdatePlace place,int timeout,int stall,Action<HttpWebRequest> setup) { return Follow(place.Url,place.Holds,place.Holds,timeout,stall,setup,place.Hops); }
    static HttpWebResponse Follow(Uri url,Func<Uri,bool> allowed,Func<Uri,bool> redirect,int timeout,int stall,Action<HttpWebRequest> setup,int most = Hops) {
        for (int hop = 0; ; hop++) {
            if (!(hop == 0 ? allowed(url) : redirect(url) && allowed(url))) throw new Failure("place",0,url.GetLeftPart(UriPartial.Authority));
            var request = Open(url,timeout,stall);
            if (setup != null) setup(request);
            var response = Send(request);
            int code = (int)response.StatusCode;
            if (code != 301 && code != 302 && code != 303 && code != 307 && code != 308) return response;
            string location = response.Headers[HttpResponseHeader.Location];
            response.Close();
            Uri next;
            if (hop >= most || location == null || !Uri.TryCreate(url,location,out next)) throw new Failure("redirect",code,"redirect");
            if (SignIn(url,next)) throw new Failure("login",code,"sign-in page");
            url = next;
        }
    }
    static bool SignIn(Uri from,Uri to) {
        return to.Scheme == from.Scheme && to.Port == from.Port && String.Equals(to.Host,from.Host,StringComparison.OrdinalIgnoreCase) &&
            to.AbsolutePath.EndsWith("/user/login",StringComparison.OrdinalIgnoreCase);
    }
    static int Chunk(Stream input,byte[] buffer) {
        try { return input.Read(buffer,0,buffer.Length); }
        catch (IOException e) { throw new Failure("network",0,e.GetType().Name); }
        catch (WebException e) { throw new Failure("network",0,e.Status.ToString()); }
        catch (ObjectDisposedException e) { throw new Failure("network",0,e.GetType().Name); }
    }

    internal static Reply Get(Uri url,int limit,string tag,string modified,Func<Uri,bool> allowed,Func<Uri,bool> redirect) {
        using (var response = Follow(url,allowed,redirect,15000,15000,request => {
            request.Accept = "application/json";
            if (!String.IsNullOrEmpty(tag)) request.Headers[HttpRequestHeader.IfNoneMatch] = tag;
            DateTime since;
            if (!String.IsNullOrEmpty(modified) && DateTime.TryParse(modified,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out since))
                request.IfModifiedSince = since;
        })) {
            int code = (int)response.StatusCode;
            var reply = new Reply { Status = code, Tag = response.Headers[HttpResponseHeader.ETag], Modified = response.Headers[HttpResponseHeader.LastModified] };
            if (code == 304) return reply;
            if (code != 200) throw Refusal(response);
            if (response.ContentLength > limit) throw new Failure("size",code,response.ContentLength.ToString(CultureInfo.InvariantCulture) + " bytes");
            using (var input = response.GetResponseStream())
            using (var memory = new MemoryStream()) {
                var buffer = new byte[16384];
                for (int n; (n = Chunk(input,buffer)) > 0; ) {
                    if (memory.Length + n > limit) throw new Failure("size",code,"over " + limit.ToString(CultureInfo.InvariantCulture) + " bytes");
                    memory.Write(buffer,0,n);
                }
                reply.Body = memory.ToArray();
            }
            return reply;
        }
    }

    static bool Range(string header,out long start,out long total) {
        start = total = -1;
        var m = header == null ? null : Regex.Match(header,@"\Abytes ([0-9]{1,19})-([0-9]{1,19})/([0-9]{1,19}|\*)\z");
        if (m == null || !m.Success || !Int64.TryParse(m.Groups[1].Value,NumberStyles.None,CultureInfo.InvariantCulture,out start)) return false;
        if (m.Groups[3].Value != "*" && !Int64.TryParse(m.Groups[3].Value,NumberStyles.None,CultureInfo.InvariantCulture,out total)) return false;
        return true;
    }

    static bool Absent(Failure e) { return e.Kind == "status" && e.Status == 404; }

    internal static long Size(UpdatePlace[] places) {
        for (int k = 0; ; k++) {
            try { return Size(places[k]); }
            catch (Failure e) { if (k + 1 == places.Length || !(places[k].Mirror || Absent(e))) throw; }
        }
    }
    static long Size(UpdatePlace place) {
        HttpWebRequest sent = null;
        using (var response = Follow(place,15000,15000,request => { sent = request; request.AddRange(0); })) {
            int code = (int)response.StatusCode;
            long start, total = response.ContentLength;
            if (code == 206) Range(response.Headers[HttpResponseHeader.ContentRange],out start,out total);
            var refusal = code == 200 || code == 206 ? null : Refusal(response);
            sent.Abort();
            if (refusal != null) throw refusal;
            return total;
        }
    }

    internal const long Step = 1 << 20;
    internal static TimeSpan[] Rests = { TimeSpan.FromSeconds(5),TimeSpan.FromSeconds(15),TimeSpan.FromSeconds(45) };
    internal static TimeSpan BackAfter = TimeSpan.FromMinutes(2), SlowAfter = TimeSpan.FromSeconds(30);
    internal static bool Passing(Failure e) {
        return e.Kind == "network" || e.Kind == "timeout" || e.Kind == "short" || (e.Kind == "status" && e.Status >= 500);
    }
    static long Held(string part) { return File.Exists(part) ? new FileInfo(part).Length : 0; }
    static void Rest(TimeSpan time,Func<bool> stop) {
        for (var watch = Stopwatch.StartNew(); watch.Elapsed < time; Thread.Sleep(50))
            if (stop != null && stop()) throw new Failure("stopped",0,"stopped");
    }

    const string WrongMark = ".wrong", And = " and ";
    internal static string[] Wrong(string file) { return File.Exists(file + WrongMark) ? File.ReadAllLines(file + WrongMark) : new string[0]; }
    static void FirstOf(UpdatePlace[] places,string part,Trip trip,Action<UpdatePlace> ask) {
        string failed = null;
        for (int k = 0; ; k++) {
            var place = places[k];
            if (place.Mirror && trip.Aside != null) continue;
            long had = Held(part);
            try { ask(place); trip.Aside = failed ?? trip.Aside; trip.Failed = null; return; }
            catch (Failure e) {
                long got = Held(part) - had;
                if (place.Mirror) {
                    if (e.Kind == "stopped" || (Passing(e) && got >= Step)) throw;
                    failed = (failed == null ? "" : failed + And) + place.Name + " (" + (e.Kind == "status" ? "" : e.Kind + ", ") + e.Message + ")";
                    continue;
                }
                trip.Failed = failed;
                if (got > 0) trip.Aside = failed ?? trip.Aside;
                if (k + 1 == places.Length || !Absent(e)) throw;
            }
        }
    }
    internal static void Download(UpdatePlace[] places,string file,long most,Trip trip,Action<long,long> progress,Func<bool> stop,Action<long> room = null) {
        string part = file + ".part";
        Files.NoLinks(part);
        if (Held(part) >= most) File.Delete(part);
        long begun = Held(part), step = begun;
        trip.From = trip.Aside = trip.Failed = null;
        var mirrors = places.Where(p => p.Mirror).ToArray();
        Func<long,bool> back = size => mirrors.Any(p => { try { return Size(p) == size; } catch (Failure) { return false; } });
        for (int missed = 0; ; missed++) {
            trip.Resumed = false;
            try { FirstOf(places,part,trip,place => Bring(place,file,part,most,trip,progress,stop,room,mirrors.Length == 0 || place.Mirror ? null : back)); return; }
            catch (Failure e) {
                long have = Held(part);
                if (e.Kind == "back") { trip.Aside = trip.Failed = null; step = have; missed = -1; continue; }
                if (have <= begun || !Passing(e) || UpdateFeed.CauseOf(e) == UpdateFeed.Crowded) throw;
                if (have - step >= Step) { step = have; missed = 0; }
                if (missed >= Rests.Length) throw;
            }
            Rest(Rests[missed],stop);
        }
    }
    static void Bring(UpdatePlace place,string file,string part,long most,Trip trip,Action<long,long> progress,Func<bool> stop,Action<long> room,Func<long,bool> back) {
        long have = Held(part);
        for (int attempt = 0; ; attempt++) {
            long from = have, total;
            using (var response = Follow(place,place.Mirror ? 15000 : 30000,place.Mirror ? 30000 : 60000,request => { if (from > 0) request.AddRange(from); })) {
                int code = (int)response.StatusCode;
                if (code == 416 && from > 0 && attempt == 0 && !place.Mirror) { File.Delete(part); have = 0; continue; }
                bool partial = code == 206 && from > 0;
                if (code != 200 && !partial) throw Refusal(response);
                if (place.Mirror && from > 0 && !partial) throw new Failure("network",code,"range");
                if (partial) {
                    long start;
                    if (!Range(response.Headers[HttpResponseHeader.ContentRange],out start,out total) || start != from || (total >= 0 && total <= from))
                        throw new Failure("network",code,"range");
                    trip.Resumed = true;
                } else {
                    from = 0;
                    total = response.ContentLength;
                }
                if (total > most) throw new Failure("size",code,total.ToString(CultureInfo.InvariantCulture) + " bytes");
                if (response.ContentLength > most - from) throw new Failure("size",code,(from + response.ContentLength).ToString(CultureInfo.InvariantCulture) + " bytes");
                if (room != null) room(Math.Max(0,total - from));
                using (var input = response.GetResponseStream())
                using (var output = new FileStream(part,partial ? FileMode.Append : FileMode.Create,FileAccess.Write,FileShare.None)) {
                    var buffer = new byte[65536];
                    long written = 0, seen = 0;
                    var since = Stopwatch.StartNew();
                    for (int n; (n = Chunk(input,buffer)) > 0; ) {
                        if (stop != null && stop()) throw new Failure("stopped",code,"stopped");
                        if (from + written + n > most) throw new Failure("size",code,"over " + most.ToString(CultureInfo.InvariantCulture) + " bytes");
                        output.Write(buffer,0,n);
                        if (place.Mirror) trip.From = place.Name;
                        written += n;
                        if (progress != null) progress(from + written,total);
                        if (total - from - written < Step || since.Elapsed < (place.Mirror ? SlowAfter : trip.Wait)) continue;
                        if (place.Mirror && written - seen < Step) throw new Failure("slow",code,((written - seen) >> 10).ToString(CultureInfo.InvariantCulture) + " KB in " + since.Elapsed.TotalSeconds.ToString("0",CultureInfo.InvariantCulture) + " s");
                        if (back != null) {
                            trip.Wait += trip.Wait;
                            if (back(total)) throw new Failure("back",code,"back");
                        }
                        seen = written;
                        since.Restart();
                    }
                }
                have = Held(part);
                if (total >= 0 && have != total) throw new Failure("short",code,have.ToString(CultureInfo.InvariantCulture) + " of " + total.ToString(CultureInfo.InvariantCulture) + " bytes");
                if (have == 0) throw new Failure("short",code,"empty");
            }
            break;
        }
        if (File.Exists(file)) File.Delete(file);
        File.Move(part,file);
    }
}

internal sealed class FeedRelease {
    internal string Tag;
    internal bool Pre, Draft;
    static readonly Regex Shape = new Regex(@"\Av[0-9]+\.[0-9]+\.[0-9]+(-[a-z]+\.[0-9]+)?\z");
    internal ReleaseNumber Number { get { return Tag != null && Shape.IsMatch(Tag) ? Release.Number(Tag) : null; } }
    internal string Version { get { var n = Number; return n == null ? null : n.ToString(); } }
    internal string Channel {
        get {
            var n = Number;
            if (n == null || n.ToString() != Tag.Substring(1)) return null;
            if (!Pre) return n.Pre == null ? "stable" : null;
            return n.Pre != null ? "testers" : "beta";
        }
    }

    internal const int MostReleases = 50;
    static string Word(IDictionary<string,object> d,string key) { object v; return d.TryGetValue(key,out v) ? v as string : null; }
    static bool Flag(IDictionary<string,object> d,string key) { object v; return d.TryGetValue(key,out v) && v is bool && (bool)v; }
    internal static List<FeedRelease> Parse(byte[] body) {
        var text = new UTF8Encoding(false,true).GetString(body);
        object doc = Files.Json.DeserializeObject(text);
        var items = doc is IDictionary<string,object> ? new List<object> { doc } : doc is IList ? ((IList)doc).Cast<object>().ToList() : null;
        if (items == null) throw new InvalidOperationException("not a release");
        var found = new List<FeedRelease>();
        foreach (var item in items.Take(MostReleases)) {
            var d = item as IDictionary<string,object>;
            if (d == null) continue;
            var release = new FeedRelease { Tag = Word(d,"tag_name"), Pre = Flag(d,"prerelease"), Draft = Flag(d,"draft") };
            if (release.Tag == null) continue;
            found.Add(release);
        }
        return found;
    }
}

internal sealed class FeedState {
    public int format { get; set; }
    public string source { get; set; }
    public string channel { get; set; }
    public string launcher { get; set; }
    public string etag { get; set; }
    public string modified { get; set; }
    public string outcome { get; set; }
    public string when { get; set; }
    public string tag { get; set; }
    public string sha { get; set; }
    public string problem { get; set; }
    internal const string FileName = "feed.json";
    internal static string PathIn(UpdateStore store) { return Path.Combine(store.Root,FileName); }
    internal static FeedState Load(UpdateStore store) {
        try {
            string text = Files.ReadOptional(PathIn(store),65536);
            var s = text == null ? null : Files.Json.Deserialize<FeedState>(text);
            return s != null && s.format == 1 ? s : null;
        } catch (Exception e) {
            if (Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException || e is InvalidDataException) return null;
            throw;
        }
    }
    internal void Save(UpdateStore store) {
        try { Files.WriteAtomic(PathIn(store),Files.Json.Serialize(this)); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
}

internal sealed class FeedResult {
    internal string Outcome, Version, Line, NotesLine, Cause;
    internal Exception Error;
    internal string Whole;
    internal long Have;
    internal bool Fresh, Notes;
    internal DateTime When, Until;
}

internal static class UpdateFeed {
    internal const string Switch = "COROQ_LAUNCHER_UPDATES", SmallSwitch = "COROQ_SMALL_UPDATES", SumsName = "SHA256SUMS.txt";
    internal const string Off = "off", Unreachable = "unreachable", Current = "current", Staged = "staged", Refused = "refused", Unwritable = "unwritable",
        Skipped = "skipped", Absent = "absent", Busy = "busy", Available = "available", Stopped = "stopped";
    internal const string Offline = "offline", Slow = "slow", Insecure = "insecure", Login = "login", Hidden = "hidden", Crowded = "crowded", Server = "server", Answer = "answer", Undone = "undone", Left = "left", Held = "updateHeld";
    internal static readonly string[] Causes = { Offline,Slow,Insecure,Login,Hidden,Crowded,Server,Answer };
    const string HeldMark = ".held";
    internal const int ApiLimit = 1 << 20, SumsLimit = 64 * 1024;
    internal const long MostPackage = 4L << 30;
    internal static readonly TimeSpan Every = TimeSpan.FromMinutes(10), Refocus = TimeSpan.FromMinutes(1), MissesApart = TimeSpan.FromMinutes(5);
    internal const int MostMisses = 6;
    internal static bool Enabled { get { return Product.Enabled(Switch); } }
    internal static string PackageName(string version) { return "Coroq-" + version + "-update.zip"; }
    internal static string SmallName(string version,string from) { return "Coroq-" + version + "-from-" + from + ".zip"; }
    static int running;

    internal static string ChannelFor(string version,bool preview) {
        string word = Shell.ChannelOf(version);
        return word == "stable" && preview ? "beta" : word;
    }
    internal static string ChannelFor(string version,Preferences prefs) {
        return prefs.updateChannel ?? ChannelFor(version,Preferences.PreviewChannel(prefs.channel));
    }
    internal static bool Accepts(string channel,string release) {
        if (release == null) return false;
        if (channel == "testers") return true;
        if (channel == "beta") return release != "testers";
        return release == "stable";
    }

    internal sealed class Options {
        internal UpdateSource Source;
        internal UpdateStore Store;
        internal string Current, Channel, Home;
        internal bool Manual, Preview;
        internal long Most = MostPackage;
        internal Action<string,long,long> Progress;
        internal Func<bool> Stop;
        internal Func<string,bool,bool> Fetch;
        internal Action<string> Downloaded;
    }
    sealed class Package {
        internal string Name, Sha, Zip;
        internal Dictionary<string,string> Sums;
        internal bool Small { get { return Sums != null; } }
    }

    static FeedResult Done(FeedResult r,string outcome,string version,string line,Exception error = null) {
        r.Outcome = outcome; r.Version = version; r.Line = line; r.Error = error;
        return r;
    }
    static FeedResult Failed(FeedResult r,UpdateHttp.Failure e,string version,string line) {
        r.Cause = CauseOf(e); r.Until = e.Until;
        return Done(r,Unreachable,version,line);
    }
    static string Why(UpdateHttp.Failure e) { return e.Kind == "status" ? e.Message : e.Kind + ", " + e.Message; }
    internal static string CauseOf(UpdateHttp.Failure e) {
        switch (e.Kind) {
            case "login": return Login;
            case "timeout": return Slow;
            case "network": return e.Message == "TrustFailure" || e.Message == "SecureChannelFailure" ? Insecure : Offline;
            case "short": return Offline;
            case "status":
                if (e.Status == 401 || e.Status == 403) return Login;
                if (e.Status == 404) return Hidden;
                if (e.Status == 407) return Offline;
                if (e.Status == 429 || e.Status == 503 || e.Until != default(DateTime)) return Crowded;
                return e.Status >= 500 ? Server : Answer;
            default: return Answer;
        }
    }
    static long Begun(string zip) {
        try { var part = new FileInfo(zip + ".part"); return part.Exists ? part.Length : 0; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return 0; }
    }

    internal static FeedResult Check(Options o) {
        var result = new FeedResult { When = DateTime.UtcNow };
        if (!Enabled || o.Source == null || o.Store == null || ReleaseNumber.Parse(o.Current) == null) return Done(result,Off,null,"off");
        if (Interlocked.CompareExchange(ref running,1,0) != 0) return Done(result,Busy,null,"a check is already running");
        try { return Run(o,result); }
        catch (Problem e) {
            if (e.Message == "updatesUnavailable") return Done(result,Off,null,"off (" + e.Message + ")");
            return Done(result,Refused,result.Version,"refused: " + e.Message + (e.Args.Length > 0 ? " (" + String.Join(", ",e.Args) + ")" : ""),e);
        }
        catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException || e is InvalidDataException)) throw;
            return Done(result,Refused,result.Version,"could not be prepared (" + e.GetType().Name + ": " + Files.Reason(e) + ")",new Problem(e is InvalidDataException ? "updatePackage" : Held));
        }
        finally { Interlocked.Exchange(ref running,0); }
    }

    static FeedResult Run(Options o,FeedResult result) {
        var current = ReleaseNumber.Parse(o.Current);
        var state = FeedState.Load(o.Store);
        bool same = !o.Manual && state != null && state.source == o.Source.Text && state.channel == o.Channel && state.launcher == o.Current && state.outcome == Current;
        UpdateHttp.Reply reply;
        try { reply = UpdateHttp.Get(o.Source.Releases(o.Channel == "stable"),ApiLimit,same ? state.etag : null,same ? state.modified : null,o.Source.Api,o.Source.Redirect); }
        catch (UpdateHttp.Failure e) { return Failed(result,e,null,"no update reachable at " + o.Source.Text + " (" + Why(e) + ")"); }
        if (reply.Status == 304) return Done(result,Current,null,"up to date (" + o.Current + ", " + o.Channel + ", not modified)");
        List<FeedRelease> releases;
        try { releases = FeedRelease.Parse(reply.Body); }
        catch (Exception e) {
            if (!(e is ArgumentException || e is InvalidOperationException || e is DecoderFallbackException)) throw;
            result.Cause = Answer;
            return Done(result,Unreachable,null,"the answer of " + o.Source.Text + " is not a release list");
        }
        var best = releases.Where(r => !r.Draft && Accepts(o.Channel,r.Channel) && r.Number > current).OrderByDescending(r => r.Number).FirstOrDefault();
        if (best == null) {
            Remember(o,reply,Current);
            return Done(result,Current,null,"up to date (" + o.Current + ", " + o.Channel + ")");
        }
        string version = best.Version, tag = "v" + version;
        result.Version = version;
        Notes(o,result,tag,version);
        var known = o.Store.Load();
        if (known != null && known.tag == tag && known.state == "staged" && known.from == o.Current && o.Store.Ready(tag) != null) return Done(result,Staged,version,"Coroq " + version + " is downloaded and checked");
        if (known != null && (known.state == "applying" || known.state == "applied")) return Done(result,Skipped,version,"an update is being applied");
        string aside = known != null && known.tag == tag && known.reason != "damaged" && (known.state == "rolledback" || known.state == "reported") ? Undone :
            KeptVersion.Left(o.Store,o.Current) == version ? Left : null;
        if (VersionSwitch.Underway(o.Store)) return Done(result,Skipped,version,"a switch to a kept version is under way");
        try { o.Store.Replaceable(); }
        catch (Problem e) { return Done(result,Unwritable,version,"Coroq " + version + " is out, but the installation folder cannot be updated (" + String.Join(", ",e.Args) + ")",e); }

        string downloads = Path.Combine(o.Store.Folder(tag),"download"), small = Path.Combine(downloads,SmallName(version,o.Current));
        var full = new Package { Name = PackageName(version), Zip = Path.Combine(downloads,PackageName(version)) };
        byte[] sums;
        try { sums = UpdateHttp.Get(o.Source.Download(tag,SumsName),SumsLimit,null,null,o.Source.SameOrigin,o.Source.Redirect).Body; }
        catch (UpdateHttp.Failure e) {
            if (e.Kind == "status" && e.Status == 404)
                return Done(result,Absent,version,"Coroq " + version + " is released without " + tag + "/" + SumsName + " on the " + UpdateSource.Branch + " branch");
            if (e.Kind == "size" || e.Kind == "place" || e.Kind == "redirect")
                return Done(result,Refused,version,SumsName + " of Coroq " + version + " was refused (" + Why(e) + ")",new Problem("updateUntrusted"));
            return Failed(result,e,version,SumsName + " of Coroq " + version + " is not reachable (" + Why(e) + ")");
        }
        full.Sha = Sums.Find(sums,full.Name);
        if (full.Sha == null) return Done(result,Refused,version,SumsName + " of Coroq " + version + " gives no single SHA-256 for " + full.Name,new Problem("updateUntrusted"));
        if (!o.Manual && Known(o,state,tag,full.Sha))
            return Done(result,Refused,version,"the package of Coroq " + version + " was refused before (" + state.when + "); the same one is downloaded again only from Check now",
                new Problem(state.problem == "updateUntrusted" || state.problem == Held ? state.problem : "updatePackage"));

        if (!UpdateStore.Enabled) throw new Problem("updatesUnavailable");
        if (!(o.Fetch == null ? o.Manual || aside == null : o.Fetch(version,aside != null))) {
            result.Have = Math.Max(Begun(small),Begun(full.Zip)); result.Cause = aside;
            return Done(result,Available,version,"Coroq " + version + (aside == Undone ? " was undone after it started" : aside == Left ? " was left for " + o.Current : " is out") +
                "; its download waits for the player");
        }
        o.Store.Begin(tag);
        Files.NoLinks(downloads);
        Directory.CreateDirectory(downloads);
        Package changed;
        try { changed = Changed(o,result,state,sums,tag,version,small); }
        catch (UpdateHttp.Failure e) {
            result.Have = Begun(small);
            return Failed(result,e,version,UpdateManifest.FileList + " of Coroq " + version + " is not reachable (" + Why(e) + "); the next check asks again");
        }
        FeedResult taken = null;
        if (changed != null) {
            try { taken = Take(o,result,best,changed); }
            catch (Exception e) {
                if (e is Problem || !Diagnostics.Unavailable(e)) throw;
                Full(result,"not prepared, " + e.GetType().Name + ": " + Files.Reason(e));
            }
        }
        if (taken == null) {
            Drop(small);
            taken = Take(o,result,best,full);
            if (result.Whole != null) result.Line += "; " + Path.GetFileName(small) + " was left aside (" + result.Whole + ")";
        }
        return taken;
    }

    static bool Known(Options o,FeedState state,string tag,string sha) {
        return state != null && state.outcome == Refused && state.source == o.Source.Text && state.launcher == o.Current && state.tag == tag && state.sha == sha;
    }
    static bool Later(string zip,UpdateHttp.Failure e,bool moved) {
        if (CauseOf(e) == Crowded) return true;
        if (!UpdateHttp.Passing(e)) return false;
        string mark = zip + ".missed";
        if (moved) { Drop(mark); return true; }
        try {
            var last = new FileInfo(mark);
            long missed = last.Exists ? last.Length : 0;
            if (missed > 0 && (DateTime.UtcNow - last.LastWriteTimeUtc).Duration() < MissesApart) return true;
            if (missed + 1 >= MostMisses) return false;
            File.WriteAllBytes(mark,new byte[missed + 1]);
            return true;
        } catch (Exception kept) { if (!Diagnostics.Unavailable(kept)) throw; return false; }
    }
    static bool HeldBefore(string zip) {
        string mark = zip + HeldMark;
        if (File.Exists(mark)) return true;
        try { File.WriteAllBytes(mark,new byte[0]); return false; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return true; }
    }
    static void CountHeld(Options o,string tag,Package package,Exception e) {
        if (!package.Small && !(e is Problem) && Diagnostics.Unavailable(e) && !Files.DiskFull(e) && HeldBefore(package.Zip)) Refuse(o,tag,package.Sha,Held);
    }
    static Package Changed(Options o,FeedResult result,FeedState state,byte[] sums,string tag,string version,string zip) {
        string name = Path.GetFileName(zip), sha = Sums.Find(sums,name), listed = Sums.Find(sums,UpdateManifest.FileList);
        if (sha == null || listed == null || !Product.Enabled(SmallSwitch)) return null;
        if (Known(o,state,tag,sha)) { result.Whole = "refused before"; return null; }
        PackageList list;
        try {
            var body = UpdateHttp.Get(o.Source.Download(tag,UpdateManifest.FileList),PackageList.MaxText,null,null,o.Source.SameOrigin,o.Source.Redirect).Body ?? new byte[0];
            list = Files.Hash(new MemoryStream(body)) == listed ? PackageList.Parse(body) : null;
        } catch (UpdateHttp.Failure e) {
            if (Later(zip,e,false)) throw;
            result.Whole = UpdateManifest.FileList + " was not read, " + Why(e);
            return null;
        }
        if (list == null || !list.Complete) { result.Whole = UpdateManifest.FileList + " is not the one of the release"; return null; }
        return new Package { Name = name, Sha = sha, Zip = zip, Sums = list.Names.ToDictionary(n => n,n => n == UpdateManifest.FileList ? listed : list.Sum(n),Files.Names) };
    }
    static string Lacking(Options o,Package package) {
        var mine = PackageList.In(o.Store.Install);
        if (mine == null || !mine.Complete) return UpdateManifest.FileList;
        foreach (var file in package.Sums.Where(f => mine.Sum(f.Key) == f.Value)) {
            if (o.Stop != null && o.Stop()) throw new UpdateHttp.Failure("stopped",0,"stopped");
            try { if (Updater.HashFile(Path.Combine(o.Store.Install,UpdateManifest.Local(file.Key))) != file.Value) return file.Key; }
            catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return file.Key; }
        }
        return null;
    }
    static FeedResult Full(FeedResult result,string why) { result.Whole = why; result.Have = 0; return null; }

    static FeedResult Take(Options o,FeedResult result,FeedRelease release,Package package) {
        string version = release.Version, tag = "v" + version, zip = package.Zip, downloads = Path.GetDirectoryName(zip), found;
        long begun = Begun(zip);
        bool fetched = false;
        var trip = new UpdateHttp.Trip();
        if (File.Exists(zip) && (new FileInfo(zip).Length > o.Most || Updater.HashFile(zip) != package.Sha)) File.Delete(zip);
        try {
            string lacking = package.Small ? Lacking(o,package) : null;
            if (lacking != null) return Full(result,lacking + " is not the one of Coroq " + o.Current);
            for (int gone = 0; !File.Exists(zip); ) {
                if (gone == 2) {
                    if (!package.Small) Refuse(o,tag,package.Sha,Held);
                    throw new FileNotFoundException(package.Name + " was taken away twice once downloaded");
                }
                long left = 0;
                fetched = true;
                try {
                    UpdateHttp.Download(o.Source.Packages(tag,package.Name,package.Small,UpdateHttp.Wrong(zip)),zip,o.Most,trip,
                        o.Progress == null ? (Action<long,long>)null : (got,size) => o.Progress(version,got,size),o.Stop,bytes => { left = bytes; Updater.Room(downloads,bytes); });
                    if ((trip.Resumed || trip.From != null) && File.Exists(zip) && Updater.HashFile(zip) != package.Sha && trip.Again(zip)) continue;
                    if (o.Downloaded != null) o.Downloaded(zip);
                    gone++;
                } catch (IOException e) {
                    if (!Files.DiskFull(e)) throw;
                    Drop(zip + ".part");
                    throw Updater.NoRoom(downloads,left + FormerFolders.Margin);
                }
            }
            found = Updater.HashFile(zip);
        } catch (UpdateHttp.Failure e) {
            result.Have = Begun(zip);
            if (e.Kind == "stopped") return Done(result,Stopped,version,"the download of Coroq " + version + " was stopped at " + (result.Have >> 20).ToString(CultureInfo.InvariantCulture) + " MB; the next one resumes it");
            if (package.Small && !Later(zip,e,result.Have > begun)) return Full(result,"not downloaded, " + Why(e) + trip.Said);
            if (e.Kind == "size" || e.Kind == "place" || e.Kind == "redirect") {
                Drop(zip + ".part");
                return Done(result,Refused,version,"the package of Coroq " + version + " was refused (" + Why(e) + ")",new Problem("updatePackage"));
            }
            if (e.Kind == "status" && e.Status == 404)
                return Done(result,Absent,version,"Coroq " + version + " is released without " + tag + "/" + package.Name + " on the " + UpdateSource.Branch + " branch or on its page" + trip.Said);
            return Failed(result,e,version,"the package of Coroq " + version + " is not downloaded yet (" + Why(e) + "); the next check resumes it" + trip.Said);
        } catch (Exception e) {
            if (fetched) CountHeld(o,tag,package,e);
            throw;
        }
        if (found != package.Sha) {
            File.Delete(zip); Drop(zip + HeldMark);
            Refuse(o,tag,package.Sha,"updateUntrusted");
            if (package.Small) return Full(result,"it does not match its SHA-256 in " + SumsName);
            return Done(result,Refused,version,"the package of Coroq " + version + " does not match its SHA-256 in " + SumsName + trip.Said,new Problem("updateUntrusted"));
        }
        UpdateRecord record;
        try { record = Stage(o,release,package); }
        catch (UpdateHttp.Failure e) {
            if (e.Kind != "stopped") throw;
            result.Have = new FileInfo(zip).Length;
            return Done(result,Stopped,version,"Coroq " + version + " is downloaded, but its files were not all prepared; the next check goes on");
        }
        catch (Exception e) {
            if (!Diagnostics.Unavailable(e) && !(e is InvalidDataException)) throw;
            try { Files.RemoveTree(Path.Combine(o.Store.Folder(tag),"staged")); } catch (Exception kept) { if (!Diagnostics.Unavailable(kept)) throw; }
            if (!(e is InvalidDataException || (e is Problem && e.Message == "updatePackage"))) { CountHeld(o,tag,package,e); throw; }
            Drop(zip); Refuse(o,tag,package.Sha,"updatePackage");
            if (package.Small) return Full(result,"its files are not the ones of Coroq " + version);
            throw;
        }
        try { Files.RemoveTree(downloads); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        result.Fresh = true;
        return Done(result,Staged,version,"Coroq " + version + " downloaded and checked (" + package.Name + (trip.From == null ? "" : ", " + trip.From) + "): " + (record.removed.Count + Directory.GetFiles(record.staged,"*",SearchOption.AllDirectories).Length - 1).ToString(CultureInfo.InvariantCulture) + " file(s) to change at the restart" + trip.Said);
    }

    static void Notes(Options o,FeedResult result,string tag,string version) {
        if (o.Home == null) return;
        var have = Changelog.Cached(o.Home,o.Preview);
        if (have != null && have.releases != null && have.releases.Any(r => r.version == version)) return;
        string where = tag + "/" + Changelog.CacheName;
        UpdateHttp.Reply reply;
        try { reply = UpdateHttp.Get(o.Source.Download(tag,Changelog.CacheName),Changelog.MaxBytes,null,null,o.Source.SameOrigin,o.Source.Redirect); }
        catch (UpdateHttp.Failure e) {
            if (!(e.Kind == "status" && e.Status == 404)) result.NotesLine = where + " of Coroq " + version + " was not read (" + Why(e) + ")";
            return;
        }
        string text;
        try { text = reply.Body == null ? null : new UTF8Encoding(false,true).GetString(reply.Body).TrimStart('\uFEFF'); }
        catch (DecoderFallbackException) { text = null; }
        var notes = text == null ? null : Changelog.Accepted(text,o.Preview);
        if (notes == null || !notes.releases.Any(r => r.version == version)) {
            result.NotesLine = where + " of Coroq " + version + " was refused (not the release notes of " + version + ")";
            return;
        }
        try {
            string path = Path.Combine(o.Home,Changelog.CacheName);
            Files.NoLinks(path);
            Files.WriteAtomic(path,text);
            result.Notes = true;
            result.NotesLine = "the release notes of Coroq " + version + " are kept for What's new";
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            result.NotesLine = "the release notes of Coroq " + version + " could not be kept (" + e.GetType().Name + ": " + Files.Reason(e) + ")";
        }
    }

    static void Drop(string file) { try { File.Delete(file); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; } }
    static void Refuse(Options o,string tag,string sha,string problem) {
        new FeedState { format = 1, source = o.Source.Text, channel = o.Channel, launcher = o.Current, outcome = Refused, tag = tag, sha = sha, problem = problem,
            when = DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture) }.Save(o.Store);
    }
    static void Remember(Options o,UpdateHttp.Reply reply,string outcome) {
        new FeedState { format = 1, source = o.Source.Text, channel = o.Channel, launcher = o.Current, outcome = outcome, etag = reply.Tag, modified = reply.Modified,
            when = DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture) }.Save(o.Store);
    }

    static UpdateRecord Stage(Options o,FeedRelease release,Package package) {
        Action pause = () => { if (o.Stop != null && o.Stop()) throw new UpdateHttp.Failure("stopped",0,"stopped"); };
        string version = release.Version, tag = "v" + version, folder = o.Store.Folder(tag), staged = Path.Combine(folder,"staged"), install = o.Store.Install;
        Files.NoLinks(staged);
        if (Directory.Exists(staged)) Files.RemoveTree(staged);
        Directory.CreateDirectory(staged);
        var manifest = new UpdateManifest { format = 1, product = ProductNames.Id, channel = release.Channel, version = version, files = new List<UpdateFile>() };
        var fresh = new List<string>();
        using (var stream = File.OpenRead(package.Zip))
        using (var archive = new ZipArchive(stream,ZipArchiveMode.Read)) {
            var entries = new Dictionary<string,ZipArchiveEntry>(Files.Names);
            long total = 0;
            foreach (var entry in archive.Entries) {
                if (entry.FullName.EndsWith("/",StringComparison.Ordinal)) continue;
                if (!UpdateManifest.SafePath(entry.FullName) || entries.ContainsKey(entry.FullName) || entries.Count >= UpdateManifest.MostFiles ||
                    entry.Length < 0 || entry.Length > UpdateManifest.MostFile) throw new Problem("updatePackage");
                entries[entry.FullName] = entry;
                total += entry.Length;
            }
            ZipArchiveEntry inventory;
            if (total > UpdateManifest.MostTotal || !entries.TryGetValue(UpdateManifest.FileList,out inventory) || inventory.FullName != UpdateManifest.FileList)
                throw new Problem("updatePackage");
            var listed = package.Small ? null : Listed(inventory);
            if (package.Small ? !entries.Keys.All(package.Sums.ContainsKey) : listed == null || listed.Count != entries.Count || !listed.All(entries.ContainsKey)) throw new Problem("updatePackage");
            var names = (package.Small ? package.Sums.Keys : (IEnumerable<string>)entries.Keys).OrderBy(n => n,StringComparer.Ordinal).ToList();
            var same = new Dictionary<string,UpdateFile>(Files.Names);
            foreach (string name in names) {
                ZipArchiveEntry entry;
                var have = new FileInfo(Path.Combine(install,UpdateManifest.Local(name)));
                if (!have.Exists || (entries.TryGetValue(name,out entry) && have.Length != entry.Length)) continue;
                pause();
                string mine = Updater.HashFile(have.FullName);
                if ((package.Small ? package.Sums[name] : Copy(entry,null)) == mine) same[name] = new UpdateFile { path = name, size = have.Length, sha256 = mine };
            }
            if (!names.All(n => same.ContainsKey(n) || entries.ContainsKey(n))) throw new Problem("updatePackage");
            long bytes = names.Where(n => !same.ContainsKey(n)).Sum(n => entries[n].Length);
            Updater.Room(staged,bytes);
            foreach (string name in names) {
                UpdateFile file;
                if (!same.TryGetValue(name,out file)) {
                    pause();
                    string target = Path.Combine(staged,UpdateManifest.Local(name));
                    Directory.CreateDirectory(Path.GetDirectoryName(target));
                    file = new UpdateFile { path = name, size = entries[name].Length };
                    try { file.sha256 = Copy(entries[name],target); }
                    catch (IOException e) { if (!Files.DiskFull(e)) throw; throw Updater.NoRoom(staged,bytes + FormerFolders.Margin); }
                    if (package.Small && file.sha256 != package.Sums[name]) throw new Problem("updatePackage");
                    fresh.Add(UpdateManifest.Local(name));
                }
                manifest.files.Add(file);
            }
        }
        if (!manifest.Valid()) throw new Problem("updatePackage");
        foreach (string program in Updater.Programs) {
            string mine = Path.Combine(install,program), theirs = Path.Combine(staged,program);
            if (!File.Exists(mine) || !File.Exists(theirs)) continue;
            string signer = Updater.Signer(mine);
            if (signer != null && signer != Updater.Signer(theirs)) throw new Problem("updatePackage");
        }
        Files.WriteAtomic(Path.Combine(folder,KeptVersion.StagedName),Files.Json.Serialize(manifest));
        string taken = fresh.FirstOrDefault(f => !File.Exists(Path.Combine(staged,f)));
        if (taken != null) throw new FileNotFoundException(taken + " was taken away once unpacked");
        var kept = new HashSet<string>(manifest.files.Select(f => UpdateManifest.Local(f.path)),Files.Names);
        var record = new UpdateRecord { tag = tag, from = o.Current, install = install, staged = staged, backup = Path.Combine(install,".coroq-backup-" + o.Current), state = "staged",
            replaced = fresh.Where(f => File.Exists(Path.Combine(install,f))).ToList(), added = fresh.Where(f => !File.Exists(Path.Combine(install,f))).ToList(),
            removed = Updater.Shipped(install).Where(x => !kept.Contains(x) && !Files.Names.Equals(x,ProductNames.Setup) && File.Exists(Path.Combine(install,x))).ToList() };
        o.Store.Publish(record);
        return record;
    }
    static HashSet<string> Listed(ZipArchiveEntry inventory) {
        if (inventory.Length > (1 << 20)) return null;
        string text;
        using (var input = inventory.Open())
        using (var memory = new MemoryStream()) {
            var buffer = new byte[16384];
            for (int n; (n = input.Read(buffer,0,buffer.Length)) > 0; ) {
                if (memory.Length + n > inventory.Length) return null;
                memory.Write(buffer,0,n);
            }
            try { text = new UTF8Encoding(false,true).GetString(memory.ToArray()).TrimStart('\uFEFF'); }
            catch (DecoderFallbackException) { return null; }
        }
        object files;
        try {
            var doc = Files.Json.DeserializeObject(text) as IDictionary<string,object>;
            if (doc == null || !doc.TryGetValue("files",out files) || !(files is IList)) return null;
        } catch (Exception e) { if (e is ArgumentException || e is InvalidOperationException) return null; throw; }
        var names = new HashSet<string>(Files.Names);
        foreach (var item in (IList)files) {
            var name = item as string;
            if (name == null || !UpdateManifest.SafePath(name) || !names.Add(name)) return null;
        }
        return names;
    }
    internal static string Copy(ZipArchiveEntry entry,string target) {
        using (var input = entry.Open())
        using (var output = target == null ? Stream.Null : new FileStream(target,FileMode.CreateNew,FileAccess.Write,FileShare.None))
        using (var sha = SHA256.Create()) {
            var buffer = new byte[65536];
            long total = 0;
            for (int n; (n = input.Read(buffer,0,buffer.Length)) > 0; ) {
                total += n;
                if (total > entry.Length) throw new Problem("updatePackage");
                sha.TransformBlock(buffer,0,n,null,0);
                output.Write(buffer,0,n);
            }
            sha.TransformFinalBlock(buffer,0,0);
            if (total != entry.Length) throw new Problem("updatePackage");
            return BitConverter.ToString(sha.Hash).Replace("-","").ToLowerInvariant();
        }
    }

    internal static Func<UpdateStore,string,bool> HelperProbe;
    internal static void StartHelper(UpdateStore store,string tag) {
        if (store.Ready(tag) == null) throw new Problem("updatePackage");
        if (HelperProbe != null && HelperProbe(store,tag)) return;
        string helper = Path.Combine(store.Helper,ProductNames.Desktop);
        Files.NoLinks(store.Helper);
        Directory.CreateDirectory(store.Helper);
        File.Copy(Process.GetCurrentProcess().MainModule.FileName,helper,true);
        var start = new ProcessStartInfo(helper,"--apply-update \"" + store.Install + "\" " + Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture) + " " + tag) {
            UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = store.Helper };
        start.EnvironmentVariables.Remove("COROQ_UPDATE_TEST");
        Product.Isolate(start);
        Process.Start(start).Dispose();
    }
}

internal static class Sums {
    static readonly Regex Line = new Regex(@"\A([0-9a-fA-F]{64}) [ *]([A-Za-z0-9][A-Za-z0-9._-]{0,199})\z");
    internal static string Find(byte[] body,string name) {
        string text;
        try { text = new UTF8Encoding(false,true).GetString(body ?? new byte[0]).TrimStart('\uFEFF'); }
        catch (DecoderFallbackException) { return null; }
        string found = null;
        foreach (var raw in text.Split('\n')) {
            string line = raw.TrimEnd('\r');
            if (line.Length == 0) continue;
            var m = Line.Match(line);
            if (!m.Success) return null;
            if (m.Groups[2].Value != name) continue;
            if (found != null) return null;
            found = m.Groups[1].Value.ToLowerInvariant();
        }
        return found;
    }
}
}
