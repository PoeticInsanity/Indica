// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class GpuFamilyChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("rtx series: " + what); }
    static void Is(int got,int want,string what) { Need(got == want,what + ": " + got + ", not " + want); }
    internal static void Run() {
        var names = new object[] {
            "Quadro RTX 4000", 20, 0x1EB1,
            "Quadro RTX 5000 with Max-Q Design", 20, 0x1EB5,
            "Quadro RTX 8000", 20, 0x1E30,
            "NVIDIA RTX A4000", 30, 0x24B0,
            "NVIDIA RTX A2000 12GB", 30, 0x2571,
            "NVIDIA RTX 4000 Ada Generation", 40, 0x27B2,
            "NVIDIA RTX 2000 Ada Generation", 40, 0x28B0,
            "NVIDIA RTX 5000 Ada Generation", 40, 0x26B2,
            "NVIDIA RTX PRO 6000 Blackwell", 50, 0x2BB1,
            "NVIDIA RTX PRO 6000 Blackwell Workstation Edition", 50, 0x2BB1,
            "NVIDIA GeForce RTX 4070", 40, 0x2786,
            "NVIDIA GeForce RTX 2060", 20, 0x1F08,
            "NVIDIA GeForce RTX 2070", 20, 0x1F02,
            "NVIDIA GeForce RTX 3080 Ti Laptop GPU", 30, 0x2420,
            "NVIDIA GeForce RTX 5090", 50, 0x2B85,
            "NVIDIA GeForce RTX 5070 Ti", 50, 0x2C05,
        };
        for (int i = 0; i < names.Length; i += 3) {
            string name = (string)names[i]; int want = (int)names[i + 1], device = (int)names[i + 2];
            Is(GpuFamily.OfName(name),want,"the name " + name);
            Is(GpuFamily.OfDevice(device),want,"the PCI id " + device.ToString("X4") + " (" + name + ")");
            Is(GpuFamily.Series(0,null,name),want,name + " by its name alone");
            Is(GpuFamily.Series(0,device,name),want,name + " by its PCI id");
        }
        Is(GpuFamily.OfName("NVIDIA RTX PRO 4000"),0,"an RTX PRO without its generation");
        Is(GpuFamily.Series(0,null,"NVIDIA RTX PRO 4000"),20,"unknown: RTX 20");
        Is(GpuFamily.Series(0,0x3A00,"NVIDIA TITAN RTX"),20,"an id past the table and a name without a number: RTX 20");
        Is(GpuFamily.OfDevice(0x2330),0,"Hopper (no RTX)");
        Is(GpuFamily.OfDevice(0),0,"no id");
        Is(GpuFamily.Series(0,0x1EB1,"NVIDIA GeForce RTX 4070"),20,"the PCI id before the name");
        Is(GpuFamily.Series(20,0x2786,"NVIDIA GeForce RTX 4070"),20,"the engine's tier before the PCI id");
        Is(GpuFamily.Series(50,null,"NVIDIA RTX PRO 4000"),50,"the engine's tier for a name that says nothing");
        Is(GpuFamily.Series(0,0x2786,"NVIDIA RTX PRO 4000"),40,"an unknown name placed by its PCI id");
        Is(GpuFamily.OfTier("rtx20"),20,"rtx20"); Is(GpuFamily.OfTier("rtx50"),50,"rtx50");
        foreach (string other in new[] { "nvidia", "amd", "intel", "unknown", "rtx", "rtxa", null }) Is(GpuFamily.OfTier(other),0,"tier " + (other ?? "null"));
        Architectures();
        Barriers();
    }
    static void Barriers() {
        const long G = 1L << 30;
        Func<string,int,int?,bool?,bool,Gpu> card = (name,vendor,device,barriers,mesh) => new Gpu { name = name, vendor = vendor, device = device, vram = 8 * G, fl12 = true,
            uma = false, sm66 = true, mesh = mesh, bindless = true, root11 = true, barriers = barriers, upload_heap = false, dxr = 0, probed = true };
        var older = new[] { card("Radeon RX 580 Series",0x1002,0x67DF,false,false), card("AMD Radeon RX 580 2048SP",0x1002,0x6FDF,null,false), card("Radeon RX 560 Series",0x1002,null,null,false),
            card("Radeon RX Vega",0x1002,0x687F,null,false), card("AMD Radeon(TM) Graphics",0x1002,0x1638,null,false), card("Intel(R) UHD Graphics 770",0x8086,0xA780,null,false),
            card("Intel(R) Iris(R) Xe Graphics",0x8086,0x46A6,false,false) };
        var others = new[] { card("AMD Radeon RX 5700 XT",0x1002,0x731F,true,false), card("AMD Radeon RX 6600",0x1002,0x73FF,true,true), card("AMD Radeon(TM) Graphics",0x1002,0x164E,null,true),
            card("Intel(R) Arc(TM) A380 Graphics",0x8086,0x56A5,true,true), card("Intel(R) Graphics",0x8086,0x7D45,null,true), card("NVIDIA GeForce GTX 1060 6GB",0x10de,0x1C03,true,false) };
        var stopped = new Dictionary<string,bool> { {"d3d12_device",false}, {"enhanced_barriers",false}, {"shader_model_6_6",false}, {"mesh_shaders",false}, {"resource_binding_tier_3",false} };
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            string named = l.T("os_enhanced_barriers"), noDriver = l.T("adviceNoDriver");
            Func<Gpu,IDictionary<string,bool>,HardwareCheck> row = (g,engine) => Requirements.Checks(new Hardware { gpus = new[]{ g }, physical = 8, logical = 16, ram = 16 * G, Build = "26100" },
                l,new DateTime(2026,12,22),100 * G,@"D:\cache",n => n.ToString(),"coroq-engine.exe",engine).First(c => c.Key == "gpu");
            foreach (var g in older) {
                var said = row(g,null);
                Need(g.BeforeBarriers && !g.Compatible && !g.PreferredCandidate && said.State == CheckState.Fail,code + ": " + g.name + " has no enhanced barriers");
                Need(said.Advice == l.Sentences(new[]{ l.T("missingHardware",named), noDriver, l.T("adviceGpu") }),code + ": " + g.name + ": " + said.Advice);
                Need(row(g,stopped).Advice == said.Advice,code + ": " + g.name + ", refused by the engine: the same words");
            }
            foreach (var g in others) Need(!g.BeforeBarriers && !(row(g,null).Advice ?? "").Contains(noDriver),code + ": " + g.name + " has them");
            var late = card("NVIDIA GeForce RTX 2060",0x10de,0x1F08,false,true);
            Need(!late.Compatible && row(late,null).State == CheckState.Fail && row(late,null).Advice == l.T("stopDriverLacks",named),code + ": an old driver is to be updated");
        }
    }
    internal static void Architectures() {
        var names = new[] {
            "GeForce RTX 2080 Ti", "turing", "NVIDIA GeForce RTX 2080 Ti", "turing", "card0 NVIDIA GeForce RTX 3070 Laptop GPU", "ampere",
            "NVIDIA GeForce RTX 3070 Laptop GPU", "ampere", "rtx4060ti", "ada", "GeForce RTX 4070", "ada", "geforce rtx5090", "blackwell",
            "NVIDIA GeForce RTX 5090 D", "blackwell", "AMD Radeon RX 6700 XT", "rdna2", "AMD Radeon RX 6800 XT", "rdna2", "Radeon RX 7900XTX", "rdna3",
            "Radeon RX7900XTX", "rdna3", "AMD Radeon RX 7900 XTX", "rdna3", "RX 9070 XT", "rdna4", "AMD Radeon RX 9070 XT", "rdna4",
            "Intel(R) Arc(TM) A770 Graphics", "arc", "Intel Arc B580", "arc", "Intel UHD Graphics", "unknown", "GeForce GTX 1660 SUPER", "turing",
            "NVIDIA TITAN RTX", "turing", "Quadro RTX 5000", "turing", "RTX 2050", "ampere", "RTX A4000", "ampere", "NVIDIA RTX A4000", "ampere",
            "RTX A5000", "ampere", "RTX A6000", "ampere", "RTX 2000 Ada", "ada", "NVIDIA RTX 5000 Ada Generation", "ada",
            "NVIDIA RTX PRO 6000 Blackwell Workstation Edition", "blackwell", "AMD Radeon RX 640", "unknown", "Radeon RX 640 4GB", "unknown",
            "Radeon RX 790", "unknown", "Radeon RX 90700", "unknown", "AMD Radeon RX 67000", "unknown", "AMD Radeon RX 580", "unknown",
            "Microsoft Basic Display Adapter", "unknown", "NVIDIA GeForce RTX 4070\0\0", "ada",
        };
        for (int i = 0; i < names.Length; i += 2)
            Need(GpuFamily.Architecture(names[i]) == names[i + 1],"the architecture of " + names[i].TrimEnd('\0') + ": " + GpuFamily.Architecture(names[i]) + ", not " + names[i + 1]);
        Need(GpuFamily.Architecture(null) == "unknown" && GpuFamily.Architecture("") == "unknown","no name: unknown");
        foreach (string name in new[]{ "Microsoft Basic Display Adapter", "Carte vid\u00E9o de base Microsoft", "\u57FA\u672C\u30C7\u30A3\u30B9\u30D7\u30EC\u30A4 \u30A2\u30C0\u30D7\u30BF\u30FC", "" })
            Need(HardwareProbe.WithoutDriver(name,"MSBDA"),"a card without its driver, named by Windows in its own language: " + name);
        Need(HardwareProbe.WithoutDriver("Microsoft Basic Display Adapter",null) && !HardwareProbe.WithoutDriver("NVIDIA GeForce RTX 4070","Section034") && !HardwareProbe.WithoutDriver("AMD Radeon RX 7800 XT",null),
            "the name alone, and cards with their driver");
        var here = HardwareProbe.Wmi();
        Need(here == null || here.All(g => !String.IsNullOrEmpty(g.name)),"the cards Windows names on this PC");
    }
}
}
