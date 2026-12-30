// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;

namespace Coroq {
internal sealed class Display {
    internal string Device, Name, Id = "";
    internal int Width, Height, Refresh, Dpi;
    internal int NativeWidth, NativeHeight;
    internal bool Primary, BuiltIn;
    internal List<KeyValuePair<int,int>> Sizes = new List<KeyValuePair<int,int>>();
    internal double Ratio { get { return Height > 0 ? (double)Width / Height : 0; } }
    internal bool Wide { get { return Ratio > 1.85; } }
    internal string Aspect {
        get {
            double r = Ratio;
            if (r > 3.2) return "32:9";
            if (r > 2.2) return "21:9";
            if (r > 1.7) return "16:9";
            if (r > 1.55) return "16:10";
            return Width + ":" + Height;
        }
    }
}

internal static class Displays {
    [StructLayout(LayoutKind.Sequential,CharSet = CharSet.Unicode)]
    struct DisplayDevice {
        public int Size;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 32)] public string DeviceName;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 128)] public string DeviceString;
        public int StateFlags;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 128)] public string DeviceID;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 128)] public string DeviceKey;
    }
    [StructLayout(LayoutKind.Sequential,CharSet = CharSet.Unicode)]
    struct DevMode {
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 32)] public string DeviceName;
        public short SpecVersion, DriverVersion, Size, DriverExtra;
        public int Fields, PositionX, PositionY, DisplayOrientation, DisplayFixedOutput;
        public short Color, Duplex, YResolution, TTOption, Collate;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 32)] public string FormName;
        public short LogPixels;
        public int BitsPerPel, PelsWidth, PelsHeight, DisplayFlags, DisplayFrequency;
        public int IcmMethod, IcmIntent, MediaType, DitherType, Reserved1, Reserved2, PanningWidth, PanningHeight;
    }
    [StructLayout(LayoutKind.Sequential)] struct Point { public int X, Y; }
    [DllImport("user32.dll",CharSet = CharSet.Unicode)] static extern bool EnumDisplayDevices(string device,uint index,ref DisplayDevice info,uint flags);
    [DllImport("user32.dll",CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettings(string device,int mode,ref DevMode info);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromPoint(Point point,uint flags);
    [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr monitor,int type,out uint x,out uint y);
    const int AttachedToDesktop = 1, PrimaryDevice = 4, CurrentSettings = -1, Active = 1;
    const uint InterfaceName = 1;

    internal static bool Identity { get { return Product.Enabled("COROQ_SCREEN_IDENTITY"); } }
    internal static string Model(string id) {
        var parts = (id ?? "").Split('#');
        return parts.Length > 1 && parts[1].Length > 0 ? parts[1] : null;
    }
    static bool Same(string a,string b) { return String.Equals(a,b,StringComparison.OrdinalIgnoreCase); }
    internal static Display Chosen(IList<Display> screens,string number,string id) {
        if (number == null) return null;
        number = number.Trim(); id = (id ?? "").Trim();
        Func<Display,bool> named = s => Same(s.Device,number);
        string model = Identity ? Model(id) : null;
        if (model == null) return screens.FirstOrDefault(named);
        return screens.FirstOrDefault(s => Same(s.Id,id))
            ?? screens.Where(s => Same(Model(s.Id),model)).OrderBy(s => !named(s)).ThenBy(s => s.Primary)
                .ThenBy(s => s.Device.Length).ThenBy(s => s.Device,StringComparer.OrdinalIgnoreCase).FirstOrDefault()
            ?? screens.FirstOrDefault(s => String.IsNullOrEmpty(s.Id) && named(s));
    }
    static string IdOf(string device) {
        string first = "";
        for (uint i = 0; i < 16; i++) {
            var monitor = new DisplayDevice { Size = Marshal.SizeOf(typeof(DisplayDevice)) };
            if (!EnumDisplayDevices(device,i,ref monitor,InterfaceName)) break;
            if ((monitor.StateFlags & Active) != 0) return monitor.DeviceID ?? "";
            if (first.Length == 0) first = monitor.DeviceID ?? "";
        }
        return first;
    }

    internal static int DpiAt(int left,int top,uint fallback) {
        try {
            uint x, y;
            var handle = MonitorFromPoint(new Point { X = left, Y = top },fallback);
            if (handle != IntPtr.Zero && GetDpiForMonitor(handle,0,out x,out y) == 0 && x > 0) return (int)x;
        } catch (DllNotFoundException) {} catch (EntryPointNotFoundException) {}
        return 0;
    }

    internal static List<Display> Read() {
        var list = new List<Display>();
        try {
            var links = DisplayColor.Links();
            for (uint i = 0; i < 16; i++) {
                var adapter = new DisplayDevice { Size = Marshal.SizeOf(typeof(DisplayDevice)) };
                if (!EnumDisplayDevices(null,i,ref adapter,0)) break;
                if ((adapter.StateFlags & AttachedToDesktop) == 0) continue;
                var mode = new DevMode { Size = (short)Marshal.SizeOf(typeof(DevMode)) };
                if (!EnumDisplaySettings(adapter.DeviceName,CurrentSettings,ref mode)) continue;
                var monitor = new DisplayDevice { Size = Marshal.SizeOf(typeof(DisplayDevice)) };
                string name = EnumDisplayDevices(adapter.DeviceName,0,ref monitor,0) && !String.IsNullOrWhiteSpace(monitor.DeviceString) ? monitor.DeviceString.Trim() : adapter.DeviceString;
                var link = links.FirstOrDefault(k => Same(k.Device,adapter.DeviceName));
                var d = new Display { Device = adapter.DeviceName, Id = IdOf(adapter.DeviceName), Name = link != null && link.Name != null ? link.Name : name, Width = mode.PelsWidth, Height = mode.PelsHeight,
                    Refresh = mode.DisplayFrequency, Primary = (adapter.StateFlags & PrimaryDevice) != 0, BuiltIn = link != null && link.Name == null && link.BuiltIn, Dpi = 96 };
                int dpi = DpiAt(mode.PositionX + mode.PelsWidth / 2,mode.PositionY + mode.PelsHeight / 2,2);
                if (dpi > 0) d.Dpi = dpi;
                var seen = new HashSet<long>();
                for (int m = 0; m < 1024; m++) {
                    var each = new DevMode { Size = (short)Marshal.SizeOf(typeof(DevMode)) };
                    if (!EnumDisplaySettings(adapter.DeviceName,m,ref each)) break;
                    if (each.PelsWidth < 1280 || each.PelsHeight < 720) continue;
                    if (seen.Add(((long)each.PelsWidth << 32) | (uint)each.PelsHeight)) d.Sizes.Add(new KeyValuePair<int,int>(each.PelsWidth,each.PelsHeight));
                }
                d.Sizes = d.Sizes.OrderByDescending(s => (long)s.Key * s.Value).ToList();
                var native = DisplayColor.PreferredSize(d.Device);
                if (native != null) { d.NativeWidth = native[0]; d.NativeHeight = native[1]; }
                list.Add(d);
            }
        } catch (Exception e) { if (!(e is DllNotFoundException || e is EntryPointNotFoundException)) throw; }
        return list.OrderByDescending(d => d.Primary).ToList();
    }
    internal static List<Display> Sample() {
        var wide = new Display { Device = @"\\.\DISPLAY1", Id = @"\\?\DISPLAY#SAM7199#5&1a2b3c4d&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}", Name = "Ultrawide 34\"", Width = 3440, Height = 1440, Refresh = 144, Dpi = 96, Primary = true,
            NativeWidth = 3440, NativeHeight = 1440 };
        foreach (var s in new[]{new[]{3440,1440},new[]{2560,1080},new[]{1920,1080}}) wide.Sizes.Add(new KeyValuePair<int,int>(s[0],s[1]));
        var side = new Display { Device = @"\\.\DISPLAY2", Id = @"\\?\DISPLAY#DEL41D9#5&1a2b3c4d&0&UID4354#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}", Name = "27\" QHD", Width = 2560, Height = 1440, Refresh = 165, Dpi = 120, Primary = false,
            NativeWidth = 2560, NativeHeight = 1440 };
        foreach (var s in new[]{new[]{2560,1440},new[]{1920,1080}}) side.Sizes.Add(new KeyValuePair<int,int>(s[0],s[1]));
        return new List<Display>{wide,side};
    }
}

internal static class DisplayColor {
    [StructLayout(LayoutKind.Sequential)] struct Luid { public uint Low; public int High; }
    [StructLayout(LayoutKind.Sequential)] struct Rational { public uint Numerator, Denominator; }
    [StructLayout(LayoutKind.Sequential)] struct SourceInfo { public Luid Adapter; public uint Id, ModeIndex, Status; }
    [StructLayout(LayoutKind.Sequential)] struct TargetInfo { public Luid Adapter; public uint Id, ModeIndex, Technology, Rotation, Scaling; public Rational Refresh; public uint ScanLines; public int Available; public uint Status; }
    [StructLayout(LayoutKind.Sequential)] struct PathInfo { public SourceInfo Source; public TargetInfo Target; public uint Flags; }
    [StructLayout(LayoutKind.Sequential)] struct ModeInfo { public uint Type, Id; public Luid Adapter; public long A, B, C, D, E, F; }
    [StructLayout(LayoutKind.Sequential)] struct Header { public uint Type, Size; public Luid Adapter; public uint Id; }
    [StructLayout(LayoutKind.Sequential,CharSet = CharSet.Unicode)] struct SourceName { public Header Header; [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 32)] public string Gdi; }
    [StructLayout(LayoutKind.Sequential)] struct PreferredMode {
        public Header Header; public uint Width, Height;
        public ulong PixelRate; public uint HNum, HDen, VNum, VDen, ActiveX, ActiveY, TotalX, TotalY, Standard, ScanLines;
    }
    [StructLayout(LayoutKind.Sequential,CharSet = CharSet.Unicode)] struct TargetName {
        public Header Header; public uint Flags, Technology; public ushort Maker, Product; public uint Connector;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 64)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 128)] public string Path;
    }
    const uint OnlyActive = 2, GetSourceName = 1, GetTargetName = 2, GetPreferredMode = 3;
    [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint flags,out uint paths,out uint modes);
    [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint flags,ref uint paths,[Out] PathInfo[] pathArray,ref uint modes,[Out] ModeInfo[] modeArray,IntPtr topology);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref SourceName info);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref TargetName info);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref PreferredMode info);

    const uint Lvds = 6, EmbeddedDisplayPort = 11, EmbeddedUdi = 13, Internal = 0x80000000;
    internal sealed class Link {
        internal string Device, Name; internal uint Technology; internal double Hz, PreferredHz; internal long Adapter; internal bool Drawn;
        internal bool BuiltIn { get { return Technology == Internal || Technology == EmbeddedDisplayPort || Technology == Lvds || Technology == EmbeddedUdi; } }
    }
    internal static List<Link> Links() {
        var links = new List<Link>();
        try {
            uint np, nm;
            if (GetDisplayConfigBufferSizes(OnlyActive,out np,out nm) != 0 || np == 0) return links;
            var paths = new PathInfo[np]; var modes = new ModeInfo[nm];
            if (QueryDisplayConfig(OnlyActive,ref np,paths,ref nm,modes,IntPtr.Zero) != 0) return links;
            for (int i = 0; i < np; i++) {
                var name = new SourceName { Header = new Header { Type = GetSourceName, Size = (uint)Marshal.SizeOf(typeof(SourceName)), Adapter = paths[i].Source.Adapter, Id = paths[i].Source.Id } };
                if (DisplayConfigGetDeviceInfo(ref name) != 0) continue;
                var target = paths[i].Target;
                var link = new Link { Device = name.Gdi, Technology = target.Technology, Adapter = ((long)paths[i].Source.Adapter.High << 32) | paths[i].Source.Adapter.Low,
                    Hz = target.Refresh.Denominator == 0 ? 0 : (double)target.Refresh.Numerator / target.Refresh.Denominator };
                var mode = new PreferredMode { Header = new Header { Type = GetPreferredMode, Size = (uint)Marshal.SizeOf(typeof(PreferredMode)), Adapter = target.Adapter, Id = target.Id } };
                if (DisplayConfigGetDeviceInfo(ref mode) == 0 && mode.VDen != 0) link.PreferredHz = (double)mode.VNum / mode.VDen;
                var named = new TargetName { Header = new Header { Type = GetTargetName, Size = (uint)Marshal.SizeOf(typeof(TargetName)), Adapter = target.Adapter, Id = target.Id } };
                if (DisplayConfigGetDeviceInfo(ref named) == 0 && !String.IsNullOrWhiteSpace(named.Name)) link.Name = named.Name.Trim();
                links.Add(link);
            }
        } catch (Exception e) {
            if (!(e is EntryPointNotFoundException || e is DllNotFoundException || e is MarshalDirectiveException)) throw;
        }
        return links;
    }

    internal static int[] PreferredSize(string device) {
        if (String.IsNullOrEmpty(device)) return null;
        try {
            uint np, nm;
            if (GetDisplayConfigBufferSizes(OnlyActive,out np,out nm) != 0 || np == 0) return null;
            var paths = new PathInfo[np]; var modes = new ModeInfo[nm];
            if (QueryDisplayConfig(OnlyActive,ref np,paths,ref nm,modes,IntPtr.Zero) != 0) return null;
            for (int i = 0; i < np; i++) {
                var name = new SourceName { Header = new Header { Type = GetSourceName, Size = (uint)Marshal.SizeOf(typeof(SourceName)), Adapter = paths[i].Source.Adapter, Id = paths[i].Source.Id } };
                if (DisplayConfigGetDeviceInfo(ref name) != 0 || !String.Equals(name.Gdi,device,StringComparison.OrdinalIgnoreCase)) continue;
                var mode = new PreferredMode { Header = new Header { Type = GetPreferredMode, Size = (uint)Marshal.SizeOf(typeof(PreferredMode)), Adapter = paths[i].Target.Adapter, Id = paths[i].Target.Id } };
                if (DisplayConfigGetDeviceInfo(ref mode) != 0 || mode.Width == 0 || mode.Height == 0 || mode.Width > 16384 || mode.Height > 16384) return null;
                return new[]{ (int)mode.Width, (int)mode.Height };
            }
            return null;
        } catch (Exception e) {
            if (e is EntryPointNotFoundException || e is DllNotFoundException || e is MarshalDirectiveException) return null;
            throw;
        }
    }
}
}
