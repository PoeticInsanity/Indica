// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Threading;

namespace Coroq {
internal static class HeldFolderChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("heldFolder: " + what); }
    static FileStream Hold(string file) { return new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Read); }
    static string Put(string file,string text) {
        Directory.CreateDirectory(Path.GetDirectoryName(file));
        File.WriteAllText(file,text);
        return file;
    }
    static void Briefly(string file,int milliseconds) {
        var held = Hold(file);
        new Thread(() => { Thread.Sleep(milliseconds); held.Dispose(); }).Start();
    }

    sealed class Place {
        internal readonly string Root, Home, History, Copy;
        internal readonly Preferences P;
        internal Place(string root,string name) {
            Root = Path.Combine(root,name); Home = Path.Combine(Root,"home"); History = Path.Combine(Home,"snapshots");
            P = new Preferences { data = Path.Combine(Root,"data"), cache = Path.Combine(Root,"cache") };
            Put(Path.Combine(P.data,"save"),"copied");
            Copy = Archives.Write(P.data,History,"abc","manual","sample");
            Put(Path.Combine(P.data,"save"),"now");
        }
        internal string Save { get { string file = Path.Combine(P.ActiveData,"save"); return File.Exists(file) ? File.ReadAllText(file) : null; } }
        internal int Left { get { return Directory.GetDirectories(Path.GetDirectoryName(P.ActiveData),".indica-*").Length + Directory.GetFiles(History,"replacement*").Length; } }
        internal Archives.Replacement Note(string file,string token = null) {
            var note = new Archives.Replacement { destination = P.ActiveData, token = token ?? Guid.NewGuid().ToString("N") };
            Put(Path.Combine(History,file.Replace("*",note.token)),Files.Json.Serialize(note));
            return note;
        }
        internal void Opens() { Archives.Recover(P.ActiveData,History); }
    }

    static void Removal(string root) {
        string folder = Path.Combine(root,"removal"), save = Path.Combine(folder,"a","save"), other = Path.Combine(folder,"b","other");
        Put(save,"x"); Put(other,"x");
        File.SetAttributes(save,FileAttributes.ReadOnly);
        File.SetAttributes(Path.GetDirectoryName(other),FileAttributes.Directory | FileAttributes.ReadOnly);
        Files.RemoveTree(folder);
        Need(!Directory.Exists(folder),"a read-only file and a read-only folder go with the others");
        Put(save,"x"); Put(other,"x");
        File.SetAttributes(other,FileAttributes.ReadOnly);
        bool refused = false;
        using (Hold(save)) try { Files.RemoveTree(folder); } catch (IOException) { refused = true; }
        Need(refused && File.Exists(save),"a file in use stays, and the caller knows");
        Files.RemoveTree(folder);
        Need(!Directory.Exists(folder),"the folder goes once its file is free");
        Put(save,"x"); Put(other,"x");
        Briefly(save,300);
        Files.RemoveTree(folder);
        Need(!Directory.Exists(folder),"a file in use for a moment does not keep the folder");
        Put(save,"x"); Put(other,"x");
        var whole = Files.RemoveWhole;
        Files.RemoveWhole = path => { throw new IOException("not empty",unchecked((int)0x80070091)); };
        try { Files.RemoveTree(folder); } finally { Files.RemoveWhole = whole; }
        Need(!Directory.Exists(folder),"a folder that Windows does not empty goes one file at a time");
    }

    static void Opening(string root) {
        var at = new Place(root,"opening");
        string old = Put(Path.Combine(at.Note(Archives.MarkerFile,new string('0',32)).Previous,"save"),"before");
        using (Hold(old)) {
            at.Opens();
            Need(at.Save == "now" && File.Exists(old),"the launcher opens while a program still reads the saves that were replaced");
            string moved = Path.Combine(at.Root,"moved");
            Directory.Move(at.P.data,moved); at.P.data = moved;
            at.Opens();
            Need(at.Save == "now" && File.Exists(old),"it opens too once the saves have another folder");
            Archives.Restore(at.Copy,at.P,at.History,"def");
            Need(at.Save == "copied" && File.Exists(old) && at.Left == 2,"a copy can be restored in the meantime, and leaves nothing of its own");
        }
        at.Opens();
        Need(at.Save == "copied" && at.Left == 0,"the next start deletes them");
        foreach (string damaged in new[]{"null","{","{\"token\":\"0\"}","{\"destination\":\"\",\"token\":\"" + Guid.NewGuid().ToString("N") + "\"}"}) {
            string note = Put(Path.Combine(at.History,"replacement-damaged.json"),damaged);
            at.Opens();
            Need(at.Save == "copied","a damaged note keeps nothing closed: " + damaged);
            File.Delete(note);
        }

        var second = PlayerProfiles.Create(at.P,at.Home,"Second",PlayerProfiles.Player,null,null,DateTime.UtcNow);
        at.P.profile = second.id;
        string history = PlayerProfiles.HistoryIn(second), left = Path.Combine(second.folder,".indica-" + Guid.NewGuid().ToString("N") + ".previous");
        Put(Path.Combine(history,Archives.MarkerFile),Files.Json.Serialize(new Archives.Replacement { destination = PlayerProfiles.DataIn(second),
            token = Path.GetFileNameWithoutExtension(left).Substring(".indica-".Length) }));
        using (Hold(Put(Path.Combine(left,"save"),"before"))) PlayerProfiles.Recover(at.P,at.Home);
        Need(at.P.profile == second.id && at.P.ProfileIssue == null && Directory.Exists(left),"a player's profile stays the one in use");
        PlayerProfiles.Recover(at.P,at.Home);
        Need(!Directory.Exists(left) && Directory.GetFiles(history,"replacement*").Length == 0,"its folder goes too");
    }

    static void Interrupted(string root) {
        var at = new Place(root,"interrupted");
        Put(Path.Combine(at.Note(Archives.LeftFiles).Incoming,"half"),"x");
        at.Opens();
        Need(at.Save == "now" && at.Left == 0,"stopped while a copy was unpacked: the saves as they were, nothing left");
        var note = at.Note(Archives.MarkerFile);
        Put(Path.Combine(note.Incoming,"save"),"copied");
        Directory.Move(at.P.data,note.Previous);
        Briefly(Path.Combine(note.Previous,"save"),600);
        at.Opens();
        Need(at.Save == "now" && at.Left == 0,"stopped between the two moves, a file in use for a moment: the saves are back");
        string damaged = Path.Combine(at.Root,"damaged.zip");
        File.WriteAllBytes(damaged,File.ReadAllBytes(at.Copy).Take(200).ToArray());
        bool refused = false;
        try { Archives.Restore(damaged,at.P,at.History,"def"); } catch (Exception e) { if (!(e is Problem || e is InvalidDataException)) throw; refused = true; }
        Need(refused && at.Save == "now" && at.Left == 0,"a damaged copy: refused, nothing left");
    }

    static void Refuse(string folder,bool on) {
        var rights = Directory.GetAccessControl(folder);
        var rule = new FileSystemAccessRule(WindowsIdentity.GetCurrent().User,FileSystemRights.Delete | FileSystemRights.DeleteSubdirectoriesAndFiles,
            InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit,PropagationFlags.None,AccessControlType.Deny);
        if (on) rights.AddAccessRule(rule); else rights.RemoveAccessRule(rule);
        Directory.SetAccessControl(folder,rights);
    }
    static void Replacing(string root) {
        var at = new Place(root,"replacing");
        File.SetAttributes(Path.Combine(at.P.data,"save"),FileAttributes.ReadOnly);
        Archives.Restore(at.Copy,at.P,at.History,"def");
        Need(at.Save == "copied" && at.Left == 0,"a copy takes the place of a read-only save");
        File.SetAttributes(Path.Combine(at.P.data,"save"),FileAttributes.ReadOnly);
        Archives.ClearData(at.P,at.History,"def");
        Need(at.Save == null && Directory.Exists(at.P.data) && at.Left == 0,"a read-only save is deleted when the player asks");
        Put(Path.Combine(at.P.data,"title","kept"),"x");
        Refuse(Path.Combine(at.P.data,"title"),true);
        Func<string> aside = () => Directory.GetDirectories(at.Root,".indica-*").Select(folder => Path.Combine(folder,"title")).FirstOrDefault(folder => File.Exists(Path.Combine(folder,"kept")));
        try {
            Archives.Restore(at.Copy,at.P,at.History,"def");
            Need(at.Save == "copied" && aside() != null,"a copy is restored even when Windows keeps the former saves");
            at.Opens();
            Need(at.Save == "copied" && aside() != null,"the launcher opens after that");
        } finally { Refuse(aside() ?? Path.Combine(at.P.data,"title"),false); }
        at.Opens();
        Need(at.Save == "copied" && at.Left == 0,"they go once Windows lets them");
    }

    static void Read(string root) {
        var at = new Place(root,"read");
        string save = Path.Combine(at.P.data,"save");
        Briefly(save,700);
        Archives.Restore(at.Copy,at.P,at.History,"def");
        Need(at.Save == "copied" && at.Left == 0,"saves read for a moment: waited for");
        Put(save,"now");
        int tries = Updater.LockedRetries;
        Exception refused = null;
        Updater.LockedRetries = 2;
        try { using (Hold(save)) try { Archives.Restore(at.Copy,at.P,at.History,"def"); } catch (IOException e) { refused = e; } }
        finally { Updater.LockedRetries = tries; }
        Need(refused != null && Files.Busy(refused) && refused.Message.Contains(save) && at.Save == "now" && at.Left == 0,"saves read all along: refused, the file named, the saves as they were: " + refused);
    }

    internal static FileStream Kept;
    internal static void Inside(string suite,string root) {
        string file = Put(Path.Combine(root,"open"),"x");
        if (suite == "heldFolderLeft") Kept = Hold(file); else Briefly(file,200);
        if (suite == "heldFolderThrown") throw new InvalidOperationException("a check that fails");
    }
    static void Ending(string root) {
        foreach (string suite in new[]{"heldFolderBrief","heldFolderThrown","heldFolderLeft"}) {
            string temp = Directory.CreateDirectory(Path.Combine(root,suite,"temp")).FullName;
            var start = new ProcessStartInfo(typeof(Shell).Assembly.Location,"--self-test " + suite) {
                UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true };
            start.EnvironmentVariables["TMP"] = temp; start.EnvironmentVariables["TEMP"] = temp;
            start.EnvironmentVariables["COROQ_PROFILE_DIR"] = Directory.CreateDirectory(Path.Combine(root,suite,"profile")).FullName;
            start.EnvironmentVariables["COROQ_TEST_HEADLESS"] = "1";
            using (var child = Process.Start(start)) {
                var output = child.StandardOutput.ReadToEndAsync(); var error = child.StandardError.ReadToEndAsync();
                if (!child.WaitForExit(120000)) { child.Kill(); child.WaitForExit(); throw new TimeoutException(suite); }
                output.Wait();
                bool said = error.Result.Contains("could not be deleted"), threw = error.Result.Contains("a check that fails");
                int left = Directory.GetDirectories(temp,".indica-*").Length;
                string seen = suite + ": exit " + child.ExitCode + ", " + left + " left, " + error.Result.Trim();
                Need(child.ExitCode == (suite == "heldFolderBrief" ? 0 : 1),seen);
                Need(threw == (suite == "heldFolderThrown") && said == (suite == "heldFolderLeft") && left == (said ? 1 : 0),seen);
            }
        }
    }

    internal static void Run(string root) {
        Removal(root); Opening(root); Interrupted(root); Replacing(root); Read(root); Ending(root);
        Console.WriteLine("heldFolder: folders in use or read-only, at the start of the launcher, around replaced saves and at the end of a test OK");
    }
}
}
