// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    string history { get { return PlayerProfiles.HistoryOf(prefs,home); } }

    ListBox profilesList;

    sealed class ProfileLine {
        internal string Id, Name, Detail;
        internal bool InUse;
        internal PlayerProfile Profile;
    }
    List<PlayerProfile> ProfilesShown { get { return demo ? DemoProfiles() : prefs.profiles ?? new List<PlayerProfile>(); } }
    string ProfileInUseId { get { return demo ? PlayerProfiles.DefaultId : PlayerProfiles.IdOf(PlayerProfiles.InUse(prefs)); } }
    string ProfileName(PlayerProfile x) { return x == null ? T("profileMain") : x.name; }

    void ProfilesPane(Panel parent) {
        var actions = new StackPanel { Orientation = Orientation.Horizontal };
        var create = PaneLink(T("createNew"),NewProfile,null);
        AutomationProperties.SetName(create,T("profileNewTitle"));
        WhilePlaying(create);
        create.Margin = new Thickness(0,-3,8,-3);
        actions.Children.Add(create);
        var coroq = PaneLink(T("coroqImport"),AskCoroqImport,null);
        AutomationProperties.SetName(coroq,T("coroqImport"));
        WhilePlaying(coroq);
        actions.Children.Add(coroq);
        var body = Pane(parent,T("profiles"),actions);
        profilesList = SaveList(T("profiles"),SelectionMode.Single);
        profilesList.KeyDown += (s,e) => { if (e.Key == Key.Delete) { e.Handled = true; Guard(delegate { DeleteProfile(SelectedProfile()); }); } };
        body.Children.Add(profilesList);
        FillProfiles();
    }
    void FillProfiles() {
        if (profilesList == null) return;
        var selected = SelectedProfile();
        string inUse = ProfileInUseId;
        var lines = new List<ProfileLine> { new ProfileLine { Id = PlayerProfiles.DefaultId, Name = T("profileMain"), InUse = inUse == PlayerProfiles.DefaultId } };
        foreach (var x in ProfilesShown) {
            var born = DateTimeOffset.FromUnixTimeSeconds(x.created).ToLocalTime();
            string created = locale.Day(born.DateTime,Now.ToLocalTime());
            lines.Add(new ProfileLine { Id = x.id, Name = x.name, Profile = x, InUse = x.id == inUse, Detail = x.kind == PlayerProfiles.Start ? T("profileStartKind") : T("profileMadeOn",created) });
        }
        profilesList.Items.Clear();
        foreach (var line in lines) {
            var l = line;
            var item = SaveRow(line.Name,line.Detail,null,line,line.Profile == null ? null : (Func<MenuEntry[]>)(() => ProfileMenu(l)),T("profileUse"),
                line.InUse ? null : (Action)delegate { UseProfile(l); },line.InUse ? T("profileInUse") : null);
            profilesList.Items.Add(item);
            if (selected != null && line.Id == selected.Id) item.IsSelected = true;
        }
    }
    MenuEntry[] ProfileMenu(ProfileLine line) {
        return new[]{
            line.InUse ? null : new MenuEntry("check",T("profileUse"),delegate { UseProfile(line); }) { Off = BusyNow },
            new MenuEntry("file-text",T("profileRename"),delegate { RenameProfile(line); }),
            new MenuEntry("download",T("profileExport"),delegate { ExportProfile(line); }) {
                Off = SavesHeld() ? T("savesHeld") : line.Profile != null && line.Profile.kind == PlayerProfiles.Player ? BusyNow : T("profileBundleOnlyPlayer") },
            new MenuEntry("import",T("profileImport"),delegate { ImportProfile(); }) { Off = SavesHeld() ? T("savesHeld") : BusyNow },
            new MenuEntry("trash",T("profileDelete"),delegate { DeleteProfile(line); }) { Danger = true, Off = line.InUse ? T("profileBusy") : BusyNow } };
    }
    ProfileLine SelectedProfile() {
        var item = profilesList == null ? null : profilesList.SelectedItem as ListBoxItem;
        return item == null ? null : item.Tag as ProfileLine;
    }

    void UseProfile(ProfileLine line) {
        if (line.InUse) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        string leaving = ProfileName(demo ? null : PlayerProfiles.InUse(prefs));
        Ask(T("profileUseAsk",line.Name),T("profileUseBody",leaving),T("profileUse").TrimEnd('…'),delegate {
            if (demo) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            string id = line.Id;
            vramTrim = null;
            Work(() => QueueSettings(() => PlayerProfiles.Switch(prefs,home,id,BuildId,EngineRuns,DateTime.UtcNow)),T("busy"),null,null,T("profileSwitched",line.Name));
        });
    }

    void NewProfile() {
        var sheet = OpenSheet(T("profileNewTitle"));
        var name = SheetField(sheet.Body,T("profileName"),Presets.MostName,null);
        List<Presets.Preset> presets;
        try { presets = demo ? DemoPresets() : Presets.List(home); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; presets = new List<Presets.Preset>(); }
        int graphics = 0;
        if (presets.Count > 0) {
            var over = Words(T("profileGraphics"),13,18,P("Muted")); over.Margin = new Thickness(0,16,0,6); sheet.Body.Children.Add(over);
            var pick = Dropdown(T("profileGraphics"),new[]{T("profileGraphicsCurrent")}.Concat(presets.Select(p => p.Name)).ToArray(),0,i => { graphics = i; });
            pick.HorizontalAlignment = HorizontalAlignment.Stretch; sheet.Body.Children.Add(pick);
        }
        bool use = true;
        Entry(sheet.Body,T("profileUseNow"),Switch(T("profileUseNow"),true,true,on => { use = on; }),T("profileUseNowNote")).Host.Margin = new Thickness(-16,12,-10,0);
        var create = Btn(T("profileCreate"),delegate {
            string chosen = Presets.Clean(name.Text), preset = graphics > 0 ? presets[graphics - 1].Name : null;
            if (chosen == null) throw new Problem("profileNameEmpty");
            if (!demo && PlayerProfiles.Taken(prefs,chosen,null)) throw new Problem("profileNameTaken",chosen);
            if (use && SavesHeld()) throw new Problem("savesHeld");
            sheet.Close();
            if (demo) return;
            if (use) vramTrim = null;
            Work(() => QueueSettings(delegate {
                var made = PlayerProfiles.Create(prefs,home,chosen,PlayerProfiles.Player,null,preset,DateTime.UtcNow);
                if (use) PlayerProfiles.Switch(prefs,home,made.id,BuildId,EngineRuns,DateTime.UtcNow);
            }),T("busy"),null,null,T(use ? "profileSwitched" : "profileMade",chosen),duringGame: !use);
        },"Primary");
        sheet.Foot(Btn(T("cancel"),sheet.Close,"Ghost"),create);
    }
    void RenameProfile(ProfileLine line) {
        var sheet = OpenSheet(T("profileRenameTitle"),null,440);
        var name = SheetField(sheet.Body,T("profileName"),Presets.MostName,line.Name);
        name.SelectAll();
        sheet.Foot(Btn(T("cancel"),sheet.Close,"Ghost"),Btn(T("profileRenameDo"),delegate {
            string chosen = Presets.Clean(name.Text);
            if (chosen == null) throw new Problem("profileNameEmpty");
            if (!demo && PlayerProfiles.Taken(prefs,chosen,line.Id)) throw new Problem("profileNameTaken",chosen);
            sheet.Close();
            if (!demo && chosen != line.Name) Work(() => QueueSettings(() => PlayerProfiles.Rename(prefs,home,line.Id,chosen)),null,duringGame: true);
        },"Primary"));
    }
    void DeleteProfile(ProfileLine line) {
        if (line == null || line.Profile == null || line.InUse) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        Ask(T("profileDeleteAsk",line.Name),T("profileDeleteBody"),T("profileDeleteDo"),delegate {
            if (demo) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            string id = line.Id;
            Work(() => QueueSettings(delegate { PlayerProfiles.Remove(prefs,home,id,BuildId,EngineRuns); }),T("busy"),null,null,T("profileDeleted",line.Name));
        },true);
    }

    void ExportProfile(ProfileLine line) {
        if (demo || line == null || line.Profile == null) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        if (!String.Equals(line.Profile.kind,PlayerProfiles.Player,StringComparison.Ordinal)) throw new Problem("profileBundleOnlyPlayer");
        string id = line.Id, name = line.Name;
        Ask(T("profileExportAsk",name),T("profileExportBody"),T("profileExportDo"),delegate {
            if (SavesHeld()) throw new Problem("savesHeld");
            string target = AskZip(T("profileExport"),ProfileBundle.SuggestedFileName(name));
            if (target == null) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            Work(() => Task.Run(() => ProfileBundle.Export(prefs,home,id,target,EngineRuns)),T("busy"),null,null,T("profileExported",name));
        });
    }
    void AskCoroqImport() {
        if (demo) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        Ask(T("coroqImportAsk"),T("coroqImportBody"),T("coroqImportDo"),delegate {
            if (SavesHeld()) throw new Problem("savesHeld");
            string folder = FolderPicker.Show(this,T("coroqImportPick"),null);
            if (folder == null) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            SavesStep(() => CoroqImport.Plan(folder,prefs,home),delegate(object result) { ShowCoroqPlan((CoroqImportPlan)result); });
        });
    }
    void ShowCoroqPlan(CoroqImportPlan plan) {
        if (SavesHeld()) { Toast(T("savesHeld"),null,"info"); return; }
        string skipped = plan.Excluded.Count == 0 ? T("coroqImportNothingSkipped") :
            String.Join(T("listComma"),plan.Excluded.GroupBy(e => e.Reason).OrderByDescending(g => g.Count()).ThenBy(g => g.Key,StringComparer.Ordinal)
                .Select(g => T("coroqSkip." + g.Key,g.Count())).ToArray());
        string body = T("coroqImportPreviewBody",plan.Saves.Count,plan.Storage.Count,Size(plan.Bytes),plan.Excluded.Count,skipped);
        Ask(T("coroqImportPreviewTitle"),body,T("coroqImportApply"),delegate {
            if (SavesHeld()) throw new Problem("savesHeld");
            string made = null;
            Work(() => QueueSettings(delegate {
                if (SavesHeld()) throw new Problem("savesHeld");
                var created = CoroqImport.Import(plan,prefs,home,BuildId,EngineRuns);
                made = created.name;
            }),null,null,delegate { if (made != null) Toast(T("coroqImportDone",made),null,"success"); });
        });
    }
    void ImportProfile() {
        if (demo) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        Ask(T("profileImportAsk"),T("profileImportBody"),T("profileImportDo"),delegate {
            if (SavesHeld()) throw new Problem("savesHeld");
            var open = new Microsoft.Win32.OpenFileDialog { Filter = T("profileBundleFilter") + " (*.zip)|*.zip", CheckFileExists = true, Multiselect = false, Title = T("profileImport").TrimEnd('…') };
            if (open.ShowDialog(this) != true) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            string path = open.FileName, made = null;
            Work(() => QueueSettings(delegate {
                var created = ProfileBundle.Import(prefs,home,path,EngineRuns);
                made = created.name;
            }),null,null,delegate { if (made != null) Toast(T("profileImported",made),null,"success"); });
        });
    }

    List<PlayerProfile> DemoProfiles() {
        long day = 86400, now = new DateTimeOffset(Demo.Clock).ToUnixTimeSeconds();
        return new List<PlayerProfile> {
            new PlayerProfile { id = "4c1d9e07a2b3", name = "Second run", kind = PlayerProfiles.Player, created = now - 9 * day, folder = @"C:\Indica\profiles\4c1d9e07a2b3" },
            new PlayerProfile { id = "9f30b6c18d45", name = "Harbor at night", kind = PlayerProfiles.Start, point = "team-harbor-night", created = now - 2 * day,
                folder = @"C:\Indica\profiles\9f30b6c18d45" } };
    }
}
}
