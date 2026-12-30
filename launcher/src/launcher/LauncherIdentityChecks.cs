// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Drawing = System.Drawing;

namespace Coroq {
internal sealed partial class Shell {
    const string IdentityLeafSha = "5453b9ae13f2547812222eff4ef96b8ce82eb43a152636469d4792e4d7c2f59a";
    const string IdentityGameSha = "b31c16c70b6aeced57087992574c497f56ad61005dfc3b0ea14479ba6f6af63a";

    static string IdentityHex(byte[] data) {
        using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }
    static byte[] IdentityResource(string name) {
        using (var stream = typeof(Shell).Assembly.GetManifestResourceStream(name)) {
            if (stream == null) return null;
            using (var memory = new MemoryStream()) { stream.CopyTo(memory); return memory.ToArray(); }
        }
    }
    static string IdentityTree() {
        foreach (string start in new[]{ AppDomain.CurrentDomain.BaseDirectory, Environment.CurrentDirectory })
            for (var dir = new DirectoryInfo(start); dir != null; dir = dir.Parent)
                if (File.Exists(Path.Combine(dir.FullName,"launcher","src","launcher","BrandingGuardChecks.cs"))) return dir.FullName.TrimEnd('\\');
        return null;
    }
    static string IdentitySource(string tree,string relative) { return File.ReadAllText(Path.Combine(tree,relative.Replace('/','\\'))); }
    static void IdentityHas(Action<bool,string> need,string label,string text,string part) {
        need(text.IndexOf(part,StringComparison.Ordinal) >= 0,label + " carries " + part);
    }
    static byte[] IdentityIconPixels(Drawing.Icon icon) {
        using (icon)
        using (var source = icon.ToBitmap())
        using (var normalized = new Drawing.Bitmap(32,32,Drawing.Imaging.PixelFormat.Format32bppArgb)) {
            using (var canvas = Drawing.Graphics.FromImage(normalized)) {
                canvas.Clear(Drawing.Color.Transparent);
                canvas.InterpolationMode = Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
                canvas.DrawImage(source,new Drawing.Rectangle(0,0,32,32));
            }
            var rect = new Drawing.Rectangle(0,0,32,32);
            var data = normalized.LockBits(rect,Drawing.Imaging.ImageLockMode.ReadOnly,Drawing.Imaging.PixelFormat.Format32bppArgb);
            try {
                var pixels = new byte[data.Stride * data.Height];
                Marshal.Copy(data.Scan0,pixels,0,pixels.Length);
                return pixels;
            } finally { normalized.UnlockBits(data); }
        }
    }
    static byte[] IdentityIconPixels(byte[] ico) {
        using (var stream = new MemoryStream(ico))
        using (var icon = new Drawing.Icon(stream,32,32)) return IdentityIconPixels(icon);
    }
    static byte[] IdentityExePixels(string path) {
        using (var icon = Drawing.Icon.ExtractAssociatedIcon(path)) return IdentityIconPixels(icon);
    }
    static byte[] IdentityWpfPixels(BitmapSource source) {
        BitmapSource flat = source.Format == PixelFormats.Bgra32 ? source : new FormatConvertedBitmap(source,PixelFormats.Bgra32,null,0);
        int stride = flat.PixelWidth * 4;
        var pixels = new byte[stride * flat.PixelHeight];
        flat.CopyPixels(pixels,stride,0);
        var result = new byte[8 + pixels.Length];
        Buffer.BlockCopy(BitConverter.GetBytes(flat.PixelWidth),0,result,0,4);
        Buffer.BlockCopy(BitConverter.GetBytes(flat.PixelHeight),0,result,4,4);
        Buffer.BlockCopy(pixels,0,result,8,pixels.Length);
        return result;
    }
    static byte[] IdentityWpfPixels(byte[] ico) {
        using (var stream = new MemoryStream(ico)) {
            var frame = BitmapFrame.Create(stream,BitmapCreateOptions.None,BitmapCacheOption.OnLoad);
            return IdentityWpfPixels(frame);
        }
    }

    internal static void LauncherIdentityChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("launcherIdentity: " + what); };
        UiContext();
        Motion.Still = true;

