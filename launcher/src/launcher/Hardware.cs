// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;

namespace Coroq {
internal sealed class Gpu {
    public string name { get; set; }
    public int vendor { get; set; }
    public int? device { get; set; }
    public long? cpu_visible { get; set; }
    internal bool? Rebar { get { return RebarProbe.On(cpu_visible); } }
    internal int EngineSeries;
    public long vram { get; set; }
    public long? budget { get; set; }
    public bool? probed { get; set; }
    public string driver { get; set; }
    public bool fl12 { get; set; }
    public bool? uma { get; set; }
    public bool? sm66 { get; set; }
    public bool? mesh { get; set; }
    public bool? barycentrics { get; set; }
    public bool? bindless { get; set; }
    public bool? root11 { get; set; }
    public bool? barriers { get; set; }
    public bool? upload_heap { get; set; }
    public int? dxr { get; set; }
    public int wave_min { get; set; }
    public int wave_max { get; set; }
    public string driver_date { get; set; }

    internal string VendorName {
        get {
            switch (vendor) {
                case 0x10de: return "NVIDIA";
                case 0x1002: return "AMD";
                case 0x8086: return "Intel";
                default: return "0x" + vendor.ToString("X4");
            }
        }
    }
    internal const string MeshEmulation = "COROQ_MESH_EMULATION";
    internal bool MeshEmulated { get { return mesh == false && Product.Enabled(MeshEmulation); } }
    internal bool PreferredCandidate {
        get { return fl12 && sm66 != false && bindless != false && barriers != false && (mesh != false || MeshEmulated) && root11 != false && !BeforeBarriers; }
    }
    internal bool Compatible {
        get { return !BeforeBarriers && (probed == false || (fl12 && sm66 != false && barriers != false && (mesh == true || MeshEmulated) && bindless == true && root11 == true)); }
    }
    internal bool BeforeBarriers { get { return GpuFamily.BeforeBarriers(vendor,device,name); } }
    internal const string BarycentricsFallback = "COROQ_BARYCENTRICS_FALLBACK";
    internal static bool BarycentricsEmulated { get { return Product.Enabled(BarycentricsFallback); } }
    internal bool SurfacesMissing { get { return fl12 && mesh == true && barycentrics == false && !BarycentricsEmulated; } }
    internal long VideoGiB { get { return vram <= 0 ? 0 : Math.Max(1,Hardware.GiB(vram)); } }
    internal bool Nvidia { get { return vendor == 0x10de; } }
    internal bool Rtx { get { return Nvidia && (name ?? "").IndexOf("RTX",StringComparison.OrdinalIgnoreCase) >= 0; } }
    internal bool Amd { get { return vendor == 0x1002; } }
    internal bool Arc { get { return vendor == 0x8086 && (name ?? "").IndexOf("Arc",StringComparison.OrdinalIgnoreCase) >= 0; } }
    internal bool Dxr11 {
        get {
            if (dxr.HasValue) return dxr.Value >= 11;
            return probed == false && (Rtx || RadeonSeries >= 6000);
        }
    }
    internal bool DxrEmulated { get { return Nvidia && !Rtx && dxr.HasValue && dxr.Value >= 10; } }
    internal int RadeonSeries {
        get {
            var m = System.Text.RegularExpressions.Regex.Match(name ?? "",@"\bRX\s*([5-9])[0-9]{3}",System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);
            return Amd && m.Success ? (m.Groups[1].Value[0] - '0') * 1000 : 0;
        }
    }
    internal int RtxSeries { get { return Rtx ? GpuFamily.Series(EngineSeries,device,name) : 0; } }
}

internal sealed class Hardware {
    public Gpu[] gpus { get; set; }
    public int physical { get; set; }
    public int logical { get; set; }
    public long? ram { get; set; }
    public long? installed_ram { get; set; }
    public long? available_ram { get; set; }
    public string Cpu { get; set; }
    public long Microcode { get; set; }
    public string Build { get; set; }
    public string Release { get; set; }
    internal static bool Enabled { get { return Product.Enabled("COROQ_LAUNCHER_HARDWARE") && !Product.TestHeadless; } }

    internal const string InstalledMemory = "COROQ_INSTALLED_MEMORY";
    internal const long ReservedMost = 3L << 30;
    internal long? Memory {
        get {
            bool told = ram.HasValue && installed_ram.HasValue && Product.Enabled(InstalledMemory);
            return told && installed_ram.Value >= ram.Value && installed_ram.Value - ram.Value <= ReservedMost ? installed_ram : ram;
        }
    }

