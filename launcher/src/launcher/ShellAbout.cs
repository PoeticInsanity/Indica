// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[] LicenceFiles = { "LICENSE.txt", "NOTICE", "THIRD_PARTY.md" };
    internal static Action<string> LicenceProbe;
    const double LabelEnd = 12;

    void AboutSection(Panel panel) {
        var title = Headline(T("section_about"),PageTitleSize,32,P("Ink"),true); title.Margin = new Thickness(0,5,0,24);
        panel.Children.Add(title);
        panel.Children.Add(AboutBanner());

        var version = Labeled(panel,T("aboutVersion"),0);
        ValueRow(version,T("aboutLauncher"),Product.Version);
        ValueRow(version,T("aboutEngine"),EngineLine());
        ComponentRows(panel);

        var rights = Labeled(panel,T("openSourceLicences"));
        SettingLine(rights,"Coroq",LicenceButton("LICENSE.txt"),T("licenceCoroq",T("trademarkNotice")));
        BenchToolLine(rights);
        SettingLine(rights,T("aboutUpstream"),LicenceButton("NOTICE"),T("aboutUpstreamHint"));
        SettingLine(rights,T("aboutThirdParties"),LicenceButton("THIRD_PARTY.md"),T("licencesFolder"));

        var people = Labeled(panel,T("aboutCommunity"));
        LinkRow(people,T("fluxerCommunity"),Brand.Fluxer);
        LinkRow(people,"coroq.app",Brand.Site);
        SettingLine(people,T("aboutTour"),RowButton(T("aboutTourStart"),delegate { StartTour(0); },"Button","compass"),T("aboutTourHint"));
        SettingLine(people,T("firstStart"),RowButton(T("firstStartAgain"),OpenSetup));
    }
    FrameworkElement AboutBanner() {
        var brand = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Left };
        brand.Children.Add(Theme.Logo(33,BannerArt ? OnPoster("copper") : P("Copper")));
        var name = Theme.Logotype(24,P(BannerArt ? "OnArt" : "Ink"),Cyrillic ? Theme.DisplayPlain : null);
        name.Margin = new Thickness(11,0,0,0);
        brand.Children.Add(name);
        AutomationProperties.SetName(brand,"Coroq");
        var line = Words(T("tagline"),14,20,BannerArt ? OnPoster("muted") : P("Muted"),400,true); line.Margin = new Thickness(0,8,0,0);
        var banner = Banner(170,new StackPanel { Children = { brand,line } });
        banner.Margin = new Thickness(0,0,0,24);
        return banner;
    }
    StackPanel Labeled(Panel panel,string label,double above = 26) {
        var list = new StackPanel { Margin = new Thickness(0,above,0,0) };
        var said = Words(label,12.5,18,P("Faint"),500); said.Margin = new Thickness(16,0,10,6);
        list.Children.Add(said);
        panel.Children.Add(list);
        return list;
    }
    void ValueRow(Panel list,string label,string value) {
        var said = Words(value,13.5,20,P("Muted")); said.FontFamily = Mono;
        said.Margin = new Thickness(0,0,LabelEnd - Math.Max(0,Blank(said) - 1),0);
        var row = Entry(list,label,said);
        AutomationProperties.SetName(row.Host,label + ", " + value);
        RegisterSearchRow(list,row.Host,label,value,row.Label);
    }
    static double Blank(TextBlock text) {
        var face = new Typeface(text.FontFamily,text.FontStyle,text.FontWeight,text.FontStretch);
        return new FormattedText(text.Text,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,face,text.FontSize,Brushes.Black,1.0).OverhangTrailing;
    }
    void LinkRow(Panel list,string label,string address) { SettingLine(list,label,LinkButton(label,address)); }
    Button LinkButton(string label,string address) {
        var open = RowButton(T("open"),delegate { Open(address); },"Ghost","external-link");
        AutomationProperties.SetName(open,T("open") + ", " + label);
        return open;
    }
    void BenchToolLine(Panel list) {
        string before = T("playBench") + " " + T("benchPowered") + " ";
        var name = SettingLine(list,before + ProductNames.BenchTool,LinkButton(ProductNames.BenchTool,ProductNames.BenchToolPage),T("benchAuthors")).Label;
        var mark = BenchEmblem.Draw(16); mark.Margin = new Thickness(0,0,5,0);
        AutomationProperties.SetName(name,before + ProductNames.BenchTool);
        name.Inlines.Clear();
        name.Inlines.Add(new Run(before));
        name.Inlines.Add(new InlineUIContainer(mark) { BaselineAlignment = BaselineAlignment.Center });
        name.Inlines.Add(new Run(ProductNames.BenchTool));
    }
    Button LicenceButton(string file) {
        string path = Path.Combine(Product.Base,file);
        return demo || File.Exists(path) ? RowButton(file == "LICENSE.txt" ? "LICENSE" : file,delegate { OpenLicenceFile(path); },"Ghost","file-text") : null;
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
