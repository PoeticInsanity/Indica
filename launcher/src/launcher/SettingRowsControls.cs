// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] SteerKinds = {"vehicle","boat","aircraft"};

    string KeysHeld {
        get {
            string v = Environment.GetEnvironmentVariable("COROQ_KEY_BINDINGS");
            return v == "0" || String.Equals(v,"off",StringComparison.OrdinalIgnoreCase) ? ForcedBy("COROQ_KEY_BINDINGS") : null;
        }
    }
    void KeyRowMakers(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["keys.layout"] = n => {
            int which = ControlPresets.Selected(OverlayText());
            return PanelKeyed(n,"keys.layout","menu.keys.layout").Locked(KeysHeld).Segments(new[]{M("menu.keys.layout.classic"),M("menu.keys.layout.action")},which,i => {
                bindAction = -1; bindNote = null;
                if (demo) {
                    demoMouse = ControlPresets.Apply(OverlayText(),i);
                    demoKeys = GameMenu.ReadKeys(demoMouse);
                    demoContextKeys = null;
                } else {
                    AutoBackup("keys");
                    try { OverlayKey.Change(SettingsHome,before => ControlPresets.Apply(before,i)); } finally { KeyWritten(); }
                }
                RefreshSection();
            },0).Else(M("menu.keys.layout.custom"));
        };
        all["keys.context"] = n => {
            if (!GameMenu.ContextsOn) return null;
            var row = PanelKeyed(n,"keys.context","menu.keys.context").Locked(KeysHeld).Drops(GameMenu.Contexts.Select(c => M("menu.keys.context." + c)).ToArray(),n.Context,i => {
                keyContext = i; bindAction = -1; bindNote = null; RefreshSection();
            });
            row.When = null;
            return row;
        };
        all["keys.reset"] = n => PanelKeyed(n,"keys.reset","menu.keys.reset").Locked(KeysHeld).Acts(M("menu.action.reset"),delegate { bindAction = -1; ResetContextKeys(); RefreshSection(); });
        all["keys.files"] = n => PanelLine(n,"keys.files",T("keysFile"),M("menu.keys.export.help") + "\n" + M("menu.keys.import.help")).Draws("files",() => Beside(
            RowButton(T("presetExport"),delegate { ExportKeys(); }),RowButton(T("presetImport"),delegate { ImportKeys(); })));
        all["keys.native.enabled"] = n => !GameMenu.NativeOn ? null : PanelLine(n,"keys.native.enabled",M("menu.keys.native.enabled"),M("menu.keys.native.help"))
            .Turn(M("off"),M("on"),NativeEnabledNow(),on => {
                if (bindAction == PressureBind) { bindAction = -1; bindNote = null; }
                SaveNativeEnabled(on); RefreshSection();
            },GameMenu.NativeKbmDefault);
        all["keys.native.pressure"] = n => {
            if (!GameMenu.NativeOn || !NativeEnabledNow()) return null;
            int pressure = PressureNow(); bool waiting = bindAction == PressureBind;
            var row = PanelKeyed(n,"keys.native.pressure","menu.keys.native.pressure").Locked(KeysHeld);
            row.Draws(KeySlot(PressureBind,0,pressure),() => KeySlots(row,PressureBind,new[]{pressure},n.Context));
            if (waiting) Waits(row);
            row.Set = pressure != GameMenu.PressureDefault;
            row.Clear = delegate { bindAction = -1; bindNote = null; SavePressure(GameMenu.PressureDefault); RefreshSection(); };
            row.FactsName = M("menu.keys.map");
            foreach (var line in GameMenu.ControlMap(locale.Code,KeysIn(n.Context),pressure,n.Context == GameMenu.Aircraft ? GameMenu.YawKeys(n.Text) : null)) row.Fact(line.Key,line.Value);
            return row;
        };
        all["on_foot.sprint_mode"] = n => {
            if (!OnFoot(n)) return null;
            string mode = OverlayField(n,"on_foot","sprint_mode") ?? "tap";
            if (mode == "tapa") mode = "tap"; if (mode == "holdls") mode = "hold";
            return PanelKeyed(n,"on_foot.sprint_mode","menu.sprint").Named(SprintModes.Select(m => M("menu.sprint." + m)).ToArray(),Math.Max(0,Array.IndexOf(SprintModes,mode)),
                i => PickOverlay("on_foot","sprint_mode",Quoted(SprintModes[i])),0);
        };
        all["on_foot.walk_scale"] = n => !OnFoot(n) ? null : PanelKeyed(n,"on_foot.walk_scale","menu.walk_speed").Locked(LockOf("COROQ_WALK_SCALE")).Steps(WalkScales.Select(v => Percent(v * 100)).ToArray(),
            Nearest(WalkScales,Number(GameMenu.SectionField(n.Text,"on_foot","walk_scale"),0.4)),i => PickOverlay("on_foot","walk_scale",Plain(WalkScales[i])),2);
        all["on_foot.aim"] = n => !OnFoot(n) ? null : PanelKeyed(n,"on_foot.aim","menu.aim").Segments(new[]{M("menu.aim.hold"),M("menu.aim.toggle")},OverlayField(n,"on_foot","aim") == "toggle" ? 1 : 0,
            i => PickOverlay("on_foot","aim",Quoted(i == 1 ? "toggle" : "hold")),0);
        MouseRowMakers(all); SteerRowMakers(all);
    }
    static bool OnFoot(RowsNow n) { return n.Context == 0 || !GameMenu.ContextsOn; }

    bool MouseOn(RowsNow n) {
        string env = Environment.GetEnvironmentVariable("COROQ_MOUSE");
        return String.IsNullOrEmpty(env) ? GameMenu.Truthy(GameMenu.SectionField(n.Text,"mouse","enabled"),true) : GameMenu.Truthy(env,true);
    }
    SettingRow MouseLine(RowsNow n,string field,string key) { return MouseOn(n) ? PanelKeyed(n,"mouse." + field,key) : null; }
    void MouseRowMakers(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["mouse.enabled"] = n => PanelSwitch(n,PanelKeyed(n,"mouse.enabled","menu.mouse").Locked(LockOf("COROQ_MOUSE")),"mouse","enabled",true);
        all["mouse.sensitivity"] = n => {
            var row = MouseLine(n,"sensitivity","menu.mouse.sensitivity");
            return row == null ? null : row.Slides(GameMenu.MouseSteps.Select(Times).ToArray(),Nearest(GameMenu.MouseSteps,Number(GameMenu.SectionField(n.Text,"mouse","sensitivity"),1)),
                i => PickOverlay("mouse","sensitivity",Plain(GameMenu.MouseSteps[i])),Nearest(GameMenu.MouseSteps,1));
        };
        all["mouse.scope_sensitivity"] = n => {
            var row = MouseLine(n,"scope_sensitivity","menu.mouse.scope");
            string scope = OverlayField(n,"mouse","scope_sensitivity") ?? "same";
            return row == null ? null : row.Slides(new[]{M("menu.mouse.scope.same")}.Concat(GameMenu.MouseSteps.Select(Times)).ToArray(),scope == "same" ? 0 : 1 + Nearest(GameMenu.MouseSteps,Number(scope,1)),
                i => PickOverlay("mouse","scope_sensitivity",i == 0 ? Quoted("same") : Plain(GameMenu.MouseSteps[i - 1])),0);
        };
        all["mouse.steady_aim"] = n => {
            var row = MouseLine(n,"steady_aim","menu.mouse.steady");
            return row == null ? null : row.Steps(SteadySteps.Select(Percent).ToArray(),Nearest(SteadySteps,Number(GameMenu.SectionField(n.Text,"mouse","steady_aim"),30)),
                i => PickOverlay("mouse","steady_aim",Plain(SteadySteps[i])),2);
        };
        foreach (string axis in new[]{"vehicle","vertical"}) {
            string field = axis + "_sensitivity", key = "menu.mouse." + axis;
            all["mouse." + field] = n => {
                var row = MouseLine(n,field,key);
                return row == null ? null : row.Slides(MultiplierSteps.Select(Times).ToArray(),Nearest(MultiplierSteps,Number(GameMenu.SectionField(n.Text,"mouse",field),1)),
                    i => PickOverlay("mouse",field,Plain(MultiplierSteps[i])),Nearest(MultiplierSteps,1));
            };
        }
        foreach (var said in new[]{new[]{"invert_y","menu.mouse.invert"},new[]{"wheel_invert","menu.mouse.wheel_invert"}}) {
            string field = said[0], key = said[1];
            all["mouse." + field] = n => { var row = MouseLine(n,field,key); return row == null ? null : PanelSwitch(n,row,"mouse",field,false); };
        }
        all["mouse.wheel_zoom"] = n => {
            var row = MouseLine(n,"wheel_zoom","menu.mouse.wheel_zoom");
            return row == null ? null : row.Locked(LockOf("COROQ_WHEEL_ZOOM")).Turn(M("off"),M("on"),GameMenu.WheelZoom(n.Text),on => PickOverlay("mouse","wheel_zoom",on ? "true" : "false"),GameMenu.WheelZoom(null));
        };
        all["mouse.vehicle_camera"] = n => {
            var row = MouseLine(n,"vehicle_camera","menu.mouse.vehicle_camera");
            return row == null ? null : row.Named(VehicleCameras.Select(c => M("menu.mouse.vehicle_camera." + c)).ToArray(),Math.Max(0,Array.IndexOf(VehicleCameras,OverlayField(n,"mouse","vehicle_camera") ?? "auto")),
                i => PickOverlay("mouse","vehicle_camera",Quoted(VehicleCameras[i])),0);
        };
        all["pad.ignore_kbm"] = n => {
            bool? forced = KeyboardMouseOverride(Environment.GetEnvironmentVariable("COROQ_KBM_IGNORE"));
            bool ignore = forced ?? GameMenu.Truthy(GameMenu.SectionField(n.Text,"pad","ignore_kbm"),false);
            return PanelKeyed(n,"pad.ignore_kbm","menu.kbm").Locked(forced.HasValue ? ForcedBy("COROQ_KBM_IGNORE") : null).Named(new[]{M("menu.kbm.active"),M("menu.kbm.pad")},ignore ? 1 : 0,
                i => PickOverlay("pad","ignore_kbm",i == 1 ? "true" : "false"),0);
        };
    }

    void SteerRowMakers(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["keys.MouseSteer"] = n => KeyLine(n,"MouseSteer",GameMenu.ContextsOn && (n.Context < 1 || n.Context > SteerKinds.Length) ? 1 : n.Context);
        for (int k = 0; k < SteerKinds.Length; k++) {
            string kind = SteerKinds[k], way = "steering." + kind, speed = way + "_speed";
            all[way] = n => PanelLine(n,way,M(kind == "aircraft" ? "menu.steer.fly" : "menu.steer"),M("menu.steer.help"))
                .Segments(new[]{M("menu.steer.key"),M("menu.steer.always")},OverlayField(n,"steering",kind) == "always" ? 1 : 0,i => PickOverlay("steering",kind,Quoted(i == 1 ? "always" : "key")),0);
            all[speed] = n => PanelLine(n,speed,M("menu.steer.speed"),M("menu.steer.speed.help")).Steps(SteerSpeeds.Select(Percent).ToArray(),
                Nearest(SteerSpeeds,Number(GameMenu.SectionField(n.Text,"steering",kind + "_speed"),0.5) * 100),i => PickOverlay("steering",kind + "_speed",Plain(SteerSpeeds[i] / 100)),Nearest(SteerSpeeds,50));
            foreach (string vehicle in CameraKinds[k]) {
                string field = vehicle + "_camera", key = "menu.steer.camera." + vehicle, car = vehicle;
                all["mouse." + field] = n => {
                    var row = PanelLine(n,"mouse." + field,M(key),M("menu.steer.camera.help")).Named(CameraModes.Select(m => M("menu.mouse.vehicle_camera." + m)).ToArray(),
                        CameraAt(n.Text,car),i => PickOverlay("mouse",field,Quoted(CameraModes[i])),CameraAt(n.Text,null));
                    row.Set = GameMenu.SectionField(n.Text,"mouse",field) != null;
                    row.Clear = delegate { DropOverlay("mouse",field); };
                    return row;
                };
            }
        }
        all["steering.bike_lean"] = n => PanelSwitch(n,PanelKeyed(n,"steering.bike_lean","menu.steer.lean"),"steering","bike_lean",true);
        all["steering.key_ramp"] = n => PanelKeyed(n,"steering.key_ramp","menu.steer.keys").Segments(new[]{M("menu.steer.keys.instant"),M("menu.steer.keys.gradual")},KeysGradual(n.Text) ? 1 : 0,
            i => PickOverlay("steering","key_ramp",i == 1 ? KeyRamp.ToString(CultureInfo.InvariantCulture) : "0"),1);
        all["steering.gas_ramp"] = n => PanelKeyed(n,"steering.gas_ramp","menu.steer.gas").Segments(new[]{M("menu.steer.keys.instant"),M("menu.steer.keys.gradual")},GasGradual(n.Text) ? 1 : 0,
            i => PickOverlay("steering","gas_ramp",i == 1 ? GasRamp.ToString(CultureInfo.InvariantCulture) : "0"),0);
        all["steering.aircraft_yaw"] = n => PanelKeyed(n,"steering.aircraft_yaw","menu.steer.axis").Segments(new[]{M("menu.steer.roll"),M("menu.steer.yaw")},
            GameMenu.Truthy(GameMenu.SectionField(n.Text,"steering","aircraft_yaw"),false) ? 1 : 0,i => PickOverlay("steering","aircraft_yaw",i == 1 ? "true" : "false"),0);
        all["steering.aircraft_invert"] = n => PanelSwitch(n,PanelKeyed(n,"steering.aircraft_invert","menu.steer.invert"),"steering","aircraft_invert",false);
    }
    SettingRow KeyLine(RowsNow n,string name) { return KeyLine(n,name,n.Context); }
    SettingRow KeyLine(RowsNow n,string name,int context) {
        int action = Array.IndexOf(GameMenu.Actions,name);
        var extras = ExtrasOf(context,GameMenu.ContextsOn);
        int extra = Array.IndexOf(extras,name), bind = action >= 0 ? action : ExtraBind + extra;
        if (action < 0 && extra < 0) return null;
        int[] keys = action >= 0 ? ContextKeys()[action] : GameMenu.ReadExtraKeys(n.Text,context,name);
        var row = PanelLine(n,MenuMap.KeyRows + name,M("bind." + name),M(action >= 0 ? GameMenu.KeyUse(context,name) : "bind." + name + ".help")).Locked(KeysHeld).Locked(name == Dlss5Key ? Dlss5Held : null);
        row.Draws(KeySlot(bind,0,keys[0]) + " " + KeySlot(bind,1,keys[1]),() => KeySlots(row,bind,keys,context));
        if (bindAction == bind) Waits(row); else if (action >= 0) row.Note(T("bindHelp"));
        return row;
    }
    void Waits(SettingRow row) { if (bindNote != null) row.Warns(bindNote); else row.Note(T("bindKeyHint")); }
    string KeySlot(int bind,int slot,int vk) { return bindAction == bind && bindSlot == slot ? "?" : vk.ToString(CultureInfo.InvariantCulture); }

    void PadRowMakers(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["pad.menu_open"] = n => PanelKeyed(n,"pad.menu_open","menu.pad.open").Named(PadMenuChoices(),GameMenu.ReadPadMenuOpen(n.Text),i => { SavePadMenuOpen(i); RefreshSection(); },GameMenu.ReadPadMenuOpen(null));
        all["prompts.style"] = n => PanelKeyed(n,"prompts.style","menu.prompts").Locked(LockOf("COROQ_PS_PROMPTS")).Named(PromptStyles.Select(s => M("menu.prompts." + s)).ToArray(),
            Math.Max(0,Array.IndexOf(PromptStyles,OverlayField(n,"prompts","style") ?? "auto")),i => PickOverlay("prompts","style",Quoted(PromptStyles[i])),0);
        foreach (string side in new[]{"left","right"}) {
            string s = side, much = side + "_sensitivity", curve = side + "_curve";
            all["sticks." + much] = n => PanelKeyed(n,"sticks." + much,"menu.sticks." + s).Slides(StickSteps.Select(Percent).ToArray(),Nearest(StickSteps,Number(GameMenu.SectionField(n.Text,"sticks",much),100)),
                i => PickOverlay("sticks",much,Plain(StickSteps[i])),Nearest(StickSteps,100));
            all["sticks." + curve] = n => PanelLine(n,"sticks." + curve,M("menu.sticks." + curve),M("menu.sticks.curve.help")).Segments(new[]{M("menu.sticks.linear"),M("menu.sticks.quadratic")},
                OverlayField(n,"sticks",curve) == "quadratic" ? 1 : 0,i => PickOverlay("sticks",curve,Quoted(i == 1 ? "quadratic" : "linear")),0);
        }
        all["dualsense.adaptive_triggers"] = n => PanelSwitch(n,PanelLine(n,"dualsense.adaptive_triggers",M("menu.dualsense.triggers"),M("menu.dualsense.help")).Locked(LockOf("COROQ_PAD_EFFECTS")),"dualsense","adaptive_triggers",true);
        all["dualsense.light_bar"] = n => PanelSwitch(n,PanelLine(n,"dualsense.light_bar",M("menu.dualsense.light"),M("menu.dualsense.light.help")).Locked(LockOf("COROQ_PAD_EFFECTS")),"dualsense","light_bar",true);
        all["dualsense.light_rest"] = n => !LightBar(n) ? null : PanelKeyed(n,"dualsense.light_rest","menu.dualsense.light.rest").Locked(LockOf("COROQ_PAD_EFFECTS"))
            .Named(RestLights.Select(w => M("menu.dualsense.light.rest." + w)).ToArray(),RestLightAt(n),i => PickOverlay("dualsense","light_rest",Quoted(RestLights[i])),BlueLight);
        all["dualsense.light_brightness"] = n => !LightBar(n) ? null : PanelKeyed(n,"dualsense.light_brightness","menu.dualsense.light.brightness").Locked(LockOf("COROQ_PAD_EFFECTS"))
            .Segments(TriggerSteps.Select(v => Percent(v)).ToArray(),Array.IndexOf(TriggerSteps,TriggerStep(GameMenu.SectionField(n.Text,"dualsense","light_brightness"))),
                i => PickOverlay("dualsense","light_brightness",TriggerSteps[i].ToString(CultureInfo.InvariantCulture)),TriggerSteps.Length - 1);
        all["dualsense.haptics"] = n => PanelSwitch(n,PanelLine(n,"dualsense.haptics",M("menu.dualsense.haptics"),M("menu.dualsense.haptics.help")).Locked(LockOf("COROQ_DUALSENSE_HAPTICS")),"dualsense",HapticsField,true);
        foreach (var said in new[]{new[]{"trigger_intensity","menu.dualsense.intensity"},new[]{VibrationField,"menu.dualsense.vibration"}}) {
            string field = said[0], key = said[1];
            all["dualsense." + field] = n => field == "trigger_intensity" && !AdaptiveTriggers(n) ? null
                : PanelKeyed(n,"dualsense." + field,key).Segments(TriggerSteps.Select(v => Percent(v)).ToArray(),Array.IndexOf(TriggerSteps,TriggerStep(GameMenu.SectionField(n.Text,"dualsense",field))),
                    i => PickOverlay("dualsense",field,TriggerSteps[i].ToString(CultureInfo.InvariantCulture)),TriggerSteps.Length - 1);
        }
        all["dualsense.trigger_vibration"] = n => !AdaptiveTriggers(n) ? null
            : PanelSwitch(n,PanelKeyed(n,"dualsense.trigger_vibration","menu.dualsense.trigger_vibration").Locked(LockOf("COROQ_PAD_EFFECTS")),"dualsense","trigger_vibration",true);
        all["dualsense.speed_limiter"] = n => {
            if (!AdaptiveTriggers(n)) return null;
            var row = PanelSwitch(n,PanelKeyed(n,"dualsense.speed_limiter","menu.dualsense.speed_limiter").Locked(LockOf("COROQ_PAD_EFFECTS") ?? LockOf("COROQ_DS_SPEED_LIMITER")),"dualsense","speed_limiter",false);
            row.When = SettingRow.Next;
            return row;
        };
        all["dualsense.touchpad"] = n => PanelKeyed(n,"dualsense.touchpad","menu.dualsense.touchpad").Locked(LockOf("COROQ_DS_TOUCHPAD")).Named(Touchpads.Select(t => M("menu.dualsense.touchpad." + t)).ToArray(),
            Math.Max(0,Array.IndexOf(Touchpads,OverlayField(n,"dualsense","touchpad") ?? "swipes")),i => PickOverlay("dualsense","touchpad",Quoted(Touchpads[i])),1);
        all["dualsense.touch_map"] = n => {
            var row = PanelSwitch(n,PanelLine(n,"dualsense.touch_map",M("menu.dualsense.touch_map"),M("menu.dualsense.touch_map.help")).Locked(LockOf("COROQ_DS_TOUCH_MAP")),"dualsense","touch_map",false);
            row.When = SettingRow.Next;
            return row;
        };
        all["dualsense.wanted_stars"] = n => PanelSwitch(n,PanelLine(n,"dualsense.wanted_stars",M("menu.dualsense.stars"),M("menu.dualsense.stars.help")).Locked(LockOf("COROQ_DS_STARS")),"dualsense","wanted_stars",false);
        all["dualsense.speaker"] = n => {
            var row = PanelKeyed(n,"dualsense.speaker","menu.dualsense.speaker").Locked(LockOf("COROQ_DS_SPEAKER")).Named(Speakers.Select(w => M(w == "off" ? w : "menu.dualsense.speaker." + w)).ToArray(),
                SpeakerAt(n),i => PickOverlay("dualsense","speaker",Quoted(Speakers[i])),0);
            row.When = SettingRow.Next;
            return row;
        };
        all["dualsense.speaker_volume"] = n => SpeakerAt(n) == 0 ? null : PanelKeyed(n,"dualsense.speaker_volume","menu.dualsense.speaker.volume").Segments(TriggerSteps.Select(v => Percent(v)).ToArray(),
            Array.IndexOf(TriggerSteps,TriggerStep(GameMenu.SectionField(n.Text,"dualsense","speaker_volume"))),i => PickOverlay("dualsense","speaker_volume",TriggerSteps[i].ToString(CultureInfo.InvariantCulture)),TriggerSteps.Length - 1);
        foreach (string heard in new[]{"phone","radio"}) {
            string field = "speaker_" + heard, key = "menu.dualsense.speaker." + heard;
            all["dualsense." + field] = n => SpeakerAt(n) == 0 ? null : PanelSwitch(n,PanelKeyed(n,"dualsense." + field,key),"dualsense",field,true);
        }
        all["pad.bumper_yaw"] = n => {
            string off = GameMenu.FlightYawOff;
            return PanelKeyed(n,"pad.bumper_yaw","menu.pad.bumper_yaw").Locked(off == null ? null : ForcedBy(off))
                .Turn(M("off"),M("on"),off == null && GameMenu.ReadBumperYaw(n.Text),on => PickOverlay("pad","bumper_yaw",on ? "true" : "false"),false);
        };
        all["pad.context"] = n => {
            if (!GameMenu.PadContextsOn) return null;
            var row = PanelKeyed(n,"pad.context","menu.pad.context").Locked(PadHeld)
                .Drops(GameMenu.Contexts.Take(GameMenu.PadContexts).Select(c => M("menu.keys.context." + c)).ToArray(),PadContextNow,i => { padContext = i; RefreshSection(); });
            row.When = null;
            return row;
        };
        all["pad.reset"] = n => PanelLine(n,"pad.reset",M("menu.pad.reset"),GameMenu.PadContextsOn ? M("menu.pad.reset.help") : null).Locked(PadHeld).Acts(M("menu.action.reset"),delegate {
            SavePadMap(FirstPadMap(PadContextNow)); RefreshSection();
        });
    }
    const int BlueLight = 1;
    static bool AdaptiveTriggers(RowsNow n) { return GameMenu.Truthy(GameMenu.SectionField(n.Text,"dualsense","adaptive_triggers"),true); }
    static bool LightBar(RowsNow n) { return GameMenu.Truthy(GameMenu.SectionField(n.Text,"dualsense","light_bar"),true); }
    int RestLightAt(RowsNow n) {
        int at = Array.IndexOf(RestLights,OverlayField(n,"dualsense","light_rest"));
        return at < 0 ? BlueLight : at;
    }
    int SpeakerAt(RowsNow n) { return Math.Max(0,Array.IndexOf(Speakers,OverlayField(n,"dualsense","speaker") ?? Speakers[0])); }
    string PadHeld { get { return Environment.GetEnvironmentVariable("COROQ_PAD_MAP") == "0" ? ForcedBy("COROQ_PAD_MAP") : null; } }
    SettingRow ButtonLine(RowsNow n,string button) {
        int console = Array.IndexOf(GameMenu.PadButtons,button);
        if (console < 0) throw new ArgumentException("no button " + button);
        int context = PadContextNow; bool playstation = PadNamesPlayStation();
        Func<int[],int> played = map => { int from = Array.IndexOf(map,console); return from < 0 ? console : from; };
        int at = played(PadMap(context));
        return PanelLine(n,MenuMap.PadRows + button,M("bind." + GameMenu.Actions[console]),M("menu.pad.help")).Locked(PadHeld)
            .Drops(Enumerable.Range(0,GameMenu.PadButtons.Length).Select(i => PadName(i,playstation)).ToArray(),at,q => {
                if (q == at) return;
                var m = PadMap(context);
                int was = played(m), other = m[q];
                m[q] = console; m[was] = other;
                SavePadMap(m); RefreshSection();
            },played(FirstPadMap(context)));
    }
}
}
