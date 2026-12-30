// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static partial class GameMenu {
    static readonly Dictionary<string,string> OnFootUses = UsesOf("A=jump B=crouch X=reload Y=interact LB=weapon RB=cover LT=aim RT=shoot LS=run RS=behind_zoom Move=move Look=look DpadUp=phone DpadDown=minimap"),
        WheelUses = UsesOf("A=handbrake B=headlights X=melee Y=leave LB=weapon RB=shoot LT=brake RT=accelerate LS=horn RS=behind MoveUp=lean MoveDown=lean MoveLeft=steer MoveRight=steer Look=look DpadUp=phone DpadDown=minimap"),
        AirUses = UsesOf("B=yaw_right X=yaw_left Y=leave LB=weapon RB=shoot LT=throttle_down RT=throttle_up LS=gear RS=behind MoveUp=pitch MoveDown=pitch MoveLeft=bank MoveRight=bank Look=look DpadUp=phone DpadDown=minimap"),
        PassengerUses = UsesOf("LB=weapon RS=behind Look=look DpadUp=phone DpadDown=minimap"),
        MenuUses = UsesOf("A=confirm B=back LB=tab_previous RB=tab_next Move=select Dpad=select");

    static Dictionary<string,string> UsesOf(string listed) {
        return (listed + " View=map Menu=pause").Split(' ').Select(one => one.Split('=')).ToDictionary(one => one[0],one => one[1],StringComparer.Ordinal);
    }
    internal static string KeyUse(int context,string action) {
        var uses = new[]{OnFootUses,WheelUses,WheelUses,AirUses,PassengerUses,MenuUses}[context];
        string use;
        if (uses.TryGetValue(action,out use)) return "bind.use." + use;
        string kind = new[]{"Move","Look","Dpad"}.FirstOrDefault(k => action.StartsWith(k,StringComparison.Ordinal));
        return "bind.use." + (kind != null && uses.TryGetValue(kind,out use) ? use : "other");
    }
}
}
