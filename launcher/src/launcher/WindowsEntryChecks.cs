// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;

namespace Coroq {
internal static class WindowsEntryChecks {
    const string Older = "{15AF9981-CE1E-4BA8-A53F-A7C48E052380}_is1", Tool = "{5C0E4C0B-6C1B-4E0B-8F0A-0A2B5C1D7E11}_is1";
    const int AllAccess = 0xF003F;
    [DllImport("advapi32.dll",CharSet = CharSet.Unicode)] static extern int RegLoadAppKeyW(string file,out SafeRegistryHandle key,int access,int options,int reserved);

    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("windowsEntry: " + what); }
    static RegistryKey Hive(string file) {
        SafeRegistryHandle handle;
        int code = RegLoadAppKeyW(file,out handle,AllAccess,0,0);
        Need(code == 0,"a registry file of the test (" + code + ")");
        return RegistryKey.FromHandle(handle,RegistryView.Registry64);
    }
    static void Entry(RegistryKey scope,string name,string shown,string version,string folder,string setup = "IndicaSetup.exe") {
        using (var key = scope.CreateSubKey(WindowsEntry.List + "\\" + name)) {
            key.SetValue("DisplayName",shown); key.SetValue("DisplayVersion",version); key.SetValue("InstallLocation",folder + "\\");
            key.SetValue("UninstallString","\"" + Path.Combine(folder,setup) + "\" /uninstall /scope=user /target=\"" + folder + "\"");
        }
    }
    static string Version(RegistryKey scope,string name) {
        using (var key = scope.OpenSubKey(WindowsEntry.List + "\\" + name)) return key == null ? null : key.GetValue("DisplayVersion") as string;
    }
    internal static void Uninstaller(string folder,string number,string name,string program = "Indica") {
        var log = new byte[1000];
        Action<int,string> put = (at,text) => Encoding.ASCII.GetBytes(text).CopyTo(log,at);
        put(0,"Inno Setup Uninstall Log (b) 64-bit"); put(64,name.Substring(0,name.Length - 4)); put(192,program);
        File.WriteAllBytes(Path.Combine(folder,number + ".dat"),log);
        File.WriteAllText(Path.Combine(folder,number + ".exe"),name);
        File.WriteAllText(Path.Combine(folder,number + ".msg"),name);
    }
    static string Holds(string folder) {
        return String.Join(" ",Directory.GetFiles(folder,"unins*.exe").OrderBy(f => f,StringComparer.Ordinal).Select(f =>
            Path.GetFileNameWithoutExtension(f) + ":" + (File.ReadAllText(f) == WindowsEntry.Own ? "ours" : File.ReadAllText(f) == Older ? "older" : "tool") +
            (File.Exists(Path.ChangeExtension(f,".dat")) && File.Exists(Path.ChangeExtension(f,".msg")) ? "" : " alone")));
    }

