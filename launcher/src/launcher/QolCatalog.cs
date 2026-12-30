// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;

namespace Coroq {
// Launcher-side view of qol/manifest.json plus the built-in pinned metadata for
// the two download-only native add-ons. The manifest shipped with Indica stays
// the source of truth; the built-in entries keep the rows usable (and verifiable)
// when the manifest is absent and give the downloader fixed official URLs,
// sizes and SHA-256 pins.
internal sealed class QolRuntimeFile {
    internal string Path;
    internal bool IsDir;
    internal long Size;
    internal string Sha256;
    internal int FileCount;
    internal long TotalBytes;
}

internal sealed class QolPin {
    internal long Size;
    internal string Sha256;
}

internal sealed class QolCatalogItem {
    internal string Id, RowId, Name, Version, Author;
    internal bool DownloadOnly, DefaultEnabled;
    internal string Credit, CreditUrl, LicenseName, LicenseText, LicenseTerms, LicenseUrl;
    internal string ProjectUrl, ReleasesUrl, ReleaseUrl, AssetName, AssetUrl;
    internal long AssetSize;
    internal string AssetSha256;
    internal string RuntimeDll, RuntimeDataDir;
    internal bool RuntimePinValid;
    internal long RuntimeDllSize, RuntimeDataBytes;
    internal int RuntimeDllCount, RuntimeDataCount;
    internal string RuntimeDllSha256;
    internal readonly List<QolRuntimeFile> RuntimeFiles = new List<QolRuntimeFile>();
    internal readonly List<string> NoticeFiles = new List<string>();
    internal readonly List<string> GeneratedFiles = new List<string>();

    internal long ExtractedBytes {
        get {
            long total = 0;
            foreach (var file in RuntimeFiles) total += file.IsDir ? file.TotalBytes : file.Size;
            return total;
        }
    }
}

internal sealed class QolBuiltInPin {
    internal string Id;
    internal long AssetSize;
    internal string AssetSha256;
    internal string RuntimeDll;
    internal long RuntimeDllSize;
    internal string RuntimeDllSha256;
    internal string RuntimeDataDir;
    internal int RuntimeDataCount;
    internal long RuntimeDataBytes;
}

internal sealed class QolCatalog {
    internal const string MotelsOfficialUrl = "https://github.com/sjackp/leonida-motels/releases/download/v0.8.0/Leonida-Motels-v0.8.0.zip";
    internal const string HomesteadOfficialUrl = "https://git.gtahub.st/seven/homestead/releases/download/v0.4.1/Homestead-0.4.1.zip";
    internal const string MotelsProjectUrl = "https://github.com/sjackp/leonida-motels";
    internal const string HomesteadProjectUrl = "https://git.gtahub.st/seven/homestead";
    internal const long MotelsAssetSize = 184562L;
    internal const string MotelsAssetSha256 = "981a59f82daa270d7e3c24122f5b961b7ec1e59f2d59ddb1c07078afe57a8990";
    internal const long MotelsDllSize = 369664L;
    internal const string MotelsDllSha256 = "44c54683eeb0594d08f971ec6a44d2458cb07ef1e2aa6badd1f46171e75e66a0";
    internal const long HomesteadAssetSize = 95700570L;
    internal const string HomesteadAssetSha256 = "42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d";
    internal const long HomesteadDllSize = 39335424L;
    internal const string HomesteadDllSha256 = "b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be";
    internal const int HomesteadDataCount = 3429;
    internal const long HomesteadDataBytes = 55833948L;

    // Test seam: the store/download suites run against tiny local fixture archives.
    // Null in production, where the constants above are the trust boundary.
    internal static Dictionary<string,QolBuiltInPin> TestPins;

