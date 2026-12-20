// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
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
        var card = Card(panel,T("section_agents"),null);
        Row(card,T("agentsAllow"),T("agentsAllowHint"),Switch(T("agentsAllow"),on,true,v => { AgentPolicy.Choose(prefs,v); Persist(); RefreshSection(); }));
        Row(card,T("agentsReadsFree"),T("agentsReadsFreeHint"),Switch(T("agentsReadsFree"),!prefs.agentAskReads,on,v => { prefs.agentAskReads = !v; Persist(); }));
        int seconds = Array.IndexOf(AgentSeconds,s.Consent);
        Row(card,T("agentsConsentTime"),null,Segmented(T("agentsConsentTime"),AgentSeconds.Select(n => T("agentsSeconds",n.ToString(CultureInfo.CurrentCulture))).ToArray(),
            seconds < 0 ? 1 : seconds,i => { prefs.agentConsent = AgentSeconds[i]; Persist(); },on));
        int games = Array.IndexOf(AgentGames,s.Games), minutes = Array.IndexOf(AgentMinutes,s.Minutes);
        Row(card,T("agentsGames"),null,Segmented(T("agentsGames"),AgentGames.Select(n => n.ToString(CultureInfo.CurrentCulture)).ToArray(),games < 0 ? AgentGames.Length - 1 : games,
            i => { prefs.agentGames = AgentGames[i]; Persist(); },on));
        Row(card,T("agentsMinutes"),null,Segmented(T("agentsMinutes"),AgentMinutes.Select(n => n.ToString(CultureInfo.CurrentCulture)).ToArray(),minutes < 0 ? AgentMinutes.Length - 1 : minutes,
            i => { prefs.agentMinutes = AgentMinutes[i]; Persist(); },on));

        var allowed = Card(panel,T("agentsFamilies"),T("agentsFamiliesHint"));
        foreach (string family in AgentFamilyKeys) {
            string f = family;
            string key = "agentsFamily" + Char.ToUpperInvariant(f[0]) + f.Substring(1);
            Row(allowed,T(key),null,Switch(T(key),prefs.agentOff == null || !prefs.agentOff.Contains(f),on,v => {
                var off = new List<string>(prefs.agentOff ?? new List<string>());
                off.Remove(f);
                if (!v) off.Add(f);
                prefs.agentOff = AgentPolicy.CleanFamilies(off); Persist();
            }));
        }
        Row(allowed,T("agentsShots"),T("agentsShotsHint"),Switch(T("agentsShots"),prefs.agentShots,on,v => { prefs.agentShots = v; Persist(); }));

        var connect = Card(panel,T("agentsConnect"),T("agentsConnectHint"));
        connect.Children.Add(Value("coroq-cli.exe mcp"));
        var clients = demo ? McpClients.Sample() : McpClients.Known;
        if (clients == null) {
            var waiting = Text(T("agentsClientsLoading"),13,P("Muted")); waiting.Margin = new Thickness(0,10,0,4);
            connect.Children.Add(waiting);
            McpClients.Refresh(delegate { Dispatcher.BeginInvoke(new Action(delegate { if (page == "settings" && section == "agents") Guard(RefreshSection); })); });
        } else foreach (var client in clients) ClientRow(connect,client);
        string guide = Path.Combine(Product.Base,"docs",locale.Code == "fr" ? "mcp.fr.md" : "mcp.md");
        if (demo || File.Exists(guide)) Add(Actions(connect,10),Btn(T("agentsDocs"),delegate { if (!demo) Open(guide); },"Ghost",GlyphOf(0xE8A5)));

        var log = Card(panel,T("agentsLog"),null);
        var lines = demo ? DemoAudit() : AgentStore.AuditTail(home,8);
        if (lines.Count == 0) log.Children.Add(Text(T("agentsLogEmpty"),13,P("Muted")));
        foreach (var line in lines) {
            DateTime at;
            string when = DateTime.TryParse(line.Get("at") as string,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out at)
                ? at.ToLocalTime().ToString("g",locale.Culture) : "";
            string consent = line.Get("consent") as string;
            string said = T("agentsLogLine",when,line.Get("command") as string ?? "",Convert.ToString(line.Get("code"),CultureInfo.InvariantCulture))
                + (consent != null ? " · " + T(consent == "granted" ? "agentsConsentGranted" : consent == "timeout" ? "agentsConsentTimeout" : "agentsConsentRefused") : "");
            var t = Text(said,13,P("Muted")); t.FontFamily = Mono; t.Margin = new Thickness(0,2,0,2);
            log.Children.Add(t);
        }
        Add(Actions(log,8),Btn(T("agentsLogFolder"),delegate { if (!demo) { Directory.CreateDirectory(AgentStore.Agent(home)); Reveal(AgentStore.Agent(home)); } },"Ghost",""));
    }
    void ClientRow(Panel card,McpClients.Client c) {
        string name = c.Name ?? T("agentsCopyGeneric");
        var actions = new StackPanel { Orientation = Orientation.Horizontal };
        string status;
        if (c.Mode == "install") {
            status = c.Installed ? T("agentsClientInstalled") : c.Found ? T("agentsClientReady") : T("agentsClientMissing");
            if (c.Installed) actions.Children.Add(Btn(T("agentsRemove"),delegate { ClientChange(c,false); },"Button",GlyphOf(0xE74D)));
            else {
                var install = Btn(T("agentsInstall"),delegate { ClientChange(c,true); },"Button",GlyphOf(0xE896));
                install.IsEnabled = c.Found;
                actions.Children.Add(install);
            }
        } else {
            status = T("agentsClientPrint");
            actions.Children.Add(Btn(T("agentsCopyConfig"),delegate {
                if (demo) return;
                string text = McpClients.PrintConfig(c.Id) ?? McpConfig(c.Id,Path.Combine(Product.Base,"coroq-cli.exe"));
                try { Clipboard.SetText(text); Toast(T("agentsCopied"),null,"success"); } catch (System.Runtime.InteropServices.COMException) {}
            },"Button",GlyphOf(0xE8C8)));
        }
        Row(card,name,status,actions);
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
        if (kind == "claude-code") return "claude mcp add coroq -- \"" + cli + "\" mcp";
        if (kind == "claude-desktop") return "{\n  \"mcpServers\": {\n    \"coroq\": {\n      \"command\": " + quoted + ",\n      \"args\": [\"mcp\"]\n    }\n  }\n}";
        return "{\n  \"name\": \"coroq\",\n  \"transport\": \"stdio\",\n  \"command\": " + quoted + ",\n  \"args\": [\"mcp\"]\n}";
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
    void CountGame(GameEntry g) {
        if (demo || g == null) return;
        string key = GamesKey();
        if (g.gamesKey != key) { g.gamesKey = key; g.gamesSincePrep = 0; }
        g.gamesSincePrep++;
        Persist();
    }
    internal bool FirstAfterPrep(GameEntry g) { return g != null && (g.gamesSincePrep == 0 || g.gamesKey != GamesKey()); }

}
}
