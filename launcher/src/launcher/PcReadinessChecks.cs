// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class PcReadinessChecks {
    static byte[] Memory(int size,int rated,int configured) {
        var t = new byte[0x28 + 2];
        t[0] = 17; t[1] = 0x28;
        t[0x0C] = (byte)size; t[0x0D] = (byte)(size >> 8);
        t[0x15] = (byte)rated; t[0x16] = (byte)(rated >> 8);
        t[0x20] = (byte)configured; t[0x21] = (byte)(configured >> 8);
        return t;
    }
    internal static void Run() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("pcReadiness: " + what); };
        int configured, rated;
        var slow = Memory(16384,3600,2133).Concat(Memory(16384,3600,3600)).ToArray();
        need(PcReadiness.RamSpeed(slow,out configured,out rated) && configured == 2133 && rated == 3600 && PcReadiness.RamBelowRated(configured,rated),
            "a module far under its rating is told");
        need(PcReadiness.RamSpeed(Memory(16384,6000,5900),out configured,out rated) && !PcReadiness.RamBelowRated(configured,rated),"200 MT/s of slack is no warning");
        need(!PcReadiness.RamSpeed(Memory(0,3600,2133),out configured,out rated),"an empty slot says nothing");
        need(!PcReadiness.RamSpeed(new byte[]{17,2},out configured,out rated) && !PcReadiness.RamSpeed(null,out configured,out rated),"a short table is refused");

        Func<string,int,Gpu> gpu = (name,vendor) => new Gpu { name = name, vendor = vendor };
        need(PcReadiness.GpuSupport(gpu("NVIDIA GeForce RTX 5080",0x10de)) == PcReadiness.Possible.Yes
            && PcReadiness.GpuSupport(gpu("NVIDIA GeForce RTX 2070 SUPER",0x10de)) == PcReadiness.Possible.No
            && PcReadiness.GpuSupport(gpu("NVIDIA GeForce GTX 1080 Ti",0x10de)) == PcReadiness.Possible.No
            && PcReadiness.GpuSupport(gpu("AMD Radeon RX 7900 XTX",0x1002)) == PcReadiness.Possible.Yes
            && PcReadiness.GpuSupport(gpu("AMD Radeon RX 5700 XT",0x1002)) == PcReadiness.Possible.Yes
            && PcReadiness.GpuSupport(gpu("Radeon RX 580 Series",0x1002)) == PcReadiness.Possible.No
            && PcReadiness.GpuSupport(gpu("Intel(R) Arc(TM) B580 Graphics",0x8086)) == PcReadiness.Possible.Yes,"the graphics card table");
        need(PcReadiness.CpuSupport("AMD Ryzen 9 7950X 16-Core Processor") == PcReadiness.Possible.Yes
            && PcReadiness.CpuSupport("AMD Ryzen 5 3600 6-Core Processor") == PcReadiness.Possible.Likely
            && PcReadiness.CpuSupport("AMD Ryzen 5 3400G with Radeon Vega Graphics") == PcReadiness.Possible.No
            && PcReadiness.CpuSupport("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz") == PcReadiness.Possible.No
            && PcReadiness.CpuSupport("13th Gen Intel(R) Core(TM) i5-13600K") == PcReadiness.Possible.Yes
            && PcReadiness.CpuSupport("Intel(R) Core(TM) Ultra 7 265K") == PcReadiness.Possible.Yes,"the processor table");
        need(PcReadiness.BoardVendor("ASUSTeK COMPUTER INC.",null) == "asus" && PcReadiness.BoardVendor("Micro-Star International Co., Ltd.",null) == "msi"
            && PcReadiness.BoardVendor(null,"HP") == "oem" && PcReadiness.BoardVendor("Some Maker",null) == "generic","the board maker");
        need(PcReadiness.Clean("To be filled by O.E.M.") == null && PcReadiness.Clean("  ROG   STRIX ") == "ROG STRIX","OEM placeholders are left empty");
        need(PcReadiness.BiosYear("05/17/2019") == 2019 && PcReadiness.BiosYear("2023-05-17") == 2023 && !PcReadiness.BiosYear("n/a").HasValue,"the BIOS year");

        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            var legacy = new PcFacts { BoardMaker = "Micro-Star International Co., Ltd.", Firmware = "legacy", BiosDate = "03/01/2020" };
            string steps = PcReadiness.RebarAdvice(gpu("NVIDIA GeForce RTX 3080",0x10de),"AMD Ryzen 7 5800X3D 8-Core Processor",legacy,l);
            need(steps.Contains(l.T("rebarStep_msi")) && steps.Contains(l.T("rebarStepMbr")) && steps.Contains(l.T("rebarStepVbios"))
                && steps.Contains(l.T("rebarBiosOld")) && steps.Contains("\n1. "),"the BIOS steps in " + code);
            string none = PcReadiness.RebarAdvice(gpu("NVIDIA GeForce GTX 1070",0x10de),"AMD Ryzen 7 5800X3D",legacy,l);
            need(none.Contains(l.T("rebarGpuOld")) && !none.Contains("\n1. "),"no steps for a card without it in " + code);
            var facts = new PcFacts { TdrDelay = 1, RamConfigured = 2133, RamRated = 3600, CpuFeatures = PcReadiness.AllFeatures & ~1, GameMode = false,
                PowerScheme = PcReadiness.PowerSaver, RuntimeMissing = new[]{"msvcp140.dll"}, Hvci = true, Vbs = true };
            facts.Seek["D:"] = true; facts.Seek["C:"] = false;
            facts.Links.Add(new DisplayColor.Link { Device = @"\\.\DISPLAY1", Technology = 5, Hz = 30, PreferredHz = 60 });
            facts.PrimaryDevice = @"\\.\DISPLAY1";
            var rows = PcReadiness.Rows(facts,l,@"D:\XboxGames\Title\Content",@"C:\Coroq\cache",new[]{"ds4windows","rtss","explorer"});
            var keys = rows.Select(r => r.Key).ToList();
            foreach (string key in new[]{"cpuFeatures","vcRuntime","ramSpeed","tdr","gameDrive","remappers","overlays","gameMode","power","display"})
                need(keys.Contains(key),"the " + key + " row in " + code);
            need(!keys.Contains("cacheDrive") && rows.Single(r => r.Key == "cpuFeatures").State == CheckState.Fail
                && rows.Single(r => r.Key == "cpuFeatures").Value.Contains("AVX2") && rows.Single(r => r.Key == "display").Value.Contains("HDMI")
                && rows.Where(r => r.Key != "cpuFeatures").All(r => r.State == CheckState.Warn),"the states in " + code);
            need(PcReadiness.Rows(PcFacts.Sample(),l,@"C:\Games",@"C:\cache",new string[0]).Count == 0,"a sound PC: no row in " + code);
            need(!keys.Contains("memoryIntegrity"),"core isolation is reported in the copied facts only, not as a row, in " + code);
            need(PcReadiness.Rows(new PcFacts { Hvci = true, Vbs = true },l,null,null,new string[0]).Count == 0
                && PcReadiness.Rows(new PcFacts(),l,null,null,new string[0]).Count == 0,"core isolation on or not read: no row in " + code);
            Func<PcFacts,List<HardwareCheck>> power = f => PcReadiness.Rows(f,l,null,null,new string[0]);
            foreach (int held in new[]{ PowerMode.EnergySaver, PowerMode.BestEfficiency }) {
                var saving = power(new PcFacts { PowerMode = held });
                need(saving.Count == 1 && saving[0].Key == "power" && saving[0].State == CheckState.Warn && saving[0].Value == l.T("powerMode")
                    && saving[0].Advice == l.T("advicePowerMode"),"Windows' power mode " + held + " holds the processor back: told in " + code);
                need(power(new PcFacts { PowerMode = held, OnBattery = true }).Single().Value == l.T("powerBattery")
                    && power(new PcFacts { PowerMode = held, PowerScheme = PcReadiness.PowerSaver }).Single().Value == l.T("powerSaver"),"one power row, its first cause, in " + code);
            }
            foreach (int? free in new int?[]{ null, PowerMode.Balanced, PowerMode.HighPerformance, PowerMode.BestPerformance })
                need(power(new PcFacts { PowerMode = free }).Count == 0,"Windows' power mode " + free + ": no row in " + code);
            var hags = new List<HardwareCheck> { new HardwareCheck { Key = "hags", State = CheckState.Warn } };
            PcReadiness.Hags(hags,PcFacts.HagsOn,1,l);
            need(hags.Count == 0,"live scheduling on: the settings row goes");
            PcReadiness.Hags(hags,PcFacts.HagsOff,2,l);
            need(hags.Count == 1 && hags[0].Value == l.T("hagsRestart"),"asked for but not live: a restart in " + code);
            var silent = new List<HardwareCheck>();
            PcReadiness.Hags(silent,PcFacts.HagsOff,null,l);
            need(silent.Count == 0,"off on another card while the settings say nothing: no row in " + code);
            PcReadiness.Hags(silent,PcFacts.HagsOff,null,l,true);
            need(silent.Count == 1 && silent[0].Value == l.T("hagsOff") && silent[0].State == CheckState.Warn,"off on an NVIDIA card while the settings say nothing: off in " + code);
            PcReadiness.Hags(silent,PcFacts.HagsOff,1,l,true);
            need(silent.Count == 1,"off: one row in " + code);
            var unknown = new List<HardwareCheck>();
            PcReadiness.Hags(unknown,PcFacts.HagsUnknown,null,l,true);
            need(unknown.Count == 0,"a state not read: no row in " + code);
        }
        need(PcReadiness.Found(PcReadiness.Remappers,new[]{"rewasd","rewasdengine"}).Count == 1,"one name per program");
        var english = new Locale("en","en");
        need(!PcReadiness.Rows(PcFacts.Sample(),english,null,null,new[]{"msiafterburner"}).Any(r => r.Key == "overlays"),"MSI Afterburner alone draws no overlay: no row");
        foreach (var running in new[]{ new[]{"rtss"}, new[]{"msiafterburner","rtss"}, new[]{"RTSS","msiafterburner"} }) {
            var overlay = PcReadiness.Rows(PcFacts.Sample(),english,null,null,running).Where(r => r.Key == "overlays").ToList();
            need(overlay.Count == 1 && overlay[0].Value == "RivaTuner Statistics Server" && overlay[0].State == CheckState.Warn,"RTSS running: the overlay row names it alone (" + String.Join(",",running) + ")");
        }
        need(PcReadiness.HvciFrom(0x400) && PcReadiness.HvciFrom(0xC01) && !PcReadiness.HvciFrom(0) && !PcReadiness.HvciFrom(0x801),"memory integrity from the kernel's enforcement bit only");
        need(PcReadiness.VbsFrom(false,false,true) == false && PcReadiness.VbsFrom(null,false,true) == false && PcReadiness.VbsFrom(null,false,null) == false,
            "the registry asks for virtualization-based security, no hypervisor runs: off");
        need(PcReadiness.VbsFrom(false,true,true) == true && PcReadiness.VbsFrom(null,null,true) == true && PcReadiness.VbsFrom(false,true,false) == false
            && PcReadiness.VbsFrom(null,true,null) == null,"under a hypervisor, or not known, the registry says it");
        need(PcReadiness.VbsFrom(true,false,false) == true && PcReadiness.VbsFrom(true,null,null) == true,"memory integrity on: virtualization-based security with it");
        need(PcReadiness.MissingRuntimes(@"Z:\nowhere",null).Length == PcReadiness.Runtimes.Length,"no runtime where there is none");
        string report = PcReadiness.Report(PcFacts.Sample(),@"C:\Games",null);
        need(report.Contains("memory speed   6000 of 6000 MT/s") && !report.Contains("ROG"),"the report names no board model");
        need(report.Contains("core isolation unknown") && PcReadiness.Report(new PcFacts { Hvci = true, Vbs = true },null,null).Contains("core isolation memory integrity on"),
            "the report says the core isolation");
        Func<PcFacts,string> powerLine = f => PcReadiness.Report(f,null,null).Split('\n').Single(line => line.StartsWith("power ",StringComparison.Ordinal)).Substring(15);
        need(powerLine(new PcFacts()) == "ok, Windows' power mode unknown" && powerLine(new PcFacts { PowerMode = PowerMode.Balanced }) == "ok, Windows' power mode balanced"
            && powerLine(new PcFacts { PowerMode = PowerMode.BestEfficiency }) == "held back, Windows' power mode best power efficiency"
            && powerLine(new PcFacts { PowerMode = PowerMode.EnergySaver, OnBattery = true }) == "on battery, Windows' power mode energy saver","the report says the power mode");
        need(PowerMode.Probe == null && (PowerMode.Now() == null || PowerMode.Word(PowerMode.Now()) != null) && PowerMode.Word(null) == null && PowerMode.Word(9) == null,
            "Windows' own power mode is read, or not known");
        var screens = DisplayColor.Links().Where(k => PcReadiness.Technology(k.Technology) != null).ToList();
        need(screens.Count == 0 || screens.Any(k => k.PreferredHz > 0),"a screen on a cable tells the refresh rate it prefers");
        Console.WriteLine("pcReadiness: memory speed, TDR, drives, remappers, overlays, instructions, runtime, Game Mode, core isolation, power, power mode, display and live scheduling rows; BIOS steps by board maker");
    }
}
}
