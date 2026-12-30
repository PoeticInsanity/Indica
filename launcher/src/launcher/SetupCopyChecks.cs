// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;

namespace Coroq {
internal static class SetupCopyChecks {
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode)] static extern bool CreateSymbolicLinkW(string link,string target,int flags);
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("setupCopy: " + what); }

    internal static void Run(string root) {
        string temp = Directory.CreateDirectory(Path.Combine(root,"temp of the player")).FullName, away = Directory.CreateDirectory(Path.Combine(root,"away")).FullName;
        Func<string,string> put = name => { string file = Path.Combine(temp,name); Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllText(file,name); return file; };
        Func<string> left = () => String.Join(" ",Directory.GetFileSystemEntries(temp,"*",SearchOption.AllDirectories).Select(f => f.Substring(temp.Length + 1)).OrderBy(f => f,StringComparer.Ordinal));
        var others = new[]{ "CoroqSetup.exe","CoroqSetup-1.5.2.exe","CoroqSetup-0a1b2c3.exe","CoroqSetup-0a1b2c3d4.exe","CoroqSetup-0a1b2c3g.exe","CoroqSetup-0A1B2C3E.exe","CoroqSetup-0a1b2c3f.exe.bak",
            "CoroqSetup-0a1b2c3f.tmp","CoroqSetup_0a1b2c3f.exe","My CoroqSetup-0a1b2c3f.exe",@"deep\CoroqSetup-0a1b2c3d.exe",@"CoroqSetup-0a1b2c30.exe\CoroqSetup-0a1b2c3d.exe" };
        foreach (string name in others) put(name);
        string kept = left();

        string first = SetupCopy.New(temp), second = SetupCopy.New(temp), busy = put("CoroqSetup-00000001.exe"), self = put("CoroqSetup-00000002.exe");
        Need(first != second && Path.GetDirectoryName(first) == temp,"a new name each time, in the folder asked: " + first);
        File.WriteAllText(first,"one"); File.WriteAllText(second,"two");
        string target = Path.Combine(away,"target.exe"), link = Path.Combine(temp,"CoroqSetup-00000003.exe");
        File.WriteAllText(target,"not ours");
        bool linked = CreateSymbolicLinkW(link,target,2) && File.Exists(link);
        using (new FileStream(busy,FileMode.Open,FileAccess.Read,FileShare.Read)) {
            var gone = SetupCopy.Clean(temp,Path.Combine(away,"COROQSETUP-00000002.EXE"));
            Need(gone.OrderBy(n => n).SequenceEqual(new[]{ first,second }.Select(Path.GetFileName).OrderBy(n => n)) && !File.Exists(first) && !File.Exists(second),"the copies an uninstaller left: " + String.Join(" ",gone));
            Need(File.Exists(busy) && File.Exists(self) && File.Exists(target) && (!linked || File.Exists(link)),"one in use, the one that runs, and a link stay: " + left());
        }
        Need(SetupCopy.Clean(temp,null).OrderBy(n => n).SequenceEqual(new[]{ busy,self }.Select(Path.GetFileName)),"the next time, those two");
        if (linked) File.Delete(link);
        Need(left() == kept,"nothing else of the folder: " + left());
        foreach (string bad in new[]{ Path.Combine(root,"nowhere"),"","a|b" }) Need(SetupCopy.Clean(bad,null).Count == 0,"a folder that cannot be read: " + bad);
        Console.WriteLine("setupCopy: the copies of Setup an uninstaller left go by their exact name at its next start; the " + others.Length + " others, one in use, the one that runs" + (linked ? " and a link" : "") + " stay");
    }
}
}