    internal static QolBuiltInPin BuiltInPin(string id) {
        QolBuiltInPin test;
        if (TestPins != null && id != null && TestPins.TryGetValue(id,out test)) return test;
        if (id == Qol.MotelsId) return new QolBuiltInPin {
            Id = Qol.MotelsId, AssetSize = MotelsAssetSize, AssetSha256 = MotelsAssetSha256, RuntimeDll = Qol.MotelsDll,
            RuntimeDllSize = MotelsDllSize, RuntimeDllSha256 = MotelsDllSha256
        };
        if (id == Qol.HomesteadId) return new QolBuiltInPin {
            Id = Qol.HomesteadId, AssetSize = HomesteadAssetSize, AssetSha256 = HomesteadAssetSha256, RuntimeDll = Qol.HomesteadDll,
            RuntimeDllSize = HomesteadDllSize, RuntimeDllSha256 = HomesteadDllSha256, RuntimeDataDir = Qol.HomesteadData,
            RuntimeDataCount = HomesteadDataCount, RuntimeDataBytes = HomesteadDataBytes
        };
        return null;
    }

    internal static string PinMismatch(QolCatalogItem item) {
        if (item == null || !item.DownloadOnly) return "not a download-only QoL entry";
        var pin = BuiltInPin(item.Id);
        if (pin == null) return "unknown download-only QoL entry: " + item.Id;
        if (item.AssetSize != pin.AssetSize) return "manifest archive size " + item.AssetSize + " does not match the pinned release " + pin.AssetSize;
        if (!SameSha(item.AssetSha256,pin.AssetSha256)) return "manifest archive SHA-256 does not match the pinned release";
        if (!String.Equals(item.RuntimeDll,pin.RuntimeDll,StringComparison.OrdinalIgnoreCase)) return "manifest runtime DLL name does not match the pinned release";
        if (item.RuntimeDllSize != pin.RuntimeDllSize) return "manifest runtime DLL size " + item.RuntimeDllSize + " does not match the pinned release " + pin.RuntimeDllSize;
        if (!SameSha(item.RuntimeDllSha256,pin.RuntimeDllSha256)) return "manifest runtime DLL SHA-256 does not match the pinned release";
        if (!String.Equals(item.RuntimeDataDir ?? "",pin.RuntimeDataDir ?? "",StringComparison.OrdinalIgnoreCase)) return "manifest runtime data folder does not match the pinned release";
        if (pin.RuntimeDataCount > 0 && item.RuntimeDataCount != pin.RuntimeDataCount) return "manifest runtime data file count does not match the pinned release";
        if (pin.RuntimeDataBytes > 0 && item.RuntimeDataBytes != pin.RuntimeDataBytes) return "manifest runtime data size does not match the pinned release";
        return null;
    }
    static bool SameSha(string a,string b) {
        return !String.IsNullOrEmpty(a) && !String.IsNullOrEmpty(b) && String.Equals(a,b,StringComparison.OrdinalIgnoreCase);
    }

    // The installed record is trusted for health only when it is a valid
    // indica-qol-installation v1 record and matches the current verified
    // official descriptor; otherwise callers fall back to catalog pins.
    internal static InstalledModRelease VerifiedInstalledRecord(string qolStore,QolCatalogItem item) {
        if (item == null || !item.DownloadOnly || String.IsNullOrEmpty(qolStore)) return null;
        OfficialModRelease descriptor = OfficialModUpdates.Descriptor(item.Id);
        if (descriptor == null || !String.Equals(item.Version,descriptor.Version,StringComparison.Ordinal) || PinMismatch(item) != null) return null;
        return OfficialModUpdates.VerifiedInstalledRecord(qolStore,item.Id);
    }

    internal bool ManifestOk;
    internal string ManifestError;
    internal readonly List<QolCatalogItem> Items = new List<QolCatalogItem>();
    internal readonly Dictionary<string,QolCatalogItem> ById = new Dictionary<string,QolCatalogItem>(StringComparer.OrdinalIgnoreCase);
    internal readonly Dictionary<string,QolCatalogItem> ByRow = new Dictionary<string,QolCatalogItem>(StringComparer.OrdinalIgnoreCase);
    internal readonly Dictionary<string,QolPin> LivePins = new Dictionary<string,QolPin>(StringComparer.OrdinalIgnoreCase);

    static readonly object cacheGate = new object();
    static QolCatalog cached;
    static string cachedPath;
    static bool cachedExists;
    static long cachedTicks, cachedLength;

