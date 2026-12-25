// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly int[] AgentGames = {6,12,18,24}, AgentMinutes = {30,45,60,90}, AgentSeconds = {60,120,180,300};
    internal static readonly string[] AgentFamilyKeys = {"read","settings","prep","bench","game","saves","mods"};
    bool AgentsOffered { get { return AgentPolicy.Available || (demo && AgentPolicy.McpEnabled); } }
    void AgentsSection(Panel panel) {
        var s = AgentPolicy.Of(prefs);
        bool on = prefs.agentOn;
        var allow = RowGroup(panel);
        SettingLine(allow,T("agentsAllow"),Switch(T("agentsAllow"),on,true,v => { AgentPolicy.Choose(prefs,v); Persist(); KeepFocus(RefreshSection); }),T("agentsAllowHint"));

        var may = RowGroup(panel,T("agentsFamilies"));
        foreach (string family in AgentFamilyKeys) {
            string f = family;
            string key = "agentsFamily" + Char.ToUpperInvariant(f[0]) + f.Substring(1);
            SettingLine(may,T(key),Switch(T(key),prefs.agentOff == null || !prefs.agentOff.Contains(f),on,v => {
                var off = new List<string>(prefs.agentOff ?? new List<string>());
                off.Remove(f);
                if (!v) off.Add(f);
                prefs.agentOff = AgentPolicy.CleanFamilies(off); Persist();
            }));
        }
        SettingLine(may,T("agentsReadsFree"),Switch(T("agentsReadsFree"),!prefs.agentAskReads,on,v => { prefs.agentAskReads = !v; Persist(); }),T("agentsReadsFreeHint"));
        SettingLine(may,T("agentsShots"),Switch(T("agentsShots"),prefs.agentShots,on,v => { prefs.agentShots = v; Persist(); }),T("agentsShotsHint"));

        var limits = RowGroup(panel,T("agentsLimits"));
        int seconds = Array.IndexOf(AgentSeconds,s.Consent), games = Array.IndexOf(AgentGames,s.Games), minutes = Array.IndexOf(AgentMinutes,s.Minutes);
        SettingLine(limits,T("agentsConsentTime"),Dropdown(T("agentsConsentTime"),AgentSeconds.Select(n => T("agentsSeconds",n.ToString(locale.Culture))).ToArray(),
            seconds < 0 ? 1 : seconds,i => { prefs.agentConsent = AgentSeconds[i]; Persist(); },ControlColumn,on));
        SettingLine(limits,T("agentsGames"),Dropdown(T("agentsGames"),AgentGames.Select(n => n.ToString(locale.Culture)).ToArray(),
            games < 0 ? AgentGames.Length - 1 : games,i => { prefs.agentGames = AgentGames[i]; Persist(); },ControlColumn,on));
        SettingLine(limits,T("agentsMinutes"),Dropdown(T("agentsMinutes"),AgentMinutes.Select(n => n.ToString(locale.Culture)).ToArray(),
            minutes < 0 ? AgentMinutes.Length - 1 : minutes,i => { prefs.agentMinutes = AgentMinutes[i]; Persist(); },ControlColumn,on));

        var tools = RowGroup(panel,T("agentsConnect"));
        var clients = demo ? McpClients.Sample() : McpClients.Known;
        if (clients == null) {
            PlainLine(tools,T("agentsClientsLoading"));
            McpClients.Refresh(delegate { Dispatcher.BeginInvoke(new Action(delegate { if (page == "settings" && section == "agents") Guard(RefreshSection); })); });
        } else foreach (var client in clients) ClientRow(tools,client);
        var guide = GuidePath("mcp") == null ? null : RowButton(T("agentsDocs"),delegate { OpenGuide(GuidePath("mcp")); });
        SettingLine(tools,T("agentsServer"),guide,T("agentsConnectHint"));

        var said = RowGroup(panel,T("agentsLog"));
        var lines = (demo ? DemoAudit() : AgentStore.AuditTail(home,40)).Where(l => !Own(l.Get("command") as string)).Take(8).ToList();
        if (lines.Count == 0) PlainLine(said,T("agentsLogEmpty"));
        else said.Children.Add(AuditTable(lines));
        said.Children.Add(new Flow(new[]{ RowButton(T("agentsLogFolder"),delegate { if (!demo) { Directory.CreateDirectory(AgentStore.Agent(home)); Reveal(AgentStore.Agent(home)); } },"Button","folder-open") })
            { Margin = new Thickness(16,10,10,0) });
    }
    UIElement AuditTable(List<Dictionary<string,object>> lines) {
        var told = new List<string[]>();
        foreach (var line in lines) {
            DateTime at;
            string when = DateTime.TryParse(line.Get("at") as string,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out at)
                ? locale.RunDate(at,Now.ToLocalTime()) : "";
            string command = line.Get("command") as string ?? "", asked = AuditFamily(command,line.Get("args") as string);
            string consent = line.Get("consent") as string, code = Convert.ToString(line.Get("code"),CultureInfo.InvariantCulture);
            string answer = consent != null ? T(consent == "granted" ? "agentsConsentGranted" : consent == "timeout" ? "agentsConsentTimeout" : "agentsConsentRefused")
                : code == "0" ? T("agentsDone") : T("agentsCode",code);
            told.Add(new[]{ when,asked,command,answer });
        }
        Func<int,string,double,double> fit = (at,title,most) => Math.Min(most,14 + told.Select(t => t[at]).Concat(new[]{ title }).Max(s => {
            var words = Words(s,13.5,18,P("Ink")); words.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity));
            return Math.Ceiling(words.DesiredSize.Width);
        }));
        var table = Table(new KitColumn(T("agentsWhen"),fit(0,T("agentsWhen"),160)),new KitColumn(T("agentsAsked")),new KitColumn(T("agentsAnswer"),fit(3,T("agentsAnswer"),150)));
        foreach (var t in told) {
            var row = table.Add(t[0],t[1] == null ? (object)t[2] : TwoLines(t[1],t[2]),t[3]);
            AutomationProperties.SetName(row.Host,t[0] + ", " + (t[1] ?? t[2]) + ", " + t[3]);
        }
        table.View.Margin = new Thickness(4,0,10,0);
        return table.View;
    }
    static bool Own(string command) { return command == "yield" || command == "job end"; }
    string AuditFamily(string command,string args) {
        var words = (command + " " + args).Split(new[]{' '},StringSplitOptions.RemoveEmptyEntries);
        if (words.Length == 0) return null;
        string family = CliGate.FamilyOf(new Cli.Request { Command = words[0], Sub = command.Contains(" ") && words[1][0] != '-' ? words[1] : null,
            DryRun = words.Contains("--dry-run"), Apply = words.Contains("--apply") });
        return family == null ? null : T(family == "captures" ? "agentsShots" : "agentsFamily" + Char.ToUpperInvariant(family[0]) + family.Substring(1));
    }
    StackPanel TwoLines(string said,string raw) {
        var both = new StackPanel();
        var over = Words(said,13.5,18,P("Ink"),400,true); over.Margin = new Thickness(0,5,0,0);
        both.Children.Add(over);
        var under = Words(raw,12,16,P("Muted")); under.FontFamily = Mono; under.Margin = new Thickness(0,0,0,5);
        both.Children.Add(under);
        return both;
    }
    void ClientRow(Panel list,McpClients.Client c) {
        string name = c.Name ?? T("agentsCopyGeneric"), status = null;
        Button act = null;
        if (c.Mode != "install") {
            status = T("agentsClientPrint");
            act = RowButton(T("agentsCopyConfig"),delegate { CopyConfig(c.Id); },"Button","copy");
        } else if (c.Installed) { status = T("agentsClientInstalled"); act = RowButton(T("agentsRemove"),delegate { ClientChange(c,false); }); }
        else if (c.Found) act = RowButton(T("agentsInstall"),delegate { ClientChange(c,true); });
        else status = T("agentsClientMissing");
        SettingLine(list,name,act,status);
    }
    bool copying;
    void CopyConfig(string id) {
        if (demo || copying) return;
        copying = true;
        System.Threading.Tasks.Task.Run(() => McpClients.PrintConfig(id)).ContinueWith(t => Dispatcher.BeginInvoke(new Action(delegate {
            copying = false;
            Guard(delegate {
                string text = (t.IsFaulted ? null : t.Result) ?? McpConfig(id,Path.Combine(Product.Base,"coroq-cli.exe"));
                try { if (CopyProbe != null) CopyProbe(text); else Clipboard.SetText(text); }
                catch (System.Runtime.InteropServices.ExternalException) { Toast(T("pathNotCopied"),null,"error"); return; }
                Say(T("agentsCopied"));
            });
        })));
    }
    void ClientChange(McpClients.Client c,bool install) {
        if (demo) return;
        string file = c.File ?? "";
        Ask(T(install ? "agentsInstallAsk" : "agentsRemoveAsk",c.Name),T(install ? "agentsInstallAskBody" : "agentsRemoveAskBody",file),T(install ? "agentsInstall" : "agentsRemove"),delegate {
            System.Threading.Tasks.Task.Run(() => McpClients.Change(c.Id,install)).ContinueWith(t => Dispatcher.BeginInvoke(new Action(delegate {
                Guard(delegate {
                    string failure = t.IsFaulted ? t.Exception.GetBaseException().Message : t.Result;
                    if (failure == null) Toast(T(install ? "agentsInstalledToast" : "agentsRemovedToast",c.Name),null,"success");
                    else Toast(T("agentsClientFailed",c.Name,failure),null,"error");
                    McpClients.Forget();
                    if (page == "settings" && section == "agents") RefreshSection();
                });
            })));
        },!install);
    }
    static List<Dictionary<string,object>> DemoAudit() {
        return new List<Dictionary<string,object>> {
            new Dictionary<string,object> { {"at","2026-12-10T18:42:00Z"}, {"command","bench"}, {"consent","granted"}, {"code",0} },
            new Dictionary<string,object> { {"at","2026-12-10T18:40:00Z"}, {"command","results frames"}, {"code",0} },
            new Dictionary<string,object> { {"at","2026-12-10T18:12:00Z"}, {"command","bench"}, {"consent","refused"}, {"code",7} } };
    }
    internal static string McpConfig(string kind,string cli) {
        string quoted = Files.Json.Serialize(cli);
        if (kind == "claude-code") return "claude mcp add indica -- \"" + cli + "\" mcp";
        if (kind == "claude-desktop") return "{\n  \"mcpServers\": {\n    \"indica\": {\n      \"command\": " + quoted + ",\n      \"args\": [\"mcp\"]\n    }\n  }\n}";
        if (kind == "opencode") return "{\n  \"mcp\": {\n    \"servers\": {\n      \"indica\": {\n        \"type\": \"local\",\n        \"command\": [\n          " + quoted + ",\n          \"mcp\"\n        ]\n      }\n    }\n  }\n}";
        return "{\n  \"name\": \"indica\",\n  \"transport\": \"stdio\",\n  \"command\": " + quoted + ",\n  \"args\": [\"mcp\"]\n}";
    }

    DispatcherTimer holderTimer;
    string holderSaid;
    void SayHolderEvery() {
        if (demo || holderTimer != null) return;
        holderTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
        holderTimer.Tick += delegate { Guard(SayHolder); };
        holderTimer.Start();
        Guard(SayHolder);
        Closed += delegate { holderTimer.Stop(); AgentStore.ForgetHolder(home); };
    }
    void SayHolder() {
        string state = CliRun != null ? (CliRun.Agent ? "job" : CliRun.Command) : playing ? (bench != null ? "benchmark" : "playing") : warmGame != null ? "preparing" : "idle";
        var g = playing ? playGame : warmGame ?? current;
        string where = ReopenWhere();
        string said = state + "|" + (g != null ? g.Title : "") + "|" + where;
        if (said == holderSaid) return;
        holderSaid = said;
        AgentStore.SayHolder(home,CliRun != null ? "cli" : "window",state,g != null && state != "idle" ? g.Title : null,where);
    }

    void AgentRunRequested() {
        string request = AgentStore.Sub(home,AgentStore.RunRequest);
        if (!Confined.FileExists(home,request) || CliRun != null) return;
        try { Confined.Delete(home,request); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        string answer = playing || bench != null || working ? "window_busy" : warmGame != null ? "prep_running" : "yielded";
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"AI agent: a job asked for the launcher; the window " + (answer == "yielded" ? "steps aside" : "stays (" + answer + ")"));
        SayHolder();
        try { Confined.WriteText(home,AgentStore.Sub(home,AgentStore.RunAnswer),answer); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (answer == "yielded") { ExitStatus = 0; Close(); }
    }

    internal void StopGameRequested() {
        string request = Path.Combine(home,CliChanges.StopGameRequest);
        if (!File.Exists(request)) return;
        try { File.Delete(request); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        if (!playing) return;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"A command stops the game: the player allowed it");
        stoppedByPlayer = true;
        StopSession();
    }
    internal string agentStopReason;
    internal bool agentStopped, agentReopen;
    void AgentStop(string reason) {
        if (agentStopped) return;
        agentStopped = true; agentStopReason = reason;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"AI agent: the job stops (" + (reason ?? "stop asked") + ")");
        stoppedByPlayer = true;
        if (bench != null) bench.Stopped = true;
        StopSession();
    }
    void OpenRequested() {
        string request = Path.Combine(home,AgentStore.OpenRequest);
        if (!File.Exists(request) || CliRun == null || !CliRun.Agent) return;
        try { File.Delete(request); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        agentReopen = true;
        if (AgentBanner.AskOpen(prefs.language,agentStep,agentSteps)) AgentStop("player_wants_to_play");
    }
    int agentStep, agentSteps;
    bool CliSteamRequested() {
        if (CliRun == null) return false;
        string request = Path.Combine(home,Product.SteamRequest);
        if (!File.Exists(request)) return true;
        Cli.Say("warning",new Dictionary<string,object> { {"message","a start from Steam: the player plays first, the command stops"}, {"reason_id","player_wants_to_play"} },
            "warning: a start from Steam: the player plays first, the command stops");
        AgentStop("player_wants_to_play");
        if (!playing && warmGame == null) CliEnd(Cli.Interrupted);
        else if (warmGame != null) { warmSkip = true; UpdateWarm(); }
        return true;
    }

    string GamesKey() {
        var gpu = hardware != null ? hardware.Preferred : null;
        string cache = null;
        try { cache = CacheKeeper.Recorded(prefs.ActiveCache); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return Product.Version + "|" + EngineVersion + "|" + (gpu != null ? gpu.driver : "") + "|" + cache;
    }
    void CountGame(GameEntry g,string console) {
        if (demo || g == null) return;
        string key = GamesKey();
        g.On(console,delegate {
            if (g.gamesKey != key) { g.gamesKey = key; g.gamesSincePrep = 0; }
            g.gamesSincePrep++;
        });
        Persist();
    }
    internal bool FirstAfterPrep(GameEntry g) { return g != null && (g.gamesSincePrep == 0 || g.gamesKey != GamesKey()); }

}
}
