using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class SetupWindow {
    readonly Installed personalCopy, sharedCopy;
    bool? chosenScope;

    internal static bool? ChooseCopy(string language,Payload payload,Installed user,Installed machine,
            Action<SetupWindow> present = null) {
        var dialog = new SetupWindow(language,payload,null,false,false,null,user,machine);
        if (present == null) dialog.ShowDialog();
        else present(dialog);
        return dialog.chosenScope;
    }

    void CopyChoices(StackPanel content,StackPanel buttons) {
        content.Children.Add(Heading(T("chooseTarget")));
        CopyChoice(content,"chooseMine",personalCopy);
        CopyChoice(content,"chooseEveryone",sharedCopy);
        var cancel = Btn(T("cancel"),Close);
        cancel.IsCancel = true;
        AddButton(buttons,cancel);
    }

    void CopyChoice(StackPanel content,string key,Installed copy) {
        var action = Btn(T(key),delegate {
            chosenScope = copy.AllUsers;
            Close();
        },"Button",copy.AllUsers ? "monitor-cog" : "folder");
        string path = SetupPlaces.Shown(copy.Location);
        AutomationProperties.SetHelpText(action,path);
        Row(Card(content),null,Readout(path),action);
    }

    static bool CanRetarget { get { return Environment.GetEnvironmentVariable("COROQ_SETUP_RETARGET") != "0"; } }
    SetupTarget Selection() {
        return new SetupTarget { AllUsers = allUsers, Folder = folder, Existing = installed };
    }
    void SelectTarget(bool shared,string path) {
        var next = SetupTarget.Select(shared,path,Installed.Find(false),Installed.Find(true));
        if (!Selection().SameOperation(next)) {
            string act = next.Existing == null ? "install" : next.Existing.Version == Version ? "reinstall" : "update";
            string prompt = T(act + "Ask",Version,next.Existing == null ? null : next.Existing.Version) + "\n" + SetupPlaces.Shown(next.Folder) + "\n" + T(next.AllUsers ? "allUsersHint" : "perUserHint");
            var ask = GlassDialog.Words.Of(prompt,T(act),T("cancel"));
            ask.SafeDefault = true;
            if (!GlassDialog.Show(this,dark,GlassDialog.Tone.Question,ask)) {
                Show("welcome",false);
                return;
            }
        }
        installed = next.Existing;
        allUsers = next.AllUsers;
        folder = next.Folder;
        Show("welcome",false);
    }
    void Welcome(StackPanel content,StackPanel buttons) {
        content.Children.Add(Heading(T(installed == null ? "welcomeTitle" : installed.Version == Version ? "reinstallTitle" : "updateTitle")));
        string line = installed != null ? T("updateLine",installed.Version,Version) : T("welcomeLine",Version);
        var l = Hints.Mark(Text(line,Pt("body"),P("Muted"))); l.Margin = new Thickness(0,8,0,0); content.Children.Add(l);
        var law = Hints.Mark(Text(T("noGame"),Pt("detail"),P("Muted"))); law.Margin = new Thickness(0,4,0,0);
        content.Children.Add(law);
        var licence = Card(content);
        var toggle = Btn(licenseOpen ? T("licenseHide") : T("licenseFull"),delegate { licenseOpen = !licenseOpen; Show("welcome",false); },"ButtonSmall",licenseOpen ? "chevron-up" : "scroll-text");
        TextBox full = null;
        if (licenseOpen) {
            full = new TextBox { Style = S("FieldStyle"), Text = Gpl(), Foreground = P("Ink"), Height = 150, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Margin = new Thickness(0,12,0,0) };
            AutomationProperties.SetName(full,T("licenseTitle"));
        }
        Row(licence,T("licenseTitle"),Hint(T("licenseSummary")),toggle,full);
        var where = Card(content);
        var change = Btn(T("change"),delegate {
            string chosen = FolderPicker.Show(this,T("folderPick"),Directory.Exists(folder) ? folder : System.IO.Path.GetDirectoryName(folder));
            if (chosen == null) return;
            SelectTarget(allUsers,System.IO.Path.GetFileName(chosen.TrimEnd('\\')).Equals("Coroq",StringComparison.OrdinalIgnoreCase) ? chosen.TrimEnd('\\') : System.IO.Path.Combine(chosen,"Coroq"));
        },"ButtonSmall","folder-open");
        change.IsEnabled = installed == null && CanRetarget;
        long need = payload != null ? payload.installed_bytes : 0, free = SetupPlaces.Free(folder);
        TextBlock space = null;
        if (need > 0) {
            bool short_ = free >= 0 && free < need + (64L << 20);
            space = Text(short_ ? T("noSpace",System.IO.Path.GetPathRoot(folder),SetupPlaces.Size(need,text.Culture),SetupPlaces.Size(free,text.Culture))
                                : T("space",SetupPlaces.Size(need,text.Culture),free >= 0 ? SetupPlaces.Size(free,text.Culture) : "?"),Pt("detail"),short_ ? P("Danger") : P("Muted"));
            space.Margin = new Thickness(0,4,0,0);
        }
        Row(where,T("folderTitle"),Readout(SetupPlaces.Shown(folder)),change,space);
        var check = new CheckBox { Style = S("Switch"), IsChecked = allUsers, IsEnabled = CanRetarget };
        AutomationProperties.SetName(check,T("allUsers"));
        check.Checked += delegate { Guard(delegate { SelectTarget(true,null); }); };
        check.Unchecked += delegate { Guard(delegate { SelectTarget(false,null); }); };
        Row(where,T("allUsers"),Hint(T(allUsers ? "allUsersHint" : "perUserHint")),check);
        if (payload == null) { var none = Text(T("noPayload"),Pt("detail"),P("Amber")); none.Margin = new Thickness(0,16,0,0); content.Children.Add(none); }
        int build = Capturing ? 26100 : SetupPlaces.WindowsBuild;
        bool tooOld = build > 0 && build < SetupPlaces.MinimumBuild;
        if (tooOld) { var old = Text(T("windowsTooOld",build),Pt("detail"),P("Danger"),600); old.Margin = new Thickness(0,16,0,0); content.Children.Add(old); }
        AddButton(buttons,Btn(T("cancel"),delegate { Close(); }));
        var go = Main(T(installed != null ? (installed.Version == Version ? "reinstall" : "update") : "install"),
            "Coroq " + Version + (need > 0 ? ", " + SetupPlaces.Size(need,text.Culture) : ""),installed != null ? "refresh-cw" : "download",StartInstall);
        go.IsEnabled = payload != null && !tooOld;
        AddButton(buttons,go);
        if (!Capturing) Dispatcher.BeginInvoke(new Action(delegate { go.Focus(); }),DispatcherPriority.Input);
    }
    string Gpl() {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("LICENSE.txt"))
        using (var reader = new StreamReader(stream)) return reader.ReadToEnd();
    }
    void ApplyShortcuts() {
        if (Capturing || (desktop && startMenu)) return;
        try {
            var start = Selection().ShortcutWorker(!desktop,!startMenu);
            if (start == null) SetupPlaces.RemoveShortcuts(!desktop,!startMenu,false);
            else Process.Start(start);
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.ComponentModel.Win32Exception)) throw; }
    }
}
}
