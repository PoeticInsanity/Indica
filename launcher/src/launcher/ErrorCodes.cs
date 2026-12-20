// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;

namespace Coroq {
internal static class ErrorCodes {
    internal const string File = "error-codes.json";
    internal const string Format = "coroq-error-codes";
    static readonly string[] ByExit = {null,"failed","usage","missing","busy","stopped","refused","consent","quota"};
    static readonly string[] Generic = {null,"run","bad-argument","item","engine-running","asked","request","refused","local"};
    static readonly Dictionary<string,string> Motifs = new Dictionary<string,string> {
        {"consent_refused","refused"}, {"consent_timeout","timeout"}, {"window_busy","window"}, {"quota_local","local"}, {"quota_server","server"},
        {"no_job","job"}, {"not_found","item"}, {"intake_refused","intake"} };
    static Dictionary<string,object> doc;
    internal static Dictionary<string,object> Doc { get { if (doc == null) doc = Read(Resource()) ?? new Dictionary<string,object>(); return doc; } }
    internal static string Resource() {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(File)) {
            if (stream == null) return null;
            using (var reader = new StreamReader(stream,Encoding.UTF8)) return reader.ReadToEnd();
        }
    }
    internal static Dictionary<string,object> Read(string json) {
        if (String.IsNullOrEmpty(json)) return null;
        try {
            var d = Files.Json.Deserialize<Dictionary<string,object>>(json);
            return d != null && d.Get("format") as string == Format ? d : null;
        } catch (ArgumentException) { return null; } catch (InvalidOperationException) { return null; }
    }
    static Dictionary<string,object> Section(string name) { return Doc.Get(name) as Dictionary<string,object> ?? new Dictionary<string,object>(); }
    internal static Dictionary<string,object> Codes { get { return Section("codes"); } }
    internal static Dictionary<string,object> Families { get { return Section("families"); } }
    internal static Dictionary<string,object> Tools { get { return Section("tools"); } }
    internal static string Family(string code) {
        int dot = (code ?? "").IndexOf('.');
        return dot > 0 ? code.Substring(0,dot) : code;
    }
    internal static string FamilyOfExit(int exit) { return exit >= 1 && exit < ByExit.Length ? ByExit[exit] : "failed"; }
    internal static string Of(int exit,string reason) {
        string family = FamilyOfExit(exit), motif;
        if (reason == null) motif = exit >= 1 && exit < Generic.Length ? Generic[exit] : Generic[1];
        else if (!Motifs.TryGetValue(reason,out motif)) motif = reason.Replace('_','-');
        return family + "." + motif;
    }
    internal static string Fix(string code) {
        var known = Codes.Get(code ?? "") as Dictionary<string,object>;
        string fix = known == null ? null : known.Get("fix") as string;
        if (!String.IsNullOrEmpty(fix)) return fix;
        var family = Families.Get(Family(code) ?? "") as Dictionary<string,object>;
        return family == null ? null : family.Get("fix") as string;
    }
    internal static List<object> Listed() {
        var list = new List<object>();
        foreach (var pair in Codes) {
            var entry = pair.Value as Dictionary<string,object>;
            if (entry == null) continue;
            list.Add(new Dictionary<string,object> { {"code",pair.Key}, {"family",Family(pair.Key)}, {"exit",entry.Get("exit")} });
        }
        return list;
    }

    internal static string Sentence(string said) {
        said = (said ?? "").Trim();
        if (said.Length == 0) return said;
        if (said[0] >= 'a' && said[0] <= 'z' && !said.StartsWith("--",StringComparison.Ordinal)) said = Char.ToUpperInvariant(said[0]) + said.Substring(1);
        char last = said[said.Length - 1];
        return last == '.' || last == '?' || last == ')' || last == ':' ? said : said + ".";
    }
    internal static string Block(string code,string message,string fix,int exit,bool colour,bool terminal) {
        string red = colour ? "\u001b[31m" : "", cyan = colour ? "\u001b[36m" : "", bold = colour ? "\u001b[1m" : "", grey = colour ? "\u001b[90m" : "", reset = colour ? "\u001b[0m" : "";
        var b = new StringBuilder();
        b.Append(red).Append("error[").Append(code).Append(']').Append(reset).Append(": ").Append(Sentence(message).Replace("\r\n","\n").Replace("\n","\n  "));
        if (!String.IsNullOrEmpty(fix)) b.Append('\n').Append("  ").Append(cyan).Append("fix").Append(reset).Append("    ").Append(fix);
        b.Append('\n').Append("  ").Append(cyan).Append("more").Append(reset).Append("   ").Append(bold).Append("coroq-cli explain ").Append(code).Append(reset);
        if (terminal) b.Append('\n').Append(grey).Append("exit ").Append(exit).Append(" (").Append(Family(code)).Append(')').Append(reset);
        return b.ToString();
    }

    internal static string ColourChoice;
    static bool? consoleColour;
    internal static bool Colour(bool terminal) {
        string no = Environment.GetEnvironmentVariable("NO_COLOR");
        if (!String.IsNullOrEmpty(no) || ColourChoice == "never") return false;
        if (ColourChoice == "always") return true;
        if (!terminal) return false;
        if (!consoleColour.HasValue) consoleColour = VirtualTerminal();
        return consoleColour.Value;
    }
    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int which);
    [DllImport("kernel32.dll")] static extern bool GetConsoleMode(IntPtr console,out uint mode);
    [DllImport("kernel32.dll")] static extern bool SetConsoleMode(IntPtr console,uint mode);
    static bool VirtualTerminal() {
        try {
            IntPtr handle = GetStdHandle(-12);
            uint mode;
            if (handle == IntPtr.Zero || handle == new IntPtr(-1) || !GetConsoleMode(handle,out mode)) return false;
            return (mode & 4) != 0 || SetConsoleMode(handle,mode | 4);
        } catch (Exception e) { if (e is EntryPointNotFoundException || e is DllNotFoundException) return false; throw; }
    }
}
}