    internal static void ResetCache() {
        lock (cacheGate) { cached = null; cachedPath = null; }
    }

    internal static QolCatalog Load() {
        string path = Qol.ManifestPath;
        bool exists = false;
        long ticks = 0, length = 0;
        try {
            if (File.Exists(path)) {
                var info = new FileInfo(path);
                exists = true; ticks = info.LastWriteTimeUtc.Ticks; length = info.Length;
            }
        } catch (Exception e) { if (e is OutOfMemoryException) throw; exists = false; }
        lock (cacheGate) {
            if (cached != null && String.Equals(cachedPath,path,StringComparison.OrdinalIgnoreCase) && cachedExists == exists && cachedTicks == ticks && cachedLength == length) return cached;
        }
        var made = Read(path,exists);
        lock (cacheGate) {
            cached = made; cachedPath = path; cachedExists = exists; cachedTicks = ticks; cachedLength = length;
        }
        return made;
    }

    static QolCatalog Read(string path,bool exists) {
        var catalog = Builtins();
        if (!exists) {
            catalog.ManifestOk = false; catalog.ManifestError = "qolStatusManifestMissing";
            return catalog;
        }
        try {
            Dictionary<string,object> root = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
            object schema;
            if (root == null || !root.TryGetValue("schema",out schema) || Convert.ToInt64(schema,CultureInfo.InvariantCulture) != 1) {
                catalog.ManifestOk = false; catalog.ManifestError = "qolStatusManifestMissing";
                return catalog;
            }
            catalog.ManifestOk = true;
            object value;
            if (root.TryGetValue("components",out value) && value is ArrayList) {
                foreach (Dictionary<string,object> comp in (ArrayList)value) {
                    string id = Str(comp,"id"); QolCatalogItem item;
                    if (String.IsNullOrEmpty(id) || !catalog.ById.TryGetValue(id,out item)) continue;
                    bool flag;
                    if (Bool(comp,"default_enabled",out flag)) item.DefaultEnabled = flag;
                    string name = Str(comp,"name"), version = Str(comp,"version");
                    if (!String.IsNullOrEmpty(name)) item.Name = name;
                    if (!String.IsNullOrEmpty(version)) item.Version = version;
                }
            }
            if (root.TryGetValue("files",out value) && value is ArrayList) {
                foreach (Dictionary<string,object> pin in (ArrayList)value) {
                    string rel = Norm(Str(pin,"path"));
                    if (String.IsNullOrEmpty(rel)) continue;
                    long size = Long(pin,"size",0);
                    string sha = (Str(pin,"sha256") ?? "").ToLowerInvariant();
                    if (size > 0 && sha.Length > 0) catalog.LivePins[rel] = new QolPin { Size = size, Sha256 = sha };
                }
            }
            var seenDownload = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            object downloadValue;
            if (root.TryGetValue("download_only",out downloadValue) && downloadValue is Dictionary<string,object>) {
                object entriesValue;
                if (((Dictionary<string,object>)downloadValue).TryGetValue("entries",out entriesValue) && entriesValue is ArrayList) {
                    foreach (Dictionary<string,object> entry in (ArrayList)entriesValue) {
                        string id = Str(entry,"id"); QolCatalogItem item;
                        if (String.IsNullOrEmpty(id) || !catalog.ById.TryGetValue(id,out item) || !item.DownloadOnly) continue;
                        seenDownload.Add(id);
                        MergeDownload(item,entry);
                    }
                }
            }
            foreach (var item in catalog.Items) {
                if (!item.DownloadOnly) continue;
                if (!seenDownload.Contains(item.Id)) item.RuntimePinValid = false;
                string expected = item.Id == Qol.MotelsId ? Qol.MotelsDll : Qol.HomesteadDll;
                bool valid = item.RuntimePinValid && String.Equals(item.RuntimeDll,expected,StringComparison.OrdinalIgnoreCase) && item.RuntimeDllSize > 0 && !String.IsNullOrEmpty(item.RuntimeDllSha256);
                if (item.Id == Qol.HomesteadId) valid = valid && String.Equals(item.RuntimeDataDir,Qol.HomesteadData,StringComparison.OrdinalIgnoreCase);
                item.RuntimePinValid = valid;
            }
            return catalog;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            catalog.ManifestOk = false; catalog.ManifestError = "qolStatusManifestMissing";
            return catalog;
        }
    }