    internal static void Run(string root) {
        string folder = Path.Combine(root,"Joueur \u00e9t\u00e9","Indica"), elsewhere = Path.Combine(root,"ailleurs","Indica"), kelvaroq = Path.Combine(root,"Kelvaroq");
        foreach (string f in new[]{ folder,elsewhere,kelvaroq }) Directory.CreateDirectory(f);
        foreach (string f in new[]{ folder,elsewhere }) { File.WriteAllText(Path.Combine(f,"Indica.exe"),"launcher"); File.WriteAllText(Path.Combine(f,"indica-files.json"),"{\"files\":[]}"); }
        using (var user = Hive(Path.Combine(root,"user.dat")))
        using (var machine = Hive(Path.Combine(root,"machine.dat"))) {
            var said = new List<string>();
            Func<string,string,string> follow = (where,version) => {
                said.Clear();
                WindowsEntry.Follow(user,machine,where,version,said.Add);
                return String.Join(" | ",said);
            };
            Need(follow(folder,"1.3.0") == "" && WindowsEntry.All(user).Count == 0,"a computer without any entry");

            Entry(user,Older,"Indica","1.2.7",folder);
            Uninstaller(folder,"unins000",Older);
            Need(follow(folder,"1.2.9") == "Indica 1.2.7 is now 1.2.9" && Version(user,Older) == "1.2.9" && Holds(folder) == "unins000:older","a package put over an older installation: " + said.FirstOrDefault());
            Need(WindowsEntry.Uninstaller(folder,Older) == Path.Combine(folder,"unins000.exe"),"its uninstaller");
            Need(WindowsEntry.Installed(folder) && !WindowsEntry.Installed(kelvaroq) && !WindowsEntry.Installed(Path.Combine(root,"nowhere")),"the folder of an installed copy");

            Entry(user,Older,"Indica","1.2.7",folder);
            Entry(user,WindowsEntry.Own,"Indica","1.2.8",folder.ToUpperInvariant());
            Uninstaller(folder,"unins001",WindowsEntry.Own);
            File.WriteAllText(Path.Combine(folder,"unins002.dat"),"cut");
            Entry(user,"{0F1D}_is1","Indica","1.2.7",elsewhere);
            Uninstaller(elsewhere,"unins000",Older);
            Entry(user,Tool,"Tool","4.0",folder,"unins003.exe");
            Uninstaller(folder,"unins003",Tool,"Tool");
            Entry(user,"Kelvaroq_is1","Kelvaroq","0.3.1",folder,"KelvaroqSetup.exe");
            Need(WindowsEntry.Uninstaller(folder,WindowsEntry.Own) == Path.Combine(folder,"unins001.exe"),"the uninstaller of the entry, not the first of the folder");
            using (File.Open(Path.Combine(folder,"unins000.exe"),FileMode.Open,FileAccess.Read,FileShare.Read))
                Need(follow(folder,"1.3.0").Contains("not up to date (") && Holds(folder).Contains("unins001:ours"),"a file held by another program: " + String.Join(" | ",said));
            Need(follow(folder,"1.3.0") == "" && Holds(folder) == "unins000:ours unins003:tool","the next start finishes the work: " + Holds(folder));
            Need(Version(user,WindowsEntry.Own) == "1.3.0" && Version(user,Older) == null,"one entry, the version that runs");
            Need(Version(user,"{0F1D}_is1") == "1.2.7" && Holds(elsewhere) == "unins000:older" && Version(user,Tool) == "4.0" && Version(user,"Kelvaroq_is1") == "0.3.1",
                "the entries of another folder and of other programs");
            Need(follow(folder,"1.3.0") == "" && follow(root,"9.9.9") == "","nothing left to do, nor for a folder without an entry");

            Entry(user,Older,"Indica","1.2.7",folder);
            Entry(machine,Older,"Indica","1.2.7",folder);
            Uninstaller(folder,"unins001",Older);
            Need(follow(folder,"1.3.0").Contains("the second entry of this folder, Indica 1.2.7, is removed") && Version(user,Older) == null && Version(machine,Older) == "1.2.7" &&
                Holds(folder) == "unins000:ours unins001:older unins003:tool","an uninstaller the other scope still names: " + Holds(folder));

            foreach (string f in Directory.GetFiles(folder,"unins000.*")) File.Delete(f);
            machine.DeleteSubKeyTree(WindowsEntry.List + "\\" + Older);
            WindowsEntry.Forget(user,machine,folder);
            Need(Version(user,WindowsEntry.Own) == null && Version(user,Tool) == "4.0" && Holds(folder) == "unins003:tool","after the uninstall: " + Holds(folder));
            foreach (string marker in new[]{ ProductNames.Launcher,ProductNames.FileList }) if (File.Exists(Path.Combine(elsewhere,marker))) File.Delete(Path.Combine(elsewhere,marker));
            WindowsEntry.Forget(user,machine,elsewhere);
            Need(!Directory.Exists(elsewhere) && Version(user,"{0F1D}_is1") == null,"an emptied folder goes away");
        }
        Console.WriteLine("windowsEntry: one entry per folder with the version that runs, one uninstaller, another folder and other programs untouched: OK");
    }
}
}
