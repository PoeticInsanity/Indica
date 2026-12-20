// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal static class Hints {
    internal static readonly DependencyProperty IsHintProperty = DependencyProperty.RegisterAttached("IsHint",typeof(bool),typeof(Hints),new FrameworkPropertyMetadata(false));
    internal static T Mark<T>(T e) where T : DependencyObject { if (e != null) e.SetValue(IsHintProperty,true); return e; }
    internal static bool Is(DependencyObject e) { return (bool)e.GetValue(IsHintProperty); }
}
internal static class CopyCount {
    static readonly System.Web.Script.Serialization.JavaScriptSerializer Json = new System.Web.Script.Serialization.JavaScriptSerializer();
    static readonly Regex Word = new Regex(@"[\p{L}\p{N}][\p{L}\p{N}'’\-]*");
    internal static void Write(FrameworkElement top,string file,Size size,int depth = 4) {
        var texts = new List<KeyValuePair<string,bool>>();
        Collect(top,top,new Rect(size),false,texts);
        int words = texts.Sum(t => Word.Matches(t.Key).Count), hints = texts.Count(t => t.Value), hintWords = texts.Where(t => t.Value).Sum(t => Word.Matches(t.Key).Count);
        var parts = file.Split(Path.DirectorySeparatorChar,'/');
        string shot = Path.GetFileNameWithoutExtension(file), dims = depth == 4 ? parts[parts.Length - 2] : size.Width + "x" + size.Height;
        string theme = parts[parts.Length - depth + 1], lang = parts[parts.Length - depth];
        string root = String.Join(Path.DirectorySeparatorChar.ToString(),parts.Take(parts.Length - depth));
        var line = new StringBuilder("{");
        line.Append("\"lang\":").Append(Json.Serialize(lang)).Append(",\"theme\":").Append(Json.Serialize(theme)).Append(",\"size\":").Append(Json.Serialize(dims));
        line.Append(",\"shot\":").Append(Json.Serialize(shot)).Append(",\"words\":").Append(words).Append(",\"hints\":").Append(hints).Append(",\"hintWords\":").Append(hintWords);
        line.Append(",\"texts\":").Append(Json.Serialize(texts.Select(t => (t.Value ? "· " : "") + t.Key).ToList())).Append("}\n");
        File.AppendAllText(Path.Combine(root,"copy-metrics.jsonl"),line.ToString(),new UTF8Encoding(false));
        var round = new List<string>();
        Shapes(top,top,new Rect(size),round);
        var shapes = new StringBuilder("{");
        shapes.Append("\"lang\":").Append(Json.Serialize(lang)).Append(",\"theme\":").Append(Json.Serialize(theme)).Append(",\"size\":").Append(Json.Serialize(dims));
        shapes.Append(",\"shot\":").Append(Json.Serialize(shot)).Append(",\"capsules\":").Append(Json.Serialize(round)).Append("}\n");
        File.AppendAllText(Path.Combine(root,"shape-metrics.jsonl"),shapes.ToString(),new UTF8Encoding(false));
    }
    internal static List<string> Capsules(FrameworkElement top,Size size) {
        var round = new List<string>();
        Shapes(top,top,new Rect(size),round);
        return round;
    }
    static void Shapes(DependencyObject node,FrameworkElement top,Rect view,List<string> found) {
        var ui = node as UIElement;
        if (ui != null && (ui.Visibility != Visibility.Visible || ui.Opacity < 0.05)) return;
        var fe = node as FrameworkElement;
        if (fe != null && fe.ActualWidth > 0 && fe.ActualHeight > 0) {
            double w = fe.ActualWidth, h = fe.ActualHeight, r = 0;
            string kind = null;
            var border = fe as Border;
            if (border != null && (border.Background != null || border.BorderBrush != null)) {
                var c = border.CornerRadius;
                r = Math.Max(Math.Max(c.TopLeft,c.TopRight),Math.Max(c.BottomLeft,c.BottomRight));
                kind = "Border";
            }
            var rectangle = fe as System.Windows.Shapes.Rectangle;
            if (rectangle != null && (rectangle.Fill != null || rectangle.Stroke != null)) { r = Math.Max(rectangle.RadiusX,rectangle.RadiusY); kind = "Rectangle"; }
            var plate = fe as Plate;
            if (plate != null && (plate.Fill != null || plate.Stroke != null)) { r = Theme.Fit(plate.Radius,w,h); kind = "Plate"; }
            var clip = fe.Clip as RectangleGeometry;
            if (kind == null && clip != null && clip.Rect.Width > 0 && clip.Rect.Height > 0) { w = clip.Rect.Width; h = clip.Rect.Height; r = Math.Max(clip.RadiusX,clip.RadiusY); kind = "Clip"; }
            var ellipse = fe as System.Windows.Shapes.Ellipse;
            bool glow = ellipse != null && (ellipse.Fill is RadialGradientBrush || !ellipse.IsHitTestVisible && ellipse.Stroke == null && w > 120);
            if (ellipse != null && !glow && (ellipse.Fill != null || ellipse.Stroke != null)) { r = Math.Min(w,h) / 2; kind = "Ellipse"; }
            if (kind != null && r > 0 && r >= Math.Min(w,h) / 2 - 0.01) {
                Rect at;
                try { at = fe.TransformToAncestor(top).TransformBounds(new Rect(fe.RenderSize)); } catch (InvalidOperationException) { at = Rect.Empty; }
                if (!at.IsEmpty && at.IntersectsWith(view)) {
                    var owner = VisualTreeHelper.GetParent(fe) as FrameworkElement;
                    string near = owner == null ? "" : owner.GetType().Name + (String.IsNullOrEmpty(owner.Name) ? "" : "#" + owner.Name);
                    found.Add(String.Format(System.Globalization.CultureInfo.InvariantCulture,"{0}{1} {2:0.#}x{3:0.#} r{4:0.##} at {5:0},{6:0} in {7}",
                        kind,String.IsNullOrEmpty(fe.Name) ? "" : "#" + fe.Name,w,h,r,at.X,at.Y,near));
                }
            }
        }
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(node); i++) Shapes(VisualTreeHelper.GetChild(node,i),top,view,found);
    }
    static void Collect(DependencyObject node,FrameworkElement top,Rect view,bool hint,List<KeyValuePair<string,bool>> texts) {
        var ui = node as UIElement;
        if (ui != null && (ui.Visibility != Visibility.Visible || ui.Opacity < 0.05)) return;
        hint = hint || Hints.Is(node);
        var block = node as TextBlock;
        if (block != null) {
            string text = block.Text;
            if (!String.IsNullOrWhiteSpace(text) && block.ActualWidth > 0 && block.ActualHeight > 0) {
                Rect at;
                try { at = block.TransformToAncestor(top).TransformBounds(new Rect(block.RenderSize)); } catch (InvalidOperationException) { return; }
                if (at.IntersectsWith(view)) texts.Add(new KeyValuePair<string,bool>(text.Trim(),hint));
            }
            return;
        }
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(node); i++) Collect(VisualTreeHelper.GetChild(node,i),top,view,hint,texts);
    }
}
}