    static void MergeDownload(QolCatalogItem item,Dictionary<string,object> entry) {
        bool flag;
        if (Bool(entry,"default_enabled",out flag)) item.DefaultEnabled = flag;
        string text = Str(entry,"name"); if (!String.IsNullOrEmpty(text)) item.Name = text;
        text = Str(entry,"author"); if (!String.IsNullOrEmpty(text)) item.Author = text;
        text = Str(entry,"version"); if (!String.IsNullOrEmpty(text)) item.Version = text;
        var license = Obj(entry,"license");
        if (license != null) {
            text = Str(license,"name"); if (!String.IsNullOrEmpty(text)) item.LicenseName = text;
            text = Str(license,"terms"); if (!String.IsNullOrEmpty(text)) item.LicenseTerms = text;
            text = Str(license,"copyright"); if (!String.IsNullOrEmpty(text)) item.LicenseText = text;
            text = Str(license,"credit"); if (!String.IsNullOrEmpty(text)) item.Credit = text;
            text = Str(license,"credit_url"); if (!String.IsNullOrEmpty(text)) item.CreditUrl = text;
            text = Str(license,"license_url"); if (!String.IsNullOrEmpty(text)) item.LicenseUrl = text;
        }
        var official = Obj(entry,"official");
        if (official != null) {
            text = Str(official,"project_url"); if (!String.IsNullOrEmpty(text)) item.ProjectUrl = text;
            text = Str(official,"releases_url"); if (!String.IsNullOrEmpty(text)) item.ReleasesUrl = text;
            text = Str(official,"release_url"); if (!String.IsNullOrEmpty(text)) item.ReleaseUrl = text;
            text = Str(official,"asset_name"); if (!String.IsNullOrEmpty(text)) item.AssetName = text;
            text = Str(official,"asset_url"); if (!String.IsNullOrEmpty(text)) item.AssetUrl = text;
            text = Str(official,"asset_sha256"); if (!String.IsNullOrEmpty(text)) item.AssetSha256 = text.ToLowerInvariant();
            long assetSize = Long(official,"asset_size",0); if (assetSize > 0) item.AssetSize = assetSize;
        }
        var download = Obj(entry,"download");
        if (download != null) {
            text = Str(download,"expected_sha256"); if (!String.IsNullOrEmpty(text)) item.AssetSha256 = text.ToLowerInvariant();
            long expectedSize = Long(download,"expected_size",0); if (expectedSize > 0) item.AssetSize = expectedSize;
            text = Str(download,"filename"); if (!String.IsNullOrEmpty(text)) item.AssetName = text;
            var notices = Arr(download,"notice_files");
            if (notices.Count > 0) {
                item.NoticeFiles.Clear();
                foreach (object one in notices) {
                    string rel = Norm(Convert.ToString(one,CultureInfo.InvariantCulture));
                    if (!String.IsNullOrEmpty(rel)) item.NoticeFiles.Add(rel);
                }
            }
            var generated = Arr(download,"generated_files");
            if (generated.Count > 0) {
                item.GeneratedFiles.Clear();
                foreach (object one in generated) {
                    if (one is Dictionary<string,object>) {
                        string rel = Norm(Str((Dictionary<string,object>)one,"path"));
                        if (!String.IsNullOrEmpty(rel)) item.GeneratedFiles.Add(rel);
                    } else {
                        string rel = Norm(Convert.ToString(one,CultureInfo.InvariantCulture));
                        if (!String.IsNullOrEmpty(rel)) item.GeneratedFiles.Add(rel);
                    }
                }
            }
            var runtime = Arr(download,"runtime_files");
            if (runtime.Count > 0) {
                var parsed = new List<QolRuntimeFile>();
                foreach (object one in runtime) {
                    var file = one as Dictionary<string,object>;
                    if (file == null) continue;
                    string raw = Str(file,"path");
                    if (String.IsNullOrWhiteSpace(raw)) continue;
                    string norm = Norm(raw);
                    bool isDir = raw.EndsWith("/",StringComparison.Ordinal) || raw.EndsWith("\\",StringComparison.Ordinal);
                    string rel = norm.TrimEnd('/');
                    if (String.IsNullOrEmpty(rel)) continue;
                    if (isDir) {
                        parsed.Add(new QolRuntimeFile { Path = rel, IsDir = true, FileCount = (int)Long(file,"file_count",0), TotalBytes = Long(file,"total_bytes",0) });
                    } else if (rel.EndsWith(".dll",StringComparison.OrdinalIgnoreCase)) {
                        parsed.Add(new QolRuntimeFile { Path = rel, Size = Long(file,"size",0), Sha256 = (Str(file,"sha256") ?? "").ToLowerInvariant() });
                    }
                }
                if (parsed.Count > 0) {
                    item.RuntimeFiles.Clear(); item.RuntimeFiles.AddRange(parsed);
                    item.RuntimeDll = null; item.RuntimeDllSize = 0; item.RuntimeDllSha256 = null;
                    item.RuntimeDataDir = null; item.RuntimeDataCount = 0; item.RuntimeDataBytes = 0;
                    foreach (var file in parsed) {
                        if (file.IsDir) { item.RuntimeDataDir = file.Path; item.RuntimeDataCount = file.FileCount; item.RuntimeDataBytes = file.TotalBytes; }
                        else { item.RuntimeDll = BaseName(file.Path); item.RuntimeDllSize = file.Size; item.RuntimeDllSha256 = file.Sha256; }
                    }
                }
            }
        }
    }

