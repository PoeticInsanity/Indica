// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class Guides {
    internal static readonly string[] Topics = {"overview","script-hooks","benchmark","troubleshooting","crash-reports","f10-menu","f10-quick",
        "f10-graphics","f10-display","f10-controls","f10-sound","f10-overlay","f10-system","recommendations","nvidia-profile","settings","cli","mcp"};
    internal static readonly string[] MenuPages = {"f10-quick","f10-graphics","f10-display","f10-controls","f10-sound","f10-overlay","f10-system"};
    internal const string ReleaseNotes = "RELEASE_NOTES.md";
    internal static string Name(string topic,string language) {
        Known(topic);
        return Path.Combine("docs",topic + (language == "fr" ? ".fr.md" : ".md"));
    }
    internal static string Find(string folder,string topic,string language) {
        Known(topic);
        return Mods.Guide(folder,language,topic);
    }
    internal static string Notes(string folder) {
        if (!Mods.FullPath(folder)) return null;
        string path = Path.Combine(folder,ReleaseNotes);
        return File.Exists(path) ? path : null;
    }
    static void Known(string topic) {
        if (!Topics.Contains(topic)) throw new ArgumentException("no guide for " + topic);
    }
}
}
