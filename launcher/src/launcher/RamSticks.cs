// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace Coroq {
internal enum RamLayout { Unknown, OneStick, OneChannel, Apart }
internal sealed class RamStick { internal string Slot = "", Bank = ""; internal long Bytes; internal int Form, Kind; }

internal static class RamSticks {
    internal const int Dimm = 0x09, SoDimm = 0x0D, Ddr3 = 0x18, Ddr4 = 0x1A, Ddr5 = 0x22;
    const int Device = 17, End = 127, Shortest = 0x15, WithExtendedSize = 0x20;

    static int Word(byte[] t,int at) { return t[at] | t[at + 1] << 8; }
    internal static List<RamStick> Read(byte[] table) {
        var sticks = new List<RamStick>();
        int at = 0;
        while (table != null && at + 4 <= table.Length) {
            int kind = table[at], length = table[at + 1], texts = at + length, next = texts;
            if (kind == End) return sticks;
            if (length < 4) return null;
            while (next + 1 < table.Length && (table[next] != 0 || table[next + 1] != 0)) next++;
            if (next + 1 >= table.Length) return null;
            if (kind == Device) {
                if (length < Shortest) return null;
                int size = Word(table,at + 0x0C);
                if (size == 0xFFFF || size == 0x7FFF && length < WithExtendedSize) return null;
                if (size != 0) sticks.Add(new RamStick { Bytes = Bytes(table,at,size), Form = table[at + 0x0E], Kind = table[at + 0x12],
                    Slot = Said(table,texts,next,table[at + 0x10]), Bank = Said(table,texts,next,table[at + 0x11]) });
            }
            at = next + 2;
        }
        return table != null && at == table.Length ? sticks : null;
    }
    static long Bytes(byte[] table,int at,int size) {
        if (size == 0x7FFF) return (BitConverter.ToUInt32(table,at + 0x1C) & 0x7FFFFFFFL) << 20;
        return (size & 0x8000) != 0 ? (size & 0x7FFFL) << 10 : (long)size << 20;
    }
    static string Said(byte[] table,int from,int to,int number) {
        var texts = Encoding.ASCII.GetString(table,from,to - from).Split('\0');
        return number > 0 && number <= texts.Length ? texts[number - 1].Trim().ToUpperInvariant() : "";
    }

    static readonly Regex Numbered = new Regex(@"(DIMM[ _-]*[A-H]?[ _-]*)[0-9]+\b",RegexOptions.CultureInvariant);
    static readonly Regex Named = new Regex(@"(?<![A-Z])(CHANNEL|CH)[ _-]*[A-H0-9](?![A-Z])|DIMM[ _-]*[A-H][ _-]*#",RegexOptions.CultureInvariant);
    static readonly Regex Pair = new Regex(@"\bBANK[ _-]*([0-9]{1,3})\b",RegexOptions.CultureInvariant);
    static string Channel(RamStick stick) {
        string bank = Pair.Replace(stick.Bank,m => "BANKS " + Int32.Parse(m.Groups[1].Value) / 2);
        string name = Numbered.Replace(stick.Slot + "|" + bank,"$1#");
        return Named.IsMatch(name) ? name : null;
    }
    internal static RamLayout Of(IList<RamStick> sticks,long seen) {
        if (sticks == null || sticks.Count == 0 || seen <= 0 || sticks.Sum(s => s.Bytes) < seen) return RamLayout.Unknown;
        if (sticks.Any(s => s.Form != Dimm && s.Form != SoDimm || s.Kind != Ddr3 && s.Kind != Ddr4 && s.Kind != Ddr5)) return RamLayout.Unknown;
        if (sticks.Count == 1) return RamLayout.OneStick;
        var channels = sticks.Select(Channel).ToList();
        if (channels.Contains(null) || sticks.Select(s => s.Slot + "|" + s.Bank).Distinct().Count() != sticks.Count) return RamLayout.Unknown;
        if (channels.Distinct().Count() > 1) return RamLayout.Apart;
        return sticks.All(s => s.Form == Dimm) ? RamLayout.OneChannel : RamLayout.Unknown;
    }
}
}
