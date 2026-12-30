// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;

namespace Coroq {
// Contract checks for the 0.4.0 achievements integration:
// gate semantics (beta default-on + explicit opt-out, production exact-1
// preserved), preference opt-out round-trip/compatibility, and engine env
// wiring for normal play launches. No live game/UI/network/data.
internal static class AchievementsBetaChecks {
    static void Need(bool ok, string what) {
        if (!ok) throw new InvalidOperationException("achievementsBeta: " + what);
    }

    internal static void Run(string root, string home) {
        string gateVar = AchievementsUiHost.GateVariable;
        string savedGate = Environment.GetEnvironmentVariable(gateVar);
        string dir = Path.Combine(root,"achievements-beta");
        Directory.CreateDirectory(dir);
        try {
            // 1. Pure gate matrix: production unchanged, beta default on with explicit opt-out.
            Need(!AchievementsUiHost.GateFor(false,null,false) && !AchievementsUiHost.GateFor(false,"0",false)
                && !AchievementsUiHost.GateFor(false,"true",false) && !AchievementsUiHost.GateFor(false,"yes",false)
                && AchievementsUiHost.GateFor(false,"1",false),"production gate stays exact 1 baseline");
            Need(AchievementsUiHost.GateFor(true,null,false) && AchievementsUiHost.GateFor(true,"1",false)
                && AchievementsUiHost.GateFor(true,"1",true) && !AchievementsUiHost.GateFor(true,null,true)
                && !AchievementsUiHost.GateFor(true,"0",false) && !AchievementsUiHost.GateFor(true,"true",false)
                && !AchievementsUiHost.GateFor(true,"",false),"beta default-on with explicit env/prefs opt-out");

            bool taggedBeta = Product.Version != null && Product.Version.IndexOf("-beta.",StringComparison.OrdinalIgnoreCase) >= 0;
            bool taggedRc = Product.Version != null && Product.Version.IndexOf("-rc.",StringComparison.OrdinalIgnoreCase) >= 0;
            bool taggedDefaultOn = taggedBeta || taggedRc;
            Need(AchievementsUiHost.BetaBuild == taggedBeta && AchievementsUiHost.RcBuild == taggedRc
                && AchievementsUiHost.DefaultOn == taggedDefaultOn,
                "beta/RC preview build markers follow the -beta.N/-rc.N version tag; default-on covers both (" + Product.Version + ")");

            // 2. Gate helpers + preferences opt-out with no environment override.
            Environment.SetEnvironmentVariable(gateVar,null);
            var prefs = new Preferences { achievementsOff = false, achievementNoticesOff = false };
            var optedOut = new Preferences { achievementsOff = true, achievementNoticesOff = false };
            var noticesOff = new Preferences { achievementsOff = false, achievementNoticesOff = true };
            Need(AchievementsUiHost.GateOn == taggedDefaultOn,"bare gate matches build default when env is absent");
            Need(AchievementsUiHost.Enabled(prefs) == taggedDefaultOn,"prefs-enabled gate follows build default");
            Need(!AchievementsUiHost.Enabled(optedOut),"user achievements opt-out disables the gate");
            Need(AchievementsUiHost.NoticesEnabled(optedOut) == false && AchievementsUiHost.NoticesEnabled(noticesOff) == false,
                "notices disabled when achievements or notices are opted out");
            Need(AchievementsUiHost.NoticesEnabled(prefs) == taggedDefaultOn,"notices follow the enabled preview default");
            Environment.SetEnvironmentVariable(gateVar,"0");
            Need(!AchievementsUiHost.Enabled(prefs) && !AchievementsUiHost.Enabled(optedOut),"env 0 disables even the beta default");
            Environment.SetEnvironmentVariable(gateVar,"1");
            Need(AchievementsUiHost.Enabled(prefs) && AchievementsUiHost.Enabled(optedOut),"env 1 force-enables for development/tests");
            Environment.SetEnvironmentVariable(gateVar,"true");
            Need(!AchievementsUiHost.Enabled(prefs),"beta non-exact env value stays off");
            Environment.SetEnvironmentVariable(gateVar,null);

            // 3. Preference defaults, persistence and old-settings compatibility.
            string prefHome = Path.Combine(dir,"prefs");
            string prefData = Path.Combine(dir,"pref-data"), prefCache = Path.Combine(dir,"pref-cache");
            Directory.CreateDirectory(prefHome);
            var defaults = new Preferences { data = prefData, cache = prefCache };
            Need(!defaults.achievementsOff && !defaults.achievementNoticesOff,"beta feature/notices default on (off flags false)");
            defaults.Write(prefHome);
            Preferences loadedDefault = Preferences.Load(prefHome);
            Need(!loadedDefault.achievementsOff && !loadedDefault.achievementNoticesOff,"default opt-out flags round-trip false");
            var chosen = new Preferences { achievementsOff = true, achievementNoticesOff = true, data = prefData, cache = prefCache };
            chosen.Write(prefHome);
            Preferences loadedChosen = Preferences.Load(prefHome);
            Need(loadedChosen.achievementsOff && loadedChosen.achievementNoticesOff,"explicit opt-out flags persist");
            string raw = File.ReadAllText(Path.Combine(prefHome,"settings"));
            string without = raw.Replace("\"achievementsOff\":true,","").Replace("\"achievementNoticesOff\":true,","")
                               .Replace("\"achievementsOff\":true","").Replace("\"achievementNoticesOff\":true","");
            Need(!String.Equals(raw,without,StringComparison.Ordinal),"test could remove opt-out fields from old settings");
            File.WriteAllText(Path.Combine(prefHome,"settings"),without);
            Preferences oldLoaded = Preferences.Load(prefHome);
            Need(!oldLoaded.achievementsOff && !oldLoaded.achievementNoticesOff,"old settings without opt-out fields default to enabled");
            Environment.SetEnvironmentVariable(gateVar,"0");
            Need(!AchievementsUiHost.Enabled(oldLoaded),"explicit env opt-out still overrides old settings default");
            Environment.SetEnvironmentVariable(gateVar,null);

            // 4. Normal-play engine env wiring via the integration helper used by LaunchPrep.
            var start = new ProcessStartInfo("coroq-cli.exe","play") { UseShellExecute = false, CreateNoWindow = true };
            start.EnvironmentVariables["COROQ_UNRELATED"] = "keep";
            Environment.SetEnvironmentVariable(gateVar,"0");
            AchievementsIntegration.ConfigureLaunch(start,prefs);
            Need(!start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS") && !start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS_SESSION")
                && !start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENT_NOTICES") && start.EnvironmentVariables["COROQ_UNRELATED"] == "keep",
                "opted-out launch carries no engine achievement env and preserves unrelated env");
            Environment.SetEnvironmentVariable(gateVar,"1");
            AchievementsIntegration.ConfigureLaunch(start,prefs);
            string session1 = start.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"];
            Need(start.EnvironmentVariables["COROQ_ACHIEVEMENTS"] == "1" && AchievementsIntegration.IsBridgeSession(session1)
                && session1.Length == 32 && !start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENT_NOTICES"),
                "enabled launch passes gate, unique 32-hex session, notices default on");
            AchievementsIntegration.ConfigureLaunch(start,prefs);
            string session2 = start.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"];
            Need(AchievementsIntegration.IsBridgeSession(session2) && session2 != session1,"each launch gets a fresh session id");
            AchievementsIntegration.ConfigureLaunch(start,noticesOff);
            Need(start.EnvironmentVariables["COROQ_ACHIEVEMENTS"] == "1" && start.EnvironmentVariables["COROQ_ACHIEVEMENT_NOTICES"] == "0",
                "notices opt-out passes COROQ_ACHIEVEMENT_NOTICES=0");
            start.EnvironmentVariables["COROQ_ACHIEVEMENTS"] = "old";
            start.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"] = "old";
            start.EnvironmentVariables["COROQ_ACHIEVEMENT_NOTICES"] = "0";
            Environment.SetEnvironmentVariable(gateVar,null);
            AchievementsIntegration.ConfigureLaunch(start,optedOut);
            Need(!start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS") && !start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS_SESSION")
                && !start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENT_NOTICES"),
                "achievements opt-out strips stale engine env when no force-enable override is set");

            // 5. Bad session ids rejected by the helper (engine requires [A-Za-z0-9_-]{1,32}).
            Need(AchievementsIntegration.IsBridgeSession("0123456789abcdef0123456789abcdef")
                && AchievementsIntegration.IsBridgeSession("A-b_09")
                && !AchievementsIntegration.IsBridgeSession(null) && !AchievementsIntegration.IsBridgeSession("")
                && !AchievementsIntegration.IsBridgeSession("has space") && !AchievementsIntegration.IsBridgeSession("slash/name")
                && !AchievementsIntegration.IsBridgeSession(new string('a',33)),"session id pattern validation matches engine contract");

            Console.WriteLine("achievementsBeta: production exact-1 gate preserved; isolated beta default-on with explicit env/prefs opt-out; opt-out flags round-trip and old settings default enabled; enabled play passes COROQ_ACHIEVEMENTS=1 + fresh 32-hex session + notices opt-out, disabled play strips env; synthetic/gate checks only, no live data: PASS");
        } finally {
            Environment.SetEnvironmentVariable(gateVar,savedGate);
        }
    }
}
}
