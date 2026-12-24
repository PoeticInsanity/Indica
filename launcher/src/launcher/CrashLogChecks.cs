// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class CrashLogChecks {
    const string Watched = "cause: crash\ncode: 0xC0000374\ntime: 2026-12-23T20:48:14Z\nsummary: The game ended at once, without its own report: Windows stopped it with code 0xC0000374, an exception.\n"
        + "written by: the stop watcher (coroq-watch), after the run had gone; no backtrace, no minidump: the engine's log beside this file holds what came before.\n";
    static readonly string[] Heap = { "ntdll.dll+0x112f75", "ntdll.dll+0x95a75", "ntdll.dll+0xae02", "ntdll.dll+0x12338a", "ntdll.dll+0x9509", "ntdll.dll+0x53e2f", "ntdll.dll+0x27850", "ucrtbase.dll+0x12d7b" };
    static readonly string[] Callers = { "nvwgf2umx.dll+0x460be7", "nvwgf2umx.dll+0x7c8bc7", "KERNEL32.DLL+0x2dda7", "ntdll.dll+0xc9c6c" };

    static string Stack(string[] frames) { return String.Concat(frames.Select((f,i) => "  #" + i.ToString().PadRight(2) + " " + f + "\n")); }
    static string Entry(long at,int pid,string code,string[] frames) {
        return "unix time " + at + ", process " + pid + "\nIndica: unhandled exception " + code + " at " + frames[0] + " (heap corruption)\n  parameters: 0x7ffd55b420e0\n"
            + "  rax 0x0 rbx 0xc0000374 rcx 0x0\n  stack rsp+0x00: 0x000001dad0330b20 0x00000000c0000374 0x0000000000000001 0x00007ffd55b420e0\n" + Stack(frames);
    }
    static Shell.Crash Read(string text,uint exit) {
        var crash = new Shell.Crash { Code = 1, EngineCode = unchecked((int)exit) };
        if (text != null) Shell.ReadReport(crash,new StringReader(text));
        return crash;
    }
    internal static void All(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("crashLog: " + what); };
        const long end = 1798058893;
        var ended = new DateTime(2026,12,23,20,48,13,DateTimeKind.Utc);
        string data = Path.Combine(root,"crash-log","data"), title = Directory.CreateDirectory(Path.Combine(data,"7952987A")).FullName;
        string[] frames = Heap.Concat(Callers).ToArray();
        string mine = Entry(end,1492,"0xc0000374",frames);
        File.WriteAllText(Path.Combine(title,CrashLog.FileName),"[title] an old line\n" + Entry(end - 86400,1492,"0xc0000374",new[]{ "ntdll.dll+0x1", "old.dll+0x1" })
            + mine + "unix time " + (end + 1) + ", process 77\npanicked at src/run.rs:1\n" + Entry(end + 5,77,"0xc0000374",new[]{ "ntdll.dll+0x1", "other.dll+0x1" }));

        Func<string,uint,int,Shell.Crash> live = (text,exit,pid) => {
            var crash = Read(text,exit);
            crash.Pid = pid; crash.Started = ended.AddMinutes(-3); crash.Duration = TimeSpan.FromMinutes(3);
            CrashLog.Complete(crash,data);
            return crash;
        };
        foreach (string text in new[]{ Watched, null }) {
            var found = live(text,CrashRules.Heap,1492);
            need(found.PrimaryApplies && found.Named.Module == "nvwgf2umx.dll" && found.Named.Offset == 0x460be7 && found.Named.Code == CrashRules.Heap,"the module that found the damage, from this run's own entry"
                + (text == null ? ", without any report" : ""));
            need(found.Summary == "The game crashed: a heap corruption found in nvwgf2umx.dll.","its sentence (" + found.Summary + ")");
            need(found.Calls == String.Join(" < ",frames),"its calls (" + found.Calls + ")");
            need(found.Rule == null,"the module that finds a damage is not named as its cause");
        }
        need(live(Watched,CrashRules.Heap,1493).Primary == null,"the entry of another process");
        need(live(Watched,1,1492).Primary == null,"another exit status never borrows the entry");
        need(live(Watched.Replace("2026-12-23","2026-12-24"),CrashRules.Heap,1492).Primary != null && live(Watched,CrashRules.Heap,1492).ReportTime == ended.AddSeconds(1),"the run's own time chooses");

        var past = Read(Watched,CrashRules.Heap);
        CrashLog.Complete(past,data);
        need(past.PrimaryApplies && past.Named.Module == "nvwgf2umx.dll","an earlier stop, by its time and its code");
        var older = Read(Watched.Replace("20:48:14Z","20:30:14Z"),CrashRules.Heap);
        CrashLog.Complete(older,data);
        need(older.Primary == null && older.Summary.Contains(CrashLog.Unreported),"an earlier stop without an entry");
        var none = Read(Watched,CrashRules.Heap);
        CrashLog.Complete(none,Path.Combine(root,"crash-log","none"));
        need(none.Primary == null,"no data folder");

        string told = "cause: crash\ncode: 0xC0000374\nengine: coroq 1.4.3 e4925a6288be\nconsole: series-x\ntime: 2026-12-23T20:48:13Z\nsummary: The game crashed: a heap corruption found in the engine.\n\n"
            + "thread: 33504 \"coroq-present\"\nthird-party modules: none\nexception: 0xC0000374 (a heap corruption) at ntdll.dll+0x112f75\n  damage: 6, a block was written past its end\nregisters:\n  rip 0x0\n"
            + "backtrace:\n" + Stack(Heap.Concat(new[]{ "coroq-engine.exe+0x75cce", "KERNEL32.DLL+0x2dda7" }).ToArray());
        var own = live(told,CrashRules.Heap,1492);
        need(own.PrimaryApplies && own.Named.Module == "coroq-engine.exe" && own.Named.Offset == 0x75cce && own.Summary.EndsWith("found in the engine.",StringComparison.Ordinal),"the engine's own report goes first");
        need(own.Calls.StartsWith("ntdll.dll+0x112f75 < ",StringComparison.Ordinal) && own.Calls.Contains("coroq-engine.exe+0x75cce"),"its calls (" + own.Calls + ")");

        string guarded = Path.Combine(root,"crash-log","guarded"), watched = Directory.CreateDirectory(Path.Combine(guarded,"7952987A")).FullName;
        Func<long,int,string,string> block = (at,pid,callers) => "unix time " + at + ", process " + pid + "\nIndica: heap guard: a block of 100 bytes at 0x1d79cf2ecd0 was written past its end, from its byte 100\n  asked for by" + callers
            + "\n  given back by other.dll+0x1\n  thread 17172 \"coroq-present\"\n  0x1d79cf2ec50: 0000000000000000\n";
        File.WriteAllText(Path.Combine(watched,CrashLog.FileName),block(end - 86400,5,"") + block(end,5," ucrtbase.dll+0x1 nvwgf2umx.dll+0x2 KERNEL32.DLL+0x3") + mine + block(end + 1,6," ntdll.dll+0x1") + block(end + 1,7,"") + block(end + 1,8," other.dll+0x1").Replace("guard: a","guard, not sure: a"));
        need(CrashLog.Damaged(guarded,5,ended.AddMinutes(-3)) == "nvwgf2umx.dll","the owner of a damaged block, in the run's own entry");
        need(CrashLog.Damaged(guarded,6,ended) == "ntdll.dll" && CrashLog.Damaged(guarded,7,ended) == "","an owner that only the heaps name, or nobody");
        need(CrashLog.Damaged(guarded,1492,ended.AddMinutes(-3)) == null && CrashLog.Damaged(guarded,5,ended.AddMinutes(1)) == null && CrashLog.Damaged(data,1492,ended.AddMinutes(-3)) == null && CrashLog.Damaged(guarded,8,ended) == null,"a run without damage, or without being sure of it");
        var beside = Read(Watched,CrashRules.Heap);
        CrashLog.Complete(beside,guarded);
        need(beside.PrimaryApplies && beside.Named.Module == "nvwgf2umx.dll","a stop beside damaged blocks keeps its own entry");

        Func<string,string,string> sentence = (code,at) => {
            var entry = CrashLog.Read(new StringReader(Entry(end,1,code,new[]{ at }))).Single();
            return entry.Summary;
        };
        need(sentence("0xc0000374","ntdll.dll+0x1") == "The game crashed: a heap corruption." && sentence("0xc0000374","coroq-image-b99f876b74d4a77f.dll+0x1").EndsWith(" found in the game's code.",StringComparison.Ordinal)
            && sentence("0xc0000005","COROQ-ENGINE.EXE+0x1") == "The game crashed: exception 0xC0000005 in the engine.","the sentences of the other places");
        string before = Environment.GetEnvironmentVariable("COROQ_CRASH_LOG_READ");
        Environment.SetEnvironmentVariable("COROQ_CRASH_LOG_READ","0");
        try { need(live(Watched,CrashRules.Heap,1492).Primary == null,"the switch"); }
        finally { Environment.SetEnvironmentVariable("COROQ_CRASH_LOG_READ",before); }
        foreach (string code in Locale.Codes) need(new Locale(code,code).T("crashDamageModule","x.dll").Contains("x.dll") && new Locale(code,code).T("damageFound","x.dll").Contains("x.dll"),"the words in " + code);
        Console.WriteLine("crashLog: a stop without the engine's own report takes its module and its calls from crashes.log, by its process and its time");
    }
}
}
