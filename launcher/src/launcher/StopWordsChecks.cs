// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[][] EngineStops = {
        new[]{ "stopWindowsOld","Windows 10 build 19042.746 is below 19042.789, the first update the engine runs on: install the latest Windows updates.","19042.746","19042.789" },
        new[]{ "stopWindowsOld","Windows 10 build 18363.1556 is below 19041, the first build the engine runs on: install the latest Windows updates.","18363.1556","19041" },
        new[]{ "stopRuntime","The engine's Direct3D 12 runtime (the D3D12 folder beside the engine) does not load. Reinstall Coroq, then install the latest Windows updates." },
        new[]{ "stopBarriersUnread","Direct3D 12 cannot check support for enhanced barriers. Update the graphics driver, then try again." },
        new[]{ "stopCardLacks","This graphics card has no D3D12 enhanced barriers, which the engine requires, and no driver adds them. A newer graphics card is needed.","D3D12 enhanced barriers" },
        new[]{ "stopDriverLacks","The graphics driver does not offer D3D12 enhanced barriers, which the engine requires. Update the graphics driver; an older graphics card may not have them.","D3D12 enhanced barriers" },
        new[]{ "stopDriverLacks","The graphics driver does not offer shader model 6.6, which the engine requires. Update the graphics driver.","shader model 6.6" },
        new[]{ "stopDriverLacks","The graphics card does not offer D3D12 resource binding tier 3, which the engine requires. Update the graphics driver; an older graphics card may not have it.","D3D12 resource binding tier 3" },
        new[]{ "stopDirect3D","Direct3D 12 (feature level 12_0) does not start on this graphics card. Update the graphics driver; an older graphics card may not support it." },
        new[]{ "stopCardHung","The graphics card stopped responding (device hung) and Windows reset it." },
        new[]{ "stopCardReset","The graphics card was reset (device reset)." },
        new[]{ "stopDriverError","The graphics driver hit an internal error and removed the device." },
        new[]{ "stopCardMemory","The graphics card ran out of memory and the device was removed." },
        new[]{ "stopCardMemory","The graphics card ran out of memory." },
        new[]{ "stopCardLost","The graphics device was removed (the driver was updated or failed, or the card stopped working)." },
        new[]{ "stopCardLost","The graphics card stopped working and the device was removed." },
        new[]{ "stopHung","The game stopped responding: nothing moved for 45 seconds.","45" },
        new[]{ "stopMemory","Windows reached its commit limit (os error 1455)." },
        new[]{ "stopMemory","The game ran out of memory: a request for 512.0 MB could not be met." },
        new[]{ "stopDiskFull","The engine could not start: writing the shader cache: Espace insuffisant sur le disque. (os error 112)" },
        new[]{ "stopRefused","The engine could not start: opening the save folder: Access is denied. (os error 5)" },
        new[]{ "stopInUse","The engine could not start: opening the save folder: used by another process. (os error 32)" },
        new[]{ "stopMissing","The engine could not start: reading the game: Le fichier sp\u00e9cifi\u00e9 est introuvable. (os error 2)" }
    };
    internal static void StopWordsChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("stopWords: " + what); };
        var english = new Locale("en","en");
        need(StopWords.Keys.All(k => EngineStops.Any(s => s[0] == k)),"every cause tried");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            foreach (string key in StopWords.Keys) {
                need(l.Strings.ContainsKey(key),code + ": " + key);
                need(code == "en" || l.Strings[key] != english.Strings[key],code + ": " + key + " translated");
            }
            foreach (var stop in EngineStops) {
                string why = StopWords.Why(l,stop[1]);
                need(why == l.T(stop[0],stop[0] == "stopWindowsOld" ? new object[] { "Windows 10", stop[2], stop[3] } : stop.Skip(2).Cast<object>().ToArray()),
                    code + ": " + stop[0] + " read from \u201c" + stop[1] + "\u201d: " + (why ?? "nothing"));
                need(StopWords.Cause(stop[1]) == stop[0] && stop.Skip(2).All(part => why.Contains(part)),code + ": " + stop[0] + " named, its figures kept");
                var alone = StopWords.Of(new Crash { Summary = stop[1], Cause = stop[0] == "stopWindowsOld" ? "unsupported" : null, EngineCode = 1 },null,l);
                need(alone.Title.Length > 0 && !alone.Title.EndsWith(".") && (alone.Why == null || why.EndsWith(alone.Why)),code + ": " + stop[0] + " in a title and what to do: " + alone.Title);
            }
            var full = new HardwareCheck { Key = "disk", Label = l.T("checkDisk"), Value = "1 GB, D:", State = CheckState.Fail, Advice = "advice" };
            var found = StartObstacle.Find(new List<HardwareCheck> { full },@"D:\Coroq\cache","C:",null);
            var start = new Crash { Summary = "The engine could not start: something else", EngineCode = 1 };
            var known = StopWords.Of(start,found,l);
            need(known.Title == l.T("diagCacheFull") && known.Why == "1 GB, D:",code + ": the cause the check found is the title: " + known.Title);
            var unknown = StopWords.Of(start,StartObstacle.Find(new List<HardwareCheck>(),@"D:\Coroq\cache","C:",null),l);
            need(unknown.Why == null && String.Equals(unknown.Title,l.T("reasonStart").TrimEnd('.','\u3002'),StringComparison.InvariantCultureIgnoreCase),code + ": nothing known, the plain reason: " + unknown.Title);
        }
        need(StopWords.Cause(null) == null && StopWords.Cause("failed (os error 50)") == null && StopWords.Why(english,null) == null && StopWords.Why(english," ") == null && StopWords.Why(english,"The engine stopped on an internal error: index out of bounds") == null
            && StopWords.Why(english,"failed (os error 50)") == null,"a line that says nothing known: nothing");
        Console.WriteLine("stopWords: " + EngineStops.Length + " sentences of the engine in " + Locale.Codes.Length + " languages, their figures kept, the cause a check found first, nothing invented for the others");
    }
}
}
