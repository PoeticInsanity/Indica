// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;

namespace Coroq {
internal sealed partial class Shell {
    static readonly Dictionary<string,string> UnsetTextureBudget = new Dictionary<string,string> {
        {"en","Adaptive"}, {"fr","Adaptatif"}, {"es","Adaptativo"}, {"de","Adaptiv"}, {"it","Adattivo"}, {"pt-BR","Adaptativo"},
        {"ru","Адаптивный"}, {"pl","Adaptacyjne"}, {"zh-CN","自适应"} };
    static readonly Dictionary<string,string> GameTextureBudget = new Dictionary<string,string> {
        {"en","Game"}, {"fr","Jeu"}, {"es","Juego"}, {"de","Spiel"}, {"it","Gioco"}, {"pt-BR","Jogo"}, {"ru","Игра"}, {"pl","Gra"}, {"zh-CN","游戏"} };

    internal static void TextureBudgetLabelChecks(string home) {
        Action<bool,string> need = (ok,why) => { if (!ok) throw new InvalidOperationException("textureBudgetLabel46: " + why); };
        var words = GraphicsSettings.TextureBudgets;
        need(words.Length == 3 && words[0] == "game" && words[1] == "reduced" && words[2] == "auto","the choices: " + String.Join(", ",words));
        string folder = Directory.CreateDirectory(Path.Combine(home,"texture-budget-label")).FullName, file = GraphicsSettings.PathIn(folder);
        var g = GraphicsSettings.Defaults();
        g.TextureBudget = "reduced";
        g.Save(folder,"launcher");
        g = GraphicsSettings.LoadFile(file);
        need(g.Field("texture_budget") as string == "reduced","reduced written");
        g.TextureBudget = words[0];
        need(g.Field("texture_budget") == null,"the first choice leaves no key");
        g.Save(folder,"launcher");
        var raw = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        need(!raw.ContainsKey("texture_budget") && GraphicsSettings.LoadFile(file).Field("texture_budget") == null,"graphics.json without texture_budget after the first choice");

        foreach (string code in InterfaceLanguages.Bundled) {
            string label;
            GameMenu.Texts(code).TryGetValue("texture_budget." + words[0],out label);
            need(label == UnsetTextureBudget[code],code + ": the choice without a key reads « " + label + " », not the engine's automatic mode");
            need(label != GameTextureBudget[code],code + ": the choice without a key named as the game's own budget");
            need(label != GameMenu.Tr(code,"texture_budget." + words[1]) && label != GameMenu.Tr(code,"texture_budget." + words[2]),code + ": the same label as a written choice");
        }

        UiContext();
        Motion.Still = true;
        string saved = Environment.GetEnvironmentVariable(TextureBudgetVariable);
        try {
            Environment.SetEnvironmentVariable(TextureBudgetVariable,null);
            foreach (string code in new[]{"fr","en"}) {
                var shell = SettingsWindow(home,code);
                var row = shell.RowDrawn("texture_budget").Now;
                need(row.Labels.Length == 3 && row.Labels[0] == UnsetTextureBudget[code] && row.Value == row.Labels[0] && row.Free && shell.demoGraphics.Field("texture_budget") == null,
                    code + ": the row's first choice « " + row.Labels[0] + " », selected without a key");
                shell.RowChoose("texture_budget",1);
                need(shell.demoGraphics.Field("texture_budget") as string == "reduced",code + ": Reduced written");
                shell.RowChoose("texture_budget",0);
                need(shell.demoGraphics.Field("texture_budget") == null,code + ": the first choice leaves no key");
            }
        } finally { Environment.SetEnvironmentVariable(TextureBudgetVariable,saved); }
        Console.WriteLine("textureBudgetLabel46: the choice without a key named as the engine's automatic mode in the nine languages and in the row, never the game's own budget; no key written");
    }
}
}