        // The executable, its embedded leaf and game resources, and the folder icon.
        byte[] leaf = IdentityResource("indica.ico"), game = IdentityResource("game.ico");
        need(leaf != null && leaf.Length == 94992 && IdentityHex(leaf) == IdentityLeafSha,"coroq-desktop.exe embeds the 94,992-byte Indica leaf icon resource (indica.ico)");
        need(game != null && game.Length == 76630 && IdentityHex(game) == IdentityGameSha,"the managed game.ico shortcut resource stays the 76,630-byte GTA VI icon");
        need(!leaf.SequenceEqual(game),"the launcher leaf and the game shortcut icon are different images");
        string exe = typeof(Shell).Assembly.Location;
        byte[] leafPixels = IdentityIconPixels(leaf), gamePixels = IdentityIconPixels(game), exePixels = IdentityExePixels(exe);
        need(exePixels.SequenceEqual(leafPixels) && !exePixels.SequenceEqual(gamePixels),"coroq-desktop.exe's Win32 icon is the Indica leaf, not GTA VI");
        string nvprofile = Path.Combine(Product.Base,"coroq-nvprofile.exe");
        if (File.Exists(nvprofile)) need(IdentityExePixels(nvprofile).SequenceEqual(leafPixels),"coroq-nvprofile.exe's Win32 icon is the Indica leaf, not GTA VI");

