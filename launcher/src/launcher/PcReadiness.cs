// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Microsoft.Win32.SafeHandles;

namespace Coroq {
internal sealed class PcFacts {
    internal int? TdrLevel, TdrDelay;
    internal int RamConfigured, RamRated;
    internal int RamSticks;
    internal RamLayout RamLayout;
    internal string BoardMaker, BoardModel, SystemMaker, BiosDate;
    internal string Firmware;
    internal int CpuFeatures = -1;
    internal bool? GameMode;
    internal bool? Hvci, Vbs;
    internal Guid? PowerScheme;
    internal bool OnBattery;
    internal int? PowerMode;
    internal List<DisplayColor.Link> Links = new List<DisplayColor.Link>();
    internal string PrimaryDevice;
    internal string GameCard, ScreenCard;
    internal bool ScreenApart;
    internal int Hags;
    internal string[] RuntimeMissing;
    internal readonly Dictionary<string,bool?> Seek = new Dictionary<string,bool?>(StringComparer.OrdinalIgnoreCase);

    internal const int HagsUnknown = 0, HagsUnsupported = 1, HagsOff = 2, HagsOn = 3;

    internal static PcFacts Sample() {
        var f = new PcFacts { TdrLevel = null, TdrDelay = null, RamConfigured = 6000, RamRated = 6000, RamSticks = 2, RamLayout = RamLayout.Apart, BoardMaker = "ASUSTeK COMPUTER INC.",
            BoardModel = "ROG STRIX X670E-E", BiosDate = "08/14/2025", Firmware = "uefi", CpuFeatures = PcReadiness.AllFeatures, GameMode = true,
            Hags = HagsOn, RuntimeMissing = new string[0] };
        return f;
    }
}

internal static class PcReadiness {
    internal static readonly string[] FeatureNames = { "AVX2", "AVX", "BMI1", "BMI2", "F16C", "FMA", "LZCNT", "MOVBE", "XSAVE", "SSE3", "SSSE3",
        "SSE4.1", "SSE4.2", "POPCNT", "CMPXCHG16B" };
    internal const int AllFeatures = (1 << 15) - 1;
    internal static readonly Guid PowerSaver = new Guid("a1841308-3541-4fab-bc81-f71556f20b4a");
    internal static readonly string[] Runtimes = { "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll" };

    internal static readonly KeyValuePair<string,string>[] Remappers = {
        Pair("ds4windows","DS4Windows"), Pair("dsx","DSX"), Pair("rewasd","reWASD"), Pair("rewasdengine","reWASD"), Pair("x360ce","x360ce"),
        Pair("joytokey","JoyToKey"), Pair("antimicrox","AntiMicroX") };
    internal static readonly KeyValuePair<string,string>[] Overlays = { Pair("rtss","RivaTuner Statistics Server") };
    static KeyValuePair<string,string> Pair(string process,string name) { return new KeyValuePair<string,string>(process,name); }

    internal static PcFacts Read(Hardware hardware,IEnumerable<string> folders) {
        var f = new PcFacts();
        Try(delegate { ReadTdr(f); });
        Try(delegate { int configured, rated; if (RamSpeed(Smbios(),out configured,out rated)) { f.RamConfigured = configured; f.RamRated = rated; } });
        Try(delegate { ReadSticks(f,Smbios(),hardware == null ? null : hardware.ram); });
        Try(delegate { ReadBoard(f); });
        Try(delegate { f.CpuFeatures = CpuFeatures(); });
        Try(delegate { f.GameMode = GameModeOn(); });
        Try(delegate { f.Hvci = HvciOn(); f.Vbs = VbsFrom(f.Hvci,HypervisorOn(),VbsPolicy()); });
        Try(delegate { ReadPower(f); });
        Try(delegate { f.PowerMode = PowerMode.Now(); });
        Try(delegate {
            f.Links = DisplayColor.Links();
            var primary = Displays.Read().FirstOrDefault(d => d.Primary);
            f.PrimaryDevice = primary == null ? null : primary.Device;
        });
        var luids = new Dictionary<long,long>();
        Try(delegate { luids = HardwareProbe.Luids(); });
        Try(delegate { ScreenCard(f,hardware,luids); });
        Try(delegate { f.Hags = LiveHags(hardware,luids); });
        Try(delegate { f.RuntimeMissing = MissingRuntimes(Environment.GetFolderPath(Environment.SpecialFolder.System),Engine.Folder); });
        foreach (string folder in (folders ?? new string[0]).Where(s => !String.IsNullOrEmpty(s))) {
            string root = DriveOf(folder);
            if (root == null || f.Seek.ContainsKey(root)) continue;
            string at = root;
            Try(delegate { f.Seek[at] = SeekPenalty(at); });
        }
        return f;
    }
    static void Try(Action read) {
        try { read(); }
        catch (Exception e) {
            if (e is OutOfMemoryException || e is StackOverflowException) throw;
        }
    }

