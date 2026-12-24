// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed class FolderIssue {
    internal readonly string Role, PathName, Reason, Suggestion;
    internal FolderIssue(string role,string path,string reason,string suggestion = null) {
        Role = role; PathName = path; Reason = reason; Suggestion = suggestion;
    }
    internal string Text(Locale words) {
        return words.T("folderAt",words.T(Role),Place(words)) + "\n" + Said(words) +
            (Suggestion == null ? "" : "\n" + words.T("folderSuggest",Product.Shown(Suggestion)));
    }
    internal string Place(Locale words) {
        string shown = Product.Shown(PathName);
        return String.IsNullOrEmpty(shown) ? words.T("folderMissing") : new string(shown.Select(c => Char.IsControl(c) ? '?' : c).ToArray());
    }
    internal bool Away { get { return Reason == FolderPath.Away; } }
    string Said(Locale words) { return Away ? words.T(Reason,PathName.Substring(0,2).ToUpperInvariant()) : words.T(Reason); }
    internal string Why(Locale words) {
        string text = Said(words);
        if (Away) return text;
        int end = text.IndexOfAny(new[]{'.','。'});
        return end < 0 ? text : text.Substring(0,end);
    }
    internal static Problem Describe(Exception error,string role,string path,Preferences prefs = null,string home = null) {
        var problem = error as Problem ?? new Problem("unsafePath");
        if (problem.Folder != null) return problem;
        string why = problem.FolderReason;
        if (why == null) {
            switch (problem.Message) {
                case "storageProgram": case "storageGame": case "destinationExists": case "overlap":
                    why = problem.Message; break;
                default: why = error is PathTooLongException ? "folderLength" : "folderAccess"; break;
            }
        }
        string suggestion = prefs == null ? null : Suggest(prefs,home,role);
        problem.Folder = new FolderIssue(role,path,why,suggestion);
        return problem;
    }

    static string Suggest(Preferences p,string home,string role) {
        if (role != "data" && role != "cache") return null;
        foreach (string suffix in new[]{"","-2","-3","-4","-5","-6","-7","-8","-9"}) {
            try {
                string folder = FolderPath.Root(Path.Combine(Product.Local,"Indica",role + suffix));
                if (Directory.Exists(folder) || File.Exists(folder)) continue;
                FolderPath.Separate(folder,home);
                FolderPath.Separate(folder,Product.Base);
                Files.Separate(folder,Reached(role == "data" ? p.cache : p.data));
                if (p.profiles != null) foreach (var x in p.profiles)
                    if (x != null) Files.Separate(folder,Reached(x.folder));
                if (p.library != null) foreach (string root in StorageChoice.GameFolders(p)) FolderPath.Separate(folder,root);
                return folder;
            } catch (Exception e) { if (!FolderPath.Expected(e)) throw; }
        }
        return null;
    }
    static string Reached(string path) {
        try { return FolderPath.Root(path); }
        catch (Exception e) { if (!FolderPath.Expected(e)) throw; return path; }
    }
    internal static string Storage(Preferences p,string home,string role,string raw) {
        try {
            string path = FolderPath.Root(raw);
            try { FolderPath.Separate(path,home); FolderPath.Separate(path,Product.Base); }
            catch (Problem e) { if (role == "data") e.FolderReason = "storageProgram"; throw; }
            if (role == "data") Files.Separate(path,p.cache);
            return path;
        } catch (Exception e) {
            if (!FolderPath.Expected(e)) throw;
            throw Describe(e,role,raw,p,home);
        }
    }
}
}
