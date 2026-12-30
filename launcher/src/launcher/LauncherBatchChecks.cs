// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static class LauncherBatchChecks {
    internal static void Privacy() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("privacyMore: " + what); };
        var privacy = new DiagnosticPrivacy("C:\\Users\\SampleAccount","SampleAccount","SAMPLE-PC");
        string escaped = privacy.Line(@"{""path"":""C:\\Users\\OtherAccount\\Documents\\save.dat""}");
        need(!escaped.Contains("OtherAccount") && escaped.Contains("save.dat"),"an escaped path of another profile (" + escaped + ")");
        string profile = privacy.Line("opened C:\\Users\\OtherAccount and C:\\Games\\Title\\title.exe");
        need(!profile.Contains("OtherAccount") && profile.Contains("[user]") && profile.Contains("title.exe") && !profile.Contains("Games"),"a profile folder on its own (" + profile + ")");
        string url = privacy.Line("fetch https://someone:secret@example.org/path?token=abc");
        need(!url.Contains("someone") && !url.Contains("secret") && !url.Contains("abc") && url.Contains("example.org"),"the user part of an address (" + url + ")");
        string forward = privacy.Line("C://Users//OtherAccount//x.txt");
        need(!forward.Contains("OtherAccount"),"a doubled forward-slash path (" + forward + ")");
        foreach (string address in new[]{ "2001:db8::42", "::1", "fe80::1%12", "FE80::ABCD:1%eth0.2", "2001:db8:0:0:0:0:0:42", "2001:0db8:85a3:0000:0000:8a2e:0370:7334",
            "::ffff:192.0.2.20", "64:ff9b::192.0.2.33", "2001:db8::", "fe80::aa:bb:cc:dd:ee:ff", "12:34:56:78:90:ab:cd:ef" }) {
            Func<string,string> around = a => "from " + a + ", then [" + a + "]:443 and " + a + "/64: closed " + a + ".";
            string masked = privacy.Line(around(address));
            need(masked == around("[ip]"),"an IPv6 address, whole and nothing around it (" + address + ": " + masked + ")");
            if (address.StartsWith(":",StringComparison.Ordinal)) continue;
            string glued = privacy.Line("peer:" + address + " ip:" + address);
            need(glued == "peer:[ip] ip:[ip]","an IPv6 address right after a word and its colon (" + address + ": " + glued + ")");
        }
        foreach (string kept in new[]{ "10:00:07", "10:00:07.123", "1:2:3", "12:34:56:78", "coroq_gpu::host: 36.7 fps", "std::fs::File::open", "Vec::<u8>", "a :: b", "12345::1", "1:2:3:4:5:6:7:8:9", "::g" })
            need(privacy.Line(kept) == kept,"not an address (" + kept + ": " + privacy.Line(kept) + ")");
        need(privacy.Line("card aa:bb:cc:dd:ee:ff at 192.0.2.20") == "card [mac] at [ip]","a network card's address and an IPv4 address");
        Console.WriteLine("privacyMore: escaped paths, other profiles, the user part of addresses and IPv6 addresses in every form are masked, times and module paths kept");
    }
    internal static void Faults() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("crashRules: " + what); };
        var fault = WindowsEvents.FaultFrom("app: coroq-engine.exe\nmodule: nvwgf2umx.dll 32.0.15.9174\nexception: c0000005\noffset: 0x00000000013a2b40\npid: 0x1a2c");
        need(fault != null && fault.Module == "nvwgf2umx.dll" && fault.Version == "32.0.15.9174" && fault.Code == 0xC0000005 && fault.Offset == 0x13a2b40 && fault.Pid == 0x1a2c,
            "the values of Application Error 1000");
        need(fault.Line == "nvwgf2umx.dll+0x13A2B40 (0xC0000005)","the module line (" + fault.Line + ")");
        foreach (var pid in new object[]{ 93336, 93336u, "0x16c98", "16c98" }) {
            var written = WindowsEvents.FaultFrom(WindowsEvents.FaultText(new object[]{ "coroq-engine.exe","1.5.2.0","6b2e5713","nvwgf2umx.dll","32.0.16.2114","6b2e5713",
                "c0000409","0000000000a4f319",pid,134426731915264867UL,@"C:\Coroq\native\coroq-engine.exe",@"C:\Windows\System32\nvwgf2umx.dll","" }));
            need(written.Pid == 93336 && written.Module == "nvwgf2umx.dll" && written.Code == 0xC0000409 && written.Offset == 0xa4f319,
                "the process number of an event, a " + pid.GetType().Name + ": " + written.Pid + ", " + written.Line);
        }
        var rule = CrashRules.Match(fault);
        need(rule != null && rule.Id == "frame-generation","the driver's frame generation module");
        Func<string,uint,string> id = (module,code) => { var r = CrashRules.Match(new WindowsEvents.Fault { Module = module, Code = code }); return r == null ? null : r.Id; };
        need(id("amdxc64.dll",CrashRules.Access) == "amd-compiler" && id("RTSSHooks64.dll",CrashRules.Access) == "overlay" && id("coroq-image-1.dll",CrashRules.Instruction) == "instruction"
            && id("D3D12Core.dll",CrashRules.Access) == "direct3d" && id("nvlddmkm.sys",0) == "driver" && id("coroq-image-1.dll",CrashRules.Access) == null,"the rule order");
        need(CrashRules.Match(null) == null,"no fault, no rule");
        foreach (var overlay in new[]{ "NahimicOSD.dll>Nahimic", "amdihk64.dll>AMD Software", "nvspcap64.dll>NVIDIA", "GTIII-OSD64.dll>ASUS GPU Tweak III", "EOSOVH-Win64-Shipping.dll>Epic Games",
            "GameOverlayRenderer64.dll>Steam", "DiscordHook64.dll>Discord", "graphics-hook64.dll>OBS", "SpecialK64.dll>Special K", "OWClient.dll>Overwolf" }) {
            var named = CrashRules.Match(new WindowsEvents.Fault { Module = overlay.Split('>')[0], Code = CrashRules.Access });
            need(named != null && named.Id == "overlay" && named.Subject == overlay.Split('>')[1] && named.Steps.Single() == "crashStepOverlay",overlay + ": " + (named == null ? "nothing" : named.Id + ", " + named.Subject));
        }
        need(id("amdkmdag.sys",0) == "driver" && id("amdxx64.dll",CrashRules.Access) == "driver","AMD's own driver stays the driver");
        var at = new DateTime(2026,12,18,10,0,0,DateTimeKind.Utc);
        var privacy = new DiagnosticPrivacy("C:\\Users\\SampleAccount","SampleAccount","SAMPLE-PC");
        Func<string,WindowsEvents.Event> ev = text => new WindowsEvents.Event { Provider = "Application Error", Id = 1000, Time = at, Level = "error", Text = text };
        var ours = WindowsEvents.Describe(new[]{ ev("app: coroq-engine.exe\nmodule: amdxc64.dll 1.0\nexception: c0000005\noffset: 0x10\npid: 0x10\nmodule path: C:\\Users\\SampleAccount\\x\\amdxc64.dll"),
            ev("app: notepad.exe\nmodule: ntdll.dll\nexception: c0000005\noffset: 0x10\npid: 0x11") },at,"test",privacy);
        need(ours.Count == 1 && ours.Header == "fault-amdxc64" && !ours.Text.Contains("notepad") && !ours.Text.Contains("SampleAccount"),"the engine's own fault only, masked (" + ours.Header + ")");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(l.T("crashRuleOverlay","Steam").Contains("Steam") && l.T("crashFaultModule","x.dll").Contains("x.dll"),"the words in " + code);
        }
        Console.WriteLine("crashRules: Application Error 1000 read by its values; driver, frame generation, overlay, instruction and Direct3D rules in order");
        PrimaryExceptions(need);
        TitleAssertions(need);
        RtssStacks(need);
        RtssWithAnyGenerator(need);
        NvidiaDriver(need);
    }
    static Shell.Crash ReadCrash(uint exit,string exception,string backtrace) {
        var c = new Shell.Crash { EngineCode = unchecked((int)exit), Started = new DateTime(2026,12,19,10,0,0,DateTimeKind.Utc) };
        Shell.ReadReport(c,new StringReader("cause: crash\nengine: coroq 0.3.1 e4925a6288be\nconsole: series-x\ntime: 2026-12-19T10:00:07Z\nsummary: The game crashed.\n\n"
            + "thread: 42800 \"\"\n" + exception + "registers:\n  rip 0x0 rsp 0x0\n" + backtrace + "\nlast log lines (at most 200, oldest first):\n  frame 1234\n"));
        return c;
    }
    static void TitleAssertions(Action<bool,string> need) {
        const string image = "coroq-image-b99f876b74d4a77f.dll";
        Func<string,uint,ulong,string> id = (module,code,offset) => {
            var r = CrashRules.Match(new WindowsEvents.Fault { Module = module, Code = code, Offset = offset });
            return r == null ? null : r.Id;
        };
        foreach (ulong offset in new ulong[]{ 0x1330a44, 0x1330a4a, 0x1ce6e13, 0x29defb1, 0x2237178, 0x2237320 })
            need(id(image,CrashRules.Breakpoint,offset) == "damaged-archive" && id(image.ToUpperInvariant(),CrashRules.Breakpoint,offset) == "damaged-archive",
                "the title's assertion at +0x" + offset.ToString("x") + " is a damaged archive");
        need(id(image,CrashRules.Breakpoint,0x1330a45) == null && id(image,CrashRules.Breakpoint,0x2215c35) == null && id(image,CrashRules.Access,0x3e42541) == null,"another offset of the title has no rule");
        need(id(image,CrashRules.Access,0x1330a44) == null && id("ntdll.dll",CrashRules.Breakpoint,0x1330a44) == null && id("coroq-image-.dll",CrashRules.Breakpoint,0x1330a44) == null
            && id("coroq-image-b99f.dll.bak",CrashRules.Breakpoint,0x1330a44) == null,"a breakpoint in the title's image only");
        foreach (uint exit in new uint[]{ CrashRules.Breakpoint, 0xC0000409 }) {
            var c = ReadCrash(exit,"exception: 0x80000003 (a breakpoint) at " + image + "+0x1330a44\n","backtrace:\n  #0  " + image + "+0x1330a44\n  #1  " + image + "+0x1330b10\n");
            need(c.PrimaryApplies && c.Rule != null && c.Rule.Id == "damaged-archive" && c.Rule.Cause == "crashRuleArchive" && c.Rule.Steps.SequenceEqual(new[]{"crashStepRecopy"}),
                "the report's assertion chooses the archive card (exit 0x" + exit.ToString("X") + ")");
        }
        var windows = new Shell.Crash { Fault = new WindowsEvents.Fault { Module = image, Code = CrashRules.Breakpoint, Offset = 0x1330a4a } };
        windows.LookForFault();
        need(windows.Rule != null && windows.Rule.Id == "damaged-archive","the Application Error of the same assertion");
        var missing = ReadCrash(CrashRules.Breakpoint,"exception: 0x80000003 (a breakpoint) at " + image + "+0x3e42541\n","backtrace:\n  #0  " + image + "+0x3e42541\n");
        need(missing.Rule != null && missing.Rule.Id == "missing-file" && missing.Rule.Subject == GameFolder.Ttpf && missing.Rule.Steps.SequenceEqual(new[]{"crashStepRecopy"}),"the assertion without the main data file names it");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(l.T("crashRuleArchive").Contains(".rpf") && l.T("crashStepRecopy").Length > 0 && (code == "en" || l.T("crashStepRecopy") != new Locale("en","en").T("crashStepRecopy")),
                "the archive card's words in " + code);
            need(l.T(missing.Rule.Cause,missing.Rule.Subject).Contains(GameFolder.Ttpf),"the missing file named in " + code);
        }
        Console.WriteLine("crashRules: the title's assertions on a damaged .rpf archive name the archive card, the one without its main data file names the file, in its image only, nine languages");
    }
    static string Backtrace(IEnumerable<string> frames) { return "backtrace:\n" + String.Concat(frames.Select((f,i) => "  #" + i.ToString().PadRight(2) + " " + f + "\n")); }
    static void RtssStacks(Action<bool,string> need) {
        const uint FastFail = 0xC0000409;
        const string exception = "exception: 0xC0000005 (an access violation) at 0x7ffb522b0000\n  execute at 0x7ffb522b0000: nothing mapped there\n  parameters: 0x8 0x7ffb522b0000\n";
        string[] frames = { "0x7ffb522b0000", "NvPresent64.dll+0x3844e", "NvPresent64.dll+0x388d1", "RTSSHooks64.dll+0x71ffb", "sl.dlss_g.dll+0x6756c",
            "sl.dlss_g.dll+0x4fd25", "sl.dlss_g.dll+0x550ab", "sl.interposer.dll+0x29158", "coroq-engine.exe+0xd38bef", "KERNEL32.DLL+0x2dda7" };
        Func<string[],string> stack = Backtrace;
        foreach (uint exit in new uint[]{ CrashRules.Access, FastFail }) {
            var c = ReadCrash(exit,exception,stack(frames));
            need(c.Frames.SequenceEqual(frames),"the frames in order (" + String.Join(" ",c.Frames) + ")");
            need(c.PrimaryApplies && c.Named.Module == null && c.Rule != null && c.Rule.Id == "rtss-frame-generation" && c.Rule.Cause == "crashRuleRtssFg"
                && c.Rule.Steps.SequenceEqual(new[]{"crashStepRtss","crashStepFgOff"}) && c.Status == Journal.Hex(unchecked((int)exit)),
                "NvPresent64, RTSSHooks64 and sl.dlss_g in a row choose the RTSS card (exit 0x" + exit.ToString("X") + ")");
        }
        var named = (string[])frames.Clone();
        named[3] = "rtssHOOKS64.DLL+0x71ffb  sub_71f00+0xfb";
        var symbol = ReadCrash(FastFail,exception,stack(named));
        need(symbol.Rule != null && symbol.Rule.Id == "rtss-frame-generation","any case, a symbol after the frame");
        foreach (string replacement in new[]{ "other.dll+0x71ffb", "FakeRTSSHooks64.dll+0x71ffb", "RTSSHooks64.dll+0xNO", "RTSSHooks64.dll", "title said: RTSSHooks64.dll+0x71ffb" }) {
            var changed = (string[])frames.Clone();
            changed[3] = replacement;
            var c = ReadCrash(FastFail,exception,stack(changed));
            need(c.Rule == null || c.Rule.Id != "rtss-frame-generation","not the sequence: " + replacement);
        }
        var late = new[]{ "0x1", "a.dll+0x1", "b.dll+0x1", "c.dll+0x1", "d.dll+0x1", "e.dll+0x1", "f.dll+0x1", "NvPresent64.dll+0x1", "RTSSHooks64.dll+0x1", "sl.dlss_g.dll+0x1" };
        need(ReadCrash(FastFail,exception,stack(late)).Rule == null,"the overlay past the first eight frames");
        string broken = stack(frames).Replace("  #2  NvPresent64.dll+0x388d1\n","  #2  NvPresent64.dll+0x388d1\n  other thread:\n");
        var cut = ReadCrash(FastFail,exception,broken);
        need(cut.Frames.Count == 3 && cut.Rule == null,"a line that is not a frame ends the stack (" + cut.Frames.Count + ")");
        var skipped = ReadCrash(FastFail,exception,stack(frames).Replace("  #1  ","  #4  "));
        need(skipped.Frames.Count == 1 && skipped.Rule == null,"frames are taken in order only");
        var second = ReadCrash(FastFail,exception,stack(new[]{"0x1","x.dll+0x1"}) + "\nbacktrace:\n" + stack(frames).Substring("backtrace:\n".Length));
        need(second.Frames.Count == 2 && second.Rule == null,"the first backtrace only");
        var write = ReadCrash(FastFail,"exception: 0xC0000409 (a fail-fast) at other.dll+0x1234\n",stack(frames));
        need(write.Rule == null || write.Rule.Id != "rtss-frame-generation","another exception than an access violation");
        var other = ReadCrash(1,exception,stack(frames));
        need(!other.PrimaryApplies && other.Rule == null,"another exit status never borrows the stack");
        var windows = new Shell.Crash { Fault = new WindowsEvents.Fault { Module = "NvPresent64.dll", Code = CrashRules.Access, Offset = 0x3844e } };
        windows.Frames.AddRange(frames);
        windows.LookForFault();
        need(windows.Rule != null && windows.Rule.Id == "driver","the Application Error alone has no stack");
        need(CrashRules.RtssPresenter(new[]{"NvPresent64.dll+0x1","RTSSHooks64.dll+0x2","sl.dlss_g.dll+0x3"}) == "sl.dlss_g.dll" && CrashRules.RtssPresenter(null) == null
            && CrashRules.RtssPresenter(new[]{"RTSSHooks64.dll+0x2","NvPresent64.dll+0x1","sl.dlss_g.dll+0x3"}) == "nvpresent64.dll","the order of the three");
        var english = new Locale("en","en");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(l.T("crashRuleRtssFg").Contains("RTSS") && !l.T("crashRuleRtssFg").Contains("DLSS") && l.T("crashStepRtss").Contains("RTSS") && l.T("crashStepRtss").Contains("MSI Afterburner")
                && (code == "en" || (l.T("crashRuleRtssFg") != english.T("crashRuleRtssFg") && l.T("crashStepRtss") != english.T("crashStepRtss"))),"the RTSS card's words in " + code);
        }
        Console.WriteLine("crashRules: NvPresent64, RTSSHooks64 and sl.dlss_g in a row, the overlay in the first eight frames of the report's stack, name the RTSS and frame generation card, nine languages");
    }
    static void RtssWithAnyGenerator(Action<bool,string> need) {
        string[] hook = { "RTSSHooks64.dll+0x4bee2", "RTSSHooks64.dll+0x7d481", "RTSSHooks64.dll+0x728b2", "RTSSHooks64.dll+0x726d3" },
            engine = { "coroq-engine.exe+0x1c1fb8", "coroq-engine.exe+0x1b46cb", "KERNEL32.DLL+0x2dda7" }, none = new string[0];
        string[][] own = { new[]{ "d3d11.dll+0x50870" }, new[]{ "0x2a110a48840", "d3d11.dll+0x71a63", "d3d11.dll+0x5086b" }, new[]{ "0x7ffb522b0000", "NvPresent64.dll+0x3844e", "NvPresent64.dll+0x388d1" },
            new[]{ "ntdll.dll+0x1b2c0" }, none };
        Func<string[],string[],string,string> card = (above,below,said) => {
            var rule = ReadCrash(CrashRules.Access,"exception: 0xC0000005 (an access violation) at " + above.Concat(hook).First() + "\n",
                Backtrace(above.Concat(hook).Concat(below).Concat(engine)) + (said == null ? "" : "\nframe generation: " + said + "\n")).Rule;
            return rule == null ? "none" : rule.Id + (rule.Subject == null ? "" : ", " + rule.Subject) + ": " + String.Join(" ",rule.Steps);
        };
        const string both = "rtss-frame-generation: crashStepRtss crashStepFgOff", alone = "overlay, RivaTuner Statistics Server: crashStepRtss",
            driver = "frame-generation: crashStepFgOff crashStepDriver", steam = "overlay, Steam: crashStepOverlay";
        Action<string,string,string> same = (got,wanted,what) => need(got == wanted,what + " (" + got + ")");
        foreach (string presenter in new[]{ "sl.dlss_g.dll", "amd_fidelityfx_framegeneration_dx12.dll", "libxess_fg.dll", null }) {
            var below = presenter == null ? none : new[]{ presenter + "+0x21f965", presenter + "+0x220a57" };
            string by = presenter ?? "the engine";
            foreach (string said in presenter == null ? new[]{ "DLSS, 2x", "FSR, 2x", "XeSS, 4x", "asked, not generating", "off", null } : new[]{ "XeSS, 2x", "asked, not generating", null }) {
                string wanted = presenter == null && (said == null || said == "off") ? alone : both;
                foreach (var above in own) same(card(above,below,said),wanted,by + " presents, frame generation " + (said ?? "not said") + ", " + (above.Length == 0 ? "in RTSS" : above[0]));
                same(card(new[]{ "nvwgf2umx.dll+0x460be7", "D3D12Core.dll+0x1", "RTSSHooks64.dll+0x5", "d3d11on12.dll+0x1", "d3d11.dll+0x50870" },below,said),wanted,by + ", RTSS met twice");
            }
            foreach (string passed in new[]{ "dxgi.dll", "D3D12Core.dll" })
                same(card(new[]{ "nvwgf2umx.dll+0x460be7", passed + "+0x1" },below,"DLSS, 2x"),driver,by + ", a call that RTSS only passes on to " + passed);
            same(card(new[]{ "GameOverlayRenderer64.dll+0x9c1f0" },below,"DLSS, 2x"),steam,by + ", another overlay under RTSS");
            same(card(Enumerable.Repeat("d3d11.dll+0x1",CrashRules.StackFrames).ToArray(),below,"DLSS, 2x"),"none",by + ", RTSS past the first eight frames");
        }
        var module = CrashRules.Match(new WindowsEvents.Fault { Module = "RTSSHooks64.dll", Code = CrashRules.Access });
        need(module != null && module.Id == "overlay" && module.Steps.Single() == "crashStepRtss","RTSS named by Windows alone: the same advice");
        var fsr = CrashRules.Match(new WindowsEvents.Fault { Module = "amd_fidelityfx_framegeneration_dx12.dll", Code = CrashRules.Access });
        need(fsr != null && fsr.Id == "frame-generation","FSR's generator is not the driver");
        Console.WriteLine("crashRules: RTSS named for what it does itself, whether DLSS, FSR, XeSS or the engine presents, with frame generation in the words when it is on; not for a call it only passes on, nor for another overlay");
    }
    const string BackgroundRefused = "\ndriver background work: allowed at the stop, held 0 times since the start; unavailable: the device refuses it, "
        + "0x887a002d DXGI_ERROR_SDK_COMPONENT_MISSING: Windows takes the hold only in developer mode\n";
    static Shell.Crash NvidiaCrash(string states) {
        return ReadCrash(0xC0000409,"exception: 0xC0000005 (an access violation) at nvwgf2umx.dll+0x460be7\n  read at 0x444: nothing mapped there\n",
            "backtrace:\n  #0  nvwgf2umx.dll+0x460be7\n  #1  nvwgf2umx.dll+0x7c8bc7\n" + states);
    }
    internal static Shell.Crash NvidiaStop(GameEntry game) {
        var crash = NvidiaCrash("\nframe generation: off\n" + BackgroundRefused);
        crash.Game = game; crash.Code = 1; crash.Detail = ""; crash.Duration = TimeSpan.FromMinutes(12);
        return crash;
    }
    static void NvidiaDriver(Action<bool,string> need) {
        const string off = "\nframe generation: off\n", taken = "\ndriver background work: held at the stop, held 2 times since the start; the device takes it\n";
        Func<string,string> id = states => { var r = NvidiaCrash(states).Rule; return r == null ? null : r.Id; };
        foreach (string background in new[]{ "", BackgroundRefused, taken }) {
            var advised = NvidiaCrash(off + background).Rule;
            need(advised != null && advised.Id == "driver" && advised.Cause == "crashRuleDriver" && advised.Steps.SequenceEqual(new[]{"crashStepDriver"}),
                "with frame generation off, the driver is named and its update advised, whatever the report says of its background work:" + background);
        }
        foreach (string generation in new[]{ "", "\nframe generation: DLSS, 2x\n", "\nframe generation: asked, not generating\n" })
            need(id(generation + BackgroundRefused) == "frame-generation","frame generation on, or an earlier engine that does not say:" + generation);
        need(id("\nlast log lines (at most 200, oldest first):\n  frame generation: off\n" + BackgroundRefused) == "frame-generation","a log line is not the state");
        var windows = NvidiaCrash(off + BackgroundRefused);
        windows.EngineCode = 1;
        windows.Fault = new WindowsEvents.Fault { Module = "nvwgf2umx.dll", Code = CrashRules.Access, Offset = 0x460be7 };
        windows.LookForFault();
        need(!windows.PrimaryApplies && windows.Rule != null && windows.Rule.Id == "driver","the fault Windows recorded, with the state this run's report gives");
        windows.Started = windows.ReportTime.Value.AddMinutes(5);
        windows.LookForFault();
        need(windows.Rule != null && windows.Rule.Id == "frame-generation","the report of an earlier run says nothing of this one");
        windows.GenerationOff = true;
        windows.FindRule();
        need(windows.Rule != null && windows.Rule.Id == "driver","without a report of this run, the game's settings say that frame generation was off");
        var asked = NvidiaCrash("\nframe generation: DLSS, 2x\n");
        asked.GenerationOff = true;
        asked.FindRule();
        need(asked.Rule != null && asked.Rule.Id == "frame-generation","what the report says comes before the settings");
        var english = new Locale("en","en");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(l.T("crashRuleNvidiaBackground").Contains("NVIDIA") && l.T("crashStepDeveloperMode").Contains("Windows") && l.T("crashStepDeveloperMode").Contains("Indica")
                && l.T("crashOpenWindowsSettings").Contains("Windows") && (code == "en" || new[]{"crashRuleNvidiaBackground","crashStepDeveloperMode","crashOpenWindowsSettings"}.All(k => l.T(k) != english.T(k))),
                "the NVIDIA driver card's words in " + code);
        }
        Console.WriteLine("crashRules: nvwgf2umx.dll with frame generation off names the driver and advises its update, and Windows' developer mode when the hold on its background work was refused for want of it, nine languages");
    }
    static void PrimaryExceptions(Action<bool,string> need) {
        const uint FastFail = 0xC0000409, FatalExit = 0x40000015;
        const string driver = "exception: 0xC0000005 (an access violation) at nvwgf2umx.dll+0x460be7\n  read at 0x444: nothing mapped there\n";
        Func<string,string,string> report = (time,exception) => "cause: crash\ncode: 0xC0000005\nengine: coroq 0.3.1 e4925a6288be\nconsole: series-x\n"
            + "time: " + time + "\nsummary: The game crashed: an access violation in nvwgf2umx.dll.\n\n"
            + "graphics card: NVIDIA GeForce RTX 4090, driver 617.14 (32.0.16.1714)\nthread: 42800 \"\"\n" + exception
            + "backtrace:\n  #0  nvwgf2umx.dll+0x460be7\n  #1  nvwgf2umx.dll+0x7c8bc7\n\nlast log lines (at most 200, oldest first):\n  frame 1234\n";
        var run = new DateTime(2026,12,19,10,0,0,DateTimeKind.Utc);
        Func<uint,string,string,DateTime,Shell.Crash> read = (exit,time,exception,started) => {
            var c = new Shell.Crash { EngineCode = unchecked((int)exit), Started = started };
            Shell.ReadReport(c,new StringReader(report(time,exception)));
            return c;
        };
        foreach (uint exit in new[]{ FastFail, 3u, FatalExit, CrashRules.Access }) {
            var c = read(exit,"2026-12-19T10:00:07Z",driver,run);
            need(c.PrimaryApplies && c.Named == c.Primary && c.Primary.Code == CrashRules.Access && c.Named.Module == "nvwgf2umx.dll" && c.Named.Offset == 0x460be7,
                "the primary exception after exit 0x" + exit.ToString("X"));
            need(c.Rule != null && c.Rule.Id == "frame-generation" && c.Status == Journal.Hex(unchecked((int)exit)),"the rule follows the fault, the status the exit (0x" + exit.ToString("X") + ")");
            need(c.Named.Line == "nvwgf2umx.dll+0x460BE7 (0xC0000005)","the module line (" + c.Named.Line + ")");
        }
        var other = read(1,"2026-12-19T10:00:07Z",driver,run);
        need(!other.PrimaryApplies && other.Named == null && other.Rule == null,"another exit status never borrows the fault");
        var earlier = read(FastFail,"2026-12-19T09:59:50Z",driver,run);
        need(earlier.Primary != null && !earlier.PrimaryApplies && earlier.Named == null,"a report written before this run started");
        var untimed = read(FastFail,"unknown",driver,run);
        need(untimed.ReportTime == null && !untimed.PrimaryApplies,"a report without its time");
        var windows = new WindowsEvents.Fault { Module = "coroq-engine.exe", Code = FastFail, Offset = 0x10 };
        var both = read(FastFail,"2026-12-19T10:00:07Z",driver,run);
        both.Fault = windows;
        need(both.Named == both.Primary,"the exception, not the fail-fast Windows recorded");
        var lone = read(FastFail,"2026-12-19T10:00:07Z","",run);
        lone.Fault = windows;
        need(lone.Primary == null && lone.Named == windows,"no exception block: the Application Error alone");
        var watchdog = read(FastFail,"2026-12-19T10:00:07Z","exception: 0xC0000005 (an access violation) at coroq-image-b99f876b74d4a77f.dll+0x2215c35\n  write at 0x0: nothing mapped there\n",run);
        need(watchdog.Named != null && watchdog.Named.Module == "coroq-image-b99f876b74d4a77f.dll" && watchdog.Rule == null,"a fault in the game's code has no rule");
        var instruction = read(3,"2026-12-19T10:00:07Z","exception: 0xC000001D (an illegal instruction) at coroq-image-1.dll+0x10\n",run);
        need(instruction.Rule != null && instruction.Rule.Id == "instruction","the exception's code chooses the rule");
        var raw = read(FastFail,"2026-12-19T10:00:07Z","exception: 0xC0000005 (an access violation) at 0x7ff612340000\n",run);
        need(raw.PrimaryApplies && raw.Named.Code == CrashRules.Access && raw.Named.Module == null && raw.Rule == null,"an address outside any module keeps the code");
        var own = read(FastFail,"2026-12-19T10:00:07Z","exception: 0xC0000409 (a fail-fast) at other.dll+0x1234\n",run);
        need(own.PrimaryApplies && own.Named.Code == FastFail && own.Named.Module == "other.dll","a fail-fast that is the exception itself");
        var untested = new Shell.Crash { EngineCode = unchecked((int)FastFail) };
        Shell.ReadReport(untested,new StringReader(report("2026-12-19T10:00:07Z",driver)));
        need(untested.PrimaryApplies,"no run start known: the report alone");
        need(Shell.Crash.PrimaryFrom("0xzz at x.dll+0x1") == null && Shell.Crash.PrimaryFrom(null) == null && Shell.Crash.PrimaryFrom("0xC0000005 (x)") == null,"lines that are not an exception");
        var path = Shell.Crash.PrimaryFrom(@"0xC0000005 (an access violation) at C:\Games\x.dll+0x10");
        need(path != null && path.Module == null && path.Code == CrashRules.Access,"a site that is not a plain module name");
        Console.WriteLine("crashRules: a run's own exception is named apart from a terminal exit status (crash exit, abort, fail-fast)");
    }
    internal static void Shortcuts(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("shortcuts: " + what); };
        need(GameShortcut.FileName("Title: Part 2?") == "Title Part 2.lnk" && GameShortcut.FileName("  ") == "Indica.lnk" && GameShortcut.FileName("a.") == "a.lnk","the file name");
        need(GameShortcut.Key(@"C:\Games\A\a.exe") == GameShortcut.Key(@"c:\games\a\A.EXE") && GameShortcut.Key("x") != GameShortcut.Key("y"),"the icon key");
        var ico = GameShortcut.IcoBytes(new List<byte[]>{ new byte[]{1,2,3}, new byte[]{4} },new[]{256,16});
        need(ico.Length == 6 + 32 + 4 && ico[2] == 1 && ico[4] == 2 && ico[6] == 0 && ico[22] == 16 && BitConverter.ToInt32(ico,18) == 38 && BitConverter.ToInt32(ico,34) == 41,"the icon directory");
        string program = Path.Combine(root,"coroq-desktop.exe"), game = @"C:\Games\Title\title.exe";
        File.WriteAllText(program,"");
        need(GameShortcut.Matches(program,Steam.Options(game),program,game) && !GameShortcut.Matches(program,Steam.Options(@"C:\Other\o.exe"),program,game),"ours by target and arguments");
        string folder = Path.Combine(root,"links");
        Directory.CreateDirectory(folder);
        string fallback = GameShortcut.Icon(null,folder,"fallback");
        need(fallback == Path.Combine(folder,"fallback.ico") && File.Exists(fallback) && GameShortcut.Icon(null,folder,"fallback") == fallback,
            "a game without package art gets the embedded GTA VI icon instead of the launcher leaf");
        byte[] embedded = File.ReadAllBytes(fallback);
        need(embedded.Length > 10000 && embedded[0] == 0 && embedded[2] == 1 && BitConverter.ToInt16(embedded,4) == 9,
            "the embedded game icon is the nine-size ICO");
        string gameIcon = GameShortcut.EmbeddedIcon(folder,"icon-check");
        byte[] resource;
        using (var embeddedStream = System.Reflection.Assembly.GetExecutingAssembly().GetManifestResourceStream("game.ico")) {
            resource = new byte[embeddedStream.Length]; embeddedStream.Read(resource,0,resource.Length);
        }
        need(gameIcon == Path.Combine(folder,"icon-check.ico") && File.Exists(gameIcon) && File.ReadAllBytes(gameIcon).SequenceEqual(resource) && resource.Length == 76630,
            "the published game icon is the embedded 76,630-byte VI icon (" + resource.Length + ")");
        string link = Path.Combine(folder,GameShortcut.FileName("Title"));
        need(GameShortcut.WriteAt(link,"Title",program,game,null) && File.Exists(link) && GameShortcut.Ours(link,program,game),"a shortcut written and read back");
        need(GameShortcut.IconOf(link) == program,"without a published icon the shortcut uses the program's icon");
        need(GameShortcut.WriteAt(link,"Title",program,game,gameIcon) && GameShortcut.IconOf(link) == gameIcon,"a game shortcut points at the published VI icon");
        need(!GameShortcut.Ours(link,program,@"C:\Other\o.exe"),"another game's shortcut is not ours");
        string other = Path.Combine(folder,GameShortcut.FileName("Other"));
        File.WriteAllText(other,"not a link");
        need(!GameShortcut.WriteAt(other,"Other",program,game,null) && File.ReadAllText(other) == "not a link","a foreign file is kept");
        need(!GameShortcut.RemoveAt(other,program,game) && File.Exists(other),"a foreign file is never removed");
        need(GameShortcut.RemoveAt(link,program,game) && !File.Exists(link),"our shortcut removed");
        string steam = Path.Combine(root,"steam");
        Directory.CreateDirectory(Path.Combine(steam,"userdata","123","config"));
        need(Steam.Add(steam,program,game,"Grand Theft Auto VI",null,gameIcon) == 1,"a Steam shortcut written");
        var shortcuts = Steam.Load(Path.Combine(steam,"userdata","123","config","shortcuts.vdf"));
        var entry = shortcuts != null && shortcuts.Children.Count == 1 ? shortcuts.Children[0] : null;
        need(entry != null && entry.Text("icon") == gameIcon && entry.Text("Exe") == "\"" + program + "\"" && entry.Text("LaunchOptions") == Steam.Options(game) && entry.Text("AppName") == "Grand Theft Auto VI",
            "the Steam entry keeps coroq-desktop.exe --play with the VI icon (" + (entry == null ? "no entry" : entry.Text("icon")) + ")");
        need(Steam.Count(steam,program,game) == 1 && Steam.Remove(steam,program,game,"Grand Theft Auto VI") == 1 && Steam.Count(steam,program,game) == 0,"Steam entry recognized and removed");
        string noIcon = Path.Combine(root,"steam-fallback");
        Directory.CreateDirectory(Path.Combine(noIcon,"userdata","5","config"));
        need(Steam.Add(noIcon,program,game,"Title",null,null) == 1 && Steam.Load(Path.Combine(noIcon,"userdata","5","config","shortcuts.vdf")).Children[0].Text("icon") == program,
            "without a published icon Steam uses the program's");
        Console.WriteLine("shortcuts: desktop, Start menu and Steam links to --play written, recognized by target and arguments, foreign files kept, VI game icon published for links and Steam");
    }
    internal static void Photos(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("photos: " + what); };
        need(PhonePhotos.IsSlot("GA411_0") && PhonePhotos.IsSlot("GA812_123456789") && !PhonePhotos.IsSlot("GA411_") && !PhonePhotos.IsSlot("GA411_1a")
            && !PhonePhotos.IsSlot("GA999_1") && !PhonePhotos.IsSlot("GA411_12345678901"),"the known slot names only");
        var pixels = new System.Windows.Media.Imaging.WriteableBitmap(64,48,96,96,System.Windows.Media.PixelFormats.Bgr32,null);
        var encoder = new System.Windows.Media.Imaging.JpegBitmapEncoder();
        encoder.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(pixels));
        byte[] jpeg;
        using (var m = new MemoryStream()) { encoder.Save(m); jpeg = m.ToArray(); }
        string data = Path.Combine(root,"data"), storage = Path.Combine(data,"7952987A","storage");
        Directory.CreateDirectory(storage);
        var header = new byte[300]; header[10] = 0xff; header[11] = 0xd8; header[12] = 0xff;
        File.WriteAllBytes(Path.Combine(storage,"GA411_3"),header.Concat(jpeg).Concat(new byte[64]).ToArray());
        File.WriteAllBytes(Path.Combine(storage,"GA412_1"),new byte[]{1,2,3,4,5});
        File.WriteAllBytes(Path.Combine(storage,"settings"),jpeg);
        var list = PhonePhotos.List(data);
        need(list.Count == 2 && list.All(f => f.Name.StartsWith("GA41",StringComparison.Ordinal)),"the slots of the storage folder only");
        string linked = Path.Combine(root,"linked");
        need(CliPromiseChecks.Junction(linked,data),"a link to the data folder");
        try {
            need(PhonePhotos.List(linked).Count == 0,"a true link is followed");
            FolderPath.CloudProbe = path => true;
            need(PhonePhotos.List(linked).Count == 2,"the photos of a folder that OneDrive keeps are missing");
        } finally { FolderPath.CloudProbe = null; Directory.Delete(linked); }
        var photo = list.Single(f => f.Name == "GA411_3");
        var full = PhonePhotos.Read(photo,0);
        need(full.PixelWidth == 64 && full.PixelHeight == 48 && full.IsFrozen,"a picture behind a header and a false marker");
        need(PhonePhotos.Read(photo,32).PixelWidth == 32,"a thumbnail");
        bool refused = false;
        try { PhonePhotos.Read(list.Single(f => f.Name == "GA412_1"),0); } catch (InvalidDataException) { refused = true; }
        need(refused,"a slot without a picture is refused");
        string png = Path.Combine(root,"out.png");
        PhonePhotos.ExportPng(full,png);
        need(File.Exists(png) && File.ReadAllBytes(png)[1] == (byte)'P',"exported as PNG");
        refused = false;
        try { PhonePhotos.ExportPng(full,png); } catch (IOException) { refused = true; }
        need(refused,"an existing file is never overwritten");
        File.WriteAllText(png,"former");
        refused = false;
        using (File.Open(png,FileMode.Open,FileAccess.ReadWrite,FileShare.None))
            try { PhonePhotos.Export(full,png); } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; refused = true; }
        need(refused && File.ReadAllText(png) == "former" && Directory.GetFiles(root,".indica-*").Length == 0,"a file Windows holds stays as it was");
        refused = false;
        try { PhonePhotos.Export(null,png); } catch (ArgumentException) { refused = true; }
        need(refused && File.Exists(png) && File.ReadAllText(png) == "former" && Directory.GetFiles(root,".indica-*").Length == 0,"an export that fails leaves the file it would replace");
        PhonePhotos.Export(full,png);
        need(File.ReadAllBytes(png)[1] == (byte)'P' && Directory.GetFiles(root,".indica-*").Length == 0,"an export takes the place of the file chosen");
        string all = Path.Combine(root,"all"); Directory.CreateDirectory(all);
        File.WriteAllBytes(Path.Combine(storage,"GA411_4"),File.ReadAllBytes(Path.Combine(storage,"GA411_3")));
        File.SetLastWriteTimeUtc(Path.Combine(storage,"GA411_4"),File.GetLastWriteTimeUtc(Path.Combine(storage,"GA411_3")));
        Problem left = null;
        try { PhonePhotos.ExportAll(data,all); } catch (Problem e) { left = e; }
        need(left != null && left.Message == "photosUnread" && (int)left.Args[0] == 1,"an unreadable photo left out of the export without a word");
        need(Directory.GetFiles(all).Length == 2 && Directory.GetFiles(all).All(f => File.ReadAllBytes(f)[1] == (byte)'P'),"the other photos exported, two of the same second included");
        File.Delete(Path.Combine(storage,"GA412_1"));
        PhonePhotos.ExportAll(data,all);
        need(Directory.GetFiles(all).Length == 4,"a second export beside the first");
        Shell.GalleryNavigationChecks(Path.Combine(root,"gallery-navigation"));
        Console.WriteLine("photos: the phone's slots read behind their header, as thumbnails and PNG exports; Photos and Screenshots Show all pages every older tile in place");
    }
    internal static void Saves(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("saveDetails: " + what); };
        var head = new byte[296];
        BitConverter.GetBytes((uint)1765000000).CopyTo(head,SaveFiles.SavedAt);
        BitConverter.GetBytes((uint)(0.379 * 4294967296.0)).CopyTo(head,SaveFiles.ProgressAt);
        var slot = new SaveSlot();
        SaveFiles.Details(slot,head);
        need(slot.Saved.HasValue && slot.Saved.Value.Year == 2025 && slot.Progress.HasValue && Math.Abs(slot.Progress.Value - 0.379) < 0.0001,"the time and progress of the header");
        var odd = new SaveSlot();
        SaveFiles.Details(odd,new byte[296]);
        need(!odd.Saved.HasValue && !odd.Progress.HasValue,"no time, no progress");
        string data = Path.Combine(root,"data"), history = Path.Combine(root,"history");
        Directory.CreateDirectory(Path.Combine(data,"a"));
        File.WriteAllText(Path.Combine(data,"a","one"),"1");
        need(!Archives.Unchanged(data,history),"no snapshot yet: not unchanged");
        string first = Archives.Write(data,history,"build","beforeLaunch",null);
        need(Archives.Unchanged(data,history),"the same files: unchanged");
        File.WriteAllText(Path.Combine(data,"a","one"),"2");
        need(!Archives.Unchanged(data,history),"a changed file");
        File.WriteAllText(Path.Combine(data,"a","one"),"1");
        File.WriteAllText(Path.Combine(data,"a","two"),"x");
        need(!Archives.Unchanged(data,history),"an added file");
        Archives.Pin(history,first,true);
        need(Archives.Pinned(history).Contains(Path.GetFileName(first)),"pinned");
        var prefs = new Preferences { recent = 1, days = 0 };
        for (int i = 0; i < 3; i++) { File.WriteAllText(Path.Combine(data,"a","one"),"v" + i); Archives.Write(data,history,"build","afterExit",null); System.Threading.Thread.Sleep(20); }
        Archives.Prune(history,prefs);
        var left = Archives.History(history);
        need(left.Count == 2 && left.Any(s => s.Path == first),"the pinned snapshot outlives the retention");
        string pinned = Path.Combine(history,Archives.PinsFile), names = File.ReadAllText(pinned);
        Action<string> untouched = why => {
            Archives.Prune(history,new Preferences { recent = 0, days = 0 });
            need(Archives.History(history).Count == 2,"copies deleted while the pinned ones are unknown: " + why);
            string said = null;
            try { Archives.Pin(history,first,false); } catch (Problem e) { said = e.Message; }
            need(said == "pinsUnreadable","pinning over a list that was not read: " + why);
        };
        foreach (string broken in new[]{ "","{","null",new string(' ',(1 << 20) + 1) }) {
            File.WriteAllText(pinned,broken); untouched(broken.Trim() + " in " + broken.Length + " characters");
            need(File.ReadAllText(pinned) == broken,"the list that was not read is written over");
        }
        File.WriteAllText(pinned,names);
        using (File.Open(pinned,FileMode.Open,FileAccess.ReadWrite,FileShare.None)) untouched("held by another program");
        need(Archives.Pinned(history).Contains(Path.GetFileName(first)),"still pinned");
        Archives.Pin(history,first,false);
        string held = Archives.History(history)[0].Path;
        Archives.Write(data,history,"build","afterExit",null);
        using (new FileStream(held,FileMode.Open,FileAccess.Read,FileShare.Read)) Archives.Prune(history,prefs);
        left = Archives.History(history);
        need(left.Count == 2 && left.Any(s => s.Path == held) && left.All(s => s.Path != first),"an old copy held by another program waits, the others go");
        Archives.Prune(history,prefs);
        need(Archives.History(history).Count == 1,"free again, it goes");
        string asked = Archives.Write(data,history,"build","manual",null), named = Archives.Write(data,history,"build","afterExit",null);
        Archives.Relabel(named,"Before the bridge");
        Archives.Prune(history,new Preferences { recent = 0, days = 0 });
        need(Archives.History(history).Select(s => s.Path).OrderBy(x => x,StringComparer.Ordinal).SequenceEqual(new[]{ asked,named }.OrderBy(x => x,StringComparer.Ordinal)),"a copy the player made or named goes with the automatic ones");
        string copies = Path.Combine(root,"copies");
        string snap = Archives.History(history)[0].Path;
        for (int i = 0; i < SaveCopy.Kept + 3; i++) {
            string made = SaveCopy.Put(snap,copies);
            need(made != null && File.Exists(made),"a copy");
        }
        SaveCopy.Put(snap,copies);
        need(Directory.GetFiles(copies,"*.zip").Length == SaveCopy.Kept && Directory.GetFiles(copies,"*.part").Length == 0,"the newest copies kept");
        need(SaveCopy.Put(snap,null) == null && SaveCopy.Put(snap,"relative") == null,"no folder, no copy");
        Console.WriteLine("saveDetails: header time and progress; unchanged snapshots skipped; pinned ones kept; copies after a session, the newest kept");
    }
    static void VramRays(VramFit.Model m,Func<string,double,string,int,int,VramFit.Card> card,Func<VramFit.Card,VramFit.Card> calibrated) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("vramFit, ray tracing: " + what); };
        Func<VramFit.Result,string,long> cost = (r,part) => { int at = r.Parts.IndexOf(part); return at < 0 ? 0 : r.Costs[at]; };
        var on = new VramFit.Choice { Upscaler = "dlss", DlssMode = "quality", DlssPreset = "k", FrameGeneration = "off" };
        var off = on.Copy(); off.RayTracing = false;
        foreach (var at in new[]{Tuple.Create("NVIDIA GeForce RTX 3070",8.0),Tuple.Create("NVIDIA GeForce RTX 4070",12.0),Tuple.Create("NVIDIA GeForce RTX 5080",16.0)})
            foreach (string console in new[]{"series-s","series-x"}) {
                var c = calibrated(card(at.Item1,at.Item2,console,1920,1080));
                VramFit.Result with = VramFit.Measure(c,on), without = VramFit.Measure(c,off);
                long rays = console == "series-s" ? m.RaysS : m.RaysX;
                string what = at.Item1 + ", " + console;
                need(with.Estimate == (console == "series-s" ? m.SeriesS : m.SeriesX)[at.Item2 < 12 ? 0 : 1],what + ": the total as calibrated, " + with.Estimate);
                need(rays > 0 && cost(with,VramFit.Rays) == rays && !without.Parts.Contains(VramFit.Rays),what + ": a line of its own, " + cost(with,VramFit.Rays));
                need(cost(with,"console") == cost(without,"console") && with.Estimate - without.Estimate == rays,what + ": only that line goes");
            }
        var six = card("NVIDIA GeForce RTX 2060",6,"series-s",1920,1080); calibrated(six);
        var light = new VramFit.Choice { Upscaler = "dlss", DlssMode = "performance", DlssPreset = "default", FrameGeneration = "off", TextureDetail = 2 };
        var least = light.Copy();
        need(VramFit.Measure(six,light).Verdict == "over" && !VramFit.Measure(six,light).BelowMinimum && VramFit.Reduce(six,least).SequenceEqual(new[]{VramFit.Rays}) && !least.RayTracing
            && VramFit.Measure(six,least).Verdict != "over","6 GB at the lightest settings: ray tracing is what is left, and it is enough (" + VramFit.Measure(six,light).Estimate + ", "
            + VramFit.Measure(six,least).Estimate + " of " + VramFit.Measure(six,least).Budget + ")");
        six.CardBudget = 4000;
        need(VramFit.Reduce(six,light.Copy()).Contains(VramFit.Rays) && VramFit.Measure(six,light).BelowMinimum,"6 GB still over after every offer: told so");
        need(light.RayTracing && light.DlssMode == "performance","measuring turns nothing off");

        Func<double,string,int,int,VramFit.Choice,string> offers = (gib,console,w,h,g) => {
            var reduced = g.Copy();
            string said = String.Join(",",VramFit.Reduce(calibrated(card("NVIDIA GeForce RTX 3070",gib,console,w,h)),reduced));
            return said + "|" + reduced.DlssMode + "|" + (reduced.RayTracing ? "on" : "off");
        };
        need(offers(8,"series-s",1920,1080,on) == "|quality|on","nothing offered where it fits");
        need(offers(8,"series-x",2560,1440,on) == "upscaler_mode|balanced|on","8 GB, Series X, ray tracing kept where a smaller size drawn is enough: " + offers(8,"series-x",2560,1440,on));
        var tighter = card("NVIDIA GeForce RTX 3070",8,"series-x",2560,1440); tighter.CardBudget = 6750;
        var alone = on.Copy();
        need(VramFit.Reduce(calibrated(tighter),alone).SequenceEqual(new[]{VramFit.Rays}) && alone.DlssMode == "quality" && !alone.RayTracing,"8 GB, Series X, held to 6750 MB: the size drawn left alone where ray tracing is enough");
        var native = on.Copy(); native.Upscaler = "off";
        need(!offers(8,"series-x",2560,1440,native).Contains(VramFit.Mode),"no upscaler, no size to offer: " + offers(8,"series-x",2560,1440,native));

        Func<int,VramFit.Card> held = mb => { var ten = card("NVIDIA GeForce RTX 3080",10,"series-x",3840,2160); ten.ObservedBudget = mb; return calibrated(ten); };
        string[] sizes = { "quality", "balanced", "performance" };
        for (int mb = 6000; mb <= 10800; mb += 50) {
            var c = held(mb); var lowered = on.Copy();
            var done = VramFit.Reduce(c,lowered);
            int at = Array.IndexOf(sizes,lowered.DlssMode);
            Func<string,bool,bool> over = (mode,traced) => { var g = on.Copy(); g.DlssMode = mode; g.RayTracing = traced; return VramFit.Measure(c,g).Verdict == "over"; };
            need(at >= 0 && done.Contains(VramFit.Mode) == at > 0 && done.Contains(VramFit.Rays) == !lowered.RayTracing,mb + " MB: " + String.Join(",",done) + ", " + lowered.DlssMode);
            need(sizes.Take(at).All(mode => over(mode,lowered.RayTracing)),"4K Quality with " + mb + " MB: " + lowered.DlssMode + " offered, ray tracing " + lowered.RayTracing + ", where a larger size drawn is enough");
            need(lowered.RayTracing || over("performance",true),mb + " MB: ray tracing offered where a smaller size drawn was enough");
        }
        var step = on.Copy();
        need(VramFit.Reduce(held(8350),step).SequenceEqual(new[]{VramFit.Mode,VramFit.Rays}) && step.DlssMode == "balanced" && !step.RayTracing,"10 GB with 8350 MB, 4K Quality: Balanced is enough once ray tracing is off, not " + step.DlssMode);

        var settings = GraphicsSettings.Defaults();
        var identity = VramFit.Identity(calibrated(card("NVIDIA GeForce RTX 3070",8,"series-s",1920,1080)),settings,0);
        need(identity.Count == 16 && identity["rayTracing"] == "on","the last run is kept with ray tracing on: " + identity.Count);
        settings.RayTracingMode = "off";
        var rayless = VramFit.Identity(calibrated(card("NVIDIA GeForce RTX 3070",8,"series-s",1920,1080)),settings,0);
        need(rayless["rayTracing"] == "off" && !VramFit.Choice.Of(settings,null).RayTracing && !VramFit.Choice.Of(GraphicsSettings.Defaults(),new Gpu { name = "NVIDIA GeForce GTX 1080", vendor = 0x10de, dxr = 10 }).RayTracing,"off in the settings, or on a card that cannot");
        Func<Dictionary<string,string>,VramFit.Seen> run = kept => VramFit.Seen.Parse("{\"schema\":1,\"gpu\":\"g\",\"driverVersion\":\"d\",\"settings\":" + Files.Json.Serialize(kept)
            + ",\"windows\":3,\"peakUsedMb\":6900,\"medianUsedMb\":5100,\"medianBudgetMb\":7200,\"maxPressureLevel\":1,\"overTargetSamples\":0,\"totalSamples\":45}");
        var older = new Dictionary<string,string>(identity); older.Remove("rayTracing");
        need(run(identity).Same(identity) && !run(identity).Same(rayless) && run(older) != null && !run(older).Same(identity) && !run(older).Same(rayless),
            "a run with ray tracing says nothing of the settings without it; an older record says nothing of either");
    }
    internal static void Vram() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("vramFit: " + what); };
        GpuFamilyChecks.Architectures();
        var m = VramFit.Calibrated;
        need(m.ReservePercent == 12 && m.Split == 10240 && m.SeriesS[0] == 5980 && m.SeriesX[0] == 6780 && m.SeriesX[1] == 7200 && m.Fg[2] == 390 && m.Scales["balanced"][0] == 58
            && m.Scales.Count == 6,"the calibrated model is embedded");
        need(m.Budget(8192,0,0) == 7209 && m.Budget(16384,0,0) == 14784 && m.Budget(8192,6900,0) == 6900 && m.Budget(8192,0,5500) == 5500,"budgets: 12% kept, 960 to 1600 MB");
        Func<string,double,string,int,int,VramFit.Card> card = (name,gib,console,w,h) => new VramFit.Card { Vram = (long)(gib * (1L << 30)),
            Rtx = name.Contains("RTX") && name.StartsWith("NVIDIA",StringComparison.Ordinal), Vendor = name.StartsWith("AMD",StringComparison.Ordinal) ? 0x1002 : name.StartsWith("NVIDIA",StringComparison.Ordinal) ? 0x10de : 0,
            Arch = GpuFamily.Architecture(name), Console = console, Width = w, Height = h };
        Func<VramFit.Card,VramFit.Card> calibrated = c => {
            c.StreamMib = (long)Math.Floor(m.AutoStream(m.Budget(c.Vram >> 20,c.ObservedBudget,c.CardBudget),c.Vram,c.Console != "series-s"));
            return c;
        };
        var cases = new[] {
            new object[]{"observed 7200 MB on 8 GB","NVIDIA GeForce RTX 3070",8.0,"series-s",1920,1080,"auto","quality",false,"off",null,false,false,"default",0,false,0,7200,5980L,7200L,"fits",""},
            new object[]{"Radeon 8 GB at 7378 MB","AMD Radeon RX 6600",8.0,"series-s",1920,1080,"auto","quality",false,"off",null,false,false,"default",0,false,0,7378,6240L,7378L,"fits",""},
            new object[]{"Series X 1440p Quality, RR and DLSS FG","NVIDIA GeForce RTX 3070",8.0,"series-x",2560,1440,"dlss","quality",true,"2x","dlss",false,false,"default",0,false,0,6900,8376L,6900L,"over","ray_reconstruction,frame_generation,upscaler_mode"},
            new object[]{"8017 MB reported","NVIDIA GeForce RTX 3070",7.8291015625,"series-x",2560,1440,"dlss","quality",true,"2x","dlss",false,false,"default",0,false,0,0,8376L,7055L,"over","ray_reconstruction,frame_generation,upscaler_mode"},
            new object[]{"Pro detail at 1440p","NVIDIA GeForce RTX 4070",12.0,"series-x",2560,1440,"dlss","quality",true,"2x","dlss",false,false,"default",0,true,0,0,10076L,10814L,"fits",""},
            new object[]{"FSR Quality and FSR FG","AMD Radeon RX 6700 XT",12.0,"series-x",2560,1440,"fsr","quality",false,"2x","fsr",false,false,"default",0,false,0,0,8578L,10814L,"fits",""},
            new object[]{"XeSS native on a capped card","AMD Radeon RX 6700 XT",12.0,"series-x",2560,1440,"xess","dlaa",false,"2x","xess",false,false,"default",0,false,6660,11000,10244L,6660L,"over","frame_generation,upscaler_mode,ray_tracing"},
            new object[]{"over threshold below 150 MB","NVIDIA GeForce RTX 3070",8.0,"series-s",1920,1080,"auto","quality",false,"off",null,false,false,"default",0,false,5831,0,5980L,5831L,"tight",""},
            new object[]{"over threshold at 150 MB","NVIDIA GeForce RTX 3070",8.0,"series-s",1920,1080,"auto","quality",false,"off",null,false,false,"default",0,false,5830,0,5980L,5830L,"over","ray_tracing"},
            new object[]{"exact margin","NVIDIA GeForce RTX 3070",8.0,"series-s",1920,1080,"auto","quality",false,"off",null,false,false,"default",0,false,6378,0,5980L,6378L,"tight",""},
            new object[]{"one MB past the margin","NVIDIA GeForce RTX 3070",8.0,"series-s",1920,1080,"auto","quality",false,"off",null,false,false,"default",0,false,6379,0,5980L,6379L,"fits",""},
            new object[]{"model M on Ampere with memory to spare","NVIDIA GeForce RTX 3070",8.0,"series-s",1920,1080,"auto","performance",false,"off",null,false,false,"m",0,false,0,0,5800L,7209L,"tight","dlss_preset"},
            new object[]{"FSR ignores the DLSS model and RR","NVIDIA GeForce RTX 2070",8.0,"series-s",1920,1080,"fsr","quality",true,"off",null,false,false,"l",0,false,0,0,5980L,7209L,"fits",""},
            new object[]{"Series S Quality, RR, FG 2x, Frame Warp, model M","NVIDIA GeForce RTX 3070",8.0,"series-s",1920,1080,"dlss","quality",true,"2x",null,true,false,"m",0,false,0,0,6670L,7209L,"fits",""},
            new object[]{"Series X 1440p Performance","NVIDIA GeForce RTX 3070",8.0,"series-x",2560,1440,"dlss","performance",false,"off",null,false,false,"default",0,false,0,0,6949L,7209L,"tight",""},
            new object[]{"RTX 5080 Series X 1440p, RR and FG 2x","NVIDIA GeForce RTX 5080",16.0,"series-x",2560,1440,"dlss","quality",true,"2x",null,false,false,"default",0,false,0,0,8976L,14784L,"fits",""},
            new object[]{"1440p ultra quality gives up FG 3x","NVIDIA GeForce RTX 4060",8.0,"series-s",2560,1440,"auto","ultra quality",false,"3x",null,false,false,"default",0,false,0,0,7763L,7209L,"over","frame_generation"},
            new object[]{"RTX 5060 Series X 4K native, FG 4x","NVIDIA GeForce RTX 5060",8.0,"series-x",3840,2160,"auto","dlaa",false,"4x",null,false,false,"default",0,false,0,0,13103L,7209L,"over","frame_generation,upscaler_mode,ray_tracing"},
            new object[]{"RTX 4070 Series X 4K, RR, FG 2x, model M","NVIDIA GeForce RTX 4070",12.0,"series-x",3840,2160,"auto","quality",true,"2x",null,false,false,"m",0,false,0,0,11820L,10814L,"over","ray_reconstruction,frame_generation"},
            new object[]{"RTX 5080 Series X 4K with every frame feature","NVIDIA GeForce RTX 5080",16.0,"series-x",3840,2160,"auto","dlaa",true,"4x",null,true,false,"l",0,false,0,0,14539L,14784L,"tight",""},
            new object[]{"Radeon ultrawide: Frame Warp counts, NVIDIA's features do not","AMD Radeon RX 9070 XT",16.0,"series-x",3440,1440,"auto","dlaa",true,"2x",null,true,true,"m",0,false,0,0,12034L,14784L,"fits",""},
            new object[]{"workstation Ampere model L at 16 GB","NVIDIA RTX A4000",16.0,"series-s",1920,1080,"auto","quality",false,"off",null,false,false,"l",0,false,0,0,6150L,14784L,"tight","dlss_preset"},
            new object[]{"trim stops at tight","NVIDIA GeForce RTX 3070",8.0,"series-s",2560,1440,"auto","performance",true,"2x",null,true,false,"default",0,false,6700,0,7025L,6700L,"over","ray_reconstruction"},
            new object[]{"RTX 3080 Series X 4K Quality","NVIDIA GeForce RTX 3080",10.0,"series-x",3840,2160,"auto","quality",false,"off",null,false,false,"default",0,false,0,9283,10060L,9283L,"over","upscaler_mode"},
            new object[]{"RTX 3080 Series X 4K Performance","NVIDIA GeForce RTX 3080",10.0,"series-x",3840,2160,"auto","performance",false,"off",null,false,false,"default",0,false,0,9283,8527L,9283L,"fits",""},
            new object[]{"RTX 4070 Series X 4K Quality","NVIDIA GeForce RTX 4070",12.0,"series-x",3840,2160,"auto","quality",false,"off",null,false,false,"default",0,false,0,11176,10480L,11176L,"tight",""},
        };
        foreach (var k in cases) {
            string name = (string)k[0];
            var c = card((string)k[1],(double)k[2],(string)k[3],(int)k[4],(int)k[5]);
            c.CardBudget = (int)k[16]; c.ObservedBudget = (int)k[17];
            calibrated(c);
            var g = new VramFit.Choice { Upscaler = (string)k[6], DlssMode = (string)k[7], RayReconstruction = (bool)k[8], FrameGeneration = (string)k[9],
                FrameGenerator = (string)k[10], FrameWarp = (bool)k[11], NeuralRendering = (bool)k[12], DlssPreset = (string)k[13], TextureDetail = (int)k[14], ProDetail = (bool)k[15] };
            var r = VramFit.Measure(c,g);
            need(r.Estimate == (long)k[18] && r.Budget == (long)k[19] && r.Verdict == (string)k[20],name + ": " + r.Estimate + " of " + r.Budget + " MB, " + r.Verdict);
            string trims = String.Join(",",VramFit.Reduce(c,g.Copy()));
            need(trims == (string)k[21],name + ": trimmed " + trims);
        }
        var own = card("NVIDIA GeForce RTX 3070",8,"series-s",1920,1080);
        var quality = new VramFit.Choice { Upscaler = "dlss", DlssMode = "quality", DlssPreset = "k", FrameGeneration = "off" };
        need(VramFit.Measure(own,quality).Estimate == 5980 + 113,"the title's pool on an 8 GB card counts against the calibrated 3600 MB");
        own.StreamMib = 2403;
        need(VramFit.Measure(own,quality).Estimate == 5980 - 359,"a third of the card for streaming takes off");
        own.StreamMib = 3600; own.RenderWidth = 1280; own.RenderHeight = 720;
        need(VramFit.Measure(own,quality).Estimate == 5980,"the render size stands for the mode");
        var big = card("NVIDIA GeForce RTX 5080",16,"series-x",1920,1080);
        big.StreamMib = 8192;
        need(VramFit.Measure(big,quality).Estimate == VramFit.Measure(card("NVIDIA GeForce RTX 5080",16,"series-x",1920,1080),quality).Estimate + 587,"a raised pool costs");
        Func<string,long,long,string,long,long> pool = (console,mb,process,mode,asked) => VramFit.StreamTarget(m,new VramFit.Card { Vram = mb << 20, Console = console },mode,asked,process << 20,null);
        need(new[]{"series-s","series-x"}.All(c => pool(c,8192,8192,null,0) == 3600 && pool(c,7957,7189,null,0) == 3594 && pool(c,5955,5187,null,0) == 2593 && pool(c,8192,1024,null,0) == 1536
            && pool(c,4096,1024,null,0) == 1024 && pool(c,8192,8192,null,3500) == 3500 && pool(c,8017,7249,"reduced",0) == 2416 && pool(c,8192,8192,"game",0) == 0 && pool(c,12242,11474,null,0) == 0),
            "the engine's streaming target: half the card under 10 GB, 3600 MB at most, a quarter of the card at least");
        var nominal = card("NVIDIA GeForce RTX 3070",7.5,"series-x",3840,2160);
        need(!VramFit.Measure(nominal,quality).BelowMinimum,"a nominal 8 GB card is not below the minimum");
        var six = card("NVIDIA GeForce RTX 2060",6,"series-s",1920,1080); six.CardBudget = 4000;
        var sixFit = VramFit.Measure(six,quality);
        need(sixFit.Verdict == "over" && sixFit.BelowMinimum,"6 GB capped at 4000 MB: over, below the minimum (" + sixFit.Estimate + "/" + sixFit.Budget + ")");
        var heavyLoad = new VramFit.Choice { Upscaler = "dlss", DlssMode = "dlaa", DlssPreset = "m", FrameGeneration = "4x", RayReconstruction = true, FrameWarp = true, NeuralRendering = true };
        var c8 = calibrated(card("NVIDIA GeForce RTX 3070",8,"series-x",3840,2160));
        var probe = heavyLoad.Copy();
        var trimmed = VramFit.Reduce(c8,probe);
        need(trimmed.SequenceEqual(VramFit.Trims),"trimmed in order, ray tracing last: " + String.Join(",",trimmed));
        need(probe.DlssPreset == "default" && heavyLoad.RayReconstruction,"the choice measured left as it was");
        Func<double,double,int,long> neural = (gb,scale,passes) => {
            var one = quality.Copy(); one.NeuralRendering = true; one.NeuralScale = scale; one.NeuralPasses = passes;
            var fit = VramFit.Measure(card("NVIDIA GeForce RTX 5080",gb,"series-x",1920,1080),one);
            return fit.Costs[fit.Parts.IndexOf("neural_rendering")];
        };
        need(neural(16,1,1) == 270 && neural(16,0.5,1) == 158 && neural(16,1,3) == 810 && neural(8,1,3) == 270,
            "DLSS 5 by its working size and passes, one pass on 8 GB");
        var rtx50 = new Gpu { name = "NVIDIA GeForce RTX 5080", vendor = 0x10de };
        var nrSettings = GraphicsSettings.Defaults();
        need(!VramFit.Choice.Of(nrSettings,rtx50).NeuralRendering,"DLSS 5 off by default");
        nrSettings.SetSwitch("dlss_nr","auto"); nrSettings.SetSwitch("dlss_nr_scale","75"); nrSettings.SetSwitch("dlss_nr_passes","2");
        var nrChoice = VramFit.Choice.Of(nrSettings,rtx50);
        need(nrChoice.NeuralRendering && nrChoice.NeuralScale == 0.75 && nrChoice.NeuralPasses == 2,"DLSS 5 on Auto counts, at the size and passes chosen");
        var rtx40 = new Gpu { name = "NVIDIA GeForce RTX 4070", vendor = 0x10de };
        var rtx30 = new Gpu { name = "NVIDIA GeForce RTX 3090", vendor = 0x10de };
        string rtx40Rule = Environment.GetEnvironmentVariable(Dlss5.OnRtx40);
        try {
            Environment.SetEnvironmentVariable(Dlss5.OnRtx40,null);
            need(VramFit.Choice.Of(nrSettings,rtx40).NeuralRendering && !VramFit.Choice.Of(nrSettings,rtx30).NeuralRendering,"DLSS 5 from an RTX 40 on");
            need(Dlss5.Unlocked(rtx40,null) && !Dlss5.Unlocked(rtx50,null) && !Dlss5.Unlocked(rtx30,null),"DLSS 5 unlocked on an RTX 40 alone");
            Func<object,Dictionary<string,object>> told = unofficial => new Dictionary<string,object> { {"neural_rendering",new Dictionary<string,object> { {"unofficial",unofficial} }} };
            need(Dlss5.Unlocked(rtx40,told(null)) && Dlss5.Unlocked(rtx40,told(true)) && !Dlss5.Unlocked(rtx40,told(false)),"no longer where NVIDIA's own runs");
            Environment.SetEnvironmentVariable(Dlss5.OnRtx40,"0");
            need(!VramFit.Choice.Of(nrSettings,rtx40).NeuralRendering && !Dlss5.Unlocked(rtx40,null) && VramFit.Choice.Of(nrSettings,rtx50).NeuralRendering,"DLSS 5 on RTX 50 alone by the old rule");
        } finally { Environment.SetEnvironmentVariable(Dlss5.OnRtx40,rtx40Rule); }
        need(VramFit.Reduce(calibrated(card("NVIDIA GeForce RTX 4090",24,"series-x",3840,2160)),quality).Count == 0,"nothing trimmed when it fits");
        var rays = GraphicsSettings.Defaults();
        rays.Upscaler = "dlss"; rays.DlssMode = "quality"; rays.DlssPreset = "k"; rays.FrameGeneration = "off"; rays.RayReconstruction = true;
        Func<string,GraphicsSettings,VramFit.Result> traced = (mode,g) => {
            g.RayTracingMode = mode;
            return VramFit.Measure(calibrated(card("NVIDIA GeForce RTX 2070",8,"series-x",2560,1440)),VramFit.Choice.Of(g,null));
        };
        need(new[]{null,"console","dxr"}.All(mode => traced(mode,rays).Parts.Contains("ray_reconstruction")),"Ray Reconstruction counts with ray tracing");
        long with = traced("dxr",rays).Estimate, without = traced("off",rays).Estimate;
        need(!traced("off",rays).Parts.Contains("ray_reconstruction") && !traced("off",rays).Flagged.Contains("ray_reconstruction") && without < with,
            "Ray Reconstruction holds no memory without ray tracing: " + without + " MB, " + with + " MB with it");
        rays.RayReconstruction = false;
        need(traced("off",rays).Estimate == without && traced("dxr",rays).Estimate == without + m.RaysX,"without ray tracing, Ray Reconstruction changes nothing; with it alone, only ray tracing's own line is added");
        VramRays(m,card,calibrated);
        var gs = GraphicsSettings.Defaults();
        gs.Upscaler = "dlss"; gs.FrameGeneration = "4x"; gs.FrameWarp = true; gs.DlssPreset = "m"; gs.SetSwitch("dlss_nr","on");
        var keys = new[]{"dlss_rr","frame_warp","dlss_preset","dlss_nr"};
        var held = keys.Select(k => gs.Field(k)).ToArray();
        need(held[0] == null,"ray reconstruction left unset");
        string drawn = gs.DlssMode, tracing = gs.RayTracingMode;
        var smaller = new VramFit.Choice { DlssMode = "performance" };
        var before = new VramFit.Before(gs,VramFit.Trims,smaller);
        foreach (string trim in VramFit.Trims) VramFit.Apply(gs,trim,smaller);
        need(drawn != "performance" && tracing != "off" && gs.DlssMode == "performance" && gs.RayTracingMode == "off","the size drawn and ray tracing applied");
        need(!gs.RayReconstruction && !gs.FrameWarp && gs.DlssPreset == "default" && gs.FrameGeneration == "off" && gs.SwitchWord("dlss_nr") == "off","each trim applied");
        before.Restore(gs);
        need(keys.Select(k => gs.Field(k)).SequenceEqual(held) && gs.FrameGeneration == "4x" && gs.DlssMode == drawn && gs.RayTracingMode == tracing,"undone exactly: " + gs.DlssMode + "," + gs.RayTracingMode + "," + String.Join(",",keys.Select(k => Convert.ToString(gs.Field(k)))));
        var x1440 = calibrated(card("NVIDIA GeForce RTX 3070",8,"series-x",2560,1440));
        x1440.RenderWidth = 1707; x1440.RenderHeight = 960;
        var line = new VramFit.Choice { Upscaler = "dlss", DlssMode = "quality", DlssPreset = "k", FrameGeneration = "2x", RayReconstruction = true };
        string said = VramFit.Line(VramFit.Measure(x1440,line),x1440,line);
        need(said != null && said.StartsWith("Config fit: over (est. ",StringComparison.Ordinal) && said.Contains("GB usable on 8 GB ampere; active: console=series-x, ray_tracing, resolution=2560x1440, render=1707x960")
            && said.Contains("ray_reconstruction, frame_generation=2x)"),said ?? "no line");
        need(VramFit.Line(VramFit.Measure(card("NVIDIA GeForce RTX 4090",24,"series-s",1920,1080),quality),card("NVIDIA GeForce RTX 4090",24,"series-s",1920,1080),quality) == null,"no line when it fits");
        var seen = VramFit.Seen.Parse("{\"schema\":1,\"gpu\":\"NVIDIA GeForce RTX 3070\",\"driverVersion\":\"32.0.15.6614\",\"settings\":{\"console\":\"series-s\",\"cardBudget\":\"0\"},"
            + "\"windows\":3,\"peakUsedMb\":6900,\"medianUsedMb\":5100,\"medianBudgetMb\":7200,\"maxPressureLevel\":1,\"overTargetSamples\":0,\"totalSamples\":45}");
        need(seen != null && seen.Calm && seen.PeakUsedMb == 6900 && seen.MedianBudgetMb == 7200 && seen.Same(new Dictionary<string,string>{{"console","series-s"},{"cardBudget","0"}})
            && !seen.Same(new Dictionary<string,string>{{"console","series-x"},{"cardBudget","0"}}),"the last run read");
        need(VramFit.Seen.Parse("{\"schema\":1,\"gpu\":\"x\",\"driverVersion\":\"1\",\"settings\":{},\"windows\":2,\"peakUsedMb\":1,\"medianUsedMb\":1,\"medianBudgetMb\":1,"
            + "\"maxPressureLevel\":0,\"overTargetSamples\":0,\"totalSamples\":1}") == null && VramFit.Seen.Parse("{\"schema\":2}") == null,"too short or newer records left aside");
        var pressed = VramFit.Seen.Parse("{\"schema\":1,\"gpu\":\"g\",\"driverVersion\":\"d\",\"settings\":{},\"windows\":4,\"peakUsedMb\":7300,\"medianUsedMb\":6900,\"medianBudgetMb\":7200,"
            + "\"maxPressureLevel\":4,\"overTargetSamples\":9,\"totalSamples\":60}");
        need(pressed != null && !pressed.Calm,"pressure seen");
        var measured = calibrated(card("NVIDIA GeForce RTX 3070",8,"series-s",1920,1080));
        measured.Last = seen;
        var withLast = VramFit.Measure(measured,quality);
        need(Math.Abs(withLast.High - withLast.Low - 2 * VramFit.SpreadMeasured) < 1e-9 && Math.Abs(VramFit.Measure(own,quality).High - VramFit.Measure(own,quality).Low - 2 * VramFit.Spread) < 1e-9,
            "a narrower range once measured");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(l.T("vramFitValue","7.1–7.7","10.6").Contains("10.6") && l.T("vramFitOver","7.1–7.7","10.6").Contains("10.6") && l.T("vramFitPreset","M").Contains("M")
                && l.T("vramFitLast_calm","6.9","7.2").Contains("6.9") && l.T("vramFitLast_pressure","6.9","7.2").Contains("7.2")
                && l.T("vramFitMinimum").Contains("Series S") && l.T("vramFitMinimum").Contains("1080p") && !l.T("vramFitMinimum").Contains("{0}")
                && VramFit.Trims.All(t => l.T("vramFitTrim_" + t,"M").Length > 0),"the words in " + code);
        }
        Console.WriteLine("vramFit: the engine's calibrated model on the reference cases (budget, verdict, trims), the streaming pool and render size, badges, the triage line, the last run's record and range");
    }
    internal static void Clock() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("playClock: " + what); };
        var at = TimeSpan.Zero;
        var clock = new PlayClock(() => at);
        at = TimeSpan.FromSeconds(59.6); need(clock.Take() == 59,"a minute");
        at += TimeSpan.FromSeconds(0.6); need(clock.Take() == 1,"the fractions add up");
        at += TimeSpan.FromHours(3); need(clock.Take() == 120,"a sleep counts two minutes");
        at -= TimeSpan.FromMinutes(5); need(clock.Take() == 0,"a clock going back counts nothing");
        Console.WriteLine("playClock: monotonic steps, a gap over two minutes counted as two");
    }
    internal static void Search(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("gameSearch: " + what); };
        string vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\SteamLibrary\"\n\t}\n}";
        var libraries = GameSearch.SteamLibraries(vdf);
        need(libraries.Count == 2 && libraries[1] == @"C:\SteamLibrary" && libraries[0] == @"C:\Program Files (x86)\Steam","the Steam libraries (" + String.Join("|",libraries) + ")");
        string games = Path.Combine(root,"XboxGames");
        Directory.CreateDirectory(Path.Combine(games,"Title","Content"));
        File.WriteAllText(Path.Combine(games,"Title","Content",GameFolder.Manifest),"<Game/>");
        Directory.CreateDirectory(Path.Combine(games,"Deep","a","b","c"));
        File.WriteAllText(Path.Combine(games,"Deep","a","b","c",GameFolder.Manifest),"<Game/>");
        var found = GameSearch.Find(new[]{games},() => false);
        need(found.Count == 1 && found[0].EndsWith(@"Title\Content",StringComparison.OrdinalIgnoreCase),"three levels deep at most");
        need(GameSearch.Find(new[]{games},() => true).Count == 0,"stops when the time is up");
        Console.WriteLine("gameSearch: XboxGames, Games and Steam libraries, three levels, ten seconds");
    }
}

