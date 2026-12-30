// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;

namespace Coroq {
// Save snapshot/restore component for Indica 0.4.0. It is a thin contract
// adapter over the existing Archives implementation: snapshot creation and
// verification stay in Archives, while restore is exposed as an all-or-nothing
// IRecoveryTransaction with explicit rollback and commit.
internal sealed class SaveSnapshots : IRecoverySource {
    internal const string Format = "indica-save-archive";
    readonly Preferences prefs;
    readonly string history, build;

    internal SaveSnapshots(Preferences prefs,string history,string build) {
        if (prefs == null) throw new ArgumentNullException("prefs");
        if (String.IsNullOrEmpty(history)) throw new ArgumentException("history");
        if (String.IsNullOrEmpty(build)) throw new ArgumentException("build");
        this.prefs = prefs; this.history = history; this.build = build;
    }

    public string Name { get { return "save-snapshots"; } }
    public RecoveryScope Scope { get { return RecoveryScope.SaveData; } }

    internal string Create(string reason,string label = null) {
        string snapshot = Archives.Write(prefs.ActiveData,history,build,reason,label);
        Archives.Prune(history,prefs);
        return snapshot;
    }

    public RecoveryManifest Inspect(string artifact) {
        Coroq.Manifest source = Archives.Inspect(artifact,null);
        var manifest = new RecoveryManifest { Format = Format, Version = source.format_version, Scope = RecoveryScope.SaveData,
            ScopeId = Path.GetFileNameWithoutExtension(artifact), CreatedUtc = source.created_at, Reason = source.reason, Label = source.label };
        foreach (var file in source.files)
            manifest.Entries.Add(new RecoveryEntry { Path = file.path, Size = file.size, Sha256 = file.sha256 });
        string error;
        if (!ReliabilityContract.ValidManifest(manifest,out error)) throw new InvalidDataException(error);
        return manifest;
    }

    public IRecoveryTransaction Prepare(string artifact) {
        return Archives.PrepareRestore(artifact,prefs,history,build);
    }
}
}