        // The real launcher window keeps title "Indica" and the leaf icon resource.
        string identityHome = Directory.CreateDirectory(Path.Combine(root,"launcher-identity-home")).FullName;
        var identityPrefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"launcher-identity-data"), cache = Path.Combine(root,"launcher-identity-cache") };
        var window = new Shell(identityHome,identityPrefs,false) { hardware = Hardware.Sample() };
        try {
            need(window.Title == "Indica","launcher window title is Indica, not GTA VI: " + window.Title);
            var icon = window.Icon as BitmapSource;
            need(icon != null,"launcher window sets its own icon");
            byte[] shown = IdentityWpfPixels(icon);
            need(shown.SequenceEqual(IdentityWpfPixels(leaf)) && !shown.SequenceEqual(IdentityWpfPixels(game)),"launcher window icon is the Indica leaf, not GTA VI");
        } finally { window.Close(); }

        // Explicit launcher AUMID: real non-demo runs set it; demo and self-test helpers do not.
        need(LauncherIdentity.AppId == "PoeticInsanity.Indica.Launcher","launcher AUMID is PoeticInsanity.Indica.Launcher");
        need(!LauncherIdentity.AppId.StartsWith("Microsoft.AutoGenerated.",StringComparison.Ordinal) && !LauncherIdentity.AppId.Any(Char.IsWhiteSpace),"launcher AUMID is explicit, not an auto-generated or malformed id");
        var tried = new List<string>();
        var previousSetter = LauncherIdentity.Setter;
        try {
            LauncherIdentity.Setter = id => { tried.Add(id); return 0; };
            foreach (string[] real in new[]{ new string[0], new[]{"--minimized"}, new[]{"--tray"}, new[]{"--cli","list"}, new[]{"--play",@"C:\Games\Grand Theft Auto VI\GTAVI.exe"},
                new[]{"--reopen","library","1234","0"}, new[]{"--after-agent","library","1234"}, new[]{"--apply-update","x","1","y"} }) {
                tried.Clear();
                need(LauncherIdentity.IsRealRun(real),"real run: " + String.Join(" ",real));
                LauncherIdentity.Start(real);
                need(tried.Count == 1 && tried[0] == LauncherIdentity.AppId,"real run sets the explicit launcher AUMID: " + String.Join(" ",real));
            }
            foreach (string[] skipped in new[]{ new[]{"--ui-demo"}, new[]{"--ui-demo","--capture","shots"}, new[]{"--self-test","launcherIdentity"}, new[]{"--stand-in-engine","skip"}, new[]{"--rebar-probe"}, new[]{"--preload-demo"} }) {
                tried.Clear();
                need(!LauncherIdentity.IsRealRun(skipped),"not a real run: " + String.Join(" ",skipped));
                LauncherIdentity.Start(skipped);
                need(tried.Count == 0,"demo and test runs do not set the launcher AUMID: " + String.Join(" ",skipped));
            }
            LauncherIdentity.Setter = id => { tried.Add(id); return unchecked((int)0x80004005); };
            tried.Clear(); LauncherIdentity.Start(new string[0]);
            need(tried.Count == 1 && tried[0] == LauncherIdentity.AppId,"a failed AUMID call is non-fatal");
        } finally { LauncherIdentity.Setter = previousSetter; }
        LauncherIdentity.Setter = null;
        int aidResult = LauncherIdentity.Apply();
        need(aidResult == 0,"SetCurrentProcessExplicitAppUserModelID succeeds (0x" + aidResult.ToString("X8",System.Globalization.CultureInfo.InvariantCulture) + ")");
        need(LauncherIdentity.ExplicitId() == LauncherIdentity.AppId,"GetCurrentProcessExplicitAppUserModelID reads back " + LauncherIdentity.AppId + ", got " + (LauncherIdentity.ExplicitId() ?? "<none>"));

        // Game shortcuts, their icon cache and Steam keep coroq-desktop.exe --play and the VI icon; none carries the launcher AUMID.
        string identityDir = Directory.CreateDirectory(Path.Combine(root,"launcher-identity-shortcuts")).FullName;
        string program = Path.Combine(identityDir,"coroq-desktop.exe"); File.WriteAllText(program,"launcher");
        string gamePath = @"C:\Games\Grand Theft Auto VI\GTAVI.exe", cache = Path.Combine(identityDir,"shortcuts");
        string gameIcon = GameShortcut.EmbeddedIcon(cache,GameShortcut.Key(gamePath));
        byte[] gameIconBytes = File.Exists(gameIcon) ? File.ReadAllBytes(gameIcon) : new byte[0];
        need(gameIcon == Path.Combine(cache,GameShortcut.Key(gamePath) + ".ico") && gameIconBytes.Length == 76630 && gameIconBytes.SequenceEqual(game) && IdentityHex(gameIconBytes) == IdentityGameSha,
            "the game shortcut icon cache receives the 76,630-byte VI game icon, not the leaf");
        string link = Path.Combine(identityDir,GameShortcut.FileName("Grand Theft Auto VI"));
        need(GameShortcut.WriteAt(link,"Grand Theft Auto VI",program,gamePath,gameIcon) && GameShortcut.IconOf(link) == gameIcon,"a desktop/Start game shortcut points at the VI cache icon");
        var read = GameShortcut.Read(link);
        need(read != null && read[0] == program && read[1] == Steam.Options(gamePath),"a game shortcut still targets coroq-desktop.exe --play <game>");
        byte[] linkRaw = File.ReadAllBytes(link);
        need(Encoding.Unicode.GetString(linkRaw).IndexOf(LauncherIdentity.AppId,StringComparison.Ordinal) < 0 && Encoding.ASCII.GetString(linkRaw).IndexOf(LauncherIdentity.AppId,StringComparison.Ordinal) < 0,
            "a game shortcut does not carry the launcher AUMID");
        string steam = Path.Combine(identityDir,"steam");
        Directory.CreateDirectory(Path.Combine(steam,"userdata","123","config"));
        need(Steam.Add(steam,program,gamePath,"Grand Theft Auto VI",null,gameIcon) == 1,"a Steam game shortcut is written");
        var shortcuts = Steam.Load(Path.Combine(steam,"userdata","123","config","shortcuts.vdf"));
        var entry = shortcuts != null && shortcuts.Children.Count == 1 ? shortcuts.Children[0] : null;
        need(entry != null && entry.Text("icon") == gameIcon && entry.Text("Exe") == "\"" + program + "\"" && entry.Text("LaunchOptions") == Steam.Options(gamePath),
            "the Steam game shortcut keeps coroq-desktop.exe --play with the VI icon");

        // Source identity boundaries: leaf launcher/setup/CLI/uninstaller, VI engine, matching launcher shortcut AUMID.
        string tree = IdentityTree();
        if (tree != null) {
            byte[] leafAsset = File.ReadAllBytes(Path.Combine(tree,"launcher","assets","launcher","indica.ico"));
            byte[] gameAsset = File.ReadAllBytes(Path.Combine(tree,"launcher","assets","launcher","game.ico"));
            byte[] engineAsset = File.ReadAllBytes(Path.Combine(tree,"engine","apps","coroq-engine","assets","indica.ico"));
            need(leafAsset.SequenceEqual(leaf) && IdentityHex(leafAsset) == IdentityLeafSha,"launcher/assets/launcher/indica.ico stays the leaf icon");
            need(gameAsset.SequenceEqual(game) && IdentityHex(gameAsset) == IdentityGameSha,"launcher/assets/launcher/game.ico stays the VI game icon");
            need(engineAsset.SequenceEqual(gameAsset),"engine/apps/coroq-engine/assets/indica.ico stays the VI game icon");
            string desktop = IdentitySource(tree,"launcher/scripts/build_desktop.py");
            IdentityHas(need,"build_desktop.py",desktop,"icon = art / (\"indica.ico\" if (art / \"indica.ico\").exists() else \"coroq.ico\")");
            IdentityHas(need,"build_desktop.py",desktop,"\"/win32icon:\" + str(icon)");
            IdentityHas(need,"build_desktop.py",desktop,"resources = locales + [src / \"controls.xaml\", icon, game_icon, sound]");
            IdentityHas(need,"build_desktop.py",desktop,"ACHIEVEMENT_SOUND_RESOURCE = \"indica-achievement-unlock.mp3\"");
            IdentityHas(need,"build_desktop.py",desktop,"game_icon = art / \"game.ico\"");
            string setup = IdentitySource(tree,"launcher/scripts/build_setup.py");
            IdentityHas(need,"build_setup.py",setup,"icon = art / (\"indica.ico\" if (art / \"indica.ico\").exists() else \"coroq.ico\")");
            IdentityHas(need,"build_setup.py",setup,"\"/win32manifest:\" + str(manifest), \"/win32icon:\" + str(icon)");
            IdentityHas(need,"build_setup.py",setup,"(setup / \"setup.xaml\", \"setup.xaml\"), (icon, icon.name)");
            IdentityHas(need,"launcher.rc",IdentitySource(tree,"launcher/src/launcher/launcher.rc"),"1 ICON \"@ICON@\"");
            IdentityHas(need,"cli.rc",IdentitySource(tree,"launcher/src/launcher/cli.rc"),"1 ICON \"@ICON@\"");
            string rustBuild = IdentitySource(tree,"launcher/build.rs");
            IdentityHas(need,"build.rs",rustBuild,"out.join(\"launcher.res\")");
            IdentityHas(need,"build.rs",rustBuild,"out.join(\"cli.res\")");
            IdentityHas(need,"SetupWindow.cs",IdentitySource(tree,"launcher/src/setup/SetupWindow.cs"),"GetManifestResourceStream(\"indica.ico\")");
            string shellSource = IdentitySource(tree,"launcher/src/launcher/Shell.cs");
            IdentityHas(need,"Shell.cs",shellSource,"GetManifestResourceStream(\"indica.ico\")");
            need(shellSource.IndexOf("GetManifestResourceStream(\"coroq.ico\")",StringComparison.Ordinal) < 0,"Shell.cs no longer loads the old coroq.ico resource");
            IdentityHas(need,"App.cs",IdentitySource(tree,"launcher/src/launcher/App.cs"),"LauncherIdentity.Start(args);");
            string iss = IdentitySource(tree,"launcher/installer/indica.iss");
            IdentityHas(need,"indica.iss",iss,"SetupIconFile={#RepoDir}\\assets\\launcher\\indica.ico");
            IdentityHas(need,"indica.iss",iss,"UninstallDisplayIcon={app}\\Indica.exe");
            IdentityHas(need,"indica.iss",iss,"Name: \"{autoprograms}\\Indica\"; Filename: \"{app}\\Indica.exe\"; WorkingDir: \"{app}\"; AppUserModelID: \"PoeticInsanity.Indica.Launcher\"");
            IdentityHas(need,"indica.iss",iss,"Name: \"{autodesktop}\\Indica\"; Filename: \"{app}\\Indica.exe\"; WorkingDir: \"{app}\"; AppUserModelID: \"PoeticInsanity.Indica.Launcher\"; Tasks: desktopicon");
            need(iss.IndexOf("game.ico",StringComparison.OrdinalIgnoreCase) < 0,"indica.iss does not use the game icon");
            string branding = IdentitySource(tree,"engine/apps/coroq-engine/build_branding.rs");
            IdentityHas(need,"build_branding.rs",branding,"let icon = if std::path::Path::new(\"assets/indica.ico\").exists() { \"assets/indica.ico\" } else { \"assets/coroq.ico\" };");
            IdentityHas(need,"build_branding.rs",branding,"for bin in [\"coroq-engine\", \"coroq-watch\"]");
            string engineWindow = IdentitySource(tree,"engine/crates/coroq-gpu/src/presentation/window/identity.rs");
            IdentityHas(need,"engine window identity",engineWindow,"LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON");
            IdentityHas(need,"engine window identity",engineWindow,"let (mark_big, mark_small) = if game_logo { (None, None) } else { (engine_icon(big), engine_icon(small)) };");
        }
        Console.WriteLine("launcherIdentity: coroq-desktop.exe/window/tray Win32+WPF icon and title are the Indica leaf; " + LauncherIdentity.AppId
            + " is set at startup for real runs (normal/CLI/tray/minimized/relaunch/play) and skipped for demo/test helpers; game shortcuts, cache and Steam keep coroq-desktop.exe --play with the 76,630-byte VI icon"
            + (tree != null ? "; source checks confirm leaf launcher/setup/CLI/Indica.exe/uninstaller assets and matching launcher shortcut AUMID, and VI engine window icon" : "; source tree not present"));
    }
}
}
