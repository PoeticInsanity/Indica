// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace Coroq {
internal static class FolderPath {
    internal const string Switch = "COROQ_FOLDER_REFUSAL_FIX";
    internal static bool Enabled { get { return Product.Enabled(Switch); } }

    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern uint QueryDosDeviceW(string drive,StringBuilder target,int size);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)]
    static extern uint GetDriveTypeW(string root);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern SafeFileHandle CreateFileW(string path,uint access,uint share,IntPtr security,uint disposition,uint flags,IntPtr template);
    [StructLayout(LayoutKind.Sequential)]
    struct AttributeTag { internal uint Attributes, Tag; }
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool GetFileInformationByHandleEx(SafeFileHandle h,int info,out AttributeTag tag,uint bytes);
    [StructLayout(LayoutKind.Sequential)]
    struct Basic { internal long Created, Read, Written, Changed; internal uint Attributes; }
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool GetFileInformationByHandleEx(SafeFileHandle h,int info,out Basic basic,uint bytes);
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool DeviceIoControl(SafeFileHandle h,uint code,IntPtr input,uint inputSize,byte[] output,uint outputSize,out uint returned,IntPtr overlapped);

    internal static bool Expected(Exception e) {
        return Diagnostics.Unavailable(e) || e is ArgumentException || e is NotSupportedException || e is InvalidDataException;
    }
    static Problem Refused(string reason) { return new Problem("unsafePath") { FolderReason = reason }; }

    static string Plain(string path) {
        if (String.IsNullOrWhiteSpace(path)) throw Refused("folderSyntax");
        if (path.StartsWith(@"\\") || path.StartsWith("//")) throw Refused("folderLocal");
        if (path.Length >= 260) throw Refused("folderLength");
        if (path.Split('\\','/').Any(p => p.EndsWith(" ",StringComparison.Ordinal) || p.EndsWith(".",StringComparison.Ordinal)))
            throw Refused("folderEnding");
        if (!Confined.Plain(path) || !((path[0] >= 'A' && path[0] <= 'Z') || (path[0] >= 'a' && path[0] <= 'z')))
            throw Refused("folderSyntax");
        string whole = Confined.Whole(path);
        foreach (string part in whole.Substring(3).Split('\\')) {
            if (part.Length == 0) continue;
            try { Files.ValidPart(part); }
            catch (Problem) { throw Refused("folderReserved"); }
        }
        return whole;
    }

    internal const string Away = "folderDriveAway";
    static string Device(string drive) {
        var target = new StringBuilder(32768);
        if (QueryDosDeviceW(drive,target,target.Capacity) == 0) throw Refused(Away);
        return target.ToString();
    }
    internal static string Local(string path,Func<string,string> query,Func<string,uint> driveType) {
        for (int n = 0; n < 26; n++) {
            string device = query(path.Substring(0,2));
            if (device.StartsWith(@"\??\",StringComparison.Ordinal)) {
                path = Plain(device.Substring(4).TrimEnd('\\') + path.Substring(2));
                continue;
            }
            uint type = driveType(path.Substring(0,3));
            if (type != 2 && type != 3 && type != 6) throw Refused("folderLocal");
            return path;
        }
        throw Refused("folderLocal");
    }

    internal static bool CloudItem(uint attributes,uint tag) { return (attributes & 0x400) != 0 && (tag & 0xffff0fff) == 0x9000001a; }
    internal static bool CloudDirectory(uint attributes,uint tag) { return (attributes & 0x10) != 0 && CloudItem(attributes,tag); }
    static SafeFileHandle Inspect(string path) {
        const uint attributes = 0x80, shareAll = 7, existing = 3, directory = 0x02000000, reparse = 0x00200000;
        return CreateFileW(path,attributes,shareAll,IntPtr.Zero,existing,directory | reparse,IntPtr.Zero);
    }
    internal static bool NoTags;
    static bool Tagged(SafeFileHandle h,out AttributeTag info) {
        if (!NoTags && GetFileInformationByHandleEx(h,9,out info,8)) return true;
        info = new AttributeTag();
        Basic basic;
        if (!GetFileInformationByHandleEx(h,0,out basic,(uint)Marshal.SizeOf(typeof(Basic)))) return false;
        info.Attributes = basic.Attributes;
        return (basic.Attributes & 0x400) == 0;
    }
    internal static Func<string,bool> CloudProbe;
    static bool Cloud(string path) {
        if (CloudProbe != null) return CloudProbe(path);
        using (var h = Inspect(path)) {
            AttributeTag info;
            return !h.IsInvalid && Tagged(h,out info) && ((info.Attributes & 0x400) == 0 || CloudItem(info.Attributes,info.Tag));
        }
    }
    internal static string Install = Product.Base;
    static bool Settled(string path) {
        foreach (string own in new[]{ Install, Product.Local, Product.Roaming, Path.GetTempPath() })
            if (!String.IsNullOrEmpty(own) && Files.Within(own.TrimEnd('\\'),path)) return true;
        return false;
    }
    internal static bool Linked(string path,FileAttributes attributes) {
        return (attributes & FileAttributes.ReparsePoint) != 0 && !(Enabled && (Cloud(path) || Settled(path)));
    }

    internal static bool WineMount(uint attributes,uint tag,int stored) {
        const uint mountPoint = 0xa0000003;
        const int notReparsePoint = 4390;
        return (attributes & 0x410) == 0x410 && tag == mountPoint && stored == notReparsePoint;
    }
    internal static bool WineMount(string path) {
        const uint getReparsePoint = 0x900a8;
        using (var h = Inspect(path)) {
            AttributeTag info;
            if (h.IsInvalid || !Tagged(h,out info)) return false;
            var data = new byte[16384];
            uint size;
            if (DeviceIoControl(h,getReparsePoint,IntPtr.Zero,0,data,(uint)data.Length,out size,IntPtr.Zero)) return false;
            return WineMount(info.Attributes,info.Tag,Marshal.GetLastWin32Error());
        }
    }
    internal static void WineLinks(string path,Func<string,FileAttributes> attributes,Func<string,bool> mount) {
        for (var p = new DirectoryInfo(path); p != null; p = p.Parent) {
            FileAttributes flags;
            try { flags = attributes(p.FullName); }
            catch (FileNotFoundException) { continue; }
            catch (DirectoryNotFoundException) { continue; }
            if ((flags & FileAttributes.ReparsePoint) != 0 && !mount(p.FullName)) throw new Problem("unsafePath");
        }
    }

    static readonly Environment.SpecialFolder[] Personal = {
        Environment.SpecialFolder.UserProfile, Environment.SpecialFolder.ApplicationData, Environment.SpecialFolder.LocalApplicationData,
        Environment.SpecialFolder.DesktopDirectory, Environment.SpecialFolder.MyDocuments
    };
    static bool ProfileAncestor(string path,string requested,string profile) {
        if (profile != null && Files.Within(profile,path) && Files.Within(requested,profile)) return true;
        return Personal.Select(key => Environment.GetFolderPath(key,Environment.SpecialFolderOption.DoNotVerify)).Concat(new[]{ Product.Local, Product.Roaming })
            .Any(folder => Files.Within(folder,path) && Files.Within(requested,folder));
    }

    internal static string Resolve(string raw,string profile = null) {
        return Walk(Local(Plain(raw),Device,GetDriveTypeW),profile,true);
    }
    internal static string ProfileTarget(string target,Func<string,string> query,Func<string,uint> driveType) {
        if (target == null || target.StartsWith(@"\\",StringComparison.Ordinal)) throw Refused("folderVolume");
        return Walk(Local(Plain(target),query,driveType),null,false);
    }
    static string Walk(string path,string profile,bool allowProfile) {
        string current = path.Substring(0,3), asked = current;
        foreach (string part in path.Substring(3).Split('\\')) {
            if (part.Length == 0) continue;
            string child = Path.Combine(current,part);
            asked = Path.Combine(asked,part);
            using (var h = Inspect(child)) {
                if (h.IsInvalid) {
                    int error = Marshal.GetLastWin32Error();
                    if (error == 21) throw Refused(Away);
                    if (error != 2 && error != 3) throw Refused("folderAccess");
                    current = child;
                    continue;
                }
                AttributeTag info;
                if (!Tagged(h,out info)) throw Refused("folderAccess");
                if ((info.Attributes & 0x10) == 0) throw Refused("folderFile");
                if ((info.Attributes & 0x400) != 0 && !CloudDirectory(info.Attributes,info.Tag)) {
                    string target = Confined.FinalFolder(child);
                    if (!Files.Names.Equals(target,child)) {
                        if (!allowProfile || (info.Tag != 0xa0000003 && info.Tag != 0xa000000c) || !ProfileAncestor(asked,path,profile))
                            throw Refused("folderLink");
                        target = ProfileTarget(target,Device,GetDriveTypeW);
                    }
                    current = target;
                    continue;
                }
                string final = Confined.Final(h);
                if (final == null || !Files.Names.Equals(Path.GetDirectoryName(final),current))
                    throw Refused("folderLink");
                current = Plain(final);
            }
        }
        if (!Files.Names.Equals(Path.GetFullPath(current),current)) throw Refused("folderSyntax");
        return current;
    }

    static bool Protected(string path,string folder,bool parent) {
        if (String.IsNullOrEmpty(folder)) return false;
        if (parent ? Files.Within(folder,path) : Files.Within(path,folder)) return true;
        if (!Confined.Plain(folder)) return false;
        string final = Confined.FinalFolder(folder);
        return final != null && (parent ? Files.Within(final,path) : Files.Within(path,final));
    }
    internal static string Root(string raw,string profile = null) {
        string path = Resolve(raw,profile);
        if (path.Length <= 3 || raw.TrimEnd('\\','/').Length <= 2) throw Refused("folderRoot");
        foreach (var key in new[]{Environment.SpecialFolder.Windows,Environment.SpecialFolder.ProgramFiles,Environment.SpecialFolder.ProgramFilesX86})
            if (Protected(path,Environment.GetFolderPath(key),false)) throw Refused("storageProgram");
        foreach (var key in Personal)
            if (Protected(path,Environment.GetFolderPath(key,Environment.SpecialFolderOption.DoNotVerify),true))
                throw Refused("folderRoot");
        return path;
    }
    internal static void Separate(string path,string other) {
        Files.Separate(path,other);
        string final = Confined.FinalFolder(other);
        if (final != null) Files.Separate(path,final);
    }
}
}
