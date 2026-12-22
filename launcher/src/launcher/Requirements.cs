// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal enum CheckState { Ok, Warn, Fail, Unknown }

internal sealed class HardwareCheck {
    internal string Key, Glyph, Label, Value, Advice;
    internal string Copy;
    internal CheckState State;
    internal string Brand, Shown;
    internal CheckGroup Group;
    internal CheckFix Fix;
    internal bool ByWindows;
}

internal static class Requirements {
    internal const int MinimumBuild = 19044;
    internal const int Windows11Build = 22000;
    internal const int RecommendedBuild = 22621;
    internal const int UploadHeapBuild = 26100;
    internal const int DriverAgeDays = 365;
    internal const string MfgMinimum = "572.16";
    internal const string MfgDriverSwitch = "COROQ_MFG_DRIVER";

    static bool NeedsMfgDriver(Gpu gpu,string version) {
        return Product.Enabled(MfgDriverSwitch) && gpu.RtxSeries == 50
            && Regex.IsMatch(version,@"\A[1-9][0-9]{2}\.[0-9]{2}\z")
            && String.CompareOrdinal(version,MfgMinimum) < 0;
    }

    static bool? Engine(IDictionary<string,bool> checks,string id) {
        bool v;
        return checks != null && checks.TryGetValue(id,out v) ? (bool?)v : null;
    }
    internal const int RecommendedVramGiB = 8, RecommendedRamGiB = 16, RecommendedCores = 6;
    internal const long MendedMicrocode = 0x12B;
    static readonly Regex NeedsMicrocode = new Regex(@"\bi(?:9-1[34]900(?:KS|KF|K|F)?|7-1[34]7(?:00(?:KF|K|F)?|90F)|5-1[34]600KF?)(?![A-Za-z0-9])",
        RegexOptions.CultureInvariant);
    internal static bool OldMicrocode(Hardware h) {
        return h != null && h.Microcode > 0 && h.Microcode < MendedMicrocode && NeedsMicrocode.IsMatch(h.Cpu ?? "") && Product.Enabled("COROQ_MICROCODE_ADVICE");
    }
    internal static string MicrocodeName(Hardware h) { return "0x" + h.Microcode.ToString("X",CultureInfo.InvariantCulture); }
    internal const int FreeWarnGiB = 10, FreeFailGiB = 2;
    internal static int WindowsBuildNow() {
        int build; return Int32.TryParse(Hardware.ReadName(@"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion","CurrentBuildNumber"),out build) ? build : 0;
    }
    internal static bool WindowsTooOld(int build) { return build > 0 && build < MinimumBuild; }
    internal static bool? HagsSetting(int build) {
        string mode = Hardware.ReadName(@"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\GraphicsDrivers","HwSchMode");
        if (mode == "2") return true;
        if (mode == "1") return false;
        return build > 0 && build < Windows11Build ? (bool?)false : null;
    }

    internal static string Tier(Hardware h) {
        var g = h == null ? null : h.Preferred;
        if (g == null || !g.Compatible) return null;
        if (g.uma == true) return "low";
        if (g.uma == null || g.vram <= 0 || !h.Memory.HasValue) return null;
        long video = Hardware.GiB(g.vram), system = Hardware.GiB(h.Memory.Value);
        if (video >= 16 && system >= 32) return "high";
        if (video >= 12 && system >= 16) return "medium";
        return "low";
    }

    internal static string DriverVersion(Gpu g) {
        if (g == null || String.IsNullOrWhiteSpace(g.driver)) return null;
        var parts = g.driver.Split('.');
        if (g.vendor == 0x10de && parts.Length == 4 && parts.All(p => Regex.IsMatch(p,@"\A[0-9]{1,5}\z"))) {
            string digits = parts[2] + parts[3].PadLeft(4,'0');
            if (digits.Length >= 5) {
                digits = digits.Substring(digits.Length - 5);
                return Int32.Parse(digits.Substring(0,3),CultureInfo.InvariantCulture) + "." + digits.Substring(3);
            }
        }
        return g.driver;
    }

