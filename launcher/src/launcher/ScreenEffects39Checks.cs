// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void ScreenEffects39Checks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("screenEffects39: " + what); };
        string[] keys = ScreenEffects.Fields;
        need(keys.SequenceEqual(new[]{"vignette","depth_of_field","heat_haze","dark_edges","aim_vignette","speed_vignette","film_grain","lens_flares"}),"screen effects in menu order");

        var blur = GameMenu.Find("motion_blur");
        need(blur != null && blur.When == "reset" && blur.Env == "COROQ_MOTION_BLUR" && MenuMap.HomeOf(blur.Key) == MenuMap.HomeOf(keys[0]),"motion blur beside the screen effects");
        need(GameMenu.Imposed(blur," 0 ") == "off" && GameMenu.Imposed(blur,"1") == "on" && GameMenu.Imposed(blur,"2") == null,"motion blur override");
        var settings = GraphicsSettings.Defaults();
        need(GameMenu.Chosen(settings,blur) == null,"the title controls motion blur by default");
        GameMenu.Choose(settings,blur,"off");
        ScreenEffects.Set(settings,"speed_vignette",false);
        need(GameMenu.Chosen(settings,blur) == "off" && GameMenu.Chosen(settings,GameMenu.Find("motion_blur_scale")) == null
            && GameMenu.Chosen(settings,GameMenu.Find("motion_blur_limit")) == null,"turning blur off preserves the title's scale and limit");
        GameMenu.Choose(settings,blur,null);
        need(GameMenu.Chosen(settings,blur) == null && !ScreenEffects.Kept(settings,"speed_vignette"),"restoring blur leaves the camera choice alone");

        string game = Path.Combine(root,"effects39-game"), file = GraphicsSettings.PathIn(game);
        Func<Dictionary<string,object>> json = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        Action<Dictionary<string,object>> write = fields => File.WriteAllText(file,Files.Json.Serialize(fields));
        Directory.CreateDirectory(game);
        var fresh = GraphicsSettings.Ensure(game,"en");
        foreach (string key in keys) {
            need(ScreenEffects.Kept(fresh,key) && ScreenEffects.Kept(GraphicsSettings.Defaults(),key) && !json().ContainsKey(key),key + ": kept, no key in a new file");
            var raw = json();
            foreach (var value in new object[]{null,true}) {
                raw[key] = value; write(raw);
                var read = GraphicsSettings.LoadFile(file);
                need(ScreenEffects.Kept(read,key) && !read.Refused.Contains(key),key + " " + (value ?? "null") + ": kept, not refused");
            }
            foreach (var value in new object[]{"false",0,"off"}) {
                raw[key] = value; write(raw);
                var read = GraphicsSettings.LoadFile(file);
                need(ScreenEffects.Kept(read,key) && read.Refused.Contains(key),key + " " + value + ": kept, as the engine reads it, and refused");
            }
            raw[key] = false; write(raw);
            var off = GraphicsSettings.LoadFile(file);
            need(!ScreenEffects.Kept(off,key) && !off.Refused.Contains(key),key + " false: off, not refused");
            raw.Remove(key); write(raw);
        }

        var full = json();
        full["vram_limit_mb"] = 8192; full["alias_share"] = "off"; full[XefgMfg.Field] = false; full["a_newer_field"] = "kept";
        full["depth_of_field"] = false; full["heat_haze"] = true; full["aim_vignette"] = false; full["speed_vignette"] = true;
        write(full);
        Action<string,bool,Func<GraphicsSettings,GraphicsSettings>> writesOnly = (key,kept,change) => {
            var before = json();
            var g = change(GraphicsSettings.Load(game));
            g.Save(game,"launcher");
            var after = json();
            var others = before.Keys.Union(after.Keys).Where(k => k != key && k != "updated_by" && k != "updated_at").ToList();
            var moved = others.Where(k => !before.ContainsKey(k) || !after.ContainsKey(k) || Files.Json.Serialize(before[k]) != Files.Json.Serialize(after[k])).ToList();
            need(moved.Count == 0,key + (kept ? " kept" : " off") + ": other keys changed (" + String.Join(",",moved) + ")");
            need(kept ? !after.ContainsKey(key) : Equals(after.Get(key),false),key + (kept ? " kept: the key removed" : " off: false written"));
        };
        foreach (string key in keys)
            foreach (bool kept in new[]{false,true}) {
                string k = key; bool v = kept;
                writesOnly(k,v,g => { ScreenEffects.Set(g,k,v); return g; });
            }

        var contract = SettingsContractChecks.Contract().Get("keys") as Dictionary<string,object>;
        foreach (string key in keys) {
            var spec = contract == null ? null : contract.Get(key) as Dictionary<string,object>;
            need(spec != null && spec.Get("type") as string == "bool" && Equals(spec.Get("nullable"),true) && Equals(spec.Get("default"),true)
                && spec.Get("effect") as string == "live" && spec.Get("label") as string == ScreenEffects.MenuKey(key),key + ": the embedded contract's key");
            need(GraphicsSettings.Effects[key] == "live" && When(key) == "live",key + ": live");
            need(Presets.Refused(new Dictionary<string,object> { {key,false} }) == null && Presets.Refused(new Dictionary<string,object> { {key,null} }) == null
                && Presets.Refused(new Dictionary<string,object> { {key,"no"} }).HasValue,key + ": a preset shares it, a word refused");
            need(!SettingsChanged.Names.Contains(key),key + ": out of the service's closed list");
            var picture = GraphicsSettings.Defaults();
            ScreenEffects.Set(picture,key,false);
            picture.ConsoleImage();
            need(!ScreenEffects.Kept(picture,key) && keys.Where(x => x != key).All(x => ScreenEffects.Kept(picture,x)),key + " off: left off by the console's picture");
        }

        var beforeRestore = json();
        var restored = GraphicsSettings.Load(game);
        foreach (string field in keys) ScreenEffects.Set(restored,field,false);
        restored.ConsoleImage();
        restored.Save(game,"launcher");
        var persisted = json();
        need(keys.All(k => Equals(persisted.Get(k),false)),"console image preserves every explicit choice");
        write(beforeRestore);

        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            var en = GameMenu.Texts("en");
            foreach (string key in keys)
                foreach (string text in new[]{ScreenEffects.MenuKey(key),ScreenEffects.MenuKey(key) + ".help"}) {
                    string said;
                    need(menu.TryGetValue(text,out said) && !String.IsNullOrWhiteSpace(said) && (code == "en" || said != en[text]),code + ": " + text + " in menu-" + code + ".json");
                }
            var shell = SettingsWindow(Path.Combine(root,"effects39-" + code),code);
            if (code == "en") {
                shell.demoGraphics = GraphicsSettings.Load(game);
                foreach (string key in keys) ScreenEffects.Set(shell.demoGraphics,key,true);
            }
            var part = MenuMap.HomeOf(keys[0]);
            shell.RowsShown(part.Page.Id);
            var shown = shell.pane.Parts.Single(x => x.Part == part);
            var ids = shown.Models.Select(m => m.Id).ToList();
            need(part.Page.Id == "display" && NameOf(shown.Head).StartsWith(menu["menu.part.effects"],StringComparison.Ordinal) && ids.Skip(ids.IndexOf(keys[0])).Take(keys.Length).SequenceEqual(keys),
                code + ": together under Effects, in order (" + String.Join(" | ",ids) + ")");
            foreach (string key in keys) {
                var row = shell.RowNow(key); var said = shell.RowSaid(key);
                need(row.Label == menu[ScreenEffects.MenuKey(key)] && said.Contains(row.Label) && said.Contains(menu[ScreenEffects.MenuKey(key) + ".help"]),code + " " + key + ": F10's name and line");
                need(row.When == SettingRow.Live && said.Contains(shell.M("menu.when.live")),code + " " + key + ": live");
                need(row.Free && row.Labels.SequenceEqual(new[]{shell.M("off"),shell.M("on")}) && row.Value == shell.M("on") && !row.Changed,code + " " + key + ": Off, On, kept by default");
            }
            foreach (string key in keys) {
                shell.RowChoose(key,0);
                need(Equals(shell.demoGraphics.Field(key),false) && keys.Where(x => x != key).All(x => shell.demoGraphics.Field(x) == null),code + " " + key + ": off writes false, its key alone");
                need(LogicalAll<CheckBox>(shell.RowDrawn(key).Control).Single().IsChecked == false,code + " " + key + ": drawn again, off");
                if (code == "en") { writesOnly(key,false,g => shell.demoGraphics); shell.demoGraphics = GraphicsSettings.Load(game); }
                shell.RowChoose(key,1);
                need(shell.demoGraphics.Field(key) == null && ScreenEffects.Kept(shell.demoGraphics,key) && keys.All(x => shell.demoGraphics.Field(x) == null),code + " " + key + ": kept again, the key removed");
                if (code == "en") { writesOnly(key,true,g => shell.demoGraphics); shell.demoGraphics = GraphicsSettings.Load(game); }
            }
            shell.demoGraphics = GraphicsSettings.Defaults(); ScreenEffects.Set(shell.demoGraphics,"aim_vignette",false);
            shell.RowsShown(part.Page.Id);
            need(keys.All(k => LogicalAll<CheckBox>(shell.pane.Rows[k].Control).Single().IsChecked == (k != "aim_vignette")),code + ": the file's values shown");

            shell.demoGraphics = GraphicsSettings.Defaults();
            Action<string,string> stands = (want,what) => { string is_ = shell.RowNow(PictureLook.Row).Value; need(is_ == want,code + ": the image look, " + what + " (" + is_ + ")"); };
            Func<string,bool> told = id => { string gone = shell.T("pictureLookGone",shell.PresetTitle(GraphicsPresets.Find(id))); return LogicalTexts(shell.toastHost).Any(t => t == gone || t == Tied(gone)); };
            stands(shell.T("pictureLookConsole"),"as on console by default");
            shell.RowChoose(PictureLook.Row,1);
            stands(shell.T("pictureLookPc"),"PC look picked");
            need(GameMenu.Chosen(shell.demoGraphics,blur) == "off" && Equals(shell.demoGraphics.Field("vignette"),false) && keys.Skip(1).All(k => shell.demoGraphics.Field(k) == null),code + ": PC look turns motion blur and the vignette off, nothing else");
            shell.PickPreset(shell.current,GraphicsPresets.Find("balanced"));
            stands(shell.T("pictureLookPc"),"kept by a preset");
            need(!told("balanced"),code + ": nothing said when the look stays");
            shell.PickPreset(shell.current,GraphicsPresets.Find("ps5pro"));
            stands(shell.M("menu.mixed"),"motion blur put back by a preset");
            need(told("ps5pro"),code + ": a preset that changes the look says so (" + String.Join(" | ",LogicalTexts(shell.toastHost)) + ")");
            shell.RowChoose(PictureLook.Row,0);
            stands(shell.T("pictureLookConsole"),"as on console again");
            need(shell.demoGraphics.Field("vignette") == null && GameMenu.Chosen(shell.demoGraphics,blur) == null,code + ": as on console removes the two keys");
        }
        Console.WriteLine("screenEffects39: " + keys.Length + " independent effects, all live, title motion blur, shared settings and controls in " + Locale.Codes.Length + " languages");
    }
}
}