    internal static int? Dword(RegistryKey hive,string key,string name) {
        using (var k = hive.OpenSubKey(key)) {
            object v = k == null ? null : k.GetValue(name);
            if (v is int) return (int)v;
            int n;
            return v is string && Int32.TryParse((string)v,NumberStyles.Integer,CultureInfo.InvariantCulture,out n) ? (int?)n : null;
        }
    }
    static string Text(RegistryKey hive,string key,string name) {
        using (var k = hive.OpenSubKey(key)) return k == null ? null : Convert.ToString(k.GetValue(name),CultureInfo.InvariantCulture);
    }
    const string GraphicsDrivers = @"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
    static void ReadTdr(PcFacts f) {
        f.TdrLevel = Dword(Registry.LocalMachine,GraphicsDrivers,"TdrLevel");
        f.TdrDelay = Dword(Registry.LocalMachine,GraphicsDrivers,"TdrDelay");
    }

    [DllImport("kernel32.dll",SetLastError = true)] static extern uint GetSystemFirmwareTable(uint provider,uint id,[Out] byte[] buffer,uint size);
    const uint Rsmb = 0x52534D42;
    static byte[] Smbios() {
        uint size = GetSystemFirmwareTable(Rsmb,0,null,0);
        if (size < 16 || size > 4u << 20) return null;
        var buffer = new byte[size];
        uint got = GetSystemFirmwareTable(Rsmb,0,buffer,size);
        if (got < 16 || got > size) return null;
        var table = new byte[got - 8];
        Array.Copy(buffer,8,table,0,table.Length);
        return table;
    }
    internal static bool RamSpeed(byte[] data,out int configured,out int rated) {
        configured = 0; rated = 0;
        if (data == null) return false;
        int i = 0, bestConfigured = 0, bestRated = 0, anyConfigured = 0, anyRated = 0;
        while (i + 4 <= data.Length) {
            int kind = data[i], length = data[i + 1];
            if (length < 4 || i + length > data.Length) break;
            if (kind == 17 && length >= 0x22) {
                int size = data[i + 0x0C] | data[i + 0x0D] << 8;
                int speed = data[i + 0x15] | data[i + 0x16] << 8;
                int now = data[i + 0x20] | data[i + 0x21] << 8;
                if (size != 0 && size != 0xFFFF && speed >= 2400 && speed < 20000 && now >= 1600) {
                    if (anyConfigured == 0 || now < anyConfigured) { anyConfigured = now; anyRated = speed; }
                    if (now + 200 < speed && (bestConfigured == 0 || now < bestConfigured)) { bestConfigured = now; bestRated = speed; }
                }
            }
            int j = i + length;
            bool ended = false;
            while (j + 1 < data.Length) {
                if (data[j] == 0 && data[j + 1] == 0) { j += 2; ended = true; break; }
                j++;
            }
            if (!ended) break;
            i = j;
        }
        if (bestConfigured > 0) { configured = bestConfigured; rated = bestRated; return true; }
        if (anyConfigured > 0) { configured = anyConfigured; rated = anyRated; return true; }
        return false;
    }
    internal static void ReadSticks(PcFacts f,byte[] table,long? seen) {
        var sticks = RamSticks.Read(table);
        f.RamSticks = sticks == null ? 0 : sticks.Count;
        f.RamLayout = RamSticks.Of(sticks,seen ?? 0);
    }
    internal static bool RamBelowRated(int configured,int rated) { return configured > 0 && rated > 0 && configured + 200 < rated; }

    [DllImport("kernel32.dll")] static extern bool GetFirmwareType(out int type);
    static void ReadBoard(PcFacts f) {
        const string bios = @"HARDWARE\DESCRIPTION\System\BIOS";
        f.BoardMaker = Clean(Text(Registry.LocalMachine,bios,"BaseBoardManufacturer"));
        f.BoardModel = Clean(Text(Registry.LocalMachine,bios,"BaseBoardProduct"));
        f.SystemMaker = Clean(Text(Registry.LocalMachine,bios,"SystemManufacturer"));
        f.BiosDate = Clean(Text(Registry.LocalMachine,bios,"BIOSReleaseDate"));
        int type;
        try { if (GetFirmwareType(out type)) f.Firmware = type == 2 ? "uefi" : type == 1 ? "legacy" : null; }
        catch (EntryPointNotFoundException) {}
    }
    static readonly string[] Placeholders = { "to be filled by o.e.m.", "default string", "system product name", "system manufacturer",
        "base board product name", "not applicable", "none", "o.e.m." };
    internal static string Clean(string s) {
        if (s == null) return null;
        string joined = String.Join(" ",s.Split((char[])null,StringSplitOptions.RemoveEmptyEntries).Select(w => new string(w.Where(c => !Char.IsControl(c)).ToArray())).Where(w => w.Length > 0));
        if (joined.Length > 100) joined = joined.Substring(0,100);
        return joined.Length == 0 || Placeholders.Contains(joined.ToLowerInvariant()) ? null : joined;
    }

