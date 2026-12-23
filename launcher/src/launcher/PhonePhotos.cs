// SPDX-License-Identifier: GPL-3.0-only
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal static class PhonePhotos {
    const int MaxBytes = 4 * 1024 * 1024;
    const int MaxPixels = 4096 * 4096;
    const int MaxEntries = 4096;
    static readonly string[] Prefixes = { "GA411_", "GA412_", "GA811_", "GA812_" };

    internal sealed class Photo {
        internal string Folder, Name;
        internal DateTime Time;
        internal long Size;
    }

    internal static bool IsSlot(string name) {
        if (name == null || name.Length < 7 || name.Length > 16) return false;
        if (!Prefixes.Contains(name.Substring(0,6),StringComparer.Ordinal)) return false;
        return name.Substring(6).All(c => c >= '0' && c <= '9');
    }

    static void CheckFolder(string folder) {
        if (!Mods.FullPath(folder)) throw new InvalidDataException();
        for (var dir = new DirectoryInfo(folder); dir != null; dir = dir.Parent)
            if ((File.GetAttributes(dir.FullName) & FileAttributes.ReparsePoint) != 0) throw new InvalidDataException();
    }

    static bool Title(string name) { return name != null && name.Length == 8 && name.All(Uri.IsHexDigit); }

    internal static List<Photo> List(string data) {
        var photos = new List<Photo>();
        if (String.IsNullOrEmpty(data) || !Directory.Exists(data)) return photos;
        foreach (string title in Directory.GetDirectories(data).Where(d => Title(Path.GetFileName(d)))) {
            string folder = Path.Combine(title,"storage");
            if (!Directory.Exists(folder)) continue;
            try { photos.AddRange(ListFolder(folder)); }
            catch (Exception e) { if (!(e is InvalidDataException || e is IOException || e is UnauthorizedAccessException)) throw; }
        }
        return photos.OrderByDescending(p => p.Time).ThenBy(p => p.Name,StringComparer.Ordinal).ToList();
    }
    internal static List<Photo> ListFolder(string folder) {
        CheckFolder(folder);
        var files = new List<Photo>();
        int count = 0;
        foreach (var file in new DirectoryInfo(folder).EnumerateFiles("GA*")) {
            if (++count > MaxEntries) throw new InvalidDataException();
            if (IsSlot(file.Name) && (file.Attributes & FileAttributes.ReparsePoint) == 0)
                files.Add(new Photo { Folder = folder, Name = file.Name, Time = file.LastWriteTimeUtc, Size = file.Length });
        }
        return files;
    }

    static int Find(byte[] bytes,byte[] pattern,int from,int to) {
        for (int i = from; i <= to - pattern.Length; i++) {
            int k = 0;
            while (k < pattern.Length && bytes[i + k] == pattern[k]) k++;
            if (k == pattern.Length) return i;
        }
        return -1;
    }
    static int FindLast(byte[] bytes,byte[] pattern) {
        for (int i = bytes.Length - pattern.Length; i >= 0; i--) {
            int k = 0;
            while (k < pattern.Length && bytes[i + k] == pattern[k]) k++;
            if (k == pattern.Length) return i;
        }
        return -1;
    }

    internal static BitmapSource Read(Photo photo,int width) {
        if (photo == null || !IsSlot(photo.Name)) throw new InvalidDataException();
        CheckFolder(photo.Folder);
        string path = Path.Combine(photo.Folder,photo.Name);
        if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) throw new InvalidDataException();
        byte[] bytes;
        using (var file = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read)) {
            if (file.Length < 4 || file.Length > MaxBytes) throw new InvalidDataException();
            bytes = new byte[(int)file.Length];
            for (int at = 0; at < bytes.Length;) {
                int n = file.Read(bytes,at,bytes.Length - at);
                if (n == 0) throw new InvalidDataException();
                at += n;
            }
        }
        var start = new byte[]{ 0xff, 0xd8, 0xff };
        var end = new byte[]{ 0xff, 0xd9 };
        int last = FindLast(bytes,end);
        int offset = 0;
        for (int attempt = 0; attempt < 8 && offset < last; attempt++) {
            int index = Find(bytes,start,offset,last);
            if (index < 0) break;
            offset = index + 2;
            try {
                using (var input = new MemoryStream(bytes,index,last + 2 - index,false)) {
                    var decoder = new JpegBitmapDecoder(input,BitmapCreateOptions.IgnoreColorProfile,BitmapCacheOption.OnLoad);
                    BitmapSource frame = decoder.Frames[0];
                    if (frame.PixelWidth <= 0 || frame.PixelWidth > 8192 || frame.PixelHeight <= 0 || frame.PixelHeight > 8192 ||
                        (long)frame.PixelWidth * frame.PixelHeight > MaxPixels) continue;
                    if (width > 0 && frame.PixelWidth > width) {
                        double scale = (double)width / frame.PixelWidth;
                        frame = new TransformedBitmap(frame,new ScaleTransform(scale,scale));
                    }
                    var pixels = new WriteableBitmap(frame);
                    pixels.Freeze();
                    return pixels;
                }
            } catch (Exception e) {
                if (!(e is FileFormatException || e is NotSupportedException || e is ArgumentException || e is InvalidOperationException
                    || e is System.Runtime.InteropServices.COMException || e is OverflowException)) throw;
            }
        }
        throw new InvalidDataException();
    }

    internal static void ExportPng(BitmapSource picture,string destination) {
        if (!String.Equals(Path.GetExtension(destination),".png",StringComparison.OrdinalIgnoreCase)) throw new InvalidDataException();
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(picture));
        using (var encoded = new MemoryStream()) {
            encoder.Save(encoded);
            using (var output = new FileStream(destination,FileMode.CreateNew,FileAccess.Write,FileShare.None)) encoded.WriteTo(output);
        }
    }

    internal static void Export(BitmapSource picture,string destination) {
        string made = Files.Unique(Path.GetDirectoryName(destination)) + ".png";
        try { ExportPng(picture,made); Files.Publish(made,destination); }
        finally { File.Delete(made); }
    }

    internal static void ExportAll(string data,string folder) {
        int unread = 0;
        foreach (var photo in List(data)) {
            BitmapSource picture;
            try { picture = Read(photo,0); }
            catch (InvalidDataException) { unread++; continue; }
            string name = ExportName(photo,0);
            for (int n = 1; File.Exists(Path.Combine(folder,name)); n++) name = ExportName(photo,n);
            Export(picture,Path.Combine(folder,name));
        }
        if (unread > 0) throw new Problem("photosUnread",unread);
    }

    internal static string ExportName(Photo photo,int index) {
        return "photo-" + photo.Time.ToLocalTime().ToString("yyyyMMdd-HHmmss",System.Globalization.CultureInfo.InvariantCulture)
            + (index > 0 ? "-" + index.ToString(System.Globalization.CultureInfo.InvariantCulture) : "") + ".png";
    }
}
}
