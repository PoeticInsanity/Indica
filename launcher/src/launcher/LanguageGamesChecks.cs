// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;

namespace Coroq {
internal sealed partial class Shell {
    internal static void LanguageGamesChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("languageGames: " + what); };
        UiContext();
        var shell = new Shell(root,new Preferences { onboarded = true, language = "en", lastVersion = Product.Version, whatsNewSeen = Product.Version },false);
        var games = new[]{"A","B","C"};
        Func<string,string> home = name => Path.Combine(root,"games",name);
        foreach (string name in games) { Directory.CreateDirectory(home(name)); GraphicsSettings.SaveLanguage(home(name),"en"); }
        Action<string,Action<string>> refused = (what,choose) => {
            string language = what == "chosen here" ? "fr" : "de", file = GraphicsSettings.PathIn(home("A"));
            string before = File.ReadAllText(file);
            File.SetAttributes(file,FileAttributes.ReadOnly);
            using (new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Read)) {
                choose(language);
                need(File.ReadAllText(file) == before && GraphicsSettings.LanguageIn(home("B")) == language && GraphicsSettings.LanguageIn(home("C")) == language && GraphicsSettings.LanguageIn(root) == language
                    && shell.locale.Code == language,what + ": one file refused stops the others: " + GraphicsSettings.LanguageIn(home("B")) + ", " + GraphicsSettings.LanguageIn(home("C")));
            }
            File.SetAttributes(file,FileAttributes.Normal);
        };
        refused("chosen here",shell.SetLanguage);
        refused("chosen in the game",shell.AdoptLanguage);
        shell.SetLanguage("it");
        foreach (string name in games) need(GraphicsSettings.LanguageIn(home(name)) == "it","every file free: " + name);

        Action<string,string,string,int> last = (name,language,by,after) => {
            string file = GraphicsSettings.PathIn(home(name));
            var fields = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
            fields["language"] = language; fields["updated_by"] = by; fields["updated_at"] = DateTime.UtcNow.AddSeconds(after).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture);
            File.WriteAllText(file,Files.Json.Serialize(fields));
        };
        Action<string,string> opened = (language,what) => {
            shell = new Shell(root,Preferences.Load(root),false);
            need(shell.prefs.language == language && shell.locale.Code == language && Preferences.Load(root).language == language,what + ": the launcher in " + shell.prefs.language);
        };
        last("A","de","launcher",60); last("B","fr","overlay",-3600);
        opened("it","a choice made in the launcher since");
        shell.SetLanguage("it");
        last("A","es","overlay",60); last("B","pl","overlay",120);
        opened("pl","chosen in the game while the launcher was closed");
        foreach (string name in games) need(GraphicsSettings.LanguageIn(home(name)) == "pl" && GraphicsSettings.LanguageIn(root) == "pl","the last choice, in every file: " + name);
        Console.WriteLine("languageGames: the language chosen reaches every game's settings, one file that refuses it does not stop the others; one chosen in the game while the launcher was closed is taken at its next start");
    }
}
}
