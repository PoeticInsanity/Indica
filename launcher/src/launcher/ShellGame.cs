// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    string M(string key) { return GameMenu.Tr(locale.Code,key); }
    static MenuSetting Setting(string key) { return GameMenu.Settings.First(s => s.Key == key); }

    Dictionary<string,Dictionary<string,string>> consoleValues;

    static bool QualityHeld(string key) {
        if (!Product.Enabled("COROQ_DEFER_QUALITY")) return false;
        switch (key) {
            case "global_illumination_quality":
            case "lighting_quality":
            case "mirror_quality":
            case "particle_quality":
            case "subsurface_scatter_quality":
            case "tessellation":
            case "volumetrics_quality":
            case "volumetrics_lighting_quality":
            case "water_quality":
            case "water_lighting_quality":
            case "water_simulation_quality":
            case "water_surface_wave_sim_quality":
            case "water_tessellation_quality":
                return true;
            default: return false;
        }
    }
    internal static string WhenOf(MenuSetting s) { return s.When == "start" || QualityHeld(s.Key) ? "next" : "live"; }
    string LineOf(MenuSetting s) {
        string line = GameMenu.Label(s,locale.Code,true);
        if (QualityHeld(s.Key)) return (line + " " + M("menu.status.next")).Trim();
        if (GameMenu.RtHeld(s.Key)) line += " " + T("rtHeldNote");
        return (s.When == "reset" ? line + " " + M("ui.reset_frame") : line).Trim();
    }
    string MenuLock(MenuSetting s) {
        string imposed = s.Env == null ? null : Environment.GetEnvironmentVariable(s.Env);
        if (s.Key == "motion_blur" && GameMenu.Imposed(s,imposed) == null) return null;
        if (!String.IsNullOrEmpty(imposed)) return ForcedWords(s,imposed);
        if (s.NoReader) return M("ui.no_reader");
        return null;
    }
    internal string ForcedWords(MenuSetting s,string value) {
        string choice = GameMenu.Imposed(s,value);
        return GameMenu.Format(M("menu.status.forced"),s.Env + (choice != null ? " = " + GameMenu.Choice(choice,locale.Code) : ""));
    }
    TextBlock LockNote(string reason) {
        if (String.IsNullOrWhiteSpace(reason)) return null;
        var note = Text(reason,13,P("Amber")); note.Margin = new Thickness(0,6,0,0);
        return note;
    }
    Button LinkBtn(string caption,Action act) {
        var words = new TextBlock { Text = caption, VerticalAlignment = VerticalAlignment.Center }; Kit.SetCenterText(words,true);
        var link = new Button { Style = S("Ghost"), Content = words, Foreground = P("AccentLine"), FontSize = 13, FontWeight = FontWeights.SemiBold, MinHeight = 24, Padding = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Left, Background = Brushes.Transparent };
        Kit.SetWash(link,null);
        link.Click += delegate { Guard(act); };
        AutomationProperties.SetName(link,caption);
        return link;
    }

    internal static readonly string[] WorldKeys = {"draw_distance","crowd_density","traffic_density"};
    internal static readonly string[] SliderKeys = {"render_scale","upscaler_sharpening","draw_distance","crowd_density","traffic_density","gamma",
        "motion_blur_limit","motion_blur_scale","lod_scale","grass_lod","tex_lod_scale_global","tex_lod_scale_mat_high","tex_lod_scale_mat_med",
        "tex_lod_scale_mat_low","tex_lod_scale_buildings","tex_lod_scale_objects","tex_lod_scale_hd","tex_lod_scale_orphan_hd","tex_lod_scale_lod",
        "tex_lod_scale_slod1","tex_lod_scale_slod2","tex_lod_scale_slod3","tex_lod_scale_slod4","small_cull_threshold","sharpen_intensity",
        "vehicle_lod_bias","manual_mip_bias","hdr_peak_brightness","hdr_black_level","hdr_brightness"};
    internal static readonly string[] HdrTitleKeys = {"hdr_peak_brightness","hdr_black_level","hdr_brightness"};
    internal static string SliderDefault(string key) { return WorldKeys.Contains(key) ? "100%" : key == "render_scale" ? "75%" : key == "upscaler_sharpening" ? "off" : null; }
    internal const long AliasShareEnoughGiB = 10;
    internal static bool AliasShareWarned(Gpu gpu,string chosen) {
        return gpu != null && gpu.vram > 0 && Hardware.GiB(gpu.vram) >= AliasShareEnoughGiB && chosen == "on";
    }

    static string SizeText(int[] s) { string nb = ((char)0xA0).ToString(); return s[0] + nb + "×" + nb + s[1]; }
    internal static int[] ScreenOffer(GraphicsSettings g,string console,int screenWidth,int screenHeight) {
        return g == null || g.Resolution != null ? null : FitOffer(g,console,screenWidth,screenHeight);
    }
    internal static int[] FitOffer(GraphicsSettings g,string console,int screenWidth,int screenHeight) {
        if (g == null || g.ReadOnly || screenWidth <= 0 || screenHeight <= 0) return null;
        if (OutputShapes.Plan(g,console,screenWidth,screenHeight).Selected) return null;
        if (OutputShapes.ShapeOutput(OutputShapes.ShapeOf(g),screenWidth,screenHeight) != null) return null;
        if (OutputShapes.Parse(g.Resolution) == null) return null;
        var output = OutputShapes.OutputOf(g,console,screenWidth,screenHeight);
        if (output[0] <= screenWidth && output[1] <= screenHeight) return null;
        var fit = new Tuning { Console = console };
        fit.FitOutput(screenWidth,screenHeight);
        var size = OutputShapes.Parse(fit.Resolution);
        return size == null || (size[0] == output[0] && size[1] == output[1]) ? null : size;
    }
    bool OutputGate(GameEntry g,bool playNow,BenchRun run) {
        if (demo || run != null || g.outputOffered || CliRun != null) return false;
        GraphicsSettings graphics;
        string titleHome = TitleHome(g);
        try { graphics = GraphicsSettings.Load(titleHome); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return false; }
        var screen = GameMonitor(graphics);
        string console = graphics.ConsoleRequest ?? g.console ?? prefs.console;
        var offer = screen == null ? null : ScreenOffer(graphics,console,screen.Width,screen.Height);
        if (offer == null) return false;
        var output = OutputShapes.OutputOf(graphics,console,screen.Width,screen.Height);
        string body = T("outputOfferBody",g.Title,SizeText(output),SizeText(new[]{screen.Width,screen.Height}),SizeText(offer),
            SizeText(OutputShapes.RenderOf(output,graphics)),SizeText(OutputShapes.RenderOf(offer,graphics)));
        Action asked = delegate { g.outputOffered = true; Persist(); };
        Ask(T("outputOfferTitle"),body,T("outputOfferYes",SizeText(offer)),delegate {
            asked();
            Guard(delegate {
                var now = GraphicsSettings.Load(titleHome);
                now.Resolution = offer[0].ToString(CultureInfo.InvariantCulture) + "x" + offer[1].ToString(CultureInfo.InvariantCulture);
                now.Save(titleHome,"launcher"); SharedWritten();
                LogImage("the screen's size taken at Play",now);
            });
            Launch(g,playNow,run);
        },false,delegate {
            asked();
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game settings: the screen's size offered at Play, the title's own kept");
            Launch(g,playNow,run);
        },T("outputOfferKeep",SizeText(output)));
        return true;
    }
    OutputShapes.OutputPlan OutputPlanNow(GraphicsSettings g) {
        var screen = GameMonitor(g);
        return OutputShapes.Plan(g,NextConsole(g),screen != null ? screen.Width : 0,screen != null ? screen.Height : 0);
    }
    int[] OutputNow(GraphicsSettings g) { return OutputPlanNow(g).Scene; }
    internal string TitleAaWords(GraphicsSettings g) {
        bool byDefault = AdapterSettings.Enabled
            ? AdapterSettings.Rtx(SettingsGpu,EngineCapabilities()) && (demo || Engine.HasDlss(Engine.Folder))
            : demo || (NvidiaCard() && Engine.HasDlss(Engine.Folder));
        if (!OutputShapes.TitleAa(g,NextConsole(g),byDefault)) return null;
        bool dlss = g.Upscaler == "dlss" || ((g.Upscaler == GraphicsSettings.Auto || g.Upscaler == null) && (!AdapterSettings.Enabled || byDefault));
        return dlss ? GameMenu.Format(M("upscaler.status.title_aa"),M(GraphicsSettings.FullSizeKey("dlss"))) : M("upscaler.status.title_aa_native");
    }
    internal string TaaReason(GraphicsSettings g) { return !g.TaaHeld ? null : TitleAaWords(g) ?? M("menu.taa.required"); }
    string DlaaHeld(int[] output) {
        int[] most = GraphicsSettings.RenderSize(output[0],output[1],100);
        return GameMenu.Format(M("upscaler.dlaa_held"),most[0] + " × " + most[1]);
    }

    int[] OutputOf(GraphicsSettings g) {
        if (OutputShapes.ChosenSize) return OutputNow(g);
        var screen = GameMonitor(g);
        return OutputShapes.Parse(g.Resolution) ?? OutputShapes.ScreenFit(NextConsole(g),screen != null ? screen.Width : 0,screen != null ? screen.Height : 0);
    }

    internal static readonly string[] DlcAddons = {"specialedition","preorderpack"};
    internal static List<string> DlcDisabled(string said) {
        var off = new List<string>();
        if (said == null) return off;
        foreach (string raw in said.Trim().TrimStart('[').TrimEnd(']').Split(',')) {
            string word = raw.Trim().Trim('"','\'').Trim();
            string known = DlcAddons.FirstOrDefault(a => String.Equals(a,word,StringComparison.OrdinalIgnoreCase));
            if (known != null && !off.Contains(known)) off.Add(known);
        }
        return off;
    }
    internal static string DlcList(IEnumerable<string> off) {
        var set = new HashSet<string>(off);
        return "[" + String.Join(", ",DlcAddons.Where(set.Contains).Select(a => "\"" + a + "\"")) + "]";
    }

    int bindAction = -1, bindSlot;
    int[][] demoKeys;
    int[][] PadKeys() {
        if (demo) return demoKeys ?? (demoKeys = GameMenu.DefaultKeys());
        string text = null;
        try { text = File.ReadAllText(OverlayKey.PathIn(SettingsHome)); }
        catch (Exception e) { if (!(e is FileNotFoundException || e is DirectoryNotFoundException || Diagnostics.Unavailable(e))) throw; }
        return GameMenu.ReadKeys(text);
    }
    void SavePadKeys(int[][] keys) {
        if (demo) { demoKeys = keys; return; }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithKeys(before,keys)); } finally { KeyWritten(); }
    }
    void SaveLayout(int layout) {
        if (demo) {
            demoKeys = layout == 1 ? GameMenu.DefaultKeys() : GameMenu.ClassicKeys();
            if (layout == 1) demoMouse = GameMenu.WithSectionField(demoMouse,"mouse","enabled","true");
            return;
        }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithLayout(before,layout)); } finally { KeyWritten(); }
    }
    void ExportKeys() {
        if (demo) return;
        var save = new Microsoft.Win32.SaveFileDialog { Filter = M("menu.keys.filter") + " (*.toml)|*.toml", DefaultExt = ".toml", Title = M("menu.keys.export"),
            FileName = "coroq-keys.toml" };
        if (save.ShowDialog(this) != true) return;
        try {
            Files.WriteAtomic(save.FileName,GameMenu.ExportKeys(OverlayText(),Product.Version));
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game settings: the keys exported");
            Toast(M("menu.keys.exported"),System.IO.Path.GetFileName(save.FileName),"success");
        } catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; Toast(T("failedTitle"),locale.Error(e),"error"); }
    }
    void ImportKeys() {
        if (demo) return;
        var open = new Microsoft.Win32.OpenFileDialog { Filter = M("menu.keys.filter") + " (*.toml)|*.toml", CheckFileExists = true, Title = M("menu.keys.import") };
        if (open.ShowDialog(this) != true) return;
        string file;
        try {
            if (new FileInfo(open.FileName).Length > GameMenu.ShareMostBytes) { Toast(M("menu.keys.import.refused"),System.IO.Path.GetFileName(open.FileName),"error"); return; }
            file = File.ReadAllText(open.FileName);
        } catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; Toast(T("failedTitle"),locale.Error(e),"error"); return; }
        string name = System.IO.Path.GetFileName(open.FileName);
        if (!GameMenu.KeysFile(file)) { Toast(M("menu.keys.import.refused"),name,"error"); return; }
        Ask(M("menu.keys.import"),GameMenu.Format(M("menu.keys.import.ask"),name,GameMenu.SharedEntries(file).ToString(CultureInfo.InvariantCulture)),M("menu.keys.import.yes"),delegate {
            try {
                OverlayKey.Change(SettingsHome,before => GameMenu.WithSharedKeys(before,file));
                if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game settings: the keys imported from " + name);
                Toast(M("menu.keys.imported"),name,"success");
            } catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; Toast(T("failedTitle"),locale.Error(e),"error"); }
            finally { KeyWritten(); }
            bindAction = -1; RefreshSection();
        });
    }
    string demoMouse;
    string OverlayText() {
        if (demo) return demoMouse;
        try { return File.ReadAllText(OverlayKey.PathIn(SettingsHome)); }
        catch (Exception e) { if (!(e is FileNotFoundException || e is DirectoryNotFoundException || Diagnostics.Unavailable(e))) throw; return null; }
    }
    void SetOverlayField(string section,string name,string value) {
        if (demo) { demoMouse = GameMenu.WithSectionField(demoMouse,section,name,value); return; }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithSectionField(before,section,name,value)); } finally { KeyWritten(); }
    }
    internal static readonly string[] VehicleCameras = {"auto","free","console"};
    internal static readonly double[] SteadySteps = {10,20,30,40,50,60,70,80,90,100};
    internal static readonly double[] MultiplierSteps = {0.25,0.5,0.65,0.8,1,1.25,1.5,2,3};
    internal static readonly double[] StickSteps = {25,50,60,70,80,90,100,110,120,130,140,150,175,200};
    internal static readonly string[] Touchpads = {"off","swipes","split"};
    static double Number(string said,double otherwise) {
        double v;
        if (said == null || !Double.TryParse(said.Trim().Trim('"').TrimEnd('%').Trim(),NumberStyles.Float,CultureInfo.InvariantCulture,out v) || Double.IsNaN(v) || Double.IsInfinity(v)) return otherwise;
        return v;
    }
    static int Nearest(double[] steps,double v) {
        int best = 0;
        for (int i = 1; i < steps.Length; i++) if (Math.Abs(steps[i] - v) < Math.Abs(steps[best] - v)) best = i;
        return best;
    }

    internal static readonly int[] TriggerSteps = {25,50,75,100};
    internal const string HapticsField = "haptics", VibrationField = "vibration_intensity";
    internal static void VibrationOf(string overlay,out bool on,out int percent) {
        on = GameMenu.Truthy(GameMenu.SectionField(overlay,"dualsense",HapticsField),true);
        percent = TriggerStep(GameMenu.SectionField(overlay,"dualsense",VibrationField));
    }
    internal static int TriggerStep(string said) {
        double v;
        if (said == null || !Double.TryParse(said.Trim().TrimEnd('%').Trim(),NumberStyles.Float,CultureInfo.InvariantCulture,out v) || Double.IsNaN(v) || Double.IsInfinity(v))
            return 100;
        v = Math.Max(0,Math.Min(100,Math.Round(v,MidpointRounding.AwayFromZero)));
        return TriggerSteps.OrderBy(s => Math.Abs(s - v)).First();
    }

    int[] demoPad;
    static readonly bool EnginePrompts = true;
    internal static readonly string[] PromptStyles = {"auto","xbox","playstation","keyboard"};
    internal static bool EnginePromptsForChecks { get { return EnginePrompts; } }
    string[] PadMenuChoices() { return new[]{M("menu.pad.open.auto"),M("menu.pad.open.guide"),M("menu.pad.open.view_menu"),M("off")}; }
    void SavePadMenuOpen(int way) {
        if (demo) { demoMouse = GameMenu.WithPadMenuOpen(demoMouse,way); return; }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithPadMenuOpen(before,way)); } finally { KeyWritten(); }
    }
    int[] PadMap() {
        if (demo) return (demoPad ?? Enumerable.Range(0,GameMenu.PadButtons.Length).ToArray()).ToArray();
        string text = null;
        try { text = File.ReadAllText(OverlayKey.PathIn(SettingsHome)); }
        catch (Exception e) { if (!(e is FileNotFoundException || e is DirectoryNotFoundException || Diagnostics.Unavailable(e))) throw; }
        return GameMenu.ReadPad(text);
    }
    void SavePadMap(int[] map) {
        if (demo) { demoPad = map; return; }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithPad(before,map)); } finally { KeyWritten(); }
    }
    string PadName(int i,bool playstation) { return playstation && i < GameMenu.PadPlayStation.Length ? GameMenu.PadPlayStation[i] : M("bind." + GameMenu.Actions[i]); }
    bool PadNamesPlayStation() { return EnginePrompts && GameMenu.SectionField(OverlayText(),"prompts","style") == "playstation"; }
    string bindNote;
    internal void BindMousePressed(int vk) {
        if (PanelBinding) return;
        if (bindAction == PressureBind) { PressurePressed(vk); return; }
        if (ExtraBinding) { ExtraKeyPressed(vk); return; }
        PadKeyPressed(vk);
    }
    void BindKeyPressed(KeyEventArgs e) {
        e.Handled = true;
        var key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (PanelBinding) { PanelKeyPressed(key); return; }
        if (bindAction == PressureBind) { PressureKey(key); return; }
        if (ExtraBinding) {
            if (key == Key.Escape) { bindAction = -1; bindNote = null; RefreshSection(); return; }
            if (key == Key.Delete) { ExtraKeyPressed(0); return; }
            int extra = KeyInterop.VirtualKeyFromKey(key);
            string refused = GameMenu.Reserved(extra,OverlayKeyNow());
            if (refused != null) { bindNote = T("bindRefused_" + refused); RefreshSection(); return; }
            ExtraKeyPressed(extra);
            return;
        }
        var keys = ContextKeys();
        if (key == Key.Escape) { bindAction = -1; bindNote = null; RefreshSection(); return; }
        if (key == Key.Delete) { keys[bindAction][bindSlot] = 0; SaveContextKeys(keys); bindAction = -1; bindNote = null; RefreshSection(); return; }
        int vk = KeyInterop.VirtualKeyFromKey(key);
        string why = GameMenu.Reserved(vk,OverlayKeyNow());
        if (why != null) { bindNote = T("bindRefused_" + why); RefreshSection(); return; }
        PadKeyPressed(vk);
    }

    string EngineBuild() {
        if (demo) return "66735484";
        try {
            string file = Path.Combine(Engine.Folder,"COMMIT.txt");
            if (!File.Exists(file)) return null;
            string first = File.ReadAllText(file).Trim().Split(' ',(char)9)[0];
            return first.Length == 0 ? null : first;
        } catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) return null; throw; }
    }
}
}