internal sealed partial class Shell {
    static byte[] GalleryPicture(bool jpeg) {
        var pixels = new System.Windows.Media.Imaging.WriteableBitmap(64,48,96,96,System.Windows.Media.PixelFormats.Bgr32,null);
        System.Windows.Media.Imaging.BitmapEncoder encoder = jpeg
            ? (System.Windows.Media.Imaging.BitmapEncoder)new System.Windows.Media.Imaging.JpegBitmapEncoder()
            : new System.Windows.Media.Imaging.PngBitmapEncoder();
        encoder.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(pixels));
        using (var stream = new MemoryStream()) { encoder.Save(stream); return stream.ToArray(); }
    }
    internal static void GalleryNavigationChecks(string root) {
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        var probe = EngineRunningProbe; EngineRunningProbe = () => false;
        string shots = Environment.GetEnvironmentVariable("COROQ_SCREENSHOTS");
        try {
            using (var fx = new ReliabilityFixture(root,"saves-gallery").Seed()) {
                string gameDir = Directory.CreateDirectory(fx.Resolve("Games/Runner")).FullName;
                File.WriteAllText(Path.Combine(gameDir,"title.exe"),"synthetic stand-in");
                string shotsDir = Directory.CreateDirectory(fx.Resolve("Screenshots")).FullName;
                Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",shotsDir);
                var game = new GameEntry { path = Path.Combine(gameDir,"title.exe"), title = "Runner", shaders = "never" };
                fx.Prefs.library.Add(game); fx.Prefs.onboarded = true; fx.Prefs.language = "en"; fx.Prefs.prepLevel = "essential";
                fx.Prefs.lastVersion = Product.Version; fx.Prefs.whatsNewSeen = Product.Version; fx.Prefs.Write(fx.Home);
                string storage = Directory.CreateDirectory(Path.Combine(fx.Data,"7952987A","storage")).FullName;
                byte[] jpeg = GalleryPicture(true), png = GalleryPicture(false);
                var now = new DateTime(2026,12,26,12,0,0,DateTimeKind.Utc);
                for (int i = 0; i <= PicturesShown; i++) {
                    string photo = Path.Combine(storage,"GA411_" + i.ToString(CultureInfo.InvariantCulture));
                    File.WriteAllBytes(photo,jpeg); File.SetLastWriteTimeUtc(photo,now.AddMinutes(i));
                    string shot = Path.Combine(shotsDir,"shot-" + i.ToString("00",CultureInfo.InvariantCulture) + ".png");
                    File.WriteAllBytes(shot,png); File.SetLastWriteTimeUtc(shot,now.AddMinutes(i));
                }
                var shell = new Shell(fx.Home,fx.Prefs,false) { view = new Size(1280,800) };
                try {
                    shell.current = game; shell.page = "details"; shell.detailsTab = "saves"; shell.Draw();
                    PumpUntil(() => shell.photoGrid != null && shell.shotGrid != null && shell.photoGrid.Children.Count == PicturesShown && shell.shotGrid.Children.Count == PicturesShown,8000,"gallery: first tiles");
                    bool gallery = shell.photoAll != null && shell.shotAll != null && shell.photoAll.Visibility == Visibility.Visible && shell.shotAll.Visibility == Visibility.Visible;
                    if (!gallery) throw new InvalidOperationException("galleryNavigation: Show all appears when more than " + PicturesShown + " items");
                    if (shell.photoMore.Visibility != Visibility.Visible || shell.photoMore.Text != shell.T("photosMore",shell.Grouped(1)))
                        throw new InvalidOperationException("galleryNavigation: photos count the one older tile: " + shell.photoMore.Text);
                    if (shell.shotEmpty.Visibility != Visibility.Visible || shell.shotEmpty.Text != shell.T("shotsMore",shell.Grouped(1)))
                        throw new InvalidOperationException("galleryNavigation: screenshots count the one older file: " + shell.shotEmpty.Text);
                    string showAll = shell.T("listShowAll",shell.Grouped(PicturesShown + 1));
                    if (Convert.ToString(shell.photoAll.Content) != showAll || Convert.ToString(shell.shotAll.Content) != showAll)
                        throw new InvalidOperationException("galleryNavigation: Show all names the full count: " + shell.photoAll.Content + " / " + shell.shotAll.Content);
                    shell.photoAll.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    shell.shotAll.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    PumpUntil(() => shell.photoGrid.Children.Count == PicturesShown + 1 && shell.shotGrid.Children.Count == PicturesShown + 1,8000,"gallery: all tiles shown");
                    if (shell.photoMore.Visibility != Visibility.Collapsed || shell.photoAll.Visibility != Visibility.Collapsed || shell.shotEmpty.Visibility != Visibility.Collapsed || shell.shotAll.Visibility != Visibility.Collapsed)
                        throw new InvalidOperationException("galleryNavigation: Show all shows the remaining tiles and hides the older-count controls");
                    int photos = shell.photoGrid.Children.Cast<Button>().Select(b => ((PhonePhotos.Photo)b.Tag).Name).Distinct().Count();
                    int shotsShown = shell.shotGrid.Children.Cast<Button>().Select(b => ((Screenshot)b.Tag).Path).Distinct().Count();
                    if (photos != PicturesShown + 1 || shotsShown != PicturesShown + 1)
                        throw new InvalidOperationException("galleryNavigation: every older photo and screenshot is reachable (" + photos + ", " + shotsShown + ")");
                    if (!File.Exists(Path.Combine(storage,"GA411_" + PicturesShown)) || !File.Exists(Path.Combine(shotsDir,"shot-" + PicturesShown.ToString("00",CultureInfo.InvariantCulture) + ".png")))
                        throw new InvalidOperationException("galleryNavigation: Show all leaves rendered sources in place");
                } finally { shell.Close(); }
            }
        } finally {
            Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",shots);
            EngineRunningProbe = probe; Motion.Still = still;
        }
        Console.WriteLine("galleryNavigation: Photos and Screenshots show the newest " + PicturesShown + " with their older counts, Show all reveals every older tile in place, and no file is changed");
    }
}

}
