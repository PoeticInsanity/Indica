// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    internal sealed class Crash {
        internal GameEntry Game;
        internal int Code;
        internal string Detail;
        internal TimeSpan Duration;
        internal int? EngineCode;
        internal string Cause, Summary, Engine, ReportPath, Log;
        internal int? ReportCode;
        internal string MfgFallback;
        internal string RouteFallback;
        internal string Fsr4Fallback;
        internal readonly List<string> Hints = new List<string>();
        internal int Pid;
        internal DateTime Started;
        internal WindowsEvents.Fault Fault;
        internal WindowsEvents.Fault Primary;
        internal DateTime? ReportTime;
        internal CrashRules.Rule Rule;
        internal bool ModsLoaded;
        internal void NoteMods(bool loaded) {
            ModsLoaded = loaded;
            if (loaded && !Hints.Contains(CrashRules.ModsHint)) Hints.Add(CrashRules.ModsHint);
        }
        int faultLooks;
        internal void LookForFault() {
            if (Fault == null && Pid > 0 && faultLooks < 2) {
                faultLooks++;
                Fault = WindowsEvents.FindFault(Pid,Started,Started + Duration);
            }
            FindRule();
        }
        internal void FindRule() { Rule = CrashRules.Match(Named,NamedFrames,OfThisRun ? States : null); }
        internal readonly List<string> Frames = new List<string>();
        internal readonly Dictionary<string,string> States = new Dictionary<string,string>(StringComparer.Ordinal);
        internal List<string> NamedFrames { get { return PrimaryApplies ? Frames : null; } }
        internal static readonly uint[] TerminalCodes = { 3, 0x40000015, 0xC0000409 };
        bool OfThisRun { get { return Started == default(DateTime) || (ReportTime.HasValue && ReportTime.Value >= Started.AddSeconds(-1)); } }
        internal bool EndsWith(uint exception) {
            if (!EngineCode.HasValue) return false;
            uint exit = (uint)EngineCode.Value;
            return Array.IndexOf(TerminalCodes,exit) >= 0 || exit == exception;
        }
        internal bool PrimaryApplies { get { return Primary != null && OfThisRun && EndsWith(Primary.Code); } }
        internal const int CallsMost = 12;
        internal string Calls { get { return NamedFrames == null || Frames.Count == 0 ? null : String.Join(" < ",Frames.Take(CallsMost)); } }
        internal WindowsEvents.Fault Named { get { return PrimaryApplies ? Primary : Fault; } }
        static readonly System.Text.RegularExpressions.Regex ExceptionLine = new System.Text.RegularExpressions.Regex(
            @"^0x([0-9a-f]{8})\b.*\sat\s+(\S+)\s*$",System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);
        static readonly System.Text.RegularExpressions.Regex Site = new System.Text.RegularExpressions.Regex(
            @"^([a-z0-9._-]{1,96})\+0x([0-9a-f]{1,16})$",System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);
        internal static WindowsEvents.Fault PrimaryFrom(string value) {
            var m = ExceptionLine.Match(value ?? "");
            if (!m.Success) return null;
            var fault = new WindowsEvents.Fault { Code = UInt32.Parse(m.Groups[1].Value,System.Globalization.NumberStyles.HexNumber,System.Globalization.CultureInfo.InvariantCulture) };
            var site = Site.Match(m.Groups[2].Value);
            if (site.Success) {
                fault.Module = site.Groups[1].Value;
                fault.Offset = UInt64.Parse(site.Groups[2].Value,System.Globalization.NumberStyles.HexNumber,System.Globalization.CultureInfo.InvariantCulture);
            }
            return fault;
        }
        internal void NoteAntiLag(JournalSession journal) {
            if (Product.Enabled("COROQ_ANTILAG_WARNING") && journal.AntiLagActive && ReasonKey == "reasonDeviceRemoved"
                && !Hints.Contains("anti-lag")) Hints.Add("anti-lag");
        }
        internal bool Frozen;
        internal bool BenchTeleport;
        internal const int BodyLines = 200;
        static readonly System.Text.RegularExpressions.Regex WatchdogAt = new System.Text.RegularExpressions.Regex(
            @"\b(?:" + ProductNames.Images + @")-image-[0-9a-f]+\.dll\+0x0*2215c35(?![0-9a-f])",System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);
        static readonly System.Text.RegularExpressions.Regex WriteAtNull = new System.Text.RegularExpressions.Regex(
            @"^\s+write at 0x0+(?![0-9a-f])",System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);
        static readonly System.Text.RegularExpressions.Regex FirstFrame = new System.Text.RegularExpressions.Regex(@"^\s+#0\s");
        internal static bool TitleWatchdog(TextReader reader) {
            string exception;
            return TitleWatchdog(reader,out exception);
        }
        internal static bool TitleWatchdog(TextReader reader,out string exception) {
            return TitleWatchdog(reader,out exception,null,null);
        }
        internal static bool TitleWatchdog(TextReader reader,out string exception,List<string> frames,Dictionary<string,string> states) {
            exception = null;
            string line, block = null;
            bool access = false, at = false, write = false, seen = false, stackDone = false;
            int stacks = 0;
            for (int n = 0; n < BodyLines && (line = reader.ReadLine()) != null; n++) {
                if (line.Trim().Length == 0) { block = null; continue; }
                if (!Char.IsWhiteSpace(line[0])) {
                    int colon = line.IndexOf(':');
                    block = colon > 0 ? line.Substring(0,colon).Trim().ToLowerInvariant() : null;
                    if (block == "backtrace") stacks++;
                    if (states != null && Array.IndexOf(CrashRules.States,block) >= 0 && !states.ContainsKey(block)) states[block] = line.Substring(colon + 1).Trim();
                    if (block != "exception") continue;
                    if (seen) { block = null; continue; }
                    seen = true;
                    string value = line.Substring(colon + 1).Trim();
                    exception = value;
                    access = value.StartsWith("0xC0000005",StringComparison.OrdinalIgnoreCase);
                    if (WatchdogAt.IsMatch(value)) at = true;
                    continue;
                }
                if (block == "exception" && WriteAtNull.IsMatch(line)) write = true;
                else if (block == "backtrace") {
                    if (FirstFrame.IsMatch(line) && WatchdogAt.IsMatch(line)) at = true;
                    if (stacks == 1 && !stackDone && !CrashRules.TakeFrame(frames,line)) stackDone = true;
                }
            }
            return access && at && write;
        }
        internal static bool AtTeleport(List<Benchmark.Event> events) {
            if (events == null || events.Count == 0) return false;
            var last = events[events.Count - 1];
            return last.Kind == "setup" && last.Name == "teleport";
        }
        internal string Status {
            get {
                if (EngineCode.HasValue) return Journal.Hex(EngineCode.Value);
                var m = System.Text.RegularExpressions.Regex.Match(Detail ?? "",@"0x[0-9A-Fa-f]{8}\b");
                return m.Success ? "0x" + m.Value.Substring(2).ToUpperInvariant() : Code.ToString(System.Globalization.CultureInfo.InvariantCulture);
            }
        }
        internal string ReasonKey { get { return Frozen ? "reasonFrozen" : Journal.ReasonOf(Cause) ?? Journal.ReasonFor(EngineCode,Code); } }
        internal string Explained { get { return Frozen ? null : Summary; } }
        internal string AloneKey { get { string key = ReasonKey; return key == "reasonDeviceRemoved" ? "reasonDeviceRemovedCode" : key; } }
        internal string LineWords {
            get {
                string key = ReasonKey;
                if (Explained != null && key != "reasonDeviceRemoved") return Explained;
                if (key == "reasonOther" || key == "reasonError") return null;
                return new Locale("en").T(key,Status).TrimEnd('.');
            }
        }
        internal string NoteKey { get { return Frozen && BenchTeleport ? "crashBenchTeleport" : null; } }
        internal bool Unsupported { get { return ReasonKey == "reasonUnsupported"; } }
    }
    void FindCrashReport(Crash crash,DateTime started,JournalSession journal) {
        try {
            string path = null;
            if (journal != null)
                foreach (var line in journal.Lines.AsEnumerable().Reverse().Take(400)) {
                    int at = line.Text.IndexOf("crash report: ",StringComparison.OrdinalIgnoreCase);
                    if (at >= 0) { path = line.Text.Substring(at + 14).Trim().Trim('"'); break; }
                }
            if (path == null || !File.Exists(path)) {
                path = null;
                if (Directory.Exists(home)) {
                    var newest = new DirectoryInfo(home).GetFiles("crash-*.txt").Where(f => f.LastWriteTimeUtc >= started.AddSeconds(-5))
                        .OrderByDescending(f => f.LastWriteTimeUtc).FirstOrDefault();
                    if (newest != null) path = newest.FullName;
                }
            }
            if (path == null) return;
            crash.ReportPath = path;
            using (var reader = new StreamReader(new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete),Encoding.UTF8))
                ReadReport(crash,reader);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
    internal static void ReadReport(Crash crash,TextReader reader) {
        ReadHead(crash,reader);
        string exception;
        crash.Frames.Clear(); crash.States.Clear();
        crash.Frozen = Crash.TitleWatchdog(reader,out exception,crash.Frames,crash.States);
        crash.Primary = CrashRules.Finder(Crash.PrimaryFrom(exception),crash.Frames);
        crash.FindRule();
    }
    internal static readonly string[] KnownHints = {"nvidia-capture","pagefile","heap-guard"};
    internal static void ReadHead(Crash crash,TextReader reader) {
        string line;
        for (int n = 0; n < 40 && (line = reader.ReadLine()) != null && line.Trim().Length > 0; n++) {
            int colon = line.IndexOf(':');
            if (colon <= 0) continue;
            string key = line.Substring(0,colon).Trim().ToLowerInvariant(), value = line.Substring(colon + 1).Trim();
            if (value.Length > 300) value = value.Substring(0,300);
            if (key == "cause") crash.Cause = value.ToLowerInvariant();
            else if (key == "code") {
                uint code;
                if (value.StartsWith("0x",StringComparison.OrdinalIgnoreCase) && UInt32.TryParse(value.Substring(2),System.Globalization.NumberStyles.HexNumber,System.Globalization.CultureInfo.InvariantCulture,out code)) crash.ReportCode = unchecked((int)code);
            }
            else if (key == "summary") crash.Summary = value;
            else if (key == "engine") crash.Engine = value;
            else if (key == "time") {
                DateTime at;
                if (DateTime.TryParseExact(value,"yyyy-MM-dd'T'HH:mm:ss'Z'",System.Globalization.CultureInfo.InvariantCulture,
                    System.Globalization.DateTimeStyles.AssumeUniversal | System.Globalization.DateTimeStyles.AdjustToUniversal,out at)) crash.ReportTime = at;
            }
            else if (key == "hint") {
                string hint = value.ToLowerInvariant();
                if (KnownHints.Contains(hint) && !crash.Hints.Contains(hint)) crash.Hints.Add(hint);
            }
        }
    }
    void MfgFallBack(Crash crash,string titleHome,bool on,bool forced,JournalSession journal,DateTime started) {
        var gpu = hardware == null ? null : hardware.Preferred;
        if (gpu != null && DlssFgRtx2030.Card(null,gpu.RtxSeries)) return;
        string cause = MfgUnlocker.FallbackCause(true,on,forced,journal.MfgAsked,journal.SceneAt,started + crash.Duration);
        if (cause == null) return;
        try {
            if (!MfgUnlocker.TurnOff(titleHome,crash.Game,crash.EngineCode ?? crash.Code,crash.Status,cause,crash.ReportPath,home,DateTime.UtcNow)) return;
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"MFG Unlocker could not be turned off after the stop: " + e.Message);
            return;
        } finally { SharedWritten(); }
        crash.MfgFallback = cause;
        Persist();
    }
    void RouteFallBack(Crash crash,string titleHome,bool on,bool forced,JournalSession journal,DateTime started) {
        string cause = DlssFgRtx2030.FallbackCause(true,on,forced,journal.RouteTaken,journal.SceneAt,started + crash.Duration);
        if (cause == null) return;
        try {
            if (!DlssFgRtx2030.TurnOff(titleHome,crash.Game,crash.EngineCode ?? crash.Code,crash.Status,cause,crash.ReportPath,home,DateTime.UtcNow)) return;
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"DLSS frame generation on an RTX 20 or 30 could not be turned off after the stop: " + e.Message);
            return;
        } finally { SharedWritten(); }
        crash.RouteFallback = cause;
        Persist();
    }
    string CrashText(Crash crash) {
        var text = new StringBuilder();
        text.Append(locale.Listed(ProductNames.Product + " " + Product.Version,crash.Engine ?? T("engineShort",EngineVersion),crash.Game != null ? ConsoleName(crash.Game.console) : null));
        text.Append('\n').Append(T("crashCopyLine",Duration(crash.Duration.TotalSeconds),Lowered(T(crash.ReasonKey,crash.Status))));
        text.Append('\n').Append(T("crashCopyCode",crash.Status));
        if (crash.NoteKey != null) text.Append('\n').Append(T(crash.NoteKey));
        if (crash.Explained != null) text.Append('\n').Append(crash.Explained);
        var named = crash.Named;
        if (named != null && named.Module != null) text.Append('\n').Append("module: ").Append(named.Line);
        else if (named != null && crash.PrimaryApplies) text.Append('\n').Append("exception: 0x").Append(named.Code.ToString("X8",System.Globalization.CultureInfo.InvariantCulture));
        if (crash.Calls != null) text.Append('\n').Append("calls: ").Append(crash.Calls);
        if (crash.Rule != null) text.Append('\n').Append("likely: ").Append(crash.Rule.Id);
        foreach (string hint in crash.Hints) text.Append('\n').Append("hint: ").Append(hint);
        return text.ToString();
    }
    string Lowered(string s) { return String.IsNullOrEmpty(s) ? s : s.TrimEnd('.'); }
    string Capital(string s) { return String.IsNullOrEmpty(s) ? s : s.Substring(0,1).ToUpper(locale.Culture) + s.Substring(1); }

    string[] LogTail(Crash crash,int lines) {
        if (demo) return crash != null && crash.Unsupported ? Demo.UnsupportedTail : Demo.LogTail;
        string path = crash == null || crash.Log == null ? Path.Combine(home,"session.log") : crash.Log;
        try {
            if (path.Length > 0 && File.Exists(path)) {
                using (var stream = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete)) {
                    long start = Math.Max(0,stream.Length - 16384);
                    stream.Position = start;
                    var bytes = new byte[stream.Length - start];
                    int read = 0, n;
                    while (read < bytes.Length && (n = stream.Read(bytes,read,bytes.Length - read)) > 0) read += n;
                    var text = Encoding.UTF8.GetString(bytes,0,read).Replace("\r","");
                    var all = text.Split('\n').Where(l => l.Trim().Length > 0).ToArray();
                    if (start > 0 && all.Length > 0) all = all.Skip(1).ToArray();
                    if (all.Length > 0) return all.Skip(Math.Max(0,all.Length - lines)).ToArray();
                }
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (crash != null && !String.IsNullOrWhiteSpace(crash.Detail))
            return crash.Detail.Replace("\r","").Split('\n').Where(l => l.Trim().Length > 0).Reverse().Take(lines).Reverse().ToArray();
        return new string[0];
    }

    static string Quote(string s) { return "\"" + s + "\""; }
    Panel reportResult;
    void ShowReport(Crash crash,bool problem = false) {
        if (crash != null) BuildStopped(crash);
        else OpenReport(null,problem);
    }
    void ReportStop(Crash crash) { OpenReport(crash,false); }
    void SayDamage(GameEntry g,string data,int pid,DateTime started) {
        string module = CrashLog.Damaged(data,pid,started);
        if (module != null) Toast(T("damageTitle"),T("damageFound",module.Length == 0 || CrashRules.IsTheGame(module) ? g.Title : module),"error",Btn(T("reportIssue"),delegate { OpenReport(null,true,"crash"); },"Button"),true);
    }
    bool reportOpening;
    async void OpenReport(Crash crash,bool problem,string also = null) {
        if (reportOpening) return;
        if (demo) { BuildReport(crash,new Dictionary<string,int> { {"engine",2}, {"benchmark",4}, {"crash",1}, {"shaders",2}, {"launcher",1}, {"system",1} },problem); return; }
        Dictionary<string,int> counts;
        var p = prefs;
        reportOpening = true;
        try { counts = await Task.Run(() => Diagnostics.Available(home,p)); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            counts = Diagnostics.Parts.Names.ToDictionary(n => n,n => n == "system" ? 1 : 0);
        } finally { reportOpening = false; }
        BuildReport(crash,counts,problem,also);
    }
    static readonly string[] ProblemParts = {"engine","shaders","launcher","system"};
    string PcCheckText() {
        var saved = locale;
        try {
            locale = new Locale("en");
            var text = new StringBuilder();
            foreach (var c in HardwareChecks())
                text.Append(c.State).Append("  ").Append(c.Label).Append(": ").Append(c.Value).Append(String.IsNullOrEmpty(c.Advice) ? "" : "  · " + c.Advice).Append('\n');
            string fit = FitLine();
            if (fit != null) text.Append(fit).Append('\n');
            if (pcFacts != null) text.Append('\n').Append(PcReadiness.Report(pcFacts,CheckedGameFolder,CheckedCache));
            return text.ToString();
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
        finally { locale = saved; }
    }
    void BuildReport(Crash crash,Dictionary<string,int> counts,bool problem = false,string also = null) {
        problem = problem && crash == null;
        bool told = problem || crash != null;
        var sheet = OpenSheet(T(told ? "reportIssue" : "exportDiagnostics"),null,620);
        TextBox words = null;
        if (told) {
            words = ReportField(T("reportWhat"),"",78,150); words.MaxLength = Diagnostics.SaidMost;
            sheet.Body.Children.Add(FieldFrame(words,new Thickness(0,16,0,0),T("reportWhat")));
        }
        var parts = new Diagnostics.Parts();
        var list = new StackPanel { Margin = new Thickness(-16,14,-10,0) };
        TextBox preview = null;
        bool reading = false;
        string pc = null;
        Action read = delegate { if (reading) preview.Text = PreviewText(crash,parts,pc,words == null ? null : words.Text); };
        if (words != null) words.TextChanged += delegate { read(); };
        foreach (var part in Diagnostics.Parts.Names) {
            int count = counts.ContainsKey(part) ? counts[part] : 0;
            if (count == 0) { parts.Included.Remove(part); if (part == "benchmark") continue; }
            bool on = count > 0 && (!problem || part == also || ProblemParts.Contains(part));
            if (!on) parts.Included.Remove(part);
            string name = part;
            Entry(list,T("part_" + part),Switch(T("part_" + part),on,count > 0,v => { if (v) parts.Included.Add(name); else parts.Included.Remove(name); read(); }),
                count == 0 ? T("partNone") : part == "crash" ? T("partCrash",count) : T("partHint_" + part));
        }
        sheet.Body.Children.Add(list);
        StackPanel text = null;
        text = Fold(list,T("reportPreview"),false,on => {
            reading = on;
            if (on && preview == null) { pc = demo ? null : PcCheckText(); preview = PreviewBlock(text); }
            read();
        });
        foreach (string key in new[]{ "reportNothingSent","reportPrivacy" }) {
            var line = Words(T(key),13,19,P(key == "reportPrivacy" ? "Muted" : "Ink"),400,true); line.Margin = new Thickness(0,key == "reportPrivacy" ? 4 : 12,0,0);
            sheet.Body.Children.Add(line);
        }
        var result = new StackPanel { Margin = new Thickness(0,14,0,0) };
        sheet.Body.Children.Add(result);
        reportResult = result;
        Button save = null;
        save = Btn(T("saveReport"),delegate {
            if (demo) return;
            string folder = FolderPicker.Show(this,T("saveReport"),Diagnostics.Desktop);
            if (folder == null) return;
            SaveReport(folder,parts,save,result,words == null ? null : words.Text);
        },"Primary");
        sheet.Foot(DocsButton("crash-reports"),Btn(T("close"),delegate { sheet.Close(); },"Ghost"),save);
    }
    TextBox ReportField(string name,string text,double least,double most) {
        var box = new TextBox { Text = text, AcceptsReturn = true, BorderThickness = new Thickness(0), Background = Brushes.Transparent, Foreground = P("Ink"), CaretBrush = P("Ink"),
            SelectionBrush = P("AccentLine"), FontSize = 14, TextWrapping = TextWrapping.Wrap, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto, MinHeight = least, MaxHeight = most, FocusVisualStyle = null };
        AutomationProperties.SetName(box,name);
        return box;
    }
    Border FieldFrame(TextBox box,Thickness margin,string hint = null) {
        var inside = new Grid();
        if (hint != null) {
            var said = Words(hint,14,19,P("Faint"),400,true); said.Margin = new Thickness(3,0,3,0); said.IsHitTestVisible = false; said.VerticalAlignment = VerticalAlignment.Top;
            box.TextChanged += delegate { said.Visibility = box.Text.Length == 0 ? Visibility.Visible : Visibility.Hidden; };
            inside.Children.Add(said);
        }
        inside.Children.Add(box);
        var frame = new Border { CornerRadius = Theme.Round("field"), Background = P("Field"), BorderBrush = P("Edge"), BorderThickness = new Thickness(1), Padding = new Thickness(11,9,8,9), Margin = margin, Child = inside };
        box.GotKeyboardFocus += delegate { frame.BorderBrush = P("Focus"); };
        box.LostKeyboardFocus += delegate { frame.BorderBrush = P("Edge"); };
        return frame;
    }
    TextBox PreviewBlock(Panel block) {
        var hint = Words(T("reportPreviewHint"),13,19,P("Muted"),400,true); hint.Margin = new Thickness(0,0,10,8); block.Children.Add(hint);
        var text = ReportField(T("reportPreview"),"",120,240); text.FontFamily = Mono; text.FontSize = 11.5;
        block.Children.Add(FieldFrame(text,new Thickness(0,0,10,0)));
        var copy = RowButton(T("reportCopy"),delegate {
            try { Clipboard.SetText(text.Text); Say(T("reportCopied")); }
            catch (System.Runtime.InteropServices.ExternalException) { Say(T("pathNotCopied"),"Danger"); }
        },"Button","copy");
        copy.HorizontalAlignment = HorizontalAlignment.Left; copy.Margin = new Thickness(0,10,0,8);
        block.Children.Add(copy);
        return text;
    }
    string PreviewText(Crash crash,Diagnostics.Parts parts,string checks,string said) {
        var privacy = demo ? new DiagnosticPrivacy(null,"player","desktop") : RunNote.Privacy();
        var lines = new List<string>();
        if (!String.IsNullOrWhiteSpace(said)) { lines.AddRange(said.Trim().Replace("\r","").Split('\n')); lines.Add(""); }
        if (crash != null) lines.AddRange(CrashText(crash).Split('\n'));
        else lines.Add(ProductNames.Product + " " + Product.Version + ", " + T("engineShort",EngineVersion));
        if (!String.IsNullOrEmpty(checks) && parts.Included.Contains("system")) { lines.Add(""); lines.AddRange(checks.TrimEnd('\n').Split('\n')); }
        var tail = parts.Included.Contains("engine") ? LogTail(crash,60) : new string[0];
        if (tail.Length > 0) { lines.Add(""); lines.Add(T("crashLog")); lines.AddRange(tail); }
        return String.Join("\n",lines.Select(l => privacy.Line(l)));
    }
    async void SaveReport(string folder,Diagnostics.Parts parts,Button save,Panel result,string said) {
        save.IsEnabled = false;
        ReportSays(result,T("savingReport"),"Muted");
        string path;
        try {
            var hw = hardware; bool night = dark; var loc = locale; var p = prefs;
            string checks = PcCheckText();
            var chosen = new Diagnostics.Parts(); chosen.Included.IntersectWith(parts.Included);
            parts = chosen;
            path = await Task.Run(() => {
                string made = null;
                Files.Into(folder,() => { made = Diagnostics.Export(home,p,folder,loc,night,chosen,hw,checks,said); });
                return made;
            });
        } catch (Exception ex) {
            ReportSays(result,locale.Error(ex),"Danger");
            save.IsEnabled = true;
            return;
        }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Diagnostics report saved with " + String.Join(",",parts.Included.OrderBy(n => n)));
        if (parts.Has("logs/gpu-markers.txt")) Guard(delegate { GpuMarkers.Archive(home,DateTime.UtcNow); });
        save.IsEnabled = true;
        ReportSaved(result,path);
    }
    void ReportSays(Panel result,string text,string ink) {
        result.Children.Clear();
        result.Children.Add(Words(text,13.5,19,P(ink),400,true));
    }
    void ReportSaved(Panel result,string path) {
        result.Children.Clear();
        var show = RowButton(T("showFile"),delegate {
            if (demo) return;
            Process.Start(new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),"explorer.exe"),"/select," + Quote(path)) { UseShellExecute = false });
        },"Button","folder-open");
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(Words(T("reportSaved"),14,20,P("Ink"),600,true));
        var where = Words(Product.Shown(path),12,17,P("Muted"),400,true); where.FontFamily = Mono; words.Children.Add(where);
        var box = Band("OkSoft",new Thickness(16,10,10,10),new SideRow(words,show));
        AutomationProperties.SetName(box,T("reportSaved") + ", " + path);
        result.Children.Add(box);
        if (result.IsLoaded) box.BringIntoView();
    }
}
}
