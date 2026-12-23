// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static string SteamProgram {
        get {
            string own = Path.Combine(Product.Base,"coroq-desktop.exe");
            return File.Exists(own) ? own : System.Reflection.Assembly.GetExecutingAssembly().Location;
        }
    }
    MenuEntry SteamEntry(GameEntry g) {
        string root = demo ? null : Steam.Root();
        if (!demo && root == null) return null;
        int added = 0;
        if (!demo) try { added = Steam.Count(root,SteamProgram,g.path); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return new MenuEntry("square-play",T(added > 0 ? "steamRemove" : "steamAdd"),delegate { if (!demo) SteamChange(g,root,added == 0); }) { Off = playing ? T("whilePlaying") : null };
    }
    IEnumerable<MenuEntry> ShortcutEntries(GameEntry g) {
        foreach (string where in new[]{GameShortcut.Desktop,GameShortcut.Start}) {
            string w = where;
            bool there = false;
            if (!demo) try { there = GameShortcut.Exists(w,g.Title,SteamProgram,g.path); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            bool desktop = w == GameShortcut.Desktop;
            string key = desktop ? (there ? "shortcutDesktopRemove" : "shortcutDesktopAdd") : (there ? "shortcutStartRemove" : "shortcutStartAdd");
            yield return new MenuEntry(desktop ? "app-window" : "rocket",T(key),delegate { if (!demo) ShortcutChange(g,w,!there); });
        }
    }
    void ShortcutChange(GameEntry g,string where,bool add) {
        string program = SteamProgram, title = g.Title;
        bool desktop = where == GameShortcut.Desktop;
        if (add) {
            GamePackage package = null;
            try { package = GamePackage.Read(Installation.Select(g.path).Root); } catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; }
            string icon = null;
            try { icon = GameShortcut.Icon(package,Path.Combine(home,"shortcuts"),GameShortcut.Key(g.path)); }
            catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            bool written = false;
            Files.Into(GameShortcut.Folder(where),() => { written = GameShortcut.Write(where,title,program,g.path,icon); });
            if (!written) { Toast(T("shortcutTaken",GameShortcut.FileName(title)),null,"error"); return; }
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Shortcut: " + (desktop ? "desktop" : "Start menu") + " shortcut written for " + title);
            Toast(T(desktop ? "shortcutDesktopAdded" : "shortcutStartAdded"),null,"success");
        } else {
            GameShortcut.Remove(where,title,program,g.path);
            Toast(T("shortcutRemoved"),null,"success");
        }
        RenderPage(false);
    }
    void SteamChange(GameEntry g,string root,bool add) {
        if (Steam.Users(root).Count == 0) { Toast(T("steamNoUser"),T("steamNoUserBody"),"error"); return; }
        Action change = delegate {
            int done = 0; bool closed = true;
            GamePackage package = null;
            try { package = GamePackage.Read(Installation.Select(g.path).Root); } catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; }
            string program = SteamProgram, name = g.Title;
            Work(() => Task.Run(delegate {
                closed = Steam.Shutdown(root);
                if (!closed) return;
                done = add ? Steam.Add(root,program,g.path,name,package) : Steam.Remove(root,program,g.path,name);
            }),T("busy"),null,delegate {
                if (!closed) Toast(T("steamCloseFailed"),null,"error");
                else if (add) Toast(done > 1 ? T("steamAddedMany",done) : T("steamAdded"),T("steamAddedBody"),"success");
                else Toast(T("steamRemoved"),null,"success");
                RenderPage(false);
            });
        };
        if (Steam.Running()) Ask(T("steamClose"),T("steamCloseBody"),T(add ? "steamCloseAndAdd" : "steamCloseAndRemove"),change);
        else change();
    }

    bool closeAfterPlay;
    internal void PlayFromSteam(string path) {
        closeAfterPlay = true;
        OpenArgument(path);
    }
    void SteamRequested() {
        string request = Path.Combine(home,Product.SteamRequest);
        if (!File.Exists(request)) return;
        if (working) return;
        try { File.Delete(request); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        if (warmGame != null) { if (warmGame == autoWarm || warmGame == bgWarm) StopForClose(); return; }
        Close();
    }
}
}
