// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;

namespace Coroq {
internal static class FileSwap {
    const string Copying = ".copying";
    internal static Action Step;
    internal static Func<string,string,bool> Link = (link,file) => CreateHardLink(link,file,IntPtr.Zero);
    [DllImport("kernel32.dll",EntryPoint = "CreateHardLinkW",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern bool CreateHardLink(string link,string file,IntPtr security);

    static int Rank(string file) { return ProductNames.IsDesktop(file) ? 2 : ProductNames.IsLauncher(file) ? 1 : 0; }
    static List<string> Order(IEnumerable<string> outgoing,IEnumerable<string> incoming) {
        return outgoing.Concat(incoming).Distinct(Files.Names).OrderBy(Rank).ToList();
    }
    static void Next() { if (Step != null) Step(); }
    static void Shift(string file,string from,string to) {
        Next();
        Directory.CreateDirectory(Path.GetDirectoryName(to));
        Updater.Retry(file,() => File.Move(from,to));
    }
    static void Over(string file,string from,string at) {
        Updater.Retry(file,() => { if (!Files.Over(from,at)) throw new IOException(file,Marshal.GetHRForLastWin32Error()); });
    }
    static void Put(string file,string from,string at) { Next(); Over(file,from,at); }
    static bool Twin(string file,string at,string aside) {
        Next();
        Directory.CreateDirectory(Path.GetDirectoryName(aside));
        if (Link(aside,at)) return true;
        string copy = aside + Copying;
        try {
            Updater.Retry(file,() => File.Copy(at,copy,true));
            Files.Settle(copy);
            Next();
            Over(file,copy,aside);
            return true;
        } catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException)) throw;
            Drop(copy);
            return false;
        }
    }
    static void Drop(string copy) { try { File.Delete(copy); } catch (IOException) {} catch (UnauthorizedAccessException) {} }
    internal static bool Unfinished(string file) { return file.EndsWith(Copying,StringComparison.OrdinalIgnoreCase); }
    static void Trade(string file,string at,string aside,string fresh) {
        bool twin = File.Exists(aside), whole = Rank(file) > 0 && Updater.Free(at) && (File.GetAttributes(at) & FileAttributes.ReadOnly) == 0;
        if (whole && !twin) twin = Twin(file,at,aside);
        if (whole && twin) { Put(file,fresh,at); return; }
        Shift(file,at,twin ? aside + ".old" : aside);
        Shift(file,fresh,at);
    }
    static bool Waits(string file,string fresh,string at,bool saved) {
        return File.Exists(fresh) && !(Rank(file) > 0 && File.Exists(at) && (Confined.SameFile(fresh,at) || (saved && Alike(fresh,at))));
    }
    static bool Alike(string a,string b) { return new FileInfo(a).Length == new FileInfo(b).Length && Updater.HashFile(a) == Updater.HashFile(b); }
    static void Tidy(string file,string old,string fresh) {
        if (Rank(file) == 0) return;
        foreach (string copy in new[]{ old + Copying,fresh + Copying }) if (File.Exists(copy)) Drop(copy);
    }

    internal static void Forward(string install,string aside,string source,ICollection<string> outgoing,ICollection<string> incoming) {
        Files.NoLinks(aside); Files.NoLinks(source);
        var leaving = new HashSet<string>(outgoing,Files.Names);
        var coming = new HashSet<string>(incoming,Files.Names);
        foreach (string f in Order(outgoing,incoming)) {
            string at = Path.Combine(install,f), old = Path.Combine(aside,f), fresh = Path.Combine(source,f);
            bool comes = coming.Contains(f), there = File.Exists(at), left = leaving.Contains(f), saved = left && File.Exists(old);
            Tidy(f,old,fresh);
            if (comes && !Waits(f,fresh,at,saved)) {
                if (there && (saved || !left)) continue;
                throw new FileNotFoundException(f);
            }
            if (!there) { if (comes) Shift(f,fresh,at); }
            else if (left && !saved) { if (comes) Trade(f,at,old,fresh); else Shift(f,at,old); }
            else if (comes) Put(f,fresh,at);
        }
    }

    internal static void Back(string install,string aside,string source,ICollection<string> outgoing,ICollection<string> incoming) {
        Files.NoLinks(aside); Files.NoLinks(source);
        var leaving = new HashSet<string>(outgoing,Files.Names);
        var coming = new HashSet<string>(incoming,Files.Names);
        foreach (string f in Enumerable.Reverse(Order(outgoing,incoming))) {
            string at = Path.Combine(install,f), old = Path.Combine(aside,f), fresh = Path.Combine(source,f);
            bool there = File.Exists(at), left = leaving.Contains(f), saved = left && File.Exists(old);
            Tidy(f,old,fresh);
            bool swapped = there && coming.Contains(f) && !Waits(f,fresh,at,saved) && (saved || !left);
            if (swapped && saved) Trade(f,at,fresh,old);
            else if (swapped) Shift(f,at,fresh);
            else if (saved && !there) Shift(f,old,at);
        }
    }
}
}
