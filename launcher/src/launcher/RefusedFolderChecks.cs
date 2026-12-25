// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static void Refusing(string folder,bool on) {
        var rule = new FileSystemAccessRule(WindowsIdentity.GetCurrent().User,FileSystemRights.CreateFiles | FileSystemRights.CreateDirectories,AccessControlType.Deny);
        var rights = Directory.GetAccessControl(folder);
        if (on) rights.AddAccessRule(rule); else rights.RemoveAccessRule(rule);
        Directory.SetAccessControl(folder,rights);
    }
    internal static void RefusedFolderChecks(string root,string home) {
        UiContext(); Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("refusedFolder: " + what); };
        string closed = Directory.CreateDirectory(Path.Combine(root,"Desktop")).FullName, open = Directory.CreateDirectory(Path.Combine(root,"open")).FullName;
        Func<string,Action,Exception> thrown = (folder,write) => { try { Files.Into(folder,write); return null; } catch (Exception e) { return e; } };
        Func<string,Action> writing = file => () => File.WriteAllText(file,"x");
        need(thrown(open,writing(Path.Combine(open,"kept"))) == null && File.Exists(Path.Combine(open,"kept")),"a folder that takes the file");
        var other = new IOException("another reason");
        need(ReferenceEquals(thrown(open,() => { throw other; }),other),"a folder that can be written is not blamed");
        using (File.Open(Path.Combine(open,"kept"),FileMode.Open,FileAccess.Read,FileShare.Read)) {
            var held = thrown(open,writing(Path.Combine(open,"kept")));
            need(held is IOException && Files.Busy(held),"a file held by another program: " + held);
        }
        string denied = new System.ComponentModel.Win32Exception(5).Message.Trim().TrimEnd('.');
        need(Files.Refusal(new FileNotFoundException("x"),open) == denied && Files.Refusal(new UnauthorizedAccessException("x"),open) == denied,"what Windows says of a protected folder");
        need(Files.Refusal(new IOException("no such drive."),Path.Combine(root,"away")) == "no such drive","another reason is told as it is");
        Refusing(closed,true);
        try {
            var full = new IOException("full",unchecked((int)0x80070070));
            need(ReferenceEquals(thrown(closed,() => { throw full; }),full),"a full drive stays a full drive");
            var said = thrown(closed,writing(Path.Combine(closed,"new"))) as Problem;
            need(said != null && said.Message == "folderRefused" && (string)said.Args[0] == Product.Shown(closed) && (string)said.Args[1] == denied,"a protected folder is named: " + said);

            string title = Path.Combine(Directory.CreateDirectory(Path.Combine(root,"title")).FullName,"title.exe");
            File.WriteAllText(title,"a stand-in, not a title");
            foreach (string code in Locale.Codes) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = code },false) { view = new Size(1280,800) };
                var game = new GameEntry { path = title, title = "Title" }; shell.prefs.library.Add(game);
                shell.Go("library"); shell.Lay();
                string sentence = shell.T("folderRefused",Product.Shown(closed),denied);
                GameShortcut.FolderProbe = where => closed;
                try { shell.Guard(delegate { shell.ShortcutChange(game,GameShortcut.Desktop,true); }); } finally { GameShortcut.FolderProbe = null; }
                shell.Lay();
                need(LogicalTexts(shell.toastHost).Any(t => t == sentence),code + ", a shortcut on a protected Desktop: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
                if (code != "en") continue;
                shell.hardware = Hardware.Sample();
                var result = new StackPanel(); var save = new Button();
                shell.SaveReport(closed,new Diagnostics.Parts(),save,result,null);
                Pump(() => save.IsEnabled,20000);
                need(LogicalTexts(result).SequenceEqual(new[]{ sentence }),"a report in a protected folder: " + String.Join(" | ",LogicalTexts(result)));
            }
        } finally { Refusing(closed,false); }
        need(!Directory.EnumerateFileSystemEntries(closed).Any(),"nothing left in the protected folder");
        {
            string title = Path.Combine(root,"title","title.exe"), links = Directory.CreateDirectory(Path.Combine(root,"links")).FullName;
            var iconShell = new Shell(home,new Preferences { onboarded = true, language = "en" },false) { view = new Size(1280,800) };
            var iconGame = new GameEntry { path = title, title = "Title" }; iconShell.prefs.library.Add(iconGame);
            iconShell.Go("library"); iconShell.Lay();
            GameShortcut.FolderProbe = where => links;
            try { iconShell.Guard(delegate { iconShell.ShortcutChange(iconGame,GameShortcut.Desktop,true); }); } finally { GameShortcut.FolderProbe = null; }
            string link = Path.Combine(links,GameShortcut.FileName("Title")), icon = Path.Combine(home,"shortcuts",GameShortcut.Key(title) + ".ico");
            need(File.Exists(link) && GameShortcut.IconOf(link) == icon && File.Exists(icon) && new FileInfo(icon).Length == 76630,
                "the desktop shortcut points at the published 76,630-byte VI game icon (" + GameShortcut.IconOf(link) + ")");
            iconShell.Close();
        }
        string profile = Environment.GetEnvironmentVariable("USERPROFILE"), asked = Environment.GetEnvironmentVariable("COROQ_SCREENSHOTS"), gone = Path.Combine(root,"gone");
        Environment.SetEnvironmentVariable("USERPROFILE",gone); Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",null);
        try {
            string desktop = GameShortcut.Folder(GameShortcut.Desktop), pictures = ScreenshotsFolder(), game = Path.Combine(root,"title","title.exe");
            need(Path.IsPathRooted(pictures) && Path.GetFileName(pictures) == "Indica","a Pictures folder that is gone keeps its place: " + pictures);
            need(Path.IsPathRooted(desktop),"a Desktop that is gone keeps its place: " + desktop);
            if (Files.Within(desktop,gone)) {
                need(!Directory.Exists(gone) && GameShortcut.Write(GameShortcut.Desktop,"Title",SteamProgram,game,null)
                    && GameShortcut.Exists(GameShortcut.Desktop,"Title",SteamProgram,game),"a shortcut makes the Desktop again");
            }
        } finally { Environment.SetEnvironmentVariable("USERPROFILE",profile); Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",asked); }
        Console.WriteLine("refusedFolder: a folder that Windows protects is named, with what to do, in every language; any other reason stays itself");
    }
}
}
