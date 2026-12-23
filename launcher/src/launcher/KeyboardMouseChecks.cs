// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void KeyboardMouseChecks(string home) {
        UiContext();
        Motion.Still = true;
        const string variable = "COROQ_KBM_IGNORE";
        string before = Environment.GetEnvironmentVariable(variable);
        try {
            Environment.SetEnvironmentVariable(variable,null);
            foreach (string code in Locale.Codes) {
                CheckKeyboardMousePage(home,code);
            }
            Console.WriteLine("kbmIgnore: controls, profile, shortcuts and overrides in " + Locale.Codes.Length + " languages");
        } finally {
            Environment.SetEnvironmentVariable(variable,before);
        }
    }

    static void CheckKeyboardMousePage(string home,string code) {
        Action<bool,string> need = (ok,reason) => {
            if (!ok) throw new InvalidOperationException("kbmIgnore: " + code + ": " + reason);
        };
        var texts = GameMenu.Texts(code);
        foreach (string key in new[]{"menu.kbm","menu.kbm.active","menu.kbm.pad","menu.kbm.help","search.menu.kbm"})
            need(texts.ContainsKey(key) && !String.IsNullOrWhiteSpace(texts[key]),key);

        const string id = "pad.ignore_kbm", variable = "COROQ_KBM_IGNORE";
        const string file = "[overlay]\ncycle_key = \"F3\"\n[pad]\nA = \"B\"\nB = \"A\"\nmenu_open = \"guide\"\n[mouse]\nenabled = false\n";
        string active = texts["menu.kbm.active"], pad = texts["menu.kbm.pad"];
        var shell = SettingsWindow(home,code);
        shell.demoMouse = file;
        Func<SettingRow> build = () => {
            var row = shell.RowDrawn(id);
            need(row != null && shell.locale.Code == code && row.Now.Label == texts["menu.kbm"],"missing row");
            need(row.Now.Labels.SequenceEqual(new[]{active,pad}),"choice order (" + String.Join(" | ",row.Now.Labels) + ")");
            var list = row.Control as ComboBox;
            need(list != null && row.Now.Labels[list.SelectedIndex] == row.Now.Value && NameOf(list) == row.Now.Label && list.IsEnabled == row.Now.Free,"selection");
            return row.Now;
        };
        var now = build();
        need(now.Value == active && now.Free,"active by default");
        need(shell.RowSaid(id).Contains(texts["menu.kbm.help"]),"its help");
        need(shell.SearchFor("controller").Contains(id),"search");
        shell.RowPick(id,pad);
        string saved = shell.demoMouse;
        need(GameMenu.SectionField(saved,"pad","ignore_kbm") == "true","missing [pad] ignore_kbm");
        need(GameMenu.SectionField(saved,"mouse","enabled") == "false" && GameMenu.SectionField(saved,"overlay","cycle_key") == "F3","mouse and panel key");
        need(GameMenu.ReadPadMenuOpen(saved) == 1 && GameMenu.ReadPad(saved).SequenceEqual(GameMenu.ReadPad(file)),"pad settings");
        shell.demoMouse = GameMenu.WithLayout(GameMenu.WithPad(saved,GameMenu.ReadPad(file)),1);
        need(build().Value == pad,"choice after remapping");
        shell.RowPick(id,active);
        need(GameMenu.SectionField(shell.demoMouse,"pad","ignore_kbm") == "false" && build().Value == active,"active written");

        shell.demoMouse = saved;
        shell.RefreshSection();
        need(shell.pane.Rows[id].Now.Value == pad && ((ComboBox)shell.pane.Rows[id].Control).SelectedIndex == 1,"live reload");
        Environment.SetEnvironmentVariable(variable,"0");
        now = build();
        need(now.Value == active && !now.Free && now.Lock == shell.ForcedBy(variable) && shell.RowSaid(id).Contains(now.Lock),"forced active, the variable named");
        shell.RowPick(id,pad);
        need(shell.demoMouse == saved && build().Value == active,"forced active: nothing written");
        shell.demoMouse = file;
        Environment.SetEnvironmentVariable(variable,"1");
        now = build();
        need(now.Value == pad && !now.Free && now.Lock == shell.ForcedBy(variable),"forced ignore");
        shell.RowPick(id,active);
        need(shell.demoMouse == file && build().Value == pad,"forced ignore: nothing written");
        Environment.SetEnvironmentVariable(variable,"invalid");
        now = build();
        need(now.Value == active && now.Free,"invalid override");
        Environment.SetEnvironmentVariable(variable,null);
    }
}
}