    internal static Hardware Cached(string home) {
        try {
            var file = System.IO.Path.Combine(home,"hardware.json");
            if (!System.IO.File.Exists(file)) return null;
            var machine = Files.Json.Deserialize<Hardware>(System.IO.File.ReadAllText(file));
            return machine != null && machine.gpus != null ? machine : null;
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return null; }
    }
    internal void Save(string home) {
        string temp = Files.Unique(home);
        try {
            System.IO.File.WriteAllText(temp,Files.Json.Serialize(this));
            Files.Publish(temp,System.IO.Path.Combine(home,"hardware.json"));
        } finally { System.IO.File.Delete(temp); }
    }

    internal Gpu Preferred {
        get { return gpus == null ? null : gpus.OrderByDescending(g => Product.Enabled("COROQ_DEDICATED_GPU") && g.PreferredCandidate)
            .ThenByDescending(g => g.fl12)
            .ThenByDescending(g => g.uma == false).ThenByDescending(g => g.mesh != false).FirstOrDefault(); }
    }
    internal bool OneDiscrete { get { return gpus != null && gpus.Count(g => g.fl12 && g.uma == false) == 1; } }
    internal bool Multiple { get { return gpus != null && gpus.Length > 1; } }

    [DefaultDllImportSearchPaths(DllImportSearchPath.ApplicationDirectory | DllImportSearchPath.System32)]
    [DllImport("coroq_simd.dll", ExactSpelling = true)]
    static extern UIntPtr coroq_hardware([Out] byte[] buffer, UIntPtr capacity);

    internal static string ReadName(string key,string value) {
        try { return Convert.ToString(Registry.GetValue(key,value,null)).Trim(); }
        catch (System.Security.SecurityException) { return null; }
        catch (UnauthorizedAccessException) { return null; }
        catch (System.IO.IOException) { return null; }
    }
    internal static long Revision(byte[] update) {
        return update == null || (update.Length != 4 && update.Length != 8) ? 0 : BitConverter.ToUInt32(update,update.Length - 4);
    }
    static long ReadMicrocode() {
        try { return Revision(Registry.GetValue(@"HKEY_LOCAL_MACHINE\HARDWARE\DESCRIPTION\System\CentralProcessor\0","Update Revision",null) as byte[]); }
        catch (System.Security.SecurityException) { return 0; }
        catch (UnauthorizedAccessException) { return 0; }
        catch (System.IO.IOException) { return 0; }
    }
    internal static Hardware Detect() {
        var machine = new Hardware();
        try {
            var bytes = new byte[64 * 1024];
            int size = checked((int)coroq_hardware(bytes,(UIntPtr)bytes.Length).ToUInt64());
            if (size > 0) machine = Files.Json.Deserialize<Hardware>(Encoding.UTF8.GetString(bytes,0,size));
        } catch (DllNotFoundException) {}
          catch (EntryPointNotFoundException) {}
          catch (BadImageFormatException) {}
        if (machine == null) machine = new Hardware();
        if (machine.gpus == null || machine.gpus.Length == 0) machine.gpus = HardwareProbe.Dxgi() ?? HardwareProbe.Wmi();
        machine.gpus = HardwareProbe.Cards(machine.gpus,HardwareProbe.Adapters,HardwareProbe.LeftOut);
        HardwareProbe.Fill(machine);
        RebarProbe.Fill(machine.gpus);
        machine.Cpu = ReadName(@"HKEY_LOCAL_MACHINE\HARDWARE\DESCRIPTION\System\CentralProcessor\0","ProcessorNameString");
        machine.Microcode = ReadMicrocode();
        machine.Build = ReadName(@"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion","CurrentBuildNumber");
        machine.Release = ReadName(@"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion","DisplayVersion");
        foreach (var gpu in machine.gpus ?? new Gpu[0]) gpu.driver_date = Requirements.ReadDriverDate(gpu);
        int build;
        if (Int32.TryParse(machine.Build,out build) && build < Requirements.Windows11Build)
            foreach (var gpu in machine.gpus ?? new Gpu[0]) {
                if (gpu.fl12 && gpu.sm66 == false) gpu.sm66 = null;
                if (gpu.barriers == false) gpu.barriers = null;
            }
        return machine;
    }

    internal static long GiB(long bytes) { return (bytes + (1L << 29)) >> 30; }

    internal static Hardware Sample() {
        var gpu = new Gpu { name = "NVIDIA GeForce RTX 5080", vendor = 0x10de, vram = 16L << 30,
            driver = "32.0.16.2114", driver_date = "2026-10-28", budget = 15947792384L, fl12 = true, uma = false, sm66 = true, mesh = true, barycentrics = true,
            bindless = true, root11 = true, wave_min = 32, wave_max = 32, barriers = true, upload_heap = true, dxr = 11, cpu_visible = 16L << 30 };
        return new Hardware { gpus = new[]{gpu}, Cpu = "AMD Ryzen 9 7950X", physical = 16, logical = 32,
            ram = 64L << 30, Build = "26100", Release = "24H2" };
    }
}
}