    [DefaultDllImportSearchPaths(DllImportSearchPath.ApplicationDirectory | DllImportSearchPath.System32)]
    [DllImport("coroq_simd.dll",ExactSpelling = true)] static extern uint coroq_cpu_features();
    [DllImport("kernel32.dll")] static extern bool IsProcessorFeaturePresent(int feature);
    const int AvxPresent = 39, Avx2Present = 40;
    static int CpuFeatures() {
        try {
            uint bits = coroq_cpu_features();
            if ((bits & 0x80000000u) != 0) return (int)(bits & AllFeatures);
        } catch (Exception e) {
            if (!(e is DllNotFoundException || e is EntryPointNotFoundException || e is BadImageFormatException)) throw;
        }
        if (!Environment.Is64BitProcess) return -1;
        bool avx2 = IsProcessorFeaturePresent(Avx2Present), avx = IsProcessorFeaturePresent(AvxPresent);
        if (avx2 && avx) return -1;
        return AllFeatures & ~(avx2 ? 0 : 1) & ~(avx ? 0 : 2);
    }
    internal static List<string> MissingFeatures(int bits) {
        var missing = new List<string>();
        if (bits < 0) return missing;
        for (int i = 0; i < FeatureNames.Length; i++) if ((bits & (1 << i)) == 0) missing.Add(FeatureNames[i]);
        return missing;
    }

    static bool? GameModeOn() {
        int? auto = Dword(Registry.CurrentUser,@"Software\Microsoft\GameBar","AutoGameModeEnabled");
        if (!auto.HasValue) auto = Dword(Registry.CurrentUser,@"Software\Microsoft\GameBar","AllowAutoGameMode");
        return auto.HasValue ? (bool?)(auto.Value != 0) : null;
    }

    [StructLayout(LayoutKind.Sequential)] struct CodeIntegrity { public uint Length, Options; }
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int kind,ref CodeIntegrity info,int length,IntPtr returned);
    const int CodeIntegrityInformation = 103;
    const uint HvciKernelEnforced = 0x400;
    internal static bool HvciFrom(uint options) { return (options & HvciKernelEnforced) != 0; }
    const string DeviceGuard = @"SYSTEM\CurrentControlSet\Control\DeviceGuard";
    static bool? HvciOn() {
        var info = new CodeIntegrity { Length = (uint)Marshal.SizeOf(typeof(CodeIntegrity)) };
        try { if (NtQuerySystemInformation(CodeIntegrityInformation,ref info,(int)info.Length,IntPtr.Zero) >= 0) return HvciFrom(info.Options); }
        catch (Exception e) { if (!(e is DllNotFoundException || e is EntryPointNotFoundException)) throw; }
        int? enabled = Dword(Registry.LocalMachine,DeviceGuard + @"\Scenarios\HypervisorEnforcedCodeIntegrity","Enabled");
        return enabled.HasValue ? (bool?)(enabled.Value == 1) : null;
    }
    static bool? VbsPolicy() {
        int? enabled = Dword(Registry.LocalMachine,DeviceGuard,"EnableVirtualizationBasedSecurity");
        return enabled.HasValue ? (bool?)(enabled.Value == 1) : null;
    }
    [DllImport("coroq_simd.dll",ExactSpelling = true)] static extern uint coroq_hypervisor();
    static bool? HypervisorOn() {
        try { return coroq_hypervisor() != 0; }
        catch (Exception e) {
            if (e is DllNotFoundException || e is EntryPointNotFoundException || e is BadImageFormatException) return null;
            throw;
        }
    }
    internal static bool? VbsFrom(bool? hvci,bool? hypervisor,bool? policy) {
        return hvci == true ? true : hypervisor == false ? false : policy;
    }

    [DllImport("powrprof.dll")] static extern uint PowerGetActiveScheme(IntPtr root,out IntPtr scheme);
    [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr memory);
    [StructLayout(LayoutKind.Sequential)] struct PowerStatus { public byte AcLine, Battery, Percent, Saver; public int Life, FullLife; }
    [DllImport("kernel32.dll")] static extern bool GetSystemPowerStatus(out PowerStatus status);
    static void ReadPower(PcFacts f) {
        IntPtr scheme;
        if (PowerGetActiveScheme(IntPtr.Zero,out scheme) == 0 && scheme != IntPtr.Zero) {
            try { f.PowerScheme = (Guid)Marshal.PtrToStructure(scheme,typeof(Guid)); }
            finally { LocalFree(scheme); }
        }
        PowerStatus status;
        if (GetSystemPowerStatus(out status)) f.OnBattery = status.AcLine == 0 && (status.Battery & 128) == 0;
    }
    static bool SaverPlan(PcFacts f) { return f.PowerScheme.HasValue && f.PowerScheme.Value == PowerSaver; }

