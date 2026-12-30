// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Xml;
using System.Xml.Linq;

namespace Coroq {
internal sealed class GameEntry {
    public string path { get; set; }
    public string title { get; set; }
    public long added { get; set; }
    public long lastPlayed { get; set; }
    public long playSeconds { get; set; }
    public string shaders { get; set; }
    public int pipelines { get; set; }
    public string console { get; set; }
    public string goal { get; set; }
    public bool preload { get; set; }
    public bool ownMods { get; set; }
    public List<string> mods { get; set; }
    public List<string> scriptHooks { get; set; }
    public List<string> scriptHooksOff { get; set; }
    public int prepared { get; set; }
    public int gamesSincePrep { get; set; }
    public string gamesKey { get; set; }
    public PrepLast prepLast { get; set; }
    public DriverWork driverWork { get; set; }
    public int waiting { get; set; }
    public int manifestTotal { get; set; }
    public bool manifestRefused { get; set; }
    public int manifestBuildable { get; set; }
    public int manifestWaiting { get; set; }
    public int fullLeft { get; set; }
    public bool fullWanted { get; set; }
    public bool fullChecked { get; set; }
    public int essentialTotal { get; set; }
    public double benchFps { get; set; }
    public long benchAt { get; set; }
    public bool benchPartial { get; set; }
    public bool benchFg { get; set; }
    public string shaderBuild { get; set; }
    public string shaderDriver { get; set; }
    public string shaderCache { get; set; }
    public string shaderPlace { get; set; }
    public bool autoPrepare { get; set; }
    public bool prepPaused { get; set; }
    public string staleBy { get; set; }
    public Dictionary<string,WarmRetry> prepRetries { get; set; }
    public bool prepPartial { get; set; }
    internal bool PartlyPrepared { get { return shaders == "ready" && (prepPartial || prepFailed > 0 || (!WarmRetry.Enabled && prepMissing > 0)); } }
    public int prepMissing { get; set; }
    public int prepFailed { get; set; }
    public int renewed { get; set; }
    public long renewedWork { get; set; }
    public int renewedLongest { get; set; }
    public long prepAt { get; set; }
    public long worldAt { get; set; }
    public long prepCheckedWorldAt { get; set; }
    public long readCutAt { get; set; }
    internal bool ReadCut { get { return readCutAt > 0 && worldAt < readCutAt; } }
    internal bool WorldSincePrep { get {
        return prepMissing > 0 && worldAt > prepAt && (!WarmRetry.Enabled || worldAt > prepCheckedWorldAt);
    } }
    public MfgFallback mfgFallback { get; set; }
    public MfgFallback routeFallback { get; set; }
    public MfgFallback fsr4Fallback { get; set; }
    public MfgTried mfgTried { get; set; }
    public string mfgFile { get; set; }
    public Dictionary<string,ShaderPrep> preps { get; set; }
    public GameEntry() {
        shaders = "never"; console = "series-x"; preload = true;
    }
    internal static readonly string[] Consoles = {"series-x","series-s"};
    internal static readonly string[] ShaderStates = {"never","needed","ready"};
    internal DateTime? LastPlayed { get { return lastPlayed > 0 ? (DateTime?)new DateTime(lastPlayed,DateTimeKind.Utc) : null; } }
    internal string Title { get {
        if (!String.IsNullOrWhiteSpace(title)) return title;
        return GameFolder.Enabled ? GameFolder.FallbackTitle(path) : Path.GetFileNameWithoutExtension(path ?? "");
    } }
    internal void Validate() {
        if (String.IsNullOrWhiteSpace(path) || !Path.IsPathRooted(path) || playSeconds < 0 || lastPlayed < 0 || added < 0 || pipelines < 0 || prepared < 0 ||
            (shaderBuild != null && shaderBuild.Length > 128) || (shaderDriver != null && shaderDriver.Length > 128) || (shaderCache != null && shaderCache.Length > 128) || (shaderPlace != null && shaderPlace.Length > 128) ||
            (title != null && title.Length > 256) || !Consoles.Contains(console) || !ShaderStates.Contains(shaders))
            throw new Problem("badSettings");
        renewed = Math.Max(0,renewed); renewedWork = Math.Max(0,renewedWork); renewedLongest = Math.Max(0,renewedLongest);
        if (staleBy != "engine" && staleBy != "driver" && staleBy != "folder" && staleBy != WindowsCache.Cause) staleBy = null;
        if (mfgFallback != null && !mfgFallback.Valid) mfgFallback = null;
        if (routeFallback != null && !routeFallback.Valid) routeFallback = null;
        if (fsr4Fallback != null && !fsr4Fallback.Valid) fsr4Fallback = null;
        if (mfgTried != null && !mfgTried.Valid) mfgTried = null;
        if (mfgFile != null && !(Mods.Library(mfgFile) && Preferences.HookPath(mfgFile))) mfgFile = null;
        if (driverWork != null && !driverWork.Valid) driverWork = null;
        if (preps == null) return;
        foreach (string name in preps.Where(k => k.Key == console || !Consoles.Contains(k.Key) || k.Value == null || !k.Value.Valid).Select(k => k.Key).ToList()) preps.Remove(name);
        if (preps.Count == 0) preps = null;
    }
    internal void TakeConsole(string name) {
        if (name == null || console == name) return;
        if (!ShaderPrep.PerConsole) { shaders = "never"; prepared = 0; console = name; return; }
        if (preps == null) preps = new Dictionary<string,ShaderPrep>();
        ShaderPrep kept, left = ShaderPrep.Of(this);
        preps.TryGetValue(name,out kept);
        preps.Remove(name);
        if (!left.Blank) preps[console] = left;
        if (preps.Count == 0) preps = null;
        console = name;
        (kept ?? new ShaderPrep()).Give(this);
    }
    internal void BackTo(string name,string state,int made) {
        if (ShaderPrep.PerConsole) { TakeConsole(name); return; }
        console = name; shaders = state; prepared = made;
    }
    internal void On(string name,Action act) {
        if (name == null || name == console || !ShaderPrep.PerConsole) { act(); return; }
        string chosen = console;
        TakeConsole(name);
        try { act(); } finally { TakeConsole(chosen); }
    }
    internal bool Is(string name,Func<GameEntry,bool> asked) {
        bool said = false;
        On(name,delegate { said = asked(this); });
        return said;
    }
    internal bool ReadyOn(string name) { return (name == console || ShaderPrep.PerConsole) && Is(name,g => g.shaders == "ready"); }
    internal void Forget(string name) {
        if (name != console) { if (preps != null) preps.Remove(name); }
        else if (ShaderPrep.PerConsole) new ShaderPrep().Give(this);
        else { shaders = "never"; pipelines = 0; prepared = 0; }
    }
    internal GameEntry For(string name) {
        if (name == null || name == console || !ShaderPrep.PerConsole) return this;
        var other = (GameEntry)MemberwiseClone();
        other.preps = preps == null ? null : new Dictionary<string,ShaderPrep>(preps);
        other.TakeConsole(name);
        return other;
    }
    internal void Keep(GameEntry other) {
        if (other == this) return;
        On(other.console,delegate { ShaderPrep.Of(other).Give(this); });
        fullWanted |= other.fullWanted; prepLast = other.prepLast;
    }
}

internal static class Library {
    internal const int Limit = 500;
    internal static readonly string[] Sorts = {"recent","title","time"};
    internal static GameEntry Find(Preferences p,string path) {
        return p.library.FirstOrDefault(g => Files.Names.Equals(g.path,path));
    }
    internal static bool Migrate(Preferences p) {
        if (p.library == null) p.library = new List<GameEntry>();
        return GameFolder.Enabled && GameFolder.Tidy(p);
    }
    internal static void Adopt(Preferences p,string single) {
        if (p.library == null) p.library = new List<GameEntry>();
        if (String.IsNullOrEmpty(single) || p.library.Contains(null) || Find(p,single) != null || p.library.Count >= Limit) return;
        var entry = new GameEntry { path = single, added = DateTime.UtcNow.Ticks, preload = p.preload, console = p.console };
        if (!GameFolder.Enabled || GameFolder.Adopt(p,entry)) p.library.Add(entry);
    }
    internal static string LastFolder(IEnumerable<GameEntry> games) {
        var last = games.OrderByDescending(g => Math.Max(g.lastPlayed,g.added)).FirstOrDefault();
        return last == null ? null : Path.GetDirectoryName(last.path);
    }
    internal static List<GameEntry> View(IEnumerable<GameEntry> games,string sort,string query,CultureInfo culture) {
        var found = games.Where(g => Matches(g.Title,query,culture));
        if (sort == "title") found = found.OrderBy(g => g.Title,StringComparer.Create(culture,true));
        else if (sort == "time") found = found.OrderByDescending(g => g.playSeconds).ThenBy(g => g.Title,StringComparer.Create(culture,true));
        else found = found.OrderByDescending(g => g.lastPlayed).ThenByDescending(g => g.added);
        return found.ToList();
    }
    internal static bool Matches(string title,string query,CultureInfo culture) {
        if (String.IsNullOrWhiteSpace(query)) return true;
        return query.Trim().Split((char[])null,StringSplitOptions.RemoveEmptyEntries).All(word =>
            culture.CompareInfo.IndexOf(title ?? "",word,CompareOptions.IgnoreCase | CompareOptions.IgnoreNonSpace) >= 0);
    }
    internal static GameEntry Recent(IEnumerable<GameEntry> games) {
        return games.Where(g => g.lastPlayed > 0).OrderByDescending(g => g.lastPlayed).FirstOrDefault();
    }
}

internal sealed class GamePackage {
    internal string Root, Id, Title, Publisher, Splash, Square, Store;
    internal Color? Backdrop;
    internal static XmlReaderSettings Safe {
        get { return new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null, MaxCharactersInDocument = 4 * 1024 * 1024 }; }
    }
    static string Visual(XDocument doc,string name) {
        var visuals = doc.Root.Elements().FirstOrDefault(e => e.Name.LocalName == "ShellVisuals");
        return visuals == null ? null : (string)visuals.Attributes().FirstOrDefault(a => Files.Names.Equals(a.Name.LocalName,name));
    }
    internal static string DisplayName(XDocument doc) {
        string name = Readable(Visual(doc,"DefaultDisplayName"));
        return name != null && GameFolder.Enabled && GameFolder.ExecutableName(doc,name) ? null : name;
    }
    internal static GamePackage Read(string root) {
        string config = GameFolder.ManifestIn(root) ?? Path.Combine(root,GameFolder.Manifest);
        XDocument doc;
        try { using (var r = XmlReader.Create(config,Safe)) doc = XDocument.Load(r); }
        catch (XmlException) { throw new Problem("badManifest"); }
        var identity = doc.Root.Elements().FirstOrDefault(e => e.Name.LocalName == "Identity");
        Func<string,string> attr = name => Visual(doc,name);
        var package = new GamePackage { Root = root };
        package.Title = DisplayName(doc) ?? FolderTitle(root) ?? IdentityTitle(identity) ?? (GameFolder.Enabled ? GameFolder.RootTitle(root) : "");
        package.Id = doc.Root.Elements().Where(e => e.Name.LocalName == "TitleId").Select(e => Readable(e.Value)).FirstOrDefault();
        package.Publisher = Readable(attr("PublisherDisplayName"));
        package.Splash = Asset(root,attr("SplashScreenImage"));
        package.Square = Asset(root,attr("Square480x480Logo")) ?? Asset(root,attr("Square150x150Logo"));
        package.Store = Asset(root,attr("StoreLogo")) ?? Asset(root,attr("Square44x44Logo"));
        package.Backdrop = Colour(attr("BackgroundColor"));
        return package;
    }
    static string Readable(string s) {
        if (String.IsNullOrWhiteSpace(s) || s.TrimStart().StartsWith("ms-resource:",StringComparison.OrdinalIgnoreCase)) return null;
        s = Regex.Replace(s.Trim(),@"\s+"," ");
        return s.Length > 120 ? s.Substring(0,120) : s;
    }
    internal static string FolderTitle(string root) {
        var dir = new DirectoryInfo(root.TrimEnd('\\'));
        if (Files.Names.Equals(dir.Name,"Content") && dir.Parent != null && dir.Parent.Parent != null) dir = dir.Parent;
        if (dir.Parent == null) return null;
        return Readable(dir.Name.Replace('_',' '));
    }
    static string IdentityTitle(XElement identity) {
        var name = identity == null ? null : (string)identity.Attribute("Name");
        if (String.IsNullOrWhiteSpace(name)) return null;
        return Readable(name.Split('.').Last());
    }
    static Color? Colour(string value) {
        if (value == null || !Regex.IsMatch(value.Trim(),@"\A#[0-9a-fA-F]{6}\z")) return null;
        return (Color)ColorConverter.ConvertFromString(value.Trim());
    }
    static readonly string[] Images = {".png",".jpg",".jpeg",".bmp"};
    internal static string Asset(string root,string relative) {
        if (String.IsNullOrWhiteSpace(relative) || relative.Length > 260 || relative.Contains(":") || relative.StartsWith("\\") || relative.StartsWith("/")) return null;
        var parts = relative.Replace('/','\\').Split('\\').Where(p => p.Length > 0 && p != ".").ToArray();
        if (parts.Length == 0) return null;
        try { foreach (var part in parts) { if (part == "..") return null; Files.ValidPart(part); } }
        catch (Problem) { return null; }
        string full = Path.Combine(root,String.Join("\\",parts));
        if (!Images.Contains(Path.GetExtension(full).ToLowerInvariant())) return null;
        try {
            if (File.Exists(full)) return full;
            string dir = Path.GetDirectoryName(full), stem = Path.GetFileNameWithoutExtension(full), ext = Path.GetExtension(full);
            if (!Directory.Exists(dir)) return null;
            return Directory.EnumerateFiles(dir,stem + ".*" + ext)
                .Select(f => new { f, n = Qualifier(Path.GetFileNameWithoutExtension(f).Substring(stem.Length)) })
                .Where(x => x.n > 0).OrderByDescending(x => x.n).Select(x => x.f).FirstOrDefault();
        } catch (IOException) { return null; }
          catch (UnauthorizedAccessException) { return null; }
    }
    static int Qualifier(string suffix) {
        var m = Regex.Match(suffix,@"\A\.(?:scale|targetsize)-([0-9]{1,4})\z",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        return m.Success ? Int32.Parse(m.Groups[1].Value,CultureInfo.InvariantCulture) : 0;
    }
}

internal sealed class Art {
    internal ImageSource Wide, Logo;
    internal Color? Backdrop;
    internal bool Ready;
    internal PlayTint Tint;
    internal static readonly Art None = new Art { Ready = true };
}

internal static class Covers {
    const long MaxBytes = 24L << 20;
    internal static BitmapSource Load(string path,int width) {
        if (path == null) return null;
        try {
            Files.CopyNoLinks(path);
            var info = new FileInfo(path);
            if (!info.Exists || info.Length == 0 || info.Length > MaxBytes) return null;
            byte[] bytes = File.ReadAllBytes(path);
            int pixels;
            using (var probe = new MemoryStream(bytes)) {
                var frame = BitmapDecoder.Create(probe,BitmapCreateOptions.DelayCreation | BitmapCreateOptions.IgnoreColorProfile,BitmapCacheOption.None).Frames[0];
                if (frame.PixelWidth < 8 || frame.PixelHeight < 8 || frame.PixelWidth > 16384 || frame.PixelHeight > 16384) return null;
                pixels = frame.PixelWidth;
            }
            var image = new BitmapImage();
            using (var stream = new MemoryStream(bytes)) {
                image.BeginInit();
                image.CacheOption = BitmapCacheOption.OnLoad;
                image.CreateOptions = BitmapCreateOptions.IgnoreColorProfile;
                image.DecodePixelWidth = Math.Min(width,pixels);
                image.StreamSource = stream;
                image.EndInit();
            }
            image.Freeze();
            return image;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return null;
        }
    }
    internal static Art For(GamePackage package) {
        var art = new Art { Ready = true, Backdrop = package.Backdrop };
        art.Wide = Load(package.Splash,1280);
        if (art.Wide == null) art.Logo = Load(package.Square,512) ?? Load(package.Store,256);
        art.Tint = TintOf(art);
        return art;
    }
    internal static PlayTint TintOf(Art art) {
        try {
            var tint = PlayTint.From((art.Wide ?? art.Logo) as BitmapSource);
            if (tint == null && art.Wide == null && art.Backdrop.HasValue) tint = PlayTint.FromColor(art.Backdrop.Value);
            return tint;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return null;
        }
    }
}
}