    static QolCatalog Builtins() {
        var c = new QolCatalog();
        AddLive(c,"fairraces","qol.fair_races","Fair Races","0.4.1",true);
        AddLive(c,"kerosene","qol.kerosene","Kerosene","0.14.1-alpha",true);
        AddLive(c,"spotify_radio","qol.spotify_radio","Spotify Radio","0.3.3",false);
        var motels = new QolCatalogItem {
            Id = Qol.MotelsId, RowId = "qol.leonida_motels", Name = "Leonida Motels", Author = "sjackp", Version = "0.8.0", DownloadOnly = true, DefaultEnabled = false,
            Credit = "Leonida Motels by sjackp", CreditUrl = MotelsProjectUrl, LicenseName = "All rights reserved",
            LicenseText = "Copyright (c) 2026 sjackp. All rights reserved for original code and content.",
            LicenseTerms = "Download only from the official release; never bundle, mirror, rehost or redistribute.",
            ProjectUrl = MotelsProjectUrl, ReleasesUrl = "https://github.com/sjackp/leonida-motels/releases", ReleaseUrl = "https://github.com/sjackp/leonida-motels/releases/tag/v0.8.0",
            AssetName = "Leonida-Motels-v0.8.0.zip", AssetUrl = MotelsOfficialUrl, AssetSize = MotelsAssetSize,
            AssetSha256 = MotelsAssetSha256,
            RuntimeDll = Qol.MotelsDll, RuntimeDllSize = MotelsDllSize, RuntimeDllSha256 = MotelsDllSha256, RuntimePinValid = true,
        };
        motels.RuntimeFiles.Add(new QolRuntimeFile { Path = Qol.MotelsDll, Size = MotelsDllSize, Sha256 = MotelsDllSha256 });
        motels.GeneratedFiles.Add("Motels.ini");
        motels.NoticeFiles.AddRange(new[]{ "LICENSE","README.md","CHANGELOG.md","licenses/MinHook-LICENSE.txt","licenses/NativeDB-LICENSE.txt","licenses/ViceHook-LICENSE.txt","licenses/ViceHook-NOTICE.md" });
        c.Items.Add(motels); c.ById[motels.Id] = motels; c.ByRow[motels.RowId] = motels;
        var homestead = new QolCatalogItem {
            Id = Qol.HomesteadId, RowId = "qol.homestead", Name = "Homestead", Author = "svnvs", Version = "0.4.1", DownloadOnly = true, DefaultEnabled = false,
            Credit = "Homestead by svnvs", CreditUrl = HomesteadProjectUrl, LicenseName = "Homestead license (personal play and share links only)",
            LicenseText = "Copyright (c) 2026 svnvs. All rights reserved except as set out in LICENSE.md.",
            LicenseTerms = "Personal play and share links only; no mirroring, passing on, bundling or redistribution.",
            LicenseUrl = "https://git.gtahub.st/seven/homestead/raw/tag/v0.4.1/LICENSE.md",
            ProjectUrl = HomesteadProjectUrl, ReleasesUrl = "https://git.gtahub.st/seven/homestead/releases", ReleaseUrl = "https://git.gtahub.st/seven/homestead/releases/tag/v0.4.1",
            AssetName = "Homestead-0.4.1.zip", AssetUrl = HomesteadOfficialUrl, AssetSize = HomesteadAssetSize,
            AssetSha256 = HomesteadAssetSha256,
            RuntimeDll = Qol.HomesteadDll, RuntimeDllSize = HomesteadDllSize, RuntimeDllSha256 = HomesteadDllSha256, RuntimePinValid = true,
            RuntimeDataDir = Qol.HomesteadData, RuntimeDataCount = HomesteadDataCount, RuntimeDataBytes = HomesteadDataBytes,
        };
        homestead.RuntimeFiles.Add(new QolRuntimeFile { Path = Qol.HomesteadDll, Size = HomesteadDllSize, Sha256 = HomesteadDllSha256 });
        homestead.RuntimeFiles.Add(new QolRuntimeFile { Path = Qol.HomesteadData, IsDir = true, FileCount = HomesteadDataCount, TotalBytes = HomesteadDataBytes });
        homestead.GeneratedFiles.Add("Homestead/ logs, layouts, owned records and packs");
        homestead.NoticeFiles.AddRange(new[]{ "Homestead/CREDITS.md","Homestead/THIRD-PARTY.txt","Homestead/README.md" });
        c.Items.Add(homestead); c.ById[homestead.Id] = homestead; c.ByRow[homestead.RowId] = homestead;
        return c;
    }

