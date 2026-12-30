// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using System.Threading.Tasks;

namespace Coroq {
// Pure, read-only UI state/action model for official native QoL add-on updates.
// It uses built-in pinned descriptors and an offline, local-only source; it
// never downloads, writes files, enables rows or edits preferences. Shell's
// QolUi row applies the returned notes/warnings/actions through the existing
// SettingRow/Ask/Toast/QolJobs patterns.
internal enum QolUpdateUiState { None, Disabled, Unmanaged, UpToDate, Available, Blocked, Incompatible }

internal sealed class QolUpdateLine {
    internal string Key;
    internal object[] Args;

    internal string Format(Locale locale) {
        return locale.T(Key,Args ?? new object[0]);
    }
}

internal sealed class QolUpdateRowInfo {
    internal QolUpdateUiState State;
    internal OfficialUpdateOffer Offer;
    internal OfficialModRelease Target;
    internal RetainedSnapshot Retained;
    internal string InstalledVersion, TargetVersion, RetainedVersion;
    internal bool UpdateAction, RollbackAction;
    internal readonly List<QolUpdateLine> Notes = new List<QolUpdateLine>();
    internal readonly List<QolUpdateLine> Warnings = new List<QolUpdateLine>();
}

internal static class QolUpdateUi {
    internal static QolUpdateLine Line(string key,params object[] args) {
        return new QolUpdateLine { Key = key, Args = args ?? new object[0] };
    }

    static bool RecordHealthy(string qolStore,InstalledModRelease record) {
        try { QolRecovery.VerifyNativeRecord(qolStore,record); return true; }
        catch (QolArchiveFailure) { return false; }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }

