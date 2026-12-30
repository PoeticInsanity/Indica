// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;

namespace Coroq {
internal sealed class QolJobView {
    internal bool Busy;
    internal int Percent;
    internal string ErrorKey, ErrorArg, Detail;
}

internal static class QolJobs {
    sealed class State {
        internal bool Busy;
        internal int Percent, Reported;
        internal string ErrorKey, ErrorArg, Detail;
    }
    static readonly object gate = new object();
    static readonly Dictionary<string,State> states = new Dictionary<string,State>(StringComparer.OrdinalIgnoreCase);

    internal static void Reset() { lock (gate) states.Clear(); }

    internal static QolJobView Get(string id) {
        lock (gate) {
            State s;
            if (id == null || !states.TryGetValue(id,out s) || (!s.Busy && s.ErrorKey == null)) return null;
            return new QolJobView { Busy = s.Busy, Percent = s.Percent, ErrorKey = s.ErrorKey, ErrorArg = s.ErrorArg, Detail = s.Detail };
        }
    }

    internal static bool Busy(string id) {
        lock (gate) {
            State s;
            return id != null && states.TryGetValue(id,out s) && s.Busy;
        }
    }

    internal static void Fail(string id,string errorKey,string errorArg,string detail) {
        lock (gate) {
            State s;
            if (!states.TryGetValue(id,out s)) states[id] = s = new State();
            s.Busy = false; s.Percent = 0; s.Reported = 0;
            s.ErrorKey = errorKey; s.ErrorArg = errorArg; s.Detail = detail;
        }
    }

    internal static void ClearError(string id) {
        lock (gate) {
            State s;
            if (id != null && states.TryGetValue(id,out s) && !s.Busy) states.Remove(id);
        }
    }