    internal static string ReadDriverDate(Gpu gpu) {
        const string display = @"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
        try {
            using (var adapters = Registry.LocalMachine.OpenSubKey(display)) {
                if (adapters == null) return null;
                foreach (string id in adapters.GetSubKeyNames().Where(s => Regex.IsMatch(s,@"^\d{4}$"))) {
                    using (var k = adapters.OpenSubKey(id)) {
                        if (k == null || !Files.Names.Equals(gpu.name,k.GetValue("DriverDesc") as string)) continue;
                        if (!Files.Names.Equals(gpu.driver,k.GetValue("DriverVersion") as string)) continue;
                        DateTime day;
                        if (DateTime.TryParse(k.GetValue("DriverDate") as string,CultureInfo.InvariantCulture,
                            DateTimeStyles.None,out day)) return day.ToString("yyyy-MM-dd",CultureInfo.InvariantCulture);
                    }
                }
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return null;
    }

    internal static long? FreeBytes(string folder) {
        try { long free = FormerFolders.Free(folder); return free < 0 ? (long?)null : free; }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return null; }
    }

    static HardwareCheck Row(List<HardwareCheck> list,string key,string glyph,string label,string value,CheckState state,string advice = null) {
        var row = new HardwareCheck { Key = key, Glyph = glyph, Label = label, Value = value, State = state, Advice = advice };
        list.Add(row);
        return row;
    }
    static void Mark(HardwareCheck row,string brand,string shown) {
        if (brand == null) return;
        row.Brand = brand; row.Shown = shown;
    }

    internal static List<HardwareCheck> Checks(Hardware h,Locale l,DateTime today,long? freeBytes,string cacheFolder,Func<long,string> size,string engine,
                                               IDictionary<string,bool> engineChecks = null,GpuPref gpuChoice = null) {
        var list = new List<HardwareCheck>();
        if (h == null) return list;
        if (Engine(engineChecks,"d3d12_device") == false) engineChecks = null;
        var g = h.Preferred;
        string unknown = l.T("unknown"), unverifiable = l.T("notVerifiable");
        int build;
        bool knownBuild = Int32.TryParse(h == null ? null : h.Build,NumberStyles.None,CultureInfo.InvariantCulture,out build);

        if (g == null) Row(list,"gpu","\uE7F4",l.T("checkGpu"),unknown,CheckState.Fail,l.T("noGpu"));
        else {
            var missing = new List<string>(); var unverified = new List<string>();
            bool never = g.BeforeBarriers, barriers = !never && (Engine(engineChecks,"enhanced_barriers") ?? g.barriers) != false;
            bool? mesh = Engine(engineChecks,"mesh_shaders") ?? g.mesh;
            bool emulated = mesh == false && Product.Enabled(Gpu.MeshEmulation);
            if (!barriers) missing.Add(l.T("os_enhanced_barriers"));
            if (!g.fl12) missing.Add("Direct3D 12 FL 12.0");
            else foreach (var item in new Dictionary<string,bool?> {
                {"Shader Model 6.6",Engine(engineChecks,"shader_model_6_6") ?? g.sm66}, {l.T("meshShaders"),emulated ? true : mesh},
                {"Resource Binding Tier 3",Engine(engineChecks,"resource_binding_tier_3") ?? g.bindless}, {"Root Signature 1.1",g.root11} }) {
                if (item.Value == false) missing.Add(item.Key);
                if (!item.Value.HasValue) unverified.Add(item.Key);
            }
            string value = g.name ?? unknown;
            HardwareCheck card;
            if (missing.Count > 0) card = Row(list,"gpu","\uE7F4",l.T("checkGpu"),value,CheckState.Fail,!barriers && !never && missing.Count == 1 ? l.T("stopDriverLacks",missing[0])
                : l.Follow(l.T("missingHardware",l.Series(missing)),never ? l.Follow(l.T("adviceNoDriver"),l.T("adviceGpu")) : l.T("adviceGpu")));
            else if (unverified.Count > 0) card = Row(list,"gpu","\uE7F4",l.T("checkGpu"),value,CheckState.Unknown,
                l.T(knownBuild && build < Windows11Build && engineChecks == null ? "unverifiedEngine" : "unverifiedHardware",l.Series(unverified)));
            else if (h.Multiple && gpuChoice != null && gpuChoice.Chosen) card = Row(list,"gpu","\uE7F4",l.T("checkGpu"),l.T("gpuFeatures"),CheckState.Ok);
            else if (h.Multiple && h.OneDiscrete) card = Row(list,"gpu","\uE7F4",l.T("checkGpu"),value,CheckState.Ok,l.T("gpuEngineUses",value));
            else if (h.Multiple) { card = Row(list,"gpu","\uE7F4",l.T("checkGpu"),value,CheckState.Ok,l.T("gpuEnginePicks",value)); card.Copy = engine; }
            else card = Row(list,"gpu","\uE7F4",l.T("checkGpu"),l.T("gpuFeatures"),CheckState.Ok);
            if ((emulated || g.SurfacesMissing) && card.State == CheckState.Ok) {
                card.State = CheckState.Warn;
                card.Value = value;
                card.Advice = l.Follow(card.Advice,l.T(g.SurfacesMissing ? "adviceSurfacesMissing" : "adviceMeshEmulated"));
                if (!g.SurfacesMissing && !g.Dxr11) card.Advice = l.Follow(card.Advice,l.T("adviceMeshNoRays"));
            }
            if (h.Multiple && Product.Enabled("COROQ_DEDICATED_GPU")
                && (g.uma != false || !g.fl12 || (h.OneDiscrete && GpuPreference.Dedicated(h) == null))) {
                if (card.State == CheckState.Ok) {
                    card.State = CheckState.Warn;
                    card.Advice = l.T("gpuFallback");
                } else card.Advice = l.Follow(card.Advice,l.T("gpuFallback"));
                card.Copy = engine;
            }
            if (g.name != null && card.Value == g.name) {
                string maker = BrandMarks.HardwareBrand(g.name,g.vendor);
                Mark(card,maker,BrandMarks.Shown(g.name,maker));
            }
        }

        if (g != null) {
            string version = DriverVersion(g);
            DateTime date;
            bool dated = DateTime.TryParseExact(g.driver_date ?? "","yyyy-MM-dd",CultureInfo.InvariantCulture,DateTimeStyles.None,out date);
            string shown = version == null ? unknown : dated ? l.T("driverValue",version,date.ToString(l.T("momentDayYear"),l.Culture)) : version;
            if (version == null) Row(list,"driver","\uE7FC",l.T("checkDriver"),unverifiable,CheckState.Unknown,l.T("adviceDriverUnknown"));
            else if (NeedsMfgDriver(g,version))
                Row(list,"driver","\uE7FC",l.T("checkDriver"),shown,CheckState.Warn,l.T("adviceMfgDriver",MfgMinimum));
            else if (dated && (today - date).TotalDays > DriverAgeDays)
                Row(list,"driver","\uE7FC",l.T("checkDriver"),shown,CheckState.Warn,l.T("adviceDriverOld",date.ToString("Y",l.Culture)));
            else Row(list,"driver","\uE7FC",l.T("checkDriver"),shown,CheckState.Ok);
        }

        if (g != null) {
            if (g.uma == true) Row(list,"vram","\uE950",l.T("checkVram"),l.T("sharedMemory"),CheckState.Warn,l.T("adviceIntegrated"));
            else if (g.vram <= 0) Row(list,"vram","\uE950",l.T("checkVram"),unknown,CheckState.Unknown);
            else Row(list,"vram","\uE950",l.T("checkVram"),size(g.vram),Hardware.GiB(g.vram) < RecommendedVramGiB ? CheckState.Warn : CheckState.Ok,
                Hardware.GiB(g.vram) < RecommendedVramGiB ? l.T("adviceVram",RecommendedVramGiB) : null);
        }

        if (g != null && g.uma != true) {
            bool? real = g.Rebar;
            bool? upload = Engine(engineChecks,"gpu_upload_heap") ?? g.upload_heap;
            bool early = knownBuild && build < UploadHeapBuild;
            if (real == true || (real == null && upload == true)) Row(list,"rebar","\uE945",l.T("checkRebar"),l.T("rebarOn"),CheckState.Ok);
            else if (real == false) Row(list,"rebar","\uE945",l.T("checkRebar"),l.T("rebarOff"),CheckState.Warn,l.T("adviceRebar"));
            else if (early) Row(list,"rebar","\uE945",l.T("checkRebar"),unverifiable,CheckState.Unknown,l.T("adviceRebarWindows"));
            else Row(list,"rebar","\uE945",l.T("checkRebar"),unverifiable,CheckState.Unknown,l.T("adviceRebarUnknown"));
        }

        if (g != null && (g.dxr.HasValue || g.probed == false)) {
            if (g.Dxr11 && g.DxrEmulated) Row(list,"dxr","\uE706",l.T("checkDxr"),l.T("dxrOn"),CheckState.Warn,l.T("rtEmulatedDxrWarning"));
            else if (g.Dxr11) Row(list,"dxr","\uE706",l.T("checkDxr"),l.T("dxrOn"),CheckState.Ok);
            else Row(list,"dxr","\uE706",l.T("checkDxr"),l.T("dxrOff"),CheckState.Warn,l.T("rtNoDxrWarning"));
        }

        string product = !knownBuild ? null : (build >= 22000 ? "Windows 11" : "Windows 10") + (String.IsNullOrWhiteSpace(h.Release) ? "" : " " + h.Release);
        HardwareCheck system;
        if (!knownBuild) system = Row(list,"windows","\uE770",l.T("checkWindows"),unknown,CheckState.Unknown);
        else {
            string value = l.T("windowsValue",product,build.ToString(CultureInfo.InvariantCulture));
            if (build < MinimumBuild) system = Row(list,"windows","\uE770",l.T("checkWindows"),value,CheckState.Fail,l.T("adviceWindowsOld"));
            else if (build < RecommendedBuild) system = Row(list,"windows","\uE770",l.T("checkWindows"),value,CheckState.Warn,l.T("adviceWindows"));
            else system = Row(list,"windows","\uE770",l.T("checkWindows"),value,CheckState.Ok);
        }
        Mark(system,BrandMarks.OsBrand(product,BrandMarks.OnLinux),system.Value);

        long? memory = h.Memory;
        if (!memory.HasValue) Row(list,"ram","\uE964",l.T("checkRam"),unknown,CheckState.Unknown);
        else Row(list,"ram","\uE964",l.T("checkRam"),size(memory.Value),Hardware.GiB(memory.Value) < RecommendedRamGiB ? CheckState.Warn : CheckState.Ok,
            Hardware.GiB(memory.Value) < RecommendedRamGiB ? l.T("lowRam") : null);
        string cpu = String.IsNullOrWhiteSpace(h.Cpu) ? unknown : h.Cpu.Trim();
        string cpuMaker = String.IsNullOrWhiteSpace(h.Cpu) ? null : BrandMarks.HardwareBrand(cpu), cpuShown = BrandMarks.Shown(cpu,cpuMaker);
        if (h.physical <= 0) Mark(Row(list,"cpu","\uE9F5",l.T("checkCpu"),cpu,CheckState.Unknown),cpuMaker,cpuShown);
        else {
            string advice = OldMicrocode(h) ? l.T("adviceMicrocode",MicrocodeName(h)) : h.physical < RecommendedCores ? l.T("adviceCpu") : null;
            Mark(Row(list,"cpu","\uE9F5",l.T("checkCpu"),l.T("cpuValue",cpu,h.physical,h.logical),advice != null ? CheckState.Warn : CheckState.Ok,advice),
                cpuMaker,l.T("cpuValue",cpuShown,h.physical,h.logical));
        }

        string drive = String.IsNullOrEmpty(cacheFolder) ? "" : (Path.GetPathRoot(cacheFolder) ?? "").TrimEnd('\\');
        if (!freeBytes.HasValue) Row(list,"disk","\uEDA2",l.T("checkDisk"),unknown,CheckState.Unknown);
        else {
            long free = Hardware.GiB(freeBytes.Value);
            var state = free < FreeFailGiB ? CheckState.Fail : free < FreeWarnGiB ? CheckState.Warn : CheckState.Ok;
            Row(list,"disk","\uEDA2",l.T("checkDisk"),l.T("diskValue",size(freeBytes.Value),drive),state,state == CheckState.Ok ? null : l.T("adviceDisk",FreeWarnGiB));
        }
        return list;
    }

    internal const int CommitNowRamGiB = 16;
    internal static bool CommitNow(long ram) { return ram > 0 && ram <= ((long)CommitNowRamGiB << 30); }

    internal const int SystemFreeWarnGiB = 20;
    internal static HardwareCheck SystemDiskCheck(long? free,string drive,Locale l,Func<long,string> size) {
        if (!free.HasValue || Hardware.GiB(free.Value) >= SystemFreeWarnGiB) return null;
        return new HardwareCheck { Key = "systemDisk", Glyph = "\uEDA2", Label = l.T("checkSystemDisk"), Value = l.T("diskValue",size(free.Value),drive),
            State = CheckState.Warn, Advice = l.T("adviceSystemDisk",SystemFreeWarnGiB) };
    }

    internal static HardwareCheck DriverShaderCacheCheck(bool nvidia,string global,bool switchOn,Locale l,Func<long,string> size,string switchPath,string repairPath) {
        ulong? value;
        if (!nvidia || global == null || !NvGlobalCache.TryValue(global,out value)) return null;
        string shown = !value.HasValue ? l.T("nvGlobalDefault") : value.Value == NvGlobalCache.Unlimited ? l.T("nvGlobalUnlimited") : size((long)value.Value << 20);
        var check = new HardwareCheck { Key = "driverShaderCache", Glyph = "\uE7FC", Label = l.T("checkNvGlobalCache"), Value = shown, State = CheckState.Ok };
        if (NvGlobalCache.Enough(value,NvGlobalCache.Wanted)) return check;
        check.State = CheckState.Warn;
        check.Advice = switchOn ? l.T("adviceNvGlobalOn",repairPath) : l.T("adviceNvGlobalOff",switchPath);
        return check;
    }

    internal static string[] PagingFiles() {
        try {
            using (var k = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management"))
                return k == null ? null : k.GetValue("PagingFiles") as string[];
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }

    internal static long[] DriveSpace(string letter) {
        try { var d = new DriveInfo(letter); return new[]{d.AvailableFreeSpace,d.TotalSize}; }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return null; }
    }

    internal static CheckState Verdict(IEnumerable<HardwareCheck> checks) {
        var states = checks.Select(c => c.State).ToList();
        if (states.Contains(CheckState.Fail)) return CheckState.Fail;
        if (states.Contains(CheckState.Warn)) return CheckState.Warn;
        if (states.Contains(CheckState.Unknown)) return CheckState.Unknown;
        return CheckState.Ok;
    }
}
}
