// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;

namespace Coroq {
internal sealed class PageFileRoom {
    const long LeftFree = 1L << 30;
    internal string Drive;
    internal long Size, Most, Free, Volume;
    internal bool Alone;

    long Wanted { get { return Math.Max(0,Most - Size); } }
    internal long Growth { get { return Math.Max(0,Math.Min(Wanted,Free - LeftFree)); } }
    internal long Held { get { return Wanted - Growth; } }
    internal bool SizedByWindows(long ram) { return Volume > 0 && Most >= Math.Min(Math.Max(3 * ram,4L << 30),Volume / 8) / 10 * 9; }

    [DllImport("ntdll.dll",ExactSpelling=true)]
    static extern int NtQuerySystemInformation(int kind,IntPtr records,int size,out int used);

    internal static List<PageFileRoom> Now() {
        const int pageFiles = 144;
        var records = new byte[4096];
        var held = GCHandle.Alloc(records,GCHandleType.Pinned);
        try {
            int used;
            long at = held.AddrOfPinnedObject().ToInt64();
            var files = NtQuerySystemInformation(pageFiles,held.AddrOfPinnedObject(),records.Length,out used) < 0 ? null
                : Read(records,used,at,FormerFolders.Free,Total);
            if (files != null) { bool alone = NoOther(files); foreach (var f in files) f.Alone = alone; }
            return files;
        } finally { held.Free(); }
    }

    static bool Unreadable(Exception e) { return e is IOException || e is UnauthorizedAccessException || e is ArgumentException; }
    static long Total(string root) {
        try { return new DriveInfo(root).TotalSize; }
        catch (Exception e) { if (!Unreadable(e)) throw; return 0; }
    }
    static bool NoOther(List<PageFileRoom> files) {
        try { return !DriveInfo.GetDrives().Any(d => d.DriveType == DriveType.Fixed && files.All(f => !d.Name.StartsWith(f.Drive,StringComparison.OrdinalIgnoreCase))); }
        catch (Exception e) { if (!Unreadable(e)) throw; return true; }
    }

    internal static List<PageFileRoom> Read(byte[] records,int used,long at,Func<string,long> free,Func<string,long> total) {
        const int entry = 40;
        const string start = @"\??\";
        var files = new List<PageFileRoom>();
        for (int from = 0;;) {
            if (from < 0 || used > records.Length || used - from < entry) return null;
            long name = BitConverter.ToInt64(records,from + 24) - at;
            int letters = BitConverter.ToUInt16(records,from + 16);
            if (name < 0 || name + letters > used) return null;
            string path = Encoding.Unicode.GetString(records,(int)name,letters);
            if (!path.StartsWith(start,StringComparison.Ordinal) || path.Length < start.Length + 3 || path[start.Length + 1] != ':') return null;
            string drive = path.Substring(start.Length,2).ToUpperInvariant();
            long left = free(drive + "\\");
            if (left < 0) return null;
            files.Add(new PageFileRoom { Drive = drive, Size = Pages(records,from + 4), Most = Pages(records,from + 36), Free = left, Volume = total(drive + "\\") });
            int next = BitConverter.ToInt32(records,from);
            if (next == 0) return files;
            from = next < entry ? -1 : from + next;
        }
    }
    static long Pages(byte[] records,int at) { return (long)BitConverter.ToUInt32(records,at) << 12; }
}
}
