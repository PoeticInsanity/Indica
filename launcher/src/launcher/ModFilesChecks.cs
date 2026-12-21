// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class ModFilesChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("mods: " + what); }
    internal static byte[] Library(ushort machine,ushort magic,ushort traits,params string[] exports) {
        const int head = 0x80, optional = 240, raw = 0x200, address = 0x1000, length = 0x400;
        var image = new byte[raw + length];
        using (var w = new BinaryWriter(new MemoryStream(image))) {
            Action<int> at = position => w.BaseStream.Position = position;
            w.Write((ushort)0x5A4D); at(0x3C); w.Write(head);
            at(head); w.Write(0x4550); w.Write(machine); w.Write((ushort)1);
            at(head + 20); w.Write((ushort)optional); w.Write(traits); w.Write(magic);
            at(head + 132); w.Write(16); w.Write(exports.Length == 0 ? 0 : address);
            at(head + 24 + optional + 8); foreach (int value in new[]{length,address,length,raw}) w.Write(value);
            at(raw + 24); w.Write(exports.Length); at(raw + 32); w.Write(address + 40);
            int name = 40 + exports.Length * 4;
            for (int i = 0; i < exports.Length; i++) {
                at(raw + 40 + i * 4); w.Write(address + name);
                at(raw + name); w.Write(Encoding.ASCII.GetBytes(exports[i] + "\0"));
                name += exports[i].Length + 1;
            }
        }
        return image;
    }
    internal static byte[] Mod { get { return Library(0x8664,0x20B,0x2022,"DllMain","Tick"); } }
    internal static byte[] Hook { get { return Library(0x8664,0x20B,0x2022,"coroq_on_title_mapped","version"); } }

    internal static void Run(string root) {
        string folder = Directory.CreateDirectory(Path.Combine(root,"kinds")).FullName;
        Func<byte[],DllKind> kind = image => {
            string file = Path.Combine(folder,"sample.dll");
            File.WriteAllBytes(file,image);
            return Mods.KindOf(file);
        };
        Need(kind(Mod) == DllKind.Mod && kind(Library(0x8664,0x20B,0x2022)) == DllKind.Mod,"a DLL without the hook's entry is a mod");
        Need(kind(Hook) == DllKind.Hook && kind(Library(0x8664,0x20B,0x2022,"alpha","loader_on_title_mapped")) == DllKind.Hook,"a DLL with the hook's entry is a script hook");
        Need(kind(Library(0x8664,0x20B,0x2022,"coroq_on_title_mapped_old")) == DllKind.Mod,"the entry's name at its end only");
        Need(kind(Library(0x14C,0x10B,0x2102)) == DllKind.Narrow && kind(Library(0xAA64,0x20B,0x2022)) == DllKind.Narrow,"32 bits or another processor");
        Need(kind(Library(0x8664,0x20B,0x0022)) == DllKind.Wrong && kind(new byte[0]) == DllKind.Wrong && kind(Encoding.ASCII.GetBytes("MZ and no more")) == DllKind.Wrong
            && kind(Hook.Take(0x100).ToArray()) == DllKind.Wrong && kind(Encoding.ASCII.GetBytes(new string('x',4096))) == DllKind.Wrong,"a program, an empty, a cut or a foreign file");
        for (int cut = 0; cut < 0x600; cut += 7) kind(Hook.Take(cut).ToArray());
        var on = Enumerable.Range(0,Mods.HookLimit).Select(i => @"C:\hooks\" + i + ".dll").ToList();
        var off = new List<string>();
        Mods.ToggleHook(on,off,@"c:\HOOKS\3.dll",false);
        Need(on.Count == Mods.HookLimit - 1 && off.SequenceEqual(new[]{@"c:\HOOKS\3.dll"}),"turned off: out of those that load");
        Mods.ToggleHook(on,off,@"C:\hooks\new.dll",true);
        string refused = null;
        try { Mods.ToggleHook(on,off,@"c:\HOOKS\3.dll",true); } catch (Problem p) { refused = p.Message; }
        Need(refused == "scriptHooksFull" && off.Count == 1 && on.Count == Mods.HookLimit,"no more than the engine takes");
        Mods.ToggleHook(on,off,@"C:\hooks\new.dll",false); Mods.ToggleHook(on,off,@"C:\hooks\3.dll",true);
        Need(on.Last() == @"C:\hooks\3.dll" && off.SequenceEqual(new[]{@"C:\hooks\new.dll"}),"turned on: last");
        Mods.ToggleHook(on,off,@"C:\hooks\3.dll",true);
        Need(on.Count(p => p == @"C:\hooks\3.dll") == 1,"once");
        var saved = new Preferences { scriptHooks = new List<string> { @"C:\a.dll", @"c:\A.dll", "relative.dll", null }, scriptHooksOff = new List<string> { @"C:\A.DLL", @"C:\b.dll", "x.txt" } };
        saved.Validate(root);
        Need(saved.scriptHooks.SequenceEqual(new[]{@"C:\a.dll"}) && saved.scriptHooksOff.SequenceEqual(new[]{@"C:\b.dll"}),"a hook is on or off, never both");
        var game = new GameEntry { ownMods = true, scriptHooks = new List<string> { @"C:\own.dll" }, scriptHooksOff = new List<string> { @"C:\rest.dll" } };
        Need(saved.For(game).scriptHooks.SequenceEqual(new[]{@"C:\own.dll"}) && saved.For(new GameEntry()).scriptHooks.SequenceEqual(new[]{@"C:\a.dll"}),"those that are off never load");
    }
}
}
