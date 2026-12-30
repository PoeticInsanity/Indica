// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void BenchStateChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("benchState: " + what); };
        var start = new ProcessStartInfo();
        var env = start.EnvironmentVariables;
        foreach (string name in env.Keys.Cast<string>().Where(k => k.StartsWith("COROQ_",StringComparison.OrdinalIgnoreCase)).ToList()) env.Remove(name);
        var here = new Hashtable();
        Action<string,string,string> set = (name,typed,given) => { here[name] = typed; if (given == null) env.Remove(name); else env[name] = given; };
        set("PATH","C:\\elsewhere","C:\\elsewhere"); set("COROQ_LAUNCHER_ONE","1","1"); set("COROQ_EMPTY","","");
        need(BenchState.Variables(here,env) == null,"nothing set by hand: " + BenchState.Variables(here,env));
        set("COROQ_TWO","0","0"); set("COROQ_DATA_DIR","C:\\Data\\player","C:\\Data\\player"); set("COROQ_CAP","60","30"); set("COROQ_GONE","1",null);
        need(BenchState.Variables(here,env) == "COROQ_DATA_DIR, COROQ_TWO=0","numbers whole, the rest by name, and only what reaches the engine: " + BenchState.Variables(here,env));

        string run = Path.Combine(root,"benchmarks","20261228-030000"), file = Path.Combine(run,Benchmark.SettingsFile);
        Directory.CreateDirectory(run);
        Func<string,string> kept = key => Benchmark.ReadJson(file).Get(key) as string;
        Action<string> capabilities = session => { var caps = Files.Json.Deserialize<Dictionary<string,object>>("{\"format\":\"coroq-capabilities\"" + session + "}"); BenchState.Keep(run,doc => BenchState.After(doc,caps)); };
        Func<bool,bool,string> said = (traced,paused) => ",\"session\":{\"diagnostics\":" + (traced ? "true" : "false") + ",\"paused_after_loss\":{\"middle_image\":false,\"own_shaders\":" + (paused ? "true" : "false") + "}}";
        File.WriteAllText(file,"{\"upscaler\":\"dlss\"}");
        BenchState.Keep(run,doc => BenchState.Before(doc,new Hashtable(),env));
        need(File.ReadAllText(file) == "{\"upscaler\":\"dlss\"}","an ordinary run is written as before: " + File.ReadAllText(file));
        need(!(bool)CliResults.Marks(run)["env_overrides"],"no variable: said");
        foreach (string name in new[]{ Product.DredVariable, Product.GpuMarkersVariable }) {
            foreach (string value in new[]{ "1", "0" }) {
                env[name] = value;
                BenchState.Keep(run,doc => BenchState.Before(doc,here,env));
                need(kept(BenchState.Diagnostics) == (value == "1" ? "on" : null) && kept(BenchState.ByHand) == "COROQ_DATA_DIR, COROQ_TWO=0" && kept("upscaler") == "dlss",name + "=" + value + ": " + File.ReadAllText(file));
            }
            env.Remove(name);
        }
        need((bool)CliResults.Marks(run)["env_overrides"],"a run of the window says that variables were set");
        capabilities("");
        need(kept(BenchState.Diagnostics) == null && kept(BenchState.OwnShaders) == null,"an engine that does not say it");
        capabilities(said(true,true));
        need(kept(BenchState.Diagnostics) == "on" && kept(BenchState.OwnShaders) == "off","the engine's word: " + File.ReadAllText(file));
        capabilities("");
        need(kept(BenchState.Diagnostics) == "on" && kept(BenchState.OwnShaders) == "off","kept by an engine that does not say it");
        capabilities(said(false,false));
        need(kept(BenchState.Diagnostics) == null && kept(BenchState.OwnShaders) == null,"and taken back");

        var plain = FlownRun("plain",null,50,40,45,52,47);
        foreach (var one in new[]{ new[]{ BenchState.Diagnostics, "on", "perfTraced" }, new[]{ BenchState.OwnShaders, "off", "perfOursPaused" }, new[]{ BenchState.ByHand, "COROQ_BY_HAND=0", null } }) {
            var other = FlownRun("other",null,50,40,45,52,47); other.Settings[one[0]] = one[1];
            need(BenchHistory.Differences(plain,other).SequenceEqual(new[]{ one[0] }) && BenchHistory.AllDifferences(plain,other).SequenceEqual(new[]{ one[0] }),one[0] + " tells two runs apart");
            need(BenchHistory.Fingerprint(plain.Settings,true) != BenchHistory.Fingerprint(other.Settings,true),one[0] + ": never compared as the same settings");
            foreach (string code in Locale.Codes) {
                var shell = PerfShell(home,code);
                string name = shell.SettingName(one[0]);
                need(name.Length > 0 && name != "benchSet_" + one[0] && shell.SettingWords(plain,one[0]) != shell.SettingWords(other,one[0]),code + " " + one[0] + ": " + name + ", " + shell.SettingWords(plain,one[0]) + ", " + shell.SettingWords(other,one[0]));
                var warned = shell.RunWarnings(other,new RunDetail()).Except(shell.RunWarnings(plain,new RunDetail())).ToList();
                need(warned.SequenceEqual(one[2] == null ? new string[0] : new[]{ shell.T(one[2]) }),code + " " + one[0] + ": " + String.Join(" | ",warned));
            }
        }
        Console.WriteLine("benchState: what slows a run down and the variables set by hand, in its results, its warnings and its comparisons");
    }
}
}
