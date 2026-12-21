// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
#if COROQ_PC_BIND
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class Pub46Checks {
    static void Need(string suite,bool ok,string what) { if (!ok) throw new InvalidOperationException(suite + ": " + what); }

    internal const string Older = "0.3.1-test.45";
    static string Sha(byte[] bytes) { using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(bytes)).Replace("-","").ToLowerInvariant(); }
    static string List(string version,Dictionary<string,byte[]> content) {
        var files = content.Select(p => new UpdateFile { path = p.Key, size = p.Value.Length, sha256 = Sha(p.Value) }).ToList();
        return Files.Json.Serialize(new UpdateManifest { format = 1, product = ProductNames.Id, channel = "testers", version = version, files = files });
    }
    internal static byte[] DesktopProgram(int seed) {
        var head = new byte[4096];
        new Random(seed).NextBytes(head);
        head = head.Concat(Encoding.ASCII.GetBytes("COROQ-BUILD-PQ1[" + new string(' ',TesterField.Size) + "]CQ-END")).ToArray();
        return head.Concat(Encoding.ASCII.GetBytes("end of the program")).ToArray();
    }
    internal static string Claim(char c,string version = Older) {
        string scheme = Regex.Match(TesterField.Format.ToString(),@"\A\\A([a-z0-9]+):").Groups[1].Value;
        if (scheme.Length == 0) throw new InvalidOperationException("TesterField.Format: no scheme");
        var hex = new string(c,32);
        return scheme + ":" + hex + ":1:" + hex + ":" + version + ":1:" + new string(c,64) + ":" + new string(c,6746);
    }
    internal static void Kept(string root) {
        const string suite = "keptPub46";
        string rootBefore = Updater.RootForTests, keepBefore = Environment.GetEnvironmentVariable(KeptVersion.Switch);
        try {
            string updates = Path.Combine(root,"keptpub46-updates"), install = Path.Combine(root,"keptpub46-install");
            Updater.RootForTests = updates;
            Environment.SetEnvironmentVariable(KeptVersion.Switch,null);
            Need(suite,KeptVersion.Enabled,"the kept version on");

            var program = DesktopProgram(45);
            var content = new Dictionary<string,byte[]>(StringComparer.Ordinal) {
                {"Coroq.exe",Encoding.UTF8.GetBytes("kept main " + Older)},
                {"coroq-desktop.exe",program},
                {UpdateManifest.FileList,Encoding.UTF8.GetBytes("{\"format\":1,\"files\":[\"Coroq.exe\",\"coroq-desktop.exe\",\"coroq-files.json\"]}")} };
            string list = List(Older,content);
            string folder = KeptVersion.FolderOf(Directory.CreateDirectory(install).FullName,Older);
            string files = Path.Combine(folder,KeptVersion.FilesFolder);
            foreach (var pair in content) {
                string file = Path.Combine(files,UpdateManifest.Local(pair.Key));
                Directory.CreateDirectory(Path.GetDirectoryName(file));
                File.WriteAllBytes(file,pair.Value);
            }
            string desktop = Path.Combine(files,"coroq-desktop.exe");
            TesterField.Install(desktop,Claim('b'));
            string read;
            Need(suite,Updater.HashFile(desktop) != Sha(program) && TesterField.BlankHash(desktop,out read) == Sha(program) && read == Claim('b'),
                "the kept launcher holds a claim, its program as published");
            File.WriteAllText(Path.Combine(folder,KeptVersion.RecordName),Files.Json.Serialize(new KeptRecord { format = 1, version = Older, channel = list }));

            var kept = KeptVersion.Open(folder);
            Need(suite,kept != null && kept.Version == Older && kept.Manifest.files.Count == 3,"the kept version's file list taken");
            string outcome;
            try { outcome = KeptVersion.Verify(kept,install,Product.Version).Version; }
            catch (Problem e) { outcome = e.Message; }
            Need(suite,outcome == Older,"the kept launcher with a claim: checked as published (" + outcome + ")");
            var bytes = File.ReadAllBytes(desktop);
            bytes[100] ^= 1;
            File.WriteAllBytes(desktop,bytes);
            try { KeptVersion.Verify(kept,install,Product.Version); outcome = "taken"; }
            catch (Problem e) { outcome = e.Message; }
            Need(suite,outcome == "rollbackDamaged","a byte changed outside the field: refused (" + outcome + ")");

            var store = new UpdateStore(updates,install);
            Need(suite,KeptVersion.Remember(store,list,Older) && KeptVersion.Channel(KeptVersion.InstalledPath(store),Older) == list,"the installed version's file list kept");
            bool taken;
            try { taken = KeptVersion.Remember(store,List("0.3.1-test.44",content),Older); }
            catch (Problem) { taken = false; }
            Need(suite,!taken && File.ReadAllText(KeptVersion.InstalledPath(store),Encoding.UTF8) == list,"another version's list: refused, the installed one stays");
        } finally {
            Updater.RootForTests = rootBefore;
            Environment.SetEnvironmentVariable(KeptVersion.Switch,keepBefore);
        }
        Console.WriteLine("keptPub46: a kept launcher with a claim checked as published; another version's file list refused");
    }
}
}
#endif
