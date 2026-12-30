// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SettingsRefusedChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsRefused: " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        string queued = Environment.GetEnvironmentVariable("COROQ_SETTINGS_ASYNC");
        var tracking = checkWrites; checkWrites = null;
        try {
            foreach (string mode in new[]{"1","0"}) foreach (string code in mode == "1" ? Locale.Codes : new[]{"en"}) {
                Environment.SetEnvironmentVariable("COROQ_SETTINGS_ASYNC",mode);
                string home = Directory.CreateDirectory(Path.Combine(root,code + mode)).FullName, at = code + ", queue " + mode;
                var shell = new Shell(home,new Preferences { onboarded = true, language = code, lastVersion = Product.Version, whatsNewSeen = Product.Version },false);
                Func<int> said = () => LogicalTexts(shell.toastHost).Count(t => t == shell.T("settingsNotSaved"));
                Func<int> days = () => Preferences.Load(home).days;
                Action settle = delegate { try { shell.SettingsSaved.Wait(); } catch (AggregateException) {} System.Threading.Thread.Sleep(50); Pump(TimeSpan.FromMilliseconds(30)); };
                string game = GraphicsSettings.PathIn(shell.SettingsHome);
                Directory.CreateDirectory(Path.GetDirectoryName(game));
                File.WriteAllText(game,"{\"format\":\"" + GraphicsSettings.Format + "\",\"version\":1,\"upscaler\":\"dlss\",\"texture_detail\":\"huge\"}");
                shell.CurrentGraphics(); shell.CurrentGraphics(); Pump(TimeSpan.FromMilliseconds(30));
                var unknown = LogicalTexts(shell.toastHost).ToList();
                need(unknown.Count(t => t == shell.T("valuesUnknown")) == 1 && unknown.Any(t => t.Contains("texture_detail") && !t.Contains("{") && !t.Contains("huge")),at + ": a value not understood, said once: " + String.Join("|",unknown));
                File.WriteAllText(game,File.ReadAllText(game).Replace("\"dlss\"","\"fsr\""));
                shell.CurrentGraphics(); Pump(TimeSpan.FromMilliseconds(30));
                need(LogicalTexts(shell.toastHost).Count(t => t == shell.T("valuesUnknown")) == 1,at + ": another setting saved, the same value still not understood: not said again");

                shell.prefs.days = 3; shell.Persist(); settle();
                need(days() == 3 && said() == 0,at + ": a write that works");

                shell.BeforeSettingsWrite = delegate { throw new IOException("The file is used by another program."); };
                for (int n = 4; n < 7; n++) { shell.prefs.days = n; shell.Persist(); settle(); }
                var words = LogicalTexts(shell.toastHost).ToList();
                need(days() == 3 && said() == 1 && words.Any(t => t.Contains(Product.Shown(home)) && t.Contains("used by another program") && !t.Contains("{")),at + ": three writes refused, said once: " + String.Join("|",words));
                shell.FinishSettings();

                shell.BeforeSettingsWrite = null; shell.prefs.days = 8; shell.Persist(); settle();
                need(days() == 8 && said() == 1,at + ": the next change writes everything");
                shell.BeforeSettingsWrite = delegate { throw new UnauthorizedAccessException("Access is denied."); };
                shell.Persist(); settle();
                need(said() == 2,at + ": a new refusal after a write that worked");
                shell.FinishSettings();
            }
        } finally { checkWrites = tracking; Environment.SetEnvironmentVariable("COROQ_SETTINGS_ASYNC",queued); Motion.Still = still; }
        Console.WriteLine("settingsRefused: settings that cannot be written are said once in " + Locale.Codes.Length + " languages, written at the next change, and never stop the launcher from closing");
    }
}
}
