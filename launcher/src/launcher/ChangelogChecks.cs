// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class ChangelogChecks {
    const string Channel = "testers";

    internal static void Run() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("changelogTolerant: " + what); };
        Func<string,byte[]> withReleases = value => Encoding.UTF8.GetBytes("{\"format\":\"coroq-changelog\",\"version\":1,\"product\":\"" + ProductNames.Id + "\",\"channel\":\""
            + Channel + "\",\"generated\":\"2026-12-09T20:00:00Z\",\"releases\":" + value + "}");
        Func<IEnumerable<string>,byte[]> payloadOf = releases => withReleases("[" + String.Join(",",releases) + "]");
        Func<byte[],string> plain = payload => Encoding.UTF8.GetString(payload);
        Func<Dictionary<string,object>,string> json = r => Files.Json.Serialize(r);
        string[] languages = {"fr","en","de","es","it","pt-BR","ru"};
        Func<string,int,int,Dictionary<string,object>> release = (version,entries,chars) => {
            var highlights = new Dictionary<string,object>(); var notes = new Dictionary<string,object>();
            foreach (string l in languages) {
                string language = l;
                Func<string,List<object>> lines = g => Enumerable.Range(1,entries).Select(i => (object)Words(language + " " + g + " " + i + " of " + version,chars)).ToList();
                highlights[language] = new Dictionary<string,object> { {"title","Title " + version}, {"items",lines("highlight")} };
                notes[language] = new Dictionary<string,object> { {"new",lines("new")}, {"improved",lines("improved")}, {"fixed",lines("fixed")}, {"known",lines("known")} };
            }
            return new Dictionary<string,object> { {"version",version}, {"date","2026-12-09"}, {"channel",Channel}, {"highlights",highlights}, {"notes",notes} };
        };
        Func<Dictionary<string,object>,string,string,Dictionary<string,object>> part = (r,field,language) => (Dictionary<string,object>)((Dictionary<string,object>)r[field])[language];

        int most = Changelog.MaxChars;
        need(Changelog.Fit(null) == null && Changelog.Fit(Words("x",most)) == Words("x",most),"a line of " + most + " characters kept as it is");
        string fitted = Changelog.Fit(Words("x",most + 1));
        need(fitted.Length <= most && fitted.EndsWith(Changelog.Ellipsis,StringComparison.Ordinal),"a line of " + (most + 1) + " characters cut, \"…\" at the end");

        string longLine = Words("A long line",600), pairs = String.Concat(Enumerable.Repeat("\uD83D\uDE00",300));
        var first = release("0.3.1-test.33",3,120);
        part(first,"notes","en")["fixed"] = new List<object> { "Before", longLine, "After" };
        part(first,"notes","en")["known"] = new List<object> { pairs };
        part(first,"highlights","fr")["title"] = Words("Un titre",600);
        part(first,"highlights","en")["image"] = "https://example.net/33.png";
        var three = new List<string> { json(first), json(release("0.3.1-test.32",3,120)), json(release("0.3.1-test.31",3,120)) };
        byte[] good = payloadOf(three);
        string goodText = plain(good);
        var file = Changelog.Open(goodText,Channel);
        need(file != null && file.releases.Select(r => r.version).SequenceEqual(new[]{"0.3.1-test.33","0.3.1-test.32","0.3.1-test.31"}),"a line of 600 characters: the file read, every release kept");
        var fixedEn = file.releases[0].notes["en"].@fixed;
        need(fixedEn.Count == 3 && fixedEn[0] == "Before" && fixedEn[2] == "After","the lines around it kept as they are");
        string cut = fixedEn[1];
        need(cut.Length <= most && cut.Length > most - 80 && cut.EndsWith(Changelog.Ellipsis,StringComparison.Ordinal)
            && longLine.StartsWith(cut.Substring(0,cut.Length - 1),StringComparison.Ordinal) && longLine[cut.Length - 1] == ' ',"the long line cut at a space, \"…\" at the end: " + cut);
        string pairCut = file.releases[0].notes["en"].known[0];
        need(pairCut.Length <= most && pairCut.EndsWith(Changelog.Ellipsis,StringComparison.Ordinal) && (pairCut.Length - 1) % 2 == 0
            && pairs.StartsWith(pairCut.Substring(0,pairCut.Length - 1),StringComparison.Ordinal),"a line of UTF-16 pairs cut between two of them (" + pairCut.Length + " characters)");
        var titleFr = file.releases[0].highlights["fr"].title;
        need(titleFr.Length <= most && titleFr.EndsWith(Changelog.Ellipsis,StringComparison.Ordinal) && file.releases[0].highlights["en"].title == "Title 0.3.1-test.33","a title of 600 characters cut, the other languages' as they are");
        need(file.releases[0].notes["de"].@new.Count == 3 && file.releases[1].notes["en"].@fixed.SequenceEqual(((List<object>)part(release("0.3.1-test.32",3,120),"notes","en")["fixed"]).Cast<string>()),
            "the other languages and releases kept word for word");
        need(file.SetAside.Count == 3 && file.SetAside.Any(s => s.StartsWith("v0.3.1-test.33 notes.en.fixed: 1 line(s) cut",StringComparison.Ordinal))
            && file.SetAside.Any(s => s.StartsWith("v0.3.1-test.33 highlights.fr.title: cut",StringComparison.Ordinal)),"what was cut said for launcher.log: " + String.Join(" | ",file.SetAside));

        string text = goodText;
        need(Changelog.Open(Files.Json.Serialize(new Dictionary<string,object> { {"payload",Convert.ToBase64String(good)}, {"signatures",new List<object>()} }),Channel) == null,
            "a file in the former wrapped form: refused whole");
        need(Changelog.Open("not json",Channel) == null && Changelog.Open(plain(Encoding.UTF8.GetBytes("{ not json")),Channel) == null
            && Changelog.Open(plain(new byte[]{0xff,0xfe,0x7b}),Channel) == null,"unreadable JSON: refused whole");
        need(Changelog.Open(goodText,"beta") == null && Changelog.Open(text.Replace("\"coroq-changelog\"","\"other\""),Channel) == null
            && Changelog.Open(text.Replace("\"version\":1,","\"version\":2,"),Channel) == null
            && Changelog.Open(plain(withReleases("{\"0\":" + three[0] + "}")),Channel) == null && Changelog.Open(plain(withReleases("null")),Channel) == null,
            "another channel, format or version, releases not a list or absent: refused whole");

        var many = release("0.3.1-test.20",3,100);
        part(many,"notes","en")["new"] = Enumerable.Range(1,Changelog.MaxEntries + 5).Select(i => (object)("Entry " + i)).ToList();
        part(many,"notes","en")["improved"] = "not a list";
        part(many,"notes","en")["fixed"] = new List<object> { "Kept", null, 12, new Dictionary<string,object>(), "Kept too" };
        part(many,"highlights","en")["title"] = 7;
        many["date"] = 20261209;
        var bounds = new List<string> {
            json(release("0.3.1-test.22",3,100)),
            json(new Dictionary<string,object> { {"version",""}, {"notes",new Dictionary<string,object>()} }),
            json(new Dictionary<string,object> { {"version",new string('9',65)} }),
            json(new Dictionary<string,object> { {"version",21} }),
            "\"not a release\"",
            "null",
            json(many),
            json(new Dictionary<string,object> { {"version","0.3.1-test.19"}, {"highlights","not an object"},
                {"notes",new Dictionary<string,object> { {"en","not an object"}, {"fr",null} }} }),
        };
        var kept = Changelog.Open(plain(payloadOf(bounds)),Channel);
        need(kept != null && kept.releases.Select(r => r.version).SequenceEqual(new[]{"0.3.1-test.22","0.3.1-test.20","0.3.1-test.19"}),
            "releases without a proper version (empty, 65 characters, a number, not an object) set aside, the others kept in order");
        var m = kept.releases[1].notes["en"];
        need(m.@new.Count == Changelog.MaxEntries && m.@new[0] == "Entry 1" && m.@new[Changelog.MaxEntries - 1] == "Entry " + Changelog.MaxEntries,
            (Changelog.MaxEntries + 5) + " entries: the first " + Changelog.MaxEntries + " kept");
        need(m.improved == null && m.@fixed.SequenceEqual(new[]{"Kept","Kept too"}) && m.known.Count == 3,"a group of the wrong type set aside, entries of the wrong type set aside, the others kept");
        need(kept.releases[1].date == null && kept.releases[1].highlights["en"].title == null && kept.releases[1].highlights["en"].items.Count == 3
            && kept.releases[1].notes["fr"].@new.Count == 3,"fields of the wrong type set aside, the rest of the release kept");
        need(kept.releases[2].highlights == null && kept.releases[2].notes != null && kept.releases[2].notes.Count == 0,"highlights and notes not objects: set aside, the release kept");
        foreach (string said in new[]{ "release #2 set aside", "release #3 set aside", "release #4 set aside", "release #5 set aside: not an object", "release #6 set aside",
            "v0.3.1-test.20.date set aside: not text", "v0.3.1-test.20 highlights.en.title set aside: not text", "v0.3.1-test.20 notes.en.new: 5 entry(ies) past",
            "v0.3.1-test.20 notes.en.improved set aside: not a list", "v0.3.1-test.20 notes.en.fixed: 3 entry(ies) not text", "v0.3.1-test.19.highlights set aside: not an object",
            "v0.3.1-test.19 notes.en set aside: not an object" })
            need(kept.SetAside.Any(s => s.StartsWith(said,StringComparison.Ordinal)),"set aside and said: " + said + " (" + String.Join(" | ",kept.SetAside) + ")");
        var crowd = Enumerable.Range(0,Changelog.MaxReleases + 5).Select(i => json(new Dictionary<string,object> { {"version","0.0." + (300 - i)} })).ToList();
        var crowded = Changelog.Open(plain(payloadOf(crowd)),Channel);
        need(crowded != null && crowded.releases.Count == Changelog.MaxReleases && crowded.releases[0].version == "0.0.300"
            && crowded.releases[Changelog.MaxReleases - 1].version == "0.0." + (300 - Changelog.MaxReleases + 1) && crowded.SetAside.Any(s => s.StartsWith("5 release(s) past",StringComparison.Ordinal)),
            (Changelog.MaxReleases + 5) + " releases: the newest " + Changelog.MaxReleases + " kept");
        need(Changelog.Open(plain(payloadOf(new[]{ "\"x\"", "{}" })),Channel) == null,"no release could be kept: refused whole, the kept file stays");
        var empty = Changelog.Open(plain(payloadOf(new string[0])),Channel);
        need(empty != null && empty.releases.Count == 0,"an empty list of releases: read, as before");

        Func<int,List<string>> upTo = size => {
            var list = new List<string>(); int bytes = payloadOf(new string[0]).Length;
            for (int i = 0; ; i++) {
                string r = json(release("0.3.1-test." + (900 - i),10,180));
                int more = Encoding.UTF8.GetByteCount(r) + 1;
                if (bytes + more > size) return list;
                list.Add(r); bytes += more;
            }
        };
        var half = upTo(500 * 1024);
        byte[] near = payloadOf(half);
        var read = Changelog.Open(plain(near),Channel);
        need(near.Length > 400 * 1024 && near.Length <= 500 * 1024 && read != null && read.releases.Count == half.Count && read.SetAside.Count == 0,
            "500 KiB of releases (" + near.Length + " bytes, " + half.Count + " releases): read whole");
        var full = upTo(Changelog.MaxBytes);
        byte[] edge = payloadOf(full);
        string edgeText = plain(edge);
        var big = Changelog.Open(edgeText,Channel);
        need(edge.Length > Changelog.MaxBytes - 100 * 1024 && edge.Length <= Changelog.MaxBytes && Encoding.UTF8.GetByteCount(edgeText) <= Changelog.MaxBytes
            && big != null && big.releases.Count == full.Count && big.SetAside.Count == 0,"just under the hard limit (" + edge.Length + " bytes, " + full.Count + " releases): read whole");
        full.Add(json(release("0.3.1-test.1",20,180)));
        byte[] over = payloadOf(full);
        need(over.Length > Changelog.MaxBytes && Changelog.Parse(over,Channel) != null && Changelog.Open(plain(over),Channel) == null,
            "over the hard limit (" + over.Length + " bytes): refused whole");
        need(Changelog.Open(new string(' ',Changelog.MaxBytes + 1),Channel) == null,"a text over MaxBytes: refused before it is read");
        Console.WriteLine("changelogTolerant: a line of 600 characters cut alone (at a space, between UTF-16 pairs, \"…\"), the rest kept word for word; "
            + "entries past " + Changelog.MaxEntries + ", fields of the wrong type and releases without a proper version set aside alone, said for launcher.log; past "
            + Changelog.MaxReleases + " releases the oldest go; " + near.Length + " and " + edge.Length + " bytes read; refused whole: the former wrapped form, "
            + "unreadable JSON, another channel or format, over " + Changelog.MaxBytes + " bytes");
    }
    static string Words(string head,int length) {
        var text = new StringBuilder(head);
        while (text.Length < length) text.Append(" word").Append(text.Length % 7);
        return text.ToString(0,length);
    }
}
}
