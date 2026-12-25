// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal static class GameShortcut {
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class ShellLinkObject {}
    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
    interface IShellLinkW {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder file,int size,IntPtr data,int flags);
        void GetIDList(out IntPtr list);
        void SetIDList(IntPtr list);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder name,int size);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string name);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder dir,int size);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string dir);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder args,int size);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string args);
        void GetHotkey(out short key);
        void SetHotkey(short key);
        void GetShowCmd(out int show);
        void SetShowCmd(int show);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path,int size,out int index);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path,int index);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path,int reserved);
        void Resolve(IntPtr window,int flags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string file);
    }
    const int ShowNormal = 1, ReadOnly = 0, NoResolve = 0x0004;
    internal const string Desktop = "desktop", Start = "start";
    internal const long LinkLimit = 1L << 20;

    internal static Func<string,string> FolderProbe;
    internal static string Folder(string where) {
        if (FolderProbe != null) return FolderProbe(where);
        return Environment.GetFolderPath(where == Desktop ? Environment.SpecialFolder.DesktopDirectory : Environment.SpecialFolder.Programs,Environment.SpecialFolderOption.DoNotVerify);
    }
    internal static string FileName(string title) {
        var name = new StringBuilder();
        foreach (char c in title ?? "") if (c >= ' ' && Array.IndexOf(Path.GetInvalidFileNameChars(),c) < 0) name.Append(c);
        string clean = name.ToString().Trim().TrimEnd('.');
        if (clean.Length > 80) clean = clean.Substring(0,80).TrimEnd();
        return (clean.Length == 0 ? "Indica" : clean) + ".lnk";
    }
    internal static string PathFor(string where,string title) {
        string folder = Folder(where);
        return String.IsNullOrEmpty(folder) ? null : Path.Combine(folder,FileName(title));
    }
    internal static bool Matches(string target,string arguments,string program,string game,bool beside = false) {
        return target != null && arguments != null && (String.Equals(Path.GetFullPath(target),Path.GetFullPath(program),StringComparison.OrdinalIgnoreCase)
            || (beside && ProductNames.Beside(Path.GetFullPath(target),Path.GetFullPath(program)))) && arguments.Trim() == Steam.Options(game);
    }
    internal static string[] Read(string link) {
        var info = new FileInfo(link);
        if (!info.Exists || info.Length == 0 || info.Length > LinkLimit || (info.Attributes & FileAttributes.ReparsePoint) != 0) return null;
        object shell = new ShellLinkObject();
        try {
            ((IPersistFile)shell).Load(link,ReadOnly);
            var target = new StringBuilder(32768); var args = new StringBuilder(32768);
            ((IShellLinkW)shell).GetPath(target,target.Capacity,IntPtr.Zero,NoResolve);
            ((IShellLinkW)shell).GetArguments(args,args.Capacity);
            return new[]{ target.ToString(), args.ToString() };
        } catch (Exception e) {
            if (e is COMException || e is UnauthorizedAccessException || e is IOException || e is ArgumentException) return null;
            throw;
        } finally { Marshal.ReleaseComObject(shell); }
    }
    internal static string IconOf(string link) {
        if (String.IsNullOrEmpty(link) || !File.Exists(link)) return null;
        object shell = new ShellLinkObject();
        try {
            ((IPersistFile)shell).Load(link,ReadOnly);
            var path = new StringBuilder(32768); int index;
            ((IShellLinkW)shell).GetIconLocation(path,path.Capacity,out index);
            return path.ToString();
        } catch (Exception e) {
            if (e is COMException || e is UnauthorizedAccessException || e is IOException || e is ArgumentException) return null;
            throw;
        } finally { Marshal.ReleaseComObject(shell); }
    }
    internal static bool Ours(string link,string program,string game,bool beside = false) {
        if (link == null) return false;
        var read = Read(link);
        try { return read != null && Matches(read[0],read[1],program,game,beside); }
        catch (Exception e) { if (e is ArgumentException || e is NotSupportedException || e is PathTooLongException) return false; throw; }
    }
    internal static bool Exists(string where,string title,string program,string game) {
        return Ours(PathFor(where,title),program,game);
    }
    internal static bool Write(string where,string title,string program,string game,string icon) {
        return WriteAt(PathFor(where,title),title,program,game,icon);
    }
    internal static bool WriteAt(string link,string title,string program,string game,string icon) {
        if (link == null) return false;
        if (File.Exists(link) && !Ours(link,program,game,true)) return false;
        Directory.CreateDirectory(Path.GetDirectoryName(link));
        object shell = new ShellLinkObject();
        try {
            var s = (IShellLinkW)shell;
            s.SetPath(program);
            s.SetArguments(Steam.Options(game));
            s.SetWorkingDirectory(Path.GetDirectoryName(program));
            s.SetDescription(title);
            s.SetShowCmd(ShowNormal);
            s.SetIconLocation(icon != null && File.Exists(icon) ? icon : program,0);
            string temp = link + ".indica-new";
            ((IPersistFile)shell).Save(temp,true);
            Files.Publish(temp,link);
            return true;
        } finally { Marshal.ReleaseComObject(shell); }
    }
    internal static bool Remove(string where,string title,string program,string game) {
        return RemoveAt(PathFor(where,title),program,game);
    }
    internal static bool RemoveAt(string link,string program,string game) {
        if (!Ours(link,program,game,true)) return false;
        File.Delete(link);
        return true;
    }

    internal static string Key(string game) {
        ulong hash = 0xcbf29ce484222325UL;
        foreach (byte b in Encoding.UTF8.GetBytes((game ?? "").ToLowerInvariant())) { hash ^= b; hash = unchecked(hash * 0x100000001b3UL); }
        return hash.ToString("x16",System.Globalization.CultureInfo.InvariantCulture);
    }
    internal static readonly int[] IconSizes = { 256, 48, 32, 16 };
    internal static string Icon(GamePackage package,string folder,string key) {
        string logo = package == null ? null : package.Square ?? package.Store ?? package.Splash;
        if (logo == null || !File.Exists(logo)) return EmbeddedIcon(folder,key);
        BitmapImage image;
        try {
            image = new BitmapImage();
            image.BeginInit(); image.CacheOption = BitmapCacheOption.OnLoad; image.UriSource = new Uri(logo); image.EndInit();
        } catch (Exception e) {
            if (e is IOException || e is NotSupportedException || e is UnauthorizedAccessException || e is ArgumentException || e is UriFormatException) return EmbeddedIcon(folder,key);
            throw;
        }
        if (image.PixelWidth <= 0 || image.PixelHeight <= 0) return EmbeddedIcon(folder,key);
        var frames = new List<byte[]>();
        foreach (int size in IconSizes) {
            double scale = Math.Min((double)size / image.PixelWidth,(double)size / image.PixelHeight);
            double w = image.PixelWidth * scale, h = image.PixelHeight * scale;
            var visual = new DrawingVisual();
            using (var dc = visual.RenderOpen()) {
                RenderOptions.SetBitmapScalingMode(visual,BitmapScalingMode.HighQuality);
                dc.DrawImage(image,new Rect((size - w) / 2,(size - h) / 2,w,h));
            }
            var target = new RenderTargetBitmap(size,size,96,96,PixelFormats.Pbgra32);
            target.Render(visual);
            var encoder = new PngBitmapEncoder();
            encoder.Frames.Add(BitmapFrame.Create(target));
            using (var png = new MemoryStream()) { encoder.Save(png); frames.Add(png.ToArray()); }
        }
        return PublishIcon(folder,key,IcoBytes(frames,IconSizes));
    }
    internal static string EmbeddedIcon(string folder,string key) {
        using (var stream = typeof(GameShortcut).Assembly.GetManifestResourceStream("game.ico")) {
            if (stream == null) return null;
            using (var memory = new MemoryStream()) {
                stream.CopyTo(memory);
                return PublishIcon(folder,key,memory.ToArray());
            }
        }
    }
    static string PublishIcon(string folder,string key,byte[] bytes) {
        Directory.CreateDirectory(folder);
        string path = Path.Combine(folder,key + ".ico");
        string temp = Files.Unique(folder);
        try { File.WriteAllBytes(temp,bytes); Files.Publish(temp,path); }
        finally { if (File.Exists(temp)) File.Delete(temp); }
        return path;
    }
    internal static byte[] IcoBytes(List<byte[]> frames,int[] sizes) {
        using (var output = new MemoryStream())
        using (var w = new BinaryWriter(output)) {
            w.Write((short)0); w.Write((short)1); w.Write((short)frames.Count);
            int offset = 6 + 16 * frames.Count;
            for (int i = 0; i < frames.Count; i++) {
                w.Write((byte)(sizes[i] >= 256 ? 0 : sizes[i])); w.Write((byte)(sizes[i] >= 256 ? 0 : sizes[i]));
                w.Write((byte)0); w.Write((byte)0); w.Write((short)1); w.Write((short)32);
                w.Write(frames[i].Length); w.Write(offset);
                offset += frames[i].Length;
            }
            foreach (var frame in frames) w.Write(frame);
            w.Flush();
            return output.ToArray();
        }
    }
}
}