    [StructLayout(LayoutKind.Sequential)] struct OpenFromLuid { public uint LuidLow; public int LuidHigh; public uint Adapter; }
    [StructLayout(LayoutKind.Sequential)] struct QueryInfo { public uint Adapter; public int Type; public IntPtr Data; public uint Size; }
    [StructLayout(LayoutKind.Sequential)] struct CloseInfo { public uint Adapter; }
    [DllImport("gdi32.dll")] static extern int D3DKMTOpenAdapterFromLuid(ref OpenFromLuid open);
    [DllImport("gdi32.dll")] static extern int D3DKMTQueryAdapterInfo(ref QueryInfo query);
    [DllImport("gdi32.dll")] static extern int D3DKMTCloseAdapter(ref CloseInfo close);
    const int Wddm27Caps = 70;
    static long? LuidOf(Gpu gpu,Dictionary<long,long> luids) {
        long luid;
        return gpu != null && gpu.device.HasValue && luids.TryGetValue(((long)(uint)gpu.vendor << 32) | (uint)gpu.device.Value,out luid) ? (long?)luid : null;
    }
    static DisplayColor.Link MainLink(PcFacts f) {
        return f.Links.FirstOrDefault(k => f.PrimaryDevice != null && String.Equals(k.Device,f.PrimaryDevice,StringComparison.OrdinalIgnoreCase))
            ?? (f.Links.Count == 1 ? f.Links[0] : null);
    }
    internal static void ScreenCard(PcFacts f,Hardware hardware,Dictionary<long,long> luids) {
        var link = MainLink(f);
        var game = hardware == null ? null : hardware.Preferred;
        if (link == null || game == null) return;
        var screen = hardware.gpus.Where(g => LuidOf(g,luids) == link.Adapter).ToList();
        if (screen.Count != 1) return;
        f.GameCard = game.name; f.ScreenCard = screen[0].name; f.ScreenApart = screen[0] != game;
    }
    static int LiveHags(Hardware hardware,Dictionary<long,long> luids) {
        long? luid = LuidOf(hardware == null ? null : hardware.Preferred,luids);
        if (!luid.HasValue) return PcFacts.HagsUnknown;
        var open = new OpenFromLuid { LuidLow = (uint)(luid.Value & 0xFFFFFFFF), LuidHigh = (int)(luid.Value >> 32) };
        if (D3DKMTOpenAdapterFromLuid(ref open) != 0) return PcFacts.HagsUnknown;
        IntPtr caps = Marshal.AllocHGlobal(16);
        try {
            Marshal.WriteInt64(caps,0,0); Marshal.WriteInt64(caps,8,0);
            var query = new QueryInfo { Adapter = open.Adapter, Type = Wddm27Caps, Data = caps, Size = 4 };
            if (D3DKMTQueryAdapterInfo(ref query) != 0) return PcFacts.HagsUnknown;
            int value = Marshal.ReadInt32(caps) & 3;
            return value == 3 ? PcFacts.HagsOn : value == 1 ? PcFacts.HagsOff : PcFacts.HagsUnsupported;
        } finally {
            Marshal.FreeHGlobal(caps);
            var close = new CloseInfo { Adapter = open.Adapter };
            D3DKMTCloseAdapter(ref close);
        }
    }

    internal static string[] MissingRuntimes(string system,string engine) {
        return Runtimes.Where(name => !File.Exists(Path.Combine(system,name)) && (engine == null || !File.Exists(Path.Combine(engine,name)))).ToArray();
    }