    static void AddLive(QolCatalog catalog,string id,string rowId,string name,string version,bool defaultEnabled) {
        var item = new QolCatalogItem { Id = id, RowId = rowId, Name = name, Version = version, DownloadOnly = false, DefaultEnabled = defaultEnabled };
        catalog.Items.Add(item); catalog.ById[id] = item; catalog.ByRow[rowId] = item;
    }

    static string Norm(string path) { return (path ?? "").Replace('\\','/').Trim().TrimStart('/'); }
    static string BaseName(string path) {
        int slash = path.LastIndexOf('/');
        return slash < 0 ? path : path.Substring(slash + 1);
    }
    static string Str(Dictionary<string,object> d,string key) {
        object v;
        if (d == null || !d.TryGetValue(key,out v) || v == null) return null;
        return Convert.ToString(v,CultureInfo.InvariantCulture);
    }
    static bool Bool(Dictionary<string,object> d,string key,out bool value) {
        value = false;
        object v;
        if (d == null || !d.TryGetValue(key,out v) || v == null) return false;
        if (v is bool) { value = (bool)v; return true; }
        if (v is string && Boolean.TryParse((string)v,out value)) return true;
        return false;
    }
    static long Long(Dictionary<string,object> d,string key,long fallback) {
        object v;
        if (d == null || !d.TryGetValue(key,out v) || v == null) return fallback;
        try { return Convert.ToInt64(v,CultureInfo.InvariantCulture); } catch (Exception e) { if (e is OutOfMemoryException) throw; return fallback; }
    }
    static Dictionary<string,object> Obj(Dictionary<string,object> d,string key) {
        object v;
        return d != null && d.TryGetValue(key,out v) ? v as Dictionary<string,object> : null;
    }
    static ArrayList Arr(Dictionary<string,object> d,string key) {
        object v;
        var list = d != null && d.TryGetValue(key,out v) ? v as ArrayList : null;
        return list ?? new ArrayList();
    }
}
}
