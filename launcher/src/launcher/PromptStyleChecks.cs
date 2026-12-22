// SPDX-License-Identifier: GPL-3.0-or-later

using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    void SharedPromptChecks(Action<bool,string> need) {
        const string id = "prompts.style", other = "[mouse]\nenabled = true\n";
        string path = OverlayKey.PathIn(SettingsHome);
        var words = PromptStyles.Select(s => M("menu.prompts." + s)).ToArray();
        Func<int,bool> shows = at => pane.Rows[id].Now.Value == words[at] && ((StepControl)pane.Rows[id].Control).At == at;
        Files.WriteAtomic(path,other);
        var row = RowDrawn(id);
        need(row != null && row.Now.Label == M("menu.prompts") && row.Now.Labels.SequenceEqual(words),"the prompt styles");
        need(shows(0) && File.ReadAllText(path) == other,"default prompts");

        foreach (string style in new[]{"xbox","auto","unknown","PlayStation"}) {
            string text = other + "[prompts]\nstyle = \"" + style + "\" # keep\n";
            Files.WriteAtomic(path,text);
            DateTime stamp = File.GetLastWriteTimeUtc(path);
            SharedChanged();
            need(shows(style == "xbox" ? 1 : style == "PlayStation" ? 2 : 0),"F10 prompt style " + style + " (" + pane.Rows[id].Now.Value + ")");
            need(File.ReadAllText(path) == text && File.GetLastWriteTimeUtc(path) == stamp,"prompt refresh is read only");
        }

        RowPick(id,words[0]);
        need(GameMenu.SectionField(File.ReadAllText(path),"prompts","style") == "auto","automatic prompt style saved");
        need(shows(0) && File.ReadAllText(path) == other + "[prompts]\nstyle = \"auto\" # keep\n","automatic prompt style preserves other fields");

        foreach (string code in Locale.Codes) {
            var view = SettingsWindow(home,code);
            view.demoMouse = other;
            string label = GameMenu.Text(code,"menu.prompts.auto");
            var shown = view.RowDrawn(id);
            need(view.locale.Code == code && !String.IsNullOrEmpty(label) && shown != null && shown.Now.Labels[0] == label && shown.Now.Value == label && shown.Control.IsEnabled,
                "automatic prompt label " + code);
            view.RowChoose(id,1);
            need(GameMenu.SectionField(view.demoMouse,"prompts","style") == "xbox","fixed prompts " + code);
            view.RowPick(id,label);
            need(GameMenu.SectionField(view.demoMouse,"prompts","style") == "auto","automatic prompts " + code);
        }
        Console.WriteLine("sharedSync: automatic prompt round trip in " + Locale.Codes.Length + " languages");
    }
}
}
