// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static Dictionary<string,string> ByMaker(string nvidia,string amd,string intel) {
        return new Dictionary<string,string> { { ShaderKeys.Nvidia,nvidia }, { ShaderKeys.Amd,amd }, { ShaderKeys.Intel,intel } };
    }
    static void PackageOf(Shell shell,string every,Dictionary<string,string> byMaker) {
        shell.build.cache_digest = every; shell.build.cache_digests = byMaker;
    }
    internal static void ShaderKeysChecks(string root,string home) {
        UiContext();
        string title = PrepTitle(root,"title-keys");
        Func<int,Hardware> machine = vendor => new Hardware { gpus = new[]{ new Gpu { name = "Stand-in", vendor = vendor, fl12 = true, driver = "1.0" } } };
        var cards = new Dictionary<string,Hardware> { { ShaderKeys.Nvidia,machine(0x10DE) }, { ShaderKeys.Amd,machine(0x1002) }, { ShaderKeys.Intel,machine(0x8086) } };
        foreach (var card in cards) {
            string maker = card.Key;
            Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("shaderKeys, " + maker + ": " + what); };
            Func<Shell> start = () => ShellIn(home,new Preferences { onboarded = true, language = "en" });
            Func<Shell,string,GameEntry> prepared = (shell,key) => {
                var g = shell.AddGame(title);
                g.shaders = "ready"; g.shaderBuild = "engine-a"; g.shaderCache = key; g.shaderDriver = "1.0"; g.pipelines = g.prepared = 1000;
                return g;
            };
            FixForOneMaker(start(),prepared,card,need);
            foreach (bool known in new[]{ true,false }) NewVersionOnce(start(),prepared,card,known,need);
            foreach (var other in cards) if (other.Key != maker) foreach (string driver in new[]{ null, "1.0", "2.0" }) CardOfAnother(start(),prepared,card,other,driver,need);
            WithoutTheKeys(start(),prepared,card,need);
        }
        Console.WriteLine("shaderKeys: a fix for one maker's cards has only those cards prepare the shaders again; from a version with one key for every card, once; a package with one key is read as before");
    }
    static void FixForOneMaker(Shell shell,Func<Shell,string,GameEntry> prepared,KeyValuePair<string,Hardware> card,Action<bool,string> need) {
        var g = prepared(shell,null);
        foreach (string fixedFor in new[]{ ShaderKeys.Nvidia, ShaderKeys.Amd, ShaderKeys.Intel }) {
            var before = ByMaker("n1","a1","i1"); var after = ByMaker("n1","a1","i1"); after[fixedFor] = "new";
            PackageOf(shell,"every-1",before);
            shell.Stamp(g,card.Value); g.shaders = "ready"; g.staleBy = null;
            need(g.shaderCache == before[card.Key],"the key kept is not the one of these cards: " + g.shaderCache);
            PackageOf(shell,"every-2",after);
            bool again = fixedFor == card.Key;
            int first = shell.Outdated(null).Count, then = shell.Outdated(card.Value).Count;
            need(first == (again ? 1 : 0) && then == 0 && g.shaders == (again ? "needed" : "ready") && g.staleBy == (again ? "engine" : null),
                "a fix for the cards of " + fixedFor + ": " + g.shaders + ", " + first + " and " + then + " to prepare again");
        }
    }
    static void NewVersionOnce(Shell shell,Func<Shell,string,GameEntry> prepared,KeyValuePair<string,Hardware> card,bool known,Action<bool,string> need) {
        PackageOf(shell,"every-1",ByMaker("n1","a1","i1"));
        if (known) shell.hardware = card.Value;
        var g = prepared(shell,"every-0");
        int times = 0;
        foreach (var seen in new[]{ null, card.Value, null, card.Value }) {
            if (shell.Outdated(seen).Count == 0) continue;
            times++;
            shell.Stamp(g,known ? card.Value : seen); g.shaders = "ready"; g.staleBy = null;
        }
        need(times == 1 && g.shaders == "ready" && g.shaderCache == shell.build.cache_digests[card.Key],
            "from a version with one key, the card " + (known ? "known" : "not known") + " at the start: prepared " + times + " times, the key kept is " + g.shaderCache);
    }
    static void CardOfAnother(Shell shell,Func<Shell,string,GameEntry> prepared,KeyValuePair<string,Hardware> card,KeyValuePair<string,Hardware> other,string driver,Action<bool,string> need) {
        var keys = ByMaker("n1","a1","i1");
        PackageOf(shell,"every-1",keys);
        shell.hardware = card.Value;
        var g = prepared(shell,null);
        shell.Stamp(g,card.Value); g.shaderDriver = driver;
        need(shell.Outdated(null).Count == 0,"said again before a card of " + other.Key + " is seen");
        int seen = shell.Outdated(other.Value).Count;
        need(seen == 1 && g.shaders == "needed" && g.staleBy == "driver","a card of " + other.Key + " after the driver " + (driver ?? "not kept") + ": " + g.shaders + ", " + g.staleBy);
        shell.hardware = other.Value; shell.Stamp(g,other.Value); g.shaders = "ready"; g.staleBy = null;
        need(g.shaderCache == keys[other.Key] && shell.Outdated(null).Count == 0 && shell.Outdated(other.Value).Count == 0,"a card of " + other.Key + ": prepared twice, the key kept is " + g.shaderCache);
    }
    static void WithoutTheKeys(Shell shell,Func<Shell,string,GameEntry> prepared,KeyValuePair<string,Hardware> card,Action<bool,string> need) {
        PackageOf(shell,"every-1",null);
        var g = prepared(shell,"every-1");
        need(shell.Outdated(null).Count == 0 && shell.Outdated(card.Value).Count == 0 && g.shaderCache == "every-1","a package with one key, the same: to prepare again");
        g.shaderCache = null; g.shaderBuild = null;
        need(shell.Outdated(card.Value).Count == 0 && g.shaderCache == "every-1","a package with one key: not taken by shaders that kept none");
        foreach (string other in new[]{ "every-0", "n1", "a1", "i1" }) {
            g.shaderCache = other; g.shaders = "ready"; g.staleBy = null;
            need(shell.Outdated(null).Count == 1 && g.staleBy == "engine","a package with one key, shaders of the key " + other + ": still said ready");
        }
        shell.Stamp(g,card.Value);
        need(g.shaderCache == "every-1" && shell.CacheKey == "every-1","a package with one key: " + g.shaderCache);
    }
}
}
