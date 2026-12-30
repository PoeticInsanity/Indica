// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed partial class Shell {
    static void NeedNews(bool ok,string what) { if (!ok) throw new InvalidOperationException("whatsNewPackaged: " + what); }

    internal static string ShippedChangelog() {
        string beside = Path.Combine(Product.Base,Changelog.CacheName);
        if (File.Exists(beside)) return beside;
        string docs = GuideFolder();
        string tree = docs == null ? null : Path.Combine(Path.GetDirectoryName(docs),Changelog.CacheName);
        return tree != null && File.Exists(tree) ? tree : null;
    }
    internal static string ChangelogText(string channel,string generated,IEnumerable<ChangelogRelease> releases,string product = "indica",string format = "coroq-changelog",int level = 1) {
        return Files.Json.Serialize(new Dictionary<string,object> { {"format",format}, {"version",level}, {"product",product}, {"channel",channel},
            {"generated",generated}, {"releases",releases.ToList()} });
    }
    internal static ChangelogRelease ChangelogNote(string version,string line) {
        return new ChangelogRelease { version = version, date = "2026-12-30", channel = "stable",
            notes = new Dictionary<string,ChangelogNotes> { {"en",new ChangelogNotes { @new = new List<string> { line } }} } };
    }

    static readonly Regex NotSaid = new Regex(String.Join("|",new[]{ "pnyinqbf", "fgryynee", "pynhqr", "naguebcvp", "tvguho", "iventr" }.Select(Rot13))
        + "|\\b" + Rot13("zbba") + "\\b|\\bsign(ed|ature|atures|ing)?\\b|sign[ée]|signiert|signatur|firmad|firmat|assinad|assinatura|подпис|podpis|签名",
        RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

    static readonly Regex Import = new Regex("import|\u0438\u043C\u043F\u043E\u0440\u0442|\u5BFC\u5165",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

    static void ShippedNotes(ChangelogFile file) {
        NeedNews(file != null && file.SetAside.Count == 0,"the shipped changelog.json read whole" + (file == null ? "" : " (" + String.Join(" | ",file.SetAside) + ")"));
        NeedNews(file.format == "coroq-changelog" && file.version == 1 && ProductNames.IsProduct(file.product) && file.channel == "stable","the shipped file: coroq-changelog 1, Indica, stable");
        var numbers = file.releases.Select(r => ReleaseNumber.Parse(r.version)).ToList();
        NeedNews(numbers.Count >= 2 && numbers.All(n => n != null) && Enumerable.Range(1,numbers.Count - 1).All(i => numbers[i - 1] > numbers[i] && String.CompareOrdinal(file.releases[i - 1].date,file.releases[i].date) >= 0)
            && file.releases.All(r => Regex.IsMatch(r.date,@"\A20\d\d-\d\d-\d\d\z") && r.channel == "stable"),
            "the releases, newest first, dated, stable (" + String.Join(", ",file.releases.Select(r => r.version + " " + r.date + " " + r.channel)) + ")");
        foreach (var r in file.releases) {
            var en = r.notes["en"];
            var enHigh = r.highlights["en"];
            foreach (string lang in InterfaceLanguages.Bundled) {
                string at = r.version + " " + lang;
                NeedNews(r.notes.ContainsKey(lang) && r.highlights.ContainsKey(lang),at + ": notes and highlights");
                var n = r.notes[lang]; var h = r.highlights[lang];
                foreach (string g in Changelog.Groups)
                    NeedNews((n.Group(g) ?? new List<string>()).Count == (en.Group(g) ?? new List<string>()).Count,at + "." + g + ": as many lines as in English");
                NeedNews(!String.IsNullOrWhiteSpace(h.title) && h.items.Count == enHigh.items.Count && h.items.Count >= 3,at + ": a title and its highlights");
                var lines = Changelog.Groups.SelectMany(g => n.Group(g) ?? new List<string>()).Concat(h.items).Concat(new[]{ h.title }).ToList();
                foreach (string line in lines) {
                    NeedNews(line == line.Trim() && line.Length > 0 && line.Length <= Changelog.MaxChars && line.IndexOf('/') < 0 && line.IndexOf('\\') < 0,
                        at + ": a line the CLI shows whole: " + line);
                    NeedNews(!NotSaid.IsMatch(line),at + ": a name or word left out of the notes: " + line);
                    int named = Regex.Matches(line,"Kelvaroq").Count;
                    bool fork = r.version == "1.2.7" && (line == h.title || line == n.@new[0]);
                    NeedNews(named == 0 || (named == 1 && (Import.IsMatch(line) || fork)),at + ": Kelvaroq only as its import or the fork: " + line);
                }
                if (lang == "fr") NeedNews(lines.All(l => l.IndexOf('\'') < 0 && !Regex.IsMatch(l,@"[^\u00a0\u202f][:;?!»]|«[^\u00a0\u202f]")),at + ": French typography: " + String.Join(" | ",lines.Where(l => l.IndexOf('\'') >= 0 || Regex.IsMatch(l,@"[^\u00a0\u202f][:;?!»]|«[^\u00a0\u202f]"))));
            }
        }
    }

    static List<string> NewsTexts(Shell shell) { return LogicalTexts(shell.NewsPage()).Where(t => t != null).ToList(); }

    internal static void WhatsNewPackagedChecks(string root) {
        UiContext();
        Motion.Still = true;
        string shipped = ShippedChangelog();
        NeedNews(shipped != null,"changelog.json beside the program or in the tree");
        string packagedBefore = Changelog.PackagedForTests, channelBefore = Changelog.ChannelForTests;
        string home = Path.Combine(root,"whatsnew","Roaming","Indica"), cache = Path.Combine(home,Changelog.CacheName);
        Directory.CreateDirectory(home);
        int languages = 0, bad = 0;
        try {
            Changelog.ChannelForTests = null;
            Changelog.PackagedForTests = shipped;
            NeedNews(!File.Exists(cache),"no cache at start");
            var file = Changelog.Packaged(false);
            ShippedNotes(file);
            var preview = Changelog.Packaged(true);
            var versions = file.releases.Select(r => r.version).ToList();
            string newest = versions[0], oldest = versions[versions.Count - 1];
            NeedNews(preview != null && preview.releases.Count == versions.Count,"the preview channel reads the stable notes too");
            NeedNews(Changelog.Cached(home,false) != null && Changelog.Cached(home,false).releases.Count == versions.Count,"no cache: the packaged notes");

            string installed = versions.Contains(Product.Version) ? Product.Version : newest;
            foreach (string lang in Locale.Codes) {
                var shell = ShellIn(home,new Preferences { onboarded = true, language = lang });
                var texts = NewsTexts(shell);
                NeedNews(versions.All(v => texts.Contains(ProductNames.Product + " " + v)) && !texts.Contains(shell.T("newsNone")) && texts.Contains(shell.T("newsEarlier")),lang + ": What's new lists " + String.Join(", ",versions));
                Func<ChangelogRelease,List<string>> told = r => Changelog.Groups.SelectMany(g => r.notes[lang].Group(g) ?? new List<string>()).Select(Tied).ToList(), brought = r => r.highlights[lang].items.Select(Tied).ToList();
                var open = file.releases.First(r => r.version == installed);
                var known = (open.notes[lang].known ?? new List<string>()).Select(Tied).ToList();
                NeedNews(brought(open).All(texts.Contains) && known.All(texts.Contains) && texts.Contains(shell.T("newsGroup_known")) == known.Count > 0,
                    lang + ": what this version brings and what does not work yet (missing: " + String.Join(" | ",brought(open).Concat(known).Where(l => !texts.Contains(l))) + ")");
                NeedNews(file.releases.Where(r => r != open).All(r => texts.Contains(Tied(r.highlights[lang].title))),lang + ": each other version with its title");
                shell.newsOpen.Add(installed);
                texts = NewsTexts(shell);
                NeedNews(told(open).All(texts.Contains) && Changelog.Groups.All(g => texts.Contains(shell.T("newsGroup_" + g)) == ((open.notes[lang].Group(g) ?? new List<string>()).Count > 0)),
                    lang + ": all the notes of this version in their groups, none empty (missing: " + String.Join(" | ",told(open).Where(l => !texts.Contains(l))) + ")");
                foreach (var r in file.releases.Where(r => r != open)) {
                    NeedNews(!told(r).Except(told(open)).Any(texts.Contains),lang + ": " + r.version + " folded");
                    shell.newsOpen.Add(r.version); shell.newsShown = r.version;
                    NeedNews(told(r).Concat(brought(r)).All(NewsTexts(shell).Contains),lang + ": " + r.version + " opens");
                    shell.newsShown = null;
                }
                languages++;
            }

            var newer = new List<ChangelogRelease> { ChangelogNote("9.9.9","Cache note") };
            newer.AddRange(file.releases);
            File.WriteAllText(cache,ChangelogText("stable","2027-01-02T00:00:00Z",newer));
            var read = Changelog.Cached(home,false);
            NeedNews(read != null && read.releases.Select(r => r.version).SequenceEqual(new[]{ "9.9.9" }.Concat(versions)),"a newer cache wins");
            var en = ShellIn(home,new Preferences { onboarded = true, language = "en" });
            var shown = NewsTexts(en);
            NeedNews(shown.Contains(ProductNames.Product + " 9.9.9") && !shown.Contains("Cache note") && shown.Contains(ProductNames.Product + " " + newest),"What's new names the coming version, folded");
            en.newsShown = "9.9.9";
            NeedNews(NewsTexts(en).Contains("Cache note"),"the coming version's notes open");
            File.WriteAllText(cache,ChangelogText("stable","2027-01-02T00:00:00Z",new[]{ ChangelogNote(newest,"Later copy") }));
            NeedNews(Changelog.Cached(home,false).releases.Single().notes["en"].@new[0] == "Later copy","the same release, a later copy: the cache wins");
            File.WriteAllText(cache,ChangelogText("stable","2020-01-01T00:00:00Z",new[]{ ChangelogNote(newest,"Earlier copy") }));
            NeedNews(Changelog.Cached(home,false).releases.Count == versions.Count,"the same release, an earlier copy: the packaged notes win");
            File.WriteAllText(cache,ChangelogText("stable","2027-01-02T00:00:00Z",new[]{ ChangelogNote(oldest,"Old copy"), ChangelogNote("0.2.9","Older") }));
            read = Changelog.Cached(home,false);
            NeedNews(read.releases.Count == versions.Count && read.releases[0].version == newest && !NewsTexts(en).Contains("Old copy"),"an older cache: the packaged notes win");

            var wrapped = Files.Json.Serialize(new Dictionary<string,object> { {"payload",Convert.ToBase64String(Encoding.UTF8.GetBytes(ChangelogText("stable",null,newer)))}, {"signatures",new List<object>()} });
            foreach (string text in new[]{ "{", "not json", "", wrapped, ChangelogText("beta",null,newer), ChangelogText("testers",null,newer), ChangelogText("stable",null,newer,"other"),
                ChangelogText("stable",null,newer,"coroq","other"), ChangelogText("stable",null,newer,"coroq","coroq-changelog",2), "{\"format\":\"coroq-changelog\",\"version\":1,\"product\":\"coroq\",\"channel\":\"stable\",\"releases\":[\"x\",{}]}",
                new string(' ',Changelog.MaxBytes + 1) }) {
                File.WriteAllText(cache,text);
                read = Changelog.Cached(home,false);
                NeedNews(read != null && read.releases.Select(r => r.version).SequenceEqual(versions) && read.releases[0].notes["fr"].@fixed.SequenceEqual(file.releases[0].notes["fr"].@fixed),
                    "a bad cache (" + (text.Length > 40 ? text.Substring(0,40) : text) + "): the packaged notes");
                var page = NewsTexts(ShellIn(home,new Preferences { onboarded = true, language = "en" }));
                NeedNews(versions.All(v => page.Contains(ProductNames.Product + " " + v)) && !page.Contains(ProductNames.Product + " 9.9.9"),"a bad cache: What's new shows the packaged notes");
                bad++;
            }
            File.WriteAllText(cache,ChangelogText("beta",null,newer));
            NeedNews(Changelog.Cached(home,true).releases[0].version == "9.9.9","the preview channel keeps its own newer cache");

            File.Delete(cache);
            var feed = ShellIn(home,new Preferences { onboarded = true, language = "en" });
            NeedNews(feed.News.releases[0].version == newest,"before the online refresh");
            File.WriteAllText(cache,ChangelogText("stable","2027-01-02T00:00:00Z",newer));
            NeedNews(feed.News.releases[0].version == newest,"the notes kept in memory until a refresh");
            feed.FeedDone(new FeedResult { Outcome = UpdateFeed.Absent, Version = "9.9.9", Line = "test", Notes = true, When = DateTime.UtcNow },false);
            NeedNews(feed.News.releases[0].version == "9.9.9" && NewsTexts(feed).Contains(ProductNames.Product + " 9.9.9"),"after the online refresh: What's new shows the coming version");

            CliNotes(home,file,shipped,installed);
        } finally {
            Changelog.PackagedForTests = packagedBefore; Changelog.ChannelForTests = channelBefore;
            try { File.Delete(cache); } catch (IOException) {}
        }
        Console.WriteLine("whatsNewPackaged: the shipped changelog.json holds its releases in " + InterfaceLanguages.Bundled.Length + " languages; What's new shows this version's notes, the others one click away, with no cache in "
            + languages + " languages; a newer cache wins, an older one or " + bad + " bad ones fall back to it; an online refresh shows the coming version; the CLI reads the same");
    }

    static void CliNotes(string home,ChangelogFile file,string shipped,string installed) {
        string cache = Path.Combine(home,Changelog.CacheName);
        if (File.Exists(cache)) File.Delete(cache);
        FinishCheckWrites(checkWrites);
        new Preferences { language = "fr", channel = "stable", agentOn = false }.Write(home);
        Func<Dictionary<string,object>,string,bool> same = (doc,lang) => {
            var r = file.releases.First(x => x.version == (string)doc["version"]);
            var groups = (Dictionary<string,object>)doc["groups"];
            return (string)doc["language"] == lang && (string)doc["date"] == r.date
                && Changelog.Groups.All(g => ((IList)groups[g]).Cast<string>().SequenceEqual(r.notes[lang].Group(g) ?? new List<string>()));
        };
        string newest = file.releases[0].version, oldest = file.releases[file.releases.Count - 1].version;
        var first = CliChangelogChecks.Read(home,Cli.Ok,null,oldest);
        NeedNews((string)first["version"] == oldest && same(first,"fr"),"the CLI with no cache: " + oldest + " in French from the packaged notes");
        foreach (string lang in Locale.Codes) {
            var doc = CliChangelogChecks.Read(home,Cli.Ok,null,newest,"--lang",lang);
            NeedNews((string)doc["version"] == newest && same(doc,lang),"the CLI in " + lang + ": the lines What's new shows");
        }
        NeedNews((string)CliChangelogChecks.Read(home,Cli.Ok,null)["version"] == installed,"the CLI without a version: " + installed);
        var newer = new List<ChangelogRelease> { ChangelogNote("9.9.9","Cache note") };
        newer.AddRange(file.releases);
        File.WriteAllText(cache,ChangelogText("stable","2027-01-02T00:00:00Z",newer));
        var cached = CliChangelogChecks.Read(home,Cli.Ok,null,"9.9.9");
        NeedNews((string)cached["version"] == "9.9.9" && (string)((IList)((Dictionary<string,object>)cached["groups"])["new"])[0] == "Cache note","the CLI: a newer cache wins");
        File.WriteAllText(cache,"{");
        var fallen = CliChangelogChecks.Read(home,Cli.Ok,null,newest);
        NeedNews(same(fallen,"fr"),"the CLI: a bad cache falls back to the packaged notes (" + fallen["version"] + " in " + fallen["language"] + ")");
        File.WriteAllText(cache,ChangelogText("beta",null,newer));
        NeedNews(same(CliChangelogChecks.Read(home,Cli.Ok,null,newest),"fr"),"the CLI: a cache of another channel falls back to the packaged notes");
        File.Delete(cache);
        string alias = Path.Combine(Path.GetDirectoryName(home),"alias.json");
        File.WriteAllText(alias,ChangelogText("stable",null,newer));
        NeedNews(CliPromiseChecks.HardLink(cache,alias),"hard link fixture");
        try { NeedNews(same(CliChangelogChecks.Read(home,Cli.Ok,null,newest),"fr"),"the CLI: a linked cache falls back to the packaged notes"); }
        finally { File.Delete(cache); File.Delete(alias); }
        Changelog.PackagedForTests = Path.Combine(Path.GetDirectoryName(home),"no-package",Changelog.CacheName);
        CliChangelogChecks.Read(home,Cli.NoGame,"not_found");
        File.WriteAllText(cache,"{");
        CliChangelogChecks.Read(home,Cli.Refused,null);
        File.Delete(cache);
        Changelog.PackagedForTests = shipped;
    }
}

internal static class ChangelogOnlineChecks {
    const string Suite = "changelogOnline";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(Suite + ": " + what); }

    internal static void Run(string root) {
        using (new UpdateFeedChecks.Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            var bench = new UpdateFeedChecks.Bench(Path.Combine(root,"changelog-online"),new UpdateFeedChecks.Published { Version = UpdateFeedChecks.Rc2, Files = UpdateFeedChecks.Tree(UpdateFeedChecks.Rc2,true) });
            string home = Directory.CreateDirectory(Path.Combine(root,"changelog-online","home")).FullName;
            using (var server = UpdateFeedChecks.Serve(bench.Release)) {
                var r = UpdateFeed.Check(new UpdateFeed.Options { Source = bench.Source(server,"rc"), Store = bench.Store, Current = UpdateFeedChecks.Current, Channel = "rc", Home = home, Manual = true });
                Need(r.Outcome == UpdateFeed.Staged && r.NotesLine == null && !server.Seen.Any(s => s.Path.EndsWith(Changelog.CacheName,StringComparison.Ordinal)) && !File.Exists(Path.Combine(home,Changelog.CacheName)),
                    "the update check does not download release notes from a branch: " + r.Outcome + " " + r.Line);
                Need(server.Seen.Count == 2 && server.Seen[0].Path == bench.Release.FeedPath("rc") && server.Seen[1].Path == bench.Release.PayloadPath,
                    "only the signed feed and payload are requested: " + String.Join(", ",server.Seen.Select(s => s.Path)));
            }
        }
        Console.WriteLine("changelogOnline: update checks never fetch changelog.json from a branch; What's new uses the packaged changelog of the signed payload");
    }
}
}