    internal static QolUpdateRowInfo Evaluate(QolStatus status,Preferences prefs,GameEntry game,string qolStore) {
        var info = new QolUpdateRowInfo();
        if (status == null || status.Item == null || !status.Item.DownloadOnly) return info;
        string addonId = status.Item.Id;

        // Homestead policy guidance/warnings are always non-mutating and never
        // seed or edit user settings.
        if (String.Equals(addonId,Qol.HomesteadId,StringComparison.OrdinalIgnoreCase)) {
            info.Notes.Add(Line("qolHomesteadNoSeed"));
            info.Notes.Add(Line("qolHomesteadManualGuidance"));
            info.Warnings.Add(Line("qolWarningSaveBackup"));
            info.Warnings.Add(Line("qolWarningVehicleCollection"));
        }

        // The update UI stays off under the default-false feature switch.
        if (!OfficialModUpdates.Enabled) return info;

        if (!status.Enabled) {
            info.State = QolUpdateUiState.Disabled;
            info.Notes.Add(Line("qolUpdateManualEnable"));
            return info;
        }

        bool partial = false;
        try { partial = File.Exists(Path.Combine(qolStore,".partial-" + addonId)); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; }

        RetainedSnapshot retained = null;
        try { retained = QolRecovery.InspectRetained(qolStore,addonId); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; retained = null; }
        info.Retained = retained;
        if (retained != null) info.RetainedVersion = retained.Version;

        OfficialModRelease release = OfficialModUpdates.Descriptor(addonId);
        info.Target = release;
        if (release != null) info.TargetVersion = release.Version;

        bool recordFile = false;
        InstalledModRelease record = null;
        try {
            recordFile = File.Exists(OfficialModUpdates.InstalledPath(qolStore,addonId));
            record = QolRecovery.ReadInstalledStrict(qolStore,addonId);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }

        if (recordFile && record == null) {
            info.State = QolUpdateUiState.Blocked;
            info.Warnings.Add(Line("qolUpdateBlockedRecord"));
            return info;
        }
        if (record == null || release == null) {
            info.State = QolUpdateUiState.Unmanaged;
            return info;
        }
        info.InstalledVersion = record.version;
        bool recordHealthy = RecordHealthy(qolStore,record);
        bool rollback = retained != null && !partial && recordHealthy
            && !String.Equals(retained.Version,record.version,StringComparison.Ordinal)
            && retained.Record != null && String.Equals(retained.Record.addonId,addonId,StringComparison.OrdinalIgnoreCase)
            && status.Installed;
        info.RollbackAction = rollback;
        if (rollback) info.Notes.Add(Line("qolRollbackAvailable",retained.Version));

        bool compatible = OfficialModUpdates.CompatibleTarget(release,record);
        var source = new OfflineOfficialSource(qolStore,status.Enabled,compatible);
        OfficialUpdateOffer offer;
        try { offer = OfficialModUpdates.Check(source,addonId,record.version,qolStore); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            info.State = QolUpdateUiState.Blocked;
            info.Warnings.Add(Line("qolUpdateBlocked"));
            return info;
        }
        info.Offer = offer;
        if (offer.Blockers.Contains("feature-disabled")) return info;

        List<ModConflict> conflicts = ModInventory.ConflictsFor(qolStore,addonId,prefs,game);
        ModUpdatePreflightResult preflight = ModUpdatePreflight.Evaluate(offer,conflicts,recordHealthy,partial);
        if (offer.State == UpdateOfferState.Available) {
            if (preflight.Blockers.Count == 0) {
                info.State = QolUpdateUiState.Available;
                info.UpdateAction = true;
                info.Notes.Add(Line("qolUpdateAvailable",record.version,release.Version));
            } else {
                info.State = QolUpdateUiState.Blocked;
                AddPreflightWarnings(info,conflicts,recordHealthy,partial);
                if (info.Warnings.All(line => line.Key != "qolUpdateBlockedConflict" && line.Key != "qolUpdateBlockedUnhealthy" && line.Key != "qolUpdateBlockedPartial"))
                    info.Warnings.Add(Line("qolUpdateBlocked"));
            }
        } else if (offer.State == UpdateOfferState.Blocked) {
            bool incompatible = offer.Blockers.Contains("compatibility-blocked");
            info.State = incompatible ? QolUpdateUiState.Incompatible : QolUpdateUiState.Blocked;
            if (incompatible) info.Warnings.Add(Line("qolUpdateBlockedIncompatible",release.Version));
            else if (offer.Blockers.Contains("installed-newer-than-official")) info.Warnings.Add(Line("qolUpdateBlockedNewer",record.version,release.Version));
            else if (offer.Blockers.Contains("official-descriptor-mismatch")) info.Warnings.Add(Line("qolUpdateBlockedDescriptor"));
            else if (offer.Blockers.Contains("installed-record-invalid")) info.Warnings.Add(Line("qolUpdateBlockedRecord"));
            else info.Warnings.Add(Line("qolUpdateBlocked"));
            AddPreflightWarnings(info,conflicts,recordHealthy,partial);
        } else if (offer.State == UpdateOfferState.UpToDate) {
            info.State = QolUpdateUiState.UpToDate;
        } else {
            info.State = QolUpdateUiState.Unmanaged;
        }
        return info;
    }

    static void AddPreflightWarnings(QolUpdateRowInfo info,List<ModConflict> conflicts,bool recordHealthy,bool partial) {
        if (!recordHealthy) AddWarning(info,Line("qolUpdateBlockedUnhealthy"));
        if (partial) AddWarning(info,Line("qolUpdateBlockedPartial"));
        if (conflicts == null) return;
        foreach (ModConflict conflict in conflicts) {
            if (conflict == null) continue;
            AddWarning(info,Line("qolUpdateBlockedConflict",conflict.OtherName ?? ""));
        }
    }

    static void AddWarning(QolUpdateRowInfo info,QolUpdateLine line) {
        foreach (QolUpdateLine existing in info.Warnings) {
            if (existing.Key != line.Key) continue;
            object[] a = existing.Args ?? new object[0], b = line.Args ?? new object[0];
            if (a.Length == b.Length) {
                bool same = true;
                for (int i = 0; i < a.Length; i++)
                    if (!String.Equals(Convert.ToString(a[i]),Convert.ToString(b[i]),StringComparison.Ordinal)) { same = false; break; }
                if (same) return;
            }
        }
        info.Warnings.Add(line);
    }

