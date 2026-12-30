// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
// Branding guard for shipped UI, locale, setup and documentation strings. Visible occurrences of the
// former product name are refused; legal notices and technical identifiers (binary names, env vars,
// format names, namespace and ABI names) are stripped before the check.
internal static class BrandingGuardChecks {
    const string Suite = "brandGuard";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(Suite + ": " + what); }
    static readonly Regex Technical = new Regex(
        "coroq-[a-z0-9.-]+|\\.coroq-[A-Za-z0-9_<>{}.-]+|coroq_on_title_mapped|coroq_simd\\.dll|coroq_state|coroq://[A-Za-z0-9_./{}?=&-]*|" +
        "%COROQ%|COROQ_[A-Z0-9_]*|CoroqTitleInfo|Coroq contributors|clr-namespace:Coroq|global::Coroq\\.|Coroq\\.|engine: coroq <version> <commit>",
        RegexOptions.CultureInvariant);
    static readonly Regex AnyCase = new Regex("coroq",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static readonly Regex StandaloneCoroq = new Regex(@"(?<![A-Za-z0-9_])Coroq(?![A-Za-z0-9_-])",RegexOptions.CultureInvariant);
    static readonly Regex InstallerTechnical = new Regex("SignTool=coroq",RegexOptions.CultureInvariant);
    static readonly HashSet<string> LegalKeys = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
        "trademarkNotice","licenceIndica","licenceCoroq","menu.about.authors.value","menu.about.license.help",
        "aboutCreditCoroq","aboutCreditCoroqText"
    };
    // User-directed "Bring my Coroq data over" import feature wording: these exact
    // locale keys intentionally name the import source. Exact keys only, allowed
    // only when checking main launcher locale JSON; no prefix/wildcard/sibling or
    // non-locale allowance, and every other visible Coroq still fails.
    static readonly HashSet<string> CoroqImportSourceKeys = new HashSet<string>(StringComparer.Ordinal) {
        "backupReason.beforeCoroqImport","coroqImport","coroqImportAsk","coroqImportBody","coroqImportChanged",
        "coroqImportDone","coroqImportEmpty","coroqImportPick","coroqImportPreviewTitle","coroqImportTooLarge","coroqImportUnsafe"
    };
    static readonly Regex LocaleJson = new Regex(@"^(?:en|fr|es|de|it|pt-BR|ru|pl|zh-CN)\.json$",RegexOptions.CultureInvariant);
    const string HistoricalChangelogRelease = "0.3.3";
    // Historical factual release-note attribution: launcher/changelog.json release 0.3.3
    // (dated 2026-12-26) names the complete Coroq 1.5.1 base and stock Coroq 1.5.1
    // bindings across its nine-language highlights/notes. These exact 27 entries are
    // preserved historical text, not current-release copy. Each key is
    // "<release version>|<relative path with array indices>" and each value is the
    // exact historical UTF-8 text. No whole-file, prefix, wildcard, case-fold or global
    // allowance; any changed/new/renamed value, any other release/path, and all
    // non-changelog checks still fail.
    static readonly Dictionary<string,string> HistoricalChangelogEntries = new Dictionary<string,string>(StringComparer.Ordinal) {
        {"0.3.3|highlights.en.items[0]", "Indica 0.3.3 is the current public stable release, released 26 December 2026 on the complete Coroq 1.5.1 base; it follows 0.3.2, which remains available and is superseded by 0.3.3. PGO-valid on a fresh profile."},
        {"0.3.3|highlights.fr.items[0]", "Indica 0.3.3 est la version stable publique actuelle, publiée le 26 décembre 2026 sur la base complète Coroq 1.5.1 ; elle suit 0.3.2, qui reste disponible et est remplacée par 0.3.3. Valide PGO sur profil frais."},
        {"0.3.3|highlights.es.items[0]", "Indica 0.3.3 es la versión estable pública actual, publicada el 26 de diciembre de 2026 sobre la base completa Coroq 1.5.1; sigue a 0.3.2, que sigue disponible y queda reemplazada por 0.3.3. Válida en PGO con perfil nuevo."},
        {"0.3.3|highlights.de.items[0]", "Indica 0.3.3 ist die aktuelle öffentliche stabile Version, veröffentlicht am 26. Dezember 2026 auf der vollständigen Coroq-1.5.1-Basis; sie folgt auf 0.3.2, das verfügbar bleibt und von 0.3.3 abgelöst wird. PGO-gültig mit frischem Profil."},
        {"0.3.3|highlights.it.items[0]", "Indica 0.3.3 è la versione stabile pubblica attuale, pubblicata il 26 dicembre 2026 sulla base completa Coroq 1.5.1; segue 0.3.2, che resta disponibile ed è sostituita da 0.3.3. Valida PGO con profilo fresco."},
        {"0.3.3|highlights.pt-BR.items[0]", "Indica 0.3.3 é a versão estável pública atual, publicada em 26 de dezembro de 2026 sobre a base completa Coroq 1.5.1; segue 0.3.2, que continua disponível e é substituída por 0.3.3. Válida em PGO com perfil novo."},
        {"0.3.3|highlights.ru.items[0]", "Indica 0.3.3 — текущий публичный стабильный релиз, выпущенный 26 декабря 2026 на полной базе Coroq 1.5.1; он следует за 0.3.2, который остаётся доступным и заменён версией 0.3.3. Действителен PGO на свежем профиле."},
        {"0.3.3|highlights.pl.items[0]", "Indica 0.3.3 to bieżące publiczne stabilne wydanie, opublikowane 26 grudnia 2026 na pełnej bazie Coroq 1.5.1; następuje po 0.3.2, które pozostaje dostępne i jest zastąpione przez 0.3.3. Poprawny PGO na świeżym profilu."},
        {"0.3.3|highlights.zh-CN.items[0]", "Indica 0.3.3 是当前公开稳定版，于 2026 年 12 月 26 日在完整 Coroq 1.5.1 基础上发布；它继 0.3.2 之后，0.3.2 仍可获取并已被 0.3.3 取代。使用全新配置通过 PGO。"},
        {"0.3.3|notes.en.new[0]", "Indica 0.3.3 is the current public stable release, released 26 December 2026 on the complete Coroq 1.5.1 base, published on public releases, mirrored on GTAHub and offered through the official stable update feed. It follows 0.3.2, which remains available and is superseded by 0.3.3; 0.3.1 remains available, and 0.3.0 is the previous stable release."},
        {"0.3.3|notes.en.improved[0]", "Indica uses stock Coroq 1.5.1 Action game bindings with only Walk LAlt, DpadDown Down + Z, LS LShift + CapsLock, RS C + CapsLock, walk_scale 0.4, RB Mouse1 + Q in vehicles and boats, and mouse enabled. Modern uses unmodified stock Action game defaults; Custom appears otherwise."},
        {"0.3.3|notes.fr.new[0]", "Indica 0.3.3 est la version stable publique actuelle, publiée le 26 décembre 2026 sur la base complète Coroq 1.5.1, disponible dans les versions publiques, en miroir sur GTAHub et via le flux de mise à jour stable officiel. Elle suit 0.3.2, qui reste disponible et est remplacée ; 0.3.1 reste disponible, et 0.3.0 est la version stable précédente."},
        {"0.3.3|notes.fr.improved[0]", "Indica reprend les attributions d’origine Coroq 1.5.1 Jeu d’action avec uniquement Marcher Alt gauche, DpadDown Bas + Z, LS LShift + CapsLock, RS C + CapsLock, walk_scale 0.4, RB Mouse1 + Q véhicule et bateau, et souris activée. Moderne reprend les valeurs d’origine Jeu d’action ; Personnalisée s’affiche sinon."},
        {"0.3.3|notes.es.new[0]", "Indica 0.3.3 es la versión estable pública actual, publicada el 26 de diciembre de 2026 sobre la base completa Coroq 1.5.1, disponible en las versiones públicas, replicada en GTAHub y ofrecida por el canal de actualización estable oficial. Sigue a 0.3.2, que sigue disponible y queda reemplazada; 0.3.1 sigue disponible y 0.3.0 es la versión estable anterior."},
        {"0.3.3|notes.es.improved[0]", "Indica usa las asignaciones originales Coroq 1.5.1 Juego de acción con solo Caminar Alt izquierdo, DpadDown Abajo + Z, LS LShift + CapsLock, RS C + CapsLock, walk_scale 0.4, RB Mouse1 + Q en vehículos y botes, y ratón activado. Moderno usa los valores originales Juego de acción; Personalizado aparece si no coincide."},
        {"0.3.3|notes.de.new[0]", "Indica 0.3.3 ist die aktuelle öffentliche stabile Version, veröffentlicht am 26. Dezember 2026 auf der vollständigen Coroq-1.5.1-Basis, erhältlich in den öffentlichen Releases, gespiegelt auf GTAHub und über den offiziellen stabilen Update-Kanal angeboten. Sie folgt auf 0.3.2, das verfügbar bleibt und abgelöst wird; 0.3.1 bleibt verfügbar, und 0.3.0 ist die vorherige stabile Version."},
        {"0.3.3|notes.de.improved[0]", "Indica nutzt die ursprünglichen Coroq-1.5.1-Action-Spiel-Belegungen mit nur Laufen linker Alt, DpadDown Unten + Z, LS LShift + CapsLock, RS C + CapsLock, walk_scale 0.4, RB Mouse1 + Q in Fahrzeugen und Booten sowie Maus aktiviert. Modern nutzt die unveränderten Action-Spiel-Standardwerte; Benutzerdefiniert erscheint sonst."},
        {"0.3.3|notes.it.new[0]", "Indica 0.3.3 è la versione stabile pubblica attuale, pubblicata il 26 dicembre 2026 sulla base completa Coroq 1.5.1, disponibile nelle release pubbliche, replicata su GTAHub e offerta dal canale di aggiornamento stabile ufficiale. Segue 0.3.2, che resta disponibile ed è sostituita; 0.3.1 resta disponibile e 0.3.0 è la versione stabile precedente."},
        {"0.3.3|notes.it.improved[0]", "Indica usa le assegnazioni originali Coroq 1.5.1 Gioco d’azione con solo Cammina Alt sinistro, DpadDown Giù + Z, LS LShift + CapsLock, RS C + CapsLock, walk_scale 0.4, RB Mouse1 + Q in veicoli e barche e mouse attivo. Moderno usa i valori originali Gioco d’azione; Personalizzato appare altrimenti."},
        {"0.3.3|notes.pt-BR.new[0]", "Indica 0.3.3 é a versão estável pública atual, publicada em 26 de dezembro de 2026 sobre a base completa Coroq 1.5.1, disponível nas versões públicas, espelhada no GTAHub e oferecida pelo canal de atualização estável oficial. Segue 0.3.2, que continua disponível e é substituída; 0.3.1 continua disponível e 0.3.0 é a versão estável anterior."},
        {"0.3.3|notes.pt-BR.improved[0]", "Indica usa as atribuições originais Coroq 1.5.1 Jogo de ação com apenas Andar Alt esquerdo, DpadDown Baixo + Z, LS LShift + CapsLock, RS C + CapsLock, walk_scale 0.4, RB Mouse1 + Q em veículos e barcos e mouse ativado. Moderno usa os valores originais Jogo de ação; Personalizado aparece caso contrário."},
        {"0.3.3|notes.ru.new[0]", "Indica 0.3.3 — текущий публичный стабильный релиз, выпущенный 26 декабря 2026 на полной базе Coroq 1.5.1, опубликованный в публичных релизах, зеркалированный на GTAHub и предлагаемый через официальный стабильный канал обновлений. Он следует за 0.3.2, который остаётся доступным и заменён; 0.3.1 остаётся доступным, а 0.3.0 — предыдущий стабильный релиз."},
        {"0.3.3|notes.ru.improved[0]", "Indica использует исходные привязки Coroq 1.5.1 Action game только с ходьбой левый Alt, DpadDown вниз + Z, LS LShift + CapsLock, RS C + CapsLock, walk_scale 0.4, RB Mouse1 + Q в машинах и лодках и включённой мышью. Modern — неизменные значения Action game; иначе Пользовательская."},
        {"0.3.3|notes.pl.new[0]", "Indica 0.3.3 to bieżące publiczne stabilne wydanie, opublikowane 26 grudnia 2026 na pełnej bazie Coroq 1.5.1, dostępne w publicznych wydaniach, powielone na GTAHub i oferowane przez oficjalny stabilny kanał aktualizacji. Następuje po 0.3.2, które pozostaje dostępne i jest zastąpione; 0.3.1 pozostaje dostępne, a 0.3.0 jest poprzednim stabilnym wydaniem."},
        {"0.3.3|notes.pl.improved[0]", "Indica używa oryginalnych przypisań Coroq 1.5.1 Akcji tylko z Chodzeniem lewy Alt, DpadDown w dół + Z, LS LShift + CapsLock, RS C + CapsLock, walk_scale 0.4, RB Mouse1 + Q w pojazdach i łodziach oraz włączoną myszą. Nowoczesny to niezmienione oryginalne Akcje; inaczej Niestandardowy."},
        {"0.3.3|notes.zh-CN.new[0]", "Indica 0.3.3 是当前公开稳定版，于 2026 年 12 月 26 日在完整 Coroq 1.5.1 基础上发布，可在公开发行版中获取，镜像于 GTAHub，并通过官方稳定更新通道提供。它继 0.3.2 之后，0.3.2 仍可获取并已被取代；0.3.1 仍可获取，0.3.0 是上一个稳定版。"},
        {"0.3.3|notes.zh-CN.improved[0]", "Indica 使用 Coroq 1.5.1 原版 Action 游戏键位，仅改为 左 Alt 行走、DpadDown 下 + Z、LS LShift + CapsLock、RS C + CapsLock、walk_scale 0.4、车辆和船只 RB Mouse1 + Q，并启用鼠标。现代 使用未修改的原版 Action 游戏默认值；其他显示 自定义。"},
    };
    // Lines that keep the former name only as a technical or legacy identifier.
    static readonly Dictionary<string,string> UiAllowlist = new Dictionary<string,string>(StringComparer.Ordinal) {
        {"ForeignSaves.cs","legacy folder skip list (Coroq/Kelvaroq/VODKA)"},
        {"Leftovers.cs","legacy folder skip list (Coroq/VODKA)"},
        {"KelvaroqImport.cs","inert legacy set-aside log line"},
        {"McpClients.cs","internal helper names; the binary path coroq-cli.exe stays"},
        {"UpdateFeed.cs","updater status strings"},
        {"Updater.cs","updater legacy strings"},
    };

    static string Clean(string text) { return Technical.Replace(text,""); }
    static void Walk(object node,string path,List<KeyValuePair<string,string>> output) {
        var map = node as IDictionary;
        if (map != null) {
            foreach (DictionaryEntry pair in map) {
                string key = Convert.ToString(pair.Key,System.Globalization.CultureInfo.InvariantCulture);
                Walk(pair.Value,String.IsNullOrEmpty(path) ? key : path + "." + key,output);
            }
            return;
        }
        if (node is string) { output.Add(new KeyValuePair<string,string>(path,(string)node)); return; }
        var list = node as IEnumerable;
        if (list != null) foreach (object item in list) Walk(item,path,output);
    }
    static void CheckJson(string label,object doc,List<string> findings,bool localeJson = false) {
        var pairs = new List<KeyValuePair<string,string>>();
        Walk(doc,"",pairs);
        foreach (var pair in pairs) {
            if (LegalKeys.Contains(pair.Key)) continue;
            if (localeJson && CoroqImportSourceKeys.Contains(pair.Key)) continue;
            if (AnyCase.IsMatch(Clean(pair.Value))) findings.Add(label + ": " + pair.Key + " = " + pair.Value);
        }
    }
    static bool HistoricalChangelogText(string release,string relativePath,string value) {
        if (!String.Equals(release,HistoricalChangelogRelease,StringComparison.Ordinal)) return false;
        string expected;
        return HistoricalChangelogEntries.TryGetValue(HistoricalChangelogRelease + "|" + relativePath,out expected)
            && String.Equals(expected,value,StringComparison.Ordinal);
    }
    static void CheckChangelogLeaf(string label,string guardPath,string release,string relativePath,string value,List<string> findings) {
        if (LegalKeys.Contains(guardPath)) return;
        if (HistoricalChangelogText(release,relativePath,value)) return;
        if (AnyCase.IsMatch(Clean(value))) findings.Add(label + ": " + guardPath + " = " + value);
    }
    static void WalkChangelogRelease(object node,string guardPath,string relativePath,string release,string label,List<string> findings) {
        var map = node as IDictionary;
        if (map != null) {
            foreach (DictionaryEntry pair in map) {
                string key = Convert.ToString(pair.Key,System.Globalization.CultureInfo.InvariantCulture);
                WalkChangelogRelease(pair.Value,guardPath + "." + key,relativePath.Length == 0 ? key : relativePath + "." + key,release,label,findings);
            }
            return;
        }
        var list = node as IList;
        if (list != null) {
            for (int i = 0; i < list.Count; i++)
                WalkChangelogRelease(list[i],guardPath,relativePath + "[" + i.ToString(System.Globalization.CultureInfo.InvariantCulture) + "]",release,label,findings);
            return;
        }
        if (node is string) CheckChangelogLeaf(label,guardPath,release,relativePath,(string)node,findings);
    }
    static void CheckChangelogJson(string label,object doc,List<string> findings) {
        var root = doc as IDictionary;
        if (root == null) { CheckJson(label,doc,findings); return; }
        foreach (DictionaryEntry pair in root) {
            string key = Convert.ToString(pair.Key,System.Globalization.CultureInfo.InvariantCulture);
            var releases = key == "releases" ? pair.Value as IList : null;
            if (releases != null) {
                for (int i = 0; i < releases.Count; i++) {
                    var release = releases[i] as IDictionary;
                    if (release == null) {
                        WalkChangelogRelease(releases[i],"releases","[" + i.ToString(System.Globalization.CultureInfo.InvariantCulture) + "]",null,label,findings);
                        continue;
                    }
                    string version = null;
                    foreach (DictionaryEntry field in release) {
                        if (Convert.ToString(field.Key,System.Globalization.CultureInfo.InvariantCulture) == "version") { version = field.Value as string; break; }
                    }
                    WalkChangelogRelease(release,"releases","",version,label,findings);
                }
            } else {
                var pairs = new List<KeyValuePair<string,string>>();
                Walk(pair.Value,key,pairs);
                foreach (var leaf in pairs) {
                    if (LegalKeys.Contains(leaf.Key)) continue;
                    if (AnyCase.IsMatch(Clean(leaf.Value))) findings.Add(label + ": " + leaf.Key + " = " + leaf.Value);
                }
            }
        }
    }
    static Dictionary<string,object> HistoricalChangelogProbeRelease() {
        var highlights = new Dictionary<string,object>();
        var notes = new Dictionary<string,object>();
        foreach (string language in new[]{ "en","fr","es","de","it","pt-BR","ru","pl","zh-CN" }) {
            string prefix = HistoricalChangelogRelease + "|";
            highlights[language] = new Dictionary<string,object> { { "items", new List<object> { HistoricalChangelogEntries[prefix + "highlights." + language + ".items[0]"] } } };
            notes[language] = new Dictionary<string,object> {
                { "new", new List<object> { HistoricalChangelogEntries[prefix + "notes." + language + ".new[0]"] } },
                { "improved", new List<object> { HistoricalChangelogEntries[prefix + "notes." + language + ".improved[0]"] } }
            };
        }
        return new Dictionary<string,object> {
            { "version", HistoricalChangelogRelease }, { "date", "2026-12-26" }, { "channel", "stable" },
            { "highlights", highlights }, { "notes", notes }
        };
    }
    static string FindTree() {
        foreach (string start in new[]{AppDomain.CurrentDomain.BaseDirectory,Environment.CurrentDirectory})
            for (var dir = new DirectoryInfo(start); dir != null; dir = dir.Parent)
                if (File.Exists(Path.Combine(dir.FullName,"launcher","src","launcher","BrandingGuardChecks.cs"))) return dir.FullName.TrimEnd('\\');
        return null;
    }
    static bool UiSource(string path) {
        string name = Path.GetFileName(path);
        return name.EndsWith(".cs",StringComparison.OrdinalIgnoreCase) && !name.Contains("Checks") && !name.StartsWith("Demo",StringComparison.Ordinal);
    }
    static string SourceLine(string line) {
        string trimmed = line.Trim();
        if (trimmed.Length == 0 || trimmed.StartsWith("//",StringComparison.Ordinal) || trimmed.StartsWith("*",StringComparison.Ordinal) ||
            trimmed.StartsWith("/*",StringComparison.Ordinal) || trimmed.StartsWith("using ",StringComparison.Ordinal) ||
            trimmed.StartsWith("namespace ",StringComparison.Ordinal)) return null;
        return trimmed;
    }

    internal static void Run() {
        // The former .coroq- technical prefix stays stripped so legacy technical identifiers
        // are not mistaken for visible branding; visible standalone Coroq is still refused.
        Need(Clean(".coroq-<token>") == "" && Clean("coroq-desktop.exe") == "" && AnyCase.IsMatch(Clean("Coroq launcher")),
            "technical legacy identifiers are excluded while visible former names remain caught");
        Need(LegalKeys.Count == 7 && LegalKeys.Contains("aboutCreditCoroq") && LegalKeys.Contains("aboutCreditCoroqText")
            && CoroqImportSourceKeys.Count == 11 && UiAllowlist.Count == 6
            && UiAllowlist.ContainsKey("ForeignSaves.cs") && UiAllowlist.ContainsKey("Leftovers.cs") && UiAllowlist.ContainsKey("KelvaroqImport.cs")
            && UiAllowlist.ContainsKey("McpClients.cs") && UiAllowlist.ContainsKey("UpdateFeed.cs") && UiAllowlist.ContainsKey("Updater.cs"),
            "exact legal keys, Coroq-import source key allowance and existing UI source allowlist remain constrained");
        var allowedProbe = new List<string>();
        foreach (string key in CoroqImportSourceKeys)
            CheckJson("allowance-probe",new Dictionary<string,object> { { key,"Coroq data" } },allowedProbe,true);
        Need(allowedProbe.Count == 0,"all exact Coroq-import source keys are allowed in locale JSON");
        var legalProbe = new List<string>();
        foreach (string key in LegalKeys) CheckJson("legal-probe",new Dictionary<string,object> { { key,"Coroq" } },legalProbe,false);
        Need(legalProbe.Count == 0,"existing legal key exemptions remain intact");
        var rejectedProbe = new List<string>();
        CheckJson("reject-probe",new Dictionary<string,object> { { "qolCredit","Coroq visible" } },rejectedProbe,true);
        Need(rejectedProbe.Count == 1 && rejectedProbe[0].Contains("qolCredit"),"visible Coroq in a non-allowed locale key still fails");
        var siblingProbe = new List<string>();
        foreach (string sibling in new[]{ "coroqImportApply","coroqImportDo","coroqImportPreviewBody","coroqImportNothingSkipped","coroqSkip.log","coroqSkip.mod","coroqImportExtra" })
            CheckJson("sibling-probe",new Dictionary<string,object> { { sibling,"Coroq data" } },siblingProbe,true);
        Need(siblingProbe.Count == 7,"non-allowed Coroq-import sibling/prefix keys with visible Coroq still fail");
        var nonLocaleProbe = new List<string>();
        CheckJson("non-locale-probe",new Dictionary<string,object> { { "coroqImport","Coroq data" } },nonLocaleProbe,false);
        Need(nonLocaleProbe.Count == 1,"Coroq-import key allowance does not loosen non-locale JSON");
        // Exact historical changelog allowance: release 0.3.3 only, exact relative paths
        // with array indices, exact preserved values. No other changelog text is exempt.
        int historicalSeen = 0;
        foreach (string language in new[]{ "en","fr","es","de","it","pt-BR","ru","pl","zh-CN" })
            foreach (string relative in new[]{ "highlights." + language + ".items[0]","notes." + language + ".new[0]","notes." + language + ".improved[0]" }) {
                string expected;
                Need(HistoricalChangelogEntries.TryGetValue(HistoricalChangelogRelease + "|" + relative,out expected)
                    && expected.IndexOf("Coroq",StringComparison.OrdinalIgnoreCase) >= 0,"historical changelog entry " + relative);
                historicalSeen++;
            }
        Need(historicalSeen == 27 && HistoricalChangelogEntries.Count == 27,"only the 27 exact historical 0.3.3 changelog entries are listed");
        var historicalProbe = new List<string>();
        CheckChangelogJson("historical-probe",new Dictionary<string,object> { { "releases", new List<object> { HistoricalChangelogProbeRelease() } } },historicalProbe);
        Need(historicalProbe.Count == 0,"all 27 exact historical 0.3.3 changelog paths/values are allowed");
        var nonChangelogProbe = new List<string>();
        CheckJson("non-changelog-probe",new Dictionary<string,object> { { "releases", new List<object> { HistoricalChangelogProbeRelease() } } },nonChangelogProbe);
        Need(nonChangelogProbe.Count == 27,"historical changelog allowance does not apply to non-changelog JSON");
        var newReleaseProbe = new List<string>();
        CheckChangelogJson("new-release-probe",new Dictionary<string,object> { { "releases", new List<object> {
            HistoricalChangelogProbeRelease(),
            new Dictionary<string,object> {
                { "version","0.4.0" }, { "date","2026-12-27" }, { "channel","stable" },
                { "highlights", new Dictionary<string,object> { { "en", new Dictionary<string,object> {
                    { "items", new List<object> { HistoricalChangelogEntries[HistoricalChangelogRelease + "|highlights.en.items[0]"] } } } } } },
                { "notes", new Dictionary<string,object> { { "en", new Dictionary<string,object> {
                    { "new", new List<object> { "A new release note mentioning Coroq" } },
                    { "improved", new List<object> { "Stock Coroq bindings" } } } } } }
            }
        } } },newReleaseProbe);
        Need(newReleaseProbe.Count == 3,"new release paths with Coroq still fail");
        var changedProbe = new List<string>();
        var changed = HistoricalChangelogProbeRelease();
        ((Dictionary<string,object>)((Dictionary<string,object>)changed["highlights"])["en"])["items"] = new List<object> { "Changed Coroq release note" };
        CheckChangelogJson("changed-probe",new Dictionary<string,object> { { "releases", new List<object> { changed } } },changedProbe);
        Need(changedProbe.Count == 1 && changedProbe[0].Contains("releases.highlights.en.items"),"a changed value at a historical path containing Coroq still fails");
        var extraItemProbe = new List<string>();
        var extra = HistoricalChangelogProbeRelease();
        ((List<object>)((Dictionary<string,object>)((Dictionary<string,object>)extra["highlights"])["fr"])["items"]).Add("A new item mentioning Coroq");
        CheckChangelogJson("extra-item-probe",new Dictionary<string,object> { { "releases", new List<object> { extra } } },extraItemProbe);
        Need(extraItemProbe.Count == 1 && extraItemProbe[0].Contains("releases.highlights.fr.items"),"a new item in a historical highlights/notes array containing Coroq still fails");
        var renamedProbe = new List<string>();
        var renamed = HistoricalChangelogProbeRelease();
        ((Dictionary<string,object>)renamed["notes"])["en"] = new Dictionary<string,object> {
            { "new", new List<object> { HistoricalChangelogEntries[HistoricalChangelogRelease + "|notes.en.new[0]"] } },
            { "renamed", new List<object> { "Renamed Coroq note" } }
        };
        CheckChangelogJson("renamed-probe",new Dictionary<string,object> { { "releases", new List<object> { renamed } } },renamedProbe);
        Need(renamedProbe.Count == 1 && renamedProbe[0].Contains("releases.notes.en.renamed"),"a renamed/other changelog path containing Coroq still fails");
        var caseProbe = new List<string>();
        var caseDoc = HistoricalChangelogProbeRelease();
        ((Dictionary<string,object>)caseDoc["highlights"])["EN"] = new Dictionary<string,object> { { "items", new List<object> { "Case-folded Coroq note" } } };
        CheckChangelogJson("case-probe",new Dictionary<string,object> { { "releases", new List<object> { caseDoc } } },caseProbe);
        Need(caseProbe.Count == 1 && caseProbe[0].Contains("releases.highlights.EN.items"),"a case-folded/renamed changelog path containing Coroq still fails");
        Need(UiSource("CoroqImport.cs") && !UiAllowlist.ContainsKey("CoroqImport.cs")
            && StandaloneCoroq.IsMatch(Clean("internal const string DefaultProfileName = \"Coroq import\";")),
            "CoroqImport visible default-profile name remains checked");
        Need(AnyCase.IsMatch(Clean("Indica uses the stock Coroq 1.5.1 Action game bindings")) && AnyCase.IsMatch(Clean("To bring over Coroq-lineage saves or storage"))
            && !AnyCase.IsMatch(Clean("coroq-engine.exe")) && !AnyCase.IsMatch(Clean("coroq-cli")),
            "f10-controls/troubleshooting wording checks remain active while technical identifiers stay stripped");
        var findings = new List<string>();
        string tree = FindTree();
        string localeDir = tree == null ? null : Path.Combine(tree,"launcher","src","launcher","locales");
        string changelogPath = tree == null ? null : Path.GetFullPath(Path.Combine(tree,"launcher","changelog.json"));
        int jsonFiles = 0, docFiles = 0, codeFiles = 0, allowedFiles = 0;
        if (tree != null) {
            var jsonPaths = new List<string>();
            jsonPaths.AddRange(Directory.GetFiles(Path.Combine(tree,"launcher","src","launcher","locales"),"*.json").OrderBy(p => p,StringComparer.OrdinalIgnoreCase));
            jsonPaths.AddRange(Directory.GetFiles(Path.Combine(tree,"launcher","src","launcher","menu"),"*.json").OrderBy(p => p,StringComparer.OrdinalIgnoreCase));
            jsonPaths.AddRange(Directory.GetFiles(Path.Combine(tree,"launcher","src","setup","locales"),"*.json").OrderBy(p => p,StringComparer.OrdinalIgnoreCase));
            jsonPaths.Add(Path.Combine(tree,"launcher","src","launcher","contract","error-codes.json"));
            jsonPaths.Add(Path.Combine(tree,"launcher","changelog.json"));
            foreach (string path in jsonPaths) {
                Need(File.Exists(path),"missing shipped text " + path);
                var doc = new System.Web.Script.Serialization.JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 }
                    .Deserialize<object>(File.ReadAllText(path,System.Text.Encoding.UTF8));
                Need(doc != null,"not a JSON object: " + path);
                bool localeJson = LocaleJson.IsMatch(Path.GetFileName(path))
                    && String.Equals(Path.GetDirectoryName(Path.GetFullPath(path)),localeDir,StringComparison.OrdinalIgnoreCase);
                if (String.Equals(Path.GetFullPath(path),changelogPath,StringComparison.OrdinalIgnoreCase))
                    CheckChangelogJson(path.Substring(tree.Length + 1),doc,findings);
                else
                    CheckJson(path.Substring(tree.Length + 1),doc,findings,localeJson);
                jsonFiles++;
            }
            foreach (string path in Directory.GetFiles(Path.Combine(tree,"launcher","docs"),"*.md").OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
                if (Path.GetFileName(path).Equals("manual-migration.md",StringComparison.OrdinalIgnoreCase)) { docFiles++; continue; }
                foreach (string line in File.ReadAllLines(path)) if (AnyCase.IsMatch(Clean(line))) findings.Add("docs/" + Path.GetFileName(path) + ": " + line.Trim());
                docFiles++;
            }
            string installer = Path.Combine(tree,"launcher","installer","indica.iss");
            if (File.Exists(installer)) {
                int lineNo = 0;
                foreach (string line in File.ReadAllLines(installer)) {
                    lineNo++;
                    string cleaned = InstallerTechnical.Replace(Clean(line),"");
                    if (AnyCase.IsMatch(cleaned)) findings.Add("installer/indica.iss:" + lineNo + ": " + line.Trim());
                }
                docFiles++;
            }
            foreach (string path in Directory.GetFiles(Path.Combine(tree,"launcher","src","launcher"),"*.cs").OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
                if (!UiSource(path)) continue;
                string name = Path.GetFileName(path);
                if (UiAllowlist.ContainsKey(name)) { allowedFiles++; continue; }
                int lineNo = 0;
                foreach (string line in File.ReadAllLines(path)) {
                    lineNo++;
                    string source = SourceLine(line);
                    if (source == null) continue;
                    if (StandaloneCoroq.IsMatch(Clean(source))) findings.Add(name + ":" + lineNo + ": " + source);
                }
                codeFiles++;
            }
            foreach (string path in Directory.GetFiles(Path.Combine(tree,"launcher","src","setup"),"*.cs").OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
                string name = Path.GetFileName(path);
                if (name == "SetupSimulation.cs" || !UiSource(path)) continue;
                int lineNo = 0;
                foreach (string line in File.ReadAllLines(path)) {
                    lineNo++;
                    string source = SourceLine(line);
                    if (source == null) continue;
                    if (StandaloneCoroq.IsMatch(Clean(source))) findings.Add("setup/" + name + ":" + lineNo + ": " + source);
                }
                codeFiles++;
            }
            string xaml = Path.Combine(tree,"launcher","src","setup","setup.xaml");
            if (File.Exists(xaml))
                foreach (string line in File.ReadAllLines(xaml)) if (StandaloneCoroq.IsMatch(Clean(line))) findings.Add("setup/setup.xaml: " + line.Trim());
        } else {
            var assembly = typeof(BrandingGuardChecks).Assembly;
            var shipped = new Regex(@"^(?:(?:menu|ux|agents|tools)-)?(?:en|fr|de|es|it|pt-BR|ru|pl|zh-CN)\.json$|^error-codes\.json$",RegexOptions.CultureInvariant);
            foreach (string name in assembly.GetManifestResourceNames().Where(n => shipped.IsMatch(n)).OrderBy(n => n,StringComparer.OrdinalIgnoreCase)) {
                using (var reader = new StreamReader(assembly.GetManifestResourceStream(name)))
                    CheckJson("resource " + name,new System.Web.Script.Serialization.JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 }.Deserialize<object>(reader.ReadToEnd()),findings,LocaleJson.IsMatch(name));
                jsonFiles++;
            }
        }
        Need(findings.Count == 0,"visible Coroq in shipped text:\n  " + String.Join("\n  ",findings.Take(40)));
        Need(tree == null || (jsonFiles >= 40 && docFiles >= 30 && codeFiles >= 100),"too little scanned: " + jsonFiles + " json, " + docFiles + " docs, " + codeFiles + " code files");
        Console.WriteLine(Suite + ": " + jsonFiles + " shipped locale/menu/setup/error/changelog JSON, " + docFiles + " docs/installer files and " + codeFiles +
            " UI source files scanned; no visible Coroq outside legal notices and technical identifiers" +
            (tree == null ? " (embedded resources only: no source tree)" : " (allowlist: " + String.Join(", ",UiAllowlist.Keys.OrderBy(k => k,StringComparer.Ordinal)) + "; docs/manual-migration.md approved migration guide)"));
    }
}
}
