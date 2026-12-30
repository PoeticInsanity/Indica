// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class GameFilesChecks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("gameFiles: " + what); };
        string game = Directory.CreateDirectory(Path.Combine(root,"gameFiles","Content")).FullName;
        Directory.CreateDirectory(Path.Combine(game,"bin"));
        File.WriteAllText(Path.Combine(game,GameFolder.Manifest),"<Game/>");
        string exe = Path.Combine(game,"bin","title.exe");
        File.WriteAllText(exe,"a stand-in");
        foreach (string name in new[]{ "bink2scarlett.DLL", "libHttpClient.GDK.dll", "XboxBvhBuilder.dll", "amd_fidelityfx_loader_xbox.dll" })
            File.WriteAllText(Path.Combine(game,name),"");
        string ttpf = Path.Combine(game,GameFolder.Ttpf);
        Directory.CreateDirectory(Path.GetDirectoryName(ttpf));
        Action<long> size = length => { using (var f = new FileStream(ttpf,FileMode.Create,FileAccess.Write)) f.SetLength(length); };
        size(GameFolder.TtpfBytes);

        need(GameFolder.RootOf(exe) == game && GameFolder.RootOf(Path.Combine(game,"title.exe")) == game,"the folder of the manifest, above the executable");
        need(GameFolder.RootOf(Path.Combine(root,"nowhere","title.exe")) == null && GameFolder.RootOf(null) == null && GameFolder.Inspect(null) == null
            && GameFolder.Inspect(Path.Combine(root,"nowhere")) == null,"no folder: nothing read");
        var c = GameFolder.Inspect(game);
        need(c != null && c.Missing.Count == 0 && c.TtpfLength == GameFolder.TtpfBytes,"a complete folder, whatever the names' case");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(GameFolder.Rows(c,l).Count == 0 && GameFolder.Rows(null,l).Count == 0,"a complete folder: no row in " + code);
        }
        need(GameFolder.Report(c).Contains("the GDK files present") && GameFolder.Report(c).Contains("(supported)"),"the log line of a complete folder");

        File.Delete(Path.Combine(game,"XboxBvhBuilder.dll"));
        File.Delete(Path.Combine(game,"amd_fidelityfx_loader_xbox.dll"));
        Directory.CreateDirectory(Path.Combine(game,"amd_fidelityfx_loader_xbox.dll"));
        c = GameFolder.Inspect(game);
        need(c.Missing.SequenceEqual(new[]{ "XboxBvhBuilder.dll", "amd_fidelityfx_loader_xbox.dll" }),"the missing files named in order, a folder of the name is no file (" + String.Join(",",c.Missing) + ")");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            var rows = GameFolder.Rows(c,l);
            need(rows.Count == 1 && rows[0].Key == "gameFiles" && rows[0].State == CheckState.Fail && rows[0].Value.Contains("XboxBvhBuilder.dll" + (code == "zh-CN" ? "\u3001" : ", ") + "amd_fidelityfx_loader_xbox.dll")
                && !rows[0].Value.Contains("Bink2Scarlett") && rows[0].Label == l.T("checkGameFiles") && rows[0].Advice == l.T("adviceGameFiles"),"the missing files: one row that stops the game in " + code);
        }
        need(GameFolder.Report(c).Contains("missing XboxBvhBuilder.dll, amd_fidelityfx_loader_xbox.dll"),"the log line names the missing files");
        File.WriteAllText(Path.Combine(game,"XboxBvhBuilder.dll"),"");
        Directory.Delete(Path.Combine(game,"amd_fidelityfx_loader_xbox.dll"));
        File.WriteAllText(Path.Combine(game,"amd_fidelityfx_loader_xbox.dll"),"");

        foreach (long length in new[]{ GameFolder.TtpfBytes - 1, GameFolder.TtpfBytes + 4096, 0L }) {
            size(length);
            c = GameFolder.Inspect(game);
            var en = new Locale("en","en");
            var rows = GameFolder.Rows(c,en);
            need(c.Missing.Count == 0 && c.TtpfLength == length && rows.Count == 1 && rows[0].Key == "gameBuild" && rows[0].State == CheckState.Warn
                && rows[0].Advice.Contains(length.ToString("N0",en.Culture)) && rows[0].Advice.Contains(GameFolder.TtpfBytes.ToString("N0",en.Culture)),"another build (" + length + " bytes): a warning with both sizes");
        }
        File.Delete(ttpf);
        c = GameFolder.Inspect(game);
        need(c.Missing.Count == 0 && c.TtpfLength == null && c.Lacking.SequenceEqual(new[]{ GameFolder.Ttpf }),"the main data file missing");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            var rows = GameFolder.Rows(c,l);
            need(rows.Count == 1 && rows[0].Key == "gameFiles" && rows[0].State == CheckState.Fail && rows[0].Value == l.T("gameFilesMissing",GameFolder.Ttpf)
                && rows[0].Advice == l.T("adviceGameFiles"),"the main data file missing: the row that stops the game in " + code);
        }
        need(GameFolder.Report(c).Contains("the GDK files present, " + GameFolder.Ttpf + " missing"),"the log line without the main data file");
        File.Delete(Path.Combine(game,"XboxBvhBuilder.dll"));
        c = GameFolder.Inspect(game);
        var both = GameFolder.Rows(c,new Locale("en","en"));
        need(both.Count == 1 && both[0].Value == "Missing: XboxBvhBuilder.dll, " + GameFolder.Ttpf,"two files missing in one row: " + String.Join(" | ",both.Select(r => r.Value)));
        TextManifest(root,need);
        Console.WriteLine("gameFiles: the folder of the manifest; the four GDK files whatever their case and the main data file, a missing one a row that stops the game; the main data file's size, another a warning; nine languages; the log line; the text copy of the manifest");
    }
    static void TextManifest(string root,Action<bool,string> need) {
        string top = Directory.CreateDirectory(Path.Combine(root,"gameFilesText")).FullName;
        string game = Directory.CreateDirectory(Path.Combine(top,"Title")).FullName;
        string exe = Path.Combine(game,"title.exe");
        File.WriteAllText(exe,"a stand-in");
        string text = Path.Combine(game,"microsoftgame.config.TXT");
        File.WriteAllText(text,"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        need(GameFolder.ManifestIn(Path.Combine(top,"nowhere")) == null && GameFolder.ManifestIn(null) == null && GameFolder.ManifestIn(top) == null,"no manifest: none found");
        string found = GameFolder.ManifestIn(game);
        need(found != null && String.Equals(GameFolder.FileName(found),GameFolder.ManifestText,StringComparison.OrdinalIgnoreCase),"the text copy found whatever its case");
        need(GameFolder.RootOf(exe) == game,"the text copy marks the game folder");
        need(GameSearch.Find(new[]{ top },() => false).SequenceEqual(new[]{ game }),"the search finds a folder with the text copy");
        need(GameFolder.Below(top).SequenceEqual(new[]{ game }),"the folder below the choice found by its text copy");
        var install = Installation.Select(game);
        need(install.Root == game && Files.Names.Equals(install.Image,exe),"the text copy names the executable");
        Directory.CreateDirectory(Path.Combine(game,GameFolder.Manifest));
        found = GameFolder.ManifestIn(game);
        need(found != null && String.Equals(GameFolder.FileName(found),GameFolder.ManifestText,StringComparison.OrdinalIgnoreCase),"a folder of the manifest's name is no manifest");
        Directory.Delete(Path.Combine(game,GameFolder.Manifest));
        File.WriteAllText(Path.Combine(game,"MICROSOFTGAME.CONFIG"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        found = GameFolder.ManifestIn(game);
        need(found != null && String.Equals(GameFolder.FileName(found),GameFolder.Manifest,StringComparison.OrdinalIgnoreCase),"the manifest wins over its text copy");
    }
}
}