    internal static string UpdateConfirmBody(Locale locale,QolUpdateRowInfo info,string licenseDetail,string sizeText) {
        OfficialModRelease release = info == null ? null : info.Target;
        if (release == null) return "";
        var lines = new List<string>();
        lines.Add(locale.T("qolUpdateConfirmDelta",info.InstalledVersion ?? "",release.Version ?? ""));
        lines.Add(locale.T("qolUpdateConfirmSource",release.AssetUrl ?? ""));
        lines.Add(locale.T("qolUpdateConfirmLicense",licenseDetail ?? release.LicenseName ?? ""));
        lines.Add(locale.T("qolUpdateConfirmSize",sizeText ?? ""));
        lines.Add(locale.T("qolUpdateConfirmProvenance",locale.T("qolUpdateProvenanceVerified")));
        if (String.Equals(release.AddonId,Qol.HomesteadId,StringComparison.OrdinalIgnoreCase)) {
            lines.Add(locale.T("qolHomesteadManualGuidance"));
            lines.Add(locale.T("qolWarningSaveBackup"));
            lines.Add(locale.T("qolWarningVehicleCollection"));
        }
        lines.Add(locale.T("qolUpdateConfirmAsk"));
        return String.Join("\n",lines.ToArray());
    }

    internal static string RollbackConfirmBody(Locale locale,QolUpdateRowInfo info) {
        string retained = info == null ? "" : (info.RetainedVersion ?? "");
        string current = info == null ? "" : (info.InstalledVersion ?? "");
        return locale.T("qolRollbackConfirmBody",retained,current);
    }

    static void Report(Action<int> progress,int percent) {
        if (progress == null) return;
        if (percent < 0) percent = 0;
        if (percent > 100) percent = 100;
        progress(percent);
    }

