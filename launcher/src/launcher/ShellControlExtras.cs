// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[] FootExtras = {"Sprint","Walk","SteadyAim","SensitivityDown","SensitivityUp","FreeCursor","FirstPerson"};
    internal static readonly string[] SteerExtras = {"MouseSteer"};
    internal static readonly string[] SprintModes = {"tap","holda","click","hold"};
    internal static readonly double[] WalkScales = {0.2,0.3,0.4,0.5,0.6,0.7,0.8};
    internal static readonly double[] SteerSpeeds = {10,20,30,40,50,60,70,80,90,100};
    const int ExtraBind = 3000;

    internal static string[] ExtrasOf(int context,bool contexts) {
        if (!contexts) return FootExtras.Concat(SteerExtras).ToArray();
        if (context == 0) return FootExtras;
        if (context >= 1 && context <= 3) return SteerExtras;
        return new string[0];
    }
    internal static int[] ReadExtraKeys(string overlay,int context,string name) {
        var pair = new[]{0,0};
        string said = GameMenu.SectionField(overlay,GameMenu.ContextSection(context),name);
        if (said == null) return pair;
        var words = said.Split(',');
        for (int n = 0; n < Math.Min(2,words.Length); n++) {
            int vk = GameMenu.ParseKey(words[n]);
            if (vk != 0 && !pair.Contains(vk)) pair[n] = vk;
        }
        return pair;
    }
    internal static string ExtraKeysValue(int[] pair) {
        return "\"" + String.Join(", ",pair.Select(k => k == 0 ? "" : GameMenu.KeyName(k) ?? ("0x" + k.ToString("X2")))) + "\"";
    }
    internal static string WithExtraKey(string overlay,int context,string name,int slot,int vk,int[][] padKeys,out int[][] padAfter) {
        padAfter = padKeys.Select(p => p.ToArray()).ToArray();
        var mine = ReadExtraKeys(overlay,context,name);
        int old = mine[slot];
        string text = overlay;
        for (int a = 0; a < padAfter.Length; a++)
            for (int s = 0; s < 2; s++)
                if (padAfter[a][s] == vk) padAfter[a][s] = old;
        foreach (string other in ExtrasOf(context,GameMenu.ContextsOn).Where(x => x != name)) {
            var theirs = ReadExtraKeys(text,context,other);
            bool moved = false;
            for (int s = 0; s < 2; s++) if (theirs[s] == vk) { theirs[s] = old; moved = true; }
            if (moved) text = GameMenu.WithSectionField(text,GameMenu.ContextSection(context),other,ExtraKeysValue(theirs));
        }
        if (mine[1 - slot] == vk) mine[1 - slot] = 0;
        mine[slot] = vk;
        return GameMenu.WithSectionField(text,GameMenu.ContextSection(context),name,ExtraKeysValue(mine));
    }

    void ExtraKeyRows(Panel adv,string fixedReason) {
        var names = ExtrasOf(KeyContextNow,GameMenu.ContextsOn);
        if (names.Length == 0) return;
        string text = OverlayText();
        Kicker(adv,M("menu.group.extra_keys"));
        for (int e = 0; e < names.Length; e++) {
            int index = e;
            string name = names[e];
            var keys = ReadExtraKeys(text,KeyContextNow,name);
            var slots = new StackPanel { Orientation = Orientation.Horizontal };
            for (int s = 0; s < 2; s++) {
                int slot = s;
                bool waiting = bindAction == ExtraBind + index && bindSlot == s;
                var b = Btn(waiting ? T("pressKey") : GameMenu.KeyLabel(keys[s]),delegate { bindAction = ExtraBind + index; bindSlot = slot; RefreshSection(); },waiting ? "Primary" : "Button");
                b.MinWidth = 112; b.Margin = new Thickness(8,0,0,0); b.IsEnabled = fixedReason == null;
                AutomationProperties.SetName(b,M("bind." + name) + ", " + (s + 1) + ", " + GameMenu.KeyLabel(keys[s]));
                slots.Children.Add(b);
            }
            TextBlock note = null;
            if (bindAction == ExtraBind + index) { note = Text(bindNote ?? T("bindKeyHint"),13,bindNote != null ? P("Danger") : P("Muted")); note.Margin = new Thickness(0,6,0,0); }
            Opt(adv,M("bind." + name),"live",M("bind." + name + ".help"),slots,note);
            if (name == "Sprint") SprintModeRow(adv,text);
            if (name == "Walk") WalkScaleRow(adv,text);
        }
        if (KeyContextNow == 0 || !GameMenu.ContextsOn) AimModeRow(adv,text);
        if (GameMenu.ContextsOn && KeyContextNow >= 1 && KeyContextNow <= 3) SteeringRows(adv,text,KeyContextNow);
    }
    bool ExtraBinding { get { return bindAction >= ExtraBind && bindAction < ExtraBind + 16; } }
    void ExtraKeyPressed(int vk) {
        var names = ExtrasOf(KeyContextNow,GameMenu.ContextsOn);
        int index = bindAction - ExtraBind;
        if (index < 0 || index >= names.Length) { bindAction = -1; RefreshSection(); return; }
        string name = names[index];
        if (vk == 0) {
            var cleared = ReadExtraKeys(OverlayText(),KeyContextNow,name);
            cleared[bindSlot] = 0;
            SetOverlayField(GameMenu.ContextSection(KeyContextNow),name,ExtraKeysValue(cleared));
        } else {
            var pad = ContextKeys();
            int[][] padAfter;
            int context = KeyContextNow, slot = bindSlot;
            string after = WithExtraKey(OverlayText(),context,name,slot,vk,pad,out padAfter);
            bool padMoved = Enumerable.Range(0,pad.Length).Any(a => pad[a][0] != padAfter[a][0] || pad[a][1] != padAfter[a][1]);
            if (demo) demoMouse = after;
            else {
                try { OverlayKey.Change(SettingsHome,b => { int[][] unused; return WithExtraKey(b,context,name,slot,vk,pad,out unused); }); }
                finally { KeyWritten(); }
            }
            if (padMoved) SaveContextKeys(padAfter);
        }
        bindAction = -1; bindNote = null;
        RefreshSection();
    }
    void SprintModeRow(Panel adv,string text) {
        string mode = (GameMenu.SectionField(text,"on_foot","sprint_mode") ?? "tap").Trim().Trim('"').ToLowerInvariant();
        if (mode == "tapa") mode = "tap";
        if (mode == "holdls") mode = "hold";
        Opt(adv,M("menu.sprint"),"live",M("menu.sprint.help"),Segmented(M("menu.sprint"),SprintModes.Select(m => M("menu.sprint." + m)).ToArray(),
            Math.Max(0,Array.IndexOf(SprintModes,mode)),i => SetOverlayField("on_foot","sprint_mode","\"" + SprintModes[i] + "\"")));
    }
    void WalkScaleRow(Panel adv,string text) {
        string env = Environment.GetEnvironmentVariable("COROQ_WALK_SCALE");
        string forced = String.IsNullOrWhiteSpace(env) ? null : GameMenu.Format(M("menu.status.forced"),"COROQ_WALK_SCALE");
        int at = Nearest(WalkScales,Number(GameMenu.SectionField(text,"on_foot","walk_scale"),0.4));
        Opt(adv,M("menu.walk_speed"),"live",M("menu.walk_speed.help"),Choices(M("menu.walk_speed"),
            WalkScales.Select(v => (v * 100).ToString("0",CultureInfo.InvariantCulture) + " %").ToArray(),at,
            i => SetOverlayField("on_foot","walk_scale",WalkScales[i].ToString("0.##",CultureInfo.InvariantCulture)),forced == null),LockNote(forced));
    }
    void AimModeRow(Panel adv,string text) {
        bool toggle = String.Equals((GameMenu.SectionField(text,"on_foot","aim") ?? "hold").Trim().Trim('"'),"toggle",StringComparison.OrdinalIgnoreCase);
        Opt(adv,M("menu.aim"),"live",M("menu.aim.help"),Segmented(M("menu.aim"),new[]{M("menu.aim.hold"),M("menu.aim.toggle")},toggle ? 1 : 0,
            i => SetOverlayField("on_foot","aim",i == 1 ? "\"toggle\"" : "\"hold\"")));
    }
    void SteeringRows(Panel adv,string text,int context) {
        string kind = context == 1 ? "vehicle" : context == 2 ? "boat" : "aircraft";
        string label = M(context == 3 ? "menu.steer.fly" : "menu.steer");
        bool always = String.Equals((GameMenu.SectionField(text,"steering",kind) ?? "key").Trim().Trim('"'),"always",StringComparison.OrdinalIgnoreCase);
        Opt(adv,label,"live",M("menu.steer.help"),Segmented(label,new[]{M("menu.steer.key"),M("menu.steer.always")},always ? 1 : 0,
            i => SetOverlayField("steering",kind,i == 1 ? "\"always\"" : "\"key\"")));
        double speed = Number(GameMenu.SectionField(text,"steering",kind + "_speed"),0.5) * 100;
        Opt(adv,M("menu.steer.speed"),"live",M("menu.steer.speed.help"),Choices(M("menu.steer.speed"),
            SteerSpeeds.Select(v => v.ToString("0",CultureInfo.InvariantCulture) + " %").ToArray(),Nearest(SteerSpeeds,speed),
            i => SetOverlayField("steering",kind + "_speed",(SteerSpeeds[i] / 100).ToString("0.##",CultureInfo.InvariantCulture)),true));
        if (context == 1) {
            bool lean = GameMenu.Truthy(GameMenu.SectionField(text,"steering","bike_lean"),true);
            Opt(adv,M("menu.steer.lean"),"live",M("menu.steer.lean.help"),Switch(M("menu.steer.lean"),lean,true,
                v => SetOverlayField("steering","bike_lean",v ? "true" : "false")));
        }
        if (context == 1 || context == 2) KeySteerRow(adv,text);
        if (context == 3) {
            bool yaw = GameMenu.Truthy(GameMenu.SectionField(text,"steering","aircraft_yaw"),false);
            Opt(adv,M("menu.steer.axis"),"live",M("menu.steer.axis.help"),Segmented(M("menu.steer.axis"),new[]{M("menu.steer.roll"),M("menu.steer.yaw")},yaw ? 1 : 0,
                i => SetOverlayField("steering","aircraft_yaw",i == 1 ? "true" : "false")));
            bool invert = GameMenu.Truthy(GameMenu.SectionField(text,"steering","aircraft_invert"),false);
            Opt(adv,M("menu.steer.invert"),"live",M("menu.steer.invert.help"),Switch(M("menu.steer.invert"),invert,true,
                v => SetOverlayField("steering","aircraft_invert",v ? "true" : "false")));
        }
        foreach (string vehicle in CameraKinds[context - 1]) CameraRow(adv,text,vehicle);
    }
    internal static readonly string[] CameraModes = {"auto","free","console"};
    internal static readonly string[][] CameraKinds = { new[]{"car","bike"}, new[]{"boat"}, new[]{"plane","helicopter"} };
    internal const int KeyRamp = 120;
    internal static int CameraAt(string text,string vehicle) {
        string word = GameMenu.SectionField(text,"mouse",vehicle + "_camera") ?? GameMenu.SectionField(text,"mouse","vehicle_camera") ?? "auto";
        int at = Array.IndexOf(CameraModes,word.Trim().Trim('"').ToLowerInvariant());
        return at < 0 ? 0 : at;
    }
    internal static bool KeysGradual(string text) {
        string word = (GameMenu.SectionField(text,"steering","key_ramp") ?? "").Trim().Trim('"').ToLowerInvariant();
        return !(word == "0" || word == "false" || word == "off" || word == "no");
    }
    void CameraRow(Panel adv,string text,string vehicle) {
        string label = M("menu.steer.camera." + vehicle);
        Opt(adv,label,"live",M("menu.steer.camera.help"),Choices(label,CameraModes.Select(m => M("menu.mouse.vehicle_camera." + m)).ToArray(),CameraAt(text,vehicle),
            i => SetMouseField(vehicle + "_camera","\"" + CameraModes[i] + "\""),true));
    }
    void KeySteerRow(Panel adv,string text) {
        Opt(adv,M("menu.steer.keys"),"live",M("menu.steer.keys.help"),Segmented(M("menu.steer.keys"),new[]{M("menu.steer.keys.instant"),M("menu.steer.keys.gradual")},KeysGradual(text) ? 1 : 0,
            i => SetOverlayField("steering","key_ramp",i == 1 ? KeyRamp.ToString(CultureInfo.InvariantCulture) : "0")));
    }
}
}
