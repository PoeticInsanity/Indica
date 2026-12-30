// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void VideoBudgetChecks(string root,string home,Preferences prefs) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("vramWide: " + what); };
        const string key = "COROQ_VRAM_WIDE_LIMITS";
        string before = Environment.GetEnvironmentVariable(key);
        try {
            Environment.SetEnvironmentVariable(key,null);
            need(VideoBudget.Wide,"default");
            foreach (int gib in new[]{8,12,16,20,24,32}) {
                int[] list = VideoBudget.Steps(gib * 1024);
                var expected = new[]{0}.Concat(Enumerable.Range(4,gib - 3).Where(n => n <= 16 || n % 2 == 0).Select(n => n * 1024));
                need(list.SequenceEqual(expected),"steps " + gib);
                need(list.All(n => VideoBudget.Accepts(n)),"profile " + gib);
            }
            var gpu = new Gpu { vram = (24L << 30) - 1, budget = 18L << 30 };
            need(VideoBudget.Capacity(gpu) == 24575 && VideoBudget.Steps(VideoBudget.Capacity(gpu)).Last() == 22528,"dedicated bytes");
            need(VideoBudget.Steps(VideoBudget.Capacity(null)).SequenceEqual(new[]{0}),"unknown card");
            int value;
            foreach (string bad in new[]{null,"","  ","0","2047","24577","20 GiB","2.5","2048.0","-2048","+2048","2 048","4294967296"})
                need(!VideoBudget.TryMib(bad,24576,out value),"refuse " + bad);
            need(!VideoBudget.TryMib("2048",0,out value) && !VideoBudget.TryMib("2048",2047,out value),"small card");
            foreach (int mib in new[]{2048,2049,20480,21017,24576}) {
                need(VideoBudget.TryMib(" " + mib + " ",24576,out value) && value == mib,"input " + mib);
                var g = GraphicsSettings.Defaults();
                g.VramLimit = mib;
                string dir = Path.Combine(root,"video-" + mib);
                Directory.CreateDirectory(dir);
                g.Save(dir,"launcher");
                var loaded = GraphicsSettings.Load(dir);
                need(loaded.VramLimit == mib && !loaded.Refused.Contains("vram_limit_mb"),"title " + mib);
                need(Presets.Refused(new Dictionary<string,object> { {"vram_limit_mb",mib} }) == null,"preset " + mib);
                prefs.cardBudget = mib;
                prefs.Write(home);
                need(Preferences.Load(home).cardBudget == mib,"global " + mib);
                if (mib == 20480)
                    Console.WriteLine("video-file " + Convert.ToBase64String(File.ReadAllBytes(GraphicsSettings.PathIn(dir))));
            }
            foreach (object bad in new object[]{-1,2047,"8192",2048.5,2147483648L}) {
                var g = GraphicsSettings.Defaults();
                g.SetField("vram_limit_mb",bad);
                need(g.VramLimit == 0 && Presets.Refused(new Dictionary<string,object> { {"vram_limit_mb",bad} }) != null,"invalid profile");
            }
            need(AdapterSettings.Limit(20480,8192) == 20480 && AdapterSettings.Limit(0,8192) == 8192,"priority");
            UiContext();
            Motion.Still = true;
            var problems = new List<string>();
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                var p = shell.prefs;
                need(shell.locale.Code == code,code + " language");
                Func<string,string[]> offered = id => shell.RowNow(id).Labels;
                foreach (int gib in new[]{8,12,16,20,24,32}) {
                    shell.hardware.gpus[0].vram = (long)gib << 30;
                    need(offered("prefs.cardBudget").SequenceEqual(VideoBudget.Steps(gib * 1024).Select(n => n == 0 ? shell.T("budgetSystem") : shell.BudgetText(n))),
                        code + " steps offered on " + gib + " GB (" + String.Join(" | ",offered("prefs.cardBudget")) + ")");
                }
                shell.hardware.gpus[0].vram = 24L << 30;
                string message = shell.T("cardBudgetRange","24576");
                need(message.Contains("24576") && message.Contains("2048"),code + " translation");
                Func<string[]> refusals = () => LogicalAll<TextBlock>(shell.pane.Help).Where(t => t.Foreground == shell.P("Amber") && t.Visibility == Visibility.Visible).Select(t => t.Text).ToArray();
                Action<string> type = mib => {
                    shell.RowSaid("prefs.cardBudget");
                    need(refusals().Length == 0,code + " no refusal before a value is given");
                    LogicalAll<TextBox>(shell.pane.Help).Single().Text = mib;
                    LogicalAll<Button>(shell.pane.Help).Single(b => Equals(b.Content,shell.T("ok"))).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                };
                type("24577");
                var refused = refusals();
                need(p.cardBudget == 0 && refused.Length == 1,code + " refusal");
                if (refused[0] != message) problems.Add(code + " the refusal writes a bound that the field does not take: " + refused[0]);
                type("21017");
                need(p.cardBudget == 21017 && shell.RowNow("prefs.cardBudget").Value == shell.BudgetText(21017) && refusals().Length == 0,code + " exact");
                shell.RowPick("prefs.cardBudget",shell.BudgetText(20480));
                need(p.cardBudget == 20480,code + " step");
                shell.RowPick("prefs.cardBudget",shell.T("budgetSystem"));
                need(p.cardBudget == 0,code + " automatic");
                foreach (string console in GameEntry.Consoles) foreach (string others in GameEntry.Consoles) {
                    shell.current.console = console; p.console = others;
                    int least = console == "series-s" ? 3500 : 2000;
                    need(offered("prefs.streamBudget").SequenceEqual(new[]{shell.T("budgetGame")}.Concat(Enumerable.Range(0,(6000 - least) / 500 + 1).Select(i => shell.BudgetText(least + 500 * i)))),
                        code + " streaming steps of a game on " + console + ", new games on " + others + " (" + String.Join(" | ",offered("prefs.streamBudget")) + ")");
                    p.streamBudget = 2500;
                    need(shell.RowNow("prefs.streamBudget").Value == shell.BudgetText(Math.Max(least,2500)),code + " streaming memory of a game on " + console + ", new games on " + others + ": " + shell.RowNow("prefs.streamBudget").Value);
                    string raised = shell.StreamRaised(2500);
                    need(shell.RowNow("prefs.streamBudget").Notes.Contains(raised) == (least > 2500) && raised.Contains(shell.BudgetText(3500)) && raised.Contains(shell.BudgetText(2500)),
                        code + " a lower value says it is raised on Series S, and only there: " + console);
                    p.streamBudget = 0;
                    var size = shell.UnchosenSize(shell.demoGraphics,NextConsoleOf(shell.demoGraphics.ConsoleRequest,shell.current.console,p.console));
                    need(size.SequenceEqual(console == "series-s" ? new[]{1920,1080} : new[]{2560,1440}),code + " size with none chosen, a game on " + console + ", new games on " + others + ": " + SizeText(size));
                }
                shell.RowPick("prefs.streamBudget",shell.BudgetText(4000));
                need(p.streamBudget == 4000 && p.streamPicked,code + " streaming step");
                shell.RowPick("prefs.streamBudget",shell.T("budgetGame"));
                need(p.streamBudget == 0,code + " streaming, the game's own");
                Func<string,bool> forPc = id => shell.RowNow(id).Notes.Contains(shell.T("chosenForPc"));
                need(!forPc("prefs.streamBudget"),code + " streaming memory picked: the player's");
                p.TakeStream(4000);
                need(forPc("prefs.streamBudget"),code + " streaming memory from the table: said");
                p.PickStream(0);
                need(forPc("resolution"),code + " no resolution chosen: said");
                shell.RowChoose("resolution",0);
                need(!forPc("resolution"),code + " a resolution chosen: the player's");
                shell.RowNow("resolution").Clear();
                need(forPc("resolution"),code + " given back: said again");
                p.cardBudget = 20480;
                var said = shell.RowSaid("vram_limit_mb");
                var locked = shell.RowNow("vram_limit_mb");
                need(!locked.Free && locked.Lock == shell.M("panel.global_budget") && said.Contains(locked.Lock) && locked.Value == shell.BudgetText(20480)
                    && !LogicalAll<TextBox>(shell.pane.Help).Any(),code + " global");
            }
            Environment.SetEnvironmentVariable(key,"0");
            need(!VideoBudget.Wide && !VideoBudget.Accepts(20480) && !VideoBudget.Accepts(4500)
                && GameMenu.Limits.All(n => VideoBudget.Accepts(n)),"legacy");
            need(GraphicsSettings.Load(Path.Combine(root,"video-20480")).VramLimit == 0 && Preferences.Load(home).cardBudget == 0,"legacy read");
            need(problems.Count == 0,String.Join(" | ",problems));
        } finally { Environment.SetEnvironmentVariable(key,before); }
        Console.WriteLine("vramWide OK");
    }
}
}
