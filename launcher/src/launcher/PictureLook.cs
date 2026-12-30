// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal static class PictureLook {
    internal const string Row = "picture_look", Console = "console", Pc = "pc", Corners = "vignette";
    internal static readonly string[] Words = {Console,Pc};
    internal static MenuSetting Blur { get { return GameMenu.Find("motion_blur"); } }
    internal static string Of(GraphicsSettings g) {
        bool blur = GameMenu.Chosen(g,Blur) != "off", corners = ScreenEffects.Kept(g,Corners);
        return blur && corners ? Console : blur || corners ? null : Pc;
    }
    internal static void Write(string look,GraphicsSettings g,bool overOwn = true) {
        string blur = GameMenu.Chosen(g,Blur);
        if (look != Pc) {
            if (blur == "off") GameMenu.Choose(g,Blur,null);
            if (!ScreenEffects.Kept(g,Corners)) ScreenEffects.Set(g,Corners,true);
            return;
        }
        if (overOwn || blur == null) GameMenu.Choose(g,Blur,"off");
        if (overOwn || g.Field(Corners) == null) ScreenEffects.Set(g,Corners,false);
    }
}

internal sealed partial class Shell {
    string FirstLook { get { return prefs.firstLook == PictureLook.Pc ? PictureLook.Pc : PictureLook.Console; } }
    string[] LookWords { get { return new[]{T("pictureLookConsole"),T("pictureLookPc")}; } }
    void ChooseFirstLook(string look) {
        if (!PictureLook.Words.Contains(look)) throw new ArgumentException("look " + look);
        prefs.firstLook = look;
        EachUnplayed(g => PictureLook.Write(look,g,false),false);
        Persist();
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Image look of new games: " + look);
    }
    void SetupImageLook(Panel body) {
        SetupLabel(body,T("pictureLook"),14);
        var pick = (FrameworkElement)Segmented(T("pictureLook"),LookWords,Array.IndexOf(PictureLook.Words,FirstLook),i => ChooseFirstLook(PictureLook.Words[i]),wrap:false);
        pick.HorizontalAlignment = HorizontalAlignment.Stretch;
        body.Children.Add(pick);
        var line = Words(T("pictureLookHint"),13,18,P("Faint"),400,true); line.Margin = new Thickness(0,8,0,0);
        body.Children.Add(line);
    }
    SettingRow LookLine(RowsNow n) {
        var g = n.G;
        return Line(n,PictureLook.Row,T("pictureLook"),T("pictureLookHint"),CatalogueWhen(PictureLook.Blur)).Locked(MenuLock(PictureLook.Blur))
            .Segments(LookWords,Array.IndexOf(PictureLook.Words,PictureLook.Of(g)),i => { PictureLook.Write(PictureLook.Words[i],g); SaveGraphics(g); },0).Else(M("menu.mixed"));
    }
}
}
