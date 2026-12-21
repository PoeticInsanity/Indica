// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;

namespace Coroq {
internal static class FileSwap {
    internal static Action Step;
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
    static void Put(string file,string from,string at) {
        Next();
        Updater.Retry(file,() => { if (!Files.Over(from,at)) throw new IOException(file,Marshal.GetHRForLastWin32Error()); });
    }
    static void Trade(string file,string at,string aside,string fresh) {
        bool twin = File.Exists(aside), whole = Rank(file) > 0 && Updater.Free(at) && (File.GetAttributes(at) & FileAttributes.ReadOnly) == 0;
        if (whole && !twin) {
            Next();
            Directory.CreateDirectory(Path.GetDirectoryName(aside));
            twin = CreateHardLink(aside,at,IntPtr.Zero);
        }
        if (whole && twin) { Put(file,fresh,at); return; }
        Shift(file,at,twin ? aside + ".old" : aside);
        Shift(file,fresh,at);
    }
    static bool Waits(string file,string fresh,string at) {
        return File.Exists(fresh) && !(Rank(file) > 0 && File.Exists(at) && Confined.SameFile(fresh,at));
    }

    internal static void Forward(string install,string aside,string source,ICollection<string> outgoing,ICollection<string> incoming) {
        Files.NoLinks(aside); Files.NoLinks(source);
        var leaving = new HashSet<string>(outgoing,Files.Names);
        var coming = new HashSet<string>(incoming,Files.Names);
        foreach (string f in Order(outgoing,incoming)) {
            string at = Path.Combine(install,f), old = Path.Combine(aside,f), fresh = Path.Combine(source,f);
            bool comes = coming.Contains(f), there = File.Exists(at), left = leaving.Contains(f), saved = left && File.Exists(old);
            if (comes && !Waits(f,fresh,at)) {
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
            bool swapped = there && coming.Contains(f) && !Waits(f,fresh,at) && (saved || !left);
            if (swapped && saved) Trade(f,at,fresh,old);
            else if (swapped) Shift(f,at,fresh);
            else if (saved && !there) Shift(f,old,at);
        }
    }
}
}
