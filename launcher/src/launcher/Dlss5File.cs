// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

namespace Coroq {
internal static class Dlss5File {
    internal const string Model = "DLSSNR";
    const long Margin = 64L << 20;
    internal static Func<string,string> ModelProbe;
    internal static Func<string,long> Free = FormerFolders.Free;
    internal static Func<Stream,Stream,string> Copy = Files.Hash;

    static string ModelOf(string path) { return ModelProbe != null ? ModelProbe(path) : (FileVersionInfo.GetVersionInfo(path).InternalName ?? "").Trim(); }

    internal static Problem Refusal(string path,bool exact) {
        string file = NvidiaFiles.NeuralRendering, name = Path.GetFileName(path);
        var state = NvidiaFiles.Check(NvidiaFiles.Of(file),path,NvidiaFiles.SignerProbe ?? Authenticode.Certificate);
        if (state == NvidiaFiles.State.Verified) return null;
        string model = ModelOf(path);
        bool nameless = model.Length == 0 && state != NvidiaFiles.State.OtherVersion && Files.Names.Equals(name,file);
        if (model != Model && !nameless) return new Problem("dlss5FileOther",name);
        if (state != NvidiaFiles.State.OtherVersion) return new Problem(NvidiaFiles.SentenceKey(state),name);
        return exact ? new Problem("dlss5NotForRtx40",file) : null;
    }

    internal static void Take(string path,string folder,bool exact,Func<bool> busy) {
        string from = Files.Full(path), file = NvidiaFiles.NeuralRendering, to = Path.Combine(folder,file), part = to + ".part";
        long size = 0;
        try {
            string sha = null;
            using (var input = Open(from)) {
                var refusal = Refusal(from,exact);
                if (refusal != null) throw refusal;
                if (Files.Names.Equals(from,to)) { NvidiaFiles.Verify(folder,file); return; }
                size = input.Length;
                Ready(folder,size,busy);
                using (var output = new FileStream(part,FileMode.Create,FileAccess.Write,FileShare.None)) { sha = Copy(input,output); output.Flush(true); }
            }
            if (Updater.HashFile(part) != sha) throw new Problem("repairFailed",file);
            if (busy()) throw new Problem("repairLater");
            Place(part,to);
            NvidiaFiles.Verify(folder,file);
        } catch (IOException e) {
            if (!Files.DiskFull(e)) throw;
            throw NoRoom(folder,size);
        } finally { Drop(part); }
    }
    static void Drop(string file) { try { File.Delete(file); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; } }
    static FileStream Open(string path) {
        try { return new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read); }
        catch (IOException e) { if ((e.HResult & 0xFFFF) != 0x20) throw; throw new Problem("repairLocked",Path.GetFileName(path)); }
    }
    static void Ready(string folder,long size,Func<bool> busy) {
        if (busy()) throw new Problem("repairLater");
        Files.NoLinks(folder);
        if (!Updater.Writable(folder)) throw new Problem("repairUnwritable");
        long free = Free(folder);
        if (free >= 0 && free < size + Margin) throw NoRoom(folder,size);
    }
    static void Place(string part,string to) {
        try {
            var old = new FileInfo(to);
            if (old.Exists && old.IsReadOnly) old.IsReadOnly = false;
            Files.Publish(part,to);
        } catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException) || Files.DiskFull(e)) throw;
            throw new Problem("repairLocked",Path.GetFileName(to));
        }
    }
    static Problem NoRoom(string folder,long size) {
        return new Problem("repairNoRoom",Path.GetPathRoot(Files.Full(folder)).TrimEnd('\\'),(size + Margin + (1 << 20) - 1) >> 20,Math.Max(0,Free(folder)) >> 20);
    }
}

internal sealed partial class Shell {
    internal static Func<string> NeuralFileProbe;

    void ChooseNeuralFile() {
        if (demo && NeuralFileProbe == null || RefusedWhilePlaying()) return;
        string path = null;
        if (NeuralFileProbe != null) path = NeuralFileProbe();
        else {
            var dialog = new Microsoft.Win32.OpenFileDialog { Filter = T("dllFilter") + " (*.dll)|*.dll", CheckFileExists = true, Title = NvidiaFiles.NeuralRendering };
            if (dialog.ShowDialog(this) == true) path = dialog.FileName;
        }
        if (path != null) TakeNeuralFile(path);
    }
    void TakeNeuralFile(string path) {
        string folder = NeuralFolder;
        bool exact = Dlss5.Unlocked(SettingsGpu,EngineCapabilities());
        Func<bool> busy = () => (EnginePidsProbe != null ? EnginePidsProbe() : Product.EnginePids()).Any();
        Work(() => Task.Run(delegate { Dlss5File.Take(path,folder,exact,busy); }),T("busy"));
    }
}
}
