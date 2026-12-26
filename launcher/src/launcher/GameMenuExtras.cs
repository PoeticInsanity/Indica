// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;

namespace Coroq {
internal static partial class GameMenu {
    internal const int Aircraft = 3;
    internal static readonly string[] YawExtras = {"YawLeft","YawRight"};
    internal static readonly string[] FlightExtras = YawExtras.Concat(new[]{"RollLeft","RollRight","AircraftFire","MouseSteer"}).ToArray();
    static readonly string[] YawButtons = {"X","B"};
    static readonly int[] YawPlaces = {0x11E,0x120};
    internal static readonly string[] YawComment = {
        "# YawLeft and YawRight turn the aircraft without pressing X or B. Where X or B is listed and its yaw",
        "# is not, the aircraft turns with that button's keys." };

    internal static int[] ReadExtraKeys(string text,int context,string name) {
        return RawExtraKeys(text,context,name,context == 0 && IndicaBaseline(text));
    }
    internal static int[] RawExtraKeys(string text,int context,string name,bool indica) {
        var pair = new[]{0,0};
        string section = ContextSection(context), said = SectionField(text,section,name);
        if (said == null) {
            int side = context == Aircraft ? Array.IndexOf(YawExtras,name) : -1;
            if (side >= 0 && SectionField(text,section,YawButtons[side]) == null) pair[0] = Place(YawPlaces[side]);
            else if (indica && context == 0 && String.Equals(name,"Walk",StringComparison.Ordinal)) pair[0] = ParseKey(IndicaWalkKey);
            return pair;
        }
        var words = said.Split(',');
        for (int n = 0; n < Math.Min(2,words.Length); n++) {
            int vk = ParseKey(words[n]);
            if (vk != 0 && !pair.Contains(vk)) pair[n] = vk;
        }
        return pair;
    }
    internal static string ExtraKeysValue(int[] pair) {
        return "\"" + String.Join(", ",pair.Select(k => k == 0 ? "" : KeyName(k) ?? ("0x" + k.ToString("X2")))) + "\"";
    }

    internal static int[][] YawKeys(string text) { return YawExtras.Select(name => ReadExtraKeys(text,Aircraft,name)).ToArray(); }
    internal static int[][] YawDefaults() { return YawKeys(null); }
    static bool YawLine(string clean) { return YawExtras.Contains(clean.Substring(0,clean.IndexOf('=')).Trim(),StringComparer.OrdinalIgnoreCase); }
    static string YawText(int[][] yaw) {
        var nl = ((char)10).ToString();
        return String.Concat(YawComment.Concat(YawExtras.Select((name,side) => name + " = " + ExtraKeysValue(yaw[side]))).Select(line => line + nl));
    }
    static void LeaveKeysInUse(int[][] keys,string text) {
        var extras = FlightExtras.Select(name => RawExtraKeys(text,Aircraft,name,false)).ToList();
        foreach (string button in YawButtons) {
            if (SectionField(text,ContextSection(Aircraft),button) != null) continue;
            var mine = keys[Array.IndexOf(Actions,button)];
            for (int s = 0; s < 2; s++)
                if (keys.Where(pair => pair != mine).Concat(extras).Any(pair => pair.Contains(mine[s]))) mine[s] = 0;
        }
    }

    internal static string FlightYawOff {
        get {
            if (!NativeOn) return "COROQ_NATIVE_KBM";
            return ContextsSwitch(Environment.GetEnvironmentVariable("COROQ_FLIGHT_YAW")) ? null : "COROQ_FLIGHT_YAW";
        }
    }
    internal static bool ReadBumperYaw(string text) { return Truthy(SectionField(text,"pad","bumper_yaw"),false); }
}
}
