// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    const string TextureBudgetVariable = "COROQ_TEXTURE_BUDGET";

    internal static void TextureBudgetChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,why) => { if (!ok) throw new InvalidOperationException("textureBudget: " + why); };
        string saved = Environment.GetEnvironmentVariable(TextureBudgetVariable);
        try {
            Environment.SetEnvironmentVariable(TextureBudgetVariable,null);
            foreach (string code in new[]{"fr","en"}) {
                var shell = SettingsWindow(home,code);
                shell.hardware.gpus[0].vram = 8L << 30;
                const string id = "texture_budget";
                need(shell.RowDrawn(id).Now.Label == shell.M("panel.texture_budget"),code + " its name");
                need(!shell.RowNow(id).Set && shell.demoGraphics.Field(id) == null,code + " game selected");
                foreach (int i in new[]{0,2,1}) {
                    shell.RowChoose(id,i);
                    need(shell.RowNow(id).At == i && shell.RowNow(id).Labels[i] == shell.RowNow(id).Value,code + " choice " + i);
                }
                string[] small = shell.RowSaid(id).ToArray();
                shell.hardware.gpus[0].vram = 12L << 30;
                need(shell.RowSaid(id).SequenceEqual(small),code + " the row differs between 8 and 12 GB: " + string.Join(" | ",small) + " / " + string.Join(" | ",shell.RowSaid(id)));
                string help = shell.M("panel.help.texture_budget");
                need(code == "fr" ? help.Contains("tiers de la mémoire vidéo") && !help.Contains("saccade")
                                  : help.Contains("a third of video memory") && !help.Contains("stutter"),code + " help: " + help);
                Environment.SetEnvironmentVariable(TextureBudgetVariable,"reduced");
                var forced = shell.RowDrawn(id).Now;
                need(!forced.Free && forced.Value == shell.RowNow(id).Labels[forced.At] && forced.Lock.Contains(TextureBudgetVariable),code + " environment override (" + forced.Lock + ")");
                Environment.SetEnvironmentVariable(TextureBudgetVariable,null);
            }
        } finally { Environment.SetEnvironmentVariable(TextureBudgetVariable,saved); }
    }
}
}
