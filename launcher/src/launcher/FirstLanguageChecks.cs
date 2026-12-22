// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void FirstLanguageChecks(string root) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("firstLanguage: " + what); };
        int n = 0;
        Func<string> profile = () => Directory.CreateDirectory(Path.Combine(root,"profile-" + ++n)).FullName;
        string home = profile(), absent = Path.Combine(root,"absent"), aside;

        need(Preferences.Load(home).language == "system" && Locale.At(home).Code == new Locale("system").Code,"a first start does not follow Windows");
        InterfaceLanguages.KeepPicked(absent,"de","fr");
        need(!Directory.Exists(absent),"a profile was made only to keep a language");
        InterfaceLanguages.KeepPicked(home,"fr","fr");
        need(!File.Exists(Path.Combine(home,InterfaceLanguages.PickedFile)),"Setup left in Windows' language keeps one");
        foreach (string code in Locale.Codes) {
            InterfaceLanguages.KeepPicked(home,code,code == "en" ? "fr" : "en");
            need(Preferences.Load(home).language == code && Preferences.LoadForReport(home).language == code && Locale.At(home).Code == code,code + ": picked in Setup, not taken");
        }
        InterfaceLanguages.KeepPicked(home,"en","en");
        need(Preferences.Load(home).language == "system","picked, then put back");

        InterfaceLanguages.KeepPicked(home,"de","fr");
        var shell = new Shell(home,Preferences.Load(home),false);
        need(shell.locale.Code == "de" && GraphicsSettings.LanguageIn(home) == "de","the launcher in " + shell.locale.Code + ", F10 in " + GraphicsSettings.LanguageIn(home));
        string plain = profile();
        shell = new Shell(plain,Preferences.Load(plain),false);
        need(shell.locale.Code == new Locale("system").Code && GraphicsSettings.LanguageIn(plain) == "system","without a choice, the launcher in " + shell.locale.Code + ", F10 in " + GraphicsSettings.LanguageIn(plain));

        File.WriteAllText(Path.Combine(home,"settings"),"{ not json");
        need(Preferences.LoadForReport(home).language == "de","a report on an unreadable file");
        need(Preferences.LoadOrRecover(home,out aside).language == "de" && aside != null && Preferences.Load(home).language == "de","a new file after an unreadable one");

        foreach (string code in new[]{ "system" }.Concat(Locale.Codes)) {
            string old = profile(), file = Path.Combine(old,"settings");
            new Preferences { language = code }.Write(old);
            string text = File.ReadAllText(file);
            InterfaceLanguages.KeepPicked(old,code == "it" ? "es" : "it","en");
            need(Preferences.LoadOrRecover(old,out aside).language == code && aside == null && File.ReadAllText(file) == text,code + ": the settings of a player who has some changed");
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(text);
            doc.Remove("language"); File.WriteAllText(file,Files.Json.Serialize(doc));
            need(Preferences.Load(old).language == "en","a settings file without a language");
        }

        string odd = profile(), kept = Path.Combine(odd,InterfaceLanguages.PickedFile);
        foreach (string text in new[]{ "","xx","DE","de\nfr",new string('d',70000) }) {
            File.WriteAllText(kept,text);
            need(Preferences.Load(odd).language == "system","an odd file: " + text.Substring(0,Math.Min(8,text.Length)));
        }
        File.WriteAllText(kept,"de");
        using (new FileStream(kept,FileMode.Open,FileAccess.Read,FileShare.None)) {
            need(Preferences.Load(odd).language == "system","a file that cannot be read");
            InterfaceLanguages.KeepPicked(odd,"fr","en");
        }
        need(Preferences.Load(odd).language == "de","a file that could not be replaced");
        GraphicsSettings.SaveLanguage(odd,"it");
        need(Locale.At(odd).Code == "it","F10's own language goes first");
        Console.WriteLine("firstLanguage: a first start follows Windows, or the language picked in Setup, in the launcher and in F10; settings that exist keep theirs");
    }
}
}