    internal static bool Start(string id,QolCatalogItem item,Action<int> onChange,Action<QolInstallOutcome> onDone) {
        lock (gate) {
            State s;
            if (states.TryGetValue(id,out s) && s.Busy) return false;
            states[id] = s = new State { Busy = true, Percent = 0, Reported = 0 };
        }
        Task.Run(delegate {
            QolInstallOutcome outcome;
            try {
                outcome = QolDownload.Install(item,delegate(int percent) {
                    if (percent < 0) percent = 0;
                    if (percent > 100) percent = 100;
                    bool report = false;
                    lock (gate) {
                        State s;
                        if (states.TryGetValue(id,out s) && s.Busy) {
                            s.Percent = percent;
                            if (percent >= 100 || percent - s.Reported >= 2) { s.Reported = percent; report = true; }
                        }
                    }
                    if (report && onChange != null) {
                        try { onChange(percent); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                    }
                });
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                outcome = QolInstallOutcome.Error("qolErrorDownload",e.GetType().Name + ": " + e.Message);
            }
            try { QolStore.ApplyInstallOutcome(id,outcome.Ok); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; outcome = QolInstallOutcome.Error("qolErrorWrite",e.Message); }
            lock (gate) {
                State s;
                if (!states.TryGetValue(id,out s)) states[id] = s = new State();
                s.Busy = false;
                if (outcome.Ok) { s.Percent = 100; s.ErrorKey = s.ErrorArg = s.Detail = null; }
                else { s.ErrorKey = outcome.ErrorKey; s.ErrorArg = outcome.ErrorArg; s.Detail = outcome.Detail; }
            }
            if (onDone != null) {
                try { onDone(outcome); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
            }
        });
        return true;
    }

    // Runs an explicit update/rollback work item in the same job slot as a
    // download, reporting progress and errors, but never touches state.json or
    // enabled flags (callers refresh the snapshot afterwards).
    internal static bool StartUpdate(string id,Func<Action<int>,QolInstallOutcome> work,Action<int> onChange,Action<QolInstallOutcome> onDone) {
        if (work == null) return false;
        lock (gate) {
            State s;
            if (states.TryGetValue(id,out s) && s.Busy) return false;
            states[id] = s = new State { Busy = true, Percent = 0, Reported = 0 };
        }
        Task.Run(delegate {
            QolInstallOutcome outcome;
            try {
                outcome = work(delegate(int percent) {
                    if (percent < 0) percent = 0;
                    if (percent > 100) percent = 100;
                    bool report = false;
                    lock (gate) {
                        State s;
                        if (states.TryGetValue(id,out s) && s.Busy) {
                            s.Percent = percent;
                            if (percent >= 100 || percent - s.Reported >= 2) { s.Reported = percent; report = true; }
                        }
                    }
                    if (report && onChange != null) {
                        try { onChange(percent); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                    }
                });
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                outcome = QolInstallOutcome.Error("qolErrorUpdateFailed",e.GetType().Name + ": " + e.Message);
            }
            if (outcome == null) outcome = QolInstallOutcome.Error("qolErrorUpdateFailed","no outcome");
            lock (gate) {
                State s;
                if (!states.TryGetValue(id,out s)) states[id] = s = new State();
                s.Busy = false;
                if (outcome.Ok) { s.Percent = 100; s.ErrorKey = s.ErrorArg = s.Detail = null; }
                else { s.ErrorKey = outcome.ErrorKey; s.ErrorArg = outcome.ErrorArg; s.Detail = outcome.Detail; }
            }
            if (onDone != null) {
                try { onDone(outcome); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
            }
        });
        return true;
    }
}

internal sealed class QolInstallOutcome {
    internal bool Ok;
    internal string ErrorKey, ErrorArg, Detail;
    internal static QolInstallOutcome Success() { return new QolInstallOutcome { Ok = true }; }
    internal static QolInstallOutcome Error(string key,string detail,string arg = null) {
        return new QolInstallOutcome { Ok = false, ErrorKey = key, Detail = detail, ErrorArg = arg };
    }
}

// Download-on-toggle installer for the two native QoL add-ons. Only the pinned
// official release asset URL is accepted. The archive is fetched into a
// temporary staging folder inside the hidden store, verified by size and
// SHA-256, extracted with zip-slip/path-traversal/reparse/size/file-count
// guards, verified against the runtime pins, then each file is published
// atomically into qol\native. Staging (including the archive) is always removed.
// Archive extraction/verification/publish helpers live in QolArchive.cs.
internal static class QolDownload {
    internal static Action<string,string,long,string,Action<long>> Fetcher;
    // Test seams for simulated AV/IO lock failures in the publish phase.
    internal static Action<string,int> PublishProbe;
    internal static Action RollbackProbe;

    internal static long MaxArchiveBytes = 256L * 1024 * 1024;
    internal static long MaxExtractFileBytes = 128L * 1024 * 1024;
    internal static long MaxExtractTotalBytes = 256L * 1024 * 1024;
    internal static int MaxExtractFiles = 20000;
    internal static int MaxExtractEntries = 40000;

    static void Report(Action<int> progress,int percent) { QolArchive.Report(progress,percent); }

    internal static QolInstallOutcome Install(QolCatalogItem item,Action<int> progress) {
        string staging = null;
        try {
            QolArchive.ValidateItem(item,MaxArchiveBytes);
            string store = Qol.StoreRoot;
            QolArchive.RequireNoReparse(store);
            string stagingParent = Path.Combine(store,".staging");
            QolArchive.RequireNoReparse(stagingParent);
            staging = Path.Combine(stagingParent,item.Id + "-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(staging);
            QolArchive.RequireNoReparse(staging);
            string archive = Path.Combine(staging,"download.zip");
            Report(progress,0);
            Fetch(item,archive,delegate(long bytes) {
                int percent = item.AssetSize > 0 ? (int)Math.Min(70L,bytes * 70L / item.AssetSize) : 0;
                Report(progress,percent);
            });
            QolArchive.VerifyArchive(archive,item);
            string extracted = Path.Combine(staging,"files");
            Directory.CreateDirectory(extracted);
            QolArchive.RequireNoReparse(extracted);
            Dictionary<string,QolArchiveFile> files = QolArchive.Extract(archive,extracted,item,progress,MaxExtractFileBytes,MaxExtractTotalBytes,MaxExtractFiles,MaxExtractEntries);
            QolArchive.VerifyRuntime(item,files);
            QolArchive.InstallFiles(extracted,files,item,staging,progress,PublishProbe,RollbackProbe);
            Report(progress,100);
            return QolInstallOutcome.Success();
        } catch (QolArchiveFailure f) {
            return QolInstallOutcome.Error(f.Key,f.Message);
        } catch (WebException e) {
            return QolInstallOutcome.Error("qolErrorOffline",e.Message);
        } catch (HttpRequestException e) {
            return QolInstallOutcome.Error("qolErrorOffline",e.Message);
        } catch (System.Net.Sockets.SocketException e) {
            return QolInstallOutcome.Error("qolErrorOffline",e.Message);
        } catch (TaskCanceledException e) {
            return QolInstallOutcome.Error("qolErrorOffline",e.Message);
        } catch (AggregateException e) {
            Exception inner = e.GetBaseException();
            if (inner is WebException || inner is HttpRequestException || inner is System.Net.Sockets.SocketException || inner is TaskCanceledException)
                return QolInstallOutcome.Error("qolErrorOffline",inner.Message);
            if (inner is IOException || inner is UnauthorizedAccessException) return QolInstallOutcome.Error("qolErrorWrite",inner.Message);
            if (inner is InvalidDataException) return QolInstallOutcome.Error("qolErrorArchive",inner.Message);
            return QolInstallOutcome.Error("qolErrorDownload",inner.GetType().Name + ": " + inner.Message);
        } catch (IOException e) {
            return QolInstallOutcome.Error("qolErrorWrite",e.Message);
        } catch (UnauthorizedAccessException e) {
            return QolInstallOutcome.Error("qolErrorWrite",e.Message);
        } catch (InvalidDataException e) {
            return QolInstallOutcome.Error("qolErrorArchive",e.Message);
        } catch (Problem e) {
            return QolInstallOutcome.Error("qolErrorArchive",e.Message);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return QolInstallOutcome.Error("qolErrorDownload",e.GetType().Name + ": " + e.Message);
        } finally {
            if (staging != null) QolArchive.Cleanup(staging);
        }
    }

    // Uses the existing verified download transport (Fetcher seam in tests or
    // HttpFetch in explicit user actions) into a caller-owned staging path;
    // callers must verify size/SHA-256 and clean up the staging folder.
    internal static void DownloadArchive(QolCatalogItem item,string destination,Action<long> progress) {
        if (item == null || String.IsNullOrEmpty(item.AssetUrl) || String.IsNullOrEmpty(destination))
            throw new QolArchiveFailure("qolErrorDownload","download request is incomplete");
        Fetch(item,destination,progress);
    }

    static void Fetch(QolCatalogItem item,string dest,Action<long> progress) {
        if (Fetcher != null) { Fetcher(item.AssetUrl,dest,item.AssetSize,item.AssetSha256,progress); return; }
        HttpFetch(item.AssetUrl,dest,item.AssetSize,progress);
    }

    static void HttpFetch(string url,string dest,long expectedSize,Action<long> progress) {
        using (var client = new HttpClient()) {
            client.Timeout = TimeSpan.FromMinutes(30);
            try { client.DefaultRequestHeaders.UserAgent.ParseAdd("Indica/" + Product.Version); } catch (FormatException) { }
            using (var response = client.GetAsync(url,HttpCompletionOption.ResponseHeadersRead).GetAwaiter().GetResult()) {
                response.EnsureSuccessStatusCode();
                long? declared = response.Content.Headers.ContentLength;
                if (declared.HasValue && declared.Value != expectedSize) throw new QolArchiveFailure("qolErrorMismatch","server content length " + declared.Value + " does not match " + expectedSize);
                using (var input = response.Content.ReadAsStreamAsync().GetAwaiter().GetResult())
                using (var output = new FileStream(dest,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                    var buffer = new byte[131072];
                    long total = 0, reported = 0;
                    int n;
                    while ((n = input.Read(buffer,0,buffer.Length)) > 0) {
                        total += n;
                        if (total > expectedSize) throw new QolArchiveFailure("qolErrorMismatch","download exceeded expected size");
                        output.Write(buffer,0,n);
                        if (progress != null && (total - reported >= 65536 || total == expectedSize)) { reported = total; progress(total); }
                    }
                    output.Flush(true);
                    if (progress != null) progress(total);
                }
            }
        }
    }
}
}
