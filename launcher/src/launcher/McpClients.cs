// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

namespace Coroq {
internal static class McpClients {
    internal sealed class Client {
        internal string Id, Name, Mode, File;
        internal bool Found, Installed;
    }
    internal static readonly string[] Ids = {"claude-desktop","claude-code","cursor","vscode","windsurf","codex","gemini","lmstudio","opencode","zed","continue","generic"};
    static List<Client> known;
    static bool reading;
    internal static List<Client> Known { get { return known; } }
    internal static Func<string[],Tuple<int,string,string>> CoroqProbe;
    static string Coroq() { return Path.Combine(Product.Base,"coroq-cli.exe"); }
    static string Quoted(string a) { return a.Length > 0 && a.IndexOfAny(new[]{' ','\t','"'}) < 0 ? a : "\"" + a.Replace("\"","\\\"") + "\""; }
    internal static Tuple<int,string,string> RunCoroq(string[] args) {
        if (CoroqProbe != null) return CoroqProbe(args);
        string exe = Coroq();
        if (!File.Exists(exe)) return Tuple.Create(-1,"","coroq-cli.exe is not beside the launcher");
        return Answer(exe,String.Join(" ",args.Select(Quoted)),20000);
    }
    internal static Tuple<int,string,string> Answer(string exe,string arguments,int limit) {
        var start = new ProcessStartInfo(exe,arguments) { UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true, RedirectStandardInput = true, WorkingDirectory = Product.Base };
        try {
            using (var p = Process.Start(start)) {
                p.StandardInput.Close();
                var said = new[]{ p.StandardOutput.ReadToEndAsync(),p.StandardError.ReadToEndAsync() };
                if (!p.WaitForExit(limit) || !Task.WaitAll(said,2000)) {
                    try { p.Kill(); } catch (InvalidOperationException) {} catch (System.ComponentModel.Win32Exception) {}
                    return Tuple.Create(-1,"","coroq-cli.exe did not answer");
                }
                return Tuple.Create(p.ExitCode,said[0].Result,said[1].Result);
            }
        } catch (Exception e) {
            if (!(e is System.ComponentModel.Win32Exception || e is InvalidOperationException || e is IOException)) throw;
            return Tuple.Create(-1,"",e.Message);
        }
    }
    static IEnumerable<Dictionary<string,object>> Lines(string text) {
        foreach (string line in (text ?? "").Replace("\r","").Split('\n')) {
            string t = line.Trim();
            if (!t.StartsWith("{",StringComparison.Ordinal)) continue;
            Dictionary<string,object> d = null;
            try { d = Files.Json.Deserialize<Dictionary<string,object>>(t); } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException)) throw; }
            if (d != null) yield return d;
        }
    }
    internal static List<Client> Read() {
        var said = RunCoroq(new[]{"mcp","--clients","--json"});
        var list = Lines(said.Item2).Where(d => d.Get("event") as string == "client").Select(d => new Client {
            Id = d.Get("id") as string, Name = d.Get("name") as string, Mode = d.Get("mode") as string ?? "print", File = d.Get("file") as string,
            Found = d.Get("found") is bool && (bool)d["found"], Installed = d.Get("installed") is bool && (bool)d["installed"] })
            .Where(c => c.Id != null && Ids.Contains(c.Id)).ToList();
        foreach (var c in list) if (c.Id == "generic") c.Name = null;
        if (list.Count == 0) list = new[]{"claude-desktop","claude-code","generic"}.Select(id => new Client { Id = id, Name = id == "claude-desktop" ? "Claude Desktop" : id == "claude-code" ? "Claude Code" : null, Mode = "print" }).ToList();
        return list;
    }
    internal static void Refresh(Action done) {
        if (reading) return;
        reading = true;
        Task.Run(() => {
            try { known = Read(); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; known = new List<Client>(); }
            finally { reading = false; }
            done();
        });
    }
    internal static void Forget() { known = null; }
    internal static string PrintConfig(string id) {
        var said = RunCoroq(new[]{"mcp","--print-config",id});
        return said.Item1 == 0 && !String.IsNullOrWhiteSpace(said.Item2) ? said.Item2.TrimEnd() : null;
    }
    internal static string Change(string id,bool install) {
        var said = RunCoroq(new[]{"mcp",install ? "--install" : "--uninstall",id,"--yes","--json"});
        if (said.Item1 == 0) return null;
        var error = Lines(said.Item2).Concat(Lines(said.Item3)).LastOrDefault(d => d.Get("message") is string);
        if (error != null) return (string)error["message"];
        string first = (said.Item3 ?? "").Replace("\r","").Split('\n').FirstOrDefault(l => l.Trim().Length > 0);
        return first != null ? first.Trim() : "code " + said.Item1;
    }
    internal static List<Client> Sample() {
        return new List<Client> {
            new Client { Id = "claude-desktop", Name = "Claude Desktop", Mode = "install", Found = true, Installed = true, File = @"%APPDATA%\Claude\claude_desktop_config.json" },
            new Client { Id = "claude-code", Name = "Claude Code", Mode = "install", Found = true, File = @"%USERPROFILE%\.claude.json" },
            new Client { Id = "cursor", Name = "Cursor", Mode = "install", Found = false, File = @"%USERPROFILE%\.cursor\mcp.json" },
            new Client { Id = "vscode", Name = "VS Code (Copilot)", Mode = "install", Found = true, File = @"%APPDATA%\Code\User\mcp.json" },
            new Client { Id = "codex", Name = "Codex CLI", Mode = "install", Found = false, File = @"%USERPROFILE%\.codex\config.toml" },
            new Client { Id = "opencode", Name = "OpenCode", Mode = "install", Found = true, File = @"%USERPROFILE%\.config\opencode\opencode.json" },
            new Client { Id = "zed", Name = "Zed", Mode = "print" },
            new Client { Id = "generic", Mode = "print" } };
    }
}
}
