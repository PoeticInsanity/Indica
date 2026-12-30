// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Windows;

namespace Coroq {
internal sealed class Locale {
    internal static readonly string[] Codes = InterfaceLanguages.Codes;
    internal static readonly string[] Names = InterfaceLanguages.Names;
    internal string Code;
    internal Dictionary<string,string> Strings;
    internal CultureInfo Culture;
    internal static Locale At(string home) { return new Locale(GraphicsSettings.LanguageIn(home) ?? InterfaceLanguages.Picked(home)); }
    internal Locale(string preference) : this(preference,CultureInfo.CurrentUICulture.Name) {}
    internal Locale(string preference,string system) {
        if (!Product.Enabled("COROQ_LAUNCHER_I18N")) preference = "fr";
        Code = Resolve(preference,system);
        Culture = CultureInfo.CreateSpecificCulture(Code);
        using (var r = new StreamReader(Assembly.GetExecutingAssembly().GetManifestResourceStream(Code + ".json")))
            Strings = Files.Json.Deserialize<Dictionary<string,string>>(r.ReadToEnd());
        var ux = Assembly.GetExecutingAssembly().GetManifestResourceStream("ux-" + Code + ".json");
        if (ux != null) using (var r = new StreamReader(ux))
            foreach (var pair in Files.Json.Deserialize<Dictionary<string,string>>(r.ReadToEnd())) if (!Strings.ContainsKey(pair.Key)) Strings[pair.Key] = pair.Value;
        var agents = Assembly.GetExecutingAssembly().GetManifestResourceStream("agents-" + Code + ".json");
        if (agents != null) using (var r = new StreamReader(agents))
            foreach (var pair in Files.Json.Deserialize<Dictionary<string,string>>(r.ReadToEnd())) if (!Strings.ContainsKey(pair.Key)) Strings[pair.Key] = pair.Value;
        var tools = Assembly.GetExecutingAssembly().GetManifestResourceStream("tools-" + Code + ".json");
        if (tools != null) using (var r = new StreamReader(tools))
            foreach (var pair in Files.Json.Deserialize<Dictionary<string,string>>(r.ReadToEnd())) if (!Strings.ContainsKey(pair.Key)) Strings[pair.Key] = pair.Value;
    }
    internal static string Resolve(string preference,string system) {
        return InterfaceLanguages.Match(preference) ?? InterfaceLanguages.Match(system) ?? "en";
    }
    internal static string Clean(string preference) {
        return Codes.FirstOrDefault(c => String.Equals(c,preference,StringComparison.OrdinalIgnoreCase)) ?? "system";
    }
    internal string T(string key, params object[] args) { return String.Format(Culture,Strings[key],args); }
    internal static string Clock(DateTime local) { return local.ToString("t",CultureInfo.CurrentCulture); }
    internal string RunDate(DateTime utc,DateTime now) {
        DateTime local = utc.ToLocalTime();
        string time = Clock(local);
        if (local.Date == now.Date) return T("dateToday",time);
        return T("dateDay",Day(local,now),time);
    }
    internal string Day(DateTime local,DateTime now) { return local.ToString(Strings[local.Year == now.Year ? "dateDayMonth" : "dateDayMonthYear"],Culture); }
    internal string Listed(params string[] parts) { return String.Join(T("listComma"),parts.Where(p => !String.IsNullOrEmpty(p))); }
    internal string Series(IEnumerable<string> names) { return String.Join(Code == "zh-CN" ? "\u3001" : ", ",names); }
    internal string Follow(string said,string next) {
        if (String.IsNullOrEmpty(said)) return next;
        return (said.EndsWith("..",StringComparison.Ordinal) ? said.Substring(0,said.Length - 1) : said) + (Code == "zh-CN" ? "" : " ") + next;
    }
    internal string Sentences(IEnumerable<string> said) { return said.Aggregate("",Follow); }
    internal string Named(string name,string value) { return name + (Code == "zh-CN" ? "\uFF1A" : Code == "fr" ? "\u00A0: " : ": ") + value; }
    internal string Error(Exception ex) {
        var problem = ex as Problem;
        if (problem != null && problem.Folder != null) return problem.Folder.Text(this);
        if (problem != null && Strings.ContainsKey(problem.Message)) return T(problem.Message,problem.Args);
        return T(Files.Busy(ex) ? "fileBusy" : "failed") + "\n" + ex.Message;
    }
}
internal enum EngineState { None, Ending, Live }
internal static class Product {
    internal const string SteamRequest = "steam-play.request";
    internal static string VersionForTests;
    internal static string Version {
        get {
            if (VersionForTests != null) return VersionForTests;
            var info = (AssemblyInformationalVersionAttribute)Attribute.GetCustomAttribute(Assembly.GetExecutingAssembly(),typeof(AssemblyInformationalVersionAttribute));
            return info != null && Release.Number("v" + info.InformationalVersion) != null ? info.InformationalVersion : Assembly.GetExecutingAssembly().GetName().Version.ToString(3);
        }
    }
    internal static string DisplayVersion { get { return ForDisplay(Version); } }
    internal static string ForDisplay(string version) {
        if (String.IsNullOrEmpty(version)) return version;
        int dash = version.IndexOf('-');
        if (dash > 0) {
            string pre = version.Substring(dash + 1);
            if (pre.StartsWith("rc.",StringComparison.OrdinalIgnoreCase)) return version.Substring(0,dash) + " RC." + pre.Substring(3);
            if (pre.StartsWith("alpha.",StringComparison.OrdinalIgnoreCase)) return version.Substring(0,dash) + " Alpha " + pre.Substring(6);
        }
        return version;
    }
#if LOCAL_BENCH
    // Keep the desktop process name for AgentStore.Alive and the install root for native assets.
    internal static readonly string Base = Path.GetFullPath(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,@"..\"));
#else
    internal static readonly string Base = AppDomain.CurrentDomain.BaseDirectory;
#endif
    internal static bool Enabled(string key) { return Environment.GetEnvironmentVariable(key) != "0"; }
    internal const string ProfileCode = "usage.profile-folder",
        ProfileSaid = "COROQ_PROFILE_DIR does not hold the full path of a folder, and Indica does not open the usual profile in its place";
    internal static string ProfileDir { get { return ProfileFolder.From(ProfileFolder.Said); } }
    internal static bool TestHeadless { get { return ProfileDir != null && Environment.GetEnvironmentVariable("COROQ_TEST_HEADLESS") == "1"; } }
    internal static string PcRoaming { get { string d = ProfileDir; return d != null ? Path.Combine(d,"Roaming") : Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData); } }
    internal static string PcLocal { get { string d = ProfileDir; return d != null ? Path.Combine(d,"Local") : Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData); } }
    internal static string Roaming { get { return PortableMode.On ? Path.Combine(PortableMode.Root,"Roaming") : PcRoaming; } }
    internal static string Local { get { return PortableMode.On ? Path.Combine(PortableMode.Root,"Local") : PcLocal; } }
    internal static void Isolate(ProcessStartInfo start) {
        if (ProfileDir == null) return;
        Directory.CreateDirectory(PcRoaming); Directory.CreateDirectory(PcLocal);
        start.EnvironmentVariables["APPDATA"] = PcRoaming; start.EnvironmentVariables["LOCALAPPDATA"] = PcLocal;
    }
    internal static string Shown(string path) {
        if (String.IsNullOrEmpty(path)) return path;
        foreach (var pair in new[]{ new KeyValuePair<string,string>(PcLocal,"%LOCALAPPDATA%"), new KeyValuePair<string,string>(PcRoaming,"%APPDATA%"),
                                    new KeyValuePair<string,string>(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),"%USERPROFILE%") }) {
            if (String.IsNullOrEmpty(pair.Key)) continue;
            string root = pair.Key.TrimEnd('\\');
            if (Files.Names.Equals(path.TrimEnd('\\'),root)) return pair.Value;
            if (path.StartsWith(root + "\\",StringComparison.OrdinalIgnoreCase)) return pair.Value + path.Substring(root.Length);
        }
        return path;
    }
    internal sealed class Patch { public string name { get; set; } }
    internal sealed class Receipt { public string revision { get; set; } public string name { get; set; } public string patched_tree { get; set; } public Patch[] patches { get; set; }
        public string cache_digest { get; set; } public Dictionary<string,string> cache_digests { get; set; } }
    internal static readonly string[] EngineNames = {"coroq-engine.exe","coroq-engine-znver5.exe","coroq-engine-znver4.exe"};
    internal static EngineState Engines() {
        var state = EngineState.None;
        foreach (var name in EngineNames) {
            foreach (var p in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(name))) {
                using (p) { var s = StateOf(p.Id); if (s > state) state = s; }
            }
        }
        return state;
    }
    internal static List<int> EnginePids() {
        var pids = new List<int>();
        foreach (var name in EngineNames)
            foreach (var p in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(name)))
                using (p) if (StateOf(p.Id) == EngineState.Live) pids.Add(p.Id);
        return pids;
    }
    internal static string LiveEngines() {
        var said = new List<string>();
        foreach (var name in EngineNames) {
            foreach (var p in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(name))) {
                using (p) {
                    if (StateOf(p.Id) != EngineState.Live) continue;
                    string started;
                    try { started = p.StartTime.ToString("HH:mm:ss",System.Globalization.CultureInfo.InvariantCulture); }
                    catch (Exception e) { if (!(e is InvalidOperationException) && !(e is System.ComponentModel.Win32Exception) && !(e is NotSupportedException)) throw; started = "?"; }
                    said.Add("process " + p.Id + " started at " + started);
                }
            }
        }
        return said.Count == 0 ? "" : " (" + String.Join(", ",said) + ")";
    }
    internal static EngineState StateOf(int pid) {
        IntPtr h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE,false,pid);
        if (h == IntPtr.Zero) return System.Runtime.InteropServices.Marshal.GetLastWin32Error() == ERROR_INVALID_PARAMETER ? EngineState.None : EngineState.Live;
        try {
            bool exited = WaitForSingleObject(h,0) == WAIT_OBJECT_0;
            var info = new ExtendedBasicInformation { Size = (IntPtr)System.Runtime.InteropServices.Marshal.SizeOf(typeof(ExtendedBasicInformation)) };
            int length;
            bool known = NtQueryInformationProcess(h,0,ref info,System.Runtime.InteropServices.Marshal.SizeOf(typeof(ExtendedBasicInformation)),out length) == 0;
            return Classify(exited,known && (info.Flags & IS_PROCESS_DELETING) != 0);
        } finally { CloseHandle(h); }
    }
    internal static EngineState Classify(bool exited,bool deleting) {
        return exited ? EngineState.None : deleting ? EngineState.Ending : EngineState.Live;
    }
    const int PROCESS_QUERY_LIMITED_INFORMATION = 0x1000, SYNCHRONIZE = 0x100000, ERROR_INVALID_PARAMETER = 87;
    const uint WAIT_OBJECT_0 = 0;
    const uint IS_PROCESS_DELETING = 1 << 2;
    [System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
    struct ExtendedBasicInformation {
        public IntPtr Size; public int ExitStatus; public IntPtr PebBaseAddress; public IntPtr AffinityMask; public int BasePriority;
        public IntPtr UniqueProcessId; public IntPtr InheritedFromUniqueProcessId; public uint Flags;
    }
    [System.Runtime.InteropServices.DllImport("kernel32.dll",SetLastError = true)] static extern IntPtr OpenProcess(int access,bool inherit,int pid);
    [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle,uint ms);
    [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [System.Runtime.InteropServices.DllImport("ntdll.dll")] static extern int NtQueryInformationProcess(IntPtr process,int infoClass,ref ExtendedBasicInformation info,int size,out int length);
    internal static string EngineIn(string folder) { return Path.Combine(folder,EngineNames[0]); }
    internal static Receipt Build() { return Build(Base); }
    internal static Receipt Build(string folder) {
        var receipt = ReceiptIn(folder);
        string engine = Path.Combine(folder,"native",EngineNames[0]), tree;
        if (!File.Exists(engine)) return receipt ?? new Receipt();
        using (var bytes = File.OpenRead(engine)) tree = Files.Hash(bytes);
        return receipt != null && receipt.patched_tree == tree ? receipt : new Receipt { patched_tree = tree };
    }
    static Receipt ReceiptIn(string folder) {
        string file = Path.Combine(folder,"native","build.json");
        if (!File.Exists(file)) return null;
        try { return Files.Json.Deserialize<Receipt>(File.ReadAllText(file)); }
        catch (Exception e) {
            if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException)) throw;
            return null;
        }
    }
    internal static string CacheKeyIn(string folder,string maker = null) { return ShaderKeys.Of(ReceiptIn(folder),maker); }
    internal static bool PreloadAllowed { get { return Enabled("COROQ_PIPELINE_PRECOMPILE"); } }
    internal static string Arguments(Installation game, string console) {
        return "play --console " + (console == "series-s" ? "series-s" : "series-x") + " -- \"" + game.Image + "\"";
    }
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool AllowSetForegroundWindow(int processId);
    internal static bool CleanEngineEnvironment;
    internal const bool EngineSwitchesForGames = true;
    internal static void HandForeground() { if (TestHeadless) return; try { AllowSetForegroundWindow(-1); } catch (Exception) {} }
    internal const string DredVariable = "COROQ_D3D12_DRED";
    internal const string HdrUiWhiteVariable = "COROQ_HDR_UI_NITS";
    internal static readonly string[] LauncherSets = {HdrUiWhiteVariable,Mods.Variable,"COROQ_LOAD_DLLS","COROQ_STREAM_BUDGET_MB","COROQ_CARD_BUDGET_MB","COROQ_PIPELINE_SHARE","COROQ_PIPELINE_PRECOMPILE",
        "COROQ_CACHE_DIR","COROQ_DATA_DIR","COROQ_GRAPHICS_FILE"};
    static readonly string[] LauncherPaths = {Mods.Variable,"COROQ_LOAD_DLLS","COROQ_CACHE_DIR","COROQ_DATA_DIR","COROQ_GRAPHICS_FILE"};
    internal static string Replaced(ProcessStartInfo command,Func<string,string> onThisPc) {
        var said = new List<string>();
        foreach (string name in LauncherSets) {
            string typed = onThisPc(name), given = command.EnvironmentVariables[name];
            if (String.IsNullOrEmpty(typed) || typed == given || name == "COROQ_CACHE_DIR" && new[]{"series-s","series-x"}.Any(c => Files.Names.Equals(given,Engine.CacheFor(typed,c)))) continue;
            said.Add(name + (String.IsNullOrEmpty(given) ? " left out" : Array.IndexOf(LauncherPaths,name) >= 0 ? " replaced" : " now " + given));
        }
        return said.Count == 0 ? null : "Variables of this PC that the launcher's own settings replace in this game: " + String.Join(", ",said);
    }
    internal const string MipTimingVariable = "COROQ_MIP_TIMING";
    internal static void SetMipTiming(ProcessStartInfo start,bool on) {
        if (on && String.IsNullOrEmpty(start.EnvironmentVariables[MipTimingVariable])) start.EnvironmentVariables[MipTimingVariable] = "1";
    }
    internal const string GpuMarkersVariable = "COROQ_GPU_MARKERS";
    internal const string GpuMarkersFlushVariable = "COROQ_GPU_MARKERS_FLUSH";
    internal static readonly string[] CardDiagnosticVariables = {DredVariable,GpuMarkersVariable,GpuMarkersFlushVariable,"COROQ_VARIANT_PROGRAMS"};
    internal static void ApplyCardDiagnostics(ProcessStartInfo start,Preferences prefs,bool clean) {
        ApplyCardDiagnostics(start,prefs.cardDiagnostics && !clean);
    }
    internal static bool SpendCardDiagnostics(Preferences prefs) {
        if (!prefs.cardDiagnostics || CleanEngineEnvironment) return false;
        prefs.cardDiagnostics = false;
        return true;
    }
    internal static void ApplyCardDiagnostics(ProcessStartInfo start,bool asked) {
        if (!asked) return;
        foreach (string name in CardDiagnosticVariables)
            if (String.IsNullOrEmpty(start.EnvironmentVariables[name])) start.EnvironmentVariables[name] = "1";
    }
    internal static ProcessStartInfo Command(Installation game, Preferences p, Locale locale, bool dark, Hardware hardware, string console = null) {
        string cli = Path.Combine(Base,"coroq-cli.exe");
        if (!File.Exists(cli) && Files.Names.Equals(Path.GetFileName(Environment.GetEnvironmentVariable("COROQ_LAUNCHER_EXE")),"coroq-launcher.exe"))
            cli = Path.Combine(Base,"coroq-cli.exe");
        if (!File.Exists(cli) || !File.Exists(EngineIn(Engine.Folder))) throw new Problem("engineMissing");
        Engine.Check(Engine.Folder);
        var start = new ProcessStartInfo(cli,Arguments(game,console)) {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true, RedirectStandardOutput = true,
            StandardOutputEncoding = new System.Text.UTF8Encoding(false), StandardErrorEncoding = new System.Text.UTF8Encoding(false), WorkingDirectory = Base };
        if (CleanEngineEnvironment) AgentPolicy.CleanStart(start);
        Configure(start,game,p,locale,dark,hardware,console);
        CardDiagnosticsThenSwitches(start,p,Engine.Folder);
        start.EnvironmentVariables["COROQ_LAUNCHER_JOURNAL"] = "1";
        SetMipTiming(start,p.mipTiming && !CleanEngineEnvironment);
        return start;
    }
    internal static void CardDiagnosticsThenSwitches(ProcessStartInfo start,Preferences p,string engineFolder) {
        ApplyCardDiagnostics(start,p,CleanEngineEnvironment);
        if (EngineSwitchesForGames) EngineSwitches.ForGame(start,engineFolder);
    }
    internal static void Configure(ProcessStartInfo start,Installation game,Preferences p,Locale locale,bool dark,Hardware hardware = null,string console = null) {
        if (!AslrPolicy.Force) start.EnvironmentVariables[AslrPolicy.Switch] = "0";
        GpuPreference.Configure(start,hardware);
        Isolate(start);
        start.EnvironmentVariables["COROQ_LOG_DIR"] = LogFiles.Folder;
        start.EnvironmentVariables["COROQ_DESKTOP_LOG"] = "1";
        start.EnvironmentVariables["COROQ_LAUNCHER_UI"] = "1";
        start.EnvironmentVariables["COROQ_LAUNCHER"] = "1";
        start.EnvironmentVariables["COROQ_RELEASE"] = Version;
        UpdateStore.Current.ConfigureNotice(start);
        start.EnvironmentVariables["COROQ_GAME_DIR"] = game.Root;
        start.EnvironmentVariables["COROQ_CACHE_DIR"] = Engine.CacheFor(p.ActiveCache,console);
        start.EnvironmentVariables["COROQ_DATA_DIR"] = p.ActiveData;
        if (PortableMode.On) {
            start.EnvironmentVariables["COROQ_MODS_DIR"] = Mods.Folders()[0];
            start.EnvironmentVariables["COROQ_SCREENSHOTS"] = Shell.ScreenshotsFolder();
        }
        start.EnvironmentVariables["COROQ_PIPELINE_SHARE"] = "0";
        if (String.IsNullOrEmpty(start.EnvironmentVariables["COROQ_ALLOCATOR"])) start.EnvironmentVariables["COROQ_ALLOCATOR"] = "auto";
        start.EnvironmentVariables["COROQ_AUTO_SEND"] = "0";
        start.EnvironmentVariables.Remove(HdrUiWhiteVariable);
        start.EnvironmentVariables["COROQ_LANGUAGE"] = locale.Code;
        start.EnvironmentVariables["COROQ_LAUNCHER_DARK"] = dark ? "1" : "0";
        if (p.expandSections && String.IsNullOrEmpty(start.EnvironmentVariables["COROQ_F10_EXPAND"])) start.EnvironmentVariables["COROQ_F10_EXPAND"] = "1";
        double text = TextSize.Of(p.textSize);
        if (text > 1) start.EnvironmentVariables["COROQ_LAUNCHER_ZOOM"] = text.ToString(CultureInfo.InvariantCulture); else start.EnvironmentVariables.Remove("COROQ_LAUNCHER_ZOOM");
        start.EnvironmentVariables["COROQ_REDUCE_TRANSPARENCY"] = p.solidPanels || Materials.SystemOpaque ? "1" : "0";
        start.EnvironmentVariables["COROQ_PIPELINE_PRECOMPILE"] = p.preload && PreloadAllowed ? "1" : "0";
        if (!p.sessionLog) start.EnvironmentVariables["COROQ_LAUNCHER_SESSION_LOG"] = "0";
        string mods = Mods.List(p.mods);
        if (mods == null) start.EnvironmentVariables.Remove(Mods.Variable); else start.EnvironmentVariables[Mods.Variable] = mods;
        if (p.scriptHooks != null && p.scriptHooks.Count > 0) start.EnvironmentVariables["COROQ_LOAD_DLLS"] = String.Join(";",p.scriptHooks);
        else start.EnvironmentVariables.Remove("COROQ_LOAD_DLLS");
        start.EnvironmentVariables.Remove(Qol.NativeVariable);
        foreach (var budget in new[]{new KeyValuePair<string,int>("COROQ_STREAM_BUDGET_MB",Tuning.Floored(p.streamBudget,console)),new KeyValuePair<string,int>("COROQ_CARD_BUDGET_MB",p.cardBudget)}) {
            if (budget.Value > 0) start.EnvironmentVariables[budget.Key] = budget.Value.ToString(CultureInfo.InvariantCulture);
            else start.EnvironmentVariables.Remove(budget.Key);
        }
    }
}
internal static class Engine {
    internal static string Folder { get { return Path.Combine(Product.Base,"native"); } }
    internal static readonly string[] Runtime = { "msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll" };
    internal static string[] MissingRuntime(string folder,string system) {
        return Runtime.Where(name => !File.Exists(Path.Combine(folder,name)) && !File.Exists(Path.Combine(system,name))).ToArray();
    }
    internal static void Check(string folder) { Check(folder,Environment.SystemDirectory); }
    internal static void Check(string folder,string system) {
        string shaders = Path.Combine(folder,"shader-replace"), agility = Path.Combine(folder,"D3D12");
        bool any;
        try { any = Directory.Exists(shaders) && Directory.EnumerateFiles(shaders,"*.dxil").Any(); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; any = false; }
        if (!any) throw new Problem("engineShadersMissing",shaders);
        if (!File.Exists(Path.Combine(agility,"D3D12Core.dll"))) throw new Problem("engineAgilityMissing",agility);
        var runtime = MissingRuntime(folder,system);
        if (runtime.Length > 0) throw new Problem("engineRuntimeMissing",String.Join(", ",runtime));
    }
    internal static bool HasDlss(string folder) { return File.Exists(Path.Combine(folder,"streamline","nvngx_dlss.dll")); }
    internal static bool HasFsr(string folder) { return Directory.Exists(Path.Combine(folder,"fsr")); }
    internal static bool HasXess(string folder) { return Directory.Exists(Path.Combine(folder,"xess")); }
    internal static bool HasLighterDlss(string folder) { return File.Exists(Path.Combine(folder,"dlss-int8","kernels.bin")); }
    internal static string CacheFor(string cache,string console) {
        return Path.Combine(cache,console == "series-s" ? "series-s" : "series-x");
    }
    internal static bool Recorded(string cache,string console) {
        try {
            string dir = Path.Combine(CacheFor(cache,console),"pipelines");
            return Directory.Exists(dir) && Directory.EnumerateFiles(dir,PipelinesFile,SearchOption.AllDirectories).Any(HasRecords);
        } catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException) return false;
            throw;
        }
    }
    internal const string PipelinesFile = "created-pipelines.bin";
    static readonly byte[] PipelinesTag = System.Text.Encoding.ASCII.GetBytes("VICPSOS1");
    internal static bool HasRecords(string file) { return Tagged(file,true); }
    internal static bool Tagged(string file,bool records) {
        try {
            using (var s = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete)) {
                if (s.Length < PipelinesTag.Length + (records ? 1 : 0)) return false;
                var head = new byte[PipelinesTag.Length];
                return s.Read(head,0,head.Length) == head.Length && head.SequenceEqual(PipelinesTag);
            }
        } catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException) return false;
            throw;
        }
    }
    internal static bool CacheUsed(string cache,string console) {
        try {
            string dir = Path.Combine(CacheFor(cache,console),"pipelines");
            return Directory.Exists(dir) && Directory.EnumerateFiles(dir,"*",SearchOption.AllDirectories).Any();
        } catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException) return false;
            throw;
        }
    }
}
internal static class Session {
    internal static int Run(Preferences prefs,string history,string build,bool snapshots,Func<int> play,Action<string,Exception> missed = null,Func<bool> held = null) {
        if (snapshots) Try("beforeLaunch",missed,() => Snapshot(prefs,history,build,"beforeLaunch",held));
        int status = play();
        if ((status == 0 || status == SessionEnd.RestartCode) && snapshots) {
            string written = Try("afterExit",missed,() => Snapshot(prefs,history,build,"afterExit",held));
            if (written != null) Try("saveCopy",missed,() => SaveCopy.Put(written,prefs.saveCopy));
        }
        return status;
    }
    static string Try(string copy,Action<string,Exception> missed,Func<string> make) {
        try { return make(); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (missed != null) missed(copy,e);
            return null;
        }
    }
    static string Snapshot(Preferences prefs,string history,string build,string reason,Func<bool> held) {
        return AutoSaveBackup.Backup(prefs,history,build,reason,held);
    }
}
internal static partial class App {
    static partial void SelfTest(string[] args,ref int? status);
    internal static int ProfileNotOpened(string[] args,string said) {
        if (args.Length > 0 && args[0] == "--cli") {
            Cli.AttachParent();
            Cli.Utf8Console();
            Cli.AsJson = Cli.JsonSaid(args);
            return Cli.Fail(Cli.Usage,null,Product.ProfileSaid + ": \"" + said + "\"",Product.ProfileCode);
        }
        var locale = new Locale(null);
        string line = locale.T("profileDirRefused",said);
        if (Environment.GetEnvironmentVariable("COROQ_TEST_HEADLESS") == "1") { Console.Error.WriteLine(line); return Cli.Usage; }
        FontPlace.Temporary = true;
        GlassDialog.Show(null,Shell.SystemDark(),GlassDialog.Tone.Error,GlassDialog.Words.Of(line,locale.T("ok")));
        return Cli.Usage;
    }
    [STAThread] internal static int Main(string[] args) {
        LauncherIdentity.Start(args);
        string oldWindows = CompatLayer.Drop(), lostTemp = TempFolder.Settle();
        int? tested = null;
        SelfTest(args,ref tested);
        if (tested.HasValue) return tested.Value;
        if (args.Length > 0 && args[0] == "--self-test") return 2;
        string noProfile = ProfileFolder.Refused;
        if (noProfile != null) return ProfileNotOpened(args,noProfile);
        FontPlace.Local = () => Product.Local;
        bool plainStart = args.Length == 0;
        if (args.Length == 1 && Shell.StartOptions.Contains(args[0])) { Shell.StartAs = args[0].Substring(2); args = new string[0]; }
        if (args.Length == 1 && args[0] == "--rebar-probe") { try { return RebarProbe.Run(); } catch (Exception) { return 1; } }
        Cli.Request cliRun = null;
        string[] cliArgs = null;
        if (args.Length > 0 && args[0] == "--cli") {
            Cli.AttachParent();
            Cli.Utf8Console();
            string usage;
            cliRun = Cli.Parse(args.Skip(1).ToArray(),out usage);
            Cli.AsJson = cliRun != null ? cliRun.Json : Cli.JsonSaid(args);
            Cli.Format = cliRun != null ? cliRun.Format : null;
            Cli.Quiet = cliRun != null && cliRun.Quiet;
            if (cliRun != null && cliRun.Command == "send") return Cli.Sending();
            if (cliRun == null) { Cli.Fail(Cli.Usage,null,usage,usage.StartsWith("unknown command",StringComparison.Ordinal) ? "usage.unknown-command" : "usage.bad-argument"); if (!Cli.AsJson) Cli.Out(Cli.HelpLine()); return Cli.Usage; }
            if (cliRun.Command == "help" || cliRun.Help) { Cli.Out(Cli.Help(cliRun.Lang ?? CliLanguage(),cliRun.Command == "help" ? cliRun.Words.FirstOrDefault() : cliRun.Command)); return Cli.Ok; }
            string cliHome;
            try { string unwritable; cliHome = Home(RoamingHome,out unwritable); }
            catch (Problem p) { return CliFailure(cliRun,p); }
            int gate;
            try { gate = CliGate.Pass(cliRun,cliHome,args.Skip(1).ToArray()); }
            catch (Exception ex) { if (!(ex is Problem || Diagnostics.Unavailable(ex))) throw; return CliFailure(cliRun,ex,false); }
            if (gate != Cli.Ok) return gate;
            var route = CliGate.RouteOf(cliRun);
            if (route == CliGate.Route.Info || route == CliGate.Route.Profile || route == CliGate.Route.Stop || route == CliGate.Route.Change) return CliRead(cliRun,cliHome,route);
            cliArgs = args.Skip(1).ToArray();
            args = new string[0];
        }
        bool demo = args.Length > 0 && args[0] == "--ui-demo";
        if (Product.TestHeadless) System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        GlassWindow.Headless = Product.TestHeadless;
        GlassDialog.Fitted = TextSize.Fit;
        var locale = new Locale("en");
        bool dump = args.Length > 0 && args[0] == "--dump-logs" && Diagnostics.Enabled;
        string steamPlay = args.Length == 2 && args[0] == "--play" ? args[1] : null;
        int launcher;
        if (args.Length > 0 && args[0] == "--apply-update") {
            if (args.Length != 4 || !Int32.TryParse(args[2],out launcher)) return 2;
            try { PortableMode.Look(args[1]); return Updater.Helper(args[1],launcher,args[3]); }
            catch (Exception ex) {
                try { locale = Locale.At(Path.Combine(Product.Roaming,"Indica")); } catch (Exception) {}
                GlassDialog.Show(null,Shell.SystemDark(),GlassDialog.Tone.Error,GlassDialog.Words.Of(locale.T("updateHelperFailed") + "\n" + ex.Message,locale.T("ok")));
                return 1;
            }
        }
        if (args.Length > 0 && args[0] == "--switch-version") {
            if (args.Length != 4 || !Int32.TryParse(args[2],out launcher)) return 2;
            try { PortableMode.Look(args[1]); return VersionSwitch.Helper(args[1],launcher,args[3]); }
            catch (Exception ex) {
                try { locale = Locale.At(Path.Combine(Product.Roaming,"Indica")); } catch (Exception) {}
                GlassDialog.Show(null,Shell.SystemDark(),GlassDialog.Tone.Error,GlassDialog.Words.Of(locale.T("rollbackHelperFailed") + "\n" + ex.Message,locale.T("ok")));
                return 1;
            }
        }
        int reopenFrom, reopenCount;
        if (args.Length == 4 && args[0] == "--reopen" && Int32.TryParse(args[2],out reopenFrom) && Int32.TryParse(args[3],out reopenCount)) {
            try { using (var old = Process.GetProcessById(reopenFrom)) old.WaitForExit(20000); } catch (Exception) {}
            Shell.ReopenedCount = reopenCount; Shell.ReopenPage = args[1];
            if (reopenCount >= 2) System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
            args = new string[0];
        }
        int agentFrom;
        if (args.Length == 3 && args[0] == "--after-agent" && Int32.TryParse(args[2],out agentFrom)) {
            try { using (var old = Process.GetProcessById(agentFrom)) old.WaitForExit(60000); } catch (Exception) {}
            Shell.ReopenPage = args[1]; Shell.ReopenQuiet = true;
            args = new string[0];
        }
        Exception stayed = null;
        if (args.Length == 2 && args[0] == PortableMode.LeaveArgument && Int32.TryParse(args[1],out agentFrom)) {
            try { using (var old = Process.GetProcessById(agentFrom)) old.WaitForExit(60000); } catch (Exception) {}
            stayed = PortableMode.Leave();
            Shell.ReopenPage = "settings:storage"; Shell.ReopenQuiet = true;
            args = new string[0];
        }
        string home = demo ? Files.Unique(Path.GetTempPath()) : RoamingHome;
        string wanted = home, refused = null;
        try {
            if (!demo) try { locale = Locale.At(home); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            if (!demo && !dump) home = Home(home,out refused);
            if (dump) {
                var settings = Preferences.LoadForReport(home);
                locale = new Locale(settings.language);
                if (args.Length > 2) throw new Problem("diagnosticUsage");
                string into = args.Length == 2 ? args[1] : Diagnostics.Desktop, path = null;
                Files.Into(into,() => { path = Diagnostics.Export(home,settings,into,locale,Shell.SystemDark()); });
                Diagnostics.Reveal(path,locale,true);
                return 0;
            }
            Directory.CreateDirectory(home);
            if (!demo && Updater.AtWork(UpdateStore.Current,Product.Version)) return cliRun == null ? 0 : AtWork();
            if (cliRun != null && cliRun.Command == "bench" && cliRun.DryRun) return CliSend.DryRun(cliRun,home,cliArgs);
            bool isolatedProcess = demo || Product.TestHeadless;
            string lockHome = home;
            FileStream session = isolatedProcess ? Lock(home) : StartLock(LockFolders,out lockHome);
            Func<FileStream> takeLock = () => isolatedProcess ? Lock(lockHome) : Lock(lockHome,LockFolders);
            if (session == null && steamPlay != null) {
                var holder = AgentStore.Holder(home);
                int wait = holder != null && (string)holder.Get("kind") == "cli" ? 180 : 40;
                try { File.WriteAllText(Path.Combine(home,Product.SteamRequest),steamPlay); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
                for (int i = 0; i < wait && session == null; i++) { System.Threading.Thread.Sleep(500); session = takeLock(); }
                try { File.Delete(Path.Combine(home,Product.SteamRequest)); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            }
            if (session == null && cliRun != null && cliRun.Agent && AgentGate.Job != null) {
                int yielded;
                session = AgentGate.Yield(home,takeLock,out yielded);
                if (session == null) { AgentStore.Audit(home,"agent","yield",AgentGate.Job,null,yielded,0,AgentGate.Job); return yielded; }
            }
            if (session == null && cliRun != null) {
                Cli.Error("busy: the launcher's window is open; close it first (never two engines on the card)","window_busy");
                return Cli.Busy;
            }
            if (session == null && steamPlay == null && !demo && AgentStore.CurrentJob(home) != null) {
                try { File.WriteAllText(Path.Combine(home,AgentStore.OpenRequest),"open"); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
                return 0;
            }
            if (session == null) {
                Product.HandForeground();
                if (BringBack() || Shell.AskShow(home,() => (session = takeLock()) != null)) return 0;
                if (session == null) throw new Problem("alreadyOpen");
                if (Updater.AtWork(UpdateStore.Current,Product.Version)) { session.Dispose(); return 0; }
            }
            using (session) {
                if (!demo && cliRun == null) EarlyCode.Start(home);
                bool primaryLauncher = Shell.PrimaryLauncher;
                string setAside = null;
                Preferences prefs;
                if (demo) prefs = new Preferences { data = Path.Combine(home,"sample-data"), cache = Path.Combine(home,"sample-cache") };
                else {
                    bool help = FolderConflict.Enabled;
                    bool canAsk = FolderConflict.Interactive(plainStart,Product.TestHeadless,Environment.UserInteractive)
                        && !File.Exists(Shell.StartMinimizedPath);
                    bool interactive = help && canAsk;
                    string start = "Launcher started " + Product.Version + (PortableMode.On ? " in portable mode" : "") + " " + FolderConflict.Variable + "=" + (help ? "1" : "0")
                        + " " + AgentPolicy.StaSetting + " " + SegmentTrack.Switch + "=" + (SegmentTrack.Enabled ? "1" : "0")
                        + " " + CliChangelog.Variable + "=" + (CliChangelog.Enabled ? "1" : "0")
                        + " " + Shell.PrimaryLauncherSwitch + "=" + (primaryLauncher ? "1" : "0")
                        + " " + BenchPrepDetail.Variable + "=" + (BenchPrepDetail.Enabled ? "1" : "0")
                        + " " + OverlayKey.SimpleCloseSwitch + "=" + (OverlayKey.SimpleCloseEnabled ? "1" : "0")
                        + " " + GameMenu.BandSwitch + "=" + (GameMenu.BandEnabled ? "1" : "0")
                        + " COROQ_CHOSEN_SIZE=" + (OutputShapes.ChosenSize ? "1" : "0");
                    if (!interactive && Diagnostics.Enabled) Diagnostics.LauncherLog(home,start);
                    prefs = FolderConflict.Load(home,interactive,refused != null || Product.ProfileDir != null,
                        issue => {
                            if (issue.Language != null) locale = new Locale(issue.Language);
                            return Shell.ShowFolderConflict(issue,locale);
                        },path => Shell.ConfirmCacheFolder(path,locale),out setAside,
                        canAsk ? new Func<FolderIssue,string,bool>(Shell.ConfirmLocalFolder) : null);
                    if (prefs == null) return 1;
                    if (interactive && Diagnostics.Enabled) Diagnostics.LauncherLog(home,start);
                }
                if (!demo && FolderPath.Enabled) PlayerProfiles.Recover(prefs,home);
                if (setAside != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Unreadable settings set aside as " + Path.GetFileName(setAside));
                if (oldWindows != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Windows runs Indica in compatibility mode (" + oldWindows + "): not passed on to the game");
                if (lostTemp != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Temporary folder " + Product.Shown(lostTemp) + " refused: " + Product.Shown(Path.GetTempPath()) + " taken instead");
                locale = new Locale(prefs.language);
                if (!demo && !FolderPath.Enabled) Archives.Recover(prefs.ActiveData,PlayerProfiles.HistoryOf(prefs,home));
                if (!demo) try { prefs = CoroqImport.Recover(prefs,home); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
                bool undone = false;
                if (!demo) try { undone = Updater.RecoverIfInterrupted(UpdateStore.Current,Product.Version,cliRun == null); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
                if (!demo) try { undone |= VersionSwitch.Recover(UpdateStore.Current,Product.Version); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
                if (undone && Updater.PutBack(UpdateStore.Current,Product.Version)) {
                    if (cliRun != null) return AtWork();
                    session.Dispose();
                    Updater.Restart(install => Process.Start(new ProcessStartInfo(ProductNames.LauncherIn(install)) { UseShellExecute = false, WorkingDirectory = install }),Product.Base);
                    return 0;
                }
                if (!demo && cliRun == null) KeptVersion.DescribeOnStart(home);
                var graphicsAside = demo ? new string[0] : ProfileGraphics.SetAsideIfCorrupt(home,prefs.language);
                var apart = demo ? null : SettingsApart.TakeBack(home,prefs.ActiveData);
                if (!demo) LogFiles.Prune(home);
                Shell.CliRun = cliRun;
                if (steamPlay != null && !demo) return HeadlessPlay.Run(home,prefs,steamPlay);
                var window = new Shell(home,prefs,demo);
                if (!demo) AchievementsIntegration.Install(home,prefs);
                if (cliRun != null) window.Loaded += delegate { window.RunCli(); };
                if (setAside != null) window.Loaded += delegate { window.SettingsSetAside(setAside); };
                foreach (string aside in graphicsAside) { string kept = aside; window.Loaded += delegate { window.GraphicsSetAside(kept); }; }
                if (apart != null && apart.Count > 0) window.Loaded += delegate { window.SaySettingsApart(apart); };
                if (refused != null) window.Loaded += delegate { window.HomeFallback(wanted,refused); };
                if (FolderPath.Enabled && !demo && cliRun == null && prefs.ProfileIssue != null)
                    window.Loaded += delegate { window.FolderWarnings(); };
                if (demo && args.Length == 3 && args[1] == "--capture") { window.Capture(args[2]); return 0; }
                var selections = args.Where(a => a != "--ui-demo").ToArray();
                if (selections.Length > 1) throw new Problem("selectExe");
                if (selections.Length == 1 && !demo) window.Loaded += delegate { window.OpenArgument(selections[0]); };
                if (Shell.ReopenPage != null && !demo) window.Loaded += delegate { window.ReopenOn(Shell.ReopenPage); };
                if (stayed != null) window.Loaded += delegate { window.StillPortable(stayed); };
                window.PrepareOpening(cliRun != null || Product.TestHeadless,primaryLauncher && !demo,LauncherMonitor.Read);
                var app = new Application();
                var failures = new List<DateTime>();
                var renderLosses = new List<DateTime>();
                string logHome = home;
                Action<string> note = line => { if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(logHome,line); };
                app.DispatcherUnhandledException += (s,e) => {
                    if (FrameSkipped(e.Exception,note)) { e.Handled = true; return; }
                    if (cliRun != null) { Cli.Error(e.Exception.GetType().Name + ": " + e.Exception.Message,null,Cli.Failed,"failed.unexpected"); LogFiles.LauncherCrash(e.Exception,"cli"); e.Handled = true; window.CliEnd(Cli.Failed); return; }
                    e.Handled = WindowFailure(e.Exception,failures,renderLosses,ex => OfferCrash(ex,"window",locale),note,DateTime.UtcNow,
                        delegate { RedrawBySoftware(app); },window.DrawingLost,window.ShowPageError);
                };
                AppDomain.CurrentDomain.UnhandledException += (s,e) => { var ex = e.ExceptionObject as Exception; if (ex != null) OfferCrash(ex,"worker",locale); };
                System.Threading.Tasks.TaskScheduler.UnobservedTaskException += (s,e) => { LogFiles.LauncherCrash(e.Exception,"task"); e.SetObserved(); };
                app.Run(window);
                if (!demo) System.Threading.Tasks.Task.Run(() => window.FinishSettings()).GetAwaiter().GetResult();
                if (!demo) AchievementsIntegration.StopWatch();
                return window.ExitStatus;
            }
        } catch (Exception ex) {
            if (cliRun != null) return Cli.Fail(Cli.Failed,null,ex is Problem ? locale.Error(ex) : ex.GetType().Name + ": " + ex.Message,ex is Problem ? "failed.run" : "failed.unexpected");
            if (demo && args.Length > 1) Console.Error.WriteLine(ex);
            else if (dump && Console.IsErrorRedirected && Console.OpenStandardError() != Stream.Null) Console.Error.WriteLine(locale.Error(ex));
            else if (ex is Problem) GlassDialog.Show(null,Shell.SystemDark(),GlassDialog.Tone.Error,GlassDialog.Words.Of(locale.Error(ex),locale.T("ok")));
            else OfferCrash(ex,"start",locale);
            return 1;
        } finally {
            if (demo) Swept(home);
        }
    }
    static bool Swept(string folder) {
        for (int tries = 1; ; tries++) {
            try { Files.RemoveTree(folder); return true; }
            catch (Exception e) {
                if (!Diagnostics.Unavailable(e)) throw;
                if (tries == 30) { Console.Error.WriteLine("the folder of this run could not be deleted: " + folder + " (" + Files.Reason(e) + ")"); return false; }
            }
            System.Threading.Thread.Sleep(100);
        }
    }
    static int AtWork() {
        Cli.Error("busy: an update is being installed; run the command again in a minute","window_busy");
        return Cli.Busy;
    }
    static int CliFailure(Cli.Request r,Exception ex,bool translate = true) {
        if (r.Command == "changelog") return Cli.Fail(Cli.Failed,null,"release notes unavailable","failed.release-notes");
        return Cli.Fail(Cli.Failed,null,translate && ex is Problem ? new Locale("en").Error(ex) : ex.GetType().Name + ": " + ex.Message,ex is Problem ? "failed.run" : "failed.unexpected");
    }
    internal static int CliRead(Cli.Request r,string home,CliGate.Route route) {
        var started = DateTime.UtcNow;
        int code;
        try {
            code = route == CliGate.Route.Info ? CliInfo.Run(r,home) : CliInfo.Change(r,home);
        } catch (Exception ex) { code = CliFailure(r,ex); }
        Cli.Flush();
        if (r.Agent && CliGate.Of(r) != CliGate.Access.Public) AgentStore.Audit(home,"agent",r.Command + (r.Sub != null ? " " + r.Sub : ""),AgentStore.ArgsOf(r),null,code,(DateTime.UtcNow - started).TotalSeconds);
        return code;
    }
    static string CliLanguage() {
        try { return Locale.At(Path.Combine(Product.Roaming,"Indica")).Code == "fr" ? "fr" : "en"; }
        catch (Exception e) { if (Diagnostics.Unavailable(e)) return "en"; throw; }
    }
    internal const int RenderThreadFailure = unchecked((int)0x88980406), OutOfVideoMemory = unchecked((int)0x8876017C),
        CompositionOff = unchecked((int)0x80263001);
    internal static bool FrameSkipped(Exception ex,Action<string> log) {
        if (ex == null || ex.HResult != CompositionOff) return false;
        log("Window frame skipped: Windows had no desktop composition at that moment (0x80263001), as when the graphics driver starts again");
        return true;
    }
    internal static bool RenderLost(Exception ex) {
        for (var e = ex; e != null; e = e.InnerException) {
            if (e.HResult == RenderThreadFailure || e.HResult == OutOfVideoMemory || (e.Message != null && e.Message.IndexOf("UCEERR_RENDERTHREADFAILURE",StringComparison.Ordinal) >= 0)) return true;
            if (PartitionDied(SiteOf(e),e.StackTrace)) return true;
            var all = e as AggregateException;
            if (all != null && all.InnerExceptions.Any(RenderLost)) return true;
        }
        return false;
    }
    internal static bool PartitionDied(string site,string trace) {
        return site == "NotifyPartitionIsZombie" || (trace != null && trace.IndexOf("MediaContext.NotifyPartitionIsZombie",StringComparison.Ordinal) >= 0);
    }
    static string SiteOf(Exception e) {
        try { var site = e.TargetSite; return site == null ? null : site.Name; } catch (Exception) { return null; }
    }
    internal static string LossCause(Exception ex) {
        for (var e = ex; e != null; e = e.InnerException) {
            if (e.HResult == OutOfVideoMemory) return "out of video memory, 0x8876017C";
            if (e is OutOfMemoryException) return "out of memory: " + e.Message;
        }
        return "UCEERR_RENDERTHREADFAILURE, 0x88980406, the card's driver was reset";
    }
    internal static bool WindowFailure(Exception ex,List<DateTime> failures,List<DateTime> renderLosses,Action<Exception> offer,Action<string> log,DateTime now,Action redraw = null,
            Action lost = null,Func<Exception,bool> inPage = null) {
        if (RenderLost(ex)) {
            renderLosses.Add(now); renderLosses.RemoveAll(t => now - t > TimeSpan.FromSeconds(10));
            if (renderLosses.Count < 5) {
                bool first = System.Windows.Media.RenderOptions.ProcessRenderMode != System.Windows.Interop.RenderMode.SoftwareOnly;
                System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
                if (log != null) log(first ? "Window drawing lost (" + LossCause(ex) + "): drawn by the processor" + (lost != null ? ", the launcher reopens itself" : " until the launcher closes")
                    : "Window drawing lost again (" + LossCause(ex) + "): already drawn by the processor");
                if (redraw != null) try { redraw(); } catch (Exception e) { if (log != null) log("Redraw after the lost drawing failed: " + e.GetType().Name + ": " + e.Message); }
                if (lost != null) try { lost(); } catch (Exception e) { if (log != null) log("Reopening after the lost drawing failed: " + e.GetType().Name + ": " + e.Message); }
                return true;
            }
        }
        failures.Add(now); failures.RemoveAll(t => now - t > TimeSpan.FromSeconds(10));
        if (failures.Count < 3 && inPage != null) {
            bool shown = false;
            try { shown = inPage(ex); } catch (Exception e) { if (log != null) log("The page's error could not be shown either: " + e.GetType().Name + ": " + e.Message); }
            if (shown) return true;
        }
        offer(ex);
        return failures.Count < 3;
    }
    static void RedrawBySoftware(Application app) {
        foreach (Window w in app.Windows) {
            var source = PresentationSource.FromVisual(w) as System.Windows.Interop.HwndSource;
            if (source != null && source.CompositionTarget != null) source.CompositionTarget.RenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
            w.InvalidateVisual();
        }
    }
    static void OfferCrash(Exception ex,string where,Locale locale) {
        string path = LogFiles.LauncherCrash(ex,where);
        try {
            string message = locale.T("launcherCrashed") + "\n\n" + (path != null ? locale.T("launcherCrashReport",Product.Shown(path)) : locale.Error(ex));
            bool open = GlassDialog.Show(null,Shell.SystemDark(),GlassDialog.Tone.Error,
                GlassDialog.Words.Of(message,path != null ? locale.T("featureYes") : locale.T("ok"),path != null ? locale.T("featureNo") : null));
            if (open && path != null) Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
        } catch (Exception) {}
    }
    internal static readonly string ConsentHome = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData,Environment.SpecialFolderOption.DoNotVerify),"Indica");
    internal static string RoamingHome { get { return Product.ProfileDir == null && !PortableMode.On ? ConsentHome : Path.Combine(Product.Roaming,"Indica"); } }
    static string ProbeHome(string folder) {
        if (FolderPath.Enabled) {
            try {
                string profile = Files.Names.Equals(Path.GetFileName(folder),"Indica") ? Path.GetDirectoryName(folder) : null;
                folder = FolderPath.Root(folder,profile);
                Files.NoLinks(Path.Combine(folder,"session.lock"));
            } catch (Exception e) {
                if (!FolderPath.Expected(e)) throw;
                var issue = FolderIssue.Describe(e,"settings",folder).Folder;
                throw new Problem("homeUnwritable",folder,issue.Reason) { Folder = issue };
            }
        }
        Files.Probe(folder,"homeUnwritable");
        return folder;
    }
    static string NearHome { get { string local = Product.Local; return String.IsNullOrEmpty(local) ? null : Path.Combine(local,"Indica","settings"); } }
    internal static string Home(string wanted,out string refused) {
        refused = null;
        if (Path.IsPathRooted(wanted)) {
            try { return ProbeHome(wanted); }
            catch (Problem p) { refused = (string)p.Args[1]; }
        } else refused = "%APPDATA%";
        foreach (var other in new[]{ NearHome, TempHome }) {
            if (other == null) continue;
            try { return ProbeHome(other); } catch (Problem) {}
        }
        throw HomeFailure(wanted,refused);
    }
    static Problem HomeFailure(string folder,string reason) {
        var failure = new Problem("homeUnwritable",folder,reason);
        if (FolderPath.Enabled && reason != null && reason.StartsWith("folder",StringComparison.Ordinal) &&
            reason.All(Char.IsLetter)) failure.Folder = new FolderIssue("settings",folder,reason);
        return failure;
    }
    internal static string[] LockFolders {
        get {
            var folders = new[]{ ConsentHome,
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData,Environment.SpecialFolderOption.DoNotVerify),"Indica","settings"),
                TempHome };
            return PortableMode.On ? new[]{ RoamingHome }.Concat(folders).ToArray() : folders;
        }
    }
    static string TempHome { get { return Path.Combine(Path.GetTempPath(),"Indica"); } }
    internal static string LockHome(string[] folders) {
        string reason = null;
        foreach (string folder in folders) {
            if (!Path.IsPathRooted(folder)) { if (reason == null) reason = "%APPDATA%"; continue; }
            try { return ProbeHome(folder); }
            catch (Problem p) { if (reason == null) reason = (string)p.Args[1]; }
        }
        throw HomeFailure(folders[0],reason);
    }
    internal static FileStream StartLock(string[] folders,out string folder) {
        folder = LockHome(folders);
        return Lock(folder,folders);
    }
    sealed class PairedLock : FileStream {
        readonly FileStream other;
        internal PairedLock(string file,FileStream other) : base(file,FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None) { this.other = other; }
        protected override void Dispose(bool disposing) {
            base.Dispose(disposing);
            if (disposing && other != null) other.Dispose();
        }
    }
    static FileStream Lock(string home,FileStream other = null) {
        try { return new PairedLock(Path.Combine(home,"session.lock"),other); }
        catch (IOException) { return null; }
    }
    static FileStream Seen(FileStream session) {
        try { Directory.CreateDirectory(TempHome); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return session; }
        FileStream both = null;
        try { both = Lock(TempHome,session); }
        catch (UnauthorizedAccessException) { return session; }
        if (both == null) session.Dispose();
        return both;
    }
    internal static FileStream Lock(string folder,string[] folders) {
        var session = Lock(folder);
        if (session != null && folders.Any(other => !Files.Names.Equals(other,folder) &&
            !(FolderPath.Enabled && Files.Names.Equals(Confined.FinalFolder(other),folder)) && ProfileFile.Held(other))) { session.Dispose(); return null; }
        return session != null && PortableMode.On && !Files.Names.Equals(folder,TempHome) ? Seen(session) : session;
    }
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool ShowWindow(IntPtr hwnd,int command);
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool IsIconic(IntPtr hwnd);
    static bool BringBack() {
        if (Product.TestHeadless) return false;
        try {
            var self = Process.GetCurrentProcess();
            foreach (var other in Process.GetProcessesByName(self.ProcessName)) {
                if (other.Id == self.Id || other.MainWindowHandle == IntPtr.Zero) continue;
                if (IsIconic(other.MainWindowHandle)) ShowWindow(other.MainWindowHandle,9);
                return SetForegroundWindow(other.MainWindowHandle);
            }
        } catch (Exception) {}
        return false;
    }
}
}