    internal static QolInstallOutcome ExecuteUpdate(string qolStore,OfficialUpdateOffer offer,OfficialModRelease release,bool userConfirmed,
        IEnumerable<ModConflict> conflicts,Action<int> progress) {
        Report(progress,0);
        var gate = new OfficialModUpdateGate();
        string refusal;
        if (!gate.Allow(offer,userConfirmed,out refusal))
            return QolInstallOutcome.Error("qolErrorUpdateRefused",refusal ?? "refused");
        if (release == null) return QolInstallOutcome.Error("qolErrorUpdateRefused","release-missing");
        try {
            OfficialModRelease descriptor = OfficialModUpdates.Descriptor(release.AddonId);
            if (descriptor == null || !QolRecovery.SameRelease(release,descriptor))
                return QolInstallOutcome.Error("qolErrorManifest","release descriptor does not match the built-in official descriptor");
            if (offer == null || offer.Archive == null || offer.Archive.Size != release.AssetSize
                || !String.Equals(offer.Archive.Sha256,release.AssetSha256,StringComparison.OrdinalIgnoreCase)
                || !String.Equals(offer.SourceUrl,release.AssetUrl,StringComparison.Ordinal)
                || !String.Equals(offer.LicenseName,release.LicenseName,StringComparison.Ordinal)
                || !String.Equals(offer.OfficialVersion,release.Version,StringComparison.Ordinal))
                return QolInstallOutcome.Error("qolErrorUpdateRefused","offer-release-mismatch");
            List<ModConflict> list = conflicts == null ? new List<ModConflict>() : conflicts.Where(c => c != null).ToList();
            if (list.Count > 0)
                return QolInstallOutcome.Error("qolErrorConflict","user mod or script hook conflicts with " + (list[0].OtherName ?? ""),list[0].OtherName ?? "");
            QolRecovery.ValidateRelease(release);
            string root = QolRecovery.RootPath(qolStore);
            string staging = null;
            try {
                string stagingParent = Path.Combine(root,".staging");
                Directory.CreateDirectory(stagingParent);
                QolArchive.RequireNoReparse(stagingParent);
                staging = Path.Combine(stagingParent,"update-download-" + release.AddonId + "-" + Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(staging);
                QolArchive.RequireNoReparse(staging);
                string archive = Path.Combine(staging,"download.zip");
                QolCatalogItem item = release.CatalogItem();
                Report(progress,2);
                QolDownload.DownloadArchive(item,archive,delegate(long bytes) {
                    int percent = item.AssetSize > 0 ? (int)Math.Min(60L,bytes * 60L / item.AssetSize) : 0;
                    Report(progress,2 + percent);
                });
                Report(progress,65);
                QolUpdateSource source = QolRecovery.UpdateSource(root,release);
                IRecoveryTransaction txn = source.Prepare(archive);
                Report(progress,72);
                try {
                    txn.Apply();
                    Report(progress,88);
                    txn.Commit();
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    string key = e is QolArchiveFailure ? ((QolArchiveFailure)e).Key : "qolErrorWrite";
                    string detail = e.Message;
                    if (txn.Applied) {
                        try { txn.Rollback(); }
                        catch (Exception rollbackError) {
                            if (rollbackError is OutOfMemoryException) throw;
                            return QolInstallOutcome.Error("qolErrorRollbackFailed",detail + "; " + rollbackError.Message);
                        }
                    }
                    return QolInstallOutcome.Error(key,detail);
                }
                Report(progress,100);
                return QolInstallOutcome.Success();
            } finally {
                if (staging != null) QolArchive.Cleanup(staging);
            }
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure f) { return QolInstallOutcome.Error(f.Key,f.Message); }
        catch (WebException e) { return QolInstallOutcome.Error("qolErrorOffline",e.Message); }
        catch (HttpRequestException e) { return QolInstallOutcome.Error("qolErrorOffline",e.Message); }
        catch (SocketException e) { return QolInstallOutcome.Error("qolErrorOffline",e.Message); }
        catch (TaskCanceledException e) { return QolInstallOutcome.Error("qolErrorOffline",e.Message); }
        catch (AggregateException e) {
            Exception inner = e.GetBaseException();
            if (inner is WebException || inner is HttpRequestException || inner is SocketException || inner is TaskCanceledException)
                return QolInstallOutcome.Error("qolErrorOffline",inner.Message);
            if (inner is IOException || inner is UnauthorizedAccessException) return QolInstallOutcome.Error("qolErrorWrite",inner.Message);
            if (inner is InvalidDataException) return QolInstallOutcome.Error("qolErrorArchive",inner.Message);
            return QolInstallOutcome.Error("qolErrorUpdateFailed",inner.GetType().Name + ": " + inner.Message);
        }
        catch (IOException e) { return QolInstallOutcome.Error("qolErrorWrite",e.Message); }
        catch (UnauthorizedAccessException e) { return QolInstallOutcome.Error("qolErrorWrite",e.Message); }
        catch (InvalidDataException e) { return QolInstallOutcome.Error("qolErrorArchive",e.Message); }
        catch (Problem e) { return QolInstallOutcome.Error("qolErrorArchive",e.Message); }
        catch (Exception e) { return QolInstallOutcome.Error("qolErrorUpdateFailed",e.GetType().Name + ": " + e.Message); }
    }

    internal static QolInstallOutcome ExecuteRollback(string qolStore,string addonId,bool userConfirmed,Action<int> progress) {
        Report(progress,0);
        if (!userConfirmed) return QolInstallOutcome.Error("qolErrorRollbackRefused","user-confirmation-required");
        try {
            string root = QolRecovery.RootPath(qolStore);
            RetainedSnapshot retained = QolRecovery.InspectRetained(root,addonId);
            if (retained == null) return QolInstallOutcome.Error("qolErrorNoRetained","no verified retained previous release");
            Report(progress,10);
            QolRollbackSource source = QolRecovery.RollbackSource(root,addonId);
            IRecoveryTransaction txn = source.Prepare(null);
            Report(progress,30);
            try {
                txn.Apply();
                Report(progress,75);
                txn.Commit();
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                string key = e is QolArchiveFailure ? ((QolArchiveFailure)e).Key : "qolErrorWrite";
                string detail = e.Message;
                if (txn.Applied) {
                    try { txn.Rollback(); }
                    catch (Exception rollbackError) {
                        if (rollbackError is OutOfMemoryException) throw;
                        return QolInstallOutcome.Error("qolErrorRollbackFailed",detail + "; " + rollbackError.Message);
                    }
                }
                return QolInstallOutcome.Error(key,detail);
            }
            Report(progress,100);
            return QolInstallOutcome.Success();
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure f) { return QolInstallOutcome.Error(f.Key,f.Message); }
        catch (Exception e) { return QolInstallOutcome.Error("qolErrorRollbackFailed",e.GetType().Name + ": " + e.Message); }
    }
}
}
