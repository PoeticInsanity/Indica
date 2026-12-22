// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[] LicenceFiles = { "LICENSE.txt", "NOTICE", "THIRD_PARTY.md" };
    internal static Action<string> LicenceProbe;

    void AboutSection(Panel panel) {
        var brand = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(16,2,10,20) };
        brand.Children.Add(Theme.Logo(34,P("Copper")));
        var name = Theme.Logotype(24,P("Ink"),Cyrillic ? Theme.DisplayPlain : null);
        name.Margin = new Thickness(14,0,0,0); name.VerticalAlignment = VerticalAlignment.Center;
        brand.Children.Add(name);
        AutomationProperties.SetName(brand,"Coroq");
        panel.Children.Add(brand);

        var facts = new StackPanel();
        panel.Children.Add(facts);
        FactLine(facts,T("aboutLauncher"),Product.Version);
        FactLine(facts,T("aboutEngine"),EngineLine());
        ComponentRows(panel);

        var more = RowGroup(panel);
        SettingLine(more,T("firstStart"),RowButton(T("firstStartAgain"),OpenSetup));
        var fluxer = Small(IconBtn(T("fluxerCommunity"),delegate { Open(Brand.Fluxer); },"Button",Brand.FluxerMark));
        SettingLine(more,T("aboutCommunity"),Beside(fluxer,RowButton("coroq.app",delegate { Open(Brand.Site); },"Button","globe")));

        var rights = RowGroup(panel,T("openSourceLicences"));
        PlainLine(rights,T("licencesStatement"));
        PlainLine(rights,T("benchCredit"));
        PlainLine(rights,T("trademarkNotice"));
        PlainLine(rights,T("licencesFolder"));
        var files = new List<UIElement>();
        foreach (string file in LicenceFiles) {
            string path = Path.Combine(Product.Base,file);
            if (demo || File.Exists(path)) files.Add(RowButton(Path.GetFileNameWithoutExtension(file) == "LICENSE" ? "LICENSE" : file,delegate { OpenLicenceFile(path); },"Button","file-text"));
        }
        if (files.Count > 0) rights.Children.Add(new Flow(files) { Margin = new Thickness(16,8,10,0) });
    }
    string EngineLine() {
        string number = demo ? Product.Version : ComponentFiles.VersionOf(EnginePath);
        return number == null ? EngineVersion : number + " (" + EngineVersion + ")";
    }
    void OpenLicenceFile(string path) {
        if (LicenceProbe != null) { LicenceProbe(path); return; }
        if (demo || !File.Exists(path)) return;
        Process.Start(new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),"notepad.exe"),"\"" + path + "\"") { UseShellExecute = false });
    }
}
}
