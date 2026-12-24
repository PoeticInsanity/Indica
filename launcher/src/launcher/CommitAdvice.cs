// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal enum PageFileKind { Unknown, Managed, Chosen }

internal static class CommitAdvice {
    internal const string Switch = "COROQ_PAGEFILE_MARGIN";
    internal const string HeadroomSwitch = "COROQ_PAGEFILE_HEADROOM";
    internal const string DiskSwitch = "COROQ_PAGEFILE_DISK";
    internal const string LargeFile = "pageFileLarge";
    internal const int SessionGiB = 34;
    internal const long SessionBytes = (long)SessionGiB << 30;
    internal const long ManagedLeast = 26L << 30;
    const long MaxPageBytes = 32L << 30;
    const long ExcessBytes = 24L << 30;

    internal static bool HeadroomOnly {
        get { return Product.Enabled(HeadroomSwitch); }
    }

    static bool Valid(long ram,long limit,long available) {
        return ram > 0 && limit > 0 && available >= 0 && available <= limit;
    }

    static long Room(long ram,long limit,long available,long most) {
        return available + (most > Int64.MaxValue - ram ? 0 : Math.Max(0,ram + most - limit));
    }

    internal static long? RoomNow(string[] entries) {
        long ram, limit, available, most;
        if (!HardwareProbe.CommitLimit(out ram,out limit,out available) || !Valid(ram,limit,available)) return null;
        return Kind(entries,out most) == PageFileKind.Chosen ? Room(ram,limit,available,most) : available;
    }

    internal static bool Short(long? available) {
        return available >= 0 && available < SessionBytes;
    }

    internal static string Hint(Locale locale) {
        return HeadroomOnly ? locale.Follow(locale.T("commitCloseApps"),locale.T("commitShortAdvice"))
            : locale.T("crashHint_pagefile");
    }

    internal static bool Chosen(string[] entries) {
        long most;
        return Kind(entries,out most) == PageFileKind.Chosen;
    }

    internal static PageFileKind Kind(string[] entries,out long most) {
        most = 0;
        if (entries == null) return PageFileKind.Unknown;
        long total = 0;
        foreach (string entry in entries) {
            if (String.IsNullOrWhiteSpace(entry)) continue;
            var m = Regex.Match(entry.Trim(),@"^([a-z?]):\\pagefile\.sys(?:\s+([0-9]+)\s+([0-9]+))?$",
                RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
            if (!m.Success) return PageFileKind.Unknown;
            if (m.Groups[1].Value == "?" || !m.Groups[2].Success) return PageFileKind.Managed;
            long min, max;
            if (!Int64.TryParse(m.Groups[2].Value,NumberStyles.None,CultureInfo.InvariantCulture,out min)
                || !Int64.TryParse(m.Groups[3].Value,NumberStyles.None,CultureInfo.InvariantCulture,out max)
                || min > max || max > ((Int64.MaxValue - total) >> 20)) return PageFileKind.Unknown;
            if (min == 0) return max == 0 ? PageFileKind.Managed : PageFileKind.Unknown;
            total += max << 20;
        }
        most = total;
        return PageFileKind.Chosen;
    }

    internal static HardwareCheck Now(Locale locale,long least = ManagedLeast) {
        long ram, limit, available;
        return HardwareProbe.CommitLimit(out ram,out limit,out available) ? Check(ram,limit,available,Requirements.PagingFiles(),locale,PageFileRoom.Now(),least) : null;
    }

    internal static bool Warns(HardwareCheck row) {
        return row != null && row.State == CheckState.Warn;
    }

    static HardwareCheck Managed(HardwareCheck row,long ram,long available,List<PageFileRoom> files,Locale locale,long least) {
        row.Value = locale.T("commitManaged",SessionGiB);
        if (files == null || files.Count == 0 || !Product.Enabled(DiskSwitch)) return row;
        long room = available + files.Sum(f => f.Growth);
        if (room >= least) return row;
        var file = files.OrderByDescending(f => f.Held).First();
        bool full = file.Held >= least - room;
        if (!full && !files.All(f => f.SizedByWindows(ram))) return row;
        row.State = CheckState.Warn;
        row.ByWindows = true;
        row.Value = locale.T("commitRoom",SessionGiB,room >> 30);
        row.Fix = full ? CheckFix.FreeSpace : file.Alone ? CheckFix.None : CheckFix.PagingDrive;
        row.Advice = full ? locale.T("commitDiskFull",file.Drive,(Math.Min(SessionBytes - room,file.Held) + (1L << 30) - 1) >> 30)
            : file.Alone ? locale.T("commitCloseApps")
            : locale.Follow(locale.T("commitOtherDrive",file.Drive),locale.T("commitWhere",locale.T("commitPath")));
        return row;
    }

    internal static HardwareCheck Check(long ram,long limit,long available,string[] entries,Locale locale,List<PageFileRoom> files = null,long least = ManagedLeast) {
        if (!Product.Enabled(Switch)) return null;
        long most;
        var kind = Kind(entries,out most);
        if (kind == PageFileKind.Unknown) return null;
        var row = new HardwareCheck { Key = "commit", Glyph = "\uE964", Label = locale.T("checkCommit"), State = CheckState.Ok };
        if (kind == PageFileKind.Managed) return Managed(row,ram,available,Valid(ram,limit,available) ? files : null,locale,least);
        if (!Valid(ram,limit,available)) return null;
        long room = Room(ram,limit,available,most);
        row.Value = locale.T("commitRoom",SessionGiB,room >> 30);
        if (HeadroomOnly) {
            if (!Short(room)) return row;
        } else {
            if (ram > Int64.MaxValue - MaxPageBytes || limit > Int64.MaxValue - SessionBytes) return null;
            long need = Math.Min(limit - available + SessionBytes,ram + MaxPageBytes);
            if (limit >= need) {
                if (most - Math.Max(0,need - ram) < ExcessBytes) return row;
                row.Key = LargeFile;
                row.Value = locale.T("commitLarge");
            }
        }
        row.State = CheckState.Warn;
        row.Advice = locale.Follow(Hint(locale),locale.T("commitWhere",locale.T("commitPath")));
        return row;
    }
}
}
