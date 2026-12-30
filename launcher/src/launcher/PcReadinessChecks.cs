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
    static byte[] Stick(string slot,string bank,int megabytes = 16384,int form = RamSticks.Dimm,int kind = RamSticks.Ddr4) {
        var t = new byte[0x28];
        t[0] = 17; t[1] = 0x28; t[0x0E] = (byte)form; t[0x12] = (byte)kind;
        int size = megabytes < 0x7FFF ? megabytes : 0x7FFF;
        t[0x0C] = (byte)size; t[0x0D] = (byte)(size >> 8);
        if (size == 0x7FFF) BitConverter.GetBytes(megabytes).CopyTo(t,0x1C);
        var texts = new[]{ slot, bank }.Where(text => text.Length > 0).ToArray();
        t[0x10] = (byte)(slot.Length > 0 ? 1 : 0); t[0x11] = (byte)(bank.Length > 0 ? texts.Length : 0);
        return t.Concat(System.Text.Encoding.ASCII.GetBytes(texts.Length == 0 ? "\0\0" : String.Join("\0",texts) + "\0\0")).ToArray();
    }
    static byte[] Table(params byte[][] rows) {
        var other = new byte[]{ 4, 6, 1, 0, 1, 2, (byte)'C', (byte)'P', (byte)'U', 0, 0 };
        return other.Concat(rows.SelectMany(row => row)).Concat(new byte[]{ 127, 4, 2, 0, 0, 0 }).ToArray();
    }
    static void Sticks(Action<bool,string> need) {
        const long gib = 1L << 30;
        Func<long,byte[][],RamLayout> of = (seen,rows) => RamSticks.Of(RamSticks.Read(Table(rows)),seen);
        Action<RamLayout,string,byte[][]> told = (want,what,rows) => {
            foreach (var order in new[]{ rows, rows.Reverse().ToArray() }) {
                var got = of(8 * gib,order);
                need(got == want,"memory sticks, " + what + ": " + got + " instead of " + want);
            }
        };
        Func<string,string,string,string,byte[][]> pair = (slotA,bankA,slotB,bankB) => new[]{ Stick(slotA,bankA), Stick(slotB,bankB) };
        var free = Stick("DIMM 1","P0 CHANNEL B",0,2,2);
        told(RamLayout.OneStick,"one of two slots",new[]{ Stick("DIMM 0","P0 CHANNEL A"), free });
        told(RamLayout.OneStick,"one stick whose slot has no name",new[]{ Stick("","") });
        told(RamLayout.OneStick,"one stick of a laptop",new[]{ Stick("ChannelA-DIMM0","BANK 0",16384,RamSticks.SoDimm,RamSticks.Ddr5) });
        told(RamLayout.OneStick,"one stick of 48 GB",new[]{ Stick("DIMMA2","P0 CHANNEL A",49152,RamSticks.Dimm,RamSticks.Ddr5) });
        foreach (var apart in new[]{ pair("DIMMA2","P0 CHANNEL A","DIMMB2","P0 CHANNEL B"), pair("DIMM 1","P0 CHANNEL A","DIMM 1","P0 CHANNEL B"),
            pair("ChannelA-DIMM0","BANK 0","ChannelB-DIMM0","BANK 2"), pair("Controller0-ChannelA-DIMM1","BANK 0","Controller1-ChannelA-DIMM1","BANK 0"),
            pair("Controller0-DIMMA2","BANK 0","Controller1-DIMMB2","BANK 0"), pair("DIMM_A2","BANK 1","DIMM_B2","BANK 3"), pair("DIMM 0","P0 CHANNEL A","DIMM 1","P1 CHANNEL A") })
            told(RamLayout.Apart,"two channels",apart);
        told(RamLayout.Apart,"four sticks",new[]{ Stick("DIMM_A1","BANK 0"), Stick("DIMM_A2","BANK 1"), Stick("DIMM_B1","BANK 2"), Stick("DIMM_B2","BANK 3") });
        foreach (var together in new[]{ pair("DIMM 0","P0 CHANNEL A","DIMM 1","P0 CHANNEL A"), pair("DIMM_A1","BANK 0","DIMM_A2","BANK 1"), pair("DIMMB1","P0 CHANNEL B","DIMMB2","P0 CHANNEL B"),
            pair("ChannelB-DIMM0","BANK 2","ChannelB-DIMM1","BANK 3"), pair("Controller0_ChannelA_DIMM0","","Controller0_ChannelA_DIMM1","") })
            told(RamLayout.OneChannel,"two sticks side by side",together);
        foreach (var unsure in new[]{ pair("DIMM1","","DIMM2",""), pair("DIMM A","","DIMM B",""), pair("Bottom-Slot 1(left)","BANK 0","Bottom-Slot 2(right)","BANK 1"), pair("A1","","A2",""),
            pair("DIMM 0","P0 CHANNEL A","DIMM 0","P0 CHANNEL A"), pair("CHASSIS A1","","CHASSIS A2",""), pair("A1_DIMM0","A1_BANK0","A1_DIMM1","A1_BANK1") })
            told(RamLayout.Unknown,"slots that do not say their channel",unsure);
        told(RamLayout.Apart,"banks of two channels under one name",pair("DIMM_A1","BANK 0","DIMM_A2","BANK 2"));
        told(RamLayout.Unknown,"the two slots of a laptop under one name",new[]{ Stick("DIMM_A1","",8192,RamSticks.SoDimm), Stick("DIMM_A2","",8192,RamSticks.SoDimm) });
        told(RamLayout.Unknown,"soldered memory",new[]{ Stick("DIMM 0","P0 CHANNEL A",16384,0x0B,0x23) });
        told(RamLayout.Unknown,"soldered memory beside a stick",new[]{ Stick("DIMM 0","P0 CHANNEL A",8192,0x0B), Stick("DIMM 0","P0 CHANNEL B",8192,RamSticks.SoDimm) });
        told(RamLayout.Unknown,"a virtual machine",new[]{ Stick("DIMM 0","",16384,RamSticks.Dimm,7) });
        need(of(17 * gib,new[]{ Stick("DIMM 0","P0 CHANNEL A") }) == RamLayout.Unknown && of(0,new[]{ Stick("DIMM 0","P0 CHANNEL A") }) == RamLayout.Unknown,
            "memory sticks: Windows sees more memory than the table tells, or its size is not read");
        var whole = Table(Stick("DIMM_A2",""),Stick("DIMM_B2",""));
        need(RamSticks.Read(whole).Count == 2 && RamSticks.Read(whole.Take(whole.Length - 8).ToArray()) == null && RamSticks.Read(null) == null && RamSticks.Read(new byte[]{ 17, 2 }) == null,
            "memory sticks: a table cut short says nothing");
        var unknown = Stick("DIMM_B2",""); unknown[0x0C] = 0xFF; unknown[0x0D] = 0xFF;
        need(RamSticks.Read(Table(Stick("DIMM_A2",""),unknown)) == null,"memory sticks: a stick of unknown size leaves the whole table out");
        need(RamSticks.Read(Table(Stick("DIMM_A2","",49152),free)).Single().Bytes == 48 * gib && RamSticks.Read(Table()).Count == 0,"memory sticks: their size, and no stick");

        Func<byte[][],PcFacts> facts = rows => { var f = new PcFacts(); PcReadiness.ReadSticks(f,Table(rows),8 * gib); return f; };
        var one = facts(new[]{ Stick("DIMM_A2","BANK 1") }); var side = facts(pair("DIMM_A1","BANK 0","DIMM_A2","BANK 1")); var well = facts(pair("DIMM_A2","BANK 1","DIMM_B2","BANK 3"));
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            Func<PcFacts,HardwareCheck> row = f => PcReadiness.Rows(f,l,null,null,new string[0]).SingleOrDefault();
            need(row(one).Key == "ramSticks" && row(one).State == CheckState.Warn && row(one).Value == l.T("ramOneStick") && row(one).Advice == l.T("adviceRamOneStick"),"one memory stick is told in " + code);
            need(row(side).Key == "ramSticks" && row(side).State == CheckState.Warn && row(side).Value.Contains("2") && row(side).Advice == l.T("adviceRamOneChannel"),"two sticks on one channel are told in " + code);
            need(row(well) == null && row(facts(pair("DIMM1","","DIMM2",""))) == null,"two channels, or channels not told: no row in " + code);
        }
        need(PcReadiness.Report(one,null,null).Contains("memory sticks  1, single channel\n") && PcReadiness.Report(side,null,null).Contains("memory sticks  2, single channel\n")
            && PcReadiness.Report(well,null,null).Contains("memory sticks  2, several channels\n") && PcReadiness.Report(new PcFacts(),null,null).Contains("memory sticks  unknown\n"),"the report tells the sticks");
    }
    static Gpu Chip(int vendor,int device,string name,bool shared) {
        return new Gpu { vendor = vendor, device = device, name = name, uma = shared, vram = (shared ? 512L << 20 : 8L << 30), fl12 = true, sm66 = true, mesh = true, bindless = true,
            root11 = true, barriers = true };
    }
    static void TwoCards(Action<bool,string> need) {
        const long gameLuid = 0x10000A1B2L, otherLuid = 0x30000C3D4L, noCard = 0x70000E5F6L;
        Func<Gpu,long> key = g => ((long)g.vendor << 32) | (uint)g.device.Value;
        Func<uint,long,DisplayColor.Link> screen = (technology,luid) => new DisplayColor.Link { Device = @"\\.\DISPLAY1", Technology = technology, Hz = 144, PreferredHz = 144, Adapter = luid };
        const uint hdmi = 5, displayPort = 10, embedded = 11, inside = 0x80000000;
        var laptops = new[]{
            new[]{ Chip(0x10de,0x25a2,"NVIDIA GeForce RTX 3050 Laptop GPU",false), Chip(0x1002,0x1638,"AMD Radeon(TM) Graphics",true) },
            new[]{ Chip(0x10de,0x2520,"NVIDIA GeForce RTX 3060 Laptop GPU",false), Chip(0x8086,0x9a60,"Intel(R) UHD Graphics",true) },
            new[]{ Chip(0x10de,0x28a1,"NVIDIA GeForce RTX 4050 Laptop GPU",false), Chip(0x8086,0xa7a0,"Intel(R) Iris(R) Xe Graphics",true) },
            new[]{ Chip(0x10de,0x28e0,"NVIDIA GeForce RTX 4060 Laptop GPU",false), Chip(0x1002,0x15bf,"AMD Radeon 780M Graphics",true) },
            new[]{ Chip(0x10de,0x28e0,"NVIDIA GeForce RTX 4060 Laptop GPU",false), Chip(0x8086,0x7d55,"Intel(R) Arc(TM) Graphics",true) } };
        foreach (var pair in laptops) {
            var game = pair[0]; var other = pair[1];
            var luids = new Dictionary<long,long> { {key(game),gameLuid}, {key(other),otherLuid} };
            foreach (var order in new[]{ pair, new[]{ other, game } }) {
                var pc = new Hardware { gpus = order };
                Func<DisplayColor.Link,PcFacts> plugged = link => { var f = new PcFacts { PrimaryDevice = link.Device }; f.Links.Add(link); PcReadiness.ScreenCard(f,pc,luids); return f; };
                Func<PcFacts,Locale,HardwareCheck> row = (f,l) => PcReadiness.Rows(f,l,null,null,new string[0]).SingleOrDefault(c => c.Key == "screenCard");
                need(pc.Preferred == game && GpuPreference.Dedicated(pc) == String.Format("10de:{0:x4}",game.device.Value),"the game goes to " + game.name + " beside " + other.name);
                foreach (string code in Locale.Codes) {
                    var l = new Locale(code,code);
                    var panel = row(plugged(screen(inside,otherLuid)),l); var cable = row(plugged(screen(hdmi,otherLuid)),l);
                    need(panel != null && panel.State == CheckState.Ok && panel.Value == other.name && panel.Advice == l.T("adviceScreenBuiltIn",game.name) && panel.Advice.Contains(game.name),
                        "a laptop's own screen on " + other.name + ": said, no warning, in " + code);
                    need(cable != null && cable.State == CheckState.Warn && cable.Value == other.name && cable.Advice == l.T("adviceScreenCard",game.name) && cable.Advice.Contains(game.name),
                        "a cable in " + other.name + ": a warning in " + code);
                }
                var english = new Locale("en","en");
                need(row(plugged(screen(embedded,otherLuid)),english).State == CheckState.Ok,"an embedded DisplayPort is a laptop's own screen");
                need(row(plugged(screen(hdmi,gameLuid)),english) == null && row(plugged(screen(inside,gameLuid)),english) == null,"a screen on the game's card: no row");
                need(row(plugged(screen(displayPort,noCard)),english) == null,"a screen of no graphics card, as a virtual one: no row");
                need(PcReadiness.Report(plugged(screen(hdmi,otherLuid)),null,null).Contains("screen on      " + other.name + ", the game on " + game.name + "\n")
                    && PcReadiness.Report(plugged(screen(inside,gameLuid)),null,null).Contains("screen on      " + game.name + ", as the game\ndisplay        built in, 144 Hz")
                    && !PcReadiness.Report(plugged(screen(hdmi,noCard)),null,null).Contains("screen on"),"the report says the card of the screen");
            }
        }
        var twin = Chip(0x10de,0x2684,"NVIDIA GeForce RTX 4090",false); var same = Chip(0x10de,0x2684,"NVIDIA GeForce RTX 4090",false);
        var twins = new PcFacts(); twins.Links.Add(screen(hdmi,gameLuid));
        PcReadiness.ScreenCard(twins,new Hardware { gpus = new[]{ twin, same } },new Dictionary<long,long> { {key(twin),gameLuid} });
        need(twins.ScreenCard == null && !twins.ScreenApart,"two cards of one model: not told apart, nothing said");
        VirtualScreens(need,screen,key);
    }
    static void VirtualScreens(Action<bool,string> need,Func<uint,long,DisplayColor.Link> screen,Func<Gpu,long> key) {
        const long real = 0x10000A1B2L, drawn = 0x20000B2C3L, second = 0x30000C3D4L, other = 0x40000D4E5L;
        Func<Gpu> fast = () => Chip(0x10de,0x2d04,"NVIDIA GeForce RTX 5060 Ti",false);
        Func<Gpu> small = () => Chip(0x1002,0x13c0,"AMD Radeon(TM) Graphics",true);
        Func<long,bool> isDrawn = luid => luid == drawn;
        Func<Gpu,long,KeyValuePair<long,long>> at = (gpu,luid) => new KeyValuePair<long,long>(key(gpu),luid);
        Func<Gpu[],long[],Gpu[]> cards = (gpus,luids) => HardwareProbe.Cards(gpus,() => gpus.Select((g,i) => at(g,luids[i])),isDrawn);
        foreach (var luids in new[]{ new[]{real,drawn}, new[]{drawn,real} }) {
            var alone = new Hardware { gpus = cards(new[]{ fast(), fast() },luids) };
            need(alone.gpus.Length == 1 && !alone.Multiple,"a card and a virtual screen: one card");
            var found = HardwareProbe.Luids(luids.Select(luid => at(fast(),luid)),isDrawn);
            need(found.Count == 1 && found.Values.Single() == real,"the number of the card, not the virtual screen's");
            Func<long,PcFacts> on = luid => {
                var f = new PcFacts { PrimaryDevice = @"\\.\DISPLAY1" };
                f.Links.Add(screen(17,luid)); f.Links[0].Drawn = isDrawn(luid);
                PcReadiness.ScreenCard(f,alone,found);
                return f;
            };
            var words = new Locale("en","en");
            var seen = on(drawn);
            need(seen.ScreenCard == null && !seen.ScreenApart && PcReadiness.Rows(seen,words,null,null,new string[0]).All(c => c.Key != "screenCard") && PcReadiness.TwinScreen(alone,seen,words) == null,
                "a virtual screen is on no other card");
            need(PcReadiness.Report(seen,null,null).Contains("display        virtual, 144 Hz") && !PcReadiness.Report(on(real),null,null).Contains("virtual"),"the report names it");
            need(on(real).ScreenCard == alone.Preferred.name && !on(real).ScreenApart,"a screen on the card");
            var counted = new Hardware { gpus = new[]{ fast(), fast() } }; var asBefore = HardwareProbe.Luids(luids.Select(luid => at(fast(),luid)),luid => false);
            foreach (var pc in new[]{ counted, new Hardware { gpus = new[]{ fast(), small(), fast() } } }) {
                var f = new PcFacts { PrimaryDevice = @"\\.\DISPLAY1" };
                f.Links.Add(screen(17,drawn)); f.Links[0].Drawn = true;
                PcReadiness.ScreenCard(f,pc,asBefore);
                need(f.ScreenCard == null && !f.ScreenApart && PcReadiness.TwinScreen(pc,f,words) == null,"counted as a card, a virtual screen is still on no other card");
            }
            need(PcReadiness.TwinScreen(counted,new PcFacts(),words) != null,"two cards and no virtual screen: the last session decides");
        }
        need(new[]{ null, "", "0", "on", "2" }.All(v => !HardwareProbe.Told(v)) && new[]{ "1", " 1 " }.All(HardwareProbe.Told),"left out only where it is asked for");
        var hybrid = new Hardware { gpus = cards(new[]{ fast(), small(), fast() },new[]{ real, other, drawn }) };
        need(hybrid.gpus.Length == 2 && hybrid.OneDiscrete && hybrid.gpus[1].uma == true && GpuPreference.Dedicated(hybrid) == "10de:2d04","a hybrid PC with a virtual screen: the game goes to its fast card");
        need(cards(new[]{ fast(), fast(), fast() },new[]{ real, second, drawn }).Length == 2,"two real cards of one model stay two");
        need(HardwareProbe.Cards(new[]{ fast(), fast() },() => new[]{ at(fast(),real), at(fast(),drawn), at(fast(),second) },isDrawn).Length == 2,"two real cards stay two where the list has no virtual one");
        need(cards(new[]{ fast(), small() },new[]{ drawn, other }).Length == 2,"the only one of its model stays");
        need(HardwareProbe.Cards(null,() => new KeyValuePair<long,long>[0],isDrawn) == null,"no card read");
        var before = new[]{ fast(), fast() };
        need(HardwareProbe.Cards(before,() => new[]{ at(fast(),real), at(fast(),drawn) },luid => false) == before,"not asked for: the list as it is");
        need(HardwareProbe.Cards(new[]{ new Gpu { name = "unknown" }, fast(), fast() },() => new[]{ at(fast(),real), at(fast(),drawn) },isDrawn).Length == 2,"a card whose number is not known stays");
        need(!HardwareProbe.VirtualScreen(Int64.MaxValue) && HardwareProbe.AdapterInfo(Int64.MaxValue,HardwareProbe.AdapterType) == null,"no such adapter: nothing told");
        var here = HardwareProbe.Adapters();
        need(here.All(a => HardwareProbe.AdapterInfo(a.Value,HardwareProbe.AdapterType).HasValue),"Windows tells the kind of every adapter of this PC (" + here.Count + ")");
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
        foreach (var pro in new[]{ new object[]{"Quadro RTX 3000",0x1F36,false}, new object[]{"Quadro RTX 4000",0x1EB1,false}, new object[]{"Quadro RTX 5000 with Max-Q Design",0x1EB5,false},
            new object[]{"Quadro RTX 6000",0x1E30,false}, new object[]{"Quadro RTX 8000",0x1E78,false}, new object[]{"NVIDIA RTX A2000 12GB",0x2571,true}, new object[]{"NVIDIA RTX A4000",0x24B0,true},
            new object[]{"NVIDIA RTX A6000",0x2230,true}, new object[]{"NVIDIA RTX 2000 Ada Generation",0x28B0,true}, new object[]{"NVIDIA RTX 4000 Ada Generation",0x27B2,true},
            new object[]{"NVIDIA RTX 6000 Ada Generation",0x26B1,true} }) {
            var want = (bool)pro[2] ? PcReadiness.Possible.Yes : PcReadiness.Possible.No;
            var named = gpu((string)pro[0],0x10de);
            need(PcReadiness.GpuSupport(named) == want,pro[0] + " by its name: " + PcReadiness.GpuSupport(named) + ", not " + want);
            named.device = (int)pro[1];
            need(PcReadiness.GpuSupport(named) == want,pro[0] + " by its PCI id: " + PcReadiness.GpuSupport(named) + ", not " + want);
        }
        var unsaid = gpu("NVIDIA RTX PRO 4000",0x10de);
        need(PcReadiness.GpuSupport(unsaid) == PcReadiness.Possible.Unknown,"a name that does not say its family: unknown");
        unsaid.device = 0x2786;
        need(PcReadiness.GpuSupport(unsaid) == PcReadiness.Possible.Yes,"the PCI id places it");
        unsaid = gpu("NVIDIA GeForce RTX 4070",0x10de); unsaid.device = 0x1EB1;
        need(PcReadiness.GpuSupport(unsaid) == PcReadiness.Possible.No,"the PCI id before the name");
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

        Func<string,int,long,Hardware> pc = (name,vendor,gib) => {
            var card = gpu(name,vendor); card.vram = gib << 30; card.cpu_visible = 256L << 20;
            return new Hardware { gpus = new[]{ card }, Cpu = "AMD Ryzen 7 5800X3D 8-Core Processor", ram = 32L << 30 };
        };
        foreach (var said in new[]{ new object[]{"NVIDIA GeForce RTX 3080",0x10de,8L,"rebarOffWhy"}, new object[]{"NVIDIA GeForce RTX 3080",0x10de,10L,"rebarOffWhyTextures"}, new object[]{"NVIDIA GeForce RTX 5070",0x10de,12L,"rebarOffWhy"}, new object[]{"NVIDIA GeForce RTX 5080",0x10de,16L,"rebarOffWhyStream"},
            new object[]{"AMD Radeon RX 6700 XT",0x1002,12L,"rebarOffWhyTextures"}, new object[]{"AMD Radeon RX 9070 XT",0x1002,16L,"rebarOffWhyStream"}, new object[]{"AMD Radeon RX 9060 XT",0x1002,16L,"rebarOffWhyCopy"},
            new object[]{"NVIDIA GeForce GTX 1660",0x10de,6L,"rebarOffWhyCopy"} }) {
            var h = pc((string)said[0],(int)said[1],(long)said[2]);
            var off = Tuning.For(h,true); h.Preferred.cpu_visible = h.Preferred.vram; var on = Tuning.For(h,true); h.Preferred.cpu_visible = 256L << 20;
            string word = off.StreamBudget != on.StreamBudget && off.TextureDetail != on.TextureDetail ? "rebarOffWhy" : off.StreamBudget != on.StreamBudget ? "rebarOffWhyStream"
                : off.TextureDetail != on.TextureDetail ? "rebarOffWhyTextures" : "rebarOffWhyCopy";
            need(word == (string)said[3] && PcReadiness.RebarWhy(h) == word,said[0] + " without Resizable BAR: " + PcReadiness.RebarWhy(h) + ", the settings say " + word);
        }

        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            var legacy = new PcFacts { BoardMaker = "Micro-Star International Co., Ltd.", Firmware = "legacy", BiosDate = "03/01/2020" };
            string steps = PcReadiness.RebarAdvice(pc("NVIDIA GeForce RTX 3080",0x10de,8),legacy,l);
            need(steps.Contains(l.T("rebarStep_msi")) && steps.Contains(l.T("rebarStepMbr")) && steps.Contains(l.T("rebarStepVbios"))
                && steps.Contains(l.T("rebarBiosOld")) && steps.Contains("\n1. "),"the BIOS steps in " + code);
            string ada = PcReadiness.RebarAdvice(pc("NVIDIA RTX 3000 Ada Generation Laptop GPU",0x10de,8),legacy,l);
            need(ada.Contains(l.T("rebarStep_msi")) && !ada.Contains(l.T("rebarStepVbios")),"the first RTX 30 cards' own firmware, not asked of an RTX 3000 Ada, in " + code);
            string none = PcReadiness.RebarAdvice(pc("NVIDIA GeForce GTX 1070",0x10de,8),legacy,l);
            need(none.Contains(l.T("rebarGpuOld")) && !none.Contains("\n1. "),"no steps for a card without it in " + code);
            need(steps.StartsWith(l.T("rebarOffWhy"),StringComparison.Ordinal) && none.StartsWith(l.T("rebarOffWhy"),StringComparison.Ordinal)
                && PcReadiness.RebarAdvice(pc("NVIDIA GeForce GTX 1660",0x10de,6),legacy,l).StartsWith(l.Follow(l.T("rebarOffWhyCopy"),l.T("rebarGpuOld")),StringComparison.Ordinal),"what goes down without it, and only that, in " + code);
            var facts = new PcFacts { TdrDelay = 1, RamConfigured = 2133, RamRated = 3600, CpuFeatures = PcReadiness.AllFeatures & ~1, GameMode = false,
                PowerScheme = PcReadiness.PowerSaver, Hvci = true, Vbs = true };
            facts.Seek["D:"] = true; facts.Seek["C:"] = false;
            facts.Links.Add(new DisplayColor.Link { Device = @"\\.\DISPLAY1", Technology = 5, Hz = 30, PreferredHz = 60 });
            facts.PrimaryDevice = @"\\.\DISPLAY1";
            var rows = PcReadiness.Rows(facts,l,@"d:\XboxGames\Title\Content",@"C:\Coroq\cache",new[]{"ds4windows","rtss","explorer"});
            var keys = rows.Select(r => r.Key).ToList();
            foreach (string key in new[]{"cpuFeatures","ramSpeed","tdr","gameDrive","remappers","overlays","gameMode","power","display"})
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
            need(silent.Count == 1 && silent[0].Value == l.T("hagsOff") && silent[0].State == CheckState.Warn,"off while the settings say nothing: off in " + code);
            PcReadiness.Hags(silent,PcFacts.HagsOff,1,l);
            need(silent.Count == 1,"off: one row in " + code);
            var unknown = new List<HardwareCheck>();
            PcReadiness.Hags(unknown,PcFacts.HagsUnknown,null,l);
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
        need(PcReadiness.Report(new PcFacts { RuntimeMissing = new[]{"msvcp140.dll"} },null,null).Contains("vc++ runtime   missing msvcp140.dll")
            && PcReadiness.Report(new PcFacts { RuntimeMissing = new string[0] },null,null).Contains("vc++ runtime   present"),"the report says the Visual C++ files");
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
        Sticks(need);
        TwoCards(need);
        var screens = DisplayColor.Links().Where(k => PcReadiness.Technology(k.Technology) != null).ToList();
        need(screens.Count == 0 || screens.Any(k => k.PreferredHz > 0),"a screen on a cable tells the refresh rate it prefers");
        Console.WriteLine("pcReadiness: memory speed and sticks, TDR, drives, remappers, overlays, instructions, runtime, Game Mode, core isolation, power, power mode, display and live scheduling rows; BIOS steps by board maker");
    }
}
}
