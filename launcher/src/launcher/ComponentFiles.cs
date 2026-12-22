// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class ComponentFiles {
    internal sealed class Part {
        internal readonly string Label, File;
        internal readonly bool Optional;
        internal Part(string label,string file,bool optional) { Label = label; File = file; Optional = optional; }
    }
    internal sealed class Found {
        internal string Label, File, Version, State;
    }
    internal static readonly Part[] Parts = {
        new Part("DLSS Super Resolution",@"streamline\nvngx_dlss.dll",false),
        new Part("DLSS Ray Reconstruction",@"streamline\nvngx_dlssd.dll",true),
        new Part("DLSS Frame Generation",@"streamline\nvngx_dlssg.dll",true),
        new Part("DLSS 5 Neural Rendering",@"streamline\nvngx_dlssnr.dll",true),
        new Part("Reflex Frame Warp",@"streamline\nvngx_latewarp.dll",true),
        new Part("Streamline",@"streamline\sl.interposer.dll",true),
        new Part("FSR",@"fsr\amd_fidelityfx_upscaler_dx12.dll",true),
        new Part("FSR Frame Generation",@"fsr\amd_fidelityfx_framegeneration_dx12.dll",true),
        new Part("XeSS",@"xess\libxess.dll",true),
        new Part("XeSS Frame Generation",@"xess\libxess_fg.dll",true),
        new Part("DirectX 12 Agility SDK",@"D3D12\D3D12Core.dll",false),
        new Part("SDL",@"SDL3.dll",true),
    };
    internal static bool Enabled { get { return Product.Enabled("COROQ_COMPONENTS_CARD"); } }

    internal static string VersionOf(string path) {
        try {
            var v = FileVersionInfo.GetVersionInfo(path);
            string text = !String.IsNullOrWhiteSpace(v.FileVersion) ? v.FileVersion : v.ProductVersion;
            if (String.IsNullOrWhiteSpace(text)) return null;
            text = text.Trim().Replace(", ",".").Replace(',','.');
            int space = text.IndexOf(' ');
            if (space > 0) text = text.Substring(0,space);
            return text.Length > 32 ? text.Substring(0,32) : text;
        } catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException) return null; throw; }
    }
    internal static List<Found> Read(string engine) {
        var list = new List<Found>();
        foreach (var part in Parts) {
            string path = Path.Combine(engine,part.File), name = Path.GetFileName(part.File);
            bool there;
            try { there = File.Exists(path); } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; there = false; }
            if (!there && part.Optional) continue;
            var found = new Found { Label = part.Label, File = part.File, Version = there ? VersionOf(path) : null, State = there ? "present" : "missing" };
            if (there && NvidiaFiles.Enabled && NvidiaFiles.Of(name) != null && part.File.StartsWith(@"streamline\",StringComparison.OrdinalIgnoreCase)) {
                var state = NvidiaFiles.Verify(NvidiaFiles.Folder(engine),name);
                found.State = state == NvidiaFiles.State.Verified ? "verified" : state == NvidiaFiles.State.Modified || state == NvidiaFiles.State.SignatureInvalid ? "changed" : "present";
            }
            list.Add(found);
        }
        return list;
    }
    internal static bool Broken(Found f) { return f.State == "changed" || (f.State == "missing" && !Parts.First(p => p.Label == f.Label).Optional); }
    internal static List<Found> Samples() {
        Func<string,string,string,Found> one = (label,version,state) => new Found { Label = label, Version = version, State = state };
        return new List<Found> { one("DLSS Super Resolution","310.4.0.0","verified"), one("DLSS Ray Reconstruction","310.4.0.0","verified"),
            one("DLSS Frame Generation","310.4.0.0","verified"), one("Streamline","2.9.0.0","verified"), one("FSR","4.0.2.0","present"),
            one("XeSS","3.0.2.0","present"), one("DirectX 12 Agility SDK","1.616.1.0","present"), one("SDL","3.2.20.0","present") };
    }
}
}
