// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    string kbDemoOverlay, kbCaptureNote;
    int kbContext, kbPadContext, kbBind = -1, kbSlot;
    string kbBindDevice = KeybindProfiles.Keyboard;
    string kbNameKb = "", kbNamePad = "", kbPickKb, kbPickPad;

    internal bool KbCapturing { get { return kbBind >= 0 && kbBindDevice == KeybindProfiles.Keyboard && page == "settings" && section == "controls"; } }
    void KbCancelCapture() { kbBind = -1; kbSlot = 0; kbCaptureNote = null; }
    string KbOverlayText() {
        if (demo) return kbDemoOverlay;
        try { return File.ReadAllText(OverlayKey.PathIn(home)); }
        catch (Exception e) { if (!(e is FileNotFoundException || e is DirectoryNotFoundException || Diagnostics.Unavailable(e))) throw; return null; }
    }
    void KbWrite(Func<string,string> change) {
        if (demo) { kbDemoOverlay = change(kbDemoOverlay ?? ""); return; }
        AutoBackup("keys");
        try { OverlayKey.Change(home,before => change(before ?? "")); } finally { KeyWritten(); }
    }
    string KbErrorText(Exception e) {
        var bad = e as InvalidDataException;
        if (bad != null && bad.Message == "bad_name") return T("kbProfileBadName");
        if (e is InvalidDataException && (e.Message == "too_many_profiles" || e.Message == "too_large")) return T("kbProfileTooMany");
        if (e is InvalidOperationException && e.Message == "too_many_profiles") return T("kbProfileTooMany");
        return locale.Error(e);
    }
    string KbDeviceLabel(string device) { return T(device == KeybindProfiles.Gamepad ? "kbDeviceGamepad" : "kbDeviceKeyboard"); }
    string KbActionName(string name) { return M("bind." + name).TrimEnd('.','。'); }
    string KbPadName(int i,bool playstation) { return playstation && i < GameMenu.PadPlayStation.Length ? GameMenu.PadPlayStation[i] : KbActionName(GameMenu.Actions[i]); }
    string KbKeyLabel(int vk) { return GameMenu.KeyLabel(locale.Code,vk).TrimEnd('.','。'); }
    string KbTrueKeysLock() {
        var its = TrueKeysOf(current);
        if (its == null) return null;
        string word = null;
        try {
            if (demo) word = demoGraphics == null ? null : demoGraphics.SwitchWord(TrueKeys.Key);
            else word = GraphicsSettings.Load(TitleFolder(current)).SwitchWord(TrueKeys.Key);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
        string forced = SwitchKeys.Forced(SwitchKeys.Find(TrueKeys.Key));
        return (forced ?? word) != TrueKeys.Ours ? M("menu.sw.truekeys.has_it") : null;
    }

    void KbBeginCapture(int bind,int slot) {
        kbBindDevice = KeybindProfiles.Keyboard; kbBind = bind; kbSlot = slot; kbCaptureNote = null;
        RefreshSection();
    }
    void KbCaptureKey(KeyEventArgs e) {
        if (!KbCapturing) return;
        var key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (key == Key.Escape) { KbCancelCapture(); RefreshSection(); return; }
        if (key == Key.Delete) { KbCaptureValue(0); return; }
        KbCaptureValue(KeyInterop.VirtualKeyFromKey(key));
    }
    void KbCaptureMouse(int vk) {
        if (!KbCapturing) return;
        KbCaptureValue(vk);
    }
    void KbCaptureValue(int vk) {
        if (!KbCapturing) return;
        if (KeysHeld != null) { kbCaptureNote = KeysHeld; RefreshSection(); return; }
        string trueLock = KbTrueKeysLock();
        if (trueLock != null) { kbCaptureNote = trueLock; RefreshSection(); return; }
        if (vk != 0) {
            string why = KeybindEditor.RefuseKey(vk,OverlayKeyNow(),CycleKeyNow());
            if (why != null) { kbCaptureNote = T("bindRefused_" + why); RefreshSection(); return; }
        }
        int context = kbContext, bind = kbBind, slot = kbSlot;
        if (bind < ExtraBind) {
            int action = bind;
            KbWrite(before => KeybindEditor.AssignAction(before,context,action,slot,vk));
        } else {
            int index = bind - ExtraBind;
            var extras = ExtrasOf(context,true);
            if (index < 0 || index >= extras.Length) { KbCancelCapture(); RefreshSection(); return; }
            string name = extras[index];
            KbWrite(before => KeybindEditor.AssignExtra(before,context,name,slot,vk));
        }
        KbCancelCapture();
        RefreshSection();
    }
    internal void KbCaptureKeyForTests(Key key) {
        if (!KbCapturing) return;
        if (key == Key.Escape) { KbCancelCapture(); RefreshSection(); return; }
        if (key == Key.Delete) { KbCaptureValue(0); return; }
        KbCaptureValue(KeyInterop.VirtualKeyFromKey(key));
    }

    FrameworkElement KbSlotButtons(string label,int bind,int[] keys,string locked) {
        var model = new SettingRow("kb.slot." + bind,label,null,null).Locked(locked);
        var parts = new List<UIElement>();
        for (int i = 0; i < keys.Length; i++) {
            int slot = i;
            bool waiting = KbCapturing && kbBind == bind && kbSlot == slot;
            parts.Add(KeyButton(KbKeyLabel(keys[i]),model,keys.Length < 2 ? null : (i + 1).ToString(locale.Culture),waiting,delegate { KbBeginCapture(bind,slot); }));
        }
        return Beside(parts.ToArray());
    }
    string KbConflictNote(List<BindConflict> conflicts,string action,bool pad) {
        foreach (var conflict in conflicts) {
            if (!conflict.Names.Contains(action)) continue;
            var others = conflict.Names.Where(n => n != action).Select(KbActionName).ToArray();
            if (others.Length == 0) continue;
            return T(pad ? "kbPadConflictWarn" : "kbConflictWarn",String.Join(", ",others));
        }
        return null;
    }
    string KbConflictSummary(List<BindConflict> conflicts) {
        if (conflicts.Count == 0) return T("kbNoConflicts");
        return String.Join("\n",conflicts.Select(c => T("kbConflictLine",c.Pad ? KbActionName(c.KeyLabel) : KbKeyLabel(c.Vk),String.Join(", ",c.Names.Select(KbActionName)))));
    }
    RowView KbLine(Panel list,string label,UIElement control,string note,bool warning = false) {
        var row = SettingLine(list,label,control,note);
        if (warning && !String.IsNullOrEmpty(note)) row.Note.Foreground = P("Amber");
        return row;
    }
    void KbContextRow(Panel list,string device,string[] labels,int selected,Action<int> pick,string note) {
        var box = Dropdown(T("kbContext",KbDeviceLabel(device)),labels,selected,i => Guard(delegate { pick(i); }),232,true,null,null);
        KbLine(list,T("kbContext",KbDeviceLabel(device)),box,note);
    }
    FrameworkElement KbProfileNameField(string device,string label) {
        bool keyboard = device == KeybindProfiles.Keyboard;
        var box = new TextBox { Style = S("FieldStyle"), Text = keyboard ? kbNameKb : kbNamePad, MaxLength = KeybindProfiles.MaxName, MinHeight = 34, Width = 232 };
        AutomationProperties.SetName(box,label);
        box.TextChanged += delegate { if (keyboard) kbNameKb = box.Text; else kbNamePad = box.Text; };
        return box;
    }
    void KbProfileRows(Panel list,string device,KeybindStoreData store,string overlay) {
        string deviceLabel = KbDeviceLabel(device);
        bool keyboard = device == KeybindProfiles.Keyboard;
        string held = keyboard ? (KeysHeld ?? KbTrueKeysLock()) : PadHeld;
        var profiles = KeybindProfiles.ProfilesFor(store,device);
        string pick = keyboard ? kbPickKb : kbPickPad;
        if (profiles.Count == 0 || pick == null || !profiles.Any(p => p.id == pick)) {
            pick = profiles.Count > 0 ? profiles[0].id : null;
            if (keyboard) kbPickKb = pick; else kbPickPad = pick;
        }
        bool hasPick = pick != null && profiles.Any(p => p.id == pick);
        string current = T("kbProfileCustom");
        if (store.my != null && KeybindEditor.MatchesFull(overlay,store.my)) current = T("kbMyKeybinds");
        else {
            var match = profiles.FirstOrDefault(p => keyboard ? KeybindEditor.MatchesKeyboard(overlay,p.data) : KeybindEditor.MatchesGamepad(overlay,p.data));
            if (match != null) current = match.name;
            else if (keyboard ? KeybindEditor.MatchesKeyboard(overlay,KeybindEditor.SnapshotKeyboard(null)) : KeybindEditor.MatchesGamepad(overlay,KeybindEditor.SnapshotGamepad(null))) current = T("kbProfileDefaults");
        }
        KbLine(list,T("kbProfileCurrent",deviceLabel),Words(current,14,20,P("Ink"),500),null);
        KbLine(list,T("kbProfileName",deviceLabel),KbProfileNameField(device,T("kbProfileName",deviceLabel)),T("kbProfileSaveHint"));
        var save = RowButton(T("kbSave"),delegate { KbSaveProfile(device,keyboard ? kbNameKb : kbNamePad); });
        save.IsEnabled = held == null;
        KbLine(list,T("kbProfileSave",deviceLabel),save,null);
        string[] names = profiles.Count == 0 ? new[]{ T("kbProfileNone") } : profiles.Select(p => p.name).ToArray();
        int at = profiles.Count == 0 ? 0 : Math.Max(0,profiles.FindIndex(p => p.id == pick));
        var choose = Dropdown(T("kbProfilePick",deviceLabel),names,at,delegate(int i) {
            if (i < 0 || i >= profiles.Count) return;
            if (keyboard) kbPickKb = profiles[i].id; else kbPickPad = profiles[i].id;
        },232,profiles.Count > 0,null,null);
        KbLine(list,T("kbProfilePick",deviceLabel),choose,null);
        var apply = RowButton(T("kbApply"),delegate { KbApplyProfile(device,keyboard ? kbPickKb : kbPickPad); });
        apply.IsEnabled = hasPick && held == null;
        KbLine(list,T("kbProfileApply",deviceLabel),apply,T("kbProfileApplyHint"));
        var remove = RowButton(T("kbDelete"),delegate { KbAskDelete(device,keyboard ? kbPickKb : kbPickPad); });
        remove.IsEnabled = hasPick && held == null;
        KbLine(list,T("kbProfileDelete",deviceLabel),remove,null);
    }

    void KbPresetGroup(Panel panel,KeybindStoreData store,string overlay) {
        var group = RowGroup(panel,T("kbPresetsGroup"));
        PlainLine(group,T("kbPresetsScope"));
        string current;
        if (store.my != null && KeybindEditor.MatchesFull(overlay,store.my)) current = T("kbMyKeybinds");
        else {
            int at = ControlPresets.Selected(overlay);
            current = at >= 0 ? M("menu.keys.preset." + ControlPresets.All[at].Id) : M("menu.keys.preset.custom");
        }
        KbLine(group,T("kbPresetCurrent"),Words(current,14,20,P("Ink"),500),null);
        bool held = KeysHeld != null || PadHeld != null || KbTrueKeysLock() != null;
        var classic = RowButton(T("kbPresetApply"),delegate { KbApplyPreset(0); });
        classic.IsEnabled = !held;
        KbLine(group,T("kbPresetClassicRow"),classic,T("kbPresetClassicHint"));
        var modern = RowButton(T("kbPresetApply"),delegate { KbApplyPreset(1); });
        modern.IsEnabled = !held;
        KbLine(group,T("kbPresetModernRow"),modern,T("kbPresetModernHint"));
        bool hasMy = store.my != null && (store.my.keys != null || store.my.pad != null);
        var mine = RowButton(T("kbMyApply"),delegate { KbApplyMy(); });
        mine.IsEnabled = hasMy && !held;
        KbLine(group,T("kbPresetMyRow"),mine,hasMy ? T("kbMyHint") : T("kbMyNone"));
        var saveMy = RowButton(T("kbSave"),delegate { KbSaveMy(); });
        saveMy.IsEnabled = !held;
        KbLine(group,T("kbMySave"),saveMy,null);
    }

    void ControlsSection(Panel panel) {
        string overlay = KbOverlayText() ?? "";
        var store = KeybindProfiles.LoadSafe(home);
        KbPresetGroup(panel,store,overlay);

        var kbGroup = RowGroup(panel,T("kbKeyboardGroup"));
        PlainLine(kbGroup,T("kbKeyboardScope"));
        if (kbContext < 0 || kbContext >= GameMenu.Contexts.Length) kbContext = 0;
        string[] contextLabels = GameMenu.Contexts.Select(c => M("menu.keys.context." + c)).ToArray();
        KbContextRow(kbGroup,KeybindProfiles.Keyboard,contextLabels,kbContext,i => { kbContext = i; KbCancelCapture(); RefreshSection(); },T("kbContextHint"));
        var kbKeys = GameMenu.ReadContextKeys(overlay,kbContext);
        var kbConflicts = KeybindEditor.KeyboardConflicts(overlay,kbContext);
        KbLine(kbGroup,T("kbConflicts",KbDeviceLabel(KeybindProfiles.Keyboard)),null,KbConflictSummary(kbConflicts),kbConflicts.Count > 0);
        KbLine(kbGroup,T("kbEditingKeys"),null,T("kbBindHint"));
        string kbLock = KeysHeld ?? KbTrueKeysLock();
        for (int a = 0; a < GameMenu.Actions.Length; a++) {
            string name = GameMenu.Actions[a];
            string label = T("kbKeyRow",KbActionName(name));
            bool waiting = KbCapturing && kbBind == a;
            string note = waiting ? (kbCaptureNote ?? T("kbBindHint")) : KbConflictNote(kbConflicts,name,false);
            bool warning = waiting && kbCaptureNote != null || !waiting && note != null;
            var row = KbLine(kbGroup,label,KbSlotButtons(label,a,kbKeys[a],kbLock),kbLock ?? note,warning);
            row.Note.Foreground = warning ? P("Amber") : P("Faint");
        }
        string[] extras = ExtrasOf(kbContext,true);
        for (int e = 0; e < extras.Length; e++) {
            string name = extras[e];
            int bind = ExtraBind + e;
            string label = T("kbKeyRow",KbActionName(name));
            bool waiting = KbCapturing && kbBind == bind;
            string note = waiting ? (kbCaptureNote ?? T("kbBindHint")) : KbConflictNote(kbConflicts,name,false);
            bool warning = waiting && kbCaptureNote != null || !waiting && note != null;
            var row = KbLine(kbGroup,label,KbSlotButtons(label,bind,GameMenu.ReadExtraKeys(overlay,kbContext,name),kbLock),kbLock ?? note,warning);
            row.Note.Foreground = warning ? P("Amber") : P("Faint");
        }
        var resetKb = RowButton(T("kbResetDo"),delegate { KbAskReset(KeybindProfiles.Keyboard); });
        resetKb.IsEnabled = kbLock == null;
        KbLine(kbGroup,T("kbResetKeyboard"),resetKb,T("kbResetKeyboardHint"));
        KbProfileRows(kbGroup,KeybindProfiles.Keyboard,store,overlay);

        var padGroup = RowGroup(panel,T("kbGamepadGroup"));
        PlainLine(padGroup,T("kbGamepadScope"));
        if (kbPadContext < 0 || kbPadContext >= GameMenu.PadContexts) kbPadContext = 0;
        string[] padContextLabels = GameMenu.Contexts.Take(GameMenu.PadContexts).Select(c => M("menu.keys.context." + c)).ToArray();
        KbContextRow(padGroup,KeybindProfiles.Gamepad,padContextLabels,kbPadContext,i => { kbPadContext = i; RefreshSection(); },T("kbContextHint"));
        var padConflicts = KeybindEditor.PadConflicts(overlay,kbPadContext);
        KbLine(padGroup,T("kbConflicts",KbDeviceLabel(KeybindProfiles.Gamepad)),null,KbConflictSummary(padConflicts),padConflicts.Count > 0);
        KbLine(padGroup,T("kbEditingPad"),null,T("kbPadHint"));
        string padLock = PadHeld;
        var shown = KeybindEditor.PadDisplayed(overlay,kbPadContext);
        string promptStyle = GameMenu.SectionField(overlay,"prompts","style");
        bool playstation = promptStyle != null && promptStyle.Trim().Trim('"').ToLowerInvariant() == "playstation";
        string[] physical = Enumerable.Range(0,GameMenu.PadButtons.Length).Select(i => KbPadName(i,playstation)).ToArray();
        for (int console = 0; console < GameMenu.PadButtons.Length; console++) {
            string action = GameMenu.Actions[console];
            string label = T("kbPadRow",KbActionName(action));
            int at = shown[console];
            int index = console;
            int padCtx = kbPadContext;
            var box = Dropdown(label,physical,at,i => Guard(delegate { KbApplyPad(padCtx,index,i); }),232,PadHeld == null,null,null);
            string note = padLock ?? KbConflictNote(padConflicts,action,true);
            KbLine(padGroup,label,box,note,note != null && padLock == null);
        }
        var resetPad = RowButton(T("kbResetDo"),delegate { KbAskReset(KeybindProfiles.Gamepad); });
        resetPad.IsEnabled = PadHeld == null;
        KbLine(padGroup,T("kbResetPad"),resetPad,T("kbResetPadHint"));
        int layout = GameMenu.LayoutOf(GameMenu.ReadKeys(overlay));
        string[] layoutLabels = new[]{ M("menu.keys.layout.classic"),M("menu.keys.layout.action") };
        var layoutBox = Dropdown(T("kbLayoutRow"),layoutLabels,layout == 1 ? 1 : layout == 0 ? 0 : -1,i => Guard(delegate { KbApplyLayout(i); }),232,kbLock == null,null,null);
        KbLine(padGroup,T("kbLayoutRow"),layoutBox,kbLock ?? (layout < 0 ? M("menu.keys.layout.custom") : null));
        string[] menuOpen = PadMenuChoices();
        var menuBox = Dropdown(T("kbControllerOption",M("menu.pad.open")),menuOpen,GameMenu.ReadPadMenuOpen(overlay),i => Guard(delegate { KbSetPadMenuOpen(i); }),232,PadHeld == null,null,null);
        KbLine(padGroup,T("kbControllerOption",M("menu.pad.open")),menuBox,PadHeld);
        string yawOff = GameMenu.FlightYawOff;
        var yawBox = Switch(T("kbControllerOption",M("menu.pad.bumper_yaw")),GameMenu.ReadBumperYaw(overlay),PadHeld == null && yawOff == null,on => KbSetField("pad","bumper_yaw",on ? "true" : "false"));
        KbLine(padGroup,T("kbControllerOption",M("menu.pad.bumper_yaw")),yawBox,PadHeld ?? (yawOff == null ? null : ForcedBy(yawOff)));
        bool ignore = GameMenu.Truthy(GameMenu.SectionField(overlay,"pad","ignore_kbm"),false);
        var kbmBox = Dropdown(T("kbControllerOption",M("menu.kbm")),new[]{ M("menu.kbm.active"),M("menu.kbm.pad") },ignore ? 1 : 0,i => Guard(delegate { KbSetField("pad","ignore_kbm",i == 1 ? "true" : "false"); }),232,PadHeld == null,null,null);
        KbLine(padGroup,T("kbControllerOption",M("menu.kbm")),kbmBox,PadHeld);
        foreach (string side in new[]{"left","right"}) {
            string field = side + "_sensitivity";
            var sens = Dropdown(T("kbStickRow",M("menu.sticks." + side)),StickSteps.Select(v => Percent(v)).ToArray(),Nearest(StickSteps,Number(GameMenu.SectionField(overlay,"sticks",field),100)),
                i => Guard(delegate { KbSetField("sticks",field,Plain(StickSteps[i])); }),232,PadHeld == null,null,null);
            KbLine(padGroup,T("kbStickRow",M("menu.sticks." + side)),sens,PadHeld);
            string curve = side + "_curve";
            bool quadratic = (GameMenu.SectionField(overlay,"sticks",curve) ?? "").Trim().Trim('"').ToLowerInvariant() == "quadratic";
            var curveBox = Dropdown(T("kbStickRow",M("menu.sticks." + curve)),new[]{ M("menu.sticks.linear"),M("menu.sticks.quadratic") },quadratic ? 1 : 0,
                i => Guard(delegate { KbSetField("sticks",curve,i == 1 ? "\"quadratic\"" : "\"linear\""); }),232,PadHeld == null,null,null);
            KbLine(padGroup,T("kbStickRow",M("menu.sticks." + curve)),curveBox,PadHeld);
        }
        bool triggers = GameMenu.Truthy(GameMenu.SectionField(overlay,"dualsense","adaptive_triggers"),true);
        var triggersBox = Switch(T("kbDualSenseRow",M("menu.dualsense.triggers")),triggers,PadHeld == null,on => KbSetField("dualsense","adaptive_triggers",on ? "true" : "false"));
        KbLine(padGroup,T("kbDualSenseRow",M("menu.dualsense.triggers")),triggersBox,PadHeld);
        var lightBox = Switch(T("kbDualSenseRow",M("menu.dualsense.light")),GameMenu.Truthy(GameMenu.SectionField(overlay,"dualsense","light_bar"),true),PadHeld == null,on => KbSetField("dualsense","light_bar",on ? "true" : "false"));
        KbLine(padGroup,T("kbDualSenseRow",M("menu.dualsense.light")),lightBox,PadHeld);
        var hapticsBox = Switch(T("kbDualSenseRow",M("menu.dualsense.haptics")),GameMenu.Truthy(GameMenu.SectionField(overlay,"dualsense",HapticsField),true),PadHeld == null,on => KbSetField("dualsense",HapticsField,on ? "true" : "false"));
        KbLine(padGroup,T("kbDualSenseRow",M("menu.dualsense.haptics")),hapticsBox,PadHeld);
        var vibe = Dropdown(T("kbDualSenseRow",M("menu.dualsense.vibration")),TriggerSteps.Select(v => Percent(v)).ToArray(),Array.IndexOf(TriggerSteps,TriggerStep(GameMenu.SectionField(overlay,"dualsense",VibrationField))),
            i => Guard(delegate { KbSetField("dualsense",VibrationField,TriggerSteps[i].ToString(CultureInfo.InvariantCulture)); }),232,PadHeld == null,null,null);
        KbLine(padGroup,T("kbDualSenseRow",M("menu.dualsense.vibration")),vibe,PadHeld);
        var intensity = Dropdown(T("kbDualSenseRow",M("menu.dualsense.intensity")),TriggerSteps.Select(v => Percent(v)).ToArray(),Array.IndexOf(TriggerSteps,TriggerStep(GameMenu.SectionField(overlay,"dualsense","trigger_intensity"))),
            i => Guard(delegate { KbSetField("dualsense","trigger_intensity",TriggerSteps[i].ToString(CultureInfo.InvariantCulture)); }),232,PadHeld == null,null,null);
        KbLine(padGroup,T("kbDualSenseRow",M("menu.dualsense.intensity")),intensity,PadHeld);
        string touch = (GameMenu.SectionField(overlay,"dualsense","touchpad") ?? "swipes").Trim().Trim('"').ToLowerInvariant();
        int touchAt = Math.Max(0,Array.IndexOf(Touchpads,touch));
        var touchBox = Dropdown(T("kbDualSenseRow",M("menu.dualsense.touchpad")),Touchpads.Select(t => M("menu.dualsense.touchpad." + t)).ToArray(),touchAt,
            i => Guard(delegate { KbSetField("dualsense","touchpad","\"" + Touchpads[i] + "\""); }),232,PadHeld == null,null,null);
        KbLine(padGroup,T("kbDualSenseRow",M("menu.dualsense.touchpad")),touchBox,PadHeld);
        KbProfileRows(padGroup,KeybindProfiles.Gamepad,store,overlay);
    }

    // --- editor actions ---
    void KbApplyPreset(int which) {
        if (KeysHeld != null || PadHeld != null || KbTrueKeysLock() != null) return;
        KbCancelCapture();
        KbWrite(text => ControlPresets.Apply(text,which));
        Toast(T("kbPresetApplied",M("menu.keys.preset." + ControlPresets.Find(which).Id)),null,"success");
        RefreshSection();
    }
    void KbSaveMy() {
        if (KeysHeld != null || PadHeld != null || KbTrueKeysLock() != null) return;
        try {
            string text = KbOverlayText();
            KeybindProfiles.SaveMy(home,KeybindEditor.SnapshotFull(text));
            Toast(T("kbMySaved"),null,"success");
        } catch (Exception e) {
            if (!(e is InvalidDataException || e is InvalidOperationException || e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is System.Security.SecurityException)) throw;
            Toast(T("failedTitle"),KbErrorText(e),"error");
        }
        RefreshSection();
    }
    void KbApplyMy() {
        if (KeysHeld != null || PadHeld != null || KbTrueKeysLock() != null) return;
        var store = KeybindProfiles.LoadSafe(home);
        if (store.my == null || (store.my.keys == null && store.my.pad == null)) { Toast(T("kbMyNone"),null,"info"); return; }
        KbCancelCapture();
        KbWrite(text => KeybindEditor.ApplySnapshotFull(text,store.my));
        Toast(T("kbMyApplied"),null,"success");
        RefreshSection();
    }
    void KbSaveProfile(string device,string rawName) {
        if (device == KeybindProfiles.Keyboard && KbTrueKeysLock() != null) return;
        string name = KeybindProfiles.CleanName(rawName);
        if (name == null) { Toast(T("failedTitle"),T("kbProfileBadName"),"error"); return; }
        try {
            string text = KbOverlayText();
            var snapshot = device == KeybindProfiles.Keyboard ? KeybindEditor.SnapshotKeyboard(text) : KeybindEditor.SnapshotGamepad(text);
            var saved = KeybindProfiles.SaveProfile(home,device,name,snapshot);
            if (device == KeybindProfiles.Keyboard) { kbPickKb = saved.id; kbNameKb = ""; } else { kbPickPad = saved.id; kbNamePad = ""; }
            Toast(T("kbProfileSaved",saved.name),null,"success");
        } catch (Exception e) {
            if (!(e is InvalidDataException || e is InvalidOperationException || e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is System.Security.SecurityException)) throw;
            Toast(T("failedTitle"),KbErrorText(e),"error");
        }
        RefreshSection();
    }
    void KbApplyProfile(string device,string id) {
        var store = KeybindProfiles.LoadSafe(home);
        var profile = KeybindProfiles.Find(store,device,id);
        if (profile == null) { Toast(T("kbProfileGone"),null,"info"); return; }
        if ((device == KeybindProfiles.Keyboard ? (KeysHeld ?? KbTrueKeysLock()) : PadHeld) != null) return;
        KbCancelCapture();
        KbWrite(text => device == KeybindProfiles.Keyboard ? KeybindEditor.ApplySnapshotKeyboard(text,profile.data) : KeybindEditor.ApplySnapshotGamepad(text,profile.data));
        Toast(T("kbProfileApplied",profile.name),null,"success");
        RefreshSection();
    }
    void KbAskDelete(string device,string id) {
        var store = KeybindProfiles.LoadSafe(home);
        var profile = KeybindProfiles.Find(store,device,id);
        if (profile == null) { Toast(T("kbProfileGone"),null,"info"); return; }
        Ask(T("kbDeleteTitle",profile.name),T("kbDeleteBody"),T("kbProfileDeleteDo"),delegate {
            try {
                bool removed = KeybindProfiles.DeleteProfile(home,device,id);
                if (removed) {
                    if (device == KeybindProfiles.Keyboard && kbPickKb == id) kbPickKb = null;
                    if (device == KeybindProfiles.Gamepad && kbPickPad == id) kbPickPad = null;
                }
                Toast(removed ? T("kbProfileDeleted",profile.name) : T("kbProfileGone"),null,removed ? "success" : "info");
            } catch (Exception e) {
                if (!(e is InvalidDataException || e is InvalidOperationException || e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is System.Security.SecurityException)) throw;
                Toast(T("failedTitle"),KbErrorText(e),"error");
            }
            KbCancelCapture();
            RefreshSection();
        });
    }
    void KbAskReset(string device) {
        if ((device == KeybindProfiles.Keyboard ? (KeysHeld ?? KbTrueKeysLock()) : PadHeld) != null) return;
        Ask(T("kbResetAskTitle",KbDeviceLabel(device)),T("kbResetAskBody"),T("kbResetDo"),delegate {
            KbCancelCapture();
            KbWrite(text => device == KeybindProfiles.Keyboard ? KeybindEditor.ResetKeyboard(text) : KeybindEditor.ResetGamepad(text));
            Toast(T("kbResetDone"),null,"success");
            RefreshSection();
        });
    }
    void KbApplyPad(int padContext,int console,int physical) {
        if (PadHeld != null) return;
        KbWrite(text => KeybindEditor.ApplyPadSelection(text,padContext,console,physical));
        RefreshSection();
    }
    void KbApplyLayout(int layout) {
        if (layout < 0 || layout > 1 || KeysHeld != null || KbTrueKeysLock() != null) return;
        KbCancelCapture();
        KbWrite(text => GameMenu.WithLayout(text,layout));
        RefreshSection();
    }
    void KbSetPadMenuOpen(int way) {
        if (PadHeld != null) return;
        KbWrite(text => GameMenu.WithPadMenuOpen(text,way));
        RefreshSection();
    }
    void KbSetField(string section,string name,string value) {
        KbCancelCapture();
        KbWrite(text => GameMenu.WithSectionField(text,section,name,value));
        RefreshSection();
    }
}
}
