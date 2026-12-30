// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    internal const string TrademarkNoticeEn = "Use of the Coroq name, logo or visual identity is not permitted. The GPL-3.0 grants no trademark rights to them (section 7(e)).";
    internal static readonly string[] FormerNames = new[] { "fgryynee", "zbba nv", "ernyzbba", "zbba-znex", "zbba-ybtb", "k.pbz" }.Select(n => Rot13(n)).ToArray();
    static string Rot13(string text) {
        var result = new System.Text.StringBuilder(text.Length);
        foreach (char c in text) result.Append(c >= 'a' && c <= 'z' ? (char)('a' + (c - 'a' + 13) % 26) : c);
        return result.ToString();
    }
    static int IndexOfBytes(byte[] data,byte[] part) {
        for (int i = 0; i + part.Length <= data.Length; i++) {
            int j = 0;
            while (j < part.Length && data[i + j] == part[j]) j++;
            if (j == part.Length) return i;
        }
        return -1;
    }
    internal static string FormerNameInFile(string path) {
        byte[] data = File.ReadAllBytes(path);
        for (int i = 0; i < data.Length; i++) if (data[i] >= 'A' && data[i] <= 'Z') data[i] = (byte)(data[i] + 32);
        return FormerNames.FirstOrDefault(n => IndexOfBytes(data,System.Text.Encoding.ASCII.GetBytes(n)) >= 0 || IndexOfBytes(data,System.Text.Encoding.Unicode.GetBytes(n)) >= 0);
    }
    internal static bool AllowedAddress(string url) {
        Uri uri;
        if (String.IsNullOrEmpty(url) || !Uri.TryCreate(url,UriKind.Absolute,out uri) || uri.Scheme != Uri.UriSchemeHttps || uri.UserInfo.Length > 0) return false;
        if (!uri.IsDefaultPort) return false;
        return uri.Host == "github.com" && uri.AbsolutePath == "/PoeticInsanity/Indica/releases" && uri.Query.Length == 0 && uri.Fragment.Length == 0;
    }
    static string FormerNameIn(string text) {
        if (text == null) return null;
        return FormerNames.FirstOrDefault(n => text.IndexOf(n,StringComparison.OrdinalIgnoreCase) >= 0);
    }
    static readonly Regex WebAddress = new Regex(@"https?://|coroq\.app|fluxer|discord\.gg|discord\.com|radicle",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static string VisibleCoroq(string text) {
        if (text == null) return null;
        return Regex.IsMatch(text,@"(?<![A-Za-z0-9_-])Coroq(?![A-Za-z0-9_-])",RegexOptions.CultureInvariant) ? "the Coroq product name" : null;
    }

    internal static void AboutClean46Checks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("aboutClean46: " + what); };
        need(!String.IsNullOrEmpty(Product.Version) && !String.IsNullOrEmpty(Product.DisplayVersion) && Product.DisplayVersion == Product.ForDisplay(Product.Version),
            "the semantic and visible app versions are set (" + Product.Version + " / " + Product.DisplayVersion + ")");
        need(Product.ForDisplay("0.3.0-rc.2") == "0.3.0 RC.2" && Product.ForDisplay("0.4.0-alpha.1") == "0.4.0 Alpha 1" && Product.ForDisplay("0.3.3") == "0.3.3" && Product.ForDisplay("1.4.2") == "1.4.2","the version display helper");
        string en = new Locale("en","en").T("trademarkNotice");
        need(en == TrademarkNoticeEn,"en: the notice word for word (" + en + ")");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(l.Code == code,code + ": loaded as " + l.Code);
            string notice = l.Strings.ContainsKey("trademarkNotice") ? l.Strings["trademarkNotice"] : "";
            need(notice.Contains("Coroq") && notice.Contains("GPL-3.0") && notice.Contains("7(e)") && (code == "en" || notice != en),code + ": the notice " + notice);
            string own = l.T("licenceIndica",notice);
            need(own.StartsWith("GPL-3.0-or-later",StringComparison.Ordinal) && own.Contains("\u00A9") && own.EndsWith(notice,StringComparison.Ordinal),code + ": the license's line " + own);
            foreach (string key in new[]{ "aboutUpstream","aboutUpstreamHint","aboutThirdParties","licencesFolder" })
                need(l.T(key).Length > 0 && (code == "en" || l.T(key) != new Locale("en","en").T(key)),code + ": " + key + " " + l.T(key));
            need(l.T("licencesFolder").Contains("licenses"),code + ": the folder of the license texts named " + l.T("licencesFolder"));
            need(!l.Strings.ContainsKey("fluxerCommunity"),code + ": the old Fluxer community key is still present");
            foreach (var pair in l.Strings) {
                need(FormerNameIn(pair.Value) == null,code + ": " + pair.Key + " names " + FormerNameIn(pair.Value));
                need(!WebAddress.IsMatch(pair.Value),code + ": " + pair.Key + " carries an external link or community host: " + pair.Value);
                need(pair.Key == "licenceIndica" || pair.Key == "trademarkNotice" || pair.Key == "aboutCreditCoroq" || pair.Key == "aboutCreditCoroqText" || VisibleCoroq(pair.Value) == null,
                    code + ": " + pair.Key + " names " + VisibleCoroq(pair.Value) + " outside the legal notices");
            }
            foreach (var pair in GameMenu.Texts(code)) {
                need(FormerNameIn(pair.Value) == null,code + ": menu " + pair.Key + " names " + FormerNameIn(pair.Value));
                need(!WebAddress.IsMatch(pair.Value),code + ": menu " + pair.Key + " carries an external link or community host: " + pair.Value);
                need(pair.Key == "menu.about.authors.value" || pair.Key == "menu.about.license.help" || VisibleCoroq(pair.Value) == null,
                    code + ": menu " + pair.Key + " names " + VisibleCoroq(pair.Value) + " outside the legal notices");
            }
        }
        var assembly = Assembly.GetExecutingAssembly();
        foreach (string name in assembly.GetManifestResourceNames().Where(n => n.EndsWith(".json",StringComparison.OrdinalIgnoreCase))) {
            using (var reader = new StreamReader(assembly.GetManifestResourceStream(name))) {
                string text = reader.ReadToEnd();
                need(FormerNameIn(text) == null,"the resource " + name + " names " + FormerNameIn(text));
            }
        }
        using (var reader = new StreamReader(assembly.GetManifestResourceStream("error-codes.json"))) {
            string codes = reader.ReadToEnd();
            need(VisibleCoroq(codes) == null,"the error codes name " + VisibleCoroq(codes));
            need(!WebAddress.IsMatch(codes),"the error codes carry an external link");
        }
        foreach (string bad in new[]{ "https://coroq.app", "https://www.coroq.app/", "https://fluxer.gg/ofsm2vQL", "https://discord.gg/example",
            "https://discord.com/invite/example", "https://radicle.xyz", "https://github.com/PoeticInsanity/Indica", "http://github.com/PoeticInsanity/Indica/releases",
            "https://github.com/Other/Indica/releases" })
            need(!AllowedAddress(bad),"a refused address was allowed: " + bad);
        var kept = typeof(Brand).GetFields(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)
            .Where(f => f.IsLiteral && f.FieldType == typeof(string)).ToList();
        foreach (var field in kept) need(AllowedAddress((string)field.GetRawConstantValue()),"Brand." + field.Name + " = " + field.GetRawConstantValue());
        need(kept.Count == 1 && (string)kept[0].GetRawConstantValue() == Brand.Site && kept[0].Name == "Site","Brand keeps only the Indica releases page");
        need(typeof(Brand).GetField("Fluxer",BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic) == null,"Brand has no Fluxer address");
        string program = assembly.Location;
        string named = File.Exists(program) ? FormerNameInFile(program) : "nothing, the file is missing";
        need(named == null,"the executable " + program + " names " + named);
        Console.WriteLine("aboutClean46: the trademark notice in " + Locale.Codes.Length + " languages (English word for word), the license and its holders, the upstream projects and the third parties, no former maker in any text, Brand's "
            + kept.Count + " address on the Indica releases page (no coroq.app, Fluxer or other community link), Coroq only in the legal notices of the texts and error codes, no former maker in the executable (ASCII or UTF-16)");
    }

    internal static void AboutClean46WindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("aboutClean46: " + what); };
        var created = new List<string>();
        foreach (string name in LicenceFiles) {
            string path = Path.Combine(Product.Base,name);
            if (!File.Exists(path)) { File.WriteAllText(path,name + "\r\n"); created.Add(path); }
        }
        var opened = new List<string>();
        OpenProbe = url => opened.Add(url);
        LicenceProbe = path => opened.Add(path);
        int clicked = 0;
        try {
            foreach (string code in Locale.Codes) {
                var shell = ShellIn(home,new Preferences { onboarded = true, language = code });
                shell.lastPageFailure = null;
                var about = new StackPanel();
                shell.BuildSection("about",about);
                need(shell.lastPageFailure == null && about.Children.Count > 0,code + ": About built" + (shell.lastPageFailure == null ? "" : ": " + shell.lastPageFailure.Message));
                var words = LogicalTexts(about).Where(t => t != null).ToList();
                need(words.Contains(Tied(shell.T("licenceIndica",shell.T("trademarkNotice")))),code + ": the license and the trademark notice shown");
                need(code != "en" || words.Any(w => w.EndsWith(TrademarkNoticeEn,StringComparison.Ordinal)),"en: the notice shown word for word");
                foreach (string key in new[]{ "aboutUpstreamHint","licencesFolder","benchAuthors","tagline" }) need(words.Contains(Tied(shell.T(key))),code + ": " + key + " shown");
                foreach (string said in words) {
                    need(FormerNameIn(said) == null,code + ": About says " + said);
                    need(!WebAddress.IsMatch(said),code + ": About shows an external address or community name: " + said);
                }
                need(!words.Any(w => w.IndexOf("Fluxer",StringComparison.OrdinalIgnoreCase) >= 0),code + ": About still names Fluxer");
                need(words.Any(w => w.Contains(Product.DisplayVersion)) && !words.Any(w => w.Contains("0.3.1")) && !words.Any(w => w.Contains("0.3.0")) && !words.Any(w => w.Contains("0.3.0-rc.2")) && !words.Any(w => w.Contains("1.4.2")),code + ": About shows the " + Product.DisplayVersion + " app version and no old or prerelease product version");
                var buttons = LogicalAll<Button>(about).ToList();
                foreach (var b in buttons) {
                    string name = NameOf(b);
                    need(FormerNameIn(name) == null && FormerNameIn(b.ToolTip as string) == null,code + ": a button " + name);
                    need(name.IndexOf("Fluxer",StringComparison.OrdinalIgnoreCase) < 0 && VisibleCoroq(name) == null,code + ": a button names Coroq or Fluxer (" + name + ")");
                    need(name != "Git" && name != shell.T("reportIssue"),code + ": no forge's button (" + name + ")");
                    if (name == shell.T("firstStartAgain")) continue;
                    opened.Clear();
                    b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    clicked++;
                    foreach (string target in opened)
                        need(AllowedAddress(target) || LicenceFiles.Any(f => target == Path.Combine(Product.Base,f)),code + ": " + name + " opens " + target);
                }
                foreach (string file in LicenceFiles) {
                    string label = file == "LICENSE.txt" ? "LICENSE" : file;
                    var b = buttons.FirstOrDefault(x => NameOf(x) == label);
                    need(b != null,code + ": the " + label + " button");
                    opened.Clear();
                    b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    need(opened.Count == 1 && opened[0] == Path.Combine(Product.Base,file),code + ": " + label + " opens " + String.Join(",",opened));
                }
                foreach (var link in new[]{
                    new KeyValuePair<string,string>("Indica releases",Brand.Site) }) {
                    var b = buttons.FirstOrDefault(x => NameOf(x) == shell.T("open") + ", " + link.Key);
                    need(b != null,code + ": the " + link.Key + " button");
                    opened.Clear();
                    b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    need(opened.Count == 1 && opened[0] == link.Value,code + ": " + link.Key + " opens " + String.Join(",",opened));
                }
            }
        } finally {
            OpenProbe = null;
            LicenceProbe = null;
            foreach (string path in created) { try { File.Delete(path); } catch (IOException) {} catch (UnauthorizedAccessException) {} }
        }
        Console.WriteLine("aboutClean46 (window): About in " + Locale.Codes.Length + " languages with the trademark notice and no former maker, " + clicked
            + " buttons clicked, each opening the Indica releases page or the package's LICENSE, NOTICE or THIRD_PARTY.md, no Fluxer or Coroq product button");
    }
}
}