    internal static string DriveOf(string folder) {
        try {
            string root = Path.GetPathRoot(Path.GetFullPath(folder));
            return root != null && root.Length >= 2 && Char.IsLetter(root[0]) && root[1] == ':' ? root.Substring(0,2).ToUpperInvariant() : null;
        } catch (Exception e) {
            if (e is ArgumentException || e is NotSupportedException || e is PathTooLongException || e is System.Security.SecurityException) return null;
            throw;
        }
    }
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern SafeFileHandle CreateFile(string name,uint access,uint share,IntPtr security,uint disposition,uint flags,IntPtr template);
    [DllImport("kernel32.dll",SetLastError = true)]
    static extern bool DeviceIoControl(SafeFileHandle device,uint code,byte[] input,int inputSize,byte[] output,int outputSize,out int returned,IntPtr overlapped);
    const uint QueryProperty = 0x002D1400, ShareReadWrite = 3, OpenExisting = 3;
    const int SeekPenaltyProperty = 7;
    internal static bool? SeekPenalty(string drive) {
        using (var handle = CreateFile(@"\\.\" + drive,0,ShareReadWrite,IntPtr.Zero,OpenExisting,0,IntPtr.Zero)) {
            if (handle.IsInvalid) return null;
            var query = new byte[12];
            BitConverter.GetBytes(SeekPenaltyProperty).CopyTo(query,0);
            var answer = new byte[12];
            int returned;
            if (!DeviceIoControl(handle,QueryProperty,query,query.Length,answer,answer.Length,out returned,IntPtr.Zero) || returned < 9) return null;
            return answer[8] != 0;
        }
    }

    static DateTime processesAt;
    static string[] processes = new string[0];
    internal static string[] Running() {
        lock (Remappers) {
            if (DateTime.UtcNow - processesAt < TimeSpan.FromSeconds(5)) return processes;
            var names = new List<string>();
            try {
                foreach (var p in Process.GetProcesses()) {
                    using (p) {
                        try { names.Add(p.ProcessName.ToLowerInvariant()); } catch (InvalidOperationException) {}
                    }
                }
            } catch (Exception e) {
                if (!(e is InvalidOperationException || e is System.ComponentModel.Win32Exception || e is NotSupportedException)) throw;
            }
            processes = names.Distinct().ToArray();
            processesAt = DateTime.UtcNow;
            return processes;
        }
    }
    internal static List<string> Found(KeyValuePair<string,string>[] list,IEnumerable<string> running) {
        var set = new HashSet<string>(running ?? new string[0],StringComparer.OrdinalIgnoreCase);
        return list.Where(p => set.Contains(p.Key)).Select(p => p.Value).Distinct().ToList();
    }

    internal enum Possible { No, Unknown, Likely, Yes }
    internal static Possible GpuSupport(Gpu g) {
        if (g == null) return Possible.Unknown;
        string upper = (g.name ?? "").ToUpperInvariant();
        if (g.Nvidia) {
            var rtx = Regex.Match(upper,@"\bRTX\s*(?:A)?([0-9]{2})[0-9]{2}\b");
            if (rtx.Success) return Int32.Parse(rtx.Groups[1].Value,CultureInfo.InvariantCulture) >= 30 ? Possible.Yes : Possible.No;
            if (upper.Contains("GTX") || upper.Contains("GT ") || upper.Contains("TITAN")) return Possible.No;
            return Possible.Unknown;
        }
        if (g.Amd) {
            int at = upper.IndexOf("RX ",StringComparison.Ordinal);
            if (at < 0) return upper.Contains("VEGA") || upper.Contains("R9 ") || upper.Contains("R7 ") ? Possible.No : Possible.Unknown;
            string digits = new string(upper.Substring(at + 3).TakeWhile(Char.IsDigit).ToArray());
            if (digits.Length == 4) return "5679".IndexOf(digits[0]) >= 0 ? Possible.Yes : Possible.No;
            if (digits.Length == 3) return Possible.No;
            return upper.Substring(at).StartsWith("RX VEGA",StringComparison.Ordinal) ? Possible.No : Possible.Unknown;
        }
        if (g.vendor == 0x8086) return upper.Contains("ARC") ? Possible.Yes : Possible.No;
        return Possible.Unknown;
    }
    internal static Possible CpuSupport(string name) {
        string upper = (name ?? "").ToUpperInvariant();
        if (upper.Contains("INTEL")) {
            if (upper.Contains("CORE(TM) ULTRA") || upper.Contains("CORE ULTRA")) return Possible.Yes;
            foreach (string tier in new[]{"I3-","I5-","I7-","I9-"}) {
                int at = upper.IndexOf(tier,StringComparison.Ordinal);
                if (at < 0) continue;
                string d = new string(upper.Substring(at + 3).TakeWhile(Char.IsDigit).ToArray());
                int gen;
                if (d.Length == 5) gen = Int32.Parse(d.Substring(0,2),CultureInfo.InvariantCulture);
                else if (d.Length == 4 && d[0] == '1') gen = Int32.Parse(d.Substring(0,2),CultureInfo.InvariantCulture);
                else if (d.Length == 4) gen = d[0] - '0';
                else if (d.Length == 3) gen = 1;
                else return Possible.Unknown;
                return gen >= 10 ? Possible.Yes : Possible.No;
            }
            if (Regex.IsMatch(upper,@"CORE(?:\(TM\))? [3579] ")) return Possible.Yes;
            return Possible.Unknown;
        }
        if (upper.Contains("RYZEN")) {
            if (upper.Contains("THREADRIPPER")) return Possible.Unknown;
            if (upper.Contains("RYZEN AI") || upper.Contains("RYZEN Z")) return Possible.Yes;
            var words = upper.Split((char[])null,StringSplitOptions.RemoveEmptyEntries);
            int r = Array.IndexOf(words,"RYZEN");
            if (r < 0) return Possible.Unknown;
            string model = words.Skip(r + 2).FirstOrDefault(w => w != "PRO");
            if (model == null) return Possible.Unknown;
            string d = new string(model.TakeWhile(Char.IsDigit).ToArray()), suffix = model.Substring(d.Length);
            if (d.Length != 4) return Possible.Unknown;
            if (d[0] == '1' || d[0] == '2') return Possible.No;
            if (d[0] == '3' && (suffix.Contains("G") || suffix.Contains("U") || suffix.Contains("H"))) return Possible.No;
            if (d[0] == '3' || d[0] == '4') return Possible.Likely;
            return Possible.Yes;
        }
        return Possible.Unknown;
    }
    internal static string BoardVendor(string maker,string system) {
        string m = String.IsNullOrEmpty(maker) ? system ?? "" : maker;
        string lower = m.ToLowerInvariant();
        var words = Regex.Split(lower,"[^a-z0-9]+");
        Func<string,bool> word = w => words.Contains(w);
        if (lower.Contains("asustek") || word("asus")) return "asus";
        if (lower.Contains("micro-star") || lower.Contains("micro star") || word("msi")) return "msi";
        if (lower.Contains("gigabyte") || word("aorus")) return "gigabyte";
        if (lower.Contains("asrock")) return "asrock";
        if (word("dell") || word("alienware") || word("hp") || lower.Contains("hewlett") || lower.Contains("lenovo") || word("acer")
            || lower.Contains("medion") || lower.Contains("fujitsu")) return "oem";
        return "generic";
    }
    internal static int? BiosYear(string date) {
        foreach (string w in Regex.Split(date ?? "","[^0-9]+")) {
            int y;
            if (w.Length == 4 && Int32.TryParse(w,NumberStyles.None,CultureInfo.InvariantCulture,out y) && y >= 1990 && y < 2100) return y;
        }
        return null;
    }
    internal static string RebarWhy(Hardware h) {
        bool stream = Tuning.LoweredByRebar(h,"streamBudget"), textures = Tuning.LoweredByRebar(h,"textureDetail");
        return stream && textures ? "rebarOffWhy" : stream ? "rebarOffWhyStream" : textures ? "rebarOffWhyTextures" : "rebarOffWhyCopy";
    }
    internal static string RebarAdvice(Hardware h,PcFacts f,Locale l) {
        var g = h.Preferred;
        string cpu = h.Cpu, why = l.T(RebarWhy(h));
        var gpu = GpuSupport(g);
        var processor = CpuSupport(cpu);
        var reasons = new List<string>();
        if (gpu == Possible.No) reasons.Add(l.T("rebarGpuOld"));
        if (processor == Possible.No) reasons.Add(l.T("rebarCpuOld"));
        else if (processor == Possible.Likely) reasons.Add(l.T("rebarCpuBoard"));
        if (gpu == Possible.No || processor == Possible.No) return reasons.Aggregate(why,l.Follow);
        string vendor = f == null ? "generic" : BoardVendor(f.BoardMaker,f.SystemMaker);
        bool legacy = f != null && f.Firmware == "legacy";
        int? year = f == null ? null : BiosYear(f.BiosDate);
        if (legacy) reasons.Add(l.T("rebarLegacy"));
        if (vendor == "oem") reasons.Add(l.T("rebarOem"));
        if (year.HasValue && year.Value < 2021) reasons.Add(l.T("rebarBiosOld"));
        var steps = new List<string> { l.T("rebarStepEnter") };
        if (legacy) { steps.Add(l.T("rebarStepMbr")); steps.Add(l.T("rebarStepCsm")); }
        steps.Add(l.T("rebarStep_" + vendor));
        if (g != null && g.Nvidia && Regex.IsMatch((g.name ?? "").ToUpperInvariant(),@"\bRTX\s*30[0-9]{2}\b")) steps.Add(l.T("rebarStepVbios"));
        steps.Add(l.T("rebarStepSave"));
        var text = new List<string> { why };
        text.AddRange(reasons);
        string head = l.Sentences(text);
        return head + "\n" + String.Join("\n",steps.Select((s,i) => (i + 1).ToString(CultureInfo.InvariantCulture) + ". " + s));
    }

    internal static string Technology(uint technology) {
        switch (technology) {
            case 0: return "VGA";
            case 4: return "DVI";
            case 5: return "HDMI";
            case 10: case 18: return "DisplayPort";
            case 15: return "Miracast";
            default: return null;
        }
    }
    static HardwareCheck Warn(string key,string glyph,string label,string value,string advice,CheckState state = CheckState.Warn) {
        return new HardwareCheck { Key = key, Glyph = glyph, Label = label, Value = value, State = state, Advice = advice };
    }
    internal static List<HardwareCheck> Rows(PcFacts f,Locale l,string gameFolder,string cacheFolder,IEnumerable<string> running) {
        var rows = new List<HardwareCheck>();
        if (f == null) return rows;
        var missing = MissingFeatures(f.CpuFeatures);
        if (missing.Count > 0)
            rows.Add(Warn("cpuFeatures","\uE9F5",l.T("checkCpuFeatures"),l.T("cpuFeaturesMissing",l.Series(missing)),l.T("adviceCpuFeatures"),CheckState.Fail));
        if (f.RuntimeMissing != null && f.RuntimeMissing.Length > 0)
            rows.Add(Warn("vcRuntime","\uE7B8",l.T("checkVcRuntime"),l.T("vcRuntimeMissing",l.Series(f.RuntimeMissing)),l.T("adviceVcRuntime")));
        if (RamBelowRated(f.RamConfigured,f.RamRated))
            rows.Add(Warn("ramSpeed","\uE964",l.T("checkRamSpeed"),l.T("ramSpeedValue",f.RamConfigured,f.RamRated),l.T("adviceRamSpeed")));
        if (f.RamLayout == RamLayout.OneStick)
            rows.Add(Warn("ramSticks","\uE964",l.T("checkRamSticks"),l.T("ramOneStick"),l.T("adviceRamOneStick")));
        else if (f.RamLayout == RamLayout.OneChannel)
            rows.Add(Warn("ramSticks","\uE964",l.T("checkRamSticks"),l.T("ramOneChannel",f.RamSticks),l.T("adviceRamOneChannel")));
        if (f.TdrLevel.HasValue && f.TdrLevel.Value == 0)
            rows.Add(Warn("tdr","\uE7F4",l.T("checkTdr"),l.T("tdrOff"),l.T("adviceTdrOff")));
        else if (f.TdrDelay.HasValue && f.TdrDelay.Value < 2)
            rows.Add(Warn("tdr","\uE7F4",l.T("checkTdr"),l.T("tdrShort",f.TdrDelay.Value),l.T("adviceTdrShort")));
        string gameDrive = gameFolder == null ? null : DriveOf(gameFolder), cacheDrive = cacheFolder == null ? null : DriveOf(cacheFolder);
        bool? hdd;
        if (gameDrive != null && f.Seek.TryGetValue(gameDrive,out hdd) && hdd == true)
            rows.Add(Warn("gameDrive","\uEDA2",l.T("checkGameDrive"),l.T("driveHdd",gameDrive),l.T("adviceGameHdd")));
        if (cacheDrive != null && f.Seek.TryGetValue(cacheDrive,out hdd) && hdd == true)
            rows.Add(Warn("cacheDrive","\uEDA2",l.T("checkCacheDrive"),l.T("driveHdd",cacheDrive),l.T("adviceCacheHdd")));
        var remappers = Found(Remappers,running);
        if (remappers.Count > 0) rows.Add(Warn("remappers","\uE7FC",l.T("checkRemappers"),l.Series(remappers),l.T("adviceRemappers")));
        var overlays = Found(Overlays,running);
        if (overlays.Count > 0) rows.Add(Warn("overlays","\uE7F4",l.T("checkOverlays"),l.Series(overlays),l.T("adviceOverlays")));
        if (f.GameMode == false) rows.Add(Warn("gameMode","\uE7FC",l.T("checkGameMode"),l.T("gameModeOff"),l.T("adviceGameMode")));
        if (f.OnBattery) rows.Add(Warn("power","\uE83F",l.T("checkPower"),l.T("powerBattery"),l.T("advicePowerBattery")));
        else if (SaverPlan(f)) rows.Add(Warn("power","\uE83F",l.T("checkPower"),l.T("powerSaver"),l.T("advicePowerSaver")));
        else if (PowerMode.HoldsBack(f.PowerMode)) rows.Add(Warn("power","\uE83F",l.T("checkPower"),l.T("powerMode"),l.T("advicePowerMode")));
        var link = MainLink(f);
        if (link != null && f.ScreenApart)
            rows.Add(Warn("screenCard","\uE7F4",l.T("checkScreenCard"),f.ScreenCard,l.T(link.BuiltIn ? "adviceScreenBuiltIn" : "adviceScreenCard",f.GameCard),
                link.BuiltIn ? CheckState.Ok : CheckState.Warn));
        if (link != null && link.Hz > 0) {
            int hz = (int)Math.Round(link.Hz), preferred = (int)Math.Round(link.PreferredHz);
            string tech = Technology(link.Technology);
            string value = tech == null ? l.T("displayHz",hz) : l.T("displayValue",hz,tech);
            if (hz < 50) rows.Add(Warn("display","\uE7F4",l.T("checkDisplay"),value,l.T("adviceDisplayLow",hz)));
            else if (preferred > hz + 1) rows.Add(Warn("display","\uE7F4",l.T("checkDisplay"),value,l.T("adviceDisplayBelow",preferred,hz)));
        }
        return rows;
    }
    internal static void Hags(List<HardwareCheck> checks,int live,int? mode,Locale l) {
        if (live == PcFacts.HagsOn || live == PcFacts.HagsUnsupported) { checks.RemoveAll(c => c.Key == "hags"); return; }
        if (live == PcFacts.HagsOff && mode == 2) {
            checks.RemoveAll(c => c.Key == "hags");
            checks.Add(Warn("hags","\uE7F4",l.T("checkHags"),l.T("hagsRestart"),l.T("adviceHagsRestart")));
        } else if (live == PcFacts.HagsOff && !checks.Any(c => c.Key == "hags"))
            checks.Add(Warn("hags","\uE7F4",l.T("checkHags"),l.T("hagsOff"),l.T("adviceHags")));
    }
    internal static string Report(PcFacts f,string gameFolder,string cacheFolder) {
        if (f == null) return "";
        var text = new System.Text.StringBuilder();
        Func<int?,string> n = v => v.HasValue ? v.Value.ToString(CultureInfo.InvariantCulture) : "default";
        text.Append("gpu timeout    TdrLevel ").Append(n(f.TdrLevel)).Append(", TdrDelay ").Append(n(f.TdrDelay)).Append('\n');
        text.Append("memory speed   ").Append(f.RamConfigured > 0 ? f.RamConfigured + " of " + f.RamRated + " MT/s" : "unknown").Append('\n');
        text.Append("memory sticks  ").Append(f.RamSticks == 0 ? "unknown" : f.RamSticks.ToString(CultureInfo.InvariantCulture)
            + (f.RamLayout == RamLayout.Unknown ? "" : f.RamLayout == RamLayout.Apart ? ", several channels" : ", single channel")).Append('\n');
        text.Append("firmware       ").Append(f.Firmware ?? "unknown").Append(", board ").Append(BoardVendor(f.BoardMaker,f.SystemMaker))
            .Append(", BIOS year ").Append(BiosYear(f.BiosDate).HasValue ? BiosYear(f.BiosDate).Value.ToString(CultureInfo.InvariantCulture) : "unknown").Append('\n');
        var missing = MissingFeatures(f.CpuFeatures);
        text.Append("cpu x86-64-v3  ").Append(f.CpuFeatures < 0 ? "unknown" : missing.Count == 0 ? "all" : "missing " + String.Join(", ",missing)).Append('\n');
        text.Append("hags live      ").Append(new[]{"unknown","unsupported","off","on"}[f.Hags]).Append('\n');
        text.Append("vc++ runtime   ").Append(f.RuntimeMissing == null ? "unknown" : f.RuntimeMissing.Length == 0 ? "present" : "missing " + String.Join(", ",f.RuntimeMissing)).Append('\n');
        text.Append("game mode      ").Append(f.GameMode.HasValue ? (f.GameMode.Value ? "on" : "off") : "default").Append('\n');
        text.Append("core isolation ").Append(f.Hvci == true ? "memory integrity on" : f.Vbs == true ? "virtualization-based security on"
            : f.Hvci == false || f.Vbs == false ? "off" : "unknown").Append('\n');
        text.Append("power          ").Append(f.OnBattery ? "on battery" : SaverPlan(f) ? "power saver" : PowerMode.HoldsBack(f.PowerMode) ? "held back" : "ok")
            .Append(", Windows' power mode ").Append((PowerMode.Word(f.PowerMode) ?? "unknown").Replace('_',' ')).Append('\n');
        if (f.ScreenCard != null)
            text.Append("screen on      ").Append(f.ScreenCard).Append(f.ScreenApart ? ", the game on " + f.GameCard : ", as the game").Append('\n');
        foreach (var k in f.Links)
            text.Append("display        ").Append(k.BuiltIn ? "built in" : Technology(k.Technology) ?? "other").Append(", ").Append(k.Hz.ToString("0.##",CultureInfo.InvariantCulture))
                .Append(" Hz (preferred ").Append(k.PreferredHz.ToString("0.##",CultureInfo.InvariantCulture)).Append(" Hz)").Append('\n');
        foreach (var where in new[]{ new KeyValuePair<string,string>("game",gameFolder), new KeyValuePair<string,string>("cache",cacheFolder) }) {
            string drive = where.Value == null ? null : DriveOf(where.Value);
            bool? hdd;
            if (drive == null || !f.Seek.TryGetValue(drive,out hdd)) continue;
            text.Append("drive          the ").Append(where.Key).Append(" on ").Append(drive).Append(": ")
                .Append(hdd == true ? "a hard disk" : hdd == false ? "an SSD" : "a drive that does not say").Append('\n');
        }
        return text.ToString();
    }
}
}
